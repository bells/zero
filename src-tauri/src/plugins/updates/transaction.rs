use super::*;
use crate::plugins::scheduler::{Owner, Scheduler};
use semver::Version;

pub(super) fn origins(m: &super::super::protocol::PluginManifestV2) -> Vec<String> {
    m.network
        .as_ref()
        .map(|n| n.allowed_origins.clone())
        .unwrap_or_default()
}
pub(super) fn owner(r: &PluginRecord) -> Result<Owner, String> {
    Ok(Owner {
        plugin_id: r.name.clone(),
        version: r.version.clone(),
        digest: r.package_sha256.clone().ok_or("updates.digest")?,
        root: r.installed_path.as_ref().ok_or("updates.path")?.into(),
    })
}
pub(super) fn rebind(
    store: Option<&Scheduler>,
    from: &PluginRecord,
    to: &PluginRecord,
) -> Result<(), String> {
    if let Some(store) = store {
        let events = to
            .protocol_manifest
            .as_ref()
            .and_then(|m| m.background.as_ref())
            .map(|b| b.events.as_slice())
            .unwrap_or_default();
        store
            .rebind(&owner(from)?, &owner(to)?, events)
            .map_err(io_error)?;
    }
    Ok(())
}
impl PluginRegistry {
    pub(super) fn current(&self, id: &str) -> Result<&PluginRecord, String> {
        self.records()
            .iter()
            .find(|r| r.name == id && official(r))
            .ok_or_else(|| "updates.stale".into())
    }
    pub(in crate::plugins) fn check_digest(
        &self,
        id: &str,
        version: &str,
        hash: &str,
    ) -> Result<(), String> {
        if self
            .updates
            .digests
            .get(&format!("{id}@{version}"))
            .is_some_and(|known| known != hash)
        {
            return Err("updates.digest".into());
        }
        Ok(())
    }
    pub(in crate::plugins) fn remember_digest(&mut self, record: &PluginRecord) {
        if let Some(hash) = &record.package_sha256 {
            self.updates
                .digests
                .insert(format!("{}@{}", record.name, record.version), hash.clone());
        }
    }
    pub(super) fn archive_path(&self, id: &str, hash: &str) -> Result<PathBuf, String> {
        if !id.starts_with("zero.")
            || !crate::plugins::capabilities::valid_capability_id(id)
            || hash.len() != 64
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("updates.path".into());
        }
        let path = self
            .root
            .join(".updates")
            .join(id)
            .join(format!("{hash}.zplugin"));
        safe(&path)?;
        Ok(path)
    }
    pub(in crate::plugins) fn cache_archive(
        &self,
        id: &str,
        prepared: &PreparedPluginPackage,
    ) -> Result<(), String> {
        let dest = self.archive_path(id, &prepared.report.sha256)?;
        fs::create_dir_all(dest.parent().ok_or("updates.path")?).map_err(io_error)?;
        let source = prepared.archive();
        fs::OpenOptions::new()
            .write(true)
            .open(&source)
            .and_then(|f| f.sync_all())
            .map_err(io_error)?;
        crate::plugins::registry::atomic_replace_file(&source, &dest).map_err(io_error)
    }
    pub(in crate::plugins) fn prune_archives(&self, id: &str) {
        let Ok(path) = self.archive_path(id, &"0".repeat(64)) else {
            return;
        };
        let Some(root) = path.parent() else { return };
        // Extracted trees are needed only for the active record and a rollback.
        // Downgrades always re-extract the retained signed archive.
        if let Ok(active) = self.current(id) {
            let dir = self.root.join(id);
            if safe(&dir).is_ok() {
                if let Ok(entries) = fs::read_dir(dir) {
                    for entry in entries.flatten() {
                        let version = entry.file_name().to_string_lossy().into_owned();
                        if version != active.version
                            && self
                                .updates
                                .digests
                                .contains_key(&format!("{id}@{version}"))
                            && !self
                                .updates
                                .recovery
                                .get(id)
                                .is_some_and(|j| j.old.version == version)
                        {
                            let _ = remove_inactive(&entry.path());
                        }
                    }
                }
            }
        }
        let Ok(files) = fs::read_dir(root) else {
            return;
        };
        for path in files.flatten().map(|e| e.path()) {
            let Some(hash) = path.file_stem().and_then(|v| v.to_str()) else {
                continue;
            };
            if path.extension().and_then(|e| e.to_str()) != Some("zplugin") || hash.len() != 64 {
                continue;
            }
            let kept = self
                .records
                .iter()
                .chain(self.updates.previous.values())
                .chain(self.updates.recovery.values().map(|j| &j.old))
                .any(|r| r.name == id && r.package_sha256.as_deref() == Some(hash))
                || self
                    .updates
                    .pending
                    .get(id)
                    .is_some_and(|p| p.target.sha256 == hash);
            if !kept {
                let _ = fs::remove_file(path);
            }
        }
    }

    pub(super) fn review(
        &self,
        request: &Request,
        checks: &checks::Checks,
    ) -> Result<
        (
            PluginRecord,
            Option<PluginMarketEntry>,
            Option<OfficialPackageSignature>,
        ),
        String,
    > {
        let t = &request.target;
        let id = &t.plugin_id;
        let current = self.current(id)?;
        if self.revision() != t.registry_revision
            || self.updates.pending.contains_key(id)
            || self.updates.recovering(id)
        {
            return Err("updates.stale".into());
        }
        self.check_digest(id, &t.version, &t.sha256)?;
        self.archive_path(id, &t.sha256)?;
        if self.updates.blocked(id, &t.version) {
            return Err("updates.blocked".into());
        }
        let order = Version::parse(&t.version)
            .map_err(io_error)?
            .cmp_precedence(&Version::parse(&current.version).map_err(io_error)?);
        if request.downgrade {
            let prev = self
                .updates
                .previous
                .get(id)
                .filter(|r| r.version == t.version && r.package_sha256.as_ref() == Some(&t.sha256))
                .ok_or("updates.stale")?;
            if !order.is_lt() || request.package_path.is_some() {
                return Err("updates.stale".into());
            }
            return Ok((current.clone(), None, prev.publisher_signature.clone()));
        }
        if !order.is_gt() {
            return Err("updates.version".into());
        }
        if request.package_path.is_some() {
            return Ok((current.clone(), None, None));
        }
        if checks.market.as_ref().is_some_and(|m| m.stale) {
            return Err("updates.stale".into());
        }
        let entry = checks
            .candidate(current)
            .filter(|e| t.matches(e))
            .ok_or("updates.stale")?;
        Ok((
            current.clone(),
            Some(entry.clone()),
            entry.publisher_signature.clone(),
        ))
    }

    pub(super) fn enqueue(
        &mut self,
        request: Request,
        installed: PluginRecord,
        market: Option<PluginMarketEntry>,
        signature: OfficialPackageSignature,
        prepared: PreparedPluginPackage,
    ) -> Result<Outcome, String> {
        let target = request.target;
        let id = &target.plugin_id;
        if !self.updates.unchanged_since(&target)
            || self.current(id)? != &installed
            || self.updates.recovering(id)
            || self.updates.pending.contains_key(id)
            || self.updates.blocked(id, &target.version)
        {
            return Err("updates.stale".into());
        }
        let m = prepared
            .report
            .protocol_manifest
            .as_ref()
            .ok_or("updates.identity")?;
        if !prepared.report.valid
            || m.id != *id
            || m.version != target.version
            || prepared.report.sha256 != target.sha256
        {
            return Err("updates.identity".into());
        }
        self.check_digest(id, &target.version, &target.sha256)?;
        let permissions = prepared
            .report
            .manifest
            .as_ref()
            .ok_or("updates.identity")?
            .permissions
            .clone();
        let domains = origins(m);
        let old_domains = origins(
            installed
                .protocol_manifest
                .as_ref()
                .ok_or("updates.identity")?,
        );
        let mut need = target.result(Phase::AwaitingPermission, "updates.permission");
        need.permissions = permissions
            .iter()
            .filter(|p| !installed.approved_permissions.contains(p))
            .cloned()
            .collect();
        need.origins = domains
            .iter()
            .filter(|o| !old_domains.contains(o))
            .cloned()
            .collect();
        if !need.permissions.is_empty() || !need.origins.is_empty() {
            if request.downgrade {
                return Err("updates.permission".into());
            }
            if request.approved_permissions != need.permissions
                || request.approved_origins != need.origins
            {
                return Ok(need);
            }
        }
        let outcome = target.result(
            if request.timing == Timing::Idle {
                Phase::WaitingIdle
            } else {
                Phase::WaitingRestart
            },
            "",
        );
        self.cache_archive(id, &prepared)?;
        let old = self.updates.clone();
        self.updates.touch(id, self.revision() + 1);
        self.updates.pending.insert(
            id.clone(),
            Pending {
                target: target.clone(),
                installed,
                timing: request.timing,
                signature,
                market,
                downgrade: request.downgrade,
                permissions,
                origins: domains,
            },
        );
        self.updates.outcomes.insert(id.clone(), outcome.clone());
        if let Err(e) = self.save() {
            self.updates = old;
            return Err(e);
        }
        Ok(outcome)
    }

    pub(super) fn begin_switch(
        &mut self,
        p: &Pending,
        prepared: PreparedPluginPackage,
        migration: data::Migration,
    ) -> Result<PluginRecord, String> {
        let t = &p.target;
        let id = &t.plugin_id;
        let m = prepared
            .report
            .protocol_manifest
            .as_ref()
            .ok_or("updates.identity")?;
        if self.updates.pending.get(id) != Some(p)
            || self.current(id)? != &p.installed
            || self.updates.blocked(id, &t.version)
            || m.id != *id
            || m.version != t.version
            || prepared.report.sha256 != t.sha256
            || origins(m) != p.origins
            || prepared
                .report
                .manifest
                .as_ref()
                .is_none_or(|m| m.permissions != p.permissions)
        {
            return Err("updates.stale".into());
        }
        let old = self.updates.clone();
        self.remember_digest(&p.installed);
        self.updates.pending.remove(id);
        self.updates.recovery.insert(
            id.clone(),
            Recovery {
                old: p.installed.clone(),
                target: t.clone(),
                migration,
                disabled: false,
            },
        );
        let input = InstallPluginPackageInput {
            package_path: String::new(),
            expected_sha256: Some(t.sha256.clone()),
            approved_permissions: p.permissions.clone(),
            publisher_signature: Some(p.signature.clone()),
            enabled: None,
        };
        let source = if p.market.is_some() {
            PluginSource::Market
        } else {
            PluginSource::Local
        };
        let result = self.install_prepared(input, source, p.market.as_ref(), prepared);
        if result.is_err() {
            self.updates = old
        }
        result
    }

    pub(super) fn finish_switch(
        &mut self,
        id: &str,
        first_enable: bool,
    ) -> Result<Outcome, String> {
        let old = self.updates.clone();
        let prior = self.records.clone();
        let j = self.updates.recovery.get_mut(id).ok_or("updates.stale")?;
        let r = self
            .records
            .iter_mut()
            .find(|r| r.name == id)
            .ok_or("updates.stale")?;
        let target = j.target.clone();
        let phase = if !r.enabled && !first_enable {
            j.disabled = true;
            Phase::AwaitingActivation
        } else {
            if first_enable {
                r.enabled = true;
                r.health = PluginHealth::Ready;
            }
            if semver::Version::parse(&j.old.version)
                .map_err(io_error)?
                .cmp_precedence(&Version::parse(&r.version).map_err(io_error)?)
                .is_lt()
            {
                self.updates.previous.insert(id.into(), j.old.clone());
            } else {
                self.updates.previous.remove(id);
            }
            self.updates.recovery.remove(id);
            Phase::Committed
        };
        let result = target.result(phase, "");
        self.updates.outcomes.insert(id.into(), result.clone());
        if let Err(e) = self.save() {
            self.updates = old;
            self.records = prior;
            return Err(e);
        }
        self.prune_archives(id);
        Ok(result)
    }
    pub(super) fn rollback(
        &mut self,
        id: &str,
        scheduler: Option<&Scheduler>,
        reason: &str,
    ) -> Result<Outcome, String> {
        let j = self
            .updates
            .recovery
            .get(id)
            .ok_or("updates.stale")?
            .clone();
        let current = self.current(id)?.clone();
        if current.package_sha256.as_ref() != Some(&j.target.sha256) {
            return Err("updates.stale".into());
        }
        j.migration.apply(&self.plugin_data_root(id), true)?;
        rebind(scheduler, &current, &j.old)?;
        let mut restored = j.old;
        // Preserve grant revocation after staging, but not grants dropped only
        // because the failed target no longer requested them.
        restored.approved_permissions.retain(|p| {
            !current.manifest.permissions.contains(p) || current.approved_permissions.contains(p)
        });
        restored.health = if self.updates.blocked(id, &restored.version) {
            PluginHealth::Incompatible
        } else {
            effective_health(&restored)
        };
        let outcome = j.target.result(Phase::RolledBack, reason);
        let prior = self.updates.clone();
        let index = self
            .records
            .iter()
            .position(|r| r.name == id)
            .ok_or("updates.stale")?;
        self.records[index] = restored;
        self.updates.recovery.remove(id);
        self.updates.outcomes.insert(id.into(), outcome.clone());
        if let Err(e) = self.save() {
            self.updates = prior;
            self.records[index] = current;
            return Err(e);
        }
        self.prune_archives(id);
        Ok(outcome)
    }

    pub(in crate::plugins) fn recover_updates(&mut self) -> bool {
        let ids: Vec<_> = self
            .updates
            .recovery
            .iter()
            .filter(|(_, j)| !j.disabled)
            .map(|(id, _)| id.clone())
            .collect();
        if ids.is_empty() {
            return false;
        }
        let path = self.scheduler_path();
        let scheduler = match path.try_exists() {
            Ok(false) => Ok(None),
            Ok(true) => Scheduler::open(&path).map(Some).map_err(io_error),
            Err(error) => Err(error.to_string()),
        };
        for id in ids {
            let result = scheduler
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|store| self.rollback(&id, store.as_ref(), "updates.interrupted"));
            if result.is_err() {
                // Keep this journal fenced for the next launch. A corrupt
                // storage key must not prevent other installed tools starting.
                if let Some(r) = self.records.iter_mut().find(|r| r.name == id) {
                    r.health = PluginHealth::Error;
                }
                if let Some(j) = self.updates.recovery.get(&id) {
                    self.updates
                        .outcomes
                        .insert(id, j.target.result(Phase::Failed, "updates.recovery"));
                }
            }
        }
        true
    }
}
