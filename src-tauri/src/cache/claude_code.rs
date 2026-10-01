//! Claude Code ingest.
//!
//! Claude Code keeps no database: every session is an append-only JSONL file
//! under `<root>/<project>/<session>.jsonl`, with each subagent in its own file
//! under `<session>/subagents/`. This adapter reads those files incrementally
//! and folds them into the same fact tables the opencode ingest fills, so every
//! dashboard query works on both without knowing which tool produced the row.
//!
//! Three properties of the format shape the code:
//!
//! - One API response is written as one line per content block, each repeating
//!   the response's usage, and a resumed session copies earlier responses into
//!   its new file. Usage is therefore keyed by response (`message.id` plus
//!   `requestId`) and a re-seen response only contributes its difference.
//! - A tool's result arrives in a later line, possibly in a later refresh, so
//!   calls are remembered by id until their result shows up.
//! - Claude Code deletes transcripts after `cleanupPeriodDays`. A file that
//!   disappears is retention, not a deletion to mirror: its facts stay.
//!
//! Every counted thing is remembered by a stable id, which makes re-reading a
//! file idempotent. A transcript that was rewritten is simply read again.

use crate::cache::ingest::{
    clip, input_hash, local_day_hour, record_skill, write_batch, Batch, MsgKey, UsageSample,
    ERROR_TEXT_LIMIT, PENDING_MAX_AGE_MS, SAMPLE_RETENTION_MS,
};
use crate::cache::CacheManager;
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

const FLUSH_LINES: usize = 20_000;
pub const MAIN_AGENT: &str = "Claude Code";
const TITLE_LIMIT: usize = 120;

pub fn is_subagent_file(path: &Path) -> bool {
    path.components().any(|c| c.as_os_str() == "subagents")
}

fn collect_jsonl(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                collect_jsonl(&path, depth - 1, out);
            }
        } else if path.extension().is_some_and(|e| e == "jsonl") {
            out.push(path);
        }
    }
}

/// Sessions sit at `<root>/<project>/<session>.jsonl` and subagents at
/// `<root>/<project>/<session>/subagents/[workflows/<wf>/]agent-<id>.jsonl`.
/// Sorted so a session is always read before its subagents.
pub fn session_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(projects) = std::fs::read_dir(root) else {
        return out;
    };
    for project in projects.flatten() {
        let project = project.path();
        if !project.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&project) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let subagents = path.join("subagents");
                if subagents.is_dir() {
                    collect_jsonl(&subagents, 3, &mut out);
                }
            } else if path.extension().is_some_and(|e| e == "jsonl") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// Bedrock and Vertex name the same models differently, and models.dev prices
/// them under their own providers.
pub fn provider_of(model: &str) -> &'static str {
    if model.contains('@') {
        "google-vertex-anthropic"
    } else if model.starts_with("anthropic.") || model.contains(".anthropic.") {
        "amazon-bedrock"
    } else {
        "anthropic"
    }
}

/// The repository a working directory belongs to, so sessions started in a
/// subdirectory land on the same project as opencode's (whose worktree is the
/// git root). Never climbs to the home directory, which may itself be a
/// dotfiles repository that would otherwise swallow every non-git session.
pub fn project_root(cwd: &str) -> String {
    let home = dirs::home_dir();
    let start = Path::new(cwd);
    let mut dir = Some(start);
    while let Some(current) = dir {
        if current != start && home.as_deref() == Some(current) {
            break;
        }
        if current.join(".git").exists() {
            return current.to_string_lossy().to_string();
        }
        dir = current.parent();
    }
    cwd.to_string()
}

pub fn timestamp_ms(value: &Value) -> Option<i64> {
    value["timestamp"]
        .as_str()
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        .map(|t| t.timestamp_millis())
}

/// Text of a message or tool result, whose content is either a plain string or
/// a list of blocks.
pub fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// A human-typed prompt, as opposed to tool results, injected reminders,
/// compaction summaries, background-task notifications and local command echo.
pub fn prompt_text(line: &Value) -> Option<String> {
    if line["isMeta"].as_bool() == Some(true)
        || line["isSidechain"].as_bool() == Some(true)
        || line["isCompactSummary"].as_bool() == Some(true)
    {
        return None;
    }
    if let Some(kind) = line["origin"]["kind"].as_str() {
        if kind != "human" {
            return None;
        }
    }
    let content = &line["message"]["content"];
    if let Some(blocks) = content.as_array() {
        if blocks.iter().any(|b| b["type"] == "tool_result") {
            return None;
        }
    }
    let text = text_of(content);
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.starts_with("<local-command") {
        return None;
    }
    Some(trimmed.to_string())
}

/// Claude Code writes a slash command twice: as typed, and again as a
/// `<command-name>` echo. Only the typed line is a prompt.
pub fn is_command_echo(text: &str) -> bool {
    text.starts_with("<command-name>") || text.starts_with("<command-message>")
}

fn title_from(prompt: &str) -> String {
    let text = match (prompt.find("<command-name>"), prompt.find("</command-name>")) {
        (Some(start), Some(end)) if end > start => &prompt[start + "<command-name>".len()..end],
        _ => prompt,
    };
    clip(&text.split_whitespace().collect::<Vec<_>>().join(" "), TITLE_LIMIT)
}

/// input, output, reasoning, cache read, cache write, of which 1h cache write.
/// Thinking tokens are already inside output, matching opencode's convention.
pub fn usage_tokens(usage: &Value) -> [i64; 6] {
    let n = |v: &Value| v.as_i64().unwrap_or(0);
    [
        n(&usage["input_tokens"]),
        n(&usage["output_tokens"]),
        n(&usage["output_tokens_details"]["thinking_tokens"]),
        n(&usage["cache_read_input_tokens"]),
        n(&usage["cache_creation_input_tokens"]),
        n(&usage["cache_creation"]["ephemeral_1h_input_tokens"]),
    ]
}

struct Subagent {
    id: String,
    agent: String,
    description: String,
}

