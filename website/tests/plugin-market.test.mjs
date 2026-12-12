import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { aiIndex } from '../src/content/ai-index.ts';

test('official discovery links the bilingual plugin market', () => {
  const index = aiIndex();
  assert.ok(index.includes('https://www.usezero.cn/plugins/'));
  assert.ok(index.includes('https://www.usezero.cn/en/plugins/'));
});

test('the snapshot follows the published directory independently of source versions', async () => {
  const catalog = JSON.parse(await readFile(new URL('../../market.json', import.meta.url), 'utf8'));
  assert.deepEqual(catalog.catalog.map(tool => tool.name).sort(), ['zero.snap','zero.awake','zero.paper','zero.launch','zero.file'].sort());
  assert.deepEqual(catalog, JSON.parse(await readFile(new URL('../src/content/plugin-market.json', import.meta.url),'utf8')));
  for (const tool of catalog.catalog) {
    const release = catalog.plugins.find(item => item.name === tool.name);
    if (release) assert.equal(tool.version, release.version);
    assert.ok(tool.unavailableReason.zh && tool.unavailableReason.en);
  }
});

test('desktop history projects one stable Paper row and keeps development assets out', async () => {
  const { pluginMarketSchema } = await import('../src/content/plugin-market.ts');
  const { market, shard } = JSON.parse(await readFile(new URL('../../tests/fixtures/plugin-protocol/version-selection.json', import.meta.url), 'utf8'));
  assert.equal(shard.releases.length, 2);
  const parsed = pluginMarketSchema.parse(market);
  assert.deepEqual(parsed.catalog.map(tool => [tool.name,tool.version]), [['zero.paper','1.3.0']]);
  assert.equal(parsed.plugins.length, 1);
  assert.equal(parsed.plugins[0].sha256, shard.releases[0].sha256);
  for (const fields of [{name:'example.paper'},{version:'1.3.0-beta.1'},
    {downloadUrl:'https://github.com/bells/zero/releases/download/plugin-preview-12-1/example.paper-1.3.0.zplugin'}]) {
    assert.equal(pluginMarketSchema.safeParse({...market,plugins:[{...parsed.plugins[0],...fields}]}).success,false);
  }
  assert.equal(pluginMarketSchema.safeParse({...market,plugins:[...parsed.plugins,...parsed.plugins]}).success,false);
});
