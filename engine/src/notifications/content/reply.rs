//! The last message of a completed reply. The canonical ending contains
//! everything streamed in `ai_delta`; reading the deltas too would repeat
//! it. Boundaries index that ending in UTF-16 units, even across parts.

use crate::db::PgPool;
use futures_util::TryStreamExt as _;
use sqlx::Row as _;

use super::{Source, text};
use crate::Fault;
use crate::notifications::Language;

use crate::chat::reply::{Reply, splitting};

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
    Ok(said(&reply, source.caption.as_deref(), language))
}

pub(crate) fn said(reply: &Reply, caption: Option<&str>, language: Language) -> String {
    if let Some(caption) = caption
        && reply.text().trim().is_empty()
    {
        return text::body(caption, language.texts().image);
    }
    if reply.text().len() >= croffle_proto::MAX_CHAT_TEXT_BYTES {
        text::prefix_body(reply.text(), language.texts().reply_finished)
    } else {
        text::body(reply.text(), language.texts().reply_finished)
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
        assert_eq!(said(&reply, None, Language::En), "Ready now");
    }

    #[test]
    fn steering_and_a_trailing_tool_leave_the_last_nonempty_message() {
        let mut reply = Reply::default();
        reply.event("ai_steered", "17:3");
        reply.event("ai_boundary", "6");
        reply.event("ai_boundary", "10");
        reply.event("ai_tool", "");
        reply.event("assistant", "oldChanged\n  ");
        assert_eq!(said(&reply, None, Language::En), "Changed");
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
        assert_eq!(said(&reply, None, Language::En), "The answer.");
    }

    #[test]
    fn chat_links_can_span_storage_parts_but_not_leak_a_cut_token() {
        let mut reply = Reply::default();
        reply.event("assistant_part", "**#[42:선택");
        reply.event("assistant", "한 제목]**");
        assert_eq!(said(&reply, None, Language::En), "#선택한 제목");

        // Whitespace consumes the bounded source, not the display limit.
        let size = croffle_proto::MAX_CHAT_TEXT_BYTES;
        let preamble = format!("Ready{}", " ".repeat(size - "Ready".len() - 5));
        let mut reply = Reply::default();
        reply.event("assistant_part", &preamble);
        reply.event("assistant", "#[42:제목]");
        assert_eq!(said(&reply, None, Language::En), "Ready");

        let mut reply = Reply::default();
        reply.event("assistant", "Ready #[42:unfinished");
        assert_eq!(said(&reply, None, Language::En), "Ready #[42:unfinished");
        assert_eq!(
            said(&Reply::default(), Some("#[42:%2523]"), Language::En),
            "#%23"
        );
    }

    #[test]
    fn an_image_only_turn_shows_its_caption_or_an_image_notice() {
        let reply = Reply::default();
        assert_eq!(said(&reply, Some("**A cat**"), Language::En), "A cat");
        assert_eq!(said(&reply, Some(""), Language::En), "Image");
    }
}
