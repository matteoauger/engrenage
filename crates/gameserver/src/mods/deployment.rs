//! Last-applied inventory and a recoverable, stopped-server Mods swap.
use super::*;
use crate::{ServerStatus, state::GameServer};
use db::server_settings;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedDeployment {
    pub schema_version: u32,
    pub game_version: String,
    pub revision: u64,
    pub mods: Vec<AppliedMod>,
    pub operation_id: String,
    pub applied_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedMod {
    pub mod_id: String,
    pub version: String,
    pub file_name: String,
    pub sha256: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentStatus {
    pub active_version: Option<String>,
    pub applied: Option<AppliedDeployment>,
    pub live_state: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentPreview {
    pub target_version: String,
    pub expected_revision: u64,
    pub token: String,
    pub added: Vec<AppliedMod>,
    pub updated: Vec<AppliedMod>,
    pub removed: Vec<AppliedMod>,
    pub blockers: Vec<String>,
    pub unknown: Vec<String>,
    pub warnings: Vec<String>,
    pub server_running: bool,
}

#[derive(Serialize, Deserialize)]
struct Journal {
    prior_version: Option<String>,
    old_snapshot: Option<AppliedDeployment>,
    had_live: bool,
}

fn applied(entry: &ModEntry) -> AppliedMod {
    AppliedMod {
        mod_id: entry.mod_id.clone(),
        version: entry.version.clone(),
        file_name: entry.file_name.clone(),
        sha256: entry.sha256.clone(),
    }
}

fn hex_digest(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn snapshot_path(config: &config::Config) -> PathBuf {
    config.data_dir.join("mod-deployment.json")
}

fn journal_path(config: &config::Config) -> PathBuf {
    config.data_dir.join(".mod-deployment-journal.json")
}

pub(super) fn live_path(config: &config::Config) -> PathBuf {
    config.server_data_dir().join("Mods")
}

pub(crate) fn prepare_server_config(config: &config::Config) -> Result<(), ModError> {
    let path = config.server_data_dir().join("serverconfig.json");
    if !no_symlink(&path)? {
        let managed_mods = std::path::absolute(config.server_data_dir().join("Mods"))?;
        let server_config = serde_json::json!({
            "ModPaths": ["Mods", managed_mods.to_string_lossy()]
        });
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        return write_json(&path, &server_config);
    }

    let mut server_config: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    let object = server_config.as_object_mut().ok_or_else(|| {
        ModError::InvalidArchive("serverconfig.json must contain a JSON object".into())
    })?;
    let mod_paths = object
        .entry("ModPaths")
        .or_insert_with(|| serde_json::json!(["Mods"]));
    let mod_paths = mod_paths.as_array_mut().ok_or_else(|| {
        ModError::InvalidArchive("serverconfig.json ModPaths must be an array".into())
    })?;

    let original_paths = mod_paths.clone();
    let managed_mods = std::path::absolute(config.server_data_dir().join("Mods"))?;
    let managed_mods_text = managed_mods.to_string_lossy().into_owned();
    let legacy_paths = [
        config.data_dir.join("server_data/Mods"),
        PathBuf::from("./data/server_data/Mods"),
    ];
    let mut updated_paths = Vec::with_capacity(mod_paths.len() + 1);
    let mut managed_path_seen = false;
    for path in mod_paths.drain(..) {
        let value = path.as_str().ok_or_else(|| {
            ModError::InvalidArchive("serverconfig.json ModPaths entries must be strings".into())
        })?;
        let is_managed = Path::new(value) == managed_mods
            || legacy_paths
                .iter()
                .any(|legacy| same_path_components(Path::new(value), legacy));
        if is_managed {
            if !managed_path_seen {
                updated_paths.push(serde_json::Value::String(managed_mods_text.clone()));
                managed_path_seen = true;
            }
        } else {
            updated_paths.push(path);
        }
    }
    if !managed_path_seen {
        let insertion = updated_paths
            .iter()
            .position(|path| path.as_str() == Some("Mods"))
            .map_or(0, |index| index + 1);
        updated_paths.insert(insertion, serde_json::Value::String(managed_mods_text));
    }

    let changed = updated_paths != original_paths;
    *mod_paths = updated_paths;
    if changed {
        write_json(&path, &server_config)?;
    }
    Ok(())
}

fn same_path_components(left: &Path, right: &Path) -> bool {
    fn relative_components(path: &Path) -> Option<Vec<std::ffi::OsString>> {
        let mut result = Vec::new();
        for component in path.components() {
            match component {
                std::path::Component::CurDir => {}
                std::path::Component::Normal(value) => result.push(value.to_os_string()),
                std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_) => return None,
            }
        }
        Some(result)
    }

    relative_components(left)
        .zip(relative_components(right))
        .is_some_and(|(left, right)| left == right)
}

fn candidate_path(config: &config::Config) -> PathBuf {
    config.server_data_dir().join(".Mods.candidate")
}

fn old_path(config: &config::Config) -> PathBuf {
    config.server_data_dir().join(".Mods.previous")
}

pub(super) fn read_snapshot(
    config: &config::Config,
) -> Result<Option<AppliedDeployment>, ModError> {
    let path = snapshot_path(config);
    if !no_symlink(&path)? {
        return Ok(None);
    }
    if fs::metadata(&path)?.len() > 2 * 1024 * 1024 {
        return Err(ModError::LiveDrift);
    }
    let snapshot: AppliedDeployment = serde_json::from_slice(&fs::read(path)?)?;
    if snapshot.schema_version != 1 {
        return Err(ModError::LiveDrift);
    }
    Ok(Some(snapshot))
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), ModError> {
    let temporary = path.with_extension("tmp");
    if no_symlink(&temporary)? {
        return Err(ModError::LiveDrift);
    }
    let mut file = fs::File::create(&temporary)?;
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    file.sync_all()?;
    fs::rename(temporary, path)?;
    if let Some(parent) = path.parent() {
        sync_directory(parent)?;
    }
    Ok(())
}

fn sync_directory(path: &Path) -> Result<(), ModError> {
    #[cfg(unix)]
    fs::File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn fingerprint(config: &config::Config) -> Result<(String, &'static str), ModError> {
    let snapshot = read_snapshot(config)?;
    let scan = scan_live(&live_path(config))?;
    let files = &scan.archives;
    let state = match &snapshot {
        _ if !scan.unsupported.is_empty() => "unsupported",
        None if files.is_empty() => "empty",
        None => "unmanaged",
        Some(applied) => {
            let mut expected: Vec<_> = applied
                .mods
                .iter()
                .map(|entry| (entry.file_name.clone(), entry.sha256.clone()))
                .collect();
            expected.sort();
            if *files == expected { "clean" } else { "drift" }
        }
    };
    let mut hash = Sha256::new();
    hash.update(scan.fingerprint.as_bytes());
    hash.update(serde_json::to_vec(&snapshot)?);
    Ok((hex_digest(&hash.finalize()), state))
}

#[derive(Debug)]
pub(super) struct LiveScan {
    pub(super) archives: Vec<(String, String)>,
    pub(super) unsupported: Vec<String>,
    pub(super) fingerprint: String,
}

pub(super) fn scan_live(live: &Path) -> Result<LiveScan, ModError> {
    let mut archives = Vec::new();
    let mut unsupported = Vec::new();
    let mut records = Vec::new();
    match fs::symlink_metadata(live) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
        Ok(metadata) if metadata.file_type().is_symlink() => {
            unsupported.push("Mods (symlink)".to_owned());
            records.push("Mods:symlink".to_owned());
        }
        Ok(metadata) if !metadata.is_dir() => {
            unsupported.push("Mods (not a directory)".to_owned());
            records.push("Mods:not-directory".to_owned());
        }
        Ok(_) => {
            let mut count = 0usize;
            for item in fs::read_dir(live)? {
                let item = item?;
                count += 1;
                if count > 2048 {
                    return Err(ModError::LiveDrift);
                }
                let name = item
                    .file_name()
                    .into_string()
                    .unwrap_or_else(|_| "<non-UTF-8 filename>".to_owned());
                let metadata = fs::symlink_metadata(item.path())?;
                let path = item.path();
                if metadata.file_type().is_symlink() {
                    unsupported.push(format!("{name} (symlink)"));
                    records.push(format!("{name}:symlink"));
                    continue;
                }
                if !metadata.is_file() {
                    unsupported.push(format!("{name} (not a regular file)"));
                    records.push(format!("{name}:not-file:{}", metadata.len()));
                    continue;
                }
                if metadata.len() > MAX_ARCHIVE_BYTES {
                    unsupported.push(format!("{name} (over 64 MiB)"));
                    records.push(format!("{name}:too-large:{}", metadata.len()));
                    continue;
                }
                let sha256 = hash_file(&path)?;
                records.push(format!("{name}:{}:{sha256}", metadata.len()));
                if !name.to_ascii_lowercase().ends_with(".zip") {
                    unsupported.push(format!("{name} (not a ZIP archive)"));
                    continue;
                }
                archives.push((name, sha256));
            }
        }
    }
    archives.sort();
    unsupported.sort();
    records.sort();
    Ok(LiveScan {
        archives,
        unsupported,
        fingerprint: hex_digest(&Sha256::digest(serde_json::to_vec(&records)?)),
    })
}

fn hash_file(path: &Path) -> Result<String, ModError> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hex_digest(&hasher.finalize()))
}

fn inventory(live: &Path) -> Result<Vec<(String, String)>, ModError> {
    let scan = scan_live(live)?;
    if !scan.unsupported.is_empty() {
        return Err(ModError::LiveDrift);
    }
    Ok(scan.archives)
}

pub(super) fn record_adopted_snapshot(
    config: &config::Config,
    game_version: &str,
    revision: u64,
    mods: Vec<AppliedMod>,
) -> Result<AppliedDeployment, ModError> {
    let snapshot = AppliedDeployment {
        schema_version: 1,
        game_version: game_version.to_owned(),
        revision,
        mods,
        operation_id: format!("adopt-{}", std::process::id()),
        applied_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| ModError::InvalidArchive(error.to_string()))?
            .as_secs(),
    };
    write_json(&snapshot_path(config), &snapshot)?;
    Ok(snapshot)
}

