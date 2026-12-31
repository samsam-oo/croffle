//! Context is the last main-thread API call, not the sum of the calls in a
//! CLI turn (`result.usage`), much less the session's billing (`modelUsage`).
//! Module [`spend`](super::spend) works out what the run used from those.

use serde_json::Value;

use super::spend::Spend;
use crate::Fault;
use crate::ai::compact::Meter;

#[derive(Default)]
pub(super) struct Usage {
    spend: Spend,
    model: String,
    counts: Option<[i64; 4]>,
    streaming: bool,
    compacted: bool,
    boundaries: usize,
    statuses: usize,
    iterations: usize,
    request_iterations: usize,
    request: String,
    reported: usize,
}

impl Usage {
    pub(super) fn observe(&mut self, frame: &Value, meter: &Meter) -> Result<(), Fault> {
        // First, as a run that ends here has used something too.
        self.spend.observe(frame, &meter.bill);
        if !frame["parent_tool_use_id"].is_null() || !frame["agent_id"].is_null() {
            return Ok(());
        }
        match frame["type"].as_str() {
            Some("system") if frame["subtype"] == "init" => self.model(frame),
            Some("system") if frame["subtype"] == "compact_boundary" => {
                self.boundaries += 1;
                self.boundary(meter, frame["compact_metadata"]["pre_tokens"].as_i64());
            }
            Some("system")
                if frame["subtype"] == "status" && frame["compact_result"] == "success" =>
            {
                self.statuses += 1;
                self.boundary(meter, None);
            }
            Some("stream_event") => {
                let event = &frame["event"];
                match event["type"].as_str() {
                    Some("message_start") => {
                        self.streaming = true;
                        self.model(&event["message"]);
                        self.request(&event["message"]);
                        self.read(&event["message"]["usage"], false, meter);
                    }
                    Some("message_delta") if event["usage"].is_object() => {
                        self.read(&event["usage"], true, meter);
                    }
                    _ => {}
                }
            }
            Some("assistant") => {
                let message = &frame["message"];
                if let Some(error) = frame["error"].as_str() {
                    if matches!(error, "prompt_too_long" | "context_length_exceeded")
                        || (matches!(error, "invalid_request" | "unknown")
                            && message["content"].as_array().is_some_and(|blocks| {
                                blocks.iter().any(|block| overflow_text(&block["text"]))
                            }))
                    {
                        meter.overflow();
                        return Err(Fault::Limited);
                    }
                } else if message["model"] != "<synthetic>"
                    && message["usage"].is_object()
                    && (!self.streaming
                        || self.counts.is_none()
                        || message["stop_reason"].is_string())
                {
                    // The CLI emits an assistant frame per completed content
                    // block. Those copies do not supersede a streamed delta.
                    self.model(message);
                    self.request(message);
                    self.read(&message["usage"], false, meter);
                }
            }
            Some("result") => {
                if matches!(
                    frame["terminal_reason"].as_str(),
                    Some("prompt_too_long" | "blocking_limit" | "rapid_refill_breaker")
                ) || frame["stop_reason"] == "model_context_window_exceeded"
                    || ((frame["is_error"] == true || frame["subtype"] != "success")
                        && (overflow_text(&frame["result"])
                            || frame["errors"]
                                .as_array()
                                .is_some_and(|errors| errors.iter().any(overflow_text))))
                {
                    meter.overflow();
                    return Err(Fault::Limited);
                }
                self.streaming = false;
                self.publish(meter, window(&frame["modelUsage"], &self.model));
            }
            _ => {}
        }
        Ok(())
    }

    fn model(&mut self, message: &Value) {
        if let Some(model) = message["model"].as_str()
            && self.model != model
        {
            model.clone_into(&mut self.model);
        }
    }

    fn request(&mut self, message: &Value) {
        if let Some(id) = message["id"].as_str()
            && self.request != id
        {
            id.clone_into(&mut self.request);
            self.request_iterations = 0;
        }
    }

    fn boundary(&mut self, meter: &Meter, pre: Option<i64>) {
        let count = self.boundaries.max(self.statuses).max(self.iterations);
        if count <= self.reported {
            return;
        }
        if !self.compacted {
            if let Some(before) = pre.filter(|&n| n > 0) {
                meter.usage(before, None);
            } else {
                self.publish(meter, None);
            }
        }
        self.counts = None;
        self.compacted = true;
        self.streaming = false;
        for _ in self.reported..count {
            meter.compacted();
        }
        self.reported = count;
    }

