//! Isolated V1 ModDB adapter. All browser requests use normalized data from here.
use std::{
    collections::HashMap,
    net::IpAddr,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use futures_util::{StreamExt, stream};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::RwLock;

const MAX_JSON: usize = 4 * 1024 * 1024;
const MAX_CATALOG_JSON: usize = 12 * 1024 * 1024;
const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;
const MAX_THUMBNAIL: usize = 512 * 1024;
const CATALOG_PAGE_SIZE: usize = 16;
const CATALOG_CACHE_TTL: Duration = Duration::from_secs(120);

#[derive(Debug, thiserror::Error)]
pub enum ModDbError {
    #[error("ModDB is unavailable: {0}")]
    Unavailable(String),
    #[error("ModDB returned invalid data: {0}")]
    Invalid(String),
    #[error("download failed: {0}")]
    Download(String),
}

#[derive(Debug, Clone, Deserialize)]
struct Envelope {
    statuscode: String,
    #[serde(default)]
    gameversions: Vec<Tag>,
    #[serde(default)]
    mods: Vec<SearchMod>,
    r#mod: Option<DetailMod>,
}

#[derive(Debug, Clone, Deserialize)]
struct Tag {
    tagid: i64,
    name: String,
}

#[derive(Debug, Clone, Deserialize)]
struct SearchMod {
    modid: i64,
    name: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    logo: Option<String>,
    #[serde(default)]
    side: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogSort {
    RecentlyUpdated,
    MostDownloaded,
}

impl CatalogSort {
    fn orderby(self) -> &'static str {
        match self {
            Self::RecentlyUpdated => "lastreleased",
            Self::MostDownloaded => "downloads",
        }
    }
}

pub struct CatalogPage {
    pub version_supported: bool,
    pub items: Vec<CatalogItem>,
    pub next_offset: Option<usize>,
}

fn rank_search_results(items: &mut [SearchMod], query: &str) {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return;
    }
    let rank = |item: &SearchMod| {
        let name = item.name.to_lowercase();
        if name == query {
            0
        } else if name.starts_with(&query) {
            1
        } else if name.contains(&query) {
            2
        } else if item.summary.to_lowercase().contains(&query) {
            3
        } else {
            4
        }
    };
    items.sort_by(|left, right| {
        rank(left)
            .cmp(&rank(right))
            .then_with(|| right.downloads.cmp(&left.downloads))
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
}

#[derive(Debug, Clone, Deserialize)]
struct DetailMod {
    modid: i64,
    #[serde(default)]
    assetid: Option<i64>,
    name: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    side: String,
    #[serde(default)]
    logofile: Option<String>,
    #[serde(default)]
    releases: Vec<ReleaseDto>,
}

#[derive(Debug, Clone, Deserialize)]
struct ReleaseDto {
    releaseid: i64,
    mainfile: Option<String>,
    filename: Option<String>,
    modidstr: String,
    modversion: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub release_id: i64,
    pub mod_id: String,
    pub version: String,
    pub file_name: String,
    pub compatible_game_versions: Vec<String>,
    #[serde(skip)]
    pub download_url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDetail {
    pub mod_db_id: i64,
    pub asset_id: Option<i64>,
    pub name: String,
    pub description: String,
    pub description_html: String,
    pub side: String,
    pub thumbnail: Option<String>,
    pub releases: Vec<Release>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    pub mod_db_id: i64,
    pub name: String,
    pub summary: String,
    pub thumbnail: Option<String>,
    pub side: String,
    pub selected_release: Option<Release>,
}

pub struct Thumbnail {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
}

fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else {
        None
    }
}

#[derive(Clone)]
pub struct ModDb {
    client: Client,
    base: Url,
    tags: Arc<RwLock<TagCache>>,
    listings: Arc<RwLock<ListingCache>>,
}

type TagCache = Option<(Instant, HashMap<String, i64>)>;
type ListingCache = HashMap<String, (Instant, Arc<Vec<SearchMod>>)>;

fn permitted(url: &Url, base: &Url) -> bool {
    if url.username() != "" || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    if url.scheme() == "http" {
        return base.scheme() == "http"
            && url.origin() == base.origin()
            && host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    }
    url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && (host == "mods.vintagestory.at" || host == "moddbcdn.vintagestory.at")
}

impl ModDb {
    pub async fn thumbnail(&self, image_url: &str) -> Result<Thumbnail, ModDbError> {
        let url = Url::parse(image_url).map_err(|error| ModDbError::Invalid(error.to_string()))?;
        if !permitted(&url, &self.base) {
            return Err(ModDbError::Invalid("untrusted image origin".into()));
        }
        let mut response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|error| ModDbError::Unavailable(error.to_string()))?
            .error_for_status()
            .map_err(|error| ModDbError::Unavailable(error.to_string()))?;
        if response
            .content_length()
            .is_some_and(|size| size > MAX_THUMBNAIL as u64)
        {
            return Err(ModDbError::Invalid("image too large".into()));
        }
        let media_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.split(';').next().unwrap_or("").trim().to_owned());
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| ModDbError::Unavailable(error.to_string()))?
        {
            if bytes.len() + chunk.len() > MAX_THUMBNAIL {
                return Err(ModDbError::Invalid("image too large".into()));
            }
            bytes.extend_from_slice(&chunk);
        }
        let extension = image_extension(&bytes)
            .ok_or_else(|| ModDbError::Invalid("unsupported image format".into()))?;
        let expected_type = match extension {
            "png" => "image/png",
            "jpg" => "image/jpeg",
            "webp" => "image/webp",
            "gif" => "image/gif",
            _ => return Err(ModDbError::Invalid("unsupported image format".into())),
        };
        if media_type
            .as_deref()
            .is_some_and(|kind| kind != expected_type && kind != "application/octet-stream")
        {
            return Err(ModDbError::Invalid("image content type mismatch".into()));
        }
        Ok(Thumbnail { bytes, extension })
    }

    pub fn new(base: &str) -> Result<Self, ModDbError> {
        let mut base = Url::parse(base).map_err(|e| ModDbError::Invalid(e.to_string()))?;
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        if !permitted(&base, &base) {
            return Err(ModDbError::Invalid("untrusted ModDB origin".into()));
        }
        let allowed = base.clone();
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(90))
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() < 5 && permitted(attempt.url(), &allowed) {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()
            .map_err(|e| ModDbError::Invalid(e.to_string()))?;
        Ok(Self {
            client,
            base,
            tags: Arc::new(RwLock::new(None)),
            listings: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    async fn get(&self, url: Url) -> Result<Envelope, ModDbError> {
        let max_bytes = if url.path().ends_with("/mods") {
            MAX_CATALOG_JSON
        } else {
            MAX_JSON
        };
        let mut response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| ModDbError::Unavailable(e.to_string()))?
            .error_for_status()
            .map_err(|e| ModDbError::Unavailable(e.to_string()))?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| ModDbError::Unavailable(e.to_string()))?
        {
            if bytes.len() + chunk.len() > max_bytes {
                return Err(ModDbError::Invalid("catalog response too large".into()));
            }
            bytes.extend_from_slice(&chunk);
        }
        let body: Envelope =
            serde_json::from_slice(&bytes).map_err(|e| ModDbError::Invalid(e.to_string()))?;
        if body.statuscode != "200" {
            return Err(ModDbError::Unavailable(format!(
                "application status {}",
                body.statuscode
            )));
        }
        Ok(body)
    }

    pub async fn tag(&self, version: &str) -> Result<Option<i64>, ModDbError> {
        if let Some((loaded_at, tags)) = self.tags.read().await.as_ref()
            && loaded_at.elapsed() < Duration::from_secs(60 * 60)
        {
            return Ok(tags.get(version).copied());
        }
        let url = self
            .base
            .join("gameversions")
            .map_err(|e| ModDbError::Invalid(e.to_string()))?;
        let tags: HashMap<String, i64> = self
            .get(url)
            .await?
            .gameversions
            .into_iter()
            .map(|tag| (tag.name, tag.tagid))
            .collect();
        let selected = tags.get(version).copied();
        *self.tags.write().await = Some((Instant::now(), tags));
        Ok(selected)
    }

    pub async fn detail(&self, id: i64) -> Result<ModDetail, ModDbError> {
        let url = self
            .base
            .join(&format!("mod/{id}"))
            .map_err(|e| ModDbError::Invalid(e.to_string()))?;
        let mod_ = self
            .get(url)
            .await?
            .r#mod
            .ok_or_else(|| ModDbError::Invalid("missing mod detail".into()))?;
        if mod_.modid != id {
            return Err(ModDbError::Invalid("mod identity mismatch".into()));
        }
        Ok(ModDetail {
            mod_db_id: id,
            asset_id: mod_.assetid.filter(|asset_id| *asset_id > 0),
            name: mod_.name,
            description: strip_html(mod_.text.as_deref().unwrap_or("")),
            description_html: mod_.text.unwrap_or_default(),
            side: mod_.side,
            thumbnail: mod_
                .logofile
                .filter(|url| Url::parse(url).is_ok_and(|url| permitted(&url, &self.base))),
            releases: mod_
                .releases
                .into_iter()
                .filter_map(|release| {
                    Some(Release {
                        release_id: release.releaseid,
                        mod_id: release.modidstr,
                        version: release.modversion,
                        file_name: release.filename?,
                        compatible_game_versions: release.tags,
                        download_url: release.mainfile?,
                    })
                })
                .collect(),
        })
    }

    pub async fn search(
        &self,
        version: &str,
        query: &str,
        compatible_only: bool,
        sort: CatalogSort,
        offset: usize,
    ) -> Result<CatalogPage, ModDbError> {
        let tag = self.tag(version).await?;
        if tag.is_none() && compatible_only {
            return Ok(CatalogPage {
                version_supported: false,
                items: Vec::new(),
                next_offset: None,
            });
        }
        let mut url = self
            .base
            .join("mods")
            .map_err(|e| ModDbError::Invalid(e.to_string()))?;
        {
            let mut params = url.query_pairs_mut();
            params.append_pair("text", query);
            params.append_pair(
                "orderby",
                if query.trim().is_empty() {
                    sort.orderby()
                } else {
                    "lastreleased"
                },
            );
            if let Some(tag) = tag.filter(|_| compatible_only) {
                params.append_pair("gv", &tag.to_string());
            }
        }
        let cache_key = url.as_str().to_owned();
        let cached = self
            .listings
            .read()
            .await
            .get(&cache_key)
            .and_then(|(at, mods)| (at.elapsed() < CATALOG_CACHE_TTL).then(|| Arc::clone(mods)));
        let listing = if let Some(mods) = cached {
            mods
        } else {
            let mut mods = self.get(url).await?.mods;
            // Rank the whole search response: title matches can be deep in
            // ModDB's last-released order. Browsing retains upstream ordering.
            if !query.trim().is_empty() {
                rank_search_results(&mut mods, query);
            }
            let mods = Arc::new(mods);
            let mut cache = self.listings.write().await;
            cache.retain(|_, (at, _)| at.elapsed() < CATALOG_CACHE_TTL);
            if cache.len() >= 8 {
                cache.clear();
            }
            cache.insert(cache_key, (Instant::now(), Arc::clone(&mods)));
            mods
        };
        let candidates: Vec<_> = listing
            .iter()
            .filter(|item| !is_client_only(&item.side))
            .skip(offset)
            .take(CATALOG_PAGE_SIZE + 1)
            .cloned()
            .collect();
        let next_offset =
            (candidates.len() > CATALOG_PAGE_SIZE).then_some(offset + CATALOG_PAGE_SIZE);
        let results = stream::iter(candidates.into_iter().take(CATALOG_PAGE_SIZE).map(
            |item| async move {
                let detail = self.detail(item.modid).await?;
                Ok::<_, ModDbError>((item, detail))
            },
        ))
        .buffered(4)
        .collect::<Vec<_>>()
        .await;
        let mut items = Vec::new();
        for result in results {
            let (item, detail) = result?;
            if is_client_only(&item.side) || is_client_only(&detail.side) {
                continue;
            }
            let selected_release = if compatible_only {
                choose_release(&detail.releases, version)
            } else {
                choose_release(&detail.releases, version)
                    .or_else(|| newest_stable_release(&detail.releases))
            };
            if compatible_only && selected_release.is_none() {
                continue;
            }
            items.push(CatalogItem {
                mod_db_id: item.modid,
                name: item.name,
                summary: strip_html(&item.summary),
                thumbnail: item
                    .logo
                    .filter(|url| Url::parse(url).is_ok_and(|url| permitted(&url, &self.base))),
                side: item.side,
                selected_release,
            });
        }
        Ok(CatalogPage {
            version_supported: tag.is_some(),
            items,
            next_offset,
        })
    }

    /// Find a unique ModDB entry whose release metadata declares this exact mod ID.
    ///
    /// The search query is only candidate discovery; release IDs are checked from
    /// mod details before a link is returned.
    pub async fn find_by_mod_id(&self, mod_id: &str) -> Result<Option<i64>, ModDbError> {
        let mut url = self
            .base
            .join("mods")
            .map_err(|error| ModDbError::Invalid(error.to_string()))?;
        url.query_pairs_mut()
            .append_pair("text", mod_id)
            .append_pair("orderby", "lastreleased");
        let mut candidates: Vec<_> = self
            .get(url)
            .await?
            .mods
            .into_iter()
            .filter(|candidate| !is_client_only(&candidate.side))
            .collect();
        rank_search_results(&mut candidates, mod_id);
        if candidates.len() > CATALOG_PAGE_SIZE {
            return Ok(None);
        }
        let details = stream::iter(candidates.into_iter().map(|candidate| async move {
            let id = candidate.modid;
            self.detail(id).await.map(|detail| (id, detail))
        }))
        .buffered(4)
        .collect::<Vec<_>>()
        .await;

        let mut matches = std::collections::HashSet::new();
        for result in details {
            let (id, detail) = result?;
            if !is_client_only(&detail.side)
                && detail
                    .releases
                    .iter()
                    .any(|release| release.mod_id.eq_ignore_ascii_case(mod_id))
            {
                matches.insert(id);
                if matches.len() > 1 {
                    return Ok(None);
                }
            }
        }
        Ok(matches.into_iter().next())
    }

    pub async fn download(
        &self,
        release: &Release,
        path: &Path,
        progress: impl Fn(u64) + Send,
    ) -> Result<(u64, String), ModDbError> {
        // Unlike server tarballs, ModDB archives require a hard stream limit
        // and must use the origin-restricted client (including redirects).
        let url =
            Url::parse(&release.download_url).map_err(|e| ModDbError::Invalid(e.to_string()))?;
        if !permitted(&url, &self.base) {
            return Err(ModDbError::Invalid("untrusted download origin".into()));
        }
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| ModDbError::Download(e.to_string()))?
            .error_for_status()
            .map_err(|e| ModDbError::Download(e.to_string()))?;
        if response
            .content_length()
            .is_some_and(|len| len > MAX_ARCHIVE)
        {
            return Err(ModDbError::Download("archive too large".into()));
        }
        let mut file = tokio::fs::File::create(path)
            .await
            .map_err(|e| ModDbError::Download(e.to_string()))?;
        let mut stream = response.bytes_stream();
        let mut count = 0u64;
        let mut hash = Sha256::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| ModDbError::Download(e.to_string()))?;
            count += chunk.len() as u64;
            if count > MAX_ARCHIVE {
                return Err(ModDbError::Download("archive too large".into()));
            }
            hash.update(&chunk);
            file.write_all(&chunk)
                .await
                .map_err(|e| ModDbError::Download(e.to_string()))?;
            progress(count);
        }
        file.sync_all()
            .await
            .map_err(|e| ModDbError::Download(e.to_string()))?;
        Ok((
            count,
            hash.finalize()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        ))
    }
}

