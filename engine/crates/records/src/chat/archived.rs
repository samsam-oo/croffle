//! Read-only archive discovery, separate from active message search and restore.
//!
//! `POST /api/chat/archived` lists private bot chats archived themselves or
//! through any folder ancestor, never hidden chats, channel-only sessions or
//! retired chats. It reuses search's literal words, the tree's displayed titles
//! and its exact last-message previews. See the complete contract beside
//! Message search in `docs/security.md`.
//!
//! A page that knows chats with friends (module [`crate::events::posts`]) also gets
//! those that are over or archived, with `room` and `bot_id` 0. They are groups
//! to the filter `kind`, and a match in one names its `author` and
//! `author_bot` instead of a role.

use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use croffle_engine_core::text::chat_links;
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::types::Json;
use sqlx::{Postgres, Transaction};
use tokio::sync::Semaphore;

use super::{search, tree};
use crate::db::PgPool;
use crate::events::posts;
use crate::http;
use crate::services::Services;
use crate::{Fault, api};

/// Room for a fully escaped 256-character query, an echoed displayed-title
/// cursor, and all filters.
pub const MAX_BYTES: usize = 8 * 1024;
const DEFAULT_LIMIT: i64 = 20;
const MAX_LIMIT: i64 = 100;
const STATEMENT_TIME: Duration = Duration::from_secs(2);
const PAGE_TIME: Duration = Duration::from_secs(6);
static ARCHIVES: Semaphore = Semaphore::const_new(2);

