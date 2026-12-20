//! Installs the Snap development archive in a disposable registry and checks the
//! host-owned pinned-image window and the native text-recognition path.
//!
//! Build and run in debug on macOS:
//! `cargo run --example snap_package_smoke --no-default-features --features screen-capture -- \
//!   build/plugin-tools/preview/example.snap-0.1.0.zplugin tests/fixtures/ocr <disposable-root>`
//! with `ZERO_PLUGIN_WEB_DEV=1`. It opens real windows on the current desktop.
//! It never takes a screenshot and never writes the clipboard.
#[cfg(not(all(target_os = "macos", feature = "screen-capture", debug_assertions)))]
fn main() {
    panic!("Build the macOS smoke with --no-default-features --features screen-capture in debug");
}

#[cfg(all(target_os = "macos", feature = "screen-capture", debug_assertions))]
mod macos {
    use serde_json::{json, Value};
    use std::collections::HashMap;
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::thread;
    use std::time::{Duration, Instant};
    use tauri::{AppHandle, Manager, WebviewWindow};
    use zero_lib::plugins::{
        capture_runtime::development,
        contracts::{InstallPluginPackageInput, PluginPermission},
        invoke_gate,
        package::validate_zplugin_package,
        protocol::{PluginInvokeInput, PluginRequest, PluginResponse, PluginSessionInfo},
        registry::{PluginRegistry, PluginRegistryState},
        web_assets, web_runtime,
    };

    const PLUGIN: &str = "example.snap";
    const PIN_LABEL: &str = "plugin-pin-";
    static SEQUENCE: AtomicUsize = AtomicUsize::new(0);

    /// Results reported by scripts evaluated inside the real WebViews. The
    /// application command gate stays in force for every other command.
    #[derive(Default)]
    struct Probes(Mutex<HashMap<String, String>>);

    #[tauri::command]
    fn smoke_report(
        window: WebviewWindow,
        state: tauri::State<'_, Probes>,
        probe: String,
        value: String,
    ) {
        if window.label().starts_with("plugin-") {
            state.0.lock().unwrap().insert(probe, value);
        }
    }

    fn request(session: &PluginSessionInfo, method: &str, payload: Value) -> PluginRequest {
        PluginRequest {
            protocol_version: "1.0.0".into(),
            request_id: format!("smoke-{}", SEQUENCE.fetch_add(1, Ordering::Relaxed)),
            session_id: session.session_id.clone(),
            generation: session.generation,
            method: method.into(),
            payload,
        }
    }

    /// Goes through the real admission path of `plugin_invoke`.
    fn call(
        app: &AppHandle,
        window: &WebviewWindow,
        request: PluginRequest,
    ) -> Result<Value, String> {
        let input = PluginInvokeInput { request };
        match tauri::async_runtime::block_on(web_runtime::plugin_invoke(
            input,
            window.clone(),
            app.clone(),
        )) {
            Ok(PluginResponse::Success { value, .. }) => Ok(value),
            Ok(PluginResponse::Failure { error, .. }) | Err(error) => Err(error.code),
        }
    }

