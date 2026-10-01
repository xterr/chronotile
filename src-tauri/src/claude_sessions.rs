//! Sessions and transcripts for Claude Code sources.
//!
//! The session tree comes from the `cc_session` index the ingest maintains, so
//! it keeps listing sessions after Claude Code's cleanup has deleted their
//! files. Transcripts are read from the JSONL file on demand; once the file is
//! gone the statistics remain but the conversation cannot be shown.

use crate::cache::claude_code::{
    is_command_echo, prompt_text, provider_of, text_of, timestamp_ms, usage_tokens,
};
use crate::session_detail::{MessageView, PartView, SessionDetailPage};
use crate::sessions::{SessionCursor, SessionPage, SessionRow};
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;
use std::collections::HashMap;

const TEXT_LIMIT: usize = 4000;

const PROJECTION: &str = "s.session_id, s.parent_id, s.title, COALESCE(d.worktree, ''), s.directory, \
  s.agent, s.model, s.time_created, s.time_updated, \
  (SELECT COUNT(*) FROM cc_session c WHERE c.source_id = s.source_id AND c.parent_id = s.session_id)";

const FROM: &str = "FROM cc_session s LEFT JOIN project_dim d \
  ON d.source_id = s.source_id AND d.project_id = s.project_id";

const PROJECT: &str = "(:project IS NULL OR s.project_id = :project OR d.worktree = :project)";

const KEYSET: &str = "(:cursor_time IS NULL OR s.time_updated < :cursor_time \
  OR (s.time_updated = :cursor_time AND s.session_id < :cursor_id))";

const ORDER: &str = "ORDER BY s.time_updated DESC, s.session_id DESC LIMIT :limit";

/// A root is active when it or one of its subagents falls in range, matching the
/// opencode session tree.
const ACTIVE: &str = "s.source_id = :source AND s.parent_id IS NULL AND s.time_created > 0 \
  AND (s.time_updated BETWEEN :from AND :to OR EXISTS (SELECT 1 FROM cc_session c \
  WHERE c.source_id = s.source_id AND c.parent_id = s.session_id AND c.time_updated BETWEEN :from AND :to))";

fn map_row(row: &rusqlite::Row, profile: &str) -> rusqlite::Result<SessionRow> {
    let parent_id: Option<String> = row.get(1)?;
    let worktree: String = row.get(3)?;
    let agent: String = row.get(5)?;
    let model: String = row.get(6)?;
    Ok(SessionRow {
        id: row.get(0)?,
        is_subagent: parent_id.is_some(),
        parent_id,
        profile: profile.to_string(),
        title: row.get(2)?,
        project_name: worktree,
        directory: row.get(4)?,
        agent: Some(agent).filter(|a| !a.is_empty()),
        model: Some(model).filter(|m| !m.is_empty()),
        cost: 0.0,
        total_tokens: 0,
        tokens_reasoning: 0,
        tokens_cache_read: 0,
        summary_files: None,
        summary_additions: None,
        summary_deletions: None,
        time_created: row.get(7)?,
        time_updated: row.get(8)?,
        child_count: row.get(9)?,
        children: Vec::new(),
        has_more_children: false,
        source_path: String::new(),
        source_kind: crate::db::KIND_CLAUDE_CODE.to_string(),
    })
}

fn cursor_params(cursor: Option<&SessionCursor>) -> (Option<i64>, Option<String>) {
    match cursor {
        Some(c) => (Some(c.time_updated), Some(c.id.clone())),
        None => (None, None),
    }
}

fn next_cursor(rows: &[SessionRow], limit: i64) -> Option<SessionCursor> {
    if (rows.len() as i64) < limit {
        return None;
    }
    rows.last().map(|row| SessionCursor {
        time_updated: row.time_updated,
        id: row.id.clone(),
    })
}

