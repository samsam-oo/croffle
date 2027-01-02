//! App-tool access in managed channel turns.

use std::net::{IpAddr, SocketAddr};

use croffle_proto::v1::{RpcInvoke, RpcMethod};

use super::*;
use crate::auth::{Auth, Kind};
use crate::channels::registry;
use crate::http;

mod elsewhere;
mod login;
mod pictures;
mod screenshots;
mod sources;

const NODES: &str = r#"/nodes {"op":"list"}"#;

const DOC_CONTEXT: &str = r#"/doc {"op":"context"}"#;

/// A PNG that the model of the fake CLI draws.
const DRAWN: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGMQUDAAAACkAGE0Zn1yAAAAAElFTkSuQmCC";

const READ_GUIDE: &str = r#"/skill {"op":"read","name":"manage"}"#;

const ADD_SERVER: &str = r#"/manage {"op":"change_mcp","body":{"op":"add","name":"Notion","url":"https://mcp.notion.com/mcp"}}"#;

/// A Discord connection with app tools whose bot sets up MCP servers without
/// asking, where it may manage croffle at all.
async fn with_automatic_setup(manage: bool) -> Live {
    with_setup(manage, "auto").await
}

/// [`with_automatic_setup`] with `mcp_setup` and `manage` on `setup`; every
/// other approval is automatic.
async fn with_setup(manage: bool, setup: &str) -> Live {
    let live = Live::with(
        "Done.",
        "discord",
        json!({
            "receive_only": false,
            "reply": "thread",
            "typing": false,
            "app_tools": true,
        }),
    )
    .await;
    let bot = live.c.config.owner;
    store(
        &live,
        &settings::permissions_key(bot),
        json!({ "manage": manage }),
    )
    .await;
    set_up_mcp(&live, setup).await;
    live
}

/// Sets the `mcp_setup` mode of the answering bot to `mode`.
async fn set_up_mcp(live: &Live, mode: &str) {
    approve(live, "mcp_setup", mode).await;
}

/// Sets the approval mode `kind` of the answering bot to `mode`, with
/// `mcp_setup` also `manage`, which covers it, and every other one to
/// automatic.
async fn approve(live: &Live, kind: &str, mode: &str) {
    let mut approvals = json!({
        "commands": "auto", "computer": "auto", "channels": "auto", "soul": "auto",
        "skills": "auto", "schedules": "auto", "bots": "auto", "mcp": "auto",
        "mcp_setup": "auto", "manage": "auto",
    });
    approvals[kind] = mode.into();
    if kind == "mcp_setup" {
        approvals["manage"] = mode.into();
    }
    store(
        live,
        &settings::approvals_key(live.c.config.owner),
        approvals,
    )
    .await;
}

async fn store(live: &Live, key: &str, value: Value) {
    let mut tx = live.db.pool.begin().await.expect("begin");
    settings::put(&mut tx, live.c.sponsor, key, &value, false)
        .await
        .expect("store the setting");
    tx.commit().await.expect("commit");
}

/// Makes the model produce [`DRAWN`] before each answer.
fn draw(live: &Live) {
    let frame = json!({
        "type": "assistant", "parent_tool_use_id": null,
        "message": { "role": "assistant", "content": [{
            "type": "image",
            "source": { "type": "base64", "media_type": "image/png", "data": DRAWN },
        }]},
    });
    fs::write(live.dir.path().join("frames"), format!("{frame}\n")).expect("draw");
}

fn connect_request(id: &str) -> Incoming {
    Incoming {
        id: id.to_owned(),
        room: GUILD_ROOM.to_owned(),
        sender: GUILD_USER.to_owned(),
        text: "노션 연결해 줘".to_owned(),
        mentioned: true,
        ..Incoming::default()
    }
}

/// The registered MCP servers.
async fn servers(live: &Live) -> Vec<Value> {
    let stored = settings::get(&live.db.pool, "mcp").await.expect("registry");
    stored.map_or_else(Vec::new, |registry| {
        registry["servers"].as_array().expect("servers").clone()
    })
}

async fn approvals(live: &Live) -> Vec<(i64, String, String)> {
    sqlx::query_as("SELECT id, action, state FROM croffle.approvals ORDER BY id")
        .fetch_all(&live.db.pool)
        .await
        .expect("approvals")
}

/// The paired device of the person who decides, and the engine it reaches
/// over typed RPC.
struct Person {
    id: i64,
    key: String,
    addr: SocketAddr,
}

impl Person {
    /// Serves the engine of `live` and pairs a device with it.
    async fn of(live: &Live) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("address");
        tokio::spawn(server::serve(
            listener,
            http::router(live.state.clone()),
            IngressPolicy::default(),
            std::future::pending(),
        ));
        let auth = Auth::new(live.db.pool.clone());
        let token = auth.issue(Kind::Device).await.expect("issue a token");
        let device = auth
            .redeem(&token, Kind::Device, IpAddr::from([127, 0, 0, 2]))
            .await
            .expect("pair a device");
        Self {
            id: device.id,
            key: device.key,
            addr,
        }
    }

    async fn send(&self, meta: RpcInvoke, body: &Value) -> crate::rpc::testing::Reply {
        crate::rpc::testing::invoke_with(self.addr, &self.key, meta, Some(body), &[]).await
    }

    async fn post(&self, method: RpcMethod, body: &Value) -> Value {
        let response = crate::rpc::testing::invoke(self.addr, &self.key, method, Some(body)).await;
        assert_eq!(response.status, 200, "{}", response.body);
        response.body
    }
}