/// A folder's full path and inherited archive state; eight levels, as in the
/// tree. Dates on old archive markers remain null rather than being invented.
/// Keep the old raw title key for filtering and ordering, without the tree's
/// extra token context. Only derived link-containing cursor titles need their
/// raw key reread; ordinary cursors keep their echoed key across renames.
const LIST: &str = concat!(
    "WITH RECURSIVE folders AS ( \
        SELECT f.id, f.title AS text_path, \
            jsonb_build_array(jsonb_build_object('id', f.id, 'title', f.title, \
                'archived', f.archived)) AS path, \
            f.archived, f.archived_at_ms, 1 AS depth \
        FROM croffle.chat_folders f WHERE f.parent_id IS NULL \
        UNION ALL \
        SELECT f.id, p.text_path || ' › ' || f.title, p.path || jsonb_build_array( \
            jsonb_build_object('id', f.id, 'title', f.title, 'archived', f.archived)), \
            p.archived OR f.archived, greatest(p.archived_at_ms, f.archived_at_ms), p.depth + 1 \
        FROM croffle.chat_folders f JOIN folders p ON f.parent_id = p.id WHERE p.depth < 8 \
    ), raw_candidates AS ( \
        SELECT s.id, s.room, coalesce(s.bot_id, 0) AS bot_id, s.members, ",
    tree::displayed_title!(),
    " AS title, s.title = $1 AS derived_title, \
            s.folder_id, coalesce(f.path, '[]'::jsonb) AS folder_path, \
            coalesce(f.text_path, '') AS text_path, \
            s.archived, coalesce(f.archived, false) AS archived_by_folder, \
            greatest(r.archived_at_ms, f.archived_at_ms) AS archived_at_ms, \
            floor(extract(epoch FROM s.created_at) * 1000)::bigint AS created_at_ms, \
            coalesce((SELECT max(e.cursor) FROM croffle.event_records e \
                WHERE e.session_id = s.id AND e.cursor <= $3 AND e.hidden_by = 0 \
                    AND CASE WHEN e.room_seq = 0 \
                        THEN e.kind NOT IN ('bot', 'session', 'chat_tree', 'channel', 'notice', \
                            'notice_sent', 'job_state', 'chat_rewound', 'chat_restored', 'chat_react') \
                        ELSE ",
    posts::shown!("e"),
    " END), 0) AS activity \
        FROM croffle.chat_sessions s JOIN croffle.session_records r ON r.id = s.id \
        LEFT JOIN folders f ON f.id = s.folder_id \
        WHERE s.id <= $4 AND ($24 OR s.room IS NULL) AND NOT s.channel_only AND NOT s.hidden \
            AND (s.archived OR coalesce(f.archived, false)) \
            AND ($20::boolean IS NULL OR coalesce(f.archived, false) = $20) \
            AND ($5::bigint IS NULL OR s.bot_id = $5 OR $5 = ANY(s.members)) \
            AND (NOT $6 OR s.folder_id IS NOT DISTINCT FROM $7::bigint) \
            AND ($8::text IS NULL OR (CASE WHEN s.room IS NULL AND cardinality(s.members) = 0 \
                THEN 'direct' ELSE 'group' END) = $8) \
    ), candidates AS MATERIALIZED ( \
        SELECT r.*, CASE WHEN r.derived_title \
            THEN btrim(left(btrim(regexp_replace(r.title, '[[:space:][:cntrl:]]+', ' ', 'g')), $2)) \
            ELSE r.title END AS title_key FROM raw_candidates r \
    ), keyed AS ( \
        SELECT c.*, hit.message_source, CASE $9::text WHEN 'activity_desc' THEN activity \
            WHEN 'archived_desc' THEN coalesce(archived_at_ms, 0) \
            WHEN 'archived_asc' THEN coalesce(archived_at_ms, 0) \
            ELSE created_at_ms END AS number \
        FROM candidates c LEFT JOIN LATERAL ( \
            SELECT jsonb_build_object('cursor', m.cursor, 'bot_id', m.bot_id, \
                'role', CASE WHEN e.kind IN ('user', 'import_user', 'import_user_part') \
                    THEN 'user' WHEN e.room_seq > 0 THEN 'post' ELSE 'assistant' END, \
                'author', e.author, 'author_bot', e.author_bot, 'created_at_ms', m.created_at_ms, \
                'cut', x.start > $25 + 1, 'lead', least(x.start - 1, $25), \
                'text', substr(e.text, greatest(x.start - $25, 1), \
                    $22 + least(x.start - 1, $25)), \
                'more', char_length(e.text) >= x.start + $22) AS message_source \
            FROM croffle.chat_events e CROSS JOIN LATERAL ( \
                (SELECT n.cursor, n.bot_id, n.created_at_ms FROM croffle.chat_events n \
                WHERE e.of_seq = 0 AND n.session_id = e.session_id AND n.cursor >= e.cursor \
                    AND n.cursor <= $3 \
                    AND n.kind NOT IN ('import_user_part', 'import_assistant_part') \
                ORDER BY n.cursor LIMIT 1) \
                UNION ALL \
                SELECT n.cursor, n.bot_id, n.created_at_ms FROM croffle.chat_events n \
                WHERE e.of_seq > 0 AND n.session_id = e.session_id AND n.room_seq > 0 \
                    AND n.room_seq = e.of_seq \
            ) m CROSS JOIN LATERAL ( \
                SELECT greatest(min(strpos(lower(e.text), lower(w))) - $21, 1) AS start \
                FROM unnest($14::text[]) w \
            ) x \
            WHERE $19::boolean AND cardinality($14::text[]) > 0 \
                AND e.session_id = c.id AND e.cursor <= $3 \
                AND (e.kind IN ('user', 'assistant', 'assistant_part', \
                    'import_user', 'import_assistant', \
                    'import_user_part', 'import_assistant_part', 'post_edit') OR ",
    posts::shown!("e"),
    ") AND NOT ",
    posts::superseded!("e"),
    " AND NOT EXISTS (SELECT 1 FROM unnest($14::text[]) w \
                    WHERE strpos(lower(e.text), lower(w)) = 0) \
            ORDER BY e.cursor DESC LIMIT 1 \
        ) hit ON true WHERE \
            ($10::bigint IS NULL OR created_at_ms >= $10) \
            AND ($11::bigint IS NULL OR created_at_ms < $11) \
            AND ($12::bigint IS NULL OR archived_at_ms >= $12) \
            AND ($13::bigint IS NULL OR archived_at_ms < $13) \
            AND (cardinality($14::text[]) = 0 \
                OR NOT EXISTS (SELECT 1 FROM unnest($14::text[]) w \
                    WHERE strpos(lower(c.title_key), lower(w)) = 0) \
                OR NOT EXISTS (SELECT 1 FROM unnest($14::text[]) w \
                    WHERE strpos(lower(c.text_path), lower(w)) = 0) \
                OR EXISTS (SELECT 1 FROM croffle.bots b \
                    WHERE (b.id = c.bot_id OR b.id = ANY(c.members)) \
                        AND NOT EXISTS (SELECT 1 FROM unnest($14::text[]) w \
                            WHERE strpos(lower(b.name), lower(w)) = 0)) \
                OR hit.message_source IS NOT NULL) \
    ) SELECT k.*, (SELECT nullif(e.created_at_ms, 0) FROM croffle.event_records e \
        WHERE e.cursor = k.activity) AS last_activity_at_ms, \
        coalesce((SELECT jsonb_agg(jsonb_build_object('id', b.id, 'name', b.name) \
            ORDER BY b.id <> k.bot_id, array_position(k.members, b.id), b.id) \
        FROM croffle.bots b WHERE b.id = k.bot_id OR b.id = ANY(k.members)), '[]'::jsonb) AS bots \
    FROM keyed k WHERE $15::bigint IS NULL OR \
        CASE WHEN $9 = 'title_asc' THEN \
            (title_key COLLATE \"C\", id) > (coalesce((SELECT title_key FROM candidates \
                WHERE id = $15 AND derived_title AND (strpos(title, '#[') > 0 OR char_length(title) > $2)), \
                $17::text) COLLATE \"C\", $15) \
        WHEN $9 = 'archived_asc' THEN (archived_at_ms IS NULL, number, id) \
            > ($23::boolean, $16::bigint, $15) \
        WHEN $9 = 'created_asc' THEN (number, id) > ($16::bigint, $15) \
        ELSE (number, id) < ($16::bigint, $15) END \
    ORDER BY CASE WHEN $9 = 'title_asc' THEN title_key END COLLATE \"C\" ASC, \
        CASE WHEN $9 = 'archived_asc' THEN archived_at_ms IS NULL END ASC, \
        CASE WHEN $9 IN ('created_asc', 'archived_asc') THEN number END ASC, \
        CASE WHEN $9 NOT IN ('title_asc', 'created_asc', 'archived_asc') THEN number END DESC, \
        CASE WHEN $9 IN ('title_asc', 'created_asc', 'archived_asc') THEN id END ASC, id DESC \
    LIMIT $18"
);

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Sort {
    #[default]
    ActivityDesc,
    CreatedDesc,
    CreatedAsc,
    ArchivedDesc,
    ArchivedAsc,
    TitleAsc,
}

