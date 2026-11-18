use std::sync::Arc;

use anyhow::Context;

use crate::config::Config;
use crate::lifecycle::ServerManager;
use db::Db;

/// Shared services that outlive individual requests: the version
/// downloader and the game server process manager. Grouped so callers
/// that need only persistence (config + db) never have to see download
/// or process machinery.
#[derive(Clone)]
pub struct Services {
    /// Version discovery + tarball downloads (see `versions`).
    pub downloader: Arc<downloader::Downloader>,
    /// The running game server process (see `lifecycle::server_manager`).
    pub server: Arc<ServerManager>,
}

/// Shared state handed to every handler.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: Arc<Db>,
    pub services: Arc<Services>,
}

impl AppState {
    pub fn new(config: Config, db: Db) -> anyhow::Result<Self> {
        let downloader = crate::versions::build_downloader(&config)
            .context("invalid downloader configuration")?;
        Ok(Self {
            config: Arc::new(config),
            db: Arc::new(db),
            services: Arc::new(Services {
                downloader: Arc::new(downloader),
                server: Arc::new(ServerManager::new()),
            }),
        })
    }
}
