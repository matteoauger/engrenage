use std::path::PathBuf;

/// Process-level configuration resolved by `gameserver` before launch.
pub struct ProcessConfig {
    /// Port override, defaults to 42420
    pub port: Option<u16>,

    /// Directory of the runner (ie. server executable)
    /// This pinpoints the directory containing the VintagestoryServer
    /// executable.
    pub runner_dir: PathBuf,

    /// Data directory of the server.
    pub data_dir: PathBuf,

    /// Launch argv override (program + arguments). When set, the manager
    /// launches exactly this instead of the runner's `VintagestoryServer`
    /// (tests, unusual layouts). `--dataPath` is always appended.
    pub child_command: Option<Vec<String>>,

    /// How long a graceful shutdown is allowed to take before the process is
    /// killed. Large servers need time to save the world.
    pub stop_timeout: std::time::Duration,
}
