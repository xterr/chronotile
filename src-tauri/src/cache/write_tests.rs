use super::*;
use crate::cache::schema;
use crate::sync::facts::ContextLimits;
use crate::sync::fold::Folder;
use serde_json::json;

fn session() -> SessionInfo {
    serde_json::from_value(json!({
        "id": "ses_1", "projectID": "prj", "time": {"created": 1, "updated": 2}
    }))
    .expect("session fixture")
}

fn facts() -> SessionFacts {
    let limits = ContextLimits::new();
    let mut folder = Folder::new(true, &limits);
    for message in [
        json!({"type": "user", "id": "u", "time": {"created": 10}, "text": "t"}),
        json!({"type": "assistant", "id": "a", "agent": "build",
               "model": {"id": "m", "providerID": "p"},
               "time": {"created": 20, "completed": 30, "firstToken": 25}, "cost": 1.0,
               "content": [{"type": "tool", "id": "t", "name": "read",
                            "state": {"status": "completed", "input": {"filePath": "/x"}},
                            "time": {"created": 21, "completed": 29}}]}),
    ] {
        folder.push(&crate::api::message::Message::parse(message));
    }
    folder.finish()
}

fn snapshot(conn: &Connection) -> Vec<(String, i64)> {
    FACT_TABLES
        .iter()
        .chain(&["session"])
        .map(|table| {
            let count = conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .expect("count");
            ((*table).to_string(), count)
        })
        .collect()
}

#[test]
fn replacing_a_session_twice_yields_the_same_rows() {
    let mut conn = Connection::open_in_memory().expect("memory db");
    schema::init(&mut conn).expect("schema");
    let id = crate::cache::service_id(&conn, "file:/x").expect("service id");
    replace_session(&mut conn, id, &session(), &facts()).expect("first replace");
    let first = snapshot(&conn);
    replace_session(&mut conn, id, &session(), &facts()).expect("second replace");
    assert_eq!(snapshot(&conn), first);
    assert!(first.contains(&("usage".to_string(), 1)));
    assert!(first.contains(&("session".to_string(), 1)));
}

#[test]
fn deleting_a_service_removes_all_its_rows() {
    let mut conn = Connection::open_in_memory().expect("memory db");
    schema::init(&mut conn).expect("schema");
    let id = crate::cache::service_id(&conn, "file:/x").expect("service id");
    replace_session(&mut conn, id, &session(), &facts()).expect("replace");
    delete_service(&mut conn, id).expect("delete");
    assert!(snapshot(&conn).iter().all(|(_, count)| *count == 0));
}
