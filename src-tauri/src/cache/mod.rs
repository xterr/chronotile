//! Aggregate-only SQLite cache (`cache-v2.db`).

pub mod catalog;
pub mod read;
pub mod schema;
pub mod write;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::AppResult;
use crate::sync::facts::ContextLimits;

pub const FILE_NAME: &str = "cache-v2.db";

/// Cache location; every operation opens its own connection (WAL mode lets
/// readers and the sync writer run side by side).
pub struct Cache {
    path: PathBuf,
}

impl Cache {
    pub fn open(dir: &Path) -> AppResult<Self> {
        std::fs::create_dir_all(dir)?;
        let cache = Self {
            path: dir.join(FILE_NAME),
        };
        let mut conn = cache.connect()?;
        schema::init(&mut conn)?;
        Ok(cache)
    }

    pub fn connect(&self) -> AppResult<Connection> {
        let conn = Connection::open(&self.path)?;
        conn.busy_timeout(Duration::from_secs(10))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Ok(conn)
    }
}

/// The service's row id, created on first use.
pub fn service_id(conn: &Connection, key: &str) -> rusqlite::Result<i64> {
    conn.execute("INSERT OR IGNORE INTO service(key) VALUES(?1)", [key])?;
    conn.query_row("SELECT id FROM service WHERE key = ?1", [key], |row| {
        row.get(0)
    })
}

pub fn find_service_id(conn: &Connection, key: &str) -> rusqlite::Result<Option<i64>> {
    conn.query_row("SELECT id FROM service WHERE key = ?1", [key], |row| {
        row.get(0)
    })
    .optional()
}

/// Row ids of the given keys that have ever been synced.
pub fn service_ids(conn: &Connection, keys: &[String]) -> rusqlite::Result<Vec<i64>> {
    keys.iter()
        .filter_map(|key| find_service_id(conn, key).transpose())
        .collect()
}

pub fn cached_keys(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT key FROM service")?;
    let keys = stmt.query_map([], |row| row.get(0))?;
    keys.collect()
}

/// `session_id -> synced time.updated` for one service.
pub fn synced_sessions(
    conn: &Connection,
    service_id: i64,
) -> rusqlite::Result<HashMap<String, i64>> {
    let mut stmt =
        conn.prepare("SELECT session_id, synced_updated FROM session WHERE service_id = ?1")?;
    let rows = stmt.query_map([service_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
    rows.collect()
}

/// The project of a cached session.
pub fn session_project(
    conn: &Connection,
    service_id: i64,
    session_id: &str,
) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT project_id FROM session WHERE service_id = ?1 AND session_id = ?2",
        params![service_id, session_id],
        |row| row.get(0),
    )
    .optional()
}

pub fn context_limits(conn: &Connection, service_id: i64) -> rusqlite::Result<ContextLimits> {
    let mut stmt =
        conn.prepare("SELECT provider, model, context FROM model_rate WHERE service_id = ?1")?;
    let rows = stmt.query_map([service_id], |row| {
        Ok(((row.get(0)?, row.get(1)?), row.get(2)?))
    })?;
    rows.collect()
}

fn last_synced_key(service_id: i64) -> String {
    format!("last_synced:{service_id}")
}

pub fn set_last_synced(conn: &Connection, service_id: i64, at: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO meta(key, value) VALUES(?1, ?2) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![last_synced_key(service_id), at.to_string()],
    )?;
    Ok(())
}

/// Per service key: cached session count and last successful sync.
pub fn service_summaries(
    conn: &Connection,
) -> rusqlite::Result<HashMap<String, (i64, Option<i64>)>> {
    let mut stmt = conn.prepare(
        "SELECT s.key, (SELECT COUNT(*) FROM session WHERE service_id = s.id), \
         (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'last_synced:' || s.id) \
         FROM service s",
    )?;
    let rows = stmt.query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?;
    rows.collect()
}
