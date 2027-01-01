//! Mod management integration coverage against an isolated ModDB fixture.
use std::io::Write;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use axum::{
    Json, Router,
    body::Body,
    http::{Response, StatusCode},
    routing::get,
};

mod common;

use common::{body_string, send};

fn fixture_zip(version: &str) -> Vec<u8> {
    fixture_zip_for("fixture", version)
}

fn fixture_zip_for(mod_id: &str, version: &str) -> Vec<u8> {
    fixture_zip_with_dependencies(mod_id, version, "{}")
}

fn fixture_zip_with_dependencies(mod_id: &str, version: &str, dependencies: &str) -> Vec<u8> {
    fixture_zip_with_metadata(mod_id, version, "both", dependencies)
}

fn fixture_zip_with_side(mod_id: &str, version: &str, side: &str) -> Vec<u8> {
    fixture_zip_with_metadata(mod_id, version, side, "{}")
}

fn fixture_zip_with_metadata(
    mod_id: &str,
    version: &str,
    side: &str,
    dependencies: &str,
) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    writer
        .start_file("modinfo.json", zip::write::SimpleFileOptions::default())
        .expect("start metadata");
    writer
        .write_all(
            format!(
                r#"{{"modid":"{mod_id}","version":"{version}","side":"{side}","dependencies":{dependencies}}}"#
            )
            .as_bytes(),
        )
        .expect("write metadata");
    writer.finish().expect("finish zip").into_inner()
}

async fn upload_archive(
    app: &common::TestApp,
    cookie: &str,
    version: &str,
    expected_revision: u64,
    file_name: &str,
    archive: Vec<u8>,
) -> axum::response::Response {
    upload_archives(
        app,
        cookie,
        version,
        expected_revision,
        &[(file_name, archive)],
    )
    .await
}

async fn upload_archives(
    app: &common::TestApp,
    cookie: &str,
    version: &str,
    expected_revision: u64,
    files: &[(&str, Vec<u8>)],
) -> axum::response::Response {
    let boundary = "engrenage-test-boundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"expectedRevision\"\r\n\r\n{expected_revision}\r\n"
        )
        .as_bytes(),
    );
    for (file_name, archive) in files {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: application/zip\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(archive);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let request = axum::http::Request::builder()
        .method("POST")
        .uri(format!("/api/mods/versions/{version}/upload"))
        .header(
            axum::http::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .header(axum::http::header::COOKIE, cookie)
        .body(Body::from(body))
        .expect("multipart request");
    use tower::ServiceExt;
    app.router
        .clone()
        .oneshot(request)
        .await
        .expect("upload request")
}

async fn mock_moddb() -> String {
    mock_moddb_with_toggle().await.0
}

async fn mock_moddb_with_toggle() -> (String, Arc<AtomicBool>, Arc<AtomicUsize>) {
    let unavailable = Arc::new(AtomicBool::new(false));
    let archive_downloads = Arc::new(AtomicUsize::new(0));
    let archive = fixture_zip("1.0.0");
    let intermediate = fixture_zip("1.5.0");
    let upgrade = fixture_zip("2.0.0");
    let another = fixture_zip_for("another", "1.0.0");
    let another_upgrade = fixture_zip_for("another", "2.0.0");
    let download_counter = Arc::clone(&archive_downloads);
    let app = Router::new()
        .route(
            "/api/gameversions",
            get(|| async {
                r#"{"statuscode":"200","gameversions":[{"tagid":-281569466515455,"name":"1.22.7"}]}"#
            }),
        )
        .route(
            "/api/mods",
            get({
                let unavailable = Arc::clone(&unavailable);
                move || {
                    let unavailable = Arc::clone(&unavailable);
                    async move {
                        if unavailable.load(Ordering::Relaxed) {
                            return (
                                StatusCode::SERVICE_UNAVAILABLE,
                                Json(serde_json::json!({})),
                            );
                        }
                        (
                            StatusCode::OK,
                            Json(serde_json::json!({
                                "statuscode": "200",
                                "mods": [{
                                    "modid": 12,
                                    "name": "Fixture Mod",
                                    "summary": "A safe fixture",
                                    "side": "both"
                                }]
                            })),
                        )
                    }
                }
            }),
        )
        .route(
            "/download/fixture.zip",
            get(move || {
                let archive = archive.clone();
                let archive_downloads = Arc::clone(&download_counter);
                async move {
                    archive_downloads.fetch_add(1, Ordering::Relaxed);
                    Response::builder()
                        .status(StatusCode::OK)
                        .body(Body::from(archive))
                        .expect("response")
                }
            }),
        )
        .route(
            "/download/fixture-v1.5.zip",
            get(move || {
                let intermediate = intermediate.clone();
                async move { Body::from(intermediate) }
            }),
        )
        .route(
            "/download/fixture-v2.zip",
            get(move || {
                let archive = upgrade.clone();
                async move { Body::from(archive) }
            }),
        )
        .route(
            "/download/another.zip",
            get(move || {
                let archive = another.clone();
                async move { Body::from(archive) }
            }),
        )
        .route(
            "/download/invalid.zip",
            get(|| async { Body::from(b"invalid archive".to_vec()) }),
        )
        .route(
            "/download/another-v2.zip",
            get(move || {
                let archive = another_upgrade.clone();
                async move { Body::from(archive) }
            }),
        )
        .route(
            "/download/logo.png",
            get(|| async {
                ([(axum::http::header::CONTENT_TYPE, "image/png")], b"\x89PNG\r\n\x1a\nfixture".to_vec())
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ModDB fixture");
    let address = listener.local_addr().expect("fixture address");
    let download_url = format!("http://{address}/download/fixture.zip");
    let logo_url = format!("http://{address}/download/logo.png");
    let upgrade_url = format!("http://{address}/download/fixture-v2.zip");
    let intermediate_url = format!("http://{address}/download/fixture-v1.5.zip");
    let another_url = format!("http://{address}/download/another.zip");
    let invalid_url = format!("http://{address}/download/invalid.zip");
    let another_upgrade_url = format!("http://{address}/download/another-v2.zip");
    let app = app.route(
        "/api/mod/12",
        get({
            let unavailable = Arc::clone(&unavailable);
            move || {
                let unavailable = Arc::clone(&unavailable);
                let download_url = download_url.clone();
                let upgrade_url = upgrade_url.clone();
                let intermediate_url = intermediate_url.clone();
                let logo_url = logo_url.clone();
                async move {
                    if unavailable.load(Ordering::Relaxed) {
                        return (StatusCode::SERVICE_UNAVAILABLE, Json(serde_json::json!({})));
                    }
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "statuscode": "200",
                            "mod": {
                                "modid": 12,
                                "assetid": 68592,
                                "name": "Fixture Mod",
                                "logofile": logo_url,
                                "text": "<p>Safe fixture</p>",
                                "side": "both",
                                "releases": [{
                                    "releaseid": 44,
                                    "mainfile": download_url,
                                    "filename": "fixture-1.0.0.zip",
                                    "modidstr": "fixture",
                                    "modversion": "1.0.0",
                                    "tags": ["1.22.7"]
                                }, {
                                    "releaseid": 45,
                                    "mainfile": upgrade_url,
                                    "filename": "fixture-2.0.0.zip",
                                    "modidstr": "fixture",
                                    "modversion": "2.0.0",
                                    "tags": ["1.22.7", "1.22.8"]
                                }, {
                                    "releaseid": 49,
                                    "mainfile": intermediate_url,
                                    "filename": "fixture-1.5.0.zip",
                                    "modidstr": "fixture",
                                    "modversion": "1.5.0",
                                    "tags": ["1.22.7"]
                                }, {
                                    "releaseid": 50,
                                    "mainfile": download_url,
                                    "filename": "fixture-unconfirmed.zip",
                                    "modidstr": "fixture",
                                    "modversion": "1.0.0",
                                    "tags": []
                                }]
                            }
                        })),
                    )
                }
            }
        }),
    );
    let app = app.route("/api/mod/13", get(move || {
        let another_url = another_url.clone();
        let invalid_url = invalid_url.clone();
        let another_upgrade_url = another_upgrade_url.clone();
        async move {
            Json(serde_json::json!({
                "statuscode": "200",
                "mod": {
                    "modid": 13, "name": "Another Mod", "text": "Another fixture", "side": "both",
                    "logofile": invalid_url,
                    "releases": [
                        {"releaseid": 46, "mainfile": another_url, "filename": "another-1.0.0.zip",
                            "modidstr": "another", "modversion": "1.0.0", "tags": ["1.22.7"]},
                        {"releaseid": 47, "mainfile": invalid_url, "filename": "another-2.0.0.zip",
                            "modidstr": "another", "modversion": "2.0.0", "tags": ["1.22.7"]},
                        {"releaseid": 48, "mainfile": another_upgrade_url, "filename": "another-2.0.0.zip",
                            "modidstr": "another", "modversion": "2.0.0", "tags": ["1.22.7"]}
                    ]
                }
            }))
        }
    }));
    tokio::spawn(async move {
        axum::serve(listener, app)
            .await
            .expect("serve ModDB fixture");
    });
    (format!("http://{address}"), unavailable, archive_downloads)
}

