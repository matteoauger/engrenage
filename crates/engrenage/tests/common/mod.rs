//! Shared helpers for the `engrenage` integration tests.
//!
//! `mod.rs` (not `mod_name.rs`) is deliberate: files in `tests/` each compile
//! as separate binaries, and only `mod.rs` subdirectories stay out of the
//! test-binary enumeration.
// Each test binary sees this module through its own compilation and only
// uses part of it — dead-code warnings there are expected noise, not signals.
#![allow(dead_code)]

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::{Router, response::Response};
use engrenage::{config::Config, db::Db, routes::build_router_with_assets, state::AppState};
use http_body_util::BodyExt;
static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(0);
static NEXT_TEST_SERVER_PORT: Mutex<Option<u16>> = Mutex::new(None);

/// Allocate a distinct, currently unbound TCP port for fake-server tests.
pub fn available_tcp_port() -> u16 {
    let mut next_port = NEXT_TEST_SERVER_PORT
        .lock()
        .expect("test server port allocator lock");
    let mut port = match *next_port {
        Some(port) => port,
        None => TcpListener::bind(("0.0.0.0", 0))
            .expect("bind temporary test port")
            .local_addr()
            .expect("read temporary test port")
            .port(),
    };

    loop {
        match TcpListener::bind(("0.0.0.0", port)) {
            Ok(listener) => {
                drop(listener);
                *next_port = Some(port.wrapping_add(1).max(1024));
                return port;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
                port = port.wrapping_add(1).max(1024);
            }
            Err(err) => panic!("could not probe test server port {port}: {err}"),
        }
    }
}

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
    /// The config the app was built from (all paths derive from its
    /// `data_dir`).
    pub config: engrenage::config::Config,
    /// The live `AppState` behind `router`, for tests that drive library
    /// functions directly instead of going through HTTP.
    pub state: Arc<AppState>,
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
    test_app_with_config(Config::default(), downloader::Settings::default())
}

/// `test_app` with an explicit config + downloader settings (tests point
/// the feed at a local mock through the settings). Memory-only config
/// store; nothing here touches a TOML file.
pub fn test_app_with_config(config: Config, downloader: downloader::Settings) -> TestApp {
    let (data_dir, config) = throwaway_data_dir_with_config(config);
    let assets_dir = data_dir.join("web/dist");
    std::fs::create_dir_all(assets_dir.join("assets")).expect("creating test SPA directory");
    std::fs::write(assets_dir.join("index.html"), "<html>fixture SPA</html>")
        .expect("writing test SPA index");
    std::fs::write(assets_dir.join("assets/app.js"), "console.log('fixture')")
        .expect("writing test SPA script");
    let db = Db::open(&data_dir.join("engrenage.db")).expect("opening test database");
    let state = AppState::new(
        engrenage::config::ConfigStore::from_config(config.clone()),
        db.clone(),
        downloader,
    )
    .expect("test config must build a valid app state");
    let state = Arc::new(state);

    TestApp {
        router: build_router_with_assets(state.as_ref().clone(), assets_dir),
        db,
        data_dir,
        config,
        state,
    }
}

// File-backed apps (e.g. for settings persistence tests) must be built
// directly: a throwaway `data_dir` redirect and a backing config file
// cannot be kept consistent through this helper without writing through
// the store. `tests/settings.rs` builds its own app around a
// `ConfigStore::load` and a hand-written fixture file.

/// A fresh throwaway data dir with `config` pointed at it.
fn throwaway_data_dir_with_config(mut config: Config) -> (PathBuf, Config) {
    let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
    let data_dir = std::env::temp_dir().join(format!("engrenage-test-{}-{id}", std::process::id()));
    std::fs::create_dir_all(&data_dir).expect("creating test data dir");
    config.data_dir = data_dir.clone();
    (data_dir, config)
}

