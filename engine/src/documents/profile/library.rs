//! Paired-device views of the document store. Keep scope and paging in
//! PostgreSQL. The browser never receives arbitrary metadata, raw events,
//! activation records, or the identity of a previous editor.
//!
//! Shared skills are listed, read and dated in every bot's profile, but their
//! sources are chats, shown only for the bot asked about, and so is their
//! activity for the bot they came from. Skills are changed through `/skill`
//! and `POST /api/skills`, never here.

use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};

use crate::Fault;
use crate::ai::tools::skill::overridden;
use crate::documents::{Actor, announce, search, store};

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Section {
    Memories,
    Skills,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    List {
        section: Section,
        q: String,
        offset: i64,
        limit: i64,
        linked_to: Option<i64>,
    },
    Activity {
        offset: i64,
        limit: i64,
    },
    Sources {
        id: i64,
    },
    History {
        id: i64,
        offset: i64,
        limit: i64,
    },
    Read {
        id: i64,
        version: Option<i64>,
    },
    Edit {
        id: i64,
        version: i64,
        content: String,
    },
    Forget {
        id: i64,
        version: i64,
    },
}

fn page(offset: i64, limit: i64) -> Result<(), Fault> {
    if !(0..=10_000).contains(&offset) || !(1..=50).contains(&limit) {
        return Err(Fault::Invalid);
    }
    Ok(())
}

/// The context IDs take precedence over user-editable metadata. USER and
/// a blank MEMORY are editable from the overview, never graph nodes. The
/// context is that of the bot asked about, whose shared skills may be another
/// bot's.
macro_rules! visible {
    () => {
        r#"visible AS NOT MATERIALIZED (
            SELECT d.*, d.id = x.memory_document_id AS memory,
                   d.id <> x.memory_document_id AND d.metadata @> '{"kind":"skill"}' AS skill
            FROM croffle.documents d JOIN croffle.bot_contexts x ON x.bot_id = $1
            WHERE croffle.document_reachable(d, $1) AND d.status <> 'archived'
              AND d.id <> x.soul_document_id
              AND CASE WHEN d.id = x.memory_document_id THEN d.content ~ '\S'
                       ELSE coalesce(d.metadata->>'kind', '') NOT IN ('task', 'archive') END
        )"#
    };
}

/// Ordinary browsing sorts just IDs and timestamps. Only a nonempty
/// query requires lower-casing bodies and consulting the passage index.
/// Search words are never sent to an embedding service from this panel.
macro_rules! entries {
    ($rank:expr) => {
        concat!(
            "WITH ", visible!(), r#",
            toks AS (SELECT DISTINCT lower(t) AS tok FROM unnest($2::text[]) AS t),
            candidates AS (
                SELECT d.* FROM visible d WHERE d.skill = $3 AND ($4::bigint IS NULL OR d.id IN (
                    SELECT l.target_id FROM croffle.document_links l
                    WHERE l.bot_id = $1 AND l.source_id = $4
                    UNION ALL
                    SELECT l.source_id FROM croffle.document_links l
                    WHERE l.bot_id = $1 AND l.target_id = $4))
            ), "#, $rank, r#",
            results AS (
                SELECT * FROM found ORDER BY exact DESC, points DESC, updated_at DESC, id DESC
                LIMIT $5 OFFSET $6
            ),
            page AS (
                SELECT d.id, d.title, d.summary, d.tags, d.status, d.version, d.updated_at,
                       r.exact, r.points, d.content, lower(d.content) AS body, NULL::text AS chunk,
                       d.memory, d.skill, d.bot_id, d.shared, d.skill_bot_ids, "#, overridden!("$1"), r#" AS overridden
                FROM results r JOIN visible d USING (id)
            )
            SELECT jsonb_build_object('total', (SELECT count(*) FROM found), 'items', coalesce((
                SELECT jsonb_agg(jsonb_build_object(
                    'id', p.id, 'title', p.title, 'summary', p.summary, 'snippet', x.snippet,
                    'tags', p.tags, 'version', p.version, 'status', p.status,
                    'updated_at', to_char(p.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                    'role', CASE WHEN p.memory THEN 'memory' END,
                    'enabled', p.skill AND EXISTS (
                        SELECT 1 FROM croffle.skill_activations a WHERE a.bot_id = p.bot_id
                            AND a.document_id = p.id AND a.version = p.version),
                    'shared', (p.shared OR p.skill_bot_ids IS NOT NULL), 'overridden', p.overridden,
                    "#, crate::ai::tools::skill::device::audience!("p"), r#",
                    'links', CASE WHEN p.skill THEN '[]'::jsonb ELSE to_jsonb(ARRAY(
                        SELECT l.target_id FROM croffle.document_links l
                        JOIN visible v ON v.id = l.target_id AND NOT v.skill
                        WHERE l.source_id = p.id
                        UNION
                        (SELECT l.source_id FROM croffle.document_links l
                         JOIN visible v ON v.id = l.source_id AND NOT v.skill
                         WHERE l.target_id = p.id ORDER BY l.source_id DESC LIMIT 256)
                        ORDER BY 1
                    )) END
                ) ORDER BY p.exact DESC, p.points DESC, p.updated_at DESC, p.id DESC)
                FROM page p "#, search::snippet!("NULL::text"), r#"
            ), '[]'::jsonb))
            WHERE $4::bigint IS NULL OR EXISTS (SELECT 1 FROM visible WHERE id = $4 AND NOT skill)"#
        )
    };
}

const RECENT: &str =
    entries!("found AS (SELECT id, updated_at, false AS exact, 0 AS points FROM candidates)");
const MATCHING: &str = entries!(concat!(
    "base AS MATERIALIZED (SELECT id, title, summary, tags, aliases, updated_at, lower(content) AS body FROM candidates), ",
    search::keyword_matches!("true"),
    r#", found AS (
        SELECT b.id, b.updated_at, e.exact, coalesce(m.hits * 10 + m.points, 0) AS points
        FROM base b LEFT JOIN matches m USING (id)
        CROSS JOIN LATERAL (
            SELECT lower(b.title) = lower($7) OR EXISTS (
                SELECT 1 FROM unnest(b.aliases) a WHERE lower(a) = lower($7)) AS exact
        ) e
        WHERE m.hits > 0 OR e.exact
    )"#
));

