use zero_lib::plugins::{
    compatibility::{check_manifest, check_manifest_for_host_with_capabilities, current_platform},
    providers::plugin_host_capabilities,
};

#[test]
fn core_capability_snapshot_never_promises_unimplemented_providers() {
    let snapshot = plugin_host_capabilities();
    assert_eq!(snapshot.host_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(snapshot.api_version, "1.0.0");
    let capabilities: Vec<_> = snapshot
        .capabilities
        .iter()
        .map(|p| p.id.as_str())
        .collect();
    for id in [
        "storage.plugin",
        "ui.message",
        "diagnostics.emit",
        "network.fetch",
    ] {
        assert!(capabilities.contains(&id));
    }
    assert_eq!(
        capabilities.contains(&"screen.system-capture"),
        cfg!(target_os = "windows")
    );
    let capture = cfg!(any(
        target_os = "windows",
        all(target_os = "macos", feature = "screen-capture")
    ));
    assert_eq!(capabilities.contains(&"screen.capture"), capture);
    if !cfg!(all(
        target_os = "macos",
        feature = "file-engine",
        not(feature = "file-tool"),
        debug_assertions
    )) || std::env::var("ZERO_FILE_ENGINE_DEV_ASSETS").as_deref() != Ok("1")
    {
        assert!(!capabilities.contains(&"documents.convert"));
    }
    assert!(capabilities.contains(&"network.fetch"));
    assert_eq!(
        capabilities.contains(&"power.lease"),
        cfg!(any(target_os = "macos", target_os = "windows"))
    );
    for id in ["media.image", "system.wallpaper", "files.export"] {
        assert_eq!(
            capabilities.contains(&id),
            cfg!(any(target_os = "macos", target_os = "windows")),
            "{id}"
        );
    }
    assert!(!capabilities.contains(&"capture"));
    assert_eq!(
        capabilities.contains(&"system.apps"),
        cfg!(target_os = "macos")
    );
    // 1.1: power and storage gained guarded tasks / CAS; screen.capture gained
    // the pin export action, OCR jobs and the OCR availability probe.
    assert!(snapshot.capabilities.iter().all(|p| p.version
        == if matches!(
            p.id.as_str(),
            "power.lease" | "storage.plugin" | "screen.capture"
        ) {
            "1.1.0"
        } else {
            "1.0.0"
        }));
}

#[test]
fn actual_host_validation_uses_the_same_capability_catalog() {
    let mut manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../../tests/fixtures/plugin-protocol/example.manifest.json"
    ))
    .unwrap();
    manifest["requiredCapabilities"] = serde_json::json!([
        {"id": "storage.plugin", "version": "^1.0.0"}
    ]);
    let report = zero_lib::plugins::compatibility::check_manifest(&manifest);
    assert!(!report
        .issues
        .iter()
        .any(|issue| issue.code.starts_with("capability.")));
    manifest["requiredCapabilities"] = serde_json::json!([
        {"id": "network.fetch", "version": "^1.0.0"}
    ]);
    let report = zero_lib::plugins::compatibility::check_manifest(&manifest);
    assert!(!report
        .issues
        .iter()
        .any(|issue| issue.code.starts_with("capability.")));
}

#[test]
fn canonical_paper_manifest_matches_the_native_provider_catalog() {
    let manifest = serde_json::from_str(include_str!(
        "../../src/plugins/bingWallpaper/package/manifest.json"
    ))
    .unwrap();
    let snapshot = plugin_host_capabilities();
    let platform = current_platform();
    let expected = matches!(platform, "macos" | "windows");
    let capability_admission = check_manifest_for_host_with_capabilities(
        &manifest,
        &snapshot.host_version,
        platform,
        true,
        &snapshot.capabilities,
    );
    assert_eq!(
        capability_admission.compatible, expected,
        "{:?}",
        capability_admission.issues
    );
    let actual_admission = check_manifest(&manifest);
    // The actual admission follows the gate that applies to this identity: the
    // public runtime, or the official one when a trusted publisher may release it.
    let permitted = snapshot.permits(manifest["id"].as_str().unwrap());
    assert_eq!(
        actual_admission.compatible,
        expected && permitted,
        "{:?}",
        actual_admission.issues
    );
    assert_eq!(
        actual_admission
            .issues
            .iter()
            .any(|issue| issue.code == "runtime.unsupported"),
        !permitted
    );
    assert_eq!(
        actual_admission
            .issues
            .iter()
            .filter(|issue| issue.code != "runtime.unsupported")
            .collect::<Vec<_>>(),
        capability_admission.issues.iter().collect::<Vec<_>>()
    );
}

#[test]
fn background_entry_needs_an_implemented_background_provider() {
    let mut manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../../tests/fixtures/plugin-protocol/example.manifest.json"
    ))
    .unwrap();
    manifest["background"] = serde_json::json!({
        "main": "dist/background.js", "events": ["daily"]
    });
    let report = zero_lib::plugins::compatibility::check_manifest(&manifest);
    assert_eq!(
        report
            .issues
            .iter()
            .any(|issue| issue.code == "capability.missing" && issue.path == "background"),
        !cfg!(any(target_os = "macos", target_os = "windows"))
    );
}

#[test]
fn historical_core_catalog_cannot_satisfy_new_power_packages() {
    use zero_lib::plugins::capabilities::HostCapability;
    let manifest = serde_json::from_str(include_str!(
        "../../src/plugins/caffeine/package/manifest.json"
    ))
    .unwrap();
    let old = ["storage.plugin", "ui.message", "diagnostics.emit"]
        .into_iter()
        .map(|id| HostCapability {
            id: id.into(),
            version: "1.0.0".into(),
        })
        .collect::<Vec<_>>();
    let report = check_manifest_for_host_with_capabilities(&manifest, "0.1.0", "macos", true, &old);
    assert!(!report.compatible);
    assert!(!report
        .issues
        .iter()
        .any(|issue| issue.code == "host.incompatible"));
    assert!(report
        .issues
        .iter()
        .any(|issue| issue.code == "capability.missing"));
}

#[test]
fn independent_launch_and_snap_require_their_platform_providers() {
    let snapshot = plugin_host_capabilities();
    let cases = [
        (
            include_str!("../../src/plugins/quickLauncher/package/manifest.json"),
            cfg!(target_os = "macos"),
        ),
        (
            include_str!("../../src/plugins/screenshot/package/manifest.json"),
            cfg!(any(
                target_os = "windows",
                all(target_os = "macos", feature = "screen-capture")
            )),
        ),
        (
            include_str!("../../src/plugins/file/package/manifest.json"),
            snapshot
                .capabilities
                .iter()
                .any(|item| item.id == "documents.convert"),
        ),
    ];
    for (source, expected) in cases {
        let manifest = serde_json::from_str(source).unwrap();
        let report = check_manifest_for_host_with_capabilities(
            &manifest,
            &snapshot.host_version,
            current_platform(),
            true,
            &snapshot.capabilities,
        );
        assert_eq!(report.compatible, expected, "{:?}", report.issues);
    }
}
