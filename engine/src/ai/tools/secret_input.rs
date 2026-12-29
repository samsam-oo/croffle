//! Private `/secrets` calls. A device sends a decision straight to the waiting
//! call, never via the log. The workspace registry holds only form metadata and
//! a single-use sender. Dropping the turn drops the registration and receiver.
//! An answer counts for its own step, and for later ones of the same sign-in
//! only if the user said so ([`next_steps`]).
//!
//! An answer to a person in a channel conversation runs as a private user
//! turn does, up to where that one would show a form: nobody is asked there,
//! so it is `Forbidden` and nothing is left pending.

use std::collections::{HashMap, hash_map::Entry};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::oneshot;
use tokio::time::{self, Instant};
use zeroize::Zeroize;

use super::focus::{DirectTarget, FormBinding};
use super::schedule::channel_person;
use super::{Context, DECISION_POLL, Focus, MAX_JSON_ACTION, schedule, turn_runs};
use crate::ai::compact::private_chat;
use crate::auth::Auth;
use crate::config::ApprovalMode;
use crate::documents::Unique;
use crate::http::{self, AppState};
use crate::nodes::Hub;
use crate::nodes::browser::Secrets;
use crate::settings::{self, present};
use crate::vault::trust::{self, Site};
use crate::vault::{self, Field, Item, Names, Role, Values};
use crate::{Fault, api, documents, guard};

mod desktop;
mod login;
mod next_steps;
mod plain;

use next_steps::{Approval, Approvals};

const WAIT: Duration = Duration::from_secs(300);
const MAX_PENDING: usize = 32;

#[derive(Clone, Copy)]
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
    /// A person's message in a channel conversation, where no form can open.
    Channel,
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
        // Only the turns of the same batch may lie between, in a direct chat
        // those of guests. In a group the user's message is stored for the
        // first bot it went to.
        let cause: Option<String> = sqlx::query_scalar(concat!(
            "SELECT u.kind FROM croffle.sessions s \
             JOIN croffle.events t ON t.session_id = s.id \
             JOIN croffle.events u ON u.session_id = s.id \
               AND (u.bot_id = t.bot_id OR u.kind = 'user' AND s.members <> '{}') \
               AND u.cursor < t.cursor AND u.actor_id = t.actor_id \
               AND u.cursor = CASE WHEN t.text = '' THEN ( \
                    SELECT max(e.cursor) FROM croffle.events e \
                    WHERE e.session_id = s.id AND e.cursor < t.cursor \
                      AND e.cursor <> s.ai_turn AND e.cursor <> ALL (s.parallel_turns)) \
                 WHEN t.text !~ '^[1-9][0-9]{0,18}$' THEN NULL \
                 WHEN t.text::numeric <= 9223372036854775807 THEN t.text::bigint END \
             WHERE s.id = $1 AND ",
            private_chat!(member "$2"),
            " AND $3 = ANY (s.ai_turn || s.parallel_turns) \
               AND s.lease_expires > clock_timestamp() \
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
            _ if self.answers_channel(tx).await? => Ok(Source::Channel),
            _ => Err(Fault::Forbidden),
        }
    }

    /// Whether the turn, live as above, answers a person's message in a
    /// channel conversation. No event links them: messages that came
    /// meanwhile and an earlier run of the same answer may lie between.
    async fn answers_channel(&self, tx: &mut Transaction<'_, Postgres>) -> Result<bool, Fault> {
        Ok(sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 FROM croffle.sessions s \
             JOIN croffle.events t ON t.session_id = s.id AND t.cursor = s.ai_turn \
             WHERE s.id = $1 AND s.bot_id = $2 AND s.ai_turn = $3 \
               AND s.parallel_turns = '{}' AND s.lease_expires > clock_timestamp() \
               AND t.actor_id = $4 AND ",
            channel_person!(),
            ")"
        ))
        .bind(self.session)
        .bind(self.bot)
        .bind(self.turn)
        .bind(self.device)
        .fetch_one(&mut **tx)
        .await?)
    }

    async fn live(&self, pool: &PgPool, device: i64) -> Result<Source, Fault> {
        Auth::new(pool.clone()).active().await?;
        let mut tx = pool.begin().await?;
        self.lock(&mut tx, device).await?;
        let source = self.lock_turn(&mut tx).await?;
        tx.commit().await?;
        Ok(source)
    }

    /// Each pending choice is pinned to one connection revision. Recheck its
    /// grants once per revision, never contacting a reader during polling.
    async fn visible<'a>(
        &self,
        pool: &PgPool,
        device: i64,
        logins: &'a vault::Logins,
    ) -> Result<Vec<&'a Item>, Fault> {
        Auth::new(pool.clone()).active().await?;
        let mut tx = pool.begin().await?;
        schedule::lock_devices(&mut tx, &[self.device, device]).await?;
        let mut allowed = HashMap::new();
        let mut items = Vec::new();
        for login in &logins.entries {
            let revision = login.item.provider.as_deref().ok_or(Fault::Unavailable)?;
            let granted = match allowed.entry(revision) {
                Entry::Occupied(entry) => *entry.get(),
                Entry::Vacant(entry) => {
                    let granted = match login.recheck(&mut tx, self.bot).await {
                        Ok(()) => true,
                        Err(Fault::Conflict | Fault::Forbidden | Fault::Unauthorized) => false,
                        Err(fault) => return Err(fault),
                    };
                    *entry.insert(granted)
                }
            };
            if granted {
                items.push(&login.item);
            }
        }
        vault::require_unlocked(&mut tx, self.epoch).await?;
        if self.lock_turn(&mut tx).await? == Source::Schedule {
            return Err(Fault::Forbidden);
        }
        tx.commit().await?;
        Ok(items)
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
    Catalog {
        #[serde(default, deserialize_with = "present")]
        provider_id: Option<String>,
        #[serde(default, deserialize_with = "present")]
        vault: Option<String>,
        #[serde(default, deserialize_with = "present")]
        item: Option<String>,
        #[serde(default)]
        query: String,
        #[serde(default)]
        offset: usize,
    },
    Search {
        origin: String,
        #[serde(default)]
        query: String,
    },
    /// Answers the values of a saved item that are no secrets.
    Read {
        origin: String,
        item_id: String,
    },
    Request {
        origin: String,
        title: String,
        fields: Vec<Input>,
        #[serde(default)]
        allow_save: bool,
        #[serde(default)]
        choose_login: bool,
        #[serde(default, deserialize_with = "present")]
        account: Option<String>,
        #[serde(default, deserialize_with = "present")]
        item_id: Option<String>,
    },
    /// Signs in on the page that is open, whose fields the engine finds.
    Login {
        #[serde(default)]
        choose_login: bool,
        #[serde(default, deserialize_with = "present")]
        account: Option<String>,
    },
    DesktopItems {
        #[serde(default)]
        query: String,
    },
    TypeDesktop(desktop::Typing),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    id: String,
    label: String,
    kind: String,
    target: String,
}

