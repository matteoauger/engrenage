//! Engrenage configuration: the TOML model, validation and defaults.
//!
//! This crate owns the config file (`engrenage.toml`) end to end: the typed
//! model, its validation, defaults, and the on-disk store
//! ([`ConfigStore`]). It knows files and validity only — no axum, no
//! SQLite, no server lifecycle. Technical upstream details (feed/CDN
//! URLs, refresh cadence) are deliberately absent: they are constants in
//! the `downloader` crate, not user-editable settings.

mod error;
mod store;

pub use error::ConfigError;
pub use store::{ConfigStore, Edit};

use std::{net::SocketAddr, path::PathBuf};

use serde::{Deserialize, Serialize};

/// Manager configuration, loaded from `engrenage.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    /// Address the dashboard listens on.
    #[serde(default = "default_listen_addr")]
    pub listen_addr: String,
    /// Root directory for manager state (SQLite db, downloads, runner
    /// folders, staging, and default server data).
    #[serde(default = "default_data_dir")]
    pub data_dir: PathBuf,
    /// Dedicated-server data path (`--dataPath`). An explicit path must be
    /// absolute; when omitted, it resolves to `<data_dir>/server_data`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_data_dir: Option<PathBuf>,
    /// Server-side settings (game server lifecycle).
    #[serde(default)]
    pub server: ServerConfig,
}

/// `[server]` settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerConfig {
    /// Port of the vintage story server.
    /// Always forwarded to the server (`--port`), so the configured value is
    /// the authoritative one.
    #[serde(default = "default_server_port")]
    pub port: u16,

    /// Number of months to retain archived server-run logs.
    #[serde(default = "default_log_retention_months")]
    pub log_retention_months: u8,

    /// Launch argv override (program + arguments) for the game server
    /// process. When set, the manager launches this instead of the assigned
    /// runner's `VintagestoryServer` (tests, unusual layouts). Use
    /// `{runner_dir}` in an argument to follow the currently assigned runner.
    /// `--dataPath` and `--port` are always appended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_command: Option<Vec<String>>,

    /// How long a graceful shutdown may take, in seconds, before the
    /// process is killed. Large servers need time to save the world.
    #[serde(default = "default_stop_timeout_secs")]
    pub stop_timeout_secs: u64,

    /// Start the assigned game server when the manager boots. The
    /// dashboard can toggle this (persisted back into the TOML file);
    /// it is only consumed at manager startup.
    #[serde(default)]
    pub autostart_gameserver: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            port: default_server_port(),
            log_retention_months: default_log_retention_months(),
            child_command: None,
            stop_timeout_secs: default_stop_timeout_secs(),
            autostart_gameserver: false,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            listen_addr: default_listen_addr(),
            data_dir: default_data_dir(),
            server_data_dir: None,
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

fn default_server_port() -> u16 {
    42420
}

fn default_log_retention_months() -> u8 {
    6
}

fn default_stop_timeout_secs() -> u64 {
    20
}

