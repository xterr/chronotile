//! Live session browser: the merged list and the transcript view. Nothing
//! here is cached; rows come from the API on every view, and only child
//! counts and project names are looked up in the cache.

pub mod merge;
pub mod running;
pub mod transcript;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde::Serialize;

use crate::api::client::ApiClient;
use crate::api::types::SessionInfo;
use crate::cache::read::{projects, sessions as cached};
use crate::cache::{self, Cache};
use crate::error::{blocking, AppResult};
use crate::service::ServiceDef;
use merge::{decode_cursor, merge_page, CursorMap, Listing};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRow {
    pub service_key: String,
    pub service_name: String,
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub project_id: String,
    pub project_name: String,
    pub directory: String,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub cost: f64,
    pub tokens: i64,
    pub outcome: Option<String>,
    pub time_created: i64,
    pub time_updated: i64,
    pub child_count: i64,
    /// Net lines changed, from the cache; `None` until synced or when the
    /// session changed no files.
    pub churn: Option<cached::ChurnView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionPage {
    pub rows: Vec<SessionRow>,
    pub cursor: Option<String>,
}

/// Filters of `list_sessions`.
pub struct ListQuery {
    pub from: Option<i64>,
    pub project: Option<String>,
    pub search: Option<String>,
    pub parent_id: Option<String>,
    pub cursor: Option<String>,
    pub limit: usize,
}

/// Cache lookups that decorate a row: project names, child counts, churn.
#[derive(Default)]
struct Decorations {
    projects: HashMap<String, String>,
    children: HashMap<String, i64>,
    churn: HashMap<String, cached::ChurnView>,
}

fn row(def: &ServiceDef, info: SessionInfo, decorations: &Decorations) -> SessionRow {
    let directory = info.location.map(|l| l.directory).unwrap_or_default();
    let project_name = decorations
        .projects
        .get(&info.project_id)
        .cloned()
        .unwrap_or_else(|| {
            Path::new(&directory).file_name().map_or_else(
                || info.project_id.clone(),
                |name| name.to_string_lossy().into_owned(),
            )
        });
    SessionRow {
        service_key: def.key.clone(),
        service_name: def.name.clone(),
        child_count: decorations.children.get(&info.id).copied().unwrap_or(0),
        churn: decorations.churn.get(&info.id).copied(),
        title: info.title.unwrap_or_default(),
        model: info.model.filter(|m| !m.id.is_empty()).map(|m| m.label()),
        tokens: info.tokens.map_or(0, |t| t.total()),
        cost: info.cost.unwrap_or(0.0),
        time_created: info.time.created,
        time_updated: info.time.updated,
        id: info.id,
        parent_id: info.parent_id,
        project_id: info.project_id,
        project_name,
        directory,
        agent: info.agent,
        outcome: info.outcome,
    }
}

async fn decorations(cache: Arc<Cache>, key: String, ids: Vec<String>) -> AppResult<Decorations> {
    blocking(move || {
        let conn = cache.connect()?;
        let Some(service_id) = cache::find_service_id(&conn, &key)? else {
            return Ok(Decorations::default());
        };
        let projects = projects::projects(&conn, &[service_id])?
            .into_iter()
            .map(|(id, option)| (id, option.name))
            .collect();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let children = cached::child_counts(&conn, service_id, &refs)?;
        let churn = cached::churn(&conn, service_id, &refs)?;
        Ok(Decorations {
            projects,
            children,
            churn,
        })
    })
    .await
}

/// One page of the merged, newest-first session list.
pub async fn list(
    cache: Arc<Cache>,
    services: Vec<(ServiceDef, ApiClient)>,
    query: ListQuery,
) -> AppResult<SessionPage> {
    let cursor = match query.cursor.as_deref().filter(|c| !c.is_empty()) {
        Some(raw) => decode_cursor(raw)?,
        None => CursorMap::new(),
    };
    let sources: Vec<(String, Listing<'_>)> = services
        .iter()
        .map(|(def, client)| {
            let listing = Listing {
                client,
                parent_id: query.parent_id.as_deref(),
                project: query.project.as_deref(),
                search: query.search.as_deref().filter(|s| !s.trim().is_empty()),
            };
            (def.key.clone(), listing)
        })
        .collect();
    let (merged, next) = merge_page(&sources, &cursor, query.limit, query.from).await;
    let rows = to_rows(cache, &services, merged).await?;
    Ok(SessionPage { rows, cursor: next })
}

/// Maps API sessions, tagged with their service key, to decorated rows in
/// the same order (sessions of unknown services are skipped).
async fn to_rows(
    cache: Arc<Cache>,
    services: &[(ServiceDef, ApiClient)],
    sessions: Vec<(String, SessionInfo)>,
) -> AppResult<Vec<SessionRow>> {
    let mut by_service: HashMap<String, Decorations> = HashMap::new();
    for (def, _) in services {
        let ids: Vec<String> = sessions
            .iter()
            .filter(|(key, _)| *key == def.key)
            .map(|(_, info)| info.id.clone())
            .collect();
        if !ids.is_empty() {
            by_service.insert(
                def.key.clone(),
                decorations(cache.clone(), def.key.clone(), ids).await?,
            );
        }
    }
    let empty = Decorations::default();
    Ok(sessions
        .into_iter()
        .filter_map(|(key, info)| {
            let (def, _) = services.iter().find(|(def, _)| def.key == key)?;
            Some(row(def, info, by_service.get(&key).unwrap_or(&empty)))
        })
        .collect())
}
