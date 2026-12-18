//! Searchable, file-backed Vintage Story server logs.

mod filesystem;
mod parser;
#[cfg(test)]
mod tests;
mod types;

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use db::server_logs::{self, IndexedEntry};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::Mutex;

pub use types::{LogEntry, LogFile, LogFiles, LogPage, LogSearch, LogsError};
use types::{MAX_PAGE_SIZE, validate_search};

const DEFAULT_PAGE_SIZE: usize = 25;
const READ_CHUNK_SIZE: usize = 64 * 1024;
const MAX_LINE_BYTES: usize = 1024 * 1024;
const MAX_RETURNED_LINE_BYTES: usize = 16 * 1024;
const MAX_INDEX_BYTES_PER_REFRESH: u64 = 4 * 1024 * 1024;

/// File-backed service that indexes new log bytes and searches the SQLite FTS index.
#[derive(Clone)]
pub struct Logs {
    db: db::Db,
    logs_dir: PathBuf,
    refresh_lock: Arc<Mutex<()>>,
}

impl Logs {
    /// Create a logs service rooted at the game's Logs directory.
    pub fn new(db: db::Db, logs_dir: PathBuf) -> Self {
        Self {
            db,
            logs_dir,
            refresh_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Remove expired per-run directories without indexing them. Intended for
    /// lightweight application-start and periodic housekeeping.
    /// `active_directory` is the canonical path of the run to protect, if any.
    pub async fn maintain_retention(
        &self,
        retention_months: u8,
        active_directory: Option<&Path>,
    ) -> Result<(), LogsError> {
        let _guard = self.refresh_lock.lock().await;
        self.expire_sessions(retention_months, active_directory)
            .await
    }

    /// Return the known log files and current disk usage after catching up the
    /// index. Expired per-run directories are removed before discovery.
    pub async fn files(
        &self,
        retention_months: u8,
        active_directory: Option<&Path>,
    ) -> Result<LogFiles, LogsError> {
        self.refresh(retention_months, active_directory).await?;
        self.files_without_refresh().await
    }

    /// Search indexed log entries and read the raw text for matching rows.
    pub async fn search(
        &self,
        search: LogSearch,
        retention_months: u8,
        active_directory: Option<&Path>,
    ) -> Result<LogPage, LogsError> {
        validate_search(&search)?;
        self.refresh(retention_months, active_directory).await?;

        let limit = search.limit.unwrap_or(DEFAULT_PAGE_SIZE).min(MAX_PAGE_SIZE);
        let snapshot_id = match search.snapshot_id {
            Some(snapshot_id) => snapshot_id,
            None => server_logs::latest_entry_id(&self.db).await?,
        };
        let mut rows = server_logs::search(
            &self.db,
            search.query.clone(),
            snapshot_id,
            search.level,
            search.source,
            search.from,
            search.to,
            search.before_timestamp,
            search.before_id,
            i64::try_from(limit + 1).unwrap_or(i64::MAX),
        )
        .await?;
        let has_more = rows.len() > limit;
        if has_more {
            rows.truncate(limit);
        }

        let next = if has_more { rows.last() } else { None };
        let next_timestamp = next.map(|entry| entry.timestamp.clone());
        let next_id = next.map(|entry| entry.id);

        let mut entries = Vec::with_capacity(rows.len());
        for row in rows {
            match self.read_entry(&row).await {
                Ok((raw, truncated)) => entries.push(to_entry(row, raw, truncated)),
                Err(LogsError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => {
                    server_logs::remove_file(&self.db, row.relative_path)
                        .await
                        .map_err(LogsError::from)?;
                }
                Err(err) => return Err(err),
            }
        }

        let files = self.files_without_refresh().await?;
        Ok(LogPage {
            entries,
            next_timestamp,
            next_id,
            snapshot_id,
            total_bytes: files.total_bytes,
            indexing_complete: files.indexing_complete,
        })
    }

    async fn refresh(
        &self,
        retention_months: u8,
        active_directory: Option<&Path>,
    ) -> Result<(), LogsError> {
        let _guard = self.refresh_lock.lock().await;
        tokio::fs::create_dir_all(&self.logs_dir).await?;
        self.expire_sessions(retention_months, active_directory)
            .await?;
        let mut paths = filesystem::discover_log_files(&self.logs_dir).await?;
        let current_paths = paths
            .iter()
            .map(|path| self.relative_path(path))
            .collect::<Result<HashSet<_>, _>>()?;
        for indexed in server_logs::list_files(&self.db).await? {
            if !current_paths.contains(&indexed.relative_path) {
                server_logs::remove_file(&self.db, indexed.relative_path).await?;
            }
        }
        paths.sort_by(|left, right| {
            let left_current = !left.strip_prefix(self.logs_dir.join("sessions")).is_ok();
            let right_current = !right.strip_prefix(self.logs_dir.join("sessions")).is_ok();
            right_current
                .cmp(&left_current)
                .then_with(|| right.cmp(left))
        });
        let mut remaining = MAX_INDEX_BYTES_PER_REFRESH;
        for path in paths {
            if remaining == 0 {
                break;
            }
            let indexed = self.index_file(&path, remaining).await?;
            remaining = remaining.saturating_sub(indexed);
        }
        Ok(())
    }

    async fn files_without_refresh(&self) -> Result<LogFiles, LogsError> {
        let indexed = server_logs::list_files(&self.db).await?;
        let indexed_by_path = indexed
            .into_iter()
            .map(|file| (file.relative_path, file.indexed_bytes.max(0) as u64))
            .collect::<std::collections::HashMap<_, _>>();
        let paths = filesystem::discover_log_files(&self.logs_dir).await?;
        let mut files = Vec::with_capacity(paths.len());
        let mut total_bytes = 0_u64;
        let mut indexing_complete = true;
        for path in paths {
            let relative = self.relative_path(&path)?;
            let metadata = tokio::fs::metadata(&path).await?;
            let bytes = metadata.len();
            let indexed_bytes = indexed_by_path.get(&relative).copied().unwrap_or(0);
            total_bytes = total_bytes.saturating_add(bytes);
            if filesystem::has_complete_unindexed_lines(&self.logs_dir, &path, bytes, indexed_bytes)
                .await?
            {
                indexing_complete = false;
            }
            files.push(LogFile {
                name: path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| relative.clone()),
                path: relative,
                bytes,
                indexed_bytes,
            });
        }
        Ok(LogFiles {
            files,
            sources: server_logs::list_sources(&self.db).await?,
            total_bytes,
            indexing_complete,
        })
    }

    async fn index_file(&self, path: &Path, byte_budget: u64) -> Result<u64, LogsError> {
        let canonical_root = tokio::fs::canonicalize(&self.logs_dir).await?;
        let canonical_path = tokio::fs::canonicalize(path).await?;
        if !canonical_path.starts_with(canonical_root) {
            return Err(LogsError::InvalidPath);
        }
        let metadata = tokio::fs::symlink_metadata(&canonical_path).await?;
        if !metadata.file_type().is_file() {
            return Err(LogsError::InvalidPath);
        }
        let relative_path = self.relative_path(path)?;
        let file_size = i64::try_from(metadata.len())
            .map_err(|_| LogsError::InvalidQuery("log file exceeds supported size".to_owned()))?;
        let identity = filesystem::file_identity(&metadata);
        let previous_hash = server_logs::prefix_hash(&self.db, relative_path.clone()).await?;
        let prefix_hash =
            filesystem::file_prefix_hash(&canonical_path, metadata.len(), previous_hash.as_deref())
                .await?;
        let checkpoint =
            server_logs::checkpoint(&self.db, relative_path, identity, prefix_hash, file_size)
                .await?;
        if checkpoint.indexed_bytes >= file_size {
            return Ok(0);
        }

        let fallback_timestamp = metadata
            .modified()
            .ok()
            .and_then(filesystem::system_time_seconds)
            .map(filesystem::unix_seconds_to_iso)
            .unwrap_or_else(|| "1970-01-01T00:00:00".to_owned());
        let mut file = tokio::fs::File::open(canonical_path).await?;
        file.seek(std::io::SeekFrom::Start(checkpoint.indexed_bytes as u64))
            .await?;
        let mut pending = Vec::new();
        let mut read_buf = vec![0_u8; READ_CHUNK_SIZE];
        let mut entries = Vec::new();
        let mut indexed_through = checkpoint.indexed_bytes;
        let mut line_offset = checkpoint.indexed_bytes;
        let mut bytes_read = 0_u64;

        while bytes_read < byte_budget {
            let read_limit = read_buf
                .len()
                .min(usize::try_from(byte_budget - bytes_read).unwrap_or(usize::MAX));
            let read = file.read(&mut read_buf[..read_limit]).await?;
            if read == 0 {
                break;
            }
            bytes_read = bytes_read.saturating_add(read as u64);
            pending.extend_from_slice(&read_buf[..read]);

            while let Some(newline) = pending.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = pending.drain(..=newline).collect();
                let entry = parser::parse_line(&line, line_offset, &fallback_timestamp);
                line_offset += entry.byte_length;
                indexed_through = line_offset;
                entries.push(entry);
                if entries.len() >= 500 {
                    server_logs::append_entries(
                        &self.db,
                        checkpoint.clone(),
                        indexed_through,
                        std::mem::take(&mut entries),
                    )
                    .await?;
                }
            }

            while pending.len() > MAX_LINE_BYTES {
                let chunk: Vec<u8> = pending.drain(..MAX_LINE_BYTES).collect();
                let entry = parser::parse_line(&chunk, line_offset, &fallback_timestamp);
                line_offset += entry.byte_length;
                indexed_through = line_offset;
                entries.push(entry);
            }
        }

        if !entries.is_empty() || indexed_through > checkpoint.indexed_bytes {
            server_logs::append_entries(&self.db, checkpoint, indexed_through, entries).await?;
        }
        Ok(bytes_read)
    }

    async fn read_entry(&self, entry: &IndexedEntry) -> Result<(String, bool), LogsError> {
        let relative = Path::new(&entry.relative_path);
        if relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_) | Component::CurDir))
        {
            return Err(LogsError::InvalidPath);
        }
        let path = self.logs_dir.join(relative);
        let metadata = tokio::fs::symlink_metadata(&path).await?;
        if !metadata.file_type().is_file() {
            return Err(LogsError::InvalidPath);
        }
        let canonical_root = tokio::fs::canonicalize(&self.logs_dir).await?;
        let canonical_path = tokio::fs::canonicalize(&path).await?;
        if !canonical_path.starts_with(canonical_root) {
            return Err(LogsError::InvalidPath);
        }

        let mut file = tokio::fs::File::open(canonical_path).await?;
        file.seek(std::io::SeekFrom::Start(entry.byte_offset as u64))
            .await?;
        let length = usize::try_from(entry.byte_length)
            .map_err(|_| LogsError::InvalidQuery("invalid indexed line length".to_owned()))?;
        let read_length = length.min(MAX_RETURNED_LINE_BYTES);
        let mut bytes = vec![0_u8; read_length];
        file.read_exact(&mut bytes).await?;
        Ok((
            String::from_utf8_lossy(&bytes)
                .trim_end_matches(['\r', '\n'])
                .to_owned(),
            length > MAX_RETURNED_LINE_BYTES,
        ))
    }

    fn relative_path(&self, path: &Path) -> Result<String, LogsError> {
        path.strip_prefix(&self.logs_dir)
            .map(|relative| relative.to_string_lossy().replace('\\', "/"))
            .map_err(|_| LogsError::InvalidPath)
    }

    async fn expire_sessions(
        &self,
        retention_months: u8,
        active_directory: Option<&Path>,
    ) -> Result<(), LogsError> {
        let sessions_dir = self.logs_dir.join("sessions");
        let mut read_dir = match tokio::fs::read_dir(&sessions_dir).await {
            Ok(read_dir) => read_dir,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err.into()),
        };
        let mut directories = Vec::new();
        while let Some(entry) = read_dir.next_entry().await? {
            let file_type = entry.file_type().await?;
            if file_type.is_dir() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if let Some(started_at) = filesystem::parse_run_timestamp(&name) {
                    directories.push((started_at, entry.path()));
                }
            }
        }
        let cutoff = filesystem::retention_cutoff(SystemTime::now(), retention_months);

        for (started_at, path) in directories {
            if started_at >= cutoff {
                continue;
            }
            // Launch paths are canonical; discovery may use a relative data_dir.
            if let Some(active) = active_directory
                && tokio::fs::canonicalize(&path).await? == active
            {
                continue;
            }
            let files = filesystem::discover_log_files(&path).await?;
            tokio::fs::remove_dir_all(&path).await?;
            for file in files {
                let relative = self.relative_path(&file)?;
                server_logs::remove_file(&self.db, relative).await?;
            }
        }
        Ok(())
    }
}

fn to_entry(row: IndexedEntry, raw: String, truncated: bool) -> LogEntry {
    let display_message =
        parser::parse_line(raw.as_bytes(), row.byte_offset, &row.timestamp).message;
    LogEntry {
        id: row.id,
        timestamp: row.timestamp,
        level: row.level,
        source: row.source,
        file: row.relative_path,
        message: display_message,
        raw,
        truncated,
    }
}
