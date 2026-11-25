//! WebSocket-session integration around gameserver lifecycle operations.

pub mod autostart;
pub mod error;

use std::sync::Arc;

use bridge::session::Session;
use gameserver::lifecycle::error::ManagerError;

use crate::state::AppState;

/// Start the assigned version, then publish a fresh console session.
pub async fn start_and_seed(state: &AppState) -> Result<(), ManagerError> {
    state.services.server.start().await?;
    seed_session(state);
    Ok(())
}

/// Stop the server and clear only the session that was active before the stop.
pub async fn stop_and_clear(state: &AppState) -> Result<(), ManagerError> {
    let current = state.services.session.current();
    state.services.server.stop().await?;
    if let Some(current) = current {
        state.services.session.clear_if_current(&current);
    }
    Ok(())
}

/// Restart the server and publish a fresh console session.
pub async fn restart_and_seed(state: &AppState) -> Result<(), ManagerError> {
    state.services.server.restart().await?;
    seed_session(state);
    Ok(())
}

pub(crate) fn seed_session(state: &AppState) {
    match Session::spawn(state.services.server.console_log_path()) {
        Ok(session) => state.services.session.set(Some(Arc::new(session))),
        Err(err) => tracing::warn!("console session could not start: {err}"),
    }
}
