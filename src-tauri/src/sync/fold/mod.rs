//! PURE fold of one session's messages into aggregate facts. Nothing
//! content-bearing survives: only ids, dimension names and numbers.

use std::collections::HashSet;

use super::facts::{
    floor_hour, ContextLimits, Metric, SessionFacts, SkillAgg, TurnSpan, Usage, UsageKey,
    COMPACTION_AGENT,
};
use crate::api::message::{Assistant, AssistantContent, Compaction, Idle, Message, User};
use crate::api::types::{ModelRef, StructuredError};

const ERROR_MESSAGE_MAX_CHARS: usize = 200;

fn clip(message: &str) -> String {
    message.chars().take(ERROR_MESSAGE_MAX_CHARS).collect()
}

/// Streams a session's messages (ascending) into facts.
pub struct Folder<'a> {
    is_root: bool,
    limits: &'a ContextLimits,
    facts: SessionFacts,
    /// Skills attached by the last user message; a following `skill`
    /// activation for the same id is the same load and is not re-counted.
    attached: HashSet<String>,
    /// First and last user message (id, time): the turns `GET /diff` spans.
    first_user: Option<(String, i64)>,
    last_user: Option<(String, i64)>,
    /// A finished step reported changed files in its snapshot.
    snapshot_files: bool,
}

impl<'a> Folder<'a> {
    pub fn new(is_root: bool, limits: &'a ContextLimits) -> Self {
        Self {
            is_root,
            limits,
            facts: SessionFacts::default(),
            attached: HashSet::new(),
            first_user: None,
            last_user: None,
            snapshot_files: false,
        }
    }

    pub fn finish(mut self) -> SessionFacts {
        let edited = self
            .facts
            .files
            .values()
            .any(|file| file.edits + file.writes > 0);
        if self.snapshot_files || edited {
            if let (Some((first, _)), Some((last, last_at))) = (self.first_user, self.last_user) {
                self.facts.turns = Some(TurnSpan {
                    first,
                    last,
                    last_at,
                });
            }
        }
        self.facts
    }

    pub fn push(&mut self, message: &Message) {
        match message {
            Message::Assistant(assistant) => self.assistant(assistant),
            Message::User(user) => self.user(user),
            Message::Skill(skill) => {
                let id = if skill.skill.is_empty() {
                    &skill.name
                } else {
                    &skill.skill
                };
                if !self.attached.remove(id) {
                    self.skill(skill.time.created, id, false);
                }
            }
            Message::Compaction(compaction) => self.compaction(compaction),
            Message::Idle(idle) => self.idle(idle),
            Message::Synthetic(_)
            | Message::System(_)
            | Message::Shell(_)
            | Message::AgentSwitched(_)
            | Message::ModelSwitched(_)
            | Message::LocationSwitched(_)
            | Message::Other => {}
        }
    }

    fn event(&mut self, hour: i64, kind: String, count: i64) {
        *self.facts.events.entry((hour, kind)).or_default() += count;
    }

    fn error(&mut self, hour: i64, scope: &'static str, kind: &str, message: &str) {
        let key = (hour, scope, kind.to_string(), clip(message));
        *self.facts.errors.entry(key).or_default() += 1;
    }

    fn hist(&mut self, hour: i64, metric: Metric, key: &str, bucket: i64) {
        *self
            .facts
            .hist
            .entry((hour, metric, key.to_string(), bucket))
            .or_default() += 1;
    }

    /// Adds one message's usage (`first_ts == last_ts`) to its row.
    fn usage(&mut self, key: UsageKey, delta: Usage) {
        let Some(row) = self.facts.usage.get_mut(&key) else {
            self.facts.usage.insert(key, delta);
            return;
        };
        let tokens = delta.tokens;
        row.steps += delta.steps;
        row.cost += delta.cost;
        row.tokens.input += tokens.input;
        row.tokens.output += tokens.output;
        row.tokens.reasoning += tokens.reasoning;
        row.tokens.cache.read += tokens.cache.read;
        row.tokens.cache.write += tokens.cache.write;
        row.first_ts = row.first_ts.min(delta.first_ts);
        row.last_ts = row.last_ts.max(delta.last_ts);
    }

