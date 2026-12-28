//! Private `/secrets` calls. A device sends a decision straight to the waiting
//! call, never via the log. The workspace registry holds only form metadata and
//! a single-use sender. Dropping the turn drops the registration and receiver.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Extension;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::oneshot;
use tokio::time::{self, Instant};
use zeroize::Zeroize;

use super::{Context, DECISION_POLL, Focus, MAX_JSON_ACTION, schedule, turn_runs};
use crate::ai::compact::private_chat;
use crate::auth::Auth;
use crate::config::ApprovalMode;
use crate::documents::Unique;
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::settings::{self, present};
use crate::vault::{self, Field, Item, Values, passkey};
use crate::{Fault, api, documents, guard};

const WAIT: Duration = Duration::from_secs(300);
const MAX_PENDING: usize = 32;

#[derive(Clone, Copy, Serialize)]
struct Caller {
    session: i64,
    bot: i64,
    turn: i64,
    device: i64,
    epoch: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    User,
    Schedule,
}

impl Caller {
    fn new(context: &Context<'_>, epoch: i64) -> Self {
        Self {
            session: context.session,
            bot: context.bot,
            turn: context.turn,
            device: context.device,
            epoch,
        }
    }

    async fn lock(&self, tx: &mut Transaction<'_, Postgres>, device: i64) -> Result<(), Fault> {
        schedule::lock_devices(tx, &[self.device, device]).await?;
        vault::require_unlocked(tx, self.epoch).await
    }

    /// The cause belongs to the same device and session; delegated work,
    /// check backs and other automatic events are not scheduled prompts.
    async fn lock_turn(&self, tx: &mut Transaction<'_, Postgres>) -> Result<Source, Fault> {
        turn_runs(&mut **tx, self.session, self.bot, self.turn).await?;
        // An empty link means the immediately preceding event of this
        // chat, not an implicit user or any earlier message by that user.
        let cause: Option<String> = sqlx::query_scalar(concat!(
            "SELECT u.kind FROM croffle.sessions s \
             JOIN croffle.events t ON t.session_id = s.id \
             JOIN croffle.events u ON u.session_id = s.id AND u.bot_id = t.bot_id \
               AND u.cursor < t.cursor AND u.actor_id = t.actor_id \
               AND u.cursor = CASE WHEN t.text = '' THEN ( \
                    SELECT max(e.cursor) FROM croffle.events e \
                    WHERE e.session_id = s.id AND e.cursor < t.cursor) \
                 WHEN t.text !~ '^[1-9][0-9]{0,18}$' THEN NULL \
                 WHEN t.text::numeric <= 9223372036854775807 THEN t.text::bigint END \
             WHERE ",
            private_chat!(),
            " AND s.bot_id = $2 AND s.ai_turn = $3 \
               AND s.parallel_turns = '{}' AND s.lease_expires > clock_timestamp() \
               AND t.cursor = $3 AND t.actor_id = $4 AND t.kind = 'ai_started' AND t.bot_id = $2 \
               AND (u.kind = 'user' OR (t.text <> '' AND u.kind = 'scheduled'))"
        ))
        .bind(self.session)
        .bind(self.bot)
        .bind(self.turn)
        .bind(self.device)
        .fetch_optional(&mut **tx)
        .await?;
        match cause.as_deref() {
            Some("user") => Ok(Source::User),
            Some("scheduled") => Ok(Source::Schedule),
            _ => Err(Fault::Forbidden),
        }
    }

    async fn live(&self, pool: &PgPool, device: i64) -> Result<Source, Fault> {
        Auth::new(pool.clone()).active().await?;
        let mut tx = pool.begin().await?;
        self.lock(&mut tx, device).await?;
        let source = self.lock_turn(&mut tx).await?;
        tx.commit().await?;
        Ok(source)
    }
}

