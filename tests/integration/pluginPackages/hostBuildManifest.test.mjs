import assert from 'node:assert/strict';
import { test } from 'node:test';
import { spawnSync } from 'node:child_process';
import { createHash, createPrivateKey, createPublicKey } from 'node:crypto';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';

// Publicly known synthetic seed, used only in temporary test workspaces.
const syntheticKey = seed => createPrivateKey({ key: Buffer.concat([
  Buffer.from('302e020100300506032b657004220420', 'hex'), Buffer.alloc(32, seed),
]), format: 'der', type: 'pkcs8' });
const key = syntheticKey(42);
const publicKey = Buffer.from(createPublicKey(key).export({ format: 'jwk' }).x, 'base64url').toString('base64');
// `hostReleases` is opt-in; leaving it out is the plugin-only publisher.
const trust = hostReleases => ({ schemaVersion: 1, publishers: [{ keyId: 'synthetic-only', publicKey,
  allowedPluginIds: ['zero.fixture'], ...(hostReleases === undefined ? {} : { hostReleases }) }] });
const api = () => import('../../../scripts/host-build-manifest.mjs');
const profiles = () => import('../../../scripts/build-profile.mjs');
const cli = (...args) => spawnSync(process.execPath, ['scripts/host-build-manifest.mjs', ...args], { encoding: 'utf8' });
const sha256 = payload => createHash('sha256').update(payload).digest('hex');

// What the Rust example prints for a core build on this machine.
const local = { os: ({ darwin: 'macos', win32: 'windows' })[process.platform] ?? process.platform,
  arch: { arm64: 'aarch64', x64: 'x86_64' }[process.arch] ?? process.arch };
const facts = (overrides = {}) => ({ hostVersion: '0.1.0', profile: 'core', os: local.os, arch: local.arch, debugAssertions: true,
  capabilities: { hostVersion: '0.1.0', apiVersion: '1.0.0', runtimeEnabled: false, officialRuntimeEnabled: true,
    capabilities: [{ id: 'storage.plugin', version: '1.1.0' }, { id: 'screen.capture', version: '1.1.0' }] },
  ...overrides });
const read = async file => JSON.parse(await fs.readFile(file, 'utf8'));

// No flag is the plugin-only publisher; `hostReleases` is opt-in.
async function workspace(t, hostReleases) {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'zero-host-build-synthetic-'));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  const manifestPath = path.join(root, 'host-build.json');
  const trustConfigFile = path.join(root, 'public-trust.json');
  const privateKeyFile = path.join(root, 'synthetic-private.pem');
  await fs.writeFile(trustConfigFile, JSON.stringify(trust(hostReleases)));
  await fs.writeFile(privateKeyFile, key.export({ format: 'pem', type: 'pkcs8' }));
  const create = (readFacts = async () => facts(), output = manifestPath) => api().then(m =>
    m.writeHostBuildManifest({ profile: 'core', version: '0.1.0', arch: process.arch, debug: true, output, readFacts }));
  await create();
  return { root, manifestPath, trustConfigFile, privateKeyFile, create };
}

test('Node reproduces the shared Rust wire bytes and verifies the fixed fixture', async t => {
  const { hostBuildSignaturePayload, hostBuildId, verifyHostBuild } = await api();
  const shared = await read(new URL('../../../tests/fixtures/plugin-publisher/host-build-wire-v1.json', import.meta.url));
  const payload = hostBuildSignaturePayload(shared.manifest);
  assert.equal(payload.length, 179);
  assert.equal(payload.toString('hex'), shared.payloadHex);
  assert.equal(hostBuildId(payload), shared.manifest.buildId);
  assert.equal(shared.manifest.buildId, sha256(payload));

  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'zero-host-build-shared-'));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  const manifestPath = path.join(root, 'shared.json');
  const trustConfigFile = path.join(root, 'trust.json');
  await fs.writeFile(manifestPath, JSON.stringify(shared.manifest));
  await fs.writeFile(trustConfigFile, JSON.stringify(shared.trust));
  const result = await verifyHostBuild({ manifestPath, trustConfigFile });
  assert.equal(result.publisherVerified, true); assert.equal(result.releaseApproved, false);
  assert.equal(cli('verify', manifestPath, '--trust-config', trustConfigFile).status, 0);
});

