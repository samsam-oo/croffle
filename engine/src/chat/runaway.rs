//! Limits on the tool calls of one AI turn
//! ([ADR 0397](../../../docs/adr/0397-tool-calls-wait-instead-of-being-refused.md)),
//! whatever makes them: a script's loop, retries against a node that is
//! offline, or a model repeating itself.
//!
//! [`Limits`] belongs to one turn and is only told what happens and when.
//! Every `croffle` tool and argument shares the same budget, including
//! malformed calls.
//!
//! - Pace: up to [`BURST`] calls may start at once, and one more every
//!   [`REFILL`]. A call beyond that waits for its turn and then runs
//!   ([`Limits::room`]).
//! - Failures in a row never end a turn. Every [`NOTE_EVERY`]th carries
//!   [`NOTE`] to the CLI ([`Limits::finished`]).
//! - Endless loops: once the identical call failed [`MAX_ALIKE`] times in a
//!   row, or the turn made [`MAX_CALLS`] calls, every further call is refused
//!   ([`Limits::arrived`]) and the model told to answer with what it has. Only
//!   one that goes on regardless ends the turn with [`Fault::Runaway`].
//!
//! A web operation native to the AI CLI has already run when the engine
//! hears of it, so it can neither wait nor be refused. [`Limits::web_ran`]
//! counts it toward [`MAX_CALLS`] and nothing else
//! ([ADR 0283](../../../docs/adr/0283-native-web-operations-outside-the-burst-limit.md)).
//!
//! A turn nobody watches also ends once one command keeps failing alike
//! ([`Limits::repeated`],
//! [ADR 0313](../../../docs/adr/0313-repeated-command-failures-in-unattended-turns.md)).

use std::time::Duration;

use tokio::time::{self, Instant};

use crate::Fault;
use crate::ai::CallFault;
use crate::ai::tools::Identity;

/// Most calls that start at once.
const BURST: u32 = 20;
/// How long until one more call may start after a burst. A batch of 50 has
/// started within 30 seconds, after which Codex's `exec` stops waiting for a
/// script; neither CLI limits how long a single call takes.
const REFILL: Duration = Duration::from_secs(1);
/// Every so many failed calls in a row the model is told.
const NOTE_EVERY: u32 = 4;
/// Follows the fault of such a call, for the CLI alone.
const NOTE: &str = "\n\n[Engine note: your last tool calls all failed. Repeating them unchanged \
will not help. Try another way, or finish your reply and say what is in the way.]";
/// Failures of the identical call in a row after which no call runs any more.
const MAX_ALIKE: u32 = 20;
/// Most calls of one turn, native web operations included.
const MAX_CALLS: u32 = 1000;
/// How often the model is told to answer before a further call ends the turn.
const CHANCES: u32 = 5;
/// Refusals this close together, such as those of calls sent at once, are one
/// chance: the model cannot have read the first before it made the last.
const CHANCE: Duration = Duration::from_secs(2);
/// Refused calls that end the turn however close together they come.
const MAX_REFUSED: u32 = 200;

