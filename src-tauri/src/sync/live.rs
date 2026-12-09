//! Live updates: one event stream per service (reconnecting with backoff)
//! feeding the debounced dirty-session queue, the activity window and what
//! sessions wait on.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::time::Instant;

use super::dirty::DirtyQueue;
use super::run::{delete_session, sync_session};
use super::{Engine, Worker};
use crate::api::client::{ApiClient, ApiError};
use crate::api::events::{listen, AskKind, LiveEvent};
use crate::cache::{self, write};
use crate::error::{blocking, AppResult};
use crate::hist::log_bucket;
use crate::sync::facts::floor_hour;

const MIN_BACKOFF: Duration = Duration::from_secs(2);
const MAX_BACKOFF: Duration = Duration::from_secs(60);
/// Placeholder deadline while nothing is pending (the branch is disabled then).
const IDLE: Duration = Duration::from_secs(3600);

/// Applies one event. The dirty receiver only closes when the worker stops,
/// so its send errors are ignored.
fn on_event(engine: &Arc<Engine>, worker: &Arc<Worker>, event: LiveEvent) {
    let key = worker.def.key.as_str();
    let attention = &engine.attention;
    match event {
        LiveEvent::Connected => {
            engine.spawn_sync(key, true);
            spawn_pending(engine, worker);
        }
        LiveEvent::Dirty(id) => {
            let _ = worker.dirty.send(id);
        }
        LiveEvent::Step {
            session,
            generated,
            at,
        } => {
            let _ = worker.dirty.send(session);
            engine.activity.record(at, generated);
            engine.signals.live_changed();
        }
        LiveEvent::Ended(id) => {
            if attention.settle(key, &id) {
                engine.signals.attention_changed();
            }
            let _ = worker.dirty.send(id);
        }
        LiveEvent::Deleted(id) => {
            if attention.settle(key, &id) {
                engine.signals.attention_changed();
            }
            spawn_delete(engine, worker, id);
        }
        LiveEvent::Asked {
            session,
            id,
            kind,
            at,
        } => {
            attention.ask(key, &session, &id, kind, at);
            engine.signals.attention_changed();
        }
        LiveEvent::Answered {
            session,
            id,
            kind,
            outcome,
            at,
        } => {
            let asked_at = attention
                .answer(key, &session, &id)
                .and_then(|resolved| resolved.asked_at);
            engine.signals.attention_changed();
            spawn_record(
                engine,
                worker,
                Answer {
                    session,
                    kind,
                    outcome,
                    asked_at,
                    at,
                },
            );
        }
        LiveEvent::Retry { session, attempt } => {
            if attention.retry(key, &session, attempt) {
                engine.signals.live_changed();
            }
        }
        LiveEvent::Jobs => engine.signals.live_changed(),
        LiveEvent::Ignored => {}
    }
}

