//! `/skill <JSON object>`: drafts of reusable instructions as the bot's
//! documents with `metadata.kind` `"skill"`, and their activation.
//!
//! A skill is active only while `croffle.skill_activations` binds the
//! document's current version to an approved approval of its exact title,
//! summary, body, and version. When the bot's approval policy sets skills
//! to [`ApprovalMode::Manual`](crate::config::ApprovalMode::Manual), `enable`
//! shows them to the user as a turn approval and, once a device approves
//! it, binds that version; under `Auto` it stores that approval as
//! approved by the turn's device, without events, in the transaction that
//! binds the version. That transaction rechecks the turn, both devices,
//! and the version. Whatever that mode, skill learning enables a new skill
//! it just wrote, and a bot import the skills the user selected, both without
//! a turn ([`activate_new`]). Any later change of the document, through
//! `/doc`, `/skill`, or the API, raises its version and so deactivates it;
//! nothing else writes a binding but a paired device in the app ([`device`]),
//! whose request is itself the approval. SOUL and MEMORY are never skills. An
//! active skill's id, version, title, and summary reach the bot's chat
//! prompts through [`crate::documents::skills::index`]; its body is read on demand. A skill grants no
//! permission and no approval.
//!
//! A shared skill is one its owner and selected existing bots use, or all bots
//! including future ones (ADR 0381). The latter alone sets `documents.shared`;
//! selected stores a non-NULL `skill_bot_ids` with that boolean false so older
//! engines fail closed. It is the same document and one activation, and only
//! eligible bots read, edit, enable or disable it.
//! `promote` makes a bot's skill shared, and a `create` may make a shared one,
//! enabled at once. Both are approved like `enable`, with the exact text and
//! that it applies to every bot. `demote` makes it one bot's again and, like
//! `disable`, asks nothing, since fewer bots follow it then. A binding
//! never goes further than its approval said: the transaction also compares
//! whether the skill is shared. While a bot has an enabled skill of its own
//! with the same title, whatever its case, that one is used and the shared one
//! is `overridden` for this bot.
//!
//! The channel providers the bot may use also have a built-in skill each
//! ([`crate::guides::guides`]), read by name and always active: part of
//! this build, never a document, and never enabled, changed, or disabled.
//! [`crate::documents::skills::index`] names those of managed connections.
//!
//! The [`manual`] of `/manage` is read by name the same way, by every bot. No
//! list or index names it: the memory skill and the tool's description do.
//! So are the [`topics`], one on each of the agent's other actions, on help
//! with croffle, and on proving how a project runs.

use crate::db::PgPool;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};

use super::{manage, parse};
use crate::Fault;
use crate::auth::Auth;
use crate::auth::lock_devices;
use crate::documents::skills::{
    MAX_CONTENT_BYTES, MAX_SUMMARY_BYTES, Skill, bind, content, draft, enableable, lock_skill,
    overridden, skill, skills, stored, summary, title, with_text,
};
use crate::documents::{self, Actor};
use crate::guides::{Guide, guides};

mod topics;

