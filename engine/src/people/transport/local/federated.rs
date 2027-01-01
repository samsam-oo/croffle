//! The creating engine orders the public log. A peer speaks only for its own
//! accounts. The host proposes a roster before sending history; each peer
//! admits its local seats under its own directory locks, then checks again
//! when committing. Private drafts never go on the wire.

mod admission;
mod delivery;
mod pending;
mod posts;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json;
use sqlx::{PgConnection, Postgres, Transaction};

use super::{Fault, Member, Message, Timeline, id, normalize_roster, normalize_seats, policy};
use crate::federation::{enqueue_needing, settings, supports};
use crate::people::{edits, files};

pub(super) use delivery::{audience, broadcast, departure};
pub(crate) use pending::{PendingPost, discard, resend, unsent, waiting};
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

/// What a server without links decodes, and refuses with anything beside it.
const OLD_KINDS: [&str; 6] = ["message", "reply", "offer", "confirm", "cancel", "decision"];
const OLD_FIELDS: [&str; 10] = [
    "id",
    "author",
    "kind",
    "target",
    "reply_to",
    "text",
    "via_bot",
    "target_bot",
    "author_bot",
    "batch",
];

/// What every server must support that stores `messages`, a JSON array. All that
/// take files or changes of posts take the other additions.
fn needs(messages: &Value) -> Vec<&'static str> {
    let old = |message: &Value| {
        message["kind"]
            .as_str()
            .is_some_and(|kind| OLD_KINDS.contains(&kind))
            && message
                .as_object()
                .is_some_and(|fields| fields.keys().all(|key| OLD_FIELDS.contains(&key.as_str())))
    };
    let messages = messages.as_array().map_or(&[][..], Vec::as_slice);
    if messages.iter().all(old) {
        return Vec::new();
    }
    let with = |key: &str| messages.iter().any(|message| !message[key].is_null());
    let mut needs = vec!["room_log"];
    needs.extend(with("files").then_some(files::FEATURE));
    needs.extend(with("of").then_some(edits::FEATURE));
    needs.extend(
        messages
            .iter()
            .any(|message| {
                message["kind"] == edits::REACT
                    && (!message["author_bot"].is_null()
                        || message["emoji"]
                            .as_str()
                            .is_some_and(|emoji| !edits::legacy_emoji(emoji)))
            })
            .then_some(edits::REACTIONS),
    );
    needs
}

/// Without these an entry stays the same one under the same number. An older
/// server uses the time of arrival and shows no quoted post.
const ADDITIONS: [&str; 2] = ["sent_at", "quote"];

fn strip(message: &mut Value, fields: &[&str]) {
    if let Some(message) = message.as_object_mut() {
        for field in fields {
            message.remove(*field);
        }
    }
}

/// Leaves [`ADDITIONS`] out of a queued delivery. Whether every version then
/// takes it. The proof of an author elsewhere covers the quote, and the
/// receiver would refuse a post without it: only history, which needs no
/// proof, and posts of people here can lose theirs.
pub(crate) async fn simplify(db: &mut PgConnection, body: &mut Value) -> Result<bool, Fault> {
    let action = &mut body["action"];
    let op = action["op"].as_str().unwrap_or_default();
    let (history, append) = (op == "install", op == "append");
    for message in action["messages"].as_array_mut().into_iter().flatten() {
        let free = history
            || append
                && !message["quote"].is_null()
                && sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT FROM croffle.users WHERE id = $1)",
                )
                .bind(message["author"].as_str())
                .fetch_one(&mut *db)
                .await?;
        strip(message, if free { &ADDITIONS } else { &["sent_at"] });
    }
    Ok(needs(&action["messages"]).is_empty() && roster_needs(action).is_empty())
}

/// What every server must support that takes the roster an `offer` brings.
fn roster_needs(action: &Value) -> Vec<&'static str> {
    <Vec<Member>>::deserialize(&action["proposal"]["header"]["members"])
        .map(|members| policy::needed(&members).collect())
        .unwrap_or_default()
}

/// The names of those of `users` whose server cannot store what the room
/// holds, besides [`ADDITIONS`]. Leaving entries out for them would give one
/// post two numbers.
async fn outdated(
    db: &mut PgConnection,
    timeline: &Timeline,
    users: &[&str],
) -> Result<Vec<String>, Fault> {
    let mut messages = json!(timeline.messages);
    for message in messages.as_array_mut().into_iter().flatten() {
        strip(message, &ADDITIONS);
    }
    let mut needed = needs(&messages);
    needed.extend(policy::needed(&timeline.members));
    behind(db, users, &needed).await
}

/// The names of those of `users` whose server does not support all `needed`.
async fn behind(
    db: &mut PgConnection,
    users: &[&str],
    needed: &[&str],
) -> Result<Vec<String>, Fault> {
    if needed.is_empty() {
        return Ok(Vec::new());
    }
    let remote: Vec<(String, String)> = sqlx::query_as(
        "SELECT name, domain FROM croffle.remote_people WHERE id = ANY($1) ORDER BY name, id",
    )
    .bind(users)
    .fetch_all(&mut *db)
    .await?;
    let mut names = Vec::new();
    for (name, domain) in remote {
        for feature in needed {
            if !supports(db, &domain, feature).await? {
                names.push(name);
                break;
            }
        }
    }
    Ok(names)
}

