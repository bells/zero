import type { ResolvedLanguage } from "../preferences/i18n";
import type {
  PluginMarketEntry,
  PluginVersionSelection,
  PluginMarketSnapshot,
  PluginPermission,
  PluginMarketCatalogEntry,
} from "./contracts";

export type PluginChecksumStatus = "verified" | "unsigned";

export interface PluginInstallCard {
  name: string;
  title: string;
  version: string;
  author: string;
  description?: string;
  permissions: PluginPermission[];
  installedVersion?: string;
  isInstalled: boolean;
  checksumStatus: PluginChecksumStatus;
  releaseUrl: string;
}

export interface PluginMarketState {
  selections: PluginVersionSelection[];
  catalog: PluginMarketCatalogEntry[];
  entries: PluginMarketEntry[];
  installCards: PluginInstallCard[];
  isLoading: boolean;
  error: string | null;
  stale: boolean;
  sourceUrl?: string;
  updatedAt?: string;
}

export const INITIAL_PLUGIN_MARKET_STATE: PluginMarketState = {
  catalog: [],
  selections: [],
  entries: [],
  installCards: [],
  isLoading: false,
  error: null,
  stale: false,
};

export function toPluginInstallCards(
  entries: PluginMarketEntry[],
  catalog: PluginMarketCatalogEntry[] = [],
): PluginInstallCard[] {
  const titles = new Map(catalog.map(tool => [tool.name, tool.displayName]));
  return entries.map((entry) => ({
    name: entry.name,
    title: titles.get(entry.name) ?? entry.name,
    version: entry.version,
    author: entry.author,
    description: entry.description,
    permissions: entry.permissions,
    installedVersion: entry.installedVersion,
    isInstalled: Boolean(entry.installedVersion),
    checksumStatus: entry.sha256 ? "verified" : "unsigned",
    releaseUrl: entry.releaseUrl,
  }));
}

export function marketRefreshStarted(
  state: PluginMarketState,
): PluginMarketState {
  return {
    ...state,
    isLoading: true,
    error: null,
  };
}

export function marketRefreshSucceeded(
  snapshot: PluginMarketSnapshot,
): PluginMarketState {
  return {
    catalog: snapshot.catalog ?? [],
    selections: snapshot.selections ?? [],
    entries: snapshot.entries,
    installCards: toPluginInstallCards(snapshot.entries, snapshot.catalog),
    isLoading: false,
    error: null,
    stale: snapshot.stale,
    sourceUrl: snapshot.sourceUrl,
    updatedAt: snapshot.updatedAt,
  };
}

export function marketRefreshFailed(
  state: PluginMarketState,
  error: unknown,
): PluginMarketState {
  return {
    ...state,
    isLoading: false,
    error: errorMessage(error),
    stale: true,
  };
}

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Friendly name for the condition an incompatibility is about. */
export function issueCondition(condition: string, zh: boolean): string {
  return condition === "engines.zero" ? "Zero"
    : condition === "engines.api" ? "API"
    : condition === "platforms" ? (zh ? "平台" : "platform")
    : condition === "runtime" ? (zh ? "运行环境" : "runtime")
    : condition;
}

export function versionSummary(selection: PluginVersionSelection | undefined, language: ResolvedLanguage): string {
  if (!selection) return "";
  const zh = language === "zh-CN";
  const { installedVersion, latest, candidate, issues } = selection;
  const lines: string[] = [];
  if (installedVersion) lines.push(zh ? `已安装 ${installedVersion}` : `Installed ${installedVersion}`);
  if (candidate) {
    lines.push(zh ? `最高兼容版本 ${candidate.version}` : `Highest compatible version ${candidate.version}`);
  } else if (!latest) {
    lines.push(zh ? "暂无可推荐的稳定版" : "No eligible stable release");
  } else if (installedVersion) {
    lines.push(zh ? "暂无兼容更新" : "No compatible update");
  }
  for (const { condition, code, required, actual } of issues) {
    const label = issueCondition(condition, zh);
    const value = actual ?? (code === "runtime.unsupported"
      ? (zh ? "未启用" : "disabled") : (zh ? "缺少此能力" : "missing"));
    lines.push(zh
      ? `${latest?.version} 需要 ${label} ${required}，当前为${value}`
      : `${latest?.version} requires ${label} ${required} (current value is ${value})`);
  }
  return lines.join(" · ");
}
