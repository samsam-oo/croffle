//! Messages of a connected app: an outside AI app that talks to its bot
//! over MCP (`connect.rs`) in the one direct chat of its connection.
//!
//! [`connected`] is a normal chat message of the device that approved the
//! connection. It takes its place in the chat's line, runs the usual turn
//! with every tool and approval. Mentions are references for its own bot,
//! never calls to other bots, just as in a private direct chat. It is stored
//! like any other message. Only three things differ:
//!
//! - the caller waits for the answer of exactly its own message, from
//!   its connected bot, so such a message never steers a running reply,
//!   and no other message steers the turn that answers it;
//! - the [`Connection`] must allow chat for as long as the message waits and
//!   runs. It is checked wherever the device is: before the message is
//!   stored, when its turn starts, every [`super::CANCEL_POLL`], and when
//!   the ending is stored; also before each tool call and typed node action.
//!   Once it does not, the turn ends as for a revoked device. Chat turned
//!   off and on again counts as off for what was sent before;
//! - an accepted message runs in the background and holds the drain pass
//!   itself, so a caller that goes away leaves nothing half done.

use crate::db::PgPool;

use super::{Answered, Ending, Message, Ticket, Uploads, check_text, room};
use crate::Fault;
use crate::http::AppState;
use crate::socket;

/// The right of one connection to chat, as it was when a message arrived.
#[derive(Clone, Copy)]
pub(super) struct Connection {
    pub(super) grant: i64,
    /// `connect_grants.chat_epoch`, which grows whenever chat is turned off.
    pub(super) epoch: i64,
}

impl Connection {
    /// Connection `grant` of `device` to `bot`, whose chat is `session`.
    /// `Unauthorized` when there is no such live connection, `Forbidden`
    /// when it may not chat.
    async fn open(
        pool: &PgPool,
        grant: i64,
        device: i64,
        bot: i64,
        session: i64,
    ) -> Result<Self, Fault> {
        let (allowed, epoch): (bool, i64) = sqlx::query_as(
            "SELECT 'questions:ask' = ANY (scopes), chat_epoch FROM croffle.connect_grants \
             WHERE id = $1 AND device_id = $2 AND bot_id = $3 AND session_id = $4 \
               AND expires_at > now()",
        )
        .bind(grant)
        .bind(device)
        .bind(bot)
        .bind(session)
        .fetch_optional(pool)
        .await?
        .ok_or(Fault::Unauthorized)?;
        if allowed {
            Ok(Self { grant, epoch })
        } else {
            Err(Fault::Forbidden)
        }
    }

    /// `Ok` while the connection has been allowed to chat ever since it was
    /// opened; faults as for [`Connection::open`].
    pub(super) async fn check(self, pool: &PgPool) -> Result<(), Fault> {
        let allowed: bool = sqlx::query_scalar(
            "SELECT 'questions:ask' = ANY (scopes) AND chat_epoch = $2 \
             FROM croffle.connect_grants WHERE id = $1 AND expires_at > now()",
        )
        .bind(self.grant)
        .bind(self.epoch)
        .fetch_optional(pool)
        .await?
        .ok_or(Fault::Unauthorized)?;
        if allowed {
            Ok(())
        } else {
            Err(Fault::Forbidden)
        }
    }
}

/// What became of a connected app's message.
pub(crate) struct ConnectedReply {
    /// Cursor of its `user` event.
    pub(crate) id: i64,
    /// The whole reply as stored, those of several bots each under its bot's
    /// name, or the stored output of the node action it typed. Empty while
    /// that action waits for `approval_id`.
    pub(crate) answer: String,
    /// Whether the bot ended without a reply in words.
    pub(crate) silent: bool,
    /// The pending approval of the node action it typed. Once a device
    /// approves it, the outcome is only stored in the chat.
    pub(crate) approval_id: Option<i64>,
}

