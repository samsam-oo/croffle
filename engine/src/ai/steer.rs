//! Steering: a user message for a turn that is already running
//! ([`super::Ai::run_interactive`]), handed to its CLI as more input of the
//! same turn instead of waiting for a turn of its own.
//!
//! The chat offers one [`Input`] at a time through the channel of
//! [`channel`] and learns its fate from the [`Input::new`] receiver:
//!
//! - `Ok(true)`: the CLI took it into the running turn, and the receiver of
//!   the turn's [`super::Piece::Steered`] recorded that and accepted it
//!   ([`super::Steered::accept`]);
//! - `Ok(false)`: the CLI explicitly refused it ([`Input::reject`]);
//! - `Err(fault)`: it may or may not have reached the CLI, or the CLI took
//!   it but that was never recorded: it was dropped after
//!   [`Input::dispatched`], before an answer. Never send it again;
//! - closed without an answer: it never reached the CLI (the turn ended, or
//!   the adapter could not take it), so it is still the chat's to queue.
//!
//! An attempt marks itself as having acted once input is dispatched, so the
//! turn is never retried on another account or session after it.

use std::sync::Arc;

use tokio::sync::{Mutex, mpsc, oneshot};

use super::Piece;
use super::ledger::Kind;
use crate::Fault;
use crate::config::ApprovalMode;
use crate::images::Picture;

/// Where an interactive turn ([`super::Ai::run_interactive`]) sends its
/// reply, and the user messages that may steer it; `inbox: None` never
/// steers.
pub(crate) struct Stream {
    pub tx: mpsc::Sender<Piece>,
    pub inbox: Option<Inbox>,
    /// The pictures of the user's message, in order.
    pub images: Arc<[Picture]>,
    /// The block on the files of the user's message, put right before its
    /// text ([`crate::files::block`]); empty without any.
    pub files: Arc<str>,
    /// The block on the message the user's message answers, put before
    /// `files` (`crate::chat::quote`); empty for none.
    pub reply: Arc<str>,
    /// The mode of a bot without stored approvals.
    pub approvals: ApprovalMode,
    /// What started the turn, for the usage records.
    pub kind: Kind,
    /// Cursor of the turn's `ai_started`, if it is one of a chat.
    pub turn: Option<i64>,
    /// Only the chat's ordered writer records native shortening boundaries.
    pub compactions: Option<Arc<super::compact::Boundaries>>,
}

/// A user message offered to a running turn. Dropped without an answer, it
/// is uncertain once [`Input::dispatched`], else simply not delivered.
pub(crate) struct Input {
    /// The message as the user wrote it, after the blocks on the message it
    /// answers and on its files, if any, passed to the CLI as is; may be empty
    /// with `images`.
    pub text: String,
    /// The pictures of the message, in order.
    pub images: Arc<[Picture]>,
    /// The `user` event of the message.
    cursor: i64,
    ack: Option<oneshot::Sender<Result<bool, Fault>>>,
    dispatched: bool,
}

impl Input {
    /// The message of the `user` event at `cursor`, and where its outcome
    /// arrives.
    pub(crate) fn new(cursor: i64, text: &str) -> (Self, oneshot::Receiver<Result<bool, Fault>>) {
        Self::with_images(cursor, text, Arc::default())
    }

    /// [`Input::new`] for a message with pictures, if any.
    pub(crate) fn with_images(
        cursor: i64,
        text: &str,
        images: Arc<[Picture]>,
    ) -> (Self, oneshot::Receiver<Result<bool, Fault>>) {
        let (ack, outcome) = oneshot::channel();
        let input = Self {
            text: text.to_owned(),
            images,
            cursor,
            ack: Some(ack),
            dispatched: false,
        };
        (input, outcome)
    }

    /// Marks the input as possibly delivered: call it right before writing
    /// it to the CLI. Dropping it unanswered after this is
    /// [`Fault::Unavailable`], never a silent fallback.
    pub(crate) fn dispatched(&mut self) {
        self.dispatched = true;
    }

    /// The CLI explicitly refused the input: it stays the chat's to queue.
    pub(crate) fn reject(mut self) {
        self.answer(Ok(false));
    }

    /// The `user` event of the message.
    pub(super) fn cursor(&self) -> i64 {
        self.cursor
    }

    /// The CLI took the input into the running turn.
    pub(super) fn accept(mut self) {
        self.answer(Ok(true));
    }

    fn answer(&mut self, outcome: Result<bool, Fault>) {
        if let Some(ack) = self.ack.take() {
            // The chat may have stopped waiting; nothing is left to tell.
            let _ = ack.send(outcome);
        }
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        if self.dispatched {
            self.answer(Err(Fault::Unavailable));
        }
    }
}

/// The receiving end of [`channel`], owned by one interactive run. Inputs
/// still waiting in it when the run ends are dropped undelivered.
pub(crate) struct Inbox(Mutex<mpsc::Receiver<Input>>);

impl Inbox {
    /// The next offered input; `None` once every sender is gone.
    pub(super) async fn recv(&self) -> Option<Input> {
        self.0.lock().await.recv().await
    }
}

