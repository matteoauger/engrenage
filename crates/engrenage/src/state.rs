use std::sync::Arc;

use anyhow::Context;

use crate::config::Config;
use crate::db::Db;
use crate::vsserver::ServerManager;

/// Shared state handed to every handler.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: Arc<Db>,
    /// Version discovery + tarball downloads (see `versions`).
    pub downloader: Arc<downloader::Downloader>,
    /// The running game server process (see `vsserver::server_manager`).
    pub server: Arc<ServerManager>,
}

impl AppState {
    pub fn new(config: Config, db: Db) -> anyhow::Result<Self> {
        let downloader = crate::versions::build_downloader(&config)
            .context("invalid downloader configuration")?;
        Ok(Self {
            config: Arc::new(config),
            db: Arc::new(db),
            downloader: Arc::new(downloader),
            server: Arc::new(ServerManager::new()),
        })
    }
}
