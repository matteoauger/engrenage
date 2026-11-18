pub mod auth;
pub mod config;
pub mod error;
pub mod install;
pub mod lifecycle;
pub mod routes;
pub mod state;
pub mod versions;

/// Re-export of the persistence crate so integration tests can seed and
/// inspect state directly (`engrenage::db::…`) without bypassing the
/// application layer in production code.
pub use db;

use std::path::PathBuf;

use anyhow::Context;
use clap::Parser;

use crate::state::AppState;

/// Engrenage — Vintage Story server dashboard.
#[derive(Parser, Debug)]
#[command(version, about)]
pub struct Args {
    /// Path to the config file (default: ./engrenage.toml if present, else built-in defaults)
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

    let mut config = config::Config::load(args.config.as_deref()).context("loading config")?;
    if let Some(listen) = args.listen {
        config.override_listen_addr(listen);
    }
    config.validate().context("invalid configuration")?;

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

    let state = AppState::new(config, db).context("building app state")?;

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

    tracing::info!(
        listen_addr = %state.config.listen_addr,
        data_dir = %state.config.data_dir.display(),
        "starting engrenage"
    );

    let listener = tokio::net::TcpListener::bind(&state.config.listen_addr).await?;
    let app = routes::build_router(state);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("shutdown complete");
    Ok(())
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
