//! Read-only pre-check of a host upgrade: which installed plugins keep working
//! on one target build. Nothing here downloads, installs or rewrites plugin
//! records. A target that cannot be verified is reported as unknown for every
//! plugin; the running host's capabilities never stand in for the target.
use std::sync::Mutex;

use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    capabilities::{compare_capabilities, HostCapability},
    compatibility::check_legacy,
    contracts::{PluginRecord, PluginSource},
    market::{selection, PluginMarketSnapshot},
    providers::PluginHostCapabilities,
    publisher::HostReleasePublisher,
    versions::is_protocol_version,
};

const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_NOTES_CHARS: usize = 8 * 1024;
const SIGNATURE_DOMAIN: &[u8] = b"zero.host-build-manifest\0";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Notes {
    pub zh: String,
    pub en: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostRuntime {
    pub public: bool,
    pub official: bool,
}

/// What one host build offers to plugins. `buildId` is the digest of the signed
/// payload, so two builds of the same version with different capabilities never
/// share an identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostBuildManifest {
    pub schema_version: u32,
    pub version: String,
    pub build_id: String,
    pub platform: String,
    pub arch: String,
    pub profile: String,
    pub api_version: String,
    pub runtime: HostRuntime,
    pub capabilities: Vec<HostCapability>,
    pub notes: Notes,
    /// Absent until the maintainer signs; an unsigned manifest verifies nothing.
    pub key_id: Option<String>,
    pub signature: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostBuildError {
    Oversized,
    Invalid,
    /// `buildId` is not the digest of the signed content.
    BuildMismatch,
    /// The signing key has no host-release authority.
    UnknownKey,
    Signature,
}

impl HostBuildError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Oversized | Self::Invalid => "target.manifest",
            Self::BuildMismatch => "target.build",
            Self::UnknownKey => "target.key",
            Self::Signature => "target.signature",
        }
    }
}

impl std::fmt::Display for HostBuildError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Oversized => "Host build manifest exceeds 64 KiB",
            Self::Invalid => "Host build manifest is malformed",
            Self::BuildMismatch => "Host build ID does not match its content",
            Self::UnknownKey => "Publisher key is not authorized for host builds",
            Self::Signature => "Host build manifest has no valid publisher signature",
        })
    }
}

fn shape_is_valid(m: &HostBuildManifest) -> bool {
    m.schema_version == 1
        && is_protocol_version(&m.version)
        && matches!(m.platform.as_str(), "macos" | "windows")
        && matches!(m.arch.as_str(), "aarch64" | "x86_64")
        && matches!(m.profile.as_str(), "core" | "standard" | "full")
        && is_protocol_version(&m.api_version)
        && m.notes.zh.chars().count() <= MAX_NOTES_CHARS
        && m.notes.en.chars().count() <= MAX_NOTES_CHARS
        && compare_capabilities(&[], &m.capabilities).compatible
}

fn push_text(payload: &mut Vec<u8>, value: &str) {
    payload.extend_from_slice(&(value.len() as u32).to_be_bytes());
    payload.extend_from_slice(value.as_bytes());
}

/// V1 wire payload: ASCII domain including NUL, u32-BE schema version, the
/// fixed fields in order as u32-BE byte length + exact UTF-8 bytes, one runtime
/// byte (bit 0 public, bit 1 official), a u32-BE capability count and each
/// capability id and version in list order. No JSON serialization is signed.
pub fn host_build_signature_payload(m: &HostBuildManifest) -> Result<Vec<u8>, HostBuildError> {
    if !shape_is_valid(m) {
        return Err(HostBuildError::Invalid);
    }
    let mut payload = SIGNATURE_DOMAIN.to_vec();
    payload.extend_from_slice(&m.schema_version.to_be_bytes());
    for value in [
        &m.version,
        &m.platform,
        &m.arch,
        &m.profile,
        &m.api_version,
        &m.notes.zh,
        &m.notes.en,
    ] {
        push_text(&mut payload, value);
    }
    payload.push(u8::from(m.runtime.public) | (u8::from(m.runtime.official) << 1));
    payload.extend_from_slice(&(m.capabilities.len() as u32).to_be_bytes());
    for capability in &m.capabilities {
        push_text(&mut payload, &capability.id);
        push_text(&mut payload, &capability.version);
    }
    Ok(payload)
}

