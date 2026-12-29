//! `/secrets {"op":"login"}`: one call that signs in on the page open in the
//! default browser, step by step: find the fields, fill them, submit them,
//! and look at what the site made of it.
//!
//! It adds no permission of its own. Every look is an ordinary `/browser`
//! snapshot, and every step is a request like one the bot makes itself, with
//! its own lookup, trust, card, decision, dispatch, and record. What the user
//! allowed for one step counts for the later ones only if they said so on its
//! card, and never for another site. In a channel conversation, which has no
//! cards, a step that needs one is refused.
//!
//! The fields may be in a frame of the page. Then its origin, not that of the
//! page, is the one looked up, asked for and recorded.
//!
//! On one site each kind of field is filled at most once, so a call has at
//! most three steps and never repeats a value the site did not take.
//!
//! The answer is `{"status","next"}` with fixed text only, then the page as
//! the last snapshot showed it. Why a login or a browser failed is never told.

use std::sync::Arc;

use serde::Serialize;
use serde_json::{Value, json};
use url::Url;

use super::super::browser::{self, walls};
use super::super::focus::{self, DirectTarget};
use super::{Caller, Context, Focus, Form, Pick, Source, can_auto, private_browser, recorded};
use crate::Fault;
use crate::nodes::browser::{Private, Target};
use crate::vault::{self, Item, Role};

const SNAPSHOT: &str = r#"{"type":"snapshot"}"#;
/// Starts the answer of a look that failed.
const FAILED: &str = "error: ";
const MANUAL: &str = "error: invalid. Nothing was sent. Computer use is on Manual, where the user \
                      approves each browser action: take a snapshot, then use op request with \
                      targets from it.";
const SCHEDULED: &str = "error: forbidden. Nothing was sent. A scheduled prompt can only use one \
                         explicit saved login: take a snapshot, then use op request with its \
                         item_id.";
/// Longest title of a card, in characters.
const MAX_TITLE: usize = 120;

/// An input of the page that a sign-in fills.
struct Input {
    role: Role,
    target: String,
    /// Its unambiguous HTML name, if it has one.
    name: Option<String>,
}

/// What a look showed.
#[derive(Default)]
struct Page {
    /// The snapshot as the bot may see it.
    text: String,
    /// The origin of the page itself.
    site: Option<String>,
    /// That of the document with the inputs, the page or a frame in it.
    origin: Option<String>,
    inputs: Vec<Input>,
    /// The browser can submit these inputs.
    submit: bool,
}

/// Why a call ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Advanced,
    /// With what the user has to do.
    NeedsUser(&'static str),
    Rejected,
    Moved,
    Filled,
    NoFields,
    Cancelled,
    Expired,
    Failed,
    /// No look at the page before anything was entered.
    Unread,
    /// Nor after a step.
    Unseen,
}

impl Stop {
    /// The status, and what the bot should do next.
    fn told(self) -> (&'static str, &'static str) {
        match self {
            Self::Advanced => (
                "advanced",
                "No sign-in fields are left, which does not prove that you are signed in: check \
                 the page. If it asks how to verify, click the way that fits and call login \
                 again.",
            ),
            Self::NeedsUser(notice) => ("needs_user", notice),
            Self::Rejected => (
                "rejected",
                "The site asks for the same again, so it did not accept it: do not retry, tell \
                 the user, who may choose another login or take control.",
            ),
            Self::Moved => (
                "moved",
                "The browser is on another site now, as it often is after a sign-in that worked: \
                 check whether the page shows you signed in. Call login again only if it is a \
                 sign-in page of a site the user expects.",
            ),
            Self::Filled => (
                "filled",
                "The values are filled in but not submitted: take a snapshot if none follows and \
                 click the verified sign-in control, but do not fill them again.",
            ),
            Self::NoFields => (
                "no_fields",
                "No clear sign-in fields here: look at the page. If it asks how to verify, click \
                 the way that fits and call login again; for an unusual form use op request with \
                 targets from a snapshot.",
            ),
            Self::Cancelled => (
                "cancelled",
                "The user declined: stop signing in and do not work around it.",
            ),
            Self::Expired => (
                "expired",
                "The user did not answer: stop signing in, do not work around it, and say so.",
            ),
            Self::Failed => (
                "failed",
                "This step could not be entered, or what came of it is unknown: stop, do not \
                 retry or work around it, and tell the user.",
            ),
            Self::Unread => (
                "failed",
                "The page could not be read and nothing was entered: settle what it says, then \
                 call login again.",
            ),
            Self::Unseen => (
                "failed",
                "A step was submitted, but the page after it could not be read: do not enter it \
                 again, take a snapshot.",
            ),
        }
    }

