//! Models and agents tables.

use std::collections::HashMap;

use rusqlite::Connection;
use serde::Serialize;

use super::{histograms, read_tokens, Scope, TokenTotals, SCOPE, TOKEN_SUMS};
use crate::hist::{log_bucket_mid, Histogram};
use crate::sync::facts::Metric;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupStat {
    pub key: String,
    pub provider: Option<String>,
    pub variant: Option<String>,
    pub cost: f64,
    pub tokens: TokenTotals,
    pub steps: i64,
    pub sessions: i64,
    pub first_used: i64,
    pub last_used: i64,
    pub p50_output_tps: Option<f64>,
    pub p50_ttft_ms: Option<f64>,
    pub variants: Vec<GroupStat>,
}

/// Usage totals grouped by the given usage columns; returns `(dims, stat)`.
fn aggregate(
    conn: &Connection,
    scope: &Scope,
    dims: &[&str],
) -> rusqlite::Result<Vec<(Vec<String>, GroupStat)>> {
    let columns = dims
        .iter()
        .map(|dim| format!("x.{dim}"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut stmt = conn.prepare(&format!(
        "SELECT COALESCE(SUM(x.cost),0), {TOKEN_SUMS}, COALESCE(SUM(x.steps),0), \
         COUNT(DISTINCT x.service_id || ':' || x.session_id), MIN(x.first_ts), MAX(x.last_ts), \
         {columns} FROM usage x WHERE {SCOPE} GROUP BY {columns} ORDER BY 1 DESC"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        let stat = GroupStat {
            cost: row.get(0)?,
            tokens: read_tokens(row, 1)?,
            steps: row.get(6)?,
            sessions: row.get(7)?,
            first_used: row.get(8)?,
            last_used: row.get(9)?,
            ..GroupStat::default()
        };
        let values = (0..dims.len())
            .map(|i| row.get::<_, String>(10 + i))
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok((values, stat))
    })?;
    rows.collect()
}

fn p50(hists: &HashMap<String, Histogram>, key: &str) -> Option<f64> {
    hists
        .get(key)
        .and_then(|hist| hist.percentile_bucket(0.5))
        .map(log_bucket_mid)
}

/// One row per `(provider, model)` with per-variant children.
pub fn model_stats(conn: &Connection, scope: &Scope) -> rusqlite::Result<Vec<GroupStat>> {
    let tps = histograms(conn, scope, Metric::Tps)?;
    let ttft = histograms(conn, scope, Metric::Ttft)?;
    let mut children: HashMap<(String, String), Vec<GroupStat>> = HashMap::new();
    for (dims, mut stat) in aggregate(conn, scope, &["provider", "model", "variant"])? {
        let [provider, model, variant] = <[String; 3]>::try_from(dims).unwrap_or_default();
        stat.key.clone_from(&model);
        stat.provider = Some(provider.clone());
        stat.variant = Some(variant).filter(|v| !v.is_empty());
        children.entry((provider, model)).or_default().push(stat);
    }
    let mut out = Vec::new();
    for (dims, mut stat) in aggregate(conn, scope, &["provider", "model"])? {
        let [provider, model] = <[String; 2]>::try_from(dims).unwrap_or_default();
        let hist_key = format!("{provider}/{model}");
        stat.p50_output_tps = p50(&tps, &hist_key);
        stat.p50_ttft_ms = p50(&ttft, &hist_key);
        let variants = children
            .remove(&(provider.clone(), model.clone()))
            .unwrap_or_default();
        stat.variants = if variants.iter().all(|child| child.variant.is_none()) {
            Vec::new()
        } else {
            variants
        };
        stat.key = model;
        stat.provider = Some(provider);
        out.push(stat);
    }
    Ok(out)
}

/// One row per agent id (V2 agent ids are stable, so nothing is merged).
pub fn agent_stats(conn: &Connection, scope: &Scope) -> rusqlite::Result<Vec<GroupStat>> {
    Ok(aggregate(conn, scope, &["agent"])?
        .into_iter()
        .map(|(dims, stat)| GroupStat {
            key: dims.into_iter().next().unwrap_or_default(),
            ..stat
        })
        .collect())
}
