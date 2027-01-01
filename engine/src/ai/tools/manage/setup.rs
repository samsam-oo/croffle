//! What runs without an approval, in every turn alike.
//!
//! [`alone`] runs these requests at once for the turn's device, through the
//! same code as the route. The permission is enough for a lookup, which
//! changes nothing, whatever the approvals say: which ones is
//! [`Plan::unasked`]'s. With `mcp_setup` or `manage` of the bot's
//! [`Approvals`] set to [`ApprovalMode::Auto`], these run too:
//!
//! - `mcp` and `mcp_oauth`, the registered servers and their sign-ins;
//! - `change_mcp` with `add` of a URL the engine calls, and with `assign` of
//!   a server the engine calls;
//! - `integrations` and `change_integrations` with `rename`: the Settings
//!   overview and an account's label, never a grant;
//! - `change_integrations` with `apps` and `existing`, which read what the
//!   provider of a profile has.
//!
//! With `manage` on Auto so does every other request but one the user takes
//! part in ([`Plan::personal`]): [`begun`] stores that it runs, and
//! `super::submit` then runs it like an approved one.
//!
//! Each is logged as [`Plan::label`] and `ok` or a fault code, a change also
//! stored as approved by the turn's device under the same text.
//!
//! The mode grants nothing: without the permission the request is
//! `Forbidden`. The transaction that logs a request holds the turn, the
//! device, the permission, and any mode it needs as they were checked. A
//! registry is read and changed in it, too. A lookup may wait for a node or a
//! provider, so it runs in no transaction and under no lock, between that
//! check and an earlier one: what was taken away meanwhile withholds its
//! answer. Any other change runs after that transaction.

use croffle_proto::v1;
use sqlx::{Postgres, Transaction};

use super::super::{Context, approved, refused, running};
use super::{Plan, permitted, told};
use crate::accounts::Workspaces as _;
use crate::config::ApprovalMode;
use crate::settings::Approvals;
use crate::{Fault, accounts, events, integrations, settings};

/// The registry whose snapshot or change must be stable throughout setup.
pub(super) enum Registry {
    Mcp,
    Integrations,
}

/// What lets a request run without a card.
pub(super) enum Unasked {
    /// The permission to manage croffle alone.
    Permitted,
    /// `mcp_setup` or `manage` on Auto as well.
    Automatic,
    /// The same, under this registry's lock.
    Setup(Registry),
}

/// Whether the bot sets up MCP servers without asking.
fn sets_up(approvals: &Approvals) -> bool {
    approvals.mcp_setup == ApprovalMode::Auto || manages(approvals)
}

/// Whether the bot changes croffle without asking.
fn manages(approvals: &Approvals) -> bool {
    approvals.manage == ApprovalMode::Auto
}

/// Runs `plan` at once where it is one of [`Plan::unasked`] and the bot needs
/// nobody's approval for it; `None`, with nothing done or logged, for any
/// other.
pub(super) async fn alone(context: &Context<'_>, plan: &Plan) -> Result<Option<String>, Fault> {
    let Some(unasked) = plan.unasked() else {
        return Ok(None);
    };
    let (registry, mode): (_, Option<Mode>) = match &unasked {
        Unasked::Permitted => (None, None),
        Unasked::Automatic => (None, Some(sets_up)),
        Unasked::Setup(registry) => (Some(registry), Some(sets_up)),
    };
    // Before any lock: on Manual it is asked for.
    if let Some(mode) = mode
        && !mode(&context.approvals().await?)
    {
        return Ok(None);
    }
    let Some(mut tx) = allowed(context, registry, mode).await? else {
        return Ok(None);
    };
    let ran = if registry.is_some() {
        plan.set_up(&mut tx, context).await
    } else {
        tx.commit().await?;
        let found = Box::pin(async {
            let account = accounts::for_pool(context.pool).ok_or(Fault::Unavailable)?;
            plan.look_up(&account.state()?, context.device, context.session)
                .await
        })
        .await;
        let Some(still) = allowed(context, registry, mode).await? else {
            return Ok(None);
        };
        tx = still;
        found.map(Some)
    };
    let action = plan.label();
    let answer = match ran {
        Ok(Some(answer)) => told(&answer),
        Ok(None) => return Ok(None),
        Err(fault) => {
            tx.rollback().await?;
            refused(context, &action, fault).await?;
            return Err(fault);
        }
    };
    if !plan.only_reads() {
        approved(&mut tx, context, &action).await?;
    }
    let call = context.event("ai_tool", 0, &action);
    let outcome = v1::Event {
        call_id: events::append_in(&mut tx, context.device, call)
            .await?
            .cursor,
        ..context.event("result", 0, "ok")
    };
    events::append_in(&mut tx, context.device, outcome).await?;
    tx.commit().await?;
    context.events.notify();
    if !plan.only_reads() {
        crate::changes::publish(context.pool, v1::RpcMethod::Manage);
    }
    Ok(Some(answer))
}

/// Stores that `plan` runs without a card, as approved by the turn's device
/// and as its `ai_tool` event, whose cursor it answers; `None`, with nothing
/// stored, while `manage` is not on Auto.
pub(super) async fn begun(context: &Context<'_>, plan: &Plan) -> Result<Option<i64>, Fault> {
    let Some(mut tx) = allowed(context, None, Some(manages)).await? else {
        return Ok(None);
    };
    let action = plan.label();
    approved(&mut tx, context, &action).await?;
    let call = context.event("ai_tool", 0, &action);
    let call = events::append_in(&mut tx, context.device, call)
        .await?
        .cursor;
    tx.commit().await?;
    context.events.notify();
    context.began(call);
    Ok(Some(call))
}

/// What the bot's approvals have to say for a request.
type Mode = fn(&Approvals) -> bool;

/// A transaction in which the turn may run a request under the lock of
/// `registry`, true until it ends; `None` when the approvals are not as `mode`
/// needs them.
async fn allowed(
    context: &Context<'_>,
    registry: Option<&Registry>,
    mode: Option<Mode>,
) -> Result<Option<Transaction<'static, Postgres>>, Fault> {
    let mut tx = context.pool.begin().await?;
    // Both locks come before every row; the rows as `settings` orders them.
    if mode.is_some() {
        settings::lock_learning(&mut tx, context.bot).await?;
    }
    match registry {
        Some(Registry::Mcp) => settings::lock_mcp(&mut tx).await?,
        Some(Registry::Integrations) => integrations::registry::lock(&mut tx).await?,
        None => {}
    }
    running(&mut *tx, context).await?;
    settings::lock_writer(&mut tx, context.device).await?;
    permitted(&mut tx, context.bot).await?;
    if let Some(mode) = mode
        && !mode(&settings::approvals_in(&mut tx, context.bot, context.approval_mode).await?)
    {
        return Ok(None);
    }
    Ok(Some(tx))
}
