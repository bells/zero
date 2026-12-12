import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { runPlugin } from '../../../scripts/plugin-packages/plugin.mjs';
import { checkVersion, pluginDirectory, tools } from '../../../scripts/plugin-packages/versions.mjs';

const versions = { snap: '0.2.3', awake: '2.0.1', paper: '1.2.1', launch: '0.12.0', file: '3.0.0' };
const filenames = ['package/manifest.json', 'package/package.json', 'metadata.json'];

async function fixture(t) {
  const base = await fs.mkdtemp(path.join(tmpdir(), 'zero-versions-'));
  t.after(() => fs.rm(base, { recursive: true, force: true }));
  for (const [tool, version] of Object.entries(versions)) {
    const dir = pluginDirectory(tool, base);
    await fs.mkdir(path.join(dir, 'package'), { recursive: true });
    for (const name of filenames) {
      const data = JSON.parse(await fs.readFile(path.join(pluginDirectory(tool), name), 'utf8'));
      await fs.writeFile(path.join(dir, name), JSON.stringify({ ...data, version }));
    }
  }
  return base;
}

test('independent releases reject metadata, manifest, range and tag drift for every tool', async (t) => {
  const base = await fixture(t);
  for (const tool of Object.keys(tools)) {
    const tag = `${tool}-v${versions[tool]}`;
    await checkVersion(tool, tag, base);
    for (const bad of ['v0.1.0', `${tool}-v0.1.0`, 'other-v1.2.1']) {
      await assert.rejects(checkVersion(tool, bad, base), /tag/);
    }
    for (const name of filenames) {
      const file = path.join(pluginDirectory(tool, base), name);
      const original = await fs.readFile(file, 'utf8');
      const data = JSON.parse(original);
      await fs.writeFile(file, JSON.stringify({ ...data, version: '0.0.1' }));
      await assert.rejects(checkVersion(tool, undefined, base), /metadata/);
      if (name.endsWith('manifest.json')) {
        for (const zero of ['*', '>=2.0.0 <1.0.0']) {
          await fs.writeFile(file, JSON.stringify({ ...data, engines: { ...data.engines, zero } }));
          await assert.rejects(checkVersion(tool, undefined, base), /manifest|range/);
        }
      }
      await fs.writeFile(file, original);
    }
  }
});

test('version, check, build and release only prepare the selected package', async (t) => {
  const base = await fixture(t);
  const dir = pluginDirectory('paper', base);
  const pkg = path.join(dir, 'package');
  await fs.cp(path.join(pluginDirectory('paper'), 'package'), pkg, {
    recursive: true,
    filter: (file) => path.basename(file) !== 'node_modules',
  });
  await fs.copyFile(path.join(pluginDirectory('paper'), 'metadata.json'), path.join(dir, 'metadata.json'));
  await fs.symlink(path.resolve('node_modules'), path.join(base, 'node_modules'), 'dir');
  await fs.cp('src/sdk', path.join(base, 'src/sdk'), {
    recursive: true,
    filter: (file) => path.basename(file) !== 'node_modules',
  });
  await fs.copyFile('package.json', path.join(base, 'package.json'));
  const read = async () =>
    Promise.all(
      [
        'package.json',
        ...Object.keys(tools).flatMap((tool) =>
          filenames.map((name) => path.relative(base, path.join(pluginDirectory(tool, base), name))),
        ),
      ].map((file) => fs.readFile(path.join(base, file), 'utf8')),
    );
  const run = (...args) => runPlugin(args, base);
  await run('version', 'paper', '1.2.0');
  const before = await read();
  await assert.rejects(run('version', 'paper', 'v1.2.1'), /semantic/);
  await run('version', 'paper', '1.2.1');
  await run('check', 'paper', 'paper-v1.2.1');
  const { output, sha256 } = await run('build', 'paper');
  assert.deepEqual(await fs.readdir(path.dirname(output)), ['zero.paper-1.2.1.zplugin']);
  const prepared = await run('release', 'paper', 'paper-v1.2.1', output);
  assert.equal(prepared.sha256, sha256);
  assert.equal(prepared.releaseApproved, false);
  assert.equal(prepared.make_latest, 'false');
  assert.deepEqual(
    (await read())
      .filter((text, i) => text !== before[i])
      .map((text) => JSON.parse(text).name)
      .sort(),
    ['@zero/paper', 'zero.paper', 'zero.paper'],
  );
  await assert.rejects(run('release', 'paper', 'paper-v1.2.2', output), /tag/);
  await run('version', 'paper', '1.2.2');
  const renamed = path.join(path.dirname(output), 'zero.paper-1.2.2.zplugin');
  await fs.rename(output, renamed);
  await assert.rejects(run('release', 'paper', 'paper-v1.2.2', renamed), /differs/);
});

test('host and plugin tag routes are disjoint, preview cannot publish from a tag', async () => {
  const workflow = (name) => fs.readFile(`.github/workflows/${name}.yml`, 'utf8');
  const release = await workflow('plugin-release');
  const tags = JSON.parse(release.match(/tags: (\[.*\])/)[1]);
  assert.deepEqual(
    tags,
    Object.keys(tools).map((tool) => `${tool}-v*`),
  );
  assert.deepEqual(
    tags.filter((pattern) => path.matchesGlob('paper-v1.2.1', pattern)),
    ['paper-v*'],
  );
  assert.ok(!tags.some((pattern) => path.matchesGlob('v0.1.0', pattern)));
  assert.match(await workflow('release'), /tags:\s+- "v\*"/);
  assert.match(await workflow('package-plugins'), /push:\s+branches: \[main\]/);
  assert.match(release, /plugin check "\$tool" "\$GITHUB_REF_NAME"/);
  assert.match(release, /extensionHost\/"\$tool"\*\.test.mjs/);
  assert.match(release, /plugin build "\$tool"/);
  assert.doesNotMatch(release, /contents: write|package:desktop|package:plugins|gh release/);
});
