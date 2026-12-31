//! Machine-only ingress. The verifier of a room key, not an author supplied
//! by the client, identifies a guest. There is no operation for joining or
//! starting a room or for changing a grant.

use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use sqlx::types::Json;
use tokio::sync::Semaphore;

use super::{AppState, Exchange, Fault, ROOM, Timeline, auth};
use crate::accounts::Workspaces as _;
use crate::ingress::ClientAddr;
use crate::{api, http};

static IN_FLIGHT: Semaphore = Semaphore::const_new(32);

fn credentials(request: &Request) -> Result<[u8; 32], Fault> {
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
    if scheme != ROOM || !super::valid_key(key) {
        return Err(Fault::Unauthorized);
    }
    Ok(auth::digest(key.as_bytes()))
}

pub(crate) async fn exchange(State(state): State<AppState>, request: Request) -> Response {
    let digest = match credentials(&request) {
        Ok(digest) => digest,
        Err(fault) => return http::fault(fault),
    };
    let Ok(_permit) = IN_FLIGHT.try_acquire() else {
        return http::fault(Fault::Limited);
    };
    let op: Exchange = match api::read_json_within(request, http::MAX_PEOPLE_BYTES).await {
        Ok(op) => op,
        Err(response) => return response,
    };
    match route(&state, op, &digest).await {
        Ok(Some(timeline)) => api::respond(StatusCode::OK, &timeline),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(fault) => http::fault(fault),
    }
}

/// Find the hosting workspace, not a caller identity. Only server-created
/// external hosts are registered. Authentication still takes place against
/// the exact guest key in that host's database.
async fn route(state: &AppState, op: Exchange, digest: &[u8]) -> Result<Option<Timeline>, Fault> {
    let (Exchange::Pull { room, .. } | Exchange::Post { room, .. } | Exchange::Close { room }) =
        &op;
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
        Exchange::Pull { room, known } => {
            let snapshot: Option<Json<Timeline>> = sqlx::query_scalar(
                "SELECT CASE WHEN r.version = $3 THEN NULL ELSE r.timeline END \
                 FROM croffle.people_guests g JOIN croffle.people_rooms r ON g.room = r.id \
                 WHERE g.room = $1 AND g.key_hash = $2 AND r.origin IS NULL AND r.local_version IS NULL",
            )
            .bind(&room)
            .bind(digest)
            .bind(known)
            .fetch_optional(pool)
            .await?
            .ok_or(Fault::Unauthorized)?;
            if snapshot.as_ref().is_some_and(|room| room.direct) {
                return Err(Fault::Unauthorized);
            }
            if snapshot.as_ref().is_some_and(|r| r.status == "closed") {
                told(pool, &room, digest).await?;
            }
            return Ok(snapshot.map(|json| json.0));
        }
        Exchange::Post { room, message } => (room, Some(*message)),
        Exchange::Close { room } => (room, None),
    };

    let mut tx = pool.begin().await?;
    let (member, Json(mut timeline)): (String, Json<Timeline>) = sqlx::query_as(
        "SELECT g.member, r.timeline FROM croffle.people_guests g \
         JOIN croffle.people_rooms r ON g.room = r.id \
         WHERE g.room = $1 AND g.key_hash = $2 AND r.origin IS NULL AND r.local_version IS NULL FOR UPDATE OF r",
    )
    .bind(&room)
    .bind(digest)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Unauthorized)?;
    if timeline.direct {
        return Err(Fault::Unauthorized);
    }
    let closing = message.is_none();
    if let Some(message) = message {
        if super::append(&mut timeline, &member, message)? {
            super::save(&mut tx, &timeline).await?;
        }
    } else if timeline.status != "closed" {
        super::transition(&mut tx, &mut timeline, "closed").await?;
    }
    tx.commit().await?;
    crate::changes::publish(pool, croffle_proto::v1::RpcMethod::PeopleChange);
    if closing {
        told(pool, &room, digest).await?;
    }
    Ok(Some(timeline))
}

/// Notes that this guest's engine got the closed room, the last thing it ever
/// asks for: a host has no address to tell it at
/// ([`crate::people::invitation_rooms`]). A host sends no posts to itself, so
/// in its rooms `people_sent` has only these marks, by member.
async fn told(pool: &PgPool, room: &str, digest: &[u8]) -> Result<(), Fault> {
    sqlx::query(
        "INSERT INTO croffle.people_sent (room, id, digest) \
         SELECT room, member, key_hash FROM croffle.people_guests \
         WHERE room = $1 AND key_hash = $2 ON CONFLICT DO NOTHING",
    )
    .bind(room)
    .bind(digest)
    .execute(pool)
    .await?;
    Ok(())
}
