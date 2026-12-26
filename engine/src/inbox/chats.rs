//! Project only chat outcomes and cards, not the stream of work that made
//! them. Cursor IDs keep a read or a dismissal tied to one occurrence.

use futures_util::TryStreamExt as _;
use sqlx::Row as _;
use sqlx::postgres::PgRow;

use super::Item;
use crate::chat::tree;
use crate::http::AppState;
use crate::integrations::choices;
use crate::{Fault, guard, notifications};

macro_rules! cutoff {
    () => {
        "floor(extract(epoch FROM now() - interval '168 hours') * 1000)::bigint"
    };
}

macro_rules! running {
    ($turn:literal) => {
        concat!(
            "(",
            $turn,
            " = s.ai_turn OR ",
            $turn,
            " = ANY(s.parallel_turns)) AND NOT s.cancel_requested AND s.lease_expires > now()"
        )
    };
}

// Between logged changes, the oldest event still inside the window can
// age out, a turn can be stopped or lose its lease, a question can expire,
// and a choice can reopen on revocation. Probe the edge of each partial
// index and just the outstanding cards, not all the events in the window.
const STAMP: &str = concat!(
    "WITH live AS ( \
        SELECT q.session_id, q.turn, NULL::bigint AS decider FROM croffle.asking q \
        WHERE q.status = 'pending' AND q.expires_at > now() \
        UNION ALL SELECT a.session_id, a.ai_turn, NULL FROM croffle.approvals a \
        WHERE a.state = 'pending' AND a.ai_turn IS NOT NULL \
        UNION ALL SELECT c.session_id, c.turn, c.decided_by FROM croffle.integration_choices c \
        WHERE c.closed_at IS NULL \
    ), active AS ( \
        SELECT count(*) AS cards, count(d.id) AS decisions FROM live l \
        JOIN croffle.sessions s ON s.id = l.session_id \
        LEFT JOIN croffle.devices d ON d.id = l.decider WHERE ",
    running!("l.turn"),
    " ), oldest AS ( \
        SELECT first.created_at_ms FROM (VALUES ('assistant'), ('reminder'), ('ai_failed'), \
            ('approval_requested'), ('ask_requested')) k(kind) \
        CROSS JOIN LATERAL ( \
            SELECT e.created_at_ms FROM croffle.events e WHERE e.kind = k.kind \
                AND e.kind IN ('assistant','reminder','ai_failed','approval_requested','ask_requested') \
                AND e.created_at_ms >= ",
    cutoff!(),
    " ORDER BY e.created_at_ms LIMIT 1 \
        ) first \
        UNION ALL SELECT floor(extract(epoch FROM min(created_at)) * 1000)::bigint \
        FROM croffle.integration_choices WHERE selected IS NOT NULL \
            AND created_at >= now() - interval '168 hours' \
    ) SELECT int8send(cards) || int8send(decisions) || \
        int8send(coalesce((SELECT min(created_at_ms) FROM oldest), 0)) FROM active"
);

pub(super) async fn stamp(state: &AppState) -> Result<Vec<u8>, Fault> {
    Ok(sqlx::query_scalar(STAMP).fetch_one(&state.pool).await?)
}

// Group members answer in parallel. Only the latest start by this bot in
// this chat can identify the trigger of ending `e`. Empty means a message
// sent right before the turn; a queued message names its earlier cursor.
macro_rules! turn {
    () => {
        " LEFT JOIN LATERAL ( \
            SELECT cursor, text FROM croffle.events \
            WHERE session_id = e.session_id AND bot_id = e.bot_id \
                AND kind = 'ai_started' AND cursor < e.cursor \
            ORDER BY cursor DESC LIMIT 1 \
        ) t ON e.kind <> 'reminder' \
        LEFT JOIN croffle.events c ON c.cursor = \
            CASE WHEN t.text ~ '^[0-9]{1,18}$' THEN t.text::bigint END "
    };
}

// The report back to the person belongs here, not the messages between
// bots or the delegated work itself. Never include a channel's reply.
macro_rules! personal {
    () => {
        " (t.text = '' OR (c.session_id = e.session_id \
            AND c.kind IN ('user', 'scheduled', 'check_back', 'report'))) "
    };
}

macro_rules! scheduled {
    () => {
        " coalesce(c.kind IN ('scheduled', 'check_back'), false) "
    };
}

