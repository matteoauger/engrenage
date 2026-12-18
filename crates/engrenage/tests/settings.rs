//! `/api/settings` integration tests: auth gating, the GET/PATCH contract,
//! and write-through persistence into the backing TOML file (comments
//! preserved, reload picks the value up).

mod common;

use common::{TestApp, app_with_session, body_string, seed_admin_and_login, send};
use engrenage::{db::Db, routes::build_router, state::AppState};
use serde_json::{Value, json};

fn settings(body: Value) -> String {
    body.to_string()
}

#[tokio::test]
async fn requires_a_session() {
    let (app, _cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    for (method, uri, body) in [
        ("GET", "/api/settings", None),
        (
            "PATCH",
            "/api/settings",
            Some(settings(json!({"autostartGameserver": true}))),
        ),
    ] {
        let response = send(app.router.clone(), method, uri, body, None).await;
        assert_eq!(
            response.status(),
            axum::http::StatusCode::UNAUTHORIZED,
            "{method} without session must be rejected"
        );
    }
}

#[tokio::test]
async fn get_reads_defaults_and_patch_roundtrips() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    let response = send(
        app.router.clone(),
        "GET",
        "/api/settings",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    assert_eq!(
        body_string(response).await,
        r#"{"autostartGameserver":false,"serverPort":42420,"logRetentionMonths":6}"#
    );

    let response = send(
        app.router.clone(),
        "PATCH",
        "/api/settings",
        Some(settings(json!({"autostartGameserver": true}))),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    assert_eq!(
        body_string(response).await,
        r#"{"autostartGameserver":true,"serverPort":42420,"logRetentionMonths":6}"#
    );

    // The change is visible to subsequent reads.
    let response = send(
        app.router.clone(),
        "GET",
        "/api/settings",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(
        body_string(response).await,
        r#"{"autostartGameserver":true,"serverPort":42420,"logRetentionMonths":6}"#
    );
}

#[tokio::test]
async fn patch_rejects_unknown_fields() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    let response = send(
        app.router.clone(),
        "PATCH",
        "/api/settings",
        Some(settings(json!({
            "autostartGameserver": true,
            "listen_addr": "0.0.0.0:1"
        }))),
        Some(&cookie),
    )
    .await;
    assert_eq!(
        response.status(),
        axum::http::StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn patch_rejects_retired_persistent_logs_option() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;
    let response = send(
        app.router.clone(),
        "PATCH",
        "/api/settings",
        Some(settings(json!({"persistentLogs": true}))),
        Some(&cookie),
    )
    .await;
    assert_eq!(
        response.status(),
        axum::http::StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn patch_rejects_removed_console_palette_setting() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    let response = send(
        app.router.clone(),
        "PATCH",
        "/api/settings",
        Some(settings(json!({
            "autostartGameserver": false,
            "consolePalette": "colorblind"
        }))),
        Some(&cookie),
    )
    .await;

    assert_eq!(
        response.status(),
        axum::http::StatusCode::UNPROCESSABLE_ENTITY
    );
}

/// The PATCH writes through to the backing file: a fresh store loading
/// the same path sees the new value, and user comments survive.
#[tokio::test]
async fn patch_persists_to_the_config_file() {
    let dir = std::env::temp_dir().join(format!(
        "engrenage-settings-file-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("creating temp dir");
    let config_path = dir.join("engrenage.toml");
    std::fs::write(
        &config_path,
        "# user comment\nautostart_gameserver = false\n",
    )
    .expect("writing config file");

    let store = engrenage::config::ConfigStore::load(Some(&config_path)).expect("loading store");
    let app = file_backed_app(store);
    let cookie = seed_admin_and_login(&app).await;

    let response = send(
        app.router.clone(),
        "PATCH",
        "/api/settings",
        Some(settings(json!({
            "autostartGameserver": true,
            "serverPort": 43001,
            "logRetentionMonths": 24
        }))),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    let on_disk = std::fs::read_to_string(&config_path).expect("config file");
    assert!(on_disk.contains("# user comment"), "comments survive");
    assert!(on_disk.contains("autostart_gameserver = true"));
    assert!(on_disk.contains("port = 43001"));
    assert!(on_disk.contains("log_retention_months = 24"));

    // A fresh process (new store, same file) sees the persisted values.
    let reloaded = engrenage::config::ConfigStore::load(Some(&config_path)).expect("reload");
    assert!(reloaded.get().server.autostart_gameserver);
    assert_eq!(reloaded.get().server.port, 43001);
    assert_eq!(reloaded.get().server.log_retention_months, 24);

    // The audit row records both changed values.
    let row: String = app
        .db
        .with_conn_for_test(|conn| {
            Ok(conn.query_row(
                "SELECT detail FROM audit_log WHERE event = ?1",
                ["settings_update"],
                |row| row.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(
        row,
        "autostart_gameserver=true, port=43001, log_retention_months=24"
    );

    drop(app);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An autostart-only PATCH (no `serverPort`) must not touch the port:
/// the toggle saves without re-adopting or clobbering the port.
#[tokio::test]
async fn patch_without_port_leaves_it_unchanged() {
    let dir = std::env::temp_dir().join(format!(
        "engrenage-settings-port-only-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("creating temp dir");
    let config_path = dir.join("engrenage.toml");
    std::fs::write(&config_path, "[server]\nport = 43000\n").expect("writing config file");

    let store = engrenage::config::ConfigStore::load(Some(&config_path)).expect("loading store");
    let app = file_backed_app(store);
    let cookie = seed_admin_and_login(&app).await;

    let response = send(
        app.router.clone(),
        "PATCH",
        "/api/settings",
        Some(settings(json!({"autostartGameserver": true}))),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    assert_eq!(
        body_string(response).await,
        r#"{"autostartGameserver":true,"serverPort":43000,"logRetentionMonths":6}"#
    );

    let on_disk = std::fs::read_to_string(&config_path).expect("config file");
    assert!(on_disk.contains("port = 43000"), "port stays on disk");

    drop(app);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A port that fails config validation (0) is rejected with 400 + the
/// validation message; the file and the running config stay untouched.
#[tokio::test]
async fn patch_rejects_invalid_port() {
    let dir = std::env::temp_dir().join(format!(
        "engrenage-settings-port-invalid-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("creating temp dir");
    let config_path = dir.join("engrenage.toml");
    let original = "[server]\nport = 43000\n";
    std::fs::write(&config_path, original).expect("writing config file");

    let store = engrenage::config::ConfigStore::load(Some(&config_path)).expect("loading store");
    let app = file_backed_app(store);
    let cookie = seed_admin_and_login(&app).await;

    let response = send(
        app.router.clone(),
        "PATCH",
        "/api/settings",
        Some(settings(json!({
            "autostartGameserver": false,
            "serverPort": 0
        }))),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);
    let body: serde_json::Value =
        serde_json::from_str(&body_string(response).await).expect("json error body");
    assert_eq!(body["code"], "bad_request");
    assert!(
        body["error"]
            .as_str()
            .is_some_and(|message| message.contains("server.port")),
        "message must carry the validation detail"
    );

    assert_eq!(
        std::fs::read_to_string(&config_path).unwrap(),
        original,
        "failed edit must leave the file untouched"
    );
    // The running config still reports the old port.
    let response = send(
        app.router.clone(),
        "GET",
        "/api/settings",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(
        body_string(response).await,
        r#"{"autostartGameserver":false,"serverPort":43000,"logRetentionMonths":6}"#
    );

    drop(app);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn patch_rejects_retention_values_outside_the_preset_list() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    for months in [0, 2, 4, 5, 7, 8, 9, 10, 11, 13, 23, 25] {
        let response = send(
            app.router.clone(),
            "PATCH",
            "/api/settings",
            Some(settings(json!({"logRetentionMonths": months}))),
            Some(&cookie),
        )
        .await;
        assert_eq!(
            response.status(),
            axum::http::StatusCode::BAD_REQUEST,
            "retention={months} must be rejected"
        );
    }
}

#[tokio::test]
async fn patch_accepts_each_retention_preset() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    for months in [1, 3, 6, 12, 24] {
        let response = send(
            app.router.clone(),
            "PATCH",
            "/api/settings",
            Some(settings(json!({"logRetentionMonths": months}))),
            Some(&cookie),
        )
        .await;
        assert_eq!(
            response.status(),
            axum::http::StatusCode::OK,
            "retention={months} should be accepted"
        );
        let body: Value =
            serde_json::from_str(&body_string(response).await).expect("settings JSON");
        assert_eq!(body["logRetentionMonths"], months);
    }
}

/// Settings changes are security-relevant (autostart decides whether the
/// game server boots with the manager) and land in the audit log.
#[tokio::test]
async fn patch_records_an_audit_row() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    let response = send(
        app.router.clone(),
        "PATCH",
        "/api/settings",
        Some(settings(json!({"autostartGameserver": true}))),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    let row: String = app
        .db
        .with_conn_for_test(|conn| {
            Ok(conn.query_row(
                "SELECT username || '|' || detail FROM audit_log WHERE event = ?1",
                ["settings_update"],
                |row| row.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(
        row, "admin|autostart_gameserver=true",
        "PATCH must record an audit row"
    );
}

/// A config file hand-edited into an invalid state since boot makes the
/// next PATCH fail with 400 + the validation message instead of a generic
/// 500; the file stays untouched.
#[tokio::test]
async fn patch_returns_bad_request_when_file_became_invalid() {
    let dir = std::env::temp_dir().join(format!(
        "engrenage-settings-invalid-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("creating temp dir");
    let config_path = dir.join("engrenage.toml");
    std::fs::write(&config_path, "autostart_gameserver = false\n")
        .expect("writing valid config file");

    let store = engrenage::config::ConfigStore::load(Some(&config_path)).expect("loading store");
    let app = file_backed_app(store);
    let cookie = seed_admin_and_login(&app).await;

    // Hand-edit the file into a structurally parseable but invalid state.
    std::fs::write(&config_path, "listen_addr = \"not-an-addr\"\n")
        .expect("hand-editing config file");

    let response = send(
        app.router.clone(),
        "PATCH",
        "/api/settings",
        Some(settings(json!({"autostartGameserver": true}))),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);
    let body: serde_json::Value =
        serde_json::from_str(&body_string(response).await).expect("json error body");
    assert_eq!(body["code"], "bad_request");
    assert!(
        body["error"]
            .as_str()
            .is_some_and(|message| message.contains("listen_addr")),
        "message must carry the validation detail"
    );
    assert_eq!(
        std::fs::read_to_string(&config_path).unwrap(),
        "listen_addr = \"not-an-addr\"\n",
        "failed edit must leave the file untouched"
    );

    drop(app);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `data_dir` is runtime-constant: a hand edit of it in the backing file
/// is not silently re-adopted by an unrelated PATCH. The request fails
/// with 400 and a restart hint; file and memory stay untouched.
#[tokio::test]
async fn patch_returns_bad_request_when_data_dir_changed_on_disk() {
    let dir = std::env::temp_dir().join(format!(
        "engrenage-settings-data-dir-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("creating temp dir");
    let config_path = dir.join("engrenage.toml");
    std::fs::write(&config_path, "data_dir = \"./data\"\n").expect("writing valid config file");

    let store = engrenage::config::ConfigStore::load(Some(&config_path)).expect("loading store");
    let app = file_backed_app(store);
    let cookie = seed_admin_and_login(&app).await;

    // Hand-edit the file while the manager is running: only data_dir.
    std::fs::write(&config_path, "data_dir = \"/srv/elsewhere\"\n")
        .expect("hand-editing config file");

    let response = send(
        app.router.clone(),
        "PATCH",
        "/api/settings",
        Some(settings(json!({"autostartGameserver": true}))),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);
    let body: serde_json::Value =
        serde_json::from_str(&body_string(response).await).expect("json error body");
    assert_eq!(body["code"], "bad_request");
    assert!(
        body["error"]
            .as_str()
            .is_some_and(|message| message.contains("requires a restart")),
        "message must carry the restart hint"
    );
    assert_eq!(
        std::fs::read_to_string(&config_path).unwrap(),
        "data_dir = \"/srv/elsewhere\"\n",
        "failed edit must leave the file untouched"
    );

    drop(app);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Minimal file-backed app: the store owns the config file, the app gets
/// a throwaway data dir for its runtime state.
fn file_backed_app(store: engrenage::config::ConfigStore) -> TestApp {
    let data_dir = std::env::temp_dir().join(format!(
        "engrenage-settings-app-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&data_dir).expect("creating app data dir");
    let config = engrenage::config::Config {
        data_dir: data_dir.clone(),
        ..store.get()
    };
    let db = Db::open(&data_dir.join("engrenage.db")).expect("opening test database");
    let state =
        AppState::new(store, db.clone(), downloader::Settings::default()).expect("app state");
    let state = std::sync::Arc::new(state);
    TestApp {
        router: build_router(state.as_ref().clone()),
        db,
        data_dir,
        config,
        state,
    }
}
