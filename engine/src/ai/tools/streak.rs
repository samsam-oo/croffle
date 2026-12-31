//! Notices a shell command that keeps failing the same way in a turn nobody
//! watches
//! ([ADR 0313](../../../../docs/adr/0313-repeated-command-failures-in-unattended-turns.md)).
//!
//! A [`Streak`] belongs to one turn, inside its [`Focus`](super::Focus). It
//! counts, in the order they finish, the commands of `/run` and of
//! `/job start` that got as far as being sent:
//!
//! - the same command on the same node with the same failure as the one
//!   before makes the streak longer. A `# <purpose>` line is no part of the
//!   command;
//! - any other failure starts a new one;
//! - everything that proves no failure ends it: a success, a background
//!   command the node accepted, an output without a known status, a time
//!   limit, a cut output, a node that could not be reached or did not answer,
//!   and an output withheld as a credential
//!   ([`shell::proves_failure`]).
//!
//! Other actions, and a command that a device denied, are not told to it and
//! change nothing. Neither does how a background command ends, which its own
//! turn tells.
//!
//! The [`NOTE_AT`]th failure carries [`NOTE`] to the CLI. The one at the stop
//! ends the turn, which reads it from [`Streak::ended`] and stops as for too
//! many tool calls (`chat::runaway`). That module counts the calls that end in
//! a fault, which it tells apart by [`identity`].
//!
//! Only a digest of the last failure is kept, in memory and for the turn.

use std::borrow::Cow;
use std::sync::{Mutex, MutexGuard, PoisonError};

use sha2::{Digest, Sha256};

use super::shell;
use crate::Fault;

/// Identical failures in a row after which the turn ends: 2 to 1000, or
/// `off` for no guard at all. Anything else means [`STOP_AT`].
const STOP_VAR: &str = "CROFFLE_UNATTENDED_REPEAT_STOP";
const STOP_AT: u32 = 20;
/// Identical failures in a row at which the CLI is told.
const NOTE_AT: u32 = 5;
/// Follows the output of the [`NOTE_AT`]th failure, for the CLI alone.
const NOTE: &str = "\n\n[Engine note: this command has now given this same failure 5 times in \
succession. Repeating it unchanged will not help. Try another way, or finish your reply and say \
what is in the way. Your reply is ended if this goes on.]";

/// The stop this engine's environment sets; `None` for no guard.
pub(crate) fn stop_from_env() -> Option<u32> {
    stop_at(std::env::var(STOP_VAR).ok().as_deref())
}

fn stop_at(value: Option<&str>) -> Option<u32> {
    let value = value.unwrap_or_default().trim();
    if value.eq_ignore_ascii_case("off") {
        return None;
    }
    let stop = value.parse().ok();
    Some(
        stop.filter(|stop| (2..=1000).contains(stop))
            .unwrap_or(STOP_AT),
    )
}

/// The identical failures in a row of one turn; the default guards nothing.
#[derive(Default)]
pub(super) struct Streak {
    stop: Option<u32>,
    last: Mutex<Last>,
}

#[derive(Default)]
struct Last {
    /// Digest of the node, the command, and its output.
    failure: Option<[u8; 32]>,
    times: u32,
}

impl Streak {
    pub(super) fn new(stop: Option<u32>) -> Self {
        Self {
            stop,
            last: Mutex::default(),
        }
    }

    /// Whether the turn is guarded, so that its commands count.
    pub(super) fn guards(&self) -> bool {
        self.stop.is_some()
    }

