//! Projects, merged across services by `project_id` (same repo, same id).

use std::collections::HashMap;
use std::path::Path;

use rusqlite::Connection;
use serde::Serialize;

use super::{json_ids, read_tokens, Scope, TokenTotals, SCOPE, TOKEN_SUMS};

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectOption {
    pub project_id: String,
    pub name: String,
    pub canonical: String,
    pub icon_url: Option<String>,
}

/// The project's name, falling back to the last component of its path.
pub fn display_name(name: Option<String>, canonical: &str) -> String {
    name.filter(|name| !name.is_empty()).unwrap_or_else(|| {
        Path::new(canonical).file_name().map_or_else(
            || canonical.to_string(),
            |base| base.to_string_lossy().into_owned(),
        )
    })
}

/// Known projects of the given services, one per `project_id`.
pub fn projects(
    conn: &Connection,
    service_ids: &[i64],
) -> rusqlite::Result<HashMap<String, ProjectOption>> {
    let mut stmt = conn.prepare(
        "SELECT project_id, name, canonical, icon_url FROM project \
         WHERE service_id IN (SELECT value FROM json_each(?1)) ORDER BY service_id",
    )?;
    let rows = stmt.query_map([json_ids(service_ids)], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Option<String>>(3)?,
        ))
    })?;
    let mut out: HashMap<String, ProjectOption> = HashMap::new();
    for row in rows {
        let (project_id, name, canonical, icon_url) = row?;
        let entry = out
            .entry(project_id.clone())
            .or_insert_with(|| ProjectOption {
                project_id,
                name: display_name(name.clone(), &canonical),
                canonical: canonical.clone(),
                icon_url: None,
            });
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            entry.name = name;
        }
        if entry.icon_url.is_none() {
            entry.icon_url = icon_url;
        }
    }
    Ok(out)
}

pub fn list_projects(
    conn: &Connection,
    service_ids: &[i64],
) -> rusqlite::Result<Vec<ProjectOption>> {
    let mut list: Vec<ProjectOption> = projects(conn, service_ids)?.into_values().collect();
    list.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.project_id.cmp(&b.project_id))
    });
    Ok(list)
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStat {
    pub project_id: String,
    pub name: String,
    pub canonical: String,
    pub icon_url: Option<String>,
    pub cost: f64,
    pub tokens: TokenTotals,
    pub steps: i64,
    pub sessions: i64,
}

pub fn project_stats(conn: &Connection, scope: &Scope) -> rusqlite::Result<Vec<ProjectStat>> {
    let known = projects(conn, scope.ids())?;
    let mut stmt = conn.prepare(&format!(
        "SELECT x.project_id, COALESCE(SUM(x.cost),0), {TOKEN_SUMS}, COALESCE(SUM(x.steps),0), \
         COUNT(DISTINCT x.service_id || ':' || x.session_id) FROM usage x WHERE {SCOPE} \
         GROUP BY x.project_id ORDER BY 2 DESC"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        Ok(ProjectStat {
            project_id: row.get(0)?,
            cost: row.get(1)?,
            tokens: read_tokens(row, 2)?,
            steps: row.get(7)?,
            sessions: row.get(8)?,
            ..ProjectStat::default()
        })
    })?;
    rows.map(|row| {
        let mut stat = row?;
        let option = known
            .get(&stat.project_id)
            .cloned()
            .unwrap_or_else(|| ProjectOption {
                name: stat.project_id.clone(),
                ..ProjectOption::default()
            });
        stat.name = option.name;
        stat.canonical = option.canonical;
        stat.icon_url = option.icon_url;
        Ok(stat)
    })
    .collect()
}
