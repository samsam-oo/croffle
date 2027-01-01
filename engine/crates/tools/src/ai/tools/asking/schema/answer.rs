//! Answers to a stored prompt: which questions show, what each may be
//! answered with, and the summary of it all.

use serde::Deserialize;
use serde_json::Value;

use super::{Choice, Kind, Prompt, Question, ensure, legible};
use crate::Fault;
use crate::documents::guarded;

/// Longest answer typed instead of an option, in characters.
const MAX_OTHER: usize = 500;
/// Largest file, in bytes.
const MAX_FILE: usize = 16 * 1024;
/// Longest file name, in characters.
const MAX_FILE_NAME: usize = 128;
/// Longest summary, in bytes.
const MAX_SUMMARY: usize = 1024;
/// How far from a step a number may be, for steps a double cannot hold.
const STEP_TOLERANCE: f64 = 1e-6;

/// One answer in its wire form, not yet checked against its question.
enum Answer<'a> {
    Option(&'a str),
    Options(&'a Value),
    Other(&'a str),
    Value(&'a Value),
    Photos(Vec<String>),
    PhotoRange { start: usize, count: usize },
    Delegated,
    Skipped,
}

/// Checks `answers`, an object by question ID, against a prompt that
/// [`prepare`](super::prepare) made, and answers a summary of at most
/// [`MAX_SUMMARY`] bytes, one line per question, never with the contents of
/// a file or upload IDs of photos.
///
/// Every question that shows needs an entry, also one left out on purpose
/// (`skipped`), and a hidden one must have none. Anything else, or text that
/// looks like a credential, is `Invalid`. A [`Value`] cannot tell a repeated
/// key: the caller parses the request as [`Unique`](crate::documents::Unique)
/// and bounds its size.
pub fn validate(prompt: &Value, answers: &Value) -> Result<String, Fault> {
    let prompt = Prompt::deserialize(prompt).map_err(|_| Fault::Invalid)?;
    Ok(summary(&submitted(&prompt, answers, false)?))
}

/// Extract only genuine submitted prose, never model-authored card text or
/// structured answers. Stored photo answers have already lost their upload IDs.
pub fn mention_text(prompt: &Value, answers: &Value) -> Result<String, Fault> {
    let prompt = Prompt::deserialize(prompt).map_err(|_| Fault::Invalid)?;
    let shown = submitted(&prompt, answers, true)?;
    let mut text = String::new();
    for (question, answer) in shown {
        let value = match answer {
            Answer::Other(text)
                if question.default.as_ref().and_then(Value::as_str) != Some(text) =>
            {
                Some(text)
            }
            Answer::Value(value @ Value::String(text))
                if matches!(question.kind, Kind::Text | Kind::Textarea | Kind::Location)
                    && question.default.as_ref() != Some(value) =>
            {
                Some(text.as_str())
            }
            _ => None,
        };
        if let Some(value) = value {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(value);
        }
    }
    Ok(text)
}

fn submitted<'a>(
    prompt: &'a Prompt,
    answers: &'a Value,
    stored: bool,
) -> Result<Vec<(&'a Question, Answer<'a>)>, Fault> {
    guarded(answers)?;
    let answers = answers.as_object().ok_or(Fault::Invalid)?;
    let mut shown: Vec<(&Question, Answer<'_>)> = Vec::with_capacity(prompt.questions.len());
    let mut photos: Vec<&str> = Vec::new();
    let mut photo_count = 0;
    for question in &prompt.questions {
        if let Some(when) = &question.visible_when
            && !shown
                .iter()
                .any(|(other, answer)| other.id == when.question && answer.is(&when.equals))
        {
            continue;
        }
        let value = answers.get(&question.id).ok_or(Fault::Invalid)?;
        let answer = if stored && value.get("image_start").is_some() {
            let fields = value.as_object().ok_or(Fault::Invalid)?;
            ensure(
                fields.len() == 3
                    && fields.get("state").and_then(Value::as_str) == Some("answered"),
            )?;
            let number = |key| {
                fields
                    .get(key)
                    .and_then(Value::as_u64)
                    .and_then(|value| usize::try_from(value).ok())
                    .ok_or(Fault::Invalid)
            };
            Answer::PhotoRange {
                start: number("image_start")?,
                count: number("image_count")?,
            }
        } else {
            Answer::parse(value)?
        };
        question.accept(&answer)?;
        if let Answer::PhotoRange { start, count } = &answer {
            ensure(
                *start == photo_count
                    && *count > 0
                    && *count <= croffle_proto::MAX_CHAT_ATTACHMENTS,
            )?;
            photo_count += count;
        }
        shown.push((question, answer));
    }
    ensure(shown.len() == answers.len())?;
    for (_, answer) in &shown {
        if let Answer::Photos(ids) = answer {
            for id in ids {
                ensure(!photos.contains(&id.as_str()))?;
                photos.push(id);
            }
        }
    }
    ensure(photos.len() + photo_count <= croffle_proto::MAX_CHAT_ATTACHMENTS)?;
    ensure(photos.is_empty() || photo_count == 0)?;
    Ok(shown)
}

/// After [`validate`], extracts upload IDs in prompt/question order and replaces
/// each answered photo with its contiguous range in the returned images.
/// Skipped and delegated answers are unchanged. Nothing is changed on error.
pub fn take_photos(prompt: &Value, answers: &mut Value) -> Result<Vec<String>, Fault> {
    let questions = prompt["questions"].as_array().ok_or(Fault::Invalid)?;
    let answers = answers.as_object_mut().ok_or(Fault::Invalid)?;
    let mut photos = Vec::new();
    for question in questions {
        if question["type"] != "photo" {
            continue;
        }
        let id = question["id"].as_str().ok_or(Fault::Invalid)?;
        if let Some(answer) = answers.get(id)
            && answer["state"] == "answered"
        {
            let ids = photo_ids(&answer["image_ids"])?;
            photos.extend(ids);
        }
    }
    ensure(croffle_proto::are_upload_ids(&photos))?;
    let mut start = 0;
    for question in questions {
        if question["type"] != "photo" {
            continue;
        }
        let id = question["id"].as_str().ok_or(Fault::Invalid)?;
        if let Some(answer) = answers.get_mut(id)
            && answer["state"] == "answered"
        {
            let count = answer["image_ids"].as_array().ok_or(Fault::Invalid)?.len();
            *answer = serde_json::json!({
                "state": "answered", "image_start": start, "image_count": count,
            });
            start += count;
        }
    }
    Ok(photos)
}

fn photo_ids(value: &Value) -> Result<Vec<String>, Fault> {
    let ids = Vec::<String>::deserialize(value).map_err(|_| Fault::Invalid)?;
    ensure(!ids.is_empty() && croffle_proto::are_upload_ids(&ids))?;
    Ok(ids)
}

impl<'a> Answer<'a> {
    fn parse(answer: &'a Value) -> Result<Self, Fault> {
        let fields = answer.as_object().ok_or(Fault::Invalid)?;
        let state = fields.get("state").and_then(Value::as_str);
        match (state, fields.len()) {
            (Some("delegated"), 1) => Ok(Self::Delegated),
            (Some("skipped"), 1) => Ok(Self::Skipped),
            (Some("answered"), 2) => {
                if let Some(ids) = fields.get("image_ids") {
                    return photo_ids(ids).map(Self::Photos);
                }
                let text = |name| fields.get(name).and_then(Value::as_str);
                text("option")
                    .map(Self::Option)
                    .or_else(|| text("other").map(Self::Other))
                    .or_else(|| fields.get("options").map(Self::Options))
                    .or_else(|| fields.get("value").map(Self::Value))
                    .ok_or(Fault::Invalid)
            }
            _ => Err(Fault::Invalid),
        }
    }

    /// Whether this answers `equals`, or has it among its options.
    fn is(&self, equals: &Value) -> bool {
        match self {
            Self::Option(id) => equals.as_str() == Some(*id),
            Self::Options(ids) => ids.as_array().is_some_and(|ids| ids.contains(equals)),
            // `2` and `2.0` are one number, but not one `Value`.
            Self::Value(value) => match (value.as_f64(), equals.as_f64()) {
                (Some(value), Some(equals)) => value == equals,
                _ => *value == equals,
            },
            Self::Other(_)
            | Self::Photos(_)
            | Self::PhotoRange { .. }
            | Self::Delegated
            | Self::Skipped => false,
        }
    }
}

impl Question {
    fn accept(&self, answer: &Answer<'_>) -> Result<(), Fault> {
        match answer {
            Answer::Option(id) if self.kind.single() => self.option(id).map(drop),
            Answer::Options(ids) if matches!(self.kind, Kind::MultiSelect | Kind::Ranking) => {
                self.picked(ids).map(drop)
            }
            Answer::Other(text) => ensure(
                self.allow_other == Some(true)
                    && !text.trim().is_empty()
                    && text.chars().count() <= MAX_OTHER
                    && legible(text, true),
            ),
            Answer::Value(value) => self.plain(value),
            Answer::Photos(_) | Answer::PhotoRange { .. } => ensure(self.kind == Kind::Photo),
            Answer::Delegated => ensure(self.allow_delegate == Some(true)),
            Answer::Skipped => ensure(self.allow_skip == Some(true)),
            Answer::Option(_) | Answer::Options(_) => Err(Fault::Invalid),
        }
    }

    pub(super) fn option(&self, id: &str) -> Result<&Choice, Fault> {
        self.options
            .iter()
            .flatten()
            .find(|option| option.id == id)
            .ok_or(Fault::Invalid)
    }

    /// The options `ids` names, each once: all of them for a `ranking`,
    /// else as many as the question allows.
    pub(super) fn picked(&self, ids: &Value) -> Result<Vec<&Choice>, Fault> {
        let ids = ids.as_array().ok_or(Fault::Invalid)?;
        let count = self.options.as_ref().map_or(0, Vec::len);
        ensure(ids.len() <= count)?;
        if self.kind == Kind::Ranking {
            ensure(ids.len() == count)?;
        } else if let Some(rules) = &self.validation {
            let picked = u32::try_from(ids.len()).map_err(|_| Fault::Invalid)?;
            ensure(rules.min_selected.is_none_or(|min| picked >= min))?;
            ensure(rules.max_selected.is_none_or(|max| picked <= max))?;
        }
        ids.iter()
            .enumerate()
            .map(|(index, id)| {
                ensure(!ids[..index].contains(id))?;
                self.option(id.as_str().ok_or(Fault::Invalid)?)
            })
            .collect()
    }

    /// Checks the `value` of a question that is not answered by options.
    pub(super) fn plain(&self, value: &Value) -> Result<(), Fault> {
        let holds = match self.kind {
            Kind::Boolean => value.is_boolean(),
            Kind::Number | Kind::Slider => value.as_f64().is_some_and(|value| self.fits(value)),
            Kind::Text | Kind::Textarea | Kind::Location => {
                value.as_str().is_some_and(|text| self.typed(text))
            }
            Kind::Date => value.as_str().is_some_and(date),
            Kind::Time => value.as_str().is_some_and(time),
            Kind::Datetime => value
                .as_str()
                .and_then(|text| text.split_once('T'))
                .is_some_and(|(day, at)| date(day) && time(at)),
            Kind::DateRange => {
                // ISO dates sort as text.
                pair(value, "start", "end")
                    .is_some_and(|(start, end)| date(start) && date(end) && start <= end)
            }
            Kind::Color => value.as_str().is_some_and(color),
            Kind::File => {
                pair(value, "name", "content").is_some_and(|(name, content)| file(name, content))
            }
            Kind::Photo
            | Kind::SingleSelect
            | Kind::MultiSelect
            | Kind::Ranking
            | Kind::ImageSelect
            | Kind::EntitySelect => false,
        };
        ensure(holds)
    }

    fn typed(&self, text: &str) -> bool {
        let length = text.chars().count();
        let within = self.validation.as_ref().is_none_or(|rules| {
            rules.min_length.is_none_or(|min| length >= min as usize)
                && rules.max_length.is_none_or(|max| length <= max as usize)
        });
        within
            && !text.trim().is_empty()
            && legible(text, matches!(self.kind, Kind::Text | Kind::Textarea))
    }

    fn fits(&self, value: f64) -> bool {
        self.validation.as_ref().is_none_or(|rules| {
            rules.min.is_none_or(|min| value >= min)
                && rules.max.is_none_or(|max| value <= max)
                && rules.step.is_none_or(|step| {
                    let steps = (value - rules.min.unwrap_or(0.0)) / step;
                    (steps - steps.round()).abs() <= STEP_TOLERANCE
                })
        })
    }

    /// What `answer`, already accepted, says in words, on one line.
    fn describe(&self, answer: &Answer<'_>) -> String {
        let labels = |ids: &Value, between: &str| {
            let picked = self.picked(ids).unwrap_or_default();
            let labels: Vec<&str> = picked.iter().map(|option| option.label.as_str()).collect();
            labels.join(between)
        };
        match answer {
            Answer::Option(id) => self
                .option(id)
                .map_or_else(|_| String::new(), |option| option.label.clone()),
            Answer::Options(ids) if self.kind == Kind::Ranking => labels(ids, " > "),
            Answer::Options(ids) => labels(ids, ", "),
            Answer::Other(text) => one_line(text),
            Answer::Photos(ids) => match ids.len() {
                1 => "1 photo".to_owned(),
                count => format!("{count} photos"),
            },
            Answer::PhotoRange { count, .. } => match count {
                1 => "1 photo".to_owned(),
                count => format!("{count} photos"),
            },
            Answer::Delegated => "Left to the bot".to_owned(),
            Answer::Skipped => "Skipped".to_owned(),
            Answer::Value(value) => match (value, self.kind) {
                (Value::Bool(true), _) => "Yes".to_owned(),
                (Value::Bool(false), _) => "No".to_owned(),
                (Value::String(text), _) => one_line(text),
                (Value::Number(number), _) => match &self.unit {
                    Some(unit) => format!("{number} {unit}"),
                    None => number.to_string(),
                },
                (_, Kind::DateRange) => pair(value, "start", "end")
                    .map_or_else(String::new, |(start, end)| format!("{start} to {end}")),
                (_, Kind::File) => pair(value, "name", "content")
                    .map_or_else(String::new, |(name, _)| format!("{name} (file)")),
                _ => String::new(),
            },
        }
    }
}

/// The two strings of an object with exactly these fields.
fn pair<'a>(value: &'a Value, first: &str, second: &str) -> Option<(&'a str, &'a str)> {
    let fields = value.as_object().filter(|fields| fields.len() == 2)?;
    Some((fields.get(first)?.as_str()?, fields.get(second)?.as_str()?))
}

/// `YYYY-MM-DD`, a day the calendar has.
fn date(text: &str) -> bool {
    let mut parts = text.split('-');
    let (Some(year), Some(month), Some(day), None) = (
        parts.next().and_then(|part| digits(part, 4)),
        parts.next().and_then(|part| digits(part, 2)),
        parts.next().and_then(|part| digits(part, 2)),
        parts.next(),
    ) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    year >= 1 && (1..=days).contains(&day)
}

/// `HH:MM` or `HH:MM:SS`.
fn time(text: &str) -> bool {
    let mut parts = text.split(':');
    let hour = parts.next().and_then(|part| digits(part, 2));
    let minute = parts.next().and_then(|part| digits(part, 2));
    let second = parts.next().map_or(Some(0), |part| digits(part, 2));
    parts.next().is_none()
        && hour.is_some_and(|hour| hour < 24)
        && minute.is_some_and(|minute| minute < 60)
        && second.is_some_and(|second| second < 60)
}

/// The number written with exactly `count` digits.
fn digits(text: &str, count: usize) -> Option<u32> {
    (text.len() == count && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// `#rrggbb` in lower case.
fn color(text: &str) -> bool {
    text.strip_prefix('#').is_some_and(|hex| {
        hex.len() == 6 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// A plain file name, never a path, and text content.
fn file(name: &str, content: &str) -> bool {
    !name.trim().is_empty()
        && !matches!(name, "." | "..")
        && name.chars().count() <= MAX_FILE_NAME
        && !name.contains(['/', '\\'])
        && legible(name, false)
        && (1..=MAX_FILE).contains(&content.len())
        && legible(content, true)
}

/// One line per answered question, `<title>: <answer>`. When they do not
/// all fit, each line gets the same room.
fn summary(shown: &[(&Question, Answer<'_>)]) -> String {
    let lines: Vec<(&str, String)> = shown
        .iter()
        .map(|(question, answer)| (question.title.as_str(), question.describe(answer)))
        .collect();
    let breaks = lines.len().saturating_sub(1);
    let whole = breaks
        + lines
            .iter()
            .map(|(title, answer)| title.len() + 2 + answer.len())
            .sum::<usize>();
    let room = if whole <= MAX_SUMMARY {
        MAX_SUMMARY
    } else {
        (MAX_SUMMARY - breaks) / lines.len().max(1)
    };
    lines
        .iter()
        .map(|(title, answer)| {
            if title.len() + 2 + answer.len() <= room {
                return format!("{title}: {answer}");
            }
            // A short answer leaves its room to the title.
            let title = clip(title, (room / 2).max(room.saturating_sub(answer.len() + 2)));
            let answer = clip(answer, room.saturating_sub(title.len() + 2));
            format!("{title}: {answer}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// At most `max` bytes of `text`, marked where it was cut.
fn clip(text: &str, max: usize) -> String {
    const MARK: &str = "…";
    if text.len() <= max {
        return text.to_owned();
    }
    let end = text.floor_char_boundary(max.saturating_sub(MARK.len()));
    format!("{}{MARK}", text[..end].trim_end())
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
