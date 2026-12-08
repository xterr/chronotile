//! Models and agents tables.

use std::collections::HashMap;

use rusqlite::Connection;
use serde::Serialize;

use super::{histograms, read_tokens, Scope, TokenTotals, SCOPE, TOKEN_SUMS};
use crate::hist::{log_bucket_mid, Histogram};
use crate::sync::facts::{variant_key, Metric};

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

/// Median of the merged histograms of `keys` (bucket midpoint).
fn p50<'a>(
    hists: &HashMap<String, Histogram>,
    keys: impl IntoIterator<Item = &'a str>,
) -> Option<f64> {
    let mut merged = Histogram::default();
    for hist in keys.into_iter().filter_map(|key| hists.get(key)) {
        merged.merge(hist);
    }
    merged.percentile_bucket(0.5).map(log_bucket_mid)
}

/// One row per `(provider, model)` with per-variant children. Timing
/// histograms are kept per variant; a model's percentile merges its variants.
pub fn model_stats(conn: &Connection, scope: &Scope) -> rusqlite::Result<Vec<GroupStat>> {
    let tps = histograms(conn, scope, Metric::Tps)?;
    let ttft = histograms(conn, scope, Metric::Ttft)?;
    let mut children: HashMap<(String, String), Vec<(String, GroupStat)>> = HashMap::new();
    for (dims, mut stat) in aggregate(conn, scope, &["provider", "model", "variant"])? {
        let [provider, model, variant] = <[String; 3]>::try_from(dims).unwrap_or_default();
        let key = variant_key(&provider, &model, &variant);
        stat.p50_output_tps = p50(&tps, [key.as_str()]);
        stat.p50_ttft_ms = p50(&ttft, [key.as_str()]);
        stat.key.clone_from(&model);
        stat.provider = Some(provider.clone());
        stat.variant = Some(variant).filter(|v| !v.is_empty());
        children
            .entry((provider, model))
            .or_default()
            .push((key, stat));
    }
    let mut out = Vec::new();
    for (dims, mut stat) in aggregate(conn, scope, &["provider", "model"])? {
        let [provider, model] = <[String; 2]>::try_from(dims).unwrap_or_default();
        let (keys, variants): (Vec<String>, Vec<GroupStat>) = children
            .remove(&(provider.clone(), model.clone()))
            .unwrap_or_default()
            .into_iter()
            .unzip();
        stat.p50_output_tps = p50(&tps, keys.iter().map(String::as_str));
        stat.p50_ttft_ms = p50(&ttft, keys.iter().map(String::as_str));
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
    let tps = histograms(conn, scope, Metric::AgentTps)?;
    let ttft = histograms(conn, scope, Metric::AgentTtft)?;
    Ok(aggregate(conn, scope, &["agent"])?
        .into_iter()
        .map(|(dims, stat)| {
            let key = dims.into_iter().next().unwrap_or_default();
            GroupStat {
                p50_output_tps: p50(&tps, [key.as_str()]),
                p50_ttft_ms: p50(&ttft, [key.as_str()]),
                key,
                ..stat
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::read::test_support::cache_with;
    use serde_json::json;

    /// A finished step streaming `output` tokens in 1 s after `ttft` ms.
    fn step(agent: &str, variant: &str, output: i64, ttft: i64) -> serde_json::Value {
        json!({"type": "assistant", "id": "a", "agent": agent, "finish": "stop",
               "model": {"id": "m", "providerID": "p", "variant": variant},
               "time": {"created": 0, "firstToken": ttft, "completed": ttft + 1_000},
               "tokens": {"input": 1, "output": output, "reasoning": 0, "cache": {"read": 0, "write": 0}}})
    }

    fn near(value: Option<f64>, expected: f64) -> bool {
        value.is_some_and(|v| (v - expected).abs() / expected < 0.025)
    }

    fn fixture() -> (rusqlite::Connection, Scope) {
        let messages = json!([
            step("build", "high", 1_000, 100),
            step("plan", "low", 100, 400),
            step("plan", "low", 100, 400)
        ]);
        let (conn, svc) = cache_with(&[("s", None, messages)]);
        (conn, Scope::new(&[svc], None, None, None))
    }

    #[test]
    fn variants_get_their_own_p50_and_the_model_merges_them() {
        let (conn, scope) = fixture();
        let models = model_stats(&conn, &scope).expect("models");
        let child = |name: &str| {
            models[0]
                .variants
                .iter()
                .find(|v| v.variant.as_deref() == Some(name))
                .cloned()
                .expect("variant row")
        };
        assert!(near(child("high").p50_output_tps, 1_000.0));
        assert!(near(child("low").p50_ttft_ms, 400.0));
        // The merged samples are [100, 100, 1000] tok/s.
        assert!(near(models[0].p50_output_tps, 100.0));
    }

    #[test]
    fn agents_get_their_own_p50() {
        let (conn, scope) = fixture();
        let agents = agent_stats(&conn, &scope).expect("agents");
        let agent = |key: &str| {
            agents
                .iter()
                .find(|a| a.key == key)
                .cloned()
                .expect("agent row")
        };
        assert!(near(agent("build").p50_output_tps, 1_000.0));
        assert!(near(agent("plan").p50_ttft_ms, 400.0));
    }
}
