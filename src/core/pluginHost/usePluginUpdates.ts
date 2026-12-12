import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import { reminders, type UpdateOutcome, type UpdatePreference, type UpdateRequest, type UpdateStatus } from "./pluginUpdates";

export const updateService = {
  read: () => invoke<UpdateStatus>("get_plugin_updates"),
  configure: (input: UpdatePreference) => invoke<void>("set_plugin_update_preference", { input }),
  submit: (requests: UpdateRequest[]) => invoke<UpdateOutcome[]>("update_plugins", { requests }),
};

export function usePluginUpdates() {
  const [state, setState] = useState<UpdateStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const revision = useRef(0);
  const reload = useCallback(async () => {
    const token = ++revision.current;
    try {
      const result = await updateService.read();
      if (revision.current === token) { setState(result); setError(null); }
    } catch (cause) {
      if (revision.current === token) setError(String(cause));
    }
  }, []);
  useEffect(() => {
    let disposed = false;
    const subscriptions = ["plugin-updates-changed", "plugin-registry-changed"].map(name =>
      listen(name, () => { if (!disposed) void reload(); }));
    void Promise.all(subscriptions).then(() => { if (!disposed) void reload(); })
      .catch(cause => { if (!disposed) setError(String(cause)); });
    return () => {
      disposed = true;
      ++revision.current;
      for (const subscription of subscriptions) void subscription.then(stop => stop(), () => undefined);
    };
  }, [reload]);
  return { state, error, reload, count: reminders(state).length };
}
