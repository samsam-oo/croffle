//! The tool calls of one AI turn that run at the same time
//! ([ADR 0302](../../../docs/adr/0302-parallel-tool-calls.md)).
//!
//! The turn starts its calls strictly in the order they came. The next one
//! starts once no running call conflicts with it ([`Access::conflicts`]),
//! fewer than [`MAX_PARALLEL`] run, few enough of those use its node or MCP
//! servers ([`MAX_SHARED`]), and the call before it has logged its first
//! event or ended. Nothing overtakes it, so the first events of a turn's
//! calls, and the marks of the reply before them, are logged in that order;
//! only their outcomes come as they finish.
//!
//! A question card waits for the user beside the calls: it conflicts with
//! none and takes no place among them.
//!
//! The calls are polled by the turn's own task. A call may hold a lock that
//! the turn needs next, above all that of the event log, so the turn awaits
//! nothing alone while calls run, but [`Calls::beside`] them.

use std::collections::VecDeque;
use std::future::{Ready, ready};

use futures_util::StreamExt;
use futures_util::future::{Join, join};
use futures_util::stream::FuturesUnordered;
use tokio::sync::watch;

use super::{Answer, ToolCall};
use crate::Fault;
use crate::ai::tools::{Access, Identity, MAX_SHARED};
use crate::nodes::ToolOutput;

/// Most calls of one turn that run at the same time, cards apart.
const MAX_PARALLEL: usize = 8;

type Outcome = Result<ToolOutput, Fault>;

/// The running calls of one turn. Dropping it drops them.
#[derive(Default)]
pub(super) struct Calls<'a> {
    running: FuturesUnordered<Join<Ready<usize>, ToolCall<'a>>>,
    /// The calls whose outcome the turn has not taken yet.
    open: Vec<Open>,
    /// Outcomes that came while the turn did something else.
    ended: VecDeque<(usize, Outcome)>,
    /// What the call started last has logged, until that is something.
    starting: Option<watch::Receiver<Option<i64>>>,
    /// Calls started so far, each named by its number.
    started: usize,
}

struct Open {
    call: usize,
    /// What it uses; `None` for a question card.
    access: Option<Access>,
    identity: Identity,
    answer: Answer,
}

impl<'a> Calls<'a> {
    /// Whether the call started last has logged its first event or ended, so
    /// that what came after it may be logged.
    pub(super) fn settled(&self) -> bool {
        self.starting
            .as_ref()
            .is_none_or(|logged| logged.borrow().is_some() || logged.has_changed().is_err())
    }

    /// Whether a call that uses `access` may run beside the others.
    pub(super) fn admits(&self, access: &Access) -> bool {
        let used = || self.open.iter().filter_map(|open| open.access.as_ref());
        used().count() < MAX_PARALLEL
            && !used().any(|other| other.conflicts(access))
            && used().filter(|other| other.crowds(access)).count() < MAX_SHARED
    }

    /// Runs `call`, which uses `access`, `None` for a question card. `logged`
    /// tells when it logged its first event, `identity` which call it is, and
    /// `answer` is where its outcome goes.
    pub(super) fn start(
        &mut self,
        call: ToolCall<'a>,
        access: Option<Access>,
        logged: watch::Receiver<Option<i64>>,
        identity: Identity,
        answer: Answer,
    ) {
        let number = self.started;
        self.started += 1;
        self.running.push(join(ready(number), call));
        self.open.push(Open {
            call: number,
            access,
            identity,
            answer,
        });
        self.starting = Some(logged);
    }

    pub(super) fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Drops every call: none of them does or logs anything more.
    pub(super) fn clear(&mut self) {
        self.running.clear();
        self.open.clear();
        self.ended.clear();
        self.starting = None;
    }

    /// The next outcome, of which call it is and where it goes, or `None` once
    /// the call started last is [`Calls::settled`]. Never ready without a
    /// call. Cancel safe.
    pub(super) async fn next(&mut self) -> Option<(Outcome, Identity, Answer)> {
        let ended = match self.ended.pop_front() {
            Some(ended) => ended,
            None => tokio::select! {
                biased;
                Some(ended) = self.running.next() => ended,
                () = logged(&mut self.starting) => return None,
            },
        };
        let (number, outcome) = ended;
        let open = self.open.iter().position(|open| open.call == number)?;
        let open = self.open.swap_remove(open);
        Some((outcome, open.identity, open.answer))
    }

    /// Runs `work` of the turn while its calls go on. Their outcomes are
    /// kept for [`Calls::next`].
    pub(super) async fn beside<T>(&mut self, work: impl Future<Output = T>) -> T {
        let mut work = std::pin::pin!(work);
        loop {
            tokio::select! {
                biased;
                done = &mut work => return done,
                Some(ended) = self.running.next() => self.ended.push_back(ended),
            }
        }
    }
}

/// Waits until the call behind `starting` logged something or ended, and
/// forgets it; never ready without one.
async fn logged(starting: &mut Option<watch::Receiver<Option<i64>>>) {
    match starting {
        // Closed without an event is as good: the call has ended.
        Some(call) => drop(call.wait_for(Option::is_some).await.is_ok()),
        None => std::future::pending().await,
    }
    *starting = None;
}