/// A protected default profile has the same private-turn boundary as
/// secure forms, even when the bot is only looking at the page.
pub(super) async fn private_browser(
    context: &Context<'_>,
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    epoch: i64,
) -> Result<(), Fault> {
    let caller = Caller::new(context, epoch);
    caller.lock(tx, device).await?;
    caller.lock_turn(tx).await.map(drop)
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Search {
        origin: String,
    },
    Request {
        origin: String,
        title: String,
        fields: Vec<Input>,
        #[serde(default)]
        allow_save: bool,
        #[serde(default, deserialize_with = "present")]
        item_id: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    id: String,
    label: String,
    kind: String,
    target: String,
}

#[derive(Serialize)]
struct Form {
    caller: Caller,
    origin: String,
    title: String,
    fields: Vec<Field>,
    targets: Vec<String>,
    allow_save: bool,
    item_id: Option<String>,
}

impl Form {
    fn new(
        caller: Caller,
        origin: String,
        title: String,
        inputs: Vec<Input>,
        allow_save: bool,
        item_id: Option<String>,
    ) -> Result<Self, Fault> {
        if title.trim() != title
            || title.is_empty()
            || title.chars().count() > 120
            || title.chars().any(char::is_control)
            || (item_id.is_some() && allow_save)
        {
            return Err(Fault::Invalid);
        }
        vault::validate_origin(&origin)?;
        let mut fields = Vec::with_capacity(inputs.len());
        let mut targets = Vec::with_capacity(inputs.len());
        for Input {
            id,
            label,
            kind,
            target,
        } in inputs
        {
            if kind == "file"
                || target.is_empty()
                || target.len() > 128
                || targets.contains(&target)
                || target.chars().any(|c| c.is_control() || c.is_whitespace())
            {
                return Err(Fault::Invalid);
            }
            fields.push(Field { id, label, kind });
            targets.push(target);
        }
        vault::validate_fields(&fields)?;
        let allow_save = allow_save && fields.iter().any(|field| field.kind != "otp");
        Ok(Self {
            caller,
            origin,
            title,
            fields,
            targets,
            allow_save,
            item_id,
        })
    }

    fn matches(&self, item: &Item) -> bool {
        self.item_id.as_ref().is_none_or(|id| *id == item.id)
            && vault::permitted(item, &self.fields, false)
    }

    fn automatic(&self, item: &Item) -> bool {
        self.item_id.as_ref() == Some(&item.id)
            && vault::permitted(item, &self.fields, true)
            && self
                .fields
                .iter()
                .zip(&self.targets)
                .all(|(field, target)| field.id == *target)
    }

    async fn items(&self, pool: &PgPool) -> Result<Vec<Item>, Fault> {
        let mut items =
            vault::eligible(pool, self.caller.bot, &self.origin, self.caller.epoch).await?;
        items.retain(|item| self.matches(item));
        Ok(items)
    }
}

struct Inputs(Vec<(String, String)>);

impl Drop for Inputs {
    fn drop(&mut self) {
        for (_, value) in &mut self.0 {
            value.zeroize();
        }
    }
}

enum Decision {
    Enter { values: Values, save: bool },
    Use(String),
}

enum Permission {
    Automatic(Source),
    Interactive {
        approval: passkey::Approval,
        deadline: Instant,
    },
}

struct Submission {
    device: i64,
    decision: Decision,
    permission: Permission,
}

enum Reply {
    Cancel,
    Submit(Submission),
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Answer {
    Cancel {
        id: String,
    },
    Submit {
        id: String,
        #[serde(default, deserialize_with = "present")]
        values: Option<Values>,
        #[serde(default, deserialize_with = "present")]
        item_id: Option<String>,
        #[serde(default)]
        save: bool,
        #[serde(default)]
        once: bool,
        #[serde(default, deserialize_with = "present")]
        passkey: Option<Box<passkey::Assertion>>,
    },
}

impl Form {
    fn choice(&self, item: Option<&str>, save: bool, once: bool) -> Result<(), Fault> {
        if once != item.is_some()
            || (save && (!self.allow_save || item.is_some()))
            || self
                .item_id
                .as_deref()
                .is_some_and(|fixed| item != Some(fixed))
        {
            return Err(Fault::Invalid);
        }
        Ok(())
    }

    async fn check_item(&self, pool: &PgPool, selected: Option<&str>) -> Result<(), Fault> {
        if let Some(id) = selected
            && !self.items(pool).await?.iter().any(|item| item.id == id)
        {
            return Err(Fault::Invalid);
        }
        Ok(())
    }

    fn decision(
        &self,
        values: Option<Values>,
        item_id: Option<String>,
        save: bool,
        once: bool,
    ) -> Result<Decision, Fault> {
        self.choice(item_id.as_deref(), save, once)?;
        match (values, item_id) {
            (Some(values), None) => {
                values.check(&self.fields, vault::MAX_TOTAL)?;
                Ok(Decision::Enter { values, save })
            }
            (None, Some(id)) => Ok(Decision::Use(id)),
            _ => Err(Fault::Invalid),
        }
    }
}

struct Card {
    id: String,
    form: Arc<Form>,
    request: [u8; 32],
    deadline: Instant,
}

impl Card {
    fn target(&self, item: Option<&str>, save: bool, once: bool) -> Result<[u8; 32], Fault> {
        passkey::digest((self.request, item, save, once))
    }
}

struct Waiting {
    card: Arc<Card>,
    send: oneshot::Sender<Reply>,
}

#[derive(Clone, Default)]
pub(crate) struct Pending(Arc<Mutex<Vec<Waiting>>>);

struct Registration<'a> {
    pending: &'a Pending,
    card: Arc<Card>,
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.pending
            .lock()
            .retain(|entry| !Arc::ptr_eq(&entry.card, &self.card));
    }
}

