//! `/manage` with a JSON request `{"op","id"?,"body"?,"credentials"?}`: the
//! app's own API, for the agent.
//!
//! Every running turn of a bot with [`Permissions::manage`] enabled may ask,
//! whatever started it and whoever it answers. Without the permission a
//! request is `Forbidden` before anything is stored or shown. No operation
//! reads or changes that permission.
//!
//! The permission never replaces an approval. A request is stored only
//! while the permission is locked, and turning it off denies every request
//! that still waits, in the same transaction ([`revoke`]), so turning it on
//! again revives none. A review and an approval read it once more: without
//! it they are `conflict`, and `unavailable` when it cannot be read. A
//! request already approved, or begun without a card, runs to its end.
//!
//! [`Permissions::manage`]: crate::settings::Permissions::manage
//!
//! What runs without a card is [`setup`]'s: a permitted bot's lookups, and
//! every change that needs nothing from the user where `manage` of the bot's
//! [`Approvals`](crate::settings::Approvals) is on [`ApprovalMode::Auto`].
//! Anything else waits for an active paired device; no chat, channel, or
//! connected app allows it by itself. That is every change on Manual, and in
//! every mode one where the user takes part ([`Plan::personal`]): it enters a
//! password, key, or token, gets a sign-in link, a code, or a pairing token,
//! or its page carries out a `local` action.
//! What may be asked and how it runs is [`dispatch`]'s: a fixed list of
//! operations, each carried out by the same handler as the app's own
//! request, with the approving device's request headers or, without a card,
//! for the turn's device.
//!
//! A turn that deletes its own bot is stopped for that. A request may also
//! revoke the device it runs for or stop its own turn; what it did stands.
//!
//! The text of an approval that is asked for, and so its events, is only
//! `/manage <op>`; that of a change without a card also says what it changed
//! ([`Plan::label`]). The exact
//! request stays in this process ([`Pending`], shared by every clone of
//! [`Events`](crate::events::Events)), under its approval ID, from before the
//! approval can be seen until it is taken once to run or its call ends:
//! denied, expired, cancelled, or dropped.
//!
//! `POST /api/manage`, for an active device, takes one of:
//!
//! - `{"approval_id":n,"action":"review"}`: answers `{"request":{…},
//!   "fields":[…]}`, the exact request and the names of the secrets the user
//!   has to enter;
//! - `{"approval_id":n,"action":"approve","values":{…}}`: records the
//!   approval as [`Chat::approve_management`] does, runs the request once
//!   for this device, and answers its result, with any sign-in link, code,
//!   or token under `private`. `values` holds exactly the `fields`; other or
//!   blank ones are `invalid` and leave the approval open. With the native
//!   app's [`PORT_HEADER`](crate::mcp::oauth::PORT_HEADER), which reaches the
//!   sign-in as the device sent it, only the start of an MCP sign-in can be
//!   approved: any other request, and a header [`native_port`] refuses, also
//!   leave it open;
//! - `{"approval_id":n,"action":"complete","applied":true|false}`: whether
//!   the page carried out the `local` action its approval just answered.
//!   Once, within [`APPLY_TIMEOUT`], and only from the device that approved
//!   it (`forbidden` for another one, which changes nothing); answers
//!   `{"ok":true}`.
//!
//! A `local` action happens on the page, so its approval settles nothing:
//! the call gets `{"applied":true}` only once the page said so, and
//! `unavailable` when the page could not do it or never answered.
//!
//! Nor does the approval of an MCP sign-in's start, which answers the device
//! its link at once: the same call goes on waiting for exactly that sign-in,
//! at most [`COMPLETION_LIFETIME`], while its turn runs and both devices are
//! active. It gets `{"status":"connected"}` once the grant is saved,
//! `unavailable` when the sign-in failed or took too long, and `conflict`
//! when it was cancelled or replaced or the turn ended. Only that end is
//! logged. A sign-in whose call is gone can still be finished on the device,
//! and starts nothing here.
//!
//! An approval already decided, or whose turn no longer runs, is `conflict`,
//! an unknown one `invalid`. The socket's `Decide` denies such an approval
//! like any other but never approves it. Values and private results reach
//! neither the agent, the event log, nor a log line: the waiting call gets
//! the answer [`dispatch`] made for it, and the log `ok` or a fault code.
//!
//! Any other approved request runs to its end, or its time limit, even when
//! the turn or the approving page ends meanwhile, so that a change is never
//! left half done because of it.
//!
//! [`Chat::approve_management`]: crate::chat::Chat::approve_management

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Extension;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use croffle_proto::v1;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};
use tokio::sync::oneshot;
use tokio::time::{self, MissedTickBehavior};

