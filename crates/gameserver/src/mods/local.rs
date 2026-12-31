//! Local archive uploads stored in the same version-scoped manifest as catalog mods.
use super::*;
use futures_util::StreamExt;

const MAX_UPLOAD_FILES: usize = 500;
const MAX_UPLOAD_TOTAL_BYTES: u64 = 128 * 1024 * 1024;

/// One archive submitted for independent validation and staging.
pub struct LocalModUpload {
    pub bytes: Vec<u8>,
    pub file_name: String,
}

struct PreparedLocalMod {
    entry: ModEntry,
    archive: PathBuf,
}

fn prepare_local_uploads(
    uploads: Vec<LocalModUpload>,
    paths: Vec<PathBuf>,
) -> Result<(Vec<PreparedLocalMod>, Vec<ArchiveFailure>), ModError> {
    let mut prepared = Vec::new();
    let mut failures = Vec::new();

    for (upload, archive) in uploads.into_iter().zip(paths) {
        if upload.bytes.is_empty() || upload.bytes.len() as u64 > MAX_ARCHIVE_BYTES {
            failures.push(ArchiveFailure {
                file_name: upload.file_name,
                mod_id: None,
                reason: ArchiveFailureReason::TooLarge,
            });
            continue;
        }
        if validate_file_name(&upload.file_name).is_err() {
            failures.push(ArchiveFailure {
                file_name: upload.file_name,
                mod_id: None,
                reason: ArchiveFailureReason::InvalidFileName,
            });
            continue;
        }
        let info = match inspect_local_archive(&archive) {
            Ok(info) => info,
            Err(error) => {
                if let Some(reason) = archive_failure_reason(&error) {
                    failures.push(ArchiveFailure {
                        file_name: upload.file_name,
                        mod_id: None,
                        reason,
                    });
                    continue;
                }
                return Err(error);
            }
        };
        let metadata = fs::metadata(&archive)?;
        let mut file = fs::File::open(&archive)?;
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
            .collect();
        prepared.push(PreparedLocalMod {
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
                file_name: upload.file_name,
                sha256,
                size_bytes: metadata.len(),
                side: info.side,
                dependencies: info.dependencies,
                compatible_game_versions: Vec::new(),
                thumbnail_file_name: None,
                integrity_issue: None,
            },
            archive,
        });
    }

    Ok((prepared, failures))
}

impl ModManager {
    /// Queue local ZIPs for independent validation and one atomic commit of accepted archives.
    pub async fn start_uploads(
        &self,
        version: String,
        expected_revision: u64,
        uploads: Vec<LocalModUpload>,
    ) -> Result<ModJob, ModError> {
        self.installed(&version).await?;
        if uploads.is_empty() || uploads.len() > MAX_UPLOAD_FILES {
            return Err(ModError::InvalidUpload("invalid upload file count".into()));
        }
        uploads.iter().try_fold(0u64, |total, upload| {
            let size = upload.bytes.len() as u64;
            total
                .checked_add(size)
                .filter(|total| *total <= MAX_UPLOAD_TOTAL_BYTES)
                .ok_or_else(|| ModError::InvalidUpload("upload batch is too large".into()))
        })?;
        if self.list(&version).await?.revision != expected_revision {
            return Err(ModError::RevisionConflict);
        }

        let job = self.enqueue(&version).await;
        let service = self.clone();
        let version = version.clone();
        let job_id = job.id.clone();
        tokio::spawn(async move {
            service.set_job(&job_id, ModJobState::Running, None).await;
            match service
                .upload_local_batch(&version, expected_revision, &job_id, uploads)
                .await
            {
                Ok(result) => {
                    service.set_archive_result(&job_id, result).await;
                    service.set_job(&job_id, ModJobState::Done, None).await;
                }
                Err(error) => {
                    tracing::warn!(version, job = %job_id, %error, "local mod upload failed");
                    service
                        .set_job(&job_id, ModJobState::Failed, Some(error.job_code().into()))
                        .await;
                }
            }
        });
        Ok(job)
    }

