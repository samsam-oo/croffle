//! What a paired device does with the skills of its account, without the AI
//! (docs/adr/0359): `POST /api/skills` ([`handle`]), for an active device,
//! never a node, and never for the agent, whose `/skill` has its own
//! operations.
//!
//! `list` answers the shared skills, filtered, sorted, counted and paged here.
//! Everything else takes the ID of any skill that is not archived, shared or
//! one bot's; those of a deleted bot are gone unless they are shared. Unlike
//! `/skill`, a request here is the user's own choice of the exact version, so
//! enabling and sharing ask nobody, and a binding names the device but no
//! approval.
//!
//! [`execute`] runs each request in one transaction, which locks the active
//! device first, then the skill, and appends one `document_changed` event if
//! it changed anything. A `batch` does what `enable`, `disable`, `delete` or
//! `visibility` does to each of up to [`MAX_BATCH`] skills in one such
//! transaction, where a skill that fails keeps its state and stops no other.

use std::collections::HashMap;

use crate::db::PgPool;
use axum::extract::{Request as HttpRequest, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Acquire, Postgres, Transaction};

use super::super::parse;
use super::super::schedule::lock_devices;
use super::{
    MAX_CONTENT_BYTES, MAX_SUMMARY_BYTES, Skill, bind, draft, edit, enableable, stored, unbind,
    unshare,
};
use crate::documents::{self, Actor, Unique};
use crate::events::Events;
use crate::http::{self, AppState, MAX_IDEA_BYTES};
use crate::{Fault, api};

/// The most skills of one `batch`.
const MAX_BATCH: usize = 100;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    List {
        offset: i64,
        limit: i64,
        #[serde(default)]
        include_private: bool,
        q: Option<String>,
        enabled: Option<bool>,
        visibility: Option<Visibility>,
        bot_id: Option<i64>,
        #[serde(default)]
        sort: Sort,
    },
    Read {
        id: i64,
        version: Option<i64>,
    },
    History {
        id: i64,
        offset: i64,
        limit: i64,
    },
    Create {
        title: String,
        summary: String,
        content: String,
        shared: Option<bool>,
        visibility: Option<Visibility>,
        bot_ids: Option<Vec<i64>>,
        enabled: bool,
        bot_id: Option<i64>,
    },
    Update {
        id: i64,
        version: i64,
        enabled: bool,
        title: Option<String>,
        summary: Option<String>,
        content: Option<String>,
    },
    Enable {
        id: i64,
        version: i64,
    },
    Disable {
        id: i64,
        version: i64,
    },
    Promote {
        id: i64,
        version: i64,
    },
    Demote {
        id: i64,
        version: i64,
        bot_id: Option<i64>,
    },
    Delete {
        id: i64,
        version: i64,
    },
    Visibility {
        id: i64,
        version: i64,
        visibility: Visibility,
        bot_ids: Option<Vec<i64>>,
    },
    Batch {
        action: Action,
        skills: Vec<Target>,
        visibility: Option<Visibility>,
        bot_ids: Option<Vec<i64>>,
    },
}

/// How `list` orders its skills.
#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Sort {
    #[default]
    Title,
    Updated,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Enable,
    Disable,
    Delete,
    Visibility,
}

/// One skill of a `batch`, at the version the user saw.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    id: i64,
    version: i64,
}

/// What [`change`] does to a skill, alone or in a `batch`.
enum Change {
    Enable,
    Disable,
    Delete,
    /// With the recipients of [`Visibility::recipients`].
    Visibility(Visibility, Option<Vec<i64>>),
}

/// The owner always retains access; selected is a closed set, even when empty.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Visibility {
    Owner,
    Selected,
    All,
}

impl Visibility {
    fn shared(self) -> bool {
        !matches!(self, Self::Owner)
    }

    /// As [`audience`] names it.
    fn name(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Selected => "selected",
            Self::All => "all",
        }
    }

    /// Reject ambiguous legacy/new requests rather than silently widening.
    fn recipients(self, ids: Option<Vec<i64>>) -> Result<Option<Vec<i64>>, Fault> {
        match (self, ids) {
            (Self::Selected, Some(mut ids)) if ids.len() <= 256 => {
                ids.sort_unstable();
                if ids.iter().any(|id| *id <= 0) || ids.windows(2).any(|pair| pair[0] == pair[1]) {
                    return Err(Fault::Invalid);
                }
                Ok(Some(ids))
            }
            (Self::Owner | Self::All, None) => Ok(None),
            _ => Err(Fault::Invalid),
        }
    }
}

