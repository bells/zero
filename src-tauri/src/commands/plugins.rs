#[tauri::command]
pub fn get_plugin_host_capabilities(
) -> Result<crate::plugins::providers::PluginHostCapabilities, crate::plugins::protocol::PluginError>
{
    Ok(crate::plugins::providers::plugin_host_capabilities())
}

#[tauri::command]
pub fn check_plugin_compatibility(
    input: crate::plugins::protocol::CheckPluginCompatibilityInput,
) -> Result<crate::plugins::protocol::CompatibilityReport, crate::plugins::protocol::PluginError> {
    if input.manifest.to_string().len() > 64 * 1024 {
        return Err(crate::plugins::protocol::PluginError {
            code: "manifest.oversized".into(),
            message: "Manifest exceeds 64 KiB".into(),
            retryable: false,
        });
    }
    Ok(crate::plugins::compatibility::check_manifest(
        &input.manifest,
    ))
}

use tauri::{Emitter, Manager, State};

use crate::plugins::contracts::{
    InstallMarketPluginInput, InstallPluginPackageInput, PluginIdentityInput,
    PluginLifecycleResult, PluginMarketEntry, PluginPackageValidationReport, PluginRecord,
    SetPluginEnabledInput, ValidatePluginPackageInput,
};
use crate::plugins::market::{PluginMarketSnapshot, PluginMarketState};
use crate::plugins::package::{download_package_to_staging, PluginPackageDownloadRequest};
use crate::plugins::registry::PluginRegistryState;

use crate::plugins::updates::{self, checks::UpdateChecks};

