//! Approvals that end without a decision.

use croffle_proto::v1;
use sqlx::{Postgres, Transaction};

use crate::{Fault, events};

/// Start of the approval text of every `/manage` request; its operation
/// follows.
pub(crate) const MANAGE: &str = "/manage ";
/// Text of the `approval_denied` event that closes an approval whose turn
/// ended before anyone decided it.
pub const EXPIRED: &str = "expired";

/// An approval closed without a decision: its ID, the device that requested
/// it, its session, and the bot that asked.
pub(crate) type Closed = (i64, i64, i64, i64);

/// Appends the `approval_denied` event [`EXPIRED`] of each of `closed`.
pub(crate) async fn expired(
    tx: &mut Transaction<'_, Postgres>,
    closed: Vec<Closed>,
) -> Result<(), Fault> {
    for (approval, device, session, bot) in closed {
        let denied = v1::Event {
            kind: "approval_denied".to_owned(),
            bot_id: bot,
            session_id: session,
            approval_id: approval,
            text: EXPIRED.to_owned(),
            ..v1::Event::default()
        };
        events::append_in(tx, device, denied).await?;
    }
    Ok(())
}

/// Denies every request of `bot` that still waits for an approval, as when
/// its turn ends; the waiting calls end with `Forbidden`. For the
/// transaction that takes the permission away, which holds its row locked
/// and not yet the event log; notify after commit.
pub(crate) async fn revoke_manage(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
) -> Result<(), Fault> {
    // The turn's own bot: in a group, the member that asked.
    let closed: Vec<Closed> = sqlx::query_as(
        "WITH open AS (\
             SELECT a.id, t.bot_id FROM croffle.approvals a \
             JOIN croffle.events t ON t.cursor = a.ai_turn \
             WHERE a.state = 'pending' AND starts_with(a.action, $2) AND t.bot_id = $1 \
             ORDER BY a.id FOR UPDATE OF a) \
         UPDATE croffle.approvals a \
         SET state = 'denied', decided_by = a.requested_by, decided_at = now() \
         FROM open WHERE a.id = open.id \
         RETURNING a.id, a.requested_by, a.session_id, open.bot_id",
    )
    .bind(bot)
    .bind(MANAGE)
    .fetch_all(&mut **tx)
    .await?;
    expired(tx, closed).await
}