/// Collect a response body as a UTF-8 string.
pub async fn body_string(response: Response) -> String {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// App wired to the mock feed/CDN at `base` + a seeded admin session
/// cookie. `server` overrides the whole `[server]` config section when
/// given.
pub async fn app_with_session(
    base: String,
    server: Option<engrenage::config::ServerConfig>,
) -> (TestApp, String) {
    let config = engrenage::config::Config {
        server: server.unwrap_or_default(),
        ..engrenage::config::Config::default()
    };
    let downloader_settings = downloader::Settings {
        feed_url: format!("{base}/feed"),
        cdn_base_url: base.clone(),
        ..downloader::Settings::default()
    };
    let app = test_app_with_config(config, downloader_settings);
    let cookie = seed_admin_and_login(&app).await;
    (app, cookie)
}

/// Seed the bootstrap admin account against `app`'s db and log in through
/// the router, returning the session cookie. Reusable for apps built
/// outside `test_app_with_config` (e.g. file-backed config stores).
pub async fn seed_admin_and_login(app: &TestApp) -> String {
    let hash = engrenage::auth::crypto::hash_password("correct-horse").unwrap();
    let db = app.db.clone();
    db.with_conn_for_test(move |conn| {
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
    login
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
        .expect("session cookie")
}

/// Serve the router on an ephemeral loopback port; returns the base
/// `ws://` URL for WebSocket clients.
pub async fn spawn_server(app: &TestApp) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("binding test port");
    let addr = listener.local_addr().expect("local addr");
    let router = app.router.clone();
    tokio::spawn(async move {
        axum::serve(listener, router)
            .await
            .expect("serving test app");
    });
    format!("ws://{addr}")
}

pub type WsStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Open a WebSocket connection, optionally with the session cookie.
pub async fn ws_connect(url: &str, cookie: Option<&str>) -> WsStream {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::http::header::{COOKIE, HeaderValue};

    let mut request = url.into_client_request().expect("ws request");
    if let Some(cookie) = cookie {
        request.headers_mut().insert(
            COOKIE,
            HeaderValue::from_str(cookie).expect("cookie header"),
        );
    }
    let (stream, _) = tokio_tungstenite::connect_async(request)
        .await
        .expect("ws connect");
    stream
}

/// Send one text frame.
pub async fn ws_send(ws: &mut WsStream, text: &str) {
    use futures_util::SinkExt;
    ws.send(tokio_tungstenite::tungstenite::Message::Text(
        text.to_owned().into(),
    ))
    .await
    .expect("ws send");
}

/// The next text frame, skipping control frames; `None` on close or a 5 s
/// timeout.
pub async fn ws_next_text(ws: &mut WsStream) -> Option<String> {
    use futures_util::StreamExt;
    use tokio_tungstenite::tungstenite::Message;
    loop {
        let frame = tokio::time::timeout(std::time::Duration::from_secs(5), ws.next())
            .await
            .ok()??;
        match frame {
            Ok(Message::Text(text)) => return Some(text.as_str().to_owned()),
            Ok(_) => continue,
            Err(err) => panic!("ws error: {err}"),
        }
    }
}

/// Insert a game version row and create its (empty) runner folder, so the
/// assignment + launch gates pass. The fixture is launched through
/// `child_command`, so the folder does not need a real executable.
pub async fn assign_version(app: &TestApp, cookie: &str, version: &str) {
    app.db
        .with_conn_for_test({
            let version = version.to_owned();
            move |conn| {
                conn.execute(
                    "INSERT OR IGNORE INTO game_versions (name, channel, source, discovered_at)
                     VALUES (?1, 'stable', 'manual', 0)",
                    [version],
                )
                .unwrap();
                Ok(())
            }
        })
        .await
        .unwrap();
    std::fs::create_dir_all(app.data_dir.join("runners").join(version)).unwrap();

    let response = send(
        app.router.clone(),
        "PUT",
        "/api/server/version",
        Some(serde_json::json!({ "version": version }).to_string()),
        Some(cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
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