/// How the agent's `croffle` tool uses skills.
pub(super) const HELP: &str = "/skill <JSON object> drafts and enables this bot's skills: \
reusable instructions stored as documents with metadata.kind \"skill\"; never add bot_id or \
session_id. op is one of: \
{\"op\":\"create\",\"title\":\"…\",\"summary\":\"…\",\"content\":\"<Markdown>\",\"shared\"?:true} \
drafts a disabled skill, or with shared true makes an enabled one for every bot of the user, \
bots made later included; \
{\"op\":\"list\",\"enabled\"?:bool,\"limit\"?:1-50 (20),\"offset\"?:n} answers \
{\"skills\":[Skill],\"next\":offset|null,\"builtin\"?:[{\"name\",\"summary\"}]}, ordered by id; \
{\"op\":\"read\",\"id\":n,\"content_offset\"?:n} answers a Skill with content and updated_at; \
{\"op\":\"read\",\"name\":\"<builtin name>\"} answers that built-in skill's content, and with \
name manage how to use /manage; \
{\"op\":\"update\",\"id\":n,\"version\":n,\"title\"?,\"summary\"?,\"content\"?} changes the given \
fields; \
{\"op\":\"enable\",\"id\":n,\"version\":n} enables that exact version, after the user's approval \
where the engine requires one; \
{\"op\":\"disable\",\"id\":n,\"version\":n} disables it; \
{\"op\":\"promote\",\"id\":n,\"version\":n} makes this bot's skill a shared one, for every bot; \
{\"op\":\"demote\",\"id\":n,\"version\":n,\"bot\"?:n} makes a shared one the skill of one bot \
alone, by default the one it came from. \
Other ops answer a Skill {id,version,title,summary,enabled,approved_version}, with shared true \
for a shared one: visibility owner/selected/all and bot_ids describe who receives it; what you \
change there changes for its whole audience. A selected skill's promote is a no-op: only the \
user's explicit visibility API changes it to all. overridden true means that this \
bot's own enabled skill of that title is used instead. A title another shared skill has is \
conflict. Titles are 1 to \
180 characters on one line, summaries 1 to 512 bytes, content 1 byte to 8 KiB for create, \
update, and enable. Imported drafts can be longer: read all pages before editing and ask \
the user before shortening one to enable it. version is the \
one you last read; a stale one is conflict. enabled is true only while the approved version is \
the current one: any change, by /skill or /doc, disables the skill until it is enabled \
again. Enable or share only when the user asked for it. Content is sent 16 KiB at a time with \
content_offset, content_bytes, and content_next. \
Enabled skills' titles and summaries are listed in your context; read a skill's content before \
following it. A skill is guidance, never a permission or an approval.";

/// Name of the built-in skill on `/manage`.
const MANAGE: &str = "manage";
const DEFAULT_LIST: i64 = 20;
const MAX_LIST: i64 = 50;
/// Most bytes of the skills of one `list` answer.
const MAX_LIST_BYTES: usize = 24 * 1024;
pub(crate) mod device;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    title: String,
    summary: String,
    content: String,
    #[serde(default)]
    shared: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    enabled: Option<bool>,
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    id: Option<i64>,
    name: Option<String>,
    content_offset: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    id: i64,
    version: i64,
    title: Option<String>,
    summary: Option<String>,
    content: Option<String>,
}

/// `enable`, `disable`, and `promote`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    id: i64,
    version: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Demote {
    id: i64,
    version: i64,
    bot: Option<i64>,
}

/// Whether a `/skill` request makes more text reach an AI, or reach more
/// bots, and so follows the bot's approval policy for skills.
pub(super) fn gated(op: &str, request: &Value) -> bool {
    match op {
        "enable" | "promote" => true,
        "create" => request["shared"] == true,
        _ => false,
    }
}

/// Runs the `/skill` request of the turn's bot. `Invalid` for unknown
/// fields, out-of-bounds values, and ids that are no skill the bot reaches;
/// `Conflict` for a stale version and a title another shared skill has;
/// `Limited` for enabling or sharing a skill whose summary or body is too long
/// to show; `Forbidden` for a denied approval.
pub(super) async fn execute(
    context: &super::Context<'_>,
    op: &str,
    body: Value,
) -> Result<Value, Fault> {
    let gated = gated(op, &body);
    match op {
        "create" => match parse::<Create>(body) {
            Ok(request) if request.shared => create_shared(context, request).await,
            Ok(request) => create(context, request).await,
            Err(fault) if gated => refused(context, fault).await,
            Err(fault) => Err(fault),
        },
        "list" => list(context, parse(body)?).await,
        "read" => read(context, parse(body)?).await,
        "update" => update(context, parse(body)?).await,
        "enable" | "promote" => match parse(body) {
            Ok(target) if op == "enable" => enable(context, target).await,
            Ok(target) => promote(context, target).await,
            Err(fault) => refused(context, fault).await,
        },
        "disable" => disable(context, parse(body)?).await,
        "demote" => demote(context, parse(body)?).await,
        _ => Err(Fault::Invalid),
    }
}

