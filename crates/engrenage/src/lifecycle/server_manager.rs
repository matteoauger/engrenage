//! Manager owning the running game server process.
//!
//! Sits between the routes and the `server` crate: it owns the process slot,
//! resolves the launch configuration from the application config and the
//! currently assigned version, and exposes cheap status checks to the guards
//! (assignment / deletion refuse while the server is busy).
//!
//! This is application wiring: it knows the engrenage config and the
//! assigned-version state. The process control itself lives in the `server`
//! crate and must stay ignorant of all of it.

use std::sync::{
    Arc, Mutex, MutexGuard, RwLock,
    atomic::{AtomicU8, Ordering},
};
use std::time::Duration;

use anyhow::Error;
use downloader::GameVersion;
use gameserver::config::ServerConfig as LaunchConfig;
use gameserver::process::{ChildServerProcess, ServerProcess, ServerStatus};
use tokio::task::spawn_blocking;

use crate::install;
use crate::lifecycle::error::ManagerError;
use crate::lifecycle::server_state;
use crate::state::AppState;

pub struct ServerManager {
    /// The current process, or `None` before the first start. A finalized
    /// session (stopped / exit observed) stays in the slot until the next
    /// start replaces it — that is what makes externally-caused exits
    /// observable through `status()`.
    slot: Mutex<Option<ChildServerProcess>>,
    /// Lifecycle phase currently being driven through the slot (`AtomicU8`
    /// encoding of [`Phase`]). A start/stop/restart claims it before its
    /// blocking section and releases it afterwards, so contended status
    /// reads can report the phase instead of blocking on the slot guard.
    phase: AtomicU8,
    /// What the boot-time autostart did, set once at boot and kept in
    /// memory only (never persisted — it describes this manager's boot,
    /// not a durable state). `None` means the autostart was not attempted
    /// (the flag is off) or has not run yet.
    autostart_outcome: RwLock<Option<AutostartOutcome>>,
}

/// The outcome of the boot-time autostart, surfaced on the status
/// endpoint so a skipped or failed boot start is not mistaken for an
/// ordinary stopped server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutostartOutcome {
    /// The assigned server was started successfully.
    Started,
    /// Nothing is assigned; no start was attempted.
    SkippedNoVersion,
    /// The start attempt failed (`message` carries the technical detail).
    Failed { message: String },
}

/// The lifecycle phase a status read may observe without owning the slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle = 0,
    Starting = 1,
    Stopping = 2,
}

impl Phase {
    fn from_u8(value: u8) -> Self {
        match value {
            1 => Phase::Starting,
            2 => Phase::Stopping,
            _ => Phase::Idle,
        }
    }

    /// The status reported while the slot is owned by an operation in this
    /// phase; `None` for the idle phase (real status must be read then).
    fn as_status(self) -> Option<ServerStatus> {
        match self {
            Phase::Idle => None,
            Phase::Starting => Some(ServerStatus::Starting),
            Phase::Stopping => Some(ServerStatus::Stopping),
        }
    }
}

/// Budget for re-trying a contended status read whose declared phase is
/// idle: the guard is then only held momentarily by another cheap read
/// (a `try_wait`), never by a lifecycle operation.
const STATUS_RETRIES: usize = 10;
const STATUS_RETRY_DELAY: Duration = Duration::from_micros(200);

impl ServerManager {
    pub fn new() -> Self {
        Self {
            slot: Mutex::new(None),
            phase: AtomicU8::new(Phase::Idle as u8),
            autostart_outcome: RwLock::new(None),
        }
    }

    /// The boot-time autostart outcome, `None` when not attempted (or not
    /// yet run). A poisoned lock is recovered like the slot's: the stored
    /// value is a plain enum a clone cannot have corrupted.
    pub fn autostart_outcome(&self) -> Option<AutostartOutcome> {
        self.autostart_outcome
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Record the boot-time autostart outcome. Called once from the boot
    /// path; later calls simply overwrite (the last one wins, which no
    /// caller produces today).
    pub(crate) fn set_autostart_outcome(&self, outcome: AutostartOutcome) {
        *self
            .autostart_outcome
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(outcome);
    }

    fn lock_slot(&self) -> anyhow::Result<MutexGuard<'_, Option<ChildServerProcess>>> {
        self.slot
            .lock()
            .map_err(|_| anyhow::anyhow!("server slot mutex poisoned"))
    }

    fn phase(&self) -> Phase {
        Phase::from_u8(self.phase.load(Ordering::Acquire))
    }

    fn set_phase(&self, phase: Phase) {
        self.phase.store(phase as u8, Ordering::Release);
    }

    /// Reads the slot status without ever waiting on the guard.
    ///
    /// Returns `Ok(None)` when the guard is momentarily taken (plain
    /// contention), keeping that distinct from poisoning (`Err`), which the
    /// caller still reports as a hard failure.
    fn read_slot_nonblocking(&self) -> Result<Option<ServerStatus>, ManagerError> {
        let Ok(mut slot) = self.slot.try_lock() else {
            return Ok(None);
        };
        match slot.as_mut() {
            Some(process) => Ok(Some(process.status()?)),
            _ => Ok(Some(ServerStatus::Stopped)),
        }
    }

