//! The directory knows the account's contacts. Room content and the
//! authority to review a private request come only from its own replica.

use serde::Deserialize;

use super::{Item, Sender};
use crate::Fault;
use crate::http::AppState;
use crate::notifications::{self, Language};
use crate::people;

#[derive(sqlx::FromRow)]
struct Viewer {
    id: String,
    username: String,
    due: bool,
    friends: String,
}

#[derive(Deserialize)]
struct Friend {
    request: String,
    at: i64,
    id: String,
    name: String,
    username: String,
}

async fn viewer(state: &AppState) -> Result<Viewer, Fault> {
    let viewer: Viewer = sqlx::query_as(
        "SELECT me.id, me.username, EXISTS (SELECT FROM croffle.local_members \
            WHERE user_id = me.id AND delivered < version) AS due, \
            COALESCE((SELECT json_agg(json_build_object( \
                'request', f.request_id, 'id', u.id, 'name', u.name, 'username', u.username, \
                'at', floor(extract(epoch FROM f.requested_at) * 1000)::bigint \
            ) ORDER BY f.request_id)::text FROM croffle.friends f \
            JOIN croffle.social_people u ON u.id = f.requested_by AND u.provisioned AND NOT u.suspended \
            WHERE NOT f.accepted AND f.requested_by <> me.id \
                AND me.id IN (f.left_id, f.right_id)), '[]') AS friends \
         FROM croffle.users me WHERE me.id = $1 AND me.provisioned AND NOT me.suspended",
    )
    .bind(state.accounts.id().await?)
    .fetch_optional(state.accounts.control())
    .await?
    .ok_or(Fault::Forbidden)?;
    // Posts, confirmations and revocations can precede the room worker's
    // next pass. Like the room view, never wait for the worker to catch up.
    if viewer.due {
        people::refresh(state).await?;
    }
    Ok(viewer)
}

/// The room version covers appends and closure, except for a direct bot's
/// owner: only opening or resolving a confirmed request may change their
/// validator, even during review. Direct questions are always targeted, so
/// inbox_append indexes neither messages nor mentions for that owner.
pub(super) async fn stamp(state: &AppState, in_log: bool) -> Result<Vec<u8>, Fault> {
    let viewer = viewer(state).await?;
    let rooms: String = sqlx::query_scalar(
        "SELECT json_build_array( \
            (SELECT json_agg((r.id, CASE WHEN NOT r.direct_owner THEN r.version END, \
                             CASE WHEN NOT r.direct_owner THEN r.local_policy END, p.confirmation) \
                             ORDER BY r.id, p.confirmation) \
             FROM croffle.people_rooms r LEFT JOIN croffle.people_requests p ON p.room = r.id \
                AND p.confirmation IS NOT NULL AND p.decision IS NULL \
             WHERE r.me = $1 AND r.status = 'active' AND r.version >= 100 \
                AND (NOT r.direct_owner OR p.confirmation IS NOT NULL)), \
            (SELECT min(received_at) FROM croffle.inbox_posts WHERE kind IN ('reply', 'group') \
                AND received_at >= now() - interval '168 hours') \
         )::text",
    )
    .bind(&viewer.id)
    .fetch_one(&state.pool)
    .await?;
    let mut bytes = viewer.friends.into_bytes();
    bytes.extend_from_slice(viewer.username.as_bytes());
    bytes.extend_from_slice(rooms.as_bytes());
    bytes.push(u8::from(in_log));
    Ok(bytes)
}