    /// Counts `command`, which has just finished on `node`, `None` if that is
    /// unknown, with `answer`; answers what to add to it for the CLI.
    pub(super) fn finished(
        &self,
        node: Option<i64>,
        command: &str,
        answer: Result<&str, Fault>,
    ) -> Option<&'static str> {
        let stop = self.stop?;
        let failure = match (node, answer) {
            (Some(node), Ok(output)) if shell::proves_failure(output) => {
                Some(digest(node, command, output))
            }
            _ => None,
        };
        let mut last = self.last();
        if last.times >= stop {
            // The turn ends, whatever else finishes before it does.
            return None;
        }
        last.times = match failure {
            None => 0,
            Some(_) if failure == last.failure => last.times + 1,
            Some(_) => 1,
        };
        last.failure = failure;
        (last.times == NOTE_AT && stop > NOTE_AT).then_some(NOTE)
    }

    /// How many identical failures in a row end the turn, or 0 while it may
    /// go on. Once set it stays.
    pub(super) fn ended(&self) -> u32 {
        let times = self.last().times;
        self.stop
            .map_or(0, |stop| if times < stop { 0 } else { times })
    }

    fn last(&self) -> MutexGuard<'_, Last> {
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Digest of an action, the same for the same call.
pub(crate) type Identity = [u8; 32];

/// Tells `action` from other calls. Space around it, the order of JSON fields
/// and the `# <purpose>` line of a `/run` make no other call.
pub(crate) fn identity(action: &str) -> Identity {
    let action = action.trim();
    let (verb, body) = action
        .split_once(char::is_whitespace)
        .unwrap_or((action, ""));
    let body = body.trim();
    let body = match serde_json::from_str::<serde_json::Value>(body) {
        Ok(request) if request.is_object() => request.to_string().into(),
        _ if verb == "/run" || verb.starts_with("/run@") => {
            Cow::Borrowed(shell::split(body).map_or(body, |(_, command)| command))
        }
        _ => Cow::Borrowed(body),
    };
    Sha256::new()
        .chain_update(verb.len().to_be_bytes())
        .chain_update(verb)
        .chain_update(body.as_bytes())
        .finalize()
        .into()
}

