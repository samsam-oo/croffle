//! The engine's single settings table, `croffle.settings`: one JSON value per
//! key, written only through a fixed registry.
//!
//! | key            | value                                                         | writer                 |
//! |----------------|---------------------------------------------------------------|------------------------|
//! | `telemetry`    | `bool`; absent means the question was never answered         | any active device      |
//! | `ai.default`   | provider name (`"echo"`, `"codex"`, `"claude"`)               | any active device¹     |
//! | `bot.<id>.ai`  | [`BotAi`]; absent means the bot follows `ai.default`         | any active device      |
//! | `bot.<id>.approvals` | [`Approvals`]: all seven modes; absent means the bot follows `CROFFLE_APPROVAL_MODE` | any active device |
//! | `ai.first_sign_in` | `true` once an AI account was first signed in; else absent | the engine only²   |
//! | `channels`     | [`Rooms`]: the sponsoring device and the linked room IDs      | the sponsor itself     |
//!
//! ¹ No route writes it directly: it is seeded (see [`seed_ai`]) and the
//! engine's first sign-in may switch an untouched seeded `echo` on behalf
//! of the device that signed in (see
//! [`login_succeeded`](crate::ai::data::login_succeeded)).
//!
//! ² Inserted once by [`mark_first_sign_in`], like a seed: no device and no
//! event, and never changed or removed afterwards. [`put`] refuses it.
//!
//! Unknown keys, values of the wrong shape, oversized values, and values that
//! [`guard::check`] flags as credential-shaped are refused before anything is
//! stored. The table holds plain configuration only: operator secrets
//! (channel tokens, database passwords) and trust-boundary deployment
//! settings (allowed origins, network policy, paths, collector or hosted
//! URLs) stay in the environment and never reach it.
//!
//! Every write through [`put`] runs in the caller's transaction, checks the
//! writing device is active, and appends a `settings_changed` event whose
//! text is the key, so every device sees the change. Callers run
//! [`Events::notify`](crate::events::Events::notify) after commit when
//! [`put`] returned `true`. There is no generic HTTP write path; each
//! setting is written by the module that owns it, which adds its own
//! cross-row checks (for example that AI accounts exist).
//!
//! A bot's approvals are independent of its AI choice: their writes take
//! no lock beyond their own row, and [`approvals`] reads them fresh for
//! every gated action, so a change applies from the next action on, also
//! within a running turn. A stored value that no longer parses fails
//! closed (`Unavailable`), never falling back to a laxer mode.
//!
//! Writers of the AI choices (`ai.default` and `bot.<id>.ai`) serialize on
//! a transaction-scoped lock, taken by [`put`] before it stores one. A
//! decision that depends on several of them takes it first with
//! [`lock_ai`] and then reads them with [`current`]: no value it read
//! changes before its transaction ends.
//!
//! [`seed_ai`] stores the initial `ai.default` of a fresh database without a
//! device and without an event: bootstrapping a value is not a change, so
//! that row's `updated_by` stays `NULL`.

use std::collections::HashSet;

use croffle_proto::v1;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};

use crate::Fault;
use crate::ai::data::Provider;
use crate::config::ApprovalMode;
use crate::events;
use crate::guard;

/// Event kind appended for every stored change.
pub const EVENT_KIND: &str = "settings_changed";

const MAX_SMALL_BYTES: usize = 64;
const MAX_BOT_AI_BYTES: usize = 16 * 1024;
const MAX_ROOMS_BYTES: usize = 2 * 1024;
const MAX_MODEL_BYTES: usize = 96;
/// Largest stored `bot.<id>.approvals`, in bytes: seven fields of the
/// longest mode fit with room to spare.
const MAX_APPROVALS_BYTES: usize = 256;
const MAX_ROOM_BYTES: usize = 256;
/// Digits of the largest `i64`.
const MAX_ID_DIGITS: usize = 19;
/// Advisory lock key of the AI choice write lock.
const AI_LOCK: i64 = i64::from_be_bytes(*b"crofaich");
/// Key recording that an AI account was signed in once.
const FIRST_SIGN_IN: &str = "ai.first_sign_in";

/// The AI choice of one bot, stored under [`bot_key`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotAi {
    pub provider: Provider,
    /// Empty for the provider's default model.
    pub model: String,
    /// Ordered account IDs to try; empty for every signed-in account of the
    /// provider. Echo has none.
    pub accounts: Vec<i64>,
}

