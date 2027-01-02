//! Shared bots, sessions, chat turns, and approvals of risky node actions.
//!
//! A workspace has one bot roster and conversation: every active device of
//! its user sees and may act on its bots, sessions, and pending approvals. Each
//! operation checks the device against the database first and again before
//! anything is dispatched on its behalf. The conversation itself lives only
//! in the event log; this module stores the roster, per-session reply
//! leases, the running AI turn of each session, and approvals.
//!
//! Nothing here executes action text. A node action a user typed and the
//! risk classifier allows, or that an active device approved, is returned
//! as an [`Action`] for the caller to route to a node. A typed action the
//! classifier gates is decided by the answering bot's approval policy
//! ([`crate::settings::approvals`]) for its category, read when the message
//! is answered, or by [`Chat::with_approval_mode`] for a bot without a
//! stored policy: under [`ApprovalMode::Auto`], the default, it takes the
//! same route as an allowed one; only [`ApprovalMode::Manual`] makes it a
//! pending approval. A policy change never decides an approval already
//! pending. Channel posts and
//! reactions are the AI's tools, never the user's: a typed `/say` or
//! `/react` is plain chat for the AI.
//!
//! # AI turns
//!
//! Plain chat starts an AI turn, one per session at a time, or in a group
//! one concurrent batch of turns (see [Chats and groups](#chats-and-groups)).
//! Its events, all with the sending device as actor:
//!
//! - `user` with the message and `ai_started` with empty text, committed
//!   together with `sessions.ai_turn` set to the `ai_started` cursor, which
//!   names the turn; for a message whose `user` was stored before, while it
//!   waited (see [Queued messages](#queued-messages)), only `ai_started`
//!   with that `user` cursor as decimal text;
//! - `ai_fallback` (`codex:12`) whenever the adapter moves to the next
//!   account, before any output;
//! - `ai_delta` with the next piece of the reply, at most 16 KiB each,
//!   stored about every [`FLUSH_INTERVAL`], so every device sees the reply
//!   grow and a replay shows it again;
//! - `ai_boundary` right before a tool call runs, after the reply text
//!   before it is flushed, with the decimal offset in UTF-16 code units
//!   into the whole reply, text the guard still holds back included, at
//!   which the call came; only when the reply grew since the previous
//!   `ai_boundary`, so a call before any text or right after another call
//!   has none. A call refused before it logs anything leaves no tool event
//!   after its boundary, so the reply splits there only when a tool event
//!   follows before the next `ai_boundary` or the ending. Images split the
//!   reply the same way;
//! - tool events of [`tools::execute`] for each tool call. Calls that cannot
//!   affect each other run at the same time, up to 8, and the others in the
//!   order they came, as the `calls` module describes; a question card
//!   (`tools::asking`) waits beside them. The first event of each call comes
//!   in the order of the calls, their outcomes as they finish: the `result`
//!   or `error` of a call names its `ai_tool` event as `call_id`, or its
//!   approval;
//! - `ai_tool` and `result` or `error` together for each provider-reported
//!   web operation, with the same reply boundaries and tool budget;
//! - `assistant_images` for images the provider itself answers with, and
//!   `ai_tool` `/images generate` with its outcome for each one a Codex turn
//!   makes with its own tool, as [Images](#images) describes;
//! - `ai_steered` once the adapter took a queued message into the running
//!   turn (see [Queued messages](#queued-messages)), after the reply text
//!   before it is flushed as before a tool call: `<user cursor>:<offset>`,
//!   both decimal, the cursor of the message's `user` event and the offset
//!   counted as an `ai_boundary`'s; it never moves an `ai_boundary`;
//! - exactly one ending, committed together with removing the turn from the
//!   session's live turns (clearing `ai_turn` for a lone turn): zero or
//!   more `assistant_part` and one `assistant` whose texts together are the
//!   whole reply, or `ai_cancelled` with empty text, or `ai_failed` with a
//!   [`Fault`] code.
//!
//! A bot with nothing to say ends its turn with [`silence::MARK`] alone. No
//! event ever holds that mark: the turn ends with an empty `assistant`, or
//! with what it said before the last message it took (`ai_steered`), and
//! drops its notes since then. Its tool events and images stay, and a failure
//! or a stop is still stored as one.
//!
//! Streamed text passes [`guard::Stream`] before it is stored; before a tool
//! call, the last word it holds back is released with the text before the
//! call when [`guard::Stream::pause`] finds it safe. A turn ends
//! with `ai_failed` when it exceeds [`MAX_REPLY_BYTES`] (`limited`), runs
//! longer than [`MAX_TURN`] (`unavailable`), its text looks like a
//! credential (`invalid`), its device is revoked (`unauthorized`), or it
//! runs away with tool calls (`runaway`, see [`runaway`]), which drops the
//! running calls and every waiting one; nothing is truncated. A call refused
//! by those limits writes no event.
//! A device asks to cancel with [`Chat::cancel`];
//! the turn checks for that and for revocation every [`CANCEL_POLL`] and
//! then drops the adapter, which kills the CLI, and every running call, none
//! of which logs anything after that. A cancellation recorded
//! before the ending wins over a finished reply, and a reply that finishes
//! after its device was revoked fails with `unauthorized`. A turn left open by a
//! dropped run is failed with `unavailable`, together with every other turn
//! of its batch, when its session starts the next turn. A turn left open
//! because the engine stopped mid-turn is
//! failed on the next startup by [`recover`] with [`INTERRUPTED`], so it is
//! never mistaken for a provider failure. An eligible direct request or safe
//! bot work may resume once. The durable pre-dispatch fence prevents replay
//! of a possible effect: its bot instead gets a read-only interrupted-unknown
//! inspection/report turn (module `restart`).
//! A development reload drains first (see [`Drain`]): replies, follow-ups,
//! and approvals finish before the engine restarts, and no automatic turn
//! starts meanwhile.
//!
//! # Queued messages
//!
//! Messages from sockets take their place in their session's [`Ticket`]
//! line as they arrive ([`Chat::queue`], at most [`MAX_QUEUED`] per
//! session) and are answered by [`Chat::send_queued`] one at a time, in
//! that order, instead of `Conflict`. Plain chat that arrives while an
//! earlier message of its session waits or runs is checked like any
//! message and stored at once as `user`, after the earlier message's own
//! up-front events; its turn later starts with `ai_started` whose text is
//! the decimal cursor of that `user` event, and no second `user`. A node
//! action stores nothing until its turn. Either closes the chat's open
//! question cards ([`asking::dismiss`]), so that it does not wait for an
//! answer; a connected app's message does not. A message that can steer the
//! running turn closes them only once that turn took or refused it: a turn
//! that ends on the closed card would lose it. The device is checked
//! again when the turn starts; a revoked device's queued message is dropped
//! and its `user` stays unanswered. Cancelling stops only the running turn. The
//! line lives in this process only, but accepted ordinary direct messages
//! have durable ordered recovery metadata. Unaccepted typed node actions
//! are lost, never repeated, when the engine stops. A message taken back while it waits
//! ([`rewind`]) is never answered.
//!
//! Such a stored message right behind the running one in line, with
//! nothing else between them and sent while that one was first in line,
//! steers it instead when it is for exactly one bot that answers in one of
//! that message's own AI turns (never an automatic turn, a turn of
//! [`Chat::send`], or a group follow-up), from the same device, still
//! active, with an equal model override or none for both (always none in a
//! group), and that turn is not being cancelled. The message is offered to
//! that turn's adapter (`ai::steer`); one offer is open at a time, since the
//! message behind waits until it is answered. Taken, the turn stores
//! `ai_steered`, goes on, and the message leaves the line answered once
//! that is stored, with no `ai_started` of its own. Refused, or never
//! delivered because the turn ended first, it keeps its place and gets its
//! own turn as above. When it may have reached the CLI without an answer,
//! or the turn stopped before `ai_steered` was stored, it leaves the line,
//! is never offered or answered again, and its send fails with that fault.
//!
//! A turn whose run panics after `ai_started`, while streaming, running
//! tool calls, or storing its ending, ends with `ai_failed` (`unavailable`)
//! like any other failure: the run is dropped first, which kills the CLI,
//! and the ending is stored as above, so pending approvals expire, a
//! cancellation recorded meanwhile still wins, and the session's lease is
//! released. The panic message is never stored or logged; the log records
//! only that the turn panicked. A panic while storing that failure is not
//! caught.
//!
//! # Images
//!
//! A socket message may carry images its device uploaded before (module
//! `images`), named by their IDs in order, and may then have no text. Its
//! `user` event tells only their number, `image_count`, and the uploads
//! become its images in the same transaction, wherever that event is
//! stored: an ID that cannot be used refuses the message whole. Every bot
//! that answers the message, follow-ups included, and a turn it steers get
//! the images beside the prompt; for a message without text, a turn of its
//! own is asked to describe them, a prompt that is never stored. A node
//! action takes no images: that is `Invalid` before anything is stored.
//! When the images cannot be read back, the turn fails.
//!
//! Every turn takes images from the provider, whatever started it. They are
//! stored as one `assistant_images` event with their number and empty text, in
//! order with the tool calls of the turn: after the reply text before them,
//! with an `ai_boundary` where that text grew, both in the transaction that
//! stores the images. They are no ending: `assistant` still follows, empty
//! when the reply is images alone. None are stored once the turn was cancelled
//! or its device revoked.
//!
//! An image that Codex makes with its own tool is a step of the turn in the
//! same order, with the events of `/images` `generate` ([`tools::Drawing`]):
//! `ai_tool` `/images generate` once it begins, after the reply text before it,
//! then `error` with the reason, or `result` with the account that made it and,
//! in the same transaction, its `assistant_images`. Both outcomes name the
//! first by `call_id`. A turn that ends before leaves it without an outcome.
//!
//! # Files
//!
//! A socket message may also carry files its device uploaded before (module
//! `files`), under the same rules as images and at most 6 together with
//! them; its `user` event tells their number, `file_count`. Every turn that
//! gets the images gets what `files::block` says of the files right before
//! the message's text, and a message without text is asked with a prompt
//! that is never stored. That block is data: whatever is derived from the
//! user's words, such as the title, recalled notes, and approvals, reads the
//! stored text alone.
//!
//! # Replies
//!
//! A socket message may answer an earlier message that shows in its chat,
//! named by a cursor as module `quote` describes; any other cursor is
//! `Invalid` before anything is stored. Its `user` event keeps the cursor as
//! `reply_to`, also for a node action. Every turn that answers the message,
//! follow-ups included, and a turn it steers get what `quote::block` says of
//! the quoted message before the block on the files and the text, read when
//! the turn starts or is steered. That block is data like the one on files.
//! No other message answers one.
//!
//! # Chats and groups
//!
//! A bot may have many direct chats (sessions); its primary one is the
//! session [`Chat::list`] names and messages of environment-linked channels
//! land in. A conversation of a channel connection has a session of its own
//! (`sessions.channel_only`), which is internal: to a device it is an
//! unknown session. A group chat is one session shared by 2 to 64 member
//! bots and led by its `sessions.bot_id`, with the same line and lease as
//! any session. A group's user message addresses bots mentioned anywhere in
//! its prose (`@Name`, `@#<bot ID>`, or `@all` for every member, lead first),
//! or else its lead, as the `room` module describes. Unknown leading
//! mentions are `Invalid`; unknown inline ones remain text. Prose is never
//! stripped. Each turn's events carry its answering bot as `bot_id`; the
//! `user` event carries the first addressed one and keeps the full text.
//!
//! In a group a mention may also name another bot of the account, a *guest*.
//! It answers once under its own model, tools and approvals, without joining
//! the chat. Its delegated/background work comes back there, but it may
//! leave no schedule ([`tools`]). Direct chats always answer with their own
//! bot and model choice: mentions there are references, resolved as quoted
//! ID/name data for that bot, never invitations or disclosure to another bot.
//! Existing guest exchanges from older engines still catch up (module `ai::group`).
//!
//! A message for one member is taken as that member's own bot would take it
//! in a direct chat: a typed node action after whitespace-separated leading
//! mentions uses that member's approval policy. Nothing scans its arguments,
//! and inline prose never becomes a command. In a direct chat only an own-bot
//! prefix may precede a typed action; a reference to another bot remains prose.
//!
//! Every member always answers with its own saved model, account, effort,
//! and Fast mode, whoever brings it in: a model override in any group
//! message is `Invalid` before anything is stored.
//!
//! A message that addresses several members is answered by all of them at
//! once. It is plain chat for each of them: a node action in it is
//! `Invalid`, so that an action never runs once per member. Under the
//! session's one lease and line place, a single transaction stores the
//! `user` event and
//! one `ai_started` per member, in mention order, each with the decimal
//! cursor of that `user` event as text. The first turn is
//! `sessions.ai_turn`, the others are `sessions.parallel_turns` in order;
//! one member never runs two turns of a session at once. The turns then run
//! concurrently, each with its own tool calls, approvals, deadline, and
//! ending; one turn's failure leaves the others running, and the message
//! is answered once every turn has ended. A turn that ends leaves the
//! batch, closing only its own pending approvals; when it was `ai_turn`,
//! the first remaining turn takes its place. `cancel_requested` belongs to
//! the whole batch: cancelling any of its turns stops all of them, and the
//! flag clears when the last one ends. Queued messages wait for the whole
//! batch.
//!
//! A bot that alone answers a message in a group, or alone takes an automatic
//! turn there, may bring other members in for it once: those it called with
//! `/room call` ([`tools::Calls`], kept by the running turn) and those its
//! reply starts by asking, mentions followed by a question as `room`
//! describes, each once. Once its reply is stored as an `assistant`, blank or
//! not, without a cancellation, they start one batch as above in the same lease,
//! renewed for the new turns, and the same line place, with the same device as
//! actor and `ai_started` texts naming the same `user` or automatic event, and
//! answer the same text. They bring in nobody again, nor does a member
//! answering with others; a failed, cancelled, or revoked first reply
//! brings in nobody, and any other reply text is just text.
//!
//! # Connected apps
//!
//! An outside AI app connected to a bot over MCP sends its messages with
//! `connected`, in the one direct chat of its connection, as the device
//! that approved it. They are ordinary messages in the chat's line with
//! ordinary turns, which may do all that others may, except that they never
//! steer a reply nor have theirs steered, so that each gets the answer to
//! itself. The connection is checked wherever the device is, and a
//! turn whose connection ended, or may no longer chat, fails with
//! `unauthorized` like one whose device was revoked.
//!
//! # Titles
//!
//! The first `user` message with text of a chat created as "New chat", once
//! stored, has the engine's helper model name that chat in the background,
//! as the `title` module describes; no reply waits for it. The account-wide
//! `chats.auto_organize` switch defaults on and controls both that title and
//! conservative local filing of this chat, never a whole-list Organize.
//!
//! # Automatic turns
//!
//! [`schedule`] runs reminders, scheduled prompts, bot messages, delegated
//! work, reports, and waking notices from other chats. Each turn names its cause by event cursor in
//! `ai_started`, never by adding a `user` event. A scheduled prompt may open
//! a chat of its own for each run. A job's turn that ended
//! while work it delegated is open goes on in the turn that reports on that
//! work ([`handoff`]). A legacy notification-only
//! reminder still posts `reminder` without starting a turn.