    async fn upload_local_batch(
        &self,
        version: &str,
        expected_revision: u64,
        job_id: &str,
        uploads: Vec<LocalModUpload>,
    ) -> Result<ArchiveBatchResult, ModError> {
        let root = self.config.get().staging_dir();
        let upload_count = uploads.len();
        let uploaded_bytes = uploads.iter().map(|upload| upload.bytes.len() as u64).sum();
        let uploads = tokio::task::spawn_blocking({
            let storage_root = root.clone();
            let paths: Vec<_> = (0..uploads.len())
                .map(|index| root.join(format!(".{job_id}-{index}.zip")))
                .collect();
            move || {
                match fs::symlink_metadata(&storage_root) {
                    Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
                    Ok(_) => {
                        return Err(ModError::InvalidArchive("invalid mod storage root".into()));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        fs::create_dir(&storage_root)?;
                    }
                    Err(error) => return Err(error.into()),
                }
                let write_result = (|| {
                    for (upload, path) in uploads.iter().zip(&paths) {
                        let mut file = fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(path)?;
                        file.write_all(&upload.bytes)?;
                        file.sync_all()?;
                    }
                    Ok::<_, ModError>(())
                })();
                if let Err(error) = write_result {
                    for path in &paths {
                        if let Err(cleanup_error) = fs::remove_file(path)
                            && cleanup_error.kind() != std::io::ErrorKind::NotFound
                        {
                            tracing::warn!(
                                %cleanup_error,
                                "could not remove partial local upload"
                            );
                        }
                    }
                    return Err(error);
                }
                Ok::<_, ModError>(uploads)
            }
        })
        .await
        .map_err(|error| ModError::InvalidArchive(error.to_string()))??;
        if let Ok(mut jobs) = self.jobs.try_lock()
            && let Some(job) = jobs.get_mut(job_id)
        {
            job.bytes = uploaded_bytes;
        }

        let paths: Vec<_> = (0..uploads.len())
            .map(|index| root.join(format!(".{job_id}-{index}.zip")))
            .collect();
        let result = async {
            let (mut prepared, failures) =
                tokio::task::spawn_blocking(move || prepare_local_uploads(uploads, paths))
                    .await
                    .map_err(|error| ModError::InvalidArchive(error.to_string()))??;
            self.link_local_mods(version, &mut prepared).await;
            let lock = self.lock(version).await;
            let _guard = lock.lock().await;
            self.installed(version).await?;
            let dir = self.config.get().staged_mods_dir(version);
            let version = version.to_owned();
            tokio::task::spawn_blocking(move || {
                commit_local_batch(
                    &dir,
                    &version,
                    expected_revision,
                    upload_count,
                    prepared,
                    failures,
                )
            })
            .await
            .map_err(|error| ModError::InvalidArchive(error.to_string()))?
        }
        .await;

        for index in 0..upload_count {
            if let Err(error) = fs::remove_file(root.join(format!(".{job_id}-{index}.zip")))
                && error.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(%error, "could not remove local upload temporary file");
            }
        }
        result
    }

    async fn link_local_mods(&self, version: &str, prepared: &mut [PreparedLocalMod]) {
        let links = {
            let remote = self.remote.clone();
            let requests: Vec<_> = prepared
                .iter()
                .enumerate()
                .map(|(index, upload)| (index, upload.entry.mod_id.clone()))
                .collect();
            let lookups =
                futures_util::stream::iter(requests.into_iter().map(|(index, mod_id)| {
                    let remote = remote.clone();
                    async move { (index, remote.find_by_mod_id(&mod_id).await) }
                }))
                .buffer_unordered(4);
            tokio::pin!(lookups);
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
            let mut links = vec![None; prepared.len()];
            let mut failures = 0usize;
            let mut timed_out = false;
            loop {
                match tokio::time::timeout_at(deadline, lookups.next()).await {
                    Ok(Some((index, Ok(mod_db_id)))) => links[index] = mod_db_id,
                    Ok(Some((_, Err(_)))) => failures += 1,
                    Ok(None) => break,
                    Err(_) => {
                        timed_out = true;
                        break;
                    }
                }
            }
            if failures > 0 {
                tracing::warn!(
                    version,
                    failures,
                    "some uploaded mods could not be looked up in ModDB"
                );
            }
            if timed_out {
                tracing::warn!(
                    version,
                    "ModDB lookup time limit reached; remaining uploaded mods stay local"
                );
            }
            links
        };
        for (upload, mod_db_id) in prepared.iter_mut().zip(links) {
            upload.entry.mod_db_id = mod_db_id;
        }
    }
}

fn commit_local_batch(
    dir: &Path,
    version: &str,
    expected: u64,
    processed: usize,
    prepared: Vec<PreparedLocalMod>,
    mut failures: Vec<ArchiveFailure>,
) -> Result<ArchiveBatchResult, ModError> {
    let mut manifest = read_manifest(dir, version)?;
    if manifest.revision != expected {
        return Err(ModError::RevisionConflict);
    }
    let mut incoming_ids = HashSet::new();
    let mut incoming_files = HashSet::new();
    let replacements: HashMap<_, _> = manifest
        .mods
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.mod_id.to_ascii_lowercase(), index))
        .collect();
    let mut accepted = Vec::new();
    for upload in prepared {
        let entry = &upload.entry;
        let mod_id = entry.mod_id.to_ascii_lowercase();
        let file_name = entry.file_name.to_ascii_lowercase();
        let reason = if !incoming_ids.insert(mod_id.clone()) {
            Some(ArchiveFailureReason::DuplicateModId)
        } else if !incoming_files.insert(file_name) {
            Some(ArchiveFailureReason::DuplicateFileName)
        } else {
            let replacement_index = replacements.get(&mod_id).copied();
            manifest
                .mods
                .iter()
                .enumerate()
                .any(|(index, existing)| {
                    Some(index) != replacement_index
                        && existing.file_name.eq_ignore_ascii_case(&entry.file_name)
                })
                .then_some(ArchiveFailureReason::DuplicateFileName)
        };
        if let Some(reason) = reason {
            failures.push(ArchiveFailure {
                file_name: entry.file_name.clone(),
                mod_id: Some(entry.mod_id.clone()),
                reason,
            });
        } else {
            accepted.push(upload);
        }
    }

    if accepted.is_empty() {
        return Ok(ArchiveBatchResult {
            processed,
            imported: 0,
            skipped: 0,
            failures,
        });
    }

    let mut additions = HashMap::new();
    let imported = accepted.len();
    for upload in accepted {
        let replacement_index = replacements
            .get(&upload.entry.mod_id.to_ascii_lowercase())
            .copied();
        if let Some(index) = replacement_index {
            manifest.mods[index] = upload.entry.clone();
        } else {
            manifest.mods.push(upload.entry.clone());
        }
        additions.insert(upload.entry.file_name.clone(), upload.archive);
    }
    manifest.check = None;
    commit_set(
        dir,
        version,
        expected,
        manifest,
        &additions,
        &HashMap::new(),
    )?;
    Ok(ArchiveBatchResult {
        processed,
        imported,
        skipped: 0,
        failures,
    })
}
