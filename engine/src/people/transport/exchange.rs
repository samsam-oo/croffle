//! Machine-only ingress. An invitation can add one member; after that the
//! verifier of a room key, not an author supplied by the client, identifies
//! a guest. There is no operation for starting a room or changing a grant.

use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use sqlx::types::Json;
use tokio::sync::Semaphore;

use super::{AppState, Exchange, Fault, INVITE, Member, ROOM, Timeline, auth, policy};
use crate::accounts::Workspaces as _;
use crate::ingress::ClientAddr;
use crate::{api, http};

static IN_FLIGHT: Semaphore = Semaphore::const_new(32);

fn credentials(request: &Request) -> Result<(bool, [u8; 32]), Fault> {
    let client = request
        .extensions()
        .get::<ClientAddr>()
        .ok_or(Fault::Forbidden)?;
    if !client.https() && !super::super::loopback(request.headers(), client) {
        return Err(Fault::Forbidden);
    }
    let mut headers = request.headers().get_all(header::AUTHORIZATION).iter();
    let (Some(value), None) = (headers.next(), headers.next()) else {
        return Err(Fault::Unauthorized);
    };
    let (scheme, key) = value
        .to_str()
        .ok()
        .and_then(|v| v.split_once(' '))
        .ok_or(Fault::Unauthorized)?;
    if !matches!(scheme, INVITE | ROOM) || !super::valid_key(key) {
        return Err(Fault::Unauthorized);
    }
    Ok((scheme == INVITE, auth::digest(key.as_bytes())))
}

pub(crate) async fn exchange(State(state): State<AppState>, request: Request) -> Response {
    let (invite, digest) = match credentials(&request) {
        Ok(auth) => auth,
        Err(fault) => return http::fault(fault),
    };
    let Ok(_permit) = IN_FLIGHT.try_acquire() else {
        return http::fault(Fault::Limited);
    };
    let op: Exchange = match api::read_json_within(request, http::MAX_PEOPLE_BYTES).await {
        Ok(op) => op,
        Err(response) => return response,
    };
    if invite != matches!(op, Exchange::Join { .. }) {
        return http::fault(Fault::Unauthorized);
    }
    match route(&state, op, &digest).await {
        Ok(Some(timeline)) => api::respond(StatusCode::OK, &timeline),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(fault) => http::fault(fault),
    }
}

/// Find the hosting workspace, not a caller identity. Only server-created
/// external hosts are registered. Authentication still takes place against
/// the exact invitation or guest key in that host's database.
async fn route(state: &AppState, op: Exchange, digest: &[u8]) -> Result<Option<Timeline>, Fault> {
    let room = match &op {
        Exchange::Join { room, .. } => {
            admit(state.accounts.control()).await?;
            room
        }
        Exchange::Pull { room, .. } | Exchange::Post { room, .. } | Exchange::Close { room } => {
            room
        }
    };
    let host: String =
        sqlx::query_scalar("SELECT user_id FROM croffle.people_hosts WHERE room = $1")
            .bind(room)
            .fetch_optional(state.accounts.control())
            .await?
            .ok_or(Fault::Unauthorized)?;
    let workspace = state.accounts.workspace(&host).await?;
    handle(&workspace.pool, op, digest).await
}

