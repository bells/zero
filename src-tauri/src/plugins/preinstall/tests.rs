use super::*;
use crate::plugins::{
    contracts::PluginHealth,
    publisher::{
        official_package_signature_payload, read_signature_sidecar, TrustedPublisher,
        TEST_AUTHORITY,
    },
};
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use std::io::Write as _;
use zip::{write::SimpleFileOptions, ZipWriter};

const IDS: [&str; 4] = ["zero.awake", "zero.paper", "zero.snap", "zero.launch"];
const FOUR_TOOLS: [(&str, &str); 4] = [
    ("zero.awake", "0.1.0"),
    ("zero.paper", "0.1.0"),
    ("zero.snap", "0.1.0"),
    ("zero.launch", "0.1.0"),
];
const ARCHIVE_FILES: [&str; 2] = [
    "zero.awake-0.1.0.zplugin",
    "zero.awake-0.1.0.zplugin.signature.json",
];
const HTML: &str = "<main>Tool</main>";

struct Home(PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        TEST_AUTHORITY.with(|k| *k.borrow_mut() = None);
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn signing() -> SigningKey {
    SigningKey::from_bytes(&[42; 32])
}
fn untrusted() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}
fn home() -> Home {
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).unwrap();
    let dir =
        std::env::temp_dir().join(format!("zero-preinstall-{:x}", u128::from_ne_bytes(nonce)));
    fs::create_dir(&dir).unwrap();
    TEST_AUTHORITY.with(|k| {
        *k.borrow_mut() = Some(TrustedPublisher {
            key_id: "test-only".into(),
            public_key: signing().verifying_key().to_bytes(),
            allowed_plugin_ids: IDS.iter().map(|id| id.to_string()).collect(),
        })
    });
    Home(dir.canonicalize().unwrap())
}

fn manifest(id: &str, version: &str) -> Value {
    json!({
        "schemaVersion":2,"name":id,"id":id,"displayName":id,"description":"Preinstall test",
        "author":"bells","version":version,
        "engines":{"zero":">=0.1.0 <0.2.0","api":"^1.0.0"},
        "platforms":["macos","windows"],"runtime":"webview","main":"index.html",
        "permissions":[],
        "contributes":{"views":[{"id":format!("{id}.main"),"title":id,"surface":"main"}]},
        "activationEvents":[format!("onView:{id}.main")]
    })
}

