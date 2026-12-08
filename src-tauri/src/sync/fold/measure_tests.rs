//! Timing and context-fill histograms of the fold.

use serde_json::json;

use super::tests::{assistant, fold, fold_with, usage_key, H};
use crate::hist::log_bucket;
use crate::sync::facts::{ContextLimits, Metric};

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
fn timings_are_sampled_per_variant_and_per_agent() {
    let facts = fold(
        true,
        json!([assistant(
            json!({"finish": "stop", "time": {"created": H, "firstToken": H + 500, "completed": H + 1_500},
                   "tokens": {"input": 1, "output": 200, "reasoning": 0, "cache": {"read": 0, "write": 0}}})
        )]),
    );
    let keys: Vec<(Metric, &str)> = facts
        .hist
        .keys()
        .filter(|key| key.1 != Metric::CtxFill)
        .map(|key| (key.1, key.2.as_str()))
        .collect();
    let variant = r#"["p1","m1","high"]"#;
    assert_eq!(
        keys,
        [
            (Metric::Tps, variant),
            (Metric::Ttft, variant),
            (Metric::AgentTps, "build"),
            (Metric::AgentTtft, "build"),
        ]
    );
}

#[test]
fn steps_without_prompt_tokens_have_no_context_fill() {
    // Given a step that failed before sending anything, on a model with a known context
    let limits = ContextLimits::from([(("p1".to_string(), "m1".to_string()), 1_000)]);
    let failed = assistant(json!({"time": {"created": H}, "tokens": null,
                                  "error": {"type": "provider.auth", "message": "m"}}));
    // When it is folded
    let facts = fold_with(true, &limits, json!([failed]));
    // Then it counts as a step but adds no 0 % fill sample
    assert_eq!(facts.usage[&usage_key("build")].steps, 1);
    assert!(facts.hist.keys().all(|key| key.1 != Metric::CtxFill));
}
