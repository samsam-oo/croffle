//! The tools an external agent may call over `/mcp` with a [`Grant`].
//!
//! `ask` is an ordinary direct chat with the bot, as the device that
//! approved the grant: one chat per grant ([`tree::connected_session`]),
//! with the bot's whole context, tools, and approval policies, answered by
//! [`chat::connected`]. What the bot knows, may do, and learns there is that
//! of any chat, whatever other scopes the grant holds.
//!
//! The other tools are limited to the bot's name, the items exchanged under
//! this one grant, and, with `knowledge:read`, a search of the bot's MEMORY
//! and ordinary documents ([`knowledge`]).
//! What an external agent sends with them starts no action: it is stored as
//! an item for the owner to read. The bot always comes from the grant,
//! never from an argument.
//!
//! Every tool but `get_profile` needs its scope. It is checked against the
//! authenticated grant first and again, in the transaction that reads or
//! writes, by [`recheck`], so a permission taken away meanwhile refuses the
//! call; [`chat::connected`] checks it before a message is sent, while it
//! is answered, and before the answer is returned. What the owner answered to a task needs `tasks:read`
//! everywhere: without it, `get_inbox` leaves it out and `reply` treats its
//! ID like an unknown one.
//!
//! Faults: `Invalid` for a bad argument, an unknown tool, or an ID that is
//! not this grant's; `Forbidden` without the scope; `Limited` past a limit;
//! `Conflict` when an `ask` was stopped in the app or its command fits
//! several nodes; `Unavailable` when a call takes too long or failed.
//! `Unauthorized` only ever means the grant itself, never the bot's AI.

mod knowledge;

use std::time::Duration;

use crate::db::PgPool;
use croffle_proto::MAX_CHAT_TEXT_BYTES;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use tokio::time;

use self::knowledge::Query;
use super::manage::checked;
use super::{Grant, recheck};
use crate::Fault;
use crate::chat::{self, tree};
use crate::http::{AppState, REQUEST_TIMEOUT};

/// Longest an `ask` waits for its answer: as long as a chat turn may run.
/// The chat goes on without it.
pub(crate) const ASK_TIMEOUT: Duration = chat::MAX_TURN;
/// Name of the tool that chats with the bot.
pub(super) const ASK: &str = "ask";
/// Items of a grant that may wait for the owner. Calls at the same moment
/// may exceed it by their number.
const MAX_PENDING: i64 = 100;
/// Items kept per grant; past it the oldest handled ones make room.
const MAX_ITEMS: i64 = 2000;
/// Longest text of an item, in bytes.
const MAX_TEXT: usize = 8 * 1024;
/// Longest search query, in bytes.
const MAX_QUERY: usize = 256;
/// Most items one `get_inbox` returns.
const INBOX_ITEMS: i64 = 20;

#[derive(Clone, Copy)]
enum Op {
    GetProfile,
    SendMessage,
    Ask,
    GetInbox,
    Reply,
    SubmitInformation,
    SearchKnowledge,
    RequestTask,
    GetTaskStatus,
}

struct Tool {
    op: Op,
    name: &'static str,
    /// The scope it needs; `None` for every grant.
    scope: Option<&'static str>,
    read_only: bool,
    description: &'static str,
}