test('create writes an unsigned manifest that carries exactly what the build reported', async t => {
  const w = await workspace(t, true);
  const manifest = await read(w.manifestPath);
  const { hostBuildSignaturePayload } = await api();
  assert.equal(manifest.schemaVersion, 1);
  assert.equal(manifest.version, '0.1.0'); assert.equal(manifest.profile, 'core');
  assert.equal(manifest.platform, facts().os); assert.equal(manifest.arch, facts().arch);
  assert.equal(manifest.apiVersion, '1.0.0');
  assert.deepEqual(manifest.runtime, { public: false, official: true });
  assert.deepEqual(manifest.capabilities, facts().capabilities.capabilities);
  assert.deepEqual(manifest.notes, { zh: '', en: '' });
  // Unsigned until the maintainer signs; the identity already covers the content.
  assert.equal(manifest.keyId, null); assert.equal(manifest.signature, null);
  assert.equal(manifest.buildId, sha256(hostBuildSignaturePayload(manifest)));
});

test('sign seals the manifest for a publisher with host-release authority', async t => {
  const w = await workspace(t, true);
  const { signHostBuild, verifyHostBuild, hostBuildSignaturePayload } = await api();
  const unsigned = await read(w.manifestPath);
  const result = await signHostBuild({ manifestPath: w.manifestPath, keyId: 'synthetic-only',
    privateKeyFile: w.privateKeyFile, trustConfigFile: w.trustConfigFile });
  assert.equal(result.signedPath, `${w.manifestPath}.signed.json`);
  assert.equal(result.publisherVerified, true); assert.equal(result.releaseApproved, false);
  const signed = result.manifest;
  assert.equal(signed.keyId, 'synthetic-only'); assert.equal(signed.signature.length, 88);
  assert.equal(signed.buildId, unsigned.buildId);
  // The input stays unsigned; the signed copy is a separate file.
  assert.equal((await read(w.manifestPath)).signature, null);
  assert.equal((await verifyHostBuild({ manifestPath: result.signedPath, trustConfigFile: w.trustConfigFile })).manifest.buildId, unsigned.buildId);

  const notesFile = path.join(w.root, 'notes.json');
  await fs.writeFile(notesFile, JSON.stringify({ zh: '修复与改进', en: 'Fixes and improvements' }));
  const notesPath = path.join(w.root, 'with-notes.json');
  await fs.copyFile(w.manifestPath, notesPath);
  const withNotes = await signHostBuild({ manifestPath: notesPath, keyId: 'synthetic-only',
    privateKeyFile: w.privateKeyFile, trustConfigFile: w.trustConfigFile, notesFile });
  assert.equal(withNotes.signedPath, `${notesPath}.signed.json`);
  // Notes are signed content, so adding them is a different build identity.
  assert.notEqual(withNotes.manifest.buildId, unsigned.buildId);
  assert.equal(withNotes.manifest.notes.en, 'Fixes and improvements');
  assert.equal(withNotes.manifest.buildId, sha256(hostBuildSignaturePayload(withNotes.manifest)));
  assert.equal((await verifyHostBuild({ manifestPath: withNotes.signedPath, trustConfigFile: w.trustConfigFile })).manifest.notes.zh, '修复与改进');
});

test('a publisher without host-release authority can neither sign nor vouch', async t => {
  const pluginOnly = await workspace(t);
  const { signHostBuild, verifyHostBuild } = await api();
  await assert.rejects(signHostBuild({ manifestPath: pluginOnly.manifestPath, keyId: 'synthetic-only',
    privateKeyFile: pluginOnly.privateKeyFile, trustConfigFile: pluginOnly.trustConfigFile }), /authorized for host builds/);
  await assert.rejects(fs.stat(`${pluginOnly.manifestPath}.signed.json`), { code: 'ENOENT' });
  // The host's own trust table has no host-release publisher until the maintainer opts in.
  const selfSigned = cli('sign', pluginOnly.manifestPath, '--key-id', 'synthetic-only', '--private-key-file', pluginOnly.privateKeyFile);
  assert.notEqual(selfSigned.status, 0); assert.match(selfSigned.stderr, /authorized for host builds/);

  const authorized = await workspace(t, true);
  const signed = await signHostBuild({ manifestPath: authorized.manifestPath, keyId: 'synthetic-only',
    privateKeyFile: authorized.privateKeyFile, trustConfigFile: authorized.trustConfigFile });
  await fs.writeFile(authorized.trustConfigFile, JSON.stringify(trust(false)));
  await assert.rejects(verifyHostBuild({ manifestPath: signed.signedPath, trustConfigFile: authorized.trustConfigFile }), /authorized for host builds/);
  await fs.writeFile(authorized.trustConfigFile, JSON.stringify(trust('yes')));
  await assert.rejects(verifyHostBuild({ manifestPath: signed.signedPath, trustConfigFile: authorized.trustConfigFile }), /trust configuration/);
});