/// The linked chat rooms and the device that sponsors them, stored under
/// `channels`. Every field is required; a room is `null` when unlinked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rooms {
    pub sponsor: i64,
    #[serde(deserialize_with = "required")]
    pub slack: Option<String>,
    #[serde(deserialize_with = "required")]
    pub discord: Option<String>,
    #[serde(deserialize_with = "required")]
    pub telegram: Option<String>,
}

/// How the gated actions of one bot are decided, stored under
/// [`approvals_key`]. Every field is required, each `"auto"` or
/// `"manual"`; nothing else is accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approvals {
    /// Risky `/run`, `/read`, and `/write` node commands.
    pub commands: ApprovalMode,
    /// Every `/computer` action.
    pub computer: ApprovalMode,
    /// Risky `/say` and `/react` channel text.
    pub channels: ApprovalMode,
    /// Agent edits and relinks of the bot's SOUL.
    pub soul: ApprovalMode,
    /// Skill activation.
    pub skills: ApprovalMode,
    /// Creating and upgrading schedules.
    pub schedules: ApprovalMode,
    /// Sending to and delegating to other bots.
    pub bots: ApprovalMode,
}

impl Approvals {
    /// Every kind of action decided by `mode`: the effective approvals of
    /// a bot without stored ones, under the engine's fallback mode.
    pub fn uniform(mode: ApprovalMode) -> Self {
        Self {
            commands: mode,
            computer: mode,
            channels: mode,
            soul: mode,
            skills: mode,
            schedules: mode,
            bots: mode,
        }
    }
}

/// Makes an `Option` field mandatory: `null` is accepted, absence is not.
fn required<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<String>, D::Error> {
    Option::deserialize(de)
}

/// Key of bot `bot`'s AI choice.
pub fn bot_key(bot: i64) -> String {
    format!("bot.{bot}.ai")
}

/// Key of bot `bot`'s approvals.
pub fn approvals_key(bot: i64) -> String {
    format!("bot.{bot}.approvals")
}

/// A registered key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Telemetry,
    AiDefault,
    FirstSignIn,
    BotAi(i64),
    BotApprovals(i64),
    Channels,
}

impl Key {
    /// The registered key named `name`, in canonical spelling only.
    fn parse(name: &str) -> Result<Self, Fault> {
        match name {
            "telemetry" => Ok(Self::Telemetry),
            "ai.default" => Ok(Self::AiDefault),
            FIRST_SIGN_IN => Ok(Self::FirstSignIn),
            "channels" => Ok(Self::Channels),
            _ => {
                let rest = name.strip_prefix("bot.").ok_or(Fault::Invalid)?;
                let key = if let Some(id) = rest.strip_suffix(".ai") {
                    positive_id(id).map(Self::BotAi)
                } else if let Some(id) = rest.strip_suffix(".approvals") {
                    positive_id(id).map(Self::BotApprovals)
                } else {
                    None
                };
                key.ok_or(Fault::Invalid)
            }
        }
    }

    /// Bot the key belongs to, 0 for engine-wide keys.
    fn bot(self) -> i64 {
        match self {
            Self::BotAi(bot) | Self::BotApprovals(bot) => bot,
            _ => 0,
        }
    }

    fn max_bytes(self) -> usize {
        match self {
            Self::Telemetry | Self::AiDefault | Self::FirstSignIn => MAX_SMALL_BYTES,
            Self::BotAi(_) => MAX_BOT_AI_BYTES,
            Self::BotApprovals(_) => MAX_APPROVALS_BYTES,
            Self::Channels => MAX_ROOMS_BYTES,
        }
    }