use std::collections::{HashMap, VecDeque};
use std::panic::AssertUnwindSafe;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::time::Duration;

use crate::ai::state::{Chats, Reserved};
use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
pub use croffle_engine_records::chat::*;
use croffle_proto::{MAX_CHAT_TEXT_BYTES, v1};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join_all};
use serde::{Deserialize, Serialize};
use sqlx::{PgExecutor, Postgres, Transaction};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{self, Instant, MissedTickBehavior};

use crate::Fault;
use crate::ai::compact::Completion;
use crate::ai::data::{self, BotModel};
use crate::ai::draw::Drawn;
use crate::ai::tools::{self, Access, Context, Drawing, asking};
use crate::ai::{Ai, CallFault, ModelOverride, Piece, Steered, ledger, silence, steer};
use crate::api;
use crate::auth::{Auth, Kind, lock_devices};
use crate::channels::Channels;
use crate::config::ApprovalMode;
use crate::documents::import::BotImport;
use crate::events::{self, Events};
use crate::guard;
use crate::http::{self, AppState};
use crate::images::{self, Picture};
use crate::nodes::{Hub, ToolOutput};
use crate::risk;
use crate::settings;

mod calls;
pub(crate) mod channel;
mod connected;
mod delete;
mod drain;
pub(crate) mod fork;
mod lifecycle;
mod queue;
pub(crate) mod read;
mod restart;
pub(crate) mod rewind;
pub(crate) mod runaway;
pub mod schedule;
mod title;
/// The chat list, and [`organize`], which has the AI sort it.
pub mod tree {
    pub(crate) mod organize;

    pub use croffle_engine_records::chat::tree::*;
}

use calls::Calls;
use connected::Connection;
pub(crate) use connected::connected;
pub(crate) use delete::{delete_bot, delete_own, retire_hidden};
pub use drain::{Drain, Pass};
use import::Transcript;
pub use queue::{MAX_QUEUED, Ticket};
use queue::{Mark, Open, Queue, Slot, Target, Want};
use room::Responder;
use runaway::{Limits, Verdict};

const MAX_BOTS: i64 = 64;
/// Longest one AI turn may run, a minute past the adapter's own limit for
/// one account.
pub const MAX_TURN: Duration = Duration::from_secs(61 * 60);
/// The session lease outlives every turn, so a lease can only expire after
/// its turn has ended or its engine has died.
const LEASE: Duration = Duration::from_secs(65 * 60);
const _: () = assert!(LEASE.as_secs() > MAX_TURN.as_secs() + 60);
/// Interval of the cancel and revocation check of a running turn.
pub const CANCEL_POLL: Duration = Duration::from_millis(250);
/// How long an open question card waits for the running turn to take the
/// message that closes it. A CLI may take none while its call waits.
const STEER_FIRST: Duration = Duration::from_secs(5);
/// Longest released reply text waits before it is stored as `ai_delta`.
pub const FLUSH_INTERVAL: Duration = Duration::from_millis(100);
/// Most reply text one turn may produce, in UTF-8 bytes.
pub const MAX_REPLY_BYTES: usize = 4 * 1024 * 1024;
/// Pieces buffered between the adapter and the turn.
const PIECE_QUEUE: usize = 32;
/// A bot and its session, as listed to every active device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bot {
    pub id: i64,
    pub name: String,
    pub session_id: i64,
}

/// Every bot with its primary direct chat, oldest first.
pub(crate) async fn bots(db: impl PgExecutor<'_>) -> Result<Vec<Bot>, Fault> {
    let rows: Vec<(i64, String, i64)> = sqlx::query_as(
        "SELECT b.id, b.name, s.id FROM croffle.bots b \
         JOIN croffle.sessions s ON s.bot_id = b.id AND s.is_primary ORDER BY b.id",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, session_id)| Bot {
            id,
            name,
            session_id,
        })
        .collect())
}

/// A chat message as a socket or connected app sends it.
#[derive(Clone, Copy)]
pub(crate) struct Message<'a> {
    /// May be blank when it has `uploads`.
    pub(crate) text: &'a str,
    pub(crate) uploads: Uploads<'a>,
    /// Cursor of the message it answers, or zero.
    pub(crate) reply_to: i64,
    pub(crate) model: Option<&'a ModelOverride>,
}

/// IDs of what a device uploaded for one message, each kind in order.
#[derive(Clone, Copy, Default)]
pub(crate) struct Uploads<'a> {
    pub(crate) images: &'a [String],
    pub(crate) files: &'a [String],
}

impl Uploads<'_> {
    fn is_empty(self) -> bool {
        self.images.is_empty() && self.files.is_empty()
    }
}

/// Whether live turn `$2` of session `$1` was cancelled, and whether it may
/// still act: device `$3` is active and connection `$4`, if not null, has
/// been allowed to chat in this session since epoch `$5`. No row for a turn
/// that ended.
macro_rules! live_turn {
    () => {
        concat!(
            "SELECT s.cancel_requested, \
             EXISTS (SELECT 1 FROM croffle.devices d WHERE d.id = $3) \
             AND ($4::bigint IS NULL OR EXISTS (\
                 SELECT 1 FROM croffle.connect_grants g \
                 WHERE g.id = $4 AND g.device_id = $3 AND g.bot_id = s.bot_id \
                   AND g.session_id = s.id AND g.expires_at > now() \
                   AND 'questions:ask' = ANY (g.scopes) AND g.chat_epoch = $5)) \
             AND ",
            chain::origin_live!("k.origin"),
            " FROM croffle.sessions s LEFT JOIN croffle.turn_chains k ON k.turn = $2 \
         WHERE s.id = $1 AND (s.ai_turn = $2 OR $2 = ANY (s.parallel_turns))"
        )
    };
}

/// What became of one chat message.
enum Answered {
    /// A node action to release.
    Action(Action),
    /// A node action that waits for this approval.
    Approval(i64),
    /// The AI turn of its one bot ended so; what a group's follow-up did is
    /// only stored.
    Turn(Ending),
    /// The turns of all its bots ended so, each with its bot, in order.
    Batch(Vec<(i64, Ending)>),
    /// A running turn took it.
    Steered,
    /// It was taken back while it waited.
    Withdrawn,
}

impl Answered {
    fn action(self) -> Option<Action> {
        match self {
            Self::Action(action) => Some(action),
            Self::Approval(_)
            | Self::Turn(_)
            | Self::Batch(_)
            | Self::Steered
            | Self::Withdrawn => None,
        }
    }
}

#[derive(Clone)]
pub struct Chat {
    pool: PgPool,
    events: Events,
    auth: Auth,
    ai: Ai,
    nodes: Hub,
    queue: Queue,
    drain: Drain,
    /// Mode of every category for a bot without a stored approval policy.
    approval_mode: ApprovalMode,
    /// Identical command failures in a row that end a turn nobody watches;
    /// `None` for no such guard.
    repeat_stop: Option<u32>,
}

impl Chats for Chat {
    fn approval_default(&self) -> ApprovalMode {
        Self::approval_default(self)
    }

    fn queued_or_running(&self, session: i64) -> bool {
        Self::queued_or_running(self, session)
    }

    fn reserve(&self, session: i64) -> BoxFuture<'_, Result<Box<dyn Reserved>, Fault>> {
        async move {
            let lease = self.compaction_lease(session).await?;
            Ok(Box::new(lease) as Box<dyn Reserved>)
        }
        .boxed()
    }
}

impl Chat {
    /// Chat in the default [`ApprovalMode::Auto`] for bots without a stored
    /// approval policy.
    pub fn new(pool: PgPool, events: Events, ai: Ai, nodes: Hub) -> Self {
        tools::attach_engine();
        Self {
            auth: Auth::new(pool.clone()),
            pool,
            events,
            ai,
            nodes,
            queue: Queue::default(),
            drain: Drain::default(),
            approval_mode: ApprovalMode::default(),
            repeat_stop: tools::repeat_stop(),
        }
    }

    /// Use this workspace's authority and the process-wide drain gate.
    #[must_use]
    pub(crate) fn with_runtime(self, auth: Auth, drain: Drain) -> Self {
        Self {
            auth,
            drain,
            ..self
        }
    }

    /// The drain gate every message and automatic turn passes; see
    /// [`Drain`].
    pub fn drain(&self) -> &Drain {
        &self.drain
    }

    /// The same chat, deciding new gated actions of chat and AI turns,
    /// scheduled ones included, by `mode` for every bot without a stored
    /// approval policy; a bot's stored policy always wins.
    #[must_use]
    pub fn with_approval_mode(self, mode: ApprovalMode) -> Self {
        Self {
            approval_mode: mode,
            ..self
        }
    }

    /// The same chat, ending a turn nobody watches after `stop` identical
    /// command failures in a row instead of what the environment sets;
    /// `None` for never.
    #[must_use]
    pub fn with_repeat_stop(self, stop: Option<u32>) -> Self {
        Self {
            repeat_stop: stop,
            ..self
        }
    }

    /// The mode for a bot without a stored approval policy, as set by
    /// [`Chat::with_approval_mode`].
    pub(crate) fn approval_default(&self) -> ApprovalMode {
        self.approval_mode
    }

    /// Adds a bot with its session and returns the session ID. The name is
    /// trimmed and must be 1 to 64 characters without control characters.
    pub async fn create(&self, device: i64, name: &str) -> Result<i64, Fault> {
        self.create_with(device, name, None).await
    }

    /// [`Chat::create`], with `ai` stored as the bot's own AI choice in the
    /// same transaction: either both exist afterwards or neither. Without
    /// it, the bot follows `ai.default`. `Invalid` for an unknown account
    /// or a malformed model, `Conflict` for an account not signed in.
    pub async fn create_with(
        &self,
        device: i64,
        name: &str,
        ai: Option<BotModel>,
    ) -> Result<i64, Fault> {
        self.create_seeded(device, name, ai, None).await
    }

