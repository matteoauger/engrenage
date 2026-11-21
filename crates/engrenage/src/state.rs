use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Context;
use downloader::Downloader;
use tokio::sync::watch;

use bridge::session::Session;
use bridge::status::StatusBridge;
use gameserver::process::ServerStatus;

use crate::lifecycle::ServerManager;
use crate::lifecycle::spawn_session_supervisor;
use db::Db;

/// Single-producer, many-consumer channel holding the current console
/// session: engrenage lifecycle code produces (`start`/`restart` set a
/// fresh `Session`, `stop`/external-exit set `None`), WebSocket handlers
/// consume. `watch` fits exactly: awaiting changes for free, and a cheap
/// `current()` snapshot at connect time.
#[derive(Clone)]
pub struct SessionSlot {
    tx: watch::Sender<Option<Arc<Session>>>,
    rx: watch::Receiver<Option<Arc<Session>>>,
    /// Serializes slot mutations so [`SessionSlot::clear_if_current`]'s
    /// check-and-clear is atomic against a concurrent `set`. Shared across
    /// clones: every `SessionSlot` handle guards the same channel.
    ///
    /// A `std::sync::Mutex` is sound here only because the guard is never
    /// held across an `.await`: both mutators are sync functions. Keep it
    /// that way — if a mutation ever becomes async, switch to
    /// `tokio::sync::Mutex` (a blocking guard across an await stalls the
    /// whole runtime thread).
    write_lock: Arc<Mutex<()>>,
}

impl SessionSlot {
    pub fn new() -> Self {
        let (tx, rx) = watch::channel(None);
        Self {
            tx,
            rx,
            write_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Replace the current session (or clear it with `None`). The previous
    /// session is dropped once every consumer has released its `Arc`.
    pub fn set(&self, session: Option<Arc<Session>>) {
        // Sync guard, no await inside: see `write_lock`.
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.tx.send_replace(session);
    }

    /// The current session snapshot.
    pub fn current(&self) -> Option<Arc<Session>> {
        self.rx.borrow().clone()
    }

    /// Clear the slot only if the current session is still `expected`
    /// (identity: `Arc::ptr_eq`). Returns whether it was cleared. Used by
    /// the lifecycle teardown paths so a session seeded by a concurrent
    /// start/restart between the caller's snapshot and this call is never
    /// wiped.
    pub fn clear_if_current(&self, expected: &Arc<Session>) -> bool {
        // Sync guard, no await inside: see `write_lock`. The borrow guard
        // must end before `send_replace`: both take the watch channel's
        // internal lock.
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let is_current = {
            let borrowed = self.rx.borrow();
            borrowed
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, expected))
        };
        if is_current {
            self.tx.send_replace(None);
            true
        } else {
            false
        }
    }

    /// Subscribe to session changes; the receiver sees the current value
    /// immediately and every replacement afterwards.
    pub fn subscribe(&self) -> watch::Receiver<Option<Arc<Session>>> {
        self.rx.clone()
    }
}

impl Default for SessionSlot {
    fn default() -> Self {
        Self::new()
    }
}

/// Shared services that outlive individual requests: the version
/// downloader, the game server process manager, the console session slot
/// and the boot-level status broadcast. Grouped so callers that need only
/// persistence (config + db) never have to see download or process
/// machinery.
#[derive(Clone)]
pub struct Services {
    /// Version discovery + tarball downloads (see `versions`).
    pub downloader: Arc<Downloader>,
    /// The running game server process (see `lifecycle::server_manager`).
    pub server: Arc<ServerManager>,
    /// The current console session (`None` when no server session is open).
    pub session: SessionSlot,
    /// Boot-level status broadcast (see `bridge::status`): spawned once,
    /// running for the process lifetime, never session-scoped.
    pub status_bridge: Arc<StatusBridge>,
}

/// Shared state handed to every handler.
#[derive(Clone)]
pub struct AppState {
    /// The configuration store: in-memory truth plus the file-backed
    /// write path (see `config::ConfigStore`). Reads are cheap clones.
    pub config: Arc<config::ConfigStore>,
    pub db: Arc<Db>,
    /// Downloader runtime settings (feed/CDN URLs, refresh cadence). Not
    /// user-editable and outside the TOML model; tests inject a local mock.
    pub downloader_settings: downloader::Settings,
    pub services: Arc<Services>,
}