impl Config {
    /// Parse from TOML text and validate. The store's single entry point
    /// for turning file bytes into a checked [`Config`].
    pub fn parse(raw: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(raw).map_err(|e| ConfigError::Parse(e.to_string()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn override_listen_addr(&mut self, listen_addr: String) {
        self.listen_addr = listen_addr;
    }

    /// Reject structurally parseable but invalid configuration. Runs at
    /// boot (fail-fast) and after every in-place edit (before any write).
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.listen_addr.parse::<SocketAddr>().map_err(|e| {
            ConfigError::Validate(format!("invalid listen_addr '{}': {e}", self.listen_addr))
        })?;
        if self.data_dir.as_os_str().is_empty() {
            return Err(ConfigError::Validate(
                "data_dir must not be empty".to_owned(),
            ));
        }
        if self
            .server_data_dir
            .as_ref()
            .is_some_and(|path| !path.is_absolute())
        {
            return Err(ConfigError::Validate(
                "server_data_dir must be an absolute path when configured".to_owned(),
            ));
        }
        if self.server.port == 0 {
            return Err(ConfigError::Validate(
                "server.port must not be 0 (an OS-random port cannot be tracked)".to_owned(),
            ));
        }
        if !(1..=24).contains(&self.server.log_retention_months) {
            return Err(ConfigError::Validate(
                "server.log_retention_months must be between 1 and 24".to_owned(),
            ));
        }
        Ok(())
    }

    /// The game server's own data directory (`--dataPath`): worlds,
    /// `serverconfig.json`, `Logs/`. An absent override defaults to
    /// `<data_dir>/server_data`.
    pub fn server_data_dir(&self) -> PathBuf {
        self.server_data_dir
            .clone()
            .unwrap_or_else(|| self.data_dir.join("server_data"))
    }

    pub(crate) fn resolve_server_data_dir(&mut self) -> Result<(), ConfigError> {
        self.validate()?;
        self.server_data_dir = Some(std::path::absolute(self.server_data_dir())?);
        Ok(())
    }

    /// Directory server tarballs are downloaded into: `data_dir/downloads`.
    pub fn downloads_dir(&self) -> PathBuf {
        self.data_dir.join("downloads")
    }

    /// Directory runner folders are written to: `data_dir/runners`.
    pub fn runners_dir(&self) -> PathBuf {
        self.data_dir.join("runners")
    }

    /// The folder a version is extracted into: `runners/<version_name>/`.
    pub fn runner_folder(&self, version_name: &str) -> PathBuf {
        self.runners_dir().join(version_name)
    }

    /// Desired mod sets, separate from runner binaries and live server data.
    pub fn staging_dir(&self) -> PathBuf {
        self.data_dir.join("staging")
    }

    pub fn staged_mods_dir(&self, version_name: &str) -> PathBuf {
        self.staging_dir().join(version_name)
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
        assert!(!config.server.autostart_gameserver);
    }

    #[test]
    fn parses_toml() {
        let config = Config::parse(
            r#"
            listen_addr = "0.0.0.0:9090"
            data_dir = "/var/lib/engrenage"
        "#,
        )
        .expect("must parse");
        assert_eq!(config.listen_addr, "0.0.0.0:9090");
        assert_eq!(config.data_dir, PathBuf::from("/var/lib/engrenage"));
    }

    #[test]
    fn parse_rejects_invalid_toml() {
        assert!(matches!(
            Config::parse("listen_addr = 12"),
            Err(ConfigError::Parse(_))
        ));
    }

    #[test]
    fn parse_rejects_invalid_values() {
        let raw = r#"
            [server]
            port = 0
        "#;
        assert!(matches!(Config::parse(raw), Err(ConfigError::Validate(_))));
    }

    #[test]
    fn validate_rejects_bad_listen_addr() {
        let config = Config {
            listen_addr: "not-an-addr".to_owned(),
            ..Config::default()
        };
        assert!(matches!(config.validate(), Err(ConfigError::Validate(_))));
    }

    #[test]
    fn server_defaults() {
        let config = Config::default();
        assert_eq!(config.server.port, 42420);
        assert_eq!(config.server.log_retention_months, 6);
        assert_eq!(config.server.child_command, None);
        assert_eq!(config.server.stop_timeout_secs, 20);
        assert_eq!(
            config.server_data_dir(),
            PathBuf::from("./data").join("server_data")
        );
    }

    #[test]
    fn explicitly_configured_server_data_dir_must_be_absolute() {
        let config = Config {
            server_data_dir: Some(PathBuf::from("./server-data")),
            ..Config::default()
        };

        assert!(matches!(
            config.validate(),
            Err(ConfigError::Validate(message)) if message.contains("absolute path")
        ));
    }

    #[test]
    fn configured_server_data_dir_overrides_the_default() {
        let expected = std::env::temp_dir().join("engrenage-custom-server-data");
        let config = Config::parse(&format!(
            "server_data_dir = {:?}",
            expected.to_string_lossy()
        ))
        .expect("absolute server data path parses");

        assert_eq!(config.server_data_dir(), expected);
    }

    #[test]
    fn validate_rejects_server_port_zero() {
        let config: Config = toml::from_str("[server]\nport = 0").expect("parses structurally");
        assert!(matches!(config.validate(), Err(ConfigError::Validate(_))));
    }

    #[test]
    fn parses_server_section() {
        let config = Config::parse(
            r#"
            [server]
            port = 43000
            stop_timeout_secs = 5
            child_command = ["/usr/bin/fake-vs-server", "--quiet"]
            autostart_gameserver = true
            log_retention_months = 24
        "#,
        )
        .expect("must parse");
        assert_eq!(config.server.port, 43000);
        assert_eq!(config.server.stop_timeout_secs, 5);
        assert_eq!(
            config.server.child_command,
            Some(vec![
                "/usr/bin/fake-vs-server".to_owned(),
                "--quiet".to_owned()
            ])
        );
        assert!(config.server.autostart_gameserver);
        assert_eq!(config.server.log_retention_months, 24);
    }

    #[test]
    fn log_settings_default_when_absent() {
        let config = Config::parse("[server]\nport = 43000").expect("must parse");

        assert_eq!(config.server.log_retention_months, 6);
    }

    #[test]
    fn validation_rejects_log_retention_outside_one_to_twenty_four_months() {
        for months in [0, 25, u8::MAX] {
            let config = Config {
                server: ServerConfig {
                    log_retention_months: months,
                    ..ServerConfig::default()
                },
                ..Config::default()
            };

            assert!(
                matches!(config.validate(), Err(ConfigError::Validate(message)) if message.contains("log_retention_months")),
                "months={months} should fail validation"
            );
        }
    }

    #[test]
    fn stale_persistent_logs_option_does_not_break_config_loading() {
        let config = Config::parse(
            "[server]\nport = 43000\npersistent_logs = false\nlog_retention_months = 6",
        )
        .expect("stale option must not break loading");
        assert_eq!(config.server.port, 43000);
        assert_eq!(config.server.log_retention_months, 6);
    }

    #[test]
    fn ignores_stale_console_palette_from_existing_config() {
        let config =
            Config::parse("[console]\nlog_palette = \"colorblind\"\n\n[server]\nport = 43000")
                .expect("stale console settings must not break loading");

        assert_eq!(config.server.port, 43000);
        assert!(
            !toml::to_string(&config)
                .expect("config must serialize")
                .contains("[console]")
        );
    }

    #[test]
    fn autostart_defaults_to_false_when_absent() {
        let config = Config::parse("[server]\nport = 43000").expect("must parse");
        assert!(!config.server.autostart_gameserver);
    }

    /// Every location is derived from `data_dir`; there are no overrides.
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
            config.runner_folder("1.22.7"),
            PathBuf::from("/srv/engrenage/runners/1.22.7")
        );
    }