async fn app_with_installed_version(base: &str) -> (common::TestApp, String) {
    let config = engrenage::config::Config::default();
    let settings = downloader::Settings {
        moddb_base_url: format!("{base}/api/"),
        ..downloader::Settings::default()
    };
    let app = common::test_app_with_config(config, settings);
    let cookie = common::seed_admin_and_login(&app).await;
    std::fs::create_dir_all(app.config.runner_folder("1.22.7")).expect("runner folder");
    let db = app.db.clone();
    db.with_conn_for_test(|conn| {
        conn.execute(
            "INSERT INTO game_versions (name, channel, source, discovered_at) VALUES ('1.22.7', 'stable', 'manual', 0)",
            [],
        )?;
        conn.execute(
            "INSERT INTO installations (version, state, started_at, finished_at) VALUES ('1.22.7', 'done', 0, 0)",
            [],
        )?;
        Ok(())
    })
    .await
    .expect("seed installed version");
    (app, cookie)
}

#[tokio::test]
async fn mod_routes_require_authentication() {
    let base = mock_moddb().await;
    let (app, _) = app_with_installed_version(&base).await;
    for (method, uri) in [
        ("GET", "/api/mods/versions/1.22.7"),
        ("GET", "/api/mods/versions/1.22.7/entries/fixture/thumbnail"),
        ("GET", "/api/mods/catalog?gameVersion=1.22.7"),
        ("GET", "/api/mods/deployment/adoption-preview"),
        ("POST", "/api/mods/deployment/adopt"),
        ("POST", "/api/mods/versions/1.22.7/upload"),
        ("POST", "/api/mods/versions/1.22.7/entries"),
        ("GET", "/api/mods/versions/1.22.7/import-sources"),
        ("POST", "/api/mods/versions/1.22.7/import"),
    ] {
        let response = send(app.router.clone(), method, uri, None, None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[tokio::test]
async fn mod_add_accepts_a_release_without_version_confirmation() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/entries",
        Some(r#"{"modDbId":12,"releaseId":50,"expectedRevision":0}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let job = wait_for_mod_job(&app, &cookie, response).await;
    assert_eq!(job["state"], "done", "{job}");
}

#[tokio::test]
async fn mod_add_persists_verified_archive_without_touching_live_mods() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let live_mods = app.config.server_data_dir().join("Mods");
    std::fs::create_dir_all(&live_mods).expect("live Mods folder");
    std::fs::write(live_mods.join("keep-me.zip"), b"unmanaged").expect("sentinel");

    let catalog = send(
        app.router.clone(),
        "GET",
        "/api/mods/catalog?gameVersion=1.22.7&q=&compatibleOnly=true",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(catalog.status(), StatusCode::OK);
    let catalog: serde_json::Value =
        serde_json::from_str(&body_string(catalog).await).expect("catalog JSON");
    assert_eq!(catalog["versionSupported"], true);
    assert_eq!(catalog["items"][0]["selectedRelease"]["releaseId"], 45);
    assert!(catalog["nextOffset"].is_null());

    for uri in [
        "/api/mods/catalog?gameVersion=1.22.7&sort=unknown",
        "/api/mods/catalog?gameVersion=1.22.7&offset=100001",
    ] {
        let response = send(app.router.clone(), "GET", uri, None, Some(&cookie)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }

    let detail = send(
        app.router.clone(),
        "GET",
        "/api/mods/catalog/12?gameVersion=1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(detail.status(), StatusCode::OK);
    let detail: serde_json::Value =
        serde_json::from_str(&body_string(detail).await).expect("detail JSON");
    assert_eq!(detail["modDbId"], 12);
    assert_eq!(detail["assetId"], 68592);
    assert_eq!(detail["description"], "Safe fixture");
    assert_eq!(detail["descriptionHtml"], "<p>Safe fixture</p>");
    let without_asset = send(
        app.router.clone(),
        "GET",
        "/api/mods/catalog/13?gameVersion=1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(without_asset.status(), StatusCode::OK);
    let without_asset: serde_json::Value =
        serde_json::from_str(&body_string(without_asset).await).expect("detail JSON");
    assert!(without_asset["assetId"].is_null());

    let add = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/entries",
        Some(r#"{"modDbId":12,"releaseId":44,"expectedRevision":0}"#.to_owned()),
        Some(&cookie),
    )
    .await;
    assert_eq!(add.status(), StatusCode::ACCEPTED);
    let operation: serde_json::Value =
        serde_json::from_str(&body_string(add).await).expect("operation JSON");
    let operation_id = operation["id"].as_str().expect("operation id");

    let mut finished = false;
    for _ in 0..200 {
        let response = send(
            app.router.clone(),
            "GET",
            &format!("/api/mods/operations/{operation_id}"),
            None,
            Some(&cookie),
        )
        .await;
        let job: serde_json::Value =
            serde_json::from_str(&body_string(response).await).expect("job JSON");
        if job["state"] == "done" {
            finished = true;
            break;
        }
        assert_ne!(job["state"], "failed", "operation failed: {job}");
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(finished, "mod operation did not complete");

    let list = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(list.status(), StatusCode::OK);
    let manifest: serde_json::Value =
        serde_json::from_str(&body_string(list).await).expect("manifest JSON");
    assert_eq!(manifest["revision"], 1);
    assert_eq!(manifest["mods"][0]["modId"], "fixture");
    assert_eq!(manifest["mods"][0]["thumbnailFileName"], "fixture.png");
    let image = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7/entries/fixture/thumbnail",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(image.status(), StatusCode::OK);
    assert_eq!(image.headers()["content-type"], "image/png");
    assert_eq!(
        axum::body::to_bytes(image.into_body(), 512 * 1024)
            .await
            .expect("thumbnail"),
        b"\x89PNG\r\n\x1a\nfixture".as_slice()
    );
    assert!(
        app.config
            .staged_mods_dir("1.22.7")
            .join("mods/fixture-1.0.0.zip")
            .is_file()
    );
    assert_eq!(
        std::fs::read(live_mods.join("keep-me.zip")).expect("sentinel survives"),
        b"unmanaged"
    );
    assert_eq!(
        std::fs::read_dir(live_mods)
            .expect("list live Mods")
            .count(),
        1
    );
}

async fn wait_for_mod_job(
    app: &common::TestApp,
    cookie: &str,
    operation: axum::response::Response,
) -> serde_json::Value {
    let response: serde_json::Value =
        serde_json::from_str(&body_string(operation).await).expect("job JSON");
    let id = response["id"].as_str().expect("job id");
    for _ in 0..200 {
        let job = send(
            app.router.clone(),
            "GET",
            &format!("/api/mods/operations/{id}"),
            None,
            Some(cookie),
        )
        .await;
        let job: serde_json::Value =
            serde_json::from_str(&body_string(job).await).expect("job JSON");
        if job["state"] == "done" || job["state"] == "failed" {
            return job;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("job did not finish")
}

async fn fixture_add(app: &common::TestApp, cookie: &str) {
    let response = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/entries",
        Some(r#"{"modDbId":12,"releaseId":44,"expectedRevision":0}"#.to_owned()),
        Some(cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let job = wait_for_mod_job(app, cookie, response).await;
    assert_eq!(job["state"], "done", "{job}");
}

#[tokio::test]
async fn local_upload_replaces_same_mod_id_automatically_and_is_removable() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;

    let upload = upload_archive(
        &app,
        &cookie,
        "1.22.7",
        0,
        "private-pack.zip",
        fixture_zip_for("privatepack", "1.0.0"),
    )
    .await;
    assert_eq!(upload.status(), StatusCode::ACCEPTED);
    let job = wait_for_mod_job(&app, &cookie, upload).await;
    assert_eq!(job["state"], "done", "{job}");

    let manifest = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let manifest: serde_json::Value =
        serde_json::from_str(&body_string(manifest).await).expect("manifest JSON");
    assert_eq!(manifest["revision"], 1);
    assert_eq!(manifest["mods"][0]["source"], "local");
    assert_eq!(manifest["mods"][0]["modId"], "privatepack");
    assert!(manifest["mods"][0].get("modDbId").is_none());
    assert!(manifest["mods"][0].get("releaseId").is_none());

    let replacement = upload_archive(
        &app,
        &cookie,
        "1.22.7",
        1,
        "private-pack-v2.zip",
        fixture_zip_for("privatepack", "2.0.0"),
    )
    .await;
    assert_eq!(replacement.status(), StatusCode::ACCEPTED);
    let replacement = wait_for_mod_job(&app, &cookie, replacement).await;
    assert_eq!(replacement["state"], "done", "{replacement}");
    let manifest = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let manifest: serde_json::Value =
        serde_json::from_str(&body_string(manifest).await).expect("manifest JSON");
    assert_eq!(manifest["revision"], 2);
    assert_eq!(manifest["mods"].as_array().unwrap().len(), 1);
    assert_eq!(manifest["mods"][0]["version"], "2.0.0");

    let remove = send(
        app.router.clone(),
        "DELETE",
        "/api/mods/versions/1.22.7/entries/privatepack",
        Some(r#"{"expectedRevision":2}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(remove.status(), StatusCode::OK);
    let manifest: serde_json::Value =
        serde_json::from_str(&body_string(remove).await).expect("manifest JSON");
    assert_eq!(manifest["mods"], serde_json::json!([]));
}

#[tokio::test]
async fn local_batch_upload_imports_valid_archives_and_reports_failures() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;

    let upload = upload_archives(
        &app,
        &cookie,
        "1.22.7",
        0,
        &[
            (
                "private-pack.zip",
                fixture_zip_with_dependencies(
                    "privatepack",
                    "1.0.0",
                    r#"{"missinglib":">=1.0.0"}"#,
                ),
            ),
            ("another.zip", fixture_zip_for("another", "1.0.0")),
        ],
    )
    .await;
    assert_eq!(upload.status(), StatusCode::ACCEPTED);
    let job = wait_for_mod_job(&app, &cookie, upload).await;
    assert_eq!(job["state"], "done", "{job}");

    let manifest = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let manifest: serde_json::Value =
        serde_json::from_str(&body_string(manifest).await).expect("manifest JSON");
    assert_eq!(manifest["revision"], 1);
    assert_eq!(manifest["mods"].as_array().unwrap().len(), 2);
    assert!(
        manifest["mods"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry.get("modDbId").is_none())
    );

    let checked = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/check",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(checked.status(), StatusCode::OK);
    let checked: serde_json::Value =
        serde_json::from_str(&body_string(checked).await).expect("checked manifest");
    assert_eq!(
        checked["check"]["entries"]["privatepack"]["status"],
        "needs_attention"
    );
    assert_eq!(
        checked["check"]["entries"]["privatepack"]["issues"][0]["kind"],
        "missing_dependency"
    );

    let preview = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/preview",
        Some(
            serde_json::json!({
                "targetVersion":"1.22.7",
                "expectedRevision":1
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    assert_eq!(preview.status(), StatusCode::OK);
    let preview: serde_json::Value =
        serde_json::from_str(&body_string(preview).await).expect("deployment preview");
    assert!(
        preview["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|blocker| blocker == "compatibility:privatepack")
    );

    let failed_batch = upload_archives(
        &app,
        &cookie,
        "1.22.7",
        1,
        &[
            ("third.zip", fixture_zip_for("third", "1.0.0")),
            ("bad.zip", b"not a zip".to_vec()),
        ],
    )
    .await;
    assert_eq!(failed_batch.status(), StatusCode::ACCEPTED);
    let result = wait_for_mod_job(&app, &cookie, failed_batch).await;
    assert_eq!(result["state"], "done", "{result}");
    assert_eq!(result["archiveResult"]["processed"], 2);
    assert_eq!(result["archiveResult"]["imported"], 1);
    assert_eq!(
        result["archiveResult"]["failures"][0]["fileName"],
        "bad.zip"
    );
    assert_eq!(
        result["archiveResult"]["failures"][0]["reason"],
        "invalid_archive"
    );
    let manifest = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let manifest: serde_json::Value =
        serde_json::from_str(&body_string(manifest).await).expect("manifest JSON");
    assert_eq!(manifest["revision"], 2);
    assert_eq!(manifest["mods"].as_array().unwrap().len(), 3);

    let invalid_only = upload_archive(
        &app,
        &cookie,
        "1.22.7",
        2,
        "client-only.zip",
        fixture_zip_with_side("clientonly", "1.0.0", "client"),
    )
    .await;
    assert_eq!(invalid_only.status(), StatusCode::ACCEPTED);
    let result = wait_for_mod_job(&app, &cookie, invalid_only).await;
    assert_eq!(result["state"], "done", "{result}");
    assert_eq!(result["archiveResult"]["imported"], 0);
    assert_eq!(
        result["archiveResult"]["failures"][0]["reason"],
        "client_only"
    );

    let manifest = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let manifest: serde_json::Value =
        serde_json::from_str(&body_string(manifest).await).expect("manifest JSON");
    assert_eq!(manifest["revision"], 2);
    assert_eq!(manifest["mods"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn local_upload_replaces_catalog_mod_with_same_id_automatically() {
    let (base, _, archive_downloads) = mock_moddb_with_toggle().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    fixture_add(&app, &cookie).await;
    let downloads_before_upload = archive_downloads.load(Ordering::Relaxed);

    let upload = upload_archive(
        &app,
        &cookie,
        "1.22.7",
        1,
        "fixture-private.zip",
        fixture_zip_for("fixture", "1.0.0"),
    )
    .await;
    assert_eq!(upload.status(), StatusCode::ACCEPTED);
    let job = wait_for_mod_job(&app, &cookie, upload).await;
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(
        archive_downloads.load(Ordering::Relaxed),
        downloads_before_upload,
        "linking uploaded ZIP must not fetch a ModDB archive"
    );

    let manifest = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let manifest: serde_json::Value =
        serde_json::from_str(&body_string(manifest).await).expect("manifest JSON");
    assert_eq!(manifest["revision"], 2);
    assert_eq!(manifest["mods"].as_array().unwrap().len(), 1);
    assert_eq!(manifest["mods"][0]["source"], "local");
    assert_eq!(manifest["mods"][0]["version"], "1.0.0");
    assert_eq!(manifest["mods"][0]["modDbId"], 12);
    assert!(manifest["mods"][0].get("releaseId").is_none());

    let checked = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/check",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(checked.status(), StatusCode::OK);
    let checked: serde_json::Value =
        serde_json::from_str(&body_string(checked).await).expect("checked manifest");
    assert_eq!(
        checked["check"]["entries"]["fixture"]["candidate"]["releaseId"],
        45
    );
    assert!(
        !checked["check"]["entries"]["fixture"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["kind"] == "withdrawn")
    );

    let update = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/entries/fixture/update",
        Some(
            serde_json::json!({
                "releaseId":45,
                "expectedRevision":2
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    assert_eq!(update.status(), StatusCode::ACCEPTED);
    assert_eq!(
        wait_for_mod_job(&app, &cookie, update).await["state"],
        "done"
    );
    let manifest = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let manifest: serde_json::Value =
        serde_json::from_str(&body_string(manifest).await).expect("updated manifest JSON");
    assert_eq!(manifest["revision"], 3);
    assert_eq!(manifest["mods"][0]["version"], "2.0.0");
    assert_eq!(manifest["mods"][0]["releaseId"], 45);
}

#[tokio::test]
async fn local_upload_succeeds_when_best_effort_moddb_link_lookup_fails() {
    let (base, unavailable, _) = mock_moddb_with_toggle().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    unavailable.store(true, Ordering::Relaxed);

    let upload = upload_archive(
        &app,
        &cookie,
        "1.22.7",
        0,
        "fixture-private.zip",
        fixture_zip_for("fixture", "3.0.0"),
    )
    .await;
    assert_eq!(upload.status(), StatusCode::ACCEPTED);
    let job = wait_for_mod_job(&app, &cookie, upload).await;
    assert_eq!(job["state"], "done", "{job}");

    let manifest = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let manifest: serde_json::Value =
        serde_json::from_str(&body_string(manifest).await).expect("manifest JSON");
    assert_eq!(manifest["mods"][0]["modId"], "fixture");
    assert_eq!(manifest["mods"][0]["source"], "local");
    assert!(manifest["mods"][0].get("modDbId").is_none());
    assert!(manifest["mods"][0].get("releaseId").is_none());
}

#[tokio::test]
async fn adoption_imports_live_archives_without_mutating_them_and_requires_conflict_choice() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let assigned = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(r#"{"version":"1.22.7"}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::OK);
    fixture_add(&app, &cookie).await;

    let live = app.config.server_data_dir().join("Mods");
    std::fs::create_dir_all(&live).expect("live Mods");
    let live_archive = fixture_zip_for("fixture", "1.5.0");
    std::fs::write(live.join("fixture-live.zip"), &live_archive).expect("live archive");
    let preview = send(
        app.router.clone(),
        "GET",
        "/api/mods/deployment/adoption-preview",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(preview.status(), StatusCode::OK);
    let preview: serde_json::Value =
        serde_json::from_str(&body_string(preview).await).expect("adoption preview");
    assert_eq!(preview["liveMods"].as_array().unwrap().len(), 1);
    assert_eq!(preview["conflicts"][0]["modId"], "fixture");
    assert_eq!(preview["expectedTargetRevision"], 1);

    let no_decision = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/adopt",
        Some(
            serde_json::json!({
                "liveFingerprint":preview["liveFingerprint"],
                "expectedTargetRevision":1,
                "decisions":[]
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    assert_eq!(no_decision.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        std::fs::read(live.join("fixture-live.zip")).unwrap(),
        live_archive
    );

    let adopted = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/adopt",
        Some(
            serde_json::json!({
                "liveFingerprint":preview["liveFingerprint"],
                "expectedTargetRevision":1,
                "decisions":[{"modId":"fixture","choice":"use_live"}]
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    let status = adopted.status();
    let body = body_string(adopted).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let result: serde_json::Value = serde_json::from_str(&body).expect("adoption result");
    assert_eq!(result["manifest"]["revision"], 2);
    assert_eq!(result["manifest"]["mods"][0]["source"], "local");
    assert_eq!(result["manifest"]["mods"][0]["version"], "1.5.0");
    assert_eq!(result["archiveResult"]["imported"], 1);
    assert!(
        result["archiveResult"]["failures"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        std::fs::read(live.join("fixture-live.zip")).unwrap(),
        live_archive
    );

    let deployment = send(
        app.router.clone(),
        "GET",
        "/api/mods/deployment",
        None,
        Some(&cookie),
    )
    .await;
    let deployment: serde_json::Value =
        serde_json::from_str(&body_string(deployment).await).expect("deployment");
    assert_eq!(deployment["liveState"], "clean");
    assert_eq!(
        deployment["applied"]["mods"][0]["fileName"],
        "fixture-live.zip"
    );
}

#[tokio::test]
async fn adoption_returns_unsupported_entries_without_removing_them() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let assigned = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(r#"{"version":"1.22.7"}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::OK);
    let live = app.config.server_data_dir().join("Mods");
    std::fs::create_dir_all(live.join("legacy-dir")).expect("unsupported directory");
    std::fs::write(live.join("legacy.dll"), b"legacy").expect("unsupported DLL");

    let preview = send(
        app.router.clone(),
        "GET",
        "/api/mods/deployment/adoption-preview",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(preview.status(), StatusCode::OK);
    let preview: serde_json::Value =
        serde_json::from_str(&body_string(preview).await).expect("adoption preview");
    assert_eq!(preview["unsupported"].as_array().unwrap().len(), 2);

    let deployment = send(
        app.router.clone(),
        "GET",
        "/api/mods/deployment",
        None,
        Some(&cookie),
    )
    .await;
    let deployment: serde_json::Value =
        serde_json::from_str(&body_string(deployment).await).expect("deployment");
    assert_eq!(deployment["liveState"], "unsupported");
    assert!(live.join("legacy-dir").is_dir());
    assert_eq!(std::fs::read(live.join("legacy.dll")).unwrap(), b"legacy");

    let adopted = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/adopt",
        Some(
            serde_json::json!({
                "liveFingerprint":preview["liveFingerprint"],
                "expectedTargetRevision":0,
                "decisions":[]
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    let status = adopted.status();
    let body = body_string(adopted).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let result: serde_json::Value = serde_json::from_str(&body).expect("adoption result");
    assert_eq!(result["archiveResult"]["imported"], 0);
    assert_eq!(
        result["archiveResult"]["failures"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(!app.config.staged_mods_dir("1.22.7").exists());
    assert!(live.join("legacy-dir").is_dir());
    assert_eq!(std::fs::read(live.join("legacy.dll")).unwrap(), b"legacy");
}

#[tokio::test]
async fn adoption_imports_valid_live_archive_and_reports_unsupported_file() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let assigned = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(r#"{"version":"1.22.7"}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::OK);
    let live = app.config.server_data_dir().join("Mods");
    std::fs::create_dir_all(&live).expect("live Mods");
    std::fs::write(live.join("valid.zip"), fixture_zip_for("validmod", "1.0.0"))
        .expect("valid archive");
    std::fs::write(live.join("readme.txt"), b"not a mod").expect("unsupported file");

    let preview = send(
        app.router.clone(),
        "GET",
        "/api/mods/deployment/adoption-preview",
        None,
        Some(&cookie),
    )
    .await;
    let preview: serde_json::Value =
        serde_json::from_str(&body_string(preview).await).expect("adoption preview");
    let adopted = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/adopt",
        Some(
            serde_json::json!({
                "liveFingerprint":preview["liveFingerprint"],
                "expectedTargetRevision":0,
                "decisions":[]
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    let status = adopted.status();
    let body = body_string(adopted).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let result: serde_json::Value = serde_json::from_str(&body).expect("adoption result");
    assert_eq!(result["manifest"]["revision"], 1);
    assert_eq!(result["archiveResult"]["imported"], 1);
    assert_eq!(
        result["archiveResult"]["failures"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        result["archiveResult"]["failures"][0]["fileName"],
        "readme.txt"
    );
    assert!(live.join("readme.txt").exists());
    let deployment = send(
        app.router.clone(),
        "GET",
        "/api/mods/deployment",
        None,
        Some(&cookie),
    )
    .await;
    let deployment: serde_json::Value =
        serde_json::from_str(&body_string(deployment).await).expect("deployment");
    assert_eq!(deployment["liveState"], "unsupported");
}

#[tokio::test]
async fn adoption_rejects_live_changes_after_preview_without_changing_staging() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let assigned = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(r#"{"version":"1.22.7"}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::OK);
    let live = app.config.server_data_dir().join("Mods");
    std::fs::create_dir_all(&live).expect("live Mods");
    std::fs::write(
        live.join("fixture-live.zip"),
        fixture_zip_for("fixture", "1.0.0"),
    )
    .expect("live archive");
    let preview = send(
        app.router.clone(),
        "GET",
        "/api/mods/deployment/adoption-preview",
        None,
        Some(&cookie),
    )
    .await;
    let preview: serde_json::Value =
        serde_json::from_str(&body_string(preview).await).expect("adoption preview");
    std::fs::write(
        live.join("fixture-live.zip"),
        fixture_zip_for("fixture", "2.0.0"),
    )
    .expect("changed live archive");
    let adopted = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/adopt",
        Some(
            serde_json::json!({
                "liveFingerprint":preview["liveFingerprint"],
                "expectedTargetRevision":0,
                "decisions":[]
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    assert_eq!(adopted.status(), StatusCode::CONFLICT);
    assert!(!app.config.staged_mods_dir("1.22.7").exists());
}

#[tokio::test]
async fn deployment_reviews_applies_and_detects_external_drift() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    fixture_add(&app, &cookie).await;
    let assigned = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(r#"{"version":"1.22.7"}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::CONFLICT);

    let review = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/preview",
        Some(r#"{"targetVersion":"1.22.7","expectedRevision":1}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(review.status(), StatusCode::OK);
    let review: serde_json::Value = serde_json::from_str(&body_string(review).await).unwrap();
    assert_eq!(review["added"][0]["modId"], "fixture");
    assert_eq!(review["blockers"], serde_json::json!([]));
    let token = review["token"].as_str().unwrap();

    let stale = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/apply",
        Some(
            serde_json::json!({
                "targetVersion":"1.22.7", "expectedRevision":1,
                "previewToken":"stale"
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::ACCEPTED);
    let stale = wait_for_mod_job(&app, &cookie, stale).await;
    assert_eq!(stale["state"], "failed");
    assert_eq!(stale["error"], "revision_conflict");
    let applied = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/apply",
        Some(
            serde_json::json!({
                "targetVersion":"1.22.7", "expectedRevision":1,
                "previewToken":token
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    assert_eq!(applied.status(), StatusCode::ACCEPTED);
    let applied = wait_for_mod_job(&app, &cookie, applied).await;
    assert_eq!(applied["state"], "done", "{applied}");
    let live = app.config.server_data_dir().join("Mods");
    assert_eq!(
        std::fs::read(live.join("fixture-1.0.0.zip")).unwrap(),
        std::fs::read(
            app.config
                .staged_mods_dir("1.22.7")
                .join("mods/fixture-1.0.0.zip")
        )
        .unwrap()
    );
    let status = send(
        app.router.clone(),
        "GET",
        "/api/mods/deployment",
        None,
        Some(&cookie),
    )
    .await;
    let status: serde_json::Value = serde_json::from_str(&body_string(status).await).unwrap();
    assert_eq!(status["liveState"], "clean");
    assert_eq!(status["activeVersion"], "1.22.7");

    std::fs::write(live.join("unexpected.zip"), b"outside").unwrap();
    let status = send(
        app.router.clone(),
        "GET",
        "/api/mods/deployment",
        None,
        Some(&cookie),
    )
    .await;
    let status: serde_json::Value = serde_json::from_str(&body_string(status).await).unwrap();
    assert_eq!(status["liveState"], "drift");
    let review = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/preview",
        Some(r#"{"targetVersion":"1.22.7","expectedRevision":1}"#.into()),
        Some(&cookie),
    )
    .await;
    let review: serde_json::Value = serde_json::from_str(&body_string(review).await).unwrap();
    assert!(
        review["blockers"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("drift"))
    );
}

#[tokio::test]
async fn unmanaged_live_mods_block_deployment_without_deleting_files() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let live = app.config.server_data_dir().join("Mods");
    std::fs::create_dir_all(&live).unwrap();
    std::fs::write(live.join("keep.zip"), b"unmanaged").unwrap();
    let review = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/preview",
        Some(r#"{"targetVersion":"1.22.7","expectedRevision":0}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(review.status(), StatusCode::OK);
    let review: serde_json::Value = serde_json::from_str(&body_string(review).await).unwrap();
    assert!(
        review["blockers"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("unmanaged"))
    );
    assert_eq!(std::fs::read(live.join("keep.zip")).unwrap(), b"unmanaged");
}

#[tokio::test]
async fn deployment_replaces_and_removes_old_archives_after_review() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let assigned = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(r#"{"version":"1.22.7"}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::OK);
    fixture_add(&app, &cookie).await;

    for (revision, warnings) in [(1, vec![]), (2, vec![]), (3, vec!["remove_all"])] {
        if revision == 2 {
            std::fs::create_dir_all(app.config.server_data_dir().join("Saves")).unwrap();
            std::fs::write(
                app.config.server_data_dir().join("serverconfig.json"),
                b"{}",
            )
            .unwrap();
            let update = send(
                app.router.clone(),
                "POST",
                "/api/mods/versions/1.22.7/entries/fixture/update",
                Some(r#"{"releaseId":45,"expectedRevision":1}"#.into()),
                Some(&cookie),
            )
            .await;
            assert_eq!(update.status(), StatusCode::ACCEPTED);
            assert_eq!(
                wait_for_mod_job(&app, &cookie, update).await["state"],
                "done"
            );
        }
        if revision == 3 {
            let remove = send(
                app.router.clone(),
                "DELETE",
                "/api/mods/versions/1.22.7/entries/fixture",
                Some(r#"{"expectedRevision":2}"#.into()),
                Some(&cookie),
            )
            .await;
            assert_eq!(remove.status(), StatusCode::OK);
        }
        let preview = send(
            app.router.clone(),
            "POST",
            "/api/mods/deployment/preview",
            Some(
                serde_json::json!({"targetVersion":"1.22.7","expectedRevision":revision})
                    .to_string(),
            ),
            Some(&cookie),
        )
        .await;
        assert_eq!(preview.status(), StatusCode::OK);
        let preview: serde_json::Value = serde_json::from_str(&body_string(preview).await).unwrap();
        assert_eq!(preview["blockers"], serde_json::json!([]));
        assert_eq!(preview["warnings"], serde_json::json!(warnings));
        let apply = send(
            app.router.clone(),
            "POST",
            "/api/mods/deployment/apply",
            Some(
                serde_json::json!({
                    "targetVersion":"1.22.7","expectedRevision":revision,
                    "previewToken":preview["token"]
                })
                .to_string(),
            ),
            Some(&cookie),
        )
        .await;
        assert_eq!(apply.status(), StatusCode::ACCEPTED);
        assert_eq!(
            wait_for_mod_job(&app, &cookie, apply).await["state"],
            "done"
        );
    }
    let live = app.config.server_data_dir().join("Mods");
    assert_eq!(std::fs::read_dir(live).unwrap().count(), 0);
    let snapshot: serde_json::Value =
        serde_json::from_slice(&std::fs::read(app.data_dir.join("mod-deployment.json")).unwrap())
            .unwrap();
    assert_eq!(snapshot["mods"], serde_json::json!([]));
}

#[tokio::test]
async fn server_start_requires_applied_mods_and_rejects_live_drift() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let assigned = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(r#"{"version":"1.22.7"}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::OK);
    fixture_add(&app, &cookie).await;

    let start = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(start.status(), StatusCode::CONFLICT);
    let error: serde_json::Value = serde_json::from_str(&body_string(start).await).unwrap();
    assert_eq!(error["code"], "mods_not_applied");

    let preview = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/preview",
        Some(r#"{"targetVersion":"1.22.7","expectedRevision":1}"#.into()),
        Some(&cookie),
    )
    .await;
    let preview: serde_json::Value = serde_json::from_str(&body_string(preview).await).unwrap();
    let apply = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/apply",
        Some(
            serde_json::json!({
                "targetVersion":"1.22.7","expectedRevision":1,
                "previewToken":preview["token"]
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    assert_eq!(
        wait_for_mod_job(&app, &cookie, apply).await["state"],
        "done"
    );
    let mut config = app.state.config.get();
    config.server.child_command = Some(vec![
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scripts/fixtures/fake-vs-server.sh"
        )
        .into(),
    ]);
    config.server.port = common::available_tcp_port();
    app.state.config.set(config).unwrap();
    let start = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(start.status(), StatusCode::OK);
    let stop = send(
        app.router.clone(),
        "POST",
        "/api/server/stop",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(stop.status(), StatusCode::OK);

    std::fs::write(
        app.config.server_data_dir().join("Mods/extra.zip"),
        b"external",
    )
    .unwrap();
    let start = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(start.status(), StatusCode::CONFLICT);
    let error: serde_json::Value = serde_json::from_str(&body_string(start).await).unwrap();
    assert_eq!(error["code"], "mods_not_applied");
}

#[tokio::test]
async fn activating_a_clean_prepared_version_keeps_old_staging_intact() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let assigned = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(r#"{"version":"1.22.7"}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::OK);
    fixture_add(&app, &cookie).await;
    seed_import_target(&app).await;

    let preview = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/preview",
        Some(r#"{"targetVersion":"1.22.7","expectedRevision":1}"#.into()),
        Some(&cookie),
    )
    .await;
    let preview: serde_json::Value = serde_json::from_str(&body_string(preview).await).unwrap();
    let apply = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/apply",
        Some(
            serde_json::json!({
                "targetVersion":"1.22.7","expectedRevision":1,
                "previewToken":preview["token"]
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    assert_eq!(
        wait_for_mod_job(&app, &cookie, apply).await["state"],
        "done"
    );
    std::fs::create_dir_all(app.config.server_data_dir().join("Saves")).unwrap();
    std::fs::write(
        app.config.server_data_dir().join("serverconfig.json"),
        b"{}",
    )
    .unwrap();

    let preview = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/preview",
        Some(r#"{"targetVersion":"1.22.8","expectedRevision":0}"#.into()),
        Some(&cookie),
    )
    .await;
    let preview: serde_json::Value = serde_json::from_str(&body_string(preview).await).unwrap();
    assert_eq!(preview["removed"].as_array().unwrap().len(), 1);
    assert_eq!(preview["blockers"], serde_json::json!([]));
    let apply = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/apply",
        Some(
            serde_json::json!({
                "targetVersion":"1.22.8","expectedRevision":0,
                "previewToken":preview["token"]
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    assert_eq!(
        wait_for_mod_job(&app, &cookie, apply).await["state"],
        "done"
    );
    let status = send(
        app.router.clone(),
        "GET",
        "/api/mods/deployment",
        None,
        Some(&cookie),
    )
    .await;
    let status: serde_json::Value = serde_json::from_str(&body_string(status).await).unwrap();
    assert_eq!(status["activeVersion"], "1.22.8");
    assert_eq!(status["applied"]["gameVersion"], "1.22.8");
    assert_eq!(
        std::fs::read_dir(app.config.server_data_dir().join("Mods"))
            .unwrap()
            .count(),
        0
    );
    assert!(
        app.config
            .staged_mods_dir("1.22.7")
            .join("mods/fixture-1.0.0.zip")
            .exists()
    );
}

#[tokio::test]
async fn offline_compatibility_is_visible_but_does_not_require_a_checkbox() {
    let (base, unavailable, _) = mock_moddb_with_toggle().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let assigned = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(r#"{"version":"1.22.7"}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::OK);
    fixture_add(&app, &cookie).await;
    unavailable.store(true, Ordering::Relaxed);

    let preview = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/preview",
        Some(r#"{"targetVersion":"1.22.7","expectedRevision":1}"#.into()),
        Some(&cookie),
    )
    .await;
    let preview: serde_json::Value = serde_json::from_str(&body_string(preview).await).unwrap();
    assert_eq!(preview["unknown"].as_array().unwrap().len(), 1);
    assert!(
        preview["unknown"][0]
            .as_str()
            .unwrap()
            .starts_with("fixture:")
    );
    let apply = send(
        app.router.clone(),
        "POST",
        "/api/mods/deployment/apply",
        Some(
            serde_json::json!({
                "targetVersion":"1.22.7","expectedRevision":1,
                "previewToken":preview["token"]
            })
            .to_string(),
        ),
        Some(&cookie),
    )
    .await;
    assert_eq!(
        wait_for_mod_job(&app, &cookie, apply).await["state"],
        "done"
    );
}

async fn seed_import_target(app: &common::TestApp) {
    std::fs::create_dir_all(app.config.runner_folder("1.22.8")).expect("target runner");
    app.db
        .with_conn_for_test(|conn| {
            conn.execute(
                "INSERT INTO game_versions (name, channel, source, discovered_at) VALUES ('1.22.8', 'stable', 'manual', 0)",
                [],
            )?;
            conn.execute(
                "INSERT INTO installations (version, state, started_at, finished_at) VALUES ('1.22.8', 'done', 0, 0)",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("seed target version");
}

async fn request_import(
    app: &common::TestApp,
    cookie: &str,
    target: &str,
    source: &str,
    source_revision: u64,
    target_revision: u64,
) -> axum::response::Response {
    send(
        app.router.clone(),
        "POST",
        &format!("/api/mods/versions/{target}/import"),
        Some(
            serde_json::json!({
                "sourceVersion": source,
                "expectedSourceRevision": source_revision,
                "expectedTargetRevision": target_revision,
            })
            .to_string(),
        ),
        Some(cookie),
    )
    .await
}

#[tokio::test]
async fn import_copies_exact_archive_and_preserves_source_and_live_mods() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    fixture_add(&app, &cookie).await;
    let live = app.config.server_data_dir().join("Mods");
    std::fs::create_dir_all(&live).expect("live Mods");
    std::fs::write(live.join("keep.zip"), b"live").expect("live sentinel");
    let original = std::fs::read(
        app.config
            .staged_mods_dir("1.22.7")
            .join("mods/fixture-1.0.0.zip"),
    )
    .expect("source archive");

    let sources = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.8/import-sources",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(sources.status(), StatusCode::OK);
    let sources: serde_json::Value =
        serde_json::from_str(&body_string(sources).await).expect("sources");
    assert_eq!(sources["sources"][0]["modCount"], 1);
    assert_eq!(sources["sources"][0]["revision"], 1);

    let import = request_import(&app, &cookie, "1.22.8", "1.22.7", 1, 0).await;
    assert_eq!(import.status(), StatusCode::ACCEPTED);
    let job = wait_for_mod_job(&app, &cookie, import).await;
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(job["gameVersion"], "1.22.8");
    assert_eq!(job["bytes"], original.len() as u64);

    let check = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.8/check",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(check.status(), StatusCode::OK);
    let checked: serde_json::Value =
        serde_json::from_str(&body_string(check).await).expect("target check");
    assert_eq!(checked["mods"][0]["releaseId"], 44);
    assert_eq!(checked["mods"][0]["version"], "1.0.0");
    assert_eq!(
        checked["check"]["entries"]["fixture"]["status"],
        "update_required"
    );
    assert_eq!(checked["revision"], 1);
    assert_eq!(
        std::fs::read(
            app.config
                .staged_mods_dir("1.22.8")
                .join("mods/fixture-1.0.0.zip")
        )
        .expect("target archive"),
        original
    );
    assert_eq!(
        std::fs::read(
            app.config
                .staged_mods_dir("1.22.7")
                .join("mods/fixture-1.0.0.zip")
        )
        .expect("original archive"),
        original
    );
    let source = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let source: serde_json::Value =
        serde_json::from_str(&body_string(source).await).expect("source manifest");
    assert_eq!(source["revision"], 1);
    assert_eq!(source["mods"][0]["releaseId"], 44);
    assert_eq!(
        std::fs::read(live.join("keep.zip")).expect("live sentinel"),
        b"live"
    );
}

#[tokio::test]
async fn import_rejects_invalid_source_target_and_revisions() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    fixture_add(&app, &cookie).await;
    for (source, target, source_revision, target_revision, status) in [
        ("1.22.7", "1.22.7", 1, 1, StatusCode::BAD_REQUEST),
        ("1.22.9", "1.22.8", 0, 0, StatusCode::CONFLICT),
        ("1.22.8", "1.22.7", 0, 1, StatusCode::CONFLICT),
        ("1.22.7", "1.22.8", 0, 0, StatusCode::CONFLICT),
        ("1.22.7", "1.22.8", 1, 1, StatusCode::CONFLICT),
    ] {
        let response = request_import(
            &app,
            &cookie,
            target,
            source,
            source_revision,
            target_revision,
        )
        .await;
        assert_eq!(response.status(), status, "source {source} target {target}");
    }
    let import = request_import(&app, &cookie, "1.22.8", "1.22.7", 1, 0).await;
    assert_eq!(
        wait_for_mod_job(&app, &cookie, import).await["state"],
        "done"
    );
    let second = request_import(&app, &cookie, "1.22.8", "1.22.7", 1, 1).await;
    assert_eq!(second.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn cross_version_import_reports_corrupt_archive_and_preserves_source() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    fixture_add(&app, &cookie).await;
    let source = app
        .config
        .staged_mods_dir("1.22.7")
        .join("mods/fixture-1.0.0.zip");
    std::fs::write(&source, b"tampered").expect("corrupt source");
    let import = request_import(&app, &cookie, "1.22.8", "1.22.7", 1, 0).await;
    assert_eq!(import.status(), StatusCode::ACCEPTED);
    let job = wait_for_mod_job(&app, &cookie, import).await;
    assert_eq!(job["state"], "done");
    assert_eq!(job["archiveResult"]["imported"], 0);
    assert_eq!(
        job["archiveResult"]["failures"][0]["reason"],
        "integrity_mismatch"
    );
    assert_eq!(
        std::fs::read(source).expect("source unchanged"),
        b"tampered"
    );
    let target = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.8",
        None,
        Some(&cookie),
    )
    .await;
    let target: serde_json::Value =
        serde_json::from_str(&body_string(target).await).expect("target");
    assert_eq!(target["revision"], 0);
    assert_eq!(target["mods"].as_array().expect("mods").len(), 0);
}

#[tokio::test]
async fn cross_version_import_copies_valid_archives_while_reporting_corrupt_ones() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    let uploaded = upload_archives(
        &app,
        &cookie,
        "1.22.7",
        0,
        &[
            ("fixture.zip", fixture_zip_for("fixture", "1.0.0")),
            ("another.zip", fixture_zip_for("another", "1.0.0")),
        ],
    )
    .await;
    let source_job = wait_for_mod_job(&app, &cookie, uploaded).await;
    assert_eq!(source_job["state"], "done", "{source_job}");
    let source = app
        .config
        .staged_mods_dir("1.22.7")
        .join("mods/fixture.zip");
    std::fs::write(&source, b"tampered").expect("corrupt source archive");

    let import = request_import(&app, &cookie, "1.22.8", "1.22.7", 1, 0).await;
    let result = wait_for_mod_job(&app, &cookie, import).await;
    assert_eq!(result["state"], "done", "{result}");
    assert_eq!(result["archiveResult"]["imported"], 1);
    assert_eq!(
        result["archiveResult"]["failures"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        result["archiveResult"]["failures"][0]["fileName"],
        "fixture.zip"
    );

    let target = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.8",
        None,
        Some(&cookie),
    )
    .await;
    let target: serde_json::Value =
        serde_json::from_str(&body_string(target).await).expect("target manifest");
    assert_eq!(target["revision"], 1);
    assert_eq!(target["mods"].as_array().unwrap().len(), 1);
    assert_eq!(target["mods"][0]["modId"], "another");
}

#[tokio::test]
async fn cross_version_import_reports_missing_thumbnail_without_dropping_metadata() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    fixture_add(&app, &cookie).await;
    let image = app
        .config
        .staged_mods_dir("1.22.7")
        .join("images/fixture.png");
    std::fs::remove_file(image).expect("damage source image");
    let import = request_import(&app, &cookie, "1.22.8", "1.22.7", 1, 0).await;
    let job = wait_for_mod_job(&app, &cookie, import).await;
    assert_eq!(job["state"], "done");
    assert_eq!(job["archiveResult"]["imported"], 0);
    assert_eq!(
        job["archiveResult"]["failures"][0]["reason"],
        "missing_thumbnail"
    );
    assert!(!app.config.staged_mods_dir("1.22.8").exists());
    assert!(
        app.config
            .staged_mods_dir("1.22.7")
            .join("mods/fixture-1.0.0.zip")
            .exists()
    );
}

#[tokio::test]
async fn deleting_inactive_runner_cleans_only_its_mod_set() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    let assign = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(r#"{"version":"1.22.7"}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assign.status(), StatusCode::OK);
    fixture_add(&app, &cookie).await;
    let import = request_import(&app, &cookie, "1.22.8", "1.22.7", 1, 0).await;
    assert_eq!(
        wait_for_mod_job(&app, &cookie, import).await["state"],
        "done"
    );
    let delete_active = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.7/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(delete_active.status(), StatusCode::CONFLICT);
    let delete = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.8/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);
    assert!(!app.config.staged_mods_dir("1.22.8").exists());
    assert!(!app.config.runner_folder("1.22.8").exists());
    assert!(
        app.config
            .staged_mods_dir("1.22.7")
            .join("mods/fixture-1.0.0.zip")
            .exists()
    );
}

#[tokio::test]
async fn import_check_keeps_copied_mods_when_moddb_is_unavailable() {
    let (base, unavailable, _) = mock_moddb_with_toggle().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    fixture_add(&app, &cookie).await;
    let import = request_import(&app, &cookie, "1.22.8", "1.22.7", 1, 0).await;
    assert_eq!(
        wait_for_mod_job(&app, &cookie, import).await["state"],
        "done"
    );
    unavailable.store(true, Ordering::Relaxed);

    let check = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.8/check",
        None,
        Some(&cookie),
    )
    .await;
    let checked: serde_json::Value =
        serde_json::from_str(&body_string(check).await).expect("offline check");
    assert_eq!(checked["checkUnavailable"], true);
    assert_eq!(checked["mods"][0]["releaseId"], 44);
    assert_eq!(checked["revision"], 1);
}

#[tokio::test]
async fn imported_mods_reuse_normal_update_and_remove_actions() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    fixture_add(&app, &cookie).await;
    let add = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/entries",
        Some(r#"{"modDbId":13,"releaseId":46,"expectedRevision":1}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(wait_for_mod_job(&app, &cookie, add).await["state"], "done");
    let import = request_import(&app, &cookie, "1.22.8", "1.22.7", 2, 0).await;
    assert_eq!(
        wait_for_mod_job(&app, &cookie, import).await["state"],
        "done"
    );
    let check = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.8/check",
        None,
        Some(&cookie),
    )
    .await;
    let manifest: serde_json::Value =
        serde_json::from_str(&body_string(check).await).expect("checked import");
    assert_eq!(manifest["mods"].as_array().expect("mods").len(), 2);
    assert_eq!(
        manifest["check"]["entries"]["fixture"]["status"],
        "update_required"
    );
    assert_eq!(
        manifest["check"]["entries"]["another"]["status"],
        "no_compatible_release"
    );

    let update = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.8/entries/fixture/update",
        Some(r#"{"releaseId":45,"expectedRevision":1}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(
        wait_for_mod_job(&app, &cookie, update).await["state"],
        "done"
    );
    let remove = send(
        app.router.clone(),
        "DELETE",
        "/api/mods/versions/1.22.8/entries/another",
        Some(r#"{"expectedRevision":2}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(remove.status(), StatusCode::OK);
    let target: serde_json::Value =
        serde_json::from_str(&body_string(remove).await).expect("updated target");
    assert_eq!(target["revision"], 3);
    assert_eq!(target["mods"].as_array().expect("mods").len(), 1);
    assert_eq!(target["mods"][0]["releaseId"], 45);

    let source = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let original: serde_json::Value =
        serde_json::from_str(&body_string(source).await).expect("source");
    assert_eq!(original["revision"], 2);
    assert_eq!(original["mods"].as_array().expect("mods").len(), 2);
    assert_eq!(original["mods"][0]["releaseId"], 44);
    assert_eq!(original["mods"][1]["releaseId"], 46);
}

#[tokio::test]
async fn failed_candidate_creation_preserves_empty_target_and_can_retry() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    fixture_add(&app, &cookie).await;
    let candidate = app.config.staging_dir().join(".1.22.8.candidate");
    std::fs::write(&candidate, b"blocked").expect("simulate unavailable candidate storage");
    let import = request_import(&app, &cookie, "1.22.8", "1.22.7", 1, 0).await;
    assert_eq!(
        wait_for_mod_job(&app, &cookie, import).await["state"],
        "failed"
    );
    assert!(!app.config.staged_mods_dir("1.22.8").exists());
    std::fs::remove_file(candidate).expect("clear storage fault");

    let retry = request_import(&app, &cookie, "1.22.8", "1.22.7", 1, 0).await;
    assert_eq!(
        wait_for_mod_job(&app, &cookie, retry).await["state"],
        "done"
    );
}

#[tokio::test]
async fn interrupted_import_candidate_is_removed_before_serving_reads() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    fixture_add(&app, &cookie).await;
    let candidate = app.config.staging_dir().join(".1.22.8.candidate");
    std::fs::create_dir(&candidate).expect("interrupted candidate");
    std::fs::create_dir(candidate.join("mods")).expect("partial copy");
    std::fs::write(candidate.join("mods/fixture-1.0.0.zip"), b"partial")
        .expect("unfinished archive");

    app.state
        .services
        .mods
        .recover_interrupted()
        .await
        .expect("startup recovery");
    assert!(!candidate.exists());
    let target = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.8",
        None,
        Some(&cookie),
    )
    .await;
    let target: serde_json::Value =
        serde_json::from_str(&body_string(target).await).expect("empty target");
    assert_eq!(target["revision"], 0);
    assert_eq!(target["mods"].as_array().expect("mods").len(), 0);
    assert!(
        app.config
            .staged_mods_dir("1.22.7")
            .join("mods/fixture-1.0.0.zip")
            .exists()
    );
}

#[tokio::test]
async fn deleting_target_during_import_cannot_resurrect_staging() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    fixture_add(&app, &cookie).await;
    let import = request_import(&app, &cookie, "1.22.8", "1.22.7", 1, 0).await;
    assert_eq!(import.status(), StatusCode::ACCEPTED);
    let delete = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.8/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);
    let job = wait_for_mod_job(&app, &cookie, import).await;
    assert!(job["state"] == "done" || job["state"] == "failed", "{job}");
    assert!(!app.config.staged_mods_dir("1.22.8").exists());
    assert!(!app.config.runner_folder("1.22.8").exists());
    assert!(app.config.staged_mods_dir("1.22.7").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn failed_staging_cleanup_keeps_runner_row_for_retry() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    let outside = app.data_dir.join("outside-staging");
    std::fs::create_dir(&outside).expect("outside directory");
    std::fs::write(outside.join("keep.txt"), b"keep").expect("outside sentinel");
    let staging = app.config.staged_mods_dir("1.22.8");
    std::fs::create_dir_all(staging.parent().expect("staging root")).expect("staging root");
    std::os::unix::fs::symlink(&outside, &staging).expect("unsafe staging link");

    let failed = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.8/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(failed.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        std::fs::read(outside.join("keep.txt")).expect("outside"),
        b"keep"
    );
    assert!(
        engrenage::db::installations::find_installation(&app.db, "1.22.8".to_owned())
            .await
            .expect("installation row")
            .is_some()
    );
    std::fs::remove_file(staging).expect("remove unsafe link");
    let retry = send(
        app.router.clone(),
        "DELETE",
        "/api/versions/1.22.8/download",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(retry.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn assignment_refuses_different_runner_while_live_mods_exist() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    seed_import_target(&app).await;
    let assign = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(r#"{"version":"1.22.7"}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(assign.status(), StatusCode::OK);
    fixture_add(&app, &cookie).await;
    let live = app.config.server_data_dir().join("Mods");
    std::fs::create_dir_all(&live).expect("live Mods");
    std::fs::write(live.join("keep.zip"), b"old live mod").expect("live archive");

    let switch = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(r#"{"version":"1.22.8"}"#.into()),
        Some(&cookie),
    )
    .await;
    assert_eq!(switch.status(), StatusCode::CONFLICT);
    let error: serde_json::Value =
        serde_json::from_str(&body_string(switch).await).expect("guard error");
    assert_eq!(error["code"], "mods_not_applied");
    let assigned = send(
        app.router.clone(),
        "GET",
        "/api/server/version",
        None,
        Some(&cookie),
    )
    .await;
    let assigned: serde_json::Value =
        serde_json::from_str(&body_string(assigned).await).expect("assignment");
    assert_eq!(assigned["version"], "1.22.7");
    assert_eq!(
        std::fs::read(live.join("keep.zip")).expect("live"),
        b"old live mod"
    );
}

#[tokio::test]
async fn add_succeeds_without_retraction_evidence() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/entries",
        Some(r#"{"modDbId":12,"releaseId":44,"expectedRevision":0}"#.to_owned()),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let job = wait_for_mod_job(&app, &cookie, response).await;
    assert_eq!(job["state"], "done", "{job}");
    let list = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let manifest: serde_json::Value =
        serde_json::from_str(&body_string(list).await).expect("manifest");
    assert_eq!(manifest["revision"], 1);
    assert_eq!(manifest["mods"][0]["releaseId"], 44);
}

#[tokio::test]
async fn check_offers_newest_release_without_retraction_evidence() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    fixture_add(&app, &cookie).await;

    let check = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/check",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(check.status(), StatusCode::OK);
    let checked: serde_json::Value =
        serde_json::from_str(&body_string(check).await).expect("check");
    assert_eq!(
        checked["check"]["entries"]["fixture"]["candidate"]["releaseId"],
        45
    );
    assert_eq!(
        checked["check"]["entries"]["fixture"]["status"],
        "update_available"
    );
}

#[tokio::test]
async fn missing_thumbnail_falls_back_without_hiding_the_saved_mod() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    fixture_add(&app, &cookie).await;
    std::fs::remove_file(
        app.config
            .staged_mods_dir("1.22.7")
            .join("images/fixture.png"),
    )
    .expect("remove image");
    let list = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(list.status(), StatusCode::OK);
    let list: serde_json::Value = serde_json::from_str(&body_string(list).await).expect("manifest");
    assert!(list["mods"][0]["thumbnailFileName"].is_null());
    let image = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7/entries/fixture/thumbnail",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(image.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn check_update_and_remove_are_persisted_without_changing_live_mods() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let live = app.config.server_data_dir().join("Mods");
    std::fs::create_dir_all(&live).expect("live dir");
    std::fs::write(live.join("sentinel.zip"), b"keep").expect("sentinel");
    fixture_add(&app, &cookie).await;

    let check = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/check",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(check.status(), StatusCode::OK);
    let checked: serde_json::Value =
        serde_json::from_str(&body_string(check).await).expect("check JSON");
    assert_eq!(checked["revision"], 1);
    assert_eq!(
        checked["check"]["entries"]["fixture"]["status"],
        "update_available"
    );
    assert_eq!(
        checked["check"]["entries"]["fixture"]["candidate"]["releaseId"],
        45
    );

    let stale = send(
        app.router.clone(),
        "DELETE",
        "/api/mods/versions/1.22.7/entries/fixture",
        Some(r#"{"expectedRevision":0}"#.to_owned()),
        Some(&cookie),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);

    let update = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/entries/fixture/update",
        Some(r#"{"releaseId":45,"expectedRevision":1}"#.to_owned()),
        Some(&cookie),
    )
    .await;
    assert_eq!(update.status(), StatusCode::ACCEPTED);
    assert_eq!(
        wait_for_mod_job(&app, &cookie, update).await["state"],
        "done"
    );
    let staging = app.config.staged_mods_dir("1.22.7").join("mods");
    assert!(!staging.join("fixture-1.0.0.zip").exists());
    assert!(staging.join("fixture-2.0.0.zip").is_file());

    let list = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let list: serde_json::Value =
        serde_json::from_str(&body_string(list).await).expect("list JSON");
    assert_eq!(list["revision"], 2);
    assert_eq!(list["mods"][0]["version"], "2.0.0");
    assert_eq!(list["mods"][0]["thumbnailFileName"], "fixture.png");
    assert!(list["check"].is_null());

    let remove = send(
        app.router.clone(),
        "DELETE",
        "/api/mods/versions/1.22.7/entries/fixture",
        Some(r#"{"expectedRevision":2}"#.to_owned()),
        Some(&cookie),
    )
    .await;
    assert_eq!(remove.status(), StatusCode::OK);
    let removed: serde_json::Value =
        serde_json::from_str(&body_string(remove).await).expect("manifest JSON");
    assert_eq!(removed["revision"], 3);
    assert_eq!(removed["mods"].as_array().expect("mods").len(), 0);
    assert_eq!(
        std::fs::read_dir(app.config.staged_mods_dir("1.22.7").join("images"))
            .expect("images")
            .count(),
        0
    );
    assert_eq!(std::fs::read_dir(staging).expect("storage").count(), 0);
    assert_eq!(
        std::fs::read(live.join("sentinel.zip")).expect("sentinel"),
        b"keep"
    );
    assert_eq!(std::fs::read_dir(live).expect("live storage").count(), 1);
}

#[tokio::test]
async fn failed_update_all_preserves_original_archive_and_revision() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    fixture_add(&app, &cookie).await;
    let another = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/entries",
        Some(r#"{"modDbId":13,"releaseId":46,"expectedRevision":1}"#.to_owned()),
        Some(&cookie),
    )
    .await;
    assert_eq!(another.status(), StatusCode::ACCEPTED);
    assert_eq!(
        wait_for_mod_job(&app, &cookie, another).await["state"],
        "done"
    );
    let before = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let before: serde_json::Value =
        serde_json::from_str(&body_string(before).await).expect("manifest");
    assert!(before["mods"][1]["thumbnailFileName"].is_null());
    let missing_image = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7/entries/another/thumbnail",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(missing_image.status(), StatusCode::NOT_FOUND);
    let update = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/update-all",
        Some(
            r#"{"entries":[{"modId":"fixture","releaseId":45},{"modId":"another","releaseId":47}],"expectedRevision":2}"#.to_owned(),
        ),
        Some(&cookie),
    )
    .await;
    assert_eq!(update.status(), StatusCode::ACCEPTED);
    let job = wait_for_mod_job(&app, &cookie, update).await;
    assert_eq!(job["state"], "failed");
    assert_eq!(job["error"], "invalid_archive");
    let list = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let list: serde_json::Value =
        serde_json::from_str(&body_string(list).await).expect("list JSON");
    assert_eq!(list["revision"], 2);
    assert_eq!(list["mods"][0]["version"], "1.0.0");
    assert_eq!(list["mods"][1]["version"], "1.0.0");
    assert!(
        app.config
            .staged_mods_dir("1.22.7")
            .join("mods/fixture-1.0.0.zip")
            .exists()
    );
    assert!(
        !app.config
            .staged_mods_dir("1.22.7")
            .join("mods/fixture-2.0.0.zip")
            .exists()
    );
    assert!(
        app.config
            .staged_mods_dir("1.22.7")
            .join("mods/another-1.0.0.zip")
            .exists()
    );
}

#[tokio::test]
async fn update_all_commits_two_replacements_in_one_revision() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    fixture_add(&app, &cookie).await;
    let another = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/entries",
        Some(r#"{"modDbId":13,"releaseId":46,"expectedRevision":1}"#.to_owned()),
        Some(&cookie),
    )
    .await;
    assert_eq!(
        wait_for_mod_job(&app, &cookie, another).await["state"],
        "done"
    );
    let update = send(
        app.router.clone(), "POST", "/api/mods/versions/1.22.7/update-all",
        Some(r#"{"entries":[{"modId":"fixture","releaseId":45},{"modId":"another","releaseId":48}],"expectedRevision":2}"#.to_owned()),
        Some(&cookie),
    ).await;
    assert_eq!(update.status(), StatusCode::ACCEPTED);
    assert_eq!(
        wait_for_mod_job(&app, &cookie, update).await["state"],
        "done"
    );
    let list = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let list: serde_json::Value = serde_json::from_str(&body_string(list).await).expect("manifest");
    assert_eq!(list["revision"], 3);
    assert_eq!(list["mods"][0]["version"], "2.0.0");
    assert_eq!(list["mods"][1]["version"], "2.0.0");
    let storage = app.config.staged_mods_dir("1.22.7").join("mods");
    assert_eq!(std::fs::read_dir(storage).expect("archives").count(), 2);
}

#[tokio::test]
async fn unavailable_check_preserves_saved_metadata_and_mod_list() {
    let (base, unavailable, _) = mock_moddb_with_toggle().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    fixture_add(&app, &cookie).await;
    let first = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/check",
        None,
        Some(&cookie),
    )
    .await;
    let checked: serde_json::Value =
        serde_json::from_str(&body_string(first).await).expect("check");
    let checked_at = checked["check"]["checkedAt"].clone();
    unavailable.store(true, Ordering::Relaxed);
    let second = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/check",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(second.status(), StatusCode::OK);
    let stale: serde_json::Value = serde_json::from_str(&body_string(second).await).expect("stale");
    assert_eq!(stale["checkUnavailable"], true);
    assert_eq!(stale["check"]["checkedAt"], checked_at);
    assert_eq!(stale["check"]["stale"], true);
    assert_eq!(
        stale["check"]["entries"]["fixture"]["status"],
        "update_available"
    );
    assert_eq!(stale["mods"][0]["version"], "1.0.0");
    assert_eq!(stale["revision"], 1);
    let reloaded = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    let reloaded: serde_json::Value =
        serde_json::from_str(&body_string(reloaded).await).expect("reloaded manifest");
    assert_eq!(reloaded["check"]["stale"], true);
}

#[tokio::test]
async fn damaged_archive_is_visible_and_can_be_removed_without_touching_live_mods() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    fixture_add(&app, &cookie).await;
    let archive = app
        .config
        .staged_mods_dir("1.22.7")
        .join("mods/fixture-1.0.0.zip");
    std::fs::write(&archive, b"tampered").expect("damage archive");
    let list = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(list.status(), StatusCode::OK);
    let list: serde_json::Value = serde_json::from_str(&body_string(list).await).expect("list");
    assert_eq!(list["mods"][0]["integrityIssue"], "invalid_archive");
    let remove = send(
        app.router.clone(),
        "DELETE",
        "/api/mods/versions/1.22.7/entries/fixture",
        Some(r#"{"expectedRevision":1}"#.to_owned()),
        Some(&cookie),
    )
    .await;
    assert_eq!(remove.status(), StatusCode::OK);
    assert!(!archive.exists());
}

#[tokio::test]
async fn thumbnail_does_not_depend_on_unrelated_archive_integrity() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    fixture_add(&app, &cookie).await;
    let archive = app
        .config
        .staged_mods_dir("1.22.7")
        .join("mods/fixture-1.0.0.zip");
    std::fs::write(archive, b"tampered").expect("damage archive");

    let image = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7/entries/fixture/thumbnail",
        None,
        Some(&cookie),
    )
    .await;

    assert_eq!(image.status(), StatusCode::OK);
}

#[tokio::test]
async fn invalid_update_selection_is_a_client_error() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;

    let response = send(
        app.router.clone(),
        "POST",
        "/api/mods/versions/1.22.7/update-all",
        Some(r#"{"entries":[],"expectedRevision":0}"#.to_owned()),
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn corrupted_manifest_is_an_internal_error() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    let dir = app.config.staged_mods_dir("1.22.7");
    std::fs::create_dir_all(dir.join("mods")).expect("staging");
    std::fs::write(dir.join("manifest.json"), b"broken json").expect("corrupt manifest");

    let response = send(
        app.router.clone(),
        "GET",
        "/api/mods/versions/1.22.7",
        None,
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn recovery_is_explicit_and_restores_an_interrupted_swap() {
    let base = mock_moddb().await;
    let (app, cookie) = app_with_installed_version(&base).await;
    fixture_add(&app, &cookie).await;
    let dir = app.config.staged_mods_dir("1.22.7");
    let backup = app.config.staging_dir().join(".1.22.7.backup");
    std::fs::rename(&dir, &backup).expect("simulate interrupted swap");

    let before = app
        .state
        .services
        .mods
        .list("1.22.7")
        .await
        .expect("read before recovery");
    assert!(before.mods.is_empty());
    assert!(backup.exists());

    app.state
        .services
        .mods
        .recover_interrupted()
        .await
        .expect("recover on startup");
    let after = app
        .state
        .services
        .mods
        .list("1.22.7")
        .await
        .expect("read recovered set");
    assert_eq!(after.mods.len(), 1);
    assert!(!backup.exists());
}
