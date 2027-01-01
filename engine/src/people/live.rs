//! What a room shows while it happens and nobody keeps: who is typing, the
//! parts of an answer being written, and how far each person has read.
//!
//! Nothing here is stored, searched, alerted or shown to a bot, and no signal
//! proves anything: whoever passes one on checks who may see its room, and
//! whoever takes one from a peer checks that this peer may send it. A receiver
//! that falls behind loses the oldest signals; it drops the parts it shows and
//! waits for the stored post.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tokio::time::Instant;

/// Signals kept for a receiver that is behind.
const CAPACITY: usize = 512;
/// Shortest time between two signals that the same person types in a room.
/// Pages send one every 3 seconds, which may arrive a little closer.
const TYPING_PACE: Duration = Duration::from_millis(2500);

/// Where a signal began, which decides who hears it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    /// This engine: its pages and the linked servers.
    Here,
    /// A local bot's work and partial answer. Never forward to a link.
    Owner,
    /// Another server: only the pages of this one, never another link.
    Peer,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkStatus {
    Running,
    Ok,
    Error,
}

/// `room`, `author` and `question` are room, account and post IDs. `bot` is
/// numbered by its owner, the `author`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Signal {
    Typing {
        room: String,
        author: String,
    },
    /// Text of the answer to `question` from its byte `at` on. An empty part
    /// at 0 says that answering started.
    Part {
        room: String,
        question: String,
        author: String,
        bot: i64,
        at: i64,
        text: String,
    },
    /// Local owner only. A call number within this answer and a tool category,
    /// never arguments, results or model notes.
    Work {
        room: String,
        question: String,
        author: String,
        bot: i64,
        call: u32,
        tool: String,
        status: WorkStatus,
    },
    /// Nothing more comes, and every part shown disappears.
    Gone {
        room: String,
        question: String,
        author: String,
        bot: i64,
    },
    /// `author` has read the entries of `room` up to number `seq`.
    Read {
        room: String,
        author: String,
        seq: i64,
    },
}

/// The one channel of a process, shared by all its accounts.
#[derive(Clone)]
pub struct Live {
    sender: broadcast::Sender<(Origin, Signal)>,
    /// When who last typed, by room and author.
    typed: Arc<Mutex<HashMap<(String, String), Instant>>>,
}

impl Default for Live {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(CAPACITY);
        Self {
            sender,
            typed: Arc::default(),
        }
    }
}

impl Live {
    /// Only typing and read marks can go on to a linked server.
    pub fn publish(&self, signal: Signal) {
        let origin = match signal {
            Signal::Read { .. } | Signal::Typing { .. } => Origin::Here,
            Signal::Part { .. } | Signal::Work { .. } | Signal::Gone { .. } => Origin::Owner,
        };
        let _ = self.sender.send((origin, signal));
    }

    /// Tells that `author` of this engine types in `room`, unless that was
    /// just told.
    pub fn typing(&self, room: String, author: String) {
        let mut typed = self.typed.lock().unwrap_or_else(PoisonError::into_inner);
        typed.retain(|_, last| last.elapsed() < TYPING_PACE);
        if let Entry::Vacant(first) = typed.entry((room.clone(), author.clone())) {
            first.insert(Instant::now());
            self.publish(Signal::Typing { room, author });
        }
    }

    /// A signal a peer was allowed to send, for the pages of this engine.
    pub fn receive(&self, signal: Signal) {
        let _ = self.sender.send((Origin::Peer, signal));
    }

    pub fn subscribe(&self) -> broadcast::Receiver<(Origin, Signal)> {
        self.sender.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_with_a_field_this_engine_does_not_know_is_refused() {
        let text = r#"{"kind":"typing","room":"r","author":"a"}"#;
        let signal = Signal::Typing {
            room: "r".into(),
            author: "a".into(),
        };
        assert_eq!(serde_json::to_string(&signal).expect("text"), text);
        assert_eq!(
            serde_json::from_str::<Signal>(text).expect("signal"),
            signal
        );
        let more = r#"{"kind":"typing","room":"r","author":"a","text":"b"}"#;
        assert!(serde_json::from_str::<Signal>(more).is_err());
    }
}
