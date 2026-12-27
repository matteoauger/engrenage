mod api_errors;
pub mod auth;
pub mod error;
pub mod lifecycle;
pub mod metrics;
pub mod routes;
mod server_status;
pub mod state;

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

    /// SPA asset directory (default: web/dist next to the executable)
    #[arg(long)]
    pub assets_dir: Option<PathBuf>,
}

/// Bootstrap, build the router and serve until a shutdown signal arrives.
///
/// Kept in the library (rather than `main.rs`) so integration tests can drive
/// the same code path the binary uses; `main.rs` stays a thin shell.
pub async fn run(args: Args) -> anyhow::Result<()> {
    init_tracing();
    let assets_dir = match args.assets_dir {
        Some(dir) => dir,
        None => routes::assets::default_dir().context("locating SPA assets next to executable")?,
    };
    if let Err(error) = routes::assets::validate(&assets_dir) {
        if cfg!(debug_assertions) {
            tracing::warn!(%error, "SPA assets unavailable (dev: use the Vite dev server instead)");
        } else {
            return Err(error).context("validating SPA assets");
        }
    }

    // The config store owns the file from here on: missing file is
    // created from defaults, later dashboard edits persist back into it.
    let store = config::ConfigStore::load(args.config.as_deref()).context("loading config")?;
    if let Some(listen) = args.listen {
        let mut config = store.get();
        config.override_listen_addr(listen);
        store.set(config).context("invalid configuration")?;
    }
    let config = store.get();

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
    state
        .services
        .mods
        .recover_interrupted()
        .await
        .context("recovering interrupted mod downloads")?;
    state
        .services
        .mods
        .recover_deployment()
        .await
        .context("recovering interrupted live mod deployment")?;

    // Queued/running downloads and installations can only be leftovers
    // from a previous process; release their slots before anything can
    // claim them.
    gameserver::versions::recover_interrupted(&state.services.server)
        .await
        .context("recovering interrupted downloads")?;
    gameserver::install::recover_interrupted(&state.services.server)
        .await
        .context("recovering interrupted installations")?;

    gameserver::versions::spawn_refresh_loop((*state.services.server).clone());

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
    let services = Arc::clone(&state.services);
    let app = routes::build_router_with_assets(state, assets_dir);

    // Two consumers need a shutdown-signal registration (the HTTP drain
    // and the game-server stop task); each installs its own handlers
    // eagerly, so an installation failure fails the boot instead of
    // leaving an unstoppable process.
    let stop_shutdown = shutdown_signal()?;
    let serve_shutdown = shutdown_signal()?;

    let stop_task = tokio::spawn(async move {
        stop_shutdown.await;
        tracing::info!("stopping the game server");
        match services.server.stop().await {
            Err(ManagerError::NotRunning) => tracing::debug!("game server was not running"),
            Err(err) => tracing::warn!("game server stop failed: {err}"),
            _ => tracing::info!("game server stopped"),
        }
        // The console session ends with the server.
        services.session.set(None);
    });

    let serve = axum::serve(listener, app).with_graceful_shutdown(serve_shutdown);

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

/// Install the shutdown-signal handlers eagerly and return the future
/// resolving on the first signal (SIGINT or SIGTERM on unix; ctrl-c
/// elsewhere).
///
/// On unix, registration happens here, before the returned future is
/// ever polled, so an installation failure surfaces to the caller
/// instead of making the process unstoppable (or triggering a spurious
/// shutdown). On non-unix, registration is lazy and a failure parks the
/// future forever with an error logged. Multiple registrations of the
/// same signal are supported (the boot path installs one per consumer).
fn shutdown_signal() -> io::Result<impl std::future::Future<Output = ()> + Send + 'static> {
    #[cfg(unix)]
    {
        // Both handlers are registered here, before the returned future
        // is ever polled: a registration failure surfaces to the caller
        // instead of (as `ctrl_c`'s lazy registration would) resolving
        // the select spuriously and shutting the process down at boot.
        let mut interrupt =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        Ok(async move {
            tokio::select! {
                _ = interrupt.recv() => {},
                _ = terminate.recv() => {},
            }
            tracing::info!("shutdown signal received");
        })
    }

    #[cfg(not(unix))]
    {
        // No generic signal registration API: `ctrl_c` installs lazily on
        // first poll, so a registration failure is caught here and parked
        // instead of resolving the select as if a signal had arrived.
        Ok(async move {
            match tokio::signal::ctrl_c().await {
                Ok(()) => tracing::info!("shutdown signal received"),
                Err(err) => {
                    tracing::error!("ctrl_c handler unavailable, shutdown signals disabled: {err}");
                    std::future::pending::<()>().await;
                }
            }
        })
    }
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
