//! What a paired device does with skills: `POST /api/skills`, and what the
//! bots' profiles then show of the shared ones. Another bot's profile never
//! shows the chats a shared skill came from, and another account sees none of
//! it.

use crate::support::TestDb;
use croffle_engine::db::{self, PgPool};
use serde_json::{Value, json};

use crate::support::Harness;
use crate::support::accounts::{self, Device};

const PATH: &str = "/api/skills";
const PROFILE: &str = "/api/bots/profile";
const DOCUMENTS: &str = "/api/documents";

/// Two bots of the first account.
struct Env {
    harness: Harness,
    _fakes: crate::fakes::Fakes,
    device: Device,
    /// The bot's ID and its chat.
    bot: (i64, i64),
    other: (i64, i64),
}

impl Env {
    async fn start() -> Self {
        let (harness, fakes) = accounts::start().await;
        let device = Device::owner(&harness).await;
        let bot = add(&device, "Finch").await;
        let other = add(&device, "Wren").await;
        Self {
            harness,
            _fakes: fakes,
            device,
            bot,
            other,
        }
    }

    fn pool(&self) -> &PgPool {
        &self.harness.pool
    }

    async fn ask(&self, body: Value) -> Value {
        self.device.post(PATH, &body).await
    }

    async fn refused(&self, body: Value, status: u16) {
        let response = self.device.write(PATH, &body).await;
        assert_eq!(response.status, status, "{body}: {response:?}");
    }

    /// Creates an enabled skill of `bot`, or a shared one from it.
    async fn create(&self, title: &str, bot: i64, shared: bool) -> Value {
        self.ask(json!({
            "op": "create", "title": title, "summary": "When asked", "content": "1. Test",
            "shared": shared, "enabled": true, "bot_id": bot,
        }))
        .await
    }

    /// The titles of the shared skills in the list, and how many there are.
    async fn shared(&self) -> (Vec<String>, Value) {
        let listed = self
            .ask(json!({"op": "list", "offset": 0, "limit": 50}))
            .await;
        let titles = listed["items"].as_array().expect("items").iter();
        let titles = titles.map(|skill| skill["title"].as_str().expect("title").to_owned());
        (titles.collect(), listed["total"].clone())
    }

    /// The first page of all skills that `filter` leaves, private ones included.
    async fn filtered(&self, filter: Value) -> Value {
        let mut body = json!({"op": "list", "offset": 0, "limit": 50, "include_private": true});
        for (field, value) in filter.as_object().expect("filter") {
            body[field] = value.clone();
        }
        self.ask(body).await
    }

    /// The skills in the profile of `bot`.
    async fn profile(&self, bot: i64) -> Vec<Value> {
        let body = json!({"op": "list", "section": "skills", "bot_id": bot, "q": "",
                          "offset": 0, "limit": 50});
        let listed = self.device.post(PROFILE, &body).await;
        listed["items"].as_array().expect("items").clone()
    }

    async fn latest(&self) -> i64 {
        sqlx::query_scalar("SELECT COALESCE(max(cursor), 0) FROM croffle.events")
            .fetch_one(self.pool())
            .await
            .expect("newest event")
    }

    /// Bot and document of each change announced after `cursor`.
    async fn announced(&self, cursor: i64) -> Vec<(i64, String)> {
        sqlx::query_as(
            "SELECT bot_id, text FROM croffle.events \
             WHERE cursor > $1 AND kind = 'document_changed' ORDER BY cursor",
        )
        .bind(cursor)
        .fetch_all(self.pool())
        .await
        .expect("changes")
    }

    async fn finish(self) {
        accounts::finish(self.harness).await;
    }
}

async fn add(device: &Device, name: &str) -> (i64, i64) {
    let session = device.bot(name).await["session_id"]
        .as_i64()
        .expect("chat ID");
    let bots = device.get("/api/bots").await;
    let bot = bots
        .as_array()
        .expect("bots")
        .iter()
        .find(|bot| bot["session_id"] == session)
        .expect("the new bot")["id"]
        .as_i64()
        .expect("bot ID");
    (bot, session)
}

/// A request `op` on `skill` at its version.
fn on(op: &str, skill: &Value) -> Value {
    json!({"op": op, "id": skill["id"], "version": skill["version"]})
}

/// A batch of `action` on `skills`, each at its version.
fn batch<'a>(action: &str, skills: impl IntoIterator<Item = &'a Value>) -> Value {
    let skills: Vec<_> = skills
        .into_iter()
        .map(|skill| json!({"id": skill["id"], "version": skill["version"]}))
        .collect();
    json!({"op": "batch", "action": action, "skills": skills})
}

/// The titles of a list, in its order.
fn titles(listed: &Value) -> Vec<&str> {
    let items = listed["items"].as_array().expect("items").iter();
    items
        .map(|skill| skill["title"].as_str().expect("title"))
        .collect()
}

/// How many skills match, are on, and are off.
fn counts(listed: &Value) -> [i64; 3] {
    ["total", "enabled", "disabled"].map(|field| listed[field].as_i64().expect("count"))
}

