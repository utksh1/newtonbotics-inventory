use async_trait::async_trait;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use oauth2::PkceCodeChallenge;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{config::Config, error::AppError};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GoogleUserInfo {
    pub sub: String,
    pub email: String,
    pub email_verified: bool,
    pub name: String,
}

#[async_trait]
pub trait GoogleOAuthClient: Send + Sync {
    fn authorization_url(
        &self,
        state: &str,
        challenge: &str,
        nonce: &str,
    ) -> Result<String, AppError>;

    async fn exchange_and_verify_id_token(
        &self,
        code: &str,
        pkce_verifier: &str,
        expected_nonce: &str,
    ) -> Result<GoogleUserInfo, AppError>;
}

#[derive(Clone)]
pub struct GoogleOAuth {
    config: Config,
    http: reqwest::Client,
}

#[derive(Deserialize)]
struct GoogleTokenResponse {
    id_token: String,
}

#[derive(Deserialize)]
struct GoogleJwks {
    keys: Vec<GoogleJwk>,
}

#[derive(Deserialize)]
struct GoogleJwk {
    kid: String,
    kty: String,
    alg: Option<String>,
    #[serde(rename = "use")]
    usage: Option<String>,
    n: String,
    e: String,
}

#[derive(Deserialize)]
struct GoogleIdTokenClaims {
    iss: String,
    sub: String,
    aud: String,
    nonce: String,
    email: String,
    email_verified: bool,
    name: Option<String>,
}

impl GoogleOAuth {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            http: reqwest::Client::new(),
        }
    }

    fn redirect_uri(&self) -> String {
        format!(
            "{}/api/auth/google/callback",
            self.config.app_base_url.trim_end_matches('/')
        )
    }
}

#[async_trait]
impl GoogleOAuthClient for GoogleOAuth {
    fn authorization_url(
        &self,
        state: &str,
        challenge: &str,
        nonce: &str,
    ) -> Result<String, AppError> {
        if self.config.google_client_id.is_empty() {
            return Err(AppError::unavailable("Google sign-in is not configured"));
        }
        let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth")
            .map_err(|_| AppError::internal("Google authorization URL is invalid"))?;
        url.query_pairs_mut()
            .append_pair("client_id", &self.config.google_client_id)
            .append_pair("redirect_uri", &self.redirect_uri())
            .append_pair("response_type", "code")
            .append_pair("scope", "openid email profile")
            .append_pair("state", state)
            .append_pair("nonce", nonce)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256");
        Ok(url.into())
    }

    async fn exchange_and_verify_id_token(
        &self,
        code: &str,
        pkce_verifier: &str,
        expected_nonce: &str,
    ) -> Result<GoogleUserInfo, AppError> {
        if self.config.google_client_id.is_empty() || self.config.google_client_secret.is_empty() {
            return Err(AppError::unavailable("Google sign-in is not configured"));
        }
        let redirect_uri = self.redirect_uri();
        let token = self
            .http
            .post("https://oauth2.googleapis.com/token")
            .form(&[
                ("client_id", self.config.google_client_id.as_str()),
                ("client_secret", self.config.google_client_secret.as_str()),
                ("code", code),
                ("code_verifier", pkce_verifier),
                ("grant_type", "authorization_code"),
                ("redirect_uri", redirect_uri.as_str()),
            ])
            .send()
            .await
            .map_err(|_| AppError::unavailable("Google sign-in could not be reached"))?
            .error_for_status()
            .map_err(|_| oauth_invalid())?
            .json::<GoogleTokenResponse>()
            .await
            .map_err(|_| oauth_invalid())?;
        let header = decode_header(&token.id_token).map_err(|_| oauth_invalid())?;
        if header.alg != Algorithm::RS256 {
            return Err(oauth_invalid());
        }
        let kid = header.kid.ok_or_else(oauth_invalid)?;
        let jwks = self
            .http
            .get("https://www.googleapis.com/oauth2/v3/certs")
            .send()
            .await
            .map_err(|_| AppError::unavailable("Google sign-in could not be reached"))?
            .error_for_status()
            .map_err(|_| oauth_invalid())?
            .json::<GoogleJwks>()
            .await
            .map_err(|_| oauth_invalid())?;
        let key = jwks
            .keys
            .into_iter()
            .find(|key| {
                key.kid == kid
                    && key.kty == "RSA"
                    && key.alg.as_deref().is_none_or(|alg| alg == "RS256")
                    && key.usage.as_deref().is_none_or(|usage| usage == "sig")
            })
            .ok_or_else(oauth_invalid)?;
        let decoding_key =
            DecodingKey::from_rsa_components(&key.n, &key.e).map_err(|_| oauth_invalid())?;
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&[self.config.google_client_id.as_str()]);
        validation.set_issuer(&["https://accounts.google.com", "accounts.google.com"]);
        let claims = decode::<GoogleIdTokenClaims>(&token.id_token, &decoding_key, &validation)
            .map_err(|_| oauth_invalid())?
            .claims;
        if claims.nonce != expected_nonce
            || claims.sub.is_empty()
            || claims.email.is_empty()
            || !claims.email_verified
            || claims.aud != self.config.google_client_id
            || !matches!(
                claims.iss.as_str(),
                "https://accounts.google.com" | "accounts.google.com"
            )
        {
            return Err(oauth_invalid());
        }
        Ok(GoogleUserInfo {
            sub: claims.sub,
            email: claims.email,
            email_verified: claims.email_verified,
            name: claims.name.unwrap_or_default(),
        })
    }
}

pub fn create_pkce_pair() -> (String, String) {
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    (challenge.as_str().to_owned(), verifier.secret().to_owned())
}

fn oauth_invalid() -> AppError {
    AppError::new(
        axum::http::StatusCode::BAD_REQUEST,
        "INVALID_TOKEN",
        "Google sign-in could not be verified",
    )
}
