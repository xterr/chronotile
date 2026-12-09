//! Sessions running now, for the tray: `GET /api/session/active` per service
//! (plus any session waiting on the user), each one's info, and the running
//! background jobs. Like the rest of the live browser, titles and job
//! commands only live in the returned rows; nothing is written to the cache.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use futures_util::future::join_all;
use futures_util::stream::{self, StreamExt};
use serde::Serialize;

use super::{to_rows, SessionRow};
use crate::api::client::{ApiClient, ApiError};
use crate::api::types::{Job, SessionInfo};
use crate::cache::Cache;
use crate::error::AppResult;
use crate::service::ServiceDef;
use crate::sync::attention::SessionFlags;

const FETCH_CONCURRENCY: usize = 6;

/// Running background jobs of a session, by kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct JobCounts {
    pub shells: usize,
    pub subagents: usize,
    pub other: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningRow {
    #[serde(flatten)]
    pub session: SessionRow,
    #[serde(flatten)]
    pub flags: SessionFlags,
    pub jobs: JobCounts,
}

pub struct Running {
    /// Sessions waiting on the user first, then the most recently active.
    pub rows: Vec<RunningRow>,
    /// Every running (or waiting) session across the services.
    pub count: usize,
    /// Sessions waiting on the user across the services.
    pub waiting: usize,
}

/// Service key -> session id -> flags (see `Attention::flags`).
pub type FlagMap = HashMap<String, HashMap<String, SessionFlags>>;

async fn fetch(
    key: String,
    client: &ApiClient,
    id: String,
) -> (String, Result<Option<SessionInfo>, ApiError>) {
    (key, client.session(&id).await)
}

/// The `limit` sessions to show: those waiting on the user first, then by
/// last activity, newest first.
fn ordered(
    mut sessions: Vec<(String, SessionInfo)>,
    waiting: impl Fn(&str, &str) -> bool,
    limit: usize,
) -> Vec<(String, SessionInfo)> {
    sessions.sort_by(|(ka, a), (kb, b)| {
        waiting(kb, &b.id)
            .cmp(&waiting(ka, &a.id))
            .then_with(|| b.time.updated.cmp(&a.time.updated))
            .then_with(|| b.id.cmp(&a.id))
    });
    sessions.truncate(limit);
    sessions
}

fn count_jobs(jobs: &[Job]) -> HashMap<&str, JobCounts> {
    let mut counts: HashMap<&str, JobCounts> = HashMap::new();
    for job in jobs {
        let entry = counts.entry(job.session_id.as_str()).or_default();
        match job.kind.as_str() {
            "shell" => entry.shells += 1,
            "subagent" => entry.subagents += 1,
            _ => entry.other += 1,
        }
    }
    counts
}

/// Running jobs of every service; a service whose (experimental) job list
/// fails has none.
async fn all_jobs(services: &[(ServiceDef, ApiClient)]) -> HashMap<String, Vec<Job>> {
    let lists = join_all(services.iter().map(|(_, client)| client.running_jobs(None))).await;
    services
        .iter()
        .zip(lists)
        .map(|((def, _), list)| {
            let jobs = list.unwrap_or_else(|err| {
                log::debug!("background jobs of a service failed ({})", err.kind());
                Vec::new()
            });
            (def.key.clone(), jobs)
        })
        .collect()
}