    /// Create the bot and its primary chat, including reviewed documents and
    /// private history atomically. Imported messages never enter a turn.
    pub(crate) async fn create_seeded(
        &self,
        device: i64,
        name: &str,
        ai: Option<BotModel>,
        mut import: Option<(BotImport, Vec<Transcript>)>,
    ) -> Result<i64, Fault> {
        let name = bot_name(name)?;
        guard::check(name)?;
        self.active(device).await?;
        let mut tx = self.pool.begin().await?;
        Self::lock_roster(&mut tx).await?;
        let bots: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.bots")
            .fetch_one(&mut *tx)
            .await?;
        if bots >= MAX_BOTS {
            return Err(Fault::Limited);
        }
        // Locked before the bot's events, which take the event log: a
        // settings writer holds these locks while it waits for the log.
        let choice = match ai {
            Some(ai) => Some(data::lock_new_choice(&mut tx, device, ai).await?),
            None => {
                if import.is_some() {
                    settings::lock_writer(&mut tx, device).await?;
                }
                None
            }
        };
        let bot = add_bot(&mut tx, device, name).await?;
        let (notes, titles) = match &mut import {
            Some((documents, chats)) => (
                documents.insert_notes(&mut tx, bot).await?,
                chats.iter().map(Transcript::title).collect::<Vec<_>>(),
            ),
            None => (Vec::new(), Vec::new()),
        };
        let (session, ids) = tree::bot_chats(&mut tx, bot, &titles).await?;
        events::append_in(&mut tx, device, event("bot", bot, 0, 0, name)).await?;
        events::append_in(&mut tx, device, event("session", bot, session, 0, "")).await?;
        if let Some(choice) = choice {
            settings::put(&mut tx, device, &settings::bot_key(bot), &choice, false).await?;
        }
        if let Some((documents, chats)) = import {
            documents.write(&mut tx, bot, session, device).await?;
            events::imported_notes(&mut tx, device, bot, &notes).await?;
            if !chats.is_empty() {
                import::append(&mut tx, device, bot, &ids, &chats).await?;
                events::append_in(&mut tx, device, tree::notice()).await?;
            }
        }
        self.commit(tx).await?;
        Ok(session)
    }

    /// [`bots`] for an active device.
    pub async fn list(&self, device: i64) -> Result<Vec<Bot>, Fault> {
        self.active(device).await?;
        bots(&self.pool).await
    }

    /// The bot that owns `session`, a group's lead, for an active device.
    pub async fn session_bot(&self, device: i64, session: i64) -> Result<i64, Fault> {
        self.active(device).await?;
        sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1 AND NOT channel_only")
            .bind(session)
            .fetch_optional(&self.pool)
            .await?
            .ok_or(Fault::Invalid)
    }

    /// Records `text` from `device` in `session` and answers it, one turn
    /// or group batch per session at a time (`Conflict` while another
    /// runs).
    ///
    /// Plain chat runs an AI turn (see the module docs) and returns once its
    /// ending is stored; a failed, timed-out, or cancelled turn is `Ok`
    /// with its ending stored, a device revoked meanwhile `Unauthorized`.
    /// A node action the risk classifier allows is returned for dispatch,
    /// and so is a risky one the answering bot's approval policy sets to
    /// [`ApprovalMode::Auto`]; under [`ApprovalMode::Manual`] a risky one
    /// becomes a pending approval and returns `None`. Everything
    /// else, channel commands included, is chat for the AI, whose channel
    /// tools address the rooms `channels` links. `model` replaces the
    /// model, effort, or Fast mode of the bot's first step for this turn
    /// only, as the [`crate::ai`] module describes; recovery metadata retains
    /// it only with that message, never as the chat's saved selection.
    ///
    /// The bots mentioned anywhere in group prose answer, or without one
    /// its lead; direct chats always answer with their own bot, exactly as it
    /// would in its own direct chat; several answer concurrently, and this
    /// returns once all of them ended. In a group a leading `@` that
    /// addresses no single bot is `Invalid`. So are a node action in a
    /// message to several bots, and any `model` in a group or for a guest:
    /// each bot keeps its saved one.
    ///
    /// Credential-shaped text is `Invalid` and never stored.
    pub async fn send(
        &self,
        device: i64,
        session: i64,
        text: &str,
        model: Option<&ModelOverride>,
        channels: &Channels,
    ) -> Result<Option<Action>, Fault> {
        check_text(text)?;
        self.active(device).await?;
        if recovery::waiting(&self.pool, session).await? {
            return Err(Fault::Unavailable);
        }
        let Responder {
            bots,
            command,
            guests,
            own_models,
            unnamed,
            opening,
        } = room::responder(&self.pool, session, text).await?;
        let request = parse(&bots, command, own_models, model)?;
        let lease = Lease::acquire(&self.pool, session, None).await?;
        let turn = Turn {
            device,
            session,
            bots,
            guests,
            text,
            uploads: Uploads::default(),
            reply_to: 0,
            command,
            request,
            model,
            channels,
            unnamed,
            opening,
            asked: None,
            recorded: None,
            slot: None,
            lease: lease.token,
            connection: None,
        };
        let result = self.turn(turn).await;
        lease.release().await;
        result.map(|(_, answered)| answered.action())
    }

    /// The next place in `session`'s line for a message that arrives now,
    /// `Limited` while [`MAX_QUEUED`] messages of the session wait or run.
    /// Take it before anything runs in the background, so that messages
    /// keep their order.
    pub fn queue(&self, session: i64) -> Result<Ticket, Fault> {
        self.queue.take(session)
    }

    /// Whether a socket message or automatic turn owns a place in the line.
    /// Turns outside it are reflected by the database lease instead.
    pub(crate) fn queued_or_running(&self, session: i64) -> bool {
        self.queue.occupied(session)
    }

    /// Reserve an idle chat for in-place compaction. Later messages can
    /// record their `user` at once but must wait for the lease to be freed.
    pub(crate) async fn compaction_lease(&self, session: i64) -> Result<Lease, Fault> {
        let ticket = self.queue(session).map_err(|_| Fault::Conflict)?;
        if ticket.behind() {
            return Err(Fault::Conflict);
        }
        let (_, slot) = ticket.into_parts();
        // The job, not the HTTP caller, owns acquisition to completion.
        Lease::acquire(&self.pool, session, Some(slot)).await
    }

    /// [`Chat::send`] for the message whose place is `ticket`: answered
    /// after every earlier message of its session instead of `Conflict`,
    /// as the module docs describe. `Conflict` only when the session's
    /// lease is held outside the line.
    pub async fn send_queued(
        &self,
        ticket: Ticket,
        device: i64,
        text: &str,
        model: Option<&ModelOverride>,
        channels: &Channels,
    ) -> Result<Option<Action>, Fault> {
        let message = Message {
            text,
            uploads: Uploads::default(),
            reply_to: 0,
            model,
        };
        self.send_message(ticket, device, message, channels).await
    }

    /// [`Chat::send_queued`] for a message that may carry images and files and
    /// answer another one, as the module docs describe.
    pub(crate) async fn send_message(
        &self,
        ticket: Ticket,
        device: i64,
        message: Message<'_>,
        channels: &Channels,
    ) -> Result<Option<Action>, Fault> {
        self.queued(ticket, device, None, message, channels)
            .await
            .map(|(_, answered)| answered.action())
    }

    /// [`Chat::send_message`], for the app of `connection` if any, as the
    /// module docs describe. Returns the cursor of the message's `user`
    /// event and what became of it.
    async fn queued(
        &self,
        mut ticket: Ticket,
        device: i64,
        connection: Option<Connection>,
        message: Message<'_>,
        channels: &Channels,
    ) -> Result<(i64, Answered), Fault> {
        let Message {
            uploads,
            reply_to,
            model,
            ..
        } = message;
        let text = message.checked()?;
        let session = ticket.session;
        if recovery::waiting(&self.pool, session).await? {
            return Err(Fault::Unavailable);
        }
        let Responder {
            bots,
            command,
            guests,
            own_models,
            unnamed,
            opening,
        } = room::responder(&self.pool, session, text).await?;
        let request = parse(&bots, command, own_models, model)?;
        if request.is_some() && !uploads.is_empty() {
            return Err(Fault::Invalid);
        }
        quote::check(&self.pool, session, reply_to).await?;
        ticket.after_recorded().await;
        let behind = ticket.behind();
        let want = match (bots.as_slice(), connection) {
            (&[bot], None) if request.is_none() => Some(Want { device, bot, model }),
            _ => None,
        };
        let steers = behind && want.is_some_and(|want| ticket.steers(want));
        let asked = if behind {
            self.permitted(device, connection).await?;
            let mut tx = self.pool.begin().await?;
            // This early write has no lease yet. Keep the session active
            // until the message commits, just as a lease would.
            sqlx::query("SELECT id FROM croffle.sessions WHERE id = $1 FOR KEY SHARE")
                .bind(session)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(Fault::Invalid)?;
            if connection.is_none() {
                hidden::show(&mut tx, session, device).await?;
            }
            if connection.is_none() && !steers {
                asking::dismiss(&mut tx, device, session).await?;
            }
            let user = match request {
                None => {
                    Some(ask(&mut tx, device, bots[0], session, text, uploads, reply_to).await?)
                }
                Some(_) => None,
            };
            if let Some(user) = user
                && connection.is_none()
            {
                restart::accepted(&mut tx, user, model).await?;
            }
            self.commit(tx).await?;
            if let (Some(user), true) = (user, unnamed) {
                self.name_later(device, session, user, opening);
            }
            user
        } else {
            None
        };
        if behind {
            ticket.recorded();
        }
        let result = async {
            if let (Some(user), Some(want)) = (asked, want) {
                let steered = {
                    let mut steer =
                        pin!(self.steer(&mut ticket, want, user, text, uploads, reply_to));
                    if steers {
                        let answer = time::timeout(STEER_FIRST, &mut steer).await;
                        self.dismiss(device, session).await?;
                        match answer {
                            Ok(steered) => steered,
                            Err(_) => steer.await,
                        }
                    } else {
                        steer.await
                    }
                };
                match steered {
                    Ok(true) => return Ok((user, Answered::Steered)),
                    Ok(false) => {}
                    Err(fault) => {
                        // The turn stopped with it because messages are taken
                        // back: no failure when it goes with them.
                        if ticket.held() {
                            ticket.after_turn().await;
                            if !shows(&self.pool, user).await? {
                                return Ok((user, Answered::Withdrawn));
                            }
                        }
                        return Err(fault);
                    }
                }
            }
            ticket.after_turn().await;
            self.permitted(device, connection).await?;
            let (recorded, slot) = ticket.into_parts();
            let lease = Lease::acquire(&self.pool, session, Some(slot)).await?;
            let turn = Turn {
                device,
                session,
                bots,
                guests,
                text,
                uploads,
                reply_to,
                command,
                request,
                model,
                channels,
                unnamed,
                opening,
                asked,
                recorded,
                slot: lease.slot.as_ref().filter(|_| connection.is_none()),
                lease: lease.token,
                connection,
            };
            let result = self.turn(turn).await;
            lease.release().await;
            result
        }
        .await;
        if let Some(user) = asked
            && !matches!(result, Ok((_, Answered::Steered)))
        {
            // Aborting a task at process shutdown does not reach here:
            // genuinely waiting work keeps its durable recovery claim.
            // What the sender hears counts; without this, the next message to
            // start settles it.
            if restart::settled(&self.pool, user).await.is_err() {
                tracing::warn!(event = "chat_request_not_settled");
            }
        }
        result
    }

