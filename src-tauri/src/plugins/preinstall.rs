//! Standard ships the same signed packages as the market. They pass the same
//! verification and install transaction as a market or local package.
//! `preinstalled` only records where bytes came from and grants nothing.
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::{
    contracts::{InstallPluginPackageInput, PluginRecord, PluginSource},
    package::{prepare_plugin_package_with_authority, sha256_hex, PreparedPluginPackage},
    publisher::{self, OfficialPackageSignature},
    registry::{PluginRegistry, PluginRegistryState},
    versions::is_protocol_version,
};

pub const INDEX_FILE: &str = "preinstall.json";
const BACKUP_FILE: &str = "registry.backup.json";
const MAX_INDEX_BYTES: u64 = 64 * 1024;
const MAX_PACKAGES: usize = 16;
const MAX_REGISTRY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_REASON_CHARS: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreinstallPackage {
    pub plugin_id: String,
    pub version: String,
    pub archive: String,
    pub sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreinstallIndex {
    schema_version: u16,
    packages: Vec<PreinstallPackage>,
}

/// A verified directory layout only. Bytes, signatures and compatibility are
/// checked again for every install; an opened bundle is not an approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreinstallBundle {
    root: PathBuf,
    pub packages: Vec<PreinstallPackage>,
    fingerprint: String,
}

