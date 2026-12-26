//! One server at a time. The guild list gives the bot's base permissions,
//! not what it can read in each channel. Apply the channel's overwrites
//! before returning even its name. No message or thread is fetched here.

use std::collections::BTreeMap;

use reqwest::Method;
use serde_json::Value;
use tokio::time::timeout;

use super::{LOOKUP, Link, forum, link, regular};
use crate::channels::directory::{LIMIT, Page, Room};
use crate::channels::registry::{Connection, Secrets};
use crate::{Fault, outbound};

const ADMINISTRATOR: u64 = 1 << 3;
const VIEW_CHANNEL: u64 = 1 << 10;
const READ_MESSAGE_HISTORY: u64 = 1 << 16;
const CONNECT: u64 = 1 << 20;
const CHANNEL_OBFUSCATED: u64 = 1 << 17;

/// `d:guild:channel` resumes after a channel of that guild. A zero channel
/// continues with the next guild, also after a completely filtered page.
/// Never use a supplied guild ID as a path: ask for membership again.
pub(crate) async fn directory(
    c: &Connection,
    s: &Secrets,
    cursor: Option<&str>,
) -> Result<Page, Fault> {
    let (guild, channel) = match cursor {
        None => (0, 0),
        Some(cursor) => {
            let (guild, channel) = cursor
                .strip_prefix("d:")
                .and_then(|rest| rest.split_once(':'))
                .ok_or(Fault::Invalid)?;
            let guild = number(guild).filter(|n| *n != 0).ok_or(Fault::Invalid)?;
            (guild, number(channel).ok_or(Fault::Invalid)?)
        }
    };
    if number(&c.identity).is_none_or(|id| id == 0) {
        return Err(Fault::Unavailable);
    }
    let link = link(s)?;
    // Guilds, channels, and at most one member lookup. Each response also
    // has outbound's byte limit, including the unpaged channel list.
    timeout(LOOKUP * 3, browse(&link, c, guild, channel))
        .await
        .map_err(|_| Fault::Unavailable)?
}

/// Canonical decimal IDs only: a different spelling could miss a block or
/// a permission overwrite. Zero is reserved for the pagination boundary.
fn number(value: &str) -> Option<u64> {
    if value.starts_with('+') || (value.starts_with('0') && value != "0") {
        return None;
    }
    value.parse().ok()
}

fn key(object: &Value) -> Option<(&str, u64)> {
    let id = object["id"].as_str()?;
    Some((id, number(id).filter(|n| *n != 0)?))
}

async fn browse(link: &Link, c: &Connection, from: u64, channel: u64) -> Result<Page, Fault> {
    let after = if channel == 0 { from } else { from - 1 };
    let request = link
        .request(Method::GET, &["users", "@me", "guilds"])?
        .query(&[("limit", 2), ("after", after)]);
    let guilds = outbound::json(request).await?;
    let guilds = guilds.as_array().ok_or(Fault::Unavailable)?;
    let Some(current) = guilds.first() else {
        return Ok(Page::default());
    };
    let (guild, id) = key(current)
        .filter(|(_, id)| *id > after)
        .ok_or(Fault::Unavailable)?;
    let mut page = Page::default();
    if let Some(next) = guilds.get(1) {
        if guilds.len() > 2 || key(next).is_none_or(|(_, next)| next <= id) {
            return Err(Fault::Unavailable);
        }
        page.next_cursor = Some(format!("d:{id}:0"));
    }
    // If the bot has left the server, don't apply its cursor to the next.
    let start = if id == from { channel } else { 0 };
    let base = current["permissions"]
        .as_str()
        .and_then(number)
        .ok_or(Fault::Unavailable)?;
    let server = name(current);
    let found = link
        .call(Method::GET, &["guilds", guild, "channels"], None)
        .await?;
    let mut rooms = BTreeMap::new();
    for room in found.as_array().ok_or(Fault::Unavailable)? {
        if !room["type"].as_u64().is_some_and(regular) || forum(room) {
            continue;
        }
        let Some((channel, key)) = key(room) else {
            page.partial = true;
            continue;
        };
        if key <= start || room["guild_id"] != guild {
            continue;
        }
        if c.config.allows_room(channel) {
            rooms.insert(key, (channel, room));
        }
    }
    let mut roles = None;
    for (channel, room) in rooms.into_values() {
        if room.get("flags").is_some_and(|flags| {
            flags
                .as_u64()
                .is_none_or(|bits| bits & CHANNEL_OBFUSCATED != 0)
        }) {
            continue;
        }
        if base & ADMINISTRATOR == 0 {
            let Some(overwrites) = room["permission_overwrites"].as_array() else {
                page.partial = true;
                continue;
            };
            // The guild's own role is @everyone. Only another role's
            // overwrite can require the bot's list of role IDs.
            if roles.is_none()
                && overwrites
                    .iter()
                    .any(|o| o["type"] == 0 && o["id"] != guild)
            {
                let assigned = link.member(guild, &c.identity).await?;
                if assigned.iter().any(|role| role.starts_with('0')) {
                    return Err(Fault::Unavailable);
                }
                roles = Some(assigned);
            }
            let roles = roles.as_deref().unwrap_or_default();
            let Some(bits) = effective(base, guild, &c.identity, roles, overwrites) else {
                page.partial = true;
                continue;
            };
            let mut required = VIEW_CHANNEL | READ_MESSAGE_HISTORY;
            if matches!(room["type"].as_u64(), Some(2 | 13)) {
                required |= CONNECT;
            }
            if bits & required != required {
                continue;
            }
        }
        let Some(name) = name(room) else {
            page.partial = true;
            continue;
        };
        if page.channels.len() == LIMIT {
            page.next_cursor = Some(format!("d:{guild}:{}", page.channels[LIMIT - 1].channel));
            break;
        }
        page.channels.push(Room {
            channel: channel.to_owned(),
            name: name.to_owned(),
            server: server.map(str::to_owned),
        });
    }
    Ok(page)
}

