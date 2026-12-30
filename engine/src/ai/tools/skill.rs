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
//! prompts through [`index`]; its body is read on demand. A skill grants no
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
//! ([`super::channel::guides`]), read by name and always active: part of
//! this build, never a document, and never enabled, changed, or disabled.
//! [`index`] names those of managed connections.
//!
//! The [`manual`] of `/manage` is read by name the same way, by every bot. No
//! list or index names it: the memory skill and the tool's description do.
//! So are the [`topics`], one on each of the agent's other actions, on help
//! with croffle, and on proving how a project runs.

use crate::db::PgPool;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{PgExecutor, Postgres, Transaction};

use super::channel::{self, Guide};
use super::schedule::lock_devices;
use super::{manage, parse};
use crate::Fault;
use crate::auth::Auth;
use crate::documents::{self, Actor};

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
/// Most characters of a skill title, as of any document title.
const MAX_TITLE_CHARS: usize = 180;
/// Most bytes of a skill summary.
pub(crate) const MAX_SUMMARY_BYTES: usize = 512;
/// Most bytes of a skill body, so the approval text shows it whole within
/// [`croffle_proto::MAX_CHAT_TEXT_BYTES`].
pub(crate) const MAX_CONTENT_BYTES: usize = 8 * 1024;
const DEFAULT_LIST: i64 = 20;
const MAX_LIST: i64 = 50;
/// Most bytes of the skills of one `list` answer.
const MAX_LIST_BYTES: usize = 24 * 1024;
/// Most skills in [`index`].
const MAX_INDEXED: i64 = 32;
/// Most bytes of [`index`].
const MAX_INDEX_BYTES: usize = 8 * 1024;

/// SQL condition that document `d` is a skill: marked as one and neither
/// SOUL nor MEMORY.
macro_rules! skill {
    () => {
        "d.metadata @> '{\"kind\":\"skill\"}'::jsonb AND d.status <> 'archived' AND NOT EXISTS (\
         SELECT 1 FROM croffle.bot_contexts x WHERE x.bot_id = d.bot_id \
         AND d.id IN (x.soul_document_id, x.memory_document_id))"
    };
}

/// SQL condition that `$bot` uses an enabled skill of its own instead of the
/// shared skill `d` of the same name.
macro_rules! overridden {
    ($bot:literal) => {
        concat!(
            "((d.shared OR d.skill_bot_ids IS NOT NULL) AND EXISTS (SELECT 1 FROM croffle.documents o \
             JOIN croffle.skill_activations oa ON oa.bot_id = o.bot_id \
             AND oa.document_id = o.id AND oa.version = o.version \
             WHERE o.bot_id = ",
            $bot,
            " AND NOT o.shared AND o.skill_bot_ids IS NULL AND o.status <> 'archived' \
             AND o.metadata @> '{\"kind\":\"skill\"}'::jsonb AND lower(o.title) = lower(d.title)))"
        )
    };
}
pub(crate) use overridden;

/// The [`Skill`]s `d` that bot `$1` reaches, with `$content` and `$updated`
/// for what a list leaves out.
macro_rules! skills {
    ($content:literal, $updated:literal) => {
        concat!(
            "SELECT d.id, d.bot_id AS bot, (d.shared OR d.skill_bot_ids IS NOT NULL) AS shared, d.skill_bot_ids, ",
            overridden!("$1"),
            " AS overridden, d.version, d.title, d.summary, ",
            $content,
            " AS content, a.version AS approved, ",
            $updated,
            " AS updated_at FROM croffle.documents d \
             LEFT JOIN croffle.skill_activations a \
             ON a.bot_id = d.bot_id AND a.document_id = d.id \
             WHERE croffle.document_reachable(d, $1) AND ",
            skill!()
        )
    };
}

/// Skill `$2`, whole, as bot `$1` reaches it.
macro_rules! one_skill {
    () => {
        concat!(
            skills!(
                "d.content",
                "to_char(d.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')"
            ),
            " AND d.id = $2"
        )
    };
}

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