fn preview_token(active: &Option<String>, fingerprint: &str, manifest: &Manifest) -> String {
    let mut hash = Sha256::new();
    hash.update(active.as_deref().unwrap_or("").as_bytes());
    hash.update(fingerprint.as_bytes());
    hash.update(manifest.game_version.as_bytes());
    hash.update(manifest.revision.to_le_bytes());
    for entry in &manifest.mods {
        hash.update(entry.sha256.as_bytes());
        hash.update(entry.mod_id.as_bytes());
    }
    hex_digest(&hash.finalize())
}

fn build_preview(
    config: &config::Config,
    active: Option<String>,
    manifest: &Manifest,
    running: bool,
) -> Result<DeploymentPreview, ModError> {
    let (fingerprint, state) = fingerprint(config)?;
    let old = read_snapshot(config)?;
    let mut blockers = Vec::new();
    if matches!(state, "unmanaged" | "drift" | "unsupported") {
        blockers.push(state.to_owned());
    }
    if running {
        blockers.push("server_running".into());
    }
    let mut unknown = Vec::new();
    for entry in &manifest.mods {
        if entry.integrity_issue.is_some() {
            blockers.push(format!("integrity:{}", entry.mod_id));
        }
        let issues = compatibility::issues(entry, manifest);
        if issues.iter().any(|issue| {
            !matches!(
                issue,
                compatibility::CompatibilityIssue::UnknownConstraint { .. }
            )
        }) {
            blockers.push(format!("compatibility:{}", entry.mod_id));
        }
        if entry.compatible_game_versions.is_empty() {
            unknown.push(format!("{}:{}", entry.mod_id, entry.sha256));
        } else if !entry
            .compatible_game_versions
            .iter()
            .any(|v| v == &manifest.game_version)
        {
            blockers.push(format!("compatibility:{}", entry.mod_id));
        }
        let evidence = manifest
            .check
            .as_ref()
            .and_then(|check| check.entries.get(&entry.mod_id));
        match evidence {
            Some(evidence) => {
                if evidence.issues.iter().any(|issue| {
                    !matches!(
                        issue,
                        compatibility::CompatibilityIssue::UnknownConstraint { .. }
                    )
                }) || matches!(
                    evidence.status,
                    compatibility::CompatibilityStatus::NeedsAttention
                        | compatibility::CompatibilityStatus::UpdateRequired
                        | compatibility::CompatibilityStatus::NoCompatibleRelease
                            if !entry.compatible_game_versions.is_empty()
                ) {
                    blockers.push(format!("compatibility:{}", entry.mod_id));
                }
                if manifest.check.as_ref().is_some_and(|check| check.stale)
                    || matches!(evidence.status, compatibility::CompatibilityStatus::Unknown)
                    || issues.iter().any(|issue| {
                        matches!(
                            issue,
                            compatibility::CompatibilityIssue::UnknownConstraint { .. }
                        )
                    })
                {
                    unknown.push(format!("{}:{}", entry.mod_id, entry.sha256));
                }
            }
            _ => unknown.push(format!("{}:{}", entry.mod_id, entry.sha256)),
        }
    }
    unknown.sort();
    unknown.dedup();
    let previous = old
        .as_ref()
        .map(|snapshot| snapshot.mods.as_slice())
        .unwrap_or(&[]);
    let desired: Vec<_> = manifest.mods.iter().map(applied).collect();
    let added: Vec<_> = desired
        .iter()
        .filter(|entry| {
            !previous
                .iter()
                .any(|old| old.mod_id.eq_ignore_ascii_case(&entry.mod_id))
        })
        .cloned()
        .collect();
    let updated: Vec<_> = desired
        .iter()
        .filter(|entry| {
            previous.iter().any(|old| {
                old.mod_id.eq_ignore_ascii_case(&entry.mod_id) && old.sha256 != entry.sha256
            })
        })
        .cloned()
        .collect();
    let removed: Vec<_> = previous
        .iter()
        .filter(|old| {
            !desired
                .iter()
                .any(|entry| entry.mod_id.eq_ignore_ascii_case(&old.mod_id))
        })
        .cloned()
        .collect();
    let mut warnings = Vec::new();
    if active.as_deref() != Some(&manifest.game_version) {
        warnings.push("version_change".into());
    }
    if desired.is_empty() && !previous.is_empty() {
        warnings.push("remove_all".into());
    }
    Ok(DeploymentPreview {
        target_version: manifest.game_version.clone(),
        expected_revision: manifest.revision,
        token: preview_token(&active, &fingerprint, manifest),
        added,
        updated,
        removed,
        blockers,
        unknown,
        warnings,
        server_running: running,
    })
}

