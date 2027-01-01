//! App tools in an automatic channel answer, on its channel-only chat turn.
//!
//! Whoever or whatever sent the message, a person, another bot, or a webhook,
//! its turn gets what the bot may do in the user's private chat of the app,
//! under the same grants and approvals, `/manage`
//! ([`tools::manage::execute_channel`]) included. A `/discord` or `/slack`
//! request that names a channel runs as in the app ([`as_in_app`]); without
//! one it is about the place of the question ([`destination`]), whose older
//! messages are read through [`Lookups`](super::lookup::Lookups). Pictures,
//! of `/images` or drawn by the model itself, are posted there, too; one the
//! model could not draw or that was not posted is mentioned at the end of the
//! answer with the reason ([`Loss`]). What the
//! connection withholds of MEMORY and USER no other action reads
//! ([`scoped_documents`], [`recalls`]).
//!
//! The event of an incoming webhook has no such place: a request has to name
//! its channel, and a picture has nowhere to go: `/images` tells the bot so.
//!
//! What a paired device has to decide is decided there and never by a
//! message: while any approval waits, one fixed [`notice`] says so in the
//! conversation, without naming the request.
//!
//! A turn no person asked for counts against the limit of its connection
//! ([`Turn::start`]).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::pin::{Pin, pin};
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::context::{Context, Source};

use super::commands::{self, Operation};
use super::registry;
use super::typing::{Step, Typing, WAIT};
use crate::ai::tools::Loss;
use crate::ai::{ChannelPrompt, Piece, silence, tools};
use crate::chat::channel::Turn;
use crate::chat::runaway::{Limits, Verdict};
use crate::documents::Unique;
use crate::http::AppState;
use crate::images::Picture;
use crate::{Fault, guard};

/// What [`notice`] posts, in Korean for a message with Hangul in it.
const NOTICE: &str = "This needs an OK in the Croffle app. Open Croffle on a paired device to \
continue; I'll wait here.";
const NOTICE_KOREAN: &str = "Croffle 앱에서 확인이 필요해요. 페어링된 기기에서 Croffle을 열어 \
계속해 주세요. 여기서 기다릴게요.";
/// Longest an answer waits for another turn of its chat, such as the one that
/// follows a background command.
const BUSY: Duration = Duration::from_secs(120);

/// What a run wrote and did.
pub(super) struct Answer {
    pub(super) text: String,
    /// Whether it did anything that must not be done again.
    pub(super) acted: bool,
    /// Whether it posted pictures, which can be an answer without a text.
    pub(super) pictured: bool,
    /// Whether the bot chose to give no answer; `text` is then empty.
    pub(super) silent: bool,
}

/// Runs one provider attempt sequence. Text before a tool call is working
/// text, not a channel reply. `None` requests the one permitted refresh.
pub(super) async fn run(
    state: &AppState,
    source: &Source<'_>,
    prompt: ChannelPrompt<'_>,
    refresh: Option<&Context>,
    lookups: &mut super::lookup::Lookups,

    typing: &Typing,
) -> Result<Option<Answer>, Fault> {
    let lease = begin(state, source).await?;
    // With a tool call in it, too large for the futures around it.
    let run = run_leased(state, source, prompt, refresh, lookups, typing, &lease);
    let result = Box::pin(run).await;
    lease
        .finish(result.as_ref().map(|_| ()).map_err(|fault| *fault))
        .await?;
    result
}

