import fs from 'node:fs/promises';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { verifyPluginPackage } from './plugin-packages/publisher.mjs';
import { pluginDirectory, root, tools } from './plugin-packages/versions.mjs';
import { validVersion } from './lib/plugin-protocol.mjs';

// Gates for shipping an assembled `preinstall/` directory inside an installer.
// The host opens and re-verifies every package again before it installs
// anything (`plugins/preinstall.rs`); these checks stop a wrong directory from
// reaching the bundler, where a mistake only shows up on another machine.
const RESOURCE_DIR = 'preinstall';
export const RESOURCE_TARGET = `${RESOURCE_DIR}/`;
const INDEX = 'preinstall.json';
// The same limits the host applies when it opens the directory.
const MAX_INDEX_BYTES = 64 * 1024;
const MAX_PACKAGES = 16;
const MAX_ARCHIVE_BYTES = 16 * 1024 * 1024;
const MAX_SIDECAR_BYTES = 16 * 1024;
const INDEX_FIELDS = ['pluginId', 'version', 'archive', 'sha256'];
const pluginIdValid = value => typeof value === 'string' && /^[a-z0-9][a-z0-9._-]{1,63}$/.test(value);

async function regularFile(file, limit) {
  const stat = await fs.lstat(file).catch(error => {
    if (error.code !== 'ENOENT') throw error;
    return null;
  });
  if (!stat?.isFile()) throw new Error(`Expected a regular file: ${path.basename(file)}`);
  if (stat.size > limit) throw new Error(`File exceeds the host's read limit: ${path.basename(file)}`);
}

/**
 * Reads a directory `assemblePreinstall` laid out and measures what ships:
 * layout, every digest, and the publisher sidecar of each official package.
 */
export async function inspectPreinstall(dir, { trustConfigFile } = {}) {
  if (typeof dir !== 'string' || !path.isAbsolute(dir)) throw new Error('An absolute preinstall directory is required');
  const real = await fs.realpath(dir).catch(error => {
    if (error.code !== 'ENOENT') throw error;
    throw new Error(`The preinstall directory does not exist: ${dir}`);
  });
  if (!(await fs.stat(real)).isDirectory()) throw new Error('The preinstall path is not a directory');
  await regularFile(path.join(real, INDEX), MAX_INDEX_BYTES);
  let index;
  try {
    index = JSON.parse(await fs.readFile(path.join(real, INDEX), 'utf8'));
  } catch {
    throw new Error('Invalid preinstall index');
  }
  if (!index || index.schemaVersion !== 1 || Object.keys(index).length !== 2
      || !Array.isArray(index.packages) || index.packages.length < 1 || index.packages.length > MAX_PACKAGES) {
    throw new Error('Invalid preinstall index');
  }
  const allowed = new Set([INDEX]);
  const seen = new Set();
  for (const item of index.packages) {
    if (!item || typeof item !== 'object' || Array.isArray(item) || Object.keys(item).length !== INDEX_FIELDS.length
        || INDEX_FIELDS.some(field => !Object.hasOwn(item, field))) {
      throw new Error('Invalid preinstall index entry');
    }
    const { pluginId, version, archive, sha256 } = item;
    if (!pluginIdValid(pluginId) || !validVersion(version) || !/^[0-9a-f]{64}$/.test(sha256)
        || archive !== `${pluginId}-${version}.zplugin` || seen.has(pluginId)) {
      throw new Error(`Invalid or duplicate preinstall entry: ${pluginId ?? '?'}`);
    }
    seen.add(pluginId);
    const archivePath = path.join(real, archive);
    await regularFile(archivePath, MAX_ARCHIVE_BYTES);
    const measured = createHash('sha256').update(await fs.readFile(archivePath)).digest('hex');
    if (measured !== sha256) throw new Error(`Preinstall digest does not match the shipped bytes: ${archive}`);
    allowed.add(archive);
    if (pluginId.startsWith('zero.')) {
      await regularFile(`${archivePath}.signature.json`, MAX_SIDECAR_BYTES);
      allowed.add(`${archive}.signature.json`);
    }
  }
  const unexpected = (await fs.readdir(real)).filter(name => !allowed.has(name));
  if (unexpected.length) throw new Error(`Unexpected file in the preinstall directory: ${unexpected[0]}`);
  const packages = index.packages.map(({ pluginId, version, archive, sha256 }) =>
    ({ pluginId, version, archive, sha256, official: pluginId.startsWith('zero.') }));
  for (const item of packages.filter(entry => entry.official)) {
    await verifyPluginPackage({ archivePath: path.join(real, item.archive), trustConfigFile });
  }
  return { dir: real, packages };
}