impl Pending {
    /// Dropping the senders wakes all waiters. Already-claimed answers
    /// and requests on other workers still have to pass their epoch gates.
    pub(crate) fn cancel_all(&self) {
        self.lock().clear();
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Waiting>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn open(
        &self,
        form: Arc<Form>,
        binding: &str,
        send: oneshot::Sender<Reply>,
    ) -> Result<Registration<'_>, Fault> {
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| Fault::Unavailable)?;
        let id = hex::encode(random);
        let card = Arc::new(Card {
            request: passkey::digest((&id, form.as_ref(), binding))?,
            id,
            form,
            deadline: Instant::now() + WAIT,
        });
        let mut entries = self.lock();
        if entries.len() >= MAX_PENDING {
            return Err(Fault::Limited);
        }
        if entries.iter().any(|entry| {
            entry.card.form.caller.turn == card.form.caller.turn || entry.card.id == card.id
        }) {
            return Err(Fault::Conflict);
        }
        entries.push(Waiting {
            card: card.clone(),
            send,
        });
        Ok(Registration {
            pending: self,
            card,
        })
    }

    fn find(&self, id: &str) -> Result<Arc<Card>, Fault> {
        self.lock()
            .iter()
            .find(|entry| entry.card.id == id && Instant::now() < entry.card.deadline)
            .map(|entry| entry.card.clone())
            .ok_or(Fault::Conflict)
    }

    fn claim(&self, card: &Arc<Card>) -> Result<oneshot::Sender<Reply>, Fault> {
        let mut entries = self.lock();
        let index = entries
            .iter()
            .position(|entry| Arc::ptr_eq(&entry.card, card) && Instant::now() < card.deadline)
            .ok_or(Fault::Conflict)?;
        Ok(entries.swap_remove(index).send)
    }

    async fn wait(
        &self,
        pool: &PgPool,
        form: Arc<Form>,
        binding: &str,
    ) -> Result<Option<Reply>, Fault> {
        let (sender, mut receiver) = oneshot::channel();
        let caller = form.caller;
        // Publish under the epoch lock so a concurrent emergency lock
        // either blocks registration or sees it in cancel_all().
        let mut tx = pool.begin().await?;
        caller.lock(&mut tx, caller.device).await?;
        if caller.lock_turn(&mut tx).await? != Source::User {
            return Err(Fault::Forbidden);
        }
        let registration = self.open(form, binding, sender)?;
        tx.commit().await?;
        loop {
            tokio::select! {
                biased;
                answer = &mut receiver => return answer.map(Some).map_err(|_| Fault::Conflict),
                () = time::sleep_until(registration.card.deadline) => return Ok(None),
                () = time::sleep(DECISION_POLL) => {
                    if caller.live(pool, caller.device).await? != Source::User {
                        return Err(Fault::Forbidden);
                    }
                }
            }
        }
    }
}

pub(crate) async fn pending_digest(
    state: &AppState,
    device_id: i64,
    id: &str,
    origin: &str,
    item: Option<&str>,
    save: bool,
    once: bool,
) -> Result<[u8; 32], Fault> {
    let pending = state.events.secret_input();
    let card = pending.find(id)?;
    let form = &card.form;
    if form.origin != origin || form.caller.live(&state.pool, device_id).await? != Source::User {
        return Err(Fault::Forbidden);
    }
    form.choice(item, save, once)?;
    form.check_item(&state.pool, item).await?;
    if !Arc::ptr_eq(&card, &pending.find(id)?) {
        return Err(Fault::Conflict);
    }
    card.target(item, save, once)
}

