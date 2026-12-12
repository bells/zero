import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { randomUUID } from 'node:crypto';
import ts from 'typescript';
import { minVersion } from 'semver';
import { validateWebManifest, validVersion } from '../lib/plugin-protocol.mjs';

export const root = fileURLToPath(new URL('../../', import.meta.url));
export const tools = Object.freeze({
  snap: 'screenshot',
  awake: 'caffeine',
  paper: 'bingWallpaper',
  launch: 'quickLauncher',
  file: 'file',
});

export function pluginDirectory(tool, base = root) {
  if (!Object.hasOwn(tools, tool)) throw new Error(`Unknown tool: ${tool}`);
  return path.join(base, 'src/plugins', tools[tool]);
}

export function releaseTag(tool, version) {
  if (!Object.hasOwn(tools, tool) || !validVersion(version) || /[-+]/.test(version)) {
    throw new Error('Expected an official tool and stable X.Y.Z release');
  }
  return `${tool}-v${version}`;
}

export function validateManifest(tool, manifest) {
  const issues = validateWebManifest(manifest);
  if (issues.length || manifest.id !== `zero.${tool}` || !Object.hasOwn(tools, tool)) {
    throw new Error(`Invalid ${tool} manifest: ${JSON.stringify(issues)}`);
  }
  for (const range of [
    ...Object.values(manifest.engines),
    ...(manifest.requiredCapabilities ?? []).map((c) => c.version),
  ]) {
    if (!minVersion(range)) throw new Error(`Unsatisfiable dependency range: ${range}`);
  }
}

async function versionFiles(tool, base) {
  const dir = pluginDirectory(tool, base);
  const files = await Promise.all(
    ['package/manifest.json', 'package/package.json', 'metadata.json'].map(async (name) => {
      const file = path.join(dir, name);
      const text = await fs.readFile(file, 'utf8');
      return { file, text, data: JSON.parse(text) };
    }),
  );
  const [{ data: manifest }, { data: pkg }, { data: metadata }] = files;
  validateManifest(tool, manifest);
  if (
    pkg.name !== `@zero/${tool}` ||
    metadata.id !== manifest.id ||
    metadata.name !== manifest.id ||
    pkg.version !== manifest.version ||
    metadata.version !== manifest.version
  ) {
    throw new Error(`Package or bundled metadata differs from ${tool} manifest`);
  }
  return files;
}

export async function checkVersion(tool, tag, base = root) {
  const [{ data: manifest }] = await versionFiles(tool, base);
  if (tag !== undefined && tag !== releaseTag(tool, manifest.version)) {
    throw new Error(`Expected release tag ${releaseTag(tool, manifest.version)}`);
  }
  return manifest;
}

export async function setVersion(tool, version, base = root) {
  if (!validVersion(version)) throw new Error('Expected a semantic version');
  const files = await versionFiles(tool, base);
  const changed = [];
  try {
    for (const { file, text, data } of files) {
      // Preserve formatting and nested capability versions regardless of JSON field order.
      const source = ts.parseJsonText(file, text);
      const fields = source.statements[0].expression.properties.filter((p) => p.name?.text === 'version');
      if (fields.length !== 1 || fields[0].initializer.text !== data.version)
        throw new Error('Invalid version field');
      const field = fields[0].initializer;
      const next = text.slice(0, field.getStart(source)) + JSON.stringify(version) + text.slice(field.end);
      const tmp = `${file}.${randomUUID()}.tmp`;
      try {
        await fs.writeFile(tmp, next, { flag: 'wx' });
        await fs.rename(tmp, file);
        changed.push({ file, text });
      } finally {
        await fs.rm(tmp, { force: true });
      }
    }
    return await checkVersion(tool, undefined, base);
  } catch (error) {
    for (const { file, text } of changed) await fs.writeFile(file, text);
    throw error;
  }
}
