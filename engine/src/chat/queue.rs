//! In-process order of the socket messages of each session.
//!
//! A message takes a [`Ticket`] as it arrives, before anything runs in the
//! background, so the messages of one session are answered one at a time
//! in the order this engine received them, from every connection. Each
//! session keeps one line of at most [`MAX_QUEUED`] entries in arrival
//! order, each marked once the message's up-front events are stored. A
//! message stores its own up-front events once every entry before it is
//! marked, and runs its turn once it is first in line. An entry leaves the
//! line when its turn is over and its lease freed, or as soon as its
//! message is dropped (refused, failed, or panicked): the messages behind
//! it then still wait for every entry before it, so nothing overtakes and
//! a dropped message never blocks or lingers. Nothing here is stored:
//! ordinary accepted direct messages have separate durable recovery metadata,
//! while unaccepted typed actions are lost when the engine stops. Taking messages back
//! ([`Queue::cut_in`]) goes before all that wait.
//!
//! A socket message first in line may [`Slot::open`] a running turn of its
//! own as a steering [`Target`]. The one message right behind it, and only
//! that one, so that nothing overtakes a message queued before it, and only
//! when it arrived while that message was first in line, may then
//! [`Ticket::offer`] itself to that turn when it is plain chat for the
//! target's bot alone, from the target's device, with the same model
//! override. Every other message just waits for its turn. A target leaves
//! the line with its [`Open`], or at the latest with its message's place.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::{mpsc, watch};

use crate::Fault;
use crate::ai::{ModelOverride, steer};

/// Socket messages one session may have waiting or running at once, the
/// running one included; further messages get `limited`.
pub const MAX_QUEUED: usize = 8;

/// The lines of every session, shared by every clone of the chat.
#[derive(Clone, Default)]
pub(super) struct Queue(Arc<Mutex<Lines>>);

#[derive(Default)]
struct Lines {
    /// ID of the next entry.
    next: u64,
    sessions: HashMap<i64, Line>,
}

/// The messages of one session in arrival order, each with whether its
/// up-front events are stored, the steering targets each opened, and the
/// wake-up of its waiting messages.
struct Line {
    entries: VecDeque<(u64, bool)>,
    targets: Vec<(u64, Target)>,
    /// Those of the entries that take messages back.
    cuts: Vec<u64>,
    changed: watch::Sender<()>,
}

impl Line {
    fn new() -> Self {
        Self {
            entries: VecDeque::new(),
            targets: Vec::new(),
            cuts: Vec::new(),
            changed: watch::Sender::new(()),
        }
    }
}

/// A running interactive turn that takes a message mid-turn, through
/// `sender`, from `device` for `bot` alone, with the same `model`.
pub(super) struct Target {
    pub(super) device: i64,
    pub(super) bot: i64,
    /// Cursor of the turn's `ai_started`.
    pub(super) turn: i64,
    pub(super) model: Option<ModelOverride>,
    pub(super) sender: mpsc::Sender<steer::Input>,
}

/// What a waiting message asks of a target: plain chat from `device` for
/// `bot` alone, with `model`.
#[derive(Clone, Copy)]
pub(super) struct Want<'a> {
    pub(super) device: i64,
    pub(super) bot: i64,
    pub(super) model: Option<&'a ModelOverride>,
}

impl Target {
    fn takes(&self, want: Want<'_>) -> bool {
        self.device == want.device && self.bot == want.bot && self.model.as_ref() == want.model
    }
}

impl Queue {
    pub(super) fn occupied(&self, session: i64) -> bool {
        self.lock().sessions.contains_key(&session)
    }

    /// The next place of `session`, `Limited` while [`MAX_QUEUED`] messages
    /// of it wait or run.
    pub(super) fn take(&self, session: i64) -> Result<Ticket, Fault> {
        let mut guard = self.lock();
        let lines = &mut *guard;
        let line = lines.sessions.entry(session).or_insert_with(Line::new);
        if line.entries.len() >= MAX_QUEUED {
            return Err(Fault::Limited);
        }
        let head = line.entries.front().map(|(head, _)| *head);
        let id = lines.next;
        lines.next += 1;
        line.entries.push_back((id, false));
        let changed = line.changed.subscribe();
        drop(guard);
        let entry = Entry {
            queue: self.clone(),
            session,
            id,
        };
        Ok(Ticket {
            session,
            head,
            mark: Some(Mark(entry.clone())),
            slot: Slot(entry),
            changed,
        })
    }