/// [`behind`] for a new chat of `me` with `others`, who bring as many `bots`
/// together.
pub(crate) async fn outdated_crowd(
    db: &mut PgConnection,
    others: &[(String, Vec<i64>)],
    bots: usize,
) -> Result<Vec<String>, Fault> {
    let users: Vec<&str> = others.iter().map(|(user, _)| user.as_str()).collect();
    let needed: Vec<&str> = policy::large(others.len() + 1, bots).into_iter().collect();
    behind(db, &users, &needed).await
}

/// Whose servers keep `room` from getting the audience `members` that `me`
/// wants, by name, or nothing when none does. Nobody may be left on one that
/// only orders the room. Admission checks everything else, and this again.
pub(crate) async fn outdated_guests(
    db: &mut PgConnection,
    room: &str,
    me: &str,
    members: &[(String, Vec<i64>)],
) -> Result<Option<Vec<String>>, Fault> {
    let found: Option<(Json<Timeline>, Option<String>)> = sqlx::query_as(
        "SELECT croffle.room_document(r.timeline, r.past), r.origin FROM croffle.local_rooms r \
         JOIN croffle.local_members m ON m.room = r.id AND m.user_id = $2 AND NOT m.departed \
         WHERE r.id = $1 AND r.status = 'active'",
    )
    .bind(room)
    .bind(me)
    .fetch_optional(&mut *db)
    .await?;
    let Some((Json(timeline), origin)) = found else {
        return Ok(None);
    };
    let users: Vec<&str> = members.iter().map(|(user, _)| user.as_str()).collect();
    let mut messages = json!(timeline.messages);
    for message in messages.as_array_mut().into_iter().flatten() {
        strip(message, &ADDITIONS);
    }
    let mut needed = needs(&messages);
    needed.extend(policy::needed(&timeline.members));
    // Whoever left and stays away still counts, with their bots.
    let mut people = members.len();
    let mut bots = members.iter().map(|(_, ids)| ids.len()).sum();
    for member in timeline.members.iter().filter(|m| m.left_after.is_some()) {
        if users.contains(&member.id.as_str()) {
            needed.push(policy::REJOIN);
        } else {
            people += 1;
            bots += usize::from(member.bot.is_some()) + member.bots.len();
        }
    }
    needed.extend(policy::large(people, bots));
    let names = behind(db, &users, &needed).await?;
    if !names.is_empty() {
        return Ok(Some(names));
    }
    if let Some(origin) = origin {
        for feature in needed {
            if !supports(db, &origin, feature).await? {
                return Ok(Some(names));
            }
        }
    }
    Ok(None)
}

async fn send(
    db: &mut PgConnection,
    domain: &str,
    room: &str,
    epoch: &str,
    action: Value,
) -> Result<(), Fault> {
    let mut needs = needs(&action["messages"]);
    needs.extend(roster_needs(&action));
    let mut body = json!({"room": room, "epoch": epoch});
    body["action"] = action;
    enqueue_needing(db, domain, "room", body, &needs).await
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
pub(crate) use delivery::{closures, deliverable, rejected, sever, withdrawn};

#[cfg(test)]
mod tests {
    use super::*;

    fn message() -> Value {
        json!({"id":"a", "author":"b", "kind":"message", "target":null, "reply_to":null,
               "text":"Hello", "via_bot":false, "target_bot":2, "batch":"c"})
    }

    #[test]
    fn only_entries_older_servers_refuse_need_a_newer_one() {
        assert!(needs(&Value::Null).is_empty());
        assert!(needs(&json!([message(), message()])).is_empty());
        let member =
            |id: &str| json!({"id":id.repeat(32), "name":"Robin", "bot":null, "allow_bots":false});
        let roster = |members: &[Value]| json!({"proposal":{"header":{"members":members}}});
        let mut members = vec![member("a"); 8];
        assert!(roster_needs(&roster(&members)).is_empty());
        members[0]["joined_after"] = json!(4);
        members[0]["earlier"] = json!([{"joined_after":0, "left_after":2, "bots":[]}]);
        assert_eq!(roster_needs(&roster(&members)), ["rejoin"]);
        members.push(member("b"));
        assert_eq!(roster_needs(&roster(&members)), ["rejoin", "large_rooms"]);
        for (key, value) in [("kind", json!("note")), ("quote", json!("a"))] {
            let mut newer = message();
            newer[key] = value;
            assert_eq!(needs(&json!([message(), newer])), ["room_log"], "{key}");
        }
        let mut with_files = message();
        with_files["files"] = json!([{"id":"a"}]);
        assert_eq!(
            needs(&json!([message(), with_files])),
            ["room_log", "files"]
        );
        let mut reaction = message();
        reaction["kind"] = json!("react");
        reaction["of"] = json!("a");
        reaction["emoji"] = json!("👍");
        assert_eq!(needs(&json!([reaction])), ["room_log", "edits"]);
        let mut unicode = reaction.clone();
        unicode["emoji"] = json!("👩🏽‍💻");
        assert_eq!(needs(&json!([unicode])), ["room_log", "edits", "reactions"]);
        let mut bot = reaction.clone();
        bot["via_bot"] = json!(true);
        bot["author_bot"] = json!(7);
        assert_eq!(needs(&json!([bot])), ["room_log", "edits", "reactions"]);
        assert_eq!(
            needs(&json!([with_files, reaction])),
            ["room_log", "files", "edits"]
        );
    }
}