#[derive(PartialEq)]
enum Target {
    User,
    Memory,
    Note,
    Skill,
}

/// Hold the kind stable between the scope check and the store operation.
/// Writers take the same lock as store::write, not a shared lock that two
/// concurrent editors would both have to upgrade.
async fn target(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    id: i64,
    write: bool,
) -> Result<Target, Fault> {
    macro_rules! select {
        ($lock:literal) => {
            concat!(
                "SELECT CASE WHEN d.bot_id IS NULL THEN 'user' \
                 WHEN d.id = x.memory_document_id THEN 'memory' \
                 WHEN d.metadata->>'kind' = 'skill' THEN 'skill' ELSE 'note' END \
                 FROM croffle.documents d JOIN croffle.bot_contexts x ON x.bot_id = $1 \
                 WHERE d.id = $2 AND (croffle.document_reachable(d, $1) OR d.bot_id IS NULL) \
                 AND d.status <> 'archived' AND d.id <> x.soul_document_id \
                 AND (d.id = x.memory_document_id OR coalesce(d.metadata->>'kind', '') \
                      NOT IN ('task', 'archive')) ",
                $lock
            )
        };
    }
    let query = if write {
        select!("FOR NO KEY UPDATE OF d")
    } else {
        select!("FOR SHARE OF d")
    };
    let kind: Option<String> = sqlx::query_scalar(query)
        .bind(bot)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    match kind.as_deref() {
        Some("memory") => Ok(Target::Memory),
        Some("user") => Ok(Target::User),
        Some("note") => Ok(Target::Note),
        Some("skill") if !write => Ok(Target::Skill),
        _ => Err(Fault::Invalid),
    }
}

/// Resolve both directions, including a snapshot's own outbound links,
/// against today's visible titles in one lookup. A snapshot never gains
/// current backlinks. No extra query for an unlinked document.
pub(super) async fn filter_links(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    doc: &mut Value,
) -> Result<(), Fault> {
    let fields = ["links", "backlinks"];
    let ids: Vec<i64> = fields
        .iter()
        .filter_map(|field| doc[*field].as_array())
        .flatten()
        .filter_map(Value::as_i64)
        .collect();
    if ids.is_empty() {
        doc["related"] = Value::Array(Vec::new());
        return Ok(());
    }
    let rows: Vec<(i64, String)> = sqlx::query_as(concat!(
        "WITH ",
        visible!(),
        " SELECT id, title FROM visible WHERE id = ANY($2) ORDER BY id"
    ))
    .bind(bot)
    .bind(ids)
    .fetch_all(&mut **tx)
    .await?;
    for field in fields {
        if let Some(links) = doc.get_mut(field).and_then(Value::as_array_mut) {
            links.retain(|n| {
                n.as_i64()
                    .is_some_and(|id| rows.binary_search_by_key(&id, |row| row.0).is_ok())
            });
        }
    }
    doc["related"] = Value::Array(
        rows.into_iter()
            .map(|(id, title)| json!({"id":id,"title":title}))
            .collect(),
    );
    Ok(())
}