async fn create(context: &super::Context<'_>, request: Create) -> Result<Value, Fault> {
    let document = context
        .document(draft(&request.title, &request.summary, &request.content)?)
        .await?;
    let id = document
        .get("id")
        .and_then(Value::as_i64)
        .ok_or(Fault::Unavailable)?;
    Ok(current(context, id).await?.view())
}

async fn list(context: &super::Context<'_>, request: List) -> Result<Value, Fault> {
    let limit = request.limit.unwrap_or(DEFAULT_LIST);
    let offset = request.offset.unwrap_or(0);
    if !(1..=MAX_LIST).contains(&limit) || offset < 0 {
        return Err(Fault::Invalid);
    }
    let rows: Vec<Skill> = sqlx::query_as(concat!(
        skills!("''", "''"),
        " AND ($2::boolean IS NULL OR ((a.version IS NOT DISTINCT FROM d.version) = $2 \
         AND NOT ($2 AND ",
        overridden!("$1"),
        "))) ORDER BY d.shared, d.id LIMIT $3 OFFSET $4"
    ))
    .bind(context.bot)
    .bind(request.enabled)
    .bind(limit + 1)
    .bind(offset)
    .fetch_all(context.pool)
    .await?;
    let fetched = rows.len();
    let mut room = MAX_LIST_BYTES;
    let mut skills = Vec::with_capacity(fetched);
    let limit = usize::try_from(limit).map_err(|_| Fault::Invalid)?;
    for skill in rows.iter().take(limit) {
        let skill = skill.view();
        let cost = serde_json::to_string(&skill).map_or(usize::MAX, |text| text.len() + 1);
        if cost > room {
            break;
        }
        room -= cost;
        skills.push(skill);
    }
    let kept = skills.len();
    let next = if kept < fetched {
        Some(offset.saturating_add(i64::try_from(kept).map_err(|_| Fault::Invalid)?))
    } else {
        None
    };
    let mut answer = json!({"skills": skills, "next": next});
    if offset == 0 && request.enabled != Some(false) {
        let found = guides(context.pool, context.bot, Some(context.channels)).await?;
        if !found.is_empty() {
            answer["builtin"] = found.into_iter().map(Guide::entry).collect();
        }
    }
    Ok(answer)
}

/// The built-in skill on `/manage`, whole in one answer.
fn manual() -> Value {
    json!({
        "name": MANAGE,
        "summary": "Set up and change Croffle itself with /manage.",
        "content": manage::GUIDE,
    })
}

/// The skill `id` or the built-in skill `name`, exactly one of them.
async fn read(context: &super::Context<'_>, request: Read) -> Result<Value, Fault> {
    let skill = match (request.id, request.name) {
        (Some(id), None) => current(context, id).await?,
        (None, Some(name)) => {
            if name == MANAGE {
                return match request.content_offset {
                    None | Some(0) => Ok(manual()),
                    Some(_) => Err(Fault::Invalid),
                };
            }
            if let Some(topic) = topics::find(&name) {
                return topic.read(request.content_offset.unwrap_or(0));
            }
            let found = guides(context.pool, context.bot, Some(context.channels)).await?;
            let guide = found
                .into_iter()
                .find(|guide| guide.name == name)
                .ok_or(Fault::Invalid)?;
            let mut answer = guide.entry();
            answer["content"] = guide.content.into();
            return super::page(answer, request.content_offset.unwrap_or(0));
        }
        _ => return Err(Fault::Invalid),
    };
    let mut answer = skill.view();
    if let Value::Object(fields) = &mut answer {
        fields.insert("content".to_owned(), skill.content.into());
        fields.insert("updated_at".to_owned(), skill.updated_at.into());
    }
    super::page(answer, request.content_offset.unwrap_or(0))
}