/// Both names have at most 100 characters. Bound them before duplicating
/// the guild name for each room; the common directory guards their content.
fn name(value: &Value) -> Option<&str> {
    value["name"].as_str().filter(|s| s.len() <= 400)
}

/// Discord applies @everyone, all the bot's roles together, then the bot
/// itself. An allow wins over a deny within each step, not across steps.
fn effective(
    base: u64,
    guild: &str,
    bot: &str,
    roles: &[String],
    overwrites: &[Value],
) -> Option<u64> {
    let mut changes = [(0_u64, 0_u64); 3];
    for overwrite in overwrites {
        let (who, _) = key(overwrite)?;
        let step = match overwrite["type"].as_u64()? {
            0 if who == guild => 0,
            0 if roles.iter().any(|role| role == who) => 1,
            1 if who == bot => 2,
            0 | 1 => continue,
            _ => return None,
        };
        changes[step].0 |= number(overwrite["deny"].as_str()?)?;
        changes[step].1 |= number(overwrite["allow"].as_str()?)?;
    }
    let mut bits = base;
    for (deny, allow) in changes {
        bits = (bits & !deny) | allow;
    }
    Some(bits)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use url::Url;

    use super::super::tests::{BOT, Mock, ROLE, ROOM, connection, mock, open, secrets};
    use super::*;
    use crate::channels::discord::TEST_API;

    const FIRST: &str = "GET /users/@me/guilds?limit=2&after=0";
    const CHANNELS: &str = "GET /guilds/10/channels";

    async fn list(c: &Connection, api: &Url, cursor: Option<&str>) -> Result<Page, Fault> {
        TEST_API
            .scope(api.clone(), directory(c, &secrets(), cursor))
            .await
    }

    fn guild(id: &str) -> Value {
        json!({"id":id, "name":"Workspace", "permissions":"66560"})
    }

    fn room(id: &str, kind: u64, overwrites: Value) -> Value {
        json!({
            "id":id, "guild_id":"10", "name":"chat", "type":kind,
            "permission_overwrites":overwrites
        })
    }

    fn member(mock: &Mock, roles: Value) {
        mock.answer(
            &format!("GET /guilds/10/members/{BOT}"),
            200,
            json!({"user":{"id":BOT}, "roles":roles}),
        );
    }

    fn ids(page: &Page) -> Vec<&str> {
        page.channels.iter().map(|r| r.channel.as_str()).collect()
    }

    #[tokio::test]
    async fn the_directory_checks_the_bots_effective_permissions() {
        let (mock, api) = mock().await;
        mock.answer(FIRST, 200, json!([guild("10")]));
        member(&mock, json!([ROLE, "71"]));
        let everyone = json!({"id":"10","type":0,"deny":"1024","allow":"0"});
        let deny = json!({"id":"71","type":0,"deny":"1024","allow":"0"});
        let allow = json!({"id":ROLE,"type":0,"deny":"0","allow":"1024"});
        let hidden = json!({"id":BOT,"type":1,"deny":"65536","allow":"0"});
        let connect = json!({"id":BOT,"type":1,"deny":"0","allow":"1048576"});
        let other = json!({"id":"72","type":0,"deny":"0","allow":"1024"});
        mock.answer(
            CHANNELS,
            200,
            json!([
                room("102", 5, json!([allow, deny, everyone])),
                room("103", 0, json!([hidden, allow])),
                room("104", 0, json!([everyone, other])),
                room("105", 0, json!([deny])),
                room("106", 2, json!([])),
                room("107", 2, json!([connect])),
                room("108", 13, json!([])),
                room(ROOM, 0, json!([])),
                room("101", 0, json!([])),
            ]),
        );
        let page = list(&open(), &api, None).await.expect("directory");
        assert_eq!(ids(&page), [ROOM, "102", "107"]);
        assert_eq!(page.channels[0].server.as_deref(), Some("Workspace"));
        assert_eq!(page.channels[0].name, "chat");
        assert_eq!(page.next_cursor, None);
        assert_eq!(
            mock.names(),
            [FIRST, CHANNELS, "GET /guilds/10/members/900"]
        );
        let page = list(&connection(), &api, None).await.expect("listed only");
        assert_eq!(ids(&page), [ROOM]);
        assert_eq!(mock.names(), [FIRST, CHANNELS]);
    }

    #[tokio::test]
    async fn administrator_bypasses_overwrites_but_not_connection_policy() {
        let (mock, api) = mock().await;
        mock.answer(FIRST, 200, json!([{"id":"10","permissions":"8"}]));
        let deny = json!({"id":ROLE, "type":0, "deny":"1024", "allow":"0"});
        mock.answer(
            CHANNELS,
            200,
            json!([room(ROOM, 0, json!([deny])), room("101", 0, json!([]))]),
        );
        let page = list(&open(), &api, None).await.expect("directory");
        assert_eq!(ids(&page), [ROOM]);
        assert_eq!(mock.names(), [FIRST, CHANNELS]);
    }

    #[tokio::test]
    async fn unverified_rooms_and_non_message_channels_are_not_listed() {
        let (mock, api) = mock().await;
        mock.answer(FIRST, 200, json!([guild("10")]));
        let mut found: Vec<_> = [1, 3, 4, 10, 11, 12, 15, 16]
            .into_iter()
            .map(|kind| room(&kind.to_string(), kind, json!([])))
            .collect();
        found.push(room("102", 0, Value::Null));
        found.push(room("103", 0, json!([{"type":1,"id":BOT,"deny":"bad"}])));
        found.push(room("0101", 0, json!([])));
        let mut wrong = room("104", 0, json!([]));
        wrong["guild_id"] = json!("11");
        found.push(wrong);
        found.push(room(ROOM, 0, json!([])));
        mock.answer(CHANNELS, 200, Value::Array(found));
        let page = list(&open(), &api, None).await.expect("directory");
        assert_eq!(ids(&page), [ROOM]);
        assert!(page.partial);
    }

    #[tokio::test]
    async fn pagination_resumes_within_a_server_and_past_a_filtered_server() {
        let (mock, api) = mock().await;
        let servers = json!([guild("10"), guild("20")]);
        mock.answer(FIRST, 200, servers.clone());
        mock.answer("GET /users/@me/guilds?limit=2&after=9", 200, servers);
        let found: Vec<_> = (0..=LIMIT)
            .rev()
            .map(|i| room(&(200 + i).to_string(), 0, json!([])))
            .collect();
        mock.answer(CHANNELS, 200, Value::Array(found));
        mock.answer(
            "GET /users/@me/guilds?limit=2&after=10",
            200,
            json!([guild("20"), guild("30")]),
        );
        mock.answer(
            "GET /guilds/20/channels",
            200,
            json!([{"id":"101","guild_id":"20","type":0,"name":"blocked"}]),
        );
        mock.answer(
            "GET /users/@me/guilds?limit=2&after=20",
            200,
            json!([guild("30")]),
        );
        mock.answer(
            "GET /guilds/30/channels",
            200,
            json!([{"id":ROOM,"guild_id":"30","type":0,"name":"end","permission_overwrites":[]}]),
        );
        let c = open();
        let first = list(&c, &api, None).await.expect("first page");
        let expected: Vec<_> = (200..200 + LIMIT).map(|i| i.to_string()).collect();
        assert_eq!(ids(&first), expected);
        let mut cursor = first.next_cursor;
        for expected in [
            vec![(200 + LIMIT).to_string()],
            vec![],
            vec![ROOM.to_owned()],
        ] {
            let next = cursor.as_deref().expect("continuation");
            let page = list(&c, &api, Some(next)).await.expect("page");
            assert_eq!(ids(&page), expected);
            cursor = page.next_cursor;
        }
        assert!(cursor.is_none());
    }

    #[tokio::test]
    async fn bad_cursors_are_refused_and_failures_never_widen_visibility() {
        let (mock, api) = mock().await;
        for cursor in [
            "", "d:0:1", "d:1:01", "d:1:-1", "d:1:2:3", "d:../1:2", "1:2",
        ] {
            let result = list(&open(), &api, Some(cursor)).await;
            assert_eq!(result.err(), Some(Fault::Invalid));
        }
        assert!(mock.names().is_empty());
        mock.answer(FIRST, 429, json!({"retry_after":1}));
        mock.answer(FIRST, 200, json!([guild("10")]));
        let deny = json!({"id":ROLE,"type":0,"deny":"1024","allow":"0"});
        mock.answer(CHANNELS, 200, json!([room(ROOM, 0, json!([deny]))]));
        member(&mock, json!([null]));
        let result = list(&open(), &api, None).await;
        assert_eq!(result.err(), Some(Fault::Limited));
        assert_eq!(mock.names(), [FIRST]);
        let result = list(&open(), &api, None).await;
        assert_eq!(result.err(), Some(Fault::Unavailable));
    }
}