/// One save turns on exactly the saved text; the switch alone keeps the text;
/// an older version changes nothing.
#[tokio::test]
async fn a_device_saves_and_enables_in_one_step() {
    let env = Env::start().await;
    let bot = env.bot.0;
    let before = env.latest().await;
    let own = env.create("Deploy", bot, false).await;
    let id = own["id"].to_string();
    assert_eq!(
        (
            &own["version"],
            &own["enabled"],
            &own["shared"],
            &own["bot_id"]
        ),
        (&json!(1), &json!(true), &json!(false), &json!(bot))
    );
    assert_eq!(env.announced(before).await, [(bot, id.clone())]);
    let (approval, by): (Option<i64>, i64) = sqlx::query_as(
        "SELECT approval_id, approved_by FROM croffle.skill_activations WHERE document_id = $1",
    )
    .bind(own["id"].as_i64())
    .fetch_one(env.pool())
    .await
    .expect("the binding");
    assert_eq!((approval, by), (None, env.device.number));

    let mut save = on("update", &own);
    save["content"] = json!("2. Ship");
    save["enabled"] = json!(true);
    let before = env.latest().await;
    let saved = env.ask(save.clone()).await;
    assert_eq!(
        (&saved["version"], &saved["enabled"]),
        (&json!(2), &json!(true))
    );
    assert_eq!(env.announced(before).await, [(bot, id.clone())], "once");
    env.refused(save, 409).await;
    for op in ["enable", "disable", "promote", "demote", "delete"] {
        env.refused(on(op, &own), 409).await;
    }

    let mut same = on("update", &saved);
    same["content"] = json!("2. Ship");
    same["enabled"] = json!(false);
    let off = env.ask(same).await;
    assert_eq!(
        (&off["version"], &off["enabled"]),
        (&json!(2), &json!(false))
    );
    let on_again = env.ask(on("enable", &off)).await;
    assert_eq!(on_again["enabled"], true);

    let read = env.ask(json!({"op": "read", "id": own["id"]})).await;
    assert_eq!(
        (&read["content"], &read["current_version"], &read["enabled"]),
        (&json!("2. Ship"), &json!(2), &json!(true))
    );
    let first = env
        .ask(json!({"op": "read", "id": own["id"], "version": 1}))
        .await;
    assert_eq!(
        (
            &first["content"],
            &first["version"],
            &first["current_version"],
            &first["enabled"],
            &first["updated_at"]
        ),
        (
            &json!("1. Test"),
            &json!(1),
            &json!(2),
            &json!(false),
            &own["updated_at"]
        )
    );
    let history = json!({"op": "history", "id": own["id"], "offset": 0, "limit": 50});
    assert_eq!(
        env.ask(history).await,
        json!({"total": 2, "items": [
            {"version": 2, "updated_at": read["updated_at"]},
            {"version": 1, "updated_at": own["updated_at"]},
        ]})
    );

    assert_eq!(env.ask(on("delete", &on_again)).await, json!({}));
    env.refused(json!({"op": "read", "id": own["id"]}), 400)
        .await;
    assert!(env.profile(bot).await.is_empty());
    env.finish().await;
}

#[tokio::test]
async fn malformed_and_oversized_skills_are_refused() {
    let env = Env::start().await;
    let whole = json!({
        "op": "create", "title": "Deploy", "summary": "s", "content": "c",
        "shared": false, "enabled": true, "bot_id": env.bot.0,
    });
    for (field, value, status) in [
        ("bot_id", Value::Null, 400),
        ("bot_id", json!(999_999), 400),
        ("title", json!(" "), 400),
        ("content", json!("password: hunter22x"), 400),
        ("extra", json!(1), 400),
        ("summary", json!("s".repeat(513)), 429),
        ("content", json!("c".repeat(8193)), 429),
    ] {
        let mut body = whole.clone();
        body[field] = value;
        env.refused(body, status).await;
    }
    for body in [
        json!({"op": "list", "offset": 0, "limit": 51}),
        json!({"op": "list", "offset": -1, "limit": 1}),
        json!({"op": "enable", "id": 999_999, "version": 1}),
    ] {
        env.refused(body, 400).await;
    }
    // SOUL and plain documents are no skills.
    let context = json!({"op": "context", "bot_id": env.bot.0});
    let soul = env.device.post(DOCUMENTS, &context).await["soul"].clone();
    env.refused(on("promote", &soul), 400).await;
    assert!(env.profile(env.bot.0).await.is_empty(), "nothing stored");
    env.finish().await;
}

/// Sharing and taking back keep the text, its versions, and whether it is on;
/// a name that is taken changes nothing.
#[tokio::test]
async fn sharing_and_taking_back_keep_the_skill() {
    let env = Env::start().await;
    let ((bot, _), (other, _)) = (env.bot, env.other);
    let note = json!({"op": "create", "bot_id": bot, "title": "Notes", "content": "x"});
    let note = env.device.post(DOCUMENTS, &note).await;
    let own = env.create("Deploy", bot, false).await;
    let link = json!({"op": "link", "bot_id": bot, "id": own["id"], "version": 1,
                      "target_id": note["id"]});
    env.device.post(DOCUMENTS, &link).await;
    let own = env
        .ask(json!({"op": "enable", "id": own["id"], "version": 2}))
        .await;

    let before = env.latest().await;
    let shared = env.ask(on("promote", &own)).await;
    let mut expected = own.clone();
    expected["shared"] = json!(true);
    expected["visibility"] = json!("all");
    assert_eq!(shared, expected);
    let id = own["id"].to_string();
    assert_eq!(env.announced(before).await, [(0, id.clone())]);
    assert_eq!(env.shared().await, (vec!["Deploy".to_owned()], json!(1)));
    let linked = json!({"op": "read", "bot_id": bot, "id": note["id"]});
    let linked = env.device.post(DOCUMENTS, &linked).await;
    assert_eq!(linked["backlinks"], json!([]));
    let mut link = link;
    link["version"] = json!(2);
    assert_eq!(env.device.write(DOCUMENTS, &link).await.status, 400);

    // The other bot's skill of that name stays its own.
    let theirs = env.create("deploy", other, false).await;
    env.refused(on("promote", &theirs), 409).await;
    let listed = env.profile(other).await;
    let states: Vec<_> = listed
        .iter()
        .map(|skill| (&skill["id"], &skill["shared"], &skill["overridden"]))
        .collect();
    assert_eq!(listed.len(), 2);
    assert!(states.contains(&(&theirs["id"], &json!(false), &json!(false))));
    assert!(states.contains(&(&own["id"], &json!(true), &json!(true))));
    let second = env.create("Review", bot, true).await;
    let mut rename = on("update", &second);
    rename["title"] = json!("DEPLOY");
    rename["enabled"] = json!(true);
    env.refused(rename, 409).await;
    let read = env.ask(json!({"op": "read", "id": second["id"]})).await;
    assert_eq!(
        (&read["title"], &read["version"], &read["enabled"]),
        (&json!("Review"), &json!(1), &json!(true))
    );

    // Nor is it replaced by one that is taken back.
    let mut take = on("demote", &shared);
    take["bot_id"] = json!(other);
    env.refused(take.clone(), 409).await;
    env.ask(on("delete", &theirs)).await;
    let before = env.latest().await;
    let taken = env.ask(take).await;
    expected["shared"] = json!(false);
    expected["visibility"] = json!("owner");
    expected["bot_id"] = json!(other);
    assert_eq!(taken, expected);
    assert_eq!(env.announced(before).await, [(0, id)]);
    let first = json!({"op": "read", "id": own["id"], "version": 1});
    assert_eq!(env.ask(first).await["content"], "1. Test");
    let ids = |skills: Vec<Value>| -> Vec<Value> {
        skills.iter().map(|skill| skill["id"].clone()).collect()
    };
    assert_eq!(
        ids(env.profile(bot).await),
        std::slice::from_ref(&second["id"])
    );
    assert!(ids(env.profile(other).await).contains(&own["id"]));
    env.finish().await;
}

