//! Time series: per local day, per day and group, and the weekday × hour grid.

use std::collections::{BTreeMap, HashSet};

use chrono::{Datelike, Timelike};
use rusqlite::Connection;
use serde::Serialize;

use super::{local_date, local_time, read_tokens, Scope, TokenTotals, SCOPE, TOKEN_SUMS};

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyPoint {
    pub date: String,
    pub cost: f64,
    pub tokens: TokenTotals,
    pub steps: i64,
    pub sessions: i64,
}

pub fn daily_series(conn: &Connection, scope: &Scope) -> rusqlite::Result<Vec<DailyPoint>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT x.hour, x.service_id, x.session_id, COALESCE(SUM(x.cost),0), {TOKEN_SUMS}, \
         COALESCE(SUM(x.steps),0) FROM usage x WHERE {SCOPE} \
         GROUP BY x.hour, x.service_id, x.session_id"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        Ok((
            row.get::<_, i64>(0)?,
            (row.get::<_, i64>(1)?, row.get::<_, String>(2)?),
            row.get::<_, f64>(3)?,
            read_tokens(row, 4)?,
            row.get::<_, i64>(9)?,
        ))
    })?;
    let mut days: BTreeMap<String, (DailyPoint, HashSet<(i64, String)>)> = BTreeMap::new();
    for row in rows {
        let (hour, session, cost, tokens, steps) = row?;
        let Some(date) = local_date(hour) else {
            continue;
        };
        let (point, sessions) = days.entry(date.clone()).or_insert_with(|| {
            (
                DailyPoint {
                    date,
                    ..DailyPoint::default()
                },
                HashSet::new(),
            )
        });
        point.cost += cost;
        point.tokens.add(tokens);
        point.steps += steps;
        sessions.insert(session);
    }
    Ok(days
        .into_values()
        .map(|(mut point, sessions)| {
            point.sessions = i64::try_from(sessions.len()).unwrap_or(i64::MAX);
            point
        })
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupBy {
    Model,
    Agent,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupDailyPoint {
    pub date: String,
    pub key: String,
    pub cost: f64,
}

/// Cost per local day and group. Models are keyed `provider/model`.
pub fn group_daily(
    conn: &Connection,
    scope: &Scope,
    group_by: GroupBy,
) -> rusqlite::Result<Vec<GroupDailyPoint>> {
    let key = match group_by {
        GroupBy::Model => "x.provider || '/' || x.model",
        GroupBy::Agent => "x.agent",
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT x.hour, {key}, COALESCE(SUM(x.cost),0) FROM usage x WHERE {SCOPE} GROUP BY x.hour, 2"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, f64>(2)?,
        ))
    })?;
    let mut points: BTreeMap<(String, String), f64> = BTreeMap::new();
    for row in rows {
        let (hour, key, cost) = row?;
        if let Some(date) = local_date(hour) {
            *points.entry((date, key)).or_default() += cost;
        }
    }
    Ok(points
        .into_iter()
        .map(|((date, key), cost)| GroupDailyPoint { date, key, cost })
        .collect())
}

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HourlyCell {
    /// 0 = Sunday.
    pub weekday: u32,
    pub hour: u32,
    pub count: i64,
}

/// Assistant steps per local weekday and hour.
pub fn hourly_activity(conn: &Connection, scope: &Scope) -> rusqlite::Result<Vec<HourlyCell>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT x.hour, SUM(x.steps) FROM usage x WHERE {SCOPE} GROUP BY x.hour HAVING SUM(x.steps) > 0"
    ))?;
    let rows = stmt.query_map(scope.params(), |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
    })?;
    let mut cells: BTreeMap<(u32, u32), i64> = BTreeMap::new();
    for row in rows {
        let (hour, steps) = row?;
        if let Some(time) = local_time(hour) {
            *cells
                .entry((time.weekday().num_days_from_sunday(), time.hour()))
                .or_default() += steps;
        }
    }
    Ok(cells
        .into_iter()
        .map(|((weekday, hour), count)| HourlyCell {
            weekday,
            hour,
            count,
        })
        .collect())
}
