//! `GET /api/event` subscriber: a minimal server-sent-events parser and the
//! mapping from event types to cache actions. Payloads are parsed leniently
//! (only `type`, `created`, `data.sessionID` and a finished step's
//! `data.tokens`); everything else is dropped unread.

use futures_util::StreamExt;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::client::{ApiClient, ApiError};
use super::lenient;
use super::types::Tokens;

/// What a live event means for the cache.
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
    /// The session is gone; drop its rows.
    Deleted(String),
    Ignored,
}

const STEP_ENDED: &str = "session.step.ended";

const DIRTY_TYPES: [&str; 9] = [
    "session.step.failed",
    "session.compaction.ended",
    "session.compaction.failed",
    "session.execution.succeeded",
    "session.execution.failed",
    "session.execution.interrupted",
    "session.revert.committed",
    "session.created",
    "session.skill.activated",
];

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default, deserialize_with = "created")]
    created: Option<i64>,
    #[serde(default)]
    data: Option<EventData>,
}

#[derive(Deserialize)]
struct EventData {
    #[serde(rename = "sessionID", default)]
    session_id: Option<String>,
    #[serde(default, deserialize_with = "tokens")]
    tokens: Tokens,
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
    let (session, tokens) = event.data.map_or((None, Tokens::default()), |data| {
        (data.session_id, data.tokens)
    });
    match (event.kind.as_str(), session) {
        ("server.connected", _) => LiveEvent::Connected,
        ("session.deleted", Some(id)) => LiveEvent::Deleted(id),
        (STEP_ENDED, Some(session)) => LiveEvent::Step {
            session,
            generated: u64::try_from(tokens.output.saturating_add(tokens.reasoning)).unwrap_or(0),
            at: event.created.unwrap_or(now),
        },
        (kind, Some(id)) if DIRTY_TYPES.contains(&kind) => LiveEvent::Dirty(id),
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
