import { useEffect, useRef, useState } from "react";
import { approval, phaseLabel, reminders, updateReason, type Timing, type UpdateOutcome, type UpdateRequest, type UpdateTarget } from "./pluginUpdates";
import { updateService } from "./usePluginUpdates";
import type { PluginHostController } from "./usePluginHost";

export interface LocalUpdate { target: UpdateTarget; packagePath: string }

interface Props {
  host: PluginHostController;
  zh: boolean;
  local: LocalUpdate | null;
  clearLocal: () => void;
  working: boolean;
  setWorking: (working: boolean) => void;
}

export function PluginUpdatePanel({ host, zh, local, clearLocal, working, setWorking }: Props) {
  const { state, reload, count } = host.updates;
  const [timing, setTiming] = useState<Timing>("idle");
  const [review, setReview] = useState<UpdateRequest[]>([]);
  const [responses, setResponses] = useState<UpdateOutcome[]>([]);
  const [error, setError] = useState("");
  const section = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!local) setReview(current => current.filter(request => !request.packagePath));
    if (local) {
      setReview([{ ...local, timing, downgrade: false }]);
      section.current?.scrollIntoView({ block: "nearest" });
    }
  }, [local, timing]);
  const text = (cn: string, en: string) => zh ? cn : en;
  if (!state) return null;
  const { checks, blocked, candidates, previous } = state;
  const offered = reminders(state);
  function select(targets: UpdateTarget[], downgrade = false) {
    clearLocal();
    setReview(targets.map(target => ({ target, timing, downgrade })));
  }
  async function run(operation: () => Promise<void>) {
    setWorking(true);
    setError("");
    try { await operation(); await reload(); }
    catch (cause) { setError(updateReason(String(cause), zh)); }
    finally { setWorking(false); }
  }
  async function submit(requests: UpdateRequest[]) {
    await run(async () => {
      const results = await updateService.submit(requests);
      setResponses(current => [
        ...current.filter(item => !requests.some(req => req.target.pluginId === item.pluginId)),
        ...results.filter(item => item.phase === "awaitingPermission" || item.phase === "failed"),
      ]);
      if (!results.some(item => item.phase === "awaitingPermission" && item.pluginId === local?.target.pluginId)) clearLocal();
      setReview([]);
      await host.reload();
    });
  }
  const outcomes = [...responses, ...state.outcomes.filter(item => !responses.some(r => r.pluginId === item.pluginId))];
  return <section className="preferences-section plugin-updates" ref={section}>
    <div className="preferences-section-heading">
      <h3>{text("插件更新", "Plugin updates")} ({count})</h3>
      <p>{checks.lastSuccess ? text("上次检查 ", "Last checked ") + new Date(checks.lastSuccess * 1000).toLocaleString(zh ? "zh-CN" : "en") : text("尚未成功检查", "No successful check yet")}
        {checks.retryAt && text(" · 检查失败，保留上次结果", " · Check failed. Previous results retained.")}</p>
    </div>
    <div className="preferences-settings-group">
      {blocked.map(id => <p key={id} role="alert" className="preferences-inline-error">{id} · {text("此版本已被紧急禁用，请更新到安全版本。", "This version is blocked for security. Install a safe update.")}</p>)}
      <label className="preferences-setting-row">
        <span className="preferences-setting-copy"><strong>{text("每 24 小时自动检查", "Check automatically every 24 hours")}</strong>
          <small>{text("安装前会请求确认。也可以随时刷新下方市场。", "Installation requires confirmation. Refresh the market below to check now.")}</small>
        </span>
        <input type="checkbox" role="switch" checked={!checks.paused} disabled={working}
          onChange={event => { const enabled = event.currentTarget.checked; void run(() => updateService.configure({ kind: "automatic", enabled })); }} />
      </label>
      {(candidates.length > 0 || previous.length > 0 || local) && <div className="preferences-section-toolbar">
        <select aria-label={text("切换时机", "Switch version")} value={timing} disabled={working}
          onChange={event => { setTiming(event.target.value === "restart" ? "restart" : "idle"); setReview([]); }}>
          <option value="idle">{text("空闲后切换", "When idle")}</option>
          <option value="restart">{text("下次启动时切换", "On next launch")}</option>
        </select>
        {count > 1 && <button type="button" className="secondary-action" disabled={working || !!checks.market?.stale}
          onClick={() => select(offered)}>{text("全部更新", "Update all")} ({count})</button>}
      </div>}
      {[...candidates, ...previous].map(target => {
        const { pluginId, version } = target;
        const down = previous.includes(target);
        const skipped = checks.skipped[pluginId] === version;
        return <div key={pluginId + version} className="preferences-setting-row">
          <div className="preferences-setting-copy">
            <strong>{pluginId}</strong><small>{host.records.find(r => r.name === pluginId)?.version} → {version}</small>
          </div>
          <div className="preferences-row-actions">
            {!down && <button type="button" disabled={working} className="secondary-action" onClick={() =>
              void run(() => updateService.configure({ kind: "skip", target, skipped: !skipped }))}>
              {skipped ? text("恢复提醒", "Undo skip") : text("跳过此版", "Skip version")}</button>}
            <button type="button" disabled={working || (!down && !!checks.market?.stale)} className="secondary-action"
              onClick={() => select([target], down)}>{down ? text("降级", "Downgrade") : text("更新", "Update")}</button>
          </div>
        </div>;
      })}
      {review.length > 0 && <div className="preferences-setting-row">
        <div className="preferences-setting-copy">
          {review.map(({ target }) => <strong key={target.pluginId} title={target.sha256}>{target.pluginId} {target.version} · {target.sha256.slice(0, 12)}</strong>)}
          <small>{review[0].downgrade ? text("保留当前数据。无法兼容时会取消降级。", "Keep current data. Incompatible downgrades are cancelled.") : text("新增权限将单独请求。", "Additional access will be reviewed separately.")}</small>
        </div>
        <div className="preferences-row-actions">
          <button type="button" className="primary-action" disabled={working} onClick={() => void submit(review)}>{text("确认切换", "Confirm")}</button>
          <button type="button" className="secondary-action" disabled={working} onClick={() => { setReview([]); clearLocal(); }}>{text("取消", "Cancel")}</button>
        </div>
      </div>}
      {outcomes.map(item => <div key={item.pluginId} className="preferences-setting-row" role="status">
        <div className="preferences-setting-copy">
          <strong>{item.pluginId} {item.version} · {phaseLabel(item.phase, zh)}</strong>
          {item.phase === "awaitingPermission" ? <small>{[...item.permissions, ...item.origins].join(", ")}</small> : <small>{updateReason(item.reason, zh)}</small>}
        </div>
        {item.phase === "awaitingPermission" && <div className="preferences-row-actions">
          <button className="primary-action" type="button" disabled={working} onClick={() => {
            const { pluginId, version, sha256, registryRevision } = item;
            const path = local?.target.sha256 === sha256 ? local.packagePath : undefined;
            void submit([approval({ target: { pluginId, version, sha256, registryRevision }, timing, downgrade: false, packagePath: path }, item)]);
          }}>{text("授权并更新", "Allow and update")}</button>
          <button className="secondary-action" type="button" disabled={working} onClick={() => {
            setResponses(current => current.filter(r => r !== item)); clearLocal();
          }}>{text("拒绝", "Decline")}</button>
        </div>}
      </div>)}
      {working && <p className="preferences-empty-copy" role="status">{text("正在处理…", "Working…")}</p>}
      {error && <p className="preferences-inline-error" role="alert">{error}</p>}
    </div>
  </section>;
}
