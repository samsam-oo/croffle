//! What the calls of one run add up to, for the [`Bill`].
//!
//! A call's stream events carry counts that are cumulative for that call,
//! and the `assistant` frames, one per content block, repeat them with a
//! placeholder for the output. The `usage` of a `result` is the CLI's own
//! sum over the calls of that one CLI turn; steering makes a run span
//! several. It leaves out a call that was cut short, whose input the stream
//! had shown, so the larger count of each kind holds. `modelUsage` is no
//! use here: after `--resume` it includes the session's earlier runs. The
//! CLI's side calls, such as an in-turn compaction, are therefore missing.

use serde_json::Value;

use crate::ai::ledger::{Bill, Tokens};

#[derive(Default)]
pub(super) struct Spend {
    /// Of the CLI turns that ended with a `result`.
    ended: Tokens,
    /// Of the finished calls of the running CLI turn.
    turn: Tokens,
    /// Of the latest call.
    call: Tokens,
    /// The latest call's message id.
    id: Option<String>,
    /// Whether the latest call is counted without its `assistant` frames.
    settled: bool,
    calls: i64,
}

impl Spend {
    pub(super) fn observe(&mut self, frame: &Value, bill: &Bill) {
        if !frame["parent_tool_use_id"].is_null() || !frame["agent_id"].is_null() {
            return;
        }
        match frame["type"].as_str() {
            Some("stream_event") => {
                let event = &frame["event"];
                match event["type"].as_str() {
                    Some("message_start") => {
                        let message = &event["message"];
                        self.begin(message["id"].as_str(), true);
                        self.call = read(&message["usage"], self.call);
                    }
                    Some("message_delta") => self.call = read(&event["usage"], self.call),
                    _ => return,
                }
            }
            Some("assistant") => {
                let message = &frame["message"];
                if !frame["error"].is_null()
                    || message["model"] == "<synthetic>"
                    || !message["usage"].is_object()
                {
                    return;
                }
                let id = message["id"].as_str();
                let known = self.calls > 0
                    && (self.id.as_deref() == id
                        || (self.settled && (id.is_none() || self.id.is_none())));
                if known && self.settled {
                    return;
                }
                if !known {
                    self.begin(id, false);
                }
                self.call = read(&message["usage"], self.call);
            }
            Some("result") => {
                let calls = self.turn.plus(self.call);
                let reported = read(&frame["usage"], Tokens::default());
                self.ended = self.ended.plus(calls.most(reported));
                self.turn = Tokens::default();
                self.call = Tokens::default();
                self.settled = true;
            }
            _ => return,
        }
        bill.total(self.calls, self.ended.plus(self.turn).plus(self.call));
    }

    fn begin(&mut self, id: Option<&str>, settled: bool) {
        self.turn = self.turn.plus(self.call);
        self.call = Tokens::default();
        self.id = id.map(str::to_owned);
        self.settled = settled;
        self.calls += 1;
    }
}

