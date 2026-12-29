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
//! nothing else writes a binding. SOUL and MEMORY are never skills. An
//! active skill's id, version, title, and summary reach the bot's chat
//! prompts through [`index`]; its body is read on demand. A skill grants no
//! permission and no approval.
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

use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{PgExecutor, PgPool, Postgres, Transaction};

use super::channel::{self, Guide};
use super::{manage, parse};
use crate::Fault;
use crate::auth::Auth;

mod topics;

/// How the agent's `croffle` tool uses skills.
pub(super) const HELP: &str = "/skill <JSON object> drafts and enables this bot's skills: \
reusable instructions stored as documents with metadata.kind \"skill\"; never add bot_id or \
session_id. op is one of: \
{\"op\":\"create\",\"title\":\"…\",\"summary\":\"…\",\"content\":\"<Markdown>\"} drafts a \
disabled skill; \
{\"op\":\"list\",\"enabled\"?:bool,\"limit\"?:1-50 (20),\"offset\"?:n} answers \
{\"skills\":[Skill],\"next\":offset|null,\"builtin\"?:[{\"name\",\"summary\"}]}, ordered by id; \
{\"op\":\"read\",\"id\":n,\"content_offset\"?:n} answers a Skill with content and updated_at; \
{\"op\":\"read\",\"name\":\"<builtin name>\"} answers that built-in skill's content, and with \
name manage how to use /manage; \
{\"op\":\"update\",\"id\":n,\"version\":n,\"title\"?,\"summary\"?,\"content\"?} changes the given \
fields; \
{\"op\":\"enable\",\"id\":n,\"version\":n} enables that exact version, after the user's approval \
where the engine requires one; \
{\"op\":\"disable\",\"id\":n,\"version\":n} disables it. \
Other ops answer a Skill {id,version,title,summary,enabled,approved_version}. Titles are 1 to \
180 characters on one line, summaries 1 to 512 bytes, content 1 byte to 8 KiB for create, \
update, and enable. Imported drafts can be longer: read all pages before editing and ask \
the user before shortening one to enable it. version is the \
one you last read; a stale one is conflict. enabled is true only while the approved version is \
the current one: any change, by /skill or /doc, disables the skill until it is enabled \
again. Enable only when the user asked for it. Content is sent 16 KiB at a time with \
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    title: String,
    summary: String,
    content: String,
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

/// `enable` and `disable`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    id: i64,
    version: i64,
}

/// A skill of the turn's bot as stored now.
struct Skill {
    id: i64,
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

    /// The Skill answer, without content.
    fn view(&self) -> Value {
        json!({
            "id": self.id,
            "version": self.version,
            "title": self.title,
            "summary": self.summary,
            "enabled": self.enabled(),
            "approved_version": self.approved,
        })
    }
}

