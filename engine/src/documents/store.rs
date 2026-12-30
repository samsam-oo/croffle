//! Document rows: validated front matter, compare-and-set writes with
//! version snapshots, outbound links with derived backlinks, event
//! provenance, the SOUL and MEMORY roles of each bot, and the USER profile
//! all bots share.
//!
//! [`read`] answers `context`, `read`, and `history`; [`write`] runs
//! `create`, `edit`, and `link`, and [`review`] the engine's own `create`
//! and `edit`, in the caller's transaction and never commit. Requests are
//! JSON objects with an `op` and no unknown fields; JSON `null` counts as
//! an omitted field.
//!
//! A Document answer is one JSON object: `id`, `bot_id` (`null` for USER),
//! `version`, `role` (`"soul"`, `"memory"`, `"user"`, or `null`), `title`,
//! `summary`, `tags`,
//! `aliases`, `status`, `metadata`, `content`, `links` (outbound IDs,
//! ascending), `backlinks` (the 256 newest linking IDs, ascending),
//! `sources` (the 256 newest cursors of events that still show, newest
//! first), `created_at`,
//! and `updated_at` (UTC, `YYYY-MM-DDTHH:MM:SS.mmmZ`). An earlier version
//! read with `read {id, version}` carries that version's fields and links
//! plus `current_version`, without `backlinks` and `sources`. Every answer
//! comes from one statement, so it is one consistent snapshot.
//!
//! Writes:
//!
//! - `edit` and `link` lock the row, then compare `version` with the stored
//!   one ([`Fault::Conflict`] when stale). A change stores the previous
//!   fields and links as a `document_versions` snapshot attributed to the
//!   changing device and AI turn, bumps `version`, and rewrites only the
//!   changed columns and links. A change to nothing stores no version.
//! - `links` replaces the outbound list; `link` adds or removes one target.
//!   Targets are other documents of the same bot, but none it shares.
//! - `sources` adds `croffle.events` cursors of the same bot; provenance is
//!   never removed.
//! - New or changed content is rechunked for semantic search in the same
//!   transaction.
//!
//! Roles: SOUL and MEMORY keep their title and status `active`, hold at most
//! [`MAX_CONTENT_BYTES`] of content and [`MAX_CONTEXT_SUMMARY_BYTES`] of
//! summary (or a full 160-character SOUL bio). A profile change versions
//! SOUL even if only the roster name, photo or look changed, without
//! copying a photo or look into any document. USER is the one row
//! without a bot, read and edited through any bot except by the idle
//! reviewer, to which it does not exist: an edit changes only its content,
//! of at most [`MAX_USER_BYTES`], and never
//! gives it links or sources; it is never rechunked, so search never finds
//! it, and links never reach it. An agent changes SOUL only with
//! `approved`; through [`write`] the idle reviewer only edits MEMORY
//! ([`Fault::Forbidden`] otherwise). Unknown IDs and IDs of another bot are
//! [`Fault::Invalid`], like any out-of-bounds field. The `history` of USER
//! names the AI turn of a version only when it is a turn of the asking bot.
//!
//! A shared skill (`"shared": true` in its answer, a field no other document
//! has) belongs to the bot `bot_id` it came from, and every bot reads and
//! edits it by ID. It keeps its kind and has no links: an edit with `links`,
//! `sources`, or `metadata`, and any `link`, is [`Fault::Invalid`], and the
//! idle reviewer never writes one ([`Fault::Forbidden`]). To another bot its
//! `sources`, and the links of its earlier versions, answer empty, and its
//! `history` names AI turns as that of USER does. No two that are not archived
//! have one title, whatever its case: [`Fault::Conflict`]. Only [`share`]
//! makes a skill shared or one bot's again.
//!
//! [`super::execute`] and [`super::review_write`] have already refused
//! credential-shaped strings; the serialized `metadata` is checked again
//! here, so a secret-named key and its value are seen together.
//!
//! Engine-made documents carry `"learned": true` and one [`Made`] `kind` in
//! their metadata. [`review`] creates them and edits no other document but
//! MEMORY. A learned skill draft also carries `reviewed`, the version the
//! engine wrote last: once anyone else changed the draft, or a skill
//! activation names it, it is the user's and the engine leaves it alone.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use sqlx::types::Json;
use sqlx::{PgExecutor, Postgres, Transaction};

use super::{Actor, profile};
use crate::ai::tools::skill;
use crate::{Fault, guard};

const MAX_TITLE_CHARS: usize = 180;
const MAX_SUMMARY_BYTES: usize = 2 * 1024;
pub(crate) const MAX_CONTENT_BYTES: usize = 64 * 1024;
const MAX_USER_BYTES: usize = 8 * 1024;
const MAX_CONTEXT_SUMMARY_BYTES: usize = 512;
const MAX_TAGS: usize = 32;
const MAX_TAG_CHARS: usize = 64;
const MAX_ALIASES: usize = 16;
const MAX_METADATA_BYTES: usize = 8 * 1024;
const MAX_LINKS: usize = 256;
const MAX_SOURCES: usize = 64;
const DEFAULT_HISTORY: i64 = 20;
const MAX_HISTORY: i64 = 100;
const STATUSES: [&str; 5] = ["active", "proposed", "accepted", "superseded", "archived"];

