use super::*;
use crate::plugins::{
    capabilities::HostCapability,
    market::selection::Channel,
    publisher::{parse_trusted_publishers, TrustedPublisher, TEST_AUTHORITY},
};
use serde_json::{json, Value};

fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/plugin-protocol/version-selection.json"
    ))
    .unwrap()
}

fn build(host: &str, wallpaper: bool) -> PluginHostCapabilities {
    PluginHostCapabilities {
        host_version: host.into(),
        api_version: "1.0.0".into(),
        runtime_enabled: true,
        official_runtime_enabled: false,
        capabilities: if wallpaper {
            vec![HostCapability {
                id: "system.wallpaper".into(),
                version: "1.0.0".into(),
            }]
        } else {
            vec![]
        },
    }
}

#[test]
fn signed_directory_selects_one_compatible_release_with_shared_ipc_results() {
    let data = fixture();
    let keys = parse_trusted_publishers(&data["trust"].to_string()).unwrap();
    #[derive(Deserialize)]
    struct LegacyDirectory {
        plugins: Vec<PluginMarketEntry>,
        catalog: Vec<crate::plugins::contracts::PluginMarketCatalogEntry>,
    }
    let legacy: LegacyDirectory = serde_json::from_value(data["market"].clone()).unwrap();
    assert_eq!(legacy.catalog.len(), 1);
    assert_eq!(legacy.plugins.len(), 1);
    assert_eq!(legacy.plugins[0].version, "1.3.0");
    for case in data["cases"].as_array().unwrap() {
        let mut market: PluginMarketIndex = serde_json::from_value(data["market"].clone()).unwrap();
        validate_market_index(&market).unwrap();
        let shard: Shard = serde_json::from_value(data["shard"].clone()).unwrap();
        validate_shard(&shard, "zero.paper", &keys).unwrap();
        let expected = &case["selection"];
        let installed = Installed::from([(
            "zero.paper".into(),
            expected["installedVersion"].as_str().unwrap().into(),
        )]);
        let host = build(
            case["host"].as_str().unwrap(),
            case["wallpaper"].as_bool().unwrap(),
        );
        let actual = project(&mut market, shard, &installed, &host, "windows").unwrap();
        assert_eq!(&json!(actual), expected);
        assert_eq!(market.catalog.len(), 1);
        assert_eq!(
            market.plugins.len(),
            usize::from(actual.candidate.is_some())
        );
        if let Some(candidate) = actual.candidate {
            assert_eq!(market.plugins[0].sha256.as_ref(), Some(&candidate.sha256));
            assert!(market.plugins[0]
                .download_url
                .ends_with("/paper-v1.2.0/zero.paper-1.2.0.zplugin"));
        }
    }
}

#[test]
fn rejects_invalid_signatures_versions_tags_and_shards() {
    let data = fixture();
    let keys = parse_trusted_publishers(&data["trust"].to_string()).unwrap();
    let mut shard: Shard = serde_json::from_value(data["shard"].clone()).unwrap();
    assert!(validate_shard(&shard, "example.paper", &keys).is_err());
    assert!(validate_shard(&shard, "zero.paper", &[]).is_err());
    shard.releases.push(shard.releases[0].clone());
    assert!(validate_shard(&shard, "zero.paper", &keys).is_err());
    shard.releases.pop();
    shard.releases[0].tag = "paper-v0.1.0".into();
    assert!(validate_shard(&shard, "zero.paper", &keys).is_err());
    assert!(decode::<Shard>(&data["shard"].to_string(), &"0".repeat(64)).is_err());
}

