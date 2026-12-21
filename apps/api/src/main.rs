use newtonbotics_api::{AppState, build_router, config::Config};
use redis::Client;
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let config = Config::from_env()?;
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await?;
    let redis = Client::open(config.redis_url.as_str())?
        .get_connection_manager()
        .await?;
    let listener = tokio::net::TcpListener::bind(config.listen_addr()).await?;
    tracing::info!(address = %listener.local_addr()?, "API listening");
    axum::serve(listener, build_router(AppState { pool, redis })).await?;
    Ok(())
}
