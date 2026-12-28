//! Integration tests for `ChildServerProcess`, run against the fake Vintage
//! Story server fixture (`scripts/fixtures/fake-vs-server.sh`).

use nix::sys::signal;
use nix::unistd::Pid;
use std::os::fd::{AsFd, AsRawFd};
use std::path::Path;
use std::time::{Duration, Instant};
use system::config::ProcessConfig;
use system::error::ProcessError;
use system::process::{ChildServerProcess, ProcessStatus};
use tempfile::TempDir;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../scripts/fixtures/fake-vs-server.sh"
);

/// Builds a test config around a fresh temp dir.
fn test_config(
    tmp: &TempDir,
    child_command: Option<Vec<String>>,
    stop_timeout: Duration,
) -> ProcessConfig {
    ProcessConfig {
        // These fixtures do not bind a game port; zero keeps parallel tests
        // independent of each other and of a local Vintage Story server.
        port: Some(0),
        runner_dir: tmp.path().join("runners"),
        data_dir: tmp.path().join("data"),
        log_path: None,
        stop_timeout,
        child_command,
    }
}

/// Builds a test server whose child is the committed fixture itself — never a
/// fresh copy, so nothing is freshly-written at spawn time (see the
/// `child_command` config override).
fn make_server(mode: Option<&str>, stop_timeout: Duration) -> (TempDir, ChildServerProcess) {
    let tmp = tempfile::tempdir().expect("temp dir");
    let mut argv = vec![FIXTURE.to_string()];
    if let Some(mode) = mode {
        argv.push("--fake-mode".to_owned());
        argv.push(mode.to_owned());
    }
    let config = test_config(&tmp, Some(argv), stop_timeout);
    (tmp, ChildServerProcess::new(config))
}

async fn wait_for_status(
    process: &mut ChildServerProcess,
    target: &dyn Fn(&ProcessStatus) -> bool,
    timeout: Duration,
) -> ProcessStatus {
    let deadline = Instant::now() + timeout;
    loop {
        let status = process.status().expect("status");
        if target(&status) {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "status never reached target, last: {status:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn assert_running(status: &ProcessStatus) -> bool {
    matches!(status, ProcessStatus::Running { .. })
}

/// Waits until the fixture log contains `needle`.
async fn wait_for_log(log: &std::path::Path, needle: &str, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        let contents = std::fs::read_to_string(log).unwrap_or_default();
        if contents.contains(needle) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{needle:?} never appeared in {:?}: {contents}",
            log
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Waits until the fixture is past its bash bootstrap and "ready" (readiness
/// marker in its log). Stopping a not-yet-ready process can kill it with the
/// default signal disposition — true-to-life, but not what these tests
/// exercise.
async fn wait_until_ready(data_dir: &std::path::Path, timeout: Duration) {
    wait_for_log(
        &data_dir.join("Logs/server-main.log"),
        "Dedicated Server now running",
        timeout,
    )
    .await;
}

#[tokio::test]
async fn started_server_should_report_running() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().await.expect("start");

    let status = wait_for_status(&mut process, &assert_running, Duration::from_secs(2)).await;
    let ProcessStatus::Running { pid, .. } = status else {
        panic!("expected Running, got {status:?}")
    };
    assert!(pid > 0);

    // Leave nothing behind for the test runner.
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3)).await;
    process.stop().await.expect("stop");
}

#[tokio::test]
async fn sent_command_should_be_acked_in_log() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().await.expect("start");
    process.send_command("/help").await.expect("send");

    wait_for_log(
        &tmp.path().join("data/Logs/server-main.log"),
        "ack: /help",
        Duration::from_secs(3),
    )
    .await;

    process.stop().await.expect("stop");
}

#[tokio::test]
async fn configured_log_path_should_be_passed_to_child() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let log_path = tmp.path().join("persistent-logs/run-1");
    let config = ProcessConfig {
        port: Some(0),
        runner_dir: tmp.path().join("runners"),
        data_dir: tmp.path().join("data"),
        log_path: Some(log_path.clone()),
        stop_timeout: Duration::from_secs(2),
        child_command: Some(vec![FIXTURE.to_owned()]),
    };
    let mut process = ChildServerProcess::new(config);

    process.start().await.expect("start");
    wait_for_log(
        &log_path.join("server-main.log"),
        "Dedicated Server now running",
        Duration::from_secs(3),
    )
    .await;
    process.stop().await.expect("stop");
}

