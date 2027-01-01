//! Follow only IDs the tools returned, starting with a connection that
//! names no rooms and has never received a message.

use axum::routing::post;

use super::*;

const LATER: &str = "C0TESTLATER";
const NAMED: &str = "C0TESTNAMED";
const HUMAN: &str = "C0TESTHUMAN";

pub(super) fn slack(form: &Value) -> Value {
    let channel = |id: &str, name: &str| {
        json!({
            "id": id, "name": name, "is_channel": true, "is_member": true,
            "is_im": false, "is_mpim": false, "is_archived": false,
        })
    };
    match form["cursor"].as_str() {
        None => json!({
            "ok": true,
            "channels": [
                channel(ROOM, "releases"), channel(OTHER_ROOM, "staff-only"),
                {"id": DIRECT, "is_im": true, "is_mpim": false},
                {"id": "G0GROUPDM", "name": "private-chat", "is_im": false, "is_mpim": true},
            ],
            "response_metadata": {"next_cursor": "bmV4dA=="},
        }),
        Some("bmV4dA==") => json!({
            "ok": true, "channels": [channel(LATER, "planning")],
            "response_metadata": {"next_cursor": ""},
        }),
        _ => json!({"ok": false, "error": "invalid_cursor"}),
    }
}

async fn discord(uri: Uri, headers: HeaderMap) -> String {
    assert_eq!(headers[header::AUTHORIZATION], "Bot fake-discord-token");
    let channel = json!({
        "id": "100", "guild_id": "12", "name": "releases", "type": 0,
        "permission_overwrites": [],
    });
    let thread = json!({"id": "200", "guild_id": "12", "type": 11, "parent_id": "100"});
    let reply = match uri.path() {
        "/api/users/@me/guilds" => {
            json!([{"id": "12", "name": "Engineering", "permissions": "66560"}])
        }
        "/api/guilds/12/channels" => json!([
            channel,
            {"id": "101", "guild_id": "12", "name": "staff-only", "type": 0,
             "permission_overwrites": []},
        ]),
        "/api/channels/100" => channel,
        "/api/channels/200" => thread,
        "/api/channels/100/messages" => json!([
            {"type": 0, "id": "200", "channel_id": "100", "author": {"id": "7"},
             "content": OLDER, "thread": thread},
            {"type": 0, "id": "201", "channel_id": "100", "author": {"id": "7"},
             "content": "Another question",
             "thread": {"id": "201", "guild_id": "12", "type": 12, "parent_id": "100"}},
        ]),
        "/api/channels/200/messages" => json!([{
            "type": 0, "id": "202", "channel_id": "200", "author": {"id": "900", "bot": true},
            "content": REPLY,
        }]),
        _ => Value::Null,
    };
    reply.to_string()
}

/// Neither the directory nor the answers should land in shared events.
async fn find_reply(engine: &Engine, turn: Turn, c: &Connection, room: &str) -> Value {
    let verb = format!("/{}", c.config.provider);
    let call = |request| engine.call(turn, &verb, request);
    let listed = call(json!({"op": "channels"})).await.expect("directory");
    let channels = listed["channels"].as_array().expect("channels");
    let [found] = channels.as_slice() else {
        panic!("only the allowed channel should be listed: {listed}");
    };
    assert_eq!(found["name"], "releases");
    assert_eq!(found["channel"], room);
    assert_eq!(found["connection_id"], c.id);
    assert_eq!(
        listed["all_channels"][0]["except"],
        json!(c.config.blocked_rooms)
    );
    assert!(!listed.to_string().contains("staff-only"));

    let mut request = json!({
        "op": "history", "connection_id": found["connection_id"], "channel": found["channel"],
    });
    let page = call(request.clone()).await.expect("channel history");
    let question = &page["messages"][0];
    assert_eq!(question["text"], OLDER);
    assert_eq!(question["thread"], question["id"]);
    if c.config.provider == "discord" {
        assert_eq!(found["server"], "Engineering");
        assert_eq!(page["messages"][1]["id"], "201");
        assert!(page["messages"][1].get("thread").is_none());
    }
    request["op"] = "thread".into();
    request["thread"] = question["thread"].clone();
    let thread = call(request).await.expect("thread replies");
    let messages = thread["messages"].as_array().expect("messages");
    let answer = messages.last().expect("the bot's reply");
    assert_eq!(answer["text"], REPLY);
    assert_eq!(answer["author"], c.identity);
    assert_eq!(answer["bot"], true);

    let expected: Vec<_> = ["channels", "history", "thread"]
        .iter()
        .flat_map(|op| {
            [
                event("ai_tool", &format!("{verb} {op}")),
                event("result", "ok"),
            ]
        })
        .collect();
    assert_eq!(engine.log(turn).await, expected);
    listed
}