/// Skills API/profile answers describe the actual audience. The API boolean
/// is true for selected too; its stored boolean is false so old engines fail closed.
macro_rules! audience {
    ($d:literal) => {
        concat!(
            "'visibility', CASE WHEN ",
            $d,
            ".skill_bot_ids IS NOT NULL THEN 'selected' WHEN ",
            $d,
            ".shared THEN 'all' ELSE 'owner' END, 'bot_ids', ",
            $d,
            ".skill_bot_ids"
        )
    };
}
pub(crate) use audience;

/// SQL condition that document `d` is a skill a device reaches.
macro_rules! reached {
    () => {
        concat!(
            "(d.shared OR d.skill_bot_ids IS NOT NULL OR EXISTS (SELECT 1 FROM croffle.bots b WHERE b.id = d.bot_id)) AND ",
            skill!()
        )
    };
}

/// `d.updated_at` as every answer has it.
macro_rules! updated {
    () => {
        "to_char(d.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')"
    };
}

/// SQL condition that skill `d` is on at its current version.
macro_rules! active {
    () => {
        "EXISTS (SELECT 1 FROM croffle.skill_activations a WHERE a.bot_id = d.bot_id \
         AND a.document_id = d.id AND a.version = d.version)"
    };
}

/// The Skill answer of document `d`, without its content.
macro_rules! view {
    () => {
        concat!(
            "jsonb_build_object('id', d.id, 'version', d.version, 'title', d.title, \
             'summary', d.summary, 'enabled', ",
            active!(),
            ", 'shared', (d.shared OR d.skill_bot_ids IS NOT NULL), \
             'bot_id', (SELECT b.id FROM croffle.bots b WHERE b.id = d.bot_id), ",
            audience!("d"),
            ", 'updated_at', ",
            updated!(),
            ")"
        )
    };
}

/// SQL condition that the earlier version `v` was in use and no task or
/// archived notes, as in the profile's history.
macro_rules! past {
    () => {
        "v.snapshot->>'status' <> 'archived' \
         AND COALESCE(v.snapshot->'metadata'->>'kind', '') NOT IN ('task', 'archive')"
    };
}

/// `$5` filters by `enabled` only after `matching`, whose rows are counted both
/// ways. `$8` sorts by the newest change instead of the title.
const LIST: &str = concat!(
    "WITH matching AS MATERIALIZED (SELECT d.id, lower(d.title) AS name, d.updated_at, ",
    active!(),
    " AS enabled FROM croffle.documents d \
     WHERE ($3::boolean OR d.shared OR d.skill_bot_ids IS NOT NULL) AND ",
    reached!(),
    " AND ($4::text IS NULL OR strpos(lower(d.title), lower($4)) > 0 \
       OR strpos(lower(d.summary), lower($4)) > 0 OR strpos(lower(d.content), lower($4)) > 0 \
       OR EXISTS (SELECT 1 FROM croffle.bots b WHERE croffle.document_reachable(d, b.id) \
           AND strpos(lower(b.name), lower($4)) > 0)) \
     AND ($6::text IS NULL OR jsonb_build_object(",
    audience!("d"),
    ")->>'visibility' = $6) \
     AND ($7::bigint IS NULL OR (croffle.document_reachable(d, $7) \
       AND EXISTS (SELECT 1 FROM croffle.bots b WHERE b.id = $7)))), \
     page AS (SELECT id, row_number() OVER (ORDER BY CASE WHEN $8::boolean THEN updated_at END DESC, \
       CASE WHEN $8 THEN id END DESC, name, id) AS place \
       FROM matching WHERE $5::boolean IS NULL OR enabled = $5 \
       ORDER BY place LIMIT $2 OFFSET $1) \
     SELECT jsonb_build_object(\
     'total', count(*) FILTER (WHERE $5 IS NULL OR enabled = $5), \
     'enabled', count(*) FILTER (WHERE enabled), \
     'disabled', count(*) FILTER (WHERE NOT enabled), \
     'items', COALESCE((SELECT jsonb_agg(",
    view!(),
    " ORDER BY p.place) FROM page p JOIN croffle.documents d USING (id)), '[]'::jsonb)) \
     FROM matching"
);

