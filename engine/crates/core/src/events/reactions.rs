//! Emoji validation and the shared projection of reaction deltas.

use croffle_proto::v1::PostReaction;
use unicode_segmentation::UnicodeSegmentation;

/// Most distinct active emoji reactions by one actor on one message.
pub const PER_ACTOR: usize = 8;

/// Exactly one known Unicode emoji grapheme, not text or a bare component.
///
/// The database accepts fully, minimally and unqualified emoji spellings.
/// Validation preserves the supplied spelling; it does not normalize it.
pub fn valid_emoji(emoji: &str) -> bool {
    emoji.len() <= croffle_proto::MAX_EMOJI_BYTES
        && emojis::get(emoji).is_some()
        && emoji.graphemes(true).next() == Some(emoji)
}

/// Folds one validated delta, preserving emoji and actor insertion order.
///
/// Adds and removals are idempotent. Callers authorize the actor, validate the
/// emoji and enforce active-reaction limits before storing a new delta.
pub fn apply(reactions: &mut Vec<PostReaction>, emoji: String, by: String, on: bool) {
    let Some(index) = reactions.iter().position(|known| known.emoji == emoji) else {
        if on {
            reactions.push(PostReaction {
                emoji,
                by: vec![by],
            });
        }
        return;
    };
    let known = &mut reactions[index];
    if on {
        if !known.by.contains(&by) {
            known.by.push(by);
        }
    } else {
        known.by.retain(|actor| *actor != by);
        if known.by.is_empty() {
            reactions.remove(index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_emoji_accepts_unicode_sequences_and_variants() {
        for emoji in [
            "👍",
            "👍🏽",
            "❤",
            "❤️",
            "☺",
            "☺️",
            "👩🏽‍💻",
            "👨‍👩‍👧‍👦",
            "🫱🏻‍🫲🏿",
            "🏳️‍🌈",
            "🇰🇷",
            "🇺🇳",
            "1️⃣",
            "1\u{20e3}",
            "#️⃣",
            "*️⃣",
            "©",
            "©️",
            "🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
        ] {
            assert!(valid_emoji(emoji), "rejected {emoji:?}");
        }
    }

    #[test]
    fn valid_emoji_rejects_text_components_and_broken_sequences() {
        for emoji in [
            "",
            "hello",
            "a",
            "1",
            "#",
            "*",
            " ",
            "👍 ",
            " 👍",
            "👍👍",
            "👍\n",
            "🇰",
            "🇰🇷🇺",
            "🏻",
            "🏼",
            "🏽",
            "🏾",
            "🏿",
            "🦰",
            "🦱",
            "🦲",
            "🦳",
            "\u{200d}",
            "\u{fe0f}",
            "\u{fe0e}",
            "\u{20e3}",
            "❤\u{fe0e}",
            "👍\u{fe0e}",
            "👍\u{fe0f}\u{fe0f}",
            "👍🏽🏽",
            "👩\u{200d}",
            "👩\u{200d}👍",
            "😀\u{301}",
            "a\u{fe0f}",
            "🏴\u{e0067}",
        ] {
            assert!(!valid_emoji(emoji), "accepted {emoji:?}");
        }
    }

    #[test]
    fn valid_emoji_bounds_a_single_grapheme_in_bytes() {
        let emoji = format!("👍{}", "\u{fe0f}".repeat(21));
        assert!(emoji.len() > croffle_proto::MAX_EMOJI_BYTES);
        assert_eq!(emoji.graphemes(true).count(), 1);
        assert!(!valid_emoji(&emoji));
    }

    #[test]
    fn reaction_fold_is_idempotent_and_removes_empty_buckets() {
        let mut reactions = Vec::new();
        apply(&mut reactions, "👍🏽".into(), "user".into(), true);
        apply(&mut reactions, "👍🏽".into(), "user".into(), true);
        apply(&mut reactions, "👍🏽".into(), "bot".into(), true);
        apply(&mut reactions, "❤️".into(), "bot".into(), true);
        apply(&mut reactions, "👍🏽".into(), "absent".into(), false);
        apply(&mut reactions, "🎉".into(), "user".into(), false);
        assert_eq!(
            reactions,
            vec![
                PostReaction {
                    emoji: "👍🏽".into(),
                    by: vec!["user".into(), "bot".into()],
                },
                PostReaction {
                    emoji: "❤️".into(),
                    by: vec!["bot".into()],
                },
            ]
        );

        apply(&mut reactions, "👍🏽".into(), "user".into(), false);
        apply(&mut reactions, "👍🏽".into(), "user".into(), false);
        assert_eq!(reactions[0].by, ["bot"]);
        apply(&mut reactions, "👍🏽".into(), "bot".into(), false);
        assert_eq!(
            reactions,
            vec![PostReaction {
                emoji: "❤️".into(),
                by: vec!["bot".into()],
            }]
        );
    }
}
