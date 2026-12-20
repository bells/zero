import assert from "node:assert/strict";
import test from "node:test";
import {
  createPluginHostService,
  PLUGIN_HOST_COMMANDS,
} from "/private/tmp/zero-tests/core/pluginHost/pluginHostServiceCore.js";

test("defines explicit Rust command names for plugin host lifecycle", () => {
  assert.deepEqual(PLUGIN_HOST_COMMANDS, {
    openView: "open_plugin_view",
    checkCompatibility: "check_plugin_compatibility",
    capabilities: "get_plugin_host_capabilities",
    refreshMarket: "refresh_plugin_market",
    listMarketPlugins: "list_market_plugins",
    listPlugins: "list_plugins",
    registrySnapshot: "get_plugin_registry_snapshot",
    validatePackage: "validate_plugin_package",
    installMarketPlugin: "install_market_plugin",
    installPluginPackage: "install_plugin_package",
    uninstallPlugin: "uninstall_plugin",
    setPluginEnabled: "set_plugin_enabled",
    restoreBundledPlugins: "restore_bundled_plugins",
    preinstallStatus: "get_preinstall_status",
    restorePreinstalled: "restore_preinstalled_plugins",
  });
});

test("invokes plugin host commands through the injected bridge", async () => {
  const calls = [];
  const service = createPluginHostService(async (command, args) => {
    calls.push({ command, args });

    if (command === "refresh_plugin_market") {
      return {
        sourceUrl: "https://github.com/bells/zero/market.json",
        schemaVersion: 1,
        entries: [],
        stale: false,
      };
    }

    if (command === "list_market_plugins" || command === "list_plugins" || command === "restore_bundled_plugins") {
      return [];
    }

    if (command === "get_preinstall_status") return null;
    if (command === "restore_preinstalled_plugins") return { installed: [], failed: [] };

    if (command === "validate_plugin_package") {
      return {
        valid: true,
        issues: [],
        packagePath: args.input.packagePath,
        sha256: "0".repeat(64),
      };
    }

    return {
      name: "local-tool",
      version: "0.1.0",
      author: "watson",
      source: "local",
      enabled: true,
      health: "ready",
      manifest: {
        name: "local-tool",
        version: "0.1.0",
        author: "watson",
        main: "dist/index.html",
        permissions: ["ui.message"],
      },
      approvedPermissions: ["ui.message"],
    };
  });

  await service.refreshMarket();
  await service.listMarketPlugins();
  await service.listPlugins();
  await service.validatePackage({ packagePath: "/tmp/local-tool.zplugin" });
  await service.installPluginPackage({
    packagePath: "/tmp/local-tool.zplugin",
    approvedPermissions: ["ui.message"],
    enabled: true,
  });
  await service.installMarketPlugin({
    entry: {
      name: "local-tool",
      version: "0.1.0",
      author: "watson",
      repository: "https://github.com/watson/local-tool",
      releaseUrl: "https://github.com/watson/local-tool/releases/tag/v0.1.0",
      downloadUrl: "https://github.com/watson/local-tool/releases/download/v0.1.0/local-tool.zplugin",
      permissions: ["ui.message"],
    },
    approvedPermissions: ["ui.message"],
  });
  await service.uninstallPlugin({ name: "local-tool" });
  await service.setPluginEnabled({ name: "local-tool", enabled: false });
  await service.restoreBundledPlugins();
  assert.equal(await service.preinstallStatus(), null);
  assert.deepEqual(await service.restorePreinstalled(), { installed: [], failed: [] });

  assert.deepEqual(calls.map((call) => call.command), [
    "refresh_plugin_market",
    "list_market_plugins",
    "list_plugins",
    "validate_plugin_package",
    "install_plugin_package",
    "install_market_plugin",
    "uninstall_plugin",
    "set_plugin_enabled",
    "restore_bundled_plugins",
    "get_preinstall_status",
    "restore_preinstalled_plugins",
  ]);
  assert.deepEqual(calls[3].args, {
    input: { packagePath: "/tmp/local-tool.zplugin" },
  });
  assert.deepEqual(calls[7].args, {
    input: { name: "local-tool", enabled: false },
  });
});

test("compatibility inspection forwards the raw manifest without granting execution", async () => {
  const input = { manifest: { schemaVersion: 2 } };
  const expected = { compatible: false, profile: "web-v1", hostVersion: "0.1.0", apiVersion: "1.0.0", issues: [] };
  const service = createPluginHostService(async (command, args) => {
    assert.equal(command, "check_plugin_compatibility");
    assert.deepEqual(args, { input });
    return expected;
  });
  assert.deepEqual(await service.checkCompatibility(input), expected);
});

test("host capability inspection returns actual providers without changing lifecycle", async () => {
  const expected = {
    hostVersion: "0.1.0", apiVersion: "1.0.0", runtimeEnabled: false, officialRuntimeEnabled: true,
    capabilities: [{ id: "storage.plugin", version: "1.0.0" }],
  };
  const calls = [];
  const service = createPluginHostService(async (command, args) => {
    calls.push({ command, args });
    return expected;
  });
  assert.deepEqual(await service.capabilities(), expected);
  assert.deepEqual(calls, [{ command: "get_plugin_host_capabilities", args: undefined }]);
});
