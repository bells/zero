use super::*;
use crate::plugins::{
    package::*,
    publisher::*,
    scheduler::{Schedule, Scheduler},
    web_runtime::owner_from_registry,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use zip::{write::SimpleFileOptions, ZipWriter};

const ID: &str = "zero.paper";
const PREF: &str = "paper.preferences.v1";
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
fn home() -> Home {
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).unwrap();
    let root = std::env::temp_dir().join(format!(
        "zero-paper-update-{:x}",
        u128::from_ne_bytes(nonce)
    ));
    fs::create_dir(&root).unwrap();
    TEST_AUTHORITY.with(|k| {
        *k.borrow_mut() = Some(TrustedPublisher {
            key_id: "test-only".into(),
            public_key: signing().verifying_key().to_bytes(),
            allowed_plugin_ids: vec![ID.into()],
        })
    });
    Home(root.canonicalize().unwrap())
}
struct Package {
    path: PathBuf,
    sig: OfficialPackageSignature,
}
impl Package {
    fn prepare(&self, r: &PluginRegistry) -> PreparedPluginPackage {
        prepare_plugin_package_with_authority(&self.path, &r.intake_root(), Some(&self.sig))
            .unwrap()
    }
    fn request(&self, r: &PluginRegistry) -> Request {
        Request {
            target: Target {
                plugin_id: ID.into(),
                version: self.sig.plugin_version.clone(),
                sha256: self.sig.sha256.clone(),
                registry_revision: r.revision(),
            },
            package_path: Some(self.path.to_string_lossy().into()),
            downgrade: false,
            timing: Timing::Restart,
            approved_permissions: vec![],
            approved_origins: vec![],
        }
    }
}
impl Home {
    fn package(&self, version: &str, extra: bool, migrate: bool) -> Package {
        let mut m: Value = serde_json::from_str(include_str!(
            "../../../../src/plugins/bingWallpaper/package/manifest.json"
        ))
        .unwrap();
        m["version"] = json!(version);
        if extra {
            m["permissions"]
                .as_array_mut()
                .unwrap()
                .push(json!("ui.message"));
        }
        let path = self.0.join(format!("{version}.zplugin"));
        let mut zip = ZipWriter::new(fs::File::create(&path).unwrap());
        let mut file = |name: &str, content: &str| {
            zip.start_file(
                name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        };
        file("manifest.json", &m.to_string());
        file("index.html", "<main>Paper</main>");
        file("background.js", "export {};");
        if migrate {
            file(
                "storage-schema.json",
                &json!({PREF:{"version":2,"defaults":{"theme":"light"}}}).to_string(),
            )
        }
        zip.finish().unwrap();
        let mut sig = OfficialPackageSignature {
            schema_version: 1,
            key_id: "test-only".into(),
            plugin_id: ID.into(),
            plugin_version: version.into(),
            sha256: sha256_hex(&fs::read(&path).unwrap()),
            signature: String::new(),
        };
        sig.signature = STANDARD.encode(
            signing()
                .sign(&official_package_signature_payload(&sig).unwrap())
                .to_bytes(),
        );
        let sidecar = path.with_extension("zplugin.signature.json");
        fs::write(&sidecar, serde_json::to_vec(&sig).unwrap()).unwrap();
        assert_eq!(read_signature_sidecar(&sidecar).unwrap(), sig);
        Package { path, sig }
    }
    fn open(&self) -> PluginRegistry {
        PluginRegistry::load_or_seed(self.0.join("plugins")).unwrap()
    }
    fn installed(&self, enabled: bool) -> PluginRegistry {
        let mut r = self.open();
        if r.records().iter().any(|r| r.name == ID) {
            r.uninstall_plugin(ID).unwrap();
        }
        let package = self.package("0.1.0", false, false);
        let p = package.prepare(&r);
        let approved = p.report.manifest.as_ref().unwrap().permissions.clone();
        r.install_prepared(
            InstallPluginPackageInput {
                package_path: String::new(),
                publisher_signature: Some(package.sig.clone()),
                expected_sha256: Some(package.sig.sha256.clone()),
                approved_permissions: approved,
                enabled: Some(enabled),
            },
            PluginSource::Local,
            None,
            p,
        )
        .unwrap();
        let data = r.plugin_data_root(ID);
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("storage.json"),json!({PREF:{"schemaVersion":1,"settings":{"version":1,"autoChangeDaily":true},"lastApplied":null,"manualOverrideUntil":172800000,"pendingIntent":{"operationId":"attempt-1","wallpaperId":"image","publicationDate":null,"origin":"manual","startedAt":123},"recoveryIntent":null}}).to_string()).unwrap();
        r
    }
}
fn enqueue(r: &mut PluginRegistry, p: &Package, down: bool) -> Result<Outcome, String> {
    let mut request = p.request(r);
    if down {
        request.downgrade = true;
        request.package_path = None;
    }
    let (installed, entry, _) = r.review(&request, &checks::Checks::default())?;
    let prepared = p.prepare(r);
    r.enqueue(request, installed, entry, p.sig.clone(), prepared)
}
fn switch(r: &mut PluginRegistry) -> Result<PluginRecord, String> {
    let pending = r.updates.pending.get(ID).ok_or("updates.stale")?.clone();
    let archive = r.archive_path(ID, &pending.target.sha256)?;
    let prepared =
        prepare_plugin_package_with_authority(&archive, &r.intake_root(), Some(&pending.signature))
            .map_err(|e| e.message)?;
    let plan = data::Migration::plan(&r.plugin_data_root(ID), &prepared.extracted_root)?;
    let record = r.begin_switch(&pending, prepared, plan)?;
    if record.enabled {
        r.updates.recovery[ID]
            .migration
            .apply(&r.plugin_data_root(ID), false)?;
    }
    Ok(record)
}