fn build_candidate(
    config: &config::Config,
    manifest: &Manifest,
    progress: impl Fn(u64),
) -> Result<(), ModError> {
    let candidate = candidate_path(config);
    if no_symlink(&candidate)? || no_symlink(&old_path(config))? {
        return Err(ModError::LiveDrift);
    }
    if !no_symlink(&config.server_data_dir())? {
        fs::create_dir(config.server_data_dir())?;
    }
    fs::create_dir(&candidate)?;
    let source = config.staged_mods_dir(&manifest.game_version).join("mods");
    let result = (|| {
        let mut copied = 0;
        for entry in &manifest.mods {
            validate_file_name(&entry.file_name)?;
            copied += fs::copy(
                source.join(&entry.file_name),
                candidate.join(&entry.file_name),
            )?;
            progress(copied);
        }
        let mut expected: Vec<_> = manifest
            .mods
            .iter()
            .map(|entry| (entry.file_name.clone(), entry.sha256.clone()))
            .collect();
        expected.sort();
        if inventory(&candidate)? != expected {
            return Err(ModError::LiveDrift);
        }
        Ok(())
    })();
    if result.is_err()
        && let Err(error) = fs::remove_dir_all(candidate)
    {
        tracing::warn!(%error, "could not remove incomplete deployment candidate");
    }
    result
}