#[tokio::test]
async fn discord_history_alone_finds_the_channel_question_and_public_thread_reply() {
    let engine = Engine::serve(Router::new().fallback(discord)).await;
    let owner = engine.bot("Owner").await;
    let config = json!({
        "provider": "discord", "name": "Work", "enabled": true, "owner": owner.bot,
        "all_rooms": true, "all_users": true, "blocked_rooms": ["101"],
        "grants": [{"bot": owner.bot, "history": true}],
    });
    let secrets = Secrets {
        token: "fake-discord-token".to_owned(),
        app_token: String::new(),
    };
    let config = serde_json::from_value(config).expect("configuration");
    let c = registry::insert(&engine.database.pool, engine.device, config, secrets, "900")
        .await
        .expect("Discord connection");
    find_reply(&engine, owner, &c, "100").await;
    engine.finish().await;
}

#[tokio::test]
async fn slack_history_alone_finds_the_channel_question_and_thread_reply() {
    let engine = Engine::start().await;
    let owner = engine.bot("Owner").await;
    let grants = json!([{"bot": owner.bot, "history": true}]);
    let c = engine.connect("U0TESTBOT", owner.bot, grants.clone()).await;
    let c = engine
        .change(&c, |config| {
            config.rooms.clear();
            config.all_rooms = true;
            config.all_users = true;
            config.blocked_rooms.push(OTHER_ROOM.to_owned());
        })
        .await;
    let listed = find_reply(&engine, owner, &c, ROOM).await;
    let cursor = listed["next_cursor"].as_str().expect("more channels");
    let next = json!({"op": "channels", "cursor": cursor});
    let page = engine.slack(owner, next.clone()).await.expect("next page");
    assert_eq!(page["channels"][0]["channel"], LATER);
    assert_eq!(page["channels"][0]["name"], "planning");
    assert!(page["next_cursor"].is_null());
    let calls = engine.calls();
    let replies = calls
        .iter()
        .find(|(name, _)| name == "conversations.replies");
    assert_eq!(replies.expect("thread lookup").1["channel"], ROOM);

    let invalid = json!({"op": "channels", "cursor": "https://example.com/"});
    assert_eq!(engine.slack(owner, invalid).await, Err(Fault::Invalid));
    let second = engine.connect("U0TESTTWO", owner.bot, grants).await;
    let both = engine
        .slack(owner, json!({"op": "channels"}))
        .await
        .expect("policy");
    assert_eq!(both["needs_connection_id"], true);
    assert_eq!(both["partial"], true);
    assert_eq!(engine.slack(owner, next).await, Err(Fault::Conflict));
    assert!(
        engine.calls().is_empty(),
        "never fan out or guess a connection"
    );

    // The configured room and its live name form one row, only for this connection.
    let named = json!({"op": "channels", "connection_id": second.id});
    let page = engine.slack(owner, named).await.expect("one connection");
    let row = json!({"connection_id": second.id, "channel": ROOM, "name": "releases"});
    assert_eq!(page["channels"], json!([row]));
    assert_eq!(page["all_channels"], json!([]));
    engine.finish().await;
}

/// Slack lacks the listing scope. On the second request the connection
/// changes while Slack is answering, invalidating even the local results.
async fn missing_scope(State((calls, pool)): State<Mock>, uri: Uri) -> String {
    let changed = {
        let mut calls = calls.lock().expect("calls");
        calls.push((uri.path().to_owned(), Value::Null));
        calls.len() == 2
    };
    if changed {
        sqlx::query(
            "UPDATE croffle.channel_connections SET revision = revision + 1, \
                     config = jsonb_set(config, '{enabled}', 'false')",
        )
        .execute(&pool)
        .await
        .expect("change the connection");
    }
    json!({"ok": false, "error": "missing_scope", "detail": "private provider detail"}).to_string()
}

