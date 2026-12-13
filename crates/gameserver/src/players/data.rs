use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// A merged, read-only view of the Vintage Story player-data files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSnapshot {
    pub players: Vec<PlayerInfo>,
}

/// One player known through player data, whitelist, or ban records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerInfo {
    /// Stable Vintage Story player identifier.
    pub player_id: String,
    /// Most recently known name, falling back to the name in list records.
    pub name: Option<String>,
    pub role_code: Option<String>,
    /// Game-formatted timestamp; kept opaque because the observed format is
    /// locale-dependent rather than RFC 3339.
    pub first_joined: Option<String>,
    /// Game-formatted timestamp; kept opaque because the observed format is
    /// locale-dependent rather than RFC 3339.
    pub last_joined: Option<String>,
    /// Presence is populated by the separate console-event observer.
    pub online_status: OnlineStatus,
    /// Whether a whitelist record currently exists in the source file.
    pub whitelist_status: ListStatus,
    pub whitelist_entry: Option<ListEntry>,
    /// Whether a ban record currently exists in the source file.
    pub ban_status: ListStatus,
    pub ban_entry: Option<ListEntry>,
}

/// Presence is unknown until the live console-event observer is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OnlineStatus {
    Unknown,
    Online,
    Offline,
}

/// Presence or absence of a game-managed whitelist/ban record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ListStatus {
    Listed,
    NotListed,
}

/// Details preserved from one game-managed whitelist or ban entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListEntry {
    pub player_name: Option<String>,
    pub until_date: Option<String>,
    pub reason: Option<String>,
    pub issued_by_player_name: Option<String>,
}

/// Why a player-data snapshot could not be read or merged.
#[derive(Debug, thiserror::Error)]
pub enum PlayerDataError {
    #[error("could not read {file}")]
    Read {
        file: PlayerDataFile,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not parse {file}")]
    Parse {
        file: PlayerDataFile,
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("{file} contains a player record without an ID")]
    MissingPlayerId { file: PlayerDataFile },
    #[error("{file} contains duplicate player IDs")]
    DuplicatePlayerId { file: PlayerDataFile },
}

#[derive(Debug, Clone, Copy)]
pub enum PlayerDataFile {
    Players,
    Whitelisted,
    Banned,
}

impl std::fmt::Display for PlayerDataFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Players => "playerdata.json",
            Self::Whitelisted => "playerswhitelisted.json",
            Self::Banned => "playersbanned.json",
        })
    }
}