const READ: &str = concat!(
    "SELECT CASE WHEN $2::bigint IS NULL OR $2 = d.version THEN ",
    view!(),
    " || jsonb_build_object('content', d.content, 'current_version', d.version) \
     ELSE (SELECT ",
    view!(),
    " || jsonb_build_object('version', v.version, 'title', v.snapshot->'title', \
     'summary', v.snapshot->'summary', 'content', v.snapshot->'content', \
     'updated_at', v.snapshot->'updated_at', 'enabled', false, 'current_version', d.version) \
     FROM croffle.document_versions v WHERE v.document_id = d.id AND v.version = $2 AND ",
    past!(),
    ") END FROM croffle.documents d WHERE d.id = $1 AND ",
    reached!()
);

const HISTORY: &str = concat!(
    "WITH skill AS (SELECT d.id, d.version, ",
    updated!(),
    " AS updated_at FROM croffle.documents d WHERE d.id = $1 AND ",
    reached!(),
    "), revisions AS (SELECT version, updated_at FROM skill UNION ALL \
     SELECT v.version, v.snapshot->>'updated_at' FROM skill \
     JOIN croffle.document_versions v ON v.document_id = skill.id WHERE ",
    past!(),
    ") SELECT jsonb_build_object('total', (SELECT count(*) FROM revisions), \
     'items', COALESCE((SELECT jsonb_agg(to_jsonb(p) ORDER BY p.version DESC) FROM (\
     SELECT * FROM revisions ORDER BY version DESC LIMIT $3 OFFSET $2) p), '[]'::jsonb)) \
     WHERE EXISTS (SELECT 1 FROM skill)"
);

/// `POST /api/skills`: [`execute`] for the calling device. Answers `200` with
/// the result.
pub(crate) async fn handle(State(state): State<AppState>, request: HttpRequest) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let body = match api::read_json_within(request, MAX_IDEA_BYTES).await {
        Ok(Unique(body)) => body,
        Err(response) => return response,
    };
    match execute(&state.pool, &state.events, device, body).await {
        Ok(answer) => api::respond(StatusCode::OK, &answer),
        Err(fault) => http::fault(fault),
    }
}