    /// Current process status.
    ///
    /// Never blocks on a lifecycle operation: the slot is read with
    /// `try_lock` (a cheap `try_wait` under the guard), and while a start /
    /// stop / restart owns the slot the declared phase is reported from the
    /// phase atomic instead. When the guard is only momentarily taken by
    /// another cheap read, a short retry is used before reporting
    /// [`ServerStatus::Unknown`]. An empty slot reads as stopped.
    pub fn status(&self) -> Result<ServerStatus, ManagerError> {
        match self.read_slot_nonblocking() {
            Ok(Some(status)) => return Ok(status),
            // Slot owned by a lifecycle operation: report its phase.
            Ok(_) => {
                if let Some(status) = self.phase().as_status() {
                    return Ok(status);
                }
            }
            Err(err) => return Err(err),
        }

        // Phase idle but the guard is still taken: another cheap reader
        // holds it for microseconds. Retry briefly rather than inventing
        // a state, then admit the state could not be determined.
        for _ in 0..STATUS_RETRIES {
            std::thread::sleep(STATUS_RETRY_DELAY);
            match self.read_slot_nonblocking() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) => continue,
                Err(err) => return Err(err),
            }
        }
        Ok(ServerStatus::Unknown)
    }

    /// Whether lifecycle-coupled actions (assign / delete) must be refused.
    /// Also true while a lifecycle operation is in flight (phase claimed),
    /// so a concurrent assignment cannot slip in before the operation
    /// reaches the slot.
    pub fn is_busy(&self) -> bool {
        if !matches!(self.phase(), Phase::Idle) {
            return true;
        }
        matches!(
            self.status(),
            Ok(ServerStatus::Running { .. } | ServerStatus::Starting | ServerStatus::Stopping)
        )
    }

    /// Run one lifecycle operation with its phase claimed: set `phase`
    /// *before* the async `prelude` (so guards refuse concurrent
    /// assignment from the instant the operation begins), execute `op`
    /// with the prelude's value on the blocking pool, and reset to idle
    /// once the operation ends.
    ///
    /// The reset covers prelude *errors* and join failures (including
    /// the operation itself panicking — surfaced as a join error), but
    /// not a panicking prelude or cancellation of the calling future
    /// mid-await: those leave the phase claimed, like the inline code
    /// this replaces, until the next start/stop/restart resets it.
    ///
    /// The operation receives a clone of the manager so it can drive the
    /// slot (and, like `restart`, move the phase mid-operation).
    async fn run_phased<P, T, F>(
        self: &Arc<Self>,
        phase: Phase,
        context: &'static str,
        prelude: P,
        op: F,
    ) -> Result<(), ManagerError>
    where
        P: std::future::Future<Output = Result<T, ManagerError>>,
        F: FnOnce(Arc<Self>, T) -> Result<(), ManagerError> + Send + 'static,
        T: Send + 'static,
    {
        self.set_phase(phase);
        let result = match prelude.await {
            Ok(value) => {
                let manager = Arc::clone(self);
                spawn_blocking(move || op(manager, value))
                    .await
                    .map_err(|join| ManagerError::Internal(Error::new(join).context(context)))
                    .and_then(std::convert::identity)
            }
            Err(err) => Err(err),
        };
        self.set_phase(Phase::Idle);
        result
    }

    /// Start the assigned version. The launch configuration is resolved
    /// *before* the slot is taken (the assigned version can change while
    /// stopped), and the slot guard + spawn are one atomic blocking section:
    /// two concurrent starts can never both spawn.
    ///
    /// The `Starting` phase is claimed before the async prelude and released
    /// on every exit path, so guards refuse concurrent assignment from the
    /// instant the operation begins — not only once it reaches the slot.
    pub async fn start(self: Arc<Self>, state: &AppState) -> Result<(), ManagerError> {
        let config = resolve_launch_config(state);
        self.run_phased(
            Phase::Starting,
            "server start task",
            config,
            |manager, config| {
                let mut slot = manager.lock_slot()?;
                // A finalized session is replaced; a live one is refused.
                if let Some(existing) = slot.as_mut() {
                    match existing.status()? {
                        ServerStatus::Stopped | ServerStatus::Failed { .. } => {}
                        _ => return Err(ManagerError::Running),
                    }
                }
                let mut process = ChildServerProcess::new(config);
                process.start()?;
                *slot = Some(process);
                Ok(())
            },
        )
        .await
    }

    /// Gracefully stop the running server (bounded by the stop policy).
    ///
    /// The `Stopping` phase is claimed before the blocking section, so
    /// status reads report `Stopping` for the whole graceful window instead
    /// of hanging on the slot guard.
    pub async fn stop(self: Arc<Self>) -> Result<(), ManagerError> {
        self.run_phased(
            Phase::Stopping,
            "server stop task",
            std::future::ready(Ok(())),
            |manager, ()| {
                let mut slot = manager.lock_slot()?;
                let process = slot.as_mut().ok_or(ManagerError::NotRunning)?;
                process.stop()?;
                Ok(())
            },
        )
        .await
    }

    /// Restart: stop, then start the currently assigned version. The target
    /// configuration is resolved *before* stopping, and stop+start happen
    /// under one slot guard, so no concurrent start can slip in between.
    ///
    /// The phase is claimed as `Stopping` for the whole locked section and
    /// moves to `Starting` for the spawn half, keeping status reads honest
    /// without ever blocking them.
    pub async fn restart(self: Arc<Self>, state: &AppState) -> Result<(), ManagerError> {
        let config = resolve_launch_config(state);
        self.run_phased(
            Phase::Stopping,
            "server restart task",
            config,
            |manager, config| {
                let mut slot = manager.lock_slot()?;
                let process = slot.as_mut().ok_or(ManagerError::NotRunning)?;
                match process.status()? {
                    ServerStatus::Running { .. } => {}
                    // Starting / stopping: refuse rather than race the phase.
                    ServerStatus::Starting | ServerStatus::Stopping => {
                        return Err(ManagerError::Running);
                    }
                    ServerStatus::Stopped | ServerStatus::Failed { .. } => {
                        return Err(ManagerError::NotRunning);
                    }
                    ServerStatus::Unknown => {
                        return Err(ManagerError::Internal(anyhow::anyhow!(
                            "supervisor state unknown"
                        )));
                    }
                }
                process.stop()?;
                manager.set_phase(Phase::Starting);
                let mut fresh = ChildServerProcess::new(config);
                fresh.start()?;
                *slot = Some(fresh);
                Ok(())
            },
        )
        .await
    }
}