    /// `value` in canonical form when it fits this key, else `Invalid`.
    fn validate(self, value: &Value) -> Result<Value, Fault> {
        let text = serde_json::to_string(value).map_err(|_| Fault::Invalid)?;
        if text.len() > self.max_bytes() {
            return Err(Fault::Invalid);
        }
        guard::check(&text)?;
        let canonical = match self {
            Self::Telemetry => Value::Bool(value.as_bool().ok_or(Fault::Invalid)?),
            Self::AiDefault => canonical(&typed::<Provider>(value)?)?,
            Self::FirstSignIn if *value == Value::Bool(true) => Value::Bool(true),
            Self::FirstSignIn => return Err(Fault::Invalid),
            Self::BotAi(_) => {
                let ai: BotAi = typed(value)?;
                let mut seen = HashSet::with_capacity(ai.accounts.len());
                if !valid_model(&ai.model)
                    || ai.accounts.iter().any(|&id| id <= 0 || !seen.insert(id))
                    || (ai.provider == Provider::Echo
                        && (!ai.model.is_empty() || !ai.accounts.is_empty()))
                {
                    return Err(Fault::Invalid);
                }
                canonical(&ai)?
            }
            Self::BotApprovals(_) => canonical(&typed::<Approvals>(value)?)?,
            Self::Channels => {
                let rooms: Rooms = typed(value)?;
                let rooms_ok = [&rooms.slack, &rooms.discord, &rooms.telegram]
                    .into_iter()
                    .flatten()
                    .all(|room| valid_room(room));
                if rooms.sponsor <= 0 || !rooms_ok {
                    return Err(Fault::Invalid);
                }
                canonical(&rooms)?
            }
        };
        Ok(canonical)
    }
}

fn typed<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, Fault> {
    T::deserialize(value).map_err(|_| Fault::Invalid)
}

fn canonical(value: &impl Serialize) -> Result<Value, Fault> {
    serde_json::to_value(value).map_err(|_| Fault::Invalid)
}

/// A positive ID in canonical decimal: no sign, no leading zero.
fn positive_id(text: &str) -> Option<i64> {
    let canonical = !text.is_empty()
        && text.len() <= MAX_ID_DIGITS
        && !text.starts_with('0')
        && text.bytes().all(|byte| byte.is_ascii_digit());
    if !canonical {
        return None;
    }
    text.parse().ok()
}

/// Empty, or 1 to 96 ASCII characters starting with a letter or digit,
/// then letters, digits, and `._:-`.
fn valid_model(model: &str) -> bool {
    model.is_empty()
        || (model.len() <= MAX_MODEL_BYTES
            && model.starts_with(|c: char| c.is_ascii_alphanumeric())
            && model
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte)))
}

/// 1 to 256 bytes without control characters. Platform syntax is checked
/// by the channel that uses the room.
fn valid_room(room: &str) -> bool {
    !room.is_empty() && room.len() <= MAX_ROOM_BYTES && !room.chars().any(char::is_control)
}

/// Stores `value` under `key` on behalf of `device` inside `tx` and appends
/// a `settings_changed` event. With `first_only`, an existing value is kept
/// and nothing is appended. Returns whether the value was written; call
/// [`Events::notify`](crate::events::Events::notify) after commit when it
/// was.
///
/// `Invalid` for an unknown key, a value that does not fit it, or a
/// credential-shaped value; `Unauthorized` unless `device` is an active
/// paired device (`Forbidden` for a node). `channels` may be written only
/// by the sponsor it names (`Forbidden` otherwise), and `bot.<id>.ai` and
/// `bot.<id>.approvals` only for an existing bot. `ai.first_sign_in` is
/// the engine's own and `Invalid` here.
pub async fn put(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    key: &str,
    value: &Value,
    first_only: bool,
) -> Result<bool, Fault> {
    let parsed = Key::parse(key)?;
    if parsed == Key::FirstSignIn {
        return Err(Fault::Invalid);
    }
    let value = parsed.validate(value)?;
    if matches!(parsed, Key::AiDefault | Key::BotAi(_)) {
        lock_ai(tx).await?;
    }
    // The share lock holds off a revocation until `tx` ends.
    let node: bool = sqlx::query_scalar(
        "SELECT kind = 'node' FROM croffle.devices \
         WHERE id = $1 AND revoked_at IS NULL FOR SHARE",
    )
    .bind(device)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Unauthorized)?;
    if node {
        return Err(Fault::Forbidden);
    }
    match parsed {
        Key::Channels if value["sponsor"].as_i64() != Some(device) => {
            return Err(Fault::Forbidden);
        }
        Key::BotAi(bot) | Key::BotApprovals(bot) => {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.bots WHERE id = $1)")
                    .bind(bot)
                    .fetch_one(&mut **tx)
                    .await?;
            if !exists {
                return Err(Fault::Invalid);
            }
        }
        _ => {}
    }
    let sql = if first_only {
        "INSERT INTO croffle.settings (key, value, updated_by) VALUES ($1, $2, $3) \
         ON CONFLICT (key) DO NOTHING"
    } else {
        "INSERT INTO croffle.settings (key, value, updated_by) VALUES ($1, $2, $3) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, \
         updated_by = EXCLUDED.updated_by, updated_at = now()"
    };
    let written = sqlx::query(sql)
        .bind(key)
        .bind(&value)
        .bind(device)
        .execute(&mut **tx)
        .await?
        .rows_affected()
        == 1;
    if written {
        let event = v1::Event {
            kind: EVENT_KIND.to_owned(),
            bot_id: parsed.bot(),
            text: key.to_owned(),
            ..v1::Event::default()
        };
        events::append_in(tx, device, event).await?;
    }
    Ok(written)
}

