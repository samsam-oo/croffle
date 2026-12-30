//! When a managed connection answers a channel message by itself, and where
//! the answer goes. Fixed rules only; no AI takes part.
//!
//! Access comes first ([`refusal`]): a message counts only from an allowed
//! user or Discord role in an allowed room, or as a direct message of an
//! allowed user when the connection's own rules turn on `dm`. An override of
//! a room replaces the triggers there, never access, and never applies to
//! direct messages. Webhook deliveries have no rules.
//!
//! Outside threads any one trigger is enough: a mention, a reply to the bot,
//! a keyword, or `all`. In threads, `threads` decides which count: `never`
//! none; `mention` only a mention, every time; `after_mention` a mention and
//! then what follows it, and a reply to the bot, which starts nothing;
//! `after_reply` also a keyword, and then what follows any answer; `all`
//! everything.
//!
//! What other bots and the platform's webhooks post counts only in rooms,
//! under the same access, and only where `read_bots` or `read_webhooks` is
//! on. It is background: nothing in it is a trigger but, with `answer_bots`,
//! a mention that is not itself a reply to this bot, and never one by
//! another connected bot, so that no two bots keep answering each other. Its
//! answer may do what one to a person may ([`super::conversation`]). It
//! neither takes nor extends a hold. An edit only corrects what is known of
//! its message and is never answered.
//!
//! After an answer the bot may hold the conversation of that thread or room
//! (`croffle.channel_follows`) and go on without a mention, for
//! `thread_follow` or `channel_follow` seconds after its last answer. The
//! connected bot mentioned last holds it: from then on the others need a
//! mention or a reply to them there. A connection that is turned off, that
//! gets another owner ([`registry`]), or whose sponsor is no longer paired
//! loses what it holds.

use std::borrow::Cow;
use std::collections::BTreeSet;

use crate::db::PgPool;
use regex::{RegexSet, RegexSetBuilder};
use serde::{Deserialize, Serialize};

use super::registry::{self, Connection};
use crate::Fault;

const MAX_KEYWORDS: usize = 32;
const MAX_KEYWORD_BYTES: usize = 200;
/// Largest compiled size of all patterns of one rule set, in bytes.
const MAX_PATTERN_BYTES: usize = 1024 * 1024;
const MAX_CONTEXT: u32 = 40;
/// Longest follow or retention: 30 days.
const MAX_SECONDS: u32 = 30 * 24 * 60 * 60;

const IGNORE: &str = "ignore";
const STORE: &str = "store";
const RESPOND: &str = "respond";

/// The rules of a connection or of one of its rooms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Rules {
    /// Record what has a trigger, whatever `retention`, but never answer.
    pub(crate) receive_only: bool,
    pub(crate) dm: bool,
    pub(crate) mention: bool,
    pub(crate) replied: bool,
    /// Every message outside threads.
    pub(crate) all: bool,
    pub(crate) keywords: Vec<String>,
    /// `contains`, `starts`, `exact`, or `regex`.
    pub(crate) match_mode: String,
    pub(crate) case_sensitive: bool,
    /// `same`, `thread`, or `channel`.
    pub(crate) reply: String,
    /// `mention`, `after_mention`, `after_reply`, `all`, or `never`.
    pub(crate) threads: String,
    /// Seconds after the last answer; 0 does not follow.
    pub(crate) channel_follow: u32,
    /// Seconds after the last answer; 0 has no limit.
    pub(crate) thread_follow: u32,
    /// Follow only who started the conversation.
    pub(crate) initiator_only: bool,
    /// Leave messages that mention only someone else alone.
    pub(crate) ignore_others: bool,
    /// Slack: show thread replies in the channel too.
    pub(crate) broadcast: bool,
    /// Show in the conversation that an answer is being written. Webhooks
    /// have no place for it and ignore this.
    pub(crate) typing: bool,
    /// Reactions to the message while and after it is answered, or empty.
    pub(crate) processing: String,
    pub(crate) completed: String,
    pub(crate) failed: String,
    /// Earlier messages given to the AI.
    pub(crate) context: u32,
    /// Seconds messages without a trigger are kept; 0 discards them.
    pub(crate) retention: u32,
    /// Take the posts of other bots as background.
    pub(crate) read_bots: bool,
    /// The same for posts through a webhook of the platform.
    pub(crate) read_webhooks: bool,
    /// Take the edits of messages, to correct what is quoted of them.
    pub(crate) read_edits: bool,
    /// Take what arrives while an answer is being written into account.
    pub(crate) live_updates: bool,
    /// Answer a bot or webhook that is read and mentions this bot.
    pub(crate) answer_bots: bool,
    /// Let the AI read older messages of the conversation it answers in from
    /// the platform, also ones from before the connection.
    /// Without `context` it reads none. Discord and Slack only; another
    /// owner turns it off. What a bot reads on its own is up to
    /// [`Grant::history`](registry::Grant::history).
    pub(crate) platform_history: bool,
    /// Allow approved app tools in this connection's conversations. Discord
    /// and Slack only; these tools still obey their own approval and scope.
    pub(crate) app_tools: bool,
    /// Let the AI read the owner's MEMORY notes for an automatic answer to
    /// a sender of `memory_scope`. The answer may disclose them to everyone
    /// in the conversation. Discord and Slack only.
    pub(crate) memory: bool,
    /// The same for the USER notes, which all bots share.
    pub(crate) user_profile: bool,
    /// Whose answers may use those notes: `selected`, `memory_users`; `all`,
    /// whoever is allowed; or `listed`, whom
    /// [`Config::users`](registry::Config::users) names, as before there was
    /// a choice. A role alone never counts for `listed`.
    pub(crate) memory_scope: String,
    /// User IDs for `selected`.
    pub(crate) memory_users: Vec<String>,
    /// Also outside direct messages. `listed` always does and ignores this.
    pub(crate) memory_in_rooms: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            receive_only: true,
            dm: false,
            mention: true,
            replied: false,
            all: false,
            keywords: Vec::new(),
            match_mode: "contains".to_owned(),
            case_sensitive: false,
            reply: "same".to_owned(),
            threads: "mention".to_owned(),
            channel_follow: 0,
            thread_follow: 1800,
            initiator_only: false,
            ignore_others: true,
            broadcast: false,
            typing: true,
            processing: String::new(),
            completed: String::new(),
            failed: String::new(),
            context: 10,
            retention: 0,
            read_bots: false,
            read_webhooks: false,
            read_edits: false,
            live_updates: false,
            answer_bots: false,
            platform_history: false,
            app_tools: false,
            memory: false,
            user_profile: false,
            memory_scope: "listed".to_owned(),
            memory_users: Vec::new(),
            memory_in_rooms: false,
        }
    }
}

impl Rules {
    /// `Invalid` for unknown choices, values out of bounds, settings the
    /// provider lacks, and settings that contradict each other. The IDs in
    /// `memory_users` are the registry's to check, like all others.
    pub(crate) fn validate(&self, provider: &str) -> Result<(), Fault> {
        let mut seen = BTreeSet::new();
        let marks = [&self.processing, &self.completed, &self.failed];
        let chat_only = [
            self.read_bots,
            self.read_webhooks,
            self.read_edits,
            self.live_updates,
            self.answer_bots,
            self.platform_history,
            self.app_tools,
            self.memory,
            self.user_profile,
        ];
        let valid = matches!(
            self.match_mode.as_str(),
            "contains" | "starts" | "exact" | "regex"
        ) && matches!(self.reply.as_str(), "same" | "thread" | "channel")
            && matches!(
                self.threads.as_str(),
                "mention" | "after_mention" | "after_reply" | "all" | "never"
            )
            && matches!(self.memory_scope.as_str(), "selected" | "all" | "listed")
            && self.context <= MAX_CONTEXT
            && [self.channel_follow, self.thread_follow, self.retention]
                .iter()
                .all(|seconds| *seconds <= MAX_SECONDS)
            && self.keywords.len() <= MAX_KEYWORDS
            && self.keywords.iter().all(|keyword| {
                (1..=MAX_KEYWORD_BYTES).contains(&keyword.len())
                    && keyword.trim() == keyword
                    && !keyword.chars().any(char::is_control)
                    && seen.insert(self.fold(keyword))
            })
            && !(self.broadcast && (provider != "slack" || self.reply == "channel"))
            && !(self.initiator_only && self.threads == "all")
            && (matches!(provider, "discord" | "slack") || !chat_only.contains(&true))
            && marks.iter().enumerate().all(|(at, mark)| {
                mark.is_empty() || (emoji(provider, mark) && !marks[..at].contains(mark))
            });
        // A pattern that matches nothing at all matches every message.
        if !valid || (self.match_mode == "regex" && self.patterns()?.is_match("")) {
            return Err(Fault::Invalid);
        }
        Ok(())
    }

