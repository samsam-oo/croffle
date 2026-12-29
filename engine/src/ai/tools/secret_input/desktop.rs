//! Typing one field of a saved item into a node's desktop (ADR 0266). The
//! bot names the item and field; the value goes to the node only. Neither it
//! nor anything the node answers, which can echo it, gets past this module.
//! What the screen shows afterwards is not hidden from the bot. It never asks,
//! so an answer to a person in a channel conversation may type as a private
//! user turn does: on Auto, and only what is granted for it.

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

use super::super::{Context, Focus, answer, schedule, screen_used};
use super::{Caller, Source, allow_lookup, can_auto};
use crate::Fault;
use crate::auth::Auth;
use crate::config::ApprovalMode;
use crate::node_wire::SCREEN;
use crate::nodes::ToolOutput;
use crate::nodes::observe::{self, Action};
use crate::settings::{self, present};
use crate::vault::{self, Field, Values};

/// Longest text a node types with one action, in bytes.
const MAX_TEXT: usize = 2_048;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Typing {
    item_id: String,
    field_id: String,
    #[serde(default, deserialize_with = "present")]
    node: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    pid: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    window_id: Option<u32>,
}

impl Typing {
    /// The `/computer` input without its text, which only the node gets.
    /// `Invalid` for half a window, as there.
    fn input(&self) -> Result<Action, Fault> {
        let mut action = json!({"type":"type"});
        for (key, id) in [("pid", self.pid), ("window_id", self.window_id)] {
            if let Some(id) = id {
                action[key] = id.into();
            }
        }
        observe::classify(&action.to_string())
    }
}

/// A file is no text, whatever its encoding.
fn is_text(field: &Field) -> bool {
    field.kind != "file"
}

/// Enter, Tab or another control character would act on the app.
fn typeable(text: &str) -> bool {
    (1..=MAX_TEXT).contains(&text.len()) && !text.chars().any(char::is_control)
}

/// What the bot may type, by name: no origin, value or provider reference.
pub(super) async fn items(
    context: &Context<'_>,
    caller: Caller,
    source: Source,
    query: &str,
) -> Result<String, Fault> {
    allow_lookup(context, source).await?;
    let query = query.trim().to_lowercase();
    let items: Vec<Value> = vault::desktop_items(context.pool, caller.bot, caller.epoch)
        .await?
        .into_iter()
        .filter(|item| query.is_empty() || item.name.to_lowercase().contains(&query))
        .filter_map(|mut item| {
            item.fields.retain(is_text);
            (!item.fields.is_empty())
                .then(|| json!({"id":item.id,"name":item.name,"fields":item.fields}))
        })
        .collect();
    answer(json!({"items":items}))
}

pub(super) async fn execute(
    context: &Context<'_>,
    focus: &Focus,
    caller: Caller,
    source: Source,
    typing: Typing,
) -> Result<String, Fault> {
    let input = typing.input()?;
    let mut dispatched = None;
    let outcome = async {
        let target = Target::authorize(context, focus, caller, source, &typing, &input).await?;
        // Neither provider failures nor the node's answer cross the tool boundary.
        let typed = target.submit(context, focus, &mut dispatched).await;
        Ok::<_, Fault>(if typed.is_ok() { "typed" } else { "failed" })
    }
    .await;
    if let Some(position) = dispatched {
        let outcome = match outcome {
            Ok("typed") => "submitted",
            _ => "failed",
        };
        vault::finish_dispatch(context.pool, position, outcome).await?;
    } else {
        let outcome = outcome.unwrap_or("denied");
        vault::audit(context.pool, caller.bot, vault::DESKTOP, outcome).await?;
    }
    answer(json!({"status":outcome?}))
}

/// One field and where it goes, as authorized before its value is read.
struct Target<'a> {
    caller: Caller,
    source: Source,
    item: &'a str,
    field: Field,
    node: i64,
    input: &'a Action,
}

impl<'a> Target<'a> {
    async fn authorize(
        context: &Context<'_>,
        focus: &Focus,
        caller: Caller,
        source: Source,
        typing: &'a Typing,
        input: &'a Action,
    ) -> Result<Self, Fault> {
        if !can_auto(context).await? {
            return Err(Fault::Forbidden);
        }
        let field = vault::desktop_items(context.pool, caller.bot, caller.epoch)
            .await?
            .into_iter()
            .find(|item| item.id == typing.item_id)
            .and_then(|item| {
                item.fields
                    .into_iter()
                    .find(|field| field.id == typing.field_id)
            })
            .ok_or(Fault::Forbidden)?;
        if !is_text(&field) {
            return Err(Fault::Invalid);
        }
        let node = match typing.node {
            Some(node) => node,
            None => context.nodes.only(context.pool, SCREEN, caller.bot).await?,
        };
        context
            .nodes
            .allowed_for(context.pool, node, SCREEN, caller.bot)
            .await?;
        if focus.refuse(node, input).is_some() {
            return Err(Fault::Conflict);
        }
        Ok(Self {
            caller,
            source,
            item: &typing.item_id,
            field,
            node,
            input,
        })
    }

