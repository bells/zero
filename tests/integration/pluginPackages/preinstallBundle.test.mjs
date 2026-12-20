import assert from 'node:assert/strict';
import { test } from 'node:test';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHash, createPrivateKey, createPublicKey } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import JSZip from 'jszip';
import { resolveBuildProfile } from '../../../scripts/build-profile.mjs';
import { assemblePreinstall } from '../../../scripts/plugin-packages/preinstall.mjs';
import {
  bundledPreinstallDir, checkPreinstallForBuild, inspectPreinstall, preinstallResource, verifyBundledPreinstall,
} from '../../../scripts/preinstall-bundle.mjs';

const root = fileURLToPath(new URL('../../../', import.meta.url));
// Publicly known synthetic seed, used only in temporary test workspaces.
const key = createPrivateKey({ key: Buffer.concat([
  Buffer.from('302e020100300506032b657004220420', 'hex'), Buffer.alloc(32, 7),
]), format: 'der', type: 'pkcs8' });
const publicKey = createPublicKey(key).export({ format: 'jwk' }).x;
const trustConfig = allowedPluginIds => ({ schemaVersion: 1, publishers: [{ keyId: 'synthetic-only',
  publicKey: Buffer.from(publicKey, 'base64url').toString('base64'), allowedPluginIds }] });

async function archive(directory, id, version = '1.2.3') {
  const manifest = { schemaVersion: 2, name: id, id, displayName: 'Synthetic fixture', description: 'Not a release',
    author: 'Test', version, engines: { zero: '>=0.1.0 <0.2.0', api: '^1.0.0' },
    platforms: ['macos'], runtime: 'webview', main: 'index.html', permissions: [],
    contributes: { views: [{ id: `${id}.main`, title: 'Fixture', surface: 'main' }] },
    activationEvents: [`onView:${id}.main`] };
  const zip = new JSZip();
  zip.file('manifest.json', JSON.stringify(manifest)); zip.file('index.html', `<p>${id}</p>`);
  const archivePath = path.join(directory, `${id}-${version}.zplugin`);
  await fs.writeFile(archivePath, await zip.generateAsync({ type: 'nodebuffer', compression: 'DEFLATE' }));
  return archivePath;
}

async function workspace(t) {
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), 'zero-preinstall-bundle-'));
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const trustConfigFile = path.join(directory, 'trust.json');
  const privateKeyFile = path.join(directory, 'synthetic-private.pem');
  await fs.writeFile(trustConfigFile, JSON.stringify(trustConfig(['zero.awake'])));
  await fs.writeFile(privateKeyFile, key.export({ format: 'pem', type: 'pkcs8' }));
  return { directory, trustConfigFile, privateKeyFile, outputDir: path.join(directory, 'resources', 'preinstall') };
}

async function signedArchive(w, id, version) {
  const archivePath = await archive(w.directory, id, version);
  const sign = spawnSync(process.execPath, ['scripts/plugin-packages/sign.mjs', 'sign', archivePath,
    '--key-id', 'synthetic-only', '--private-key-file', w.privateKeyFile, '--trust-config', w.trustConfigFile],
  { cwd: root, encoding: 'utf8' });
  assert.equal(sign.status, 0, sign.stderr);
  return archivePath;
}

const core = { name: 'core', tools: [], features: ['screen-capture'] };

test('measures the directory the host will open', async t => {
  const w = await workspace(t);
  const { packages } = await assemblePreinstall({ outputDir: w.outputDir, trustConfigFile: w.trustConfigFile,
    archives: [await signedArchive(w, 'zero.awake'), await archive(w.directory, 'example.fixture')] });
  const bundle = await inspectPreinstall(w.outputDir, { trustConfigFile: w.trustConfigFile });
  assert.equal(bundle.dir, await fs.realpath(w.outputDir));
  assert.deepEqual(bundle.packages, [
    { ...packages[0], official: true },
    { ...packages[1], official: false },
  ]);
  assert.equal(bundle.packages[0].sha256, createHash('sha256').update(await fs.readFile(path.join(w.outputDir, packages[0].archive))).digest('hex'));

  // Without an explicit selection the packaging gate relies on the host's own trust.
  await assert.rejects(inspectPreinstall(w.outputDir), /not trusted/);
  await assert.rejects(inspectPreinstall('relative/preinstall'), /absolute/);
  await assert.rejects(inspectPreinstall(path.join(w.directory, 'missing')), /does not exist/);
});

test('rejects a directory the host would refuse or that changed after assembly', async t => {
  const w = await workspace(t);
  const dev = await archive(w.directory, 'example.fixture');
  const { packages } = await assemblePreinstall({ outputDir: w.outputDir, archives: [dev] });
  const name = packages[0].archive;
  const archivePath = path.join(w.outputDir, name);
  const bytes = await fs.readFile(archivePath);
  const restore = () => fs.writeFile(archivePath, bytes);

  await fs.writeFile(archivePath, Buffer.concat([bytes.subarray(0, 40), Buffer.from([bytes[40] ^ 1]), bytes.subarray(41)]));
  await assert.rejects(inspectPreinstall(w.outputDir), /digest does not match/);
  await restore();

  await fs.rm(archivePath);
  await assert.rejects(inspectPreinstall(w.outputDir), /regular file/);
  await restore();

  await fs.writeFile(path.join(w.outputDir, 'notes.txt'), 'left beside the packages');
  await assert.rejects(inspectPreinstall(w.outputDir), /Unexpected file/);
  await fs.rm(path.join(w.outputDir, 'notes.txt'));

  const index = JSON.parse(await fs.readFile(path.join(w.outputDir, 'preinstall.json'), 'utf8'));
  await fs.writeFile(path.join(w.outputDir, 'preinstall.json'), JSON.stringify({ ...index, builtBy: 'someone' }));
  await assert.rejects(inspectPreinstall(w.outputDir), /Invalid preinstall index/);
  await fs.copyFile(archivePath, path.join(w.outputDir, 'example.other-1.2.3.zplugin'));
  await fs.writeFile(path.join(w.outputDir, 'preinstall.json'), JSON.stringify({ schemaVersion: 1,
    packages: [...index.packages, { ...packages[0], archive: 'example.other-1.2.3.zplugin' }] }));
  await assert.rejects(inspectPreinstall(w.outputDir), /Invalid or duplicate/);
  await fs.rm(path.join(w.outputDir, 'example.other-1.2.3.zplugin'));
  await fs.writeFile(path.join(w.outputDir, 'preinstall.json'), JSON.stringify(index));
  assert.equal((await inspectPreinstall(w.outputDir)).packages.length, 1);
});

