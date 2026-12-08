use serde_json::json;

use super::*;
use crate::api::types::PageCursor;

/// An in-memory listing that pages like the API: offset cursors, and a
/// `next` cursor on every non-empty page.
struct Fake {
    rows: Vec<SessionInfo>,
}

impl Fake {
    fn new(prefix: &str, updated: &[i64]) -> Self {
        let rows = updated
            .iter()
            .map(|u| {
                serde_json::from_value(json!({
                    "id": format!("{prefix}{u}"), "projectID": "p", "time": {"created": 0, "updated": u}
                }))
                .expect("session fixture")
            })
            .collect();
        Self { rows }
    }
}

impl SessionSource for Fake {
    async fn page(
        &self,
        cursor: Option<&str>,
        limit: usize,
    ) -> Result<Page<SessionInfo>, ApiError> {
        let start: usize = cursor
            .and_then(|c| c.parse().ok())
            .unwrap_or(0)
            .min(self.rows.len());
        let end = (start + limit).min(self.rows.len());
        let data = self.rows[start..end].to_vec();
        let next = (!data.is_empty()).then(|| end.to_string());
        Ok(Page {
            data,
            cursor: PageCursor { next },
        })
    }
}

fn services() -> Vec<(String, Fake)> {
    vec![
        ("a".to_string(), Fake::new("a", &[100, 80, 60, 40, 20])),
        ("b".to_string(), Fake::new("b", &[90, 70, 50, 30, 10])),
    ]
}

async fn collect_all(from: Option<i64>, limit: usize) -> (Vec<String>, usize) {
    let sources = services();
    let mut cursor = CursorMap::new();
    let mut ids = Vec::new();
    let mut pages = 0;
    loop {
        let (rows, next) = merge_page(&sources, &cursor, limit, from).await;
        pages += 1;
        ids.extend(
            rows.into_iter()
                .map(|(key, row)| format!("{key}:{}", row.id)),
        );
        match next {
            Some(raw) => cursor = decode_cursor(&raw).expect("own cursor decodes"),
            None => break,
        }
        assert!(pages < 20, "paging does not terminate");
    }
    (ids, pages)
}

#[tokio::test]
async fn paging_the_merge_yields_every_row_once_newest_first() {
    let (ids, pages) = collect_all(None, 3).await;
    let expected: Vec<String> = [100, 90, 80, 70, 60, 50, 40, 30, 20, 10]
        .iter()
        .map(|u| {
            if u % 20 == 0 {
                format!("a:a{u}")
            } else {
                format!("b:b{u}")
            }
        })
        .collect();
    assert_eq!(ids, expected);
    assert_eq!(pages, 4);
}

#[tokio::test]
async fn from_stops_each_service_at_older_rows() {
    let (ids, _) = collect_all(Some(55), 2).await;
    assert_eq!(ids, ["a:a100", "b:b90", "a:a80", "b:b70", "a:a60"]);
}

#[tokio::test]
async fn done_services_are_not_queried_again() {
    let sources = services();
    let cursor = CursorMap::from([("a".to_string(), Position::Done)]);
    let (rows, next) = merge_page(&sources, &cursor, 10, None).await;
    assert!(rows.iter().all(|(key, _)| key == "b"));
    assert_eq!(rows.len(), 5);
    assert_eq!(next, None);
}

#[test]
fn cursor_round_trips_every_position() {
    let map = CursorMap::from([
        ("file:/x".to_string(), Position::Start),
        (
            "remote:http://h".to_string(),
            Position::At("abc".to_string()),
        ),
        ("file:/y".to_string(), Position::Done),
    ]);
    assert_eq!(decode_cursor(&encode_cursor(&map)).expect("decodes"), map);
}

#[test]
fn garbage_cursor_is_rejected() {
    assert!(decode_cursor("%%%").is_err());
}
