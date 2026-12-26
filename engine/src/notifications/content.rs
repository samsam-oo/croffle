//! The same device-bound alert for live notices, Web Push and Apple push.
//! Resolve the cursor again at delivery: a question or approval may have
//! closed since the event, and a live client can supply any cursor, not just
//! a due one.

use serde::Serialize;
use sqlx::PgPool;

use crate::ai::tools::asking::schema::{self, Quick};
use crate::{Fault, guard};

pub(super) mod reply;
pub(super) mod text;

use super::policy::{self, Category};

/// An approval's action is only shown in the app, where it is decided.
const APPROVAL: &str = "Open the chat to review this request.";
const CHANNEL_APPROVAL: &str = "Open Croffle to review this request.";
const ACCOUNT_CHOICE: &str = "Open the chat to choose an account.";

#[derive(Serialize)]
pub(super) struct Alert {
    pub(super) kind: &'static str,
    /// `0` only for a channel approval; `inbox` for an open-only Inbox alert.
    pub(super) session_id: String,
    pub(super) binding: String,
    pub(super) title: String,
    pub(super) body: String,
    /// The reply answers a scheduled prompt or a check-back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) scheduled: bool,
    /// A pending approval, which is decided in the app alone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) approval: bool,
    /// Only for a question that `body` tells in full, with its card's title;
    /// any other is answered in the chat.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) question: Option<Question>,
}

/// Names the one card a quick answer is for. The answer itself goes through
/// `POST /api/asking`, which checks it against the card again.
#[derive(Serialize)]
pub(super) struct Question {
    pub(super) request_id: String,
    pub(super) mode: Quick,
}

/// SQL condition that AI turn `$turn` of session `s` still runs and nobody
/// asked it to stop.
macro_rules! runs {
    ($turn:literal) => {
        concat!(
            "(",
            $turn,
            " = s.ai_turn OR ",
            $turn,
            " = ANY (s.parallel_turns)) AND NOT s.cancel_requested AND s.lease_expires > now()"
        )
    };
}

/// The eligible event at `$1`. Skip display text for keyless Apple push
/// (`$2` false). As in `DUE`, match the start, trigger and any
/// gallery by turn, not by adjacency: group members can answer in parallel.
/// The first question is always visible (conditions can only refer to an
/// earlier one). The prompt only decides whether a quick answer is possible;
/// one over 8 KiB holds more than such a question and stays in the database.
/// Never return the card's answers, an approval's action, or anything that
/// tells which channel session it is of.
const SOURCE: &str = concat!(
    "\
    SELECT e.cursor, CASE WHEN s.channel_only THEN 0 ELSE s.id END AS session_id, \
           coalesce(o.bot_id, e.bot_id) AS bot_id, t.cursor AS turn, b.name AS bot, \
           CASE WHEN $2 AND NOT s.channel_only AND cardinality(s.members) > 0 \
               THEN s.title END AS room, \
           coalesce(c.kind IN ('scheduled', 'check_back', 'reminder'), false) AS scheduled, \
           e.kind, \
           CASE WHEN $2 AND q.request_id IS NOT NULL THEN \
               coalesce(q.prompt::json #>> '{questions,0,title}', q.title) END AS question, \
           CASE WHEN $2 THEN q.title END AS card, \
           CASE WHEN $2 THEN q.request_id END AS request_id, \
           CASE WHEN $2 AND octet_length(q.prompt) <= 8192 THEN q.prompt END AS prompt, \
           CASE WHEN $2 THEN i.text END AS caption \
    FROM croffle.events e \
    LEFT JOIN croffle.integration_choices o \
        ON e.kind = 'settings_changed' AND o.asked = e.cursor \
        AND o.selected IS NULL AND o.closed_at IS NULL \
    JOIN croffle.sessions s ON s.id = coalesce(o.session_id, e.session_id) \
    LEFT JOIN croffle.approvals a \
        ON e.kind = 'approval_requested' AND a.id = e.approval_id \
        AND a.session_id = e.session_id AND a.state = 'pending' \
    LEFT JOIN croffle.bots b ON $2 AND b.id = coalesce(o.bot_id, e.bot_id) \
    LEFT JOIN LATERAL ( \
        SELECT t.cursor, t.text FROM croffle.events t \
        WHERE t.session_id = e.session_id AND t.bot_id = e.bot_id \
            AND t.kind = 'ai_started' AND t.cursor < e.cursor \
        ORDER BY t.cursor DESC LIMIT 1 \
    ) t ON true \
    LEFT JOIN croffle.events c \
        ON c.cursor = CASE WHEN t.text ~ '^[0-9]{1,18}$' THEN t.text::bigint END \
    LEFT JOIN croffle.asking q \
        ON e.kind = 'ask_requested' AND q.request_id = e.text \
        AND q.session_id = e.session_id AND q.bot_id = e.bot_id AND q.turn = t.cursor \
        AND q.status = 'pending' AND q.expires_at > now() \
    LEFT JOIN LATERAL ( \
        SELECT i.text FROM croffle.events i \
        WHERE e.kind = 'assistant' AND e.text !~ '\\S' \
            AND i.session_id = e.session_id AND i.bot_id = e.bot_id \
            AND i.cursor > t.cursor AND i.cursor < e.cursor AND i.kind = 'assistant_images' \
        ORDER BY i.cursor DESC LIMIT 1 \
    ) i ON true \
    WHERE e.cursor = $1 AND CASE e.kind \
        WHEN 'approval_requested' THEN e.bot_id > 0 AND a.id IS NOT NULL \
            AND (a.ai_turn IS NULL OR ",
    runs!("a.ai_turn"),
    ") \
        WHEN 'settings_changed' THEN o.id IS NOT NULL AND NOT s.channel_only AND ",
    runs!("o.turn"),
    " \
        ELSE e.bot_id > 0 AND NOT s.channel_only \
            AND (c.kind IS NULL OR c.kind NOT IN ('assignment', 'channel', 'bot_message')) \
            AND (q.request_id IS NOT NULL OR e.kind = 'assistant' \
                AND (e.text ~ '\\S' OR i.text IS NOT NULL)) \
        END"
);