test('edited content, a swapped signature or a mismatched private key are refused', async t => {
  const w = await workspace(t, true);
  const { signHostBuild, verifyHostBuild, hostBuildSignaturePayload, hostBuildId } = await api();
  const { signedPath } = await signHostBuild({ manifestPath: w.manifestPath, keyId: 'synthetic-only',
    privateKeyFile: w.privateKeyFile, trustConfigFile: w.trustConfigFile });
  const signed = await read(signedPath);

  const edited = { ...signed, capabilities: [{ id: 'storage.plugin', version: '9.9.9' }, ...signed.capabilities.slice(1)] };
  await fs.writeFile(signedPath, JSON.stringify(edited));
  await assert.rejects(verifyHostBuild({ manifestPath: signedPath, trustConfigFile: w.trustConfigFile }), /does not match its content/);
  // Recomputing the identity does not help without the key.
  const resealed = { ...edited, buildId: hostBuildId(hostBuildSignaturePayload(edited)) };
  await fs.writeFile(signedPath, JSON.stringify(resealed));
  await assert.rejects(verifyHostBuild({ manifestPath: signedPath, trustConfigFile: w.trustConfigFile }), /signature/);

  await fs.writeFile(signedPath, JSON.stringify(signed));
  assert.equal((await verifyHostBuild({ manifestPath: signedPath, trustConfigFile: w.trustConfigFile })).manifest.buildId, signed.buildId);
  const flipped = signed.signature[0] === 'A' ? 'B' : 'A';
  await fs.writeFile(signedPath, JSON.stringify({ ...signed, signature: flipped + signed.signature.slice(1) }));
  await assert.rejects(verifyHostBuild({ manifestPath: signedPath, trustConfigFile: w.trustConfigFile }), /signature/);

  const otherKey = path.join(w.root, 'other-private.pem');
  await fs.writeFile(otherKey, syntheticKey(43).export({ format: 'pem', type: 'pkcs8' }));
  await assert.rejects(signHostBuild({ manifestPath: w.manifestPath, keyId: 'synthetic-only',
    privateKeyFile: otherKey, trustConfigFile: w.trustConfigFile }), /does not match trusted publisher public key/);
});

test('the build facts are cross-checked against the packaging inputs', async () => {
  const { readHostBuildFacts } = await api();
  const { resolveBuildProfile } = await profiles();
  let captured;
  const run = (output, status = 0) => (command, args, options) => { captured = { command, args, options }; return { status, stdout: JSON.stringify(output), stderr: '' }; };
  const base = { profile: resolveBuildProfile('core'), version: '0.1.0', arch: process.arch };

  assert.deepEqual(await readHostBuildFacts({ ...base, debug: true, targetDir: '/tmp/target', run: run(facts()) }), facts());
  assert.equal(captured.args.join(' '), 'run --manifest-path src-tauri/Cargo.toml --locked --example host_capabilities --no-default-features --features screen-capture');
  assert.equal(captured.options.env.CARGO_TARGET_DIR, '/tmp/target');

  // A release build must be read from a release example: debug assertions change the facts.
  const release = facts({ debugAssertions: false });
  await readHostBuildFacts({ ...base, debug: false, target: 'aarch64-apple-darwin', run: run(release) });
  assert.match(captured.args.join(' '), / --release --target aarch64-apple-darwin$/);
  // The reader is synchronous on purpose: packaging must not continue without the facts.
  assert.throws(() => readHostBuildFacts({ ...base, debug: false, run: run(facts()) }), /debugAssertions/);

  const expected = facts();
  const other = { profile: 'standard', hostVersion: '0.2.0',
    os: expected.os === 'macos' ? 'windows' : 'macos', arch: expected.arch === 'aarch64' ? 'x86_64' : 'aarch64' };
  for (const [field, value] of Object.entries(other)) {
    assert.throws(() => readHostBuildFacts({ ...base, debug: true, run: run({ ...expected, [field]: value }) }),
      new RegExp(`disagree with the packaging inputs: ${field} is`));
  }
  assert.throws(() => readHostBuildFacts({ ...base, debug: true, run: run(expected, 101) }), /could not be read for this target/);
  assert.throws(() => readHostBuildFacts({ ...base, debug: true, run: () => ({ status: 0, stdout: 'not json' }) }), /did not print JSON/);
  assert.throws(() => readHostBuildFacts({ ...base, debug: true, run: () => ({ status: null, error: new Error('ENOENT') }) }), /Cannot run cargo/);
});
