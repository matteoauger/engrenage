//! Integration tests for `ChildServerProcess`, run against the fake Vintage
//! Story server fixture (`scripts/fixtures/fake-vs-server.sh`).

use gameserver::config::ServerConfig;
use gameserver::error::ServerError;
use gameserver::process::{ChildServerProcess, ServerProcess, ServerStatus};
use nix::sys::signal;
use nix::unistd::Pid;
use std::time::{Duration, Instant};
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
) -> ServerConfig {
    ServerConfig {
        port: Some(42420),
        runner_dir: tmp.path().join("runners").display().to_string(),
        data_dir: tmp.path().join("data").display().to_string(),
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

fn wait_for_status(
    process: &mut ChildServerProcess,
    target: &dyn Fn(&ServerStatus) -> bool,
    timeout: Duration,
) -> ServerStatus {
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
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn assert_running(status: &ServerStatus) -> bool {
    matches!(status, ServerStatus::Running { .. })
}

/// Waits until the fixture log contains `needle`.
fn wait_for_log(log: &std::path::Path, needle: &str, timeout: Duration) {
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
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Waits until the fixture is past its bash bootstrap and "ready" (readiness
/// marker in its log). Stopping a not-yet-ready process can kill it with the
/// default signal disposition — true-to-life, but not what these tests
/// exercise.
fn wait_until_ready(data_dir: &std::path::Path, timeout: Duration) {
    wait_for_log(
        &data_dir.join("Logs/server-main.log"),
        "Dedicated Server now running",
        timeout,
    );
}

#[test]
fn start_makes_status_running() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().expect("start");

    let status = wait_for_status(&mut process, &assert_running, Duration::from_secs(2));
    let ServerStatus::Running { pid, .. } = status else {
        panic!("expected Running, got {status:?}")
    };
    assert!(pid > 0);

    // Leave nothing behind for the test runner.
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3));
    process.stop().expect("stop");
}

#[test]
fn sent_command_is_acked_in_log() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().expect("start");
    process.send_command("/help").expect("send");

    wait_for_log(
        &tmp.path().join("data/Logs/server-main.log"),
        "ack: /help",
        Duration::from_secs(3),
    );

    process.stop().expect("stop");
}

#[test]
fn stop_is_graceful_and_clears_state() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3));

    let began = Instant::now();
    process.stop().expect("stop");
    let elapsed = began.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "graceful stop must not wait for the deadline, took {elapsed:?}"
    );

    assert!(matches!(process.status().unwrap(), ServerStatus::Stopped));
    assert!(matches!(process.stop(), Err(ServerError::NotRunning)));
}

#[test]
fn restart_bring_server_back_running() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3));
    process.restart().expect("restart");

    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3));
    wait_for_status(&mut process, &assert_running, Duration::from_secs(2));

    process.stop().expect("stop");
}

#[test]
fn missing_runner_is_rejected() {
    // Default launch path (no `child_command`): the runner executable must
    // exist.
    let tmp = tempfile::tempdir().expect("temp dir");
    let mut process = ChildServerProcess::new(test_config(&tmp, None, Duration::from_secs(2)));

    assert!(matches!(process.start(), Err(ServerError::RunnerNotFound)));
}

#[test]
fn crash_mode_reports_failed() {
    let (_tmp, mut process) = make_server(Some("crash"), Duration::from_secs(2));
    // Spawning succeeds even though the script exits immediately.
    process.start().expect("spawn");

    let status = wait_for_status(
        &mut process,
        &|s| matches!(s, ServerStatus::Failed { .. }),
        Duration::from_secs(2),
    );
    let ServerStatus::Failed { message } = status else {
        panic!("expected Failed, got {status:?}")
    };
    assert!(message.contains("exit code"));
}

#[test]
fn hang_mode_escalates_to_sigkill() {
    let (tmp, mut process) = make_server(Some("hang"), Duration::from_secs(1));
    process.start().expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3));

    let began = Instant::now();
    process.stop().expect("stop escalates");
    let elapsed = began.elapsed();
    assert!(
        elapsed >= Duration::from_millis(900),
        "escalation must wait the full configured deadline, took {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "escalation must use the configured timeout, not the old 20s, took {elapsed:?}"
    );

    assert!(matches!(process.status().unwrap(), ServerStatus::Stopped));
}

#[test]
fn double_start_is_rejected() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3));

    assert!(matches!(process.start(), Err(ServerError::AlreadyRunning)));

    process.stop().expect("stop");
}

#[test]
fn typed_stop_command_converges_to_stopped() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3));

    // Console-typed /stop: passed through verbatim; the state machine
    // converges once the server exits, without a manager-initiated stop.
    process.send_command("/stop").expect("send");
    wait_for_status(
        &mut process,
        &|s| matches!(s, ServerStatus::Stopped),
        Duration::from_secs(3),
    );

    // The observed exit finalized the session state: no child handle left.
    assert!(matches!(process.stop(), Err(ServerError::NotRunning)));
}

#[test]
fn failed_stop_command_does_not_report_stopping() {
    // close-stdin mode: the child closes its stdin and stays alive, so the
    // supervisor's write fails with EPIPE although the process still runs.
    let (tmp, mut process) = make_server(Some("close-stdin"), Duration::from_millis(500));
    process.start().expect("start");

    wait_for_log(
        &tmp.path().join("data/Logs/server-main.log"),
        "stdin closed (fake)",
        Duration::from_secs(3),
    );

    assert!(matches!(
        process.send_command("/stop"),
        Err(ServerError::RuntimeError(_))
    ));

    // A failed write must not leave the `stopping` phase behind: the
    // process is alive, so status keeps reporting running.
    wait_for_status(&mut process, &assert_running, Duration::from_secs(2));
    assert!(matches!(
        process.status().unwrap(),
        ServerStatus::Running { .. }
    ));

    process.stop().expect("stop");
}

#[test]
fn commands_are_guarded() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));

    assert!(matches!(
        process.send_command("/help"),
        Err(ServerError::NotRunning)
    ));

    process.start().expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3));
    assert!(matches!(
        process.send_command(""),
        Err(ServerError::CommandError(_))
    ));

    process.stop().expect("stop");
}

/// Dropping a live process kills it (SIGKILL, reaped) instead of orphaning
/// it: the pid is gone entirely right after the drop, and the fixture never
/// got to write its graceful shutdown marker.
#[test]
fn drop_kills_a_live_child() {
    let (tmp, mut process) = make_server(None, Duration::from_secs(2));
    process.start().expect("start");
    wait_until_ready(tmp.path().join("data").as_path(), Duration::from_secs(3));
    let status = process.status().expect("status");
    let ServerStatus::Running { pid, .. } = status else {
        panic!("expected Running, got {status:?}")
    };

    drop(process);

    // `Drop` reaps the child through `wait()`: the pid must be gone (not a
    // zombie) as soon as the drop returns.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match signal::kill(Pid::from_raw(pid as i32), None) {
            Err(nix::errno::Errno::ESRCH) => break,
            _ => {
                assert!(
                    Instant::now() < deadline,
                    "pid {pid} was not reaped after the drop"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    // The kill was a SIGKILL: the graceful marker never appeared.
    let log =
        std::fs::read_to_string(tmp.path().join("data/Logs/server-main.log")).expect("console log");
    assert!(log.contains("Dedicated Server now running"));
    assert!(!log.contains("Server stopped (fake)."));
}
