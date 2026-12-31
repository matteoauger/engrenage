//! Version-scoped desired mod sets. Nothing in this module writes live Mods.
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use downloader::{
    GameVersion,
    mods::{ModDb, ModDbError, ModDetail, Release},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

const MAX_METADATA: u64 = 64 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
// ZIPs remain capped at 64 MiB; this bounds metadata scans without rejecting asset-heavy mods.
const MAX_ARCHIVE_ENTRIES: usize = 32_768;
mod adoption;
mod compatibility;
mod deployment;
mod import;
mod local;
mod update;
pub use adoption::{
    AdoptionChoice, AdoptionConflict, AdoptionDecision, AdoptionMod, AdoptionPreview,
    AdoptionResult,
};
pub use compatibility::{CompatibilitySnapshot, ModEvidence};
pub use deployment::{AppliedDeployment, DeploymentPreview, DeploymentStatus};
pub(crate) use deployment::{prepare_server_config, verify_launch};
pub use local::LocalModUpload;
static NEXT_JOB: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, thiserror::Error)]
pub enum ModError {
    #[error("invalid or uninstalled version")]
    InvalidVersion,
    #[error("no compatible release")]
    NoCompatibleRelease,
    #[error("mod already added")]
    AlreadyAdded,
    #[error("mod not found")]
    MissingMod,
    #[error("manifest revision changed")]
    RevisionConflict,
    #[error("source and target versions must differ")]
    SameVersion,
    #[error("source mod set is empty")]
    EmptySource,
    #[error("target mod set is not empty")]
    NonemptyTarget,
    #[error("invalid update selection")]
    InvalidSelection,
    #[error("live mods are unmanaged or have changed outside Engrenage")]
    LiveDrift,
    #[error("deployment preview is stale")]
    StalePreview,
    #[error("deployment is blocked: {0}")]
    DeploymentBlocked(String),
    #[error("invalid mod archive: {0}")]
    InvalidArchive(String),
    #[error("invalid mod upload: {0}")]
    InvalidUpload(String),
    #[error("download failed: {0}")]
    Download(String),
    #[error(transparent)]
    Remote(#[from] ModDbError),
    #[error(transparent)]
    Db(#[from] db::DbError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl ModError {
    fn job_code(&self) -> &'static str {
        match self {
            Self::RevisionConflict => "revision_conflict",
            Self::AlreadyAdded => "already_added",
            Self::NoCompatibleRelease => "no_compatible_release",
            Self::InvalidArchive(_) => "invalid_archive",
            Self::InvalidUpload(_) => "invalid_archive",
            Self::EmptySource => "empty_source",
            Self::NonemptyTarget => "nonempty_target",
            Self::InvalidVersion => "version_not_installed",
            Self::LiveDrift => "live_drift",
            Self::StalePreview => "revision_conflict",
            Self::DeploymentBlocked(_) => "deployment_blocked",
            Self::Remote(_) | Self::Download(_) => "download_failed",
            _ => "unknown",
        }
    }
}

pub(crate) fn archive_failure_reason(error: &ModError) -> Option<ArchiveFailureReason> {
    let message = match error {
        ModError::InvalidArchive(message) | ModError::InvalidUpload(message) => message.as_str(),
        ModError::AlreadyAdded => return Some(ArchiveFailureReason::AlreadyPresent),
        _ => return None,
    };
    Some(if message.starts_with("client-only archive") {
        ArchiveFailureReason::ClientOnly
    } else if message.starts_with("missing root modinfo.json") {
        ArchiveFailureReason::MissingModInfo
    } else if message.starts_with("archive too large") {
        ArchiveFailureReason::TooLarge
    } else if message.starts_with("invalid mod identifier")
        || message.starts_with("invalid mod version")
        || message.starts_with("invalid modinfo.json")
    {
        ArchiveFailureReason::InvalidMetadata
    } else {
        ArchiveFailureReason::InvalidArchive
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModEntry {
    pub mod_id: String,
    pub name: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mod_db_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_id: Option<i64>,
    pub version: String,
    pub file_name: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub side: String,
    pub dependencies: HashMap<String, String>,
    pub compatible_game_versions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_file_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integrity_issue: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub schema_version: u32,
    pub game_version: String,
    pub revision: u64,
    pub mods: Vec<ModEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<CompatibilitySnapshot>,
}

impl Manifest {
    fn empty(version: &str) -> Self {
        Self {
            schema_version: 1,
            game_version: version.to_owned(),
            revision: 0,
            mods: Vec::new(),
            check: None,
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModJob {
    pub id: String,
    pub game_version: String,
    pub state: ModJobState,
    pub bytes: u64,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive_result: Option<ArchiveBatchResult>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveBatchResult {
    pub processed: usize,
    pub imported: usize,
    pub skipped: usize,
    pub failures: Vec<ArchiveFailure>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveFailure {
    pub file_name: String,
    pub mod_id: Option<String>,
    pub reason: ArchiveFailureReason,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveFailureReason {
    InvalidArchive,
    ClientOnly,
    MissingModInfo,
    InvalidMetadata,
    DuplicateModId,
    DuplicateFileName,
    InvalidFileName,
    AlreadyPresent,
    IntegrityMismatch,
    MissingThumbnail,
    UnsupportedFile,
    TooLarge,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ModJobState {
    Queued,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateChoice {
    pub mod_id: String,
    pub release_id: i64,
}

#[derive(Clone)]
pub struct ModManager {
    config: Arc<config::ConfigStore>,
    db: Arc<db::Db>,
    remote: ModDb,
    locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    jobs: Arc<Mutex<HashMap<String, ModJob>>>,
}

impl ModManager {
    pub fn new(
        config: Arc<config::ConfigStore>,
        db: Arc<db::Db>,
        base: &str,
    ) -> Result<Self, ModError> {
        Ok(Self {
            config,
            db,
            remote: ModDb::new(base)?,
            locks: Arc::new(Mutex::new(HashMap::new())),
            jobs: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    async fn lock(&self, version: &str) -> Arc<Mutex<()>> {
        let mut locks = self.locks.lock().await;
        locks
            .entry(version.to_owned())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    async fn installed(&self, version: &str) -> Result<(), ModError> {
        let parsed = GameVersion::parse(version).ok_or(ModError::InvalidVersion)?;
        if parsed.name() != version {
            return Err(ModError::InvalidVersion);
        }
        let row = db::installations::find_installation(&self.db, version.to_owned()).await?;
        if !row.is_some_and(|row| row.state == db::installations::InstallState::Done) {
            return Err(ModError::InvalidVersion);
        }
        let folder = self.config.get().runner_folder(version);
        if !fs::symlink_metadata(folder)
            .is_ok_and(|metadata| metadata.is_dir() && !metadata.file_type().is_symlink())
        {
            return Err(ModError::InvalidVersion);
        }
        Ok(())
    }

    pub async fn list(&self, version: &str) -> Result<Manifest, ModError> {
        self.installed(version).await?;
        let lock = self.lock(version).await;
        let _guard = lock.lock().await;
        self.installed(version).await?;
        let dir = self.config.get().staged_mods_dir(version);
        tokio::task::spawn_blocking({
            let version = version.to_owned();
            move || read_manifest_for_list(&dir, &version)
        })
        .await
        .map_err(|e| ModError::InvalidArchive(e.to_string()))?
    }

    pub async fn thumbnail(
        &self,
        version: &str,
        mod_id: &str,
    ) -> Result<Option<(Vec<u8>, &'static str)>, ModError> {
        self.installed(version).await?;
        let lock = self.lock(version).await;
        let _guard = lock.lock().await;
        let dir = self.config.get().staged_mods_dir(version);
        let version = version.to_owned();
        let mod_id = mod_id.to_owned();
        tokio::task::spawn_blocking(move || {
            if !no_symlink(&dir)? {
                return Ok(None);
            }
            let manifest = read_manifest_metadata(&dir, &version)?;
            let Some(entry) = manifest
                .mods
                .iter()
                .find(|entry| entry.mod_id.eq_ignore_ascii_case(&mod_id))
            else {
                return Ok(None);
            };
            let Some(name) = &entry.thumbnail_file_name else {
                return Ok(None);
            };
            validate_mod_id(&entry.mod_id)?;
            validate_thumbnail_name(entry, name)?;
            let media_type = thumbnail_media_type(name)
                .ok_or_else(|| ModError::InvalidArchive("invalid thumbnail filename".into()))?;
            let images = dir.join("images");
            if !no_symlink(&images)? {
                return Ok(None);
            }
            let path = images.join(name);
            if !no_symlink(&path)? {
                return Ok(None);
            }
            let metadata = fs::symlink_metadata(&path)?;
            if !metadata.is_file()
                || metadata.file_type().is_symlink()
                || metadata.len() > 512 * 1024
            {
                return Err(ModError::InvalidArchive("invalid thumbnail".into()));
            }
            Ok(Some((fs::read(path)?, media_type)))
        })
        .await
        .map_err(|error| ModError::InvalidArchive(error.to_string()))?
    }

    pub async fn catalog(
        &self,
        version: &str,
        query: &str,
        compatible_only: bool,
        sort: downloader::mods::CatalogSort,
        offset: usize,
    ) -> Result<downloader::mods::CatalogPage, ModError> {
        self.installed(version).await?;
        Ok(self
            .remote
            .search(version, query, compatible_only, sort, offset)
            .await?)
    }

    pub async fn detail(&self, version: &str, id: i64) -> Result<ModDetail, ModError> {
        self.installed(version).await?;
        Ok(self.remote.detail(id).await?)
    }

    pub async fn check(&self, version: &str) -> Result<(Manifest, bool), ModError> {
        let current = self.list(version).await?;
        if current.mods.is_empty() {
            return Ok((current, false));
        }
        let mut entries = HashMap::new();
        for entry in &current.mods {
            let Some(mod_db_id) = entry.mod_db_id else {
                let issues = compatibility::issues(entry, &current);
                let status = if issues.iter().any(|issue| {
                    !matches!(
                        issue,
                        compatibility::CompatibilityIssue::UnknownConstraint { .. }
                    )
                }) {
                    compatibility::CompatibilityStatus::NeedsAttention
                } else {
                    compatibility::CompatibilityStatus::Unknown
                };
                entries.insert(
                    entry.mod_id.clone(),
                    ModEvidence {
                        status,
                        candidate: None,
                        issues,
                    },
                );
                continue;
            };
            let detail = match self.remote.detail(mod_db_id).await {
                Ok(detail) => detail,
                Err(error) => {
                    tracing::warn!(%error, version, mod_id = %entry.mod_id, "mod compatibility unavailable");
                    return self.mark_check_stale(version, current.revision).await;
                }
            };
            let evidence = compatibility::evaluate(entry, &current, &detail);
            entries.insert(entry.mod_id.clone(), evidence);
        }
        let checked_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| ModError::InvalidArchive(error.to_string()))?
            .as_secs();
        let lock = self.lock(version).await;
        let _guard = lock.lock().await;
        self.installed(version).await?;
        let dir = self.config.get().staged_mods_dir(version);
        let version = version.to_owned();
        let result = tokio::task::spawn_blocking(move || {
            let mut latest = read_manifest_for_list(&dir, &version)?;
            if latest.revision != current.revision {
                return Err(ModError::RevisionConflict);
            }
            latest.check = Some(CompatibilitySnapshot {
                checked_at,
                stale: false,
                entries,
            });
            write_check(&dir, &latest)?;
            Ok(latest)
        })
        .await
        .map_err(|error| ModError::InvalidArchive(error.to_string()))??;
        Ok((result, false))
    }

    async fn mark_check_stale(
        &self,
        version: &str,
        revision: u64,
    ) -> Result<(Manifest, bool), ModError> {
        let lock = self.lock(version).await;
        let _guard = lock.lock().await;
        self.installed(version).await?;
        let dir = self.config.get().staged_mods_dir(version);
        let version = version.to_owned();
        let manifest = tokio::task::spawn_blocking(move || {
            let mut latest = read_manifest_for_list(&dir, &version)?;
            if latest.revision != revision {
                return Err(ModError::RevisionConflict);
            }
            if let Some(check) = latest.check.as_mut() {
                check.stale = true;
                write_check(&dir, &latest)?;
            }
            Ok(latest)
        })
        .await
        .map_err(|error| ModError::InvalidArchive(error.to_string()))??;
        Ok((manifest, true))
    }

    pub async fn remove(
        &self,
        version: &str,
        mod_id: &str,
        expected: u64,
    ) -> Result<Manifest, ModError> {
        self.installed(version).await?;
        let lock = self.lock(version).await;
        let _guard = lock.lock().await;
        self.installed(version).await?;
        let dir = self.config.get().staged_mods_dir(version);
        let version = version.to_owned();
        let mod_id = mod_id.to_owned();
        tokio::task::spawn_blocking(move || {
            let mut current = read_manifest_for_list(&dir, &version)?;
            if current.revision != expected {
                return Err(ModError::RevisionConflict);
            }
            let original = current.mods.len();
            current
                .mods
                .retain(|entry| !entry.mod_id.eq_ignore_ascii_case(&mod_id));
            if current.mods.len() == original {
                return Err(ModError::MissingMod);
            }
            current.check = None;
            commit_set(
                &dir,
                &version,
                expected,
                current,
                &HashMap::new(),
                &HashMap::new(),
            )
        })
        .await
        .map_err(|error| ModError::InvalidArchive(error.to_string()))?
    }

    pub async fn job(&self, id: &str) -> Option<ModJob> {
        self.jobs.lock().await.get(id).cloned()
    }

    /// Recover staged sets and remove incomplete downloads before routes accept
    /// requests. Ordinary reads must never change transaction state.
    pub async fn recover_interrupted(&self) -> Result<u64, ModError> {
        let root = self.config.get().staging_dir();
        tokio::task::spawn_blocking(move || {
            let metadata = match fs::symlink_metadata(&root) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
                Err(error) => return Err(ModError::Io(error)),
            };
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return Err(ModError::InvalidArchive("invalid mod storage root".into()));
            }
            let mut removed = 0;
            let mut versions = HashSet::new();
            for entry in fs::read_dir(&root)? {
                let entry = entry?;
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                let metadata = fs::symlink_metadata(entry.path())?;
                if name.starts_with(".mod-")
                    && name.ends_with(".zip")
                    && metadata.is_file()
                    && !metadata.file_type().is_symlink()
                {
                    fs::remove_file(entry.path())?;
                    removed += 1;
                    continue;
                }
                let version = [".candidate", ".backup", ".journal"]
                    .iter()
                    .find_map(|suffix| name.strip_prefix('.')?.strip_suffix(suffix))
                    .unwrap_or(name);
                if GameVersion::parse(version).is_some_and(|parsed| parsed.name() == version) {
                    versions.insert(version.to_owned());
                }
            }
            for version in versions {
                recover(&root.join(version))?;
            }
            Ok(removed)
        })
        .await
        .map_err(|error| ModError::InvalidArchive(error.to_string()))?
    }

    pub async fn start_add(
        &self,
        version: String,
        mod_db_id: i64,
        release_id: i64,
        expected_revision: u64,
    ) -> Result<ModJob, ModError> {
        self.installed(&version).await?;
        let current = self.list(&version).await?;
        if current.revision != expected_revision {
            return Err(ModError::RevisionConflict);
        }
        let job = self.enqueue(&version).await;
        let id = job.id.clone();
        let service = self.clone();
        tokio::spawn(async move {
            service.set_job(&id, ModJobState::Running, None).await;
            match service
                .add(&version, mod_db_id, release_id, expected_revision, &id)
                .await
            {
                Ok(()) => service.set_job(&id, ModJobState::Done, None).await,
                Err(error) => {
                    tracing::warn!(version, job = %id, error = ?error, "mod add failed");
                    service
                        .set_job(&id, ModJobState::Failed, Some(error.job_code().to_owned()))
                        .await;
                }
            }
        });
        Ok(job)
    }

    async fn enqueue(&self, version: &str) -> ModJob {
        let id = format!(
            "mod-{}-{}",
            std::process::id(),
            NEXT_JOB.fetch_add(1, Ordering::Relaxed)
        );
        let job = ModJob {
            id: id.clone(),
            game_version: version.to_owned(),
            state: ModJobState::Queued,
            bytes: 0,
            error: None,
            archive_result: None,
        };
        let mut jobs = self.jobs.lock().await;
        if jobs.len() >= 256
            && let Some(oldest) = jobs
                .values()
                .filter(|job| matches!(job.state, ModJobState::Done | ModJobState::Failed))
                .min_by_key(|job| {
                    job.id
                        .rsplit_once('-')
                        .and_then(|(_, sequence)| sequence.parse::<u64>().ok())
                })
                .map(|job| job.id.clone())
        {
            jobs.remove(&oldest);
        }
        jobs.insert(id, job.clone());
        job
    }

    async fn set_job(&self, id: &str, state: ModJobState, error: Option<String>) {
        if let Some(job) = self.jobs.lock().await.get_mut(id) {
            job.state = state;
            job.error = error;
        }
    }

    pub(crate) async fn set_archive_result(&self, id: &str, result: ArchiveBatchResult) {
        if let Some(job) = self.jobs.lock().await.get_mut(id) {
            job.archive_result = Some(result);
        }
    }

    async fn prepare_release(
        &self,
        mod_db_id: i64,
        release_id: i64,
        archive: &Path,
        progress: impl Fn(u64) + Send,
    ) -> Result<(ModEntry, Option<downloader::mods::Thumbnail>), ModError> {
        let detail = self.remote.detail(mod_db_id).await?;
        let release = detail
            .releases
            .iter()
            .find(|release| release.release_id == release_id)
            .ok_or(ModError::NoCompatibleRelease)?;
        if detail.side.eq_ignore_ascii_case("client") {
            return Err(ModError::NoCompatibleRelease);
        }
        validate_file_name(&release.file_name)?;
        let (size, sha) = self
            .remote
            .download(release, archive, progress)
            .await
            .map_err(|error| ModError::Download(error.to_string()))?;
        let archive = archive.to_path_buf();
        let inspected_release = release.clone();
        let info =
            tokio::task::spawn_blocking(move || inspect_archive(&archive, &inspected_release))
                .await
                .map_err(|error| ModError::InvalidArchive(error.to_string()))??;
        let thumbnail = if let Some(url) = detail.thumbnail.as_deref() {
            match tokio::time::timeout(
                std::time::Duration::from_secs(6),
                self.remote.thumbnail(url),
            )
            .await
            {
                Ok(Ok(image)) => Some(image),
                Ok(Err(error)) => {
                    tracing::warn!(%error, mod_db_id, "mod thumbnail unavailable");
                    None
                }
                Err(_) => {
                    tracing::warn!(mod_db_id, "mod thumbnail timed out");
                    None
                }
            }
        } else {
            None
        };
        let thumbnail_file_name = thumbnail
            .as_ref()
            .map(|image| format!("{}.{}", info.id.to_ascii_lowercase(), image.extension));
        let entry = ModEntry {
            mod_id: info.id,
            name: detail.name,
            source: "moddb".into(),
            mod_db_id: Some(mod_db_id),
            release_id: Some(release_id),
            version: release.version.clone(),
            file_name: release.file_name.clone(),
            sha256: sha,
            size_bytes: size,
            side: info.side,
            dependencies: info.dependencies,
            compatible_game_versions: release.compatible_game_versions.clone(),
            thumbnail_file_name,
            integrity_issue: None,
        };
        Ok((entry, thumbnail))
    }

    async fn add(
        &self,
        version: &str,
        mod_db_id: i64,
        release_id: i64,
        expected_revision: u64,
        job_id: &str,
    ) -> Result<(), ModError> {
        let root = self.config.get().staging_dir();
        match fs::symlink_metadata(&root) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
            Ok(_) => return Err(ModError::InvalidArchive("invalid mod storage root".into())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => fs::create_dir(&root)?,
            Err(error) => return Err(error.into()),
        }
        let download = root.join(format!(".{job_id}.zip"));
        let service = self.clone();
        let id = job_id.to_owned();
        let result = async {
            let (entry, thumbnail) = self
                .prepare_release(mod_db_id, release_id, &download, move |bytes| {
                    if let Ok(mut jobs) = service.jobs.try_lock()
                        && let Some(job) = jobs.get_mut(&id)
                    {
                        job.bytes = bytes;
                    }
                })
                .await?;
            let lock = self.lock(version).await;
            let _guard = lock.lock().await;
            self.installed(version).await?;
            let dir = self.config.get().staged_mods_dir(version);
            let version = version.to_owned();
            tokio::task::spawn_blocking(move || {
                commit_add(
                    &dir,
                    &version,
                    expected_revision,
                    entry,
                    &download,
                    thumbnail,
                )
            })
            .await
            .map_err(|e| ModError::InvalidArchive(e.to_string()))?
        }
        .await;
        // The temporary archive is never a library item, regardless of outcome.
        if let Err(error) = fs::remove_file(root.join(format!(".{job_id}.zip")))
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "could not remove mod download");
        }
        result
    }
}

#[derive(Deserialize)]
struct ModInfo {
    #[serde(rename = "modid")]
    id: String,
    version: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    side: String,
    #[serde(default)]
    dependencies: HashMap<String, String>,
}

fn parse_mod_info(bytes: &[u8]) -> Result<ModInfo, serde_json::Error> {
    // Vintage Story accepts trailing commas in modinfo.json although strict JSON does not.
    let mut normalized = Vec::with_capacity(bytes.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut index = 0;

    while index < bytes.len() {
        let byte = bytes[index];
        if in_string {
            normalized.push(byte);
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            index += 1;
            continue;
        }

        if byte == b'"' {
            in_string = true;
            normalized.push(byte);
        } else if byte == b',' {
            let mut next = index + 1;
            while bytes.get(next).is_some_and(u8::is_ascii_whitespace) {
                next += 1;
            }
            if !matches!(bytes.get(next), Some(b'}' | b']')) {
                normalized.push(byte);
            }
        } else {
            normalized.push(byte);
        }
        index += 1;
    }

    serde_json::from_slice(&normalized)
}

fn inspect_archive(path: &Path, release: &Release) -> Result<ModInfo, ModError> {
    inspect_archive_with_release(path, Some(release))
}

fn inspect_local_archive(path: &Path) -> Result<ModInfo, ModError> {
    inspect_archive_with_release(path, None)
}

fn inspect_archive_with_release(
    path: &Path,
    release: Option<&Release>,
) -> Result<ModInfo, ModError> {
    if fs::metadata(path)?.len() > MAX_ARCHIVE_BYTES {
        return Err(ModError::InvalidArchive("archive too large".into()));
    }
    let file = fs::File::open(path)?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|e| ModError::InvalidArchive(e.to_string()))?;
    if zip.len() > MAX_ARCHIVE_ENTRIES {
        return Err(ModError::InvalidArchive("too many entries".into()));
    }
    let mut metadata = None;
    for i in 0..zip.len() {
        let item = zip
            .by_index(i)
            .map_err(|e| ModError::InvalidArchive(e.to_string()))?;
        let name = item.name();
        if item.enclosed_name().is_none()
            || name.contains('\\')
            || name.starts_with('/')
            || name.split('/').any(|part| part == ".." || part == ".")
        {
            return Err(ModError::InvalidArchive("unsafe archive path".into()));
        }
        if item
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(ModError::InvalidArchive("symlink in archive".into()));
        }
        if name.eq_ignore_ascii_case("modinfo.json") {
            if metadata.is_some() || item.size() > MAX_METADATA {
                return Err(ModError::InvalidArchive(
                    "duplicate or oversized metadata".into(),
                ));
            }
            let mut buf = Vec::new();
            item.take(MAX_METADATA + 1).read_to_end(&mut buf)?;
            if buf.len() as u64 > MAX_METADATA {
                return Err(ModError::InvalidArchive("oversized metadata".into()));
            }
            metadata =
                Some(parse_mod_info(&buf).map_err(|e| ModError::InvalidArchive(e.to_string()))?);
        }
    }
    let info =
        metadata.ok_or_else(|| ModError::InvalidArchive("missing root modinfo.json".into()))?;
    if info.side.eq_ignore_ascii_case("client") {
        return Err(ModError::InvalidArchive("client-only archive".into()));
    }
    if info.version.trim().is_empty() || info.version.len() > 128 {
        return Err(ModError::InvalidArchive("invalid mod version".into()));
    }
    if release.is_some_and(|release| info.id != release.mod_id || info.version != release.version) {
        return Err(ModError::InvalidArchive(
            "mod identity or version mismatch".into(),
        ));
    }
    validate_mod_id(&info.id)?;
    Ok(info)
}

fn validate_mod_id(id: &str) -> Result<(), ModError> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return Err(ModError::InvalidArchive("invalid mod identifier".into()));
    }
    Ok(())
}

fn validate_file_name(name: &str) -> Result<(), ModError> {
    if name.len() > 180
        || !name.to_ascii_lowercase().ends_with(".zip")
        || name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        || name == "."
        || name == ".."
    {
        return Err(ModError::InvalidArchive("invalid archive filename".into()));
    }
    Ok(())
}

fn thumbnail_media_type(name: &str) -> Option<&'static str> {
    match name.rsplit_once('.')?.1 {
        "png" => Some("image/png"),
        "jpg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

fn validate_thumbnail_name(entry: &ModEntry, name: &str) -> Result<(), ModError> {
    let stem = name.rsplit_once('.').map(|(stem, _)| stem);
    if thumbnail_media_type(name).is_none()
        || stem != Some(entry.mod_id.to_ascii_lowercase().as_str())
    {
        return Err(ModError::InvalidArchive(
            "invalid thumbnail filename".into(),
        ));
    }
    Ok(())
}

fn paths(dir: &Path) -> Result<(PathBuf, PathBuf, PathBuf), ModError> {
    let name = dir
        .file_name()
        .and_then(|part| part.to_str())
        .ok_or(ModError::InvalidVersion)?;
    let parent = dir.parent().ok_or(ModError::InvalidVersion)?;
    Ok((
        parent.join(format!(".{name}.candidate")),
        parent.join(format!(".{name}.backup")),
        parent.join(format!(".{name}.journal")),
    ))
}

fn no_symlink(path: &Path) -> Result<bool, ModError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(ModError::InvalidArchive("symlink in mod storage".into()))
        }
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn recover(dir: &Path) -> Result<(), ModError> {
    let (candidate, backup, journal) = paths(dir)?;
    if no_symlink(&backup)? {
        if no_symlink(dir)? {
            fs::remove_dir_all(&backup)?;
        } else {
            fs::rename(&backup, dir)?;
        }
    }
    if no_symlink(&candidate)? {
        fs::remove_dir_all(candidate)?;
    }
    // Older transactions wrote a journal; recovery no longer needs it.
    if no_symlink(&journal)? {
        fs::remove_file(journal)?;
    }
    Ok(())
}

fn read_manifest(dir: &Path, version: &str) -> Result<Manifest, ModError> {
    read_manifest_inner(dir, version, true)
}

fn read_manifest_for_list(dir: &Path, version: &str) -> Result<Manifest, ModError> {
    read_manifest_inner(dir, version, false)
}

fn read_manifest_metadata(dir: &Path, version: &str) -> Result<Manifest, ModError> {
    let path = dir.join("manifest.json");
    if !no_symlink(&path)? {
        return Err(ModError::InvalidArchive("missing manifest".into()));
    }
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_file() || metadata.len() > 4 * 1024 * 1024 {
        return Err(ModError::InvalidArchive("invalid manifest file".into()));
    }
    let manifest: Manifest = serde_json::from_slice(&fs::read(path)?)?;
    if manifest.schema_version != 1
        || manifest.game_version != version
        || manifest.mods.len() > 2048
    {
        return Err(ModError::InvalidArchive(
            "unexpected manifest version or size".into(),
        ));
    }
    Ok(manifest)
}

fn write_check(dir: &Path, manifest: &Manifest) -> Result<(), ModError> {
    let temporary = dir.join(".manifest-check.json");
    let result = (|| {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(&serde_json::to_vec_pretty(manifest)?)?;
        file.sync_all()?;
        fs::rename(&temporary, dir.join("manifest.json"))?;
        Ok(())
    })();
    if result.is_err()
        && let Err(error) = fs::remove_file(&temporary)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "could not remove compatibility check temporary file");
    }
    result
}

fn read_manifest_inner(dir: &Path, version: &str, strict: bool) -> Result<Manifest, ModError> {
    if !no_symlink(dir)? {
        return Ok(Manifest::empty(version));
    }
    let mods_dir = dir.join("mods");
    if !no_symlink(&mods_dir)? || !fs::symlink_metadata(&mods_dir)?.is_dir() {
        return Err(ModError::InvalidArchive("invalid mods directory".into()));
    }
    let mut manifest = read_manifest_metadata(dir, version)?;
    let mut ids = HashSet::new();
    let mut files = HashSet::new();
    let mut image_files = HashSet::new();
    let images_dir = dir.join("images");
    let has_images = no_symlink(&images_dir)?;
    if has_images && !fs::symlink_metadata(&images_dir)?.is_dir() {
        return Err(ModError::InvalidArchive("invalid images directory".into()));
    }
    for entry in &mut manifest.mods {
        entry.integrity_issue = None;
        validate_mod_id(&entry.mod_id)?;
        validate_file_name(&entry.file_name)?;
        if let Some(name) = &entry.thumbnail_file_name {
            validate_thumbnail_name(entry, name)?;
            if has_images && no_symlink(&images_dir.join(name))? {
                let metadata = fs::symlink_metadata(images_dir.join(name))?;
                if metadata.is_file() {
                    image_files.insert(name.to_ascii_lowercase());
                }
                if !metadata.is_file() || metadata.len() > 512 * 1024 {
                    entry.thumbnail_file_name = None;
                }
            } else {
                entry.thumbnail_file_name = None;
            }
        }
        if !ids.insert(entry.mod_id.to_ascii_lowercase())
            || !files.insert(entry.file_name.to_ascii_lowercase())
        {
            return Err(ModError::InvalidArchive(
                "duplicate manifest identifier or file".into(),
            ));
        }
        let archive = dir.join("mods").join(&entry.file_name);
        if !no_symlink(&archive)? {
            if strict {
                return Err(ModError::InvalidArchive("missing archive".into()));
            }
            entry.integrity_issue = Some("missing_archive".into());
            continue;
        }
        let archive_metadata = fs::symlink_metadata(&archive)?;
        if !archive_metadata.is_file() || archive_metadata.len() > 64 * 1024 * 1024 {
            if strict {
                return Err(ModError::InvalidArchive("invalid archive file".into()));
            }
            entry.integrity_issue = Some("invalid_archive".into());
            continue;
        }
        let mut file = fs::File::open(archive)?;
        let mut hash = Sha256::new();
        let mut size = 0u64;
        let mut buffer = [0u8; 8192];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            size += read as u64;
            if size > entry.size_bytes {
                if strict {
                    return Err(ModError::InvalidArchive("archive size mismatch".into()));
                }
                entry.integrity_issue = Some("invalid_archive".into());
                break;
            }
            hash.update(&buffer[..read]);
        }
        let digest: String = hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if size != entry.size_bytes || digest != entry.sha256 {
            if strict {
                return Err(ModError::InvalidArchive(
                    "archive integrity mismatch".into(),
                ));
            }
            entry.integrity_issue = Some("invalid_archive".into());
        }
    }
    for file in fs::read_dir(&mods_dir)? {
        let file = file?;
        let metadata = fs::symlink_metadata(file.path())?;
        let name = file.file_name();
        let Some(name) = name.to_str() else {
            return Err(ModError::InvalidArchive(
                "non-UTF-8 filename in mod storage".into(),
            ));
        };
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || !files.contains(&name.to_ascii_lowercase())
        {
            return Err(ModError::InvalidArchive(
                "unmanaged file in mod storage".into(),
            ));
        }
    }
    if has_images {
        for file in fs::read_dir(images_dir)? {
            let file = file?;
            let metadata = fs::symlink_metadata(file.path())?;
            let name = file.file_name();
            if !metadata.is_file()
                || metadata.file_type().is_symlink()
                || !name
                    .to_str()
                    .is_some_and(|name| image_files.contains(&name.to_ascii_lowercase()))
            {
                return Err(ModError::InvalidArchive(
                    "unmanaged file in image storage".into(),
                ));
            }
        }
    }
    Ok(manifest)
}

fn commit_add(
    dir: &Path,
    version: &str,
    expected: u64,
    entry: ModEntry,
    archive: &Path,
    thumbnail: Option<downloader::mods::Thumbnail>,
) -> Result<(), ModError> {
    let mut manifest = read_manifest(dir, version)?;
    if manifest.revision != expected {
        return Err(ModError::RevisionConflict);
    }
    if manifest
        .mods
        .iter()
        .any(|existing| existing.mod_id.eq_ignore_ascii_case(&entry.mod_id))
    {
        return Err(ModError::AlreadyAdded);
    }
    if manifest
        .mods
        .iter()
        .any(|existing| existing.file_name.eq_ignore_ascii_case(&entry.file_name))
    {
        return Err(ModError::InvalidArchive("filename collision".into()));
    }
    let file_name = entry.file_name.clone();
    let images: HashMap<_, _> = entry
        .thumbnail_file_name
        .as_ref()
        .zip(thumbnail)
        .map(|(name, image)| (name.clone(), image.bytes))
        .into_iter()
        .collect();
    manifest.mods.push(entry);
    manifest.check = None;
    commit_set(
        dir,
        version,
        expected,
        manifest,
        &HashMap::from([(file_name, archive.to_path_buf())]),
        &images,
    )?;
    Ok(())
}

fn commit_set(
    dir: &Path,
    version: &str,
    expected: u64,
    manifest: Manifest,
    additions: &HashMap<String, PathBuf>,
    images: &HashMap<String, Vec<u8>>,
) -> Result<Manifest, ModError> {
    commit_set_with_progress(dir, version, expected, manifest, additions, images, |_| {})
}

fn commit_set_with_progress(
    dir: &Path,
    version: &str,
    expected: u64,
    mut manifest: Manifest,
    additions: &HashMap<String, PathBuf>,
    images: &HashMap<String, Vec<u8>>,
    progress: impl Fn(u64),
) -> Result<Manifest, ModError> {
    let existing = read_manifest_for_list(dir, version)?;
    if existing.revision != expected {
        return Err(ModError::RevisionConflict);
    }
    let (candidate, backup, _) = paths(dir)?;
    fs::create_dir(&candidate)?;
    let result = (|| {
        let mods = candidate.join("mods");
        fs::create_dir(&mods)?;
        let image_dir = candidate.join("images");
        fs::create_dir(&image_dir)?;
        let mut copied = 0u64;
        for entry in &manifest.mods {
            validate_file_name(&entry.file_name)?;
            let source = additions
                .get(&entry.file_name)
                .cloned()
                .unwrap_or_else(|| dir.join("mods").join(&entry.file_name));
            copied += fs::copy(source, mods.join(&entry.file_name))?;
            progress(copied);
            if let Some(name) = &entry.thumbnail_file_name {
                validate_thumbnail_name(entry, name)?;
                if let Some(bytes) = images.get(name) {
                    let mut image = fs::File::create(image_dir.join(name))?;
                    image.write_all(bytes)?;
                    image.sync_all()?;
                } else {
                    fs::copy(dir.join("images").join(name), image_dir.join(name))?;
                }
            }
        }
        manifest.revision += 1;
        let mut file = fs::File::create(candidate.join("manifest.json"))?;
        file.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
        file.sync_all()?;
        // Validate the entire candidate before making it visible.
        read_manifest(&candidate, version)?;
        if no_symlink(dir)? {
            fs::rename(dir, &backup)?;
        }
        fs::rename(&candidate, dir)?;
        if no_symlink(&backup)?
            && let Err(error) = fs::remove_dir_all(&backup)
        {
            tracing::warn!(path = %backup.display(), %error, "could not remove mod transaction backup");
        }
        Ok(manifest)
    })();
    if result.is_err() {
        recover(dir)?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn archive_with_entries(count: usize) -> (tempfile::TempDir, PathBuf, Release) {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("fixture.zip");
        let file = fs::File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("modinfo.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(br#"{"modid":"fixture","version":"1.0.0","side":"both"}"#)
            .unwrap();
        for index in 1..count {
            zip.start_file(
                format!("assets/fixture/file-{index}.json"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(b"{}").unwrap();
        }
        zip.finish().unwrap();
        let release = Release {
            release_id: 1,
            mod_id: "fixture".into(),
            version: "1.0.0".into(),
            file_name: "fixture.zip".into(),
            compatible_game_versions: vec!["1.22.7".into()],
            download_url: String::new(),
        };
        (tmp, path, release)
    }

    fn write_empty_set(dir: &Path, revision: u64) {
        fs::create_dir(dir).unwrap();
        fs::create_dir(dir.join("mods")).unwrap();
        let mut manifest = Manifest::empty("1.22.7");
        manifest.revision = revision;
        fs::write(
            dir.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn modinfo_accepts_trailing_commas_in_objects_and_arrays() {
        let info = parse_mod_info(
            br#"{
                "modid": "fixture",
                "version": "1.0.0",
                "dependencies": {
                    "jaunt": "3.0.0-rc.3",
                },
                "ignored": ["one", "two",],
            }"#,
        )
        .unwrap();

        assert_eq!(info.id, "fixture");
        assert_eq!(info.dependencies["jaunt"], "3.0.0-rc.3");
    }

    #[test]
    fn modinfo_keeps_commas_inside_strings() {
        let info =
            parse_mod_info(br#"{"modid":"fixture","version":"1.0.0","name":"comma, inside"}"#)
                .unwrap();

        assert_eq!(info.name.as_deref(), Some("comma, inside"));
    }

    #[test]
    fn archive_with_more_than_512_entries_is_accepted() {
        let (_tmp, path, release) = archive_with_entries(513);
        assert!(inspect_archive(&path, &release).is_ok());
    }

    #[test]
    fn archive_with_thousands_of_entries_is_accepted() {
        let (_tmp, path, release) = archive_with_entries(4096);
        assert!(inspect_archive(&path, &release).is_ok());
    }

    #[test]
    fn archive_at_entry_limit_is_accepted() {
        let (_tmp, path, release) = archive_with_entries(MAX_ARCHIVE_ENTRIES);
        assert!(inspect_archive(&path, &release).is_ok());
    }

    #[test]
    fn archive_above_entry_limit_is_rejected() {
        let (_tmp, path, release) = archive_with_entries(MAX_ARCHIVE_ENTRIES + 1);
        assert!(matches!(
            inspect_archive(&path, &release),
            Err(ModError::InvalidArchive(message)) if message == "too many entries"
        ));
    }

    #[test]
    fn interrupted_swap_restores_old_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("1.22.7");
        write_empty_set(&dir, 1);
        let (candidate, backup, _) = paths(&dir).unwrap();
        fs::rename(&dir, &backup).unwrap();
        write_empty_set(&candidate, 2);

        recover(&dir).unwrap();
        let manifest = read_manifest(&dir, "1.22.7").unwrap();

        assert_eq!(manifest.revision, 1);
        assert!(!candidate.exists());
        assert!(!backup.exists());
    }

    #[test]
    fn interrupted_cleanup_preserves_committed_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("1.22.7");
        write_empty_set(&dir, 2);
        let (_, backup, _) = paths(&dir).unwrap();
        write_empty_set(&backup, 1);

        recover(&dir).unwrap();
        let manifest = read_manifest(&dir, "1.22.7").unwrap();

        assert_eq!(manifest.revision, 2);
        assert!(!backup.exists());
    }
}