#[derive(Serialize)]
struct Targeted<'a> {
    #[serde(flatten)]
    field: &'a Field,
    target: &'a str,
}

#[derive(Serialize)]
struct View<'a> {
    id: &'a str,
    session: i64,
    bot: i64,
    title: &'a str,
    origin: &'a str,
    fields: Vec<Targeted<'a>>,
    allow_save: bool,
    item_id: Option<&'a str>,
    items: Vec<Item>,
}

#[derive(Serialize)]
struct Listing<'a> {
    requests: Vec<View<'a>>,
}

async fn list(state: &AppState, device: i64) -> Result<Response, Fault> {
    let pending = state.events.secret_input();
    let cards: Vec<_> = pending
        .lock()
        .iter()
        .map(|entry| entry.card.clone())
        .collect();
    let mut requests = Vec::new();
    for card in &cards {
        let form = &card.form;
        match form.caller.live(&state.pool, device).await {
            Ok(Source::User) => {}
            Err(Fault::Conflict | Fault::Forbidden | Fault::Unauthorized)
            | Ok(Source::Schedule) => continue,
            Err(fault) => return Err(fault),
        }
        let mut items = match form.items(&state.pool).await {
            Ok(items) => items,
            Err(Fault::Conflict | Fault::Forbidden) => continue,
            Err(fault) => return Err(fault),
        };
        if pending.find(&card.id).is_err() {
            continue;
        }
        // Prefer the narrowest match, never choose an account for the user.
        items.sort_by_key(|item| item.fields.len());
        let fields: Vec<_> = form
            .fields
            .iter()
            .zip(&form.targets)
            .map(|(field, target)| Targeted { field, target })
            .collect();
        requests.push(View {
            id: &card.id,
            session: form.caller.session,
            bot: form.caller.bot,
            title: &form.title,
            origin: &form.origin,
            fields,
            allow_save: form.allow_save,
            item_id: form.item_id.as_deref(),
            items,
        });
    }
    Ok(api::respond(StatusCode::OK, &Listing { requests }))
}

pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let device = match api::device(&state, &headers).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    list(&state, device).await.unwrap_or_else(http::fault)
}

pub(crate) async fn post(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let rp = passkey::browser_origin(request.headers(), &client);
    let body: Answer = match api::read_json_within(request, vault::MAX_BYTES).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let claimed = async {
        let pending = state.events.secret_input();
        let (card, submission) = match body {
            Answer::Cancel { id } => (pending.find(&id)?, None),
            Answer::Submit {
                id,
                values,
                item_id,
                save,
                once,
                passkey,
            } => {
                let card = pending.find(&id)?;
                let form = &card.form;
                let target = card.target(item_id.as_deref(), save, once)?;
                let decision = form.decision(values, item_id, save, once)?;
                if let Decision::Use(item) = &decision {
                    form.check_item(&state.pool, Some(item)).await?;
                }
                (card, Some((decision, target, passkey)))
            }
        };
        let mut tx = state.pool.begin().await?;
        card.form.caller.lock(&mut tx, device).await?;
        let reply = if let Some((decision, target, proof)) = submission {
            let approval = passkey::verify(
                &state.passkeys,
                &mut tx,
                device,
                rp,
                target,
                proof.map(|proof| *proof),
            )
            .await?;
            Reply::Submit(Submission {
                device,
                decision,
                permission: Permission::Interactive {
                    approval,
                    deadline: card.deadline,
                },
            })
        } else {
            Reply::Cancel
        };
        if card.form.caller.lock_turn(&mut tx).await? != Source::User {
            return Err(Fault::Forbidden);
        }
        // Claim while enrollment, both devices and the live session are
        // locked. A rollback releases no values, even to the waiting call.
        let sender = pending.claim(&card)?;
        tx.commit().await?;
        if Instant::now() >= card.deadline {
            return Err(Fault::Conflict);
        }
        sender.send(reply).map_err(|_| Fault::Conflict)
    }
    .await;
    match claimed {
        Ok(()) => api::respond(StatusCode::OK, &json!({"ok":true})),
        Err(fault) => http::fault(fault),
    }
}

