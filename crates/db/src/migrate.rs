//! Ordered, hand-rolled migrations. Add a new `(version, batch)` pair at the
//! end; every batch runs once, guarded by `schema_version`.
//!
//! Public only so migration integration tests can seed a pre-upgrade
//! database from the same batches instead of duplicating their SQL.

use anyhow::Context;
use rusqlite::Connection;

/// Every migration as `(schema_version, SQL batch)`, ordered by version.
/// The batches run verbatim inside a `BEGIN IMMEDIATE … COMMIT` wrapper.
pub const MIGRATIONS: &[(i64, &str)] = &[
    (
        1,
        r#"
        CREATE TABLE accounts (
            id INTEGER PRIMARY KEY,
            username TEXT NOT NULL UNIQUE,
            password_hash TEXT NOT NULL,
            must_change_password INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL
        );

        CREATE TABLE sessions (
            id INTEGER PRIMARY KEY,
            token_hash TEXT NOT NULL UNIQUE,
            account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
            created_at INTEGER NOT NULL,
            last_seen_at INTEGER NOT NULL,
            expires_at INTEGER NOT NULL,
            absolute_expires_at INTEGER NOT NULL
        );

        CREATE TABLE audit_log (
            id INTEGER PRIMARY KEY,
            at INTEGER NOT NULL,
            event TEXT NOT NULL,
            username TEXT,
            detail TEXT
        );
        "#,
    ),
    (
        2,
        r#"
        CREATE TABLE game_versions (
            name TEXT PRIMARY KEY,
            channel TEXT NOT NULL,
            source TEXT NOT NULL,
            discovered_at INTEGER NOT NULL
        );

        CREATE TABLE downloads (
            version TEXT PRIMARY KEY REFERENCES game_versions(name) ON DELETE CASCADE,
            state TEXT NOT NULL CHECK (state IN ('queued', 'running', 'done', 'failed')),
            bytes INTEGER,
            sha256 TEXT,
            error TEXT,
            started_at INTEGER,
            finished_at INTEGER
        );
        "#,
    ),
    (
        3,
        r#"
        CREATE TABLE server_settings (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            current_version TEXT,
            updated_at INTEGER NOT NULL
        );
        "#,
    ),
    (
        4,
        r#"
        CREATE TABLE installations (
            version TEXT PRIMARY KEY REFERENCES game_versions(name) ON DELETE CASCADE,
            state TEXT NOT NULL CHECK (state IN ('queued', 'running', 'done', 'failed')),
            error TEXT,
            started_at INTEGER,
            finished_at INTEGER
        );
        "#,
    ),
    (
        5,
        r#"
        ALTER TABLE installations ADD COLUMN bytes INTEGER;
        "#,
    ),
    (
        6,
        r#"
        CREATE TABLE server_log_files (
            id INTEGER PRIMARY KEY,
            relative_path TEXT NOT NULL UNIQUE,
            identity TEXT NOT NULL,
            prefix_hash TEXT NOT NULL DEFAULT '',
            indexed_bytes INTEGER NOT NULL DEFAULT 0,
            updated_at INTEGER NOT NULL
        );

        CREATE TABLE server_log_entries (
            id INTEGER PRIMARY KEY,
            file_id INTEGER NOT NULL REFERENCES server_log_files(id) ON DELETE CASCADE,
            byte_offset INTEGER NOT NULL,
            byte_length INTEGER NOT NULL,
            timestamp TEXT NOT NULL,
            level TEXT NOT NULL,
            source TEXT NOT NULL,
            UNIQUE(file_id, byte_offset)
        );
        CREATE INDEX server_log_entries_time
            ON server_log_entries(timestamp DESC, id DESC);
        CREATE INDEX server_log_entries_file
            ON server_log_entries(file_id, byte_offset);

        CREATE VIRTUAL TABLE server_log_fts USING fts5(
            message,
            content='',
            contentless_delete=1
        );
        "#,
    ),
    (
        7,
        r#"
        CREATE TABLE IF NOT EXISTS server_log_files (
            id INTEGER PRIMARY KEY,
            relative_path TEXT NOT NULL UNIQUE,
            identity TEXT NOT NULL,
            prefix_hash TEXT NOT NULL DEFAULT '',
            indexed_bytes INTEGER NOT NULL DEFAULT 0,
            updated_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS server_log_entries (
            id INTEGER PRIMARY KEY,
            file_id INTEGER NOT NULL REFERENCES server_log_files(id) ON DELETE CASCADE,
            byte_offset INTEGER NOT NULL,
            byte_length INTEGER NOT NULL,
            timestamp TEXT NOT NULL,
            level TEXT NOT NULL,
            source TEXT NOT NULL,
            UNIQUE(file_id, byte_offset)
        );
        CREATE INDEX IF NOT EXISTS server_log_entries_time
            ON server_log_entries(timestamp DESC, id DESC);
        CREATE INDEX IF NOT EXISTS server_log_entries_file
            ON server_log_entries(file_id, byte_offset);

        CREATE VIRTUAL TABLE IF NOT EXISTS server_log_fts USING fts5(
            message,
            content='',
            contentless_delete=1
        );
        "#,
    ),
    (
        8,
        r#"
        CREATE TABLE server_log_entries_monotonic (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_id INTEGER NOT NULL REFERENCES server_log_files(id) ON DELETE CASCADE,
            byte_offset INTEGER NOT NULL,
            byte_length INTEGER NOT NULL,
            timestamp TEXT NOT NULL,
            level TEXT NOT NULL,
            source TEXT NOT NULL,
            UNIQUE(file_id, byte_offset)
        );
        INSERT INTO server_log_entries_monotonic
            SELECT * FROM server_log_entries;
        DROP TABLE server_log_entries;
        ALTER TABLE server_log_entries_monotonic RENAME TO server_log_entries;
        CREATE INDEX server_log_entries_time
            ON server_log_entries(timestamp DESC, id DESC);
        CREATE INDEX server_log_entries_file
            ON server_log_entries(file_id, byte_offset);
        "#,
    ),
];

pub fn migrate(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_version (
            version INTEGER NOT NULL
        );",
    )?;

    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_version",
        [],
        |row| row.get(0),
    )?;

    for &(version, batch) in MIGRATIONS {
        if version <= current {
            continue;
        }
        // Atomic: the batch and its version marker commit together, so a
        // crash mid-migration rolls back instead of leaving unversioned
        // tables behind (which would fail the next boot).
        conn.execute_batch(&format!(
            "BEGIN IMMEDIATE; {batch} INSERT INTO schema_version (version) VALUES ({version}); COMMIT;"
        ))
        .with_context(|| format!("applying migration {version}"))?;
        tracing::debug!(version, "applied migration");
    }

    Ok(())
}
