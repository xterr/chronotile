use chrono::TimeZone;
use rusqlite::params;

use super::*;
use crate::cache::read::overview::overview;
use crate::cache::{schema, service_id};

/// Local wall-clock time on 2026-06-(10 + day), as unix ms. Mid-June has no
/// DST change in any common zone, so these are stable whatever the local zone.
fn local(day: i64, hour: u32, minute: u32) -> i64 {
    let date = u32::try_from(10 + day).expect("day offset");
    Local
        .with_ymd_and_hms(2026, 6, date, hour, minute, 0)
        .single()
        .expect("unambiguous local time")
        .timestamp_millis()
}

fn clock(hour: u32, minute: u32) -> Clock {
    let now = Local
        .timestamp_millis_opt(local(0, hour, minute))
        .single()
        .expect("now");
    Clock::local(now)
}

/// One usage row; each gets its own session so the primary key never clashes.
struct Usage<'a> {
    hour: i64,
    model: &'a str,
    agent: &'a str,
    cost: f64,
    tokens: i64,
}

fn cache(rows: &[Usage<'_>]) -> (rusqlite::Connection, Vec<i64>) {
    let mut conn = rusqlite::Connection::open_in_memory().expect("memory db");
    schema::init(&mut conn).expect("schema");
    let svc = service_id(&conn, "file:/svc").expect("service id");
    for (n, row) in rows.iter().enumerate() {
        // Each token column gets `tokens`, so a row holds 5 × `tokens` in total.
        conn.execute(
            "INSERT INTO usage VALUES(?1, ?2, ?3, 'prj', 'p', ?4, '', ?5, 1, ?6, ?7, ?7, ?7, ?7, ?7, ?3, ?3)",
            params![svc, format!("s{n}"), row.hour, row.model, row.agent, row.cost, row.tokens],
        )
        .expect("usage row");
    }
    (conn, vec![svc])
}

fn usage(hour: i64, cost: f64) -> Usage<'static> {
    Usage {
        hour,
        model: "m",
        agent: "build",
        cost,
        tokens: 0,
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn today_counts_hours_from_local_midnight_to_now_including_compaction() {
    // Given usage late yesterday, through today, and in a later hour
    let (conn, ids) = cache(&[
        usage(local(-1, 23, 0), 100.0),
        Usage {
            tokens: 2,
            ..usage(local(0, 0, 0), 1.0)
        },
        Usage {
            agent: "(compaction)",
            ..usage(local(0, 9, 0), 0.5)
        },
        usage(local(0, 10, 0), 2.0),
        usage(local(0, 11, 0), 50.0),
    ]);
    // When today is read at 10:30
    let result = today(&conn, &ids, clock(10, 30)).expect("today");
    // Then only today's hours up to now count, compaction included
    assert!(near(result.cost, 3.5), "cost {}", result.cost);
    assert_eq!(result.tokens, 10);
}

#[test]
fn hourly_puts_each_hour_in_its_local_hour_and_leaves_the_rest_zero() {
    let (conn, ids) = cache(&[
        usage(local(0, 0, 0), 1.0),
        usage(local(0, 9, 0), 0.5),
        usage(local(0, 9, 0), 0.25),
        usage(local(0, 10, 0), 2.0),
    ]);
    let result = today(&conn, &ids, clock(10, 30)).expect("today");
    let mut expected = [0.0; 24];
    expected[0] = 1.0;
    expected[9] = 0.75;
    expected[10] = 2.0;
    assert_eq!(result.hourly, expected);
}

#[test]
fn today_matches_the_overview_for_midnight_to_now() {
    let (conn, ids) = cache(&[
        usage(local(-1, 22, 0), 9.0),
        usage(local(0, 1, 0), 1.25),
        usage(local(0, 7, 0), 0.5),
    ]);
    let at = clock(10, 30);
    let result = today(&conn, &ids, at).expect("today");
    let scope = Scope::new(&ids, Some(at.midnight), Some(at.now), None);
    assert!(near(
        result.cost,
        overview(&conn, &scope).expect("overview").cost
    ));
}

#[test]
fn same_time_yesterday_spans_yesterdays_midnight_through_the_hour_of_now() {
    // Given usage around both ends of yesterday's [midnight, now − 24 h]
    let (conn, ids) = cache(&[
        usage(local(-2, 23, 0), 1.0),
        usage(local(-1, 0, 0), 2.0),
        usage(local(-1, 10, 0), 4.0),
        usage(local(-1, 11, 0), 8.0),
        usage(local(0, 9, 0), 16.0),
    ]);
    // When today is read at 10:30
    let result = today(&conn, &ids, clock(10, 30)).expect("today");
    // Then yesterday's midnight hour and the 10:00 hour count, the hours outside do not
    assert!(near(result.cost_same_time_yesterday, 6.0));
}

#[test]
fn same_time_yesterday_includes_the_hour_starting_exactly_24_hours_ago() {
    let (conn, ids) = cache(&[usage(local(-1, 10, 0), 4.0), usage(local(-1, 11, 0), 8.0)]);
    let result = today(&conn, &ids, clock(10, 0)).expect("today");
    assert!(near(result.cost_same_time_yesterday, 4.0));
}

#[test]
fn models_keep_the_top_four_and_sum_the_rest_as_other() {
    // Given six models used today and one used only yesterday
    let model = |model, cost| Usage {
        model,
        ..usage(local(0, 9, 0), cost)
    };
    let (conn, ids) = cache(&[
        model("a", 1.0),
        model("b", 6.0),
        model("c", 3.0),
        model("d", 5.0),
        model("e", 0.5),
        model("f", 4.0),
        model("b", 2.0),
        Usage {
            model: "old",
            ..usage(local(-1, 9, 0), 99.0)
        },
    ]);
    // When today's models are read
    let result = models(&conn, &ids, clock(10, 30)).expect("models");
    // Then the four most expensive come first and the rest are grouped
    let keys: Vec<&str> = result.iter().map(|m| m.key.as_str()).collect();
    assert_eq!(keys, ["p/b", "p/d", "p/f", "p/c", OTHER_MODELS]);
    assert!(near(result[0].cost, 8.0));
    assert!(near(result[4].cost, 1.5));
}

#[test]
fn models_have_no_other_entry_when_four_or_fewer_were_used() {
    let model = |model, cost| Usage {
        model,
        ..usage(local(0, 9, 0), cost)
    };
    let (conn, ids) = cache(&[
        model("a", 1.0),
        model("b", 2.0),
        model("c", 3.0),
        model("d", 4.0),
    ]);
    let result = models(&conn, &ids, clock(10, 30)).expect("models");
    let keys: Vec<&str> = result.iter().map(|m| m.key.as_str()).collect();
    assert_eq!(keys, ["p/d", "p/c", "p/b", "p/a"]);
}