pub fn host_build_id(payload: &[u8]) -> String {
    format!("{:x}", Sha256::digest(payload))
}

/// Checks the manifest on its own: shape, content digest and a signature from a
/// key the host explicitly allows for host builds. Whether it fits this machine
/// is `bind`.
pub fn verify_host_build(
    json: &str,
    keys: &[HostReleasePublisher],
) -> Result<HostBuildManifest, HostBuildError> {
    if json.len() > MAX_MANIFEST_BYTES {
        return Err(HostBuildError::Oversized);
    }
    let manifest: HostBuildManifest =
        serde_json::from_str(json).map_err(|_| HostBuildError::Invalid)?;
    let payload = host_build_signature_payload(&manifest)?;
    // Presence and authority first, so an unsigned or foreign manifest is named
    // for what it is rather than for a digest that was never computed.
    let (Some(key_id), Some(encoded)) = (manifest.key_id.as_deref(), manifest.signature.as_deref())
    else {
        return Err(HostBuildError::Signature);
    };
    let key = keys
        .iter()
        .find(|key| key.key_id == key_id)
        .ok_or(HostBuildError::UnknownKey)?;
    if host_build_id(&payload) != manifest.build_id {
        return Err(HostBuildError::BuildMismatch);
    }
    let bytes = STANDARD
        .decode(encoded)
        .ok()
        .filter(|bytes| bytes.len() == 64)
        .ok_or(HostBuildError::Signature)?;
    if STANDARD.encode(&bytes) != encoded {
        return Err(HostBuildError::Signature);
    }
    let signature = Signature::from_slice(&bytes).map_err(|_| HostBuildError::Signature)?;
    let public =
        VerifyingKey::from_bytes(&key.public_key).map_err(|_| HostBuildError::Signature)?;
    public
        .verify_strict(&payload, &signature)
        .map_err(|_| HostBuildError::Signature)?;
    Ok(manifest)
}

/// The running build a target has to match before its capabilities describe
/// what would happen on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostExpectations {
    pub platform: String,
    pub arch: String,
    /// `None` for a feature combination no packaging profile owns.
    pub profile: Option<String>,
    pub version: String,
}