    fn patterns(&self) -> Result<RegexSet, Fault> {
        RegexSetBuilder::new(&self.keywords)
            .case_insensitive(!self.case_sensitive)
            .size_limit(MAX_PATTERN_BYTES)
            .build()
            .map_err(|_| Fault::Invalid)
    }

    /// `text` as keywords compare it.
    fn fold<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if self.case_sensitive || self.match_mode == "regex" {
            Cow::Borrowed(text)
        } else {
            Cow::Owned(text.to_lowercase())
        }
    }

    fn keyword(&self, text: &str) -> Result<bool, Fault> {
        if self.keywords.is_empty() {
            return Ok(false);
        }
        let text = text.trim();
        if self.match_mode == "regex" {
            return Ok(self.patterns()?.is_match(text));
        }
        let text = self.fold(text);
        Ok(self.keywords.iter().any(|keyword| {
            let keyword = self.fold(keyword);
            match self.match_mode.as_str() {
                "starts" => text.starts_with(&*keyword),
                "exact" => text == keyword,
                _ => text.contains(&*keyword),
            }
        }))
    }

    /// Seconds the bot holds `thread`, or the room when empty, after an
    /// answer: 0 for not at all, `None` without a limit.
    fn window(&self, thread: &str) -> Option<u32> {
        if thread.is_empty() {
            Some(self.channel_follow)
        } else if matches!(self.threads.as_str(), "mention" | "never") {
            Some(0)
        } else {
            Some(self.thread_follow).filter(|seconds| *seconds > 0)
        }
    }
}

/// A Slack emoji name, or a Unicode or custom (`name:id`) Discord emoji.
fn emoji(provider: &str, value: &str) -> bool {
    match (provider, value.split_once(':')) {
        ("slack", _) => {
            value.len() <= 100
                && !value.starts_with(':')
                && !value.ends_with(':')
                && value.bytes().all(|b| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || matches!(b, b'_' | b'+' | b'-' | b'\'' | b':')
                })
        }
        ("discord", Some((name, id))) => {
            (2..=32).contains(&name.len())
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && (1..=20).contains(&id.len())
                && id.bytes().all(|b| b.is_ascii_digit())
        }
        ("discord", None) => {
            value.len() <= 64
                && !value.is_ascii()
                && value.chars().all(|c| {
                    if c.is_ascii() {
                        c.is_ascii_digit() || matches!(c, '#' | '*')
                    } else {
                        !c.is_control() && !c.is_whitespace()
                    }
                })
        }
        _ => false,
    }
}

/// A message as the platform reported it, or a delivery to an incoming
/// webhook connection (room `hook`, sender `webhook`).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Incoming {
    pub(crate) id: String,
    /// Always the parent channel of a thread.
    pub(crate) room: String,
    /// Slack's `thread_ts`, or the channel ID of the Discord thread.
    pub(crate) thread: Option<String>,
    pub(crate) sender: String,
    /// What the sender goes by on the platform, if it was told with the
    /// message. Anyone can choose any name: it is untrusted text and decides
    /// nothing about access.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sender_name: Option<String>,
    /// The Slack workspace of a person who is the sender, if known. It only
    /// addresses what is shown to them and says nothing about access.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) team: Option<String>,
    pub(crate) roles: Vec<String>,
    pub(crate) text: String,
    /// Original provider body length when safe file metadata was appended to
    /// `text`; keyword triggers must ignore that appended portion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) trigger_bytes: Option<usize>,
    pub(crate) dm: bool,
    /// Mentions this connection's bot.
    pub(crate) mentioned: bool,
    /// Replies to a message of this connection's bot.
    pub(crate) replied: bool,
    /// Mentions someone other than this connection's bot.
    pub(crate) other_mention: bool,
    /// Posted by a bot or app of the platform. For one that has a user ID,
    /// `sender` is that ID, by which connected bots are recognized.
    pub(crate) bot: bool,
    /// Posted through a webhook of the platform, whatever `bot` says.
    pub(crate) webhook: bool,
    /// The new text of the message `id`, not a new message.
    pub(crate) edited: bool,
}

impl Incoming {
    /// The provider-authored prefix used for keyword matching.
    pub(crate) fn trigger_text(&self) -> &str {
        self.trigger_bytes.map_or(self.text.as_str(), |bytes| {
            self.text.get(..bytes).unwrap_or("")
        })
    }

    /// Whether no person wrote it.
    pub(crate) fn automated(&self) -> bool {
        self.bot || self.webhook
    }
}

/// What happens to a message.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Decision {
    /// `respond`; `store`, to record it without an answer: for good when the
    /// reason is `receive_only`, only in place of the known text of the same
    /// message when it is `edited`, else for the rules' `retention`; or
    /// `ignore`.
    pub(crate) action: String,
    /// The trigger (`hook`, `dm`, `mention`, `reply`, `keyword`, `all`,
    /// `follow`), or why there is no answer: a [`refusal`], `receive_only`,
    /// `edited`, `threads_off`, `bot`, `other_mention`, `other_bot`,
    /// `unmatched`.
    pub(crate) reason: String,
    /// The thread to answer in, `None` for the room itself. The message's
    /// own ID when the answer opens a thread on it.
    pub(crate) thread: Option<String>,
}

/// Why `m` may not reach `c` at all, whatever the triggers: `disabled`,
/// `invalid`, `self`, `unauthorized`, or, of a kind that the rules there do
/// not take, `webhooks_off`, `bots_off`, or `edits_off`.
pub(crate) fn refusal(c: &Connection, m: &Incoming) -> Option<&'static str> {
    let config = &c.config;
    if !config.enabled {
        return Some("disabled");
    }
    if [&m.id, &m.room, &m.sender].iter().any(|id| id.is_empty()) || m.thread.as_deref() == Some("")
    {
        return Some("invalid");
    }
    if m.sender == c.identity {
        return Some("self");
    }
    let allowed = match config.provider.as_str() {
        "incoming" => m.room == "hook" && m.sender == "webhook" && !m.dm,
        "discord" | "slack" => {
            let place = if m.dm {
                config.rules.dm && !m.automated()
            } else {
                config.allows_room(&m.room)
            };
            place && config.allows_user(&m.sender, &m.roles, m.dm)
        }
        _ => false,
    };
    if !allowed {
        return Some("unauthorized");
    }
    let rules = rules(c, m);
    if m.webhook && !rules.read_webhooks {
        Some("webhooks_off")
    } else if m.bot && !m.webhook && !rules.read_bots {
        Some("bots_off")
    } else if m.edited && !rules.read_edits {
        Some("edits_off")
    } else {
        None
    }
}

/// Whether `m`, which [`decide`] finds `unmatched`, may still become a
/// follow-up: once an earlier message of the room that is waiting or being
/// answered has its answer in the place of `m`, or in a thread it opens
/// there. Until then such a message has to wait for its turn; any other can
/// be stored at once. For messages that [`refusal`] lets through.
pub(crate) fn may_follow(c: &Connection, m: &Incoming) -> bool {
    let rules = rules(c, m);
    c.config.provider != "incoming"
        && !(m.dm || m.edited || m.automated() || rules.receive_only)
        && !past(m, rules)
        && rules.window(place(m.thread.as_ref())) != Some(0)
}

