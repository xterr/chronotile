//! Live smoke test against a running OpenCode V2 service. Ignored by default:
//!
//! ```sh
//! CHRONOTILE_SMOKE_PROFILE=personal cargo test smoke -- --ignored --nocapture
//! ```
//!
//! Syncs the ocp profile's service into a temp cache, then compares the
//! cache (minus `(compaction)` usage) with `/api/experimental/session/stats`
//! for a closed, hour-aligned range ending at least 10 minutes ago. The
//! password is read from the registration file at runtime.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use serde_json::Value;

use super::facts::{floor_hour, COMPACTION_AGENT, HOUR_MS};
use super::{Engine, Signals, Worker};
use crate::api::client::{base_url, Http, Target};
use crate::api::types::Registration;
use crate::cache::{self, Cache};
use crate::service::discovery::Roots;
use crate::service::{Kind, Registry, ServiceDef};

struct Quiet;

impl Signals for Quiet {
    fn data_changed(&self) {}
    fn services_changed(&self) {}
    fn live_changed(&self) {}
    fn attention_changed(&self) {}
}

fn local_iana() -> String {
    std::env::var("TZ")
        .ok()
        .filter(|tz| tz.contains('/'))
        .unwrap_or_else(|| {
            std::fs::read_link("/etc/localtime")
                .ok()
                .and_then(|link| {
                    link.to_string_lossy()
                        .split("zoneinfo/")
                        .nth(1)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| "UTC".to_string())
        })
}

type ToolRow = (i64, i64, i64, i64);

fn cached(
    conn: &Connection,
    from: i64,
    to: i64,
) -> (BTreeMap<&'static str, f64>, BTreeMap<String, ToolRow>) {
    let mut totals = BTreeMap::new();
    conn.query_row(
        "SELECT COALESCE(SUM(steps),0), COALESCE(SUM(cost),0), COALESCE(SUM(tok_input),0), \
         COALESCE(SUM(tok_output),0), COALESCE(SUM(tok_reasoning),0) FROM usage \
         WHERE hour >= ?1 AND hour < ?2 AND agent <> ?3",
        rusqlite::params![from, to, COMPACTION_AGENT],
        |row| {
            for (i, name) in ["steps", "cost", "input", "output", "reasoning"]
                .into_iter()
                .enumerate()
            {
                totals.insert(name, row.get::<_, f64>(i)?);
            }
            Ok(())
        },
    )
    .expect("usage totals");
    let prompts: f64 = conn
        .query_row(
            "SELECT COALESCE(SUM(count),0) FROM prompts WHERE hour >= ?1 AND hour < ?2",
            [from, to],
            |row| row.get(0),
        )
        .expect("prompts");
    totals.insert("prompts", prompts);
    let mut stmt = conn
        .prepare(
            "SELECT tool, SUM(calls), SUM(succeeded), SUM(failed), SUM(unfinished) FROM tools \
             WHERE hour >= ?1 AND hour < ?2 GROUP BY tool",
        )
        .expect("tools query");
    let tools = stmt
        .query_map([from, to], |row| {
            Ok((
                row.get(0)?,
                (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?),
            ))
        })
        .expect("tools rows")
        .collect::<rusqlite::Result<_>>()
        .expect("tools collect");
    (totals, tools)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a running OpenCode V2 service"]
async fn smoke_sync_matches_the_stats_endpoint() {
    let profile =
        std::env::var("CHRONOTILE_SMOKE_PROFILE").unwrap_or_else(|_| "personal".to_string());
    let roots = Roots::from_env().expect("home dir");
    for candidate in roots.candidates() {
        println!(
            "discovered {} ({}) exists={}",
            candidate.name,
            candidate.path.display(),
            candidate.path.is_file()
        );
    }
    let path = roots.profile_file(&profile);
    let dir = std::env::temp_dir().join(format!("chronotile-smoke-{}", std::process::id()));
    let cache = Arc::new(Cache::open(&dir).expect("cache"));
    let http = Http::new().expect("http");
    let engine = Engine::new(
        cache.clone(),
        Registry::new(None, dir.clone()),
        http.clone(),
        Arc::new(Quiet),
    );
    let def = ServiceDef {
        key: crate::service::store::file_key(&path),
        name: profile.clone(),
        kind: Kind::Local,
        auto: true,
        location: path.display().to_string(),
        target: Target::File(path.clone()),
    };
    let (dirty, _rx) = tokio::sync::mpsc::unbounded_channel();
    let worker = Worker {
        def: def.clone(),
        lock: tokio::sync::Mutex::new(()),
        cancelled: AtomicBool::new(false),
        dirty,
        tasks: Mutex::new(Vec::new()),
    };
    let started = std::time::Instant::now();
    engine.sync_locked(&worker, true).await.expect("sync");
    println!(
        "full sync took {:?}; status {:?}",
        started.elapsed(),
        engine.registry.runtime(&def.key)
    );

    let now = chrono::Utc::now().timestamp_millis();
    let to = floor_hour(now - 10 * 60 * 1000);
    let from = to - 7 * 24 * HOUR_MS;
    let conn = cache.connect().expect("connect");
    let sessions = cache::service_summaries(&conn).expect("summary");
    println!("cached sessions: {sessions:?}");
    let (mine, my_tools) = cached(&conn, from, to);

    let registration: Registration =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("registration"))
            .expect("registration json");
    let mut url = base_url(&registration.url)
        .expect("url")
        .join("api/experimental/session/stats")
        .expect("join");
    url.query_pairs_mut()
        .append_pair("from", &from.to_string())
        .append_pair("to", &to.to_string())
        .append_pair("tools", "detail")
        .append_pair("timezone", &local_iana());
    let client = reqwest::Client::new();
    let oracle: Value = client
        .get(url)
        .basic_auth("opencode", registration.password)
        .send()
        .await
        .expect("stats request")
        .json()
        .await
        .expect("stats json");
    let data = &oracle["data"];
    let number = |pointer: &str| {
        data.pointer(pointer)
            .and_then(Value::as_f64)
            .unwrap_or(f64::NAN)
    };
    let theirs = BTreeMap::from([
        ("steps", number("/steps")),
        ("cost", number("/cost")),
        ("input", number("/tokens/input")),
        ("output", number("/tokens/output")),
        ("reasoning", number("/tokens/reasoning")),
        ("prompts", number("/prompts")),
    ]);
    println!("range [{from}, {to}) tz {}", local_iana());
    println!(
        "{:<12} {:>20} {:>20}",
        "metric", "chronotile", "stats endpoint"
    );
    let mut mismatches = Vec::new();
    for (name, value) in &mine {
        let other = theirs.get(name).copied().unwrap_or(f64::NAN);
        println!("{name:<12} {value:>20.6} {other:>20.6}");
        let tolerance = if *name == "cost" {
            other.abs() * 1e-6
        } else {
            0.0
        };
        if (value - other).abs() > tolerance {
            mismatches.push(name.to_string());
        }
    }
    let their_tools: BTreeMap<String, ToolRow> = data["tools"]["usage"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|tool| {
            let n = |key: &str| tool[key].as_i64().unwrap_or(-1);
            (
                tool["name"].as_str().unwrap_or("").to_string(),
                (n("calls"), n("succeeded"), n("failed"), n("unfinished")),
            )
        })
        .collect();
    println!(
        "{:<14} {:>28} {:>28}",
        "tool", "chronotile c/s/f/u", "stats c/s/f/u"
    );
    for name in my_tools
        .keys()
        .chain(their_tools.keys())
        .collect::<std::collections::BTreeSet<_>>()
    {
        let a = my_tools.get(name.as_str()).copied().unwrap_or_default();
        let b = their_tools.get(name.as_str()).copied().unwrap_or_default();
        println!(
            "{name:<14} {:>28} {:>28}",
            format!("{a:?}"),
            format!("{b:?}")
        );
        if a != b {
            mismatches.push(format!("tool {name}"));
        }
    }
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .expect("checkpoint");
    let size = std::fs::metadata(dir.join(cache::FILE_NAME))
        .map(|m| m.len())
        .unwrap_or(0);
    println!("cache-v2.db size: {size} bytes");
    drop(conn);
    std::fs::remove_dir_all(&dir).expect("clean up");
    assert!(mismatches.is_empty(), "mismatches: {mismatches:?}");
}
