//! Batch replacement preparation and one-revision commit.
use super::*;

impl ModManager {
    pub async fn start_update(
        &self,
        version: String,
        choices: Vec<UpdateChoice>,
        expected_revision: u64,
    ) -> Result<ModJob, ModError> {
        self.installed(&version).await?;
        let current = self.list(&version).await?;
        if current.revision != expected_revision {
            return Err(ModError::RevisionConflict);
        }
        if choices.is_empty() || choices.len() > current.mods.len() {
            return Err(ModError::InvalidArchive("invalid update selection".into()));
        }
        let mut unique = HashSet::new();
        for choice in &choices {
            if !unique.insert(choice.mod_id.to_ascii_lowercase())
                || !current.mods.iter().any(|entry| {
                    entry.mod_id.eq_ignore_ascii_case(&choice.mod_id)
                        && entry.release_id != choice.release_id
                })
            {
                return Err(ModError::InvalidArchive("invalid update selection".into()));
            }
        }
        let id = format!(
            "mod-{}-{}",
            std::process::id(),
            NEXT_JOB.fetch_add(1, Ordering::Relaxed)
        );
        let job = ModJob {
            id: id.clone(),
            game_version: version.clone(),
            state: "queued",
            bytes: 0,
            error: None,
        };
        self.jobs.lock().await.insert(id.clone(), job.clone());
        let service = self.clone();
        tokio::spawn(async move {
            service.set_job(&id, "running", None).await;
            match service
                .update_batch(&version, choices, expected_revision, &id)
                .await
            {
                Ok(()) => service.set_job(&id, "done", None).await,
                Err(error) => {
                    tracing::warn!(version, job = %id, %error, "mod update failed");
                    let code = match error {
                        ModError::RevisionConflict => "revision_conflict",
                        ModError::NoCompatibleRelease => "no_compatible_release",
                        ModError::InvalidArchive(_) => "invalid_archive",
                        ModError::Remote(_) | ModError::Download(_) => "download_failed",
                        _ => "internal",
                    };
                    service.set_job(&id, "failed", Some(code.to_owned())).await;
                }
            }
        });
        Ok(job)
    }

    async fn update_batch(
        &self,
        version: &str,
        choices: Vec<UpdateChoice>,
        expected: u64,
        job_id: &str,
    ) -> Result<(), ModError> {
        let manifest = self.list(version).await?;
        if manifest.revision != expected {
            return Err(ModError::RevisionConflict);
        }
        let root = self.config.get().staging_dir();
        let metadata = fs::symlink_metadata(&root)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(ModError::InvalidArchive("invalid mod storage root".into()));
        }
        let mut temporary = Vec::new();
        let result = async {
            let mut next = manifest.clone();
            let mut additions = HashMap::new();
            let mut images = HashMap::new();
            for (index, choice) in choices.iter().enumerate() {
                let old = manifest
                    .mods
                    .iter()
                    .find(|entry| entry.mod_id.eq_ignore_ascii_case(&choice.mod_id))
                    .ok_or(ModError::MissingMod)?;
                let detail = self.remote.detail(old.mod_db_id).await?;
                let release = detail
                    .releases
                    .iter()
                    .find(|release| {
                        release.release_id == choice.release_id
                            && release.mod_id.eq_ignore_ascii_case(&old.mod_id)
                            && release
                                .compatible_game_versions
                                .iter()
                                .any(|tag| tag == version)
                    })
                    .ok_or(ModError::NoCompatibleRelease)?;
                if detail.side.eq_ignore_ascii_case("client")
                    || self
                        .remote
                        .retracted(old.mod_db_id, release.release_id)
                        .await?
                {
                    return Err(ModError::NoCompatibleRelease);
                }
                validate_file_name(&release.file_name)?;
                let archive = root.join(format!(".{job_id}-{index}.zip"));
                temporary.push(archive.clone());
                let (size, sha) = self
                    .remote
                    .download(release, &archive, |_| {})
                    .await
                    .map_err(|error| ModError::Download(error.to_string()))?;
                let inspected = {
                    let archive = archive.clone();
                    let release = release.clone();
                    tokio::task::spawn_blocking(move || inspect_archive(&archive, &release))
                        .await
                        .map_err(|error| ModError::InvalidArchive(error.to_string()))??
                };
                if !inspected.id.eq_ignore_ascii_case(&old.mod_id) {
                    return Err(ModError::InvalidArchive("mod identity changed".into()));
                }
                let thumbnail = if let Some(url) = detail.thumbnail.as_deref() {
                    match tokio::time::timeout(std::time::Duration::from_secs(6), self.remote.thumbnail(url)).await {
                        Ok(Ok(image)) => Some(image),
                        Ok(Err(error)) => {
                            tracing::warn!(%error, mod_id = %old.mod_id, "mod thumbnail unavailable");
                            None
                        }
                        Err(_) => {
                            tracing::warn!(mod_id = %old.mod_id, "mod thumbnail timed out");
                            None
                        }
                    }
                } else {
                    None
                };
                let thumbnail_file_name = if let Some(image) = thumbnail {
                    let name = format!("{}.{}", old.mod_id.to_ascii_lowercase(), image.extension);
                    images.insert(name.clone(), image.bytes);
                    Some(name)
                } else {
                    old.thumbnail_file_name.clone()
                };
                let replacement = ModEntry {
                    mod_id: inspected.id,
                    name: detail.name,
                    source: "moddb".into(),
                    mod_db_id: old.mod_db_id,
                    release_id: release.release_id,
                    version: release.version.clone(),
                    file_name: release.file_name.clone(),
                    sha256: sha,
                    size_bytes: size,
                    side: inspected.side,
                    dependencies: inspected.dependencies,
                    compatible_game_versions: release.compatible_game_versions.clone(),
                    thumbnail_file_name,
                    integrity_issue: None,
                };
                let slot = next
                    .mods
                    .iter_mut()
                    .find(|entry| entry.mod_id.eq_ignore_ascii_case(&choice.mod_id))
                    .ok_or(ModError::MissingMod)?;
                *slot = replacement;
                additions.insert(release.file_name.clone(), archive);
                if let Some(job) = self.jobs.lock().await.get_mut(job_id) {
                    job.bytes += size;
                }
            }
            next.check = None;
            let lock = self.lock(version).await;
            let _guard = lock.lock().await;
            self.installed(version).await?;
            let dir = self.config.get().staged_mods_dir(version);
            let version = version.to_owned();
            tokio::task::spawn_blocking(move || {
                commit_set(&dir, &version, expected, next, &additions, &images)
            })
            .await
            .map_err(|error| ModError::InvalidArchive(error.to_string()))??;
            Ok(())
        }
        .await;
        for archive in temporary {
            if let Err(error) = fs::remove_file(archive)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(%error, "could not remove mod update download");
            }
        }
        result
    }
}
