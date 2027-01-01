use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};

use super::{Fault, Origin};

// Neither list nor timeline projects the body column. Pending commands are
// deliberately visible only in detail, where a user can inspect them whole.
macro_rules! summary {
    () => {"jsonb_build_object('id',a.id,'title',a.title,'agent','Claude Code',
        'bot_id',a.bot_id,'node',a.node_id,'node_name',coalesce(d.name,d.hostname),
        'state',a.state,'needs_user',a.state IN ('approval','question'),
        'created_at_ms',floor(extract(epoch FROM a.created_at)*1000)::bigint,
        'elapsed_ms',greatest(0,floor(extract(epoch FROM (coalesce(a.ended_at,now())-a.created_at))*1000)::bigint),
        'can_instruct',a.ended_at IS NULL AND a.state<>'stopping' OR (a.state='done' AND a.ended_at>now()-interval '9 minutes'),
        'queued',cardinality(a.queued))"};
}

// Only the app learns which other chats a session belongs to.
macro_rules! chats {
    ($app:literal) => {
        concat!(
            " || CASE WHEN ",
            $app,
            " THEN jsonb_build_object('chat_id',a.chat_id,'chats',
        (SELECT coalesce(jsonb_agg(l.chat_id ORDER BY l.chat_id),'[]'::jsonb)
            FROM croffle.acp_links l WHERE l.session_id=a.id)) ELSE '{}'::jsonb END"
        )
    };
}

pub(super) async fn list(
    tx: &mut Transaction<'_, Postgres>,
    origin: Option<Origin>,
    chat: Option<i64>,
    offset: i64,
) -> Result<Value, Fault> {
    if offset < 0 || chat.is_some_and(|n| n <= 0 || origin.is_some_and(|o| o.chat != n)) {
        return Err(Fault::Invalid);
    }
    let count = if origin.is_some() { 10 } else { 50 };
    let mut sessions:Vec<Value>=sqlx::query_scalar(concat!("SELECT ",summary!(),chats!("$2::bigint IS NULL"),"
        FROM croffle.acp_sessions a LEFT JOIN croffle.devices d ON a.node_id=d.id
        WHERE ($1::bigint IS NULL OR EXISTS (SELECT 1 FROM croffle.acp_links l WHERE l.session_id=a.id AND l.chat_id=$1))
        AND ($2::bigint IS NULL OR (a.bot_id=$2 AND EXISTS (SELECT 1 FROM croffle.node_grants g WHERE g.node_id=a.node_id
            AND g.scopes & 3=3 AND (g.bot_ids IS NULL OR a.bot_id=ANY(g.bot_ids)))))
        ORDER BY (a.state IN ('approval','question')) DESC, (a.ended_at IS NULL) DESC, a.id DESC LIMIT $3 OFFSET $4"))
        .bind(origin.map(|o|o.chat).or(chat)).bind(origin.map(|o|o.bot)).bind(count+1_i64).bind(offset).fetch_all(&mut **tx).await?;
    let more = sessions.len() > count as usize;
    sessions.truncate(count as usize);
    Ok(json!({"sessions":sessions,"more":more}))
}

pub(super) async fn detail(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    before: Option<i64>,
    limit: Option<i64>,
    bot: bool,
) -> Result<Value, Fault> {
    let limit = limit.unwrap_or(if bot { 8 } else { 40 });
    if !(1..=100).contains(&limit) || before.is_some_and(|n| n <= 0) {
        return Err(Fault::Invalid);
    }
    let limit = if bot { limit.min(8) } else { limit };
    let session:Value=sqlx::query_scalar(concat!("SELECT ",summary!(),chats!("NOT $2")," || jsonb_build_object(
        'folder',a.folder,'task',CASE WHEN NOT $2 THEN a.task END,'pending',CASE WHEN NOT $2 OR a.state='bot_question' THEN a.pending END,
        'result',a.result,'linked_chats', (SELECT coalesce(jsonb_agg(jsonb_build_object('id',s.id,'title',s.title) ORDER BY s.id),'[]'::jsonb)
            FROM croffle.acp_links l JOIN croffle.sessions s ON s.id=l.chat_id WHERE l.session_id=a.id AND NOT $2))
        FROM croffle.acp_sessions a LEFT JOIN croffle.devices d ON a.node_id=d.id WHERE a.id=$1"))
        .bind(id).bind(bot).fetch_one(&mut **tx).await?;
    let mut steps:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'kind',kind,'summary',summary,'file',file,
        'added',added,'removed',removed,'size',size,'cut',cut,'reason',reason,
        'lines',CASE WHEN kind='output' AND NOT cut THEN length(body)-length(replace(body,E'\\n',''))+(right(body,1)<>E'\\n')::int END,'created_at_ms',floor(extract(epoch FROM created_at)*1000)::bigint)
        FROM croffle.acp_steps WHERE session_id=$1 AND id<$2 ORDER BY id DESC LIMIT $3")
        .bind(id).bind(before.unwrap_or(i64::MAX)).bind(limit+1).fetch_all(&mut **tx).await?;
    let more = steps.len() > limit as usize;
    steps.truncate(limit as usize);
    steps.reverse();
    let mut answer = json!({"session":session,"steps":steps,"more":more});
    if !bot && before.is_none() {
        answer["changed"] = sqlx::query_scalar(
            "SELECT jsonb_build_object('files',count(DISTINCT file),'added',coalesce(sum(added),0),'removed',coalesce(sum(removed),0))
            FROM croffle.acp_steps WHERE session_id=$1 AND kind='diff'",
        )
        .bind(id)
        .fetch_one(&mut **tx)
        .await?;
        answer["files"] = changed_files(tx, id, 0, FIRST_FILES).await?.into();
    }
    Ok(answer)
}

/// What the timeline answers of them without being asked.
const FIRST_FILES: i64 = 4;
const FILE_PAGE: i64 = 100;
/// The most edits of one file that are listed; `edits` counts them all.
const MAX_EDITS: i32 = 200;

/// The files a session changed, the latest first, each with the steps that
/// hold its edits, oldest first.
async fn changed_files(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    offset: i64,
    limit: i64,
) -> Result<Vec<Value>, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT jsonb_build_object('file',file,'added',coalesce(sum(added),0),'removed',coalesce(sum(removed),0),
            'edits',count(*),'steps',to_jsonb((array_agg(id ORDER BY id))[1:$4]))
        FROM croffle.acp_steps WHERE session_id=$1 AND kind='diff' AND file IS NOT NULL
        GROUP BY file ORDER BY max(id) DESC LIMIT $2 OFFSET $3",
    )
    .bind(id)
    .bind(limit)
    .bind(offset)
    .bind(MAX_EDITS)
    .fetch_all(&mut **tx)
    .await?)
}

pub(super) async fn files(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    offset: i64,
) -> Result<Value, Fault> {
    if offset < 0 {
        return Err(Fault::Invalid);
    }
    let mut files = changed_files(tx, id, offset, FILE_PAGE + 1).await?;
    let more = files.len() > FILE_PAGE as usize;
    files.truncate(FILE_PAGE as usize);
    Ok(json!({"files":files,"more":more}))
}

pub(super) async fn body(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    step: i64,
) -> Result<Value, Fault> {
    sqlx::query_scalar("SELECT jsonb_build_object('text',body,'cut',cut,'size',size) FROM croffle.acp_steps WHERE session_id=$1 AND id=$2")
        .bind(id).bind(step).fetch_optional(&mut **tx).await?.ok_or(Fault::Invalid)
}
