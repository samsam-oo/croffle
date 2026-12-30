//! Settings → Connected apps: what the user manages of the agents connected
//! to a bot over MCP. `POST /api/connect` (JSON of at most
//! [`MAX_CONNECT_BYTES`]) takes `{"op":"…","bot_id":n,…}` with one of these:
//!
//! - `get`: changes nothing;
//! - `permissions` with `id` and `scopes`: what a connection may do from now
//!   on, never more than the user allowed when it was connected. Turning
//!   `knowledge:read` on also needs `"enable_knowledge":true`, and turning
//!   `questions:ask` on, a full chat with the bot, `"enable_chat":true`, so
//!   a page that still shows one as on cannot bring it back with another
//!   change. Turning `questions:ask` off stops what the app has running or
//!   waiting in its chat, even when it is turned on again at once;
//! - `disconnect` with `id`: ends a connection, stops its chat the same way,
//!   and deletes its items. The chat itself stays in the chat list;
//! - `send` with `grant_id` and `text`: a message to a connected agent;
//! - `reply` with `id` and `text`: the same, answering one of its items. A
//!   task takes one reply, its result;
//! - `dismiss` with `id`: declines a pending item.
//!
//! Every answer is the bot's state after the request: `{"url":"…"|null,
//! "grants":[{"id":n,"client_name":"…","scopes":["…"],
//! "allowed_scopes":["…"],"last_used_ms":n|null}],
//! "items":[{"id":n,"grant_id":n,"kind":"…","text":"…","reply_to":n|null,
//! "status":"…","created_ms":n}]}`, each list newest first. `url` is the MCP
//! endpoint, `null` when this origin cannot serve it. `items` holds at most
//! [`MAX_ITEMS`]; pending ones displace handled ones.
//!
//! The route needs `Authorization: Bearer <key>` of an active device.
//! `invalid` for an unknown bot, for text out of bounds or
//! credential-shaped, and for an ID the bot does not have; `conflict` for an
//! item that was already handled. Nothing here acts on what an agent sent:
//! it is only shown, and the user decides.

use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};

use crate::api::{device, read_json_within, respond};
use crate::documents::Unique;
use crate::http::{self, AppState, MAX_CONNECT_BYTES};
use crate::ingress::ClientAddr;
use crate::{Fault, guard};

