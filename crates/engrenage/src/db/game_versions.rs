//! Game version + download table repositories: the only modules containing
//! SQL for the version domain (see `db/mod.rs` for the layout rules).

use anyhow::Result;
use rusqlite::params;

use crate::db::{Db, unix_now};

/// A known game version (feed or manually requested).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameVersionRow {
    pub name: String,
    /// `stable` | `pre` | `unstable`
    pub channel: String,
    /// `feed` | `manual`
    pub source: String,
    pub discovered_at: i64,
}

impl GameVersionRow {
    fn from_row(row: &rusqlite::Row) -> rusqlite::Result<Self> {
        Ok(Self {
            name: row.get(0)?,
            channel: row.get(1)?,
            source: row.get(2)?,
            discovered_at: row.get(3)?,
        })
    }
}

/// A download's lifecycle row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRow {
    pub version: String,
    /// `queued` | `running` | `done` | `failed`
    pub state: String,
    pub bytes: Option<i64>,
    pub sha256: Option<String>,
    pub error: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

impl DownloadRow {
    fn from_row(row: &rusqlite::Row) -> rusqlite::Result<Self> {
        Ok(Self {
            version: row.get(0)?,
            state: row.get(1)?,
            bytes: row.get(2)?,
            sha256: row.get(3)?,
            error: row.get(4)?,
            started_at: row.get(5)?,
            finished_at: row.get(6)?,
        })
    }
}

/// Insert or update a version row. `discovered_at` is only set on first
/// insert; refreshes keep the original discovery time.
pub async fn upsert_version(db: &Db, name: String, channel: String, source: String) -> Result<()> {
    let discovered_at = unix_now();
    db.with_conn(move |conn| {
        conn.execute(
            "INSERT INTO game_versions (name, channel, source, discovered_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(name) DO UPDATE SET
                channel = excluded.channel,
                source = excluded.source",
            params![name, channel, source, discovered_at],
        )?;
        Ok(())
    })
    .await
}

/// Insert a version row only if it does not exist yet (manual requests
/// must not overwrite the source of a known version).
pub async fn insert_version_if_absent(
    db: &Db,
    name: String,
    channel: String,
    source: String,
) -> Result<()> {
    let discovered_at = unix_now();
    db.with_conn(move |conn| {
        conn.execute(
            "INSERT OR IGNORE INTO game_versions (name, channel, source, discovered_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![name, channel, source, discovered_at],
        )?;
        Ok(())
    })
    .await
}

