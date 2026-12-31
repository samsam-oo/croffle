//! What a room sees while its bot answers: that it does, and, where the
//! engine allows it ([`Parts::new`]), the finished words of a reply.
//!
//! A part goes out only for a reply whose first line said so
//! ([`ai::body`]), so an offer, a refusal or a draft never does; at most one
//! every [`PACE`]; after the check of everything released so far together with
//! it, up to the last whole word; and while the audience, its permissions and
//! the room are what they were when the question was taken. Nothing is stored:
//! the finished answer is checked again and posted as a whole. Whatever ends
//! the answer otherwise takes the parts back, also a dropped turn.

use std::time::Duration;

use tokio::time::Instant;

use super::live::{Live, Signal};
use super::{Local, Message, ai, transport};
use crate::Fault;
use crate::http::AppState;

/// Shortest time between two parts of an answer.
pub(super) const PACE: Duration = Duration::from_millis(250);
/// How often a room is told that a bot still answers, before any text. Pages
/// drop what they show after [`SILENCE`] without a signal.
const BEAT: Duration = Duration::from_secs(5);
/// Longest wait for the next part before those shown disappear.
const SILENCE: Duration = Duration::from_secs(15);
/// Set to `1` to let rooms see the reply of a bot grow.
const STREAM_VAR: &str = "CROFFLE_STREAM_ROOM_ANSWERS";

/// [`AppState::stream_answers`] as the engine's environment has it: off unless
/// asked for.
pub fn stream_from_env() -> bool {
    std::env::var(STREAM_VAR).is_ok_and(|value| value.trim() == "1")
}

/// The parts of one answer.
pub(super) struct Parts {
    live: Live,
    room: String,
    question: String,
    author: String,
    bot: i64,
    /// Whether text goes out, or only that the bot answers.
    streams: bool,
    /// Bytes of the reply released so far.
    sent: usize,
    /// The latest signal; `None` before the first.
    heard: Option<Instant>,
    over: bool,
}

impl Parts {
    /// The parts of the answer of `bot` to `question`, none of them shown yet.
    /// This alone decides whether a room gets text before it is posted: only
    /// with [`AppState::stream_answers`], since no real AI provider has shown
    /// yet that it keeps to the format. Rooms joined by code get no signal.
    pub(super) fn new(state: &AppState, local: &Local, question: &Message, bot: i64) -> Self {
        Self {
            live: state.live.clone(),
            room: local.room.id.clone(),
            question: question.id.clone(),
            author: local.me.clone(),
            bot,
            streams: state.stream_answers,
            sent: 0,
            heard: None,
            over: local.local_policy.is_none(),
        }
    }

    pub(super) fn streams(&self) -> bool {
        self.streams && !self.over
    }

    /// Shows what is new and may be shown of `raw`, all the turn wrote since
    /// its last tool call. The caller comes at most once every [`PACE`]. A
    /// fault ends the answer: its text or its audience no longer passes.
    pub(super) async fn show(
        &mut self,
        state: &AppState,
        local: &Local,
        raw: &str,
    ) -> Result<(), Fault> {
        if self.over {
            return Ok(());
        }
        let ready = match ai::body(raw).filter(|_| self.streams) {
            Some(body) => ai::releasable(body)?,
            None => "",
        };
        let text = &ready[self.sent.min(ready.len())..];
        let quiet = self.heard.map(|heard| heard.elapsed());
        if text.is_empty() {
            if self.sent > 0 {
                if quiet.is_some_and(|quiet| quiet >= SILENCE) {
                    self.gone();
                }
                return Ok(());
            }
            if quiet.is_some_and(|quiet| quiet < BEAT) {
                return Ok(());
            }
        }
        transport::authorize_audience(state, local, self.bot).await?;
        self.live.publish(Signal::Part {
            room: self.room.clone(),
            question: self.question.clone(),
            author: self.author.clone(),
            bot: self.bot,
            at: i64::try_from(self.sent).map_err(|_| Fault::Unavailable)?,
            text: text.to_owned(),
        });
        self.sent += text.len();
        self.heard = Some(Instant::now());
        Ok(())
    }

    /// Takes back whatever is shown and shows nothing more.
    pub(super) fn gone(&mut self) {
        if !std::mem::replace(&mut self.over, true) && self.heard.is_some() {
            self.live.publish(Signal::Gone {
                room: self.room.clone(),
                question: self.question.clone(),
                author: self.author.clone(),
                bot: self.bot,
            });
        }
    }

    /// The posted answer takes the place of the parts.
    pub(super) fn posted(mut self) {
        self.over = true;
    }
}

impl Drop for Parts {
    fn drop(&mut self) {
        self.gone();
    }
}
