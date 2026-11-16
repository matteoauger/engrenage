//! Installation (auto-extraction into the runner folder) integration
//! tests, driven through the public API against the same mock-upstream
//! pattern as `tests/versions.rs`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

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

/// Build a small real tar.gz whose single entry is `credits.txt` with
/// `marker` as content — distinct markers let tests verify which archive
/// actually landed in a runner folder.
fn tarball_bytes(marker: &str) -> Vec<u8> {
    use flate2::write::GzEncoder;
    use tar::{Builder, Header};

    let contents = marker.as_bytes();
    let encoder = GzEncoder::new(
        std::io::Cursor::new(Vec::new()),
        flate2::Compression::default(),
    );
    let mut tar = Builder::new(encoder);
    let mut header = Header::new_gnu();
    header.set_size(contents.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, "credits.txt", contents)
        .unwrap();
    tar.into_inner().unwrap().finish().unwrap().into_inner()
}

/// Mock upstream: feed listing 1.22.7 + 1.22.0, CDN serving a real
/// (distinct) tarball for each. When `corrupt_first` is set, that mock
/// instance's first tarball request serves corrupt bytes instead — the
/// download still "succeeds" (bytes land on disk), but the auto-extract
/// of what it stored fails.
async fn mock_upstream(corrupt_first: Option<Arc<AtomicBool>>) -> String {
    let app = Router::new()
        .route(
            "/feed",
            get(|| async {
                r#"{"statuscode":"200","gameversions":[
                    {"tagid":1,"name":"1.22.7"},
                    {"tagid":2,"name":"1.22.0"}
                ]}"#
            }),
        )
        .route(
            "/gamefiles/{*path}",
            // The download engine HEAD-probes before GETting, so only
            // GETs consume the corrupt-first flag.
            get(
                move |method: axum::http::Method, AxumPath(path): AxumPath<String>| async move {
                    let marker = match path.as_str() {
                        "stable/vs_server_linux-x64_1.22.7.tar.gz" => "one-twenty-two-seven",
                        "stable/vs_server_linux-x64_1.22.0.tar.gz" => "one-twenty-two-zero",
                        _ => {
                            return (axum::http::StatusCode::NOT_FOUND, "nope".to_owned())
                                .into_response();
                        }
                    };

                    if method == axum::http::Method::GET
                        && let Some(flag) = &corrupt_first
                        && flag.swap(false, Ordering::SeqCst)
                    {
                        return b"corrupt, not a gzip stream".to_vec().into_response();
                    }
                    tarball_bytes(marker).into_response()
                },
            ),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// App wired to the mock feed + a seeded admin session cookie.
/// `runners_dir` overrides `[server].runners_dir` when given.
async fn app_with_session(base: String, runners_dir: Option<String>) -> (TestApp, String) {
    let server = engrenage::config::ServerConfig {
        runners_dir: runners_dir.map(std::path::PathBuf::from),
    };
    let config = engrenage::config::Config {
        downloader: engrenage::config::DownloaderConfig {
            feed_url: format!("{base}/feed"),
            cdn_base_url: base.clone(),
            ..engrenage::config::DownloaderConfig::default()
        },
        server,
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

/// Poll `GET /api/versions` until `version`'s install reaches `state`.
async fn wait_for_install_state(
    app: &TestApp,
    cookie: &str,
    version: &str,
    state: &str,
) -> serde_json::Value {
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
        if let Some(install) = install
            && install["state"] == state
        {
            return serde_json::Value::Object(install.clone());
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("install of {version} did not reach '{state}' in time");
}

/// The runner folder for `version` under `app`'s configured runners dir.
fn runner_folder(app: &TestApp, version: &str) -> std::path::PathBuf {
    app.config
        .runner_folder(&downloader::GameVersion::parse(version).unwrap())
}

/// The tarball path for `version` under `app`'s configured downloads dir.
fn tarball_path(app: &TestApp, version: &str) -> std::path::PathBuf {
    app.config.downloads_dir().join(
        downloader::GameVersion::parse(version)
            .unwrap()
            .server_filename(),
    )
}

#[tokio::test]
async fn download_triggers_extraction_and_assign_switches() {
    let (app, cookie) = app_with_session(mock_upstream(None).await, None).await;
    download_to_done(&app, &cookie, "1.22.7").await;

    // Extraction follows the download automatically: no assign involved.
    let install = wait_for_install_state(&app, &cookie, "1.22.7", "done").await;
    assert_eq!(install["folderPresent"], true, "{install}");
    // The extracted size is recorded (a one-entry archive with content).
    assert!(install["bytes"].as_i64().unwrap() > 0, "{install}");

    let folder = runner_folder(&app, "1.22.7");
    assert_eq!(
        std::fs::read_to_string(folder.join("credits.txt")).unwrap(),
        "one-twenty-two-seven"
    );
    assert_eq!(folder, app.data_dir.join("runners/1.22.7"), "{folder:?}");

    // The tarball is consumed at extraction time: no double storage.
    assert!(!tarball_path(&app, "1.22.7").exists());

    // Assigning the fully extracted version is a plain switch.
    let assign = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({ "version": "1.22.7" }).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assign.status(), StatusCode::OK);

    let get = send(
        app.router.clone(),
        "GET",
        "/api/server/version",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(body_string(get).await, r#"{"version":"1.22.7"}"#);
}

#[tokio::test]
async fn failed_extraction_refuses_assign_until_redownloaded() {
    // First tarball request (the download) serves corrupt bytes: the
    // download "succeeds", the auto-extract of what it stored fails.
    let (app, cookie) = app_with_session(
        mock_upstream(Some(Arc::new(AtomicBool::new(true)))).await,
        None,
    )
    .await;
    download_to_done(&app, &cookie, "1.22.7").await;

    let install = wait_for_install_state(&app, &cookie, "1.22.7", "failed").await;
    assert_eq!(install["folderPresent"], false, "{install}");
    assert!(
        install["error"].as_str().unwrap().contains("gzip"),
        "{install}"
    );
    assert!(!runner_folder(&app, "1.22.7").exists());
    // The tarball is consumed on failure too: repair is re-download.
    assert!(!tarball_path(&app, "1.22.7").exists());

    // The folder gate refuses the assignment (extraction is part of the
    // download, not of assigning).
    let assign = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({ "version": "1.22.7" }).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assign.status(), StatusCode::CONFLICT);
    let body = body_string(assign).await;
    assert!(body.contains("is not extracted"), "{body}");
    assert!(
        body.contains("\"code\":\"version_not_installed\""),
        "{body}"
    );

    // The repair loop: re-download — the mock now serves the real
    // tarball — extraction follows, then assign. No delete step needed:
    // both the failed download and failed install slots are re-claimable.
    download_to_done(&app, &cookie, "1.22.7").await;
    wait_for_install_state(&app, &cookie, "1.22.7", "done").await;

    let assign = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({ "version": "1.22.7" }).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assign.status(), StatusCode::OK);
}

#[tokio::test]
async fn reassign_when_installed_is_idempotent() {
    let (app, cookie) = app_with_session(mock_upstream(None).await, None).await;
    download_to_done(&app, &cookie, "1.22.7").await;
    let first = wait_for_install_state(&app, &cookie, "1.22.7", "done").await;

    // Second assignment of the same (already extracted) version: no
    // re-extraction, the done row is left untouched.
    let assign = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(json!({ "version": "1.22.7" }).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assign.status(), StatusCode::OK);

    let second = wait_for_install_state(&app, &cookie, "1.22.7", "done").await;
    assert_eq!(first["finishedAt"], second["finishedAt"], "{second}");
}

#[tokio::test]
async fn runners_dir_config_override_is_respected() {
    // The override is used verbatim (relative paths resolve against the
    // working directory, like `downloads_dir`), so the test passes an
    // absolute path outside the app's data dir and cleans it up itself.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let custom =
        std::env::temp_dir().join(format!("engrenage-runners-{}-{nanos}", std::process::id()));

    let (app, cookie) = app_with_session(
        mock_upstream(None).await,
        Some(custom.to_string_lossy().into_owned()),
    )
    .await;
    download_to_done(&app, &cookie, "1.22.7").await;

    wait_for_install_state(&app, &cookie, "1.22.7", "done").await;

    let folder = runner_folder(&app, "1.22.7");
    assert_eq!(folder, custom.join("1.22.7"), "{folder:?}");
    assert!(folder.join("credits.txt").exists());

    std::fs::remove_dir_all(&custom).unwrap();
}

#[tokio::test]
async fn delete_cascades_to_runner_folder() {
    let (app, cookie) = app_with_session(mock_upstream(None).await, None).await;
    download_to_done(&app, &cookie, "1.22.7").await;
    download_to_done(&app, &cookie, "1.22.0").await;
    wait_for_install_state(&app, &cookie, "1.22.7", "done").await;
    wait_for_install_state(&app, &cookie, "1.22.0", "done").await;

    // Assign 1.22.7 first, then 1.22.0, so 1.22.7 becomes deletable.
    for version in ["1.22.7", "1.22.0"] {
        let assign = send(
            app.router.clone(),
            "PUT",
            "/api/server/version",
            Some(json!({ "version": version }).to_string()),
            Some(&cookie),
        )
        .await;
        assert_eq!(assign.status(), StatusCode::OK, "{version}");
    }
    assert!(runner_folder(&app, "1.22.7").exists());

    // Deleting the *unassigned* 1.22.7 removes tarball, download row,
    // runner folder and install row.
    let delete = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);

    assert!(!runner_folder(&app, "1.22.7").exists());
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
        .find(|entry| entry["name"] == "1.22.7")
        .unwrap();
    assert!(entry.get("download").is_none(), "{entry}");
    assert!(entry.get("install").is_none(), "{entry}");

    // The other version (now assigned) is untouched.
    assert!(runner_folder(&app, "1.22.0").exists());
}

#[tokio::test]
async fn delete_conflicts_while_install_in_flight() {
    let (app, cookie) = app_with_session(mock_upstream(None).await, None).await;
    download_to_done(&app, &cookie, "1.22.7").await;

    // Wait out the download's auto-extract, then clear the install row
    // it left behind (done, not claimable) and claim the slot directly:
    // a deterministic stand-in for an extraction racing the delete.
    wait_for_install_state(&app, &cookie, "1.22.7", "done").await;
    engrenage::db::installations::delete_installation(&app.db, "1.22.7".to_owned())
        .await
        .unwrap();
    engrenage::db::installations::acquire_install(&app.db, "1.22.7".to_owned(), false)
        .await
        .unwrap();

    let delete = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(delete.status(), StatusCode::CONFLICT);
    assert!(
        body_string(delete)
            .await
            .contains("\"code\":\"download_already_running\"")
    );
}

#[tokio::test]
async fn startup_recovery_releases_stale_slots() {
    let (app, cookie) = app_with_session(mock_upstream(None).await, None).await;

    // Seed stale rows the way a previous crashed process would leave
    // them: a queued download and a queued installation, plus a leftover
    // extraction temp dir.
    engrenage::db::game_versions::insert_version_if_absent(
        &app.db,
        "1.22.7".to_owned(),
        "stable".to_owned(),
        "manual".to_owned(),
    )
    .await
    .unwrap();
    engrenage::db::game_versions::acquire_download(&app.db, "1.22.7".to_owned(), false)
        .await
        .unwrap();
    engrenage::db::game_versions::mark_running(&app.db, "1.22.7".to_owned())
        .await
        .unwrap();
    engrenage::db::installations::acquire_install(&app.db, "1.22.7".to_owned(), false)
        .await
        .unwrap();

    let leftover = app.data_dir.join("runners/.tmp-1.22.7-1-2");
    std::fs::create_dir_all(&leftover).unwrap();

    // Boot recovery: both lanes release their slots, the temp dir is
    // swept.
    let state = engrenage::state::AppState::new(app.config.clone(), app.db.clone()).unwrap();
    engrenage::versions::recover_interrupted(&state)
        .await
        .unwrap();
    engrenage::install::recover_interrupted(&state)
        .await
        .unwrap();

    let download = engrenage::db::game_versions::find_download(&app.db, "1.22.7".to_owned())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(download.state, "failed");
    assert_eq!(download.error.as_deref(), Some("interrupted by restart"));

    let installation =
        engrenage::db::installations::find_installation(&app.db, "1.22.7".to_owned())
            .await
            .unwrap()
            .unwrap();
    assert_eq!(installation.state, "failed");
    assert_eq!(
        installation.error.as_deref(),
        Some("interrupted by restart")
    );

    assert!(!leftover.exists());

    // And the released slot is usable again: a fresh download is accepted
    // and runs to a full install.
    download_to_done(&app, &cookie, "1.22.7").await;
    wait_for_install_state(&app, &cookie, "1.22.7", "done").await;
}