    /// `dispatched` is the use's activity record once the node's link has
    /// the call. A failure after that may still have typed something.
    async fn submit(
        self,
        context: &Context<'_>,
        focus: &Focus,
        dispatched: &mut Option<i64>,
    ) -> Result<(), Fault> {
        let Self {
            caller,
            source,
            item,
            field,
            node,
            input,
        } = self;
        let Action::Input { action, .. } = input else {
            return Err(Fault::Invalid);
        };
        let pool = context.pool;
        let mut values = Values(
            vault::resolve_desktop(
                pool,
                context.nodes,
                (caller.device, caller.epoch),
                caller.bot,
                item,
                std::slice::from_ref(&field),
            )
            .await?,
        );
        let text = Zeroizing::new(values.0.remove(&field.id).ok_or(Fault::Unavailable)?);
        if !typeable(&text) {
            return Err(Fault::Invalid);
        }
        // Nothing is locked across provider I/O. Reauthorize after it and
        // keep the rows locked until the link has written the whole call.
        Auth::new(pool.clone()).active().await?;
        let mut tx = pool.begin().await?;
        settings::lock_learning(&mut tx, caller.bot).await?;
        if settings::approvals_in(&mut tx, caller.bot, context.approval_mode)
            .await?
            .computer
            != ApprovalMode::Auto
        {
            return Err(Fault::Forbidden);
        }
        schedule::lock_devices(&mut tx, &[caller.device]).await?;
        let expires_at = vault::recheck(&mut tx, item).await?;
        vault::require_unlocked(&mut tx, caller.epoch).await?;
        context
            .nodes
            .allowed_for(&mut *tx, node, SCREEN, caller.bot)
            .await?;
        let position = vault::dispatch(&mut tx, caller.bot, vault::DESKTOP, true).await?;
        if caller.lock_turn(&mut tx).await? != source {
            return Err(Fault::Forbidden);
        }
        vault::check_expiry(expires_at)?;
        // The look it relies on may have grown old during the lookup.
        if focus.refuse(node, input).is_some() {
            return Err(Fault::Conflict);
        }
        let (written, sent) = oneshot::channel();
        let typed = context
            .nodes
            .type_secret(node, action.clone(), text, written);
        // The call outlives a cancelled turn, and so must its authorization
        // and notice. Never wait for the node's answer with a DB lock.
        let carried = tokio::spawn(async move {
            sent.await.map_err(|_| Fault::Unavailable)?;
            tx.commit().await.map_err(Fault::from)
        })
        .await;
        let outcome = if matches!(carried, Ok(Ok(()))) {
            *dispatched = Some(position);
            screen_used(context, context.device, &node.to_string()).await;
            typed.await
        } else {
            Err(Fault::Unavailable)
        };
        // An input for the turn's focus like any other, without its output.
        let mut seen = outcome.map(|()| ToolOutput::from(String::new()));
        focus.settle(node, input, 0, &mut seen);
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::super::Action as Request;
    use super::*;

    #[test]
    fn only_text_that_cannot_act_on_the_app_is_typed() {
        for text in ["a", "비밀 번호", "'\"\\$(x)", &"é".repeat(MAX_TEXT / 2)] {
            assert!(typeable(text), "{} bytes", text.len());
        }
        let oversized = format!("a{}", "é".repeat(MAX_TEXT / 2));
        for text in [
            "",
            "line\n",
            "user\tname",
            "a\rb",
            "\u{1b}[A",
            "a\u{7f}",
            "a\u{85}",
            &oversized,
        ] {
            assert!(!typeable(text), "{} bytes", text.len());
        }
    }

    #[test]
    fn requests_take_whole_windows_and_no_other_fields() {
        let parse = |extra: Value| {
            let mut body = json!({"op":"type_desktop","item_id":"a","field_id":"b"});
            for (key, value) in extra.as_object().expect("fields") {
                body[key] = value.clone();
            }
            match serde_json::from_value(body) {
                Ok(Request::TypeDesktop(typing)) => typing.input(),
                _ => Err(Fault::Invalid),
            }
        };
        for (extra, bound) in [
            (json!({}), false),
            (json!({"node":3}), false),
            (json!({"node":3,"pid":42,"window_id":7}), true),
        ] {
            let input = parse(extra).expect("an input");
            assert!(matches!(input, Action::Input { window, .. } if window.is_some() == bound));
        }
        for extra in [
            json!({"pid":42}),
            json!({"window_id":7}),
            json!({"pid":0,"window_id":7}),
            json!({"pid":null,"window_id":null}),
            json!({"node":null}),
            json!({"text":"typed by the bot"}),
            json!({"origin":"https://example.com"}),
            json!({"key":"return"}),
        ] {
            assert!(parse(extra.clone()).is_err(), "{extra}");
        }
        for body in [
            json!({"op":"desktop_items","origin":"https://example.com"}),
            json!({"op":"desktop_items","query":null}),
            json!({"op":"type_desktop","item_id":"a"}),
        ] {
            assert!(
                serde_json::from_value::<Request>(body.clone()).is_err(),
                "{body}"
            );
        }
    }
}