use super::{Closed, Context, DECISION_POLL, MAX_DOC_ANSWER, MAX_JSON_ACTION};
use crate::auth::{Auth, Kind};
use crate::config::ApprovalMode;
use crate::documents::{self, Unique};
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::mcp::oauth::{COMPLETION_LIFETIME, native_port};
use crate::{Fault, accounts, api, chat, guard, settings};

mod dispatch;
mod help;
mod setup;
#[cfg(test)]
mod tests;

use dispatch::Plan;
pub(super) use help::GUIDE;

/// Start of the approval text of every request; its operation follows.
pub(crate) const PREFIX: &str = "/manage ";
/// The operation the approving page carries out itself.
const LOCAL: &str = "local";
/// Longest wait for the page to say whether it did.
const APPLY_TIMEOUT: Duration = Duration::from_secs(15);
/// Room for the fields around a cut answer.
const CUT_MARKS: usize = 128;

/// The requests that wait for an approval, or then for the page that
/// approved them.
#[derive(Clone, Default)]
pub(crate) struct Pending(Arc<Mutex<Requests>>);

/// By approval ID.
#[derive(Default)]
struct Requests {
    waiting: HashMap<i64, Waiting>,
    applying: HashMap<i64, Applying>,
}

struct Waiting {
    plan: Plan,
    caller: Caller,
    /// The waiting call.
    reply: oneshot::Sender<Ran>,
}

/// What became of an approved request.
enum Ran {
    /// Its outcome, already logged.
    Done(Result<String, Fault>),
    /// Its page tells here whether it carried out the `local` action.
    Applying(oneshot::Receiver<bool>),
    /// The MCP sign-in it started tells here whether it saved a grant;
    /// closed when it was cancelled or replaced.
    SigningIn(oneshot::Receiver<bool>),
}

/// A `local` action handed to the page that approved it.
struct Applying {
    /// The device that approved it.
    device: i64,
    done: oneshot::Sender<bool>,
}

/// The turn that asks, as in [`Context`].
#[derive(Clone, Copy)]
struct Caller {
    device: i64,
    session: i64,
    bot: i64,
    turn: i64,
}

/// Forgets its request when the call ends.
struct Open {
    pending: Pending,
    approval: i64,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.pending.forget(self.approval);
    }
}

impl Pending {
    fn lock(&self) -> MutexGuard<'_, Requests> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn open(&self, approval: i64, waiting: Waiting) -> Open {
        self.lock().waiting.insert(approval, waiting);
        Open {
            pending: self.clone(),
            approval,
        }
    }

    /// The caller and the review of a request that still waits.
    fn review(&self, approval: i64) -> Option<(Caller, Value)> {
        self.lock()
            .waiting
            .get(&approval)
            .map(|waiting| (waiting.caller, waiting.plan.review()))
    }

    fn take(&self, approval: i64) -> Option<Waiting> {
        self.lock().waiting.remove(&approval)
    }

    fn apply(&self, approval: i64, applying: Applying) {
        self.lock().applying.insert(approval, applying);
    }

    /// Takes the `local` action `device` approved; another device's stays.
    /// `None` when no page is waited for.
    fn applied(&self, approval: i64, device: i64) -> Option<Result<Applying, Fault>> {
        let mut requests = self.lock();
        if requests.applying.get(&approval)?.device != device {
            return Some(Err(Fault::Forbidden));
        }
        requests.applying.remove(&approval).map(Ok)
    }

    fn forget(&self, approval: i64) {
        let mut requests = self.lock();
        requests.waiting.remove(&approval);
        requests.applying.remove(&approval);
    }
}

