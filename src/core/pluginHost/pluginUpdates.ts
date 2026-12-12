import type { PluginMarketSnapshot, PluginPermission } from "./contracts";

export interface UpdateTarget {
  pluginId: string;
  version: string;
  sha256: string;
  registryRevision: number;
}
export type Timing = "idle" | "restart";
export interface UpdateRequest {
  target: UpdateTarget;
  timing: Timing;
  packagePath?: string;
  downgrade: boolean;
  approvedPermissions?: PluginPermission[];
  approvedOrigins?: string[];
}
export interface UpdateOutcome extends UpdateTarget {
  phase: "awaitingPermission" | "waitingIdle" | "waitingRestart" | "awaitingActivation" | "committed" | "rolledBack" | "failed";
  reason: string;
  permissions: PluginPermission[];
  origins: string[];
}
export interface UpdateStatus {
  registryRevision: number;
  checks: {
    paused: boolean;
    lastSuccess: number | null;
    retryAt: number | null;
    skipped: Record<string, string>;
    market: PluginMarketSnapshot | null;
  };
  candidates: UpdateTarget[];
  previous: UpdateTarget[];
  blocked: string[];
  outcomes: UpdateOutcome[];
}
export type UpdatePreference =
  | { kind: "automatic"; enabled: boolean }
  | { kind: "skip"; target: UpdateTarget; skipped: boolean };

export function reminders(state: UpdateStatus | null) {
  return state?.candidates.filter(t => state.checks.skipped[t.pluginId] !== t.version) ?? [];
}

export function approval(request: UpdateRequest, outcome: UpdateOutcome): UpdateRequest {
  const { pluginId, version, sha256 } = request.target;
  if (outcome.phase !== "awaitingPermission" || pluginId !== outcome.pluginId ||
      version !== outcome.version || sha256 !== outcome.sha256 || request.downgrade) {
    throw new Error("updates.stale");
  }
  return {
    ...request, target: { pluginId, version, sha256, registryRevision: outcome.registryRevision },
    approvedPermissions: outcome.permissions, approvedOrigins: outcome.origins,
  };
}

export function phaseLabel(phase: UpdateOutcome["phase"], zh: boolean) {
  const labels = {
    awaitingPermission: ["需要单独授权", "Review additional access"],
    waitingIdle: ["等待任务结束和窗口关闭", "Waiting for tasks to finish and windows to close"],
    waitingRestart: ["下次启动时切换", "Queued for next launch"],
    awaitingActivation: ["已安装，首次启用时验证", "Installed, verification on first enable"],
    committed: ["已切换版本", "Version changed"],
    rolledBack: ["已恢复原版本", "Previous version restored"],
    failed: ["更新失败", "Update failed"],
  };
  return labels[phase][zh ? 0 : 1];
}

export function updateReason(reason: string, zh: boolean) {
  const labels: Record<string, string[]> = {
    "updates.data": ["目标版本无法安全读取当前数据", "The target cannot safely read your current data"],
    "updates.stale": ["安装或候选已变化，请重新检查", "Installation or candidate changed. Check again."],
    "updates.blocked": ["此版本已被禁用或缺少授权", "This version is blocked or lacks permission"],
    "updates.permission": ["降级需要已撤销的权限", "Downgrade requires revoked access"],
    "updates.version": ["请选择更高版本", "Choose a newer version"],
    "updates.digest": ["该版本的摘要已变化", "The digest for this version changed"],
    "updates.identity": ["包身份或摘要不匹配", "Package identity or digest mismatch"],
    "updates.activation": ["激活验证失败", "Activation check failed"],
    "updates.recovery": ["无法恢复。数据已保留，下次启动时重试", "Recovery pending. Data retained for the next launch."],
    "updates.interrupted": ["切换时意外退出", "Interrupted during update"],
  };
  return labels[reason]?.[zh ? 0 : 1] ?? reason;
}