/// `to_char` of a timestamp column in UTC.
macro_rules! utc {
    ($column:literal) => {
        concat!(
            "to_char(",
            $column,
            " AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')"
        )
    };
}

/// Role of document `d`: `'soul'`, `'memory'`, `'user'`, or NULL.
macro_rules! role {
    () => {
        "CASE WHEN d.bot_id IS NULL THEN 'user' ELSE \
         (SELECT CASE d.id WHEN x.soul_document_id THEN 'soul' \
         WHEN x.memory_document_id THEN 'memory' END \
         FROM croffle.bot_contexts x WHERE x.bot_id = d.bot_id) END"
    };
}

/// SQL condition that document `d` is one `$bot` reaches: its own, a shared
/// skill, or USER when the boolean parameter `$user` holds ([`sees_user`]).
macro_rules! reachable {
    ($bot:literal, $user:literal) => {
        concat!(
            "(croffle.document_reachable(d, ",
            $bot,
            ") OR (d.bot_id IS NULL AND ",
            $user,
            "::boolean))"
        )
    };
}

/// Outbound links of document `d` as an ascending JSON array.
macro_rules! links {
    () => {
        "COALESCE((SELECT jsonb_agg(l.target_id ORDER BY l.target_id) \
         FROM croffle.document_links l WHERE l.source_id = d.id), '[]'::jsonb)"
    };
}

/// The Document answer of the current row `d`.
macro_rules! document {
    () => {
        concat!(
            "jsonb_build_object('id', d.id, 'bot_id', d.bot_id, 'version', d.version, \
             'role', ",
            role!(),
            ", 'title', d.title, 'summary', d.summary, 'tags', to_jsonb(d.tags), \
             'aliases', to_jsonb(d.aliases), 'status', d.status, 'metadata', d.metadata, \
             'content', d.content, 'links', ",
            links!(),
            ", 'backlinks', COALESCE((SELECT jsonb_agg(b.source_id ORDER BY b.source_id) \
             FROM (SELECT l.source_id FROM croffle.document_links l WHERE l.target_id = d.id \
             ORDER BY l.source_id DESC LIMIT 256) b), '[]'::jsonb), \
             'sources', COALESCE((SELECT jsonb_agg(s.event_cursor ORDER BY s.event_cursor DESC) \
             FROM (SELECT s.event_cursor FROM croffle.document_sources s \
             WHERE s.document_id = d.id AND EXISTS (\
             SELECT 1 FROM croffle.events e WHERE e.cursor = s.event_cursor) \
             ORDER BY s.event_cursor DESC LIMIT 256) s), '[]'::jsonb), \
             'created_at', ",
            utc!("d.created_at"),
            ", 'updated_at', ",
            utc!("d.updated_at"),
            ") || CASE WHEN d.shared OR d.skill_bot_ids IS NOT NULL THEN jsonb_build_object('shared', true, ",
            crate::ai::tools::skill::device::audience!("d"),
            ") ELSE '{}'::jsonb END"
        )
    };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Plain,
    Soul,
    Memory,
    User,
}

/// What an engine-made document is, by its metadata `kind`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Made {
    /// Details of one subject.
    Topic,
    /// Notes that MEMORY no longer holds.
    Archive,
    /// A draft of a skill.
    Skill,
}

impl Made {
    /// `None` for the metadata of any document not marked as engine-made.
    fn of(metadata: &Map<String, Value>) -> Option<Self> {
        if metadata.get("learned") != Some(&Value::Bool(true)) {
            return None;
        }
        match metadata.get("kind")?.as_str()? {
            "topic" => Some(Self::Topic),
            "archive" => Some(Self::Archive),
            "skill" => Some(Self::Skill),
            _ => None,
        }
    }
}

/// An operation without fields.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadRequest {
    id: i64,
    version: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HistoryRequest {
    id: i64,
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkRequest {
    id: i64,
    version: i64,
    target_id: i64,
    remove: Option<bool>,
}

/// The fields of `create` and `edit`; `id` and `version` only for `edit`.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    id: Option<i64>,
    version: Option<i64>,
    title: Option<String>,
    summary: Option<String>,
    tags: Option<Vec<String>>,
    aliases: Option<Vec<String>>,
    status: Option<String>,
    metadata: Option<Map<String, Value>>,
    content: Option<String>,
    links: Option<Vec<i64>>,
    sources: Option<Vec<i64>>,
}

/// The locked row an `edit` or `link` applies to; content is compared in
/// SQL and never loaded.
struct Current {
    version: i64,
    role: Role,
    shared: bool,
    title: String,
    summary: String,
    tags: Vec<String>,
    aliases: Vec<String>,
    status: String,
    metadata: Map<String, Value>,
    same_content: bool,
    links: Vec<i64>,
}