    fn read(&mut self, usage: &Value, delta: bool, meter: &Meter) {
        // In a server-side tool loop even a message's totals can span
        // multiple contexts. A compaction entry is the summarizer's bill,
        // not a measurement of the new context.
        if let Some(iterations) = usage["iterations"].as_array().filter(|v| !v.is_empty()) {
            let count = iterations
                .iter()
                .filter(|item| item["type"] == "compaction")
                .count();
            if count > self.request_iterations {
                self.iterations += count - self.request_iterations;
                self.request_iterations = count;
                self.boundary(meter, None);
            }
            let last = iterations
                .iter()
                .rev()
                .find(|item| matches!(item["type"].as_str(), Some("message" | "compaction")));
            self.counts = last
                .filter(|item| item["type"] == "message")
                .and_then(|item| {
                    self.model(item);
                    counts(item, None)
                });
        } else {
            self.counts = counts(usage, if delta { self.counts } else { None });
        }
    }

    fn publish(&self, meter: &Meter, window: Option<i64>) {
        if let Some(used) = self
            .counts
            .and_then(|counts| counts.into_iter().try_fold(0i64, i64::checked_add))
        {
            meter.usage(used, window);
        } else if let Some(size) = window {
            meter.window(size);
        }
    }
}

/// Delta fields are cumulative for this one API request. Null or missing
/// means unchanged; in particular, the final delta may carry only output.
fn counts(usage: &Value, previous: Option<[i64; 4]>) -> Option<[i64; 4]> {
    if previous.is_none() && usage["input_tokens"].is_null() {
        return None;
    }
    let mut counts = previous.unwrap_or_default();
    for (count, field) in counts.iter_mut().zip([
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
        "output_tokens",
    ]) {
        if !usage[field].is_null() {
            *count = usage[field].as_i64().filter(|&n| n >= 0)?;
        }
    }
    Some(counts)
}

/// Never pick a side model's context window just because it was listed first.
fn window(models: &Value, model: &str) -> Option<i64> {
    let entries = models.as_object()?;
    let entry = entries.get(model).or_else(|| {
        if model.is_empty() && entries.len() == 1 {
            entries.values().next()
        } else {
            entries
                .values()
                .find(|entry| entry["canonicalModel"] == model)
        }
    })?;
    entry["contextWindow"].as_i64()
}

