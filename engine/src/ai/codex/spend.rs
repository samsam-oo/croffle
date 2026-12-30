//! What the calls of one run add up to, for the [`Bill`].
//!
//! `thread/tokenUsage/updated` names the last call and the thread's running
//! total, which on a resumed thread includes earlier turns. Codex also
//! repeats it without a new call, so a run counts what the total grew by,
//! and an unchanged one adds nothing. Codex sends a resumed thread's total
//! before the turn starts; without that the first call counts by itself.
//!
//! With OpenAI as the provider the total leaves out the summary of a
//! compaction, during a turn or by itself. The thread's own file has it: a
//! `token_usage_record` line for every response, and a `compacted` line that
//! names the response with the summary. A resumed thread goes on in the same
//! file, so [`Rollout`] notes its length before the turn and [`settle`]
//! reads what came after once the run is over. An ephemeral thread has none.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::ai::ledger::{Bill, Over, Part, Parts, Tokens, files, named, sum};
use crate::usage::prices;

/// Most of a thread's file that one run may have added, pictures included.
const MAX_ADDED: u64 = 256 * 1024 * 1024;
/// A `compacted` line holds the messages that were kept.
const MAX_LINE: u64 = 32 * 1024 * 1024;
/// The type of a line stands within its first bytes.
const HEAD: u64 = 256;

pub(super) struct Spend {
    /// The thread's total so far; `None` while a resumed one is unknown.
    seen: Option<Tokens>,
    called: bool,
}

impl Spend {
    pub(super) fn new(resumed: bool) -> Self {
        Self {
            seen: (!resumed).then(Tokens::default),
            called: false,
        }
    }

    /// The `tokenUsage` of an earlier turn, or from before this one.
    pub(super) fn carried(&mut self, usage: &Value) {
        if !self.called
            && let Some(total) = read(&usage["total"])
        {
            self.seen = Some(total);
        }
    }

    /// The `tokenUsage` of this run's turn.
    pub(super) fn observe(&mut self, usage: &Value, bill: &Bill) {
        let Some(total) = read(&usage["total"]) else {
            return;
        };
        let grown = self.seen.and_then(|seen| total.since(seen));
        self.seen = Some(total);
        // An unknown or restarted total says nothing about this call.
        let Some(call) = grown.or_else(|| read(&usage["last"])) else {
            return;
        };
        if call.is_empty() {
            return;
        }
        self.called = true;
        bill.call(None);
        bill.used(None, None, call);
    }
}

/// A usage breakdown. Its input includes what was read from and written to
/// the cache, and its output the reasoning.
fn read(usage: &Value) -> Option<Tokens> {
    let count = |name: &str| usage[name].as_i64().filter(|&n| n >= 0);
    Some(fresh(Tokens {
        input: Some(count("inputTokens")?),
        cache_write: count("cacheWriteInputTokens"),
        cache_write_1h: None,
        cache_read: count("cachedInputTokens"),
        output: count("outputTokens"),
        reasoning: count("reasoningOutputTokens"),
    }))
}

/// Takes what was read from and written to the cache out of the input.
fn fresh(tokens: Tokens) -> Tokens {
    let cached = tokens
        .cache_read
        .unwrap_or(0)
        .saturating_add(tokens.cache_write.unwrap_or(0));
    Tokens {
        input: tokens
            .input
            .map(|input| input.saturating_sub(cached).max(0)),
        ..tokens
    }
}

/// The file of the thread, and its length before the turn.
pub(in crate::ai) struct Rollout {
    path: PathBuf,
    from: u64,
}

impl Rollout {
    /// Of the `thread` that Codex started or `resumed`, before its turn.
    pub(super) fn note(thread: &Value, resumed: bool) -> Option<Self> {
        let path = PathBuf::from(thread["path"].as_str()?);
        let from = if resumed {
            fs::symlink_metadata(&path).ok()?.len()
        } else {
            0
        };
        Some(Self { path, from })
    }
}

/// What a run added to its thread's file.
#[derive(Default)]
struct Added {
    responses: Vec<Response>,
    /// The responses that summarized the thread. A compaction that names
    /// none is an empty one.
    summaries: HashSet<String>,
}

struct Response {
    id: String,
    model: Option<String>,
    tokens: Tokens,
    /// Of this run, and not of one that came after it.
    ours: bool,
}

