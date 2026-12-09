//! Cache schema. Only ids, dimensions and numbers: no titles, message text,
//! tool input/output, reasoning, diffs or permission/question text. All times
//! are unix ms UTC; `hour` is the UTC hour start of the fact.

use rusqlite::{Connection, OptionalExtension};

pub const SCHEMA_VERSION: &str = "2";

/// Tables holding per-session facts, all keyed by `(service_id, session_id, ...)`
/// and replaced as a whole whenever the session is re-synced.
pub const FACT_TABLES: [&str; 10] = [
    "usage", "prompts", "tools", "skills", "files", "events", "errors", "repeats", "hist", "churn",
];

/// Recorded live from the event stream, so a re-sync cannot rebuild it: it is
/// only dropped with its session or service.
pub const ATTENTION_TABLE: &str = "attention";

const TABLES: &str = "
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE service(id INTEGER PRIMARY KEY AUTOINCREMENT, key TEXT NOT NULL UNIQUE);
CREATE TABLE project(service_id INTEGER NOT NULL, project_id TEXT NOT NULL, name TEXT,
  canonical TEXT NOT NULL, icon_url TEXT, PRIMARY KEY(service_id, project_id)) WITHOUT ROWID;
CREATE TABLE model_rate(service_id INTEGER NOT NULL, provider TEXT NOT NULL, model TEXT NOT NULL,
  input REAL NOT NULL, output REAL NOT NULL, cache_read REAL NOT NULL, cache_write REAL NOT NULL,
  context INTEGER NOT NULL, PRIMARY KEY(service_id, provider, model)) WITHOUT ROWID;
CREATE TABLE session(service_id INTEGER NOT NULL, session_id TEXT NOT NULL, parent_id TEXT,
  project_id TEXT NOT NULL, is_root INTEGER NOT NULL, time_created INTEGER NOT NULL,
  time_updated INTEGER NOT NULL, synced_updated INTEGER NOT NULL,
  PRIMARY KEY(service_id, session_id)) WITHOUT ROWID;
CREATE INDEX session_parent ON session(service_id, parent_id);
CREATE TABLE usage(service_id INTEGER NOT NULL, session_id TEXT NOT NULL, hour INTEGER NOT NULL,
  project_id TEXT NOT NULL, provider TEXT NOT NULL, model TEXT NOT NULL, variant TEXT NOT NULL,
  agent TEXT NOT NULL, steps INTEGER NOT NULL, cost REAL NOT NULL, tok_input INTEGER NOT NULL,
  tok_output INTEGER NOT NULL, tok_reasoning INTEGER NOT NULL, tok_cache_read INTEGER NOT NULL,
  tok_cache_write INTEGER NOT NULL, first_ts INTEGER NOT NULL, last_ts INTEGER NOT NULL,
  PRIMARY KEY(service_id, session_id, hour, provider, model, variant, agent)) WITHOUT ROWID;
CREATE TABLE prompts(service_id INTEGER NOT NULL, session_id TEXT NOT NULL, hour INTEGER NOT NULL,
  project_id TEXT NOT NULL, count INTEGER NOT NULL,
  PRIMARY KEY(service_id, session_id, hour)) WITHOUT ROWID;
CREATE TABLE tools(service_id INTEGER NOT NULL, session_id TEXT NOT NULL, hour INTEGER NOT NULL,
  project_id TEXT NOT NULL, tool TEXT NOT NULL, calls INTEGER NOT NULL, succeeded INTEGER NOT NULL,
  failed INTEGER NOT NULL, unfinished INTEGER NOT NULL, total_ms INTEGER NOT NULL,
  PRIMARY KEY(service_id, session_id, hour, tool)) WITHOUT ROWID;
CREATE TABLE skills(service_id INTEGER NOT NULL, session_id TEXT NOT NULL, hour INTEGER NOT NULL,
  project_id TEXT NOT NULL, skill TEXT NOT NULL, by_agent INTEGER NOT NULL, by_user INTEGER NOT NULL,
  first_ts INTEGER NOT NULL, last_ts INTEGER NOT NULL,
  PRIMARY KEY(service_id, session_id, hour, skill)) WITHOUT ROWID;
CREATE TABLE files(service_id INTEGER NOT NULL, session_id TEXT NOT NULL, project_id TEXT NOT NULL,
  path TEXT NOT NULL, hour INTEGER NOT NULL, reads INTEGER NOT NULL, edits INTEGER NOT NULL,
  writes INTEGER NOT NULL, PRIMARY KEY(service_id, session_id, path, hour)) WITHOUT ROWID;
CREATE TABLE events(service_id INTEGER NOT NULL, session_id TEXT NOT NULL, hour INTEGER NOT NULL,
  project_id TEXT NOT NULL, kind TEXT NOT NULL, count INTEGER NOT NULL,
  PRIMARY KEY(service_id, session_id, hour, kind)) WITHOUT ROWID;
CREATE TABLE errors(service_id INTEGER NOT NULL, session_id TEXT NOT NULL, hour INTEGER NOT NULL,
  project_id TEXT NOT NULL, scope TEXT NOT NULL, type TEXT NOT NULL, message TEXT NOT NULL,
  count INTEGER NOT NULL,
  PRIMARY KEY(service_id, session_id, hour, scope, type, message)) WITHOUT ROWID;
