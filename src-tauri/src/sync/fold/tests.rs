use serde_json::{json, Value};

use super::*;
use crate::hist::log_bucket;
use crate::sync::facts::{FileAgg, ToolAgg, HOUR_MS};

const H: i64 = 1_800_000_000_000 - 1_800_000_000_000 % HOUR_MS;

fn fold_with(is_root: bool, limits: &ContextLimits, messages: Value) -> SessionFacts {
    let mut folder = Folder::new(is_root, limits);
    for item in messages.as_array().cloned().unwrap_or_default() {
        folder.push(&Message::parse(item));
    }
    folder.finish()
}

fn fold(is_root: bool, messages: Value) -> SessionFacts {
    fold_with(is_root, &ContextLimits::new(), messages)
}

fn assistant(extra: Value) -> Value {
    let mut base = json!({
        "type": "assistant", "id": "m", "agent": "build",
        "model": {"id": "m1", "providerID": "p1", "variant": "high"},
        "time": {"created": H + 1_000, "completed": H + 5_000},
        "cost": 0.5,
        "tokens": {"input": 10, "output": 20, "reasoning": 30, "cache": {"read": 40, "write": 50}},
        "content": []
    });
    if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            base.insert(key.clone(), value.clone());
        }
    }
    base
}

fn tool(name: &str, status: &str, input: Value, time: Value) -> Value {
    json!({"type": "tool", "id": "t", "name": name,
           "state": {"status": status, "input": input, "error": {"type": "x", "message": "boom"}},
           "time": time})
}

fn usage_key(agent: &str) -> UsageKey {
    UsageKey {
        hour: H,
        provider: "p1".into(),
        model: "m1".into(),
        variant: "high".into(),
        agent: agent.into(),
    }
}

#[test]
fn finished_assistant_counts_and_in_flight_is_skipped() {
    let facts = fold(
        true,
        json!([
            assistant(json!({})),
            assistant(json!({"time": {"created": H + 6_000}})),
        ]),
    );
    let usage = facts.usage[&usage_key("build")];
    assert_eq!(usage.steps, 1);
    assert!((usage.cost - 0.5).abs() < 1e-12);
}

#[test]
fn reasoning_tokens_stay_separate_from_output() {
    let facts = fold(true, json!([assistant(json!({}))]));
    let tokens = facts.usage[&usage_key("build")].tokens;
    assert_eq!((tokens.output, tokens.reasoning), (20, 30));
    assert_eq!(tokens.total(), 150);
}

#[test]
fn errored_assistant_is_finished_and_records_the_error() {
    let facts = fold(
        true,
        json!([assistant(json!({
            "time": {"created": H + 1_000},
            "error": {"type": "provider.auth", "message": "x".repeat(500)}
        }))]),
    );
    assert_eq!(facts.usage[&usage_key("build")].steps, 1);
    assert_eq!(facts.events[&(H, "error:provider.auth".to_string())], 1);
    let ((_, scope, kind, message), count) = facts.errors.iter().next().expect("one error");
    assert_eq!(
        (*scope, kind.as_str(), message.chars().count(), *count),
        ("message", "provider.auth", 200, 1)
    );
}

#[test]
fn retry_adds_its_attempt_count() {
    let facts = fold(
        true,
        json!([assistant(
            json!({"retry": {"attempt": 3, "at": 1, "error": {"type": "e", "message": "m"}}})
        )]),
    );
    assert_eq!(facts.events[&(H, "retry".to_string())], 3);
}

#[test]
fn tool_states_split_into_succeeded_failed_unfinished() {
    let facts = fold(
        true,
        json!([assistant(json!({"content": [
            tool("bash", "completed", json!({"c": 1}), json!({"created": 100, "ran": 200, "completed": 700})),
            tool("bash", "error", json!({"c": 2}), json!({"created": 100, "completed": 400})),
            tool("bash", "running", json!({"c": 3}), json!({"created": 100})),
        ]}))]),
    );
    let row = facts.tools[&(H, "bash".to_string())];
    assert_eq!(
        row,
        ToolAgg {
            calls: 3,
            succeeded: 1,
            failed: 1,
            unfinished: 1,
            total_ms: 500 + 300
        }
    );
    let tool_errors: Vec<_> = facts.errors.keys().filter(|key| key.1 == "tool").collect();
    assert_eq!(
        tool_errors,
        [&(H, "tool", "bash".to_string(), "boom".to_string())]
    );
}

#[test]
fn identical_inputs_count_as_repeats_regardless_of_key_order() {
    let facts = fold(
        true,
        json!([assistant(json!({"content": [
            tool("grep", "completed", json!({"a": 1, "b": 2}), json!({"created": 1})),
            tool("grep", "completed", json!({"b": 2, "a": 1}), json!({"created": 1})),
        ]}))]),
    );
    assert_eq!(facts.repeats.values().copied().collect::<Vec<_>>(), [2]);
}

#[test]
fn file_tools_touch_their_paths() {
    let facts = fold(
        true,
        json!([assistant(json!({"content": [
            tool("read", "completed", json!({"filePath": "/a.rs"}), json!({"created": 1})),
            tool("edit", "completed", json!({"path": "/a.rs"}), json!({"created": 1})),
            tool("write", "error", json!({"filePath": "/b.rs"}), json!({"created": 1})),
            tool("grep", "completed", json!({"path": "/a.rs"}), json!({"created": 1})),
        ]}))]),
    );
    assert_eq!(
        facts.files[&("/a.rs".to_string(), H)],
        FileAgg {
            reads: 1,
            edits: 1,
            writes: 0
        }
    );
    assert_eq!(facts.files[&("/b.rs".to_string(), H)].writes, 1);
}

