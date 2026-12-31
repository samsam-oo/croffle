//! The last message of a completed reply, found in its events.

use std::collections::VecDeque;

/// Whether event `$e` says where a reply splits, as the app's chat does: at a
/// boundary with a step after it, and at a steering message. Event order puts
/// all markers before the canonical ending.
///
/// An outcome that names its call or approval marks nothing: that one may be
/// from before the boundary. One that names neither is of a call refused
/// before it logged anything else, or follows its call in an older log. A sent
/// notice is a tool call with no other event; an arriving one is none. Members
/// brought in with `/room call` answer on their own, so the app hides that
/// step and keeps the words around it together. A refused one names no bots
/// and shows.
#[macro_export]
macro_rules! splitting {
    ($e:literal) => {
        concat!(
            "(",
            $e,
            ".kind IN ('ai_boundary', 'ai_steered', 'notice_sent', 'approval_requested', \
                'ask_requested', 'assistant_images') \
            OR ",
            $e,
            ".kind = 'ai_tool' AND ",
            $e,
            ".text !~ '^/room call( [0-9]+)+$' \
            OR (",
            $e,
            ".kind = 'error' OR ",
            $e,
            ".kind = 'result' AND ",
            $e,
            ".text <> 'ok') AND ",
            $e,
            ".call_id = 0 AND ",
            $e,
            ".approval_id = 0)"
        )
    };
}

pub use crate::splitting;

/// Finds the last message of a reply from its markers and then its canonical
/// text, both in event order.
#[derive(Default)]
pub struct Reply {
    pending: Option<usize>,
    splits: VecDeque<usize>,
    /// UTF-16 offset in the entire reply, not the retained excerpt.
    offset: usize,
    after_split: bool,
    excerpt: String,
}

impl Reply {
    pub fn event(&mut self, kind: &str, text: &str) {
        match kind {
            // A boundary by itself (e.g. a refused call without an event)
            // does not split the text in chat. A steering message does.
            "ai_boundary" => self.pending = text.parse().ok(),
            "ai_steered" => {
                self.pending = text.split_once(':').and_then(|(_, n)| n.parse().ok());
                self.split();
            }
            "assistant_part" | "assistant" => self.append(text),
            _ => self.split(),
        }
    }

    fn split(&mut self) {
        if let Some(at) = self.pending.take()
            && self.splits.back() != Some(&at)
        {
            self.splits.push_back(at);
        }
    }

    /// Where the text still to come splits, in UTF-16 units of the entire
    /// reply.
    pub fn splits(&self) -> impl Iterator<Item = usize> {
        self.splits.iter().copied()
    }

    /// Goes on at UTF-16 unit `offset` of the entire reply, for a caller that
    /// leaves out text before its last message.
    pub fn skip_to(&mut self, offset: usize) {
        self.offset = offset;
        while self.splits.front().is_some_and(|&at| at < offset) {
            self.splits.pop_front();
        }
    }

    fn append(&mut self, part: &str) {
        // Only count UTF-16 while there is still a split to find. Most
        // replies have none, no matter how long the text runs.
        let mut from = 0;
        for (index, c) in part.char_indices() {
            let Some(&at) = self.splits.front() else {
                break;
            };
            if self.offset == at {
                self.keep(&part[from..index]);
                self.splits.pop_front();
                self.after_split = true;
                from = index;
            }
            self.offset += c.len_utf16();
        }
        self.keep(&part[from..]);
    }

    fn keep(&mut self, mut text: &str) {
        // A trailing tool call with no further message leaves the previous
        // message as the latest one. Preserve spaces between storage parts.
        if self.after_split || self.excerpt.is_empty() {
            text = text.trim_start();
            if text.is_empty() {
                return;
            }
            self.excerpt.clear();
            self.after_split = false;
        }
        // Bound the Markdown parser's input even for a multi-MiB reply.
        let left = croffle_proto::MAX_CHAT_TEXT_BYTES.saturating_sub(self.excerpt.len());
        self.excerpt
            .push_str(&text[..text.ceil_char_boundary(left)]);
    }

    /// The start of the last message with words, as written; empty without one.
    pub fn text(&self) -> &str {
        &self.excerpt
    }
}
