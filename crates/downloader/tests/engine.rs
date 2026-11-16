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

/// Mock with per-method file availability: the HEAD probe can 404 while
/// GET serves the payload (some CDNs do exactly that).
async fn mock_head_dependent_upstream(head_status: u16, get_status: u16) -> String {
    use axum::http::{Method, StatusCode};

    let app = Router::new().route(
        "/{*path}",
        get(
            move |method: Method, AxumPath(path): AxumPath<String>| async move {
                let (status, body): (u16, Vec<u8>) = if method == Method::GET {
                    (get_status, PAYLOAD.to_vec())
                } else {
                    (head_status, Vec::new())
                };

                if path != "file" {
                    return (StatusCode::NOT_FOUND, "nope".to_owned()).into_response();
                }
                (StatusCode::from_u16(status).unwrap(), body).into_response()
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

#[tokio::test]
async fn head_404_is_authoritative_and_refuses() {
    // Unlike 403/405/501 (fall-through whitelist) and transient 5xx/429,
    // a HEAD 404 short-circuits: the file is known absent upstream.
    let base = mock_head_dependent_upstream(404, 200).await;
    let dir = std::env::temp_dir().join("downloader-engine-unit-head404-refuses");
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("file.tar.gz");

    let err = downloader::engine::download(
        &client(),
        &format!("{base}/file").parse().unwrap(),
        &dest,
        |_, _| {},
    )
    .await
    .expect_err("404 HEAD probe must refuse");
    assert!(err.to_string().contains("upstream has no file"), "{err}");
    assert!(!dest.exists());
    assert!(!dir.join("file.tar.gz.part").exists());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn head_403_falls_through_to_successful_get() {
    // 403 is on the fall-through whitelist: CDNs exist that reject HEAD
    // but serve GET.
    let base = mock_head_dependent_upstream(403, 200).await;
    let dir = std::env::temp_dir().join("downloader-engine-unit-head403");
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("file.tar.gz");

    let record = downloader::engine::download(
        &client(),
        &format!("{base}/file").parse().unwrap(),
        &dest,
        |_, _| {},
    )
    .await
    .expect("GET must succeed despite the 403 HEAD probe");

    assert_eq!(record.bytes, PAYLOAD.len() as u64);
    assert_eq!(std::fs::read(&record.path).unwrap(), PAYLOAD);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn transient_head_errors_still_download() {
    for head_status in [500, 429] {
        let base = mock_head_dependent_upstream(head_status, 200).await;
        let dir = std::env::temp_dir().join(format!("downloader-engine-unit-head{head_status}"));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("file.tar.gz");

        let record = downloader::engine::download(
            &client(),
            &format!("{base}/file").parse().unwrap(),
            &dest,
            |_, _| {},
        )
        .await
        .unwrap_or_else(|_| panic!("HEAD {head_status} must fall through to GET"));
        assert_eq!(std::fs::read(&record.path).unwrap(), PAYLOAD);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Mock serving a fixed status for every request (HEAD and GET alike).
async fn mock_failing_upstream(status: u16) -> String {
    use axum::http::StatusCode;

    let app = Router::new().route(
        "/{*path}",
        get(move || async move { (StatusCode::from_u16(status).unwrap(), "nope".to_owned()) }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn get_server_error_fails_without_touching_dest() {
    let base = mock_failing_upstream(500).await;
    let dir = std::env::temp_dir().join("downloader-engine-unit-500");
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("file.tar.gz");
    std::fs::write(&dest, b"stale").unwrap();

    let err = downloader::engine::download(
        &client(),
        &format!("{base}/file").parse().unwrap(),
        &dest,
        |_, _| {},
    )
    .await
    .expect_err("500 must fail");
    assert!(err.to_string().contains("download request failed"), "{err}");

    // The stale destination is untouched and no .part leaked.
    assert_eq!(std::fs::read(&dest).unwrap(), b"stale");
    assert!(!dir.join("file.tar.gz.part").exists());

    std::fs::remove_dir_all(&dir).unwrap();
}

/// Mock streaming a payload in visible chunks, then abruptly closing the
/// connection before the stream completes.
async fn mock_disconnecting_upstream() -> String {
    use axum::body::Body;

    let app = Router::new().route(
        "/file",
        get(|| async {
            // One full chunk, then a bogus final item that surfaces as a
            // stream error.
            let (first, _) = PAYLOAD.split_at(PAYLOAD.len() / 2);
            let body = Body::from_stream(futures_util::stream::iter(vec![
                Ok::<_, std::io::Error>(first.to_vec()),
                Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionAborted,
                    "connection reset by mock",
                )),
            ]));
            axum::response::Response::new(body)
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn mid_stream_disconnect_fails_and_leaves_no_part_file() {
    let base = mock_disconnecting_upstream().await;
    let dir = std::env::temp_dir().join("downloader-engine-unit-disconnect");
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("file.tar.gz");

    let err = downloader::engine::download(
        &client(),
        &format!("{base}/file").parse().unwrap(),
        &dest,
        |_, _| {},
    )
    .await
    .expect_err("mid-stream disconnect must fail");

    // The destination never appears (the rename never happened) and the
    // partial .part file is cleaned up — the engine's failure path.
    assert!(!dest.exists(), "{err}");
    assert!(!dir.join("file.tar.gz.part").exists());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn redownload_overwrites_existing_dest() {
    let base = mock_upstream().await;
    let dir = std::env::temp_dir().join("downloader-engine-unit-overwrite");
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("file.tar.gz");
    std::fs::write(&dest, b"stale previous download").unwrap();

    let record = downloader::engine::download(
        &client(),
        &format!("{base}/file").parse().unwrap(),
        &dest,
        |_, _| {},
    )
    .await
    .expect("re-download");

    assert_eq!(record.bytes, PAYLOAD.len() as u64);
    assert_eq!(std::fs::read(&dest).unwrap(), PAYLOAD);
    assert!(!dir.join("file.tar.gz.part").exists());

    std::fs::remove_dir_all(&dir).unwrap();
}

/// Mock serving the payload without a content-length header (chunked).
async fn mock_unsized_upstream() -> String {
    use axum::body::Body;

    // An `unfold` stream reports an unknown size hint, so the response
    // carries no content-length (a plain `Body::from(vec)` would).
    let app = Router::new().route(
        "/file",
        get(move || {
            // Owned copies queued as the stream's state (an FnMut
            // closure cannot hand out futures borrowing its captures).
            let chunks: std::collections::VecDeque<Vec<u8>> = {
                let (a, b) = PAYLOAD.split_at(PAYLOAD.len() / 2);
                [a.to_vec(), b.to_vec()].into()
            };
            let body = Body::from_stream(futures_util::stream::unfold(
                chunks,
                |mut chunks| async move {
                    let item = chunks.pop_front()?;
                    Some((Ok::<_, std::io::Error>(item), chunks))
                },
            ));
            async move { axum::response::Response::new(body) }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn progress_without_content_length_reports_unknown_total() {
    let base = mock_unsized_upstream().await;
    let dir = std::env::temp_dir().join("downloader-engine-unit-unsized");
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("file.bin");

    use std::sync::{Arc, Mutex};
    type ProgressLog = Vec<(u64, Option<u64>)>;
    let progress: Arc<Mutex<ProgressLog>> = Arc::default();
    let sink = Arc::clone(&progress);

    let record = downloader::engine::download(
        &client(),
        &format!("{base}/file").parse().unwrap(),
        &dest,
        move |bytes, total| {
            sink.lock().unwrap().push((bytes, total));
        },
    )
    .await
    .expect("download without content-length");

    assert_eq!(record.bytes, PAYLOAD.len() as u64);
    let seen = progress.lock().unwrap().clone();
    assert!(!seen.is_empty(), "progress must fire at least once");
    // No total was ever declared; every report carries None.
    assert!(seen.iter().all(|(_, total)| total.is_none()), "{seen:?}");
    // And the byte counts are monotonic.
    let counts: Vec<u64> = seen.iter().map(|(bytes, _)| *bytes).collect();
    assert!(
        counts.windows(2).all(|pair| pair[0] <= pair[1]),
        "{counts:?}"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}
