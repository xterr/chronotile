use super::*;
use serde_json::json;

#[test]
fn long_text_is_clipped_and_flagged() {
    let message = Message::parse(
        json!({"type": "user", "id": "u", "time": {"created": 1}, "text": "é".repeat(5000)}),
    );
    let view = view(&message).expect("user view");
    let text = view.parts[0].text.as_deref().unwrap_or_default();
    assert_eq!(
        (text.chars().count(), view.parts[0].truncated),
        (4000, true)
    );
}

#[test]
fn switches_become_one_line_notices() {
    let message = Message::parse(
        json!({"type": "synthetic", "id": "s", "time": {"created": 1}, "text": "\nfirst line\nsecond"}),
    );
    let view = view(&message).expect("synthetic view");
    assert_eq!(view.parts[0].kind, PartKind::Notice);
    assert_eq!(view.parts[0].text.as_deref(), Some("first line"));
}

#[test]
fn unknown_messages_are_skipped() {
    assert!(view(&Message::parse(json!({"type": "hologram"}))).is_none());
}
