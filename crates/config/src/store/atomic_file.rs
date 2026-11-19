//! Durable, atomic file primitives for the configuration store.
//!
//! Writes go through a temp file in the destination directory, fsync,
//! then rename over the destination: a failed write leaves the
//! destination untouched, and temp files are cleaned up best-effort.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::ConfigError;

/// Counter distinguishing temp files of concurrent writers within this
/// process. Cross-process uniqueness comes from the pid.
static TMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Read a file as UTF-8, mapping failures onto [`ConfigError`].
pub(super) fn fs_read(path: &Path) -> Result<String, ConfigError> {
    std::fs::read_to_string(path).map_err(ConfigError::Io)
}

/// Write bytes durably and atomically: temp file in the destination
/// directory, fsync, rename over the destination. A failed write leaves
/// the destination untouched; temp files are cleaned up best-effort.
pub(super) fn write_atomic(path: &Path, contents: &str) -> Result<(), ConfigError> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
    if let Some(parent) = parent {
        std::fs::create_dir_all(parent).map_err(ConfigError::Io)?;
    }
    let tmp = path.with_file_name(format!(
        ".{}.tmp-{}-{}",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("config"),
        std::process::id(),
        TMP_SEQUENCE.fetch_add(1, Ordering::Relaxed),
    ));
    let write = || -> Result<(), ConfigError> {
        let file = std::fs::File::create(&tmp).map_err(ConfigError::Io)?;
        {
            use std::io::Write;
            let mut file = file;
            file.write_all(contents.as_bytes())
                .map_err(ConfigError::Io)?;
            file.sync_all().map_err(ConfigError::Io)?;
        }
        std::fs::rename(&tmp, path).map_err(ConfigError::Io)?;
        // Best effort: fsyncing the directory makes the rename itself
        // durable on most filesystems, but a failure there must not fail
        // the (already successful) config write.
        if let Some(parent) = parent {
            let _ = std::fs::File::open(parent).and_then(|dir| dir.sync_all());
        }
        Ok(())
    };
    match write() {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = std::fs::remove_file(&tmp);
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tmp_dir;
    use super::write_atomic;

    /// `write_atomic` creates missing parent directories, replaces
    /// contents in place and leaves no temp files behind.
    #[test]
    fn write_creates_parents_and_replaces_contents() {
        let dir = tmp_dir("atomic-write");
        let path = dir.join("nested").join("cfg.toml");

        write_atomic(&path, "first").expect("first write");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first");

        write_atomic(&path, "second").expect("second write");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");

        let tmp_leftovers = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|entry| {
                let name = entry.unwrap().file_name();
                name.to_str().map(String::from)
            })
            .filter(|name| name.contains(".tmp-"))
            .collect::<Vec<_>>();
        assert!(
            tmp_leftovers.is_empty(),
            "temp files leaked: {tmp_leftovers:?}"
        );

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