async function sourceVersion(pluginId, base) {
  const tool = pluginId.startsWith('zero.') ? pluginId.slice('zero.'.length) : '';
  if (!Object.hasOwn(tools, tool)) return null;
  const manifest = JSON.parse(await fs.readFile(path.join(pluginDirectory(tool, base), 'package', 'manifest.json'), 'utf8'));
  return manifest.version;
}

/**
 * Decides whether a build may ship this directory.
 *
 * - A profile with static tool modules never ships packages: both would claim
 *   the same identity in one registry.
 * - A profile that declares `preinstall` ships exactly those official tools,
 *   each at the version this checkout builds, so Standard and the market offer
 *   the same bytes.
 * - Any other use is development verification and needs a debug build.
 */
export async function checkPreinstallForBuild({ dir, profile, debug = false, trustConfigFile, base = root } = {}) {
  if (!profile?.name || !Array.isArray(profile.features)) throw new Error('A build profile is required');
  if (profile.features.includes('bundled-tools')) {
    throw new Error(`${profile.name} builds static tool modules, so it must not ship packages for the same identity`);
  }
  const bundle = await inspectPreinstall(dir, { trustConfigFile });
  const official = bundle.packages.filter(entry => entry.official);
  if (profile.preinstall) {
    const expected = profile.preinstall.map(tool => `zero.${tool}`).sort();
    const shipped = official.map(entry => entry.pluginId).sort();
    if (JSON.stringify(shipped) !== JSON.stringify(expected)) {
      throw new Error(`${profile.name} preinstalls exactly ${expected.join(', ')}`);
    }
  } else if (!debug) {
    throw new Error('Only a debug build may ship a directory its profile does not declare');
  }
  for (const item of official) {
    const version = await sourceVersion(item.pluginId, base);
    if (version && version !== item.version) {
      throw new Error(`${item.pluginId} ${item.version} differs from the ${version} this checkout builds`);
    }
  }
  return bundle;
}

/** Tauri resolves a relative resource source against `src-tauri/`. */
export function preinstallResource(dir, tauriDir) {
  let source = path.relative(tauriDir, dir);
  if (path.isAbsolute(source)) source = dir;
  source = source.split(path.sep).join('/');
  if (!source) throw new Error('The preinstall directory cannot be the Tauri directory');
  return { [`${source}/`]: RESOURCE_TARGET };
}

/** Windows installers embed their resources; only an unpacked macOS bundle can be compared. */
export function bundledPreinstallDir({ platform, bundleRoot }) {
  return platform === 'macos'
    ? path.join(bundleRoot, 'macos', 'Zero.app', 'Contents', 'Resources', RESOURCE_DIR)
    : null;
}

async function files(dir) {
  const entries = await fs.readdir(dir, { recursive: true, withFileTypes: true });
  return entries.filter(entry => entry.isFile())
    .map(entry => path.relative(dir, path.join(entry.parentPath, entry.name)).split(path.sep).join('/'))
    .sort();
}

/** Compares the copy inside the built application with the verified directory. */
export async function verifyBundledPreinstall({ bundled, dir }) {
  const expected = await files(dir);
  const shipped = await files(bundled).catch(error => {
    if (error.code !== 'ENOENT') throw error;
    throw new Error(`The application does not contain ${RESOURCE_TARGET}`);
  });
  if (JSON.stringify(shipped) !== JSON.stringify(expected)) {
    throw new Error('The bundled preinstall directory differs from the verified directory');
  }
  for (const name of expected) {
    const [verified, built] = await Promise.all([fs.readFile(path.join(dir, name)), fs.readFile(path.join(bundled, name))]);
    if (!built.equals(verified)) throw new Error(`Bundled preinstall file differs: ${name}`);
  }
  return expected;
}
