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
/// the first count as waste. Only calls made inside the range are counted.
pub fn redundancy(conn: &Connection, scope: &Scope) -> rusqlite::Result<Vec<RedundancyStat>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT r.tool, SUM(r.n), SUM(CASE WHEN r.n >= 3 THEN r.n - 1 ELSE 0 END), \
         COUNT(DISTINCT CASE WHEN r.n >= 3 THEN r.service_id || ':' || r.session_id END) \
         FROM (SELECT x.service_id, x.session_id, x.tool, SUM(x.calls) AS n FROM repeats x \
         WHERE {SCOPE} GROUP BY x.service_id, x.session_id, x.tool, x.input_hash) r \
         GROUP BY r.tool HAVING SUM(CASE WHEN r.n >= 3 THEN r.n - 1 ELSE 0 END) > 0 \
         ORDER BY 3 DESC, 1 LIMIT 50"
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

    /// Two identical `ls` calls in each of two consecutive hours of one session.
    fn split_session() -> (rusqlite::Connection, i64, i64) {
        let hour = 3_600_000;
        let call = json!({"type": "tool", "id": "t", "name": "bash",
                          "state": {"status": "completed", "input": {"command": "ls"}},
                          "time": {"created": 1}});
        let step = |created: i64| {
            json!({"type": "assistant", "id": "a", "agent": "b", "model": {"id": "m", "providerID": "p"},
                   "time": {"created": created, "completed": created + 1},
                   "content": [call.clone(), call.clone()]})
        };
        let (conn, svc) = cache_with(&[("s", None, json!([step(hour), step(2 * hour)]))]);
        (conn, svc, hour)
    }

    #[test]
    fn repeats_outside_the_range_do_not_count() {
        // Given 2 identical calls at hour 1 and 2 more at hour 2
        let (conn, svc, hour) = split_session();
        // When only hour 2 is in range
        let scope = Scope::new(&[svc], Some(2 * hour), Some(3 * hour), None);
        // Then the 2 in-range calls are below the repeat threshold
        assert_eq!(redundancy(&conn, &scope).expect("redundancy"), []);
    }

    #[test]
    fn repeats_inside_the_range_add_up_across_hours() {
        let (conn, svc, hour) = split_session();
        let scope = Scope::new(&[svc], Some(hour), Some(3 * hour), None);
        let expected = RedundancyStat {
            tool: "bash".into(),
            calls: 4,
            repeated_calls: 3,
            sessions: 1,
        };
        assert_eq!(redundancy(&conn, &scope).expect("redundancy"), [expected]);
    }
}