/// Only inspect error envelopes, never user input, generated prose or tools.
fn overflow_text(value: &Value) -> bool {
    let Some(text) = value.as_str() else {
        return false;
    };
    [
        "prompt is too long",
        "prompt too long",
        "conversation too long",
        "context length exceeded",
        "context window exceeded",
        "context_length_exceeded",
    ]
    .iter()
    .any(|phrase| {
        text.as_bytes()
            .windows(phrase.len())
            .any(|part| part.eq_ignore_ascii_case(phrase.as_bytes()))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn latest_request_includes_both_caches_and_the_final_output_not_the_turn_bill() {
        let meter = Meter::default();
        let mut usage = Usage::default();
        for message in [
            json!({"type":"assistant","message":{"usage":{"input_tokens":18000,"output_tokens":202}}}),
            json!({"type":"stream_event","event":{"type":"message_start","message":{"model":"main","usage":{
                "input_tokens":211,"output_tokens":1,"cache_read_input_tokens":12200,
                "cache_creation_input_tokens":1400,"cache_creation":{"ephemeral_5m_input_tokens":1400}
            }}}}),
            json!({"type":"stream_event","event":{"type":"message_delta","usage":{"input_tokens":null,"output_tokens":29}}}),
            json!({"type":"assistant","message":{"model":"main","usage":{"input_tokens":211,"output_tokens":1}}}),
            json!({"type":"stream_event","parent_tool_use_id":"child","event":{"type":"message_start","message":{
                "model":"aux","usage":{"input_tokens":42}
            }}}),
            json!({"type":"result","subtype":"success","is_error":false,"usage":{"input_tokens":37121},
                "modelUsage":{"aux":{"contextWindow":1000000},"main":{"contextWindow":200000,"inputTokens":73000}}
            }),
        ] {
            usage.observe(&message, &meter).expect("usage");
        }
        let reading = meter.snapshot();
        assert_eq!(reading.used, Some(13840));
        assert_eq!(reading.window, Some(200000));
    }

    #[test]
    fn compaction_drops_old_usage_and_only_a_new_request_can_replace_it() {
        let meter = Meter::default();
        let mut usage = Usage::default();
        let finish = json!({"type":"result","subtype":"success","usage":{"input_tokens":130000}});
        for message in [
            json!({"type":"assistant","message":{"usage":{"input_tokens":117000,"output_tokens":20}}}),
            json!({"type":"system","subtype":"compact_boundary","compact_metadata":{"trigger":"auto","pre_tokens":122000}}),
            finish.clone(),
        ] {
            usage.observe(&message, &meter).expect("usage");
        }
        let reading = meter.snapshot();
        assert!(reading.compacted);
        assert_eq!(reading.before, Some(122000));
        assert_eq!(reading.used, None);

        let next = json!({"type":"assistant","message":{"usage":{"input_tokens":33000,"iterations":[
            {"type":"message","input_tokens":11000,"output_tokens":101},
            {"type":"compaction","input_tokens":52,"output_tokens":10},
            {"type":"message","input_tokens":139,"cache_read_input_tokens":5100,"output_tokens":8}
        ]}}});
        usage.observe(&next, &meter).expect("new API call");
        usage.observe(&finish, &meter).expect("complete");
        assert_eq!(meter.snapshot().used, Some(5247));
    }

    #[test]
    fn boundary_status_and_repeated_usage_describe_one_applied_operation() {
        let applied = std::sync::Arc::new(crate::ai::compact::Boundaries::default());
        let mut meter = Meter::default();
        meter.track(Some(applied.clone()), 1);
        let mut usage = Usage::default();
        let boundary = json!({"type":"system","subtype":"compact_boundary",
            "compact_metadata":{"pre_tokens":120000}});
        let status = json!({"type":"system","subtype":"status","compact_result":"success"});
        let message = |id: &str| {
            json!({"type":"assistant","message":{"id":id,"model":"main",
            "usage":{"iterations":[{"type":"compaction"},{"type":"message","input_tokens":5100}]}}})
        };
        let finish = json!({"type":"result","subtype":"success","is_error":false});
        for frame in [
            boundary.clone(),
            message("first"),
            finish.clone(),
            status.clone(),
            message("first"),
            finish.clone(),
        ] {
            usage.observe(&frame, &meter).expect("confirmed compaction");
        }
        assert_eq!(applied.count(), 1);
        assert_eq!(meter.snapshot().used, Some(5100));

        usage.observe(&boundary, &meter).expect("second boundary");
        assert_eq!(meter.snapshot().used, None);
        for frame in [
            status,
            message("second"),
            message("second"),
            finish,
            json!({"type":"system","subtype":"status","compact_result":"failed"}),
            json!({"type":"system","subtype":"compact_boundary","parent_tool_use_id":"child"}),
        ] {
            usage.observe(&frame, &meter).expect("second compaction");
        }
        assert_eq!(applied.count(), 2);
        assert_eq!(meter.snapshot().used, Some(5100));
    }

    #[test]
    fn malformed_and_ambiguous_counts_do_not_become_context_readings() {
        let meter = Meter::default();
        let mut usage = Usage::default();
        let finish = json!({"type":"result","subtype":"success","usage":{"input_tokens":500123},
            "modelUsage":{"a":{"contextWindow":200000},"b":{"contextWindow":1000000}}
        });
        for counts in [
            json!({"output_tokens":8192}),
            json!({"input_tokens":50,"cache_read_input_tokens":-1}),
            json!({"input_tokens":i64::MAX,"output_tokens":1}),
        ] {
            let message = json!({"type":"assistant","message":{"usage":counts}});
            usage.observe(&message, &meter).expect("ignored usage");
            usage.observe(&finish, &meter).expect("complete");
            assert_eq!(meter.snapshot().used, None);
            assert_eq!(meter.snapshot().window, None);
        }
    }

    #[test]
    fn only_an_overflow_error_invites_recovery_not_quotas_or_generated_text() {
        let meter = Meter::default();
        let mut usage = Usage::default();
        for message in [
            json!({"type":"assistant","error":"rate_limit","message":{"content":[{"text":"Prompt too long"}]}}),
            json!({"type":"result","subtype":"success","is_error":false,"result":"prompt is too long"}),
            json!({"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"five_hour_line_reached"}),
        ] {
            usage.observe(&message, &meter).expect("not overflow");
            assert!(!meter.snapshot().overflow);
        }
        for message in [
            json!({"type":"assistant","error":"invalid_request","message":{"content":[{"text":"API Error: 400: prompt is too long"}]}}),
            json!({"type":"result","terminal_reason":"prompt_too_long","is_error":true}),
        ] {
            let meter = Meter::default();
            assert_eq!(usage.observe(&message, &meter), Err(Fault::Limited));
            assert!(meter.snapshot().overflow);
        }
    }
}
