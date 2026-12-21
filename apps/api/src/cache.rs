use redis::{Script, aio::ConnectionManager};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

#[derive(Clone)]
pub struct RedisStore {
    manager: ConnectionManager,
    namespace: String,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct KioskSessionData {
    pub member_id: Uuid,
}

#[derive(Debug, Error)]
pub enum RedisStoreError {
    #[error("Redis operation failed: {0}")]
    Redis(#[from] redis::RedisError),
    #[error("Redis value could not be serialized: {0}")]
    Json(#[from] serde_json::Error),
}

impl RedisStore {
    pub fn new(manager: ConnectionManager) -> Self {
        Self {
            manager,
            namespace: String::new(),
        }
    }

    pub fn with_prefix(manager: ConnectionManager, namespace: impl Into<String>) -> Self {
        Self {
            manager,
            namespace: namespace.into().trim_matches(':').to_owned(),
        }
    }

    fn key(&self, key: &str) -> String {
        if self.namespace.is_empty() {
            key.to_owned()
        } else {
            format!("{}:{key}", self.namespace)
        }
    }

    pub async fn ping(&self) -> Result<(), RedisStoreError> {
        let mut connection = self.manager.clone();
        redis::cmd("PING")
            .query_async::<String>(&mut connection)
            .await?;
        Ok(())
    }

    pub async fn put_user_session(
        &self,
        token_hash: &str,
        user_id: Uuid,
        ttl_secs: u64,
    ) -> Result<(), RedisStoreError> {
        let mut connection = self.manager.clone();
        let session_key = self.key(&format!("sess:{token_hash}"));
        let user_key = self.key(&format!("user_sess:{user_id}"));
        redis::pipe()
            .atomic()
            .cmd("SET")
            .arg(session_key)
            .arg(user_id.to_string())
            .arg("EX")
            .arg(ttl_secs.max(1))
            .ignore()
            .cmd("SADD")
            .arg(user_key.clone())
            .arg(token_hash)
            .ignore()
            .cmd("EXPIRE")
            .arg(user_key)
            .arg(7 * 24 * 60 * 60)
            .ignore()
            .query_async::<()>(&mut connection)
            .await?;
        Ok(())
    }

    pub async fn get_user_session(
        &self,
        token_hash: &str,
    ) -> Result<Option<Uuid>, RedisStoreError> {
        let mut connection = self.manager.clone();
        let value: Option<String> = redis::cmd("GET")
            .arg(self.key(&format!("sess:{token_hash}")))
            .query_async(&mut connection)
            .await?;
        Ok(value.and_then(|id| Uuid::parse_str(&id).ok()))
    }

    pub async fn delete_user_session(
        &self,
        token_hash: &str,
        user_id: Uuid,
    ) -> Result<(), RedisStoreError> {
        let mut connection = self.manager.clone();
        redis::pipe()
            .atomic()
            .cmd("DEL")
            .arg(self.key(&format!("sess:{token_hash}")))
            .ignore()
            .cmd("SREM")
            .arg(self.key(&format!("user_sess:{user_id}")))
            .arg(token_hash)
            .ignore()
            .query_async::<()>(&mut connection)
            .await?;
        Ok(())
    }

    pub async fn revoke_all_user_sessions(&self, user_id: Uuid) -> Result<(), RedisStoreError> {
        let mut connection = self.manager.clone();
        let user_key = self.key(&format!("user_sess:{user_id}"));
        let session_prefix = self.key("sess:");
        Script::new(
            "local sessions = redis.call('SMEMBERS', KEYS[1]); \
             for i = 1, #sessions do redis.call('DEL', ARGV[1] .. sessions[i]); end; \
             redis.call('DEL', KEYS[1]); return #sessions",
        )
        .key(user_key)
        .arg(session_prefix)
        .invoke_async::<i64>(&mut connection)
        .await?;
        Ok(())
    }

    pub async fn put_kiosk_session(
        &self,
        token_hash: &str,
        data: KioskSessionData,
        ttl_secs: u64,
    ) -> Result<(), RedisStoreError> {
        let mut connection = self.manager.clone();
        let kiosk_key = self.key(&format!("kiosk_sess:{token_hash}"));
        let member_key = self.key(&format!("member_kiosk_sess:{}", data.member_id));
        let value = serde_json::to_string(&data)?;
        redis::pipe()
            .atomic()
            .cmd("SET")
            .arg(kiosk_key)
            .arg(value)
            .arg("EX")
            .arg(ttl_secs.max(1))
            .ignore()
            .cmd("SADD")
            .arg(member_key.clone())
            .arg(token_hash)
            .ignore()
            .cmd("EXPIRE")
            .arg(member_key)
            .arg(7 * 24 * 60 * 60)
            .ignore()
            .query_async::<()>(&mut connection)
            .await?;
        Ok(())
    }

    pub async fn get_kiosk_session(
        &self,
        token_hash: &str,
    ) -> Result<Option<KioskSessionData>, RedisStoreError> {
        let mut connection = self.manager.clone();
        let value: Option<String> = redis::cmd("GET")
            .arg(self.key(&format!("kiosk_sess:{token_hash}")))
            .query_async(&mut connection)
            .await?;
        value
            .map(|json| serde_json::from_str(&json).map_err(RedisStoreError::from))
            .transpose()
    }

    pub async fn delete_kiosk_session(&self, token_hash: &str) -> Result<(), RedisStoreError> {
        let Some(data) = self.get_kiosk_session(token_hash).await? else {
            return Ok(());
        };
        let mut connection = self.manager.clone();
        redis::pipe()
            .atomic()
            .cmd("DEL")
            .arg(self.key(&format!("kiosk_sess:{token_hash}")))
            .ignore()
            .cmd("SREM")
            .arg(self.key(&format!("member_kiosk_sess:{}", data.member_id)))
            .arg(token_hash)
            .ignore()
            .query_async::<()>(&mut connection)
            .await?;
        Ok(())
    }

    pub async fn revoke_member_kiosk_sessions(
        &self,
        member_id: Uuid,
    ) -> Result<(), RedisStoreError> {
        let mut connection = self.manager.clone();
        let member_key = self.key(&format!("member_kiosk_sess:{member_id}"));
        let session_prefix = self.key("kiosk_sess:");
        Script::new(
            "local sessions = redis.call('SMEMBERS', KEYS[1]); \
             for i = 1, #sessions do redis.call('DEL', ARGV[1] .. sessions[i]); end; \
             redis.call('DEL', KEYS[1]); return #sessions",
        )
        .key(member_key)
        .arg(session_prefix)
        .invoke_async::<i64>(&mut connection)
        .await?;
        Ok(())
    }

    pub async fn put_ephemeral_json<T: Serialize>(
        &self,
        key: &str,
        value: &T,
        ttl_secs: u64,
    ) -> Result<(), RedisStoreError> {
        let mut connection = self.manager.clone();
        let value = serde_json::to_string(value)?;
        redis::cmd("SET")
            .arg(self.key(&format!("ephemeral:{key}")))
            .arg(value)
            .arg("EX")
            .arg(ttl_secs.max(1))
            .query_async::<()>(&mut connection)
            .await?;
        Ok(())
    }

    pub async fn take_ephemeral_json<T: DeserializeOwned>(
        &self,
        key: &str,
    ) -> Result<Option<T>, RedisStoreError> {
        let mut connection = self.manager.clone();
        let value: Option<String> = redis::cmd("GETDEL")
            .arg(self.key(&format!("ephemeral:{key}")))
            .query_async(&mut connection)
            .await?;
        value
            .map(|json| serde_json::from_str(&json).map_err(RedisStoreError::from))
            .transpose()
    }

    pub async fn check_rate_limit(
        &self,
        bucket: &str,
        subject: &str,
        limit: u32,
        window_secs: u64,
    ) -> Result<(), crate::error::AppError> {
        let digest = hex::encode(Sha256::digest(subject.as_bytes()));
        let key = self.key(&format!("rl:{bucket}:{digest}"));
        let mut connection = self.manager.clone();
        let count: i64 = Script::new(
            "local count = redis.call('INCR', KEYS[1]); \
             if count == 1 then redis.call('EXPIRE', KEYS[1], ARGV[1]); end; return count",
        )
        .key(key)
        .arg(window_secs.max(1))
        .invoke_async(&mut connection)
        .await
        .map_err(|_| crate::error::AppError::unavailable("Rate-limit store is unavailable"))?;
        if count > i64::from(limit) {
            return Err(crate::error::AppError::new(
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "RATE_LIMITED",
                "Too many attempts. Try again later.",
            ));
        }
        Ok(())
    }

    pub async fn cache_get<T: DeserializeOwned>(
        &self,
        key: &str,
    ) -> Result<Option<T>, RedisStoreError> {
        let mut connection = self.manager.clone();
        let value: Option<String> = redis::cmd("GET")
            .arg(self.key(&format!("cache:{key}")))
            .query_async(&mut connection)
            .await?;
        value
            .map(|json| serde_json::from_str(&json).map_err(RedisStoreError::from))
            .transpose()
    }

    pub async fn cache_set<T: Serialize>(
        &self,
        key: &str,
        value: &T,
        ttl_secs: Option<u64>,
    ) -> Result<(), RedisStoreError> {
        let mut connection = self.manager.clone();
        let value = serde_json::to_string(value)?;
        let mut command = redis::cmd("SET");
        command.arg(self.key(&format!("cache:{key}"))).arg(value);
        if let Some(ttl) = ttl_secs {
            command.arg("EX").arg(ttl.max(1));
        }
        command.query_async::<()>(&mut connection).await?;
        Ok(())
    }

    pub async fn cache_del(&self, key: &str) -> Result<(), RedisStoreError> {
        let mut connection = self.manager.clone();
        redis::cmd("DEL")
            .arg(self.key(&format!("cache:{key}")))
            .query_async::<()>(&mut connection)
            .await?;
        Ok(())
    }

    pub async fn clear_namespace(&self) -> Result<(), RedisStoreError> {
        if self.namespace.is_empty() {
            return Ok(());
        }
        let mut connection = self.manager.clone();
        let pattern = self.key("*");
        let mut cursor = 0_u64;
        loop {
            let (next, keys): (u64, Vec<String>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg(&pattern)
                .arg("COUNT")
                .arg(100)
                .query_async(&mut connection)
                .await?;
            if !keys.is_empty() {
                redis::cmd("DEL")
                    .arg(keys)
                    .query_async::<()>(&mut connection)
                    .await?;
            }
            if next == 0 {
                break;
            }
            cursor = next;
        }
        Ok(())
    }
}
