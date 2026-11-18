//! Shared helpers for the `engrenage` integration tests.
//!
//! `mod.rs` (not `mod_name.rs`) is deliberate: files in `tests/` each compile
//! as separate binaries, and only `mod.rs` subdirectories stay out of the
//! test-binary enumeration.
// Each test binary sees this module through its own compilation and only
// uses part of it — dead-code warnings there are expected noise, not signals.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::{Router, response::Response};
use engrenage::{config::Config, db::Db, routes::build_router, state::AppState};
use http_body_util::BodyExt;
static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(0);

/// An app wired to its own throwaway data dir + SQLite database.
///
/// Dropping a `TestApp` removes its data dir. Helpers must therefore hand
/// ownership to the caller (never return interior fields of a temporary):
/// a `test_app().router`-style field move would delete the directory before
/// the router serves a single request.
pub struct TestApp {
    pub router: Router,
    pub db: Db,
    pub data_dir: PathBuf,
    /// The config the app was built from (downloader settings live here).
    pub config: engrenage::config::Config,
}

impl Drop for TestApp {
    fn drop(&mut self) {
        // Best effort: a failed cleanup must not fail the test run (and
        // panicking in Drop during unwinding would abort).
        let _ = std::fs::remove_dir_all(&self.data_dir);
    }
}

/// App + its DB, for tests that need to seed or inspect state directly.
pub fn test_app() -> TestApp {
    test_app_with_config(Config::default())
}

/// `test_app` with an explicit config (e.g. pointing the downloader's
/// feed at a local mock).
pub fn test_app_with_config(config: Config) -> TestApp {
    let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
    let data_dir = std::env::temp_dir().join(format!("engrenage-test-{}-{id}", std::process::id()));
    std::fs::create_dir_all(&data_dir).expect("creating test data dir");

    let config = Config {
        data_dir: data_dir.clone(),
        ..config
    };
    let db = Db::open(&data_dir.join("engrenage.db")).expect("opening test database");
    let state = AppState::new(config.clone(), db.clone())
        .expect("test config must build a valid app state");

    TestApp {
        router: build_router(state),
        db,
        data_dir,
        config,
    }
}

/// Whether the SPA bundle was built (branching helper, mirrors runtime).
pub fn has_index() -> bool {
    engrenage::routes::assets::has_index()
}

/// Collect a response body as a UTF-8 string.
pub async fn body_string(response: Response) -> String {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// App wired to the mock feed at `base` + a seeded admin session cookie.
/// `server` overrides the whole `[server]` config section when given.
pub async fn app_with_session(
    base: String,
    server: Option<engrenage::config::ServerConfig>,
) -> (TestApp, String) {
    let config = engrenage::config::Config {
        downloader: engrenage::config::DownloaderConfig {
            feed_url: format!("{base}/feed"),
            cdn_base_url: base.clone(),
            ..engrenage::config::DownloaderConfig::default()
        },
        server: server.unwrap_or_default(),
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
        Some(serde_json::json!({"username": "admin", "password": "correct-horse"}).to_string()),
        None,
    )
    .await;
    assert_eq!(login.status(), axum::http::StatusCode::OK);
    let cookie = login
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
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

/// Fire one request against the router, JSON content-type, optional cookie.
pub async fn send(
    router: axum::Router,
    method: &str,
    uri: &str,
    body: Option<String>,
    cookie: Option<&str>,
) -> axum::response::Response {
    let mut builder = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header(axum::http::header::CONTENT_TYPE, "application/json");
    if let Some(cookie) = cookie {
        builder = builder.header(axum::http::header::COOKIE, cookie);
    }
    let body = axum::body::Body::from(body.unwrap_or_default());
    use tower::ServiceExt;
    router.oneshot(builder.body(body).unwrap()).await.unwrap()
}
