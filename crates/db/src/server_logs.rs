//! Typed repository for the rebuildable server-log search index.

use rusqlite::{Connection, OptionalExtension, params};

use crate::{Db, DbError};

/// File identity and incremental index position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCheckpoint {
    pub id: i64,
    pub relative_path: String,
    pub identity: String,
    pub prefix_hash: String,
    pub indexed_bytes: i64,
}

/// A parsed line to append to the search index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEntry {
    pub byte_offset: i64,
    pub byte_length: i64,
    pub timestamp: String,
    pub level: String,
    pub source: String,
    pub message: String,
    pub search_text: String,
}

/// Search result metadata. The caller reads `byte_offset..byte_length` from
/// `relative_path` to obtain the original log text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedEntry {
    pub id: i64,
    pub relative_path: String,
    pub byte_offset: i64,
    pub byte_length: i64,
    pub timestamp: String,
    pub level: String,
    pub source: String,
}

/// A known log file and how much of it has been indexed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedFile {
    pub relative_path: String,
    pub indexed_bytes: i64,
}

/// Read the fingerprint's stored sample length before hashing an appended file.
pub async fn prefix_hash(db: &Db, relative_path: String) -> Result<Option<String>, DbError> {
    db.with_conn(move |conn| {
        conn.query_row(
            "SELECT prefix_hash FROM server_log_files WHERE relative_path = ?1",
            [relative_path],
            |row| row.get(0),
        )
        .optional()
        .map_err(DbError::from)
    })
    .await
}

/// Get or initialize the checkpoint for one file. Replaced or truncated files
/// have their old rows removed and are indexed from byte zero again.
pub async fn checkpoint(
    db: &Db,
    relative_path: String,
    identity: String,
    prefix_hash: String,
    file_size: i64,
) -> Result<FileCheckpoint, DbError> {
    let updated_at = crate::unix_now();
    db.with_conn(move |conn| {
        let existing = conn
            .query_row(
                "SELECT id, identity, prefix_hash, indexed_bytes
                 FROM server_log_files
                 WHERE relative_path = ?1",
                [&relative_path],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                },
            )
            .optional()?;

        match existing {
            Some((id, old_identity, old_prefix_hash, old_offset)) => {
                let indexed_bytes = if old_identity != identity
                    || (!old_prefix_hash.is_empty()
                        && !prefix_hash.is_empty()
                        && old_prefix_hash != prefix_hash)
                    || old_offset > file_size
                {
                    remove_entries_for_file(conn, id)?;
                    conn.execute(
                        "UPDATE server_log_files
                         SET identity = ?1, prefix_hash = ?2,
                             indexed_bytes = 0, updated_at = ?3
                         WHERE id = ?4",
                        params![identity, prefix_hash, updated_at, id],
                    )?;
                    0
                } else {
                    conn.execute(
                        "UPDATE server_log_files
                         SET prefix_hash = ?1, updated_at = ?2 WHERE id = ?3",
                        params![prefix_hash, updated_at, id],
                    )?;
                    old_offset
                };
                Ok(FileCheckpoint {
                    id,
                    relative_path,
                    identity,
                    prefix_hash,
                    indexed_bytes,
                })
            }
            None => {
                conn.execute(
                    "INSERT INTO server_log_files
                        (relative_path, identity, prefix_hash, indexed_bytes, updated_at)
                     VALUES (?1, ?2, ?3, 0, ?4)",
                    params![relative_path, identity, prefix_hash, updated_at],
                )?;
                Ok(FileCheckpoint {
                    id: conn.last_insert_rowid(),
                    relative_path,
                    identity,
                    prefix_hash,
                    indexed_bytes: 0,
                })
            }
        }
    })
    .await
}