pub fn choose_release(releases: &[Release], version: &str) -> Option<Release> {
    releases
        .iter()
        .filter(|release| {
            release
                .compatible_game_versions
                .iter()
                .any(|tag| tag == version)
                && !release.version.contains('-')
        })
        .max_by(compare_releases)
        .cloned()
}

fn newest_stable_release(releases: &[Release]) -> Option<Release> {
    releases
        .iter()
        .filter(|release| !release.version.contains('-'))
        .max_by(compare_releases)
        .cloned()
}

fn compare_releases(a: &&Release, b: &&Release) -> std::cmp::Ordering {
    let a_version = semver::Version::parse(&a.version);
    let b_version = semver::Version::parse(&b.version);
    a_version
        .ok()
        .cmp(&b_version.ok())
        .then(a.release_id.cmp(&b.release_id))
}

fn is_client_only(side: &str) -> bool {
    side.trim().eq_ignore_ascii_case("client")
}

// Upstream descriptions are HTML. Render only text, never pass HTML through to React.
fn strip_html(html: &str) -> String {
    let mut text = String::new();
    let mut tag = false;
    for ch in html.chars().take(8000) {
        match ch {
            '<' => tag = true,
            '>' => {
                tag = false;
                text.push(' ');
            }
            _ if !tag => text.push(ch),
            _ => {}
        }
    }
    text.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response() -> &'static str {
        r#"{"statuscode":"200","mod":{"modid":12,"assetid":68592,"name":"Fixture","text":"<p>Safe &amp; sound</p>","side":"both","releases":[{"releaseid":44,"mainfile":"https://mods.vintagestory.at/download/7/Fixture.zip","filename":"Fixture.zip","modidstr":"fixture","modversion":"1.0.0","tags":["1.22.7"]}]}}"#
    }

    #[test]
    fn mod_detail_fixture_keeps_exact_release_identity_and_tags() {
        let body: Envelope = serde_json::from_str(response()).expect("fixture parses");
        let dto = body.r#mod.expect("detail exists");
        let release = &dto.releases[0];
        assert_eq!(dto.modid, 12);
        assert_eq!(dto.assetid, Some(68592));
        assert_eq!(release.modidstr, "fixture");
        assert_eq!(release.tags, ["1.22.7"]);
        assert_eq!(
            strip_html(dto.text.as_deref().unwrap_or("")),
            "Safe & sound"
        );
        assert_eq!(dto.text.as_deref(), Some("<p>Safe &amp; sound</p>"));
    }

    #[test]
    fn mod_detail_fixture_accepts_null_description() {
        let body: Envelope = serde_json::from_str(
            r#"{"statuscode":"200","mod":{"modid":12,"name":"Fixture","text":null}}"#,
        )
        .expect("fixture parses");

        assert_eq!(body.r#mod.expect("detail exists").text, None);
    }

    #[test]
    fn search_fixture_accepts_negative_large_tag_ids() {
        let body =
            r#"{"statuscode":"200","gameversions":[{"tagid":-281569466515455,"name":"1.22.7"}]}"#;
        let parsed: Envelope = serde_json::from_str(body).expect("fixture parses");
        assert_eq!(parsed.gameversions[0].tagid, -281569466515455);
    }

    #[test]
    fn untrusted_download_hosts_are_rejected() {
        let base = Url::parse("https://mods.vintagestory.at/api/").expect("base url");
        assert!(!permitted(
            &Url::parse("https://127.0.0.1/download.zip").expect("url"),
            &base
        ));
        assert!(!permitted(
            &Url::parse("http://mods.vintagestory.at/download.zip").expect("url"),
            &base
        ));
        assert!(permitted(
            &Url::parse("https://moddbcdn.vintagestory.at/file.zip").expect("url"),
            &base
        ));
    }

    #[test]
    fn selects_stable_exact_release_and_never_guesses_prefix() {
        let release = |id, version: &str, tags: Vec<&str>| Release {
            release_id: id,
            mod_id: "example".into(),
            version: version.into(),
            file_name: "a.zip".into(),
            compatible_game_versions: tags.into_iter().map(str::to_owned).collect(),
            download_url: String::new(),
        };
        assert_eq!(
            choose_release(
                &[
                    release(1, "2.0.0-rc.1", vec!["1.22.7"]),
                    release(2, "1.5.0", vec!["1.22.0"]),
                    release(3, "1.4.0", vec!["1.22.7"])
                ],
                "1.22.7"
            )
            .map(|r| r.release_id),
            Some(3)
        );
    }

    #[test]
    fn client_only_mods_are_excluded_case_insensitively() {
        assert!(is_client_only("client"));
        assert!(is_client_only(" CLIENT "));
        assert!(!is_client_only("both"));
        assert!(!is_client_only("server"));
    }

    #[test]
    fn search_ranks_prefix_matches_before_recent_description_matches() {
        let item = |name: &str, downloads, summary: &str| SearchMod {
            modid: 1,
            name: name.into(),
            downloads,
            summary: summary.into(),
            logo: None,
            side: "both".into(),
        };
        let mut items = vec![
            item("New release", 999, "Better world"),
            item("EvenBetter", 999, ""),
            item("Better Bags", 10, ""),
            item("BetterRuins", 1_000_000, ""),
            item("Better", 1, ""),
        ];
        rank_search_results(&mut items, "better");
        assert_eq!(
            items
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>(),
            [
                "Better",
                "BetterRuins",
                "Better Bags",
                "EvenBetter",
                "New release"
            ]
        );
    }

    #[test]
    fn image_format_is_detected_by_magic_not_filename() {
        assert_eq!(image_extension(b"\x89PNG\r\n\x1a\npayload"), Some("png"));
        assert_eq!(image_extension(b"<svg xmlns='x'/>"), None);
        assert_eq!(image_extension(b"GIF89apayload"), Some("gif"));
    }
}