#[tokio::test]
async fn automatic_setup_connects_an_mcp_server_for_the_answering_bot_alone() {
    let live = with_automatic_setup(true).await;
    live.look_up(&[ADD_SERVER, r#"/mcp {"op":"list"}"#]);
    live.process(&live.state, &connect_request("600"))
        .await
        .expect("answer");
    let replies: Vec<Value> = live
        .replies()
        .into_iter()
        .map(|reply| serde_json::from_str(&reply.expect("an answer")).expect("JSON"))
        .collect();
    let id = replies[0]["id"].as_str().expect("the new server's ID");
    assert_eq!(
        replies[1]["servers"],
        json!([{ "id": id, "name": "Notion" }])
    );
    assert_eq!(
        servers(&live).await,
        [json!({
            "id": id, "name": "Notion", "url": "https://mcp.notion.com/mcp",
            "bot_ids": [live.c.config.owner],
        })]
    );
    // Nobody was asked; the change is kept as one the bot may make.
    let kept = approvals(&live).await;
    assert!(
        matches!(kept.as_slice(), [(_, action, state)]
            if action.starts_with("/manage change_mcp {") && state == "approved"),
        "{kept:?}"
    );
    live.db.drop().await;
}

/// A person's question about the channels needs nobody's OK: no card opens,
/// and the Slack conversation gets the answer alone.
#[tokio::test]
async fn a_slack_message_looks_up_the_channel_settings_without_a_card() {
    let live = Live::with(
        "Done.",
        "slack",
        json!({
            "receive_only": false,
            "reply": "thread",
            "typing": false,
            "app_tools": true,
        }),
    )
    .await;
    live.look_up(&[r#"/manage {"op":"channels"}"#]);
    let asked = asked_as("1700000000.000317");
    live.process(&live.state, &asked).await.expect("answer");
    let replies = live.replies();
    let listed = replies[0].as_ref().expect("the settings");
    let listed: Value = serde_json::from_str(listed).expect("JSON");
    assert_eq!(listed["connections"][0]["id"], live.c.id);
    assert!(approvals(&live).await.is_empty());
    let posts = live.calls();
    let [(_, answer)] = posts.as_slice() else {
        panic!("the answer alone: {posts:?}");
    };
    assert_eq!(answer["text"], "Done.");
    live.db.drop().await;
}

/// Without "Manage croffle" nothing of `/manage` runs, not even with setup on
/// Auto; nothing is left to approve either.
#[tokio::test]
async fn a_channel_message_manages_nothing_without_the_permission() {
    let live = with_automatic_setup(false).await;
    let refused = [
        ADD_SERVER,
        r#"/manage {"op":"mcp"}"#,
        r#"/manage {"op":"create_bot","body":{"name":"Other"}}"#,
    ];
    live.look_up(&refused);
    live.process(&live.state, &connect_request("600"))
        .await
        .expect("a refused request does not fail the answer");
    let forbidden = Err("forbidden".to_owned());
    assert_eq!(live.replies(), vec![forbidden; refused.len()]);
    assert!(servers(&live).await.is_empty());
    assert!(approvals(&live).await.is_empty());
    live.db.drop().await;
}

/// Any approval an answer waits for is told in the conversation, but once and
/// without what it is for.
#[tokio::test]
async fn the_conversation_is_told_once_that_an_answer_waits_for_approvals() {
    let live = with_setup(false, "auto").await;
    approve(&live, "channels", "manual").await;
    live.look_up(&[
        r#"/discord {"op":"upload","files":[{"name":"first.txt","text":"one"}]}"#,
        r#"/discord {"op":"upload","files":[{"name":"second.txt","text":"two"}]}"#,
    ]);
    let asked = connect_request("600");
    let denying = async {
        for count in 1..=2 {
            let waiting = async {
                while approvals(&live).await.len() < count {
                    sleep(Duration::from_millis(5)).await;
                }
            };
            timeout(Duration::from_secs(10), waiting)
                .await
                .expect("an approval");
            live.fake.until("channels/600/messages", 1).await;
            // Longer than the turn takes between two looks at its call.
            sleep(Duration::from_millis(1200)).await;
            let (id, _, state) = approvals(&live).await.pop().expect("an approval");
            assert_eq!(state, "pending");
            live.state
                .chat
                .decide(live.c.sponsor, id, false)
                .await
                .expect("deny the upload");
        }
    };
    let ((), answered) = tokio::join!(denying, live.process(&live.state, &asked));
    answered.expect("answer");
    assert_eq!(live.replies(), vec![Err("forbidden".to_owned()); 2]);
    let posted: Vec<String> = live
        .calls()
        .into_iter()
        .filter(|(method, _)| method == "channels/600/messages")
        .map(|(_, body)| body["content"].as_str().expect("text").to_owned())
        .collect();
    let [notice, answer] = posted.as_slice() else {
        panic!("one notice and the answer: {posted:?}");
    };
    assert!(notice.contains("Croffle 앱") && !notice.contains("first.txt"));
    assert_eq!(answer, "Done.");
    live.db.drop().await;
}

/// On Manual a server is added only by a paired device, and a sign-in waits
/// for one in every mode. The conversation is told once that a device is
/// needed, not what for.
#[tokio::test]
async fn setup_is_handed_to_a_paired_device_and_the_conversation_told() {
    let live = with_setup(true, "manual").await;
    let person = Person::of(&live).await;
    let post = async |body: Value| person.post(RpcMethod::Manage, &body).await;

    live.look_up(&[ADD_SERVER]);
    let asked = connect_request("600");
    let deciding = async {
        live.fake.until("channels/600/messages", 1).await;
        assert!(servers(&live).await.is_empty());
        let mut waiting = approvals(&live).await;
        let (id, action, state) = waiting.pop().expect("a request");
        assert_eq!(
            (action.as_str(), state.as_str()),
            ("/manage change_mcp", "pending")
        );
        let shown = post(json!({ "approval_id": id, "action": "review" })).await;
        assert_eq!(
            shown["request"]["body"]["bot_ids"],
            json!([live.c.config.owner])
        );
        post(json!({ "approval_id": id, "action": "approve", "values": {} })).await;
    };
    let ((), answered) = tokio::join!(deciding, live.process(&live.state, &asked));
    answered.expect("answer");
    let added = servers(&live).await;
    assert_eq!(added[0]["bot_ids"], json!([live.c.config.owner]));
    let posted: Vec<String> = live
        .calls()
        .into_iter()
        .filter(|(method, _)| method == "channels/600/messages")
        .map(|(_, body)| body["content"].as_str().expect("text").to_owned())
        .collect();
    let [notice, answer] = posted.as_slice() else {
        panic!("one notice and the answer: {posted:?}");
    };
    assert!(notice.contains("Croffle 앱") && !notice.contains("Notion"));
    assert_eq!(answer, "Done.");

    set_up_mcp(&live, "auto").await;
    let id = added[0]["id"].as_str().expect("an ID");
    let start =
        format!(r#"/manage {{"op":"change_mcp_oauth","body":{{"op":"start","id":"{id}"}}}}"#);
    live.look_up(&[&start]);
    let asked = connect_request("601");
    let denying = async {
        live.fake.until("channels/601/messages", 1).await;
        let mut waiting = approvals(&live).await;
        let (id, action, state) = waiting.pop().expect("a sign-in to open");
        assert_eq!(
            (action.as_str(), state.as_str()),
            ("/manage change_mcp_oauth", "pending")
        );
        live.state
            .chat
            .decide(person.id, id, false)
            .await
            .expect("deny the sign-in");
    };
    let ((), answered) = tokio::join!(denying, live.process(&live.state, &asked));
    answered.expect("answer");
    assert!(matches!(live.replies().as_slice(), [Ok(_), Err(_)]));
    live.db.drop().await;
}

/// Changes the connection as Settings does.
async fn configure(live: &mut Live, change: impl FnOnce(&mut registry::Config)) {
    let mut config = live.c.config.clone();
    change(&mut config);
    live.c = registry::save(
        &live.db.pool,
        live.c.sponsor,
        Some(&live.c.id),
        Some(live.c.revision),
        config,
        None,
    )
    .await
    .expect("change the connection");
}

async fn permissions(live: &mut Live, values: &[(&str, bool)]) {
    let values = values
        .iter()
        .map(|(name, allowed)| ((*name).to_owned(), *allowed))
        .collect();
    configure(live, |config| {
        config.permissions.insert(config.owner, values);
    })
    .await;
}

#[tokio::test]
async fn an_automatic_reply_uploads_to_its_bound_destination() {
    let mut live = Live::with(
        "Uploaded.",
        "discord",
        json!({
            "receive_only": false,
            "reply": "thread",
            "typing": false,
            "app_tools": true,
        }),
    )
    .await;
    permissions(&mut live, &[("files.upload", true)]).await;
    let upload = r#"/discord {"op":"upload","files":[{"name":"note.txt","text":"private note"}]}"#;
    live.look_up(&[upload, upload]);
    let incoming = Incoming {
        id: "600".to_owned(),
        room: GUILD_ROOM.to_owned(),
        sender: GUILD_USER.to_owned(),
        text: "send this file here".to_owned(),
        mentioned: true,
        ..Incoming::default()
    };
    live.process(&live.state, &incoming)
        .await
        .expect("automatic upload answer");
    assert_eq!(live.modes(), ["scoped"]);
    let replies = live.replies();
    assert_eq!(replies.len(), 2);
    let result: Value = serde_json::from_str(replies[0].as_ref().expect("upload succeeded"))
        .expect("platform result JSON");
    assert_eq!(result["message"], GUILD_POSTED);
    assert!(replies[1].is_err(), "a repeated upload must not run again");
    assert_eq!(
        names(&live.calls()),
        [
            "channels/100/messages/600/threads",
            "channels/600/messages",
            "channels/600/messages"
        ],
        "the file opens the thread, and the final answer follows it there"
    );
    live.db.drop().await;
}

/// Without a channel, blocks go where the question was asked, and one short
/// line follows them.
#[tokio::test]
async fn an_automatic_reply_posts_blocks_in_the_answered_thread() {
    let live = Live::with(
        "Here you go.",
        "slack",
        json!({
            "receive_only": false,
            "reply": "thread",
            "typing": false,
            "app_tools": true,
        }),
    )
    .await;
    live.look_up(&[
        r#"/slack {"op":"rich","text":"All good","payload":{"blocks":[{"type":"divider"}]}}"#,
    ]);
    let asked = asked_as("1700000000.000313");
    live.process(&live.state, &asked).await.expect("answer");
    let replies = live.replies();
    let result: Value = serde_json::from_str(replies[0].as_ref().expect("posted")).expect("JSON");
    assert_eq!(result["message"], POSTED);
    let posts = live.calls();
    let [(_, blocks), (_, answer)] = posts.as_slice() else {
        panic!("the blocks and the answer: {posts:?}");
    };
    assert_eq!(blocks["blocks"], json!([{"type": "divider"}]));
    assert_eq!(blocks["text"], "All good");
    assert_eq!(answer["text"], "Here you go.");
    for post in [blocks, answer] {
        assert_eq!(post["channel"], LIVE_ROOM);
        assert_eq!(post["thread_ts"], "1700000000.000313");
    }
    live.db.drop().await;
}

#[tokio::test]
async fn an_automatic_reply_reads_only_the_current_message_without_history() {
    let live = Live::with(
        "It has an attachment.",
        "slack",
        json!({
            "receive_only": false,
            "reply": "thread",
            "typing": false,
            "app_tools": true,
        }),
    )
    .await;
    let action = r#"/slack {"op":"attachments"}"#;
    live.look_up(&[action]);
    live.fake.past.lock().expect("fake provider").insert(
        "conversations.history".to_owned(),
        (
            Duration::ZERO,
            json!({
                "ok": true,
                "messages": [{
                    "ts": "1700000000.000311",
                    "files": [{"id":"F0FAKEFILE","name":"brief.txt","size":12}]
                }]
            }),
        ),
    );
    let incoming = Incoming {
        id: "1700000000.000311".to_owned(),
        text: "what is attached?".to_owned(),
        ..asked_as("1700000000.000311")
    };
    live.process(&live.state, &incoming)
        .await
        .expect("automatic attachment lookup");
    let replies = live.replies();
    assert_eq!(replies.len(), 1);
    let result: Value = serde_json::from_str(replies[0].as_ref().expect("attachment lookup"))
        .expect("attachment JSON");
    assert_eq!(result["files"][0]["id"], "F0FAKEFILE");
    assert_eq!(result["files"][0]["name"], "brief.txt");
    assert!(result["files"][0].get("url").is_none());
    live.db.drop().await;
}

#[tokio::test]
async fn an_automatic_reply_cannot_read_an_older_file_without_history() {
    let live = Live::with(
        "No.",
        "slack",
        json!({
            "receive_only": false,
            "reply": "thread",
            "typing": false,
            "app_tools": true,
        }),
    )
    .await;
    live.look_up(&[
        r#"/slack {"op":"read_file","message":"1700000000.000299","payload":"F0FAKEFILE"}"#,
    ]);
    let incoming = Incoming {
        id: "1700000000.000312".to_owned(),
        text: "read the old file".to_owned(),
        ..asked_as("1700000000.000312")
    };
    live.process(&live.state, &incoming)
        .await
        .expect("denied file request does not fail the answer");
    assert!(live.replies()[0].is_err());
    assert!(!live.fake.called("conversations.history", 1));
    live.db.drop().await;
}

/// Waits until the AI got the reply to its tool call number `count`.
async fn until_replied(live: &Live, count: usize) {
    timeout(Duration::from_secs(5), async {
        while live.replies().len() < count {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("app tool result was not returned");
}

/// A human sender gets the opted-in app tool through the isolated
/// conversation, and a live update does not replay it in the final run, also
/// when a guide was read after it.
#[tokio::test]
async fn a_human_can_use_app_tools_without_replaying_them_on_update() {
    let mut live = Live::with(
        "Done.",
        "slack",
        json!({
            "receive_only": false,
            "reply": "thread",
            "typing": false,
            "app_tools": true,
            "live_updates": true,
        }),
    )
    .await;
    live.follow_updates();
    live.look_up(&[NODES, READ_GUIDE]);

    let old = Incoming {
        sender: "U0TESTOTHER".to_owned(),
        text: "before".to_owned(),
        ..asked_as("1700000000.000300")
    };
    hear(&live.db.pool, &live.c, &old).await;
    let hold = live.hold();
    let pause = live.dir.path().join("pause");
    fs::write(&pause, "").expect("pause after tool use");
    let incoming = Incoming {
        text: "check nodes".to_owned(),
        ..asked_as("1700000000.000301")
    };
    assert_eq!(
        super::super::super::policy::refusal(&live.c, &incoming),
        None
    );
    let answering = async {
        live.process(&live.state, &incoming)
            .await
            .expect("process accepted human message");
    };
    let update = async {
        live.until_asked(1).await;
        fs::remove_file(&hold).expect("start app tool");
        until_replied(&live, 2).await;
        hear(&live.db.pool, &live.c, &edit(&old, "after")).await;
        fs::remove_file(&pause).expect("continue the answer");
    };
    let ((), ()) = tokio::join!(update, answering);
    assert_eq!(live.modes(), ["scoped"]);
    assert_eq!(live.replies().len(), 2);
    let reply = live.replies().remove(0).expect("app tool result");
    let result: Value = serde_json::from_str(&reply).expect("nodes JSON");
    assert_eq!(result["nodes"], json!([]));
    live.db.drop().await;
}

/// Reading a guide changes nothing, so an answer that did only that is still
/// written anew when a message it quotes is edited meanwhile.
#[tokio::test]
async fn an_answer_that_only_read_a_guide_still_follows_an_edit() {
    let mut live = Live::with(
        "Outdated.",
        "slack",
        json!({
            "receive_only": false,
            "reply": "thread",
            "typing": false,
            "app_tools": true,
        }),
    )
    .await;
    live.follow_updates();
    live.look_up(&[READ_GUIDE]);
    let old = Incoming {
        sender: "U0TESTOTHER".to_owned(),
        text: "before".to_owned(),
        ..asked_as("1700000000.000300")
    };
    hear(&live.db.pool, &live.c, &old).await;
    let pause = live.dir.path().join("pause");
    fs::write(&pause, "").expect("pause after tool use");
    let incoming = asked_as("1700000000.000301");
    let update = async {
        until_replied(&live, 1).await;
        fs::remove_file(live.dir.path().join("lookup")).expect("read it only once");
        hear(&live.db.pool, &live.c, &edit(&old, "after")).await;
        // The first run never gets to answer.
        live.until_asked(2).await;
        fs::write(live.dir.path().join("answer"), "Refreshed.").expect("a new answer");
        fs::remove_file(&pause).expect("continue the answer");
    };
    let (done, ()) = tokio::join!(live.process(&live.state, &incoming), update);
    assert_eq!(done, Ok(()));
    assert_eq!(live.modes(), ["scoped", "scoped"]);
    assert!(matches!(live.replies().as_slice(), [Ok(_)]));
    let prompts = live.asked();
    assert_eq!(texts(&prompts[0]["history"]), ["before"]);
    assert_eq!(texts(&prompts[1]["history"]), ["after"]);
    let systems = live.systems();
    assert_eq!(systems[0], systems[1], "refresh keeps the cacheable prefix");
    assert!(!systems[0].contains("\"before\"") && !systems[0].contains("\"after\""));
    let calls = live.calls();
    assert_eq!(names(&calls), ["chat.postMessage"]);
    assert_eq!(calls[0].1["text"], "Refreshed.");
    live.db.drop().await;
}

/// An answer reads the built-in guides its tool description names even where
/// everything else asks first and "Manage croffle" is off: reading one asks
/// nobody, sets nothing up, and posts nothing but the answer.
#[tokio::test]
async fn an_automatic_reply_reads_guides_without_a_permission_or_an_approval() {
    for (provider, incoming, post) in [
        ("discord", connect_request("600"), "channels/600/messages"),
        ("slack", asked("노션 연결해 줘"), "chat.postMessage"),
    ] {
        let live = Live::with(
            "Done.",
            provider,
            json!({
                "receive_only": false,
                "reply": "thread",
                "typing": false,
                "app_tools": true,
            }),
        )
        .await;
        store(
            &live,
            &settings::permissions_key(live.c.config.owner),
            json!({ "manage": false }),
        )
        .await;
        let state = live
            .state
            .clone()
            .with_approval_mode(crate::config::ApprovalMode::Manual);
        let guides = ["manage", "mcp", provider];
        let reads = guides.map(|name| format!("/skill {}", json!({ "op": "read", "name": name })));
        live.look_up(&reads.each_ref().map(String::as_str));
        live.process(&state, &incoming).await.expect("answer");

        assert_eq!(live.modes(), ["scoped"], "{provider}");
        let replies = live.replies();
        assert_eq!(replies.len(), guides.len(), "{provider}");
        for (name, reply) in guides.iter().zip(replies) {
            let guide: Value =
                serde_json::from_str(&reply.expect("a guide")).expect("a JSON answer");
            assert_eq!(guide["name"], *name);
            let content = guide["content"].as_str().expect("content");
            assert!(!content.trim().is_empty(), "{provider}: {name}");
        }
        assert!(approvals(&live).await.is_empty(), "{provider}");
        assert!(servers(&live).await.is_empty(), "{provider}");
        let posted: Vec<Value> = live
            .calls()
            .into_iter()
            .filter(|(method, _)| method == post)
            .map(|(_, mut body)| {
                let text = if provider == "slack" {
                    "text"
                } else {
                    "content"
                };
                body[text].take()
            })
            .collect();
        assert_eq!(posted, ["Done."], "{provider}");
        live.db.drop().await;
    }
}

/// Private chat history and lists, including notification destinations, are
/// only for a sender the connection shares both MEMORY and USER with.
#[tokio::test]
async fn private_chats_are_refused_where_memory_or_the_profile_is_withheld() {
    let mut live = Live::with(
        "Done.",
        "discord",
        json!({
            "receive_only": false, "reply": "thread", "typing": false, "app_tools": true,
            "memory": true, "user_profile": true, "memory_scope": "all",
            "memory_in_rooms": true,
        }),
    )
    .await;
    sqlx::query(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title) \
         VALUES ($1, false, 'Private destination')",
    )
    .bind(live.c.config.owner)
    .execute(&live.db.pool)
    .await
    .expect("private chat");
    live.look_up(&[
        r#"/manage {"op":"history","body":{"session_id":1,"before":1}}"#,
        r#"/manage {"op":"chats"}"#,
        r#"/notify {"op":"list"}"#,
        r#"/history {"op":"recall","q":"apollo"}"#,
    ]);
    let all = live.c.config.rules.clone();
    let mut withheld = vec![all.clone(); 3];
    withheld[0].memory = false;
    withheld[1].user_profile = false;
    withheld[2].memory_scope = "selected".to_owned();
    for (id, rules) in (600..).zip(withheld) {
        live.c.config.rules = rules;
        live.process(&live.state, &connect_request(&id.to_string()))
            .await
            .expect("a refused recall does not fail the answer");
        let replies = live.replies();
        let refused = Err("forbidden".to_owned());
        assert_eq!(replies[replies.len() - 4..], vec![refused; 4], "{id}");
    }
    live.c.config.rules = all;
    live.process(&live.state, &connect_request("610"))
        .await
        .expect("answer");
    let mut replies = live.replies();
    let found = replies.pop().expect("a reply").expect("a recall");
    let found: Value = serde_json::from_str(&found).expect("JSON");
    assert_eq!(found["results"], json!([]));
    let destinations = replies.pop().expect("a reply").expect("notification chats");
    let destinations: Value = serde_json::from_str(&destinations).expect("JSON");
    assert!(
        destinations["chats"]
            .as_array()
            .expect("notification chats")
            .iter()
            .any(|chat| chat["title"] == "Private destination"),
        "{destinations}"
    );
    let chats = replies.pop().expect("a reply").expect("the chats");
    let chats: Value = serde_json::from_str(&chats).expect("JSON");
    assert!(chats["chats"].is_array(), "{chats}");
    assert!(approvals(&live).await.is_empty());
    live.db.drop().await;
}

async fn delayed_channel_card(live: &Live) -> String {
    delayed_channel_card_after_save(live, None).await
}

/// Saves while the original turn still waits for its open question.
async fn delayed_channel_card_after_save(live: &Live, rename: Option<bool>) -> String {
    live.look_up(&[
        r#"/ask {"title":"Report","questions":[{"id":"tone","type":"text","title":"Tone?"}]}"#,
    ]);
    let incoming = connect_request("680");
    let (processed, request) = tokio::join!(live.process(&live.state, &incoming), async {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let request: Option<String> = sqlx::query_scalar(
                    "SELECT request_id FROM croffle.asking WHERE status = 'pending'",
                )
                .fetch_optional(&live.db.pool)
                .await
                .expect("open card");
                if let Some(request) = request {
                    if let Some(rename) = rename {
                        save_display_name(live, rename).await;
                    }
                    sqlx::query(
                        "UPDATE croffle.asking SET created_at = now() - interval '2 minutes' \
                         WHERE request_id = $1",
                    )
                    .bind(&request)
                    .execute(&live.db.pool)
                    .await
                    .expect("release card");
                    return request;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("a question in time")
    });
    processed.expect("channel answer");
    request
}

fn channel_answer(request: &str) -> Value {
    json!({"request_id":request,"status":"answered",
        "answers":{"tone":{"state":"answered","value":"Dry"}}})
}

async fn save_display_name(live: &Live, rename: bool) {
    let mut config = live.c.config.clone();
    if rename {
        config.name = "Renamed".to_owned();
    }
    registry::save(
        &live.db.pool,
        live.c.sponsor,
        Some(&live.c.id),
        Some(live.c.revision),
        config,
        None,
    )
    .await
    .expect("save connection");
}

#[tokio::test]
async fn name_only_and_identical_saves_keep_running_tools_authorized() {
    for rename in [false, true] {
        let live = with_setup(true, "auto").await;
        live.look_up(&[NODES]);
        let hold = live.hold();
        let saving = async {
            live.until_asked(1).await;
            save_display_name(&live, rename).await;
            fs::remove_file(&hold).expect("continue tool call");
        };
        let incoming = connect_request("681");
        let ((), processed) = tokio::join!(saving, live.process(&live.state, &incoming));
        processed.expect("answer after save");
        let reply = live.replies().remove(0).expect("nodes remain authorized");
        let nodes: Value = serde_json::from_str(&reply).expect("nodes JSON");
        assert_eq!(nodes["nodes"], json!([]));
        live.db.drop().await;
    }
}

#[tokio::test]
async fn delayed_channel_answers_survive_name_only_and_identical_saves() {
    for rename in [false, true] {
        let live = with_setup(true, "auto").await;
        let person = Person::of(&live).await;
        let request = delayed_channel_card_after_save(&live, Some(rename)).await;
        person
            .post(RpcMethod::QuestionAnswer, &channel_answer(&request))
            .await;
        live.look_up(&[NODES]);
        assert_eq!(
            crate::chat::schedule::pass(&live.state.chat, &crate::channels::Channels::default())
                .await,
            Ok(1),
        );
        let reply = live
            .replies()
            .pop()
            .expect("tool reply")
            .expect("authorized");
        let nodes: Value = serde_json::from_str(&reply).expect("nodes JSON");
        assert_eq!(nodes["nodes"], json!([]));
        live.db.drop().await;
    }
}

#[tokio::test]
async fn delayed_channel_answers_keep_the_senders_private_read_policy() {
    for (memory, profile) in [(false, false), (false, true), (true, false)] {
        let live = Live::with(
            "Done.",
            "discord",
            json!({
                "receive_only":false, "reply":"thread", "typing":false, "app_tools":true,
                "memory":memory, "user_profile":profile, "memory_scope":"all",
                "memory_in_rooms":true,
            }),
        )
        .await;
        let person = Person::of(&live).await;
        let request = delayed_channel_card(&live).await;
        person
            .post(RpcMethod::QuestionAnswer, &channel_answer(&request))
            .await;
        let (memory_id,): (i64,) =
            sqlx::query_as("SELECT memory_document_id FROM croffle.bot_contexts WHERE bot_id = $1")
                .bind(live.c.config.owner)
                .fetch_one(&live.db.pool)
                .await
                .expect("memory");
        let user_id: i64 =
            sqlx::query_scalar("SELECT id FROM croffle.documents WHERE bot_id IS NULL")
                .fetch_one(&live.db.pool)
                .await
                .expect("profile");
        let read = format!(
            "/doc {}",
            json!({
                "op":"read","id":if memory { user_id } else { memory_id },
            })
        );
        live.look_up(&[
            r#"/history {"op":"recall","q":"report"}"#,
            r#"/manage {"op":"chats"}"#,
            &read,
            DOC_CONTEXT,
        ]);
        assert_eq!(
            crate::chat::schedule::pass(&live.state.chat, &crate::channels::Channels::default())
                .await,
            Ok(1),
        );
        let replies = live.replies();
        let replies = &replies[replies.len() - 4..];
        for reply in &replies[..3] {
            assert_eq!(reply, &Err("forbidden".to_owned()));
        }
        if !memory && !profile {
            assert_eq!(replies[3], Err("forbidden".to_owned()));
        } else {
            let context: Value =
                serde_json::from_str(replies[3].as_ref().expect("scoped context")).expect("JSON");
            assert_eq!(context.get("memory").is_some(), memory);
            assert_eq!(context.get("user").is_some(), profile);
        }
        live.db.drop().await;
    }
}

#[tokio::test]
async fn channel_schedules_outlive_connection_changes_and_keep_private_read_policy() {
    for shared in [false, true] {
        let live = Live::with(
            "Done.",
            "discord",
            json!({
                "receive_only":false, "reply":"thread", "typing":false, "app_tools":true,
                "memory":shared, "user_profile":shared, "memory_scope":"all",
                "memory_in_rooms":true,
            }),
        )
        .await;
        approve(&live, "schedules", "auto").await;
        live.look_up(&[
            r#"/schedule {"op":"create","kind":"prompt","text":"Check the report","after_seconds":60}"#,
        ]);
        live.process(&live.state, &connect_request("690"))
            .await
            .expect("schedule created in a channel turn");
        let created: Value =
            serde_json::from_str(live.replies()[0].as_ref().expect("schedule creation"))
                .expect("schedule JSON");
        let schedule = created["id"].as_i64().expect("schedule ID");
        sqlx::query("UPDATE croffle.channel_connections SET revision = revision + 1 WHERE id = $1")
            .bind(&live.c.id)
            .execute(&live.db.pool)
            .await
            .expect("change the connection");
        sqlx::query(
            "UPDATE croffle.schedules SET due_at = now() - interval '1 second' WHERE id = $1",
        )
        .bind(schedule)
        .execute(&live.db.pool)
        .await
        .expect("schedule is due");
        // Fully shared schedules use the ordinary saved-chat runner.
        let cli = live.dir.path().join("claude");
        let script = fs::read_to_string(&cli).expect("fake CLI");
        fs::write(
            &cli,
            script
                .replace(
                    "[ \"$unsaved$strict$bare\" = 111 ] || exit 3",
                    "[ \"$strict$bare\" = 11 ] || exit 3",
                )
                .replace(" | *system-prompt*", "")
                .replace(
                    r#"\"result\":\"$answer\"}"#,
                    r#"\"result\":\"$answer\",\"session_id\":\"12345678-1234-4234-8234-123456789abc\"}"#,
                ),
        )
        .expect("allow saved and unsaved runs");
        live.look_up(&[r#"/history {"op":"recall","q":"report"}"#, DOC_CONTEXT]);
        assert_eq!(
            crate::chat::schedule::pass(&live.state.chat, &crate::channels::Channels::default())
                .await,
            Ok(1),
        );
        let replies = live.replies();
        let terminal: (String, String) = sqlx::query_as(
            "SELECT kind, text FROM croffle.events WHERE kind IN ('assistant', 'ai_failed') \
             ORDER BY cursor DESC LIMIT 1",
        )
        .fetch_one(&live.db.pool)
        .await
        .expect("scheduled reply");
        assert_eq!(
            terminal.0, "assistant",
            "shared={shared}; terminal={terminal:?}",
        );
        let replies = &replies[replies.len() - 2..];
        for reply in replies {
            if shared {
                assert!(reply.is_ok(), "{reply:?}");
            } else {
                assert_eq!(reply, &Err("forbidden".to_owned()));
            }
        }
        live.db.drop().await;
    }
}

#[tokio::test]
async fn delayed_channel_answers_require_an_unchanged_enabled_connection() {
    for change in ["remove", "disable", "narrow", "generation", "sponsor"] {
        for answered_first in [false, true] {
            let live = with_setup(true, "auto").await;
            let person = Person::of(&live).await;
            let request = delayed_channel_card(&live).await;
            if answered_first {
                person
                    .post(RpcMethod::QuestionAnswer, &channel_answer(&request))
                    .await;
            }
            let statement = match change {
                "remove" => "DELETE FROM croffle.channel_connections WHERE id = $1",
                "disable" => {
                    "UPDATE croffle.channel_connections SET config = \
                    jsonb_set(config, '{enabled}', 'false') WHERE id = $1"
                }
                "narrow" => {
                    "UPDATE croffle.channel_connections SET revision = revision + 1, \
                    config = jsonb_set(config, '{rules,app_tools}', 'false') WHERE id = $1"
                }
                "generation" => {
                    "UPDATE croffle.channel_connections SET generation = \
                    CASE WHEN generation = repeat('a', 64) THEN repeat('b', 64) \
                    ELSE repeat('a', 64) END WHERE id = $1"
                }
                "sponsor" => {
                    "UPDATE croffle.channel_connections SET sponsor = \
                    (SELECT max(id) FROM croffle.devices WHERE kind <> 'node') WHERE id = $1"
                }
                _ => unreachable!("known connection change"),
            };
            sqlx::query(statement)
                .bind(&live.c.id)
                .execute(&live.db.pool)
                .await
                .expect("change connection authority");
            if !answered_first {
                let response = crate::rpc::testing::invoke(
                    person.addr,
                    &person.key,
                    RpcMethod::QuestionAnswer,
                    Some(&channel_answer(&request)),
                )
                .await;
                assert_eq!(response.status, 409);
            }
            assert_eq!(
                crate::chat::schedule::pass(
                    &live.state.chat,
                    &crate::channels::Channels::default()
                )
                .await,
                Ok(0),
            );
            let (status, answers): (String, Option<String>) =
                sqlx::query_as("SELECT status, answers FROM croffle.asking WHERE request_id = $1")
                    .bind(&request)
                    .fetch_one(&live.db.pool)
                    .await
                    .expect("closed card");
            assert_eq!(status, "interrupted");
            assert_eq!(answers, None);
            live.db.drop().await;
        }
    }
}

/// More calls than may start at once wait, and failures leave the answer to be
/// posted, also after a refusal the model heeds. One that repeats a failing
/// call against every refusal is ended without a post, and the next message is
/// answered.
#[tokio::test]
async fn an_answer_that_runs_away_is_ended_and_the_next_one_posted() {
    let live = with_setup(false, "auto").await;
    let ran = |live: &Live| {
        let replies = live.replies();
        fs::remove_file(live.dir.path().join("replies")).expect("forget the replies");
        replies
    };
    let failed = |reply: &Result<String, String>, fault: &str| {
        reply.as_ref().is_err_and(|told| told.starts_with(fault))
    };
    let posts = |live: &Live| {
        let calls = live.calls();
        calls.iter().any(|(_, body)| body["content"] == "Done.")
    };

    live.look_up(&[READ_GUIDE; 23]);
    let start = tokio::time::Instant::now();
    live.process(&live.state, &connect_request("700"))
        .await
        .expect("an answer after a quick batch");
    assert!(start.elapsed() >= Duration::from_secs(3));
    let replies = ran(&live);
    assert_eq!(replies.len(), 23);
    assert!(replies.iter().all(Result::is_ok), "{replies:?}");
    assert!(posts(&live));

    let reads: Vec<String> = (0..12).map(|n| format!("/run ls {n}")).collect();
    live.look_up(&reads.iter().map(String::as_str).collect::<Vec<_>>());
    live.process(&live.state, &connect_request("701"))
        .await
        .expect("an answer after failures");
    let replies = ran(&live);
    assert!(replies.iter().all(|reply| failed(reply, "unavailable")));
    let noted = |reply: &&Result<String, String>| **reply != Err("unavailable".to_owned());
    assert_eq!(
        (replies.len(), replies.iter().filter(noted).count()),
        (12, 3)
    );
    assert!(posts(&live));

    live.look_up(&["/run ls"; 21]);
    live.process(&live.state, &connect_request("702"))
        .await
        .expect("an answer after a refusal");
    let replies = ran(&live);
    assert!(
        replies[..20]
            .iter()
            .all(|reply| failed(reply, "unavailable"))
    );
    assert!(failed(&replies[20], "runaway: "), "{replies:?}");
    assert!(posts(&live));

    live.look_up(&["/run ls"; 300]);
    let ended = live.process(&live.state, &connect_request("703")).await;
    assert_eq!(ended.err(), Some(Fault::Runaway));
    let replies = ran(&live);
    let refused = replies[20..].len();
    assert!((5..=200).contains(&refused), "{refused}");
    assert!(replies[20..].iter().all(|reply| failed(reply, "runaway: ")));
    assert!(!posts(&live));

    let endings: Vec<String> = sqlx::query_scalar(
        "SELECT text FROM croffle.events WHERE kind = 'ai_failed' ORDER BY cursor",
    )
    .fetch_all(&live.db.pool)
    .await
    .expect("endings");
    assert_eq!(endings, ["runaway"]);
    let open: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.sessions WHERE ai_turn IS NOT NULL")
            .fetch_one(&live.db.pool)
            .await
            .expect("open turns");
    assert_eq!(open, 0);

    fs::remove_file(live.dir.path().join("lookup")).expect("no more tool calls");
    live.process(&live.state, &connect_request("704"))
        .await
        .expect("the next answer");
    live.db.drop().await;
}

/// Searches of the CLI's own have already run, so a quick batch of them, even
/// after a full burst of tool calls and with failures in a row, leaves the
/// answer to be posted. Only going on past the total of 1000 ends it.
#[tokio::test]
async fn a_fast_batch_of_web_searches_is_answered_up_to_the_total() {
    let live = with_setup(false, "auto").await;
    let search = |searches: usize| {
        let frames: String = (0..searches)
            .flat_map(|n| {
                [
                    json!({"type": "assistant", "message": {"role": "assistant", "content": [
                        {"type": "tool_use", "id": format!("s{n}"), "name": "WebSearch",
                            "input": {"query": format!("page {n}")}},
                    ]}}),
                    json!({"type": "user", "message": {"role": "user", "content": [
                        {"type": "tool_result", "tool_use_id": format!("s{n}"),
                            "is_error": n < 5, "content": "found"},
                    ]}}),
                ]
            })
            .map(|frame| format!("{frame}\n"))
            .collect();
        fs::write(live.dir.path().join("frames"), frames).expect("search the web");
    };
    let logged = async |kind: &str| -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM croffle.events WHERE kind = $1")
            .bind(kind)
            .fetch_one(&live.db.pool)
            .await
            .expect("the log")
    };

    live.look_up(&[READ_GUIDE; 8]);
    search(20);
    live.process(&live.state, &connect_request("710"))
        .await
        .expect("an answer after the searches");
    assert_eq!(live.replies().len(), 8);
    assert!(live.replies().iter().all(Result::is_ok));
    assert_eq!(logged("ai_tool").await, 28);
    assert_eq!(logged("error").await, 5);
    assert_eq!(live.calls().pop().expect("a post").1["content"], "Done.");

    fs::remove_file(live.dir.path().join("lookup")).expect("no more tool calls");
    search(1201);
    let ended = live.process(&live.state, &connect_request("711")).await;
    assert_eq!(ended.err(), Some(Fault::Runaway));
    assert!(logged("ai_tool").await <= 28 + 1200);
    let calls = live.calls();
    assert!(
        calls.iter().all(|(_, body)| body.get("content").is_none()),
        "nothing is posted: {calls:?}"
    );
    live.db.drop().await;
}

/// A manual screen decision is bound to the channel turn and its explicit
/// node. Denying it dispatches no action and releases the hidden turn lease.
#[tokio::test]
async fn a_channel_screen_tool_waits_for_and_honors_manual_denial() {
    let mut live = Live::with(
        "Done.",
        "slack",
        json!({
            "receive_only": false,
            "reply": "thread",
            "typing": false,
            "app_tools": true,
        }),
    )
    .await;
    live.c.config.all_users = true;
    let node: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash, name) \
         VALUES ('node', $1, 'channel screen') RETURNING id",
    )
    .bind(vec![17u8; 32])
    .fetch_one(&live.db.pool)
    .await
    .expect("add an offline node");
    crate::nodes::grant(&live.db.pool, node, crate::node_wire::SCREEN)
        .await
        .expect("grant screen");
    let action = format!(r#"/computer@{node} {{"type":"list_windows"}}"#);
    live.look_up(&[&action]);
    let incoming = Incoming {
        text: "show windows".to_owned(),
        ..asked_as("1700000000.000305")
    };
    assert_eq!(
        super::super::super::policy::refusal(&live.c, &incoming),
        None
    );
    let hold = live.hold();
    let state = live
        .state
        .clone()
        .with_approval_mode(crate::config::ApprovalMode::Manual);
    let answering = async {
        live.process(&state, &incoming)
            .await
            .expect("process accepted human message");
    };
    let approval = async {
        live.until_asked(1).await;
        fs::remove_file(&hold).expect("start the app tool");
        timeout(Duration::from_secs(5), async {
            loop {
                if let Some(id) = sqlx::query_scalar::<_, i64>(
                    "SELECT id FROM croffle.approvals \
                     WHERE action = $1 AND state = 'pending' ORDER BY id DESC LIMIT 1",
                )
                .bind(&action)
                .fetch_optional(&live.db.pool)
                .await
                .expect("find approval")
                {
                    live.state
                        .chat
                        .decide(live.c.sponsor, id, false)
                        .await
                        .expect("deny screen action");
                    break id;
                }
                sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("channel approval was not requested")
    };
    let (approval, ()) = tokio::join!(approval, answering);
    assert!(matches!(live.replies().as_slice(), [Err(_)]));
    let (state, turn): (String, Option<i64>) = sqlx::query_as(
        "SELECT a.state, s.ai_turn FROM croffle.approvals a \
         JOIN croffle.sessions s ON s.id = a.session_id WHERE a.id = $1",
    )
    .bind(approval)
    .fetch_one(&live.db.pool)
    .await
    .expect("approval and channel lease");
    assert_eq!(state, "denied");
    assert_eq!(turn, None);
    live.db.drop().await;
}

/// A Discord turn can persist an explicit MEMORY fact and bot identity with
/// normal document tools, then recall both in a fresh turn while USER is off.
#[tokio::test]
async fn discord_doc_tools_remember_facts_and_identity_without_exposing_other_profiles() {
    let live = Live::with(
        "Remembered.",
        "discord",
        json!({
            "receive_only": false,
            "reply": "thread",
            "typing": false,
            "app_tools": true,
            "memory": true,
            "user_profile": false,
            "memory_scope": "all",
            "memory_in_rooms": true,
        }),
    )
    .await;
    let other = live
        .state
        .chat
        .create(live.c.sponsor, "Other profile")
        .await
        .expect("create an independent bot");
    let other_bot = live
        .state
        .chat
        .session_bot(live.c.sponsor, other)
        .await
        .expect("other profile bot");
    let (memory_id, memory_version, soul_id, soul_version): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT m.id, m.version, s.id, s.version \
             FROM croffle.bot_contexts c \
             JOIN croffle.documents m ON m.id = c.memory_document_id \
             JOIN croffle.documents s ON s.id = c.soul_document_id \
             WHERE c.bot_id = $1",
    )
    .bind(live.c.config.owner)
    .fetch_one(&live.db.pool)
    .await
    .expect("owner documents");
    let other_memory_id: i64 =
        sqlx::query_scalar("SELECT memory_document_id FROM croffle.bot_contexts WHERE bot_id = $1")
            .bind(other_bot)
            .fetch_one(&live.db.pool)
            .await
            .expect("other bot memory");
    sqlx::query("UPDATE croffle.documents SET content = $2 WHERE id = $1")
        .bind(memory_id)
        .bind("Apollo release decision: Friday.")
        .execute(&live.db.pool)
        .await
        .expect("seed own memory");
    sqlx::query("UPDATE croffle.documents SET content = 'My name is Assistant.' WHERE id = $1")
        .bind(soul_id)
        .execute(&live.db.pool)
        .await
        .expect("seed own SOUL");
    sqlx::query("UPDATE croffle.documents SET content = $2 WHERE id = $1")
        .bind(other_memory_id)
        .bind("OTHER PROFILE SECRET")
        .execute(&live.db.pool)
        .await
        .expect("seed other memory");
    sqlx::query(
        "UPDATE croffle.documents SET content = 'USER PROFILE SECRET' WHERE bot_id IS NULL",
    )
    .execute(&live.db.pool)
    .await
    .expect("seed shared profile");

    let memory_edit = format!(
        "/doc {}",
        json!({
            "op": "edit",
            "id": memory_id,
            "version": memory_version,
            "content": "Apollo release decision: Friday. The user explicitly asked me to remember this.",
        }),
    );
    let soul_edit = format!(
        "/doc {}",
        json!({
            "op": "edit",
            "id": soul_id,
            "version": soul_version,
            "content": "My name is Bell, as the user explicitly requested.",
        }),
    );
    let foreign_edit = format!(
        "/doc {}",
        json!({
            "op": "edit",
            "id": other_memory_id,
            "version": 1,
            "content": "overwritten by another profile",
        }),
    );
    let rename = format!(
        "/doc {}",
        json!({"op":"edit","id":soul_id,"version":soul_version + 1,"bot_name":"Bell"}),
    );
    live.look_up(&[
        DOC_CONTEXT,
        &memory_edit,
        &soul_edit,
        &foreign_edit,
        &rename,
    ]);
    let first = Incoming {
        id: "601".to_owned(),
        room: GUILD_ROOM.to_owned(),
        sender: GUILD_USER.to_owned(),
        text: "이제 네 이름은 벨이야. 기억을 바꾸라고.".to_owned(),
        mentioned: true,
        ..Incoming::default()
    };
    let auto = live
        .state
        .clone()
        .with_approval_mode(crate::config::ApprovalMode::Auto);
    live.process(&auto, &first)
        .await
        .expect("process explicit Discord memory request");
    assert_eq!(live.modes(), ["scoped"]);
    let replies = live.replies();
    assert_eq!(replies.len(), 5);
    assert!(replies[4].is_ok(), "a person renames the bot as in the app");
    assert_eq!(
        bot_name(&live.db.pool, live.c.config.owner)
            .await
            .expect("owner"),
        "Bell"
    );
    let context: Value =
        serde_json::from_str(replies[0].as_ref().expect("context")).expect("context JSON");
    assert_eq!(context["memory"]["id"], memory_id);
    assert!(
        context["memory"]["content"]
            .as_str()
            .expect("memory content")
            .contains("Apollo release decision")
    );
    assert!(
        context["soul"]["content"]
            .as_str()
            .expect("SOUL content")
            .contains("My name is Assistant")
    );
    assert!(context.get("user").is_none(), "USER profile was opted out");
    let read: Value = serde_json::from_str(replies[1].as_ref().expect("read")).expect("read JSON");
    assert_eq!(read["id"], memory_id);
    assert!(
        read["content"]
            .as_str()
            .expect("read content")
            .contains("Apollo release decision")
    );
    assert!(
        replies[2].is_ok(),
        "the requested memory and identity are writable"
    );
    assert!(
        replies[3].is_err(),
        "a different bot's document is not writable"
    );

    let own_content: String =
        sqlx::query_scalar("SELECT content FROM croffle.documents WHERE id = $1")
            .bind(memory_id)
            .fetch_one(&live.db.pool)
            .await
            .expect("updated own memory");
    let own_soul: String =
        sqlx::query_scalar("SELECT content FROM croffle.documents WHERE id = $1")
            .bind(soul_id)
            .fetch_one(&live.db.pool)
            .await
            .expect("updated SOUL");
    let other_content: String =
        sqlx::query_scalar("SELECT content FROM croffle.documents WHERE id = $1")
            .bind(other_memory_id)
            .fetch_one(&live.db.pool)
            .await
            .expect("untouched other memory");
    assert!(own_content.contains("explicitly asked me to remember"));
    assert!(own_soul.contains("My name is Bell"));
    assert_eq!(other_content, "OTHER PROFILE SECRET");

    live.look_up(&[DOC_CONTEXT]);
    let next = Incoming {
        id: "602".to_owned(),
        text: "What did I ask you to remember, and what is your name?".to_owned(),
        ..first
    };
    live.process(&auto, &next)
        .await
        .expect("fresh Discord turn recalls documents");
    assert_eq!(live.modes(), ["scoped", "scoped"]);
    let next_context: Value = serde_json::from_str(
        live.replies()
            .last()
            .and_then(|result| result.as_ref().ok())
            .expect("fresh context"),
    )
    .expect("fresh context JSON");
    assert!(
        next_context["memory"]["content"]
            .as_str()
            .expect("fresh memory content")
            .contains("explicitly asked me to remember")
    );
    assert!(
        next_context["soul"]["content"]
            .as_str()
            .expect("fresh SOUL content")
            .contains("My name is Bell")
    );
    assert!(!next_context.to_string().contains("USER PROFILE SECRET"));
    assert!(!next_context.to_string().contains("OTHER PROFILE SECRET"));
    let asked = live.asked();
    let prompt = asked.last().expect("fresh prompt");
    assert!(
        prompt["memory"]
            .as_str()
            .expect("prompt memory")
            .contains("explicitly asked me to remember")
    );
    assert!(
        !prompt["memory"]
            .as_str()
            .expect("prompt memory")
            .contains("USER PROFILE SECRET")
    );
    assert!(!prompt.to_string().contains("OTHER PROFILE SECRET"));
    live.db.drop().await;
}

/// `/doc` is not a route around a user's MEMORY and USER profile opt-outs.
#[tokio::test]
async fn channel_document_tools_deny_access_when_private_context_is_off() {
    let live = Live::with(
        "No private context.",
        "discord",
        json!({
            "receive_only": false,
            "reply": "thread",
            "typing": false,
            "app_tools": true,
            "memory": false,
            "user_profile": false,
        }),
    )
    .await;
    live.look_up(&[DOC_CONTEXT]);
    let incoming = Incoming {
        id: "603".to_owned(),
        room: GUILD_ROOM.to_owned(),
        sender: GUILD_USER.to_owned(),
        text: "read your private profile".to_owned(),
        mentioned: true,
        ..Incoming::default()
    };
    live.process(&live.state, &incoming)
        .await
        .expect("a denied tool does not fail the channel reply");
    assert_eq!(live.modes(), ["scoped"]);
    assert_eq!(live.replies().len(), 1);
    assert!(
        live.replies()[0].is_err(),
        "opted-out documents stay inaccessible"
    );
    let data = live.asked().pop().expect("prompt data");
    assert!(data.get("memory").is_none());
    assert!(data.get("user_profile").is_none());
    live.db.drop().await;
}

/// The CLI's own web search is there with Computer use on Auto, as in the
/// app, and is logged like a tool call; on Manual it is not.
#[tokio::test]
async fn web_search_follows_computer_use_and_does_not_end_the_answer() {
    let live = with_setup(false, "auto").await;
    let used = [
        json!({"type": "assistant", "message": {"role": "assistant", "content": [
            {"type": "tool_use", "id": "s", "name": "WebSearch", "input": {"query": "seasons"}},
        ]}}),
        json!({"type": "user", "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "s", "content": "found"},
        ]}, "tool_use_result": {"results": [
            {"content": [{"title": "Seasons", "url": "https://example.com/a"}]},
        ]}}),
    ];
    let frames = live.dir.path().join("frames");
    fs::write(&frames, format!("{}\n{}\n", used[0], used[1])).expect("search the web");
    live.process(&live.state, &connect_request("600"))
        .await
        .expect("an answer after a search");
    let offered = || {
        let web = fs::read_to_string(live.dir.path().join("web")).unwrap_or_default();
        web.lines().count()
    };
    assert_eq!(offered(), 1);
    let logged: Vec<(String, String)> = sqlx::query_as(
        "SELECT kind, text FROM croffle.events \
         WHERE kind IN ('ai_tool', 'result', 'error') ORDER BY cursor",
    )
    .fetch_all(&live.db.pool)
    .await
    .expect("the log");
    let label = r#"/web search {"query":"seasons","sources":["example.com"]}"#;
    let entry = |kind: &str, text: &str| (kind.to_owned(), text.to_owned());
    assert_eq!(logged, [entry("ai_tool", label), entry("result", "ok")]);
    let posted = live.calls().pop().expect("a post");
    assert_eq!(posted.1["content"], "Done.");

    fs::remove_file(&frames).expect("no more searches");
    approve(&live, "computer", "manual").await;
    live.process(&live.state, &connect_request("601"))
        .await
        .expect("answer");
    assert_eq!(live.modes(), ["scoped", "scoped"]);
    assert_eq!(offered(), 1);
    live.db.drop().await;
}
