import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  canContinue, confirmation, impactIssueText, impactLabel, marketLabel, targetIssueLabel,
} from "/private/tmp/zero-tests/core/pluginHost/hostUpgrade.js";
import { HostUpgradePanel } from "/private/tmp/zero-tests/core/pluginHost/HostUpgradePanel.js";

// Reports produced by the Rust pre-check; both sides render the same bytes.
const fixture = JSON.parse(fs.readFileSync(new URL("../../../fixtures/plugin-protocol/host-upgrade.json", import.meta.url), "utf8"));
const names = { "zero.snap": "Snap", "zero.paper": "Paper", "zero.file": "File", "zero.launch": "Launch" };
const render = (report, zh, props = {}) => renderToStaticMarkup(createElement(HostUpgradePanel, {
  report, zh, title: id => names[id] ?? id, working: false, onContinue() {}, onCancel() {}, ...props }));
const count = (html, pattern) => (html.match(pattern) ?? []).length;

test("only a verified report can be continued, and it confirms exactly what is on screen", () => {
  const { mixed, unverified, stale } = fixture;
  assert.equal(canContinue(mixed), true);
  assert.deepEqual(confirmation(mixed), { targetVersion: "0.2.0", buildId: mixed.buildId, registryRevision: 7 });
  // A report that already carries a confirmation still describes the same target.
  assert.deepEqual(confirmation(stale), confirmation(mixed));
  assert.equal(canContinue(unverified), false);
  assert.throws(() => confirmation(unverified), /hostUpgrade\.unverified/);
  for (const missing of [{ targetVersion: null }, { buildId: null }, { verified: false }]) {
    const report = { ...mixed, ...missing };
    assert.equal(canContinue(report), false);
    assert.throws(() => confirmation(report), /hostUpgrade\.unverified/);
  }
});

test("labels cover the four plugin results, every target refusal and the market states in both languages", () => {
  const statuses = ["compatible", "needsUpdate", "noCompatible", "unknown"];
  assert.deepEqual(statuses.map(status => impactLabel(status, true)),
    ["升级后可继续使用", "需要更新到兼容版本", "暂无兼容版本", "无法确定"]);
  assert.deepEqual(statuses.map(status => impactLabel(status, false)),
    ["Keeps working after the upgrade", "Needs an update", "No compatible version yet", "Cannot tell yet"]);
  const refusals = {
    "target.manifest": ["目标构建清单格式无效", "The target build manifest is malformed"],
    "target.build": ["目标构建标识与内容不符", "The target build ID does not match its content"],
    "target.key": ["签名的发布者未获授权描述宿主构建", "The signing publisher is not authorized for host builds"],
    "target.signature": ["目标构建清单缺少有效签名", "The target build manifest has no valid signature"],
    "target.platform": ["目标构建属于其他平台", "The target build is for another platform"],
    "target.arch": ["目标构建属于其他架构", "The target build is for another architecture"],
    "target.profile": ["目标构建属于其他配置", "The target build is for another profile"],
    "target.notNewer": ["目标版本不高于当前版本", "The target version is not newer than the running one"],
  };
  for (const [code, [zh, en]] of Object.entries(refusals)) {
    assert.equal(targetIssueLabel({ code, required: "", actual: null }, true), zh, code);
    assert.equal(targetIssueLabel({ code, required: "", actual: null }, false), en, code);
  }
  assert.equal(targetIssueLabel({ code: "target.signature", required: "", actual: null }, true), "目标构建清单缺少有效签名");
  assert.equal(targetIssueLabel({ code: "target.platform", required: "windows", actual: "macos" }, false),
    "The target build is for another platform (windows → macos)");
  // An unknown refusal is still a refusal.
  assert.equal(targetIssueLabel({ code: "target.something.else", required: "", actual: null }, true), "目标构建无法验证");
  assert.deepEqual(["fresh", "stale", "unavailable"].map(state => marketLabel(state, true)),
    ["市场数据是最新的", "市场数据已过期，结果可能不准", "没有市场数据，无法判断是否有兼容版本"]);
  assert.deepEqual(["fresh", "stale", "unavailable"].map(state => marketLabel(state, false)),
    ["Market data is current", "Market data is stale; results may be inaccurate", "No market data; compatible releases cannot be checked"]);
});

