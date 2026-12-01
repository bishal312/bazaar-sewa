use std::env;
use std::net::SocketAddr;
use thiserror::Error;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub bind_addr: SocketAddr,
    pub database_url: String,
    pub max_db_connections: u32,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("missing required environment variable: {0}")]
    MissingVar(&'static str),
    #[error("invalid bind address: {0}")]
    InvalidBindAddr(String),
    #[error("invalid MAX_DB_CONNECTIONS value: {0}")]
    InvalidPoolSize(String),
}

impl AppConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        let bind_raw = env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".to_string());
        let bind_addr: SocketAddr = bind_raw
            .parse()
            .map_err(|_| ConfigError::InvalidBindAddr(bind_raw))?;

        let database_url = env::var("DATABASE_URL")
            .map_err(|_| ConfigError::MissingVar("DATABASE_URL"))?;

        let max_db_connections: u32 = match env::var("MAX_DB_CONNECTIONS") {
            Ok(val) => val
                .parse::<u32>()
                .map_err(|_| ConfigError::InvalidPoolSize(val.clone()))?,

            Err(_) => 20,
        };

        Ok(Self {
            bind_addr,
            database_url,
            max_db_connections,
        })
    }
}