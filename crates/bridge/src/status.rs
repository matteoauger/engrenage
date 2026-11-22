//! `StatusBridge`: polls the server status and broadcasts it on change.
//!
//! Boot-level singleton: spawned once at boot and running for the process
//! lifetime, independent of any session — clients can connect before any
//! server start. The status source is a boxed closure returning a plain
//! [`ServerStatus`] (not `Result`): the bridge must not know engrenage's
//! error types, so engrenage maps its failures to `ServerStatus::Unknown`
//! inside the closure. One allocation at boot; boxing is fine here since a
//! generic parameter would infect every downstream type for zero gain.

use std::time::Duration;

use gameserver::process::ServerStatus;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

use crate::protocol::{ServerState, StatusMessage};

/// Broadcast queue capacity for status transitions. They are rare; 16 is
/// plenty and keeps the channel cheap.
pub const STATUS_CHANNEL_SIZE: usize = 16;

/// How often the status task polls the injected status function.
const STATUS_POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Broadcasts status changes.
pub struct StatusBridge {
    /// Broadcast end of the status channel; cloned into the poll task,
    /// `subscribe()`d by every WebSocket client.
    tx: broadcast::Sender<StatusMessage>,
    /// Cancels the poll task on drop. The task self-terminates within one
    /// poll interval; a `JoinHandle` is deliberately not kept — `Drop`
    /// cannot await it, and cancellation is all the control needed.
    cancel: CancellationToken,
}

impl StatusBridge {
    /// Spawns the status bridge around the given status source.
    ///
    /// The closure must be cheap and non-blocking —
    /// `ServerManager::status()` guarantees that (a `try_lock` + `try_wait`).
    /// Must be called with a tokio runtime available (it spawns the poll
    /// task).
    pub fn spawn(status_fn: Box<dyn Fn() -> ServerStatus + Send>) -> Self {
        let (tx, _rx) = broadcast::channel(STATUS_CHANNEL_SIZE);
        let cancel = CancellationToken::new();
        let task = tokio::spawn(poll_task(status_fn, tx.clone(), cancel.clone()));

        // The task is intentionally not joinable from `Drop` (no
        // `block_on`); its handle is dropped here, detaching it until the
        // cancel token fires (see the struct docs and `Drop` impl).
        drop(task);
        Self { tx, cancel }
    }

    /// A receiver for status messages: one per WebSocket client.
    pub fn subscribe(&self) -> broadcast::Receiver<StatusMessage> {
        self.tx.subscribe()
    }
}

impl Drop for StatusBridge {
    fn drop(&mut self) {
        // The poll task exits within one poll interval after cancellation
        // (see `ConsoleBridge`'s drop rationale: `Drop` cannot await).
        self.cancel.cancel();
    }
}

/// Poll loop: every [`STATUS_POLL_INTERVAL`], read the status and broadcast
/// **only on state or pid change** — uptime changes every read and is
/// excluded from change detection (clients tick it locally from the
/// snapshot value).
async fn poll_task(
    status_fn: Box<dyn Fn() -> ServerStatus + Send>,
    tx: broadcast::Sender<StatusMessage>,
    cancel: CancellationToken,
) {
    let mut last_key: Option<BroadcastKey> = None;

    loop {
        tokio::select! {
            _ = cancel.cancelled() => break,
            _ = tokio::time::sleep(STATUS_POLL_INTERVAL) => {}
        }

        let status = status_fn();
        let key = BroadcastKey::of(&status);
        if last_key.as_ref() != Some(&key) {
            let _ = tx.send(StatusMessage::from(&status));
            last_key = Some(key);
        }
    }
}

/// Everything broadcast-worthy about a status, with uptime stripped out.
#[derive(Debug, PartialEq, Eq)]
struct BroadcastKey(u8, Option<u32>, Option<String>);

impl BroadcastKey {
    fn of(status: &ServerStatus) -> Self {
        match status {
            ServerStatus::Stopped => Self(0, None, None),
            ServerStatus::Starting => Self(1, None, None),
            ServerStatus::Running { pid, .. } => Self(2, Some(*pid), None),
            ServerStatus::Stopping => Self(3, None, None),
            ServerStatus::Failed { message } => Self(4, None, Some(message.clone())),
            ServerStatus::Unknown => Self(5, None, None),
        }
    }
}

