//! What the model gets of a result that does not fit its [`budget`]
//! (ADR 0315).
//!
//! An answer is measured as the CLI receives it: all of its compact JSON,
//! notes included. A value that does not fit is shown as its start:
//!
//! - of every array the leading records that fit, each whole; an array
//!   inside a record is part of that record;
//! - of every text the start, cut between two characters;
//! - all else of the objects around them.
//!
//! Each of those parts gets the same room, and what a small one leaves goes
//! to the larger ones. Where that shows no record at all, or the objects
//! alone are too large, it is the start of the JSON as text instead.
//!
//! `abridged`, which sorts before the value, says what was kept and how to
//! get at the rest. Everything in it that comes from the result is bounded,
//! so that it fits in [`MIN_BUDGET`] whatever a server answers.

use std::io;
use std::sync::LazyLock;

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::query::plain;
use crate::ai::tools::MAX_DOC_ANSWER;
use crate::text::{escape_len, json_prefix};

/// Characters of one answer to `call` or `query`: a number, where 0 leaves
/// only the limit of [`MAX_DOC_ANSWER`] bytes. Read once per process.
const BUDGET_VAR: &str = "CROFFLE_MCP_RESULT_BUDGET";
/// The budget unless the operator sets another.
const DEFAULT_BUDGET: usize = 8000;
/// The smallest budget, with room for the notes.
const MIN_BUDGET: usize = 3000;

/// Most arrays or texts listed one by one in a note.
const MAX_LISTED: usize = 6;
/// Most characters of a path in a note.
const MAX_PATH: usize = 60;
/// Most keys named of one object, and characters of each.
const MAX_KEYS: usize = 10;
const MAX_KEY: usize = 32;
/// Most characters of a shape, and of an example query.
const MAX_SHAPE: usize = 300;
const MAX_EXAMPLE: usize = 120;
/// Most objects an array may be inside of to be described.
const MAX_LEVELS: usize = 4;

const HELD: &str = "Cut to fit: value is only the start. The whole result is held for an hour \
under the handle result: get more of it with op query, never by calling the tool again.";
const LOST: &str = "Cut to fit: value is only the start, and the result was too large to hold. \
Only if the tool just reads, call it again for less.";
const NARROW: &str = "Cut to fit: value is only the start of what the query selects. Ask for \
fewer fields, a slice such as [0:20], or a filter.";
const READ_ON: &str = " It is a text: op query with from set to next reads on.";
const RAW: &str = " value_text is the start of its JSON, cut anywhere.";

/// Characters of one answer, at most [`MAX_DOC_ANSWER`].
pub(super) fn budget() -> usize {
    static BUDGET: LazyLock<usize> =
        LazyLock::new(|| configured(std::env::var(BUDGET_VAR).ok().as_deref()));
    *BUDGET
}

fn configured(value: Option<&str>) -> usize {
    match value.map(|value| value.trim().parse()) {
        // As an answer has no more characters than bytes, only those count.
        Some(Ok(0)) => MAX_DOC_ANSWER,
        Some(Ok(budget)) => usize::clamp(budget, MIN_BUDGET, MAX_DOC_ANSWER),
        Some(Err(_)) | None => DEFAULT_BUDGET,
    }
}

/// Counts what is written to it and fails over a limit.
struct Counter {
    chars: usize,
    bytes: usize,
    max_chars: usize,
    max_bytes: usize,
}

