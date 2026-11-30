use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

pub const SESSION_SCHEMA: u32 = 1;
pub const MAX_COOKIE_HEADER_BYTES: usize = 8 * 1024;
pub const SESSION_TTL: Duration = Duration::from_secs(24 * 60 * 60);
pub const SESSION_SERVICE: &str = "stream-hub";

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("cookie header exceeds {limit} bytes")]
    CookieTooLarge { bytes: usize, limit: usize },
    #[error("cookie header is malformed")]
    MalformedCookie,
    #[error("session host is invalid: {0}")]
    InvalidHost(String),
    #[error("keyring is unavailable")]
    KeyringUnavailable,
    #[error("session secret was not found")]
    NotFound,
    #[error("session IO failed at {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("session JSON failed at {path:?}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionKey {
    pub aggregator_id: String,
    pub host: String,
}

impl SessionKey {
    pub fn new(aggregator_id: impl Into<String>, host: impl Into<String>) -> Self {
        Self {
            aggregator_id: aggregator_id.into(),
            host: canonical_host(&host.into()),
        }
    }

    pub fn from_url(aggregator_id: impl Into<String>, url: &str) -> Result<Self, SessionError> {
        let parsed = Url::parse(url).map_err(|_| SessionError::InvalidHost(url.to_owned()))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| SessionError::InvalidHost(url.to_owned()))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(SessionError::InvalidHost(url.to_owned()));
        }
        Ok(Self::new(aggregator_id, host))
    }

    pub fn account(&self) -> String {
        format!("{}|{}", self.aggregator_id, self.host)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionMetadata {
    pub schema_version: u32,
    pub aggregator_id: String,
    pub host: String,
    pub stored_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionStatus {
    pub available: bool,
    pub reason: Option<&'static str>,
}

impl SessionStatus {
    pub fn unavailable(reason: &'static str) -> Self {
        Self {
            available: false,
            reason: Some(reason),
        }
    }

    pub fn message(self) -> String {
        if self.available {
            "session persistence is available".to_owned()
        } else {
            format!(
                "session persistence is unavailable on this platform: {}",
                self.reason.unwrap_or("unknown reason")
            )
        }
    }
}

#[derive(Debug, Clone)]
enum SessionBackend {
    Os,
    Memory(Arc<Mutex<HashMap<String, String>>>),
}

impl SessionBackend {
    fn memory() -> Self {
        Self::Memory(Arc::new(Mutex::new(HashMap::new())))
    }

    fn status(&self) -> SessionStatus {
        match self {
            Self::Memory(_) => SessionStatus {
                available: true,
                reason: None,
            },
            Self::Os => match keyring::Entry::new(SESSION_SERVICE, "availability-probe") {
                Ok(_) => SessionStatus {
                    available: true,
                    reason: None,
                },
                Err(_) => SessionStatus::unavailable("no keyring backend"),
            },
        }
    }

    fn entry(&self, key: &SessionKey) -> Result<Option<keyring::Entry>, SessionError> {
        match self {
            Self::Memory(_) => Ok(None),
            Self::Os => keyring::Entry::new(SESSION_SERVICE, &key.account())
                .map(Some)
                .map_err(|_| SessionError::KeyringUnavailable),
        }
    }

    fn set(&self, key: &SessionKey, value: &str) -> Result<(), SessionError> {
        match self {
            Self::Memory(map) => {
                map.lock().unwrap().insert(key.account(), value.to_owned());
                Ok(())
            }
            Self::Os => self
                .entry(key)?
                .ok_or(SessionError::KeyringUnavailable)?
                .set_password(value)
                .map_err(|_| SessionError::KeyringUnavailable),
        }
    }

    fn get(&self, key: &SessionKey) -> Result<Option<String>, SessionError> {
        match self {
            Self::Memory(map) => Ok(map.lock().unwrap().get(&key.account()).cloned()),
            Self::Os => {
                let entry = self.entry(key)?.ok_or(SessionError::KeyringUnavailable)?;
                match entry.get_password() {
                    Ok(value) => Ok(Some(value)),
                    Err(_) => Ok(None),
                }
            }
        }
    }

    fn delete(&self, key: &SessionKey) -> Result<(), SessionError> {
        match self {
            Self::Memory(map) => {
                map.lock().unwrap().remove(&key.account());
                Ok(())
            }
            Self::Os => {
                let entry = self.entry(key)?.ok_or(SessionError::KeyringUnavailable)?;
                match entry.delete_credential() {
                    Ok(()) => Ok(()),
                    Err(_) => Err(SessionError::NotFound),
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct SessionStore {
    root: PathBuf,
    backend: SessionBackend,
}

impl SessionStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            backend: SessionBackend::Os,
        }
    }

    pub fn memory(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            backend: SessionBackend::memory(),
        }
    }

    pub fn status(&self) -> SessionStatus {
        self.backend.status()
    }

    pub fn metadata_path(&self, key: &SessionKey) -> PathBuf {
        self.root
            .join("sessions")
            .join("v1")
            .join(format!("{}.json", safe_file_name(&key.aggregator_id)))
    }

    pub fn store(
        &self,
        key: &SessionKey,
        header: &str,
        now: DateTime<Utc>,
    ) -> Result<SessionMetadata, SessionError> {
        let value = parse_cookie_header(header)?;
        if !self.status().available {
            return Err(SessionError::KeyringUnavailable);
        }
        self.backend.set(key, &value)?;
        let metadata = SessionMetadata {
            schema_version: SESSION_SCHEMA,
            aggregator_id: key.aggregator_id.clone(),
            host: key.host.clone(),
            stored_at: now,
            expires_at: now + SESSION_TTL,
        };
        let path = self.metadata_path(key);
        if let Some(parent) = path.parent()
            && fs::create_dir_all(parent).is_err()
        {
            let _ = self.backend.delete(key);
            return Err(SessionError::Io {
                path,
                source: std::io::Error::other("session metadata directory could not be created"),
            });
        }
        if let Err(error) = fs::write(&path, serde_json::to_vec(&metadata).unwrap()) {
            let _ = self.backend.delete(key);
            return Err(SessionError::Io {
                path,
                source: error,
            });
        }
        Ok(metadata)
    }

    pub fn header(
        &self,
        key: &SessionKey,
        now: DateTime<Utc>,
    ) -> Result<Option<String>, SessionError> {
        let Some(metadata) = self.metadata(key)? else {
            return Ok(None);
        };
        if metadata.schema_version != SESSION_SCHEMA
            || metadata.aggregator_id != key.aggregator_id
            || metadata.host != key.host
            || now >= metadata.expires_at
        {
            self.delete(key)?;
            return Ok(None);
        }
        self.backend.get(key)
    }

    pub fn metadata(&self, key: &SessionKey) -> Result<Option<SessionMetadata>, SessionError> {
        let path = self.metadata_path(key);
        let body = match fs::read(&path) {
            Ok(body) => body,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(SessionError::Io { path, source }),
        };
        let metadata = serde_json::from_slice(&body).map_err(|source| SessionError::Json {
            path: path.clone(),
            source,
        })?;
        Ok(Some(metadata))
    }

    pub fn delete(&self, key: &SessionKey) -> Result<(), SessionError> {
        let path = self.metadata_path(key);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(source) => return Err(SessionError::Io { path, source }),
        }
        match self.backend.delete(key) {
            Ok(()) | Err(SessionError::NotFound) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

pub fn parse_cookie_header(header: &str) -> Result<String, SessionError> {
    let bytes = header.as_bytes();
    if bytes.len() > MAX_COOKIE_HEADER_BYTES {
        return Err(SessionError::CookieTooLarge {
            bytes: bytes.len(),
            limit: MAX_COOKIE_HEADER_BYTES,
        });
    }
    let trimmed = header.trim();
    if trimmed.is_empty() {
        return Err(SessionError::MalformedCookie);
    }
    for pair in trimmed.split(';') {
        let pair = pair.trim();
        let Some((name, value)) = pair.split_once('=') else {
            return Err(SessionError::MalformedCookie);
        };
        if !is_token(name) || !is_token(value) {
            return Err(SessionError::MalformedCookie);
        }
    }
    Ok(trimmed.to_owned())
}

pub fn diagnostic(key: &SessionKey, bytes: usize, outcome: &str) -> String {
    format!(
        "session aggregator={} host={} bytes={} result={}",
        key.aggregator_id, key.host, bytes, outcome
    )
}

fn canonical_host(host: &str) -> String {
    let trimmed = host.trim().trim_end_matches('.');
    trimmed.to_ascii_lowercase()
}

fn safe_file_name(id: &str) -> String {
    let safe: String = id
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if safe.is_empty() {
        "unknown".to_owned()
    } else {
        safe
    }
}

fn is_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~:/=@".contains(&byte))
}