    fn answer(self, page: Option<Page>) -> Result<String, Fault> {
        #[derive(Serialize)]
        struct Answer {
            status: &'static str,
            next: &'static str,
        }
        let (status, next) = self.told();
        let mut text =
            serde_json::to_string(&Answer { status, next }).map_err(|_| Fault::Unavailable)?;
        if let Some(page) = page {
            text.push_str("\n\n");
            text.push_str(&page.text);
        }
        Ok(text)
    }
}

/// What a sign-in does so far.
#[derive(Default)]
struct Progress {
    /// The origin of the page the last submitted step was on.
    site: Option<String>,
    /// That of the document it filled.
    origin: Option<String>,
    /// What they filled.
    entered: Vec<Role>,
}

impl Progress {
    /// Why `page` keeps the sign-in from going on, whatever its fields.
    fn blocked(&self, page: &Page) -> Option<Stop> {
        if page.text.starts_with(FAILED) {
            return Some(if self.entered.is_empty() {
                Stop::Unread
            } else {
                Stop::Unseen
            });
        }
        if let Some(notice) = walls::noted(&page.text) {
            return Some(Stop::NeedsUser(notice));
        }
        let differ = |before: &Option<String>, now: &Option<String>| {
            before
                .as_ref()
                .zip(now.as_ref())
                .is_some_and(|(a, b)| a != b)
        };
        // A frame that is gone, for now or for good, has not moved the page.
        let moved = differ(&self.site, &page.site)
            || (!page.inputs.is_empty() && differ(&self.origin, &page.origin));
        moved.then_some(Stop::Moved)
    }

    /// The inputs of `page` that the next step fills.
    fn next<'a>(&self, page: &'a Page) -> Result<Vec<&'a Input>, Stop> {
        if let Some(stop) = self.blocked(page) {
            return Err(stop);
        }
        let inputs = &page.inputs;
        if inputs.is_empty() {
            return Err(if self.entered.is_empty() {
                Stop::NoFields
            } else {
                Stop::Advanced
            });
        }
        // Two of a kind may be a registration or a new password.
        let twice = |(index, input): (usize, &Input)| {
            inputs[..index].iter().any(|other| other.role == input.role)
        };
        if inputs.iter().enumerate().any(twice) {
            return Err(Stop::NoFields);
        }
        // A site may keep showing what an earlier step filled.
        let step: Vec<_> = inputs
            .iter()
            .filter(|input| !self.entered.contains(&input.role))
            .collect();
        if step.is_empty() {
            Err(Stop::Rejected)
        } else if step.len() > 1 && step.iter().any(|input| input.role == Role::Otp) {
            // A code is its own step. Submitting the rest without it would
            // fail, and which of them the site wants is not clear.
            Err(Stop::NoFields)
        } else {
            Ok(step)
        }
    }

    /// Whether `page` may still change by itself: it could not be read, asks
    /// for what was just submitted, or has nothing yet after a username.
    fn pending(&self, page: &Page) -> bool {
        match self.next(page) {
            Err(Stop::Rejected | Stop::Unseen) => true,
            Err(Stop::Advanced) => self.entered == [Role::Username],
            _ => false,
        }
    }
}

