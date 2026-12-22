//! Settings → Connected apps: what the user manages of the agents connected
//! to a bot over MCP. `POST /api/connect` (JSON of at most
//! [`MAX_CONNECT_BYTES`]) takes `{"op":"…","bot_id":n,…}` with one of these:
//!
//! - `get`: changes nothing;
//! - `profile` with `name`, `description`, and `capabilities`: how the bot
//!   introduces itself to connected agents;
//! - `permissions` with `id` and `scopes`: what a connection may do from now
//!   on, never more than the user allowed when it was connected;
//! - `disconnect` with `id`: ends a connection and deletes its items;
//! - `share` with `title` and `body`, and `unshare` with `id`: the notes any
//!   connection of the bot with `knowledge:read` can read;
//! - `send` with `grant_id` and `text`: a message to a connected agent;
//! - `reply` with `id` and `text`: the same, answering one of its items. A
//!   task takes one reply, its result;
//! - `dismiss` with `id`: declines a pending item;
//! - `publish` with `id` and `title`: shares pending information as a note.
//!
//! Every answer is the bot's state after the request: `{"url":"…"|null,
//! "profile":{"name":"…","description":"…","capabilities":["…"]},
//! "grants":[{"id":n,"client_name":"…","scopes":["…"],
//! "allowed_scopes":["…"],"last_used_ms":n|null}],
//! "notes":[{"id":n,"title":"…","body":"…"}],
//! "items":[{"id":n,"grant_id":n,"kind":"…","text":"…","reply_to":n|null,
//! "status":"…","created_ms":n}]}`, each list newest first. `url` is the MCP
//! endpoint, `null` when this origin cannot serve it. `items` holds at most
//! [`MAX_ITEMS`]; pending ones displace handled ones.
//!
//! The route needs `Authorization: Bearer <key>` of an active device.
//! `invalid` for text out of bounds or credential-shaped, and for an ID the
//! bot does not have; `conflict` for an item that was already handled;
//! `limited` past [`MAX_NOTES`]. Nothing here acts on what an agent sent:
//! it is only shown, and the user decides.

use std::ops::RangeInclusive;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgExecutor, PgPool, Postgres, Transaction};

use crate::api::{device, read_json_within, respond};
use crate::documents::Unique;
use crate::http::{self, AppState, MAX_CONNECT_BYTES};
use crate::ingress::ClientAddr;
use crate::{Fault, guard};

/// Longest profile name and capability, in bytes.
const MAX_NAME_BYTES: usize = 64;
/// Longest profile description, in bytes.
const MAX_DESCRIPTION_BYTES: usize = 1024;
/// Most capabilities of a profile.
const MAX_CAPABILITIES: usize = 16;
/// Longest note title, in bytes.
const MAX_TITLE_BYTES: usize = 128;
/// Longest note body and message, in bytes.
const MAX_TEXT_BYTES: usize = 8192;
/// Most shared notes of one bot.
const MAX_NOTES: i64 = 64;
/// Most items in one answer.
const MAX_ITEMS: i64 = 100;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Op {
    // Braces, so that unknown fields are refused here too.
    Get {},
    Profile {
        name: String,
        description: String,
        capabilities: Vec<String>,
    },
    Permissions {
        id: i64,
        scopes: Vec<String>,
    },
    Disconnect {
        id: i64,
    },
    Share {
        title: String,
        body: String,
    },
    Unshare {
        id: i64,
    },
    Reply {
        id: i64,
        text: String,
    },
    Send {
        grant_id: i64,
        text: String,
    },
    Dismiss {
        id: i64,
    },
    Publish {
        id: i64,
        title: String,
    },
}

