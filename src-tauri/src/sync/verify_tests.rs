//! Live dump of every read, for an independent cross-check against the
//! OpenCode V2 API (GET only). Ignored by default:
//!
//! ```sh
//! CHRONOTILE_VERIFY_OUT=/abs/dir cargo test verify_reads -- --ignored --nocapture
//! ```
//!
//! Optional: `CHRONOTILE_VERIFY_PROFILES` (default `personal,work`),
//! `CHRONOTILE_VERIFY_FROM` / `_TO` / `_CUTOFF` (unix ms),
//! `CHRONOTILE_VERIFY_FIXTURES` (a file that receives the first profile's
//! unfiltered command results, keyed by command name), and
//! `CHRONOTILE_VERIFY_KEEP=1` (sync incrementally into an existing cache).
//!
//! Syncs each ocp profile's service into `OUT/cache`, then writes
//! `OUT/reads.json`: every range read per service and for all of them
//! together, each without and with the busiest project, the merged session
//! list paged with limit 7, and transcripts paged to the end. Passwords are
//! read from the registration files at runtime only.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use chrono::{Days, Local};
use futures_util::future::join_all;
use rusqlite::Connection;
use serde_json::{json, Value};

use super::facts::{floor_hour, HOUR_MS};
use super::{Engine, Signals, Worker};
use crate::api::client::{ApiClient, Http, Target};
use crate::cache::{self, Cache};
use crate::service::discovery::Roots;
use crate::service::{Kind, Registry, ServiceDef};
use crate::sessions::transcript;
use calls::{busiest, first_with_children, page_messages, page_sessions, query, range_reads};

#[path = "verify_calls.rs"]
mod calls;

struct Quiet;

impl Signals for Quiet {
    fn data_changed(&self) {}
    fn services_changed(&self) {}
    fn live_changed(&self) {}
    fn attention_changed(&self) {}
}

fn env_ms(name: &str) -> Option<i64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn local_midnight(days_ago: u64) -> i64 {
    (Local::now().date_naive() - Days::new(days_ago))
        .and_hms_opt(0, 0, 0)
        .and_then(|t| t.and_local_timezone(Local).single())
        .map(|t| t.timestamp_millis())
        .expect("local midnight")
}

fn write_json(path: &Path, value: &Value) {
    std::fs::write(path, serde_json::to_vec_pretty(value).expect("json")).expect("write");
    println!("wrote {}", path.display());
}

/// One service per ocp profile name.
fn profile_defs(roots: &Roots, profiles: &str) -> Vec<ServiceDef> {
    profiles
        .split(',')
        .map(|name| {
            let path = roots.profile_file(name.trim());
            ServiceDef {
                key: crate::service::store::file_key(&path),
                name: name.trim().to_string(),
                kind: Kind::Local,
                auto: true,
                location: path.display().to_string(),
                target: Target::File(path),
            }
        })
        .collect()
}

/// A full sync pass (with reconcile) of every service, in parallel.
async fn sync_all(engine: &Engine, defs: &[ServiceDef]) {
    let workers: Vec<(Worker, _)> = defs
        .iter()
        .map(|def| {
            let (dirty, rx) = tokio::sync::mpsc::unbounded_channel::<String>();
            let worker = Worker {
                def: def.clone(),
                lock: tokio::sync::Mutex::new(()),
                cancelled: AtomicBool::new(false),
                dirty,
                tasks: Mutex::new(Vec::new()),
            };
            (worker, rx)
        })
        .collect();
    let started = std::time::Instant::now();
    for result in join_all(workers.iter().map(|(w, _)| engine.sync_locked(w, true))).await {
        result.expect("sync");
    }
    println!("sync took {:?}", started.elapsed());
}

/// Merged `list_sessions` runs over every service, limit 7.
async fn session_lists(
    cache: &Arc<Cache>,
    http: &Http,
    defs: &[ServiceDef],
    (from, cutoff, project): (i64, i64, Option<String>),
) -> BTreeMap<&'static str, Vec<Value>> {
    let mut lists = BTreeMap::new();
    let runs = [
        ("range", query(Some(from), None, None, 7)),
        ("cutoff", query(Some(cutoff), None, None, 7)),
        ("unbounded", query(None, None, None, 7)),
        ("project", query(Some(from), project, None, 7)),
    ];
    for (name, run) in runs {
        lists.insert(name, page_sessions(cache, http, defs, run).await);
    }
    if let Some((_, parent)) = first_with_children(&lists["range"]) {
        let run = query(None, None, Some(parent), 7);
        lists.insert("children", page_sessions(cache, http, defs, run).await);
    }
    lists
}

