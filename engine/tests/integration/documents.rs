//! Bot documents over real TCP and PostgreSQL through `POST /api/documents`:
//! per-bot SOUL and MEMORY contexts, the one content-only USER profile every
//! bot shares (and its upgrade), creation and partial edits, links and
//! derived backlinks, version history with compare-and-swap writes, SOUL and
//! MEMORY protection, credential refusal, bot isolation, and search with
//! Korean substrings, typo tolerance, filters, and the degraded mode without
//! embeddings. Semantic ranking with the live model is the explicit smoke
//! check `engine/examples/semantic_search.rs`.

use std::net::SocketAddr;

use croffle_engine::auth::{Auth, Kind};
use croffle_engine::db;
use serde_json::{Value, json};

use crate::support::{self, Harness, RawResponse, TestDb};

const JSON: &str = "Content-Type: application/json";
const INVALID: &str = r#"{"error":"invalid"}"#;
const CONFLICT: &str = r#"{"error":"conflict"}"#;
/// Credential-shaped but fabricated: matches the GitHub token format.
const SHAPED: &str = "ghp_0123456789abcdefghijABCDEFGHIJ012345";
/// The last migration before the shared USER profile.
const BEFORE_USER: i64 = 28;
/// Most content SOUL, MEMORY, and USER may hold, in bytes.
const CONTEXT_BYTES: usize = 8 * 1024;

/// A migrated engine with one paired device.
struct Docs {
    harness: Harness,
    key: String,
    device: i64,
}

impl Docs {
    async fn start() -> Self {
        let harness = Harness::start().await;
        let (device, key) = pair(&harness, Kind::Device).await;
        Self {
            harness,
            key,
            device,
        }
    }

    fn addr(&self) -> SocketAddr {
        self.harness.addr()
    }

    fn pool(&self) -> &sqlx::PgPool {
        &self.harness.pool
    }

    /// The default bot, bootstrapped by `GET /api/bots`.
    async fn default_bot(&self) -> i64 {
        let response =
            support::request(self.addr(), "GET", "/api/bots", &[&bearer(&self.key)]).await;
        assert_eq!(response.status, 200, "{response:?}");
        body(&response)[0]["id"].as_i64().expect("bot id")
    }

    async fn add_bot(&self, name: &str) -> i64 {
        let response = support::request_with_body(
            self.addr(),
            "POST",
            "/api/bots",
            &[JSON, &bearer(&self.key)],
            &json!({ "name": name }).to_string(),
        )
        .await;
        assert_eq!(response.status, 201, "{response:?}");
        let session = body(&response)["session_id"].as_i64().expect("session id");
        sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
            .bind(session)
            .fetch_one(self.pool())
            .await
            .expect("bot of the new session")
    }

    /// Sends `request` for `bot` with this device's key.
    async fn call(&self, bot: i64, mut request: Value) -> RawResponse {
        request["bot_id"] = json!(bot);
        self.send(&self.key, &request.to_string()).await
    }

    async fn send(&self, key: &str, raw: &str) -> RawResponse {
        support::request_with_body(
            self.addr(),
            "POST",
            "/api/documents",
            &[JSON, &bearer(key)],
            raw,
        )
        .await
    }

    async fn ok(&self, bot: i64, request: Value) -> Value {
        let response = self.call(bot, request).await;
        assert_eq!(response.status, 200, "{response:?}");
        body(&response)
    }

    async fn refused(&self, bot: i64, request: Value, status: u16, expected: &str) {
        self.call(bot, request).await.assert_json(status, expected);
    }

    async fn create(&self, bot: i64, fields: Value) -> Value {
        self.ok(bot, merged(json!({ "op": "create" }), &fields))
            .await
    }

    /// Creates a document titled `title` whose content mentions "rollout".
    async fn note(&self, bot: i64, title: &str, fields: Value) -> i64 {
        let note = json!({ "title": title, "content": format!("{title} notes about rollout") });
        id(&self.create(bot, merged(note, &fields)).await)
    }

    async fn read(&self, bot: i64, id: i64) -> Value {
        self.ok(bot, json!({ "op": "read", "id": id })).await
    }

    async fn search(&self, bot: i64, fields: Value) -> Value {
        self.ok(bot, merged(json!({ "op": "search" }), &fields))
            .await
    }

    /// Cursor of the latest change event for `document`.
    async fn cursor(&self, document: i64) -> i64 {
        sqlx::query_scalar(
            "SELECT max(cursor) FROM croffle.events \
             WHERE kind = 'document_changed' AND text = $1",
        )
        .bind(document.to_string())
        .fetch_one(self.pool())
        .await
        .expect("event cursor")
    }

    /// `(actor_id, kind, bot_id, session_id, approval_id, text)` of every
    /// event, oldest first.
    async fn events(&self) -> Vec<(i64, String, i64, i64, i64, String)> {
        sqlx::query_as(
            "SELECT actor_id, kind, bot_id, session_id, approval_id, text \
             FROM croffle.events ORDER BY cursor",
        )
        .fetch_all(self.pool())
        .await
        .expect("read events")
    }

    async fn documents(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM croffle.documents")
            .fetch_one(self.pool())
            .await
            .expect("count documents")
    }

    /// Moves a document's `updated_at` so date filters have fixed inputs.
    async fn set_updated(&self, id: i64, at: &str) {
        sqlx::query("UPDATE croffle.documents SET updated_at = $2::timestamptz WHERE id = $1")
            .bind(id)
            .bind(at)
            .execute(self.pool())
            .await
            .expect("set updated_at");
    }

    async fn finish(self) {
        self.harness.finish().await;
    }
}