#[test]
fn signed_paper_restart_rebind_and_downgrade_keep_current_data() {
    let h = home();
    let mut r = h.installed(true);
    let before = r.current(ID).unwrap().clone();
    let old = h.package("0.1.0", false, false);
    let next = h.package("0.1.1", false, false);
    println!(
        "host {} Paper {} -> {}",
        env!("CARGO_PKG_VERSION"),
        old.sig.sha256,
        next.sig.sha256
    );
    let data = r.plugin_data_root(ID).join("storage.json");
    let mut settings: Value = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
    let external = h.0.join("wallpaper.jpg");
    fs::write(&external, b"external").unwrap();
    let store = Scheduler::open(&r.scheduler_path()).unwrap();
    let schedule = Schedule {
        task_id: "daily".into(),
        event_id: "paper.daily".into(),
        next_at_ms: 9999,
        payload: json!(null),
    };
    store
        .upsert(&transaction::owner(&before).unwrap(), schedule.clone())
        .unwrap();
    assert_eq!(
        enqueue(&mut r, &next, false).unwrap().phase,
        Phase::WaitingRestart
    );
    assert!(enqueue(&mut r, &next, false).is_err());
    drop(store);
    drop(r);
    let mut r = h.open();
    let after = switch(&mut r).unwrap();
    assert!(owner_from_registry(&r, ID, "zero.paper.main").is_err());
    let store = Scheduler::open(&r.scheduler_path()).unwrap();
    transaction::rebind(Some(&store), &before, &after).unwrap();
    r.finish_switch(ID, false).unwrap();
    assert!(owner_from_registry(&r, ID, "zero.paper.main").is_ok());
    drop(store);
    drop(r);
    let mut r = h.open();
    assert_eq!(r.current(ID).unwrap().version, "0.1.1");
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&data).unwrap()).unwrap(),
        settings
    );
    let store = Scheduler::open(&r.scheduler_path()).unwrap();
    assert_eq!(
        store.snapshot().unwrap(),
        vec![(transaction::owner(&after).unwrap(), schedule.clone())]
    );
    settings[PREF]["settings"]["autoChangeDaily"] = json!(false);
    fs::write(&data, settings.to_string()).unwrap();
    enqueue(&mut r, &old, true).unwrap();
    let back = switch(&mut r).unwrap();
    transaction::rebind(Some(&store), &after, &back).unwrap();
    r.finish_switch(ID, false).unwrap();
    assert_eq!(back.version, before.version);
    assert_eq!(
        store.snapshot().unwrap(),
        vec![(transaction::owner(&before).unwrap(), schedule)]
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(data).unwrap()).unwrap(),
        settings
    );
    assert_eq!(fs::read(external).unwrap(), b"external");
    let task = store.claim_due(10000).unwrap().unwrap();
    assert!(store.busy(ID));
    assert!(transaction::rebind(Some(&store), &before, &after).is_err());
    assert!(store.claim_due(10000).unwrap().is_none());
    store.complete(&task).unwrap();
    assert!(!store.busy(ID));
}

