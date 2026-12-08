//! Merging of per-service session listings into one newest-first page.
//!
//! The cursor is base64(JSON `{ serviceKey: apiCursor | null | "done" }`).

use std::collections::BTreeMap;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use futures_util::future::join_all;
use serde_json::{Map, Value};

use crate::api::client::{ApiClient, ApiError, SessionQuery, PAGE_LIMIT};
use crate::api::types::{Page, SessionInfo};
use crate::error::{AppError, AppResult};

const DONE: &str = "done";

/// Where one service's listing stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Position {
    Start,
    At(String),
    Done,
}

pub type CursorMap = BTreeMap<String, Position>;

pub fn encode_cursor(map: &CursorMap) -> String {
    let object: Map<String, Value> = map
        .iter()
        .map(|(key, position)| {
            let value = match position {
                Position::Start => Value::Null,
                Position::At(cursor) => Value::String(cursor.clone()),
                Position::Done => Value::String(DONE.to_string()),
            };
            (key.clone(), value)
        })
        .collect();
    URL_SAFE_NO_PAD.encode(Value::Object(object).to_string())
}

pub fn decode_cursor(raw: &str) -> AppResult<CursorMap> {
    let invalid = || AppError::Invalid("invalid session cursor".to_string());
    let bytes = URL_SAFE_NO_PAD.decode(raw.trim()).map_err(|_| invalid())?;
    let Value::Object(object) = serde_json::from_slice(&bytes).map_err(|_| invalid())? else {
        return Err(invalid());
    };
    Ok(object
        .into_iter()
        .map(|(key, value)| {
            let position = match value {
                Value::String(s) if s == DONE => Position::Done,
                Value::String(s) => Position::At(s),
                _ => Position::Start,
            };
            (key, position)
        })
        .collect())
}

/// A paged, newest-first session listing (the API, or a fake in tests).
pub trait SessionSource {
    async fn page(&self, cursor: Option<&str>, limit: usize)
        -> Result<Page<SessionInfo>, ApiError>;
}

/// `GET /api/session` with fixed filters.
pub struct Listing<'a> {
    pub client: &'a ApiClient,
    pub parent_id: Option<&'a str>,
    pub project: Option<&'a str>,
    pub search: Option<&'a str>,
}

impl SessionSource for Listing<'_> {
    async fn page(
        &self,
        cursor: Option<&str>,
        limit: usize,
    ) -> Result<Page<SessionInfo>, ApiError> {
        let query = SessionQuery {
            cursor,
            limit,
            // Roots only, unless listing children or searching titles.
            roots_only: self.parent_id.is_none() && self.search.is_none(),
            parent_id: self.parent_id,
            project: self.project,
            search: self.search,
        };
        self.client.sessions(&query).await
    }
}

struct Fetched {
    rows: Vec<SessionInfo>,
    next: Option<String>,
    /// No rows beyond `rows`: the API ran out, or `from` was reached.
    exhausted: bool,
}

async fn fetch<S: SessionSource>(
    source: &S,
    position: &Position,
    limit: usize,
    from: Option<i64>,
) -> Option<Fetched> {
    let cursor = match position {
        Position::Start => None,
        Position::At(cursor) => Some(cursor.as_str()),
        Position::Done => return None,
    };
    let page = match source.page(cursor, limit).await {
        Ok(page) => page,
        Err(err) => {
            log::warn!("session listing failed: {err}");
            return Some(Fetched {
                rows: Vec::new(),
                next: None,
                exhausted: true,
            });
        }
    };
    // A cursor is returned with every non-empty page; a short page is the last.
    let mut exhausted = page.data.len() < limit || page.cursor.next.is_none();
    let mut rows = page.data;
    if let Some(from) = from {
        if let Some(cut) = rows.iter().position(|row| row.time.updated < from) {
            rows.truncate(cut);
            exhausted = true;
        }
    }
    Some(Fetched {
        rows,
        next: page.cursor.next,
        exhausted,
    })
}

/// One merged page: rows tagged with their service key, and the next cursor
/// (`None` once every service is done).
pub async fn merge_page<S: SessionSource>(
    sources: &[(String, S)],
    cursor: &CursorMap,
    limit: usize,
    from: Option<i64>,
) -> (Vec<(String, SessionInfo)>, Option<String>) {
    let limit = limit.clamp(1, PAGE_LIMIT);
    let positions: Vec<Position> = sources
        .iter()
        .map(|(key, _)| cursor.get(key).cloned().unwrap_or(Position::Start))
        .collect();
    let fetched = join_all(
        sources
            .iter()
            .zip(&positions)
            .map(|((_, source), position)| fetch(source, position, limit, from)),
    )
    .await;

    let mut merged: Vec<(usize, SessionInfo)> = fetched
        .iter()
        .enumerate()
        .flat_map(|(index, page)| {
            page.iter()
                .flat_map(|p| p.rows.iter().cloned())
                .map(move |row| (index, row))
        })
        .collect();
    merged.sort_by(|(_, a), (_, b)| {
        b.time
            .updated
            .cmp(&a.time.updated)
            .then_with(|| b.id.cmp(&a.id))
    });
    merged.truncate(limit);

    let mut next_map = CursorMap::new();
    for (index, ((key, source), page)) in sources.iter().zip(&fetched).enumerate() {
        let position = &positions[index];
        let next = match page {
            None => Position::Done,
            Some(page) => {
                let consumed = merged.iter().filter(|(i, _)| *i == index).count();
                if consumed == page.rows.len() {
                    match (&page.next, page.exhausted) {
                        (Some(next), false) => Position::At(next.clone()),
                        _ => Position::Done,
                    }
                } else if consumed == 0 {
                    position.clone()
                } else {
                    resume_after(source, position, consumed).await
                }
            }
        };
        next_map.insert(key.clone(), next);
    }
    let all_done = next_map
        .values()
        .all(|position| *position == Position::Done);
    let rows = merged
        .into_iter()
        .map(|(index, row)| (sources[index].0.clone(), row))
        .collect();
    (rows, (!all_done).then(|| encode_cursor(&next_map)))
}

/// The cursor just after the first `consumed` rows from `position`: re-request
/// that many rows and take the response's `next`.
async fn resume_after<S: SessionSource>(
    source: &S,
    position: &Position,
    consumed: usize,
) -> Position {
    let cursor = match position {
        Position::At(cursor) => Some(cursor.as_str()),
        Position::Start | Position::Done => None,
    };
    match source.page(cursor, consumed).await {
        Ok(page) => page.cursor.next.map_or(Position::Done, Position::At),
        Err(err) => {
            log::warn!("session listing failed: {err}");
            Position::Done
        }
    }
}

#[cfg(test)]
#[path = "merge_tests.rs"]
mod tests;
