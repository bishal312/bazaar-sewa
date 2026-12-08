mod config;
mod error;
mod routes;

use anyhow::Context;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use config::AppConfig;
use error::ApiError;
use serde::Serialize;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;
use routes::listings::{create_listing, get_listing, list_listings, mark_listing_sold};
use dotenvy;

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    database: &'static str,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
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

    let app = Router::new()
        .route("/health", get(healt_check))
        .route("/listings", get(list_listings).post(create_listing))
        .route("/listings", get(get_listing))
        .route("/listings/{id}/mark-sold", post(mark_listing_sold))
        .with_state(db);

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

async fn healt_check(State(db): State<PgPool>) -> Result<(StatusCode, Json<HealthResponse>), ApiError> {
    sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&db)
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