// Rank only lightweight pointers. Each actionable request keeps its own
// identity; a mention is not buried by a subsequent ordinary DM. Use the
// host's append order even when a poll delivered several posts together.
// A direct owner sees the confirmed bot's name, not a title that can
// identify other bots the requester chose, nor the requester's account ID.
// Cleanup keeps a read for as long as its post is a candidate.
// With `$3` rooms are read from the log and listed among the chats, with
// their unread posts, so an ordinary message is nothing for the Inbox.
// An offer is done once its card is answered, and is found where that shows.
// An edited post is told with its latest text. A deleted one has no pointer.
// A bot's reply that stands for none (`$4`) is no activity.
const POSTS: &str = "\
    WITH silent AS MATERIALIZED ( \
        SELECT i.room, m.msg->>'id' AS target \
        FROM (SELECT room, min(pos) AS pos FROM croffle.inbox_posts WHERE kind = 'reply' \
                AND received_at >= now() - interval '168 hours' GROUP BY room) i \
        JOIN croffle.people_rooms r ON r.id = i.room \
        CROSS JOIN LATERAL croffle.room_messages(r.timeline, r.past, r.past_count, i.pos) m \
        WHERE m.msg->>'kind' = 'reply' AND m.msg->>'text' = $4 \
    ), candidates AS ( \
        SELECT i.room, i.target, i.pos, i.received_at, s.id IS NOT NULL AS logged, \
            CASE WHEN $2 = ANY(i.mentions) THEN 'mention' ELSE i.kind END AS activity \
        FROM croffle.inbox_posts i \
        LEFT JOIN croffle.chat_sessions s ON $3 AND s.room = i.room \
        LEFT JOIN LATERAL (SELECT p.post->>'step' AS step FROM croffle.chat_events p \
            WHERE p.session_id = s.id AND p.room_seq > 0 AND p.room_seq > i.pos AND p.of_seq = 0 \
            ORDER BY p.room_seq LIMIT 1) e ON true \
        WHERE (i.kind = 'request' OR (i.kind = 'offer' AND NOT EXISTS ( \
                SELECT 1 FROM croffle.asking q WHERE q.room = i.room AND q.offer = i.target \
                    AND q.status <> 'pending')) OR (i.received_at >= now() - interval '168 hours' \
            AND ($2 = ANY(i.mentions) \
                OR (i.kind = 'reply' AND e.step IS DISTINCT FROM 'message')))) \
          AND (i.room, i.target) NOT IN (SELECT room, target FROM silent) \
    ), marked AS ( \
        SELECT c.*, max(c.pos) FILTER (WHERE v.id IS NOT NULL) OVER (PARTITION BY c.room, c.activity, \
            CASE WHEN c.activity IN ('request', 'offer') THEN c.target END) AS seen \
        FROM candidates c LEFT JOIN croffle.inbox_reads v \
            ON v.id = 'room:' || c.room || ':' || c.target \
    ), ranked AS ( \
        SELECT *, count(*) OVER thread AS total, \
            count(*) FILTER (WHERE seen IS NULL OR pos > seen) OVER thread AS unread, \
            row_number() OVER (thread ORDER BY pos DESC) AS rank \
        FROM marked WINDOW thread AS (PARTITION BY room, activity, \
            CASE WHEN activity IN ('request', 'offer') THEN target END) \
    ), latest AS MATERIALIZED ( \
        SELECT a.*, r.timeline->>'title' AS title, r.timeline->'members' AS members, \
               CASE WHEN a.pos < r.past_count THEN r.past->a.pos \
                    ELSE r.timeline->'messages'->(a.pos - r.past_count) END AS post, r.bot_id, r.direct_owner, \
               CASE WHEN a.activity IN ('reply', 'mention') THEN ( \
                   SELECT c.msg->>'text' FROM croffle.room_messages( \
                       r.timeline, r.past, r.past_count, a.pos + 1) c \
                   WHERE c.msg->>'kind' = 'edit' AND c.msg->>'of' = a.target \
                   ORDER BY c.n DESC LIMIT 1) END AS edited \
        FROM ranked a JOIN croffle.people_rooms r ON r.id = a.room \
        WHERE a.rank = 1 AND r.me = $1 AND r.status = 'active' \
          AND (NOT r.direct_owner OR a.activity = 'request') \
    ) \
    SELECT a.room, a.target, a.activity, a.total, a.unread, a.logged, \
           q.session_id AS session, q.request_id AS request, (SELECT max(e.cursor) \
               FROM croffle.events e WHERE e.session_id = q.session_id \
                   AND e.kind = 'ask_requested' AND e.text = q.request_id) AS cursor, \
           CASE WHEN a.direct_owner THEN ( \
               SELECT coalesce(o->>'bot', b->>'name') FROM jsonb_array_elements(a.members) o \
               LEFT JOIN LATERAL jsonb_array_elements(o->'bots') b ON b->'id' = p.question->'target_bot' \
               WHERE o->>'id' = $1 \
           ) ELSE a.title END AS title, \
           floor(extract(epoch FROM a.received_at) * 1000)::bigint AS at, \
           CASE WHEN a.post->>'via_bot' = 'true' THEN \
               CASE WHEN a.post ? 'author_bot' THEN ( \
                   SELECT b->>'name' FROM ( \
                       SELECT jsonb_array_elements(m->'bots') AS b UNION ALL \
                       SELECT jsonb_path_query(m, '$.earlier[*].bots[*]')) known \
                   WHERE b->'id' = a.post->'author_bot' LIMIT 1 \
               ) ELSE m->>'bot' END \
           ELSE m->>'name' END AS sender, \
           a.post->>'via_bot' IS NOT DISTINCT FROM 'true' AS bot, \
           CASE WHEN NOT a.direct_owner THEN a.post->>'author' END AS author, \
           CASE WHEN a.activity IN ('reply', 'mention') THEN coalesce(a.edited, a.post->>'text') \
                ELSE '' END AS body \
    FROM latest a JOIN LATERAL jsonb_array_elements(a.members) m ON m->>'id' = a.post->>'author' \
    LEFT JOIN croffle.people_requests p ON a.activity = 'request' AND p.room = a.room \
        AND p.confirmation = a.target AND p.decision IS NULL \
    LEFT JOIN croffle.asking q ON a.activity = 'offer' AND q.room = a.room \
        AND q.offer = a.target AND EXISTS ( \
            SELECT 1 FROM croffle.sessions c WHERE c.id = q.session_id) \
    WHERE a.activity <> 'request' OR (a.bot_id IS NOT NULL AND p.question->>'target' = $1 \
           AND a.post->>'kind' = 'confirm' AND a.post->>'via_bot' = 'false' \
           AND p.response->>'author' = $1 AND p.response->>'id' = a.post->>'reply_to' \
           AND p.question->>'author' = a.post->>'author' \
           AND p.response->>'author_bot' IS NOT DISTINCT FROM p.question->>'target_bot' \
    )";

