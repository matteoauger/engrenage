//! Mod management integration coverage against an isolated ModDB fixture.
use std::io::Write;

use axum::{
    Json, Router,
    body::Body,
    http::{Response, StatusCode},
    routing::get,
};

mod common;

use common::{body_string, send};

fn fixture_zip() -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    writer
        .start_file("modinfo.json", zip::write::SimpleFileOptions::default())
        .expect("start metadata");
    writer
        .write_all(br#"{"modid":"fixture","version":"1.0.0","side":"both","dependencies":{}}"#)
        .expect("write metadata");
    writer.finish().expect("finish zip").into_inner()
}

async fn mock_moddb() -> String {
    let archive = fixture_zip();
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
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ModDB fixture");
    let address = listener.local_addr().expect("fixture address");
    let download_url = format!("http://{address}/download/fixture.zip");
    let app = app.route(
        "/api/mod/12",
        get(move || {
            let download_url = download_url.clone();
            async move {
                Json(serde_json::json!({
                    "statuscode": "200",
                    "mod": {
                        "modid": 12,
                        "name": "Fixture Mod",
                        "text": "<p>Safe fixture</p>",
                        "side": "both",
                        "releases": [{
                            "releaseid": 44,
                            "mainfile": download_url,
                            "filename": "fixture-1.0.0.zip",
                            "modidstr": "fixture",
                            "modversion": "1.0.0",
                            "tags": ["1.22.7"]
                        }]
                    }
                }))
            }
        }),
    );
    tokio::spawn(async move {
        axum::serve(listener, app)
            .await
            .expect("serve ModDB fixture");
    });
    format!("http://{address}")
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
    assert_eq!(catalog["items"][0]["selectedRelease"]["releaseId"], 44);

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
