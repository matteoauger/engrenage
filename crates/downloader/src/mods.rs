//! Isolated V1 ModDB adapter. All browser requests use normalized data from here.
use std::{
    collections::HashMap,
    net::IpAddr,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use futures_util::StreamExt;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::RwLock;

const MAX_JSON: usize = 4 * 1024 * 1024;
const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;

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
    summary: String,
    #[serde(default)]
    logo: Option<String>,
    #[serde(default)]
    side: String,
}

#[derive(Debug, Clone, Deserialize)]
struct DetailMod {
    modid: i64,
    name: String,
    #[serde(default)]
    text: String,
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub release_id: i64,
    pub mod_id: String,
    pub version: String,
    pub file_name: String,
    pub compatible_game_versions: Vec<String>,
    #[serde(skip_serializing)]
    pub download_url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDetail {
    pub mod_db_id: i64,
    pub name: String,
    pub description: String,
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

#[derive(Clone)]
pub struct ModDb {
    client: Client,
    base: Url,
    tags: Arc<RwLock<TagCache>>,
}

type TagCache = Option<(Instant, HashMap<String, i64>)>;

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
        })
    }

    async fn get(&self, url: Url) -> Result<Envelope, ModDbError> {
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
            if bytes.len() + chunk.len() > MAX_JSON {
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
            name: mod_.name,
            description: strip_html(&mod_.text),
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
    ) -> Result<(bool, Vec<CatalogItem>), ModDbError> {
        let Some(tag) = self.tag(version).await? else {
            return Ok((false, Vec::new()));
        };
        let mut url = self
            .base
            .join("mods")
            .map_err(|e| ModDbError::Invalid(e.to_string()))?;
        {
            let mut params = url.query_pairs_mut();
            params.append_pair("text", query);
            params.append_pair("orderby", "lastreleased");
            if compatible_only {
                params.append_pair("gv", &tag.to_string());
            }
        }
        let listing = self.get(url).await?;
        // Bound concurrency and response size even if upstream does not paginate.
        let results = futures_util::future::join_all(listing.mods.into_iter().take(24).map(
            |item| async move {
                let detail = self.detail(item.modid).await?;
                Ok::<_, ModDbError>((item, detail))
            },
        ))
        .await;
        let mut items = Vec::new();
        for result in results {
            let (item, detail) = result?;
            if is_client_only(&item.side) || is_client_only(&detail.side) {
                continue;
            }
            let selected_release = choose_release(&detail.releases, version);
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
        Ok((true, items))
    }

    pub async fn download(
        &self,
        release: &Release,
        path: &Path,
        progress: impl Fn(u64) + Send,
    ) -> Result<(u64, String), ModDbError> {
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
        .max_by(|a, b| {
            let a_version = semver::Version::parse(&a.version);
            let b_version = semver::Version::parse(&b.version);
            a_version
                .ok()
                .cmp(&b_version.ok())
                .then(a.release_id.cmp(&b.release_id))
        })
        .cloned()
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
        r#"{"statuscode":"200","mod":{"modid":12,"name":"Fixture","text":"<p>Safe &amp; sound</p>","side":"both","releases":[{"releaseid":44,"mainfile":"https://mods.vintagestory.at/download/7/Fixture.zip","filename":"Fixture.zip","modidstr":"fixture","modversion":"1.0.0","tags":["1.22.7"]}]}}"#
    }

    #[test]
    fn mod_detail_fixture_keeps_exact_release_identity_and_tags() {
        let body: Envelope = serde_json::from_str(response()).expect("fixture parses");
        let dto = body.r#mod.expect("detail exists");
        let release = &dto.releases[0];
        assert_eq!(dto.modid, 12);
        assert_eq!(release.modidstr, "fixture");
        assert_eq!(release.tags, ["1.22.7"]);
        assert_eq!(strip_html(&dto.text), "Safe & sound");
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
}
