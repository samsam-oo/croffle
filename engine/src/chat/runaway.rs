//! Limits on the tool calls of one AI turn
//! ([ADR 0156](../../../docs/adr/0156-stop-replies-that-run-away-with-tool-calls.md)),
//! whatever makes them: a script's loop, retries against a node that is
//! offline, or a model repeating itself.
//!
//! [`Limits`] belongs to one turn and is only told what happens and when.
//! Every `croffle` tool and argument shares the same budget, including
//! malformed calls. [`Limits::arrived`] counts each call before it is queued,
//! runs, or writes any event. [`Limits::finished`] counts the outcomes of
//! calls that ran. The turn ends with [`Fault::Runaway`] on
//!
//! - its [`MAX_REFUSED`]th refused call. Up to [`BURST`] calls may run at
//!   once; capacity returns at one call every [`REFILL`];
//! - its [`MAX_FAILED`]th failed call in a row; or
//! - any call after its first [`MAX_CALLS`], refused ones included.
//!
//! A web operation native to the AI CLI has already run when the engine
//! hears of it, so refusing it is impossible. [`Limits::web_ran`] counts it
//! toward [`MAX_CALLS`] and nothing else
//! ([ADR 0283](../../../docs/adr/0283-native-web-operations-outside-the-burst-limit.md)).
//!
//! A turn nobody watches ends the same way once one command keeps failing
//! alike ([`Limits::repeated`],
//! [ADR 0313](../../../docs/adr/0313-repeated-command-failures-in-unattended-turns.md)).

use std::time::Duration;

use tokio::time::Instant;

use crate::Fault;

/// Most calls at once.
const BURST: u32 = 8;
/// How long until one more call may come after a burst.
const REFILL: Duration = Duration::from_secs(2);
/// Refused calls in one turn that end it.
const MAX_REFUSED: u32 = 3;
/// Failed calls in a row that end the turn.
const MAX_FAILED: u32 = 4;
/// Most calls of one turn, native web operations included.
const MAX_CALLS: u32 = 200;

/// What becomes of a call that arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Run,
    /// It does not run and fails with [`Fault::Runaway`]; the turn goes on.
    Refuse,
    /// It does not run, and the turn ends with [`Fault::Runaway`].
    End,
}

/// The tool calls of one turn so far.
pub(crate) struct Limits {
    /// How long until the whole burst is available again, as of `at`.
    spent: Duration,
    at: Instant,
    calls: u32,
    refused: u32,
    /// Failed calls since the last one that was answered.
    failed: u32,
    /// The identical command failures in a row that end the turn, or 0.
    repeated: u32,
}

