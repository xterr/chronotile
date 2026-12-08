//! Live updates: one event stream per service (reconnecting with backoff)
//! feeding the debounced dirty-session queue.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::time::Instant;

use super::dirty::DirtyQueue;
use super::run::{delete_session, sync_session};
use super::{Engine, Worker};
use crate::api::client::ApiClient;
use crate::api::events::{listen, LiveEvent};
use crate::cache;
use crate::error::{blocking, AppResult};

const MIN_BACKOFF: Duration = Duration::from_secs(2);
const MAX_BACKOFF: Duration = Duration::from_secs(60);
/// Placeholder deadline while nothing is pending (the branch is disabled then).
const IDLE: Duration = Duration::from_secs(3600);

/// Keeps one event stream open. `server.connected` triggers an incremental
/// sync with reconcile; on failure the service status is re-checked and the
/// stream reconnects after 2 s, doubling up to 60 s.
pub(super) async fn events_loop(engine: Arc<Engine>, worker: Arc<Worker>) {
    let mut backoff = MIN_BACKOFF;
    loop {
        let mut connected = false;
        let result = match ApiClient::connect(&engine.http, &worker.def.target) {
            Ok(client) => {
                listen(&client, |event| match event {
                    LiveEvent::Connected => {
                        connected = true;
                        engine.spawn_sync(&worker.def.key, true);
                    }
                    LiveEvent::Dirty(id) => {
                        // The receiver only closes when the worker stops.
                        let _ = worker.dirty.send(id);
                    }
                    LiveEvent::Deleted(id) => spawn_delete(&engine, &worker, id),
                    LiveEvent::Ignored => {}
                })
                .await
            }
            Err(err) => Err(err),
        };
        if let Err(err) = result {
            log::debug!("event stream of {} ended: {err}", worker.def.name);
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
                if let Err(err) = sync_dirty(&engine, &worker, due).await {
                    log::warn!("live sync of {} failed: {err}", worker.def.name);
                }
            }
        }
    }
}

async fn sync_dirty(engine: &Engine, worker: &Worker, ids: Vec<String>) -> AppResult<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let _guard = worker.lock.lock().await;
    let Some(client) = engine.check_health(&worker.def).await else {
        return Ok(());
    };
    let cache = engine.cache.clone();
    let key = worker.def.key.clone();
    let (service_id, limits) = blocking(move || {
        let conn = cache.connect()?;
        let id = cache::service_id(&conn, &key)?;
        Ok((id, cache::context_limits(&conn, id)?))
    })
    .await?;
    for id in ids {
        let result = match client.session(&id).await? {
            Some(session) => {
                sync_session(&client, &engine.cache, (service_id, &limits), session).await
            }
            None => delete_session(&engine.cache, service_id, id).await,
        };
        if let Err(err) = result {
            log::warn!("live sync of a session failed: {err}");
        }
    }
    engine.signals.data_changed();
    Ok(())
}