fn swap(
    config: &config::Config,
    prior_version: Option<String>,
    manifest: &Manifest,
    operation_id: &str,
) -> Result<(), ModError> {
    let live = live_path(config);
    let old = old_path(config);
    let candidate = candidate_path(config);
    let journal = Journal {
        prior_version,
        old_snapshot: read_snapshot(config)?,
        had_live: no_symlink(&live)?,
    };
    write_json(&journal_path(config), &journal)?;
    if journal.had_live {
        fs::rename(&live, &old)?;
        sync_directory(&config.server_data_dir())?;
    }
    fs::rename(&candidate, &live)?;
    sync_directory(&config.server_data_dir())?;
    let applied = AppliedDeployment {
        schema_version: 1,
        game_version: manifest.game_version.clone(),
        revision: manifest.revision,
        mods: manifest.mods.iter().map(applied).collect(),
        operation_id: operation_id.to_owned(),
        applied_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| ModError::InvalidArchive(e.to_string()))?
            .as_secs(),
    };
    write_json(&snapshot_path(config), &applied)?;
    Ok(())
}

async fn recover_swap(config: config::Config, db: Arc<db::Db>) -> Result<(), ModError> {
    let journal_file = journal_path(&config);
    if !no_symlink(&journal_file)? {
        return Ok(());
    }
    let journal: Journal = serde_json::from_slice(&fs::read(&journal_file)?)?;
    let live = live_path(&config);
    let old = old_path(&config);
    let candidate = candidate_path(&config);
    if no_symlink(&old)? {
        if no_symlink(&live)? {
            fs::remove_dir_all(&live)?;
        }
        fs::rename(&old, &live)?;
        sync_directory(&config.server_data_dir())?;
    } else if !journal.had_live && !no_symlink(&candidate)? && no_symlink(&live)? {
        fs::remove_dir_all(&live)?;
        sync_directory(&config.server_data_dir())?;
    }
    if no_symlink(&candidate)? {
        fs::remove_dir_all(candidate)?;
    }
    let snapshot = snapshot_path(&config);
    if let Some(old_snapshot) = journal.old_snapshot {
        let temporary = snapshot.with_extension("tmp");
        if no_symlink(&temporary)? {
            fs::remove_file(temporary)?;
        }
        write_json(&snapshot, &old_snapshot)?;
    } else if no_symlink(&snapshot)? {
        fs::remove_file(snapshot)?;
    }
    server_settings::set_version(&db, journal.prior_version).await?;
    let temporary = journal_file.with_extension("tmp");
    if no_symlink(&temporary)? {
        fs::remove_file(temporary)?;
    }
    fs::remove_file(journal_file)?;
    sync_directory(&config.data_dir)?;
    Ok(())
}

