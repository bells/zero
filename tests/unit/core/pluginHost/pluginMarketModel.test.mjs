import assert from "node:assert/strict";
import test from "node:test";
import { readFile } from "node:fs/promises";
import { createPluginHostService } from "/private/tmp/zero-tests/core/pluginHost/pluginHostServiceCore.js";
import {
  INITIAL_PLUGIN_MARKET_STATE,
  marketRefreshFailed,
  marketRefreshStarted,
  marketRefreshSucceeded,
  toPluginInstallCards,
  versionSummary,
} from "/private/tmp/zero-tests/core/pluginHost/pluginMarketModel.js";

const marketEntry = {
  name: "clipboard-helper",
  version: "0.1.0",
  author: "watson",
  repository: "https://github.com/watson/clipboard-helper",
  releaseUrl: "https://github.com/watson/clipboard-helper/releases/tag/v0.1.0",
  downloadUrl: "https://github.com/watson/clipboard-helper/releases/download/v0.1.0/clipboard-helper.zplugin",
  permissions: ["clipboard.read"],
  description: "Clipboard helper",
};

test("maps market entries to install cards with install and checksum state", () => {
  const cards = toPluginInstallCards([
    {
      ...marketEntry,
      installedVersion: "0.1.0",
      sha256: "0".repeat(64),
    },
  ]);

  assert.deepEqual(cards, [
    {
      name: "clipboard-helper",
      title: "clipboard-helper",
      version: "0.1.0",
      author: "watson",
      description: "Clipboard helper",
      permissions: ["clipboard.read"],
      installedVersion: "0.1.0",
      isInstalled: true,
      checksumStatus: "verified",
      releaseUrl: "https://github.com/watson/clipboard-helper/releases/tag/v0.1.0",
    },
  ]);
});

test("refresh success clears errors and preserves stale flag from snapshot", () => {
  const loading = marketRefreshStarted(INITIAL_PLUGIN_MARKET_STATE);
  const next = marketRefreshSucceeded({
    sourceUrl: "https://github.com/bells/zero/market.json",
    schemaVersion: 1,
    updatedAt: "2026-06-21T00:00:00Z",
    entries: [marketEntry],
    stale: false,
  });

  assert.equal(loading.isLoading, true);
  assert.equal(next.isLoading, false);
  assert.equal(next.error, null);
  assert.equal(next.stale, false);
  assert.equal(next.installCards.length, 1);
});

test("refresh failure keeps cached cards and marks market stale", () => {
  const current = marketRefreshSucceeded({
    sourceUrl: "https://github.com/bells/zero/market.json",
    schemaVersion: 1,
    entries: [marketEntry],
    stale: false,
  });

  const failed = marketRefreshFailed(current, new Error("network unavailable"));

  assert.equal(failed.isLoading, false);
  assert.equal(failed.stale, true);
  assert.equal(failed.error, "network unavailable");
  assert.deepEqual(failed.installCards, current.installCards);
});

test("unpublished catalog tools stay visible without becoming install candidates", () => {
  const catalog = [{ name: "zero.awake", displayName: "Awake", version: "0.1.0",
    description: { zh: "防休眠", en: "Keep awake" },
    unavailableReason: { zh: "插件包尚未发布", en: "Package not published" } }];
  const state = marketRefreshSucceeded({ sourceUrl: "https://example.test/market.json", schemaVersion: 1,
    entries: [], catalog, stale: false });
  assert.deepEqual(state.catalog, catalog);
  assert.deepEqual(state.installCards, []);
  assert.deepEqual(marketRefreshFailed(state, new Error("offline")).catalog, catalog);
});

test("published development entries use their catalog names", () => {
  const entry = {...marketEntry, name: "example.snap", sha256: "a".repeat(64)};
  const tool = {
    name: entry.name, displayName: "Snap (Preview)", version: entry.version,
    description: {zh: "截图", en: "Capture"},
    unavailableReason: {zh: "Core 开发预览", en: "Core development preview"},
  };
  assert.equal(toPluginInstallCards([entry], [tool])[0].title, "Snap (Preview)");
  assert.equal(toPluginInstallCards([entry])[0].title, "example.snap");
});

test("shared Rust selection responses preserve the digest, build-specific issues and no-update state", async () => {
  const { cases } = JSON.parse(await readFile("tests/fixtures/plugin-protocol/version-selection.json", "utf8"));
  const messages = [];
  for (const { selection } of cases) {
    const service = createPluginHostService(async command => {
      assert.equal(command, "refresh_plugin_market");
      return { entries: [], schemaVersion: 1, stale: false, selections: [selection] };
    });
    const state = marketRefreshSucceeded(await service.refreshMarket());
    assert.deepEqual(state.selections, [selection]);
    assert.deepEqual(marketRefreshFailed(state, "offline").selections, [selection]);
    messages.push(["zh-CN", "en-US"].map(locale => versionSummary(state.selections[0], locale)));
  }
  assert.match(messages[0][0], /最高兼容版本 1.2.0.*1.3.0 需要 Zero >=0.2.0 <0.3.0.*0.1.5/);
  assert.match(messages[0][1], /compatible version 1.2.0.*1.3.0 requires Zero/);
  assert.match(messages[1][0], /system.wallpaper.*缺少此能力/);
  assert.match(messages[1][1], /system.wallpaper.*missing/);
  assert.deepEqual(messages[2], ["已安装 1.3.0 · 暂无兼容更新", "Installed 1.3.0 · No compatible update"]);
});