macro_rules! visible_reply {
    () => {
        " (e.text ~ '\\S' OR EXISTS ( \
            SELECT 1 FROM croffle.events i WHERE i.session_id = e.session_id \
                AND i.bot_id = e.bot_id AND i.cursor > t.cursor AND i.cursor < e.cursor \
                AND i.kind = 'assistant_images')) "
    };
}

// One failed task per chat, not one per attempt. A successful subsequent
// reply by that same bot clears the need to intervene; a recurring schedule
// must not silently clear the failure of a personal request (or vice versa).
const FAILURES: &str = concat!(
    "SELECT f.cursor, f.created_at_ms, f.text AS reason, ok.cursor IS NULL AS pending, \
        s.id AS session, b.name AS bot, ",
    tree::displayed_title!(),
    " AS title FROM croffle.sessions s \
    CROSS JOIN LATERAL ( \
        SELECT e.cursor, e.bot_id, e.created_at_ms, e.text, ",
    scheduled!(),
    " AS scheduled FROM croffle.events e ",
    turn!(),
    " WHERE e.session_id = s.id AND e.kind = 'ai_failed' AND ",
    personal!(),
    " ORDER BY e.cursor DESC LIMIT 1 \
    ) f JOIN croffle.bots b ON b.id = f.bot_id \
    LEFT JOIN LATERAL ( \
        SELECT e.cursor FROM croffle.events e ",
    turn!(),
    " WHERE e.session_id = s.id AND e.bot_id = f.bot_id AND e.cursor > f.cursor \
        AND e.kind = 'assistant' AND ",
    personal!(),
    " AND ",
    visible_reply!(),
    " AND f.scheduled = ",
    scheduled!(),
    " LIMIT 1 \
    ) ok ON true WHERE NOT s.channel_only AND (ok.cursor IS NULL OR f.created_at_ms >= ",
    cutoff!(),
    ") ORDER BY f.created_at_ms DESC, f.cursor DESC"
);

pub(crate) async fn failures(state: &AppState) -> Result<Vec<Item>, Fault> {
    let mut rows = sqlx::query(FAILURES)
        .bind(tree::NEW_CHAT)
        .bind(tree::MAX_TITLE_CHARS as i32)
        .fetch(&state.pool);
    let mut items = Vec::new();
    while let Some(row) = rows.try_next().await? {
        let body = match row.try_get("reason")? {
            "unauthorized" => "The bot couldn’t reply. Check its AI account and model.",
            "limited" => "The bot reached a limit. Try again later or shorten the request.",
            "interrupted" => "The engine restarted before the reply finished.",
            "runaway" => "The bot stopped after too many tool calls. Try a smaller task.",
            "invalid" => "The reply couldn’t be shown. Check the request before retrying.",
            _ => "The reply didn’t finish. Open the chat to review the task.",
        };
        items.push(item(&row, "failure", body.into(), row.try_get("pending")?)?);
    }
    Ok(items)
}

// Group before reading any message parts. The last visible message can
// span several parts and start after a tool or a steering message. Feed
// only the markers, canonical text and image captions to the same formatter
// as push, never deltas, prompts, tool results or approval actions.
const REPLIES: &str = concat!(
    "WITH endings AS ( \
        SELECT e.cursor, e.bot_id, e.session_id, e.created_at_ms, t.cursor AS turn, \
            e.kind = 'reminder' OR ",
    scheduled!(),
    " AS scheduled FROM croffle.events e ",
    turn!(),
    " WHERE e.kind IN ('assistant', 'reminder') AND e.created_at_ms >= ",
    cutoff!(),
    " AND (e.kind = 'reminder' OR (",
    personal!(),
    " AND ",
    visible_reply!(),
    ")) \
    ), latest AS ( \
        SELECT DISTINCT ON (session_id, scheduled) *, \
            count(*) OVER (PARTITION BY session_id, scheduled) AS total \
        FROM endings ORDER BY session_id, scheduled, cursor DESC \
    ) SELECT r.cursor, r.created_at_ms, r.scheduled, r.total, s.id AS session, \
        CASE WHEN p.cursor = r.cursor THEN b.name END AS bot, \
        CASE WHEN p.cursor = r.cursor THEN ",
    tree::displayed_title!(),
    " END AS title, p.kind, CASE WHEN p.kind IN ('ai_boundary', 'ai_steered', \
            'assistant_part', 'assistant', 'assistant_images', 'reminder') THEN p.text ELSE '' END AS fragment \
    FROM latest r JOIN croffle.sessions s ON s.id = r.session_id AND NOT s.channel_only \
    JOIN croffle.bots b ON b.id = r.bot_id \
    JOIN croffle.events p ON p.session_id = r.session_id AND p.bot_id = r.bot_id \
        AND p.cursor > coalesce(r.turn, r.cursor - 1) AND p.cursor <= r.cursor \
        AND (p.cursor = r.cursor OR p.kind IN ('ai_boundary', 'ai_steered', 'ai_tool', \
            'approval_requested', 'result', 'error', 'ask_requested', 'assistant_images', 'assistant_part')) \
    ORDER BY r.cursor DESC, p.cursor"
);

