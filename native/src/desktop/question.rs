//! The local prompt and its lifetime, shared by the desktop shells.

use std::borrow::Cow;

use serde::Serialize;

use super::Desktop;
use crate::{EngineCaller, FORBIDDEN};

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct Detail {
    pub label: &'static str,
    pub value: String,
}

impl Detail {
    pub(super) fn server(origin: &str) -> Self {
        Self {
            label: "Server",
            value: origin.to_owned(),
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Question {
    pub title: &'static str,
    /// No agreement is possible for a notice.
    pub accept: Option<&'static str>,
    pub details: Vec<Detail>,
    pub paragraphs: Vec<Cow<'static, str>>,
}

#[cfg(target_os = "linux")]
impl Question {
    /// GTK shows the same review as the bundled prompt, as plain text.
    pub(super) fn description(&self) -> String {
        use std::fmt::Write as _;

        let mut text = String::new();
        for detail in &self.details {
            let _ = writeln!(text, "{}: {}", detail.label, detail.value);
        }
        for paragraph in &self.paragraphs {
            let _ = write!(text, "\n{paragraph}\n");
        }
        text
    }
}

impl Desktop {
    pub(super) fn check_request(
        &self,
        caller: &EngineCaller,
        epoch: u64,
    ) -> Result<(), &'static str> {
        self.visible()?;
        if self.consent.epoch() != epoch {
            return Err(FORBIDDEN);
        }
        caller.answer(Ok(()))
    }
}