/// Fills cost and token totals from the facts, in one query for the whole page.
/// Reported cost is Claude Code's own figure; sessions without one (older
/// releases, or subagents, whose cost Claude Code books to the parent) fall
/// back to the token estimate.
fn attach_totals(conn: &Connection, source_id: i64, rows: &mut [SessionRow]) -> Result<(), String> {
    let mut ids: Vec<String> = Vec::new();
    for row in rows.iter() {
        ids.push(row.id.clone());
        ids.extend(row.children.iter().map(|c| c.id.clone()));
    }
    if ids.is_empty() {
        return Ok(());
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let sql = format!(
        "SELECT f.session_id, SUM(f.cost), \
         COALESCE(SUM((f.tok_input * COALESCE(p.input,0) + f.tok_output * COALESCE(p.output,0) \
           + f.tok_cache_read * COALESCE(p.cache_read,0) + f.tok_cache_write * COALESCE(p.cache_write,0) \
           + f.tok_cache_write_1h * (2 * COALESCE(p.input,0) - COALESCE(p.cache_write,0))) / 1000000.0), 0), \
         SUM(f.tok_input + f.tok_output + f.tok_cache_read + f.tok_cache_write), \
         SUM(f.tok_reasoning), SUM(f.tok_cache_read) \
         FROM fact_messages f LEFT JOIN model_price p ON p.provider = f.provider AND p.model_id = f.model_id \
         WHERE f.source_id = ? AND f.session_id IN ({placeholders}) GROUP BY f.session_id"
    );
    let mut params: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(source_id)];
    params.extend(ids.into_iter().map(|id| Box::new(id) as Box<dyn rusqlite::ToSql>));
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let totals: HashMap<String, (f64, i64, i64, i64)> = stmt
        .query_map(rusqlite::params_from_iter(params.iter().map(|p| p.as_ref())), |r| {
            let reported: f64 = r.get(1)?;
            let estimated: f64 = r.get(2)?;
            Ok((
                r.get::<_, String>(0)?,
                (if reported > 0.0 { reported } else { estimated }, r.get(3)?, r.get(4)?, r.get(5)?),
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    let fill = |row: &mut SessionRow| {
        if let Some(&(cost, tokens, reasoning, cache_read)) = totals.get(&row.id) {
            row.cost = cost;
            row.total_tokens = tokens;
            row.tokens_reasoning = reasoning;
            row.tokens_cache_read = cache_read;
        }
    };
    for row in rows.iter_mut() {
        fill(row);
        row.children.iter_mut().for_each(fill);
    }
    Ok(())
}

fn query_rows(
    conn: &Connection,
    sql: &str,
    params: &[(&str, &dyn rusqlite::ToSql)],
    profile: &str,
) -> Result<Vec<SessionRow>, String> {
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params, |row| map_row(row, profile))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn roots(
    conn: &Connection,
    source_id: i64,
    profile: &str,
    from: i64,
    to: i64,
    project: Option<&str>,
    cursor: Option<&SessionCursor>,
    limit: i64,
    inline_children: i64,
) -> Result<SessionPage, String> {
    let (cursor_time, cursor_id) = cursor_params(cursor);
    let mut rows = query_rows(
        conn,
        &format!("SELECT {PROJECTION} {FROM} WHERE {ACTIVE} AND {PROJECT} AND {KEYSET} {ORDER}"),
        rusqlite::named_params! {
            ":source": source_id, ":from": from, ":to": to, ":project": project,
            ":cursor_time": cursor_time, ":cursor_id": cursor_id, ":limit": limit,
        },
        profile,
    )?;
    for row in rows.iter_mut().filter(|r| r.child_count > 0) {
        row.children = query_rows(
            conn,
            &format!(
                "SELECT {PROJECTION} {FROM} WHERE s.source_id = :source AND s.parent_id = :parent \
                 ORDER BY s.time_updated DESC, s.session_id DESC LIMIT :limit"
            ),
            rusqlite::named_params! { ":source": source_id, ":parent": row.id, ":limit": inline_children },
            profile,
        )?;
        row.has_more_children = row.child_count > row.children.len() as i64;
    }
    attach_totals(conn, source_id, &mut rows)?;
    let total = conn
        .query_row(
            &format!("SELECT COUNT(*) {FROM} WHERE {ACTIVE} AND {PROJECT}"),
            rusqlite::named_params! { ":source": source_id, ":from": from, ":to": to, ":project": project },
            |r| r.get(0),
        )
        .ok();
    let next = next_cursor(&rows, limit);
    Ok(SessionPage {
        rows,
        next_cursor: next,
        total,
    })
}

pub fn children(
    conn: &Connection,
    source_id: i64,
    profile: &str,
    parent_id: &str,
    cursor: Option<&SessionCursor>,
    limit: i64,
) -> Result<SessionPage, String> {
    let (cursor_time, cursor_id) = cursor_params(cursor);
    let mut rows = query_rows(
        conn,
        &format!(
            "SELECT {PROJECTION} {FROM} WHERE s.source_id = :source AND s.parent_id = :parent AND {KEYSET} {ORDER}"
        ),
        rusqlite::named_params! {
            ":source": source_id, ":parent": parent_id,
            ":cursor_time": cursor_time, ":cursor_id": cursor_id, ":limit": limit,
        },
        profile,
    )?;
    attach_totals(conn, source_id, &mut rows)?;
    let next = next_cursor(&rows, limit);
    Ok(SessionPage {
        rows,
        next_cursor: next,
        total: None,
    })
}

pub fn search(
    conn: &Connection,
    source_id: i64,
    profile: &str,
    from: i64,
    to: i64,
    project: Option<&str>,
    pattern: &str,
    cursor: Option<&SessionCursor>,
    limit: i64,
) -> Result<SessionPage, String> {
    let (cursor_time, cursor_id) = cursor_params(cursor);
    let mut rows = query_rows(
        conn,
        &format!(
            "SELECT {PROJECTION} {FROM} WHERE s.source_id = :source AND s.time_created > 0 \
             AND s.time_updated BETWEEN :from AND :to AND {PROJECT} \
             AND (s.title LIKE :q ESCAPE '\\' OR s.agent LIKE :q ESCAPE '\\' OR d.worktree LIKE :q ESCAPE '\\') \
             AND {KEYSET} {ORDER}"
        ),
        rusqlite::named_params! {
            ":source": source_id, ":from": from, ":to": to, ":project": project, ":q": pattern,
            ":cursor_time": cursor_time, ":cursor_id": cursor_id, ":limit": limit,
        },
        profile,
    )?;
    attach_totals(conn, source_id, &mut rows)?;
    let next = next_cursor(&rows, limit);
    Ok(SessionPage {
        rows,
        next_cursor: next,
        total: None,
    })
}

fn clip_text(text: &str) -> (String, bool) {
    match text.char_indices().nth(TEXT_LIMIT) {
        Some((at, _)) => (text[..at].to_string(), true),
        None => (text.to_string(), false),
    }
}

fn text_part(kind: &str, text: &str) -> PartView {
    let (text, truncated) = clip_text(text);
    PartView {
        kind: kind.to_string(),
        text: Some(text),
        truncated,
        tool: None,
        title: None,
        status: None,
        duration_ms: None,
        files: None,
    }
}

/// The one input field that says what a call did, for the transcript row.
fn tool_title(input: &Value) -> Option<String> {
    ["description", "command", "file_path", "notebook_path", "pattern", "url", "query", "skill", "prompt"]
        .iter()
        .find_map(|key| input[*key].as_str())
        .map(|text| text.lines().next().unwrap_or_default().chars().take(200).collect())
}

struct Prices {
    rates: HashMap<(String, String), Option<[f64; 4]>>,
}

impl Prices {
    fn estimate(&mut self, conn: &Connection, model: &str, t: [i64; 6]) -> f64 {
        let key = (provider_of(model).to_string(), model.to_string());
        let rate = *self.rates.entry(key.clone()).or_insert_with(|| {
            conn.query_row(
                "SELECT input, output, cache_read, cache_write FROM model_price WHERE provider = ?1 AND model_id = ?2",
                rusqlite::params![key.0, key.1],
                |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]),
            )
            .optional()
            .ok()
            .flatten()
        });
        let Some([input, output, cache_read, cache_write]) = rate else {
            return 0.0;
        };
        (t[0] as f64 * input
            + t[1] as f64 * output
            + t[3] as f64 * cache_read
            + t[4] as f64 * cache_write
            + t[5] as f64 * (2.0 * input - cache_write))
            / 1_000_000.0
    }
}

fn parse_transcript(conn: &Connection, raw: &str, subagent: bool) -> Vec<MessageView> {
    let mut messages: Vec<MessageView> = Vec::new();
    let mut by_response: HashMap<String, usize> = HashMap::new();
    let mut tools: HashMap<String, (usize, usize, i64)> = HashMap::new();
    let mut prices = Prices { rates: HashMap::new() };

    for line in raw.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        let Some(ts) = timestamp_ms(&line) else {
            continue;
        };
        let msg = &line["message"];
        match line["type"].as_str() {
            Some("user") => {
                if let Some(blocks) = msg["content"].as_array() {
                    for block in blocks.iter().filter(|b| b["type"] == "tool_result") {
                        let id = block["tool_use_id"].as_str().unwrap_or_default();
                        if let Some(&(m, p, started)) = tools.get(id) {
                            let part = &mut messages[m].parts[p];
                            part.status = Some(
                                if block["is_error"].as_bool() == Some(true) { "error" } else { "completed" }
                                    .to_string(),
                            );
                            part.duration_ms = (ts >= started).then_some(ts - started);
                        }
                    }
                }
                let mut prompt_line = line.clone();
                if subagent {
                    prompt_line["isSidechain"] = Value::Bool(false);
                }
                if let Some(text) = prompt_text(&prompt_line).filter(|t| !is_command_echo(t)) {
                    messages.push(MessageView {
                        id: line["uuid"].as_str().unwrap_or_default().to_string(),
                        role: "user".to_string(),
                        agent: None,
                        model: None,
                        cost: 0.0,
                        total_tokens: 0,
                        error: None,
                        time_created: ts,
                        parts: vec![text_part("text", &text)],
                    });
                }
            }
            Some("assistant") => {
                let model = msg["model"].as_str().unwrap_or_default().to_string();
                let response = format!(
                    "{}:{}",
                    msg["id"].as_str().unwrap_or(line["uuid"].as_str().unwrap_or_default()),
                    line["requestId"].as_str().unwrap_or_default()
                );
                let index = match by_response.get(&response) {
                    Some(&index) => index,
                    None => {
                        let failed = line["isApiErrorMessage"].as_bool() == Some(true) || model == "<synthetic>";
                        let tokens = usage_tokens(&msg["usage"]);
                        messages.push(MessageView {
                            id: response.clone(),
                            role: "assistant".to_string(),
                            agent: None,
                            model: (!failed).then(|| model.clone()),
                            cost: if failed { 0.0 } else { prices.estimate(conn, &model, tokens) },
                            total_tokens: tokens[0] + tokens[1] + tokens[3] + tokens[4],
                            error: failed.then(|| {
                                let detail = text_of(&msg["content"]);
                                line["error"].as_str().map(str::to_string).unwrap_or(detail)
                            }),
                            time_created: ts,
                            parts: Vec::new(),
                        });
                        by_response.insert(response, messages.len() - 1);
                        messages.len() - 1
                    }
                };
                if messages[index].error.is_some() {
                    continue;
                }
                for block in msg["content"].as_array().into_iter().flatten() {
                    match block["type"].as_str() {
                        Some("text") => {
                            let text = block["text"].as_str().unwrap_or_default();
                            if !text.trim().is_empty() {
                                messages[index].parts.push(text_part("text", text));
                            }
                        }
                        Some("thinking") => {
                            let text = block["thinking"].as_str().unwrap_or_default();
                            if !text.trim().is_empty() {
                                messages[index].parts.push(text_part("reasoning", text));
                            }
                        }
                        Some("tool_use") => {
                            messages[index].parts.push(PartView {
                                kind: "tool".to_string(),
                                text: None,
                                truncated: false,
                                tool: block["name"].as_str().map(str::to_string),
                                title: tool_title(&block["input"]),
                                status: Some("running".to_string()),
                                duration_ms: None,
                                files: None,
                            });
                            if let Some(id) = block["id"].as_str() {
                                tools.insert(id.to_string(), (index, messages[index].parts.len() - 1, ts));
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    messages
}

pub fn detail(
    conn: &Connection,
    source_id: i64,
    session_id: &str,
    offset: i64,
    limit: i64,
) -> Result<SessionDetailPage, String> {
    let row: Option<(String, String, Option<String>)> = conn
        .query_row(
            "SELECT file_path, agent, parent_id FROM cc_session WHERE source_id = ?1 AND session_id = ?2",
            rusqlite::params![source_id, session_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((file_path, agent, parent_id)) = row else {
        return Err(format!("unknown session: {session_id}"));
    };
    let raw = match std::fs::read_to_string(&file_path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(SessionDetailPage {
                unavailable: Some(
                    "Claude Code has deleted this transcript (cleanupPeriodDays). Its usage is still counted.".to_string(),
                ),
                ..Default::default()
            });
        }
        Err(err) => return Err(format!("read {file_path}: {err}")),
    };
    let mut messages = parse_transcript(conn, &raw, parent_id.is_some());
    for message in messages.iter_mut().filter(|m| m.role == "assistant") {
        message.agent = Some(agent.clone());
    }
    let total = messages.len() as i64;
    let start = (offset.max(0) as usize).min(messages.len());
    let end = (start + limit.max(0) as usize).min(messages.len());
    Ok(SessionDetailPage {
        messages: messages.drain(start..end).collect(),
        total,
        has_more: (end as i64) < total,
        unavailable: None,
    })
}
