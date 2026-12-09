//! Session message DTOs (`GET /api/session/{id}/message`).

use serde::Deserialize;
use serde_json::Value;

use super::lenient;
use super::types::{Created, Location, ModelRef, StructuredError, Tokens};

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Message {
    Assistant(Assistant),
    User(User),
    Synthetic(Notice),
    System(Notice),
    Skill(SkillMessage),
    Shell(Shell),
    Compaction(Compaction),
    Idle(Idle),
    AgentSwitched(AgentSwitched),
    ModelSwitched(ModelSwitched),
    LocationSwitched(LocationSwitched),
    #[serde(other)]
    Other,
}

impl Message {
    /// Parses one page item. A message that does not match its declared
    /// shape is skipped as `Other` rather than failing the whole page.
    pub fn parse(value: Value) -> Self {
        serde_json::from_value(value).unwrap_or_else(|err| {
            // The category only: serde messages can quote message content.
            log::warn!(
                "skipping a message that does not parse ({:?})",
                err.classify()
            );
            Self::Other
        })
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct AssistantTime {
    #[serde(default, deserialize_with = "lenient::int")]
    pub created: i64,
    #[serde(rename = "firstToken", default, deserialize_with = "lenient::opt_int")]
    pub first_token: Option<i64>,
    #[serde(default, deserialize_with = "lenient::opt_int")]
    pub completed: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Retry {
    #[serde(default, deserialize_with = "lenient::int")]
    pub attempt: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Assistant {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub time: AssistantTime,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub model: ModelRef,
    #[serde(default)]
    pub content: Vec<AssistantContent>,
    #[serde(default)]
    pub finish: Option<String>,
    #[serde(default)]
    pub cost: Option<f64>,
    #[serde(default)]
    pub tokens: Option<Tokens>,
    #[serde(default)]
    pub error: Option<StructuredError>,
    #[serde(default)]
    pub retry: Option<Retry>,
    #[serde(default)]
    pub snapshot: Option<Snapshot>,
}

/// The files a step changed; only their number is read.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Snapshot {
    #[serde(default)]
    pub files: Vec<serde::de::IgnoredAny>,
}

impl Assistant {
    /// Completed or failed. In-flight messages are not folded; the session is
    /// re-synced once it updates again.
    pub const fn is_finished(&self) -> bool {
        self.time.completed.is_some() || self.error.is_some()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AssistantContent {
    Text(TextContent),
    Reasoning(TextContent),
    Tool(ToolCall),
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TextContent {
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct ToolTime {
    #[serde(default, deserialize_with = "lenient::int")]
    pub created: i64,
    #[serde(default, deserialize_with = "lenient::opt_int")]
    pub ran: Option<i64>,
    #[serde(default, deserialize_with = "lenient::opt_int")]
    pub completed: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    Completed,
    Error,
    /// `streaming`, `running`, or anything newer than this build.
    Unfinished,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ToolState {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub input: Value,
    #[serde(default)]
    pub error: Option<StructuredError>,
}

impl ToolState {
    pub fn status(&self) -> ToolStatus {
        match self.status.as_str() {
            "completed" => ToolStatus::Completed,
            "error" => ToolStatus::Error,
            _ => ToolStatus::Unfinished,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ToolCall {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub state: ToolState,
    #[serde(default)]
    pub time: ToolTime,
}

impl ToolCall {
    /// `time.completed - (time.ran ?? time.created)`, matching the stats endpoint.
    pub fn duration_ms(&self) -> Option<i64> {
        let start = self.time.ran.unwrap_or(self.time.created);
        self.time.completed.map(|end| (end - start).max(0))
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct SkillAttachment {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct User {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub time: Created,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub skills: Vec<SkillAttachment>,
}

/// `synthetic` and `system` messages.
#[derive(Debug, Clone, Deserialize)]
pub struct Notice {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub time: Created,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SkillMessage {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub time: Created,
    #[serde(default)]
    pub skill: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ShellOutput {
    #[serde(default)]
    pub output: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Shell {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub time: ToolTime,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub output: Option<ShellOutput>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Compaction {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub time: Created,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub model: Option<ModelRef>,
    #[serde(default)]
    pub cost: Option<f64>,
    #[serde(default)]
    pub tokens: Option<Tokens>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub error: Option<StructuredError>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Idle {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub time: Created,
    #[serde(default)]
    pub outcome: String,
    #[serde(default)]
    pub error: Option<StructuredError>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AgentSwitched {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub time: Created,
    #[serde(default)]
    pub agent: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelSwitched {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub time: Created,
    #[serde(default)]
    pub model: Option<ModelRef>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LocationSwitched {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub time: Created,
    #[serde(default)]
    pub location: Option<Location>,
}

#[cfg(test)]
#[path = "message_tests.rs"]
mod tests;