test('a build ships only what its profile allows', async t => {
  const w = await workspace(t);
  const official = await signedArchive(w, 'zero.awake', '0.1.0');
  const newer = await signedArchive(w, 'zero.awake', '9.9.9');
  const development = await archive(w.directory, 'example.awake', '0.1.0');
  const assembled = async (...archives) => (await assemblePreinstall({ outputDir: w.outputDir,
    trustConfigFile: w.trustConfigFile, archives })).packages;
  const standard = { name: 'standard', tools: ['awake'], features: ['screen-capture'], preinstall: ['awake'] };
  const check = (profile, options = {}) => checkPreinstallForBuild({ dir: w.outputDir,
    trustConfigFile: w.trustConfigFile, profile, ...options });

  // The real profiles today: Standard still builds its static modules.
  await assembled(development);
  await assert.rejects(check(resolveBuildProfile('standard'), { debug: true }), /standard builds static tool modules/);
  await assert.rejects(check(resolveBuildProfile('full')), /full builds static tool modules/);
  await assert.rejects(check(core), /Only a debug build/);
  assert.equal((await check(core, { debug: true })).packages[0].pluginId, 'example.awake');

  // A profile that declares its preinstalled tools accepts exactly those.
  await assembled(development);
  await assert.rejects(check(standard), /preinstalls exactly zero\.awake/);
  await assembled(newer);
  await assert.rejects(check(standard), /differs from the 0\.1\.0 this checkout builds/);
  await assert.rejects(check(standard, { base: path.join(w.directory, 'no-source') }), /ENOENT/);
  await assembled(official);
  const bundle = await check(standard);
  assert.deepEqual(bundle.packages.map(p => [p.pluginId, p.version, p.official]), [['zero.awake', '0.1.0', true]]);
  await assert.rejects(check({ name: 'broken' }), /A build profile is required/);
});

test('compares the copy inside the application with the verified directory', async t => {
  const w = await workspace(t);
  await assemblePreinstall({ outputDir: w.outputDir, archives: [await archive(w.directory, 'example.fixture')] });
  const tauriDir = path.join(w.directory, 'repo', 'src-tauri');
  const bundleRoot = path.join(w.directory, 'bundle');
  assert.deepEqual(preinstallResource(path.join(w.directory, 'repo', 'build', 'preinstall'), tauriDir),
    { '../build/preinstall/': 'preinstall/' });
  assert.deepEqual(preinstallResource(path.join(w.directory, 'elsewhere'), tauriDir), { '../../elsewhere/': 'preinstall/' });
  assert.throws(() => preinstallResource(tauriDir, tauriDir), /cannot be the Tauri directory/);
  assert.equal(bundledPreinstallDir({ platform: 'windows', bundleRoot }), null);
  const bundled = bundledPreinstallDir({ platform: 'macos', bundleRoot });
  assert.equal(bundled, path.join(bundleRoot, 'macos', 'Zero.app', 'Contents', 'Resources', 'preinstall'));

  await assert.rejects(verifyBundledPreinstall({ bundled, dir: w.outputDir }), /does not contain preinstall/);
  await fs.mkdir(bundled, { recursive: true });
  await fs.cp(w.outputDir, bundled, { recursive: true });
  assert.deepEqual(await verifyBundledPreinstall({ bundled, dir: w.outputDir }),
    ['example.fixture-1.2.3.zplugin', 'preinstall.json']);

  const name = 'example.fixture-1.2.3.zplugin';
  await fs.appendFile(path.join(bundled, name), 'x');
  await assert.rejects(verifyBundledPreinstall({ bundled, dir: w.outputDir }), /file differs/);
  await fs.rm(path.join(bundled, 'preinstall.json'));
  await assert.rejects(verifyBundledPreinstall({ bundled, dir: w.outputDir }), /differs from the verified directory/);
});

test('the packaging command refuses an unusable directory before it builds', async t => {
  const w = await workspace(t);
  await assemblePreinstall({ outputDir: w.outputDir, archives: [await archive(w.directory, 'example.fixture')] });
  const run = (...args) => spawnSync(process.execPath, ['scripts/package-desktop.mjs', ...args], { cwd: root, encoding: 'utf8' });
  const refused = (result, message) => {
    assert.notEqual(result.status, 0, result.stdout);
    assert.match(result.stderr, message);
    assert.doesNotMatch(result.stdout + result.stderr, /Installers:/);
  };
  refused(run('--profile', 'standard', '--preinstall', w.outputDir), /static tool modules/);
  refused(run('--profile', 'full', '--debug', '--preinstall', w.outputDir), /static tool modules/);
  refused(run('--profile', 'core', '--preinstall', w.outputDir), /Only a debug build/);
  refused(run('--profile', 'core', '--debug', '--preinstall', path.join(w.directory, 'missing')), /does not exist/);
  refused(run('--profile', 'core', '--preinstall'), /requires an assembled directory/);
});