struct Form {
    caller: Caller,
    origin: String,
    title: String,
    fields: Vec<Field>,
    targets: Vec<String>,
    allow_save: bool,
    /// The email or username the bot proposes to sign in with. The user
    /// decides on the card, unless they already trust that login here.
    account: Option<String>,
    item_id: Option<String>,
    /// The browser may also submit the direct inputs it fills. Only for a
    /// service that offered it with the snapshot.
    submits: bool,
    /// When it was asked for. Whatever says that a login is missing must
    /// have been looked up since.
    began: Instant,
}

/// Whether `account` is the whole account, or the whole name, in the shown
/// name of a login.
fn names(login: &str, account: &str) -> bool {
    login
        .to_lowercase()
        .strip_suffix(&account.to_lowercase())
        .is_some_and(|title| title.is_empty() || title.ends_with(" · "))
}

fn live_id(id: &str) -> bool {
    id.split_once(':')
        .is_some_and(|(kind, _)| croffle_provider::is_live(kind))
}

impl Form {
    fn new(
        caller: Caller,
        origin: String,
        title: String,
        inputs: Vec<Input>,
        allow_save: bool,
        account: Option<String>,
        item_id: Option<String>,
    ) -> Result<Self, Fault> {
        if title.trim() != title
            || title.is_empty()
            || title.chars().count() > 120
            || title.chars().any(char::is_control)
            || item_id
                .as_ref()
                .is_some_and(|id| allow_save || account.is_some() || live_id(id))
            || account.as_ref().is_some_and(|account| {
                account.trim() != account
                    || !(1..=200).contains(&account.chars().count())
                    || account.chars().any(char::is_control)
            })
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
            account,
            item_id,
            submits: false,
            began: Instant::now(),
        })
    }

    fn matches(&self, item: &Item) -> bool {
        self.item_id.as_ref().is_none_or(|id| *id == item.id)
            && vault::permitted(item, &self.fields, false)
    }

    fn bind(&self, focus: &Focus) -> Result<FormBinding, Fault> {
        let targets = self
            .targets
            .iter()
            .zip(&self.fields)
            .map(|(target, field)| (target.as_str(), field.kind.as_str()));
        focus.take_form(&self.origin, targets, self.caller.epoch)
    }

    fn automatic_saved(&self, item: &Item, bound: &FormBinding) -> bool {
        if !bound.password_safe
            || self.item_id.as_ref().is_some_and(|id| *id != item.id)
            || !vault::permitted(item, &self.fields, true)
        {
            return false;
        }
        // A POST target is the unique HTML name. A direct target is only
        // an ordinal: never take its name or type from the bot's request.
        if bound.direct.is_empty() {
            self.fields
                .iter()
                .zip(&self.targets)
                .all(|(field, target)| field.id == *target)
        } else {
            bound.compatible
                && self
                    .fields
                    .iter()
                    .zip(&bound.direct)
                    .all(|(field, input)| input.name.as_deref() == Some(field.id.as_str()))
        }
    }

    /// Whether any proposed account is the one this record's login has.
    fn proposes(&self, site: &Site) -> bool {
        self.account
            .as_ref()
            .is_none_or(|account| names(&site.name, account))
    }

    fn search<'a>(&'a self, device: i64, query: &'a str, names: Names) -> vault::Search<'a> {
        vault::Search {
            device,
            epoch: self.caller.epoch,
            bot: self.caller.bot,
            origin: &self.origin,
            fields: &self.fields,
            query,
            names,
        }
    }

    /// Whether an answer to this card may also count for the steps after
    /// it. Nothing follows a code.
    async fn offers_next_steps(
        &self,
        context: &Context<'_>,
        bound: &FormBinding,
    ) -> Result<bool, Fault> {
        Ok(self.item_id.is_none()
            && bound.compatible
            && !bound.direct.is_empty()
            && Role::all(&self.fields).is_some_and(|roles| !roles.contains(&Role::Otp))
            && can_auto(context).await?)
    }

    /// Takes the user's earlier approval in this chat, if it covers this step.
    async fn approval(
        &self,
        context: &Context<'_>,
        bound: &FormBinding,
    ) -> Result<Option<Approval>, Fault> {
        if self.item_id.is_some() || !bound.compatible || bound.direct.is_empty() {
            return Ok(None);
        }
        let Some(roles) = Role::all(&self.fields) else {
            return Ok(None);
        };
        if !can_auto(context).await? {
            return Ok(None);
        }
        let pending = context.events.secret_input();
        Ok(pending.approvals().take(self, &roles))
    }

    /// Only the user's earlier trust in the proposed account is worth asking
    /// readers for before the card opens.
    async fn trusts_account(
        &self,
        context: &Context<'_>,
        bound: &FormBinding,
    ) -> Result<bool, Fault> {
        if !bound.compatible || !can_auto(context).await? {
            return Ok(false);
        }
        let sites = trust::for_origin(context.pool, self.caller.bot, &self.origin).await?;
        Ok(matches!(sites.as_slice(), [site] if self.proposes(site)))
    }

    /// Count all choices, including Ask items, before testing automatic
    /// grants. Leave every live choice on the card if we need a decision.
    async fn automatic_login(
        &self,
        context: &Context<'_>,
        logins: &mut vault::Logins,
        bound: &FormBinding,
    ) -> Result<Option<(Selection, Permission)>, Fault> {
        if !bound.compatible
            || logins.kept
            || logins.unavailable
            || logins.entries.len() > 1
            || !can_auto(context).await?
        {
            return Ok(None);
        }
        let caller = self.caller;
        let mut sites = trust::for_origin(context.pool, caller.bot, &self.origin).await?;
        let mut saved = self.items(context.pool).await?;
        if let Some(site) = sites.pop() {
            // A second record is either another account or stale. Neither
            // it nor an exact match may be chosen over the trusted login.
            // Settle that before asking readers for other sites' logins.
            if !sites.is_empty()
                || !saved.is_empty()
                || !logins.entries.is_empty()
                || !self.proposes(&site)
            {
                return Ok(None);
            }
            let (saved, live) = vault::other_logins(
                context.pool,
                context.nodes,
                self.search(caller.device, &site.name, Names::Fresh),
            )
            .await?;
            return Ok(self
                .trusted_login(&site, saved, live, bound)
                .map(|selection| (selection, Permission::Trusted(Box::new(site)))));
        }
        // A sole match is no consent to the account the bot proposes.
        if self.account.is_some() {
            return Ok(None);
        }
        let selection = match (saved.len(), logins.entries.len()) {
            (1, 0) => saved
                .pop()
                .filter(|item| self.automatic_saved(item, bound))
                .map(|item| Selection::Saved(item.id)),
            (0, 1) => logins
                .entries
                .pop()
                .map(|login| Selection::Login(Box::new(login))),
            _ => None,
        };
        Ok(selection.map(|selection| (selection, Permission::Automatic)))
    }

    /// The one current login the record still names, from a complete list of
    /// those with its name.
    fn trusted_login(
        &self,
        site: &Site,
        mut saved: Vec<Item>,
        mut live: vault::Logins,
        bound: &FormBinding,
    ) -> Option<Selection> {
        if live.unavailable {
            return None;
        }
        saved.retain(|item| site.matches_saved(item));
        live.entries.retain(|login| site.matches_live(login));
        match (saved.len(), live.entries.len()) {
            (1, 0) => saved
                .pop()
                .filter(|item| self.automatic_saved(item, bound))
                .map(|Item { id, origin, .. }| Selection::OtherSaved { id, origin }),
            (0, 1) => live
                .entries
                .pop()
                .map(|login| Selection::Login(Box::new(login))),
            _ => None,
        }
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

enum Selection {
    Saved(String),
    OtherSaved { id: String, origin: String },
    Login(Box<vault::Login>),
}

impl Selection {
    fn login(logins: &[vault::Login], id: &str) -> Result<Self, Fault> {
        let login = logins
            .iter()
            .find(|login| login.item.id == id)
            .ok_or(Fault::Invalid)?;
        Ok(Self::Login(Box::new(login.clone())))
    }
}

enum Decision {
    Enter { values: Values, save: bool },
    Use(Selection),
}

enum Permission {
    Automatic,
    /// Earlier consent to use one login from another site at this origin.
    Trusted(Box<Site>),
    /// The user's choice at an earlier step of this sign-in.
    Approved {
        until: Instant,
    },
    Interactive {
        deadline: Instant,
        /// Set only by a paired device's separate choice to trust the site.
        remember: Option<Box<Site>>,
    },
}

struct Submission {
    device: i64,
    decision: Decision,
    permission: Permission,
    /// The browser also submits what it fills: under an automatic permission
    /// as the form says, else only if the user was told so.
    submits: bool,
    /// Kept for the steps after this one, once it is filled.
    next_steps: Option<Box<Approval>>,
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
    OtherLogins {
        id: String,
        #[serde(default)]
        query: String,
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
        direct: Option<bool>,
        /// Confirms a card that says the browser also submits. An app that
        /// doesn't know such cards leaves it out: then it only fills.
        #[serde(default, deserialize_with = "present")]
        submits: Option<bool>,
        #[serde(default, deserialize_with = "present")]
        other_site: Option<String>,
        #[serde(default, deserialize_with = "present")]
        trust_site: Option<bool>,
        /// Also for the next steps of this sign-in. Only on a card that
        /// offers it; an app that doesn't know it leaves it out.
        #[serde(default, deserialize_with = "present")]
        next_steps: Option<bool>,
    },
}

impl Form {
    fn decision(
        &self,
        logins: &[vault::Login],
        values: Option<Values>,
        item_id: Option<String>,
        save: bool,
        once: bool,
    ) -> Result<Decision, Fault> {
        if once != item_id.is_some()
            || (save && (!self.allow_save || item_id.is_some()))
            || (self.item_id.is_some() && self.item_id != item_id)
        {
            return Err(Fault::Invalid);
        }
        match (values, item_id) {
            (Some(values), None) => {
                values.check(&self.fields, vault::MAX_TOTAL)?;
                Ok(Decision::Enter { values, save })
            }
            (None, Some(id)) if live_id(&id) => Selection::login(logins, &id).map(Decision::Use),
            (None, Some(id)) => Ok(Decision::Use(Selection::Saved(id))),
            _ => Err(Fault::Invalid),
        }
    }
}

/// Choices found on the user's request: other sites' logins or, on a card
/// with a proposed account, live ones for its own origin. Only the device
/// that opened the latest list can use it. Keep the original saved metadata
/// with its immutable revision, never take it from the client.
struct OtherLogins {
    device: i64,
    saved: HashMap<String, Item>,
    live: Vec<vault::Login>,
}

impl OtherLogins {
    /// Only a login for the request's own origin goes without the user's
    /// confirmation of another site, and only another site's goes with it.
    fn select(&self, device: i64, id: String, other_site: bool) -> Result<Selection, Fault> {
        if device != self.device {
            return Err(Fault::Invalid);
        }
        if live_id(&id) {
            return match Selection::login(&self.live, &id)? {
                Selection::Login(login) if login.exact() == other_site => Err(Fault::Invalid),
                selection => Ok(selection),
            };
        }
        if !other_site {
            return Err(Fault::Invalid);
        }
        let origin = self.saved.get(&id).ok_or(Fault::Invalid)?.origin.clone();
        Ok(Selection::OtherSaved { id, origin })
    }

    /// Derive the record from the listed login. Refuses a saved item that
    /// still asks each time: trusting a site never changes its approval.
    fn trust(&self, selection: &Selection, form: &Form) -> Result<Site, Fault> {
        let bot = form.caller.bot;
        match selection {
            Selection::OtherSaved { id, .. } => {
                let item = self.saved.get(id).ok_or(Fault::Invalid)?;
                Site::saved(item, bot, &form.origin)
            }
            Selection::Login(login) => Site::live(login, bot, &form.origin),
            Selection::Saved(_) => Err(Fault::Invalid),
        }
    }
}

/// The user's own search on one card.
#[derive(Default)]
struct Picker {
    /// What was last looked for, found or not.
    query: Option<String>,
    /// Names were still being looked up when it was answered.
    loading: bool,
    listed: Option<OtherLogins>,
}

struct Card {
    id: String,
    form: Arc<Form>,
    direct: Vec<DirectTarget>,
    logins: vault::Logins,
    /// Its answer may also count for the next steps of this sign-in.
    next_steps: bool,
    other: tokio::sync::Mutex<Picker>,
    deadline: Instant,
}

impl Card {
    /// This site's own live logins aren't all on the card: it opened before
    /// they were looked up, or without an answer from every reader.
    fn own_logins(&self) -> Own {
        if self.form.account.is_some() {
            Own::First
        } else if self.logins.incomplete() {
            Own::Too
        } else {
            Own::Shown
        }
    }

    /// Reject overlapping searches or an alternate approval during refresh.
    /// Cancellation and ordinary answers never wait on a provider.
    fn other_choices(&self) -> Result<tokio::sync::MutexGuard<'_, Picker>, Fault> {
        if self.form.item_id.is_some() {
            return Err(Fault::Invalid);
        }
        self.other.try_lock().map_err(|_| Fault::Conflict)
    }
}

