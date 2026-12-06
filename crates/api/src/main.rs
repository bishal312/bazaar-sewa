mod config;
mod error;
mod routes;

use anyhow::Context;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use config::AppConfig;
use error::ApiError;
use serde::Serialize;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;
use routes::listings::{create_listing, get_listing, list_listings, mark_listing_sold};

#[derive(Clone)]
struct AppState {
    db: PgPool,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    database: &'static str,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .json()
        .init();

    let cfg = AppConfig::from_env().context("failed to load configuration")?;
    let db = PgPoolOptions::new()
        .max_connections(cfg.max_db_connections)
        .connect(&cfg.database_url)
        .await
        .context("failed to connect to PostgresSQL")?;

    let state = AppState { db };

    let app = Router::new()
        .route("/health", get(healt_check))
        .with_state(state);

    let listener = TcpListener::bind(cfg.bind_addr)
        .await
        .context("failed to bind TCP layer")?;

    tracing::info!(addr = %cfg.bind_addr, "starting bazaar API server");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("server exited with error")?;

    Ok(())
}

async fn healt_check(State(state): State<AppState>) -> Result<(StatusCode, Json<HealthResponse>), ApiError> {
    sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.db)
        .await
        .map_err(|e| ApiError::Internal(e.into()))?;

    Ok((
        StatusCode::OK,
        Json(HealthResponse {
            status: "ok",
            database: "reachable",
        }),
    ))
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutdown signal received");
}