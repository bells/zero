use super::*;
use serde_json::{Map, Value};

// A signed archive may declare additive schema changes per storage key.
// Unversioned packages read v1. Never discard fields to satisfy an older reader.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Schema {
    version: u32,
    #[serde(default)]
    defaults: Map<String, Value>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub(super) struct Migration {
    before: Map<String, Value>,
    after: Map<String, Value>,
}
fn read(path: &Path) -> Result<Map<String, Value>, String> {
    safe(path)?;
    if !path.try_exists().map_err(io_error)? {
        return Ok(Map::new());
    }
    serde_json::from_slice(&read_bounded(path, 1024 * 1024)?).map_err(|_| "updates.data".into())
}
impl Migration {
    pub(super) fn plan(root: &Path, package: &Path) -> Result<Self, String> {
        let path = package.join("storage-schema.json");
        let schemas: HashMap<String, Schema> = if path.try_exists().map_err(io_error)? {
            serde_json::from_slice(&read_bounded(&path, 64 * 1024)?).map_err(|_| "updates.data")?
        } else {
            HashMap::new()
        };
        let mut result = Self::default();
        for (key, value) in read(&root.join("storage.json"))? {
            let Some(current) = value.get("schemaVersion") else {
                continue;
            };
            let version = current.as_u64().filter(|v| *v > 0).ok_or("updates.data")?;
            let schema = schemas.get(&key);
            let target = schema.map_or(1, |s| u64::from(s.version));
            if version == target {
                continue;
            }
            if target != version.saturating_add(1) {
                return Err("updates.data".into());
            }
            let mut next = value.clone();
            let object = next.as_object_mut().ok_or("updates.data")?;
            for (field, default) in &schema.ok_or("updates.data")?.defaults {
                object
                    .entry(field.clone())
                    .or_insert_with(|| default.clone());
            }
            object.insert("schemaVersion".into(), target.into());
            result.before.insert(key.clone(), value);
            result.after.insert(key, next);
        }
        Ok(result)
    }
    pub(super) fn apply(&self, root: &Path, rollback: bool) -> Result<(), String> {
        if self.before.is_empty() {
            return Ok(());
        }
        let path = root.join("storage.json");
        let mut data = read(&path)?;
        let (from, to) = if rollback {
            (&self.after, &self.before)
        } else {
            (&self.before, &self.after)
        };
        let mut changed = false;
        for (key, value) in to {
            if data.get(key) == Some(value) {
                continue;
            }
            if data.get(key) != from.get(key) {
                return Err("updates.data".into());
            }
            data.insert(key.clone(), value.clone());
            changed = true;
        }
        if !changed {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&data).map_err(io_error)?;
        if bytes.len() > 1024 * 1024 {
            return Err("updates.size".into());
        }
        write_atomic(&path, &bytes)
    }
}
