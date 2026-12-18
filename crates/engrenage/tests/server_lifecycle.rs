//! Server lifecycle integration tests: the dashboard's server controls
//! (`/api/server/status|start|stop|restart`), boot-time autostart, and the
//! running-state guards on assignment and deletion, driven through the
//! public API against the fake Vintage Story server fixture.
//!
//! See docs/plans/m1/09-dashboard-controls.md (§8) for the acceptance list.

use axum::http::StatusCode;
use serde_json::{Value, json};

mod common;

use std::net::TcpListener;
use std::sync::Arc;

use common::{
    TestApp, app_with_session, assign_version, body_string, send, spawn_server, ws_connect,
    ws_next_text,
};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../scripts/fixtures/fake-vs-server.sh"
);

/// App wired to the fake fixture (short stop timeout so tests run fast) +
/// a seeded admin session.
async fn lifecycle_app() -> (TestApp, String) {
    lifecycle_app_with_autostart(false).await
}

/// Same, with `[server] autostart_gameserver` set to `true`.
async fn lifecycle_app_with_autostart(autostart: bool) -> (TestApp, String) {
    let server = engrenage::config::ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        autostart_gameserver: autostart,
        log_retention_months: 6,
    };
    // A throwaway upstream base: lifecycle tests never hit the network.
    app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await
}

async fn lifecycle_app_without_readiness() -> (TestApp, String) {
    let server = engrenage::config::ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![
            FIXTURE.to_owned(),
            "--fake-mode".to_owned(),
            "no-readiness".to_owned(),
        ]),
        ..engrenage::config::ServerConfig::default()
    };
    app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await
}

/// Same, with the fixture in hang mode: SIGINT is ignored, so a stop stays
/// in its graceful window until SIGKILL escalation — the case where status
/// reads used to block on the slot for the whole window.
async fn hanging_app() -> (TestApp, String) {
    let server = engrenage::config::ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![
            FIXTURE.to_owned(),
            "--fake-mode".to_owned(),
            "hang".to_owned(),
        ]),
        ..engrenage::config::ServerConfig::default()
    };
    app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await
}

/// Connect to the status WebSocket and read one frame: the authoritative
/// snapshot, parsed. (Status is WS-only — the HTTP status route was
/// removed; each helper call opens a fresh connection.)
async fn get_status(app: &TestApp, cookie: &str) -> Value {
    let base = spawn_server(app).await;
    let mut ws = ws_connect(&format!("{base}/api/server/ws/status"), Some(cookie)).await;
    let text = ws_next_text(&mut ws).await.expect("status snapshot");
    serde_json::from_str(&text).expect("status frame")
}

/// POST to a lifecycle endpoint, parsed.
async fn lifecycle(app: &TestApp, cookie: &str, action: &str) -> (StatusCode, Value) {
    let response = send(
        app.router.clone(),
        "POST",
        &format!("/api/server/{action}"),
        None,
        Some(cookie),
    )
    .await;
    let status = response.status();
    let body = serde_json::from_str(&body_string(response).await).expect("action body");
    (status, body)
}

