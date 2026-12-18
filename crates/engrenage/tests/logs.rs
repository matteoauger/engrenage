//! `/api/logs` integration coverage: auth, file discovery, indexing, search,
//! and query validation.

mod common;

use common::{app_with_session, assign_version, body_string, send};
use serde_json::Value;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../scripts/fixtures/fake-vs-server.sh"
);
const VERSION: &str = "1.22.7";

#[tokio::test]
async fn log_endpoints_require_a_session() {
    let (app, _cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    for uri in ["/api/logs/files", "/api/logs/entries?query=world"] {
        let response = send(app.router.clone(), "GET", uri, None, None).await;
        assert_eq!(
            response.status(),
            axum::http::StatusCode::UNAUTHORIZED,
            "{uri} must require an admin session"
        );
    }
}

#[tokio::test]
async fn log_file_list_and_search_return_indexed_source_lines() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;
    let logs_dir = app.config.server_data_dir().join("Logs");
    std::fs::create_dir_all(&logs_dir).expect("create logs dir");
    std::fs::write(
        logs_dir.join("server-main.log"),
        "7.3.2025 19:53:34 [Server Notification] World loaded\n7.3.2025 19:53:35 [Server Warning] A player disconnected\n",
    )
    .expect("write game log");
    std::fs::write(
        logs_dir.join("manager-console.out"),
        "7.3.2025 19:53:35 [Server Error] should not appear\n",
    )
    .expect("write console capture");

    let response = send(
        app.router.clone(),
        "GET",
        "/api/logs/files",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let files: Value =
        serde_json::from_str(&body_string(response).await).expect("file response json");
    assert_eq!(files["files"].as_array().expect("files").len(), 1);
    assert_eq!(files["files"][0]["name"], "server-main.log");
    assert_eq!(
        files["sources"].as_array().expect("sources"),
        &vec!["Server Notification", "Server Warning"]
    );

    let response = send(
        app.router.clone(),
        "GET",
        "/api/logs/entries?query=World&level=info",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let page: Value =
        serde_json::from_str(&body_string(response).await).expect("entry response json");
    assert_eq!(page["entries"].as_array().expect("entries").len(), 1);
    assert_eq!(page["entries"][0]["source"], "Server Notification");
    assert_eq!(page["entries"][0]["message"], "World loaded");

    let response = send(
        app.router.clone(),
        "GET",
        "/api/logs/entries?source=Server%20Notification",
        None,
        Some(&cookie),
    )
    .await;
    let by_source: Value =
        serde_json::from_str(&body_string(response).await).expect("source-filtered response");
    assert_eq!(by_source["entries"].as_array().expect("entries").len(), 1);
    assert_eq!(by_source["entries"][0]["source"], "Server Notification");

    let response = send(
        app.router.clone(),
        "GET",
        "/api/logs/entries?limit=1",
        None,
        Some(&cookie),
    )
    .await;
    let newest: Value =
        serde_json::from_str(&body_string(response).await).expect("newest page json");
    assert_eq!(newest["entries"][0]["message"], "A player disconnected");
    let before_id = newest["nextId"].as_i64().expect("next id");
    let snapshot_id = newest["snapshotId"].as_i64().expect("snapshot id");
    let response = send(
        app.router.clone(),
        "GET",
        &format!(
            "/api/logs/entries?beforeTimestamp=2025-03-07T19%3A53%3A35&beforeId={before_id}&snapshotId={snapshot_id}&limit=1"
        ),
        None,
        Some(&cookie),
    )
    .await;
    let older: Value = serde_json::from_str(&body_string(response).await).expect("older page json");
    assert_eq!(older["entries"][0]["message"], "World loaded");

    let response = send(
        app.router.clone(),
        "GET",
        &format!("/api/logs/entries?snapshotId={snapshot_id}&limit=1"),
        None,
        Some(&cookie),
    )
    .await;
    let newer: Value = serde_json::from_str(&body_string(response).await).expect("newer page json");
    assert_eq!(newer["entries"][0]["message"], "A player disconnected");
}

#[tokio::test]
async fn invalid_log_query_is_rejected_as_bad_request() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    let response = send(
        app.router.clone(),
        "GET",
        "/api/logs/entries?limit=101",
        None,
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn server_runs_use_separate_directories_and_remain_searchable() {
    let server = engrenage::config::ServerConfig {
        port: common::available_tcp_port(),
        child_command: Some(vec![FIXTURE.to_owned()]),
        stop_timeout_secs: 2,
        ..engrenage::config::ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    assign_version(&app, &cookie, VERSION).await;

    start_server(&app, &cookie).await;
    let logs_dir = app.config.server_data_dir().join("Logs");
    let first_run = wait_for_run_log(&logs_dir, None).await;
    let duplicate = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(duplicate.status(), axum::http::StatusCode::CONFLICT);
    assert_eq!(
        std::fs::read_dir(logs_dir.join("sessions"))
            .unwrap()
            .count(),
        1,
        "a rejected start must not allocate another log directory"
    );
    stop_server(&app, &cookie).await;

    start_server(&app, &cookie).await;
    let second_run = wait_for_run_log(&logs_dir, Some(&first_run)).await;
    assert_ne!(first_run, second_run);

    let response = send(
        app.router.clone(),
        "GET",
        "/api/logs/entries?query=Vintage%20Story&limit=100",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let page: Value =
        serde_json::from_str(&body_string(response).await).expect("entry response json");
    let entries = page["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|entry| {
        entry["file"]
            .as_str()
            .is_some_and(|path| path.starts_with("sessions/"))
    }));

    stop_server(&app, &cookie).await;
}

async fn start_server(app: &common::TestApp, cookie: &str) {
    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(cookie),
    )
    .await;
    assert_eq!(
        response.status(),
        axum::http::StatusCode::OK,
        "{}",
        body_string(response).await
    );
}

async fn stop_server(app: &common::TestApp, cookie: &str) {
    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/stop",
        None,
        Some(cookie),
    )
    .await;
    assert_eq!(
        response.status(),
        axum::http::StatusCode::OK,
        "{}",
        body_string(response).await
    );
}

async fn wait_for_run_log(logs_dir: &std::path::Path, exclude: Option<&str>) -> String {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let sessions = logs_dir.join("sessions");
        if let Ok(mut entries) = tokio::fs::read_dir(&sessions).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();
                if exclude.is_some_and(|exclude| path.to_string_lossy() == exclude) {
                    continue;
                }
                let log_path = path.join("server-main.log");
                if tokio::fs::read_to_string(&log_path)
                    .await
                    .is_ok_and(|contents| contents.contains("Vintage Story Server"))
                {
                    return path.to_string_lossy().into_owned();
                }
            }
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "fake server did not write its log into a persistent run directory"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}
