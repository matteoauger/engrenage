//! Mod management integration coverage against an isolated ModDB fixture.
use std::io::Write;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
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
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    writer
        .start_file("modinfo.json", zip::write::SimpleFileOptions::default())
        .expect("start metadata");
    writer
        .write_all(
            format!(
                r#"{{"modid":"{mod_id}","version":"{version}","side":"both","dependencies":{{}}}}"#
            )
            .as_bytes(),
        )
        .expect("write metadata");
    writer.finish().expect("finish zip").into_inner()
}

async fn mock_moddb() -> String {
    mock_moddb_with_toggle().await.0
}

async fn mock_moddb_with_toggle() -> (String, Arc<AtomicBool>) {
    mock_moddb_with_retracted_release(None).await
}

async fn mock_moddb_with_retracted_release(
    retracted_release: Option<i64>,
) -> (String, Arc<AtomicBool>) {
    let unavailable = Arc::new(AtomicBool::new(false));
    let archive = fixture_zip("1.0.0");
    let intermediate = fixture_zip("1.5.0");
    let upgrade = fixture_zip("2.0.0");
    let another = fixture_zip_for("another", "1.0.0");
    let another_upgrade = fixture_zip_for("another", "2.0.0");
    let app = Router::new()
        .route(
            "/api/gameversions",
            get(|| async {
                r#"{"statuscode":"200","gameversions":[{"tagid":-281569466515455,"name":"1.22.7"}]}"#
            }),
        )
        .route(
            "/api/mods",
            get(|| async {
                r#"{"statuscode":"200","mods":[{"modid":12,"name":"Fixture Mod","summary":"A safe fixture","side":"both"}]}"#
            }),
        )
        .route(
            "/download/fixture.zip",
            get(move || {
                let archive = archive.clone();
                async move {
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
        )
        .route(
            "/api/v2/mods/12/releases/{release}",
            get({
                let unavailable = Arc::clone(&unavailable);
                move |axum::extract::Path(release): axum::extract::Path<i64>| {
                    let unavailable = Arc::clone(&unavailable);
                    async move {
                        if unavailable.load(Ordering::Relaxed) {
                            (StatusCode::SERVICE_UNAVAILABLE, Json(serde_json::json!({})))
                        } else {
                            (StatusCode::OK, Json(serde_json::json!({
                                "retractionReason": (Some(release) == retracted_release)
                                    .then_some("Withdrawn")
                            })))
                        }
                    }
                }
            }),
        )
        .route(
            "/api/v2/mods/13/releases/{release}",
            get(|| async { Json(serde_json::json!({"retractionReason": null})) }),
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
        get(move || {
            let download_url = download_url.clone();
            let upgrade_url = upgrade_url.clone();
            let intermediate_url = intermediate_url.clone();
            let logo_url = logo_url.clone();
            async move {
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
                            "tags": ["1.22.7"]
                        }, {
                            "releaseid": 49,
                            "mainfile": intermediate_url,
                            "filename": "fixture-1.5.0.zip",
                            "modidstr": "fixture",
                            "modversion": "1.5.0",
                            "tags": ["1.22.7"]
                        }]
                    }
                }))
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
    (format!("http://{address}"), unavailable)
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
        ("POST", "/api/mods/versions/1.22.7/entries"),
    ] {
        let response = send(app.router.clone(), method, uri, None, None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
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
async fn add_rejects_retracted_release_without_changing_manifest() {
    let (base, _) = mock_moddb_with_retracted_release(Some(44)).await;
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
    assert_eq!(job["state"], "failed", "{job}");
    assert_eq!(job["error"], "no_compatible_release");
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
    assert_eq!(manifest["revision"], 0);
    assert_eq!(manifest["mods"].as_array().expect("mods").len(), 0);
}

#[tokio::test]
async fn check_skips_retracted_newest_release_for_valid_older_update() {
    let (base, _) = mock_moddb_with_retracted_release(Some(45)).await;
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
        49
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
    let (base, unavailable) = mock_moddb_with_toggle().await;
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
