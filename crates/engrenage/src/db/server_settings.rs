//! Server settings repository: the single-row table holding which game
//! version the (future) server lifecycle should run. The only module
//! containing SQL for the settings domain (see `db/mod.rs` for the layout
//! rules).
//!
//! The row is keyed `id = 1` and always exists in spirit: reads return
//! `None` until the first assignment writes it, and writes upsert it.

use anyhow::Result;
use rusqlite::params;

use crate::db::{Db, unix_now};

/// The currently assigned server version, `None` while unassigned.
pub async fn current_version(db: &Db) -> Result<Option<String>> {
    db.with_conn(|conn| {
        let row = conn.query_row(
            "SELECT current_version FROM server_settings WHERE id = 1",
            [],
            |row| row.get::<_, Option<String>>(0),
        );
        Ok(match row {
            Ok(value) => value,
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(e) => return Err(e.into()),
        })
    })
    .await
}

/// Assign (or overwrite) the server version, stamping `updated_at`.
pub async fn assign(db: &Db, version: String) -> Result<()> {
    let now = unix_now();
    db.with_conn(move |conn| {
        conn.execute(
            "INSERT INTO server_settings (id, current_version, updated_at) VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET
                current_version = excluded.current_version,
                updated_at = excluded.updated_at",
            params![version, now],
        )?;
        Ok(())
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
            "engrenage-server-settings-test-{}-{nanos}",
            std::process::id()
        ));
        Db::open(&path).unwrap()
    }

    #[tokio::test]
    async fn unassigned_by_default() {
        let db = test_db();
        assert_eq!(current_version(&db).await.unwrap(), None);
    }

    #[tokio::test]
    async fn assign_then_read_roundtrips_and_overwrites() {
        let db = test_db();
        assign(&db, "1.22.7".to_owned()).await.unwrap();
        assert_eq!(
            current_version(&db).await.unwrap(),
            Some("1.22.7".to_owned())
        );
        assign(&db, "1.23.0".to_owned()).await.unwrap();
        assert_eq!(
            current_version(&db).await.unwrap(),
            Some("1.23.0".to_owned())
        );
    }

    #[tokio::test]
    async fn assign_keeps_exactly_one_row() {
        let db = test_db();
        assign(&db, "1.22.7".to_owned()).await.unwrap();
        assign(&db, "1.23.0".to_owned()).await.unwrap();
        let count: i64 = db
            .with_conn(|conn| {
                conn.query_row("SELECT COUNT(*) FROM server_settings", [], |row| row.get(0))
                    .map_err(Into::into)
            })
            .await
            .unwrap();
        assert_eq!(count, 1);
    }
}
