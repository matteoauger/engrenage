pub mod assets;
pub mod logs;
pub mod metrics;
pub mod mods;
pub mod players;
pub mod server;
pub mod settings;
pub mod versions;
pub mod ws;

use axum::{
    Json, Router,
    extract::DefaultBodyLimit,
    http::Uri,
    routing::{get, post},
};
use serde_json::json;
use std::path::PathBuf;
use tower_http::trace::TraceLayer;

use crate::auth::handlers;
use crate::auth::middleware::auth_middleware;
use crate::error::AppError;
use crate::routes::logs as log_handlers;
use crate::routes::metrics as metrics_handlers;
use crate::routes::mods as mods_handlers;
use crate::routes::players as player_handlers;
use crate::routes::server as server_handlers;
use crate::routes::settings as settings_handlers;
use crate::routes::versions as versions_handlers;
use crate::state::AppState;

/// Build the whole application router: health check, auth API, protected API
/// mount, and SPA assets as fallback for anything else.
pub fn build_router(state: AppState) -> Router {
    // An unavailable executable path is treated as an absent SPA; `run`
    // reports the actual error at startup. In-process callers can inject
    // their own fixture directory through `build_router_with_assets`.
    let dir = assets::default_dir().unwrap_or_else(|_| PathBuf::from("web/dist"));
    build_router_with_assets(state, dir)
}

/// Build a router with a specified on-disk SPA directory.
pub fn build_router_with_assets(state: AppState, dir: PathBuf) -> Router {
    tracing::debug!(data_dir = %state.config.get().data_dir.display(), "building router");

    // Everything under /api requires a session, except /api/auth/login
    // (allowlisted inside the middleware).
    let api = Router::new()
        .nest(
            "/auth",
            Router::new()
                .route("/login", post(handlers::login))
                .route("/logout", post(handlers::logout))
                .route("/me", get(handlers::me))
                .route("/change-password", post(handlers::change_password)),
        )
        .nest(
            "/versions",
            Router::new()
                .route("/", get(versions_handlers::list))
                .route("/refresh", post(versions_handlers::refresh))
                .route(
                    "/{version}/download",
                    post(versions_handlers::start_download)
                        .get(versions_handlers::download_status)
                        .delete(versions_handlers::delete_download),
                ),
        )
        .nest(
            "/mods",
            Router::new()
                .route("/catalog", get(mods_handlers::catalog))
                .route("/deployment", get(mods_handlers::deployment))
                .route(
                    "/deployment/adoption-preview",
                    get(mods_handlers::adoption_preview),
                )
                .route("/deployment/adopt", post(mods_handlers::adopt))
                .route(
                    "/deployment/preview",
                    post(mods_handlers::preview_deployment),
                )
                .route("/deployment/apply", post(mods_handlers::apply_deployment))
                .route("/catalog/{id}", get(mods_handlers::detail))
                .route("/versions/{version}", get(mods_handlers::list))
                .route(
                    "/versions/{version}/import-sources",
                    get(mods_handlers::import_sources),
                )
                .route("/versions/{version}/import", post(mods_handlers::import))
                .route("/versions/{version}/check", post(mods_handlers::check))
                .route(
                    "/versions/{version}/update-all",
                    post(mods_handlers::update_all),
                )
                .route("/versions/{version}/entries", post(mods_handlers::add))
                .route(
                    "/versions/{version}/upload",
                    post(mods_handlers::upload)
                        .layer(DefaultBodyLimit::max(128 * 1024 * 1024 + 2 * 1024 * 1024)),
                )
                .route(
                    "/versions/{version}/entries/{mod_id}",
                    axum::routing::delete(mods_handlers::remove),
                )
                .route(
                    "/versions/{version}/entries/{mod_id}/update",
                    post(mods_handlers::update),
                )
                .route(
                    "/versions/{version}/entries/{mod_id}/thumbnail",
                    get(mods_handlers::thumbnail),
                )
                .route("/operations/{id}", get(mods_handlers::job)),
        )
        .nest(
            "/players",
            Router::new()
                .route("/", get(player_handlers::list))
                .route(
                    "/whitelist",
                    axum::routing::post(player_handlers::add_whitelist_player),
                )
                .route(
                    "/whitelist/mode",
                    axum::routing::put(player_handlers::set_whitelist_mode),
                )
                .route(
                    "/whitelist/{player_id}",
                    axum::routing::delete(player_handlers::remove_whitelist_player),
                )
                .route(
                    "/{player_id}/kick",
                    axum::routing::post(player_handlers::kick_player),
                )
                .route(
                    "/{player_id}/ban",
                    axum::routing::post(player_handlers::ban_player)
                        .delete(player_handlers::unban_player),
                )
                .route(
                    "/{player_id}/role",
                    axum::routing::put(player_handlers::set_player_role),
                ),
        )
        .nest(
            "/logs",
            Router::new()
                .route("/files", get(log_handlers::files))
                .route("/entries", get(log_handlers::entries)),
        )
        .nest(
            "/server",
            Router::new()
                .route("/start", post(server_handlers::start))
                .route("/stop", post(server_handlers::stop))
                .route("/restart", post(server_handlers::restart))
                .route("/ws/status", get(ws::status::handler))
                .route("/ws/console", get(ws::console::handler))
                .route("/metrics", get(metrics_handlers::get))
                .route(
                    "/version",
                    get(server_handlers::get_assigned_version).put(server_handlers::assign_version),
                ),
        )
        .nest(
            "/settings",
            Router::new().route(
                "/",
                get(settings_handlers::get).patch(settings_handlers::patch),
            ),
        )
        .fallback(api_fallback)
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ));

    Router::new()
        .route("/health", get(health))
        .nest("/api", api)
        .fallback(move |uri: Uri| {
            let dir = dir.clone();
            async move { assets::handler(uri, dir).await }
        })
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok" }))
}

async fn api_fallback() -> AppError {
    AppError::NotFound("unknown api route".to_owned())
}
