//! Delivery policy is per pairing, not an Inbox filter. A foreground view
//! wins even over an explicit `always`; reading on a different device does
//! not change this pairing's choice.
//!
//! `POST /api/inbox/alerts` takes one change at a time:
//!
//! - this pairing's categories (`important`, `replies`, `scheduled`), a chat
//!   override (`chat`, `mode`), or its first choice (`legacy`);
//! - `{"phone_after":1|3|5|10}`, one choice for the whole workspace: how many
//!   minutes without input at a computer until phones are alerted again;
//! - `{"tab","view"}`, a foreground view, renewed while it lasts;
//! - `{"input_ms_ago":0..=60000,"view":…|null,"computer":bool}`, real input
//!   that long ago, in `view` if it was made there. `computer` is only for one
//!   whose own notifications are on. See module `hold` for its effect;
//! - `{"language":"en"|"ko"}`, the language of the app on this device, in
//!   which its alerts and Inbox are written. English until it is reported.
//!
//! The last three answer `{"ok":true}`, the others and `GET` the preferences
//! with `phone_after`.

use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Deserializer, Serialize};

use super::{Language, hold};
use crate::Fault;
use crate::api::{device, read_json, respond};
use crate::http::{self, AppState};

#[derive(Serialize, sqlx::FromRow)]
struct Preferences {
    important: bool,
    replies: bool,
    scheduled: bool,
    chats: serde_json::Value,
    phone_after: i16,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Change {
    View {
        tab: String,
        #[serde(deserialize_with = "Option::deserialize")]
        view: Option<String>,
    },
    Initialize {
        legacy: bool,
    },
    Chat {
        chat: String,
        mode: Mode,
    },
    Input {
        input_ms_ago: u32,
        /// Required: only input in no view of the app is `null`.
        #[serde(deserialize_with = "Option::deserialize")]
        view: Option<String>,
        computer: bool,
    },
    Phones {
        phone_after: i16,
    },
    Language {
        language: Language,
    },
    Categories {
        #[serde(default, deserialize_with = "boolean")]
        important: Option<bool>,
        #[serde(default, deserialize_with = "boolean")]
        replies: Option<bool>,
        #[serde(default, deserialize_with = "boolean")]
        scheduled: Option<bool>,
    },
}

/// Omitted means leave unchanged; `null` is not a choice.
fn boolean<'de, D: Deserializer<'de>>(de: D) -> Result<Option<bool>, D::Error> {
    bool::deserialize(de).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Default,
    Always,
    Muted,
}

#[derive(Clone, Copy, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub(super) enum Category {
    Important,
    Replies,
    Scheduled,
    /// New in a friend or group chat. No choice of categories covers it, so it
    /// alerts unless its chat is muted.
    Posts,
}

/// What an alert is about, as far as any policy looks at it.
#[derive(sqlx::FromRow)]
pub(super) struct Topic {
    /// None for what must not name its chat, as a channel's.
    pub(super) chat: Option<String>,
    pub(super) category: Category,
    /// When it happened, on the database clock.
    pub(super) at_ms: i64,
}

/// Whether device `d` wants alerts of `$category` in `$chat`.
macro_rules! wants {
    ($chat:literal, $category:literal) => {
        concat!(
            "coalesce((d.alert_chats ->> ",
            $chat,
            ") = 'always', CASE ",
            $category,
            " WHEN 'important' THEN d.alert_important \
              WHEN 'scheduled' THEN d.alert_scheduled \
              WHEN 'posts' THEN true ELSE d.alert_replies END)"
        )
    };
}
pub(super) use wants;

pub(super) async fn allows(pool: &PgPool, device: i64, topic: &Topic) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT FROM croffle.devices d WHERE d.id = $1 AND ",
        wants!("$2::text", "$3::text"),
        " AND NOT EXISTS (SELECT FROM croffle.alert_views v \
             WHERE v.device_id = d.id AND v.expires_at > now() AND v.view IN ('inbox', $2)))",
    ))
    .bind(device)
    .bind(topic.chat.as_deref())
    .bind(topic.category)
    .fetch_one(pool)
    .await?)
}

