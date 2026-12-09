//! `#[tauri::command]` wrappers. The webview passes top-level camelCase
//! keys (`{services, from, to, project}`), so each command takes them as
//! individual parameters; that is why the range commands have five.

use std::sync::Arc;

use rusqlite::Connection;
use tauri::State;

use crate::cache::read::{
    attention, files, groups, overview, projects, reliability, series, sessions as cached, skills,
    tools, Scope,
};
use crate::cache::{self, Cache};
use crate::error::{blocking, AppError, AppResult};
use crate::service::store::ManualEntry;
use crate::service::Service;
use crate::sessions::running::{self, JobView};
use crate::sessions::transcript::{self, MessagePage};
use crate::sessions::{self, ListQuery, SessionPage};
use crate::snapshot::{self, TraySnapshot};
use crate::sync::Engine;

pub struct AppState {
    pub engine: Arc<Engine>,
}

/// The shared `{services, from, to, project}` arguments.
pub struct RangeArgs {
    pub services: Vec<String>,
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub project: Option<String>,
}

/// Runs a cache read for the services' cached ids (unknown keys match nothing).
pub(crate) async fn read<T, F>(cache: Arc<Cache>, args: RangeArgs, query: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Connection, &Scope) -> rusqlite::Result<T> + Send + 'static,
{
    blocking(move || {
        let conn = cache.connect()?;
        let ids = cache::service_ids(&conn, &args.services)?;
        let scope = Scope::new(&ids, args.from, args.to, args.project);
        Ok(query(&conn, &scope)?)
    })
    .await
}

/// One analytics command per page query; all share the range arguments.
macro_rules! range_command {
    ($name:ident, $output:ty, $query:path) => {
        #[tauri::command]
        pub async fn $name(
            state: State<'_, AppState>,
            services: Vec<String>,
            from: Option<i64>,
            to: Option<i64>,
            project: Option<String>,
        ) -> AppResult<$output> {
            let args = RangeArgs {
                services,
                from,
                to,
                project,
            };
            read(state.engine.cache(), args, $query).await
        }
    };
}

range_command!(get_overview, overview::Overview, overview::overview);
range_command!(
    get_daily_series,
    Vec<series::DailyPoint>,
    series::daily_series
);
range_command!(get_model_stats, Vec<groups::GroupStat>, groups::model_stats);
range_command!(get_agent_stats, Vec<groups::GroupStat>, groups::agent_stats);
range_command!(
    get_project_stats,
    Vec<projects::ProjectStat>,
    projects::project_stats
);
range_command!(
    get_hourly_activity,
    Vec<series::HourlyCell>,
    series::hourly_activity
);
range_command!(get_tool_stats, Vec<tools::ToolStat>, tools::tool_stats);
range_command!(
    get_redundancy,
    Vec<tools::RedundancyStat>,
    tools::redundancy
);
range_command!(get_skill_stats, Vec<skills::SkillStat>, skills::skill_stats);
range_command!(
    get_reliability,
    reliability::ReliabilityReport,
    reliability::reliability
);
range_command!(
    get_error_details,
    Vec<reliability::ErrorDetail>,
    reliability::error_details
);
range_command!(
    get_context_health,
    reliability::ContextHealth,
    reliability::context_health
);
range_command!(
    get_session_costs,
    cached::SessionCostStats,
    cached::session_costs
);
range_command!(get_file_stats, Vec<files::FileStat>, files::file_stats);
range_command!(get_churn_totals, cached::ChurnTotals, cached::churn_totals);
range_command!(
    get_attention_stats,
    attention::AttentionStats,
    attention::attention_stats
);

#[tauri::command]
pub async fn get_group_daily(
    state: State<'_, AppState>,
    services: Vec<String>,
    from: Option<i64>,
    to: Option<i64>,
    project: Option<String>,
    group_by: series::GroupBy,
) -> AppResult<Vec<series::GroupDailyPoint>> {
    let args = RangeArgs {
        services,
        from,
        to,
        project,
    };
    read(state.engine.cache(), args, move |conn, scope| {
        series::group_daily(conn, scope, group_by)
    })
    .await
}

