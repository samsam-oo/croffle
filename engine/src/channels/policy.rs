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
//! then what follows it; `after_reply` also a reply to the bot and a
//! keyword, and then what follows any answer; `all` everything.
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

use regex::{RegexSet, RegexSetBuilder};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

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
    /// Let the AI read the owner's MEMORY notes for an automatic answer to
    /// someone [`Config::users`](registry::Config::users) names; a role alone
    /// is not enough. The answer may disclose them to everyone in the
    /// conversation. Discord and Slack only; another owner turns it off.
    pub(crate) memory: bool,
    /// The same for the USER notes, which all bots share.
    pub(crate) user_profile: bool,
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
            memory: false,
            user_profile: false,
        }
    }
}

impl Rules {
    /// `Invalid` for unknown choices, values out of bounds, settings the
    /// provider lacks, and settings that contradict each other.
    pub(crate) fn validate(&self, provider: &str) -> Result<(), Fault> {
        let mut seen = BTreeSet::new();
        let marks = [&self.processing, &self.completed, &self.failed];
        let valid = matches!(
            self.match_mode.as_str(),
            "contains" | "starts" | "exact" | "regex"
        ) && matches!(self.reply.as_str(), "same" | "thread" | "channel")
            && matches!(
                self.threads.as_str(),
                "mention" | "after_mention" | "after_reply" | "all" | "never"
            )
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
            && (matches!(provider, "discord" | "slack") || !(self.memory || self.user_profile))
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

/// A message a person wrote, as the platform reported it, or a webhook
/// delivery (room `hook`, sender `webhook`).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Incoming {
    pub(crate) id: String,
    /// Always the parent channel of a thread.
    pub(crate) room: String,
    /// Slack's `thread_ts`, or the channel ID of the Discord thread.
    pub(crate) thread: Option<String>,
    pub(crate) sender: String,
    pub(crate) roles: Vec<String>,
    pub(crate) text: String,
    pub(crate) dm: bool,
    /// Mentions this connection's bot.
    pub(crate) mentioned: bool,
    /// Replies to a message of this connection's bot.
    pub(crate) replied: bool,
    /// Mentions someone other than this connection's bot.
    pub(crate) other_mention: bool,
}

/// What happens to a message.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Decision {
    /// `respond`; `store`, to record it without an answer: for good when the
    /// reason is `receive_only`, else only for the rules' `retention`; or
    /// `ignore`.
    pub(crate) action: String,
    /// The trigger (`hook`, `dm`, `mention`, `reply`, `keyword`, `all`,
    /// `follow`), or why there is no answer: `receive_only`, `disabled`,
    /// `invalid`, `self`, `unauthorized`, `threads_off`, `other_mention`,
    /// `other_bot`, `unmatched`.
    pub(crate) reason: String,
    /// The thread to answer in, `None` for the room itself. The message's
    /// own ID when the answer opens a thread on it.
    pub(crate) thread: Option<String>,
}

/// Why `m` may not reach `c` at all, whatever the triggers: `disabled`,
/// `invalid`, `self`, or `unauthorized`.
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
    let user = config.users.contains(&m.sender);
    let allowed = match config.provider.as_str() {
        "incoming" => m.room == "hook" && m.sender == "webhook" && !m.dm,
        "discord" | "slack" if m.dm => config.rules.dm && user,
        "discord" => {
            config.rooms.contains(&m.room)
                && (user || m.roles.iter().any(|role| config.roles.contains(role)))
        }
        "slack" => config.rooms.contains(&m.room) && user,
        _ => false,
    };
    (!allowed).then_some("unauthorized")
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
    let trigger = if m.dm {
        Ok("dm")
    } else {
        trigger(pool, c, m, rules).await?
    };
    let thread = m.thread.as_ref();
    match trigger {
        Ok(_) if rules.receive_only => Ok(decision(STORE, "receive_only", thread)),
        Ok(reason) => {
            if m.mentioned && !m.dm && !preview {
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
/// request holds nothing.
pub(crate) async fn participated(
    pool: &PgPool,
    c: &Connection,
    m: &Incoming,
    d: &Decision,
) -> Result<(), Fault> {
    if d.action != RESPOND || m.dm || c.config.provider == "incoming" {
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
fn rules<'a>(c: &'a Connection, m: &Incoming) -> &'a Rules {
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
    if m.mentioned && rules.mention {
        return Ok(Ok("mention"));
    }
    if m.other_mention && !m.mentioned && rules.ignore_others {
        return Ok(Err("other_mention"));
    }
    // Whether more than a mention counts here, and whether everything does.
    let (more, every) = match (&m.thread, rules.threads.as_str()) {
        (None, _) => (true, rules.all),
        (Some(_), threads) => (matches!(threads, "after_reply" | "all"), threads == "all"),
    };
    if more && m.replied && rules.replied {
        return Ok(Ok("reply"));
    }
    let ambient = if more && rules.keyword(&m.text)? {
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
         ON CONFLICT (provider, room, thread) DO UPDATE SET \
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
                "grants": [{"bot": 1, "send": true, "react": false, "read": true}],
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

        // Nothing but a mention starts a thread, not even the thread that an
        // answer to a keyword opened.
        c.config.rules.threads = "after_mention".to_owned();
        for m in [keyword("101", Some("60")), replied("101", Some("60"))] {
            assert_eq!(reason(&db, &c, &m).await, "unmatched");
        }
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
