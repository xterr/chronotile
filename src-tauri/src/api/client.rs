//! HTTP client for one OpenCode V2 service: Basic auth, 0.0.0.0 rewrite,
//! timeouts and lenient page decoding.

use std::path::PathBuf;
use std::time::Duration;

use reqwest::{Client, RequestBuilder, Response, StatusCode, Url};
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::message::Message;
use super::types::{Envelope, Info, ModelInfo, Page, Project, Registration, SessionInfo};

/// The list endpoints reject anything larger with HTTP 400.
pub const PAGE_LIMIT: usize = 200;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// The event stream sends a heartbeat every 15 s; silence this long is a dead stream.
const STREAM_READ_TIMEOUT: Duration = Duration::from_secs(60);
const USER: &str = "opencode";

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("the service is not running")]
    Offline,
    #[error("the service registration file could not be read: {0}")]
    Registration(String),
    #[error("the service rejected the password")]
    Unauthorized,
    #[error("OpenCode {0} is not supported; Chronotile requires OpenCode 2.x")]
    Incompatible(String),
    #[error("not found")]
    NotFound,
    #[error("the service answered HTTP {0}")]
    Status(u16),
    #[error("request failed: {0}")]
    Http(String),
}

impl From<reqwest::Error> for ApiError {
    fn from(err: reqwest::Error) -> Self {
        if err.is_connect() || err.is_timeout() {
            Self::Offline
        } else {
            Self::Http(err.to_string())
        }
    }
}

/// Where a service's address and password come from.
#[derive(Clone)]
pub enum Target {
    /// A `service.json` registration file, re-read on every connect because
    /// the port and password change when the service restarts.
    File(PathBuf),
    Remote {
        url: String,
        password: String,
    },
}

/// Shared connection pools: one for requests, one for the long-lived event stream.
#[derive(Clone)]
pub struct Http {
    api: Client,
    stream: Client,
}

impl Http {
    pub fn new() -> Result<Self, ApiError> {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            // Fails only when another thread installed one first, which is fine.
            let _ = rustls::crypto::ring::default_provider().install_default();
        }
        let api = Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()?;
        let stream = Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(STREAM_READ_TIMEOUT)
            .build()?;
        Ok(Self { api, stream })
    }
}