async fn pair(harness: &Harness, kind: Kind) -> (i64, String) {
    let token = Auth::new(harness.pool.clone())
        .issue(kind)
        .await
        .expect("issue a pairing token");
    let response = support::request_with_body(
        harness.addr(),
        "POST",
        "/api/pair",
        &[JSON],
        &format!(r#"{{"token":"{token}","kind":"{}"}}"#, kind.as_str()),
    )
    .await;
    assert_eq!(response.status, 200, "{response:?}");
    let paired = body(&response);
    (
        paired["id"].as_i64().expect("device id"),
        paired["key"].as_str().expect("key").to_owned(),
    )
}

fn bearer(key: &str) -> String {
    format!("Authorization: Bearer {key}")
}

fn body(response: &RawResponse) -> Value {
    assert_eq!(
        response.header("content-type"),
        Some("application/json"),
        "{response:?}"
    );
    response.assert_security_headers();
    serde_json::from_str(&response.body).expect("JSON body")
}

/// `base` with every field of the object `extra` set on it.
fn merged(mut base: Value, extra: &Value) -> Value {
    let fields = extra.as_object().expect("extra fields are an object");
    base.as_object_mut()
        .expect("base is an object")
        .extend(fields.clone());
    base
}

fn id(document: &Value) -> i64 {
    document["id"].as_i64().expect("document id")
}

fn version(document: &Value) -> i64 {
    document["version"].as_i64().expect("document version")
}

/// The ids of a search response's results, in order.
fn hits(found: &Value) -> Vec<i64> {
    found["results"]
        .as_array()
        .expect("results array")
        .iter()
        .map(id)
        .collect()
}

#[tokio::test]
async fn every_bot_has_its_own_soul_and_memory_and_shares_one_user() {
    let docs = Docs::start().await;
    let first = docs.default_bot().await;
    let second = docs.add_bot("Second").await;

    let mut seen = Vec::new();
    let mut users = Vec::new();
    for bot in [first, second] {
        let context = docs.ok(bot, json!({ "op": "context" })).await;
        let mut keys: Vec<_> = context.as_object().expect("context").keys().collect();
        keys.sort_unstable();
        assert_eq!(keys, ["memory", "soul", "user"], "{context}");
        let user = &context["user"];
        assert_eq!(
            *user,
            merged(
                json!({
                    "bot_id": null, "role": "user", "title": "USER", "summary": "",
                    "tags": [], "aliases": [], "status": "active", "metadata": {},
                    "content": "", "version": 1, "links": [], "backlinks": [], "sources": [],
                }),
                &json!({
                    "id": user["id"], "created_at": user["created_at"],
                    "updated_at": user["updated_at"],
                }),
            ),
            "{context}"
        );
        assert_eq!(docs.read(bot, id(user)).await, *user);
        users.push(user.clone());
        for (role, title) in [("soul", "SOUL"), ("memory", "MEMORY")] {
            let document = &context[role];
            assert_eq!(document["bot_id"], bot, "{context}");
            assert_eq!(document["role"], role, "{context}");
            assert_eq!(document["title"], title, "{context}");
            assert_eq!(document["content"], "", "{context}");
            assert_eq!(document["status"], "active", "{context}");
            assert_eq!(document["version"], 1, "{context}");
            assert_eq!(docs.read(bot, id(document)).await, *document);
            seen.push(id(document));
        }
    }
    assert_eq!(users[0], users[1], "one USER for every bot");
    seen.push(id(&users[0]));
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), 5, "five distinct documents: {seen:?}");
    let shared: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM croffle.documents WHERE bot_id IS NULL")
            .fetch_all(docs.pool())
            .await
            .expect("read unowned documents");
    assert_eq!(shared, [id(&users[0])], "only USER belongs to no bot");

    let contexts: Vec<(i64, i64, i64)> = sqlx::query_as(
        "SELECT c.bot_id, c.soul_document_id, c.memory_document_id \
         FROM croffle.bot_contexts c ORDER BY c.bot_id",
    )
    .fetch_all(docs.pool())
    .await
    .expect("read contexts");
    let bots: Vec<i64> = sqlx::query_scalar("SELECT id FROM croffle.bots ORDER BY id")
        .fetch_all(docs.pool())
        .await
        .expect("read bots");
    assert_eq!(
        contexts.iter().map(|row| row.0).collect::<Vec<_>>(),
        bots,
        "every bot has exactly one context"
    );
    assert!(
        docs.events()
            .await
            .iter()
            .all(|event| event.1 != "document_changed")
    );
    docs.finish().await;
}

#[tokio::test]
async fn documents_are_created_read_and_edited_in_part() {
    let docs = Docs::start().await;
    let bot = docs.default_bot().await;

    let created = docs
        .create(
            bot,
            json!({
                "title": "  Release checklist  ",
                "content": "# Steps\n\nTag, build, and announce.",
                "summary": "How a release ships",
                "tags": ["release", "process", "release"],
                "aliases": ["Shipping"],
                "status": "accepted",
                "metadata": { "kind": "adr", "number": 7 },
            }),
        )
        .await;
    let document = id(&created);
    assert!(document > 0, "{created}");
    assert_eq!(created["bot_id"], bot, "{created}");
    assert_eq!(created["version"], 1, "{created}");
    assert_eq!(created["role"], Value::Null, "{created}");
    assert_eq!(created["title"], "Release checklist", "{created}");
    assert_eq!(created["content"], "# Steps\n\nTag, build, and announce.");
    assert_eq!(created["summary"], "How a release ships");
    assert_eq!(created["tags"], json!(["release", "process"]), "{created}");
    assert_eq!(created["aliases"], json!(["Shipping"]));
    assert_eq!(created["status"], "accepted");
    assert_eq!(created["metadata"], json!({ "kind": "adr", "number": 7 }));
    assert_eq!(created["links"], json!([]));
    assert_eq!(created["backlinks"], json!([]));
    assert_eq!(created["sources"], json!([]));
    for stamp in ["created_at", "updated_at"] {
        let text = created[stamp].as_str().expect("timestamp");
        assert!(text.ends_with('Z') && text.len() == 24, "{created}");
    }
    assert_eq!(docs.read(bot, document).await, created);

    // Defaults for every optional field.
    let plain = docs
        .create(bot, json!({ "title": "Plain", "content": "" }))
        .await;
    assert_eq!(plain["summary"], "");
    assert_eq!(plain["tags"], json!([]));
    assert_eq!(plain["aliases"], json!([]));
    assert_eq!(plain["status"], "active");
    assert_eq!(plain["metadata"], json!({}));

    // An edit changes only what it names.
    let edited = docs
        .ok(
            bot,
            json!({ "op": "edit", "id": document, "version": 1, "summary": "Shipping steps" }),
        )
        .await;
    assert_eq!(edited["version"], 2, "{edited}");
    assert_eq!(edited["summary"], "Shipping steps");
    for field in [
        "title",
        "content",
        "tags",
        "aliases",
        "status",
        "metadata",
        "created_at",
    ] {
        assert_eq!(edited[field], created[field], "{field} preserved");
    }
    assert_eq!(docs.read(bot, document).await, edited);

    // An edit that changes nothing keeps the version and records nothing.
    let events = docs.events().await.len();
    let same = docs
        .ok(
            bot,
            json!({ "op": "edit", "id": document, "version": 2, "summary": "Shipping steps" }),
        )
        .await;
    assert_eq!(same, edited);
    assert_eq!(docs.events().await.len(), events);

    // Each change appends one content-free event naming only the id.
    let changed: Vec<_> = docs
        .events()
        .await
        .into_iter()
        .filter(|event| event.1 == "document_changed")
        .collect();
    let plain_id = id(&plain).to_string();
    let document_id = document.to_string();
    assert_eq!(
        changed,
        [
            (
                docs.device,
                "document_changed".to_owned(),
                bot,
                0,
                0,
                document_id.clone()
            ),
            (
                docs.device,
                "document_changed".to_owned(),
                bot,
                0,
                0,
                plain_id
            ),
            (
                docs.device,
                "document_changed".to_owned(),
                bot,
                0,
                0,
                document_id
            ),
        ]
    );
    docs.finish().await;
}

