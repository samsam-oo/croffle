//! What a paired device does with skills: `POST /api/skills`, and what the
//! bots' profiles then show of the shared ones. Another bot's profile never
//! shows the chats a shared skill came from, and another account sees none of
//! it.

use croffle_engine::db::PgPool;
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

#[tokio::test]
async fn another_account_reaches_no_shared_skill() {
    let env = Env::start().await;
    let shared = env.create("Deploy", env.bot.0, true).await;
    let member = env.device.invite("bob").await;
    let bot = add(&member, "Lark").await.0;
    let list = json!({"op": "list", "offset": 0, "limit": 50});
    assert_eq!(
        member.post(PATH, &list).await,
        json!({"total": 0, "items": []})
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
    assert_eq!(env.shared().await.1, 1);
    env.finish().await;
}