impl From<&ServerStatus> for StatusMessage {
    fn from(status: &ServerStatus) -> Self {
        let (state, pid, uptime_ms, detail) = match status {
            ServerStatus::Stopped => (ServerState::Stopped, None, None, None),
            ServerStatus::Starting => (ServerState::Starting, None, None, None),
            ServerStatus::Running { pid, uptime } => (
                ServerState::Running,
                Some(*pid),
                uptime.map(|d| d.as_millis() as u64),
                None,
            ),
            ServerStatus::Stopping => (ServerState::Stopping, None, None, None),
            ServerStatus::Failed { message } => {
                (ServerState::Failed, None, None, Some(message.clone()))
            }
            ServerStatus::Unknown => (ServerState::Unknown, None, None, None),
        };

        StatusMessage::Status {
            state,
            pid,
            uptime_ms,
            detail,
            // Supervisor-level conversions stay assignment-agnostic: the
            // engrenage status stream populates the extras.
            assigned_version: None,
            autostart: None,
            autostart_message: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio::sync::broadcast::error::TryRecvError;

    const TIMEOUT: Duration = Duration::from_secs(2);
    /// Long enough to cover at least two poll intervals.
    const TWO_POLLS: Duration = Duration::from_millis(600);

    /// Builds a fake status source: 0 → stopped, any other value → running
    /// with that value as pid and a frozen uptime (excluded from change
    /// detection, so it must not trigger broadcasts).
    fn status_source(counter: Arc<AtomicU32>) -> Box<dyn Fn() -> ServerStatus + Send> {
        Box::new(move || match counter.load(Ordering::SeqCst) {
            0 => ServerStatus::Stopped,
            pid => ServerStatus::Running {
                pid,
                uptime: Some(Duration::from_millis(100)),
            },
        })
    }

    /// Receives one message within the test timeout, unwrapping both layers.
    async fn recv_one(receiver: &mut broadcast::Receiver<StatusMessage>) -> StatusMessage {
        tokio::time::timeout(TIMEOUT, receiver.recv())
            .await
            .expect("timed out waiting for a status")
            .expect("broadcast closed unexpectedly")
    }

    /// A state transition (stopped → running) is broadcast, including the
    /// frozen uptime value carried along at broadcast time.
    #[tokio::test]
    async fn status_bridge_should_broadcast_on_state_transition() {
        let counter = Arc::new(AtomicU32::new(0));
        let bridge = StatusBridge::spawn(status_source(counter.clone()));
        let mut receiver = bridge.subscribe();

        // First poll: the initial state is broadcast.
        assert_eq!(
            recv_one(&mut receiver).await,
            StatusMessage::Status {
                state: ServerState::Stopped,
                pid: None,
                uptime_ms: None,
                detail: None,
                assigned_version: None,
                autostart: None,
                autostart_message: None,
            }
        );

        counter.store(4242, Ordering::SeqCst);
        assert_eq!(
            recv_one(&mut receiver).await,
            StatusMessage::Status {
                state: ServerState::Running,
                pid: Some(4242),
                uptime_ms: Some(100),
                detail: None,
                assigned_version: None,
                autostart: None,
                autostart_message: None,
            }
        );
    }

    /// A status that only changes its uptime is not broadcast: clients tick
    /// uptime locally from the snapshot value.
    #[tokio::test]
    async fn status_bridge_should_not_broadcast_when_unchanged() {
        let bridge = StatusBridge::spawn(Box::new(|| ServerStatus::Stopped));
        let mut receiver = bridge.subscribe();

        // Setup: the first poll broadcasts the initial state.
        assert_eq!(
            recv_one(&mut receiver).await,
            StatusMessage::Status {
                state: ServerState::Stopped,
                pid: None,
                uptime_ms: None,
                detail: None,
                assigned_version: None,
                autostart: None,
                autostart_message: None,
            }
        );

        // Two more polls pass with an unchanged status: nothing is sent.
        tokio::time::sleep(TWO_POLLS).await;
        assert!(matches!(receiver.try_recv(), Err(TryRecvError::Empty)));
    }

    /// A pid change with an otherwise identical status is broadcast.
    #[tokio::test]
    async fn status_bridge_should_broadcast_on_pid_change() {
        let counter = Arc::new(AtomicU32::new(1));
        let bridge = StatusBridge::spawn(status_source(counter.clone()));
        let mut receiver = bridge.subscribe();

        // Setup: receive the initial running status.
        let StatusMessage::Status { pid, .. } = recv_one(&mut receiver).await;
        assert_eq!(pid, Some(1));

        counter.store(2, Ordering::SeqCst);
        let StatusMessage::Status { pid, .. } = recv_one(&mut receiver).await;
        assert_eq!(pid, Some(2));
    }
}
