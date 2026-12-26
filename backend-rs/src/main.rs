use standly_api::{build_app, config::Config};
use tokio::net::TcpListener;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

#[tokio::main]
async fn main() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let log_json = std::env::var("STANDLY_LOG_FORMAT")
        .map(|v| v.eq_ignore_ascii_case("json"))
        .unwrap_or(false);

    if log_json {
        tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer().json())
            .init();
    } else {
        tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer().compact())
            .init();
    }

    let cfg = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "refusing to start due to invalid configuration");
            std::process::exit(1);
        }
    };

    let bind_addr = cfg.bind_addr.clone();
    let mode = cfg.mode.as_str().to_string();
    let (app, state) = match build_app(cfg).await {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(error = %e, "failed to initialize application");
            std::process::exit(1);
        }
    };

    let listener = TcpListener::bind(&bind_addr)
        .await
        .expect("failed to bind TCP listener");
    tracing::info!(addr = %bind_addr, mode = %mode, "standly-api listening");

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let maintenance_handle = standly_api::maintenance::spawn_maintenance_worker(
        state.pool.clone(),
        state.config.clone(),
        shutdown_rx,
    );

    let pool = state.pool.clone();
    let mcp_shutdown = state.mcp.clone();
    let shutdown_tx_for_signal = shutdown_tx.clone();
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown_signal().await;
            let _ = shutdown_tx_for_signal.send(true);
            mcp_shutdown.cancel_all();
        })
        .await
        .expect("server exited with error");

    let _ = shutdown_tx.send(true);
    if let Err(err) = maintenance_handle.await {
        tracing::warn!(error = %err, "maintenance worker join failed");
    }
    drop(state);
    standly_api::db::shutdown_pool(&pool).await;
    tracing::info!("standly-api shut down cleanly");
}

async fn shutdown_signal() {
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
}