    fn skill(&mut self, ts: i64, id: &str, by_agent: bool) {
        if id.is_empty() {
            return;
        }
        let row = self
            .facts
            .skills
            .entry((floor_hour(ts), id.to_string()))
            .or_insert(SkillAgg {
                first_ts: ts,
                last_ts: ts,
                ..SkillAgg::default()
            });
        if by_agent {
            row.by_agent += 1;
        } else {
            row.by_user += 1;
        }
        row.first_ts = row.first_ts.min(ts);
        row.last_ts = row.last_ts.max(ts);
    }

    fn assistant(&mut self, message: &Assistant) {
        if !message.is_finished() {
            return;
        }
        let created = message.time.created;
        let hour = floor_hour(created);
        let model: &ModelRef = &message.model;
        let tokens = message.tokens.unwrap_or_default();
        let key = UsageKey {
            hour,
            provider: model.provider_id.clone(),
            model: model.id.clone(),
            variant: model.variant.clone().unwrap_or_default(),
            agent: message.agent.clone(),
        };
        let delta = Usage {
            steps: 1,
            cost: message.cost.unwrap_or(0.0),
            tokens,
            first_ts: created,
            last_ts: created,
        };
        self.usage(key, delta);
        self.timings(hour, message, tokens);
        if let Some(err) = &message.error {
            self.error(hour, "message", &err.kind, &err.message);
            self.event(hour, format!("error:{}", err.kind), 1);
        }
        if message
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| !snapshot.files.is_empty())
        {
            self.snapshot_files = true;
        }
        if let Some(retry) = &message.retry {
            self.event(hour, "retry".to_string(), retry.attempt);
        }
        for content in &message.content {
            if let AssistantContent::Tool(call) = content {
                self.tool(hour, created, call);
            }
        }
    }

    fn user(&mut self, user: &User) {
        let ts = user.time.created;
        if !user.id.is_empty() {
            let turn = (user.id.clone(), ts);
            self.first_user.get_or_insert_with(|| turn.clone());
            self.last_user = Some(turn);
        }
        if self.is_root {
            *self.facts.prompts.entry(floor_hour(ts)).or_default() += 1;
        }
        self.attached.clear();
        for skill in &user.skills {
            let id = if skill.id.is_empty() {
                &skill.name
            } else {
                &skill.id
            };
            self.skill(ts, id, false);
            self.attached.insert(id.clone());
        }
    }

    fn compaction(&mut self, compaction: &Compaction) {
        let hour = floor_hour(compaction.time.created);
        let kind = match compaction.status.as_str() {
            "completed" => format!("compaction_{}", compaction.reason),
            "failed" => "compaction_failed".to_string(),
            _ => return,
        };
        self.event(hour, kind, 1);
        if compaction.cost.is_none() && compaction.tokens.is_none() {
            return;
        }
        let model = compaction.model.clone().unwrap_or_default();
        let key = UsageKey {
            hour,
            provider: model.provider_id,
            model: model.id,
            variant: model.variant.unwrap_or_default(),
            agent: COMPACTION_AGENT.to_string(),
        };
        // Compaction is spend, not an assistant step: steps stay 0.
        let delta = Usage {
            steps: 0,
            cost: compaction.cost.unwrap_or(0.0),
            tokens: compaction.tokens.unwrap_or_default(),
            first_ts: compaction.time.created,
            last_ts: compaction.time.created,
        };
        self.usage(key, delta);
    }

    fn idle(&mut self, idle: &Idle) {
        let hour = floor_hour(idle.time.created);
        if !idle.outcome.is_empty() {
            self.event(hour, format!("outcome_{}", idle.outcome), 1);
        }
        if let Some(StructuredError { kind, message }) = &idle.error {
            self.error(hour, "turn", kind, message);
        }
    }
}

mod measure;
#[cfg(test)]
mod measure_tests;
#[cfg(test)]
mod tests;