/// Starts the turn once no other runs in its chat, waiting up to [`BUSY`].
async fn begin(state: &AppState, source: &Source<'_>) -> Result<Turn, Fault> {
    let Source { c, m, turn, .. } = *source;
    let automatic = (m.automated() || c.config.provider == "incoming").then_some(c.id.as_str());
    let (owner, session) = (c.config.owner, turn.place.session_id);
    let until = Instant::now() + BUSY;
    loop {
        match Turn::start(state, c.sponsor, owner, session, automatic).await {
            Err(Fault::Conflict) if Instant::now() < until => {
                registry::current(source.pool, c).await?;
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            started => return started,
        }
    }
}

/// Where a request without a channel goes; `None` for a webhook event.
fn destination(source: &Source<'_>) -> Option<tools::PlatformDestination> {
    let Source {
        c,
        m,
        thread,
        ref opens,
        ..
    } = *source;
    (c.config.provider != "incoming").then(|| tools::PlatformDestination {
        provider: c.config.provider.clone(),
        connection_id: c.id.clone(),
        channel: m.room.clone(),
        thread: thread.map(str::to_owned),
        incoming_thread: m.thread.clone(),
        message: m.id.clone(),
        dm: m.dm,
        opens: opens.clone(),
    })
}

/// Whether the message has Hangul in it, so that croffle's own words to its
/// sender are Korean.
fn korean(source: &Source<'_>) -> bool {
    source.m.text.chars().any(|c| matches!(c, '가'..='힣'))
}

/// The `/discord` or `/slack` request `action` as the app would run it, or
/// `None` where it means the place of the question. It is the app's if it
/// names a `channel` or is about none: lists, permissions, and the raw API.
/// One that says no `connection_id` then means the connection of the
/// question, on that platform; lists show every connection.
fn as_in_app<'a>(source: &Source<'_>, action: &'a str) -> Option<Cow<'a, str>> {
    let (verb, body) = action.split_once(char::is_whitespace)?;
    if !matches!(verb, "/discord" | "/slack") {
        return None;
    }
    // A malformed one is refused where it runs.
    let Ok(Unique(Value::Object(mut request))) = serde_json::from_str(body) else {
        return None;
    };
    let op = request.get("op")?.as_str()?;
    let lists = matches!(op, "connections" | "channels" | "permissions");
    if !lists && op != "api" && !request.contains_key("channel") {
        return None;
    }
    let own = verb.strip_prefix('/') == Some(source.c.config.provider.as_str());
    if lists || !own || request.contains_key("connection_id") {
        return Some(action.into());
    }
    request.insert("connection_id".to_owned(), source.c.id.as_str().into());
    Some(format!("{verb} {}", Value::Object(request)).into())
}

/// Recognizes read-only platform history requests so their destination and
/// limits stay scoped to this channel conversation.
fn scoped_history(source: &Source<'_>, action: &str) -> bool {
    let Some((verb, body)) = action.split_once(char::is_whitespace) else {
        return false;
    };
    if verb.strip_prefix('/') != Some(source.c.config.provider.as_str()) {
        return false;
    }
    let Ok(request) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    matches!(
        request.get("op").and_then(serde_json::Value::as_str),
        Some("history" | "thread" | "message" | "around" | "search")
    )
}

/// Whether `action` reads a skill or built-in guide, by name or ID: it
/// changes nothing, so an answer may still start over after it.
fn reads_skill(action: &str) -> bool {
    let Some(("/skill", body)) = action.split_once(char::is_whitespace) else {
        return false;
    };
    serde_json::from_str::<Value>(body).is_ok_and(|request| request["op"] == "read")
}

/// Whether `action` looks through the user's private chats or the bot's
/// notes: no card stands between a sender and these.
fn recalls(action: &str) -> bool {
    let Some((verb, body)) = action.split_once(char::is_whitespace) else {
        return false;
    };
    let private: &[&str] = match verb {
        "/history" => &["recall"],
        "/manage" => &["chats", "history"],
        "/notify" => &["list"],
        _ => return false,
    };
    serde_json::from_str::<Value>(body)
        .is_ok_and(|request| private.iter().any(|op| request["op"] == *op))
}

/// Whether the sender of the question gets both MEMORY and USER.
fn shares_memory(source: &Source<'_>) -> bool {
    super::memory::shared(source.c, source.m, source.rules) == (true, true)
}

/// Without platform history, a request that names no channel may inspect only
/// the files attached to the message being answered.
fn readable_file_request(
    source: &Source<'_>,
    action: &str,
    platform_history: bool,
) -> Result<(), Fault> {
    let Some((verb, body)) = action.split_once(char::is_whitespace) else {
        return Ok(());
    };
    if verb.strip_prefix('/') != Some(source.c.config.provider.as_str()) {
        return Ok(());
    }
    let request: serde_json::Value = serde_json::from_str(body).map_err(|_| Fault::Invalid)?;
    if request.get("op").and_then(serde_json::Value::as_str) != Some("read_file") {
        return Ok(());
    }
    if platform_history
        || request
            .get("message")
            .and_then(serde_json::Value::as_str)
            .is_none_or(|message| message == source.m.id)
    {
        Ok(())
    } else {
        Err(Fault::Forbidden)
    }
}

/// Canonical request identity for a write, used to avoid replaying the same
/// platform side effect, or asking a device for the same change, twice in one
/// automatic answer.
fn write_key(action: &str) -> Option<String> {
    let (verb, body) = action.split_once(char::is_whitespace)?;
    let request: serde_json::Value = serde_json::from_str(body).ok()?;
    if verb == "/images" {
        return Some(format!("{verb} {request}"));
    }
    let op = request.get("op")?.as_str()?;
    let writes = match verb {
        "/manage" => tools::manage::changes(action),
        "/discord" | "/slack" => matches!(
            op,
            "upload" | "rich" | "edit" | "delete" | "pin" | "unpin" | "link" | "api"
        ),
        _ => false,
    };
    writes.then(|| format!("{verb} {request}"))
}

/// `Conflict` for a write that is already among the `writes` of the answer.
fn once(writes: &mut HashSet<String>, action: &str) -> Result<(), Fault> {
    if write_key(action).is_none_or(|key| writes.insert(key)) {
        Ok(())
    } else {
        Err(Fault::Conflict)
    }
}

/// Says where the answer will be that a paired device has to decide first.
/// Best effort: a notice that fails is not repeated and fails no turn.
async fn notice(source: &Source<'_>) {
    let Source {
        pool, c, m, thread, ..
    } = *source;
    if destination(source).is_none() {
        return;
    }
    let mut op = Operation {
        op: "reply".to_owned(),
        channel: m.room.clone(),
        message: m.id.clone(),
        thread: thread.map(str::to_owned),
        text: if korean(source) {
            NOTICE_KOREAN
        } else {
            NOTICE
        }
        .to_owned(),
        dm: m.dm,
        ..Operation::default()
    };
    let posted = tokio::time::timeout(WAIT, async {
        if let Some(thread) = &source.opens {
            thread.open(pool, c).await?;
            op.prepared = true;
        }
        commands::deliver(pool, c, &op).await
    })
    .await;
    if let Err(fault) = posted.unwrap_or(Err(Fault::Unavailable)) {
        tracing::warn!(
            connection = c.id,
            fault = fault.code(),
            "channel approval notice not posted"
        );
    }
}

/// In channel turns without USER-profile permission, `/doc context` must not
/// smuggle that shared document into the model. Reads and edits remain the
/// ordinary guarded document tools, restricted to this bot's exact documents.
async fn scoped_documents(
    context: &tools::Context<'_>,
    source: &Source<'_>,
    focus: &tools::Focus,
    action: &str,
) -> Result<Option<crate::nodes::ToolOutput>, Fault> {
    if shares_memory(source) {
        return Ok(None);
    }
    let Some((verb, body)) = action.split_once(char::is_whitespace) else {
        return Ok(None);
    };
    if verb != "/doc" {
        return Ok(None);
    }
    let Ok(Value::Object(request)) = serde_json::from_str(body) else {
        return Ok(None);
    };
    let Some(op) = request.get("op").and_then(Value::as_str).map(str::to_owned) else {
        return Ok(None);
    };
    if !source.rules.memory && !source.rules.user_profile {
        return Err(Fault::Forbidden);
    }
    let (shares_memory, shares_profile) = super::memory::shared(source.c, source.m, source.rules);
    guard::check(action)?;
    let (soul, memory_id) = super::memory::document_ids(context.pool, context.bot).await?;
    let memory = shares_memory.then_some(memory_id);
    let user = if shares_profile {
        super::memory::profile_document_id(context.pool).await?
    } else {
        None
    };
    match op.as_str() {
        "context" => {
            if request
                .keys()
                .any(|key| !matches!(key.as_str(), "op" | "scope"))
                || request
                    .get("scope")
                    .is_some_and(|scope| scope.as_str() != Some("context"))
            {
                return Err(Fault::Invalid);
            }
            let mut docs = Map::new();
            let mut ids = vec![("soul", soul)];
            if let Some(memory) = memory {
                ids.push(("memory", memory));
            }
            if let Some(user) = user {
                ids.push(("user", user));
            }
            for (role, id) in ids {
                let read = format!("/doc {}", json!({"op":"read","id":id}));
                let output = tools::execute(context, focus, &read).await?;
                let document = serde_json::from_str(&output.text).map_err(|_| Fault::Invalid)?;
                docs.insert(role.to_owned(), document);
            }
            let text = Value::Object(docs).to_string();
            guard::check(&text)?;
            Ok(Some(text.into()))
        }
        "read" | "edit" => {
            let Some(id) = request.get("id").and_then(Value::as_i64) else {
                return Err(Fault::Invalid);
            };
            if id != soul && memory != Some(id) && user != Some(id) {
                return Err(Fault::Forbidden);
            }
            tools::execute(context, focus, action).await.map(Some)
        }
        _ => Err(Fault::Forbidden),
    }
}

/// Runs `work` of the turn to its end while the connection and the turn stay
/// as they are, telling once when it waits for a paired device.
async fn watched<T>(
    source: &Source<'_>,
    lease: &Turn,
    noticed: &mut bool,
    mut work: Pin<&mut impl Future<Output = Result<T, Fault>>>,
) -> Result<Result<T, Fault>, Fault> {
    let mut poll = tokio::time::interval(Duration::from_secs(1));
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            result = &mut work => return Ok(result),
            _ = poll.tick() => {
                registry::current(source.pool, source.c).await?;
                lease.check().await?;
                if !*noticed && lease.waits_for_device().await? {
                    *noticed = true;
                    notice(source).await;
                }
            }
        }
    }
}