/// Commit a chunk of parsed rows and advance its checkpoint atomically.
pub async fn append_entries(
    db: &Db,
    checkpoint: FileCheckpoint,
    new_indexed_bytes: i64,
    entries: Vec<NewEntry>,
) -> Result<(), DbError> {
    db.with_conn(move |conn| {
        let tx = conn.unchecked_transaction()?;
        for entry in entries {
            tx.execute(
                "INSERT INTO server_log_entries
                    (file_id, byte_offset, byte_length, timestamp, level, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    checkpoint.id,
                    entry.byte_offset,
                    entry.byte_length,
                    entry.timestamp,
                    entry.level,
                    entry.source
                ],
            )?;
            let entry_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO server_log_fts(rowid, message) VALUES (?1, ?2)",
                params![entry_id, entry.search_text],
            )?;
        }
        tx.execute(
            "UPDATE server_log_files
             SET indexed_bytes = ?1, updated_at = ?2
             WHERE id = ?3 AND identity = ?4",
            params![
                new_indexed_bytes,
                crate::unix_now(),
                checkpoint.id,
                checkpoint.identity
            ],
        )?;
        tx.commit()?;
        Ok(())
    })
    .await
}

/// List files currently represented in the index.
pub async fn list_files(db: &Db) -> Result<Vec<IndexedFile>, DbError> {
    db.with_conn(|conn| {
        let mut statement = conn.prepare(
            "SELECT relative_path, indexed_bytes
             FROM server_log_files
             ORDER BY relative_path",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(IndexedFile {
                relative_path: row.get(0)?,
                indexed_bytes: row.get(1)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    })
    .await
}

/// List distinct source labels currently available in the indexed logs.
pub async fn list_sources(db: &Db) -> Result<Vec<String>, DbError> {
    db.with_conn(|conn| {
        let mut statement = conn.prepare(
            "SELECT DISTINCT source FROM server_log_entries
             WHERE source <> '' ORDER BY source COLLATE NOCASE",
        )?;
        let rows = statement.query_map([], |row| row.get(0))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    })
    .await
}

/// Return the greatest entry ID currently indexed, defining a stable paging
/// snapshot while the log index continues to receive new rows.
pub async fn latest_entry_id(db: &Db) -> Result<i64, DbError> {
    db.with_conn(|conn| {
        conn.query_row(
            "SELECT COALESCE(MAX(id), 0) FROM server_log_entries",
            [],
            |row| row.get(0),
        )
        .map_err(DbError::from)
    })
    .await
}

/// Search indexed entries using a quoted FTS phrase and stable keyset
/// pagination ordered by the normalized timestamp.
#[allow(clippy::too_many_arguments)]
pub async fn search(
    db: &Db,
    query: Option<String>,
    snapshot_id: i64,
    level: Option<String>,
    source: Option<String>,
    from: Option<String>,
    to: Option<String>,
    before_timestamp: Option<String>,
    before_id: Option<i64>,
    limit: i64,
) -> Result<Vec<IndexedEntry>, DbError> {
    let fts_query = query
        .filter(|query| !query.trim().is_empty())
        .map(|query| format!("\"{}\"", query.replace('"', "\"\"")));
    db.with_conn(move |conn| {
        let mut statement = conn.prepare(
            "SELECT e.id, f.relative_path, e.byte_offset, e.byte_length,
                    e.timestamp, e.level, e.source
             FROM server_log_entries e
             JOIN server_log_files f ON f.id = e.file_id
             WHERE (?1 IS NULL OR e.id IN (
                       SELECT rowid FROM server_log_fts
                       WHERE server_log_fts MATCH ?1
                   ))
               AND e.id <= ?2
               AND (?3 IS NULL OR e.level = ?3)
               AND (?4 IS NULL OR e.source = ?4)
               AND (?5 IS NULL OR e.timestamp >= ?5)
               AND (?6 IS NULL OR e.timestamp <= ?6)
               AND (?7 IS NULL OR e.timestamp < ?7
                    OR (e.timestamp = ?7 AND e.id < ?8))
             ORDER BY e.timestamp DESC, e.id DESC
              LIMIT ?9",
        )?;
        let rows = statement.query_map(
            params![
                fts_query,
                snapshot_id,
                level,
                source,
                from,
                to,
                before_timestamp,
                before_id,
                limit
            ],
            |row| {
                Ok(IndexedEntry {
                    id: row.get(0)?,
                    relative_path: row.get(1)?,
                    byte_offset: row.get(2)?,
                    byte_length: row.get(3)?,
                    timestamp: row.get(4)?,
                    level: row.get(5)?,
                    source: row.get(6)?,
                })
            },
        )?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    })
    .await
}

/// Remove one file and its search entries. Contentless FTS5 supports rowid
/// deletion without retaining the original message in SQLite.
pub async fn remove_file(db: &Db, relative_path: String) -> Result<(), DbError> {
    db.with_conn(move |conn| {
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM server_log_fts
             WHERE rowid IN (
                 SELECT e.id FROM server_log_entries e
                 JOIN server_log_files f ON f.id = e.file_id
                 WHERE f.relative_path = ?1
             )",
            [&relative_path],
        )?;
        tx.execute(
            "DELETE FROM server_log_files WHERE relative_path = ?1",
            [&relative_path],
        )?;
        tx.commit()?;
        Ok(())
    })
    .await
}

