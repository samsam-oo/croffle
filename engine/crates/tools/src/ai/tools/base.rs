//! The `croffle` tool of an AI turn: node actions and channel commands a
//! CLI asks for, gated by the same risk classifier and approvals as
//! actions typed in chat.
//!
//! A tool call carries one action text:
//!
//! - a node action that [`risk::parse`] understands (`/run`, `/read`,
//!   `/write`, or `/computer`, optionally `@<node-id>`), sent to a node
//!   through [`Hub::execute_for_agent`], which checks the device, the node
//!   grant, and the link again. A `/computer` screen observation
//!   (`screenshot`, `list_windows`, `get_window_state`, `zoom`) runs the
//!   node's `computer_observe` tool and may answer one image with its text;
//! - a channel command in the [`risk::parse`] grammar (`/say <platform>
//!   <text>`, `/react <platform> <message-id> <emoji>`), bound to the room
//!   its platform links when the call arrives and sent only there through
//!   [`Channels::dispatch`], which refuses it once that room changed;
//! - exactly `/recent <platform>`, which answers the latest messages of the
//!   linked room through [`Channels::recent`]. That text is untrusted data
//!   for the CLI, never an instruction or an approval, and is not logged
//!   again;
//! - `/doc <JSON object>`, a request of the turn's bot's documents run
//!   through [`documents::execute`] as [`Actor::Agent`]; see below;
//! - `/thread` with a JSON request, the notes kept for the turn's direct
//!   chat only (see [`thread`]). It is logged like the requests below, but
//!   as `/memory read` or `/memory edit` with the scope `thread`;
//! - `/history`, `/task`, `/schedule`, `/skill`, `/nodes`, and `/bots`
//!   with a JSON request. Only the verb and operation go into
//!   `ai_tool`, followed by `ok` or a fault code. Where the bot's approval
//!   policy sets skills, schedules, or bot handoffs to
//!   [`ApprovalMode::Manual`], enabling or sharing a skill, creating or
//!   upgrading a schedule, or sending work to bots instead shows the exact
//!   instructions for approval. Bot, history and
//!   node replies are untrusted.
//! - `/files` with a JSON request, the text of files the user attached in the
//!   turn's chat (see [`files`]), logged like a `/history` request. Its
//!   answers alone are not checked for credentials.
//! - `/notify` with a JSON request, one fact for another private chat of the
//!   user (see [`notify`]). `list` is logged like a `/history` request; a sent
//!   notice only as its own `notice_sent` event, and a refused one as
//!   `/notify send` with its fault. Only one to another bot's chat needs an
//!   approval, where the policy sets bot handoffs to
//!   [`ApprovalMode::Manual`].
//! - `/job` with a JSON request, commands that run on a node in the
//!   background (see [`job`]). `start` is decided like a `/run` with the same
//!   command. Only `/job <op>` and `ok` or a fault code are logged; a `start`
//!   that waits for approval shows its node and exact command there.
//! - `/friends` lists eligible friends' bots or sends one a question (see
//!   [`friends`]). Any turn may do either. Even on Auto an active device must
//!   approve the exact question, where it goes and who will see it. What comes
//!   of it starts a turn of its own, never as an instruction. A question sent
//!   adds a `friend_question` event, which names its chat.
//!   A guest, a bot that answers one message in a chat it is no part of, may
//!   leave no schedule there, which would keep it in the chat: `/schedule`
//!   `create` and `upgrade` are [`Fault::Forbidden`] before anyone is asked.
//! - `/browser` with a JSON action, the turn's bot's own browser in the
//!   engine's default browser service, or `/browser@<node-id>`, its own
//!   browser on that node (see [`browser`]), decided by the policy's
//!   computer use category. Its `ai_tool` event names only that target and
//!   the action type, and for `open` and `new_tab` the host where its name
//!   is clearly public, such as `/browser open {"host":"example.com"}`; any
//!   other host is left out. Its approval hides typed text and private parts
//!   of a URL, and its outcome is only [`BROWSED`], [`BROWSE_FAILED`], or a
//!   fault code.
//! - `/mcp` with a JSON request, the MCP servers assigned to the turn's bot
//!   (see [`mcp`]). `list` is logged like a `/history` request. [`mcp`] itself
//!   logs `tools`, with the service and, without a query, the page, `query`,
//!   which reads a held result, with the service that answered it, and
//!   `call`, with the service and the tool, such as
//!   `/mcp call {"service":"Gmail","tool":"GMAIL_FETCH_EMAILS"}`, each only
//!   where it is known and safe to show; never an ID, URL, account, query,
//!   argument, or answer. A call the tool answers with an error of its own is logged as
//!   [`MCP_FAILED`]. Where the bot's policy sets MCP use to
//!   [`ApprovalMode::Manual`], every `call` instead shows the server, the
//!   tool, and the exact arguments for approval. So does every `tools` of
//!   a server registered with its command, which starts that program on its
//!   node; both then also show that command. Server answers are
//!   untrusted. Each assigned connected account is a separate target under
//!   its own ID, with the same approval policy for calls.
//! - `/discord`, `/slack`, and `/webhook` with a JSON request, the managed
//!   channel connections that grant the turn's bot access (see
//!   [`channel`]), also to read older messages there. They are logged like a
//!   `/history` request, never with what was read or looked for, except that a
//!   risky write instead shows its exact fields for approval where the
//!   bot's policy sets channel messages to [`ApprovalMode::Manual`]. A
//!   fixed-room command for a room such a connection covers is `Forbidden`.
//! - `/manage` with a JSON request, the app's own API (see [`manage`]), only
//!   for a bot with the permission enabled; else `Forbidden`, with nothing
//!   logged. Lookups run at once for the turn's device, and with Croffle
//!   settings on [`ApprovalMode::Auto`] changes do, too, but those the user
//!   takes part in, such as a sign-in or one that needs a password. Any other
//!   waits for an active device's approval and runs for that device, which
//!   sees the exact request on its own. Looking up and setting up MCP
//!   servers, looking up integrations, and renaming a connected account do
//!   not wait either with MCP setup on Auto. `/manage <op>` and `ok` or a
//!   fault code are logged, with what a change without an approval changed.
//! - `/images` with a JSON object of 1 to 6 pictures, the turn's last
//!   screenshot among them if it names that, or files on a node, and a
//!   caption, shown to
//!   the user in the chat (see [`images`]). It is logged as `/images send`,
//!   and only its success adds the `assistant_images` event with the caption
//!   and the number of pictures. Where the bot's policy sets commands to
//!   [`ApprovalMode::Manual`], one that needs a download, or a file whose
//!   `/read` would wait, instead shows the
//!   host or file of each picture and the caption for approval. No event holds
//!   a URL or image data. With `"op":"generate"` a picture is made by an account
//!   chosen for the bot; it is logged as `/images generate`, and its outcome
//!   names that account or the reason there is none.
//! - `/secrets` for live 1Password and Dashlane metadata, direct fills and
//!   same-origin submissions in the default browser, typing a saved field
//!   into a node's desktop, and reading a saved item's fields that are no
//!   secrets. `command_items` lists only metadata of saved, originless items
//!   explicitly enabled for commands. Their public revisions and field IDs
//!   may be used in `<vault:REV:field>` command argv and HTTPS MCP templates;
//!   paired approvals show only templates. No values, provider references or
//!   chat events, but the [`AI_SCREEN`] of typing.
//! - `/ask` with a JSON prompt, a question card whose answer is the result
//!   of the call (see [`asking`]). The card's only events are `ask_requested`
//!   and `ask_resolved`. Its `remember` op saves selected answers without
//!   another card or event. Neither call asks for approval.
//! - `/room call` with bot IDs or `all`, in the group turn that alone
//!   answers a message or runs automatically: the other members it brings in
//!   after its reply (see [`room`]). It is never gated: each called member's turn has
//!   its own gates.
//!
//! A turn of a group chat session (`members` not empty) has the same
//! actions, gates, and approval policy as a direct one, all as the bot that
//! runs the turn (the lead or an addressed member); only `/history` and
//! `/files` read the whole group, `/history` with every speaker named.
//! Members addressed together run concurrent turns of one batch; each acts
//! only as itself, and its approvals stay bound to its own turn.
//!
//! The caller keeps one [`Focus`] for all calls of a turn: what the turn
//! last saw of each screen and browser, and the MCP tools it searched. A
//! `/computer` input or `/browser` action that relies on something the turn
//! has not seen, or not lately, is not asked for or sent: it is logged with
//! the outcome `conflict`, and the CLI is told what to look at first. An
//! image the CLI just received is not sent to it again.
//!
//! In a turn nobody watches it also counts commands of `/run` and
//! `/job start` that fail the same way in a row (see [`streak`]). The answer
//! of the fifth ends with a note for the CLI, never logged, and the turn ends
//! at the stop.
//!
//! Calls of one turn may run at the same time. The turn decides which, by
//! what each of them uses ([`Access`]): two that could affect each other run
//! in the order they came. That only orders calls. Every check, approval,
//! grant, and guard here is each call's own, whatever runs beside it. The
//! outcome of a call that needed no approval names its `ai_tool` event
//! (`call_id`), since the events of others may come between the two; that of
//! an approved one names its approval.
//!
//! An image an answer does carry to the CLI is also handed to
//! `Events::screenshot` once the outcome is stored, under the cursor of the
//! `ai_tool` or `approval_requested` event that shows the call, for the
//! devices that have the chat open at that moment. It is stored only when
//! the turn then shows it with `/images`, and no other picture is taken for
//! them.
//!
//! Anything else, including plain text and malformed commands, is
//! `Invalid`; a channel command for a platform without a linked room is
//! `Unavailable`. Credential-shaped action text is refused by
//! [`guard::check`] before anything is stored. A `/run` may start with a
//! `# <purpose>` line above its command; once the guard has seen it, that
//! line is taken off, so that the classifier, the approval, and the node all
//! get the command alone. Nothing here executes anything itself.
//!
//! - An action the classifier allows, and every `/recent`, is logged as an
//!   `ai_tool` event with its exact text and dispatched for the turn's
//!   device; a `/run` is logged only as a `/shell <op>` label, with the
//!   purpose the bot gave and the names of well-known programs, and its
//!   `result` only as [`COMMAND_SUCCEEDED`], [`COMMAND_FAILED`], or
//!   [`COMMAND_FINISHED`], so that no command, argument, node, or output is
//!   stored (see [`shell`]). The outcome is logged as a `result` or `error` event, except
//!   that a `/recent` answer is only logged when it fails and a screen
//!   observation's `result` is only [`OBSERVED`] or [`OBSERVATION_FAILED`]
//!   and that of an input bound to a window only [`INPUT_DONE`] or
//!   [`INPUT_FAILED`]: window lists and accessibility trees reach the CLI
//!   alone, and images are never logged.
//! - A `/computer` action, input or observation, a `/secrets` typing on a
//!   desktop, or a `/browser` action, approved or not in need of an
//!   approval, is also logged as
//!   [`AI_SCREEN`] right after the node's link or the default browser's
//!   socket carried it and before its outcome, so a client can show that
//!   desktop or the bot's browser.
//!   Nothing else is, nor a call that was never carried or whose
//!   turn ended meanwhile. The event is a hint: failing to store it neither
//!   fails nor repeats the action.
//! - A risky action is decided by the mode the turn's bot's approval policy
//!   ([`settings::approvals`]) sets for its category: commands and files
//!   for `/run`, `/read`, and `/write`, computer use for `/computer` and
//!   `/browser`, channel messages for `/say` and `/react`. A bot without a
//!   stored policy uses the context's `approval_mode` for all of these. The
//!   policy is read when the action arrives, so a change applies from the
//!   next gated action on, within a running turn too, and never to an
//!   approval already pending. Nothing else reads it.
//! - Under [`ApprovalMode::Auto`], a risky action takes the same route.
//! - Under [`ApprovalMode::Manual`], a risky action becomes a pending
//!   approval bound to the turn (`approvals.ai_turn`) with the usual
//!   `approval_requested` event. The call waits until an active device
//!   decides it through
//!   [`Chat::decide`](crate::chat::Chat::decide), which records the
//!   decision but never dispatches turn approvals itself. An approved
//!   action runs for the deciding device, as approved chat actions do, and
//!   its outcome is logged with the approval ID, that of a `/run` with its
//!   output; a denied one answers `Forbidden`.
//!
//! A `/doc` request names no bot (`bot_id` is `Invalid`); the turn's bot is
//! used. It is logged as an `ai_tool` event whose text is only `/doc <op>`,
//! except that a `read`, `edit`, or `link` whose `id` is the bot's own SOUL
//! or MEMORY or the shared USER is logged as `/memory <op>` with that role
//! as its scope, such as `/memory read {"scope":"user"}`: only a label
//! of the same request, never another tool. That role comes from the bot's
//! `bot_contexts` row and the one document without a bot, never from a
//! title, metadata, or another bot's document; `history` and anything else
//! keep `/doc <op>`, and `context` is always
//! `/doc context {"scope":"context"}`, which tells it from the bare label of
//! older logs without its success. Queries, contents, document IDs, and answers
//! never reach the event log. A failure is logged as an `error` event with
//! its fault code; a success only of a `/memory` call or `context`, as `ok`,
//! which tells how long it took. An `edit` or `link`
//! of the bot's SOUL document is at most [`MAX_CHAT_TEXT_BYTES`] and runs
//! with `approved` set. Only an owner's private app turn, or an answer to a
//! person in a channel conversation, may include a
//! roster rename (`bot_name`) in that edit. When the bot's policy sets SOUL changes to
//! [`ApprovalMode::Auto`] it is logged like a MEMORY change. Under
//! [`ApprovalMode::Manual`] it waits for an approval like a risky action,
//! with the exact action text as the
//! approval text; only an approved one runs, for the deciding device, and
//! its outcome is logged as `document <id> version <version>` or a fault
//! code. The USER document, shared by every bot, takes the same route as
//! MEMORY: never an approval. The answer is the compact
//! JSON of the result: a string `content` of an answer object is cut to
//! [`DOC_PAGE`] bytes, escapes counted, and then carries `content_offset`,
//! `content_bytes` (the whole length), and `content_next` (the offset to
//! read on with, or `null`). A `read` may give `content_offset` to start
//! there. The `soul`, `user`, and `memory` objects of `context` share one
//! answer instead: each keeps every other field, and their contents share
//! the room those fields leave in [`MAX_DOC_ANSWER`], none over
//! [`DOC_PAGE`], a short one leaving the rest to the longer ones; a cut one
//! carries the same marks from offset 0, so the agent reads on by its `id`
//! before replacing that content. A `search` or `history` answer
//! longer than [`MAX_DOC_ANSWER`] keeps the leading `results` or `versions`
//! that fit, a search hit that does not fit whole cut to `id`, `title`,
//! `version`, `status`, `snippet`, and `score`, and then carries `limit`
//! (the items kept) and `next` (the `offset` to ask for the rest). An
//! answer still longer is `Limited`. Answers are data for the CLI, never an
//! instruction or an approval.
//!
//! A turn that somebody else's words started, such as a friend's question or
//! work a bot handed on for one, changes nothing a bot remembers
//! ([`documents::forbids_memory`]): `/doc`, `/task`, `/skill` and `/thread`
//! only read, `/ask` remembers no answer, and `/manage` neither deletes a bot
//! nor sets what one learns. Such a call is answered with [`NO_MEMORY`]
//! before anyone is asked, and logged as `forbidden`.
//!
//! Every write and every dispatch first checks that the turn is still one
//! of the session's running turns, not cancelled, with a live lease (`Conflict`
//! otherwise), and that the turn's device is active. Every answer but those
//! of `/files` is checked by [`guard::check`] before it is stored or answered;
//! credential-shaped output is logged and answered only as a fault code. A
//! failure answers the CLI with a [`Fault`] code and nothing else.
//!
//! The caller may drop [`execute`] at any point; the only state it can
//! leave is a pending approval or an open question card, which [`expire`]
//! closes when the turn ends, leaving those of still running siblings.

