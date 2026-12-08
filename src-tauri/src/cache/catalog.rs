//! Per-service catalog rows: project names/icons and base model rates.

use rusqlite::{params, Connection};

use super::write::begin;
use crate::api::types::{ModelInfo, Project};

pub fn upsert_projects(
    conn: &mut Connection,
    service_id: i64,
    projects: &[Project],
) -> rusqlite::Result<()> {
    let tx = begin(conn)?;
    {
        let mut stmt = tx.prepare_cached(
            "INSERT INTO project(service_id, project_id, name, canonical, icon_url) \
             VALUES(?1, ?2, ?3, ?4, ?5) ON CONFLICT(service_id, project_id) DO UPDATE SET \
             name = excluded.name, canonical = excluded.canonical, icon_url = excluded.icon_url",
        )?;
        for project in projects {
            let icon = project.icon.as_ref().and_then(|icon| icon.url.as_deref());
            let name = project.name.as_deref().filter(|name| !name.is_empty());
            stmt.execute(params![
                service_id,
                project.id,
                name,
                project.canonical,
                icon
            ])?;
        }
    }
    tx.commit()
}

/// Stores the base (untiered) rate of every model, in $ per million tokens.
pub fn replace_model_rates(
    conn: &mut Connection,
    service_id: i64,
    models: &[ModelInfo],
) -> rusqlite::Result<()> {
    let tx = begin(conn)?;
    tx.execute("DELETE FROM model_rate WHERE service_id = ?1", [service_id])?;
    {
        let mut stmt = tx.prepare_cached(
            "INSERT OR REPLACE INTO model_rate VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for model in models {
            let base = model
                .cost
                .iter()
                .find(|cost| cost.tier.is_none())
                .or_else(|| model.cost.first());
            let (input, output, read, write) = base.map_or((0.0, 0.0, 0.0, 0.0), |c| {
                (c.input, c.output, c.cache.read, c.cache.write)
            });
            stmt.execute(params![
                service_id,
                model.provider_id,
                model.id,
                input,
                output,
                read,
                write,
                model.limit.context
            ])?;
        }
    }
    tx.commit()
}
