//! Keeps the passwords of direct fills out of the text the AI gets from a
//! bot's browser. Everything else on the page stays visible to it, other
//! filled values included. The site and the paired viewer can see the
//! passwords, and a screenshot shows one that the page does. This is not a
//! defense against a site that shows a password in another shape.

use std::borrow::Cow;
use std::iter::once;
use std::ops::Range;

use serde_json::Value;
use zeroize::Zeroizing;

use super::{Tab, forms::Review};

/// What the AI gets in place of a value.
const MASK: &str = "••••••";
/// Fewest characters of a masked value, and of a masked line of one. Anything
/// shorter occurs all over a page by chance.
const MIN_VALUE: usize = 4;
const MIN_LINE: usize = 8;

/// The passwords filled into any page of one bot, only in memory, until the
/// process ends. There is no limit that could unmask one: each is there
/// because the user allowed that fill, and none is held twice.
#[derive(Default)]
pub(super) struct Guard {
    held: Vec<Held>,
}

struct Held {
    value: Zeroizing<String>,
    /// Its lines that are masked on their own, without surrounding space.
    lines: Vec<Range<usize>>,
}

impl Held {
    fn needles(&self) -> impl Iterator<Item = &str> {
        let lines = self.lines.iter().map(|line| &self.value[line.clone()]);
        once(self.value.as_str()).chain(lines)
    }
}

impl Guard {
    /// Holds the passwords that `inputs` puts into the page itself.
    pub(super) fn hold(&mut self, review: &Review, inputs: &Value) {
        for (target, value) in Review::filled(inputs) {
            if review.password(target) {
                self.add(value);
            }
        }
    }

    fn add(&mut self, value: &str) {
        if value.chars().count() < MIN_VALUE || self.held.iter().any(|held| *held.value == value) {
            return;
        }
        let mut lines = Vec::new();
        let mut next = 0;
        for line in value.split_inclusive('\n') {
            let start = next + line.len() - line.trim_start().len();
            next += line.len();
            let line = line.trim();
            if line.len() < value.len() && line.chars().count() >= MIN_LINE {
                lines.push(start..start + line.len());
            }
        }
        self.held.push(Held {
            value: Zeroizing::new(value.to_owned()),
            lines,
        });
    }

    /// `text` with every held value replaced. Always before it is cut or
    /// escaped, or a part of a value would be left.
    pub(super) fn mask<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if self.held.is_empty() {
            return Cow::Borrowed(text);
        }
        let bytes = text.as_bytes();
        let mut masked = String::new();
        let (mut done, mut at) = (0, 0);
        while at < bytes.len() {
            let start = at;
            at += 1;
            let Some(length) = self.longest(&bytes[start..]) else {
                continue;
            };
            let mut end = start + length;
            // Another value may begin within this one and end after it.
            while at < end {
                if let Some(length) = self.longest(&bytes[at..]) {
                    end = end.max(at + length);
                }
                at += 1;
            }
            masked.push_str(&text[done..start]);
            masked.push_str(MASK);
            done = end;
        }
        if done == 0 {
            return Cow::Borrowed(text);
        }
        masked.push_str(&text[done..]);
        Cow::Owned(masked)
    }

    /// The titles and URLs of `tabs`.
    pub(super) fn mask_tabs(&self, tabs: &mut [Tab]) {
        for tab in tabs {
            for text in [&mut tab.title, &mut tab.url] {
                if let Cow::Owned(masked) = self.mask(text) {
                    *text = masked;
                }
            }
        }
    }

    /// The bytes of the longest form of a value that `text` begins with.
    fn longest(&self, text: &[u8]) -> Option<usize> {
        let first = *text.first()?;
        let escape = matches!(first, b'%' | b'+' | b'\\' | b'&');
        self.held
            .iter()
            .flat_map(Held::needles)
            .map(str::as_bytes)
            .filter(|value| escape || value[0] == first)
            .flat_map(|value| {
                let forms = [Form::Plain, Form::Percent, Form::Backslash, Form::Html];
                forms.into_iter().filter_map(|form| form.at(text, value))
            })
            .max()
    }
}

