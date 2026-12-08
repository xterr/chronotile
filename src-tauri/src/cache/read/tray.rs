//! Tray popover reads: today's spend, the same time yesterday, and today's
//! model mix. Like the overview, totals include compaction usage.

use chrono::{DateTime, Local, Timelike};
use rusqlite::Connection;
use serde::Serialize;

use super::{local_time, read_tokens, Scope, SCOPE, TOKEN_SUMS};

pub const OTHER_MODELS: &str = "other";
const TOP_MODELS: usize = 4;
const DAY_MS: i64 = 24 * 3_600_000;

/// The instants a tray read is relative to (unix ms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub now: i64,
    pub midnight: i64,
}

impl Clock {
    /// `now` and the start of its local day. Where a DST change skips
    /// midnight, the day starts at the first local hour that exists.
    pub fn local(now: DateTime<Local>) -> Self {
        let date = now.date_naive();
        let midnight = (0..3)
            .find_map(|hour| {
                date.and_hms_opt(hour, 0, 0)?
                    .and_local_timezone(Local)
                    .earliest()
            })
            .map_or(now.timestamp_millis(), |start| start.timestamp_millis());
        Self {
            now: now.timestamp_millis(),
            midnight,
        }
    }

    fn today(self, ids: &[i64]) -> Scope {
        Scope::new(ids, Some(self.midnight), Some(self.now), None)
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    pub cost: f64,
    pub tokens: i64,
    pub cost_same_time_yesterday: f64,
    /// Cost per local hour 0..23 of today.
    pub hourly: [f64; 24],
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ModelCost {
    pub key: String,
    pub cost: f64,
}

fn cost(conn: &Connection, scope: &Scope) -> rusqlite::Result<f64> {
    conn.query_row(
        &format!("SELECT COALESCE(SUM(x.cost),0) FROM usage x WHERE {SCOPE}"),
        scope.params(),
        |row| row.get(0),
    )
}

/// Today's cost and tokens (hours from local midnight to `now`), the cost
/// over `[midnight − 24 h, now − 24 h]`, and today's cost per local hour.
pub fn today(conn: &Connection, ids: &[i64], clock: Clock) -> rusqlite::Result<Today> {
    let scope = clock.today(ids);
    let (cost_today, tokens) = conn.query_row(
        &format!("SELECT COALESCE(SUM(x.cost),0), {TOKEN_SUMS} FROM usage x WHERE {SCOPE}"),
        scope.params(),
        |row| {
            let t = read_tokens(row, 1)?;
            Ok((
                row.get::<_, f64>(0)?,
                t.input + t.output + t.reasoning + t.cache_read + t.cache_write,
            ))
        },
    )?;
    // `to` is exclusive, so one past `now − 24 h` keeps that hour start in.
    let yesterday = Scope::new(
        ids,
        Some(clock.midnight - DAY_MS),
        Some(clock.now - DAY_MS + 1),
        None,
    );
    let mut hourly = [0.0; 24];
    let day = local_time(clock.midnight).map(|time| time.date());
    let mut stmt = conn.prepare(&format!(
        "SELECT x.hour, SUM(x.cost) FROM usage x WHERE {SCOPE} GROUP BY x.hour"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
    })?;
    for row in rows {
        let (hour, cost) = row?;
        // An hour that started on the previous local date (half-hour zones)
        // counts towards the first hour of today.
        let index = local_time(hour)
            .filter(|time| Some(time.date()) == day)
            .map_or(0, |time| time.hour());
        if let Some(slot) = usize::try_from(index).ok().and_then(|i| hourly.get_mut(i)) {
            *slot += cost;
        }
    }
    Ok(Today {
        cost: cost_today,
        tokens,
        cost_same_time_yesterday: cost(conn, &yesterday)?,
        hourly,
    })
}

/// Today's cost per `provider/model`, highest first: the top four, plus
/// `other` for the rest when there are more.
pub fn models(conn: &Connection, ids: &[i64], clock: Clock) -> rusqlite::Result<Vec<ModelCost>> {
    let scope = clock.today(ids);
    let mut stmt = conn.prepare(&format!(
        "SELECT x.provider || '/' || x.model, COALESCE(SUM(x.cost),0) FROM usage x \
         WHERE {SCOPE} GROUP BY 1 ORDER BY 2 DESC, 1"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        Ok(ModelCost {
            key: row.get(0)?,
            cost: row.get(1)?,
        })
    })?;
    let mut models = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    if models.len() > TOP_MODELS {
        let rest = models.split_off(TOP_MODELS);
        models.push(ModelCost {
            key: OTHER_MODELS.to_string(),
            cost: rest.iter().map(|model| model.cost).sum(),
        });
    }
    Ok(models)
}

#[cfg(test)]
#[path = "tray_tests.rs"]
mod tests;
