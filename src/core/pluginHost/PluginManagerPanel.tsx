import { useState, type ReactNode } from "react";
import type { TranslationKey } from "../preferences/i18n";
import { preferencesSettingFocusTargetId } from "../preferences/preferencesNavigation";
import type {
  PluginMarketEntry,
  PluginPackageValidationReport,
  PluginPermission,
  PluginRecord,
} from "./contracts";
import { pluginHostService } from "./pluginHostService";
import { HostUpgradePanel } from "./HostUpgradePanel";
import { hostUpgradeService, useHostUpgrade } from "./useHostUpgrade";
import type { HostUpgradeConfirmation } from "./hostUpgrade";
import { versionSummary } from "./pluginMarketModel";
import { PluginUpdatePanel, type LocalUpdate } from "./PluginUpdatePanel";
import { usePluginMarket } from "./usePluginMarket";
import type { PluginHostController } from "./usePluginHost";

type PendingInstall =
  | { kind: "market"; entry: PluginMarketEntry; permissions: PluginPermission[] }
  | { kind: "local"; packagePath: string; publisherSignature?: import("../../sdk/publisher").OfficialPackageSignature; pluginName: string; sha256: string; permissions: PluginPermission[] };

interface ExtensionStatus {
  key: TranslationKey;
  detail?: string;
  tone: "info" | "error" | "success";
}

interface PluginManagerPanelProps {
  language?: import("../preferences/i18n").ResolvedLanguage;
  pluginHost: PluginHostController;
  t: (key: TranslationKey) => string;
}

