//! `/browser {"type":"script","script":"…"}`: a program of the bot that
//! decides on its browser actions as it goes, in one call.
//!
//! [`crate::script`] runs the program away from the engine. Whatever it asks
//! of its `page` comes here as the JSON of one action and goes the way of a
//! single one: it is parsed and guarded alike, and the running turn, its
//! devices, the node's grant, the Vault lock, the private chat, the setting,
//! and the user's control are checked right before it is sent.
//!
//! A call that failed is an error the program may catch. What takes the
//! browser from the turn is not: the program is ended with it, and so it is
//! when anyone else acted in that browser, when a dialog opens, and at its
//! limits. Nothing is repeated.
//!
//! A program can't see where an action led, so what holds for steps holds
//! here: a key, a text, or a scroll is refused on a page that the program was
//! not told of, and a ref on another page than the one it was found on.
//!
//! `find` reads a snapshot here in the engine, so that a browser needs no part
//! for it. The answer to the bot starts with words of the engine alone; what
//! the program returned and logged, which may be a page's, comes after them.

use std::fmt::Write as _;
use std::time::Duration;

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Map, Value, json};
use tokio::time::{self, Instant};

use super::super::focus::Place;
use super::{
    Access, BROWSE_FAILED, BROWSED, Before, CHECK_MS, Call, FAILED, Fault, LEADING, LOOSE,
    NOT_SHOWN, PERHAPS, Run, SETTLE_MS, STEPS_TIME, Stop, TASK_TIMEOUT, ToolOutput, UNSEEN,
    answered, documents, one, paused, private, remind,
};
use crate::script::{Answer, Broken, CPU, MAX_CONSOLE, MAX_RESULT, Program, Said, Thrown};

/// The type of a program.
pub(super) const SCRIPT: &str = "script";
/// Longest program, in bytes. With the escapes of JSON it fits a tool call.
const MAX_SCRIPT: usize = 12 * 1024;
/// Most calls of `page`.
const MAX_CALLS: usize = 100;
/// How long a program runs. A call begun by then may still take
/// [`TASK_TIMEOUT`].
const TIME: Duration = Duration::from_secs(65);
/// Until when the look after it can begin and still end in time.
const LOOK_TIME: Duration = STEPS_TIME.saturating_sub(TASK_TIMEOUT);
const _: () = assert!(TIME.as_secs() < LOOK_TIME.as_secs());
/// Most parts of a long snapshot that one `find` reads.
const MAX_PARTS: usize = 5;
/// Most failed calls that an answer describes.
const MAX_FAILURES: usize = 5;

/// What a program can ask for. Whatever needs a picture is left out.
const KINDS: [&str; 24] = [
    "open",
    "new_tab",
    "tabs",
    "tab",
    "close_tab",
    "back",
    "forward",
    "reload",
    "find",
    "find_all",
    "snapshot",
    "read",
    "url",
    "title",
    "click",
    "hover",
    "check",
    "uncheck",
    "fill",
    "select",
    "type",
    "press",
    "scroll",
    "wait",
];
/// Those whose answer names the page they led to.
const MOVES: [&str; 7] = [
    "open",
    "new_tab",
    "tab",
    "close_tab",
    "back",
    "forward",
    "reload",
];

const NO_ELEMENT: &str = "there is no element: find answers null where nothing matches";
const MALFORMED: &str = "nothing was sent: this is not how that call is written";
const MOVED: &str = "nothing was sent: the page is not the one this was meant for. Look where you \
                     are first, with find, snapshot, url or wait";
const CANNOT_TELL: &str = "this browser does not tell where it is; use tabs";
const NOT_ANSWERED: &str = "the browser did not answer";
const BUSY: &str = "nothing was sent: the browser is busy";
/// Ends the reason of a call that was sent and not answered.
const UNKNOWN: &str = "its outcome is unknown: it may have been done";
/// The beginning of a browser's failure while a dialog is open.
const DIALOG: &str = "a dialog is open";