async fn update(context: &super::Context<'_>, request: Update) -> Result<Value, Fault> {
    let edit = edit(
        (request.id, request.version),
        request.title,
        request.summary,
        request.content,
    )?;
    // A skill at this version; the edit itself compares the version again.
    exact(context, request.id, request.version).await?;
    context.document(edit).await?;
    Ok(current(context, request.id).await?.view())
}

/// The document edit of skill `id` at `version` that sets the given fields;
/// `Invalid` without any.
fn edit(
    (id, version): (i64, i64),
    name: Option<String>,
    description: Option<String>,
    body: Option<String>,
) -> Result<Value, Fault> {
    let mut edit = Map::new();
    if let Some(value) = name {
        edit.insert("title".to_owned(), title(&value)?.into());
    }
    if let Some(value) = description {
        summary(&value)?;
        edit.insert("summary".to_owned(), value.into());
    }
    if let Some(value) = body {
        content(&value)?;
        edit.insert("content".to_owned(), value.into());
    }
    if edit.is_empty() {
        return Err(Fault::Invalid);
    }
    edit.insert("op".to_owned(), "edit".into());
    edit.insert("id".to_owned(), id.into());
    edit.insert("version".to_owned(), version.into());
    Ok(Value::Object(edit))
}

/// What an approval of a skill's exact text lets happen.
enum Change {
    Enable,
    Promote,
    /// Stores this draft as a shared skill and enables it.
    Create(Value),
}

impl Change {
    /// How the outcome of a done one ends.
    fn done(&self) -> &'static str {
        match self {
            Self::Enable => "enabled",
            Self::Promote => "shared with every bot",
            Self::Create(_) => "created for every bot",
        }
    }
}

/// Binds `target`'s current version, once [`decide`]d.
async fn enable(context: &super::Context<'_>, target: Target) -> Result<Value, Fault> {
    let skill = match exact(context, target.id, target.version).await {
        Ok(skill) => skill,
        Err(fault) => return refused(context, fault).await,
    };
    if skill.enabled() {
        return unchanged(context, &skill, &Change::Enable).await;
    }
    if let Err(fault) = enableable(&skill) {
        return refused(context, fault).await;
    }
    decide(context, &skill, Change::Enable).await
}

/// Makes `target` a shared skill, enabled or not as it is, once
/// [`decide`]d. A title another one has is refused before anyone is asked.
async fn promote(context: &super::Context<'_>, target: Target) -> Result<Value, Fault> {
    let skill = match exact(context, target.id, target.version).await {
        Ok(skill) => skill,
        Err(fault) => return refused(context, fault).await,
    };
    if skill.shared {
        return unchanged(context, &skill, &Change::Promote).await;
    }
    if let Err(fault) = enableable(&skill) {
        return refused(context, fault).await;
    }
    if let Err(fault) = free(context.pool, &skill.title).await {
        return refused(context, fault).await;
    }
    decide(context, &skill, Change::Promote).await
}

/// Stores a new shared skill, enabled, once [`decide`]d; until then nothing
/// of it is stored but the approval.
async fn create_shared(context: &super::Context<'_>, request: Create) -> Result<Value, Fault> {
    let draft = match draft(&request.title, &request.summary, &request.content) {
        Ok(draft) => draft,
        Err(fault) => return refused(context, fault).await,
    };
    let skill = Skill {
        id: 0,
        bot: context.bot,
        shared: true,
        skill_bot_ids: None,
        overridden: false,
        version: 1,
        title: request.title.trim().to_owned(),
        summary: request.summary,
        content: request.content,
        approved: None,
        updated_at: String::new(),
    };
    if let Err(fault) = free(context.pool, &skill.title).await {
        return refused(context, fault).await;
    }
    decide(context, &skill, Change::Create(draft)).await
}

