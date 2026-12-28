//! Manager owning the running game server process.
//!
//! Owns the child process and resolves launch configuration from the
//! assigned, installed server version.

use std::sync::Mutex as StdMutex;
use std::sync::{
    Arc, RwLock,
    atomic::{AtomicU8, AtomicU64, Ordering},
};
use std::time::Duration;
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use downloader::GameVersion;
use system::config::ProcessConfig as LaunchConfig;
use system::process::{ChildServerProcess, ProcessStatus};
use tokio::sync::Mutex;

use crate::install;
use crate::lifecycle::error::ManagerError;
use crate::lifecycle::server_state;
use crate::state::GameServer;

/// Time before a live process that has not emitted the readiness marker is
/// surfaced as a delayed startup.
const STARTUP_WARNING_AFTER: Duration = Duration::from_secs(180);

/// Lifecycle-level status exposed to the API and status stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerStatus {
    /// No server process is active.
    Stopped,
    /// A server process is starting.
    Starting {
        /// True after the process has remained unready beyond the warning
        /// threshold. The process is still alive and is not stopped.
        warning: bool,
    },
    /// A server process is running.
    Running { pid: u32, uptime: Option<Duration> },
    /// The server process exited unsuccessfully.
    Failed { message: String },
    /// A server shutdown has been requested.
    Stopping,
    /// No supervisor observation is available yet.
    Unknown,
}

impl From<ProcessStatus> for ServerStatus {
    fn from(status: ProcessStatus) -> Self {
        match status {
            ProcessStatus::Stopped => Self::Stopped,
            ProcessStatus::Running { pid, uptime } => Self::Running { pid, uptime },
            ProcessStatus::Failed { message } => Self::Failed { message },
            ProcessStatus::Stopping => Self::Stopping,
        }
    }
}

pub struct ServerManager {
    /// The current process, or `None` before the first start. A finalized
    /// session (stopped / exit observed) stays in the slot until the next
    /// start replaces it — that is what makes externally-caused exits
    /// observable through `status()`.
    slot: Mutex<Option<ChildServerProcess>>,
    /// Serializes dashboard-generated command writes and spaces them apart.
    /// Vintage Story has historically merged rapid stdin writes into one
    /// command, so the queue keeps each managed command on its own input
    /// turn. Raw interactive console writes remain a separate path.
    command_queue: Mutex<Option<std::time::Instant>>,
    /// Lifecycle phase currently being driven through the slot (`AtomicU8`
    /// encoding of [`Phase`]). A start/stop/restart claims it for the whole
    /// operation and releases it afterwards, so contended status reads can
    /// report the phase instead of blocking on the slot guard.
    phase: AtomicU8,
    /// The most recent status read that actually observed the slot, kept
    /// so a contended read (guard momentarily taken, phase idle) can
    /// answer with the last observation instead of `Unknown`. Contention
    /// windows are microsecond-scale collisions between the status
    /// readers; "the last thing we saw ≤250ms ago" is the honest answer,
    /// and a flapping `Unknown` would reach clients as bogus transitions.
    last_status: StdMutex<Option<ServerStatus>>,
    /// What the boot-time autostart did, set once at boot and kept in
    /// memory only (never persisted — it describes this manager's boot,
    /// not a durable state). `None` means the autostart was not attempted
    /// (the flag is off) or has not run yet.
    autostart_outcome: RwLock<Option<AutostartOutcome>>,
    /// Monotonically identifies each spawned process so output from an old
    /// console session cannot mark a newer process ready.
    start_generation: AtomicU64,
    /// Generation whose Vintage Story readiness marker has been observed.
    ready_generation: AtomicU64,
    /// Exact directory of the last successfully spawned run. The guard also
    /// serializes directory allocation with retention cleanup.
    log_directory: Mutex<Option<PathBuf>>,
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
            Phase::Starting => Some(ServerStatus::Starting { warning: false }),
            Phase::Stopping => Some(ServerStatus::Stopping),
        }
    }
}

/// Claims the phase for the duration of one lifecycle operation and always
/// resets it to `Idle` on drop — covering the normal return, `?`
/// early-returns, a panicking operation, and cancellation of the calling
/// future mid-await. Mid-operation phase moves (restart switching to
/// `Starting`) are plain stores: the guard only resets to `Idle` at the end.
struct PhaseGuard<'a>(&'a AtomicU8);