impl HostExpectations {
    pub fn current() -> Self {
        Self {
            platform: super::compatibility::current_platform().into(),
            arch: std::env::consts::ARCH.into(),
            profile: super::providers::build_profile().map(str::to_owned),
            version: env!("CARGO_PKG_VERSION").into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostTargetIssue {
    pub code: String,
    pub required: String,
    pub actual: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VerifiedHostBuild {
    pub manifest: HostBuildManifest,
    pub build: PluginHostCapabilities,
    pub platform: String,
}

fn mismatch(code: &str, required: &str, actual: Option<&str>) -> HostTargetIssue {
    HostTargetIssue {
        code: code.into(),
        required: required.into(),
        actual: actual.map(str::to_owned),
    }
}

/// A verified manifest still says nothing about this machine when it describes
/// another platform, architecture or profile, or is not newer than the running
/// version. Each is a refusal, never a fallback to the running capabilities.
pub fn bind(
    manifest: HostBuildManifest,
    host: &HostExpectations,
) -> Result<VerifiedHostBuild, HostTargetIssue> {
    if manifest.platform != host.platform {
        return Err(mismatch(
            "target.platform",
            &manifest.platform,
            Some(&host.platform),
        ));
    }
    if manifest.arch != host.arch {
        return Err(mismatch("target.arch", &manifest.arch, Some(&host.arch)));
    }
    if host.profile.as_deref() != Some(manifest.profile.as_str()) {
        return Err(mismatch(
            "target.profile",
            &manifest.profile,
            host.profile.as_deref(),
        ));
    }
    let newer = matches!(
        (Version::parse(&manifest.version), Version::parse(&host.version)),
        (Ok(target), Ok(current)) if target > current
    );
    if !newer {
        return Err(mismatch(
            "target.notNewer",
            &manifest.version,
            Some(&host.version),
        ));
    }
    Ok(VerifiedHostBuild {
        build: PluginHostCapabilities {
            host_version: manifest.version.clone(),
            api_version: manifest.api_version.clone(),
            runtime_enabled: manifest.runtime.public,
            official_runtime_enabled: manifest.runtime.official,
            capabilities: manifest.capabilities.clone(),
        },
        platform: manifest.platform.clone(),
        manifest,
    })
}

/// The target as the report sees it: verified and bound (`build`), or refused
/// with the reason. The claimed identity is kept either way so the interface can
/// say which build could not be verified; unverified notes are dropped.
#[derive(Debug, Clone, PartialEq)]
pub struct HostTarget {
    pub version: Option<String>,
    pub build_id: Option<String>,
    pub notes: Notes,
    pub build: Option<VerifiedHostBuild>,
    pub issues: Vec<HostTargetIssue>,
}

impl HostTarget {
    pub fn read(json: &str, host: &HostExpectations, keys: &[HostReleasePublisher]) -> Self {
        let claimed: Option<HostBuildManifest> = serde_json::from_str(json).ok();
        let mut target = Self {
            version: claimed.as_ref().map(|m| m.version.clone()),
            build_id: claimed.as_ref().map(|m| m.build_id.clone()),
            notes: Notes::default(),
            build: None,
            issues: Vec::new(),
        };
        match verify_host_build(json, keys) {
            Ok(manifest) => match bind(manifest, host) {
                Ok(build) => {
                    target.notes = build.manifest.notes.clone();
                    target.build = Some(build);
                }
                Err(issue) => target.issues = vec![issue],
            },
            // The claimed identity stays only when the body at least parsed.
            Err(error) => {
                target.issues = vec![HostTargetIssue {
                    code: error.code().into(),
                    required: String::new(),
                    actual: None,
                }]
            }
        }
        target
    }

    pub fn verified(&self) -> bool {
        self.build.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Impact {
    Compatible,
    NeedsUpdate,
    NoCompatible,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MarketData {
    Fresh,
    Stale,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginImpact {
    pub plugin_id: String,
    pub installed_version: String,
    pub status: Impact,
    pub candidate_version: Option<String>,
    pub issues: Vec<selection::VersionIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostUpgradeConfirmation {
    pub target_version: String,
    pub build_id: String,
    pub registry_revision: u64,
}

/// Recomputed on every read. It is only as current as its `registryRevision`
/// and market data; the installer has to check both again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostUpgradeReport {
    pub current_version: String,
    pub target_version: Option<String>,
    pub build_id: Option<String>,
    pub verified: bool,
    pub target_issues: Vec<HostTargetIssue>,
    pub notes: Notes,
    pub registry_revision: u64,
    pub market: MarketData,
    pub plugins: Vec<PluginImpact>,
    pub confirmed: Option<HostUpgradeConfirmation>,
}

fn unknown(code: &str) -> selection::VersionIssue {
    selection::VersionIssue {
        code: code.into(),
        condition: "hostUpgrade".into(),
        required: String::new(),
        actual: None,
    }
}

/// Static tools are compiled into the host and replaced with it; every other
/// record is judged against the target build alone.
fn impact(
    record: &PluginRecord,
    target: &HostTarget,
    history: Option<&Vec<selection::Release>>,
) -> Option<PluginImpact> {
    let mut result = PluginImpact {
        plugin_id: record.name.clone(),
        installed_version: record.version.clone(),
        status: Impact::Unknown,
        candidate_version: None,
        issues: Vec::new(),
    };
    // Static tools are compiled into the host and replaced with it.
    if record.protocol_manifest.is_none() && record.source == PluginSource::Bundled {
        return None;
    }
    let Some(build) = &target.build else {
        result.issues.push(unknown("target.unverified"));
        return Some(result);
    };
    if let Some(manifest) = &record.protocol_manifest {
        result.issues = selection::issues(manifest, &build.build, &build.platform);
        if result.issues.is_empty() {
            result.status = Impact::Compatible;
            return Some(result);
        }
        // The installed version will not run; whether a fix exists is a market question.
        let Some(releases) = history else {
            result.issues.push(unknown("market.unavailable"));
            return Some(result);
        };
        result.status = match selection::select(
            &record.name,
            Some(&record.version),
            releases,
            &build.build,
            &build.platform,
        ) {
            Ok((_, Some(candidate))) => {
                result.candidate_version = Some(candidate.manifest.version.clone());
                Impact::NeedsUpdate
            }
            Ok((_, None)) => Impact::NoCompatible,
            Err(_) => {
                result.issues.push(unknown("version.invalid"));
                Impact::Unknown
            }
        };
        return Some(result);
    }
    let report = check_legacy(
        &record.manifest,
        &build.build.host_version,
        &build.platform,
        false,
    );
    result.issues = report
        .issues
        .into_iter()
        .map(|issue| selection::VersionIssue {
            code: issue.code,
            condition: issue.path,
            required: issue.required.unwrap_or_default(),
            actual: issue.actual,
        })
        .collect();
    result.status = if report.compatible {
        Impact::Compatible
    } else {
        // Legacy records have no release history to pick a fix from.
        Impact::NoCompatible
    };
    Some(result)
}

/// Read-only simulation of every installed package on the target build, using
/// the same selection the market uses for the running host.
pub fn upgrade_report(
    target: &HostTarget,
    records: &[PluginRecord],
    snapshot: Option<&PluginMarketSnapshot>,
    registry_revision: u64,
    confirmed: Option<HostUpgradeConfirmation>,
) -> HostUpgradeReport {
    // A snapshot without history was restored from cache or came from a legacy
    // index; neither can answer whether a compatible release exists.
    let market = match snapshot {
        Some(snapshot) if !snapshot.releases.is_empty() => {
            if snapshot.stale {
                MarketData::Stale
            } else {
                MarketData::Fresh
            }
        }
        _ => MarketData::Unavailable,
    };
    let history = snapshot.filter(|_| market != MarketData::Unavailable);
    HostUpgradeReport {
        current_version: env!("CARGO_PKG_VERSION").into(),
        target_version: target.version.clone(),
        build_id: target.build_id.clone(),
        verified: target.verified(),
        target_issues: target.issues.clone(),
        notes: target.notes.clone(),
        registry_revision,
        market,
        plugins: records
            .iter()
            .filter_map(|record| {
                impact(
                    record,
                    target,
                    history.and_then(|s| s.releases.get(&record.name)),
                )
            })
            .collect(),
        confirmed,
    }
}

/// Agreement between what the user saw and what is current. An unverified
/// target never authorizes anything; a changed registry makes the report stale.
pub fn confirm(
    target: &HostTarget,
    report: &HostUpgradeReport,
    input: &HostUpgradeConfirmation,
) -> Result<HostUpgradeConfirmation, String> {
    if !target.verified() {
        return Err("hostUpgrade.unverified".into());
    }
    if input.target_version != target.version.as_deref().unwrap_or("")
        || input.build_id != target.build_id.as_deref().unwrap_or("")
        || input.registry_revision != report.registry_revision
    {
        return Err("hostUpgrade.stale".into());
    }
    Ok(input.clone())
}

/// The only state this phase writes: in memory, never persisted. It records
/// that the user saw one report and chose to continue; installing is a later,
/// separate step that has to re-check the target and the registry.
#[derive(Default)]
pub struct HostUpgradeState {
    confirmed: Mutex<Option<HostUpgradeConfirmation>>,
}

impl HostUpgradeState {
    pub fn confirmed(&self) -> Result<Option<HostUpgradeConfirmation>, String> {
        self.confirmed
            .lock()
            .map(|confirmed| confirmed.clone())
            .map_err(|_| "hostUpgrade.lock".into())
    }

    pub fn set(&self, value: Option<HostUpgradeConfirmation>) -> Result<(), String> {
        let mut confirmed = self
            .confirmed
            .lock()
            .map_err(|_| "hostUpgrade.lock".to_string())?;
        *confirmed = value;
        Ok(())
    }
}

pub fn notify(app: &tauri::AppHandle) {
    use tauri::Emitter;
    let _ = app.emit_to("main", "host-upgrade-changed", ());
}

/// The target to preview. A release build has no source for host builds until
/// the updater feed exists; a debug build may point at a signed manifest.
#[cfg(debug_assertions)]
fn development_manifest() -> Result<Option<String>, String> {
    let Some(path) = std::env::var_os("ZERO_DEV_HOST_BUILD") else {
        return Ok(None);
    };
    // Resolves every symlink once (macOS keeps its temporary directories behind
    // one) so the bounded reader only has to refuse new ones.
    let path = std::fs::canonicalize(&path).map_err(|_| "hostUpgrade.path".to_string())?;
    read_manifest(&path).map(Some)
}

#[cfg(not(debug_assertions))]
fn development_manifest() -> Result<Option<String>, String> {
    Ok(None)
}

/// Bounded read of one manifest from an absolute, symlink-free path.
#[cfg(debug_assertions)]
fn read_manifest(path: &std::path::Path) -> Result<String, String> {
    use std::io::Read;

    crate::path_safety::validate_absolute_no_symlinks(path)
        .map_err(|_| "hostUpgrade.path".to_string())?;
    if !path.is_file() {
        return Err("hostUpgrade.path".into());
    }
    let file = std::fs::File::open(path).map_err(|_| "hostUpgrade.read".to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_MANIFEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "hostUpgrade.read".to_string())?;
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err("hostUpgrade.size".into());
    }
    String::from_utf8(bytes).map_err(|_| "hostUpgrade.manifest".into())
}

/// The report for one target on this host, from the state the caller supplies.
/// Kept apart from Tauri state so the whole decision is testable in process.
pub fn preview(
    json: &str,
    host: &HostExpectations,
    keys: &[HostReleasePublisher],
    records: &[PluginRecord],
    snapshot: Option<&PluginMarketSnapshot>,
    registry_revision: u64,
    confirmed: Option<HostUpgradeConfirmation>,
) -> (HostTarget, HostUpgradeReport) {
    let target = HostTarget::read(json, host, keys);
    let report = upgrade_report(&target, records, snapshot, registry_revision, confirmed);
    (target, report)
}

/// Target, report and current state for the management window. Reads only.
pub fn current(app: &tauri::AppHandle) -> Result<Option<(HostTarget, HostUpgradeReport)>, String> {
    use tauri::Manager;

    let Some(json) = development_manifest()? else {
        return Ok(None);
    };
    let keys =
        super::publisher::trusted_host_release_publishers().map_err(|error| error.to_string())?;
    // Same lock order as the plugin update status: checks first, registry last.
    let market = app
        .state::<super::updates::checks::UpdateChecks>()
        .snapshot()?
        .market;
    let confirmed = app.state::<HostUpgradeState>().confirmed()?;
    let (revision, records) = app
        .state::<super::registry::PluginRegistryState>()
        .read_registry(|registry| (registry.revision(), registry.records().to_vec()))?;
    Ok(Some(preview(
        &json,
        &HostExpectations::current(),
        &keys,
        &records,
        market.as_ref(),
        revision,
        confirmed,
    )))
}

#[cfg(test)]
mod tests;
