use super::transaction::{owner, rebind};
use super::*;
use crate::plugins::{
    background_runtime,
    lifecycle::LifecycleCoordinator,
    package::{
        download_package_to_staging, prepare_plugin_package_with_authority,
        PluginPackageDownloadRequest,
    },
    web_assets::WebSessions,
};
use checks::UpdateChecks;
use std::time::{Duration, Instant};

fn busy(app: &tauri::AppHandle, id: &str) -> bool {
    // There is no reliable cross-package dirty bit. Every live view protects
    // its edits, even when hidden. Native effects can outlive their window.
    #[cfg(all(target_os = "macos", feature = "file-engine", debug_assertions))]
    if app
        .state::<crate::plugins::document_runtime::DocumentState>()
        .busy(id)
    {
        return true;
    }
    app.state::<WebSessions>()
        .0
        .lock()
        .map(|s| s.busy(id))
        .unwrap_or(true)
        || app
            .state::<crate::plugins::media_runtime::NativeMediaState>()
            .busy(id)
        || app
            .state::<crate::services::power_lease::PowerLeaseState>()
            .busy(id)
}

// This window can load only staged assets and report ready. No Bridge grant,
// background delivery or UI is available before the journal commits.
fn activate(app: &tauri::AppHandle, r: &PluginRecord, revision: u64) -> Result<(), String> {
    let m = r.protocol_manifest.as_ref().ok_or("updates.identity")?;
    let view = m.contributes.views.first().ok_or("updates.activation")?;
    let identity = owner(r)?;
    let state = app.state::<WebSessions>();
    let info = state
        .0
        .lock()
        .map_err(|_| "session.lock")?
        .issue(
            crate::plugins::session::SessionOwner {
                plugin_id: r.name.clone(),
                version: r.version.clone(),
                root: identity.root,
                digest: identity.digest,
                permissions: vec![],
                revision,
                view_id: view.id.clone(),
            },
            Instant::now(),
        )
        .map_err(|e| e.code)?;
    let label = format!("plugin-{}", info.session_id);
    let result = (|| {
        let url = format!("zero-plugin://{}/{}", info.session_id, m.main);
        let script = include_str!("../web_bootstrap.js").replace(
            "__ZERO_SESSION_BINDING__",
            &serde_json::to_string(&info).map_err(io_error)?,
        );
        let _window = tauri::WebviewWindowBuilder::new(
            app,
            &label,
            tauri::WebviewUrl::CustomProtocol(url.parse().map_err(io_error)?),
        )
        .visible(false)
        .focused(false)
        .initialization_script(format!("window.__ZERO_UPDATE_PROBE__ = true;{script}"))
        .on_navigation(move |u| u.as_str() == url)
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .build()
        .map_err(io_error)?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            match state
                .0
                .lock()
                .map_err(|_| "session.lock")?
                .is_activated(&info.session_id)
            {
                Some(true) => return Ok(()),
                None => break,
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        Err("updates.activation".into())
    })();
    state
        .0
        .lock()
        .map_err(|_| "session.lock")?
        .close_window(&label);
    if let Some(window) = app.get_webview_window(&label) {
        crate::services::surface_activity::destroy_surface(&window).map_err(io_error)?;
    }
    result
}

fn validate_activation(r: &PluginRecord, registry: &PluginRegistry) -> Result<(), String> {
    if registry.updates.blocked(&r.name, &r.version)
        || effective_health(r) == PluginHealth::Incompatible
    {
        return Err("updates.blocked".into());
    }
    Ok(())
}
fn complete(
    app: &tauri::AppHandle,
    r: &PluginRecord,
    first_enable: bool,
    scheduler: Option<&crate::plugins::scheduler::Scheduler>,
) -> Result<Outcome, String> {
    let id = &r.name;
    let state = app.state::<PluginRegistryState>();
    let result = (|| {
        let (j, root, revision) = state.with_registry(|reg| {
            validate_activation(r, reg)?;
            Ok((
                reg.updates.recovery.get(id).ok_or("updates.stale")?.clone(),
                reg.plugin_data_root(id),
                reg.revision(),
            ))
        })?;
        if r.enabled || first_enable {
            j.migration.apply(&root, false)?;
            activate(app, r, revision)?;
            rebind(scheduler, &j.old, r)?;
        }
        state.with_registry(|reg| reg.finish_switch(id, first_enable))
    })();
    match result {
        Ok(outcome) => Ok(outcome),
        Err(reason) => state.with_registry(|reg| reg.rollback(id, scheduler, &reason)),
    }
}

pub fn enable_if_pending(app: &tauri::AppHandle, id: &str) -> Result<bool, String> {
    let state = app.state::<PluginRegistryState>();
    let Some(r) = state.with_registry(|reg| {
        if !reg.updates.recovery.get(id).is_some_and(|j| j.disabled) {
            return Ok(None);
        }
        let r = reg.current(id)?.clone();
        validate_activation(&r, reg)?;
        let previous = reg.updates.clone();
        reg.updates
            .recovery
            .get_mut(id)
            .ok_or("updates.stale")?
            .disabled = false;
        if let Err(e) = reg.save() {
            reg.updates = previous;
            return Err(e);
        }
        Ok(Some(r))
    })?
    else {
        return Ok(false);
    };
    let outcome = complete(app, &r, true, None)?;
    publish(app, id);
    if outcome.phase != Phase::Committed {
        return Err(outcome.reason);
    }
    Ok(true)
}

fn attempt(app: &tauri::AppHandle, p: &Pending) -> Result<Option<Outcome>, String> {
    let id = &p.target.plugin_id;
    if busy(app, id) {
        return Ok(None);
    }
    let state = app.state::<PluginRegistryState>();
    let (archive, intake, root) = state.with_registry(|reg| {
        Ok((
            reg.archive_path(id, &p.target.sha256)?,
            reg.intake_root(),
            reg.plugin_data_root(id),
        ))
    })?;
    let prepared = prepare_plugin_package_with_authority(&archive, &intake, Some(&p.signature))
        .map_err(|e| e.message)?;

    app.state::<LifecycleCoordinator>().run(id, || {
        let pause = background_runtime::pause_updates(app, id)?;
        let scheduler = pause.scheduler.as_deref();
        if busy(app, id) || scheduler.is_some_and(|s| s.busy(id)) {
            return Ok(None);
        }
        let migration = data::Migration::plan(&root, &prepared.extracted_root)?;
        let checks = app.state::<UpdateChecks>().snapshot()?;
        if p.market.is_some()
            && !checks
                .candidate(&p.installed)
                .is_some_and(|e| p.target.matches(e))
        {
            return Err("updates.stale".into());
        }
        // No views/workers can be admitted while this plugin gate is held.
        app.state::<WebSessions>()
            .0
            .lock()
            .map_err(|_| "session.lock")?
            .revoke(id);
        // Pinned images and recognition jobs belong to the generation being replaced.
        #[cfg(all(target_os = "macos", feature = "screen-capture"))]
        crate::plugins::capture_runtime::revoke_plugin(app, id);
        let r = state.with_registry(|reg| reg.begin_switch(p, prepared, migration))?;
        complete(app, &r, false, scheduler).map(Some)
    })
}
fn drain(app: &tauri::AppHandle, p: Pending) -> Result<Outcome, String> {
    let id = &p.target.plugin_id;
    let state = app.state::<PluginRegistryState>();
    let outcome = match attempt(app, &p) {
        Ok(Some(outcome)) => outcome,
        Ok(None) => {
            let handle = app.clone();
            let pending = p.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(5)).await;
                tauri::async_runtime::spawn_blocking(move || {
                    if handle
                        .state::<PluginRegistryState>()
                        .read_registry(|reg| {
                            reg.updates.pending.get(&pending.target.plugin_id) == Some(&pending)
                        })
                        .unwrap_or(false)
                    {
                        if let Err(e) = drain(&handle, pending) {
                            eprintln!("Plugin update retry failed: {e}");
                        }
                    }
                });
            });
            return Ok(p.target.result(Phase::WaitingIdle, ""));
        }
        Err(reason) => {
            let failure = p.target.result(Phase::Failed, &reason);
            state.with_registry(|reg| {
                if reg.updates.pending.get(id) == Some(&p) {
                    let old = reg.updates.clone();
                    reg.updates.pending.remove(id);
                    reg.updates.outcomes.insert(id.clone(), failure.clone());
                    if let Err(e) = reg.save() {
                        reg.updates = old;
                        return Err(e);
                    }
                    reg.prune_archives(id);
                }
                Ok(())
            })?;
            failure
        }
    };
    publish(app, id);
    Ok(outcome)
}

