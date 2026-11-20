pub mod auth;
pub mod error;
pub mod install;
pub mod lifecycle;
pub mod routes;
pub mod state;
pub mod versions;

/// Re-export of the `config` crate as a module so `engrenage::config::…`
/// paths (crate code and integration tests) keep resolving unchanged.
pub use config;

/// Re-export of the persistence crate so integration tests can seed and
/// inspect state directly (`engrenage::db::…`) without bypassing the
/// application layer in production code.
pub use db;

use std::future::IntoFuture;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use clap::Parser;

use crate::lifecycle::error::ManagerError;
use crate::state::AppState;

/// Engrenage — Vintage Story server dashboard.
#[derive(Parser, Debug)]
#[command(version, about)]
pub struct Args {
    /// Path to the config file (default: `./engrenage.toml`, created from
    /// defaults when missing)
    #[arg(long)]
    pub config: Option<PathBuf>,

    /// Listen address override (e.g. 0.0.0.0:8080)
    #[arg(long)]
    pub listen: Option<String>,
}

/// Bootstrap, build the router and serve until a shutdown signal arrives.
///
/// Kept in the library (rather than `main.rs`) so integration tests can drive
/// the same code path the binary uses; `main.rs` stays a thin shell.
pub async fn run(args: Args) -> anyhow::Result<()> {
    init_tracing();

    // The config store owns the file from here on: missing file is
    // created from defaults, later dashboard edits persist back into it.
    let store = config::ConfigStore::load(args.config.as_deref()).context("loading config")?;
    if let Some(listen) = args.listen {
        let mut config = store.get();
        config.override_listen_addr(listen);
        store.set(config).context("invalid configuration")?;
    }
    let config = store.get();

    if !routes::assets::has_index() {
        tracing::warn!(
            "SPA assets not built — run `npm run build -w web` (dev: use the Vite dev server instead)"
        );
    }

    std::fs::create_dir_all(&config.data_dir)
        .with_context(|| format!("creating data dir {}", config.data_dir.display()))?;
    std::fs::create_dir_all(config.downloads_dir()).with_context(|| {
        format!(
            "creating downloads dir {}",
            config.downloads_dir().display()
        )
    })?;
    std::fs::create_dir_all(config.runners_dir())
        .with_context(|| format!("creating runners dir {}", config.runners_dir().display()))?;

    let db = db::Db::open(&config.data_dir.join("engrenage.db"))?;
    auth::bootstrap::ensure_bootstrap_admin(&db).await;

    let state =
        AppState::new(store, db, downloader::Settings::default()).context("building app state")?;

    // Queued/running downloads and installations can only be leftovers
    // from a previous process; release their slots before anything can
    // claim them.
    versions::recover_interrupted(&state)
        .await
        .context("recovering interrupted downloads")?;
    install::recover_interrupted(&state)
        .await
        .context("recovering interrupted installations")?;

    versions::spawn_refresh_loop(state.clone());

    // Boot-time autostart of the assigned game server (`[server]
    // autostart_gameserver`), fire-and-forget: a slow or failing start
    // never delays HTTP serving, and its outcome is visible on the
    // dashboard's status card.
    let boot_state = Arc::new(state.clone());
    tokio::spawn(lifecycle::autostart::autostart_if_enabled(boot_state));

    let config = state.config.get();
    tracing::info!(
        listen_addr = %config.listen_addr,
        data_dir = %config.data_dir.display(),
        "starting engrenage"
    );

    let listener = tokio::net::TcpListener::bind(&config.listen_addr).await?;
    let server = Arc::clone(&state.services.server);
    let app = routes::build_router(state);

    let stop_task = tokio::spawn(async move {
        shutdown_signal().await;
        tracing::info!("stopping the game server");
        match server.stop().await {
            Err(ManagerError::NotRunning) => tracing::debug!("game server was not running"),
            Err(err) => tracing::warn!("game server stop failed: {err}"),
            _ => tracing::info!("game server stopped"),
        }
    });

    let serve = axum::serve(listener, app).with_graceful_shutdown(shutdown_signal());

    // Handle graceful shutdown. Propagates the graceful shutdown to the
    // gameserver. At the same time, proceed with HTTP drain.
    serve_and_join(serve, stop_task).await?;

    tracing::info!("shutdown complete");
    Ok(())
}

/// Serve until the graceful shutdown future resolves, then join the
/// concurrent server-stop task before returning.
///
/// On a successful serve (signal-driven shutdown) the stop task is joined:
/// its graceful window may outlast the connection drain, and the process
/// must not exit while the game server is still shutting down. On a serve
/// failure the stop task is aborted; any live child is then cleaned up
/// either by the detached graceful stop or, failing that, by the `Drop`
/// backstop before process exit.
async fn serve_and_join(
    serve: impl IntoFuture<Output = io::Result<()>>,
    stop: tokio::task::JoinHandle<()>,
) -> anyhow::Result<()> {
    let serve_result = serve.await;
    if serve_result.is_ok() {
        if let Err(join_error) = stop.await {
            tracing::warn!("game server stop task failed: {join_error}");
        }
        Ok(())
    } else {
        stop.abort();
        serve_result.context("http server")
    }
}

fn init_tracing() {
    use tracing_subscriber::EnvFilter;

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("install ctrl_c handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    tracing::info!("shutdown signal received");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[tokio::test]
    async fn joins_the_stop_task_after_a_successful_serve() {
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stopped);
        let stop_task = tokio::spawn(async move {
            // A graceful window that outlasts the (instant) drain.
            tokio::time::sleep(Duration::from_millis(50)).await;
            flag.store(true, Ordering::Release);
        });

        let serve = async { Ok::<(), io::Error>(()) };
        serve_and_join(serve, stop_task).await.expect("serve");

        assert!(stopped.load(Ordering::Acquire));
    }
    #[tokio::test]
    async fn aborts_the_stop_task_when_the_serve_fails() {
        let stop_task = tokio::spawn(async { std::future::pending::<()>().await });
        let serve = async { Err(io::Error::other("accept failed")) };

        let err = serve_and_join(serve, stop_task)
            .await
            .expect_err("serve failure propagates");
        assert!(
            err.chain()
                .any(|cause| cause.to_string().contains("accept failed")),
            "unexpected error: {err:?}"
        );
    }
}