impl PreinstallBundle {
    pub fn open(root: &Path) -> Result<Self, String> {
        let index_path = root.join(INDEX_FILE);
        regular_file(&index_path, MAX_INDEX_BYTES)?;
        let mut bytes = Vec::new();
        fs::File::open(&index_path)
            .map_err(io_error)?
            .take(MAX_INDEX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        let index: PreinstallIndex =
            serde_json::from_slice(&bytes).map_err(|_| "preinstall.index".to_string())?;
        if index.schema_version != 1
            || index.packages.is_empty()
            || index.packages.len() > MAX_PACKAGES
        {
            return Err("preinstall.index".into());
        }
        let mut ids = HashSet::new();
        for package in &index.packages {
            // Identity alone grants nothing: an official ID still needs its
            // publisher signature when the package is prepared for install.
            if !super::capabilities::valid_capability_id(&package.plugin_id)
                || !is_protocol_version(&package.version)
                || !is_digest(&package.sha256)
                || package.archive != format!("{}-{}.zplugin", package.plugin_id, package.version)
                || !ids.insert(package.plugin_id.as_str())
            {
                return Err("preinstall.index".into());
            }
            regular_file(
                &root.join(&package.archive),
                super::package::MAX_PLUGIN_PACKAGE_BYTES,
            )?;
        }
        let fingerprint = sha256_hex(
            index
                .packages
                .iter()
                .map(|p| format!("{}@{}@{}\n", p.plugin_id, p.version, p.sha256))
                .collect::<String>()
                .as_bytes(),
        );
        Ok(Self {
            root: root.to_path_buf(),
            packages: index.packages,
            fingerprint,
        })
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn archive_path(&self, package: &PreinstallPackage) -> PathBuf {
        self.root.join(&package.archive)
    }

    fn prepare(
        &self,
        package: &PreinstallPackage,
        intake: &Path,
    ) -> Result<(PreparedPluginPackage, Option<OfficialPackageSignature>), String> {
        let archive = self.archive_path(package);
        regular_file(&archive, super::package::MAX_PLUGIN_PACKAGE_BYTES)?;
        // Only a reserved official identity needs publisher authority; the
        // package checker enforces that and passes any other identity as an
        // ordinary import would.
        let signature = if package.plugin_id.starts_with("zero.") {
            let sidecar = PathBuf::from(format!("{}.signature.json", archive.display()));
            regular_file(&sidecar, 16 * 1024)?;
            Some(publisher::read_signature_sidecar(&sidecar)?)
        } else {
            None
        };
        let prepared = prepare_plugin_package_with_authority(&archive, intake, signature.as_ref())
            .map_err(|e| e.message)?;
        let manifest = prepared
            .report
            .protocol_manifest
            .as_ref()
            .ok_or("preinstall.package")?;
        if !prepared.report.valid
            || prepared.report.sha256 != package.sha256
            || manifest.id != package.plugin_id
            || manifest.version != package.version
        {
            return Err("preinstall.mismatch".into());
        }
        Ok((prepared, signature))
    }

    /// Records are authoritative; journal notes only explain an absent tool.
    pub fn status(&self, registry: &PluginRegistry, error: Option<String>) -> PreinstallStatus {
        PreinstallStatus {
            error,
            tools: self
                .packages
                .iter()
                .map(|package| {
                    let installed = registry
                        .find_record_any(&package.plugin_id)
                        .is_some_and(|r| r.protocol_manifest.is_some());
                    let note = registry.updates.preinstall.tools.get(&package.plugin_id);
                    PreinstallToolStatus {
                        plugin_id: package.plugin_id.clone(),
                        version: package.version.clone(),
                        state: if installed {
                            PreinstallToolState::Installed
                        } else {
                            note.map_or(PreinstallToolState::Offered, |t| t.state)
                        },
                        reason: (!installed)
                            .then(|| note.and_then(|t| t.reason.clone()))
                            .flatten(),
                        restorable: !installed,
                    }
                })
                .collect(),
        }
    }
}

fn io_error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn regular_file(path: &Path, limit: u64) -> Result<(), String> {
    crate::path_safety::validate_absolute_no_symlinks(path)
        .map_err(|_| "preinstall.path".to_string())?;
    let metadata = fs::symlink_metadata(path).map_err(|_| "preinstall.file".to_string())?;
    if !metadata.file_type().is_file() || metadata.len() > limit {
        return Err("preinstall.file".into());
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PreinstallToolState {
    Installed,
    /// Removed by the user. Restarting must not bring the tool back.
    Uninstalled,
    /// A previous registry existed without this tool, so its absence may be a
    /// choice. Only an explicit action installs it.
    Offered,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreinstallTool {
    pub state: PreinstallToolState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct PreinstallJournal {
    /// Fingerprint of the bundle these notes were computed for. The same
    /// bundle costs no startup work; a different one is evaluated once.
    bundle: Option<String>,
    /// An evaluation began on a data directory that had no registry, so an
    /// absent tool is new rather than removed. Kept until that evaluation
    /// ends, which lets an interrupted first launch resume.
    fresh: bool,
    tools: BTreeMap<String, PreinstallTool>,
}

impl PreinstallJournal {
    /// Only tools this host has decided about get a note. An install clears a
    /// removal; a removal is what keeps the next launch from reseeding.
    pub(super) fn note_installed(&mut self, id: &str) {
        if self.tools.contains_key(id) {
            self.note(id, PreinstallToolState::Installed, None);
        }
    }
    pub(super) fn note_uninstalled(&mut self, id: &str) {
        if self.tools.contains_key(id) {
            self.note(id, PreinstallToolState::Uninstalled, None);
        }
    }
    fn note(&mut self, id: &str, state: PreinstallToolState, reason: Option<String>) {
        self.tools.insert(
            id.to_owned(),
            PreinstallTool {
                state,
                reason: reason.map(|r| r.chars().take(MAX_REASON_CHARS).collect()),
            },
        );
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreinstallToolStatus {
    pub plugin_id: String,
    pub version: String,
    pub state: PreinstallToolState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub restorable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreinstallStatus {
    pub tools: Vec<PreinstallToolStatus>,
    /// A seeding failure the user needs to see; it does not hide the tools.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct RestoreReport {
    pub installed: Vec<PluginRecord>,
    pub failed: Vec<(String, String)>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum SeedDecision {
    /// A verified package is installed already. Never replace it.
    Keep,
    SkipUninstalled,
    Offer,
    /// `None` enables a new tool; `Some` carries a static record's intent.
    Install(Option<bool>),
}

/// The bundle resolved once per launch, shared with management commands.
#[derive(Default)]
pub struct PreinstallBundleState {
    pub bundle: Option<PreinstallBundle>,
    pub error: Option<String>,
}

/// Development override. Only a debug build may replace the installer bundle,
/// and the directory still has to pass the same verification.
fn development_dir() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("ZERO_PREINSTALL_DIR") {
        return fs::canonicalize(&dir).ok();
    }
    None
}

pub fn resolve(resource_dir: Option<&Path>) -> Result<Option<PreinstallBundle>, String> {
    let root = match development_dir().or_else(|| resource_dir.map(|d| d.join("preinstall"))) {
        Some(root) => root,
        None => return Ok(None),
    };
    if !root.is_dir() {
        return Ok(None);
    }
    PreinstallBundle::open(&root).map(Some)
}

/// Seeds before any window reads the registry. A broken bundle or an
/// unwritable data directory must not stop the host or other tools starting.
#[cfg(not(feature = "bundled-tools"))]
pub fn initialize(registry: &PluginRegistryState) -> PreinstallBundleState {
    use tauri::utils::{Env, PackageInfo};

    let mut state = PreinstallBundleState::default();
    let resource_dir = tauri::utils::platform::resource_dir(
        &PackageInfo {
            name: env!("CARGO_PKG_NAME").into(),
            version: env!("CARGO_PKG_VERSION").parse().expect("host SemVer"),
            authors: env!("CARGO_PKG_AUTHORS"),
            description: env!("CARGO_PKG_DESCRIPTION"),
            crate_name: "zero_lib",
        },
        &Env::default(),
    );
    let bundle = match resolve(resource_dir.ok().as_deref()) {
        Ok(Some(bundle)) => bundle,
        Ok(None) => return state,
        Err(error) => {
            state.error = Some(error);
            return state;
        }
    };
    let seeded = registry.with_registry(|registry| {
        if registry.updates.preinstall.bundle.as_deref() == Some(bundle.fingerprint()) {
            return Ok(0);
        }
        let fresh = registry.created();
        registry.seed_preinstalled(&bundle, fresh)
    });
    if let Err(error) = seeded {
        state.error = Some(error);
    }
    state.bundle = Some(bundle);
    state
}

/// A build with static tools must never show a package for the same identity.
#[cfg(feature = "bundled-tools")]
pub fn initialize(_registry: &PluginRegistryState) -> PreinstallBundleState {
    PreinstallBundleState::default()
}

impl PluginRegistry {
    pub(super) fn seed_decision(&self, package: &PreinstallPackage, fresh: bool) -> SeedDecision {
        if let Some(record) = self.find_record_any(&package.plugin_id) {
            return if record.protocol_manifest.is_some() {
                SeedDecision::Keep
            } else if record.source == PluginSource::Bundled {
                SeedDecision::Install(Some(record.enabled))
            } else {
                SeedDecision::Keep
            };
        }
        match self
            .updates
            .preinstall
            .tools
            .get(&package.plugin_id)
            .map(|tool| tool.state)
        {
            Some(PreinstallToolState::Uninstalled) => SeedDecision::SkipUninstalled,
            _ if fresh => SeedDecision::Install(None),
            _ => SeedDecision::Offer,
        }
    }

    /// Commits a journal-only change or leaves both disk and memory untouched.
    fn commit_preinstall(
        &mut self,
        change: impl FnOnce(&mut PreinstallJournal),
    ) -> Result<(), String> {
        let before = self.updates.preinstall.clone();
        change(&mut self.updates.preinstall);
        if let Err(error) = self.save() {
            self.updates.preinstall = before;
            return Err(error);
        }
        Ok(())
    }

    /// Brings one package in line with the shipped bundle. Returns whether it
    /// was installed or migrated. Each step commits on its own, so an
    /// interrupted run resumes from a consistent state.
    pub(super) fn seed_one(
        &mut self,
        bundle: &PreinstallBundle,
        package: &PreinstallPackage,
        fresh: bool,
    ) -> Result<bool, String> {
        let id = package.plugin_id.clone();
        let enabled = match self.seed_decision(package, fresh) {
            SeedDecision::Keep => {
                self.commit_preinstall(|journal| {
                    journal.fresh |= fresh;
                    journal.note(&id, PreinstallToolState::Installed, None)
                })?;
                return Ok(false);
            }
            SeedDecision::SkipUninstalled => return Ok(false),
            SeedDecision::Offer => {
                self.commit_preinstall(|journal| {
                    journal.fresh |= fresh;
                    journal.note(&id, PreinstallToolState::Offered, None)
                })?;
                return Ok(false);
            }
            SeedDecision::Install(enabled) => enabled,
        };
        // `install_prepared` saves the record and these notes together.
        let before = self.updates.preinstall.clone();
        self.updates.preinstall.fresh |= fresh;
        self.updates
            .preinstall
            .note(&id, PreinstallToolState::Installed, None);
        match self.install_from_bundle(bundle, package, enabled) {
            Ok(_) => Ok(true),
            Err(reason) => {
                self.updates.preinstall = before;
                self.commit_preinstall(|journal| {
                    journal.fresh |= fresh;
                    journal.note(&id, PreinstallToolState::Failed, Some(reason))
                })?;
                Ok(false)
            }
        }
    }

    /// Returns the number of packages installed or migrated by this call.
    pub fn seed_preinstalled(
        &mut self,
        bundle: &PreinstallBundle,
        fresh: bool,
    ) -> Result<usize, String> {
        let fingerprint = bundle.fingerprint();
        if self.updates.preinstall.bundle.as_deref() == Some(fingerprint) {
            return Ok(0);
        }
        self.ensure_preinstall_backup()?;
        let fresh = fresh || self.updates.preinstall.fresh;
        let mut installed = 0;
        for package in &bundle.packages {
            installed += usize::from(self.seed_one(bundle, package, fresh)?);
        }
        self.commit_preinstall(|journal| {
            journal.bundle = Some(fingerprint.to_owned());
            journal.fresh = false;
        })?;
        Ok(installed)
    }

    fn install_from_bundle(
        &mut self,
        bundle: &PreinstallBundle,
        package: &PreinstallPackage,
        enabled: Option<bool>,
    ) -> Result<PluginRecord, String> {
        let (prepared, signature) = bundle.prepare(package, &self.intake_root())?;
        let permissions = prepared
            .report
            .manifest
            .as_ref()
            .map(|manifest| manifest.permissions.clone())
            .ok_or("preinstall.package")?;
        let final_root = self.root.join(&package.plugin_id).join(&package.version);
        // A crash between extraction and the registry write leaves a directory
        // no record refers to. It is removed only while nothing references it.
        if fs::symlink_metadata(&final_root).is_ok() {
            if !self.version_root_unreferenced(&package.plugin_id, &final_root) {
                return Err("preinstall.extracted".into());
            }
            super::updates::remove_inactive(&final_root)?;
        }
        self.install_prepared(
            InstallPluginPackageInput {
                publisher_signature: signature,
                expected_sha256: Some(package.sha256.clone()),
                package_path: bundle.archive_path(package).to_string_lossy().into_owned(),
                approved_permissions: permissions,
                enabled,
            },
            PluginSource::Preinstalled,
            None,
            prepared,
        )
    }

    /// Explicit user action. Missing tools are installed from the verified
    /// bundle; an installed tool is never replaced, enabled or downgraded.
    pub fn restore_preinstalled(
        &mut self,
        bundle: &PreinstallBundle,
    ) -> Result<RestoreReport, String> {
        self.ensure_preinstall_backup()?;
        let mut report = RestoreReport::default();
        for package in &bundle.packages {
            let existing = self.find_record_any(&package.plugin_id);
            if existing.is_some_and(|record| record.protocol_manifest.is_some()) {
                continue;
            }
            // A legacy static record keeps its enabled intent; no record at all
            // means the user asked for a usable tool.
            let enabled = existing.map(|record| record.enabled);
            match self.install_from_bundle(bundle, package, enabled) {
                Ok(record) => report.installed.push(record),
                Err(reason) => report.failed.push((package.plugin_id.clone(), reason)),
            }
        }
        Ok(report)
    }

    /// The first change that can write a `preinstalled` record keeps the bytes
    /// an older host can still read. Later launches never replace that copy.
    fn ensure_preinstall_backup(&self) -> Result<(), String> {
        // A registry created by this launch has no earlier state to keep.
        if self.created() {
            return Ok(());
        }
        let target = self.root.join(BACKUP_FILE);
        match fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_file() => return Ok(()),
            Ok(_) => return Err("preinstall.backup".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
        let mut bytes = Vec::new();
        fs::File::open(super::registry::registry_path(&self.root))
            .map_err(io_error)?
            .take(MAX_REGISTRY_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        if bytes.len() as u64 > MAX_REGISTRY_BYTES {
            return Err("preinstall.backup".into());
        }
        super::updates::write_atomic(&target, &bytes)
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
mod tests;