/// The profile of a bot shows a shared skill of another one, but neither the
/// chats it came from nor its activity, and never changes it.
#[tokio::test]
async fn a_profile_shows_shared_skills_without_their_chats() {
    let env = Env::start().await;
    let ((bot, session), (other, _)) = (env.bot, env.other);
    let source: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.events (actor_id, bot_id, session_id, approval_id, kind, text) \
         VALUES ($1, $2, $3, 0, 'user', 'private words') RETURNING cursor",
    )
    .bind(env.device.number)
    .bind(bot)
    .bind(session)
    .fetch_one(env.pool())
    .await
    .expect("a message");
    let skill = json!({
        "op": "create", "bot_id": bot, "title": "Deploy", "summary": "s", "content": "c",
        "metadata": {"kind": "skill"}, "sources": [source],
    });
    let skill = env.device.post(DOCUMENTS, &skill).await;
    env.ask(on("promote", &skill)).await;
    let ask = async |op: &str, bot: i64| {
        let mut body = json!({"op": op, "bot_id": bot});
        if op != "activity" {
            body["id"] = skill["id"].clone();
        }
        if matches!(op, "activity" | "history") {
            body["offset"] = json!(0);
            body["limit"] = json!(10);
        }
        env.device.post(PROFILE, &body).await
    };
    let read = ask("read", other).await;
    assert_eq!(
        (
            &read["skill"],
            &read["shared"],
            &read["enabled"],
            &read["bot_id"]
        ),
        (&json!(true), &json!(true), &json!(false), &json!(bot))
    );
    assert_eq!(ask("history", other).await["total"], 1);
    assert_eq!(ask("sources", other).await, json!({"items": []}));
    assert_eq!(ask("sources", bot).await["items"][0]["cursor"], source);
    assert_eq!(ask("activity", other).await["total"], 0);
    assert_eq!(ask("activity", bot).await["total"], 1);
    let body = json!({"op": "read", "bot_id": other, "id": skill["id"]});
    let document = env.device.post(DOCUMENTS, &body).await;
    assert_eq!(document["sources"], json!([]));
    for mut body in [
        json!({"op": "edit", "content": "x"}),
        json!({"op": "forget"}),
    ] {
        body["bot_id"] = json!(other);
        body["id"] = skill["id"].clone();
        body["version"] = json!(1);
        assert_eq!(env.device.write(PROFILE, &body).await.status, 400, "{body}");
    }
    env.finish().await;
}

/// Deleting the bot it came from takes its own skills, but not the shared one,
/// which can then become the skill of another bot only.
#[tokio::test]
async fn a_shared_skill_outlives_its_bot() {
    let env = Env::start().await;
    let ((bot, _), (other, _)) = (env.bot, env.other);
    let shared = env.create("Deploy", bot, true).await;
    let own = env.create("Review", bot, false).await;
    env.device
        .post("/api/bots/delete", &json!({"bot_id": bot}))
        .await;
    env.refused(json!({"op": "read", "id": own["id"]}), 400)
        .await;
    let later = add(&env.device, "Robin").await.0;
    for reader in [other, later] {
        let listed = env.profile(reader).await;
        assert_eq!(listed.len(), 1);
        assert_eq!(
            (&listed[0]["id"], &listed[0]["enabled"]),
            (&shared["id"], &json!(true))
        );
    }
    let mut save = on("update", &shared);
    save["summary"] = json!("Always");
    save["enabled"] = json!(true);
    let saved = env.ask(save).await;
    assert_eq!(
        (&saved["version"], &saved["enabled"], &saved["bot_id"]),
        (&json!(2), &json!(true), &Value::Null)
    );
    env.refused(on("demote", &saved), 400).await;
    let mut take = on("demote", &saved);
    take["bot_id"] = json!(later);
    let taken = env.ask(take).await;
    assert_eq!(
        (&taken["enabled"], &taken["shared"], &taken["bot_id"]),
        (&json!(true), &json!(false), &json!(later))
    );
    assert!(env.profile(other).await.is_empty());
    env.finish().await;
}

/// Settings can page every skill without fetching every bot profile. Deleted
/// private owners remain absent, while shared orphans remain manageable.
#[tokio::test]
async fn skill_visibility_list_can_include_private_skills_without_changing_the_default() {
    let env = Env::start().await;
    let private = env.create("A private", env.bot.0, false).await;
    let shared = env.create("B shared", env.other.0, true).await;
    let list = json!({"op": "list", "offset": 0, "limit": 1, "include_private": true});
    let first = env.ask(list.clone()).await;
    assert_eq!(first["total"], 2);
    assert_eq!(first["items"][0]["id"], private["id"]);
    assert_eq!(first["items"][0]["visibility"], "owner");
    let mut next = list.clone();
    next["offset"] = json!(1);
    assert_eq!(env.ask(next).await["items"][0]["id"], shared["id"]);
    assert_eq!(env.shared().await.1, 1);
    env.device
        .post("/api/bots/delete", &json!({"bot_id": env.bot.0}))
        .await;
    let remaining = env.ask(list.clone()).await;
    assert_eq!(remaining["total"], 1);
    assert_eq!(remaining["items"][0]["id"], shared["id"]);
    env.device
        .post("/api/bots/delete", &json!({"bot_id": env.other.0}))
        .await;
    let orphan = env.ask(list).await;
    assert_eq!(orphan["total"], 1);
    assert_eq!(orphan["items"][0]["id"], shared["id"]);
    assert!(orphan["items"][0]["bot_id"].is_null());
    env.finish().await;
}

