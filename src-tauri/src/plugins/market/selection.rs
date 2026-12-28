use super::{market_error, PluginMarketError};
use crate::plugins::{
    compatibility::check_manifest_for_build, protocol::PluginManifestV2,
    providers::PluginHostCapabilities, publisher::OfficialPackageSignature,
};
use semver::Version;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::plugins) struct Release {
    pub manifest: PluginManifestV2,
    pub tag: String,
    pub sha256: String,
    pub publisher_signature: OfficialPackageSignature,
    pub channel: Channel,
    pub withdrawn: bool,
    pub emergency_disabled: bool,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(in crate::plugins) enum Channel {
    Stable,
    Beta,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionRef {
    pub version: String,
    pub sha256: String,
}

impl From<&Release> for VersionRef {
    fn from(r: &Release) -> Self {
        Self {
            version: r.manifest.version.clone(),
            sha256: r.sha256.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionIssue {
    pub code: String,
    pub condition: String,
    pub required: String,
    pub actual: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionSelection {
    pub plugin_id: String,
    pub installed_version: Option<String>,
    pub candidate: Option<VersionRef>,
    pub latest: Option<VersionRef>,
    pub issues: Vec<VersionIssue>,
}

pub(in crate::plugins) fn issues(
    m: &PluginManifestV2,
    build: &PluginHostCapabilities,
    platform: &str,
) -> Vec<VersionIssue> {
    let report = check_manifest_for_build(
        &serde_json::to_value(m).expect("manifest serialization"),
        &build.host_version,
        &build.api_version,
        platform,
        build.permits(&m.id),
        &build.capabilities,
    );
    let mut result = Vec::new();
    for issue in report.issues {
        let mut condition = issue.path;
        let mut required = issue.required.unwrap_or_default();
        let mut actual = issue.actual;
        if let Some(index) = condition
            .strip_prefix("requiredCapabilities.")
            .and_then(|s| s.parse::<usize>().ok())
        {
            if let Some(cap) = m
                .required_capabilities
                .as_ref()
                .and_then(|caps| caps.get(index))
            {
                condition = cap.id.clone();
            }
        }
        match condition.as_str() {
            "background" => condition = "background.events".into(),
            "platforms" => {
                required = m.platforms.join(", ");
                actual = Some(platform.into());
            }
            "runtime" => required = m.runtime.clone(),
            _ => {}
        }
        let detail = VersionIssue {
            code: issue.code,
            condition,
            required,
            actual,
        };
        if !result.contains(&detail) {
            result.push(detail);
        }
    }
    result
}

// Explain the highest listed stable version, even when an older fix is compatible.
pub(in crate::plugins) fn select<'a>(
    id: &str,
    installed: Option<&str>,
    releases: &'a [Release],
    build: &PluginHostCapabilities,
    platform: &str,
) -> Result<(VersionSelection, Option<&'a Release>), PluginMarketError> {
    let parse = |s: &str| Version::parse(s).map_err(|_| market_error("invalid plugin version"));
    let current = installed.map(parse).transpose()?;
    let mut stable = Vec::new();
    for r in releases {
        let version = parse(&r.manifest.version)?;
        if r.channel == Channel::Stable
            && version.pre.is_empty()
            && !r.withdrawn
            && !r.emergency_disabled
        {
            stable.push((version, r));
        }
    }
    stable.sort_by(|(a, _), (b, _)| b.cmp_precedence(a));
    let mut selection = VersionSelection {
        plugin_id: id.into(),
        installed_version: installed.map(str::to_owned),
        latest: stable.first().map(|(_, r)| VersionRef::from(*r)),
        candidate: None,
        issues: Vec::new(),
    };
    for (index, (version, r)) in stable.into_iter().enumerate() {
        if current
            .as_ref()
            .is_some_and(|v| !version.cmp_precedence(v).is_gt())
        {
            break;
        }
        let errors = issues(&r.manifest, build, platform);
        if errors.is_empty() {
            selection.candidate = Some(r.into());
            return Ok((selection, Some(r)));
        }
        if index == 0 {
            selection.issues = errors;
        }
    }
    Ok((selection, None))
}