/// Running sessions of the given (online) services. A service or session
/// that fails is skipped and logged by error kind only.
pub async fn running(
    cache: Arc<Cache>,
    services: &[(ServiceDef, ApiClient)],
    flags: &FlagMap,
    limit: usize,
) -> AppResult<Running> {
    let (active, jobs) = tokio::join!(
        join_all(services.iter().map(|(_, client)| client.active_sessions())),
        all_jobs(services)
    );
    let mut wanted = Vec::new();
    for ((def, client), ids) in services.iter().zip(active) {
        let mut ids: BTreeSet<String> = match ids {
            Ok(ids) => ids.into_iter().collect(),
            Err(err) => {
                log::warn!("running sessions of a service failed ({})", err.kind());
                BTreeSet::new()
            }
        };
        if let Some(flagged) = flags.get(&def.key) {
            let waiting = flagged.iter().filter(|(_, f)| f.waiting.is_some());
            ids.extend(waiting.map(|(id, _)| id.clone()));
        }
        wanted.extend(ids.into_iter().map(|id| (def, client, id)));
    }
    let flag_of = |key: &str, id: &str| -> SessionFlags {
        flags
            .get(key)
            .and_then(|sessions| sessions.get(id))
            .copied()
            .unwrap_or_default()
    };
    let count = wanted.len();
    let waiting = wanted
        .iter()
        .filter(|(def, _, id)| flag_of(&def.key, id).waiting.is_some())
        .count();
    // Built up front: a reference-taking closure inside `Stream::map` makes
    // the command future fail rustc's `Send` check.
    let fetches: Vec<_> = wanted
        .into_iter()
        .map(|(def, client, id)| fetch(def.key.clone(), client, id))
        .collect();
    let fetched: Vec<_> = stream::iter(fetches)
        .buffer_unordered(FETCH_CONCURRENCY)
        .collect()
        .await;
    let sessions = fetched
        .into_iter()
        .filter_map(|(key, fetched)| match fetched {
            Ok(info) => info.map(|info| (key, info)),
            Err(err) => {
                log::warn!("a running session could not be read ({})", err.kind());
                None
            }
        })
        .collect();
    let shown = ordered(
        sessions,
        |key, id| flag_of(key, id).waiting.is_some(),
        limit,
    );
    let job_counts: HashMap<&str, HashMap<&str, JobCounts>> = jobs
        .iter()
        .map(|(key, jobs)| (key.as_str(), count_jobs(jobs)))
        .collect();
    let rows = to_rows(cache, services, shown)
        .await?
        .into_iter()
        .map(|session| RunningRow {
            flags: flag_of(&session.service_key, &session.id),
            jobs: job_counts
                .get(session.service_key.as_str())
                .and_then(|counts| counts.get(session.id.as_str()))
                .copied()
                .unwrap_or_default(),
            session,
        })
        .collect();
    Ok(Running {
        rows,
        count,
        waiting,
    })
}

/// A running background job of one session, for the session sheet.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobView {
    pub kind: String,
    /// The shell command or the subagent's task, shown live and never stored.
    pub title: String,
    pub agent: Option<String>,
    pub started: i64,
}

/// The session's running background jobs, oldest first.
pub async fn session_jobs(client: &ApiClient, session_id: &str) -> AppResult<Vec<JobView>> {
    let mut jobs: Vec<JobView> = client
        .running_jobs(Some(session_id))
        .await?
        .into_iter()
        // The filter is a hint to an experimental endpoint; enforce it.
        .filter(|job| job.session_id == session_id)
        .map(|job| JobView {
            title: [job.title, job.description, job.command]
                .into_iter()
                .flatten()
                .find(|text| !text.is_empty())
                .unwrap_or(job.id),
            kind: job.kind,
            agent: job.agent,
            started: job.time.started,
        })
        .collect();
    jobs.sort_by_key(|job| job.started);
    Ok(jobs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, updated: i64) -> SessionInfo {
        serde_json::from_value(
            serde_json::json!({"id": id, "time": {"created": 1, "updated": updated}}),
        )
        .expect("session fixture")
    }

    fn ids(rows: &[(String, SessionInfo)]) -> Vec<&str> {
        rows.iter().map(|(_, info)| info.id.as_str()).collect()
    }

    #[test]
    fn the_newest_sessions_across_services_come_first() {
        // Given running sessions of two services in no particular order
        let sessions = vec![
            ("a".to_string(), session("s1", 10)),
            ("b".to_string(), session("s2", 40)),
            ("a".to_string(), session("s3", 30)),
            ("b".to_string(), session("s4", 20)),
        ];
        // When the newest three are taken
        let top = ordered(sessions, |_, _| false, 3);
        // Then they are ordered by last activity, newest first
        assert_eq!(ids(&top), ["s2", "s3", "s4"]);
    }

    #[test]
    fn sessions_waiting_on_the_user_come_before_newer_ones() {
        let sessions = vec![
            ("a".to_string(), session("s1", 10)),
            ("b".to_string(), session("s2", 40)),
            ("a".to_string(), session("s3", 30)),
        ];
        let top = ordered(sessions, |key, id| key == "a" && id == "s1", 2);
        assert_eq!(ids(&top), ["s1", "s2"]);
    }

    #[test]
    fn jobs_are_counted_per_session_and_kind() {
        let jobs: Vec<Job> = serde_json::from_value(serde_json::json!([
            {"kind": "shell", "id": "j1", "sessionID": "s1"},
            {"kind": "shell", "id": "j2", "sessionID": "s1"},
            {"kind": "subagent", "id": "j3", "sessionID": "s1"},
            {"kind": "image", "id": "j4", "sessionID": "s2"}
        ]))
        .expect("jobs fixture");
        let counts = count_jobs(&jobs);
        assert_eq!(
            counts["s1"],
            JobCounts {
                shells: 2,
                subagents: 1,
                other: 0
            }
        );
        assert_eq!(counts["s2"].other, 1);
    }
}
