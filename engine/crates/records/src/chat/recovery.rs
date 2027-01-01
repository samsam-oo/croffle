//! Durable pre-dispatch fence. A recorded intent means an effect is possible,
//! not that the operation succeeded. Never clear the fence on a tool error:
//! even a failed script or a lost response may have changed the outside world.

use crate::Fault;
use crate::db::PgPool;

/// Conservative fallback for logs written before the durable fence existed.
/// `x` is a tool/approval event. Only known, engine-defined read labels are
/// replay-safe; external programs and server-provided MCP hints never are.
#[macro_export]
macro_rules! restart_effect {
    () => {
        "x.text !~ '^/(recent|read(@[0-9]+)?|history|files|doc (read|search|context|history)|memory read|thread read|task (list|read)|schedule (now|list)|skill (list|read)|nodes (list|capabilities)|bots (list|status|read)|friends list|mcp (list|query)|job (list|read)|(discord|slack) (connections|channels|recent|history|thread|message|around|search|attachments|read_file|info|permissions)|webhook connections)\\M'"
    };
}

/// Bound retained call identities independently of model/tool limits.
pub const MAX_CALL_BYTES: usize = 32 * 1024;

/// Commit before polling any potentially mutating operation. Failure to
/// checkpoint refuses execution. The turn check also serializes with Stop.
pub async fn fence(
    pool: &PgPool,
    session: i64,
    bot: i64,
    turn: i64,
    calls: &[u8],
) -> Result<(), Fault> {
    if calls.len() > MAX_CALL_BYTES {
        return Err(Fault::Limited);
    }
    let mut tx = pool.begin().await?;
    super::turn_runs(&mut *tx, session, bot, turn).await?;
    let saved = sqlx::query(
        "UPDATE croffle.event_records SET restart_blocked = true, restart_calls = $2 \
         WHERE cursor = $1 AND session_id = $3 AND kind = 'ai_started'",
    )
    .bind(turn)
    .bind(calls)
    .bind(session)
    .execute(&mut *tx)
    .await?;
    if saved.rows_affected() != 1 {
        return Err(Fault::Conflict);
    }
    // The question continuation must inherit the same snapshot atomically.
    // Otherwise a crash between two commits could forget an uncertain call.
    sqlx::query(
        "UPDATE croffle.asking SET prior_calls = $2 \
         WHERE turn = $1 AND expires_at IS NULL AND resume_turn IS NULL \
             AND (status = 'pending' OR answers IS NOT NULL)",
    )
    .bind(turn)
    .bind(calls)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Internal metadata, unlike public event text, does not go through views.
/// Ignore abandoned rows whose device, bot, session or visible event is gone.
pub async fn waiting(pool: &PgPool, session: i64) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.event_records r \
         JOIN croffle.events e ON e.cursor = r.cursor \
         JOIN croffle.sessions s ON s.id = r.session_id \
         JOIN croffle.devices d ON d.id = r.actor_id AND d.kind = 'device' \
         JOIN croffle.bots b ON b.id = r.bot_id \
         WHERE r.session_id = $1 AND r.restart_state IN ('pending', 'notice'))",
    )
    .bind(session)
    .fetch_one(pool)
    .await?)
}