#[tokio::test]
async fn links_are_canonical_and_backlinks_derived() {
    let docs = Docs::start().await;
    let bot = docs.default_bot().await;
    let other = docs.add_bot("Other").await;

    let a = id(&docs
        .create(bot, json!({ "title": "A", "content": "a" }))
        .await);
    let b = id(&docs
        .create(bot, json!({ "title": "B", "content": "b" }))
        .await);
    let c = docs
        .create(
            bot,
            json!({ "title": "C", "content": "c", "links": [b, a] }),
        )
        .await;
    assert_eq!(c["links"], json!([a, b]), "{c}");
    let c = id(&c);
    assert_eq!(docs.read(bot, a).await["backlinks"], json!([c]));
    assert_eq!(docs.read(bot, b).await["backlinks"], json!([c]));

    // `link` adds one outbound edge under compare-and-swap.
    let linked = docs
        .ok(
            bot,
            json!({ "op": "link", "id": a, "version": 1, "target_id": b }),
        )
        .await;
    assert_eq!(linked["version"], 2, "{linked}");
    assert_eq!(linked["links"], json!([b]));
    assert_eq!(linked["backlinks"], json!([c]));
    assert_eq!(docs.read(bot, b).await["backlinks"], json!([a, c]));

    // Removing it, then replacing the whole list with an edit.
    let unlinked = docs
        .ok(
            bot,
            json!({ "op": "link", "id": a, "version": 2, "target_id": b, "remove": true }),
        )
        .await;
    assert_eq!(unlinked["version"], 3);
    assert_eq!(unlinked["links"], json!([]));
    let replaced = docs
        .ok(
            bot,
            json!({ "op": "edit", "id": c, "version": 1, "links": [a] }),
        )
        .await;
    assert_eq!(replaced["links"], json!([a]));
    assert_eq!(docs.read(bot, b).await["backlinks"], json!([]));
    assert_eq!(docs.read(bot, a).await["backlinks"], json!([c]));

    // No self links, unknown targets, or targets of another bot.
    let foreign = id(&docs
        .create(other, json!({ "title": "F", "content": "f" }))
        .await);
    for request in [
        json!({ "op": "link", "id": a, "version": 3, "target_id": a }),
        json!({ "op": "edit", "id": a, "version": 3, "links": [a] }),
        json!({ "op": "edit", "id": a, "version": 3, "links": [b, a] }),
    ] {
        docs.refused(bot, request, 400, INVALID).await;
    }
    for target in [0, -1, i64::MAX, foreign] {
        for request in [
            json!({ "op": "link", "id": a, "version": 3, "target_id": target }),
            json!({ "op": "edit", "id": a, "version": 3, "links": [b, target] }),
            json!({ "op": "create", "title": "X", "content": "", "links": [target] }),
            json!({ "op": "create", "title": "X", "content": "", "links": [b, target] }),
        ] {
            docs.refused(bot, request, 400, INVALID).await;
        }
    }
    assert_eq!(docs.read(bot, a).await["version"], 3);
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.document_links")
        .fetch_one(docs.pool())
        .await
        .expect("count links");
    assert_eq!(stored, 1, "only C -> A remains");
    docs.finish().await;
}