const TOOLS: &[Tool] = &[
    Tool {
        op: Op::GetProfile,
        name: "get_profile",
        scope: None,
        read_only: true,
        description: "Get the name of the connected Croffle bot.",
    },
    Tool {
        op: Op::SendMessage,
        name: "send_message",
        scope: Some("messages:write"),
        read_only: false,
        description: "Send a message to the bot's owner. The owner reads it later and may \
                      answer; answers arrive in get_inbox. Returns the message ID.",
    },
    Tool {
        op: Op::Ask,
        name: ASK,
        scope: Some("questions:ask"),
        read_only: false,
        description: "Talk with the bot in a full, ongoing chat and wait for its reply. It is the \
                      bot's normal chat: it remembers this conversation, uses its memory, \
                      documents, skills, and tools, and may carry out what you ask, such as \
                      running commands, changing files, or remembering something, under its \
                      owner's approval settings. Ask only for what you want done. The owner sees \
                      the chat, or finds it among the hidden ones when it was started with hidden \
                      set, or by the owner's own choice. To have another of the owner's bots answer here instead, start \
                      the text with @ and its exact name; with several, the answer holds each \
                      reply under its bot's name. A reply can take many minutes; if you stop waiting, the bot \
                      still finishes, so do not send the same request again. Returns the \
                      message ID, the whole answer, and the chat's session_id. With status \
                      approval_pending, a command waits for the owner's approval in Croffle and \
                      has not run. With status no_reply, the bot finished without saying \
                      anything, which is no failure.",
    },
    Tool {
        op: Op::GetInbox,
        name: "get_inbox",
        scope: Some("messages:read"),
        read_only: true,
        description: "Get what the bot's owner sent to this connection, oldest first, at most \
                      20 items. For more, call again with after set to the last ID received. \
                      reply_to names the item of yours it answers. Task results are included \
                      only when this connection may read tasks.",
    },
    Tool {
        op: Op::Reply,
        name: "reply",
        scope: Some("messages:write"),
        read_only: false,
        description: "Reply to an item from get_inbox. Returns the reply's ID.",
    },
    Tool {
        op: Op::SubmitInformation,
        name: "submit_information",
        scope: Some("information:write"),
        read_only: false,
        description: "Submit information for the bot's owner to review. The bot does not use \
                      it. Returns the submission's ID.",
    },
    Tool {
        op: Op::SearchKnowledge,
        name: "search_knowledge",
        scope: Some("knowledge:read"),
        read_only: true,
        description: "Search what the bot currently knows: its memory and documents. Returns \
                      the best matches, at most 8; a long document comes as the passages that \
                      match, with … where text was left out.",
    },
    Tool {
        op: Op::RequestTask,
        name: "request_task",
        scope: Some("tasks:create"),
        read_only: false,
        description: "Request a task from the bot's owner, who decides on it by hand; nothing \
                      runs automatically. Returns the task ID for get_task_status.",
    },
    Tool {
        op: Op::GetTaskStatus,
        name: "get_task_status",
        scope: Some("tasks:read"),
        read_only: true,
        description: "Get the status of a task you requested (pending, done, or declined) and \
                      its result, null until the owner gave one.",
    },
];

impl Tool {
    fn allowed(&self, grant: &Grant) -> bool {
        self.scope.is_none_or(|scope| grant.allows(scope))
    }