/// Current versions live on documents, earlier ones in snapshots. The
/// snapshot's updated_at, not the time it was replaced, dates the revision.
/// An old task does not become browsable by changing its kind to a note.
const REVISIONS: &str = concat!(
    "WITH ",
    visible!(),
    r#",
    selected AS (
        SELECT id, version, updated_at, title, memory AS context FROM visible
        WHERE $2::bigint IS NULL AND bot_id = $1
        UNION ALL
        SELECT d.id, d.version, d.updated_at, d.title, d.bot_id IS NULL OR d.id = x.memory_document_id
        FROM croffle.documents d JOIN croffle.bot_contexts x ON x.bot_id = $1
        WHERE d.id = $2 AND (croffle.document_reachable(d, $1) OR d.bot_id IS NULL)
    ), revisions AS (
        SELECT id, version, title,
               to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS updated_at
        FROM selected
        UNION ALL
        SELECT s.id, v.version, v.snapshot->>'title', v.snapshot->>'updated_at'
        FROM selected s JOIN croffle.document_versions v ON v.document_id = s.id
        WHERE s.context AND ($2 IS NOT NULL OR v.version > 1)
           OR NOT s.context AND v.snapshot->>'status' <> 'archived'
              AND coalesce(v.snapshot->'metadata'->>'kind', '') NOT IN ('task', 'archive')
    )
    SELECT jsonb_build_object('total', (SELECT count(*) FROM revisions), 'items', coalesce((
        SELECT jsonb_agg(CASE WHEN $2 IS NULL THEN to_jsonb(p) ELSE
               jsonb_build_object('version', p.version, 'updated_at', p.updated_at) END
               ORDER BY CASE WHEN $2 IS NULL THEN p.updated_at END DESC, p.id DESC, p.version DESC) FROM (
            SELECT * FROM revisions
            ORDER BY CASE WHEN $2 IS NULL THEN updated_at END DESC, id DESC, version DESC LIMIT $3 OFFSET $4
        ) p
    ), '[]'::jsonb))"#
);

async fn revisions(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    id: Option<i64>,
    offset: i64,
    limit: i64,
) -> Result<Value, Fault> {
    page(offset, limit)?;
    if let Some(id) = id {
        target(tx, bot, id, false).await?;
    }
    Ok(sqlx::query_scalar(REVISIONS)
        .bind(bot)
        .bind(id)
        .bind(limit)
        .bind(offset)
        .fetch_one(&mut **tx)
        .await?)
}

/// Provenance can name arbitrary events. Only return actual messages in
/// direct, navigable chats, never control events or node command arguments.
/// As in chat::tree::latest, a multipart reply belongs to its final cursor.
const SOURCES: &str = r#"
    SELECT jsonb_build_object('items', coalesce(jsonb_agg(to_jsonb(m) ORDER BY m.cursor DESC), '[]'::jsonb))
    FROM (
        SELECT e.cursor, e.session_id, e.created_at_ms,
               left(btrim(regexp_replace(CASE
                   WHEN e.kind = 'user' AND e.text ~ '^\s*/(run|read|write|computer)(@\d+)?\s'
                       THEN substring(e.text FROM '^\s*(/\S+)')
                   ELSE coalesce(head.text, e.text) END, '\s+', ' ', 'g')), 240) AS preview
        FROM croffle.document_sources ds
        JOIN croffle.events e ON e.cursor = ds.event_cursor AND e.bot_id = $1
        JOIN croffle.sessions s ON s.id = e.session_id AND s.bot_id = $1
        LEFT JOIN LATERAL (
            SELECT p.text FROM croffle.events p
            WHERE e.kind = 'assistant' AND p.session_id = e.session_id AND p.cursor < e.cursor
              AND p.cursor > coalesce((
                  SELECT b.cursor FROM croffle.events b
                  WHERE b.session_id = e.session_id AND b.cursor < e.cursor
                    AND NOT (b.kind = 'assistant_part' AND b.bot_id = e.bot_id)
                  ORDER BY b.cursor DESC LIMIT 1
              ), 0) AND p.text ~ '\S'
            ORDER BY p.cursor LIMIT 1
        ) head ON true
        WHERE ds.document_id = $2 AND e.kind IN ('user', 'assistant', 'assistant_images')
          AND (head.text IS NOT NULL OR e.text ~ '\S' OR e.image_count > 0 OR e.file_count > 0)
          AND s.members = '{}' AND NOT s.channel_only AND s.notes_version = 0 AND NOT s.archived
          AND NOT EXISTS (SELECT 1 FROM croffle.archived_chat_folders f WHERE f.id = s.folder_id)
        ORDER BY e.cursor DESC LIMIT 256
    ) m"#;