impl<'a> PhaseGuard<'a> {
    fn new(phase: &'a AtomicU8, value: Phase) -> Self {
        phase.store(value as u8, Ordering::Release);
        Self(phase)
    }
}

impl Drop for PhaseGuard<'_> {
    fn drop(&mut self) {
        self.0.store(Phase::Idle as u8, Ordering::Release);
    }
}

impl ServerManager {
    pub fn new() -> Self {
        Self {
            slot: Mutex::new(None),
            command_queue: Mutex::new(None),
            phase: AtomicU8::new(Phase::Idle as u8),
            last_status: StdMutex::new(None),
            autostart_outcome: RwLock::new(None),
            start_generation: AtomicU64::new(0),
            ready_generation: AtomicU64::new(0),
            log_directory: Mutex::new(None),
        }
    }

    /// The boot-time autostart outcome, `None` when not attempted (or not
    /// yet run). A poisoned lock is recovered: the stored value is a plain
    /// enum a clone cannot have corrupted.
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

    async fn lock_slot(&self) -> tokio::sync::MutexGuard<'_, Option<ChildServerProcess>> {
        // tokio mutexes do not poison: a panic in the guard section cannot
        // corrupt the wrapped value, so locking is infallible.
        self.slot.lock().await
    }

    fn phase(&self) -> Phase {
        Phase::from_u8(self.phase.load(Ordering::Acquire))
    }

    fn set_phase(&self, phase: Phase) {
        self.phase.store(phase as u8, Ordering::Release);
    }

    /// Reads the slot status without ever waiting on the guard.
    ///
    /// Returns `Ok(None)` when the guard is momentarily taken, keeping that
    /// distinct from a hard error, which the caller still reports as such.
    /// Every successful observation is cached for contended reads.
    fn read_slot_nonblocking(&self) -> Result<Option<ServerStatus>, ManagerError> {
        let Ok(mut slot) = self.slot.try_lock() else {
            return Ok(None);
        };
        match slot.as_mut() {
            Some(process) => {
                // `poll_status` is the sync core of the async `status()` (no
                // awaits): safe to run inline under a short-lived guard.
                let status = self.status_from_process(process.poll_status()?);
                self.cache_status(status.clone());
                Ok(Some(status))
            }
            _ => {
                self.cache_status(ServerStatus::Stopped);
                Ok(Some(ServerStatus::Stopped))
            }
        }
    }

    /// Remember one observed status for contended reads. A poisoned lock
    /// is recovered: the stored value is a plain enum a clone cannot have
    /// corrupted.
    fn cache_status(&self, status: ServerStatus) {
        *self
            .last_status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(status);
    }

    /// The cached last observation, if any.
    fn cached_status(&self) -> Option<ServerStatus> {
        self.last_status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn status_from_process(&self, status: ProcessStatus) -> ServerStatus {
        match status {
            ProcessStatus::Running { uptime, .. }
                if self.ready_generation.load(Ordering::Acquire)
                    != self.start_generation.load(Ordering::Acquire) =>
            {
                let warning = uptime.is_some_and(|elapsed| elapsed >= STARTUP_WARNING_AFTER);
                ServerStatus::Starting { warning }
            }
            ProcessStatus::Running { pid, uptime } => ServerStatus::Running { pid, uptime },
            other => other.into(),
        }
    }

    fn begin_start(&self) -> u64 {
        let generation = self.start_generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.ready_generation.store(0, Ordering::Release);
        generation
    }

    /// The generation of the currently spawned process, if any.
    pub fn readiness_generation(&self) -> u64 {
        self.start_generation.load(Ordering::Acquire)
    }

    /// Keep this guard while applying retention so a concurrent spawn cannot
    /// change the protected directory. Lifecycle operations take `slot` first;
    /// retention callers must use only nonblocking status reads under this guard.
    pub(crate) async fn lock_log_directory(&self) -> tokio::sync::MutexGuard<'_, Option<PathBuf>> {
        self.log_directory.lock().await
    }

    /// Mark a process ready if `generation` still identifies the current
    /// process. Returns false for stale console-session notifications.
    pub fn mark_ready(&self, generation: u64) -> bool {
        if self.readiness_generation() != generation {
            return false;
        }
        self.ready_generation.store(generation, Ordering::Release);
        true
    }

    /// Current process status.
    ///
    /// Never blocks on a lifecycle operation: the slot is read with
    /// `try_lock`, and while a start / stop / restart owns the slot the
    /// declared phase is reported from the phase atomic instead. When the
    /// guard is taken with the phase idle (another cheap reader holding
    /// it), the last observed status is returned — a microsecond-scale
    /// collision is not "state unknowable", and flapping `Unknown` frames
    /// would reach status clients as bogus transitions. `Unknown` only
    /// applies when nothing was ever read. An empty slot reads as stopped.
    pub fn status(&self) -> Result<ServerStatus, ManagerError> {
        match self.read_slot_nonblocking() {
            Ok(Some(status)) => Ok(status),
            // Slot owned by a lifecycle operation: report its phase; if the
            // phase is idle, only another cheap reader holds the guard and
            // the last observation is the honest immediate answer.
            Ok(None) => Ok(self
                .phase()
                .as_status()
                .or_else(|| self.cached_status())
                .unwrap_or(ServerStatus::Unknown)),
            Err(err) => Err(err),
        }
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
            Ok(ServerStatus::Running { .. }
                | ServerStatus::Starting { .. }
                | ServerStatus::Stopping)
        )
    }

    /// Run one lifecycle operation with its phase claimed: set `phase`
    /// *before* the async `prelude` (so guards refuse concurrent assignment
    /// from the instant the operation begins), await `op` inline with the
    /// prelude's value, and reset to idle once the operation ends — whatever
    /// the exit path (the [`PhaseGuard`] covers `?` returns, panics and
    /// cancellation alike).
    ///
    /// The operation receives a clone of the manager so it can drive the
    /// slot (and, like `restart`, move the phase mid-operation).
    async fn run_phased<P, T, F>(
        self: &Arc<Self>,
        phase: Phase,
        prelude: P,
        op: F,
    ) -> Result<(), ManagerError>
    where
        P: std::future::Future<Output = Result<T, ManagerError>>,
        F: AsyncFnOnce(Arc<Self>, T) -> Result<(), ManagerError>,
    {
        let _guard = PhaseGuard::new(&self.phase, phase);
        let value = prelude.await?;
        op(Arc::clone(self), value).await
    }

    /// Start the assigned version. The launch configuration is resolved
    /// *before* the slot is taken (the assigned version can change while
    /// stopped), and the slot guard + spawn are one section: two concurrent
    /// starts can never both spawn.
    ///
    /// The `Starting` phase is claimed before the async prelude and released
    /// on every exit path, so guards refuse concurrent assignment from the
    /// instant the operation begins — not only once it reaches the slot.
    pub async fn start(self: Arc<Self>, state: &GameServer) -> Result<(), ManagerError> {
        // Claim the lifecycle phase before waiting on version coordination:
        // assignments and deletions that arrive after this point must see
        // the start as in flight. Once the gate is held, the resolved
        // version cannot be changed or removed before configuration is read.
        let config = async {
            let _coordination = state.lock_version_state().await;
            resolve_launch_config(state).await
        };
        self.run_phased(
            Phase::Starting,
            config,
            async move |manager, (mut launch, app_config)| {
                let mut slot = manager.lock_slot().await;
                // A finalized session is replaced; a live one is refused.
                if let Some(existing) = slot.as_mut() {
                    match existing.status()? {
                        ProcessStatus::Stopped | ProcessStatus::Failed { .. } => {}
                        _ => return Err(ManagerError::Running),
                    }
                }
                prepare_launch_data(app_config).await?;
                let mut log_directory = manager.lock_log_directory().await;
                let log_path = create_run_log_dir(&launch.data_dir)?;
                launch.log_path = Some(log_path.clone());
                manager.begin_start();
                let mut process = ChildServerProcess::new(launch);
                process.start().await?;
                *slot = Some(process);
                *log_directory = Some(log_path);
                Ok(())
            },
        )
        .await
    }

    /// Gracefully stop the running server (bounded by the stop policy).
    ///
    /// The `Stopping` phase is claimed before the slot is taken, so status
    /// reads report `Stopping` for the whole graceful window instead of
    /// hanging on the slot guard.
    pub async fn stop(self: Arc<Self>) -> Result<(), ManagerError> {
        self.run_phased(
            Phase::Stopping,
            std::future::ready(Ok(())),
            async move |manager, ()| {
                let mut slot = manager.lock_slot().await;
                let process = slot.as_mut().ok_or(ManagerError::NotRunning)?;
                process.stop().await?;
                Ok(())
            },
        )
        .await
    }

    /// Forward one verbatim console chunk to the running server's stdin
    /// (terminal passthrough; the caller owns the line framing — the text
    /// is written exactly as given; the command-API validator is not
    /// applied).
    ///
    /// Awaits the slot mutex — exactly why the slot became a tokio Mutex:
    /// the WebSocket handler holds nothing else while the lock resolves.
    /// Refuses while a manager stop owns the phase; an empty slot is
    /// `NotRunning`.
    pub async fn console_write(&self, line: &str) -> Result<(), ManagerError> {
        // The slot guard is taken *before* the phase read: a stop claims its
        // phase before locking the slot, so reading the phase while the slot
        // is held cannot race a stop that begins between check and write.
        let mut slot = self.lock_slot().await;
        if matches!(self.phase(), Phase::Stopping) {
            return Err(ManagerError::ShuttingDown);
        }

        let process = slot.as_mut().ok_or(ManagerError::NotRunning)?;
        process.console_write(line).await?;
        Ok(())
    }

    /// Send one validated command line through the server's command API.
    ///
    /// Unlike [`Self::console_write`], this method owns line framing and
    /// applies the process command validator. Dashboard commands are spaced
    /// apart to avoid being coalesced by server stdin reads.
    pub async fn send_command(&self, command: &str) -> Result<(), ManagerError> {
        const MIN_COMMAND_INTERVAL: Duration = Duration::from_millis(150);

        let mut last_sent = self.command_queue.lock().await;
        if let Some(last_sent_at) = *last_sent {
            let remaining = MIN_COMMAND_INTERVAL.saturating_sub(last_sent_at.elapsed());
            if !remaining.is_zero() {
                tokio::time::sleep(remaining).await;
            }
        }

        let mut slot = self.lock_slot().await;
        if matches!(self.phase(), Phase::Stopping) {
            return Err(ManagerError::ShuttingDown);
        }

        let process = slot.as_mut().ok_or(ManagerError::NotRunning)?;
        process.send_command(command).await?;
        *last_sent = Some(std::time::Instant::now());
        Ok(())
    }

    /// Restart: stop, then start the currently assigned version. The target
    /// configuration is resolved *before* stopping, and stop+start happen
    /// under one slot guard, so no concurrent start can slip in between.
    ///
    /// The phase is claimed as `Stopping` for the whole locked section and
    /// moves to `Starting` for the spawn half, keeping status reads honest
    /// without ever blocking them.
    pub async fn restart(self: Arc<Self>, state: &GameServer) -> Result<(), ManagerError> {
        let config = async {
            let _coordination = state.lock_version_state().await;
            resolve_launch_config(state).await
        };
        self.run_phased(
            Phase::Stopping,
            config,
            async move |manager, (mut launch, app_config)| {
                let mut slot = manager.lock_slot().await;
                let process = slot.as_mut().ok_or(ManagerError::NotRunning)?;
                match process.status()? {
                    ProcessStatus::Running { .. } => {}
                    // Starting / stopping: refuse rather than race the phase.
                    ProcessStatus::Stopping => {
                        return Err(ManagerError::Running);
                    }
                    ProcessStatus::Stopped | ProcessStatus::Failed { .. } => {
                        return Err(ManagerError::NotRunning);
                    }
                }
                process.stop().await?;
                prepare_launch_data(app_config).await?;
                manager.set_phase(Phase::Starting);
                let mut log_directory = manager.lock_log_directory().await;
                let log_path = create_run_log_dir(&launch.data_dir)?;
                launch.log_path = Some(log_path.clone());
                manager.begin_start();
                let mut fresh = ChildServerProcess::new(launch);
                fresh.start().await?;
                *slot = Some(fresh);
                *log_directory = Some(log_path);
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
async fn resolve_launch_config(
    state: &GameServer,
) -> Result<(LaunchConfig, config::Config), ManagerError> {
    let version_name = server_state::assigned_version(state)
        .await?
        .ok_or(ManagerError::NotConfigured)?;
    let version = GameVersion::parse(&version_name).ok_or(ManagerError::NotConfigured)?;

    let config = state.config.get();
    if !install::installed_present(&config, &version) {
        return Err(ManagerError::NotInstalled(version_name));
    }
    tokio::task::spawn_blocking({
        let config = config.clone();
        let version_name = version_name.clone();
        move || crate::mods::verify_launch(&config, &version_name)
    })
    .await
    .map_err(|_| ManagerError::ModsNotApplied)?
    .map_err(|_| ManagerError::ModsNotApplied)?;

    Ok((build_launch_config(&config, &version), config))
}

async fn prepare_launch_data(config: config::Config) -> Result<(), ManagerError> {
    tokio::task::spawn_blocking(move || crate::mods::prepare_server_config(&config))
        .await
        .map_err(|error| {
            ManagerError::Process(system::error::ProcessError::RuntimeError(format!(
                "server configuration preparation task failed: {error}"
            )))
        })?
        .map_err(|error| {
            ManagerError::Process(system::error::ProcessError::RuntimeError(format!(
                "could not prepare server configuration for managed mods: {error}"
            )))
        })
}

fn build_launch_config(config: &config::Config, version: &GameVersion) -> LaunchConfig {
    LaunchConfig {
        port: Some(config.server.port),
        runner_dir: config.runner_folder(&version.name()),
        data_dir: config.server_data_dir(),
        log_path: None,
        child_command: config.server.child_command.clone(),
        stop_timeout: Duration::from_secs(config.server.stop_timeout_secs),
    }
}

/// Create a unique per-run directory and return its absolute path for
/// Vintage Story's `--logPath` option.
fn create_run_log_dir(data_dir: &Path) -> Result<PathBuf, ManagerError> {
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    let sessions_dir = data_dir.join("Logs").join("sessions");
    fs::create_dir_all(&sessions_dir).map_err(system::error::ProcessError::from)?;

    let epoch_millis = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|err| {
            system::error::ProcessError::RuntimeError(format!(
                "system clock is before the Unix epoch: {err}"
            ))
        })?
        .as_millis();

    for _ in 0..10 {
        let run_id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = sessions_dir.join(format!("{epoch_millis}-{run_id}"));
        match fs::create_dir(&candidate) {
            Ok(()) => {
                return fs::canonicalize(candidate)
                    .map_err(system::error::ProcessError::from)
                    .map_err(ManagerError::from);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(system::error::ProcessError::from(err).into()),
        }
    }

    Err(system::error::ProcessError::RuntimeError(
        "could not allocate a unique server-run log directory".to_owned(),
    )
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// An empty slot reads as stopped, and the idle phase reports nothing.
    #[tokio::test]
    async fn status_should_read_slot_when_free() {
        let manager = ServerManager::new();
        assert_eq!(manager.status().unwrap(), ServerStatus::Stopped);
        assert!(!manager.is_busy());
    }

    /// A phase claimed by a lifecycle operation is reported by contended
    /// status reads immediately — never a hang, whatever the op does to the
    /// slot.
    #[tokio::test]
    async fn contended_status_should_report_declared_phase() {
        let manager = ServerManager::new();
        let _guard = manager.lock_slot().await;

        manager.set_phase(Phase::Starting);
        let began = Instant::now();
        assert_eq!(
            manager.status().unwrap(),
            ServerStatus::Starting { warning: false }
        );
        assert!(began.elapsed() < Duration::from_secs(1));

        manager.set_phase(Phase::Stopping);
        assert_eq!(manager.status().unwrap(), ServerStatus::Stopping);
        assert!(manager.is_busy());
    }

    /// Contention with no claimed phase means only another cheap reader
    /// holds the guard; the honest immediate answer is the last observed
    /// status, not a blocked call. With nothing ever observed, `Unknown`
    /// is the only truthful answer left.
    #[tokio::test]
    async fn contended_status_should_report_unknown_without_prior_read() {
        let manager = ServerManager::new();
        let _guard = manager.lock_slot().await;

        let began = Instant::now();
        assert_eq!(manager.status().unwrap(), ServerStatus::Unknown);
        assert!(
            began.elapsed() < Duration::from_secs(1),
            "status must not block on a contended guard"
        );
    }

    /// Contended reads never flap to `Unknown` once a status was observed:
    /// the last observation stands in for the microsecond-scale guard
    /// collision, and status clients see no bogus transitions.
    #[tokio::test]
    async fn contended_status_should_report_last_observed_status() {
        let manager = ServerManager::new();
        assert_eq!(manager.status().unwrap(), ServerStatus::Stopped);

        let _guard = manager.lock_slot().await;
        assert_eq!(manager.status().unwrap(), ServerStatus::Stopped);
    }

    /// Assignment and deletion guards refuse from the instant a lifecycle
    /// operation claims its phase, closing the start/assign gap.
    #[tokio::test]
    async fn is_busy_should_refuse_while_lifecycle_operation_in_flight() {
        let manager = ServerManager::new();
        assert!(!manager.is_busy());

        manager.set_phase(Phase::Starting);
        assert!(manager.is_busy());
        manager.set_phase(Phase::Stopping);
        assert!(manager.is_busy());

        manager.set_phase(Phase::Idle);
        assert!(!manager.is_busy());
    }

    #[test]
    fn running_process_should_remain_starting_until_its_generation_is_ready() {
        let manager = ServerManager::new();
        let generation = manager.begin_start();
        let running = ProcessStatus::Running {
            pid: 4242,
            uptime: Some(Duration::from_secs(5)),
        };

        assert_eq!(
            manager.status_from_process(running.clone()),
            ServerStatus::Starting { warning: false }
        );
        assert!(manager.mark_ready(generation));
        assert_eq!(
            manager.status_from_process(running),
            ServerStatus::Running {
                pid: 4242,
                uptime: Some(Duration::from_secs(5))
            }
        );
    }

    #[test]
    fn unready_process_should_warn_after_the_startup_threshold() {
        let manager = ServerManager::new();
        manager.begin_start();

        assert_eq!(
            manager.status_from_process(ProcessStatus::Running {
                pid: 4242,
                uptime: Some(STARTUP_WARNING_AFTER),
            }),
            ServerStatus::Starting { warning: true }
        );
    }

    #[test]
    fn stale_readiness_notification_should_not_ready_a_newer_start() {
        let manager = ServerManager::new();
        let old_generation = manager.begin_start();
        manager.begin_start();

        assert!(!manager.mark_ready(old_generation));
        assert_eq!(
            manager.status_from_process(ProcessStatus::Running {
                pid: 4343,
                uptime: Some(Duration::from_secs(1)),
            }),
            ServerStatus::Starting { warning: false }
        );
    }

    #[test]
    fn server_run_log_directories_are_unique_and_absolute() {
        let temp = tempfile::tempdir().expect("temp dir");
        let config = config::Config {
            data_dir: temp.path().to_owned(),
            ..config::Config::default()
        };

        let first = create_run_log_dir(&config.server_data_dir()).expect("first run path");
        let second = create_run_log_dir(&config.server_data_dir()).expect("second run path");

        assert!(first.is_absolute());
        assert_ne!(first, second);
        assert!(first.starts_with(config.server_data_dir().join("Logs/sessions")));
        assert!(first.is_dir());
        assert!(second.is_dir());
    }

    /// The phase guard resets the phase to idle even when the operation is
    /// cancelled mid-await, so a dropped start/stop cannot leave the manager
    /// claiming `Starting`/`Stopping` forever.
    #[tokio::test]
    async fn cancelled_operation_should_release_the_phase() {
        let manager = Arc::new(ServerManager::new());

        // Hold the slot forever: the stop operation will then cancel while
        // awaiting the slot guard, not after finishing its work.
        let holder_manager = manager.clone();
        tokio::spawn(async move {
            let _guard = holder_manager.lock_slot().await;
            std::future::pending::<()>().await;
        });
        // Wait until the holder actually owns the guard.
        while manager.slot.try_lock().is_ok() {
            tokio::task::yield_now().await;
        }

        let operation = tokio::spawn(manager.clone().stop());
        // Wait until the operation claimed its phase before cancelling it,
        // so the test proves the guard reset (not a never-started op).
        while manager.phase() != Phase::Stopping {
            tokio::task::yield_now().await;
        }
        operation.abort();
        let _ = operation.await;

        assert_eq!(manager.phase(), Phase::Idle);
        assert!(!manager.is_busy());
    }
}