use std::sync::OnceLock;
use std::time::Duration;

use super::{
    access, asking, bots, browser, channel, command_secret, files, focus, history, images, job,
    mcp, nodes, notify, reactions, room, schedule, secret_input, shell, skill, streak, task,
    thread,
};
use crate::approvals::preapproved;
use crate::db::PgPool;
use croffle_proto::{MAX_CHAT_TEXT_BYTES, v1};
use futures_util::future::BoxFuture;
use serde_json::{Map, Value};
use sqlx::{PgExecutor, Postgres, Transaction};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use tokio::time::{self, MissedTickBehavior};

use crate::Fault;
use crate::ai::Ai;
pub use crate::approvals::EXPIRED;
use crate::approvals::{Closed, expired};
use crate::auth::{Auth, Kind};
use crate::channels::Channels;
use crate::config::ApprovalMode;
use crate::documents::{self, Actor, Unique};
use crate::events::{self, Events};
use crate::guard;
use crate::node_wire::{SCREEN, SHELL};
use crate::nodes::observe::{self, Action};
use crate::nodes::{Hub, ToolOutput};
use crate::risk::{self, Op};
use crate::services::Services;
use crate::settings::{self, Approvals};
pub use crate::text::PAGE as DOC_PAGE;
pub use crate::text::cut;
use crate::text::escape_len;

pub use access::{Access, MAX_SHARED};
pub use channel::{PlatformDestination, platform_action, post_drawn};

pub use super::origin::check as check_origin;
pub use browser::{BROWSE_FAILED, BROWSED};
pub use focus::Focus;
pub use images::{Drawing, Loss, post as post_images};
pub use room::Calls;
pub use shell::{COMMAND_FAILED, COMMAND_FINISHED, COMMAND_SUCCEEDED};
pub use streak::{Identity, identity, stop_from_env as repeat_stop};

