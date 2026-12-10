use anyhow::Context;
use echo_server::{config::Config, db, state::AppState};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // A missing .env is fine; a malformed one is not.
    if let Err(e) = dotenvy::dotenv() {
        if !e.not_found() {
            return Err(e).context("failed to parse .env");
        }
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("echo_server=info,tower_http=info,sqlx=warn")),
        )
        .init();

    let config = Config::from_env().context("invalid configuration")?;
    let db = db::connect(&config.database_url).await?;
    db::migrate(&db).await?;

    if config.jwt_secret_ephemeral {
        tracing::warn!("ECHO_JWT_SECRET is not set: using a random secret for this run. Fine for development; set it in production.");
    }
    if matches!(config.mail, echo_server::config::MailConfig::Log) {
        tracing::warn!("ECHO_SMTP_URL is not set: password reset codes will be written to this log instead of emailed.");
    }

    let state = AppState::new(config.clone(), db)?;
    let app = echo_server::app(state);

    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("failed to bind {}", config.bind_addr))?;
    tracing::info!(addr = %config.bind_addr, "ECHO server listening");

    // ConnectInfo gives handlers the peer address (rate limits, sessions list).
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .context("server error")?;

    tracing::info!("shut down cleanly");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %e, "failed to listen for Ctrl+C");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(e) => {
                tracing::error!(error = %e, "failed to listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutdown signal received");
}