/// Longest message, in bytes.
const MAX_TEXT_BYTES: usize = 8192;
/// Most items in one answer.
const MAX_ITEMS: i64 = 100;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Op {
    // Braces, so that unknown fields are refused here too.
    Get {},
    Permissions {
        id: i64,
        scopes: Vec<String>,
        #[serde(default)]
        enable_knowledge: bool,
        #[serde(default)]
        enable_chat: bool,
    },
    Disconnect {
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
}

#[derive(Serialize)]
struct Overview {
    url: Option<String>,
    grants: Vec<Connection>,
    items: Vec<Item>,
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
    status: String,
}

/// `POST /api/connect`.
pub(crate) async fn handle(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let url = request
        .extensions()
        .get::<ClientAddr>()
        .and_then(|client| super::origin(request.headers(), client).ok())
        .map(|origin| super::resource(&origin));
    let body = match read_json_within(request, MAX_CONNECT_BYTES).await {
        Ok(Unique(Value::Object(body))) => body,
        Ok(_) => return http::fault(Fault::Invalid),
        Err(response) => return response,
    };
    let answered = async {
        let (bot, op) = asked(body)?;
        run(&state.pool, device, bot, op, url).await
    };
    match answered.await {
        Ok(overview) => respond(StatusCode::OK, &overview),
        Err(fault) => http::fault(fault),
    }
}

/// The bot and the request that `body` names.
fn asked(mut body: Map<String, Value>) -> Result<(i64, Op), Fault> {
    let bot = body.remove("bot_id").as_ref().and_then(Value::as_i64);
    let bot = bot.ok_or(Fault::Invalid)?;
    let op = Op::deserialize(Value::Object(body)).map_err(|_| Fault::Invalid)?;
    Ok((bot, op))
}

/// Only the `get` request of [`handle`], which changes nothing, without the
/// `url`: only a request tells the origin it depends on.
pub(crate) async fn get(pool: &PgPool, body: Map<String, Value>) -> Result<Value, Fault> {
    let (bot, Op::Get {}) = asked(body)? else {
        return Err(Fault::Invalid);
    };
    let mut tx = pool.begin().await?;
    known(&mut tx, bot).await?;
    let Overview { grants, items, .. } = overview(&mut tx, bot, None).await?;
    Ok(json!({"grants": grants, "items": items}))
}

/// `Invalid` for an unknown bot.
async fn known(tx: &mut Transaction<'_, Postgres>, bot: i64) -> Result<(), Fault> {
    sqlx::query_scalar::<_, i32>("SELECT 1 FROM croffle.bots WHERE id = $1")
        .bind(bot)
        .fetch_optional(&mut **tx)
        .await?
        .map(drop)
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
    let changed = !matches!(op, Op::Get {});
    if !changed {
        known(&mut tx, bot).await?;
    } else {
        lock(&mut tx, device, bot).await?;
        change(&mut tx, bot, op).await?;
    }
    let overview = overview(&mut tx, bot, url).await?;
    tx.commit().await?;
    if changed {
        crate::rpc::changes::publish(pool, croffle_proto::v1::RpcMethod::ConnectedApps);
    }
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
        Op::Permissions {
            id,
            scopes,
            enable_knowledge,
            enable_chat,
        } => set_scopes(tx, bot, id, &scopes, enable_knowledge, enable_chat).await,
        Op::Disconnect { id } => {
            let deleted =
                sqlx::query("DELETE FROM croffle.connect_grants WHERE id = $1 AND bot_id = $2")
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
    }
}

/// Sets what connection `id` may do. `Invalid` for an unknown or repeated
/// scope, one the user did not allow when it was connected, or, where it is
/// off now, `knowledge:read` unless `enable_knowledge` and `questions:ask`
/// unless `enable_chat`. Turning `questions:ask` off starts a new
/// `chat_epoch`, which ends every message the app sent before.
async fn set_scopes(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    id: i64,
    scopes: &[String],
    enable_knowledge: bool,
    enable_chat: bool,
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
        "UPDATE croffle.connect_grants \
         SET scopes = $3, chat_epoch = chat_epoch + CASE \
             WHEN 'questions:ask' = ANY (scopes) AND 'questions:ask' <> ALL ($3) THEN 1 \
             ELSE 0 END \
         WHERE id = $1 AND bot_id = $2 AND expires_at > now() AND $3 <@ allowed_scopes \
             AND ($4 OR 'knowledge:read' = ANY (scopes) OR 'knowledge:read' <> ALL ($3)) \
             AND ($5 OR 'questions:ask' = ANY (scopes) OR 'questions:ask' <> ALL ($3))",
    )
    .bind(id)
    .bind(bot)
    .bind(known)
    .bind(enable_knowledge)
    .bind(enable_chat)
    .execute(&mut **tx)
    .await?;
    found(updated.rows_affected())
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
    .bind(checked(text, MAX_TEXT_BYTES)?)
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
        "SELECT i.id, i.grant_id, i.kind, i.status FROM croffle.connect_items i \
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
    let grants: Vec<Connection> = sqlx::query_as(
        "SELECT id, client_name, scopes, allowed_scopes, \
                floor(extract(epoch FROM last_used_at) * 1000)::bigint AS last_used_ms \
         FROM croffle.connect_grants WHERE bot_id = $1 AND expires_at > now() \
         ORDER BY id DESC",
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
    Ok(Overview { url, grants, items })
}

/// `Invalid` when a statement matched no row: the ID is unknown, gone, or
/// another bot's.
fn found(rows: u64) -> Result<(), Fault> {
    if rows == 0 {
        return Err(Fault::Invalid);
    }
    Ok(())
}

/// `text` trimmed, when it is not empty, has at most `max` bytes, holds no
/// control characters except line breaks and tabs, and is not
/// credential-shaped; `Invalid` otherwise.
pub(super) fn checked(text: &str, max: usize) -> Result<&str, Fault> {
    let text = text.trim();
    let control = text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'));
    if control || text.is_empty() || text.len() > max {
        return Err(Fault::Invalid);
    }
    guard::check(text)?;
    Ok(text)
}
