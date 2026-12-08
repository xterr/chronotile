//! Errors, compactions, retries, turn outcomes and context health.

use std::collections::HashMap;

use rusqlite::Connection;
use serde::Serialize;

use super::{histograms, Scope, SCOPE};
use crate::hist::{fill_bucket_mid, Histogram};
use crate::sync::facts::Metric;

const TOP_ERRORS: i64 = 100;
/// Context fill from which a step counts as near the limit, and its bucket.
const NEAR_LIMIT_FRACTION: f64 = 0.7;
const NEAR_LIMIT_BUCKET: i64 = 70;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorStat {
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcomes {
    pub succeeded: i64,
    pub failed: i64,
    pub interrupted: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReliabilityReport {
    pub errors: Vec<ErrorStat>,
    pub compactions_auto: i64,
    pub compactions_manual: i64,
    pub compactions_failed: i64,
    pub retries: i64,
    pub outcomes: Outcomes,
}

pub fn reliability(conn: &Connection, scope: &Scope) -> rusqlite::Result<ReliabilityReport> {
    let mut stmt = conn.prepare(&format!(
        "SELECT x.kind, SUM(x.count) FROM events x WHERE {SCOPE} GROUP BY x.kind"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    let events: HashMap<String, i64> = rows.collect::<rusqlite::Result<_>>()?;
    let count = |kind: &str| events.get(kind).copied().unwrap_or(0);
    let mut errors: Vec<ErrorStat> = events
        .iter()
        .filter_map(|(kind, count)| {
            kind.strip_prefix("error:").map(|name| ErrorStat {
                name: name.to_string(),
                count: *count,
            })
        })
        .collect();
    errors.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    Ok(ReliabilityReport {
        compactions_auto: count("compaction_auto"),
        compactions_manual: count("compaction_manual"),
        compactions_failed: count("compaction_failed"),
        retries: count("retry"),
        outcomes: Outcomes {
            succeeded: count("outcome_succeeded"),
            failed: count("outcome_failed"),
            interrupted: count("outcome_interrupted"),
        },
        errors,
    })
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorDetail {
    pub scope: String,
    pub name: String,
    pub message: String,
    pub count: i64,
}

pub fn error_details(conn: &Connection, scope: &Scope) -> rusqlite::Result<Vec<ErrorDetail>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT x.scope, x.type, x.message, SUM(x.count) FROM errors x WHERE {SCOPE} \
         GROUP BY x.scope, x.type, x.message ORDER BY 4 DESC, 2 LIMIT {TOP_ERRORS}"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        Ok(ErrorDetail {
            scope: row.get(0)?,
            name: row.get(1)?,
            message: row.get(2)?,
            count: row.get(3)?,
        })
    })?;
    rows.collect()
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextHealth {
    pub steps: i64,
    pub p50: f64,
    pub p95: f64,
    pub max: f64,
    pub near_limit: i64,
    pub near_limit_fraction: f64,
}

/// Context fill of every step with a known context window, in range.
pub fn context_health(conn: &Connection, scope: &Scope) -> rusqlite::Result<ContextHealth> {
    let mut merged = Histogram::default();
    for hist in histograms(conn, scope, Metric::CtxFill)?.values() {
        merged.merge(hist);
    }
    let mid = |bucket: Option<i64>| bucket.map_or(0.0, fill_bucket_mid);
    Ok(ContextHealth {
        steps: merged.total(),
        p50: mid(merged.percentile_bucket(0.5)),
        p95: mid(merged.percentile_bucket(0.95)),
        max: mid(merged.max_bucket()),
        near_limit: merged.count_at_least(NEAR_LIMIT_BUCKET),
        near_limit_fraction: NEAR_LIMIT_FRACTION,
    })
}
