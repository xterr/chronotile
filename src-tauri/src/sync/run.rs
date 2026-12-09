//! One sync pass: health, projects and model rates, the incremental session
//! listing, and the per-session fold → `replace_session`.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::stream::{self, StreamExt};

use super::facts::{floor_hour, Churn, ContextLimits, TurnSpan};
use super::fold::Folder;
use super::{Engine, Worker};
use crate::api::client::{ApiClient, ApiError, SessionQuery, PAGE_LIMIT};
use crate::api::types::{ModelInfo, SessionInfo};
use crate::cache::{self, catalog, write, Cache};
use crate::error::{blocking, AppResult};
use crate::service::{Progress, ServiceDef, ServiceStatus};

const SESSION_CONCURRENCY: usize = 4;
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(500);

fn limits_of(models: &[ModelInfo]) -> ContextLimits {
    models
        .iter()
        .map(|model| {
            (
                (model.provider_id.clone(), model.id.clone()),
                model.limit.context,
            )
        })
        .collect()
}

/// Pages every message of a session through the fold, then replaces its rows.
pub(super) async fn sync_session(
    client: &ApiClient,
    cache: &Arc<Cache>,
    (service_id, limits): (i64, &ContextLimits),
    session: SessionInfo,
) -> AppResult<()> {
    let mut folder = Folder::new(session.parent_id.is_none(), limits);
    let mut cursor: Option<String> = None;
    loop {
        let page = match client
            .messages(&session.id, cursor.as_deref(), PAGE_LIMIT)
            .await
        {
            Ok(page) => page,
            Err(ApiError::NotFound) => return delete_session(cache, service_id, session.id).await,
            Err(err) => return Err(err.into()),
        };
        for message in &page.data {
            folder.push(message);
        }
        // A cursor is returned with every non-empty page; a short page is the last.
        match page.cursor.next {
            Some(next) if page.data.len() >= PAGE_LIMIT => cursor = Some(next),
            _ => break,
        }
    }
    let mut facts = folder.finish();
    if let Some(turns) = &facts.turns {
        facts.churn = churn(client, &session.id, turns).await;
    }
    let cache = cache.clone();
    blocking(move || {
        let mut conn = cache.connect()?;
        Ok(write::replace_session(
            &mut conn, service_id, &session, &facts,
        )?)
    })
    .await
}

/// Net lines changed over the session's turns. `None` when the API cannot
/// tell (e.g. the turns span a location change); the session still syncs.
async fn churn(client: &ApiClient, session_id: &str, turns: &TurnSpan) -> Option<Churn> {
    match client.diff(session_id, &turns.first, &turns.last).await {
        Ok(diffs) => {
            let mut files = std::collections::BTreeMap::new();
            for diff in diffs {
                let lines: &mut (i64, i64) = files.entry(diff.file).or_default();
                lines.0 += diff.additions;
                lines.1 += diff.deletions;
            }
            Some(Churn {
                hour: floor_hour(turns.last_at),
                files,
            })
        }
        Err(err) => {
            log::debug!("no diff for a session ({})", err.kind());
            None
        }
    }
}

pub(super) async fn delete_session(
    cache: &Arc<Cache>,
    service_id: i64,
    session_id: String,
) -> AppResult<()> {
    let cache = cache.clone();
    blocking(move || {
        let mut conn = cache.connect()?;
        Ok(write::delete_session(&mut conn, service_id, &session_id)?)
    })
    .await
}

/// Result of paging `GET /api/session` (newest `time.updated` first).
struct Listing {
    dirty: Vec<SessionInfo>,
    alive: HashSet<String>,
    complete: bool,
}

/// Pages sessions until a full page holds nothing new and is older than the
/// newest synced session — or through every page when reconciling.
async fn list_dirty(
    client: &ApiClient,
    synced: &HashMap<String, i64>,
    reconcile: bool,
) -> AppResult<Listing> {
    let watermark = synced.values().copied().max().unwrap_or(i64::MIN);
    let mut listing = Listing {
        dirty: Vec::new(),
        alive: HashSet::new(),
        complete: false,
    };
    let mut cursor: Option<String> = None;
    loop {
        let query = SessionQuery {
            cursor: cursor.as_deref(),
            limit: PAGE_LIMIT,
            ..SessionQuery::default()
        };
        let page = client.sessions(&query).await?;
        let full = page.data.len() >= PAGE_LIMIT;
        let oldest = page
            .data
            .last()
            .map_or(i64::MIN, |session| session.time.updated);
        let mut page_dirty = false;
        for session in page.data {
            listing.alive.insert(session.id.clone());
            if synced
                .get(&session.id)
                .is_none_or(|done| session.time.updated > *done)
            {
                page_dirty = true;
                listing.dirty.push(session);
            }
        }
        match page.cursor.next {
            Some(next) if full => {
                if !reconcile && !page_dirty && oldest <= watermark {
                    return Ok(listing);
                }
                cursor = Some(next);
            }
            _ => {
                listing.complete = true;
                return Ok(listing);
            }
        }
    }
}

