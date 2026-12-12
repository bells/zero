use super::*;
use crate::plugins::market::{PluginMarketSnapshot, PluginMarketState};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DAY: u64 = 86400;
const RETRY: u64 = 900;
const START_DELAY: u64 = 30;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Checks {
    pub paused: bool,
    pub last_success: Option<u64>,
    pub retry_at: Option<u64>,
    pub skipped: HashMap<String, String>,
    pub market: Option<PluginMarketSnapshot>,
}

impl Checks {
    fn delay(&self, now: u64, started: u64) -> Option<u64> {
        if self.paused {
            return None;
        }
        let next = self
            .retry_at
            .or_else(|| self.last_success.map(|t| t.saturating_add(DAY)))
            .unwrap_or(0);
        Some(
            next.max(started.saturating_add(START_DELAY))
                .saturating_sub(now),
        )
    }
    fn finish(&mut self, now: u64, snapshot: Option<&PluginMarketSnapshot>) {
        if let Some(fresh) = snapshot.filter(|s| !s.stale) {
            self.last_success = Some(now);
            self.retry_at = None;
            self.market = Some(fresh.clone());
        } else {
            self.retry_at = Some(now.saturating_add(RETRY));
            if let Some(cache) = self.market.as_mut() {
                cache.stale = true;
            }
        }
    }
    pub fn candidate(&self, record: &PluginRecord) -> Option<&PluginMarketEntry> {
        if !official(record) {
            return None;
        }
        let snapshot = self.market.as_ref()?;
        let target = snapshot
            .selections
            .iter()
            .find(|s| {
                s.plugin_id == record.name && s.installed_version.as_ref() == Some(&record.version)
            })?
            .candidate
            .as_ref()?;
        snapshot.entries.iter().find(|e| {
            e.name == record.name
                && e.version == target.version
                && e.sha256.as_ref() == Some(&target.sha256)
        })
    }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub struct UpdateChecks {
    path: PathBuf,
    state: Mutex<Checks>,
    refresh: tokio::sync::Mutex<()>,
    wake: tokio::sync::Notify,
    started: u64,
}
impl UpdateChecks {
    pub fn initialize(root: &Path, market: &PluginMarketState) -> Self {
        Self::load(root, market).unwrap_or_else(|_| {
            // Corrupt check preferences must neither prevent offline startup
            // nor silently opt the user back into network checks.
            Self {
                path: root.join(".update-checks.json"),
                state: Mutex::new(Checks {
                    paused: true,
                    retry_at: Some(now()),
                    ..Default::default()
                }),
                refresh: Default::default(),
                wake: Default::default(),
                started: now(),
            }
        })
    }
    pub fn load(root: &Path, market: &PluginMarketState) -> Result<Self, String> {
        let path = root.join(".update-checks.json");
        let mut checks: Checks = if path.try_exists().map_err(io_error)? {
            serde_json::from_slice(&read_bounded(&path, 12 * 1024 * 1024)?).map_err(io_error)?
        } else {
            Checks::default()
        };
        let url = market.source_url().map_err(|e| e.message)?;
        if checks.market.as_ref().is_some_and(|s| s.source_url != url) {
            checks.market = None;
            checks.last_success = None;
            checks.retry_at = None;
        }
        if let Some(snapshot) = checks.market.clone() {
            market.restore(snapshot)?;
        }
        Ok(Self {
            path,
            state: Mutex::new(checks),
            refresh: Default::default(),
            wake: Default::default(),
            started: now(),
        })
    }
    pub fn snapshot(&self) -> Result<Checks, String> {
        self.state
            .lock()
            .map(|s| s.clone())
            .map_err(|_| "updates.lock".into())
    }
    pub fn change(&self, edit: impl FnOnce(&mut Checks)) -> Result<(), String> {
        let mut state = self.state.lock().map_err(|_| "updates.lock")?;
        let mut next = state.clone();
        edit(&mut next);
        write_atomic(&self.path, &serde_json::to_vec(&next).map_err(io_error)?)?;
        *state = next;
        self.wake.notify_one();
        Ok(())
    }
    pub async fn check(
        &self,
        app: &tauri::AppHandle,
        manual: bool,
    ) -> Result<Option<PluginMarketSnapshot>, String> {
        let _guard = self.refresh.lock().await;
        if !manual && self.snapshot()?.delay(now(), self.started) != Some(0) {
            return Ok(None);
        }
        let installed = app.state::<PluginRegistryState>().read_registry(|r| {
            r.records()
                .iter()
                .map(|p| (p.name.clone(), p.version.clone()))
                .collect()
        })?;
        let market = app.state::<PluginMarketState>();
        let result = market.refresh(installed).await.map_err(|e| e.message);
        let handle = app.clone();
        let snapshot = result.as_ref().ok().cloned();
        tauri::async_runtime::spawn_blocking(move || {
            let checks = handle.state::<UpdateChecks>();
            let security = super::emergency::enforce(&handle);
            checks.change(|s| s.finish(now(), snapshot.as_ref().filter(|_| security.is_ok())))?;
            notify(&handle);
            security
        })
        .await
        .map_err(io_error)??;
        result.map(Some)
    }
}
pub fn start(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let checks = app.state::<UpdateChecks>();
        loop {
            let Ok(state) = checks.snapshot() else { break };
            match state.delay(now(), checks.started) {
                None => checks.wake.notified().await,
                Some(0) => {
                    if checks.check(&app, false).await.is_err() {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                    }
                }
                Some(delay) => {
                    let _ = tokio::time::timeout(
                        Duration::from_secs(delay.min(900)),
                        checks.wake.notified(),
                    )
                    .await;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delayed_daily_offline_and_manual_when_paused() {
        let mut checks = Checks::default();
        assert_eq!(checks.delay(100, 100), Some(30));
        assert_eq!(checks.delay(130, 100), Some(0));
        let snapshot = PluginMarketState::default()
            .refresh_from_json(r#"{"schemaVersion":1,"plugins":[]}"#)
            .unwrap();
        checks.finish(130, Some(&snapshot));
        assert_eq!(checks.delay(130 + DAY - 1, 100), Some(1));
        assert_eq!(checks.delay(130 + DAY, 100), Some(0));
        checks.finish(130 + DAY, None);
        assert_eq!(checks.delay(130 + DAY, 100), Some(RETRY));
        assert_eq!(checks.last_success, Some(130));
        assert!(checks.market.as_ref().unwrap().stale);
        checks.paused = true;
        assert_eq!(checks.delay(3 * DAY, 100), None);
        checks.finish(3 * DAY, Some(&snapshot));
        assert_eq!(checks.last_success, Some(3 * DAY));
        assert_eq!(checks.retry_at, None);
        assert_eq!(checks.delay(4 * DAY, 100), None);
    }
}