/// Answers `context`, `read`, and `history` of `actor` on `bot`'s
/// documents, and on USER when the actor [`sees_user`].
pub(super) async fn read<'e>(
    pool: impl PgExecutor<'e>,
    bot: i64,
    actor: Actor,
    request: Value,
) -> Result<Value, Fault> {
    let (op, body) = split(request)?;
    let user = sees_user(actor);
    let answer: Option<Option<Value>> = match op.as_str() {
        "context" => {
            let Empty {} = parse(body)?;
            sqlx::query_scalar(concat!(
                "SELECT jsonb_build_object('soul', (SELECT ",
                document!(),
                " FROM croffle.documents d WHERE d.id = c.soul_document_id), \
                 'memory', (SELECT ",
                document!(),
                " FROM croffle.documents d WHERE d.id = c.memory_document_id)) \
                 || CASE WHEN $2::boolean THEN jsonb_build_object('user', (SELECT ",
                document!(),
                " FROM croffle.documents d WHERE d.bot_id IS NULL)) ELSE '{}'::jsonb END \
                 FROM croffle.bot_contexts c WHERE c.bot_id = $1"
            ))
            .bind(bot)
            .bind(user)
            .fetch_optional(pool)
            .await?
        }
        "read" => {
            let request: ReadRequest = parse(body)?;
            sqlx::query_scalar(concat!(
                "SELECT CASE WHEN $3::bigint IS NULL OR $3 = d.version THEN ",
                document!(),
                " ELSE (SELECT v.snapshot || jsonb_build_object('id', d.id, \
                 'bot_id', d.bot_id, 'version', v.version, 'current_version', d.version, \
                 'role', ",
                role!(),
                ", 'created_at', ",
                utc!("d.created_at"),
                ") || CASE WHEN d.shared OR d.skill_bot_ids IS NOT NULL THEN jsonb_build_object('shared', true, ",
                crate::ai::tools::skill::device::audience!("d"),
                ") ELSE '{}'::jsonb END FROM croffle.document_versions v \
                 WHERE v.document_id = d.id AND v.version = $3) END \
                 FROM croffle.documents d WHERE d.id = $1 AND ",
                reachable!("$2", "$4")
            ))
            .bind(request.id)
            .bind(bot)
            .bind(request.version)
            .bind(user)
            .fetch_optional(pool)
            .await?
        }
        "history" => {
            let request: HistoryRequest = parse(body)?;
            let limit = request.limit.unwrap_or(DEFAULT_HISTORY);
            let offset = request.offset.unwrap_or(0);
            if !(1..=MAX_HISTORY).contains(&limit) || offset < 0 {
                return Err(Fault::Invalid);
            }
            sqlx::query_scalar(concat!(
                "SELECT jsonb_build_object('versions', COALESCE((\
                 SELECT jsonb_agg(to_jsonb(h) ORDER BY h.version DESC) FROM (\
                 SELECT * FROM (\
                 SELECT d.version, d.title, d.status, ",
                utc!("d.updated_at"),
                " AS updated_at, NULL::text AS replaced_at, NULL::bigint AS replaced_by, \
                 NULL::bigint AS replaced_turn \
                 UNION ALL \
                 SELECT v.version, v.snapshot->>'title', v.snapshot->>'status', \
                 v.snapshot->>'updated_at', ",
                utc!("v.created_at"),
                ", v.actor_id, CASE WHEN (d.bot_id IS NOT NULL AND NOT d.shared AND d.skill_bot_ids IS NULL) OR EXISTS (\
                 SELECT 1 FROM croffle.events e WHERE e.cursor = v.ai_turn AND e.bot_id = $2) \
                 THEN v.ai_turn END FROM croffle.document_versions v \
                 WHERE v.document_id = d.id) a \
                 ORDER BY a.version DESC LIMIT $3 OFFSET $4) h), '[]'::jsonb)) \
                 FROM croffle.documents d WHERE d.id = $1 AND ",
                reachable!("$2", "$5")
            ))
            .bind(request.id)
            .bind(bot)
            .bind(limit)
            .bind(offset)
            .bind(user)
            .fetch_optional(pool)
            .await?
        }
        _ => return Err(Fault::Invalid),
    };
    let mut answer = answer.flatten().ok_or(Fault::Invalid)?;
    if op == "read" {
        withhold(&mut answer, bot);
    }
    Ok(answer)
}

/// Empties what a shared skill of another bot than `bot` says about that
/// bot's chats and notes.
fn withhold(document: &mut Value, bot: i64) {
    if document["shared"] == true && document["bot_id"] != bot {
        for field in ["links", "sources"] {
            if let Some(ids) = document.get_mut(field) {
                *ids = Value::Array(Vec::new());
            }
        }
    }
}

/// Makes skill `id` shared or, for `owner`, a skill of that bot alone, as a
/// demoted one is. Its text, version, sources, and activation stay; links in
/// either direction go, since they name notes of the bot it came from. The
/// caller holds the row's lock and has checked that it is a skill.
/// [`Fault::Conflict`] when another shared skill has its title, which spoils
/// `tx`.
pub(crate) async fn share(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    owner: Option<i64>,
) -> Result<(), Fault> {
    sqlx::query("DELETE FROM croffle.document_links WHERE source_id = $1 OR target_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "UPDATE croffle.documents SET shared = $2::bigint IS NULL, \
         skill_bot_ids = NULL, bot_id = COALESCE($2, bot_id) WHERE id = $1",
    )
    .bind(id)
    .bind(owner)
    .execute(&mut **tx)
    .await
    .map_err(taken)?;
    Ok(())
}