export function PluginManagerPanel({ pluginHost, t, language = "zh-CN" }: PluginManagerPanelProps) {
  const hasBundledTools = import.meta.env.VITE_ZERO_HAS_BUNDLED_TOOLS;
  const updates = pluginHost.updates.state;
  const market = usePluginMarket(updates?.checks.market);
  const hostUpgrade = useHostUpgrade();
  // Cancelled for one target build; a different offer is shown again.
  const [hostUpgradeDismissed, setHostUpgradeDismissed] = useState<string | null>(null);
  const [localUpdate, setLocalUpdate] = useState<LocalUpdate | null>(null);
  const selections = new Map(market.selections.map(item => [item.pluginId, item]));
  const preinstall = pluginHost.preinstall;
  const restorable = preinstall?.tools.filter(tool => tool.restorable) ?? [];
  const titles = new Map<string, string>([
    ...market.catalog.map(tool => [tool.name, tool.displayName] as const),
    ...pluginHost.records.map(record => [record.name, record.manifest.displayName ?? record.name] as const),
  ]);
  const toolTitle = (id: string) => titles.get(id) ?? id;
  const installedNames = new Set(pluginHost.records.map(record => record.name));
  const legacy = pluginHost.legacy.filter(tool => !installedNames.has(tool.name));
  const [localPackagePath, setLocalPackagePath] = useState("");
  const [validationReport, setValidationReport] = useState<PluginPackageValidationReport | null>(null);
  const [pendingInstall, setPendingInstall] = useState<PendingInstall | null>(null);
  const [status, setStatus] = useState<ExtensionStatus | null>(null);
  const [isWorking, setIsWorking] = useState(false);
  const marketStateKey: TranslationKey = market.isLoading ? "extensions.market.refreshing"
    : !market.sourceUrl ? "extensions.market.notLoaded"
    : market.stale ? "extensions.market.stale" : "extensions.market.ready";
  const diagnostics = [
    pluginHost.error,
    pluginHost.updates.error,
    pluginHost.preinstallError,
    preinstall?.error,
    hostUpgrade.error,
    market.error,
    validationReport?.valid === false ? validationSummary(validationReport) : null,
  ].filter((message): message is string => Boolean(message));

  async function continueHostUpgrade(input: HostUpgradeConfirmation) {
    setIsWorking(true);
    setStatus(null);
    try {
      // Records agreement with this report only; the report is re-read from the host.
      await hostUpgradeService.confirm(input);
      setStatus({ key: "extensions.status.hostUpgradeConfirmed", tone: "success" });
    } catch (error) {
      // Only a changed report is "stale"; an unverifiable or vanished target is an ordinary failure.
      setStatus(String(error).includes("hostUpgrade.stale")
        ? { key: "extensions.status.hostUpgradeStale", tone: "error" }
        : { key: "extensions.status.lifecycleFailed", detail: String(error), tone: "error" });
    } finally {
      setIsWorking(false);
      await hostUpgrade.reload();
    }
  }

  async function cancelHostUpgrade() {
    setIsWorking(true);
    setStatus(null);
    const dismissed = hostUpgrade.state?.buildId ?? null;
    try {
      await hostUpgradeService.cancel();
      setHostUpgradeDismissed(dismissed);
      setStatus({ key: "extensions.status.hostUpgradeCancelled", tone: "info" });
    } catch (error) {
      setStatus({ key: "extensions.status.lifecycleFailed", detail: String(error), tone: "error" });
    } finally {
      setIsWorking(false);
      await hostUpgrade.reload();
    }
  }

  async function refreshMarket() {
    setStatus(null);
    try {
      const snapshot = await market.refresh();
      await pluginHost.updates.reload();
      if (snapshot.stale) {
        setStatus({ key: "extensions.status.marketRefreshFailed", tone: "error" });
        return;
      }
      setStatus({ key: "extensions.status.marketRefreshed", tone: "success" });
    } catch (error) {
      setStatus({ key: "extensions.status.marketRefreshFailed", detail: String(error), tone: "error" });
    }
  }

  async function validateLocalPackage() {
    const packagePath = localPackagePath.trim();
    if (!packagePath) {
      setStatus({ key: "extensions.status.enterPath", tone: "error" });
      return;
    }

    setIsWorking(true);
    setStatus(null);
    try {
      setPendingInstall(null);
      setLocalUpdate(null);
      const report = await pluginHostService.validatePackage({ packagePath });
      setValidationReport(report);
      if (report.valid && report.manifest) {
        const manifest = report.manifest;
        if (report.publisherSignature && pluginHost.records.some(record => record.name === manifest.name && record.protocolManifest)) {
          if (!updates) throw new Error("updates.stale");
          setLocalUpdate({ packagePath, target: { pluginId: manifest.name, version: manifest.version, sha256: report.sha256, registryRevision: updates.registryRevision } });
          return;
        }
        setPendingInstall({
          kind: "local",
          packagePath,
          pluginName: report.manifest.name,
          sha256: report.sha256,
          publisherSignature: report.publisherSignature,
          permissions: report.manifest.permissions,
        });
        setStatus({ key: "extensions.status.packageValid", tone: "success" });
      } else {
        setPendingInstall(null);
        setStatus({ key: "extensions.status.packageInvalid", tone: "error" });
      }
    } catch (error) {
      setStatus({ key: "extensions.status.packageValidationFailed", detail: String(error), tone: "error" });
    } finally {
      setIsWorking(false);
    }
  }

  function requestMarketInstall(entry: PluginMarketEntry) {
    setPendingInstall({ kind: "market", entry, permissions: entry.permissions });
    setStatus({ key: "extensions.status.reviewPermissions", tone: "info" });
  }

  async function confirmInstall() {
    if (!pendingInstall) return;
    setIsWorking(true);
    setStatus({ key: "extensions.status.installing", tone: "info" });
    try {
      if (pendingInstall.kind === "market") {
        await pluginHostService.installMarketPlugin({
          entry: pendingInstall.entry,
          approvedPermissions: pendingInstall.permissions,
          enabled: true,
        });
      } else {
        await pluginHostService.installPluginPackage({
          packagePath: pendingInstall.packagePath,
          expectedSha256: pendingInstall.sha256,
          publisherSignature: pendingInstall.publisherSignature,
          approvedPermissions: pendingInstall.permissions,
          enabled: true,
        });
      }
      setPendingInstall(null);
      setValidationReport(null);
      await pluginHost.reload();
      await market.loadCached().catch(() => undefined);
      setStatus({ key: "extensions.status.installed", tone: "success" });
    } catch (error) {
      setStatus({ key: "extensions.status.installFailed", detail: String(error), tone: "error" });
    } finally {
      setIsWorking(false);
    }
  }

  function declineInstall() {
    setPendingInstall(null);
    setStatus({ key: "extensions.status.cancelled", tone: "info" });
  }

  async function restorePreinstalled() {
    setIsWorking(true);
    setStatus(null);
    try {
      // Each tool commits on its own; a failure never hides the ones restored.
      const result = await pluginHost.restorePreinstalled();
      setStatus(result.failed.length === 0
        ? { key: "extensions.status.preinstalledRestored", tone: "success" }
        : { key: "extensions.status.preinstallPartial", detail: result.failed.map(item => `${item.pluginId}: ${item.reason}`).join("; "), tone: "error" });
    } catch (error) {
      setStatus({ key: "extensions.status.lifecycleFailed", detail: String(error), tone: "error" });
    } finally {
      setIsWorking(false);
    }
  }

  async function runLifecycleAction(
    action: () => Promise<PluginRecord | PluginRecord[] | unknown>,
    successKey: TranslationKey,
  ) {
    setIsWorking(true);
    setStatus(null);
    try {
      await action();
      setStatus({ key: successKey, tone: "success" });
    } catch (error) {
      setStatus({ key: "extensions.status.lifecycleFailed", detail: String(error), tone: "error" });
    } finally {
      setIsWorking(false);
    }
  }

  return (
    <div className="preferences-extension-sections">
      {hostUpgrade.state && hostUpgrade.state.buildId !== hostUpgradeDismissed && <HostUpgradePanel
        report={hostUpgrade.state}
        zh={language === "zh-CN"}
        title={toolTitle}
        working={isWorking}
        onContinue={input => void continueHostUpgrade(input)}
        onCancel={() => void cancelHostUpgrade()}
      />}
      <PluginUpdatePanel host={pluginHost} zh={language === "zh-CN"} local={localUpdate} clearLocal={() => setLocalUpdate(null)} working={isWorking} setWorking={setIsWorking} />
      <ExtensionSection
        id={preferencesSettingFocusTargetId("extensions.market")}
        title={t("extensions.market.title")}
        description={t("extensions.market.description")}
      >
        <div className="preferences-section-toolbar">
          <span className={`preferences-state ${market.stale || !market.sourceUrl ? "neutral" : "success"}`}>
            {t(marketStateKey)}
          </span>
          <button type="button" className="secondary-action" disabled={market.isLoading || isWorking} onClick={() => void refreshMarket()}>
            {t(market.isLoading ? "extensions.market.refreshing" : "extensions.market.refresh")}
          </button>
        </div>

        {market.installCards.length > 0 ? market.installCards.map((card) => (
          <div className="preferences-setting-row" key={`${card.name}@${card.version}`}>
            <div className="preferences-setting-copy">
              <strong>{card.title}</strong>
              <small>
                {card.version} · {t(card.checksumStatus === "verified" ? "extensions.market.verified" : "extensions.market.unsigned")} · {t(card.isInstalled ? "extensions.market.installed" : "extensions.market.notInstalled")}
              </small>
              {selections.has(card.name) && <small>{versionSummary(selections.get(card.name), language)}</small>}
              {card.description ? <small>{card.description}</small> : null}
            </div>
            {!pluginHost.records.some(record => record.name === card.name) && <button
              type="button"
              className="secondary-action"
              disabled={isWorking || market.stale}
              onClick={() => {
                const entry = market.entries.find((candidate) => candidate.name === card.name && candidate.version === card.version);
                if (entry) requestMarketInstall(entry);
              }}
            >
              {t("extensions.action.install")}
            </button>}
          </div>
        )) : market.selections.length === 0 && <p className="preferences-empty-copy">{t("extensions.market.empty")}</p>}
        {market.catalog.filter((tool) => !market.entries.some((entry) => entry.name === tool.name)).map((tool) => (
          <div className="preferences-setting-row" key={tool.name}>
            <div className="preferences-setting-copy">
              <strong>{tool.displayName} <small>v{tool.version}</small></strong>
              <small>{tool.description[language === "zh-CN" ? "zh" : "en"]}</small>
              <small>{versionSummary(selections.get(tool.name), language) || tool.unavailableReason[language === "zh-CN" ? "zh" : "en"]}</small>
            </div>
            <span className="preferences-state neutral">{t(selections.get(tool.name)?.installedVersion ? "extensions.market.installed" : "extensions.market.unavailable")}</span>
          </div>
        ))}
      </ExtensionSection>

      <ExtensionSection
        id={preferencesSettingFocusTargetId("extensions.local")}
        title={t("extensions.local.title")}
        description={t("extensions.local.description")}
      >
        <label className="preferences-setting-row">
          <span className="preferences-setting-copy">
            <strong>{t("extensions.local.path")}</strong>
            <small>{t("extensions.local.pathHint")}</small>
          </span>
          <input
            className="preferences-path-input"
            type="text"
            value={localPackagePath}
            placeholder={t("extensions.local.placeholder")}
            onChange={(event) => { setLocalPackagePath(event.currentTarget.value); setLocalUpdate(null); setPendingInstall(null); }}
          />
        </label>
        <div className="preferences-section-actions">
          <button type="button" className="secondary-action" disabled={isWorking} onClick={() => void validateLocalPackage()}>
            {t("extensions.local.validate")}
          </button>
        </div>
      </ExtensionSection>

      {pendingInstall ? (
        <ExtensionSection title={t("extensions.permission.title")} description={t("extensions.permission.description")}>
          <p className="preferences-permission-summary">
            <strong>{pendingInstall.kind === "market" ? pendingInstall.entry.name : pendingInstall.pluginName}</strong>
            <span>{t("extensions.permission.requests")}: {formatPermissions(pendingInstall.permissions, t)}</span>
          </p>
          <div className="preferences-section-actions">
            <button type="button" className="primary-action" disabled={isWorking} onClick={() => void confirmInstall()}>{t("extensions.permission.approve")}</button>
            <button type="button" className="secondary-action" disabled={isWorking} onClick={declineInstall}>{t("extensions.permission.decline")}</button>
          </div>
        </ExtensionSection>
      ) : null}

      <ExtensionSection
        id={preferencesSettingFocusTargetId("extensions.installed")}
        title={t("extensions.installed.title")}
        description={t("extensions.installed.description")}
      >
        {pluginHost.records.length > 0 || legacy.length > 0 ? <>
        {pluginHost.records.map((record) => (
          <div className="preferences-setting-row" key={record.name}>
            <div className="preferences-setting-copy">
              <strong>{record.manifest.displayName ?? record.name}</strong>
              <small>{record.version} · {record.author}</small>
            </div>
            <div className="preferences-row-actions">
              <button
                type="button"
                className="secondary-action"
                disabled={isWorking || updates?.blocked.includes(record.name)}
                onClick={() => void runLifecycleAction(
                  () => pluginHost.setPluginEnabled({ name: record.name, enabled: record.health === "error" ? true : !record.enabled }),
                  record.health === "error" ? "extensions.status.retryRequested" : record.enabled ? "extensions.status.disabled" : "extensions.status.enabled",
                )}
              >
                {t(record.health === "error" ? "extensions.action.retry" : record.enabled ? "extensions.action.disable" : "extensions.action.enable")}
              </button>
              <button type="button" className="secondary-action danger" disabled={isWorking} onClick={() => void runLifecycleAction(() => pluginHost.uninstallPlugin({ name: record.name }), "extensions.status.uninstalled")}>
                {t("extensions.action.uninstall")}
              </button>
            </div>
          </div>
        ))}
        {legacy.map(tool => (
          <div className="preferences-setting-row" key={`legacy:${tool.name}`}>
            <div className="preferences-setting-copy">
              <strong>{toolTitle(tool.name)}</strong>
              <small>{t(tool.enabled ? "extensions.installed.legacyEnabled" : "extensions.installed.legacyDisabled")}</small>
            </div>
          </div>
        ))}
        </> : <p className="preferences-empty-copy">{t("extensions.installed.empty")}</p>}
      </ExtensionSection>

      <ExtensionSection
        id={preferencesSettingFocusTargetId("extensions.restore")}
        title={t(preinstall ? "extensions.restore.preinstallTitle" : "extensions.restore.title")}
        description={t(preinstall ? "extensions.restore.preinstallDescription" : hasBundledTools ? "extensions.restore.description" : "extensions.restore.unavailable")}
      >
        {preinstall?.tools.map(tool => (
          <div className="preferences-setting-row" key={tool.pluginId}>
            <div className="preferences-setting-copy">
              <strong>{toolTitle(tool.pluginId)}</strong>
              <small>{tool.version} · {t(`extensions.preinstall.state.${tool.state}` as TranslationKey)}</small>
              {tool.reason ? <small className="preferences-inline-error">{tool.reason}</small> : null}
            </div>
          </div>
        ))}
        <div className="preferences-section-actions">
          {preinstall
            ? <button type="button" className="secondary-action" disabled={isWorking || restorable.length === 0} onClick={() => void restorePreinstalled()}>
              {t(restorable.length === 0 ? "extensions.restore.preinstallNothing" : "extensions.restore.preinstallAction")}
            </button>
            : <button type="button" className="secondary-action" disabled={isWorking || !hasBundledTools} onClick={() => void runLifecycleAction(pluginHost.restoreBundledPlugins, "extensions.status.restored")}>
              {t("extensions.restore.action")}
            </button>}
        </div>
      </ExtensionSection>

      <ExtensionSection
        id={preferencesSettingFocusTargetId("extensions.diagnostics")}
        title={t("extensions.diagnostics.title")}
        description={t("extensions.diagnostics.description")}
      >
        {diagnostics.length > 0 ? diagnostics.map((diagnostic) => (
          <p className="preferences-inline-error" role="alert" key={diagnostic}>{diagnostic}</p>
        )) : <p className="preferences-empty-copy">{t("extensions.diagnostics.empty")}</p>}
      </ExtensionSection>

      {status ? (
        <p className={`preferences-operation-status ${status.tone}`} role={status.tone === "error" ? "alert" : "status"} aria-live={status.tone === "error" ? "assertive" : "polite"}>
          {t(status.key)}{status.detail ? `: ${status.detail}` : ""}
        </p>
      ) : null}
    </div>
  );
}

function ExtensionSection({ children, description, id, title }: { children: ReactNode; description: string; id?: string; title: string }) {
  return (
    <section className="preferences-section" id={id} tabIndex={id ? -1 : undefined}>
      <div className="preferences-section-heading"><h3>{title}</h3><p>{description}</p></div>
      <div className="preferences-settings-group">{children}</div>
    </section>
  );
}

function formatPermissions(permissions: PluginPermission[], t: (key: TranslationKey) => string) {
  return permissions.length > 0
    ? permissions.map((permission) => t(`extensions.permission.${permission}` as TranslationKey)).join(", ")
    : t("extensions.permission.none");
}

function validationSummary(report: PluginPackageValidationReport) {
  return report.issues.map((issue) => `${issue.code}: ${issue.message}`).join("; ");
}