#[test]
fn failed_activation_commit_and_crash_restore_only_migrated_keys() {
    for fault in ["activation", "commit", "restart", "write"] {
        let h = home();
        let mut r = h.installed(true);
        let old = r.current(ID).unwrap().clone();
        let next = h.package("0.1.1", false, true);
        let data = r.plugin_data_root(ID).join("storage.json");
        let before: Value = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
        enqueue(&mut r, &next, false).unwrap();
        let registry = r.root.join("registry.json");
        if fault == "write" {
            fs::rename(&registry, r.root.join("saved.json")).unwrap();
            fs::create_dir(&registry).unwrap();
            assert!(switch(&mut r).is_err());
            assert_eq!(r.current(ID).unwrap(), &old);
            assert_eq!(
                serde_json::from_slice::<Value>(&fs::read(&data).unwrap()).unwrap(),
                before
            );
            continue;
        }
        switch(&mut r).unwrap();
        let migrated: Value = serde_json::from_slice(&fs::read(&data).unwrap()).unwrap();
        assert_eq!(migrated[PREF]["schemaVersion"], 2);
        if fault == "restart" {
            drop(r);
            r = h.open();
        } else {
            if fault == "commit" {
                let saved = r.root.join("saved.json");
                fs::rename(&registry, &saved).unwrap();
                fs::create_dir(&registry).unwrap();
                assert!(r.finish_switch(ID, false).is_err());
                fs::remove_dir(&registry).unwrap();
                fs::rename(saved, &registry).unwrap();
            }
            assert_eq!(
                r.rollback(ID, None, fault).unwrap().phase,
                Phase::RolledBack
            );
        }
        assert_eq!(r.current(ID).unwrap(), &old);
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&data).unwrap()).unwrap(),
            before
        );
        assert_eq!(h.open().current(ID).unwrap(), &old);
    }
}
#[test]
fn stale_uninstalled_tampered_unsigned_or_unapproved_never_replace() {
    let h = home();
    let mut r = h.installed(true);
    let old = r.current(ID).unwrap().clone();
    let p = h.package("0.1.1", true, false);
    assert!(prepare_plugin_package_with_authority(&p.path, &r.intake_root(), None).is_err());
    assert_eq!(
        enqueue(&mut r, &p, false).unwrap().phase,
        Phase::AwaitingPermission
    );
    assert!(r.updates.pending.is_empty());
    let collision = h.package("0.1.0", true, false);
    assert_eq!(
        enqueue(&mut r, &collision, false).unwrap_err(),
        "updates.digest"
    );
    let req = p.request(&r);
    let prepared = p.prepare(&r);
    fs::OpenOptions::new()
        .append(true)
        .open(&p.path)
        .unwrap()
        .write_all(b"tamper")
        .unwrap();
    assert!(
        prepare_plugin_package_with_authority(&p.path, &r.intake_root(), Some(&p.sig)).is_err()
    );
    assert_eq!(r.current(ID).unwrap(), &old);
    r.uninstall_plugin(ID).unwrap();
    assert!(r.enqueue(req, old, None, p.sig, prepared).is_err());
    assert!(h.open().current(ID).is_err());
}

#[test]
fn disabled_waits_for_enable_and_new_schema_refuses_lossy_downgrade() {
    let h = home();
    let mut r = h.installed(false);
    let next = h.package("0.1.1", false, true);
    let old = h.package("0.1.0", false, false);
    enqueue(&mut r, &next, false).unwrap();
    assert!(!switch(&mut r).unwrap().enabled);
    assert_eq!(
        r.finish_switch(ID, false).unwrap().phase,
        Phase::AwaitingActivation
    );
    drop(r);
    let mut r = h.open();
    assert!(r.set_enabled_and_save(ID, true).is_err());
    assert!(owner_from_registry(&r, ID, "zero.paper.main").is_err());
    r.updates.recovery[ID]
        .migration
        .apply(&r.plugin_data_root(ID), false)
        .unwrap();
    r.finish_switch(ID, true).unwrap();
    enqueue(&mut r, &old, true).unwrap();
    assert_eq!(switch(&mut r).unwrap_err(), "updates.data");
    assert_eq!(r.current(ID).unwrap().version, "0.1.1");
}
#[test]
fn emergency_requires_monotonic_targeted_proof_even_offline() {
    let h = home();
    let mut r = h.installed(true);
    let keys = trusted_publishers().unwrap();
    let notice = |sequence, disabled| {
        let mut n = emergency::Notice {
            plugin_id: ID.into(),
            version: "0.1.0".into(),
            sequence,
            disabled,
            key_id: "test-only".into(),
            signature: String::new(),
        };
        n.signature = STANDARD.encode(signing().sign(&n.payload()).to_bytes());
        n
    };
    let mut forged = notice(3, true);
    forged.sequence = 4;
    for mut history in [
        vec![notice(1, true), notice(2, false)],
        vec![notice(2, false), notice(1, true)],
    ] {
        history.push(forged.clone());
        assert_eq!(emergency::latest(history, &keys), vec![notice(2, false)]);
    }
    assert!(!r.accept_notice(forged, &keys).unwrap());
    assert!(owner_from_registry(&r, ID, "zero.paper.main").is_ok());
    assert!(r.accept_notice(notice(5, true), &keys).unwrap());
    let mut r = h.open();
    let mut forged = notice(6, false);
    forged.version = "0.1.1".into();
    assert!(!r.accept_notice(forged, &keys).unwrap());
    assert!(!r.accept_notice(notice(4, false), &keys).unwrap());
    assert!(r.set_enabled_and_save(ID, true).is_err());
    assert!(owner_from_registry(&r, ID, "zero.paper.main").is_err());
    assert!(r.accept_notice(notice(6, false), &keys).unwrap());
    assert!(owner_from_registry(&r, ID, "zero.paper.main").is_ok());
}

