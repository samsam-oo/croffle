//! The same device-bound alert for live notices, Web Push and Apple push.
//! Resolve the cursor again at delivery: a question or approval may have
//! closed since the event, and a live client can supply any cursor, not just
//! a due one.

use std::borrow::Cow;

use crate::db::PgPool;
use serde::Serialize;

use crate::ai::tools::asking::schema::{self, Quick};
use crate::chat::tree;
use crate::http::AppState;
use crate::{Fault, guard};

pub(super) mod reply;
pub(super) mod text;

use super::language::Language;
use super::policy::{self, Category, Topic};
use super::{extras, rooms};

/// The title of a bot's main chat until someone renames it. The app shows
/// the bot's name alone for it (`web/src/features/labels.ts`).
const MAIN_CHAT: &str = "General";

#[derive(Serialize)]
pub(super) struct Alert {
    pub(super) kind: &'static str,
    /// `0` only for a channel's approval or question; `inbox` for an open-only Inbox alert.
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

/// The eligible event at `$3`, never a copy. Skip display text for keyless Apple push
/// (`$4` false); `$1` and `$2` are for the title a direct chat displays, as
/// in the Inbox. As in `DUE`, match the start, trigger and any
/// gallery by turn, not by adjacency: group members can answer in parallel.
/// The first question is always visible (conditions can only refer to an
/// earlier one). The prompt only decides whether a quick answer is possible;
/// one over 8 KiB holds more than such a question and stays in the database.
/// Never return the card's answers, an approval's action, or anything that
/// tells which channel session it is of, a question's words included. The
/// engine's own card names a friend, so it only says that an answer is needed.
const SOURCE: &str = concat!(
    "SELECT e.cursor, CASE WHEN s.channel_only THEN 0 ELSE s.id END AS session_id, \
           e.bot_id, t.cursor AS turn, b.name AS bot, \
           cardinality(s.members) = 0 AS direct, \
           cardinality(s.members) = 0 AND s.title = $1 AS derived_title, \
           CASE WHEN $4 AND NOT s.channel_only THEN \
               CASE WHEN cardinality(s.members) > 0 THEN s.title ELSE ",
    tree::displayed_title!(),
    " END END AS room, \
           coalesce(c.kind IN ('scheduled', 'check_back', 'reminder'), false) AS scheduled, \
           e.kind, e.created_at_ms, \
           CASE WHEN $4 AND q.turn IS NOT NULL AND NOT s.channel_only THEN \
               coalesce(q.prompt::json #>> '{questions,0,title}', q.title) END AS question, \
           CASE WHEN $4 AND q.turn IS NOT NULL THEN q.title END AS card, \
           CASE WHEN $4 AND q.turn IS NOT NULL THEN q.request_id END AS request_id, \
           CASE WHEN $4 AND octet_length(q.prompt) <= 8192 THEN q.prompt END AS prompt, \
           CASE WHEN $4 THEN i.text END AS caption \
    FROM croffle.events e \
    JOIN croffle.sessions s ON s.id = e.session_id \
    LEFT JOIN croffle.approvals a \
        ON e.kind = 'approval_requested' AND a.id = e.approval_id \
        AND a.session_id = e.session_id AND a.state = 'pending' \
    LEFT JOIN croffle.bots b ON $4 AND b.id = e.bot_id \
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
        AND q.session_id = e.session_id AND q.status = 'pending' \
        AND (q.room IS NOT NULL OR (q.bot_id = e.bot_id AND q.turn = t.cursor \
            AND (q.expires_at IS NULL OR q.expires_at > now()) \
            AND NOT (s.cancel_requested AND (q.turn IS NOT DISTINCT FROM s.ai_turn \
                OR q.turn = ANY(s.parallel_turns))))) \
    LEFT JOIN LATERAL ( \
        SELECT i.text FROM croffle.events i \
        WHERE e.kind = 'assistant' AND e.text !~ '\\S' \
            AND i.session_id = e.session_id AND i.bot_id = e.bot_id \
            AND i.cursor > t.cursor AND i.cursor < e.cursor AND i.kind = 'assistant_images' \
        ORDER BY i.cursor DESC LIMIT 1 \
    ) i ON true \
    WHERE e.cursor = $3 AND e.origin = 0 AND CASE e.kind \
        WHEN 'approval_requested' THEN e.bot_id > 0 AND a.id IS NOT NULL \
            AND (a.ai_turn IS NULL OR (a.ai_turn = s.ai_turn OR a.ai_turn = ANY (s.parallel_turns)) \
                AND NOT s.cancel_requested AND s.lease_expires > now()) \
        WHEN 'ask_requested' THEN q.request_id IS NOT NULL \
        WHEN 'assistant' THEN e.bot_id > 0 AND NOT s.channel_only \
            AND (NOT s.hidden OR c.kind = 'check_back') \
            AND (c.kind IS NULL OR c.kind NOT IN ('assignment', 'channel', 'bot_message', 'notice') \
                AND NOT (c.kind = 'report' AND croffle.nested_report(t.cursor))) \
            AND (e.text ~ '\\S' OR i.text IS NOT NULL) \
        ELSE false END"
);

/// What an alert of a chat with bots is about.
#[derive(Clone, Copy)]
enum Matter {
    Reply,
    Question,
    Approval,
}

#[derive(sqlx::FromRow)]
pub(super) struct Source {
    cursor: i64,
    /// `0` for a channel's hidden session.
    session_id: i64,
    bot_id: i64,
    turn: Option<i64>,
    bot: Option<String>,
    /// With one bot, not a group.
    direct: bool,
    /// Only a direct chat's first-message fallback is display text.
    derived_title: bool,
    /// The chat's title, never that of a channel's session.
    room: Option<String>,
    scheduled: bool,
    /// Of the event, as is the time.
    kind: String,
    created_at_ms: i64,
    question: Option<String>,
    card: Option<String>,
    request_id: Option<String>,
    prompt: Option<String>,
    caption: Option<String>,
}

/// An event that a device is alerted for.
pub(super) enum Subject {
    /// Of a chat with bots.
    Chat(Source),
    Post(rooms::Post),
}

/// The event at `cursor` while `device` wants an alert for it.
pub(super) async fn subject(
    state: &AppState,
    cursor: i64,
    with_text: bool,
    device: i64,
) -> Result<Option<Subject>, Fault> {
    if let Some(source) = source(&state.pool, cursor, with_text, device).await? {
        return Ok(Some(Subject::Chat(source)));
    }
    let post = rooms::source(&state.pool, &state.accounts, cursor, device).await?;
    Ok(post.map(Subject::Post))
}

impl Subject {
    pub(super) fn topic(&self) -> Topic {
        match self {
            Self::Chat(source) => source.topic(),
            Self::Post(post) => post.topic(),
        }
    }

