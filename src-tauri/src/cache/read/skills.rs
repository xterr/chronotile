//! Skill loads: by the agent (the `skill` tool) or by the user (attachments
//! and activations).

use rusqlite::Connection;
use serde::Serialize;

use super::{Scope, SCOPE};

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillStat {
    pub skill: String,
    pub loads: i64,
    pub by_agent: i64,
    pub by_user: i64,
    pub sessions: i64,
    pub projects: i64,
    pub first_used: i64,
    pub last_used: i64,
}

pub fn skill_stats(conn: &Connection, scope: &Scope) -> rusqlite::Result<Vec<SkillStat>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT x.skill, SUM(x.by_agent + x.by_user), SUM(x.by_agent), SUM(x.by_user), \
         COUNT(DISTINCT x.service_id || ':' || x.session_id), COUNT(DISTINCT x.project_id), \
         MIN(x.first_ts), MAX(x.last_ts) FROM skills x WHERE {SCOPE} \
         GROUP BY x.skill ORDER BY 2 DESC, 1"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        Ok(SkillStat {
            skill: row.get(0)?,
            loads: row.get(1)?,
            by_agent: row.get(2)?,
            by_user: row.get(3)?,
            sessions: row.get(4)?,
            projects: row.get(5)?,
            first_used: row.get(6)?,
            last_used: row.get(7)?,
        })
    })?;
    rows.collect()
}
