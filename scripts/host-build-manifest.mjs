#!/usr/bin/env node
// Host build manifest: what one Zero build offers to plugins. The packaging
// script creates it from the build's own report; signing is a separate, explicit
// step for a publisher key the trust table allows for host builds. Rust
// `plugins/host_upgrade.rs` is the authority for the versioned,
// length-prefixed wire format.
//
//   node scripts/host-build-manifest.mjs create --profile core [--debug] [--target <triple>] --output <file>
//   node scripts/host-build-manifest.mjs sign <host-build.json> --key-id <id> --private-key-file <pem> [--trust-config <json>] [--notes-file <json>]
//   node scripts/host-build-manifest.mjs verify <host-build.json> [--trust-config <json>]
import { spawnSync } from 'node:child_process';
import { createHash, createPrivateKey, createPublicKey, sign, timingSafeEqual, verify } from 'node:crypto';
import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { valid } from 'semver';
import { resolveBuildProfile } from './build-profile.mjs';
import {
  base64Bytes, boundedFile, exactFields, publishExclusive,
  strictJson, trustedHostReleasePublishers,
} from './plugin-packages/publisher.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const EXAMPLE = 'host_capabilities';
const MAX_METADATA_BYTES = 16 * 1024;
const MAX_MANIFEST_BYTES = 64 * 1024;
const MAX_NOTES_CHARS = 8 * 1024;
const FIELDS = ['schemaVersion', 'version', 'buildId', 'platform', 'arch', 'profile', 'apiVersion', 'runtime', 'capabilities', 'notes', 'keyId', 'signature'];
const PLATFORMS = ['macos', 'windows'];
const ARCHS = ['aarch64', 'x86_64'];
// Node reports its own names; Rust and target triples report these.
const RUST_ARCH = { arm64: 'aarch64', x64: 'x86_64' };
const keyIdValid = value => typeof value === 'string' && /^[a-zA-Z0-9._-]{1,128}$/.test(value);
const protocolVersion = value => typeof value === 'string' && value.length <= 256 && valid(value) !== null;
// Mirrors Rust capabilities::valid_capability_id.
const capabilityIdValid = id => typeof id === 'string' && id.length > 0 && id.length <= 128 && /^[a-z]/.test(id)
  && id.split(/[._-]/).every(part => part !== '' && /^[a-z0-9]+$/.test(part));
// Node names its own platform; Rust's std::env::consts::OS is what the example prints.
const platformName = () => ({ darwin: 'macos', win32: 'windows' })[process.platform] ?? process.platform;
const rustArch = value => RUST_ARCH[value] ?? value;

function shape(manifest) {
  const invalid = () => { throw new Error('Malformed host build manifest'); };
  if (!manifest || typeof manifest !== 'object' || Array.isArray(manifest)) invalid();
  exactFields(manifest, FIELDS);
  if (manifest.schemaVersion !== 1 || !protocolVersion(manifest.version) || !PLATFORMS.includes(manifest.platform)
    || !ARCHS.includes(manifest.arch) || !['core', 'standard', 'full'].includes(manifest.profile) || !protocolVersion(manifest.apiVersion)) invalid();
  exactFields(manifest.runtime, ['public', 'official']);
  if (typeof manifest.runtime.public !== 'boolean' || typeof manifest.runtime.official !== 'boolean') invalid();
  exactFields(manifest.notes, ['zh', 'en']);
  for (const text of Object.values(manifest.notes)) {
    if (typeof text !== 'string' || [...text].length > MAX_NOTES_CHARS) invalid();
  }
  if (!Array.isArray(manifest.capabilities) || manifest.capabilities.length > 64) invalid();
  const ids = new Set();
  for (const capability of manifest.capabilities) {
    exactFields(capability, ['id', 'version']);
    if (!capabilityIdValid(capability.id) || ids.has(capability.id) || !protocolVersion(capability.version)) invalid();
    ids.add(capability.id);
  }
  for (const field of ['keyId', 'signature']) {
    if (manifest[field] !== null && typeof manifest[field] !== 'string') invalid();
  }
}

/** Same bytes as Rust host_build_signature_payload: no JSON serialization is signed. */
export function hostBuildSignaturePayload(manifest) {
  shape(manifest);
  const schema = Buffer.alloc(4); schema.writeUInt32BE(1);
  const parts = [Buffer.from('zero.host-build-manifest\0'), schema];
  const text = value => {
    const bytes = Buffer.from(value, 'utf8'); const size = Buffer.alloc(4); size.writeUInt32BE(bytes.length);
    parts.push(size, bytes);
  };
  for (const value of [manifest.version, manifest.platform, manifest.arch, manifest.profile, manifest.apiVersion, manifest.notes.zh, manifest.notes.en]) text(value);
  parts.push(Buffer.from([Number(manifest.runtime.public) | (Number(manifest.runtime.official) << 1)]));
  const count = Buffer.alloc(4); count.writeUInt32BE(manifest.capabilities.length); parts.push(count);
  for (const { id, version } of manifest.capabilities) { text(id); text(version); }
  return Buffer.concat(parts);
}