async fn handle(pool: &PgPool, op: Exchange, digest: &[u8]) -> Result<Option<Timeline>, Fault> {
    let (room, message) = match op {
        Exchange::Join {
            room,
            member,
            key_hash,
        } => {
            return redeem(pool, &room, member, &key_hash, digest)
                .await
                .map(Some);
        }
        Exchange::Pull { room, known } => {
            let snapshot: Option<Json<Timeline>> = sqlx::query_scalar(
                "SELECT CASE WHEN r.version = $3 THEN NULL ELSE r.timeline END \
                 FROM croffle.people_guests g JOIN croffle.people_rooms r ON g.room = r.id \
                 WHERE g.room = $1 AND g.key_hash = $2 AND r.origin IS NULL AND r.local_version IS NULL",
            )
            .bind(room)
            .bind(digest)
            .bind(known)
            .fetch_optional(pool)
            .await?
            .ok_or(Fault::Unauthorized)?;
            if snapshot.as_ref().is_some_and(|room| room.direct) {
                return Err(Fault::Unauthorized);
            }
            return Ok(snapshot.map(|json| json.0));
        }
        Exchange::Post { room, message } => (room, Some(message)),
        Exchange::Close { room } => (room, None),
    };

    let mut tx = pool.begin().await?;
    let (member, Json(mut timeline)): (String, Json<Timeline>) = sqlx::query_as(
        "SELECT g.member, r.timeline FROM croffle.people_guests g \
         JOIN croffle.people_rooms r ON g.room = r.id \
         WHERE g.room = $1 AND g.key_hash = $2 AND r.origin IS NULL AND r.local_version IS NULL FOR UPDATE OF r",
    )
    .bind(room)
    .bind(digest)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Unauthorized)?;
    if timeline.direct {
        return Err(Fault::Unauthorized);
    }
    if let Some(message) = message {
        if super::append(&mut timeline, &member, message)? {
            super::save(&mut tx, &timeline).await?;
        }
    } else if timeline.status != "closed" {
        super::transition(&mut tx, &mut timeline, "closed").await?;
    }
    tx.commit().await?;
    crate::changes::publish(pool, croffle_proto::v1::RpcMethod::PeopleChange);
    Ok(Some(timeline))
}

/// An independent, bounded redemption budget. Even failed guesses count;
/// they cannot consume any part of the device-pairing allowance.
async fn admit(pool: &PgPool) -> Result<(), Fault> {
    let result = sqlx::query(
        "INSERT INTO croffle.people_redemptions AS r (minute, attempts) \
         VALUES (date_trunc('minute', clock_timestamp()), 1) \
         ON CONFLICT (workspace_id, singleton) DO UPDATE SET minute = excluded.minute, \
         attempts = CASE WHEN excluded.minute > r.minute THEN 1 ELSE r.attempts + 1 END \
         WHERE excluded.minute > r.minute OR r.attempts < 100",
    )
    .execute(pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(Fault::Limited);
    }
    Ok(())
}

async fn redeem(
    pool: &PgPool,
    room: &str,
    member: Member,
    key_hash: &str,
    digest: &[u8],
) -> Result<Timeline, Fault> {
    if !super::valid_key(key_hash) || !member.bots.is_empty() || member.joined_after != 0 {
        return Err(Fault::Invalid);
    }
    let mut tx = pool.begin().await?;
    // The room lock precedes any write to an invite, including expiry and
    // the host starting the room. Check expiry again *after* acquiring it.
    let Json(mut timeline): Json<Timeline> = sqlx::query_scalar(
        "SELECT r.timeline FROM croffle.people_rooms r JOIN croffle.people_invites i ON i.room = r.id \
         WHERE r.id = $1 AND i.token_hash = $2 AND r.origin IS NULL AND r.local_version IS NULL FOR UPDATE OF r",
    )
    .bind(room)
    .bind(digest)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Unauthorized)?;
    let used = sqlx::query(
        "DELETE FROM croffle.people_invites WHERE room = $1 AND token_hash = $2 \
         AND expires_at > clock_timestamp()",
    )
    .bind(room)
    .bind(digest)
    .execute(&mut *tx)
    .await?;
    if used.rows_affected() != 1 || timeline.status != "open" {
        return Err(Fault::Unauthorized);
    }
    if timeline.members.len() >= policy::MAX_MEMBERS {
        return Err(Fault::Limited);
    }
    if timeline.members.iter().any(|m| m.id == member.id) {
        return Err(Fault::Conflict);
    }
    timeline.members.push(member);
    policy::validate(&timeline)?;
    let result = sqlx::query(
        "INSERT INTO croffle.people_guests (room, member, key_hash) \
         VALUES ($1, $2, decode($3, 'hex')) ON CONFLICT DO NOTHING",
    )
    .bind(room)
    .bind(&timeline.members.last().ok_or(Fault::Invalid)?.id)
    .bind(key_hash)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() != 1 {
        return Err(Fault::Conflict);
    }
    super::save(&mut tx, &timeline).await?;
    tx.commit().await?;
    crate::changes::publish(pool, croffle_proto::v1::RpcMethod::PeopleChange);
    Ok(timeline)
}
