//! The last message of a completed reply. The canonical ending contains
//! everything streamed in `ai_delta`; reading the deltas too would repeat
//! it. Boundaries index that ending in UTF-16 units, even across parts.

use std::collections::VecDeque;

use futures_util::TryStreamExt as _;
use sqlx::{PgPool, Row as _};

use super::{Source, text};
use crate::Fault;

/// Event order puts all markers before the canonical ending. An outcome that
/// names its call or approval marks nothing: that one may be from before the
/// boundary. One that names neither is of a call refused before it logged
/// anything else, or follows its call in an older log. Fetch no tool
/// inputs, tool results, approval text or user messages, even for a split.
/// A sent notice is a tool call with no other event; an arriving one is none.
const REPLY: &str = "\
    SELECT kind, CASE WHEN kind IN ('ai_boundary', 'ai_steered', 'assistant_part', 'assistant') \
                      THEN text ELSE '' END AS text \
    FROM croffle.events \
    WHERE session_id = $1 AND bot_id = $2 AND cursor > $3 AND cursor <= $4 \
        AND (kind IN ('ai_boundary', 'ai_steered', 'ai_tool', 'notice_sent', \
                      'approval_requested', \
                      'ask_requested', 'assistant_images', 'assistant_part', 'assistant') \
            OR kind IN ('result', 'error') AND call_id = 0 AND approval_id = 0) \
    ORDER BY cursor";

pub(super) async fn body(pool: &PgPool, source: &Source) -> Result<String, Fault> {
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
    Ok(reply.body(source.caption.as_deref()))
}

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

    pub(crate) fn body(&self, caption: Option<&str>) -> String {
        if let Some(caption) = caption
            && self.excerpt.trim().is_empty()
        {
            return text::body(caption, "Image");
        }
        text::body(&self.excerpt, "Reply finished")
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
        assert_eq!(reply.body(None), "Ready now");
    }

    #[test]
    fn steering_and_a_trailing_tool_leave_the_last_nonempty_message() {
        let mut reply = Reply::default();
        reply.event("ai_steered", "17:3");
        reply.event("ai_boundary", "6");
        reply.event("ai_boundary", "10");
        reply.event("ai_tool", "");
        reply.event("assistant", "oldChanged\n  ");
        assert_eq!(reply.body(None), "Changed");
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
        assert_eq!(reply.body(None), "The answer.");
    }

    #[test]
    fn an_image_only_turn_shows_its_caption_or_an_image_notice() {
        let reply = Reply::default();
        assert_eq!(reply.body(Some("**A cat**")), "A cat");
        assert_eq!(reply.body(Some("")), "Image");
    }
}