/// The fault of a write that may give a shared skill the title of another.
fn taken(error: sqlx::Error) -> Fault {
    if error
        .as_database_error()
        .is_some_and(|e| e.constraint() == Some("documents_shared_title"))
    {
        Fault::Conflict
    } else {
        Fault::from(error)
    }
}

/// Runs `create`, `edit`, or `link` of `actor` on `bot`'s documents inside
/// `tx` and answers the resulting Document. The caller commits.
pub(super) async fn write(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    actor: Actor,
    request: Value,
) -> Result<Value, Fault> {
    let (op, body) = split(request)?;
    let id = match op.as_str() {
        "create" => {
            authorize(actor, Role::Plain)?;
            create(tx, bot, normalize(parse(body)?)?, false).await?
        }
        "edit" => {
            let mut body = body;
            let mode = if matches!(actor, Actor::Agent { approved: true, .. })
                && let Some(name) = body
                    .as_object_mut()
                    .and_then(|body| body.remove("bot_name"))
            {
                Edit::Profile {
                    name: parse(name)?,
                    photo: None,
                    look: None,
                }
            } else {
                Edit::Document
            };
            edit(tx, bot, actor, normalize(parse(body)?)?, None, mode).await?
        }
        "link" => {
            let request: LinkRequest = parse(body)?;
            let change = Change {
                id: Some(request.id),
                version: Some(request.version),
                ..Change::default()
            };
            let target = (request.target_id, request.remove.unwrap_or(false));
            edit(tx, bot, actor, change, Some(target), Edit::Document).await?
        }
        _ => return Err(Fault::Invalid),
    };
    let mut document = document(tx, id).await?;
    withhold(&mut document, bot);
    Ok(document)
}

/// Runs a `create` or `edit` that the engine generated for the idle review
/// `actor` on `bot`'s documents inside `tx` and answers the resulting
/// Document. The caller commits.
///
/// - `create` makes an engine-made document: `metadata` is exactly `kind`
///   and `learned`.
/// - `edit` changes only the content, links, and sources of MEMORY, or
///   anything but the metadata of an engine-made document. Any other
///   document is [`Fault::Forbidden`], and so is a skill draft that has an
///   activation, whatever its version, or that somebody else changed.
/// - The status is `active` or `archived`. A skill's summary and content are
///   within what `/skill enable` accepts.
/// - `sources` are `assistant` events of direct chats, or answers on Discord
///   in `croffle.discord_turns`.
pub(super) async fn review(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    actor: Actor,
    request: Value,
) -> Result<Value, Fault> {
    if !matches!(actor, Actor::Idle { .. }) {
        return Err(Fault::Forbidden);
    }
    let (op, body) = split(request)?;
    let mut change = normalize(parse(body)?)?;
    let id = match op.as_str() {
        "create" => {
            generated(&mut change)?;
            create(tx, bot, change, true).await?
        }
        "edit" => edit(tx, bot, actor, change, None, Edit::Review).await?,
        _ => return Err(Fault::Invalid),
    };
    document(tx, id).await
}

/// The Document answer of document `id` as `tx` sees it.
async fn document(tx: &mut Transaction<'_, Postgres>, id: i64) -> Result<Value, Fault> {
    sqlx::query_scalar(concat!(
        "SELECT ",
        document!(),
        " FROM croffle.documents d WHERE d.id = $1"
    ))
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(Fault::from)
}

/// A reviewed plain note, using the same front matter and search indexing
/// as `create`. An import never supplies metadata, sources, roles or IDs.
pub(super) struct NewNote(Change);

impl NewNote {
    pub(super) fn checked(title: String, content: String) -> Result<Self, Fault> {
        if content.trim().is_empty() {
            return Err(Fault::Invalid);
        }
        text(&content, MAX_CONTENT_BYTES)?;
        let title = label(&title, MAX_TITLE_CHARS)?;
        guard::check(&title)?;
        guard::check(&content)?;
        Ok(Self(Change {
            title: Some(title),
            content: Some(content),
            ..Change::default()
        }))
    }

    pub(super) async fn insert(
        self,
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
    ) -> Result<i64, Fault> {
        create(tx, bot, self.0, false).await
    }
}

/// Stores a new document of `bot` that the caller may write; `review` for
/// one that [`review`] generated.
async fn create(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    change: Change,
    review: bool,
) -> Result<i64, Fault> {
    let (None, None, Some(title), Some(content)) =
        (change.id, change.version, change.title, change.content)
    else {
        return Err(Fault::Invalid);
    };
    let links = change.links.unwrap_or_default();
    check_targets(tx, bot, &links).await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.documents \
         (bot_id, title, summary, tags, aliases, status, metadata, content) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(bot)
    .bind(&title)
    .bind(change.summary.unwrap_or_default())
    .bind(change.tags.unwrap_or_default())
    .bind(change.aliases.unwrap_or_default())
    .bind(change.status.as_deref().unwrap_or("active"))
    .bind(Json(change.metadata.unwrap_or_default()))
    .bind(&content)
    .fetch_one(&mut **tx)
    .await?;
    add_links(tx, bot, id, &links).await?;
    add_sources(tx, bot, id, &change.sources.unwrap_or_default(), review).await?;
    super::embeddings::rechunk(tx, id, &content).await?;
    Ok(id)
}