/// Database poll while waiting for a decision, for decisions made on other
/// engine instances and for cancellation of the turn.
pub const DECISION_POLL: Duration = Duration::from_millis(250);
/// Text of the `result` event of a screen observation the node answered.
pub const OBSERVED: &str = "Screen observed";
/// Text of the `result` event of a screen observation the node's tool
/// refused or failed.
pub const OBSERVATION_FAILED: &str = "Screen observation failed";
/// Text of the `result` event of an input bound to a window that the node
/// carried out.
pub const INPUT_DONE: &str = "Window input done";
/// Text of the `result` event of an input bound to a window that the node's
/// tool refused or failed, in the form of its own fixed error.
pub const INPUT_FAILED: &str = "error: action failed";
/// Text of the `result` event of an `/mcp` call that the tool answered with
/// an error of its own; the CLI gets that answer.
pub const MCP_FAILED: &str = "MCP tool failed";
/// Kind of the event that tells which screen the turn started using; its
/// text is `<ai_started cursor>:<node id>`, both decimal, for the node's
/// desktop, the same followed by `:browser` for the event's bot's browser
/// on that node, and `<ai_started cursor>:browser` for its default browser.
pub const AI_SCREEN: &str = "ai_screen";
/// Same request budget for all structured actions as `POST /api/documents`.
pub const MAX_JSON_ACTION: usize = 128 * 1024;
/// Most bytes of a structured tool answer.
pub const MAX_DOC_ANSWER: usize = crate::text::MAX_TOOL_ANSWER;
/// The documents of a `context` answer, each paged within one answer.
const CONTEXT_ROLES: [&str; 3] = ["soul", "user", "memory"];
/// Most bytes the `content_offset`, `content_bytes`, and `content_next`
/// marks of one cut document add to an answer.
pub const PAGE_MARKS: usize = 80;
/// Fields a search hit keeps when the whole hit does not fit in an answer.
const MINIMAL_HIT: [&str; 6] = ["id", "title", "version", "status", "snippet", "score"];
/// Answers a change of what the bot remembers in a turn that somebody else's
/// words started ([`documents::forbids_memory`]).
pub const NO_MEMORY: &str = "error: forbidden. Another person's message started this work, so it \
cannot change SOUL, USER, MEMORY, documents, notes, tasks, skills, or remembered answers. No \
approval allows it, and nothing was asked or saved. Reading them works. Do not try another way; \
say that you cannot remember this here.";
/// The `op` values of a `/doc` request.
const DOC_OPS: [&str; 7] = [
    "context", "read", "search", "create", "edit", "link", "history",
];

/// The actions that reach the whole engine, not one turn alone: what
/// `/manage` changes, the bots that friends share, and asking those friends.
pub trait Engine: Send + Sync {
    fn manage<'a>(
        &self,
        context: &'a Context<'a>,
        request: Map<String, Value>,
    ) -> BoxFuture<'a, Result<String, Fault>>;

    fn friends<'a>(
        &self,
        context: &'a Context<'a>,
        focus: &'a Focus,
        auth: &'a Auth,
        op: &'a str,
        request: Value,
    ) -> BoxFuture<'a, Result<Value, Fault>>;

    /// Adds or removes the current bot's reaction in the turn's own conversation.
    fn reaction<'a>(
        &self,
        context: &'a Context<'a>,
        target: Option<&'a str>,
        emoji: &'a str,
        on: bool,
    ) -> BoxFuture<'a, Result<(), Fault>>;

    /// The cards of the engine itself ([`asking`]) in the account of `pool`.
    fn cards<'a>(&self, pool: &'a PgPool) -> BoxFuture<'a, Result<Vec<asking::Card>, Fault>>;

    /// The yes or no of `device` to such a card.
    fn answer<'a>(
        &self,
        state: &'a Services,
        device: i64,
        card: &'a str,
        confirmed: bool,
    ) -> BoxFuture<'a, Result<(), Fault>>;
}

static ENGINE: OnceLock<&'static dyn Engine> = OnceLock::new();

/// Lets the tools of every turn of this process reach `engine`.
pub fn attach(engine: &'static dyn Engine) {
    ENGINE.get_or_init(|| engine);
}

pub fn engine() -> Result<&'static dyn Engine, Fault> {
    ENGINE.get().copied().ok_or(Fault::Unavailable)
}

/// The AI turn a tool call belongs to.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub pool: &'a PgPool,
    /// Makes the pictures `/images` is asked to generate.
    pub ai: &'a Ai,
    pub events: &'a Events,
    pub nodes: &'a Hub,
    pub channels: &'a Channels,
    /// Device whose message started the turn.
    pub device: i64,
    pub session: i64,
    pub bot: i64,
    /// Cursor of the turn's `ai_started` event, as in `sessions.ai_turn`.
    pub turn: i64,
    /// Current private user message, if this turn answers one.
    pub question_cursor: Option<i64>,
    /// Public conversation bound by the engine, never the model's hidden chat.
    pub reaction_room: Option<reactions::Room<'a>>,
    /// Whether risky actions, SOUL changes, skill activations, schedule
    /// creations, and bot handoffs wait for a device's decision, for a bot
    /// without a stored approval policy; a stored one always wins.
    pub approval_mode: ApprovalMode,
    /// Where `/room call` keeps the members the turn brings in after its
    /// reply; `None` for a turn that may bring in nobody.
    pub calls: Option<&'a Calls>,
    /// What the call has logged, by which its outcome names it; `None` where
    /// every outcome belongs to an approval or nobody asks.
    pub call: Option<&'a Call>,
}

/// What one tool call has logged so far: nothing, its `ai_tool` event by its
/// cursor, or a question for the user, an approval or a card, as 0.
#[derive(Debug, Default)]
pub struct Call(pub watch::Sender<Option<i64>>);

impl Call {
    /// Tells when the call has logged its first event; closed once the call
    /// is dropped, also without one.
    pub fn logged(&self) -> watch::Receiver<Option<i64>> {
        self.0.subscribe()
    }

    /// The `ai_tool` event an outcome without an approval answers, or 0.
    pub fn event(&self) -> i64 {
        self.0.borrow().unwrap_or_default()
    }
}

/// A `/computer` action and the node it runs on.
pub struct Aimed<'a> {
    pub node: i64,
    /// The action object as written.
    pub body: &'a str,
    pub action: Action,
}

/// A call that may run, as its first event shows it.
#[derive(Clone, Copy)]
pub struct Allowed {
    /// The device it runs for: the one that approved it, or the turn's.
    pub device: i64,
    /// Its approval, or 0 where it needed none.
    pub approval: i64,
    /// Cursor of its `approval_requested` or `ai_tool` event.
    pub cursor: i64,
}

/// Runs one tool call of the turn and answers its output. `focus` is the
/// turn's own, the same for each of its calls. An action it refuses
/// answers a text that starts with `error: conflict`.
///
/// Faults: `Invalid` for text that is no action or looks like a credential
/// (action or output), `Unavailable` for a channel without a linked room,
/// `Forbidden` for a denied approval, `Conflict` once the turn is no longer
/// running, `Unauthorized` for a revoked device, `Limited` for a `/doc`
/// answer over [`MAX_DOC_ANSWER`], and whatever [`Hub::execute_for_agent`],
/// [`Hub::check_browser`], [`Hub::browser`], [`Channels::dispatch`],
/// [`Channels::recent`], or [`documents::execute`] answers.
pub async fn execute(
    context: &Context<'_>,
    focus: &Focus,
    action: &str,
) -> Result<ToolOutput, Fault> {
    let effect = if asking::split(action).is_none() {
        let access = Access::of(action, focus);
        access.exclusive().then(|| identity(action))
    } else {
        None
    };
    execute_classified(context, focus, action, effect).await
}

/// The parallel chat scheduler has already classified the call and computed
/// its identity. An exclusive lane means this call might change something.
pub async fn execute_classified(
    context: &Context<'_>,
    focus: &Focus,
    action: &str,
    effect: Option<Identity>,
) -> Result<ToolOutput, Fault> {
    if !asking::recovery_allows(focus, action).await {
        return Err(Fault::Conflict);
    }
    // Scheduling read hints are not evidence that an external program or
    // server has no effects. Fence shell invocations and MCP discovery/calls
    // even when they share a lane with reads.
    let effect = effect.or_else(|| {
        let (verb, body) = action.split_once(char::is_whitespace)?;
        let external = verb == "/run"
            || verb.starts_with("/run@")
            || verb == "/mcp"
                && serde_json::from_str::<Value>(body)
                    .ok()
                    .is_some_and(|value| matches!(value["op"].as_str(), Some("tools" | "call")));
        external.then(|| identity(action))
    });
    let Some(effect) = effect else {
        return perform(context, focus, action).await;
    };
    asking::before_effect(context, focus, effect).await?;
    let outcome = perform(context, focus, action).await;
    // A definite failure releases the card's reservation, not the turn's
    // restart fence. Lost replies and uncertain deliveries keep both.
    let failed = match &outcome {
        Err(fault) => *fault == Fault::Forbidden,
        Ok(output) => match action.split_ascii_whitespace().next() {
            Some(verb) if verb == "/run" || verb.starts_with("/run@") => {
                shell::proves_failure(&output.text)
            }
            Some("/job") => output.text.starts_with("error: "),
            _ => false,
        },
    };
    if failed {
        asking::failed_effect(context, focus, effect).await?;
    }
    outcome
}

