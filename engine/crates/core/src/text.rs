//! What a text may hold wherever people read it.

pub mod chat_links;

/// Most bytes of document content in one `/doc` answer.
pub const PAGE: usize = 16 * 1024;
/// Most bytes of a structured answer to a tool call.
pub const MAX_TOOL_ANSWER: usize = 32 * 1024;

/// Control characters, line and paragraph separators, and characters that
/// change or hide how text around them reads (bidirectional controls,
/// zero-width and filler characters, variation selectors, tags).
pub fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

/// The longest prefix that fits the JSON string budget, excluding quotes.
pub fn cut(text: &str, budget: usize) -> &str {
    json_prefix(text, budget, escape_len)
}

/// One page for a tagged prompt block, which also escapes `<` as `\u003c`.
pub fn context_page(text: &str) -> &str {
    if text.len() <= PAGE / 6 {
        return text;
    }
    json_prefix(text, PAGE, |c| if c == '<' { 6 } else { escape_len(c) })
}

pub fn json_prefix(text: &str, budget: usize, cost: impl Fn(char) -> usize) -> &str {
    let mut used = 0;
    for (index, character) in text.char_indices() {
        used += cost(character);
        if used > budget {
            return &text[..index];
        }
    }
    text
}

/// Bytes of `character` in a JSON string.
pub fn escape_len(character: char) -> usize {
    match character {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        control if control < ' ' => 6,
        other => other.len_utf8(),
    }
}

/// `value` as one line of JSON for a tagged prompt block, which nothing in it
/// can close.
pub fn json_line(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value)
        .expect("plain data as JSON")
        .replace('<', "\\u003c")
}