impl Caller {
    fn of(context: &Context<'_>) -> Self {
        Self {
            device: context.device,
            session: context.session,
            bot: context.bot,
            turn: context.turn,
        }
    }

    fn context(self, state: &AppState) -> Context<'_> {
        Context {
            pool: &state.pool,
            ai: &state.ai,
            events: &state.events,
            nodes: &state.nodes,
            channels: &state.channels,
            device: self.device,
            session: self.session,
            bot: self.bot,
            turn: self.turn,
            approval_mode: ApprovalMode::Manual,
            calls: None,
            call: None,
        }
    }
}

/// Whether `action` is a `/manage` request, as [`super::execute`] reads it.
pub(crate) fn is_request(action: &str) -> bool {
    action
        .split_once(char::is_whitespace)
        .is_some_and(|(verb, _)| verb == PREFIX.trim_end())
}

/// Whether the `/manage` request `action` may change something: true unless
/// it only reads or checks, which the same answer may repeat. False for one
/// that is no known request, since it cannot run.
pub(crate) fn changes(action: &str) -> bool {
    parsed(action)
        .and_then(|request| Plan::parse(Value::Object(request)))
        .is_ok_and(|plan| !plan.only_reads())
}

/// The JSON object of the `/manage` request `action`; `Invalid` for anything
/// else.
fn parsed(action: &str) -> Result<Map<String, Value>, Fault> {
    if !is_request(action) || action.len() > MAX_JSON_ACTION || action.contains('\0') {
        return Err(Fault::Invalid);
    }
    let (_, body) = action
        .split_once(char::is_whitespace)
        .ok_or(Fault::Invalid)?;
    match serde_json::from_str(body) {
        Ok(Unique(Value::Object(request))) => Ok(request),
        _ => Err(Fault::Invalid),
    }
}

/// `Ok` when `bot` may manage croffle, `Forbidden` otherwise. The permission
/// stays until `tx` ends. Lock order: the session row, the permission,
/// approval rows, then the event log.
async fn permitted(tx: &mut Transaction<'_, Postgres>, bot: i64) -> Result<(), Fault> {
    if settings::permissions_in(tx, bot).await?.manage {
        Ok(())
    } else {
        Err(Fault::Forbidden)
    }
}

/// Denies every request of `bot` that still waits for an approval, as when
/// its turn ends; the waiting calls end with `Forbidden`. For the
/// transaction that takes the permission away, which holds its row locked
/// and not yet the event log; notify after commit.
pub(crate) async fn revoke(tx: &mut Transaction<'_, Postgres>, bot: i64) -> Result<(), Fault> {
    // The turn's own bot: in a group, the member that asked.
    let closed: Vec<Closed> = sqlx::query_as(
        "WITH open AS (\
             SELECT a.id, t.bot_id FROM croffle.approvals a \
             JOIN croffle.events t ON t.cursor = a.ai_turn \
             WHERE a.state = 'pending' AND starts_with(a.action, $2) AND t.bot_id = $1 \
             ORDER BY a.id FOR UPDATE OF a) \
         UPDATE croffle.approvals a \
         SET state = 'denied', decided_by = a.requested_by, decided_at = now() \
         FROM open WHERE a.id = open.id \
         RETURNING a.id, a.requested_by, a.session_id, open.bot_id",
    )
    .bind(bot)
    .bind(PREFIX)
    .fetch_all(&mut **tx)
    .await?;
    super::expired(tx, closed).await
}

