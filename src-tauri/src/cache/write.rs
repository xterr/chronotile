//! Cache writes. A session's facts are always replaced as a whole, in one
//! transaction, so a re-sync can never leave half of an old fold behind.

use std::collections::HashSet;

use rusqlite::{params, Connection, Transaction, TransactionBehavior};

use super::schema::{ATTENTION_TABLE, FACT_TABLES};
use crate::api::types::SessionInfo;
use crate::sync::facts::SessionFacts;

/// Write transactions take the write lock up front. A deferred transaction
/// that reads first fails with `SQLITE_BUSY` (no retry) in WAL mode when
/// another connection commits in between.
pub(super) fn begin(conn: &mut Connection) -> rusqlite::Result<Transaction<'_>> {
    conn.transaction_with_behavior(TransactionBehavior::Immediate)
}

fn delete_facts(tx: &Transaction<'_>, service_id: i64, session_id: &str) -> rusqlite::Result<()> {
    for table in FACT_TABLES {
        tx.execute(
            &format!("DELETE FROM {table} WHERE service_id = ?1 AND session_id = ?2"),
            params![service_id, session_id],
        )?;
    }
    Ok(())
}

/// Replaces every fact of one session and records `time.updated` as synced.
/// A no-op when the service was deleted meanwhile (a sync that outlived
/// `remove_service` must not resurrect its rows).
pub fn replace_session(
    conn: &mut Connection,
    service_id: i64,
    session: &SessionInfo,
    facts: &SessionFacts,
) -> rusqlite::Result<()> {
    let tx = begin(conn)?;
    let known: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM service WHERE id = ?1)",
        [service_id],
        |row| row.get(0),
    )?;
    if !known {
        return Ok(());
    }
    delete_facts(&tx, service_id, &session.id)?;
    insert_facts(&tx, (service_id, &session.id, &session.project_id), facts)?;
    tx.execute(
        "INSERT INTO session(service_id, session_id, parent_id, project_id, is_root, time_created, \
         time_updated, synced_updated) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7) \
         ON CONFLICT(service_id, session_id) DO UPDATE SET parent_id = excluded.parent_id, \
         project_id = excluded.project_id, is_root = excluded.is_root, \
         time_created = excluded.time_created, time_updated = excluded.time_updated, \
         synced_updated = excluded.synced_updated",
        params![
            service_id,
            session.id,
            session.parent_id,
            session.project_id,
            session.parent_id.is_none(),
            session.time.created,
            session.time.updated,
        ],
    )?;
    tx.commit()
}

/// `(service_id, session_id, project_id)` stamped on every fact row.
type Scope<'a> = (i64, &'a str, &'a str);

fn insert_facts(
    tx: &Transaction<'_>,
    (svc, sid, pid): Scope<'_>,
    facts: &SessionFacts,
) -> rusqlite::Result<()> {
    let mut stmt = tx.prepare_cached(
        "INSERT INTO usage VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
    )?;
    for (key, row) in &facts.usage {
        let t = row.tokens;
        stmt.execute(params![
            svc,
            sid,
            key.hour,
            pid,
            key.provider,
            key.model,
            key.variant,
            key.agent,
            row.steps,
            row.cost,
            t.input,
            t.output,
            t.reasoning,
            t.cache.read,
            t.cache.write,
            row.first_ts,
            row.last_ts
        ])?;
    }
    let mut stmt = tx.prepare_cached("INSERT INTO prompts VALUES(?1, ?2, ?3, ?4, ?5)")?;
    for (hour, count) in &facts.prompts {
        stmt.execute(params![svc, sid, hour, pid, count])?;
    }
    let mut stmt =
        tx.prepare_cached("INSERT INTO tools VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)")?;
    for ((hour, tool), r) in &facts.tools {
        stmt.execute(params![
            svc,
            sid,
            hour,
            pid,
            tool,
            r.calls,
            r.succeeded,
            r.failed,
            r.unfinished,
            r.total_ms
        ])?;
    }
    let mut stmt =
        tx.prepare_cached("INSERT INTO skills VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)")?;
    for ((hour, skill), r) in &facts.skills {
        stmt.execute(params![
            svc, sid, hour, pid, skill, r.by_agent, r.by_user, r.first_ts, r.last_ts
        ])?;
    }
    let mut stmt = tx.prepare_cached("INSERT INTO files VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?;
    for ((path, hour), r) in &facts.files {
        stmt.execute(params![
            svc, sid, pid, path, hour, r.reads, r.edits, r.writes
        ])?;
    }
    let mut stmt = tx.prepare_cached("INSERT INTO events VALUES(?1, ?2, ?3, ?4, ?5, ?6)")?;
    for ((hour, kind), count) in &facts.events {
        stmt.execute(params![svc, sid, hour, pid, kind, count])?;
    }
    let mut stmt =
        tx.prepare_cached("INSERT INTO errors VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?;
    for ((hour, scope, kind, message), count) in &facts.errors {
        stmt.execute(params![svc, sid, hour, pid, scope, kind, message, count])?;
    }
    let mut stmt = tx.prepare_cached("INSERT INTO repeats VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)")?;
    for ((hour, tool, hash), calls) in &facts.repeats {
        stmt.execute(params![svc, sid, hour, pid, tool, hash, calls])?;
    }
    if let Some(churn) = &facts.churn {
        let mut stmt = tx.prepare_cached("INSERT INTO churn VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)")?;
        for (path, (additions, deletions)) in &churn.files {
            stmt.execute(params![
                svc, sid, churn.hour, pid, path, additions, deletions
            ])?;
        }
    }
    let mut stmt = tx.prepare_cached("INSERT INTO hist VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?;
    for ((hour, metric, key, bucket), count) in &facts.hist {
        stmt.execute(params![
            svc,
            sid,
            hour,
            pid,
            metric.as_str(),
            key,
            bucket,
            count
        ])?;
    }
    Ok(())
}

pub fn delete_session(
    conn: &mut Connection,
    service_id: i64,
    session_id: &str,
) -> rusqlite::Result<()> {
    let tx = begin(conn)?;
    delete_facts(&tx, service_id, session_id)?;
    for table in ["session", ATTENTION_TABLE] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE service_id = ?1 AND session_id = ?2"),
            params![service_id, session_id],
        )?;
    }
    tx.commit()
}

/// One request the user resolved, as `attention` counts. `bucket` is the
/// log bucket of the wait, `-1` when the ask time is unknown.
pub struct AttentionRecord<'a> {
    pub session_id: &'a str,
    pub project_id: &'a str,
    pub hour: i64,
    pub kind: &'a str,
    pub outcome: &'a str,
    pub bucket: i64,
}

