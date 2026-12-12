import fs from 'node:fs/promises';
import path from 'node:path';
import { createHash, randomUUID } from 'node:crypto';
import { setTimeout as delay } from 'node:timers/promises';
import { isDeepStrictEqual } from 'node:util';
import { rcompare } from 'semver';
import { releaseTag, tools, validateManifest } from './versions.mjs';
import { historyVerifier, verifyPluginPackage } from './publisher.mjs';

const repository = 'https://github.com/bells/zero';
const digest = (bytes) => createHash('sha256').update(bytes).digest('hex');
const serialize = (value) => Buffer.from(JSON.stringify(value, null, 2) + '\n');
const maxBytes = 4 * 1024 * 1024;
const official = (id) => typeof id === 'string' && id.startsWith('zero.') && Object.hasOwn(tools, id.slice(5));

function objectPath(base, hash) {
  if (typeof hash !== 'string' || !/^[0-9a-f]{64}$/.test(hash)) throw new Error('Invalid history digest');
  return path.join(base, 'market-history/v1', hash + '.json');
}

async function readBytes(file) {
  const stat = await fs.lstat(file);
  if (!stat.isFile() || stat.size > maxBytes) throw new Error('Invalid market file or byte limit exceeded');
  return fs.readFile(file);
}

async function readObject(base, hash) {
  const bytes = await readBytes(objectPath(base, hash));
  if (digest(bytes) !== hash) throw new Error('History digest mismatch');
  return JSON.parse(bytes);
}

function validateRecord(id, record, verify) {
  const { manifest, tag, channel, withdrawn, emergencyDisabled } = record;
  validateManifest(id.slice(5), manifest);
  if (
    tag !== releaseTag(id.slice(5), manifest.version) ||
    channel !== 'stable' ||
    typeof withdrawn !== 'boolean' ||
    typeof emergencyDisabled !== 'boolean'
  ) {
    throw new Error('Invalid stable release identity or status');
  }
  verify(record);
}

function entryFor({ manifest, sha256, tag, publisherSignature }) {
  const { id: name, version, author, permissions, description } = manifest;
  return {
    name,
    version,
    author,
    permissions,
    description,
    repository,
    sha256,
    publisherSignature,
    releaseUrl: `${repository}/releases/tag/${tag}`,
    downloadUrl: `${repository}/releases/download/${tag}/${name}-${version}.zplugin`,
  };
}

function latest(records) {
  return records.find((r) => !r.withdrawn && !r.emergencyDisabled);
}

function validateMarket(market) {
  if (market.catalog === undefined && market.historySha256 === undefined) market.catalog = [];
  if (market.schemaVersion !== 1 || !Array.isArray(market.catalog) || !Array.isArray(market.plugins)) {
    throw new Error('Invalid market schema');
  }
  for (const group of [market.catalog, market.plugins]) {
    const ids = new Set();
    for (const { name } of group) {
      if (!official(name) || ids.has(name)) throw new Error('Unknown, preview or duplicate market identity');
      ids.add(name);
    }
  }
}

export async function readHistory(base, trustConfigFile) {
  const bytes = await readBytes(path.join(base, 'market.json'));
  const market = JSON.parse(bytes);
  validateMarket(market);
  const snapshot = { market, revision: digest(bytes), releases: new Map() };
  if (market.historySha256 === undefined) return snapshot;
  const index = await readObject(base, market.historySha256);
  if (
    index.schemaVersion !== 1 ||
    !Array.isArray(index.shards) ||
    !index.shards.length ||
    index.shards.length > 5
  ) {
    throw new Error('Invalid history index');
  }
  if (market.plugins.some((item) => !index.shards.some((ref) => ref.pluginId === item.name))) {
    throw new Error('Missing history shard reference');
  }
  const verify = await historyVerifier(trustConfigFile);
  for (const { pluginId: id, sha256 } of index.shards) {
    const shard = await readObject(base, sha256);
    if (
      !official(id) ||
      snapshot.releases.has(id) ||
      shard.schemaVersion !== 1 ||
      shard.pluginId !== id ||
      !Array.isArray(shard.releases) ||
      !shard.releases.length
    )
      throw new Error('Invalid history shard');
    const seen = new Set();
    for (const record of shard.releases) {
      validateRecord(id, record, verify);
      if (seen.has(record.manifest.version)) throw new Error('Duplicate release version');
      seen.add(record.manifest.version);
    }
    shard.releases.sort(compare);
    const release = latest(shard.releases);
    const tool = market.catalog.find((t) => t.name === id);
    if (
      !tool ||
      (release && tool.version !== release.manifest.version) ||
      !isDeepStrictEqual(
        market.plugins.find((p) => p.name === id),
        release && entryFor(release),
      )
    ) {
      throw new Error('Directory and history differ');
    }
    snapshot.releases.set(id, shard.releases);
  }
  return snapshot;
}

