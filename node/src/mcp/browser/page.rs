//! Pages of a text too long for one answer. An offset counts bytes of the
//! whole text, so following each `[more: use offset N]` line to the last page
//! yields all of it: nothing is ever cut without such a line.

use crate::wire::MAX_TEXT as MAX_MESSAGE;

/// Most bytes of one page, its last line included.
pub(super) const MAX_PAGE: usize = 20 * 1024;
/// Room for the JSON-RPC response around the text.
const ENVELOPE: usize = 256;
/// Room for the line that names the next offset, as escaped JSON.
const MORE: usize = 64;
const PAST_END: &str = "[nothing at this offset: the text ends before it]";

/// `prefix` and the page of `text` at `offset`, which together always fit
/// into one response. `prefix` must take at most half of a response.
pub(super) fn page(prefix: &str, text: &str, offset: usize) -> String {
    let start = text.floor_char_boundary(offset);
    let rest = &text[start..];
    if rest.is_empty() && offset > 0 {
        return format!("{prefix}{PAST_END}");
    }
    let room = (MAX_MESSAGE - ENVELOPE).saturating_sub(escaped(prefix));
    if fit(rest, MAX_PAGE, room) == rest.len() {
        return format!("{prefix}{rest}");
    }
    let cut = fit(rest, MAX_PAGE - MORE, room.saturating_sub(MORE));
    // A line break far from the end would leave a page with little on it,
    // such as only the URL above one very long paragraph.
    let (end, next) = rest.as_bytes()[..=cut]
        .iter()
        .rposition(|byte| *byte == b'\n')
        .filter(|end| *end >= cut / 2)
        .map_or((cut, cut), |end| (end, end + 1));
    let next = start + next;
    format!("{prefix}{}\n[more: use offset {next}]", &rest[..end])
}

/// The length of the longest beginning of `text` that ends on a character
/// boundary and takes at most `raw` bytes, and `room` bytes as escaped JSON.
fn fit(text: &str, raw: usize, room: usize) -> usize {
    let mut used = 0;
    let end = text
        .bytes()
        .take(raw)
        .position(|byte| {
            used += cost(byte);
            used > room
        })
        .unwrap_or(raw);
    text.floor_char_boundary(end)
}

/// The bytes of `text` within a JSON string.
pub(super) fn escaped(text: &str) -> usize {
    text.bytes().map(cost).sum()
}

/// The bytes `serde_json` writes for one byte of a string.
fn cost(byte: u8) -> usize {
    match byte {
        b'"' | b'\\' | b'\n' | b'\r' | b'\t' | 0x08 | 0x0c => 2,
        0..0x20 => 6,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{MAX_MESSAGE, tool_result};
    use super::*;

    /// The text on a page and the offset of the next one.
    fn split(page: &str) -> (&str, Option<usize>) {
        page.strip_suffix(']')
            .and_then(|page| page.rsplit_once("\n[more: use offset "))
            .map_or((page, None), |(text, next)| (text, next.parse().ok()))
    }

    /// Follows every page of `text`, each of which must fit unclipped.
    fn pages(prefix: &str, text: &str) -> usize {
        let mut offset = 0;
        for count in 1.. {
            let prefix = if offset == 0 { prefix } else { "" };
            let page = page(prefix, text, offset);
            let response = tool_result(u64::MAX, &page, false, MAX_MESSAGE);
            assert!(response.len() <= MAX_MESSAGE);
            let sent: serde_json::Value = serde_json::from_str(&response).expect("json");
            assert_eq!(sent["result"]["content"][0]["text"], page.as_str());
            let page = page.strip_prefix(prefix).expect("prefix");
            assert!(page.len() <= MAX_PAGE);
            let (shown, next) = split(page);
            let Some(next) = next else {
                assert_eq!(shown, &text[offset..]);
                return count;
            };
            assert!(next > offset);
            let whole = &text[offset..next];
            assert_eq!(shown, whole.strip_suffix('\n').unwrap_or(whole));
            offset = next;
        }
        0
    }

    #[test]
    fn pages_together_hold_the_whole_text_whatever_it_needs_as_json() {
        for (text, least) in [
            ("- link \"One\" [ref=e1]\n".repeat(4_000), 4),
            ("가나다".repeat(9_000), 4),
            (format!("a{}", "🦀".repeat(9_000)), 2),
            ("\u{1}".repeat(40_000), 7),
            ("\"\\\n\t".repeat(20_000), 5),
            (format!("url: x\n\n{}", "long ".repeat(9_000)), 3),
            ("\n".repeat(50_000), 3),
            (String::new(), 1),
        ] {
            assert!(pages("", &text) >= least);
            let prefix = format!("{}\n", "\"".repeat(7_000));
            assert!(pages(&prefix, &text) >= least);
        }
    }

    #[test]
    fn a_page_is_cut_only_when_it_must_be_and_then_at_a_line() {
        let exact = "a".repeat(MAX_PAGE);
        assert_eq!(page("", &exact, 0), exact);
        let text = format!("{exact}b");
        assert!(split(&page("", &text, 0)).1.is_some());
        let lines = "0123456789\n".repeat(3_000);
        let first = page("", &lines, 0);
        let (shown, next) = split(&first);
        assert!(shown.ends_with("0123456789"));
        assert_eq!(next.map(|next| next % 11), Some(0));
        // A lone early line break is no place to cut.
        let text = format!("url: x\n\n{exact}");
        assert!(split(&page("", &text, 0)).1 > Some(MAX_PAGE / 2));
    }

    #[test]
    fn any_offset_is_answered() {
        assert_eq!(page("", "", 0), "");
        assert_eq!(page("", "가나", 1), "가나");
        assert_eq!(page("", "가나", 3), "나");
        assert_eq!(page("", "가나", 6), PAST_END);
        assert_eq!(page("", "가나", usize::MAX), PAST_END);
    }
}