/// Writes and signs one archive, then returns its measured digest.
fn write_package(
    dir: &Path,
    id: &str,
    version: &str,
    key: &SigningKey,
    edit: impl FnOnce(&mut Value),
) -> String {
    let mut value = manifest(id, version);
    edit(&mut value);
    let archive = dir.join(format!("{id}-{version}.zplugin"));
    let mut zip = ZipWriter::new(fs::File::create(&archive).unwrap());
    for (name, content) in [
        ("manifest.json", value.to_string()),
        ("index.html", HTML.to_owned()),
        ("background.js", "export {};".to_owned()),
    ] {
        zip.start_file(
            name,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let digest = sha256_hex(&fs::read(&archive).unwrap());
    let mut signature = OfficialPackageSignature {
        schema_version: 1,
        key_id: "test-only".into(),
        plugin_id: id.into(),
        plugin_version: version.into(),
        sha256: digest.clone(),
        signature: String::new(),
    };
    signature.signature = STANDARD.encode(
        key.sign(&official_package_signature_payload(&signature).unwrap())
            .to_bytes(),
    );
    let sidecar = archive.with_extension("zplugin.signature.json");
    fs::write(&sidecar, serde_json::to_vec(&signature).unwrap()).unwrap();
    assert_eq!(read_signature_sidecar(&sidecar).unwrap(), signature);
    digest
}

struct Built {
    dir: PathBuf,
    index: PreinstallBundle,
}

fn entry(id: &str, version: &str, digest: &str) -> Value {
    json!({"pluginId": id, "version": version,
        "archive": format!("{id}-{version}.zplugin"), "sha256": digest})
}

/// Writes the index from the archives currently on disk, then opens it.
fn reopen(dir: PathBuf, packages: &[(&str, &str)]) -> Built {
    let entries: Vec<_> = packages
        .iter()
        .map(|(id, version)| {
            let digest =
                sha256_hex(&fs::read(dir.join(format!("{id}-{version}.zplugin"))).unwrap());
            entry(id, version, &digest)
        })
        .collect();
    fs::write(
        dir.join(INDEX_FILE),
        json!({"schemaVersion": 1, "packages": entries}).to_string(),
    )
    .unwrap();
    let index = PreinstallBundle::open(&dir).unwrap();
    Built { dir, index }
}

fn write_bundle(dir: PathBuf, packages: &[(&str, &str)]) -> Built {
    fs::create_dir_all(&dir).unwrap();
    for (id, version) in packages {
        write_package(&dir, id, version, &signing(), |_| {});
    }
    reopen(dir, packages)
}

fn static_record(directory: &str, enabled: bool) -> Value {
    let metadata = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../src/plugins/{directory}/metadata.json"));
    let manifest: Value = serde_json::from_slice(&fs::read(metadata).unwrap()).unwrap();
    json!({
        "name": manifest["name"], "version": manifest["version"], "author": manifest["author"],
        "source": "bundled", "enabled": enabled,
        "health": if enabled { "ready" } else { "disabled" },
        "manifest": manifest, "approvedPermissions": manifest["permissions"]
    })
}

/// The registry shape of the tagged 0.1.0 host. It ignores unknown keys, but
/// its source list has no `preinstalled` value. Keep in step with that tag.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum SourceAsOf010 {
    Bundled,
    Market,
    Local,
    Development,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordAsOf010 {
    source: SourceAsOf010,
    enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegistryAsOf010 {
    records: Vec<RecordAsOf010>,
}

fn unrelated_record() -> Value {
    json!({
        "name": "notes.tool", "version": "1.0.0", "author": "watson", "source": "local",
        "enabled": false, "health": "disabled",
        "manifest": {"name": "notes.tool", "version": "1.0.0", "author": "watson",
            "main": "dist/index.html", "permissions": ["ui.message"]},
        "approvedPermissions": ["ui.message"]
    })
}

impl Home {
    fn root(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// A registry without build-selected static records, as a package-only
    /// host loads it.
    fn empty(&self, name: &str) -> PluginRegistry {
        let root = self.root(name);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("registry.json"),
            br#"{"schemaVersion":7,"revision":1,"records":[]}"#,
        )
        .unwrap();
        PluginRegistry::load_or_seed(&root).unwrap()
    }

    /// A registry written by the static generation, before any package existed.
    fn legacy(&self, name: &str, statics: &[(&str, bool)], extra: Vec<Value>) -> PluginRegistry {
        let root = self.root(name);
        fs::create_dir_all(&root).unwrap();
        let mut records: Vec<_> = statics
            .iter()
            .map(|(directory, enabled)| static_record(directory, *enabled))
            .collect();
        records.extend(extra);
        fs::write(
            root.join("registry.json"),
            serde_json::to_vec(&json!({"schemaVersion": 6, "revision": 42, "records": records}))
                .unwrap(),
        )
        .unwrap();
        PluginRegistry::load_or_seed(&root).unwrap()
    }

    /// The same bytes through the ordinary import path.
    fn import(
        &self,
        bundle: &PreinstallBundle,
        id: &str,
        registry: &mut PluginRegistry,
        source: PluginSource,
        enabled: bool,
    ) -> PluginRecord {
        let package = bundle
            .packages
            .iter()
            .find(|package| package.plugin_id == id)
            .unwrap();
        let intake = registry.intake_root();
        let (prepared, signature) = bundle.prepare(package, &intake).unwrap();
        let approved = prepared
            .report
            .manifest
            .as_ref()
            .unwrap()
            .permissions
            .clone();
        registry
            .install_prepared(
                InstallPluginPackageInput {
                    publisher_signature: signature,
                    expected_sha256: Some(package.sha256.clone()),
                    package_path: bundle.archive_path(package).to_string_lossy().into(),
                    approved_permissions: approved,
                    enabled: Some(enabled),
                },
                source,
                None,
                prepared,
            )
            .unwrap()
    }
}

fn note(registry: &PluginRegistry, id: &str) -> PreinstallToolState {
    registry
        .updates
        .preinstall
        .tools
        .get(id)
        .map_or(PreinstallToolState::Offered, |tool| tool.state)
}

fn installed<'a>(registry: &'a PluginRegistry, id: &str) -> &'a PluginRecord {
    registry
        .records()
        .iter()
        .find(|record| record.name == id && record.protocol_manifest.is_some())
        .unwrap_or_else(|| panic!("{id} has no installed package"))
}

fn state(registry: &PluginRegistry, bundle: &PreinstallBundle, id: &str) -> PreinstallToolStatus {
    bundle
        .status(registry, None)
        .tools
        .into_iter()
        .find(|tool| tool.plugin_id == id)
        .unwrap()
}

fn assert_no_staging(root: &Path) {
    let intake = root.join(".intake");
    assert!(
        !intake.exists() || fs::read_dir(intake).unwrap().next().is_none(),
        "package staging was left behind"
    );
}

#[test]
fn fresh_data_seeds_every_package_as_the_same_install_as_a_local_import() {
    let h = home();
    let bundle = write_bundle(h.root("standard"), &FOUR_TOOLS);
    let mut registry = h.empty("plugins");
    let mut local = h.empty("local");
    let revision = registry.revision();
    assert_eq!(registry.seed_preinstalled(&bundle.index, true).unwrap(), 4);

    for package in &bundle.index.packages {
        let id = package.plugin_id.as_str();
        let record = installed(&registry, id);
        assert_eq!(record.source, PluginSource::Preinstalled);
        assert!(record.enabled);
        assert_eq!(record.health, PluginHealth::Ready);
        assert_eq!(record.version, package.version);
        assert_eq!(
            record.package_sha256.as_deref(),
            Some(package.sha256.as_str())
        );
        assert_eq!(record.approved_permissions, record.manifest.permissions);
        assert!(record.publisher_signature.is_some() && record.protocol_manifest.is_some());
        let root = h.root("plugins").join(id).join(&package.version);
        assert_eq!(fs::read_to_string(root.join("index.html")).unwrap(), HTML);
        assert_eq!(note(&registry, id), PreinstallToolState::Installed);

        let same = h.import(&bundle.index, id, &mut local, PluginSource::Local, true);
        let (mut seeded, mut imported) = (record.clone(), same);
        for record in [&mut seeded, &mut imported] {
            record.source = PluginSource::Local;
            record.installed_path = None;
        }
        assert_eq!(
            seeded, imported,
            "{id} must differ from an import only by origin"
        );
    }
    assert_eq!(
        registry.updates.preinstall.bundle.as_deref(),
        Some(bundle.index.fingerprint())
    );
    assert!(!registry.updates.preinstall.fresh);
    // The same bundle is not read, hashed or extracted again.
    assert_eq!(registry.seed_preinstalled(&bundle.index, true).unwrap(), 0);
    assert_eq!(registry.revision(), revision + 5);
    assert_no_staging(&h.root("plugins"));
}

#[test]
fn uninstalled_preinstalled_tool_stays_uninstalled_after_restart() {
    let h = home();
    let bundle = write_bundle(h.root("standard"), &FOUR_TOOLS);
    let mut registry = h.empty("plugins");
    registry.seed_preinstalled(&bundle.index, true).unwrap();
    registry.uninstall_plugin("zero.awake").unwrap();
    assert!(!h.root("plugins").join("zero.awake").exists());
    drop(registry);

    let mut restarted = PluginRegistry::load_or_seed(h.root("plugins")).unwrap();
    assert_eq!(
        restarted.seed_preinstalled(&bundle.index, false).unwrap(),
        0
    );
    assert!(restarted.records().iter().all(|r| r.name != "zero.awake"));
    assert!(!h.root("plugins").join("zero.awake").exists());
    let awake = state(&restarted, &bundle.index, "zero.awake");
    assert_eq!(awake.state, PreinstallToolState::Uninstalled);
    assert!(awake.restorable);
}

#[test]
fn seed_keeps_an_installed_newer_version_and_its_configuration() {
    let h = home();
    let newer = write_bundle(h.root("newer"), &[("zero.awake", "0.2.0")]);
    let mut registry = h.empty("plugins");
    // The user installed this from the market before any bundle existed.
    let before = h.import(
        &newer.index,
        "zero.awake",
        &mut registry,
        PluginSource::Market,
        true,
    );
    let data = registry.plugin_data_root("zero.awake").join("storage.json");
    fs::create_dir_all(data.parent().unwrap()).unwrap();
    fs::write(&data, b"{\"kept\":true}").unwrap();

    let bundle = write_bundle(h.root("standard"), &FOUR_TOOLS);
    assert_eq!(registry.seed_preinstalled(&bundle.index, true).unwrap(), 3);
    let awake = installed(&registry, "zero.awake");
    assert_eq!(awake.version, "0.2.0");
    assert_eq!(awake.source, PluginSource::Market);
    assert_eq!(awake.package_sha256, before.package_sha256);
    assert!(!h.root("plugins").join("zero.awake/0.1.0").exists());
    assert_eq!(fs::read(&data).unwrap(), b"{\"kept\":true}");
    // It is the user's install now, so removing it is still remembered.
    registry.uninstall_plugin("zero.awake").unwrap();
    drop(registry);
    let restarted = PluginRegistry::load_or_seed(h.root("plugins")).unwrap();
    assert_eq!(
        note(&restarted, "zero.awake"),
        PreinstallToolState::Uninstalled
    );
}

#[test]
fn replacing_core_with_standard_offers_tools_instead_of_installing_them() {
    let h = home();
    // core ran here first; its registry records the user's own choices.
    let mut registry = h.empty("plugins");
    let bundle = write_bundle(h.root("standard"), &FOUR_TOOLS);
    assert_eq!(registry.seed_preinstalled(&bundle.index, false).unwrap(), 0);
    assert!(registry.records().is_empty());
    let status = bundle.index.status(&registry, None);
    assert!(status
        .tools
        .iter()
        .all(|t| t.state == PreinstallToolState::Offered && t.restorable));
    drop(registry);

    let mut restarted = PluginRegistry::load_or_seed(h.root("plugins")).unwrap();
    restarted.seed_preinstalled(&bundle.index, false).unwrap();
    assert!(restarted.records().is_empty());
    assert!(!h.root("plugins").join("zero.awake").exists());
}

#[test]
fn legacy_static_records_migrate_with_their_enabled_intent_and_keep_a_downgrade_copy() {
    let h = home();
    let bundle = write_bundle(h.root("standard"), &FOUR_TOOLS);
    // Awake, Snap and File enabled, Paper disabled, Launch removed.
    let mut registry = h.legacy(
        "plugins",
        &[
            ("caffeine", true),
            ("screenshot", true),
            ("bingWallpaper", false),
            ("file", true),
        ],
        vec![],
    );
    let loaded = fs::read(h.root("plugins").join("registry.json")).unwrap();

    assert_eq!(registry.seed_preinstalled(&bundle.index, false).unwrap(), 3);
    for (id, enabled, health) in [
        ("zero.awake", true, PluginHealth::Ready),
        ("zero.snap", true, PluginHealth::Ready),
        ("zero.paper", false, PluginHealth::Disabled),
    ] {
        let record = installed(&registry, id);
        assert_eq!(record.enabled, enabled, "{id} must keep its enabled intent");
        assert_eq!(record.health, health);
        assert_eq!(record.source, PluginSource::Preinstalled);
    }
    // File has no package and Launch was removed; neither is presented as ready.
    assert!(registry
        .find_record_any("zero.file")
        .is_some_and(|r| r.protocol_manifest.is_none() && r.enabled));
    assert!(registry.find_record_any("zero.launch").is_none());
    assert_eq!(note(&registry, "zero.launch"), PreinstallToolState::Offered);
    assert_eq!(
        registry
            .legacy_tools()
            .iter()
            .any(|tool| tool.name == "zero.file" && tool.enabled),
        !cfg!(feature = "file-tool")
    );
    assert!(registry
        .records()
        .iter()
        .filter(|r| IDS.contains(&r.name.as_str()))
        .all(|r| r.protocol_manifest.is_some()));

    // The first package record kept what the 0.1.0 host can still read: every
    // intent, in order, with the new journal key simply ignored.
    let copy = h.root("plugins").join("registry.backup.json");
    assert_eq!(fs::read(&copy).unwrap(), loaded);
    let older: RegistryAsOf010 = serde_json::from_slice(&loaded).unwrap();
    assert_eq!(
        older.records.iter().map(|r| r.enabled).collect::<Vec<_>>(),
        [true, true, false, true]
    );
    assert!(older
        .records
        .iter()
        .all(|r| matches!(r.source, SourceAsOf010::Bundled)));
    assert!(serde_json::from_slice::<RegistryAsOf010>(
        &fs::read(h.root("plugins").join("registry.json")).unwrap()
    )
    .is_err());

    drop(registry);
    let mut restarted = PluginRegistry::load_or_seed(h.root("plugins")).unwrap();
    assert_eq!(
        restarted.seed_preinstalled(&bundle.index, false).unwrap(),
        0
    );
    assert_eq!(
        restarted
            .records()
            .iter()
            .filter(|r| IDS.contains(&r.name.as_str()))
            .count(),
        3
    );
    restarted.uninstall_plugin("zero.paper").unwrap();
    // That first copy is never replaced by a later state.
    assert_eq!(fs::read(&copy).unwrap(), loaded);
}

#[test]
fn a_registry_first_written_by_core_keeps_a_copy_before_the_first_preinstalled_record() {
    let h = home();
    let bundle = write_bundle(h.root("standard"), &[("zero.awake", "0.1.0")]);
    // The previous host had already rewritten the file without any package.
    let mut registry = h.empty("plugins");
    let loaded = fs::read(h.root("plugins").join("registry.json")).unwrap();
    assert_eq!(registry.seed_preinstalled(&bundle.index, false).unwrap(), 0);
    assert!(registry.records().is_empty());
    registry.restore_preinstalled(&bundle.index).unwrap();
    assert_eq!(
        fs::read(h.root("plugins").join("registry.backup.json")).unwrap(),
        loaded
    );
}

#[test]
fn unrelated_tools_tool_data_and_preferences_survive_migration() {
    let h = home();
    let bundle = write_bundle(
        h.root("two"),
        &[("zero.awake", "0.1.0"), ("zero.paper", "0.1.0")],
    );
    let mut registry = h.legacy(
        "plugins",
        &[("caffeine", true), ("bingWallpaper", true)],
        vec![unrelated_record()],
    );
    let kept = [
        (
            h.0.join("data/wallpaper/cache.json"),
            "{\"kept\":true}".to_owned(),
        ),
        (
            h.0.join("zero.preferences.v1.json"),
            "{\"locale\":\"en\"}".to_owned(),
        ),
    ];
    for (path, content) in &kept {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    assert_eq!(registry.seed_preinstalled(&bundle.index, false).unwrap(), 2);
    let other = registry
        .records()
        .iter()
        .find(|r| r.name == "notes.tool")
        .expect("an unrelated tool must stay registered");
    assert!(!other.enabled);
    assert_eq!(other.manifest.main, "dist/index.html");
    assert_eq!(other.version, "1.0.0");
    for (path, content) in kept {
        assert_eq!(fs::read_to_string(path).unwrap(), content);
    }
}

#[test]
fn restore_reinstalls_only_missing_tools_and_keeps_installed_ones() {
    let h = home();
    let bundle = write_bundle(h.root("standard"), &FOUR_TOOLS);
    let mut registry = h.empty("plugins");
    registry.seed_preinstalled(&bundle.index, false).unwrap();
    // The user already keeps a newer Awake from the market, switched off.
    let newer = write_bundle(h.root("newer"), &[("zero.awake", "0.2.0")]);
    h.import(
        &newer.index,
        "zero.awake",
        &mut registry,
        PluginSource::Market,
        false,
    );
    assert_eq!(
        note(&registry, "zero.awake"),
        PreinstallToolState::Installed
    );

    let report = registry.restore_preinstalled(&bundle.index).unwrap();
    assert!(report.failed.is_empty());
    assert_eq!(report.installed.len(), 3);
    assert!(report
        .installed
        .iter()
        .all(|r| r.enabled && r.source == PluginSource::Preinstalled));
    // Newer bytes, their disabled intent and their origin are all left alone.
    let awake = installed(&registry, "zero.awake");
    assert_eq!(awake.version, "0.2.0");
    assert!(!awake.enabled);
    assert_eq!(awake.source, PluginSource::Market);
    assert!(registry
        .restore_preinstalled(&bundle.index)
        .unwrap()
        .installed
        .is_empty());
    assert!(!h.root("plugins").join("zero.awake/0.1.0").exists());
}

#[test]
fn restore_after_uninstall_reinstalls_and_clears_the_removal() {
    let h = home();
    let bundle = write_bundle(h.root("standard"), &FOUR_TOOLS);
    let mut registry = h.empty("plugins");
    registry.seed_preinstalled(&bundle.index, true).unwrap();
    registry.uninstall_plugin("zero.paper").unwrap();
    assert_eq!(
        note(&registry, "zero.paper"),
        PreinstallToolState::Uninstalled
    );

    let report = registry.restore_preinstalled(&bundle.index).unwrap();
    assert_eq!(report.installed.len(), 1);
    assert_eq!(report.installed[0].name, "zero.paper");
    assert!(report.installed[0].enabled);
    assert_eq!(
        note(&registry, "zero.paper"),
        PreinstallToolState::Installed
    );
}

#[test]
fn restore_keeps_a_legacy_static_disabled_intent() {
    let h = home();
    let two = write_bundle(
        h.root("two"),
        &[("zero.awake", "0.1.0"), ("zero.paper", "0.1.0")],
    );
    let four = write_bundle(h.root("four"), &FOUR_TOOLS);
    let mut registry = h.legacy(
        "plugins",
        &[("caffeine", true), ("screenshot", false)],
        vec![],
    );
    assert_eq!(registry.seed_preinstalled(&two.index, false).unwrap(), 1);

    let report = registry.restore_preinstalled(&four.index).unwrap();
    assert_eq!(report.installed.len(), 3);
    let snap = installed(&registry, "zero.snap");
    assert!(!snap.enabled);
    assert_eq!(snap.health, PluginHealth::Disabled);
    for id in ["zero.paper", "zero.launch"] {
        assert!(installed(&registry, id).enabled);
    }
}

#[test]
fn interrupted_seed_resumes_and_an_unreferenced_extraction_is_replaced() {
    let h = home();
    let bundle = write_bundle(h.root("standard"), &FOUR_TOOLS);
    let mut registry = h.empty("plugins");
    for package in &bundle.index.packages[..2] {
        assert!(registry.seed_one(&bundle.index, package, true).unwrap());
    }
    // The process ends before the remaining packages and the bundle mark.
    drop(registry);
    // A crash between extraction and the registry write left this behind.
    let orphan = h.root("plugins").join("zero.snap/0.1.0");
    fs::create_dir_all(&orphan).unwrap();
    fs::write(orphan.join("index.html"), "partial").unwrap();

    // The next launch did not create the registry, yet the first one was fresh.
    let mut restarted = PluginRegistry::load_or_seed(h.root("plugins")).unwrap();
    assert!(!restarted.created());
    assert_eq!(
        restarted.seed_preinstalled(&bundle.index, false).unwrap(),
        2
    );
    assert_eq!(restarted.records().len(), 4);
    assert_eq!(fs::read_to_string(orphan.join("index.html")).unwrap(), HTML);
    assert!(IDS
        .iter()
        .all(|id| note(&restarted, id) == PreinstallToolState::Installed));
    assert!(!restarted.updates.preinstall.fresh);
    assert_no_staging(&h.root("plugins"));
}

#[test]
fn write_failures_leave_the_previous_state_on_disk_and_in_memory() {
    let h = home();
    let bundle = write_bundle(h.root("standard"), &[("zero.awake", "0.1.0")]);
    let mut registry = h.legacy("plugins", &[("caffeine", true)], vec![]);
    let root = h.root("plugins");
    let path = root.join("registry.json");
    let loaded = fs::read(&path).unwrap();
    let revision = registry.revision();
    let untouched = |registry: &PluginRegistry| {
        // Compiled or excluded, the static record is all that remains.
        assert!(registry
            .find_record_any("zero.awake")
            .is_some_and(|r| r.protocol_manifest.is_none() && r.enabled));
        assert!(registry
            .records()
            .iter()
            .all(|r| r.protocol_manifest.is_none()));
        assert_eq!(registry.updates.preinstall, PreinstallJournal::default());
        assert_eq!(registry.revision(), revision);
        // The shared install rollback leaves at most an empty tool directory.
        assert!(!root.join("zero.awake/0.1.0").exists());
        assert_no_staging(&root);
    };

    // The downgrade copy cannot be written: nothing may change.
    fs::create_dir_all(root.join("registry.backup.json")).unwrap();
    assert!(registry.seed_preinstalled(&bundle.index, false).is_err());
    untouched(&registry);
    assert_eq!(fs::read(&path).unwrap(), loaded);
    fs::remove_dir(root.join("registry.backup.json")).unwrap();
    fs::write(root.join("registry.backup.json"), &loaded).unwrap();

    // The registry cannot be replaced while a package is being installed.
    fs::rename(&path, root.join("saved.json")).unwrap();
    fs::create_dir_all(&path).unwrap();
    assert!(registry.seed_preinstalled(&bundle.index, false).is_err());
    untouched(&registry);
    fs::remove_dir(&path).unwrap();
    fs::rename(root.join("saved.json"), &path).unwrap();

    // Once the fault clears, the same state converges and survives a restart.
    assert_eq!(registry.seed_preinstalled(&bundle.index, false).unwrap(), 1);
    assert!(installed(&registry, "zero.awake").enabled);
    assert_eq!(
        PluginRegistry::load_or_seed(&root).unwrap().records(),
        registry.records()
    );
}

#[test]
fn tampered_unsigned_or_incompatible_packages_never_install() {
    let h = home();
    let built = write_bundle(h.root("standard"), &FOUR_TOOLS);
    let dir = &built.dir;
    // Bytes changed after signing.
    fs::OpenOptions::new()
        .append(true)
        .open(dir.join("zero.awake-0.1.0.zplugin"))
        .unwrap()
        .write_all(b"tamper")
        .unwrap();
    // The publisher signature is missing.
    fs::remove_file(dir.join("zero.paper-0.1.0.zplugin.signature.json")).unwrap();
    // Signed by a key this host does not trust.
    write_package(dir, "zero.snap", "0.1.0", &untrusted(), |_| {});
    // Requires a provider this host does not have.
    write_package(dir, "zero.launch", "0.1.0", &signing(), |value| {
        value["requiredCapabilities"] = json!([{"id": "missing.provider", "version": "^1.0.0"}]);
    });
    let bundle = reopen(dir.clone(), &FOUR_TOOLS);
    let root = h.root("plugins");

    let mut registry = h.empty("plugins");
    assert_eq!(registry.seed_preinstalled(&bundle.index, true).unwrap(), 0);
    assert!(registry.records().is_empty());
    assert!(IDS.iter().all(|id| !root.join(id).exists()));
    for id in IDS {
        let tool = state(&registry, &bundle.index, id);
        assert_eq!(tool.state, PreinstallToolState::Failed, "{id}");
        assert!(tool.reason.is_some() && tool.restorable);
    }
    assert!(state(&registry, &bundle.index, "zero.awake")
        .reason
        .is_some_and(|reason| reason.contains("measured package")));

    // The same bytes are not retried on every launch.
    drop(registry);
    let mut restarted = PluginRegistry::load_or_seed(&root).unwrap();
    assert_eq!(restarted.seed_preinstalled(&bundle.index, true).unwrap(), 0);
    assert!(restarted.records().is_empty());
    // An explicit action retries and reports every failure.
    let report = restarted.restore_preinstalled(&bundle.index).unwrap();
    assert!(report.installed.is_empty());
    assert_eq!(report.failed.len(), 4);
    assert!(IDS.iter().all(|id| !root.join(id).exists()));
    assert_no_staging(&root);
}

#[test]
fn installing_clears_a_removal_and_uninstalling_records_it_again() {
    let h = home();
    let bundle = write_bundle(h.root("standard"), &[("zero.awake", "0.1.0")]);
    let mut registry = h.empty("plugins");
    registry.seed_preinstalled(&bundle.index, true).unwrap();
    registry.uninstall_plugin("zero.awake").unwrap();
    assert_eq!(
        note(&registry, "zero.awake"),
        PreinstallToolState::Uninstalled
    );

    // The user brings the same tool back from the market.
    let record = h.import(
        &bundle.index,
        "zero.awake",
        &mut registry,
        PluginSource::Market,
        true,
    );
    assert_eq!(record.source, PluginSource::Market);
    assert_eq!(
        note(&registry, "zero.awake"),
        PreinstallToolState::Installed
    );
    registry.uninstall_plugin("zero.awake").unwrap();
    assert_eq!(
        note(&registry, "zero.awake"),
        PreinstallToolState::Uninstalled
    );
}

#[test]
fn malformed_indexes_and_unsafe_files_are_rejected() {
    let h = home();
    let good = write_bundle(h.root("good"), &[("zero.awake", "0.1.0")]);
    let digest = good.index.packages[0].sha256.clone();
    let awake = entry("zero.awake", "0.1.0", &digest);
    let one = |package: Value| json!([package]);
    // Copy the valid files, then replace only the index.
    let case = |name: &str, packages: Value| {
        let dir = h.root(name);
        fs::create_dir_all(&dir).unwrap();
        for file in ARCHIVE_FILES {
            fs::copy(good.dir.join(file), dir.join(file)).unwrap();
        }
        fs::write(
            dir.join(INDEX_FILE),
            json!({"schemaVersion": 1, "packages": packages}).to_string(),
        )
        .unwrap();
        dir
    };
    let mut foreign = awake.clone();
    foreign["archive"] = json!("elsewhere.zplugin");
    let mut unknown = awake.clone();
    unknown["extra"] = json!(1);
    let mut duplicate_id = awake.clone();
    duplicate_id["pluginId"] = json!("zero.paper");
    let mut uppercase = awake.clone();
    uppercase["pluginId"] = json!("Zero.Awake");
    uppercase["archive"] = json!("Zero.Awake-0.1.0.zplugin");
    let many: Vec<_> = (0..17)
        .map(|n| entry(&format!("zero.tool{n}"), "0.1.0", &digest))
        .collect();

    let valid = case("valid", one(awake.clone()));
    let valid = PreinstallBundle::open(&valid).unwrap();
    assert_eq!(valid.packages, good.index.packages);
    assert_eq!(valid.fingerprint(), good.index.fingerprint());
    for (name, packages) in [
        ("unknown-field", one(unknown)),
        ("foreign-archive", one(foreign)),
        ("other-id-same-archive", one(duplicate_id)),
        ("invalid-id", one(uppercase)),
        ("duplicate", json!([awake, awake.clone()])),
        ("empty", json!([])),
        ("too-many", json!(many)),
        ("digest-case", {
            let mut package = awake.clone();
            package["sha256"] = json!(digest.to_uppercase());
            one(package)
        }),
        ("bad-version", one(entry("zero.awake", "1.0", &digest))),
    ] {
        let dir = case(name, packages);
        assert!(
            PreinstallBundle::open(&dir).is_err(),
            "{name} must be rejected"
        );
    }
    let bad_schema = |schema: Value| {
        let dir = case("schema", one(awake.clone()));
        fs::write(
            dir.join(INDEX_FILE),
            json!({"schemaVersion": schema, "packages": [awake.clone()]}).to_string(),
        )
        .unwrap();
        PreinstallBundle::open(&dir).is_err()
    };
    assert!(bad_schema(json!(2)) && bad_schema(json!("1")));

    let missing = case("missing-archive", one(awake.clone()));
    fs::remove_file(missing.join(ARCHIVE_FILES[0])).unwrap();
    assert!(PreinstallBundle::open(&missing).is_err());
    let directory = case("directory", one(awake.clone()));
    fs::remove_file(directory.join(ARCHIVE_FILES[0])).unwrap();
    fs::create_dir(directory.join(ARCHIVE_FILES[0])).unwrap();
    assert!(PreinstallBundle::open(&directory).is_err());
    let oversized = case("oversized", one(awake.clone()));
    fs::write(oversized.join(INDEX_FILE), vec![b' '; 64 * 1024 + 1]).unwrap();
    assert!(PreinstallBundle::open(&oversized).is_err());
    let unsigned = case("unsigned", one(awake.clone()));
    fs::remove_file(unsigned.join(ARCHIVE_FILES[1])).unwrap();
    // The layout is valid; the missing signature stops the install instead.
    assert!(PreinstallBundle::open(&unsigned).is_ok());
    // A development identity is an ordinary import and never has a sidecar.
    let development = h.root("development");
    fs::create_dir_all(&development).unwrap();
    write_package(&development, "example.awake", "0.1.0", &signing(), |_| {});
    fs::remove_file(development.join(format!("{}.signature.json", "example.awake-0.1.0.zplugin")))
        .unwrap();
    let development = reopen(development, &[("example.awake", "0.1.0")]);
    assert_eq!(development.index.packages[0].plugin_id, "example.awake");

    #[cfg(unix)]
    {
        let linked = case("symlink", one(awake.clone()));
        fs::remove_file(linked.join(ARCHIVE_FILES[0])).unwrap();
        std::os::unix::fs::symlink(
            good.dir.join(ARCHIVE_FILES[0]),
            linked.join(ARCHIVE_FILES[0]),
        )
        .unwrap();
        assert!(PreinstallBundle::open(&linked).is_err());
    }
}

#[test]
fn development_identities_seed_as_ordinary_imports_without_publisher_authority() {
    let h = home();
    let dir = h.root("development");
    fs::create_dir_all(&dir).unwrap();
    write_package(&dir, "example.awake", "0.1.0", &signing(), |_| {});
    fs::remove_file(dir.join("example.awake-0.1.0.zplugin.signature.json")).unwrap();
    let bundle = reopen(dir, &[("example.awake", "0.1.0")]);
    let mut registry = h.empty("plugins");
    assert_eq!(registry.seed_preinstalled(&bundle.index, true).unwrap(), 1);
    let record = installed(&registry, "example.awake");
    assert_eq!(record.source, PluginSource::Preinstalled);
    assert!(record.publisher_signature.is_none());
    assert!(!crate::plugins::updates::official(record));
    // Without authority it is still removed on request and not reseeded.
    registry.uninstall_plugin("example.awake").unwrap();
    drop(registry);
    let mut restarted = PluginRegistry::load_or_seed(h.root("plugins")).unwrap();
    restarted.seed_preinstalled(&bundle.index, true).unwrap();
    assert!(restarted.records().is_empty());
}

#[test]
fn resolve_reads_only_the_resource_subdirectory_or_nothing() {
    let h = home();
    assert!(resolve(None).unwrap().is_none());
    assert!(resolve(Some(&h.0)).unwrap().is_none());
    let bundle = write_bundle(h.root("resources/preinstall"), &[("zero.awake", "0.1.0")]);
    assert_eq!(
        resolve(Some(&h.root("resources"))).unwrap(),
        Some(bundle.index)
    );
    fs::remove_file(bundle.dir.join(INDEX_FILE)).unwrap();
    assert_eq!(
        resolve(Some(&h.root("resources"))),
        Err("preinstall.file".to_string())
    );
}
