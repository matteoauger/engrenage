//! VintageStory server module
//! Contains utilities, managers and different objects related to the lifecycle
//! of a VintageStory server. This acts as a transitory layer.
//! The actual server running is in the `server` crate.
pub mod autostart;
pub mod error;
pub mod server_manager;
pub mod server_state;

pub use server_manager::ServerManager;

use std::sync::Arc;

use bridge::session::Session;
use gameserver::process::ServerStatus;

use crate::lifecycle::error::ManagerError;
use crate::state::AppState;
use crate::state::Services;

/// Start the assigned version and seed the console session slot with a
/// fresh [`Session`].
///
/// One shared helper for the route handler and the boot autostart so the
/// session seeding cannot drift between call-sites. A session spawn
/// failure (log file I/O) is non-fatal: the server is already running,
/// so the start still succeeds and the console stays unavailable.
pub async fn start_and_seed(state: &AppState) -> Result<(), ManagerError> {
    state.services.server.clone().start(state).await?;
    seed_session(state);
    Ok(())
}

/// Gracefully stop the running server, then clear the session slot — but
/// only the session that was current before the stop. A concurrent start
/// that completed in the meantime may already have seeded a fresh session
/// for a newly running server, and that one must survive the clear.
pub async fn stop_and_clear(state: &AppState) -> Result<(), ManagerError> {
    let current = state.services.session.current();
    state.services.server.clone().stop().await?;
    if let Some(current) = current {
        state.services.session.clear_if_current(&current);
    }
    Ok(())
}

/// Restart (atomic stop+start inside the manager), then seed a fresh
/// session. The manager owns the atomicity; seeding happens after it
/// reports success.
pub async fn restart_and_seed(state: &AppState) -> Result<(), ManagerError> {
    state.services.server.clone().restart(state).await?;
    seed_session(state);
    Ok(())
}

/// Spawn a console session for the freshly started server and place it in
/// the slot. Non-fatal on failure (logged): the console is a view, not a
/// dependency.
fn seed_session(state: &AppState) {
    let log_path = state
        .config
        .get()
        .server_data_dir()
        .join("Logs")
        .join("manager-console.out");
    match Session::spawn(log_path) {
        Ok(session) => state.services.session.set(Some(Arc::new(session))),
        Err(err) => tracing::warn!("console session could not start: {err}"),
    }
}

/// External-exit supervisor: clears the session slot when the server
/// process is gone without engrenage having cleared it — a crash, an
/// externally killed child, or a console-typed stop.
///
/// Boot-level, spawned once with the app state, polling rather than
/// reacting to status broadcasts: the `Failed` state of an externally
/// killed child is *observed*, not persistent — whichever reader sees the
/// exit first finalizes it, and later reads report the finalized `Stopped`.
/// A broadcast-driven supervisor would therefore miss exits observed by
/// another reader (the HTTP status endpoint, a WS status client). Polling
/// `session Some && status Stopped/Failed` cannot miss one, and the phase
/// atomic guarantees a start/stop/restart never reports `Stopped`/`Failed`
/// mid-operation, so a fresh start can never be torn down by a stale read.
///
/// The clear itself is identity-checked (`clear_if_current`): a session
/// seeded by a concurrent start between this poll's snapshot and the
/// status read is never wiped — only the session the server was actually
/// gone for.
pub fn spawn_session_supervisor(services: Arc<Services>) {
    const SUPERVISOR_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);

    let session = services.session.clone();
    let server = Arc::clone(&services.server);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(SUPERVISOR_INTERVAL).await;
            let Some(current) = session.current() else {
                continue;
            };
            if matches!(
                server.status(),
                Ok(ServerStatus::Stopped | ServerStatus::Failed { .. })
            ) && session.clear_if_current(&current)
            {
                tracing::debug!("session supervisor: server is gone, clearing session");
            }
        }
    });
}