/// A skill that a bot reaches, as stored now.
#[derive(sqlx::FromRow)]
struct Skill {
    id: i64,
    /// The bot it belongs to; of a shared one, the bot it came from.
    bot: i64,
    shared: bool,
    /// A closed recipient set; NULL on a shared skill means all future bots too.
    skill_bot_ids: Option<Vec<i64>>,
    /// Whether the asking bot uses a skill of its own instead.
    overridden: bool,
    version: i64,
    title: String,
    summary: String,
    content: String,
    /// The version bound by the latest approval, if any.
    approved: Option<i64>,
    updated_at: String,
}

impl Skill {
    fn enabled(&self) -> bool {
        self.approved == Some(self.version)
    }

    fn at(self, version: i64) -> Result<Self, Fault> {
        if self.version == version {
            Ok(self)
        } else {
            Err(Fault::Conflict)
        }
    }

    /// The Skill answer, without content.
    fn view(&self) -> Value {
        let mut view = json!({
            "id": self.id,
            "version": self.version,
            "title": self.title,
            "summary": self.summary,
            "enabled": self.enabled(),
            "approved_version": self.approved,
            "visibility": if !self.shared { "owner" } else if self.skill_bot_ids.is_some() {
                "selected"
            } else { "all" },
            "bot_ids": self.skill_bot_ids,
        });
        for (name, holds) in [("shared", self.shared), ("overridden", self.overridden)] {
            if holds {
                view[name] = true.into();
            }
        }
        view
    }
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

/// A disabled skill drafted in a chat or saved from a Dream idea.
pub(crate) fn draft(name: &str, description: &str, body: &str) -> Result<Value, Fault> {
    draft_with_limit(name, description, body, MAX_CONTENT_BYTES)
}

/// A skill selected in a bot import, kept whole. [`activate_new`] refuses
/// one whose complete text does not fit the approval.
pub(crate) fn imported_draft(name: &str, description: &str, body: &str) -> Result<Value, Fault> {
    draft_with_limit(name, description, body, crate::documents::MAX_CONTENT_BYTES)
}

fn draft_with_limit(
    name: &str,
    description: &str,
    body: &str,
    max_bytes: usize,
) -> Result<Value, Fault> {
    let title = title(name)?;
    summary(description)?;
    bounded(body, max_bytes)?;
    Ok(json!({
        "op": "create",
        "title": title,
        "summary": description,
        "content": body,
        "metadata": {"kind": "skill"},
    }))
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
        let guides = channel::guides(context.pool, context.bot, Some(context.channels)).await?;
        if !guides.is_empty() {
            answer["builtin"] = guides.into_iter().map(entry).collect();
        }
    }
    Ok(answer)
}

