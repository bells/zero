//! Cross-language contract for the host build manifest. The shared fixture is
//! signed in Node; Rust has to reproduce the exact payload bytes and accept the
//! signature, and the trust table has to keep plugin and host authorities apart.
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use zero_lib::plugins::{
    host_upgrade::{
        bind, host_build_id, host_build_signature_payload, verify_host_build, HostBuildError,
        HostBuildManifest, HostExpectations, HostRuntime,
    },
    publisher::{host_release_publishers, parse_trusted_publishers},
};

fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../tests/fixtures/plugin-publisher/host-build-wire-v1.json"
    ))
    .unwrap()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn rust_reproduces_the_node_signed_host_build_wire_bytes() {
    let data = fixture();
    let json = data["manifest"].to_string();
    let manifest: HostBuildManifest = serde_json::from_str(&json).unwrap();
    let payload = host_build_signature_payload(&manifest).unwrap();
    assert_eq!(payload.len(), 179);
    assert_eq!(hex(&payload), data["payloadHex"].as_str().unwrap());
    assert_eq!(host_build_id(&payload), manifest.build_id);

    let keys = host_release_publishers(&data["trust"].to_string()).unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].key_id, "synthetic-only");
    assert_eq!(verify_host_build(&json, &keys).as_ref(), Ok(&manifest));

    // Sealed here with the same public synthetic seed: identical bytes and signature.
    let signing = SigningKey::from_bytes(&[42; 32]);
    let mut sealed = manifest.clone();
    sealed.signature = None;
    sealed.key_id = Some("synthetic-only".into());
    let own = host_build_signature_payload(&sealed).unwrap();
    assert_eq!(own, payload);
    assert_eq!(
        STANDARD.encode(signing.sign(&own).to_bytes()),
        manifest.signature.as_deref().unwrap()
    );
    let build = bind(
        manifest,
        &HostExpectations {
            platform: "macos".into(),
            arch: "aarch64".into(),
            profile: Some("core".into()),
            version: "0.1.0".into(),
        },
    )
    .unwrap();
    assert_eq!(build.build.capabilities.len(), 2);
}

#[test]
fn plugin_authority_alone_cannot_vouch_for_a_host_build() {
    let data = fixture();
    let json = data["manifest"].to_string();
    // The same key without the opt-in is still a valid plugin publisher.
    let mut plugin_only = data["trust"].clone();
    plugin_only["publishers"][0]
        .as_object_mut()
        .unwrap()
        .remove("hostReleases");
    assert_eq!(
        parse_trusted_publishers(&plugin_only.to_string())
            .unwrap()
            .len(),
        1
    );
    assert!(host_release_publishers(&plugin_only.to_string())
        .unwrap()
        .is_empty());
    assert_eq!(
        verify_host_build(&json, &[]),
        Err(HostBuildError::UnknownKey)
    );

    let mut unflagged = data["trust"].clone();
    unflagged["publishers"][0]["hostReleases"] = json!(false);
    assert!(host_release_publishers(&unflagged.to_string())
        .unwrap()
        .is_empty());

    for wrong in [json!("yes"), json!(1), json!(null)] {
        let mut invalid = data["trust"].clone();
        invalid["publishers"][0]["hostReleases"] = wrong;
        assert!(parse_trusted_publishers(&invalid.to_string()).is_err());
        assert!(host_release_publishers(&invalid.to_string()).is_err());
    }
}

#[test]
fn the_compiled_trust_table_stays_valid_for_both_views() {
    let table = include_str!("../plugin-publishers.json");
    assert!(parse_trusted_publishers(table).is_ok());
    assert!(host_release_publishers(table).is_ok());
}

#[test]
fn a_node_written_manifest_round_trips_through_the_rust_shapes() {
    let data = fixture();
    let manifest: HostBuildManifest = serde_json::from_value(data["manifest"].clone()).unwrap();
    assert_eq!(
        manifest.runtime,
        HostRuntime {
            public: false,
            official: true
        }
    );
    assert_eq!(manifest.notes.en, "Pre-check target");
    // Field order and names on the wire are what the TypeScript side never sees directly.
    assert_eq!(serde_json::to_value(&manifest).unwrap(), data["manifest"]);
}