/// The checked source in the body `value`.
pub(super) fn source(value: Value) -> Result<String, Fault> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Script {
        #[serde(rename = "type")]
        _kind: IgnoredAny,
        script: String,
    }
    let Script { script, .. } = super::super::parse(value)?;
    if script.trim().is_empty() || script.len() > MAX_SCRIPT {
        return Err(Fault::Invalid);
    }
    Ok(script)
}

/// What a call of `page` asks for.
enum Asked {
    Act(Call),
    Find {
        query: Query,
        all: bool,
    },
    /// The field of the browser's state with this name.
    Where(&'static str),
}

/// The kind of the call `asked` and what it asks for, or why it can't.
fn parsed(mut asked: Value) -> (&'static str, Result<Asked, String>) {
    let kind = asked["type"].as_str().unwrap_or_default();
    let Some(kind) = KINDS.into_iter().find(|known| *known == kind) else {
        return ("call", Err(MALFORMED.to_owned()));
    };
    let asked = match kind {
        "url" | "title" => Ok(Asked::Where(kind)),
        "find" | "find_all" => {
            if let Value::Object(fields) = &mut asked {
                fields.remove("type");
            }
            super::super::parse(asked)
                .ok()
                .filter(Query::is_valid)
                .map(|query| Asked::Find {
                    query,
                    all: kind == "find_all",
                })
                .ok_or(MALFORMED)
        }
        _ if asked.get("ref").is_some_and(Value::is_null) => Err(NO_ELEMENT),
        _ => documents::guarded(&asked)
            .and_then(|()| one(asked))
            .map(Asked::Act)
            .map_err(|_| MALFORMED),
    };
    (kind, asked.map_err(str::to_owned))
}

/// Which elements `find` looks for: those that have all that is given.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    role: Option<String>,
    /// Part of its name, in any case.
    name: Option<String>,
    /// Part of its name or value.
    text: Option<String>,
    /// `name` and `text` are the whole of it, in this case.
    #[serde(default)]
    exact: bool,
    /// The one of several, from 0.
    nth: Option<usize>,
}

impl Query {
    fn is_valid(&self) -> bool {
        self.role.is_some() || self.name.is_some() || self.text.is_some()
    }

    fn matches(&self, element: &Map<String, Value>) -> bool {
        let field = |name| element.get(name).and_then(Value::as_str);
        let has = |sought: &str, name| {
            field(name).is_some_and(|text| {
                if self.exact {
                    text == sought
                } else {
                    text.to_lowercase().contains(&sought.to_lowercase())
                }
            })
        };
        self.role
            .as_deref()
            .is_none_or(|role| field("role").is_some_and(|known| known.eq_ignore_ascii_case(role)))
            && self.name.as_deref().is_none_or(|name| has(name, "name"))
            && self
                .text
                .as_deref()
                .is_none_or(|text| has(text, "name") || has(text, "value"))
    }
}

/// The text quoted as in JSON at the start of `rest`, and what follows it.
fn quoted(rest: &str) -> Option<(String, &str)> {
    let mut texts = serde_json::Deserializer::from_str(rest).into_iter::<String>();
    let text = texts.next()?.ok()?;
    Some((text, rest[texts.byte_offset()..].trim_start()))
}

/// The element in a line of a snapshot such as
/// `- checkbox "Gift wrap" [checked=false, ref=e2] hint="in:Order": its value`,
/// where all but the role and ref can be missing. What a page writes in a name
/// is quoted, so it can't pass for the ref after it.
fn element(line: &str) -> Option<Map<String, Value>> {
    let (role, mut rest) = line.trim_start().strip_prefix("- ")?.split_once(' ')?;
    let mut name = String::new();
    if rest.starts_with('"') {
        (name, rest) = quoted(rest)?;
    }
    let (states, mut rest) = rest.strip_prefix('[')?.split_once(']')?;
    let mut element = Map::new();
    let mut target = None;
    for state in states.split(", ") {
        match state.split_once('=') {
            Some(("ref", id)) => target = Some(format!("@{id}")),
            // `true`, `false`, and numbers as such.
            Some((state, value)) => {
                let value = serde_json::from_str(value).unwrap_or_else(|_| value.into());
                element.insert(state.to_owned(), value);
            }
            None => {
                element.insert(state.to_owned(), true.into());
            }
        }
    }
    // Last, so that no state can take the place of one of these.
    element.insert("ref".to_owned(), target?.into());
    element.insert("role".to_owned(), role.into());
    element.insert("name".to_owned(), name.into());
    // Why it counts as something to click, which says nothing of it.
    if let Some(reasons) = rest.strip_prefix(" clickable [") {
        rest = reasons.split_once(']')?.1;
    }
    if let Some(hint) = rest.strip_prefix(" hint=") {
        let hint = quoted(hint)?;
        element.insert("hint".to_owned(), hint.0.into());
        rest = hint.1;
    }
    if let Some(value) = rest.strip_prefix(": ") {
        element.insert("value".to_owned(), value.into());
    }
    Some(element)
}

