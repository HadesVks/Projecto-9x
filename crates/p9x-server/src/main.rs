mod auth;
mod cli;
mod roblox_ingest;
mod routes_content;
mod routes_core;
mod routes_interactive;
mod sse;
mod state;

use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::routing::{get, post};
use axum::Router;
use clap::Parser;
use p9x_core::AppPaths;
use state::AppState;
use std::net::SocketAddr;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

pub fn build_app(state: AppState) -> Router {
    let paths = state.paths.clone();

    let api_router = Router::new()
        // Auth & Config
        .route("/api/auth/status", get(auth::auth_status))
        .route("/api/auth/login", post(auth::auth_login))
        .route("/api/auth/logout", post(auth::auth_logout))
        .route("/api/auth/pin", post(auth::auth_set_pin))
        .route("/api/bootstrap", get(auth::bootstrap))
        .route("/api/config/export", get(auth::config_export))
        .route("/api/config/import", post(auth::config_import))
        // SSE streams
        .route("/api/stream/events", get(sse::sse_main))
        .route("/api/overlay/events", get(sse::sse_overlay))
        // Domain routers
        .merge(routes_core::router())
        .merge(routes_interactive::router())
        .merge(routes_content::router());

    let overlay = ServeFile::new(paths.public_dir.join("overlay.html"));
    let mut api_router = api_router;
    for path in ["/overlay", "/overlay/", "/overlay/{stream_id}", "/overlay/{stream_id}/", "/overlay.html"] {
        api_router = api_router.route_service(path, overlay.clone());
    }

    let modules = paths.root.join("node_modules");
    api_router
        .route_service(
            "/vendor/chart.umd.min.js",
            ServeFile::new(modules.join("chart.js/dist/chart.umd.min.js")),
        )
        .route_service(
            "/vendor/gsap.min.js",
            ServeFile::new(modules.join("gsap/dist/gsap.min.js")),
        )
        .route_service(
            "/vendor/lucide.min.js",
            ServeFile::new(modules.join("lucide/dist/umd/lucide.min.js")),
        )
        // 8 static mounts matching server.js L83-L105
        .nest_service("/alerts-assets/gifs", ServeDir::new(&paths.alerts_gifs_dir))
        .nest_service("/alerts-assets/sounds", ServeDir::new(&paths.alerts_sounds_dir))
        .nest_service("/alerts-assets/tts", ServeDir::new(&paths.alerts_tts_dir))
        .nest_service("/dance-music", ServeDir::new(&paths.dance_music_dir))
        .nest_service("/dance-gifts", ServeDir::new(&paths.dance_gifts_dir))
        .nest_service("/clips-assets", ServeDir::new(paths.root.join("growth_clips")))
        .nest_service(
            "/kids-shorts-videos",
            ServeDir::new(paths.kids_shorts_base_dir.join("output")),
        )
        .nest_service(
            "/remotion-qa-stills",
            ServeDir::new(paths.remotion_studio_dir.join("qa_stills")),
        )
        // Frontend SPA/static fallback (`public/`)
        .fallback_service(ServeDir::new(&paths.public_dir))
        .layer(middleware::from_fn_with_state(state.clone(), auth::require_auth))
        .layer(middleware::from_fn(|request: axum::extract::Request, next: middleware::Next| async move {
            let path = request.uri().path();
            let overlay = matches!(path, "/overlay" | "/overlay.html") || path.starts_with("/overlay/");
            let page = overlay || path == "/" || path.ends_with(".html");
            let mut response = next.run(request).await;
            if page {
                response.headers_mut().insert(
                    axum::http::header::CACHE_CONTROL,
                    axum::http::HeaderValue::from_static("no-cache, must-revalidate"),
                );
            }
            if overlay && response.status().is_success() {
                response.headers_mut().insert(
                    axum::http::header::CONTENT_TYPE,
                    axum::http::HeaderValue::from_static("text/html; charset=utf-8"),
                );
            }
            response
        }))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024)) // 64 MiB for clip/GIF/music uploads
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn shutdown_signal(state: AppState) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("Shutdown signal received — closing SSE, stopping streams, workers and flushing state");
    let _ = state.shutdown_tx.send(true);
    for s in state.streams.list_streams() {
        let _ = state.streams.stop_stream(&s.id).await;
    }
    state.roblox_ingest
        .stop_live(state.tiktok.clone(), state.vpn.clone(), state.use_vpn)
        .await;
    // Cancel active Remotion & Kids Shorts workers cleanly
    let _ = state.remotion.cancel_production("Apagado del servidor");
    let _ = state.kids_shorts.cancel_production().await;
    // Stop Roblox chat Node subprocess and all manual Webcast listeners
    {
        let mut active = state.roblox_chat.lock().await;
        if let Some(stop) = active.take() {
            state
                .roblox_chat_generation
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = stop.send(());
        }
    }
    {
        let mut chats = state.manual_chats.lock().await;
        for (key, conn) in chats.drain() {
            conn.disconnect();
            state.alerts.disconnect_chat(&key);
        }
    }
    state.roblox.disconnect_streamlabs();
    let _ = state.analytics.save();
}

#[tokio::main]
#[cfg_attr(feature = "hotpath", hotpath::main)]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "p9x_server=info,tower_http=warn".into()),
        )
        .init();

    let parsed = cli::Cli::parse();
    let port_override = match parsed.command {
        Some(cli::Commands::Serve { port }) => port,
        Some(cmd) => {
            if cli::run_subcommand(cmd).await? {
                return Ok(());
            }
            None
        }
        None => None,
    };

    let paths = AppPaths::from_env();
    let state = AppState::bootstrap(paths)?;
    let port = port_override
        .or_else(|| std::env::var("PORT").ok().and_then(|s| s.parse().ok()))
        .unwrap_or_else(|| state.store.snapshot().port);

    sse::spawn_background_tasks(state.clone());
    state.roblox_ingest.start();

    let app = build_app(state.clone());
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    tracing::info!("Projecto-9x Rust server listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(state))
        .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_system_telemetry() {
        let val = sse::read_system_telemetry();
        assert_eq!(val.get("runtime").and_then(|v| v.as_str()), Some("rust"));
        assert!(val.get("memTotalMb").and_then(|v| v.as_u64()).unwrap_or(0) > 0);
    }

    #[test]
    fn test_router_builds_against_real_repo() {
        let root = std::path::PathBuf::from("/home/hades/Proyectos/Projecto-9x");
        if !root.join("config.json").exists() {
            return;
        }
        let state = AppState::bootstrap(AppPaths::new(root)).expect("bootstrap state");
        let _router = build_app(state);
    }
}

#[cfg(test)]
mod parity_tests;
