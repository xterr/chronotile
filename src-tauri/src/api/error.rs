//! Failures of an OpenCode V2 API call.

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

impl ApiError {
    /// A content-free category for logs.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::Registration(_) => "registration file",
            Self::Unauthorized => "unauthorized",
            Self::Incompatible(_) => "incompatible version",
            Self::NotFound => "not found",
            Self::Status(_) => "http status",
            Self::Http(_) => "http",
        }
    }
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
