//! Only signed, independently installed Web packages participate. Bundled native
//! tools, preview identities and the File engine have separate release policies.
pub mod checks;
mod data;
pub mod emergency;
mod runtime;
mod transaction;
use super::{
    contracts::{
        InstallPluginPackageInput, PluginHealth, PluginMarketEntry, PluginPermission, PluginRecord,
        PluginSource,
    },
    package::PreparedPluginPackage,
    publisher::OfficialPackageSignature,
    registry::{PluginRegistry, PluginRegistryState},
};
pub use runtime::{enable_if_pending, initialize, submit};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tauri::{Emitter, Manager};

fn io_error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn safe(path: &Path) -> Result<(), String> {
    crate::path_safety::validate_absolute_no_symlinks(path).map_err(|_| "updates.path".into())
}
fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    safe(path)?;
    if !fs::metadata(path).map_err(io_error)?.is_file() {
        return Err("updates.path".into());
    }
    let mut bytes = vec![];
    fs::File::open(path)
        .map_err(io_error)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > limit {
        return Err("updates.size".into());
    }
    Ok(bytes)
}
pub(super) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    safe(path)?;
    let parent = path.parent().ok_or("updates.path")?;
    fs::create_dir_all(parent).map_err(io_error)?;
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).map_err(io_error)?;
    let tmp = parent.join(format!(".update-{:x}.tmp", u128::from_ne_bytes(nonce)));
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(io_error)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = result.and_then(|_| super::registry::atomic_replace_file(&tmp, path)) {
        let _ = fs::remove_file(tmp);
        return Err(e.to_string());
    }
    #[cfg(unix)]
    if let Ok(dir) = fs::File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}