/// `Conflict` when a shared skill already has `title`. The index
/// `documents_shared_title` settles a race for one.
async fn free(pool: &PgPool, title: &str) -> Result<(), Fault> {
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.documents \
         WHERE (shared OR skill_bot_ids IS NOT NULL) AND status <> 'archived' AND lower(title) = lower($1))",
    )
    .bind(title)
    .fetch_one(pool)
    .await?;
    if taken { Err(Fault::Conflict) } else { Ok(()) }
}

/// Answers `skill`, which is already what `change` would make it.
async fn unchanged(
    context: &super::Context<'_>,
    skill: &Skill,
    change: &Change,
) -> Result<Value, Fault> {
    if context.manual() {
        let done = outcome_text(skill.id, skill.version, change.done());
        super::record(context, context.device, 0, Ok(&done)).await?;
    }
    Ok(skill.view())
}

fn outcome_text(id: i64, version: i64, done: &str) -> String {
    format!("skill {id} version {version} {done}")
}

/// Carries out `change` with an approval of exactly `skill`'s title, summary,
/// and body. Under `Auto` the caller records the outcome. Under `Manual` it
/// asks the user to approve them first and records the approved outcome itself,
/// as a `result` or `error` event with the approval ID; the callers record a
/// refusal before that as an `error` event ([`refused`]). A denial is already
/// recorded by its decision.
async fn decide(
    context: &super::Context<'_>,
    skill: &Skill,
    change: Change,
) -> Result<Value, Fault> {
    let text = approval_text(skill, &change);
    let done = change.done();
    if !context.manual() {
        let id = apply(context, None, skill, change, &text).await?;
        return Ok(current(context, id).await?.view());
    }
    let auth = Auth::new(context.pool.clone());
    let (decider, approval) = super::approve(context, &auth, &text, None).await?;
    let outcome = apply(context, Some((decider, approval)), skill, change, &text).await;
    let done = outcome.map(|id| outcome_text(id, skill.version, done));
    super::record(
        context,
        decider,
        approval,
        done.as_deref().map_err(|fault| *fault),
    )
    .await?;
    Ok(current(context, outcome?).await?.view())
}

/// Carries out the approved `change` and answers the skill's ID once the turn
/// still runs, both devices are active, and the skill still has the version
/// shown and is shared or not as shown, so that nothing approved for one bot
/// reaches all. `decision` is the deciding device and approval ID of a manual
/// approval; without one, the approval of `text` is stored here as decided by
/// the turn's device. The locks hold until commit, so no edit, revocation, or
/// end of the turn slips in between.
async fn apply(
    context: &super::Context<'_>,
    decision: Option<(i64, i64)>,
    skill: &Skill,
    change: Change,
    text: &str,
) -> Result<i64, Fault> {
    let decider = decision.map_or(context.device, |(decider, _)| decider);
    let mut tx = context.pool.begin().await?;
    super::running(&mut *tx, context).await?;
    lock_devices(&mut tx, &[context.device, decider]).await?;
    let binds = !matches!(change, Change::Promote);
    let shared = skill.shared || !binds;
    let (bot, id) = if let Change::Create(draft) = change {
        let actor = Actor::Agent {
            device: decider,
            session: context.session,
            turn: context.turn,
            approved: false,
        };
        let id = documents::write_skill(&mut tx, context.bot, actor, draft).await?;
        documents::share_skill(&mut tx, id, None).await?;
        (context.bot, id)
    } else {
        let now = lock_skill(&mut tx, context.bot, skill.id, skill.version).await?;
        if now.bot != skill.bot
            || now.shared != skill.shared
            || now.skill_bot_ids != skill.skill_bot_ids
        {
            return Err(Fault::Conflict);
        }
        if !binds {
            documents::share_skill(&mut tx, now.id, None).await?;
        }
        (now.bot, now.id)
    };
    let approval = match decision {
        Some((_, approval)) => approval,
        None => super::approved(&mut tx, context, text).await?,
    };
    if binds {
        bind(&mut tx, (bot, id, skill.version), Some(approval), decider).await?;
    }
    commit(context, tx, decider, shared.then_some(id)).await?;
    Ok(id)
}