/// Sends `text` in `session`, the chat of connection `grant` of `device` to
/// `bot`, and waits for its answer. Dropping the future stops nothing: an
/// accepted message is still answered in the chat.
///
/// Faults: `Unauthorized` only when the connection is gone or expired;
/// `Forbidden` when it may not chat, or a typed action's node refuses it;
/// `Invalid` for text or a typed action that cannot be sent; `Limited` when
/// the chat's line is full or the turn hit a limit; `Conflict` when the
/// reply was cancelled or several nodes could run the action; `Unavailable`
/// for every other failure, a reply stopped for too many tool calls
/// included. A turn or action that failed has its ending or
/// `error` event in the chat.
pub(crate) async fn connected(
    state: &AppState,
    grant: i64,
    device: i64,
    bot: i64,
    session: i64,
    text: &str,
) -> Result<ConnectedReply, Fault> {
    check_text(text)?;
    let connection = Connection::open(&state.pool, grant, device, bot, session).await?;
    let pass = state.chat.drain().interactive()?;
    let ticket = state.chat.queue(session)?;
    let (state, text) = (state.clone(), text.to_owned());
    let run = tokio::spawn(async move {
        let _pass = pass;
        let reply = answer(&state, connection, device, ticket, &text).await;
        // Says why a turn was stopped, and holds back a reply that
        // finished just before.
        connection.check(&state.pool).await?;
        reply
    });
    run.await.map_err(|_| Fault::Unavailable)?
}

async fn answer(
    state: &AppState,
    connection: Connection,
    device: i64,
    ticket: Ticket,
    text: &str,
) -> Result<ConnectedReply, Fault> {
    let message = Message {
        text,
        uploads: Uploads::default(),
        reply_to: 0,
        model: None,
    };
    let (id, answered) = state
        .chat
        .queued(ticket, device, Some(connection), message, &state.channels)
        .await?;
    let silent = match &answered {
        Answered::Turn(ending) => ending.silent(),
        Answered::Batch(endings) => endings.iter().all(|(_, ending)| ending.silent()),
        _ => false,
    };
    let (answer, approval_id) = match answered {
        Answered::Turn(Ending::Reply(reply)) => (reply, None),
        Answered::Turn(ending) => return Err(unanswered(&ending)),
        Answered::Batch(endings) => (together(&state.pool, &endings).await?, None),
        Answered::Approval(approval) => (String::new(), Some(approval)),
        Answered::Action(action) => {
            let output = socket::release(state, device, action, 0).await?;
            let output = output.map_err(|fault| match fault {
                Fault::Unauthorized => Fault::Unavailable,
                fault => fault,
            })?;
            (output, None)
        }
        // A connection's messages never steer.
        Answered::Steered | Answered::Withdrawn => return Err(Fault::Invalid),
    };
    Ok(ConnectedReply {
        id,
        answer,
        silent,
        approval_id,
    })
}

/// Why there is no reply, for a turn that ended as `ending`.
fn unanswered(ending: &Ending) -> Fault {
    match ending {
        Ending::Failed(fault @ (Fault::Conflict | Fault::Limited)) => *fault,
        // Neither the app's message nor its connection is at fault.
        Ending::Failed(_) | Ending::Reply(_) => Fault::Unavailable,
        Ending::Cancelled => Fault::Conflict,
    }
}

/// The replies in `endings`, those of all bots one message named, each under
/// its bot's name; the first one's fault when none replied.
async fn together(pool: &PgPool, endings: &[(i64, Ending)]) -> Result<String, Fault> {
    if !endings
        .iter()
        .any(|(_, ending)| matches!(ending, Ending::Reply(_)))
    {
        return Err(endings
            .first()
            .map_or(Fault::Unavailable, |(_, ending)| unanswered(ending)));
    }
    let bots: Vec<i64> = endings.iter().map(|(bot, _)| *bot).collect();
    let names = room::named(pool, &bots).await?;
    let replies: Vec<String> = endings
        .iter()
        .map(|(bot, ending)| {
            let name = names
                .iter()
                .find(|(id, _)| id == bot)
                .map_or("Deleted bot", |(_, name)| name.as_str());
            match ending {
                Ending::Reply(reply) if !ending.silent() => format!("{name}:\n{reply}"),
                Ending::Reply(_) | Ending::Failed(_) | Ending::Cancelled => {
                    format!("{name}: (no reply)")
                }
            }
        })
        .collect();
    Ok(replies.join("\n\n"))
}
