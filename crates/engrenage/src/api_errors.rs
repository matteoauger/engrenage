//! Map server-domain failures onto the stable HTTP error contract.

use crate::error::{AppError, ErrorCode};
use system::error::ProcessError;

impl From<gameserver::mods::ModError> for AppError {
    fn from(err: gameserver::mods::ModError) -> Self {
        use gameserver::mods::ModError;
        match err {
            ModError::InvalidVersion => AppError::Conflict(
                ErrorCode::VersionNotInstalled,
                "version not installed".into(),
            ),
            ModError::NoCompatibleRelease => AppError::Conflict(
                ErrorCode::NoCompatibleRelease,
                "no compatible release".into(),
            ),
            ModError::AlreadyAdded => {
                AppError::Conflict(ErrorCode::AlreadyAdded, "mod already added".into())
            }
            ModError::MissingMod => AppError::NotFound("mod not found".into()),
            ModError::RevisionConflict => AppError::Conflict(
                ErrorCode::RevisionConflict,
                "manifest revision changed".into(),
            ),
            ModError::SameVersion => AppError::BadRequest(
                ErrorCode::BadRequest,
                "source and target are the same".into(),
            ),
            ModError::EmptySource => {
                AppError::Conflict(ErrorCode::Conflict, "source has no mods".into())
            }
            ModError::NonemptyTarget => {
                AppError::Conflict(ErrorCode::Conflict, "target already has mods".into())
            }
            ModError::InvalidSelection => {
                AppError::BadRequest(ErrorCode::BadRequest, "invalid update selection".into())
            }
            ModError::LiveDrift => AppError::Conflict(
                ErrorCode::ModsNotApplied,
                "live mods require reconciliation".into(),
            ),
            ModError::StalePreview => AppError::Conflict(
                ErrorCode::RevisionConflict,
                "deployment preview changed".into(),
            ),
            ModError::DeploymentBlocked(reason) => AppError::Conflict(ErrorCode::Conflict, reason),
            ModError::InvalidUpload(message) => {
                AppError::BadRequest(ErrorCode::InvalidArchive, message)
            }
            ModError::InvalidArchive(message) => AppError::Internal(anyhow::anyhow!(message)),
            ModError::Download(message) => {
                AppError::Unavailable(ErrorCode::DownloadFailed, message)
            }
            ModError::Remote(error) => {
                AppError::Unavailable(ErrorCode::DownloadFailed, error.to_string())
            }
            ModError::Db(error) => AppError::Internal(error.into()),
            ModError::Io(error) => AppError::Internal(error.into()),
            ModError::Json(error) => AppError::Internal(error.into()),
        }
    }
}

impl From<gameserver::players::PlayerDataError> for AppError {
    fn from(err: gameserver::players::PlayerDataError) -> Self {
        tracing::error!(error = ?err, "player-data snapshot could not be read");
        AppError::Unavailable(
            ErrorCode::PlayerDataUnavailable,
            "player data is unavailable".to_owned(),
        )
    }
}

impl From<gameserver::players::PlayerCommandError> for AppError {
    fn from(err: gameserver::players::PlayerCommandError) -> Self {
        use gameserver::players::PlayerCommandError;

        match err {
            PlayerCommandError::InvalidPlayerName
            | PlayerCommandError::InvalidRoleCode
            | PlayerCommandError::InvalidReason
            | PlayerCommandError::InvalidDuration
            | PlayerCommandError::CommandTooLong => {
                AppError::BadRequest(ErrorCode::BadRequest, "invalid player command".to_owned())
            }
            PlayerCommandError::Dispatch(err) => err.into(),
        }
    }
}

impl From<gameserver::versions::error::RefreshError> for AppError {
    fn from(err: gameserver::versions::error::RefreshError) -> Self {
        AppError::Internal(err.into())
    }
}