/// Runs `request` once it is approved, or at once where [`setup`] may;
/// answers the result meant for the agent. `Forbidden` when the bot may not
/// ask, and for a denied one.
pub(super) async fn execute(
    context: &Context<'_>,
    request: Map<String, Value>,
) -> Result<String, Fault> {
    submit(context, request).await
}

/// [`execute`] for the `/manage` request `action` of a turn in a channel
/// conversation, where an MCP server added without `bot_ids` is for the
/// answering bot alone.
pub(crate) async fn execute_channel(context: &Context<'_>, action: &str) -> Result<String, Fault> {
    guard::check(action)?;
    let mut request = parsed(action)?;
    if request.get("op").and_then(Value::as_str) == Some("change_mcp")
        && let Some(Value::Object(body)) = request.get_mut("body")
        && body.get("op").and_then(Value::as_str) == Some("add")
    {
        body.entry("bot_ids")
            .or_insert_with(|| json!([context.bot]));
    }
    submit(context, request).await
}

async fn submit(context: &Context<'_>, request: Map<String, Value>) -> Result<String, Fault> {
    let request = Value::Object(request);
    documents::guarded(&request)?;
    let plan = Plan::parse(request)?;
    Auth::new(context.pool.clone())
        .check(context.device, Kind::Device)
        .await?;
    if plan.touches_memory() && documents::forbids_memory(context.pool, context.turn).await? {
        super::refused(context, &plan.label(), Fault::Forbidden).await?;
        return Ok(super::NO_MEMORY.to_owned());
    }
    if let Some(answer) = setup::alone(context, &plan).await? {
        return Ok(answer);
    }
    // Holds the workspace's state, which not every call has to make room for.
    Box::pin(decided(context, plan)).await
}

/// Runs `plan` at once where the bot's approvals let it, else asks for it.
async fn decided(context: &Context<'_>, plan: Plan) -> Result<String, Fault> {
    if !plan.personal() {
        let account = accounts::for_pool(context.pool).ok_or(Fault::Unavailable)?;
        let state = account.state()?;
        let pass = state.chat.drain().interactive()?;
        if let Some(call) = setup::begun(context, &plan).await? {
            let caller = Caller::of(context);
            // Detached: once begun, the request runs and its outcome is
            // stored also when the call that waits for it goes away.
            return tokio::spawn(async move {
                let _pass = pass;
                at_once(&state, caller, &plan, call).await
            })
            .await
            .unwrap_or(Err(Fault::Unavailable));
        }
    }
    ask(context, plan).await
}

/// Runs `plan`, whose `ai_tool` event is `call`, for the turn's device, or
/// for the one whose sign-in it goes on with.
async fn at_once(
    state: &AppState,
    caller: Caller,
    plan: &Plan,
    call: i64,
) -> Result<String, Fault> {
    let device = plan.signer(state).unwrap_or(caller.device);
    let ran = match own_deletion(state, device, caller, plan).await {
        Some(ran) => ran,
        None => {
            let (headers, none) = (HeaderMap::new(), Value::Null);
            plan.run(state.acting(device), headers, None, none, None)
                .await
        }
    };
    let outcome = ran.map(|(answer, _)| told(&answer));
    let (kind, text) = match &outcome {
        Ok(_) => ("result", "ok"),
        Err(fault) => ("error", fault.code()),
    };
    // Also when the request revoked the device or stopped the turn.
    let ended = v1::Event {
        call_id: call,
        ..caller.context(state).event(kind, 0, text)
    };
    if let Err(fault) = state.events.append(caller.device, ended).await {
        tracing::debug!(fault = fault.code(), "management outcome not logged");
    }
    outcome
}

