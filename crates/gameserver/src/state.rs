//! Shared dependencies for server-domain services.

use std::sync::Arc;

use downloader::Downloader;
use tokio::sync::{Mutex, OwnedMutexGuard};

use crate::lifecycle::ServerManager;
use crate::logs::{LogFiles, LogPage, LogSearch, Logs, LogsError};
use crate::players::{PlayerCommand, PlayerCommandError, PlayerDataError, PlayerSnapshot};

/// Server-domain services constructed by the application composition root.
#[derive(Clone)]
pub struct GameServer {
    pub(crate) config: Arc<config::ConfigStore>,
    pub(crate) db: Arc<db::Db>,
    logs: Logs,
    pub(crate) downloader_settings: downloader::Settings,
    pub(crate) services: Services,
    /// Serializes version mutations with launch configuration resolution.
    /// Shared across cloned service handles and never held while the child
    /// process itself is starting or stopping.
    coordination: Arc<Mutex<()>>,
}

#[derive(Clone)]
pub(crate) struct Services {
    pub downloader: Arc<Downloader>,
    pub server: Arc<ServerManager>,
}

impl GameServer {
    /// Construct server services around the application's shared config and DB.
    pub fn new(
        config: Arc<config::ConfigStore>,
        db: Arc<db::Db>,
        downloader_settings: downloader::Settings,
    ) -> Result<Self, GameServerInitError> {
        let downloader = Downloader::new(downloader_settings.clone(), config.get().downloads_dir())
            .map_err(GameServerInitError::Downloader)?;
        let logs = Logs::new((*db).clone(), config.get().server_data_dir().join("Logs"));

        Ok(Self {
            config,
            db,
            logs,
            downloader_settings,
            services: Services {
                downloader: Arc::new(downloader),
                server: Arc::new(ServerManager::new()),
            },
            coordination: Arc::new(Mutex::new(())),
        })
    }

    /// Exclusively coordinate operations that inspect or mutate version
    /// assignment, acquisition, installation, or deletion state.
    pub(crate) async fn lock_version_state(&self) -> OwnedMutexGuard<()> {
        Arc::clone(&self.coordination).lock_owned().await
    }

    /// The server's current process/lifecycle status.
    pub fn status(&self) -> Result<crate::ServerStatus, crate::lifecycle::error::ManagerError> {
        self.services.server.status()
    }

    /// Generation of the process that was most recently spawned.
    ///
    /// The application layer uses this to associate a console session with
    /// the process it observes.
    pub fn readiness_generation(&self) -> u64 {
        self.services.server.readiness_generation()
    }

    /// Mark the current process ready when the caller's generation still
    /// matches it. Returns false when a stale console session reports ready.
    pub fn mark_ready(&self, generation: u64) -> bool {
        self.services.server.mark_ready(generation)
    }

    /// Whether operations that change assignment or remove an installation
    /// must be refused because the server is active or transitioning.
    pub fn is_busy(&self) -> bool {
        self.services.server.is_busy()
    }

    /// The recorded outcome of this boot's autostart attempt, if any.
    pub fn autostart_outcome(&self) -> Option<crate::AutostartOutcome> {
        self.services.server.autostart_outcome()
    }

    /// Forward a console chunk verbatim to the running server's stdin.
    pub async fn console_write(
        &self,
        line: &str,
    ) -> Result<(), crate::lifecycle::error::ManagerError> {
        self.services.server.console_write(line).await
    }

    /// Read and merge the game's player, whitelist, and ban snapshots.
    pub async fn player_snapshot(&self) -> Result<PlayerSnapshot, PlayerDataError> {
        let player_data_dir = self.config.get().server_data_dir().join("Playerdata");
        crate::players::read_snapshot(&player_data_dir).await
    }

    /// Read whitelist enforcement from the game's current server config.
    ///
    /// This is a read-only observation; the running server remains the
    /// authority and changes are dispatched through typed console commands.
    pub async fn whitelist_enabled(&self) -> Option<bool> {
        let server_config_path = self
            .config
            .get()
            .server_data_dir()
            .join("serverconfig.json");
        crate::players::read_whitelist_enabled(&server_config_path).await
    }