pub async fn list_versions(db: &Db) -> Result<Vec<GameVersionRow>> {
    db.with_conn(|conn| {
        let mut stmt =
            conn.prepare("SELECT name, channel, source, discovered_at FROM game_versions")?;
        let rows = stmt
            .query_map([], GameVersionRow::from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
    .await
}

/// One known version row, `None` when the name is unknown.
pub async fn find_version(db: &Db, name: String) -> Result<Option<GameVersionRow>> {
    db.with_conn(move |conn| {
        let row = conn.query_row(
            "SELECT name, channel, source, discovered_at FROM game_versions WHERE name = ?1",
            [&name],
            GameVersionRow::from_row,
        );
        Ok(match row {
            Ok(row) => Some(row),
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(e) => return Err(e.into()),
        })
    })
    .await
}

/// Atomically claim the download slot for `version`. Returns `true` when
/// the caller owns it; `false` when a download is already queued/running
/// (or done and still present on disk, when `reacquire` is `false`).
///
/// The whole decision runs while the connection mutex is held, so two
/// concurrent requests cannot both claim the slot.
pub async fn acquire_download(db: &Db, version: String, reacquire: bool) -> Result<bool> {
    let now = unix_now();
    db.with_conn(move |conn| {
        let existing: Option<String> = conn
            .query_row(
                "SELECT state FROM downloads WHERE version = ?1",
                [&version],
                |row| row.get(0),
            )
            .ok();

        let claimable = match existing.as_deref() {
            None => true,
            Some("failed") => true,
            Some("done") => reacquire,
            Some("queued") | Some("running") => false,
            Some(other) => anyhow::bail!("unknown download state '{other}'"),
        };

        if !claimable {
            return Ok(false);
        }

        match existing {
            Some(_) => {
                conn.execute(
                    "UPDATE downloads SET state = 'queued', bytes = NULL, sha256 = NULL,
                     error = NULL, started_at = ?2, finished_at = NULL
                     WHERE version = ?1",
                    params![version, now],
                )?;
            }
            None => {
                conn.execute(
                    "INSERT INTO downloads (version, state, started_at) VALUES (?1, 'queued', ?2)",
                    params![version, now],
                )?;
            }
        }
        Ok(true)
    })
    .await
}

pub async fn mark_running(db: &Db, version: String) -> Result<()> {
    let now = unix_now();
    db.with_conn(move |conn| {
        conn.execute(
            "UPDATE downloads SET state = 'running', started_at = ?2 WHERE version = ?1",
            params![version, now],
        )?;
        Ok(())
    })
    .await
}

/// Record download progress. Throttled by the caller; failures are logged,
/// never fatal (progress is an observation, like audit).
pub async fn set_progress(db: &Db, version: String, bytes: i64) {
    let result = db
        .with_conn(move |conn| {
            conn.execute(
                "UPDATE downloads SET bytes = ?2 WHERE version = ?1",
                params![version, bytes],
            )?;
            Ok(())
        })
        .await;
    if let Err(err) = result {
        tracing::warn!(error = ?err, "could not record download progress");
    }
}

pub async fn mark_done(db: &Db, version: String, bytes: i64, sha256: String) -> Result<()> {
    let now = unix_now();
    db.with_conn(move |conn| {
        conn.execute(
            "UPDATE downloads SET state = 'done', bytes = ?2, sha256 = ?3,
             error = NULL, finished_at = ?4 WHERE version = ?1",
            params![version, bytes, sha256, now],
        )?;
        Ok(())
    })
    .await
}

pub async fn mark_failed(db: &Db, version: String, error: String) -> Result<()> {
    let now = unix_now();
    db.with_conn(move |conn| {
        conn.execute(
            "UPDATE downloads SET state = 'failed', error = ?2, finished_at = ?3
             WHERE version = ?1",
            params![version, error, now],
        )?;
        Ok(())
    })
    .await
}

pub async fn find_download(db: &Db, version: String) -> Result<Option<DownloadRow>> {
    db.with_conn(move |conn| {
        let row = conn.query_row(
            "SELECT version, state, bytes, sha256, error, started_at, finished_at
             FROM downloads WHERE version = ?1",
            [&version],
            DownloadRow::from_row,
        );
        Ok(match row {
            Ok(row) => Some(row),
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(e) => return Err(e.into()),
        })
    })
    .await
}

/// Remove a download's lifecycle row entirely: the version reads as "not
/// downloaded" again afterwards. Used by tarball cleanup.
pub async fn delete_download(db: &Db, version: String) -> Result<()> {
    db.with_conn(move |conn| {
        conn.execute("DELETE FROM downloads WHERE version = ?1", [&version])?;
        Ok(())
    })
    .await
}

pub async fn list_downloads(db: &Db) -> Result<Vec<DownloadRow>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT version, state, bytes, sha256, error, started_at, finished_at FROM downloads",
        )?;
        let rows = stmt
            .query_map([], DownloadRow::from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
    .await
}

/// At boot, queued/running rows can only be leftovers from a previous
/// process (downloads live in background tasks): mark them failed so the
/// slot becomes claimable again.
pub async fn reset_stale(db: &Db) -> Result<u64> {
    let now = unix_now();
    db.with_conn(move |conn| {
        let changed = conn.execute(
            "UPDATE downloads SET state = 'failed', error = 'interrupted by restart',
             finished_at = ?1 WHERE state IN ('queued', 'running')",
            [now],
        )?;
        Ok(changed as u64)
    })
    .await
}
