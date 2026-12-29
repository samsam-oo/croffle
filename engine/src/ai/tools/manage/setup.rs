//! What runs without an approval.
//!
//! [`alone`] runs some requests at once for the turn's device, through the
//! same code as the route, and logs them as `/manage <op>` and `ok`. The
//! permission is enough for `bots`, the bot list, whatever the approvals say.
//! With `mcp_setup` of the bot's [`Approvals`] set to [`ApprovalMode::Auto`],
//! these run too:
//!
//! - `mcp` and `mcp_oauth`, the registered servers and their sign-ins;
//! - `change_mcp` with `add` of a URL the engine calls, and with `assign` of
//!   a server the engine calls;
//! - `integrations` and `change_integrations` with `rename`: the Settings
//!   overview and an account's label, never a grant.
//!
//! These hold in the app and in a channel answer alike. With every category
//! on Auto, each other request that only reads ([`Unasked::Lookup`]) runs
//! too, but only for the user's message in the app: what a channel answer
//! reads, everyone there may see.
//!
//! The transaction that logs a request holds the turn, the device, the
//! permission, and any mode it needs as they were checked. The first two
//! kinds also run in it. A lookup may take its time at a node, a CLI, or a
//! provider, so it is checked before it reads, and its answer goes on only
//! under the same checks made again in the transaction that logs it.
//!
//! The mode grants nothing: without the permission the request is
//! `Forbidden`. Any other request that changes something, starts a program,
//! or signs in or out waits for an approval as ever. The approval of a
//! sign-in is the user's own tap that opens the provider's page, so it is
//! needed in every mode.

use croffle_proto::v1;
use sqlx::{Postgres, Transaction};

use super::super::{Context, refused, running};
use super::{Origin, PREFIX, Plan, permitted, told};
use crate::config::ApprovalMode;
use crate::settings::{self, Approvals};
use crate::{Fault, events, integrations};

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
    /// Every category on Auto as well, for a request that only reads, asked
    /// for by the user's message in the app.
    Lookup,
}

impl Unasked {
    /// Whether the permission is not enough.
    fn needs_auto(&self) -> bool {
        !matches!(self, Self::Permitted)
    }

    fn covered(&self, approvals: &Approvals) -> bool {
        match self {
            Self::Permitted => true,
            Self::Setup(_) => approvals.mcp_setup == ApprovalMode::Auto,
            Self::Lookup => approvals.all_auto(),
        }
    }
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
    let looks_up = matches!(unasked, Unasked::Lookup);
    if (looks_up && origin != Origin::App)
        || (unasked.needs_auto() && !unasked.covered(&context.approvals().await?))
    {
        return Ok(None);
    }
    let found = if looks_up {
        let mut tx = context.pool.begin().await?;
        if !allowed(&mut tx, context, origin, &unasked).await? {
            return Ok(None);
        }
        // Holds nothing while it reads.
        tx.rollback().await?;
        Some(Box::pin(plan.look_up(context)).await)
    } else {
        None
    };
    let mut tx = context.pool.begin().await?;
    if !allowed(&mut tx, context, origin, &unasked).await? {
        return Ok(None);
    }
    let ran = match found {
        Some(found) => found.map(Some),
        None => plan.set_up(&mut tx, context).await,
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

/// Whether the bot's approvals cover `unasked`, which holds until `tx` ends,
/// as do the turn, its device, and the permission. A fault where the request
/// may not even be asked for.
async fn allowed(
    tx: &mut Transaction<'_, Postgres>,
    context: &Context<'_>,
    origin: Origin,
    unasked: &Unasked,
) -> Result<bool, Fault> {
    // Every lock comes before the rows; the rows as `settings` orders them.
    if unasked.needs_auto() {
        settings::lock_learning(tx, context.bot).await?;
    }
    match unasked {
        Unasked::Setup(Registry::Mcp) => settings::lock_mcp(tx).await?,
        Unasked::Setup(Registry::Integrations) => integrations::registry::lock(tx).await?,
        Unasked::Permitted | Unasked::Lookup => {}
    }
    running(&mut **tx, context).await?;
    settings::lock_writer(tx, context.device).await?;
    permitted(tx, context, origin).await?;
    if !unasked.needs_auto() {
        return Ok(true);
    }
    let approvals = settings::approvals_in(tx, context.bot, context.approval_mode).await?;
    Ok(unasked.covered(&approvals))
}