type Review = (
    PluginRecord,
    Option<PluginMarketEntry>,
    Option<OfficialPackageSignature>,
);
async fn install(
    app: tauri::AppHandle,
    request: Request,
    review: Review,
) -> Result<Outcome, String> {
    let (installed, market, signature) = review;
    let t = &request.target;
    let (intake, cached) = app.state::<PluginRegistryState>().with_registry(|reg| {
        Ok((
            reg.intake_root(),
            reg.archive_path(&t.plugin_id, &t.sha256)?,
        ))
    })?;
    let mut cleanup = None;
    let path = if let Some(entry) = &market {
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).map_err(io_error)?;
        let stage =
            std::env::temp_dir().join(format!("zero-update-{:x}", u128::from_ne_bytes(nonce)));
        let download = download_package_to_staging(
            &PluginPackageDownloadRequest {
                download_url: entry.download_url.clone(),
                sha256: Some(t.sha256.clone()),
            },
            &stage,
        )
        .await
        .map_err(|e| e.message)?;
        cleanup = Some(stage);
        download.staged_path
    } else if request.downgrade {
        cached
    } else {
        PathBuf::from(request.package_path.as_ref().ok_or("updates.path")?)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let signature = match signature {
            Some(s) => s,
            None => crate::plugins::publisher::read_signature_sidecar(&PathBuf::from(format!(
                "{}.signature.json",
                path.display()
            )))?,
        };
        let prepared = prepare_plugin_package_with_authority(&path, &intake, Some(&signature));
        if let Some(stage) = cleanup {
            let _ = fs::remove_dir_all(stage);
        }
        let prepared = prepared.map_err(|e| e.message)?;
        let id = installed.name.clone();
        let (outcome, pending) = app.state::<LifecycleCoordinator>().run(&id, || {
            app.state::<PluginRegistryState>().with_registry(|reg| {
                let result = reg.enqueue(request, installed, market, signature, prepared)?;
                Ok((result, reg.updates.pending.get(&id).cloned()))
            })
        })?;
        notify(&app);
        if let Some(p) = pending.filter(|p| p.timing == Timing::Idle) {
            drain(&app, p)
        } else {
            Ok(outcome)
        }
    })
    .await
    .map_err(io_error)?
}

