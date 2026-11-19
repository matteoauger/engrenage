//! The on-disk configuration store.
//!
//! TOML is the single source of truth for server settings (Nextcloud
//! `config.php` model): the manager *rewrites* the file, the file *is* the
//! state. Two backing modes exist:
//!
//! - file-backed (`load`): reads, edits and persistence against one path.
//!   A missing file is created from defaults. Every `edit` re-reads the
//!   file fresh (so hand-edits between boots are picked up), applies the
//!   change, validates the result and only then writes it back atomically
//!   (temp file + fsync + rename) with comments and formatting preserved.
//! - memory-only (`from_config`): tests and in-process use; `edit` swaps
//!   the in-memory config and touches no file.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{PoisonError, RwLock};

use serde::Serialize;

use crate::Config;
use crate::error::ConfigError;

/// Default config filename resolved relative to the current directory.
const DEFAULT_FILE: &str = "engrenage.toml";

/// Counter distinguishing temp files of concurrent writers within this
/// process. Cross-process uniqueness comes from the pid.
static TMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// In-memory truth for the TOML configuration file.
///
/// Cheap to share in app state. Reads clone the parsed config (infallible,
/// disk untouched); writes are the single serialized mutation path.
pub struct ConfigStore {
    /// Backing file, `None` for memory-only stores.
    path: Option<PathBuf>,
    inner: RwLock<Config>,
}