impl Sort {
    fn as_str(self) -> &'static str {
        match self {
            Self::ActivityDesc => "activity_desc",
            Self::CreatedDesc => "created_desc",
            Self::CreatedAsc => "created_asc",
            Self::ArchivedDesc => "archived_desc",
            Self::ArchivedAsc => "archived_asc",
            Self::TitleAsc => "title_asc",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Direct,
    Group,
}

impl Kind {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Group => "group",
        }
    }
}

/// Missing means every folder; explicit null means only the root.
fn folder<'de, D: Deserializer<'de>>(de: D) -> Result<Option<Option<i64>>, D::Error> {
    Option::<i64>::deserialize(de).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RequestBody {
    #[serde(default, deserialize_with = "crate::settings::present")]
    q: Option<String>,
    #[serde(default)]
    search_messages: bool,
    #[serde(default, deserialize_with = "crate::settings::present")]
    archived_by_folder: Option<bool>,
    #[serde(default, deserialize_with = "crate::settings::present")]
    bot_id: Option<i64>,
    #[serde(default, deserialize_with = "folder")]
    folder_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "crate::settings::present")]
    kind: Option<Kind>,
    #[serde(default, deserialize_with = "crate::settings::present")]
    created_from_ms: Option<i64>,
    #[serde(default, deserialize_with = "crate::settings::present")]
    created_to_ms: Option<i64>,
    #[serde(default, deserialize_with = "crate::settings::present")]
    archived_from_ms: Option<i64>,
    #[serde(default, deserialize_with = "crate::settings::present")]
    archived_to_ms: Option<i64>,
    #[serde(default)]
    sort: Sort,
    #[serde(default, deserialize_with = "crate::settings::present")]
    limit: Option<i64>,
    #[serde(default, deserialize_with = "api::optional_object")]
    after: Option<Cursor>,
}

/// The next request echoes this unchanged, with the same filters and sort.
/// Message and chat high-water marks keep new records from shifting pages.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    unknown: bool,
    id: i64,
    number: i64,
    title: String,
    sort: Sort,
    through: i64,
    max_id: i64,
}

#[derive(Deserialize, Serialize)]
struct Bot {
    id: i64,
    name: String,
}

#[derive(Deserialize, Serialize)]
struct Folder {
    id: i64,
    title: String,
    archived: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    /// Of `author` in a chat with friends.
    Post,
}

#[derive(Deserialize)]
struct MessageSource {
    cursor: i64,
    bot_id: i64,
    role: Role,
    author: Option<String>,
    author_bot: i64,
    created_at_ms: i64,
    cut: bool,
    lead: i32,
    text: String,
    more: bool,
}