/// The answer to `body` for `device`. `Invalid` for anything malformed, an
/// unknown skill or bot, and credential-shaped text; `Conflict` for a stale
/// version and a name already taken; `Limited` for a text too long to enable;
/// `Unauthorized` for a revoked device. In a `batch` the first three, when they
/// concern one skill, are in the answer instead.
pub(crate) async fn execute(
    pool: &PgPool,
    events: &Events,
    device: i64,
    body: Value,
) -> Result<Value, Fault> {
    documents::guarded(&body)?;
    let request: Request = parse(body)?;
    let mut tx = pool.begin().await?;
    lock_devices(&mut tx, &[device]).await?;
    let mut gone = false;
    let (id, changed) = match request {
        Request::List {
            offset,
            limit,
            include_private,
            q,
            enabled,
            visibility,
            bot_id,
            sort,
        } => {
            page(offset, limit)?;
            let query = q.as_deref().map(str::trim);
            if q.as_deref()
                .is_some_and(|q| q.chars().any(char::is_control))
                || query.is_some_and(|q| !(1..=256).contains(&q.chars().count()))
                || bot_id.is_some_and(|bot| bot <= 0)
            {
                return Err(Fault::Invalid);
            }
            let listed = sqlx::query_scalar(LIST)
                .bind(offset)
                .bind(limit)
                .bind(include_private)
                .bind(query)
                .bind(enabled)
                .bind(visibility.map(Visibility::name))
                .bind(bot_id)
                .bind(matches!(sort, Sort::Updated));
            return Ok(listed.fetch_one(&mut *tx).await?);
        }
        Request::Read { id, version } => {
            let read = sqlx::query_scalar(READ).bind(id).bind(version);
            let answer: Option<Option<Value>> = read.fetch_optional(&mut *tx).await?;
            return answer.flatten().ok_or(Fault::Invalid);
        }
        Request::History { id, offset, limit } => {
            page(offset, limit)?;
            let listed = sqlx::query_scalar(HISTORY)
                .bind(id)
                .bind(offset)
                .bind(limit);
            return listed.fetch_optional(&mut *tx).await?.ok_or(Fault::Invalid);
        }
        Request::Create {
            title,
            summary,
            content,
            shared,
            visibility,
            bot_ids,
            enabled,
            bot_id,
        } => {
            let visibility = match (shared, visibility) {
                (Some(_), Some(_)) => return Err(Fault::Invalid),
                (_, Some(visibility)) => visibility,
                (Some(true), None) => Visibility::All,
                (Some(false), None) => Visibility::Owner,
                (None, None) => return Err(Fault::Invalid),
            };
            let recipients = visibility.recipients(bot_ids)?;
            fits(Some(&summary), Some(&content))?;
            let draft = draft(&title, &summary, &content)?;
            let bot = owner(&mut tx, bot_id, matches!(visibility, Visibility::All)).await?;
            let id = documents::write_skill(&mut tx, bot, Actor::Device(device), draft).await?;
            if visibility.shared() {
                set_visibility(&mut tx, id, visibility, recipients.as_deref()).await?;
            }
            if enabled {
                bind(&mut tx, (bot, id, 1), None, device).await?;
            }
            (id, Some(if visibility.shared() { 0 } else { bot }))
        }
        Request::Update {
            id,
            version,
            enabled,
            title,
            summary,
            content,
        } => {
            let skill = lock(&mut tx, id, version).await?;
            fits(summary.as_deref(), content.as_deref())?;
            let edit = edit((id, version), title, summary, content)?;
            documents::write_skill(&mut tx, skill.bot, Actor::Device(device), edit).await?;
            let now = stored(&mut *tx, skill.bot, id).await?;
            let switched = switch(&mut tx, &now, enabled, device).await?;
            let changed = switched || now.version != version;
            (id, changed.then_some(reach(&skill)))
        }
        Request::Enable { id, version } => {
            let target = Target { id, version };
            (id, change(&mut tx, device, &target, &Change::Enable).await?)
        }
        Request::Disable { id, version } => {
            let target = Target { id, version };
            (
                id,
                change(&mut tx, device, &target, &Change::Disable).await?,
            )
        }
        Request::Promote { id, version } => {
            let skill = lock(&mut tx, id, version).await?;
            if !skill.shared {
                enableable(&skill)?;
                documents::share_skill(&mut tx, id, None).await?;
            }
            (id, (!skill.shared).then_some(0))
        }
        Request::Demote {
            id,
            version,
            bot_id,
        } => {
            let skill = lock(&mut tx, id, version).await?;
            unshare(&mut tx, &skill, bot_id).await?;
            // Every other bot loses it.
            (id, skill.shared.then_some(0))
        }
        Request::Visibility {
            id,
            version,
            visibility,
            bot_ids,
        } => {
            let scope = Change::Visibility(visibility, visibility.recipients(bot_ids)?);
            let target = Target { id, version };
            (id, change(&mut tx, device, &target, &scope).await?)
        }
        Request::Delete { id, version } => {
            gone = true;
            let target = Target { id, version };
            (id, change(&mut tx, device, &target, &Change::Delete).await?)
        }
        Request::Batch {
            action,
            skills,
            visibility,
            bot_ids,
        } => {
            let to = match (action, visibility, bot_ids) {
                (Action::Visibility, Some(to), ids) => Change::Visibility(to, to.recipients(ids)?),
                (Action::Enable, None, None) => Change::Enable,
                (Action::Disable, None, None) => Change::Disable,
                (Action::Delete, None, None) => Change::Delete,
                _ => return Err(Fault::Invalid),
            };
            return batch(tx, events, device, &skills, &to).await;
        }
    };
    let answer = if gone {
        json!({})
    } else {
        sqlx::query_scalar(concat!(
            "SELECT ",
            view!(),
            " FROM croffle.documents d WHERE d.id = $1"
        ))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?
    };
    if let Some(bot) = changed {
        documents::changed(&mut tx, device, bot, id).await?;
    }
    tx.commit().await?;
    if changed.is_some() {
        events.notify();
    }
    Ok(answer)
}