#[test]
fn skills_come_from_the_tool_the_user_and_activations() {
    let facts = fold(
        true,
        json!([
            assistant(json!({"content": [
                tool("skill", "completed", json!({"id": "git"}), json!({"created": 1})),
                tool("skill", "completed", json!({"name": "lint"}), json!({"created": 1})),
            ]})),
            {"type": "user", "id": "u", "time": {"created": H + 10}, "text": "t", "skills": [{"id": "docs", "name": "Docs"}]},
            {"type": "skill", "id": "s1", "time": {"created": H + 11}, "skill": "docs", "name": "Docs", "text": "t"},
            {"type": "skill", "id": "s2", "time": {"created": H + 12}, "skill": "plan", "name": "Plan", "text": "t"},
        ]),
    );
    let skill = |id: &str| facts.skills[&(H, id.to_string())];
    assert_eq!((skill("git").by_agent, skill("lint").by_agent), (1, 1));
    // The attachment and its activation are one load.
    assert_eq!((skill("docs").by_user, skill("docs").by_agent), (1, 0));
    assert_eq!(skill("plan").by_user, 1);
}

#[test]
fn prompts_count_only_in_root_sessions() {
    let user = json!([{"type": "user", "id": "u", "time": {"created": H + 5}, "text": "t"}]);
    assert_eq!(fold(true, user.clone()).prompts.get(&H), Some(&1));
    assert!(fold(false, user).prompts.is_empty());
}

#[test]
fn compaction_records_events_and_tagged_usage() {
    let facts = fold(
        true,
        json!([
            {"type": "compaction", "id": "c1", "time": {"created": H + 1}, "status": "completed", "reason": "auto",
             "summary": "s", "model": {"id": "m1", "providerID": "p1", "variant": "high"}, "cost": 0.25,
             "tokens": {"input": 1, "output": 2, "reasoning": 0, "cache": {"read": 3, "write": 0}}},
            {"type": "compaction", "id": "c2", "time": {"created": H + 2}, "status": "failed", "reason": "manual",
             "error": {"type": "e", "message": "m"}},
            {"type": "compaction", "id": "c3", "time": {"created": H + 3}, "status": "running", "reason": "auto", "summary": ""},
        ]),
    );
    assert_eq!(facts.events[&(H, "compaction_auto".to_string())], 1);
    assert_eq!(facts.events[&(H, "compaction_failed".to_string())], 1);
    assert_eq!(facts.events.len(), 2);
    let usage = facts.usage[&usage_key(COMPACTION_AGENT)];
    assert_eq!(usage.steps, 0);
    assert!((usage.cost - 0.25).abs() < 1e-12);
}

#[test]
fn idle_records_the_turn_outcome_and_error() {
    let facts = fold(
        true,
        json!([
            {"type": "idle", "id": "i1", "time": {"created": H}, "outcome": "succeeded"},
            {"type": "idle", "id": "i2", "time": {"created": H}, "outcome": "failed", "error": {"type": "boom", "message": "bad"}},
        ]),
    );
    assert_eq!(facts.events[&(H, "outcome_succeeded".to_string())], 1);
    assert_eq!(facts.events[&(H, "outcome_failed".to_string())], 1);
    assert!(facts
        .errors
        .contains_key(&(H, "turn", "boom".to_string(), "bad".to_string())));
}

#[test]
fn timing_histograms_follow_the_sampling_rules() {
    let limits = ContextLimits::from([(("p1".to_string(), "m1".to_string()), 1_000)]);
    let facts = fold_with(
        true,
        &limits,
        json!([
            assistant(
                json!({"finish": "stop", "time": {"created": H, "firstToken": H + 500, "completed": H + 2_500},
                         "tokens": {"input": 100, "output": 200, "reasoning": 0, "cache": {"read": 300, "write": 100}}})
            ),
            assistant(
                json!({"finish": "tool-calls", "time": {"created": H, "firstToken": H + 100, "completed": H + 900}})
            ),
        ]),
    );
    let count = |metric: Metric| -> i64 {
        facts
            .hist
            .iter()
            .filter(|(key, _)| key.1 == metric)
            .map(|(_, n)| n)
            .sum()
    };
    // Only the first message streamed >= 100 tokens without ending in tool calls.
    assert_eq!((count(Metric::Tps), count(Metric::Ttft)), (1, 2));
    let tps_bucket = facts
        .hist
        .keys()
        .find(|key| key.1 == Metric::Tps)
        .map(|key| key.3);
    assert_eq!(tps_bucket, Some(log_bucket(100.0)));
    let fill_buckets: Vec<i64> = facts
        .hist
        .keys()
        .filter(|key| key.1 == Metric::CtxFill)
        .map(|key| key.3)
        .collect();
    assert_eq!(fill_buckets, [10, 50]);
}

#[test]
fn unknown_message_types_are_ignored() {
    let facts = fold(true, json!([{"type": "hologram", "id": "x"}]));
    assert_eq!(facts, SessionFacts::default());
}