impl Default for ServerManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Resolve the launch configuration from the application config and the
/// currently assigned version. Fails when nothing is assigned or the runner
/// folder is not on disk.
async fn resolve_launch_config(state: &AppState) -> Result<LaunchConfig, ManagerError> {
    let version_name = server_state::assigned_version(state)
        .await?
        .ok_or(ManagerError::NotConfigured)?;
    let version = GameVersion::parse(&version_name).ok_or(ManagerError::NotConfigured)?;

    let config = state.config.get();
    if !install::installed_present(&config, &version) {
        return Err(ManagerError::NotInstalled(version_name));
    }

    Ok(build_launch_config(&config, &version))
}

fn build_launch_config(config: &crate::config::Config, version: &GameVersion) -> LaunchConfig {
    LaunchConfig {
        port: Some(config.server.port),
        runner_dir: config.runner_folder(&version.name()).display().to_string(),
        data_dir: config.server_data_dir().display().to_string(),
        child_command: config.server.child_command.clone(),
        stop_timeout: Duration::from_secs(config.server.stop_timeout_secs),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// An empty slot reads as stopped, and the idle phase reports nothing.
    #[test]
    fn status_with_free_slot_reads_the_slot() {
        let manager = ServerManager::new();
        assert_eq!(manager.status().unwrap(), ServerStatus::Stopped);
        assert!(!manager.is_busy());
    }

    /// A phase claimed by a lifecycle operation is reported by contended
    /// status reads immediately — never a hang, whatever the op does to the
    /// slot.
    #[test]
    fn contended_status_reports_the_declared_phase() {
        let manager = ServerManager::new();
        let _guard = manager.lock_slot().unwrap();

        manager.set_phase(Phase::Starting);
        let began = Instant::now();
        assert_eq!(manager.status().unwrap(), ServerStatus::Starting);
        assert!(began.elapsed() < Duration::from_secs(1));

        manager.set_phase(Phase::Stopping);
        assert_eq!(manager.status().unwrap(), ServerStatus::Stopping);
        assert!(manager.is_busy());
    }

    /// Contention with no claimed phase means only another cheap reader
    /// holds the guard; after the bounded retry the honest answer is
    /// "unknown", not a blocked call.
    #[test]
    fn contended_status_without_phase_reports_unknown() {
        let manager = ServerManager::new();
        let _guard = manager.lock_slot().unwrap();

        let began = Instant::now();
        assert_eq!(manager.status().unwrap(), ServerStatus::Unknown);
        assert!(
            began.elapsed() < Duration::from_secs(1),
            "status must not block on a contended guard"
        );
    }

    /// Assignment and deletion guards refuse from the instant a lifecycle
    /// operation claims its phase, closing the start/assign gap.
    #[test]
    fn is_busy_refuses_while_a_lifecycle_operation_is_in_flight() {
        let manager = ServerManager::new();
        assert!(!manager.is_busy());

        manager.set_phase(Phase::Starting);
        assert!(manager.is_busy());
        manager.set_phase(Phase::Stopping);
        assert!(manager.is_busy());

        manager.set_phase(Phase::Idle);
        assert!(!manager.is_busy());
    }
}
