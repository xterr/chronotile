//! Sessions running now, for the tray: `GET /api/session/active` per service,
//! then each running session's info. Like the rest of the live browser,
//! titles only live in the returned rows; nothing is written to the cache.

use std::sync::Arc;

use futures_util::future::join_all;
use futures_util::stream::{self, StreamExt};

use super::{to_rows, SessionRow};
use crate::api::client::{ApiClient, ApiError};
use crate::api::types::SessionInfo;
use crate::cache::Cache;
use crate::error::AppResult;
use crate::service::ServiceDef;

const FETCH_CONCURRENCY: usize = 6;

pub struct Running {
    /// The most recently active running sessions, newest first.
    pub rows: Vec<SessionRow>,
    /// Every running session across the services.
    pub count: usize,
}

async fn fetch(
    key: String,
    client: &ApiClient,
    id: String,
) -> (String, Result<Option<SessionInfo>, ApiError>) {
    (key, client.session(&id).await)
}

/// The `limit` most recently updated sessions, newest first.
fn newest(mut sessions: Vec<(String, SessionInfo)>, limit: usize) -> Vec<(String, SessionInfo)> {
    sessions.sort_by(|(_, a), (_, b)| {
        b.time
            .updated
            .cmp(&a.time.updated)
            .then_with(|| b.id.cmp(&a.id))
    });
    sessions.truncate(limit);
    sessions
}

/// Running sessions of the given (online) services. A service or session
/// that fails is skipped and logged by error kind only.
pub async fn running(
    cache: Arc<Cache>,
    services: &[(ServiceDef, ApiClient)],
    limit: usize,
) -> AppResult<Running> {
    let active = join_all(services.iter().map(|(_, client)| client.active_sessions())).await;
    let mut wanted = Vec::new();
    for ((def, client), ids) in services.iter().zip(active) {
        match ids {
            Ok(ids) => wanted.extend(ids.into_iter().map(|id| (def, client, id))),
            Err(err) => log::warn!("running sessions of a service failed ({})", err.kind()),
        }
    }
    let count = wanted.len();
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
    let rows = to_rows(cache, services, newest(sessions, limit)).await?;
    Ok(Running { rows, count })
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
        let top = newest(sessions, 3);
        // Then they are ordered by last activity, newest first
        let ids: Vec<&str> = top.iter().map(|(_, info)| info.id.as_str()).collect();
        assert_eq!(ids, ["s2", "s3", "s4"]);
    }
}