/// Does `to` to each of `skills` and commits what succeeded. The answer has the
/// skills and the failures in the order of the request.
async fn batch(
    mut tx: Transaction<'_, Postgres>,
    events: &Events,
    device: i64,
    skills: &[Target],
    to: &Change,
) -> Result<Value, Fault> {
    // One order for every batch, so that two of them never wait for each other.
    let mut order: Vec<&Target> = skills.iter().collect();
    order.sort_unstable_by_key(|target| target.id);
    if !(1..=MAX_BATCH).contains(&order.len())
        || order.windows(2).any(|pair| pair[0].id == pair[1].id)
    {
        return Err(Fault::Invalid);
    }
    let mut faults = HashMap::new();
    let mut announced = Vec::new();
    for target in order {
        let mut entry = tx.begin().await?;
        match change(&mut entry, device, target, to).await {
            Ok(bot) => {
                entry.commit().await?;
                announced.extend(bot.map(|bot| (bot, target.id)));
            }
            Err(fault @ (Fault::Invalid | Fault::Conflict | Fault::Limited)) => {
                entry.rollback().await?;
                faults.insert(target.id, fault);
            }
            Err(fault) => return Err(fault),
        }
    }
    let items: Value = if matches!(to, Change::Delete) {
        json!([])
    } else {
        let done: Vec<i64> = skills
            .iter()
            .map(|target| target.id)
            .filter(|id| !faults.contains_key(id))
            .collect();
        sqlx::query_scalar(concat!(
            "SELECT COALESCE(jsonb_agg(",
            view!(),
            " ORDER BY array_position($1, d.id)), '[]'::jsonb) \
             FROM croffle.documents d WHERE d.id = ANY($1)"
        ))
        .bind(done)
        .fetch_one(&mut *tx)
        .await?
    };
    let failed: Vec<Value> = skills
        .iter()
        .filter_map(|target| {
            let fault = faults.get(&target.id)?;
            Some(json!({"id": target.id, "error": fault.code()}))
        })
        .collect();
    // An event holds the lock of the event log until the commit, so none is
    // appended while a skill is still to be locked.
    for &(bot, id) in &announced {
        documents::changed(&mut tx, device, bot, id).await?;
    }
    tx.commit().await?;
    if !announced.is_empty() {
        events.notify();
    }
    Ok(json!({"items": items, "failed": failed}))
}

/// Locks the skill `target` and does `to` to it. Answers the bot that the event
/// on it names, or `None` if it already was so. On a fault the caller rolls
/// back.
async fn change(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    &Target { id, version }: &Target,
    to: &Change,
) -> Result<Option<i64>, Fault> {
    let skill = lock(tx, id, version).await?;
    match to {
        Change::Enable | Change::Disable => {
            let enabled = matches!(to, Change::Enable);
            let changed = switch(tx, &skill, enabled, device).await?;
            Ok(changed.then_some(reach(&skill)))
        }
        Change::Delete => {
            let edit = json!({"op": "edit", "id": id, "version": version, "status": "archived"});
            documents::write_skill(tx, skill.bot, Actor::Device(device), edit).await?;
            Ok(Some(reach(&skill)))
        }
        Change::Visibility(visibility, recipients) => {
            let visibility = *visibility;
            let changed = skill.shared != visibility.shared() || skill.skill_bot_ids != *recipients;
            if changed {
                // Revocation must work even after an oversized /doc edit.
                let expands = match visibility {
                    Visibility::Owner => false,
                    Visibility::All => !skill.shared || skill.skill_bot_ids.is_some(),
                    Visibility::Selected if skill.shared && skill.skill_bot_ids.is_none() => false,
                    Visibility::Selected => {
                        recipients.as_deref().unwrap_or_default().iter().any(|bot| {
                            *bot != skill.bot
                                && !skill
                                    .skill_bot_ids
                                    .as_deref()
                                    .unwrap_or_default()
                                    .contains(bot)
                        })
                    }
                };
                if expands {
                    enableable(&skill)?;
                }
                if !visibility.shared() {
                    // Keep the original owner and the existing local-name conflict rule.
                    unshare(tx, &skill, None).await?;
                } else {
                    set_visibility(tx, id, visibility, recipients.as_deref()).await?;
                }
            }
            Ok(changed.then_some(0))
        }
    }
}