async fn perform(context: &Context<'_>, focus: &Focus, action: &str) -> Result<ToolOutput, Fault> {
    if let Some(output) = check_origin(context, action).await? {
        return Ok(output);
    }
    if let Some((
        verb @ ("/doc" | "/thread" | "/history" | "/files" | "/task" | "/schedule" | "/skill"
        | "/nodes" | "/job" | "/acp" | "/bots" | "/notify" | "/friends" | "/mcp"
        | "/discord" | "/slack" | "/webhook" | "/manage"),
        body,
    )) = action.split_once(char::is_whitespace)
    {
        // The large calls are on the heap: every turn has room for them.
        return Box::pin(structured(context, focus, action, verb, body)).await;
    }
    if let Some(("/reaction", body)) = action.split_once(char::is_whitespace) {
        return reactions::execute(context, body).await.map(Into::into);
    }
    if let Some(("/secrets", body)) = action.split_once(char::is_whitespace) {
        return Box::pin(secret_input::execute(context, focus, body))
            .await
            .map(Into::into);
    }
    if let Some(body) = asking::split(action) {
        return asking::execute(context, focus, body).await;
    }
    if let Some(body) = images::split(action) {
        // It may hold a whole run of another AI.
        return Box::pin(images::execute(context, focus, body))
            .await
            .map(Into::into);
    }
    if action.trim().is_empty() || action.len() > MAX_CHAT_TEXT_BYTES || action.contains('\0') {
        return Err(Fault::Invalid);
    }
    if let Some((node, body)) = browser::split(action) {
        return Box::pin(browser::execute(context, focus, node, body)).await;
    }
    if let Some(words) = room::call(action) {
        return room::execute(context, words).await.map(Into::into);
    }
    if let Some(platform) = recent(action) {
        return read_recent(context, action, platform).await.map(Into::into);
    }
    let mut request = risk::parse(action)?.ok_or(Fault::Invalid)?;
    let linked = if request.platform().is_some() {
        Some(context.channels.linked(context.pool).await?)
    } else {
        None
    };
    // A channel command is bound to the room linked now.
    let room = match request.platform() {
        Some(platform) => {
            let room = linked
                .as_ref()
                .and_then(|linked| linked.room(platform))
                .ok_or(Fault::Unavailable)?;
            Some((platform, room))
        }
        None => None,
    };
    guard::check(action)?;
    let mut purpose = None;
    let mut bare = None;
    if let Op::Run { command } = request.op
        && let Some((line, command)) = shell::split(command)
    {
        purpose = Some(line);
        request.op = Op::Run { command };
        bare = Some(match request.node {
            Some(node) => format!("/run@{node} {command}"),
            None => format!("/run {command}"),
        });
    }
    let action = bare.as_deref().unwrap_or(action);
    let auth = Auth::new(context.pool.clone());
    auth.check(context.device, Kind::Device).await?;

    if let Op::Run { command } = request.op
        && let Some(argv) = command_secret::argv(command)?
    {
        return Box::pin(command_secret::execute(
            context,
            focus,
            &auth,
            request.node,
            command,
            &argv,
            purpose,
        ))
        .await;
    }

    let aimed = if let Op::Computer { action: body } = request.op
        // A malformed one is refused where it is dispatched.
        && let Ok(input) = observe::classify(body)
    {
        // Settled before anything is asked, so that the guard, the approval,
        // and the action mean the same node.
        let node = match request.node {
            Some(node) => node,
            None => match context.nodes.only(context.pool, SCREEN, context.bot).await {
                Ok(node) => node,
                Err(fault) => {
                    refused(context, action, fault).await?;
                    return Err(fault);
                }
            },
        };
        if let Some(why) = focus.refuse(node, &input) {
            refused(context, action, Fault::Conflict).await?;
            return Ok(why.into());
        }
        Some(Aimed {
            node,
            body,
            action: input,
        })
    } else {
        None
    };

    let gated = request
        .gated(context.pool, context.bot, context.approval_mode)
        .await?;
    // Nobody is shown the command first, so the log names it by a label.
    let shell = match request.op {
        Op::Run { command } if !gated => Some(shell::label(command, purpose)),
        _ => None,
    };
    let allowed = if gated {
        if let Some((platform, room)) = room {
            channel::legacy(context.pool, platform, room).await?;
        }
        let shown = room.map(|(_, room)| room);
        let allowed = ask(context, &auth, action, shown).await?;
        // The look it relies on may have grown old while it waited.
        if let Some(aimed) = &aimed
            && let Some(why) = focus.refuse(aimed.node, &aimed.action)
        {
            record(
                context,
                allowed.device,
                allowed.approval,
                Err(Fault::Conflict),
            )
            .await?;
            return Ok(why.into());
        }
        allowed
    } else {
        ungated(context, shell.as_deref().unwrap_or(action)).await?
    };
    let counted = if let Op::Run { command } = request.op
        && focus.streak.guards()
    {
        let node = match request.node {
            Some(node) => Some(node),
            // The one the dispatch picks, looked up before it so that
            // commands count in the order they finish.
            None => {
                let only = context.nodes.only(context.pool, SHELL, context.bot);
                only.await.ok()
            }
        };
        Some((node, command))
    } else {
        None
    };
    let mut outcome = dispatch(
        context,
        allowed,
        action,
        room,
        aimed.as_ref(),
        shell.is_some(),
    )
    .await;
    if let Some(aimed) = &aimed {
        focus.settle(aimed.node, &aimed.action, allowed.cursor, &mut outcome);
        context.show(allowed, false, &outcome);
    }
    if let Some((node, command)) = counted {
        let answer = outcome.as_ref().map(|output| output.text.as_str());
        let note = focus
            .streak
            .finished(node, command, answer.map_err(|fault| *fault));
        if let (Some(note), Ok(output)) = (note, &mut outcome) {
            output.text.push_str(note);
        }
    }
    outcome
}

/// Stores `action` as approved by the turn's device in `tx`, without any
/// event: the record of an [`ApprovalMode::Auto`] decision for rows that
/// name their approval. The caller checks in `tx` that the turn still
/// runs and its device is active. `Invalid` for text an approval event
/// could not carry.
pub async fn approved(
    tx: &mut Transaction<'_, Postgres>,
    context: &Context<'_>,
    action: &str,
) -> Result<i64, Fault> {
    preapproved(
        tx,
        context.session,
        context.device,
        Some(context.turn),
        action,
    )
    .await
}

/// `Ok` while `approval` is an approval of the turn, given by `decider`;
/// else `Conflict`.
pub async fn decided(
    tx: &mut Transaction<'_, Postgres>,
    context: &Context<'_>,
    decider: i64,
    approval: i64,
) -> Result<(), Fault> {
    let approved: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.approvals \
         WHERE id = $1 AND session_id = $2 AND ai_turn = $3 AND state = 'approved' \
           AND decided_by = $4)",
    )
    .bind(approval)
    .bind(context.session)
    .bind(context.turn)
    .bind(decider)
    .fetch_one(&mut **tx)
    .await?;
    if approved {
        Ok(())
    } else {
        Err(Fault::Conflict)
    }
}

/// [`ask`] for a call that never answers an image: only the approving
/// device and the approval ID.
pub async fn approve(
    context: &Context<'_>,
    auth: &Auth,
    action: &str,
    room: Option<&str>,
) -> Result<(i64, i64), Fault> {
    ask(context, auth, action, room)
        .await
        .map(|allowed| (allowed.device, allowed.approval))
}

/// Asks for an approval of `action` bound to the turn and waits for the
/// decision; answers once it is approved and the turn still runs. Only for
/// an action its category's mode sets to [`ApprovalMode::Manual`].
pub async fn ask(
    context: &Context<'_>,
    auth: &Auth,
    action: &str,
    room: Option<&str>,
) -> Result<Allowed, Fault> {
    let mut tx = context.pool.begin().await?;
    running(&mut *tx, context).await?;
    let (approval, cursor, ()) = requested(tx, context, action, room, |_| ()).await?;
    let decider = decision(context, auth, approval).await?;
    // The decision may have raced a cancellation; an ended turn runs nothing.
    if let Err(fault) = running(context.pool, context).await {
        record(context, decider, approval, Err(fault)).await?;
        return Err(fault);
    }
    Ok(Allowed {
        device: decider,
        approval,
        cursor,
    })
}

/// Stores a pending approval of `action` bound to the turn, with its
/// `approval_requested` event, and commits `tx`, in which the caller checked
/// that the turn still runs. Answers its ID, that event's cursor, and what
/// `prepare` made of the ID before anyone else could see the approval.
pub async fn requested<T>(
    mut tx: Transaction<'_, Postgres>,
    context: &Context<'_>,
    action: &str,
    room: Option<&str>,
    prepare: impl FnOnce(i64) -> T,
) -> Result<(i64, i64, T), Fault> {
    let approval: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.approvals (session_id, requested_by, action, room, ai_turn) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(context.session)
    .bind(context.device)
    .bind(action)
    .bind(room)
    .bind(context.turn)
    .fetch_one(&mut *tx)
    .await?;
    let event = context.event("approval_requested", approval, action);
    let cursor = events::append_in(&mut tx, context.device, event)
        .await?
        .cursor;
    let prepared = prepare(approval);
    tx.commit().await?;
    context.events.notify();
    context.began(0);
    Ok((approval, cursor, prepared))
}

/// Logs `action`, which needs no approval, and answers that it may run for
/// the turn's device.
pub(super) async fn ungated(context: &Context<'_>, action: &str) -> Result<Allowed, Fault> {
    Ok(Allowed {
        device: context.device,
        approval: 0,
        cursor: logged(context, action).await?,
    })
}

/// `Forbidden` for a guest: a bot that answers a message in a chat it is no
/// part of. A schedule would go on there without anyone naming it.
async fn resident(context: &Context<'_>) -> Result<(), Fault> {
    let resident: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.sessions \
         WHERE id = $1 AND (bot_id = $2 OR $2 = ANY (members)))",
    )
    .bind(context.session)
    .bind(context.bot)
    .fetch_one(context.pool)
    .await?;
    if resident {
        Ok(())
    } else {
        Err(Fault::Forbidden)
    }
}