#[tokio::test]
async fn skill_visibility_list_searches_literal_text_and_current_eligible_bot_names() {
    let env = Env::start().await;
    let selected = env
        .ask(json!({
            "op": "create", "bot_id": env.bot.0, "title": "한국어 절차",
            "summary": "MixedCaseSummary", "content": "내용 100%_done", "enabled": false,
            "visibility": "selected", "bot_ids": [env.other.0],
        }))
        .await;
    env.create("Another", env.bot.0, false).await;
    let public = env.create("Public", env.other.0, true).await;
    for query in [" 어 절 ", "mixedcasesummary", "100%_", "_done"] {
        let found = env
            .ask(json!({"op": "list", "offset": 0, "limit": 10, "q": query}))
            .await;
        assert_eq!(found["total"], 1, "{query}");
        assert_eq!(found["items"][0]["id"], selected["id"]);
        assert_eq!(found["items"][0]["enabled"], false);
    }
    let by_bot = env
        .ask(json!({"op": "list", "offset": 0, "limit": 10,
                               "include_private": true, "q": "wReN"}))
        .await;
    assert_eq!(
        by_bot["total"], 2,
        "chosen and all, not another bot's private skill"
    );
    let by_owner = env
        .ask(json!({"op": "list", "offset": 1, "limit": 1,
                                 "include_private": true, "q": "Finch"}))
        .await;
    assert_eq!(by_owner["total"], 3);
    assert_eq!(by_owner["items"][0]["id"], public["id"]);
    let none = env
        .ask(json!({"op": "list", "offset": 0, "limit": 10, "q": "not present"}))
        .await;
    assert_eq!(
        none,
        json!({"total": 0, "enabled": 0, "disabled": 0, "items": []})
    );
    for query in [
        "".to_owned(),
        "  ".to_owned(),
        "line\nbreak".to_owned(),
        "가".repeat(257),
    ] {
        env.refused(
            json!({"op": "list", "offset": 0, "limit": 10, "q": query}),
            400,
        )
        .await;
    }
    let mut revoke = on("visibility", &selected);
    revoke["visibility"] = json!("selected");
    revoke["bot_ids"] = json!([]);
    env.ask(revoke).await;
    let by_bot = env
        .ask(json!({"op": "list", "offset": 0, "limit": 10, "q": "Wren"}))
        .await;
    assert_eq!(by_bot["total"], 1);
    assert_eq!(by_bot["items"][0]["id"], public["id"]);
    env.ask(on("delete", &selected)).await;
    let archived = env
        .ask(json!({"op": "list", "offset": 0, "limit": 10,
                                 "include_private": true, "q": "한국어"}))
        .await;
    assert_eq!(archived["total"], 0);
    env.finish().await;
}

/// Closed grants, including an empty set, never include future bots. Older
/// clients can still edit and toggle these rows without making them public.
#[tokio::test]
async fn selected_skill_visibility_grants_revoke_and_keep_legacy_saves_closed() {
    let env = Env::start().await;
    let (owner, chosen) = (env.bot.0, env.other.0);
    let skill = env
        .ask(json!({
            "op": "create", "bot_id": owner, "title": "Selected procedure",
            "summary": "When asked", "content": "1. Check", "enabled": true,
            "visibility": "selected", "bot_ids": [chosen],
        }))
        .await;
    assert_eq!(skill["visibility"], "selected");
    assert_eq!(skill["bot_ids"], json!([chosen]));
    assert_eq!(skill["shared"], true);
    let later = add(&env.device, "Robin").await.0;
    assert_eq!(env.profile(owner).await[0]["id"], skill["id"]);
    assert_eq!(env.profile(chosen).await[0]["id"], skill["id"]);
    assert!(env.profile(later).await.is_empty());

    for path in [PROFILE, DOCUMENTS] {
        for op in ["read", "history"] {
            let request = json!({"op": op, "id": skill["id"], "bot_id": later,
                                 "offset": 0, "limit": 10});
            // Read doesn't accept paging fields.
            let request = if op == "read" {
                json!({"op": op, "id": skill["id"], "bot_id": later})
            } else {
                request
            };
            assert_eq!(env.device.write(path, &request).await.status, 400);
        }
    }
    for request in [
        json!({"op": "edit", "id": skill["id"], "bot_id": later, "version": 1, "content": "No"}),
        json!({"op": "link", "id": skill["id"], "bot_id": later, "version": 1, "target_id": 1}),
    ] {
        assert_eq!(env.device.write(DOCUMENTS, &request).await.status, 400);
    }
    let mut save = on("update", &skill);
    save["content"] = json!("2. Changed");
    save["enabled"] = json!(true);
    let saved = env.ask(save).await;
    assert_eq!(saved["version"], 2);
    assert_eq!(saved["visibility"], "selected");
    assert_eq!(saved["bot_ids"], json!([chosen]));
    let disabled = env.ask(on("disable", &saved)).await;
    assert_eq!(disabled["enabled"], false);
    let enabled = env.ask(on("enable", &disabled)).await;
    let promoted = env.ask(on("promote", &enabled)).await;
    assert_eq!(
        promoted["visibility"], "selected",
        "legacy promote must not widen"
    );

    let mut scope = on("visibility", &promoted);
    scope["visibility"] = json!("selected");
    scope["bot_ids"] = json!([]);
    let revoked = env.ask(scope.clone()).await;
    assert_eq!(
        revoked["version"], 2,
        "scope changes preserve activation/version"
    );
    assert_eq!(revoked["enabled"], true);
    assert_eq!(revoked["visibility"], "selected");
    assert!(env.profile(chosen).await.is_empty());
    assert!(env.profile(later).await.is_empty());
    assert_eq!(env.profile(owner).await[0]["id"], skill["id"]);

    scope["bot_ids"] = json!([owner, chosen, later]);
    let all_current = env.ask(scope.clone()).await;
    assert_eq!(all_current["visibility"], "selected");
    let not_chosen = add(&env.device, "New after selection").await.0;
    assert!(
        env.profile(not_chosen).await.is_empty(),
        "selecting every current bot is not all/future"
    );

    scope["visibility"] = json!("all");
    scope.as_object_mut().expect("object").remove("bot_ids");
    let all = env.ask(scope).await;
    assert_eq!(all["visibility"], "all");
    let future = add(&env.device, "Sparrow").await.0;
    assert_eq!(env.profile(future).await[0]["id"], skill["id"]);
    let mut scope = on("visibility", &all);
    scope["visibility"] = json!("owner");
    let own = env.ask(scope).await;
    assert_eq!(own["enabled"], true);
    assert_eq!(own["visibility"], "owner");
    assert!(env.profile(chosen).await.is_empty());
    assert!(env.profile(future).await.is_empty());
    env.finish().await;
}

