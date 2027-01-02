//! The stored chat-link grammar and its display-only title projection.
//! Labels are snapshots, never lookup keys or authority. Decode only the
//! original stored source: a decoded label can itself resemble a chat link.

use std::{borrow::Cow, ops::Range};

const MAX_LABEL: usize = 120;
/// Most Unicode scalar values in a valid stored token, including escapes.
pub const MAX_TOKEN_CHARS: usize = 2 + 19 + 1 + MAX_LABEL * 3 + 1;

struct Token {
    length: usize,
    id: i64,
    label: Range<usize>,
}

enum Candidate {
    Complete(Token),
    // Exactly a prefix of some valid token, not merely an unclosed candidate.
    Incomplete,
    Invalid,
}

fn escape(first: char, second: char) -> Option<char> {
    match (first, second) {
        ('2', '5') => Some('%'),
        ('5', 'B') => Some('['),
        ('5', 'D') => Some(']'),
        ('4', '0') => Some('@'),
        ('2', '3') => Some('#'),
        _ => None,
    }
}

fn candidate(text: &str) -> Candidate {
    let Some(rest) = text.strip_prefix("#[") else {
        return if text == "#" {
            Candidate::Incomplete
        } else {
            Candidate::Invalid
        };
    };
    let Some(first) = rest.as_bytes().first() else {
        return Candidate::Incomplete;
    };
    if !matches!(*first, b'1'..=b'9') {
        return Candidate::Invalid;
    }
    let mut id = 0i64;
    let mut digits = 0;
    for byte in rest.bytes().take_while(u8::is_ascii_digit) {
        let Some(next) = id
            .checked_mul(10)
            .and_then(|id| id.checked_add(i64::from(byte - b'0')))
        else {
            return Candidate::Invalid;
        };
        id = next;
        digits += 1;
    }
    let Some(next) = rest.as_bytes().get(digits) else {
        return Candidate::Incomplete;
    };
    if *next != b':' {
        return Candidate::Invalid;
    }
    let label_start = 2 + digits + 1;
    let mut chars = text[label_start..].char_indices();
    let mut count = 0;
    let mut nonblank = false;
    while let Some((at, c)) = chars.next() {
        if c == ']' {
            return if nonblank {
                Candidate::Complete(Token {
                    length: label_start + at + 1,
                    id,
                    label: label_start..label_start + at,
                })
            } else {
                Candidate::Invalid
            };
        }
        count += 1;
        if count > MAX_LABEL || c.is_control() || matches!(c, '[' | '@' | '#') {
            return Candidate::Invalid;
        }
        if c == '%' {
            let Some((_, first)) = chars.next() else {
                return Candidate::Incomplete;
            };
            if !matches!(first, '2' | '4' | '5') {
                return Candidate::Invalid;
            }
            let Some((_, second)) = chars.next() else {
                return Candidate::Incomplete;
            };
            if escape(first, second).is_none() {
                return Candidate::Invalid;
            }
            nonblank = true;
        } else {
            nonblank |= !c.is_whitespace();
        }
    }
    if count < MAX_LABEL || nonblank {
        Candidate::Incomplete
    } else {
        Candidate::Invalid
    }
}

/// Valid stored token byte spans and IDs, in textual order, without a lookup.
/// Invalid candidates do not hide a later valid token inside their text.
pub fn tokens(text: &str) -> impl Iterator<Item = (Range<usize>, i64)> + '_ {
    let mut offset = 0;
    std::iter::from_fn(move || {
        while let Some(found) = text[offset..].find('#') {
            let start = offset + found;
            offset = start + 1;
            if let Candidate::Complete(token) = candidate(&text[start..]) {
                offset = start + token.length;
                return Some((start..offset, token.id));
            }
        }
        None
    })
}

/// Replace valid stored links with `#` and their once-decoded selected label.
/// Other text stays literal; the no-link path borrows the original text.
/// Apply to the whole stored source before taking a display excerpt.
pub fn titles(text: &str) -> Cow<'_, str> {
    display(text, false)
}

/// Like [`titles`], but drop a trailing prefix of a potentially valid token.
/// Use when the source itself may already have been clipped. Clearly invalid
/// candidates remain literal, including invalid IDs, escapes and controls.
pub fn prefix(text: &str) -> Cow<'_, str> {
    display(text, true)
}

