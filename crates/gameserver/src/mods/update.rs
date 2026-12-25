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
            return Err(ModError::InvalidSelection);
        }
        let mut unique = HashSet::new();
        for choice in &choices {
            if !unique.insert(choice.mod_id.to_ascii_lowercase())
                || !current.mods.iter().any(|entry| {
                    entry.mod_id.eq_ignore_ascii_case(&choice.mod_id)
                        && entry.release_id != choice.release_id
                })
            {
                return Err(ModError::InvalidSelection);
            }
        }
        let job = self.enqueue(&version).await;
        let id = job.id.clone();
        let service = self.clone();
        tokio::spawn(async move {
            service.set_job(&id, ModJobState::Running, None).await;
            match service
                .update_batch(&version, choices, expected_revision, &id)
                .await
            {
                Ok(()) => service.set_job(&id, ModJobState::Done, None).await,
                Err(error) => {
                    tracing::warn!(version, job = %id, %error, "mod update failed");
                    service
                        .set_job(&id, ModJobState::Failed, Some(error.job_code().to_owned()))
                        .await;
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
                let archive = root.join(format!(".{job_id}-{index}.zip"));
                temporary.push(archive.clone());
                let service = self.clone();
                let id = job_id.to_owned();
                let completed = self
                    .jobs
                    .lock()
                    .await
                    .get(job_id)
                    .map_or(0, |job| job.bytes);
                let (mut replacement, thumbnail) = self
                    .prepare_release(
                        version,
                        old.mod_db_id,
                        choice.release_id,
                        &archive,
                        move |bytes| {
                            if let Ok(mut jobs) = service.jobs.try_lock()
                                && let Some(job) = jobs.get_mut(&id)
                            {
                                job.bytes = completed + bytes;
                            }
                        },
                    )
                    .await?;
                if !replacement.mod_id.eq_ignore_ascii_case(&old.mod_id) {
                    return Err(ModError::InvalidArchive("mod identity changed".into()));
                }
                if let Some(image) = thumbnail {
                    if let Some(name) = &replacement.thumbnail_file_name {
                        images.insert(name.clone(), image.bytes);
                    }
                } else {
                    replacement.thumbnail_file_name = old.thumbnail_file_name.clone();
                }
                let file_name = replacement.file_name.clone();
                let slot = next
                    .mods
                    .iter_mut()
                    .find(|entry| entry.mod_id.eq_ignore_ascii_case(&choice.mod_id))
                    .ok_or(ModError::MissingMod)?;
                *slot = replacement;
                additions.insert(file_name, archive);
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