#[derive(Debug, Deserialize)]
struct RawPlayer {
    #[serde(rename = "PlayerUID")]
    player_id: Option<String>,
    #[serde(rename = "LastKnownPlayername")]
    last_known_playername: Option<String>,
    #[serde(rename = "RoleCode")]
    role_code: Option<String>,
    #[serde(rename = "FirstJoinDate")]
    first_joined: Option<String>,
    #[serde(rename = "LastJoinDate")]
    last_joined: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawListEntry {
    #[serde(rename = "PlayerUID")]
    player_id: Option<String>,
    #[serde(rename = "PlayerName")]
    player_name: Option<String>,
    #[serde(rename = "UntilDate")]
    until_date: Option<String>,
    #[serde(rename = "Reason")]
    reason: Option<String>,
    #[serde(rename = "IssuedByPlayerName")]
    issued_by_player_name: Option<String>,
}

impl From<RawListEntry> for ListEntry {
    fn from(entry: RawListEntry) -> Self {
        Self {
            player_name: entry.player_name,
            until_date: entry.until_date,
            reason: entry.reason,
            issued_by_player_name: entry.issued_by_player_name,
        }
    }
}

/// Read the game-managed records and merge them by stable player ID.
///
/// A missing file is treated as an empty collection (fresh server). Any
/// other read or parse failure is returned so callers cannot confuse a
/// damaged/transient snapshot with an empty roster. Unknown JSON fields are
/// intentionally ignored to remain compatible with future game versions.
pub async fn read_snapshot(player_data_dir: &Path) -> Result<PlayerSnapshot, PlayerDataError> {
    let players_path = player_data_dir.join("playerdata.json");
    let whitelisted_path = player_data_dir.join("playerswhitelisted.json");
    let banned_path = player_data_dir.join("playersbanned.json");

    let (players, whitelisted, banned) = tokio::try_join!(
        read_collection::<RawPlayer>(&players_path, PlayerDataFile::Players),
        read_collection::<RawListEntry>(&whitelisted_path, PlayerDataFile::Whitelisted),
        read_collection::<RawListEntry>(&banned_path, PlayerDataFile::Banned),
    )?;

    merge_records(players, whitelisted, banned)
}

/// Read the live dedicated-server whitelist mode from `serverconfig.json`.
///
/// The file belongs to Vintage Story and is only observed here. Missing,
/// malformed, or unrecognized values are represented as `None` so the roster
/// remains available while the UI presents the mode as unknown.
pub async fn read_whitelist_enabled(server_config_path: &Path) -> Option<bool> {
    let contents = tokio::fs::read_to_string(server_config_path).await.ok()?;
    let config = serde_json::from_str::<RawServerConfig>(&contents).ok()?;
    parse_whitelist_enabled(&config.whitelist_mode?)
}

fn parse_whitelist_enabled(value: &serde_json::Value) -> Option<bool> {
    match value {
        serde_json::Value::Number(number) => match number.as_i64()? {
            0 | 2 => Some(true),
            1 => Some(false),
            _ => None,
        },
        serde_json::Value::String(mode) => match mode.trim().to_ascii_lowercase().as_str() {
            "default" | "on" => Some(true),
            "off" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

#[derive(Debug, Deserialize)]
struct RawServerConfig {
    #[serde(rename = "WhitelistMode")]
    whitelist_mode: Option<serde_json::Value>,
}

async fn read_collection<T: DeserializeOwned>(
    path: &Path,
    file: PlayerDataFile,
) -> Result<Vec<T>, PlayerDataError> {
    let contents = match tokio::fs::read_to_string(path).await {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(PlayerDataError::Read {
                file,
                path: path.to_owned(),
                source,
            });
        }
    };

    serde_json::from_str(&contents).map_err(|source| PlayerDataError::Parse {
        file,
        path: path.to_owned(),
        source,
    })
}

fn merge_records(
    players: Vec<RawPlayer>,
    whitelisted: Vec<RawListEntry>,
    banned: Vec<RawListEntry>,
) -> Result<PlayerSnapshot, PlayerDataError> {
    let mut by_id = HashMap::<String, PlayerInfo>::new();
    let mut seen = HashSet::new();

    for player in players {
        let player_id = required_id(player.player_id, PlayerDataFile::Players)?;
        if !seen.insert(player_id.clone()) {
            return Err(PlayerDataError::DuplicatePlayerId {
                file: PlayerDataFile::Players,
            });
        }

        by_id.insert(
            player_id.clone(),
            PlayerInfo {
                player_id,
                name: player.last_known_playername.filter(|name| !name.is_empty()),
                role_code: player.role_code,
                first_joined: player.first_joined,
                last_joined: player.last_joined,
                online_status: OnlineStatus::Unknown,
                whitelist_status: ListStatus::NotListed,
                whitelist_entry: None,
                ban_status: ListStatus::NotListed,
                ban_entry: None,
            },
        );
    }

    merge_list_entries(&mut by_id, whitelisted, PlayerDataFile::Whitelisted, true)?;
    merge_list_entries(&mut by_id, banned, PlayerDataFile::Banned, false)?;

    let mut players: Vec<_> = by_id.into_values().collect();
    players.sort_by(|left, right| {
        left.name
            .as_deref()
            .unwrap_or(&left.player_id)
            .to_lowercase()
            .cmp(
                &right
                    .name
                    .as_deref()
                    .unwrap_or(&right.player_id)
                    .to_lowercase(),
            )
            .then_with(|| left.player_id.cmp(&right.player_id))
    });

    Ok(PlayerSnapshot { players })
}

fn merge_list_entries(
    by_id: &mut HashMap<String, PlayerInfo>,
    entries: Vec<RawListEntry>,
    file: PlayerDataFile,
    is_whitelist: bool,
) -> Result<(), PlayerDataError> {
    let mut seen = HashSet::new();
    for entry in entries {
        let player_id = required_id(entry.player_id.clone(), file)?;
        if !seen.insert(player_id.clone()) {
            return Err(PlayerDataError::DuplicatePlayerId { file });
        }

        let player = by_id
            .entry(player_id.clone())
            .or_insert_with(|| PlayerInfo {
                player_id,
                name: None,
                role_code: None,
                first_joined: None,
                last_joined: None,
                online_status: OnlineStatus::Unknown,
                whitelist_status: ListStatus::NotListed,
                whitelist_entry: None,
                ban_status: ListStatus::NotListed,
                ban_entry: None,
            });

        if player.name.is_none() {
            player.name = entry
                .player_name
                .as_ref()
                .filter(|name| !name.is_empty())
                .cloned();
        }

        let list_entry = ListEntry::from(entry);
        if is_whitelist {
            player.whitelist_status = ListStatus::Listed;
            player.whitelist_entry = Some(list_entry);
        } else {
            player.ban_status = ListStatus::Listed;
            player.ban_entry = Some(list_entry);
        }
    }
    Ok(())
}

fn required_id(player_id: Option<String>, file: PlayerDataFile) -> Result<String, PlayerDataError> {
    player_id
        .filter(|player_id| !player_id.trim().is_empty())
        .ok_or(PlayerDataError::MissingPlayerId { file })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitelist_mode_should_map_documented_numeric_and_string_values() {
        assert_eq!(parse_whitelist_enabled(&serde_json::json!(0)), Some(true));
        assert_eq!(parse_whitelist_enabled(&serde_json::json!(1)), Some(false));
        assert_eq!(parse_whitelist_enabled(&serde_json::json!(2)), Some(true));
        assert_eq!(
            parse_whitelist_enabled(&serde_json::json!("default")),
            Some(true)
        );
        assert_eq!(
            parse_whitelist_enabled(&serde_json::json!("off")),
            Some(false)
        );
        assert_eq!(
            parse_whitelist_enabled(&serde_json::json!("on")),
            Some(true)
        );
    }

    #[test]
    fn whitelist_mode_should_return_unknown_for_unrecognized_values() {
        assert_eq!(parse_whitelist_enabled(&serde_json::json!(3)), None);
        assert_eq!(
            parse_whitelist_enabled(&serde_json::json!("sometimes")),
            None
        );
        assert_eq!(parse_whitelist_enabled(&serde_json::json!(null)), None);
    }

    #[tokio::test]
    async fn read_snapshot_should_return_empty_when_data_files_are_missing() {
        let temp = tempfile::tempdir().expect("temporary player-data directory");

        let snapshot = read_snapshot(temp.path()).await.expect("empty snapshot");

        assert!(snapshot.players.is_empty());
    }

    #[tokio::test]
    async fn read_whitelist_enabled_should_return_unknown_when_config_is_missing() {
        let temp = tempfile::tempdir().expect("temporary server-data directory");

        assert_eq!(
            read_whitelist_enabled(&temp.path().join("serverconfig.json")).await,
            None
        );
    }

    #[tokio::test]
    async fn read_whitelist_enabled_should_return_unknown_for_malformed_config() {
        let temp = tempfile::tempdir().expect("temporary server-data directory");
        let path = temp.path().join("serverconfig.json");
        std::fs::write(&path, "not-json").expect("write malformed server config");

        assert_eq!(read_whitelist_enabled(&path).await, None);
    }

    #[tokio::test]
    async fn read_snapshot_should_merge_records_by_player_id_and_sort_by_name() {
        let temp = tempfile::tempdir().expect("temporary player-data directory");
        std::fs::write(
            temp.path().join("playerdata.json"),
            r#"[
                {"PlayerUID":"id-b","LastKnownPlayername":"Zed","RoleCode":"admin","FirstJoinDate":"date 1","LastJoinDate":"date 2","FutureField":true},
                {"PlayerUID":"id-a","LastKnownPlayername":"Ada","RoleCode":"suplayer"}
            ]"#,
        )
        .expect("write player records");
        std::fs::write(
            temp.path().join("playerswhitelisted.json"),
            r#"[
                {"PlayerUID":"id-b","PlayerName":"Old Zed","UntilDate":"2075-01-01T00:00:00Z","Reason":null,"IssuedByPlayerName":"Console"},
                {"PlayerUID":"orphan","PlayerName":"New Player","UntilDate":null,"Reason":"invite","IssuedByPlayerName":"Console"}
            ]"#,
        )
        .expect("write whitelist records");
        std::fs::write(
            temp.path().join("playersbanned.json"),
            r#"[
                {"PlayerUID":"id-a","PlayerName":"Ada","UntilDate":"2026-01-01T00:00:00Z","Reason":"test","IssuedByPlayerName":"Console"},
                {"PlayerUID":"id-c","PlayerName":"Banned Visitor","UntilDate":"2075-01-01T00:00:00Z","Reason":"test","IssuedByPlayerName":"Console"}
            ]"#,
        )
        .expect("write ban records");

        let snapshot = read_snapshot(temp.path()).await.expect("merged snapshot");

        assert_eq!(snapshot.players.len(), 4);
        assert_eq!(snapshot.players[0].player_id, "id-a");
        assert_eq!(snapshot.players[0].name.as_deref(), Some("Ada"));
        assert_eq!(snapshot.players[0].role_code.as_deref(), Some("suplayer"));
        assert_eq!(snapshot.players[0].ban_status, ListStatus::Listed);
        assert_eq!(snapshot.players[0].whitelist_status, ListStatus::NotListed);
        assert_eq!(snapshot.players[1].player_id, "id-c");
        assert_eq!(snapshot.players[1].name.as_deref(), Some("Banned Visitor"));
        assert_eq!(snapshot.players[1].ban_status, ListStatus::Listed);
        assert_eq!(snapshot.players[2].player_id, "orphan");
        assert_eq!(snapshot.players[2].whitelist_status, ListStatus::Listed);
        assert_eq!(snapshot.players[3].name.as_deref(), Some("Zed"));
        assert_eq!(
            snapshot.players[3]
                .whitelist_entry
                .as_ref()
                .and_then(|entry| entry.player_name.as_deref()),
            Some("Old Zed")
        );
        assert_eq!(snapshot.players[3].online_status, OnlineStatus::Unknown);
    }

