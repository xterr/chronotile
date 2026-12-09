//! Analytics reads, one module per page.
//!
//! Facts are stored per UTC hour. Day grouping maps each hour start to a
//! local date in Rust (`chrono::Local`). Zones with a half-hour offset
//! therefore attribute each fact to the local date of its containing UTC
//! hour; that small skew is accepted.

pub mod attention;
pub mod files;
pub mod groups;
pub mod overview;
pub mod projects;
pub mod reliability;
pub mod series;
pub mod sessions;
pub mod skills;
pub mod tools;
pub mod tray;

use std::collections::HashMap;

use chrono::{DateTime, Local, NaiveDateTime};
use rusqlite::types::ToSql;
use rusqlite::Connection;
use serde::Serialize;

use crate::hist::Histogram;
use crate::sync::facts::{floor_hour, Metric};

/// Filter over fact tables aliased `x`: `?1` service ids (JSON array),
/// `?2` first hour (inclusive), `?3` end (exclusive), `?4` project or NULL.
pub const SCOPE: &str = "x.service_id IN (SELECT value FROM json_each(?1)) \
     AND x.hour >= ?2 AND x.hour < ?3 AND (?4 IS NULL OR x.project_id = ?4)";

/// A JSON array of ids, for `json_each`.
pub fn json_ids(ids: &[i64]) -> String {
    let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    format!("[{list}]")
}

/// The `{services, from, to, project}` arguments, resolved to cache ids.
#[derive(Debug, Clone)]
pub struct Scope {
    ids: Vec<i64>,
    service_ids: String,
    from_hour: i64,
    to: i64,
    project: Option<String>,
}

impl Scope {
    /// `from` is inclusive and `to` exclusive (unix ms).
    pub fn new(
        service_ids: &[i64],
        from: Option<i64>,
        to: Option<i64>,
        project: Option<String>,
    ) -> Self {
        Self {
            ids: service_ids.to_vec(),
            service_ids: json_ids(service_ids),
            from_hour: from.map_or(i64::MIN, floor_hour),
            to: to.unwrap_or(i64::MAX),
            project: project.filter(|p| !p.is_empty()),
        }
    }

    pub fn ids(&self) -> &[i64] {
        &self.ids
    }

    pub fn params(&self) -> [&dyn ToSql; 4] {
        [&self.service_ids, &self.from_hour, &self.to, &self.project]
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TokenTotals {
    pub input: i64,
    pub output: i64,
    pub reasoning: i64,
    pub cache_read: i64,
    pub cache_write: i64,
}

impl TokenTotals {
    pub fn add(&mut self, other: Self) {
        self.input += other.input;
        self.output += other.output;
        self.reasoning += other.reasoning;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
    }
}

/// `SUM` of the five usage token columns, for `read_tokens`.
pub const TOKEN_SUMS: &str = "COALESCE(SUM(x.tok_input),0), COALESCE(SUM(x.tok_output),0), \
     COALESCE(SUM(x.tok_reasoning),0), COALESCE(SUM(x.tok_cache_read),0), \
     COALESCE(SUM(x.tok_cache_write),0)";

pub fn read_tokens(row: &rusqlite::Row<'_>, offset: usize) -> rusqlite::Result<TokenTotals> {
    Ok(TokenTotals {
        input: row.get(offset)?,
        output: row.get(offset + 1)?,
        reasoning: row.get(offset + 2)?,
        cache_read: row.get(offset + 3)?,
        cache_write: row.get(offset + 4)?,
    })
}

/// The local date-time of an hour start.
pub fn local_time(hour: i64) -> Option<NaiveDateTime> {
    DateTime::from_timestamp_millis(hour).map(|utc| utc.with_timezone(&Local).naive_local())
}

/// `yyyy-mm-dd` of an hour start in local time.
pub fn local_date(hour: i64) -> Option<String> {
    local_time(hour).map(|time| time.format("%Y-%m-%d").to_string())
}

/// Histograms of one metric in scope, merged per key.
pub fn histograms(
    conn: &Connection,
    scope: &Scope,
    metric: Metric,
) -> rusqlite::Result<HashMap<String, Histogram>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT x.key, x.bucket, SUM(x.count) FROM hist x \
         WHERE {SCOPE} AND x.metric = ?5 GROUP BY x.key, x.bucket"
    ))?;
    let [a, b, c, d] = scope.params();
    let rows = stmt.query_map([a, b, c, d, &metric.as_str()], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    let mut out: HashMap<String, Histogram> = HashMap::new();
    for row in rows {
        let (key, bucket, count) = row?;
        out.entry(key).or_default().add(bucket, count);
    }
    Ok(out)
}

/// Nearest-rank percentile of raw values (sorted in place).
pub fn percentile(values: &mut [f64], p: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let rank = ((values.len() - 1) as f64 * p.clamp(0.0, 1.0)).round() as usize;
    values.get(rank).copied()
}

#[cfg(test)]
pub mod test_support {
    use rusqlite::Connection;

    use crate::cache::{schema, service_id, write};
    use crate::sync::facts::ContextLimits;
    use crate::sync::fold::Folder;

    /// An in-memory cache with one service and the given sessions folded in.
    pub fn cache_with(sessions: &[(&str, Option<&str>, serde_json::Value)]) -> (Connection, i64) {
        let mut conn = Connection::open_in_memory().expect("memory db");
        schema::init(&mut conn).expect("schema");
        let svc = service_id(&conn, "file:/svc").expect("service id");
        for (id, parent, messages) in sessions {
            let info = serde_json::from_value(serde_json::json!({
                "id": id, "parentID": parent, "projectID": "prj", "time": {"created": 1, "updated": 2}
            }))
            .expect("session fixture");
            let limits = ContextLimits::new();
            let mut folder = Folder::new(parent.is_none(), &limits);
            for message in messages.as_array().cloned().unwrap_or_default() {
                folder.push(&crate::api::message::Message::parse(message));
            }
            write::replace_session(&mut conn, svc, &info, &folder.finish()).expect("replace");
        }
        (conn, svc)
    }
}
