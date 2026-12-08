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

#[test]
fn costs_parse_to_the_exact_double_the_api_sent() {
    // Given a cost whose shortest JSON form needs 17 significant digits
    let raw = r#"{"type": "assistant", "id": "m1", "cost": 0.09843339999999999}"#;
    // When it is parsed from text, as the HTTP client does
    let message = Message::parse(serde_json::from_str(raw).expect("json"));
    // Then it is the correctly rounded double, not one ULP away
    let Message::Assistant(assistant) = message else {
        panic!("expected an assistant message");
    };
    assert_eq!(
        assistant.cost.map(f64::to_bits),
        Some(0.098_433_399_999_999_99_f64.to_bits())
    );
}
