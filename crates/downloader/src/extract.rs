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

use anyhow::{Context, Result, bail};

/// Resource limits for one extraction. Private for now: the public
/// [`extract_tar_gz`] always applies [`DEFAULT_LIMITS`]; injection
/// exists so tests can exercise the limits with small archives.
#[derive(Debug, Clone, Copy)]
struct Limits {
    max_entries: u64,
    max_bytes: u64,
}

/// Upper bound on unpacked entries. Orders of magnitude above a server
/// tarball (~10k entries); exists to stop a hostile or corrupt archive
/// from spinning the extraction loop indefinitely.
const MAX_ENTRIES: u64 = 100_000;
/// Upper bound on total unpacked bytes. A Vintage Story server tree is
/// a few hundred MiB; this generous cap only catches runaway extraction
/// (e.g. a gzip bomb) before it fills the disk.
const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

const DEFAULT_LIMITS: Limits = Limits {
    max_entries: MAX_ENTRIES,
    max_bytes: MAX_BYTES,
};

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
    tokio::task::spawn_blocking(move || extract_blocking(&archive, &dest, DEFAULT_LIMITS))
        .await
        .context("extraction worker panicked")?
}

fn extract_blocking(archive: &Path, dest: &Path, limits: Limits) -> Result<ExtractedArchive> {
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

    let result = extract_into(archive, dest, &temp, limits);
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

fn extract_into(
    archive: &Path,
    dest: &Path,
    temp: &Path,
    limits: Limits,
) -> Result<ExtractedArchive> {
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
            if entries > limits.max_entries {
                bail!(
                    "archive exceeds the {}-entry extraction limit",
                    limits.max_entries
                );
            }
            if bytes > limits.max_bytes {
                bail!(
                    "archive exceeds the {}-byte extraction limit",
                    limits.max_bytes
                );
            }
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
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn unique_suffix_varies() {
        assert_ne!(unique_suffix(), 0);
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "engrenage-extract-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Build a gzipped tar with the named entries and their byte sizes.
    fn build_archive(dir: &Path, entries: &[(&str, usize)]) -> std::path::PathBuf {
        let path = dir.join("test.tar.gz");
        let file = std::fs::File::create(&path).unwrap();
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::none());
        let mut builder = tar::Builder::new(encoder);
        for (name, size) in entries {
            let data = vec![0u8; *size];
            let mut header = tar::Header::new_gnu();
            header.set_size(*size as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, name, data.as_slice())
                .unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap();
        path
    }

    #[test]
    fn extraction_within_limits_succeeds() {
        let dir = temp_dir("within");
        let archive = build_archive(&dir, &[("a.txt", 10), ("b.txt", 20)]);
        let dest = dir.join("dest");
        let limits = Limits {
            max_entries: 5,
            max_bytes: 100,
        };
        let result = extract_blocking(&archive, &dest, limits).unwrap();
        assert_eq!(
            result,
            ExtractedArchive {
                entries: 2,
                bytes: 30
            }
        );
        assert!(dest.join("a.txt").exists());
    }

    #[test]
    fn entry_limit_aborts_extraction() {
        let dir = temp_dir("entries");
        let archive = build_archive(&dir, &[("a", 0), ("b", 0), ("c", 0), ("d", 0), ("e", 0)]);
        let dest = dir.join("dest");
        let limits = Limits {
            max_entries: 2,
            max_bytes: u64::MAX,
        };
        let err = extract_blocking(&archive, &dest, limits).unwrap_err();
        assert!(err.to_string().contains("2-entry"), "{err:#}");
        // No partial install is left behind.
        assert!(!dest.exists());
    }

    #[test]
    fn byte_limit_aborts_extraction() {
        let dir = temp_dir("bytes");
        let archive = build_archive(&dir, &[("a", 1000), ("b", 1000), ("c", 1000)]);
        let dest = dir.join("dest");
        let limits = Limits {
            max_entries: u64::MAX,
            max_bytes: 2500,
        };
        let err = extract_blocking(&archive, &dest, limits).unwrap_err();
        assert!(err.to_string().contains("2500-byte"), "{err:#}");
        assert!(!dest.exists());
    }
}
