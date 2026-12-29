//! MCP setup without an approval, and MCP servers from a channel message.
//!
//! [`alone`] runs a few requests at once for the turn's device, through the
//! same code as the route and in one transaction that also logs them, as
//! `/manage <op>` and `ok`. The permission is enough for `bots`,
//! the bot list, whatever the approvals say. With `mcp_setup` of the bot's
//! [`Approvals`](crate::settings::Approvals) set to [`ApprovalMode::Auto`],
//! these run too:
//!
//! - `mcp` and `mcp_oauth`, the registered servers and their sign-ins;
//! - `change_mcp` with `add` of a URL the engine calls, and with `assign` of
//!   a server the engine calls;
//! - in the app only, `integrations` and `change_integrations` with `rename`:
//!   the Settings overview and an account's label, never a grant.
//!
//! That transaction holds the turn, the device, the permission, and any mode
//! it needs as they were checked. The mode grants nothing: without the
//! permission the request is `Forbidden`. Anything that concerns a node or a
//! program, edits or removes a server, or signs in or out waits for an
//! approval as ever. The approval of a sign-in is the user's own tap that
//! opens the provider's page, so it is needed in every mode.
//!
//! A message in a channel conversation may ask for two things, through
//! [`execute_channel`] alone:
//!
//! - `{"op":"change_mcp","body":{"op":"add","name":"…","url":"…"}}`: a
//!   server the engine calls, for the answering bot and no other, under the
//!   same `mcp_setup` mode as in the app;
//! - `{"op":"change_mcp_oauth","body":{"op":"start","id":"…"}}`: the sign-in
//!   to such a server assigned to that bot, checked again once approved.

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::super::{Context, MAX_JSON_ACTION, parse, refused, running};
use super::{Origin, PREFIX, Plan, ask, is_request, permitted, told};
use crate::auth::{Auth, Kind};
use crate::config::ApprovalMode;
use crate::documents::{self, Unique};
use crate::mcp::transport::Listed;
use crate::{Fault, events, guard, integrations, mcp, settings};

/// The registry whose snapshot or change must be stable throughout setup.
pub(super) enum Registry {
    Mcp,
    Integrations,
}

/// What lets a request run without a card.
pub(super) enum Unasked {
    /// The permission to manage croffle alone.
    Permitted,
    /// `mcp_setup` on Auto as well, under this registry's lock.
    Setup(Registry),
}

/// Runs `plan` at once where the bot needs nobody's approval for it; `None`,
/// with nothing done or logged, when it has to be asked for.
pub(super) async fn alone(
    context: &Context<'_>,
    origin: Origin,
    plan: &Plan,
) -> Result<Option<String>, Fault> {
    let registry = match plan.unasked() {
        None => return Ok(None),
        Some(Unasked::Permitted) => None,
        Some(Unasked::Setup(registry)) => Some(registry),
    };
    if registry.is_some() && context.approvals().await?.mcp_setup != ApprovalMode::Auto {
        return Ok(None);
    }
    let mut tx = context.pool.begin().await?;
    if let Some(registry) = &registry {
        // Both locks come before every row; the rows as `settings` orders them.
        settings::lock_learning(&mut tx, context.bot).await?;
        match registry {
            Registry::Mcp => settings::lock_mcp(&mut tx).await?,
            Registry::Integrations => integrations::registry::lock(&mut tx).await?,
        }
    }
    running(&mut *tx, context).await?;
    settings::lock_writer(&mut tx, context.device).await?;
    permitted(&mut tx, context, origin).await?;
    if registry.is_some() {
        let approvals = settings::approvals_in(&mut tx, context.bot, context.approval_mode).await?;
        if approvals.mcp_setup != ApprovalMode::Auto {
            return Ok(None);
        }
    }
    let action = format!("{PREFIX}{}", plan.op());
    let answer = match plan.set_up(&mut tx, context).await {
        Ok(Some(answer)) => told(&answer),
        Ok(None) => return Ok(None),
        Err(fault) => {
            tx.rollback().await?;
            refused(context, &action, fault).await?;
            return Err(fault);
        }
    };
    for (kind, text) in [("ai_tool", action.as_str()), ("result", "ok")] {
        events::append_in(&mut tx, context.device, context.event(kind, 0, text)).await?;
    }
    tx.commit().await?;
    context.events.notify();
    Ok(Some(answer))
}

/// Runs the `/manage` request `action` of a turn that answers a person's
/// message in a channel conversation, and answers the result meant for the
/// agent, never a sign-in link. The caller made sure that a person sent the
/// message and that the conversation may use app tools.
///
/// `Forbidden` for any request but the two of the module docs, for a bot that
/// may not manage croffle, and for a denied approval; `Invalid` for other
/// fields and for a server that is not the bot's.
pub(crate) async fn execute_channel(context: &Context<'_>, action: &str) -> Result<String, Fault> {
    if !is_request(action) || action.len() > MAX_JSON_ACTION || action.contains('\0') {
        return Err(Fault::Invalid);
    }
    guard::check(action)?;
    let (_, body) = action
        .split_once(char::is_whitespace)
        .ok_or(Fault::Invalid)?;
    let Ok(Unique(Value::Object(request))) = serde_json::from_str(body) else {
        return Err(Fault::Invalid);
    };
    let request = narrowed(request, context.bot, Listed::for_pool(context.pool))?;
    documents::guarded(&request)?;
    let plan = Plan::parse(request)?;
    Auth::new(context.pool.clone())
        .check(context.device, Kind::Device)
        .await?;
    if !settings::permissions(context.pool, context.bot)
        .await?
        .manage
    {
        return Err(Fault::Forbidden);
    }
    in_scope(context, &plan).await?;
    if let Some(answer) = alone(context, Origin::Channel, &plan).await? {
        return Ok(answer);
    }
    ask(context, Origin::Channel, plan).await
}