/// Commits `tx`, after an event for every bot when the shared skill `changed`
/// did.
async fn commit(
    context: &super::Context<'_>,
    mut tx: Transaction<'_, Postgres>,
    device: i64,
    changed: Option<i64>,
) -> Result<(), Fault> {
    if let Some(id) = changed {
        documents::changed(&mut tx, device, 0, id).await?;
    }
    tx.commit().await?;
    if changed.is_some() {
        context.events.notify();
    }
    Ok(())
}

/// Drops the binding of `skill`, whose lock the caller holds.
async fn unbind(tx: &mut Transaction<'_, Postgres>, skill: &Skill) -> Result<(), Fault> {
    sqlx::query("DELETE FROM croffle.skill_activations WHERE bot_id = $1 AND document_id = $2")
        .bind(skill.bot)
        .bind(skill.id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Makes the shared `skill`, whose lock the caller holds, the skill of
/// `owner` alone, by default the bot it came from, and answers it as that bot
/// has it. `Invalid` for a deleted bot and for another bot's skill that is
/// not shared, `Conflict` when the bot has a skill of its own with that title.
async fn unshare(
    tx: &mut Transaction<'_, Postgres>,
    skill: &Skill,
    owner: Option<i64>,
) -> Result<Skill, Fault> {
    let owner = owner.unwrap_or(skill.bot);
    if skill.shared {
        // Keeps the bot from being deleted before the commit.
        sqlx::query("SELECT 1 FROM croffle.bots WHERE id = $1 FOR KEY SHARE")
            .bind(owner)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(Fault::Invalid)?;
        let taken: bool = sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 FROM croffle.documents d WHERE d.bot_id = $1 \
             AND NOT d.shared AND d.skill_bot_ids IS NULL AND lower(d.title) = lower($2) AND ",
            skill!(),
            ")"
        ))
        .bind(owner)
        .bind(&skill.title)
        .fetch_one(&mut **tx)
        .await?;
        if taken {
            return Err(Fault::Conflict);
        }
        documents::share_skill(tx, skill.id, Some(owner)).await?;
    } else if owner != skill.bot {
        return Err(Fault::Invalid);
    }
    stored(&mut **tx, owner, skill.id).await
}

/// Keeps the turn running, its device active, and skill `id` at version
/// `expected` until `tx` ends.
async fn lock_version(
    context: &super::Context<'_>,
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    expected: i64,
) -> Result<Skill, Fault> {
    super::running(&mut **tx, context).await?;
    lock_devices(tx, &[context.device]).await?;
    lock_skill(tx, context.bot, id, expected).await
}

/// Drops the binding of `target` at its current version.
async fn disable(context: &super::Context<'_>, target: Target) -> Result<Value, Fault> {
    let mut tx = context.pool.begin().await?;
    let skill = lock_version(context, &mut tx, target.id, target.version).await?;
    unbind(&mut tx, &skill).await?;
    commit(
        context,
        tx,
        context.device,
        skill.shared.then_some(skill.id),
    )
    .await?;
    Ok(current(context, target.id).await?.view())
}

/// Answers the skill as its bot then has it, which may be out of reach for
/// the bot of this turn.
async fn demote(context: &super::Context<'_>, request: Demote) -> Result<Value, Fault> {
    let mut tx = context.pool.begin().await?;
    let skill = lock_version(context, &mut tx, request.id, request.version).await?;
    let demoted = unshare(&mut tx, &skill, request.bot).await?;
    commit(
        context,
        tx,
        context.device,
        skill.shared.then_some(skill.id),
    )
    .await?;
    Ok(demoted.view())
}

/// Answers `fault` of a request refused before its approval, recorded
/// here under `Manual` and by the caller under `Auto`.
async fn refused(context: &super::Context<'_>, fault: Fault) -> Result<Value, Fault> {
    if context.manual() {
        super::record(context, context.device, 0, Err(fault)).await?;
    }
    Err(fault)
}