#[derive(Serialize)]
struct MessageMatch {
    cursor: i64,
    bot_id: i64,
    role: Role,
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    author_bot: Option<i64>,
    created_at_ms: i64,
    snippet: String,
}

impl From<MessageSource> for MessageMatch {
    fn from(source: MessageSource) -> Self {
        Self {
            cursor: source.cursor,
            bot_id: source.bot_id,
            role: source.role,
            author_bot: source.author.is_some().then_some(source.author_bot),
            author: source.author,
            created_at_ms: source.created_at_ms,
            snippet: search::window(&source.text, source.lead, source.cut, source.more),
        }
    }
}

#[derive(sqlx::FromRow, Serialize)]
struct Chat {
    id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    room: Option<String>,
    bot_id: i64,
    members: Vec<i64>,
    bots: Json<Vec<Bot>>,
    title: String,
    #[serde(skip)]
    derived_title: bool,
    folder_id: Option<i64>,
    folder_path: Json<Vec<Folder>>,
    archived: bool,
    archived_by_folder: bool,
    archived_at_ms: Option<i64>,
    created_at_ms: i64,
    activity: i64,
    #[serde(skip)]
    number: i64,
    #[sqlx(skip)]
    message_count: i64,
    #[sqlx(skip)]
    first_message_at_ms: Option<i64>,
    #[sqlx(skip)]
    last_message_at_ms: Option<i64>,
    last_activity_at_ms: Option<i64>,
    #[sqlx(skip)]
    last_message: Option<tree::latest::Last>,
    #[serde(skip)]
    message_source: Option<Json<MessageSource>>,
    #[sqlx(skip)]
    message_match: Option<MessageMatch>,
}

#[derive(Serialize)]
pub struct Page {
    chats: Vec<Chat>,
    next: Option<Cursor>,
}

/// Domain entry point for an authenticated workspace, also usable by a future
/// transport. Read-only; neither restoring nor active search is involved.
/// `friends` is whether it has chats with friends.
pub(crate) async fn list(
    pool: &PgPool,
    request: RequestBody,
    friends: bool,
) -> Result<Page, Fault> {
    let query = request.q.as_deref().map(search::words).transpose()?;
    let limit = request.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit)
        || request.bot_id.is_some_and(|id| id <= 0)
        || request.folder_id.flatten().is_some_and(|id| id <= 0)
        || !dates(request.created_from_ms, request.created_to_ms)
        || !dates(request.archived_from_ms, request.archived_to_ms)
        || request.after.as_ref().is_some_and(|cursor| {
            cursor.id <= 0
                || cursor.max_id < cursor.id
                || cursor.through < 0
                || cursor.number < 0
                || cursor.sort != request.sort
                || cursor.title.len() > 480
                || cursor.title.contains('\0')
        })
    {
        return Err(Fault::Invalid);
    }
    let _permit = ARCHIVES.acquire().await.map_err(|_| Fault::Unavailable)?;
    tokio::time::timeout(
        PAGE_TIME,
        page(pool, &request, query.as_deref(), limit, friends),
    )
    .await
    .map_err(|_| Fault::Unavailable)?
}

fn dates(from: Option<i64>, to: Option<i64>) -> bool {
    !from.is_some_and(|value| value < 0)
        && !to.is_some_and(|value| value < 0)
        && !matches!((from, to), (Some(from), Some(to)) if from >= to)
}

