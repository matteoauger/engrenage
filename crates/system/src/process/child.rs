use crate::command::check_command;
use crate::config::ProcessConfig;
use crate::error::ProcessError;
use crate::process::ProcessStatus;
use std::fs::{self, File};
use std::net::TcpListener;
use std::process::Stdio;
use std::time::{Duration, Instant};

use nix::sys::signal;
use nix::unistd::Pid;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, Command};

/// A child-process supervisor for one Vintage Story server instance.
pub struct ChildServerProcess {
    start_time: Option<Instant>,
    child_proc: Option<Child>,
    config: ProcessConfig,
    is_stopping: bool,
    child_stdin: Option<ChildStdin>,
}

impl ChildServerProcess {
    /// Start the configured server process after checking its TCP port.
    ///
    /// # Errors
    /// Returns [`ProcessError::PortInUse`] if another process currently binds
    /// the configured port, or another [`ProcessError`] if setup or spawning
    /// fails.
    pub async fn start(&mut self) -> Result<(), ProcessError> {
        if self.child_proc.is_some() {
            return Err(ProcessError::AlreadyRunning);
        }

        let runner_dir = std::path::absolute(&self.config.runner_dir)?;
        let data_dir = std::path::absolute(&self.config.data_dir)?;

        // Launch argv: either the configured override (tests, unusual
        // layouts) or the selected runner's `VintagestoryServer` executable.
        let mut command = match &self.config.child_command {
            Some(argv) => {
                let (program, args) = argv.split_first().ok_or_else(|| {
                    ProcessError::RuntimeError("child_command is empty".to_owned())
                })?;
                let runner_dir = runner_dir.to_string_lossy();
                let resolve = |value: &str| value.replace("{runner_dir}", &runner_dir);
                let mut command = Command::new(resolve(program));
                command.args(args.iter().map(|arg| resolve(arg)));
                command
            }
            _ => {
                let mut runner_path = runner_dir;
                runner_path.push("VintagestoryServer"); // Name of the executable

                if !runner_path.exists() {
                    return Err(ProcessError::RunnerNotFound);
                }
                Command::new(runner_path)
            }
        };

        let port = self.config.port.unwrap_or(42420);
        ensure_port_available(port)?;

        // The console capture file catches stdout/stderr (including failures
        // that happen before any server log file exists). It is recreated on
        // every start (deleted first): a new session starts a fresh capture
        // with a fresh file identity — inode *and* birth time, since ext4
        // happily reuses just-freed inode numbers — which is the console
        // bridge's reset signal that survives the new session outgrowing the
        // old file size between polls. One handle is cloned so both stdout
        // and stderr share the same write offset.
        let logs_dir = self.config.data_dir.join("Logs");
        fs::create_dir_all(&logs_dir)?;
        let console_path = logs_dir.join("manager-console.out");
        match fs::remove_file(&console_path) {
            Ok(()) => {}
            // No session ran yet: nothing to remove.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        let console_out = File::create(&console_path)?;
        let console_err = console_out.try_clone()?;

        command
            .arg("--dataPath")
            .arg(data_dir)
            .arg("--port")
            .arg(format!("{port}"));
        if let Some(log_path) = &self.config.log_path {
            fs::create_dir_all(log_path)?;
            let absolute_log_path = fs::canonicalize(log_path)?;
            command.arg("--logPath").arg(absolute_log_path);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::from(console_out))
            .stderr(Stdio::from(console_err))
            // `kill_on_drop` guarantees a live child is never leaked: even a
            // panic or a forgotten drop path kills it instead of leaving an
            // orphan behind.
            .kill_on_drop(true);

        let mut child_proc = command.spawn()?;

        let stdin = child_proc.stdin.take().ok_or_else(|| {
            ProcessError::RuntimeError("Could not access the server stdin pipe".to_owned())
        })?;

        self.child_proc = Some(child_proc);
        self.child_stdin = Some(stdin);
        self.start_time = Some(Instant::now());

        Ok(())
    }

    /// Gracefully stop the process, escalating to a forced kill after timeout.
    pub async fn stop(&mut self) -> Result<(), ProcessError> {
        self.is_stopping = true;
        let result = self.graceful_stop().await;
        self.is_stopping = false;

        if result.is_ok() {
            self.child_proc = None;
            self.child_stdin = None;
            self.start_time = None;
        }

        result
    }

    /// Stop and restart the configured process.
    pub async fn restart(&mut self) -> Result<(), ProcessError> {
        self.stop().await?;
        self.start().await
    }

    /// Read current status, finalizing the process session when an exit is observed.
    pub fn status(&mut self) -> Result<ProcessStatus, ProcessError> {
        self.poll_status()
    }

    /// Validate and send one command line to the server's stdin.
    pub async fn send_command(&mut self, command: &str) -> Result<(), ProcessError> {
        if self.child_proc.is_none() {
            return Err(ProcessError::NotRunning);
        }

        if self.is_stopping {
            return Err(ProcessError::CommandWhileStopping);
        }

        check_command(command).map_err(ProcessError::CommandError)?;

        let stdin = self
            .child_stdin
            .as_mut()
            .ok_or_else(|| ProcessError::RuntimeError("Stdin pipe unavailable".to_owned()))?;

        stdin.write_all(command.as_bytes()).await?;
        stdin.write_all(b"\n").await?;

        // The console-typed shutdown: mark the phase only once the line was
        // actually delivered. A failed write (e.g. a broken pipe) must not
        // leave `Stopping` reported while the server keeps running. The
        // line is still passed through to stdin verbatim.
        if command == "/stop" {
            self.is_stopping = true;
        }

        Ok(())
    }
}

fn ensure_port_available(port: u16) -> Result<(), ProcessError> {
    match TcpListener::bind(("0.0.0.0", port)) {
        Ok(listener) => drop(listener),
        Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
            return Err(ProcessError::PortInUse(port));
        }
        Err(err) => return Err(ProcessError::Io(err)),
    }

