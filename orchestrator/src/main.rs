mod client;
mod config;
mod error;
mod pool;
mod routes;
mod session;
mod state;
mod worker;

use axum::routing::{get, post};
use axum::Router;
use clap::Parser;
use tracing::info;
use tracing_subscriber::EnvFilter;

use config::Config;
use pool::{health_check_loop, initialize_pool, session_reaper_loop};
use state::new_state;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = Config::parse();
    info!("Starting orchestrator on port {}", config.port);
    info!(
        "Spawning {} workers on ports {}-{}",
        config.workers,
        config.base_port,
        config.base_port + config.workers as u16 - 1
    );

    // Initialize worker pool
    let workers = initialize_pool(&config).await;
    let healthy_count = workers
        .iter()
        .filter(|w| w.health == worker::WorkerHealth::Healthy)
        .count();
    info!("{}/{} workers healthy", healthy_count, config.workers);

    let listen_port = config.port;
    let app_state = new_state(workers, config);

    // Spawn background tasks
    let state_clone = app_state.clone();
    tokio::spawn(health_check_loop(state_clone));

    let state_clone = app_state.clone();
    tokio::spawn(session_reaper_loop(state_clone));

    // Build router
    let app = Router::new()
        .route("/sessions", post(routes::create_session))
        .route(
            "/sessions/:id",
            get(routes::get_session).delete(routes::delete_session),
        )
        .with_state(app_state.clone());

    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{}", listen_port))
        .await
        .expect("failed to bind listener");

    info!("Orchestrator listening on port {}", listen_port);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server error");

    // Cleanup on shutdown
    info!("Shutting down, killing workers...");
    let mut s = app_state.write().await;
    for worker in &mut s.workers {
        if let Some(ref mut proc) = worker.process {
            let _ = proc.kill();
            let _ = proc.wait();
        }
    }
    info!("Shutdown complete");
}

async fn shutdown_signal() {
    tokio::signal::ctrl_c()
        .await
        .expect("failed to listen for ctrl-c");
    info!("Received shutdown signal");
}
