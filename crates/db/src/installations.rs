//! Installation table repository: tracks the extraction of a downloaded
//! server tarball into its runner folder (the only module containing SQL
//! for the installation domain — see `db/mod.rs` for the layout rules).
//!
//! The lifecycle mirrors `game_versions`'s download rows: a version is
//! claimed (`queued`), runs, and ends in `done` or `failed`. The
//! runner folder on disk is the real product; the row exists so callers
//! can observe progress, refuse conflicting operations and retry (see
//! `lib.rs` for the layout rules).

use anyhow::Result;
use rusqlite::params;

use crate::{Db, unix_now};

/// An installation's lifecycle row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallationRow {
    pub version: String,
    /// `queued` | `running` | `done` | `failed`
    pub state: String,
    pub error: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    /// Size of the extracted runner folder in bytes, recorded at
    /// extraction time.
    pub bytes: Option<i64>,
}

impl InstallationRow {
    fn from_row(row: &rusqlite::Row) -> rusqlite::Result<Self> {
        Ok(Self {
            version: row.get(0)?,
            state: row.get(1)?,
            error: row.get(2)?,
            started_at: row.get(3)?,
            finished_at: row.get(4)?,
            bytes: row.get(5)?,
        })
    }
}

/// Atomically claim the installation slot for `version`. Returns `true`
/// when the caller owns it; `false` when an install is already
/// queued/running (or done while the runner folder is on disk, when
/// `reacquire` is `false`).
///
/// The whole decision runs while the connection mutex is held, so two
/// concurrent assignments cannot both claim the slot.
pub async fn acquire_install(db: &Db, version: String, reacquire: bool) -> Result<bool> {
    let now = unix_now();
    db.with_conn(move |conn| {
        let existing: Option<String> = conn
            .query_row(
                "SELECT state FROM installations WHERE version = ?1",
                [&version],
                |row| row.get(0),
            )
            .ok();

        let claimable = match existing.as_deref() {
            None => true,
            Some("failed") => true,
            Some("done") => reacquire,
            Some("queued") | Some("running") => false,
            Some(other) => anyhow::bail!("unknown installation state '{other}'"),
        };

        if !claimable {
            return Ok(false);
        }

        match existing {
            Some(_) => {
                conn.execute(
                    "UPDATE installations SET state = 'queued', error = NULL,
                     started_at = ?2, finished_at = NULL
                     WHERE version = ?1",
                    params![version, now],
                )?;
            }
            None => {
                conn.execute(
                    "INSERT INTO installations (version, state, started_at) VALUES (?1, 'queued', ?2)",
                    params![version, now],
                )?;
            }
        }
        Ok(true)
    })
    .await
}

/// Record that a claimed installation now has its runner folder on disk
/// (`done`, idempotent re-assignment path) without running again.
pub async fn mark_done_without_run(db: &Db, version: String) -> Result<()> {
    let now = unix_now();
    db.with_conn(move |conn| {
        conn.execute(
            "UPDATE installations SET state = 'done', error = NULL,
             finished_at = ?2 WHERE version = ?1 AND state IN ('queued', 'running')",
            params![version, now],
        )?;
        Ok(())
    })
    .await
}

pub async fn mark_running(db: &Db, version: String) -> Result<()> {
    let now = unix_now();
    db.with_conn(move |conn| {
        conn.execute(
            "UPDATE installations SET state = 'running', started_at = ?2 WHERE version = ?1",
            params![version, now],
        )?;
        Ok(())
    })
    .await
}

pub async fn mark_done(db: &Db, version: String, bytes: i64) -> Result<()> {
    let now = unix_now();
    db.with_conn(move |conn| {
        conn.execute(
            "UPDATE installations SET state = 'done', error = NULL, bytes = ?2,
             finished_at = ?3 WHERE version = ?1",
            params![version, bytes, now],
        )?;
        Ok(())
    })
    .await
}

pub async fn mark_failed(db: &Db, version: String, error: String) -> Result<()> {
    let now = unix_now();
    db.with_conn(move |conn| {
        conn.execute(
            "UPDATE installations SET state = 'failed', error = ?2, finished_at = ?3
             WHERE version = ?1",
            params![version, error, now],
        )?;
        Ok(())
    })
    .await
}

pub async fn find_installation(db: &Db, version: String) -> Result<Option<InstallationRow>> {
    db.with_conn(move |conn| {
        let row = conn.query_row(
            "SELECT version, state, error, started_at, finished_at, bytes
             FROM installations WHERE version = ?1",
            [&version],
            InstallationRow::from_row,
        );
        Ok(match row {
            Ok(row) => Some(row),
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(e) => return Err(e.into()),
        })
    })
    .await
}

