use std::io;
use std::path::{Component, Path, PathBuf};

use axum::{
    http::{Uri, header},
    response::{IntoResponse, Response},
};

use crate::error::AppError;

/// The packaged SPA lives next to the executable, independently of the cwd.
pub fn default_dir() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let parent = exe
        .parent()
        .ok_or_else(|| io::Error::other("executable has no parent"))?;
    Ok(parent.join("web/dist"))
}

/// Validate the asset tree at startup so a broken release cannot serve an empty dashboard.
pub fn validate(dir: &Path) -> io::Result<()> {
    let index = dir.join("index.html");
    let metadata = std::fs::metadata(&index).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!(
                "SPA assets missing or unreadable at {}: {error}",
                index.display()
            ),
        )
    })?;
    if !metadata.is_file() {
        return Err(io::Error::other(format!(
            "SPA index is not a file: {}",
            index.display()
        )));
    }
    let root = dir.canonicalize()?;
    if !index.canonicalize()?.starts_with(root) {
        return Err(io::Error::other(format!(
            "SPA index points outside asset directory: {}",
            index.display()
        )));
    }
    std::fs::File::open(&index)?;
    Ok(())
}

pub async fn handler(uri: Uri, dir: PathBuf) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let requested = Path::new(path);

    // Reject traversal before touching the filesystem, then resolve symlinks
    // and check the real path remains below the asset root.
    if requested
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return AppError::NotFound(format!("no such asset: {path}")).into_response();
    }
    if let Some(response) = read_asset(&dir, requested).await {
        return response;
    }

    if requested.extension().is_some() {
        return AppError::NotFound(format!("no such asset: {path}")).into_response();
    }
    if let Some(response) = read_asset(&dir, Path::new("index.html")).await {
        return response;
    }
    AppError::NotFound(format!("SPA assets missing at {}", dir.display())).into_response()
}

async fn read_asset(dir: &Path, path: &Path) -> Option<Response> {
    let root = tokio::fs::canonicalize(dir).await.ok()?;
    let file = tokio::fs::canonicalize(dir.join(path)).await.ok()?;
    if !file.starts_with(&root) || !tokio::fs::metadata(&file).await.ok()?.is_file() {
        return None;
    }
    let bytes = tokio::fs::read(&file).await.ok()?;
    let mime = mime_guess::from_path(path)
        .first_or_octet_stream()
        .to_string();
    Some(([(header::CONTENT_TYPE, mime)], bytes).into_response())
}