/// How a page or a URL writes a value. Which characters are escaped differs
/// from one encoder to the next, so each may be escaped or not.
#[derive(Clone, Copy)]
enum Form {
    Plain,
    /// In a URL or a form body, where a space may also be `+`.
    Percent,
    /// In JSON or Markdown.
    Backslash,
    Html,
}

impl Form {
    /// The bytes that `value` takes at the beginning of `text`, if it is
    /// there in this form.
    fn at(self, text: &[u8], value: &[u8]) -> Option<usize> {
        let (mut used, mut found) = (0, 0);
        while found < value.len() {
            let (text, value) = (&text[used..], &value[found..]);
            let mut buffer = [0; 4];
            let (length, count) = match self.unescape(text, &mut buffer) {
                Some((length, count)) if value.starts_with(&buffer[..count]) => (length, count),
                _ if text.first() == value.first() => (1, 1),
                _ => return None,
            };
            used += length;
            found += count;
        }
        Some(used)
    }

    /// Reads the escape that `text` begins with into `buffer`. Returns its
    /// length and that of what it stands for.
    fn unescape(self, text: &[u8], buffer: &mut [u8; 4]) -> Option<(usize, usize)> {
        let (character, length) = match (self, text) {
            (Self::Percent, [b'+', ..]) => (' ', 1),
            (Self::Percent, [b'%', digits @ ..]) => {
                // One byte, not always a whole character.
                buffer[0] = u8::try_from(number(digits.get(..2)?, 16)?).ok()?;
                return Some((3, 1));
            }
            (Self::Backslash, [b'\\', b'u', digits @ ..]) => {
                let first = u16::try_from(number(digits.get(..4)?, 16)?).ok()?;
                let second = match digits.get(4..10) {
                    Some([b'\\', b'u', digits @ ..]) => {
                        number(digits, 16).and_then(|unit| u16::try_from(unit).ok())
                    }
                    _ => None,
                };
                let character = char::decode_utf16(once(first).chain(second)).next()?.ok()?;
                (character, 6 * character.len_utf16())
            }
            (Self::Backslash, [b'\\', escaped, ..]) => {
                let character = match escaped {
                    b'n' => '\n',
                    b'r' => '\r',
                    b't' => '\t',
                    b'b' => '\u{8}',
                    b'f' => '\u{c}',
                    mark if mark.is_ascii_punctuation() => char::from(*mark),
                    _ => return None,
                };
                (character, 2)
            }
            (Self::Html, [b'&', rest @ ..]) => {
                let end = rest.iter().take(10).position(|byte| *byte == b';')?;
                let character = match &rest[..end] {
                    b"amp" => '&',
                    b"lt" => '<',
                    b"gt" => '>',
                    b"quot" => '"',
                    b"apos" => '\'',
                    [b'#', b'x' | b'X', digits @ ..] => char::from_u32(number(digits, 16)?)?,
                    [b'#', digits @ ..] => char::from_u32(number(digits, 10)?)?,
                    _ => return None,
                };
                (character, end + 2)
            }
            _ => return None,
        };
        Some((length, character.encode_utf8(buffer).len()))
    }
}

