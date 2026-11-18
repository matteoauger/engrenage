use std::{fs, net::SocketAddr, path::Path, path::PathBuf};

use anyhow::{Context, bail};
use serde::Deserialize;

/// Manager configuration, loaded from `engrenage.toml`.
#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    /// Address the dashboard listens on.
    #[serde(default = "default_listen_addr")]
    pub listen_addr: String,
    /// Root directory for manager state (SQLite db, version store, ...).
    #[serde(default = "default_data_dir")]
    pub data_dir: PathBuf,
    /// Version discovery + download settings.
    #[serde(default)]
    pub downloader: DownloaderConfig,
    /// Server-side settings (runner folders; lifecycle comes later).
    #[serde(default)]
    pub server: ServerConfig,
}

/// `[downloader]` settings. Paths default to locations under `data_dir`
/// (resolved in `versions`), so they are `Option`s here.
#[derive(Debug, Clone, Deserialize)]
pub struct DownloaderConfig {
    /// Public feed listing released game versions.
    #[serde(default = "default_feed_url")]
    pub feed_url: String,
    /// CDN base the tarball URLs are derived from. Must be https (plain
    /// http tolerated on loopback only); validated at boot.
    #[serde(default = "default_cdn_base_url")]
    pub cdn_base_url: String,
    /// Where server tarballs are stored. Empty value (or absence) means
    /// `data_dir/downloads`.
    #[serde(default)]
    pub downloads_dir: Option<PathBuf>,
    /// Feed refresh cadence in seconds; 0 disables the periodic loop
    /// (startup refresh always runs).
    #[serde(default = "default_refresh_interval_secs")]
    pub refresh_interval_secs: u64,
}

impl Default for DownloaderConfig {
    fn default() -> Self {
        Self {
            feed_url: default_feed_url(),
            cdn_base_url: default_cdn_base_url(),
            downloads_dir: None,
            refresh_interval_secs: default_refresh_interval_secs(),
        }
    }
}

/// `[server]` settings. Paths default to locations under `data_dir`
/// (resolved in `install`), so they are `Option`s here.
/// No data_dir option here. We assume the `engrenage` data_dir contains
/// everything. Therefore, we fix the server data_dir to
/// `data_dir/server_data`.
#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    /// Port of the vintage story server.
    /// Always forwarded to the server (`--port`), so the configured value is
    /// the authoritative one.
    #[serde(default = "default_server_port")]
    pub port: u16,

    /// Where versions are extracted for the (future) server lifecycle to
    /// run. Defaults to `data_dir/runners`.
    #[serde(default)]
    pub runners_dir: Option<PathBuf>,

    /// Launch argv override (program + arguments) for the game server
    /// process. When set, the manager launches exactly this instead of the
    /// assigned runner's `VintagestoryServer` (tests, unusual layouts).
    /// `--dataPath` and `--port` are always appended.
    #[serde(default)]
    pub child_command: Option<Vec<String>>,

    /// How long a graceful shutdown may take, in seconds, before the
    /// process is killed. Large servers need time to save the world.
    #[serde(default = "default_stop_timeout_secs")]
    pub stop_timeout_secs: u64,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            port: default_server_port(),
            runners_dir: None,
            child_command: None,
            stop_timeout_secs: default_stop_timeout_secs(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            listen_addr: default_listen_addr(),
            data_dir: default_data_dir(),
            downloader: DownloaderConfig::default(),
            server: ServerConfig::default(),
        }
    }
}

fn default_listen_addr() -> String {
    "127.0.0.1:8080".to_owned()
}

fn default_data_dir() -> PathBuf {
    PathBuf::from("./data")
}

fn default_feed_url() -> String {
    downloader::DEFAULT_FEED_URL.to_owned()
}

fn default_cdn_base_url() -> String {
    downloader::DEFAULT_CDN_BASE_URL.to_owned()
}

fn default_refresh_interval_secs() -> u64 {
    6 * 60 * 60 // every six hours
}

fn default_server_port() -> u16 {
    42420
}

fn default_stop_timeout_secs() -> u64 {
    20
}

impl Config {
    /// Load from an explicit path, or from `./engrenage.toml` when it exists,
    /// or fall back to defaults.
    pub fn load(path: Option<&Path>) -> anyhow::Result<Self> {
        match path {
            Some(path) => {
                let raw = fs::read_to_string(path)
                    .with_context(|| format!("reading config file {}", path.display()))?;
                toml::from_str(&raw).with_context(|| format!("parsing {}", path.display()))
            }
            None => {
                let default_path = Path::new("engrenage.toml");
                if default_path.exists() {
                    Self::load(Some(default_path))
                } else {
                    Ok(Self::default())
                }
            }
        }
    }

    pub fn override_listen_addr(&mut self, listen_addr: String) {
        self.listen_addr = listen_addr;
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        self.listen_addr
            .parse::<SocketAddr>()
            .map_err(|e| anyhow::anyhow!("invalid listen_addr '{}': {e}", self.listen_addr))?;
        if self.data_dir.as_os_str().is_empty() {
            bail!("data_dir must not be empty");
        }
        if self.server.port == 0 {
            bail!("server.port must not be 0 (an OS-random port cannot be tracked)");
        }
        Ok(())
    }

    /// The game server's own data directory (`--dataPath`): worlds,
    /// `serverconfig.json`, `Logs/`. Fixed under the manager's data dir.
    pub fn server_data_dir(&self) -> PathBuf {
        self.data_dir.join("server_data")
    }