    /// Closes the open question cards of `session` for a message `device`
    /// sent there.
    async fn dismiss(&self, device: i64, session: i64) -> Result<(), Fault> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT id FROM croffle.sessions WHERE id = $1 FOR KEY SHARE")
            .bind(session)
            .execute(&mut *tx)
            .await?;
        asking::dismiss(&mut tx, device, session).await?;
        self.commit(tx).await
    }

    /// Offers the waiting plain chat message `text`, stored as the `user`
    /// event at cursor `user` with its `uploads` and `reply_to`, to the running
    /// turn of the message right before it in `ticket`'s line, once that
    /// turn takes `want`, as the module docs describe. `true` once the turn
    /// took it; `false` when the message waits for a turn of its own: no
    /// turn takes it, the turn is being cancelled, or it refused or never
    /// got the message. The fault when the message may have reached the CLI
    /// without an answer: it is never offered or answered again.
    async fn steer(
        &self,
        ticket: &mut Ticket,
        want: Want<'_>,
        user: i64,
        text: &str,
        uploads: Uploads<'_>,
        reply_to: i64,
    ) -> Result<bool, Fault> {
        let Some(turn) = ticket.steerable(want).await else {
            return Ok(false);
        };
        self.active(want.device).await?;
        let running: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM croffle.sessions \
             WHERE id = $1 AND (ai_turn = $2 OR $2 = ANY (parallel_turns)) \
               AND NOT cancel_requested)",
        )
        .bind(ticket.session)
        .bind(turn)
        .fetch_one(&self.pool)
        .await?;
        if !running {
            return Ok(false);
        }
        let references = room::references(&self.pool, ticket.session, text).await?;
        let (input, outcome) = if uploads.is_empty() && reply_to == 0 && references.is_empty() {
            steer::Input::new(user, text)
        } else {
            let session = ticket.session;
            let Attached {
                images,
                files,
                reply,
                ..
            } = Attached::load(&self.pool, session, user, uploads, reply_to, Some(turn)).await?;
            steer::Input::with_images(user, &format!("{references}{reply}{files}{text}"), images)
        };
        // Persist uncertainty before delivery, not after the CLI acknowledges.
        // An unacknowledged steering input must never become a fresh command.
        let mut tx = self.pool.begin().await?;
        let active: Option<bool> = sqlx::query_scalar(
            "SELECT coalesce(ai_turn = $2, false) AND NOT cancel_requested \
             FROM croffle.sessions WHERE id = $1 FOR UPDATE",
        )
        .bind(ticket.session)
        .bind(turn)
        .fetch_optional(&mut *tx)
        .await?;
        if active != Some(true) {
            return Ok(false);
        }
        sqlx::query(
            "UPDATE croffle.event_records SET restart_state = 'done', restart_steering = true \
             WHERE cursor = $1",
        )
        .bind(user)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE croffle.event_records SET restart_steering = true WHERE cursor = $1")
            .bind(turn)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        let answer = if ticket.offer(want, turn, input).is_err() {
            Ok(false)
        } else {
            // Dropped before it was written to the CLI.
            outcome.await.unwrap_or(Ok(false))
        };
        if matches!(answer, Ok(false)) {
            let mut tx = self.pool.begin().await?;
            // Suspension records an ending even for an input still being
            // offered. A refused steer may wait only if it has no such ending.
            sqlx::query("SELECT id FROM croffle.sessions WHERE id = $1 FOR UPDATE")
                .bind(ticket.session)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "UPDATE croffle.event_records SET restart_state = 'queued', restart_steering = false \
                 WHERE cursor = $1 AND restart_turn IS NULL AND restart_steering",
            )
            .bind(user)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE croffle.event_records SET restart_steering = false WHERE cursor = $1",
            )
            .bind(turn)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
        } else {
            sqlx::query(
                "UPDATE croffle.event_records SET restart_steering = false WHERE cursor = $1",
            )
            .bind(user)
            .execute(&self.pool)
            .await?;
        }
        answer
    }

    /// Stores and answers one message under its session's lease; returns the
    /// cursor of its `user` event and what became of it.
    async fn turn(&self, turn: Turn<'_>) -> Result<(i64, Answered), Fault> {
        let Turn {
            device,
            session,
            bots,
            guests,
            text,
            uploads,
            reply_to,
            command,
            request,
            model,
            channels,
            unnamed,
            opening,
            asked,
            recorded,
            slot,
            lease,
            connection,
        } = turn;
        // Only a message to one bot carries a node action.
        let bot_id = bots[0];
        let fallback = self.approval_mode;
        let risky = match &request {
            Some(request) => request.gated(&self.pool, bot_id, fallback).await?,
            None => false,
        };
        let mut tx = self.pool.begin().await?;
        // Locks the session row before the event log, like every writer of
        // a turn's ending.
        close_open(&mut tx, session).await?;
        if let Some(user) = asked {
            let settled: bool = sqlx::query_scalar(
                "SELECT coalesce(restart_state = 'done', false) FROM croffle.event_records \
                 WHERE cursor = $1",
            )
            .bind(user)
            .fetch_one(&mut *tx)
            .await?;
            if settled || !shows(&mut *tx, user).await? {
                sqlx::query(
                    "UPDATE croffle.event_records SET restart_state = 'done' WHERE cursor = $1",
                )
                .bind(user)
                .execute(&mut *tx)
                .await?;
                self.commit(tx).await?;
                return Ok((user, Answered::Withdrawn));
            }
        }
        if connection.is_none() && asked.is_none() {
            hidden::show(&mut tx, session, device).await?;
            asking::dismiss(&mut tx, device, session).await?;
        }
        hold_guests(&mut tx, &guests).await?;
        let approval_id = if risky {
            sqlx::query_scalar(
                "INSERT INTO croffle.approvals (session_id, requested_by, action) \
                 VALUES ($1, $2, $3) RETURNING id",
            )
            .bind(session)
            .bind(device)
            .bind(command)
            .fetch_one(&mut *tx)
            .await?
        } else {
            0
        };
        let user = match asked {
            Some(cursor) => cursor,
            None => ask(&mut tx, device, bot_id, session, text, uploads, reply_to).await?,
        };
        if risky {
            let requested = event("approval_requested", bot_id, session, approval_id, command);
            events::append_in(&mut tx, device, requested).await?;
        }
        if request.is_none() {
            // Every turn of a batch names the message it answers.
            let cause = if bots.len() > 1 { Some(user) } else { asked };
            let turns = start_turns(&mut tx, device, &bots, session, cause).await?;
            if connection.is_none() {
                if asked.is_none() {
                    restart::accepted(&mut tx, user, model).await?;
                }
                restart::started(&mut tx, user, turns[0]).await?;
            }
            if let Some(connection) = connection {
                let origin = chain::Origin::App {
                    grant: connection.grant,
                    epoch: connection.epoch,
                };
                for &turn in &turns {
                    chain::set_origin(&mut tx, turn, &origin).await?;
                }
            }
            self.commit(tx).await?;
            if unnamed && asked.is_none() {
                self.name_later(device, session, user, opening);
            }
            // Several bots bring in nobody.
            let calls = (bots.len() == 1).then(tools::Calls::default);
            let attached = Attached::load(&self.pool, session, user, uploads, reply_to, None).await;
            // Each turn checks the device before its adapter starts.
            let batch: Vec<Running<'_>> = bots
                .iter()
                .zip(turns)
                .map(|(&bot, turn)| Running {
                    device,
                    session,
                    bot,
                    turn,
                    prompt: prompt(text, uploads),
                    prior_calls: &[],
                    read_only: false,
                    attached: attached.as_ref().map_err(|fault| *fault),
                    automatic: false,
                    kind: connection.map_or(ledger::Kind::Chat, |_| ledger::Kind::Connected),
                    model,
                    channels,
                    calls: calls.as_ref(),
                    connection,
                })
                .collect();
            let mut steering: Vec<Option<Steering>> = batch
                .iter()
                .map(|running| slot.map(|slot| Steering::open(slot, running)))
                .collect();
            drop(recorded);
            if let [running] = batch.as_slice() {
                let steering = steering.pop().flatten();
                let ending = self.reply_alone(running, steering, user, lease).await?;
                return Ok((user, Answered::Turn(ending)));
            }
            let endings = self.replies(&batch, steering).await?;
            return Ok((
                user,
                Answered::Batch(bots.into_iter().zip(endings).collect()),
            ));
        }
        self.commit(tx).await?;
        drop(recorded);
        if risky {
            return Ok((user, Answered::Approval(approval_id)));
        }

        // Everything below acts on the device's behalf.
        self.permitted(device, connection).await?;
        let action = Action {
            session_id: session,
            bot_id,
            text: command.to_owned(),
        };
        Ok((user, Answered::Action(action)))
    }

    /// Runs `running`, which alone answers the event `cause` under the lease
    /// `token`, and then the turns of those it brings in
    /// ([`Chat::follow_up`]); returns its own ending as stored.
    async fn reply_alone(
        &self,
        running: &Running<'_>,
        steering: Option<Steering>,
        cause: i64,
        token: Option<i64>,
    ) -> Result<Ending, Fault> {
        let ending = self.reply_with(running, steering).await?;
        if let (Ending::Reply(reply), Some(calls)) = (&ending, running.calls) {
            let called = calls.called();
            self.follow_up(running, cause, reply, &called, token)
                .await?;
        }
        Ok(ending)
    }

    /// The one follow-up of the group turn `first`, which alone answered
    /// the event `cause`, a user's message or what started an automatic turn,
    /// with `reply`: the other members that `reply` asks
    /// and those the turn `called` answer the same event in one batch of
    /// concurrent turns, by the same device, under the same lease `token`,
    /// renewed so that it outlives this batch too. Nothing starts when the
    /// lease is lost, and they bring in nobody.
    async fn follow_up(
        &self,
        first: &Running<'_>,
        cause: i64,
        reply: &str,
        called: &[i64],
        token: Option<i64>,
    ) -> Result<(), Fault> {
        let bots = room::brought_in(&self.pool, first.session, first.bot, reply, called).await?;
        if bots.is_empty() {
            return Ok(());
        }
        self.active(first.device).await?;
        let mut tx = self.pool.begin().await?;
        let renewed = sqlx::query(
            "UPDATE croffle.sessions SET lease_expires = now() + make_interval(secs => $3) \
             WHERE id = $1 AND lease = $2 AND lease_expires > now()",
        )
        .bind(first.session)
        .bind(token)
        .bind(LEASE.as_secs_f64())
        .execute(&mut *tx)
        .await?;
        if renewed.rows_affected() == 0 {
            return Ok(());
        }
        close_open(&mut tx, first.session).await?;
        let turns = start_turns(&mut tx, first.device, &bots, first.session, Some(cause)).await?;
        chain::joined(&mut tx, first.turn, &turns).await?;
        self.commit(tx).await?;
        let batch: Vec<Running<'_>> = bots
            .iter()
            .zip(turns)
            .map(|(&bot, turn)| Running {
                bot,
                turn,
                model: None,
                calls: None,
                ..*first
            })
            .collect();
        self.replies(&batch, Vec::new()).await.map(drop)
    }

    /// Runs every turn of `batch` concurrently, each to its own ending,
    /// steered through the [`Steering`] at its index in `steering`, if any:
    /// one turn's failure, cancellation by its own checks, or panic leaves
    /// the others running. Returns once all ended, with their endings as
    /// stored or the first error, in batch order.
    async fn replies(
        &self,
        batch: &[Running<'_>],
        steering: Vec<Option<Steering>>,
    ) -> Result<Vec<Ending>, Fault> {
        let steering = steering.into_iter().chain(std::iter::repeat_with(|| None));
        join_all(
            batch
                .iter()
                .zip(steering)
                .map(|(running, steering)| self.reply_with(running, steering)),
        )
        .await
        .into_iter()
        .collect()
    }

    /// Runs the AI turn `running` and stores its ending, `unavailable` when
    /// the run panics; returns the ending as stored. The next message in its
    /// line may steer it through `steering`, if any, while it runs.
    async fn reply_with(
        &self,
        running: &Running<'_>,
        steering: Option<Steering>,
    ) -> Result<Ending, Fault> {
        // The whole run, the CLI included, is dropped once this returns.
        let compactions = Arc::default();
        let caught = AssertUnwindSafe(self.respond(running, steering, &compactions))
            .catch_unwind()
            .await;
        match caught {
            Ok(result) => return result,
            // The payload may quote reply text.
            Err(payload) => drop(payload),
        }
        tracing::error!(
            session = running.session,
            turn = running.turn,
            "ai turn panicked"
        );
        self.end(
            running,
            Ending::Failed(Fault::Unavailable),
            None,
            &compactions,
        )
        .await
    }

    /// Runs the AI turn `running` and stores its ending; returns the ending
    /// as stored.
    async fn respond(
        &self,
        running: &Running<'_>,
        steering: Option<Steering>,
        compactions: &Arc<crate::ai::compact::Boundaries>,
    ) -> Result<Ending, Fault> {
        let mut reply = Reply::default();
        let (inbox, open) = steering
            .map(|steering| (steering.inbox, steering.open))
            .unzip();
        // Every future of the run, the CLI and its inbox included, is
        // dropped on return.
        // On the heap, as is the run itself: a turn lies under many calls, and
        // a worker thread has only 2 MiB of stack for all of them.
        let end = Box::pin(self.drive(running, &mut reply, inbox, compactions)).await;
        // Nothing may be offered to the turn once its run is over.
        drop(open);
        let completion = reply.completion.take();
        let (ending, result) = match end {
            End::Done => (
                reply.finish().map_or_else(Ending::Failed, Ending::Reply),
                Ok(()),
            ),
            End::Failed(fault) => (Ending::Failed(fault), Ok(())),
            End::Cancelled => (Ending::Cancelled, Ok(())),
            End::Revoked => (
                Ending::Failed(Fault::Unauthorized),
                Err(Fault::Unauthorized),
            ),
        };
        let stored = self.end(running, ending, completion, compactions).await?;
        result.map(|()| stored)
    }

    /// Runs the adapter for `running`, storing its streamed text in `reply`
    /// and as `ai_delta` events, starting its tool calls in order, each as
    /// soon as those before it ([`Calls`]) and the pace ([`Limits::room`])
    /// let it, and storing its images, those it makes included, and web
    /// operations in order with them, each after its `ai_boundary`, and
    /// marking each message it took from `inbox` with `ai_steered`, until it
    /// finishes or the turn has to stop.
    async fn drive(
        &self,
        running: &Running<'_>,
        reply: &mut Reply,
        inbox: Option<steer::Inbox>,
        compactions: &Arc<crate::ai::compact::Boundaries>,
    ) -> End {
        let Attached {
            images,
            files,
            reply: mut answered,
            mut question_cursor,
        } = match running.attached {
            Ok(attached) => attached.clone(),
            Err(fault) => return End::Failed(fault),
        };
        if !running.automatic {
            match room::references(&self.pool, running.session, running.prompt).await {
                Ok(references) if !references.is_empty() => {
                    answered = format!("{references}{answered}").into();
                }
                Ok(_) => {}
                Err(fault) => return End::Failed(fault),
            }
        }
        let (sender, mut pieces) = mpsc::channel(PIECE_QUEUE);
        // Erase the adapter future here so callers don't have to prove Send
        // through the entire prompt, recall and HTTP stack.
        let mut run = self
            .ai
            .run_interactive(
                &self.pool,
                running.bot,
                running.session,
                running.prompt,
                running.model,
                steer::Stream {
                    tx: sender,
                    inbox,
                    images,
                    files,
                    reply: answered,
                    approvals: self.approval_mode,
                    kind: running.kind,
                    turn: Some(running.turn),
                    compactions: Some(compactions.clone()),
                },
            )
            .boxed();
        let deadline = time::sleep(MAX_TURN);
        tokio::pin!(deadline);
        // Check before polling the adapter at all. Keep later checks in the
        // select, not in a branch body: loading direct chat context can use
        // the entire member pool. Those reads must keep making progress
        // while the check waits for a connection.
        let check = || async {
            self.check(running)
                .await
                .unwrap_or_else(|fault| Some(End::Failed(fault)))
        };
        if let Some(end) = check().await {
            return end;
        }
        let stop = async {
            let mut poll = time::interval_at(Instant::now() + CANCEL_POLL, CANCEL_POLL);
            poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                poll.tick().await;
                if let Some(end) = check().await {
                    return end;
                }
            }
        };
        tokio::pin!(stop);
        let mut flush_at: Option<Instant> = None;
        // Each step with the reply offset at which it came.
        let mut steps: VecDeque<(Step, usize)> = VecDeque::new();
        // What the turn's calls saw; it ends with the turn.
        let mut focus = tools::Focus::guarding(self.repeat_stop.filter(|_| running.automatic));
        focus.resume_after(running.prior_calls);
        if running.read_only {
            focus.recovery_read_only();
        }
        let mut limits = Limits::new(Instant::now());
        // Everything the turn awaits below while they run goes on beside them.
        let mut calls = Calls::default();
        // The images the CLI is making, by its own names.
        let mut drawings: HashMap<String, Drawing> = HashMap::new();
        let mut outcome: Option<Result<Option<Completion>, Fault>> = None;
        let mut open = true;
        loop {
            if !open && outcome.is_some() {
                // Completed web operations and images are still stored below.
                calls.clear();
            }
            while calls.settled()
                && steps.front().is_some_and(|(step, _)| match step {
                    Step::Tool { access, .. } => {
                        outcome.is_some()
                            || limits.stuck()
                            || (limits.room() <= Instant::now()
                                && access.as_ref().is_none_or(|access| calls.admits(access)))
                    }
                    _ => true,
                })
                && let Some((step, at)) = steps.pop_front()
            {
                match step {
                    // Nobody waits for it once the adapter returned.
                    Step::Tool { .. } if outcome.is_some() => {}
                    Step::Tool { answer, .. } if limits.stuck() => {
                        let _ = answer.send(Err(Fault::Runaway.into()));
                    }
                    Step::Tool {
                        action,
                        access,
                        answer,
                        question_cursor,
                    } => {
                        if let Err(fault) = calls.beside(self.boundary(running, reply, at)).await {
                            return End::Failed(fault);
                        }
                        limits.started(Instant::now());
                        let call = tools::Call::default();
                        let logged = call.logged();
                        let identity = tools::identity(&action);
                        let effect = access
                            .as_ref()
                            .is_some_and(Access::exclusive)
                            .then_some(identity);
                        let tool =
                            self.tool(running, &focus, call, action, question_cursor, effect);
                        calls.start(tool, access, logged, identity, answer);
                    }
                    Step::Web { label, failed } => {
                        let result = (!failed).then_some(()).ok_or(Fault::Unavailable);
                        match calls
                            .beside(self.web(running, reply, at, label, result))
                            .await
                        {
                            Ok(()) => {}
                            Err(Fault::Unauthorized) => return End::Revoked,
                            Err(fault) => return End::Failed(fault),
                        }
                    }
                    Step::Drawing { id } => {
                        match calls.beside(self.drawing(running, reply, at)).await {
                            Ok(Ok(drawing)) => {
                                drawings.insert(id, drawing);
                            }
                            Ok(Err(end)) => return end,
                            Err(fault) => return End::Failed(fault),
                        }
                    }
                    Step::Drawn { id, made } => {
                        let drawing = drawings.remove(&id);
                        match calls
                            .beside(self.drawn(running, reply, at, drawing, &made))
                            .await
                        {
                            Ok(None) => {}
                            Ok(Some(end)) => return end,
                            Err(fault) => return End::Failed(fault),
                        }
                    }
                    Step::Images(pictures) => {
                        match calls
                            .beside(self.gallery(running, reply, at, &pictures))
                            .await
                        {
                            Ok(None) => {}
                            Ok(Some(end)) => return end,
                            Err(fault) => return End::Failed(fault),
                        }
                    }
                }
            }
            if !open && let Some(outcome) = outcome {
                return outcome.map_or_else(End::Failed, |completion| {
                    reply.completion = completion;
                    End::Done
                });
            }
            // The next call waits for nothing but the pace; the turn goes on.
            let paced = calls.settled()
                && steps.front().is_some_and(|(step, _)| match step {
                    Step::Tool { access, .. } => {
                        access.as_ref().is_none_or(|access| calls.admits(access))
                    }
                    _ => false,
                });
            tokio::select! {
                biased;
                () = &mut deadline => return End::Failed(Fault::Unavailable),
                end = &mut stop => return end,
                () = compactions.changed() => {
                    match calls.beside(self.compacted(running, compactions)).await {
                        Ok(None) => {}
                        Ok(Some(end)) => return end,
                        Err(fault) => return End::Failed(fault),
                    }
                }
                piece = pieces.recv(), if open => {
                    let stored = match piece {
                        None => {
                            open = false;
                            Ok(())
                        }
                        Some(Piece::Text(text)) => match reply.push(&text) {
                            Ok(()) if reply.unstored().len() >= MAX_CHAT_TEXT_BYTES => {
                                flush_at = None;
                                calls.beside(self.flush(running, reply)).await
                            }
                            Ok(()) => {
                                if flush_at.is_none() && !reply.unstored().is_empty() {
                                    flush_at = Some(Instant::now() + FLUSH_INTERVAL);
                                }
                                Ok(())
                            }
                            Err(fault) => Err(fault),
                        },
                        // Only a turn that answers a room has these.
                        Some(Piece::Another) => Ok(()),
                        Some(Piece::Fallback(next)) => {
                            flush_at = None;
                            calls.beside(self.fallback(running, reply, &next)).await
                        }
                        Some(Piece::Steered(steered)) => {
                            flush_at = None;
                            question_cursor = Some(steered.user());
                            calls.beside(self.steered(running, reply, steered)).await
                        }
                        Some(Piece::Ended) => {
                            // An answer of its own, whatever comes next.
                            flush_at = None;
                            reply.pause();
                            reply.keep = reply.guarded;
                            calls.beside(self.flush(running, reply)).await
                        }
                        Some(Piece::Tool { action, reply: answer }) => {
                            match limits.arrived(Instant::now()) {
                                Verdict::Run => {
                                    // Text before a call is stored before its
                                    // events, with the held last word when it
                                    // is safe prose.
                                    flush_at = None;
                                    reply.pause();
                                    let access = asking::split(&action)
                                        .is_none()
                                        .then(|| Access::of(&action, &focus));
                                    let step = Step::Tool {
                                        action,
                                        access,
                                        answer,
                                        question_cursor,
                                    };
                                    steps.push_back((step, reply.units));
                                    calls.beside(self.flush(running, reply)).await
                                }
                                Verdict::Refuse => {
                                    let _ = answer.send(Err(Fault::Runaway.into()));
                                    Ok(())
                                }
                                Verdict::End => {
                                    calls.clear();
                                    Err(self.overrun(running, reply, &limits).await)
                                }
                            }
                        }
                        Some(Piece::Web { label, failed }) => {
                            // It has already run, so it cannot be refused
                            // and counts only toward the turn's total.
                            if limits.web_ran(Instant::now()) {
                                calls.clear();
                                return End::Failed(self.overrun(running, reply, &limits).await);
                            }
                            flush_at = None;
                            reply.pause();
                            steps.push_back((Step::Web { label, failed }, reply.units));
                            calls.beside(self.flush(running, reply)).await
                        }
                        Some(Piece::Drawing { id }) => {
                            // As before a call.
                            flush_at = None;
                            reply.pause();
                            steps.push_back((Step::Drawing { id }, reply.units));
                            calls.beside(self.flush(running, reply)).await
                        }
                        Some(Piece::Drawn { id, made }) => {
                            flush_at = None;
                            reply.pause();
                            steps.push_back((Step::Drawn { id, made }, reply.units));
                            calls.beside(self.flush(running, reply)).await
                        }
                        Some(Piece::Images(pictures)) => {
                            // As before a call.
                            flush_at = None;
                            reply.pause();
                            steps.push_back((Step::Images(pictures), reply.units));
                            calls.beside(self.flush(running, reply)).await
                        }
                    };
                    if let Err(fault) = stored {
                        return End::Failed(fault);
                    }
                }
                ended = calls.next(), if !calls.is_empty() => {
                    let Some((done, call, answer)) = ended else {
                        // The step after the call that began may be next.
                        continue;
                    };
                    // A call may notice a stop before the poll above does;
                    // neither the CLI nor the limits go on with that failure.
                    if done.is_err()
                        && let Some(end) = calls.beside(check()).await
                    {
                        return end;
                    }
                    if limits.repeated(focus.repeated()) {
                        calls.clear();
                        return End::Failed(self.overrun(running, reply, &limits).await);
                    }
                    // The adapter may have stopped waiting for it.
                    let _ = answer.send(limits.finished(call, done));
                }
                done = &mut run, if outcome.is_none() => outcome = Some(done),
                () = time::sleep_until(flush_at.unwrap_or_else(Instant::now)), if flush_at.is_some() => {
                    flush_at = None;
                    if let Err(fault) = calls.beside(self.flush(running, reply)).await {
                        return End::Failed(fault);
                    }
                }
                () = time::sleep_until(limits.room()), if paced => {}
            }
        }
    }

    /// Logs that `running` ends for its tool calls and stores the reply so
    /// far; answers the fault it ends with.
    async fn overrun(&self, running: &Running<'_>, reply: &mut Reply, limits: &Limits) -> Fault {
        limits.warn(running.session, running.turn);
        reply.pause();
        match self.flush(running, reply).await {
            Ok(()) => Fault::Runaway,
            Err(fault) => fault,
        }
    }

    /// One tool call of `running`, executed through the approval gate;
    /// `Conflict` once a connected app's turn has to stop, even before the
    /// next poll stops it.
    fn tool<'a>(
        &'a self,
        running: &'a Running<'_>,
        focus: &'a tools::Focus,
        call: tools::Call,
        action: String,
        question_cursor: Option<i64>,
        effect: Option<tools::Identity>,
    ) -> ToolCall<'a> {
        Box::pin(async move {
            if running.connection.is_some() && self.check(running).await?.is_some() {
                return Err(Fault::Conflict);
            }
            let context = Context {
                pool: &self.pool,
                ai: &self.ai,
                events: &self.events,
                nodes: &self.nodes,
                channels: running.channels,
                device: running.device,
                session: running.session,
                bot: running.bot,
                turn: running.turn,
                approval_mode: self.approval_mode,
                calls: running.calls,
                question_cursor,
                reaction_room: None,
                call: Some(&call),
            };
            tools::execute_classified(&context, focus, &action, effect).await
        })
    }

    /// Whether `running` has to stop: its batch cancelled, its device or
    /// connection revoked, or the turn no longer live in its session.
    async fn check(&self, running: &Running<'_>) -> Result<Option<End>, Fault> {
        self.auth.active().await?;
        stopped(&self.pool, live_turn!(), running).await
    }

    /// Stores the reply text released since the last flush as `ai_delta`
    /// events.
    async fn flush(&self, running: &Running<'_>, reply: &mut Reply) -> Result<(), Fault> {
        let unstored = reply.unstored();
        if unstored.is_empty() {
            return Ok(());
        }
        let mut tx = self.pool.begin().await?;
        for chunk in chunks(unstored) {
            events::append_in(&mut tx, running.device, running.event("ai_delta", chunk)).await?;
        }
        tx.commit().await?;
        self.events.wake();
        reply.stored = reply.text.len();
        Ok(())
    }

    /// Stores `ai_boundary` with the reply offset `at` before a tool call
    /// runs, unless the reply did not grow since the last one.
    async fn boundary(
        &self,
        running: &Running<'_>,
        reply: &mut Reply,
        at: usize,
    ) -> Result<(), Fault> {
        if at <= reply.marked {
            return Ok(());
        }
        let mut tx = self.pool.begin().await?;
        reply.mark(&mut tx, running, at).await?;
        self.commit(tx).await
    }

    /// Audit a completed native operation in one transaction. Unlike a
    /// `croffle` action this cannot request approval or dispatch work.
    async fn web(
        &self,
        running: &Running<'_>,
        reply: &mut Reply,
        at: usize,
        label: String,
        result: Result<(), Fault>,
    ) -> Result<(), Fault> {
        self.auth.active().await?;
        let mut tx = self.pool.begin().await?;
        lock_devices(&mut tx, &[running.device]).await?;
        turn_runs(&mut *tx, running.session, running.bot, running.turn).await?;
        reply.mark(&mut tx, running, at).await?;
        let call = v1::Event {
            text: label,
            ..running.event("ai_tool", "")
        };
        let outcome = match result {
            Ok(()) => running.event("result", "ok"),
            Err(fault) => running.event("error", fault.code()),
        };
        let outcome = v1::Event {
            call_id: events::append_in(&mut tx, running.device, call)
                .await?
                .cursor,
            ..outcome
        };
        events::append_in(&mut tx, running.device, outcome).await?;
        self.commit(tx).await
    }

    /// Stores `pictures`, which the provider answered with at the reply
    /// offset `at`, as `assistant_images`, together with the `ai_boundary`
    /// before it when the reply grew since the last one. Stores nothing and
    /// returns the end when `running` has to stop.
    async fn gallery(
        &self,
        running: &Running<'_>,
        reply: &mut Reply,
        at: usize,
        pictures: &[Picture],
    ) -> Result<Option<End>, Fault> {
        let mut tx = self.pool.begin().await?;
        // The session row stays locked, so a cancellation comes either
        // before this check or after the images.
        let locked = concat!(live_turn!(), " FOR SHARE OF s");
        if let Some(end) = stopped(&mut *tx, locked, running).await? {
            return Ok(Some(end));
        }
        reply.mark(&mut tx, running, at).await?;
        let gallery = v1::Event {
            image_count: count(pictures.len())?,
            ..running.event("assistant_images", "")
        };
        let gallery = events::append_in(&mut tx, running.device, gallery).await?;
        images::save(&mut tx, gallery.cursor, pictures).await?;
        self.commit(tx).await?;
        Ok(None)
    }

    /// Logs that the CLI began to make an image at the reply offset `at`, after
    /// the `ai_boundary` before it when the reply grew since the last one.
    /// Stores nothing and returns the end when `running` has to stop.
    async fn drawing(
        &self,
        running: &Running<'_>,
        reply: &mut Reply,
        at: usize,
    ) -> Result<Result<Drawing, End>, Fault> {
        let mut tx = self.pool.begin().await?;
        let locked = concat!(live_turn!(), " FOR SHARE OF s");
        if let Some(end) = stopped(&mut *tx, locked, running).await? {
            return Ok(Err(end));
        }
        reply.mark(&mut tx, running, at).await?;
        let (device, bot, session) = (running.device, running.bot, running.session);
        let drawing = Drawing::begin(&mut tx, device, bot, session).await?;
        self.commit(tx).await?;
        Ok(Ok(drawing))
    }

    /// Stores how the image `drawing` ended and, once it is made, the image.
    /// The rest is as for [`Chat::drawing`], which this makes up for when
    /// the CLI never said that it began.
    async fn drawn(
        &self,
        running: &Running<'_>,
        reply: &mut Reply,
        at: usize,
        drawing: Option<Drawing>,
        made: &Drawn,
    ) -> Result<Option<End>, Fault> {
        let mut tx = self.pool.begin().await?;
        let locked = concat!(live_turn!(), " FOR SHARE OF s");
        if let Some(end) = stopped(&mut *tx, locked, running).await? {
            return Ok(Some(end));
        }
        reply.mark(&mut tx, running, at).await?;
        let drawing = match drawing {
            Some(drawing) => drawing,
            None => {
                let (device, bot, session) = (running.device, running.bot, running.session);
                Drawing::begin(&mut tx, device, bot, session).await?
            }
        };
        drawing.end(&mut tx, made, Some("")).await?;
        self.commit(tx).await?;
        Ok(None)
    }

    /// Stores `ai_steered` once the adapter took the queued message of
    /// `steered` into the running turn: `<user>:<offset>`, the cursor of
    /// its `user` event and the offset counted as an `ai_boundary`'s, after
    /// the reply text before it is flushed, with the held last word when it
    /// is safe prose. Only then is the message accepted; dropped before,
    /// its outcome is unknown.
    async fn steered(
        &self,
        running: &Running<'_>,
        reply: &mut Reply,
        steered: Steered,
    ) -> Result<(), Fault> {
        reply.pause();
        reply.keep = reply.guarded;
        self.flush(running, reply).await?;
        let mut tx = self.pool.begin().await?;
        let at = format!("{}:{}", steered.user(), reply.units);
        events::append_in(&mut tx, running.device, running.event("ai_steered", &at)).await?;
        self.commit(tx).await?;
        steered.accept();
        Ok(())
    }

    /// Records confirmed native boundaries while the turn still owns the
    /// session. A stop leaves them for the ending transaction, never a later
    /// turn. No reply text is cut or replaced.
    async fn compacted(
        &self,
        running: &Running<'_>,
        compactions: &crate::ai::compact::Boundaries,
    ) -> Result<Option<End>, Fault> {
        if !compactions.pending() {
            return Ok(None);
        }
        let mut tx = self.pool.begin().await?;
        let locked = concat!(live_turn!(), " FOR SHARE OF s");
        if let Some(end) = stopped(&mut *tx, locked, running).await? {
            return Ok(Some(end));
        }
        let count = compactions
            .store(&mut tx, running.device, running.bot, running.session)
            .await?;
        self.commit(tx).await?;
        compactions.committed(count);
        Ok(None)
    }

    /// Records that the adapter moved to the account `next`.
    async fn fallback(
        &self,
        running: &Running<'_>,
        reply: &mut Reply,
        next: &str,
    ) -> Result<(), Fault> {
        self.flush(running, reply).await?;
        let mut tx = self.pool.begin().await?;
        events::append_in(&mut tx, running.device, running.event("ai_fallback", next)).await?;
        self.commit(tx).await
    }

    /// Stores the ending of `running`, closes its approvals and question
    /// card left pending, and removes it from the session's live turns. A
    /// cancellation
    /// recorded meanwhile replaces any other ending; a reply that finished
    /// after its device or connection was revoked fails instead, with
    /// `Unauthorized` returned once that is stored. `Conflict` when the
    /// turn was already ended elsewhere. Returns the ending as stored.
    async fn end(
        &self,
        running: &Running<'_>,
        ending: Ending,
        completion: Option<Completion>,
        compactions: &crate::ai::compact::Boundaries,
    ) -> Result<Ending, Fault> {
        // Events are checked again when stored; a reply whose cut parts
        // would fail that check fails as a whole instead.
        let ending = match ending {
            Ending::Reply(text) if chunks(&text).any(|chunk| guard::check(chunk).is_err()) => {
                Ending::Failed(Fault::Invalid)
            }
            ending => ending,
        };
        let mut tx = self.pool.begin().await?;
        let (cancelled, active): (bool, bool) =
            sqlx::query_as(concat!(live_turn!(), " FOR UPDATE OF s"))
                .bind(running.session)
                .bind(running.turn)
                .bind(running.device)
                .bind(running.connection.map(|connection| connection.grant))
                .bind(running.connection.map(|connection| connection.epoch))
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(Fault::Conflict)?;
        leave(&mut tx, running.session, running.turn).await?;
        restart::ended(&mut tx, running.turn).await?;
        if cancelled {
            // The user stopped it; `expire` finds no card open any more.
            asking::end(&mut tx, running.session, running.turn, asking::CANCELLED).await?;
        }
        tools::expire(&mut tx, running.session, running.turn).await?;
        // A reply may finish between a revocation and the turn's next check.
        let revoked = !active && !cancelled && matches!(ending, Ending::Reply(_));
        let ending = if cancelled {
            Ending::Cancelled
        } else if revoked {
            Ending::Failed(Fault::Unauthorized)
        } else {
            ending
        };
        let device = running.device;
        let mut idle = None;
        if matches!(&ending, Ending::Reply(_))
            && let Some(completion) = completion
        {
            let preferences = completion
                .store(
                    &mut tx,
                    (running.device, running.bot, running.session),
                    running.turn,
                )
                .await?;
            idle = preferences.map(|settings| (completion, settings));
        }
        let compacted = compactions
            .store(&mut tx, device, running.bot, running.session)
            .await?;
        match &ending {
            Ending::Reply(text) => {
                let mut parts = chunks(text).peekable();
                if parts.peek().is_none() {
                    events::append_in(&mut tx, device, running.event("assistant", "")).await?;
                }
                while let Some(part) = parts.next() {
                    let kind = if parts.peek().is_some() {
                        "assistant_part"
                    } else {
                        "assistant"
                    };
                    events::append_in(&mut tx, device, running.event(kind, part)).await?;
                }
            }
            Ending::Failed(fault) => {
                let failed = running.event("ai_failed", fault.code());
                events::append_in(&mut tx, device, failed).await?;
            }
            Ending::Cancelled => {
                events::append_in(&mut tx, device, running.event("ai_cancelled", "")).await?;
            }
        }
        self.commit(tx).await?;
        compactions.committed(compacted);
        if let Some((completion, settings)) = idle {
            completion
                .committed(
                    &self.ai,
                    &self.pool,
                    (running.bot, running.session),
                    running.turn,
                    settings,
                    self.approval_mode,
                )
                .await;
        }
        if revoked {
            return Err(Fault::Unauthorized);
        }
        Ok(ending)
    }

    /// Asks the AI turn `turn` of `session` to stop, on behalf of any
    /// active device, and with it every other turn of its group batch. The
    /// turns stop within [`CANCEL_POLL`] and end with `ai_cancelled`;
    /// queued messages still follow. `Conflict` when that turn is no
    /// longer running, `Invalid` for an unknown session.
    pub async fn cancel(&self, device: i64, session: i64, turn: i64) -> Result<(), Fault> {
        decision::cancel(&self.pool, &self.auth, device, session, turn).await
    }

    /// Approves or denies a pending approval on behalf of any active device.
    /// The first decision wins; later ones get `Conflict`. Returns the
    /// action to dispatch when a chat command is approved. The decision and
    /// the action belong to the bot that asked for the approval, the
    /// answering member or guest and never the lead in its place; an approval
    /// of a direct chat without that record belongs to the chat's bot.
    ///
    /// An approval of an AI tool call is decided only while its turn runs
    /// and its batch is not being cancelled, else `Conflict`; it returns
    /// `None`, because the waiting turn dispatches it. A `/manage` request
    /// can only be denied here; approving it is `Forbidden` and leaves it
    /// pending (see `Chat::approve_management`).
    pub async fn decide(
        &self,
        device: i64,
        approval_id: i64,
        approve: bool,
    ) -> Result<Option<Action>, Fault> {
        decision::settle(
            (&self.pool, &self.events, &self.auth),
            device,
            approval_id,
            approve,
            false,
        )
        .await
    }

    /// Approves the pending `/manage` request `approval_id`, and nothing
    /// else, on behalf of an active device, with the checks of
    /// [`Chat::decide`]. Only for the caller that then runs it
    /// ([`tools::manage`]).
    pub(crate) async fn approve_management(
        &self,
        device: i64,
        approval_id: i64,
    ) -> Result<(), Fault> {
        decision::settle(
            (&self.pool, &self.events, &self.auth),
            device,
            approval_id,
            true,
            true,
        )
        .await
        .map(drop)
    }

    async fn active(&self, device: i64) -> Result<(), Fault> {
        self.auth.check(device, Kind::Device).await
    }

    /// `Ok` while `device` is active and `connection`, if any, may chat.
    async fn permitted(&self, device: i64, connection: Option<Connection>) -> Result<(), Fault> {
        self.active(device).await?;
        match connection {
            Some(connection) => connection.check(&self.pool).await,
            None => Ok(()),
        }
    }

    /// Roster changes run one at a time, while reads go on. Locking the
    /// updatable view also locks its underlying table.
    async fn lock_roster(tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
        sqlx::query("LOCK TABLE croffle.bots IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut **tx)
            .await?;
        Ok(())
    }

    async fn commit(&self, tx: Transaction<'_, Postgres>) -> Result<(), Fault> {
        tx.commit().await?;
        self.events.notify();
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CancelRequest {
    session_id: i64,
    turn: i64,
}

#[derive(Serialize)]
struct Cancelled {
    ok: bool,
}

/// `POST /api/ai/cancel` `{"session_id":n,"turn":n}`: asks the running AI
/// turn named by the cursor of its `ai_started` event to stop, for an
/// active device, and answers `{"ok":true}`. A turn that already ended is
/// `conflict`.
pub(crate) async fn cancel(State(state): State<AppState>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let CancelRequest { session_id, turn } = match api::read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match state.chat.cancel(device, session_id, turn).await {
        Ok(()) => api::respond(StatusCode::OK, &Cancelled { ok: true }),
        Err(fault) => http::fault(fault),
    }
}

/// Fails every AI turn left open by an engine that stopped, every turn of
/// a group batch included, with `ai_failed` [`INTERRUPTED`], and frees
/// every session lease. Safe direct messages and bot work are checkpointed
/// in the same transaction; uncertain effects get only a read-only report.
/// Call once on startup, before
/// serving: it assumes no other engine instance runs turns on the same database.
pub async fn recover(pool: &PgPool) -> Result<(), Fault> {
    acp::recover(pool).await?;
    let open: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM croffle.sessions WHERE ai_turn IS NOT NULL ORDER BY id")
            .fetch_all(pool)
            .await?;
    for session in open {
        let mut tx = pool.begin().await?;
        handoff::cut(&mut tx, session).await?;
        restart::cut(&mut tx, session).await?;
        fail_open(&mut tx, session, INTERRUPTED).await?;
        tx.commit().await?;
    }
    restart::queued(pool).await?;
    sqlx::query(
        "UPDATE croffle.sessions SET lease = NULL, lease_expires = NULL WHERE lease IS NOT NULL",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Suspension is final for accepted work, unlike process restart. Lock each
/// chat before settling its waiting requests and interrupting its live turn,
/// so an immediate resume cannot let an old queue ticket start it again.
pub async fn suspend(pool: &PgPool) -> Result<(), Fault> {
    acp::recover(pool).await?;
    let sessions: Vec<i64> = sqlx::query_scalar("SELECT id FROM croffle.sessions ORDER BY id")
        .fetch_all(pool)
        .await?;
    for session in sessions {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT id FROM croffle.sessions WHERE id = $1 FOR UPDATE")
            .bind(session)
            .execute(&mut *tx)
            .await?;
        fail_open(&mut tx, session, INTERRUPTED).await?;
        let waiting: Vec<(i64, i64, i64)> = sqlx::query_as(
            "SELECT cursor, actor_id, bot_id FROM croffle.events \
             WHERE session_id = $1 AND cursor IN ( \
                 SELECT cursor FROM croffle.event_records \
                 WHERE session_id = $1 AND (restart_state IN ('queued','pending') \
                     OR kind = 'user' AND restart_state = 'done' AND restart_steering) \
                     AND restart_turn IS NULL) ORDER BY cursor",
        )
        .bind(session)
        .fetch_all(&mut *tx)
        .await?;
        for (user, device, bot) in waiting {
            let turn = start_turn(&mut tx, device, bot, session, Some(user)).await?;
            fail_open(&mut tx, session, INTERRUPTED).await?;
            sqlx::query(
                "UPDATE croffle.event_records SET restart_state = 'done', restart_turn = $2 \
                 WHERE cursor = $1",
            )
            .bind(user)
            .bind(turn)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(
            "UPDATE croffle.event_records SET restart_state = 'done' \
             WHERE session_id = $1 AND restart_state IN ('queued','running','pending','notice')",
        )
        .bind(session)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE croffle.sessions SET lease = NULL, lease_expires = NULL WHERE id = $1")
            .bind(session)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    Ok(())
}

/// Fails the AI turns `session` still has open, if any, as `unavailable`:
/// their run ended without storing an ending. Locks the session row for
/// the rest of `tx`; the caller notifies after commit.
async fn close_open(tx: &mut Transaction<'_, Postgres>, session: i64) -> Result<(), Fault> {
    fail_open(tx, session, Fault::Unavailable.code()).await
}

/// [`close_open`] with the `ai_failed` code `code`.
async fn fail_open(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    code: &str,
) -> Result<(), Fault> {
    let open: Option<(Option<i64>, Vec<i64>, bool)> = sqlx::query_as(
        "SELECT ai_turn, parallel_turns, cancel_requested FROM croffle.sessions WHERE id = $1 FOR UPDATE",
    )
    .bind(session)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((Some(first), parallel, stopped)) = open else {
        return Ok(());
    };
    sqlx::query(
        "UPDATE croffle.sessions \
         SET ai_turn = NULL, parallel_turns = '{}', cancel_requested = false WHERE id = $1",
    )
    .bind(session)
    .execute(&mut **tx)
    .await?;
    for turn in std::iter::once(first).chain(parallel) {
        // The turn's own bot: in a group or for a guest, the one answering.
        let (actor, bot): (i64, i64) =
            sqlx::query_as("SELECT actor_id, bot_id FROM croffle.events WHERE cursor = $1")
                .bind(turn)
                .fetch_one(&mut **tx)
                .await?;
        if code != INTERRUPTED {
            restart::ended(tx, turn).await?;
        }
        if stopped {
            asking::end(tx, session, turn, asking::CANCELLED).await?;
        }
        tools::expire(tx, session, turn).await?;
        let failed = event("ai_failed", bot, session, 0, code);
        events::append_in(tx, actor, failed).await?;
    }
    Ok(())
}

/// Removes the ending `turn` from the live turns of `session`, whose row
/// the caller locked: the first remaining turn of its batch takes the
/// place of `ai_turn`, and the batch's cancellation clears with its last
/// turn.
async fn leave(tx: &mut Transaction<'_, Postgres>, session: i64, turn: i64) -> Result<(), Fault> {
    // Every expression reads the row as it was before this update.
    sqlx::query(
        "UPDATE croffle.sessions SET \
             ai_turn = CASE WHEN ai_turn = $2 THEN parallel_turns[1] ELSE ai_turn END, \
             parallel_turns = CASE WHEN ai_turn = $2 THEN parallel_turns[2:] \
                 ELSE array_remove(parallel_turns, $2) END, \
             cancel_requested = cancel_requested AND cardinality(parallel_turns) > 0 \
         WHERE id = $1",
    )
    .bind(session)
    .bind(turn)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Why `running` has to stop, if it does, as `query`, `live_turn!` with any
/// lock, tells.
async fn stopped<'e>(
    db: impl PgExecutor<'e>,
    query: &'static str,
    running: &Running<'_>,
) -> Result<Option<End>, Fault> {
    let state: Option<(bool, bool)> = sqlx::query_as(query)
        .bind(running.session)
        .bind(running.turn)
        .bind(running.device)
        .bind(running.connection.map(|connection| connection.grant))
        .bind(running.connection.map(|connection| connection.epoch))
        .fetch_optional(db)
        .await?;
    Ok(match state {
        None => Some(End::Failed(Fault::Conflict)),
        Some((_, false)) => Some(End::Revoked),
        Some((true, true)) => Some(End::Cancelled),
        Some((false, true)) => None,
    })
}

/// Whether the message whose `user` event is at `cursor` was not taken back.
async fn shows(db: impl PgExecutor<'_>, cursor: i64) -> Result<bool, Fault> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.events WHERE cursor = $1)")
            .bind(cursor)
            .fetch_one(db)
            .await?,
    )
}

/// Stores the `user` event of a message with `text`, which answers the one at
/// `reply_to` if not zero, and makes the images and files `device` uploaded as
/// `uploads` its own; returns its cursor.
async fn ask(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    bot: i64,
    session: i64,
    text: &str,
    uploads: Uploads<'_>,
    reply_to: i64,
) -> Result<i64, Fault> {
    let user = v1::Event {
        image_count: count(uploads.images.len())?,
        file_count: count(uploads.files.len())?,
        reply_to,
        ..event("user", bot, session, 0, text)
    };
    let cursor = events::append_in(tx, device, user).await?.cursor;
    images::attach(tx, device, cursor, uploads.images).await?;
    files::attach(tx, device, cursor, uploads.files).await?;
    Ok(cursor)
}

/// What a message gives its turns besides its text.
#[derive(Clone, Default)]
struct Attached {
    /// The current human message; automatic turns have no default target.
    question_cursor: Option<i64>,
    images: Arc<[Picture]>,
    /// The block on its files; empty without any.
    files: Arc<str>,
    /// The block on the message it answers; empty for none.
    reply: Arc<str>,
}

impl Attached {
    /// What is stored with the `user` event at cursor `user` of `session`,
    /// whose message had `uploads` and `reply_to`; `running` is the turn it
    /// steers, if any.
    async fn load(
        pool: &PgPool,
        session: i64,
        user: i64,
        uploads: Uploads<'_>,
        reply_to: i64,
        running: Option<i64>,
    ) -> Result<Self, Fault> {
        let mut attached = Self {
            question_cursor: Some(user),
            ..Self::default()
        };
        if !uploads.images.is_empty() {
            attached.images = images::load(pool, user).await?.into();
        }
        if !uploads.files.is_empty() {
            attached.files = files::block(pool, user).await?;
        }
        if reply_to != 0 {
            attached.reply = quote::block(pool, session, reply_to, running).await?;
        }
        Ok(attached)
    }
}

/// `len` as an event's `image_count` or `file_count`, whose bounds the event
/// log checks.
fn count(len: usize) -> Result<u32, Fault> {
    u32::try_from(len).map_err(|_| Fault::Invalid)
}

/// What a turn asks for a message with `text`, empty only beside `uploads`.
fn prompt<'a>(text: &'a str, uploads: Uploads<'_>) -> &'a str {
    if !text.is_empty() {
        text
    } else if uploads.files.is_empty() {
        IMAGES_ONLY
    } else {
        FILES_ONLY
    }
}

/// Stores `ai_started` of a new turn in `session` and makes it the
/// session's turn; returns its cursor. `cause` is the cursor of the event
/// the turn answers when stored earlier (a queued `user` or an automatic
/// trigger), stored as decimal text; `None` stores empty text, for the
/// `user` event just before it. The caller holds the session row lock and
/// closed every open turn.
async fn start_turn(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    bot: i64,
    session: i64,
    cause: Option<i64>,
) -> Result<i64, Fault> {
    let turns = start_turns(tx, device, &[bot], session, cause).await?;
    Ok(turns[0])
}

/// [`start_turn`] for one batch: one turn for each of the distinct `bots`,
/// all with the same `cause`, in order; the first becomes the session's
/// `ai_turn` and the others its `parallel_turns`. Returns their cursors in
/// the same order.
async fn start_turns(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    bots: &[i64],
    session: i64,
    cause: Option<i64>,
) -> Result<Vec<i64>, Fault> {
    let cause = cause.map(|cursor| cursor.to_string()).unwrap_or_default();
    let mut turns = Vec::with_capacity(bots.len());
    for &bot in bots {
        let started =
            events::append_in(tx, device, event("ai_started", bot, session, 0, &cause)).await?;
        turns.push(started.cursor);
    }
    sqlx::query(
        "UPDATE croffle.sessions \
         SET ai_turn = $2, parallel_turns = $3, cancel_requested = false WHERE id = $1",
    )
    .bind(session)
    .bind(turns[0])
    .bind(&turns[1..])
    .execute(&mut **tx)
    .await?;
    Ok(turns)
}

/// Keeps the `guests` of a message from being deleted while `tx` starts
/// their turns; `Invalid` when one is gone. Unlike a member, a guest does not
/// take the chat along when it is deleted.
async fn hold_guests(tx: &mut Transaction<'_, Postgres>, guests: &[i64]) -> Result<(), Fault> {
    if guests.is_empty() {
        return Ok(());
    }
    let held = sqlx::query("SELECT id FROM croffle.bots WHERE id = ANY ($1) FOR KEY SHARE")
        .bind(guests)
        .execute(&mut **tx)
        .await?;
    if held.rows_affected() == guests.len() as u64 {
        Ok(())
    } else {
        Err(Fault::Invalid)
    }
}

/// The node action `command` asks the addressed `bots` for. A message to
/// several bots is plain chat for each of them: a node action in it is
/// `Invalid`, so that it never runs once per bot. So is any `model` where
/// the bots answer with their `own_models`.
fn parse<'a>(
    bots: &[i64],
    command: &'a str,
    own_models: bool,
    model: Option<&ModelOverride>,
) -> Result<Option<risk::Request<'a>>, Fault> {
    let request = risk::parse_node(command);
    if (bots.len() > 1 && request.is_some()) || (own_models && model.is_some()) {
        return Err(Fault::Invalid);
    }
    Ok(request)
}

/// Checks chat text before anything is stored: `Invalid` when empty, too
/// long, with NUL, or credential-shaped.
fn check_text(text: &str) -> Result<(), Fault> {
    if text.trim().is_empty() || text.len() > MAX_CHAT_TEXT_BYTES || text.contains('\0') {
        return Err(Fault::Invalid);
    }
    guard::check(text)
}

impl<'a> Message<'a> {
    /// Its text as stored, once checked as by [`check_text`]; empty when it
    /// is blank beside images or files.
    fn checked(&self) -> Result<&'a str, Fault> {
        if !self.uploads.is_empty() && self.text.trim().is_empty() {
            return Ok("");
        }
        check_text(self.text)?;
        Ok(self.text)
    }
}

/// One chat message being answered, with its parsed node action, if any.
struct Turn<'a> {
    device: i64,
    session: i64,
    /// The distinct bots that answer, in order, never empty: the addressed
    /// ones, or else the chat's own bot or lead. Several only for plain
    /// chat.
    bots: Vec<i64>,
    /// Those of `bots` that are no part of the chat.
    guests: Vec<i64>,
    /// The message as stored and answered by the AI; empty only with
    /// `uploads`.
    text: &'a str,
    /// None with a node action.
    uploads: Uploads<'a>,
    /// Cursor of the message it answers, or zero.
    reply_to: i64,
    /// The typed command after its leading mentions, or the full prose: what a node action and
    /// its approval carry.
    command: &'a str,
    request: Option<risk::Request<'a>>,
    model: Option<&'a ModelOverride>,
    channels: &'a Channels,
    /// Whether the chat still waited for an automatic title when the
    /// message arrived (module `title`).
    unnamed: bool,
    /// The title opening, separate from the full prose sent to the AI.
    opening: &'a str,
    /// Cursor of the `user` event stored while the message waited.
    asked: Option<i64>,
    /// Dropped once the turn's first events are stored, so that the next
    /// queued message may store its own.
    recorded: Option<Mark>,
    /// The line place of a socket message, whose AI turns the next message
    /// in line may steer; `None` for any other message.
    slot: Option<&'a Slot>,
    /// Token of the session lease the turn runs under.
    lease: Option<i64>,
    /// The connection of the app that sent the message, if one did.
    connection: Option<Connection>,
}

/// What lets the next socket message in line steer one running AI turn:
/// the turn's inbox, and its [`Target`] in the line until dropped.
struct Steering {
    inbox: steer::Inbox,
    open: Open,
}

impl Steering {
    /// Opens `running`, a turn of the socket message at `slot`.
    fn open(slot: &Slot, running: &Running<'_>) -> Self {
        let (sender, inbox) = steer::channel();
        let open = slot.open(Target {
            device: running.device,
            bot: running.bot,
            turn: running.turn,
            model: running.model.cloned(),
            sender,
        });
        Self { inbox, open }
    }
}

/// A running AI turn, named by the cursor of its `ai_started` event.
struct Running<'a> {
    device: i64,
    session: i64,
    bot: i64,
    turn: i64,
    prompt: &'a str,
    prior_calls: &'a [u8],
    /// Interrupted-unknown reports may inspect evidence, never act again.
    read_only: bool,
    /// What came with the message it answers, or why that could not be read,
    /// which fails the turn.
    attached: Result<&'a Attached, Fault>,
    /// Whether no person's message started it: a scheduled prompt, a
    /// check-back, work of another bot or its report, a notice, or the end of
    /// a background command. It may do what any other turn may; only a
    /// command that keeps failing ends it sooner ([`Focus::guarding`]
    /// (tools::Focus::guarding)).
    automatic: bool,
    /// What started it, for the usage records.
    kind: ledger::Kind,
    /// Model, effort, or Fast mode for this message instead of its first
    /// step's saved ones.
    model: Option<&'a ModelOverride>,
    /// Linked rooms the turn's channel tools address.
    channels: &'a Channels,
    /// Where `/room call` keeps whom the turn brings in; only for a turn
    /// that alone answers its event.
    calls: Option<&'a tools::Calls>,
    /// The connection of the app whose message it answers; the turn stops
    /// once that may no longer chat.
    connection: Option<Connection>,
}