pub(super) async fn execute(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    request: Value,
    device: i64,
) -> Result<Value, Fault> {
    let actor = Actor::Device(device);
    let request = serde_json::from_value(request).map_err(|_| Fault::Invalid)?;
    let (value, skill) = match request {
        Request::List {
            section,
            q,
            offset,
            limit,
            linked_to,
        } => {
            page(offset, limit)?;
            let skills = matches!(section, Section::Skills);
            if q.chars().count() > search::MAX_QUERY
                || q.contains('\0')
                || (skills && linked_to.is_some())
            {
                return Err(Fault::Invalid);
            }
            let q = q.trim();
            let sql = if q.is_empty() { RECENT } else { MATCHING };
            let mut query = sqlx::query_scalar(sql)
                .bind(bot)
                .bind(search::words(q))
                .bind(skills)
                .bind(linked_to)
                .bind(limit)
                .bind(offset);
            if !q.is_empty() {
                search::set_threshold(tx).await?;
                query = query.bind(q);
            }
            return query.fetch_optional(&mut **tx).await?.ok_or(Fault::Invalid);
        }
        Request::Activity { offset, limit } => {
            return revisions(tx, bot, None, offset, limit).await;
        }
        Request::History { id, offset, limit } => {
            return revisions(tx, bot, Some(id), offset, limit).await;
        }
        Request::Sources { id } => {
            target(tx, bot, id, false).await?;
            return Ok(sqlx::query_scalar(SOURCES)
                .bind(bot)
                .bind(id)
                .fetch_one(&mut **tx)
                .await?);
        }
        Request::Read { id, version } => {
            let kind = target(tx, bot, id, false).await?;
            let row = store::read(
                &mut **tx,
                bot,
                actor,
                json!({"op":"read","id":id,"version":version}),
            )
            .await?;
            let metadata = row["metadata"]["kind"].as_str();
            let plain = matches!(kind, Target::Note | Target::Skill);
            if plain
                && (row["status"] == "archived" || matches!(metadata, Some("task" | "archive")))
            {
                return Err(Fault::Invalid);
            }
            let skill = kind == Target::Skill || (plain && metadata == Some("skill"));
            (row, skill)
        }
        Request::Edit { id, version, .. } | Request::Forget { id, version } => {
            let kind = target(tx, bot, id, true).await?;
            let mut change = json!({"op":"edit","id":id,"version":version});
            let forget = if let Request::Edit { content, .. } = request {
                change["content"] = Value::String(content);
                false
            } else {
                match kind {
                    Target::User => change["content"] = json!(""),
                    Target::Memory => {
                        change["content"] = json!("");
                        change["summary"] = json!("");
                        change["links"] = json!([]);
                    }
                    Target::Note => change["status"] = json!("archived"),
                    Target::Skill => return Err(Fault::Invalid),
                }
                true
            };
            let row = store::write(tx, bot, actor, change).await?;
            announce(tx, bot, actor, Some(version), &row).await?;
            if forget {
                return Ok(json!({}));
            }
            (row, false)
        }
    };
    let current = value.get("current_version").is_none();
    let mut doc = super::doc(value, skill);
    filter_links(tx, bot, &mut doc).await?;
    if skill {
        let (shared, enabled, owner, recipients): (bool, bool, Option<i64>, Option<Vec<i64>>) = sqlx::query_as(
            "SELECT (d.shared OR d.skill_bot_ids IS NOT NULL), EXISTS (SELECT 1 FROM croffle.skill_activations a \
                 WHERE a.bot_id = d.bot_id AND a.document_id = d.id AND a.version = d.version), \
                 (SELECT b.id FROM croffle.bots b WHERE b.id = d.bot_id), d.skill_bot_ids \
             FROM croffle.documents d WHERE d.id = $1",
        )
        .bind(doc["id"].as_i64())
        .fetch_one(&mut **tx)
        .await?;
        doc["shared"] = shared.into();
        doc["visibility"] = json!(if !shared {
            "owner"
        } else if recipients.is_some() {
            "selected"
        } else {
            "all"
        });
        doc["bot_ids"] = json!(recipients);
        doc["enabled"] = (current && enabled).into();
        doc["bot_id"] = owner.into();
    }
    Ok(doc)
}
