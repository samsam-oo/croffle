//! Which cards can be answered from a notification, which shows no more
//! than the titles of the card and of its only question.

use serde::Serialize;

use super::{Kind, Presentation, Prompt, Question};

/// Most options offered outside the card.
const MAX_OPTIONS: usize = 5;
/// A typed answer may be this long, in characters. A question that takes
/// less, or asks for a least length, needs the card, which says so.
const TYPED: u32 = 120;

/// What answers a question without its card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Quick {
    Text,
    Boolean,
    Choice,
}

/// How the stored `prompt` can be answered by someone who has read only its
/// title and the question's; `None` when the card says or shows more than
/// that, or takes another kind of answer.
pub fn quick(prompt: &str) -> Option<Quick> {
    let prompt: Prompt = serde_json::from_str(prompt).ok()?;
    let [question] = &prompt.questions[..] else {
        return None;
    };
    let simple = prompt.description.is_none()
        && matches!(
            prompt.presentation,
            Some(Presentation::Form | Presentation::QuickReply)
        );
    if simple { question.quick() } else { None }
}

impl Question {
    fn quick(&self) -> Option<Quick> {
        // A recommendation or a filled-in value is part of the question too.
        if self.description.is_some()
            || self.reason.is_some()
            || self.recommended.is_some()
            || self.recommendation_reason.is_some()
            || self.default.is_some()
            || self.screen.is_some()
            || self.take_control.is_some()
            || self.images.is_some()
        {
            return None;
        }
        match self.kind {
            Kind::Text | Kind::Textarea => self
                .validation
                .as_ref()
                .is_none_or(|rules| {
                    rules.min_length.is_none_or(|min| min <= 1)
                        && rules.max_length.is_none_or(|max| max >= TYPED)
                })
                .then_some(Quick::Text),
            Kind::Boolean => Some(Quick::Boolean),
            Kind::SingleSelect => {
                let options = self.options.as_deref()?;
                // The listed options are not all there is with `allow_other`.
                (self.allow_other.is_none()
                    && (2..=MAX_OPTIONS).contains(&options.len())
                    && options.iter().all(|option| {
                        option.description.is_none()
                            && option.details.is_none()
                            && option.image.is_none()
                    }))
                .then_some(Quick::Choice)
            }
            _ => None,
        }
    }
}