pub fn official(record: &PluginRecord) -> bool {
    record.name.starts_with("zero.")
        && record.protocol_manifest.is_some()
        && record.publisher_signature.is_some()
}
pub fn notify(app: &tauri::AppHandle) {
    for window in ["main", "tray"] {
        let _ = app.emit_to(window, "plugin-updates-changed", ());
    }
}
fn publish(app: &tauri::AppHandle, id: &str) {
    crate::commands::plugins::publish_registry(app, vec![id.into()], "updated");
    let _ = crate::services::status_bar::refresh_status_bar(app);
    notify(app);
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    pub plugin_id: String,
    pub version: String,
    pub sha256: String,
    pub registry_revision: u64,
}
impl Target {
    fn matches(&self, entry: &PluginMarketEntry) -> bool {
        self.plugin_id == entry.name
            && self.version == entry.version
            && Some(&self.sha256) == entry.sha256.as_ref()
    }
    fn result(&self, phase: Phase, reason: &str) -> Outcome {
        Outcome {
            target: self.clone(),
            phase,
            reason: reason.into(),
            permissions: vec![],
            origins: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Timing {
    Idle,
    Restart,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    AwaitingPermission,
    WaitingIdle,
    WaitingRestart,
    AwaitingActivation,
    Committed,
    RolledBack,
    Failed,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    #[serde(flatten)]
    pub target: Target,
    pub phase: Phase,
    pub reason: String,
    pub permissions: Vec<PluginPermission>,
    pub origins: Vec<String>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub target: Target,
    pub timing: Timing,
    pub package_path: Option<String>,
    pub downgrade: bool,
    #[serde(default)]
    pub approved_permissions: Vec<PluginPermission>,
    #[serde(default)]
    pub approved_origins: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    target: Target,
    installed: PluginRecord,
    timing: Timing,
    signature: OfficialPackageSignature,
    market: Option<PluginMarketEntry>,
    downgrade: bool,
    permissions: Vec<PluginPermission>,
    origins: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Recovery {
    old: PluginRecord,
    target: Target,
    migration: data::Migration,
    disabled: bool,
}
#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Journal {
    notices: Vec<emergency::Notice>,
    previous: HashMap<String, PluginRecord>,
    pending: HashMap<String, Pending>,
    recovery: HashMap<String, Recovery>,
    outcomes: HashMap<String, Outcome>,
    digests: HashMap<String, String>,
    changed: HashMap<String, u64>,
    pub(super) preinstall: super::preinstall::PreinstallJournal,
}
impl Journal {
    pub fn touch(&mut self, id: &str, next_revision: u64) {
        self.changed.insert(id.into(), next_revision);
    }
    pub fn unchanged_since(&self, t: &Target) -> bool {
        self.changed
            .get(&t.plugin_id)
            .is_none_or(|r| *r <= t.registry_revision)
    }
    pub fn blocked(&self, id: &str, version: &str) -> bool {
        self.notices
            .iter()
            .any(|n| n.plugin_id == id && n.version == version && n.disabled)
    }
    pub fn forget(&mut self, id: &str) {
        self.previous.remove(id);
        self.pending.remove(id);
        self.recovery.remove(id);
        self.outcomes.remove(id);
    }
    pub fn verify_notices(&mut self) -> Result<(), String> {
        if !self.notices.is_empty() {
            let keys = super::publisher::trusted_publishers().map_err(io_error)?;
            self.notices.retain(|n| n.valid(&keys));
        }
        Ok(())
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub registry_revision: u64,
    pub checks: checks::Checks,
    pub candidates: Vec<Target>,
    pub previous: Vec<Target>,
    pub blocked: Vec<String>,
    pub outcomes: Vec<Outcome>,
}
impl PluginRegistry {
    pub fn status(&self, mut checks: checks::Checks) -> Status {
        let mut candidates = vec![];
        let mut previous = vec![];
        let mut blocked = vec![];
        for record in self.records().iter().filter(|r| official(r)) {
            let id = &record.name;
            if self.updates.blocked(id, &record.version) {
                blocked.push(id.clone())
            }
            if self.updates.pending.contains_key(id) || self.updates.recovery.contains_key(id) {
                continue;
            }
            let target = |version: &str, sha256: &str| Target {
                plugin_id: id.clone(),
                version: version.into(),
                sha256: sha256.into(),
                registry_revision: self.revision(),
            };
            if let Some(entry) = checks
                .candidate(record)
                .filter(|e| !self.updates.blocked(id, &e.version))
            {
                if let Some(hash) = &entry.sha256 {
                    candidates.push(target(&entry.version, hash))
                }
            }
            if let Some(p) = self
                .updates
                .previous
                .get(id)
                .filter(|p| !self.updates.blocked(id, &p.version))
            {
                if let Some(hash) = &p.package_sha256 {
                    if self.archive_path(id, hash).is_ok_and(|path| path.is_file()) {
                        previous.push(target(&p.version, hash))
                    }
                }
            }
        }
        // A cached P1 decision was computed for one installed version only.
        if let Some(snapshot) = &mut checks.market {
            let installed = |id: &str| {
                self.records
                    .iter()
                    .find(|r| r.name == id)
                    .map(|r| r.version.clone())
            };
            snapshot
                .selections
                .retain(|s| s.installed_version == installed(&s.plugin_id));
            for e in &mut snapshot.entries {
                e.installed_version = installed(&e.name);
            }
        }
        Status {
            registry_revision: self.revision(),
            checks,
            candidates,
            previous,
            blocked,
            outcomes: self.updates.outcomes.values().cloned().collect(),
        }
    }
    fn accept_notice(
        &mut self,
        notice: emergency::Notice,
        keys: &[super::publisher::TrustedPublisher],
    ) -> Result<bool, String> {
        if !notice.valid(keys) {
            return Ok(false);
        }
        let id = notice.plugin_id.clone();
        let version = notice.version.clone();
        let same = |n: &emergency::Notice| n.plugin_id == id && n.version == version;
        if self
            .updates
            .notices
            .iter()
            .any(|n| same(n) && n.sequence >= notice.sequence)
        {
            return Ok(false);
        }
        let prev = self.updates.clone();
        let old = self.records.clone();
        self.updates.notices.retain(|n| !same(n));
        let disabled = notice.disabled;
        self.updates.notices.push(notice);
        self.updates.touch(&id, self.revision() + 1);
        let mut affected = false;
        if let Some(record) = self
            .records
            .iter_mut()
            .find(|r| r.name == id && r.version == version && official(r))
        {
            affected = true;
            record.health = if disabled {
                PluginHealth::Incompatible
            } else {
                effective_health(record)
            };
        }
        if disabled
            && self
                .updates
                .pending
                .get(&id)
                .is_some_and(|p| p.target.version == version)
        {
            self.cancel_pending(&id);
        }
        if let Err(e) = self.save() {
            self.updates = prev;
            self.records = old;
            return Err(e);
        }
        Ok(affected)
    }
    pub fn cancel_pending(&mut self, id: &str) {
        if let Some(p) = self.updates.pending.remove(id) {
            self.updates
                .outcomes
                .insert(id.into(), p.target.result(Phase::Failed, "updates.stale"));
        }
    }
}
pub fn effective_health(r: &PluginRecord) -> PluginHealth {
    if !super::compatibility::check_record(r).compatible
        || !r
            .manifest
            .permissions
            .iter()
            .all(|p| r.approved_permissions.contains(p))
    {
        PluginHealth::Incompatible
    } else if r.enabled {
        PluginHealth::Ready
    } else {
        PluginHealth::Disabled
    }
}
impl Journal {
    pub(super) fn references_path(&self, path: &Path) -> bool {
        self.previous
            .values()
            .chain(self.recovery.values().map(|j| &j.old))
            .any(|r| {
                r.installed_path
                    .as_deref()
                    .is_some_and(|p| Path::new(p) == path)
            })
    }
    pub fn recovering(&self, id: &str) -> bool {
        self.recovery.contains_key(id)
    }
    pub fn switching(&self, id: &str, hash: &str) -> bool {
        self.recovery
            .get(id)
            .is_some_and(|r| !r.disabled && r.target.sha256 == hash)
    }
}
pub(super) fn remove_inactive(path: &Path) -> Result<(), String> {
    safe(path)?;
    fs::remove_dir_all(path).map_err(io_error)
}

#[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
mod tests;
