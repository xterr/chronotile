//! Tool usage and redundant (repeated identical) calls.

use rusqlite::Connection;
use serde::Serialize;

use super::{histograms, Scope, SCOPE};
use crate::hist::log_bucket_mid;
use crate::sync::facts::Metric;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStat {
    pub tool: String,
    pub calls: i64,
    pub succeeded: i64,
    pub failed: i64,
    pub unfinished: i64,
    pub p50_duration_ms: Option<f64>,
    pub p95_duration_ms: Option<f64>,
    pub total_duration_ms: i64,
}

pub fn tool_stats(conn: &Connection, scope: &Scope) -> rusqlite::Result<Vec<ToolStat>> {
    let durations = histograms(conn, scope, Metric::ToolMs)?;
    let mut stmt = conn.prepare(&format!(
        "SELECT x.tool, SUM(x.calls), SUM(x.succeeded), SUM(x.failed), SUM(x.unfinished), \
         SUM(x.total_ms) FROM tools x WHERE {SCOPE} GROUP BY x.tool ORDER BY 2 DESC, 1"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        let tool: String = row.get(0)?;
        let hist = durations.get(&tool);
        let percentile = |p: f64| {
            hist.and_then(|h| h.percentile_bucket(p))
                .map(log_bucket_mid)
        };
        Ok(ToolStat {
            p50_duration_ms: percentile(0.5),
            p95_duration_ms: percentile(0.95),
            tool,
            calls: row.get(1)?,
            succeeded: row.get(2)?,
            failed: row.get(3)?,
            unfinished: row.get(4)?,
            total_duration_ms: row.get(5)?,
        })
    })?;
    rows.collect()
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RedundancyStat {
    pub tool: String,
    pub calls: i64,
    pub repeated_calls: i64,
    pub sessions: i64,
}

/// A call repeated three or more times with identical input inside one
/// session is the signal for an agent stuck in a loop; only the calls beyond
/// the first count as waste. Repeats are per session, so the range selects
/// the sessions that called tools inside it.
pub fn redundancy(conn: &Connection, scope: &Scope) -> rusqlite::Result<Vec<RedundancyStat>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT r.tool, SUM(r.calls), SUM(CASE WHEN r.calls >= 3 THEN r.calls - 1 ELSE 0 END), \
         COUNT(DISTINCT CASE WHEN r.calls >= 3 THEN r.service_id || ':' || r.session_id END) \
         FROM repeats r WHERE EXISTS (SELECT 1 FROM tools x WHERE x.service_id = r.service_id \
         AND x.session_id = r.session_id AND x.tool = r.tool AND {SCOPE}) \
         GROUP BY r.tool HAVING SUM(CASE WHEN r.calls >= 3 THEN r.calls - 1 ELSE 0 END) > 0 \
         ORDER BY 3 DESC LIMIT 50"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        Ok(RedundancyStat {
            tool: row.get(0)?,
            calls: row.get(1)?,
            repeated_calls: row.get(2)?,
            sessions: row.get(3)?,
        })
    })?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::read::test_support::cache_with;
    use serde_json::json;

    #[test]
    fn three_identical_calls_count_two_as_repeated() {
        let call = |cmd: &str| {
            json!({"type": "tool", "id": "t", "name": "bash",
                   "state": {"status": "completed", "input": {"command": cmd}},
                   "time": {"created": 1, "ran": 2, "completed": 12}})
        };
        let (conn, svc) = cache_with(&[(
            "s",
            None,
            json!([{"type": "assistant", "id": "a", "agent": "b", "model": {"id": "m", "providerID": "p"},
                    "time": {"created": 1, "completed": 20},
                    "content": [call("ls"), call("ls"), call("ls"), call("pwd")]}]),
        )]);
        let scope = Scope::new(&[svc], None, None, None);
        let stats = redundancy(&conn, &scope).expect("redundancy");
        assert_eq!(
            stats,
            [RedundancyStat {
                tool: "bash".into(),
                calls: 4,
                repeated_calls: 2,
                sessions: 1
            }]
        );
        let tools = tool_stats(&conn, &scope).expect("tools");
        assert_eq!((tools[0].calls, tools[0].total_duration_ms), (4, 40));
        let p50 = tools[0].p50_duration_ms.expect("p50");
        assert!((p50 - 10.0).abs() / 10.0 < 0.025);
    }
}