/// Decides about `m`. Unless this is a `preview`, a mention that will be
/// answered also ends the hold of another connection there, at once and
/// not only after the answer; deciding again changes nothing more.
pub(crate) async fn decide(
    pool: &PgPool,
    c: &Connection,
    m: &Incoming,
    preview: bool,
) -> Result<Decision, Fault> {
    let decision = |action: &str, reason: &str, thread: Option<&String>| Decision {
        action: action.to_owned(),
        reason: reason.to_owned(),
        thread: thread.cloned(),
    };
    if let Some(reason) = refusal(c, m) {
        return Ok(decision(IGNORE, reason, None));
    }
    if c.config.provider == "incoming" {
        return Ok(decision(RESPOND, "hook", None));
    }
    let rules = rules(c, m);
    let thread = m.thread.as_ref();
    if m.edited {
        return Ok(decision(STORE, "edited", thread));
    }
    let trigger = if m.dm {
        Ok("dm")
    } else {
        trigger(pool, c, m, rules).await?
    };
    match trigger {
        Ok(_) if rules.receive_only => Ok(decision(STORE, "receive_only", thread)),
        Ok(reason) => {
            if m.mentioned && !m.dm && !m.automated() && !preview {
                hold(pool, c, m, rules, place(thread), false).await?;
            }
            let thread = match rules.reply.as_str() {
                "thread" if !m.dm => thread.or(Some(&m.id)),
                "channel" if !m.dm => None,
                _ => thread,
            };
            Ok(decision(RESPOND, reason, thread))
        }
        Err(reason) if rules.retention > 0 => Ok(decision(STORE, reason, thread)),
        Err(reason) => Ok(decision(IGNORE, reason, None)),
    }
}

/// Records that `m` was answered as `d` decided, so that `c` may hold the
/// conversation where the message was written and where the answer went.
/// Call only after the automatic answer was sent; a message sent on a bot's
/// request holds nothing, nor does an answer to a bot or webhook.
pub(crate) async fn participated(
    pool: &PgPool,
    c: &Connection,
    m: &Incoming,
    d: &Decision,
) -> Result<(), Fault> {
    if d.action != RESPOND || m.dm || m.automated() || c.config.provider == "incoming" {
        return Ok(());
    }
    let rules = rules(c, m);
    let (from, to) = (place(m.thread.as_ref()), place(d.thread.as_ref()));
    for thread in [Some(from), (to != from).then_some(to)]
        .into_iter()
        .flatten()
    {
        if rules.window(thread) != Some(0) {
            hold(pool, c, m, rules, thread, true).await?;
        }
    }
    Ok(())
}

/// The rules for `m`; those of a room never reach a direct message.
pub(super) fn rules<'a>(c: &'a Connection, m: &Incoming) -> &'a Rules {
    if m.dm {
        &c.config.rules
    } else {
        c.config.rules_for(&m.room)
    }
}

/// `thread` as `croffle.channel_follows` names it.
fn place(thread: Option<&String>) -> &str {
    thread.map_or("", String::as_str)
}

/// Whether `m` is meant for someone else and `rules` leave it alone.
fn past(m: &Incoming, rules: &Rules) -> bool {
    m.other_mention && !m.mentioned && rules.ignore_others
}

/// Whether the platform bot that sent `m` belongs to a connection, whatever
/// its state.
async fn connected(pool: &PgPool, c: &Connection, m: &Incoming) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.channel_connections \
                        WHERE provider = $1 AND identity = $2)",
    )
    .bind(&c.config.provider)
    .bind(&m.sender)
    .fetch_one(pool)
    .await?)
}

/// The trigger of a message in an allowed room, or why there is none.
async fn trigger(
    pool: &PgPool,
    c: &Connection,
    m: &Incoming,
    rules: &Rules,
) -> Result<Result<&'static str, &'static str>, Fault> {
    if m.thread.is_some() && rules.threads == "never" {
        return Ok(Err("threads_off"));
    }
    if m.automated() {
        let asked = rules.answer_bots && rules.mention && m.mentioned && !m.replied;
        return Ok(if asked && !connected(pool, c, m).await? {
            Ok("mention")
        } else {
            Err("bot")
        });
    }
    if m.mentioned && rules.mention {
        return Ok(Ok("mention"));
    }
    if past(m, rules) {
        return Ok(Err("other_mention"));
    }
    // Whether replies and keywords count here, and whether everything does.
    let (replies, keywords, every) = match (&m.thread, rules.threads.as_str()) {
        (None, _) => (true, true, rules.all),
        (Some(_), "all") => (true, true, true),
        (Some(_), "after_reply") => (true, true, false),
        (Some(_), threads) => (threads == "after_mention", false, false),
    };
    if replies && m.replied && rules.replied {
        return Ok(Ok("reply"));
    }
    let ambient = if keywords && rules.keyword(m.trigger_text())? {
        Some("keyword")
    } else {
        every.then_some("all")
    };
    let thread = place(m.thread.as_ref());
    let window = rules.window(thread);
    if ambient.is_none() && window == Some(0) {
        return Ok(Err("unmatched"));
    }
    // The window counts here as well as in `expires_at`, so shorter rules
    // apply to what was answered before.
    let holder: Option<(bool, bool, String, bool)> = sqlx::query_as(
        "SELECT connection_id = $4, mentioned, initiator, \
             answered_at IS NOT NULL AND ($5::float8 IS NULL \
                 OR answered_at > now() - $5::float8 * interval '1 second') \
         FROM croffle.channel_follows \
         WHERE provider = $1 AND room = $2 AND thread = $3 \
           AND (expires_at IS NULL OR expires_at > now())",
    )
    .bind(&c.config.provider)
    .bind(&m.room)
    .bind(thread)
    .bind(&c.id)
    .bind(window.map(f64::from))
    .fetch_optional(pool)
    .await?;
    Ok(match (ambient, holder) {
        (Some(_), Some((false, true, ..))) => Err("other_bot"),
        (Some(reason), _) => Ok(reason),
        (None, Some((true, mentioned, initiator, true)))
            if (thread.is_empty() || mentioned || rules.threads != "after_mention")
                && (!rules.initiator_only || initiator == m.sender) =>
        {
            Ok("follow")
        }
        (None, _) => Err("unmatched"),
    })
}