#[tauri::command]
pub async fn list_projects(
    state: State<'_, AppState>,
    services: Vec<String>,
) -> AppResult<Vec<projects::ProjectOption>> {
    let args = RangeArgs {
        services,
        from: None,
        to: None,
        project: None,
    };
    read(state.engine.cache(), args, |conn, scope| {
        projects::list_projects(conn, scope.ids())
    })
    .await
}

#[tauri::command]
pub async fn list_services(state: State<'_, AppState>) -> AppResult<Vec<Service>> {
    state.engine.services().await
}

/// Adds a registration file (`path`) or a remote service (`url` + `password`).
#[tauri::command]
pub async fn add_service(
    state: State<'_, AppState>,
    path: Option<String>,
    url: Option<String>,
    password: Option<String>,
) -> AppResult<Service> {
    let entry = match (
        path.filter(|p| !p.trim().is_empty()),
        url.filter(|u| !u.trim().is_empty()),
    ) {
        (Some(path), None) => {
            let path = std::path::PathBuf::from(path.trim());
            if !path.is_absolute() || !path.is_file() {
                return Err(AppError::Invalid(format!(
                    "{} is not a file",
                    path.display()
                )));
            }
            ManualEntry::File { path }
        }
        (None, Some(url)) => {
            let url = url.trim().trim_end_matches('/').to_string();
            crate::api::client::base_url(&url)?;
            ManualEntry::Remote {
                url,
                password: password.unwrap_or_default(),
            }
        }
        _ => {
            return Err(AppError::Invalid(
                "give either a registration file or a URL".to_string(),
            ))
        }
    };
    state.engine.add(entry).await
}

#[tauri::command]
pub async fn remove_service(state: State<'_, AppState>, key: String) -> AppResult<()> {
    state.engine.remove(&key).await
}

#[tauri::command]
pub async fn refresh(state: State<'_, AppState>) -> AppResult<()> {
    state.engine.refresh_all().await
}

#[tauri::command]
pub async fn rebuild_service(state: State<'_, AppState>, key: String) -> AppResult<()> {
    state.engine.rebuild(&key).await
}

// The parameters mirror the webview's top-level invoke keys one to one.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn list_sessions(
    state: State<'_, AppState>,
    services: Vec<String>,
    from: Option<i64>,
    project: Option<String>,
    search: Option<String>,
    parent_id: Option<String>,
    cursor: Option<String>,
    limit: usize,
) -> AppResult<SessionPage> {
    let clients = state.engine.clients(&services).await?;
    let query = ListQuery {
        from,
        project,
        search,
        parent_id,
        cursor,
        limit,
    };
    sessions::list(state.engine.cache(), clients, query).await
}

#[tauri::command]
pub async fn get_session_messages(
    state: State<'_, AppState>,
    service_key: String,
    session_id: String,
    cursor: Option<String>,
    limit: usize,
) -> AppResult<MessagePage> {
    let client = state.engine.client(&service_key).await?;
    transcript::messages(&client, &session_id, cursor.as_deref(), limit).await
}

/// The session's running background jobs, live from the service.
#[tauri::command]
pub async fn get_session_jobs(
    state: State<'_, AppState>,
    service_key: String,
    session_id: String,
) -> AppResult<Vec<JobView>> {
    let client = state.engine.client(&service_key).await?;
    running::session_jobs(&client, &session_id).await
}

/// What the tray popover shows for the given services.
#[tauri::command]
pub async fn get_tray_snapshot(
    state: State<'_, AppState>,
    services: Vec<String>,
) -> AppResult<TraySnapshot> {
    snapshot::tray_snapshot(&state.engine, &services).await
}