impl AppState {
    pub fn new(
        config_store: config::ConfigStore,
        db: Db,
        downloader_settings: downloader::Settings,
    ) -> anyhow::Result<Self> {
        // The shared downloader instance for all version work; an invalid
        // `cdn_base_url` fails fast here so a broken setting can never boot.
        let downloader = Downloader::new(
            downloader_settings.clone(),
            config_store.get().downloads_dir(),
        )
        .context("invalid downloader configuration")?;

        let server = Arc::new(ServerManager::new());

        // Boot-level status source: the bridge must stay engrenage-agnostic
        // (no ManagerError), so manager failures map to `Unknown` inside
        // the closure. One allocation; called from a single poll task.
        let status_server = Arc::clone(&server);
        let status_fn: Box<dyn Fn() -> ServerStatus + Send> =
            Box::new(move || status_server.status().unwrap_or(ServerStatus::Unknown));
        let status_bridge = Arc::new(StatusBridge::spawn(status_fn));

        let services = Arc::new(Services {
            downloader: Arc::new(downloader),
            server,
            session: SessionSlot::new(),
            status_bridge,
        });
        // External-exit supervisor: clears the session slot when the
        // process dies without engrenage having stopped it (crash,
        // console-typed stop). Boot-level, like the status bridge.
        spawn_session_supervisor(Arc::clone(&services));

        Ok(Self {
            config: Arc::new(config_store),
            db: Arc::new(db),
            downloader_settings,
            services,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn session_slot_should_start_empty() {
        let slot = SessionSlot::new();
        assert!(slot.current().is_none());
    }

    #[tokio::test]
    async fn session_slot_should_reflect_the_latest_set() {
        let slot = SessionSlot::new();
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, b"").expect("creating the log");

        let session = Arc::new(Session::spawn(log).expect("session"));
        slot.set(Some(Arc::clone(&session)));
        assert!(Arc::ptr_eq(&slot.current().unwrap(), &session));

        slot.set(None);
        assert!(slot.current().is_none());
    }

    #[tokio::test]
    async fn session_slot_should_notify_subscribers_on_change() {
        let slot = SessionSlot::new();
        let mut rx = slot.subscribe();
        assert!(rx.borrow().is_none());

        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, b"").expect("creating the log");
        slot.set(Some(Arc::new(Session::spawn(log).expect("session"))));

        tokio::time::timeout(Duration::from_secs(1), rx.changed())
            .await
            .expect("change notification")
            .expect("channel open");
        assert!(rx.borrow().is_some());
    }

    #[tokio::test]
    async fn clear_if_current_should_clear_only_the_matching_session() {
        let slot = SessionSlot::new();
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, b"").expect("creating the log");
        let first = Arc::new(Session::spawn(log.clone()).expect("session"));
        let second = Arc::new(Session::spawn(log).expect("session"));

        slot.set(Some(Arc::clone(&first)));

        // A different session is never cleared.
        assert!(!slot.clear_if_current(&second));
        assert!(slot.current().is_some());

        assert!(slot.clear_if_current(&first));
        assert!(slot.current().is_none());

        // Clearing an empty slot is a no-op.
        assert!(!slot.clear_if_current(&first));
    }

    /// A session seeded between the caller's snapshot and the clear
    /// survives: the identity check makes a stale clear a no-op instead of
    /// wiping the fresh session of a newly running server.
    #[tokio::test]
    async fn clear_if_current_should_not_wipe_a_session_set_after_the_snapshot() {
        let slot = SessionSlot::new();
        let tmp = tempfile::tempdir().expect("temp dir");
        let log = tmp.path().join("manager-console.out");
        std::fs::write(&log, b"").expect("creating the log");
        let stale = Arc::new(Session::spawn(log.clone()).expect("session"));
        let fresh = Arc::new(Session::spawn(log).expect("session"));

        slot.set(Some(Arc::clone(&stale)));
        let snapshot = slot.current().expect("snapshot");

        // The concurrent producer replaces the session before the clear.
        slot.set(Some(Arc::clone(&fresh)));
        assert!(!slot.clear_if_current(&snapshot));
        assert!(Arc::ptr_eq(&slot.current().expect("fresh session"), &fresh));
    }
}