impl ModManager {
    /// Recover an interrupted live swap before autostart or HTTP routes are available.
    pub async fn recover_deployment(&self) -> Result<(), ModError> {
        recover_swap(self.config.get(), Arc::clone(&self.db)).await
    }

    /// Report last applied files separately from desired staging.
    pub async fn deployment(&self, server: &GameServer) -> Result<DeploymentStatus, ModError> {
        let active = server.assigned_version().await?;
        let config = self.config.get();
        let (applied, live_state) = tokio::task::spawn_blocking(move || {
            let (_, state) = fingerprint(&config)?;
            Ok::<_, ModError>((read_snapshot(&config)?, state))
        })
        .await
        .map_err(|e| ModError::InvalidArchive(e.to_string()))??;
        Ok(DeploymentStatus {
            active_version: active,
            applied,
            live_state,
        })
    }

    /// Review the exact desired change against the live inventory.
    pub async fn preview(
        &self,
        server: &GameServer,
        version: &str,
        expected: u64,
    ) -> Result<DeploymentPreview, ModError> {
        let (manifest, _) = self.check(version).await?;
        if manifest.revision != expected {
            return Err(ModError::RevisionConflict);
        }
        let active = server.assigned_version().await?;
        let running = server.is_busy()
            || !matches!(
                server
                    .status()
                    .map_err(|_| ModError::DeploymentBlocked("server status unavailable".into()))?,
                ServerStatus::Stopped | ServerStatus::Failed { .. }
            );
        let config = self.config.get();
        tokio::task::spawn_blocking(move || build_preview(&config, active, &manifest, running))
            .await
            .map_err(|e| ModError::InvalidArchive(e.to_string()))?
    }

    /// Queue a reviewed deployment; the job continues if the HTTP caller disconnects.
    pub async fn start_apply(
        &self,
        server: &GameServer,
        version: &str,
        expected: u64,
        token: &str,
    ) -> Result<ModJob, ModError> {
        self.installed(version).await?;
        let job = self.enqueue(version).await;
        let service = self.clone();
        let server = server.clone();
        let version = version.to_owned();
        let token = token.to_owned();
        let id = job.id.clone();
        tokio::spawn(async move {
            service.set_job(&id, ModJobState::Running, None).await;
            match service
                .apply_inner(&server, &version, expected, &token, &id)
                .await
            {
                Ok(_) => service.set_job(&id, ModJobState::Done, None).await,
                Err(error) => {
                    tracing::warn!(operation = %id, %error, "mod deployment failed");
                    service
                        .set_job(&id, ModJobState::Failed, Some(error.job_code().into()))
                        .await;
                }
            }
        });
        Ok(job)
    }