#[test]
fn ordering_channels_status_and_installed_floor() {
    let shard: Shard = serde_json::from_value(fixture()["shard"].clone()).unwrap();
    let release = |version: &str| {
        let mut r = shard.releases[1].clone();
        r.manifest.version = version.into();
        r
    };
    let mut rows = vec![
        release("1.2.9"),
        release("1.4.0-beta.1"),
        release("1.3.0"),
        release("1.3.1"),
        release("1.5.0"),
        release("1.2.10"),
    ];
    rows[2].withdrawn = true;
    rows[3].emergency_disabled = true;
    rows[4].channel = Channel::Beta;
    let host = build("0.1.5", true);
    let query = |installed| {
        select("zero.paper", installed, &rows, &host, "macos")
            .unwrap()
            .0
    };
    assert_eq!(query(Some("1.2.9")).candidate.unwrap().version, "1.2.10");
    for current in ["1.2.10", "1.2.10+local", "2.0.0"] {
        assert!(query(Some(current)).candidate.is_none());
    }
    assert!(select("zero.paper", None, &rows[1..5], &host, "macos")
        .unwrap()
        .0
        .latest
        .is_none());
    let mut many: Vec<_> = (0..200).map(|_| shard.releases[0].clone()).collect();
    for (index, r) in many.iter_mut().enumerate() {
        r.manifest.version = format!("1.3.{index}");
    }
    many.push(release("1.2.10"));
    assert_eq!(
        select("zero.paper", None, &many, &host, "macos")
            .unwrap()
            .0
            .candidate
            .unwrap()
            .version,
        "1.2.10"
    );
}

#[test]
fn host_api_platform_runtime_and_capability_boundaries() {
    let shard: Shard = serde_json::from_value(fixture()["shard"].clone()).unwrap();
    let query = |build: &PluginHostCapabilities, platform| {
        select("zero.paper", None, &shard.releases[1..], build, platform)
            .unwrap()
            .0
    };
    assert!(query(&build("0.1.3", true), "macos").candidate.is_some());
    for version in ["0.1.2", "0.2.0"] {
        assert_eq!(
            query(&build(version, true), "windows").issues[0].code,
            "host.incompatible"
        );
    }
    let mut host = build("0.1.5", true);
    host.api_version = "1.9.9".into();
    assert!(query(&host, "windows").candidate.is_some());
    host.api_version = "2.0.0".into();
    host.runtime_enabled = false;
    host.capabilities[0].version = "2.0.0".into();
    let none = query(&host, "linux");
    assert!(none.candidate.is_none());
    for code in [
        "api.incompatible",
        "runtime.unsupported",
        "platform.unsupported",
        "capability.incompatible",
    ] {
        assert!(none
            .issues
            .iter()
            .any(|i| i.code == code && !i.required.is_empty()));
    }
}

#[test]
fn official_gate_admits_only_identities_a_trusted_publisher_may_release() {
    struct Authority;
    impl Drop for Authority {
        fn drop(&mut self) {
            TEST_AUTHORITY.with(|k| *k.borrow_mut() = None);
        }
    }
    let _guard = Authority;
    TEST_AUTHORITY.with(|k| {
        *k.borrow_mut() = Some(TrustedPublisher {
            key_id: "test-only".into(),
            public_key: [42; 32],
            allowed_plugin_ids: vec!["zero.paper".into()],
        })
    });
    let shard: Shard = serde_json::from_value(fixture()["shard"].clone()).unwrap();
    let mut host = build("0.1.3", true);
    host.runtime_enabled = false;

    // Without the official gate the public switch decides for every package.
    let closed = select("zero.paper", None, &shard.releases[1..], &host, "macos")
        .unwrap()
        .0;
    assert!(closed.candidate.is_none());
    assert_eq!(closed.issues[0].code, "runtime.unsupported");

    host.official_runtime_enabled = true;
    let official = select("zero.paper", None, &shard.releases[1..], &host, "macos")
        .unwrap()
        .0;
    assert!(official.candidate.is_some(), "{official:?}");

    // An identity outside the publisher's allowance still needs the public runtime.
    assert!(!host.permits("example.paper"));
    assert!(!host.permits("zero.snap"));
    host.official_runtime_enabled = false;
    assert!(!host.permits("zero.paper"));
}
