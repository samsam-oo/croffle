//! Channel discovery for a bot in the app, including its answering bot.
//! The caller checks the bot's grants. Discovery adds hints to the configured
//! reach; it grants nothing, and no provider response is stored or logged.

mod activity;

use std::collections::HashMap;
use std::time::Duration;

use crate::db::PgPool;
use serde_json::{Value, json};
use tokio::time::timeout;

use super::registry::{self, Connection, Secrets};
use super::{MAX_CURSOR_BYTES, discord, slack};
use crate::ai::catalog::invisible;
use crate::{Fault, guard};

/// Most live rooms per page, apart from configured and recently seen rooms.
pub(crate) const LIMIT: usize = 30;
/// Bound the whole page, including all requests needed to verify access.
const TIMEOUT: Duration = Duration::from_secs(20);
/// Budget per name, escaped, so even a full page leaves room for policy.
const MAX_NAME_BYTES: usize = 192;

pub(crate) struct Room {
    pub(crate) channel: String,
    pub(crate) name: String,
    pub(crate) server: Option<String>,
}

#[derive(Default)]
pub(crate) struct Page {
    pub(crate) channels: Vec<Room>,
    pub(crate) next_cursor: Option<String>,
    pub(crate) partial: bool,
}

/// With `answering` the bot may see rooms from retained messages; with only
/// history it gets hints from retained bot posts, not other people's text.
pub(crate) async fn recent(
    pool: &PgPool,
    c: &Connection,
    answering: bool,
) -> Result<Vec<String>, Fault> {
    registry::current(pool, c).await?;
    let rooms = activity::rooms(pool, c, answering).await?;
    registry::current(pool, c).await?;
    Ok(rooms)
}

/// With history, ask the provider for one page. A provider missing a listing
/// scope can still read a known room. Never turn a local refusal or revision
/// change into such a partial result, even if the provider failed too.
pub(crate) async fn browse(
    pool: &PgPool,
    c: &Connection,
    cursor: Option<&str>,
) -> Result<(Page, Option<Fault>), Fault> {
    registry::current(pool, c).await?;
    let result = timeout(TIMEOUT, fetch(pool, c, cursor))
        .await
        .unwrap_or(Err(Fault::Unavailable));
    registry::current(pool, c).await?;
    match result {
        Ok(page) => Ok((page, None)),
        Err(error @ (Fault::Forbidden | Fault::Limited | Fault::Unavailable)) => {
            let page = Page {
                partial: true,
                ..Page::default()
            };
            Ok((page, Some(error)))
        }
        Err(error) => Err(error),
    }
}

async fn fetch(pool: &PgPool, c: &Connection, cursor: Option<&str>) -> Result<Page, Fault> {
    let secrets = registry::secrets(pool, c)?;
    let valid_cursor = |value: &str| {
        (1..=MAX_CURSOR_BYTES).contains(&value.len())
            && value.bytes().all(|b| b.is_ascii_graphic())
            && safe(value, &secrets)
    };
    if cursor.is_some_and(|value| !valid_cursor(value)) {
        return Err(Fault::Invalid);
    }
    let mut page = match c.config.provider.as_str() {
        "discord" => discord::directory(c, &secrets, cursor).await?,
        "slack" => slack::directory(c, &secrets, cursor).await?,
        _ => return Err(Fault::Invalid),
    };
    if let Some(next) = page.next_cursor.as_deref()
        && (!valid_cursor(next) || Some(next) == cursor)
    {
        page.next_cursor = None;
        page.partial = true;
    }
    for room in &mut page.channels {
        if !label(&room.name, &secrets) {
            room.name.clear();
            page.partial = true;
        }
        if room.server.as_deref().is_some_and(|s| !label(s, &secrets)) {
            room.server = None;
            page.partial = true;
        }
    }
    Ok(page)
}

/// Check whole values before returning them. Even a short or unusual token
/// missed by the credential heuristic must not be echoed by the provider.
fn safe(value: &str, secrets: &Secrets) -> bool {
    !value.contains(&secrets.token)
        && (secrets.app_token.is_empty() || !value.contains(&secrets.app_token))
        && guard::check(value).is_ok()
}

fn label(value: &str, secrets: &Secrets) -> bool {
    value.len() <= MAX_NAME_BYTES
        && !value.trim().is_empty()
        && !value.chars().any(invisible)
        && value.len() + value.matches(['"', '\\']).count() <= MAX_NAME_BYTES
        && safe(value, secrets)
}

/// Merge by room within this connection only. Put recently active rooms
/// first, in recency order, even when also configured or on the live page.
pub(crate) fn append(
    channels: &mut Vec<Value>,
    c: &Connection,
    recent: &[String],
    listed: &mut [Room],
) {
    let mut seen = HashMap::with_capacity(recent.len() + listed.len());
    for channel in recent {
        seen.insert(channel.as_str(), channels.len());
        channels.push(json!({"connection_id": c.id, "channel": channel, "recent_activity": true}));
    }
    for room in listed {
        let index = *seen.entry(room.channel.as_str()).or_insert_with(|| {
            let index = channels.len();
            channels.push(json!({"connection_id": c.id, "channel": room.channel}));
            index
        });
        if !room.name.is_empty() {
            channels[index]["name"] = std::mem::take(&mut room.name).into();
        }
        if let Some(server) = room.server.take() {
            channels[index]["server"] = server.into();
        }
    }
    // The registry checks these lists for uniqueness and allowed overrides.
    let add = |channel: &String| {
        if !seen.contains_key(channel.as_str()) {
            channels.push(json!({"connection_id": c.id, "channel": channel}));
        }
    };
    if c.config.all_rooms {
        c.config.overrides.keys().for_each(add);
    } else {
        c.config.rooms.iter().for_each(add);
    }
}