/// Takes the AI choice lock until `tx` ends. Every [`put`] of `ai.default`
/// or `bot.<id>.ai` takes it first, so once this returns, every earlier
/// write of them has committed and no other transaction writes one before
/// `tx` ends. Lock order: AI account rows (and the `ai.first_sign_in` row
/// of [`mark_first_sign_in`], which no holder of this lock waits for),
/// then this, then the writing device's row, the rows of these keys, and
/// the event log. Under it, read these keys with [`current`]; never lock
/// their rows before it (no [`read_in`] of them).
pub async fn lock_ai(tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(AI_LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Records inside `tx` that an AI account was signed in, unless it was
/// already: no device and no event, like a seed. Returns whether this call
/// stored it, that is whether this is the engine's first sign-in; a
/// concurrent first one holds the row until its transaction ends, and this
/// then stores nothing.
pub async fn mark_first_sign_in(tx: &mut Transaction<'_, Postgres>) -> Result<bool, Fault> {
    let value = Key::FirstSignIn.validate(&Value::Bool(true))?;
    Ok(sqlx::query(
        "INSERT INTO croffle.settings (key, value) VALUES ($1, $2) ON CONFLICT (key) DO NOTHING",
    )
    .bind(FIRST_SIGN_IN)
    .bind(&value)
    .execute(&mut **tx)
    .await?
    .rows_affected()
        == 1)
}

/// The value stored under `key` inside `tx` and the device that wrote it
/// (`None` for a seeded value), without locking the row. Stable until `tx`
/// ends only under [`lock_ai`] for the keys it covers. `Invalid` for an
/// unknown key.
pub async fn current(
    tx: &mut Transaction<'_, Postgres>,
    key: &str,
) -> Result<Option<(Value, Option<i64>)>, Fault> {
    Key::parse(key)?;
    Ok(
        sqlx::query_as("SELECT value, updated_by FROM croffle.settings WHERE key = $1")
            .bind(key)
            .fetch_optional(&mut **tx)
            .await?,
    )
}

/// Stores `provider` as the initial `ai.default` unless a value exists.
/// No device and no event: this bootstraps a fresh database.
pub async fn seed_ai(pool: &PgPool, provider: &str) -> Result<(), Fault> {
    let value = Key::AiDefault.validate(&Value::String(provider.to_owned()))?;
    sqlx::query(
        "INSERT INTO croffle.settings (key, value) VALUES ('ai.default', $1) \
         ON CONFLICT (key) DO NOTHING",
    )
    .bind(&value)
    .execute(pool)
    .await?;
    Ok(())
}

/// The value stored under `key`, if any. `Invalid` for an unknown key.
pub async fn get(pool: &PgPool, key: &str) -> Result<Option<Value>, Fault> {
    Key::parse(key)?;
    Ok(
        sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = $1")
            .bind(key)
            .fetch_optional(pool)
            .await?,
    )
}

/// The effective approvals of `bot`: its stored ones, else every kind of
/// action under `fallback` (the engine's `CROFFLE_APPROVAL_MODE`). Read
/// fresh on each call, so a change applies to the next gated action.
/// `Unavailable` for a stored value that does not parse, so a damaged row
/// never decides an action.
pub async fn approvals(
    pool: &PgPool,
    bot: i64,
    fallback: ApprovalMode,
) -> Result<Approvals, Fault> {
    let stored = get(pool, &approvals_key(bot)).await?;
    effective(stored, fallback)
}

/// The effective approvals of every bot in ID order, as [`approvals`]
/// answers them for each, in one query.
pub async fn every_approvals(
    pool: &PgPool,
    fallback: ApprovalMode,
) -> Result<Vec<(i64, Approvals)>, Fault> {
    let rows: Vec<(i64, Option<Value>)> = sqlx::query_as(
        "SELECT b.id, s.value FROM croffle.bots b \
         LEFT JOIN croffle.settings s ON s.key = 'bot.' || b.id || '.approvals' \
         ORDER BY b.id",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(bot, stored)| Ok((bot, effective(stored, fallback)?)))
        .collect()
}

/// `stored` approvals, else `fallback` for every kind of action;
/// `Unavailable` for a stored value that does not parse.
fn effective(stored: Option<Value>, fallback: ApprovalMode) -> Result<Approvals, Fault> {
    match stored {
        Some(value) => Approvals::deserialize(value).map_err(|_| Fault::Unavailable),
        None => Ok(Approvals::uniform(fallback)),
    }
}

/// The value stored under `key` inside `tx`, locking the row until `tx`
/// ends so a read-modify-write cannot lose a concurrent change. `Invalid`
/// for an unknown key.
pub async fn read_in(
    tx: &mut Transaction<'_, Postgres>,
    key: &str,
) -> Result<Option<Value>, Fault> {
    Key::parse(key)?;
    Ok(
        sqlx::query_scalar("SELECT value FROM croffle.settings WHERE key = $1 FOR UPDATE")
            .bind(key)
            .fetch_optional(&mut **tx)
            .await?,
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_registered_keys_in_canonical_spelling_parse() {
        assert_eq!(Key::parse("telemetry"), Ok(Key::Telemetry));
        assert_eq!(Key::parse("ai.default"), Ok(Key::AiDefault));
        assert_eq!(Key::parse("ai.first_sign_in"), Ok(Key::FirstSignIn));
        assert_eq!(Key::parse("channels"), Ok(Key::Channels));
        assert_eq!(Key::parse("bot.1.ai"), Ok(Key::BotAi(1)));
        assert_eq!(Key::parse(&bot_key(i64::MAX)), Ok(Key::BotAi(i64::MAX)));
        assert_eq!(Key::parse("bot.1.approvals"), Ok(Key::BotApprovals(1)));
        assert_eq!(
            Key::parse(&approvals_key(i64::MAX)),
            Ok(Key::BotApprovals(i64::MAX))
        );
        for bad in [
            "",
            "Telemetry",
            "telemetry ",
            "ai",
            "ai.default.x",
            "bot.0.ai",
            "bot.01.ai",
            "bot.-1.ai",
            "bot.+1.ai",
            "bot..ai",
            "bot.1.ai.x",
            "bot.1",
            "bot.9223372036854775808.ai",
            "bot.x.ai",
            "bot.0.approvals",
            "bot.01.approvals",
            "bot.-1.approvals",
            "bot..approvals",
            "bot.1.approvals.x",
            "bot.1.Approvals",
            "bot.1.approval",
            "bot.1.approvals.ai",
            "bot.approvals",
            "unknown",
        ] {
            assert_eq!(Key::parse(bad), Err(Fault::Invalid), "{bad:?}");
        }
    }

    #[test]
    fn values_must_fit_their_key() {
        let ok = |key: Key, value: Value| {
            assert_eq!(key.validate(&value), Ok(value.clone()), "{value}");
        };
        let bad = |key: Key, value: Value| {
            assert_eq!(key.validate(&value), Err(Fault::Invalid), "{value}");
        };
        ok(Key::Telemetry, json!(true));
        ok(Key::Telemetry, json!(false));
        for value in [json!(null), json!(1), json!("true"), json!({})] {
            bad(Key::Telemetry, value);
        }
        for provider in ["echo", "codex", "claude"] {
            ok(Key::AiDefault, json!(provider));
        }
        for value in [json!("Echo"), json!("openai"), json!(""), json!(null)] {
            bad(Key::AiDefault, value);
        }
        ok(Key::FirstSignIn, json!(true));
        for value in [json!(false), json!(null), json!("true"), json!(1)] {
            bad(Key::FirstSignIn, value);
        }

        let bot = Key::BotAi(1);
        ok(
            bot,
            json!({"provider": "echo", "model": "", "accounts": []}),
        );
        ok(
            bot,
            json!({"provider": "codex", "model": "gpt-5.1-codex:x_y", "accounts": [3, 1, 2]}),
        );
        ok(
            bot,
            json!({"provider": "claude", "model": "", "accounts": (1..=500).collect::<Vec<i64>>()}),
        );
        ok(
            bot,
            json!({"provider": "claude", "model": "m".repeat(MAX_MODEL_BYTES), "accounts": []}),
        );
        for value in [
            json!({"provider": "echo", "model": "x", "accounts": []}),
            json!({"provider": "echo", "model": "", "accounts": [1]}),
            json!({"provider": "codex", "model": "", "accounts": [1, 1]}),
            json!({"provider": "codex", "model": "", "accounts": [0]}),
            json!({"provider": "codex", "model": "", "accounts": [-4]}),
            json!({"provider": "codex", "model": "", "accounts": [1.5]}),
            json!({"provider": "codex", "model": "-x", "accounts": []}),
            json!({"provider": "codex", "model": "a b", "accounts": []}),
            json!({"provider": "codex", "model": "a/b", "accounts": []}),
            json!({"provider": "codex", "model": "m".repeat(MAX_MODEL_BYTES + 1), "accounts": []}),
            json!({"provider": "codex", "model": ""}),
            json!({"provider": "codex", "model": "", "accounts": [], "token": "x"}),
            json!({"provider": "codex", "model": "", "accounts": (1..=5000).collect::<Vec<i64>>()}),
            json!({"provider": "gemini", "model": "", "accounts": []}),
            json!("codex"),
        ] {
            bad(bot, value);
        }

        let approvals = Key::BotApprovals(1);
        let all = |mode: &str| {
            json!({
                "commands": mode, "computer": mode, "channels": mode, "soul": mode,
                "skills": mode, "schedules": mode, "bots": mode,
            })
        };
        ok(approvals, all("auto"));
        ok(approvals, all("manual"));
        assert_eq!(
            canonical(&Approvals::uniform(ApprovalMode::Manual)).expect("serializes"),
            all("manual")
        );
        let mut mixed = all("auto");
        mixed["computer"] = json!("manual");
        mixed["bots"] = json!("manual");
        ok(approvals, mixed);
        let largest = serde_json::to_string(&all("manual")).expect("serializes");
        // `jsonb` adds a space after each `:` and `,`.
        assert!(largest.len() + 13 <= MAX_APPROVALS_BYTES, "{largest}");
        for field in [
            "commands",
            "computer",
            "channels",
            "soul",
            "skills",
            "schedules",
            "bots",
        ] {
            let mut missing = all("auto");
            missing.as_object_mut().expect("object").remove(field);
            bad(approvals, missing);
            for value in [
                json!(null),
                json!("Auto"),
                json!("MANUAL"),
                json!(""),
                json!("ask"),
                json!(true),
                json!(1),
                json!({}),
            ] {
                let mut wrong = all("auto");
                wrong[field] = value;
                bad(approvals, wrong);
            }
        }
        let mut extra = all("auto");
        extra["documents"] = json!("auto");
        for value in [
            extra,
            json!({}),
            json!(null),
            json!("auto"),
            json!([]),
            json!({"approvals": all("auto")}),
        ] {
            bad(approvals, value);
        }

        ok(
            Key::Channels,
            json!({"sponsor": 4, "slack": "C0123", "discord": null, "telegram": "-1001"}),
        );
        ok(
            Key::Channels,
            json!({"sponsor": 4, "slack": null, "discord": "x".repeat(MAX_ROOM_BYTES), "telegram": null}),
        );
        for value in [
            json!({"sponsor": 0, "slack": null, "discord": null, "telegram": null}),
            json!({"sponsor": "4", "slack": null, "discord": null, "telegram": null}),
            json!({"sponsor": 4, "discord": null, "telegram": null}),
            json!({"sponsor": 4, "slack": "", "discord": null, "telegram": null}),
            json!({"sponsor": 4, "slack": "a\nb", "discord": null, "telegram": null}),
            json!({"sponsor": 4, "slack": 5, "discord": null, "telegram": null}),
            json!({"sponsor": 4, "slack": "x".repeat(MAX_ROOM_BYTES + 1), "discord": null, "telegram": null}),
            json!({"sponsor": 4, "slack": null, "discord": null, "telegram": null, "token": "x"}),
        ] {
            bad(Key::Channels, value);
        }
    }
}