/// `earlier` counts of the same call or CLI turn, updated by what `usage`
/// names. A report of nothing but zeros, as for a request that never
/// reached the model, is none.
fn read(usage: &Value, earlier: Tokens) -> Tokens {
    let count = |value: &Value, earlier| value.as_i64().filter(|&n| n >= 0).or(earlier);
    let read = Tokens {
        input: count(&usage["input_tokens"], earlier.input),
        cache_write: count(&usage["cache_creation_input_tokens"], earlier.cache_write),
        cache_read: count(&usage["cache_read_input_tokens"], earlier.cache_read),
        output: count(&usage["output_tokens"], earlier.output),
        reasoning: count(
            &usage["output_tokens_details"]["thinking_tokens"],
            earlier.reasoning,
        ),
    };
    if read.is_empty() {
        return Tokens::default();
    }
    read
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn start(id: &str, input: i64, read: i64) -> Value {
        json!({"type":"stream_event","event":{"type":"message_start","message":{"id":id,"usage":{
            "input_tokens":input,"cache_creation_input_tokens":5,
            "cache_read_input_tokens":read,"output_tokens":1}}}})
    }

    fn delta(output: i64) -> Value {
        json!({"type":"stream_event","event":{"type":"message_delta","usage":{
            "input_tokens":null,"output_tokens":output}}})
    }

    fn block(id: &str, input: i64, read: i64) -> Value {
        json!({"type":"assistant","parent_tool_use_id":null,"message":{"id":id,"model":"m","usage":{
            "input_tokens":input,"cache_creation_input_tokens":5,
            "cache_read_input_tokens":read,"output_tokens":1}}})
    }

    fn result(input: i64, write: i64, read: i64, output: i64) -> Value {
        json!({"type":"result","subtype":"success","usage":{
            "input_tokens":input,"cache_creation_input_tokens":write,
            "cache_read_input_tokens":read,"output_tokens":output},
            "modelUsage":{"m":{"inputTokens":990000,"outputTokens":90000}}})
    }

    fn tokens(input: i64, write: i64, read: i64, output: i64) -> Tokens {
        Tokens {
            input: Some(input),
            cache_write: Some(write),
            cache_read: Some(read),
            output: Some(output),
            reasoning: None,
        }
    }

    fn spent(frames: &[Value]) -> (i64, Tokens) {
        let (mut spend, bill) = (Spend::default(), Bill::default());
        for frame in frames {
            spend.observe(frame, &bill);
        }
        bill.read()
    }

    #[test]
    fn each_call_counts_once_with_its_final_output() {
        let mut frames = vec![
            start("a", 10, 1000),
            block("a", 10, 1000),
            block("a", 10, 1000),
            delta(40),
            delta(70),
            start("b", 20, 2000),
            block("b", 20, 2000),
            delta(30),
        ];
        let sum = tokens(30, 10, 3000, 100);
        assert_eq!(spent(&frames), (2, sum), "before any result");
        frames.push(result(30, 10, 3000, 100));
        assert_eq!(spent(&frames), (2, sum), "the result repeats the sum");
        frames.push(block("b", 20, 2000));
        assert_eq!(spent(&frames), (2, sum), "a late copy");
    }

    #[test]
    fn steered_runs_add_up_their_results_and_keep_a_call_cut_short() {
        let frames = [
            start("a", 10, 1000),
            delta(50),
            start("b", 20, 2000),
            // The CLI's sum has no trace of the aborted second call.
            result(10, 5, 1000, 50),
            start("c", 30, 3000),
            delta(60),
            result(30, 5, 3000, 60),
        ];
        assert_eq!(spent(&frames), (3, tokens(60, 15, 6000, 111)));
    }

    #[test]
    fn calls_without_a_stream_count_by_message_and_nested_ones_do_not() {
        let mut nested = block("n", 500, 500);
        nested["parent_tool_use_id"] = "outer".into();
        let mut frames = vec![
            block("a", 10, 1000),
            block("a", 10, 1000),
            nested,
            block("b", 20, 2000),
        ];
        assert_eq!(spent(&frames), (2, tokens(30, 10, 3000, 2)));
        // Only the result has the real output, and calls nobody saw.
        frames.push(result(31, 10, 3000, 700));
        assert_eq!(spent(&frames), (2, tokens(31, 10, 3000, 700)));
    }

    #[test]
    fn a_run_without_usage_stays_unknown() {
        let refused = json!({"type":"assistant","error":"rate_limit","message":{
            "model":"<synthetic>","usage":{"input_tokens":0,"output_tokens":0}}});
        assert_eq!(
            spent(&[refused, result(0, 0, 0, 0)]),
            (0, Tokens::default())
        );
        let bare = json!({"type":"result","subtype":"success"});
        assert_eq!(spent(&[bare]), (0, Tokens::default()));
        let bad = json!({"type":"result","usage":{"input_tokens":-4,"output_tokens":"9"}});
        assert_eq!(spent(&[bad]), (0, Tokens::default()));
    }
}