struct Waiting {
    card: Arc<Card>,
    send: oneshot::Sender<Reply>,
}

#[derive(Default)]
struct Registry {
    waiting: Mutex<Vec<Waiting>>,
    approvals: Approvals,
}

#[derive(Clone, Default)]
pub(crate) struct Pending(Arc<Registry>);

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
    /// Dropping the senders wakes all waiters. Already-claimed answers,
    /// approvals in use and requests on other workers still have to pass
    /// their epoch gates.
    pub(crate) fn cancel_all(&self) {
        self.lock().clear();
        self.approvals().clear();
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Waiting>> {
        self.0
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn approvals(&self) -> &Approvals {
        &self.0.approvals
    }

    fn open(
        &self,
        form: Arc<Form>,
        direct: Vec<DirectTarget>,
        logins: vault::Logins,
        next_steps: bool,
        send: oneshot::Sender<Reply>,
    ) -> Result<Registration<'_>, Fault> {
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| Fault::Unavailable)?;
        let id = hex::encode(random);
        let card = Arc::new(Card {
            id,
            form,
            direct,
            logins,
            next_steps,
            other: Default::default(),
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

    /// Whatever the answer, it ends an earlier approval in the chat.
    fn claim(&self, card: &Arc<Card>) -> Result<oneshot::Sender<Reply>, Fault> {
        let mut entries = self.lock();
        let index = entries
            .iter()
            .position(|entry| Arc::ptr_eq(&entry.card, card) && Instant::now() < card.deadline)
            .ok_or(Fault::Conflict)?;
        self.approvals().end(card.form.caller.session);
        Ok(entries.swap_remove(index).send)
    }

    async fn wait(
        &self,
        pool: &PgPool,
        form: Arc<Form>,
        direct: Vec<DirectTarget>,
        logins: vault::Logins,
        next_steps: bool,
    ) -> Result<Option<Reply>, Fault> {
        let (sender, mut receiver) = oneshot::channel();
        let caller = form.caller;
        Auth::new(pool.clone()).active().await?;
        // Publish under the epoch lock so a concurrent emergency lock
        // either blocks registration or sees it in cancel_all().
        let mut tx = pool.begin().await?;
        caller.lock(&mut tx, caller.device).await?;
        if caller.lock_turn(&mut tx).await? != Source::User {
            return Err(Fault::Forbidden);
        }
        let registration = self.open(form, direct, logins, next_steps, sender)?;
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

#[derive(Serialize)]
struct Targeted<'a> {
    #[serde(flatten)]
    field: &'a Field,
    target: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    input_type: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    input_name: Option<&'a str>,
}

struct Items<'a> {
    saved: Vec<Item>,
    live: Vec<&'a Item>,
}

impl Serialize for Items<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.saved.iter().chain(self.live.iter().copied()))
    }
}

