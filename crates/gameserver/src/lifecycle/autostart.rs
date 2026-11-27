//! Boot-time autostart policy for the assigned game server.

use crate::lifecycle::server_manager::AutostartOutcome;
use crate::state::GameServer;

/// Start the assigned server when autostart is enabled and record the result.
///
/// Returns `None` when autostart is disabled. This service does not write an
/// audit event or create a console WebSocket session; those are application
/// adapter responsibilities.
pub async fn autostart_if_enabled(state: &GameServer) -> Option<AutostartOutcome> {
    if !state.config.get().server.autostart_gameserver {
        tracing::debug!("gameserver autostart disabled");
        return None;
    }

    let outcome = match state.assigned_version().await {
        Err(err) => {
            tracing::error!("autostart failed: could not read the assigned version: {err}");
            AutostartOutcome::Failed {
                message: format!("could not read the assigned version: {err}"),
            }
        }
        Ok(None) => {
            tracing::info!("autostart skipped: no version is assigned");
            AutostartOutcome::SkippedNoVersion
        }
        Ok(Some(version)) => {
            tracing::info!(version = %version, "autostarting the assigned game server");
            match state.start().await {
                Ok(()) => {
                    tracing::info!("game server autostarted");
                    AutostartOutcome::Started
                }
                Err(err) => {
                    tracing::error!("autostart failed: {err}");
                    AutostartOutcome::Failed {
                        message: err.to_string(),
                    }
                }
            }
        }
    };

    state.services.server.set_autostart_outcome(outcome.clone());
    Some(outcome)
}
