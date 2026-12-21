use std::{env, net::SocketAddr};

#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: String,
    pub redis_url: String,
    pub session_secret: String,
    pub app_base_url: String,
    pub app_env: String,
    pub port: u16,
    pub google_client_id: String,
    pub google_client_secret: String,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_user: String,
    pub smtp_pass: String,
    pub smtp_from: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("PORT must be a valid TCP port")]
    InvalidPort,
    #[error("SMTP_PORT must be a valid TCP port")]
    InvalidSmtpPort,
    #[error("APP_ENV must be development, production, or test")]
    InvalidAppEnv,
    #[error("SESSION_SECRET must be set outside development")]
    MissingSessionSecret,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let app_env = env::var("APP_ENV").unwrap_or_else(|_| "development".into());
        if !matches!(app_env.as_str(), "development" | "production" | "test") {
            return Err(ConfigError::InvalidAppEnv);
        }
        let session_secret = env::var("SESSION_SECRET").unwrap_or_default();
        if app_env != "development" && session_secret.is_empty() {
            return Err(ConfigError::MissingSessionSecret);
        }
        let port = env::var("PORT")
            .unwrap_or_else(|_| "3000".into())
            .parse()
            .map_err(|_| ConfigError::InvalidPort)?;
        let smtp_port = env::var("SMTP_PORT")
            .unwrap_or_else(|_| "465".into())
            .parse()
            .map_err(|_| ConfigError::InvalidSmtpPort)?;
        Ok(Self {
            database_url: env::var("DATABASE_URL")
                .unwrap_or_else(|_| "postgres://newton:newton@127.0.0.1:5432/newtonbotics".into()),
            redis_url: env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".into()),
            session_secret: if session_secret.is_empty() {
                "development-only-change-this-session-secret-before-deploying".into()
            } else {
                session_secret
            },
            app_base_url: env::var("APP_BASE_URL")
                .unwrap_or_else(|_| "http://localhost:5173".into()),
            app_env,
            port,
            google_client_id: env::var("GOOGLE_CLIENT_ID").unwrap_or_default(),
            google_client_secret: env::var("GOOGLE_CLIENT_SECRET").unwrap_or_default(),
            smtp_host: env::var("SMTP_HOST").unwrap_or_else(|_| "smtp.gmail.com".into()),
            smtp_port,
            smtp_user: env::var("SMTP_USER").unwrap_or_default(),
            smtp_pass: env::var("SMTP_PASS").unwrap_or_default(),
            smtp_from: env::var("SMTP_FROM").unwrap_or_default(),
        })
    }

    pub fn listen_addr(&self) -> SocketAddr {
        SocketAddr::from(([0, 0, 0, 0], self.port))
    }
}