/// Posts `pictures` the model itself made where the answer goes, or tells why
/// they are missing there: no picture is worth the answer it comes with.
async fn post_own(
    source: &Source<'_>,
    lease: &Turn,
    focus: &tools::Focus,
    noticed: &mut bool,
    pictures: Vec<Picture>,
) -> Result<Option<Loss>, Fault> {
    let Some(destination) = destination(source) else {
        return Ok(Some(Loss::Nowhere));
    };
    let call = tools::Call::default();
    let context = lease.context(&call);
    let caption = String::new();
    let posting = pin!(tools::post_drawn(
        &context,
        focus,
        pictures,
        caption,
        &destination
    ));
    let posted = watched(source, lease, noticed, posting).await?;
    Ok(posted.err().map(|fault| {
        tracing::warn!(
            connection = source.c.id,
            fault = fault.code(),
            "picture of a channel answer not posted"
        );
        Loss::Unposted(fault)
    }))
}

async fn updated(source: &Source<'_>, refresh: Option<&Context>) -> Result<Context, Fault> {
    match refresh {
        Some(known) => source.news(known).await,
        None => Err(Fault::Conflict),
    }
}

async fn run_leased(
    state: &AppState,
    source: &Source<'_>,
    prompt: ChannelPrompt<'_>,
    refresh: Option<&Context>,
    lookups: &mut super::lookup::Lookups,

    typing: &Typing,
    lease: &Turn,
) -> Result<Option<Answer>, Fault> {
    let Source { pool, c, turn, .. } = *source;
    registry::current(pool, c).await?;
    lease.check().await?;
    let (pieces, mut rx) = mpsc::channel(1);
    let mut run = pin!(state.ai.run_channel(
        pool,
        c.config.owner,
        turn.place.session_id,
        prompt,
        lease.context(&tools::Call::default()).approval_mode,
        pieces,
    ));
    let focus = lease.focus();
    let mut limits = Limits::new(Instant::now());
    let mut text = silence::Answer::default();
    let (mut acted, mut pictured) = (false, false);
    // Why the latest picture of the model is missing, unless one came after it.
    let mut lost = None;
    // The pictures the CLI is making, by its own names.
    let mut drawings = HashMap::new();
    let mut writes = HashSet::new();
    let mut noticed = false;
    let mut finished = None;
    let mut poll = tokio::time::interval(Duration::from_secs(1));
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            result = &mut run, if finished.is_none() => {
                finished = Some(result);
            }
            piece = rx.recv() => {
                match piece {
                    Some(Piece::Text(part)) => text.push_str(&part),
                    Some(Piece::Ended) => text.end(),
                    Some(Piece::Fallback(_)) => {},
                    Some(Piece::Tool { action, reply }) => {
                        // Drop partial prose, which may be private working notes.
                        text.clear();
                        match limits.arrived(Instant::now()) {
                            Verdict::Run => {}
                            Verdict::Refuse => {
                                let _ = reply.send(Err(Fault::Runaway.into()));
                                continue;
                            }
                            Verdict::End => return Err(lease.overrun(&limits)),
                        }
                        {
                            let place = pin!(async {
                                limits.paced().await;
                                Ok(())
                            });
                            watched(source, lease, &mut noticed, place).await??;
                        }
                        typing.step(Step::Check);
                        let verb = action.split_whitespace().next();
                        let call = tools::Call::default();
                        let execute = pin!(async {
                            registry::current(pool, c).await?;
                            lease.check().await?;
                            if recalls(&action) && !shares_memory(source) {
                                return Err(Fault::Forbidden);
                            }
                            if let Some(request) = as_in_app(source, &action) {
                                once(&mut writes, &request)?;
                                return tools::execute(&lease.context(&call), &focus, &request).await;
                            }
                            if action == crate::ai::lookup::ACTION || scoped_history(source, &action) {
                                return lookups.action(source, typing, &action).await.map(Into::into);
                            }
                            readable_file_request(source, &action, lookups.platform())?;
                            once(&mut writes, &action)?;
                            if verb == Some("/manage") {
                                return tools::manage::execute_channel(&lease.context(&call), &action)
                                    .await
                                    .map(Into::into);
                            }
                            if let Some(output) = scoped_documents(
                                &lease.context(&call),
                                source,
                                &focus,
                                &action,
                            )
                            .await?
                            {
                                return Ok(output);
                            }
                            if let Some(destination) = destination(source) {
                                let context = lease.context(&call);
                                if verb == Some("/images") {
                                    let posted = tools::post_images(&context, &focus, &action, &destination).await?;
                                    if posted.shown {
                                        pictured = true;
                                        lost = None;
                                    }
                                    return Ok(posted.text.into());
                                }
                                if let Some(output) =
                                    tools::platform_action(&context, &focus, &action, &destination).await?
                                {
                                    return Ok(output);
                                }
                            }
                            tools::execute(&lease.context(&call), &focus, &action).await
                        });
                        let result = watched(source, lease, &mut noticed, execute).await?;
                        let result = match result {
                            Ok(output) => match lease.check().await {
                                Ok(()) => registry::current(pool, c).await.map(|()| output),
                                Err(fault) => Err(fault),
                            },
                            Err(fault) => Err(fault),
                        };
                        if limits.repeated(focus.repeated()) {
                            return Err(lease.overrun(&limits));
                        }
                        // Once set it stays: what ran must not run again.
                        acted = acted || result.is_err() || !reads_skill(&action);
                        let _ = reply.send(limits.finished(tools::identity(&action), result));
                        typing.step(Step::Answer);
                    }
                    Some(Piece::Web { label, failed }) => {
                        // It has already run, so it cannot be refused and
                        // counts only toward the turn's total.
                        acted = true;
                        text.clear();
                        if limits.web_ran(Instant::now()) {
                            return Err(lease.overrun(&limits));
                        }
                        let outcome = (!failed).then_some(()).ok_or(Fault::Unavailable);
                        lease.web(&label, outcome).await?;
                    }
                    Some(Piece::Drawing { id }) => {
                        acted = true;
                        text.clear();
                        drawings.insert(id, lease.drawing().await?);
                    }
                    Some(Piece::Drawn { id, made }) => {
                        acted = true;
                        text.clear();
                        let drawing = match drawings.remove(&id) {
                            Some(drawing) => drawing,
                            None => lease.drawing().await?,
                        };
                        lease.drawn(&drawing, &made).await?;
                        let loss = match made {
                            Ok(made) => {
                                let pictures = vec![made.picture];
                                post_own(source, lease, &focus, &mut noticed, pictures).await?
                            }
                            Err(unmade) => Some(Loss::Unmade(unmade.why)),
                        };
                        pictured |= loss.is_none();
                        lost = loss;
                    }
                    Some(Piece::Images(pictures)) => {
                        acted = true;
                        text.clear();
                        let loss = post_own(source, lease, &focus, &mut noticed, pictures).await?;
                        pictured |= loss.is_none();
                        lost = loss;
                    }
                    // Nothing steers a turn without an inbox, and only the
                    // last message of this one comes.
                    Some(Piece::Steered(_) | Piece::Another) => return Err(Fault::Forbidden),
                    None => {
                        let result = match finished {
                            Some(result) => result,
                            None => run.await,
                        };
                        result?;
                        let (text, silent) = text.finish();
                        let mut text = text.trim().to_owned();
                        // A picture that is missing is always told.
                        let silent = silent && lost.is_none();
                        if let Some(loss) = lost {
                            if !text.is_empty() {
                                text.push_str("\n\n");
                            }
                            text.push_str(loss.note(korean(source)));
                        }
                        return Ok(Some(Answer { text, acted, pictured, silent }));
                    }
                }
            }
            later = updated(source, refresh), if source.rules.live_updates && refresh.is_some() && !acted => {
                let _ = later?;
                return Ok(None);
            }
            _ = poll.tick() => {
                registry::current(pool, c).await?;
                lease.check().await?;
            }
        }
    }
}