enum Edit {
    Document,
    Review,
    /// A paired device sets the photo and look; the agent never reads or
    /// writes them.
    Profile {
        name: String,
        photo: Option<String>,
        look: Option<String>,
    },
}

/// A profile save is a single compare-and-set on the bot's actual SOUL.
pub(super) async fn save_profile(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    device: i64,
    soul: i64,
    save: profile::Save,
) -> Result<(), Fault> {
    let change = normalize(Change {
        id: Some(soul),
        version: Some(save.version),
        summary: Some(save.bio),
        content: Some(save.soul),
        ..Change::default()
    })?;
    let mode = Edit::Profile {
        name: save.name,
        photo: Some(save.photo),
        look: save.look,
    };
    edit(tx, bot, Actor::Device(device), change, None, mode).await?;
    Ok(())
}

/// Applies `change`, or adds or removes the `(target, remove)` link, to the
/// document it names when the stored version is still the one it names, and
/// answers the document's ID.
async fn edit(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    actor: Actor,
    change: Change,
    target: Option<(i64, bool)>,
    mode: Edit,
) -> Result<i64, Fault> {
    let review = matches!(mode, Edit::Review);
    let (Some(id), Some(version)) = (change.id, change.version) else {
        return Err(Fault::Invalid);
    };
    let current = lock(tx, bot, sees_user(actor), id, change.content.as_deref()).await?;
    if !review {
        authorize(actor, current.role)?;
    }
    if current.version != version {
        return Err(Fault::Conflict);
    }
    let made = if review {
        reviewable(tx, id, &current, &change).await?
    } else {
        None
    };
    // USER is content-only: any other field, even an unchanged one, and
    // any link or source is refused.
    if current.role == Role::User
        && (target.is_some()
            || change.title.is_some()
            || change.summary.is_some()
            || change.tags.is_some()
            || change.aliases.is_some()
            || change.status.is_some()
            || change.metadata.is_some()
            || change.links.is_some()
            || change.sources.is_some()
            || change
                .content
                .as_ref()
                .is_some_and(|s| s.len() > MAX_USER_BYTES))
    {
        return Err(Fault::Invalid);
    }
    if current.shared
        && (target.is_some()
            || change.metadata.is_some()
            || change.links.is_some()
            || change.sources.is_some())
    {
        return Err(Fault::Invalid);
    }
    let links = match target {
        Some((target, true)) => Some(
            current
                .links
                .iter()
                .copied()
                .filter(|l| *l != target)
                .collect(),
        ),
        Some((target, false)) => {
            let mut links = current.links.clone();
            if let Err(at) = links.binary_search(&target) {
                links.insert(at, target);
            }
            ids(links, MAX_LINKS).map(Some)?
        }
        None => change.links,
    };
    // Only the fields that differ from the stored ones.
    let title = change.title.filter(|v| *v != current.title);
    // A legacy SOUL summary can exceed the profile editor's 160 characters.
    // Saving an unchanged preview must not silently truncate that summary.
    let summary = change.summary.filter(|v| {
        if matches!(mode, Edit::Profile { photo: Some(_), .. }) {
            v != profile::bio(&current.summary)
        } else {
            *v != current.summary
        }
    });
    let tags = change.tags.filter(|v| *v != current.tags);
    let aliases = change.aliases.filter(|v| *v != current.aliases);
    let status = change.status.filter(|v| *v != current.status);
    let mut metadata = change.metadata.filter(|v| *v != current.metadata);
    let content = change.content.filter(|_| !current.same_content);
    let links = links.filter(|v| *v != current.links);
    // SOUL, MEMORY, and USER.
    if current.role != Role::Plain {
        let long_summary = summary.as_ref().is_some_and(|s| {
            s.len() > MAX_CONTEXT_SUMMARY_BYTES
                && !(current.role == Role::Soul && profile::fits_bio(s))
        });
        if title.is_some() || status.is_some() || long_summary {
            return Err(Fault::Invalid);
        }
    }
    let profile_changed = match mode {
        Edit::Profile { name, photo, look } if current.role == Role::Soul => {
            profile::update_bot(tx, bot, &name, photo.as_deref(), look.as_deref()).await?
        }
        Edit::Profile { .. } => return Err(Fault::Invalid),
        Edit::Document | Edit::Review => false,
    };
    let sources = change.sources.unwrap_or_default();
    let changed = profile_changed
        || title.is_some()
        || summary.is_some()
        || tags.is_some()
        || aliases.is_some()
        || status.is_some()
        || metadata.is_some()
        || content.is_some()
        || links.is_some();
    if changed {
        if let Some(links) = &links {
            if links.contains(&id) {
                return Err(Fault::Invalid);
            }
            let added: Vec<i64> = links
                .iter()
                .copied()
                .filter(|l| current.links.binary_search(l).is_err())
                .collect();
            check_targets(tx, bot, &added).await?;
        }
        if made == Some(Made::Skill) {
            let mut stamped = current.metadata;
            stamped.insert("reviewed".to_owned(), (version + 1).into());
            metadata = Some(stamped);
        }
        sqlx::query(concat!(
            "INSERT INTO croffle.document_versions \
             (document_id, version, snapshot, actor_id, ai_turn) \
             SELECT d.id, d.version, jsonb_build_object('title', d.title, \
             'summary', d.summary, 'tags', to_jsonb(d.tags), 'aliases', to_jsonb(d.aliases), \
             'status', d.status, 'metadata', d.metadata, 'content', d.content, 'links', ",
            links!(),
            ", 'updated_at', ",
            utc!("d.updated_at"),
            "), $2, $3 FROM croffle.documents d WHERE d.id = $1"
        ))
        .bind(id)
        .bind(actor.device())
        .bind(actor.turn())
        .execute(&mut **tx)
        .await?;
        // NULL keeps a column, so unchanged values are not rewritten.
        sqlx::query(
            "UPDATE croffle.documents SET title = COALESCE($2, title), \
             summary = COALESCE($3, summary), tags = COALESCE($4, tags), \
             aliases = COALESCE($5, aliases), status = COALESCE($6, status), \
             metadata = COALESCE($7, metadata), content = COALESCE($8, content), \
             version = version + 1, updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(title)
        .bind(summary)
        .bind(tags)
        .bind(aliases)
        .bind(status)
        .bind(metadata.map(Json))
        .bind(content.as_deref())
        .execute(&mut **tx)
        .await
        .map_err(taken)?;
        if let Some(links) = &links {
            let removed: Vec<i64> = current
                .links
                .iter()
                .copied()
                .filter(|l| links.binary_search(l).is_err())
                .collect();
            if !removed.is_empty() {
                sqlx::query(
                    "DELETE FROM croffle.document_links \
                     WHERE source_id = $1 AND target_id = ANY($2)",
                )
                .bind(id)
                .bind(&removed)
                .execute(&mut **tx)
                .await?;
            }
            add_links(tx, bot, id, links).await?;
        }
    }
    add_sources(tx, bot, id, &sources, review).await?;
    // USER never enters search.
    if let Some(content) = content.filter(|_| current.role != Role::User) {
        super::embeddings::rechunk(tx, id, &content).await?;
    }
    Ok(id)
}

/// Checks and completes the `create` of an engine-made document.
fn generated(change: &mut Change) -> Result<(), Fault> {
    let metadata = change.metadata.as_mut().ok_or(Fault::Invalid)?;
    let made = Made::of(metadata).ok_or(Fault::Invalid)?;
    if metadata.len() != 2 {
        return Err(Fault::Invalid);
    }
    if made == Made::Skill {
        metadata.insert("reviewed".to_owned(), 1.into());
        if change.summary.is_none() {
            return Err(Fault::Invalid);
        }
    }
    bounded(change, made)
}

/// Checks that [`review`] may apply `change` to the locked document `id`,
/// and answers what it is, `None` for MEMORY. Enabling a skill locks its
/// document first, so none becomes active before `tx` ends.
async fn reviewable(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    current: &Current,
    change: &Change,
) -> Result<Option<Made>, Fault> {
    if current.shared {
        return Err(Fault::Forbidden);
    }
    let made = match current.role {
        Role::Plain => Made::of(&current.metadata).ok_or(Fault::Forbidden)?,
        Role::Memory
            if change.title.is_none()
                && change.summary.is_none()
                && change.tags.is_none()
                && change.aliases.is_none()
                && change.status.is_none()
                && change.metadata.is_none() =>
        {
            return Ok(None);
        }
        Role::Memory => return Err(Fault::Invalid),
        Role::Soul | Role::User => return Err(Fault::Forbidden),
    };
    if change.metadata.is_some() {
        return Err(Fault::Invalid);
    }
    bounded(change, made)?;
    if made == Made::Skill {
        let theirs = current.metadata.get("reviewed").and_then(Value::as_i64)
            != Some(current.version)
            || sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM croffle.skill_activations WHERE document_id = $1)",
            )
            .bind(id)
            .fetch_one(&mut **tx)
            .await?;
        if theirs {
            return Err(Fault::Forbidden);
        }
    }
    Ok(Some(made))
}

