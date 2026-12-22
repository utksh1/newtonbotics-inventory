//! Brute-force and abuse limits for unauthenticated auth endpoints.
//!
//! Each attempt is counted against three fixed 15-minute buckets:
//! * the (client IP, email) pair, the tight limit from the spec — an attacker cannot lock a
//!   victim out because their own IP lands in a different bucket;
//! * the client IP alone, so one source cannot spray many addresses;
//! * the email alone with a generous ceiling, so a distributed attack on one account is still
//!   bounded.

use std::{convert::Infallible, net::SocketAddr};

use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::{HeaderMap, request::Parts},
};

use crate::{AppState, error::AppError};

const WINDOW_SECS: u64 = 900;
const PER_IP_LIMIT: u32 = 60;
const PER_EMAIL_LIMIT: u32 = 100;

/// The caller's address as used for rate limiting.
#[derive(Clone, Debug)]
pub struct ClientIp(pub String);

impl FromRequestParts<AppState> for ClientIp {
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|info| info.0);
        Ok(Self(resolve_client_ip(
            &parts.headers,
            peer,
            state.config.trust_proxy_headers,
        )))
    }
}

/// With a trusted proxy the right-most `X-Forwarded-For` entry is the address that proxy saw;
/// entries to its left are client-supplied and forgeable. Without one the socket peer is used,
/// and the header is ignored entirely.
pub fn resolve_client_ip(
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
    trust_proxy: bool,
) -> String {
    if trust_proxy {
        let forwarded = headers
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .map(str::trim)
            .rfind(|entry| !entry.is_empty())
            .and_then(|entry| entry.parse::<std::net::IpAddr>().ok());
        if let Some(ip) = forwarded {
            return ip.to_string();
        }
    }
    peer.map_or_else(|| "unknown".into(), |peer| peer.ip().to_string())
}

/// Counts one attempt on `bucket`; `per_pair` is the limit for the (IP, email) pair.
pub async fn enforce(
    state: &AppState,
    ip: &ClientIp,
    bucket: &str,
    email: Option<&str>,
    per_pair: u32,
) -> Result<(), AppError> {
    let redis = &state.redis;
    redis
        .check_rate_limit(&format!("{bucket}-ip"), &ip.0, PER_IP_LIMIT, WINDOW_SECS)
        .await?;
    if let Some(email) = email {
        redis
            .check_rate_limit(
                &format!("{bucket}-pair"),
                &format!("{}|{email}", ip.0),
                per_pair,
                WINDOW_SECS,
            )
            .await?;
        redis
            .check_rate_limit(bucket, email, PER_EMAIL_LIMIT, WINDOW_SECS)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(value: &str) -> HeaderMap {
        let mut map = HeaderMap::new();
        map.insert("x-forwarded-for", value.parse().unwrap());
        map
    }

    fn peer() -> Option<SocketAddr> {
        Some("192.0.2.9:4000".parse().unwrap())
    }

    #[test]
    fn untrusted_proxy_headers_are_ignored() {
        assert_eq!(
            resolve_client_ip(&headers("203.0.113.1"), peer(), false),
            "192.0.2.9"
        );
    }

    #[test]
    fn trusted_proxy_uses_the_rightmost_entry() {
        assert_eq!(
            resolve_client_ip(&headers("6.6.6.6, 203.0.113.1"), peer(), true),
            "203.0.113.1"
        );
    }

    #[test]
    fn garbage_forwarded_value_falls_back_to_the_peer() {
        assert_eq!(
            resolve_client_ip(&headers("not-an-ip"), peer(), true),
            "192.0.2.9"
        );
        assert_eq!(resolve_client_ip(&HeaderMap::new(), None, true), "unknown");
    }
}
