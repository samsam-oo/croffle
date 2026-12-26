//! Which connected account a running AI turn may use, when that is not
//! clear from the assignments (ADR 0070 item 4).
//!
//! A bot needs the user's choice for an app when it is assigned two or more
//! accounts of that app, whatever their status, profile, or provider, or
//! when removals left one it was not confirmed for ([`required`]). The first
//! call then stores one question ([`ask`]) in `croffle.integration_choices`
//! and waits. The answer holds for that turn and app only, and [`expire`]
//! closes it with the turn. The bot cannot answer: the account of its call is
//! only the suggestion shown.
//!
//! An answer is bound to the generation of each account it names. It is void
//! as a whole, and the question open again, once the bots of one of them
//! change, one is signed in again, or the device that answered is revoked:
//! what is left of a selection is never taken as the user's choice. A denial
//! holds until the turn ends or the user selects an account instead.
//!
//! - `GET /api/integrations/choices` answers `{"choices":[{"id":"…",
//!   "session_id":n,"bot_id":n,"turn":n,"app":"…","suggested":"…",
//!   "multiple":bool,"denied":bool,"selected":["…"],"accounts":[{"id":"…",
//!   "label":"…","identity":"…"|null,"profile":"…","provider":"…"}]}]}`, the
//!   questions of running turns, answered or not, with the accounts to
//!   choose from as they are now.
//! - `POST /api/integrations/choices` takes `{"id":"…","selected":["…"]}`, an
//!   empty selection to deny, and answers `{"ok":true}`. It may be repeated
//!   while the turn runs; the last answer applies to later calls. An unknown
//!   ID, a repeated account, or several accounts without `multiple` is
//!   `invalid`. A question that was replaced or whose turn ended, or an
//!   account no longer offered, is `conflict`.
//!
//! Both need `Authorization: Bearer <key>` of any active device, as
//! approvals do. Each new, answered, replaced, or closed question commits
//! with a `settings_changed` event whose text is [`EVENT`]. A new one keeps
//! that event's cursor, by which [`crate::notifications`] finds it.

use std::collections::hash_map::{Entry, HashMap};
use std::collections::{BTreeMap, HashSet};

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use croffle_proto::v1;
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use sqlx::{PgPool, Postgres, Transaction};

use super::{COMPOSIO, COMPOSIO_PERSONAL, Target, registry};
use crate::Fault;
use crate::ai::tools::{Context, turn_runs};
use crate::api::{device, read_json_within, respond};
use crate::events;
use crate::http::{self, AppState};
use crate::settings;

/// Largest accepted body of `POST /api/integrations/choices`, in bytes: a
/// selection of [`MAX_SELECTED`] accounts fits.
pub(crate) const MAX_BYTES: usize = 4 * 1024;
/// Most accounts one answer may select, the most one engine holds.
const MAX_SELECTED: usize = 64;
/// Text of the `settings_changed` event of a changed question.
pub(crate) const EVENT: &str = "integration_choices";
/// Random bytes of a question ID.
const ID_BYTES: usize = 16;

/// Tools known to change nothing, by provider and app, reviewed against the
/// provider's documentation on 2026-12-22. Only these may use several
/// selected accounts; a provider's own read-only marks are never trusted.
const READ_ONLY: [(&str, &str, &[&str]); 2] = [
    (
        COMPOSIO,
        "gmail",
        &[
            "GMAIL_FETCH_EMAILS",
            "GMAIL_FETCH_MESSAGE_BY_MESSAGE_ID",
            "GMAIL_FETCH_MESSAGE_BY_THREAD_ID",
            "GMAIL_GET_DRAFT",
            "GMAIL_GET_PROFILE",
            "GMAIL_LIST_DRAFTS",
            "GMAIL_LIST_LABELS",
            "GMAIL_LIST_THREADS",
        ],
    ),
    (
        COMPOSIO,
        "googlecalendar",
        &[
            "GOOGLECALENDAR_EVENTS_GET",
            "GOOGLECALENDAR_EVENTS_LIST",
            "GOOGLECALENDAR_EVENTS_LIST_ALL_CALENDARS",
            "GOOGLECALENDAR_FIND_EVENT",
            "GOOGLECALENDAR_FIND_FREE_SLOTS",
            "GOOGLECALENDAR_FREE_BUSY_QUERY",
            "GOOGLECALENDAR_GET_CALENDAR",
            "GOOGLECALENDAR_LIST_CALENDARS",
        ],
    ),
];

