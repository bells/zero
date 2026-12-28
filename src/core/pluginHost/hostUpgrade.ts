import type { PluginVersionIssue } from "./contracts";
import { issueCondition } from "./pluginMarketModel.js";

// Mirrors Rust `plugins::host_upgrade` on the wire (camelCase).
export type HostImpact = "compatible" | "needsUpdate" | "noCompatible" | "unknown";
export type HostMarketData = "fresh" | "stale" | "unavailable";

export interface HostUpgradeConfirmation {
  targetVersion: string;
  buildId: string;
  registryRevision: number;
}
export interface HostTargetIssue {
  code: string;
  required: string;
  actual: string | null;
}
export interface HostPluginImpact {
  pluginId: string;
  installedVersion: string;
  status: HostImpact;
  candidateVersion: string | null;
  issues: PluginVersionIssue[];
}
/** As current as its `registryRevision` and market data; Rust recomputes it on every read. */
export interface HostUpgradeReport {
  currentVersion: string;
  targetVersion: string | null;
  buildId: string | null;
  verified: boolean;
  targetIssues: HostTargetIssue[];
  notes: { zh: string; en: string };
  registryRevision: number;
  market: HostMarketData;
  plugins: HostPluginImpact[];
  confirmed: HostUpgradeConfirmation | null;
}

/** Only a verified target may be agreed to; a refused one authorizes nothing. */
export function canContinue(report: HostUpgradeReport): boolean {
  return report.verified && report.targetVersion !== null && report.buildId !== null;
}

/** What "continue" agrees to: exactly the report on screen, nothing broader. */
export function confirmation(report: HostUpgradeReport): HostUpgradeConfirmation {
  const { targetVersion, buildId } = report;
  if (!report.verified || targetVersion === null || buildId === null) {
    throw new Error("hostUpgrade.unverified");
  }
  return { targetVersion, buildId, registryRevision: report.registryRevision };
}

export function impactLabel(status: HostImpact, zh: boolean) {
  const labels = {
    compatible: ["升级后可继续使用", "Keeps working after the upgrade"],
    needsUpdate: ["需要更新到兼容版本", "Needs an update"],
    noCompatible: ["暂无兼容版本", "No compatible version yet"],
    unknown: ["无法确定", "Cannot tell yet"],
  };
  return labels[status][zh ? 0 : 1];
}

export function targetIssueLabel(issue: HostTargetIssue, zh: boolean) {
  const labels: Record<string, string[]> = {
    "target.manifest": ["目标构建清单格式无效", "The target build manifest is malformed"],
    "target.build": ["目标构建标识与内容不符", "The target build ID does not match its content"],
    "target.key": ["签名的发布者未获授权描述宿主构建", "The signing publisher is not authorized for host builds"],
    "target.signature": ["目标构建清单缺少有效签名", "The target build manifest has no valid signature"],
    "target.platform": ["目标构建属于其他平台", "The target build is for another platform"],
    "target.arch": ["目标构建属于其他架构", "The target build is for another architecture"],
    "target.profile": ["目标构建属于其他配置", "The target build is for another profile"],
    "target.notNewer": ["目标版本不高于当前版本", "The target version is not newer than the running one"],
  };
  const label = labels[issue.code]?.[zh ? 0 : 1] ?? (zh ? "目标构建无法验证" : "The target build cannot be verified");
  return label + (issue.actual ? ` (${issue.required} → ${issue.actual})` : "");
}

export function marketLabel(market: HostMarketData, zh: boolean) {
  const labels = {
    fresh: ["市场数据是最新的", "Market data is current"],
    stale: ["市场数据已过期，结果可能不准", "Market data is stale; results may be inaccurate"],
    unavailable: ["没有市场数据，无法判断是否有兼容版本", "No market data; compatible releases cannot be checked"],
  };
  return labels[market][zh ? 0 : 1];
}

/** Why the installed version will not run on the target, or why nothing can be said. */
export function impactIssueText(issue: PluginVersionIssue, installedVersion: string, zh: boolean) {
  if (issue.condition === "hostUpgrade") {
    const labels: Record<string, string[]> = {
      "target.unverified": ["目标构建未通过验证", "The target build could not be verified"],
      "market.unavailable": ["没有市场发行记录，无法判断是否有兼容版本", "No market history, so a compatible release cannot be checked for"],
      "version.invalid": ["版本号无法解析", "The version cannot be parsed"],
    };
    return labels[issue.code]?.[zh ? 0 : 1] ?? issue.code;
  }
  const label = issueCondition(issue.condition, zh);
  const target = issue.actual !== null
    ? (zh ? `，目标构建为 ${issue.actual}` : ` (the target build is ${issue.actual})`)
    : issue.code === "runtime.unsupported"
      ? (zh ? "，目标构建未启用该运行时" : " (the target build does not enable that runtime)")
      : (zh ? "，目标构建缺少此能力" : " (the target build is missing it)");
  return zh
    ? `已安装的 ${installedVersion} 需要 ${label} ${issue.required}${target}`
    : `Installed ${installedVersion} requires ${label} ${issue.required}${target}`;
}