/// Poll the status WS snapshot until `state` reaches `target` (bounded).
async fn wait_for_state(app: &TestApp, cookie: &str, target: &str, iterations: usize) -> Value {
    for _ in 0..iterations {
        let status = get_status(app, cookie).await;
        if status["state"] == target {
            return status;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!(
        "state never reached '{target}': {}",
        get_status(app, cookie).await
    );
}

#[tokio::test]
async fn status_with_nothing_assigned_is_stopped_and_null() {
    let (app, cookie) = lifecycle_app().await;
    let status = get_status(&app, &cookie).await;
    assert_eq!(status["state"], "stopped");
    assert_eq!(status["assignedVersion"], Value::Null);
}

#[tokio::test]
async fn start_without_assigned_version_is_rejected() {
    let (app, cookie) = lifecycle_app().await;
    let (status, body) = lifecycle(&app, &cookie, "start").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "server_not_configured");
}

#[tokio::test]
async fn start_reports_conflict_when_configured_port_is_in_use() {
    let port_guard = TcpListener::bind(("0.0.0.0", 0)).expect("bind occupied port");
    let port = port_guard.local_addr().expect("read occupied port").port();
    let server = engrenage::config::ServerConfig {
        port,
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..engrenage::config::ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    assign_version(&app, &cookie, "1.22.7").await;

    let (status, body) = lifecycle(&app, &cookie, "start").await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "server_port_in_use");
}

#[tokio::test]
async fn start_stop_stop_cycle() {
    let (app, cookie) = lifecycle_app().await;
    assign_version(&app, &cookie, "1.22.7").await;

    let (status, body) = lifecycle(&app, &cookie, "start").await;
    assert_eq!(status, StatusCode::OK, "start body: {body}");
    assert!(
        body["state"] == "starting" || body["state"] == "running",
        "state must be starting or already ready: {body}"
    );
    assert_eq!(body["startupWarning"], false);

    let running = wait_for_state(&app, &cookie, "running", 40).await;
    assert!(running["pid"].as_u64().unwrap() > 0, "{running}");
    assert!(running["assignedVersion"] == "1.22.7", "{running}");

    let (status, body) = lifecycle(&app, &cookie, "stop").await;
    assert_eq!(status, StatusCode::OK, "stop body: {body}");
    assert_eq!(body["state"], "stopped");

    // Stopping again is a 409, not a silent no-op.
    let (status, body) = lifecycle(&app, &cookie, "stop").await;
    assert_eq!(status, StatusCode::CONFLICT, "second stop body: {body}");
    assert_eq!(body["code"], "server_not_running");
}

#[tokio::test]
async fn live_process_without_readiness_marker_remains_starting() {
    let (app, cookie) = lifecycle_app_without_readiness().await;
    assign_version(&app, &cookie, "1.22.7").await;

    let (status, body) = lifecycle(&app, &cookie, "start").await;
    assert_eq!(status, StatusCode::OK, "start body: {body}");
    assert_eq!(body["state"], "starting");

    tokio::time::sleep(std::time::Duration::from_millis(350)).await;
    let snapshot = get_status(&app, &cookie).await;
    assert_eq!(snapshot["state"], "starting");
    assert_eq!(snapshot["startupWarning"], false);

    let (status, body) = lifecycle(&app, &cookie, "stop").await;
    assert_eq!(status, StatusCode::OK, "stop body: {body}");
    assert_eq!(body["state"], "stopped");
}

#[tokio::test]
async fn restart_cycles_back_to_running() {
    let (app, cookie) = lifecycle_app().await;
    assign_version(&app, &cookie, "1.22.7").await;

    lifecycle(&app, &cookie, "start").await;
    wait_for_state(&app, &cookie, "running", 40).await;

    let (status, body) = lifecycle(&app, &cookie, "restart").await;
    assert_eq!(status, StatusCode::OK, "restart body: {body}");
    assert!(
        body["state"] == "starting" || body["state"] == "running",
        "state must be starting or already ready: {body}"
    );
    assert_eq!(body["startupWarning"], false);

    wait_for_state(&app, &cookie, "running", 40).await;
    lifecycle(&app, &cookie, "stop").await;
}

#[tokio::test]
async fn start_while_running_is_rejected() {
    let (app, cookie) = lifecycle_app().await;
    assign_version(&app, &cookie, "1.22.7").await;

    lifecycle(&app, &cookie, "start").await;
    wait_for_state(&app, &cookie, "running", 40).await;

    let (status, body) = lifecycle(&app, &cookie, "start").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "server_running");

    lifecycle(&app, &cookie, "stop").await;
}

#[tokio::test]
async fn assign_while_running_is_rejected() {
    let (app, cookie) = lifecycle_app().await;
    assign_version(&app, &cookie, "1.22.7").await;

    lifecycle(&app, &cookie, "start").await;
    wait_for_state(&app, &cookie, "running", 40).await;

    app.db
        .with_conn_for_test(|conn| {
            conn.execute(
                "INSERT OR IGNORE INTO game_versions (name, channel, source, discovered_at)
                 VALUES ('1.22.0', 'stable', 'manual', 0)",
                [],
            )
            .unwrap();
            Ok(())
        })
        .await
        .unwrap();
    std::fs::create_dir_all(app.data_dir.join("runners/1.22.0")).unwrap();

    let response = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({ "version": "1.22.0" }).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = serde_json::from_str::<Value>(&body_string(response).await).unwrap();
    assert_eq!(body["code"], "server_running");

    lifecycle(&app, &cookie, "stop").await;
}

#[tokio::test]
async fn delete_assigned_version_while_running_is_rejected() {
    let (app, cookie) = lifecycle_app().await;
    assign_version(&app, &cookie, "1.22.7").await;

    lifecycle(&app, &cookie, "start").await;
    wait_for_state(&app, &cookie, "running", 40).await;

    let response = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = serde_json::from_str::<Value>(&body_string(response).await).unwrap();
    assert_eq!(body["code"], "server_running");

    lifecycle(&app, &cookie, "stop").await;
}