    /// Directory tarballs are downloaded into (`[downloader] downloads_dir`
    /// override or `data/downloads`). An empty config value (`""`) is
    /// treated like absence, matching the documented default.
    pub fn downloads_dir(&self) -> PathBuf {
        self.downloader
            .downloads_dir
            .clone()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| self.data_dir.join("downloads"))
    }

    /// Directory runner folders are written to (`[server] runners_dir`
    /// override or `data/runners`). An empty config value (`""`) is
    /// treated like absence.
    pub fn runners_dir(&self) -> PathBuf {
        self.server
            .runners_dir
            .clone()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| self.data_dir.join("runners"))
    }

    /// The folder a version is extracted into: `runners/<version>/`.
    pub fn runner_folder(&self, version: &downloader::GameVersion) -> PathBuf {
        self.runners_dir().join(version.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let config = Config::default();
        config.validate().expect("defaults must be valid");
        assert_eq!(config.listen_addr, "127.0.0.1:8080");
        assert_eq!(config.data_dir, PathBuf::from("./data"));
    }

    #[test]
    fn parses_toml() {
        let raw = r#"
            listen_addr = "0.0.0.0:9090"
            data_dir = "/var/lib/engrenage"
        "#;
        let config: Config = toml::from_str(raw).expect("must parse");
        assert_eq!(config.listen_addr, "0.0.0.0:9090");
        assert_eq!(config.data_dir, PathBuf::from("/var/lib/engrenage"));
    }

    #[test]
    fn validate_rejects_bad_listen_addr() {
        let config = Config {
            listen_addr: "not-an-addr".to_owned(),
            ..Config::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn downloader_defaults() {
        let config = Config::default();
        assert_eq!(
            config.downloader.feed_url,
            "https://mods.vintagestory.at/api/gameversions"
        );
        assert_eq!(
            config.downloader.cdn_base_url,
            "https://cdn.vintagestory.at/"
        );
        assert_eq!(config.downloader.downloads_dir, None);
        assert_eq!(config.downloader.refresh_interval_secs, 6 * 60 * 60);
        assert_eq!(config.server.runners_dir, None);
    }

    #[test]
    fn server_defaults() {
        let config = Config::default();
        assert_eq!(config.server.port, 42420);
        assert_eq!(config.server.child_command, None);
        assert_eq!(config.server.stop_timeout_secs, 20);
        assert_eq!(
            config.server_data_dir(),
            PathBuf::from("./data").join("server_data")
        );
    }

    #[test]
    fn validate_rejects_server_port_zero() {
        let raw = r#"
            [server]
            port = 0
        "#;
        let config: Config = toml::from_str(raw).expect("must parse");
        assert!(config.validate().is_err());
    }

    #[test]
    fn parses_server_section() {
        let raw = r#"
            [server]
            runners_dir = "/srv/vs-runners"
            port = 43000
            stop_timeout_secs = 5
            child_command = ["/usr/bin/fake-vs-server", "--quiet"]
        "#;
        let config: Config = toml::from_str(raw).expect("must parse");
        assert_eq!(
            config.server.runners_dir,
            Some(PathBuf::from("/srv/vs-runners"))
        );
        assert_eq!(config.server.port, 43000);
        assert_eq!(config.server.stop_timeout_secs, 5);
        assert_eq!(
            config.server.child_command,
            Some(vec![
                "/usr/bin/fake-vs-server".to_owned(),
                "--quiet".to_owned()
            ])
        );
    }

    #[test]
    fn path_helpers_default_under_data_dir() {
        let config = Config {
            data_dir: PathBuf::from("/srv/engrenage"),
            ..Config::default()
        };
        assert_eq!(
            config.downloads_dir(),
            PathBuf::from("/srv/engrenage/downloads")
        );
        assert_eq!(
            config.runners_dir(),
            PathBuf::from("/srv/engrenage/runners")
        );
        assert_eq!(
            config.runner_folder(&downloader::GameVersion::parse("1.22.7").unwrap()),
            PathBuf::from("/srv/engrenage/runners/1.22.7")
        );
    }

    #[test]
    fn path_helpers_respect_overrides_and_empty_is_absence() {
        let mut config = Config {
            data_dir: PathBuf::from("/srv/engrenage"),
            ..Config::default()
        };
        config.downloader.downloads_dir = Some(PathBuf::from("/srv/vs-downloads"));
        config.server.runners_dir = Some(PathBuf::from("/srv/vs-runners"));
        assert_eq!(config.downloads_dir(), PathBuf::from("/srv/vs-downloads"));
        assert_eq!(config.runners_dir(), PathBuf::from("/srv/vs-runners"));

        config.downloader.downloads_dir = Some(PathBuf::from(""));
        config.server.runners_dir = Some(PathBuf::from(""));
        assert_eq!(
            config.downloads_dir(),
            PathBuf::from("/srv/engrenage/downloads")
        );
        assert_eq!(
            config.runners_dir(),
            PathBuf::from("/srv/engrenage/runners")
        );
    }

    #[test]
    fn parses_downloader_section() {
        let raw = r#"
            [downloader]
            feed_url = "http://127.0.0.1:9999/feed"
            cdn_base_url = "http://127.0.0.1:9999"
            downloads_dir = "/srv/vs-downloads"
            refresh_interval_secs = 60
        "#;
        let config: Config = toml::from_str(raw).expect("must parse");
        assert_eq!(config.downloader.feed_url, "http://127.0.0.1:9999/feed");
        assert_eq!(config.downloader.cdn_base_url, "http://127.0.0.1:9999");
        assert_eq!(
            config.downloader.downloads_dir,
            Some(PathBuf::from("/srv/vs-downloads"))
        );
        assert_eq!(config.downloader.refresh_interval_secs, 60);
    }
}
