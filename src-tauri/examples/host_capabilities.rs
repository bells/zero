//! Prints what this exact build offers to plugins. The packaging script runs it
//! with the build's own features and target to produce the host build manifest,
//! so capability rules stay in Rust and are never mirrored in a script.
//!
//! ```text
//! cargo run --example host_capabilities --no-default-features --features screen-capture
//! ```

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Facts {
    host_version: String,
    /// `None` for a feature combination no packaging profile owns.
    profile: Option<&'static str>,
    os: &'static str,
    arch: &'static str,
    debug_assertions: bool,
    capabilities: zero_lib::plugins::providers::PluginHostCapabilities,
}

fn main() {
    let facts = Facts {
        host_version: env!("CARGO_PKG_VERSION").into(),
        profile: zero_lib::plugins::providers::build_profile(),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        debug_assertions: cfg!(debug_assertions),
        capabilities: zero_lib::plugins::providers::plugin_host_capabilities(),
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&facts).expect("host facts serialize")
    );
}