async fn can_auto(context: &Context<'_>) -> Result<bool, Fault> {
    Ok(context.approvals().await?.computer == ApprovalMode::Auto)
}

async fn search(
    context: &Context<'_>,
    caller: Caller,
    source: Source,
    origin: &str,
) -> Result<String, Fault> {
    vault::validate_origin(origin)?;
    if source == Source::Schedule && !can_auto(context).await? {
        return Err(Fault::Forbidden);
    }
    let items = vault::eligible(context.pool, caller.bot, origin, caller.epoch).await?;
    let mut result = Vec::new();
    for item in items {
        if source == Source::Schedule && item.approval != "auto" {
            continue;
        }
        result.push(
            json!({"id":item.id,"name":item.name,"fields":item.fields,"approval":item.approval}),
        );
    }
    super::answer(json!({"items":result}))
}

async fn submit(
    context: &Context<'_>,
    focus: &Focus,
    form: &Form,
    binding: &str,
    submission: Submission,
    dispatched: &mut Option<i64>,
) -> Result<(), Fault> {
    let Submission {
        device,
        decision,
        permission,
    } = submission;
    let pool = context.pool;
    let bot = context.bot;
    let expected = match &permission {
        Permission::Automatic(source) => *source,
        Permission::Interactive { deadline, .. } => {
            if Instant::now() >= *deadline {
                return Err(Fault::Conflict);
            }
            Source::User
        }
    };
    if form.caller.live(pool, device).await? != expected {
        return Err(Fault::Forbidden);
    }
    let automatic = matches!(permission, Permission::Automatic(_));
    let (mut values, save, item) = match decision {
        Decision::Enter { values, save } => (values, save, None),
        Decision::Use(id) => {
            if !context.nodes.default_browser().await {
                return Err(Fault::Unavailable);
            }
            let values = if automatic {
                vault::resolve_auto(
                    pool,
                    context.nodes,
                    (device, form.caller.epoch),
                    bot,
                    &form.origin,
                    &id,
                    &form.fields,
                )
                .await?
            } else {
                vault::resolve(
                    pool,
                    context.nodes,
                    (device, form.caller.epoch),
                    bot,
                    &form.origin,
                    &id,
                    &form.fields,
                )
                .await?
            };
            let values = Values(values);
            values.check(&form.fields, vault::MAX_TOTAL)?;
            (values, false, Some(id))
        }
    };
    let mut inputs = Inputs(Vec::with_capacity(form.fields.len()));
    for (field, target) in form.fields.iter().zip(&form.targets) {
        let value = values.0.get_mut(&field.id).ok_or(Fault::Invalid)?;
        inputs.0.push((target.clone(), std::mem::take(value)));
    }
    // Commit profile protection separately: a lost response or rollback
    // after enqueue must never make a signed-in profile public again.
    let permit = context
        .nodes
        .protect_browser(pool, bot, form.caller.epoch)
        .await?;
    // Nothing is locked across provider I/O. Reauthorize after it and keep
    // the relevant rows locked through dispatch, not the browser's response.
    Auth::new(pool.clone()).active().await?;
    let mut tx = pool.begin().await?;
    if automatic {
        settings::lock_learning(&mut tx, bot).await?;
        if settings::approvals_in(&mut tx, bot, context.approval_mode)
            .await?
            .computer
            != ApprovalMode::Auto
        {
            return Err(Fault::Forbidden);
        }
    }
    schedule::lock_devices(&mut tx, &[form.caller.device, device]).await?;
    let expires_at = match item {
        Some(id) => vault::recheck(&mut tx, &id).await?,
        None => None,
    };
    vault::require_unlocked(&mut tx, form.caller.epoch).await?;
    if let Permission::Interactive { approval, .. } = &permission {
        approval.recheck(&mut tx).await?;
    }
    // Roll back the use alert if the turn ended, the grant expired or
    // the browser couldn't accept the request.
    let position = vault::dispatch(&mut tx, bot, &form.origin, automatic).await?;
    if form.caller.lock_turn(&mut tx).await? != expected {
        return Err(Fault::Forbidden);
    }
    vault::check_expiry(expires_at)?;
    if let Permission::Interactive { deadline, .. } = &permission
        && Instant::now() >= *deadline
    {
        return Err(Fault::Conflict);
    }
    focus.submitted_form();
    let (written, sent) = oneshot::channel();
    let submitted = context.nodes.dispatch_secrets(
        permit,
        device,
        &form.origin,
        binding,
        &inputs.0,
        written,
    )?;
    // The socket task can outlive the turn. Its authorization must, too:
    // hold the locks until the entire call is written, and only then
    // commit its alert. Never wait for the browser response with a DB lock.
    tokio::spawn(async move {
        sent.await.map_err(|_| Fault::Unavailable)?;
        tx.commit().await.map_err(Fault::from)
    })
    .await
    .map_err(|_| Fault::Unavailable)??;
    *dispatched = Some(position);
    submitted.await?;
    if save && let Permission::Interactive { approval, .. } = &permission {
        form.caller.live(pool, device).await?;
        for (field, (_, value)) in form.fields.iter().zip(inputs.0.iter_mut()) {
            *values.0.get_mut(&field.id).ok_or(Fault::Invalid)? = std::mem::take(value);
        }
        vault::save_input(
            pool,
            (device, form.caller.epoch, approval),
            bot,
            &form.origin,
            &form.title,
            &form.fields,
            &values.0,
        )
        .await?;
    }
    Ok(())
}