#[derive(Serialize)]
struct View<'a> {
    id: &'a str,
    session: i64,
    bot: i64,
    title: &'a str,
    origin: &'a str,
    fields: Vec<Targeted<'a>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    direct: bool,
    /// A direct fill that is submitted, too.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    submits: bool,
    /// The answer may also cover the next steps of this sign-in.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    next_steps: bool,
    allow_save: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    account: Option<&'a str>,
    item_id: Option<&'a str>,
    items: Items<'a>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    live_logins_unavailable: bool,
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
        let mut saved = match form.items(&state.pool).await {
            Ok(items) => items,
            Err(Fault::Conflict | Fault::Forbidden) => continue,
            Err(fault) => return Err(fault),
        };
        let live = match form.caller.visible(&state.pool, device, &card.logins).await {
            Ok(items) => items,
            Err(Fault::Conflict | Fault::Forbidden | Fault::Unauthorized) => continue,
            Err(fault) => return Err(fault),
        };
        if pending.find(&card.id).is_err() {
            continue;
        }
        // Prefer the narrowest match, never choose an account for the user.
        saved.sort_by_key(|item| item.fields.len());
        let fields: Vec<_> = form
            .fields
            .iter()
            .zip(&form.targets)
            .enumerate()
            .map(|(index, (field, target))| {
                let input = card.direct.get(index);
                Targeted {
                    field,
                    target,
                    input_type: input.map(|input| input.r#type.as_str()),
                    input_name: input.and_then(|input| input.name.as_deref()),
                }
            })
            .collect();
        requests.push(View {
            id: &card.id,
            session: form.caller.session,
            bot: form.caller.bot,
            title: &form.title,
            origin: &form.origin,
            fields,
            direct: !card.direct.is_empty(),
            submits: form.submits,
            next_steps: card.next_steps,
            allow_save: form.allow_save,
            account: form.account.as_deref(),
            item_id: form.item_id.as_deref(),
            items: Items { saved, live },
            live_logins_unavailable: card.logins.incomplete(),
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

#[derive(Serialize)]
struct OtherListing<'a> {
    items: Items<'a>,
    unavailable: bool,
    /// More names are being looked up. The same search again waits for them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    loading: bool,
}

/// What a card's search does with live logins of the site itself.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Own {
    /// The card already has them.
    Shown,
    /// With a proposed account, those of other sites count only if there are
    /// none.
    First,
    Too,
}

/// Logins for a card's search. `wanted` tells before the second lookup
/// whether anyone still waits for it.
async fn find_logins(
    pool: &PgPool,
    nodes: &Hub,
    search: vault::Search<'_>,
    own: Own,
    wanted: impl Fn() -> Result<(), Fault>,
) -> Result<(Vec<Item>, vault::Logins), Fault> {
    let mut found = vault::Logins::default();
    if own != Own::Shown {
        found = vault::logins(pool, nodes, search).await?;
        if own == Own::First && !found.entries.is_empty() {
            return Ok((Vec::new(), found));
        }
        wanted()?;
    }
    let (saved, mut others) = vault::other_logins(pool, nodes, search).await?;
    found.entries.append(&mut others.entries);
    found.loading |= others.loading;
    // A login without its username may be the one searched for. Don't
    // claim that there is none.
    let unnamed = found.unnamed || others.unnamed;
    found.unavailable |=
        others.unavailable || (unnamed && saved.is_empty() && found.entries.is_empty());
    Ok((saved, found))
}

/// Looks for the proposed account while the user reads the card, which opens
/// without a reader. Their search and the next step find what it found, so
/// it goes on when the card closes. It permits nothing by itself.
fn look_ahead(context: &Context<'_>, form: Arc<Form>) {
    let (pool, nodes) = (context.pool.clone(), context.nodes.clone());
    tokio::spawn(async move {
        if let Some(account) = &form.account {
            let names = Names::known(form.began);
            let search = form.search(form.caller.device, account, names);
            let _ = find_logins(&pool, &nodes, search, Own::First, || Ok(())).await;
        }
    });
}

async fn other_logins(
    state: &AppState,
    device: i64,
    card: &Arc<Card>,
    query: &str,
) -> Result<Response, Fault> {
    guard::check(query)?;
    let mut choices = card.other_choices()?;
    let form = &card.form;
    let caller = form.caller;
    if caller.live(&state.pool, device).await? != Source::User {
        return Err(Fault::Forbidden);
    }
    let pending = state.events.secret_input();
    pending.find(&card.id)?;
    // Asking for the same again means that what was found is not enough,
    // unless the answer said that more is on its way.
    let query = query.trim();
    let again = choices.query.as_deref() == Some(query);
    let loading = std::mem::take(&mut choices.loading);
    choices.query = Some(query.to_owned());
    let names = match (again, loading) {
        (false, _) => Names::known(form.began),
        (true, true) => Names::rest(form.began),
        (true, false) => Names::again(),
    };
    let lookup = find_logins(
        &state.pool,
        &state.nodes,
        form.search(device, query, names),
        card.own_logins(),
        || pending.find(&card.id).map(drop),
    );
    let (saved, mut logins) = time::timeout_at(card.deadline, lookup)
        .await
        .map_err(|_| Fault::Conflict)??;
    if let Some(listed) = choices.listed.as_ref().filter(|l| l.device == device) {
        logins.keep_ids(&listed.live);
    }
    // Reader I/O may outlive the turn, either device, the Vault epoch or
    // a connection grant. Never issue IDs for a stale or cancelled list.
    let live = caller.visible(&state.pool, device, &logins).await?;
    if live.len() != logins.entries.len() {
        return Err(Fault::Conflict);
    }
    let listing = OtherListing {
        items: Items { saved, live },
        unavailable: logins.unavailable,
        loading: logins.loading,
    };
    let response = api::respond(StatusCode::OK, &listing);
    if !Arc::ptr_eq(&pending.find(&card.id)?, card) {
        return Err(Fault::Conflict);
    }
    choices.loading = logins.loading;
    choices.listed = Some(OtherLogins {
        device,
        saved: listing
            .items
            .saved
            .into_iter()
            .map(|item| (item.id.clone(), item))
            .collect(),
        live: logins.entries,
    });
    Ok(response)
}

pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let body: Answer = match api::read_json_within(request, vault::MAX_BYTES).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let result = async {
        let pending = state.events.secret_input();
        let card = pending.find(match &body {
            Answer::Cancel { id } | Answer::OtherLogins { id, .. } | Answer::Submit { id, .. } => {
                id
            }
        })?;
        // Hold the device's choice set through claim so it cannot be replaced
        // between validation and consumption.
        let choices;
        let reply = match body {
            Answer::Cancel { .. } => Reply::Cancel,
            Answer::OtherLogins { query, .. } => {
                return other_logins(&state, device, &card, &query).await;
            }
            Answer::Submit {
                values,
                item_id,
                save,
                once,
                direct,
                submits,
                other_site,
                trust_site,
                next_steps,
                ..
            } => {
                if direct != (!card.direct.is_empty()).then_some(true)
                    || submits.is_some_and(|submits| !submits || !card.form.submits)
                    || trust_site.is_some_and(|trust| !trust || other_site.is_none())
                    || next_steps.is_some_and(|next| !next || !card.next_steps)
                {
                    return Err(Fault::Invalid);
                }
                let form = &card.form;
                let mut remember = None;
                // A live choice that the card didn't open with was listed for
                // one device since, like other sites'.
                let shown = |id: &str| card.logins.entries.iter().any(|l| l.item.id == id);
                let listed = other_site.is_some()
                    || item_id
                        .as_deref()
                        .is_some_and(|id| live_id(id) && !shown(id));
                let decision = if listed {
                    if other_site.as_ref().is_some_and(|site| *site != form.origin)
                        || !once
                        || save
                        || values.is_some()
                    {
                        return Err(Fault::Invalid);
                    }
                    choices = card.other_choices()?;
                    let listed = choices.listed.as_ref().ok_or(Fault::Invalid)?;
                    let id = item_id.ok_or(Fault::Invalid)?;
                    let selection = listed.select(device, id, other_site.is_some())?;
                    if trust_site.is_some() {
                        remember = Some(Box::new(listed.trust(&selection, form)?));
                    }
                    Decision::Use(selection)
                } else {
                    form.decision(&card.logins.entries, values, item_id, save, once)?
                };
                let mut items = Vec::new();
                if let Decision::Use(Selection::Saved(id)) = &decision {
                    items = form.items(&state.pool).await?;
                    if !items.iter().any(|item| item.id == *id) {
                        return Err(Fault::Invalid);
                    }
                }
                let next_steps = match next_steps {
                    Some(_) => Some(Approval::new(form, device, &decision, &items)?),
                    None => None,
                };
                Reply::Submit(Submission {
                    device,
                    decision,
                    permission: Permission::Interactive {
                        deadline: card.deadline,
                        remember,
                    },
                    submits: submits.is_some(),
                    next_steps: next_steps.map(Box::new),
                })
            }
        };
        let mut tx = state.pool.begin().await?;
        let caller = card.form.caller;
        schedule::lock_devices(&mut tx, &[caller.device, device]).await?;
        if let Reply::Submit(Submission {
            decision: Decision::Use(selection),
            ..
        }) = &reply
        {
            match selection {
                Selection::Login(login) => login.recheck(&mut tx, caller.bot).await?,
                Selection::OtherSaved { id, .. } => {
                    vault::recheck(&mut tx, id).await?;
                }
                Selection::Saved(_) => {}
            }
        }
        vault::require_unlocked(&mut tx, caller.epoch).await?;
        if caller.lock_turn(&mut tx).await? != Source::User {
            return Err(Fault::Forbidden);
        }
        // Claim while the Vault epoch, both devices and the live session are
        // locked. A rollback releases no values, even to the waiting call.
        let sender = pending.claim(&card)?;
        tx.commit().await?;
        if Instant::now() >= card.deadline {
            return Err(Fault::Conflict);
        }
        sender.send(reply).map_err(|_| Fault::Conflict)?;
        Ok(api::respond(StatusCode::OK, &json!({"ok":true})))
    }
    .await;
    result.unwrap_or_else(http::fault)
}

