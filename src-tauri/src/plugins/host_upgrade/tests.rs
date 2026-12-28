use super::*;
use crate::plugins::{
    compatibility::catalog_manifest,
    contracts::{PluginEngines, PluginHealth, PluginManifest, PluginMarketEntry},
    market::selection::{Channel, Release},
    protocol::PluginManifestV2,
    publisher::{OfficialPackageSignature, TrustedPublisher, TEST_AUTHORITY},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use std::collections::HashMap;

const PLUGINS: [&str; 4] = ["zero.snap", "zero.paper", "zero.file", "zero.launch"];

// Public synthetic fixture seed; never use this key to authorize a real build.
fn signing() -> SigningKey {
    SigningKey::from_bytes(&[42; 32])
}

fn keys() -> Vec<HostReleasePublisher> {
    vec![HostReleasePublisher {
        key_id: "test-only".into(),
        public_key: signing().verifying_key().to_bytes(),
    }]
}

/// The target's official gate only applies to identities the running host
/// trusts, so the report tests name their own authority instead of depending
/// on the compiled-in table.
struct Authority;
impl Drop for Authority {
    fn drop(&mut self) {
        TEST_AUTHORITY.with(|k| *k.borrow_mut() = None);
    }
}
fn authority() -> Authority {
    TEST_AUTHORITY.with(|k| {
        *k.borrow_mut() = Some(TrustedPublisher {
            key_id: "test-only".into(),
            public_key: signing().verifying_key().to_bytes(),
            allowed_plugin_ids: PLUGINS.iter().map(|id| (*id).into()).collect(),
        })
    });
    Authority
}

fn capability(id: &str, version: &str) -> HostCapability {
    HostCapability {
        id: id.into(),
        version: version.into(),
    }
}

fn target_manifest() -> HostBuildManifest {
    HostBuildManifest {
        schema_version: 1,
        version: "0.2.0".into(),
        build_id: String::new(),
        platform: "macos".into(),
        arch: "aarch64".into(),
        profile: "core".into(),
        api_version: "1.0.0".into(),
        runtime: HostRuntime {
            public: false,
            official: true,
        },
        capabilities: vec![
            capability("storage.plugin", "1.1.0"),
            capability("screen.capture", "1.1.0"),
            capability("system.wallpaper", "1.0.0"),
        ],
        notes: Notes {
            zh: "升级预检查的目标构建".into(),
            en: "Target build for the upgrade pre-check".into(),
        },
        key_id: Some("test-only".into()),
        signature: None,
    }
}

/// Content digest first, then the signature over exactly that content.
fn sealed(mut manifest: HostBuildManifest, key: &SigningKey) -> HostBuildManifest {
    let payload = host_build_signature_payload(&manifest).unwrap();
    manifest.build_id = host_build_id(&payload);
    manifest.signature = Some(STANDARD.encode(key.sign(&payload).to_bytes()));
    manifest
}

fn serialized(manifest: &HostBuildManifest) -> String {
    serde_json::to_string(manifest).unwrap()
}

fn host() -> HostExpectations {
    HostExpectations {
        platform: "macos".into(),
        arch: "aarch64".into(),
        profile: Some("core".into()),
        version: "0.1.0".into(),
    }
}

fn verified() -> HostTarget {
    HostTarget::read(
        &serialized(&sealed(target_manifest(), &signing())),
        &host(),
        &keys(),
    )
}

fn web_manifest(id: &str, version: &str, zero: &str, permissions: Value) -> PluginManifestV2 {
    let required = permissions
        .as_array()
        .unwrap()
        .iter()
        .map(|permission| json!({ "id": permission, "version": "^1.0.0" }))
        .collect::<Vec<_>>();
    serde_json::from_value(json!({
        "schemaVersion": 2, "name": id, "id": id, "displayName": id, "description": "Test",
        "author": "Zero", "version": version,
        "engines": { "zero": zero, "api": "^1.0.0" },
        "platforms": ["macos", "windows"], "runtime": "webview", "main": "index.html",
        "permissions": permissions, "requiredCapabilities": required,
        "contributes": { "views": [{ "id": format!("{id}.main"), "title": id, "surface": "main" }] },
        "activationEvents": [format!("onView:{id}.main")]
    }))
    .unwrap()
}

fn legacy_manifest(id: &str, version: &str, zero: &str) -> PluginManifest {
    PluginManifest {
        name: id.into(),
        version: version.into(),
        author: "Zero".into(),
        main: "index.html".into(),
        permissions: vec![],
        id: None,
        display_name: None,
        description: None,
        engines: Some(PluginEngines {
            zero: Some(zero.into()),
            ztool: None,
            api: None,
        }),
        platforms: None,
        runtime: None,
        contributes: None,
        first_party_engine: None,
    }
}

fn record(
    id: &str,
    version: &str,
    protocol: Option<PluginManifestV2>,
    source: PluginSource,
) -> PluginRecord {
    let manifest = match &protocol {
        Some(manifest) => catalog_manifest(manifest),
        None => legacy_manifest(id, version, ">=0.1.0 <0.2.0"),
    };
    PluginRecord {
        publisher_signature: None,
        protocol_manifest: protocol,
        name: id.into(),
        version: version.into(),
        author: "Zero".into(),
        source,
        enabled: true,
        health: PluginHealth::Ready,
        manifest,
        installed_path: None,
        approved_permissions: vec![],
        package_sha256: None,
    }
}

fn release(id: &str, version: &str, zero: &str, permissions: Value) -> Release {
    Release {
        manifest: web_manifest(id, version, zero, permissions),
        tag: format!("{}-v{version}", &id[5..]),
        sha256: "0".repeat(64),
        publisher_signature: OfficialPackageSignature {
            schema_version: 1,
            key_id: "test-only".into(),
            plugin_id: id.into(),
            plugin_version: version.into(),
            sha256: "0".repeat(64),
            signature: String::new(),
        },
        channel: Channel::Stable,
        withdrawn: false,
        emergency_disabled: false,
    }
}

/// Snap keeps working, Paper has a fix, File has none, Launch has no history.
fn installed() -> Vec<PluginRecord> {
    vec![
        record(
            "zero.snap",
            "0.1.0",
            Some(web_manifest(
                "zero.snap",
                "0.1.0",
                ">=0.1.0 <0.3.0",
                json!(["screen.capture"]),
            )),
            PluginSource::Preinstalled,
        ),
        record(
            "zero.paper",
            "1.0.0",
            Some(web_manifest(
                "zero.paper",
                "1.0.0",
                ">=0.1.3 <0.2.0",
                json!(["system.wallpaper"]),
            )),
            PluginSource::Market,
        ),
        record(
            "zero.file",
            "0.1.0",
            Some(web_manifest(
                "zero.file",
                "0.1.0",
                ">=0.1.0 <0.2.0",
                json!(["documents.convert"]),
            )),
            PluginSource::Market,
        ),
        record(
            "zero.launch",
            "0.1.0",
            Some(web_manifest(
                "zero.launch",
                "0.1.0",
                ">=0.1.0 <0.2.0",
                json!(["system.apps.read"]),
            )),
            PluginSource::Local,
        ),
        // A static tool ships inside the host and is replaced with it.
        record("zero.awake", "0.1.0", None, PluginSource::Bundled),
        record("zero.legacy", "0.1.0", None, PluginSource::Local),
    ]
}

fn history() -> HashMap<String, Vec<Release>> {
    let data: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/plugin-protocol/version-selection.json"
    ))
    .unwrap();
    HashMap::from([
        (
            "zero.paper".to_owned(),
            serde_json::from_value(data["shard"]["releases"].clone()).unwrap(),
        ),
        (
            "zero.file".to_owned(),
            vec![release(
                "zero.file",
                "0.1.0",
                ">=0.1.0 <0.2.0",
                json!(["documents.convert"]),
            )],
        ),
    ])
}