    /// A stale `[downloader]` section from an earlier release is ignored
    /// (unknown keys never fail the parse) so existing config files keep
    /// loading without user action.
    #[test]
    fn stale_downloader_section_is_ignored() {
        let config = Config::parse(
            r#"
            [downloader]
            feed_url = "http://127.0.0.1:9999/feed"
            downloads_dir = "/srv/vs-downloads"

            [server]
            port = 43000
        "#,
        )
        .expect("stale section must not break the parse");
        assert_eq!(config.server.port, 43000);
        assert_eq!(
            config.downloads_dir(),
            PathBuf::from("./data").join("downloads")
        );
    }

    #[test]
    fn serializes_defaults_without_nulls() {
        let rendered = toml::to_string(&Config::default()).expect("must serialize");
        assert!(rendered.contains("listen_addr = \"127.0.0.1:8080\""));
        assert!(!rendered.contains("downloads_dir"));
        assert!(!rendered.contains("runners_dir"));
        assert!(rendered.contains("autostart_gameserver = false"));
    }

    #[test]
    fn validate_rejects_empty_data_dir() {
        let config = Config {
            data_dir: PathBuf::from(""),
            ..Config::default()
        };
        assert!(matches!(config.validate(), Err(ConfigError::Validate(_))));
    }
}
