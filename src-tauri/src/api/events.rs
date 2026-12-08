//! `GET /api/event` subscriber: a minimal server-sent-events parser and the
//! mapping from event types to cache actions. Payloads are parsed leniently
//! (only `type` and `data.sessionID`); everything else is dropped unread.

use futures_util::StreamExt;
use serde::Deserialize;

use super::client::{ApiClient, ApiError};

/// What a live event means for the cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveEvent {
    /// First event of every stream: catch up on anything missed.
    Connected,
    /// The session changed; re-sync it.
    Dirty(String),
    /// The session is gone; drop its rows.
    Deleted(String),
    Ignored,
}

const DIRTY_TYPES: [&str; 10] = [
    "session.step.ended",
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
    #[serde(default)]
    data: Option<EventData>,
}

#[derive(Deserialize)]
struct EventData {
    #[serde(rename = "sessionID", default)]
    session_id: Option<String>,
}

pub fn classify(payload: &str) -> LiveEvent {
    let Ok(event) = serde_json::from_str::<Envelope>(payload) else {
        return LiveEvent::Ignored;
    };
    let session = event.data.and_then(|data| data.session_id);
    match (event.kind.as_str(), session) {
        ("server.connected", _) => LiveEvent::Connected,
        ("session.deleted", Some(id)) => LiveEvent::Deleted(id),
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
            match classify(&payload) {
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

    #[test]
    fn step_end_marks_its_session_dirty() {
        let event =
            classify(r#"{"type":"session.step.ended","data":{"sessionID":"ses_1","cost":1}}"#);
        assert_eq!(event, LiveEvent::Dirty("ses_1".into()));
    }

    #[test]
    fn deletion_and_connection_are_recognised() {
        assert_eq!(
            classify(r#"{"type":"session.deleted","data":{"sessionID":"ses_2"}}"#),
            LiveEvent::Deleted("ses_2".into())
        );
        assert_eq!(
            classify(r#"{"type":"server.connected","data":{"stream":"x"}}"#),
            LiveEvent::Connected
        );
    }

    #[test]
    fn deltas_and_garbage_are_ignored() {
        assert_eq!(
            classify(r#"{"type":"session.text.delta","data":{"sessionID":"ses_1"}}"#),
            LiveEvent::Ignored
        );
        assert_eq!(classify("not json"), LiveEvent::Ignored);
    }
}
