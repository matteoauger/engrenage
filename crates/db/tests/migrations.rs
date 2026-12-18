//! Migration behavior: fresh databases, idempotent re-opening, and
//! upgrading a database that predates migration 3. Seeding uses the public
//! `db::migrate::MIGRATIONS` batches verbatim, so no schema SQL is
//! duplicated here.

use db::migrate::MIGRATIONS;
use db::{Db, game_versions, server_logs, server_settings};

fn temp_db_path(label: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "engrenage-migrations-test-{}-{label}-{nanos}",
        std::process::id()
    ));
    std::fs::remove_file(&path).ok(); // a fresh file, even on timestamp collision
    path
}

/// Highest schema version a fully-migrated database carries.
const CURRENT_VERSION: i64 = MIGRATIONS[MIGRATIONS.len() - 1].0;

fn schema_version(path: &std::path::Path) -> i64 {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_version",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

/// Build a database containing exactly migrations 1..=2 (accounts,
/// sessions, audit_log, game_versions, downloads) with a version-2 marker
/// — the state a v0.1 database has before migration 3 lands.
fn seed_pre_v3(path: &std::path::Path) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.execute_batch("CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL);")
        .unwrap();
    for &(version, batch) in &MIGRATIONS[..2] {
        conn.execute_batch(&format!(
            "BEGIN IMMEDIATE; {batch} INSERT INTO schema_version (version) VALUES ({version}); COMMIT;"
        ))
        .unwrap();
    }
    conn.execute_batch("INSERT INTO schema_version (version) VALUES (2);")
        .unwrap();

    // Data that must survive the upgrade untouched.
    conn.execute_batch(
        "INSERT INTO game_versions (name, channel, source, discovered_at)
         VALUES ('1.22.6', 'stable', 'feed', 1000);",
    )
    .unwrap();
    conn.execute_batch(
        "INSERT INTO audit_log (at, event, username, detail)
         VALUES (1, 'login', 'admin', NULL);",
    )
    .unwrap();
}

/// Reproduce a database whose schema marker reached v6 even though the
/// server-log tables from migration 6 are absent.
fn seed_v6_without_log_tables(path: &std::path::Path) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.execute_batch("CREATE TABLE schema_version (version INTEGER NOT NULL);")
        .unwrap();
    for &(version, batch) in MIGRATIONS.iter().take_while(|(version, _)| *version < 6) {
        conn.execute_batch(&format!(
            "BEGIN IMMEDIATE; {batch} INSERT INTO schema_version (version) VALUES ({version}); COMMIT;"
        ))
        .unwrap();
    }
    conn.execute_batch(
        "INSERT INTO schema_version (version) VALUES (6);
         INSERT INTO game_versions (name, channel, source, discovered_at)
         VALUES ('1.22.7', 'stable', 'manual', 1000);
         INSERT INTO audit_log (at, event, username, detail)
         VALUES (1, 'login', 'admin', NULL);",
    )
    .unwrap();
}

#[tokio::test]
async fn fresh_database_applies_all_migrations() {
    let path = temp_db_path("fresh");
    let db = Db::open(&path).unwrap();

    assert_eq!(schema_version(&path), CURRENT_VERSION);
    // Migration 3's table is reachable and empty through its repository.
    assert_eq!(server_settings::current_version(&db).await.unwrap(), None);

    std::fs::remove_file(&path).ok();
}

#[tokio::test]
async fn reopening_is_idempotent_and_preserves_data() {
    let path = temp_db_path("idempotent");

    {
        let db = Db::open(&path).unwrap();
        server_settings::assign(&db, "1.22.7".to_owned())
            .await
            .unwrap();
    }

    // Re-open: no migration re-runs, no error, data intact.
    let db = Db::open(&path).unwrap();
    assert_eq!(schema_version(&path), CURRENT_VERSION);
    assert_eq!(
        server_settings::current_version(&db).await.unwrap(),
        Some("1.22.7".to_owned())
    );

    std::fs::remove_file(&path).ok();
}

#[tokio::test]
async fn pre_v3_database_upgrades_and_preserves_rows() {
    let path = temp_db_path("upgrade-v2");
    seed_pre_v3(&path);

    let db = Db::open(&path).unwrap();

    assert_eq!(schema_version(&path), CURRENT_VERSION);
    // Pre-existing rows survive; the fresh migration-3 table starts empty.
    let versions = game_versions::list_versions(&db).await.unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].name, "1.22.6");
    assert_eq!(server_settings::current_version(&db).await.unwrap(), None);

    std::fs::remove_file(&path).ok();
}

#[tokio::test]
async fn v6_database_missing_log_tables_is_repaired_without_losing_data() {
    let path = temp_db_path("v6-missing-logs");
    seed_v6_without_log_tables(&path);

    assert_eq!(schema_version(&path), 6);
    let db = Db::open(&path).unwrap();

    assert_eq!(schema_version(&path), CURRENT_VERSION);
    assert!(server_logs::list_files(&db).await.unwrap().is_empty());
    assert!(
        server_logs::search(&db, None, 0, None, None, None, None, None, None, 10)
            .await
            .unwrap()
            .is_empty()
    );
    let versions = game_versions::list_versions(&db).await.unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].name, "1.22.7");

    let conn = rusqlite::Connection::open(&path).unwrap();
    let log_file_table: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'server_log_files')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(log_file_table);

    std::fs::remove_file(&path).ok();
}

#[tokio::test]
async fn v7_upgrade_preserves_log_ids_fts_and_monotonic_sequence() {
    let path = temp_db_path("upgrade-v7");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE schema_version (version INTEGER NOT NULL);")
            .unwrap();
        for &(version, batch) in MIGRATIONS.iter().take_while(|(version, _)| *version <= 7) {
            conn.execute_batch(&format!(
                "{batch} INSERT INTO schema_version (version) VALUES ({version});"
            ))
            .unwrap();
        }
        conn.execute_batch(
            "INSERT INTO server_log_files (id, relative_path, identity, indexed_bytes, updated_at)
             VALUES (1, 'server-main.log', 'inode', 10, 0);
             INSERT INTO server_log_entries
                 (id, file_id, byte_offset, byte_length, timestamp, level, source)
             VALUES (42, 1, 0, 10, '2026-12-16T12:00:00', 'info', 'Event');
             INSERT INTO server_log_fts(rowid, message) VALUES (42, 'World loaded');",
        )
        .unwrap();
    }
    let db = Db::open(&path).unwrap();
    let results = server_logs::search(
        &db,
        Some("World".into()),
        42,
        None,
        None,
        None,
        None,
        None,
        None,
        10,
    )
    .await
    .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].id, 42);
    server_logs::remove_file(&db, "server-main.log".into())
        .await
        .unwrap();
    let checkpoint = server_logs::checkpoint(
        &db,
        "new.log".into(),
        "new-inode".into(),
        "prefix".into(),
        10,
    )
    .await
    .unwrap();
    server_logs::append_entries(
        &db,
        checkpoint,
        10,
        vec![server_logs::NewEntry {
            byte_offset: 0,
            byte_length: 10,
            timestamp: "2026-12-16T12:00:00".into(),
            level: "info".into(),
            source: "Event".into(),
            message: "new".into(),
            search_text: "new".into(),
        }],
    )
    .await
    .unwrap();
    assert!(server_logs::latest_entry_id(&db).await.unwrap() > 42);
    std::fs::remove_file(&path).ok();
}