    async fn apply_inner(
        &self,
        server: &GameServer,
        version: &str,
        expected: u64,
        token: &str,
        operation_id: &str,
    ) -> Result<AppliedDeployment, ModError> {
        let _ = self.check(version).await?;
        let _coordination = server.lock_version_state().await;
        let version_lock = self.lock(version).await;
        let _staging = version_lock.lock().await;
        self.installed(version).await?;
        let active = server.assigned_version().await?;
        let running = server.is_busy()
            || !matches!(
                server
                    .status()
                    .map_err(|_| ModError::DeploymentBlocked("server status unavailable".into()))?,
                ServerStatus::Stopped | ServerStatus::Failed { .. }
            );
        let config = self.config.get();
        let version_owned = version.to_owned();
        let token = token.to_owned();
        let jobs = Arc::clone(&self.jobs);
        let progress_id = operation_id.to_owned();
        let id_for_swap = operation_id.to_owned();
        let (manifest, prior) = tokio::task::spawn_blocking({
            let config = config.clone();
            let active = active.clone();
            move || {
                let manifest = read_manifest_for_list(
                    &config.staged_mods_dir(&version_owned),
                    &version_owned,
                )?;
                if manifest.revision != expected {
                    return Err(ModError::RevisionConflict);
                }
                let preview = build_preview(&config, active.clone(), &manifest, running)?;
                if preview.token != token {
                    return Err(ModError::StalePreview);
                }
                if !preview.blockers.is_empty() {
                    return Err(ModError::DeploymentBlocked(preview.blockers.join(", ")));
                }
                read_manifest(&config.staged_mods_dir(&version_owned), &version_owned)?;
                build_candidate(&config, &manifest, |bytes| {
                    if let Ok(mut jobs) = jobs.try_lock()
                        && let Some(job) = jobs.get_mut(&progress_id)
                    {
                        job.bytes = bytes;
                    }
                })?;
                Ok::<_, ModError>((manifest, active))
            }
        })
        .await
        .map_err(|e| ModError::InvalidArchive(e.to_string()))??;
        let config_for_swap = config.clone();
        let manifest_for_swap = manifest.clone();
        let swap_result = tokio::task::spawn_blocking(move || {
            swap(&config_for_swap, prior, &manifest_for_swap, &id_for_swap)
        })
        .await
        .map_err(|e| ModError::InvalidArchive(e.to_string()))?;
        if let Err(error) = swap_result {
            recover_swap(config, Arc::clone(&self.db)).await?;
            let config = self.config.get();
            if !no_symlink(&journal_path(&config))? {
                let candidate = candidate_path(&config);
                if no_symlink(&candidate)? {
                    fs::remove_dir_all(candidate)?;
                }
                let temporary = journal_path(&config).with_extension("tmp");
                if no_symlink(&temporary)? {
                    fs::remove_file(temporary)?;
                }
            }
            return Err(error);
        }
        if active.as_deref() != Some(version)
            && let Err(error) = server_settings::assign(&self.db, version.to_owned()).await
        {
            recover_swap(config, Arc::clone(&self.db)).await?;
            return Err(error.into());
        }
        let committed = read_snapshot(&config)?.ok_or(ModError::LiveDrift)?;
        fs::remove_file(journal_path(&config))?;
        sync_directory(&config.data_dir)?;
        let old = old_path(&config);
        if no_symlink(&old)?
            && let Err(error) = fs::remove_dir_all(old)
        {
            tracing::warn!(%error, "could not clean old live mods");
        }
        Ok(committed)
    }
}

