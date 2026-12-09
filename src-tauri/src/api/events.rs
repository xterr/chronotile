//! `GET /api/event` subscriber: a minimal server-sent-events parser and the
//! mapping from event types to cache and tray actions. Payloads are parsed
//! leniently and only for ids, times, token counts and statuses: permission
//! and question text, tool input and the rest are dropped unread.

use futures_util::StreamExt;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::client::{ApiClient, ApiError};
use super::lenient;
use super::types::Tokens;

/// What the session is waiting on the user for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AskKind {
    Permission,
    /// A form: OpenCode's question tool.
    Question,
}

impl AskKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Question => "question",
        }
    }
}

/// What a live event means for the cache and the tray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveEvent {
    /// First event of every stream: catch up on anything missed.
    Connected,
    /// The session changed; re-sync it.
    Dirty(String),
    /// A step finished: the session changed (re-sync it, as for `Dirty`)
    /// and the model generated `generated` output + reasoning tokens at `at` (unix ms).
    Step {
        session: String,
        generated: u64,
        at: i64,
    },
    /// The session's run ended (or it went idle): re-sync it, and nothing of
    /// it waits on the user any more.
    Ended(String),
    /// The session is gone; drop its rows.
    Deleted(String),
    /// The session asked the user (request `id`) at `at`.
    Asked {
        session: String,
        id: String,
        kind: AskKind,
        at: i64,
    },
    /// The user answered request `id` at `at`; `outcome` is the permission
    /// reply (`once`/`always`/`reject`) or `answered`/`cancelled` for a form.
    Answered {
        session: String,
        id: String,
        kind: AskKind,
        outcome: String,
        at: i64,
    },
    /// The session is retrying a failed provider call (`Some(attempt)`) or
    /// stopped retrying (`None`).
    Retry {
        session: String,
        attempt: Option<i64>,
    },
    /// A background shell started or stopped.
    Jobs,
    Ignored,
}

const STEP_ENDED: &str = "session.step.ended";

const DIRTY_TYPES: [&str; 6] = [
    "session.step.failed",
    "session.compaction.ended",
    "session.compaction.failed",
    "session.revert.committed",
    "session.created",
    "session.skill.activated",
];

const ENDED_TYPES: [&str; 4] = [
    "session.execution.succeeded",
    "session.execution.failed",
    "session.execution.interrupted",
    "session.idle",
];

const SHELL_TYPES: [&str; 3] = ["shell.created", "shell.exited", "shell.deleted"];

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default, deserialize_with = "created")]
    created: Option<i64>,
    #[serde(default)]
    data: Option<EventData>,
}

/// The fields of interest. The polymorphic ones stay raw `Value`s so an
/// unexpected shape in one of them cannot drop the event.
#[derive(Deserialize)]
struct EventData {
    #[serde(rename = "sessionID", default)]
    session_id: Option<String>,
    #[serde(default, deserialize_with = "tokens")]
    tokens: Tokens,
    #[serde(default)]
    id: Value,
    #[serde(rename = "requestID", default)]
    request_id: Value,
    #[serde(default)]
    reply: Value,
    #[serde(default)]
    form: Value,
    #[serde(default)]
    status: Value,
}

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

// A malformed `created` or `tokens` must not drop the event: it still marks
// its session dirty.
fn created<'de, D: Deserializer<'de>>(de: D) -> Result<Option<i64>, D::Error> {
    Ok(lenient::opt_int(Value::deserialize(de)?).unwrap_or(None))
}

fn tokens<'de, D: Deserializer<'de>>(de: D) -> Result<Tokens, D::Error> {
    Ok(Tokens::deserialize(Value::deserialize(de)?).unwrap_or_default())
}

