//! Overview cards. Totals include compaction usage (it is real spend).

use std::collections::HashSet;

use rusqlite::Connection;
use serde::Serialize;

use super::{local_date, read_tokens, Scope, TokenTotals, SCOPE, TOKEN_SUMS};

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub cost: f64,
    pub cache_savings: f64,
    pub tokens: TokenTotals,
    pub steps: i64,
    pub prompts: i64,
    pub sessions: i64,
    pub active_days: i64,
    pub models_used: i64,
    pub tool_calls: i64,
}

/// Savings from cache reads minus the premium paid for cache writes, at the
/// service's base model rates ($/M tokens); 0 for models without a rate.
const CACHE_SAVINGS: &str = "COALESCE(SUM(\
     x.tok_cache_read * (COALESCE(r.input,0) - COALESCE(r.cache_read,0)) / 1e6 \
     - x.tok_cache_write * (COALESCE(r.cache_write,0) - COALESCE(r.input,0)) / 1e6),0)";

const RATE_JOIN: &str = "LEFT JOIN model_rate r ON r.service_id = x.service_id \
     AND r.provider = x.provider AND r.model = x.model";

pub fn overview(conn: &Connection, scope: &Scope) -> rusqlite::Result<Overview> {
    let mut overview = conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(x.cost),0), {TOKEN_SUMS}, COALESCE(SUM(x.steps),0), \
             COUNT(DISTINCT x.service_id || ':' || x.session_id), \
             COUNT(DISTINCT CASE WHEN x.model <> '' THEN x.provider || '/' || x.model END), \
             {CACHE_SAVINGS} FROM usage x {RATE_JOIN} WHERE {SCOPE}"
        ),
        scope.params(),
        |row| {
            Ok(Overview {
                cost: row.get(0)?,
                tokens: read_tokens(row, 1)?,
                steps: row.get(6)?,
                sessions: row.get(7)?,
                models_used: row.get(8)?,
                cache_savings: row.get(9)?,
                ..Overview::default()
            })
        },
    )?;
    overview.prompts = conn.query_row(
        &format!("SELECT COALESCE(SUM(x.count),0) FROM prompts x WHERE {SCOPE}"),
        scope.params(),
        |row| row.get(0),
    )?;
    overview.tool_calls = conn.query_row(
        &format!("SELECT COALESCE(SUM(x.calls),0) FROM tools x WHERE {SCOPE}"),
        scope.params(),
        |row| row.get(0),
    )?;
    let mut stmt = conn.prepare(&format!(
        "SELECT DISTINCT x.hour FROM usage x WHERE {SCOPE}"
    ))?;
    let hours = stmt.query_map(scope.params(), |row| row.get::<_, i64>(0))?;
    let mut days = HashSet::new();
    for hour in hours {
        days.extend(local_date(hour?));
    }
    overview.active_days = i64::try_from(days.len()).unwrap_or(i64::MAX);
    Ok(overview)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::read::test_support::cache_with;
    use serde_json::json;

    #[test]
    fn overview_sums_usage_prompts_and_tools() {
        let step = |created: i64| {
            json!({"type": "assistant", "id": "a", "agent": "build", "model": {"id": "m", "providerID": "p"},
                   "time": {"created": created, "completed": created + 1}, "cost": 0.25,
                   "tokens": {"input": 1, "output": 2, "reasoning": 3, "cache": {"read": 4, "write": 5}},
                   "content": [{"type": "tool", "id": "t", "name": "bash",
                                "state": {"status": "completed", "input": {}}, "time": {"created": created}}]})
        };
        let (conn, svc) = cache_with(&[
            (
                "root",
                None,
                json!([{"type": "user", "id": "u", "time": {"created": 10}, "text": "t"}, step(20)]),
            ),
            (
                "child",
                Some("root"),
                json!([{"type": "user", "id": "u", "time": {"created": 30}, "text": "t"}, step(40)]),
            ),
        ]);
        let result = overview(&conn, &Scope::new(&[svc], None, None, None)).expect("overview");
        assert_eq!(
            (
                result.steps,
                result.prompts,
                result.sessions,
                result.tool_calls
            ),
            (2, 1, 2, 2)
        );
        assert!((result.cost - 0.5).abs() < 1e-12);
        assert_eq!(result.tokens.reasoning, 6);
    }
}
