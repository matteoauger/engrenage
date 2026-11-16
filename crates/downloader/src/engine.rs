//! Generic upstream file download: HTTP fetch, streaming with SHA-256
//! recording, atomic file placement. No domain knowledge — the `server`
//! (and later `mods`) modules derive URLs and filenames and call into
//! this engine.
//!
//! Checksums are recorded, never enforced: upstreams are served over
//! HTTPS and publish no checksums, so a recorded hash is change-detection
//! metadata, not authenticity proof.

use std::path::Path;

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

/// A completed engine download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadedFile {
    /// Final file path.
    pub path: std::path::PathBuf,
    pub bytes: u64,
    pub sha256: String,
}

/// Download `url` into the file `dest`, streaming and hashing on the way.
/// The URL is verified to exist first (HEAD probe). Writes to a `.part`
/// file and renames atomically on success, so an interrupted download
/// never leaves a complete-looking file behind.
///
/// `progress` receives `(bytes_read_so_far, Some(total))` per chunk and
/// `(bytes, None)` if the server did not declare a content length.
pub async fn download(
    client: &reqwest::Client,
    url: &reqwest::Url,
    dest: &Path,
    progress: impl Fn(u64, Option<u64>) + Send + Sync + 'static,
) -> Result<DownloadedFile> {
    // Cheap existence check before pulling a large file
    match client.head(url.clone()).send().await {
        Ok(head) => {
            let status = head.status();
            // Transient upstream trouble (5xx, throttling) should not
            // abort the download: fall through to GET and let its own
            // status reporting decide.
            let transient =
                status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS;
            if !status.is_success()
                && !transient
                && !matches!(
                    status,
                    reqwest::StatusCode::FORBIDDEN
                        | reqwest::StatusCode::METHOD_NOT_ALLOWED
                        | reqwest::StatusCode::NOT_IMPLEMENTED
                )
            {
                anyhow::bail!("upstream has no file at {url} (HTTP {status})");
            }
            if !status.is_success() {
                tracing::debug!(status = %status, "HEAD probe rejected, trying GET anyway");
            }
        }
        Err(err) => {
            tracing::debug!(error = %err, "HEAD probe failed at transport level, trying GET anyway");
        }
    }

    let response = client
        .get(url.clone())
        .send()
        .await
        .with_context(|| format!("downloading {url}"))?
        .error_for_status()
        .context("download request failed")?;

    let total = response.content_length().filter(|&len| len > 0);
    // "name.tar.gz" → "name.tar.gz.part"; extension-less names get a plain
    // ".part" suffix.
    let part = match dest.extension() {
        Some(ext) => dest.with_extension(format!("{}.part", ext.to_string_lossy())),
        None => dest.with_extension("part"),
    };

    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .with_context(|| format!("creating download dir {}", parent.display()))?;
    }

    let mut file = tokio::fs::File::create(&part)
        .await
        .with_context(|| format!("creating {}", part.display()))?;

    let mut hasher = Sha256::new();
    let mut bytes: u64 = 0;

    use futures_util::StreamExt;
    let streamed = async {
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("reading download stream")?;
            hasher.update(&chunk);
            bytes += chunk.len() as u64;

            file.write_all(&chunk)
                .await
                .context("writing download to disk")?;

            progress(bytes, total);
        }
        Ok(())
    }
    .await;

    if let Err(err) = streamed {
        // A failed download must not leave a stray .part file behind:
        // nothing would ever clean it up (the row stays `failed`, and
        // housekeeping only knows the final filename).
        if let Err(remove_err) = tokio::fs::remove_file(&part).await
            && remove_err.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(
                path = %part.display(),
                error = %remove_err,
                "could not remove partial download file"
            );
        }
        return Err(err);
    }

    let sha256 = hex(&hasher.finalize());
    // Make the written bytes durable before the rename is journaled,
    // so a crash can never leave a truncated file behind a "done" DB
    // row (which would block re-download).
    file.sync_all()
        .await
        .context("flushing download before rename")?;
    tokio::fs::rename(&part, dest)
        .await
        .with_context(|| format!("renaming {} to {}", part.display(), dest.display()))?;

    tracing::info!(bytes, sha256, path = %dest.display(), "file downloaded");

    Ok(DownloadedFile {
        path: dest.to_path_buf(),
        bytes,
        sha256,
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_encodes_lowercase() {
        assert_eq!(hex(&[0x00, 0xff, 0x1a]), "00ff1a");
    }
}