/// A channel for steering one running turn, holding one input at a time.
pub(crate) fn channel() -> (mpsc::Sender<Input>, Inbox) {
    let (tx, rx) = mpsc::channel(1);
    (tx, Inbox(Mutex::new(rx)))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::oneshot::error::TryRecvError;

    use super::*;
    use crate::ai::{IDLE, Piece, Turn};

    #[test]
    fn only_dispatched_input_is_uncertain_when_dropped() {
        let (input, mut outcome) = Input::new(7, "stop");
        drop(input);
        assert_eq!(outcome.try_recv(), Err(TryRecvError::Closed));

        let (mut input, mut outcome) = Input::new(7, "stop");
        input.dispatched();
        drop(input);
        assert_eq!(outcome.try_recv(), Ok(Err(Fault::Unavailable)));
    }

    #[test]
    fn rejection_is_explicit_even_after_dispatch() {
        let (input, mut outcome) = Input::new(7, "stop");
        input.reject();
        assert_eq!(outcome.try_recv(), Ok(Ok(false)));

        let (mut input, mut outcome) = Input::new(7, "stop");
        input.dispatched();
        input.reject();
        assert_eq!(outcome.try_recv(), Ok(Ok(false)));
    }

    #[tokio::test]
    async fn holds_one_input_and_drops_the_rest_undelivered() {
        let (tx, inbox) = channel();
        let (first, mut first_outcome) = Input::new(1, "a");
        let (second, mut second_outcome) = Input::new(2, "b");
        assert!(tx.try_send(first).is_ok());
        let Err(mpsc::error::TrySendError::Full(second)) = tx.try_send(second) else {
            panic!("a second input must wait");
        };
        drop(second);
        assert_eq!(second_outcome.try_recv(), Err(TryRecvError::Closed));
        drop(inbox);
        assert_eq!(first_outcome.try_recv(), Err(TryRecvError::Closed));
    }

    #[tokio::test]
    async fn a_turn_without_inbox_never_steers() {
        let (tx, _rx) = mpsc::channel(1);
        let turn = Turn::new("", "", None, &tx, IDLE);
        let wait = tokio::time::timeout(Duration::from_millis(20), turn.steering());
        assert!(wait.await.is_err());

        let (sender, inbox) = channel();
        drop(sender);
        let mut turn = Turn::new("", "", None, &tx, IDLE);
        turn.inbox = Some(&inbox);
        let wait = tokio::time::timeout(Duration::from_millis(20), turn.steering());
        assert!(wait.await.is_err());
    }

    #[tokio::test]
    async fn steered_input_is_taken_only_once_its_receiver_accepts_it() {
        let (tx, mut rx) = mpsc::channel(1);
        let (sender, inbox) = channel();
        let mut turn = Turn::new("", "", None, &tx, IDLE);
        turn.inbox = Some(&inbox);
        let (input, mut outcome) = Input::new(42, "use tabs");
        sender.send(input).await.expect("inbox open");
        let mut input = turn.steering().await;
        assert_eq!(input.text, "use tabs");
        turn.dispatched(&mut input);
        assert!(turn.acted());
        assert_eq!(outcome.try_recv(), Err(TryRecvError::Empty));
        turn.steered(input).await.expect("receiver open");
        assert_eq!(outcome.try_recv(), Err(TryRecvError::Empty));
        let Ok(Piece::Steered(steered)) = rx.try_recv() else {
            panic!("the steering must be handed on");
        };
        assert_eq!(steered.user(), 42);
        let shown = format!("{steered:?}");
        assert!(!shown.contains("tabs") && !shown.contains("42"));
        assert_eq!(outcome.try_recv(), Err(TryRecvError::Empty));
        steered.accept();
        assert_eq!(outcome.try_recv(), Ok(Ok(true)));
    }

    /// The CLI took the input, but the chat stopped before it recorded
    /// that: whether the piece still waits in the channel or was received
    /// and never accepted, the outcome is unknown, never taken or queued.
    #[tokio::test]
    async fn steering_lost_before_it_is_recorded_is_uncertain() {
        let (tx, rx) = mpsc::channel(1);
        let turn = Turn::new("", "", None, &tx, IDLE);
        let (input, mut outcome) = Input::new(42, "use tabs");
        turn.steered(input).await.expect("receiver open");
        assert_eq!(outcome.try_recv(), Err(TryRecvError::Empty));
        drop(rx);
        assert_eq!(outcome.try_recv(), Ok(Err(Fault::Unavailable)));

        let (tx, mut rx) = mpsc::channel(1);
        let turn = Turn::new("", "", None, &tx, IDLE);
        let (input, mut outcome) = Input::new(42, "use tabs");
        turn.steered(input).await.expect("receiver open");
        let Ok(Piece::Steered(steered)) = rx.try_recv() else {
            panic!("the steering must be handed on");
        };
        drop(steered);
        assert_eq!(outcome.try_recv(), Ok(Err(Fault::Unavailable)));
    }

    #[tokio::test]
    async fn steering_a_turn_nobody_receives_is_uncertain() {
        let (tx, rx) = mpsc::channel(1);
        drop(rx);
        let turn = Turn::new("", "", None, &tx, IDLE);
        let (input, mut outcome) = Input::new(42, "use tabs");
        assert_eq!(turn.steered(input).await, Err(Fault::Unavailable));
        assert!(turn.acted());
        assert_eq!(outcome.try_recv(), Ok(Err(Fault::Unavailable)));
    }
}