#[derive(Serialize)]
struct Overview {
    url: Option<String>,
    profile: Profile,
    grants: Vec<Connection>,
    notes: Vec<Note>,
    items: Vec<Item>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Profile {
    name: String,
    description: String,
    capabilities: Vec<String>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Connection {
    id: i64,
    client_name: String,
    scopes: Vec<String>,
    allowed_scopes: Vec<String>,
    last_used_ms: Option<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Note {
    id: i64,
    title: String,
    body: String,
}

#[derive(Serialize, sqlx::FromRow)]
struct Item {
    id: i64,
    grant_id: i64,
    kind: String,
    text: String,
    reply_to: Option<i64>,
    status: String,
    created_ms: i64,
}

/// An item a connected agent sent.
#[derive(sqlx::FromRow)]
struct Incoming {
    id: i64,
    grant_id: i64,
    kind: String,
    text: String,
    status: String,
}

/// `POST /api/connect`.
pub(super) async fn handle(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let url = request
        .extensions()
        .get::<ClientAddr>()
        .and_then(|client| super::origin(request.headers(), client).ok())
        .map(|origin| super::resource(&origin));
    let mut body = match read_json_within(request, MAX_CONNECT_BYTES).await {
        Ok(Unique(Value::Object(body))) => body,
        Ok(_) => return http::fault(Fault::Invalid),
        Err(response) => return response,
    };
    let Some(bot) = body.remove("bot_id").as_ref().and_then(Value::as_i64) else {
        return http::fault(Fault::Invalid);
    };
    let Ok(op) = Op::deserialize(Value::Object(body)) else {
        return http::fault(Fault::Invalid);
    };
    match run(&state.pool, device, bot, op, url).await {
        Ok(overview) => respond(StatusCode::OK, &overview),
        Err(fault) => http::fault(fault),
    }
}

/// What `bot` tells connected agents about itself, as
/// `{"name":"…","description":"…","capabilities":["…"]}`. `Invalid` for an
/// unknown bot.
pub(super) async fn profile(pool: &PgPool, bot: i64) -> Result<Value, Fault> {
    let profile = read_profile(pool, bot).await?;
    serde_json::to_value(profile).map_err(|_| Fault::Unavailable)
}

async fn read_profile(executor: impl PgExecutor<'_>, bot: i64) -> Result<Profile, Fault> {
    sqlx::query_as(
        "SELECT coalesce(p.name, b.name) AS name, \
                coalesce(p.description, '') AS description, \
                coalesce(p.capabilities, '{}') AS capabilities \
         FROM croffle.bots b \
         LEFT JOIN croffle.connect_profiles p ON p.bot_id = b.id \
         WHERE b.id = $1",
    )
    .bind(bot)
    .fetch_optional(executor)
    .await?
    .ok_or(Fault::Invalid)
}

async fn run(
    pool: &PgPool,
    device: i64,
    bot: i64,
    op: Op,
    url: Option<String>,
) -> Result<Overview, Fault> {
    let mut tx = pool.begin().await?;
    if !matches!(op, Op::Get {}) {
        lock(&mut tx, device, bot).await?;
        change(&mut tx, bot, op).await?;
    }
    let overview = overview(&mut tx, bot, url).await?;
    tx.commit().await?;
    Ok(overview)
}

/// Holds off a revocation of `device` and every other change to `bot` here
/// until `tx` ends. Lock order: this, then the connection, then its items.
async fn lock(tx: &mut Transaction<'_, Postgres>, device: i64, bot: i64) -> Result<(), Fault> {
    sqlx::query_scalar::<_, i32>(
        "SELECT 1 FROM croffle.devices WHERE id = $1 AND kind = 'device' FOR SHARE",
    )
    .bind(device)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Unauthorized)?;
    sqlx::query_scalar::<_, i32>("SELECT 1 FROM croffle.bots WHERE id = $1 FOR NO KEY UPDATE")
        .bind(bot)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Fault::Invalid)?;
    Ok(())
}

async fn change(tx: &mut Transaction<'_, Postgres>, bot: i64, op: Op) -> Result<(), Fault> {
    match op {
        Op::Get {} => Ok(()),
        Op::Profile {
            name,
            description,
            capabilities,
        } => set_profile(tx, bot, &name, &description, &capabilities).await,
        Op::Permissions { id, scopes } => set_scopes(tx, bot, id, &scopes).await,
        Op::Disconnect { id } => {
            let deleted =
                sqlx::query("DELETE FROM croffle.connect_grants WHERE id = $1 AND bot_id = $2")
                    .bind(id)
                    .bind(bot)
                    .execute(&mut **tx)
                    .await?;
            found(deleted.rows_affected())
        }
        Op::Share { title, body } => {
            let body = checked(&body, 1..=MAX_TEXT_BYTES, true)?;
            share(tx, bot, &title, body).await
        }
        Op::Unshare { id } => {
            let deleted =
                sqlx::query("DELETE FROM croffle.connect_notes WHERE id = $1 AND bot_id = $2")
                    .bind(id)
                    .bind(bot)
                    .execute(&mut **tx)
                    .await?;
            found(deleted.rows_affected())
        }
        Op::Send { grant_id, text } => send(tx, bot, grant_id, &text, None).await,
        Op::Reply { id, text } => {
            let item = incoming(tx, bot, id).await?;
            if item.status == "declined" || (item.kind == "task" && item.status != "pending") {
                return Err(Fault::Conflict);
            }
            send(tx, bot, item.grant_id, &text, Some(id)).await?;
            // Information stays pending: a reply does not review it.
            if item.status == "pending" && item.kind != "information" {
                settle(tx, &item, "done").await?;
            }
            Ok(())
        }
        Op::Dismiss { id } => {
            let item = incoming(tx, bot, id).await?;
            settle(tx, &item, "declined").await
        }
        Op::Publish { id, title } => {
            let item = incoming(tx, bot, id).await?;
            if item.kind != "information" {
                return Err(Fault::Invalid);
            }
            settle(tx, &item, "done").await?;
            share(tx, bot, &title, &item.text).await
        }
    }
}

async fn set_profile(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    name: &str,
    description: &str,
    capabilities: &[String],
) -> Result<(), Fault> {
    if capabilities.len() > MAX_CAPABILITIES {
        return Err(Fault::Invalid);
    }
    let capabilities = capabilities
        .iter()
        .map(|capability| checked(capability, 1..=MAX_NAME_BYTES, false))
        .collect::<Result<Vec<_>, _>>()?;
    sqlx::query(
        "INSERT INTO croffle.connect_profiles (bot_id, name, description, capabilities) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (bot_id) DO UPDATE SET name = EXCLUDED.name, \
         description = EXCLUDED.description, capabilities = EXCLUDED.capabilities",
    )
    .bind(bot)
    .bind(checked(name, 1..=MAX_NAME_BYTES, false)?)
    .bind(checked(description, 0..=MAX_DESCRIPTION_BYTES, true)?)
    .bind(capabilities)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Sets what connection `id` may do. `Invalid` for an unknown or repeated
/// scope, or one the user did not allow when it was connected.
async fn set_scopes(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    id: i64,
    scopes: &[String],
) -> Result<(), Fault> {
    let known: Vec<&str> = super::SCOPES
        .iter()
        .copied()
        .filter(|known| scopes.iter().any(|scope| scope == known))
        .collect();
    if known.len() != scopes.len() {
        return Err(Fault::Invalid);
    }
    let updated = sqlx::query(
        "UPDATE croffle.connect_grants SET scopes = $3 \
         WHERE id = $1 AND bot_id = $2 AND expires_at > now() AND $3 <@ allowed_scopes",
    )
    .bind(id)
    .bind(bot)
    .bind(known)
    .execute(&mut **tx)
    .await?;
    found(updated.rows_affected())
}

/// Shares `body`, already checked, as a note of `bot`.
async fn share(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    title: &str,
    body: &str,
) -> Result<(), Fault> {
    let title = checked(title, 1..=MAX_TITLE_BYTES, false)?;
    let notes: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.connect_notes WHERE bot_id = $1")
            .bind(bot)
            .fetch_one(&mut **tx)
            .await?;
    if notes >= MAX_NOTES {
        return Err(Fault::Limited);
    }
    sqlx::query("INSERT INTO croffle.connect_notes (bot_id, title, body) VALUES ($1, $2, $3)")
        .bind(bot)
        .bind(title)
        .bind(body)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Stores the user's `text` for connection `grant` of `bot` to read.
async fn send(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    grant: i64,
    text: &str,
    reply_to: Option<i64>,
) -> Result<(), Fault> {
    let stored = sqlx::query(
        "INSERT INTO croffle.connect_items (grant_id, kind, text, reply_to, status) \
         SELECT id, 'outgoing', $3, $4, 'sent' FROM croffle.connect_grants \
         WHERE id = $1 AND bot_id = $2 AND expires_at > now() FOR SHARE",
    )
    .bind(grant)
    .bind(bot)
    .bind(checked(text, 1..=MAX_TEXT_BYTES, true)?)
    .bind(reply_to)
    .execute(&mut **tx)
    .await?;
    found(stored.rows_affected())
}

/// Item `id`, sent by an agent connected to `bot`; `Invalid` otherwise. Only
/// changes under [`lock`] touch its status, so it holds until `tx` ends.
async fn incoming(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    id: i64,
) -> Result<Incoming, Fault> {
    sqlx::query_as(
        "SELECT i.id, i.grant_id, i.kind, i.text, i.status FROM croffle.connect_items i \
         JOIN croffle.connect_grants g ON g.id = i.grant_id \
         WHERE i.id = $1 AND g.bot_id = $2 AND g.expires_at > now() \
             AND i.kind NOT IN ('answer', 'outgoing') \
         FOR SHARE OF g",
    )
    .bind(id)
    .bind(bot)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Invalid)
}

/// Gives pending `item` its final `status`; `Conflict` when it has one.
async fn settle(
    tx: &mut Transaction<'_, Postgres>,
    item: &Incoming,
    status: &str,
) -> Result<(), Fault> {
    if item.status != "pending" {
        return Err(Fault::Conflict);
    }
    sqlx::query("UPDATE croffle.connect_items SET status = $2 WHERE id = $1")
        .bind(item.id)
        .bind(status)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn overview(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    url: Option<String>,
) -> Result<Overview, Fault> {
    let profile = read_profile(&mut **tx, bot).await?;
    let grants: Vec<Connection> = sqlx::query_as(
        "SELECT id, client_name, scopes, allowed_scopes, \
                floor(extract(epoch FROM last_used_at) * 1000)::bigint AS last_used_ms \
         FROM croffle.connect_grants WHERE bot_id = $1 AND expires_at > now() \
         ORDER BY id DESC",
    )
    .bind(bot)
    .fetch_all(&mut **tx)
    .await?;
    let notes = sqlx::query_as(
        "SELECT id, title, body FROM croffle.connect_notes WHERE bot_id = $1 ORDER BY id DESC",
    )
    .bind(bot)
    .fetch_all(&mut **tx)
    .await?;
    // By the connections just read, so no item lacks its connection.
    let ids: Vec<i64> = grants.iter().map(|grant| grant.id).collect();
    let items = sqlx::query_as(
        "SELECT id, grant_id, kind, text, reply_to, status, \
                floor(extract(epoch FROM created_at) * 1000)::bigint AS created_ms \
         FROM (SELECT * FROM croffle.connect_items WHERE grant_id = ANY ($1) \
               ORDER BY status = 'pending' DESC, id DESC LIMIT $2) AS shown \
         ORDER BY id DESC",
    )
    .bind(ids)
    .bind(MAX_ITEMS)
    .fetch_all(&mut **tx)
    .await?;
    Ok(Overview {
        url,
        profile,
        grants,
        notes,
        items,
    })
}

/// `Invalid` when a statement matched no row: the ID is unknown, gone, or
/// another bot's.
fn found(rows: u64) -> Result<(), Fault> {
    if rows == 0 {
        return Err(Fault::Invalid);
    }
    Ok(())
}

/// `text` trimmed, when its length in bytes is in `bytes`, it holds no
/// control characters except line breaks and tabs with `multiline`, and it
/// is not credential-shaped; `Invalid` otherwise.
pub(super) fn checked(
    text: &str,
    bytes: RangeInclusive<usize>,
    multiline: bool,
) -> Result<&str, Fault> {
    let text = text.trim();
    let control = text
        .chars()
        .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\r' | '\t')));
    if control || !bytes.contains(&text.len()) {
        return Err(Fault::Invalid);
    }
    guard::check(text)?;
    Ok(text)
}