/// Whether `tool` of `target` is known to change nothing.
pub(crate) fn read_only(target: &Target, tool: &str) -> bool {
    // Both kinds of Composio profile reach the same tools.
    let provider = match target.profile.provider.as_str() {
        COMPOSIO_PERSONAL => COMPOSIO,
        provider => provider,
    };
    READ_ONLY.iter().any(|(reviewed, app, tools)| {
        *reviewed == provider && *app == target.account.app && tools.contains(&tool)
    })
}

/// The `selected` column: each account's ID and generation, empty for a
/// denial, `NULL` until answered.
type Stored = Option<Json<BTreeMap<String, String>>>;

/// An open question of one turn.
pub(crate) struct Choice {
    app: String,
    /// The answer: each account's ID and generation, empty for a denial.
    selected: Option<BTreeMap<String, String>>,
    /// Whether the device that answered is still active.
    decider: bool,
}

/// What a turn may use of one app.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Standing<'a> {
    /// The account is clear without asking.
    Clear,
    /// The user has to choose.
    Open,
    /// The user refused every account.
    Denied,
    /// The user selected these accounts, all still assigned and signed in
    /// as they were.
    Selected(&'a BTreeMap<String, String>),
}

impl Standing<'_> {
    /// Whether a call to `account` may go on now; `false` when the user has
    /// to be asked first. `Forbidden` after a denial, `Conflict` for an
    /// account other than the selected ones. A call not known to be
    /// `read_only` needs its account selected alone.
    pub(crate) fn allows(&self, account: &str, read_only: bool) -> Result<bool, Fault> {
        match self {
            Self::Clear => Ok(true),
            Self::Open => Ok(false),
            Self::Denied => Err(Fault::Forbidden),
            Self::Selected(selected) if selected.contains_key(account) => {
                Ok(read_only || selected.len() == 1)
            }
            Self::Selected(_) => Err(Fault::Conflict),
        }
    }
}

/// Whether `bot`, assigned `targets`, needs the user's choice for `app`.
fn required(targets: &[Target], bot: i64, app: &str) -> bool {
    let mut accounts = targets
        .iter()
        .map(|target| &target.account)
        .filter(|account| account.app == app);
    let Some(first) = accounts.next() else {
        return false;
    };
    first.confirm_bot_ids.contains(&bot) || accounts.next().is_some()
}

/// The open questions of `turn`.
pub(crate) async fn open(pool: &PgPool, turn: i64) -> Result<Vec<Choice>, Fault> {
    let rows: Vec<(String, Stored, bool)> = sqlx::query_as(
        "SELECT c.app, c.selected, \
             EXISTS (SELECT 1 FROM croffle.devices d WHERE d.id = c.decided_by) \
         FROM croffle.integration_choices c WHERE c.turn = $1 AND c.closed_at IS NULL",
    )
    .bind(turn)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(app, selected, decider)| Choice {
            app,
            selected: selected.map(|Json(selected)| selected),
            decider,
        })
        .collect())
}

/// What the turn of `bot` with the open questions `choices` may use of
/// `app`, given the accounts `targets` assigned to the bot now.
pub(crate) fn standing<'a>(
    choices: &'a [Choice],
    targets: &[Target],
    bot: i64,
    app: &str,
) -> Standing<'a> {
    if !required(targets, bot, app) {
        return Standing::Clear;
    }
    choices
        .iter()
        .find(|choice| choice.app == app)
        .map_or(Standing::Open, |choice| {
            answered(choice.selected.as_ref(), choice.decider, targets, app)
        })
}

/// The standing of a stored answer to a question about `app`.
fn answered<'a>(
    selected: Option<&'a BTreeMap<String, String>>,
    decider: bool,
    targets: &[Target],
    app: &str,
) -> Standing<'a> {
    let Some(selected) = selected else {
        return Standing::Open;
    };
    if selected.is_empty() {
        return Standing::Denied;
    }
    let current = |(id, generation): (&String, &String)| {
        targets.iter().any(|Target { account, .. }| {
            account.id == *id && account.app == app && account.generation == *generation
        })
    };
    if decider && selected.iter().all(current) {
        Standing::Selected(selected)
    } else {
        Standing::Open
    }
}

