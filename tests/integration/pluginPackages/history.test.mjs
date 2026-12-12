import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import { createHash, generateKeyPairSync } from 'node:crypto';
import { tmpdir } from 'node:os';
import path from 'node:path';
import JSZip from 'jszip';
import { readHistory, stageRelease } from '../../../scripts/plugin-packages/history.mjs';
import { signPluginPackage } from '../../../scripts/plugin-packages/publisher.mjs';
import { pluginDirectory, root } from '../../../scripts/plugin-packages/versions.mjs';

async function fixture(t) {
  const base = await fs.mkdtemp(path.join(tmpdir(), 'zero-history-'));
  t.after(() => fs.rm(base, { recursive: true, force: true }));
  const market = path.join(base, 'market.json');
  const { catalog } = JSON.parse(await fs.readFile('market.json'));
  await fs.writeFile(market, JSON.stringify({ schemaVersion: 1, catalog, plugins: [] }));
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const keyId = 'fixture';
  const privateKeyFile = path.join(base, 'test.pem');
  const trustConfigFile = path.join(base, 'trust.json');
  await fs.writeFile(privateKeyFile, privateKey.export({ format: 'pem', type: 'pkcs8' }));
  await fs.writeFile(
    trustConfigFile,
    JSON.stringify({
      schemaVersion: 1,
      publishers: [
        {
          keyId,
          publicKey: Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url').toString('base64'),
          allowedPluginIds: ['zero.paper', 'zero.awake'],
        },
      ],
    }),
  );
  async function prepare(tool, version, content = 'test') {
    const manifest = JSON.parse(await fs.readFile(path.join(pluginDirectory(tool), 'package/manifest.json')));
    manifest.version = version;
    const zip = new JSZip();
    zip.file('manifest.json', JSON.stringify(manifest));
    zip.file('index.html', content);
    if (manifest.background) zip.file(manifest.background.main, '/* test */');
    const dir = await fs.mkdtemp(path.join(base, 'archive-'));
    const archivePath = path.join(dir, `${manifest.id}-${version}.zplugin`);
    await fs.writeFile(archivePath, await zip.generateAsync({ type: 'nodebuffer' }));
    const { envelope } = await signPluginPackage({ archivePath, keyId, trustConfigFile, privateKeyFile });
    return {
      base,
      trustConfigFile,
      archivePath,
      plan: { manifest, tag: `${tool}-v${version}`, sha256: envelope.sha256 },
    };
  }
  return { base, market, prepare, read: () => readHistory(base, trustConfigFile) };
}

test('concurrent signed releases merge all history, retry is idempotent and conflicting bytes fail closed', async (t) => {
  const { market, prepare, read } = await fixture(t);
  assert.equal((await read()).releases.size, 0);
  const inputs = await Promise.all([
    prepare('paper', '1.2.10'),
    prepare('paper', '1.2.9'),
    prepare('awake', '0.5.0'),
  ]);
  await Promise.all(inputs.map(stageRelease));
  const snapshot = await read();
  assert.deepEqual(
    snapshot.releases.get('zero.paper').map((r) => r.manifest.version),
    ['1.2.10', '1.2.9'],
  );
  assert.equal(snapshot.releases.size, 2);
  assert.equal(snapshot.market.catalog.length, 5);
  assert.equal(snapshot.market.plugins.length, 2);
  assert.equal(snapshot.market.plugins.find((p) => p.name === 'zero.paper').version, '1.2.10');
  const bytes = await fs.readFile(market);
  await stageRelease(inputs[0]);
  await assert.rejects(stageRelease(await prepare('paper', '1.2.10', 'replacement')), /conflict/);
  const bad = structuredClone(inputs[0]);
  bad.plan.tag = 'paper-v1.2.9';
  await assert.rejects(stageRelease(bad), /identity/);
  bad.plan.manifest.permissions = [];
  await assert.rejects(stageRelease(bad), /differs/);
  await assert.rejects(stageRelease(await prepare('paper', '1.3.0-beta.1')), /stable/);
  assert.deepEqual(await fs.readFile(market), bytes);
});

test('missing or damaged shards never advance the pointer, legacy entries require exact backfill', async (t) => {
  const { base, market, prepare, read } = await fixture(t);
  const first = await prepare('paper', '1.0.0');
  const second = await prepare('paper', '1.1.0');
  const legacy = await stageRelease(first);
  delete legacy.historySha256;
  await fs.writeFile(market, JSON.stringify(legacy));
  await assert.rejects(stageRelease(second), /Backfill/);
  const restored = await stageRelease(first);
  const bytes = await fs.readFile(market);
  const blob = (hash) => path.join(base, 'market-history/v1', hash + '.json');
  const index = JSON.parse(await fs.readFile(blob(restored.historySha256)));
  const file = blob(index.shards[0].sha256);
  const original = await fs.readFile(file);
  await fs.unlink(file);
  await assert.rejects(stageRelease(second), { code: 'ENOENT' });
  await fs.writeFile(file, '{}');
  await assert.rejects(stageRelease(second), /digest/);
  assert.deepEqual(await fs.readFile(market), bytes);
  await fs.writeFile(file, original);
  assert.equal((await read()).releases.get('zero.paper').length, 1);
});

test('repository directory has complete, verified history when present', async () => {
  const { market } = await readHistory(root);
  assert.deepEqual(market, JSON.parse(await fs.readFile('website/src/content/plugin-market.json')));
});

test('shared directory resolves to the exact signed shard used by the desktop and website', async (t) => {
  const { base, market } = await fixture(t);
  const data = JSON.parse(await fs.readFile('tests/fixtures/plugin-protocol/version-selection.json'));
  const trust = path.join(base, 'public.json');
  await fs.writeFile(trust, JSON.stringify(data.trust));
  await fs.writeFile(market, JSON.stringify(data.market));
  const dir = path.join(base, 'market-history/v1');
  await fs.mkdir(dir, { recursive: true });
  const save = async (value) => {
    const bytes = JSON.stringify(value, null, 2) + '\n';
    const hash = createHash('sha256').update(bytes).digest('hex');
    await fs.writeFile(path.join(dir, hash + '.json'), bytes);
    return hash;
  };
  const sha256 = await save(data.shard);
  assert.equal(
    await save({ schemaVersion: 1, shards: [{ pluginId: data.shard.pluginId, sha256 }] }),
    data.market.historySha256,
  );
  const snapshot = await readHistory(base, trust);
  assert.deepEqual(snapshot.releases.get('zero.paper'), data.shard.releases);
});