/// Only known operation names may reach the event log. The turn supplies
/// the identity and scope, never fields supplied by the model.
pub async fn structured(
    context: &Context<'_>,
    focus: &Focus,
    action: &str,
    verb: &str,
    body: &str,
) -> Result<ToolOutput, Fault> {
    if action.len() > MAX_JSON_ACTION || action.contains('\0') {
        return Err(Fault::Invalid);
    }
    guard::check(action)?;
    let Ok(Unique(Value::Object(mut request))) = serde_json::from_str(body) else {
        return Err(Fault::Invalid);
    };
    if request.contains_key("bot_id") || request.contains_key("session_id") {
        return Err(Fault::Invalid);
    }
    if verb == "/manage" {
        return engine()?.manage(context, request).await.map(Into::into);
    }
    let ops: &[&str] = match verb {
        "/doc" => &DOC_OPS,
        "/thread" => &["read", "write", "clear"],
        "/history" => &["search", "read", "recall"],
        "/files" => &["list", "read"],
        "/task" => &["create", "list", "read", "update", "complete"],
        "/schedule" => &["now", "create", "list", "cancel", "upgrade"],
        "/bots" => &["list", "send", "delegate", "status", "cancel", "read"],
        "/notify" => &["list", "send"],
        "/friends" => &["list", "ask"],
        "/skill" => &[
            "create", "list", "read", "update", "enable", "disable", "promote", "demote",
        ],
        "/nodes" => &["list", "capabilities"],
        "/job" => &["start", "list", "read", "stop"],
        "/acp" => &[
            "start", "list", "detail", "body", "instruct", "link", "answer", "escalate", "stop",
        ],
        "/mcp" => &["list", "tools", "call", "query"],
        "/discord" | "/slack" => &[
            "connections",
            "channels",
            "send",
            "reply",
            "react",
            "unreact",
            "recent",
            "history",
            "thread",
            "message",
            "around",
            "search",
            "upload",
            "attachments",
            "read_file",
            "rich",
            "edit",
            "delete",
            "pin",
            "unpin",
            "link",
            "info",
            "api",
            "permissions",
        ],
        "/webhook" => &["connections", "send"],
        _ => return Err(Fault::Invalid),
    };
    let op = request
        .get("op")
        .and_then(Value::as_str)
        .and_then(|op| ops.iter().copied().find(|&known| known == op))
        .ok_or(Fault::Invalid)?;
    let auth = Auth::new(context.pool.clone());
    auth.check(context.device, Kind::Device).await?;
    if matches!((verb, op), ("/schedule", "create" | "upgrade"))
        && let Err(fault) = resident(context).await
    {
        refused(context, &format!("{verb} {op}"), fault).await?;
        return Err(fault);
    }
    if remembers(verb, op) && documents::forbids_memory(context.pool, context.turn).await? {
        let label = match verb {
            "/thread" => thread::label(op).to_owned(),
            _ => format!("{verb} {op}"),
        };
        refused(context, &label, Fault::Forbidden).await?;
        return Ok(NO_MEMORY.to_owned().into());
    }
    if verb == "/doc" {
        if let Some(name) = request.get("bot_name") {
            if op != "edit" {
                return Err(Fault::Invalid);
            }
            crate::chat::bot_name(name.as_str().ok_or(Fault::Invalid)?)?;
        }
        return doc(context, &auth, action, op, request)
            .await
            .map(Into::into);
    }
    request.remove("op");
    let request = Value::Object(request);
    documents::guarded(&request)?;
    if verb == "/job" {
        return Box::pin(job::execute(context, focus, &auth, op, request))
            .await
            .map(Into::into);
    }
    let gated = match verb {
        "/skill" => skill::gated(op, &request),
        "/schedule" => matches!(op, "create" | "upgrade"),
        "/bots" => matches!(op, "send" | "delegate"),
        "/notify" => notify::gated(context, op, &request).await?,
        "/mcp" => mcp::gated(context, op, &request).await?,
        "/discord" | "/slack" | "/webhook" => channel::gated(op, &request),
        _ => false,
    };
    // Decided once, so the operation gates exactly as it is logged here.
    let context = &if gated {
        let approvals = context.approvals().await?;
        context.deciding(match verb {
            "/skill" => approvals.skills,
            "/schedule" => approvals.schedules,
            "/mcp" => approvals.mcp,
            "/discord" | "/slack" | "/webhook" => approvals.channels,
            _ => approvals.bots,
        })
    } else {
        *context
    };
    // These operations log their own outcome against the approval ID.
    let approval = (gated && context.manual()) || (verb == "/friends" && op == "ask");
    let notice = verb == "/notify" && op == "send";
    if approval || notice {
        running(context.pool, context).await?;
    } else if verb == "/thread" {
        logged(context, thread::label(op)).await?;
    } else if verb != "/mcp" || op == "list" {
        // The other `/mcp` calls name what only `mcp` looks up, so it logs them.
        logged(context, &format!("{verb} {op}")).await?;
    }
    let outcome = match verb {
        "/thread" => thread::execute(context, op, request).await,
        "/history" => history::execute(context, op, request).await,
        "/files" => files::execute(context, op, request).await,
        "/task" => task::execute(context, op, request).await,
        "/schedule" => schedule::execute(context, op, request).await,
        // With a whole document write in it, too large for the futures around.
        "/skill" => Box::pin(skill::execute(context, op, request)).await,
        "/nodes" => nodes::execute(context, op, request).await,
        "/acp" => {
            Box::pin(crate::chat::acp::execute(
                context.pool,
                context.nodes,
                context.device,
                Some(crate::chat::acp::Origin {
                    bot: context.bot,
                    chat: context.session,
                    turn: context.turn,
                    mode: context.approval_mode,
                }),
                op,
                request,
            ))
            .await
        }
        "/bots" => bots::execute(context, op, request).await,
        "/notify" => notify::execute(context, op, request, approval).await,
        "/friends" => match engine() {
            Ok(engine) => engine.friends(context, focus, &auth, op, request).await,
            Err(fault) => Err(fault),
        },
        // Without its first event nothing ran, and no outcome is recorded.
        "/mcp" => mcp::execute(context, focus, op, request, gated).await?,
        "/discord" | "/slack" | "/webhook" => {
            channel::execute(context, focus, verb, op, request, approval).await
        }
        _ => return Err(Fault::Invalid),
    };
    let done = match &outcome {
        Ok(answer) if verb == "/mcp" => mcp::outcome(answer),
        _ => "ok",
    };
    let outcome = match outcome {
        Ok(value) if op == "read_file" => {
            let text = value.to_string();
            channel::image_output(&text)
                .map(Ok)
                .unwrap_or_else(|| answer(value).map(Into::into))
        }
        // Sent on purpose by the user: a line that looks like a key must not
        // keep a page of the file back.
        Ok(value) if verb == "/files" => serialized(&value).map(Into::into),
        Ok(value) if verb == "/history" && (op == "recall" || value.get("chat_id").is_some()) => {
            let text = crate::text::json_line(&value);
            if text.len() > MAX_DOC_ANSWER {
                Err(Fault::Limited)
            } else {
                guard::check(&text).map(|()| text.into())
            }
        }
        Ok(value) => answer(value).map(Into::into),
        Err(fault) => Err(fault),
    };
    if !approval
        && !notice
        && !(verb == "/mcp" && op == "call")
        && (!matches!(verb, "/discord" | "/slack") || !channel::extended_op(op))
    {
        record(
            context,
            context.device,
            0,
            outcome.as_ref().map(|_| done).map_err(|e| *e),
        )
        .await?;
    }
    outcome
}

/// Whether an operation of [`structured`] changes what a bot knows in later
/// turns: its documents, tasks and skills among them, or the notes of a chat.
fn remembers(verb: &str, op: &str) -> bool {
    match verb {
        "/doc" => matches!(op, "create" | "edit" | "link"),
        "/skill" | "/task" | "/thread" => !matches!(op, "list" | "read"),
        _ => false,
    }
}

pub fn parse<T: serde::de::DeserializeOwned>(body: Value) -> Result<T, Fault> {
    serde_json::from_value(body).map_err(|_| Fault::Invalid)
}

pub fn answer(value: Value) -> Result<String, Fault> {
    let text = serialized(&value)?;
    guard::check(&text)?;
    Ok(text)
}

/// `value` as compact JSON, `Limited` over [`MAX_DOC_ANSWER`].
fn serialized(value: &Value) -> Result<String, Fault> {
    let text = serde_json::to_string(value).map_err(|_| Fault::Invalid)?;
    if text.len() > MAX_DOC_ANSWER {
        return Err(Fault::Limited);
    }
    Ok(text)
}