test("issue text names the installed version against the target build", () => {
  // Snap keeps working and has nothing to explain.
  const [, paper, file, launch] = fixture.mixed.plugins;
  assert.deepEqual(fixture.mixed.plugins[0].issues, []);
  assert.equal(impactIssueText(paper.issues[0], paper.installedVersion, true),
    "已安装的 1.0.0 需要 Zero >=0.1.3 <0.2.0，目标构建为 0.2.0");
  assert.equal(impactIssueText(file.issues[0], file.installedVersion, false),
    "Installed 0.1.0 requires documents.convert ^1.0.0 (the target build is missing it)");
  assert.equal(impactIssueText(file.issues[0], file.installedVersion, true),
    "已安装的 0.1.0 需要 documents.convert ^1.0.0，目标构建缺少此能力");
  assert.equal(impactIssueText(launch.issues[2], launch.installedVersion, true),
    "没有市场发行记录，无法判断是否有兼容版本");
  assert.equal(impactIssueText(launch.issues[2], launch.installedVersion, false),
    "No market history, so a compatible release cannot be checked for");
  assert.equal(impactIssueText({ code: "runtime.unsupported", condition: "runtime", required: "webview", actual: null }, "0.1.0", false),
    "Installed 0.1.0 requires runtime webview (the target build does not enable that runtime)");
});

test("the panel shows the change and the per-plugin impact, and offers continue and cancel", () => {
  const cases = [
    [true, ["Zero 更新", "可升级到 0.2.0", "已验证", "升级预检查的目标构建", "市场数据是最新的",
      "1 升级后可继续使用", "1 需要更新到兼容版本", "2 暂无兼容版本", "1 无法确定",
      "Snap", "Paper", "已安装 1.0.0 → 可更新到 1.3.0", "File", "zero.legacy",
      // Static markup escapes the range operators.
      "已安装的 1.0.0 需要 Zero &gt;=0.1.3 &lt;0.2.0，目标构建为 0.2.0", "继续升级", "取消",
      "继续只记录你对这份报告的选择，不会下载或安装。"]],
    [false, ["Zero update", "upgrade to 0.2.0", "Verified", "Target build for the upgrade pre-check", "Market data is current",
      "Keeps working after the upgrade", "Needs an update", "No compatible version yet", "Cannot tell yet",
      "Installed 1.0.0 → update to 1.3.0", "Continue", "Cancel",
      "Continuing only records your choice for this report. Nothing is downloaded or installed."]],
  ];
  for (const [zh, expected] of cases) {
    const html = render(fixture.mixed, zh);
    for (const text of expected) assert.ok(html.includes(text), text);
    // Exactly two actions, and continuing is enabled for a verified target.
    assert.equal(count(html, /<button/g), 2);
    assert.match(html, new RegExp(`<button type="button" class="primary-action">${zh ? "继续升级" : "Continue"}</button>`));
  }
});

test("an unverified target is shown as such and cannot be continued", () => {
  const html = render(fixture.unverified, true);
  assert.match(html, /无法验证/);
  assert.match(html, /目标构建清单缺少有效签名/);
  assert.match(html, /<button type="button" class="primary-action" disabled="">继续升级<\/button>/);
  // What was offered is named, but never presented as something this host can upgrade to.
  assert.match(html, /当前 0\.1\.0 → 目标版本 0\.2\.0（未验证）/);
  assert.doesNotMatch(html, /可升级到/);
  assert.match(render(fixture.unverified, false), /Running 0\.1\.0 → offered 0\.2\.0 \(unverified\)/);
  // The running host's capabilities are not substituted: nothing is predicted.
  assert.equal(count(html, /无法确定/g), 6);
  assert.doesNotMatch(html, /升级后可继续使用|需要更新到兼容版本|暂无兼容版本/);
  assert.doesNotMatch(html, /target\.unverified/);
});

test("a confirmed report only offers cancelling it", () => {
  const html = render(fixture.stale, true);
  assert.doesNotMatch(html, /继续升级/);
  assert.match(html, /取消升级/);
  assert.equal(count(html, /<button/g), 1);
  assert.match(html, /已确认这份报告。此构建尚未接入应用内安装，不会下载任何内容。/);
  assert.match(html, /市场数据已过期，结果可能不准/);
});

test("a busy manager disables every action", () => {
  const html = render(fixture.mixed, true, { working: true });
  assert.equal(count(html, /<button type="button" class="[^"]+" disabled="">/g), 2);
  assert.match(html, /正在处理…/);
});