fn snapshot(history: HashMap<String, Vec<Release>>, stale: bool) -> PluginMarketSnapshot {
    PluginMarketSnapshot {
        catalog: vec![],
        source_url: "https://example.invalid/market.json".into(),
        schema_version: 1,
        updated_at: Some("2026-12-24T00:00:00Z".into()),
        entries: Vec::<PluginMarketEntry>::new(),
        selections: vec![],
        releases: history,
        stale,
    }
}

fn report_for(
    target: &HostTarget,
    snapshot: Option<&PluginMarketSnapshot>,
    confirmed: Option<HostUpgradeConfirmation>,
) -> HostUpgradeReport {
    upgrade_report(target, &installed(), snapshot, 7, confirmed)
}

fn status(report: &HostUpgradeReport) -> Vec<(&str, Impact)> {
    report
        .plugins
        .iter()
        .map(|p| (p.plugin_id.as_str(), p.status))
        .collect()
}

#[test]
fn a_signed_manifest_verifies_and_binds_to_this_host() {
    let manifest = sealed(target_manifest(), &signing());
    let payload = host_build_signature_payload(&manifest).unwrap();
    assert!(payload.starts_with(b"zero.host-build-manifest\0\0\0\0\x01"));
    assert_eq!(manifest.build_id, format!("{:x}", Sha256::digest(&payload)));
    assert_eq!(
        verify_host_build(&serialized(&manifest), &keys()),
        Ok(manifest.clone())
    );

    let target = verified();
    assert!(target.verified());
    assert_eq!(target.version.as_deref(), Some("0.2.0"));
    assert_eq!(target.build_id.as_deref(), Some(manifest.build_id.as_str()));
    assert_eq!(target.notes.en, "Target build for the upgrade pre-check");
    let build = target.build.as_ref().unwrap();
    assert_eq!(build.build.host_version, "0.2.0");
    assert_eq!(build.build.capabilities.len(), 3);
    assert!(!build.build.runtime_enabled && build.build.official_runtime_enabled);
    assert_eq!(build.platform, "macos");
}

