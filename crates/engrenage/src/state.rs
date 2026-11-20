use std::sync::Arc;

use anyhow::Context;
use downloader::Downloader;

use crate::lifecycle::ServerManager;
use db::Db;

/// Shared services that outlive individual requests: the version
/// downloader and the game server process manager. Grouped so callers
/// that need only persistence (config + db) never have to see download
/// or process machinery.
#[derive(Clone)]
pub struct Services {
    /// Version discovery + tarball downloads (see `versions`).
    pub downloader: Arc<Downloader>,
    /// The running game server process (see `lifecycle::server_manager`).
    pub server: Arc<ServerManager>,
}

/// Shared state handed to every handler.
#[derive(Clone)]
pub struct AppState {
    /// The configuration store: in-memory truth plus the file-backed
    /// write path (see `config::ConfigStore`). Reads are cheap clones.
    pub config: Arc<config::ConfigStore>,
    pub db: Arc<Db>,
    /// Downloader runtime settings (feed/CDN URLs, refresh cadence). Not
    /// user-editable and outside the TOML model; tests inject a local mock.
    pub downloader_settings: downloader::Settings,
    pub services: Arc<Services>,
}

impl AppState {
    pub fn new(
        config_store: config::ConfigStore,
        db: Db,
        downloader_settings: downloader::Settings,
    ) -> anyhow::Result<Self> {
        // The shared downloader instance for all version work; an invalid
        // `cdn_base_url` fails fast here so a broken setting can never boot.
        let downloader = Downloader::new(
            downloader_settings.clone(),
            config_store.get().downloads_dir(),
        )
        .context("invalid downloader configuration")?;
        Ok(Self {
            config: Arc::new(config_store),
            db: Arc::new(db),
            downloader_settings,
            services: Arc::new(Services {
                downloader: Arc::new(downloader),
                server: Arc::new(ServerManager::new()),
            }),
        })
    }
}