fn subagent_of(path: &Path) -> Option<Subagent> {
    if !is_subagent_file(path) {
        return None;
    }
    let stem = path.file_stem()?.to_string_lossy().to_string();
    let id = stem.strip_prefix("agent-").unwrap_or(&stem).to_string();
    let meta = std::fs::read_to_string(path.with_extension("meta.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .unwrap_or(Value::Null);
    let agent = meta["agentType"]
        .as_str()
        .map(str::to_string)
        .or_else(|| id.starts_with("acompact").then(|| "compact".to_string()))
        .unwrap_or_else(|| "subagent".to_string());
    let description = clip(meta["description"].as_str().unwrap_or_default(), TITLE_LIMIT);
    Some(Subagent { id, agent, description })
}

struct Seen {
    tokens: [i64; 6],
    cost: f64,
    ts: i64,
    session_id: String,
    provider: String,
    model_id: String,
    variant: String,
    agent: String,
    project_id: String,
}

struct ToolState {
    tool: String,
    ts: i64,
    day: String,
    project_id: String,
    done: bool,
}

#[derive(Default)]
struct SessionAgg {
    parent_id: Option<String>,
    title: String,
    ai_title: bool,
    directory: String,
    project_id: String,
    agent: String,
    model: String,
    file_path: String,
    first: i64,
    last: i64,
}

struct LineCtx {
    session_id: String,
    parent_id: Option<String>,
    ts: i64,
    day: String,
    hour: u8,
    cwd: String,
    project_id: String,
    agent: String,
}

struct Ingest<'a> {
    cache: &'a Connection,
    source_id: i64,
    now: i64,
    batch: Batch,
    messages: HashMap<String, Seen>,
    tools: HashMap<String, ToolState>,
    seen: HashSet<String>,
    seen_new: Vec<String>,
    sessions: HashMap<String, SessionAgg>,
    projects: HashMap<String, String>,
    project_rows: HashMap<String, String>,
    files: Vec<(String, i64, i64, i64)>,
    lines: usize,
    ingested: u64,
}

impl<'a> Ingest<'a> {
    fn new(cache: &'a Connection, source_id: i64, now: i64) -> Self {
        Self {
            cache,
            source_id,
            now,
            batch: Batch::default(),
            messages: HashMap::new(),
            tools: HashMap::new(),
            seen: HashSet::new(),
            seen_new: Vec::new(),
            sessions: HashMap::new(),
            projects: HashMap::new(),
            project_rows: HashMap::new(),
            files: Vec::new(),
            lines: 0,
            ingested: 0,
        }
    }

    fn project_for(&mut self, cwd: &str) -> String {
        if cwd.is_empty() {
            return "unknown".to_string();
        }
        if let Some(id) = self.projects.get(cwd) {
            return id.clone();
        }
        let root = project_root(cwd);
        let prefix = if Path::new(&root).join(".git").exists() { "git" } else { "dir" };
        let id = format!("{prefix}:{root}");
        self.project_rows.insert(id.clone(), root);
        self.projects.insert(cwd.to_string(), id.clone());
        id
    }

    /// Returns true when the line was already counted, and remembers it if not.
    fn already_seen(&mut self, key: &str) -> Result<bool, String> {
        if key.is_empty() {
            return Ok(false);
        }
        if self.seen.contains(key) {
            return Ok(true);
        }
        let stored = self
            .cache
            .prepare_cached("SELECT 1 FROM cc_seen WHERE source_id = ?1 AND key = ?2")
            .and_then(|mut s| {
                s.query_row(rusqlite::params![self.source_id, key], |_| Ok(()))
                    .optional()
            })
            .map_err(|e| e.to_string())?
            .is_some();
        self.seen.insert(key.to_string());
        if !stored {
            self.seen_new.push(key.to_string());
        }
        Ok(stored)
    }

    fn load_message(&mut self, key: &str) -> Result<bool, String> {
        if self.messages.contains_key(key) {
            return Ok(true);
        }
        let row = self
            .cache
            .prepare_cached(
                "SELECT session_id, ts, provider, model_id, variant, agent, project_id, tok_input, \
                 tok_output, tok_reasoning, tok_cache_read, tok_cache_write, tok_cache_write_1h, cost \
                 FROM cc_message WHERE source_id = ?1 AND key = ?2",
            )
            .and_then(|mut s| {
                s.query_row(rusqlite::params![self.source_id, key], |r| {
                    Ok(Seen {
                        session_id: r.get(0)?,
                        ts: r.get(1)?,
                        provider: r.get(2)?,
                        model_id: r.get(3)?,
                        variant: r.get(4)?,
                        agent: r.get(5)?,
                        project_id: r.get(6)?,
                        tokens: [r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?],
                        cost: r.get(13)?,
                    })
                })
                .optional()
            })
            .map_err(|e| e.to_string())?;
        match row {
            Some(seen) => {
                self.messages.insert(key.to_string(), seen);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    fn load_tool(&mut self, id: &str) -> Result<bool, String> {
        if self.tools.contains_key(id) {
            return Ok(true);
        }
        let row = self
            .cache
            .prepare_cached(
                "SELECT tool, ts, day, project_id, done FROM cc_tool WHERE source_id = ?1 AND id = ?2",
            )
            .and_then(|mut s| {
                s.query_row(rusqlite::params![self.source_id, id], |r| {
                    Ok(ToolState {
                        tool: r.get(0)?,
                        ts: r.get(1)?,
                        day: r.get(2)?,
                        project_id: r.get(3)?,
                        done: r.get::<_, i64>(4)? != 0,
                    })
                })
                .optional()
            })
            .map_err(|e| e.to_string())?;
        match row {
            Some(state) => {
                self.tools.insert(id.to_string(), state);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    fn touch_session(&mut self, ctx: &LineCtx, file_path: &str, model: Option<&str>) {
        let agg = self.sessions.entry(ctx.session_id.clone()).or_default();
        if agg.first == 0 || ctx.ts < agg.first {
            agg.first = ctx.ts;
        }
        agg.last = agg.last.max(ctx.ts);
        if agg.parent_id.is_none() {
            agg.parent_id = ctx.parent_id.clone();
        }
        if agg.directory.is_empty() && !ctx.cwd.is_empty() {
            agg.directory = ctx.cwd.clone();
            agg.project_id = ctx.project_id.clone();
        }
        if agg.agent.is_empty() {
            agg.agent = ctx.agent.clone();
        }
        if agg.file_path.is_empty() {
            agg.file_path = file_path.to_string();
        }
        if let Some(model) = model {
            agg.model = model.to_string();
        }
    }

    fn add_usage(&mut self, key: &str, seen: &Seen, delta: [i64; 6], msgs: i64) {
        self.add_fact(seen, delta, 0.0, msgs);
        if self.now - seen.ts <= SAMPLE_RETENTION_MS {
            let t = seen.tokens;
            self.batch.samples.push(UsageSample {
                msg_id: key.to_string(),
                ts: seen.ts,
                provider: seen.provider.clone(),
                model_id: seen.model_id.clone(),
                cost: 0.0,
                tokens: [t[0], t[1], t[3], t[4], t[5]],
            });
        }
    }

    fn add_fact(&mut self, seen: &Seen, delta: [i64; 6], cost: f64, msgs: i64) {
        let (day, _) = local_day_hour(seen.ts);
        let agg = self
            .batch
            .messages
            .entry(MsgKey {
                day,
                session_id: seen.session_id.clone(),
                provider: seen.provider.clone(),
                model_id: seen.model_id.clone(),
                variant: seen.variant.clone(),
                agent: seen.agent.clone(),
            })
            .or_default();
        if agg.project_id.is_empty() {
            agg.project_id = seen.project_id.clone();
            agg.min_ts = seen.ts;
            agg.max_ts = seen.ts;
        }
        for (total, d) in agg.tokens.iter_mut().zip(delta) {
            *total += d;
        }
        agg.cost += cost;
        agg.msgs += msgs;
        agg.min_ts = agg.min_ts.min(seen.ts);
        agg.max_ts = agg.max_ts.max(seen.ts);
    }

    /// `cost-state` is Claude Code's running cost for the session, per model. It
    /// is the reported figure: it covers calls that never appear as assistant
    /// lines (title generation, compaction summaries) and applies Claude Code's
    /// own pricing. Snapshots are cumulative, so only the growth since the last
    /// one is added; a smaller total means a new process restarted the count.
    fn cost_state(&mut self, line: &Value, session: &str) -> Result<(), String> {
        let Some(models) = line["modelUsage"].as_object() else {
            return Ok(());
        };
        let start = line["startTime"].as_i64().unwrap_or(0);
        let ts = start + line["totalDuration"].as_i64().unwrap_or(0);
        if ts <= 0 {
            return Ok(());
        }
        let (agent, project_id) = match self.sessions.get(session) {
            Some(s) => (s.agent.clone(), s.project_id.clone()),
            None => self.stored_session(session)?,
        };
        for (name, usage) in models {
            let total = usage["costUSD"].as_f64().unwrap_or(0.0);
            let model = name.split('[').next().unwrap_or(name).to_string();
            let key = format!("cost:{session}:{model}");
            let added = if self.load_message(&key)? {
                let seen = self.messages.get_mut(&key).expect("loaded above");
                let added = if total >= seen.cost { total - seen.cost } else { total };
                seen.cost = total;
                added
            } else {
                self.messages.insert(
                    key.clone(),
                    Seen {
                        tokens: [0; 6],
                        cost: total,
                        ts,
                        session_id: session.to_string(),
                        provider: provider_of(&model).to_string(),
                        model_id: model.clone(),
                        variant: String::new(),
                        agent: agent.clone(),
                        project_id: project_id.clone(),
                    },
                );
                total
            };
            if added > 0.0 {
                let seen = self.messages.remove(&key).expect("present");
                let attributed = Seen { ts, ..seen };
                self.add_fact(&attributed, [0; 6], added, 0);
                self.messages.insert(key, attributed);
            }
        }
        Ok(())
    }

    fn stored_session(&self, session: &str) -> Result<(String, String), String> {
        self.cache
            .prepare_cached("SELECT agent, project_id FROM cc_session WHERE source_id = ?1 AND session_id = ?2")
            .and_then(|mut s| {
                s.query_row(rusqlite::params![self.source_id, session], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()
            })
            .map_err(|e| e.to_string())
            .map(|row| row.unwrap_or_else(|| (MAIN_AGENT.to_string(), "unknown".to_string())))
    }

    fn assistant(&mut self, line: &Value, ctx: &LineCtx, file_path: &str) -> Result<(), String> {
        let msg = &line["message"];
        let model = msg["model"].as_str().unwrap_or("unknown");
        let uuid = line["uuid"].as_str().unwrap_or_default();
        if line["isApiErrorMessage"].as_bool() == Some(true) || model == "<synthetic>" {
            if !self.already_seen(uuid)? {
                let name = line["error"].as_str().unwrap_or("APIError").to_string();
                *self
                    .batch
                    .events
                    .entry((ctx.day.clone(), format!("error:{name}"), ctx.project_id.clone()))
                    .or_default() += 1;
                *self
                    .batch
                    .errors
                    .entry((
                        ctx.day.clone(),
                        "message".to_string(),
                        name,
                        clip(&text_of(&msg["content"]), ERROR_TEXT_LIMIT),
                        ctx.project_id.clone(),
                    ))
                    .or_default() += 1;
            }
            return Ok(());
        }
        self.touch_session(ctx, file_path, Some(model));

        if msg["usage"].is_object() {
            let id = msg["id"].as_str().unwrap_or(uuid);
            let key = format!("{id}:{}", line["requestId"].as_str().unwrap_or_default());
            let tokens = usage_tokens(&msg["usage"]);
            if self.load_message(&key)? {
                let seen = self.messages.get_mut(&key).expect("loaded above");
                let mut delta = [0i64; 6];
                for (i, d) in delta.iter_mut().enumerate() {
                    *d = tokens[i] - seen.tokens[i];
                }
                if delta.iter().any(|d| *d != 0) {
                    seen.tokens = tokens;
                    let seen = self.messages.remove(&key).expect("present");
                    self.add_usage(&key, &seen, delta, 0);
                    self.messages.insert(key, seen);
                }
            } else {
                let seen = Seen {
                    tokens,
                    ts: ctx.ts,
                    session_id: ctx.session_id.clone(),
                    provider: provider_of(model).to_string(),
                    model_id: model.to_string(),
                    variant: line["effort"].as_str().unwrap_or_default().to_string(),
                    agent: ctx.agent.clone(),
                    project_id: ctx.project_id.clone(),
                    cost: 0.0,
                };
                self.add_usage(&key, &seen, tokens, 1);
                *self
                    .batch
                    .hourly
                    .entry((ctx.day.clone(), ctx.hour, ctx.project_id.clone()))
                    .or_default() += 1;
                self.messages.insert(key, seen);
            }
        }

        if let Some(blocks) = msg["content"].as_array() {
            for block in blocks.iter().filter(|b| b["type"] == "tool_use") {
                self.tool_use(block, ctx)?;
            }
        }
        Ok(())
    }

    fn tool_use(&mut self, block: &Value, ctx: &LineCtx) -> Result<(), String> {
        let Some(id) = block["id"].as_str() else {
            return Ok(());
        };
        if self.load_tool(id)? {
            return Ok(());
        }
        let tool = block["name"].as_str().unwrap_or("unknown").to_string();
        let input = &block["input"];
        self.batch
            .tools
            .entry((ctx.day.clone(), tool.clone(), ctx.project_id.clone()))
            .or_default()
            .calls += 1;
        self.batch
            .tool_calls
            .entry((
                ctx.session_id.clone(),
                tool.clone(),
                input_hash(&tool, &input.to_string()),
            ))
            .or_insert_with(|| (ctx.day.clone(), ctx.project_id.clone(), 0))
            .2 += 1;
        let path = input["file_path"].as_str().or(input["notebook_path"].as_str());
        if let Some(path) = path {
            let column = match tool.as_str() {
                "Read" => Some(0),
                "Edit" | "MultiEdit" | "NotebookEdit" => Some(1),
                "Write" => Some(2),
                _ => None,
            };
            if let Some(column) = column {
                let agg = self
                    .batch
                    .files
                    .entry((ctx.day.clone(), path.to_string(), ctx.project_id.clone()))
                    .or_default();
                match column {
                    0 => agg.reads += 1,
                    1 => agg.edits += 1,
                    _ => agg.writes += 1,
                }
            }
        }
        if tool == "Skill" {
            if let Some(skill) = input["skill"].as_str().or(input["command"].as_str()) {
                record_skill(
                    &mut self.batch,
                    &ctx.session_id,
                    ctx.ts,
                    &ctx.day,
                    &ctx.project_id,
                    skill,
                    false,
                );
            }
        }
        self.tools.insert(
            id.to_string(),
            ToolState {
                tool,
                ts: ctx.ts,
                day: ctx.day.clone(),
                project_id: ctx.project_id.clone(),
                done: false,
            },
        );
        Ok(())
    }

    fn tool_result(&mut self, block: &Value, ts: i64) -> Result<(), String> {
        let Some(id) = block["tool_use_id"].as_str() else {
            return Ok(());
        };
        if !self.load_tool(id)? {
            return Ok(());
        }
        let state = self.tools.get_mut(id).expect("loaded above");
        if state.done {
            return Ok(());
        }
        state.done = true;
        let key = (state.day.clone(), state.tool.clone(), state.project_id.clone());
        let started = state.ts;
        let agg = self.batch.tools.entry(key.clone()).or_default();
        if block["is_error"].as_bool() == Some(true) {
            agg.errors += 1;
            *self
                .batch
                .errors
                .entry((
                    key.0,
                    "tool".to_string(),
                    key.1,
                    clip(&text_of(&block["content"]), ERROR_TEXT_LIMIT),
                    key.2,
                ))
                .or_default() += 1;
        } else {
            agg.completed += 1;
            let duration = ts - started;
            if duration >= 0 {
                agg.total_duration += duration as f64;
                self.batch.durations.push((key.0, key.1, key.2, duration as f64));
            }
        }
        Ok(())
    }

    fn user(&mut self, line: &Value, ctx: &LineCtx, file_path: &str) -> Result<(), String> {
        if let Some(blocks) = line["message"]["content"].as_array() {
            for block in blocks.iter().filter(|b| b["type"] == "tool_result") {
                self.tool_result(block, ctx.ts)?;
            }
        }
        self.touch_session(ctx, file_path, None);
        let Some(prompt) = prompt_text(line) else {
            return Ok(());
        };
        let agg = self.sessions.get_mut(&ctx.session_id).expect("touched above");
        if agg.title.is_empty() {
            agg.title = title_from(&prompt);
        }
        if is_command_echo(&prompt) {
            return Ok(());
        }
        if !self.already_seen(line["uuid"].as_str().unwrap_or_default())? {
            *self
                .batch
                .prompts
                .entry((ctx.day.clone(), ctx.project_id.clone()))
                .or_default() += 1;
        }
        Ok(())
    }

    fn system(&mut self, line: &Value, ctx: &LineCtx) -> Result<(), String> {
        let kind = match line["subtype"].as_str() {
            Some("compact_boundary") => match line["compactMetadata"]["trigger"].as_str() {
                Some("manual") => "compaction_manual",
                _ => "compaction_auto",
            },
            Some("api_error") => "retry",
            _ => return Ok(()),
        };
        if !self.already_seen(line["uuid"].as_str().unwrap_or_default())? {
            *self
                .batch
                .events
                .entry((ctx.day.clone(), kind.to_string(), ctx.project_id.clone()))
                .or_default() += 1;
        }
        Ok(())
    }

    fn line(&mut self, line: &Value, subagent: Option<&Subagent>, file_path: &str) -> Result<(), String> {
        let kind = line["type"].as_str().unwrap_or_default();
        let session = line["sessionId"]
            .as_str()
            .or(line["session_id"].as_str())
            .unwrap_or_default();
        if session.is_empty() {
            return Ok(());
        }
        if kind == "ai-title" {
            if subagent.is_none() {
                if let Some(title) = line["aiTitle"].as_str() {
                    let agg = self.sessions.entry(session.to_string()).or_default();
                    agg.title = clip(title, TITLE_LIMIT);
                    agg.ai_title = true;
                }
            }
            return Ok(());
        }
        if kind == "cost-state" {
            return if subagent.is_none() { self.cost_state(line, session) } else { Ok(()) };
        }
        if !matches!(kind, "assistant" | "user" | "system") {
            return Ok(());
        }
        let Some(ts) = timestamp_ms(line) else {
            return Ok(());
        };
        let cwd = line["cwd"].as_str().unwrap_or_default().to_string();
        let project_id = self.project_for(&cwd);
        let (day, hour) = local_day_hour(ts);
        let (session_id, parent_id, agent) = match subagent {
            Some(sub) => {
                let id = line["agentId"].as_str().unwrap_or(&sub.id);
                (format!("{session}/{id}"), Some(session.to_string()), sub.agent.clone())
            }
            None => (session.to_string(), None, MAIN_AGENT.to_string()),
        };
        let ctx = LineCtx {
            session_id,
            parent_id,
            ts,
            day,
            hour,
            cwd,
            project_id,
            agent,
        };
        match kind {
            "assistant" => self.assistant(line, &ctx, file_path),
            "user" => self.user(line, &ctx, file_path),
            _ => self.system(line, &ctx),
        }
    }

    /// A subagent's task description is a better title than its first prompt,
    /// which is the full brief the parent wrote for it.
    fn subagent_title(&mut self, buf: &[u8], sub: &Subagent) {
        let session = buf
            .split(|b| *b == b'\n')
            .filter_map(|raw| serde_json::from_slice::<Value>(raw).ok())
            .find_map(|line| line["sessionId"].as_str().map(str::to_string));
        if let Some(session) = session {
            let agg = self.sessions.entry(format!("{session}/{}", sub.id)).or_default();
            agg.title = sub.description.clone();
            agg.ai_title = true;
        }
    }

    fn commit(&mut self) -> Result<(), String> {
        let tx = self.cache.unchecked_transaction().map_err(|e| e.to_string())?;
        let source_id = self.source_id;
        write_batch(&tx, source_id, &mut self.batch)?;
        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO cc_message (source_id, key, session_id, ts, provider, model_id, variant, agent, \
                     project_id, tok_input, tok_output, tok_reasoning, tok_cache_read, tok_cache_write, tok_cache_write_1h, cost) \
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16) \
                     ON CONFLICT(source_id, key) DO UPDATE SET tok_input = excluded.tok_input, \
                     tok_output = excluded.tok_output, tok_reasoning = excluded.tok_reasoning, \
                     tok_cache_read = excluded.tok_cache_read, tok_cache_write = excluded.tok_cache_write, \
                     tok_cache_write_1h = excluded.tok_cache_write_1h, cost = excluded.cost",
                )
                .map_err(|e| e.to_string())?;
            for (key, s) in self.messages.drain() {
                let t = s.tokens;
                stmt.execute(rusqlite::params![
                    source_id, key, s.session_id, s.ts, s.provider, s.model_id, s.variant, s.agent,
                    s.project_id, t[0], t[1], t[2], t[3], t[4], t[5], s.cost,
                ])
                .map_err(|e| e.to_string())?;
            }
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO cc_tool (source_id, id, tool, ts, day, project_id, done) VALUES (?1,?2,?3,?4,?5,?6,?7) \
                     ON CONFLICT(source_id, id) DO UPDATE SET done = excluded.done",
                )
                .map_err(|e| e.to_string())?;
            for (id, t) in self.tools.drain() {
                stmt.execute(rusqlite::params![source_id, id, t.tool, t.ts, t.day, t.project_id, t.done as i64])
                    .map_err(|e| e.to_string())?;
            }
            let mut stmt = tx
                .prepare_cached("INSERT INTO cc_seen (source_id, key) VALUES (?1,?2) ON CONFLICT DO NOTHING")
                .map_err(|e| e.to_string())?;
            for key in self.seen_new.drain(..) {
                stmt.execute(rusqlite::params![source_id, key])
                    .map_err(|e| e.to_string())?;
            }
            self.seen.clear();
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO cc_session (source_id, session_id, parent_id, title, ai_title, directory, project_id, \
                     agent, model, file_path, time_created, time_updated) \
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12) \
                     ON CONFLICT(source_id, session_id) DO UPDATE SET \
                     parent_id = COALESCE(parent_id, excluded.parent_id), \
                     title = CASE WHEN excluded.ai_title = 1 THEN excluded.title \
                       WHEN title = '' THEN excluded.title ELSE title END, \
                     ai_title = MAX(ai_title, excluded.ai_title), \
                     directory = CASE WHEN directory = '' THEN excluded.directory ELSE directory END, \
                     project_id = CASE WHEN project_id = '' THEN excluded.project_id ELSE project_id END, \
                     agent = CASE WHEN agent = '' THEN excluded.agent ELSE agent END, \
                     model = CASE WHEN excluded.model = '' THEN model ELSE excluded.model END, \
                     file_path = CASE WHEN file_path = '' THEN excluded.file_path ELSE file_path END, \
                     time_created = CASE WHEN excluded.time_created > 0 AND (time_created = 0 OR excluded.time_created < time_created) \
                       THEN excluded.time_created ELSE time_created END, \
                     time_updated = MAX(time_updated, excluded.time_updated)",
                )
                .map_err(|e| e.to_string())?;
            for (id, s) in self.sessions.drain() {
                stmt.execute(rusqlite::params![
                    source_id, id, s.parent_id, s.title, s.ai_title as i64, s.directory, s.project_id,
                    s.agent, s.model, s.file_path, s.first, s.last,
                ])
                .map_err(|e| e.to_string())?;
            }
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO project_dim (source_id, project_id, name, worktree) VALUES (?1,?2,'',?3) \
                     ON CONFLICT(source_id, project_id) DO UPDATE SET worktree = excluded.worktree",
                )
                .map_err(|e| e.to_string())?;
            for (id, worktree) in self.project_rows.drain() {
                stmt.execute(rusqlite::params![source_id, id, worktree])
                    .map_err(|e| e.to_string())?;
            }
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO cc_file (source_id, path, size, offset, head_hash) VALUES (?1,?2,?3,?4,?5) \
                     ON CONFLICT(source_id, path) DO UPDATE SET size = excluded.size, \
                     offset = excluded.offset, head_hash = excluded.head_hash",
                )
                .map_err(|e| e.to_string())?;
            for (path, size, offset, hash) in self.files.drain(..) {
                stmt.execute(rusqlite::params![source_id, path, size, offset, hash])
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        self.lines = 0;
        Ok(())
    }
}

fn head_hash(path: &Path) -> Option<i64> {
    use std::hash::{Hash, Hasher};
    let file = std::fs::File::open(path).ok()?;
    let mut first = Vec::new();
    std::io::BufReader::new(file)
        .take(1 << 20)
        .read_until(b'\n', &mut first)
        .ok()?;
    if first.last() != Some(&b'\n') {
        return None;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    first.hash(&mut hasher);
    Some(hasher.finish() as i64)
}

/// Reads the complete lines appended since `offset`. A trailing partial line is
/// left for the next refresh, which is why the new offset can trail the size.
fn read_from(path: &Path, offset: u64) -> std::io::Result<(Vec<u8>, u64)> {
    let mut file = std::fs::File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)?;
    let complete = buf.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    buf.truncate(complete);
    Ok((buf, offset + complete as u64))
}

pub fn refresh_source(manager: &CacheManager, root: &str) -> Result<u64, String> {
    let cache = manager.open()?;
    let source_id = manager.source_id(&cache, root)?;
    let now = chrono::Utc::now().timestamp_millis();
    manager
        .building
        .lock()
        .map_err(|e| e.to_string())?
        .insert(root.to_string(), 0);

    let result = (|| {
        let known: HashMap<String, (i64, i64, i64)> = {
            let mut stmt = cache
                .prepare("SELECT path, size, offset, head_hash FROM cc_file WHERE source_id = ?1")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([source_id], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
        };
        let mut ingest = Ingest::new(&cache, source_id, now);
        for file in session_files(Path::new(root)) {
            if manager.interrupt.load(Ordering::SeqCst) {
                break;
            }
            let Ok(meta) = std::fs::metadata(&file) else {
                continue;
            };
            let size = meta.len() as i64;
            let path = file.to_string_lossy().to_string();
            let (known_size, mut offset, known_hash) = known.get(&path).copied().unwrap_or((0, 0, 0));
            if size == known_size {
                continue;
            }
            let hash = head_hash(&file);
            if size < offset || (offset > 0 && hash != Some(known_hash)) {
                offset = 0;
            }
            let Ok((buf, next)) = read_from(&file, offset as u64) else {
                continue;
            };
            let subagent = subagent_of(&file);
            if let Some(sub) = subagent.as_ref().filter(|s| !s.description.is_empty()) {
                ingest.subagent_title(&buf, sub);
            }
            let mut lines = 0usize;
            for raw in buf.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
                lines += 1;
                if let Ok(line) = serde_json::from_slice::<Value>(raw) {
                    ingest.line(&line, subagent.as_ref(), &path)?;
                }
            }
            ingest.lines += lines;
            ingest.ingested += lines as u64;
            ingest
                .files
                .push((path, size, next as i64, hash.unwrap_or(0)));
            if let Ok(mut building) = manager.building.lock() {
                *building.entry(root.to_string()).or_default() += lines as u64;
            }
            if ingest.lines >= FLUSH_LINES {
                ingest.commit()?;
            }
        }
        ingest.commit()?;
        cache
            .execute(
                "UPDATE cc_tool SET done = 1 WHERE source_id = ?1 AND done = 0 AND ts < ?2",
                rusqlite::params![source_id, now - PENDING_MAX_AGE_MS],
            )
            .map_err(|e| e.to_string())?;
        cache
            .execute(
                "DELETE FROM usage_sample WHERE source_id = ?1 AND ts < ?2",
                rusqlite::params![source_id, now - SAMPLE_RETENTION_MS],
            )
            .map_err(|e| e.to_string())?;
        cache
            .execute(
                "UPDATE source SET time_refreshed = ?1 WHERE id = ?2",
                rusqlite::params![now, source_id],
            )
            .map_err(|e| e.to_string())?;
        Ok(ingest.ingested)
    })();

    if let Ok(mut building) = manager.building.lock() {
        building.remove(root);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CWD: &str = "/nonexistent/chronotile-fixture";

    struct Fixture {
        root: PathBuf,
        manager: CacheManager,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.root.parent().expect("fixture parent"));
        }
    }

    fn fixture(name: &str) -> Fixture {
        let base = std::env::temp_dir().join(format!("chronotile-cc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("projects");
        std::fs::create_dir_all(root.join("-proj/S/subagents")).expect("fixture dirs");
        let manager = CacheManager::new(&base.join("data")).expect("cache");
        Fixture { root, manager }
    }

    fn at(offset_ms: i64) -> String {
        let base = chrono::Utc::now().timestamp_millis() - 3_600_000;
        chrono::DateTime::from_timestamp_millis(base + offset_ms)
            .expect("timestamp")
            .to_rfc3339()
    }

    fn assistant(session: &str, id: &str, ts: i64, usage: Value, content: Value) -> Value {
        json!({"type":"assistant","sessionId":session,"cwd":CWD,"uuid":format!("{id}-{ts}"),
               "timestamp":at(ts),"requestId":format!("req-{id}"),"effort":"medium",
               "message":{"id":id,"model":"claude-opus-5-5","role":"assistant","content":content,"usage":usage}})
    }

    fn prompt(session: &str, uuid: &str, ts: i64, text: &str) -> Value {
        json!({"type":"user","sessionId":session,"cwd":CWD,"uuid":uuid,"timestamp":at(ts),
               "origin":{"kind":"human"},"message":{"role":"user","content":text}})
    }

    fn tool_result(session: &str, id: &str, ts: i64, error: bool, text: &str) -> Value {
        json!({"type":"user","sessionId":session,"cwd":CWD,"uuid":format!("tr-{id}"),"timestamp":at(ts),
               "message":{"role":"user","content":[{"type":"tool_result","tool_use_id":id,"is_error":error,"content":text}]}})
    }

    fn write(path: &Path, lines: &[Value]) {
        let body: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(path, body).expect("write fixture");
    }

    fn append(path: &Path, lines: &[Value]) {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().append(true).open(path).expect("open");
        for line in lines {
            writeln!(file, "{line}").expect("append");
        }
    }

    fn main_session() -> Vec<Value> {
        let big = json!({"input_tokens":10,"output_tokens":100,"output_tokens_details":{"thinking_tokens":20},
                         "cache_read_input_tokens":1000,"cache_creation_input_tokens":500,
                         "cache_creation":{"ephemeral_1h_input_tokens":500,"ephemeral_5m_input_tokens":0}});
        let small = json!({"input_tokens":5,"output_tokens":50});
        vec![
            prompt("S", "u1", 0, "fix the parser"),
            assistant("S", "m1", 1_000, big.clone(), json!([{"type":"thinking","thinking":""}])),
            assistant("S", "m1", 1_000, big, json!([{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/x/a.rs"}}])),
            tool_result("S", "t1", 3_000, false, "ok"),
            assistant("S", "m2", 4_000, small, json!([{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"false"}}])),
            tool_result("S", "t2", 5_000, true, "boom"),
            json!({"type":"system","subtype":"compact_boundary","sessionId":"S","cwd":CWD,"uuid":"c1",
                   "timestamp":at(6_000),"compactMetadata":{"trigger":"manual"}}),
            json!({"type":"user","sessionId":"S","cwd":CWD,"uuid":"summary","timestamp":at(7_000),
                   "isCompactSummary":true,"message":{"role":"user","content":"summary of the conversation"}}),
            json!({"type":"ai-title","sessionId":"S","aiTitle":"Fixture title"}),
            json!({"type":"cost-state","sessionId":"S","startTime":chrono::Utc::now().timestamp_millis() - 3_600_000,
                   "totalDuration":8_000,"modelUsage":{"claude-opus-5-5[1m]":{"costUSD":1.5}}}),
        ]
    }

    fn seed(f: &Fixture) {
        write(&f.root.join("-proj/S.jsonl"), &main_session());
        std::fs::write(f.root.join("-proj/S/subagents/agent-abc.meta.json"), r#"{"agentType":"Explore"}"#)
            .expect("meta");
        let mut sub_prompt = prompt("S", "sub-u", 2_000, "explore the repo");
        sub_prompt["isSidechain"] = json!(true);
        sub_prompt["agentId"] = json!("abc");
        let mut sub_reply = assistant("S", "m3", 2_500, json!({"input_tokens":7,"output_tokens":70}), json!([]));
        sub_reply["isSidechain"] = json!(true);
        sub_reply["agentId"] = json!("abc");
        write(&f.root.join("-proj/S/subagents/agent-abc.jsonl"), &[sub_prompt, sub_reply]);
        // A resumed session copies an earlier response into its own file.
        let copied = assistant("S2", "m1", 1_000,
            json!({"input_tokens":10,"output_tokens":100,"output_tokens_details":{"thinking_tokens":20},
                   "cache_read_input_tokens":1000,"cache_creation_input_tokens":500,
                   "cache_creation":{"ephemeral_1h_input_tokens":500}}), json!([]));
        write(&f.root.join("-proj/S2.jsonl"), &[copied, prompt("S2", "u2", 9_000, "continue")]);
    }

    fn totals(f: &Fixture) -> (i64, i64, i64, i64, i64, i64, i64, f64) {
        f.manager
            .open()
            .expect("cache")
            .query_row(
                "SELECT SUM(tok_input), SUM(tok_output), SUM(tok_reasoning), SUM(tok_cache_read), \
                 SUM(tok_cache_write), SUM(tok_cache_write_1h), SUM(msgs), SUM(cost) FROM fact_messages",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
            )
            .expect("totals")
    }

    fn count(f: &Fixture, sql: &str) -> i64 {
        f.manager.open().expect("cache").query_row(sql, [], |r| r.get(0)).expect(sql)
    }

    fn refresh(f: &Fixture) {
        refresh_source(&f.manager, &f.root.to_string_lossy()).expect("refresh");
    }

    #[test]
    fn counts_each_response_once_across_block_lines_and_resumed_copies() {
        let f = fixture("dedupe");
        seed(&f);
        refresh(&f);
        assert_eq!(totals(&f), (22, 220, 20, 1000, 500, 500, 3, 1.5));
    }

    #[test]
    fn counts_prompts_tools_errors_files_and_compactions() {
        let f = fixture("facts");
        seed(&f);
        refresh(&f);
        assert_eq!(count(&f, "SELECT SUM(count) FROM fact_prompts"), 2, "subagent task and compact summary are not prompts");
        assert_eq!(count(&f, "SELECT SUM(completed) FROM fact_tools WHERE tool = 'Read'"), 1);
        assert_eq!(count(&f, "SELECT SUM(errors) FROM fact_tools WHERE tool = 'Bash'"), 1);
        assert_eq!(count(&f, "SELECT COUNT(*) FROM fact_errors WHERE scope = 'tool' AND name = 'Bash' AND message = 'boom'"), 1);
        assert_eq!(count(&f, "SELECT SUM(reads) FROM fact_files WHERE path = '/x/a.rs'"), 1);
        assert_eq!(count(&f, "SELECT SUM(count) FROM fact_events WHERE kind = 'compaction_manual'"), 1);
        assert_eq!(count(&f, "SELECT CAST(SUM(total_duration_ms) AS INTEGER) FROM fact_tools WHERE tool = 'Read'"), 2_000);
    }

    #[test]
    fn indexes_sessions_with_titles_and_subagent_children() {
        let f = fixture("sessions");
        seed(&f);
        refresh(&f);
        let conn = f.manager.open().expect("cache");
        let title: String = conn
            .query_row("SELECT title FROM cc_session WHERE session_id = 'S'", [], |r| r.get(0))
            .expect("main session");
        assert_eq!(title, "Fixture title");
        let (parent, agent): (String, String) = conn
            .query_row("SELECT parent_id, agent FROM cc_session WHERE session_id = 'S/abc'", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .expect("subagent session");
        assert_eq!((parent.as_str(), agent.as_str()), ("S", "Explore"));
        assert_eq!(count(&f, "SELECT SUM(msgs) FROM fact_messages WHERE agent = 'Explore'"), 1);
    }

    #[test]
    fn refresh_is_incremental_and_rereading_a_rewritten_file_does_not_double_count() {
        let f = fixture("incremental");
        seed(&f);
        refresh(&f);
        refresh(&f);
        assert_eq!(totals(&f).6, 3, "an unchanged tree adds nothing");

        let main = f.root.join("-proj/S.jsonl");
        append(&main, &[assistant("S", "m4", 10_000, json!({"input_tokens":1,"output_tokens":1}), json!([]))]);
        refresh(&f);
        assert_eq!(totals(&f).6, 4, "the appended response is picked up");

        let mut lines = main_session();
        lines.insert(0, json!({"type":"mode","sessionId":"S","mode":"normal"}));
        write(&main, &lines);
        refresh(&f);
        assert_eq!(totals(&f).6, 4, "a rewritten file is re-read without counting twice");
        assert_eq!(count(&f, "SELECT SUM(count) FROM fact_prompts"), 2);
    }

    #[test]
    fn keeps_facts_when_claude_code_deletes_a_transcript() {
        let f = fixture("retention");
        seed(&f);
        refresh(&f);
        std::fs::remove_file(f.root.join("-proj/S2.jsonl")).expect("delete");
        refresh(&f);
        assert_eq!(count(&f, "SELECT SUM(count) FROM fact_prompts"), 2);
    }

    fn source_id(f: &Fixture) -> i64 {
        crate::cache::read::resolve_source(&f.manager.open().expect("cache"), &f.root.to_string_lossy())
            .expect("indexed")
    }

    #[test]
    fn lists_sessions_with_subagent_children_and_reads_their_transcripts() {
        let f = fixture("browser");
        seed(&f);
        refresh(&f);
        let conn = f.manager.open().expect("cache");
        let id = source_id(&f);
        let page = crate::claude_sessions::roots(&conn, id, "Claude Code", 0, i64::MAX, None, None, 50, 5)
            .expect("roots");
        assert_eq!(page.total, Some(2));
        let main = page.rows.iter().find(|r| r.id == "S").expect("main session listed");
        assert_eq!(main.title, "Fixture title");
        assert_eq!(main.children.len(), 1);
        assert_eq!(main.children[0].title, "", "no meta description in the fixture");
        assert_eq!(main.cost, 1.5, "reported cost comes from cost-state");

        let filtered = crate::claude_sessions::roots(&conn, id, "x", 0, i64::MAX, Some(CWD), None, 50, 0)
            .expect("filtered");
        assert_eq!(filtered.rows.len(), 2, "project filter matches by worktree path");

        let detail = crate::claude_sessions::detail(&conn, id, "S", 0, 50).expect("detail");
        let roles: Vec<&str> = detail.messages.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant", "assistant"], "block lines of one response merge into one message");
        let tools: Vec<(Option<&str>, Option<&str>)> = detail
            .messages
            .iter()
            .flat_map(|m| m.parts.iter())
            .filter(|p| p.kind == "tool")
            .map(|p| (p.tool.as_deref(), p.status.as_deref()))
            .collect();
        assert_eq!(tools, [(Some("Read"), Some("completed")), (Some("Bash"), Some("error"))]);

        let child = crate::claude_sessions::detail(&conn, id, "S/abc", 0, 50).expect("child detail");
        assert_eq!(child.messages[0].role, "user", "a subagent's brief is shown as its prompt");
        assert_eq!(child.messages[1].agent.as_deref(), Some("Explore"));
    }

    #[test]
    fn a_deleted_transcript_still_lists_its_session_but_says_why_it_cannot_be_read() {
        let f = fixture("deleted");
        seed(&f);
        refresh(&f);
        std::fs::remove_file(f.root.join("-proj/S.jsonl")).expect("delete");
        let conn = f.manager.open().expect("cache");
        let detail = crate::claude_sessions::detail(&conn, source_id(&f), "S", 0, 50).expect("detail");
        assert!(detail.messages.is_empty());
        assert!(detail.unavailable.is_some());
    }

    #[test]
    fn maps_cloud_model_ids_to_their_pricing_provider() {
        assert_eq!(provider_of("claude-opus-5"), "anthropic");
        assert_eq!(provider_of("anthropic.claude-opus-4-7"), "amazon-bedrock");
        assert_eq!(provider_of("us.anthropic.claude-opus-4-7"), "amazon-bedrock");
        assert_eq!(provider_of("claude-opus-4-7@20260101"), "google-vertex-anthropic");
    }
}