    /// A place of `session` right behind what is first in its line, before
    /// every message that waits, however many: for taking messages back, which
    /// those behind must not overtake. It has no events to store up front.
    pub(super) fn cut_in(&self, session: i64) -> Ticket {
        let mut guard = self.lock();
        let lines = &mut *guard;
        let line = lines.sessions.entry(session).or_insert_with(Line::new);
        let head = line.entries.front().map(|(head, _)| *head);
        let id = lines.next;
        lines.next += 1;
        line.entries.insert(line.entries.len().min(1), (id, true));
        line.cuts.push(id);
        let changed = line.changed.subscribe();
        drop(guard);
        Ticket {
            session,
            head,
            mark: None,
            slot: Slot(Entry {
                queue: self.clone(),
                session,
                id,
            }),
            changed,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Lines> {
        // The lines stay consistent even if a holder panicked.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One message's entry in its session's line.
#[derive(Clone)]
struct Entry {
    queue: Queue,
    session: i64,
    id: u64,
}

impl Entry {
    /// How many entries are before this one, and whether all of them are
    /// marked.
    fn before(&self) -> Before {
        let lines = self.queue.lock();
        let mut before = Before {
            waiting: 0,
            marked: true,
        };
        if let Some(line) = lines.sessions.get(&self.session) {
            for (_, marked) in line.entries.iter().take_while(|(id, _)| *id != self.id) {
                before.waiting += 1;
                before.marked &= *marked;
            }
        }
        before
    }

    /// Where this entry stands for `want`, and the turn of `origin`, the
    /// entry first in line when this one arrived, it may be offered to.
    fn place(&self, origin: Option<u64>, want: Want<'_>) -> Place {
        let lines = self.queue.lock();
        let Some(line) = lines.sessions.get(&self.session) else {
            return Place::First;
        };
        let mut ids = line.entries.iter().map(|(id, _)| *id);
        let Some(head) = ids.next().filter(|head| *head != self.id) else {
            return Place::First;
        };
        if Some(head) != origin || ids.next() != Some(self.id) {
            return Place::Wait;
        }
        line.targets
            .iter()
            .find(|(owner, target)| *owner == head && target.takes(want))
            .map_or(Place::Wait, |(_, target)| Place::Steer(target.turn))
    }
}

enum Place {
    /// Nothing before this entry.
    First,
    /// Right behind the message whose running turn `.0` takes it.
    Steer(i64),
    Wait,
}

#[derive(Clone, Copy)]
struct Before {
    waiting: usize,
    marked: bool,
}

/// The place of one socket message in its session's line.
pub struct Ticket {
    pub(super) session: i64,
    /// The entry first in line when this message arrived, the only one
    /// whose turns it may steer.
    head: Option<u64>,
    mark: Option<Mark>,
    slot: Slot,
    changed: watch::Receiver<()>,
}

impl Ticket {
    /// Waits until every message before stored its up-front events.
    pub(super) async fn after_recorded(&mut self) {
        self.wait(|before| before.marked).await;
    }

    /// Whether a message before still waits or runs.
    pub(super) fn behind(&self) -> bool {
        self.slot.0.before().waiting > 0
    }

    /// Whether messages of the session are being taken back before this one
    /// may go on.
    pub(super) fn held(&self) -> bool {
        let entry = &self.slot.0;
        let lines = entry.queue.lock();
        lines.sessions.get(&entry.session).is_some_and(|line| {
            line.entries
                .iter()
                .take_while(|(id, _)| *id != entry.id)
                .any(|(id, _)| line.cuts.contains(id))
        })
    }

    /// Marks this message's up-front events as stored.
    pub(super) fn recorded(&mut self) {
        self.mark = None;
    }

    /// Waits until this message is first in line: every turn before is
    /// over and its lease freed.
    pub(super) async fn after_turn(&mut self) {
        self.wait(|before| before.waiting == 0).await;
    }

    /// Whether [`Ticket::steerable`] would name a turn right now.
    pub(super) fn steers(&self, want: Want<'_>) -> bool {
        matches!(self.slot.0.place(self.head, want), Place::Steer(_))
    }

    /// Waits until this message is first in line, `None`, or right behind
    /// the message that was first in line when it arrived and whose running
    /// turn, returned by its cursor, takes `want`. Cancel-safe.
    pub(super) async fn steerable(&mut self, want: Want<'_>) -> Option<i64> {
        loop {
            self.changed.borrow_and_update();
            match self.slot.0.place(self.head, want) {
                Place::First => return None,
                Place::Steer(turn) => return Some(turn),
                Place::Wait => {}
            }
            if self.changed.changed().await.is_err() {
                return None;
            }
        }
    }

    /// Hands `input` to the running turn `turn` when it still takes `want`
    /// from this message, as [`Ticket::steerable`] found; gives it back
    /// otherwise, or when the turn's inbox is full or closed.
    pub(super) fn offer(
        &self,
        want: Want<'_>,
        turn: i64,
        input: steer::Input,
    ) -> Result<(), steer::Input> {
        let entry = &self.slot.0;
        let lines = entry.queue.lock();
        let Some(line) = lines.sessions.get(&entry.session) else {
            return Err(input);
        };
        let mut ids = line.entries.iter().map(|(id, _)| *id);
        let (Some(head), Some(next)) = (ids.next(), ids.next()) else {
            return Err(input);
        };
        let target = line
            .targets
            .iter()
            .find(|(owner, target)| *owner == head && target.turn == turn && target.takes(want));
        match target {
            Some((_, target)) if next == entry.id && Some(head) == self.head => target
                .sender
                .try_send(input)
                .map_err(|error| error.into_inner()),
            _ => Err(input),
        }
    }

    /// Waits until `test` of the entries before holds. Cancel-safe.
    async fn wait(&mut self, test: impl Fn(Before) -> bool) {
        loop {
            self.changed.borrow_and_update();
            if test(self.slot.0.before()) || self.changed.changed().await.is_err() {
                return;
            }
        }
    }

    /// The mark still owed once this message's events are stored, and its
    /// place.
    pub(super) fn into_parts(self) -> (Option<Mark>, Slot) {
        (self.mark, self.slot)
    }
}

/// Marks its entry as recorded when dropped.
pub(super) struct Mark(Entry);

impl Drop for Mark {
    fn drop(&mut self) {
        let mut lines = self.0.queue.lock();
        if let Some(line) = lines.sessions.get_mut(&self.0.session)
            && let Some(entry) = line.entries.iter_mut().find(|(id, _)| *id == self.0.id)
        {
            entry.1 = true;
            line.changed.send_replace(());
        }
    }
}

/// Removes its entry from the line when dropped: held until a message's
/// turn is over and its lease freed.
pub(super) struct Slot(Entry);

impl Slot {
    /// Lets the message right behind this one steer `target`, a running
    /// turn of this message, until the returned [`Open`] or this place is
    /// dropped.
    pub(super) fn open(&self, target: Target) -> Open {
        let entry = self.0.clone();
        let turn = target.turn;
        let mut lines = entry.queue.lock();
        if let Some(line) = lines.sessions.get_mut(&entry.session)
            && line.entries.iter().any(|(id, _)| *id == entry.id)
        {
            line.targets.push((entry.id, target));
            line.changed.send_replace(());
        }
        drop(lines);
        Open { entry, turn }
    }
}

/// Withdraws its steering [`Target`] when dropped: held while the turn
/// runs.
pub(super) struct Open {
    entry: Entry,
    turn: i64,
}

impl Drop for Open {
    fn drop(&mut self) {
        let mut lines = self.entry.queue.lock();
        let Some(line) = lines.sessions.get_mut(&self.entry.session) else {
            return;
        };
        let before = line.targets.len();
        line.targets
            .retain(|(owner, target)| *owner != self.entry.id || target.turn != self.turn);
        if line.targets.len() != before {
            line.changed.send_replace(());
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut lines = self.0.queue.lock();
        let Some(line) = lines.sessions.get_mut(&self.0.session) else {
            return;
        };
        line.entries.retain(|(id, _)| *id != self.0.id);
        line.targets.retain(|(owner, _)| *owner != self.0.id);
        line.cuts.retain(|id| *id != self.0.id);
        if line.entries.is_empty() {
            lines.sessions.remove(&self.0.session);
        } else {
            line.changed.send_replace(());
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;
    use tokio::sync::oneshot::error::TryRecvError;

    use super::*;

    /// Messages dropped while the one before still runs, as refused ones
    /// are, neither let the message after them overtake it nor pile up.
    #[tokio::test]
    async fn dropped_messages_keep_the_order() {
        let queue = Queue::default();
        let head = queue.take(1).expect("head");
        for _ in 0..4 * MAX_QUEUED {
            drop(queue.take(1).expect("a dropped message frees its place"));
        }
        let mut next = queue.take(1).expect("next");
        assert!(queue.take(2).is_ok(), "other sessions have their own line");

        assert!(next.behind());
        assert!(next.after_recorded().now_or_never().is_none());
        let (mark, slot) = head.into_parts();
        drop(mark);
        assert!(next.after_recorded().now_or_never().is_some());
        assert!(next.behind(), "the head still runs");
        assert!(next.after_turn().now_or_never().is_none());

        drop(slot);
        assert!(next.after_turn().now_or_never().is_some());
        assert!(!next.behind());
        drop(next);
        assert!(queue.lock().sessions.is_empty());
    }

    /// Taking messages back waits for what runs, and what waits for it, also
    /// when the line is full; meanwhile nothing steers.
    #[tokio::test]
    async fn taking_back_goes_right_behind_what_runs() {
        let queue = Queue::default();
        let (_mark, slot) = queue.take(1).expect("head").into_parts();
        let (target, _inbox) = target(9);
        let _open = slot.open(target);
        let mut waiting: Vec<Ticket> = (1..MAX_QUEUED)
            .map(|_| queue.take(1).expect("place"))
            .collect();
        let want = Want {
            device: 1,
            bot: 5,
            model: None,
        };
        assert!(waiting[0].steers(want) && !waiting[0].held());
        let mut back = queue.cut_in(1);
        assert!(!waiting[0].steers(want) && waiting[0].held() && !back.held());
        assert!(back.after_turn().now_or_never().is_none());
        drop(slot);
        assert!(back.after_turn().now_or_never().is_some());
        assert!(waiting[0].after_turn().now_or_never().is_none());
        drop(back);
        assert!(waiting[0].after_turn().now_or_never().is_some());
        assert!(!waiting[0].held());
        drop(waiting);
        assert!(!queue.cut_in(1).behind(), "an idle chat");
        assert!(queue.lock().sessions.is_empty());
    }

    /// A running socket turn and the inbox it would read steering from.
    fn target(turn: i64) -> (Target, steer::Inbox) {
        let (sender, inbox) = steer::channel();
        let target = Target {
            device: 1,
            bot: 5,
            turn,
            model: None,
            sender,
        };
        (target, inbox)
    }

    /// Only the message right behind the running one steers it, and only
    /// with the same device, bot, and model override; the rest wait, and
    /// a withdrawn target takes nothing.
    #[tokio::test]
    async fn only_the_next_matching_message_steers() {
        let queue = Queue::default();
        let (_mark, slot) = queue.take(1).expect("head").into_parts();
        let (target, _inbox) = target(9);
        let open = slot.open(target);
        let mut next = queue.take(1).expect("next");
        let mut after = queue.take(1).expect("after");

        let want = Want {
            device: 1,
            bot: 5,
            model: None,
        };
        let model = ModelOverride::new("codex", "gpt-5", None, false, None, None).expect("model");
        for other in [
            Want { device: 2, ..want },
            Want { bot: 6, ..want },
            Want {
                model: Some(&model),
                ..want
            },
        ] {
            assert!(next.steerable(other).now_or_never().is_none());
            let (input, _outcome) = steer::Input::new(3, "use tabs");
            assert!(next.offer(other, 9, input).is_err());
        }
        assert_eq!(next.steerable(want).now_or_never(), Some(Some(9)));
        assert!(
            after.steerable(want).now_or_never().is_none(),
            "nothing overtakes the message before"
        );
        let (input, _outcome) = steer::Input::new(4, "and spaces");
        assert!(after.offer(want, 9, input).is_err());
        let (input, _outcome) = steer::Input::new(3, "use tabs");
        assert!(next.offer(want, 8, input).is_err(), "another turn");

        drop(next);
        assert_eq!(after.steerable(want).now_or_never(), Some(Some(9)));
        drop(open);
        assert!(after.steerable(want).now_or_never().is_none());
        let (input, _outcome) = steer::Input::new(4, "and spaces");
        assert!(after.offer(want, 9, input).is_err());
        drop(slot);
        assert_eq!(after.steerable(want).now_or_never(), Some(None));
        drop(after);
        assert!(queue.lock().sessions.is_empty());
    }

    /// A target holds one offer at a time, and an offer still in its inbox
    /// when the run ends was never delivered.
    #[test]
    fn one_offer_at_a_time_and_none_after_the_run() {
        let queue = Queue::default();
        let (_mark, slot) = queue.take(1).expect("head").into_parts();
        let (target, inbox) = target(9);
        let _open = slot.open(target);
        let next = queue.take(1).expect("next");
        let want = Want {
            device: 1,
            bot: 5,
            model: None,
        };
        let (first, mut delivered) = steer::Input::new(3, "use tabs");
        assert!(next.offer(want, 9, first).is_ok());
        let (second, mut refused) = steer::Input::new(3, "use tabs");
        assert!(next.offer(want, 9, second).is_err());
        assert_eq!(refused.try_recv(), Err(TryRecvError::Closed));

        drop(inbox);
        assert_eq!(delivered.try_recv(), Err(TryRecvError::Closed));
        let (third, _outcome) = steer::Input::new(3, "use tabs");
        assert!(next.offer(want, 9, third).is_err());
    }

    /// A message steers only turns of the message first in line when it
    /// arrived: once that one is over, a later turn that opens before it
    /// never takes it, so it answers in its own turn.
    #[test]
    fn only_the_head_at_arrival_is_steered() {
        let queue = Queue::default();
        let (_head_mark, head) = queue.take(1).expect("head").into_parts();
        let (_queued_mark, queued) = queue.take(1).expect("queued").into_parts();
        let mut late = queue.take(1).expect("late");
        drop(head);
        let (target, _inbox) = target(9);
        let _open = queued.open(target);
        let want = Want {
            device: 1,
            bot: 5,
            model: None,
        };
        assert!(late.steerable(want).now_or_never().is_none());
        let (input, _outcome) = steer::Input::new(3, "use tabs");
        assert!(late.offer(want, 9, input).is_err());
        drop(queued);
        assert_eq!(late.steerable(want).now_or_never(), Some(None));
    }

    /// A place that leaves the line takes its targets along, even while
    /// their [`Open`] lives on.
    #[test]
    fn a_freed_place_withdraws_its_targets() {
        let queue = Queue::default();
        let (_mark, slot) = queue.take(1).expect("head").into_parts();
        let (target, _inbox) = target(9);
        let open = slot.open(target);
        let next = queue.take(1).expect("next");
        drop(slot);
        assert!(queue.lock().sessions[&1].targets.is_empty());
        drop(open);
        drop(next);
        assert!(queue.lock().sessions.is_empty());
    }

    #[test]
    fn a_full_line_is_limited() {
        let queue = Queue::default();
        let line: Vec<Ticket> = (0..MAX_QUEUED)
            .map(|_| queue.take(1).expect("place"))
            .collect();
        assert_eq!(queue.take(1).err(), Some(Fault::Limited));
        drop(line);
        assert!(queue.take(1).is_ok());
    }
}
