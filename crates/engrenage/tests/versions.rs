//! Version + download integration tests, driven through the public API
//! against a local mock upstream (feed + CDN stand-ins).

use axum::{
    Router,
    body::Body,
    extract::Path as AxumPath,
    http::{Request, StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use tower::ServiceExt;

mod common;

use common::{TestApp, body_string, test_app_with_config};

/// Server tarball served by the mock CDN: a small *real* tar.gz (the
/// install flow must be able to unpack what it downloads).
fn tarball_bytes() -> Vec<u8> {
    use flate2::write::GzEncoder;
    use tar::{Builder, Header};

    let contents = b"mock vintage story server tarball payload";
    let encoder = GzEncoder::new(
        std::io::Cursor::new(Vec::new()),
        flate2::Compression::default(),
    );
    let mut tar = Builder::new(encoder);
    let mut header = Header::new_gnu();
    header.set_size(contents.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, "credits.txt", &contents[..])
        .unwrap();
    tar.into_inner().unwrap().finish().unwrap().into_inner()
}

fn expected_sha256(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Mock upstream: feed listing three versions, and a CDN section serving
/// the derived tarball path for 1.22.7 (wildcard answers 404, like the
/// real CDN for unknown files).
async fn mock_upstream() -> String {
    let app = Router::new()
        .route(
            "/feed",
            get(|| async {
                r#"{"statuscode":"200","gameversions":[
                    {"tagid":1,"name":"1.22.7"},
                    {"tagid":2,"name":"1.22.0-rc.10"},
                    {"tagid":3,"name":"1.22.0"}
                ]}"#
            }),
        )
        .route(
            "/gamefiles/{*path}",
            get(|AxumPath(path): AxumPath<String>| async move {
                if path == "stable/vs_server_linux-x64_1.22.7.tar.gz" {
                    tarball_bytes().into_response()
                } else {
                    (axum::http::StatusCode::NOT_FOUND, "nope".to_owned()).into_response()
                }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// App wired to the mock feed + a seeded admin session cookie.
async fn app_with_session(base: String) -> (TestApp, String) {
    let config = engrenage::config::Config {
        downloader: engrenage::config::DownloaderConfig {
            feed_url: format!("{base}/feed"),
            cdn_base_url: base.clone(),
            ..engrenage::config::DownloaderConfig::default()
        },
        ..engrenage::config::Config::default()
    };
    let app = test_app_with_config(config);

    // Seed admin + login (same pattern as tests/auth.rs).
    let hash = engrenage::auth::crypto::hash_password("correct-horse").unwrap();
    let db = app.db.clone();
    db.with_conn(move |conn| {
        conn.execute(
            "INSERT INTO accounts (username, password_hash, must_change_password, created_at)
             VALUES ('admin', ?1, 0, 0)",
            [&hash],
        )
        .unwrap();
        Ok(())
    })
    .await
    .unwrap();

    let login = send(
        app.router.clone(),
        "POST",
        "/api/auth/login",
        Some(json!({"username": "admin", "password": "correct-horse"}).to_string()),
        None,
    )
    .await;
    assert_eq!(login.status(), StatusCode::OK);
    let cookie = login
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .find_map(|value| {
            let value = value.to_str().ok()?;
            let rest = value.strip_prefix("engrenage_session=")?;
            Some(format!(
                "engrenage_session={}",
                rest.split(';').next().unwrap_or_default()
            ))
        })
        .expect("session cookie");

    (app, cookie)
}

async fn send(
    router: axum::Router,
    method: &str,
    uri: &str,
    body: Option<String>,
    cookie: Option<&str>,
) -> axum::response::Response {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let body = Body::from(body.unwrap_or_default());
    router.oneshot(builder.body(body).unwrap()).await.unwrap()
}

/// Poll a download status until it leaves queued/running (bounded retries);
/// returns the final body string.
async fn wait_for_terminal_status(
    app: &TestApp,
    cookie: &str,
    version: &str,
) -> (StatusCode, String) {
    for _ in 0..200 {
        let response = send(
            app.router.clone(),
            "GET",
            &format!("/api/versions/{version}/download"),
            None,
            Some(cookie),
        )
        .await;
        let status = response.status();
        let body = body_string(response).await;
        if !body.contains("\"state\":\"queued\"") && !body.contains("\"state\":\"running\"") {
            return (status, body);
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("download did not reach a terminal state in time");
}

/// Poll `GET /api/versions` until `version`'s install reaches a terminal
/// state (done/failed) or is absent. Downloads auto-extract, so deletes
/// and assignments must wait out the extraction to avoid InFlight races.
async fn wait_for_install_terminal(app: &TestApp, cookie: &str, version: &str) {
    for _ in 0..200 {
        let response = send(
            app.router.clone(),
            "GET",
            "/api/versions",
            None,
            Some(cookie),
        )
        .await;
        let body: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        let install = body["versions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == version)
            .and_then(|entry| entry["install"].as_object());
        let terminal = match install {
            None => true,
            Some(install) => install["state"] == "done" || install["state"] == "failed",
        };
        if terminal {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("install of {version} did not reach a terminal state in time");
}

#[tokio::test]
async fn versions_routes_require_auth() {
    let (app, _cookie) = app_with_session(mock_upstream().await).await;
    for uri in [
        "/api/versions",
        "/api/versions/1.22.7/download",
        "/api/versions/refresh",
    ] {
        let method = if uri.ends_with("/refresh") {
            "POST"
        } else {
            "GET"
        };
        let response = send(app.router.clone(), method, uri, None, None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[tokio::test]
async fn list_is_empty_before_first_refresh() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;
    let response = send(
        app.router.clone(),
        "GET",
        "/api/versions",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_string(response).await, r#"{"versions":[]}"#);
}

#[tokio::test]
async fn refresh_lists_feed_versions_sorted() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;

    let response = send(
        app.router.clone(),
        "POST",
        "/api/versions/refresh",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(body_string(response).await.contains("\"count\":3"));

    let response = send(
        app.router.clone(),
        "GET",
        "/api/versions",
        None,
        Some(&cookie),
    )
    .await;
    let body = body_string(response).await;

    // Newest first, camelCase fields, download absent until requested.
    assert!(body.contains("\"name\":\"1.22.7\""), "{body}");
    assert!(body.find("\"name\":\"1.22.7\"").unwrap() < body.find("\"name\":\"1.22.0\"").unwrap());
    assert!(
        body.find("\"name\":\"1.22.0\"").unwrap() < body.find("\"name\":\"1.22.0-rc.10\"").unwrap()
    );
    assert!(body.contains("\"channel\":\"stable\""));
    assert!(body.contains("\"channel\":\"unstable\""));
    assert!(body.contains("\"source\":\"feed\""));
    assert!(body.contains("\"discoveredAt\":"));
    assert!(!body.contains("\"download\":"));
}

#[tokio::test]
async fn download_lifecycle_via_derived_cdn_url() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;

    // The app's cdn_base_url points at the mock, whose /gamefiles section
    // serves the derived tarball path for 1.22.7 (like the real CDN
    // layout).
    let start = send(
        app.router.clone(),
        "POST",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(start.status(), StatusCode::ACCEPTED);

    let (status, body) = wait_for_terminal_status(&app, &cookie, "1.22.7").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("\"state\":\"done\""), "{body}");
    assert!(body.contains(&format!("\"bytes\":{}", tarball_bytes().len())));
    assert!(body.contains(&expected_sha256(&tarball_bytes())));

    // The auto-extraction follows the download; once it reaches a
    // terminal state the tarball is consumed either way (a real tarball
    // extracts fine here, so expect `done` + no file on disk).
    wait_for_install_terminal(&app, &cookie, "1.22.7").await;
    let response = send(
        app.router.clone(),
        "GET",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    let body = body_string(response).await;
    assert!(body.contains("\"state\":\"done\""), "{body}");
    assert!(body.contains("\"filePresent\":false"), "{body}");

    // Done: a second request re-downloads (the retry path); the row
    // cycles back through queued to done.
    let again = send(
        app.router.clone(),
        "POST",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(again.status(), StatusCode::ACCEPTED);
    let (_status, body) = wait_for_terminal_status(&app, &cookie, "1.22.7").await;
    assert!(body.contains("\"state\":\"done\""), "{body}");
    wait_for_install_terminal(&app, &cookie, "1.22.7").await;

    // And once more, starting from a consumed tarball: re-download still
    // completes.
    let restart = send(
        app.router.clone(),
        "POST",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(restart.status(), StatusCode::ACCEPTED);
    let (_status, body) = wait_for_terminal_status(&app, &cookie, "1.22.7").await;
    assert!(body.contains("\"state\":\"done\""), "{body}");
}

#[tokio::test]
async fn download_failure_is_reported_in_status() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;

    // 1.99.9 has no tarball on the mock's CDN section: the derived URL
    // hits the wildcard 404.
    let start = send(
        app.router.clone(),
        "POST",
        "/api/versions/1.99.9/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(start.status(), StatusCode::ACCEPTED);

    let (status, body) = wait_for_terminal_status(&app, &cookie, "1.99.9").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("\"state\":\"failed\""), "{body}");
    assert!(body.contains("upstream has no file"), "{body}");

    // Failed downloads can be retried.
    let retry = send(
        app.router.clone(),
        "POST",
        "/api/versions/1.99.9/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(retry.status(), StatusCode::ACCEPTED);
    wait_for_terminal_status(&app, &cookie, "1.99.9").await;
}

#[tokio::test]
async fn invalid_version_is_bad_request() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/versions/not-a-version/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(body_string(response).await.contains("invalid version"));
}

#[tokio::test]
async fn status_of_undownloaded_version_is_404() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;
    let response = send(
        app.router.clone(),
        "GET",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

/// Download `version` and wait until the download row reaches `done`.
async fn download_to_done(app: &TestApp, cookie: &str, version: &str) {
    let start = send(
        app.router.clone(),
        "POST",
        &format!("/api/versions/{version}/download"),
        None,
        Some(cookie),
    )
    .await;
    assert_eq!(start.status(), StatusCode::ACCEPTED);
    let (_status, body) = wait_for_terminal_status(app, cookie, version).await;
    assert!(body.contains("\"state\":\"done\""), "{body}");
}

#[tokio::test]
async fn delete_tarball_requires_auth() {
    let (app, _cookie) = app_with_session(mock_upstream().await).await;
    let response = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.7/download",
        None,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn delete_tarball_of_never_downloaded_version_is_404() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;
    // Known to the feed, never requested: no download row at all.
    let refresh = send(
        app.router.clone(),
        "POST",
        "/api/versions/refresh",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(refresh.status(), StatusCode::OK);

    let response = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.0-rc.10/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn delete_tarball_resets_version_to_not_downloaded() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;
    download_to_done(&app, &cookie, "1.22.7").await;
    wait_for_install_terminal(&app, &cookie, "1.22.7").await;
    let tarball = app
        .data_dir
        .join("downloads/vs_server_linux-x64_1.22.7.tar.gz");
    let folder = app.data_dir.join("runners/1.22.7");
    // The tarball was consumed by the (successful) extraction.
    assert!(!tarball.exists());
    assert!(folder.exists());

    let response = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(!tarball.exists());
    // The cascade also removed the runner folder.
    assert!(!folder.exists());

    // The version reads as "not downloaded" and the slot is claimable
    // again (re-download works).
    let listing = send(
        app.router.clone(),
        "GET",
        "/api/versions",
        None,
        Some(&cookie),
    )
    .await;
    let body = body_string(listing).await;
    assert!(!body.contains("\"filePresent\":true"), "{body}");

    let restart = send(
        app.router.clone(),
        "POST",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(restart.status(), StatusCode::ACCEPTED);
    let (_status, body) = wait_for_terminal_status(&app, &cookie, "1.22.7").await;
    assert!(body.contains("\"state\":\"done\""), "{body}");
}

#[tokio::test]
async fn delete_tarball_of_assigned_version_is_conflict() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;
    download_to_done(&app, &cookie, "1.22.7").await;
    // Assigning requires the extracted folder; wait out the auto-extract.
    wait_for_install_terminal(&app, &cookie, "1.22.7").await;

    let assign = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({"version": "1.22.7"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assign.status(), StatusCode::OK);

    let response = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = body_string(response).await;
    assert!(body.contains("is the assigned server version"), "{body}");
    assert!(body.contains("\"code\":\"version_in_use\""), "{body}");

    // Nothing was deleted: the runner folder is still on disk (the
    // tarball was consumed by the extraction).
    assert!(app.data_dir.join("runners/1.22.7").exists());
}

#[tokio::test]
async fn delete_tarball_invalid_version_is_bad_request() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;
    let response = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/not-a-version/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(body_string(response).await.contains("invalid version"));
}

#[tokio::test]
async fn delete_tarball_of_in_flight_download_is_conflict() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;

    // Start a download and grab it while it is queued (or running).
    let start = send(
        app.router.clone(),
        "POST",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(start.status(), StatusCode::ACCEPTED);

    let mut in_flight = false;
    for _ in 0..200 {
        let response = send(
            app.router.clone(),
            "GET",
            "/api/versions/1.22.7/download",
            None,
            Some(&cookie),
        )
        .await;
        let body = body_string(response).await;
        if body.contains("\"state\":\"queued\"") || body.contains("\"state\":\"running\"") {
            in_flight = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(in_flight, "download reached a terminal state before delete");

    let delete = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(delete.status(), StatusCode::CONFLICT);
    let body = body_string(delete).await;
    assert!(
        body.contains("\"code\":\"download_already_running\""),
        "{body}"
    );

    // Cleanup for later assertions: wait out the download *and* the
    // auto-extraction, then verify the failed-state row is deletable.
    let (_status, body) = wait_for_terminal_status(&app, &cookie, "1.22.7").await;
    assert!(body.contains("\"state\":\"done\""), "{body}");
    wait_for_install_terminal(&app, &cookie, "1.22.7").await;
    let delete_after = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(delete_after.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn delete_tarball_with_vanished_file_succeeds() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;
    download_to_done(&app, &cookie, "1.22.7").await;
    wait_for_install_terminal(&app, &cookie, "1.22.7").await;

    // The tarball was consumed by the extraction: the `done` row stays
    // behind without its file. The delete must still succeed (the row is
    // what needs cleaning up) and clear it.
    assert!(
        !app.data_dir
            .join("downloads/vs_server_linux-x64_1.22.7.tar.gz")
            .exists()
    );

    let delete = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);

    // The download row is gone, so a fresh status read is a 404.
    let status = send(
        app.router.clone(),
        "GET",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(status.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn redownload_after_tarball_consumption() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;
    download_to_done(&app, &cookie, "1.22.7").await;
    wait_for_install_terminal(&app, &cookie, "1.22.7").await;
    assert!(
        !app.data_dir
            .join("downloads/vs_server_linux-x64_1.22.7.tar.gz")
            .exists()
    );

    // A consumed tarball is re-downloadable: the request must be
    // accepted, not conflict on the `done` row.
    let restart = send(
        app.router.clone(),
        "POST",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(restart.status(), StatusCode::ACCEPTED);

    let (_status, body) = wait_for_terminal_status(&app, &cookie, "1.22.7").await;
    assert!(body.contains("\"state\":\"done\""), "{body}");
}

#[tokio::test]
async fn second_download_while_in_flight_is_conflict() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;

    // Grab the slot: start a download and observe it in flight.
    let start = send(
        app.router.clone(),
        "POST",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(start.status(), StatusCode::ACCEPTED);

    let mut in_flight = false;
    for _ in 0..200 {
        let response = send(
            app.router.clone(),
            "GET",
            "/api/versions/1.22.7/download",
            None,
            Some(&cookie),
        )
        .await;
        let body = body_string(response).await;
        if body.contains("\"state\":\"queued\"") || body.contains("\"state\":\"running\"") {
            in_flight = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(
        in_flight,
        "download reached a terminal state before the race"
    );

    // A second request for the same version conflicts instead of
    // double-claiming the slot.
    let again = send(
        app.router.clone(),
        "POST",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(again.status(), StatusCode::CONFLICT);
    let body = body_string(again).await;
    assert!(
        body.contains("\"code\":\"download_already_running\""),
        "{body}"
    );

    // Let the first download finish cleanly.
    let (_status, body) = wait_for_terminal_status(&app, &cookie, "1.22.7").await;
    assert!(body.contains("\"state\":\"done\""), "{body}");
}

#[tokio::test]
async fn failed_download_starts_no_install() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;

    // 1.99.9 has no tarball on the mock's CDN: the download fails.
    download_and_wait_failure(&app, &cookie, "1.99.9").await;

    // No install was triggered for the failed download: the version has
    // neither a download side (tarball) nor an install side.
    let response = send(
        app.router.clone(),
        "GET",
        "/api/versions",
        None,
        Some(&cookie),
    )
    .await;
    let body: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
    let entry = body["versions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == "1.99.9")
        .unwrap();
    let download = &entry["download"];
    assert_eq!(download["state"], "failed", "{entry}");
    assert_eq!(download["filePresent"], false, "{entry}");
    assert!(entry.get("install").is_none(), "{entry}");

    // And nothing landed on disk (no tarball, no partial .part).
    assert!(
        !app.data_dir
            .join("downloads/vs_server_linux-x64_1.99.9.tar.gz")
            .exists()
    );
    assert!(
        !app.data_dir
            .join("downloads/vs_server_linux-x64_1.99.9.tar.gz.part")
            .exists()
    );
}

/// Download a version known to fail (mock CDN 404) and wait for the row
/// to reach `failed`.
async fn download_and_wait_failure(app: &TestApp, cookie: &str, version: &str) {
    let start = send(
        app.router.clone(),
        "POST",
        &format!("/api/versions/{version}/download"),
        None,
        Some(cookie),
    )
    .await;
    assert_eq!(start.status(), StatusCode::ACCEPTED);

    for _ in 0..200 {
        let response = send(
            app.router.clone(),
            "GET",
            &format!("/api/versions/{version}/download"),
            None,
            Some(cookie),
        )
        .await;
        if body_string(response).await.contains("\"state\":\"failed\"") {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("download of {version} did not fail in time");
}

#[tokio::test]
async fn refresh_with_unreachable_feed_is_internal_error() {
    // Point the feed at a path the mock does not serve: the refresh
    // handler surfaces the upstream failure as a 500.
    let base = mock_upstream().await;
    let (app, cookie) = {
        let config = engrenage::config::Config {
            downloader: engrenage::config::DownloaderConfig {
                feed_url: format!("{base}/definitely-missing"),
                cdn_base_url: base.clone(),
                ..engrenage::config::DownloaderConfig::default()
            },
            ..engrenage::config::Config::default()
        };
        let app = test_app_with_config(config);
        let hash = engrenage::auth::crypto::hash_password("correct-horse").unwrap();
        let db = app.db.clone();
        db.with_conn(move |conn| {
            conn.execute(
                "INSERT INTO accounts (username, password_hash, must_change_password, created_at)
                 VALUES ('admin', ?1, 0, 0)",
                [&hash],
            )
            .unwrap();
            Ok(())
        })
        .await
        .unwrap();
        let login = send(
            app.router.clone(),
            "POST",
            "/api/auth/login",
            Some(json!({"username": "admin", "password": "correct-horse"}).to_string()),
            None,
        )
        .await;
        assert_eq!(login.status(), StatusCode::OK);
        let cookie = login
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .find_map(|value| {
                let value = value.to_str().ok()?;
                let rest = value.strip_prefix("engrenage_session=")?;
                Some(format!(
                    "engrenage_session={}",
                    rest.split(';').next().unwrap_or_default()
                ))
            })
            .expect("session cookie");
        (app, cookie)
    };

    let response = send(
        app.router.clone(),
        "POST",
        "/api/versions/refresh",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}