/// Checks the given fields of an engine-made document: its status, and for
/// a skill a summary and body that can be enabled as they are.
fn bounded(change: &Change, made: Made) -> Result<(), Fault> {
    let fits = |text: Option<&str>, max: usize| {
        text.is_none_or(|text| !text.trim().is_empty() && text.len() <= max)
    };
    let status = matches!(change.status.as_deref(), None | Some("active" | "archived"));
    let skill = made != Made::Skill
        || (fits(change.summary.as_deref(), skill::MAX_SUMMARY_BYTES)
            && fits(change.content.as_deref(), skill::MAX_CONTENT_BYTES));
    if status && skill {
        Ok(())
    } else {
        Err(Fault::Invalid)
    }
}

/// Locks document `id` that `bot` reaches, USER only when `user` holds, for
/// the rest of `tx` and reads its fields, then its links: links change only
/// under this lock, so the second read is current too. The lock leaves the key
/// share that a link to this document takes free, so two documents linking
/// each other never deadlock.
async fn lock(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    user: bool,
    id: i64,
    content: Option<&str>,
) -> Result<Current, Fault> {
    type Row = (
        i64,
        Option<String>,
        String,
        String,
        Vec<String>,
        Vec<String>,
        String,
        Json<Map<String, Value>>,
        bool,
        bool,
    );
    let row: Option<Row> = sqlx::query_as(concat!(
        "SELECT d.version, ",
        role!(),
        ", d.title, d.summary, d.tags, d.aliases, d.status, d.metadata, \
         COALESCE(d.content = $3, true), (d.shared OR d.skill_bot_ids IS NOT NULL) \
         FROM croffle.documents d WHERE d.id = $1 AND ",
        reachable!("$2", "$4"),
        " FOR NO KEY UPDATE"
    ))
    .bind(id)
    .bind(bot)
    .bind(content)
    .bind(user)
    .fetch_optional(&mut **tx)
    .await?;
    let (
        version,
        role,
        title,
        summary,
        tags,
        aliases,
        status,
        Json(metadata),
        same_content,
        shared,
    ) = row.ok_or(Fault::Invalid)?;
    let links: Vec<i64> = sqlx::query_scalar(
        "SELECT target_id FROM croffle.document_links WHERE source_id = $1 ORDER BY target_id",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await?;
    let role = match role.as_deref() {
        Some("soul") => Role::Soul,
        Some("memory") => Role::Memory,
        Some("user") => Role::User,
        _ => Role::Plain,
    };
    Ok(Current {
        version,
        role,
        shared,
        title,
        summary,
        tags,
        aliases,
        status,
        metadata,
        same_content,
        links,
    })
}

/// Whether `actor` may read and change USER at all: the idle reviewer
/// keeps to MEMORY and never learns USER exists.
fn sees_user(actor: Actor) -> bool {
    !matches!(actor, Actor::Idle { .. })
}

/// Whether `actor` may change a document of `role`.
fn authorize(actor: Actor, role: Role) -> Result<(), Fault> {
    match (actor, role) {
        (Actor::Device(_), _)
        | (Actor::Idle { .. }, Role::Memory)
        | (Actor::Agent { approved: true, .. }, _)
        | (Actor::Agent { .. }, Role::Plain | Role::Memory | Role::User) => Ok(()),
        (Actor::Idle { .. }, _) | (Actor::Agent { .. }, Role::Soul) => Err(Fault::Forbidden),
    }
}

/// Refuses link targets that are not documents of `bot` alone, USER and
/// shared skills among them.
async fn check_targets(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    targets: &[i64],
) -> Result<(), Fault> {
    if targets.is_empty() {
        return Ok(());
    }
    let found: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.documents WHERE id = ANY($1) AND bot_id = $2 AND NOT shared AND skill_bot_ids IS NULL",
    )
    .bind(targets)
    .bind(bot)
    .fetch_one(&mut **tx)
    .await?;
    if found == targets.len() as i64 {
        Ok(())
    } else {
        Err(Fault::Invalid)
    }
}