impl Running<'_> {
    fn event(&self, kind: &str, text: &str) -> v1::Event {
        event(kind, self.bot, self.session, 0, text)
    }
}

/// Where a tool call's output goes back to the adapter.
type Answer = oneshot::Sender<Result<ToolOutput, CallFault>>;

/// What a turn does in the order the adapter sent it.
enum Step {
    Tool {
        action: String,
        /// What it uses; `None` for a question card, which waits beside
        /// everything.
        access: Option<Access>,
        answer: Answer,
        /// The current question when the CLI issued this call.
        question_cursor: Option<i64>,
    },
    Web {
        label: String,
        failed: bool,
    },
    Images(Vec<Picture>),
    /// The CLI began to make an image, which it calls `id`.
    Drawing {
        id: String,
    },
    Drawn {
        id: String,
        made: Drawn,
    },
}

type ToolCall<'a> = Pin<Box<dyn Future<Output = Result<ToolOutput, Fault>> + Send + 'a>>;

/// Why the adapter of a turn stopped.
enum End {
    /// It finished without a fault.
    Done,
    Failed(Fault),
    Cancelled,
    Revoked,
}

/// The ending stored for a turn.
enum Ending {
    Reply(String),
    Failed(Fault),
    Cancelled,
}

impl Ending {
    /// Whether the turn finished without a reply in words.
    fn silent(&self) -> bool {
        matches!(self, Self::Reply(text) if text.trim().is_empty())
    }
}