#[tokio::test]
async fn bots_never_see_each_others_documents() {
    let docs = Docs::start().await;
    let bot = docs.default_bot().await;
    let other = docs.add_bot("Other").await;

    let mine = docs
        .create(
            bot,
            json!({ "title": "Private plan", "content": "zeppelin route" }),
        )
        .await;
    let document = id(&mine);
    let theirs = docs.ok(other, json!({ "op": "context" })).await;

    for request in [
        json!({ "op": "read", "id": document }),
        json!({ "op": "read", "id": document, "version": 1 }),
        json!({ "op": "history", "id": document }),
        json!({ "op": "edit", "id": document, "version": 1, "title": "Taken" }),
        json!({ "op": "link", "id": document, "version": 1, "target_id": id(&theirs["soul"]) }),
    ] {
        docs.refused(other, request, 400, INVALID).await;
    }
    let found = docs
        .search(other, json!({ "q": "zeppelin", "mode": "keyword" }))
        .await;
    assert_eq!(found["results"], json!([]), "{found}");
    assert_eq!(found["total"], 0);
    let found = docs
        .search(bot, json!({ "q": "zeppelin", "mode": "keyword" }))
        .await;
    assert_eq!(hits(&found), [document]);
    assert_eq!(docs.read(bot, document).await, mine);

    // The server, not the caller, decides the bot: unknown ones are refused.
    for unknown in [0, -1, i64::MAX] {
        docs.refused(unknown, json!({ "op": "context" }), 400, INVALID)
            .await;
    }
    docs.send(&docs.key, r#"{"op":"context"}"#)
        .await
        .assert_json(400, INVALID);

    // Only an active paired device may call.
    let (_, node) = pair(&docs.harness, Kind::Node).await;
    let raw = json!({ "bot_id": bot, "op": "read", "id": document }).to_string();
    docs.send(&node, &raw)
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    docs.send(&"0".repeat(64), &raw)
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    let response = support::request_with_body(
        docs.addr(),
        "POST",
        "/api/documents",
        &[
            JSON,
            &bearer(&docs.key),
            "Origin: https://attacker.example.com",
        ],
        &raw,
    )
    .await;
    response.assert_json(403, r#"{"error":"forbidden"}"#);
    docs.finish().await;
}

#[tokio::test]
async fn history_keeps_every_version() {
    let docs = Docs::start().await;
    let bot = docs.default_bot().await;
    let target = id(&docs
        .create(bot, json!({ "title": "T", "content": "t" }))
        .await);

    let first = docs
        .create(
            bot,
            json!({ "title": "Draft", "content": "one", "tags": ["a"] }),
        )
        .await;
    let document = id(&first);
    docs.ok(
        bot,
        json!({ "op": "edit", "id": document, "version": 1, "title": "Proposal", "links": [target] }),
    )
    .await;
    let third = docs
        .ok(
            bot,
            json!({ "op": "edit", "id": document, "version": 2, "content": "three", "status": "accepted" }),
        )
        .await;
    assert_eq!(version(&third), 3);

    let history = docs
        .ok(bot, json!({ "op": "history", "id": document }))
        .await;
    let versions = history["versions"].as_array().expect("versions");
    assert_eq!(
        versions
            .iter()
            .map(|entry| (
                entry["version"].as_i64(),
                entry["title"].as_str(),
                entry["status"].as_str()
            ))
            .collect::<Vec<_>>(),
        [
            (Some(3), Some("Proposal"), Some("accepted")),
            (Some(2), Some("Proposal"), Some("active")),
            (Some(1), Some("Draft"), Some("active")),
        ],
        "{history}"
    );
    assert_eq!(versions[0]["replaced_at"], Value::Null, "{history}");
    assert_eq!(versions[0]["replaced_by"], Value::Null, "{history}");
    for entry in &versions[1..] {
        assert_eq!(entry["replaced_by"], docs.device, "{history}");
        assert_eq!(entry["replaced_turn"], Value::Null, "{history}");
        assert!(entry["replaced_at"].is_string(), "{history}");
    }

    let paged = docs
        .ok(
            bot,
            json!({ "op": "history", "id": document, "limit": 1, "offset": 1 }),
        )
        .await;
    assert_eq!(paged["versions"].as_array().map(Vec::len), Some(1));
    assert_eq!(paged["versions"][0]["version"], 2, "{paged}");

    // Past versions read back as they were, links included.
    let original = docs
        .ok(bot, json!({ "op": "read", "id": document, "version": 1 }))
        .await;
    assert_eq!(original["version"], 1, "{original}");
    assert_eq!(original["current_version"], 3, "{original}");
    assert_eq!(original["title"], "Draft");
    assert_eq!(original["content"], "one");
    assert_eq!(original["tags"], json!(["a"]));
    assert_eq!(original["links"], json!([]));
    let second = docs
        .ok(bot, json!({ "op": "read", "id": document, "version": 2 }))
        .await;
    assert_eq!(second["title"], "Proposal");
    assert_eq!(second["content"], "one");
    assert_eq!(second["links"], json!([target]));
    let current = docs
        .ok(bot, json!({ "op": "read", "id": document, "version": 3 }))
        .await;
    assert_eq!(current, docs.read(bot, document).await);
    for missing in [0, 4, -1] {
        docs.refused(
            bot,
            json!({ "op": "read", "id": document, "version": missing }),
            400,
            INVALID,
        )
        .await;
    }
    for bad in [
        json!({ "limit": 0 }),
        json!({ "limit": 101 }),
        json!({ "offset": -1 }),
    ] {
        let request = merged(json!({ "op": "history", "id": document }), &bad);
        docs.refused(bot, request, 400, INVALID).await;
    }
    docs.finish().await;
}

#[tokio::test]
async fn stale_versions_conflict_without_side_effects() {
    let docs = Docs::start().await;
    let bot = docs.default_bot().await;
    let other = id(&docs
        .create(bot, json!({ "title": "O", "content": "o" }))
        .await);
    let document = id(&docs
        .create(bot, json!({ "title": "Plan", "content": "v1" }))
        .await);
    let current = docs
        .ok(
            bot,
            json!({ "op": "edit", "id": document, "version": 1, "content": "v2" }),
        )
        .await;
    let events = docs.events().await;

    for stale in [0, 1, 3] {
        for request in [
            json!({ "op": "edit", "id": document, "version": stale, "content": "lost" }),
            json!({ "op": "link", "id": document, "version": stale, "target_id": other }),
        ] {
            docs.refused(bot, request, 409, CONFLICT).await;
        }
    }
    // Missing version is malformed, not a blind overwrite.
    docs.refused(
        bot,
        json!({ "op": "edit", "id": document, "content": "lost" }),
        400,
        INVALID,
    )
    .await;
    assert_eq!(docs.read(bot, document).await, current);
    assert_eq!(docs.events().await, events);
    let versions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.document_versions WHERE document_id = $1")
            .bind(document)
            .fetch_one(docs.pool())
            .await
            .expect("count versions");
    assert_eq!(versions, 1, "only the replaced first version");

    // Of two writers holding the same version exactly one wins.
    let (left, right) = tokio::join!(
        docs.call(
            bot,
            json!({ "op": "edit", "id": document, "version": 2, "content": "left" })
        ),
        docs.call(
            bot,
            json!({ "op": "edit", "id": document, "version": 2, "content": "right" })
        ),
    );
    let mut statuses = [left.status, right.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{left:?} {right:?}");
    let winner = if left.status == 200 { "left" } else { "right" };
    let now = docs.read(bot, document).await;
    assert_eq!(now["content"], winner);
    assert_eq!(now["version"], 3);
    docs.finish().await;
}

#[tokio::test]
async fn soul_and_memory_keep_their_roles() {
    let docs = Docs::start().await;
    let bot = docs.default_bot().await;
    let context = docs.ok(bot, json!({ "op": "context" })).await;

    for role in ["soul", "memory"] {
        let document = id(&context[role]);
        for change in [
            json!({ "title": "Renamed" }),
            json!({ "status": "archived" }),
            json!({ "status": "superseded" }),
            json!({ "content": "x".repeat(8 * 1024 + 1) }),
        ] {
            let request = merged(
                json!({ "op": "edit", "id": document, "version": 1 }),
                &change,
            );
            docs.refused(bot, request, 400, INVALID).await;
        }
        // A device may write them within bounds.
        let content = format!("{role}: {}", "y".repeat(8 * 1024 - role.len() - 2));
        let edited = docs
            .ok(
                bot,
                json!({ "op": "edit", "id": document, "version": 1, "content": content, "tags": ["core"] }),
            )
            .await;
        assert_eq!(edited["version"], 2, "{edited}");
        assert_eq!(edited["role"], role);
        assert_eq!(edited["title"], role.to_uppercase());
        assert_eq!(edited["content"], content);
    }
    let after = docs.ok(bot, json!({ "op": "context" })).await;
    assert_eq!(id(&after["soul"]), id(&context["soul"]));
    assert_eq!(id(&after["memory"]), id(&context["memory"]));
    assert_eq!(after["soul"]["version"], 2);
    docs.finish().await;
}

#[tokio::test]
async fn the_user_profile_is_shared_while_memory_stays_private() {
    let docs = Docs::start().await;
    let first = docs.default_bot().await;
    let second = docs.add_bot("Second").await;
    let mine = docs.ok(first, json!({ "op": "context" })).await;
    let user = id(&mine["user"]);
    let memory = id(&mine["memory"]);

    // MEMORY written by one bot is never another's.
    let remembered = docs
        .ok(
            first,
            json!({ "op": "edit", "id": memory, "version": 1, "content": "Shipped the beta together." }),
        )
        .await;
    for request in [
        json!({ "op": "read", "id": memory }),
        json!({ "op": "history", "id": memory }),
        json!({ "op": "edit", "id": memory, "version": 2, "content": "taken" }),
    ] {
        docs.refused(second, request, 400, INVALID).await;
    }

    // USER written through one bot is what every bot reads.
    let profile = "Dan prefers to be called Dan and likes marmalade.";
    let written = docs
        .ok(
            first,
            json!({ "op": "edit", "id": user, "version": 1, "content": profile }),
        )
        .await;
    assert_eq!(written["version"], 2, "{written}");
    assert_eq!(written["content"], profile);
    assert_eq!(written["bot_id"], Value::Null);
    assert_eq!(written["role"], "user");
    let theirs = docs.ok(second, json!({ "op": "context" })).await;
    assert_eq!(theirs["user"], written, "{theirs}");
    assert_eq!(theirs["memory"]["content"], "", "{theirs}");
    assert_eq!(docs.read(first, memory).await, remembered);
    assert_eq!(docs.read(second, user).await, written);

    // Every bot's writer competes for the same version.
    let events = docs.events().await;
    docs.refused(
        second,
        json!({ "op": "edit", "id": user, "version": 1, "content": "lost" }),
        409,
        CONFLICT,
    )
    .await;
    assert_eq!(docs.events().await, events);
    let cleared = docs
        .ok(
            second,
            json!({ "op": "edit", "id": user, "version": 2, "content": "" }),
        )
        .await;
    assert_eq!(cleared["version"], 3, "{cleared}");
    assert_eq!(cleared["content"], "");
    assert_eq!(
        docs.ok(first, json!({ "op": "context" })).await["user"],
        cleared
    );
    let changed: Vec<_> = docs
        .events()
        .await
        .into_iter()
        .filter(|event| event.1 == "document_changed" && event.5 == user.to_string())
        .map(|event| (event.0, event.2, event.3, event.4))
        .collect();
    assert_eq!(
        changed,
        [(docs.device, first, 0, 0), (docs.device, second, 0, 0)],
        "content-free events of the writing bot"
    );

    // History is the same through either bot, clears included.
    let mut histories = Vec::new();
    for bot in [first, second] {
        let history = docs.ok(bot, json!({ "op": "history", "id": user })).await;
        let versions = history["versions"].as_array().expect("versions");
        assert_eq!(
            versions
                .iter()
                .map(|entry| entry["version"].as_i64())
                .collect::<Vec<_>>(),
            [Some(3), Some(2), Some(1)],
            "{history}"
        );
        assert_eq!(versions[0]["replaced_at"], Value::Null, "{history}");
        assert_eq!(versions[0]["replaced_by"], Value::Null, "{history}");
        assert_eq!(versions[0]["replaced_turn"], Value::Null, "{history}");
        for entry in &versions[1..] {
            assert_eq!(entry["replaced_by"], docs.device, "{history}");
            assert_eq!(entry["replaced_turn"], Value::Null, "{history}");
            assert!(entry["replaced_at"].is_string(), "{history}");
        }
        assert_eq!(
            docs.ok(bot, json!({ "op": "read", "id": user, "version": 3 }))
                .await,
            cleared
        );
        histories.push(history);
    }
    assert_eq!(histories[0], histories[1], "one history for every bot");
    for bot in [first, second] {
        for (past, content) in [(1, ""), (2, profile)] {
            let old = docs
                .ok(bot, json!({ "op": "read", "id": user, "version": past }))
                .await;
            assert_eq!(old["content"], content, "{old}");
            assert_eq!(old["current_version"], 3, "{old}");
            assert_eq!(old["bot_id"], Value::Null, "{old}");
        }
    }

    // Of two bots writing the same version exactly one wins.
    let (left, right) = tokio::join!(
        docs.call(
            first,
            json!({ "op": "edit", "id": user, "version": 3, "content": "left" })
        ),
        docs.call(
            second,
            json!({ "op": "edit", "id": user, "version": 3, "content": "right" })
        ),
    );
    let mut statuses = [left.status, right.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{left:?} {right:?}");
    let winner = if left.status == 200 { "left" } else { "right" };
    let now = docs.read(second, user).await;
    assert_eq!(now["content"], winner);
    assert_eq!(now["version"], 4);

    // Only a known bot reaches it.
    for unknown in [0, -1, i64::MAX] {
        for request in [
            json!({ "op": "read", "id": user }),
            json!({ "op": "edit", "id": user, "version": 4, "content": "x" }),
        ] {
            docs.refused(unknown, request, 400, INVALID).await;
        }
    }
    assert_eq!(docs.read(first, user).await, now);
    docs.finish().await;
}

#[tokio::test]
async fn the_user_profile_is_content_only_unlinked_and_unsearchable() {
    let docs = Docs::start().await;
    let bot = docs.default_bot().await;
    let other = docs.add_bot("Other").await;
    let user = id(&docs.ok(bot, json!({ "op": "context" })).await["user"]);
    let note = id(&docs
        .create(bot, json!({ "title": "Note", "content": "plain" }))
        .await);
    let source = docs.cursor(note).await;
    let written = docs
        .ok(
            bot,
            json!({ "op": "edit", "id": user, "version": 1, "content": "Dan likes marmalade." }),
        )
        .await;
    let events = docs.events().await;
    let count = docs.documents().await;

    // Any field but content is refused, even when it would change nothing.
    for change in [
        json!({ "title": "Profile" }),
        json!({ "title": "USER" }),
        json!({ "summary": "Dan" }),
        json!({ "summary": "" }),
        json!({ "tags": ["profile"] }),
        json!({ "tags": [] }),
        json!({ "aliases": ["Me"] }),
        json!({ "aliases": [] }),
        json!({ "status": "archived" }),
        json!({ "status": "active" }),
        json!({ "metadata": { "kind": "profile" } }),
        json!({ "metadata": {} }),
        json!({ "links": [note] }),
        json!({ "links": [] }),
        json!({ "sources": [source] }),
    ] {
        for content in [None, Some("Dan likes tea.")] {
            let mut request = merged(json!({ "op": "edit", "id": user, "version": 2 }), &change);
            if let Some(content) = content {
                request["content"] = json!(content);
            }
            docs.refused(bot, request, 400, INVALID).await;
        }
    }
    // No link leads from or to it, through `link`, `create`, or `edit`.
    for request in [
        json!({ "op": "link", "id": user, "version": 2, "target_id": note }),
        json!({ "op": "link", "id": user, "version": 2, "target_id": note, "remove": true }),
        json!({ "op": "link", "id": note, "version": 1, "target_id": user }),
        json!({ "op": "edit", "id": note, "version": 1, "links": [user] }),
        json!({ "op": "create", "title": "X", "content": "", "links": [user] }),
        json!({ "op": "create", "title": "X", "content": "", "links": [note, user] }),
    ] {
        docs.refused(bot, request, 400, INVALID).await;
    }
    // Credentials and more than 8 KiB are refused like in SOUL and MEMORY.
    for content in [
        format!("token: {SHAPED}"),
        "u".repeat(CONTEXT_BYTES + 1),
        format!("{}한", "u".repeat(CONTEXT_BYTES - 2)),
    ] {
        docs.refused(
            bot,
            json!({ "op": "edit", "id": user, "version": 2, "content": content }),
            400,
            INVALID,
        )
        .await;
    }
    assert_eq!(docs.read(other, user).await, written);
    assert_eq!(docs.read(bot, note).await["backlinks"], json!([]));
    assert_eq!(docs.read(bot, note).await["version"], 1);
    assert_eq!(docs.documents().await, count);
    assert_eq!(docs.events().await, events);
    let links: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.document_links")
        .fetch_one(docs.pool())
        .await
        .expect("count links");
    assert_eq!(links, 0);

    // No bot finds it, by its words, by listing, or by links.
    for bot in [bot, other] {
        for filters in [
            json!({ "q": "marmalade", "mode": "keyword" }),
            json!({ "phrase": "likes marmalade", "mode": "keyword" }),
            json!({ "q": "USER", "mode": "keyword" }),
            json!({ "linked_to": user }),
            json!({ "linked_from": user }),
        ] {
            let found = docs.search(bot, filters.clone()).await;
            assert_eq!(found["results"], json!([]), "{filters}: {found}");
            assert_eq!(found["total"], 0, "{filters}: {found}");
        }
        let listed = docs.search(bot, json!({ "limit": 50 })).await;
        assert!(!hits(&listed).contains(&user), "{listed}");
    }

    // The full 8 KiB fits, and it is never split for semantic search.
    let largest = "u".repeat(CONTEXT_BYTES);
    let full = docs
        .ok(
            other,
            json!({ "op": "edit", "id": user, "version": 2, "content": largest }),
        )
        .await;
    assert_eq!(full["version"], 3, "{full}");
    assert_eq!(full["content"].as_str().map(str::len), Some(CONTEXT_BYTES));
    let chunks: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.document_chunks WHERE document_id = $1")
            .bind(user)
            .fetch_one(docs.pool())
            .await
            .expect("count chunks");
    assert_eq!(chunks, 0, "USER is never indexed");
    docs.finish().await;
}

/// The upgrade adds one empty USER and copies nothing into it: what older
/// MEMORY documents say about the user stays where it was.
#[tokio::test]
async fn the_upgrade_adds_one_empty_user_and_leaves_memory_alone() {
    let test_db = TestDb::create().await;
    let pool = test_db.pool().await;
    db::migrator()
        .run_to(BEFORE_USER, &pool)
        .await
        .expect("migrate to before the USER profile");
    let device: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
    )
    .bind(vec![3_u8; 32])
    .fetch_one(&pool)
    .await
    .expect("insert a legacy device");
    for name in ["Old", "Older"] {
        sqlx::query("INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2)")
            .bind(name)
            .bind(device)
            .execute(&pool)
            .await
            .expect("insert a legacy bot");
    }
    sqlx::query(
        "UPDATE croffle.documents d \
         SET content = 'The user is Dan and prefers short answers.', version = 2 \
         FROM croffle.bot_contexts x WHERE d.id IN (x.soul_document_id, x.memory_document_id)",
    )
    .execute(&pool)
    .await
    .expect("write legacy SOUL and MEMORY");
    let rows =
        "SELECT id, bot_id, title, content, version, status FROM croffle.documents ORDER BY id";
    let before: Vec<(i64, Option<i64>, String, String, i64, String)> = sqlx::query_as(rows)
        .fetch_all(&pool)
        .await
        .expect("read legacy documents");
    assert_eq!(before.len(), 4, "{before:?}");

    db::migrate(&pool).await.expect("upgrade the database");
    support::assert_migrated(&pool).await;

    let after: Vec<(i64, Option<i64>, String, String, i64, String)> = sqlx::query_as(rows)
        .fetch_all(&pool)
        .await
        .expect("read upgraded documents");
    let (shared, kept): (Vec<_>, Vec<_>) = after.into_iter().partition(|row| row.1.is_none());
    assert_eq!(kept, before, "bot documents are untouched");
    assert_eq!(shared.len(), 1, "{shared:?}");
    let (user, _, title, content, version, status) = shared[0].clone();
    assert_eq!(
        (title.as_str(), content.as_str(), version, status.as_str()),
        ("USER", "", 1, "active")
    );
    let versions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.document_versions WHERE document_id = $1")
            .bind(user)
            .fetch_one(&pool)
            .await
            .expect("count USER versions");
    assert_eq!(versions, 0);

    // A second unowned document cannot exist, and new bots add none.
    let duplicate =
        sqlx::query("INSERT INTO croffle.documents (bot_id, title) VALUES (NULL, 'USER')")
            .execute(&pool)
            .await
            .expect_err("a second USER");
    assert_eq!(
        duplicate.as_database_error().and_then(|error| error.code()),
        Some("23505".into()),
        "unique violation: {duplicate}"
    );
    sqlx::query("INSERT INTO croffle.bots (name, created_by) VALUES ('New', $1)")
        .bind(device)
        .execute(&pool)
        .await
        .expect("insert a bot after the upgrade");
    let unowned: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM croffle.documents WHERE bot_id IS NULL")
            .fetch_all(&pool)
            .await
            .expect("read unowned documents");
    assert_eq!(unowned, [user]);
    pool.close().await;
    test_db.drop_database().await;
}

#[tokio::test]
async fn credentials_are_refused_in_every_field() {
    let docs = Docs::start().await;
    let bot = docs.default_bot().await;
    let document = docs
        .create(bot, json!({ "title": "Clean", "content": "nothing here" }))
        .await;
    let soul = docs.ok(bot, json!({ "op": "context" })).await["soul"].clone();
    let events = docs.events().await;
    let count = docs.documents().await;

    for field in [
        json!({ "title": format!("key {SHAPED}") }),
        json!({ "summary": format!("uses {SHAPED}") }),
        json!({ "content": format!("token: {SHAPED}") }),
        json!({ "content": "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7\n-----END PRIVATE KEY-----" }),
        json!({ "tags": [SHAPED] }),
        json!({ "aliases": [SHAPED] }),
        json!({ "metadata": { "note": SHAPED } }),
        json!({ "metadata": { "nested": { "password": "hunter2-correct-horse" } } }),
    ] {
        let create = merged(
            json!({ "op": "create", "title": "T", "content": "" }),
            &field,
        );
        docs.refused(bot, create, 400, INVALID).await;
        for target in [&document, &soul] {
            let edit = merged(
                json!({ "op": "edit", "id": id(target), "version": 1 }),
                &field,
            );
            docs.refused(bot, edit, 400, INVALID).await;
        }
    }
    for search in [
        json!({ "op": "search", "q": SHAPED }),
        json!({ "op": "search", "phrase": SHAPED }),
        json!({ "op": "search", "tags": [SHAPED] }),
    ] {
        docs.refused(bot, search, 400, INVALID).await;
    }

    assert_eq!(docs.documents().await, count);
    assert_eq!(docs.events().await, events);
    assert_eq!(docs.read(bot, id(&document)).await, document);
    let leaked: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM croffle.documents d WHERE to_jsonb(d)::text LIKE '%' || $1 || '%') \
              + (SELECT count(*) FROM croffle.document_versions v WHERE v.snapshot::text LIKE '%' || $1 || '%') \
              + (SELECT count(*) FROM croffle.events e WHERE e.text LIKE '%' || $1 || '%')",
    )
    .bind(SHAPED)
    .fetch_one(docs.pool())
    .await
    .expect("scan for the credential");
    assert_eq!(leaked, 0);
    docs.finish().await;
}

#[tokio::test]
async fn requests_are_strict_and_bounded() {
    let docs = Docs::start().await;
    let bot = docs.default_bot().await;
    let document = id(&docs
        .create(bot, json!({ "title": "Doc", "content": "" }))
        .await);
    let count = docs.documents().await;

    for request in [
        json!({}),
        json!({ "op": "delete", "id": document }),
        json!({ "op": "read" }),
        json!({ "op": "read", "id": "1" }),
        json!({ "op": "read", "id": document, "extra": true }),
        json!({ "op": "create", "content": "" }),
        json!({ "op": "create", "title": "", "content": "" }),
        json!({ "op": "create", "title": "   ", "content": "" }),
        json!({ "op": "create", "title": "t".repeat(181), "content": "" }),
        json!({ "op": "create", "title": "T", "content": "", "status": "deleted" }),
        json!({ "op": "create", "title": "T", "content": "", "tags": [""] }),
        json!({ "op": "create", "title": "T", "content": "", "tags": "a" }),
        json!({ "op": "create", "title": "T", "content": "", "metadata": [] }),
        json!({ "op": "create", "title": "T", "content": "", "metadata": "x" }),
        json!({ "op": "create", "title": "T", "content": "", "version": 1 }),
        json!({ "op": "create", "title": "T", "content": "", "sources": [i64::MAX] }),
        json!({ "op": "create", "title": "T", "content": "c".repeat(64 * 1024 + 1) }),
        json!({ "op": "create", "title": "T", "content": "", "tags": (0..33).map(|n| format!("t{n}")).collect::<Vec<_>>() }),
        json!({ "op": "search", "limit": 0 }),
        json!({ "op": "search", "offset": -1 }),
        json!({ "op": "search", "from": "2026-02-30" }),
        json!({ "op": "search", "from": "2026-03-02", "to": "2026-03-01" }),
        json!({ "op": "search", "status": "deleted" }),
        json!({ "op": "search", "mode": "fuzzy", "q": "a" }),
        json!({ "op": "search", "mode": "semantic" }),
        json!({ "op": "search", "q": "q".repeat(513) }),
        json!({ "op": "search", "unknown": 1 }),
    ] {
        docs.refused(bot, request, 400, INVALID).await;
    }
    for raw in [
        format!(r#"{{"bot_id":{bot},"op":"context","op":"read"}}"#),
        format!(
            r#"{{"bot_id":{bot},"op":"create","title":"T","content":"","metadata":{{"a":1,"a":2}}}}"#
        ),
        format!(r#"[{{"bot_id":{bot},"op":"context"}}]"#),
        format!(r#"{{"bot_id":"{bot}","op":"context"}}"#),
    ] {
        docs.send(&docs.key, &raw).await.assert_json(400, INVALID);
    }

    // The largest document fits the route; a larger body does not.
    let largest = docs
        .create(
            bot,
            json!({ "title": "Big", "content": "c".repeat(64 * 1024) }),
        )
        .await;
    assert_eq!(largest["content"].as_str().map(str::len), Some(64 * 1024));
    let oversized =
        json!({ "bot_id": bot, "op": "create", "title": "T", "content": "c".repeat(129 * 1024) });
    docs.send(&docs.key, &oversized.to_string())
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    assert_eq!(docs.documents().await, count + 1);
    docs.finish().await;
}

#[tokio::test]
async fn sources_record_same_bot_events() {
    let docs = Docs::start().await;
    let bot = docs.default_bot().await;
    let other = docs.add_bot("Other").await;
    let first = id(&docs
        .create(bot, json!({ "title": "S1", "content": "" }))
        .await);
    let foreign = id(&docs
        .create(other, json!({ "title": "S2", "content": "" }))
        .await);
    let second = id(&docs
        .create(bot, json!({ "title": "S3", "content": "" }))
        .await);
    let (mine, theirs, later) = (
        docs.cursor(first).await,
        docs.cursor(foreign).await,
        docs.cursor(second).await,
    );

    let created = docs
        .create(
            bot,
            json!({ "title": "Derived", "content": "", "sources": [mine] }),
        )
        .await;
    let derived = id(&created);
    assert_eq!(created["sources"], json!([mine]), "{created}");
    for sources in [json!([theirs]), json!([0]), json!([i64::MAX])] {
        docs.refused(
            bot,
            json!({ "op": "edit", "id": derived, "version": 1, "sources": sources }),
            400,
            INVALID,
        )
        .await;
    }
    // Provenance accumulates, newest first.
    let edited = docs
        .ok(
            bot,
            json!({ "op": "edit", "id": derived, "version": 1, "content": "more", "sources": [later] }),
        )
        .await;
    assert_eq!(edited["sources"], json!([later, mine]), "{edited}");
    docs.finish().await;
}

#[tokio::test]
async fn keyword_search_matches_words_korean_and_typos() {
    let docs = Docs::start().await;
    let bot = docs.default_bot().await;
    let k8s = id(&docs
        .create(
            bot,
            json!({ "title": "Cluster upgrades", "content": "Upgrade the kubernetes control plane before the workers." }),
        )
        .await);
    let korean = id(&docs
        .create(
            bot,
            json!({ "title": "주간 회의록", "content": "데이터베이스 배포 절차를 다음 주에 검토한다." }),
        )
        .await);
    let aliased = id(&docs
        .create(
            bot,
            json!({ "title": "Incident review", "aliases": ["Postmortem"], "content": "What broke and why." }),
        )
        .await);
    let mode = json!("keyword");

    let found = docs
        .search(bot, json!({ "q": "kubernetes", "mode": mode }))
        .await;
    assert_eq!(hits(&found), [k8s], "{found}");
    assert_eq!(found["mode"], "keyword");
    assert_eq!(found["semantic"], "skipped");
    let snippet = found["results"][0]["snippet"].as_str().expect("snippet");
    assert!(snippet.contains("kubernetes"), "{found}");
    assert_eq!(found["results"][0]["version"], 1);
    assert_eq!(found["results"][0]["title"], "Cluster upgrades");

    // Case-insensitive, one typo away, and by alias.
    for q in ["KUBERNETES", "kubernets", "Kubernete"] {
        let found = docs.search(bot, json!({ "q": q, "mode": mode })).await;
        assert_eq!(hits(&found), [k8s], "{q}: {found}");
    }
    let found = docs
        .search(bot, json!({ "q": "postmortem", "mode": mode }))
        .await;
    assert_eq!(hits(&found), [aliased], "{found}");

    // Korean: two-syllable substrings inside words, and particles stripped.
    for q in ["회의", "배포", "이터", "회의를", "데이터베이스", "절차"] {
        let found = docs.search(bot, json!({ "q": q, "mode": mode })).await;
        assert_eq!(hits(&found), [korean], "{q}: {found}");
    }
    let found = docs
        .search(
            bot,
            json!({ "q": "다음 주", "phrase": "배포 절차", "mode": mode }),
        )
        .await;
    assert_eq!(hits(&found), [korean], "{found}");
    let found = docs
        .search(bot, json!({ "phrase": "절차 배포", "mode": mode }))
        .await;
    assert_eq!(
        hits(&found),
        Vec::<i64>::new(),
        "phrase is contiguous: {found}"
    );

    // More matched tokens rank higher; an exact title ranks first.
    let found = docs
        .search(
            bot,
            json!({ "q": "upgrade kubernetes workers", "mode": mode }),
        )
        .await;
    assert_eq!(hits(&found)[0], k8s, "{found}");
    let near = id(&docs
        .create(bot, json!({ "title": "Incident review notes", "content": "incident review incident review" }))
        .await);
    let found = docs
        .search(bot, json!({ "q": "incident review", "mode": mode }))
        .await;
    assert_eq!(hits(&found), [aliased, near], "{found}");

    let found = docs
        .search(bot, json!({ "q": "nonexistentword", "mode": mode }))
        .await;
    assert_eq!(found["results"], json!([]));
    assert_eq!(found["total"], 0);
    docs.finish().await;
}

#[tokio::test]
async fn search_filters_apply_before_paging() {
    let docs = Docs::start().await;
    let bot = docs.default_bot().await;
    let alpha = docs
        .note(
            bot,
            "Alpha",
            json!({ "tags": ["ops", "db"], "metadata": { "kind": "journal", "day": 1 } }),
        )
        .await;
    let beta = docs
        .note(
            bot,
            "Beta",
            json!({ "tags": ["ops"], "status": "accepted", "metadata": { "kind": "adr" } }),
        )
        .await;
    let gamma = docs
        .note(
            bot,
            "Gamma",
            json!({ "tags": ["ops", "db"], "status": "archived" }),
        )
        .await;
    let delta = docs
        .note(bot, "Delta", json!({ "links": [alpha, beta] }))
        .await;
    // Long before the contexts, which were created just now.
    docs.set_updated(alpha, "2020-03-01T23:59:59Z").await;
    docs.set_updated(beta, "2020-03-02T00:00:00Z").await;
    docs.set_updated(gamma, "2020-03-02T12:00:00Z").await;
    docs.set_updated(delta, "2020-03-05T08:00:00Z").await;
    let context = docs.ok(bot, json!({ "op": "context" })).await;
    let mut contexts = vec![id(&context["soul"]), id(&context["memory"])];
    contexts.sort_unstable();
    let mode = json!("keyword");

    // Empty q lists everything but archived, most recently updated first.
    let all = docs.search(bot, json!({})).await;
    assert_eq!(all["semantic"], "skipped", "{all}");
    assert_eq!(all["total"], 5, "{all}");
    let listed = hits(&all);
    let mut newest = listed[..2].to_vec();
    newest.sort_unstable();
    assert_eq!(newest, contexts, "{all}");
    assert_eq!(&listed[2..], [delta, beta, alpha], "{all}");

    for (filters, expected) in [
        (json!({ "tags": ["ops"] }), vec![beta, alpha]),
        (json!({ "tags": ["ops", "db"] }), vec![alpha]),
        (json!({ "tags": ["db"], "status": "archived" }), vec![gamma]),
        (json!({ "status": "archived" }), vec![gamma]),
        (json!({ "status": "accepted" }), vec![beta]),
        (json!({ "metadata": { "kind": "journal" } }), vec![alpha]),
        (json!({ "metadata": { "kind": "adr" } }), vec![beta]),
        (
            json!({ "metadata": { "kind": "journal", "day": 2 } }),
            vec![],
        ),
        (
            json!({ "from": "2020-03-02", "to": "2020-03-02" }),
            vec![beta],
        ),
        (json!({ "to": "2020-03-01" }), vec![alpha]),
        (
            json!({ "from": "2020-03-03", "to": "2020-03-31" }),
            vec![delta],
        ),
        (
            json!({ "from": "2020-03-02", "to": "2020-03-02", "status": "archived" }),
            vec![gamma],
        ),
        (json!({ "linked_from": delta }), vec![beta, alpha]),
        (json!({ "linked_to": alpha }), vec![delta]),
        (json!({ "linked_to": beta, "tags": ["ops"] }), vec![]),
        (
            json!({ "q": "rollout", "tags": ["ops", "db"], "mode": mode }),
            vec![alpha],
        ),
        (
            json!({ "q": "rollout", "status": "archived", "mode": mode }),
            vec![gamma],
        ),
        (
            json!({ "q": "rollout", "phrase": "Beta notes", "mode": mode }),
            vec![beta],
        ),
        (
            json!({ "q": "rollout", "linked_to": beta, "mode": mode }),
            vec![delta],
        ),
    ] {
        let found = docs.search(bot, filters.clone()).await;
        assert_eq!(hits(&found), expected, "{filters}: {found}");
        assert_eq!(found["total"], expected.len(), "{filters}: {found}");
    }

    // Paging happens after filtering; totals count every match.
    let first = docs
        .search(bot, json!({ "q": "rollout", "limit": 2, "mode": mode }))
        .await;
    let second = docs
        .search(
            bot,
            json!({ "q": "rollout", "limit": 2, "offset": 2, "mode": mode }),
        )
        .await;
    assert_eq!(first["total"], 3, "{first}");
    assert_eq!(second["total"], 3, "{second}");
    assert_eq!(first["limit"], 2);
    assert_eq!(second["offset"], 2);
    let mut paged = hits(&first);
    paged.extend(hits(&second));
    paged.sort_unstable();
    assert_eq!(paged, [alpha, beta, delta], "{first} {second}");
    let capped = docs.search(bot, json!({ "limit": 500 })).await;
    assert_eq!(capped["limit"], 50, "{capped}");
    let default = docs.search(bot, json!({})).await;
    assert_eq!(default["limit"], 10);
    assert_eq!(default["offset"], 0);
    docs.finish().await;
}

/// Without pgvector or a configured embedding server, semantic search
/// refuses rather than pretending, hybrid search says it fell back to
/// keywords, and keyword search is unaffected. The live model is covered by
/// `cargo run --example semantic_search` (see that file).
#[tokio::test]
async fn semantic_search_reports_itself_unavailable() {
    let docs = Docs::start().await;
    sqlx::query("DROP EXTENSION IF EXISTS vector")
        .execute(docs.pool())
        .await
        .expect("drop pgvector from the test database");
    let bot = docs.default_bot().await;
    let document = id(&docs
        .create(
            bot,
            json!({ "title": "Backups", "content": "Nightly backups go to the NAS." }),
        )
        .await);

    docs.refused(
        bot,
        json!({ "op": "search", "q": "backups", "mode": "semantic" }),
        503,
        r#"{"error":"unavailable"}"#,
    )
    .await;
    let found = docs.search(bot, json!({ "q": "backups" })).await;
    assert_eq!(found["mode"], "hybrid", "{found}");
    assert_eq!(found["semantic"], "unavailable", "{found}");
    assert_eq!(hits(&found), [document], "{found}");
    assert_eq!(found["results"][0]["similarity"], Value::Null, "{found}");
    let found = docs
        .search(bot, json!({ "q": "backups", "mode": "keyword" }))
        .await;
    assert_eq!(found["semantic"], "skipped", "{found}");
    assert_eq!(hits(&found), [document], "{found}");
    docs.finish().await;
}