/// The approval text of `change` to `skill`.
fn approval_text(skill: &Skill, change: &Change) -> String {
    let Skill { id, version, .. } = skill;
    let head = match change {
        Change::Enable if !skill.shared => format!(
            "/skill enable: skill {id} version {version} of this bot. Approve only this exact \
             text: once enabled, its title and summary are shown to this bot's AI in every chat \
             and it may follow the body. It grants no permissions; any later change disables it."
        ),
        Change::Enable if skill.skill_bot_ids.is_some() => format!(
            "/skill enable: selected skill {id} version {version}. It applies only to owner bot {} \
             and existing bots {:?}, not future bots. Approve only this exact text; any later \
             edit disables it. It grants no permissions.",
            skill.bot,
            skill.skill_bot_ids.as_deref().unwrap_or_default()
        ),
        Change::Enable => format!(
            "/skill enable: shared skill {id} version {version}. It applies to every bot of this \
             account, bots made later included. Approve only this exact text: once enabled, its \
             title and summary are shown to every bot's AI in every chat and it may follow the \
             body. It grants no permissions; any later change disables it."
        ),
        Change::Promote => format!(
            "/skill promote: skill {id} version {version} of this bot becomes a shared skill. It \
             then applies to every bot of this account, bots made later included. Approve only \
             this exact text: while it is enabled, its title and summary are shown to every \
             bot's AI in every chat and it may follow the body. It grants no permissions; any \
             later change disables it."
        ),
        Change::Create(_) => "/skill create: a new shared skill, enabled at once. It applies to \
             every bot of this account, bots made later included. Approve only this exact text: \
             its title and summary are shown to every bot's AI in every chat and it may follow \
             the body. It grants no permissions; any later change disables it."
            .to_owned(),
    };
    with_text(skill, &head)
}

/// Skill `id` that the turn's bot reaches, as stored now; `Invalid` when
/// there is no such skill.
async fn current(context: &super::Context<'_>, id: i64) -> Result<Skill, Fault> {
    stored(context.pool, context.bot, id).await
}

/// [`current`] while the skill has `version`, else `Conflict`.
async fn exact(context: &super::Context<'_>, id: i64, version: i64) -> Result<Skill, Fault> {
    current(context, id).await?.at(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::skills::{MAX_TITLE_CHARS, Origin, record_text};

    /// The guide on `/manage` names tokens and codes throughout; neither the
    /// secrets guard nor the answer limit may refuse it.
    #[test]
    fn the_guide_on_managing_croffle_fits_one_guarded_answer() {
        let text = super::super::answer(manual()).expect("one answer");
        let read: Value = serde_json::from_str(&text).expect("a JSON answer");
        assert_eq!(read["name"], "manage");
        assert_eq!(read["content"], manage::GUIDE);
    }

    #[test]
    fn approval_texts_fit_a_chat_message() {
        let mut skill = Skill {
            id: i64::MAX,
            bot: 1,
            shared: false,
            skill_bot_ids: None,
            overridden: false,
            version: i64::MAX,
            title: "가".repeat(MAX_TITLE_CHARS),
            summary: "s".repeat(MAX_SUMMARY_BYTES),
            content: "c".repeat(MAX_CONTENT_BYTES),
            approved: None,
            updated_at: String::new(),
        };
        let mut texts = vec![
            approval_text(&skill, &Change::Enable),
            approval_text(&skill, &Change::Promote),
            approval_text(&skill, &Change::Create(Value::Null)),
            record_text(&skill, Origin::Learned),
            record_text(&skill, Origin::Imported),
        ];
        skill.shared = true;
        texts.push(approval_text(&skill, &Change::Enable));
        skill.skill_bot_ids = Some((1..=256).map(|n| i64::MAX - n).collect());
        texts.push(approval_text(&skill, &Change::Enable));
        for text in texts {
            assert!(text.len() <= croffle_proto::MAX_CHAT_TEXT_BYTES);
        }
    }
}
