//! The command calls of the live read dump (see `verify_tests`): each read
//! runs through `commands::read`, exactly as its Tauri command runs it.

use std::collections::BTreeMap;
use std::sync::Arc;

use rusqlite::Connection;
use serde::Serialize;
use serde_json::{json, Value};

use super::super::Engine;
use crate::api::client::{ApiClient, Http};
use crate::cache::read::{
    files, groups, json_ids, overview, projects, reliability, series, sessions as cached, skills,
    tools, Scope,
};
use crate::cache::{self, Cache};
use crate::commands::{read, RangeArgs};
use crate::service::{Service, ServiceDef};
use crate::sessions::{self, transcript, ListQuery};

/// Upper bound on pages, so a cursor that never ends fails the dump instead of hanging.
const MAX_PAGES: usize = 500;

fn value<T: Serialize>(result: crate::error::AppResult<T>) -> Value {
    serde_json::to_value(result.expect("read")).expect("serialize")
}

/// Every range command for `keys` over `[from, to)`, keyed by command name.
pub async fn range_reads(
    cache: &Arc<Cache>,
    keys: &[String],
    (from, to): (i64, i64),
    project: Option<&str>,
) -> Value {
    let args = || RangeArgs {
        services: keys.to_vec(),
        from: Some(from),
        to: Some(to),
        project: project.map(str::to_string),
    };
    let mut out = BTreeMap::new();
    macro_rules! call {
        ($name:literal, $args:expr, $query:expr) => {
            out.insert($name, value(read(cache.clone(), $args, $query).await));
        };
    }
    call!("get_overview", args(), overview::overview);
    call!("get_daily_series", args(), series::daily_series);
    call!("get_model_stats", args(), groups::model_stats);
    call!("get_agent_stats", args(), groups::agent_stats);
    call!("get_project_stats", args(), projects::project_stats);
    call!("get_hourly_activity", args(), series::hourly_activity);
    call!("get_tool_stats", args(), tools::tool_stats);
    call!("get_redundancy", args(), tools::redundancy);
    call!("get_skill_stats", args(), skills::skill_stats);
    call!("get_reliability", args(), reliability::reliability);
    call!("get_error_details", args(), reliability::error_details);
    call!("get_context_health", args(), reliability::context_health);
    call!("get_session_costs", args(), cached::session_costs);
    call!("get_file_stats", args(), files::file_stats);
    call!(
        "get_group_daily:model",
        args(),
        |c: &Connection, s: &Scope| { series::group_daily(c, s, series::GroupBy::Model) }
    );
    call!(
        "get_group_daily:agent",
        args(),
        |c: &Connection, s: &Scope| { series::group_daily(c, s, series::GroupBy::Agent) }
    );
    let unscoped = RangeArgs {
        from: None,
        to: None,
        project: None,
        ..args()
    };
    call!("list_projects", unscoped, |c: &Connection, s: &Scope| {
        projects::list_projects(c, s.ids())
    });
    json!(out)
}

pub const fn query(
    from: Option<i64>,
    project: Option<String>,
    parent_id: Option<String>,
    limit: usize,
) -> ListQuery {
    ListQuery {
        from,
        project,
        search: None,
        parent_id,
        cursor: None,
        limit,
    }
}

/// Pages `list_sessions` until the cursor runs out; returns the pages.
pub async fn page_sessions(
    cache: &Arc<Cache>,
    http: &Http,
    defs: &[ServiceDef],
    base: ListQuery,
) -> Vec<Value> {
    let mut pages = Vec::new();
    let mut cursor = None;
    while pages.len() < MAX_PAGES {
        let clients = defs
            .iter()
            .map(|def| {
                (
                    def.clone(),
                    ApiClient::connect(http, &def.target).expect("client"),
                )
            })
            .collect();
        let page_query = ListQuery {
            project: base.project.clone(),
            search: base.search.clone(),
            parent_id: base.parent_id.clone(),
            cursor,
            ..query(base.from, None, None, base.limit)
        };
        let page = sessions::list(cache.clone(), clients, page_query)
            .await
            .expect("list_sessions");
        cursor = page.cursor.clone();
        pages.push(serde_json::to_value(&page).expect("serialize"));
        if cursor.is_none() {
            break;
        }
    }
    pages
}

/// Pages `get_session_messages` to the end with the given limit.
pub async fn page_messages(http: &Http, def: &ServiceDef, id: &str, limit: usize) -> Vec<Value> {
    let client = ApiClient::connect(http, &def.target).expect("client");
    let mut pages = Vec::new();
    let mut cursor: Option<String> = None;
    while pages.len() < MAX_PAGES {
        let page = transcript::messages(&client, id, cursor.as_deref(), limit)
            .await
            .expect("messages");
        cursor = page.cursor.clone();
        pages.push(serde_json::to_value(&page).expect("serialize"));
        if cursor.is_none() {
            break;
        }
    }
    pages
}

/// Top project by cached session count, and the root with the most steps.
pub fn busiest(conn: &Connection, ids: &[i64]) -> (Option<String>, Option<String>) {
    let ids = json_ids(ids);
    let first = |sql: &str| conn.query_row(sql, [&ids], |row| row.get(0)).ok();
    let project = first(
        "SELECT project_id FROM session WHERE service_id IN (SELECT value FROM json_each(?1)) \
         GROUP BY project_id ORDER BY COUNT(*) DESC, project_id LIMIT 1",
    );
    let root = first(
        "SELECT u.session_id FROM usage u JOIN session s USING(service_id, session_id) \
         WHERE u.service_id IN (SELECT value FROM json_each(?1)) AND s.is_root \
         GROUP BY u.session_id ORDER BY SUM(u.steps) DESC LIMIT 1",
    );
    (project, root)
}

/// `list_services` without starting the background workers: the registry's
/// definitions, a health check each, and the cache summaries.
pub async fn services(engine: &Arc<Engine>, conn: &Connection) -> Value {
    let defs = engine
        .registry
        .definitions(&cache::cached_keys(conn).expect("keys"));
    for def in &defs {
        engine.check_health(def).await;
    }
    let summaries = cache::service_summaries(conn).expect("summaries");
    let list: Vec<Service> = defs
        .iter()
        .map(|def| {
            let (count, last) = summaries.get(&def.key).copied().unwrap_or((0, None));
            Service::new(def, engine.registry.runtime(&def.key), last, count)
        })
        .collect();
    json!(list)
}

/// `(serviceKey, id)` of the first listed row that has children.
pub fn first_with_children(pages: &[Value]) -> Option<(String, String)> {
    let text = |row: &Value, key: &str| row[key].as_str().unwrap_or_default().to_string();
    pages
        .iter()
        .flat_map(|page| page["rows"].as_array().cloned().unwrap_or_default())
        .find(|row| row["childCount"].as_i64().unwrap_or(0) > 0)
        .map(|row| (text(&row, "serviceKey"), text(&row, "id")))
}