#[tokio::test]
async fn runner_placeholder_and_absolute_data_path_reach_the_child() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let runner_dir = tmp.path().join("runners/1.22.8");
    std::fs::create_dir_all(&runner_dir).expect("runner directory");
    let args_path = tmp.path().join("child-args.txt");
    let executable = runner_dir.join("launcher.sh");
    std::fs::write(
        &executable,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$0\" \"$@\" > '{}'\n",
            args_path.display()
        ),
    )
    .expect("write launcher");
    let mut permissions = std::fs::metadata(&executable)
        .expect("launcher metadata")
        .permissions();
    use std::os::unix::fs::PermissionsExt;
    permissions.set_mode(0o755);
    std::fs::set_permissions(&executable, permissions).expect("make launcher executable");

    let config = ProcessConfig {
        port: Some(0),
        runner_dir: runner_dir.clone(),
        data_dir: tmp.path().join("server_data"),
        log_path: None,
        stop_timeout: Duration::from_secs(2),
        child_command: Some(vec!["{runner_dir}/launcher.sh".to_owned()]),
    };
    let mut process = ChildServerProcess::new(config);
    process.start().await.expect("start configured launcher");

    let deadline = Instant::now() + Duration::from_secs(2);
    while !args_path.exists() {
        assert!(Instant::now() < deadline, "launcher did not write its args");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let args = std::fs::read_to_string(args_path).expect("read child args");
    let args: Vec<_> = args.lines().collect();
    assert_eq!(
        args[0],
        runner_dir.join("launcher.sh").to_string_lossy().as_ref()
    );
    assert_eq!(args[1], "--dataPath");
    assert_eq!(
        args[2],
        tmp.path().join("server_data").to_string_lossy().as_ref()
    );
    assert!(std::path::Path::new(args[2]).is_absolute());
}

#[tokio::test]
async fn stop_should_be_graceful_and_clear_state() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().await.expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3)).await;

    let began = Instant::now();
    process.stop().await.expect("stop");
    let elapsed = began.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "graceful stop must not wait for the deadline, took {elapsed:?}"
    );

    assert!(matches!(process.status().unwrap(), ProcessStatus::Stopped));
    assert!(matches!(
        process.stop().await,
        Err(ProcessError::NotRunning)
    ));
}

#[tokio::test]
async fn restart_should_bring_server_back_running() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().await.expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3)).await;
    process.restart().await.expect("restart");

    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3)).await;
    wait_for_status(&mut process, &assert_running, Duration::from_secs(2)).await;

    process.stop().await.expect("stop");
}

#[tokio::test]
async fn missing_runner_should_be_rejected() {
    // Default launch path (no `child_command`): the runner executable must
    // exist.
    let tmp = tempfile::tempdir().expect("temp dir");
    let mut process = ChildServerProcess::new(test_config(&tmp, None, Duration::from_secs(2)));

    assert!(matches!(
        process.start().await,
        Err(ProcessError::RunnerNotFound)
    ));
}

#[tokio::test]
async fn start_should_be_rejected_when_configured_port_is_in_use() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let port_guard = std::net::TcpListener::bind(("0.0.0.0", 0)).expect("bind occupied port");
    let port = port_guard.local_addr().expect("read occupied port").port();
    let config = ProcessConfig {
        port: Some(port),
        runner_dir: tmp.path().join("runners"),
        data_dir: tmp.path().join("data"),
        log_path: None,
        stop_timeout: Duration::from_secs(2),
        child_command: Some(vec![FIXTURE.to_owned()]),
    };
    let mut process = ChildServerProcess::new(config);

    let error = process
        .start()
        .await
        .expect_err("occupied port must reject start");

    assert!(matches!(error, ProcessError::PortInUse(actual) if actual == port));
}

/// A stub child exiting non-zero must be finalized through the status read:
/// the session state is cleared and the failure is surfaced.
#[tokio::test]
async fn status_should_report_failed_when_child_exits_unexpectedly() {
    let (_tmp, mut process) = make_server(Some("crash"), Duration::from_secs(2));
    // Spawning succeeds even though the script exits immediately.
    process.start().await.expect("spawn");

    let status = wait_for_status(
        &mut process,
        &|s| matches!(s, ProcessStatus::Failed { .. }),
        Duration::from_secs(2),
    )
    .await;
    let ProcessStatus::Failed { message } = status else {
        panic!("expected Failed, got {status:?}")
    };
    assert!(message.contains("exit code"));
}