#[test]
fn open_edits_and_inflight_calls_retain_the_old_session_until_close() {
    use crate::plugins::{protocol::PluginRequest, session::Sessions};
    let h = home();
    let mut r = h.installed(true);
    let old = owner_from_registry(&r, ID, "zero.paper.main").unwrap();
    let mut sessions = Sessions::default();
    let now = std::time::Instant::now();
    let info = sessions.issue(old.clone(), now).unwrap();
    let label = format!("plugin-{}", info.session_id);
    sessions
        .ready(&info.session_id, &label, info.generation, now)
        .unwrap();
    assert!(sessions.busy(ID)); // protects an unsaved document even without a request
    let req = PluginRequest {
        protocol_version: "1.0.0".into(),
        request_id: "read-1".into(),
        session_id: info.session_id,
        generation: info.generation,
        method: "storage.get".into(),
        payload: json!({"key":PREF}),
    };
    sessions.begin(&label, &req, &old, true, now).unwrap();
    let next = h.package("0.1.1", false, false);
    let mut request = next.request(&r);
    request.timing = Timing::Idle;
    let installed = r.current(ID).unwrap().clone();
    let result = r
        .enqueue(request, installed, None, next.sig.clone(), next.prepare(&r))
        .unwrap();
    assert_eq!(result.phase, Phase::WaitingIdle);
    assert!(sessions.busy(ID));
    assert!(sessions.can_commit(&label, &req, now).is_ok());
    assert_eq!(r.current(ID).unwrap().version, "0.1.0");
    sessions.close_window(&label);
    assert!(!sessions.busy(ID));
    switch(&mut r).unwrap();
    r.finish_switch(ID, false).unwrap();
    let new = owner_from_registry(&r, ID, "zero.paper.main").unwrap();
    assert!(sessions
        .commit_live::<()>(&label, &req, &new, true, now, || panic!("late commit"))
        .is_err());
}