/// Runs the `/skill` request of the turn's bot. `Invalid` for unknown
/// fields, out-of-bounds values, and ids that are no skill of the bot;
/// `Conflict` for a stale version; `Limited` for enabling a skill whose
/// summary or body is too long to show; `Forbidden` for a denied enable.
pub(super) async fn execute(
    context: &super::Context<'_>,
    op: &str,
    body: Value,
) -> Result<Value, Fault> {
    match op {
        "create" => create(context, parse(body)?).await,
        "list" => list(context, parse(body)?).await,
        "read" => read(context, parse(body)?).await,
        "update" => update(context, parse(body)?).await,
        "enable" => {
            let target = match parse::<Target>(body) {
                Ok(target) => target,
                Err(fault) => return refused(context, fault).await,
            };
            enable(context, target).await
        }
        "disable" => disable(context, parse(body)?).await,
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
    let rows: Vec<(i64, i64, String, String, Option<i64>)> = sqlx::query_as(concat!(
        "SELECT d.id, d.version, d.title, d.summary, a.version \
         FROM croffle.documents d \
         LEFT JOIN croffle.skill_activations a ON a.bot_id = d.bot_id AND a.document_id = d.id \
         WHERE d.bot_id = $1 AND ",
        skill!(),
        " AND ($2::boolean IS NULL OR (a.version IS NOT DISTINCT FROM d.version) = $2) \
         ORDER BY d.id LIMIT $3 OFFSET $4"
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
    for (id, version, title, summary, approved) in rows.into_iter().take(limit) {
        let skill = Skill {
            id,
            version,
            title,
            summary,
            content: String::new(),
            approved,
            updated_at: String::new(),
        }
        .view();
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
    let mut edit = Map::new();
    if let Some(value) = &request.title {
        edit.insert("title".to_owned(), title(value)?.into());
    }
    if let Some(value) = request.summary {
        summary(&value)?;
        edit.insert("summary".to_owned(), value.into());
    }
    if let Some(value) = request.content {
        content(&value)?;
        edit.insert("content".to_owned(), value.into());
    }
    if edit.is_empty() {
        return Err(Fault::Invalid);
    }
    // A skill at this version; the edit itself compares the version again.
    let skill = current(context, request.id).await?;
    if skill.version != request.version {
        return Err(Fault::Conflict);
    }
    edit.insert("op".to_owned(), "edit".into());
    edit.insert("id".to_owned(), request.id.into());
    edit.insert("version".to_owned(), request.version.into());
    context.document(Value::Object(edit)).await?;
    Ok(current(context, request.id).await?.view())
}

/// Binds `target`'s current version, with an approval of exactly its
/// title, summary, and body. Under `Auto` the caller records the outcome.
/// Under `Manual` it asks the user to approve them first and records every
/// outcome itself: a refusal before the approval as an `error` event, the
/// approved outcome as a `result` or `error` event with the approval ID. A
/// denial is already recorded by its decision.
async fn enable(context: &super::Context<'_>, target: Target) -> Result<Value, Fault> {
    let skill = match current(context, target.id).await {
        Ok(skill) if skill.version != target.version => {
            return refused(context, Fault::Conflict).await;
        }
        Ok(skill) => skill,
        Err(fault) => return refused(context, fault).await,
    };
    let enabled = format!("skill {} version {} enabled", skill.id, skill.version);
    if skill.enabled() {
        if context.manual() {
            super::record(context, context.device, 0, Ok(enabled.as_str())).await?;
        }
        return Ok(skill.view());
    }
    if let Err(fault) = enableable(&skill) {
        return refused(context, fault).await;
    }
    if !context.manual() {
        activate(context, None, &skill).await?;
        return Ok(current(context, skill.id).await?.view());
    }
    let auth = Auth::new(context.pool.clone());
    let (decider, approval) = super::approve(context, &auth, &approval_text(&skill), None).await?;
    let outcome = activate(context, Some((decider, approval)), &skill).await;
    super::record(
        context,
        decider,
        approval,
        outcome
            .as_ref()
            .map(|_| enabled.as_str())
            .map_err(|fault| *fault),
    )
    .await?;
    outcome?;
    Ok(current(context, skill.id).await?.view())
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
    lock_skill(tx, bot, [device, device], id, version).await?;
    let skill = stored(&mut **tx, bot, id).await?;
    enableable(&skill)?;
    let text = record_text(&skill, origin);
    let approval = super::preapproved(tx, session, device, None, &text).await?;
    bind(tx, bot, &skill, approval, device).await
}

/// Binds the approved version of `skill` once the turn still runs, both
/// devices are active, and the skill still has that version. `decision` is
/// the deciding device and approval ID of a manual approval; without one,
/// the approval is stored here as decided by the turn's device. The locks
/// hold until commit, so no edit, revocation, or end of the turn slips in
/// between.
async fn activate(
    context: &super::Context<'_>,
    decision: Option<(i64, i64)>,
    skill: &Skill,
) -> Result<(), Fault> {
    let decider = decision.map_or(context.device, |(decider, _)| decider);
    let mut tx = context.pool.begin().await?;
    lock_version(context, &mut tx, decider, skill.id, skill.version).await?;
    let approval = match decision {
        Some((_, approval)) => approval,
        None => super::approved(&mut tx, context, &approval_text(skill)).await?,
    };
    bind(&mut tx, context.bot, skill, approval, decider).await?;
    tx.commit().await?;
    Ok(())
}

/// Makes `approval`, decided by `decider`, the binding of `skill` at its
/// version. The caller holds the locks of [`lock_skill`].
async fn bind(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    skill: &Skill,
    approval: i64,
    decider: i64,
) -> Result<(), Fault> {
    sqlx::query(
        "INSERT INTO croffle.skill_activations \
         (bot_id, document_id, version, approval_id, approved_by) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (bot_id, document_id) DO UPDATE SET version = EXCLUDED.version, \
         approval_id = EXCLUDED.approval_id, approved_by = EXCLUDED.approved_by, \
         created_at = now()",
    )
    .bind(bot)
    .bind(skill.id)
    .bind(skill.version)
    .bind(approval)
    .bind(decider)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Keep the live turn, participating devices and exact version stable
/// through either change of the activation binding.
async fn lock_version(
    context: &super::Context<'_>,
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    id: i64,
    expected: i64,
) -> Result<(), Fault> {
    super::running(&mut **tx, context).await?;
    lock_skill(tx, context.bot, [context.device, device], id, expected).await
}

/// Keeps `devices`, which may be the same one twice, active and skill `id`
/// of `bot` at version `expected` until `tx` ends. `Unauthorized` for an
/// inactive device, `Invalid` for no skill, `Conflict` for another version.
async fn lock_skill(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    devices: [i64; 2],
    id: i64,
    expected: i64,
) -> Result<(), Fault> {
    let active: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM croffle.devices \
         WHERE id = ANY($1) AND kind = 'device' FOR SHARE",
    )
    .bind(devices.as_slice())
    .fetch_all(&mut **tx)
    .await?;
    if active.len() != 1 + usize::from(devices[0] != devices[1]) {
        return Err(Fault::Unauthorized);
    }
    let version: Option<i64> = sqlx::query_scalar(concat!(
        "SELECT d.version FROM croffle.documents d WHERE d.bot_id = $1 AND d.id = $2 AND ",
        skill!(),
        " FOR SHARE"
    ))
    .bind(bot)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    match version {
        None => Err(Fault::Invalid),
        Some(version) if version != expected => Err(Fault::Conflict),
        Some(_) => Ok(()),
    }
}

/// Drops the binding of `target` at its current version.
async fn disable(context: &super::Context<'_>, target: Target) -> Result<Value, Fault> {
    let mut tx = context.pool.begin().await?;
    lock_version(context, &mut tx, context.device, target.id, target.version).await?;
    sqlx::query("DELETE FROM croffle.skill_activations WHERE bot_id = $1 AND document_id = $2")
        .bind(context.bot)
        .bind(target.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(current(context, target.id).await?.view())
}

/// Answers `fault` of an `enable` refused before its approval, recorded
/// here under `Manual` and by the caller under `Auto`.
async fn refused(context: &super::Context<'_>, fault: Fault) -> Result<Value, Fault> {
    if context.manual() {
        super::record(context, context.device, 0, Err(fault)).await?;
    }
    Err(fault)
}

/// The approval text of enabling `skill`.
fn approval_text(skill: &Skill) -> String {
    with_text(
        skill,
        "/skill enable:",
        "Approve only this exact text: once enabled, its title and summary are shown to this \
         bot's AI in every chat and it may follow the body. It grants no permissions; any later \
         change disables it.",
    )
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
    with_text(skill, action, decision)
}

/// `action` on `skill`, then `note` and its exact title, summary, and body,
/// each multi-line field preceded by its byte length so no field can fake
/// the next one.
fn with_text(skill: &Skill, action: &str, note: &str) -> String {
    format!(
        "{action} skill {id} version {version} of this bot. {note}\n\
         title: {title}\n\
         summary ({summary_bytes} bytes):\n{summary}\n\
         body ({content_bytes} bytes):\n{content}",
        id = skill.id,
        version = skill.version,
        title = skill.title,
        summary_bytes = skill.summary.len(),
        summary = skill.summary,
        content_bytes = skill.content.len(),
        content = skill.content,
    )
}

/// Skill `id` of the turn's bot, as stored now; `Invalid` when the bot has
/// no such skill.
async fn current(context: &super::Context<'_>, id: i64) -> Result<Skill, Fault> {
    stored(context.pool, context.bot, id).await
}

/// Skill `id` of `bot` as `db` sees it; `Invalid` when the bot has no such
/// skill.
async fn stored(db: impl PgExecutor<'_>, bot: i64, id: i64) -> Result<Skill, Fault> {
    let row: Option<(i64, String, String, String, Option<i64>, String)> = sqlx::query_as(concat!(
        "SELECT d.version, d.title, d.summary, d.content, a.version, \
             to_char(d.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') \
             FROM croffle.documents d \
             LEFT JOIN croffle.skill_activations a \
             ON a.bot_id = d.bot_id AND a.document_id = d.id \
             WHERE d.bot_id = $1 AND d.id = $2 AND ",
        skill!()
    ))
    .bind(bot)
    .bind(id)
    .fetch_optional(db)
    .await?;
    let (version, title, summary, content, approved, updated_at) = row.ok_or(Fault::Invalid)?;
    Ok(Skill {
        id,
        version,
        title,
        summary,
        content,
        approved,
        updated_at,
    })
}

/// The active skills of `bot` for its chat prompts: an empty string when
/// there are none, else one line of compact JSON, an array of `{name,
/// summary}` for each built-in skill of its managed channels, then `{id,
/// version, title, summary}` ordered by id, with every `<` written as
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
         WHERE a.bot_id = $1 AND ",
        skill!(),
        " ORDER BY d.id LIMIT $2"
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
        let skill = Skill {
            id: i64::MAX,
            version: i64::MAX,
            title: "가".repeat(MAX_TITLE_CHARS),
            summary: "s".repeat(MAX_SUMMARY_BYTES),
            content: "c".repeat(MAX_CONTENT_BYTES),
            approved: None,
            updated_at: String::new(),
        };
        for text in [
            approval_text(&skill),
            record_text(&skill, Origin::Learned),
            record_text(&skill, Origin::Imported),
        ] {
            assert!(text.len() <= croffle_proto::MAX_CHAT_TEXT_BYTES);
        }
    }
}
