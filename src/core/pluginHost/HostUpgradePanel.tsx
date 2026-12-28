import {
  canContinue, confirmation, impactIssueText, impactLabel, marketLabel, targetIssueLabel,
  type HostImpact, type HostUpgradeConfirmation, type HostUpgradeReport,
} from "./hostUpgrade.js";

interface Props {
  report: HostUpgradeReport;
  zh: boolean;
  /** Display name of a plugin; falls back to its id. */
  title: (pluginId: string) => string;
  working: boolean;
  onContinue: (input: HostUpgradeConfirmation) => void;
  onCancel: () => void;
}

/**
 * Read-only pre-check of one host upgrade. "Continue" only records agreement
 * with this exact report; downloading and installing are not part of it.
 */
export function HostUpgradePanel({ report, zh, title, working, onContinue, onCancel }: Props) {
  const text = (cn: string, en: string) => zh ? cn : en;
  const language = zh ? "zh" : "en";
  const notes = (report.notes[language] || report.notes[zh ? "en" : "zh"])
    .split(/\r?\n/).map(line => line.trim()).filter(Boolean);
  const summary = (["compatible", "needsUpdate", "noCompatible", "unknown"] satisfies HostImpact[])
    .map(status => [status, report.plugins.filter(plugin => plugin.status === status).length] as const)
    .filter(([, count]) => count > 0)
    .map(([status, count]) => `${count} ${impactLabel(status, zh)}`)
    .join(" · ");
  return <section className="preferences-section plugin-updates host-upgrade">
    <div className="preferences-section-heading">
      <h3>{text("Zero 更新", "Zero update")}</h3>
      {/* An unverified target is only what was offered, never something this host can install. */}
      <p>{text("当前 ", "Running ") + report.currentVersion + (report.targetVersion === null
        ? text("，目标版本未知", " with an unknown target")
        : report.verified
          ? text(" → 可升级到 ", " → upgrade to ") + report.targetVersion
          : text(" → 目标版本 ", " → offered ") + report.targetVersion + text("（未验证）", " (unverified)"))}</p>
    </div>
    <div className="preferences-settings-group">
      <div className="preferences-setting-row">
        <div className="preferences-setting-copy">
          <strong>{text("目标构建 ", "Target build ")}{report.buildId?.slice(0, 12) ?? text("未知", "unknown")}</strong>
          {summary && <small>{summary}</small>}
        </div>
        <span className={`preferences-state ${report.verified ? "success" : "error"}`}>
          {report.verified ? text("已验证", "Verified") : text("无法验证", "Unverified")}
        </span>
      </div>
      <p className="preferences-empty-copy">{marketLabel(report.market, zh)}</p>
      {report.targetIssues.map(issue =>
        <p key={issue.code} role="alert" className="preferences-inline-error">{targetIssueLabel(issue, zh)}</p>)}
      {notes.length > 0 && <div className="preferences-setting-row">
        <div className="preferences-setting-copy">
          <strong>{text("变更", "Changes")}</strong>
          {notes.map((line, index) => <small key={index}>{line}</small>)}
        </div>
      </div>}
      {report.plugins.length > 0 && <div className="preferences-setting-row">
        <div className="preferences-setting-copy"><strong>{text("对已安装插件的影响", "Impact on installed plugins")}</strong></div>
      </div>}
      {report.plugins.map(plugin => <div key={plugin.pluginId} className="preferences-setting-row">
        <div className="preferences-setting-copy">
          <strong>{title(plugin.pluginId)}</strong>
          <small>{text("已安装 ", "Installed ") + plugin.installedVersion}{plugin.candidateVersion
            ? text(" → 可更新到 ", " → update to ") + plugin.candidateVersion : ""} · {impactLabel(plugin.status, zh)}</small>
          {plugin.issues.map((issue, index) =>
            <small key={`${issue.code}:${index}`}>{impactIssueText(issue, plugin.installedVersion, zh)}</small>)}
        </div>
      </div>)}
      <div className="preferences-setting-row">
        <div className="preferences-setting-copy">
          <small>{report.confirmed
            ? text("已确认这份报告。此构建尚未接入应用内安装，不会下载任何内容。",
              "Confirmed. In-app installation is not available in this build; nothing is downloaded.")
            : text("继续只记录你对这份报告的选择，不会下载或安装。",
              "Continuing only records your choice for this report. Nothing is downloaded or installed.")}</small>
        </div>
        <div className="preferences-row-actions">
          {!report.confirmed ? <>
            <button type="button" className="primary-action" disabled={working || !canContinue(report)}
              onClick={() => onContinue(confirmation(report))}>{text("继续升级", "Continue")}</button>
            <button type="button" className="secondary-action" disabled={working} onClick={onCancel}>{text("取消", "Cancel")}</button>
          </> : <button type="button" className="secondary-action" disabled={working} onClick={onCancel}>
            {text("取消升级", "Cancel upgrade")}
          </button>}
        </div>
      </div>
      {working && <p className="preferences-empty-copy" role="status">{text("正在处理…", "Working…")}</p>}
    </div>
  </section>;
}