/// The offset of the part of a text after `part`, which its last line names.
fn more(part: &str) -> Option<u64> {
    let (_, last) = part.rsplit_once('\n')?;
    last.strip_prefix("[more: use offset ")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

/// A call of `page` that was made, for the report.
struct Made {
    kind: &'static str,
    /// Why it failed.
    failure: Option<String>,
}

/// How a program ended.
enum End {
    /// By itself, with the JSON of what it returned.
    Done(String),
    Threw(Thrown),
    Broken(Broken),
    /// The engine ended it.
    Stopped(Stop),
    /// At [`MAX_CALLS`].
    Many,
}

impl End {
    fn failed(&self) -> bool {
        !matches!(self, Self::Done(_))
    }
}

/// The page of a running program.
struct Page<'a> {
    run: &'a Run<'a>,
    first: Access,
    started: Instant,
    calls: Vec<Made>,
    /// Calls that came to the browser and count in its revision.
    sent: u64,
    /// One reached the browser, or may have.
    used: bool,
    /// One of them is logged as the use of that browser.
    shown: bool,
    /// The last action sent, which may have led to another page.
    previous: Option<Call>,
    /// What the last action that worked answered.
    state: String,
    /// The page the program knows it is on.
    place: Option<Place>,
    /// Until the browser turns out not to know how to wait.
    settles: bool,
    /// The page is paused behind a dialog, and a key would answer that.
    dialog: bool,
    /// Something was done and not only looked at.
    acted: bool,
    /// The browser showed a snapshot, which the turn does not see.
    looked: bool,
    scrolled: bool,
}

impl Run<'_> {
    /// Runs the program `source` and answers how it ended, what it returned
    /// and logged, and the page once if it did anything there. A fault as for
    /// a single action only when nothing was sent.
    pub(super) async fn script(self, first: Access, source: &str) -> Result<ToolOutput, Fault> {
        if let Some(refused) = self.unattended().await? {
            return Ok(refused);
        }
        let mut page = Page {
            run: &self,
            first,
            started: Instant::now(),
            calls: Vec::new(),
            sent: 0,
            used: false,
            shown: false,
            previous: None,
            state: String::new(),
            place: self.focus.place(self.target),
            settles: true,
            dialog: false,
            acted: false,
            looked: false,
            scrolled: false,
        };
        let (end, console) = match Program::start(source).await {
            Ok(program) => page.serve(program).await,
            Err(error) => {
                tracing::warn!(%error, "browser script not started");
                (
                    End::Stopped(Stop::Unsent(Fault::Unavailable)),
                    String::new(),
                )
            }
        };
        page.finish(end, &console).await
    }

    /// Whether the turn may still see what the browser answered it before.
    async fn cleared(&self) -> bool {
        match self.access().await {
            Ok(access) if access.protected => private(self.context, self.allowed.device, access)
                .await
                .is_ok(),
            Ok(_) => true,
            Err(fault) => !matches!(fault, Fault::Forbidden | Fault::Unauthorized),
        }
    }
}

