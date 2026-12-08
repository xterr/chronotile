use crate::api::client::ApiError;

/// Every failure a command can report. The webview only ever sees the
/// `Display` text, so variants carry no secrets (never a password or a URL
/// with credentials).
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("cache database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error("unknown service: {0}")]
    UnknownService(String),
    #[error("{0}")]
    Invalid(String),
    #[error("background task failed: {0}")]
    Task(String),
    #[error("window error: {0}")]
    Window(#[from] tauri::Error),
}

impl serde::Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl AppError {
    /// A content-free category for logs (the `Display` text can quote input).
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Db(_) => "cache database",
            Self::Io(_) => "file",
            Self::Json(_) => "json",
            Self::Api(err) => err.kind(),
            Self::UnknownService(_) => "unknown service",
            Self::Invalid(_) => "invalid input",
            Self::Task(_) => "background task",
            Self::Window(_) => "window",
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;

/// Runs blocking work (SQLite, file IO) off the async runtime.
pub async fn blocking<T, F>(work: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> AppResult<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|err| AppError::Task(err.to_string()))?
}