fn display(text: &str, clipped: bool) -> Cow<'_, str> {
    let mut output: Option<String> = None;
    let mut copied = 0;
    let mut offset = 0;
    while let Some(found) = text[offset..].find('#') {
        let start = offset + found;
        offset = start + 1;
        match candidate(&text[start..]) {
            Candidate::Complete(token) => {
                let output = output.get_or_insert_with(|| String::with_capacity(text.len()));
                output.push_str(&text[copied..start]);
                output.push('#');
                let mut label = text[start + token.label.start..start + token.label.end].chars();
                while let Some(c) = label.next() {
                    output.push(if c == '%' {
                        escape(
                            label.next().expect("validated escape"),
                            label.next().expect("validated escape"),
                        )
                        .expect("validated escape")
                    } else {
                        c
                    });
                }
                offset = start + token.length;
                copied = offset;
            }
            Candidate::Incomplete if clipped => {
                return match output {
                    Some(mut output) => {
                        output.push_str(&text[copied..start]);
                        Cow::Owned(output)
                    }
                    None => Cow::Borrowed(&text[..start]),
                };
            }
            Candidate::Incomplete | Candidate::Invalid => {}
        }
    }
    match output {
        Some(mut output) => {
            output.push_str(&text[copied..]);
            Cow::Owned(output)
        }
        None => Cow::Borrowed(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_labels_and_byte_spans_preserve_surrounding_text() {
        let text = "앞#[42:선택한 제목]뒤 #[7:100%25 %5B예%5D %40Atlas %23] 끝";
        assert_eq!(titles(text), "앞#선택한 제목뒤 #100% [예] @Atlas # 끝");
        assert_eq!(prefix(text), titles(text));
        let found: Vec<_> = tokens(text).collect();
        assert_eq!(found.len(), 2);
        assert_eq!(&text[found[0].0.clone()], "#[42:선택한 제목]");
        assert_eq!(
            &text[found[1].0.clone()],
            "#[7:100%25 %5B예%5D %40Atlas %23]"
        );
        assert_eq!((found[0].1, found[1].1), (42, 7));
        assert_eq!(titles("#[1:😀e\u{301}]"), "#😀e\u{301}");
    }

    #[test]
    fn escapes_are_decoded_once_without_reparsing_the_result() {
        let text = "#[1:%23%5B2:inner%5D %2523 %255B %2540] #[2:second]";
        assert_eq!(titles(text), "##[2:inner] %23 %5B %40 #second");
        assert_eq!(prefix(text), "##[2:inner] %23 %5B %40 #second");
        assert_eq!(tokens(text).map(|(_, id)| id).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn ids_and_decoded_scalar_limits_match_the_stored_grammar() {
        assert_eq!(titles("#[9223372036854775807:끝]"), "#끝");
        for unit in ["한", "😀", "%5B"] {
            let label = unit.repeat(MAX_LABEL);
            assert_eq!(tokens(&format!("#[1:{label}]")).count(), 1);
            assert_eq!(tokens(&format!("#[1:{label}{unit}]")).count(), 0);
        }
        let longest = format!("#[{}:{}]", i64::MAX, "%25".repeat(MAX_LABEL));
        assert_eq!(longest.chars().count(), MAX_TOKEN_CHARS);
        assert_eq!(titles(&longest), format!("#{}", "%".repeat(MAX_LABEL)));
    }

    #[test]
    fn literals_invalid_candidates_and_controls_are_borrowed_unchanged() {
        for text in [
            "ordinary 한글 😀 %23",
            "#42",
            "# heading",
            "@#42",
            "[42:제목]",
            "#[0:제목]",
            "#[-1:제목]",
            "#[+1:제목]",
            "#[01:제목]",
            "#[9223372036854775808:제목]",
            "#[999999999999999999999:제목]",
            "#[1:]",
            "#[1: 　]",
            "#[1:line\nbreak]",
            "#[1:a\u{7f}b]",
            "#[1:@Atlas]",
            "#[1:#42]",
            "#[1:[nested]",
            "#[1:%5b]",
            "#[1:%5d]",
            "#[1:%41]",
            "#[1:%]",
            "#[1:%2]",
        ] {
            assert!(tokens(text).next().is_none(), "{text:?}");
            assert!(
                matches!(titles(text), Cow::Borrowed(value) if value == text),
                "{text:?}"
            );
            assert!(
                matches!(prefix(text), Cow::Borrowed(value) if value == text),
                "{text:?}"
            );
        }
        assert_eq!(
            titles("#[1:bad #[2:good] trailing]"),
            "#[1:bad #good trailing]"
        );
        assert!(matches!(titles("#[1:no end"), Cow::Borrowed("#[1:no end")));
    }

    #[test]
    fn clipped_valid_tokens_are_removed_at_every_scalar_boundary() {
        for token in [
            "#[1:a]".to_owned(),
            "#[9223372036854775807:한😀%25%5B%5D%40%23]".to_owned(),
            format!("#[1:{}]", "%25".repeat(MAX_LABEL)),
            format!("#[1:{}x]", " ".repeat(MAX_LABEL - 1)),
        ] {
            for (end, _) in token.char_indices().skip(1) {
                let clipped = format!("앞 literal {}", &token[..end]);
                assert_eq!(prefix(&clipped), "앞 literal ", "{clipped:?}");
                assert_eq!(titles(&clipped), clipped, "{clipped:?}");
                let clipped = format!("#[2:ready] 뒤 {}", &token[..end]);
                assert_eq!(prefix(&clipped), "#ready 뒤 ", "{clipped:?}");
            }
            assert_eq!(prefix(&token), titles(&token));
        }
    }

    #[test]
    fn clipped_malformed_literals_are_not_swallowed() {
        for suffix in [
            "#x",
            "#[0",
            "#[01",
            "#[-",
            "#[+",
            "#[1x",
            "#[1 ",
            "#[9223372036854775808",
            "#[1:%0",
            "#[1:%2f",
            "#[1:%4B",
            "#[1:%5b",
            "#[1:%Q",
            "#[1:bad@",
            "#[1:bad[",
            "#[1:\n",
        ] {
            let text = format!("before {suffix}");
            assert_eq!(prefix(&text), text, "{text:?}");
        }
        for suffix in [
            " ".repeat(MAX_LABEL),
            "x".repeat(MAX_LABEL + 1),
            format!("{}%", "x".repeat(MAX_LABEL)),
        ] {
            let text = format!("before #[1:{suffix}");
            assert_eq!(prefix(&text), text, "{text:?}");
        }
        assert_eq!(prefix("before #[1:bad@ #[2:%5"), "before #[1:bad@ ");
        assert_eq!(
            prefix("before #[1:good] after #[2:%"),
            "before #good after "
        );
    }
}