    fn wait_for<T>(what: &str, read: impl Fn() -> Option<T>) -> Result<T, String> {
        let deadline = Instant::now() + Duration::from_secs(40);
        loop {
            if let Some(value) = read() {
                return Ok(value);
            }
            if Instant::now() >= deadline {
                return Err(format!("Timed out waiting for {what}"));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn pin_windows(app: &AppHandle) -> Vec<WebviewWindow> {
        let mut windows: Vec<_> = app
            .webview_windows()
            .into_iter()
            .filter(|(label, _)| label.starts_with(PIN_LABEL))
            .map(|(_, window)| window)
            .collect();
        windows.sort_by_key(|window| window.label().to_owned());
        windows
    }

    fn report(window: &WebviewWindow, probe: &str, expression: &str) {
        let script = format!(
            "void (async () => {{ const report = value => window.__TAURI_INTERNALS__.invoke('smoke_report', {{probe: '{probe}', value: String(value)}}); try {{ report(await ({expression})); }} catch (error) {{ report('error: ' + error); }} }})();"
        );
        let _ = window.eval(&script);
    }

    fn probe(app: &AppHandle, name: &str) -> Result<String, String> {
        wait_for(&format!("probe {name}"), || {
            app.state::<Probes>().0.lock().unwrap().get(name).cloned()
        })
    }

    fn pinned_png(fixture: &[u8]) -> Result<Vec<u8>, String> {
        let image = image::load_from_memory(fixture).map_err(|_| "fixture decode")?;
        let mut bytes = Cursor::new(Vec::new());
        image
            .crop_imm(0, 0, 600, 200)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .map_err(|_| "fixture crop encode")?;
        Ok(bytes.into_inner())
    }

    fn verify_pin(
        app: &AppHandle,
        window: &WebviewWindow,
        session: &PluginSessionInfo,
        capture_id: &str,
        png: &[u8],
    ) -> Result<WebviewWindow, String> {
        let lease = call(
            app,
            window,
            request(
                session,
                "screen.prepareCaptureExport",
                json!({"captureId": capture_id, "action": "pin"}),
            ),
        )?;
        let lease_id = lease["leaseId"]
            .as_str()
            .ok_or("missing pin lease")?
            .to_owned();
        let commit = |lease_id: String| {
            web_runtime::upload_capture(
                app.clone(),
                window.label().to_owned(),
                request(
                    session,
                    "screen.commitCaptureExport",
                    json!({"leaseId": lease_id}),
                ),
                lease_id,
                png.to_vec(),
            )
        };
        match tauri::async_runtime::block_on(commit(lease_id.clone()))
            .map_err(|error| error.code)?
        {
            PluginResponse::Success { value, .. } => {
                assert_eq!(value, json!({"cancelled": false}));
            }
            PluginResponse::Failure { error, .. } => return Err(error.code),
        }
        let reused = tauri::async_runtime::block_on(commit(lease_id));
        assert!(
            matches!(reused, Ok(PluginResponse::Failure { .. })),
            "a pin lease must be single-use"
        );
        let pin = wait_for("the pinned image window", || pin_windows(app).pop())?;
        assert!(pin.is_always_on_top().unwrap_or(false));
        assert!(!pin.is_decorated().unwrap_or(true));
        assert!(!pin.is_resizable().unwrap_or(true));
        let scale = pin.scale_factor().unwrap_or(1.0);
        let size = pin.inner_size().map_err(|error| error.to_string())?;
        let (width, height) = (size.width as f64 / scale, size.height as f64 / scale);
        assert_eq!(
            (width as u32, height as u32),
            (600, 230),
            "image plus title bar"
        );
        let image = format!("pin-image:{}", pin.label());
        wait_for("the pinned image pixels", || {
            report(
                &pin,
                &image,
                "document.getElementById('pin-image').naturalWidth",
            );
            app.state::<Probes>()
                .0
                .lock()
                .unwrap()
                .get(&image)
                .filter(|width| width.as_str() == "600")
                .cloned()
        })?;
        Ok(pin)
    }

    fn verify_ocr(
        app: &AppHandle,
        window: &WebviewWindow,
        session: &PluginSessionInfo,
        capture_id: &str,
    ) -> Result<(), String> {
        let capability = call(
            app,
            window,
            request(session, "screen.ocrCapability", json!({})),
        )?;
        assert_eq!(
            capability["available"], true,
            "macOS Vision must be compiled"
        );
        assert!(capability["languages"]
            .as_array()
            .is_some_and(|languages| languages.iter().any(|l| l == "en-US")));
        let region = json!({"x": 0, "y": 0, "width": 1400, "height": 400});
        let outside = call(
            app,
            window,
            request(
                session,
                "screen.startCaptureOcr",
                json!({"captureId": capture_id, "region": {"x": 1390, "y": 0, "width": 20, "height": 20}}),
            ),
        )
        .unwrap_err();
        assert_eq!(outside, "ocr.invalidInput");

        let started = call(
            app,
            window,
            request(
                session,
                "screen.startCaptureOcr",
                json!({"captureId": capture_id, "region": region}),
            ),
        )?;
        let job_id = started["jobId"]
            .as_str()
            .ok_or("missing OCR job")?
            .to_owned();
        let job = wait_for("recognition", || {
            let job = call(
                app,
                window,
                request(session, "screen.captureOcrStatus", json!({"jobId": job_id})),
            )
            .ok()?;
            (job["status"] != "recognizing").then_some(job)
        })?;
        assert_eq!(job["status"], "completed", "{job}");
        assert_eq!(job["error"], Value::Null);
        // Recognized text is asserted here and never printed or logged.
        let text = job["result"]["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|line| line["text"].as_str().unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            text.contains("Zero OCR synthetic page"),
            "heading not recognized"
        );
        call(
            app,
            window,
            request(session, "screen.clearCaptureOcr", json!({"jobId": job_id})),
        )?;
        assert_eq!(
            call(
                app,
                window,
                request(session, "screen.captureOcrStatus", json!({"jobId": job_id}))
            )?,
            Value::Null,
            "a cleared job is gone"
        );

        let started = call(
            app,
            window,
            request(
                session,
                "screen.startCaptureOcr",
                json!({"captureId": capture_id, "region": region}),
            ),
        )?;
        let job_id = started["jobId"]
            .as_str()
            .ok_or("missing OCR job")?
            .to_owned();
        call(
            app,
            window,
            request(session, "screen.cancelCaptureOcr", json!({"jobId": job_id})),
        )?;
        let cancelled = loop {
            let job = call(
                app,
                window,
                request(session, "screen.captureOcrStatus", json!({"jobId": job_id})),
            )?;
            if job["status"] != "recognizing" {
                break job;
            }
            thread::sleep(Duration::from_millis(50));
        };
        assert_eq!(cancelled["status"], "cancelled", "{cancelled}");
        assert_eq!(cancelled["result"], Value::Null);
        Ok(())
    }

    fn verify(app: &AppHandle, fixture_root: &Path) -> Result<(), String> {
        let fixture =
            std::fs::read(fixture_root.join("bilingual.png")).map_err(|e| e.to_string())?;
        let session = tauri::async_runtime::block_on(web_runtime::open_plugin_view(
            web_runtime::OpenPluginViewInput {
                plugin_id: PLUGIN.into(),
                view_id: format!("{PLUGIN}.main"),
            },
            app.clone(),
        ))
        .map_err(|error| error.code)?;
        let window = app
            .get_webview_window(&format!("plugin-{}", session.session_id))
            .ok_or("Missing installed plugin window")?;
        // The installed package itself reports once its capture control is live.
        wait_for("the installed Snap view", || {
            report(
                &window,
                "view-ready",
                "document.querySelector('#capture:not([disabled])') !== null",
            );
            app.state::<Probes>()
                .0
                .lock()
                .unwrap()
                .get("view-ready")
                .cloned()
        })?;
        eprintln!("SNAP_QA view {PLUGIN} rendered");
        report(
            &window,
            "view-host-command",
            "window.__TAURI_INTERNALS__.invoke('plugin_pin_close').then(() => 'allowed', error => 'denied: ' + error)",
        );
        let denied = probe(app, "view-host-command")?;
        assert!(
            denied.starts_with("denied"),
            "an installed view must not close pins: {denied}"
        );
        report(
            &window,
            "view-drag",
            "window.__TAURI_INTERNALS__.invoke('plugin:window|start_dragging').then(() => 'allowed', error => 'denied: ' + error)",
        );
        let denied = probe(app, "view-drag")?;
        assert!(
            denied.starts_with("denied"),
            "an installed view must not drag windows: {denied}"
        );

        let seeded = development::seed_capture(
            app,
            &request(&session, "screen.captureDisplay", json!({})),
            &fixture,
        )
        .map_err(|error| error.code)?;
        let capture_id = seeded["captureId"]
            .as_str()
            .ok_or("missing capture")?
            .to_owned();

        let png = pinned_png(&fixture)?;
        let first = verify_pin(app, &window, &session, &capture_id, &png)?;
        verify_pin(app, &window, &session, &capture_id, &png)?;
        assert_eq!(pin_windows(app).len(), 2);
        report(
            &first,
            "pin-drag",
            "window.__TAURI_INTERNALS__.invoke('plugin:window|start_dragging').then(() => 'allowed', error => 'denied: ' + error)",
        );
        let drag = probe(app, "pin-drag")?;
        assert!(
            drag.starts_with("allowed"),
            "a pinned image must be draggable: {drag}"
        );
        report(
            &first,
            "pin-host-command",
            "window.__TAURI_INTERNALS__.invoke('close_current_surface').then(() => 'allowed', error => 'denied: ' + error)",
        );
        let denied = probe(app, "pin-host-command")?;
        assert!(
            denied.starts_with("denied"),
            "a pinned image must not reach host commands: {denied}"
        );
        eprintln!("SNAP_QA pinned image window always-on-top frameless draggable isolated");

        // The page's own close control goes through the gate and the command.
        let closing = first.label().to_owned();
        let _ = first.eval("document.getElementById('pin-close').click();");
        wait_for("the closed pinned image window", || {
            (!app.get_webview_window(&closing).is_some()).then_some(())
        })?;
        assert_eq!(pin_windows(app).len(), 1);
        eprintln!("SNAP_QA pinned image closed by its own control");

        verify_ocr(app, &window, &session, &capture_id)?;
        eprintln!("SNAP_QA recognition completed cancelled cleared and scoped to the capture");

        let retained = call(
            app,
            &window,
            request(
                &session,
                "screen.startCaptureOcr",
                json!({"captureId": capture_id, "region": {"x": 0, "y": 0, "width": 700, "height": 900}}),
            ),
        )?;
        let retained_job = retained["jobId"]
            .as_str()
            .ok_or("missing OCR job")?
            .to_owned();
        web_runtime::revoke(app, PLUGIN).map_err(|error| error.code)?;
        wait_for("revoke to close the remaining pinned image", || {
            pin_windows(app).is_empty().then_some(())
        })?;
        let revoked = call(
            app,
            &window,
            request(
                &session,
                "screen.captureOcrStatus",
                json!({"jobId": retained_job}),
            ),
        )
        .unwrap_err();
        assert_eq!(revoked, "session.revoked");
        eprintln!("SNAP_QA revoke closed pinned images and ended recognition");
        Ok(())
    }

    pub fn run() {
        let paths: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
        assert_eq!(
            paths.len(),
            3,
            "Arguments: preview-archive fixture-directory disposable-root"
        );
        let root = paths[2].canonicalize().unwrap();
        let mut registry = PluginRegistry::load_or_seed(root.join("plugins")).unwrap();
        let package = paths[0].canonicalize().unwrap();
        let report = validate_zplugin_package(&package).unwrap();
        registry
            .install_local_package(InstallPluginPackageInput {
                package_path: package.to_string_lossy().into_owned(),
                expected_sha256: Some(report.sha256),
                approved_permissions: vec![PluginPermission::ScreenCapture],
                publisher_signature: None,
                enabled: Some(true),
            })
            .unwrap();
        let mut context = tauri::generate_context!();
        context.config_mut().app.windows.clear();
        let gated = invoke_gate::gate(tauri::generate_handler![
            web_runtime::plugin_session_ready,
            web_runtime::plugin_invoke,
            web_runtime::plugin_cancel,
            web_runtime::plugin_upload,
            web_runtime::plugin_pin_close,
        ]);
        let reported: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool =
            tauri::generate_handler![smoke_report];
        let fixture_root = paths[1].canonicalize().unwrap();
        let builder = tauri::Builder::default()
            .manage(zero_lib::plugins::lifecycle::LifecycleCoordinator::default())
            .manage(zero_lib::services::power_lease::PowerLeaseState::default())
            .manage(zero_lib::services::network_fetch::NetworkFetchState::default())
            .manage(zero_lib::plugins::media_runtime::NativeMediaState::default())
            .manage(zero_lib::plugins::background_runtime::BackgroundRuntime::default())
            .manage(zero_lib::services::ocr::OcrState::default());
        web_assets::register(builder)
            .manage(PluginRegistryState::from_registry(registry))
            .manage(Probes::default())
            .invoke_handler(move |invoke| {
                if invoke.message.command() == "smoke_report" {
                    reported(invoke)
                } else {
                    gated(invoke)
                }
            })
            .setup(move |app| {
                tauri::WebviewWindowBuilder::new(
                    app,
                    "main",
                    tauri::WebviewUrl::External("about:blank".parse().unwrap()),
                )
                .visible(false)
                .build()?;
                let app = app.handle().clone();
                thread::spawn(move || {
                    thread::spawn(|| {
                        thread::sleep(Duration::from_secs(150));
                        eprintln!("SNAP_QA result=timed out");
                        std::process::exit(2);
                    });
                    let result = verify(&app, &fixture_root);
                    eprintln!("SNAP_QA result={result:?}");
                    if result.is_err() {
                        std::process::exit(1);
                    }
                    app.exit(0);
                });
                Ok(())
            })
            .run(context)
            .expect("Snap package smoke runtime");
    }
}

#[cfg(all(target_os = "macos", feature = "screen-capture", debug_assertions))]
fn main() {
    macos::run();
}