pub async fn submit(app: tauri::AppHandle, requests: Vec<Request>) -> Result<Vec<Outcome>, String> {
    if requests.is_empty() || requests.len() > 32 {
        return Err("updates.batch".into());
    }
    let checks = app.state::<UpdateChecks>().snapshot()?;
    let batch = requests.len() > 1;
    let reviews = app.state::<PluginRegistryState>().read_registry(|reg| {
        requests
            .iter()
            .map(|request| reg.review(request, &checks))
            .collect::<Vec<_>>()
    })?;
    let mut results = vec![];
    for (mut request, review) in requests.into_iter().zip(reviews) {
        if batch {
            request.approved_permissions.clear();
            request.approved_origins.clear();
        }
        let t = request.target.clone();
        let result = match review {
            Ok(review) => install(app.clone(), request, review).await,
            Err(reason) => Err(reason),
        };
        results.push(result.unwrap_or_else(|e| t.result(Phase::Failed, &e)));
    }
    // Other items in the same batch advance the global revision. Bind
    // separate permission review only while this installation is unchanged.
    app.state::<PluginRegistryState>().read_registry(|reg| {
        for result in &mut results {
            if result.phase == Phase::AwaitingPermission
                && reg.updates.unchanged_since(&result.target)
            {
                result.target.registry_revision = reg.revision();
            }
        }
    })?;
    Ok(results)
}
pub fn initialize(app: &tauri::AppHandle) {
    let handle = app.clone();
    checks::start(handle.clone());
    tauri::async_runtime::spawn_blocking(move || {
        if let Ok(list) = handle
            .state::<PluginRegistryState>()
            .read_registry(|reg| reg.updates.pending.values().cloned().collect::<Vec<_>>())
        {
            for p in list {
                if let Err(e) = drain(&handle, p) {
                    eprintln!("Plugin update recovery failed: {e}");
                }
            }
        }
        background_runtime::initialize(&handle);
    });
}
