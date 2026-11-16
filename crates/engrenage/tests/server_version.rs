//! Assigned-version integration tests, driven through the public API
//! against the same local mock upstream as `tests/versions.rs`.

use axum::{
    Router,
    body::Body,
    extract::Path as AxumPath,
    http::{Request, StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use serde_json::json;
use tower::ServiceExt;

mod common;

use common::{TestApp, body_string, test_app_with_config};

/// Server tarball served by the mock CDN: a small *real* tar.gz, because
/// a finished download auto-extracts (a dummy payload would leave the
/// version uninstalled and unassignable).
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

/// Mock upstream: feed listing three versions, CDN serving the tarball for
/// 1.22.7 only (same shape as `tests/versions.rs`, so download-based tests
/// can reach a real `done` + extracted state).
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

/// Download `version` and wait until the download row reaches `done`
/// (bounded retries; a panic marks a stuck download).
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

    for _ in 0..200 {
        let response = send(
            app.router.clone(),
            "GET",
            &format!("/api/versions/{version}/download"),
            None,
            Some(cookie),
        )
        .await;
        if body_string(response).await.contains("\"state\":\"done\"") {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("download did not finish in time");
}

/// Poll `GET /api/versions` until `version`'s install reaches a terminal
/// state (done/failed) or is absent. Assignments need the extracted
/// folder, which follows the download in the background.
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

/// Count `version_assign` audit rows for `version`.
async fn assign_audit_rows(app: &TestApp, version: &str) -> i64 {
    let db = app.db.clone();
    let version = version.to_owned();
    db.with_conn(move |conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM audit_log WHERE event = 'version_assign' AND detail = ?1",
            [&version],
            |row| row.get(0),
        )
        .map_err(Into::into)
    })
    .await
    .unwrap()
}

/// Seed a feed-discovered `version` row and a runner folder on disk, so
/// `assign_version` passes its folder gate (the folder is the gate, as
/// produced automatically by a real download).
async fn seed_installed_version(app: &TestApp, version: &str, channel: &str) {
    engrenage::db::game_versions::insert_version_if_absent(
        &app.db,
        version.to_owned(),
        channel.to_owned(),
        "feed".to_owned(),
    )
    .await
    .unwrap();

    let folder = app.data_dir.join(format!("runners/{version}"));
    std::fs::create_dir_all(&folder).unwrap();
}

#[tokio::test]
async fn assign_overwrites_previous_assignment() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;

    download_to_done(&app, &cookie, "1.22.7").await;
    wait_for_install_terminal(&app, &cookie, "1.22.7").await;
    seed_installed_version(&app, "1.22.0", "stable").await;

    let assign = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({"version": "1.22.7"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assign.status(), StatusCode::OK);

    let assign = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({"version": "1.22.0"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assign.status(), StatusCode::OK);

    // The new assignment wins and stays the single stored choice.
    let get = send(
        app.router.clone(),
        "GET",
        "/api/server/version",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(body_string(get).await, r#"{"version":"1.22.0"}"#);

    let db = app.db.clone();
    let rows: i64 = db
        .with_conn(|conn| {
            conn.query_row("SELECT COUNT(*) FROM server_settings", [], |row| row.get(0))
                .map_err(Into::into)
        })
        .await
        .unwrap();
    assert_eq!(rows, 1);
}

#[tokio::test]
async fn assign_prerelease_roundtrips_and_delete_conflicts() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;

    seed_installed_version(&app, "1.22.0-rc.10", "unstable").await;

    let assign = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({"version": "1.22.0-rc.10"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assign.status(), StatusCode::OK);
    assert_eq!(body_string(assign).await, r#"{"version":"1.22.0-rc.10"}"#);

    // The delete gate compares the raw path string against the stored
    // assignment; semver canonicalization keeps them identical, so the
    // prerelease assignment is protected like any other.
    let delete = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.0-rc.10/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(delete.status(), StatusCode::CONFLICT);
    let body = body_string(delete).await;
    assert!(body.contains("is the assigned server version"), "{body}");
    assert!(body.contains("\"code\":\"version_in_use\""), "{body}");
}

#[tokio::test]
async fn assigned_version_routes_require_auth() {
    let (app, _cookie) = app_with_session(mock_upstream().await).await;
    let get = send(app.router.clone(), "GET", "/api/server/version", None, None).await;
    assert_eq!(get.status(), StatusCode::UNAUTHORIZED);
    let put = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({"version": "1.22.7"}).to_string()),
        None,
    )
    .await;
    assert_eq!(put.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn assigned_version_is_null_by_default() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;
    let response = send(
        app.router.clone(),
        "GET",
        "/api/server/version",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_string(response).await, r#"{"version":null}"#);
}

#[tokio::test]
async fn assign_invalid_name_is_bad_request() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;
    let response = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({"version": "not-a-version"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_string(response).await;
    assert!(body.contains("invalid version"), "{body}");
    assert!(body.contains("\"code\":\"invalid_version\""), "{body}");
}

#[tokio::test]
async fn assign_unknown_version_is_not_found() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;
    // Valid name, but neither in the feed nor manually requested.
    let response = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({"version": "1.99.9"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(body_string(response).await.contains("unknown version"));
}

#[tokio::test]
async fn assign_uninstalled_version_is_conflict() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;

    // Seed the feed so the version is known, but never download it.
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
        "PUT",
        "/api/server/version",
        Some(json!({"version": "1.22.0-rc.10"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = body_string(response).await;
    assert!(body.contains("is not extracted"), "{body}");
    assert!(
        body.contains("\"code\":\"version_not_installed\""),
        "{body}"
    );
}

#[tokio::test]
async fn assign_after_download_succeeds_and_persists() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;

    download_to_done(&app, &cookie, "1.22.7").await;
    wait_for_install_terminal(&app, &cookie, "1.22.7").await;

    let response = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({"version": "1.22.7"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_string(response).await, r#"{"version":"1.22.7"}"#);

    let response = send(
        app.router.clone(),
        "GET",
        "/api/server/version",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(body_string(response).await, r#"{"version":"1.22.7"}"#);

    assert_eq!(assign_audit_rows(&app, "1.22.7").await, 1);
}

#[tokio::test]
async fn assign_refuses_version_whose_runner_folder_vanished() {
    let (app, cookie) = app_with_session(mock_upstream().await).await;

    download_to_done(&app, &cookie, "1.22.7").await;
    wait_for_install_terminal(&app, &cookie, "1.22.7").await;

    // Out-of-band deletion of the extracted folder: the download row
    // stays, but the folder gate fails.
    std::fs::remove_dir_all(app.data_dir.join("runners/1.22.7")).unwrap();

    let response = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({"version": "1.22.7"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = body_string(response).await;
    assert!(body.contains("is not extracted"), "{body}");

    // The failed attempt must not have assigned anything.
    let get = send(
        app.router.clone(),
        "GET",
        "/api/server/version",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(body_string(get).await, r#"{"version":null}"#);
}
