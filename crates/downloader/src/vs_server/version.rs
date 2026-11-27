//! Vintage Story game-version type and release-channel mapping.
//!
//! Version names follow upstream's own strings (`1.22.7`, `1.22.0-rc.10`,
//! `1.22.0-pre.1`), which map cleanly onto semver: ordering, including
//! pre-release identifiers, is inherited from the `semver` crate.

use semver::Version;

/// Which upstream CDN directory serves a release, derived from its
/// pre-release tag. Verified against cdn.vintagestory.at:
///
/// - `1.22.7`         → `stable`
/// - `1.22.0-pre.1`   → `pre`
/// - `1.22.0-rc.10`   → `unstable` (yes, RCs live in "unstable")
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Channel {
    Stable,
    Pre,
    Unstable,
}

impl Channel {
    pub fn as_str(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Pre => "pre",
            Channel::Unstable => "unstable",
        }
    }
}

/// A parsed Vintage Story game version. Ordering follows semver, so
/// `1.22.0-rc.2 < 1.22.0-rc.10 < 1.22.0` and `1.22.0 < 1.22.1`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GameVersion(Version);

impl GameVersion {
    /// Parse an upstream version string. Returns `None` for anything that
    /// is not an `x.y.z[-tag.N]` version (the feed also carries unrelated
    /// tags).
    pub fn parse(name: &str) -> Option<Self> {
        let version: Version = name.parse().ok()?;
        if version.major == 0 || version.minor > 99 || version.patch > 99 {
            return None;
        }
        if !version.build.is_empty() {
            return None;
        }
        Some(Self(version))
    }

    /// Canonical upstream name (`1.22.0-rc.10`).
    pub fn name(&self) -> String {
        self.0.to_string()
    }

    /// Server tarball filename as hosted upstream:
    /// `vs_server_linux-x64_<name>.tar.gz`.
    pub fn server_filename(&self) -> String {
        format!("vs_server_linux-x64_{}.tar.gz", self.name())
    }

    /// Release channel derived from the pre-release tag: its first
    /// identifier (`pre.1` → `pre`, `rc.10` → `rc`).
    pub fn channel(&self) -> Channel {
        let tag = self.0.pre.as_str();
        match tag {
            "" => Channel::Stable,
            tag if tag == "pre" || tag.starts_with("pre.") => Channel::Pre,
            _ => Channel::Unstable, // rc.*, dev.*, anything else upstream adds
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(name: &str) -> GameVersion {
        GameVersion::parse(name).expect("valid version")
    }

    #[test]
    fn parses_upstream_shapes() {
        assert_eq!(v("1.22.7").name(), "1.22.7");
        assert_eq!(v("1.22.0-rc.10").name(), "1.22.0-rc.10");
        assert_eq!(v("1.22.0-pre.1").name(), "1.22.0-pre.1");
        assert_eq!(v("1.4.5-dev.3").name(), "1.4.5-dev.3");
    }

    #[test]
    fn rejects_non_versions() {
        assert!(GameVersion::parse("").is_none());
        assert!(GameVersion::parse("1.22").is_none());
        assert!(GameVersion::parse("latest").is_none());
        assert!(GameVersion::parse("1.22.7+build").is_none());
        assert!(GameVersion::parse("999.999.9").is_none());
    }

    #[test]
    fn channel_mapping() {
        assert_eq!(v("1.22.7").channel(), Channel::Stable);
        assert_eq!(v("1.22.0-pre.1").channel(), Channel::Pre);
        assert_eq!(v("1.22.0-rc.10").channel(), Channel::Unstable);
        assert_eq!(v("1.4.5-dev.3").channel(), Channel::Unstable);
    }

    #[test]
    fn ordering_follows_semver() {
        // Numeric pre-release parts: rc.10 sorts after rc.2.
        assert!(v("1.22.0-rc.2") < v("1.22.0-rc.10"));
        // Pre-releases sort before their release.
        assert!(v("1.22.0-rc.10") < v("1.22.0"));
        assert!(v("1.22.0") < v("1.22.1"));
    }

    #[test]
    fn server_filename_matches_upstream() {
        assert_eq!(
            v("1.22.7").server_filename(),
            "vs_server_linux-x64_1.22.7.tar.gz"
        );
        assert_eq!(
            v("1.22.0-rc.10").server_filename(),
            "vs_server_linux-x64_1.22.0-rc.10.tar.gz"
        );
    }
}
