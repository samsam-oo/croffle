//! What the calls of one run add up to, for the [`Bill`].
//!
//! A call's stream events carry counts that are cumulative for that call,
//! and the `assistant` frames, one per content block, repeat them with a
//! placeholder for the output. The `usage` of a `result` is the CLI's own
//! sum over the calls of that one CLI turn; steering makes a run span
//! several. It leaves out a call that was cut short, whose input the stream
//! had shown, so the larger count of each kind holds.
//!
//! Neither shows the CLI's side calls: the summary of a compaction, and the
//! models that read and search the web. They are only in the `modelUsage` of
//! a `result`, which counts all calls of the process by model. After
//! `--resume`, forks included, it starts from where the session's last
//! process ended: the last `cost-state` line of the transcript, which a
//! process appends when it exits by itself. [`Baseline`] notes how long the
//! transcript is before the run and [`settle`] reads that line after it, so
//! what `modelUsage` grew by, less the calls seen, is what the side calls
//! used. A call that was cut short is in there with a better estimate of its
//! output than the stream had.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::ai::ledger::{Bill, Over, Part, Parts, Tokens, files, named, sum};
use crate::usage::prices;

/// The CLI's directory of transcripts, one directory in it per working
/// directory.
const PROJECTS: &str = "projects";
/// How the line of a process that ended starts.
const STATE: &[u8] = br#"{"type":"cost-state","#;
/// Most of a transcript that is searched for it, from the end.
const SEARCH: u64 = 32 * 1024 * 1024;
const BLOCK: usize = 256 * 1024;
const MAX_STATE: usize = 64 * 1024;
const MAX_MODELS: usize = 64;

#[derive(Default)]
pub(super) struct Spend {
    /// Of the finished calls of the running CLI turn.
    turn: Tokens,
    /// Of the latest call.
    call: Tokens,
    /// The latest call's message id.
    id: Option<String>,
    /// Whether the latest call is counted without its `assistant` frames.
    settled: bool,
    /// Whether there was a call at all.
    called: bool,
    /// Whether a `result` came and no other CLI turn began since.
    ended: bool,
}