export const hostBuildId = payload => createHash('sha256').update(payload).digest('hex');

/**
 * Runs the Rust example with the build's own features and target, so capability
 * rules exist in one place. Every fact that the packaging inputs also determine
 * is cross-checked; a cross-compiled target cannot be read this way.
 */
export function readHostBuildFacts({
  profile, version, arch, debug = false, target, targetDir, run = spawnSync,
  cargo = process.env.CARGO ?? 'cargo', cwd = root,
}) {
  const args = ['run', '--manifest-path', 'src-tauri/Cargo.toml', '--locked', '--example', EXAMPLE, '--no-default-features'];
  if (profile.features.length) args.push('--features', profile.features.join(','));
  if (!debug) args.push('--release');
  if (target) args.push('--target', target);
  const result = run(cargo, args, {
    cwd, encoding: 'utf8', maxBuffer: 1024 * 1024,
    env: { ...process.env, ...(targetDir ? { CARGO_TARGET_DIR: targetDir } : {}) },
  });
  if (result.error) throw new Error(`Cannot run cargo to read the host build facts: ${result.error.message}`);
  if (result.status !== 0) throw new Error(`The host build facts could not be read for this target:\n${String(result.stderr).trim()}`);
  let facts;
  try { facts = JSON.parse(result.stdout); } catch { throw new Error('The host build example did not print JSON'); }
  const expected = { profile: profile.name, hostVersion: version, os: platformName(), arch: rustArch(arch), debugAssertions: debug };
  for (const [field, value] of Object.entries(expected)) {
    if (facts[field] !== value) {
      throw new Error(`Host build facts disagree with the packaging inputs: ${field} is ${JSON.stringify(facts[field])}, expected ${JSON.stringify(value)}`);
    }
  }
  return facts;
}

/** Unsigned: `keyId` and `signature` stay null until `signHostBuild`. */
export function createHostBuildManifest(facts, notes = {}) {
  const { capabilities } = facts;
  const manifest = {
    schemaVersion: 1, version: facts.hostVersion, buildId: '', platform: facts.os, arch: facts.arch, profile: facts.profile,
    apiVersion: capabilities.apiVersion,
    runtime: { public: capabilities.runtimeEnabled, official: capabilities.officialRuntimeEnabled },
    capabilities: capabilities.capabilities.map(({ id, version }) => ({ id, version })),
    notes: { zh: notes.zh ?? '', en: notes.en ?? '' }, keyId: null, signature: null,
  };
  manifest.buildId = hostBuildId(hostBuildSignaturePayload(manifest));
  return manifest;
}

export async function writeHostBuildManifest({ profile, version, arch, debug = false, target, targetDir, output, readFacts = readHostBuildFacts }) {
  const resolved = resolveBuildProfile(profile);
  const manifest = createHostBuildManifest(await readFacts({ profile: resolved, version, arch, debug, target, targetDir }));
  await fs.mkdir(path.dirname(output), { recursive: true });
  await fs.writeFile(output, `${JSON.stringify(manifest, null, 2)}\n`);
  return manifest;
}

async function readManifest(manifestPath) {
  return strictJson(await boundedFile(manifestPath, MAX_MANIFEST_BYTES));
}

function verifyEnvelope(manifest, publishers) {
  const payload = hostBuildSignaturePayload(manifest);
  if (hostBuildId(payload) !== manifest.buildId) throw new Error('Host build ID does not match its content');
  const publisher = publishers.find(entry => entry.keyId === manifest.keyId);
  if (!publisher) throw new Error('Publisher key is not authorized for host builds by the selected public configuration');
  if (!verify(null, payload, publisher.key, base64Bytes(manifest.signature, 64))) throw new Error('Invalid Ed25519 publisher signature');
}