impl Page<'_> {
    /// Answers the calls of `program` until it ends; also what it logged.
    async fn serve(&mut self, mut program: Program) -> (End, String) {
        let deadline = self.started + TIME;
        let mut console = String::new();
        let mut answer = None;
        let end = loop {
            let said = match time::timeout_at(deadline, program.go_on(answer.take())).await {
                Ok(Ok(said)) => said,
                Ok(Err(broken)) => break End::Broken(broken),
                Err(_) => break End::Stopped(Stop::Late),
            };
            match said {
                Said::Call(_) if self.calls.len() == MAX_CALLS => break End::Many,
                Said::Call(asked) => match self.call(asked).await {
                    Ok(given) => answer = Some(given),
                    Err(stop) => break End::Stopped(stop),
                },
                // Its process keeps to these limits as long as it is itself.
                Said::Log(line) if console.len() + line.len() <= MAX_CONSOLE => {
                    console.push_str(&line);
                }
                Said::Done(json) if json.len() <= MAX_RESULT => break End::Done(json),
                Said::Threw(thrown) => break End::Threw(thrown),
                Said::Log(_) | Said::Done(_) => break End::Broken(Broken::Crashed),
            }
        };
        (end, console)
    }

    /// Runs one call of `page`. A failure is for the program; a stop ends it.
    async fn call(&mut self, asked: Value) -> Result<Answer, Stop> {
        let (kind, asked) = parsed(asked);
        let answer = match asked {
            Ok(Asked::Act(call)) => {
                self.acted |= !call.looks();
                self.act(call).await?
            }
            Ok(Asked::Find { query, all }) => self.find(&query, all).await?,
            Ok(Asked::Where(field)) => self.whereabouts(field).await?,
            Err(why) => Err(why),
        };
        self.calls.push(Made {
            kind,
            failure: answer.as_ref().err().cloned(),
        });
        Ok(answer)
    }

    /// The browser as the next call may use it, right before it is sent.
    async fn access(&self) -> Result<Access, Stop> {
        if self.dialog {
            return Err(Stop::Dialog);
        }
        if self.started.elapsed() >= TIME {
            return Err(Stop::Late);
        }
        self.run.still(self.first, self.sent, true).await
    }

    /// Sends `call`, unless the page is not the one it is for.
    async fn act(&mut self, call: Call) -> Result<Answer, Stop> {
        let (focus, target) = (self.run.focus, self.run.target);
        // The old page is still loaded while the next one is on its way.
        let loading = (call.action.get("load").is_some() && self.led()).then_some(SETTLE_MS);
        if self.settles
            && let Some(ms) = loading.or_else(|| call.pause(self.previous.as_ref()))
        {
            self.settle(ms).await?;
        }
        if self.place.is_none() && LOOSE.contains(&call.kind.as_str()) {
            return Ok(Err(MOVED.to_owned()));
        }
        let access = self.access().await?;
        if focus
            .refuse_browser(target, call.relies(), access.version(), access.revision())
            .is_some()
        {
            return Ok(Err(MOVED.to_owned()));
        }
        // These two leave the revision of the browser as it is.
        if !matches!(call.kind.as_str(), "read" | "tabs") {
            self.sent += 1;
        }
        let looks = call.looks();
        let outcome = self.run.part(access, &call, !self.shown).await;
        self.shown |= !matches!(outcome, Err(Stop::Unsent(_)));
        self.used |= self.shown;
        self.looked |= call.kind == "snapshot";
        self.scrolled |= call.kind == "scroll";
        let answer = match outcome {
            Ok(text) if looks => {
                if call.kind == "snapshot" && !call.rest() {
                    self.place = focus.place(target);
                }
                Ok(text.into())
            }
            Ok(state) => {
                let answer = MOVES
                    .contains(&call.kind.as_str())
                    .then(|| whereabouts(&state));
                self.arrived(state);
                Ok(answer.into())
            }
            Err(Stop::Failed(why)) => {
                self.dialog |= why.starts_with(DIALOG);
                Err(if looks || call.kind == "wait" {
                    why
                } else {
                    format!("{}. {PERHAPS}", why.trim_end_matches('.'))
                })
            }
            Err(Stop::Unknown) if looks => Err(NOT_ANSWERED.to_owned()),
            Err(Stop::Unknown) => Err(UNKNOWN.to_owned()),
            Err(Stop::Unsent(Fault::Limited)) => Err(BUSY.to_owned()),
            Err(stop) => return Err(stop),
        };
        self.previous = Some(call);
        Ok(answer)
    }

    /// Whether the last action may have led to another page.
    fn led(&self) -> bool {
        let last = self.previous.as_ref();
        last.is_some_and(|call| LEADING.contains(&call.kind.as_str()))
    }

    /// Notes the `state` that the browser answered; whether it is on another
    /// page than before, where refs from there are no longer good.
    fn arrived(&mut self, state: String) -> bool {
        let (focus, target) = (self.run.focus, self.run.target);
        let moved = self
            .place
            .as_mut()
            .is_some_and(|place| !place.stays(&state));
        if moved {
            focus.left(target);
        }
        self.place = focus.place(target);
        self.dialog = paused(&state);
        self.state = state;
        moved
    }

    /// Lets a page that the last action may have led to come up for `ms`. The
    /// program does not know that page yet.
    async fn settle(&mut self, ms: u32) -> Result<(), Stop> {
        let access = self.access().await?;
        self.sent += 1;
        self.used = true;
        match self.run.settle(access, ms).await? {
            Some(state) => {
                let known = self.place.is_some();
                if self.arrived(state) || !known {
                    self.place = None;
                }
            }
            None => self.settles = false,
        }
        Ok(())
    }

    /// The `field` of where the browser is now, which the program then knows.
    async fn whereabouts(&mut self, field: &str) -> Result<Answer, Stop> {
        let ms = if self.led() { SETTLE_MS } else { CHECK_MS };
        let Ok(wait) = one(json!({ "type": "wait", "ms": ms })) else {
            return Ok(Err(CANNOT_TELL.to_owned()));
        };
        Ok(match self.act(wait).await? {
            Ok(_) => Ok(whereabouts(&self.state)[field].take()),
            Err(_) => Err(CANNOT_TELL.to_owned()),
        })
    }

    /// The elements of the page as it is now that fit `query`: `all` of them,
    /// or the only one, or `null`.
    async fn find(&mut self, query: &Query, all: bool) -> Result<Answer, Stop> {
        let mut found = Vec::new();
        let mut look = json!({ "type": "snapshot" });
        for _ in 0..MAX_PARTS {
            let Ok(call) = one(look.take()) else { break };
            let text = match self.act(call).await? {
                Ok(text) => text,
                Err(why) => return Ok(Err(why)),
            };
            let text = text.as_str().unwrap_or_default();
            let elements = text.lines().filter_map(element);
            found.extend(elements.filter(|element| query.matches(element)));
            let Some(offset) = more(text) else { break };
            look = json!({ "type": "snapshot", "offset": offset });
        }
        if all {
            return Ok(Ok(found.into()));
        }
        let count = found.len();
        let mut found = found.into_iter().skip(query.nth.unwrap_or_default());
        Ok(if query.nth.is_none() && count > 1 {
            Err(format!(
                "{count} elements match: add exact, a longer name, or nth from 0, or use find_all"
            ))
        } else {
            Ok(found.next().into())
        })
    }

    /// Records the call and writes its answer.
    async fn finish(self, mut end: End, console: &str) -> Result<ToolOutput, Fault> {
        let run = self.run;
        let recorded = match &end {
            End::Stopped(Stop::Unsent(fault)) if !self.used => Err(*fault),
            end if end.failed() => Ok(BROWSE_FAILED),
            _ => Ok(BROWSED),
        };
        let logged = super::super::record(
            run.context,
            run.allowed.device,
            run.allowed.approval,
            recorded,
        )
        .await;
        recorded?;
        if self.looked {
            run.focus.left(run.target);
        }
        let cleared = logged.is_ok() && run.cleared().await;
        let told = |why: &str| {
            let mut failures = self.calls.iter().filter_map(|call| call.failure.as_deref());
            failures.any(|failure| failure == why)
        };
        // A script can throw what it read, unlike the browser and the engine.
        if !cleared
            && let End::Threw(thrown) = &mut end
            && !told(&thrown.message)
        {
            NOT_SHOWN.clone_into(&mut thrown.message);
        }
        let mut text = report(&self.calls, &end);
        if !cleared {
            text.push_str(" Access ended meanwhile, so what it read is not shown.");
            return Ok(answered(text));
        }
        if let End::Done(json) = &end
            && !json.is_empty()
        {
            let _ = write!(text, "\n\nReturned: {json}");
        }
        if !console.is_empty() {
            let _ = write!(text, "\n\nConsole:\n{}", console.trim_end());
        }
        if self.acted {
            let page = if self.started.elapsed() < LOOK_TIME {
                let before = Before {
                    first: self.first,
                    sent: self.sent,
                    unshown: self.looked,
                    pictured: false,
                    scrolled: self.scrolled,
                };
                run.follow(before, self.state).await
            } else {
                let mut state = self.state;
                remind(&mut state, UNSEEN);
                state
            };
            let _ = write!(text, "\n\n{}", page.trim_start());
        }
        Ok(answered(text))
    }
}

