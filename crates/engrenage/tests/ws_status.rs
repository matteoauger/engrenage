//! WebSocket status endpoint integration tests: authentication at upgrade
//! time and the snapshot-then-transitions contract.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::Value;
use tower::ServiceExt;

mod common;

use bridge::protocol::StatusMessage;
use common::{TestApp, app_with_session, spawn_server, ws_connect, ws_next_text};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../scripts/fixtures/fake-vs-server.sh"
);

async fn lifecycle_app() -> (TestApp, String) {
    let server = engrenage::config::ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![
            FIXTURE.to_owned(),
            "--fake-mode".to_owned(),
            "delayed-readiness".to_owned(),
        ]),
        ..engrenage::config::ServerConfig::default()
    };
    app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await
}

/// An upgrade request without a session cookie is rejected by the API
/// middleware before any upgrade happens.
#[tokio::test]
async fn ws_status_should_require_authentication() {
    let (app, _cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    let request = Request::builder()
        .method("GET")
        .uri("/api/server/ws/status")
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-version", "13")
        .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
        .body(Body::empty())
        .unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

/// A fresh connection receives the authoritative snapshot first, then the
/// transitions broadcast by the status bridge (starting → running only after
/// the fake server emits its readiness marker).
#[tokio::test]
async fn ws_status_should_send_initial_snapshot_then_transitions() {
    let (app, cookie) = lifecycle_app().await;
    common::assign_version(&app, &cookie, "1.22.7").await;

    let base = spawn_server(&app).await;
    let mut ws = ws_connect(&format!("{base}/api/server/ws/status"), Some(&cookie)).await;

    let first = ws_next_text(&mut ws).await.expect("initial snapshot");
    let message: StatusMessage = serde_json::from_str(&first).expect("protocol frame");
    let StatusMessage::Status { state, .. } = message;
    assert_eq!(state, bridge::protocol::ServerState::Stopped);
    // The snapshot carries the full status contract: assignment and
    // autostart extras included (the version was assigned above).
    let snapshot: Value = serde_json::from_str(&first).expect("json frame");
    assert_eq!(snapshot["assignedVersion"], "1.22.7");
    assert_eq!(snapshot["autostart"], "not_attempted");

    // Start the server: it must remain Starting during the fixture's delay,
    // then transition to Running once the readiness marker appears.
    let response = common::send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    let start_status: Value =
        serde_json::from_str(&common::body_string(response).await).expect("start response");
    assert_eq!(start_status["state"], "starting");
    assert_eq!(start_status["startupWarning"], false);

    let began = std::time::Instant::now();
    let mut saw_starting = false;
    loop {
        let text = ws_next_text(&mut ws).await.expect("transition broadcast");
        let message: Value = serde_json::from_str(&text).expect("protocol frame");
        saw_starting |= message["state"] == "starting";
        if message["state"] == "running" {
            break;
        }
        assert!(
            began.elapsed() < std::time::Duration::from_secs(10),
            "never reached running: {text}"
        );
    }
    assert!(saw_starting, "the server should be reported starting first");

    common::send(
        app.router.clone(),
        "POST",
        "/api/server/stop",
        None,
        Some(&cookie),
    )
    .await;
}

/// Assignment changes ride the stream even without a state transition:
/// after an assign (no supervisor state change), the convergence ticker
/// re-sends the snapshot with the new `assignedVersion`.
#[tokio::test]
async fn ws_status_should_push_assignment_without_state_change() {
    let (app, cookie) = lifecycle_app().await;
    let base = spawn_server(&app).await;
    let mut ws = ws_connect(&format!("{base}/api/server/ws/status"), Some(&cookie)).await;

    // Initial snapshot: nothing assigned.
    let first = ws_next_text(&mut ws).await.expect("initial snapshot");
    let snapshot: Value = serde_json::from_str(&first).expect("json frame");
    assert_eq!(snapshot["assignedVersion"], Value::Null);

    common::assign_version(&app, &cookie, "1.22.7").await;

    // The extras tick (1 s) converges the stream within a bounded window.
    let began = std::time::Instant::now();
    loop {
        let text = ws_next_text(&mut ws).await.expect("assignment update");
        let message: Value = serde_json::from_str(&text).expect("json frame");
        if message["assignedVersion"] == "1.22.7" {
            break;
        }
        assert!(
            began.elapsed() < std::time::Duration::from_secs(5),
            "assignment never reached the stream: {text}"
        );
    }
}