/// Reject starting a selected runner against a different managed live set.
pub(crate) fn verify_launch(config: &config::Config, version: &str) -> Result<(), ModError> {
    if no_symlink(&journal_path(config))? {
        return Err(ModError::LiveDrift);
    }
    let (_, state) = fingerprint(config)?;
    let snapshot = read_snapshot(config)?;
    match (snapshot, state) {
        (Some(applied), "clean") if applied.game_version == version => Ok(()),
        (None, "empty") if !config.staged_mods_dir(version).exists() => Ok(()),
        (None, "empty") => {
            let staged = read_manifest_for_list(&config.staged_mods_dir(version), version)?;
            if staged.mods.is_empty() {
                Ok(())
            } else {
                Err(ModError::LiveDrift)
            }
        }
        // Existing unmanaged installations may keep running their own live files,
        // but cannot be modified by the deployment coordinator until adoption.
        (None, "unmanaged" | "unsupported") if !config.staged_mods_dir(version).exists() => Ok(()),
        _ => Err(ModError::LiveDrift),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(temp: &tempfile::TempDir) -> config::Config {
        config::Config {
            data_dir: temp.path().to_owned(),
            ..config::Config::default()
        }
    }

    #[test]
    fn launch_preparation_replaces_legacy_mod_path_and_keeps_custom_entries() {
        let temp = tempfile::tempdir().unwrap();
        let mut config = config(&temp);
        config.server_data_dir = Some(temp.path().join("custom-server-data"));
        let server_data = config.server_data_dir();
        fs::create_dir_all(&server_data).unwrap();
        let server_config_path = server_data.join("serverconfig.json");
        fs::write(
            &server_config_path,
            r#"{"ServerName":"keep me","ModPaths":["Mods","./data/server_data/Mods","/srv/custom/Mods"]}"#,
        )
        .unwrap();

        prepare_server_config(&config).expect("server config preparation");

        let server_config: serde_json::Value =
            serde_json::from_slice(&fs::read(server_config_path).unwrap()).unwrap();
        assert_eq!(server_config["ServerName"], "keep me");
        assert_eq!(
            server_config["ModPaths"],
            serde_json::json!([
                "Mods",
                std::path::absolute(server_data.join("Mods"))
                    .unwrap()
                    .to_string_lossy(),
                "/srv/custom/Mods"
            ])
        );
    }

    #[test]
    fn launch_preparation_adds_managed_mod_path_without_removing_custom_paths() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(&temp);
        let server_data = config.server_data_dir();
        fs::create_dir_all(&server_data).unwrap();
        let server_config_path = server_data.join("serverconfig.json");
        fs::write(
            &server_config_path,
            r#"{"ModPaths":["Mods","/srv/custom/Mods"]}"#,
        )
        .unwrap();

        prepare_server_config(&config).expect("server config preparation");

        let server_config: serde_json::Value =
            serde_json::from_slice(&fs::read(server_config_path).unwrap()).unwrap();
        assert_eq!(
            server_config["ModPaths"],
            serde_json::json!([
                "Mods",
                std::path::absolute(server_data.join("Mods"))
                    .unwrap()
                    .to_string_lossy(),
                "/srv/custom/Mods"
            ])
        );
    }

    #[test]
    fn launch_preparation_creates_config_with_absolute_managed_mod_path() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(&temp);
        let server_data = config.server_data_dir();

        prepare_server_config(&config).expect("server config preparation");

        let server_config: serde_json::Value =
            serde_json::from_slice(&fs::read(server_data.join("serverconfig.json")).unwrap())
                .unwrap();
        assert_eq!(
            server_config["ModPaths"],
            serde_json::json!([
                "Mods",
                std::path::absolute(server_data.join("Mods"))
                    .unwrap()
                    .to_string_lossy()
            ])
        );
    }

    fn fixture_entry(id: &str, data: &[u8]) -> ModEntry {
        ModEntry {
            mod_id: id.into(),
            name: id.into(),
            source: "moddb".into(),
            mod_db_id: Some(1),
            release_id: Some(1),
            version: "1.0.0".into(),
            file_name: format!("{id}.zip"),
            sha256: hex_digest(&Sha256::digest(data)),
            size_bytes: data.len() as u64,
            side: "both".into(),
            dependencies: HashMap::new(),
            compatible_game_versions: vec!["1.22.7".into()],
            thumbnail_file_name: None,
            integrity_issue: None,
        }
    }

    #[test]
    fn unmanaged_and_external_changes_are_distinct() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(&temp);
        fs::create_dir_all(live_path(&config)).unwrap();
        fs::write(live_path(&config).join("old.zip"), b"original").unwrap();
        assert_eq!(fingerprint(&config).unwrap().1, "unmanaged");
        write_json(
            &snapshot_path(&config),
            &AppliedDeployment {
                schema_version: 1,
                game_version: "1.22.7".into(),
                revision: 1,
                mods: vec![AppliedMod {
                    mod_id: "old".into(),
                    version: "1".into(),
                    file_name: "old.zip".into(),
                    sha256: hex_digest(&Sha256::digest(b"original")),
                }],
                operation_id: "test".into(),
                applied_at: 0,
            },
        )
        .unwrap();
        assert_eq!(fingerprint(&config).unwrap().1, "clean");
        fs::write(live_path(&config).join("old.zip"), b"changed").unwrap();
        assert_eq!(fingerprint(&config).unwrap().1, "drift");
    }

    #[test]
    fn candidate_contains_only_verified_desired_archives() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(&temp);
        let staged = config.staged_mods_dir("1.22.7").join("mods");
        fs::create_dir_all(&staged).unwrap();
        fs::create_dir_all(config.server_data_dir()).unwrap();
        fs::write(staged.join("new.zip"), b"new").unwrap();
        let manifest = Manifest {
            schema_version: 1,
            game_version: "1.22.7".into(),
            revision: 1,
            mods: vec![fixture_entry("new", b"new")],
            check: None,
        };
        build_candidate(&config, &manifest, |_| {}).unwrap();
        assert_eq!(inventory(&candidate_path(&config)).unwrap().len(), 1);
        fs::remove_dir_all(candidate_path(&config)).unwrap();
        fs::write(staged.join("new.zip"), b"tampered").unwrap();
        assert!(matches!(
            build_candidate(&config, &manifest, |_| {}),
            Err(ModError::LiveDrift)
        ));
        assert!(!candidate_path(&config).exists());
    }

    #[tokio::test]
    async fn interrupted_rename_restores_old_mods_and_assignment() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(&temp);
        let db = Arc::new(db::Db::open(&config.data_dir.join("test.db")).unwrap());
        server_settings::assign(&db, "1.22.8".into()).await.unwrap();
        fs::create_dir_all(live_path(&config)).unwrap();
        fs::write(live_path(&config).join("original.zip"), b"original").unwrap();
        fs::create_dir(candidate_path(&config)).unwrap();
        fs::write(candidate_path(&config).join("new.zip"), b"new").unwrap();
        write_json(
            &journal_path(&config),
            &Journal {
                prior_version: Some("1.22.7".into()),
                old_snapshot: None,
                had_live: true,
            },
        )
        .unwrap();
        fs::rename(live_path(&config), old_path(&config)).unwrap();
        fs::rename(candidate_path(&config), live_path(&config)).unwrap();

        recover_swap(config.clone(), db.clone()).await.unwrap();
        assert_eq!(
            fs::read(live_path(&config).join("original.zip")).unwrap(),
            b"original"
        );
        assert!(!live_path(&config).join("new.zip").exists());
        assert_eq!(
            server_settings::current_version(&db)
                .await
                .unwrap()
                .as_deref(),
            Some("1.22.7")
        );
        assert!(!journal_path(&config).exists());
    }

    #[test]
    fn review_reports_unknown_archive_without_blocking() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(&temp);
        let manifest = Manifest {
            schema_version: 1,
            game_version: "1.22.7".into(),
            revision: 1,
            mods: vec![fixture_entry("new", b"new")],
            check: None,
        };
        let review = build_preview(&config, Some("1.22.7".into()), &manifest, false).unwrap();
        assert_eq!(
            review.unknown,
            vec![format!("new:{}", manifest.mods[0].sha256)]
        );
        assert_eq!(review.added.len(), 1);
        assert!(review.blockers.is_empty());
    }

    #[test]
    fn missing_version_declaration_is_unknown_not_known_incompatible() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(&temp);
        let mut entry = fixture_entry("new", b"new");
        entry.compatible_game_versions.clear();
        let manifest = Manifest {
            schema_version: 1,
            game_version: "1.22.7".into(),
            revision: 1,
            mods: vec![entry],
            check: None,
        };
        let review = build_preview(&config, Some("1.22.7".into()), &manifest, false).unwrap();
        assert!(review.blockers.is_empty());
        assert_eq!(review.unknown.len(), 1);
    }

    #[test]
    fn version_change_with_existing_config_can_be_reviewed() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(&temp);
        fs::create_dir_all(config.server_data_dir()).unwrap();
        fs::write(config.server_data_dir().join("serverconfig.json"), b"{}").unwrap();
        let review = build_preview(
            &config,
            Some("1.22.8".into()),
            &Manifest::empty("1.22.7"),
            false,
        )
        .unwrap();
        assert!(review.blockers.is_empty());
        assert!(review.warnings.contains(&"version_change".into()));
    }

    #[test]
    fn removing_live_mods_with_existing_world_can_be_reviewed() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(&temp);
        fs::create_dir_all(config.server_data_dir().join("Saves")).unwrap();
        fs::create_dir(live_path(&config)).unwrap();
        fs::write(live_path(&config).join("old.zip"), b"old").unwrap();
        write_json(
            &snapshot_path(&config),
            &AppliedDeployment {
                schema_version: 1,
                game_version: "1.22.7".into(),
                revision: 1,
                mods: vec![applied(&fixture_entry("old", b"old"))],
                operation_id: "old-operation".into(),
                applied_at: 0,
            },
        )
        .unwrap();
        let review = build_preview(
            &config,
            Some("1.22.7".into()),
            &Manifest::empty("1.22.7"),
            false,
        )
        .unwrap();
        assert!(review.blockers.is_empty());
        assert_eq!(review.removed.len(), 1);
    }
}
