//! Most-touched files.

use rusqlite::Connection;
use serde::Serialize;

use super::{Scope, SCOPE};

const TOP_FILES: i64 = 200;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStat {
    pub path: String,
    pub reads: i64,
    pub edits: i64,
    pub writes: i64,
    pub touches: i64,
}

pub fn file_stats(conn: &Connection, scope: &Scope) -> rusqlite::Result<Vec<FileStat>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT x.path, SUM(x.reads), SUM(x.edits), SUM(x.writes), \
         SUM(x.reads + x.edits + x.writes) FROM files x WHERE {SCOPE} \
         GROUP BY x.path ORDER BY 5 DESC, 1 LIMIT {TOP_FILES}"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        Ok(FileStat {
            path: row.get(0)?,
            reads: row.get(1)?,
            edits: row.get(2)?,
            writes: row.get(3)?,
            touches: row.get(4)?,
        })
    })?;
    rows.collect()
}