/// Asks the user which account of the app of `suggested` the turn may use,
/// replacing the turn's open question about that app, if any. `multiple`
/// only for a call that is [`read_only`]. `Conflict` once the turn ended.
pub(crate) async fn ask(
    context: &Context<'_>,
    suggested: &Target,
    multiple: bool,
) -> Result<(), Fault> {
    let mut random = [0u8; ID_BYTES];
    getrandom::fill(&mut random).map_err(|_| Fault::Unavailable)?;
    let id = hex::encode(random);
    let app = &suggested.account.app;
    let mut tx = context.pool.begin().await?;
    turn_runs(&mut *tx, context.session, context.bot, context.turn).await?;
    sqlx::query(
        "UPDATE croffle.integration_choices SET closed_at = now() \
         WHERE turn = $1 AND app = $2 AND closed_at IS NULL",
    )
    .bind(context.turn)
    .bind(app)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO croffle.integration_choices \
         (id, session_id, bot_id, turn, requested_by, app, suggested, multiple) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(&id)
    .bind(context.session)
    .bind(context.bot)
    .bind(context.turn)
    .bind(context.device)
    .bind(app)
    .bind(&suggested.account.id)
    .bind(multiple)
    .execute(&mut *tx)
    .await?;
    // The row comes first: no other lock may be waited for under the log's.
    let asked = changed(&mut tx, context.device).await?;
    sqlx::query("UPDATE croffle.integration_choices SET asked = $2 WHERE id = $1")
        .bind(&id)
        .bind(asked)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    context.events.notify();
    Ok(())
}

/// Closes the open questions of the ending `turn` of `session`, and those
/// of its earlier turns that no longer run; a sibling of a concurrent batch
/// that still runs keeps its own. Call in the transaction that ends the
/// turn, which holds the session row, and notify after commit.
pub(crate) async fn expire(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    turn: i64,
) -> Result<(), Fault> {
    let closed: Vec<i64> = sqlx::query_scalar(
        "UPDATE croffle.integration_choices c SET closed_at = now() \
         FROM croffle.sessions s \
         WHERE c.session_id = $1 AND c.closed_at IS NULL AND s.id = c.session_id \
           AND (c.turn = $2 OR (c.turn < $2 \
               AND c.turn IS DISTINCT FROM s.ai_turn \
               AND NOT c.turn = ANY (s.parallel_turns))) \
         RETURNING c.requested_by",
    )
    .bind(session)
    .bind(turn)
    .fetch_all(&mut **tx)
    .await?;
    if let Some(device) = closed.first() {
        changed(tx, *device).await?;
    }
    Ok(())
}

/// Appends the `settings_changed` event of a changed question; answers its
/// cursor.
async fn changed(tx: &mut Transaction<'_, Postgres>, device: i64) -> Result<i64, Fault> {
    let event = v1::Event {
        kind: settings::EVENT_KIND.to_owned(),
        text: EVENT.to_owned(),
        ..v1::Event::default()
    };
    Ok(events::append_in(tx, device, event).await?.cursor)
}

#[derive(Serialize)]
struct Overview {
    choices: Vec<View>,
}

/// One question as `GET` answers it.
#[derive(Serialize)]
struct View {
    id: String,
    session_id: i64,
    bot_id: i64,
    turn: i64,
    app: String,
    suggested: String,
    multiple: bool,
    denied: bool,
    selected: Vec<String>,
    accounts: Vec<Offered>,
}

/// One account the user may select.
#[derive(Serialize)]
struct Offered {
    id: String,
    label: String,
    identity: Option<String>,
    profile: String,
    provider: String,
}

/// A stored question of a running turn: ID, session, bot, turn, app,
/// suggested account, `multiple`, answer, and whether the device that
/// answered is active.
type Row = (String, i64, i64, i64, String, String, bool, Stored, bool);

/// `GET /api/integrations/choices`.
pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let read = async {
        device(&state, &headers).await?;
        overview(&state.pool).await
    };
    match read.await {
        Ok(overview) => respond(StatusCode::OK, &overview),
        Err(fault) => http::fault(fault),
    }
}

/// The inbox must agree with the cards the chat can actually show, including
/// a choice reopened by a device revocation or a changed account generation.
pub(crate) async fn pending_ids(pool: &PgPool) -> Result<HashSet<String>, Fault> {
    Ok(overview(pool)
        .await?
        .choices
        .into_iter()
        .filter(|choice| !choice.denied && choice.selected.is_empty())
        .map(|choice| choice.id)
        .collect())
}