#[tokio::test]
async fn selected_skill_visibility_rejects_invalid_grants_atomically() {
    let env = Env::start().await;
    let base = json!({
        "op": "create", "bot_id": env.bot.0, "title": "Closed",
        "summary": "When asked", "content": "Check", "enabled": true,
        "visibility": "selected", "bot_ids": [env.other.0],
    });
    for grants in [
        json!([0]),
        json!([-1]),
        json!([999_999]),
        json!([env.other.0, env.other.0]),
        json!(vec![env.other.0; 257]),
        Value::Null,
    ] {
        let mut request = base.clone();
        request["bot_ids"] = grants;
        env.refused(request, 400).await;
    }
    let mut no_scope = base.clone();
    no_scope
        .as_object_mut()
        .expect("object")
        .remove("visibility");
    no_scope.as_object_mut().expect("object").remove("bot_ids");
    env.refused(no_scope, 400).await;
    let mut no_owner = base.clone();
    no_owner.as_object_mut().expect("object").remove("bot_id");
    env.refused(no_owner, 400).await;
    let mut ambiguous = base.clone();
    ambiguous["shared"] = json!(true);
    env.refused(ambiguous, 400).await;
    for mode in ["owner", "all", "unknown"] {
        let mut request = base.clone();
        request["visibility"] = json!(mode);
        env.refused(request, 400).await;
    }
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.documents WHERE title = 'Closed'")
            .fetch_one(env.pool())
            .await
            .expect("no failed drafts");
    assert_eq!(count, 0);
    let saved = env.ask(base).await;
    env.refused(
        json!({
            "op": "create", "bot_id": env.other.0, "title": "closed", "summary": "s",
            "content": "c", "enabled": false, "visibility": "all",
        }),
        409,
    )
    .await;
    let mut invalid = on("visibility", &saved);
    invalid["visibility"] = json!("selected");
    invalid["bot_ids"] = json!([999_999]);
    env.refused(invalid, 400).await;
    let read = env.ask(json!({"op": "read", "id": saved["id"]})).await;
    assert_eq!(read["bot_ids"], json!([env.other.0]));
    assert_eq!(read["enabled"], true);
    let mut stale = on("visibility", &saved);
    stale["version"] = json!(2);
    stale["visibility"] = json!("all");
    env.refused(stale, 409).await;

    // The database also rejects invalid grants and a legacy all-bots write.
    for ids in [vec![999_999], vec![env.other.0, env.other.0]] {
        let result = sqlx::query("UPDATE croffle.documents SET skill_bot_ids = $2 WHERE id = $1")
            .bind(saved["id"].as_i64())
            .bind(ids)
            .execute(env.pool())
            .await;
        assert!(result.is_err());
    }
    let legacy = sqlx::query("UPDATE croffle.documents SET shared = true WHERE id = $1")
        .bind(saved["id"].as_i64())
        .execute(env.pool())
        .await;
    assert!(
        legacy.is_err(),
        "an old engine cannot promote chosen to all"
    );
    let old_enable = sqlx::query(
        "INSERT INTO croffle.skill_activations (bot_id, document_id, version, approved_by) \
         VALUES ($1, $2, 1, $3) ON CONFLICT (workspace_id, bot_id, document_id) DO UPDATE SET version = 1",
    )
    .bind(env.bot.0)
    .bind(saved["id"].as_i64())
    .bind(env.device.number)
    .execute(env.pool())
    .await;
    assert!(
        old_enable.is_err(),
        "old owner-only approval must not enable a selected audience"
    );
    let private = env.create("Private guard control", env.bot.0, false).await;
    sqlx::query(
        "INSERT INTO croffle.skill_activations (bot_id, document_id, version, approved_by) \
         VALUES ($1, $2, 1, $3) ON CONFLICT (workspace_id, bot_id, document_id) DO UPDATE SET version = 1",
    )
    .bind(env.bot.0)
    .bind(private["id"].as_i64())
    .bind(env.device.number)
    .execute(env.pool())
    .await
    .expect("legacy private binding remains supported");
    let stored: (bool, Option<Vec<i64>>) =
        sqlx::query_as("SELECT shared, skill_bot_ids FROM croffle.documents WHERE id = $1")
            .bind(saved["id"].as_i64())
            .fetch_one(env.pool())
            .await
            .expect("stored scope");
    assert_eq!(stored, (false, Some(vec![env.other.0])));
    let oversized = env
        .device
        .post(
            DOCUMENTS,
            &json!({
                "op": "edit", "bot_id": env.bot.0, "id": saved["id"], "version": 1,
                "content": "x".repeat(8193),
            }),
        )
        .await;
    let mut revoke = on("visibility", &oversized);
    revoke["visibility"] = json!("selected");
    revoke["bot_ids"] = json!([]);
    let closed = env.ask(revoke).await;
    assert_eq!(
        closed["bot_ids"],
        json!([]),
        "revocation must not require enableable text"
    );
    let mut expand = on("visibility", &closed);
    expand["visibility"] = json!("all");
    env.refused(expand, 429).await;
    env.finish().await;
}