/** Only an explicit invocation reads a user-selected private key file. */
export async function signHostBuild({ manifestPath, keyId, privateKeyFile, trustConfigFile, notesFile } = {}) {
  if (!keyIdValid(keyId) || typeof privateKeyFile !== 'string' || !privateKeyFile) throw new Error('Explicit keyId and privateKeyFile are required');
  const publishers = await trustedHostReleasePublishers(trustConfigFile);
  const publisher = publishers.find(entry => entry.keyId === keyId);
  if (!publisher) throw new Error('Publisher key is not authorized for host builds by the selected public configuration');
  let manifest = await readManifest(manifestPath);
  shape(manifest);
  if (notesFile) {
    const notes = strictJson(await boundedFile(notesFile, MAX_METADATA_BYTES));
    exactFields(notes, ['zh', 'en']);
    manifest = { ...manifest, notes: { zh: notes.zh, en: notes.en } };
  }
  manifest = { ...manifest, keyId, signature: null };
  const payload = hostBuildSignaturePayload(manifest);
  manifest = { ...manifest, buildId: hostBuildId(payload) };
  let privateKey;
  let privateBytes;
  try {
    privateBytes = await boundedFile(privateKeyFile, MAX_METADATA_BYTES);
    privateKey = createPrivateKey(privateBytes);
  } catch { throw new Error('Cannot load private key: expected a bounded PEM private key file (16 KiB limit)'); }
  finally { privateBytes?.fill(0); }
  if (privateKey.asymmetricKeyType !== 'ed25519') throw new Error('Private key algorithm must be Ed25519');
  const derived = Buffer.from(createPublicKey(privateKey).export({ format: 'jwk' }).x, 'base64url');
  if (!timingSafeEqual(derived, publisher.bytes)) throw new Error('Private key does not match trusted publisher public key');
  manifest = { ...manifest, signature: sign(null, payload, privateKey).toString('base64') };
  verifyEnvelope(manifest, publishers);
  const signedPath = `${manifestPath}.signed.json`;
  await publishExclusive(signedPath, Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`));
  return { signedPath, manifest, publisherVerified: true, releaseApproved: false };
}

/** Public-only verification; no private key is needed. */
export async function verifyHostBuild({ manifestPath, trustConfigFile } = {}) {
  const manifest = await readManifest(manifestPath);
  verifyEnvelope(manifest, await trustedHostReleasePublishers(trustConfigFile));
  return { manifestPath, manifest, publisherVerified: true, releaseApproved: false };
}

async function main() {
  const usage = 'Usage: node scripts/host-build-manifest.mjs create --profile <core|standard|full> [--debug] [--target <triple>] --output <file>\n       node scripts/host-build-manifest.mjs sign <host-build.json> --key-id <id> --private-key-file <pem> [--trust-config <public-json>] [--notes-file <json>]\n       node scripts/host-build-manifest.mjs verify <host-build.json> [--trust-config <public-json>]';
  const [command, positional, ...rest] = process.argv.slice(2);
  const flags = { '--profile': 'profile', '--target': 'target', '--output': 'output', '--key-id': 'keyId',
    '--private-key-file': 'privateKeyFile', '--trust-config': 'trustConfigFile', '--notes-file': 'notesFile' };
  // `create` reads the build; `sign` and `verify` name one manifest file.
  const allowed = command === 'create' ? ['--profile', '--debug', '--target', '--output']
    : command === 'sign' ? ['--key-id', '--private-key-file', '--trust-config', '--notes-file']
      : command === 'verify' ? ['--trust-config'] : null;
  if (!allowed) throw new Error(usage);
  const manifestPath = command === 'create' ? null : positional;
  if (command !== 'create' && (!manifestPath || manifestPath.startsWith('--'))) throw new Error(usage);
  const args = command === 'create' ? [positional, ...rest].filter(value => value !== undefined) : rest;
  const options = {};
  for (let index = 0; index < args.length; index += 1) {
    const flag = args[index];
    if (flag === '--debug') { options.debug = true; continue; }
    const field = flags[flag]; const value = args[index + 1];
    if (!allowed.includes(flag) || !value || value.startsWith('--') || Object.hasOwn(options, field)) throw new Error(usage);
    options[field] = value;
    index += 1;
  }
  let result;
  if (command === 'create') {
    if (!options.profile || !options.output) throw new Error(usage);
    const profile = resolveBuildProfile(options.profile);
    const version = JSON.parse(await fs.readFile(path.join(root, 'package.json'), 'utf8')).version;
    result = await writeHostBuildManifest({
      profile: profile.name, version, debug: options.debug === true, target: options.target,
      arch: options.target?.split('-')[0] ?? process.arch, output: path.resolve(options.output),
    });
  } else {
    result = command === 'sign'
      ? await signHostBuild({ ...options, manifestPath })
      : await verifyHostBuild({ ...options, manifestPath });
  }
  console.log(JSON.stringify(result, null, 2));
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { await main(); }
  catch (error) {
    // Do not print crypto exception stacks or private key inputs.
    console.error(error instanceof Error ? error.message : 'Host build operation failed');
    process.exitCode = 1;
  }
}
