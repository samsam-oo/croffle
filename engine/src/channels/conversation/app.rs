//! App tools in an automatic channel answer, on its channel-only chat turn.
//!
//! Of `/manage`, only the setup of an MCP server for the answering bot runs
//! here ([`tools::manage::execute_channel`]). What a paired device has to
//! decide is decided there and never by a message: while it waits, one fixed
//! [`notice`] says so in the conversation, without naming the request.

use std::collections::HashSet;
use std::pin::pin;
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::context::{Context, Source};

use super::commands::{self, Operation};
use super::registry;
use super::typing::{Step, Typing, WAIT};
use crate::ai::{Piece, tools};
use crate::chat::channel::Turn;
use crate::chat::runaway::{Limits, Verdict};
use crate::http::AppState;
use crate::{Fault, guard};

/// What [`notice`] posts, in Korean for a message with Hangul in it.
const NOTICE: &str = "This needs your OK in the croffle app. Open croffle on a paired device to \
continue; I'll wait here.";
const NOTICE_KOREAN: &str = "Croffle 앱에서 확인이 필요해요. 페어링된 기기에서 Croffle을 열어 \
계속해 주세요. 여기서 기다릴게요.";

/// Runs one provider attempt sequence. Text before a tool call is working
/// text, not a channel reply. `None` requests the one permitted refresh.
pub(super) async fn run(
    state: &AppState,
    source: &Source<'_>,
    prompt: &str,
    refresh: Option<&Context>,
    lookups: &mut super::lookup::Lookups,

    typing: &Typing,
) -> Result<Option<(String, bool)>, Fault> {
    let Source { c, turn, .. } = *source;
    let lease = Turn::start(state, c.sponsor, c.config.owner, turn.place.session_id).await?;
    let result = run_leased(state, source, prompt, refresh, lookups, typing, &lease).await;
    lease
        .finish(result.as_ref().map(|_| ()).map_err(|fault| *fault))
        .await?;
    result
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

/// With no platform-history grant, an automatic turn may inspect only the
/// files attached to the message it is answering.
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
/// platform side effect, or asking a device for the same setup, twice in one
/// automatic answer.
fn write_key(source: &Source<'_>, action: &str) -> Option<String> {
    let (verb, body) = action.split_once(char::is_whitespace)?;
    let manage = verb == "/manage";
    if !manage && verb.strip_prefix('/') != Some(source.c.config.provider.as_str()) {
        return None;
    }
    let request: serde_json::Value = serde_json::from_str(body).ok()?;
    let op = request.get("op")?.as_str()?;
    if !manage
        && !matches!(
            op,
            "upload" | "rich" | "edit" | "delete" | "pin" | "unpin" | "link" | "api"
        )
    {
        return None;
    }
    Some(format!("{verb} {}", serde_json::to_string(&request).ok()?))
}

/// Says where the answer will be that a paired device has to decide first.
/// Best effort: a notice that fails is not repeated and fails no turn.
async fn notice(source: &Source<'_>) {
    let Source {
        pool, c, m, thread, ..
    } = *source;
    let korean = m.text.chars().any(|c| matches!(c, '가'..='힣'));
    let op = Operation {
        op: "reply".to_owned(),
        channel: m.room.clone(),
        message: m.id.clone(),
        thread: thread.map(str::to_owned),
        text: if korean { NOTICE_KOREAN } else { NOTICE }.to_owned(),
        dm: m.dm,
        // Opened before the run started.
        prepared: commands::opens_thread(c, m, thread),
        ..Operation::default()
    };
    let posted = tokio::time::timeout(WAIT, commands::deliver(pool, c, &op)).await;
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
    let permitted = super::memory::permitted(source.c, source.m, source.rules);
    if source.rules.memory && source.rules.user_profile && permitted {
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
    guard::check(action)?;
    let (soul, memory_id) = super::memory::document_ids(context.pool, context.bot).await?;
    let memory = (source.rules.memory && permitted).then_some(memory_id);
    let user = if source.rules.user_profile && permitted {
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

async fn updated(source: &Source<'_>, refresh: Option<&Context>) -> Result<Context, Fault> {
    match refresh {
        Some(known) => source.news(known).await,
        None => Err(Fault::Conflict),
    }
}

async fn run_leased(
    state: &AppState,
    source: &Source<'_>,
    prompt: &str,
    refresh: Option<&Context>,
    lookups: &mut super::lookup::Lookups,

    typing: &Typing,
    lease: &Turn,
) -> Result<Option<(String, bool)>, Fault> {
    let Source { pool, c, turn, .. } = *source;
    registry::current(pool, c).await?;
    lease.check().await?;
    let (pieces, mut rx) = mpsc::channel(1);
    let mut run =
        pin!(
            state
                .ai
                .run_channel(pool, c.config.owner, turn.place.session_id, prompt, pieces)
        );
    let focus = tools::Focus::default();
    let mut limits = Limits::new(Instant::now());
    let mut text = String::new();
    let mut acted = false;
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
                    Some(Piece::Fallback(_)) => {},
                    Some(Piece::Tool { action, reply }) => {
                        // Drop partial prose, which may be private working notes.
                        text.clear();
                        match limits.arrived(Instant::now()) {
                            Verdict::Run => {}
                            Verdict::Refuse => {
                                let _ = reply.send(Err(Fault::Runaway));
                                continue;
                            }
                            Verdict::End => return Err(lease.overrun(&limits)),
                        }
                        typing.step(Step::Check);
                        let verb = action.split_whitespace().next();
                        let manages = verb == Some("/manage");
                        let mut tool_poll = tokio::time::interval(Duration::from_secs(1));
                        tool_poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                        let mut execute = pin!(async {
                            registry::current(pool, c).await?;
                            lease.check().await?;
                            if verb == Some("/ask") {
                                return Err(Fault::Forbidden);
                            }
                            if action == crate::ai::lookup::ACTION || scoped_history(source, &action) {
                                return lookups.action(source, typing, &action).await.map(Into::into);
                            }
                            readable_file_request(source, &action, lookups.platform())?;
                            if let Some(key) = write_key(source, &action)
                                && !writes.insert(key)
                            {
                                return Err(Fault::Conflict);
                            }
                            if manages {
                                return tools::manage::execute_channel(&lease.context(), &action)
                                    .await
                                    .map(Into::into);
                            }
                            if let Some(output) = scoped_documents(
                                &lease.context(),
                                source,
                                &focus,
                                &action,
                            )
                            .await?
                            {
                                return Ok(output);
                            }
                            if matches!(
                                action.split_whitespace().next(),
                                Some("/slack" | "/discord")
                            ) && let Some(output) = tools::platform_action(
                                &lease.context(),
                                &focus,
                                &action,
                                Some(&tools::PlatformDestination {
                                    connection_id: c.id.clone(),
                                    channel: source.m.room.clone(),
                                    thread: source.thread.map(str::to_owned),
                                    incoming_thread: source.m.thread.clone(),
                                    message: source.m.id.clone(),
                                    dm: source.m.dm,
                                }),
                            )
                            .await?
                            {
                                return Ok(output);
                            }
                            tools::execute(&lease.context(), &focus, &action).await
                        });
                        let result = loop {
                            tokio::select! {
                                result = &mut execute => break result,
                                _ = tool_poll.tick() => {
                                    registry::current(pool, c).await?;
                                    lease.check().await?;
                                    if manages && !noticed && lease.waits_for_device().await? {
                                        noticed = true;
                                        notice(source).await;
                                    }
                                }
                            }
                        };
                        let result = match result {
                            Ok(output) => match lease.check().await {
                                Ok(()) => registry::current(pool, c).await.map(|()| output),
                                Err(fault) => Err(fault),
                            },
                            Err(fault) => Err(fault),
                        };
                        if limits.finished(&result) {
                            return Err(lease.overrun(&limits));
                        }
                        // Once set it stays: what ran must not run again.
                        acted = acted || result.is_err() || !reads_skill(&action);
                        let _ = reply.send(result);
                        typing.step(Step::Answer);
                    }
                    Some(Piece::Images(_) | Piece::Steered(_) | Piece::Web { .. }) => {
                        return Err(Fault::Forbidden);
                    }
                    None => {
                        let result = match finished {
                            Some(result) => result,
                            None => run.await,
                        };
                        return result.map(|()| Some((text.trim().to_owned(), acted)));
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