/// Classifies one payload; `now` (unix ms) stands in for a missing `created`.
pub fn classify(payload: &str, now: i64) -> LiveEvent {
    let Ok(event) = serde_json::from_str::<Envelope>(payload) else {
        return LiveEvent::Ignored;
    };
    let at = event.created.unwrap_or(now);
    let kind = event.kind.as_str();
    match kind {
        "server.connected" => return LiveEvent::Connected,
        kind if SHELL_TYPES.contains(&kind) => return LiveEvent::Jobs,
        _ => {}
    }
    let Some(data) = event.data else {
        return LiveEvent::Ignored;
    };
    // `form.created` nests its form, session id included.
    if kind == "form.created" {
        return match (text(&data.form["sessionID"]), text(&data.form["id"])) {
            (Some(session), Some(id)) => LiveEvent::Asked {
                session,
                id,
                kind: AskKind::Question,
                at,
            },
            _ => LiveEvent::Ignored,
        };
    }
    let Some(session) = data.session_id else {
        return LiveEvent::Ignored;
    };
    match kind {
        "session.deleted" => LiveEvent::Deleted(session),
        STEP_ENDED => LiveEvent::Step {
            session,
            generated: u64::try_from(data.tokens.output.saturating_add(data.tokens.reasoning))
                .unwrap_or(0),
            at,
        },
        "permission.asked" => text(&data.id).map_or(LiveEvent::Ignored, |id| LiveEvent::Asked {
            session,
            id,
            kind: AskKind::Permission,
            at,
        }),
        "permission.replied" => match (text(&data.request_id), text(&data.reply)) {
            (Some(id), Some(outcome)) => LiveEvent::Answered {
                session,
                id,
                kind: AskKind::Permission,
                outcome,
                at,
            },
            _ => LiveEvent::Ignored,
        },
        "form.replied" | "form.cancelled" => {
            text(&data.id).map_or(LiveEvent::Ignored, |id| LiveEvent::Answered {
                session,
                id,
                kind: AskKind::Question,
                outcome: if kind == "form.replied" {
                    "answered"
                } else {
                    "cancelled"
                }
                .to_string(),
                at,
            })
        }
        "session.status" => LiveEvent::Retry {
            session,
            attempt: (data.status["type"] == "retry")
                .then(|| {
                    lenient::opt_int(data.status["attempt"].clone())
                        .ok()
                        .flatten()
                })
                .map(|attempt| attempt.unwrap_or(1)),
        },
        kind if ENDED_TYPES.contains(&kind) => LiveEvent::Ended(session),
        kind if DIRTY_TYPES.contains(&kind) => LiveEvent::Dirty(session),
        _ => LiveEvent::Ignored,
    }
}

/// Incremental SSE framing: feed raw chunks, get back complete `data` payloads.
#[derive(Default)]
pub struct SseParser {
    line: Vec<u8>,
    data: String,
}

impl SseParser {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        let mut events = Vec::new();
        for &byte in chunk {
            if byte != b'\n' {
                self.line.push(byte);
                continue;
            }
            let line = String::from_utf8_lossy(&self.line).into_owned();
            self.line.clear();
            let line = line.strip_suffix('\r').unwrap_or(&line);
            if line.is_empty() {
                if !self.data.is_empty() {
                    events.push(std::mem::take(&mut self.data));
                }
            } else if let Some(value) = line.strip_prefix("data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(value.strip_prefix(' ').unwrap_or(value));
            }
            // Comments (`: heartbeat`), `event:`, `id:` and `retry:` lines carry nothing we use.
        }
        events
    }
}

