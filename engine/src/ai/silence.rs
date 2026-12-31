//! Turns that end without a reply on purpose.
//!
//! A CLI does not let a model say nothing: Claude Code answers an empty
//! response with "[Your previous response had no visible output. Please
//! continue and produce a user-visible response.]". So a model that has
//! nothing to say ends with [`MARK`] alone, and croffle takes it out before
//! anyone sees it. What is left is an empty reply, which every reader of the
//! event log already leaves out: a normal ending, unlike a failure.

/// The whole final message of a turn that is to show no reply.
pub(crate) const MARK: &str = "NO_REPLY";

/// What a channel answer or webhook event is told of it. The app's chats
/// have it in the memory skill.
pub(crate) const GUIDE: &str = " If the situation needs no answer from you, or you were asked to \
stay quiet, make your whole final message exactly NO_REPLY: croffle then posts nothing, whereas an \
empty message fails. Always answer a question or request that expects an answer, and always tell of \
a failure, of work left undone, and of what someone has to approve or decide. Never mention \
NO_REPLY or add other text to it.";

/// Marks a model may put around the word, such as those of inline code.
const AROUND: [char; 5] = ['`', '*', '"', '\'', '.'];
/// Characters of [`MARK`] that no other text starts a line with, so that they
/// are part of it even when the text stops there.
const CERTAIN: usize = "NO_".len();

/// Takes every line that is [`MARK`] alone out of text that arrives in
/// pieces, and tells whether the text since the last [`Filter::pause`] was
/// nothing else. A line that may still become the mark is held back, never
/// shown in part; all other text passes as it is.
#[derive(Default)]
pub(crate) struct Filter {
    /// The start of a line that may become the mark, and blank lines before it.
    held: String,
    /// The current line has other words, so the rest of it passes.
    passing: bool,
    /// Other words came since the last pause.
    said: bool,
    marked: bool,
}

impl Filter {
    /// Adds `piece` and returns the text that may go on.
    pub(crate) fn push(&mut self, piece: &str) -> String {
        let mut text = String::with_capacity(self.held.len() + piece.len());
        for part in piece.split_inclusive('\n') {
            let ended = part.ends_with('\n');
            if self.passing {
                text.push_str(part);
            } else {
                self.held.push_str(part);
                let line = self.held.trim();
                let word = line.trim_matches(AROUND);
                if ended && word == MARK {
                    self.held.clear();
                    self.marked = true;
                } else if !line.is_empty() && (ended || !MARK.starts_with(word)) {
                    text.push_str(&self.held);
                    self.held.clear();
                    self.said = true;
                    self.passing = true;
                }
            }
            self.passing &= !ended;
        }
        text
    }

    /// Ends the current line where the text stops: at its end, or before a
    /// step or another message. Returns what was held back, unless it is the
    /// mark. What follows is judged on its own.
    pub(crate) fn pause(&mut self) -> String {
        let (held, silent) = self.settle();
        self.marked = silent;
        self.said = false;
        held
    }

    /// Ends the text: what was held back, unless it is the mark, and whether
    /// the turn is to show no reply.
    pub(crate) fn finish(mut self) -> (String, bool) {
        self.settle()
    }

    fn settle(&mut self) -> (String, bool) {
        self.passing = false;
        let held = std::mem::take(&mut self.held);
        let line = held.trim();
        let word = line.trim_matches(AROUND);
        let held = if word.len() >= CERTAIN {
            self.marked = true;
            String::new()
        } else {
            self.said |= !line.is_empty();
            held
        };
        (held, self.marked && !self.said)
    }
}

/// The complete `text` without the mark, and whether it was nothing else.
pub(crate) fn strip(text: &str) -> (String, bool) {
    let mut filter = Filter::default();
    let mut kept = filter.push(text);
    let (rest, silent) = filter.finish();
    kept.push_str(&rest);
    (kept, silent)
}

/// The final text of a turn that is read only once it is over.
#[derive(Default)]
pub(crate) struct Answer {
    /// Whole answers before the current message.
    earlier: String,
    message: String,
}

