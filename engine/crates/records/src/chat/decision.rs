//! What a device decides about a running turn: its approvals, and its end.

use crate::auth::{Auth, Kind};
use crate::chat::event;
use crate::db::PgPool;
use crate::events::Events;
use crate::{Fault, approvals};

/// A node action that may be dispatched: allowed by the risk classifier or
/// the approval mode, or approved by an active device. `text` is the
/// original action text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub session_id: i64,
    pub bot_id: i64,
    pub text: String,
}

/// Asks `turn` of `session` to stop, for the active `device`. `Conflict` when
/// it no longer runs there.
pub async fn cancel(
    pool: &PgPool,
    auth: &Auth,
    device: i64,
    session: i64,
    turn: i64,
) -> Result<(), Fault> {
    if session <= 0 || turn <= 0 {
        return Err(Fault::Invalid);
    }
    auth.check(device, Kind::Device).await?;
    let cancelled = sqlx::query(
        "UPDATE croffle.sessions SET cancel_requested = true \
         WHERE id = $1 AND (ai_turn = $2 OR $2 = ANY (parallel_turns))",
    )
    .bind(session)
    .bind(turn)
    .execute(pool)
    .await?;
    if cancelled.rows_affected() == 1 {
        return Ok(());
    }
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.sessions WHERE id = $1 AND NOT channel_only)",
    )
    .bind(session)
    .fetch_one(pool)
    .await?;
    Err(if exists {
        Fault::Conflict
    } else {
        Fault::Invalid
    })
}

/// Stores a decision with the checks of `Chat::decide`; an approval only of an
/// action that is a `/manage` request exactly when `management` is set, else
/// `Forbidden`.
pub async fn settle(
    (pool, events, auth): (&PgPool, &Events, &Auth),
    device: i64,
    approval_id: i64,
    approve: bool,
    management: bool,
) -> Result<Option<Action>, Fault> {
    if approval_id <= 0 {
        return Err(Fault::Invalid);
    }
    auth.check(device, Kind::Device).await?;
    let (state, kind) = if approve {
        ("approved", "approval_approved")
    } else {
        ("denied", "approval_denied")
    };
    let mut tx = pool.begin().await?;
    // The session row is locked first, as by the end of a turn, so its
    // turn cannot end between this check and the commit. The asking bot
    // is the one its `approval_requested` event names; without one,
    // only a direct chat's own bot, never a group's lead.
    let decided: Option<(i64, i64, String, bool)> = sqlx::query_as(
        "WITH s AS (\
             SELECT ss.id, ss.ai_turn, ss.parallel_turns, ss.cancel_requested, \
                 COALESCE((\
                     SELECT e.bot_id FROM croffle.events e \
                     WHERE e.approval_id = pa.id AND e.session_id = pa.session_id \
                       AND e.kind = 'approval_requested' \
                     ORDER BY e.cursor LIMIT 1), \
                     CASE WHEN cardinality(ss.members) = 0 THEN ss.bot_id END) AS bot_id \
             FROM croffle.sessions ss JOIN croffle.approvals pa ON pa.session_id = ss.id \
             WHERE pa.id = $1 FOR SHARE OF ss) \
         UPDATE croffle.approvals a \
         SET state = $2, decided_by = $3, decided_at = now() \
         FROM s \
         WHERE a.id = $1 AND a.state = 'pending' AND s.id = a.session_id \
           AND s.bot_id IS NOT NULL \
           AND ($4 OR starts_with(a.action, $5) = $6) \
           AND (a.ai_turn IS NULL OR (\
               (a.ai_turn = s.ai_turn OR a.ai_turn = ANY (s.parallel_turns)) \
               AND NOT s.cancel_requested)) \
         RETURNING a.session_id, s.bot_id, a.action, a.ai_turn IS NOT NULL",
    )
    .bind(approval_id)
    .bind(state)
    .bind(device)
    .bind(!approve)
    .bind(approvals::MANAGE)
    .bind(management)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((session_id, bot_id, text, ai)) = decided else {
        let managed: Option<bool> = sqlx::query_scalar(
            "SELECT starts_with(action, $2) FROM croffle.approvals WHERE id = $1",
        )
        .bind(approval_id)
        .bind(approvals::MANAGE)
        .fetch_optional(&mut *tx)
        .await?;
        return Err(match managed {
            None => Fault::Invalid,
            Some(managed) if approve && managed != management => Fault::Forbidden,
            Some(_) => Fault::Conflict,
        });
    };
    // The approval row stays locked until commit: a revocation that
    // landed after the first check still voids this decision.
    auth.check(device, Kind::Device).await?;
    let decision = event(kind, bot_id, session_id, approval_id, "");
    crate::events::append_in(&mut tx, device, decision).await?;
    tx.commit().await?;
    events.notify();
    Ok((approve && !ai).then_some(Action {
        session_id,
        bot_id,
        text,
    }))
}