#[tokio::test]
async fn lifecycle_actions_are_audited() {
    let (app, cookie) = lifecycle_app().await;
    assign_version(&app, &cookie, "1.22.7").await;

    lifecycle(&app, &cookie, "start").await;
    wait_for_state(&app, &cookie, "running", 40).await;
    lifecycle(&app, &cookie, "stop").await;
    lifecycle(&app, &cookie, "restart").await; // NotRunning — not audited.

    let rows: Vec<(String, String)> = app
        .db
        .with_conn_for_test(|conn| {
            let mut stmt =
                conn.prepare("SELECT event, username FROM audit_log WHERE event LIKE 'server_%'")?;
            let rows = stmt
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await
        .unwrap();

    let events: Vec<&str> = rows.iter().map(|(event, _)| event.as_str()).collect();
    assert_eq!(events, ["server_start", "server_stop"]);
    assert!(
        rows.iter().all(|(_, username)| username == "admin"),
        "{rows:?}"
    );
}

/// While a stop is inside its graceful window, status reads must report
/// `stopping` promptly instead of hanging on the slot mutex for the whole
/// stop timeout (which used to pin async runtime workers).
#[tokio::test]
async fn status_reports_stopping_while_stop_is_in_flight() {
    let (app, cookie) = hanging_app().await;
    assign_version(&app, &cookie, "1.22.7").await;

    lifecycle(&app, &cookie, "start").await;
    wait_for_state(&app, &cookie, "running", 40).await;

    // The stop stays in flight for the graceful window (2s) in hang mode.
    let stop_router = app.router.clone();
    let stop_cookie = cookie.clone();
    let stop_task = tokio::spawn(async move {
        send(
            stop_router,
            "POST",
            "/api/server/stop",
            None,
            Some(&stop_cookie),
        )
        .await
    });

    // Every status read must return quickly, and `stopping` must show up
    // well before the stop completes.
    let began = std::time::Instant::now();
    let mut stopping = false;
    while began.elapsed() < std::time::Duration::from_millis(1500) {
        let call_began = std::time::Instant::now();
        let status = get_status(&app, &cookie).await;
        let call_elapsed = call_began.elapsed();
        assert!(
            call_elapsed < std::time::Duration::from_millis(500),
            "status read blocked for {call_elapsed:?} during the stop window"
        );
        if status["state"] == "stopping" {
            stopping = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(
        stopping,
        "state never showed 'stopping' during the stop window"
    );

    let response = stop_task.await.expect("stop task joins");
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn status_is_honest_after_external_death() {
    let (app, cookie) = lifecycle_app().await;
    assign_version(&app, &cookie, "1.22.7").await;

    lifecycle(&app, &cookie, "start").await;
    let running = wait_for_state(&app, &cookie, "running", 40).await;

    // Kill the fixture's child out-of-band, through its pid.
    let pid = running["pid"].as_u64().unwrap();
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(pid as i32),
        nix::sys::signal::Signal::SIGKILL,
    )
    .ok();

    // An externally killed child is a `failed` state (unexpected exit), not
    // a graceful stop — but never a stale `running`.
    wait_for_state(&app, &cookie, "failed", 40).await;

    // The finalized session lets the manager start again cleanly.
    let (start_status, _) = lifecycle(&app, &cookie, "start").await;
    assert_eq!(start_status, StatusCode::OK);
    lifecycle(&app, &cookie, "stop").await;
}

/// The external-exit supervisor clears the console session slot when the
/// process dies without engrenage having stopped it.
#[tokio::test]
async fn session_slot_should_clear_when_status_reports_stopped_or_failed() {
    let (app, cookie) = lifecycle_app().await;
    assign_version(&app, &cookie, "1.22.7").await;

    lifecycle(&app, &cookie, "start").await;
    wait_for_state(&app, &cookie, "running", 40).await;
    assert!(
        app.state.services.session.current().is_some(),
        "a started server must have a console session"
    );

    // Kill the fixture's child out-of-band, through its pid.
    let running = get_status(&app, &cookie).await;
    let pid = running["pid"].as_u64().unwrap();
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(pid as i32),
        nix::sys::signal::Signal::SIGKILL,
    )
    .ok();

    wait_for_state(&app, &cookie, "failed", 40).await;
    // Give the supervisor one poll cycle to react.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert!(
        app.state.services.session.current().is_none(),
        "the supervisor must clear the session after the process died"
    );
}

// --- boot-time autostart ---------------------------------------------------

/// Audit rows for `event`, as `username|detail` pairs (both fields
/// COALESCEd: the audit table allows NULL usernames and details).
async fn audit_rows(app: &TestApp, event: &str) -> Vec<String> {
    app.db
        .with_conn_for_test({
            let event = event.to_owned();
            move |conn| {
                let mut rows = Vec::new();
                let mut stmt = conn.prepare(
                    "SELECT COALESCE(username, '') || '|' || COALESCE(detail, '')
                     FROM audit_log WHERE event = ?1",
                )?;
                let mut found = stmt.query([event.as_str()])?;
                while let Some(row) = found.next()? {
                    rows.push(row.get::<_, String>(0)?);
                }
                Ok(rows)
            }
        })
        .await
        .unwrap()
}

/// The flag is off: the hook returns without touching the server, the
/// status reports `not_attempted`, and no audit row appears.
#[tokio::test]
async fn autostart_disabled_leaves_the_server_stopped() {
    let (app, cookie) = lifecycle_app_with_autostart(false).await;

    engrenage::lifecycle::autostart::autostart_if_enabled(Arc::clone(&app.state)).await;

    let status = get_status(&app, &cookie).await;
    assert_eq!(status["state"], "stopped");
    assert_eq!(status["autostart"], "not_attempted");
    assert_eq!(status["autostartMessage"], Value::Null);
    assert!(
        audit_rows(&app, "server_start").await.is_empty(),
        "disabled autostart must not record an audit row"
    );
}

/// The flag is on but nothing is assigned: the start is skipped, the
/// status says so, and no audit row appears.
#[tokio::test]
async fn autostart_without_an_assigned_version_is_skipped() {
    let (app, cookie) = lifecycle_app_with_autostart(true).await;

    engrenage::lifecycle::autostart::autostart_if_enabled(Arc::clone(&app.state)).await;

    let status = get_status(&app, &cookie).await;
    assert_eq!(status["state"], "stopped");
    assert_eq!(status["autostart"], "skipped_no_version");
    assert_eq!(status["autostartMessage"], Value::Null);
    assert!(
        audit_rows(&app, "server_start").await.is_empty(),
        "a skipped start must not record an audit row"
    );
}

/// The flag is on and a version is assigned: the server actually boots,
/// the status reports `started`, and the start is recorded in the audit
/// log under the `system` actor.
#[tokio::test]
async fn autostart_starts_the_assigned_version_and_records_the_audit_row() {
    let (app, cookie) = lifecycle_app_with_autostart(true).await;
    assign_version(&app, &cookie, "1.22.7").await;

    engrenage::lifecycle::autostart::autostart_if_enabled(Arc::clone(&app.state)).await;

    let status = wait_for_state(&app, &cookie, "running", 40).await;
    assert_eq!(status["assignedVersion"], "1.22.7");
    assert_eq!(status["autostart"], "started");
    assert_eq!(
        audit_rows(&app, "server_start").await,
        vec!["system|autostart".to_owned()]
    );

    // Leave the app clean: stop the fixture so the test process exits
    // promptly.
    let (code, _) = lifecycle(&app, &cookie, "stop").await;
    assert_eq!(code, StatusCode::OK);
}

/// The flag is on and an assigned version's runner folder is missing: the
/// start attempt fails, the status reports `failed` with the technical
/// message, and the server stays down.
#[tokio::test]
async fn autostart_with_a_missing_runner_folder_fails() {
    let (app, cookie) = lifecycle_app_with_autostart(true).await;

    // Seed the assignment directly (the API refuses versions whose
    // runner folder is not on disk) without creating the folder.
    app.db
        .with_conn_for_test(|conn| {
            conn.execute(
                "INSERT OR IGNORE INTO game_versions (name, channel, source, discovered_at)
                 VALUES ('1.22.7', 'stable', 'manual', 0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT OR IGNORE INTO server_settings (id, current_version, updated_at)
                 VALUES (1, '1.22.7', 0)",
                [],
            )
            .unwrap();
            Ok(())
        })
        .await
        .unwrap();

    engrenage::lifecycle::autostart::autostart_if_enabled(Arc::clone(&app.state)).await;

    let status = get_status(&app, &cookie).await;
    assert_eq!(status["state"], "stopped");
    assert_eq!(status["autostart"], "failed");
    assert!(
        status["autostartMessage"]
            .as_str()
            .is_some_and(|message| !message.is_empty()),
        "a failed autostart must carry its technical message"
    );
    assert!(
        audit_rows(&app, "server_start").await.is_empty(),
        "a failed start must not record an audit row"
    );
}