/// Reads the event stream until it ends or fails, calling `on_event` for
/// every event that matters. Returns `Ok` when the server closed the stream.
pub async fn listen<F: FnMut(LiveEvent)>(
    client: &ApiClient,
    mut on_event: F,
) -> Result<(), ApiError> {
    let response = client.events().await?;
    let mut body = response.bytes_stream();
    let mut parser = SseParser::default();
    while let Some(chunk) = body.next().await {
        for payload in parser.push(&chunk?) {
            match classify(&payload, chrono::Utc::now().timestamp_millis()) {
                LiveEvent::Ignored => {}
                event => on_event(event),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_reassembles_events_split_across_chunks() {
        let mut parser = SseParser::default();
        assert!(parser.push(b"data: {\"type\":\"a\"").is_empty());
        let events = parser.push(b"}\n\n: heartbeat\n\ndata: {\"type\":\"b\"}\r\n\r\n");
        assert_eq!(events, vec![r#"{"type":"a"}"#, r#"{"type":"b"}"#]);
    }

    const NOW: i64 = 1_700_000_999_000;

    #[test]
    fn step_end_reports_its_session_and_generated_tokens() {
        // Given a step-ended event with token usage and a creation time
        let payload = r#"{"type":"session.step.ended","created":1700000000123,
            "data":{"sessionID":"ses_1","cost":1,"tokens":{"input":5,"output":7,"reasoning":3,
            "cache":{"read":11,"write":13}}}}"#;
        // When it is classified
        let event = classify(payload, NOW);
        // Then only output and reasoning count as generated, at the event time
        assert_eq!(
            event,
            LiveEvent::Step {
                session: "ses_1".into(),
                generated: 10,
                at: 1_700_000_000_123
            }
        );
    }

    #[test]
    fn step_end_without_usage_or_time_counts_nothing_now() {
        let event = classify(
            r#"{"type":"session.step.ended","data":{"sessionID":"ses_1","cost":1}}"#,
            NOW,
        );
        assert_eq!(
            event,
            LiveEvent::Step {
                session: "ses_1".into(),
                generated: 0,
                at: NOW
            }
        );
    }

    #[test]
    fn step_end_with_malformed_usage_still_reports_its_session() {
        let event = classify(
            r#"{"type":"session.step.ended","created":"soon","data":{"sessionID":"ses_1","tokens":"many"}}"#,
            NOW,
        );
        assert_eq!(
            event,
            LiveEvent::Step {
                session: "ses_1".into(),
                generated: 0,
                at: NOW
            }
        );
    }

    #[test]
    fn other_session_changes_only_mark_dirty() {
        let event = classify(
            r#"{"type":"session.step.failed","created":1,"data":{"sessionID":"ses_1"}}"#,
            NOW,
        );
        assert_eq!(event, LiveEvent::Dirty("ses_1".into()));
    }

    #[test]
    fn deletion_and_connection_are_recognised() {
        assert_eq!(
            classify(
                r#"{"type":"session.deleted","data":{"sessionID":"ses_2"}}"#,
                NOW
            ),
            LiveEvent::Deleted("ses_2".into())
        );
        assert_eq!(
            classify(r#"{"type":"server.connected","data":{"stream":"x"}}"#, NOW),
            LiveEvent::Connected
        );
    }

    #[test]
    fn permission_requests_and_replies_carry_ids_but_no_content() {
        let asked = classify(
            r#"{"type":"permission.asked","created":5,"data":{"id":"per_1","sessionID":"ses_1",
                "action":"bash","resources":["rm -rf /"],"message":"secret"}}"#,
            NOW,
        );
        assert_eq!(
            asked,
            LiveEvent::Asked {
                session: "ses_1".into(),
                id: "per_1".into(),
                kind: AskKind::Permission,
                at: 5
            }
        );
        let replied = classify(
            r#"{"type":"permission.replied","created":9,"data":{"sessionID":"ses_1","requestID":"per_1","reply":"reject"}}"#,
            NOW,
        );
        assert_eq!(
            replied,
            LiveEvent::Answered {
                session: "ses_1".into(),
                id: "per_1".into(),
                kind: AskKind::Permission,
                outcome: "reject".into(),
                at: 9
            }
        );
    }

    #[test]
    fn forms_are_questions_whose_session_is_nested_on_creation() {
        let created = classify(
            r#"{"type":"form.created","created":5,"data":{"form":{"id":"frm_1","sessionID":"ses_1","title":"Pick","fields":[]}}}"#,
            NOW,
        );
        assert_eq!(
            created,
            LiveEvent::Asked {
                session: "ses_1".into(),
                id: "frm_1".into(),
                kind: AskKind::Question,
                at: 5
            }
        );
        let cancelled = classify(
            r#"{"type":"form.cancelled","data":{"id":"frm_1","sessionID":"ses_1"}}"#,
            NOW,
        );
        assert_eq!(
            cancelled,
            LiveEvent::Answered {
                session: "ses_1".into(),
                id: "frm_1".into(),
                kind: AskKind::Question,
                outcome: "cancelled".into(),
                at: NOW
            }
        );
    }

    #[test]
    fn status_reports_retries_and_their_end() {
        let retry = classify(
            r#"{"type":"session.status","data":{"sessionID":"ses_1","status":{"type":"retry","attempt":3,"message":"overloaded","next":1}}}"#,
            NOW,
        );
        assert_eq!(
            retry,
            LiveEvent::Retry {
                session: "ses_1".into(),
                attempt: Some(3)
            }
        );
        let busy = classify(
            r#"{"type":"session.status","data":{"sessionID":"ses_1","status":{"type":"busy"}}}"#,
            NOW,
        );
        assert_eq!(
            busy,
            LiveEvent::Retry {
                session: "ses_1".into(),
                attempt: None
            }
        );
    }

    #[test]
    fn run_ends_and_shell_changes_are_recognised() {
        assert_eq!(
            classify(
                r#"{"type":"session.execution.interrupted","data":{"sessionID":"ses_1"}}"#,
                NOW
            ),
            LiveEvent::Ended("ses_1".into())
        );
        // `shell.exited` carries a string `status`; it must not break parsing.
        assert_eq!(
            classify(
                r#"{"type":"shell.exited","data":{"id":"sh_1","status":"exited","exit":0}}"#,
                NOW
            ),
            LiveEvent::Jobs
        );
    }

    #[test]
    fn deltas_and_garbage_are_ignored() {
        assert_eq!(
            classify(
                r#"{"type":"session.text.delta","data":{"sessionID":"ses_1"}}"#,
                NOW
            ),
            LiveEvent::Ignored
        );
        assert_eq!(classify("not json", NOW), LiveEvent::Ignored);
    }
}