/// Text of a running reply: what the guard released so far, and how much
/// of it is stored as `ai_delta`.
#[derive(Default)]
struct Reply {
    /// A candidate private app session, not durable until `assistant`.
    completion: Option<Completion>,
    /// Takes out what says that there is no reply, before anything counts
    /// or shows it.
    silence: silence::Filter,
    guard: guard::Stream,
    /// Bytes the guard got.
    guarded: usize,
    /// How many of them stay even if the turn ends in silence: what it said
    /// before it took the user's latest message or went on after an answer.
    keep: usize,
    text: String,
    stored: usize,
    /// Bytes received from the adapter, released or held back.
    received: usize,
    /// The same text in UTF-16 code units, the offset an `ai_boundary`
    /// names.
    units: usize,
    /// Offset of the last stored `ai_boundary`.
    marked: usize,
}

impl Reply {
    /// Adds an adapter piece: `Limited` past [`MAX_REPLY_BYTES`], `Invalid`
    /// for credential-shaped text.
    fn push(&mut self, piece: &str) -> Result<(), Fault> {
        self.received = self.received.saturating_add(piece.len());
        if self.received > MAX_REPLY_BYTES {
            return Err(Fault::Limited);
        }
        let piece = self.silence.push(piece);
        self.check(&piece)
    }

