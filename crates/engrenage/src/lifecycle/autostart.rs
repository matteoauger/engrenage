//! Application boot hook for the server-domain autostart service.

use std::sync::Arc;

use db::audit;
use gameserver::AutostartOutcome;

use crate::state::AppState;

/// Run domain autostart without delaying dashboard startup, then perform the
/// application-only console-session and audit side effects.
pub async fn autostart_if_enabled(state: Arc<AppState>) {
    let outcome =
        gameserver::lifecycle::autostart::autostart_if_enabled(&state.services.server).await;

    if outcome == Some(AutostartOutcome::Started) {
        crate::lifecycle::seed_session(&state);
        audit::record(
            &state.db,
            "server_start",
            "system",
            Some("autostart".to_owned()),
        )
        .await;
    }
}