/// What becomes of a call that arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// It runs once there is [`Limits::room`].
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
    /// Chances the model got to answer, and when the last one began.
    chances: u32,
    chance: Option<Instant>,
    /// Failed calls since the last one that was answered.
    failed: u32,
    /// The last call that failed, and how often in a row it did.
    last: Option<Identity>,
    alike: u32,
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
            chances: 0,
            chance: None,
            failed: 0,
            last: None,
            alike: 0,
            repeated: 0,
        }
    }

    /// Counts a call that arrived at `now`, before it is queued, runs, or
    /// writes any event.
    pub(crate) fn arrived(&mut self, now: Instant) -> Verdict {
        self.calls += 1;
        if self.calls <= MAX_CALLS && !self.stuck() {
            Verdict::Run
        } else if self.ignored(now) {
            Verdict::End
        } else {
            Verdict::Refuse
        }
    }

    /// Counts a native web operation, which had already run at `now`; `true`
    /// when the turn has to end. It takes nothing from the pace, and its
    /// outcome neither adds to nor ends a row of failures.
    pub(crate) fn web_ran(&mut self, now: Instant) -> bool {
        self.calls += 1;
        self.calls > MAX_CALLS && self.ignored(now)
    }

    /// Counts a call past a limit; `true` once the model had its chances to
    /// answer instead.
    fn ignored(&mut self, now: Instant) -> bool {
        self.refused += 1;
        if self
            .chance
            .is_none_or(|began| now.saturating_duration_since(began) >= CHANCE)
        {
            self.chance = Some(now);
            self.chances += 1;
        }
        self.chances > CHANCES || self.refused > MAX_REFUSED
    }

    /// Whether the identical call failed so often that no other runs, those
    /// that still wait included.
    pub(crate) fn stuck(&self) -> bool {
        self.alike >= MAX_ALIKE
    }

    /// When the next call may start.
    pub(crate) fn room(&self) -> Instant {
        self.at + self.spent.saturating_sub(REFILL * (BURST - 1))
    }

    /// Counts a call that starts at `now`, once there is [`Limits::room`].
    pub(crate) fn started(&mut self, now: Instant) {
        self.spent = self
            .spent
            .saturating_sub(now.saturating_duration_since(self.at))
            + REFILL;
        self.at = now;
    }

    /// Waits until the next call may start, and counts it. Dropped before
    /// that, it counts nothing.
    pub(crate) async fn paced(&mut self) {
        time::sleep_until(self.room()).await;
        self.started(Instant::now());
    }

    /// Counts how `call`, which ran, ended; answers what the CLI gets.
    ///
    /// Any answer ends a row of failures, one that reports a failed command
    /// or a closed question card included: something answered, and the AI
    /// can act on it. `Forbidden` neither counts nor ends a row, since it is
    /// also how a user's denied approval ends.
    pub(crate) fn finished<T>(
        &mut self,
        call: Identity,
        outcome: Result<T, Fault>,
    ) -> Result<T, CallFault> {
        let fault = match outcome {
            Ok(output) => {
                self.failed = 0;
                // Once stuck it stays, whatever else still finishes.
                if !self.stuck() {
                    self.last = None;
                    self.alike = 0;
                }
                return Ok(output);
            }
            Err(fault) => fault,
        };
        if fault == Fault::Forbidden {
            return Err(fault.into());
        }
        self.failed += 1;
        if self.last == Some(call) {
            self.alike += 1;
        } else if !self.stuck() {
            self.last = Some(call);
            self.alike = 1;
        }
        let note = self.failed.is_multiple_of(NOTE_EVERY).then_some(NOTE);
        Err(CallFault { fault, note })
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
            same_call_failed_in_a_row = self.alike,
            same_failure_in_a_row = self.repeated,
            "ai turn stopped for too many tool calls"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::tools::identity;

    /// When each of `calls` calls that all arrive at once starts, from then.
    fn starts(limits: &mut Limits, now: Instant, calls: u32) -> Vec<Duration> {
        (0..calls)
            .map(|_| {
                assert_eq!(limits.arrived(now), Verdict::Run);
                let start = limits.room().max(now);
                limits.started(start);
                start - now
            })
            .collect()
    }

    /// Fails `call` `times` times; which of them, from 1, carried the note.
    fn fail(limits: &mut Limits, call: &str, times: u32) -> Vec<u32> {
        (1..=times)
            .filter(|_| {
                let told = limits.finished::<()>(identity(call), Err(Fault::Unavailable));
                let told = told.expect_err("a failure");
                assert_eq!(told.fault, Fault::Unavailable);
                told.note.is_some()
            })
            .collect()
    }

    #[test]
    fn a_batch_beyond_the_burst_waits_and_then_runs() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        let starts = starts(&mut limits, start, 50);
        assert_eq!(starts[..20], [Duration::ZERO; 20]);
        for (n, at) in (1..).zip(&starts[20..]) {
            assert_eq!(*at, REFILL * n);
        }
        assert_eq!(starts.last(), Some(&Duration::from_secs(30)));
    }

    #[test]
    fn a_pause_restores_one_burst_and_no_more() {
        let now = Instant::now();
        let mut limits = Limits::new(now);
        starts(&mut limits, now, 20);
        for pause in [5, 1000] {
            let later = limits.room() + Duration::from_secs(pause);
            let free = starts(&mut limits, later, 30)
                .iter()
                .filter(|wait| wait.is_zero())
                .count();
            assert_eq!(free as u64, (pause + 1).min(20), "{pause}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_wait_that_is_dropped_takes_no_place() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        for _ in 0..20 {
            limits.paced().await;
        }
        assert_eq!(start.elapsed(), Duration::ZERO);
        let dropped = time::timeout(REFILL / 2, limits.paced()).await;
        assert!(dropped.is_err());
        limits.paced().await;
        assert!(start.elapsed() < REFILL * 2, "{:?}", start.elapsed());
    }

    #[test]
    fn different_failures_are_noted_but_never_end_the_turn() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        let noted: Vec<u32> = (1..=100)
            .filter(|n| !fail(&mut limits, &format!("/read@1 {n}"), 1).is_empty())
            .collect();
        assert_eq!(noted[..3], [4, 8, 12]);
        assert_eq!(limits.arrived(start), Verdict::Run);
    }

    #[test]
    fn an_answer_or_another_call_starts_the_count_of_the_same_call_over() {
        let mut limits = Limits::new(Instant::now());
        fail(&mut limits, "/run ls", 19);
        assert_eq!(limits.finished(identity("/nodes"), Ok(())), Ok(()));
        assert!(fail(&mut limits, "/run ls", 3).is_empty(), "a new row");
        fail(&mut limits, "/run ls", 16);
        fail(&mut limits, "/run pwd", 1);
        fail(&mut limits, "/run ls", 19);
        assert!(!limits.stuck());
        fail(&mut limits, "/run ls", 1);
        assert!(limits.stuck());
    }

    #[test]
    fn a_call_that_keeps_failing_ends_the_turn_only_after_several_chances() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        assert_eq!(fail(&mut limits, "/run ls", 20), [4, 8, 12, 16, 20]);
        // One that ran beside it does not free the turn.
        assert_eq!(limits.finished(identity("/nodes"), Ok(())), Ok(()));
        for chance in 0..5 {
            for _ in 0..8 {
                assert_eq!(limits.arrived(start + CHANCE * chance), Verdict::Refuse);
            }
        }
        assert_eq!(limits.arrived(start + CHANCE * 5), Verdict::End);
    }

    #[test]
    fn a_tight_loop_of_refused_calls_ends_the_turn_at_once() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        fail(&mut limits, "/run ls", 20);
        for _ in 0..200 {
            assert_eq!(limits.arrived(start), Verdict::Refuse);
        }
        assert_eq!(limits.arrived(start), Verdict::End);
    }

    #[test]
    fn denials_neither_count_as_failures_nor_hide_them() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        let call = identity("/run rm -rf build");
        let denied = Err(CallFault::from(Fault::Forbidden));
        for _ in 0..50 {
            assert_eq!(limits.finished::<()>(call, Err(Fault::Forbidden)), denied);
        }
        assert_eq!(limits.arrived(start), Verdict::Run);
        for _ in 0..19 {
            fail(&mut limits, "/run ls", 1);
            assert_eq!(limits.finished::<()>(call, Err(Fault::Forbidden)), denied);
        }
        assert!(!limits.stuck());
        fail(&mut limits, "/run ls", 1);
        assert!(limits.stuck());
    }

    #[test]
    fn past_the_total_the_model_may_still_answer() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        // Web operations share the total, and nothing else.
        for _ in 0..500 {
            assert!(!limits.web_ran(start));
            assert_eq!(limits.arrived(start), Verdict::Run);
        }
        assert_eq!(limits.room(), start);
        for chance in 0..5 {
            let now = start + CHANCE * chance;
            assert_eq!(limits.arrived(now), Verdict::Refuse);
            assert!(!limits.web_ran(now));
        }
        assert!(limits.web_ran(start + CHANCE * 5));
    }

    #[test]
    fn web_operations_alone_end_the_turn_soon_after_the_total() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        for call in 1..=1200 {
            assert!(!limits.web_ran(start), "{call}");
        }
        assert!(limits.web_ran(start));
    }

    #[test]
    fn web_operations_neither_extend_nor_end_a_row_of_failures() {
        let start = Instant::now();
        let mut limits = Limits::new(start);
        assert!(fail(&mut limits, "/run ls", 3).is_empty());
        assert!(!limits.web_ran(start));
        assert_eq!(fail(&mut limits, "/run ls", 1), [1]);
    }

    /// The loops that made croffle stutter: 138 calls in 24 seconds and 194
    /// in 95 seconds (ADR 0156).
    #[test]
    fn a_fast_loop_is_slowed_to_the_pace() {
        for (calls, secs, ran) in [(138, 24, 44), (194, 95, 115)] {
            let start = Instant::now();
            let mut limits = Limits::new(start);
            let end = start + Duration::from_secs(secs);
            let started = starts(&mut limits, start, calls)
                .iter()
                .filter(|wait| start + **wait <= end)
                .count();
            assert_eq!(started, ran);
        }
    }
}
