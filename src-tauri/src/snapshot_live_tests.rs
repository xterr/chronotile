//! Live check of `get_tray_snapshot` against the running OpenCode V2
//! services (GET only). Ignored by default:
//!
//! ```sh
//! cargo test tray_snapshot_live -- --ignored --nocapture
//! ```
//!
//! Syncs every discovered service into a cache under the project's `.tmp/`,
//! then checks that today's cost equals the overview for [local midnight,
//! now) and that `runningCount` equals the entries of `/api/session/active`
//! of the online services, read directly over HTTP. Sessions keep running
//! while it reads, so each check is taken between two equal readings of its
//! reference. Prints numbers only, never content; passwords are read from the
//! registration files at runtime.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use chrono::Local;
use serde_json::Value;

use super::tray_snapshot;
use crate::api::client::{base_url, Http};
use crate::api::types::Registration;
use crate::cache::read::overview::overview;
use crate::cache::read::tray::Clock;
use crate::cache::read::Scope;
use crate::cache::{self, Cache};
use crate::service::discovery::Roots;
use crate::service::{Registry, Service, ServiceStatus};
use crate::sync::{Engine, Signals};

struct Quiet;

impl Signals for Quiet {
    fn data_changed(&self) {}
    fn services_changed(&self) {}
    fn live_changed(&self) {}
    fn attention_changed(&self) {}
}

/// Today's overview cost of all cached services, for [local midnight, now).
fn overview_today(cache: &Cache) -> f64 {
    let clock = Clock::local(Local::now());
    let conn = cache.connect().expect("connect");
    let keys: Vec<String> = cache::cached_keys(&conn)
        .expect("keys")
        .into_iter()
        .collect();
    let ids = cache::service_ids(&conn, &keys).expect("ids");
    let scope = Scope::new(&ids, Some(clock.midnight), Some(clock.now), None);
    overview(&conn, &scope).expect("overview").cost
}

/// Entries of `/api/session/active` summed over the online services.
async fn active_entries(services: &[Service]) -> usize {
    let client = reqwest::Client::new();
    let mut total = 0;
    for service in services
        .iter()
        .filter(|s| s.status == ServiceStatus::Online)
    {
        let raw = std::fs::read_to_string(&service.location).expect("registration");
        let registration: Registration = serde_json::from_str(&raw).expect("registration json");
        let url = base_url(&registration.url)
            .expect("url")
            .join("api/session/active")
            .expect("join");
        let body: Value = client
            .get(url)
            .basic_auth("opencode", registration.password)
            .send()
            .await
            .expect("active request")
            .json()
            .await
            .expect("active json");
        total += body["data"].as_object().map_or(0, serde_json::Map::len);
    }
    total
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs running OpenCode V2 services"]
async fn tray_snapshot_live_matches_the_overview_and_the_active_endpoint() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../.tmp")
        .join(format!("tray-live-{}", std::process::id()));
    let cache = Arc::new(Cache::open(&dir).expect("cache"));
    let registry = Registry::new(Roots::from_env(), dir.clone());
    let engine = Engine::new(
        cache.clone(),
        registry,
        Http::new().expect("http"),
        Arc::new(Quiet),
    );
    engine.ensure_workers().await.expect("workers");
    let mut services = Vec::new();
    for _ in 0..180 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        services = engine.services().await.expect("services");
        let settled = services
            .iter()
            .all(|s| s.status != ServiceStatus::Online || (s.last_synced.is_some() && !s.syncing));
        if settled && services.iter().any(|s| s.status == ServiceStatus::Online) {
            break;
        }
    }
    for s in &services {
        println!("{:<10} {:?} sessions={}", s.name, s.status, s.sessions);
    }
    let keys: Vec<String> = services.iter().map(|s| s.key.clone()).collect();

    let mut checked = (false, false);
    for attempt in 1..=5 {
        let (cost_before, active_before) =
            (overview_today(&cache), active_entries(&services).await);
        let snapshot = tray_snapshot(&engine, &keys).await.expect("snapshot");
        let (cost_after, active_after) = (overview_today(&cache), active_entries(&services).await);
        println!(
            "attempt {attempt}: today {:.6} (overview {cost_before:.6} → {cost_after:.6}), \
             running {} (active {active_before} → {active_after}), rows {}, \
             yesterday {:.6}, models {}, tok/min sum {}",
            snapshot.today.cost,
            snapshot.now.running_count,
            snapshot.now.running.len(),
            snapshot.today.cost_same_time_yesterday,
            snapshot.models.len(),
            snapshot.now.generated_per_minute.iter().sum::<u64>(),
        );
        if cost_before.to_bits() == cost_after.to_bits() {
            assert!(
                (snapshot.today.cost - cost_before).abs() <= cost_before.abs() * 1e-12,
                "today's cost differs from the overview"
            );
            checked.0 = true;
        }
        if active_before == active_after {
            assert_eq!(snapshot.now.running_count, active_before);
            assert!(snapshot.now.running.len() <= 5.min(active_before));
            checked.1 = true;
        }
        if checked == (true, true) {
            let jobs = snapshot
                .now
                .running
                .iter()
                .fold((0, 0), |(shells, subagents), row| {
                    (shells + row.jobs.shells, subagents + row.jobs.subagents)
                });
            println!(
                "waiting {}, row jobs (shells, subagents) {jobs:?}, rows with churn {}",
                snapshot.now.waiting_count,
                snapshot
                    .now
                    .running
                    .iter()
                    .filter(|row| row.session.churn.is_some())
                    .count()
            );
            break;
        }
    }
    let conn = cache.connect().expect("connect");
    let ids = cache::service_ids(&conn, &keys).expect("ids");
    let totals =
        crate::cache::read::sessions::churn_totals(&conn, &Scope::new(&ids, None, None, None))
            .expect("churn totals");
    println!(
        "churn: {} root sessions, {} files, +{} -{}",
        totals.sessions, totals.files, totals.additions, totals.deletions
    );
    std::fs::remove_dir_all(&dir).expect("clean up");
    assert_eq!(checked, (true, true), "the references never held still");
}