/// What an alert is about.
#[derive(Clone, Copy)]
enum Subject {
    Reply,
    Question,
    Approval,
    AccountChoice,
}

#[derive(sqlx::FromRow)]
pub(super) struct Source {
    cursor: i64,
    /// `0` for a channel's hidden session.
    session_id: i64,
    bot_id: i64,
    turn: Option<i64>,
    bot: Option<String>,
    room: Option<String>,
    scheduled: bool,
    /// Of the event.
    kind: String,
    question: Option<String>,
    card: Option<String>,
    request_id: Option<String>,
    prompt: Option<String>,
    caption: Option<String>,
}

pub(super) async fn source(
    pool: &PgPool,
    cursor: i64,
    with_text: bool,
    device: i64,
) -> Result<Option<Source>, Fault> {
    let Some(source) = sqlx::query_as::<_, Source>(SOURCE)
        .bind(cursor)
        .bind(with_text)
        .fetch_optional(pool)
        .await?
    else {
        return Ok(None);
    };
    let category = match source.subject() {
        Subject::Reply if source.scheduled => Category::Scheduled,
        Subject::Reply => Category::Replies,
        _ => Category::Important,
    };
    let chat = (source.session_id != 0).then(|| format!("chat:{}", source.session_id));
    Ok(policy::allows(pool, device, chat.as_deref(), category)
        .await?
        .then_some(source))
}

impl Source {
    fn subject(&self) -> Subject {
        match self.kind.as_str() {
            "ask_requested" => Subject::Question,
            "approval_requested" => Subject::Approval,
            "settings_changed" => Subject::AccountChoice,
            _ => Subject::Reply,
        }
    }

    pub(super) fn kind(&self) -> &'static str {
        match self.subject() {
            Subject::Reply => "reply_finished",
            Subject::Question | Subject::Approval | Subject::AccountChoice => "answer_needed",
        }
    }

    /// The body and kind of answer of a question that can be answered by
    /// someone who sees only that body.
    fn quick(&self) -> Option<(String, Quick)> {
        let body = text::question(self.card.as_deref()?, self.question.as_deref()?)?;
        guard::check(&body).ok()?;
        Some((body, schema::quick(self.prompt.as_deref()?)?))
    }

    pub(super) async fn alert(self, pool: &PgPool, binding: String) -> Result<Alert, Fault> {
        let subject = self.subject();
        let label = match subject {
            Subject::Reply => "Reply finished",
            Subject::Question | Subject::AccountChoice => "Answer needed",
            Subject::Approval => "Approval needed",
        };
        let scheduled = self.scheduled && matches!(subject, Subject::Reply);
        let title = text::title(
            self.bot.as_deref().unwrap_or_default(),
            self.room.as_deref(),
            match subject {
                Subject::Reply => scheduled.then_some("Scheduled"),
                _ => Some(label),
            },
        );
        let (body, mode) = match subject {
            Subject::Reply => (reply::body(pool, &self).await?, None),
            Subject::Question => match self.quick() {
                Some((body, mode)) => (body, Some(mode)),
                None => (
                    text::body(self.question.as_deref().unwrap_or_default(), label),
                    None,
                ),
            },
            Subject::Approval if self.session_id == 0 => (CHANNEL_APPROVAL.to_owned(), None),
            Subject::Approval => (APPROVAL.to_owned(), None),
            Subject::AccountChoice => (ACCOUNT_CHOICE.to_owned(), None),
        };
        // Stripping markup or hidden characters can join guarded fragments
        // into a credential. Keep the click target with safe, generic text,
        // which does not say what a quick answer would be for.
        let safe = guard::check(&title).is_ok() && guard::check(&body).is_ok();
        let (title, body, mode) = if safe {
            (title, body, mode)
        } else {
            ("Croffle".into(), label.into(), None)
        };
        Ok(Alert {
            kind: self.kind(),
            session_id: self.session_id.to_string(),
            binding,
            title,
            body,
            scheduled,
            approval: matches!(subject, Subject::Approval),
            question: self
                .request_id
                .zip(mode)
                .map(|(request_id, mode)| Question { request_id, mode }),
        })
    }
}
