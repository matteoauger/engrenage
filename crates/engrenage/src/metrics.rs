use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bridge::{protocol::ConsoleMessage, session::Session};
use gameserver::ServerStatus;
use gameserver::metrics::{
    MetricCommand, TemporalStorm, WorldMode, metric_reply_complete, parse_game_time,
    parse_temporal_storm, parse_world_mode,
};
use serde::Serialize;
use system::metrics::ProcessMetricsSampler;

use crate::state::Services;

/// Cached dashboard measurements. Unknown observations are represented by
/// `None`; in particular, unreliable player presence is not reported as zero.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricsSnapshot {
    /// Internal identity: do not expose process or session identifiers.
    #[serde(skip)]
    pub process_pid: Option<u32>,
    #[serde(skip)]
    pub session_started_at: Option<SystemTime>,
    pub process: Option<ProcessSnapshot>,
    pub players_online: Option<usize>,
    pub players_observed_at_ms: Option<u64>,
    pub game_time: Option<Observed<String>>,
    pub temporal_storm: Option<Observed<TemporalStorm>>,
    pub world_mode: Option<Observed<WorldMode>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Observed<T> {
    pub value: T,
    pub observed_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessSnapshot {
    /// Percent of one logical CPU core; values may exceed 100%.
    pub cpu_percent: Option<f64>,
    /// Effective logical-core capacity available to the VS process.
    pub cpu_capacity_cores: Option<f64>,
    pub resident_bytes: u64,
    /// Host RAM, capped by the VS process's cgroup v2 memory limit if set.
    pub memory_capacity_bytes: Option<u64>,
    pub observed_at_ms: u64,
}

// Procfs reads are cheap; the slower VS commands are scheduled separately
// below so more dashboard viewers do not increase command traffic.
const PROCESS_SAMPLE_INTERVAL: Duration = Duration::from_secs(1);

pub(crate) fn spawn_sampler(services: Arc<Services>) {
    spawn_vintage_sampler(Arc::clone(&services));
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(500));
        let mut process_sampler = ProcessMetricsSampler::default();
        let mut sampled_pid = None;
        let mut sampled_session: Option<Arc<Session>> = None;
        let mut next_process_sample = tokio::time::Instant::now();
        loop {
            interval.tick().await;
            let status = services.server.status().unwrap_or(ServerStatus::Unknown);
            let observed_at_ms = epoch_millis();
            let pid = match &status {
                ServerStatus::Running { pid, .. } => Some(*pid),
                _ => None,
            };
            let session = pid.and_then(|_| services.session.current());
            let session_changed = match (&sampled_session, &session) {
                (Some(previous), Some(current)) => !Arc::ptr_eq(previous, current),
                (None, None) => false,
                _ => true,
            };
            if session_changed {
                sampled_session = session;
                process_sampler.reset();
                sampled_pid = None;
            }
            let process = match pid {
                Some(pid) => {
                    let process_changed = sampled_pid != Some(pid);
                    if process_changed {
                        process_sampler.reset();
                        sampled_pid = Some(pid);
                    }
                    let now = tokio::time::Instant::now();
                    if process_changed || now >= next_process_sample {
                        next_process_sample = now + PROCESS_SAMPLE_INTERVAL;
                        match tokio::task::spawn_blocking(move || {
                            let sample = process_sampler.sample(pid);
                            (process_sampler, sample)
                        })
                        .await
                        {
                            Ok((sampler, Ok(sample))) => {
                                process_sampler = sampler;
                                Some(ProcessSnapshot {
                                    cpu_percent: sample.cpu_percent,
                                    cpu_capacity_cores: sample.cpu_capacity_cores,
                                    resident_bytes: sample.resident_bytes,
                                    memory_capacity_bytes: sample.memory_capacity_bytes,
                                    observed_at_ms,
                                })
                            }
                            Ok((sampler, Err(error))) => {
                                process_sampler = sampler;
                                tracing::debug!(pid, %error, "could not sample server process metrics");
                                None
                            }
                            Err(error) => {
                                process_sampler = ProcessMetricsSampler::default();
                                tracing::debug!(pid, %error, "process metric sampling task failed");
                                None
                            }
                        }
                    } else {
                        services.metrics.read().await.process.clone()
                    }
                }
                None => {
                    process_sampler.reset();
                    sampled_pid = None;
                    None
                }
            };

            let (players_online, players_observed_at_ms) = match &status {
                ServerStatus::Stopped | ServerStatus::Failed { .. } => {
                    (Some(0), Some(observed_at_ms))
                }
                ServerStatus::Running { .. } => services
                    .session
                    .current()
                    .map(|session| session.console().presence_snapshot())
                    .filter(|presence| presence.is_reliable())
                    .map(|presence| (Some(presence.online_names().len()), Some(observed_at_ms)))
                    .unwrap_or((None, None)),
                _ => (None, None),
            };

            let mut snapshot = services.metrics.write().await;
            if session_changed {
                snapshot.game_time = None;
                snapshot.temporal_storm = None;
                snapshot.world_mode = None;
            }
            snapshot.process_pid = pid;
            snapshot.session_started_at =
                sampled_session.as_ref().map(|session| session.started_at());
            snapshot.process = process;
            snapshot.players_online = players_online;
            snapshot.players_observed_at_ms = players_observed_at_ms;
        }
    });
}