const compare = (a, b) => rcompare(a.manifest.version, b.manifest.version);

async function writeObject(base, value) {
  const bytes = serialize(value);
  if (bytes.length > maxBytes) throw new Error('History exceeds byte limit');
  const hash = digest(bytes);
  const file = objectPath(base, hash);
  await fs.mkdir(path.dirname(file), { recursive: true });
  try {
    await fs.writeFile(file, bytes, { flag: 'wx' });
  } catch (error) {
    if (error.code !== 'EEXIST') throw error;
    await readObject(base, hash);
  }
  return hash;
}

// Only the final rename advances the directory. Failed attempts can leave unreferenced immutable blobs.
async function commit(base, { revision, market, releases }) {
  const file = path.join(base, 'market.json');
  const lock = file + '.lock';
  try {
    await fs.mkdir(lock);
  } catch (error) {
    if (error.code === 'EEXIST') return false;
    throw error;
  }
  const tmp = path.join(lock, randomUUID());
  try {
    if (digest(await readBytes(file)) !== revision) return false;
    const shards = [];
    for (const [pluginId, records] of [...releases].sort(([a], [b]) => a.localeCompare(b))) {
      const sha256 = await writeObject(base, { schemaVersion: 1, pluginId, releases: records });
      shards.push({ pluginId, sha256 });
    }
    if (market.plugins.some((item) => !releases.has(item.name))) {
      throw new Error('Backfill existing signed releases before advancing the directory');
    }
    market.historySha256 = await writeObject(base, { schemaVersion: 1, shards });
    const bytes = serialize(market);
    if (bytes.length > maxBytes) throw new Error('Market exceeds byte limit');
    await fs.writeFile(tmp, bytes, { flag: 'wx' });
    await fs.rename(tmp, file);
    return true;
  } finally {
    await fs.rm(tmp, { force: true });
    await fs.rmdir(lock);
  }
}

// Called explicitly on a local publication checkout, never by tag CI.
export async function stageRelease({ base, plan, archivePath, trustConfigFile }) {
  const { envelope: publisherSignature, manifest: measured } = await verifyPluginPackage({
    archivePath,
    trustConfigFile,
  });
  const { manifest, tag, sha256 } = plan;
  const { id, version } = manifest;
  if (!isDeepStrictEqual(manifest, measured) || path.basename(archivePath) !== `${id}-${version}.zplugin`) {
    throw new Error('Measured archive differs from release plan');
  }
  const record = {
    manifest,
    tag,
    sha256,
    publisherSignature,
    channel: 'stable',
    withdrawn: false,
    emergencyDisabled: false,
  };
  validateRecord(id, record, await historyVerifier(trustConfigFile));
  for (let attempt = 0; attempt < 10; attempt++) {
    const snapshot = await readHistory(base, trustConfigFile);
    const { market, releases } = snapshot;
    const tool = market.catalog.find((t) => t.name === id);
    if (!tool) throw new Error('Missing catalog identity');
    const records = releases.get(id) ?? [];
    const existing = records.find((r) => r.manifest.version === version);
    if (existing) {
      if (!isDeepStrictEqual({ ...existing, withdrawn: false, emergencyDisabled: false }, record)) {
        throw new Error('Immutable release conflict');
      }
      return market;
    }
    const legacy = market.plugins.find((p) => p.name === id);
    if (!records.length && legacy && !isDeepStrictEqual(legacy, entryFor(record))) {
      throw new Error('Backfill the existing signed release before advancing this tool');
    }
    records.push(record);
    records.sort(compare);
    releases.set(id, records);
    const entry = entryFor(latest(records));
    tool.version = entry.version;
    market.plugins = market.plugins
      .filter((p) => p.name !== id)
      .concat(entry)
      .sort((a, b) => a.name.localeCompare(b.name));
    market.updatedAt = new Date().toISOString();
    if (await commit(base, snapshot)) return market;
    await delay(10 * (attempt + 1));
  }
  throw new Error('Concurrent publication conflict, original directory preserved');
}