/// Makes `c` the holder of `thread`, or of the room when empty, because of
/// `m`, unless another connection has the better claim: while it holds the
/// place, the later mention, or without any mention the later message; once
/// its hold expired, the later message. Fails as [`registry::pin`] does.
async fn hold(
    pool: &PgPool,
    c: &Connection,
    m: &Incoming,
    rules: &Rules,
    thread: &str,
    answered: bool,
) -> Result<(), Fault> {
    let numeric = m.id.len() <= 32
        && m.id
            .splitn(2, '.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    if !numeric {
        return Err(Fault::Invalid);
    }
    // Turned off or given to another bot while it answered, it must not hold
    // anything again.
    let mut tx = registry::pin(pool, c).await?;
    // An expired hold of this connection starts anew. Others are kept for a
    // day, for answers to older messages that are still being written.
    sqlx::query(
        "DELETE FROM croffle.channel_follows \
         WHERE expires_at <= now() AND (expires_at < now() - interval '1 day' \
             OR (provider = $1 AND room = $2 AND thread = $3 AND connection_id = $4))",
    )
    .bind(&c.config.provider)
    .bind(&m.room)
    .bind(thread)
    .bind(&c.id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO croffle.channel_follows AS f \
             (provider, room, thread, connection_id, initiator, mentioned, message, \
              answered_at, expires_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7::text::numeric, CASE WHEN $8 THEN now() END, \
             now() + $9::float8 * interval '1 second') \
         ON CONFLICT (workspace_id, provider, room, thread) DO UPDATE SET \
             connection_id = EXCLUDED.connection_id, \
             initiator = CASE WHEN f.connection_id = EXCLUDED.connection_id \
                 THEN f.initiator ELSE EXCLUDED.initiator END, \
             mentioned = EXCLUDED.mentioned \
                 OR (f.connection_id = EXCLUDED.connection_id AND f.mentioned), \
             message = CASE WHEN f.connection_id = EXCLUDED.connection_id \
                     AND (f.mentioned, f.message) > (EXCLUDED.mentioned, EXCLUDED.message) \
                 THEN f.message ELSE EXCLUDED.message END, \
             answered_at = coalesce(EXCLUDED.answered_at, \
                 CASE WHEN f.connection_id = EXCLUDED.connection_id THEN f.answered_at END), \
             expires_at = EXCLUDED.expires_at \
         WHERE f.connection_id = EXCLUDED.connection_id \
            OR CASE WHEN f.expires_at <= now() THEN EXCLUDED.message > f.message \
                ELSE (EXCLUDED.mentioned, EXCLUDED.message) > (f.mentioned, f.message) END",
    )
    .bind(&c.config.provider)
    .bind(&m.room)
    .bind(thread)
    .bind(&c.id)
    .bind(&m.sender)
    .bind(m.mentioned)
    .bind(&m.id)
    .bind(answered)
    .bind(rules.window(thread).map(f64::from))
    .execute(&mut *tx)
    .await?;
    Ok(tx.commit().await?)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::{Value, json};
    use sqlx::types::Json;

    use super::*;
    use crate::channels::testing::Database;

    fn rules(value: Value) -> Rules {
        serde_json::from_value(value).expect("rules parse")
    }

    /// A Discord connection in room `10` for users `1` and `2` and role `7`,
    /// with `id` as each digit of its ID.
    fn connection(id: char, rules: &Value) -> Connection {
        Connection {
            id: id.to_string().repeat(32),
            revision: 1,
            sponsor: 1,
            identity: format!("90{}", u32::from(id)),
            generation: String::new(),
            config: serde_json::from_value(json!({
                "name": "Bot", "provider": "discord", "owner": 1, "enabled": true,
                "rooms": ["10"], "users": ["1", "2"], "roles": ["7"], "rules": rules,
            }))
            .expect("config parses"),
        }
    }

    /// [`connection`], stored and answering.
    async fn stored(db: &Database, id: char, mut rules: Value) -> Connection {
        rules["receive_only"] = json!(false);
        let c = connection(id, &rules);
        let sponsor = db.pair().await;
        sqlx::query(
            "INSERT INTO croffle.channel_connections (id, sponsor, identity, generation, config) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(&c.id)
        .bind(sponsor)
        .bind(&c.identity)
        .bind(id.to_string().repeat(64))
        .bind(Json(&c.config))
        .execute(&db.pool)
        .await
        .expect("store the connection");
        c
    }

    fn message(id: &str, thread: Option<&str>) -> Incoming {
        Incoming {
            id: id.to_owned(),
            room: "10".to_owned(),
            thread: thread.map(str::to_owned),
            sender: "1".to_owned(),
            text: "hello".to_owned(),
            ..Incoming::default()
        }
    }

    fn mention(id: &str, thread: Option<&str>) -> Incoming {
        Incoming {
            mentioned: true,
            ..message(id, thread)
        }
    }

    async fn decided(db: &Database, c: &Connection, m: &Incoming) -> Decision {
        decide(&db.pool, c, m, false).await.expect("decide")
    }

    async fn reason(db: &Database, c: &Connection, m: &Incoming) -> String {
        decided(db, c, m).await.reason
    }

    async fn answer(db: &Database, c: &Connection, m: &Incoming) -> Decision {
        let d = decided(db, c, m).await;
        assert_eq!(d.action, RESPOND, "{}", d.reason);
        participated(&db.pool, c, m, &d).await.expect("participate");
        d
    }

    /// Lets `seconds` pass for every hold.
    async fn pass(db: &Database, seconds: f64) {
        sqlx::query(
            "UPDATE croffle.channel_follows SET \
                 answered_at = answered_at - $1 * interval '1 second', \
                 expires_at = expires_at - $1 * interval '1 second'",
        )
        .bind(seconds)
        .execute(&db.pool)
        .await
        .expect("move the holds back");
    }

    #[test]
    fn defaults_fill_omissions_and_unknown_fields_are_refused() {
        assert_eq!(rules(json!({})), Rules::default());
        assert!(rules(json!({})).typing && !rules(json!({"typing": false})).typing);
        assert!(!rules(json!({})).memory && !rules(json!({})).user_profile);
        // What else reads messages does not open the platform's history.
        let reading = json!({"context": 40, "retention": 60, "live_updates": true});
        assert!(!rules(reading).platform_history);
        // Notes shared before there was a choice stay with the same people,
        // and a new choice does not reach rooms by omission.
        let shared = rules(json!({"memory": true}));
        assert_eq!(shared.memory_scope, "listed");
        assert!(!rules(json!({"memory": true, "memory_scope": "all"})).memory_in_rooms);
        assert!(serde_json::from_value::<Rules>(json!({"mentions": true})).is_err());
        for provider in ["discord", "slack", "incoming", "outgoing"] {
            assert_eq!(Rules::default().validate(provider), Ok(()));
        }
    }

    #[test]
    fn validation_refuses_bounds_and_contradictions() {
        let many: Vec<String> = (0..33).map(|n| format!("k{n}")).collect();
        for (provider, value) in [
            ("slack", json!({"match_mode": "glob"})),
            ("slack", json!({"reply": "dm"})),
            ("slack", json!({"threads": "sometimes"})),
            ("slack", json!({"context": 41})),
            ("slack", json!({"retention": 2_592_001})),
            ("slack", json!({"keywords": many})),
            ("slack", json!({"keywords": ["a".repeat(201)]})),
            ("slack", json!({"keywords": [""]})),
            ("slack", json!({"keywords": ["Deploy", "deploy"]})),
            ("slack", json!({"match_mode": "regex", "keywords": ["("]})),
            (
                "slack",
                json!({"match_mode": "regex", "keywords": ["help|"]}),
            ),
            (
                "slack",
                json!({"match_mode": "regex", "keywords": [r"\w{1000}{100}"]}),
            ),
            ("slack", json!({"broadcast": true, "reply": "channel"})),
            ("discord", json!({"broadcast": true})),
            ("slack", json!({"initiator_only": true, "threads": "all"})),
            ("slack", json!({"completed": "eyes", "failed": "eyes"})),
            ("slack", json!({"processing": "👀"})),
            ("discord", json!({"processing": "eyes"})),
            ("discord", json!({"processing": "../x"})),
            ("incoming", json!({"processing": "eyes"})),
            ("incoming", json!({"memory": true})),
            ("incoming", json!({"user_profile": true})),
            ("outgoing", json!({"memory": true})),
            ("outgoing", json!({"user_profile": true})),
            ("slack", json!({"memory_scope": "everyone"})),
            ("discord", json!({"memory_scope": "owner"})),
            ("discord", json!({"memory_scope": ""})),
            ("incoming", json!({"read_bots": true})),
            ("incoming", json!({"read_edits": true})),
            ("outgoing", json!({"answer_bots": true})),
            ("incoming", json!({"platform_history": true})),
            ("outgoing", json!({"platform_history": true})),
        ] {
            assert_eq!(
                rules(value.clone()).validate(provider),
                Err(Fault::Invalid),
                "{provider} {value}"
            );
        }
        for (provider, value) in [
            (
                "slack",
                json!({"broadcast": true, "typing": true, "processing": "eyes", "failed": "thumbsup::skin-tone-2"}),
            ),
            (
                "discord",
                json!({"typing": true, "processing": "1️⃣", "completed": "party:123"}),
            ),
            (
                "slack",
                json!({"keywords": ["Deploy", "deploy"], "case_sensitive": true}),
            ),
            (
                "slack",
                json!({"match_mode": "regex", "keywords": [r"\w", r"\W"]}),
            ),
            ("slack", json!({"memory": true})),
            ("discord", json!({"user_profile": true})),
            ("discord", json!({"platform_history": true})),
            ("slack", json!({"platform_history": true, "context": 0})),
            (
                "slack",
                json!({"memory": true, "memory_scope": "selected", "read_webhooks": true}),
            ),
        ] {
            assert_eq!(
                rules(value.clone()).validate(provider),
                Ok(()),
                "{provider} {value}"
            );
        }
    }

    /// Connections stored before typing was on by default show it from the
    /// upgrade on, also in rooms with their own rules. Nothing else changes.
    #[tokio::test]
    async fn the_upgrade_turns_typing_on_and_keeps_everything_else() {
        let db = Database::create().await;
        let sponsor = db.pair().await;
        let config = |provider: &str, typing: bool, overrides: Value| {
            json!({
                "name": "Bot", "provider": provider, "owner": 1, "enabled": true,
                "rooms": ["10", "11"], "users": ["1"], "rate": 7,
                "grants": [{"bot": 1, "send": true, "react": false}],
                "rules": {"typing": typing, "receive_only": false, "keywords": ["false"]},
                "overrides": overrides,
            })
        };
        let quiet = |typing: bool| json!({"typing": typing, "dm": false, "context": 3});
        let mut bare = config("discord", false, json!({}));
        bare.as_object_mut().expect("object").remove("overrides");
        let mut upgraded_bare = bare.clone();
        upgraded_bare["rules"]["typing"] = json!(true);
        // Each stored configuration, and what the upgrade makes of it.
        let cases = [
            (
                config(
                    "discord",
                    false,
                    json!({"10": quiet(false), "11": quiet(true)}),
                ),
                config(
                    "discord",
                    true,
                    json!({"10": quiet(true), "11": quiet(true)}),
                ),
            ),
            (
                config("slack", false, json!({})),
                config("slack", true, json!({})),
            ),
            // Only a room has it off.
            (
                config("discord", true, json!({"10": quiet(false)})),
                config("discord", true, json!({"10": quiet(true)})),
            ),
            (bare, upgraded_bare),
            // Nothing to turn on.
            (
                config("discord", true, json!({"10": quiet(true)})),
                config("discord", true, json!({"10": quiet(true)})),
            ),
            (
                config("incoming", false, json!({})),
                config("incoming", false, json!({})),
            ),
        ];
        for (id, (before, _)) in ('a'..='f').zip(&cases) {
            let hook = before["provider"] == "incoming";
            sqlx::query(
                "INSERT INTO croffle.channel_connections \
                     (id, sponsor, identity, generation, config) VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(id.to_string().repeat(32))
            .bind(sponsor)
            .bind(if hook { String::new() } else { id.to_string() })
            .bind(id.to_string().repeat(64))
            .bind(Json(before))
            .execute(&db.pool)
            .await
            .expect("store the connection");
        }
        sqlx::raw_sql(include_str!("../../migrations/0051_channel_typing.sql"))
            .execute(&db.pool)
            .await
            .expect("upgrade");
        let stored: Vec<(i64, Json<Value>)> = sqlx::query_as(
            "SELECT revision, config FROM croffle.channel_connections ORDER BY position",
        )
        .fetch_all(&db.pool)
        .await
        .expect("read the connections");
        assert_eq!(stored.len(), cases.len());
        for ((revision, Json(config)), (before, after)) in stored.into_iter().zip(cases) {
            assert_eq!(config, after);
            // A page that still has the old value must not save it back.
            assert_eq!(revision, if before == after { 1 } else { 2 });
        }
        db.drop().await;
    }

    /// The one-time answer-default migration overwrites the former defaults
    /// at both levels, even for disabled connections, without changing
    /// unrelated configuration or affecting webhook connections.
    #[tokio::test]
    async fn the_answer_defaults_upgrade_rewrites_discord_and_slack_rules() {
        let db = Database::create().await;
        let sponsor = db.pair().await;
        let defaults = json!({
            "memory": true, "user_profile": true, "memory_scope": "all",
            "memory_in_rooms": true, "app_tools": true, "context": 40,
            "retention": 2_592_000, "read_bots": true, "read_webhooks": true,
            "read_edits": true, "live_updates": true, "platform_history": true,
        });
        let discord = json!({
            "name": "Discord", "provider": "discord", "owner": 1, "enabled": true,
            "rooms": ["10"], "users": ["1"], "rate": 7,
            "grants": [{"bot": 1, "send": true, "react": false}],
            "answer_bots": false, "triggers": ["mention"],
            "rules": {
                "memory": false, "user_profile": false, "memory_scope": "owner",
                "memory_in_rooms": false, "app_tools": false, "context": 3,
                "retention": 600, "read_bots": false, "read_webhooks": false,
                "read_edits": false, "live_updates": false, "platform_history": false,
                "answer_bots": false, "keywords": ["deploy"],
            },
            "overrides": {
                "10": {"memory": false, "memory_scope": "selected", "context": 2,
                       "memory_users": ["1"], "dm": false}
            },
        });
        let slack = json!({
            "name": "Slack", "provider": "slack", "owner": 1, "enabled": false,
            "rooms": ["C12345678"], "users": ["U12345678"], "rate": 7,
            "grants": [{"bot": 1, "send": true, "react": false}],
            "rules": {"context": 0, "memory": false},
        });
        let incoming = json!({
            "name": "Hook", "provider": "incoming", "owner": 1, "enabled": false,
            "rooms": [], "users": [], "rate": 7,
            "rules": {"context": 0, "memory": false},
        });
        for (id, config, identity) in [
            ('a', &discord, "123"),
            ('b', &slack, "456"),
            ('c', &incoming, ""),
        ] {
            sqlx::query(
                "INSERT INTO croffle.channel_connections \
                     (id, sponsor, identity, generation, config) VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(id.to_string().repeat(32))
            .bind(sponsor)
            .bind(identity)
            .bind(id.to_string().repeat(64))
            .bind(Json(config))
            .execute(&db.pool)
            .await
            .expect("store the connection");
        }

        sqlx::raw_sql(include_str!(
            "../../migrations/0074_channel_answer_defaults.sql"
        ))
        .execute(&db.pool)
        .await
        .expect("upgrade");
        let stored: Vec<(String, i64, Json<Value>)> = sqlx::query_as(
            "SELECT id, revision, config FROM croffle.channel_connections ORDER BY position",
        )
        .fetch_all(&db.pool)
        .await
        .expect("read connections");
        assert_eq!(stored.len(), 3);

        let (id, revision, Json(upgraded)) = &stored[0];
        assert_eq!(id, &"a".repeat(32));
        assert_eq!(*revision, 2);
        for (key, value) in defaults.as_object().expect("defaults are an object") {
            assert_eq!(upgraded["rules"][key], *value);
            assert_eq!(upgraded["overrides"]["10"][key], *value);
        }
        assert_eq!(upgraded["rules"]["answer_bots"], false);
        assert_eq!(upgraded["rules"]["keywords"], json!(["deploy"]));
        assert_eq!(upgraded["overrides"]["10"]["memory_users"], json!(["1"]));
        assert_eq!(upgraded["overrides"]["10"]["dm"], false);
        assert_eq!(upgraded["grants"], discord["grants"]);
        assert_eq!(upgraded["answer_bots"], false);
        assert_eq!(upgraded["triggers"], json!(["mention"]));

        let (id, revision, Json(upgraded)) = &stored[1];
        assert_eq!(id, &"b".repeat(32));
        assert_eq!(*revision, 2);
        assert_eq!(upgraded["enabled"], false);
        assert_eq!(upgraded["rules"]["memory_scope"], "all");
        assert_eq!(upgraded["rules"]["context"], 40);

        let (id, revision, Json(untouched)) = &stored[2];
        assert_eq!(id, &"c".repeat(32));
        assert_eq!(*revision, 1);
        assert_eq!(untouched, &incoming);

        db.drop().await;
    }

    #[test]
    fn keywords_match_by_mode_and_case() {
        for (mode, sensitive, keyword, text, matches) in [
            ("contains", false, "Deploy", "please DEPLOY now", true),
            ("contains", true, "Deploy", "please deploy now", false),
            ("contains", false, "ärger", "ÄRGER", true),
            ("contains", false, "a.c", "abc", false),
            ("starts", false, "!ask", "  !Ask why", true),
            ("starts", false, "!ask", "why !ask", false),
            ("exact", false, "help", " Help\n", true),
            ("exact", false, "help", "help me", false),
            ("regex", false, r"^build #\d+$", "Build #42", true),
            ("regex", true, r"^build #\d+$", "Build #42", false),
        ] {
            let rules = rules(json!({
                "match_mode": mode, "case_sensitive": sensitive, "keywords": [keyword],
            }));
            assert_eq!(rules.keyword(text), Ok(matches), "{mode} {keyword} {text}");
        }
    }

    #[test]
    fn keywords_ignore_appended_file_metadata() {
        let rules = rules(json!({"keywords": ["secret.txt"]}));
        let incoming = Incoming {
            text: "What is this? [file: secret.txt; id: F0TEST; size: 10]".to_owned(),
            trigger_bytes: Some("What is this? ".len()),
            ..Incoming::default()
        };
        assert_eq!(rules.keyword(incoming.trigger_text()), Ok(false));
        let file_only = Incoming {
            text: "[file: secret.txt; id: F0TEST; size: 10]".to_owned(),
            trigger_bytes: Some(0),
            ..Incoming::default()
        };
        assert_eq!(rules.keyword(file_only.trigger_text()), Ok(false));
        let original = Incoming {
            text: "secret.txt [file: other.txt; id: F0TEST; size: 10]".to_owned(),
            trigger_bytes: Some("secret.txt".len()),
            ..Incoming::default()
        };
        assert_eq!(rules.keyword(original.trigger_text()), Ok(true));
    }

    #[test]
    fn access_needs_the_room_and_a_user_or_role() {
        let mut c = connection('a', &json!({}));
        let m = message("100", None);
        assert_eq!(refusal(&c, &m), None);
        let stranger = Incoming {
            sender: "3".to_owned(),
            ..m.clone()
        };
        assert_eq!(refusal(&c, &stranger), Some("unauthorized"));
        let member = Incoming {
            roles: vec!["7".to_owned()],
            ..stranger
        };
        assert_eq!(refusal(&c, &member), None);
        let elsewhere = Incoming {
            room: "11".to_owned(),
            ..m.clone()
        };
        assert_eq!(refusal(&c, &elsewhere), Some("unauthorized"));
        let own = Incoming {
            sender: c.identity.clone(),
            ..m.clone()
        };
        assert_eq!(refusal(&c, &own), Some("self"));
        assert_eq!(refusal(&c, &message("100", Some(""))), Some("invalid"));

        // An override cannot open direct messages, and a role never does.
        let dm = Incoming {
            dm: true,
            ..m.clone()
        };
        let open = rules(json!({"dm": true}));
        c.config.overrides.insert("10".to_owned(), open.clone());
        assert_eq!(refusal(&c, &dm), Some("unauthorized"));
        c.config.rules = open;
        assert_eq!(refusal(&c, &dm), None);
        assert_eq!(
            refusal(&c, &Incoming { dm: true, ..member }),
            Some("unauthorized")
        );

        c.config.users.clear();
        c.config.roles.clear();
        assert_eq!(refusal(&c, &m), Some("unauthorized"));
        c.config.enabled = false;
        assert_eq!(refusal(&c, &m), Some("disabled"));
    }

    #[test]
    fn bots_webhooks_and_edits_need_their_switch_and_the_same_access() {
        let mut c = connection('a', &json!({"dm": true}));
        let person = message("100", None);
        let bot = Incoming {
            bot: true,
            ..person.clone()
        };
        // Discord marks what a webhook posts as a bot's, too.
        let webhook = Incoming {
            webhook: true,
            ..bot.clone()
        };
        let edited = Incoming {
            edited: true,
            ..person.clone()
        };
        for (m, reason) in [
            (&bot, "bots_off"),
            (&webhook, "webhooks_off"),
            (&edited, "edits_off"),
        ] {
            assert_eq!(refusal(&c, m), Some(reason));
        }
        c.config.rules.read_bots = true;
        assert_eq!(refusal(&c, &bot), None);
        assert_eq!(refusal(&c, &webhook), Some("webhooks_off"));
        c.config.rules.read_bots = false;
        c.config.rules.read_webhooks = true;
        assert_eq!(refusal(&c, &webhook), None);
        assert_eq!(refusal(&c, &bot), Some("bots_off"));

        // The switches open neither a room, a sender, nor direct messages.
        c.config.rules.read_bots = true;
        c.config.rules.read_edits = true;
        assert_eq!(refusal(&c, &edited), None);
        for m in [&bot, &webhook, &edited] {
            let stranger = Incoming {
                sender: "3".to_owned(),
                ..m.clone()
            };
            let elsewhere = Incoming {
                room: "11".to_owned(),
                ..m.clone()
            };
            assert_eq!(refusal(&c, &stranger), Some("unauthorized"));
            assert_eq!(refusal(&c, &elsewhere), Some("unauthorized"));
        }
        for m in [&bot, &webhook] {
            let dm = Incoming {
                dm: true,
                ..m.clone()
            };
            assert_eq!(refusal(&c, &dm), Some("unauthorized"));
        }
        let own = Incoming {
            sender: c.identity.clone(),
            ..bot.clone()
        };
        assert_eq!(refusal(&c, &own), Some("self"));

        // A room's own rules decide there.
        c.config.overrides.insert("10".to_owned(), rules(json!({})));
        assert_eq!(refusal(&c, &bot), Some("bots_off"));
    }

    #[test]
    fn open_access_still_leaves_out_what_is_blocked() {
        let mut c = connection('a', &json!({"dm": true, "read_bots": true}));
        c.config.all_rooms = true;
        c.config.all_users = true;
        c.config.blocked_rooms = vec!["12".to_owned()];
        c.config.blocked_users = vec!["4".to_owned()];
        let from = |sender: &str, room: &str| Incoming {
            room: room.to_owned(),
            sender: sender.to_owned(),
            ..message("100", None)
        };
        assert_eq!(refusal(&c, &from("3", "11")), None);
        assert_eq!(refusal(&c, &from("3", "12")), Some("unauthorized"));
        let blocked = from("4", "11");
        assert_eq!(refusal(&c, &blocked), Some("unauthorized"));
        for blocked in [
            Incoming {
                dm: true,
                ..blocked.clone()
            },
            Incoming {
                bot: true,
                ..blocked
            },
        ] {
            assert_eq!(refusal(&c, &blocked), Some("unauthorized"));
        }
    }

    #[tokio::test]
    async fn a_bot_is_answered_only_for_a_mention_and_never_followed() {
        let db = Database::create().await;
        let mut c = stored(
            &db,
            'a',
            json!({
                "threads": "after_reply", "all": true, "replied": true, "channel_follow": 60,
                "keywords": ["resolved"], "read_bots": true, "read_webhooks": true,
            }),
        )
        .await;
        let alert = |m: Incoming| Incoming {
            bot: true,
            text: "resolved".to_owned(),
            ..m
        };
        // No trigger of a person counts, nor does a mention by default.
        let background = Incoming {
            replied: true,
            ..alert(message("100", None))
        };
        for m in [&background, &alert(mention("100", None))] {
            let d = decided(&db, &c, m).await;
            assert_eq!((d.action.as_str(), d.reason.as_str()), (IGNORE, "bot"));
        }
        c.config.rules.retention = 60;
        let d = decided(&db, &c, &background).await;
        assert_eq!((d.action.as_str(), d.reason.as_str()), (STORE, "bot"));

        c.config.rules.answer_bots = true;
        assert_eq!(reason(&db, &c, &background).await, "bot");
        let asked = alert(mention("101", Some("50")));
        answer(&db, &c, &asked).await;
        let through_webhook = Incoming {
            webhook: true,
            ..asked.clone()
        };
        assert_eq!(reason(&db, &c, &through_webhook).await, "mention");
        // The answer starts nothing, for people either.
        let next = message("102", Some("50"));
        assert_eq!(reason(&db, &c, &next).await, "unmatched");
        // Nor is a bot followed where a person is.
        answer(&db, &c, &mention("103", Some("50"))).await;
        assert_eq!(reason(&db, &c, &message("104", Some("50"))).await, "follow");
        let late = alert(message("104", Some("50")));
        assert_eq!(reason(&db, &c, &late).await, "bot");

        // A bot that answers this one, and one that is connected as well,
        // could go on forever.
        let back = Incoming {
            replied: true,
            ..asked.clone()
        };
        assert_eq!(reason(&db, &c, &back).await, "bot");
        let other = stored(&db, 'b', json!({})).await;
        c.config.users.push(other.identity.clone());
        let connected = Incoming {
            sender: other.identity,
            ..asked.clone()
        };
        assert_eq!(reason(&db, &c, &connected).await, "bot");
        c.config.rules.mention = false;
        assert_eq!(reason(&db, &c, &asked).await, "bot");
        db.drop().await;
    }

    #[tokio::test]
    async fn an_edit_is_recorded_but_never_answered() {
        let db = Database::create().await;
        let c = stored(&db, 'a', json!({"dm": true, "read_edits": true})).await;
        let edit = Incoming {
            edited: true,
            ..mention("100", None)
        };
        let direct = Incoming {
            dm: true,
            ..edit.clone()
        };
        for m in [&edit, &direct] {
            let d = decided(&db, &c, m).await;
            assert_eq!((d.action.as_str(), d.reason.as_str()), (STORE, "edited"));
        }
        db.drop().await;
    }

    #[test]
    fn only_what_an_answer_could_make_a_follow_up_has_to_wait() {
        let mut c = connection(
            'a',
            &json!({"receive_only": false, "threads": "after_mention"}),
        );
        let next = message("101", Some("100"));
        assert!(may_follow(&c, &next));
        // The room itself is not followed.
        assert!(!may_follow(&c, &message("101", None)));
        for never in [
            Incoming {
                bot: true,
                ..next.clone()
            },
            Incoming {
                edited: true,
                ..next.clone()
            },
            Incoming {
                other_mention: true,
                ..next.clone()
            },
        ] {
            assert!(!may_follow(&c, &never));
        }
        c.config.rules.channel_follow = 60;
        assert!(may_follow(&c, &message("101", None)));
        c.config.rules.threads = "mention".to_owned();
        assert!(!may_follow(&c, &next));
        c.config.rules.receive_only = true;
        assert!(!may_follow(&c, &message("101", None)));
    }

    #[tokio::test]
    async fn a_first_mention_opens_a_thread_and_follows_it() {
        let db = Database::create().await;
        let c = stored(
            &db,
            'a',
            json!({"reply": "thread", "threads": "after_mention", "thread_follow": 60}),
        )
        .await;
        let first = mention("100", None);
        let next = message("101", Some("100"));
        assert_eq!(
            decided(&db, &c, &first).await,
            Decision {
                action: RESPOND.to_owned(),
                reason: "mention".to_owned(),
                thread: Some("100".to_owned()),
            }
        );
        // Not before the answer was sent.
        assert_eq!(reason(&db, &c, &next).await, "unmatched");
        answer(&db, &c, &first).await;
        assert_eq!(answer(&db, &c, &next).await.thread.as_deref(), Some("100"));
        // Neither the room, another thread, nor a stranger is followed.
        for other in [message("102", None), message("102", Some("99"))] {
            assert_eq!(reason(&db, &c, &other).await, "unmatched");
        }
        let stranger = Incoming {
            sender: "3".to_owned(),
            ..message("102", Some("100"))
        };
        assert_eq!(reason(&db, &c, &stranger).await, "unauthorized");

        // Every answer starts the time again, until it runs out.
        pass(&db, 40.0).await;
        answer(&db, &c, &message("103", Some("100"))).await;
        pass(&db, 40.0).await;
        assert_eq!(
            reason(&db, &c, &message("104", Some("100"))).await,
            "follow"
        );
        // A shorter time counts for earlier answers too.
        let mut shorter = c.clone();
        shorter.config.rules.thread_follow = 30;
        let late = message("104", Some("100"));
        assert_eq!(reason(&db, &shorter, &late).await, "unmatched");
        pass(&db, 40.0).await;
        assert_eq!(reason(&db, &c, &late).await, "unmatched");
        db.drop().await;
    }

    #[tokio::test]
    async fn each_thread_mode_follows_as_it_says() {
        let db = Database::create().await;
        let rules = json!({"keywords": ["deploy"], "replied": true, "all": true});
        let mut c = stored(&db, 'a', rules).await;
        // Mentions only, every time, whatever triggers outside threads.
        let keyword = |id: &str, thread| Incoming {
            text: "Deploy it".to_owned(),
            ..message(id, thread)
        };
        let replied = |id: &str, thread| Incoming {
            replied: true,
            ..message(id, thread)
        };
        answer(&db, &c, &mention("100", Some("50"))).await;
        for m in [
            message("101", Some("50")),
            keyword("101", Some("50")),
            replied("101", Some("50")),
        ] {
            assert_eq!(reason(&db, &c, &m).await, "unmatched");
        }
        answer(&db, &c, &mention("102", Some("50"))).await;
        assert_eq!(reason(&db, &c, &keyword("103", None)).await, "keyword");
        assert_eq!(reason(&db, &c, &replied("103", None)).await, "reply");

        // A reply to the bot is answered, but only a mention starts a
        // thread, not even the thread that an answer to a keyword opened.
        c.config.rules.threads = "after_mention".to_owned();
        assert_eq!(
            reason(&db, &c, &keyword("101", Some("60"))).await,
            "unmatched"
        );
        let to_other = Incoming {
            other_mention: true,
            ..replied("101", Some("60"))
        };
        assert_eq!(reason(&db, &c, &to_other).await, "other_mention");
        let d = answer(&db, &c, &replied("101", Some("60"))).await;
        assert_eq!(d.reason, "reply");
        assert_eq!(
            reason(&db, &c, &message("102", Some("60"))).await,
            "unmatched"
        );
        c.config.rules.reply = "thread".to_owned();
        answer(&db, &c, &keyword("60", None)).await;
        let next = message("102", Some("60"));
        assert_eq!(reason(&db, &c, &next).await, "unmatched");
        assert_eq!(
            reason(&db, &c, &keyword("102", Some("60"))).await,
            "unmatched"
        );
        // It is an answer, though, and so is one inside a thread.
        c.config.rules.threads = "after_reply".to_owned();
        assert_eq!(reason(&db, &c, &next).await, "follow");
        answer(&db, &c, &keyword("101", Some("65"))).await;
        assert_eq!(reason(&db, &c, &message("102", Some("65"))).await, "follow");
        // No limit.
        c.config.rules.thread_follow = 0;
        answer(&db, &c, &next).await;
        pass(&db, 1e8).await;
        assert_eq!(reason(&db, &c, &next).await, "follow");

        c.config.rules.threads = "all".to_owned();
        let unseen = message("103", Some("70"));
        assert_eq!(reason(&db, &c, &unseen).await, "all");
        c.config.rules.all = false;
        assert_eq!(reason(&db, &c, &message("103", None)).await, "unmatched");
        c.config.rules.threads = "never".to_owned();
        assert_eq!(
            reason(&db, &c, &mention("103", Some("60"))).await,
            "threads_off"
        );
        db.drop().await;
    }

    #[tokio::test]
    async fn a_mention_hands_the_thread_to_the_other_bot() {
        let db = Database::create().await;
        let rules = json!({"threads": "after_reply", "keywords": ["deploy"], "replied": true});
        let a = stored(&db, 'a', rules.clone()).await;
        let b = stored(&db, 'b', rules).await;
        let thread = Some("50");
        let first = mention("100", thread);
        let d = answer(&db, &a, &first).await;
        assert_eq!(reason(&db, &a, &message("101", thread)).await, "follow");
        assert_eq!(reason(&db, &b, &message("101", thread)).await, "unmatched");

        // What each bot sees of a message that mentions only B.
        let to_b = mention("102", thread);
        let past_a = Incoming {
            other_mention: true,
            ..message("102", thread)
        };
        assert_eq!(reason(&db, &a, &past_a).await, "other_mention");
        decide(&db.pool, &b, &to_b, true).await.expect("preview");
        assert_eq!(reason(&db, &a, &message("103", thread)).await, "follow");
        // The switch does not wait for B's answer, and an answer of A to the
        // earlier message does not undo it.
        decided(&db, &b, &to_b).await;
        assert_eq!(reason(&db, &a, &message("103", thread)).await, "unmatched");
        participated(&db.pool, &a, &first, &d)
            .await
            .expect("late answer");
        assert_eq!(reason(&db, &a, &message("103", thread)).await, "unmatched");
        answer(&db, &b, &to_b).await;
        assert_eq!(reason(&db, &b, &message("103", thread)).await, "follow");

        // B goes first for keywords, not for a reply to A.
        let keyword = Incoming {
            text: "deploy".to_owned(),
            ..message("104", thread)
        };
        assert_eq!(reason(&db, &a, &keyword).await, "other_bot");
        assert_eq!(reason(&db, &b, &keyword).await, "keyword");
        let to_a = Incoming {
            replied: true,
            ..message("104", thread)
        };
        assert_eq!(reason(&db, &a, &to_a).await, "reply");

        // And back.
        answer(&db, &a, &mention("105", thread)).await;
        assert_eq!(reason(&db, &a, &message("106", thread)).await, "follow");
        assert_eq!(reason(&db, &b, &message("106", thread)).await, "unmatched");
        db.drop().await;
    }

    #[tokio::test]
    async fn a_connection_that_stops_releases_its_threads() {
        let db = Database::create().await;
        let rules = json!({"threads": "after_reply", "keywords": ["deploy"], "thread_follow": 0});
        let a = stored(&db, 'a', rules.clone()).await;
        let b = stored(&db, 'b', rules).await;
        let keyword = Incoming {
            text: "deploy".to_owned(),
            ..message("101", Some("50"))
        };
        let first = mention("100", Some("50"));
        let d = answer(&db, &a, &first).await;
        assert_eq!(reason(&db, &b, &keyword).await, "other_bot");
        sqlx::query(
            "UPDATE croffle.channel_connections \
             SET config = jsonb_set(config, '{enabled}', 'false') WHERE id = $1",
        )
        .bind(&a.id)
        .execute(&db.pool)
        .await
        .expect("turn A off");
        // Not even an answer that was on its way holds the thread again.
        assert_eq!(
            participated(&db.pool, &a, &first, &d).await,
            Err(Fault::Forbidden)
        );
        answer(&db, &b, &keyword).await;

        sqlx::query(
            "DELETE FROM croffle.devices WHERE id = \
                 (SELECT sponsor FROM croffle.channel_connections WHERE id = $1)",
        )
        .bind(&b.id)
        .execute(&db.pool)
        .await
        .expect("revoke the sponsor of B");
        let holds: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.channel_follows")
            .fetch_one(&db.pool)
            .await
            .expect("count the holds");
        assert_eq!(holds, 0);
        db.drop().await;
    }

    /// An answer that ends while the connection is being changed must not
    /// follow the conversation for the next owner.
    #[tokio::test]
    async fn an_answer_during_a_change_follows_nothing() {
        let db = Database::create().await;
        let c = stored(&db, 'a', json!({"threads": "after_reply"})).await;
        let m = mention("100", Some("50"));
        let d = decide(&db.pool, &c, &m, true).await.expect("decide");
        let mut change = db.pool.begin().await.expect("begin");
        sqlx::query("UPDATE croffle.channel_connections SET revision = revision + 1")
            .execute(&mut *change)
            .await
            .expect("change the connection");
        let mut late = Box::pin(participated(&db.pool, &c, &m, &d));
        let waited = tokio::time::timeout(Duration::from_millis(300), &mut late).await;
        assert!(waited.is_err(), "it did not wait for the change");
        change.commit().await.expect("commit");
        assert_eq!(late.await, Err(Fault::Conflict));
        let holds: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.channel_follows")
            .fetch_one(&db.pool)
            .await
            .expect("count the holds");
        assert_eq!(holds, 0);
        db.drop().await;
    }

    #[tokio::test]
    async fn the_room_is_followed_only_for_its_time_and_initiator() {
        let db = Database::create().await;
        let c = stored(
            &db,
            'a',
            json!({"channel_follow": 30, "initiator_only": true}),
        )
        .await;
        answer(&db, &c, &mention("100", None)).await;
        assert_eq!(reason(&db, &c, &message("101", None)).await, "follow");
        let second = |m: Incoming| Incoming {
            sender: "2".to_owned(),
            ..m
        };
        assert_eq!(
            reason(&db, &c, &second(message("101", None))).await,
            "unmatched"
        );
        // A mention of someone else is answered, but takes nothing over.
        answer(&db, &c, &second(mention("102", None))).await;
        assert_eq!(
            reason(&db, &c, &second(message("103", None))).await,
            "unmatched"
        );
        assert_eq!(reason(&db, &c, &message("103", None)).await, "follow");
        pass(&db, 31.0).await;
        assert_eq!(reason(&db, &c, &message("104", None)).await, "unmatched");
        // Once it ran out, whoever comes next starts it.
        answer(&db, &c, &second(mention("105", None))).await;
        assert_eq!(
            reason(&db, &c, &second(message("106", None))).await,
            "follow"
        );
        assert_eq!(reason(&db, &c, &message("106", None)).await, "unmatched");
        db.drop().await;
    }

    #[tokio::test]
    async fn receive_only_and_retention_store_without_an_answer() {
        let db = Database::create().await;
        let mut c = stored(&db, 'a', json!({"channel_follow": 60, "reply": "thread"})).await;
        // The room's rules replace the triggers there. What they trigger on
        // is recorded without a retention, the rest is not.
        let quiet = rules(json!({"receive_only": true, "retention": 0}));
        c.config.overrides.insert("10".to_owned(), quiet.clone());
        let d = decided(&db, &c, &message("99", None)).await;
        assert_eq!(
            (d.action.as_str(), d.reason.as_str()),
            (IGNORE, "unmatched")
        );
        let d = decided(&db, &c, &mention("100", None)).await;
        assert_eq!(
            (d.action.as_str(), d.reason.as_str()),
            (STORE, "receive_only")
        );
        participated(&db.pool, &c, &mention("100", None), &d)
            .await
            .expect("no answer to record");
        let kept = Rules {
            retention: 60,
            ..quiet
        };
        c.config.overrides.insert("10".to_owned(), kept);
        let d = decided(&db, &c, &message("101", None)).await;
        assert_eq!((d.action.as_str(), d.reason.as_str()), (STORE, "unmatched"));
        let holds: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.channel_follows")
            .fetch_one(&db.pool)
            .await
            .expect("count the holds");
        assert_eq!(holds, 0);

        // Direct messages keep the connection's own rules, in place.
        c.config.rules.dm = true;
        let dm = Incoming {
            room: "20".to_owned(),
            dm: true,
            ..message("102", None)
        };
        let d = decided(&db, &c, &dm).await;
        assert_eq!((d.action.as_str(), d.reason.as_str()), (RESPOND, "dm"));
        assert_eq!(d.thread, None);
        db.drop().await;
    }
}