/// Only the management window may change update preferences or submit work.
pub(super) fn management(label: &str) -> Result<(), String> {
    if label != "main" {
        return Err("caller.denied".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn refresh_plugin_market(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<PluginMarketSnapshot, String> {
    management(window.label())?;
    app.state::<UpdateChecks>()
        .check(&app, true)
        .await?
        .ok_or("updates.check".into())
}

#[tauri::command]
pub async fn get_plugin_updates(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<updates::Status, String> {
    if window.label() != "tray" {
        management(window.label())?;
    }
    run_plugin_worker(app, |app| {
        let checks = app.state::<UpdateChecks>().snapshot()?;
        app.state::<PluginRegistryState>()
            .read_registry(|r| r.status(checks))
    })
    .await
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Preference {
    Automatic {
        enabled: bool,
    },
    Skip {
        target: updates::Target,
        skipped: bool,
    },
}
#[tauri::command]
pub async fn set_plugin_update_preference(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    input: Preference,
) -> Result<(), String> {
    management(window.label())?;
    run_plugin_worker(app, move |app| {
        let state = app.state::<UpdateChecks>();
        match input {
            Preference::Automatic { enabled } => state.change(|s| s.paused = !enabled)?,
            Preference::Skip { target, skipped } => {
                let checks = state.snapshot()?;
                if !app
                    .state::<PluginRegistryState>()
                    .read_registry(|r| r.status(checks).candidates.contains(&target))?
                {
                    return Err("updates.stale".into());
                }
                state.change(|s| {
                    if skipped {
                        s.skipped.insert(target.plugin_id, target.version);
                    } else {
                        s.skipped.remove(&target.plugin_id);
                    }
                })?;
            }
        }
        updates::notify(app);
        Ok(())
    })
    .await
}
#[tauri::command]
pub async fn update_plugins(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    requests: Vec<updates::Request>,
) -> Result<Vec<updates::Outcome>, String> {
    management(window.label())?;
    updates::submit(app, requests).await
}

#[test]
fn update_commands_require_management_window() {
    assert!(management("main").is_ok());
    for label in [
        "about",
        "tray",
        "plugin-test",
        "zero-file-engine",
        "preferences",
    ] {
        assert!(management(label).is_err());
    }
}

#[tauri::command]
pub fn list_market_plugins(
    state: State<'_, PluginMarketState>,
    registry_state: State<'_, PluginRegistryState>,
) -> Result<Vec<PluginMarketEntry>, String> {
    let mut entries = state.cached_entries().map_err(|error| error.message)?;
    let records = registry_state.with_registry(|registry| Ok(registry.records().to_vec()))?;

    for entry in &mut entries {
        entry.installed_version = records
            .iter()
            .find(|record| record.name == entry.name)
            .map(|record| record.version.clone());
    }

    Ok(entries)
}

#[tauri::command]
pub fn list_plugins(state: State<'_, PluginRegistryState>) -> Result<Vec<PluginRecord>, String> {
    state.with_registry(|registry| Ok(registry.records().to_vec()))
}

#[tauri::command]
pub fn get_plugin_registry_snapshot(
    state: State<'_, PluginRegistryState>,
) -> Result<crate::plugins::protocol::PluginRegistrySnapshot, String> {
    state.with_registry(|r| {
        Ok(crate::plugins::protocol::PluginRegistrySnapshot {
            revision: r.revision(),
            records: r.records().to_vec(),
            legacy: r.legacy_tools(),
        })
    })
}

pub(crate) fn publish_registry(app: &tauri::AppHandle, ids: Vec<String>, reason: &str) {
    #[cfg(target_os = "macos")]
    let _ = crate::services::app_menu::refresh(app);
    if let Ok(revision) = app
        .state::<PluginRegistryState>()
        .with_registry(|r| Ok(r.revision()))
    {
        let _ = app.emit(
            "plugin-registry-changed",
            crate::plugins::protocol::PluginRegistryChanged {
                revision,
                plugin_ids: ids,
                reason: reason.into(),
            },
        );
    }
}

#[tauri::command]
pub async fn validate_plugin_package(
    window: tauri::WebviewWindow,
    input: ValidatePluginPackageInput,
    app: tauri::AppHandle,
) -> Result<PluginPackageValidationReport, String> {
    management(window.label())?;
    run_plugin_worker(app, move |_| {
        let mut report = crate::plugins::package::validate_zplugin_package(std::path::Path::new(
            &input.package_path,
        ))
        .map_err(|e| e.message)?;
        if let Some(manifest) = &report.protocol_manifest {
            if manifest.id.starts_with("zero.") {
                let signature = crate::plugins::publisher::read_signature_sidecar(
                    std::path::Path::new(&format!("{}.signature.json", input.package_path)),
                )?;
                crate::plugins::publisher::verify_web_package_authority(
                    &manifest.id,
                    &manifest.version,
                    &report.sha256,
                    Some(&signature),
                )
                .map_err(|error| error.to_string())?;
                report.publisher_signature = Some(signature);
            }
        }
        crate::plugins::publisher::verify_package_authority(
            &report,
            report.publisher_signature.as_ref(),
        )
        .map_err(|error| error.to_string())?;
        Ok(report)
    })
    .await
}

#[tauri::command]
pub async fn install_plugin_package(
    window: tauri::WebviewWindow,
    input: InstallPluginPackageInput,
    app: tauri::AppHandle,
) -> Result<PluginRecord, String> {
    management(window.label())?;
    run_plugin_worker(app, move |app| {
        let intake = app
            .state::<PluginRegistryState>()
            .with_registry(|registry| Ok(registry.intake_root()))?;
        let prepared = crate::plugins::package::prepare_plugin_package_with_authority(
            std::path::Path::new(&input.package_path),
            &intake,
            input.publisher_signature.as_ref(),
        )
        .map_err(|e| e.message)?;
        let plugin_name = prepared
            .report
            .manifest
            .as_ref()
            .ok_or("Missing package manifest")?
            .name
            .clone();
        let operation_name = plugin_name.clone();
        app.state::<crate::plugins::lifecycle::LifecycleCoordinator>()
            .run(&operation_name, || {
                app.state::<PluginRegistryState>()
                    .with_registry(|r| r.preflight_prepared(&input, None, &prepared))?;
                crate::plugins::web_runtime::revoke(app, &operation_name)
                    .map_err(|error| error.code)?;
                let (record, prior_version) =
                    app.state::<PluginRegistryState>()
                        .with_registry(|registry| {
                            let prior_version = registry
                                .records()
                                .iter()
                                .find(|record| record.name == operation_name)
                                .map(|record| record.version.clone());
                            registry
                                .install_prepared(
                                    input,
                                    crate::plugins::contracts::PluginSource::Local,
                                    None,
                                    prepared,
                                )
                                .map(|record| (record, prior_version))
                        })?;
                let _ = crate::services::status_bar::refresh_status_bar(app);
                let lifecycle_result = crate::plugins::lifecycle::changed(
                    app,
                    &record.name,
                    record.enabled,
                    "installed",
                    prior_version.as_deref(),
                );
                publish_registry(app, vec![record.name.clone()], "changed");
                lifecycle_result?;
                Ok(record)
            })
    })
    .await
}

#[tauri::command]
pub async fn install_market_plugin(
    window: tauri::WebviewWindow,
    input: InstallMarketPluginInput,
    app: tauri::AppHandle,
) -> Result<PluginRecord, String> {
    management(window.label())?;
    let mut nonce = [0_u8; 16];
    getrandom::fill(&mut nonce)
        .map_err(|_| "Could not allocate plugin staging identity".to_string())?;
    let nonce: String = nonce.iter().map(|byte| format!("{byte:02x}")).collect();
    let staging_dir = std::env::temp_dir().join(format!("zero-market-plugin-{nonce}"));
    let download = download_package_to_staging(
        &PluginPackageDownloadRequest {
            download_url: input.entry.download_url.clone(),
            sha256: input.entry.sha256.clone(),
        },
        &staging_dir,
    )
    .await
    .map_err(|error| error.message)?;

    let install_input = InstallPluginPackageInput {
        publisher_signature: input.entry.publisher_signature.clone(),
        expected_sha256: None,
        package_path: download.staged_path.to_string_lossy().into_owned(),
        approved_permissions: input.approved_permissions,
        enabled: input.enabled,
    };

    run_plugin_worker(app, move |app| {
        let intake = app
            .state::<PluginRegistryState>()
            .with_registry(|registry| Ok(registry.intake_root()))?;
        let prepared = crate::plugins::package::prepare_plugin_package_with_authority(
            std::path::Path::new(&install_input.package_path),
            &intake,
            install_input.publisher_signature.as_ref(),
        );
        let _ = std::fs::remove_dir_all(&staging_dir);
        let prepared = prepared.map_err(|e| e.message)?;

        let operation_name = input.entry.name.clone();
        app.state::<crate::plugins::lifecycle::LifecycleCoordinator>()
            .run(&operation_name, || {
                app.state::<PluginRegistryState>().with_registry(|r| {
                    r.preflight_prepared(&install_input, Some(&input.entry), &prepared)
                })?;
                crate::plugins::web_runtime::revoke(app, &operation_name)
                    .map_err(|error| error.code)?;
                let result = app
                    .state::<PluginRegistryState>()
                    .with_registry(|registry| {
                        let prior_version = registry
                            .records()
                            .iter()
                            .find(|record| record.name == operation_name)
                            .map(|record| record.version.clone());
                        registry
                            .install_prepared(
                                install_input,
                                crate::plugins::contracts::PluginSource::Market,
                                Some(&input.entry),
                                prepared,
                            )
                            .map(|record| (record, prior_version))
                    });
                let (record, prior_version) = result?;
                let _ = crate::services::status_bar::refresh_status_bar(app);
                let lifecycle_result = crate::plugins::lifecycle::changed(
                    app,
                    &record.name,
                    record.enabled,
                    "installed",
                    prior_version.as_deref(),
                );
                publish_registry(app, vec![record.name.clone()], "changed");
                lifecycle_result?;
                Ok(record)
            })
    })
    .await
}

#[tauri::command]
pub async fn uninstall_plugin(
    window: tauri::WebviewWindow,
    input: PluginIdentityInput,
    app: tauri::AppHandle,
) -> Result<PluginLifecycleResult, String> {
    management(window.label())?;
    run_plugin_worker(app, move |app| {
        let operation_name = input.name.clone();
        app.state::<crate::plugins::lifecycle::LifecycleCoordinator>()
            .run(&operation_name, || {
                crate::plugins::web_runtime::revoke(app, &input.name)
                    .map_err(|error| error.code)?;
                let result = app
                    .state::<PluginRegistryState>()
                    .with_registry(|registry| registry.uninstall_plugin(&input.name))?;
                let _ = crate::services::status_bar::refresh_status_bar(app);
                let lifecycle_result =
                    crate::plugins::lifecycle::changed(app, &input.name, false, "removed", None);
                publish_registry(app, vec![input.name.clone()], "removed");
                lifecycle_result?;
                Ok(result)
            })
    })
    .await
}

#[tauri::command]
pub async fn set_plugin_enabled(
    window: tauri::WebviewWindow,
    input: SetPluginEnabledInput,
    app: tauri::AppHandle,
) -> Result<PluginRecord, String> {
    management(window.label())?;
    run_plugin_worker(app, move |app| {
        let operation_name = input.name.clone();
        app.state::<crate::plugins::lifecycle::LifecycleCoordinator>()
            .run(&operation_name, || {
                if input.enabled && updates::enable_if_pending(app, &input.name)? {
                    return app.state::<PluginRegistryState>().with_registry(|r| {
                        r.records()
                            .iter()
                            .find(|r| r.name == input.name)
                            .cloned()
                            .ok_or("updates.stale".into())
                    });
                }
                if !input.enabled {
                    crate::plugins::web_runtime::revoke(app, &input.name)
                        .map_err(|error| error.code)?;
                }
                let record = app
                    .state::<PluginRegistryState>()
                    .with_registry(|registry| {
                        registry.set_enabled_and_save(&input.name, input.enabled)
                    })?;
                let _ = crate::services::status_bar::refresh_status_bar(app);
                let lifecycle_result = crate::plugins::lifecycle::changed(
                    app,
                    &record.name,
                    record.enabled,
                    "enabled",
                    None,
                );
                publish_registry(app, vec![record.name.clone()], "changed");
                lifecycle_result?;
                Ok(record)
            })
    })
    .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreinstallFailure {
    pub plugin_id: String,
    pub reason: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreinstallRestoreResult {
    pub installed: Vec<PluginRecord>,
    pub failed: Vec<PreinstallFailure>,
}

#[tauri::command]
pub fn get_preinstall_status(
    window: tauri::WebviewWindow,
    bundle: State<'_, crate::plugins::preinstall::PreinstallBundleState>,
    registry_state: State<'_, PluginRegistryState>,
) -> Result<Option<crate::plugins::preinstall::PreinstallStatus>, String> {
    management(window.label())?;
    let error = bundle.error.clone();
    match bundle.bundle.as_ref() {
        Some(bundle) => registry_state
            .read_registry(|registry| bundle.status(registry, error))
            .map(Some),
        // An unreadable bundle is reported; no bundle at all is simply absent.
        None => match error {
            Some(error) => Err(error),
            None => Ok(None),
        },
    }
}

/// Explicit user action. Installs the tools this build ships that are not
/// installed; it never replaces, enables or downgrades an installed tool.
#[tauri::command]
pub async fn restore_preinstalled_plugins(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<PreinstallRestoreResult, String> {
    management(window.label())?;
    run_plugin_worker(app, move |app| {
        let bundle = app
            .state::<crate::plugins::preinstall::PreinstallBundleState>()
            .bundle
            .clone()
            .ok_or("preinstall.unavailable")?;
        app.state::<crate::plugins::lifecycle::LifecycleCoordinator>()
            .run_many(
                bundle
                    .packages
                    .iter()
                    .map(|package| package.plugin_id.as_str()),
                || {
                    let report = app
                        .state::<PluginRegistryState>()
                        .with_registry(|registry| registry.restore_preinstalled(&bundle))?;
                    let _ = crate::services::status_bar::refresh_status_bar(app);
                    let mut errors = Vec::new();
                    for record in &report.installed {
                        if let Err(error) = crate::plugins::lifecycle::changed(
                            app,
                            &record.name,
                            record.enabled,
                            "restored",
                            None,
                        ) {
                            errors.push(format!("{}: {error}", record.name));
                        }
                    }
                    // The registry committed even if a native adapter fails;
                    // every window must still receive the authoritative revision.
                    publish_registry(
                        app,
                        report.installed.iter().map(|r| r.name.clone()).collect(),
                        "restored",
                    );
                    if !errors.is_empty() {
                        return Err(errors.join("; "));
                    }
                    Ok(PreinstallRestoreResult {
                        installed: report.installed,
                        failed: report
                            .failed
                            .into_iter()
                            .map(|(plugin_id, reason)| PreinstallFailure { plugin_id, reason })
                            .collect(),
                    })
                },
            )
    })
    .await
}

#[tauri::command]
pub async fn restore_bundled_plugins(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Vec<PluginRecord>, String> {
    management(window.label())?;
    run_plugin_worker(app, move |app| {
        let bundled = crate::bundled_metadata::manifests();
        app.state::<crate::plugins::lifecycle::LifecycleCoordinator>()
            .run_many(
                bundled.iter().map(|manifest| manifest.name.as_str()),
                || {
                    let records = app
                        .state::<PluginRegistryState>()
                        .with_registry(|registry| registry.restore_bundled_defaults())?;
                    let _ = crate::services::status_bar::refresh_status_bar(app);
                    let mut errors = Vec::new();
                    let mut restored_ids = Vec::new();
                    for record in records.iter().filter(|record| {
                        record.source == crate::plugins::contracts::PluginSource::Bundled
                    }) {
                        restored_ids.push(record.name.clone());
                        if let Err(error) = crate::plugins::lifecycle::changed(
                            app,
                            &record.name,
                            record.enabled,
                            "restored",
                            None,
                        ) {
                            errors.push(format!("{}: {error}", record.name));
                        }
                    }
                    // The registry has committed even if a native adapter fails;
                    // every window must still receive the authoritative revision.
                    publish_registry(app, restored_ids, "restored");
                    if !errors.is_empty() {
                        return Err(errors.join("; "));
                    }
                    Ok(records)
                },
            )
    })
    .await
}

pub(super) async fn run_plugin_worker<T: Send + 'static>(
    app: tauri::AppHandle,
    operation: impl FnOnce(&tauri::AppHandle) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let mut diagnostic = crate::services::diagnostics::Operation::new(None, "lifecycle");
    let result = (async {
        tauri::async_runtime::spawn_blocking(move || operation(&app))
            .await
            .map_err(|_| "plugin lifecycle worker stopped unexpectedly".to_string())?
    })
    .await;
    diagnostic.finish(&result);
    result
}