/// The fixture file: the first profile's unfiltered results by command name.
async fn fixtures(
    engine: &Arc<Engine>,
    conn: &Connection,
    def: &ServiceDef,
    config: &Value,
) -> Value {
    let (cache, http) = (engine.cache(), engine.http.clone());
    let mut out = config["all"].as_object().cloned().expect("reads object");
    out.insert("list_services".into(), calls::services(engine, conn).await);
    let defs = std::slice::from_ref(def);
    let from = config["from"].as_i64();
    let first = page_sessions(&cache, &http, defs, query(from, None, None, 50)).await;
    let page = first.into_iter().next().expect("first page");
    if let Some((_, parent)) = first_with_children(std::slice::from_ref(&page)) {
        let run = query(None, None, Some(parent), 50);
        let children = page_sessions(&cache, &http, defs, run).await;
        let first = children.into_iter().next().expect("children page");
        out.insert("list_sessions:children".into(), first);
    }
    out.insert("list_sessions".into(), page);
    if let Some(root) = config["busiestRoot"].as_str() {
        let client = ApiClient::connect(&http, &def.target).expect("client");
        let page = transcript::messages(&client, root, None, 50).await;
        out.insert(
            "get_session_messages".into(),
            json!(page.expect("messages")),
        );
    }
    Value::Object(out)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs running OpenCode V2 services"]
async fn verify_reads_dump() {
    let out = std::path::PathBuf::from(std::env::var("CHRONOTILE_VERIFY_OUT").expect("OUT"));
    let profiles = std::env::var("CHRONOTILE_VERIFY_PROFILES");
    let roots = Roots::from_env().expect("home dir");
    let defs = profile_defs(&roots, profiles.as_deref().unwrap_or("personal,work"));
    let dir = out.join("cache");
    if std::env::var_os("CHRONOTILE_VERIFY_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    let cache = Arc::new(Cache::open(&dir).expect("cache"));
    let http = Http::new().expect("http");
    let registry = Registry::new(Some(roots), out.join("config"));
    let engine = Engine::new(cache.clone(), registry, http.clone(), Arc::new(Quiet));
    sync_all(&engine, &defs).await;
    let synced_at = chrono::Utc::now().timestamp_millis();
    let to = env_ms("CHRONOTILE_VERIFY_TO").unwrap_or_else(|| floor_hour(synced_at - 600_000));
    let from = env_ms("CHRONOTILE_VERIFY_FROM").unwrap_or_else(|| local_midnight(7));
    let cutoff = env_ms("CHRONOTILE_VERIFY_CUTOFF").unwrap_or_else(|| local_midnight(2));
    assert_eq!(to % HOUR_MS, 0, "to is hour aligned");

    let conn = cache.connect().expect("connect");
    let mut groups: Vec<(String, &[ServiceDef])> = defs
        .chunks(1)
        .map(|one| (one[0].name.clone(), one))
        .collect();
    groups.push(("both".into(), &defs));
    let mut configs = BTreeMap::new();
    for (name, members) in groups {
        let keys: Vec<String> = members.iter().map(|d| d.key.clone()).collect();
        let (project, root) = busiest(&conn, &cache::service_ids(&conn, &keys).expect("ids"));
        let all = range_reads(&cache, &keys, (from, to), None).await;
        let filtered = match &project {
            Some(p) => range_reads(&cache, &keys, (from, to), Some(p)).await,
            None => Value::Null,
        };
        let config = json!({"keys": keys, "project": project, "busiestRoot": root,
                            "from": from, "all": all, "filtered": filtered});
        configs.insert(name, config);
    }
    let top = configs["both"]["project"].as_str().map(str::to_string);
    let lists = session_lists(&cache, &http, &defs, (from, cutoff, top.clone())).await;
    let mut transcripts = Vec::new();
    for def in &defs {
        let Some(root) = configs[&def.name]["busiestRoot"].as_str() else {
            continue;
        };
        for limit in [50, 7] {
            let pages = page_messages(&http, def, root, limit).await;
            transcripts.push(
                json!({"serviceKey": def.key, "sessionId": root, "limit": limit, "pages": pages}),
            );
        }
    }
    let services: Vec<Value> = defs
        .iter()
        .map(|d| json!({"name": d.name, "key": d.key}))
        .collect();
    let range = json!({"from": from, "to": to, "cutoff": cutoff, "syncedAt": synced_at, "listProject": top});
    let dump = json!({"range": range, "services": services, "configs": configs,
                      "lists": lists, "transcripts": transcripts});
    write_json(&out.join("reads.json"), &dump);
    if let (Ok(file), Some(def)) = (std::env::var("CHRONOTILE_VERIFY_FIXTURES"), defs.first()) {
        let fixture = fixtures(&engine, &conn, def, &configs[&def.name]).await;
        write_json(Path::new(&file), &fixture);
    }
}
