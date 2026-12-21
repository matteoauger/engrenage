use axum::{Json, extract::State};
use gameserver::ServerStatus;

use crate::{error::AppError, metrics::MetricsSnapshot, state::AppState};

/// Return the most recently sampled process and player measurements.
pub async fn get(State(state): State<AppState>) -> Result<Json<MetricsSnapshot>, AppError> {
    let snapshot = state.services.metrics.read().await.clone();
    let status = state
        .services
        .server
        .status()
        .unwrap_or(ServerStatus::Unknown);
    let snapshot = match status {
        ServerStatus::Running { pid, .. } => {
            let current_session = state.services.session.current();
            if snapshot.process_pid == Some(pid)
                && current_session.as_ref().is_some_and(|session| {
                    snapshot.session_started_at == Some(session.started_at())
                })
            {
                snapshot
            } else {
                MetricsSnapshot::default()
            }
        }
        ServerStatus::Stopped | ServerStatus::Failed { .. } => MetricsSnapshot {
            players_online: Some(0),
            ..MetricsSnapshot::default()
        },
        _ => MetricsSnapshot::default(),
    };
    Ok(Json(snapshot))
}
