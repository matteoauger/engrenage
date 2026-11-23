use crate::command::check_command;
use crate::config::ServerConfig;
use crate::error::ServerError;
use crate::process::{ServerProcess, ServerStatus};
use std::fs::{self, File};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use nix::sys::signal;
use nix::unistd::Pid;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, Command};

pub struct ChildServerProcess {
    start_time: Option<Instant>,
    child_proc: Option<Child>,
    config: ServerConfig,
    is_stopping: bool,
    child_stdin: Option<ChildStdin>,
}

impl ServerProcess for ChildServerProcess {
    async fn start(&mut self) -> Result<(), ServerError> {
        if self.child_proc.is_some() {
            return Err(ServerError::AlreadyRunning);
        }

        // Launch argv: either the configured override (tests, unusual
        // layouts) or the runner's `VintagestoryServer` executable.
        let mut command = match &self.config.child_command {
            Some(argv) => {
                let (program, args) = argv.split_first().ok_or_else(|| {
                    ServerError::RuntimeError("child_command is empty".to_owned())
                })?;
                let mut command = Command::new(program);
                command.args(args);
                command
            }
            _ => {
                let mut runner_path = PathBuf::from(&self.config.runner_dir);
                runner_path.push("VintagestoryServer"); // Name of the executable

                if !runner_path.exists() {
                    return Err(ServerError::RunnerNotFound);
                }
                Command::new(runner_path)
            }
        };

        // The console capture file catches stdout/stderr (including failures
        // that happen before any server log file exists). It is recreated on
        // every start (deleted first): a new session starts a fresh capture
        // with a fresh file identity — inode *and* birth time, since ext4
        // happily reuses just-freed inode numbers — which is the console
        // bridge's reset signal that survives the new session outgrowing the
        // old file size between polls. One handle is cloned so both stdout
        // and stderr share the same write offset.
        let logs_dir = PathBuf::from(&self.config.data_dir).join("Logs");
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

        let port = self.config.port.unwrap_or(42420);
        let data_dir = &self.config.data_dir;

        command
            .arg("--dataPath")
            .arg(data_dir)
            .arg("--port")
            .arg(format!("{port}"))
            .stdin(Stdio::piped())
            .stdout(Stdio::from(console_out))
            .stderr(Stdio::from(console_err))
            // `kill_on_drop` guarantees a live child is never leaked: even a
            // panic or a forgotten drop path kills it instead of leaving an
            // orphan behind.
            .kill_on_drop(true);

        let mut child_proc = command.spawn()?;

        let stdin = child_proc.stdin.take().ok_or_else(|| {
            ServerError::RuntimeError("Could not access the server stdin pipe".to_owned())
        })?;

        self.child_proc = Some(child_proc);
        self.child_stdin = Some(stdin);
        self.start_time = Some(Instant::now());

        Ok(())
    }

    async fn stop(&mut self) -> Result<(), ServerError> {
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

    async fn restart(&mut self) -> Result<(), ServerError> {
        self.stop().await?;
        self.start().await
    }

    /// No awaits today; async for trait uniformity (see the `process` module
    /// docs). The finalization semantics are unchanged: when the exit is
    /// observed, the session state is cleared whoever caused the exit
    /// (manager stop, console-typed /stop, crash) and the status maps to
    /// `Stopped` / `Failed`.
    async fn status(&mut self) -> Result<ServerStatus, ServerError> {
        self.poll_status()
    }

    async fn send_command(&mut self, command: &str) -> Result<(), ServerError> {
        if self.child_proc.is_none() {
            return Err(ServerError::NotRunning);
        }

        if self.is_stopping {
            return Err(ServerError::CommandWhileStopping);
        }

        check_command(command).map_err(ServerError::CommandError)?;

        let stdin = self
            .child_stdin
            .as_mut()
            .ok_or_else(|| ServerError::RuntimeError("Stdin pipe unavailable".to_owned()))?;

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

impl ChildServerProcess {
    pub fn new(config: ServerConfig) -> ChildServerProcess {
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
    pub async fn console_write(&mut self, line: &str) -> Result<(), ServerError> {
        if self.child_proc.is_none() {
            return Err(ServerError::NotRunning);
        }

        if self.is_stopping {
            return Err(ServerError::CommandWhileStopping);
        }

        let stdin = self
            .child_stdin
            .as_mut()
            .ok_or_else(|| ServerError::RuntimeError("Stdin pipe unavailable".to_owned()))?;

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
    /// `ServerProcess::status` stays async for trait uniformity.
    pub fn poll_status(&mut self) -> Result<ServerStatus, ServerError> {
        let uptime = self
            .start_time
            .map(|start_time| Instant::now().duration_since(start_time));

        let observed = match self.child_proc.as_mut() {
            Some(process) => process.try_wait()?,
            _ => return Ok(ServerStatus::Stopped),
        };

        match observed {
            Some(exit_status) => {
                self.child_proc = None;
                self.child_stdin = None;
                self.start_time = None;
                self.is_stopping = false;

                if exit_status.success() {
                    Ok(ServerStatus::Stopped)
                } else {
                    Ok(ServerStatus::Failed {
                        message: format!("exit code {exit_status}"),
                    })
                }
            }

            // Still running.
            _ => {
                let process = self.child_proc.as_mut().ok_or(ServerError::NotRunning)?;
                if self.is_stopping {
                    return Ok(ServerStatus::Stopping);
                }
                Ok(ServerStatus::Running {
                    pid: process.id().ok_or(ServerError::NotRunning)?,
                    uptime,
                })
            }
        }
    }

    async fn graceful_stop(&mut self) -> Result<(), ServerError> {
        // Read the deadline before borrowing the child: the graceful window
        // is configuration, so tests can force the escalation path quickly.
        let deadline = Instant::now() + self.config.stop_timeout;

        let child_process = self.child_proc.as_mut().ok_or(ServerError::NotRunning)?;
        let raw_pid = child_process
            .id()
            .ok_or_else(|| ServerError::RuntimeError("process id unavailable".to_owned()))?;
        let pid = Pid::from_raw(raw_pid as i32);

        // Send a graceful shutdown signal (SIGINT)
        signal::kill(pid, signal::SIGINT)
            .map_err(|_| ServerError::RuntimeError("Could not stop the server".to_owned()))?;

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
                ServerError::ShutdownError(format!(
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