/// A stub child ignoring SIGINT must still be stopped: past the configured
/// deadline the stop escalates to SIGKILL, and the session state is cleared.
#[tokio::test]
async fn graceful_stop_should_escalate_to_sigkill_past_stop_timeout() {
    let (tmp, mut process) = make_server(Some("hang"), Duration::from_secs(1));
    process.start().await.expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3)).await;

    let began = Instant::now();
    process.stop().await.expect("stop escalates");
    let elapsed = began.elapsed();
    assert!(
        elapsed >= Duration::from_millis(900),
        "escalation must wait the full configured deadline, took {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "escalation must use the configured timeout, not the old 20s, took {elapsed:?}"
    );

    assert!(matches!(process.status().unwrap(), ProcessStatus::Stopped));
}

/// The file identity the console bridge compares across polls (see
/// `bridge::console`): `(dev, ino, birth time)` from `statx`. Inode numbers
/// alone are not a valid expectation — ext4 reuses just-freed ones (the CI
/// runners proved it) — the birth time is what survives a delete-and-
/// recreate and drives the bridge's reset decision.
fn capture_identity(path: &Path) -> (u64, u64, (i64, u32)) {
    let file = std::fs::File::open(path).expect("opening the capture for its identity");
    // SAFETY: `st` is a plain-C struct zero-initialized before the call;
    // the fd comes from a live `File`; the empty pathname is only valid
    // with `AT_EMPTY_PATH` (stats the descriptor itself); the fields are
    // only read after a success return.
    let mut st: libc::statx = unsafe { std::mem::zeroed() };
    let rc = unsafe {
        libc::statx(
            file.as_fd().as_raw_fd(),
            c"".as_ptr(),
            libc::AT_EMPTY_PATH,
            libc::STATX_BASIC_STATS | libc::STATX_BTIME,
            &mut st,
        )
    };
    assert_eq!(rc, 0, "statx must be available on the test filesystem");
    assert_ne!(
        st.stx_mask & libc::STATX_BTIME,
        0,
        "the test filesystem must report btime"
    );
    (
        (u64::from(st.stx_dev_major) << 32) | u64::from(st.stx_dev_minor),
        st.stx_ino,
        (st.stx_btime.tv_sec, st.stx_btime.tv_nsec),
    )
}

/// Every start must delete and recreate the console capture file so the
/// bridge sees a fresh file identity (inode *and* birth time): that is the
/// reset signal that survives a new session outgrowing the old file size
/// between polls — and inode reuse notwithstanding.
#[tokio::test]
async fn start_should_give_the_console_capture_a_fresh_identity() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    let console_log = tmp.path().join("data/Logs/manager-console.out");

    process.start().await.expect("first start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3)).await;
    let first = capture_identity(&console_log);

    process.stop().await.expect("stop");

    process.start().await.expect("second start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3)).await;
    let second = capture_identity(&console_log);

    assert_ne!(
        first, second,
        "the console capture must be recreated, not truncated, per start"
    );

    process.stop().await.expect("final stop");
}

#[tokio::test]
async fn double_start_should_be_rejected() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().await.expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3)).await;

    assert!(matches!(
        process.start().await,
        Err(ProcessError::AlreadyRunning)
    ));

    process.stop().await.expect("stop");
}

#[tokio::test]
async fn typed_stop_command_should_converge_to_stopped() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().await.expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3)).await;

    // The /stop command via the command API: the state machine converges
    // once the server exits, without a manager-initiated stop.
    process.send_command("/stop").await.expect("send");
    wait_for_status(
        &mut process,
        &|s| matches!(s, ProcessStatus::Stopped),
        Duration::from_secs(3),
    )
    .await;

    // The observed exit finalized the session state: no child handle left.
    assert!(matches!(
        process.stop().await,
        Err(ProcessError::NotRunning)
    ));
}

/// A console-typed /stop (terminal passthrough) marks the stopping phase
/// like the command API does: status reports `Stopping` while the child
/// exits, then converges to `Stopped` without a manager-initiated stop.
#[tokio::test]
async fn console_typed_stop_should_report_stopping_and_converge_to_stopped() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().await.expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3)).await;

    process
        .console_write("/stop\n")
        .await
        .expect("console write");

    // The phase is marked as soon as the line was delivered; the fixture
    // takes ~300ms to exit, so `Stopping` is observable.
    wait_for_status(
        &mut process,
        &|s| matches!(s, ProcessStatus::Stopping),
        Duration::from_secs(2),
    )
    .await;
    wait_for_status(
        &mut process,
        &|s| matches!(s, ProcessStatus::Stopped),
        Duration::from_secs(3),
    )
    .await;

    // The observed exit finalized the session state: no child handle left.
    assert!(matches!(
        process.stop().await,
        Err(ProcessError::NotRunning)
    ));
}