    /// Dispatch one typed player-management command to the server.
    ///
    /// Success means the command was written to stdin; it does not assert
    /// that Vintage Story accepted the command. Callers must verify the
    /// resulting game state separately.
    pub async fn dispatch_player_command(
        &self,
        command: PlayerCommand,
    ) -> Result<(), PlayerCommandError> {
        let line = command.to_line()?;
        self.services.server.send_command(&line).await?;
        Ok(())
    }

    /// Dispatch one fixed, read-only command used by the dashboard sampler.
    pub async fn dispatch_metric_command(
        &self,
        command: crate::metrics::MetricCommand,
    ) -> Result<(), crate::lifecycle::error::ManagerError> {
        self.services
            .server
            .send_command(command.as_command())
            .await
    }

    /// Start the currently assigned and installed server version.
    pub async fn start(&self) -> Result<(), crate::lifecycle::error::ManagerError> {
        self.services.server.clone().start(self).await
    }

    /// Gracefully stop the running server.
    pub async fn stop(&self) -> Result<(), crate::lifecycle::error::ManagerError> {
        self.services.server.clone().stop().await
    }

    /// Atomically stop and restart the currently assigned server version.
    pub async fn restart(&self) -> Result<(), crate::lifecycle::error::ManagerError> {
        self.services.server.clone().restart(self).await
    }

    /// The runner capture log path used by the console bridge.
    pub fn console_log_path(&self) -> std::path::PathBuf {
        self.config
            .get()
            .server_data_dir()
            .join("Logs")
            .join("manager-console.out")
    }

    /// List discovered server log files and current retained storage usage.
    pub async fn server_log_files(&self) -> Result<LogFiles, LogsError> {
        let config = self.config.get();
        let directory = self.services.server.lock_log_directory().await;
        let active = self
            .server_process_active()
            .then_some(directory.as_deref())
            .flatten();
        self.logs
            .files(config.server.log_retention_months, active)
            .await
    }

    /// Search server logs with bounded pagination.
    pub async fn search_server_logs(&self, query: LogSearch) -> Result<LogPage, LogsError> {
        let config = self.config.get();
        let directory = self.services.server.lock_log_directory().await;
        let active = self
            .server_process_active()
            .then_some(directory.as_deref())
            .flatten();
        self.logs
            .search(query, config.server.log_retention_months, active)
            .await
    }

    /// Apply the configured age-based cleanup without scanning/indexing log
    /// contents.
    pub async fn maintain_log_retention(&self) -> Result<(), LogsError> {
        let config = self.config.get();
        let directory = self.services.server.lock_log_directory().await;
        let active = self
            .server_process_active()
            .then_some(directory.as_deref())
            .flatten();
        self.logs
            .maintain_retention(config.server.log_retention_months, active)
            .await
    }

    fn server_process_active(&self) -> bool {
        match self.services.server.status() {
            Ok(
                crate::lifecycle::server_manager::ServerStatus::Starting { .. }
                | crate::lifecycle::server_manager::ServerStatus::Running { .. }
                | crate::lifecycle::server_manager::ServerStatus::Stopping
                | crate::lifecycle::server_manager::ServerStatus::Unknown,
            ) => true,
            Ok(_) => false,
            Err(_) => true,
        }
    }

    /// The assigned version, if one is configured and valid.
    pub async fn assigned_version(&self) -> Result<Option<String>, db::DbError> {
        crate::lifecycle::server_state::assigned_version(self).await
    }

    /// Assign an installed version to the server.
    pub async fn assign_version(
        &self,
        version_name: &str,
    ) -> Result<String, crate::lifecycle::error::AssignError> {
        crate::lifecycle::server_state::assign_version(self, version_name).await
    }

    /// Whether the requested version's downloaded tarball is present.
    pub fn tarball_present(&self, version_name: &str) -> bool {
        downloader::GameVersion::parse(version_name)
            .is_some_and(|version| crate::versions::tarball_present(&self.config.get(), &version))
    }
}

/// Failure while constructing server-domain services.
#[derive(Debug, thiserror::Error)]
pub enum GameServerInitError {
    /// The configured downloader could not be initialized.
    #[error("could not initialize the server downloader: {0}")]
    Downloader(#[source] anyhow::Error),
}