/// Keeps one event stream open. `server.connected` triggers an incremental
/// sync with reconcile and re-reads pending requests; on failure the service
/// status is re-checked and the stream reconnects after 2 s, doubling up to 60 s.
pub(super) async fn events_loop(engine: Arc<Engine>, worker: Arc<Worker>) {
    let mut backoff = MIN_BACKOFF;
    loop {
        let mut connected = false;
        let result = match ApiClient::connect(&engine.http, &worker.def.target) {
            Ok(client) => {
                listen(&client, |event| {
                    connected |= event == LiveEvent::Connected;
                    on_event(&engine, &worker, event);
                })
                .await
            }
            Err(err) => Err(err),
        };
        if let Err(err) = result {
            log::debug!("event stream of {} ended: {err}", worker.def.name);
        }
        // Without a stream nothing keeps the service's requests current.
        if engine.attention.clear(&worker.def.key) {
            engine.signals.attention_changed();
        }
        engine.check_health(&worker.def).await;
        if connected {
            backoff = MIN_BACKOFF;
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}

fn spawn_delete(engine: &Arc<Engine>, worker: &Arc<Worker>, session_id: String) {
    let engine = engine.clone();
    let worker = worker.clone();
    tauri::async_runtime::spawn(async move {
        let _guard = worker.lock.lock().await;
        let cache = engine.cache.clone();
        let key = worker.def.key.clone();
        let deleted: AppResult<()> = async {
            let found =
                blocking(move || Ok(cache::find_service_id(&cache.connect()?, &key)?)).await?;
            match found {
                Some(service_id) => delete_session(&engine.cache, service_id, session_id).await,
                None => Ok(()),
            }
        }
        .await;
        match deleted {
            Ok(()) => engine.signals.data_changed(),
            Err(err) => log::warn!("could not drop a deleted session: {err}"),
        }
    });
}

/// Pending permission requests and questions of the running sessions.
async fn pending_requests(client: &ApiClient) -> Result<Vec<(String, String, AskKind)>, ApiError> {
    let mut pending = Vec::new();
    for session in client.active_sessions().await? {
        for (what, kind) in [
            ("permission", AskKind::Permission),
            ("form", AskKind::Question),
        ] {
            for id in client.pending(&session, what).await? {
                pending.push((session.clone(), id, kind));
            }
        }
    }
    Ok(pending)
}

/// Re-reads what the service's sessions wait on (after a (re)connect).
fn spawn_pending(engine: &Arc<Engine>, worker: &Arc<Worker>) {
    let engine = engine.clone();
    let worker = worker.clone();
    tauri::async_runtime::spawn(async move {
        let since = chrono::Utc::now().timestamp_millis();
        let pending = match ApiClient::connect(&engine.http, &worker.def.target) {
            Ok(client) => pending_requests(&client).await,
            Err(err) => Err(err),
        };
        match pending {
            Ok(pending) => {
                engine.attention.reset(&worker.def.key, since, pending);
                engine.signals.attention_changed();
            }
            Err(err) => log::warn!("pending requests could not be read ({})", err.kind()),
        }
    });
}

/// A resolved request, to count in the cache.
struct Answer {
    session: String,
    kind: AskKind,
    outcome: String,
    asked_at: Option<i64>,
    at: i64,
}

/// The session's project: from the cache, else from the API.
async fn project_of(
    engine: &Engine,
    worker: &Worker,
    service_id: i64,
    session: &str,
) -> AppResult<Option<String>> {
    let cache = engine.cache.clone();
    let id = session.to_string();
    let cached =
        blocking(move || Ok(cache::session_project(&cache.connect()?, service_id, &id)?)).await?;
    if cached.is_some() {
        return Ok(cached);
    }
    let client = ApiClient::connect(&engine.http, &worker.def.target)?;
    Ok(client.session(session).await?.map(|info| info.project_id))
}

/// Counts a resolved request: kind, outcome and how long it waited, nothing else.
fn spawn_record(engine: &Arc<Engine>, worker: &Arc<Worker>, answer: Answer) {
    let engine = engine.clone();
    let worker = worker.clone();
    tauri::async_runtime::spawn(async move {
        let recorded: AppResult<bool> = async {
            let cache = engine.cache.clone();
            let key = worker.def.key.clone();
            let found =
                blocking(move || Ok(cache::find_service_id(&cache.connect()?, &key)?)).await?;
            // Not synced yet, or removed meanwhile.
            let Some(service_id) = found else {
                return Ok(false);
            };
            let Some(project) = project_of(&engine, &worker, service_id, &answer.session).await?
            else {
                return Ok(false);
            };
            let cache = engine.cache.clone();
            blocking(move || {
                let record = write::AttentionRecord {
                    session_id: &answer.session,
                    project_id: &project,
                    hour: floor_hour(answer.asked_at.unwrap_or(answer.at)),
                    kind: answer.kind.as_str(),
                    outcome: &answer.outcome,
                    bucket: answer
                        .asked_at
                        .map_or(-1, |asked| log_bucket((answer.at - asked).max(0) as f64)),
                };
                Ok(write::record_attention(
                    &mut cache.connect()?,
                    service_id,
                    &record,
                )?)
            })
            .await?;
            Ok(true)
        }
        .await;
        match recorded {
            Ok(true) => engine.signals.data_changed(),
            Ok(false) => {}
            Err(err) => log::warn!("could not count a resolved request ({})", err.kind()),
        }
    });
}

/// Debounces dirty sessions (see `DirtyQueue`) and re-syncs them.
pub(super) async fn dirty_loop(
    engine: Arc<Engine>,
    worker: Arc<Worker>,
    mut events: mpsc::UnboundedReceiver<String>,
) {
    let mut queue = DirtyQueue::default();
    loop {
        let deadline = queue.next_deadline();
        tokio::select! {
            received = events.recv() => match received {
                Some(id) => queue.mark(id, Instant::now()),
                None => return,
            },
            () = tokio::time::sleep_until(deadline.unwrap_or_else(|| Instant::now() + IDLE)), if deadline.is_some() => {
                let due = queue.take_due(Instant::now());
                let failed = sync_dirty(&engine, &worker, due).await;
                let now = Instant::now();
                for id in failed {
                    queue.retry(id, now);
                }
            }
        }
    }
}

/// Syncs each session in turn; a failure does not stop the rest. Failures
/// are logged by kind only (the error text can quote the API) and returned,
/// so those sessions stay dirty.
async fn sync_each<F, Fut>(ids: Vec<String>, mut sync: F) -> Vec<String>
where
    F: FnMut(String) -> Fut,
    Fut: Future<Output = AppResult<()>>,
{
    let mut failed = Vec::new();
    for id in ids {
        if let Err(err) = sync(id.clone()).await {
            log::warn!("live sync of a session failed ({})", err.kind());
            failed.push(id);
        }
    }
    failed
}

/// Re-syncs the given sessions; returns the ones to retry later.
async fn sync_dirty(engine: &Engine, worker: &Worker, ids: Vec<String>) -> Vec<String> {
    if ids.is_empty() {
        return ids;
    }
    let _guard = worker.lock.lock().await;
    let Some(client) = engine.check_health(&worker.def).await else {
        // Reconnecting runs an incremental sync, which picks these up.
        return Vec::new();
    };
    let cache = engine.cache.clone();
    let key = worker.def.key.clone();
    let setup = blocking(move || {
        let conn = cache.connect()?;
        let id = cache::service_id(&conn, &key)?;
        Ok((id, cache::context_limits(&conn, id)?))
    })
    .await;
    let (service_id, limits) = match setup {
        Ok(setup) => setup,
        Err(err) => {
            log::warn!("live sync of {} failed ({})", worker.def.name, err.kind());
            return ids;
        }
    };
    let (client, cache, limits) = (&client, &engine.cache, &limits);
    let failed = sync_each(ids, |id| async move {
        match client.session(&id).await? {
            Some(session) => sync_session(client, cache, (service_id, limits), session).await,
            None => delete_session(cache, service_id, id).await,
        }
    })
    .await;
    engine.signals.data_changed();
    failed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppError;

    #[tokio::test]
    async fn one_failed_session_does_not_abandon_the_batch() {
        // Given a batch whose second session fails to sync
        let ids: Vec<String> = ["a", "b", "c"].map(String::from).into();
        let mut attempted = Vec::new();
        // When the batch is synced
        let failed = sync_each(ids, |id| {
            attempted.push(id.clone());
            async move {
                match id.as_str() {
                    "b" => Err(AppError::Invalid("boom".into())),
                    _ => Ok(()),
                }
            }
        })
        .await;
        // Then the later session still syncs and only the failure stays dirty
        assert_eq!(attempted, ["a", "b", "c"]);
        assert_eq!(failed, ["b"]);
    }
}