async fn add_links(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    id: i64,
    targets: &[i64],
) -> Result<(), Fault> {
    if !targets.is_empty() {
        sqlx::query(
            "INSERT INTO croffle.document_links (bot_id, source_id, target_id) \
             SELECT $1, $2, unnest($3::bigint[]) ON CONFLICT DO NOTHING",
        )
        .bind(bot)
        .bind(id)
        .bind(targets)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Records `sources`, which must be event cursors of `bot`, as provenance
/// of document `id`. Those of a `review` must be replies in its direct chats or
/// answers in `croffle.discord_turns`; a note keeps its sources when their
/// chat later gets notes of its own.
async fn add_sources(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    id: i64,
    sources: &[i64],
    review: bool,
) -> Result<(), Fault> {
    if sources.is_empty() {
        return Ok(());
    }
    let found: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events e WHERE e.cursor = ANY($1) AND e.bot_id = $2 \
         AND (NOT $3 OR (e.kind = 'assistant' AND EXISTS (\
         SELECT 1 FROM croffle.sessions s WHERE s.id = e.session_id AND s.bot_id = e.bot_id \
         AND s.members = '{}' AND NOT s.channel_only)) \
         OR EXISTS (SELECT 1 FROM croffle.discord_turns d WHERE d.reply_cursor = e.cursor))",
    )
    .bind(sources)
    .bind(bot)
    .bind(review)
    .fetch_one(&mut **tx)
    .await?;
    if found != sources.len() as i64 {
        return Err(Fault::Invalid);
    }
    sqlx::query(
        "INSERT INTO croffle.document_sources (document_id, event_cursor) \
         SELECT $1, unnest($2::bigint[]) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(sources)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The `op` of `request` and its other fields.
fn split(request: Value) -> Result<(String, Value), Fault> {
    let Value::Object(mut fields) = request else {
        return Err(Fault::Invalid);
    };
    let Some(Value::String(op)) = fields.remove("op") else {
        return Err(Fault::Invalid);
    };
    Ok((op, Value::Object(fields)))
}

fn parse<T: DeserializeOwned>(body: Value) -> Result<T, Fault> {
    serde_json::from_value(body).map_err(|_| Fault::Invalid)
}

/// Checks the bounds of every given field of `change` and brings titles,
/// tags, aliases, links, and sources into canonical form.
fn normalize(mut change: Change) -> Result<Change, Fault> {
    if let Some(title) = &mut change.title {
        *title = label(title, MAX_TITLE_CHARS)?;
    }
    if let Some(summary) = &change.summary {
        text(summary, MAX_SUMMARY_BYTES)?;
    }
    if let Some(content) = &change.content {
        text(content, MAX_CONTENT_BYTES)?;
    }
    if let Some(tags) = &mut change.tags {
        labels(tags, MAX_TAGS, MAX_TAG_CHARS)?;
    }
    if let Some(aliases) = &mut change.aliases {
        labels(aliases, MAX_ALIASES, MAX_TITLE_CHARS)?;
    }
    if let Some(status) = &change.status
        && !STATUSES.contains(&status.as_str())
    {
        return Err(Fault::Invalid);
    }
    if let Some(metadata) = &change.metadata {
        let json = serde_json::to_string(metadata).map_err(|_| Fault::Invalid)?;
        if json.len() > MAX_METADATA_BYTES || json.contains("\\u0000") {
            return Err(Fault::Invalid);
        }
        guard::check(&json)?;
    }
    if let Some(links) = change.links.take() {
        change.links = Some(ids(links, MAX_LINKS)?);
    }
    if let Some(sources) = change.sources.take() {
        change.sources = Some(ids(sources, MAX_SOURCES)?);
    }
    Ok(change)
}

/// Free text of at most `max` bytes; PostgreSQL text holds no NUL.
pub(super) fn text(value: &str, max: usize) -> Result<(), Fault> {
    if value.len() > max || value.contains('\0') {
        return Err(Fault::Invalid);
    }
    Ok(())
}

/// A trimmed one-line name of 1 to `max` characters.
fn label(value: &str, max: usize) -> Result<String, Fault> {
    let value = value.trim();
    let chars = value.chars().count();
    if chars == 0 || chars > max || value.chars().any(char::is_control) {
        return Err(Fault::Invalid);
    }
    Ok(value.to_owned())
}

/// At most `max` [`label`]s, duplicates dropped in order.
fn labels(values: &mut Vec<String>, max: usize, max_chars: usize) -> Result<(), Fault> {
    if values.len() > max {
        return Err(Fault::Invalid);
    }
    let mut out: Vec<String> = Vec::with_capacity(values.len());
    for value in values.iter() {
        let value = label(value, max_chars)?;
        if !out.contains(&value) {
            out.push(value);
        }
    }
    *values = out;
    Ok(())
}

/// At most `max` IDs, sorted and without duplicates.
fn ids(mut values: Vec<i64>, max: usize) -> Result<Vec<i64>, Fault> {
    values.sort_unstable();
    values.dedup();
    if values.len() > max {
        return Err(Fault::Invalid);
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device() -> Actor {
        Actor::Device(1)
    }

    fn agent(approved: bool) -> Actor {
        Actor::Agent {
            device: 1,
            session: 1,
            turn: 1,
            approved,
        }
    }

    #[test]
    fn roles_bound_who_may_write() {
        let idle = Actor::Idle {
            device: 1,
            source: 1,
            memory: true,
        };
        assert_eq!(authorize(device(), Role::Soul), Ok(()));
        assert_eq!(authorize(agent(false), Role::Soul), Err(Fault::Forbidden));
        assert_eq!(authorize(agent(true), Role::Soul), Ok(()));
        assert_eq!(authorize(agent(false), Role::Memory), Ok(()));
        assert_eq!(authorize(idle, Role::Memory), Ok(()));
        assert_eq!(authorize(idle, Role::Soul), Err(Fault::Forbidden));
        assert_eq!(authorize(idle, Role::Plain), Err(Fault::Forbidden));
        assert_eq!(authorize(device(), Role::User), Ok(()));
        assert_eq!(authorize(agent(false), Role::User), Ok(()));
        assert_eq!(authorize(idle, Role::User), Err(Fault::Forbidden));
        assert!(sees_user(device()) && sees_user(agent(false)) && !sees_user(idle));
    }

    #[test]
    fn requests_deny_unknown_fields_and_bad_bounds() {
        let parsed = |body: Value| parse::<Change>(body).and_then(normalize);
        assert!(parsed(serde_json::json!({"title": "a", "bot_id": 1})).is_err());
        assert!(parsed(serde_json::json!({"title": " "})).is_err());
        assert!(parsed(serde_json::json!({"title": "x".repeat(181)})).is_err());
        assert!(parsed(serde_json::json!({"status": "done"})).is_err());
        assert!(parsed(serde_json::json!({"content": "a\u{0}"})).is_err());
        assert!(parsed(serde_json::json!({"metadata": {"k": "a\u{0}"}})).is_err());
        assert!(parsed(serde_json::json!({"links": (1..=257).collect::<Vec<i64>>()})).is_err());
        let change = parsed(serde_json::json!({
            "title": "  설계 결정 ",
            "tags": ["a", " a", "b"],
            "links": [3, 1, 3],
        }))
        .expect("valid change");
        assert_eq!(change.title.as_deref(), Some("설계 결정"));
        assert_eq!(change.tags, Some(vec!["a".to_owned(), "b".to_owned()]));
        assert_eq!(change.links, Some(vec![1, 3]));
    }
}
