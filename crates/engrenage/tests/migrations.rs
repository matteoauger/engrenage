//! Migration behavior: fresh databases, idempotent re-opening, and
//! upgrading a database that predates migration 3. Seeding uses the public
//! `db::migrate::MIGRATIONS` batches verbatim, so no schema SQL is
//! duplicated here.

use engrenage::db::migrate::MIGRATIONS;
use engrenage::db::{Db, game_versions, server_settings};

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

async fn schema_version(db: &Db) -> i64 {
    db.with_conn(|conn| {
        conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_version",
            [],
            |row| row.get(0),
        )
        .map_err(Into::into)
    })
    .await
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
    for &(version, batch) in &MIGRATIONS[..(MIGRATIONS.len() - 1)] {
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

#[tokio::test]
async fn fresh_database_applies_all_migrations() {
    let path = temp_db_path("fresh");
    let db = Db::open(&path).unwrap();

    assert_eq!(schema_version(&db).await, CURRENT_VERSION);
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
    assert_eq!(schema_version(&db).await, CURRENT_VERSION);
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

    assert_eq!(schema_version(&db).await, CURRENT_VERSION);
    // Pre-existing rows survive; the fresh migration-3 table starts empty.
    let versions = game_versions::list_versions(&db).await.unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].name, "1.22.6");
    assert_eq!(server_settings::current_version(&db).await.unwrap(), None);

    std::fs::remove_file(&path).ok();
}