/// The questions of every running turn, leaving out those that no longer
/// need an answer.
async fn overview(pool: &PgPool) -> Result<Overview, Fault> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT c.id, c.session_id, c.bot_id, c.turn, c.app, c.suggested, c.multiple, c.selected, \
             EXISTS (SELECT 1 FROM croffle.devices d WHERE d.id = c.decided_by) \
         FROM croffle.integration_choices c JOIN croffle.sessions s ON s.id = c.session_id \
         WHERE c.closed_at IS NULL \
           AND (c.turn = s.ai_turn OR c.turn = ANY (s.parallel_turns)) \
           AND NOT s.cancel_requested AND s.lease_expires > now() \
         ORDER BY c.created_at, c.id",
    )
    .fetch_all(pool)
    .await?;
    let mut assigned: HashMap<i64, Vec<Target>> = HashMap::new();
    let mut choices = Vec::with_capacity(rows.len());
    for (id, session_id, bot_id, turn, app, suggested, multiple, selected, decider) in rows {
        let targets: &[Target] = match assigned.entry(bot_id) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => new.insert(registry::targets(pool, bot_id).await?),
        };
        if !required(targets, bot_id, &app) {
            continue;
        }
        let selected = selected.map(|Json(selected)| selected);
        let (denied, selected) = match answered(selected.as_ref(), decider, targets, &app) {
            Standing::Selected(selected) => (false, selected.keys().cloned().collect()),
            Standing::Denied => (true, Vec::new()),
            Standing::Clear | Standing::Open => (false, Vec::new()),
        };
        let offered: Vec<Offered> = targets
            .iter()
            .filter(|target| target.account.app == app)
            .map(|Target { profile, account }| Offered {
                id: account.id.clone(),
                label: account.label.clone(),
                identity: account.identity.clone(),
                profile: profile.name.clone(),
                provider: profile.provider.clone(),
            })
            .collect();
        choices.push(View {
            id,
            session_id,
            bot_id,
            turn,
            app,
            suggested,
            multiple: multiple && offered.len() > 1,
            denied,
            selected,
            accounts: offered,
        });
    }
    Ok(Overview { choices })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    id: String,
    selected: Vec<String>,
}

#[derive(Serialize)]
struct Acknowledged {
    ok: bool,
}

/// `POST /api/integrations/choices`.
pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let answer: Answer = match read_json_within(request, MAX_BYTES).await {
        Ok(answer) => answer,
        Err(response) => return response,
    };
    match decide(&state.pool, device, answer).await {
        Ok(()) => {
            state.events.notify();
            respond(StatusCode::OK, &Acknowledged { ok: true })
        }
        Err(fault) => http::fault(fault),
    }
}