/// How a list names the built-in skill `guide`.
fn entry(guide: &Guide) -> Value {
    json!({"name": guide.name, "summary": guide.summary})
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
            let guides = channel::guides(context.pool, context.bot, Some(context.channels)).await?;
            let guide = guides
                .into_iter()
                .find(|guide| guide.name == name)
                .ok_or(Fault::Invalid)?;
            let mut answer = entry(guide);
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

/// Whether the approval of `skill` can show it whole: `Limited` for a too
/// long summary or body, `Invalid` for a blank one.
fn enableable(skill: &Skill) -> Result<(), Fault> {
    if skill.summary.len() > MAX_SUMMARY_BYTES || skill.content.len() > MAX_CONTENT_BYTES {
        return Err(Fault::Limited);
    }
    if skill.summary.trim().is_empty() || skill.content.trim().is_empty() {
        return Err(Fault::Invalid);
    }
    Ok(())
}

/// Why [`activate_new`] enables a skill that no `/skill enable` asked for.
#[derive(Clone, Copy)]
pub(crate) enum Origin {
    /// Skill learning wrote it. Nobody has seen its text.
    Learned,
    /// The user selected it in the review of a bot import.
    Imported,
}

/// Enables exactly `version` of skill `id`, which the caller wrote for `bot`
/// in this `tx`, whatever the bot's approval policy: stores a decided
/// approval of its exact text, in `session` without an AI turn, and binds
/// it. Its columns can name only `device`, for which the engine acts, so its
/// text says who decided ([`record_text`]). The caller has authorized the
/// write in `tx` and commits; on a fault it rolls back or keeps the skill
/// disabled. `Unauthorized` once `device` is no longer active, `Conflict` for
/// another version, `Limited` or `Invalid` for a skill `enable` refuses too.
/// None of these has written anything or spoils `tx`.
pub(crate) async fn activate_new(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    session: i64,
    device: i64,
    (id, version): (i64, i64),
    origin: Origin,
) -> Result<(), Fault> {
    lock_devices(tx, &[device]).await?;
    let skill = lock_skill(tx, bot, id, version).await?;
    enableable(&skill)?;
    let text = record_text(&skill, origin);
    let approval = super::preapproved(tx, session, device, None, &text).await?;
    bind(tx, (skill.bot, id, version), Some(approval), device).await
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

/// Makes `approval`, decided by `decider`, the binding of the skill `id` of
/// `bot` at `version`; without one, `decider` enabled it itself. The caller
/// holds the locks on both.
async fn bind(
    tx: &mut Transaction<'_, Postgres>,
    (bot, id, version): (i64, i64, i64),
    approval: Option<i64>,
    decider: i64,
) -> Result<(), Fault> {
    // Older engines approve selected storage as owner-only. The database
    // refuses their binding; this transaction has checked the actual scope.
    sqlx::query("SELECT set_config('croffle.skill_scope_aware', 'on', true)")
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO croffle.skill_activations \
         (bot_id, document_id, version, approval_id, approved_by) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (workspace_id, bot_id, document_id) DO UPDATE SET version = EXCLUDED.version, \
         approval_id = EXCLUDED.approval_id, approved_by = EXCLUDED.approved_by, \
         created_at = now()",
    )
    .bind(bot)
    .bind(id)
    .bind(version)
    .bind(approval)
    .bind(decider)
    .execute(&mut **tx)
    .await?;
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

/// Keeps skill `id` that `bot` reaches at version `expected` until `tx` ends.
/// The caller has locked the devices, which come first. `Invalid` for no
/// skill, `Conflict` for another version.
async fn lock_skill(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    id: i64,
    expected: i64,
) -> Result<Skill, Fault> {
    let skill: Skill = sqlx::query_as(concat!(one_skill!(), " FOR NO KEY UPDATE OF d"))
        .bind(bot)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Fault::Invalid)?;
    skill.at(expected)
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

/// What the stored approval of a skill enabled by [`activate_new`] says.
fn record_text(skill: &Skill, origin: Origin) -> String {
    let (action, decision) = match origin {
        Origin::Learned => (
            "Skill learning enabled",
            "This was automatic, by the bot's learning settings: no user has reviewed or \
             approved this text.",
        ),
        Origin::Imported => (
            "Bot import enabled",
            "The user selected this exact text in the import and confirmed the selection.",
        ),
    };
    let Skill { id, version, .. } = skill;
    with_text(
        skill,
        &format!("{action} skill {id} version {version} of this bot. {decision}"),
    )
}

/// `head`, then the exact title, summary, and body of `skill`, each
/// multi-line field preceded by its byte length so no field can fake the next
/// one.
fn with_text(skill: &Skill, head: &str) -> String {
    format!(
        "{head}\n\
         title: {title}\n\
         summary ({summary_bytes} bytes):\n{summary}\n\
         body ({content_bytes} bytes):\n{content}",
        title = skill.title,
        summary_bytes = skill.summary.len(),
        summary = skill.summary,
        content_bytes = skill.content.len(),
        content = skill.content,
    )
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

/// Skill `id` that `bot` reaches, as `db` sees it; `Invalid` when there is no
/// such skill.
async fn stored(db: impl PgExecutor<'_>, bot: i64, id: i64) -> Result<Skill, Fault> {
    sqlx::query_as(one_skill!())
        .bind(bot)
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(Fault::Invalid)
}

/// The active skills of `bot` for its chat prompts: an empty string when
/// there are none, else one line of compact JSON, an array of `{name,
/// summary}` for each built-in skill of its managed channels, then `{id,
/// version, title, summary}` of the bot's own skills ordered by id and of the
/// shared ones it uses, ordered by id too, with every `<` written as
/// `\u003c` so no text can close or fake an enclosing block. At most
/// [`MAX_INDEXED`] skills and [`MAX_INDEX_BYTES`]; the skills after the
/// first that does not fit are left out.
pub(in crate::ai) async fn index(pool: &PgPool, bot: i64) -> Result<String, Fault> {
    let guides = channel::guides(pool, bot, None).await?;
    let rows: Vec<(i64, i64, String, String)> = sqlx::query_as(concat!(
        "SELECT d.id, d.version, d.title, d.summary \
         FROM croffle.skill_activations a \
         JOIN croffle.documents d \
         ON d.bot_id = a.bot_id AND d.id = a.document_id AND d.version = a.version \
         WHERE croffle.document_reachable(d, $1) AND ",
        skill!(),
        " AND NOT ",
        overridden!("$1"),
        " ORDER BY (d.shared OR d.skill_bot_ids IS NOT NULL), d.id LIMIT $2"
    ))
    .bind(bot)
    .bind(MAX_INDEXED)
    .fetch_all(pool)
    .await?;
    Ok(render(guides, rows))
}

/// The [`index`] text of the built-in `guides` and `skills`.
fn render(guides: Vec<&Guide>, skills: Vec<(i64, i64, String, String)>) -> String {
    let mut text = String::new();
    let skills = skills.into_iter().map(|(id, version, title, summary)| {
        json!({"id": id, "version": version, "title": title, "summary": summary})
    });
    for entry in guides.into_iter().map(entry).chain(skills) {
        let entry = entry.to_string().replace('<', "\\u003c");
        // An opening bracket or comma before, a closing bracket after.
        if text.len() + entry.len() + 2 > MAX_INDEX_BYTES {
            break;
        }
        text.push(if text.is_empty() { '[' } else { ',' });
        text.push_str(&entry);
    }
    if !text.is_empty() {
        text.push(']');
    }
    text
}

/// A trimmed one-line title of 1 to [`MAX_TITLE_CHARS`] characters.
fn title(value: &str) -> Result<&str, Fault> {
    let value = value.trim();
    let chars = value.chars().count();
    if chars == 0 || chars > MAX_TITLE_CHARS || value.chars().any(char::is_control) {
        return Err(Fault::Invalid);
    }
    Ok(value)
}

fn summary(value: &str) -> Result<(), Fault> {
    bounded(value, MAX_SUMMARY_BYTES)
}

fn content(value: &str) -> Result<(), Fault> {
    bounded(value, MAX_CONTENT_BYTES)
}

/// Text that is not blank, holds no NUL, and has at most `max` bytes.
fn bounded(value: &str, max: usize) -> Result<(), Fault> {
    if value.trim().is_empty() || value.len() > max || value.contains('\0') {
        return Err(Fault::Invalid);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::testing::Database;

    /// The audit row of a learned skill names the real chat and device but
    /// no turn; a stale version or a revoked device enables nothing and
    /// leaves the transaction usable.
    #[tokio::test]
    async fn a_new_skill_is_enabled_without_a_turn() {
        let db = Database::create().await;
        let device = db.pair().await;
        let bot: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('Bot', $1) RETURNING id",
        )
        .bind(device)
        .fetch_one(&db.pool)
        .await
        .expect("add a bot");
        let session: i64 =
            sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
                .bind(bot)
                .fetch_one(&db.pool)
                .await
                .expect("add its chat");
        let mut tx = db.pool.begin().await.expect("begin");
        let mut ids = Vec::new();
        for title in ["Deploy", "Review"] {
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.documents (bot_id, title, summary, metadata, content) \
                 VALUES ($1, $2, 'When asked', '{\"kind\":\"skill\",\"learned\":true}', '1. Test') \
                 RETURNING id",
            )
            .bind(bot)
            .bind(title)
            .fetch_one(&mut *tx)
            .await
            .expect("a draft");
            ids.push(id);
        }
        let learned = Origin::Learned;
        let stale = activate_new(&mut tx, bot, session, device, (ids[0], 2), learned).await;
        assert_eq!(stale, Err(Fault::Conflict));
        let enabled = activate_new(&mut tx, bot, session, device, (ids[0], 1), learned).await;
        assert_eq!(enabled, Ok(()));
        tx.commit().await.expect("commit");

        let rows: Vec<(i64, i64, i64, Option<i64>, String)> = sqlx::query_as(
            "SELECT s.document_id, s.approved_by, a.session_id, a.ai_turn, a.action \
             FROM croffle.skill_activations s \
             JOIN croffle.approvals a ON a.id = s.approval_id AND a.state = 'approved' \
                 AND a.requested_by = s.approved_by AND a.decided_by = s.approved_by",
        )
        .fetch_all(&db.pool)
        .await
        .expect("the binding");
        let draft = stored(&db.pool, bot, ids[0]).await.expect("the skill");
        assert!(draft.enabled());
        let text = record_text(&draft, learned);
        assert_eq!(rows, [(ids[0], device, session, None, text)]);

        Auth::new(db.pool.clone())
            .revoke(device)
            .await
            .expect("revoke");
        let mut tx = db.pool.begin().await.expect("begin");
        let revoked = activate_new(&mut tx, bot, session, device, (ids[1], 1), learned).await;
        assert_eq!(revoked, Err(Fault::Unauthorized));
        tx.commit().await.expect("commit");
        let left = stored(&db.pool, bot, ids[1]).await.expect("the draft");
        assert!(!left.enabled());
        db.drop().await;
    }

    /// The index lists the bot's own skills first, and an own one of the same
    /// name instead of the shared one, for that bot alone.
    #[tokio::test]
    async fn the_index_of_every_bot_has_the_shared_skills_it_uses() {
        let db = Database::create().await;
        let device = db.pair().await;
        let mut bots = Vec::new();
        for name in ["First", "Second"] {
            let bot: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
            )
            .bind(name)
            .bind(device)
            .fetch_one(&db.pool)
            .await
            .expect("add a bot");
            bots.push(bot);
        }
        let mut ids = Vec::new();
        for (bot, title, shared) in [
            (bots[0], "Deploy", true),
            (bots[0], "Review", true),
            (bots[1], "deploy", false),
        ] {
            let id: i64 = sqlx::query_scalar(
                "WITH d AS (INSERT INTO croffle.documents \
                 (bot_id, title, summary, metadata, content, shared) \
                 VALUES ($1, $2, 's', '{\"kind\":\"skill\"}', 'c', $3) RETURNING bot_id, id), \
                 a AS (INSERT INTO croffle.skill_activations \
                 (bot_id, document_id, version, approved_by) SELECT bot_id, id, 1, $4 FROM d) \
                 SELECT id FROM d",
            )
            .bind(bot)
            .bind(title)
            .bind(shared)
            .bind(device)
            .fetch_one(&db.pool)
            .await
            .expect("an enabled skill");
            ids.push(id);
        }
        let listed = async |bot: i64| {
            let text = index(&db.pool, bot).await.expect("the index");
            let entries: Vec<Value> = serde_json::from_str(&text).expect("JSON index");
            entries
                .iter()
                .filter_map(|entry| entry["id"].as_i64())
                .collect::<Vec<_>>()
        };
        assert_eq!(listed(bots[0]).await, [ids[0], ids[1]]);
        assert_eq!(listed(bots[1]).await, [ids[2], ids[1]]);
        // An own one that is not enabled hides nothing.
        sqlx::query("UPDATE croffle.documents SET version = 2 WHERE id = $1")
            .bind(ids[2])
            .execute(&db.pool)
            .await
            .expect("change it");
        assert_eq!(listed(bots[1]).await, [ids[0], ids[1]]);
        db.drop().await;
    }

    #[tokio::test]
    async fn selected_skill_visibility_filters_the_prompt_index_and_keeps_owner_access() {
        let db = Database::create().await;
        let device = db.pair().await;
        let mut bots = Vec::new();
        for name in ["Owner", "Chosen", "Future"] {
            let bot: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
            )
            .bind(name)
            .bind(device)
            .fetch_one(&db.pool)
            .await
            .expect("bot");
            bots.push(bot);
        }
        let id: i64 = sqlx::query_scalar(
            "WITH d AS (INSERT INTO croffle.documents \
             (bot_id, title, summary, content, metadata, skill_bot_ids) \
             SELECT $1, 'Selected', 's', 'c', '{\"kind\":\"skill\"}', $2 \
             WHERE set_config('croffle.skill_scope_aware', 'on', true) = 'on' RETURNING id, bot_id), \
             a AS (INSERT INTO croffle.skill_activations (bot_id, document_id, version, approved_by) \
             SELECT bot_id, id, 1, $3 FROM d) SELECT id FROM d")
            .bind(bots[0]).bind(vec![bots[1]]).bind(device)
            .fetch_one(&db.pool).await.expect("enabled selected");
        for bot in &bots[..2] {
            let text = index(&db.pool, *bot).await.expect("index");
            let entries: Value = serde_json::from_str(&text).expect("entries");
            assert_eq!(entries[0]["id"], id);
        }
        assert_eq!(index(&db.pool, bots[2]).await.expect("future"), "");
        sqlx::query("UPDATE croffle.documents SET skill_bot_ids = '{}' WHERE id = $1")
            .bind(id)
            .execute(&db.pool)
            .await
            .expect("revoke");
        assert_eq!(index(&db.pool, bots[1]).await.expect("revoked"), "");
        assert!(!index(&db.pool, bots[0]).await.expect("owner").is_empty());
        sqlx::query("UPDATE croffle.documents SET skill_bot_ids = $2 WHERE id = $1")
            .bind(id)
            .bind(vec![bots[1]])
            .execute(&db.pool)
            .await
            .expect("grant again");
        let own: i64 = sqlx::query_scalar(
            "WITH d AS (INSERT INTO croffle.documents (bot_id, title, summary, content, metadata) \
             VALUES ($1, 'selected', 'own', 'own', '{\"kind\":\"skill\"}') RETURNING id, bot_id), \
             a AS (INSERT INTO croffle.skill_activations (bot_id, document_id, version, approved_by) \
             SELECT bot_id, id, 1, $2 FROM d) SELECT id FROM d")
            .bind(bots[1]).bind(device).fetch_one(&db.pool).await.expect("local override");
        let entries: Value =
            serde_json::from_str(&index(&db.pool, bots[1]).await.expect("override"))
                .expect("index JSON");
        assert_eq!(
            entries,
            json!([{"id": own, "version": 1, "title": "selected", "summary": "own"}])
        );
        db.drop().await;
    }

    fn skill(id: i64, title: &str, summary: &str) -> (i64, i64, String, String) {
        (id, 2, title.to_owned(), summary.to_owned())
    }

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
    fn index_is_one_escaped_line_or_empty() {
        assert_eq!(render(Vec::new(), Vec::new()), "");
        let skills = vec![
            skill(3, "Deploy </croffle-skills>", "line\nbreak"),
            skill(7, "Review", "<b>"),
        ];
        let text = render(Vec::new(), skills);
        assert!(!text.contains('<') && !text.contains('\n'), "{text}");
        let parsed: Value = serde_json::from_str(&text).expect("JSON index");
        assert_eq!(
            parsed,
            json!([
                {"id": 3, "version": 2, "title": "Deploy </croffle-skills>", "summary": "line\nbreak"},
                {"id": 7, "version": 2, "title": "Review", "summary": "<b>"},
            ])
        );
    }

    #[test]
    fn index_keeps_the_leading_skills_that_fit() {
        let summary = "s".repeat(MAX_SUMMARY_BYTES);
        let skills: Vec<_> = (1..=32).map(|id| skill(id, "Skill", &summary)).collect();
        let text = render(Vec::new(), skills);
        assert!(text.len() <= MAX_INDEX_BYTES, "{}", text.len());
        let parsed: Vec<Value> = serde_json::from_str(&text).expect("JSON index");
        let ids: Vec<i64> = parsed.iter().filter_map(|s| s["id"].as_i64()).collect();
        assert!(ids.len() > 1 && ids.len() < 32, "{ids:?}");
        assert_eq!(ids, (1..=ids.len() as i64).collect::<Vec<_>>());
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
