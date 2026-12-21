//! Cached dashboard metric endpoint behavior.

mod common;

use common::{app_with_session, assign_version, body_string, send};
use serde_json::{Value, json};

#[tokio::test]
async fn get_metrics_should_require_authentication() {
    let (app, _) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    let response = send(app.router.clone(), "GET", "/api/server/metrics", None, None).await;

    assert_eq!(response.status(), axum::http::StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn get_metrics_should_return_cached_snapshot_without_process_data() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    let response = send(
        app.router.clone(),
        "GET",
        "/api/server/metrics",
        None,
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body: Value = serde_json::from_str(&body_string(response).await).expect("metrics JSON");
    assert_eq!(body["process"], Value::Null);
    assert_eq!(body["playersOnline"], json!(0));
    assert!(body["playersObservedAtMs"].is_null());
    assert!(body.get("serverStats").is_none());
    assert!(body.get("tpsHealth").is_none());
}

#[tokio::test]
async fn running_server_should_publish_process_and_validated_game_metrics() {
    let server = engrenage::config::ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../scripts/fixtures/fake-vs-server.sh"
            )
            .to_owned(),
        ]),
        ..engrenage::config::ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    assign_version(&app, &cookie, "1.22.7").await;

    let start = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(start.status(), axum::http::StatusCode::OK);

    let mut snapshot = Value::Null;
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let response = send(
            app.router.clone(),
            "GET",
            "/api/server/metrics",
            None,
            Some(&cookie),
        )
        .await;
        snapshot = serde_json::from_str(&body_string(response).await).expect("metrics JSON");
        if snapshot["gameTime"]["value"].is_string()
            && snapshot["temporalStorm"]["value"]["days"].is_number()
            && snapshot["worldMode"]["value"] == "survival"
            && snapshot["process"]["residentBytes"].is_number()
        {
            break;
        }
    }

    assert_eq!(snapshot["gameTime"]["value"], "1. May, Year 0, 11:49");
    assert_eq!(snapshot["temporalStorm"]["value"]["state"], "upcoming");
    assert_eq!(snapshot["temporalStorm"]["value"]["days"], 13.3);
    assert_eq!(snapshot["worldMode"]["value"], "survival");
    assert!(snapshot.get("serverStats").is_none());
    assert!(snapshot.get("tpsHealth").is_none());
    assert!(
        snapshot["process"]["residentBytes"]
            .as_u64()
            .is_some_and(|bytes| bytes > 0),
        "{snapshot}"
    );
    assert!(
        snapshot["process"]["cpuCapacityCores"]
            .as_f64()
            .is_some_and(|cores| cores > 0.0),
        "{snapshot}"
    );
    assert!(
        snapshot["process"]["memoryCapacityBytes"]
            .as_u64()
            .is_some_and(|bytes| bytes > 0),
        "{snapshot}"
    );
    assert_eq!(snapshot["playersOnline"], 0);

    let first_observed_at = snapshot["process"]["observedAtMs"]
        .as_u64()
        .expect("first process observation");
    let next_process_sample = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            let response = send(
                app.router.clone(),
                "GET",
                "/api/server/metrics",
                None,
                Some(&cookie),
            )
            .await;
            let latest: Value =
                serde_json::from_str(&body_string(response).await).expect("updated metrics JSON");
            if latest["process"]["observedAtMs"]
                .as_u64()
                .is_some_and(|observed_at| observed_at > first_observed_at)
            {
                break latest;
            }
        }
    })
    .await
    .expect("VS process should be resampled promptly");
    assert!(next_process_sample["process"]["cpuPercent"].is_number());

    let stop = send(
        app.router.clone(),
        "POST",
        "/api/server/stop",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(stop.status(), axum::http::StatusCode::OK);

    let response = send(
        app.router.clone(),
        "GET",
        "/api/server/metrics",
        None,
        Some(&cookie),
    )
    .await;
    let immediate: Value =
        serde_json::from_str(&body_string(response).await).expect("immediate stopped metrics");
    assert!(immediate["gameTime"].is_null());
    assert!(immediate["process"].is_null());
    assert!(immediate.get("serverStats").is_none());

    let mut stopped_snapshot = Value::Null;
    for _ in 0..20 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let response = send(
            app.router.clone(),
            "GET",
            "/api/server/metrics",
            None,
            Some(&cookie),
        )
        .await;
        stopped_snapshot =
            serde_json::from_str(&body_string(response).await).expect("stopped metrics JSON");
        if stopped_snapshot["process"].is_null()
            && stopped_snapshot["gameTime"].is_null()
            && stopped_snapshot["temporalStorm"].is_null()
            && stopped_snapshot["playersOnline"] == 0
        {
            break;
        }
    }
    assert!(stopped_snapshot["process"].is_null());
    assert!(stopped_snapshot["gameTime"].is_null());
    assert!(stopped_snapshot["temporalStorm"].is_null());
    assert_eq!(stopped_snapshot["playersOnline"], 0);

    let start_again = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(start_again.status(), axum::http::StatusCode::OK);
    let response = send(
        app.router.clone(),
        "GET",
        "/api/server/metrics",
        None,
        Some(&cookie),
    )
    .await;
    let restarting: Value =
        serde_json::from_str(&body_string(response).await).expect("restarting metrics JSON");
    assert!(restarting["gameTime"].is_null());
    assert!(restarting["process"].is_null());
    assert!(restarting.get("serverStats").is_none());

    let stop_again = send(
        app.router.clone(),
        "POST",
        "/api/server/stop",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(stop_again.status(), axum::http::StatusCode::OK);
}