/// Stores `answer` for `device` while the turn that asked runs.
async fn decide(pool: &PgPool, device: i64, answer: Answer) -> Result<(), Fault> {
    let Answer { id, selected } = answer;
    if selected.len() > MAX_SELECTED {
        return Err(Fault::Invalid);
    }
    let (session, bot, turn, app, multiple): (i64, i64, i64, String, bool) = sqlx::query_as(
        "SELECT session_id, bot_id, turn, app, multiple \
         FROM croffle.integration_choices WHERE id = $1",
    )
    .bind(&id)
    .fetch_optional(pool)
    .await?
    .ok_or(Fault::Invalid)?;
    if selected.len() > 1 && !multiple {
        return Err(Fault::Invalid);
    }
    let targets = registry::targets(pool, bot).await?;
    let mut chosen = BTreeMap::new();
    for account in &selected {
        let offered = targets
            .iter()
            .map(|target| &target.account)
            .find(|offered| offered.id == *account && offered.app == app)
            .ok_or(Fault::Conflict)?;
        if chosen
            .insert(account.as_str(), offered.generation.as_str())
            .is_some()
        {
            return Err(Fault::Invalid);
        }
    }
    let mut tx = pool.begin().await?;
    // The share lock holds off a revocation until the answer is stored.
    sqlx::query_scalar::<_, i64>(
        "SELECT id FROM croffle.devices WHERE id = $1 AND kind = 'device' FOR SHARE",
    )
    .bind(device)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Unauthorized)?;
    turn_runs(&mut *tx, session, bot, turn).await?;
    let stored = sqlx::query(
        "UPDATE croffle.integration_choices \
         SET selected = $2, decided_by = $3, decided_at = now() \
         WHERE id = $1 AND closed_at IS NULL",
    )
    .bind(&id)
    .bind(Json(&chosen))
    .bind(device)
    .execute(&mut *tx)
    .await?;
    if stored.rows_affected() == 0 {
        return Err(Fault::Conflict);
    }
    changed(&mut tx, device).await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::{Account, CONNECTED, Profile};

    fn target(id: &str, app: &str, generation: &str) -> Target {
        Target {
            profile: Profile {
                id: "profile".to_owned(),
                name: "Home".to_owned(),
                provider: COMPOSIO.to_owned(),
                generation: String::new(),
                user_id: String::new(),
            },
            account: Account {
                id: id.to_owned(),
                profile_id: "profile".to_owned(),
                app: app.to_owned(),
                label: id.to_owned(),
                identity: None,
                status: CONNECTED.to_owned(),
                bot_ids: None,
                confirm_bot_ids: Vec::new(),
                generation: generation.to_owned(),
                connection_id: id.to_owned(),
                import_user_id: None,
            },
        }
    }

    fn choice(selected: Option<&[(&str, &str)]>, decider: bool) -> [Choice; 1] {
        [Choice {
            app: "gmail".to_owned(),
            selected: selected.map(|selected| {
                selected
                    .iter()
                    .map(|(id, generation)| ((*id).to_owned(), (*generation).to_owned()))
                    .collect()
            }),
            decider,
        }]
    }

    #[test]
    fn only_an_ambiguous_or_unconfirmed_account_needs_a_choice() {
        let mut targets = vec![target("work", "gmail", "1"), target("code", "github", "1")];
        assert_eq!(standing(&[], &targets, 1, "gmail"), Standing::Clear);
        // The one left after a removal, for the bot that lost the other.
        targets[0].account.confirm_bot_ids = vec![1];
        assert_eq!(standing(&[], &targets, 1, "gmail"), Standing::Open);
        assert_eq!(standing(&[], &targets, 2, "gmail"), Standing::Clear);
        targets[0].account.confirm_bot_ids.clear();
        // An expired account counts too.
        targets.push(target("home", "gmail", "1"));
        targets[2].account.status = "reconnect".to_owned();
        assert_eq!(standing(&[], &targets, 1, "gmail"), Standing::Open);
        assert_eq!(standing(&[], &targets, 1, "github"), Standing::Clear);
    }

    #[test]
    fn an_answer_holds_for_its_accounts_and_several_only_for_reads() {
        let targets = ["work", "home", "old"].map(|id| target(id, "gmail", "1"));
        let one = choice(Some(&[("home", "1")]), true);
        let one = standing(&one, &targets, 1, "gmail");
        assert_eq!(one.allows("home", false), Ok(true));
        assert_eq!(one.allows("work", true), Err(Fault::Conflict));
        let both = choice(Some(&[("home", "1"), ("work", "1")]), true);
        let both = standing(&both, &targets, 1, "gmail");
        assert_eq!(both.allows("work", true), Ok(true));
        assert_eq!(both.allows("work", false), Ok(false));
        assert_eq!(both.allows("old", false), Err(Fault::Conflict));
        let denied = choice(Some(&[]), true);
        let denied = standing(&denied, &targets, 1, "gmail");
        assert_eq!(denied.allows("home", true), Err(Fault::Forbidden));
    }

    #[test]
    fn a_stale_answer_never_leaves_a_smaller_selection() {
        let both = [("home", "1"), ("work", "1")];
        let work = target("work", "gmail", "1");
        // One was unassigned, or signed in again.
        for other in [target("new", "gmail", "1"), target("home", "gmail", "2")] {
            let choices = choice(Some(&both), true);
            let targets = [work.clone(), other];
            assert_eq!(standing(&choices, &targets, 1, "gmail"), Standing::Open);
        }
        // The device that answered was revoked.
        let choices = choice(Some(&both), false);
        let targets = [work, target("home", "gmail", "1")];
        assert_eq!(standing(&choices, &targets, 1, "gmail"), Standing::Open);
    }

    #[test]
    fn only_reviewed_tools_of_the_right_app_are_read_only() {
        let gmail = target("work", "gmail", "1");
        assert!(read_only(&gmail, "GMAIL_FETCH_EMAILS"));
        assert!(!read_only(&gmail, "GMAIL_SEND_EMAIL"));
        assert!(!read_only(&target("x", "slack", "1"), "GMAIL_FETCH_EMAILS"));
        let mut personal = gmail;
        personal.profile.provider = COMPOSIO_PERSONAL.to_owned();
        assert!(read_only(&personal, "GMAIL_FETCH_EMAILS"));
        assert!(!read_only(&personal, "GMAIL_SEND_EMAIL"));
        personal.profile.provider = "other".to_owned();
        assert!(!read_only(&personal, "GMAIL_FETCH_EMAILS"));
    }
}