fn epoch_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(0)
}

const GAME_TIME_INTERVAL: Duration = Duration::from_secs(30);
const STORM_INTERVAL: Duration = Duration::from_secs(60);
const WORLD_MODE_INTERVAL: Duration = Duration::from_secs(2 * 60);
const COMMAND_RESPONSE_TIMEOUT: Duration = Duration::from_secs(3);

fn spawn_vintage_sampler(services: Arc<Services>) {
    tokio::spawn(async move {
        let mut current_session = None;
        let mut next_game_time = tokio::time::Instant::now();
        let mut next_storm = next_game_time;
        let mut next_world_mode = next_game_time;

        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let status = services.server.status().unwrap_or(ServerStatus::Unknown);
            let active = matches!(status, ServerStatus::Running { .. });
            let session = active.then(|| services.session.current()).flatten();
            let session_changed = match (&current_session, &session) {
                (Some(previous), Some(current)) => !Arc::ptr_eq(previous, current),
                (None, None) => false,
                _ => true,
            };
            if session_changed {
                current_session = session.clone();
                next_game_time = tokio::time::Instant::now();
                next_storm = next_game_time;
                next_world_mode = next_game_time;
                let mut snapshot = services.metrics.write().await;
                snapshot.game_time = None;
                snapshot.temporal_storm = None;
                snapshot.world_mode = None;
            }
            let Some(session) = session else {
                continue;
            };

            let now = tokio::time::Instant::now();
            if now >= next_game_time {
                next_game_time = now + GAME_TIME_INTERVAL;
                if let Some(value) = query_metric(
                    &services,
                    &session,
                    MetricCommand::GameTime,
                    parse_game_time,
                )
                .await
                {
                    store_metric(&services, &session, value, |snapshot, observed| {
                        snapshot.game_time = Some(observed);
                    })
                    .await;
                }
            }
            if next_storm <= tokio::time::Instant::now() {
                next_storm = tokio::time::Instant::now() + STORM_INTERVAL;
                if let Some(value) = query_metric(
                    &services,
                    &session,
                    MetricCommand::TemporalStorm,
                    parse_temporal_storm,
                )
                .await
                {
                    store_metric(&services, &session, value, |snapshot, observed| {
                        snapshot.temporal_storm = Some(observed);
                    })
                    .await;
                }
            }
            if next_world_mode <= tokio::time::Instant::now() {
                next_world_mode = tokio::time::Instant::now() + WORLD_MODE_INTERVAL;
                if let Some(value) = query_metric(
                    &services,
                    &session,
                    MetricCommand::WorldMode,
                    parse_world_mode,
                )
                .await
                {
                    store_metric(&services, &session, value, |snapshot, observed| {
                        snapshot.world_mode = Some(observed);
                    })
                    .await;
                }
            }
        }
    });
}

