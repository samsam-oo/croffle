//! What a paired device does with the skills of its account, without the AI
//! (docs/adr/0359): `POST /api/skills` ([`handle`]), for an active device,
//! never a node, and never for the agent, whose `/skill` has its own
//! operations.
//!
//! `list` answers the shared skills. Everything else takes the ID of any skill
//! that is not archived, shared or one bot's; those of a deleted bot are gone
//! unless they are shared. Unlike `/skill`, a request here is the user's own
//! choice of the exact version, so enabling and sharing ask nobody, and a
//! binding names the device but no approval.
//!
//! [`execute`] runs each request in one transaction, which locks the active
//! device first, then the skill, and appends one `document_changed` event if
//! it changed anything.

use crate::db::PgPool;
use axum::extract::{Request as HttpRequest, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};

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

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    List {
        offset: i64,
        limit: i64,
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
        shared: bool,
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
}

/// SQL condition that document `d` is a skill a device reaches.
macro_rules! reached {
    () => {
        concat!(
            "(d.shared OR EXISTS (SELECT 1 FROM croffle.bots b WHERE b.id = d.bot_id)) AND ",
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

/// The Skill answer of document `d`, without its content.
macro_rules! view {
    () => {
        concat!(
            "jsonb_build_object('id', d.id, 'version', d.version, 'title', d.title, \
             'summary', d.summary, 'enabled', EXISTS (\
             SELECT 1 FROM croffle.skill_activations a WHERE a.bot_id = d.bot_id \
             AND a.document_id = d.id AND a.version = d.version), 'shared', d.shared, \
             'bot_id', (SELECT b.id FROM croffle.bots b WHERE b.id = d.bot_id), \
             'updated_at', ",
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

const LIST: &str = concat!(
    "SELECT jsonb_build_object('total', (SELECT count(*) FROM croffle.documents d \
     WHERE d.shared AND ",
    skill!(),
    "), 'items', COALESCE((SELECT jsonb_agg(p.skill ORDER BY p.name, p.id) FROM (\
     SELECT ",
    view!(),
    " AS skill, lower(d.title) AS name, d.id FROM croffle.documents d WHERE d.shared AND ",
    skill!(),
    " ORDER BY lower(d.title), d.id LIMIT $2 OFFSET $1) p), '[]'::jsonb))"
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
/// `Unauthorized` for a revoked device.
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
        Request::List { offset, limit } => {
            page(offset, limit)?;
            let listed = sqlx::query_scalar(LIST).bind(offset).bind(limit);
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
            enabled,
            bot_id,
        } => {
            fits(Some(&summary), Some(&content))?;
            let draft = draft(&title, &summary, &content)?;
            let bot = owner(&mut tx, bot_id, shared).await?;
            let id = documents::write_skill(&mut tx, bot, Actor::Device(device), draft).await?;
            if shared {
                documents::share_skill(&mut tx, id, None).await?;
            }
            if enabled {
                bind(&mut tx, (bot, id, 1), None, device).await?;
            }
            (id, Some(if shared { 0 } else { bot }))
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
            let skill = lock(&mut tx, id, version).await?;
            let changed = switch(&mut tx, &skill, true, device).await?;
            (id, changed.then_some(reach(&skill)))
        }
        Request::Disable { id, version } => {
            let skill = lock(&mut tx, id, version).await?;
            let changed = switch(&mut tx, &skill, false, device).await?;
            (id, changed.then_some(reach(&skill)))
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
        Request::Delete { id, version } => {
            let skill = lock(&mut tx, id, version).await?;
            let edit = json!({"op": "edit", "id": id, "version": version, "status": "archived"});
            documents::write_skill(&mut tx, skill.bot, Actor::Device(device), edit).await?;
            gone = true;
            (id, Some(reach(&skill)))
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
