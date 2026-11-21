//! Boot-time autostart of the assigned game server.
//!
//! `[server] autostart_gameserver` is consumed exactly once, when the
//! manager boots. The behavior is fire-and-forget from the boot path:
//! every outcome is logged, recorded on the manager (surfaced by the
//! status endpoint) and swallowed — the dashboard must come up even when
//! the game server cannot. A crashed server stays `Failed` until it is
//! started again; autostart is not crash supervision.

use std::sync::Arc;

use db::audit;

use crate::lifecycle::server_manager::AutostartOutcome;
use crate::lifecycle::server_state;
use crate::state::AppState;

/// Start the assigned game server when `[server] autostart_gameserver`
/// is set. Never returns an error: outcomes are logged and recorded on
/// the manager, and a successful start is additionally recorded in the
/// audit log under the synthetic `system` actor (autostart is a boot
/// behavior, not a user action).
///
/// Shutdown note: if the shutdown signal arrives while this task is
/// still running, the stop task can observe an empty slot (`NotRunning`)
/// before the spawn lands; a child spawned in that window is killed by
/// the process drop backstop at manager exit rather than gracefully
/// stopped. No orphan is possible. For postmortems: the stop task's
/// "game server was not running" log and this task's spawn can appear in
/// either order in that window.
pub async fn autostart_if_enabled(state: Arc<AppState>) {
    if !state.config.get().server.autostart_gameserver {
        tracing::debug!("gameserver autostart disabled");
        return;
    }

    // Check first, then try: a missing assignment is a skip (no start
    // attempt); an unreadable assignment and everything else that
    // prevents the start are failures.
    let server = Arc::clone(&state.services.server);
    match server_state::assigned_version(&state).await {
        Err(err) => {
            tracing::error!("autostart failed: could not read the assigned version: {err}");
            server.set_autostart_outcome(AutostartOutcome::Failed {
                message: format!("could not read the assigned version: {err}"),
            });
        }
        Ok(None) => {
            tracing::info!("autostart skipped: no version is assigned");
            server.set_autostart_outcome(AutostartOutcome::SkippedNoVersion);
        }
        Ok(Some(version)) => {
            tracing::info!(version = %version, "autostarting the assigned game server");
            // The shared helper seeds the console session like the route
            // handler does, so both call-sites cannot drift.
            match crate::lifecycle::start_and_seed(&state).await {
                Ok(()) => {
                    tracing::info!("game server autostarted");
                    server.set_autostart_outcome(AutostartOutcome::Started);
                    audit::record(
                        &state.db,
                        "server_start",
                        "system",
                        Some("autostart".to_owned()),
                    )
                    .await;
                }
                Err(err) => {
                    tracing::error!("autostart failed: {err}");
                    server.set_autostart_outcome(AutostartOutcome::Failed {
                        message: err.to_string(),
                    });
                }
            }
        }
    }
}