/// What [`Plan::run`] answers for a `plan` that deletes the bot whose turn
/// asked, which no turn outlives; `None` for any other.
async fn own_deletion(
    state: &AppState,
    device: i64,
    caller: Caller,
    plan: &Plan,
) -> Option<Result<(Value, Response), Fault>> {
    let Caller {
        session, bot, turn, ..
    } = caller;
    if plan.deletes() != Some(bot) {
        return None;
    }
    let deleted = chat::delete_own(state, device, bot, session, turn).await;
    Some(deleted.map(|()| {
        let answer = json!({"ok": true});
        let response = api::respond(StatusCode::OK, &answer);
        (answer, response)
    }))
}

/// Asks for `plan` and waits until a device approved and ran it, and until
/// an MCP sign-in it started ended.
async fn ask(context: &Context<'_>, plan: Plan) -> Result<String, Fault> {
    let auth = Auth::new(context.pool.clone());
    let action = format!("{PREFIX}{}", plan.op());
    let (reply, answer) = oneshot::channel();
    let waiting = Waiting {
        plan,
        caller: Caller::of(context),
        reply,
    };
    let mut tx = context.pool.begin().await?;
    super::running(&mut *tx, context).await?;
    permitted(&mut tx, context.bot).await?;
    let (approval, _, open) = super::requested(tx, context, &action, None, |approval| {
        context.events.manage().open(approval, waiting)
    })
    .await?;
    let decider = super::decision(context, &auth, approval).await?;
    let outcome = match time::timeout(http::MANAGE_TIMEOUT, answer).await {
        Ok(Ok(Ran::Done(outcome))) => return outcome,
        Ok(Ok(Ran::Applying(page))) => {
            if carried_out(page).await {
                Ok(json!({"applied": true}).to_string())
            } else {
                Err(Fault::Unavailable)
            }
        }
        Ok(Ok(Ran::SigningIn(ended))) => signed_in(context, decider, ended).await,
        // The approval was stored, but what stored it never ran the request
        // to an end, so nobody else logs an outcome.
        Ok(Err(_)) | Err(_) => Err(Fault::Unavailable),
    };
    drop(open);
    log(context, decider, approval, &outcome).await;
    outcome
}

/// Whether the page said in time that it carried out its action.
async fn carried_out(mut page: oneshot::Receiver<bool>) -> bool {
    if let Ok(applied) = time::timeout(APPLY_TIMEOUT, &mut page).await {
        return applied.unwrap_or(false);
    }
    // An answer accepted at the last moment counts, and none after it.
    page.close();
    page.try_recv().unwrap_or(false)
}