/// Runs the sign-in of the page open now. A fault only when nothing was
/// submitted yet.
pub(super) async fn run(
    context: &Context<'_>,
    focus: &Focus,
    caller: Caller,
    source: Source,
    account: Option<String>,
    choose_login: bool,
) -> Result<String, Fault> {
    if source == Source::Schedule {
        return Ok(SCHEDULED.to_owned());
    }
    // Neither a choice nor the way out on Manual exists without a card.
    if source == Source::Channel && (choose_login || !can_auto(context).await?) {
        return Err(Fault::Forbidden);
    }
    if !can_auto(context).await? {
        return Ok(MANUAL.to_owned());
    }
    let mut progress = Progress::default();
    let mut page = look(context, focus, caller.epoch).await?;
    loop {
        let step = match progress.next(&page) {
            Ok(step) => step,
            Err(stop) => return stop.answer(Some(page)),
        };
        let origin = page.origin.clone().ok_or(Fault::Unavailable)?;
        let outcome = async {
            let items = vault::eligible(context.pool, caller.bot, &origin, caller.epoch).await?;
            let site = page.site.as_deref();
            let account = account.clone();
            let form = form(caller, &origin, site, &step, &items, account, page.submit)?;
            // The user chooses once if they let that count for the next steps.
            let pick = match choose_login {
                false => Pick::IfNeeded,
                true if progress.entered.is_empty() => Pick::Now,
                true => Pick::OncePerSignIn,
            };
            Box::pin(recorded(context, focus, source, Arc::new(form), pick)).await
        };
        let stop = match outcome.await {
            Ok("submitted") => None,
            Ok("filled") => Some(Stop::Filled),
            Ok("cancelled") => Some(Stop::Cancelled),
            Ok("expired") => Some(Stop::Expired),
            Err(fault) if progress.entered.is_empty() => return Err(fault),
            Ok(_) | Err(_) => Some(Stop::Failed),
        };
        if matches!(stop, None | Some(Stop::Filled)) {
            progress.entered.extend(step.iter().map(|input| input.role));
            progress.site.clone_from(&page.site);
            progress.origin = Some(origin);
        }
        match stop {
            None => match reaction(context, focus, caller.epoch, &progress).await {
                Some(after) => page = after,
                None => return Stop::Unseen.answer(None),
            },
            Some(Stop::Filled) => {
                // Shows the control to click, unless the fill itself led on.
                let page = look(context, focus, caller.epoch)
                    .await
                    .ok()
                    .filter(|page| !page.text.starts_with(FAILED));
                let stop = page.as_ref().and_then(|page| progress.blocked(page));
                return stop.unwrap_or(Stop::Filled).answer(page);
            }
            Some(stop) => return stop.answer(None),
        }
    }
}

/// A snapshot as the bot takes one, with every check and record of it.
async fn look(context: &Context<'_>, focus: &Focus, epoch: i64) -> Result<Page, Fault> {
    let output = Box::pin(browser::execute(context, focus, None, SNAPSHOT)).await?;
    let read = |origin: &str, direct: &[DirectTarget], submit| Page {
        text: String::new(),
        site: None,
        origin: Some(origin.to_owned()),
        inputs: direct
            .iter()
            .filter_map(|input| {
                Some(Input {
                    role: input.role?,
                    target: input.target().to_owned(),
                    name: input.name.clone(),
                })
            })
            .collect(),
        submit,
    };
    let page = if output.text.starts_with(FAILED) {
        Page::default()
    } else {
        focus.direct_inputs(epoch, read).unwrap_or_default()
    };
    Ok(Page {
        site: focus::site(&output.text),
        text: output.text,
        ..page
    })
}

/// The page once it reacted to a submitted step, or as it is after a few
/// looks; `None` when it may no longer be seen.
async fn reaction(
    context: &Context<'_>,
    focus: &Focus,
    epoch: i64,
    progress: &Progress,
) -> Option<Page> {
    let mut seen = None;
    for wait in [
        json!({ "type": "wait", "load": "networkidle", "timeout_ms": 5000 }),
        json!({ "type": "wait", "ms": 2000 }),
        json!({ "type": "wait", "ms": 4000 }),
    ] {
        // Only time passes here. The look after it waits for a user who took
        // control, and it fails for whatever else kept this from being sent.
        let _ = pause(context, wait).await;
        let page = look(context, focus, epoch).await.ok()?;
        let pending = progress.pending(&page);
        seen = Some(page);
        if !pending {
            break;
        }
    }
    seen
}

