//! Router integration tests, driven through the crate's public API.
//!
//! These exercise `build_router` in-process — the same surface the binary
//! serves. Per the Rust Book's test organization, tests that go through the
//! public API live in `tests/`, not inline `#[cfg(test)]` modules.

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use tower::ServiceExt;

mod common;

use common::{body_string, test_app};

#[tokio::test]
async fn health_returns_ok() {
    let app = test_app();
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_string(response).await, r#"{"status":"ok"}"#);
}

#[tokio::test]
async fn unknown_api_route_requires_auth() {
    // Contract change with the auth middleware: unknown /api paths now
    // answer 401 for unauthenticated requests (never leak route existence);
    // authenticated unknown paths still 404 via api_fallback.
    let app = test_app();
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/does-not-exist")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn missing_asset_with_extension_is_404() {
    // A missing extension'd path is never SPA-fallbacked.
    let app = test_app();
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/does-not-exist.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(body_string(response).await.contains("no such asset"));
}

#[tokio::test]
async fn unknown_route_falls_back_to_spa() {
    let app = test_app();
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/some-page")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert!(body_string(response).await.contains("fixture SPA"));
}

#[tokio::test]
async fn script_is_served_with_javascript_content_type() {
    let app = test_app();
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/app.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response.headers()["content-type"]
            .to_str()
            .unwrap()
            .contains("javascript")
    );
    assert!(body_string(response).await.contains("fixture"));
}

#[tokio::test]
async fn missing_assets_are_reported() {
    let app = test_app();
    std::fs::remove_file(app.data_dir.join("web/dist/index.html")).unwrap();
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/dashboard")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(body_string(response).await.contains("SPA assets missing"));
}

#[tokio::test]
async fn traversal_cannot_read_outside_assets() {
    let app = test_app();
    std::fs::write(app.data_dir.join("secret.txt"), "not public").unwrap();
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/../../secret.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[cfg(unix)]
#[tokio::test]
async fn symlink_cannot_read_outside_assets() {
    let app = test_app();
    std::fs::write(app.data_dir.join("secret.txt"), "not public").unwrap();
    std::os::unix::fs::symlink(
        app.data_dir.join("secret.txt"),
        app.data_dir.join("web/dist/secret.txt"),
    )
    .unwrap();
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/secret.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[test]
fn validation_reports_missing_index() {
    let dir = tempfile::tempdir().unwrap();
    let error = engrenage::routes::assets::validate(dir.path()).unwrap_err();
    assert!(error.to_string().contains("index.html"));
}
