//! Transcript view model, proxied from `/api/session/{id}/message`.
//! Rendered from memory only; nothing is cached.

use serde::Serialize;

use crate::api::client::{ApiClient, PAGE_LIMIT};
use crate::api::message::{Assistant, AssistantContent, Message, ToolCall};
use crate::api::types::{ModelRef, StructuredError, Tokens};
use crate::error::AppResult;

const TEXT_MAX_CHARS: usize = 4000;
const NOTICE_MAX_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PartKind {
    Text,
    Reasoning,
    Tool,
    Shell,
    Skill,
    Compaction,
    Notice,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartView {
    pub kind: PartKind,
    pub text: Option<String>,
    pub truncated: bool,
    pub tool: Option<String>,
    pub status: Option<String>,
    pub duration_ms: Option<i64>,
}

impl PartView {
    fn text(kind: PartKind, text: &str) -> Self {
        let (text, truncated) = clip(text, TEXT_MAX_CHARS);
        Self {
            kind,
            text: Some(text),
            truncated,
            tool: None,
            status: None,
            duration_ms: None,
        }
    }

    fn notice(text: &str) -> Self {
        let line = text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("");
        let (text, truncated) = clip(line, NOTICE_MAX_CHARS);
        Self {
            kind: PartKind::Notice,
            text: Some(text),
            truncated,
            tool: None,
            status: None,
            duration_ms: None,
        }
    }

    fn tool(call: &ToolCall) -> Self {
        let error = call
            .state
            .error
            .as_ref()
            .map(|err| clip(&err.message, TEXT_MAX_CHARS));
        Self {
            kind: PartKind::Tool,
            truncated: error.as_ref().is_some_and(|(_, truncated)| *truncated),
            text: error.map(|(text, _)| text),
            tool: Some(call.name.clone()),
            status: Some(call.state.status.clone()),
            duration_ms: call.duration_ms(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageView {
    pub id: String,
    pub kind: String,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub cost: Option<f64>,
    pub tokens: Option<i64>,
    pub error: Option<String>,
    pub time_created: i64,
    pub parts: Vec<PartView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MessagePage {
    pub messages: Vec<MessageView>,
    pub cursor: Option<String>,
}

fn clip(text: &str, max: usize) -> (String, bool) {
    match text.char_indices().nth(max) {
        Some((cut, _)) => (text[..cut].to_string(), true),
        None => (text.to_string(), false),
    }
}

fn error_text(error: Option<&StructuredError>) -> Option<String> {
    error.map(|err| match err.message.is_empty() {
        true => err.kind.clone(),
        false => format!("{}: {}", err.kind, err.message),
    })
}

fn model_label(model: Option<&ModelRef>) -> Option<String> {
    model.filter(|m| !m.id.is_empty()).map(ModelRef::label)
}

fn base(id: &str, kind: &str, time_created: i64, parts: Vec<PartView>) -> MessageView {
    MessageView {
        id: id.to_string(),
        kind: kind.to_string(),
        agent: None,
        model: None,
        cost: None,
        tokens: None,
        error: None,
        time_created,
        parts,
    }
}

fn assistant(message: &Assistant) -> MessageView {
    let parts = message
        .content
        .iter()
        .filter_map(|content| match content {
            AssistantContent::Text(text) => Some(PartView::text(PartKind::Text, &text.text)),
            AssistantContent::Reasoning(text) => {
                Some(PartView::text(PartKind::Reasoning, &text.text))
            }
            AssistantContent::Tool(call) => Some(PartView::tool(call)),
            AssistantContent::Other => None,
        })
        .collect();
    MessageView {
        agent: Some(message.agent.clone()).filter(|a| !a.is_empty()),
        model: model_label(Some(&message.model)),
        cost: message.cost,
        tokens: message.tokens.as_ref().map(Tokens::total),
        error: error_text(message.error.as_ref()),
        ..base(&message.id, "assistant", message.time.created, parts)
    }
}

/// Maps one API message to its view; unknown types are skipped.
pub fn view(message: &Message) -> Option<MessageView> {
    Some(match message {
        Message::Assistant(m) => assistant(m),
        Message::User(m) => {
            let mut parts = Vec::new();
            if !m.text.is_empty() {
                parts.push(PartView::text(PartKind::Text, &m.text));
            }
            parts.extend(m.skills.iter().map(|skill| {
                let name = if skill.name.is_empty() {
                    &skill.id
                } else {
                    &skill.name
                };
                PartView::text(PartKind::Skill, name)
            }));
            base(&m.id, "user", m.time.created, parts)
        }
        Message::Synthetic(m) | Message::System(m) => {
            let kind = if matches!(message, Message::System(_)) {
                "system"
            } else {
                "synthetic"
            };
            let text = m
                .description
                .as_deref()
                .filter(|d| !d.is_empty())
                .unwrap_or(&m.text);
            base(&m.id, kind, m.time.created, vec![PartView::notice(text)])
        }
        Message::Skill(m) => {
            let name = if m.name.is_empty() { &m.skill } else { &m.name };
            base(
                &m.id,
                "skill",
                m.time.created,
                vec![PartView::text(PartKind::Skill, name)],
            )
        }
        Message::Shell(m) => {
            let output = m.output.as_ref().map_or("", |o| o.output.as_str());
            let mut part = PartView::text(PartKind::Shell, &format!("$ {}\n{output}", m.command));
            part.status = Some(m.status.clone());
            part.duration_ms = m.time.completed.map(|done| (done - m.time.created).max(0));
            base(&m.id, "shell", m.time.created, vec![part])
        }
        Message::Compaction(m) => {
            let mut part = PartView::text(PartKind::Compaction, m.summary.as_deref().unwrap_or(""));
            part.status = Some(m.status.clone());
            MessageView {
                model: model_label(m.model.as_ref()),
                cost: m.cost,
                tokens: m.tokens.as_ref().map(Tokens::total),
                error: error_text(m.error.as_ref()),
                ..base(&m.id, "compaction", m.time.created, vec![part])
            }
        }
        Message::Idle(m) => MessageView {
            error: error_text(m.error.as_ref()),
            ..base(
                &m.id,
                "idle",
                m.time.created,
                vec![PartView::notice(&format!("Turn {}", m.outcome))],
            )
        },
        Message::AgentSwitched(m) => {
            let part = PartView::notice(&format!("Switched agent to {}", m.agent));
            base(&m.id, "agent-switched", m.time.created, vec![part])
        }
        Message::ModelSwitched(m) => {
            let label = model_label(m.model.as_ref()).unwrap_or_default();
            let part = PartView::notice(&format!("Switched model to {label}"));
            base(&m.id, "model-switched", m.time.created, vec![part])
        }
        Message::LocationSwitched(m) => {
            let directory = m.location.as_ref().map_or("", |l| l.directory.as_str());
            let part = PartView::notice(&format!("Moved to {directory}"));
            base(&m.id, "location-switched", m.time.created, vec![part])
        }
        Message::Other => return None,
    })
}

/// One page of a transcript, oldest first.
pub async fn messages(
    client: &ApiClient,
    session_id: &str,
    cursor: Option<&str>,
    limit: usize,
) -> AppResult<MessagePage> {
    let limit = limit.clamp(1, PAGE_LIMIT);
    let page = client
        .messages(session_id, cursor.filter(|c| !c.is_empty()), limit)
        .await?;
    // A cursor is returned with every non-empty page; a short page is the last.
    let cursor = page.cursor.next.filter(|_| page.data.len() >= limit);
    Ok(MessagePage {
        messages: page.data.iter().filter_map(view).collect(),
        cursor,
    })
}

#[cfg(test)]
#[path = "transcript_tests.rs"]
mod tests;
