//! Session-level reads: the cost distribution and child counts for the live list.

use std::collections::HashMap;

use rusqlite::Connection;
use serde::Serialize;

use super::{percentile, Scope, SCOPE};

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCostStats {
    pub sessions: i64,
    pub p50: f64,
    pub p95: f64,
    pub max: f64,
}

/// Distribution of per-session cost (sum of usage cost in range).
pub fn session_costs(conn: &Connection, scope: &Scope) -> rusqlite::Result<SessionCostStats> {
    let mut stmt = conn.prepare(&format!(
        "SELECT SUM(x.cost) FROM usage x WHERE {SCOPE} GROUP BY x.service_id, x.session_id"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| row.get::<_, f64>(0))?;
    let mut costs: Vec<f64> = rows.collect::<rusqlite::Result<_>>()?;
    let p50 = percentile(&mut costs, 0.5).unwrap_or(0.0);
    let p95 = percentile(&mut costs, 0.95).unwrap_or(0.0);
    Ok(SessionCostStats {
        sessions: i64::try_from(costs.len()).unwrap_or(i64::MAX),
        p50,
        p95,
        max: costs.last().copied().unwrap_or(0.0),
    })
}

/// Number of cached child sessions per parent id, for the given parents.
pub fn child_counts(
    conn: &Connection,
    service_id: i64,
    parents: &[&str],
) -> rusqlite::Result<HashMap<String, i64>> {
    let mut stmt = conn
        .prepare_cached("SELECT COUNT(*) FROM session WHERE service_id = ?1 AND parent_id = ?2")?;
    parents
        .iter()
        .map(|parent| {
            let count = stmt.query_row(rusqlite::params![service_id, parent], |row| row.get(0))?;
            Ok(((*parent).to_string(), count))
        })
        .collect()
}