    fn input(&self) -> Value {
        let id = |description: &str| json!({"type": "integer", "minimum": 1, "description": description});
        let max = match self.op {
            Op::Ask => MAX_CHAT_TEXT_BYTES,
            _ => MAX_TEXT,
        };
        let text = json!({
            "type": "string",
            "minLength": 1,
            "maxLength": max,
            "description": format!("Text of at most {max} UTF-8 bytes, without credentials."),
        });
        let (properties, required) = match self.op {
            Op::GetProfile => (json!({}), json!([])),
            Op::SendMessage | Op::SubmitInformation | Op::RequestTask => {
                (json!({"text": text}), json!(["text"]))
            }
            Op::Ask => (
                json!({"text": text, "hidden": {
                    "type": "boolean",
                    "description": "Only for the first message, which starts the chat: true keeps \
                                    the chat out of the owner's chat list, for work the owner need \
                                    not follow, and false shows it there. Without it the owner's \
                                    setting decides. It hides nothing from the owner, who can open, \
                                    search, and show the chat, and still gets its approvals, \
                                    questions, and failures.",
                }}),
                json!(["text"]),
            ),
            Op::GetInbox => (
                json!({"after": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "Return only items with a higher ID.",
                }}),
                json!([]),
            ),
            Op::Reply => (
                json!({"id": id("ID of the get_inbox item."), "text": text}),
                json!(["id", "text"]),
            ),
            Op::SearchKnowledge => (
                json!({"query": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_QUERY,
                    "description": "Keywords or a short question in any language, at most 256 \
                                    UTF-8 bytes.",
                }}),
                json!(["query"]),
            ),
            Op::GetTaskStatus => (
                json!({"id": id("ID returned by request_task.")}),
                json!(["id"]),
            ),
        };
        json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TextArgs {
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskArgs {
    text: String,
    hidden: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InboxArgs {
    #[serde(default)]
    after: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplyArgs {
    id: i64,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    query: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskArgs {
    id: i64,
}

/// The definitions of the tools `grant` may call.
pub(super) fn list(grant: &Grant) -> Vec<Value> {
    TOOLS
        .iter()
        .filter(|tool| tool.allowed(grant))
        .map(|tool| {
            // Only a chat can change anything beyond its own item.
            let acts = matches!(tool.op, Op::Ask);
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": tool.input(),
                "annotations": {
                    "readOnlyHint": tool.read_only,
                    "destructiveHint": acts,
                    "openWorldHint": acts,
                },
            })
        })
        .collect()
}

/// Runs the tool `name` with `args` for `grant`; the answer is always a
/// JSON object.
pub(super) async fn call(
    state: &AppState,
    grant: &Grant,
    name: &str,
    args: Value,
) -> Result<Value, Fault> {
    let tool = TOOLS
        .iter()
        .find(|tool| tool.name == name)
        .ok_or(Fault::Invalid)?;
    if !tool.allowed(grant) {
        return Err(Fault::Forbidden);
    }
    let pool = &state.pool;
    let run = async {
        match tool.op {
            Op::GetProfile => {
                let NoArgs {} = parse(args)?;
                profile(pool, grant.bot).await
            }
            Op::SendMessage => receive(pool, grant, "message", parse(args)?).await,
            Op::SubmitInformation => receive(pool, grant, "information", parse(args)?).await,
            Op::RequestTask => receive(pool, grant, "task", parse(args)?).await,
            Op::Ask => ask(state, grant, parse(args)?).await,
            Op::GetInbox => inbox(pool, grant, parse(args)?).await,
            Op::Reply => reply(pool, grant, parse(args)?).await,
            Op::SearchKnowledge => search(pool, grant, parse(args)?).await,
            Op::GetTaskStatus => task(pool, grant, parse(args)?).await,
        }
    };
    let limit = match tool.op {
        Op::Ask => ASK_TIMEOUT,
        _ => REQUEST_TIMEOUT,
    };
    time::timeout(limit, run)
        .await
        .map_err(|_| Fault::Unavailable)?
}

fn parse<T: DeserializeOwned>(args: Value) -> Result<T, Fault> {
    serde_json::from_value(args).map_err(|_| Fault::Invalid)
}

/// The current name of `bot`; `Invalid` for an unknown one.
async fn profile(pool: &PgPool, bot: i64) -> Result<Value, Fault> {
    let name: String = sqlx::query_scalar("SELECT name FROM croffle.bots WHERE id = $1")
        .bind(bot)
        .fetch_optional(pool)
        .await?
        .ok_or(Fault::Invalid)?;
    Ok(json!({"name": name}))
}

/// Stores `text` for the owner as a pending item of `kind`.
async fn receive(
    pool: &PgPool,
    grant: &Grant,
    kind: &str,
    TextArgs { text }: TextArgs,
) -> Result<Value, Fault> {
    let text = checked(&text, MAX_TEXT)?;
    let mut tx = pool.begin().await?;
    recheck(&mut tx, grant).await?;
    let id = pending(&mut tx, grant, kind, text, None).await?;
    tx.commit().await?;
    crate::rpc::changes::publish(pool, croffle_proto::v1::RpcMethod::ConnectedApps);
    Ok(json!({"id": id}))
}

/// Replies to an item the owner sent under this grant and marks that item
/// answered. A task's result is `Invalid` without `tasks:read`, exactly as
/// an unknown ID is.
async fn reply(
    pool: &PgPool,
    grant: &Grant,
    ReplyArgs { id, text }: ReplyArgs,
) -> Result<Value, Fault> {
    let text = checked(&text, MAX_TEXT)?;
    let mut tx = pool.begin().await?;
    recheck(&mut tx, grant).await?;
    let answered = sqlx::query(
        "UPDATE croffle.connect_items i SET status = 'done' \
         WHERE i.id = $1 AND i.grant_id = $2 AND i.kind = 'outgoing' \
           AND ($3 OR NOT EXISTS (SELECT 1 FROM croffle.connect_items t \
               WHERE t.grant_id = i.grant_id AND t.id = i.reply_to AND t.kind = 'task'))",
    )
    .bind(id)
    .bind(grant.id)
    .bind(grant.allows("tasks:read"))
    .execute(&mut *tx)
    .await?;
    if answered.rows_affected() == 0 {
        return Err(Fault::Invalid);
    }
    let id = pending(&mut tx, grant, "reply", text, Some(id)).await?;
    tx.commit().await?;
    crate::rpc::changes::publish(pool, croffle_proto::v1::RpcMethod::ConnectedApps);
    Ok(json!({"id": id}))
}

/// Inserts an item waiting for the owner, within [`MAX_PENDING`], and drops
/// the oldest handled items past [`MAX_ITEMS`]. An item that another one
/// answers stays until that one is gone, so nothing pending is ever dropped.
async fn pending(
    tx: &mut Transaction<'_, Postgres>,
    grant: &Grant,
    kind: &str,
    text: &str,
    reply_to: Option<i64>,
) -> Result<i64, Fault> {
    let (stored, waiting): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE status = 'pending') \
         FROM croffle.connect_items WHERE grant_id = $1",
    )
    .bind(grant.id)
    .fetch_one(&mut **tx)
    .await?;
    if waiting >= MAX_PENDING {
        return Err(Fault::Limited);
    }
    if stored >= MAX_ITEMS {
        sqlx::query(
            "DELETE FROM croffle.connect_items WHERE id IN ( \
                 SELECT i.id FROM croffle.connect_items i \
                 WHERE i.grant_id = $1 AND i.status <> 'pending' \
                   AND i.id IS DISTINCT FROM $2 \
                   AND NOT EXISTS (SELECT 1 FROM croffle.connect_items r \
                       WHERE r.grant_id = $1 AND r.reply_to = i.id) \
                 ORDER BY i.id LIMIT $3 FOR UPDATE SKIP LOCKED)",
        )
        .bind(grant.id)
        .bind(reply_to)
        .bind(stored - MAX_ITEMS + 1)
        .execute(&mut **tx)
        .await?;
    }
    Ok(sqlx::query_scalar(
        "INSERT INTO croffle.connect_items (grant_id, kind, text, reply_to, status) \
         VALUES ($1, $2, $3, $4, 'pending') RETURNING id",
    )
    .bind(grant.id)
    .bind(kind)
    .bind(text)
    .bind(reply_to)
    .fetch_one(&mut **tx)
    .await?)
}

