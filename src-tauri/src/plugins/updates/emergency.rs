use super::*;
use crate::plugins::publisher::{trusted_publishers, TrustedPublisher};
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signature, VerifyingKey};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Notice {
    pub plugin_id: String,
    pub version: String,
    pub sequence: u64,
    pub disabled: bool,
    pub key_id: String,
    pub signature: String,
}
impl Notice {
    pub(super) fn payload(&self) -> Vec<u8> {
        format!(
            "zero.plugin-emergency.v1\0{}\0{}\0{}\0{}\0{}",
            self.key_id, self.plugin_id, self.version, self.sequence, self.disabled
        )
        .into_bytes()
    }
    pub fn valid(&self, keys: &[TrustedPublisher]) -> bool {
        if !(1..=9_007_199_254_740_991).contains(&self.sequence)
            || !crate::plugins::versions::is_protocol_version(&self.version)
        {
            return false;
        }
        let Some(key) = keys
            .iter()
            .find(|k| k.key_id == self.key_id && k.allowed_plugin_ids.contains(&self.plugin_id))
        else {
            return false;
        };
        let Ok(public) = VerifyingKey::from_bytes(&key.public_key) else {
            return false;
        };
        let Some(sig) = STANDARD
            .decode(&self.signature)
            .ok()
            .and_then(|b| Signature::from_slice(&b).ok())
        else {
            return false;
        };
        public.verify_strict(&self.payload(), &sig).is_ok()
    }
}
// A single index may contain both a block and its later revocation.
// Do not interrupt a running plugin for a superseded notice.
pub(super) fn latest(notices: Vec<Notice>, keys: &[TrustedPublisher]) -> Vec<Notice> {
    let mut targets = std::collections::BTreeMap::new();
    for notice in notices.into_iter().filter(|n| n.valid(keys)) {
        let key = (notice.plugin_id.clone(), notice.version.clone());
        let slot = targets.entry(key).or_insert_with(|| notice.clone());
        if notice.sequence > slot.sequence {
            *slot = notice;
        }
    }
    targets.into_values().collect()
}

pub(super) fn enforce(app: &tauri::AppHandle) -> Result<(), String> {
    let keys = trusted_publishers().map_err(io_error)?;
    let notices = app
        .state::<crate::plugins::market::PluginMarketState>()
        .take_notices()?;
    for notice in latest(notices, &keys) {
        let id = notice.plugin_id.clone();
        let disabled = notice.disabled;
        app.state::<crate::plugins::lifecycle::LifecycleCoordinator>()
            .run(&id, || {
                let affected = app
                    .state::<PluginRegistryState>()
                    .with_registry(|r| r.accept_notice(notice, &keys))?;
                if affected {
                    let revoked = disabled.then(|| crate::plugins::web_runtime::revoke(app, &id));
                    publish(app, &id);
                    revoked.transpose().map_err(|e| e.code)?;
                }
                Ok(())
            })?;
    }
    Ok(())
}
