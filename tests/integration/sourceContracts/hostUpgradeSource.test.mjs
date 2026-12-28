import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";

const read = file => fs.readFileSync(file, "utf8");
// Comments describe the guarantees; only code is checked for them.
const code = source => source.split("\n").filter(line => !/^\s*\/\//.test(line)).join("\n");

test("the host upgrade commands are registered and limited to the management window", () => {
  const lib = read("src-tauri/src/lib.rs");
  const commands = read("src-tauri/src/commands/host_upgrade.rs");
  for (const name of ["get_host_upgrade_report", "confirm_host_upgrade", "cancel_host_upgrade"]) {
    assert.ok(lib.includes(`commands::host_upgrade::${name},`), name);
    assert.ok(commands.includes(`pub async fn ${name}(`), name);
  }
  assert.equal((commands.match(/management\(window\.label\(\)\)\?;/g) ?? []).length, 3);
  assert.ok(lib.includes(".manage(plugins::host_upgrade::HostUpgradeState::default())"));
});

test("the pre-check cannot download or install, and only ever writes the confirmation", () => {
  // Whole words only: `installed_version` is a field, not an installation.
  const sideEffect = /\b(reqwest|fetch_market_json|downloads?|install(s|ed|ing)?|updater)\b/i;
  const module = code(read("src-tauri/src/plugins/host_upgrade.rs"));
  assert.doesNotMatch(module, sideEffect);
  const commands = code(read("src-tauri/src/commands/host_upgrade.rs"));
  assert.doesNotMatch(commands, sideEffect);
  assert.equal((commands.match(/\.set\(Some\(/g) ?? []).length, 1);
  assert.equal((commands.match(/\.set\(None\)/g) ?? []).length, 1);
  // Confirming re-reads the target and the registry instead of trusting the caller.
  assert.match(commands, /host_upgrade::current\(app\)\?\.ok_or\("hostUpgrade\.unavailable"\)\?/);
  assert.match(commands, /host_upgrade::confirm\(&target, &report, &input\)\?/);
});

test("a release build has no target source and the development preview is debug-only", () => {
  const module = read("src-tauri/src/plugins/host_upgrade.rs");
  assert.match(module, /#\[cfg\(debug_assertions\)\]\nfn development_manifest\(\)[^{]*\{[\s\S]*?ZERO_DEV_HOST_BUILD/);
  assert.match(module, /#\[cfg\(not\(debug_assertions\)\)\]\nfn development_manifest\(\)[^{]*\{\s*Ok\(None\)/);
});

test("the frontend continues only with the report on screen and cancels through its own command", () => {
  const panel = read("src/core/pluginHost/HostUpgradePanel.tsx");
  const manager = read("src/core/pluginHost/PluginManagerPanel.tsx");
  const hook = read("src/core/pluginHost/useHostUpgrade.ts");
  assert.ok(panel.includes("onContinue(confirmation(report))"));
  assert.ok(panel.includes("disabled={working || !canContinue(report)}"));
  assert.ok(manager.includes("await hostUpgradeService.confirm(input)"));
  assert.ok(manager.includes("await hostUpgradeService.cancel()"));
  assert.ok(manager.includes("hostUpgrade.state.buildId !== hostUpgradeDismissed"));
  for (const name of ["get_host_upgrade_report", "confirm_host_upgrade", "cancel_host_upgrade"]) {
    assert.ok(hook.includes(`"${name}"`), name);
  }
  // The report is bound to the registry revision and the market, so both refresh it.
  assert.ok(hook.includes('"plugin-registry-changed"'));
  assert.ok(hook.includes('"plugin-updates-changed"'));
});

test("packaging writes the unsigned build manifest outside the release assets", () => {
  const packaging = read("scripts/package-desktop.mjs");
  const call = packaging.slice(packaging.indexOf("writeHostBuildManifest({"), packaging.indexOf("hostBuildSeconds"));
  assert.ok(call.includes("'build', 'host-build'"));
  assert.doesNotMatch(call, /'packages'/);
  // The example is read with the profile's own features, never the defaults.
  const manifest = read("scripts/host-build-manifest.mjs");
  assert.ok(manifest.includes("'--no-default-features'"));
  assert.ok(manifest.includes("profile.features.join(',')"));
  assert.ok(read("package.json").includes('"host:build": "node scripts/host-build-manifest.mjs"'));
});
