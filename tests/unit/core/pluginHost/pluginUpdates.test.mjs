import assert from "node:assert/strict";
import test from "node:test";
import { approval, phaseLabel, reminders } from "/private/tmp/zero-tests/core/pluginHost/pluginUpdates.js";

const target = { pluginId: "zero.paper", sha256: "a".repeat(64), version: "1.2.0", registryRevision: 4 };
test("skip is reversible, version specific and never hides a security warning", () => {
  const state = { candidates: [target], blocked: [target.pluginId], checks: { skipped: {} } };
  assert.deepEqual(reminders(state), [target]);
  state.checks.skipped[target.pluginId] = target.version;
  assert.deepEqual(reminders(state), []);
  assert.deepEqual(state.blocked, [target.pluginId]);
  state.candidates = [{ ...target, version: "1.2.1" }];
  assert.equal(reminders(state).length, 1);
  state.candidates = [target];
  delete state.checks.skipped[target.pluginId];
  assert.equal(reminders(state).length, 1);
});
test("permission review binds one verified target and preserves the offline source", () => {
  const request = { target, timing: "idle", packagePath: "test.zplugin", downgrade: false };
  const outcome = { ...target, phase: "awaitingPermission", permissions: ["files.export"], origins: ["https://www.bing.com"] };
  const result = approval(request, outcome);
  assert.equal(result.packagePath, request.packagePath);
  assert.deepEqual(result.approvedPermissions, outcome.permissions);
  assert.deepEqual(result.approvedOrigins, outcome.origins);
  assert.throws(() => approval(request, {...outcome, sha256: "b".repeat(64)}));
  assert.throws(() => approval({...request, downgrade:true}, outcome));
  for (const phase of ["awaitingPermission","waitingIdle","waitingRestart","awaitingActivation","committed","rolledBack","failed"]) {
    assert.match(phaseLabel(phase,true), /[一-龥]/);
    assert.match(phaseLabel(phase,false), /^[A-Z]/);
  }
});
