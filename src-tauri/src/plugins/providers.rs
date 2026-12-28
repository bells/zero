use serde::{Deserialize, Serialize};

use super::capabilities::HostCapability;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginHostCapabilities {
    pub host_version: String,
    pub api_version: String,
    pub runtime_enabled: bool,
    pub official_runtime_enabled: bool,
    pub capabilities: Vec<HostCapability>,
}

impl PluginHostCapabilities {
    /// The runtime gate that applies to one package identity.
    pub fn permits(&self, plugin_id: &str) -> bool {
        self.runtime_enabled
            || (self.official_runtime_enabled && super::publisher::is_trusted_identity(plugin_id))
    }
}

pub fn implemented_capabilities() -> Vec<HostCapability> {
    // Compiled private commands are not public plugin providers.
    let mut ids = vec![
        "storage.plugin",
        "ui.message",
        "diagnostics.emit",
        "network.fetch",
    ];
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        ids.extend([
            "power.lease",
            "background.events",
            "media.image",
            "system.wallpaper",
            "files.export",
        ]);
    }
    if cfg!(target_os = "macos") {
        ids.push("system.apps");
    }
    if cfg!(target_os = "windows") {
        ids.push("screen.system-capture");
    }
    if cfg!(any(
        target_os = "windows",
        all(target_os = "macos", feature = "screen-capture")
    )) {
        ids.push("screen.capture");
    }
    #[cfg(all(target_os = "macos", feature = "file-engine", debug_assertions))]
    if super::document_runtime::available() {
        ids.push("documents.convert");
    }
    ids.into_iter()
        .map(|id| HostCapability {
            id: id.into(),
            // 1.1: the capture provider adds the pin export action and OCR
            // jobs. Its OCR probe reports unavailable where no native OCR
            // provider is compiled.
            version: if matches!(id, "power.lease" | "storage.plugin" | "screen.capture") {
                "1.1.0"
            } else {
                "1.0.0"
            }
            .into(),
        })
        .collect()
}

pub fn plugin_host_capabilities() -> PluginHostCapabilities {
    PluginHostCapabilities {
        host_version: env!("CARGO_PKG_VERSION").into(),
        api_version: super::protocol::API_VERSION.into(),
        runtime_enabled: super::protocol::web_runtime_enabled(),
        official_runtime_enabled: super::protocol::OFFICIAL_PACKAGE_RUNTIME_ENABLED
            && super::publisher::has_trusted_publishers(),
        capabilities: implemented_capabilities(),
    }
}

/// The packaging profile that owns this build's Cargo features. Features are
/// the only channel through which the build profile reaches Rust.
pub fn build_profile() -> Option<&'static str> {
    match (cfg!(feature = "bundled-tools"), cfg!(feature = "file-tool")) {
        (false, false) => Some("core"),
        (true, false) => Some("standard"),
        (true, true) => Some("full"),
        _ => None,
    }
}