impl io::Write for Counter {
    fn write(&mut self, text: &[u8]) -> io::Result<usize> {
        self.bytes += text.len();
        // The bytes that start a UTF-8 character.
        self.chars += text.iter().filter(|&&byte| byte & 0xc0 != 0x80).count();
        if self.bytes > self.max_bytes || self.chars > self.max_chars {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        Ok(text.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The characters of `value` as compact JSON, unless it is over a limit.
pub(super) fn measured(
    value: &impl Serialize,
    max_chars: usize,
    max_bytes: usize,
) -> Option<usize> {
    let mut counter = Counter {
        chars: 0,
        bytes: 0,
        max_chars,
        max_bytes,
    };
    serde_json::to_writer(&mut counter, value).ok()?;
    Some(counter.chars)
}

/// Whether `answer` is within `budget`.
pub(super) fn fits(answer: &Value, budget: usize) -> bool {
    measured(answer, budget, MAX_DOC_ANSWER).is_some()
}

/// What a value that is cut answers.
pub(super) enum Answers<'a> {
    Call {
        /// The handle its whole is held as, if it is.
        result: Option<&'a str>,
        /// Whether it is an object of several content blocks.
        parts: bool,
        is_error: bool,
    },
    Query {
        result: &'a str,
        /// How many characters of the selected text come before it.
        from: usize,
    },
}

/// The start of `value`, whose compact JSON is `whole`, as an answer within
/// `budget`.
pub(super) fn cut(value: &Value, whole: &str, answers: &Answers<'_>, budget: usize) -> Value {
    let several = matches!(answers, Answers::Call { parts: true, .. });
    let about = about(value, whole, several, answers);
    let shrunk = |parts: bool| {
        widest(budget, |room| {
            let mut shrink = Shrink {
                room,
                left: budget,
                parts,
                path: Vec::new(),
                cuts: Vec::new(),
            };
            let start = shrink.value(value)?;
            let shows = shrink.cuts.iter().any(|cut| cut.kept > 0);
            let answer = frame(&about, &shrink.cuts, ("value", start), answers);
            fits(&answer, budget).then_some((answer, shows))
        })
        .filter(|(_, shows)| *shows)
        .map(|(answer, _)| answer)
    };
    // Many small blocks are records of their list.
    shrunk(several)
        .or_else(|| several.then(|| shrunk(false)).flatten())
        .unwrap_or_else(|| {
            let start = |room| {
                let text = json_prefix(whole, room, cost);
                frame(&about, &[], ("value_text", text.into()), answers)
            };
            widest(budget, |room| {
                Some(start(room)).filter(|answer| fits(answer, budget))
            })
            .unwrap_or_else(|| start(0))
        })
}

/// What `build` makes with the most room, up to `most`, that it still makes
/// anything with; `None` when it makes nothing without any.
fn widest<T>(most: usize, build: impl Fn(usize) -> Option<T>) -> Option<T> {
    let mut best = build(0)?;
    let (mut low, mut high) = (0, most);
    while low < high {
        let room = low + (high - low).div_ceil(2);
        match build(room) {
            Some(built) => {
                best = built;
                low = room;
            }
            None => high = room - 1,
        }
    }
    Some(best)
}

/// The notes that do not depend on where `value` is cut.
fn about(value: &Value, whole: &str, parts: bool, answers: &Answers<'_>) -> Map<String, Value> {
    let mut about = Map::new();
    let mut add = |name: &str, value: Value| about.insert(name.to_owned(), value);
    let (result, before) = match answers {
        Answers::Call { result, .. } => (*result, 0),
        Answers::Query { result, from } => (Some(*result), *from),
    };
    let chars = match value {
        Value::String(text) => before + text.chars().count(),
        _ => whole.chars().count(),
    };
    add("chars", chars.into());
    add("shape", shape(value, parts).into());
    if let Some(result) = result {
        add("result", result.into());
        if let Answers::Call { .. } = answers
            && let Some(example) = example(value, parts)
        {
            add("example", example.into());
        }
    }
    about
}

/// The answer that shows `start` of a value cut at `cuts`.
fn frame(
    about: &Map<String, Value>,
    cuts: &[Cut],
    (name, start): (&str, Value),
    answers: &Answers<'_>,
) -> Value {
    let mut about = about.clone();
    let mut note = match answers {
        Answers::Call { result: None, .. } => LOST,
        Answers::Call { .. } => HELD,
        Answers::Query { .. } => NARROW,
    }
    .to_owned();
    match (&start, cuts) {
        _ if name == "value_text" => note.push_str(RAW),
        (Value::String(_), [cut]) => {
            let from = match answers {
                Answers::Call { .. } => 0,
                Answers::Query { from, .. } => *from,
            };
            about.insert("from".to_owned(), from.into());
            if about.contains_key("result") {
                about.insert("next".to_owned(), (from + cut.kept).into());
                note.push_str(READ_ON);
            }
        }
        _ => {
            let kept: Vec<Value> = cuts
                .iter()
                .take(MAX_LISTED)
                .map(|cut| {
                    let kept = if cut.text { "chars" } else { "kept" };
                    json!({ "at": shortened(&cut.at, MAX_PATH), kept: cut.kept, "of": cut.of })
                })
                .collect();
            about.insert("kept".to_owned(), kept.into());
            if cuts.len() > MAX_LISTED {
                about.insert("more_cut".to_owned(), (cuts.len() - MAX_LISTED).into());
            }
        }
    }
    about.insert("note".to_owned(), note.into());
    let mut answer = Map::new();
    answer.insert("abridged".to_owned(), about.into());
    if let Answers::Call { is_error, .. } = answers {
        answer.insert("isError".to_owned(), (*is_error).into());
    }
    answer.insert("truncated".to_owned(), true.into());
    answer.insert(name.to_owned(), start);
    answer.into()
}

/// Characters of `character` in a JSON string.
fn cost(character: char) -> usize {
    if character.is_ascii() {
        escape_len(character)
    } else {
        1
    }
}

/// An array or text of which only the start is shown.
struct Cut {
    /// The query that selects it.
    at: String,
    /// Records or characters kept.
    kept: usize,
    of: usize,
    text: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step<'a> {
    Field(&'a str),
    Index(usize),
}

/// The query that selects what is at `path`.
fn at(path: &[Step<'_>]) -> String {
    let mut query = String::new();
    for step in path {
        match step {
            Step::Field(name) => {
                if !query.is_empty() {
                    query.push('.');
                }
                query.push_str(&identifier(name));
            }
            Step::Index(index) => query.push_str(&format!("[{index}]")),
        }
    }
    if query.is_empty() {
        query.push('@');
    }
    query
}

/// `name` as a query writes it.
fn identifier(name: &str) -> String {
    if plain(name) {
        name.to_owned()
    } else {
        Value::from(name).to_string()
    }
}

/// `text`, or its first `max` characters and a mark.
fn shortened(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// Whether `path` is the list of content blocks of a result.
fn blocks(parts: bool, path: &[Step<'_>]) -> bool {
    parts && path == [Step::Field("content")]
}

/// Copies the start of a value.
struct Shrink<'a> {
    /// Characters each array or text may keep.
    room: usize,
    /// Characters all of it may still take.
    left: usize,
    /// Whether the value is an object of content blocks, each cut by itself.
    parts: bool,
    path: Vec<Step<'a>>,
    cuts: Vec<Cut>,
}

impl<'a> Shrink<'a> {
    fn spend(&mut self, chars: usize) -> Option<()> {
        self.left = self.left.checked_sub(chars)?;
        Some(())
    }

    fn inside(&mut self, step: Step<'a>, value: &'a Value) -> Option<Value> {
        self.path.push(step);
        let start = self.value(value)?;
        self.path.pop();
        Some(start)
    }

    fn cut(&mut self, kept: usize, of: usize, text: bool) {
        self.cuts.push(Cut {
            at: at(&self.path),
            kept,
            of,
            text,
        });
    }

    /// The start of `value`; `None` once there is more than fits.
    fn value(&mut self, value: &'a Value) -> Option<Value> {
        match value {
            Value::String(text) => {
                let start = json_prefix(text, self.room, cost);
                self.spend(start.chars().map(cost).sum())?;
                if start.len() < text.len() {
                    self.cut(start.chars().count(), text.chars().count(), true);
                }
                Some(start.into())
            }
            Value::Array(items) if blocks(self.parts, &self.path) => items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.spend(1)?;
                    self.inside(Step::Index(index), item)
                })
                .collect(),
            Value::Array(items) => {
                let mut room = self.room;
                let mut kept = 0;
                for item in items {
                    let Some(rest) = measured(item, room, MAX_DOC_ANSWER)
                        .and_then(|chars| room.checked_sub(chars + 1))
                    else {
                        break;
                    };
                    room = rest;
                    kept += 1;
                }
                self.spend(self.room - room)?;
                if kept < items.len() {
                    self.cut(kept, items.len(), false);
                }
                Some(items[..kept].to_vec().into())
            }
            Value::Object(fields) => fields
                .iter()
                .map(|(name, value)| {
                    self.spend(name.chars().count() + 4)?;
                    Some((name.clone(), self.inside(Step::Field(name), value)?))
                })
                .collect::<Option<Map<_, _>>>()
                .map(Value::Object),
            Value::Null | Value::Bool(_) | Value::Number(_) => {
                self.spend(1)?;
                Some(value.clone())
            }
        }
    }
}

/// The first arrays of `value` with their paths, not looking inside of them.
fn arrays<'a>(
    value: &'a Value,
    parts: bool,
    path: &mut Vec<Step<'a>>,
    found: &mut Vec<(String, &'a [Value])>,
) {
    if found.len() == MAX_LISTED || path.len() > MAX_LEVELS {
        return;
    }
    let each_block = blocks(parts, path);
    let here = at(path);
    let mut inside = |step, value| {
        path.push(step);
        arrays(value, parts, path, found);
        path.pop();
    };
    match value {
        Value::Array(items) if each_block => {
            for (index, item) in items.iter().enumerate() {
                inside(Step::Index(index), item);
            }
        }
        Value::Array(items) => found.push((here, items)),
        Value::Object(fields) => {
            for (name, value) in fields {
                inside(Step::Field(name), value);
            }
        }
        _ => {}
    }
}

/// The keys of `fields`, as many as a note names.
fn keys(fields: &Map<String, Value>) -> String {
    let mut names: Vec<String> = fields
        .keys()
        .take(MAX_KEYS)
        .map(|name| shortened(name, MAX_KEY))
        .collect();
    if fields.len() > MAX_KEYS {
        names.push("…".to_owned());
    }
    format!("{{{}}}", names.join(", "))
}

/// The first of `items` that is an object.
fn record(items: &[Value]) -> Option<&Map<String, Value>> {
    items.iter().find_map(Value::as_object)
}

fn array(items: &[Value]) -> String {
    let keys = record(items).map(|fields| format!(" {}", keys(fields)));
    format!("array of {}{}", items.len(), keys.unwrap_or_default())
}

/// What a query can expect of `value`: its keys, and the size and keys of
/// its arrays.
pub(super) fn shape(value: &Value, parts: bool) -> String {
    let shape = match value {
        Value::Object(fields) => {
            let mut shape = format!("object {}", keys(fields));
            let mut found = Vec::new();
            arrays(value, parts, &mut Vec::new(), &mut found);
            if let Some(Value::Array(items)) = fields.get("content").filter(|_| parts) {
                shape.push_str(&format!("; content: {} parts", items.len()));
            }
            for (path, items) in found {
                shape.push_str(&format!(
                    "; {}: {}",
                    shortened(&path, MAX_PATH),
                    array(items)
                ));
            }
            shape
        }
        Value::Array(items) => array(items),
        Value::String(text) => format!("text of {} characters", text.chars().count()),
        Value::Number(_) => "number".to_owned(),
        Value::Bool(_) => "boolean".to_owned(),
        Value::Null => "null".to_owned(),
    };
    shortened(&shape, MAX_SHAPE)
}

/// A query that selects something of `value`; `None` for a text, which is
/// read on by position.
pub(super) fn example(value: &Value, parts: bool) -> Option<String> {
    if value.is_string() {
        return None;
    }
    let mut found = Vec::new();
    arrays(value, parts, &mut Vec::new(), &mut found);
    let first = found.into_iter().find(|(_, items)| !items.is_empty());
    let query = first.map(|(path, items)| {
        let path = if path == "@" { "" } else { &path };
        let fields: Vec<String> = record(items)
            .into_iter()
            .flatten()
            .filter(|(_, value)| !value.is_array() && !value.is_object() && !value.is_null())
            .take(2)
            .map(|(name, _)| identifier(name))
            .map(|name| format!("{name}: {name}"))
            .collect();
        if fields.is_empty() {
            format!("{path}[0:20]")
        } else {
            format!("{path}[0:20].{{{}}}", fields.join(", "))
        }
    });
    let query = query.filter(|query| query.chars().count() <= MAX_EXAMPLE);
    Some(query.unwrap_or_else(|| {
        if value.is_object() {
            "keys(@)".to_owned()
        } else {
            "[0:20]".to_owned()
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::super::query::Query;
    use super::*;

    fn call(value: &Value, parts: bool, budget: usize) -> Value {
        let answers = Answers::Call {
            result: Some("r1-0000"),
            parts,
            is_error: false,
        };
        let answer = cut(value, &value.to_string(), &answers, budget);
        assert!(fits(&answer, budget), "{answer}");
        answer
    }

    fn chars(value: &Value) -> usize {
        value.to_string().chars().count()
    }

    #[test]
    fn the_operator_sets_the_budget_and_mistakes_change_nothing() {
        for (value, budget) in [
            (None, 8000),
            (Some("8001"), 8001),
            (Some(" 20000 "), 20000),
            (Some("0"), MAX_DOC_ANSWER),
            (Some("1"), MIN_BUDGET),
            (Some("99999999"), MAX_DOC_ANSWER),
            (Some(""), 8000),
            (Some("-1"), 8000),
            (Some("8k"), 8000),
        ] {
            assert_eq!(configured(value), budget, "{value:?}");
        }
    }

    #[test]
    fn an_array_keeps_whole_leading_records() {
        let record = |id: usize| json!({ "id": id, "name": "가나\"다", "tags": ["x", "y"] });
        let records: Value = (0..1000).map(record).collect();
        let answer = call(&records, false, 8000);
        let kept = answer["value"].as_array().expect("records");
        assert_eq!(kept[..], records.as_array().expect("records")[..kept.len()]);
        let about = &answer["abridged"];
        let counted = json!([{ "at": "@", "kept": kept.len(), "of": 1000 }]);
        assert_eq!(about["kept"], counted);
        assert_eq!(about["chars"], chars(&records));
        assert_eq!(about["shape"], "array of 1000 {id, name, tags}");
        assert_eq!(about["example"], "[0:20].{id: id, name: name}");
        assert_eq!(about["result"], "r1-0000");
        assert_eq!(answer["truncated"], true);
        // Not one more would have fitted.
        assert!(chars(&answer) + chars(&record(kept.len())) + 1 > 8000);
        // The notes come before what they are about.
        assert!(answer.to_string().starts_with(r#"{"abridged":{"#));
    }

    #[test]
    fn small_arrays_leave_their_room_to_large_ones() {
        let value = json!({
            "total": 3,
            "data": {
                "few": [1, 2, 3],
                "many": (0..9000).collect::<Vec<_>>(),
                "more items": (0..9000).collect::<Vec<_>>(),
            },
            "body": "b".repeat(9000),
        });
        let answer = call(&value, false, 8000);
        assert_eq!(answer["value"]["total"], 3);
        assert_eq!(answer["value"]["data"]["few"], json!([1, 2, 3]));
        let kept = answer["abridged"]["kept"].as_array().expect("cuts");
        let at: Vec<&str> = kept.iter().filter_map(|cut| cut["at"].as_str()).collect();
        assert_eq!(at, ["body", "data.many", "data.\"more items\""]);
        assert!(kept[0]["chars"].as_u64().expect("characters") > 2000);
        assert_eq!(kept[1]["kept"], kept[2]["kept"]);
        assert!(chars(&answer) > 7900);
    }

    #[test]
    fn text_is_cut_between_characters() {
        // Three bytes and one character each, some escaped in JSON.
        let text = "가\n😀".repeat(5000);
        for budget in [3000, 3001, 3002, 3003, 8000, MAX_DOC_ANSWER] {
            let answer = call(&Value::from(text.as_str()), false, budget);
            let start = answer["value"].as_str().expect("text");
            assert!(text.starts_with(start) && !start.is_empty());
            let about = &answer["abridged"];
            assert_eq!(about["next"], start.chars().count());
            assert_eq!(about["chars"], 15000);
            assert_eq!(about["shape"], "text of 15000 characters");
            assert!(about.get("example").is_none());
        }
    }

    #[test]
    fn every_content_block_is_cut_by_itself() {
        let value = json!({
            "content": [
                (0..5000).collect::<Vec<_>>(),
                { "type": "image", "omitted": true },
                "t".repeat(9000),
            ],
            "structuredContent": { "n": 1 },
        });
        let answer = call(&value, true, 8000);
        let content = answer["value"]["content"].as_array().expect("blocks");
        assert!(content[0].as_array().expect("records").len() > 500);
        assert_eq!(content[1], value["content"][1]);
        assert!(content[2].as_str().expect("text").len() > 2000);
        assert_eq!(answer["value"]["structuredContent"]["n"], 1);
        assert_eq!(answer["abridged"]["kept"][1]["at"], "content[2]");
        assert_eq!(answer["abridged"]["example"], "content[0][0:20]");

        // Too many to show a part of each.
        let value = json!({ "content": vec!["a short block"; 2000] });
        let answer = call(&value, true, 8000);
        assert_eq!(answer["abridged"]["kept"][0]["at"], "content");
        assert_eq!(answer["abridged"]["kept"][0]["of"], 2000);
    }

    #[test]
    fn without_a_whole_record_the_json_itself_is_cut() {
        let wide: Map<String, Value> = (0..5000)
            .map(|index| (format!("key-{index}"), index.into()))
            .collect();
        let huge = json!([{ "id": 7, "body": "b".repeat(9000) }]);
        for value in [huge, wide.into()] {
            let answer = call(&value, false, 8000);
            let start = answer["value_text"].as_str().expect("JSON text");
            assert!(value.to_string().starts_with(start) && start.len() > 5000);
            assert!(answer.get("value").is_none());
            assert_eq!(answer["abridged"]["chars"], chars(&value));
        }
    }

    #[test]
    fn notes_stay_bounded_and_examples_valid_whatever_the_keys() {
        let odd = |index: usize| format!("\"\\{index}{}", "\"\n\\".repeat(500));
        let records = |_| {
            let record: Map<String, Value> = (0..20).map(|n| (odd(n), n.into())).collect();
            Value::from(vec![Value::from(record); 20])
        };
        let odd_keys: Map<String, Value> = (0..20).map(|n| (odd(n), records(n))).collect();
        let short: Map<String, Value> = (0..20)
            .map(|n| (format!("k {n}"), json!([{ "a-b": 1, "n": null, "c": [2] }])))
            .collect();
        for value in [
            Value::from(odd_keys.clone()),
            json!({ "content": [odd_keys, "x".repeat(4000)], "structuredContent": short }),
            Value::from(vec![Value::from(short.clone()); 90]),
            json!({ "deep": { "a": { "b": { "c": { "d": { "e": [1] } } } } }, "t": "x".repeat(9000) }),
        ] {
            let parts = value.get("content").is_some();
            let answer = call(&value, parts, MIN_BUDGET);
            let example = answer["abridged"]["example"].as_str().expect("example");
            let query = Query::parse(example).expect("a valid query");
            let found = query.run(&value).expect("a query that runs");
            let found = serde_json::to_value(found).expect("JSON");
            assert!(!matches!(&found, Value::Null), "{example}");
            assert_ne!(found, json!([]), "{example}");
        }
    }

    #[test]
    fn a_query_says_how_to_narrow_it_or_read_on() {
        let answers = Answers::Query {
            result: "r1-0000",
            from: 500,
        };
        let text = Value::from("x".repeat(20000));
        let answer = cut(&text, &text.to_string(), &answers, 8000);
        let kept = answer["value"].as_str().expect("text").len();
        assert_eq!(answer["abridged"]["from"], 500);
        assert_eq!(answer["abridged"]["next"], 500 + kept);
        assert_eq!(answer["abridged"]["chars"], 20500);
        assert!(answer.get("isError").is_none());
        let numbers = Value::from((0..9000).collect::<Vec<_>>());
        let answer = cut(&numbers, &numbers.to_string(), &answers, 8000);
        let note = answer["abridged"]["note"].as_str().expect("note");
        assert!(note.contains("fewer fields") && answer["abridged"].get("next").is_none());
    }
}
