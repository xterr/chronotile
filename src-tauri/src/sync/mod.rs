//! Sync scheduler: one worker per service (live events + dirty queue), the
//! 5-minute fallback sync and the 10-minute reconcile.

pub mod activity;
pub mod attention;
pub mod dirty;
pub mod facts;
pub mod fold;
mod live;
#[cfg(test)]
mod live_smoke_tests;
mod run;
mod services;
#[cfg(test)]
mod smoke_tests;
#[cfg(test)]
mod verify_tests;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::join_all;
use tauri::async_runtime::JoinHandle;
use tokio::sync::mpsc;

use crate::api::client::Http;
use crate::cache::{self, Cache};
use crate::error::{blocking, AppError, AppResult};
use crate::service::{Registry, ServiceDef};
use activity::Activity;
use attention::Attention;

const FALLBACK_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// Every second fallback tick also reconciles deletions (every 10 minutes).
const RECONCILE_EVERY_TICKS: u64 = 2;

/// Tauri events, abstracted so the engine runs without a webview in tests.
pub trait Signals: Send + Sync + 'static {
    /// The cache changed (debounced by the implementation).
    fn data_changed(&self);
    /// A service was added or removed, or its status/progress changed.
    fn services_changed(&self);
    /// Live activity was recorded (debounced by the implementation).
    fn live_changed(&self);
    /// A session started or stopped waiting on the user.
    fn attention_changed(&self);
}

/// Background machinery of one service.
pub(crate) struct Worker {
    def: ServiceDef,
    /// Never two syncs of the same service at once.
    lock: tokio::sync::Mutex<()>,
    /// Set when the service is removed; running syncs stop between sessions.
    cancelled: AtomicBool,
    dirty: mpsc::UnboundedSender<String>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

impl Worker {
    fn stop(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let tasks = std::mem::take(&mut *self.tasks.lock().unwrap_or_else(PoisonError::into_inner));
        for task in tasks {
            task.abort();
        }
    }
}

pub struct Engine {
    cache: Arc<Cache>,
    registry: Registry,
    http: Http,
    signals: Arc<dyn Signals>,
    workers: Mutex<HashMap<String, Arc<Worker>>>,
    activity: Arc<Activity>,
    attention: Arc<Attention>,
}

impl Engine {
    pub fn new(
        cache: Arc<Cache>,
        registry: Registry,
        http: Http,
        signals: Arc<dyn Signals>,
    ) -> Arc<Self> {
        Arc::new(Self {
            cache,
            registry,
            http,
            signals,
            workers: Mutex::new(HashMap::new()),
            activity: Arc::new(Activity::default()),
            attention: Arc::new(Attention::default()),
        })
    }

    pub fn cache(&self) -> Arc<Cache> {
        self.cache.clone()
    }

    /// Generated tokens per minute across every service (never persisted).
    pub fn activity(&self) -> Arc<Activity> {
        self.activity.clone()
    }

    /// What running sessions wait on (never persisted).
    pub fn attention(&self) -> Arc<Attention> {
        self.attention.clone()
    }

    fn workers(&self) -> Vec<Arc<Worker>> {
        let map = self.workers.lock().unwrap_or_else(PoisonError::into_inner);
        map.values().cloned().collect()
    }

    fn worker(&self, key: &str) -> AppResult<Arc<Worker>> {
        let map = self.workers.lock().unwrap_or_else(PoisonError::into_inner);
        map.get(key)
            .cloned()
            .ok_or_else(|| AppError::UnknownService(key.to_string()))
    }

    /// Starts the fallback timer; workers start on its first tick.
    pub fn start(self: &Arc<Self>) {
        let engine = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut ticks: u64 = 0;
            loop {
                if let Err(err) = engine.ensure_workers().await {
                    log::warn!("service discovery failed: {err}");
                }
                tokio::time::sleep(FALLBACK_INTERVAL).await;
                ticks += 1;
                let reconcile = ticks.is_multiple_of(RECONCILE_EVERY_TICKS);
                for worker in engine.workers() {
                    engine.spawn_sync(&worker.def.key, reconcile);
                }
            }
        });
    }

    async fn cached_keys(&self) -> AppResult<HashSet<String>> {
        let cache = self.cache.clone();
        blocking(move || Ok(cache::cached_keys(&cache.connect()?)?)).await
    }

    /// Re-runs discovery: starts workers for new services, stops vanished ones.
    pub async fn ensure_workers(self: &Arc<Self>) -> AppResult<Vec<ServiceDef>> {
        let defs = self.registry.definitions(&self.cached_keys().await?);
        let wanted: HashSet<&str> = defs.iter().map(|def| def.key.as_str()).collect();
        let mut started = Vec::new();
        let mut stopped = Vec::new();
        {
            let mut map = self.workers.lock().unwrap_or_else(PoisonError::into_inner);
            map.retain(|key, worker| {
                let keep = wanted.contains(key.as_str());
                if !keep {
                    worker.stop();
                    stopped.push(key.clone());
                }
                keep
            });
            for def in &defs {
                if !map.contains_key(&def.key) {
                    let (dirty, dirty_rx) = mpsc::unbounded_channel();
                    let worker = Arc::new(Worker {
                        def: def.clone(),
                        lock: tokio::sync::Mutex::new(()),
                        cancelled: AtomicBool::new(false),
                        dirty,
                        tasks: Mutex::new(Vec::new()),
                    });
                    map.insert(def.key.clone(), worker.clone());
                    started.push((worker, dirty_rx));
                }
            }
        }
        for key in &stopped {
            self.registry.forget(key);
        }
        let changed = !started.is_empty() || !stopped.is_empty();
        for (worker, dirty_rx) in started {
            let tasks = vec![
                tauri::async_runtime::spawn(live::events_loop(self.clone(), worker.clone())),
                tauri::async_runtime::spawn(live::dirty_loop(
                    self.clone(),
                    worker.clone(),
                    dirty_rx,
                )),
            ];
            worker
                .tasks
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend(tasks);
        }
        if changed {
            self.signals.services_changed();
        }
        Ok(defs)
    }

    /// Runs an incremental sync in the background.
    pub fn spawn_sync(self: &Arc<Self>, key: &str, reconcile: bool) {
        let engine = self.clone();
        let key = key.to_string();
        tauri::async_runtime::spawn(async move {
            if let Err(err) = engine.sync(&key, reconcile).await {
                log::warn!("sync of {key} failed: {err}");
            }
        });
    }

    /// Incremental sync (plus deletion reconcile when asked) of one service.
    pub async fn sync(&self, key: &str, reconcile: bool) -> AppResult<()> {
        let worker = self.worker(key)?;
        let _guard = worker.lock.lock().await;
        self.sync_locked(&worker, reconcile).await
    }

    /// Incremental sync + reconcile of every service, in parallel.
    pub async fn refresh_all(self: &Arc<Self>) -> AppResult<()> {
        self.ensure_workers().await?;
        let workers = self.workers();
        for result in join_all(workers.iter().map(|w| self.sync(&w.def.key, true))).await {
            if let Err(err) = result {
                log::warn!("refresh failed: {err}");
            }
        }
        Ok(())
    }
}
