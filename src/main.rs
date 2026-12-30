mod auth;
mod config;
mod db;
mod dns;
mod error;
mod events;
mod http_util;
mod mail;
mod models;
mod ratelimit;
mod routes;
mod services;
mod state;
mod totp;
mod util;

#[cfg(test)]
mod tests;

use crate::config::Config;
use crate::state::AppState;
use std::net::SocketAddr;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = dotenvy::dotenv();

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("swoopd=info,tower_http=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .compact()
        .init();

    let config = Config::load()?;
    let database = db::connect(&config).await?;

    let address = format!("{}:{}", config.host, config.port);
    let initialized = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users")
        .fetch_one(&database)
        .await
        .map(|count| count > 0)
        .unwrap_or(false);
    let state = AppState::new(database, config.clone());
    services::cleanup::spawn_cleanup(state.clone());

    let app = routes::build_router(state);
    let listener = TcpListener::bind(&address).await?;
    tracing::info!(
        address = %address,
        data_dir = %config.data_dir.display(),
        max_upload_mb = config.max_upload_mb,
        "{} is ready",
        crate::config::APP_NAME
    );
    if !initialized {
        let host = if config.host == "0.0.0.0" || config.host == "::" {
            "localhost"
        } else {
            config.host.as_str()
        };
        tracing::info!(
            "first run: open http://{host}:{}/setup to create your admin account",
            config.port
        );
    }

    // Connect info gives every handler the TCP peer address for rate limiting.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutting down");
}