async fn replies(state: &AppState, items: &mut Vec<Item>) -> Result<(), Fault> {
    let mut rows = sqlx::query(REPLIES)
        .bind(tree::NEW_CHAT)
        .bind(tree::MAX_TITLE_CHARS as i32)
        .fetch(&state.pool);
    let mut reply = notifications::Reply::default();
    let mut caption = None;
    while let Some(row) = rows.try_next().await? {
        let kind = row.try_get("kind")?;
        let text: &str = row.try_get("fragment")?;
        let body = if kind == "reminder" {
            notifications::body(text, "Reminder")
        } else {
            reply.event(kind, text);
            if kind == "assistant_images" {
                caption = Some(text.to_owned());
            }
            if kind != "assistant" {
                continue;
            }
            let body = reply.body(caption.take().as_deref());
            reply = notifications::Reply::default();
            body
        };
        let kind = if row.try_get("scheduled")? {
            "scheduled"
        } else {
            "reply"
        };
        let mut entry = item(&row, kind, body, false)?;
        entry.count = row.try_get("total")?;
        items.push(entry);
    }
    Ok(())
}

// An approval can outlive the window when typed directly. Auto approvals
// have no request event. Expiration is not a user's denial. A hidden
// channel request can only be opened while it is still in Channel approvals.
// Questions have a deadline of at most 30 minutes. An account choice's event
// has no chat of its own, so navigate to the turn that owns its card.
const REQUESTS: &str = concat!(
    "WITH approvals AS ( \
        SELECT e.cursor, e.created_at_ms, e.session_id, e.bot_id, e.approval_id \
        FROM croffle.events e WHERE e.kind = 'approval_requested' AND e.created_at_ms >= ",
    cutoff!(),
    " UNION ALL SELECT e.cursor, e.created_at_ms, e.session_id, e.bot_id, e.approval_id \
        FROM croffle.approvals a JOIN croffle.events e ON e.approval_id = a.id \
        WHERE a.state = 'pending' AND e.kind = 'approval_requested' AND e.created_at_ms < ",
    cutoff!(),
    " ), cards AS ( \
        SELECT e.cursor, e.created_at_ms, e.session_id, e.bot_id, e.cursor AS anchor, \
            'approval' AS kind, a.id::text AS target, a.state AS status, NULL::text AS question \
        FROM approvals e JOIN croffle.approvals a ON a.id = e.approval_id AND a.session_id = e.session_id \
        JOIN croffle.sessions s ON s.id = a.session_id \
        WHERE (a.state = 'pending' AND (a.ai_turn IS NULL OR ",
    running!("a.ai_turn"),
    ")) OR (NOT s.channel_only AND a.state <> 'pending' AND NOT EXISTS ( \
            SELECT 1 FROM croffle.events d WHERE d.approval_id = a.id \
                AND d.kind = 'approval_denied' AND d.text = 'expired')) \
        UNION ALL SELECT e.cursor, e.created_at_ms, q.session_id, q.bot_id, e.cursor, \
            'question', q.request_id, q.status, coalesce(q.prompt::json #>> '{questions,0,title}', q.title) \
        FROM croffle.events e JOIN croffle.asking q ON q.request_id = e.text \
            AND q.session_id = e.session_id AND q.bot_id = e.bot_id \
        JOIN croffle.sessions s ON s.id = q.session_id AND NOT s.channel_only \
        WHERE e.kind = 'ask_requested' AND e.created_at_ms >= ",
    cutoff!(),
    " AND (q.status = 'answered' OR (q.status = 'pending' AND q.expires_at > now() AND ",
    running!("q.turn"),
    ")) \
        UNION ALL SELECT c.asked, floor(extract(epoch FROM c.created_at) * 1000)::bigint, \
            c.session_id, c.bot_id, c.turn, 'choice', c.id, \
            CASE WHEN c.closed_at IS NOT NULL THEN 'answered' \
                 WHEN c.selected IS NOT NULL THEN 'selected' ELSE 'pending' END, NULL \
        FROM croffle.integration_choices c JOIN croffle.sessions s ON s.id = c.session_id \
        WHERE c.asked IS NOT NULL AND NOT s.channel_only AND ((c.closed_at IS NULL AND ",
    running!("c.turn"),
    ") OR (c.selected IS NOT NULL AND c.created_at >= now() - interval '168 hours')) \
    ) SELECT r.*, b.name AS bot, CASE WHEN s.channel_only THEN 0 ELSE s.id END AS session, \
        CASE WHEN s.channel_only THEN 'Channel approvals' ELSE ",
    tree::displayed_title!(),
    " END AS title FROM cards r JOIN croffle.sessions s ON s.id = r.session_id \
        JOIN croffle.bots b ON b.id = r.bot_id"
);