#[derive(sqlx::FromRow)]
struct Post {
    room: String,
    target: String,
    activity: String,
    title: String,
    total: i64,
    unread: i64,
    logged: bool,
    /// Of the card for an offer in a chat of its own.
    session: Option<i64>,
    request: Option<String>,
    cursor: Option<i64>,
    at: i64,
    sender: String,
    bot: bool,
    author: Option<String>,
    body: String,
}

pub(super) async fn items(
    state: &AppState,
    language: Language,
    in_log: bool,
) -> Result<Vec<Item>, Fault> {
    let texts = language.texts();
    let viewer = viewer(state).await?;
    let friends: Vec<Friend> =
        serde_json::from_str(&viewer.friends).map_err(|_| Fault::Unavailable)?;
    let posts: Vec<Post> = sqlx::query_as(POSTS)
        .bind(viewer.id)
        .bind(viewer.username)
        .bind(in_log)
        .bind(people::NO_REPLY)
        .fetch_all(&state.pool)
        .await?;
    let mut items = Vec::with_capacity(friends.len() + posts.len());
    for friend in friends {
        let name = notifications::title(&friend.name, None, None);
        items.push(Item {
            id: format!("friend:{}", friend.request),
            kind: "friend",
            title: name.clone(),
            body: (texts.friend_request)(&format!(
                "{}{}",
                crate::accounts::social::handle_prefix(&friend.username),
                friend.username
            )),
            at: friend.at,
            count: 1,
            read: false,
            pending: true,
            session: None,
            cursor: None,
            room: None,
            target: Some(friend.id.clone()),
            sender: Some(Sender {
                kind: "person",
                id: Some(friend.id),
                name,
            }),
            chat: None,
            unread: 1,
            action: None,
            logged: false,
        });
    }
    for post in posts {
        let (kind, body) = match post.activity.as_str() {
            "request" => ("request", texts.bot_request.into()),
            "offer" => ("offer", texts.bot_offer.into()),
            "mention" => ("mention", notifications::body(&post.body, texts.mentioned)),
            "reply" => ("reply", notifications::body(&post.body, texts.message_sent)),
            _ => return Err(Fault::Unavailable),
        };
        let id = format!("room:{}:{}", post.room, post.target);
        let elsewhere = post.session.is_some();
        // A question like any other in the chat that has its card.
        let (kind, room, target) = match post.request {
            Some(request) if elsewhere => ("question", None, request),
            _ => (kind, Some(post.room), post.target),
        };
        items.push(Item {
            id,
            kind,
            title: notifications::title(&post.sender, Some(&post.title), None),
            body,
            at: post.at,
            count: post.total,
            read: false,
            pending: matches!(kind, "request" | "offer" | "question"),
            session: post.session.map(|session| session.to_string()),
            cursor: post.cursor.map(|cursor| cursor.to_string()),
            room,
            target: Some(target),
            // The author of a bot's post is the bot's owner.
            sender: Some(Sender {
                kind: if post.bot { "bot" } else { "person" },
                id: post.author.filter(|_| !post.bot),
                name: notifications::title(&post.sender, None, None),
            }),
            chat: Some(notifications::title(&post.title, None, None)),
            unread: post.unread,
            action: None,
            // Whether the owner still has to decide is known here alone. The
            // card has an event of its own.
            logged: elsewhere || (post.logged && kind != "request"),
        });
    }
    items.sort_unstable_by(|a, b| b.at.cmp(&a.at).then_with(|| a.id.cmp(&b.id)));
    Ok(items)
}