pub async fn doc(
    context: &Context<'_>,
    auth: &Auth,
    action: &str,
    op: &str,
    mut request: Map<String, Value>,
) -> Result<String, Fault> {
    let offset = match request.remove("content_offset") {
        None => 0,
        Some(offset) if op == "read" => offset
            .as_u64()
            .and_then(|offset| usize::try_from(offset).ok())
            .ok_or(Fault::Invalid)?,
        Some(_) => return Err(Fault::Invalid),
    };
    let role = if matches!(op, "read" | "edit" | "link") {
        memory_role(context, &request).await?
    } else {
        None
    };
    let soul = op != "read" && role == Some(Role::Soul);
    if request.contains_key("bot_name") && !soul {
        return Err(Fault::Invalid);
    }
    if soul && action.len() > MAX_CHAT_TEXT_BYTES {
        return Err(Fault::Invalid);
    }
    let manual = soul && context.approvals().await?.soul == ApprovalMode::Manual;
    let (device, approval) = if manual {
        approve(context, auth, action, None).await?
    } else {
        let label = match role {
            Some(role) => format!(r#"/memory {op} {{"scope":"{}"}}"#, role.scope()),
            // Tells it from older ones, whose success was not logged.
            None if op == "context" => r#"/doc context {"scope":"context"}"#.to_owned(),
            None => format!("/doc {op}"),
        };
        logged(context, &label).await?;
        (context.device, 0)
    };
    let actor = Actor::Agent {
        device,
        session: context.session,
        turn: context.turn,
        approved: soul,
    };
    let first = request
        .get("offset")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    let recall = documents::Recall::requested(op, &request);
    let outcome = documents::execute(
        context.pool,
        context.events,
        context.bot,
        actor,
        Value::Object(request),
    )
    .await
    .and_then(|answer| {
        let changed = manual.then(|| {
            let field = |name: &str| answer.get(name).and_then(Value::as_i64).unwrap_or_default();
            format!("document {} version {}", field("id"), field("version"))
        });
        let mut answer = page(answer, offset)?;
        let mut text = serde_json::to_string(&answer).map_err(|_| Fault::Invalid)?;
        if text.len() > MAX_DOC_ANSWER && matches!(op, "search" | "history") {
            fit(&mut answer, first)?;
            text = serde_json::to_string(&answer).map_err(|_| Fault::Invalid)?;
        }
        if text.len() > MAX_DOC_ANSWER {
            return Err(Fault::Limited);
        }
        guard::check(&text)?;
        Ok((changed, text, answer))
    });
    match &outcome {
        Ok((Some(changed), ..)) => record(context, device, approval, Ok(changed)).await?,
        Ok((None, ..)) if role.is_some() || op == "context" => {
            record(context, device, approval, Ok("ok")).await?;
        }
        Ok((None, ..)) => {}
        Err(fault) => record(context, device, approval, Err(*fault)).await?,
    }
    let (_, text, answer) = outcome?;
    if let Some(recall) = recall
        && let Err(fault) = recall.record(context.pool, context.bot, &answer).await
    {
        // A failure to record usage must not take the document away.
        tracing::warn!(%fault, "could not record a document recall");
    }
    Ok(text)
}

/// A document the agent keeps as its memory.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The bot's own SOUL.
    Soul,
    /// The bot's own MEMORY.
    Memory,
    /// The USER profile every bot shares.
    User,
}

impl Role {
    /// Its name in the label of a `/memory` call.
    pub fn scope(self) -> &'static str {
        match self {
            Self::Soul => "soul",
            Self::Memory => "memory",
            Self::User => "user",
        }
    }
}

/// The [`Role`] of the document the `id` of `request` names, in one query:
/// SOUL and MEMORY by the turn's bot's `bot_contexts` row, whose keys hold
/// only that bot's documents, and USER as the one document without a bot.
/// Never by title or metadata. `None` for any other ID, another bot's
/// documents among them, and for a request without an integer `id`.
async fn memory_role(
    context: &Context<'_>,
    request: &Map<String, Value>,
) -> Result<Option<Role>, Fault> {
    let Some(id) = request.get("id").and_then(Value::as_i64) else {
        // The request is refused as malformed when it runs.
        return Ok(None);
    };
    let role: Option<String> = sqlx::query_scalar(
        "SELECT COALESCE( \
         (SELECT CASE $2::bigint WHEN soul_document_id THEN 'soul' \
          WHEN memory_document_id THEN 'memory' END \
          FROM croffle.bot_contexts WHERE bot_id = $1), \
         (SELECT 'user' FROM croffle.documents WHERE id = $2 AND bot_id IS NULL))",
    )
    .bind(context.bot)
    .bind(id)
    .fetch_one(context.pool)
    .await?;
    Ok(match role.as_deref() {
        Some("soul") => Some(Role::Soul),
        Some("memory") => Some(Role::Memory),
        Some("user") => Some(Role::User),
        _ => None,
    })
}

/// Keeps the leading `results` of a search or `versions` of a history
/// that fit in [`MAX_DOC_ANSWER`], a search hit cut to [`MINIMAL_HIT`]
/// when it does not fit whole. A cut list sets `limit` to the items kept
/// and `next` to the offset of the first one left out, from `first`, the
/// offset of the first item. `Limited` when not even one item fits.
pub fn fit(answer: &mut Value, first: i64) -> Result<(), Fault> {
    let Value::Object(fields) = answer else {
        return Ok(());
    };
    let (key, minimal) = if fields.contains_key("results") {
        ("results", true)
    } else {
        ("versions", false)
    };
    let Some(Value::Array(items)) = fields.get_mut(key) else {
        return Ok(());
    };
    let items = std::mem::take(items);
    let all = items.len();
    // Room for the rest of the answer, `limit` and `next` included.
    let mut room = MAX_DOC_ANSWER.saturating_sub(size(&*fields).saturating_add(64));
    let mut kept = Vec::with_capacity(all);
    for mut item in items {
        let mut cost = size(&item).saturating_add(1);
        if cost > room && minimal {
            if let Value::Object(hit) = &mut item {
                hit.retain(|name, _| MINIMAL_HIT.contains(&name.as_str()));
            }
            cost = size(&item).saturating_add(1);
        }
        if cost > room {
            break;
        }
        room -= cost;
        kept.push(item);
    }
    let count = kept.len();
    if count == 0 && all > 0 {
        return Err(Fault::Limited);
    }
    if count < all {
        let count = i64::try_from(count).map_err(|_| Fault::Invalid)?;
        fields.insert("limit".to_owned(), count.into());
        fields.insert("next".to_owned(), first.saturating_add(count).into());
    }
    fields.insert(key.to_owned(), Value::Array(kept));
    Ok(())
}

/// Bytes of the compact JSON of `value`.
pub fn size(value: &impl serde::Serialize) -> usize {
    serde_json::to_string(value).map_or(usize::MAX, |text| text.len())
}

/// Cuts the string `content` of `answer` to [`DOC_PAGE`] bytes from
/// `offset`, or shares out the content of its `soul`, `user`, and
/// `memory` objects (see [`shares`]).
pub fn page(mut answer: Value, offset: usize) -> Result<Value, Fault> {
    let Value::Object(fields) = &mut answer else {
        return Ok(answer);
    };
    if fields.contains_key("content") {
        window(fields, offset, DOC_PAGE)?;
    }
    if CONTEXT_ROLES.iter().any(|role| fields.contains_key(*role)) {
        let budgets = shares(fields);
        for (role, budget) in CONTEXT_ROLES.into_iter().zip(budgets) {
            if let Some(Value::Object(document)) = fields.get_mut(role) {
                window(document, 0, budget)?;
            }
        }
    }
    Ok(answer)
}

/// The escaped content bytes each of the `soul`, `user`, and `memory`
/// objects of a `context` answer may keep, so that the whole answer fits
/// in [`MAX_DOC_ANSWER`] with every other field intact: the room left by
/// those fields is shared out evenly, a document that needs less than its
/// share leaves the rest to the larger ones, and none gets over
/// [`DOC_PAGE`]. A cut document is marked by [`window`], so the agent reads
/// on by ID instead of losing content.
fn shares(fields: &Map<String, Value>) -> [usize; 3] {
    let needs = CONTEXT_ROLES.map(|role| match fields.get(role) {
        Some(Value::Object(document)) => match document.get("content") {
            Some(Value::String(content)) => escaped(content),
            _ => 0,
        },
        _ => 0,
    });
    // Everything but the content strings themselves.
    let mut room = MAX_DOC_ANSWER.saturating_sub(size(fields).saturating_sub(needs.iter().sum()));
    let mut order = [0, 1, 2];
    order.sort_by_key(|&index| needs[index]);
    let mut budgets = [0; 3];
    for (done, index) in order.into_iter().enumerate() {
        let share = room / (order.len() - done);
        let need = needs[index];
        if need <= share.min(DOC_PAGE) {
            budgets[index] = need;
            room -= need;
        } else {
            // A cut also adds its `content_*` marks.
            let budget = share.saturating_sub(PAGE_MARKS).min(DOC_PAGE);
            budgets[index] = budget;
            room = room.saturating_sub(budget + PAGE_MARKS);
        }
    }
    budgets
}

/// Bytes of `text` as a JSON string, excluding quotes.
pub fn escaped(text: &str) -> usize {
    text.chars().map(escape_len).sum()
}

/// Cuts the string `content` of `document` to `budget` bytes, escapes
/// counted, from `offset`, at character boundaries, and marks the cut.
pub fn window(
    document: &mut Map<String, Value>,
    offset: usize,
    budget: usize,
) -> Result<(), Fault> {
    let Some(Value::String(content)) = document.get_mut("content") else {
        return Ok(());
    };
    let total = content.len();
    if offset > total {
        return Err(Fault::Invalid);
    }
    let start = content.floor_char_boundary(offset);
    // Count escapes toward the page budget; offsets still refer to raw UTF-8.
    let end = start + cut(&content[start..], budget).len();
    if start == 0 && end == total {
        return Ok(());
    }
    content.truncate(end);
    content.replace_range(..start, "");
    document.insert("content_offset".to_owned(), start.into());
    document.insert("content_bytes".to_owned(), total.into());
    let next = (end < total).then_some(end);
    document.insert("content_next".to_owned(), next.into());
    Ok(())
}