CREATE TABLE repeats(service_id INTEGER NOT NULL, session_id TEXT NOT NULL, hour INTEGER NOT NULL,
  project_id TEXT NOT NULL, tool TEXT NOT NULL, input_hash INTEGER NOT NULL, calls INTEGER NOT NULL,
  PRIMARY KEY(service_id, session_id, hour, tool, input_hash)) WITHOUT ROWID;
CREATE TABLE hist(service_id INTEGER NOT NULL, session_id TEXT NOT NULL, hour INTEGER NOT NULL,
  project_id TEXT NOT NULL, metric TEXT NOT NULL, key TEXT NOT NULL, bucket INTEGER NOT NULL,
  count INTEGER NOT NULL,
  PRIMARY KEY(service_id, session_id, hour, metric, key, bucket)) WITHOUT ROWID;
CREATE TABLE churn(service_id INTEGER NOT NULL, session_id TEXT NOT NULL, hour INTEGER NOT NULL,
  project_id TEXT NOT NULL, path TEXT NOT NULL, additions INTEGER NOT NULL,
  deletions INTEGER NOT NULL, PRIMARY KEY(service_id, session_id, path)) WITHOUT ROWID;
CREATE TABLE attention(service_id INTEGER NOT NULL, session_id TEXT NOT NULL, hour INTEGER NOT NULL,
  project_id TEXT NOT NULL, kind TEXT NOT NULL, outcome TEXT NOT NULL, bucket INTEGER NOT NULL,
  count INTEGER NOT NULL,
  PRIMARY KEY(service_id, session_id, hour, kind, outcome, bucket)) WITHOUT ROWID;
";

const ALL_TABLES: [&str; 16] = [
    "meta",
    "service",
    "project",
    "model_rate",
    "session",
    "usage",
    "prompts",
    "tools",
    "skills",
    "files",
    "events",
    "errors",
    "repeats",
    "hist",
    "churn",
    "attention",
];

fn stored_version(conn: &Connection) -> rusqlite::Result<Option<String>> {
    let has_meta: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'meta')",
        [],
        |row| row.get(0),
    )?;
    if !has_meta {
        return Ok(None);
    }
    conn.query_row(
        "SELECT value FROM meta WHERE key = 'schema_version'",
        [],
        |row| row.get(0),
    )
    .optional()
}

/// A column that caches written by earlier builds of this schema version
/// lack (`repeats` gained its `hour`, together with the per-variant and
/// per-agent timing histograms).
const SHAPE_PROBE: (&str, &str) = ("repeats", "hour");

fn current_shape(conn: &Connection) -> rusqlite::Result<bool> {
    let (table, column) = SHAPE_PROBE;
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
        [table, column],
        |row| row.get(0),
    )
}

/// Creates the schema, or recreates it when the stored version or shape
/// differs. The cache is derived data, so recreating it simply resyncs.
pub fn init(conn: &mut Connection) -> rusqlite::Result<()> {
    if stored_version(conn)?.as_deref() == Some(SCHEMA_VERSION) && current_shape(conn)? {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    for table in ALL_TABLES {
        tx.execute_batch(&format!("DROP TABLE IF EXISTS {table};"))?;
    }
    tx.execute_batch(TABLES)?;
    for table in FACT_TABLES.iter().chain(&[ATTENTION_TABLE]) {
        tx.execute_batch(&format!(
            "CREATE INDEX {table}_hour ON {table}(service_id, hour);"
        ))?;
    }
    tx.execute(
        "INSERT INTO meta(key, value) VALUES('schema_version', ?1)",
        [SCHEMA_VERSION],
    )?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .expect("count")
    }

    #[test]
    fn a_cache_from_an_earlier_v2_build_is_rebuilt() {
        // Given a version-1 cache whose `repeats` table has no `hour` column
        let mut conn = Connection::open_in_memory().expect("memory db");
        init(&mut conn).expect("schema");
        conn.execute_batch(
            "DROP TABLE repeats; CREATE TABLE repeats(service_id INTEGER NOT NULL, \
             session_id TEXT NOT NULL, tool TEXT NOT NULL, input_hash INTEGER NOT NULL, \
             calls INTEGER NOT NULL, PRIMARY KEY(service_id, session_id, tool, input_hash)); \
             INSERT INTO service(key) VALUES('file:/old');",
        )
        .expect("old shape");
        // When the cache is opened
        init(&mut conn).expect("reinit");
        // Then every table is recreated empty, so the next sync refills it
        assert_eq!(count(&conn, "service"), 0);
        conn.execute(
            "INSERT INTO repeats(service_id, session_id, hour, project_id, tool, input_hash, calls) \
             VALUES(1, 's', 0, 'p', 't', 1, 1)",
            [],
        )
        .expect("current shape");
    }

    #[test]
    fn a_current_cache_is_kept() {
        let mut conn = Connection::open_in_memory().expect("memory db");
        init(&mut conn).expect("schema");
        conn.execute("INSERT INTO service(key) VALUES('file:/x')", [])
            .expect("service");
        init(&mut conn).expect("reinit");
        assert_eq!(count(&conn, "service"), 1);
    }
}
