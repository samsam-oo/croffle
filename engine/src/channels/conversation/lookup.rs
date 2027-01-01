//! What the AI may ask for about the place of its question while it writes an
//! answer ([`Lookups`]), and without the app's tools ([`super::app`]) nothing
//! else:
//!
//! - what the answer may quote, as it is by then ([`ACTION`]). It names
//!   nothing: such a lookup is the same read as the one before the run
//!   ([`Source::read`]), with the same place, people, and limits, and never
//!   has the MEMORY or the USER profile;
//! - older messages of the same place from the platform itself
//!   ([`history::read`]), where the rules turn on `platform_history`. It
//!   names messages, times, and words, never a place: that is always the
//!   thread the message was written in, else its channel or direct message
//!   ([`target`]).
//!
//! Neither is there for a webhook event, which has no place.

use serde_json::json;
use tokio::sync::mpsc;

use super::context::{Context, Source};
use super::typing::{Step, Typing};
use super::{UNTRUSTED, guard, registry};
use crate::Fault;
use crate::ai::lookup::{ACTION, Request, Requests};
use crate::channels::history::{self, Target};

/// Most lookups that get the context, for one answer and all its runs.
const MAX_CONTEXTS: usize = 2;
/// Most tries to read from the platform, failed ones included, for the same.
const MAX_READS: usize = 4;

/// The lookups of one answer.
pub(super) struct Lookups {
    /// Whether there is [`ACTION`].
    context: bool,
    /// The platform to read older messages from, if that is allowed.
    platform: Option<&'static str>,
    contexts: usize,
    reads: usize,
}

impl Lookups {
    /// Those for the answer of `source`. The context only on Slack, where
    /// the rules let an answer quote what is said meanwhile. Older messages
    /// of a thread only for an answer that stays in that thread.
    pub(super) fn new(source: &Source<'_>) -> Self {
        let Source { c, m, rules, .. } = *source;
        let quotes = rules.context > 0;
        let confined = m
            .thread
            .as_deref()
            .is_none_or(|thread| stays(source, thread));
        let platform = match c.config.provider.as_str() {
            "slack" => Some("slack"),
            "discord" => Some("discord"),
            _ => None,
        };
        Self {
            context: quotes && rules.live_updates && platform == Some("slack"),
            platform: platform.filter(|_| quotes && rules.platform_history && confined),
            contexts: MAX_CONTEXTS,
            reads: MAX_READS,
        }
    }

    pub(super) fn context(&self) -> bool {
        self.context
    }

    /// Whether older messages can be read from the platform.
    pub(super) fn platform(&self) -> bool {
        self.platform.is_some()
    }

    /// What a run asks through, `None` if it may not ask at all.
    pub(super) fn requests(&self, sender: mpsc::Sender<Request>) -> Option<Requests> {
        (self.context || self.platform())
            .then(|| Requests::new(sender, self.platform, self.context))
    }

    /// Answers `request` with [`UNTRUSTED`] on the first line and one JSON
    /// object on the second. After a lookup of the context, `known` is that
    /// context, as the run has read it. Fails, and with it the run, once the
    /// connection changed or was turned off.
    pub(super) async fn serve(
        &mut self,
        source: &Source<'_>,
        typing: &Typing,
        known: &mut Context,
        request: Request,
    ) -> Result<(), Fault> {
        let Request { action, reply } = request;
        if action != ACTION {
            let read = self.read(source, typing, &action).await;
            if read.is_err() {
                // Whatever the platform said, it may not matter any more.
                still(source).await?;
            }
            // Fails, here and below, only when the run no longer waits.
            let _ = reply.send(read);
            return Ok(());
        }
        if !self.context || self.contexts == 0 {
            let _ = reply.send(Err(Fault::Limited));
            return Ok(());
        }
        typing.step(Step::Lookup);
        let read = match source.read().await {
            Ok(later) => quote(&later).map(|text| (text, later)),
            Err(Fault::Unavailable) => Err(Fault::Unavailable),
            Err(fault) => return Err(fault),
        };
        match read {
            Ok((text, later)) => {
                if reply.send(Ok(text)).is_ok() {
                    self.contexts -= 1;
                    *known = later;
                }
            }
            Err(fault) => {
                typing.step(Step::LookupFailed);
                let _ = reply.send(Err(fault));
            }
        }
        typing.step(Step::Answer);
        Ok(())
    }