/// A recipient cannot retire between validation and commit, even when a writer
/// updates the non-key tombstone directly rather than taking the API's lock.
#[tokio::test]
async fn selected_skill_visibility_serializes_grants_with_recipient_retirement() {
    let env = Env::start().await;
    let skill = env
        .ask(json!({
            "op": "create", "bot_id": env.bot.0, "title": "Concurrent",
            "summary": "s", "content": "c", "enabled": false,
            "visibility": "selected", "bot_ids": [],
        }))
        .await;
    let mut grant = env.pool().begin().await.expect("grant transaction");
    sqlx::query("UPDATE croffle.documents SET skill_bot_ids = $2 WHERE id = $1")
        .bind(skill["id"].as_i64())
        .bind(vec![env.other.0])
        .execute(&mut *grant)
        .await
        .expect("validated grant");
    let mut retirement = env.pool().begin().await.expect("retirement transaction");
    sqlx::query("SET LOCAL lock_timeout = '50ms'")
        .execute(&mut *retirement)
        .await
        .expect("bounded wait");
    let blocked = sqlx::query("UPDATE croffle.bot_records SET deleted_at = now() WHERE id = $1")
        .bind(env.other.0)
        .execute(&mut *retirement)
        .await
        .expect_err("grant holds the recipient live");
    assert_eq!(
        blocked
            .as_database_error()
            .and_then(|e| e.code())
            .as_deref(),
        Some("55P03")
    );
    retirement
        .rollback()
        .await
        .expect("rollback blocked retirement");
    grant.commit().await.expect("commit grant");
    env.device
        .post("/api/bots/delete", &json!({"bot_id": env.other.0}))
        .await;
    let read = env.ask(json!({"op": "read", "id": skill["id"]})).await;
    assert_eq!(read["bot_ids"], json!([]));
    assert_eq!(read["visibility"], "selected");
    env.finish().await;
}

#[tokio::test]
async fn selected_skill_visibility_survives_owner_deletion_and_prunes_deleted_recipients() {
    let env = Env::start().await;
    let saved = env
        .ask(json!({
            "op": "create", "bot_id": env.bot.0, "title": "Survives",
            "summary": "When asked", "content": "Check", "enabled": true,
            "visibility": "selected", "bot_ids": [env.other.0],
        }))
        .await;
    env.device
        .post("/api/bots/delete", &json!({"bot_id": env.bot.0}))
        .await;
    assert_eq!(env.profile(env.other.0).await[0]["id"], saved["id"]);
    let future = add(&env.device, "Robin").await.0;
    assert!(env.profile(future).await.is_empty());
    env.device
        .post("/api/bots/delete", &json!({"bot_id": env.other.0}))
        .await;
    let read = env.ask(json!({"op": "read", "id": saved["id"]})).await;
    assert_eq!(read["bot_ids"], json!([]));
    assert_eq!(read["visibility"], "selected");
    assert_eq!(read["enabled"], true);
    assert!(env.profile(future).await.is_empty());
    let mut invalid = on("visibility", &read);
    invalid["visibility"] = json!("selected");
    invalid["bot_ids"] = json!([env.other.0]);
    env.refused(invalid, 400).await;
    let mut demote = on("demote", &read);
    demote["bot_id"] = json!(future);
    assert_eq!(env.ask(demote).await["visibility"], "owner");
    env.finish().await;
}

/// Migration preserves the text/version/binding and old booleans exactly.
#[tokio::test]
async fn skill_visibility_migration_preserves_old_audiences_and_activations() {
    let database = TestDb::create().await;
    let pool = database.pool().await;
    db::migrator()
        .run_to(170, pool.raw())
        .await
        .expect("old schema");
    let device: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
    )
    .bind(vec![17_u8; 32])
    .fetch_one(&pool)
    .await
    .expect("device");
    let owner: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ('Owner', $1) RETURNING id",
    )
    .bind(device)
    .fetch_one(&pool)
    .await
    .expect("owner bot");
    let other: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ('Other', $1) RETURNING id",
    )
    .bind(device)
    .fetch_one(&pool)
    .await
    .expect("other bot");
    let mut ids = Vec::new();
    for (title, shared) in [("Private", false), ("Public", true)] {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.documents (bot_id, title, summary, content, metadata, shared, version) \
             VALUES ($1, $2, 's', 'c', '{\"kind\":\"skill\"}', $3, 3) RETURNING id")
            .bind(owner).bind(title).bind(shared).fetch_one(&pool).await.expect("old skill");
        sqlx::query(
            "INSERT INTO croffle.skill_activations (bot_id, document_id, version, approved_by) \
                     VALUES ($1, $2, 3, $3)",
        )
        .bind(owner)
        .bind(id)
        .bind(device)
        .execute(&pool)
        .await
        .expect("old binding");
        ids.push(id);
    }
    db::migrate(&pool).await.expect("upgrade");
    type MigratedSkill = (i64, bool, Option<Vec<i64>>, i64, i64, bool);
    let rows: Vec<MigratedSkill> = sqlx::query_as(
        "SELECT d.id, d.shared, d.skill_bot_ids, d.version, a.version, \
         COALESCE(croffle.document_reachable(d, $1), false) \
         FROM croffle.documents d JOIN croffle.skill_activations a ON a.document_id = d.id ORDER BY d.id")
        .bind(other).fetch_all(&pool).await.expect("migrated skills");
    assert_eq!(
        rows,
        vec![
            (ids[0], false, None, 3, 3, false),
            (ids[1], true, None, 3, 3, true)
        ]
    );
    pool.close().await;
    database.drop_database().await;
}