impl ConfigStore {
    /// Load the configuration from disk, fail-fast on errors.
    ///
    /// An explicit path wins; `None` resolves `./engrenage.toml` relative
    /// to the current directory. A missing file is **created from
    /// defaults** before loading (including its parent directories).
    pub fn load(path: Option<&Path>) -> Result<Self, ConfigError> {
        let path = match path {
            Some(path) => path.to_path_buf(),
            _ => PathBuf::from(DEFAULT_FILE),
        };
        match fs_read(&path) {
            Ok(raw) => {
                let config = Config::parse(&raw)?;
                Ok(Self {
                    path: Some(path),
                    inner: RwLock::new(config),
                })
            }
            // Missing file: materialize a fresh one from defaults.
            Err(ConfigError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => {
                let config = Config::default();
                write_atomic(
                    &path,
                    &toml::to_string_pretty(&config).map_err(|e| {
                        ConfigError::Serialize(format!("serializing default config: {e}"))
                    })?,
                )?;
                Ok(Self {
                    path: Some(path),
                    inner: RwLock::new(config),
                })
            }
            Err(err) => Err(err),
        }
    }

    /// A memory-only store: `edit` swaps the config without touching any
    /// file. Used by tests and in-process construction.
    pub fn from_config(config: Config) -> Self {
        Self {
            path: None,
            inner: RwLock::new(config),
        }
    }

    /// The backing file path, `None` for memory-only stores.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Clone the current config from memory. Infallible, disk untouched.
    ///
    /// A poisoned lock is recovered rather than failed: the stored value is
    /// a plain `Config` that a `clone` cannot have partially corrupted, so
    /// the last stored state is always sound to hand out.
    pub fn get(&self) -> Config {
        self.inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Swap the in-memory config without writing the file. Validates the
    /// new value first. Only for overrides that must not persist (CLI
    /// `--listen`).
    pub fn set(&self, config: Config) -> Result<(), ConfigError> {
        config.validate()?;
        let mut guard = self.inner.write().map_err(|_| ConfigError::Lock)?;
        *guard = config;
        Ok(())
    }

    /// Set a single dotted TOML key (`"server.autostart_gameserver"`) to a
    /// serializable value and persist it. The value must be scalar or a
    /// homogeneous array — not a table.
    ///
    /// The file is re-read fresh, the key updated in the parsed document
    /// (user comments and formatting survive), and the resulting config is
    /// re-parsed and validated *before* anything is written. Any failure
    /// leaves both the file and the in-memory config untouched. Returns
    /// the new config.
    ///
    /// Runtime-constant settings ([`Self::guard_runtime_constants`]) are
    /// re-adopted like any other value, but a change to one of them — from
    /// this call or from a hand-edited file — fails the edit: the running
    /// manager keeps its boot-time value until it is restarted.
    ///
    /// Because the file is the source of truth, in-memory overrides set
    /// through [`ConfigStore::set`] (CLI `--listen`) are not preserved:
    /// every edit re-adopts the file's values for everything else.
    pub fn edit<T: Serialize>(&self, key: &str, value: T) -> Result<Config, ConfigError> {
        let value = toml_edit_item(&value)?;
        let key = key.strip_prefix('.').unwrap_or(key);
        if key.is_empty() || key.split('.').any(|segment| segment.is_empty()) {
            return Err(ConfigError::Parse(format!("invalid config key '{key}'")));
        }

        let mut guard = self.inner.write().map_err(|_| ConfigError::Lock)?;
        let raw = self.raw_document(&guard)?;
        let mut doc = raw
            .parse::<toml_edit::DocumentMut>()
            .map_err(|e| ConfigError::Parse(e.to_string()))?;

        let segments: Vec<&str> = key.split('.').collect();
        // `key` was checked non-empty above, so the split always yields a
        // leaf; the guard keeps the store panic-free by convention.
        let Some(leaf) = segments.last().copied() else {
            return Err(ConfigError::Parse(format!("invalid config key '{key}'")));
        };
        let mut table: &mut dyn toml_edit::TableLike = doc.as_table_mut();
        for segment in &segments[..segments.len() - 1] {
            if table.get(segment).is_none() {
                table.insert(segment, toml_edit::Item::Table(toml_edit::Table::new()));
            }
            table = table
                .get_mut(segment)
                .and_then(|item| item.as_table_like_mut())
                .ok_or_else(|| {
                    ConfigError::Parse(format!("config key '{key}' traverses a non-table value"))
                })?;
        }
        table.insert(leaf, value);

        let rendered = doc.to_string();
        let updated = Config::parse(&rendered)?;
        Self::guard_runtime_constants(&guard, &updated)?;
        if let Some(path) = &self.path {
            write_atomic(path, &rendered)?;
        }
        *guard = updated.clone();
        Ok(updated)
    }

    /// Reject edits that would move a runtime-constant setting.
    ///
    /// The file is the source of truth, so every `edit` re-adopts all
    /// values from disk — including hand edits made while the manager
    /// runs. Runtime-constant settings are consumed once at startup (the
    /// SQLite connection, directory layout, listening socket) and are
    /// derived from or opened against values read at that point: silently
    /// re-adopting a changed value would split the running process from
    /// the state it built. Any edit whose resulting config differs from
    /// the running one in one of these settings — a direct edit of the
    /// key, or an unrelated edit picking up a hand-edited file — is
    /// rejected before anything is written; the change applies after a
    /// restart. New constants join the checks below in one place.
    fn guard_runtime_constants(current: &Config, updated: &Config) -> Result<(), ConfigError> {
        if current.data_dir != updated.data_dir {
            return Err(ConfigError::Validate(format!(
                "data_dir is runtime-constant (manager runs with '{}'); changing it requires a restart",
                current.data_dir.display()
            )));
        }
        Ok(())
    }

    /// The raw text of the backing file, or the current config serialized
    /// when the file is absent (deleted since boot): edits keep working
    /// and the next write recreates the file.
    fn raw_document(&self, current: &Config) -> Result<String, ConfigError> {
        let Some(path) = &self.path else {
            return toml::to_string_pretty(current)
                .map_err(|e| ConfigError::Serialize(e.to_string()));
        };
        match fs_read(path) {
            Ok(raw) => Ok(raw),
            Err(ConfigError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => {
                toml::to_string_pretty(current).map_err(|e| ConfigError::Serialize(e.to_string()))
            }
            Err(err) => Err(err),
        }
    }
}

/// Read a file as UTF-8, mapping failures onto [`ConfigError`].
fn fs_read(path: &Path) -> Result<String, ConfigError> {
    std::fs::read_to_string(path).map_err(ConfigError::Io)
}

/// Write bytes durably and atomically: temp file in the destination
/// directory, fsync, rename over the destination. A failed write leaves
/// the destination untouched; temp files are cleaned up best-effort.
fn write_atomic(path: &Path, contents: &str) -> Result<(), ConfigError> {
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

/// Convert a serializable value into a `toml_edit` item, keeping the key
/// update comment-preserving by construction (we never re-serialize the
/// whole document). Tables are rejected explicitly: a table has no bare
/// single-key rendering, and its `to_string()` would only fail later with
/// a confusing parse error.
fn toml_edit_item<T: Serialize>(value: &T) -> Result<toml_edit::Item, ConfigError> {
    let value = render_as_value(value)?;
    if matches!(value, toml::Value::Table(_)) {
        return Err(ConfigError::Serialize(
            "setting values must be scalar or an array of scalars, not a table".to_owned(),
        ));
    }
    value
        .to_string()
        .parse::<toml_edit::Item>()
        .map_err(|e| ConfigError::Serialize(e.to_string()))
}

/// Wrap the value so `toml::to_string` emits a bare value (strings,
/// numbers, booleans and homogeneous arrays) rather than a table.
fn render_as_value<T: Serialize>(value: &T) -> Result<toml::Value, ConfigError> {
    toml::Value::try_from(value).map_err(|e| ConfigError::Serialize(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    fn tmp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "engrenage-config-test-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn load_missing_file_creates_defaults() {
        let dir = tmp_dir("defaults");
        let path = dir.join("engrenage.toml");

        let store = ConfigStore::load(Some(&path)).expect("must create and load");
        assert_eq!(store.get(), Config::default());
        assert_eq!(store.path(), Some(path.as_path()));

        let on_disk = std::fs::read_to_string(&path).expect("file must exist");
        assert_eq!(
            Config::parse(&on_disk).expect("created file must parse"),
            store.get()
        );
        assert!(on_disk.contains("autostart_gameserver = false"));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn load_reads_existing_file() {
        let dir = tmp_dir("existing");
        let path = dir.join("engrenage.toml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            &path,
            "[server]\nport = 43000\nautostart_gameserver = true\n",
        )
        .expect("writing fixture");

        let store = ConfigStore::load(Some(&path)).expect("must load");
        assert_eq!(store.get().server.port, 43000);
        assert!(store.get().server.autostart_gameserver);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn load_rejects_broken_file() {
        let dir = tmp_dir("broken");
        let path = dir.join("engrenage.toml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "listen_addr = 12").expect("writing fixture");

        assert!(matches!(
            ConfigStore::load(Some(&path)),
            Err(ConfigError::Parse(_))
        ));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn edit_updates_key_and_preserves_comments() {
        let dir = tmp_dir("comments");
        let path = dir.join("engrenage.toml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            &path,
            "# the manager listens here\nlisten_addr = \"127.0.0.1:8080\"\n\n[server]\n# keep me\nport = 43000\n",
        )
        .expect("writing fixture");

        let store = ConfigStore::load(Some(&path)).expect("must load");
        let updated = store
            .edit("server.autostart_gameserver", true)
            .expect("edit must succeed");

        assert!(updated.server.autostart_gameserver);
        assert_eq!(updated.server.port, 43000);

        let on_disk = std::fs::read_to_string(&path).expect("file must exist");
        assert!(on_disk.contains("# the manager listens here"));
        assert!(on_disk.contains("# keep me"));
        assert!(on_disk.contains("autostart_gameserver = true"));
        assert!(store.get().server.autostart_gameserver);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn edit_rejects_invalid_result_and_leaves_everything_untouched() {
        let dir = tmp_dir("invalid");
        let path = dir.join("engrenage.toml");
        std::fs::create_dir_all(&dir).unwrap();
        let original = "listen_addr = \"127.0.0.1:8080\"\n";
        std::fs::write(&path, original).expect("writing fixture");

        let store = ConfigStore::load(Some(&path)).expect("must load");
        let before = store.get();
        let err = store
            .edit("server.port", 0u16)
            .expect_err("port 0 is invalid");
        assert!(matches!(err, ConfigError::Validate(_)));
        assert_eq!(store.get(), before);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn edit_on_hand_edited_file_picks_up_external_changes() {
        let dir = tmp_dir("external");
        let path = dir.join("engrenage.toml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "[server]\nport = 43000\n").expect("writing fixture");
        let store = ConfigStore::load(Some(&path)).expect("must load");

        // Simulate a hand edit between load and edit().
        std::fs::write(&path, "[server]\nport = 43500\n").expect("hand edit");
        let updated = store
            .edit("server.autostart_gameserver", true)
            .expect("edit must succeed");
        assert_eq!(updated.server.port, 43500);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn edit_recreates_a_deleted_file_from_memory() {
        let dir = tmp_dir("deleted");
        let path = dir.join("engrenage.toml");
        std::fs::create_dir_all(&dir).unwrap();
        let store = ConfigStore::load(Some(&path)).expect("must load");
        std::fs::remove_file(&path).expect("deleting file");

        let updated = store
            .edit("server.autostart_gameserver", true)
            .expect("edit");
        assert!(updated.server.autostart_gameserver);
        assert!(path.exists(), "file must be recreated");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn memory_only_store_never_touches_disk() {
        let store = ConfigStore::from_config(Config::default());
        assert_eq!(store.path(), None);

        let updated = store
            .edit("server.autostart_gameserver", true)
            .expect("memory edit");
        assert!(updated.server.autostart_gameserver);
        assert!(store.get().server.autostart_gameserver);
    }

    #[test]
    fn set_swaps_memory_without_disk() {
        let dir = tmp_dir("set");
        let path = dir.join("engrenage.toml");
        let store = ConfigStore::load(Some(&path)).expect("must load");
        let mut config = store.get();
        config.override_listen_addr("0.0.0.0:9999".to_owned());
        store.set(config).expect("set must validate and swap");

        assert_eq!(store.get().listen_addr, "0.0.0.0:9999");
        let on_disk = std::fs::read_to_string(&path).expect("file must exist");
        assert!(
            on_disk.contains("127.0.0.1:8080"),
            "disk keeps the loaded value"
        );
        assert!(!on_disk.contains("0.0.0.0:9999"));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn concurrent_edits_serialize_and_both_land() {
        let dir = tmp_dir("concurrent");
        let path = dir.join("engrenage.toml");
        let store = std::sync::Arc::new(ConfigStore::load(Some(&path)).expect("must load"));
        let barrier = std::sync::Arc::new(Barrier::new(2));

        let store_a = Arc::clone(&store);
        let store_b = Arc::clone(&store);
        let barrier_a = Arc::clone(&barrier);
        let barrier_b = Arc::clone(&barrier);
        let edit_a = std::thread::spawn(move || {
            barrier_a.wait();
            store_a.edit("server.port", 43000u16)
        });
        let edit_b = std::thread::spawn(move || {
            barrier_b.wait();
            store_b.edit("server.stop_timeout_secs", 7u64)
        });
        edit_a.join().unwrap().expect("edit must succeed");
        edit_b.join().unwrap().expect("edit must succeed");

        let config = store.get();
        assert_eq!(config.server.port, 43000);
        assert_eq!(config.server.stop_timeout_secs, 7);
        let on_disk = std::fs::read_to_string(&path).expect("file must exist");
        let parsed = Config::parse(&on_disk).expect("file must stay valid");
        assert_eq!(parsed.server.port, 43000);
        assert_eq!(parsed.server.stop_timeout_secs, 7);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn edit_rejects_malformed_key() {
        let store = ConfigStore::from_config(Config::default());
        assert!(matches!(store.edit("", true), Err(ConfigError::Parse(_))));
        assert!(matches!(
            store.edit("server..autostart_gameserver", true),
            Err(ConfigError::Parse(_))
        ));
    }

    /// `data_dir` is runtime-constant: a direct edit is rejected and
    /// leaves the file and memory untouched.
    #[test]
    fn edit_rejects_data_dir_change() {
        let dir = tmp_dir("data-dir-change");
        let path = dir.join("engrenage.toml");
        std::fs::create_dir_all(&dir).unwrap();
        let original = "data_dir = \"./data\"\n";
        std::fs::write(&path, original).expect("writing fixture");

        let store = ConfigStore::load(Some(&path)).expect("must load");
        let before = store.get();
        let err = store
            .edit("data_dir", "./other")
            .expect_err("data_dir is runtime-constant");
        assert!(matches!(err, ConfigError::Validate(_)));
        assert_eq!(store.get(), before);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A hand edit of `data_dir` in the backing file must not be silently
    /// re-adopted by an unrelated edit: the running manager keeps its
    /// boot-time value until it is restarted.
    #[test]
    fn edit_rejects_hand_edited_data_dir() {
        let dir = tmp_dir("data-dir-hand-edit");
        let path = dir.join("engrenage.toml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "data_dir = \"./data\"\n[server]\nport = 43000\n")
            .expect("writing fixture");
        let store = ConfigStore::load(Some(&path)).expect("must load");

        // Hand edit between load and edit(): only data_dir changed on disk.
        std::fs::write(
            &path,
            "data_dir = \"/srv/elsewhere\"\n[server]\nport = 43500\n",
        )
        .expect("hand edit");

        let before = store.get();
        let err = store
            .edit("server.port", 43600u16)
            .expect_err("hand-edited data_dir must not be re-adopted");
        assert!(matches!(err, ConfigError::Validate(_)));
        assert_eq!(store.get(), before);

        // The hand-edited file is left untouched.
        let on_disk = std::fs::read_to_string(&path).expect("file must exist");
        assert!(on_disk.contains("/srv/elsewhere"));
        assert!(on_disk.contains("port = 43500"));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Re-editing the identical runtime-constant value is a no-op edit.
    #[test]
    fn edit_accepts_data_dir_noop() {
        let dir = tmp_dir("data-dir-noop");
        let path = dir.join("engrenage.toml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "data_dir = \"./data\"\n").expect("writing fixture");

        let store = ConfigStore::load(Some(&path)).expect("must load");
        store
            .edit("data_dir", "./data")
            .expect("same value must be accepted");
        assert_eq!(store.get().data_dir, PathBuf::from("./data"));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `server = { port = 43000 }` is valid TOML; edits must reach inside
    /// inline tables, not only `[server]`-style tables.
    #[test]
    fn edit_works_with_inline_table_section() {
        let dir = tmp_dir("inline-table");
        let path = dir.join("engrenage.toml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "server = { port = 43000 }\n").expect("writing fixture");

        let store = ConfigStore::load(Some(&path)).expect("must load");
        let updated = store
            .edit("server.autostart_gameserver", true)
            .expect("edit must succeed");
        assert!(updated.server.autostart_gameserver);
        assert_eq!(updated.server.port, 43000);

        let on_disk = std::fs::read_to_string(&path).expect("file must exist");
        let parsed = Config::parse(&on_disk).expect("file must stay valid");
        assert!(parsed.server.autostart_gameserver);
        assert_eq!(parsed.server.port, 43000);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn edit_rejects_table_values() {
        let store = ConfigStore::from_config(Config::default());
        let result = store.edit(
            "server.autostart_gameserver",
            std::collections::BTreeMap::<String, u8>::new(),
        );
        assert!(matches!(result, Err(ConfigError::Serialize(_))));
        assert_eq!(store.get(), Config::default());
    }
}