impl Engine {
    fn set_runtime<F: FnOnce(&mut crate::service::Runtime)>(&self, key: &str, change: F) {
        if self.registry.update(key, change) {
            self.signals.services_changed();
        }
    }

    /// `GET /api/info`; records the status and returns a client when online.
    pub(super) async fn check_health(&self, def: &ServiceDef) -> Option<ApiClient> {
        let outcome = match ApiClient::connect(&self.http, &def.target) {
            Ok(client) => client.info().await.map(|version| (client, version)),
            Err(err) => Err(err),
        };
        match outcome {
            Ok((client, version)) => {
                self.set_runtime(&def.key, |r| {
                    r.status = ServiceStatus::Online;
                    r.version = Some(version);
                });
                Some(client)
            }
            Err(err) => {
                let status = ServiceStatus::from_error(&err);
                self.set_runtime(&def.key, |r| {
                    r.status = status;
                    if let crate::api::client::ApiError::Incompatible(version) = &err {
                        r.version = Some(version.clone());
                    }
                    r.syncing = false;
                    r.progress = None;
                });
                None
            }
        }
    }

    /// One sync pass; the caller holds the worker lock.
    pub(super) async fn sync_locked(&self, worker: &Worker, reconcile: bool) -> AppResult<()> {
        let Some(client) = self.check_health(&worker.def).await else {
            return Ok(());
        };
        let key = worker.def.key.as_str();
        self.set_runtime(key, |r| r.syncing = true);
        let result = self.sync_pass(worker, &client, reconcile).await;
        self.set_runtime(key, |r| {
            r.syncing = false;
            r.progress = None;
        });
        result
    }

    async fn sync_pass(
        &self,
        worker: &Worker,
        client: &ApiClient,
        reconcile: bool,
    ) -> AppResult<()> {
        let key = worker.def.key.clone();
        let projects = client.projects().await?;
        let models = client.models().await?;
        let limits = limits_of(&models);
        let cache = self.cache.clone();
        let (service_id, synced) = blocking(move || {
            let mut conn = cache.connect()?;
            let id = cache::service_id(&conn, &key)?;
            catalog::upsert_projects(&mut conn, id, &projects)?;
            catalog::replace_model_rates(&mut conn, id, &models)?;
            Ok((id, cache::synced_sessions(&conn, id)?))
        })
        .await?;

        let listing = list_dirty(client, &synced, reconcile).await?;
        let total = listing.dirty.len();
        let mut wrote = false;
        if total > 0 {
            wrote = true;
            let key = worker.def.key.as_str();
            let mut done = 0;
            let mut last_emit = Instant::now();
            self.set_runtime(key, |r| r.progress = Some(Progress { done, total }));
            let mut results = stream::iter(listing.dirty)
                .map(|session| sync_session(client, &self.cache, (service_id, &limits), session))
                .buffer_unordered(SESSION_CONCURRENCY);
            while let Some(result) = results.next().await {
                if let Err(err) = result {
                    log::warn!("session sync failed: {err}");
                }
                done += 1;
                if worker.cancelled.load(Ordering::SeqCst) {
                    return Ok(());
                }
                if done == total || last_emit.elapsed() >= PROGRESS_EMIT_INTERVAL {
                    last_emit = Instant::now();
                    self.set_runtime(key, |r| r.progress = Some(Progress { done, total }));
                }
            }
        }
        let alive = (reconcile && listing.complete).then_some(listing.alive);
        let cache = self.cache.clone();
        let pruned = blocking(move || {
            let mut conn = cache.connect()?;
            let pruned = match alive {
                Some(alive) => write::prune_sessions(&mut conn, service_id, &alive)?,
                None => 0,
            };
            cache::set_last_synced(&conn, service_id, chrono::Utc::now().timestamp_millis())?;
            Ok(pruned)
        })
        .await?;
        if wrote || pruned > 0 {
            self.signals.data_changed();
        }
        // lastSynced changed.
        self.signals.services_changed();
        Ok(())
    }
}