#[test]
fn unsigned_tampered_or_unauthorized_manifests_never_verify() {
    let original = target_manifest();
    assert_eq!(
        verify_host_build(&serialized(&original), &keys()),
        Err(HostBuildError::Signature)
    );

    // Signed, then edited: the content digest no longer matches buildId.
    let mut tampered = sealed(original.clone(), &signing());
    tampered.capabilities[1].version = "9.0.0".into();
    assert_eq!(
        verify_host_build(&serialized(&tampered), &keys()),
        Err(HostBuildError::BuildMismatch)
    );

    // Sealed correctly, but naming a key with no host-release authority.
    let stranger = SigningKey::from_bytes(&[7; 32]);
    let mut foreign = sealed(original.clone(), &stranger);
    foreign.key_id = Some("stranger".into());
    assert_eq!(
        verify_host_build(&serialized(&foreign), &keys()),
        Err(HostBuildError::UnknownKey)
    );
    assert!(verify_host_build(&serialized(&foreign), &[]).is_err());

    // An authorized key ID on a signature made by somebody else.
    let misattributed = sealed(original.clone(), &stranger);
    assert_eq!(
        verify_host_build(&serialized(&misattributed), &keys()),
        Err(HostBuildError::Signature)
    );

    // Canonical base64 that decodes, but is not the signature of this content.
    let mut forged = sealed(original.clone(), &signing());
    forged.signature = Some(STANDARD.encode([7u8; 64]));
    assert_eq!(
        verify_host_build(&serialized(&forged), &keys()),
        Err(HostBuildError::Signature)
    );

    let mut shape = original.clone();
    shape.profile = "enterprise".into();
    assert_eq!(
        verify_host_build(&serialized(&shape), &keys()),
        Err(HostBuildError::Invalid)
    );
    assert_eq!(
        verify_host_build(&" ".repeat(MAX_MANIFEST_BYTES + 1), &keys()),
        Err(HostBuildError::Oversized)
    );
    assert_eq!(
        verify_host_build("not json", &keys()),
        Err(HostBuildError::Invalid)
    );
}