#[tokio::test]
async fn another_account_reaches_no_shared_skill() {
    let env = Env::start().await;
    let shared = env.create("Deploy", env.bot.0, true).await;
    let selected = env
        .ask(json!({
            "op": "create", "bot_id": env.bot.0, "title": "Selected",
            "summary": "s", "content": "c", "enabled": true,
            "visibility": "selected", "bot_ids": [env.other.0],
        }))
        .await;
    let member = env.device.invite("bob").await;
    let bot = add(&member, "Lark").await.0;
    for request in [
        json!({"op": "read", "id": selected["id"]}),
        json!({"op": "visibility", "id": selected["id"], "version": 1, "visibility": "all"}),
    ] {
        assert_eq!(member.write(PATH, &request).await.status, 400);
    }
    // Workspace-local IDs cannot name a bot that exists only in another database.
    let mut foreign = bot;
    for name in ["Four", "Five", "Six", "Seven"] {
        foreign = add(&member, name).await.0;
    }
    let grant = json!({"op": "visibility", "id": selected["id"], "version": 1,
                      "visibility": "selected", "bot_ids": [foreign]});
    env.refused(grant, 400).await;
    let list = json!({"op": "list", "offset": 0, "limit": 50});
    assert_eq!(
        member.post(PATH, &list).await,
        json!({"total": 0, "enabled": 0, "disabled": 0, "items": []})
    );
    for op in ["enable", "disable", "demote", "delete"] {
        assert_eq!(member.write(PATH, &on(op, &shared)).await.status, 400);
    }
    let profile = json!({"op": "list", "section": "skills", "bot_id": bot, "q": "",
                         "offset": 0, "limit": 50});
    assert_eq!(member.post(PROFILE, &profile).await["total"], 0);
    // The name is free there, and the default bot has it.
    let mut own = json!({"op": "create", "title": "Deploy", "summary": "s", "content": "c"});
    own["shared"] = json!(true);
    own["enabled"] = json!(false);
    assert_eq!(member.post(PATH, &own).await["bot_id"], bot);
    assert_eq!(env.shared().await.1, 2);
    env.finish().await;
}

/// Every filter narrows the others, and the two counts ignore only the switch.
#[tokio::test]
async fn a_list_filters_counts_sorts_and_pages() {
    let env = Env::start().await;
    let (bot, other) = (env.bot.0, env.other.0);
    let alpha = env.create("Alpha", bot, false).await;
    env.create("bravo", bot, true).await;
    env.ask(json!({
        "op": "create", "bot_id": bot, "title": "Charlie", "summary": "s", "content": "c",
        "enabled": false, "visibility": "selected", "bot_ids": [other],
    }))
    .await;
    let delta = env.create("Delta", other, false).await;
    env.ask(on("disable", &delta)).await;
    // The newest change, though not the newest skill.
    let mut save = on("update", &alpha);
    save["content"] = json!("2. Changed");
    save["enabled"] = json!(true);
    env.ask(save).await;

    let gone = add(&env.device, "Robin").await.0;
    env.device
        .post("/api/bots/delete", &json!({"bot_id": gone}))
        .await;
    for (filter, expected, count) in [
        (
            json!({}),
            &["Alpha", "bravo", "Charlie", "Delta"][..],
            [4, 2, 2],
        ),
        (
            json!({"sort": "title", "enabled": true}),
            &["Alpha", "bravo"],
            [2, 2, 2],
        ),
        (json!({"enabled": false}), &["Charlie", "Delta"], [2, 2, 2]),
        (
            json!({"visibility": "owner"}),
            &["Alpha", "Delta"],
            [2, 1, 1],
        ),
        (json!({"visibility": "selected"}), &["Charlie"], [1, 0, 1]),
        (json!({"visibility": "all"}), &["bravo"], [1, 1, 0]),
        (
            json!({"bot_id": other}),
            &["bravo", "Charlie", "Delta"],
            [3, 1, 2],
        ),
        (
            json!({"bot_id": other, "include_private": false}),
            &["bravo", "Charlie"],
            [2, 1, 1],
        ),
        (
            json!({"q": "asked", "bot_id": other, "visibility": "owner", "enabled": true}),
            &[],
            [0, 0, 1],
        ),
        (
            json!({"q": "asked", "enabled": false}),
            &["Delta"],
            [1, 2, 1],
        ),
        (
            json!({"sort": "updated"}),
            &["Alpha", "Delta", "Charlie", "bravo"],
            [4, 2, 2],
        ),
        (
            json!({"sort": "updated", "bot_id": other, "offset": 1, "limit": 1}),
            &["Charlie"],
            [3, 1, 2],
        ),
        (
            json!({"enabled": false, "offset": 1, "limit": 1}),
            &["Delta"],
            [2, 2, 2],
        ),
        (json!({"bot_id": gone}), &[], [0, 0, 0]),
        (json!({"bot_id": 999_999}), &[], [0, 0, 0]),
    ] {
        let listed = env.filtered(filter.clone()).await;
        assert_eq!(titles(&listed), expected, "{filter}");
        assert_eq!(counts(&listed), count, "{filter}");
    }
    for (field, value) in [
        ("enabled", json!("yes")),
        ("visibility", json!("everyone")),
        ("bot_id", json!(0)),
        ("bot_id", json!(-1)),
        ("sort", json!("newest")),
    ] {
        let mut body = json!({"op": "list", "offset": 0, "limit": 50});
        body[field] = value;
        env.refused(body, 400).await;
    }
    env.finish().await;
}