/// Waits for the end of the MCP sign-in started on `decider`, while the turn
/// may go on with it, and answers what the agent learns.
async fn signed_in(
    context: &Context<'_>,
    decider: i64,
    mut ended: oneshot::Receiver<bool>,
) -> Result<String, Fault> {
    let mut poll = time::interval(DECISION_POLL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let connected = time::timeout(COMPLETION_LIFETIME, async {
        loop {
            tokio::select! {
                biased;
                connected = &mut ended => return connected.map_err(|_| Fault::Conflict),
                _ = poll.tick() => live(context, decider).await?,
            }
        }
    })
    .await
    .map_err(|_| Fault::Unavailable)??;
    if !connected {
        return Err(Fault::Unavailable);
    }
    // The turn may have ended since the last look.
    live(context, decider).await?;
    Ok(json!({"status": "connected"}).to_string())
}

/// `Ok` while the turn runs and its device and `device` are both active.
async fn live(context: &Context<'_>, device: i64) -> Result<(), Fault> {
    super::running(context.pool, context).await?;
    super::active(context, device).await
}

/// Logs `ok` or the fault of `outcome`. The request may have revoked a
/// device the log needs; what it did stands.
async fn log(context: &Context<'_>, device: i64, approval: i64, outcome: &Result<String, Fault>) {
    let logged = outcome.as_ref().map(|_| "ok").map_err(|fault| *fault);
    if let Err(fault) = super::record(context, device, approval, logged).await {
        tracing::debug!(fault = fault.code(), "management outcome not logged");
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Decision {
    Review {
        approval_id: i64,
    },
    Approve {
        approval_id: i64,
        values: Map<String, Value>,
    },
    Complete {
        approval_id: i64,
        applied: bool,
    },
}

/// `POST /api/manage`; see the module docs.
pub(crate) async fn handle(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let headers = request.headers().clone();
    let body = match api::read_json_within(request, http::MAX_MANAGE_BYTES).await {
        Ok(Unique(body)) => body,
        Err(response) => return response,
    };
    let answered = match super::parse(body) {
        Ok(Decision::Review { approval_id }) => review(&state, device, approval_id)
            .await
            .map(|review| api::respond(StatusCode::OK, &review)),
        Ok(Decision::Approve {
            approval_id,
            values,
        }) => approve(state, headers, client, device, approval_id, values).await,
        Ok(Decision::Complete {
            approval_id,
            applied,
        }) => complete(&state, device, approval_id, applied).await,
        Err(fault) => Err(fault),
    };
    answered.unwrap_or_else(http::fault)
}

/// The exact request of a pending approval whose turn still runs.
async fn review(state: &AppState, device: i64, approval: i64) -> Result<Value, Fault> {
    let (caller, review) = waiting(state, approval).await?;
    let pending: bool =
        sqlx::query_scalar("SELECT state = 'pending' FROM croffle.approvals WHERE id = $1")
            .bind(approval)
            .fetch_one(&state.pool)
            .await?;
    if !pending {
        return Err(Fault::Conflict);
    }
    live(&caller.context(state), device).await?;
    Ok(review)
}

/// The caller and review of `approval`, or why there is none; `Conflict`
/// when its bot may not manage croffle any more.
async fn waiting(state: &AppState, approval: i64) -> Result<(Caller, Value), Fault> {
    let Some((caller, review)) = state.events.manage().review(approval) else {
        return Err(missing(state, approval).await);
    };
    // Only reads: a change of the permission denies the approval itself.
    if !settings::permissions(&state.pool, caller.bot).await?.manage {
        return Err(Fault::Conflict);
    }
    Ok((caller, review))
}

/// `Conflict` for an approval that no request of this engine waits for (any
/// more), `Invalid` for an unknown one.
async fn missing(state: &AppState, approval: i64) -> Fault {
    let exists: Result<bool, sqlx::Error> =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.approvals WHERE id = $1)")
            .bind(approval)
            .fetch_one(&state.pool)
            .await;
    match exists {
        Ok(true) => Fault::Conflict,
        Ok(false) => Fault::Invalid,
        Err(error) => error.into(),
    }
}

/// Tells the waiting call whether `device`, which approved it, carried out
/// its `local` action; `Conflict` when the call no longer waits for that.
async fn complete(
    state: &AppState,
    device: i64,
    approval: i64,
    applied: bool,
) -> Result<Response, Fault> {
    let Some(applying) = state.events.manage().applied(approval, device) else {
        return Err(missing(state, approval).await);
    };
    applying?.done.send(applied).map_err(|_| Fault::Conflict)?;
    Ok(api::respond(StatusCode::OK, &json!({"ok": true})))
}

/// Whether `values` are exactly the secrets `review` asks for, none blank.
fn filled(review: &Value, values: &Map<String, Value>) -> bool {
    let Some(fields) = review["fields"].as_array() else {
        return values.is_empty();
    };
    fields.len() == values.len()
        && fields.iter().all(|field| {
            field
                .as_str()
                .and_then(|field| values.get(field))
                .and_then(Value::as_str)
                .is_some_and(|value| !value.trim().is_empty())
        })
}

/// Whether `review` is of the start of an MCP sign-in.
fn starts_mcp_sign_in(review: &Value) -> bool {
    let request = &review["request"];
    request["op"] == "change_mcp_oauth" && request["body"]["op"] == "start"
}

/// Approves and runs the request of `approval` for `device`.
async fn approve(
    state: AppState,
    headers: HeaderMap,
    client: ClientAddr,
    device: i64,
    approval: i64,
    values: Map<String, Value>,
) -> Result<Response, Fault> {
    let (caller, review) = waiting(&state, approval).await?;
    let native = native_port(&headers)?.is_some();
    if !filled(&review, &values) || (native && !starts_mcp_sign_in(&review)) {
        return Err(Fault::Invalid);
    }
    super::active(&caller.context(&state), device).await?;
    let pass = state.chat.drain().interactive()?;
    // Detached: once approved, the request runs and its outcome is stored
    // also when the page that approved it goes away.
    tokio::spawn(async move {
        let _pass = pass;
        run(&state, headers, client, caller, device, approval, values).await
    })
    .await
    .unwrap_or(Err(Fault::Unavailable))
}

/// Records the approval, which only one caller can, then takes the request
/// and runs it if its turn is still there.
async fn run(
    state: &AppState,
    headers: HeaderMap,
    client: ClientAddr,
    caller: Caller,
    device: i64,
    approval: i64,
    values: Map<String, Value>,
) -> Result<Response, Fault> {
    state.chat.approve_management(device, approval).await?;
    let context = caller.context(state);
    let Some(Waiting { plan, reply, .. }) = state.events.manage().take(approval) else {
        // The call ended between the approval and here.
        super::record(&context, device, approval, Err(Fault::Conflict)).await?;
        return Err(Fault::Conflict);
    };
    let (completion, ended) = plan.signs_in().then(oneshot::channel).unzip();
    let ran = async {
        live(&context, device).await?;
        if let Some(deleted) = own_deletion(state, device, caller, &plan).await {
            return deleted;
        }
        // Bounded by the operation's own time limit.
        plan.run(
            state.clone(),
            headers,
            Some(client),
            Value::Object(values),
            completion,
        )
        .await
    }
    .await;
    let (outcome, response) = match (ran, ended) {
        (Ok((_, response)), Some(ended)) => {
            // The call logs how the sign-in ended. Without it the device can
            // still finish what it started.
            if reply.send(Ran::SigningIn(ended)).is_err() {
                log(&context, device, approval, &Err(Fault::Conflict)).await;
            }
            return Ok(response);
        }
        (Ok((_, response)), None) if plan.op() == LOCAL => {
            // Kept before the call or the page learns of it, so neither the
            // call's end nor the page's answer can come too early.
            let (done, page) = oneshot::channel();
            let pending = state.events.manage();
            pending.apply(approval, Applying { device, done });
            if reply.send(Ran::Applying(page)).is_ok() {
                return Ok(response);
            }
            pending.forget(approval);
            log(&context, device, approval, &Err(Fault::Conflict)).await;
            return Err(Fault::Conflict);
        }
        (Ok((answer, response)), None) => (Ok(told(&answer)), Ok(response)),
        (Err(fault), _) => (Err(fault), Err(fault)),
    };
    log(&context, device, approval, &outcome).await;
    // The turn may have ended meanwhile.
    let _ = reply.send(Ran::Done(outcome));
    response
}

/// `answer` as the agent gets it. The request already ran, so an answer
/// that is too long or looks like it carries a credential is cut or
/// withheld, never turned into a failure.
fn told(answer: &Value) -> String {
    let text = answer.to_string();
    if guard::check(&text).is_err() || documents::guarded(answer).is_err() {
        return json!({"ok": true, "withheld": true}).to_string();
    }
    if text.len() <= MAX_DOC_ANSWER {
        return text;
    }
    json!({
        "ok": true,
        "truncated": true,
        "bytes": text.len(),
        "partial": super::cut(&text, MAX_DOC_ANSWER - CUT_MARKS),
    })
    .to_string()
}