#[derive(Deserialize)]
struct Line<T> {
    payload: T,
}

#[derive(Deserialize)]
struct Usage {
    turn_id: Option<String>,
    response_id: String,
    model: Option<String>,
    usage: Counts,
}

#[derive(Deserialize)]
struct Counts {
    input_tokens: i64,
    cached_input_tokens: Option<i64>,
    cache_write_input_tokens: Option<i64>,
    output_tokens: i64,
    reasoning_output_tokens: Option<i64>,
}

#[derive(Deserialize)]
struct Compacted {
    compaction_response_id: Option<String>,
}

/// `None` if the file, or a line that matters, cannot be read.
fn added(home: &Path, rollout: &Rollout, turn: Option<&str>) -> Option<Added> {
    let mut file = files::open(home, &files::within(home, &rollout.path)?)?;
    let len = file.metadata().ok()?.len().checked_sub(rollout.from)?;
    if len > MAX_ADDED {
        return None;
    }
    file.seek(SeekFrom::Start(rollout.from)).ok()?;
    parse(BufReader::new(file.take(len)), turn)
}

fn parse(mut lines: BufReader<std::io::Take<File>>, turn: Option<&str>) -> Option<Added> {
    let mut added = Added::default();
    let mut seen = HashSet::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        lines
            .by_ref()
            .take(HEAD)
            .read_until(b'\n', &mut line)
            .ok()?;
        if line.is_empty() {
            return Some(added);
        }
        let kind = kind(&line);
        let (usage, compacted) = (kind == b"token_usage_record", kind == b"compacted");
        if !usage && !compacted {
            if !line.ends_with(b"\n") {
                lines.skip_until(b'\n').ok()?;
            }
            continue;
        }
        if !line.ends_with(b"\n") {
            lines
                .by_ref()
                .take(MAX_LINE)
                .read_until(b'\n', &mut line)
                .ok()?;
            // Too long, or Codex was killed while it wrote it.
            if !line.ends_with(b"\n") {
                return None;
            }
        }
        if compacted {
            let line: Line<Compacted> = serde_json::from_slice(&line).ok()?;
            let id = line.payload.compaction_response_id;
            added.summaries.insert(id.unwrap_or_default());
            continue;
        }
        let Usage {
            turn_id,
            response_id: id,
            model,
            usage,
        } = serde_json::from_slice::<Line<Usage>>(&line).ok()?.payload;
        if !seen.insert(id.clone()) {
            continue;
        }
        let tokens = Tokens {
            input: Some(usage.input_tokens),
            cache_write: usage.cache_write_input_tokens,
            cache_write_1h: None,
            cache_read: usage.cached_input_tokens,
            output: Some(usage.output_tokens),
            reasoning: usage.reasoning_output_tokens,
        };
        added.responses.push(Response {
            id,
            model: model.as_deref().and_then(named).map(str::to_owned),
            // A negative count is no growth from nothing.
            tokens: fresh(tokens.since(Tokens::default())?),
            ours: turn.is_none() || turn == turn_id.as_deref(),
        });
    }
}

/// The type of the line that starts with `head`: the first one named, before
/// any payload.
fn kind(head: &[u8]) -> &[u8] {
    const TYPE: &[u8] = br#""type":""#;
    let Some(at) = head.windows(TYPE.len()).position(|part| part == TYPE) else {
        return &[];
    };
    let name = &head[at + TYPE.len()..];
    let end = name.iter().position(|&byte| byte == b'"');
    &name[..end.unwrap_or(0)]
}