    pub(super) fn kind(&self) -> &'static str {
        match self {
            Self::Chat(source) => source.kind(),
            Self::Post(_) => extras::KIND,
        }
    }

    pub(super) async fn alert(
        self,
        pool: &PgPool,
        binding: String,
        language: Language,
    ) -> Result<Alert, Fault> {
        match self {
            Self::Chat(source) => source.alert(pool, binding, language).await,
            Self::Post(post) => Ok(post.alert(binding, language)),
        }
    }
}

async fn source(
    pool: &PgPool,
    cursor: i64,
    with_text: bool,
    device: i64,
) -> Result<Option<Source>, Fault> {
    let Some(source) = sqlx::query_as::<_, Source>(SOURCE)
        .bind(tree::NEW_CHAT)
        .bind(tree::MAX_TITLE_CHARS as i32)
        .bind(cursor)
        .bind(with_text)
        .fetch_optional(pool)
        .await?
    else {
        return Ok(None);
    };
    Ok(policy::allows(pool, device, &source.topic())
        .await?
        .then_some(source))
}

impl Source {
    pub(super) fn topic(&self) -> Topic {
        Topic {
            chat: (self.session_id != 0).then(|| format!("chat:{}", self.session_id)),
            category: match self.matter() {
                Matter::Reply if self.scheduled => Category::Scheduled,
                Matter::Reply => Category::Replies,
                _ => Category::Important,
            },
            at_ms: self.created_at_ms,
        }
    }

    fn matter(&self) -> Matter {
        match self.kind.as_str() {
            "ask_requested" => Matter::Question,
            "approval_requested" => Matter::Approval,
            _ => Matter::Reply,
        }
    }

    pub(super) fn kind(&self) -> &'static str {
        match self.matter() {
            Matter::Reply => "reply_finished",
            Matter::Question | Matter::Approval => "answer_needed",
        }
    }

    /// The body and kind of answer of a question that can be answered by
    /// someone who sees only that body.
    fn quick(&self) -> Option<(String, Quick)> {
        let body = text::question(self.card.as_deref()?, self.question.as_deref()?)?;
        guard::check(&body).ok()?;
        Some((body, schema::quick(self.prompt.as_deref()?)?))
    }

    /// The chat's title as the app shows it before the bot: none for a
    /// direct chat without one of its own.
    fn chat(&self, unnamed: &'static str) -> Option<Cow<'_, str>> {
        let raw = self.room.as_deref()?;
        let title = if self.derived_title {
            tree::display_title(raw)
        } else {
            Cow::Borrowed(raw)
        };
        if self.direct {
            (text::named(&title).is_some() && title != MAIN_CHAT).then_some(title)
        } else if title == tree::NEW_CHAT {
            Some(Cow::Borrowed(unnamed))
        } else {
            Some(title)
        }
    }

    pub(super) async fn alert(
        self,
        pool: &PgPool,
        binding: String,
        language: Language,
    ) -> Result<Alert, Fault> {
        let texts = language.texts();
        let matter = self.matter();
        let label = match matter {
            Matter::Reply => texts.reply_finished,
            Matter::Question => texts.answer_needed,
            Matter::Approval => texts.approval_needed,
        };
        let scheduled = self.scheduled && matches!(matter, Matter::Reply);
        let title = text::title(
            self.bot.as_deref().unwrap_or_default(),
            self.chat(texts.new_chat).as_deref(),
            match matter {
                Matter::Reply => scheduled.then_some(texts.scheduled),
                _ => Some(label),
            },
        );
        let (body, mode) = match matter {
            Matter::Reply => (reply::body(pool, &self, language).await?, None),
            // Its words may tell of a conversation that the app does not show.
            Matter::Question if self.session_id == 0 => (texts.answer_in_app.to_owned(), None),
            Matter::Question => match self.quick() {
                Some((body, mode)) => (body, Some(mode)),
                None => (
                    text::body(self.question.as_deref().unwrap_or_default(), label),
                    None,
                ),
            },
            // The action is only shown in the app, where it is decided.
            Matter::Approval if self.session_id == 0 => (texts.review_in_app.to_owned(), None),
            Matter::Approval => (texts.review_in_chat.to_owned(), None),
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
            approval: matches!(matter, Matter::Approval),
            question: self
                .request_id
                .zip(mode)
                .map(|(request_id, mode)| Question { request_id, mode }),
        })
    }
}
