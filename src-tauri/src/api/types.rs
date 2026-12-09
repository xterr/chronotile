//! Lenient DTOs for the OpenCode V2 HTTP API. Only the fields Chronotile
//! reads are declared; unknown fields are ignored, optional fields default,
//! and unknown message types parse as `Message::Other`.

use serde::Deserialize;
use serde_json::Value;

use super::lenient;

/// `service.json` written by a running OpenCode service. Deliberately not
/// `Debug`: it holds the password.
#[derive(Deserialize)]
pub struct Registration {
    pub url: String,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Info {
    #[serde(default)]
    pub version: String,
}

#[derive(Debug, Deserialize)]
pub struct Page<T> {
    pub data: Vec<T>,
    #[serde(default)]
    pub cursor: PageCursor,
}

#[derive(Debug, Default, Deserialize)]
pub struct PageCursor {
    #[serde(default)]
    pub next: Option<String>,
}

/// `{ data: T }` envelope used by single-object and model endpoints.
#[derive(Debug, Deserialize)]
pub struct Envelope<T> {
    pub data: T,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ModelRef {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "providerID", default)]
    pub provider_id: String,
    #[serde(default)]
    pub variant: Option<String>,
}

impl ModelRef {
    /// `provider/model` plus `:variant` when present.
    pub fn label(&self) -> String {
        match self.variant.as_deref().filter(|v| !v.is_empty()) {
            Some(variant) => format!("{}/{}:{variant}", self.provider_id, self.id),
            None => format!("{}/{}", self.provider_id, self.id),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct CacheTokens {
    #[serde(default, deserialize_with = "lenient::int")]
    pub read: i64,
    #[serde(default, deserialize_with = "lenient::int")]
    pub write: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct Tokens {
    #[serde(default, deserialize_with = "lenient::int")]
    pub input: i64,
    #[serde(default, deserialize_with = "lenient::int")]
    pub output: i64,
    #[serde(default, deserialize_with = "lenient::int")]
    pub reasoning: i64,
    #[serde(default)]
    pub cache: CacheTokens,
}

impl Tokens {
    /// Reasoning is reported separately from output, so this never double counts.
    pub const fn total(&self) -> i64 {
        self.input + self.output + self.reasoning + self.cache.read + self.cache.write
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Location {
    #[serde(default)]
    pub directory: String,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct SessionTime {
    #[serde(default, deserialize_with = "lenient::int")]
    pub created: i64,
    #[serde(default, deserialize_with = "lenient::int")]
    pub updated: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SessionInfo {
    pub id: String,
    #[serde(rename = "parentID", default)]
    pub parent_id: Option<String>,
    #[serde(rename = "projectID", default)]
    pub project_id: String,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub model: Option<ModelRef>,
    #[serde(default)]
    pub cost: Option<f64>,
    #[serde(default)]
    pub tokens: Option<Tokens>,
    #[serde(default)]
    pub outcome: Option<String>,
    #[serde(default)]
    pub time: SessionTime,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub location: Option<Location>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProjectIcon {
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Project {
    pub id: String,
    #[serde(default)]
    pub canonical: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub icon: Option<ProjectIcon>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct CostCache {
    #[serde(default)]
    pub read: f64,
    #[serde(default)]
    pub write: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelCost {
    #[serde(default)]
    pub tier: Option<Value>,
    #[serde(default)]
    pub input: f64,
    #[serde(default)]
    pub output: f64,
    #[serde(default)]
    pub cache: CostCache,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct ModelLimit {
    #[serde(default, deserialize_with = "lenient::int")]
    pub context: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    #[serde(rename = "providerID", default)]
    pub provider_id: String,
    #[serde(default)]
    pub cost: Vec<ModelCost>,
    #[serde(default)]
    pub limit: ModelLimit,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StructuredError {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub message: String,
}

/// A pending permission request or form; only its id is read.
#[derive(Debug, Clone, Deserialize)]
pub struct Pending {
    pub id: String,
}

/// One file of `GET /api/session/{id}/diff`; the patch itself is not read.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct FileDiffStat {
    #[serde(default)]
    pub file: String,
    #[serde(default, deserialize_with = "lenient::int")]
    pub additions: i64,
    #[serde(default, deserialize_with = "lenient::int")]
    pub deletions: i64,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct JobTime {
    #[serde(default, deserialize_with = "lenient::int")]
    pub started: i64,
}

/// A background job (`GET /api/experimental/job`): a shell, a subagent, …
#[derive(Debug, Clone, Deserialize)]
pub struct Job {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub id: String,
    #[serde(rename = "sessionID", default)]
    pub session_id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub time: JobTime,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct Created {
    #[serde(default, deserialize_with = "lenient::int")]
    pub created: i64,
}