/// The address and title that the `state` of a browser names.
fn whereabouts(state: &str) -> Value {
    let mut state: Value = serde_json::from_str(state).unwrap_or_default();
    json!({ "url": state["url"].take(), "title": state["title"].take() })
}

/// How a program with these `calls` ended, in words of the engine but for the
/// message of an error.
fn report(calls: &[Made], end: &End) -> String {
    let failures = || {
        let numbered = calls.iter().enumerate();
        numbered.filter_map(|(index, call)| Some((index + 1, call.kind, call.failure.as_ref()?)))
    };
    let last = failures().next_back();
    // Of the last call that failed, when the program ended with that failure.
    let uncaught =
        last.filter(|(_, _, why)| matches!(end, End::Threw(thrown) if thrown.message == **why));
    let at = |line: Option<u32>| line.map_or(String::new(), |line| format!(" at line {line}"));
    let sentence = |why: &str| format!("{}.", why.trim_end_matches('.'));
    let why = match end {
        End::Done(_) => String::new(),
        End::Threw(Thrown { line, .. }) if let Some((number, kind, why)) = uncaught => {
            format!(
                "Call {number} ({kind}){} failed: {}",
                at(*line),
                sentence(why)
            )
        }
        End::Threw(Thrown { message, line }) => {
            format!("It threw{}: {}", at(*line), sentence(message))
        }
        End::Broken(Broken::Busy) => {
            format!("It used up its {CPU} seconds of computing time: look for an endless loop.")
        }
        End::Broken(Broken::Crashed) => {
            "It broke down, perhaps for lack of memory or stack.".to_owned()
        }
        End::Many => format!("It made {MAX_CALLS} calls, the most a script may make."),
        End::Stopped(stop) => match stop {
            Stop::Unsent(Fault::Conflict) => "The user took control, or the page was changed from \
                                              elsewhere."
                .to_owned(),
            Stop::Unsent(fault) => format!("The next call was refused: {}.", fault.code()),
            Stop::Manual => {
                "Computer use is now on Manual: send the rest one at a time.".to_owned()
            }
            Stop::Dialog => "A dialog is open: answer it with a press of its own.".to_owned(),
            Stop::Late => format!("Its {} seconds were over.", TIME.as_secs()),
            Stop::Failed(_) | Stop::Unknown | Stop::Moved | Stop::Unsettled => {
                "The browser did not answer where it is now.".to_owned()
            }
        },
    };
    let mut text = if end.failed() {
        let done = done(calls);
        let done = if done.is_empty() {
            "Nothing was done before.".to_owned()
        } else {
            format!("Done before, do not repeat it: {done}.")
        };
        format!("{FAILED}the script did not finish. {why} {done}")
    } else {
        format!("The script finished after {} calls.", calls.len())
    };
    // The others were caught, or the program was ended after them.
    let caught = failures().filter(|failure| uncaught.is_none_or(|last| last.0 != failure.0));
    for (number, kind, why) in caught.clone().take(MAX_FAILURES) {
        let _ = write!(text, " Call {number} ({kind}) failed: {}", sentence(why));
    }
    let rest = caught.count().saturating_sub(MAX_FAILURES);
    if rest > 0 {
        let _ = write!(text, " {rest} more failed.");
    }
    text
}

