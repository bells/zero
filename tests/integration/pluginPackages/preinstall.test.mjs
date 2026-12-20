import assert from 'node:assert/strict';
import { test } from 'node:test';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { createPrivateKey, createPublicKey, createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import JSZip from 'jszip';

// Publicly known synthetic seed, used only in temporary test workspaces.
const syntheticKey = seed => createPrivateKey({ key: Buffer.concat([
  Buffer.from('302e020100300506032b657004220420', 'hex'), Buffer.alloc(32, seed),
]), format: 'der', type: 'pkcs8' });
const key = syntheticKey(42);
const publicKey = createPublicKey(key).export({ format: 'jwk' }).x;
const trust = () => ({ schemaVersion: 1, publishers: [{ keyId: 'synthetic-only',
  publicKey: Buffer.from(publicKey, 'base64url').toString('base64'), allowedPluginIds: ['zero.fixture'] }] });

async function archive(root, id) {
  const manifest = { schemaVersion: 2, name: id, id, displayName: 'Synthetic fixture', description: 'Not a release',
    author: 'Test', version: '1.2.3', engines: { zero: '>=0.1.0 <0.2.0', api: '^1.0.0' },
    platforms: ['macos'], runtime: 'webview', main: 'index.html', permissions: [],
    contributes: { views: [{ id: `${id}.main`, title: 'Fixture', surface: 'main' }] },
    activationEvents: [`onView:${id}.main`] };
  const zip = new JSZip();
  zip.file('manifest.json', JSON.stringify(manifest)); zip.file('index.html', `<p>${id}</p>`);
  const bytes = await zip.generateAsync({ type: 'nodebuffer', compression: 'DEFLATE' });
  const archivePath = path.join(root, `${id}-1.2.3.zplugin`);
  await fs.writeFile(archivePath, bytes);
  return { archivePath, bytes, sha256: createHash('sha256').update(bytes).digest('hex') };
}

async function workspace(t) {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'zero-preinstall-assembly-'));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  return { root, outputDir: path.join(root, 'resources', 'preinstall') };
}

const api = () => import('../../../scripts/plugin-packages/preinstall.mjs');
const read = async file => JSON.parse(await fs.readFile(file, 'utf8'));

test('lays out verified packages with an index measured from the shipped bytes', async t => {
  const { root, outputDir } = await workspace(t);
  const dev = await archive(root, 'example.fixture');
  const official = await archive(root, 'zero.fixture');
  const trustConfigFile = path.join(root, 'trust.json');
  const privateKeyFile = path.join(root, 'synthetic-private.pem');
  await fs.writeFile(trustConfigFile, JSON.stringify(trust()));
  await fs.writeFile(privateKeyFile, key.export({ format: 'pem', type: 'pkcs8' }));
  const sign = spawnSync(process.execPath, ['scripts/plugin-packages/sign.mjs', 'sign', official.archivePath,
    '--key-id', 'synthetic-only', '--private-key-file', privateKeyFile, '--trust-config', trustConfigFile], { encoding: 'utf8' });
  assert.equal(sign.status, 0, sign.stderr);

  const { assemblePreinstall } = await api();
  const { packages } = await assemblePreinstall({ outputDir, archives: [official.archivePath, dev.archivePath], trustConfigFile });
  assert.deepEqual(packages, [
    { pluginId: 'zero.fixture', version: '1.2.3', archive: 'zero.fixture-1.2.3.zplugin', sha256: official.sha256 },
    { pluginId: 'example.fixture', version: '1.2.3', archive: 'example.fixture-1.2.3.zplugin', sha256: dev.sha256 },
  ]);
  assert.deepEqual(await read(path.join(outputDir, 'preinstall.json')), { schemaVersion: 1, packages });
  assert.deepEqual((await fs.readdir(outputDir)).sort(), [
    'example.fixture-1.2.3.zplugin', 'preinstall.json',
    'zero.fixture-1.2.3.zplugin', 'zero.fixture-1.2.3.zplugin.signature.json']);
  assert.deepEqual(await fs.readFile(path.join(outputDir, 'zero.fixture-1.2.3.zplugin')), official.bytes);
  assert.deepEqual(await read(path.join(outputDir, 'zero.fixture-1.2.3.zplugin.signature.json')),
    await read(`${official.archivePath}.signature.json`));

  // Re-assembly replaces the set as a whole and keeps no stale package.
  await assemblePreinstall({ outputDir, archives: [dev.archivePath] });
  assert.deepEqual((await fs.readdir(outputDir)).sort(), ['example.fixture-1.2.3.zplugin', 'preinstall.json']);
});

test('an official archive without a trusted signature never reaches the index', async t => {
  const { root, outputDir } = await workspace(t);
  const dev = await archive(root, 'example.fixture');
  const unsigned = await archive(root, 'zero.fixture');
  const { assemblePreinstall } = await api();
  await assemblePreinstall({ outputDir, archives: [dev.archivePath] });
  const before = await fs.readdir(outputDir);
  await assert.rejects(assemblePreinstall({ outputDir, archives: [unsigned.archivePath] }), /signature/);
  // The previous bundle is intact and no partial copy is left behind.
  assert.deepEqual(await fs.readdir(outputDir), before);
  assert.equal((await read(path.join(outputDir, 'preinstall.json'))).packages.length, 1);
});

test('refuses unsafe requests without touching the output', async t => {
  const { root, outputDir } = await workspace(t);
  const dev = await archive(root, 'example.fixture');
  const { assemblePreinstall } = await api();
  await assert.rejects(assemblePreinstall({ outputDir: 'relative', archives: [dev.archivePath] }), /absolute/);
  await assert.rejects(assemblePreinstall({ outputDir, archives: [] }), /Select 1 to/);
  await assert.rejects(assemblePreinstall({ outputDir, archives: [dev.archivePath, dev.archivePath] }), /duplicate/);
  await assert.rejects(assemblePreinstall({ outputDir, archives: [path.join(root, 'missing.txt')] }), /explicit/);
  await assert.rejects(fs.readdir(outputDir), { code: 'ENOENT' });
  await fs.mkdir(outputDir, { recursive: true });
  await fs.writeFile(path.join(outputDir, 'notes.txt'), 'keep');
  await assert.rejects(assemblePreinstall({ outputDir, archives: [dev.archivePath] }), /other content/);
  assert.equal(await fs.readFile(path.join(outputDir, 'notes.txt'), 'utf8'), 'keep');
});
