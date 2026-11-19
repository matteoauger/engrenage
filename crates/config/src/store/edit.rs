//! Applying dotted-key edits to a parsed TOML document.
//!
//! Pure document mechanics, no store knowledge: an [`Edit`] is a pending
//! key/value change, and the module's functions turn serializable values
//! into `toml_edit` items and insert them into a `DocumentMut`, keeping
//! user comments and formatting by construction (the document is never
//! re-serialized wholesale).

use serde::Serialize;

use crate::error::ConfigError;

/// One pending edit for [`crate::store::ConfigStore::edit_many`]: a
/// dotted TOML key and a serializable value (scalar or homogeneous array
/// — not a table).
pub struct Edit {
    pub(super) key: String,
    pub(super) value: toml_edit::Item,
}

impl Edit {
    /// Build an edit. Serialization happens eagerly, so a value that
    /// cannot render as TOML fails here — before any store state is
    /// touched.
    pub fn new<T: Serialize>(key: impl Into<String>, value: T) -> Result<Self, ConfigError> {
        let value = toml_edit_item(&value)?;
        Ok(Self {
            key: key.into(),
            value,
        })
    }
}

/// Normalize a dotted config key: strip a leading dot and reject empty
/// keys or empty segments (`"server..port"`, `""`).
pub(super) fn normalize_key(key: &str) -> Result<String, ConfigError> {
    let key = key.strip_prefix('.').unwrap_or(key);
    if key.is_empty() || key.split('.').any(|segment| segment.is_empty()) {
        return Err(ConfigError::Parse(format!("invalid config key '{key}'")));
    }
    Ok(key.to_owned())
}

/// Insert `value` at the dotted `key` inside `doc`, creating intermediate
/// tables. `key` must already be normalized. Fails when the path
/// traverses a non-table value; a failure may leave `doc` half-updated,
/// which is safe because callers only ever render a fully successful doc.
pub(super) fn insert_key(
    doc: &mut toml_edit::DocumentMut,
    key: &str,
    value: toml_edit::Item,
) -> Result<(), ConfigError> {
    let segments: Vec<&str> = key.split('.').collect();
    // `key` was checked non-empty by `normalize_key`, so the split always
    // yields a leaf; the guard keeps the store panic-free by convention.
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
    Ok(())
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
    use super::super::tmp_dir;
    use super::super::{ConfigStore, Edit};
    use crate::{Config, ConfigError};

    #[test]
    fn edit_rejects_malformed_key() {
        let store = ConfigStore::from_config(Config::default());
        assert!(matches!(store.edit("", true), Err(ConfigError::Parse(_))));
        assert!(matches!(
            store.edit("server..autostart_gameserver", true),
            Err(ConfigError::Parse(_))
        ));
    }

    /// An invalid key inside a batch fails the whole batch before the
    /// store is touched.
    #[test]
    fn edit_many_rejects_malformed_key() {
        let store = ConfigStore::from_config(Config::default());
        assert!(matches!(
            store.edit_many(vec![
                Edit::new("server.autostart_gameserver", true).expect("serializable edit"),
                Edit::new("server..port", 43000u16).expect("serializable edit"),
            ]),
            Err(ConfigError::Parse(_))
        ));
        assert_eq!(store.get(), Config::default());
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