fn number(digits: &[u8], radix: u32) -> Option<u32> {
    let digits = std::str::from_utf8(digits).ok()?;
    // A sign would be accepted too.
    if !digits.starts_with(|c: char| c.is_digit(radix)) {
        return None;
    }
    u32::from_str_radix(digits, radix).ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn guard(values: &[&str]) -> Guard {
        let mut guard = Guard::default();
        for value in values {
            guard.add(value);
        }
        guard
    }

    #[test]
    fn a_value_is_masked_however_a_page_or_url_writes_it() {
        let guard = guard(&["pä \"&'<\\%/1"]);
        for text in [
            r#"pä "&'<\%/1"#,
            // encodeURIComponent, a form, the query of a URL, lower case.
            "p%C3%A4%20%22%26'%3C%5C%25%2F1",
            "p%C3%A4+%22%26%27%3C%5C%25%2F1",
            r"p%C3%A4%20%22&%27%3C\%/1",
            "p%c3%a4%20%22%26'%3c%5c%25%2f1",
            r#"pä \"&'<\\%/1"#,
            r#"p\u00e4 \"\u0026'\u003C\\%\/1"#,
            r"pä &quot;&amp;&#39;&lt;\%/1",
            r"p&#xE4; &#34;&amp;&#x27;&lt;\%/1",
        ] {
            assert_eq!(guard.mask(&format!("<{text}>")), format!("<{MASK}>"));
        }
        let emoji = super::tests::guard(&["key🦀1"]);
        assert_eq!(emoji.mask(r"key\ud83e\udd801"), MASK);
        assert_eq!(emoji.mask("key%F0%9F%A6%801"), MASK);
    }

    #[test]
    fn broken_escapes_are_only_text() {
        let guard = guard(&["%zz\\u&#;+1"]);
        assert_eq!(guard.mask("a %zz\\u&#;+1 b"), format!("a {MASK} b"));
        for text in [
            "%",
            "%z",
            "%+1",
            "%é",
            "\\",
            "\\u12",
            "\\ud83e",
            "\\uD83E\\uZ",
            "&",
            "&#;",
            "&#x110000;",
            "&#99999999;",
            "+",
            "",
        ] {
            assert!(
                matches!(guard.mask(text), Cow::Borrowed(same) if same == text),
                "{text}"
            );
        }
    }

    #[test]
    fn overlapping_values_leave_no_tail() {
        for values in [
            ["hunter22", "hunter22-more"],
            ["hunter22-more", "hunter22"],
            // One goes on where the other ends.
            ["hunter22", "22-more"],
        ] {
            let text = guard(&values).mask("a hunter22-more b").into_owned();
            assert_eq!(text, format!("a {MASK} b"));
        }
        assert_eq!(guard(&["aaaa"]).mask("baaaaaac"), format!("b{MASK}c"));
        assert_eq!(guard(&["%25a"]).mask("%2525a"), MASK);
    }

    #[test]
    fn lines_of_a_value_are_masked_on_their_own() {
        let guard = guard(&["-----BEGIN KEY-----\r\n  abcdefgh1234\r\nshort\r\n"]);
        assert_eq!(
            guard.mask("-----BEGIN KEY-----\nabcdefgh1234\nshort"),
            format!("{MASK}\n{MASK}\nshort")
        );
        assert_eq!(
            super::tests::guard(&[" padded-key "]).mask("<padded-key>"),
            format!("<{MASK}>")
        );
    }

    #[test]
    fn short_values_and_an_unmatched_text_change_nothing() {
        let guard = guard(&["123", "가나다", "hunter22"]);
        assert_eq!(guard.held.len(), 1);
        for text in ["123 가나다 hunter2", ""] {
            assert!(matches!(guard.mask(text), Cow::Borrowed(same) if same == text));
        }
        assert_eq!(super::tests::guard(&["가나다라"]).mask("가나다라"), MASK);
    }

    #[test]
    fn only_what_was_filled_into_a_password_field_is_masked() {
        let review = Review::fixture_of(&json!([
            {"target": "@fill:1", "type": "text", "role": "username"},
            {"target": "@fill:2", "type": "email"},
            {"target": "@fill:3", "type": "password"},
            {"target": "@fill:4", "type": "text", "role": "otp"},
            {"target": "@fill:5", "type": "text", "role": "password"},
            {"target": "@fill:6", "type": "password", "role": "password"}
        ]));
        let mut guard = Guard::default();
        guard.hold(
            &review,
            &json!([
                ["@fill:1", "ann-user"],
                ["@fill:2", "ann@example.com"],
                ["@fill:3", "hunter22"],
                ["@fill:4", "493817"],
                ["@fill:5", "shown-password"],
                ["@fill:6", "hunter22"],
                ["@fill:9", "unknown-field"],
                ["account", "posted-value"]
            ]),
        );
        let text = "ann-user ann@example.com hunter22 493817 shown-password unknown-field \
                    posted-value";
        assert_eq!(
            guard.mask(text),
            format!("ann-user ann@example.com {MASK} 493817 {MASK} unknown-field posted-value")
        );
        // The same one is not held twice.
        assert_eq!(guard.held.len(), 2);
    }
}