#[tokio::test]
async fn a_failed_listing_keeps_only_room_hints_the_current_grant_allows() {
    let routes = Router::new().route("/api/users.conversations", post(missing_scope));
    let engine = Engine::serve(routes).await;
    let owner = engine.bot("Owner").await;
    let historian = engine.bot("Historian").await;
    let sender = engine.bot("Sender").await;
    let grants = json!([
        {"bot": historian.bot, "history": true},
        {"bot": sender.bot, "send": true},
    ]);
    let c = engine.connect("U0TESTBOT", owner.bot, grants).await;
    let c = engine
        .change(&c, |config| {
            config.rooms.clear();
            config.all_rooms = true;
            config.all_users = true;
            config.rules.retention = 3600;
            config.blocked_rooms.push(OTHER_ROOM.to_owned());
            config
                .overrides
                .insert(NAMED.to_owned(), config.rules.clone());
        })
        .await;
    sqlx::query(
        "INSERT INTO croffle.channel_history \
         (connection_id, room, message_id, thread, author, bot_id, text, expires_at) \
         SELECT $1, room, $2, $3, 'U0TESTUSER', bot, 'local message', now() + interval '1 hour' \
         FROM (VALUES ($4::text, $5::bigint), ($6, $5), ($7, $5), ($8, NULL)) AS t(room, bot)",
    )
    .bind(&c.id)
    .bind(POSTED)
    .bind(MESSAGE)
    .bind(ROOM)
    .bind(owner.bot)
    .bind(OTHER_ROOM)
    .bind(DIRECT)
    .bind(HUMAN)
    .execute(&engine.database.pool)
    .await
    .expect("local history");
    sqlx::query(
        "INSERT INTO croffle.channel_history \
         (connection_id, room, message_id, author, bot_id, text, expires_at) \
         VALUES ($1, $2, 'historian-post', 'U0TESTHISTORIAN', $3, 'historian local message', now() + interval '1 hour')",
    )
    .bind(&c.id)
    .bind(ROOM)
    .bind(historian.bot)
    .execute(&engine.database.pool)
    .await
    .expect("historian's local activity");

    let list = |turn| engine.slack(turn, json!({"op": "channels"}));
    let named = json!({"connection_id": c.id, "channel": NAMED});
    let active =
        |room: &str| json!({"connection_id": c.id, "channel": room, "recent_activity": true});
    let send_only = list(sender).await.expect("configured rooms only");
    assert_eq!(send_only["channels"], json!([named]));
    let owner_page = list(owner).await.expect("owner's local hints");
    let owner_rooms = owner_page["channels"].as_array().expect("channels");
    assert_eq!(owner_rooms.len(), 3);
    assert!(owner_rooms.contains(&named));
    assert!(owner_rooms.contains(&active(ROOM)) && owner_rooms.contains(&active(HUMAN)));
    assert_eq!(
        engine.log(owner).await,
        [event("ai_tool", "/slack channels"), event("result", "ok")]
    );
    let cursor = json!({"op": "channels", "cursor": "bmV4dA=="});
    assert_eq!(engine.slack(owner, cursor).await, Err(Fault::Forbidden));
    assert!(engine.calls().is_empty());

    let page = list(historian).await.expect("historian's local hints");
    assert_eq!(page["discovery_error"], "forbidden");
    assert_eq!(page["partial"], true);
    let rooms = page["channels"].as_array().expect("channels");
    assert_eq!(rooms.len(), 2);
    assert!(rooms.contains(&named) && rooms.contains(&active(ROOM)));
    let shown = page.to_string();
    for hidden in [
        "private provider detail",
        "local message",
        "historian local message",
        "U0TESTUSER",
        MESSAGE,
        POSTED,
        DIRECT,
        HUMAN,
    ] {
        assert!(!shown.contains(hidden), "{shown}");
    }
    assert_eq!(
        engine.log(historian).await,
        [event("ai_tool", "/slack channels"), event("result", "ok")]
    );
    assert_eq!(list(historian).await, Err(Fault::Conflict));
    engine.finish().await;
}