impl Limits {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            spent: Duration::ZERO,
            at: now,
            calls: 0,
            refused: 0,
            failed: 0,
            repeated: 0,
        }
    }

    /// Counts a call that arrived at `now`.
    pub(crate) fn arrived(&mut self, now: Instant) -> Verdict {
        if self.exceeds_total() {
            return Verdict::End;
        }
        self.spent = self
            .spent
            .saturating_sub(now.saturating_duration_since(self.at));
        self.at = now;
        if self.spent <= REFILL * (BURST - 1) {
            self.spent += REFILL;
            return Verdict::Run;
        }
        self.refused += 1;
        if self.refused < MAX_REFUSED {
            Verdict::Refuse
        } else {
            Verdict::End
        }
    }

    /// Counts a native web operation, which has already run; `true` when the
    /// turn has to end. It takes nothing from the burst, and its outcome
    /// neither adds to nor ends a row of failures.
    pub(crate) fn web_ran(&mut self) -> bool {
        self.exceeds_total()
    }

    /// Adds one to the turn's calls; `true` past [`MAX_CALLS`].
    fn exceeds_total(&mut self) -> bool {
        self.calls += 1;
        self.calls > MAX_CALLS
    }

    /// Counts how a call that ran ended; `true` when the turn has to end.
    ///
    /// Any answer ends a row of failures, one that reports a failed command
    /// or a closed question card included: something answered, and the AI
    /// can act on it. `Forbidden` neither counts nor ends a row, since it is
    /// also how a user's denied approval ends.
    pub(crate) fn finished<T>(&mut self, outcome: &Result<T, Fault>) -> bool {
        match outcome {
            Ok(_) => self.failed = 0,
            Err(Fault::Forbidden) => {}
            Err(_) => self.failed += 1,
        }
        self.failed >= MAX_FAILED
    }

    /// Notes the identical command failures in a row that end the turn, 0
    /// while it may go on; `true` when it has to end.
    pub(crate) fn repeated(&mut self, times: u32) -> bool {
        self.repeated = times;
        times > 0
    }

    /// Logs why `turn` of `session` ends, in counts only.
    pub(crate) fn warn(&self, session: i64, turn: i64) {
        tracing::warn!(
            session,
            turn,
            calls = self.calls,
            refused = self.refused,
            failed_in_a_row = self.failed,
            same_failure_in_a_row = self.repeated,
            "ai turn stopped for too many tool calls"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The verdicts on `calls` calls spread evenly over `span`, up to the
    /// one that ends the turn.
    fn spread(calls: u32, span: Duration) -> Vec<Verdict> {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        let mut verdicts = Vec::new();
        for call in 0..calls {
            let verdict = limits.arrived(start + span * call / calls);
            verdicts.push(verdict);
            if verdict == Verdict::End {
                break;
            }
        }
        verdicts
    }

    fn count(verdicts: &[Verdict], verdict: Verdict) -> usize {
        verdicts.iter().filter(|&&seen| seen == verdict).count()
    }

    #[test]
    fn twenty_calls_in_a_burst_end_the_turn_but_twenty_in_a_minute_run() {
        let burst = spread(20, Duration::ZERO);
        assert_eq!(burst[..8], [Verdict::Run; 8]);
        assert_eq!(burst[8..], [Verdict::Refuse, Verdict::Refuse, Verdict::End]);
        assert_eq!(spread(20, Duration::from_secs(60)), [Verdict::Run; 20]);
    }

    #[test]
    fn a_burst_grows_back_one_call_every_two_seconds() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        for _ in 0..8 {
            assert_eq!(limits.arrived(start), Verdict::Run);
        }
        let at = |millis| start + Duration::from_millis(millis);
        for (millis, verdict) in [
            (1_999, Verdict::Refuse),
            (2_000, Verdict::Run),
            (2_000, Verdict::Refuse),
            (6_000, Verdict::Run),
            (6_000, Verdict::Run),
            (6_000, Verdict::End),
        ] {
            assert_eq!(limits.arrived(at(millis)), verdict, "{millis} ms");
        }
    }

    #[test]
    fn a_pause_restores_one_burst_but_does_not_erase_refusals() {
        let mut now = Instant::now();
        let mut limits = Limits::new(now);
        for expected in [Verdict::Refuse, Verdict::Refuse, Verdict::End] {
            for _ in 0..8 {
                assert_eq!(limits.arrived(now), Verdict::Run);
                assert!(!limits.finished(&Ok(())));
            }
            assert_eq!(limits.arrived(now), expected);
            now += Duration::from_secs(120);
        }
    }

    #[test]
    fn failures_in_a_row_end_the_turn() {
        let mut limits = Limits::new(Instant::now());
        for _ in 0..3 {
            assert!(!limits.finished::<()>(&Err(Fault::Unavailable)));
        }
        assert!(!limits.finished(&Ok(())), "an answer ends the row");
        for _ in 0..3 {
            assert!(!limits.finished::<()>(&Err(Fault::Unavailable)));
        }
        assert!(limits.finished::<()>(&Err(Fault::Invalid)));
    }

    #[test]
    fn denials_neither_count_as_failures_nor_hide_them() {
        let mut limits = Limits::new(Instant::now());
        for _ in 0..50 {
            assert!(!limits.finished::<()>(&Err(Fault::Forbidden)));
        }
        for _ in 0..3 {
            assert!(!limits.finished::<()>(&Err(Fault::Unavailable)));
            assert!(!limits.finished::<()>(&Err(Fault::Forbidden)));
        }
        assert!(limits.finished::<()>(&Err(Fault::Unavailable)));
    }

    #[test]
    fn a_slow_loop_ends_after_two_hundred_calls() {
        let verdicts = spread(1000, Duration::from_secs(10_000));
        assert_eq!(count(&verdicts, Verdict::Run), 200);
        assert_eq!(verdicts[200..], [Verdict::End]);
    }

    #[test]
    fn refused_calls_count_toward_the_total() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        for _ in 0..8 {
            assert_eq!(limits.arrived(start), Verdict::Run);
        }
        assert_eq!(limits.arrived(start), Verdict::Refuse);
        for call in 10..=200 {
            assert_eq!(
                limits.arrived(start + Duration::from_secs(2 * call)),
                Verdict::Run
            );
        }
        let next = start + Duration::from_secs(402);
        assert_eq!(limits.arrived(next), Verdict::End);
    }

    #[test]
    fn a_batch_of_web_operations_leaves_the_whole_burst() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        for _ in 0..50 {
            assert!(!limits.web_ran());
        }
        for _ in 0..8 {
            assert_eq!(limits.arrived(start), Verdict::Run);
        }
        // Nor do they count as refusals once the burst is spent.
        assert_eq!(limits.arrived(start), Verdict::Refuse);
        for _ in 0..50 {
            assert!(!limits.web_ran());
        }
        assert_eq!(limits.arrived(start), Verdict::Refuse);
        assert_eq!(limits.arrived(start), Verdict::End);
    }

    #[test]
    fn web_operations_do_not_hold_back_the_refill() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        for _ in 0..8 {
            assert_eq!(limits.arrived(start), Verdict::Run);
        }
        assert!(!limits.web_ran());
        let later = start + REFILL;
        assert_eq!(limits.arrived(later), Verdict::Run);
        assert_eq!(limits.arrived(later), Verdict::Refuse);
    }

    #[test]
    fn web_operations_alone_end_the_turn_after_two_hundred() {
        let mut limits = Limits::new(Instant::now());
        for call in 1..=200 {
            assert!(!limits.web_ran(), "{call}");
        }
        assert!(limits.web_ran());
    }

    #[test]
    fn web_operations_and_paced_calls_share_the_total() {
        let start = Instant::now();
        // The 201st is a web operation in one turn and a call in the other.
        for web_last in [true, false] {
            let mut limits = Limits::new(start);
            for pair in 0..100 {
                assert!(!limits.web_ran(), "{pair}");
                assert_eq!(limits.arrived(start + REFILL * pair), Verdict::Run);
            }
            if web_last {
                assert!(limits.web_ran());
            } else {
                assert_eq!(limits.arrived(start + REFILL * 100), Verdict::End);
            }
        }
    }

    #[test]
    fn web_operations_neither_extend_nor_end_a_row_of_failures() {
        let mut limits = Limits::new(Instant::now());
        for _ in 0..3 {
            assert!(!limits.finished::<()>(&Err(Fault::Unavailable)));
            assert!(!limits.web_ran());
        }
        assert!(limits.finished::<()>(&Err(Fault::Unavailable)));
    }

    #[test]
    fn a_long_ordinary_turn_never_meets_a_limit() {
        assert_eq!(
            spread(105, Duration::from_secs(42 * 60)),
            [Verdict::Run; 105]
        );
    }

    #[test]
    fn the_turns_that_ran_away_end_early() {
        for (calls, secs, ran) in [(138, 24, 8), (194, 95, 10)] {
            let verdicts = spread(calls, Duration::from_secs(secs));
            assert_eq!(count(&verdicts, Verdict::Run), ran);
            assert_eq!(count(&verdicts, Verdict::Refuse), 2);
            assert_eq!(verdicts.last(), Some(&Verdict::End));
        }
    }
}