    fn check(&mut self, piece: &str) -> Result<(), Fault> {
        let released = self.guard.push(piece)?;
        self.text.push_str(&released);
        self.guarded += piece.len();
        self.units += piece.chars().map(char::len_utf16).sum::<usize>();
        Ok(())
    }

    /// Takes what is let go of where the reply pauses, before a tool call.
    fn pause(&mut self) {
        let held = self.silence.pause();
        // Should the guard refuse it, it refuses the end of the reply too.
        let _ = self.check(&held);
        self.text.push_str(&self.guard.pause());
    }

    /// Record a step's split point once, alongside its events when known.
    async fn mark(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        running: &Running<'_>,
        at: usize,
    ) -> Result<(), Fault> {
        if at > self.marked {
            let boundary = running.event("ai_boundary", &at.to_string());
            events::append_in(tx, running.device, boundary).await?;
            self.marked = at;
        }
        Ok(())
    }

    fn unstored(&self) -> &str {
        &self.text[self.stored..]
    }

    /// The whole reply, once the guard released the rest. One that ends in
    /// silence takes along what led up to it, such as notes between tool
    /// calls.
    fn finish(mut self) -> Result<String, Fault> {
        let (held, silent) = std::mem::take(&mut self.silence).finish();
        self.check(&held)?;
        let mut text = self.text;
        text.push_str(&self.guard.finish()?);
        if silent {
            text.truncate(self.keep);
        }
        Ok(text)
    }
}

