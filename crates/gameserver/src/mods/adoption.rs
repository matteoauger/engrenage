//! Explicitly adopt supported live ZIPs into a version's desired mod set.
use super::*;
use crate::{ServerStatus, state::GameServer};
use serde::Deserialize;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdoptionChoice {
    KeepStaged,
    UseLive,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionDecision {
    pub mod_id: String,
    pub choice: AdoptionChoice,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionMod {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    pub file_name: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionConflict {
    pub mod_id: String,
    pub live: AdoptionMod,
    pub staged: ModEntry,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionPreview {
    pub active_version: Option<String>,
    pub expected_target_revision: u64,
    pub live_fingerprint: String,
    pub live_mods: Vec<AdoptionMod>,
    pub conflicts: Vec<AdoptionConflict>,
    pub unsupported: Vec<String>,
    pub server_running: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionResult {
    pub manifest: Manifest,
    pub archive_result: ArchiveBatchResult,
}

struct InspectedLiveMod {
    entry: ModEntry,
    source: PathBuf,
}

impl AdoptionMod {
    fn from_entry(entry: &ModEntry) -> Self {
        Self {
            mod_id: entry.mod_id.clone(),
            name: entry.name.clone(),
            version: entry.version.clone(),
            file_name: entry.file_name.clone(),
            sha256: entry.sha256.clone(),
            size_bytes: entry.size_bytes,
        }
    }
}

impl ModManager {
    /// Preview supported live archives and any collisions with the active version's set.
    pub async fn adoption_preview(&self, server: &GameServer) -> Result<AdoptionPreview, ModError> {
        let active = server.assigned_version().await?;
        let manifest = if let Some(version) = &active {
            self.list(version).await?
        } else {
            Manifest::empty("")
        };
        let config = self.config.get();
        let live = tokio::task::spawn_blocking(move || {
            deployment::scan_live(&deployment::live_path(&config))
        })
        .await
        .map_err(|error| ModError::InvalidArchive(error.to_string()))??;
        let (live_entries, archive_issues) =
            inspect_live_archives(&self.config.get(), &live.archives)?;
        let mut unsupported = live.unsupported;
        unsupported.extend(
            archive_issues
                .iter()
                .map(|failure| format!("{} ({:?})", failure.file_name, failure.reason)),
        );
        unsupported.sort();
        let conflicts = live_entries
            .iter()
            .filter_map(|live| {
                manifest
                    .mods
                    .iter()
                    .find(|staged| staged.mod_id.eq_ignore_ascii_case(&live.entry.mod_id))
                    .map(|staged| AdoptionConflict {
                        mod_id: live.entry.mod_id.clone(),
                        live: AdoptionMod::from_entry(&live.entry),
                        staged: staged.clone(),
                    })
            })
            .collect();
        let server_running = server.is_busy()
            || !matches!(
                server
                    .status()
                    .map_err(|_| ModError::DeploymentBlocked("server status unavailable".into()))?,
                ServerStatus::Stopped | ServerStatus::Failed { .. }
            );
        Ok(AdoptionPreview {
            active_version: active,
            expected_target_revision: manifest.revision,
            live_fingerprint: live.fingerprint,
            live_mods: live_entries
                .iter()
                .map(|live| AdoptionMod::from_entry(&live.entry))
                .collect(),
            conflicts,
            unsupported,
            server_running,
        })
    }

    /// Copy supported live archives into active staging and record the exact live inventory.
    pub async fn adopt(
        &self,
        server: &GameServer,
        expected_fingerprint: &str,
        expected_revision: u64,
        decisions: Vec<AdoptionDecision>,
    ) -> Result<AdoptionResult, ModError> {
        let _coordination = server.lock_version_state().await;
        let active = server
            .assigned_version()
            .await?
            .ok_or(ModError::InvalidVersion)?;
        self.installed(&active).await?;
        let version_lock = self.lock(&active).await;
        let _staging = version_lock.lock().await;

        let running = server.is_busy()
            || !matches!(
                server
                    .status()
                    .map_err(|_| ModError::DeploymentBlocked("server status unavailable".into()))?,
                ServerStatus::Stopped | ServerStatus::Failed { .. }
            );
        if running {
            return Err(ModError::DeploymentBlocked("server_running".into()));
        }

        let config = self.config.get();
        let current = tokio::task::spawn_blocking({
            let config = config.clone();
            let active = active.clone();
            move || {
                let live = deployment::scan_live(&deployment::live_path(&config))?;
                let manifest = read_manifest_for_list(&config.staged_mods_dir(&active), &active)?;
                Ok::<_, ModError>((live, manifest))
            }
        })
        .await
        .map_err(|error| ModError::InvalidArchive(error.to_string()))??;
        let (live, manifest) = current;
        if live.fingerprint != expected_fingerprint {
            return Err(ModError::StalePreview);
        }
        if manifest.revision != expected_revision {
            return Err(ModError::RevisionConflict);
        }
        if live.archives.is_empty() && live.unsupported.is_empty() {
            return Err(ModError::DeploymentBlocked("no_supported_live_mods".into()));
        }

        let (live_entries, mut failures) = inspect_live_archives(&config, &live.archives)?;
        failures.extend(live.unsupported.iter().map(|item| {
            ArchiveFailure {
                file_name: item
                    .split_once(" (")
                    .map_or_else(|| item.clone(), |(name, _)| name.to_owned()),
                mod_id: None,
                reason: ArchiveFailureReason::UnsupportedFile,
            }
        }));
        let mut decisions_by_id = HashMap::new();
        for decision in decisions {
            validate_mod_id(&decision.mod_id)?;
            if decisions_by_id
                .insert(decision.mod_id.to_ascii_lowercase(), decision.choice)
                .is_some()
            {
                return Err(ModError::InvalidSelection);
            }
        }
        let conflicts: HashSet<_> = live_entries
            .iter()
            .filter(|live| {
                manifest
                    .mods
                    .iter()
                    .any(|staged| staged.mod_id.eq_ignore_ascii_case(&live.entry.mod_id))
            })
            .map(|live| live.entry.mod_id.to_ascii_lowercase())
            .collect();
        if decisions_by_id.len() != conflicts.len()
            || conflicts.iter().any(|id| !decisions_by_id.contains_key(id))
        {
            return Err(ModError::InvalidSelection);
        }

        let mut next = manifest.clone();
        let mut additions = HashMap::new();
        let mut applied_mods = Vec::with_capacity(live_entries.len());
        let mut imported = 0;
        let mut skipped = 0;
        for live_mod in &live_entries {
            let id = live_mod.entry.mod_id.to_ascii_lowercase();
            applied_mods.push(deployment::AppliedMod {
                mod_id: live_mod.entry.mod_id.clone(),
                version: live_mod.entry.version.clone(),
                file_name: live_mod.entry.file_name.clone(),
                sha256: live_mod.entry.sha256.clone(),
            });
            let existing = next
                .mods
                .iter()
                .position(|entry| entry.mod_id.eq_ignore_ascii_case(&live_mod.entry.mod_id));
            let use_live = existing.is_none()
                || matches!(decisions_by_id.get(&id), Some(AdoptionChoice::UseLive));
            if use_live {
                imported += 1;
                if let Some(index) = existing {
                    next.mods[index] = live_mod.entry.clone();
                } else {
                    next.mods.push(live_mod.entry.clone());
                }
                additions.insert(live_mod.entry.file_name.clone(), live_mod.source.clone());
            } else {
                skipped += 1;
            }
        }
        next.check = None;
        let committed = if imported == 0 {
            manifest
        } else {
            let staging_root = config.staging_dir();
            tokio::task::spawn_blocking(move || match fs::symlink_metadata(&staging_root) {
                Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => Ok(()),
                Ok(_) => Err(ModError::InvalidArchive("invalid mod storage root".into())),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    fs::create_dir(&staging_root)?;
                    Ok(())
                }
                Err(error) => Err(ModError::Io(error)),
            })
            .await
            .map_err(|error| ModError::InvalidArchive(error.to_string()))??;
            tokio::task::spawn_blocking({
                let config = config.clone();
                let active = active.clone();
                move || {
                    commit_set(
                        &config.staged_mods_dir(&active),
                        &active,
                        expected_revision,
                        next,
                        &additions,
                        &HashMap::new(),
                    )
                }
            })
            .await
            .map_err(|error| ModError::InvalidArchive(error.to_string()))??
        };

        let after_copy = tokio::task::spawn_blocking({
            let live_path = deployment::live_path(&config);
            move || deployment::scan_live(&live_path)
        })
        .await
        .map_err(|error| ModError::InvalidArchive(error.to_string()))??;
        if after_copy.fingerprint != expected_fingerprint {
            return Err(ModError::LiveDrift);
        }
        if after_copy.archives != live.archives {
            return Err(ModError::LiveDrift);
        }
        if failures.is_empty() && live.unsupported.is_empty() {
            tokio::task::spawn_blocking({
                let config = config.clone();
                let active = active.clone();
                move || {
                    deployment::record_adopted_snapshot(
                        &config,
                        &active,
                        committed.revision,
                        applied_mods,
                    )
                }
            })
            .await
            .map_err(|error| ModError::InvalidArchive(error.to_string()))??;
        }
        Ok(AdoptionResult {
            manifest: committed,
            archive_result: ArchiveBatchResult {
                processed: live.archives.len() + live.unsupported.len(),
                imported,
                skipped,
                failures,
            },
        })
    }
}

fn inspect_live_archives(
    config: &config::Config,
    archives: &[(String, String)],
) -> Result<(Vec<InspectedLiveMod>, Vec<ArchiveFailure>), ModError> {
    let live_path = deployment::live_path(config);
    let mut inspected = Vec::new();
    let mut unsupported = Vec::new();
    let mut ids = HashSet::new();
    let mut file_names = HashSet::new();
    for (file_name, expected_hash) in archives {
        match inspect_live_archive(&live_path, file_name, expected_hash) {
            Ok(live) => {
                if !ids.insert(live.entry.mod_id.to_ascii_lowercase()) {
                    unsupported.push(ArchiveFailure {
                        file_name: file_name.clone(),
                        mod_id: Some(live.entry.mod_id),
                        reason: ArchiveFailureReason::DuplicateModId,
                    });
                } else if !file_names.insert(file_name.to_ascii_lowercase()) {
                    unsupported.push(ArchiveFailure {
                        file_name: file_name.clone(),
                        mod_id: Some(live.entry.mod_id),
                        reason: ArchiveFailureReason::DuplicateFileName,
                    });
                } else {
                    inspected.push(live);
                }
            }
            Err(error) => {
                let reason = if matches!(error, ModError::LiveDrift) {
                    ArchiveFailureReason::IntegrityMismatch
                } else if let Some(reason) = archive_failure_reason(&error) {
                    reason
                } else {
                    return Err(error);
                };
                unsupported.push(ArchiveFailure {
                    file_name: file_name.clone(),
                    mod_id: None,
                    reason,
                });
            }
        }
    }
    Ok((inspected, unsupported))
}

fn inspect_live_archive(
    live_path: &Path,
    file_name: &str,
    expected_hash: &str,
) -> Result<InspectedLiveMod, ModError> {
    validate_file_name(file_name)?;
    let source = live_path.join(file_name);
    let info = inspect_local_archive(&source)?;
    let size_bytes = fs::metadata(&source)?.len();
    let mut file = fs::File::open(&source)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let sha256 = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if sha256 != expected_hash {
        return Err(ModError::LiveDrift);
    }
    Ok(InspectedLiveMod {
        entry: ModEntry {
            mod_id: info.id.clone(),
            name: info
                .name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| info.id.clone()),
            source: "local".into(),
            mod_db_id: None,
            release_id: None,
            version: info.version,
            file_name: file_name.to_owned(),
            sha256,
            size_bytes,
            side: info.side,
            dependencies: info.dependencies,
            compatible_game_versions: Vec::new(),
            thumbnail_file_name: None,
            integrity_issue: None,
        },
        source,
    })
}
