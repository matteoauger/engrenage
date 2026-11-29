//! WebSocket console endpoint integration tests: session announcements,
//! history replay, live output, verbatim input and error policies — all
//! against the fake Vintage Story server fixture through a real HTTP
//! upgrade.

use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use bridge::protocol::{ConsoleMessage, SessionState};
use tower::ServiceExt;

mod common;

use common::{
    TestApp, WsStream, app_with_session, spawn_server, ws_connect, ws_next_text, ws_send,
};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../scripts/fixtures/fake-vs-server.sh"
);

async fn console_app() -> (TestApp, String) {
    let server = engrenage::config::ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..engrenage::config::ServerConfig::default()
    };
    app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await
}

/// An upgrade request without a session cookie is rejected before any
/// upgrade happens.
#[tokio::test]
async fn ws_console_should_require_authentication() {
    let (app, _cookie) = console_app().await;

    let request = Request::builder()
        .method("GET")
        .uri("/api/server/ws/console")
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-version", "13")
        .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
        .body(Body::empty())
        .unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

/// A console connection before any server start announces a stopped
/// session (no `startedAt`).
#[tokio::test]
async fn ws_console_should_report_stopped_session_before_any_start() {
    let (app, cookie) = console_app().await;
    let base = spawn_server(&app).await;

    let mut ws = ws_connect(&format!("{base}/api/server/ws/console"), Some(&cookie)).await;
    let first = ws_next_text(&mut ws).await.expect("first frame");
    let message: ConsoleMessage = serde_json::from_str(&first).expect("protocol frame");
    assert_eq!(
        message,
        ConsoleMessage::Session {
            state: SessionState::Stopped,
            started_at: None,
        }
    );
}

/// Connect after the server started: `Started` with a timestamp, history
/// replay containing the fixture's startup lines, the empty terminator,
/// then live output flowing for a provoked command.
#[tokio::test]
async fn ws_console_should_stream_history_then_live_output_on_late_connect() {
    let (app, cookie) = console_app().await;
    common::assign_version(&app, &cookie, "1.22.7").await;

    common::send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    // Let the fixture flush its startup lines into the capture file.
    tokio::time::sleep(Duration::from_millis(300)).await;

    let base = spawn_server(&app).await;
    let mut ws = ws_connect(&format!("{base}/api/server/ws/console"), Some(&cookie)).await;

    // `Started` with a timestamp, then the history replay up to the empty
    // terminator (both consumed by the helper).
    let history = read_history(&mut ws).await;
    assert!(
        history.contains("Vintage Story Server 1.22.7"),
        "history must contain the fixture startup lines: {history:?}"
    );

    // After the terminator, live output flows.
    ws_send(
        &mut ws,
        &serde_json::to_string(&bridge::protocol::ConsoleInput::Input {
            data: "late-connect\n".to_owned(),
        })
        .unwrap(),
    )
    .await;
    let output = read_until(&mut ws, |message| {
        matches!(message, ConsoleMessage::Output { data, .. } if data.contains("ack: late-connect"))
    })
    .await;
    assert!(matches!(output, ConsoleMessage::Output { .. }));

    common::send(
        app.router.clone(),
        "POST",
        "/api/server/stop",
        None,
        Some(&cookie),
    )
    .await;
}

/// Console input is verbatim stdin passthrough: the fixture answers every
/// line with `ack: <line>` on stdout.
#[tokio::test]
async fn ws_console_should_forward_input_to_child_stdin() {
    let (app, cookie) = started_console().await;
    let base = spawn_server(&app).await;

    let mut ws = ws_connect(&format!("{base}/api/server/ws/console"), Some(&cookie)).await;
    let _ = read_history(&mut ws).await;

    ws_send(
        &mut ws,
        &serde_json::to_string(&bridge::protocol::ConsoleInput::Input {
            data: "echo-test\n".to_owned(),
        })
        .unwrap(),
    )
    .await;

    let found = read_until(&mut ws, |message| {
        matches!(message, ConsoleMessage::Output { data, .. } if data.contains("ack: echo-test"))
    })
    .await;
    assert!(matches!(found, ConsoleMessage::Output { .. }));
}

/// Frames larger than the input bound are rejected with an `Error` frame
/// and the connection stays usable.
#[tokio::test]
async fn ws_console_should_reject_oversized_input_with_error_and_keep_connection() {
    let (app, cookie) = started_console().await;
    let base = spawn_server(&app).await;

    let mut ws = ws_connect(&format!("{base}/api/server/ws/console"), Some(&cookie)).await;
    let _ = read_history(&mut ws).await;

    ws_send(
        &mut ws,
        &serde_json::to_string(&bridge::protocol::ConsoleInput::Input {
            data: "x".repeat(4097),
        })
        .unwrap(),
    )
    .await;
    let error = read_until(&mut ws, |message| {
        matches!(message, ConsoleMessage::Error { .. })
    })
    .await;
    let ConsoleMessage::Error { message } = error else {
        unreachable!("filtered by read_until")
    };
    assert!(message.contains("too large"), "{message}");

    // The connection survived: a normal input still reaches the server.
    ws_send(
        &mut ws,
        &serde_json::to_string(&bridge::protocol::ConsoleInput::Input {
            data: "after-big\n".to_owned(),
        })
        .unwrap(),
    )
    .await;
    let found = read_until(&mut ws, |message| {
        matches!(message, ConsoleMessage::Output { data, .. } if data.contains("ack: after-big"))
    })
    .await;
    assert!(matches!(found, ConsoleMessage::Output { .. }));
}

/// Malformed frames get an `Error` reply and the connection stays open.
#[tokio::test]
async fn ws_console_should_keep_connection_open_on_malformed_frame() {
    let (app, cookie) = started_console().await;
    let base = spawn_server(&app).await;

    let mut ws = ws_connect(&format!("{base}/api/server/ws/console"), Some(&cookie)).await;
    let _ = read_history(&mut ws).await;

    ws_send(&mut ws, "this is not json").await;
    read_until(&mut ws, |message| {
        matches!(message, ConsoleMessage::Error { .. })
    })
    .await;

    ws_send(
        &mut ws,
        &serde_json::to_string(&bridge::protocol::ConsoleInput::Input {
            data: "still-alive\n".to_owned(),
        })
        .unwrap(),
    )
    .await;
    let found = read_until(&mut ws, |message| {
        matches!(message, ConsoleMessage::Output { data, .. } if data.contains("ack: still-alive"))
    })
    .await;
    assert!(matches!(found, ConsoleMessage::Output { .. }));
}

/// When the server stops, the attached terminal receives the `Stopped`
/// session announcement.
#[tokio::test]
async fn ws_console_should_announce_stopped_when_server_stops() {
    let (app, cookie) = started_console().await;
    let base = spawn_server(&app).await;

    let mut ws = ws_connect(&format!("{base}/api/server/ws/console"), Some(&cookie)).await;
    let _ = read_history(&mut ws).await;

    common::send(
        app.router.clone(),
        "POST",
        "/api/server/stop",
        None,
        Some(&cookie),
    )
    .await;

    let announcement = read_until(&mut ws, |message| {
        matches!(
            message,
            ConsoleMessage::Session {
                state: SessionState::Stopped,
                ..
            }
        )
    })
    .await;
    assert_eq!(
        announcement,
        ConsoleMessage::Session {
            state: SessionState::Stopped,
            started_at: None,
        }
    );
}

// --- helpers ---------------------------------------------------------------

/// An app with the fixture assigned, started and running, ready for a
/// console connection.
async fn started_console() -> (TestApp, String) {
    let (app, cookie) = console_app().await;
    common::assign_version(&app, &cookie, "1.22.7").await;
    common::send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    // Let the fixture flush its startup lines into the capture file.
    tokio::time::sleep(Duration::from_millis(300)).await;
    (app, cookie)
}

/// Read the history replay of an attached console: the leading `Started`
/// announcement, then ordered `History` chunks up to (and excluding) the
/// empty terminator.
async fn read_history(ws: &mut WsStream) -> String {
    let announcement = ws_next_text(ws).await.expect("session announcement");
    let message: ConsoleMessage = serde_json::from_str(&announcement).expect("protocol frame");
    assert!(
        matches!(
            &message,
            ConsoleMessage::Session {
                state: SessionState::Started,
                started_at: Some(_),
            }
        ),
        "expected a Started announcement, got {message:?}"
    );

    let mut history = String::new();
    loop {
        let text = ws_next_text(ws).await.expect("history frame");
        let message: ConsoleMessage = serde_json::from_str(&text).expect("protocol frame");
        match message {
            ConsoleMessage::History { data } if data.is_empty() => return history,
            ConsoleMessage::History { data } => history.push_str(&data),
            other => panic!("expected a History chunk, got {other:?}"),
        }
    }
}

/// Read frames until one satisfies `predicate` (bounded).
async fn read_until(
    ws: &mut WsStream,
    predicate: impl Fn(&ConsoleMessage) -> bool,
) -> ConsoleMessage {
    let began = Instant::now();
    loop {
        let text = ws_next_text(ws).await.expect("message before deadline");
        let message: ConsoleMessage = serde_json::from_str(&text).expect("protocol frame");
        if predicate(&message) {
            return message;
        }
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "expected message never arrived, last: {text}"
        );
    }
}