fn digest(node: i64, command: &str, output: &str) -> [u8; 32] {
    Sha256::new()
        .chain_update(node.to_be_bytes())
        .chain_update(command.len().to_be_bytes())
        .chain_update(command)
        .chain_update(output)
        .finalize()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMAND: &str = "make check";
    const FAILED: &str = "no rule\n[exit status 2]";

    /// Counts `times` identical failures and answers which of them, from 1,
    /// carried the note.
    fn fail(streak: &Streak, times: u32) -> Vec<u32> {
        (1..=times)
            .filter(|_| streak.finished(Some(1), COMMAND, Ok(FAILED)).is_some())
            .collect()
    }

    #[test]
    fn the_same_call_written_differently_has_one_identity() {
        for (one, other) in [
            ("/run@1 ls", " /run@1  ls\n"),
            ("/run ls", "/run # List the files\nls"),
            (
                r#"/doc {"op":"read","id":1}"#,
                r#"/doc { "id": 1, "op": "read" }"#,
            ),
        ] {
            assert_eq!(identity(one), identity(other), "{one}");
        }
        for (one, other) in [
            ("/run@1 ls", "/run@2 ls"),
            ("/run ls a", "/run ls  a"),
            ("/read notes", "/run notes"),
            (
                r#"/doc {"op":"read","id":1}"#,
                r#"/doc {"op":"read","id":2}"#,
            ),
        ] {
            assert_ne!(identity(one), identity(other), "{one}");
        }
    }

    #[test]
    fn the_fifth_failure_is_noted_and_the_twentieth_ends_the_turn() {
        let streak = Streak::new(Some(20));
        assert!(fail(&streak, 4).is_empty());
        assert_eq!(fail(&streak, 1), [1], "the fifth");
        assert!(fail(&streak, 14).is_empty(), "noted once");
        assert_eq!(streak.ended(), 0, "nineteen");
        assert!(fail(&streak, 1).is_empty());
        assert_eq!(streak.ended(), 20);
    }

    #[test]
    fn whatever_is_not_the_same_failure_starts_over() {
        /// What differs, then the node, the command, and its answer.
        type Case<'a> = (&'a str, Option<i64>, &'a str, Result<&'a str, Fault>);
        let cases: [Case<'_>; 11] = [
            ("success", Some(1), COMMAND, Ok("[exit status 0]")),
            ("another command", Some(1), "make  check", Ok(FAILED)),
            ("another node", Some(2), COMMAND, Ok(FAILED)),
            (
                "another output",
                Some(1),
                COMMAND,
                Ok("no\n[exit status 2]"),
            ),
            (
                "another status",
                Some(1),
                COMMAND,
                Ok("no rule\n[exit status 1]"),
            ),
            ("no status", Some(1), COMMAND, Ok("no rule")),
            (
                "time limit",
                Some(1),
                COMMAND,
                Ok("error: command timed out after 10 s"),
            ),
            (
                "cut output",
                Some(1),
                COMMAND,
                Ok("no rule\n[output truncated]\n[exit status 2]"),
            ),
            ("lost node", Some(1), COMMAND, Err(Fault::Unavailable)),
            ("withheld output", Some(1), COMMAND, Err(Fault::Invalid)),
            ("unknown node", None, COMMAND, Ok(FAILED)),
        ];
        for (what, node, command, answer) in cases {
            let streak = Streak::new(Some(20));
            fail(&streak, 19);
            assert_eq!(streak.finished(node, command, answer), None, "{what}");
            assert_eq!(streak.ended(), 0, "{what}");
            assert_eq!(fail(&streak, 19), [5], "{what}");
            assert_eq!(streak.ended(), 0, "{what}");
            fail(&streak, 1);
            assert_eq!(streak.ended(), 20, "{what}");
        }
    }

    /// Two nodes that fail alike in turn never make a streak.
    #[test]
    fn each_node_fails_for_itself() {
        let streak = Streak::new(Some(2));
        for node in [1, 2, 1, 2] {
            assert_eq!(streak.finished(Some(node), COMMAND, Ok(FAILED)), None);
            assert_eq!(streak.ended(), 0);
        }
    }

    /// Time limits and cut outputs that look the same prove nothing.
    #[test]
    fn unproven_failures_never_add_up() {
        for answer in [
            Ok("error: command timed out after 10 s"),
            Ok("no\n[output truncated]\n[exit status 2]"),
            Err(Fault::Unavailable),
        ] {
            let streak = Streak::new(Some(2));
            for _ in 0..5 {
                assert_eq!(streak.finished(Some(1), COMMAND, answer), None);
            }
            assert_eq!(streak.ended(), 0, "{answer:?}");
        }
    }

    #[test]
    fn an_unguarded_turn_is_never_noted_or_ended() {
        let streak = Streak::default();
        assert!(fail(&streak, 50).is_empty());
        assert_eq!(streak.ended(), 0);
    }

    #[test]
    fn a_command_that_finishes_after_the_last_failure_does_not_save_the_turn() {
        let streak = Streak::new(Some(2));
        fail(&streak, 2);
        assert_eq!(
            streak.finished(Some(1), "true", Ok("[exit status 0]")),
            None
        );
        assert_eq!(streak.ended(), 2);
        fail(&streak, 3);
        assert_eq!(streak.ended(), 2, "counted once");
    }

    #[test]
    fn an_early_stop_comes_without_a_note() {
        let streak = Streak::new(Some(5));
        assert!(fail(&streak, 5).is_empty());
        assert_eq!(streak.ended(), 5);
    }

    #[test]
    fn failures_on_several_threads_are_each_counted_once() {
        let streak = Streak::new(Some(20));
        let notes: usize = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..4)
                .map(|_| scope.spawn(|| fail(&streak, 5).len()))
                .collect();
            threads
                .into_iter()
                .map(|thread| thread.join().expect("thread"))
                .sum()
        });
        assert_eq!((notes, streak.ended()), (1, 20));
    }

    #[test]
    fn the_stop_is_a_number_within_its_bounds_or_off() {
        for (value, stop) in [
            (None, Some(20)),
            (Some(""), Some(20)),
            (Some("2"), Some(2)),
            (Some(" 1000 "), Some(1000)),
            (Some("off"), None),
            (Some(" OFF "), None),
            (Some("1"), Some(20)),
            (Some("0"), Some(20)),
            (Some("1001"), Some(20)),
            (Some("-5"), Some(20)),
            (Some("2.5"), Some(20)),
            (Some("99999999999"), Some(20)),
            (Some("on"), Some(20)),
        ] {
            assert_eq!(stop_at(value), stop, "{value:?}");
        }
    }
}