/// `Ok` unless `plan`, asked for in a channel, starts the sign-in to a server
/// that is not assigned to the bot or that a node calls: then `Invalid`.
pub(super) async fn in_scope(context: &Context<'_>, plan: &Plan) -> Result<(), Fault> {
    let Some(id) = plan.signs_in_to() else {
        return Ok(());
    };
    mcp::servers(context.pool, context.bot)
        .await?
        .iter()
        .any(|server| server.id == id && server.node_id.is_none())
        .then_some(())
        .ok_or(Fault::Invalid)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Add {
    name: String,
    url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    id: String,
}

/// The request a channel message may make, for `bot` alone: `Forbidden` for
/// any other operation, `Invalid` for one with other fields.
fn narrowed(mut request: Map<String, Value>, bot: i64, listed: &Listed) -> Result<Value, Fault> {
    let op = request.remove("op");
    let mut body = match request.remove("body") {
        Some(Value::Object(body)) => body,
        _ => Map::new(),
    };
    let verb = body.remove("op");
    let named =
        |value: &Option<Value>, name: &str| value.as_ref().and_then(Value::as_str) == Some(name);
    let body = if named(&op, "change_mcp") && named(&verb, "add") {
        let Add { name, url } = parse(Value::Object(body))?;
        mcp::addable(&name, &url, listed)?;
        json!({"op": "add", "name": name, "url": url, "bot_ids": [bot]})
    } else if named(&op, "change_mcp_oauth") && named(&verb, "start") {
        let Start { id } = parse(Value::Object(body))?;
        json!({"op": "start", "id": id})
    } else {
        return Err(Fault::Forbidden);
    };
    if !request.is_empty() {
        return Err(Fault::Invalid);
    }
    Ok(json!({"op": op, "body": body}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://mcp.example.com/mcp";

    fn ask(request: Value) -> Result<Value, Fault> {
        let Value::Object(request) = request else {
            panic!("a request is an object");
        };
        narrowed(request, 7, &Listed::default())
    }

    #[test]
    fn a_channel_adds_a_remote_server_for_its_own_bot_alone() {
        let add = |body: Value| ask(json!({ "op": "change_mcp", "body": body }));
        assert_eq!(
            add(json!({ "op": "add", "name": "Notes", "url": URL })),
            Ok(json!({ "op": "change_mcp", "body": {
                "op": "add", "name": "Notes", "url": URL, "bot_ids": [7],
            } }))
        );
        for (field, value) in [
            ("bot_ids", Value::Null),
            ("bot_ids", json!([8])),
            ("node_id", json!(1)),
            ("stdio", json!({ "command": "/usr/bin/tool" })),
            ("token", json!("plain")),
            ("url", json!("http://127.0.0.1:3845/mcp")),
            ("url", json!("https://user@mcp.example.com/mcp")),
            ("name", json!(" ")),
        ] {
            let mut body = json!({ "op": "add", "name": "Notes", "url": URL });
            body[field] = value;
            assert_eq!(add(body.clone()), Err(Fault::Invalid), "{body}");
        }
    }

    #[test]
    fn a_channel_starts_a_sign_in_and_nothing_else() {
        let start = json!({ "op": "change_mcp_oauth", "body": { "op": "start", "id": "a" } });
        assert_eq!(ask(start.clone()), Ok(start.clone()));
        for (field, value) in [("client_id", "app"), ("scope", "admin")] {
            let mut request = start.clone();
            request["body"][field] = value.into();
            assert_eq!(ask(request.clone()), Err(Fault::Invalid), "{request}");
        }
        for (field, value) in [("credentials", json!(true)), ("id", json!(1))] {
            let mut request = start.clone();
            request[field] = value;
            assert_eq!(ask(request.clone()), Err(Fault::Invalid), "{request}");
        }
        for request in [
            json!({}),
            json!({ "op": "mcp" }),
            json!({ "op": "mcp_oauth" }),
            json!({ "op": "devices" }),
            json!({ "op": "change_mcp" }),
            json!({ "op": "change_mcp", "body": { "op": "assign", "id": "a", "bot_ids": [7] } }),
            json!({ "op": "change_mcp", "body": { "op": "remove", "id": "a" } }),
            json!({ "op": "change_mcp_oauth", "body": { "op": "cancel", "id": "a" } }),
            json!({ "op": "change_mcp_oauth", "body": { "op": "disconnect", "id": "a" } }),
            json!({ "op": "integrations" }),
            json!({ "op": "change_integrations", "body": {
                "op": "rename", "id": "a", "label": "Work",
            } }),
            json!({ "op": "change_integrations", "body": { "op": "start", "id": "a" } }),
            json!({ "op": "set_approvals", "body": { "op": "add" } }),
        ] {
            assert_eq!(ask(request.clone()), Err(Fault::Forbidden), "{request}");
        }
    }
}
