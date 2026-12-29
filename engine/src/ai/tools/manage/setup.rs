//! What runs without an approval, in the app and in a channel answer alike.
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
//! - `integrations` and `change_integrations` with `rename`: the Settings
//!   overview and an account's label, never a grant.
//!
//! That transaction holds the turn, the device, the permission, and any mode
//! it needs as they were checked. The mode grants nothing: without the
//! permission the request is `Forbidden`. Anything that concerns a node or a
//! program, edits or removes a server, or signs in or out waits for an
//! approval as ever. The approval of a sign-in is the user's own tap that
//! opens the provider's page, so it is needed in every mode.

use croffle_proto::v1;

use super::super::{Context, refused, running};
use super::{Origin, PREFIX, Plan, permitted, told};
use crate::config::ApprovalMode;
use crate::{Fault, events, integrations, settings};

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
