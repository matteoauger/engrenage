//! Server-domain integration tests: version feed + server tarball
//! downloads against a local HTTP mock (feed + CDN stand-ins).

use std::path::PathBuf;

use axum::{Router, extract::Path as AxumPath, response::IntoResponse, routing::get};
use sha2::{Digest, Sha256};

use downloader::{Downloader, GameVersion, Settings};

/// Test payload served by the mock CDN.
const TARBALL: &[u8] = b"vintage story server tarball bytes 0123456789";

fn expected_sha256(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Spin up a mock upstream: feed listing one stable version, and a CDN
/// section serving the derived tarball path (wildcard answers 404, like
/// the real CDN for unknown files).
async fn mock_upstream() -> (String, PathBuf) {
    let app = Router::new()
        .route(
            "/feed",
            get(|| async {
                r#"{"statuscode":"200","gameversions":[{"tagid":1,"name":"1.22.7"},{"tagid":2,"name":"1.22.0-rc.10"}]}"#
            }),
        )
        .route(
            "/gamefiles/{*path}",
            get(|AxumPath(path): AxumPath<String>| async move {
                if path == "stable/vs_server_linux-x64_1.22.7.tar.gz" {
                    TARBALL.to_vec().into_response()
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
    let base = format!("http://{addr}");

    // Scratch dir for downloads, cleaned up on drop. A monotonic counter
    // keeps parallel tests from colliding on the name (wall-clock
    // granularity is too coarse for parallel starts).
    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("downloader-test-{}-{id}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    (base, dir)
}

fn downloader_for(base: &str, dir: &std::path::Path) -> Downloader {
    let settings = Settings {
        feed_url: format!("{base}/feed"),
        cdn_base_url: base.to_owned(),
        ..Settings::default()
    };
    Downloader::new(settings, dir.join("downloads")).expect("mock base is loopback http")
}

#[tokio::test]
async fn refreshes_feed_and_downloads_derived_url() {
    let (base, dir) = mock_upstream().await;
    let downloader = downloader_for(&base, &dir);

    let versions = downloader.refresh_versions().await.expect("feed");
    let names: Vec<String> = versions.iter().map(|v| v.name()).collect();
    assert_eq!(names, vec!["1.22.7", "1.22.0-rc.10"]);
    assert_eq!(downloader.known_versions().await, versions);

    // The derived URL under the mock's CDN base serves the tarball for the
    // stable version, like the real CDN layout.
    let version = GameVersion::parse("1.22.7").unwrap();
    let record = downloader
        .download(&version, |_, _| {})
        .await
        .expect("download");

    assert_eq!(record.bytes, TARBALL.len() as u64);
    assert_eq!(record.sha256, expected_sha256(TARBALL));
    assert_eq!(
        record.path.file_name().unwrap(),
        "vs_server_linux-x64_1.22.7.tar.gz"
    );

    let on_disk = std::fs::read(&record.path).unwrap();
    assert_eq!(on_disk, TARBALL);

    // No stray .part file left behind.
    assert!(
        !dir.join("downloads")
            .join("vs_server_linux-x64_1.22.7.tar.gz.part")
            .exists()
    );
}

#[tokio::test]
async fn missing_tarball_fails_before_streaming() {
    let (base, dir) = mock_upstream().await;
    let downloader = downloader_for(&base, &dir);

    // The mock's wildcard CDN section 404s every path but the stable
    // 1.22.7 file, like the real CDN for an unpublished version.
    let version = GameVersion::parse("1.22.0-rc.10").unwrap();
    let err = downloader
        .download(&version, |_, _| {})
        .await
        .expect_err("404 must fail");
    let message = err.to_string();
    assert!(message.contains("upstream has no file"), "{message}");
    assert!(message.contains("HTTP 404"), "{message}");
}
