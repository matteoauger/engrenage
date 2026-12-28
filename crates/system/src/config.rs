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

    /// Optional per-run Vintage Story log directory. When set, the process
    /// receives it as an absolute `--logPath` argument.
    pub log_path: Option<PathBuf>,

    /// Launch argv override (program + arguments). When set, the manager
    /// launches this instead of the runner's `VintagestoryServer` (tests,
    /// unusual layouts). Any argument may contain `{runner_dir}`, which is
    /// replaced with the selected runner's absolute directory. The manager
    /// appends `--dataPath` and `--port`, plus `--logPath` for this run.
    pub child_command: Option<Vec<String>>,

    /// How long a graceful shutdown is allowed to take before the process is
    /// killed. Large servers need time to save the world.
    pub stop_timeout: std::time::Duration,
}