pub async fn list_installations(db: &Db) -> Result<Vec<InstallationRow>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT version, state, error, started_at, finished_at, bytes FROM installations",
        )?;
        let rows = stmt
            .query_map([], InstallationRow::from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
    .await
}

/// Remove an installation's lifecycle row entirely. Used by tarball
/// housekeeping, which cascades to the runner folder.
pub async fn delete_installation(db: &Db, version: String) -> Result<()> {
    db.with_conn(move |conn| {
        conn.execute("DELETE FROM installations WHERE version = ?1", [&version])?;
        Ok(())
    })
    .await
}

/// At boot, queued/running rows can only be leftovers from a previous
/// process (extractions live in background tasks): mark them failed so
/// the slot becomes claimable again.
pub async fn reset_stale(db: &Db) -> Result<u64> {
    let now = unix_now();
    db.with_conn(move |conn| {
        let changed = conn.execute(
            "UPDATE installations SET state = 'failed', error = 'interrupted by restart',
             finished_at = ?1 WHERE state IN ('queued', 'running')",
            [now],
        )?;
        Ok(changed as u64)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_db() -> Db {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "engrenage-installations-test-{}-{nanos}",
            std::process::id()
        ));
        Db::open(&path).unwrap()
    }

    /// The FK on `installations` needs a known version row.
    async fn seed_version(db: &Db, name: &str) {
        crate::game_versions::insert_version_if_absent(
            db,
            name.to_owned(),
            "stable".to_owned(),
            "manual".to_owned(),
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn claim_inserts_and_blocks_concurrent_claim() {
        let db = test_db();
        seed_version(&db, "1.22.7").await;

        assert!(
            acquire_install(&db, "1.22.7".to_owned(), false)
                .await
                .unwrap()
        );
        assert!(
            !acquire_install(&db, "1.22.7".to_owned(), false)
                .await
                .unwrap()
        );

        let row = find_installation(&db, "1.22.7".to_owned())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.state, "queued");
        assert!(row.started_at.is_some());
    }

    #[tokio::test]
    async fn failed_is_reclaimable_but_done_is_not() {
        let db = test_db();
        seed_version(&db, "1.22.7").await;

        acquire_install(&db, "1.22.7".to_owned(), false)
            .await
            .unwrap();
        mark_running(&db, "1.22.7".to_owned()).await.unwrap();
        mark_failed(&db, "1.22.7".to_owned(), "boom".to_owned())
            .await
            .unwrap();
        assert!(
            acquire_install(&db, "1.22.7".to_owned(), false)
                .await
                .unwrap()
        );

        mark_running(&db, "1.22.7".to_owned()).await.unwrap();
        mark_done(&db, "1.22.7".to_owned(), 12345).await.unwrap();
        assert!(
            !acquire_install(&db, "1.22.7".to_owned(), false)
                .await
                .unwrap()
        );

        let row = find_installation(&db, "1.22.7".to_owned())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.state, "done");
        assert_eq!(row.bytes, Some(12345));
        assert!(row.error.is_none());
    }

    #[tokio::test]
    async fn unknown_version_claim_fails_on_fk() {
        let db = test_db();
        assert!(
            acquire_install(&db, "9.99.9".to_owned(), false)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn delete_and_reset_stale() {
        let db = test_db();
        seed_version(&db, "1.22.7").await;
        seed_version(&db, "1.22.8").await;

        acquire_install(&db, "1.22.7".to_owned(), false)
            .await
            .unwrap();
        acquire_install(&db, "1.22.8".to_owned(), false)
            .await
            .unwrap();
        assert_eq!(reset_stale(&db).await.unwrap(), 2);

        let rows = list_installations(&db).await.unwrap();
        assert!(rows.iter().all(|row| row.state == "failed"));

        delete_installation(&db, "1.22.7".to_owned()).await.unwrap();
        let rows = list_installations(&db).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].version, "1.22.8");
    }

    #[tokio::test]
    async fn mark_done_without_run_clears_in_flight_row() {
        let db = test_db();
        seed_version(&db, "1.22.7").await;

        acquire_install(&db, "1.22.7".to_owned(), false)
            .await
            .unwrap();
        mark_done_without_run(&db, "1.22.7".to_owned())
            .await
            .unwrap();
        let row = find_installation(&db, "1.22.7".to_owned())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.state, "done");
    }
}