/// The platform of an exact `/recent <platform>` action.
pub fn recent(action: &str) -> Option<&'static str> {
    let platform = action.strip_prefix("/recent ")?;
    risk::PLATFORMS.into_iter().find(|known| *known == platform)
}

/// Answers the linked room's latest messages. Only a failure is logged:
/// the messages are already in the log as `channel` events.
async fn read_recent(context: &Context<'_>, action: &str, platform: &str) -> Result<String, Fault> {
    Auth::new(context.pool.clone())
        .check(context.device, Kind::Device)
        .await?;
    logged(context, action).await?;
    let outcome = async {
        let linked = context.channels.linked(context.pool).await?;
        let room = linked.room(platform).ok_or(Fault::Unavailable)?;
        channel::legacy(context.pool, platform, room).await?;
        let text = context
            .channels
            .recent(
                context.pool,
                context.device,
                context.bot,
                context.session,
                platform,
            )
            .await?;
        guard::check(&text)?;
        let (warning, body) = text.split_once('\n').ok_or(Fault::Unavailable)?;
        let body: Value = serde_json::from_str(body).map_err(|_| Fault::Unavailable)?;
        let marked = crate::chat::provenance::external(
            "Linked external channel (title unavailable)",
            serde_json::json!(
                "Each messages[].created_at_ms is its date in Unix milliseconds; zero is unknown"
            ),
            serde_json::json!({"platform": platform, "channel": room}),
            body,
        );
        let text = format!("{warning}\n{}", crate::text::json_line(&marked));
        if text.len() > MAX_DOC_ANSWER {
            return Err(Fault::Invalid);
        }
        Ok(text)
    }
    .await;
    if let Err(fault) = &outcome {
        record(context, context.device, 0, Err(*fault)).await?;
    }
    outcome
}

/// Logs `action` and that it ended with `fault` before anything was asked
/// or sent.
pub async fn refused(context: &Context<'_>, action: &str, fault: Fault) -> Result<(), Fault> {
    logged(context, action).await?;
    record(context, context.device, 0, Err(fault)).await
}

/// Logs `action` as an `ai_tool` event of the running turn, which the call's
/// outcome without an approval then names; answers its cursor.
pub async fn logged(context: &Context<'_>, action: &str) -> Result<i64, Fault> {
    let cursor = append(context, context.device, context.event("ai_tool", 0, action)).await?;
    context.began(cursor);
    Ok(cursor)
}

/// Stores `event` for `device` while the turn still runs and answers its
/// cursor; `Conflict` otherwise.
pub async fn append(context: &Context<'_>, device: i64, event: v1::Event) -> Result<i64, Fault> {
    let mut tx = context.pool.begin().await?;
    running(&mut *tx, context).await?;
    let event = events::append_in(&mut tx, device, event).await?;
    tx.commit().await?;
    context.events.notify_of(&event.kind);
    Ok(event.cursor)
}

/// Closes every approval `turn` left pending, and any an earlier AI turn of
/// the session left pending that no longer runs: denied for its requesting
/// device, with an `approval_denied` event whose text is [`EXPIRED`]. A
/// sibling of a concurrent batch that still runs (the session's `ai_turn`
/// or one of its `parallel_turns`, other than `turn`) keeps its approvals.
/// Timed question cards close; untimed ones can resume after this turn.
/// Call in the transaction that ends the turn, or that recovers an
/// interrupted one, and notify after commit.
pub async fn expire(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    turn: i64,
) -> Result<(), Fault> {
    asking::end(tx, session, turn, asking::INTERRUPTED).await?;
    // Named for the bot that asked, as its `approval_requested` event is: the
    // member or guest whose turn it was.
    let closed: Vec<Closed> = sqlx::query_as(
        "UPDATE croffle.approvals a \
         SET state = 'denied', decided_by = a.requested_by, decided_at = now() \
         FROM croffle.sessions s \
         WHERE a.session_id = $1 AND a.state = 'pending' \
           AND a.ai_turn IS NOT NULL AND s.id = a.session_id \
           AND (a.ai_turn = $2 OR (a.ai_turn < $2 \
               AND a.ai_turn IS DISTINCT FROM s.ai_turn \
               AND NOT a.ai_turn = ANY (s.parallel_turns))) \
         RETURNING a.id, a.requested_by, a.session_id, COALESCE(( \
             SELECT e.bot_id FROM croffle.events e \
             WHERE e.approval_id = a.id AND e.session_id = a.session_id \
               AND e.kind = 'approval_requested' \
             ORDER BY e.cursor LIMIT 1), s.bot_id)",
    )
    .bind(session)
    .bind(turn)
    .fetch_all(&mut **tx)
    .await?;
    expired(tx, closed).await
}

/// Closes the approvals of node actions that users typed in `session` from
/// the event at `from` on and nobody decided yet: those messages are taken
/// back. Call in a transaction that holds the session row, and notify after
/// commit.
pub async fn expire_typed(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    from: i64,
) -> Result<(), Fault> {
    let closed: Vec<Closed> = sqlx::query_as(
        "UPDATE croffle.approvals a \
         SET state = 'denied', decided_by = a.requested_by, decided_at = now() \
         FROM croffle.events e \
         WHERE a.session_id = $1 AND a.state = 'pending' AND a.ai_turn IS NULL \
           AND e.approval_id = a.id AND e.session_id = $1 AND e.cursor >= $2 \
           AND e.kind = 'approval_requested' \
         RETURNING a.id, a.requested_by, a.session_id, e.bot_id",
    )
    .bind(session)
    .bind(from)
    .fetch_all(&mut **tx)
    .await?;
    expired(tx, closed).await
}

impl Context<'_> {
    /// Whether approval-gated work waits for a device's decision: inside a
    /// gated `/skill`, `/schedule`, `/bots`, or `/notify` operation, as decided for it
    /// by [`Context::deciding`].
    pub fn manual(&self) -> bool {
        matches!(self.approval_mode, ApprovalMode::Manual)
    }

    /// The bot's stored approval policy, or for a bot without one what
    /// [`Approvals::fallback`] makes of `approval_mode`.
    pub async fn approvals(&self) -> Result<Approvals, Fault> {
        settings::approvals(self.pool, self.bot, self.approval_mode).await
    }

    /// The same turn with one gated action's mode already decided.
    fn deciding(&self, mode: ApprovalMode) -> Self {
        Self {
            approval_mode: mode,
            ..*self
        }
    }

    /// Task and skill documents have no authority to edit SOUL.
    pub async fn document(&self, request: Value) -> Result<Value, Fault> {
        documents::execute(
            self.pool,
            self.events,
            self.bot,
            Actor::Agent {
                device: self.device,
                session: self.session,
                turn: self.turn,
                approved: false,
            },
            request,
        )
        .await
    }

    /// Shows capture images `outcome` still carries to the CLI beside the
    /// call's first event. Private tool photos are never screenshots. Call
    /// once the outcome is stored and settled in the turn's [`Focus`].
    pub fn show(&self, allowed: Allowed, browser: bool, outcome: &Result<ToolOutput, Fault>) {
        if let Ok(ToolOutput {
            images,
            observation: true,
            ..
        }) = outcome
        {
            for image in images {
                self.events
                    .screenshot(self.session, allowed.cursor, browser, image);
            }
        }
    }

    /// Notes that the call logged its `ai_tool` event at `cursor`, or asked
    /// the user for something, as 0.
    pub fn began(&self, cursor: i64) {
        if let Some(call) = self.call {
            call.0.send_replace(Some(cursor));
        }
    }

    /// The `result` or `error` event of the call: of its `approval`, or
    /// where it needed none, of its `ai_tool` event.
    pub fn outcome(&self, kind: &str, approval: i64, text: &str) -> v1::Event {
        v1::Event {
            call_id: match self.call {
                Some(call) if approval == 0 => call.event(),
                _ => 0,
            },
            ..self.event(kind, approval, text)
        }
    }

    pub fn event(&self, kind: &str, approval: i64, text: &str) -> v1::Event {
        v1::Event {
            kind: kind.to_owned(),
            bot_id: self.bot,
            session_id: self.session,
            approval_id: approval,
            text: text.to_owned(),
            ..v1::Event::default()
        }
    }
}

/// `Ok` while the turn is the session's running, uncancelled turn with a
/// live lease (see [`turn_runs`]).
pub async fn running<'e>(db: impl PgExecutor<'e>, context: &Context<'_>) -> Result<(), Fault> {
    crate::chat::turn_runs(db, context.session, context.bot, context.turn).await
}

/// Waits for the decision on `approval` and answers the approving device;
/// a denial is `Forbidden`. Stops with `Conflict` when the turn ends and
/// with `Unauthorized` when the turn's device is revoked meanwhile.
pub async fn decision(context: &Context<'_>, auth: &Auth, approval: i64) -> Result<i64, Fault> {
    // Subscribe before the first read so that no decision is missed.
    let mut wakes = context.events.subscribe();
    let mut subscribed = true;
    let mut poll = time::interval(DECISION_POLL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        let (state, decider): (String, Option<i64>) =
            sqlx::query_as("SELECT state, decided_by FROM croffle.approvals WHERE id = $1")
                .bind(approval)
                .fetch_one(context.pool)
                .await?;
        match (state.as_str(), decider) {
            ("approved", Some(decider)) => return Ok(decider),
            ("pending", _) => {}
            _ => return Err(Fault::Forbidden),
        }
        running(context.pool, context).await?;
        auth.check(context.device, Kind::Device).await?;
        tokio::select! {
            wake = wakes.recv(), if subscribed => {
                // Without wake-ups the poll still notices the decision.
                subscribed = !matches!(wake, Err(RecvError::Closed));
            }
            _ = poll.tick() => {}
        }
    }
}

