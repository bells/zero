import type { HostCapability } from "./protocol/contracts";

export interface PluginHostCapabilities {
  hostVersion: string;
  apiVersion: string;
  runtimeEnabled: boolean;
  /** First-party gate: whether a `zero.*` package from a trusted publisher may run. */
  officialRuntimeEnabled: boolean;
  capabilities: HostCapability[];
}