async fn requests(state: &AppState, items: &mut Vec<Item>) -> Result<(), Fault> {
    let rows = sqlx::query(REQUESTS)
        .bind(tree::NEW_CHAT)
        .bind(tree::MAX_TITLE_CHARS as i32)
        .fetch_all(&state.pool)
        .await?;
    let mut open = None;
    for row in rows {
        let status: &str = row.try_get("status")?;
        let mut pending = status == "pending";
        let target: String = row.try_get("target")?;
        let (kind, body) = match row.try_get("kind")? {
            "question" => (
                "question",
                notifications::body(row.try_get("question")?, "Question"),
            ),
            "choice" => {
                if status != "answered" {
                    if open.is_none() {
                        open = Some(choices::pending_ids(&state.pool).await?);
                    }
                    let waiting = open.as_ref().is_some_and(|ids| ids.contains(&target));
                    if pending && !waiting {
                        continue;
                    }
                    pending = waiting;
                }
                let body = if pending {
                    "Choose a connected account."
                } else {
                    "Account choice answered."
                };
                ("choice", body.to_owned())
            }
            _ => {
                let body = match status {
                    "approved" => "Request approved.",
                    "denied" => "Request declined.",
                    _ => "Review the approval request.",
                };
                ("approval", body.to_owned())
            }
        };
        let mut entry = item(&row, kind, body, pending)?;
        if kind == "choice" {
            entry.cursor = Some(row.try_get::<i64, _>("anchor")?.to_string());
        }
        entry.target = Some(target);
        items.push(entry);
    }
    Ok(())
}

fn item(row: &PgRow, kind: &'static str, body: String, pending: bool) -> Result<Item, Fault> {
    let cursor: i64 = row.try_get("cursor")?;
    let chat: &str = row.try_get("title")?;
    // An unnamed chat may display its first message, even a typed action.
    let chat = if chat.starts_with('/') || (chat.starts_with('@') && chat.contains(" /")) {
        tree::NEW_CHAT
    } else {
        chat
    };
    let title = notifications::title(row.try_get("bot")?, Some(chat), None);
    // Removing markup and invisible characters can reassemble a secret.
    let title = if guard::check(&title).is_ok() {
        title
    } else {
        "Croffle".into()
    };
    let body = if guard::check(&body).is_ok() {
        body
    } else {
        "Open the chat to review.".into()
    };
    Ok(Item {
        id: format!("{kind}:{cursor}"),
        kind,
        title,
        body,
        at: row.try_get("created_at_ms")?,
        count: 1,
        read: false,
        pending,
        session: Some(row.try_get::<i64, _>("session")?.to_string()),
        cursor: Some(cursor.to_string()),
        room: None,
        target: None,
    })
}

pub(crate) async fn items(state: &AppState) -> Result<Vec<Item>, Fault> {
    let mut items = failures(state).await?;
    requests(state, &mut items).await?;
    replies(state, &mut items).await?;
    items.sort_unstable_by(|a, b| b.at.cmp(&a.at).then_with(|| a.id.cmp(&b.id)));
    Ok(items)
}
