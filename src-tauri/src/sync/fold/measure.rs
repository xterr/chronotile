//! Per-step measurements of an assistant message: timing and context
//! histograms, and tool calls (status, duration, repeats, files, skills).

use serde_json::Value;

use super::Folder;
use crate::api::message::{Assistant, ToolCall, ToolStatus};
use crate::api::types::Tokens;
use crate::hist::{fill_bucket, log_bucket};
use crate::sync::facts::{input_hash, variant_key, FileAgg, Metric};

const TPS_MIN_OUTPUT: i64 = 100;

fn string_field<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| input.get(key).and_then(Value::as_str))
}

impl Folder<'_> {
    /// Throughput and latency are sampled per model variant and per agent.
    pub(super) fn timings(&mut self, hour: i64, message: &Assistant, tokens: Tokens) {
        let model = &message.model;
        let variant = variant_key(
            &model.provider_id,
            &model.id,
            model.variant.as_deref().unwrap_or_default(),
        );
        let agent = message.agent.as_str();
        let time = message.time;
        if let (Some(first), Some(done)) = (time.first_token, time.completed) {
            let streaming_ms = done - first;
            let tool_turn = message.finish.as_deref() == Some("tool-calls");
            if tokens.output >= TPS_MIN_OUTPUT && !tool_turn && streaming_ms > 0 {
                let tps = tokens.output as f64 / (streaming_ms as f64 / 1000.0);
                let bucket = log_bucket(tps);
                self.hist(hour, Metric::Tps, &variant, bucket);
                self.hist(hour, Metric::AgentTps, agent, bucket);
            }
        }
        if let Some(first) = time.first_token {
            let bucket = log_bucket((first - time.created) as f64);
            self.hist(hour, Metric::Ttft, &variant, bucket);
            self.hist(hour, Metric::AgentTtft, agent, bucket);
        }
        let model_key = format!("{}/{}", model.provider_id, model.id);
        let limit_key = (model.provider_id.clone(), model.id.clone());
        let prompt = tokens.input + tokens.cache.read + tokens.cache.write;
        if let Some(&context) = self.limits.get(&limit_key).filter(|context| **context > 0) {
            // A step that reports no prompt tokens (it failed before the
            // request) was never measured; a 0 % sample would skew the fill.
            if prompt > 0 {
                let fill = prompt as f64 / context as f64;
                self.hist(hour, Metric::CtxFill, &model_key, fill_bucket(fill));
            }
        }
    }

    pub(super) fn tool(&mut self, hour: i64, ts: i64, call: &ToolCall) {
        let name = call.name.as_str();
        let status = call.state.status();
        let duration = call.duration_ms();
        let row = self
            .facts
            .tools
            .entry((hour, name.to_string()))
            .or_default();
        row.calls += 1;
        match status {
            ToolStatus::Completed => row.succeeded += 1,
            ToolStatus::Error => row.failed += 1,
            ToolStatus::Unfinished => row.unfinished += 1,
        }
        if let Some(ms) = duration {
            row.total_ms += ms;
            self.hist(hour, Metric::ToolMs, name, log_bucket(ms as f64));
        }
        if status == ToolStatus::Error {
            let message = call
                .state
                .error
                .as_ref()
                .map_or("", |err| err.message.as_str());
            self.error(hour, "tool", name, message);
        }
        let input = &call.state.input;
        *self
            .facts
            .repeats
            .entry((hour, name.to_string(), input_hash(input)))
            .or_default() += 1;
        let counter: Option<fn(&mut FileAgg) -> &mut i64> = match name {
            "read" => Some(|file| &mut file.reads),
            "edit" => Some(|file| &mut file.edits),
            "write" => Some(|file| &mut file.writes),
            _ => None,
        };
        if let (Some(counter), Some(path)) = (counter, string_field(input, &["filePath", "path"])) {
            *counter(
                self.facts
                    .files
                    .entry((path.to_string(), hour))
                    .or_default(),
            ) += 1;
        }
        if name == "skill" {
            if let Some(id) = string_field(input, &["id", "name"]) {
                self.skill(ts, id, true);
            }
        }
    }
}
