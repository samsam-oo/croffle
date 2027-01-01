//! What the local bot owner sees in a shared room while their bot answers:
//! tool categories and, where the
//! engine allows it ([`Parts::new`]), the finished words of a reply.
//!
//! A part goes out only for a reply whose first line said so
//! ([`ai::body`]), so an offer or a private draft never does. A refusal in the
//! bot's own words is a reply and may stream. Parts go out at most once every
//! [`PACE`], after the check of everything released so far together with
//! it, up to the last whole word; and while the audience, its permissions and
//! the room are what they were when the question was taken. Nothing is stored:
//! the finished answer is checked again and posted as a whole. Whatever ends
//! the answer otherwise takes the parts back, also a dropped turn.

use std::time::Duration;

use tokio::time::Instant;

use super::live::{Live, Signal, WorkStatus};
use super::{Local, Message, ai, transport};
use crate::Fault;
use crate::http::AppState;

/// Shortest time between two parts of an answer.
pub(super) const PACE: Duration = Duration::from_millis(80);
/// How often a room is told that a bot still answers, before any text. Pages
/// drop what they show after [`SILENCE`] without a signal.
const BEAT: Duration = Duration::from_secs(5);
/// Longest wait for the next part before those shown disappear.
const SILENCE: Duration = Duration::from_secs(15);
/// Set to `0` to show rooms only that a bot answers, not its reply growing.
const STREAM_VAR: &str = "CROFFLE_STREAM_ROOM_ANSWERS";

/// [`AppState::stream_answers`] as the engine's environment has it: on unless
/// turned off.
pub fn stream_from_env() -> bool {
    std::env::var(STREAM_VAR).map_or(true, |value| value.trim() != "0")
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
    calls: u32,
    over: bool,
}

impl Parts {
    /// The parts of the answer of `bot` to `question`, none of them shown yet.
    /// This alone decides whether a room gets text before it is posted: with
    /// [`AppState::stream_answers`], whichever provider answers. Both keep to
    /// the format (`tests/fixtures/room_answers.json`); a new one has to show
    /// that first. Rooms joined by code get no signal.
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
            calls: 0,
            over: local.local_policy.is_none() || local.room.direct,
        }
    }

    pub(super) fn streams(&self) -> bool {
        self.streams && !self.over
    }

    pub(super) fn start(&mut self, tool: &str) -> u32 {
        self.calls += 1;
        self.work(self.calls, tool, WorkStatus::Running);
        self.calls
    }

    pub(super) fn finish(&mut self, call: u32, tool: &str, ok: bool) {
        self.work(
            call,
            tool,
            if ok {
                WorkStatus::Ok
            } else {
                WorkStatus::Error
            },
        );
    }

    fn work(&mut self, call: u32, tool: &str, status: WorkStatus) {
        if self.over {
            return;
        }
        self.live.publish(Signal::Work {
            room: self.room.clone(),
            question: self.question.clone(),
            author: self.author.clone(),
            bot: self.bot,
            call,
            tool: tool.to_owned(),
            status,
        });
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
        let Some(text) = self.due(raw)? else {
            return Ok(());
        };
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

    /// What of `raw` goes out now: new text, or none to tell that the bot still
    /// answers. `None` for nothing; after [`SILENCE`] that also takes back the
    /// text shown.
    fn due<'a>(&mut self, raw: &'a str) -> Result<Option<&'a str>, Fault> {
        if self.over {
            return Ok(None);
        }
        let ready = match ai::body(raw).filter(|_| self.streams) {
            Some(body) => ai::releasable(body)?,
            None => "",
        };
        let text = &ready[self.sent.min(ready.len())..];
        let quiet = self.heard.map(|heard| heard.elapsed());
        if !text.is_empty() {
            return Ok(Some(text));
        }
        if self.sent == 0 {
            return Ok(quiet.is_none_or(|quiet| quiet >= BEAT).then_some(""));
        }
        if quiet.is_some_and(|quiet| quiet >= SILENCE) {
            self.gone();
        }
        Ok(None)
    }

    /// Takes back whatever is shown and shows nothing more.
    pub(super) fn gone(&mut self) {
        if !std::mem::replace(&mut self.over, true) && (self.heard.is_some() || self.calls > 0) {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Parts of which `sent` bytes were shown, the last one `ago`.
    fn parts(live: &Live, sent: usize, ago: Duration) -> Parts {
        Parts {
            live: live.clone(),
            room: "room".into(),
            question: "question".into(),
            author: "author".into(),
            bot: 1,
            streams: true,
            sent,
            heard: Some(Instant::now().checked_sub(ago).expect("a time before")),
            calls: 0,
            over: false,
        }
    }

    #[test]
    fn text_disappears_after_fifteen_seconds_without_more() {
        let live = Live::default();
        let mut signals = live.subscribe();
        let raw = "{\"kind\":\"reply\"}\nThree lanterns";
        let shown = "Three".len();

        let mut early = parts(&live, shown, SILENCE - Duration::from_secs(1));
        assert_eq!(early.due(raw), Ok(None));
        assert!(signals.try_recv().is_err());
        early.posted();

        let mut late = parts(&live, shown, SILENCE);
        // Text that came in time still counts.
        assert_eq!(late.due(&format!("{raw} are")), Ok(Some(" lanterns")));
        assert_eq!(late.due(raw), Ok(None));
        let (_, signal) = signals.try_recv().expect("the end");
        assert!(matches!(signal, Signal::Gone { .. }), "{signal:?}");
        // Nothing comes back, and the end is told once.
        assert_eq!(late.due(&format!("{raw} are left ")), Ok(None));
        drop(late);
        assert!(signals.try_recv().is_err());
    }

    #[test]
    fn a_bot_that_wrote_nothing_yet_still_answers() {
        let live = Live::default();
        for raw in [
            "",
            "{\"kind\":\"offer\",\"draft\":\"Friday ",
            "Let me look ",
        ] {
            assert_eq!(parts(&live, 0, SILENCE).due(raw), Ok(Some("")), "{raw}");
            assert_eq!(parts(&live, 0, PACE).due(raw), Ok(None), "{raw}");
        }
    }
}