/// A broken stdin pipe must surface as the typed `Io` variant, not a
/// stringly `RuntimeError`.
#[tokio::test]
async fn send_command_should_propagate_io_error_as_io_variant() {
    // close-stdin mode: the child closes its stdin and stays alive, so the
    // supervisor's write fails with EPIPE although the process still runs.
    let (tmp, mut process) = make_server(Some("close-stdin"), Duration::from_millis(500));
    process.start().await.expect("start");

    wait_for_log(
        &tmp.path().join("data/Logs/server-main.log"),
        "stdin closed (fake)",
        Duration::from_secs(3),
    )
    .await;

    assert!(matches!(
        process.send_command("/stop").await,
        Err(ProcessError::Io(_))
    ));
}

/// A failed write must not leave the stopping phase behind.
#[tokio::test]
async fn failed_send_command_should_not_report_stopping() {
    // close-stdin mode: the child closes its stdin and stays alive, so the
    // supervisor's write fails with EPIPE although the process still runs.
    let (tmp, mut process) = make_server(Some("close-stdin"), Duration::from_millis(500));
    process.start().await.expect("start");

    wait_for_log(
        &tmp.path().join("data/Logs/server-main.log"),
        "stdin closed (fake)",
        Duration::from_secs(3),
    )
    .await;
    let _ = process.send_command("/stop").await;

    // The process is alive, so status keeps reporting running.
    wait_for_status(&mut process, &assert_running, Duration::from_secs(2)).await;
    assert!(matches!(
        process.status().unwrap(),
        ProcessStatus::Running { .. }
    ));

    process.stop().await.expect("stop");
}

/// A failed console write (mirror of the command-API guarantee) must not
/// leave the stopping phase behind either.
#[tokio::test]
async fn failed_console_write_should_not_report_stopping() {
    // close-stdin mode: the child closes its stdin and stays alive, so the
    // passthrough's write fails with EPIPE although the process still runs.
    let (tmp, mut process) = make_server(Some("close-stdin"), Duration::from_millis(500));
    process.start().await.expect("start");

    wait_for_log(
        &tmp.path().join("data/Logs/server-main.log"),
        "stdin closed (fake)",
        Duration::from_secs(3),
    )
    .await;
    let _ = process.console_write("/stop\n").await;

    // The process is alive, so status keeps reporting running.
    wait_for_status(&mut process, &assert_running, Duration::from_secs(2)).await;
    assert!(matches!(
        process.status().unwrap(),
        ProcessStatus::Running { .. }
    ));

    process.stop().await.expect("stop");
}

#[tokio::test]
async fn commands_should_be_guarded() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));

    assert!(matches!(
        process.send_command("/help").await,
        Err(ProcessError::NotRunning)
    ));

    process.start().await.expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3)).await;
    assert!(matches!(
        process.send_command("").await,
        Err(ProcessError::CommandError(_))
    ));

    process.stop().await.expect("stop");
}

/// Dropping a live process kills it (SIGKILL) instead of orphaning it. The
/// reaping is delegated to tokio's process driver, so the pid lingers as a
/// zombie only until the driver gets a chance to poll.
#[tokio::test]
async fn drop_should_kill_a_live_child() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().await.expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3)).await;
    let status = process.status().expect("status");
    let ProcessStatus::Running { pid, .. } = status else {
        panic!("expected Running, got {status:?}")
    };

    drop(process);

    // The pid must be gone (not a zombie) once tokio's driver reaped the
    // orphan; the sleeps below yield to the driver so reaping can happen.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match signal::kill(Pid::from_raw(pid as i32), None) {
            Err(nix::errno::Errno::ESRCH) => break,
            _ => {
                assert!(
                    Instant::now() < deadline,
                    "pid {pid} was not reaped after the drop"
                );
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }

    // The kill was a SIGKILL: the graceful marker never appeared.
    let log =
        std::fs::read_to_string(tmp.path().join("data/Logs/server-main.log")).expect("console log");
    assert!(log.contains("Dedicated Server now running"));
    assert!(!log.contains("Server stopped (fake)."));
}