/// Replaces the calls seen by those in the file of the thread, the summaries
/// of compactions included, if it has them all. Returns whether the parts
/// hold every call that is known of.
pub(in crate::ai) fn settle(
    parts: &mut Parts,
    rollout: Option<Rollout>,
    turn: Option<&str>,
    over: &Over,
) -> bool {
    let added = rollout
        .zip(over.home.as_deref())
        .and_then(|(rollout, home)| added(home, &rollout, turn));
    let Some(added) = added else {
        return !over.compacted;
    };
    let Added {
        responses,
        summaries,
    } = added;
    let known = |id: &String| responses.iter().any(|response| response.id == *id);
    let complete = summaries.iter().all(known);
    // Responses do not name the model where the stream did not either.
    let fallback = parts.0.first().map(|part| part.model.clone());
    let mut all = Parts::default();
    let mut summarized = false;
    for response in responses.into_iter().filter(|response| response.ours) {
        let summary = summaries.contains(&response.id);
        summarized |= summary;
        let model = response.model.or_else(|| fallback.clone());
        let model = model.unwrap_or_default();
        all.add(Part {
            side: summary && !over.compaction,
            long: prices::long(&model, response.tokens.prompt()),
            model,
            fast: over.fast,
            tokens: response.tokens,
        });
    }
    let complete = complete && (summarized || !over.compacted);
    // Other providers than OpenAI have the summaries in the total.
    let seen = parts.total();
    let main = sum(all.0.iter().filter(|part| !part.side));
    if main.since(seen).is_none() && all.total() != seen {
        return !over.compacted && summaries.is_empty();
    }
    all.0.sort_by_key(|part| part.side);
    *parts = all;
    complete
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn counts([input, cached, output, reasoning]: [i64; 4]) -> Value {
        json!({"inputTokens":input,"cachedInputTokens":cached,
               "outputTokens":output,"reasoningOutputTokens":reasoning,
               "totalTokens":input + output})
    }

    fn usage(last: [i64; 4], total: [i64; 4]) -> Value {
        json!({"last": counts(last), "total": counts(total)})
    }

    fn tokens(input: i64, read: i64, output: i64, reasoning: i64) -> Tokens {
        Tokens {
            input: Some(input),
            cache_read: Some(read),
            output: Some(output),
            reasoning: Some(reasoning),
            ..Tokens::default()
        }
    }

    #[test]
    fn a_new_threads_calls_add_up_without_its_repeats() {
        let (mut spend, bill) = (Spend::new(false), Bill::default());
        for seen in [
            usage([100, 60, 10, 4], [100, 60, 10, 4]),
            usage([100, 60, 10, 4], [100, 60, 10, 4]),
            usage([300, 200, 20, 5], [400, 260, 30, 9]),
            usage([300, 200, 20, 5], [400, 260, 30, 9]),
        ] {
            spend.observe(&seen, &bill);
        }
        assert_eq!(bill.read(), (2, tokens(140, 260, 30, 9)));
    }

    #[test]
    fn a_resumed_thread_leaves_out_its_earlier_turns() {
        let earlier = usage([500, 400, 50, 5], [9000, 8000, 700, 70]);
        let first = usage([600, 500, 40, 6], [9600, 8500, 740, 76]);
        let second = usage([700, 600, 30, 7], [10300, 9100, 770, 83]);
        let both = (2, tokens(200, 1100, 70, 13));

        let (mut spend, bill) = (Spend::new(true), Bill::default());
        spend.carried(&earlier);
        // The old total again, now under this turn's id.
        spend.observe(&earlier, &bill);
        assert_eq!(bill.read(), (0, Tokens::default()));
        spend.observe(&first, &bill);
        spend.observe(&second, &bill);
        spend.carried(&earlier);
        spend.observe(&second, &bill);
        assert_eq!(bill.read(), both);

        // A thread that did not say where it stood.
        let (mut spend, bill) = (Spend::new(true), Bill::default());
        for seen in [&first, &first, &second] {
            spend.observe(seen, &bill);
        }
        assert_eq!(bill.read(), both);
    }

    #[test]
    fn a_restarted_total_counts_the_call_and_a_bare_context_size_nothing() {
        let (mut spend, bill) = (Spend::new(false), Bill::default());
        spend.observe(&json!({"last":{"totalTokens":900}}), &bill);
        spend.observe(
            &json!({"last":{"totalTokens":900},"total":{"totalTokens":900}}),
            &bill,
        );
        assert_eq!(bill.read(), (0, Tokens::default()));
        spend.observe(&usage([100, 0, 10, 0], [100, 0, 10, 0]), &bill);
        spend.observe(&usage([30, 0, 5, 0], [30, 0, 5, 0]), &bill);
        assert_eq!(bill.read(), (2, tokens(130, 0, 15, 0)));
    }

    fn record(turn: &str, id: &str, [input, cached, output, reasoning]: [i64; 4]) -> String {
        let usage = json!({"input_tokens":input,"cached_input_tokens":cached,
            "output_tokens":output,"reasoning_output_tokens":reasoning});
        format!(
            "{{\"timestamp\":\"t\",\"type\":\"token_usage_record\",\"payload\":{}}}\n",
            json!({"turn_id":turn,"response_id":id,"model":"gpt-6.2-sol","usage":usage})
        )
    }

    fn compacted(id: &str) -> String {
        format!(
            "{{\"timestamp\":\"t\",\"type\":\"compacted\",\"payload\":{}}}\n",
            json!({"message":"x".repeat(1000),"compaction_response_id":id})
        )
    }

    fn part(side: bool, tokens: Tokens) -> Part {
        Part {
            side,
            model: "gpt-6.2-sol".to_owned(),
            fast: true,
            long: false,
            tokens,
        }
    }

    /// Settles a run whose stream showed `seen`, on a thread that had an
    /// earlier turn and then got `text`.
    fn settled(seen: &[[i64; 4]], text: &str, compaction: bool) -> (Vec<Part>, bool) {
        let home = tempfile::tempdir().expect("profile");
        let path = home.path().join("rollout.jsonl");
        let earlier = record("t0", "r0", [9, 9, 9, 9]) + &compacted("r0");
        fs::write(&path, &earlier).expect("thread");
        let rollout = Rollout::note(&json!({"path":path}), true);
        fs::write(&path, earlier + text).expect("longer thread");
        let mut parts = Parts::default();
        for &[input, cached, output, reasoning] in seen {
            let call = tokens(input - cached, cached, output, reasoning);
            parts.call("gpt-6.2-sol", true, call);
        }
        let over = Over {
            home: Some(home.path().to_owned()),
            compaction,
            compacted: compaction || text.contains("compacted"),
            fast: true,
        };
        let complete = settle(&mut parts, rollout, Some("t1"), &over);
        (parts.0, complete)
    }

    #[test]
    fn a_summary_during_a_turn_is_beside_it_and_repeats_count_once() {
        let first = record("t1", "r1", [100, 60, 10, 4]);
        let message = json!({"type":"response_item","payload":
            {"type":"message","text":"\"type\":\"compacted\"","more":"y".repeat(900)}});
        let text = first.clone()
            + &first
            + &format!("{message}\n")
            + &record("t1", "r2", [500, 400, 50, 5])
            + &compacted("r2")
            + &record("t1", "r3", [300, 200, 20, 5])
            // The next message was already sent when this one is settled.
            + &record("t2", "r4", [7, 0, 7, 0]);
        let main = part(false, tokens(140, 260, 30, 9));
        let summary = part(true, tokens(100, 400, 50, 5));
        let parts = vec![main.clone(), summary];
        let calls = [[100, 60, 10, 4], [300, 200, 20, 5]];
        assert_eq!(settled(&calls, &text, false), (parts.clone(), true));
        // A provider whose total has the summary.
        let all = [calls[0], [500, 400, 50, 5], calls[1]];
        assert_eq!(settled(&all, &text, false), (parts, true));

        // A summary, or a call the stream had shown, without its record.
        let lost = first.clone() + &compacted("r2") + &record("t1", "r3", [300, 200, 20, 5]);
        assert_eq!(settled(&calls, &lost, false), (vec![main.clone()], false));
        assert_eq!(settled(&calls, &first, false), (vec![main.clone()], true));
        let torn = &text[..text.len() - 1];
        assert_eq!(settled(&calls, torn, false), (vec![main], false));
    }

    #[test]
    fn a_manual_compaction_is_its_own_run() {
        let text = record("t1", "r1", [280_000, 1000, 50, 5]) + &compacted("r1");
        let summary = Part {
            long: true,
            ..part(false, tokens(279_000, 1000, 50, 5))
        };
        assert_eq!(settled(&[], &text, true), (vec![summary], true));
        assert_eq!(settled(&[], "", true), (vec![], false));
    }

    #[test]
    fn a_thread_without_a_file_keeps_the_calls_seen() {
        let over = |compacted| Over {
            home: None,
            compaction: false,
            compacted,
            fast: false,
        };
        assert!(Rollout::note(&json!({"id":"t","path":null}), false).is_none());
        for compacted in [false, true] {
            let mut parts = Parts::default();
            parts.call("gpt-6.2-sol", false, tokens(1, 2, 3, 0));
            assert_eq!(settle(&mut parts, None, None, &over(compacted)), !compacted);
            assert_eq!(parts.total(), tokens(1, 2, 3, 0));
        }
    }
}
