//! Exact, transactional copies between installed version-scoped mod sets.
use super::*;
use crate::state::GameServer;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSource {
    pub version: String,
    pub revision: u64,
    pub mod_count: usize,
}

enum ImportEntryError {
    Rejected(ArchiveFailureReason),
    Fatal(ModError),
}

fn verify_import_entry(
    source_dir: &Path,
    entry: &ModEntry,
) -> Result<Option<Vec<u8>>, ImportEntryError> {
    validate_mod_id(&entry.mod_id)
        .map_err(|_| ImportEntryError::Rejected(ArchiveFailureReason::InvalidMetadata))?;
    validate_file_name(&entry.file_name)
        .map_err(|_| ImportEntryError::Rejected(ArchiveFailureReason::InvalidFileName))?;

    let mods_dir = source_dir.join("mods");
    match no_symlink(&mods_dir) {
        Ok(true) if fs::symlink_metadata(&mods_dir).is_ok_and(|metadata| metadata.is_dir()) => {}
        Ok(_) => {
            return Err(ImportEntryError::Fatal(ModError::InvalidArchive(
                "invalid source mods directory".into(),
            )));
        }
        Err(error) => return Err(ImportEntryError::Fatal(error)),
    }

    let archive = mods_dir.join(&entry.file_name);
    let metadata = match fs::symlink_metadata(&archive) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => metadata,
        Ok(_) => {
            return Err(ImportEntryError::Rejected(
                ArchiveFailureReason::InvalidArchive,
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ImportEntryError::Rejected(
                ArchiveFailureReason::IntegrityMismatch,
            ));
        }
        Err(error) => return Err(ImportEntryError::Fatal(error.into())),
    };
    if metadata.len() > MAX_ARCHIVE_BYTES {
        return Err(ImportEntryError::Rejected(ArchiveFailureReason::TooLarge));
    }
    let mut file =
        fs::File::open(&archive).map_err(|error| ImportEntryError::Fatal(error.into()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| ImportEntryError::Fatal(error.into()))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    let sha256: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if metadata.len() != entry.size_bytes || sha256 != entry.sha256 {
        return Err(ImportEntryError::Rejected(
            ArchiveFailureReason::IntegrityMismatch,
        ));
    }

    let info = inspect_local_archive(&archive).map_err(|error| {
        archive_failure_reason(&error)
            .map(ImportEntryError::Rejected)
            .unwrap_or(ImportEntryError::Fatal(error))
    })?;
    if !info.id.eq_ignore_ascii_case(&entry.mod_id) || info.version != entry.version {
        return Err(ImportEntryError::Rejected(
            ArchiveFailureReason::IntegrityMismatch,
        ));
    }

    let Some(name) = &entry.thumbnail_file_name else {
        return Ok(None);
    };
    validate_thumbnail_name(entry, name)
        .map_err(|_| ImportEntryError::Rejected(ArchiveFailureReason::MissingThumbnail))?;
    let images_dir = source_dir.join("images");
    match no_symlink(&images_dir) {
        Ok(true) if fs::symlink_metadata(&images_dir).is_ok_and(|metadata| metadata.is_dir()) => {}
        Ok(_) => {
            return Err(ImportEntryError::Rejected(
                ArchiveFailureReason::MissingThumbnail,
            ));
        }
        Err(_) => {
            return Err(ImportEntryError::Rejected(
                ArchiveFailureReason::MissingThumbnail,
            ));
        }
    }
    let thumbnail_path = images_dir.join(name);
    let thumbnail_metadata = match fs::symlink_metadata(&thumbnail_path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => metadata,
        _ => {
            return Err(ImportEntryError::Rejected(
                ArchiveFailureReason::MissingThumbnail,
            ));
        }
    };
    if thumbnail_metadata.len() > 512 * 1024 {
        return Err(ImportEntryError::Rejected(
            ArchiveFailureReason::MissingThumbnail,
        ));
    }
    fs::read(thumbnail_path)
        .map(Some)
        .map_err(|error| ImportEntryError::Fatal(error.into()))
}

impl ModManager {
    async fn import_manifest(&self, version: &str) -> Result<Manifest, ModError> {
        self.installed(version).await?;
        let dir = self.config.get().staged_mods_dir(version);
        let version = version.to_owned();
        tokio::task::spawn_blocking(move || {
            if !no_symlink(&dir)? {
                return Ok(Manifest::empty(&version));
            }
            read_manifest_metadata(&dir, &version)
        })
        .await
        .map_err(|error| ModError::InvalidArchive(error.to_string()))?
    }

    pub async fn import_sources(&self, target: &str) -> Result<Vec<ImportSource>, ModError> {
        self.installed(target).await?;
        let rows = db::installations::list_installations(&self.db).await?;
        let mut sources = Vec::new();
        for row in rows {
            if row.version == target || row.state != db::installations::InstallState::Done {
                continue;
            }
            match self.installed(&row.version).await {
                Ok(()) => {}
                Err(ModError::InvalidVersion) => continue,
                Err(error) => return Err(error),
            }
            let manifest = self.import_manifest(&row.version).await?;
            if !manifest.mods.is_empty() {
                sources.push(ImportSource {
                    version: row.version,
                    revision: manifest.revision,
                    mod_count: manifest.mods.len(),
                });
            }
        }
        Ok(sources)
    }

    pub async fn start_import(
        &self,
        server: GameServer,
        target: String,
        source: String,
        expected_source: u64,
        expected_target: u64,
    ) -> Result<ModJob, ModError> {
        if target == source {
            return Err(ModError::SameVersion);
        }
        self.installed(&source).await?;
        self.installed(&target).await?;
        let source_manifest = self.import_manifest(&source).await?;
        let target_manifest = self.list(&target).await?;
        if source_manifest.revision != expected_source
            || target_manifest.revision != expected_target
        {
            return Err(ModError::RevisionConflict);
        }
        if source_manifest.mods.is_empty() {
            return Err(ModError::EmptySource);
        }
        if !target_manifest.mods.is_empty() {
            return Err(ModError::NonemptyTarget);
        }
        let job = self.enqueue(&target).await;
        let id = job.id.clone();
        let service = self.clone();
        tokio::spawn(async move {
            service.set_job(&id, ModJobState::Running, None).await;
            match service
                .import(
                    &server,
                    &target,
                    &source,
                    expected_source,
                    expected_target,
                    &id,
                )
                .await
            {
                Ok(result) => {
                    service.set_archive_result(&id, result).await;
                    service.set_job(&id, ModJobState::Done, None).await;
                }
                Err(error) => {
                    tracing::warn!(%target, %source, job = %id, %error, "mod import failed");
                    service
                        .set_job(&id, ModJobState::Failed, Some(error.job_code().to_owned()))
                        .await;
                }
            }
        });
        Ok(job)
    }

    async fn import(
        &self,
        server: &GameServer,
        target: &str,
        source: &str,
        expected_source: u64,
        expected_target: u64,
        job_id: &str,
    ) -> Result<ArchiveBatchResult, ModError> {
        // Deletion and assignment take the version gate before touching mod
        // locks. Import takes that same gate, then both locks in sorted order.
        let _coordination = server.lock_version_state().await;
        let first = self.lock(source.min(target)).await;
        let second = self.lock(source.max(target)).await;
        let _first = first.lock().await;
        let _second = second.lock().await;
        self.installed(source).await?;
        self.installed(target).await?;

        let source_dir = self.config.get().staged_mods_dir(source);
        let target_dir = self.config.get().staged_mods_dir(target);
        let source = source.to_owned();
        let target = target.to_owned();
        let jobs = Arc::clone(&self.jobs);
        let id = job_id.to_owned();
        tokio::task::spawn_blocking(move || {
            let source_manifest = read_manifest_metadata(&source_dir, &source)?;
            let target_manifest = read_manifest(&target_dir, &target)?;
            if source_manifest.revision != expected_source
                || target_manifest.revision != expected_target
            {
                return Err(ModError::RevisionConflict);
            }
            if source_manifest.mods.is_empty() {
                return Err(ModError::EmptySource);
            }
            if !target_manifest.mods.is_empty() {
                return Err(ModError::NonemptyTarget);
            }
            let mut accepted = Vec::new();
            let mut failures = Vec::new();
            let mut images = HashMap::new();
            let mut seen_ids = HashSet::new();
            let mut seen_files = HashSet::new();
            for entry in &source_manifest.mods {
                if !seen_ids.insert(entry.mod_id.to_ascii_lowercase()) {
                    failures.push(ArchiveFailure {
                        file_name: entry.file_name.clone(),
                        mod_id: Some(entry.mod_id.clone()),
                        reason: ArchiveFailureReason::DuplicateModId,
                    });
                    continue;
                }
                if !seen_files.insert(entry.file_name.to_ascii_lowercase()) {
                    failures.push(ArchiveFailure {
                        file_name: entry.file_name.clone(),
                        mod_id: Some(entry.mod_id.clone()),
                        reason: ArchiveFailureReason::DuplicateFileName,
                    });
                    continue;
                }
                match verify_import_entry(&source_dir, entry) {
                    Ok(thumbnail) => {
                        if let (Some(name), Some(bytes)) = (&entry.thumbnail_file_name, thumbnail) {
                            images.insert(name.clone(), bytes);
                        }
                        accepted.push(entry.clone());
                    }
                    Err(ImportEntryError::Rejected(reason)) => failures.push(ArchiveFailure {
                        file_name: entry.file_name.clone(),
                        mod_id: Some(entry.mod_id.clone()),
                        reason,
                    }),
                    Err(ImportEntryError::Fatal(error)) => return Err(error),
                }
            }
            let imported = accepted.len();
            if imported > 0 {
                let additions = accepted
                    .iter()
                    .map(|entry| {
                        (
                            entry.file_name.clone(),
                            source_dir.join("mods").join(&entry.file_name),
                        )
                    })
                    .collect();
                let manifest = Manifest {
                    schema_version: 1,
                    game_version: target.clone(),
                    revision: expected_target,
                    mods: accepted,
                    check: None,
                };
                commit_set_with_progress(
                    &target_dir,
                    &target,
                    expected_target,
                    manifest,
                    &additions,
                    &images,
                    |bytes| {
                        if let Ok(mut jobs) = jobs.try_lock()
                            && let Some(job) = jobs.get_mut(&id)
                        {
                            job.bytes = bytes;
                        }
                    },
                )?;
            }
            Ok(ArchiveBatchResult {
                processed: source_manifest.mods.len(),
                imported,
                skipped: 0,
                failures,
            })
        })
        .await
        .map_err(|error| ModError::InvalidArchive(error.to_string()))?
    }

    /// Called while the runner lifecycle gate is held. Remove the mod set
    /// before deleting lifecycle rows, leaving a failed cleanup retryable.
    pub async fn remove_version_storage(&self, version: &str) -> Result<(), ModError> {
        let lock = self.lock(version).await;
        let _guard = lock.lock().await;
        let dir = self.config.get().staged_mods_dir(version);
        tokio::task::spawn_blocking(move || {
            let (candidate, backup, journal) = paths(&dir)?;
            for path in [&dir, &candidate, &backup] {
                if no_symlink(path)? {
                    fs::remove_dir_all(path)?;
                }
            }
            if no_symlink(&journal)? {
                fs::remove_file(journal)?;
            }
            Ok(())
        })
        .await
        .map_err(|error| ModError::InvalidArchive(error.to_string()))?
    }
}
