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
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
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
/// transitions broadcast by the status bridge (starting → running here).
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

    // Start the server: the connection must observe Starting → Running.
    common::send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;

    let began = std::time::Instant::now();
    loop {
        let text = ws_next_text(&mut ws).await.expect("transition broadcast");
        let message: Value = serde_json::from_str(&text).expect("protocol frame");
        if message["state"] == "running" {
            break;
        }
        assert!(
            began.elapsed() < std::time::Duration::from_secs(10),
            "never reached running: {text}"
        );
    }

    common::send(
        app.router.clone(),
        "POST",
        "/api/server/stop",
        None,
        Some(&cookie),
    )
    .await;
}
