//! One page of channels the connected bot belongs to. `users.conversations`
//! with no `user` lists that membership, not the workspace's public directory.
//! In particular, Slack normally omits `is_member` from these results.

use serde_json::Value;

use super::{api, channel_id, ok, string};
use crate::channels::directory::{LIMIT, Page, Room};
use crate::channels::registry::{Connection, Secrets};
use crate::{Fault, guard};

/// Slack cursors are opaque, typically padded base64. Keep the padding and
/// let the form encoder escape it; Slack decides whether a cursor expired.
fn valid_cursor(value: &str) -> bool {
    let data = value.trim_end_matches('=');
    !data.is_empty()
        && value.len() <= 256
        && value.len() - data.len() <= 2
        && data
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_'))
        && guard::check(value).is_ok()
}

/// Slack may filter by scope itself, or refuse the mixed request. In the
/// latter case ask for just the kind Slack says the token can list.
fn narrower(reply: &Value) -> Option<&'static str> {
    if reply.get("ok") != Some(&Value::Bool(false))
        || !matches!(
            string(reply, "error"),
            Some("missing_scope" | "invalid_types")
        )
    {
        return None;
    }
    let mut scopes = string(reply, "provided")?.split(',').map(str::trim);
    let public = scopes.clone().any(|s| s == "channels:read");
    let private = scopes.any(|s| s == "groups:read");
    match (public, private) {
        (true, false) => Some("public_channel"),
        (false, true) => Some("private_channel"),
        _ => None,
    }
}

