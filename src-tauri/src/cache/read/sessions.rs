//! Session-level reads: the cost distribution, and child counts and churn
//! for the live list.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension};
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

/// Net lines changed by one session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChurnView {
    pub files: i64,
    pub additions: i64,
    pub deletions: i64,
}

/// Cached churn of the given sessions (those without any are absent).
pub fn churn(
    conn: &Connection,
    service_id: i64,
    sessions: &[&str],
) -> rusqlite::Result<HashMap<String, ChurnView>> {
    let mut stmt = conn.prepare_cached(
        "SELECT COUNT(*), COALESCE(SUM(additions),0), COALESCE(SUM(deletions),0) FROM churn \
         WHERE service_id = ?1 AND session_id = ?2 HAVING COUNT(*) > 0",
    )?;
    let mut out = HashMap::new();
    for session in sessions {
        let found = stmt
            .query_row(rusqlite::params![service_id, session], |row| {
                Ok(ChurnView {
                    files: row.get(0)?,
                    additions: row.get(1)?,
                    deletions: row.get(2)?,
                })
            })
            .optional()?;
        if let Some(view) = found {
            out.insert((*session).to_string(), view);
        }
    }
    Ok(out)
}

/// Net change summed over root sessions (a parent's snapshots already
/// include what its subagents changed); `files` counts each project file once.
#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChurnTotals {
    pub sessions: i64,
    pub files: i64,
    pub additions: i64,
    pub deletions: i64,
}

pub fn churn_totals(conn: &Connection, scope: &Scope) -> rusqlite::Result<ChurnTotals> {
    conn.query_row(
        &format!(
            "SELECT COUNT(DISTINCT x.service_id || '/' || x.session_id), \
             COUNT(DISTINCT x.project_id || '/' || x.path), COALESCE(SUM(x.additions),0), \
             COALESCE(SUM(x.deletions),0) FROM churn x JOIN session s \
             ON s.service_id = x.service_id AND s.session_id = x.session_id \
             WHERE {SCOPE} AND s.is_root = 1"
        ),
        scope.params(),
        |row| {
            Ok(ChurnTotals {
                sessions: row.get(0)?,
                files: row.get(1)?,
                additions: row.get(2)?,
                deletions: row.get(3)?,
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::cache::{schema, service_id, write};
    use crate::sync::facts::{Churn, SessionFacts};

    fn session_with(
        conn: &mut Connection,
        svc: i64,
        (id, parent): (&str, Option<&str>),
        files: &[(&str, i64, i64)],
    ) {
        let info = serde_json::from_value(serde_json::json!({
            "id": id, "parentID": parent, "projectID": "prj", "time": {"created": 1, "updated": 2}
        }))
        .expect("session fixture");
        let facts = SessionFacts {
            churn: Some(Churn {
                hour: 0,
                files: files
                    .iter()
                    .map(|(path, add, del)| ((*path).to_string(), (*add, *del)))
                    .collect::<BTreeMap<_, _>>(),
            }),
            ..SessionFacts::default()
        };
        write::replace_session(conn, svc, &info, &facts).expect("replace");
    }

    #[test]
    fn totals_count_root_sessions_and_each_file_once() {
        // Given two root sessions sharing a file, and a child whose changes
        // its parent's snapshots already include
        let mut conn = Connection::open_in_memory().expect("memory db");
        schema::init(&mut conn).expect("schema");
        let svc = service_id(&conn, "file:/svc").expect("service");
        session_with(
            &mut conn,
            svc,
            ("r1", None),
            &[("a.rs", 10, 2), ("b.rs", 1, 0)],
        );
        session_with(&mut conn, svc, ("r2", None), &[("a.rs", 5, 5)]);
        session_with(&mut conn, svc, ("c1", Some("r1")), &[("a.rs", 7, 0)]);
        // When the totals and one session's churn are read
        let totals = churn_totals(&conn, &Scope::new(&[svc], None, None, None)).expect("totals");
        let views = churn(&conn, svc, &["r1", "none"]).expect("churn");
        // Then
        assert_eq!(
            (
                totals.sessions,
                totals.files,
                totals.additions,
                totals.deletions
            ),
            (2, 2, 16, 7)
        );
        assert_eq!(
            views.get("r1"),
            Some(&ChurnView {
                files: 2,
                additions: 11,
                deletions: 2
            })
        );
        assert!(!views.contains_key("none"));
    }
}