#[test]
fn stale_confirmation_after_toggle_or_same_version_reinstall_is_rejected() {
    let h = home();
    let mut r = h.installed(true);
    let p = h.package("0.1.1", false, false);
    let request = p.request(&r);
    let original = r.current(ID).unwrap().clone();
    let prepared = p.prepare(&r);
    r.set_enabled_and_save(ID, false).unwrap();
    r.set_enabled_and_save(ID, true).unwrap();
    assert!(r.review(&request, &checks::Checks::default()).is_err());
    assert!(r
        .enqueue(request, original, None, p.sig.clone(), prepared)
        .is_err());
    let request = p.request(&r);
    let original = r.current(ID).unwrap().clone();
    drop(r);
    let mut r = h.installed(true);
    assert_eq!(r.current(ID).unwrap(), &original);
    assert!(r
        .enqueue(request, original, None, p.sig.clone(), p.prepare(&r))
        .is_err());
    assert!(r.updates.pending.is_empty());
}
#[test]
fn restored_compatibility_respects_intent_and_revoked_access_never_returns() {
    for enabled in [true, false] {
        let h = home();
        let mut r = h.installed(enabled);
        let i = r.records.iter().position(|r| r.name == ID).unwrap();
        r.records[i].health = PluginHealth::Incompatible;
        r.save().unwrap();
        let mut r = h.open();
        assert_eq!(r.current(ID).unwrap().enabled, enabled);
        assert_eq!(
            owner_from_registry(&r, ID, "zero.paper.main").is_ok(),
            enabled
        );
        if !enabled {
            continue;
        }
        let next = h.package("0.1.1", false, false);
        let old = h.package("0.1.0", false, false);
        enqueue(&mut r, &next, false).unwrap();
        switch(&mut r).unwrap();
        r.finish_switch(ID, false).unwrap();
        r.records[i].approved_permissions.clear();
        r.save().unwrap();
        assert_eq!(
            enqueue(&mut r, &old, true).unwrap_err(),
            "updates.permission"
        );
        assert!(r.set_enabled_and_save(ID, true).is_err());
        assert!(owner_from_registry(&r, ID, "zero.paper.main").is_err());
        assert!(h
            .open()
            .current(ID)
            .unwrap()
            .approved_permissions
            .is_empty());
    }
}
#[test]
fn only_signed_sidecar_and_matching_user_review_can_expand_access() {
    let h = home();
    let mut r = h.installed(true);
    let p = h.package("0.1.1", true, false);
    let need = enqueue(&mut r, &p, false).unwrap();
    assert_eq!(need.phase, Phase::AwaitingPermission);
    let mut req = p.request(&r);
    req.approved_permissions = need.permissions;
    let record = r.current(ID).unwrap().clone();
    r.enqueue(req, record, None, p.sig.clone(), p.prepare(&r))
        .unwrap();
    assert!(!r
        .current(ID)
        .unwrap()
        .approved_permissions
        .contains(&PluginPermission::UiMessage));
    r.set_enabled_and_save(ID, false).unwrap();
    assert!(switch(&mut r).is_err());
    assert!(r.updates.pending.is_empty());
    assert_eq!(r.current(ID).unwrap().version, "0.1.0");
}

#[test]
fn damaged_storage_fences_only_the_affected_record_and_retries_recovery() {
    let h = home();
    let mut r = h.installed(true);
    let next = h.package("0.1.1", false, true);
    enqueue(&mut r, &next, false).unwrap();
    switch(&mut r).unwrap();
    let path = r.plugin_data_root(ID).join("storage.json");
    let valid = fs::read(&path).unwrap();
    fs::write(&path, b"unreadable").unwrap();
    drop(r);
    let r = h.open();
    assert_eq!(r.updates.outcomes[ID].reason, "updates.recovery");
    assert!(owner_from_registry(&r, ID, "zero.paper.main").is_err());
    assert_eq!(fs::read(&path).unwrap(), b"unreadable");
    drop(r);
    fs::write(&path, valid).unwrap();
    let r = h.open();
    assert_eq!(r.current(ID).unwrap().version, "0.1.0");
    assert!(owner_from_registry(&r, ID, "zero.paper.main").is_ok());
}

#[test]
fn corrupt_preferences_start_paused_and_valid_settings_survive_restart() {
    let h = home();
    let market = crate::plugins::market::PluginMarketState::default();
    let state = checks::UpdateChecks::initialize(&h.0, &market);
    state
        .change(|s| {
            s.paused = true;
            s.skipped.insert(ID.into(), "0.1.1".into());
        })
        .unwrap();
    let reopened = checks::UpdateChecks::initialize(&h.0, &market)
        .snapshot()
        .unwrap();
    assert!(reopened.paused);
    assert_eq!(reopened.skipped[ID], "0.1.1");
    fs::write(h.0.join(".update-checks.json"), b"corrupt").unwrap();
    let repaired = checks::UpdateChecks::initialize(&h.0, &market)
        .snapshot()
        .unwrap();
    assert!(repaired.paused);
    assert!(repaired.retry_at.is_some());
}

#[test]
fn an_active_record_or_rollback_copy_keeps_its_extracted_version() {
    let h = home();
    let mut r = h.installed(true);
    let current = r.current(ID).unwrap().clone();
    let extracted = PathBuf::from(current.installed_path.as_deref().unwrap());
    assert!(!r.version_root_unreferenced(ID, &extracted));
    // Only the rollback copy refers to it.
    r.updates.previous.insert(ID.into(), current);
    r.records.retain(|record| record.name != ID);
    assert!(!r.version_root_unreferenced(ID, &extracted));
    r.updates.previous.clear();
    assert!(r.version_root_unreferenced(ID, &extracted));
}
