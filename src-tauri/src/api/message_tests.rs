use super::*;
use serde_json::json;

#[test]
fn unknown_message_type_parses_as_other() {
    let message = Message::parse(json!({"type": "hologram", "id": "m1", "beam": [1, 2]}));
    assert!(matches!(message, Message::Other));
}

#[test]
fn unknown_content_and_fields_are_ignored() {
    let message = Message::parse(json!({
        "type": "assistant", "id": "m1", "novel": {"x": 1},
        "time": {"created": 1000.0, "completed": 2000},
        "agent": "build", "model": {"id": "m", "providerID": "p"},
        "content": [{"type": "hologram"}, {"type": "text", "text": "hi"}],
        "tokens": {"input": 1, "output": 2, "reasoning": 3, "cache": {"read": 4, "write": 5}}
    }));
    let Message::Assistant(assistant) = message else {
        panic!("expected an assistant message");
    };
    assert_eq!(assistant.time.created, 1000);
    assert!(matches!(assistant.content[0], AssistantContent::Other));
    assert_eq!(assistant.tokens.map(|t| t.total()), Some(15));
}

#[test]
fn malformed_known_message_is_skipped_not_fatal() {
    let message = Message::parse(json!({"type": "assistant", "content": "not-a-list"}));
    assert!(matches!(message, Message::Other));
}
