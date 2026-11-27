//! Public version feed: the Vintage Story mod database lists every released
//! game version (including pre-releases) behind an unauthenticated JSON API.

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::vs_server::version::GameVersion;

/// Public, unauthenticated endpoint listing all game versions.
pub const DEFAULT_FEED_URL: &str = "https://mods.vintagestory.at/api/gameversions";

#[derive(Debug, Deserialize)]
struct FeedResponse {
    statuscode: String,
    #[serde(default)]
    gameversions: Vec<Tag>,
}

#[derive(Debug, Deserialize)]
struct Tag {
    name: String,
}

/// Parse a feed payload, skipping entries that are not game versions
/// (unknown / malformed tags are ignored, not fatal).
pub fn parse(body: &str) -> Result<Vec<GameVersion>> {
    let response: FeedResponse = serde_json::from_str(body).context("parsing feed JSON")?;
    if response.statuscode != "200" {
        anyhow::bail!("feed answered with statuscode {}", response.statuscode);
    }

    let mut versions: Vec<GameVersion> = response
        .gameversions
        .into_iter()
        .filter_map(|tag| GameVersion::parse(&tag.name))
        .collect();

    versions.sort();
    versions.reverse();
    versions.dedup();
    Ok(versions)
}

/// Fetch and parse the version feed.
pub async fn fetch(client: &reqwest::Client, url: &str) -> Result<Vec<GameVersion>> {
    let body = client
        .get(url)
        .send()
        .await
        .context("requesting version feed")?
        .error_for_status()
        .context("version feed request failed")?
        .text()
        .await
        .context("reading version feed body")?;

    parse(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_realistic_payload() {
        let body = r##"{"statuscode":"200","gameversions":[
            {"tagid":1,"name":"1.22.7","color":"#CCCCCC"},
            {"tagid":2,"name":"1.22.0-rc.9","color":"#CCCCCC"},
            {"tagid":3,"name":"1.22.0-rc.10","color":"#CCCCCC"},
            {"tagid":4,"name":"1.22.0","color":"#CCCCCC"},
            {"tagid":5,"name":"something-not-a-version","color":"#CCCCCC"}
        ]}"##;

        let versions = parse(body).expect("parses");
        let names: Vec<String> = versions.iter().map(|v| v.name()).collect();
        assert_eq!(
            names,
            vec!["1.22.7", "1.22.0", "1.22.0-rc.10", "1.22.0-rc.9"]
        );
    }

    #[test]
    fn non_200_statuscode_fails() {
        let body = r#"{"statuscode":"400"}"#;
        assert!(parse(body).is_err());
    }

    #[test]
    fn malformed_json_fails() {
        assert!(parse("<html>login page</html>").is_err());
    }

    #[test]
    fn empty_list_is_ok() {
        let versions = parse(r##"{"statuscode":"200","gameversions":[]}"##).expect("parses");
        assert!(versions.is_empty());
    }

    #[test]
    fn semver_metadata_versions_are_rejected() {
        let body = r##"{"statuscode":"200","gameversions":[
            {"tagid":1,"name":"1.22.7"},
            {"tagid":2,"name":"1.22.7+weird"}
        ]}"##;
        let versions = parse(body).expect("parses");
        assert_eq!(versions.len(), 1);
    }
}
