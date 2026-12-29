//! What runs without an approval, in the app and in a channel answer alike.
//!
//! [`alone`] runs these requests at once for the turn's device, through the
//! same code as the route, and logs them as `/manage <op>` and `ok` or a
//! fault code. The permission is enough for a lookup, which changes nothing,
//! whatever the approvals say: which ones is [`Plan::unasked`]'s. With
//! `mcp_setup` of the bot's [`Approvals`](crate::settings::Approvals) set to
//! [`ApprovalMode::Auto`], these run too:
//!
//! - `mcp` and `mcp_oauth`, the registered servers and their sign-ins;
//! - `change_mcp` with `add` of a URL the engine calls, and with `assign` of
//!   a server the engine calls;
//! - `integrations` and `change_integrations` with `rename`: the Settings
//!   overview and an account's label, never a grant;
//! - `change_integrations` with `apps` and `existing`, which read what the
//!   provider of a profile has.
//!
//! The mode grants nothing: without the permission the request is
//! `Forbidden`. The transaction that logs a request holds the turn, the
//! device, the permission, and any mode it needs as they were checked. A
//! registry is read and changed in it, too. A lookup may wait for a node or a
//! provider, so it runs in no transaction and under no lock, between that
//! check and an earlier one: what was taken away meanwhile withholds its
//! answer.
//!
//! Any other change waits for an approval as ever: what concerns a node or a
//! program, edits or removes a server, or signs in or out. The approval of a
//! sign-in is the user's own tap that opens the provider's page, so it is
//! needed in every mode.

use croffle_proto::v1;
use sqlx::{Postgres, Transaction};

use super::super::{Context, refused, running};
use super::{Origin, PREFIX, Plan, permitted, told};
use crate::config::ApprovalMode;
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
    /// `mcp_setup` on Auto as well.
    Automatic,
    /// The same, under this registry's lock.
    Setup(Registry),
}

/// Runs `plan` at once where the bot needs nobody's approval for it; `None`,
/// with nothing done or logged, when it has to be asked for.
pub(super) async fn alone(
    context: &Context<'_>,
    origin: Origin,
    plan: &Plan,
) -> Result<Option<String>, Fault> {
    let Some(unasked) = plan.unasked() else {
        return Ok(None);
    };
    if !matches!(unasked, Unasked::Permitted)
        && context.approvals().await?.mcp_setup != ApprovalMode::Auto
    {
        return Ok(None);
    }
    let Some(mut tx) = allowed(context, origin, &unasked).await? else {
        return Ok(None);
    };
    let ran = if matches!(unasked, Unasked::Setup(_)) {
        plan.set_up(&mut tx, context).await
    } else {
        tx.commit().await?;
        let found = Box::pin(async {
            let account = accounts::for_pool(context.pool).ok_or(Fault::Unavailable)?;
            plan.look_up(&account.state()?, context.device).await
        })
        .await;
        let Some(still) = allowed(context, origin, &unasked).await? else {
            return Ok(None);
        };
        tx = still;
        found.map(Some)
    };
    let action = format!("{PREFIX}{}", plan.op());
    let answer = match ran {
        Ok(Some(answer)) => told(&answer),
        Ok(None) => return Ok(None),
        Err(fault) => {
            tx.rollback().await?;
            refused(context, &action, fault).await?;
            return Err(fault);
        }
    };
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
    Ok(Some(answer))
}

/// A transaction in which the turn may run what `unasked` covers, true until
/// it ends; `None` when `mcp_setup` has to be on Auto for it and is not.
async fn allowed(
    context: &Context<'_>,
    origin: Origin,
    unasked: &Unasked,
) -> Result<Option<Transaction<'static, Postgres>>, Fault> {
    let automatic = !matches!(unasked, Unasked::Permitted);
    let mut tx = context.pool.begin().await?;
    // Both locks come before every row; the rows as `settings` orders them.
    if automatic {
        settings::lock_learning(&mut tx, context.bot).await?;
    }
    match unasked {
        Unasked::Setup(Registry::Mcp) => settings::lock_mcp(&mut tx).await?,
        Unasked::Setup(Registry::Integrations) => {
            integrations::registry::lock(&mut tx).await?;
        }
        Unasked::Permitted | Unasked::Automatic => {}
    }
    running(&mut *tx, context).await?;
    settings::lock_writer(&mut tx, context.device).await?;
    permitted(&mut tx, context, origin).await?;
    if automatic {
        let approvals = settings::approvals_in(&mut tx, context.bot, context.approval_mode).await?;
        if approvals.mcp_setup != ApprovalMode::Auto {
            return Ok(None);
        }
    }
    Ok(Some(tx))
}