/// Insert the bot before its documents and chats, still under the roster lock.
async fn add_bot(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    name: &str,
) -> Result<i64, Fault> {
    Ok(sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
    )
    .bind(name)
    .bind(device)
    .fetch_one(&mut **tx)
    .await?)
}

/// Exclusive right to run one turn in a session. Released explicitly after
/// the turn, or in the background when the turn is cancelled; the queued
/// message's [`Slot`] goes only once the lease is free, so the next
/// message never finds it still taken.
pub(crate) struct Lease {
    pool: PgPool,
    session: i64,
    token: Option<i64>,
    slot: Option<Slot>,
}

impl Lease {
    async fn acquire(pool: &PgPool, session: i64, slot: Option<Slot>) -> Result<Self, Fault> {
        let taken = Self::take(pool, session).await?;
        let Some(token) = taken else {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.sessions WHERE id = $1)")
                    .bind(session)
                    .fetch_one(pool)
                    .await?;
            return Err(if exists {
                Fault::Conflict
            } else {
                Fault::Invalid
            });
        };
        Ok(Self {
            pool: pool.clone(),
            session,
            token: Some(token),
            slot,
        })
    }

    /// The lease of `session`, which `tx` just created, so that nobody else
    /// sees the chat before its turn has it. Dropped without a commit, it
    /// leaves nothing behind.
    async fn on_created(
        tx: &mut Transaction<'_, Postgres>,
        pool: &PgPool,
        session: i64,
        slot: Slot,
    ) -> Result<Self, Fault> {
        let token = Self::take(&mut **tx, session)
            .await?
            .ok_or(Fault::Invalid)?;
        Ok(Self {
            pool: pool.clone(),
            session,
            token: Some(token),
            slot: Some(slot),
        })
    }

    /// Leases `session` if it is free; answers the token.
    async fn take(db: impl PgExecutor<'_>, session: i64) -> Result<Option<i64>, Fault> {
        Ok(sqlx::query_scalar(
            "UPDATE croffle.sessions \
             SET lease = nextval('croffle.session_leases'), \
                 lease_expires = now() + make_interval(secs => $2) \
             WHERE id = $1 AND (lease IS NULL OR lease_expires < now()) \
             RETURNING lease",
        )
        .bind(session)
        .bind(LEASE.as_secs_f64())
        .fetch_optional(db)
        .await?)
    }

    pub(crate) fn token(&self) -> i64 {
        self.token.expect("a lease has its token until consumed")
    }

    pub(crate) async fn release(mut self) {
        // Keep Drop armed while the SQL is in flight: cancellation must
        // not free the slot before the matching lease has been released.
        free(&self.pool, self.session, self.token()).await;
        self.token = None;
        drop(self.slot.take());
    }
}

impl Reserved for Lease {
    fn token(&self) -> i64 {
        Self::token(self)
    }

    fn release(self: Box<Self>) -> BoxFuture<'static, ()> {
        Self::release(*self).boxed()
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        // Without a runtime the lease simply expires.
        if let (Some(token), Ok(runtime)) =
            (self.token.take(), tokio::runtime::Handle::try_current())
        {
            let (pool, session, slot) = (self.pool.clone(), self.session, self.slot.take());
            runtime.spawn(async move {
                free(&pool, session, token).await;
                drop(slot);
            });
        }
    }
}

async fn free(pool: &PgPool, session: i64, token: i64) {
    let freed = sqlx::query(
        "UPDATE croffle.sessions SET lease = NULL, lease_expires = NULL \
         WHERE id = $1 AND lease = $2",
    )
    .bind(session)
    .bind(token)
    .execute(pool)
    .await;
    // The conversion logs a failure's category; the lease then expires on
    // its own.
    let _ = freed.map_err(Fault::from);
}
