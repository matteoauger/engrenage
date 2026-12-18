//! SQLite persistence for engrenage: the single crate holding SQL, plus
//! the typed repository modules that own it per table domain.
//!
//! Feature crates (`engrenage`) contain no SQL: their per-domain state
//! modules call typed functions on the table modules here, which map rows
//! into structs (ORM-style) behind private query functions.
//!
//! `rusqlite::Connection` is `Send` but not `Sync`, so concurrent access is
//! serialized through a std mutex. Queries are short and never held across
//! an `.await`: they run inside `tokio::task::spawn_blocking` so the async
//! executor's workers are never blocked by SQLite I/O. The mutex + connection
//! are hidden inside `Db` on purpose: swapping in a connection pool later
//! (deadpool-sqlite) would not change the public API.

pub mod accounts;
pub mod audit;
pub mod error;
pub mod game_versions;
pub mod installations;
pub mod migrate;
pub mod server_logs;
pub mod server_settings;
pub mod sessions;

use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use rusqlite::Connection;

pub use accounts::Account;
pub use error::DbError;

/// Shared inline-test support: one throwaway database per call, named by
/// an atomic counter (not timestamps) so parallel test binaries never
/// collide on the same path.
#[cfg(test)]
pub(crate) mod test_support {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::Db;

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    pub(crate) fn test_db() -> Db {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("engrenage-db-test-{}-{id}", std::process::id()));
        // A leftover file from a previous interrupted run would collide.
        let _ = std::fs::remove_file(&path);
        Db::open(&path).expect("test database must open")
    }
}

#[derive(Clone)]
pub struct Db {
    inner: Arc<Mutex<Connection>>,
}

impl Db {
    /// Open (or create) the database at `path` and bring the schema up to
    /// date. Safe to call on every boot.
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let conn = Connection::open(path)
            .with_context(|| format!("opening database {}", path.display()))?;

        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;

        migrate::migrate(&conn)?;

        Ok(Self {
            inner: Arc::new(Mutex::new(conn)),
        })
    }

    /// Run a closure with the connection on a blocking thread.
    pub(crate) async fn with_conn<T, F>(&self, f: F) -> Result<T, DbError>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> Result<T, DbError> + Send + 'static,
    {
        self.run_with_conn(f).await
    }

    /// Run a raw database closure from integration tests that seed or inspect
    /// persistence state. This API is available only with the
    /// `test-support` feature; production code should use typed repositories.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub async fn with_conn_for_test<T, F>(&self, f: F) -> Result<T, DbError>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> Result<T, DbError> + Send + 'static,
    {
        self.run_with_conn(f).await
    }

    async fn run_with_conn<T, F>(&self, f: F) -> Result<T, DbError>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> Result<T, DbError> + Send + 'static,
    {
        let conn = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || {
            // A poisoned mutex is recovered: the guard only protects
            // short autocommit statements (never held across an
            // `.await`), and the panic can at worst leave SQLite's
            // own journaling to roll back — the in-memory connection
            // state carries no app-level data to distrust. Panicking
            // here instead would poison the whole service after one
            // failed closure.
            let conn = conn
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            f(&conn)
        })
        .await
        // A cancelled or panicked worker surfaces as a typed failure.
        .map_err(DbError::from)?
    }
}

/// Unix timestamp in seconds; shared clock helper for every table module
/// and the boot path. A clock set before the unix epoch (misconfigured
/// host) clamps to the epoch instead of panicking.
pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
