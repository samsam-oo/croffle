//! The creating engine orders the public log. A peer speaks only for its own
//! accounts. The host proposes a roster before sending history; each peer
//! admits its local seats under its own directory locks, then checks again
//! when committing. Neither a draft nor a disclosure rule is a wire type.

mod admission;
mod delivery;
mod posts;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json;
use sqlx::{PgConnection, Postgres, Transaction};

use super::{Fault, Message, Timeline, id, normalize_roster, policy};
use crate::federation::{enqueue, settings};

pub(super) use delivery::{audience, broadcast, departure};
pub(super) use posts::{expand, leave, submit};

type Selection = Vec<(String, Vec<i64>)>;

// Even worst-case JSON escaping of 4096 bytes of permitted message text
// leaves room for all the IDs, selectors and framing within one MiB.
const PAGE: usize = 96;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    actor: String,
    header: Timeline,
    seats: Selection,
    prior: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    room: String,
    epoch: String,
    action: Action,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Offer {
        proposal: Box<Proposal>,
    },
    Ready,
    Install {
        at: usize,
        messages: Vec<Message>,
    },
    More {
        at: usize,
    },
    Append {
        at: usize,
        messages: Vec<Message>,
    },
    Submit {
        messages: Vec<Message>,
    },
    Proof {
        author: String,
        item: String,
        digest: String,
    },
    Expand {
        actor: String,
        known: Selection,
        members: Selection,
        owned: Vec<(i64, String)>,
    },
    Leave {
        actor: String,
    },
    Left {
        actor: String,
        next: String,
    },
    End,
}

async fn send(
    db: &mut PgConnection,
    domain: &str,
    room: &str,
    epoch: &str,
    action: Value,
) -> Result<(), Fault> {
    let mut body = json!({"room": room, "epoch": epoch});
    body["action"] = action;
    enqueue(db, domain, "room", body).await
}

async fn epoch(db: &mut PgConnection, room: &str, origin: Option<&str>) -> Result<String, Fault> {
    sqlx::query_scalar(
        "SELECT federation_epoch FROM croffle.local_rooms WHERE id = $1 AND status = 'active' \
         AND origin IS NOT DISTINCT FROM $2 AND federation_epoch IS NOT NULL FOR UPDATE",
    )
    .bind(room)
    .bind(origin)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Conflict)
}

async fn remote(db: &mut PgConnection, domain: &str, author: &str) -> Result<(), Fault> {
    if !policy::valid_id(author)
        || !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT FROM croffle.remote_people WHERE id = $1 AND domain = $2)",
        )
        .bind(author)
        .bind(domain)
        .fetch_one(db)
        .await?
    {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

async fn hosted(
    db: &mut PgConnection,
    domain: &str,
    room: &str,
    expected: &str,
) -> Result<(), Fault> {
    if epoch(db, room, None).await? != expected
        || !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT FROM croffle.room_peers WHERE room = $1 AND domain = $2)",
        )
        .bind(room)
        .bind(domain)
        .fetch_one(db)
        .await?
    {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

pub(crate) async fn receive(
    tx: &mut Transaction<'_, Postgres>,
    domain: &str,
    body: Value,
) -> Result<(), Fault> {
    let Envelope {
        room,
        epoch: token,
        action,
    } = serde_json::from_value(body).map_err(|_| Fault::Invalid)?;
    if !policy::valid_id(&room) || !policy::valid_id(&token) {
        return Err(Fault::Invalid);
    }
    let room = room.as_str();
    let token = token.as_str();
    match action {
        Action::Offer { proposal } => admission::offer(tx, domain, room, token, *proposal).await,
        Action::Ready => {
            hosted(tx, domain, room, token).await?;
            delivery::ready(tx, domain, room, token).await
        }
        Action::More { at } => {
            hosted(tx, domain, room, token).await?;
            delivery::more(tx, domain, room, token, at).await
        }
        Action::Install { at, messages } => {
            admission::install(tx, domain, room, token, at, messages).await
        }
        Action::Submit { messages } => {
            hosted(tx, domain, room, token).await?;
            if sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT FROM croffle.room_peers WHERE room = $1 AND NOT ready)",
            )
            .bind(room)
            .fetch_one(&mut **tx)
            .await?
            {
                return Err(Fault::Forbidden);
            }
            posts::post(tx, domain, room, messages).await
        }
        Action::Proof {
            author,
            item,
            digest,
        } => {
            remote(tx, domain, &author).await?;
            posts::proof(tx, room, token, &author, &item, &digest).await
        }
        Action::Append { at, messages } => {
            if epoch(tx, room, Some(domain)).await? != token {
                return Err(Fault::Conflict);
            }
            posts::append(tx, domain, room, token, at, messages).await
        }
        Action::Expand {
            actor,
            mut known,
            mut members,
            owned,
        } => {
            remote(tx, domain, &actor).await?;
            normalize_roster(&mut known)?;
            normalize_roster(&mut members)?;
            posts::check_owned(&members, &actor, &owned)?;
            // expand_as takes the user locks before the room lock. It
            // rechecks the full reviewed roster under that lock.
            let current: Option<String> = sqlx::query_scalar(
                "SELECT federation_epoch FROM croffle.local_rooms WHERE id = $1 AND origin IS NULL \
                 AND status = 'active' AND federation_epoch IS NOT NULL",
            )
            .bind(room)
            .fetch_optional(&mut **tx)
            .await?;
            if current.as_deref() != Some(token) {
                return Err(Fault::Conflict);
            }
            super::expand::expand_as(tx, room, &actor, known, members, owned).await
        }
        Action::Leave { actor } => {
            hosted(tx, domain, room, token).await?;
            remote(tx, domain, &actor).await?;
            super::depart(tx, room, &actor).await
        }
        Action::Left { actor, next } => {
            if !policy::valid_id(&next)
                || next == token
                || epoch(tx, room, Some(domain)).await? != token
            {
                return Err(Fault::Conflict);
            }
            posts::left(tx, room, token, &actor, &next).await
        }
        Action::End => delivery::end(tx, room, domain).await,
    }
}

/// The wire worker runs these hooks inside the control transaction. A
/// revoked room must not drain its old messages before its closure notice.
pub(crate) use delivery::{closures, deliverable, rejected};