impl Spend {
    pub(super) fn observe(&mut self, frame: &Value, bill: &Bill) {
        let kind = frame["type"].as_str();
        if self.ended && matches!(kind, Some("system" | "stream_event" | "assistant")) {
            self.ended = false;
            bill.models(None);
        }
        if !frame["parent_tool_use_id"].is_null() || !frame["agent_id"].is_null() {
            return;
        }
        match kind {
            Some("stream_event") => {
                let event = &frame["event"];
                match event["type"].as_str() {
                    Some("message_start") => {
                        let message = &event["message"];
                        self.begin(message["id"].as_str(), true, bill);
                        self.count(&message["model"], &message["usage"], bill);
                    }
                    Some("message_delta") => self.count(&Value::Null, &event["usage"], bill),
                    _ => {}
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
                let known = self.called
                    && (self.id.as_deref() == id
                        || (self.settled && (id.is_none() || self.id.is_none())));
                if known && self.settled {
                    return;
                }
                if !known {
                    self.begin(id, false, bill);
                }
                self.count(&message["model"], &message["usage"], bill);
            }
            Some("result") => {
                let calls = self.turn.plus(self.call);
                let reported = read(&frame["usage"], Tokens::default());
                let more = calls.most(reported).since(calls);
                bill.settled(more.unwrap_or_default());
                bill.models(models(&frame["modelUsage"]));
                self.turn = Tokens::default();
                self.call = Tokens::default();
                self.settled = true;
                self.ended = true;
            }
            _ => {}
        }
    }

    fn begin(&mut self, id: Option<&str>, settled: bool, bill: &Bill) {
        self.turn = self.turn.plus(self.call);
        self.call = Tokens::default();
        self.id = id.map(str::to_owned);
        self.settled = settled;
        self.called = true;
        // Fast mode can be refused call by call, and only a fast one says so.
        bill.call(Some(false));
    }

    fn count(&mut self, model: &Value, usage: &Value, bill: &Bill) {
        self.call = read(usage, self.call);
        let fast = usage["speed"].as_str().map(|speed| speed == "fast");
        bill.used(model.as_str(), fast, self.call);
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
        cache_write_1h: count(
            &usage["cache_creation"]["ephemeral_1h_input_tokens"],
            earlier.cache_write_1h,
        ),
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

/// Totals by model name, as [`named`] gives it.
pub(in crate::ai) type Models = HashMap<String, Tokens>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Used {
    input_tokens: i64,
    output_tokens: i64,
    cache_read_input_tokens: i64,
    cache_creation_input_tokens: i64,
    #[serde(rename = "cacheCreationEphemeral1hInputTokens")]
    hour: Option<i64>,
    thinking_tokens: Option<i64>,
}

fn models(usage: &Value) -> Option<Models> {
    if usage.as_object()?.len() > MAX_MODELS {
        return None;
    }
    merge(HashMap::deserialize(usage).ok()?)
}

/// `None` if any of it cannot be a count of a model.
fn merge(used: HashMap<String, Used>) -> Option<Models> {
    let mut models = Models::new();
    for (name, used) in used {
        let tokens = Tokens {
            input: Some(used.input_tokens),
            cache_write: Some(used.cache_creation_input_tokens),
            cache_write_1h: used.hour,
            cache_read: Some(used.cache_read_input_tokens),
            output: Some(used.output_tokens),
            reasoning: used.thinking_tokens,
        };
        // A negative count is no growth from nothing.
        let tokens = tokens.since(Tokens::default())?;
        let sum = models.entry(named(&name)?.to_owned()).or_default();
        *sum = sum.plus(tokens);
    }
    Some(models)
}

/// Where `modelUsage` starts from in a run.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::ai) enum Baseline {
    /// A session of its own.
    #[default]
    Zero,
    /// The transcript in the profile that the run goes on with, and its
    /// length before.
    Saved(PathBuf, u64),
    Unknown,
}

impl Baseline {
    /// Notes the transcript of the session `resume`, before the CLI gets the
    /// prompt. Only looks it up; [`settle`] reads it.
    pub(in crate::ai) fn note(home: Option<&Path>, resume: Option<&str>) -> Self {
        let Some(session) = resume else {
            return Self::Zero;
        };
        let found = home.filter(|_| super::canonical(session));
        found
            .and_then(|home| transcript(home, session))
            .map_or(Self::Unknown, |(path, len)| Self::Saved(path, len))
    }

    fn read(&self, home: Option<&Path>) -> Option<Models> {
        match self {
            Self::Zero => Some(Models::new()),
            Self::Saved(path, len) => saved(&files::open(home?, path)?, *len),
            Self::Unknown => None,
        }
    }
}

/// The one transcript of `session`, relative to `home`, and its length.
fn transcript(home: &Path, session: &str) -> Option<(PathBuf, u64)> {
    let name = format!("{session}.jsonl");
    let mut found = None;
    for dir in fs::read_dir(home.join(PROJECTS)).ok()? {
        let dir = dir.ok()?;
        if !dir.file_type().ok()?.is_dir() {
            continue;
        }
        if let Ok(meta) = fs::symlink_metadata(dir.path().join(&name))
            && meta.is_file()
        {
            let path = Path::new(PROJECTS).join(dir.file_name()).join(&name);
            if found.replace((path, meta.len())).is_some() {
                return None;
            }
        }
    }
    found
}

/// The totals of the last process that ended within the first `len` bytes of
/// a transcript: none before the first one, `None` if they cannot be told.
fn saved(file: &File, len: u64) -> Option<Models> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct State {
        model_usage: HashMap<String, Used>,
    }

    if file.metadata().ok()?.len() < len {
        return None;
    }
    let mut block = vec![0; BLOCK];
    let mut end = len;
    loop {
        let start = end.saturating_sub(BLOCK as u64);
        let block = &mut block[..usize::try_from(end - start).ok()?];
        file.read_exact_at(block, start).ok()?;
        let mut before = block.len();
        loop {
            // The start of a line: after a line break, or of the file.
            let at = match block[..before].iter().rposition(|&byte| byte == b'\n') {
                Some(line_break) => {
                    before = line_break;
                    line_break + 1
                }
                None if start == 0 && before > 0 => {
                    before = 0;
                    0
                }
                None => break,
            };
            if block[at..].starts_with(STATE)
                && let Some(line) = line(file, start + at as u64, len).ok()?
            {
                let state: State = serde_json::from_slice(&line).ok()?;
                return merge(state.model_usage);
            }
        }
        if start == 0 {
            return Some(Models::new());
        }
        if len - start >= SEARCH {
            return None;
        }
        // Far enough back into this block for a line that starts before it.
        end = start + STATE.len() as u64;
    }
}

/// The line at `start`; `None` if a process was killed while it wrote it.
fn line(file: &File, start: u64, len: u64) -> io::Result<Option<Vec<u8>>> {
    let left = usize::try_from(len - start).unwrap_or(usize::MAX);
    let mut line = vec![0; left.min(MAX_STATE)];
    file.read_exact_at(&mut line, start)?;
    if let Some(end) = line.iter().position(|&byte| byte == b'\n') {
        line.truncate(end);
        return Ok(Some(line));
    }
    if left > MAX_STATE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(None)
}

/// Adds the CLI's side calls to the calls seen, and returns whether the
/// parts now hold every call of the run. Otherwise they are left as they are.
pub(in crate::ai) fn settle(
    parts: &mut Parts,
    models: Option<Models>,
    baseline: Baseline,
    over: &Over,
) -> bool {
    let Some(models) = models else {
        return false;
    };
    let left = baseline
        .read(over.home.as_deref())
        .and_then(|before| beside(parts, models, &before));
    let Some(left) = left else {
        return false;
    };
    for (model, tokens) in left {
        if tokens.is_empty() {
            continue;
        }
        let ours = |part: &Part| !part.side && part.model == model;
        // Without a prompt it is no call, but a better estimate of the
        // output of one that was cut short.
        if tokens.prompt() == 0
            && let Some(at) = parts.0.iter().rposition(ours)
        {
            parts.raise(at, tokens);
            continue;
        }
        let fast = if over.compaction {
            over.fast
        } else {
            parts.0.iter().any(|part| ours(part) && part.fast)
        };
        parts.add(Part {
            side: !over.compaction,
            // The sum of several calls says nothing about any one of them,
            // but a summary is one call with nearly all of it.
            long: over.compacted && prices::long(&model, tokens.prompt()),
            fast,
            tokens,
            model,
        });
    }
    true
}

/// What `models` grew by since `before` beyond the calls in `parts`, by
/// model; `None` if the two do not fit.
fn beside(parts: &Parts, mut models: Models, before: &Models) -> Option<Vec<(String, Tokens)>> {
    let missing = |model: &String| !models.contains_key(model);
    if parts.0.iter().any(|part| missing(&part.model)) || before.keys().any(missing) {
        return None;
    }
    for (model, tokens) in &mut models {
        let grown = tokens.since(before.get(model).copied().unwrap_or_default())?;
        let seen = sum(parts.0.iter().filter(|part| part.model == *model));
        // Reasoning has no price of its own, so it alone rules nothing out.
        *tokens = grown.since(Tokens {
            reasoning: grown.reasoning.min(seen.reasoning),
            ..seen
        })?;
    }
    let mut left: Vec<_> = models.into_iter().collect();
    left.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    Some(left)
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
            ..Tokens::default()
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

    const SESSION: &str = "5e1f0c7a-7c1e-4000-8000-0000000000a2";

    /// The parts of a run on `m`, and whether they are complete.
    fn settled(frames: &[Value], baseline: Baseline, over: &Over) -> (Vec<Part>, bool) {
        let (mut spend, bill) = (Spend::default(), Bill::default());
        for frame in frames {
            spend.observe(frame, &bill);
        }
        let (mut parts, models) = bill.take();
        let complete = settle(&mut parts, models, baseline, over);
        (parts.0, complete)
    }

    fn over(home: Option<&Path>) -> Over {
        Over {
            home: home.map(Path::to_owned),
            compaction: false,
            compacted: false,
            fast: false,
        }
    }

    fn part(side: bool, model: &str, tokens: Tokens) -> Part {
        Part {
            side,
            model: model.to_owned(),
            fast: false,
            long: false,
            tokens,
        }
    }

    fn total(model: &str, [input, write, read, output]: [i64; 4]) -> Value {
        json!({model:{"inputTokens":input,"cacheCreationInputTokens":write,
            "cacheReadInputTokens":read,"outputTokens":output,"costUSD":0.5}})
    }

    /// A `result` with the usage of one CLI turn and the process's totals.
    fn reported(usage: [i64; 4], models: &[Value]) -> Value {
        let mut frame = result(usage[0], usage[1], usage[2], usage[3]);
        let all = models.iter().filter_map(Value::as_object).flatten();
        frame["modelUsage"] = all.map(|(k, v)| (k.clone(), v.clone())).collect();
        frame
    }

    fn state(models: &Value) -> String {
        let mut line = String::from_utf8_lossy(STATE).into_owned();
        line.push_str(&format!("\"modelUsage\":{models}}}\n"));
        line
    }

    /// A profile whose transcript of [`SESSION`] holds `text`.
    fn profile(text: &str) -> tempfile::TempDir {
        let home = tempfile::tempdir().expect("profile");
        let work = home.path().join("projects/-work");
        fs::create_dir_all(&work).expect("project");
        fs::write(work.join(format!("{SESSION}.jsonl")), text).expect("transcript");
        home
    }

    #[test]
    fn a_resumed_session_leaves_out_what_its_earlier_processes_used() {
        let home = profile(&state(&total("m", [500, 50, 5000, 600])));
        let path = Some(home.path());
        let frames = [
            start("a", 10, 1000),
            delta(40),
            reported(
                [10, 5, 1000, 40],
                &[
                    total("m", [510, 55, 6000, 640]),
                    total("web-20261230", [333, 0, 0, 33]),
                ],
            ),
        ];
        let main = part(false, "", tokens(10, 5, 1000, 40));
        // The stream of `start` names no model, so nothing fits.
        let baseline = Baseline::note(path, Some(SESSION));
        assert_eq!(settled(&frames, baseline, &over(path)), (vec![main], false));

        let mut frames = frames;
        frames[0]["event"]["message"]["model"] = "m".into();
        let baseline = Baseline::note(path, Some(SESSION));
        // The run itself appends its own state before it is settled.
        let transcript = home.path().join(format!("projects/-work/{SESSION}.jsonl"));
        let mut text = fs::read_to_string(&transcript).expect("transcript");
        text.push_str(&state(&total("m", [510, 55, 6000, 640])));
        fs::write(&transcript, text).expect("longer transcript");
        let main = part(false, "m", tokens(10, 5, 1000, 40));
        let web = part(true, "web", tokens(333, 0, 0, 33));
        assert_eq!(
            settled(&frames, baseline, &over(path)),
            (vec![main.clone(), web], true)
        );
        // Without a baseline, and with one that is larger than the total.
        assert_eq!(
            settled(&frames, Baseline::Unknown, &over(path)),
            (vec![main.clone()], false)
        );
        let more = profile(&state(&total("m", [511, 50, 5000, 600])));
        let path = Some(more.path());
        assert_eq!(
            settled(&frames, Baseline::note(path, Some(SESSION)), &over(path)),
            (vec![main], false)
        );
    }

    #[test]
    fn a_summary_during_a_turn_is_beside_it_and_priced_by_its_prompt() {
        let haiku = "claude-haiku-5-5";
        let mut call = start("a", 10, 90_000);
        call["event"]["message"]["model"] = "claude-haiku-5-5-20261015".into();
        call["event"]["message"]["usage"]["speed"] = "fast".into();
        call["event"]["message"]["usage"]["cache_creation"] =
            json!({"ephemeral_1h_input_tokens":3});
        let mut sum = total(haiku, [17, 75, 191_000, 750]);
        sum[haiku]["cacheCreationEphemeral1hInputTokens"] = 43.into();
        let frames = [call, delta(50), reported([10, 5, 90_000, 50], &[sum])];
        let mut run = over(None);
        run.compacted = true;
        let main = Part {
            fast: true,
            ..part(
                false,
                haiku,
                Tokens {
                    cache_write_1h: Some(3),
                    ..tokens(10, 5, 90_000, 50)
                },
            )
        };
        let summary = Part {
            side: true,
            long: true,
            tokens: Tokens {
                cache_write_1h: Some(40),
                ..tokens(7, 70, 101_000, 700)
            },
            ..main.clone()
        };
        assert_eq!(
            settled(&frames, Baseline::Zero, &run),
            (vec![main, summary], true)
        );
    }

    #[test]
    fn a_call_cut_short_by_steering_only_gets_its_better_output() {
        let model = |mut frame: Value| {
            frame["event"]["message"]["model"] = "m".into();
            frame
        };
        let mut frames = vec![
            model(start("a", 10, 1000)),
            reported([0, 0, 0, 0], &[total("m", [10, 5, 1000, 6])]),
            model(start("b", 20, 1000)),
            delta(50),
            reported([20, 5, 1000, 50], &[total("m", [30, 10, 2000, 56])]),
        ];
        let run = over(None);
        assert_eq!(
            settled(&frames, Baseline::Zero, &run),
            (vec![part(false, "m", tokens(30, 10, 2000, 56))], true)
        );
        // Killed before the second result: only what the stream showed.
        frames.pop();
        assert_eq!(
            settled(&frames, Baseline::Zero, &run),
            (vec![part(false, "m", tokens(30, 10, 2000, 51))], false)
        );
    }

    #[test]
    fn a_fork_that_compacts_used_what_the_total_grew_by() {
        let home = profile(&state(&total("m", [374, 400, 4000, 195])));
        let path = Some(home.path());
        let frames = [reported([0; 4], &[total("m", [381, 470, 4900, 895])])];
        let run = Over {
            compaction: true,
            compacted: true,
            fast: true,
            ..over(path)
        };
        let summary = Part {
            fast: true,
            ..part(false, "m", tokens(7, 70, 900, 700))
        };
        assert_eq!(
            settled(&frames, Baseline::note(path, Some(SESSION)), &run),
            (vec![summary], true)
        );
    }

    #[test]
    fn a_result_without_whole_totals_keeps_the_calls_seen() {
        let mut call = start("a", 10, 1000);
        call["event"]["message"]["model"] = "m".into();
        let main = vec![part(false, "m", tokens(10, 5, 1000, 1))];
        for models in [
            json!({"m":{"inputTokens":10,"outputTokens":1}}),
            total("m", [10, 5, 1000, -1]),
            total("two words", [10, 5, 1000, 1]),
            total("other", [10, 5, 1000, 1]),
            total("m", [9, 5, 1000, 1]),
            Value::Null,
        ] {
            let mut end = result(10, 5, 1000, 1);
            end["modelUsage"] = models.clone();
            assert_eq!(
                settled(&[call.clone(), end], Baseline::Zero, &over(None)),
                (main.clone(), false),
                "{models}"
            );
        }
    }

    #[test]
    fn the_baseline_is_the_last_whole_state_within_the_length() {
        let state = |n: i64| state(&total("m", [n, 0, 0, 0]));
        let message = |len: usize| format!("{{\"type\":\"user\",\"x\":\"{}\"}}\n", "y".repeat(len));
        let quoted = r#"{"type":"user","x":"\n{\"type\":\"cost-state\","}"#.to_owned() + "\n";
        let read = |text: &str, len: usize| {
            let home = profile(text);
            let baseline =
                Baseline::Saved(format!("projects/-work/{SESSION}.jsonl").into(), len as u64);
            let models = baseline.read(Some(home.path()))?;
            Some(models.get("m").and_then(|tokens| tokens.input))
        };
        let whole = |text: &str| read(text, text.len());
        assert_eq!(whole(""), Some(None));
        assert_eq!(whole(&message(10)), Some(None));
        assert_eq!(whole(&state(1)), Some(Some(1)));
        assert_eq!(
            whole(&(state(1) + &state(2) + &message(3) + &quoted)),
            Some(Some(2))
        );
        let torn = state(1) + &message(3) + &state(2);
        assert_eq!(read(&torn, torn.len() - 1), Some(Some(1)));
        assert_eq!(read(&state(1), state(1).len() + 1), None);
        assert_eq!(
            whole(&(state(1) + "{\"type\":\"cost-state\",\"modelUsage\":7}\n")),
            None
        );
        // Wherever a block of the search happens to start in the line.
        let line = state(1).len();
        for cut in 0..=STATE.len() + 2 {
            let text = message(9) + &state(1) + &message(BLOCK - line - cut);
            assert_eq!(whole(&text), Some(Some(1)), "{cut}");
        }
        for before in 0..=STATE.len() + 2 {
            let junk = message(0).len();
            let text = message(9) + &state(1) + &message(BLOCK - line - junk + before);
            assert_eq!(whole(&text), Some(Some(1)), "{before}");
        }
        let far = usize::try_from(SEARCH).expect("size") + BLOCK;
        assert_eq!(whole(&(state(1) + &message(far))), None);
    }

    #[test]
    fn only_one_real_transcript_of_the_session_is_noted() {
        let home = profile("12345");
        let path = Some(home.path());
        let name = format!("projects/-work/{SESSION}.jsonl");
        let noted = Baseline::Saved(name.clone().into(), 5);
        assert_eq!(Baseline::note(path, Some(SESSION)), noted);
        assert_eq!(Baseline::note(path, None), Baseline::Zero);
        for other in ["../../x", "0199a5e0-7c1e-7000-8000-0000000000a1"] {
            assert_eq!(Baseline::note(path, Some(other)), Baseline::Unknown);
        }
        let second = home.path().join("projects/-moved");
        fs::create_dir(&second).expect("project");
        fs::write(second.join(format!("{SESSION}.jsonl")), "").expect("transcript");
        assert_eq!(Baseline::note(path, Some(SESSION)), Baseline::Unknown);
        fs::remove_dir_all(&second).expect("remove");
        let real = home.path().join("elsewhere");
        fs::rename(home.path().join(&name), &real).expect("move");
        std::os::unix::fs::symlink(&real, home.path().join(&name)).expect("link");
        assert_eq!(Baseline::note(path, Some(SESSION)), Baseline::Unknown);
    }
}