/// Parses a service URL as a base for `api/...` paths. A wildcard bind
/// address is not connectable, so it is rewritten to loopback.
pub fn base_url(raw: &str) -> Result<Url, ApiError> {
    let mut url = Url::parse(raw.trim()).map_err(|err| ApiError::Registration(err.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(ApiError::Registration(format!(
            "unsupported scheme {}",
            url.scheme()
        )));
    }
    let loopback = match url.host_str() {
        Some("0.0.0.0") => Some("127.0.0.1"),
        Some("[::]") => Some("[::1]"),
        _ => None,
    };
    if let Some(host) = loopback {
        url.set_host(Some(host))
            .map_err(|err| ApiError::Registration(err.to_string()))?;
    }
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

/// Optional filters for `GET /api/session`.
#[derive(Debug, Default, Clone)]
pub struct SessionQuery<'a> {
    pub cursor: Option<&'a str>,
    pub limit: usize,
    pub roots_only: bool,
    pub parent_id: Option<&'a str>,
    pub project: Option<&'a str>,
    pub search: Option<&'a str>,
}

/// A connected service. Deliberately not `Debug`: it holds the password.
pub struct ApiClient {
    http: Http,
    base: Url,
    password: Option<String>,
}

impl ApiClient {
    pub fn connect(http: &Http, target: &Target) -> Result<Self, ApiError> {
        let (url, password) = match target {
            Target::File(path) => {
                let raw = std::fs::read_to_string(path).map_err(|err| match err.kind() {
                    std::io::ErrorKind::NotFound => ApiError::Offline,
                    _ => ApiError::Registration(err.to_string()),
                })?;
                let reg: Registration = serde_json::from_str(&raw)
                    .map_err(|err| ApiError::Registration(err.to_string()))?;
                (reg.url, reg.password)
            }
            Target::Remote { url, password } => (url.clone(), Some(password.clone())),
        };
        Ok(Self {
            http: http.clone(),
            base: base_url(&url)?,
            password,
        })
    }

    fn url(&self, segments: &[&str]) -> Url {
        let mut url = self.base.clone();
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty().extend(segments);
        }
        url
    }

    fn authed(&self, request: RequestBuilder) -> RequestBuilder {
        match &self.password {
            Some(password) => request.basic_auth(USER, Some(password)),
            None => request,
        }
    }

    async fn send(&self, request: RequestBuilder) -> Result<Response, ApiError> {
        let response = self.authed(request).send().await?;
        match response.status() {
            status if status.is_success() => Ok(response),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(ApiError::Unauthorized),
            StatusCode::NOT_FOUND => Err(ApiError::NotFound),
            status => Err(ApiError::Status(status.as_u16())),
        }
    }

    async fn get<T: DeserializeOwned>(&self, url: Url) -> Result<T, ApiError> {
        let response = self.send(self.http.api.get(url)).await?;
        Ok(response.json::<T>().await?)
    }

    /// Health check: `GET /api/info` within 2 s, requiring a 2.x version.
    pub async fn info(&self) -> Result<String, ApiError> {
        let request = self
            .http
            .api
            .get(self.url(&["api", "info"]))
            .timeout(HEALTH_TIMEOUT);
        let info: Info = self.send(request).await?.json().await?;
        if info.version.starts_with("2.") {
            Ok(info.version)
        } else {
            Err(ApiError::Incompatible(info.version))
        }
    }

    pub async fn projects(&self) -> Result<Vec<Project>, ApiError> {
        let mut url = self.url(&["api", "project"]);
        url.query_pairs_mut().append_pair("archived", "true");
        let items: Vec<Value> = self.get(url).await?;
        Ok(parse_items(items))
    }

    /// The live API wraps the model list as `{data, location}`.
    pub async fn models(&self) -> Result<Vec<ModelInfo>, ApiError> {
        let body: Envelope<Vec<Value>> = self.get(self.url(&["api", "model"])).await?;
        Ok(parse_items(body.data))
    }

    /// One page of sessions, newest `time.updated` first.
    pub async fn sessions(&self, query: &SessionQuery<'_>) -> Result<Page<SessionInfo>, ApiError> {
        let mut url = self.url(&["api", "session"]);
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("limit", &query.limit.clamp(1, PAGE_LIMIT).to_string());
            // A cursor carries its page's filters and order.
            if let Some(cursor) = query.cursor {
                pairs.append_pair("cursor", cursor);
            } else {
                pairs.append_pair("order", "desc");
                if let Some(parent) = query.parent_id {
                    pairs.append_pair("parentID", parent);
                } else if query.roots_only {
                    pairs.append_pair("parentID", "null");
                }
                if let Some(project) = query.project {
                    pairs.append_pair("project", project);
                }
                if let Some(search) = query.search {
                    pairs.append_pair("search", search);
                }
            }
        }
        let page: Page<Value> = self.get(url).await?;
        Ok(Page {
            data: parse_items(page.data),
            cursor: page.cursor,
        })
    }

    /// The live API wraps a single session as `{data: Session.Info}`.
    pub async fn session(&self, id: &str) -> Result<Option<SessionInfo>, ApiError> {
        match self
            .get::<Envelope<SessionInfo>>(self.url(&["api", "session", id]))
            .await
        {
            Ok(body) => Ok(Some(body.data)),
            Err(ApiError::NotFound) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// One page of a session's messages in ascending order.
    pub async fn messages(
        &self,
        session_id: &str,
        cursor: Option<&str>,
        limit: usize,
    ) -> Result<Page<Message>, ApiError> {
        let mut url = self.url(&["api", "session", session_id, "message"]);
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("limit", &limit.clamp(1, PAGE_LIMIT).to_string());
            // The API rejects `order` combined with a cursor.
            match cursor {
                Some(cursor) => pairs.append_pair("cursor", cursor),
                None => pairs.append_pair("order", "asc"),
            };
        }
        let page: Page<Value> = self.get(url).await?;
        Ok(Page {
            data: page.data.into_iter().map(Message::parse).collect(),
            cursor: page.cursor,
        })
    }

    /// Opens `GET /api/event` (server-sent events).
    pub async fn events(&self) -> Result<Response, ApiError> {
        let request = self
            .http
            .stream
            .get(self.url(&["api", "event"]))
            .header(reqwest::header::ACCEPT, "text/event-stream");
        self.send(request).await
    }
}

/// Decodes list items one by one so a single odd item cannot fail the list.
fn parse_items<T: DeserializeOwned>(items: Vec<Value>) -> Vec<T> {
    items
        .into_iter()
        .filter_map(|item| match serde_json::from_value(item) {
            Ok(parsed) => Some(parsed),
            Err(err) => {
                // The category only: serde messages can quote field values.
                log::warn!(
                    "skipping an item that does not parse ({:?})",
                    err.classify()
                );
                None
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;
