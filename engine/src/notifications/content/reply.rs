//! The last message of a completed reply. The canonical ending contains
//! everything streamed in `ai_delta`; reading the deltas too would repeat
//! it. Boundaries index that ending in UTF-16 units, even across parts.

use std::collections::VecDeque;

use crate::db::PgPool;
use futures_util::TryStreamExt as _;
use sqlx::Row as _;

use super::{Source, text};
use crate::Fault;
use crate::notifications::Language;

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
pub(crate) use splitting;

/// Fetch no tool inputs, tool results, approval text or user messages, even
/// for a split.
const REPLY: &str = concat!(
    "SELECT e.kind, CASE WHEN e.kind IN ('ai_boundary', 'ai_steered', 'assistant_part', \
            'assistant') THEN e.text ELSE '' END AS text \
    FROM croffle.events e \
    WHERE e.session_id = $1 AND e.bot_id = $2 AND e.cursor > $3 AND e.cursor <= $4 \
        AND (e.kind IN ('assistant_part', 'assistant') OR ",
    splitting!("e"),
    ") ORDER BY e.cursor"
);

pub(super) async fn body(
    pool: &PgPool,
    source: &Source,
    language: Language,
) -> Result<String, Fault> {
    let mut rows = sqlx::query(REPLY)
        .bind(source.session_id)
        .bind(source.bot_id)
        .bind(source.turn.unwrap_or(source.cursor - 1))
        .bind(source.cursor)
        .fetch(pool);
    let mut reply = Reply::default();
    while let Some(row) = rows.try_next().await? {
        reply.event(row.try_get("kind")?, row.try_get("text")?);
    }
    Ok(reply.body(source.caption.as_deref(), language))
}

/// Finds the last message of a reply from its markers and then its canonical
/// text, both in event order.
#[derive(Default)]
pub(crate) struct Reply {
    pending: Option<usize>,
    splits: VecDeque<usize>,
    /// UTF-16 offset in the entire reply, not the retained excerpt.
    offset: usize,
    after_split: bool,
    excerpt: String,
}

impl Reply {
    pub(crate) fn event(&mut self, kind: &str, text: &str) {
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
    pub(crate) fn splits(&self) -> impl Iterator<Item = usize> {
        self.splits.iter().copied()
    }

    /// Goes on at UTF-16 unit `offset` of the entire reply, for a caller that
    /// leaves out text before its last message.
    pub(crate) fn skip_to(&mut self, offset: usize) {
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
    pub(crate) fn text(&self) -> &str {
        &self.excerpt
    }

    pub(crate) fn body(&self, caption: Option<&str>, language: Language) -> String {
        if let Some(caption) = caption
            && self.excerpt.trim().is_empty()
        {
            return text::body(caption, language.texts().image);
        }
        text::body(&self.excerpt, language.texts().reply_finished)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_parts_split_at_the_tool_in_utf16_not_at_the_end_of_a_chunk() {
        let mut reply = Reply::default();
        reply.event("ai_boundary", "4");
        reply.event("ai_tool", "");
        reply.event("assistant_part", "가\u{1f600}");
        reply.event("assistant_part", "!**Ready");
        reply.event("assistant", "** now");
        assert_eq!(reply.body(None, Language::En), "Ready now");
    }

    #[test]
    fn steering_and_a_trailing_tool_leave_the_last_nonempty_message() {
        let mut reply = Reply::default();
        reply.event("ai_steered", "17:3");
        reply.event("ai_boundary", "6");
        reply.event("ai_boundary", "10");
        reply.event("ai_tool", "");
        reply.event("assistant", "oldChanged\n  ");
        assert_eq!(reply.body(None, Language::En), "Changed");
    }

    #[test]
    fn a_split_after_a_long_preamble_still_starts_a_fresh_preview() {
        let mut reply = Reply::default();
        let size = croffle_proto::MAX_CHAT_TEXT_BYTES;
        reply.event("ai_boundary", &(size + 1).to_string());
        reply.event("ai_tool", "");
        reply.event("assistant_part", &"a".repeat(size));
        reply.event("assistant_part", ".\nThe");
        reply.event("assistant", " answer.");
        assert_eq!(reply.body(None, Language::En), "The answer.");
    }

    #[test]
    fn an_image_only_turn_shows_its_caption_or_an_image_notice() {
        let reply = Reply::default();
        assert_eq!(reply.body(Some("**A cat**"), Language::En), "A cat");
        assert_eq!(reply.body(Some(""), Language::En), "Image");
    }
}
