//! Notification text is a single line of human-readable Unicode, not HTML.

use std::sync::LazyLock;

use pulldown_cmark::{Event, Options, Parser, TagEnd};
use regex::Regex;

use crate::chat::tree::NEW_CHAT;

const TITLE: usize = 96;
const BODY: usize = 120;
const SEPARATOR: &str = " · ";

/// Preserve the answering bot and the type of alert even for a long chat
/// title. Chat titles and names are labels, not Markdown.
pub(crate) fn title(bot: &str, room: Option<&str>, label: Option<&str>) -> String {
    let suffix = label.map_or_else(String::new, |label| format!("{SEPARATOR}{label}"));
    let mut name = Line::new(TITLE - suffix.chars().count());
    name.push(bot);
    if name.text.is_empty() {
        name.push("Croffle");
    }
    name.text.push_str(&suffix);
    if let Some(room) = room {
        let mut title = Line::new(name.remaining.saturating_sub(SEPARATOR.chars().count()));
        title.push(room);
        if !title.text.is_empty() {
            title.text.push_str(SEPARATOR);
            title.text.push_str(&name.text);
            return title.text;
        }
    }
    name.text
}

/// A chat's displayed title, unless it has none of its own to show. An
/// unnamed chat may display its first message, even a typed action.
pub(crate) fn named(title: &str) -> Option<&str> {
    let action = title.starts_with('/') || (title.starts_with('@') && title.contains(" /"));
    (title != NEW_CHAT && !action).then_some(title)
}

/// Keep link labels, image alt text, inline code and code block contents,
/// not their destinations, fences, language names or formatting markers.
pub(crate) fn body(markdown: &str, fallback: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    let mut line = Line::new(BODY);
    for event in Parser::new_ext(markdown, options) {
        match event {
            Event::Text(text) | Event::Code(text) => line.push(&text),
            Event::SoftBreak
            | Event::HardBreak
            | Event::Rule
            | Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::CodeBlock
                | TagEnd::Item
                | TagEnd::TableCell,
            ) => line.space = true,
            Event::InlineHtml(tag) if tag.starts_with("<br") => line.space = true,
            _ => {}
        }
        if line.remaining == 0 {
            break;
        }
    }
    if line.text.is_empty() {
        fallback.to_owned()
    } else {
        line.text
    }
}

/// The body of a question someone may answer without opening its card: the
/// card's title too, unless the question repeats it. `None` when it cannot
/// say all of both: nothing may be cut off or taken for markup.
pub(super) fn question(card: &str, question: &str) -> Option<String> {
    let mut text = whole(card)?;
    let question = whole(question)?;
    if text == question {
        return Some(question);
    }
    text.push_str(SEPARATOR);
    text.push_str(&question);
    (text.chars().count() <= BODY).then_some(text)
}

/// The body of the plain text `source`, if it still says all of it.
fn whole(source: &str) -> Option<String> {
    let mut line = Line::new(BODY + 1);
    line.push(source);
    let body = body(source, "");
    (!body.is_empty() && line.text == body).then_some(body)
}

/// Count Unicode scalars after collapsing whitespace, including across
/// adjacent Markdown events. Never end with a space at the cutoff.
struct Line {
    text: String,
    remaining: usize,
    space: bool,
}

impl Line {
    fn new(remaining: usize) -> Self {
        Self {
            text: String::new(),
            remaining,
            space: false,
        }
    }

    fn push(&mut self, text: &str) {
        static HIDDEN: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"[\p{Cf}\p{Default_Ignorable_Code_Point}]+")
                .expect("Unicode hidden characters")
        });
        for c in HIDDEN.split(text).flat_map(str::chars) {
            if c.is_whitespace() {
                self.space = true;
            } else if !c.is_control() {
                let space = self.space && !self.text.is_empty();
                let needed = 1 + usize::from(space);
                if self.remaining < needed {
                    break;
                }
                if space {
                    self.text.push(' ');
                }
                self.space = false;
                self.text.push(c);
                self.remaining -= needed;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_readable_parts_of_markdown_survive() {
        let markdown = "# **Summary**\n\n> See [the _guide_](https://example.com) &amp; `a_b`.\n\n\
                        - [x] ~~old~~\n- ![the chart](chart.png)\n\n```rust\nlet n = 3;\n```";
        assert_eq!(
            body(markdown, ""),
            "Summary See the guide & a_b. old the chart let n = 3;"
        );
        assert_eq!(body("| A | B |\n|---|---|\n| 1 | 2 |", ""), "A B 1 2");
        assert_eq!(
            body("<script>secret()</script>", "Reply finished"),
            "Reply finished"
        );
    }

    #[test]
    fn previews_strip_hidden_characters_and_count_scalars_after_rendering() {
        assert_eq!(
            body("나\u{200b}비\t\u{202e}  &nbsp;\n\u{feff}꽃\u{7}", ""),
            "나비 꽃"
        );
        let word = "한\u{1f600}".repeat(60);
        assert_eq!(body(&format!("**{word}더**"), ""), word);
        let almost = "봄".repeat(119);
        assert_eq!(body(&format!("{almost} 여름"), ""), almost);
    }

    #[test]
    fn a_question_to_answer_without_its_card_says_all_of_both_titles() {
        let of = question;
        assert_eq!(
            of("Deploy", "Continue?").as_deref(),
            Some("Deploy · Continue?")
        );
        assert_eq!(
            of("Which  city?", "Which city?").as_deref(),
            Some("Which city?")
        );
        assert_eq!(
            of("Style", "Use snake_case\u{2764}\u{fe0f}?").as_deref(),
            Some("Style · Use snake_case\u{2764}?")
        );
        // Exactly 120 characters, and one more.
        let longest = "봄".repeat(111);
        assert_eq!(of("Deploy", &longest), Some(format!("Deploy · {longest}")));
        assert_eq!(of("Deploy", &format!("{longest}봄")), None);
        for lossy in [
            "봄".repeat(121),
            format!("{} 여름", "봄".repeat(119)),
            "Delete <b>all</b>?".to_owned(),
            "Open [the page](https://example.com)?".to_owned(),
            "<!-- hidden -->".to_owned(),
            "\u{200d}".to_owned(),
        ] {
            assert_eq!(of(&lossy, "Continue?"), None, "{lossy}");
            assert_eq!(of("Deploy", &lossy), None, "{lossy}");
            assert_eq!(of(&lossy, &lossy), None, "{lossy}");
        }
    }

    #[test]
    fn titles_identify_the_speaker_and_preserve_the_qualifier() {
        assert_eq!(title("Ada", None, None), "Ada");
        assert_eq!(title("Ada", Some("Team"), None), "Team · Ada");
        assert_eq!(title("Ada", None, Some("Scheduled")), "Ada · Scheduled");
        let long = title("\u{200b}봇", Some(&"방".repeat(90)), Some("Answer needed"));
        assert_eq!(long.chars().count(), TITLE);
        assert!(long.ends_with(" · 봇 · Answer needed"));
    }
}