async fn request(
    context: &Context<'_>,
    focus: &Focus,
    source: Source,
    form: Arc<Form>,
    dispatched: &mut Option<i64>,
) -> Result<&'static str, Fault> {
    let auto = if let Some(id) = &form.item_id {
        let items = form.items(context.pool).await?;
        let item = items.first().ok_or(Fault::Forbidden)?;
        (form.automatic(item) && can_auto(context).await?).then(|| Decision::Use(id.clone()))
    } else {
        None
    };
    if auto.is_none() && source == Source::Schedule {
        return Err(Fault::Forbidden);
    }
    let binding = focus.take_form(&form.origin, &form.targets, form.caller.epoch)?;
    let submission = match auto {
        Some(decision) => Submission {
            device: context.device,
            decision,
            permission: Permission::Automatic(source),
        },
        None => {
            if !context.nodes.default_browser().await {
                return Err(Fault::Unavailable);
            }
            match context
                .events
                .secret_input()
                .wait(context.pool, form.clone(), &binding)
                .await?
            {
                Some(Reply::Cancel) => return Ok("cancelled"),
                None => return Ok("expired"),
                Some(Reply::Submit(submission)) => submission,
            }
        }
    };
    // Neither provider failures nor browser output ever cross the tool boundary.
    Ok(
        if submit(context, focus, &form, &binding, submission, dispatched)
            .await
            .is_ok()
        {
            "submitted"
        } else {
            "failed"
        },
    )
}

pub(super) async fn execute(
    context: &Context<'_>,
    focus: &Focus,
    body: &str,
) -> Result<String, Fault> {
    if body.len() > MAX_JSON_ACTION {
        return Err(Fault::Invalid);
    }
    guard::check(body)?;
    let Unique(value) = serde_json::from_str(body).map_err(|_| Fault::Invalid)?;
    documents::guarded(&value)?;
    if value
        .get("fields")
        .and_then(Value::as_array)
        .is_some_and(|fields| fields.iter().any(|field| !field.is_object()))
    {
        return Err(Fault::Invalid);
    }
    let caller = Caller::new(context, vault::unlocked(context.pool).await?);
    let source = caller.live(context.pool, context.device).await?;
    let form = match super::parse(value)? {
        Action::Search { origin } => return search(context, caller, source, &origin).await,
        Action::Request {
            origin,
            title,
            fields,
            allow_save,
            item_id,
        } => Arc::new(Form::new(
            caller, origin, title, fields, allow_save, item_id,
        )?),
    };
    let mut dispatched = None;
    let outcome = request(context, focus, source, form.clone(), &mut dispatched).await;
    let status = outcome.unwrap_or("denied");
    if let Some(position) = dispatched {
        vault::finish_dispatch(context.pool, position, status).await?;
    } else {
        vault::audit(context.pool, caller.bot, &form.origin, status).await?;
    }
    super::answer(json!({"status": outcome?}))
}

#[cfg(test)]
mod tests;