#[test]
fn platform_arch_profile_and_signature_mismatch_never_report_compatibility() {
    let _authority = authority();
    assert!(verified().verified());

    let refused =
        |make: &dyn Fn(HostBuildManifest) -> HostBuildManifest, code: &str, required: &str| {
            let manifest = make(target_manifest());
            let target = HostTarget::read(&serialized(&manifest), &host(), &keys());
            assert!(!target.verified(), "{code}");
            assert_eq!(target.issues[0].code, code);
            assert_eq!(target.issues[0].required, required);
            // The claimed identity is kept so the interface can name the build.
            assert_eq!(target.build_id.as_deref(), Some(manifest.build_id.as_str()));
            assert!(target.notes.zh.is_empty(), "unverified notes are dropped");

            let report = report_for(&target, Some(&snapshot(history(), false)), None);
            assert!(!report.verified);
            assert_eq!(report.market, MarketData::Fresh);
            assert_eq!(report.plugins.len(), PLUGINS.len() + 1);
            for plugin in &report.plugins {
                assert_eq!(plugin.status, Impact::Unknown, "{}", plugin.plugin_id);
                assert_eq!(plugin.issues, vec![unknown("target.unverified")]);
                assert!(plugin.candidate_version.is_none());
            }
            let input = HostUpgradeConfirmation {
                target_version: "0.2.0".into(),
                build_id: manifest.build_id.clone(),
                registry_revision: report.registry_revision,
            };
            assert_eq!(
                confirm(&target, &report, &input),
                Err("hostUpgrade.unverified".into())
            );
        };

    refused(
        &|mut m| {
            m.platform = "windows".into();
            sealed(m, &signing())
        },
        "target.platform",
        "windows",
    );
    refused(
        &|mut m| {
            m.arch = "x86_64".into();
            sealed(m, &signing())
        },
        "target.arch",
        "x86_64",
    );
    refused(
        &|mut m| {
            m.profile = "standard".into();
            sealed(m, &signing())
        },
        "target.profile",
        "standard",
    );
    refused(
        &|mut m| {
            m.version = "0.1.0".into();
            sealed(m, &signing())
        },
        "target.notNewer",
        "0.1.0",
    );
    refused(
        &|mut m| {
            m = sealed(m, &signing());
            m.signature = Some(STANDARD.encode([9u8; 64]));
            m
        },
        "target.signature",
        "",
    );
    refused(
        &|mut m| {
            m = sealed(m, &SigningKey::from_bytes(&[7; 32]));
            m.key_id = Some("stranger".into());
            m
        },
        "target.key",
        "",
    );

    // An otherwise valid target for a feature combination no profile owns.
    let custom = HostExpectations {
        profile: None,
        ..host()
    };
    let target = HostTarget::read(
        &serialized(&sealed(target_manifest(), &signing())),
        &custom,
        &keys(),
    );
    assert_eq!(target.issues[0].code, "target.profile");
    assert_eq!(target.issues[0].actual, None);
}

#[test]
fn report_separates_compatible_update_missing_and_unknown() {
    let _authority = authority();
    let report = report_for(&verified(), Some(&snapshot(history(), false)), None);
    assert_eq!(
        status(&report),
        vec![
            ("zero.snap", Impact::Compatible),
            ("zero.paper", Impact::NeedsUpdate),
            ("zero.file", Impact::NoCompatible),
            ("zero.launch", Impact::Unknown),
            ("zero.legacy", Impact::NoCompatible),
        ]
    );
    assert_eq!(report.market, MarketData::Fresh);
    assert!(report.plugins[0].issues.is_empty());
    let paper = &report.plugins[1];
    assert_eq!(paper.candidate_version.as_deref(), Some("1.3.0"));
    assert_eq!(paper.issues[0].code, "host.incompatible");
    let file = &report.plugins[2];
    assert!(file.candidate_version.is_none());
    assert_eq!(
        file.issues
            .iter()
            .map(|issue| issue.code.as_str())
            .collect::<Vec<_>>(),
        vec!["capability.missing", "host.incompatible"]
    );
    let launch = &report.plugins[3];
    assert_eq!(launch.issues.last(), Some(&unknown("market.unavailable")));
    assert!(report.plugins.iter().all(|p| p.plugin_id != "zero.awake"));
}