async fn can_auto(context: &Context<'_>) -> Result<bool, Fault> {
    Ok(context.approvals().await?.computer == ApprovalMode::Auto)
}

async fn allow_lookup(context: &Context<'_>, source: Source) -> Result<(), Fault> {
    if source == Source::Schedule && !can_auto(context).await? {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

// Escaped titles and usernames together can exceed the answer budget even
// on one page. Resume at the first omitted item, never truncate its identity.
fn catalog_answer(mut page: Value, offset: usize) -> Result<String, Fault> {
    let entries = page["entries"].as_array_mut().ok_or(Fault::Invalid)?;
    let mut room = super::MAX_DOC_ANSWER - 64;
    for (index, entry) in entries.iter().enumerate() {
        let cost = super::size(entry).saturating_add(1);
        if cost > room {
            if index == 0 {
                return Err(Fault::Limited);
            }
            entries.truncate(index);
            page["next"] = json!(offset + index);
            break;
        }
        room -= cost;
    }
    super::answer(page)
}

async fn search(
    context: &Context<'_>,
    caller: Caller,
    source: Source,
    origin: &str,
    query: &str,
) -> Result<String, Fault> {
    vault::validate_origin(origin)?;
    allow_lookup(context, source).await?;
    let logins = if source != Source::Schedule {
        vault::logins(
            context.pool,
            context.nodes,
            vault::Search {
                device: caller.device,
                epoch: caller.epoch,
                bot: caller.bot,
                origin,
                fields: &[],
                query: "",
                names: Names::Fresh,
            },
        )
        .await?
    } else {
        vault::Logins::default()
    };
    let items = vault::eligible(context.pool, caller.bot, origin, caller.epoch).await?;
    let live = if source != Source::Schedule {
        caller.visible(context.pool, caller.device, &logins).await?
    } else {
        Vec::new()
    };
    super::answer(search_result(
        source,
        items,
        live,
        logins.unavailable,
        query,
    ))
}

fn search_result(
    source: Source,
    items: Vec<Item>,
    live: Vec<&Item>,
    mut unavailable: bool,
    query: &str,
) -> Value {
    let query = query.trim().to_lowercase();
    let matches = |item: &Item| query.is_empty() || item.name.to_lowercase().contains(&query);
    let mut result = Vec::new();
    for item in items {
        if source == Source::Schedule && item.approval != "auto" {
            continue;
        }
        if !matches(&item) {
            continue;
        }
        result.push(
            json!({"id":item.id,"name":item.name,"fields":item.fields,"approval":item.approval}),
        );
    }
    let mut answer = json!({"items":Value::Array(result)});
    if live.is_empty() && !unavailable {
        return answer;
    }
    // Preserve saved results. Leave room for both optional keys, array
    // delimiters and the partial-result flag even if the last name won't fit.
    let mut room = super::MAX_DOC_ANSWER.saturating_sub(super::size(&answer).saturating_add(64));
    let mut names = Vec::new();
    for item in live.into_iter().filter(|item| matches(item)) {
        let name = json!({"name":item.name});
        let cost = super::size(&name).saturating_add(1);
        if cost > room {
            unavailable = true;
            break;
        }
        room -= cost;
        names.push(name);
    }
    if !names.is_empty() {
        answer["live_logins"] = Value::Array(names);
    }
    if unavailable {
        answer["live_logins_unavailable"] = Value::Bool(true);
    }
    answer
}

/// How far a request got with the browser.
#[derive(Default)]
struct Dispatch {
    /// The browser may have the values from here on.
    begun: bool,
    /// The activity record, once it does.
    position: Option<i64>,
}

/// Whether the browser submitted the inputs it filled.
async fn submit(
    context: &Context<'_>,
    focus: &Focus,
    source: Source,
    form: &Form,
    binding: &str,
    submission: Submission,
    dispatch: &mut Dispatch,
) -> Result<bool, Fault> {
    let Submission {
        device,
        decision,
        permission,
        submits,
        next_steps,
    } = submission;
    let pool = context.pool;
    let bot = context.bot;
    let deadline = match &permission {
        Permission::Automatic | Permission::Trusted(_) => None,
        Permission::Approved { until } => Some(*until),
        Permission::Interactive { deadline, .. } => Some(*deadline),
    };
    let expired = || deadline.is_some_and(|deadline| Instant::now() >= deadline);
    if expired() {
        return Err(Fault::Conflict);
    }
    if form.caller.live(pool, device).await? != source {
        return Err(Fault::Forbidden);
    }
    let automatic = !matches!(permission, Permission::Interactive { .. });
    let trusted = match &permission {
        Permission::Trusted(site) => Some(site),
        _ => None,
    };
    let (mut values, save, item) = match decision {
        Decision::Enter { values, save } => (values, save, None),
        Decision::Use(selection) => {
            if !context.nodes.default_browser().await {
                return Err(Fault::Unavailable);
            }
            // Only an approved or trusted lookup can use the saved item's own
            // origin. Browser dispatch and activity use the bound destination.
            let lookup_origin = match &selection {
                Selection::OtherSaved { .. } if automatic && trusted.is_none() => {
                    return Err(Fault::Forbidden);
                }
                Selection::OtherSaved { origin, .. } => origin,
                _ => &form.origin,
            };
            let values = match &selection {
                Selection::Saved(id) | Selection::OtherSaved { id, .. } if automatic => Values(
                    vault::resolve_auto(
                        pool,
                        context.nodes,
                        (device, form.caller.epoch),
                        bot,
                        lookup_origin,
                        id,
                        &form.fields,
                    )
                    .await?,
                ),
                Selection::Saved(id) | Selection::OtherSaved { id, .. } => Values(
                    vault::resolve(
                        pool,
                        context.nodes,
                        (device, form.caller.epoch),
                        bot,
                        lookup_origin,
                        id,
                        &form.fields,
                    )
                    .await?,
                ),
                Selection::Login(_) if source == Source::Schedule => return Err(Fault::Forbidden),
                Selection::Login(login) => match trusted {
                    Some(site) => {
                        login
                            .resolve_trusted(
                                pool,
                                context.nodes,
                                (device, form.caller.epoch),
                                bot,
                                site,
                            )
                            .await?
                    }
                    None => {
                        // Only a pick without the user has to be the sole match.
                        let automatic = matches!(permission, Permission::Automatic);
                        login
                            .resolve(
                                pool,
                                context.nodes,
                                device,
                                form.caller.epoch,
                                bot,
                                automatic,
                            )
                            .await?
                    }
                },
            };
            values.check(&form.fields, vault::MAX_TOTAL)?;
            (values, false, Some(selection))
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
        Some(Selection::Saved(id) | Selection::OtherSaved { id, .. }) => {
            vault::recheck(&mut tx, &id).await?
        }
        Some(Selection::Login(login)) => {
            login.recheck(&mut tx, bot).await?;
            None
        }
        None => None,
    };
    vault::require_unlocked(&mut tx, form.caller.epoch).await?;
    // The trust lock comes after devices, Vault and control, before activity.
    match &permission {
        // A login added since selection makes the trusted one ambiguous.
        Permission::Trusted(site) => {
            trust::require_no_exact(&mut tx, bot, &form.origin, &form.fields).await?;
            site.recheck(&mut tx).await?;
        }
        // Commits with the dispatch below, only once the browser has it.
        Permission::Interactive {
            remember: Some(site),
            ..
        } => site.remember(&mut tx).await?,
        // Likewise, trust granted since selection competes with a sole match.
        Permission::Automatic if form.item_id.is_none() => {
            trust::recheck_empty(&mut tx, bot, &form.origin).await?;
        }
        Permission::Automatic
        | Permission::Approved { .. }
        | Permission::Interactive { remember: None, .. } => {}
    }
    // Roll back the use notice if the turn ended, the grant expired or
    // the browser couldn't accept the request.
    let position = vault::dispatch(&mut tx, bot, &form.origin, automatic).await?;
    if form.caller.lock_turn(&mut tx).await? != source {
        return Err(Fault::Forbidden);
    }
    vault::check_expiry(expires_at)?;
    if expired() {
        return Err(Fault::Conflict);
    }
    dispatch.begun = true;
    focus.submitted_form();
    let (written, sent) = oneshot::channel();
    let submitted = context.nodes.dispatch_secrets(
        permit,
        device,
        Secrets {
            origin: &form.origin,
            binding,
            inputs: &inputs.0,
            submit: submits,
        },
        written,
    )?;
    // The socket task can outlive the turn. Its authorization must, too:
    // hold the locks until the entire call is written, and only then
    // commit its notice. Never wait for the browser response with a DB lock.
    tokio::spawn(async move {
        sent.await.map_err(|_| Fault::Unavailable)?;
        tx.commit().await.map_err(Fault::from)
    })
    .await
    .map_err(|_| Fault::Unavailable)??;
    dispatch.position = Some(position);
    let submitted = submitted.await?;
    if save && !automatic {
        form.caller.live(pool, device).await?;
        for (field, (_, value)) in form.fields.iter().zip(inputs.0.iter_mut()) {
            *values.0.get_mut(&field.id).ok_or(Fault::Invalid)? = std::mem::take(value);
        }
        vault::save_input(
            pool,
            (device, form.caller.epoch),
            bot,
            &form.origin,
            &form.title,
            &form.fields,
            &values.0,
        )
        .await?;
    }
    if let Some(approval) = next_steps {
        let pending = context.events.secret_input();
        pending.approvals().keep(*approval, form);
    }
    Ok(submitted)
}

/// Whether the user has to pick the login, even where one could be used
/// without asking.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
    IfNeeded,
    /// Unless they already did at an earlier step of this sign-in.
    OncePerSignIn,
    /// Whatever they approved earlier in this chat, which ends.
    Now,
}

async fn request(
    context: &Context<'_>,
    focus: &Focus,
    source: Source,
    form: Arc<Form>,
    pick: Pick,
    dispatch: &mut Dispatch,
) -> Result<&'static str, Fault> {
    if source == Source::Channel && pick != Pick::IfNeeded {
        return Err(Fault::Forbidden);
    }
    let pending = context.events.secret_input();
    if pick == Pick::Now {
        pending.approvals().end(form.caller.session);
    }
    let pinned = if form.item_id.is_some() {
        let items = form.items(context.pool).await?;
        Some(items.into_iter().next().ok_or(Fault::Forbidden)?)
    } else {
        None
    };
    let bound = match form.bind(focus) {
        Err(Fault::Conflict) if source == Source::Schedule => return Err(Fault::Forbidden),
        result => result?,
    };
    let direct = !bound.direct.is_empty();
    let mut auto = if let Some(item) = pinned
        && form.automatic_saved(&item, &bound)
        && can_auto(context).await?
    {
        Some((Selection::Saved(item.id), Permission::Automatic))
    } else {
        None
    };
    if auto.is_none() && source == Source::Schedule {
        return Err(Fault::Forbidden);
    }
    if auto.is_none() && !context.nodes.default_browser().await {
        return Err(Fault::Unavailable);
    }
    // Neither provider failures nor browser output ever cross the tool boundary.
    let told = |outcome| match outcome {
        Ok(false) if direct => "filled",
        Ok(_) => "submitted",
        Err(_) => "failed",
    };
    let mut choose_login = pick != Pick::IfNeeded;
    if source == Source::User
        && let Some(approval) = form.approval(context, &bound).await?
    {
        // As long as the browser got nothing, the user can still choose,
        // and nothing else is picked for them.
        choose_login = true;
        if let Some(submission) = approval.submission(context, &form, &bound).await {
            let binding = &bound.binding;
            let sent = submit(context, focus, source, &form, binding, submission, dispatch).await;
            if sent.is_ok() || dispatch.begun {
                return Ok(told(sent));
            }
        }
    }
    // Only an unpinned, bound request from a user turn can discover live
    // logins. Reuse that listing if the user needs to choose an account.
    // Don't keep the user waiting to choose a proposed one, unless they
    // already trust it here.
    // Only what may be used without asking needs the reader's own answer. On
    // the card, kept names do, and fill in for a reader that gave none.
    let mut logins = vault::Logins::default();
    let automatic = !choose_login && bound.compatible && can_auto(context).await?;
    if form.item_id.is_none()
        && (automatic || source == Source::User)
        && (form.account.is_none() || (automatic && form.trusts_account(context, &bound).await?))
    {
        let find = |names| {
            let search = form.search(form.caller.device, "", names);
            vault::logins(context.pool, context.nodes, search)
        };
        if automatic {
            logins = find(Names::Fresh).await?;
            auto = form.automatic_login(context, &mut logins, &bound).await?;
            if auto.is_none() && logins.unavailable && form.account.is_none() {
                logins.fill(find(Names::at_once()).await?);
            }
        } else {
            logins = find(Names::known(form.began)).await?;
        }
        // That card's live choices come only from the user's own search.
        if form.account.is_some() {
            logins = vault::Logins::default();
        }
    }
    let submission = match auto {
        Some((selection, permission)) => Submission {
            device: context.device,
            decision: Decision::Use(selection),
            permission,
            submits: form.submits,
            next_steps: None,
        },
        None if source != Source::User => return Err(Fault::Forbidden),
        None => {
            let next_steps = form.offers_next_steps(context, &bound).await?;
            if form.account.is_some() {
                look_ahead(context, form.clone());
            }
            match pending
                .wait(context.pool, form.clone(), bound.direct, logins, next_steps)
                .await?
            {
                Some(Reply::Cancel) => return Ok("cancelled"),
                None => return Ok("expired"),
                Some(Reply::Submit(submission)) => submission,
            }
        }
    };
    let binding = &bound.binding;
    Ok(told(
        submit(context, focus, source, &form, binding, submission, dispatch).await,
    ))
}

/// Runs one [`request`] and records what came of it.
async fn recorded(
    context: &Context<'_>,
    focus: &Focus,
    source: Source,
    form: Arc<Form>,
    pick: Pick,
) -> Result<&'static str, Fault> {
    let mut dispatch = Dispatch::default();
    let outcome = request(context, focus, source, form.clone(), pick, &mut dispatch).await;
    let status = outcome.unwrap_or("denied");
    if let Some(position) = dispatch.position {
        // Activity tracks delivery to the browser, not a site's next step.
        let delivered = if status == "filled" {
            "submitted"
        } else {
            status
        };
        vault::finish_dispatch(context.pool, position, delivered).await?;
    } else {
        vault::audit(context.pool, form.caller.bot, &form.origin, status).await?;
    }
    outcome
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
    let (form, pick) = match super::parse(value)? {
        Action::Catalog {
            provider_id,
            vault,
            item,
            query,
            offset,
        } => {
            allow_lookup(context, source).await?;
            let page = vault::catalog(
                context.pool,
                context.nodes,
                caller.device,
                caller.epoch,
                caller.bot,
                vault::Catalog {
                    provider_id: provider_id.as_deref(),
                    vault: vault.as_deref(),
                    item: item.as_deref(),
                    query: &query,
                    offset,
                },
            )
            .await?;
            // A remote read can outlive the private turn or its permission.
            if caller.live(context.pool, context.device).await? != source {
                return Err(Fault::Forbidden);
            }
            allow_lookup(context, source).await?;
            return catalog_answer(page, offset);
        }
        Action::Search { origin, query } => {
            return search(context, caller, source, &origin, &query).await;
        }
        Action::Read { origin, item_id } => {
            let read = plain::read(context, caller, source, &origin, &item_id);
            return Box::pin(read).await;
        }
        Action::DesktopItems { query } => {
            return desktop::items(context, caller, source, &query).await;
        }
        Action::TypeDesktop(typing) => {
            return Box::pin(desktop::execute(context, focus, caller, source, typing)).await;
        }
        Action::Request {
            origin,
            title,
            fields,
            allow_save,
            account,
            item_id,
            choose_login,
        } => {
            if choose_login && item_id.is_some() {
                return Err(Fault::Invalid);
            }
            let form = Form::new(caller, origin, title, fields, allow_save, account, item_id)?;
            let pick = if choose_login {
                Pick::Now
            } else {
                Pick::IfNeeded
            };
            (Arc::new(form), pick)
        }
        Action::Login {
            choose_login,
            account,
        } => {
            // Boxed: it holds the futures of a browser call and a request.
            let login = login::run(context, focus, caller, source, account, choose_login);
            return Box::pin(login).await;
        }
    };
    let status = recorded(context, focus, source, form, pick).await?;
    super::answer(json!({"status": status}))
}

#[cfg(test)]
mod tests;