/// Counts one resolved request; a no-op for a service deleted meanwhile.
pub fn record_attention(
    conn: &mut Connection,
    service_id: i64,
    record: &AttentionRecord<'_>,
) -> rusqlite::Result<()> {
    let tx = begin(conn)?;
    tx.execute(
        "INSERT INTO attention(service_id, session_id, hour, project_id, kind, outcome, bucket, count) \
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, 1 WHERE EXISTS(SELECT 1 FROM service WHERE id = ?1) \
         ON CONFLICT(service_id, session_id, hour, kind, outcome, bucket) \
         DO UPDATE SET count = count + 1, project_id = excluded.project_id",
        params![
            service_id,
            record.session_id,
            record.hour,
            record.project_id,
            record.kind,
            record.outcome,
            record.bucket
        ],
    )?;
    tx.commit()
}

/// Deletes cached sessions of a service that are not in `alive`.
pub fn prune_sessions(
    conn: &mut Connection,
    service_id: i64,
    alive: &HashSet<String>,
) -> rusqlite::Result<usize> {
    let gone: Vec<String> = super::synced_sessions(conn, service_id)?
        .into_keys()
        .filter(|id| !alive.contains(id))
        .collect();
    for id in &gone {
        delete_session(conn, service_id, id)?;
    }
    Ok(gone.len())
}

/// Every row a sync can rebuild: facts, sessions, projects, rates, last sync.
fn clear_synced(tx: &Transaction<'_>, service_id: i64) -> rusqlite::Result<()> {
    for table in FACT_TABLES
        .iter()
        .chain(&["session", "project", "model_rate"])
    {
        tx.execute(
            &format!("DELETE FROM {table} WHERE service_id = ?1"),
            [service_id],
        )?;
    }
    tx.execute(
        "DELETE FROM meta WHERE key = ?1",
        [format!("last_synced:{service_id}")],
    )?;
    Ok(())
}

/// Removes every row of a service, including its id.
pub fn delete_service(conn: &mut Connection, service_id: i64) -> rusqlite::Result<()> {
    let tx = begin(conn)?;
    clear_synced(&tx, service_id)?;
    tx.execute(
        &format!("DELETE FROM {ATTENTION_TABLE} WHERE service_id = ?1"),
        [service_id],
    )?;
    tx.execute("DELETE FROM service WHERE id = ?1", [service_id])?;
    tx.commit()
}

/// Removes every row a sync can rebuild, keeping the service's id and its
/// live-recorded attention counts.
pub fn clear_service(conn: &mut Connection, service_id: i64) -> rusqlite::Result<()> {
    let tx = begin(conn)?;
    clear_synced(&tx, service_id)?;
    tx.commit()
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
