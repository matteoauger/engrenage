use crate::command::check_command;
use crate::config::ServerConfig;
use crate::error::ServerError;
use crate::process::{ServerProcess, ServerStatus};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

use nix::sys::signal;
use nix::unistd::Pid;

pub struct ChildServerProcess {
    start_time: Option<Instant>,
    child_proc: Option<Child>,
    config: ServerConfig,
    is_stopping: bool,
    child_stdin: Option<ChildStdin>,
}

impl ServerProcess for ChildServerProcess {
    fn start(&mut self) -> Result<(), ServerError> {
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
        // that happen before any server log file exists). It is truncated on
        // every start: a new session starts a fresh capture. One handle is
        // cloned so both stdout and stderr share the same write offset.
        let logs_dir = PathBuf::from(&self.config.data_dir).join("Logs");
        fs::create_dir_all(&logs_dir).map_err(|e| {
            ServerError::RuntimeError(format!("Could not create the server data directory: {e}"))
        })?;
        let console_out = File::create(logs_dir.join("manager-console.out")).map_err(|e| {
            ServerError::RuntimeError(format!("Could not open the console capture file: {e}"))
        })?;
        let console_err = console_out.try_clone().map_err(|e| {
            ServerError::RuntimeError(format!("Could not open the console capture file: {e}"))
        })?;

        let port = self.config.port.unwrap_or(42420);
        let data_dir = &self.config.data_dir;

        command
            .arg("--dataPath")
            .arg(data_dir)
            .arg("--port")
            .arg(format!("{port}"))
            .stdin(Stdio::piped())
            .stdout(Stdio::from(console_out))
            .stderr(Stdio::from(console_err));

        let mut child_proc = command.spawn().map_err(|e| {
            ServerError::RuntimeError(format!("Could not execute the server process : {e}"))
        })?;

        let stdin = child_proc.stdin.take().ok_or_else(|| {
            ServerError::RuntimeError("Could not access the server stdin pipe".to_owned())
        })?;

        self.child_proc = Some(child_proc);
        self.child_stdin = Some(stdin);
        self.start_time = Some(Instant::now());

        Ok(())
    }

    fn stop(&mut self) -> Result<(), ServerError> {
        self.is_stopping = true;
        let result = self.graceful_stop();
        self.is_stopping = false;

        if result.is_ok() {
            self.child_proc = None;
            self.child_stdin = None;
            self.start_time = None;
        }

        result
    }

    fn restart(&mut self) -> Result<(), ServerError> {
        self.stop()?;
        self.start()
    }

    fn status(&mut self) -> Result<ServerStatus, ServerError> {
        let uptime = self
            .start_time
            .map(|start_time| Instant::now().duration_since(start_time));

        let observed = match self.child_proc.as_mut() {
            Some(process) => process.try_wait().map_err(|e| {
                ServerError::RuntimeError(format!("Could not check the server status: {e}"))
            })?,
            _ => return Ok(ServerStatus::Stopped),
        };

        match observed {
            // The process exited: finalize the session state, whoever caused
            // the exit (manager stop, console-typed /stop, crash).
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
                    pid: process.id(),
                    uptime,
                })
            }
        }
    }

    fn send_command(&mut self, command: &str) -> Result<(), ServerError> {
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

        stdin.write_all(command.as_bytes()).map_err(|e| {
            ServerError::RuntimeError(format!("Could not run the command {command} : {e}"))
        })?;

        stdin.write_all(b"\n").map_err(|e| {
            ServerError::RuntimeError(format!("Could not terminate the command with newline: {e}"))
        })?;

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

    fn graceful_stop(&mut self) -> Result<(), ServerError> {
        // Read the deadline before borrowing the child: the graceful window
        // is configuration, so tests can force the escalation path quickly.
        let deadline = Instant::now() + self.config.stop_timeout;

        let child_process = self.child_proc.as_mut().ok_or(ServerError::NotRunning)?;
        let pid = Pid::from_raw(child_process.id() as i32);

        // Send a graceful shutdown signal (SIGINT)
        signal::kill(pid, signal::SIGINT)
            .map_err(|_| ServerError::RuntimeError("Could not stop the server".to_owned()))?;

        // Wait for the graceful window. Beyond the deadline, the process
        // will be killed.
        while child_process
            .try_wait()
            .map_err(|e| {
                ServerError::RuntimeError(format!(
                    "Could not check the server status on shutdown {e}"
                ))
            })?
            .is_none()
        {
            if Instant::now() >= deadline {
                break;
            }

            std::thread::sleep(Duration::from_millis(100));
        }

        if child_process
            .try_wait()
            .map_err(|e| {
                ServerError::RuntimeError(format!(
                    "Could not check the server status on shutdown {e}"
                ))
            })?
            .is_none()
        {
            signal::kill(pid, signal::SIGKILL).map_err(|e| {
                ServerError::ShutdownError(format!(
                    "Could not kill the process after a graceful shutdown attempt : {e}"
                ))
            })?;

            child_process
                .wait()
                .map_err(|e| ServerError::ShutdownError(format!("Post-SIGKILL error {e}")))?;
        }

        Ok(())
    }
}

impl Drop for ChildServerProcess {
    fn drop(&mut self) {
        let Some(child) = self.child_proc.as_mut() else {
            return;
        };
        let pid = Pid::from_raw(child.id() as i32);
        tracing::warn!(
            pid = child.id(),
            "dropping a live server process, killing it"
        );
        if let Err(err) = signal::kill(pid, signal::SIGKILL) {
            tracing::warn!(pid = child.id(), "could not kill the server process: {err}");
        }
        if let Err(err) = child.wait() {
            tracing::warn!(pid = child.id(), "could not reap the server process: {err}");
        }
    }
}
