//! How often sessions waited on the user, and how long a reply took. Only
//! recorded live, so the range starts when Chronotile first saw a request.

use std::collections::HashMap;

use rusqlite::Connection;
use serde::Serialize;

use super::projects::{display_name, projects};
use super::{Scope, SCOPE};
use crate::hist::{log_bucket_mid, Histogram};

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAttention {
    pub project_id: String,
    pub name: String,
    pub permissions: i64,
    pub questions: i64,
    pub p50_wait_ms: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttentionStats {
    pub permissions: i64,
    pub questions: i64,
    /// Permission requests answered "reject".
    pub rejected: i64,
    /// Permission requests answered "always".
    pub always: i64,
    /// Questions dismissed without an answer.
    pub cancelled: i64,
    pub p50_wait_ms: Option<f64>,
    pub p90_wait_ms: Option<f64>,
    /// Busiest first.
    pub projects: Vec<ProjectAttention>,
}

#[derive(Default)]
struct ProjectAgg {
    permissions: i64,
    questions: i64,
    waits: Histogram,
}

fn wait(hist: &Histogram, p: f64) -> Option<f64> {
    hist.percentile_bucket(p).map(log_bucket_mid)
}

pub fn attention_stats(conn: &Connection, scope: &Scope) -> rusqlite::Result<AttentionStats> {
    let mut stmt = conn.prepare(&format!(
        "SELECT x.project_id, x.kind, x.outcome, x.bucket, SUM(x.count) FROM attention x \
         WHERE {SCOPE} GROUP BY 1, 2, 3, 4"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, i64>(4)?,
        ))
    })?;
    let mut stats = AttentionStats::default();
    let mut waits = Histogram::default();
    let mut by_project: HashMap<String, ProjectAgg> = HashMap::new();
    for row in rows {
        let (project, kind, outcome, bucket, count) = row?;
        let agg = by_project.entry(project).or_default();
        match kind.as_str() {
            "permission" => {
                stats.permissions += count;
                agg.permissions += count;
            }
            "question" => {
                stats.questions += count;
                agg.questions += count;
            }
            _ => continue,
        }
        match outcome.as_str() {
            "reject" => stats.rejected += count,
            "always" => stats.always += count,
            "cancelled" => stats.cancelled += count,
            _ => {}
        }
        if bucket >= 0 {
            waits.add(bucket, count);
            agg.waits.add(bucket, count);
        }
    }
    stats.p50_wait_ms = wait(&waits, 0.5);
    stats.p90_wait_ms = wait(&waits, 0.9);
    let names = projects(conn, scope.ids())?;
    stats.projects = by_project
        .into_iter()
        .map(|(project_id, agg)| ProjectAttention {
            name: names.get(&project_id).map_or_else(
                || display_name(None, &project_id),
                |option| option.name.clone(),
            ),
            permissions: agg.permissions,
            questions: agg.questions,
            p50_wait_ms: wait(&agg.waits, 0.5),
            project_id,
        })
        .collect();
    stats.projects.sort_by(|a, b| {
        (b.permissions + b.questions)
            .cmp(&(a.permissions + a.questions))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::write::{record_attention, AttentionRecord};
    use crate::cache::{schema, service_id};
    use crate::hist::log_bucket;

    #[test]
    fn requests_are_counted_by_kind_outcome_and_project_with_their_wait() {
        // Given two permission requests and a question in one project, one
        // permission in another, and one of them with an unknown wait
        let mut conn = Connection::open_in_memory().expect("memory db");
        schema::init(&mut conn).expect("schema");
        let svc = service_id(&conn, "file:/svc").expect("service");
        let mut record = |project: &str, kind: &str, outcome: &str, wait_ms: Option<f64>| {
            let record = AttentionRecord {
                session_id: "s",
                project_id: project,
                hour: 0,
                kind,
                outcome,
                bucket: wait_ms.map_or(-1, log_bucket),
            };
            record_attention(&mut conn, svc, &record).expect("record");
        };
        record("p1", "permission", "once", Some(2_000.0));
        record("p1", "permission", "reject", Some(2_000.0));
        record("p1", "question", "answered", Some(60_000.0));
        record("p2", "permission", "always", None);
        // When the stats are read
        let stats = attention_stats(&conn, &Scope::new(&[svc], None, None, None)).expect("stats");
        // Then counts split by kind and outcome, and waits skip the unknown one
        assert_eq!((stats.permissions, stats.questions), (3, 1));
        assert_eq!((stats.rejected, stats.always, stats.cancelled), (1, 1, 0));
        let p50 = stats.p50_wait_ms.expect("p50");
        assert!((p50 - 2_000.0).abs() / 2_000.0 < 0.03, "p50 {p50}");
        assert_eq!(stats.projects[0].project_id, "p1");
        assert_eq!(stats.projects[0].permissions, 2);
        assert_eq!(stats.projects[1].p50_wait_ms, None);
    }

    #[test]
    fn a_removed_service_records_nothing() {
        let mut conn = Connection::open_in_memory().expect("memory db");
        schema::init(&mut conn).expect("schema");
        let record = AttentionRecord {
            session_id: "s",
            project_id: "p",
            hour: 0,
            kind: "permission",
            outcome: "once",
            bucket: 1,
        };
        record_attention(&mut conn, 42, &record).expect("record");
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM attention", [], |row| row.get(0))
            .expect("count");
        assert_eq!(rows, 0);
    }
}
