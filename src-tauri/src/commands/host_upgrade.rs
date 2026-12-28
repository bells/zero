//! Thin handlers. The pre-check itself lives in `plugins::host_upgrade` and is
//! read-only; only the in-memory confirmation is ever written here.
use tauri::{AppHandle, Manager, WebviewWindow};

use super::plugins::{management, run_plugin_worker};
use crate::plugins::host_upgrade::{
    self, HostUpgradeConfirmation, HostUpgradeReport, HostUpgradeState,
};

#[tauri::command]
pub async fn get_host_upgrade_report(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<Option<HostUpgradeReport>, String> {
    management(window.label())?;
    run_plugin_worker(app, |app| {
        host_upgrade::current(app).map(|current| current.map(|(_, report)| report))
    })
    .await
}

#[tauri::command]
pub async fn confirm_host_upgrade(
    app: AppHandle,
    window: WebviewWindow,
    input: HostUpgradeConfirmation,
) -> Result<HostUpgradeConfirmation, String> {
    management(window.label())?;
    run_plugin_worker(app, move |app| {
        let (target, report) = host_upgrade::current(app)?.ok_or("hostUpgrade.unavailable")?;
        let confirmed = host_upgrade::confirm(&target, &report, &input)?;
        app.state::<HostUpgradeState>()
            .set(Some(confirmed.clone()))?;
        host_upgrade::notify(app);
        Ok(confirmed)
    })
    .await
}

#[tauri::command]
pub async fn cancel_host_upgrade(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    management(window.label())?;
    run_plugin_worker(app, move |app| {
        app.state::<HostUpgradeState>().set(None)?;
        host_upgrade::notify(app);
        Ok(())
    })
    .await
}
