//! Live smoke test of the scheduler against the running OpenCode V2
//! services (GET only). Ignored by default:
//!
//! ```sh
//! cargo test live_smoke -- --ignored --nocapture
//! ```
//!
//! Starts the workers without calling `sync` explicitly: the event stream's
//! `server.connected` must trigger the first sync. Then lists sessions and
//! opens one transcript through the same code paths the commands use, and
//! counts live `data-changed` signals for a short while. Prints counts and
//! kinds only, never content.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::{Engine, Signals};
use crate::api::client::Http;
use crate::cache::Cache;
use crate::service::discovery::Roots;
use crate::service::{Registry, ServiceStatus};
use crate::sessions::{self, transcript, ListQuery};

#[derive(Default)]
struct Counting {
    data: AtomicUsize,
    services: AtomicUsize,
}

impl Signals for Counting {
    fn data_changed(&self) {
        self.data.fetch_add(1, Ordering::SeqCst);
    }
    fn services_changed(&self) {
        self.services.fetch_add(1, Ordering::SeqCst);
    }
    fn live_changed(&self) {}
    fn attention_changed(&self) {}
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs running OpenCode V2 services"]
async fn live_smoke_workers_sync_list_and_transcript() {
    let dir = std::env::temp_dir().join(format!("chronotile-live-{}", std::process::id()));
    let cache = Arc::new(Cache::open(&dir).expect("cache"));
    let signals = Arc::new(Counting::default());
    let registry = Registry::new(Roots::from_env(), dir.clone());
    let engine = Engine::new(
        cache.clone(),
        registry,
        Http::new().expect("http"),
        signals.clone(),
    );
    engine.ensure_workers().await.expect("workers");

    let mut services = Vec::new();
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        services = engine.services().await.expect("services");
        let settled = services
            .iter()
            .all(|s| s.status != ServiceStatus::Online || (s.sessions > 0 && !s.syncing));
        if settled && services.iter().any(|s| s.status == ServiceStatus::Online) {
            break;
        }
    }
    for s in &services {
        println!(
            "{:<10} {:?} v{:?} sessions={} last_synced={:?}",
            s.name, s.status, s.version, s.sessions, s.last_synced
        );
    }
    assert!(services
        .iter()
        .any(|s| s.status == ServiceStatus::Online && s.sessions > 0));

    let keys: Vec<String> = services.iter().map(|s| s.key.clone()).collect();
    let query = |cursor: Option<String>| ListQuery {
        from: None,
        project: None,
        search: None,
        parent_id: None,
        cursor,
        limit: 5,
    };
    let first = sessions::list(
        cache.clone(),
        engine.clients(&keys).await.expect("clients"),
        query(None),
    )
    .await
    .expect("first page");
    let second = sessions::list(
        cache.clone(),
        engine.clients(&keys).await.expect("clients"),
        query(first.cursor.clone()),
    )
    .await
    .expect("second page");
    let line = |rows: &[sessions::SessionRow]| {
        rows.iter()
            .map(|r| {
                format!(
                    "{}:{}:children={}",
                    r.service_name, r.time_updated, r.child_count
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    println!("page 1: {}", line(&first.rows));
    println!("page 2: {}", line(&second.rows));
    assert_eq!(first.rows.len(), 5);
    let boundary = first
        .rows
        .last()
        .map(|r| r.time_updated)
        .unwrap_or_default();
    assert!(second.rows.iter().all(|r| r.time_updated <= boundary));

    let root = &first.rows[0];
    let client = engine.client(&root.service_key).await.expect("client");
    let page = transcript::messages(&client, &root.id, None, 50)
        .await
        .expect("transcript");
    let kinds: std::collections::BTreeMap<&str, usize> =
        page.messages.iter().fold(Default::default(), |mut acc, m| {
            *acc.entry(m.kind.as_str()).or_default() += 1;
            acc
        });
    println!(
        "transcript page: {} messages {kinds:?}, more={}",
        page.messages.len(),
        page.cursor.is_some()
    );

    let before = signals.data.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(45)).await;
    let live = signals.data.load(Ordering::SeqCst) - before;
    println!("data-changed signals during 45 s of live events: {live}");
    std::fs::remove_dir_all(&dir).expect("clean up");
}