pub(crate) async fn directory(
    c: &Connection,
    s: &Secrets,
    cursor: Option<&str>,
) -> Result<Page, Fault> {
    if cursor.is_some_and(|value| !valid_cursor(value)) {
        return Err(Fault::Invalid);
    }
    let api = api()?;
    let limit = LIMIT.to_string();
    let list = async |types: &str| {
        let form = [
            ("types", types),
            ("exclude_archived", "true"),
            ("limit", limit.as_str()),
            ("cursor", cursor.unwrap_or_default()),
        ];
        let count = if cursor.is_some() { 4 } else { 3 };
        api.form(&s.token, "users.conversations", &form[..count])
            .await
    };
    let mut reply = list("public_channel,private_channel").await?;
    let mut page = Page::default();
    if let Some(types) = narrower(&reply) {
        reply = list(types).await?;
        page.partial = true;
    }
    ok(&reply)?;
    let channels = reply["channels"].as_array().ok_or(Fault::Unavailable)?;
    page.partial |= channels.len() > LIMIT;
    for item in channels.iter().take(LIMIT) {
        let Some(id) = channel_id(item) else {
            page.partial = true;
            continue;
        };
        if !c.config.allows_room(id)
            || item["is_archived"].as_bool() == Some(true)
            || item["is_member"].as_bool() == Some(false)
        {
            continue;
        }
        // Private channels created before March 2021 report `is_group`
        // instead of `is_channel`. Neither the name nor the ID tells us this.
        if (item["is_channel"].as_bool() != Some(true) && item["is_group"].as_bool() != Some(true))
            || item.get("is_archived").is_some_and(|v| !v.is_boolean())
            || item.get("is_member").is_some_and(|v| !v.is_boolean())
        {
            page.partial = true;
            continue;
        }
        page.channels.push(Room {
            channel: id.to_owned(),
            name: string(item, "name").unwrap_or_default().to_owned(),
            server: None,
        });
    }
    // Even an empty page can have a successor. Never echo an unsafe or
    // stalled cursor, or imply that such a page completed the directory.
    let metadata = &reply["response_metadata"];
    page.partial |= !metadata.is_null() && !metadata.is_object();
    match &metadata["next_cursor"] {
        Value::Null => {}
        Value::String(next) if next.is_empty() => {}
        Value::String(next) if Some(next.as_str()) != cursor && valid_cursor(next) => {
            page.next_cursor = Some(next.clone());
        }
        _ => page.partial = true,
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Bytes;
    use axum::http::{HeaderMap, StatusCode, header};
    use axum::routing::post;
    use serde_json::json;
    use tokio::net::TcpListener;
    use url::{Url, form_urlencoded};

    use super::super::tests::{DM, connection, secrets};
    use super::*;
    use crate::channels::slack::TEST_API;
    use crate::channels::slack::tests::ROOM;
    use crate::ingress::IngressPolicy;

    const NEXT: &str = "dGVhbTpDMDYxRkE1UEI=";

    async fn serve(answer: impl Fn(Value) -> Value + Clone + Send + Sync + 'static) -> Url {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
        let addr = listener.local_addr().expect("mock address");
        let app = Router::new().route(
            "/api/users.conversations",
            post(move |headers: HeaderMap, body: Bytes| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer xoxb-fake");
                let form: Value = form_urlencoded::parse(&body).into_owned().collect();
                assert_eq!(form["limit"], LIMIT.to_string());
                assert_eq!(form["exclude_archived"], "true");
                assert!(form.get("user").is_none());
                crate::http::json(StatusCode::OK, answer(form).to_string())
            }),
        );
        tokio::spawn(crate::server::serve(
            listener,
            app,
            IngressPolicy::default(),
            std::future::pending(),
        ));
        Url::parse(&format!("http://{addr}/api/")).expect("mock API URL")
    }

    async fn read(api: &Url, c: &Connection, cursor: Option<&str>) -> Result<Page, Fault> {
        let s = secrets("xoxb-fake", "xapp-fake");
        TEST_API.scope(api.clone(), directory(c, &s, cursor)).await
    }

    #[tokio::test]
    async fn empty_pages_continue_and_only_joined_allowed_channels_survive() {
        let api = serve(|form| {
            assert_eq!(form["types"], "public_channel,private_channel");
            if form.get("cursor").is_none() {
                return json!({"ok":true, "channels":[], "response_metadata":{"next_cursor":NEXT}});
            }
            assert_eq!(form["cursor"], NEXT);
            json!({"ok":true, "channels":[
                {"id":ROOM, "name":"general", "is_channel":true, "is_im":false, "is_mpim":false},
                {"id":"G0PRIVATE", "name":"team", "is_channel":false, "is_group":true,
                 "is_im":false, "is_mpim":false},
                {"id":"C0BLOCKED", "is_channel":true, "is_im":false, "is_mpim":false},
                {"id":"C0OUTSIDE", "is_channel":true, "is_im":false, "is_mpim":false, "is_member":false},
                {"id":"C0ARCHIVE", "is_channel":true, "is_im":false, "is_mpim":false, "is_archived":true},
                {"id":DM, "is_im":true},
                {"id":"G0TESTMPIM", "is_group":true, "is_im":false, "is_mpim":true},
                {"id":"G0UNKNOWN", "is_group":true, "is_im":false},
                {"id":"C0badroom", "is_channel":true, "is_im":false, "is_mpim":false}
            ], "response_metadata":{"next_cursor":""}})
        })
        .await;
        let mut c = connection();
        c.config.all_rooms = true;
        c.config.blocked_rooms = vec!["C0BLOCKED".into()];
        let first = read(&api, &c, None).await.expect("first page");
        assert!(first.channels.is_empty());
        assert_eq!(first.next_cursor.as_deref(), Some(NEXT));
        let last = read(&api, &c, first.next_cursor.as_deref())
            .await
            .expect("last page");
        let rooms: Vec<_> = last
            .channels
            .iter()
            .map(|room| (room.channel.as_str(), room.name.as_str()))
            .collect();
        assert_eq!(rooms, [(ROOM, "general"), ("G0PRIVATE", "team")]);
        assert!(last.partial && last.next_cursor.is_none());
    }

    #[tokio::test]
    async fn one_listing_scope_can_still_return_its_page() {
        for (scope, kind) in [
            ("channels:read", "public_channel"),
            ("groups:read", "private_channel"),
        ] {
            let api = serve(move |form| {
                assert_eq!(form["cursor"], NEXT);
                if form["types"] == "public_channel,private_channel" {
                    return json!({"ok":false, "error":"missing_scope", "provided":scope});
                }
                assert_eq!(form["types"], kind);
                json!({"ok":true, "channels":[
                    {"id":ROOM, "name":"team", "is_channel":true, "is_im":false, "is_mpim":false}
                ]})
            })
            .await;
            let page = read(&api, &connection(), Some(NEXT)).await.expect("page");
            assert_eq!(page.channels[0].channel, ROOM);
            assert!(page.partial && page.next_cursor.is_none());
        }
    }

    #[tokio::test]
    async fn bad_cursors_and_slack_refusals_are_not_empty_directories() {
        let c = connection();
        let s = secrets("xoxb-fake", "xapp-fake");
        for invalid in ["", "a\nb", "a=b", "==", "a&types=im", &"a".repeat(257)] {
            let result = directory(&c, &s, Some(invalid)).await;
            assert_eq!(result.err(), Some(Fault::Invalid));
        }
        for (error, fault) in [
            ("invalid_cursor", Fault::Invalid),
            ("missing_scope", Fault::Forbidden),
            ("invalid_types", Fault::Forbidden),
            ("ratelimited", Fault::Limited),
            ("invalid_auth", Fault::Unauthorized),
        ] {
            let api = serve(move |_| json!({"ok":false, "error":error})).await;
            let result = read(&api, &c, Some(NEXT)).await;
            assert_eq!(result.err(), Some(fault));
        }
        for metadata in [
            json!({"next_cursor":NEXT}),
            json!({"next_cursor":"bad cursor"}),
            json!("unexpected"),
        ] {
            let api =
                serve(move |_| json!({"ok":true, "channels":[], "response_metadata":metadata}))
                    .await;
            let page = read(&api, &c, Some(NEXT)).await.expect("partial page");
            assert!(page.next_cursor.is_none() && page.partial);
        }
    }
}
