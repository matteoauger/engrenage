//! Server-tarball domain: game-version discovery and server-only tarball
//! downloads from the Vintage Story CDN.

pub mod feed;
pub mod version;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use tokio::sync::RwLock;

pub use feed::DEFAULT_FEED_URL;
pub use version::{Channel, GameVersion};

/// Canonical CDN root serving `gamefiles/{channel}/…` (verified by HEAD
/// request against upstream).
pub const DEFAULT_CDN_BASE_URL: &str = "https://cdn.vintagestory.at/";

/// Runtime settings for version discovery and tarball downloads. Not
/// user-editable: the URLs are upstream facts and the cadence an internal
/// default, so a broken TOML edit can never break downloads. Tests build
/// their own value pointing at a local mock.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Public feed listing released game versions.
    pub feed_url: String,
    /// ModDB API root; overridden by local mocks in integration tests.
    pub moddb_base_url: String,
    /// CDN base the tarball URLs are derived from. Must be https (plain
    /// http tolerated on loopback only); validated by `Downloader::new`.
    pub cdn_base_url: String,
    /// Feed refresh cadence in seconds; 0 disables the periodic loop
    /// (the startup refresh always runs).
    pub refresh_interval_secs: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            feed_url: DEFAULT_FEED_URL.to_owned(),
            moddb_base_url: "https://mods.vintagestory.at/api/".to_owned(),
            cdn_base_url: DEFAULT_CDN_BASE_URL.to_owned(),
            refresh_interval_secs: 6 * 60 * 60, // every six hours
        }
    }
}

/// Everything needed to discover versions and download their server
/// tarballs. Cheap to clone (reqwest client + paths behind a lock).
#[derive(Clone)]
pub struct Downloader {
    client: reqwest::Client,
    feed_url: String,
    cdn_base_url: reqwest::Url,
    download_dir: PathBuf,
    // Replaced wholesale after each refresh.
    versions: Arc<RwLock<Vec<GameVersion>>>,
}

impl Downloader {
    /// Build a server-tarball downloader from `settings`, placing tarballs
    /// in `download_dir`. The `cdn_base_url` must be a valid https URL
    /// (plain http is tolerated for loopback hosts only — local mocks and
    /// dev servers)
    pub fn new(settings: Settings, download_dir: PathBuf) -> Result<Self> {
        let Settings {
            feed_url,
            moddb_base_url: _,
            cdn_base_url,
            refresh_interval_secs: _,
        } = settings;
        let base = reqwest::Url::parse(&cdn_base_url)
            .with_context(|| format!("invalid cdn_base_url '{cdn_base_url}'"))?;
        let https_ok = match (base.scheme(), base.host_str()) {
            ("https", _) => true,
            ("http", Some(host)) => is_loopback_host(host),
            _ => false,
        };
        if !https_ok {
            anyhow::bail!(
                "invalid cdn_base_url '{cdn_base_url}': must use https (http allowed on loopback only)"
            );
        }

        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .read_timeout(std::time::Duration::from_secs(30))
            .build()
            .context("building download http client")?;

        Ok(Self {
            client,
            feed_url,
            cdn_base_url: base,
            download_dir,
            versions: Arc::new(RwLock::new(Vec::new())),
        })
    }

    /// Fetch the version feed and replace the known-version list (newest
    /// first).
    pub async fn refresh_versions(&self) -> Result<Vec<GameVersion>> {
        let mut feed = feed::fetch(&self.client, &self.feed_url).await?;
        feed.sort();
        feed.reverse();
        *self.versions.write().await = feed.clone();
        Ok(feed)
    }

    /// Known versions from the last refresh, newest first. Empty until the
    /// first [`Self::refresh_versions`].
    pub async fn known_versions(&self) -> Vec<GameVersion> {
        self.versions.read().await.clone()
    }

    /// Derive the tarball URL for a version from the configured CDN base.
    fn cdn_url_for(&self, version: &GameVersion) -> Result<reqwest::Url> {
        cdn_url(&self.cdn_base_url, version)
    }

    /// Download a version's server tarball into the configured directory.
    /// See [`crate::engine::download`] for the atomic-file and hashing
    /// details.
    pub async fn download(
        &self,
        version: &GameVersion,
        progress: impl Fn(u64, Option<u64>) + Send + Sync + 'static,
    ) -> Result<crate::engine::DownloadedFile> {
        let url = self.cdn_url_for(version)?;
        let dest = self.download_dir.join(version.server_filename());
        crate::engine::download(&self.client, &url, &dest, progress).await
    }
}

/// Derive the tarball URL for a version from the CDN base URL:
/// `{base}/gamefiles/{channel}/{filename}`.
pub fn cdn_url(base: &reqwest::Url, version: &GameVersion) -> Result<reqwest::Url> {
    let channel = version.channel();
    base.join(&format!(
        "gamefiles/{channel}/{filename}",
        channel = channel.as_str(),
        filename = version.server_filename(),
    ))
    .with_context(|| format!("deriving tarball URL from base {base}"))
}

/// Plain http is tolerated only for loopback hosts (local mocks, tests);
/// anything reachable from the network must ride TLS.
fn is_loopback_host(host: &str) -> bool {
    host == "localhost"
        || host == "[::1]"
        || host
            .parse::<std::net::Ipv4Addr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(url: &str) -> reqwest::Url {
        reqwest::Url::parse(url).expect("static base parses")
    }

    #[test]
    fn cdn_urls_match_verified_upstream_layout() {
        // Verified by HEAD request against cdn.vintagestory.at (200):
        // stable → gamefiles/stable, pre → gamefiles/pre, rc → gamefiles/unstable.
        let default_base = base(DEFAULT_CDN_BASE_URL);
        assert_eq!(
            cdn_url(&default_base, &GameVersion::parse("1.22.7").unwrap())
                .unwrap()
                .as_str(),
            "https://cdn.vintagestory.at/gamefiles/stable/vs_server_linux-x64_1.22.7.tar.gz"
        );
        assert_eq!(
            cdn_url(&default_base, &GameVersion::parse("1.22.0-pre.1").unwrap())
                .unwrap()
                .as_str(),
            "https://cdn.vintagestory.at/gamefiles/pre/vs_server_linux-x64_1.22.0-pre.1.tar.gz"
        );
        assert_eq!(
            cdn_url(&default_base, &GameVersion::parse("1.22.0-rc.10").unwrap())
                .unwrap()
                .as_str(),
            "https://cdn.vintagestory.at/gamefiles/unstable/vs_server_linux-x64_1.22.0-rc.10.tar.gz"
        );
        assert_eq!(
            GameVersion::parse("1.22.7").unwrap().channel(),
            Channel::Stable
        );
    }

    #[test]
    fn base_without_trailing_slash_still_joins() {
        // `Url::join` resolves relative to the last path segment, so a base
        // without a trailing slash must not drop the "gamefiles" prefix.
        let no_slash = base("https://mirror.example.net");
        assert_eq!(
            cdn_url(&no_slash, &GameVersion::parse("1.22.7").unwrap())
                .unwrap()
                .as_str(),
            "https://mirror.example.net/gamefiles/stable/vs_server_linux-x64_1.22.7.tar.gz"
        );
    }
}