/// Runs `action` as `allowed` on a node, or sends it to `room`, the platform
/// and room a channel command was bound to, unless a managed connection
/// names that room by now, and records the outcome. A `/computer` action
/// goes to the node it is `aimed` at. A screen observation is recorded only
/// as [`OBSERVED`] or [`OBSERVATION_FAILED`] and an input bound to a window
/// as [`INPUT_DONE`] or [`INPUT_FAILED`]: neither the text nor the image is
/// logged. Nor is the output of a `/run` logged as a `shell` label, recorded
/// as [`shell::outcome`] says.
pub async fn dispatch(
    context: &Context<'_>,
    allowed: Allowed,
    action: &str,
    room: Option<(&str, &str)>,
    aimed: Option<&Aimed<'_>>,
    shell: bool,
) -> Result<ToolOutput, Fault> {
    let Allowed {
        device, approval, ..
    } = allowed;
    let named = aimed.map(|aimed| format!("/computer@{} {}", aimed.node, aimed.body));
    let outcome = match room {
        Some((platform, room)) => match channel::legacy(context.pool, platform, room).await {
            Ok(()) => context
                .channels
                .dispatch(context.pool, device, action, room)
                .await
                .map(ToolOutput::from),
            Err(fault) => Err(fault),
        },
        None => {
            context
                .nodes
                .execute_for_agent(
                    context.pool,
                    device,
                    context.bot,
                    named.as_deref().unwrap_or(action),
                    |node| async move {
                        screen_used(context, device, &node.to_string()).await;
                    },
                )
                .await
        }
    }
    .and_then(|output| guard::check(&output.text).map(|()| output));
    let bound = aimed.is_some_and(|aimed| {
        matches!(
            aimed.action,
            Action::Input {
                window: Some(_),
                ..
            }
        )
    });
    let recorded = outcome.as_ref().map_err(|fault| *fault).map(|output| {
        if shell {
            return shell::outcome(&output.text);
        }
        let failed = output.text.starts_with("error: ");
        match (output.observation, bound) {
            (true, _) if failed => OBSERVATION_FAILED,
            (true, _) => OBSERVED,
            (false, true) if failed => INPUT_FAILED,
            (false, true) => INPUT_DONE,
            (false, false) => output.text.as_str(),
        }
    });
    record(context, device, approval, recorded).await?;
    outcome
}

/// Logs that the turn's action for `device` reached `screen`, as the
/// [`AI_SCREEN`] text names it after the turn. The action was carried
/// already, so a failure here is only traced and its own outcome stands.
pub(super) async fn screen_used(context: &Context<'_>, device: i64, screen: &str) {
    let stored = async {
        active(context, device).await?;
        let text = format!("{}:{screen}", context.turn);
        append(context, device, context.event(AI_SCREEN, 0, &text)).await
    };
    if let Err(fault) = stored.await {
        tracing::debug!(fault = fault.code(), "screen use not logged");
    }
}

/// `Ok` while the turn's device and `device` are both active.
pub async fn active(context: &Context<'_>, device: i64) -> Result<(), Fault> {
    let auth = Auth::new(context.pool.clone());
    auth.check(context.device, Kind::Device).await?;
    auth.check(device, Kind::Device).await
}

/// Stores an outcome as a `result` or `error` event for `device`, unless
/// that device or the turn's device was revoked meanwhile.
pub async fn record(
    context: &Context<'_>,
    device: i64,
    approval: i64,
    outcome: Result<&str, Fault>,
) -> Result<(), Fault> {
    let (kind, text) = match outcome {
        Ok(output) => (
            "result",
            &output[..output.floor_char_boundary(MAX_CHAT_TEXT_BYTES)],
        ),
        Err(fault) => ("error", fault.code()),
    };
    ended(context, device, approval, kind, text).await
}

/// [`record`] for an outcome whose event `kind` and `text` are given.
pub async fn ended(
    context: &Context<'_>,
    device: i64,
    approval: i64,
    kind: &str,
    text: &str,
) -> Result<(), Fault> {
    active(context, device).await?;
    context
        .events
        .append(device, context.outcome(kind, approval, text))
        .await
        .map(drop)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A turn's future holds that of its tool calls, and is itself polled
    /// deep in the stack of a worker thread. A call with a larger one of its
    /// own must be boxed.
    #[test]
    fn a_tool_call_takes_little_room_in_its_turn() {
        fn size<F>(_: fn(&'static Context<'static>, &'static Focus, &'static str) -> F) -> usize {
            size_of::<F>()
        }
        let bytes = size(execute);
        assert!(bytes <= 12 * 1024, "{bytes} bytes");
    }

    /// A Document of `role` as `/doc` answers it, with `content`.
    fn document(id: i64, role: &str, content: &str) -> Value {
        let bot = (role != "user").then_some(7);
        json!({
            "id": id,
            "bot_id": bot,
            "role": role,
            "version": 3,
            "title": role.to_uppercase(),
            "summary": "",
            "content": content,
            "tags": [],
            "aliases": [],
            "status": "active",
            "metadata": {},
            "links": [],
            "backlinks": [],
            "sources": [],
        })
    }

    fn context(soul: &str, user: &str, memory: &str) -> Value {
        json!({
            "soul": document(1, "soul", soul),
            "user": document(2, "user", user),
            "memory": document(3, "memory", memory),
        })
    }

    /// The whole content of `document` as `/doc read` pages it on from
    /// the `content_next` of its first page.
    fn read_on(first: &Value, whole: &Value) -> String {
        let mut content = first["content"].as_str().expect("content").to_owned();
        let mut next = first["content_next"].as_u64();
        while let Some(offset) = next {
            let Value::Object(mut fields) = whole.clone() else {
                panic!("document object");
            };
            window(
                &mut fields,
                usize::try_from(offset).expect("offset"),
                DOC_PAGE,
            )
            .expect("page");
            assert!(size(&fields) <= MAX_DOC_ANSWER);
            content.push_str(fields["content"].as_str().expect("content"));
            next = fields["content_next"].as_u64();
        }
        content
    }

    #[test]
    fn small_context_documents_stay_whole_and_unmarked() {
        let answer = context("Be kind.", "Name: Daniel.", "Likes tea.");
        assert_eq!(page(answer.clone(), 0).expect("page"), answer);
    }

    #[test]
    fn a_context_of_heavily_escaped_documents_fits_one_answer() {
        let soul = "\n".repeat(crate::documents::MAX_CONTENT_BYTES);
        let user = "\u{1}".repeat(8 * 1024);
        let memory = format!(
            "{}끝",
            "\"\t가".repeat((crate::documents::MAX_CONTENT_BYTES - 3) / 5)
        );
        let original = context(&soul, &user, &memory);
        let answer = page(original.clone(), 0).expect("page");
        assert!(size(&answer) <= MAX_DOC_ANSWER, "{}", size(&answer));
        for (role, content) in [("soul", &soul), ("user", &user), ("memory", &memory)] {
            let paged = &answer[role];
            // Every other field survives the cut.
            for (name, value) in original[role].as_object().expect("document") {
                if name != "content" {
                    assert_eq!(&paged[name], value, "{role} {name}");
                }
            }
            assert_eq!(paged["content_offset"], 0);
            assert_eq!(paged["content_bytes"], content.len());
            let kept = paged["content"].as_str().expect("content");
            assert!(content.starts_with(kept));
            assert_eq!(paged["content_next"], kept.len());
            assert_eq!(&read_on(paged, &original[role]), content);
        }
    }

    #[test]
    fn a_short_context_document_leaves_its_room_to_a_long_one() {
        let memory = "\n".repeat(8 * 1024);
        let answer = page(context("", "Name: Daniel.", &memory), 0).expect("page");
        assert!(size(&answer) <= MAX_DOC_ANSWER);
        assert_eq!(answer["user"]["content"], "Name: Daniel.");
        assert!(answer["user"].get("content_next").is_none());
        // 16 KiB escaped is more than a third of the answer, all of it kept.
        assert_eq!(answer["memory"]["content"], memory);
        assert!(answer["memory"].get("content_next").is_none());
        // Three documents of that size share the answer instead.
        let answer = page(context(&memory, &memory, &memory), 0).expect("page");
        assert!(size(&answer) <= MAX_DOC_ANSWER);
        for role in CONTEXT_ROLES {
            let kept = answer[role]["content"].as_str().expect("content").len();
            assert!(kept > 4 * 1024 && kept < memory.len(), "{role} {kept}");
        }
    }

    #[test]
    fn a_read_still_pages_one_document_from_its_offset() {
        let content = "a".repeat(DOC_PAGE + 10);
        let whole = document(4, "user", &content);
        let answer = page(whole.clone(), 0).expect("page");
        assert_eq!(answer["content"].as_str().expect("content").len(), DOC_PAGE);
        assert_eq!(answer["content_next"], DOC_PAGE);
        assert_eq!(read_on(&answer, &whole), content);
        let rest = page(whole, DOC_PAGE).expect("page");
        assert_eq!(rest["content"], "a".repeat(10));
        assert_eq!(rest["content_next"], Value::Null);
    }
}
