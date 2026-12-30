//! Project only chat outcomes and cards, not the stream of work that made
//! them. Cursor IDs keep a read or a dismissal tied to one occurrence. A copy
//! (`origin`) is never an occurrence of its own.

use futures_util::TryStreamExt as _;
use sqlx::Row as _;
use sqlx::postgres::PgRow;

use super::{Item, Sender};
use crate::chat::tree;
use crate::http::AppState;
use crate::{Fault, guard, notifications};

/// Longest action offered for a decision in the Inbox. A longer one is
/// reviewed in its chat, never cut.
const MAX_ACTION_CHARS: i32 = 2000;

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
// age out, a turn can be stopped or lose its lease, and a question can
// expire. Probe the edge of each partial index and just the outstanding
// cards, not all the events in the window.
const STAMP: &str = concat!(
    "WITH live AS ( \
        SELECT q.session_id, q.turn FROM croffle.asking q \
        WHERE q.status = 'pending' AND q.expires_at > now() \
        UNION ALL SELECT a.session_id, a.ai_turn FROM croffle.approvals a \
        WHERE a.state = 'pending' AND a.ai_turn IS NOT NULL \
    ), active AS ( \
        SELECT count(*) AS cards FROM live l \
        JOIN croffle.sessions s ON s.id = l.session_id WHERE ",
    running!("l.turn"),
    " ), oldest AS ( \
        SELECT first.created_at_ms FROM (VALUES ('assistant'), ('reminder'), ('ai_failed'), \
            ('approval_requested'), ('ask_requested')) k(kind) \
        CROSS JOIN LATERAL ( \
            SELECT e.created_at_ms FROM croffle.events e WHERE e.kind = k.kind \
                AND e.kind IN ('assistant','reminder','ai_failed','approval_requested','ask_requested') \
                AND e.origin = 0 \
                AND (k.kind IN ('approval_requested','ask_requested') OR e.session_id <> ALL ( \
                    ARRAY (SELECT session_id FROM croffle.people_sessions))) \
                AND e.created_at_ms >= ",
    cutoff!(),
    " ORDER BY e.created_at_ms LIMIT 1 \
        ) first \
    ) SELECT int8send(cards) || \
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
// bots, notices between chats or the delegated work itself, nor a report on what that handed on.
// Never include a channel's reply.
macro_rules! personal {
    () => {
        " (t.text = '' OR (c.session_id = e.session_id \
            AND c.kind IN ('user', 'scheduled', 'check_back', 'report', 'job_done') \
            AND NOT (c.kind = 'report' AND croffle.nested_report(t.cursor)))) "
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
// Work between bots shows its failures where it is seen, in its chat or in the
// report on it, but nobody looks into a hidden chat: there every failure counts.
const FAILURES: &str = concat!(
    "SELECT f.cursor, f.created_at_ms, f.text AS reason, ok.cursor IS NULL AS pending, \
        s.id AS session, f.bot_id, b.name AS bot, ",
    tree::displayed_title!(),
    " AS title FROM croffle.sessions s \
    CROSS JOIN LATERAL ( \
        SELECT e.cursor, e.bot_id, e.created_at_ms, e.text, ",
    scheduled!(),
    " AS scheduled FROM croffle.events e ",
    turn!(),
    " WHERE e.session_id = s.id AND e.kind = 'ai_failed' AND e.origin = 0 AND (s.hidden OR ",
    personal!(),
    ") ORDER BY e.cursor DESC LIMIT 1 \
    ) f JOIN croffle.bots b ON b.id = f.bot_id \
    LEFT JOIN LATERAL ( \
        SELECT e.cursor FROM croffle.events e ",
    turn!(),
    " WHERE e.session_id = s.id AND e.bot_id = f.bot_id AND e.cursor > f.cursor \
        AND e.kind = 'assistant' AND (s.hidden OR ",
    personal!(),
    ") AND ",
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
// Cleanup keeps a read for as long as its reply is in the window. Whoever took
// messages back was in that chat: the replies left before count as seen, also
// when the one with the read went. Replies of hidden chats stay out; what a
// hidden chat needs of the user does not.
const REPLIES: &str = concat!(
    "WITH endings AS ( \
        SELECT e.cursor, e.bot_id, e.session_id, e.created_at_ms, t.cursor AS turn, \
            e.kind = 'reminder' OR ",
    scheduled!(),
    " AS scheduled FROM croffle.events e ",
    turn!(),
    " WHERE e.kind IN ('assistant', 'reminder') AND e.origin = 0 AND e.created_at_ms >= ",
    cutoff!(),
    " AND (e.kind = 'reminder' OR (",
    personal!(),
    " AND ",
    visible_reply!(),
    ")) \
    ), marked AS ( \
        SELECT n.*, greatest(max(n.cursor) FILTER (WHERE v.id IS NOT NULL) \
            OVER (PARTITION BY n.session_id, n.scheduled), s.rewound) AS seen \
        FROM endings n JOIN croffle.sessions s ON s.id = n.session_id \
        LEFT JOIN croffle.inbox_reads v \
            ON v.id = CASE WHEN n.scheduled THEN 'scheduled:' ELSE 'reply:' END || n.cursor \
    ), latest AS ( \
        SELECT DISTINCT ON (session_id, scheduled) *, count(*) OVER thread AS total, \
            count(*) FILTER (WHERE seen IS NULL OR cursor > seen) OVER thread AS unread \
        FROM marked WINDOW thread AS (PARTITION BY session_id, scheduled) \
        ORDER BY session_id, scheduled, cursor DESC \
    ) SELECT r.cursor, r.created_at_ms, r.scheduled, r.total, r.unread, r.bot_id, s.id AS session, \
        CASE WHEN p.cursor = r.cursor THEN b.name END AS bot, \
        CASE WHEN p.cursor = r.cursor THEN ",
    tree::displayed_title!(),
    " END AS title, p.kind, CASE WHEN p.kind IN ('ai_boundary', 'ai_steered', \
            'assistant_part', 'assistant', 'assistant_images', 'reminder') THEN p.text ELSE '' END AS fragment \
    FROM latest r JOIN croffle.sessions s ON s.id = r.session_id \
        AND NOT s.channel_only AND NOT s.hidden \
    JOIN croffle.bots b ON b.id = r.bot_id \
    JOIN croffle.events p ON p.session_id = r.session_id AND p.bot_id = r.bot_id \
        AND p.cursor > coalesce(r.turn, r.cursor - 1) AND p.cursor <= r.cursor \
        AND (p.cursor = r.cursor OR p.kind = 'assistant_part' OR ",
    notifications::splitting!("p"),
    ") ORDER BY r.cursor DESC, p.cursor"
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
        entry.unread = row.try_get("unread")?;
        entry.read = entry.unread == 0;
        items.push(entry);
    }
    Ok(())
}

// An approval can outlive the window when typed directly. Auto approvals
// have no request event. Expiration is not a user's denial. A hidden
// channel request can only be opened while it is still in Channel approvals,
// and brings neither its action nor its question. Questions end with their
// turn. Only a pending request of a visible chat brings its action: the
// event's text, as on its card.
const REQUESTS: &str = concat!(
    "WITH approvals AS ( \
        SELECT e.cursor, e.created_at_ms, e.session_id, e.bot_id, e.approval_id, e.text \
        FROM croffle.events e WHERE e.kind = 'approval_requested' AND e.origin = 0 \
        AND e.created_at_ms >= ",
    cutoff!(),
    " UNION ALL SELECT e.cursor, e.created_at_ms, e.session_id, e.bot_id, e.approval_id, e.text \
        FROM croffle.approvals a JOIN croffle.events e ON e.approval_id = a.id \
        WHERE a.state = 'pending' AND e.kind = 'approval_requested' AND e.origin = 0 \
        AND e.created_at_ms < ",
    cutoff!(),
    " ), cards AS ( \
        SELECT e.cursor, e.created_at_ms, e.session_id, e.bot_id, \
            'approval' AS kind, a.id::text AS target, a.state AS status, NULL::text AS question, \
            CASE WHEN a.state = 'pending' AND NOT s.channel_only AND char_length(e.text) <= $3 \
                THEN e.text END AS action \
        FROM approvals e JOIN croffle.approvals a ON a.id = e.approval_id AND a.session_id = e.session_id \
        JOIN croffle.sessions s ON s.id = a.session_id \
        WHERE (a.state = 'pending' AND (a.ai_turn IS NULL OR ",
    running!("a.ai_turn"),
    ")) OR (NOT s.channel_only AND a.state <> 'pending' AND NOT EXISTS ( \
            SELECT 1 FROM croffle.events d WHERE d.approval_id = a.id \
                AND d.kind = 'approval_denied' AND d.text = 'expired')) \
        UNION ALL SELECT e.cursor, e.created_at_ms, q.session_id, q.bot_id, \
            'question', q.request_id, q.status, \
            CASE WHEN NOT s.channel_only THEN \
                coalesce(q.prompt::json #>> '{questions,0,title}', q.title) END, NULL \
        FROM croffle.events e JOIN croffle.asking q ON q.request_id = e.text \
            AND q.session_id = e.session_id AND q.bot_id = e.bot_id \
        JOIN croffle.sessions s ON s.id = q.session_id \
        WHERE e.kind = 'ask_requested' AND e.origin = 0 AND e.created_at_ms >= ",
    cutoff!(),
    " AND ((q.status = 'answered' AND NOT s.channel_only) \
            OR (q.status = 'pending' AND q.expires_at > now() AND ",
    running!("q.turn"),
    ")) \
    ) SELECT r.*, b.name AS bot, CASE WHEN s.channel_only THEN 0 ELSE s.id END AS session, \
        CASE WHEN s.channel_only THEN 'Channel approvals' ELSE ",
    tree::displayed_title!(),
    " END AS title FROM cards r JOIN croffle.sessions s ON s.id = r.session_id \
        JOIN croffle.bots b ON b.id = r.bot_id"
);

async fn requests(state: &AppState, items: &mut Vec<Item>) -> Result<(), Fault> {
    let mut rows = sqlx::query(REQUESTS)
        .bind(tree::NEW_CHAT)
        .bind(tree::MAX_TITLE_CHARS as i32)
        .bind(MAX_ACTION_CHARS)
        .fetch(&state.pool);
    while let Some(row) = rows.try_next().await? {
        let status: &str = row.try_get("status")?;
        let (kind, body) = match row.try_get("kind")? {
            "question" => (
                "question",
                match row.try_get::<Option<&str>, _>("question")? {
                    Some(question) => notifications::body(question, "Question"),
                    None => "Answer the question.".to_owned(),
                },
            ),
            _ => {
                let body = match status {
                    "approved" => "Request approved.",
                    "denied" => "Request declined.",
                    _ => "Review the approval request.",
                };
                ("approval", body.to_owned())
            }
        };
        let mut entry = item(&row, kind, body, status == "pending")?;
        entry.target = Some(row.try_get("target")?);
        entry.action = row
            .try_get::<Option<String>, _>("action")?
            .filter(|action| guard::check(action).is_ok());
        items.push(entry);
    }
    Ok(())
}

fn item(row: &PgRow, kind: &'static str, body: String, pending: bool) -> Result<Item, Fault> {
    let cursor: i64 = row.try_get("cursor")?;
    let session: i64 = row.try_get("session")?;
    let bot: &str = row.try_get("bot")?;
    let chat: &str = row.try_get("title")?;
    // An unnamed chat may display its first message, even a typed action.
    let chat = if chat.starts_with('/') || (chat.starts_with('@') && chat.contains(" /")) {
        tree::NEW_CHAT
    } else {
        chat
    };
    let title = notifications::title(bot, Some(chat), None);
    // Removing markup and invisible characters can reassemble a secret. One
    // that only shows in the joined title withholds its parts too, and one
    // the title's limit cut off can still be whole in a part.
    let safe = guard::check(&title).is_ok();
    let part = |text| {
        Some(notifications::title(text, None, None))
            .filter(|part| safe && guard::check(part).is_ok())
    };
    // Session 0 stands for a hidden conversation, which stays unnamed.
    let (sender, chat) = if session == 0 {
        (None, None)
    } else {
        let sender = Sender {
            kind: "bot",
            id: Some(row.try_get::<i64, _>("bot_id")?.to_string()),
            name: part(bot).unwrap_or_else(|| "Croffle".into()),
        };
        (Some(sender), part(chat))
    };
    let title = if safe { title } else { "Croffle".into() };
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
        session: Some(session.to_string()),
        cursor: Some(cursor.to_string()),
        room: None,
        target: None,
        sender,
        chat,
        unread: 1,
        action: None,
    })
}

pub(crate) async fn items(state: &AppState) -> Result<Vec<Item>, Fault> {
    let mut items = failures(state).await?;
    requests(state, &mut items).await?;
    replies(state, &mut items).await?;
    items.sort_unstable_by(|a, b| b.at.cmp(&a.at).then_with(|| a.id.cmp(&b.id)));
    Ok(items)
}
