//! Aggregate facts of one session, as folded from its messages and stored
//! in the cache's fact tables.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use crate::api::types::Tokens;

pub const HOUR_MS: i64 = 3_600_000;
/// Agent recorded for compaction usage, so reads can tell it apart.
pub const COMPACTION_AGENT: &str = "(compaction)";

pub const fn floor_hour(ts: i64) -> i64 {
    ts.div_euclid(HOUR_MS) * HOUR_MS
}

/// Context window per `(provider, model)`.
pub type ContextLimits = HashMap<(String, String), i64>;

/// Histogram metrics. `Tps`/`Ttft` are keyed by `variant_key`, the agent
/// variants by agent id, `ToolMs` by tool and `CtxFill` by `provider/model`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Metric {
    Tps,
    Ttft,
    AgentTps,
    AgentTtft,
    ToolMs,
    CtxFill,
}

impl Metric {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tps => "tps",
            Self::Ttft => "ttft",
            Self::AgentTps => "agent_tps",
            Self::AgentTtft => "agent_ttft",
            Self::ToolMs => "tool_ms",
            Self::CtxFill => "ctx_fill",
        }
    }
}

/// Histogram key of one model variant (`""` when it has none). A JSON array,
/// so ids that contain separators cannot collide; a model's percentile merges
/// the histograms of its variants.
pub fn variant_key(provider: &str, model: &str, variant: &str) -> String {
    serde_json::json!([provider, model, variant]).to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UsageKey {
    pub hour: i64,
    pub provider: String,
    pub model: String,
    /// `""` when absent, so it can be part of the primary key.
    pub variant: String,
    pub agent: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Usage {
    pub steps: i64,
    pub cost: f64,
    pub tokens: Tokens,
    pub first_ts: i64,
    pub last_ts: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToolAgg {
    pub calls: i64,
    pub succeeded: i64,
    pub failed: i64,
    pub unfinished: i64,
    pub total_ms: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SkillAgg {
    pub by_agent: i64,
    pub by_user: i64,
    pub first_ts: i64,
    pub last_ts: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FileAgg {
    pub reads: i64,
    pub edits: i64,
    pub writes: i64,
}

/// `(hour, scope, type, message)`.
pub type ErrorKey = (i64, &'static str, String, String);
/// `(hour, metric, key, bucket)`.
pub type HistKey = (i64, Metric, String, i64);

/// The user turns of a session that changed files: the range `GET /diff`
/// compares. Message ids only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnSpan {
    pub first: String,
    pub last: String,
    /// When the last turn was prompted (unix ms).
    pub last_at: i64,
}

/// Net lines changed over a session's turns, from its first snapshot to its
/// last: path -> (additions, deletions).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Churn {
    pub hour: i64,
    pub files: BTreeMap<String, (i64, i64)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionFacts {
    /// Set when the session changed files; filled in as `churn` by the sync.
    pub turns: Option<TurnSpan>,
    pub churn: Option<Churn>,
    pub usage: BTreeMap<UsageKey, Usage>,
    pub prompts: BTreeMap<i64, i64>,
    pub tools: BTreeMap<(i64, String), ToolAgg>,
    pub skills: BTreeMap<(i64, String), SkillAgg>,
    pub files: BTreeMap<(String, i64), FileAgg>,
    pub events: BTreeMap<(i64, String), i64>,
    pub errors: BTreeMap<ErrorKey, i64>,
    /// `(hour, tool, input_hash)` -> identical calls.
    pub repeats: BTreeMap<(i64, String, i64), i64>,
    pub hist: BTreeMap<HistKey, i64>,
}

/// FNV-1a 64 over the compact JSON of a tool input. `serde_json::Map` sorts
/// keys (no `preserve_order`), so equal inputs always hash equal. Stored as
/// the bit-identical `i64` because SQLite integers are signed.
pub fn input_hash(input: &Value) -> i64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;
    let hash = input.to_string().bytes().fold(OFFSET, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(PRIME)
    });
    i64::from_ne_bytes(hash.to_ne_bytes())
}