async fn page(
    pool: &PgPool,
    request: &RequestBody,
    query: Option<&[String]>,
    limit: i64,
    friends: bool,
) -> Result<Page, Fault> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT set_config('statement_timeout', $1, true)")
        .bind(STATEMENT_TIME.as_millis().to_string())
        .execute(&mut *tx)
        .await?;
    let after = request.after.as_ref();
    let (max_id, through) = if let Some(after) = after {
        (after.max_id, after.through)
    } else {
        sqlx::query_as::<_, (i64, i64)>(
            "SELECT coalesce(max(id), 0), \
                coalesce((SELECT max(cursor) FROM croffle.chat_events), 0) \
             FROM croffle.chat_sessions",
        )
        .fetch_one(&mut *tx)
        .await?
    };
    let words = query.unwrap_or_default();
    let mut chats: Vec<Chat> = sqlx::query_as(LIST)
        .bind(tree::NEW_CHAT)
        .bind(120_i32)
        .bind(through)
        .bind(max_id)
        .bind(request.bot_id)
        .bind(request.folder_id.is_some())
        .bind(request.folder_id.flatten())
        .bind(request.kind.as_ref().map(Kind::as_str))
        .bind(request.sort.as_str())
        .bind(request.created_from_ms)
        .bind(request.created_to_ms)
        .bind(request.archived_from_ms)
        .bind(request.archived_to_ms)
        .bind(words)
        .bind(after.map(|cursor| cursor.id))
        .bind(after.map(|cursor| cursor.number))
        .bind(after.map(|cursor| cursor.title.as_str()))
        .bind(limit + 1)
        .bind(request.search_messages)
        .bind(request.archived_by_folder)
        .bind(search::SNIPPET_LEAD as i32)
        .bind(search::SNIPPET_WINDOW)
        .bind(after.is_some_and(|cursor| cursor.unknown))
        .bind(friends)
        .bind(chat_links::MAX_TOKEN_CHARS as i32)
        .fetch_all(&mut *tx)
        .await?;
    let more = chats.len() > usize::try_from(limit).map_err(|_| Fault::Invalid)?;
    if more {
        chats.pop();
    }
    details(&mut tx, &mut chats, through).await?;
    let next = chats.last().filter(|_| more).map(|chat| Cursor {
        unknown: request.sort == Sort::ArchivedAsc && chat.archived_at_ms.is_none(),
        id: chat.id,
        number: chat.number,
        title: chat.title.clone(),
        sort: request.sort,
        through,
        max_id,
    });
    tx.commit().await?;
    Ok(Page { chats, next })
}

/// Counts logical user messages and finished replies, not streaming/tool events
/// or `_part` chunks. Imports have one terminal event per logical message too.
async fn details(
    tx: &mut Transaction<'_, Postgres>,
    chats: &mut [Chat],
    through: i64,
) -> Result<(), Fault> {
    if chats.is_empty() {
        return Ok(());
    }
    let ids: Vec<i64> = chats.iter().map(|chat| chat.id).collect();
    let friends = chats.iter().any(|chat| chat.room.is_some());
    let mut previews = tree::latest::load(tx, Some(&ids), through, friends).await?;
    let mut stats: Vec<(i64, i64, Option<i64>, Option<i64>)> = sqlx::query_as(
        "SELECT session_id, count(*), min(nullif(created_at_ms, 0)), max(nullif(created_at_ms, 0)) \
         FROM croffle.events WHERE session_id = ANY($1) AND cursor <= $2 \
             AND kind IN ('user', 'assistant', 'import_user', 'import_assistant') \
         GROUP BY session_id",
    )
    .bind(&ids)
    .bind(through)
    .fetch_all(&mut **tx)
    .await?;
    if friends {
        // One post to several bots is an entry for each.
        let posts: Vec<(i64, i64, Option<i64>, Option<i64>)> = sqlx::query_as(concat!(
            "SELECT e.session_id, count(DISTINCT coalesce(e.post->>'batch', e.post->>'id')), \
                 min(nullif(e.created_at_ms, 0)), max(nullif(e.created_at_ms, 0)) \
             FROM croffle.chat_events e \
             WHERE e.session_id = ANY($1) AND e.cursor <= $2 AND ",
            posts::shown!("e"),
            " GROUP BY e.session_id"
        ))
        .bind(&ids)
        .bind(through)
        .fetch_all(&mut **tx)
        .await?;
        stats.extend(posts);
    }
    for chat in chats {
        if chat.derived_title
            && let std::borrow::Cow::Owned(title) = tree::display_title(&chat.title)
        {
            chat.title = title;
        }
        chat.last_message = previews.remove(&chat.id);
        chat.message_match = chat.message_source.take().map(|Json(source)| source.into());
        if let Some((_, count, first, last)) = stats.iter().find(|(id, ..)| *id == chat.id) {
            chat.message_count = *count;
            chat.first_message_at_ms = *first;
            chat.last_message_at_ms = *last;
        }
    }
    Ok(())
}

pub async fn post(State(state): State<Services>, request: Request) -> Response {
    if let Err(fault) = api::device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let friends = match posts::listed(&state, request.extensions()).await {
        Ok(friends) => friends,
        Err(fault) => return http::fault(fault),
    };
    let request = match api::read_json_within(request, MAX_BYTES).await {
        Ok(request) => request,
        Err(response) => return response,
    };
    match list(&state.pool, request, friends).await {
        Ok(page) => api::respond(StatusCode::OK, &page),
        Err(fault) => http::fault(fault),
    }
}