#[test]
fn stale_or_missing_market_changes_the_answer_without_guessing() {
    let _authority = authority();
    let stale = report_for(&verified(), Some(&snapshot(history(), true)), None);
    assert_eq!(stale.market, MarketData::Stale);
    assert_eq!(status(&stale)[1].1, Impact::NeedsUpdate);

    let offline = report_for(&verified(), None, None);
    assert_eq!(offline.market, MarketData::Unavailable);
    assert_eq!(
        status(&offline),
        vec![
            ("zero.snap", Impact::Compatible),
            ("zero.paper", Impact::Unknown),
            ("zero.file", Impact::Unknown),
            ("zero.launch", Impact::Unknown),
            ("zero.legacy", Impact::NoCompatible),
        ]
    );
    assert_eq!(
        offline.plugins[1].issues.last(),
        Some(&unknown("market.unavailable"))
    );

    // A snapshot restored from cache carries no history and cannot answer either.
    let cached = report_for(&verified(), Some(&snapshot(HashMap::new(), false)), None);
    assert_eq!(cached.market, MarketData::Unavailable);
    assert_eq!(cached, offline);
}

#[test]
fn confirmation_needs_a_verified_target_and_the_current_registry() {
    let _authority = authority();
    let target = verified();
    let report = report_for(&target, Some(&snapshot(history(), false)), None);
    let input = HostUpgradeConfirmation {
        target_version: "0.2.0".into(),
        build_id: target.build_id.clone().unwrap(),
        registry_revision: report.registry_revision,
    };
    assert_eq!(confirm(&target, &report, &input), Ok(input.clone()));
    for changed in [
        HostUpgradeConfirmation {
            registry_revision: input.registry_revision - 1,
            ..input.clone()
        },
        HostUpgradeConfirmation {
            build_id: "0".repeat(64),
            ..input.clone()
        },
        HostUpgradeConfirmation {
            target_version: "0.1.5".into(),
            ..input.clone()
        },
    ] {
        assert_eq!(
            confirm(&target, &report, &changed),
            Err("hostUpgrade.stale".into())
        );
    }

    let state = HostUpgradeState::default();
    assert_eq!(state.confirmed().unwrap(), None);
    state.set(Some(input.clone())).unwrap();
    let confirmed = report_for(
        &target,
        Some(&snapshot(history(), false)),
        state.confirmed().unwrap(),
    );
    assert_eq!(confirmed.confirmed, Some(input.clone()));
    state.set(None).unwrap();
    assert_eq!(state.confirmed().unwrap(), None);

    // Agreeing to the host upgrade is not a plugin update: the candidate stays an offer.
    assert_eq!(
        confirmed.plugins[1].candidate_version.as_deref(),
        Some("1.3.0")
    );
}

#[test]
fn a_target_without_the_official_gate_leaves_every_official_package_incompatible() {
    let _authority = authority();
    let mut manifest = target_manifest();
    manifest.runtime.official = false;
    let target = HostTarget::read(&serialized(&sealed(manifest, &signing())), &host(), &keys());
    assert!(target.verified());
    let report = report_for(&target, Some(&snapshot(history(), false)), None);
    for plugin in &report.plugins {
        assert_ne!(plugin.status, Impact::Compatible, "{}", plugin.plugin_id);
    }
    assert_eq!(report.plugins[0].issues[0].code, "runtime.unsupported");
}

