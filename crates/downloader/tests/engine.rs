//! Engine integration tests: generic download against a plain HTTP mock.
//! No domain types — the engine only knows URLs and destination paths.

use axum::{Router, extract::Path as AxumPath, response::IntoResponse, routing::get};
use sha2::{Digest, Sha256};

/// Payload served by the mock.
const PAYLOAD: &[u8] = b"generic upstream payload 0123456789";

fn expected_sha256(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Mock: one file route, wildcard 404 for anything else.
async fn mock_upstream() -> String {
    let app = Router::new().route(
        "/{*path}",
        get(|AxumPath(path): AxumPath<String>| async move {
            if path == "file" {
                PAYLOAD.to_vec().into_response()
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

fn client() -> reqwest::Client {
    reqwest::Client::new()
}

#[tokio::test]
async fn downloads_streams_and_hashes_atomically() {
    let base = mock_upstream().await;
    let dir = std::env::temp_dir().join("downloader-engine-unit");
    let dest = dir.join("file.tar.gz");

    let record = downloader::engine::download(
        &client(),
        &format!("{base}/file").parse().unwrap(),
        &dest,
        |_, _| {},
    )
    .await
    .expect("download");

    assert_eq!(record.bytes, PAYLOAD.len() as u64);
    assert_eq!(record.sha256, expected_sha256(PAYLOAD));
    assert_eq!(record.path, dest);

    let on_disk = std::fs::read(&record.path).unwrap();
    assert_eq!(on_disk, PAYLOAD);

    // No stray .part file left behind.
    assert!(!dir.join("file.tar.gz.part").exists());
}

#[tokio::test]
async fn missing_file_fails_before_streaming() {
    let base = mock_upstream().await;
    let dest = std::env::temp_dir().join("downloader-engine-unit-404.bin");

    let err = downloader::engine::download(
        &client(),
        &format!("{base}/unknown").parse().unwrap(),
        &dest,
        |_, _| {},
    )
    .await
    .expect_err("404 must fail");
    let message = err.to_string();
    assert!(message.contains("upstream has no file"), "{message}");
    assert!(message.contains("HTTP 404"), "{message}");
}