impl Answer {
    pub(crate) fn push_str(&mut self, text: &str) {
        self.message.push_str(text);
    }

    /// Forgets what a step showed to be working notes.
    pub(crate) fn clear(&mut self) {
        self.earlier.clear();
        self.message.clear();
    }

    /// The message is complete, and another one follows.
    pub(crate) fn end(&mut self) {
        self.earlier.push_str(&strip(&self.message).0);
        self.message.clear();
    }

    /// The text without the mark, and whether there is none on purpose.
    pub(crate) fn finish(mut self) -> (String, bool) {
        let (message, silent) = strip(&self.message);
        let silent = silent && self.earlier.trim().is_empty();
        self.earlier.push_str(&message);
        (self.earlier, silent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_alone_is_silence() {
        for text in ["NO_REPLY", " \nNO_REPLY\n ", "`NO_REPLY`", "**NO_REPLY**."] {
            let (kept, silent) = strip(text);
            assert_eq!((kept.trim(), silent), ("", true), "{text:?}");
        }
    }

    #[test]
    fn other_text_is_a_reply_and_never_shows_the_mark() {
        for (text, kept) in [
            ("Done.\n\nNO_REPLY", "Done.\n"),
            (
                "NO_REPLY\nBecause it was only a thank-you.",
                "Because it was only a thank-you.",
            ),
            ("NO", "NO"),
            ("NO\n", "NO\n"),
            ("NOTE: done", "NOTE: done"),
            (
                "Write NO_REPLY to stay quiet.",
                "Write NO_REPLY to stay quiet.",
            ),
            ("* one\n* two", "* one\n* two"),
            ("```\ncode\n```", "```\ncode\n```"),
            ("", ""),
            ("\n\n", "\n\n"),
        ] {
            assert_eq!(strip(text), (kept.to_owned(), false), "{text:?}");
        }
    }

    #[test]
    fn no_piece_ever_shows_a_part_of_the_mark() {
        let mut filter = Filter::default();
        for piece in ["\n", "N", "O", "_RE", "PLY"] {
            assert_eq!(filter.push(piece), "");
        }
        assert_eq!(filter.finish(), (String::new(), true));
        // Cut short by a message of the user.
        let mut filter = Filter::default();
        assert_eq!(filter.push("NO_RE"), "");
        assert_eq!(filter.pause(), "");
        assert_eq!(filter.push("Sure"), "Sure");
        assert_eq!(filter.finish(), (String::new(), false));
    }

    #[test]
    fn silence_after_a_whole_answer_leaves_that_answer() {
        let answer = |messages: &[&str]| {
            let mut answer = Answer::default();
            for (n, message) in messages.iter().enumerate() {
                if n > 0 {
                    answer.end();
                }
                answer.push_str(message);
            }
            answer.finish()
        };
        assert_eq!(answer(&["It runs.", MARK]), ("It runs.".to_owned(), false));
        assert_eq!(answer(&[MARK, "Done."]), ("Done.".to_owned(), false));
        assert_eq!(
            answer(&["It runs.", " Done."]),
            ("It runs. Done.".to_owned(), false)
        );
        assert_eq!(answer(&[MARK, MARK]), (String::new(), true));
    }

    #[test]
    fn what_follows_the_last_step_decides() {
        let turn = |pieces: &[&str]| {
            let mut filter = Filter::default();
            for piece in pieces {
                filter.push(piece);
                filter.pause();
            }
            filter
        };
        let mut filter = turn(&["Let me look.\n\n"]);
        assert_eq!(filter.push("NO_REPLY"), "");
        assert!(filter.finish().1);
        // Nothing more came after it.
        assert!(turn(&["Let me look.", "NO_REPLY"]).finish().1);
        assert!(!turn(&["NO_REPLY", "Done."]).finish().1);
        assert!(!turn(&["Done.\nNO_REPLY"]).finish().1);
        assert!(!turn(&["Done."]).finish().1);
    }
}