async fn store_metric<T>(
    services: &Services,
    session: &Arc<Session>,
    value: T,
    store: impl FnOnce(&mut MetricsSnapshot, Observed<T>),
) {
    let mut snapshot = services.metrics.write().await;
    if services
        .session
        .current()
        .is_some_and(|current| Arc::ptr_eq(&current, session))
        && matches!(services.server.status(), Ok(ServerStatus::Running { .. }))
    {
        store(
            &mut snapshot,
            Observed {
                value,
                observed_at_ms: epoch_millis(),
            },
        );
    }
}

async fn query_metric<T>(
    services: &Services,
    session: &Arc<Session>,
    command: MetricCommand,
    parse: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    let mut receiver = session.console().subscribe();
    let command_line = command.as_command();
    if let Err(error) = services.server.dispatch_metric_command(command).await {
        tracing::debug!(command = command_line, %error, "could not dispatch dashboard metric command");
        return None;
    }

    let marker = format!("Handling Console Command {command_line}");
    let mut output = String::new();
    let deadline = tokio::time::Instant::now() + COMMAND_RESPONSE_TIMEOUT;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            tracing::debug!(command = command_line, "dashboard metric command timed out");
            return None;
        }
        let message = match tokio::time::timeout(remaining, receiver.recv()).await {
            Ok(Ok(ConsoleMessage::Output { data, .. })) => data,
            Ok(Ok(_)) => continue,
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped))) => {
                tracing::debug!(
                    command = command_line,
                    skipped,
                    "dashboard metric output lagged"
                );
                return None;
            }
            Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => return None,
            Err(_) => {
                tracing::debug!(command = command_line, "dashboard metric command timed out");
                return None;
            }
        };
        output.push_str(&message);
        if output.len() > 32 * 1024 {
            tracing::debug!(
                command = command_line,
                "dashboard metric output exceeded limit"
            );
            return None;
        }
        match captured_reply(command, &marker, &output) {
            ReplyProgress::Incomplete => continue,
            ReplyProgress::Interrupted => return None,
            ReplyProgress::Complete(response) => {
                let still_current = services
                    .session
                    .current()
                    .is_some_and(|current| Arc::ptr_eq(&current, session))
                    && matches!(services.server.status(), Ok(ServerStatus::Running { .. }));
                return still_current.then(|| parse(response)).flatten();
            }
        }
    }
}

enum ReplyProgress<'a> {
    Incomplete,
    Interrupted,
    Complete(&'a str),
}

fn captured_reply<'a>(command: MetricCommand, marker: &str, output: &'a str) -> ReplyProgress<'a> {
    let Some(marker_position) = output.find(marker) else {
        return ReplyProgress::Incomplete;
    };
    let marker_end = marker_position + marker.len();
    let Some(newline_offset) = output[marker_end..].find('\n') else {
        return ReplyProgress::Incomplete;
    };
    let line_end = marker_end + newline_offset;
    // `/time` must not accidentally match `/time set ...`, and similarly
    // for other commands which share a prefix with mutating commands.
    if !output[marker_end..line_end].trim().is_empty() {
        return ReplyProgress::Interrupted;
    }

    let response = &output[line_end + 1..];
    let (response, interrupted) =
        if let Some((preceding, _)) = response.split_once("Handling Console Command ") {
            (preceding, true)
        } else {
            (response, false)
        };
    if metric_reply_complete(command, response) {
        ReplyProgress::Complete(response)
    } else if interrupted {
        ReplyProgress::Interrupted
    } else {
        ReplyProgress::Incomplete
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_reply_should_ignore_preceding_output_and_refuse_interleaved_commands() {
        let output = "Unrelated output\n\
                      [Server Notification] Handling Console Command /time \n\
                      [Server Notification] Handling Console Command /help \n\
                      Server time: 1. May, Year 0, 11:49\n";
        assert!(matches!(
            captured_reply(
                MetricCommand::GameTime,
                "Handling Console Command /time",
                output
            ),
            ReplyProgress::Interrupted
        ));
    }

    #[test]
    fn metric_reply_should_not_match_prefix_of_mutating_command() {
        let output =
            "[Server Notification] Handling Console Command /time set 12\nServer time: 12:00\n";
        assert!(matches!(
            captured_reply(
                MetricCommand::GameTime,
                "Handling Console Command /time",
                output
            ),
            ReplyProgress::Interrupted
        ));
    }
}