impl From<gameserver::lifecycle::error::ManagerError> for AppError {
    fn from(err: gameserver::lifecycle::error::ManagerError) -> Self {
        use gameserver::lifecycle::error::ManagerError;

        match err {
            ManagerError::NotConfigured => AppError::Conflict(
                ErrorCode::ServerNotConfigured,
                "no server version is assigned".to_owned(),
            ),
            ManagerError::NotInstalled(name) => AppError::Conflict(
                ErrorCode::VersionNotInstalled,
                format!("version '{name}' is not extracted"),
            ),
            ManagerError::Running => AppError::Conflict(
                ErrorCode::ServerRunning,
                "the server is running or starting".to_owned(),
            ),
            ManagerError::NotRunning => AppError::Conflict(
                ErrorCode::ServerNotRunning,
                "the server is not running".to_owned(),
            ),
            ManagerError::Persistence(err) => AppError::Internal(err.into()),
            ManagerError::Process(ProcessError::NotRunning) => AppError::Conflict(
                ErrorCode::ServerNotRunning,
                "the server is not running".to_owned(),
            ),
            ManagerError::Process(ProcessError::AlreadyRunning) => AppError::Conflict(
                ErrorCode::ServerRunning,
                "the server is already running".to_owned(),
            ),
            ManagerError::Process(ProcessError::RunnerNotFound) => AppError::Conflict(
                ErrorCode::VersionNotInstalled,
                "runner executable missing".to_owned(),
            ),
            ManagerError::Process(ProcessError::PortInUse(port)) => AppError::Conflict(
                ErrorCode::ServerPortInUse,
                format!("configured server port {port} is already in use"),
            ),
            ManagerError::Process(
                process_error @ (ProcessError::RuntimeError(_)
                | ProcessError::Io(_)
                | ProcessError::ShutdownError(_)
                | ProcessError::CommandError(_)),
            ) => AppError::Internal(process_error.into()),
            ManagerError::Process(ProcessError::CommandWhileStopping) => AppError::Conflict(
                ErrorCode::Conflict,
                "the server is shutting down".to_owned(),
            ),
            ManagerError::ShuttingDown => AppError::Conflict(
                ErrorCode::Conflict,
                "the server is shutting down".to_owned(),
            ),
            ManagerError::ModsNotApplied => AppError::Conflict(
                ErrorCode::ModsNotApplied,
                "applied mods do not match the assigned runner".to_owned(),
            ),
        }
    }
}

impl From<gameserver::lifecycle::error::AssignError> for AppError {
    fn from(err: gameserver::lifecycle::error::AssignError) -> Self {
        use gameserver::lifecycle::error::AssignError;

        match err {
            AssignError::Invalid(name) => AppError::BadRequest(
                ErrorCode::InvalidVersion,
                format!("invalid version '{name}'"),
            ),
            AssignError::Unknown(name) => AppError::NotFound(format!("unknown version '{name}'")),
            AssignError::NotInstalled(name) => AppError::Conflict(
                ErrorCode::VersionNotInstalled,
                format!("version '{name}' is not extracted"),
            ),
            AssignError::Running => AppError::Conflict(
                ErrorCode::ServerRunning,
                "stop the server before changing versions".to_owned(),
            ),
            AssignError::ModsNotApplied => AppError::Conflict(
                ErrorCode::ModsNotApplied,
                "apply live mods before switching game versions".to_owned(),
            ),
            AssignError::Io(err) => AppError::Internal(err.into()),
            AssignError::Internal(err) => AppError::Internal(err.into()),
        }
    }
}

impl From<gameserver::jobs::StartJobError> for AppError {
    fn from(err: gameserver::jobs::StartJobError) -> Self {
        use gameserver::jobs::{JobKind, StartJobError};

        match err {
            StartJobError::InvalidVersion(name) => AppError::BadRequest(
                ErrorCode::InvalidVersion,
                format!("invalid version '{name}'"),
            ),
            StartJobError::AlreadyRunning(JobKind::Download) => AppError::Conflict(
                ErrorCode::DownloadAlreadyRunning,
                "download already queued or running".to_owned(),
            ),
            StartJobError::AlreadyRunning(JobKind::Install) => AppError::Conflict(
                ErrorCode::InstallAlreadyRunning,
                "installation already queued or running".to_owned(),
            ),
            StartJobError::Internal(err) => AppError::Internal(err.into()),
        }
    }
}

impl From<gameserver::versions::error::DeleteTarballError> for AppError {
    fn from(err: gameserver::versions::error::DeleteTarballError) -> Self {
        use gameserver::versions::error::DeleteTarballError;

        match err {
            DeleteTarballError::InvalidVersion(name) => AppError::BadRequest(
                ErrorCode::InvalidVersion,
                format!("invalid version '{name}'"),
            ),
            DeleteTarballError::NotFound => {
                AppError::NotFound("no download for this version".to_owned())
            }
            DeleteTarballError::InFlight => AppError::Conflict(
                ErrorCode::DownloadAlreadyRunning,
                "download already queued or running".to_owned(),
            ),
            DeleteTarballError::VersionInUse(version) => AppError::Conflict(
                ErrorCode::VersionInUse,
                format!("version '{version}' is the assigned server version"),
            ),
            DeleteTarballError::ServerRunning(version) => AppError::Conflict(
                ErrorCode::ServerRunning,
                format!("stop the server before deleting version '{version}'"),
            ),
            DeleteTarballError::Internal(err) => AppError::Internal(err.into()),
            DeleteTarballError::Io(err) => AppError::Internal(err.into()),
            DeleteTarballError::Mods(err) => err.into(),
        }
    }
}