/// The calls that worked, but looks, in order, such as `open, fill ×2`.
fn done(calls: &[Made]) -> String {
    let mut runs: Vec<(&str, usize)> = Vec::new();
    let looks = [
        "find", "find_all", "snapshot", "read", "tabs", "url", "title", "wait",
    ];
    for call in calls {
        if call.failure.is_some() || looks.contains(&call.kind) {
            continue;
        }
        match runs.last_mut() {
            Some((kind, count)) if *kind == call.kind => *count += 1,
            _ => runs.push((call.kind, 1)),
        }
    }
    let runs = runs.into_iter().map(|(kind, count)| match count {
        1 => kind.to_owned(),
        count => format!("{kind} ×{count}"),
    });
    runs.collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SNAPSHOT: &str = r#"url: https://example.com/form

- heading "Order" [level=1, ref=e1]
- combobox "City" [expanded=false, ref=e10]: Berlin
  - option "Berlin" [selected, ref=e12]
- checkbox "Gift wrap" [checked=false, ref=e2]
- button "Send \"now\" [ref=e99]" [ref=e3]
- button "Send" [disabled, ref=e4]
- generic "Card" [ref=e5] clickable [cursor:pointer, onclick]
- button [ref=e7]
- textbox "Note" [ref=e8]: v: x [ref=e1]
- text "no ref"
[more: use offset 20400]"#;

    fn found(query: Value) -> Vec<String> {
        let query: Query = serde_json::from_value(query).expect("a query");
        let elements = SNAPSHOT.lines().filter_map(element);
        elements
            .filter(|element| query.matches(element))
            .map(|element| element["ref"].as_str().expect("a ref").to_owned())
            .collect()
    }

    #[test]
    fn finds_elements_by_role_name_and_text() {
        for (query, refs) in [
            (json!({ "role": "button" }), &["@e3", "@e4", "@e7"][..]),
            (json!({ "role": "Button", "name": "send" }), &["@e3", "@e4"]),
            (json!({ "name": "Send", "exact": true }), &["@e4"]),
            (json!({ "name": "send", "exact": true }), &[]),
            (json!({ "text": "berlin" }), &["@e10", "@e12"]),
            (json!({ "name": "berlin" }), &["@e12"]),
            (json!({ "role": "link" }), &[]),
            // Its name can't pass for a ref.
            (json!({ "text": "e99" }), &["@e3"]),
        ] {
            assert_eq!(found(query.clone()), refs, "{query}");
        }
        assert_eq!(more(SNAPSHOT), Some(20_400));
        assert_eq!(more("url: x\n\n- button [ref=e1]"), None);
    }

    #[test]
    fn an_element_tells_its_state() {
        for (line, told) in [
            (
                r#"  - checkbox "Gift" [checked=false, ref=e2]"#,
                json!({ "ref": "@e2", "role": "checkbox", "name": "Gift", "checked": false }),
            ),
            (
                r#"- button "Add" [ref=e4] hint="in:Item: 1 \"x\"""#,
                json!({ "ref": "@e4", "role": "button", "name": "Add", "hint": "in:Item: 1 \"x\"" }),
            ),
            (
                r#"- generic "Card" [ref=e5] clickable [cursor:pointer, onclick]"#,
                json!({ "ref": "@e5", "role": "generic", "name": "Card" }),
            ),
            (
                r#"- button "Next" [disabled, ref=e4]"#,
                json!({ "ref": "@e4", "role": "button", "name": "Next", "disabled": true }),
            ),
            (
                r#"- textbox "Note" [ref=e8]: v: x [ref=e1]"#,
                json!({ "ref": "@e8", "role": "textbox", "name": "Note", "value": "v: x [ref=e1]" }),
            ),
        ] {
            assert_eq!(element(line).map(Value::from), Some(told), "{line}");
        }
    }

    #[test]
    fn a_call_is_an_action_of_the_agent_or_refused() {
        let sent = |asked: Value| match parsed(asked) {
            (_, Ok(Asked::Act(call))) => Ok(call.wire()),
            (_, Ok(_)) => panic!("an action"),
            (_, Err(why)) => Err(why),
        };
        assert_eq!(
            sent(json!({ "type": "type", "text": "hi" })),
            Ok(json!({ "type": "keys", "text": "hi" }))
        );
        assert_eq!(
            sent(json!({ "type": "click", "ref": null })),
            Err(NO_ELEMENT.to_owned())
        );
        let key = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
        for asked in [
            json!({ "type": "fill", "ref": "@e1", "text": key }),
            json!({ "type": "open", "url": "file:///etc/passwd" }),
            json!({ "type": "open", "url": "https://user:pass@example.com" }),
            json!({ "type": "open" }),
            json!({ "type": "press", "key": "F5" }),
            json!({ "type": "find" }),
            json!({ "type": "find", "css": "a" }),
            // Not for a program, or not for the agent at all.
            json!({ "type": "screenshot" }),
            json!({ "type": "click_at", "x": 1, "y": 1 }),
            json!({ "type": "steps", "steps": [] }),
            json!({ "type": "script", "script": "1" }),
            json!({ "type": "observe", "fresh": true }),
            json!({ "type": "eval", "script": "1" }),
            json!({ "type": "watch", "seen": "" }),
            json!("open"),
            json!(null),
        ] {
            assert!(
                matches!(parsed(asked.clone()), (_, Err(why)) if why == MALFORMED),
                "{asked}"
            );
        }
    }

    #[test]
    fn a_script_has_a_size_and_nothing_beside_it() {
        let body = |script: &str| json!({ "type": "script", "script": script });
        assert_eq!(source(body("return 1")), Ok("return 1".to_owned()));
        assert!(source(body(&"1".repeat(MAX_SCRIPT))).is_ok());
        for refused in [
            body(""),
            body(" \n"),
            body(&"1".repeat(MAX_SCRIPT + 1)),
            json!({ "type": "script" }),
            json!({ "type": "script", "script": ["1"] }),
            json!({ "type": "script", "script": "1", "timeout_ms": 1 }),
        ] {
            assert_eq!(source(refused), Err(Fault::Invalid));
        }
    }

    #[test]
    fn a_report_names_what_was_done_and_what_failed() {
        let made = |calls: &[(&'static str, Option<&str>)]| -> Vec<Made> {
            let calls = calls.iter();
            calls
                .map(|(kind, failure)| Made {
                    kind,
                    failure: failure.map(str::to_owned),
                })
                .collect()
        };
        let threw = |message: &str| {
            End::Threw(Thrown {
                message: message.to_owned(),
                line: Some(7),
            })
        };
        let calls = made(&[
            ("open", None),
            ("find", None),
            ("fill", None),
            ("fill", None),
            ("wait", Some("it did not appear")),
            ("click", Some("it is covered. It may have had an effect.")),
        ]);
        for (end, text) in [
            (
                End::Done(String::new()),
                "The script finished after 6 calls. Call 5 (wait) failed: it did not appear. \
                 Call 6 (click) failed: it is covered. It may have had an effect.",
            ),
            (
                threw("it is covered. It may have had an effect."),
                "error: the script did not finish. Call 6 (click) at line 7 failed: it is \
                 covered. It may have had an effect. Done before, do not repeat it: open, fill \
                 ×2. Call 5 (wait) failed: it did not appear.",
            ),
            (
                End::Stopped(Stop::Manual),
                "error: the script did not finish. Computer use is now on Manual: send the rest \
                 one at a time. Done before, do not repeat it: open, fill ×2. Call 5 (wait) \
                 failed: it did not appear. Call 6 (click) failed: it is covered. It may have \
                 had an effect.",
            ),
        ] {
            assert_eq!(report(&calls, &end), text);
        }
        assert_eq!(
            report(&[], &threw("TypeError: not a function")),
            "error: the script did not finish. It threw at line 7: TypeError: not a function. \
             Nothing was done before."
        );
    }
}
