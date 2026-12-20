import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import { pathToFileURL } from 'node:url';
import { checkPluginPackage } from './build.mjs';
import { verifyPluginPackage } from './publisher.mjs';

const INDEX = 'preinstall.json';
const MAX_PACKAGES = 16;
const pluginIdValid = value => typeof value === 'string' && /^[a-z0-9][a-z0-9._-]{1,63}$/.test(value);
// An interrupted atomic write may leave its temporary file; nothing else may share the directory.
const managed = name => name === INDEX || /^[a-z0-9][a-z0-9._-]*\.zplugin(\.signature\.json)?$/.test(name)
  || /\.[0-9a-f-]{36}\.tmp$/.test(name);

async function write(output, bytes) {
  const temp = `${output}.${randomUUID()}.tmp`;
  try {
    await fs.writeFile(temp, bytes, { flag: 'wx' });
    await fs.rename(temp, output);
  } finally {
    await fs.rm(temp, { force: true });
  }
}

/**
 * Lays out the `preinstall` directory a Standard build ships. An official
 * `zero.*` archive must carry a publisher signature the selected public trust
 * accepts: the same check the host repeats before installing. The copied bytes
 * are what gets measured, so the index can never describe another file.
 */
export async function assemblePreinstall({ outputDir, archives, trustConfigFile } = {}) {
  if (typeof outputDir !== 'string' || !path.isAbsolute(outputDir)) throw new Error('An explicit absolute output directory is required');
  if (!Array.isArray(archives) || !archives.length || archives.length > MAX_PACKAGES) throw new Error(`Select 1 to ${MAX_PACKAGES} .zplugin archives`);
  if (archives.some(archive => typeof archive !== 'string' || !archive.endsWith('.zplugin'))) throw new Error('Select explicit .zplugin archives');
  // Every package is inspected in a private staging directory, so the output
  // is not touched until the whole set has passed.
  const staging = await fs.mkdtemp(path.join(os.tmpdir(), 'zero-preinstall-'));
  const packages = [];
  const files = [];
  try {
    for (const archive of archives) {
      const source = path.resolve(archive);
      const copy = path.join(staging, `${randomUUID()}.zplugin`);
      await fs.copyFile(source, copy);
      // The digest is measured from these bytes, which are exactly what ships.
      const { manifest, sha256 } = await checkPluginPackage({ archivePath: copy });
      const { id, version } = manifest;
      if (!pluginIdValid(id) || packages.some(entry => entry.pluginId === id)) throw new Error(`Invalid or duplicate tool identity: ${id}`);
      const name = `${id}-${version}.zplugin`;
      if (id.startsWith('zero.')) {
        const sidecar = `${source}.signature.json`;
        const stat = await fs.lstat(sidecar).catch(() => null);
        if (!stat?.isFile()) throw new Error('Official package needs its .zplugin.signature.json sidecar beside the archive');
        await fs.copyFile(sidecar, `${copy}.signature.json`);
        await verifyPluginPackage({ archivePath: copy, trustConfigFile });
        files.push([`${copy}.signature.json`, `${name}.signature.json`]);
      }
      files.push([copy, name]);
      packages.push({ pluginId: id, version, archive: name, sha256 });
    }
    const existing = await fs.readdir(outputDir, { withFileTypes: true }).catch(error => {
      if (error.code !== 'ENOENT') throw error;
      return [];
    });
    const unexpected = existing.filter(entry => !entry.isFile() || !managed(entry.name));
    if (unexpected.length) throw new Error(`Refusing an output directory with other content: ${unexpected[0].name}`);
    await fs.mkdir(outputDir, { recursive: true });
    // Packages first and the index last: no index ever names a missing file.
    for (const [copy, name] of files) await write(path.join(outputDir, name), await fs.readFile(copy));
    await write(path.join(outputDir, INDEX), `${JSON.stringify({ schemaVersion: 1, packages }, null, 2)}\n`);
    const kept = new Set(files.map(([, name]) => name));
    for (const entry of existing) {
      if (!kept.has(entry.name) && entry.name !== INDEX) await fs.rm(path.join(outputDir, entry.name));
    }
    return { outputDir, packages };
  } finally {
    await fs.rm(staging, { recursive: true, force: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  const [outputDir, ...archives] = process.argv.slice(2);
  const trust = archives.indexOf('--trust-config');
  const trustConfigFile = trust >= 0 ? archives.splice(trust, 2)[1] : undefined;
  if (!outputDir || outputDir.startsWith('--') || !archives.length) {
    console.error('Usage: pnpm package:preinstall <output-dir> <archive.zplugin>... [--trust-config <public-json>]');
    process.exitCode = 1;
  } else {
    assemblePreinstall({ outputDir, archives, trustConfigFile })
      .then(({ packages }) => console.log(packages.map(entry => `${entry.sha256}  ${entry.archive}`).join('\n')))
      .catch(error => {
        console.error(error instanceof Error ? error.message : 'Preinstall assembly failed');
        process.exitCode = 1;
      });
  }
}