    /// Serves an app-tool request that names no channel through the same
    /// scoped, bounded lookup path.
    pub(super) async fn action(
        &mut self,
        source: &Source<'_>,
        typing: &Typing,
        action: &str,
    ) -> Result<String, Fault> {
        if action != ACTION {
            let read = self.read(source, typing, action).await;
            if read.is_err() {
                still(source).await?;
            }
            return read;
        }
        if !self.context || self.contexts == 0 {
            return Err(Fault::Limited);
        }
        typing.step(Step::Lookup);
        let read = source.read().await.and_then(|later| quote(&later));
        if read.is_err() {
            typing.step(Step::LookupFailed);
        } else {
            self.contexts -= 1;
        }
        typing.step(Step::Answer);
        read
    }

    /// The messages that `action` asks the platform for. Each call counts,
    /// also one that is refused; `Limited` past [`MAX_READS`].
    async fn read(
        &mut self,
        source: &Source<'_>,
        typing: &Typing,
        action: &str,
    ) -> Result<String, Fault> {
        let platform = self.platform.ok_or(Fault::Forbidden)?;
        self.reads = self.reads.checked_sub(1).ok_or(Fault::Limited)?;
        let query = history::parse_action(platform, action)?;
        let target = target(source, &query.op)?;
        typing.step(Step::Lookup);
        let read = match history::read(source.pool, source.c, target, &query).await {
            Err(_) if query.op == "thread" && unopened(source, target).await => Ok(json!({
                "messages": [], "next_cursor": null, "partial": false, "direction": "older",
            })),
            read => read,
        };
        let read = read.and_then(|page| untrusted(&page));
        if read.is_err() {
            typing.step(Step::LookupFailed);
        }
        typing.step(Step::Answer);
        read
    }
}

/// Fails if the connection of `source` changed or was turned off.
async fn still(source: &Source<'_>) -> Result<(), Fault> {
    match registry::current(source.pool, source.c).await {
        Err(Fault::Unavailable) => Ok(()),
        current => current,
    }
}

/// Whether the thread below the message of `source` is not there because the
/// answer has yet to open it. Discord answers a read of it like an outage, so
/// the message itself has to tell.
async fn unopened(source: &Source<'_>, target: Target<'_>) -> bool {
    if source.opens.is_none() {
        return false;
    }
    let id = source.m.id.as_str();
    let room = Target {
        thread: None,
        ..target
    };
    let fields = json!({ "message": id });
    let Ok(query) = history::parse(&source.c.config.provider, "message", fields) else {
        return false;
    };
    history::read(source.pool, source.c, room, &query)
        .await
        .is_ok_and(|page| {
            page["messages"][0]["id"] == id && page["messages"][0]["thread"].is_null()
        })
}

/// Whether the answer of `source` is seen in `thread` alone.
fn stays(source: &Source<'_>, thread: &str) -> bool {
    source.thread == Some(thread) && !source.rules.broadcast
}

/// Where `op` reads: where the message was written, not where its answer
/// goes. Outside threads `thread` is the one below the message itself,
/// `Forbidden` unless the answer stays there.
fn target<'a>(source: &Source<'a>, op: &str) -> Result<Target<'a>, Fault> {
    let m = source.m;
    let thread = match m.thread.as_deref() {
        None if op == "thread" => {
            if !stays(source, &m.id) {
                return Err(Fault::Forbidden);
            }
            Some(m.id.as_str())
        }
        thread => thread,
    };
    Ok(Target {
        room: &m.room,
        thread,
        direct: m.dm.then_some(m.sender.as_str()),
        // One that the answer opens is no thread the person was in.
        in_thread: m
            .thread
            .as_deref()
            .is_some_and(|thread| stays(source, thread)),
    })
}

pub(super) fn quote(context: &Context) -> Result<String, Fault> {
    let mut data = json!({});
    context.fill(&mut data);
    untrusted(&data)
}

fn untrusted(data: &serde_json::Value) -> Result<String, Fault> {
    let text = format!("{UNTRUSTED}\n{data}");
    guard::check(&text)?;
    Ok(text)
}
