//! Waiting for something on a page.
//!
//! A wait is a series of short looks. Between them the bot's state is free, so
//! the live view goes on, and at each one everything is checked anew: the
//! page may have moved on meanwhile. Only `networkidle` is one long command.

use serde_json::{Map, Value, json};
use tokio::time::{Duration, Instant, sleep, timeout_at};

use super::{
    BAD_WAIT, Browser, CHANGING, DIALOG, LOST, NO_ELEMENT, NOT_APPEARED, PRIVATE, SLOW,
    STILL_LOADING, STILL_THERE, Turn, UNAVAILABLE, element, flag, guard, phrase,
};

/// Longest wait and the default for a condition, in milliseconds. It leaves
/// the time limit of an action room for the bot's previous one and a browser
/// that starts.
const MAX_WAIT: u64 = 15_000;
const WAIT: u64 = 10_000;
/// Longest a pause lasts beyond its own time to learn where the browser is.
const ARRIVAL: Duration = Duration::from_secs(3);
/// Pause between two looks.
const POLL: Duration = Duration::from_millis(250);

/// What to wait for. Each time is the longest, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Wait<'a> {
    For(Condition<'a>, u64),
    /// Until the network is quiet.
    Idle(u64),
    Pause(u64),
}

/// What one short look can tell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Condition<'a> {
    Text(&'a str),
    Visible(&'a str),
    Gone(&'a str),
    Loaded,
}

impl<'a> Wait<'a> {
    pub(super) fn parse(fields: &'a Map<String, Value>) -> Result<Self, &'static str> {
        let given = |name: &str| fields.contains_key(name);
        let ms = |name: &str| {
            fields
                .get(name)
                .and_then(Value::as_u64)
                .filter(|ms| (1..=MAX_WAIT).contains(ms))
                .ok_or(BAD_WAIT)
        };
        let conditions = ["text", "ref", "ms", "load"];
        if conditions.into_iter().filter(|name| given(name)).count() != 1
            || (given("gone") && !given("ref"))
            || (given("timeout_ms") && given("ms"))
        {
            return Err(BAD_WAIT);
        }
        if given("ms") {
            return Ok(Self::Pause(ms("ms")?));
        }
        let limit = if given("timeout_ms") {
            ms("timeout_ms")?
        } else {
            WAIT
        };
        let condition = if given("ref") {
            let element = element(fields)?;
            if flag(fields, "gone").ok_or(BAD_WAIT)? {
                Condition::Gone(element)
            } else {
                Condition::Visible(element)
            }
        } else if given("text") {
            Condition::Text(phrase(fields).ok_or(BAD_WAIT)?)
        } else {
            match fields.get("load").and_then(Value::as_str) {
                Some("load") => Condition::Loaded,
                Some("networkidle") => return Ok(Self::Idle(limit)),
                _ => return Err(BAD_WAIT),
            }
        };
        Ok(Self::For(condition, limit))
    }
}

/// What one look found.
enum Look {
    /// It came true; the answer to the action.
    Done(Value),
    /// Not yet, and what to say if time is up.
    NotYet(&'static str),
}

impl Browser {
    /// Waits as `wait` says and answers like any other action.
    pub(super) async fn wait(
        &self,
        bot: i64,
        wait: Wait<'_>,
        turn: &Turn,
    ) -> Result<Value, &'static str> {
        let start = Instant::now();
        let (condition, limit) = match wait {
            Wait::For(condition, limit) => (condition, limit),
            Wait::Pause(ms) => {
                sleep(Duration::from_millis(ms)).await;
                return self.arrived(bot, turn).await;
            }
            // agent-browser counts only the requests that start while it
            // waits. Short waits would miss one still open from before and
            // call the network quiet.
            Wait::Idle(limit) => {
                let limit = limit.to_string();
                let command = json!(["wait", "--load", "networkidle", "--timeout", limit]);
                let (state, _acting) = self.enter(bot, turn).await;
                return match self.act(bot, vec![command], &state.guard).await {
                    Ok((_, answer)) => Ok(answer),
                    Err(NOT_APPEARED | SLOW) => Err(STILL_LOADING),
                    Err(message) => Err(message),
                };
            }
        };
        let end = start + Duration::from_millis(limit);
        loop {
            let (state, acting) = self.enter(bot, turn).await;
            let look = match condition {
                Condition::Text(text) => self.text(bot, text, &state.guard).await?,
                Condition::Visible(element) => {
                    self.visible(bot, element, false, &state.guard).await?
                }
                Condition::Gone(element) => self.visible(bot, element, true, &state.guard).await?,
                Condition::Loaded => self.loaded(bot, &state.guard).await?,
            };
            drop((state, acting));
            match look {
                Look::Done(answer) => return Ok(answer),
                Look::NotYet(message) if Instant::now() + POLL > end => return Err(message),
                Look::NotYet(_) => sleep(POLL).await,
            }
        }
    }

    /// Where the browser is after a pause, for a caller that acts only while
    /// the page is still the same. The tab list names the old page until the
    /// next one has arrived. The page's own URL is answered only after a
    /// navigation that is just arriving, so it is asked for first. The pause
    /// is over in any case: without that URL the answer names no page.
    async fn arrived(&self, bot: i64, turn: &Turn) -> Result<Value, &'static str> {
        let end = Instant::now() + ARRIVAL;
        loop {
            let (state, acting) = self.enter(bot, turn).await;
            let commands = vec![
                // Starts a browser that is not running.
                json!(["tab", "list"]),
                // Fails at once while a dialog is open. The URL would hang.
                json!(["wait", "0"]),
                json!(["get", "url"]),
            ];
            match timeout_at(end, self.act(bot, commands, &state.guard)).await {
                Ok(Ok((_, answer))) => return Ok(answer),
                Ok(Err(DIALOG)) => {
                    let (_, answer) = self.act(bot, Vec::new(), &state.guard).await?;
                    return Ok(answer);
                }
                Ok(Err(UNAVAILABLE)) => return Err(UNAVAILABLE),
                // The page may just be changing.
                Ok(Err(_)) if Instant::now() + POLL <= end => {}
                _ => return Ok(json!({"ok": true})),
            }
            drop((state, acting));
            sleep(POLL).await;
        }
    }

    /// Whether `text` is on the page. Of a document that received a direct
    /// fill, the answers would give the text away bit by bit. One look counts
    /// only between two documents known not to be such; a wait may well end
    /// on another page than it began.
    async fn text(&self, bot: i64, text: &str, guard: &guard::Guard) -> Result<Look, &'static str> {
        if !self.open_document(bot, guard).await? {
            return Ok(Look::NotYet(PRIVATE));
        }
        // Without time left it still looks once.
        let command = json!(["wait", "--text", text, "--timeout", "0"]);
        let result = self.act(bot, vec![command], guard).await;
        if !self.open_document(bot, guard).await? {
            return Ok(Look::NotYet(PRIVATE));
        }
        match result {
            Ok((_, answer)) => Ok(Look::Done(answer)),
            Err(NOT_APPEARED | CHANGING) => Ok(Look::NotYet(NOT_APPEARED)),
            Err(message) => Err(message),
        }
    }

    /// Whether the active document is known not to have received a direct
    /// fill. One that did is an error.
    async fn open_document(&self, bot: i64, guard: &guard::Guard) -> Result<bool, &'static str> {
        if !guard.active() {
            return Ok(true);
        }
        match self.active_loader(bot).await {
            Ok(document) if guard.protected(&document) => Err(PRIVATE),
            Err(DIALOG) => Err(DIALOG),
            document => Ok(document.is_ok()),
        }
    }

    /// Whether `element` is visible, or with `gone` no longer is.
    /// agent-browser's own `wait` takes a reference for a CSS selector that
    /// never matches.
    async fn visible(
        &self,
        bot: i64,
        element: &str,
        gone: bool,
        guard: &guard::Guard,
    ) -> Result<Look, &'static str> {
        let command = json!(["is", "visible", element]);
        match self.act(bot, vec![command], guard).await {
            Ok((results, answer)) if (results[0]["visible"] == true) != gone => {
                return Ok(Look::Done(answer));
            }
            Err(LOST | NO_ELEMENT) if gone => {
                let (_, answer) = self.act(bot, Vec::new(), guard).await?;
                return Ok(Look::Done(answer));
            }
            // A control the page drew again is found by its role and name.
            Ok(_) | Err(LOST | CHANGING) => {}
            Err(message) => return Err(message),
        }
        Ok(Look::NotYet(if gone { STILL_THERE } else { NOT_APPEARED }))
    }

    /// Whether the page has loaded.
    async fn loaded(&self, bot: i64, guard: &guard::Guard) -> Result<Look, &'static str> {
        // This time includes asking the page.
        let command = json!(["wait", "--load", "load", "--timeout", "100"]);
        match self.act(bot, vec![command], guard).await {
            Ok((_, answer)) => Ok(Look::Done(answer)),
            Err(NOT_APPEARED | SLOW | CHANGING) => Ok(Look::NotYet(STILL_LOADING)),
            Err(message) => Err(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Action, BAD_REF, MAX_PHRASE};
    use super::*;

    #[test]
    fn a_wait_has_exactly_one_condition_and_a_bounded_time() {
        let parse = |action: &Value| match Action::parse(action, false)? {
            Action::Wait(wait) => Ok(format!("{wait:?}")),
            other => panic!("{other:?}"),
        };
        for (action, wait) in [
            (
                json!({"type": "wait", "text": "--done"}),
                Wait::For(Condition::Text("--done"), WAIT),
            ),
            (
                json!({"type": "wait", "ref": "@e1", "timeout_ms": 1}),
                Wait::For(Condition::Visible("@e1"), 1),
            ),
            (
                json!({"type": "wait", "ref": "@e1", "gone": true}),
                Wait::For(Condition::Gone("@e1"), WAIT),
            ),
            (
                json!({"type": "wait", "load": "load"}),
                Wait::For(Condition::Loaded, WAIT),
            ),
            (
                json!({"type": "wait", "load": "networkidle", "timeout_ms": MAX_WAIT}),
                Wait::Idle(MAX_WAIT),
            ),
            (
                json!({"type": "wait", "ms": MAX_WAIT}),
                Wait::Pause(MAX_WAIT),
            ),
        ] {
            assert_eq!(parse(&action), Ok(format!("{wait:?}")), "{action}");
        }
        for fields in [
            json!({}),
            json!({"timeout_ms": 5}),
            json!({"text": "a", "ms": 5}),
            json!({"text": "a", "ref": "@e1"}),
            json!({"text": "a", "gone": true}),
            json!({"text": ""}),
            json!({"text": "a".repeat(MAX_PHRASE + 1)}),
            json!({"text": "a\nb"}),
            json!({"ref": "@e1", "gone": "yes"}),
            json!({"ms": 0}),
            json!({"ms": MAX_WAIT + 1}),
            json!({"ms": 5, "timeout_ms": 5}),
            json!({"load": "domcontentloaded"}),
            json!({"load": "load", "timeout_ms": 0}),
            json!({"load": "load", "timeout_ms": MAX_WAIT + 1}),
        ] {
            let mut action = fields;
            action["type"] = "wait".into();
            assert_eq!(parse(&action), Err(BAD_WAIT), "{action}");
        }
        let action = json!({"type": "wait", "ref": "#spinner"});
        assert_eq!(parse(&action), Err(BAD_REF));
    }
}
