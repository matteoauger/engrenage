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
    mods::{CatalogItem, ModDb, ModDbError, ModDetail, Release},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

const MAX_METADATA: u64 = 64 * 1024;
static NEXT_JOB: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, thiserror::Error)]
pub enum ModError {
    #[error("invalid or uninstalled version")]
    InvalidVersion,
    #[error("no compatible release")]
    NoCompatibleRelease,
    #[error("mod already added")]
    AlreadyAdded,
    #[error("manifest revision changed")]
    RevisionConflict,
    #[error("invalid mod archive: {0}")]
    InvalidArchive(String),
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModEntry {
    pub mod_id: String,
    pub name: String,
    pub source: String,
    pub mod_db_id: i64,
    pub release_id: i64,
    pub version: String,
    pub file_name: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub side: String,
    pub dependencies: HashMap<String, String>,
    pub compatible_game_versions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub schema_version: u32,
    pub game_version: String,
    pub revision: u64,
    pub mods: Vec<ModEntry>,
}

impl Manifest {
    fn empty(version: &str) -> Self {
        Self {
            schema_version: 1,
            game_version: version.to_owned(),
            revision: 0,
            mods: Vec::new(),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModJob {
    pub id: String,
    pub game_version: String,
    pub state: &'static str,
    pub bytes: u64,
    pub error: Option<String>,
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
        let dir = self.config.get().staged_mods_dir(version);
        tokio::task::spawn_blocking({
            let version = version.to_owned();
            move || read_manifest(&dir, &version)
        })
        .await
        .map_err(|e| ModError::InvalidArchive(e.to_string()))?
    }

    pub async fn catalog(
        &self,
        version: &str,
        query: &str,
        compatible_only: bool,
    ) -> Result<(bool, Vec<CatalogItem>), ModError> {
        self.installed(version).await?;
        Ok(self.remote.search(version, query, compatible_only).await?)
    }

    pub async fn detail(&self, version: &str, id: i64) -> Result<ModDetail, ModError> {
        self.installed(version).await?;
        Ok(self.remote.detail(id).await?)
    }

    pub async fn job(&self, id: &str) -> Option<ModJob> {
        self.jobs.lock().await.get(id).cloned()
    }

    /// Remove incomplete downloads left by process termination before routes
    /// accept requests. Only private, manager-generated filenames are eligible.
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
            for entry in fs::read_dir(root)? {
                let entry = entry?;
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                if !name.starts_with(".mod-") || !name.ends_with(".zip") {
                    continue;
                }
                let metadata = fs::symlink_metadata(entry.path())?;
                if metadata.is_file() && !metadata.file_type().is_symlink() {
                    fs::remove_file(entry.path())?;
                    removed += 1;
                }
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
                .add(&version, mod_db_id, release_id, expected_revision, &id)
                .await
            {
                Ok(()) => service.set_job(&id, "done", None).await,
                Err(error) => {
                    tracing::warn!(version, job = %id, error = ?error, "mod add failed");
                    let code = match error {
                        ModError::RevisionConflict => "revision_conflict",
                        ModError::AlreadyAdded => "already_added",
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

    async fn set_job(&self, id: &str, state: &'static str, error: Option<String>) {
        if let Some(job) = self.jobs.lock().await.get_mut(id) {
            job.state = state;
            job.error = error;
        }
    }

    async fn add(
        &self,
        version: &str,
        mod_db_id: i64,
        release_id: i64,
        expected_revision: u64,
        job_id: &str,
    ) -> Result<(), ModError> {
        let detail = self.remote.detail(mod_db_id).await?;
        let release = detail
            .releases
            .iter()
            .find(|release| {
                release.release_id == release_id
                    && release
                        .compatible_game_versions
                        .iter()
                        .any(|tag| tag == version)
            })
            .ok_or(ModError::NoCompatibleRelease)?;
        if detail.side.eq_ignore_ascii_case("client") {
            return Err(ModError::InvalidArchive("client-only mod".into()));
        }
        validate_file_name(&release.file_name)?;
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
            let (size, sha) = self
                .remote
                .download(release, &download, move |bytes| {
                    if let Ok(mut jobs) = service.jobs.try_lock()
                        && let Some(job) = jobs.get_mut(&id)
                    {
                        job.bytes = bytes;
                    }
                })
                .await
                .map_err(|e| ModError::Download(e.to_string()))?;
            let downloaded = download.clone();
            let inspected_release = release.clone();
            let mod_id = tokio::task::spawn_blocking(move || {
                inspect_archive(&downloaded, &inspected_release)
            })
            .await
            .map_err(|e| ModError::InvalidArchive(e.to_string()))??;
            let entry = ModEntry {
                mod_id: mod_id.id,
                name: detail.name,
                source: "moddb".into(),
                mod_db_id,
                release_id,
                version: release.version.clone(),
                file_name: release.file_name.clone(),
                sha256: sha,
                size_bytes: size,
                side: mod_id.side,
                dependencies: mod_id.dependencies,
                compatible_game_versions: release.compatible_game_versions.clone(),
            };
            let lock = self.lock(version).await;
            let _guard = lock.lock().await;
            self.installed(version).await?;
            let dir = self.config.get().staged_mods_dir(version);
            let version = version.to_owned();
            tokio::task::spawn_blocking(move || {
                commit_add(&dir, &version, expected_revision, entry, &download)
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
    side: String,
    #[serde(default)]
    dependencies: HashMap<String, String>,
}

fn inspect_archive(path: &Path, release: &Release) -> Result<ModInfo, ModError> {
    let file = fs::File::open(path)?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|e| ModError::InvalidArchive(e.to_string()))?;
    if zip.len() > 512 {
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
            metadata = Some(
                serde_json::from_slice::<ModInfo>(&buf)
                    .map_err(|e| ModError::InvalidArchive(e.to_string()))?,
            );
        }
    }
    let info =
        metadata.ok_or_else(|| ModError::InvalidArchive("missing root modinfo.json".into()))?;
    if info.id != release.mod_id
        || info.version != release.version
        || info.side.eq_ignore_ascii_case("client")
    {
        return Err(ModError::InvalidArchive(
            "mod identity, version or side mismatch".into(),
        ));
    }
    if info.id.is_empty()
        || info.id.len() > 128
        || !info
            .id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return Err(ModError::InvalidArchive("invalid mod identifier".into()));
    }
    Ok(info)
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
    if no_symlink(&journal)? {
        fs::remove_file(journal)?;
    }
    Ok(())
}

fn read_manifest(dir: &Path, version: &str) -> Result<Manifest, ModError> {
    recover(dir)?;
    if !no_symlink(dir)? {
        return Ok(Manifest::empty(version));
    }
    let path = dir.join("manifest.json");
    if !no_symlink(&path)? {
        return Err(ModError::InvalidArchive("missing manifest".into()));
    }
    let manifest_metadata = fs::symlink_metadata(&path)?;
    if !manifest_metadata.is_file() || manifest_metadata.len() > 4 * 1024 * 1024 {
        return Err(ModError::InvalidArchive("invalid manifest file".into()));
    }
    let mods_dir = dir.join("mods");
    if !no_symlink(&mods_dir)? || !fs::symlink_metadata(&mods_dir)?.is_dir() {
        return Err(ModError::InvalidArchive("invalid mods directory".into()));
    }
    let manifest: Manifest = serde_json::from_slice(&fs::read(path)?)?;
    if manifest.mods.len() > 2048 {
        return Err(ModError::InvalidArchive("too many manifest entries".into()));
    }
    if manifest.schema_version != 1 || manifest.game_version != version {
        return Err(ModError::InvalidArchive(
            "unexpected manifest version".into(),
        ));
    }
    let mut ids = HashSet::new();
    let mut files = HashSet::new();
    for entry in &manifest.mods {
        validate_file_name(&entry.file_name)?;
        if !ids.insert(entry.mod_id.to_ascii_lowercase())
            || !files.insert(entry.file_name.to_ascii_lowercase())
        {
            return Err(ModError::InvalidArchive(
                "duplicate manifest identifier or file".into(),
            ));
        }
        let archive = dir.join("mods").join(&entry.file_name);
        if !no_symlink(&archive)? {
            return Err(ModError::InvalidArchive("missing archive".into()));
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
                return Err(ModError::InvalidArchive("archive size mismatch".into()));
            }
            hash.update(&buffer[..read]);
        }
        let digest: String = hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if size != entry.size_bytes || digest != entry.sha256 {
            return Err(ModError::InvalidArchive(
                "archive integrity mismatch".into(),
            ));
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
    Ok(manifest)
}

fn commit_add(
    dir: &Path,
    version: &str,
    expected: u64,
    entry: ModEntry,
    archive: &Path,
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
    let (candidate, backup, journal) = paths(dir)?;
    fs::create_dir(&candidate)?;
    let result = (|| {
        let mods = candidate.join("mods");
        fs::create_dir(&mods)?;
        for existing in &manifest.mods {
            fs::copy(
                dir.join("mods").join(&existing.file_name),
                mods.join(&existing.file_name),
            )?;
        }
        fs::copy(archive, mods.join(&entry.file_name))?;
        manifest.mods.push(entry);
        manifest.revision += 1;
        let mut file = fs::File::create(candidate.join("manifest.json"))?;
        file.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
        file.sync_all()?;
        // Validate the entire candidate before making it visible.
        read_manifest(&candidate, version)?;
        let mut journal_file = fs::File::create(&journal)?;
        journal_file.write_all(b"swap pending")?;
        journal_file.sync_all()?;
        if no_symlink(dir)? {
            fs::rename(dir, &backup)?;
        }
        fs::rename(&candidate, dir)?;
        if no_symlink(&backup)?
            && let Err(error) = fs::remove_dir_all(&backup)
        {
            tracing::warn!(path = %backup.display(), %error, "could not remove mod transaction backup");
        }
        if let Err(error) = fs::remove_file(&journal)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(path = %journal.display(), %error, "could not remove mod transaction journal");
        }
        Ok(())
    })();
    if result.is_err() {
        recover(dir)?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_swap_restores_old_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("1.22.7");
        fs::create_dir(&dir).unwrap();
        let (_, backup, _) = paths(&dir).unwrap();
        fs::rename(&dir, &backup).unwrap();
        let manifest = read_manifest(&dir, "1.22.7");
        assert!(manifest.is_err()); // restored directory still needs a manifest
        assert!(dir.is_dir());
    }
}