/// Each skill of a batch goes its own way: a failed one keeps its state and is
/// not announced, and the answer follows the request.
#[tokio::test]
async fn a_batch_changes_what_it_can_and_names_the_rest() {
    let env = Env::start().await;
    let (bot, other) = (env.bot.0, env.other.0);
    let own = env.create("Own", bot, false).await;
    let shared = env.create("Shared", bot, true).await;
    let off = env.create("Off", other, false).await;
    let off = env.ask(on("disable", &off)).await;
    let long = env.create("Long", bot, false).await;
    let long = json!({"op": "edit", "bot_id": bot, "id": long["id"], "version": 1,
                      "content": "x".repeat(8193)});
    let long = env.device.post(DOCUMENTS, &long).await;
    let stale = env.create("Stale", bot, false).await;
    let stale = json!({"id": stale["id"], "version": 7});
    let unknown = json!({"id": 999_999, "version": 1});
    let id = |skill: &Value| skill["id"].to_string();
    let failed = |skill: &Value, error: &str| json!({"id": skill["id"], "error": error});
    let state = async |skill: &Value| env.ask(json!({"op": "read", "id": skill["id"]})).await;
    let kept = (state(&long).await, state(&stale).await);

    // `own` is on already: it is answered, but nothing is announced.
    let before = env.latest().await;
    let done = env
        .ask(batch("enable", [&unknown, &off, &long, &stale, &own]))
        .await;
    let mut on_now = off.clone();
    on_now["enabled"] = json!(true);
    assert_eq!(
        done,
        json!({
            "items": [on_now, own],
            "failed": [failed(&unknown, "invalid"), failed(&long, "limited"),
                       failed(&stale, "conflict")],
        })
    );
    assert_eq!(env.announced(before).await, [(other, id(&off))]);

    let before = env.latest().await;
    let done = env
        .ask(batch("disable", [&shared, &stale, &off, &own]))
        .await;
    assert_eq!(titles(&done), ["Shared", "Off", "Own"]);
    let items = done["items"].as_array().expect("items");
    assert!(items.iter().all(|skill| skill["enabled"] == false));
    assert_eq!(done["failed"], json!([failed(&stale, "conflict")]));
    let mut announced = env.announced(before).await;
    announced.sort();
    let mut expected = [(bot, id(&own)), (0, id(&shared)), (other, id(&off))];
    expected.sort();
    assert_eq!(announced, expected);

    // A name that is taken fails in the database and still stops no other.
    let twin = env.create("shared", other, false).await;
    let before = env.latest().await;
    let mut scope = batch("visibility", [&twin, &own, &long, &unknown]);
    scope["visibility"] = json!("selected");
    scope["bot_ids"] = json!([other, bot]);
    let done = env.ask(scope.clone()).await;
    assert_eq!(titles(&done), ["Own"]);
    assert_eq!(
        (
            &done["items"][0]["visibility"],
            &done["items"][0]["bot_ids"]
        ),
        (&json!("selected"), &json!([bot, other]))
    );
    assert_eq!(
        done["failed"],
        json!([
            failed(&twin, "conflict"),
            failed(&long, "limited"),
            failed(&unknown, "invalid")
        ])
    );
    assert_eq!(env.announced(before).await, [(0, id(&own))]);
    assert_eq!(state(&twin).await["visibility"], "owner");
    // A bot that does not exist is each skill's own failure.
    scope["bot_ids"] = json!([999_999]);
    let done = env.ask(scope).await;
    assert_eq!(done["items"], json!([]));
    assert_eq!(done["failed"].as_array().expect("failed").len(), 4);

    let before = env.latest().await;
    let done = env.ask(batch("delete", [&stale, &off, &shared])).await;
    assert_eq!(
        done,
        json!({"items": [], "failed": [failed(&stale, "conflict")]})
    );
    let mut announced = env.announced(before).await;
    announced.sort();
    let mut expected = [(0, id(&shared)), (other, id(&off))];
    expected.sort();
    assert_eq!(announced, expected);
    let left = env.filtered(json!({})).await;
    assert_eq!(titles(&left), ["Long", "Own", "shared", "Stale"]);
    assert_eq!((state(&long).await, state(&stale).await), kept);
    env.finish().await;
}

#[tokio::test]
async fn a_malformed_or_foreign_batch_changes_nothing() {
    let env = Env::start().await;
    let own = env.create("Own", env.bot.0, false).await;
    let shared = env.create("Shared", env.bot.0, true).await;
    let before = env.latest().await;
    let many: Vec<_> = (0..101)
        .map(|n| json!({"id": 1_000 + n, "version": 1}))
        .collect();
    let ids = json!([env.other.0]);
    let twice = json!([env.other.0, env.other.0]);
    let too_many: Vec<i64> = (1..=257).collect();
    for body in [
        batch("disable", []),
        batch("disable", &many),
        batch("disable", [&own, &shared, &own]),
        batch("promote", [&own]),
    ] {
        env.refused(body, 400).await;
    }
    for (action, visibility, bot_ids) in [
        ("visibility", None, None),
        ("visibility", None, Some(ids.clone())),
        ("visibility", Some("selected"), None),
        ("visibility", Some("all"), Some(ids.clone())),
        ("visibility", Some("selected"), Some(twice)),
        ("visibility", Some("selected"), Some(json!([0]))),
        ("visibility", Some("selected"), Some(json!(too_many))),
        ("disable", Some("owner"), None),
        ("delete", None, Some(ids)),
    ] {
        let mut body = batch(action, [&own, &shared]);
        if let Some(visibility) = visibility {
            body["visibility"] = json!(visibility);
        }
        if let Some(bot_ids) = bot_ids {
            body["bot_ids"] = bot_ids;
        }
        env.refused(body, 400).await;
    }

    let member = env.device.invite("bob").await;
    let mut scope = batch("visibility", [&own, &shared]);
    scope["visibility"] = json!("owner");
    for body in [
        batch("disable", [&own, &shared]),
        batch("delete", [&own, &shared]),
        scope,
    ] {
        assert_eq!(
            member.post(PATH, &body).await,
            json!({"items": [], "failed": [
                {"id": own["id"], "error": "invalid"},
                {"id": shared["id"], "error": "invalid"},
            ]})
        );
    }
    assert_eq!(
        env.filtered(json!({})).await["items"],
        json!([own, shared]),
        "both as they were"
    );
    assert_eq!(env.announced(before).await, []);
    env.finish().await;
}

#[tokio::test]
async fn more_than_a_hundred_skills_page_and_turn_off_in_two_batches() {
    let env = Env::start().await;
    for n in 0..120 {
        env.create(&format!("Skill {n:03}"), env.bot.0, false).await;
    }
    let mut all = Vec::new();
    for offset in [0, 50, 100] {
        let page = env
            .filtered(json!({"enabled": true, "offset": offset}))
            .await;
        assert_eq!(counts(&page), [120, 120, 0]);
        all.extend(page["items"].as_array().expect("items").clone());
    }
    let expected: Vec<_> = (0..120).map(|n| format!("Skill {n:03}")).collect();
    let names: Vec<_> = all.iter().map(|skill| skill["title"].clone()).collect();
    assert_eq!(names, expected);
    for (part, left) in [(&all[..100], [20, 20, 100]), (&all[100..], [0, 0, 120])] {
        let done = env.ask(batch("disable", part)).await;
        assert_eq!(done["items"].as_array().expect("items").len(), part.len());
        assert_eq!(done["failed"], json!([]));
        let listed = env.filtered(json!({"enabled": true})).await;
        assert_eq!(counts(&listed), left);
    }
    env.finish().await;
}