    #[tokio::test]
    async fn read_snapshot_should_return_parse_error_for_malformed_json() {
        let temp = tempfile::tempdir().expect("temporary player-data directory");
        std::fs::write(temp.path().join("playerdata.json"), "not-json")
            .expect("write malformed player data");

        let error = read_snapshot(temp.path())
            .await
            .expect_err("malformed data must not look like an empty roster");

        assert!(matches!(
            error,
            PlayerDataError::Parse {
                file: PlayerDataFile::Players,
                ..
            }
        ));
    }

    #[test]
    fn merge_records_should_reject_duplicate_ids_in_one_file() {
        let players = vec![
            RawPlayer {
                player_id: Some("duplicate".to_owned()),
                last_known_playername: Some("First".to_owned()),
                role_code: None,
                first_joined: None,
                last_joined: None,
            },
            RawPlayer {
                player_id: Some("duplicate".to_owned()),
                last_known_playername: Some("Second".to_owned()),
                role_code: None,
                first_joined: None,
                last_joined: None,
            },
        ];

        let error = merge_records(players, Vec::new(), Vec::new())
            .expect_err("duplicate IDs must not silently overwrite each other");

        assert!(matches!(
            error,
            PlayerDataError::DuplicatePlayerId {
                file: PlayerDataFile::Players
            }
        ));
    }
}
