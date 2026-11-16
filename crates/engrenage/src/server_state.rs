//! Assigned server game version: which extracted runner folder the
//! (future) server lifecycle should run.
//!
//! Sits between the routes and the stores: `db::server_settings` persists
//! the choice, `db::game_versions` knows the feed-discovered versions and
//! `install` decides whether a runner folder actually exists. No SQL here.

use anyhow::Result;
use downloader::GameVersion;

use crate::db::{game_versions, server_settings};
use crate::install;
use crate::state::AppState;

/// Why a version could not be assigned; mapped to HTTP by the routes.
#[derive(Debug, thiserror::Error)]
pub enum AssignError {
    #[error("invalid version '{0}'")]
    Invalid(String),
    #[error("unknown version '{0}'")]
    Unknown(String),
    #[error("version '{0}' is not extracted")]
    NotInstalled(String),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

/// The currently assigned version, or `None`. A stored name that no longer
/// parses is treated (and logged) as unassigned — the key is only written
/// through `assign_version`, so this is defense against out-of-band edits.
pub async fn assigned_version(state: &AppState) -> Result<Option<String>> {
    let Some(name) = server_settings::current_version(&state.db).await? else {
        return Ok(None);
    };
    if GameVersion::parse(&name).is_none() {
        tracing::warn!(version = %name, "stored assigned version is not a valid name");
        return Ok(None);
    }
    Ok(Some(name))
}

/// Assign `version_name` as the server's version and return the canonical
/// name. Refuses anything that is not a known game version with its
/// runner folder on disk right now (extraction happens when the tarball
/// is downloaded, so a version without a folder is not usable yet).
pub async fn assign_version(state: &AppState, version_name: &str) -> Result<String, AssignError> {
    let version = GameVersion::parse(version_name)
        .ok_or_else(|| AssignError::Invalid(version_name.to_owned()))?;

    let known = game_versions::find_version(&state.db, version.name()).await?;
    if known.is_none() {
        return Err(AssignError::Unknown(version.name()));
    }

    if !install::installed_present(&state.config, &version) {
        return Err(AssignError::NotInstalled(version.name()));
    }

    server_settings::assign(&state.db, version.name()).await?;
    Ok(version.name())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::path::PathBuf;

    fn test_state() -> (AppState, PathBuf) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data_dir = std::env::temp_dir().join(format!(
            "engrenage-server-state-test-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&data_dir).unwrap();
        let db = crate::db::Db::open(&data_dir.join("engrenage.db")).unwrap();
        let config = Config {
            data_dir: data_dir.clone(),
            ..Config::default()
        };
        let state = AppState::new(config, db).unwrap();
        (state, data_dir)
    }

    #[tokio::test]
    async fn unassigned_by_default() {
        let (state, _data_dir) = test_state();
        assert_eq!(assigned_version(&state).await.unwrap(), None);
    }

    #[tokio::test]
    async fn assign_rejects_invalid_names() {
        let (state, _data_dir) = test_state();
        for name in ["", "latest", "1.22", "999.999.9"] {
            assert!(
                matches!(
                    assign_version(&state, name).await,
                    Err(AssignError::Invalid(_))
                ),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn assign_rejects_unknown_version() {
        let (state, _data_dir) = test_state();
        assert!(matches!(
            assign_version(&state, "1.22.7").await,
            Err(AssignError::Unknown(_))
        ));
    }

    #[tokio::test]
    async fn assign_rejects_known_but_uninstalled_version() {
        let (state, _data_dir) = test_state();
        game_versions::insert_version_if_absent(
            &state.db,
            "1.22.7".to_owned(),
            "stable".to_owned(),
            "manual".to_owned(),
        )
        .await
        .unwrap();
        assert!(matches!(
            assign_version(&state, "1.22.7").await,
            Err(AssignError::NotInstalled(_))
        ));
        assert_eq!(assigned_version(&state).await.unwrap(), None);
    }

    /// Out-of-band edits (e.g. someone poking the SQLite file) can store a
    /// name that does not parse; the stored state must read as unassigned
    /// rather than poisoning every later request.
    #[tokio::test]
    async fn assigned_version_treats_unparseable_stored_state_as_unassigned() {
        let (state, _data_dir) = test_state();
        server_settings::assign(&state.db, "not-a-version".to_owned())
            .await
            .unwrap();

        assert_eq!(assigned_version(&state).await.unwrap(), None);

        // And a normal assignment still works afterwards.
        game_versions::insert_version_if_absent(
            &state.db,
            "1.22.7".to_owned(),
            "stable".to_owned(),
            "manual".to_owned(),
        )
        .await
        .unwrap();
        let folder = _data_dir.join("runners/1.22.7");
        std::fs::create_dir_all(&folder).unwrap();
        assign_version(&state, "1.22.7").await.unwrap();
        assert_eq!(
            assigned_version(&state).await.unwrap(),
            Some("1.22.7".to_owned())
        );
    }

    #[tokio::test]
    async fn assign_succeeds_once_runner_folder_exists() {
        let (state, data_dir) = test_state();
        game_versions::insert_version_if_absent(
            &state.db,
            "1.22.7".to_owned(),
            "stable".to_owned(),
            "manual".to_owned(),
        )
        .await
        .unwrap();

        // A bare folder is enough: `installed_present` only checks
        // existence, like the API's `folderPresent` does.
        std::fs::create_dir_all(data_dir.join("runners/1.22.7")).unwrap();

        let name = assign_version(&state, "1.22.7").await.unwrap();
        assert_eq!(name, "1.22.7");
        assert_eq!(
            assigned_version(&state).await.unwrap(),
            Some("1.22.7".to_owned())
        );
    }

    /// A downloaded tarball alone does not pass the gate: extraction
    /// happens at download time, so a missing runner folder means the
    /// version is not usable yet.
    #[tokio::test]
    async fn assign_rejects_downloaded_but_unextracted_version() {
        let (state, data_dir) = test_state();
        game_versions::insert_version_if_absent(
            &state.db,
            "1.22.7".to_owned(),
            "stable".to_owned(),
            "manual".to_owned(),
        )
        .await
        .unwrap();

        let tarball = data_dir.join("downloads/vs_server_linux-x64_1.22.7.tar.gz");
        std::fs::create_dir_all(tarball.parent().unwrap()).unwrap();
        std::fs::write(&tarball, b"dummy").unwrap();

        assert!(matches!(
            assign_version(&state, "1.22.7").await,
            Err(AssignError::NotInstalled(_))
        ));
        assert_eq!(assigned_version(&state).await.unwrap(), None);
    }
}