/// Caller holds the document and device locks. Validate active recipients in
/// this workspace and lock them until commit; invalid grants roll back all work.
async fn set_visibility(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    visibility: Visibility,
    recipients: Option<&[i64]>,
) -> Result<(), Fault> {
    if let Some(ids) = recipients {
        let found: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM croffle.bots WHERE id = ANY($1) ORDER BY id FOR SHARE",
        )
        .bind(ids)
        .fetch_all(&mut **tx)
        .await?;
        if found.as_slice() != ids {
            return Err(Fault::Invalid);
        }
    }
    if visibility.shared() {
        // A shared procedure cannot link to its owner's private notes.
        sqlx::query("DELETE FROM croffle.document_links WHERE source_id = $1 OR target_id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await?;
    }
    sqlx::query("UPDATE croffle.documents SET shared = $2, skill_bot_ids = $3 WHERE id = $1")
        .bind(id)
        .bind(matches!(visibility, Visibility::All))
        .bind(recipients)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            if error
                .as_database_error()
                .is_some_and(|e| e.constraint() == Some("documents_shared_title"))
            {
                Fault::Conflict
            } else {
                Fault::from(error)
            }
        })?;
    Ok(())
}

fn page(offset: i64, limit: i64) -> Result<(), Fault> {
    if (0..=10_000).contains(&offset) && (1..=50).contains(&limit) {
        Ok(())
    } else {
        Err(Fault::Invalid)
    }
}

/// `Limited` for a given text that could not be enabled.
fn fits(summary: Option<&str>, content: Option<&str>) -> Result<(), Fault> {
    if summary.is_some_and(|text| text.len() > MAX_SUMMARY_BYTES)
        || content.is_some_and(|text| text.len() > MAX_CONTENT_BYTES)
    {
        return Err(Fault::Limited);
    }
    Ok(())
}

/// The bot a new skill belongs to, kept from being deleted until `tx` ends.
/// Only a shared one may name none: it then comes from the default bot, or the
/// first.
async fn owner(
    tx: &mut Transaction<'_, Postgres>,
    bot: Option<i64>,
    shared: bool,
) -> Result<i64, Fault> {
    if bot.is_none() && !shared {
        return Err(Fault::Invalid);
    }
    sqlx::query_scalar(
        "SELECT id FROM croffle.bots WHERE $1::bigint IS NULL OR id = $1 \
         ORDER BY is_default DESC NULLS LAST, id LIMIT 1 FOR KEY SHARE",
    )
    .bind(bot)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Invalid)
}

/// Locks skill `id`, still at `version`, until `tx` ends and answers it as the
/// bot it belongs to has it, read once the lock is held.
async fn lock(tx: &mut Transaction<'_, Postgres>, id: i64, version: i64) -> Result<Skill, Fault> {
    let bot: i64 = sqlx::query_scalar(concat!(
        "SELECT d.bot_id FROM croffle.documents d WHERE d.id = $1 AND ",
        reached!(),
        " FOR NO KEY UPDATE OF d"
    ))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Invalid)?;
    stored(&mut **tx, bot, id).await?.at(version)
}

/// Enables or disables the locked `skill` as it stands; whether that changed
/// anything.
async fn switch(
    tx: &mut Transaction<'_, Postgres>,
    skill: &Skill,
    enabled: bool,
    device: i64,
) -> Result<bool, Fault> {
    let changes = skill.enabled() != enabled;
    if !enabled {
        unbind(tx, skill).await?;
    } else if changes {
        enableable(skill)?;
        bind(tx, (skill.bot, skill.id, skill.version), None, device).await?;
    }
    Ok(changes)
}

/// The bot an event on `skill` names, 0 for every bot.
fn reach(skill: &Skill) -> i64 {
    if skill.shared { 0 } else { skill.bot }
}
