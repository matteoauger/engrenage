//! Generic tar.gz extraction into a destination directory, placed
//! atomically. No domain knowledge — the `server` (and later `mods`)
//! modules derive archive and destination paths and call into this
//! module, exactly like [`crate::engine`] handles downloads.
//!
//! Atomicity: the archive is extracted into a sibling temporary
//! directory and renamed onto the destination only after every entry
//! was extracted. A crash mid-extraction therefore never leaves a
//! complete-looking install behind; the temp directory is cleaned up on
//! any failure. Durability is not fsynced per-file (extraction handles
//! ~10k entries; the download engine's flush covers the tarball itself,
//! and the source of truth for a botched install is the tarball on
//! disk, which can always be re-extracted).

use std::path::Path;

use anyhow::{Context, Result};

/// A completed extraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractedArchive {
    /// Number of unpacked entries (files, directories, links).
    pub entries: u64,
    /// Sum of the unpacked file sizes in bytes — the size of the
    /// extracted tree without walking it again.
    pub bytes: u64,
}

/// Extract the gzipped tar at `archive` into the directory `dest_dir`,
/// replacing any existing directory there. Returns the number of
/// entries unpacked and their total byte size.
///
/// The extraction runs on the blocking thread pool and refuses path
/// traversal: `unpack_in` skips any entry whose path contains a `..`
/// component (or would otherwise escape `dest_dir`), so a hostile
/// archive cannot write outside the destination.
pub async fn extract_tar_gz(archive: &Path, dest_dir: &Path) -> Result<ExtractedArchive> {
    let archive = archive.to_owned();
    let dest = dest_dir.to_owned();
    tokio::task::spawn_blocking(move || extract_blocking(&archive, &dest))
        .await
        .context("extraction worker panicked")?
}

fn extract_blocking(archive: &Path, dest: &Path) -> Result<ExtractedArchive> {
    let parent = dest
        .parent()
        .context("extraction destination has no parent directory")?;
    let name = dest
        .file_name()
        .and_then(|name| name.to_str())
        .context("extraction destination is not a valid directory name")?;
    let temp = parent.join(format!(
        ".tmp-{name}-{}-{}",
        std::process::id(),
        unique_suffix()
    ));

    let result = extract_into(archive, dest, &temp);
    if result.is_err() {
        // The temp dir may not exist (e.g. open failure) — tolerate it.
        if let Err(err) = std::fs::remove_dir_all(&temp)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(
                path = %temp.display(),
                error = %err,
                "could not remove extraction temp dir"
            );
        }
    }
    result
}

fn extract_into(archive: &Path, dest: &Path, temp: &Path) -> Result<ExtractedArchive> {
    let file = std::fs::File::open(archive)
        .with_context(|| format!("opening archive {}", archive.display()))?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);

    std::fs::create_dir_all(temp)
        .with_context(|| format!("creating extraction temp dir {}", temp.display()))?;

    let mut entries: u64 = 0;
    let mut bytes: u64 = 0;
    for entry in tar
        .entries()
        .with_context(|| format!("reading tar entries from {}", archive.display()))?
    {
        let mut entry = entry.context("reading tar entry")?;
        let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        // `unpack_in` returns `Ok(false)` for skipped (traversal-risk)
        // entries; only actually unpacked entries count.
        if entry
            .unpack_in(temp)
            .with_context(|| format!("extracting entry {name}"))?
        {
            entries += 1;
            bytes += entry.size();
        }
    }

    // Swap into place: remove the previous install (if any) right before
    // the rename. The rename is a same-filesystem directory rename, so
    // the window without a destination directory is only the remove.
    if dest.exists() {
        std::fs::remove_dir_all(dest)
            .with_context(|| format!("removing previous install {}", dest.display()))?;
    }
    std::fs::rename(temp, dest)
        .with_context(|| format!("renaming {} to {}", temp.display(), dest.display()))?;

    tracing::debug!(
        entries,
        bytes,
        archive = %archive.display(),
        dest = %dest.display(),
        "archive extracted"
    );
    Ok(ExtractedArchive { entries, bytes })
}

/// Milliseconds of the monotonic-ish wall clock, as extra uniqueness for
/// the temp dir name alongside the pid.
fn unique_suffix() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_suffix_varies() {
        assert_ne!(unique_suffix(), 0);
    }
}