    Ok(())
}

impl ChildServerProcess {
    /// Construct a process supervisor without starting the child.
    pub fn new(config: ProcessConfig) -> ChildServerProcess {
        ChildServerProcess {
            config,
            child_proc: None,
            child_stdin: None,
            start_time: None,
            is_stopping: false,
        }
    }

    /// Write one verbatim chunk to the child's stdin (terminal passthrough —
    /// not the command API: no `check_command` validation, and the caller
    /// owns the line framing: the text is written exactly as given, so
    /// line-oriented consumers only act once it carries the trailing
    /// newline). Guards mirror `send_command`'s lifecycle checks, including
    /// the `/stop` phase marking (recognized with or without the trailing
    /// newline).
    pub async fn console_write(&mut self, line: &str) -> Result<(), ProcessError> {
        if self.child_proc.is_none() {
            return Err(ProcessError::NotRunning);
        }

        if self.is_stopping {
            return Err(ProcessError::CommandWhileStopping);
        }

        let stdin = self
            .child_stdin
            .as_mut()
            .ok_or_else(|| ProcessError::RuntimeError("Stdin pipe unavailable".to_owned()))?;

        stdin.write_all(line.as_bytes()).await?;

        // The console-typed shutdown mirrors `send_command`: mark the phase
        // only once the line was actually delivered. A failed write (e.g. a
        // broken pipe) must not leave `Stopping` reported while the server
        // keeps running. The line is still passed through to stdin verbatim.
        if line.trim_end_matches(['\n', '\r']) == "/stop" {
            self.is_stopping = true;
        }

        Ok(())
    }

    /// Sync core of the async `status()`: observes the child, finalizes the
    /// session state when an exit is observed (whoever caused it — manager
    /// stop, console-typed /stop, crash), and maps the state to `Stopped` /
    /// `Failed`. Performs no awaits, so the manager can run it under a
    /// short-lived `try_lock` guard from a sync context;
    /// The status method stays async for consistency with process controls.
    pub fn poll_status(&mut self) -> Result<ProcessStatus, ProcessError> {
        let uptime = self
            .start_time
            .map(|start_time| Instant::now().duration_since(start_time));

        let observed = match self.child_proc.as_mut() {
            Some(process) => process.try_wait()?,
            _ => return Ok(ProcessStatus::Stopped),
        };

        match observed {
            Some(exit_status) => {
                self.child_proc = None;
                self.child_stdin = None;
                self.start_time = None;
                self.is_stopping = false;

                if exit_status.success() {
                    Ok(ProcessStatus::Stopped)
                } else {
                    Ok(ProcessStatus::Failed {
                        message: format!("exit code {exit_status}"),
                    })
                }
            }

            // Still running.
            _ => {
                let process = self.child_proc.as_mut().ok_or(ProcessError::NotRunning)?;
                if self.is_stopping {
                    return Ok(ProcessStatus::Stopping);
                }
                Ok(ProcessStatus::Running {
                    pid: process.id().ok_or(ProcessError::NotRunning)?,
                    uptime,
                })
            }
        }
    }

    async fn graceful_stop(&mut self) -> Result<(), ProcessError> {
        // Read the deadline before borrowing the child: the graceful window
        // is configuration, so tests can force the escalation path quickly.
        let deadline = Instant::now() + self.config.stop_timeout;

        let child_process = self.child_proc.as_mut().ok_or(ProcessError::NotRunning)?;
        let raw_pid = child_process
            .id()
            .ok_or_else(|| ProcessError::RuntimeError("process id unavailable".to_owned()))?;
        let pid = Pid::from_raw(raw_pid as i32);

        // Send a graceful shutdown signal (SIGINT)
        signal::kill(pid, signal::SIGINT)
            .map_err(|_| ProcessError::RuntimeError("Could not stop the server".to_owned()))?;

        // Wait for the graceful window. Beyond the deadline, the process
        // will be killed.
        while child_process.try_wait()?.is_none() {
            if Instant::now() >= deadline {
                break;
            }

            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        if child_process.try_wait()?.is_none() {
            signal::kill(pid, signal::SIGKILL).map_err(|e| {
                ProcessError::ShutdownError(format!(
                    "Could not kill the process after a graceful shutdown attempt : {e}"
                ))
            })?;

            child_process.wait().await?;
        }

        Ok(())
    }
}

impl Drop for ChildServerProcess {
    fn drop(&mut self) {
        let Some(child) = self.child_proc.as_mut() else {
            return;
        };
        tracing::warn!(
            pid = child.id(),
            "dropping a live server process, killing it"
        );
        // Sync: no `block_on` in Drop (it would panic outside a runtime).
        // Reaping is delegated to tokio's process driver orphan-reaping,
        // not to "someone polls status later".
        if let Err(err) = child.start_kill() {
            tracing::warn!(pid = child.id(), "could not kill the server process: {err}");
        }
    }
}