#[test]
fn reports_match_the_shared_ipc_fixture() {
    let _authority = authority();
    let mut expected: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/plugin-protocol/host-upgrade.json"
    ))
    .unwrap();
    let mut forged = sealed(target_manifest(), &signing());
    forged.signature = Some(STANDARD.encode([7u8; 64]));
    let actual = json!({
        "mixed": report_for(&verified(), Some(&snapshot(history(), false)), None),
        "stale": report_for(
            &verified(),
            Some(&snapshot(history(), true)),
            Some(HostUpgradeConfirmation {
                target_version: "0.2.0".into(),
                build_id: verified().build_id.clone().unwrap(),
                registry_revision: 7,
            }),
        ),
        "offline": report_for(&verified(), None, None),
        "unverified": report_for(
            &HostTarget::read(&serialized(&forged), &host(), &keys()),
            Some(&snapshot(history(), false)),
            None,
        ),
    });
    for (name, value) in actual.as_object().unwrap() {
        // The host version moves with the package; the fixture records the rest.
        assert_eq!(value["currentVersion"], json!(env!("CARGO_PKG_VERSION")));
        let mut value = value.clone();
        value["currentVersion"] = expected[name]["currentVersion"].clone();
        let rest = Value::Object(std::mem::take(expected[name].as_object_mut().unwrap()));
        assert_eq!(value, rest, "{name}");
    }
}

#[cfg(debug_assertions)]
#[test]
fn a_manifest_file_is_read_bounded_from_an_absolute_symlink_free_path() {
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).unwrap();
    let dir =
        std::env::temp_dir().join(format!("zero-host-build-{:x}", u128::from_ne_bytes(nonce)));
    std::fs::create_dir(&dir).unwrap();
    let root = dir.canonicalize().unwrap();
    let manifest = root.join("host-build.json");
    std::fs::write(&manifest, "{}").unwrap();
    assert_eq!(read_manifest(&manifest), Ok("{}".to_string()));
    // Another name for the same file is still a plain file.
    std::fs::hard_link(&manifest, root.join("alias.json")).unwrap();
    assert!(read_manifest(&root.join("alias.json")).is_ok());
    // A directory, a missing file and a relative path are not a manifest.
    for refused in [
        root.clone(),
        root.join("missing.json"),
        std::path::PathBuf::from("host-build.json"),
    ] {
        assert_eq!(read_manifest(&refused), Err("hostUpgrade.path".into()));
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("host-build.json", root.join("link.json")).unwrap();
        assert_eq!(
            read_manifest(&root.join("link.json")),
            Err("hostUpgrade.path".into())
        );
    }
    std::fs::write(&manifest, " ".repeat(MAX_MANIFEST_BYTES + 1)).unwrap();
    assert_eq!(read_manifest(&manifest), Err("hostUpgrade.size".into()));
    std::fs::write(&manifest, [0xff, 0xfe, 0xfd]).unwrap();
    assert_eq!(read_manifest(&manifest), Err("hostUpgrade.manifest".into()));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn preview_trusts_only_the_keys_the_host_lists() {
    let _authority = authority();
    // Sealed correctly by the public fixture seed, which the host does not list.
    let data: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/plugin-publisher/host-build-wire-v1.json"
    ))
    .unwrap();
    let json = data["manifest"].to_string();
    let host = HostExpectations::current();
    let compiled = super::super::publisher::trusted_host_release_publishers().unwrap();
    let (_, report) = preview(
        &json,
        &host,
        &compiled,
        &installed(),
        Some(&snapshot(history(), false)),
        9,
        None,
    );
    assert!(!report.verified);
    assert_eq!(report.target_issues[0].code, "target.key");
    assert_eq!(report.target_version.as_deref(), Some("0.2.0"));
    assert_eq!(report.registry_revision, 9);
    assert!(report
        .plugins
        .iter()
        .all(|plugin| plugin.status == Impact::Unknown));

    // The same bytes under a table that opted in: verified, then only binding may refuse.
    let opted_in =
        super::super::publisher::host_release_publishers(&data["trust"].to_string()).unwrap();
    let (target, _) = preview(
        &json,
        &host,
        &opted_in,
        &installed(),
        Some(&snapshot(history(), false)),
        9,
        None,
    );
    assert!(target.issues.iter().all(|issue| {
        matches!(
            issue.code.as_str(),
            "target.platform" | "target.arch" | "target.profile" | "target.notNewer"
        )
    }));
}