fn remove_entries_for_file(conn: &Connection, file_id: i64) -> Result<(), DbError> {
    conn.execute(
        "DELETE FROM server_log_fts
         WHERE rowid IN (
             SELECT id FROM server_log_entries WHERE file_id = ?1
         )",
        [file_id],
    )?;
    conn.execute(
        "DELETE FROM server_log_entries WHERE file_id = ?1",
        [file_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn entries_are_searchable_and_file_removal_cleans_fts() {
        let db = crate::test_support::test_db();
        let checkpoint = checkpoint(
            &db,
            "sessions/run-1/server-main.log".to_owned(),
            "inode-1".to_owned(),
            "prefix-a".to_owned(),
            32,
        )
        .await
        .expect("checkpoint");
        append_entries(
            &db,
            checkpoint,
            32,
            vec![NewEntry {
                byte_offset: 0,
                byte_length: 32,
                timestamp: "2026-12-16T12:00:00".to_owned(),
                level: "error".to_owned(),
                source: "Server Error".to_owned(),
                message: "Failed to load world".to_owned(),
                search_text: "Server Error: Failed to load world".to_owned(),
            }],
        )
        .await
        .expect("append");

        let results = search(
            &db,
            Some("world".to_owned()),
            i64::MAX,
            Some("error".to_owned()),
            None,
            None,
            None,
            None,
            None,
            20,
        )
        .await
        .expect("search");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].byte_offset, 0);

        remove_file(&db, "sessions/run-1/server-main.log".to_owned())
            .await
            .expect("remove");
        let results = search(
            &db,
            Some("world".to_owned()),
            i64::MAX,
            None,
            None,
            None,
            None,
            None,
            None,
            20,
        )
        .await
        .expect("search after remove");
        assert!(results.is_empty());
    }

    #[tokio::test]
    async fn search_snapshot_excludes_entries_indexed_after_the_snapshot() {
        let db = crate::test_support::test_db();
        let checkpoint = checkpoint(
            &db,
            "server-main.log".to_owned(),
            "inode".to_owned(),
            "prefix".to_owned(),
            64,
        )
        .await
        .expect("checkpoint");
        append_entries(
            &db,
            checkpoint.clone(),
            32,
            vec![NewEntry {
                byte_offset: 0,
                byte_length: 32,
                timestamp: "2026-12-16T12:00:00".to_owned(),
                level: "info".to_owned(),
                source: "Server".to_owned(),
                message: "first".to_owned(),
                search_text: "first".to_owned(),
            }],
        )
        .await
        .expect("first append");
        let snapshot_id = latest_entry_id(&db).await.expect("snapshot");

        append_entries(
            &db,
            checkpoint,
            64,
            vec![NewEntry {
                byte_offset: 32,
                byte_length: 32,
                timestamp: "2026-12-16T12:00:01".to_owned(),
                level: "info".to_owned(),
                source: "Server".to_owned(),
                message: "second".to_owned(),
                search_text: "second".to_owned(),
            }],
        )
        .await
        .expect("second append");

        let results = search(
            &db,
            None,
            snapshot_id,
            None,
            None,
            None,
            None,
            None,
            None,
            100,
        )
        .await
        .expect("snapshot search");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].byte_offset, 0);
    }

    #[tokio::test]
    async fn changed_file_identity_resets_its_checkpoint() {
        let db = crate::test_support::test_db();
        let path = "sessions/run-1/server-main.log".to_owned();
        let initial_checkpoint = checkpoint(
            &db,
            path.clone(),
            "old".to_owned(),
            "old-prefix".to_owned(),
            100,
        )
        .await
        .expect("initial checkpoint");
        append_entries(
            &db,
            initial_checkpoint,
            100,
            vec![NewEntry {
                byte_offset: 0,
                byte_length: 100,
                timestamp: "2026-12-16T12:00:00".to_owned(),
                level: "info".to_owned(),
                source: "Server".to_owned(),
                message: "started".to_owned(),
                search_text: "Server started".to_owned(),
            }],
        )
        .await
        .expect("append");

        let checkpoint = checkpoint(&db, path, "new".to_owned(), "new-prefix".to_owned(), 120)
            .await
            .expect("replacement checkpoint");
        assert_eq!(checkpoint.indexed_bytes, 0);
        let results = search(&db, None, i64::MAX, None, None, None, None, None, None, 20)
            .await
            .expect("search");
        assert!(results.is_empty());
    }

    #[tokio::test]
    async fn changed_prefix_resets_a_rewritten_file_with_the_same_identity() {
        let db = crate::test_support::test_db();
        let path = "server-main.log".to_owned();
        let initial_checkpoint = checkpoint(
            &db,
            path.clone(),
            "same-inode".to_owned(),
            "old".to_owned(),
            20,
        )
        .await
        .expect("initial checkpoint");
        append_entries(
            &db,
            initial_checkpoint,
            20,
            vec![NewEntry {
                byte_offset: 0,
                byte_length: 20,
                timestamp: "2026-12-16T12:00:00".to_owned(),
                level: "info".to_owned(),
                source: "Server".to_owned(),
                message: "old content".to_owned(),
                search_text: "old content".to_owned(),
            }],
        )
        .await
        .expect("append");

        let rewritten = checkpoint(&db, path, "same-inode".to_owned(), "new".to_owned(), 20)
            .await
            .expect("rewritten file checkpoint");

        assert_eq!(rewritten.indexed_bytes, 0);
        let results = search(&db, None, i64::MAX, None, None, None, None, None, None, 20)
            .await
            .expect("search");
        assert!(results.is_empty());
    }

    #[tokio::test]
    async fn deleted_entries_never_reuse_ids_inside_an_existing_snapshot() {
        let db = crate::test_support::test_db();
        let mut snapshot = 0;
        // Emptying the table must not reset the ID sequence.
        for index in 0..3 {
            let path = format!("run-{index}.log");
            let checkpoint = checkpoint(&db, path.clone(), path.clone(), "prefix".into(), 10)
                .await
                .unwrap();
            append_entries(
                &db,
                checkpoint,
                10,
                vec![NewEntry {
                    byte_offset: 0,
                    byte_length: 10,
                    timestamp: "2026-12-16T12:00:00".into(),
                    level: "info".into(),
                    source: "Event".into(),
                    message: "message".into(),
                    search_text: "message".into(),
                }],
            )
            .await
            .unwrap();
            let current = latest_entry_id(&db).await.unwrap();
            assert!(current > snapshot);
            let old_page = search(&db, None, snapshot, None, None, None, None, None, None, 100)
                .await
                .unwrap();
            assert!(old_page.is_empty());
            snapshot = current;
            remove_file(&db, path).await.unwrap();
        }
    }
}