fn valid_chat(key: &str) -> bool {
    if let Some(id) = key.strip_prefix("chat:") {
        return !id.starts_with('0')
            && id.bytes().all(|b| b.is_ascii_digit())
            && id.parse::<i64>().is_ok();
    }
    key.strip_prefix("room:").is_some_and(|id| {
        id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn valid_view(key: &str) -> bool {
    key == "inbox" || valid_chat(key)
}

/// How long a view counts without another report.
macro_rules! lease {
    () => {
        "interval '45 seconds'"
    };
}

async fn foreground(
    pool: &PgPool,
    device: i64,
    tab: &str,
    view: Option<&str>,
) -> Result<(), Fault> {
    if !(1..=64).contains(&tab.len())
        || !tab.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || view.is_some_and(|key| !valid_view(key))
    {
        return Err(Fault::Invalid);
    }
    if let Some(view) = view {
        sqlx::query(concat!(
            "WITH expired AS (DELETE FROM croffle.alert_views \
                 WHERE device_id = $1 AND tab <> $2 AND expires_at <= now()) \
             INSERT INTO croffle.alert_views (device_id, tab, view, expires_at) \
             SELECT id, $2, $3, now() + ",
            lease!(),
            " FROM croffle.devices WHERE id = $1 \
             ON CONFLICT (workspace_id, device_id, tab) DO UPDATE \
             SET view = EXCLUDED.view, expires_at = EXCLUDED.expires_at",
        ))
        .bind(device)
        .bind(tab)
        .bind(view)
        .execute(pool)
        .await?;
    } else {
        sqlx::query("DELETE FROM croffle.alert_views WHERE device_id = $1 AND tab = $2")
            .bind(device)
            .bind(tab)
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Ends what phones showed when their last connection closed, `ago` ms before
/// now. An app that goes to the background closes it at once, but is suspended
/// before it can say that nobody looks at the chat any more.
pub(super) async fn left(pool: &PgPool, devices: &[i64], ago: &[i64]) -> Result<(), Fault> {
    sqlx::query(concat!(
        "DELETE FROM croffle.alert_views v \
         USING unnest($1::bigint[], $2::bigint[]) AS s (device, ago) \
         WHERE v.device_id = s.device \
             AND v.expires_at <= now() - ago * interval '1 millisecond' + ",
        lease!(),
        " AND EXISTS (SELECT FROM croffle.notifications n \
             WHERE n.device_id = v.device_id AND n.push_only)"
    ))
    .bind(devices)
    .bind(ago)
    .execute(pool)
    .await?;
    Ok(())
}

async fn preferences(pool: &PgPool, device: i64) -> Result<Response, Fault> {
    let preferences: Preferences = sqlx::query_as(
        "SELECT alert_important AS important, alert_replies AS replies, \
                alert_scheduled AS scheduled, alert_chats AS chats, \
                (SELECT after_minutes FROM croffle.phone_alerts) AS phone_after \
         FROM croffle.devices WHERE id = $1",
    )
    .bind(device)
    .fetch_optional(pool)
    .await?
    .ok_or(Fault::Unauthorized)?;
    Ok(respond(StatusCode::OK, &preferences))
}

async fn apply(pool: &PgPool, device: i64, change: Change) -> Result<Response, Fault> {
    match change {
        Change::View { tab, view } => {
            foreground(pool, device, &tab, view.as_deref()).await?;
            return Ok(http::json(StatusCode::OK, r#"{"ok":true}"#));
        }
        Change::Input {
            input_ms_ago,
            view,
            computer,
        } => {
            if view.as_deref().is_some_and(|key| !valid_view(key)) {
                return Err(Fault::Invalid);
            }
            hold::input(pool, device, input_ms_ago, view.as_deref(), computer).await?;
            return Ok(http::json(StatusCode::OK, r#"{"ok":true}"#));
        }
        Change::Language { language } => {
            language.set(pool, device).await?;
            return Ok(http::json(StatusCode::OK, r#"{"ok":true}"#));
        }
        Change::Phones { phone_after } => {
            if !matches!(phone_after, 1 | 3 | 5 | 10) {
                return Err(Fault::Invalid);
            }
            sqlx::query("UPDATE croffle.phone_alerts SET after_minutes = $1")
                .bind(phone_after)
                .execute(pool)
                .await?;
        }
        Change::Initialize { legacy } => {
            sqlx::query(
                "UPDATE croffle.devices SET alert_configured = true, \
                 alert_replies = $2, alert_scheduled = $2 WHERE id = $1 AND NOT alert_configured",
            )
            .bind(device)
            .bind(legacy)
            .execute(pool)
            .await?;
        }
        Change::Chat { chat, mode } => {
            if !valid_chat(&chat) {
                return Err(Fault::Invalid);
            }
            let mode = match mode {
                Mode::Default => None,
                Mode::Always => Some("always"),
                Mode::Muted => Some("muted"),
            };
            let updated = sqlx::query(
                "UPDATE croffle.devices SET alert_chats = CASE WHEN $3::text IS NULL \
                     THEN alert_chats - $2::text ELSE alert_chats || jsonb_build_object($2, $3) END \
                 WHERE id = $1 AND ($3 IS NULL OR alert_chats ? $2 OR \
                     (SELECT count(*) FROM jsonb_object_keys(alert_chats)) < 4096)",
            )
            .bind(device)
            .bind(chat)
            .bind(mode)
            .execute(pool)
            .await?;
            if updated.rows_affected() == 0 {
                return Err(Fault::Limited);
            }
        }
        Change::Categories {
            important,
            replies,
            scheduled,
        } => {
            if important.is_none() && replies.is_none() && scheduled.is_none() {
                return Err(Fault::Invalid);
            }
            sqlx::query(
                "UPDATE croffle.devices SET alert_configured = true, \
                 alert_important = coalesce($2, alert_important), \
                 alert_replies = coalesce($3, alert_replies), \
                 alert_scheduled = coalesce($4, alert_scheduled) WHERE id = $1",
            )
            .bind(device)
            .bind(important)
            .bind(replies)
            .bind(scheduled)
            .execute(pool)
            .await?;
        }
    }
    preferences(pool, device).await
}

/// `GET /api/inbox/alerts`.
pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let device = match device(&state, &headers).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    preferences(&state.pool, device)
        .await
        .unwrap_or_else(http::fault)
}

/// `POST /api/inbox/alerts`.
pub(crate) async fn set(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let change = match read_json(request).await {
        Ok(change) => change,
        Err(response) => return response,
    };
    apply(&state.pool, device, change)
        .await
        .unwrap_or_else(http::fault)
}