/// Sends `wait`, which shows nothing and is no event, under the locks that
/// prove the private turn: after a step the profile is protected.
async fn pause(context: &Context<'_>, wait: Value) -> Result<(), Fault> {
    let (pool, device) = (context.pool, context.device);
    if !can_auto(context).await? {
        return Err(Fault::Forbidden);
    }
    super::super::active(context, device).await?;
    let access = context
        .nodes
        .check_browser(pool, Target::Default, context.bot)
        .await?;
    let mut tx = pool.begin().await?;
    private_browser(context, &mut tx, device, access.epoch).await?;
    let private = Some(Private { tx });
    let used = std::future::ready(());
    let sent = context
        .nodes
        .browser(pool, device, access, wait, private, used);
    Box::pin(sent).await.map(drop)
}

/// The request for `step` at `origin`, titled from its host alone and, where
/// that is a frame's, the host of the page at `site`.
fn form(
    caller: Caller,
    origin: &str,
    site: Option<&str>,
    step: &[&Input],
    items: &[Item],
    account: Option<String>,
    submit: bool,
) -> Result<Form, Fault> {
    let url = Url::parse(origin).map_err(|_| Fault::Invalid)?;
    let around = site.and_then(|site| Url::parse(site).ok());
    let host = url.host_str().ok_or(Fault::Invalid)?;
    let around = around
        .as_ref()
        .and_then(Url::host_str)
        .filter(|around| *around != host);
    let title = around
        .map(|around| format!("Sign in to {host} on {around}"))
        .into_iter()
        .chain([format!("Sign in to {host}")])
        .find(|title| title.chars().count() <= MAX_TITLE)
        .unwrap_or_else(|| "Sign in".to_owned());
    let fields = fields(step, items)
        .into_iter()
        .zip(step)
        .map(|((id, kind), input)| super::Input {
            id: id.to_owned(),
            label: label(input.role).to_owned(),
            kind: kind.to_owned(),
            target: input.target.clone(),
        })
        .collect();
    let mut form = Form::new(
        caller,
        origin.to_owned(),
        title,
        fields,
        false,
        account,
        None,
    )?;
    form.submits = submit;
    Ok(form)
}

fn label(role: Role) -> &'static str {
    match role {
        Role::Username => "Username or email",
        Role::Password => "Password",
        Role::Otp => "One-time code",
    }
}

/// The ID and kind of each field of `step`. A saved item is only offered for
/// the very ones it has, so take them from the site's items where those that
/// have the whole step agree, else the usual ones. A live login goes by role.
fn fields<'a>(step: &[&Input], items: &'a [Item]) -> Vec<(&'a str, &'a str)> {
    let mut saved = items.iter().filter_map(|item| {
        step.iter()
            .map(|input| stored(input, item))
            .collect::<Option<Vec<_>>>()
    });
    if let Some(first) = saved.next()
        && saved.all(|other| other == first)
    {
        return first;
    }
    step.iter()
        .map(|input| match input.role {
            Role::Username => ("username", "text"),
            Role::Password => ("password", "password"),
            Role::Otp => ("otp", "otp"),
        })
        .collect()
}

/// The field of `item` for `input`: the one with the input's own name, which
/// alone may be used without asking, or the only one of its role.
fn stored<'a>(input: &Input, item: &'a Item) -> Option<(&'a str, &'a str)> {
    let mut fields = item
        .fields
        .iter()
        .filter(|field| Role::requested(field) == Some(input.role));
    let named = fields
        .clone()
        .find(|field| input.name.as_ref() == Some(&field.id));
    let field = match named {
        Some(field) => field,
        None => fields.next().filter(|_| fields.next().is_none())?,
    };
    Some((&field.id, &field.kind))
}

#[cfg(test)]
mod tests;
