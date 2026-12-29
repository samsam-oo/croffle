//! What the calls of one run add up to, for the [`Bill`].
//!
//! `thread/tokenUsage/updated` names the last call and the thread's running
//! total, which on a resumed thread includes earlier turns. Codex also
//! repeats it without a new call, so a run counts what the total grew by,
//! and an unchanged one adds nothing. Codex sends a resumed thread's total
//! before the turn starts; without that the first call counts by itself.

use serde_json::Value;

use crate::ai::ledger::{Bill, Tokens};

pub(super) struct Spend {
    /// The thread's total so far; `None` while a resumed one is unknown.
    seen: Option<Tokens>,
    spent: Tokens,
    calls: i64,
}

impl Spend {
    pub(super) fn new(resumed: bool) -> Self {
        Self {
            seen: (!resumed).then(Tokens::default),
            spent: Tokens::default(),
            calls: 0,
        }
    }

    /// The `tokenUsage` of an earlier turn, or from before this one.
    pub(super) fn carried(&mut self, usage: &Value) {
        if self.calls == 0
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
        self.calls += 1;
        self.spent = self.spent.plus(call);
        bill.total(self.calls, self.spent);
    }
}

/// A usage breakdown. Its input includes what was read from and written to
/// the cache, and its output the reasoning.
fn read(usage: &Value) -> Option<Tokens> {
    let count = |name: &str| usage[name].as_i64().filter(|&n| n >= 0);
    let input = count("inputTokens")?;
    let cache_read = count("cachedInputTokens");
    let cache_write = count("cacheWriteInputTokens");
    let cached = cache_read
        .unwrap_or(0)
        .saturating_add(cache_write.unwrap_or(0));
    Some(Tokens {
        input: Some(input.saturating_sub(cached).max(0)),
        cache_write,
        cache_read,
        output: count("outputTokens"),
        reasoning: count("reasoningOutputTokens"),
    })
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
            cache_write: None,
            cache_read: Some(read),
            output: Some(output),
            reasoning: Some(reasoning),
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
}
