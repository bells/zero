use super::{
    fetch_market_json, market_error, parse_market_index,
    selection::{select, Release, VersionSelection},
    validate_market_index, PluginMarketEntry, PluginMarketError, PluginMarketIndex,
    PluginMarketSnapshot, DEFAULT_PLUGIN_MARKET_URL,
};
use crate::plugins::{
    compatibility::current_platform,
    protocol::validate_web_manifest,
    providers::{plugin_host_capabilities, PluginHostCapabilities},
    publisher::{trusted_publishers, verify_official_package, TrustedPublisher},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, PluginMarketError>;
pub(super) type Installed = HashMap<String, String>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Index {
    schema_version: u16,
    shards: Vec<Reference>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reference {
    plugin_id: String,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Shard {
    schema_version: u16,
    plugin_id: String,
    releases: Vec<Release>,
}

fn decode<T: serde::de::DeserializeOwned>(bytes: &str, hash: &str) -> Result<T> {
    if format!("{:x}", Sha256::digest(bytes.as_bytes())) != hash {
        return Err(market_error("market history digest mismatch"));
    }
    serde_json::from_str(bytes).map_err(|e| market_error(format!("invalid market history: {e}")))
}

async fn fetch(hash: &str) -> Result<String> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(market_error("invalid market history digest"));
    }
    let base = DEFAULT_PLUGIN_MARKET_URL.trim_end_matches("market.json");
    fetch_market_json(&format!("{base}market-history/v1/{hash}.json")).await
}

fn validate_shard(shard: &Shard, id: &str, publishers: &[TrustedPublisher]) -> Result<()> {
    if shard.schema_version != 1 || shard.plugin_id != id || shard.releases.is_empty() {
        return Err(market_error("missing or mismatched history shard"));
    }
    let tool = match id {
        "zero.snap" | "zero.awake" | "zero.paper" | "zero.launch" | "zero.file" => &id[5..],
        _ => return Err(market_error("unexpected official plugin identity")),
    };
    let mut versions = HashSet::new();
    for r in &shard.releases {
        let m = &r.manifest;
        if m.id != id
            || !validate_web_manifest(m).is_empty()
            || !versions.insert(&m.version)
            || m.version.contains('+')
            || r.tag != format!("{tool}-v{}", m.version)
        {
            return Err(market_error("invalid or duplicate plugin release"));
        }
        verify_official_package(
            Some(&r.publisher_signature),
            id,
            &m.version,
            &r.sha256,
            publishers,
        )
        .map_err(|e| market_error(e.to_string()))?;
    }
    Ok(())
}

fn entry(r: &Release, installed: Option<&String>) -> Result<PluginMarketEntry> {
    let repository = crate::brand::GITHUB_URL;
    let m = &r.manifest;
    Ok(PluginMarketEntry {
        name: m.id.clone(),
        version: m.version.clone(),
        author: m.author.clone(),
        description: Some(m.description.clone()),
        repository: repository.into(),
        release_url: format!("{repository}/releases/tag/{}", r.tag),
        download_url: format!(
            "{repository}/releases/download/{}/{}-{}.zplugin",
            r.tag, m.id, m.version
        ),
        permissions: serde_json::from_value(serde_json::json!(m.permissions))
            .map_err(|_| market_error("unsupported market permission"))?,
        sha256: Some(r.sha256.clone()),
        publisher_signature: Some(r.publisher_signature.clone()),
        installed_version: installed.cloned(),
    })
}

fn project(
    market: &mut PluginMarketIndex,
    shard: Shard,
    installed: &Installed,
    build: &PluginHostCapabilities,
    platform: &str,
) -> Result<VersionSelection> {
    let id = &shard.plugin_id;
    let current = installed.get(id);
    let (selection, candidate) = select(
        id,
        current.map(String::as_str),
        &shard.releases,
        build,
        platform,
    )?;
    let tool = market
        .catalog
        .iter()
        .find(|t| t.name == *id)
        .ok_or_else(|| market_error("missing catalog identity"))?;
    let listed = market.plugins.iter().find(|p| p.name == *id);
    let latest = selection.latest.as_ref().and_then(|v| {
        shard
            .releases
            .iter()
            .find(|r| r.manifest.version == v.version)
    });
    if latest.is_some_and(|r| tool.version != r.manifest.version)
        || latest.map(|r| entry(r, None)).transpose()?.as_ref() != listed
    {
        return Err(market_error("directory and history differ"));
    }
    market.plugins.retain(|p| p.name != *id);
    if let Some(release) = candidate {
        market.plugins.push(entry(release, current)?);
    }
    Ok(selection)
}

pub(super) async fn load(
    source: String,
    installed: Installed,
    state: &super::PluginMarketState,
) -> Result<PluginMarketSnapshot> {
    let json = fetch_market_json(&source).await?;
    // Emergency authority is independent of catalog completeness and withdrawal flags.
    if source == DEFAULT_PLUGIN_MARKET_URL {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&json) {
            if let Some(list) = value["emergencyNotices"].as_array() {
                *state
                    .notices
                    .lock()
                    .map_err(|_| market_error("market.lock"))? = list
                    .iter()
                    .take(256)
                    .filter_map(|v| serde_json::from_value(v.clone()).ok())
                    .collect();
            }
        }
    }
    let mut market = parse_market_index(&json)?;
    validate_market_index(&market)?;
    if source == DEFAULT_PLUGIN_MARKET_URL
        && (market.plugins.iter().any(|p| {
            p.name.starts_with("example.")
                || p.download_url.contains("/plugin-preview-")
                || p.download_url.contains("/example.")
        }) || market
            .catalog
            .iter()
            .any(|p| p.name.starts_with("example.")))
    {
        return Err(market_error(
            "development previews are isolated from the public directory",
        ));
    }
    let mut selections = Vec::new();
    let mut releases = HashMap::new();
    if let Some(hash) = &market.history_sha256 {
        if source != DEFAULT_PLUGIN_MARKET_URL {
            return Err(market_error("preview cannot supply official history"));
        }
        let index: Index = decode(&fetch(hash).await?, hash)?;
        if index.schema_version != 1 || index.shards.is_empty() || index.shards.len() > 5 {
            return Err(market_error("invalid history index"));
        }
        if market.plugins.iter().any(|plugin| {
            !index
                .shards
                .iter()
                .any(|reference| reference.plugin_id == plugin.name)
        }) {
            return Err(market_error("directory entry missing history shard"));
        }
        let mut seen = HashSet::new();
        let build = plugin_host_capabilities();
        let publishers = trusted_publishers().map_err(|e| market_error(e.to_string()))?;
        for reference in index.shards {
            if !seen.insert(reference.plugin_id.clone()) {
                return Err(market_error("duplicate history shard"));
            }
            let bytes = fetch(&reference.sha256).await?;
            let keys = publishers.clone();
            let shard = tauri::async_runtime::spawn_blocking(move || {
                let shard: Shard = decode(&bytes, &reference.sha256)?;
                validate_shard(&shard, &reference.plugin_id, &keys)?;
                Ok::<_, PluginMarketError>(shard)
            })
            .await
            .map_err(|_| market_error("history verification worker failed"))??;
            releases.insert(shard.plugin_id.clone(), shard.releases.clone());
            selections.push(project(
                &mut market,
                shard,
                &installed,
                &build,
                current_platform(),
            )?);
        }
    }
    for plugin in &mut market.plugins {
        plugin.installed_version = installed.get(&plugin.name).cloned();
    }
    Ok(PluginMarketSnapshot {
        source_url: source,
        schema_version: market.schema_version,
        updated_at: market.updated_at,
        catalog: market.catalog,
        entries: market.plugins,
        selections,
        releases,
        stale: false,
    })
}

#[cfg(test)]
mod tests;
