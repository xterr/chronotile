//! `get_tray_snapshot`: today's spend and model mix from the cache, the
//! sessions running now from the live API, and the in-memory activity
//! window and attention flags.

use std::sync::Arc;

use chrono::Local;
use serde::Serialize;

use crate::cache;
use crate::cache::read::tray::{self, Clock, ModelCost, Today};
use crate::error::{blocking, AppResult};
use crate::service::ServiceStatus;
use crate::sessions::running::{self, FlagMap, RunningRow};
use crate::sync::activity::WINDOW_MINUTES;
use crate::sync::Engine;

/// Rows of the popover's running list.
const RUNNING_ROWS: usize = 5;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraySnapshot {
    pub today: Today,
    pub now: Now,
    pub models: Vec<ModelCost>,
    pub services: Vec<ServiceDot>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Now {
    pub running: Vec<RunningRow>,
    pub running_count: usize,
    /// Running sessions waiting on the user (permission or question).
    pub waiting_count: usize,
    pub generated_per_minute: [u64; WINDOW_MINUTES],
}

#[derive(Debug, Serialize)]
pub struct ServiceDot {
    pub key: String,
    pub name: String,
    pub status: ServiceStatus,
}

/// The snapshot of the given services (unknown keys are ignored).
pub async fn tray_snapshot(engine: &Arc<Engine>, keys: &[String]) -> AppResult<TraySnapshot> {
    let clock = Clock::local(Local::now());
    let services: Vec<ServiceDot> = engine
        .services()
        .await?
        .into_iter()
        .filter(|service| keys.contains(&service.key))
        .map(|service| ServiceDot {
            key: service.key,
            name: service.name,
            status: service.status,
        })
        .collect();
    let online: Vec<String> = services
        .iter()
        .filter(|service| service.status == ServiceStatus::Online)
        .map(|service| service.key.clone())
        .collect();
    let clients = engine.clients(&online).await?;
    let cache = engine.cache();
    let selected = keys.to_vec();
    let cached = blocking(move || {
        let conn = cache.connect()?;
        let ids = cache::service_ids(&conn, &selected)?;
        Ok((
            tray::today(&conn, &ids, clock)?,
            tray::models(&conn, &ids, clock)?,
        ))
    });
    let attention = engine.attention();
    let flags: FlagMap = online
        .iter()
        .map(|key| (key.clone(), attention.flags(key)))
        .collect();
    let (cached, running) = tokio::join!(
        cached,
        running::running(engine.cache(), &clients, &flags, RUNNING_ROWS)
    );
    let ((today, models), running) = (cached?, running?);
    Ok(TraySnapshot {
        today,
        now: Now {
            running: running.rows,
            running_count: running.count,
            waiting_count: running.waiting,
            generated_per_minute: engine.activity().per_minute(clock.now),
        },
        models,
        services,
    })
}

#[cfg(test)]
#[path = "snapshot_live_tests.rs"]
mod live_tests;