/// What the owner sent under this grant after the item `after`, without
/// task results unless it holds `tasks:read`.
async fn inbox(
    pool: &PgPool,
    grant: &Grant,
    InboxArgs { after }: InboxArgs,
) -> Result<Value, Fault> {
    if after < 0 {
        return Err(Fault::Invalid);
    }
    let mut tx = pool.begin().await?;
    recheck(&mut tx, grant).await?;
    let rows: Vec<(i64, String, Option<i64>, i64)> = sqlx::query_as(
        "SELECT i.id, i.text, i.reply_to, \
                floor(extract(epoch FROM i.created_at) * 1000)::bigint \
         FROM croffle.connect_items i \
         WHERE i.grant_id = $1 AND i.kind = 'outgoing' AND i.id > $2 \
           AND ($4 OR NOT EXISTS (SELECT 1 FROM croffle.connect_items t \
               WHERE t.grant_id = i.grant_id AND t.id = i.reply_to AND t.kind = 'task')) \
         ORDER BY i.id LIMIT $3",
    )
    .bind(grant.id)
    .bind(after)
    .bind(INBOX_ITEMS)
    .bind(grant.allows("tasks:read"))
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|(id, text, reply_to, created_ms)| {
            json!({"id": id, "text": text, "reply_to": reply_to, "created_ms": created_ms})
        })
        .collect();
    Ok(json!({"items": items}))
}

/// The status of a task requested under this grant, with the owner's latest
/// reply to it.
async fn task(pool: &PgPool, grant: &Grant, TaskArgs { id }: TaskArgs) -> Result<Value, Fault> {
    let mut tx = pool.begin().await?;
    recheck(&mut tx, grant).await?;
    let found: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT t.status, (SELECT o.text FROM croffle.connect_items o \
                           WHERE o.grant_id = t.grant_id AND o.kind = 'outgoing' \
                             AND o.reply_to = t.id ORDER BY o.id DESC LIMIT 1) \
         FROM croffle.connect_items t \
         WHERE t.id = $1 AND t.grant_id = $2 AND t.kind = 'task'",
    )
    .bind(id)
    .bind(grant.id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    let (status, result) = found.ok_or(Fault::Invalid)?;
    Ok(json!({"id": id, "status": status, "result": result}))
}

/// The documents of the grant's bot, MEMORY among them, that match `query`.
async fn search(
    pool: &PgPool,
    grant: &Grant,
    SearchArgs { query }: SearchArgs,
) -> Result<Value, Fault> {
    let query = Query::new(pool, grant.bot, checked(&query, MAX_QUERY)?).await?;
    if query.is_empty() {
        return Err(Fault::Invalid);
    }
    let mut tx = pool.begin().await?;
    recheck(&mut tx, grant).await?;
    let documents = query.documents(&mut tx, grant.bot).await?;
    tx.commit().await?;
    let documents: Vec<Value> = documents
        .iter()
        .map(|document| {
            json!({
                "id": document.id,
                "title": document.title,
                "body": query.body(document),
            })
        })
        .collect();
    Ok(json!({"documents": documents}))
}

/// Sends `text` to the grant's own chat and waits for the bot's reply, or
/// for the approval a typed command needs. Once sent, the message is
/// answered like any other even when this future is dropped. `hidden` only
/// counts for the message that starts the chat.
async fn ask(
    state: &AppState,
    grant: &Grant,
    AskArgs { text, hidden }: AskArgs,
) -> Result<Value, Fault> {
    let (device, session) = tree::connected_session(state, grant.id, grant.bot, hidden).await?;
    let reply = chat::connected(state, grant.id, device, grant.bot, session, &text).await?;
    let mut result = json!({"id": reply.id, "session_id": session});
    // Moved, not copied: an answer can be megabytes long.
    result["answer"] = reply.answer.into();
    if let Some(approval) = reply.approval_id {
        result["status"] = "approval_pending".into();
        result["approval_id"] = approval.into();
    } else if reply.silent {
        result["status"] = "no_reply".into();
    }
    Ok(result)
}
