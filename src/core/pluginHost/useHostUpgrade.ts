import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import type { HostUpgradeConfirmation, HostUpgradeReport } from "./hostUpgrade";

/** `read` is `null` until a host build is offered; release builds have no source yet. */
export const hostUpgradeService = {
  read: () => invoke<HostUpgradeReport | null>("get_host_upgrade_report"),
  confirm: (input: HostUpgradeConfirmation) => invoke<HostUpgradeConfirmation>("confirm_host_upgrade", { input }),
  cancel: () => invoke<void>("cancel_host_upgrade"),
};

export function useHostUpgrade() {
  const [state, setState] = useState<HostUpgradeReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const revision = useRef(0);
  const reload = useCallback(async () => {
    const token = ++revision.current;
    try {
      const result = await hostUpgradeService.read();
      if (revision.current === token) { setState(result); setError(null); }
    } catch (cause) {
      if (revision.current === token) setError(String(cause));
    }
  }, []);
  useEffect(() => {
    let disposed = false;
    // The report is bound to a registry revision and market data, so both invalidate it.
    const subscriptions = ["host-upgrade-changed", "plugin-registry-changed", "plugin-updates-changed"].map(name =>
      listen(name, () => { if (!disposed) void reload(); }));
    void Promise.all(subscriptions).then(() => { if (!disposed) void reload(); })
      .catch(cause => { if (!disposed) setError(String(cause)); });
    return () => {
      disposed = true;
      ++revision.current;
      for (const subscription of subscriptions) void subscription.then(stop => stop(), () => undefined);
    };
  }, [reload]);
  return { state, error, reload };
}
