//! The inbound MCP server external agents connect to: one `/mcp` URL for
//! every bot, OAuth with dynamic registration and PKCE, and the bot chosen
//! by a paired device at consent and nowhere else. Grants see only their
//! own items and their bot's name, need a scope for every other tool, and
//! end with a disconnect, a revoked device, or a replayed refresh token.
//! With `knowledge:read` they also search, live and without anything being
//! copied, that bot's MEMORY and ordinary documents, and never any other
//! context. Chatting with the bot is [`ask`]'s. No test uses a real
//! credential.

use std::collections::BTreeSet;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use croffle_engine::ai::Ai;
use croffle_engine::auth::Kind;
use croffle_engine::events::Events;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_proto::v1;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::{Url, form_urlencoded};

use crate::fakes::{self, Fakes, TOKEN_A};
use crate::support::mcp::pair;
use crate::support::{self, Harness, RawResponse, TestDb, TestServer};

mod ask;

const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(50);
const JSON: &str = "Content-Type: application/json";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded";
/// The engine as [`support::request`] names it.
const ORIGIN: &str = "http://localhost";
const RESOURCE: &str = "http://localhost/mcp";
const METADATA: &str = "/.well-known/oauth-protected-resource/mcp";
const REDIRECT: &str = "http://127.0.0.1:43117/callback";
const STATE: &str = "fake-client-state";
/// Fabricated PKCE verifiers.
const VERIFIER: &str = "fake-verifier-0123456789-0123456789-0123456789";
const OTHER_VERIFIER: &str = "fake-verifier-9876543210-9876543210-9876543210";
const SCOPES: [&str; 7] = [
    "messages:write",
    "messages:read",
    "questions:ask",
    "information:write",
    "knowledge:read",
    "tasks:create",
    "tasks:read",
];
/// Text of the context that no search may ever find: every SOUL and USER,
/// and whatever else a test puts it in.
const PRIVATE: &str = "private-context-sentinel";

/// An access and refresh token of a grant to `client`.
struct Tokens {
    client: String,
    access: String,
    refresh: String,
}

/// An engine with a paired device and two bots, `Alpha` and `Bravo`.
struct Env {
    harness: Harness,
    fakes: Fakes,
    device: i64,
    key: String,
    alpha: i64,
    bravo: i64,
    chat: croffle_engine::chat::Chat,
}

impl Env {
    async fn start() -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let fakes = Fakes::new();
        fakes.install();
        let ai = Ai::new(fakes.home())
            .with_bins(fakes.codex(), fakes.claude())
            .with_limits(Duration::from_secs(20), Duration::from_secs(60));
        let state = AppState::with_ai(pool.clone(), ai);
        let chat = croffle_engine::chat::Chat::new(
            pool.clone(),
            state.events().clone(),
            state.ai().clone(),
            state.nodes().clone(),
        );
        let app = http::router(state);
        let server = TestServer::serve(app, IngressPolicy::default()).await;
        let harness = Harness { db, pool, server };
        let (device, key) = pair(&harness, Kind::Device).await;
        let alpha = bot(&harness, &key, "Alpha").await;
        let bravo = bot(&harness, &key, "Bravo").await;
        sqlx::query(
            "UPDATE croffle.documents SET content = $1 \
             WHERE id NOT IN (SELECT memory_document_id FROM croffle.bot_contexts)",
        )
        .bind(PRIVATE)
        .execute(&harness.pool)
        .await
        .expect("fill SOUL and USER");
        Self {
            harness,
            fakes,
            device,
            key,
            alpha,
            bravo,
            chat,
        }
    }

    /// Lets both bots answer through the fake Claude account `alpha`.
    async fn sign_in(&self) {
        let account = self.account(TOKEN_A).await;
        for bot in [self.alpha, self.bravo] {
            self.answer_with(bot, &[account]).await;
        }
    }

    /// Adds a Claude account signed in with `token`; answers its ID.
    async fn account(&self, token: &str) -> i64 {
        let account = json!({ "provider": "claude", "label": fakes::tag(token) });
        let created = body(&self.post("/api/ai/accounts", &account).await, 201);
        let id = created["id"].as_i64().expect("account ID");
        let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
            .bind(id)
            .fetch_one(&self.harness.pool)
            .await
            .expect("read account directory");
        self.fakes.sign_in("claude", &dir, token);
        id
    }

    /// Makes `bot` answer with the first of `accounts` that can.
    async fn answer_with(&self, bot: i64, accounts: &[i64]) {
        let steps: Vec<Value> = accounts
            .iter()
            .map(|id| json!({ "provider": "claude", "account_id": id, "model": "" }))
            .collect();
        let choice = json!({ "bot_id": bot, "steps": steps });
        let saved = self.post("/api/ai/settings", &choice).await;
        assert_eq!(saved.status, 200, "{saved:?}");
    }

    /// `POST` of `value` by the paired device.
    async fn post(&self, path: &str, value: &Value) -> RawResponse {
        let bearer = format!("Authorization: Bearer {}", self.key);
        self.send(path, &[JSON, &bearer], &value.to_string()).await
    }

    async fn send(&self, path: &str, headers: &[&str], text: &str) -> RawResponse {
        support::request_with_body(self.harness.addr(), "POST", path, headers, text).await
    }

    /// An owner operation on `bot`; answers its Connected apps view.
    async fn manage(&self, bot: i64, op: &str, mut fields: Value) -> Value {
        fields["op"] = json!(op);
        fields["bot_id"] = json!(bot);
        let view = body(&self.post("/api/connect", &fields).await, 200);
        let shown: BTreeSet<&str> = view
            .as_object()
            .expect("a view")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(shown, BTreeSet::from(["grants", "items", "url"]), "{view}");
        view
    }

    /// A document operation of the device on `bot`; answers its result.
    async fn document(&self, bot: i64, op: &str, mut fields: Value) -> Value {
        fields["op"] = json!(op);
        fields["bot_id"] = json!(bot);
        body(&self.post("/api/documents", &fields).await, 200)
    }

    /// Creates a document of `bot`; answers it.
    async fn write(&self, bot: i64, title: &str, content: &str) -> Value {
        let fields = json!({ "title": title, "content": content });
        self.document(bot, "create", fields).await
    }

    /// Applies `changes` to the current version of `document`.
    async fn rewrite(&self, bot: i64, document: &Value, mut changes: Value) {
        let id = json!({ "id": document["id"] });
        let current = self.document(bot, "read", id).await;
        changes["id"] = current["id"].clone();
        changes["version"] = current["version"].clone();
        self.document(bot, "edit", changes).await;
    }

    /// Replaces the MEMORY of `bot`; answers its ID.
    async fn remember(&self, bot: i64, text: &str) -> Value {
        let memory = self.document(bot, "context", json!({})).await["memory"].clone();
        self.rewrite(bot, &memory, json!({ "content": text })).await;
        memory["id"].clone()
    }

    /// Stores a document of `bot` that only the engine itself can make;
    /// answers its ID.
    async fn learned(&self, bot: i64, kind: &str, status: &str, content: &str) -> Value {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.documents (bot_id, title, status, metadata, content) \
             VALUES ($1, 'Learned ' || $2::text, $3, \
                     jsonb_build_object('kind', $2::text, 'learned', true), $4) RETURNING id",
        )
        .bind(bot)
        .bind(kind)
        .bind(status)
        .bind(content)
        .fetch_one(&self.harness.pool)
        .await
        .expect("add an engine-made document");
        json!(id)
    }

    async fn refused(&self, bot: i64, op: &str, mut fields: Value) {
        fields["op"] = json!(op);
        fields["bot_id"] = json!(bot);
        let response = self.post("/api/connect", &fields).await;
        assert_eq!(response.status, 400, "{fields}: {response:?}");
    }

    async fn registration(&self, redirect: &str) -> RawResponse {
        let client = json!({
            "client_name": "Example Agent",
            "redirect_uris": [redirect],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        });
        self.send("/oauth/register", &[JSON], &client.to_string())
            .await
    }

    async fn register(&self) -> String {
        let client = body(&self.registration(REDIRECT).await, 201);
        assert_eq!(client["redirect_uris"], json!([REDIRECT]));
        assert_eq!(client["token_endpoint_auth_method"], "none");
        assert!(client.get("client_secret").is_none(), "a public client");
        client["client_id"].as_str().expect("client ID").to_owned()
    }

    /// The authorization request of `client`, with `changes` replacing or,
    /// when empty, removing parameters.
    async fn authorize(&self, client: &str, changes: &[(&str, &str)]) -> RawResponse {
        let challenge = challenge(VERIFIER);
        let mut query = form_urlencoded::Serializer::new(String::new());
        for (name, value) in [
            ("response_type", "code"),
            ("client_id", client),
            ("redirect_uri", REDIRECT),
            ("state", STATE),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("resource", RESOURCE),
            ("scope", ""),
        ] {
            let value = changes
                .iter()
                .find(|(changed, _)| *changed == name)
                .map_or(value, |(_, value)| *value);
            if !value.is_empty() {
                query.append_pair(name, value);
            }
        }
        let target = format!("/oauth/authorize?{}", query.finish());
        support::get(self.harness.addr(), &target).await
    }

    /// The consent request that authorizing `client` opens.
    async fn request(&self, client: &str, scope: &str) -> String {
        opened(&self.authorize(client, &[("scope", scope)]).await)
    }

    async fn consent(&self, value: Value) -> RawResponse {
        self.post("/api/connect/consent", &value).await
    }

    /// The redirect back to the client after `value` settled a request.
    async fn settled(&self, value: Value) -> Url {
        let answer = body(&self.consent(value).await, 200);
        let url = Url::parse(answer["redirect_uri"].as_str().expect("redirect")).expect("URL");
        assert_eq!(&url[..url::Position::AfterPath], REDIRECT);
        assert_eq!(param(&url, "state").as_deref(), Some(STATE));
        assert_eq!(param(&url, "iss").as_deref(), Some(ORIGIN));
        url
    }

    /// The code of `client` for `bot`, allowed `scopes`.
    async fn code(&self, client: &str, bot: i64, scopes: &[&str]) -> String {
        let request = self.request(client, "").await;
        let mut allow =
            json!({ "op": "allow", "request": request, "bot_id": bot, "scopes": scopes });
        if scopes.contains(&"questions:ask") {
            allow["enable_chat"] = json!(true);
        }
        let url = self.settled(allow).await;
        param(&url, "code").expect("authorization code")
    }

    async fn token(&self, form: &[(&str, &str)]) -> RawResponse {
        let text = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form)
            .finish();
        self.send("/oauth/token", &[FORM], &text).await
    }

    async fn exchange(&self, client: &str, code: &str, verifier: &str) -> RawResponse {
        self.token(&[
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", verifier),
            ("resource", RESOURCE),
        ])
        .await
    }

    async fn refresh(&self, client: &str, refresh: &str) -> RawResponse {
        self.token(&[
            ("grant_type", "refresh_token"),
            ("client_id", client),
            ("refresh_token", refresh),
            ("resource", RESOURCE),
        ])
        .await
    }

    /// A new client connected to `bot` with `scopes`.
    async fn connect(&self, bot: i64, scopes: &[&str]) -> Tokens {
        let client = self.register().await;
        let code = self.code(&client, bot, scopes).await;
        tokens(&client, &self.exchange(&client, &code, VERIFIER).await)
    }

    async fn rpc(&self, access: &str, method: &str, params: Value) -> RawResponse {
        let bearer = format!("Authorization: Bearer {access}");
        let request = json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params });
        self.send(
            "/mcp",
            &[
                JSON,
                "Accept: application/json, text/event-stream",
                "MCP-Protocol-Version: 2025-11-25",
                &bearer,
            ],
            &request.to_string(),
        )
        .await
    }

    /// The result of an accepted MCP request.
    async fn result(&self, access: &str, method: &str, params: Value) -> Value {
        let answer = body(&self.rpc(access, method, params).await, 200);
        assert_eq!(answer["jsonrpc"], "2.0", "{answer}");
        assert_eq!(answer["id"], 7, "{answer}");
        assert!(answer.get("error").is_none(), "{answer}");
        answer["result"].clone()
    }

    /// The payload of a tool call, or the text of a refused one, which
    /// starts with its fault.
    async fn try_tool(&self, access: &str, name: &str, args: Value) -> Result<Value, String> {
        let params = json!({ "name": name, "arguments": args });
        let response = self.rpc(access, "tools/call", params).await;
        if response.status != 200 {
            return Err(response.body);
        }
        let result = body(&response, 200)["result"].clone();
        let text = result["content"][0]["text"].as_str().expect("text content");
        if result["isError"] == json!(true) {
            assert!(result.get("structuredContent").is_none(), "{result}");
            return Err(text.to_owned());
        }
        let text: Value = serde_json::from_str(text).expect("JSON text content");
        assert_eq!(text, result["structuredContent"]);
        Ok(text)
    }

    async fn tool(&self, access: &str, name: &str, args: Value) -> Value {
        self.try_tool(access, name, args)
            .await
            .unwrap_or_else(|answer| panic!("{name}: {answer}"))
    }

    async fn search(&self, access: &str, query: &str) -> Value {
        self.tool(access, "search_knowledge", json!({ "query": query }))
            .await
    }

    /// Asserts that a tool call is refused as `fault` and stores nothing.
    async fn denied(&self, access: &str, name: &str, args: Value, fault: &str) {
        let before = self.items().await;
        let answer = self
            .try_tool(access, name, args)
            .await
            .expect_err("a refusal");
        assert!(answer.starts_with(fault), "{name}: {answer}");
        assert_eq!(self.items().await, before, "{name} stored something");
    }

    /// The names `tools/list` offers.
    async fn offered(&self, access: &str) -> Vec<String> {
        let mut names: Vec<String> = self.result(access, "tools/list", json!({})).await["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .map(|tool| {
                assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
                tool["name"].as_str().expect("tool name").to_owned()
            })
            .collect();
        names.sort();
        names
    }

    async fn items(&self) -> i64 {
        self.count("SELECT count(*) FROM croffle.connect_items")
            .await
    }

    async fn count(&self, query: &'static str) -> i64 {
        sqlx::query_scalar(query)
            .fetch_one(&self.harness.pool)
            .await
            .expect("count rows")
    }

    /// Asserts that `access` no longer opens the server, and that the
    /// refusal points at the metadata to sign in again.
    async fn locked_out(&self, access: &str) {
        let response = self.rpc(access, "tools/list", json!({})).await;
        assert_eq!(response.status, 401, "{response:?}");
        let challenge = response.header("www-authenticate").expect("challenge");
        assert!(challenge.starts_with("Bearer"), "{challenge}");
        assert!(
            challenge.contains(&format!("resource_metadata=\"{ORIGIN}{METADATA}\"")),
            "{challenge}"
        );
    }

    /// Ends the test; none of `secrets`, nor the random parts of a token
    /// among them, may be stored.
    async fn finish(self, secrets: &[&str]) {
        let needles: Vec<&str> = secrets
            .iter()
            .flat_map(|secret| {
                let random = secret
                    .strip_prefix("croffle_at_")
                    .or_else(|| secret.strip_prefix("croffle_rt_"))
                    .unwrap_or(secret);
                let (first, rest) = random.split_at(random.len().min(64));
                [first, rest]
            })
            .filter(|needle| !needle.is_empty())
            .collect();
        fakes::assert_no_secret(&self.harness.pool, &[], &needles).await;
        self.harness.finish().await;
    }
}

/// A bot named `name` with its own chat, added by the device with `key`.
async fn bot(harness: &Harness, key: &str, name: &str) -> i64 {
    let bearer = format!("Authorization: Bearer {key}");
    let created = support::request_with_body(
        harness.addr(),
        "POST",
        "/api/bots",
        &[JSON, &bearer],
        &json!({ "name": name }).to_string(),
    )
    .await;
    let session = body(&created, 201)["session_id"].as_i64();
    sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
        .bind(session.expect("chat ID"))
        .fetch_one(&harness.pool)
        .await
        .expect("read the bot")
}

/// The consent request that an accepted authorization request opened.
fn opened(response: &RawResponse) -> String {
    assert_eq!(response.status, 303, "{response:?}");
    let location = response.header("location").expect("consent location");
    let request = location
        .strip_prefix("/#connect=")
        .expect("consent fragment");
    assert!(
        request.len() == 64 && request.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "{location}"
    );
    request.to_owned()
}

/// The JSON body of `response`, which must have the domain or HTTP `status`.
fn body(response: &RawResponse, status: u16) -> Value {
    assert_eq!(response.status, status, "{response:?}");
    // Paired calls carry a domain status, not HTTP response headers. Their
    // cache policy belongs to the actual WebSocket upgrade instead.
    let cache_control = if response.is_rpc() {
        assert_eq!(
            response.upgrade_header("sec-websocket-protocol"),
            Some("croffle.rpc.v1"),
            "{response:?}"
        );
        response.upgrade_header("cache-control")
    } else {
        response.header("cache-control")
    };
    assert_eq!(cache_control, Some("no-store"), "{response:?}");
    serde_json::from_str(&response.body).expect("JSON body")
}

fn tokens(client: &str, response: &RawResponse) -> Tokens {
    let answer = body(response, 200);
    assert!(
        answer["token_type"]
            .as_str()
            .is_some_and(|kind| kind.eq_ignore_ascii_case("bearer")),
        "{answer}"
    );
    assert!(answer["expires_in"].as_i64().is_some_and(|left| left > 0));
    let field = |name: &str| answer[name].as_str().expect("token").to_owned();
    Tokens {
        client: client.to_owned(),
        access: field("access_token"),
        refresh: field("refresh_token"),
    }
}

/// Asserts the OAuth error `code` of a token or registration request.
fn oauth_error(response: &RawResponse, code: &str) {
    assert_eq!(body(response, 400)["error"], code, "{response:?}");
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

fn param(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

/// The `field` of every entry of `list`, in its order.
fn column<'a>(list: &'a Value, field: &str) -> Vec<&'a Value> {
    list.as_array()
        .expect("a list")
        .iter()
        .map(|entry| &entry[field])
        .collect()
}

/// The IDs of the documents a search found, each of them once and with
/// nothing but its ID, title, and text. A search answers nothing else.
fn documents(found: &Value) -> BTreeSet<i64> {
    assert_eq!(found.as_object().expect("a result").len(), 1, "{found}");
    let list = found["documents"].as_array().expect("documents");
    let ids: BTreeSet<i64> = list
        .iter()
        .map(|document| {
            let fields = document.as_object().expect("a document");
            assert_eq!(fields.len(), 3, "{document}");
            assert!(fields["title"].is_string(), "{document}");
            assert!(fields["body"].is_string(), "{document}");
            fields["id"].as_i64().expect("document ID")
        })
        .collect();
    assert_eq!(ids.len(), list.len(), "{found}");
    ids
}

/// The IDs of `documents` as [`documents`] answers them.
fn ids(documents: &[&Value]) -> BTreeSet<i64> {
    documents
        .iter()
        .map(|id| id.as_i64().expect("document ID"))
        .collect()
}

/// The text of the document `id` that a search found.
fn text<'a>(found: &'a Value, id: &Value) -> &'a str {
    found["documents"]
        .as_array()
        .expect("documents")
        .iter()
        .find(|document| document["id"] == *id)
        .and_then(|document| document["body"].as_str())
        .unwrap_or_else(|| panic!("no document {id}: {found}"))
}

/// The only grant in a Connected apps view.
fn only_grant(view: &Value) -> i64 {
    let grants = view["grants"].as_array().expect("grants");
    assert_eq!(grants.len(), 1, "{view}");
    grants[0]["id"].as_i64().expect("grant ID")
}

/// Discovery names one resource and its server, an unauthenticated request
/// is challenged, only public clients with safe redirects and PKCE get as
/// far as consent, and no answer before consent names a bot.
#[tokio::test]
async fn discovery_and_authorization_name_no_bot() {
    let env = Env::start().await;
    let addr = env.harness.addr();
    let mut seen = String::new();
    for path in [METADATA, "/.well-known/oauth-protected-resource"] {
        let response = support::get(addr, path).await;
        let metadata = body(&response, 200);
        assert_eq!(metadata["resource"], RESOURCE);
        assert_eq!(metadata["authorization_servers"], json!([ORIGIN]));
        seen.push_str(&response.body);
    }
    let response = support::get(addr, "/.well-known/oauth-authorization-server").await;
    let metadata = body(&response, 200);
    assert_eq!(metadata["issuer"], ORIGIN);
    for (name, path) in [
        ("authorization_endpoint", "/oauth/authorize"),
        ("token_endpoint", "/oauth/token"),
        ("registration_endpoint", "/oauth/register"),
    ] {
        assert_eq!(metadata[name], format!("{ORIGIN}{path}"));
    }
    assert_eq!(
        metadata["code_challenge_methods_supported"],
        json!(["S256"])
    );
    seen.push_str(&response.body);
    // A device key is no access token.
    env.locked_out("unknown").await;
    env.locked_out(&env.key).await;

    for redirect in [
        "http://agent.example.com/callback",
        "https://agent.example.com/callback#fragment",
        "javascript:alert(1)",
    ] {
        let response = env.registration(redirect).await;
        assert_eq!(response.status, 400, "{redirect}: {response:?}");
    }
    let client = env.register().await;
    // A bad request ends here: it redirects nowhere.
    for changes in [
        ("client_id", "unknown"),
        ("redirect_uri", "https://attacker.example.com/callback"),
        ("code_challenge", ""),
        ("code_challenge_method", "plain"),
        ("response_type", "token"),
        ("resource", ""),
        ("resource", "http://localhost/mcp/other"),
        ("scope", "admin"),
    ] {
        let response = env.authorize(&client, &[changes]).await;
        assert_eq!(response.status, 400, "{changes:?}: {response:?}");
        assert_eq!(response.header("location"), None);
    }

    let request = env.request(&client, "").await;
    let inspect = json!({ "op": "inspect", "request": request });
    let unpaired = env
        .send("/api/connect/consent", &[JSON], &inspect.to_string())
        .await;
    assert_eq!(unpaired.status, 401, "{unpaired:?}");
    seen.push_str(&unpaired.body);
    assert!(!seen.contains("Alpha") && !seen.contains("Bravo"), "{seen}");
    env.finish(&[]).await;
}

/// The device picks the bot from the list only it sees; a request is
/// settled once, a code is exchanged once with its verifier, and nothing
/// the client sends afterwards moves the grant to another bot.
#[tokio::test]
async fn the_device_picks_the_bot_at_consent_only() {
    let env = Env::start().await;
    let client = env.register().await;
    let request = env.request(&client, "messages:write messages:read").await;
    let view = body(
        &env.consent(json!({ "op": "inspect", "request": request }))
            .await,
        200,
    );
    assert_eq!(view["client_name"], "Example Agent");
    assert_eq!(view["redirect_uri"], REDIRECT);
    assert_eq!(view["scopes"], json!(["messages:write", "messages:read"]));
    for (id, name) in [(env.alpha, "Alpha"), (env.bravo, "Bravo")] {
        assert!(
            view["bots"]
                .as_array()
                .expect("bots")
                .contains(&json!({ "id": id, "name": name })),
            "{view}"
        );
    }

    // No bot, an unknown bot, or more than was asked for is refused.
    let allow = |bot: Value, scopes: Value| json!({ "op": "allow", "request": request, "bot_id": bot, "scopes": scopes });
    for refused in [
        allow(Value::Null, json!(["messages:write"])),
        allow(json!(env.bravo + 1000), json!(["messages:write"])),
        allow(json!(env.bravo), json!(["knowledge:read"])),
    ] {
        let response = env.consent(refused.clone()).await;
        assert_eq!(response.status, 400, "{refused}: {response:?}");
    }
    let url = env
        .settled(allow(json!(env.bravo), json!(["messages:write"])))
        .await;
    let code = param(&url, "code").expect("authorization code");
    let again = env
        .consent(allow(json!(env.alpha), json!(["messages:write"])))
        .await;
    assert_eq!(again.status, 409, "{again:?}");

    let first = tokens(&client, &env.exchange(&client, &code, VERIFIER).await);
    let bravo = json!({ "name": "Bravo" });
    let profile = env.tool(&first.access, "get_profile", json!({})).await;
    assert_eq!(profile, bravo);
    assert_eq!(
        env.offered(&first.access).await,
        ["get_profile", "reply", "send_message"]
    );
    // Neither the endpoint nor a tool takes a bot from the client.
    let named = json!({ "bot_id": env.alpha });
    env.denied(&first.access, "get_profile", named, "invalid")
        .await;
    let path = format!("/mcp/bots/{}", env.alpha);
    let named = support::request(env.harness.addr(), "POST", &path, &[]).await;
    assert_eq!(named.status, 404, "{named:?}");
    let refreshed = tokens(&client, &env.refresh(&client, &first.refresh).await);
    let profile = env.tool(&refreshed.access, "get_profile", json!({})).await;
    assert_eq!(profile, bravo);

    // A denial reaches the client as one, without a code.
    let request = env.request(&client, "").await;
    let url = env
        .settled(json!({ "op": "deny", "request": request }))
        .await;
    assert_eq!(param(&url, "error").as_deref(), Some("access_denied"));
    assert_eq!(param(&url, "code"), None);

    // A code needs its own verifier and client, and works once.
    let code = env.code(&client, env.alpha, &[]).await;
    oauth_error(
        &env.exchange(&client, &code, OTHER_VERIFIER).await,
        "invalid_grant",
    );
    let other = env.register().await;
    let code = env.code(&client, env.alpha, &[]).await;
    oauth_error(
        &env.exchange(&other, &code, VERIFIER).await,
        "invalid_grant",
    );
    let code = env.code(&client, env.alpha, &[]).await;
    let last = tokens(&client, &env.exchange(&client, &code, VERIFIER).await);
    assert_eq!(env.offered(&last.access).await, ["get_profile"]);
    oauth_error(
        &env.exchange(&client, &code, VERIFIER).await,
        "invalid_grant",
    );
    env.locked_out(&last.access).await;
    env.finish(&[
        &code,
        &first.access,
        &first.refresh,
        &refreshed.access,
        &refreshed.refresh,
        &last.access,
        &last.refresh,
    ])
    .await;
}

/// A native app may sign in on another port of the loopback IP address it
/// registered. Nothing else of a redirect URI may change, and the code is
/// bound to the exact URI of its request, not to the registered one.
#[tokio::test]
async fn only_the_port_of_a_loopback_address_may_change() {
    const MOVED: &str = "http://127.0.0.1:50123/callback";
    let env = Env::start().await;
    let client = env.register().await;
    let request = opened(&env.authorize(&client, &[("redirect_uri", MOVED)]).await);
    let inspect = json!({ "op": "inspect", "request": request });
    let view = body(&env.consent(inspect).await, 200);
    assert_eq!(view["redirect_uri"], MOVED);
    let allow = json!({ "op": "allow", "request": request, "bot_id": env.alpha, "scopes": [] });
    let answer = body(&env.consent(allow).await, 200);
    let url = Url::parse(answer["redirect_uri"].as_str().expect("redirect")).expect("URL");
    assert_eq!(&url[..url::Position::AfterPath], MOVED);
    let code = param(&url, "code").expect("authorization code");

    let exchange = async |redirect: &str| {
        env.token(&[
            ("grant_type", "authorization_code"),
            ("client_id", &client),
            ("code", &code),
            ("redirect_uri", redirect),
            ("code_verifier", VERIFIER),
            ("resource", RESOURCE),
        ])
        .await
    };
    for other in [REDIRECT, "http://127.0.0.1:50124/callback"] {
        oauth_error(&exchange(other).await, "invalid_grant");
    }
    let granted = tokens(&client, &exchange(MOVED).await);
    assert_eq!(env.offered(&granted.access).await, ["get_profile"]);

    // What a client registered, where it may return, and where it may not.
    let cases: [(&str, &[&str], &[&str]); 5] = [
        (
            REDIRECT,
            &["http://127.0.0.1/callback"],
            &[
                "https://127.0.0.1:50123/callback",
                "HTTP://127.0.0.1:50123/callback",
                "http://localhost:50123/callback",
                "http://127.0.0.2:50123/callback",
                "http://127.1:50123/callback",
                "http://[::1]:50123/callback",
                "http://192.0.2.1:50123/callback",
                "http://user@127.0.0.1:50123/callback",
                "http://127.0.0.1:/callback",
                "http://127.0.0.1:50123/callback/",
                "http://127.0.0.1:50123/Callback",
                "http://127.0.0.1:50123/x/../callback",
                "http://127.0.0.1:50123/callback?tenant=1",
                "http://127.0.0.1:50123/callback#",
            ],
        ),
        (
            "http://[::1]/callback?tenant=1",
            &["http://[::1]:50123/callback?tenant=1"],
            &[
                "http://[0:0:0:0:0:0:0:1]:50123/callback?tenant=1",
                "http://[::1]:50123/callback?tenant=2",
                "http://[::1]:50123/callback",
            ],
        ),
        (
            "http://localhost:43117/callback",
            &["http://localhost:43117/callback"],
            &[
                "http://localhost:50123/callback",
                "http://127.0.0.1:43117/callback",
            ],
        ),
        (
            "https://127.0.0.1:43117/callback",
            &["https://127.0.0.1:43117/callback"],
            &["https://127.0.0.1:50123/callback"],
        ),
        (
            "https://agent.example.com/callback",
            &["https://agent.example.com/callback"],
            &["https://agent.example.com:8443/callback"],
        ),
    ];
    for (registered, accepted, refused) in cases {
        let client = body(&env.registration(registered).await, 201);
        let client = client["client_id"].as_str().expect("client ID");
        for redirect in accepted {
            opened(&env.authorize(client, &[("redirect_uri", redirect)]).await);
        }
        for redirect in refused {
            let response = env.authorize(client, &[("redirect_uri", redirect)]).await;
            assert_eq!(response.status, 400, "{redirect}: {response:?}");
            assert_eq!(response.header("location"), None);
        }
    }
    env.finish(&[&code, &granted.access, &granted.refresh])
        .await;
}

/// Grants of two bots at the one URL, and two grants of one bot, never
/// see or answer each other's items, each learns the current name of its
/// own bot only, and the owner cannot act on one through another bot.
#[tokio::test]
async fn grants_at_one_url_are_isolated() {
    let env = Env::start().await;
    let alpha = env.connect(env.alpha, &SCOPES).await;
    let bravo = env.connect(env.bravo, &SCOPES).await;
    let view = env.manage(env.alpha, "get", json!({})).await;
    assert_eq!(view["url"], RESOURCE);
    let alpha_grant = only_grant(&view);
    let view = env.manage(env.bravo, "get", json!({})).await;
    assert_eq!(view["url"], RESOURCE);
    let bravo_grant = only_grant(&view);

    for name in ["Alpha", "Front desk"] {
        sqlx::query("UPDATE croffle.bots SET name = $2 WHERE id = $1")
            .bind(env.alpha)
            .bind(name)
            .execute(&env.harness.pool)
            .await
            .expect("name the bot");
        for (access, name) in [(&alpha.access, name), (&bravo.access, "Bravo")] {
            assert_eq!(
                env.tool(access, "get_profile", json!({})).await,
                json!({ "name": name })
            );
        }
    }

    let sent = env
        .tool(&alpha.access, "send_message", json!({ "text": "hello" }))
        .await;
    let sent = sent["id"].clone();
    let view = env.manage(env.alpha, "get", json!({})).await;
    assert_eq!(view["items"][0]["id"], sent);
    assert_eq!(view["items"][0]["grant_id"], alpha_grant);
    assert_eq!(view["items"][0]["kind"], "message");
    assert_eq!(
        env.manage(env.bravo, "get", json!({})).await["items"],
        json!([])
    );
    env.refused(env.bravo, "reply", json!({ "id": sent, "text": "hi" }))
        .await;
    env.refused(
        env.bravo,
        "send",
        json!({ "grant_id": alpha_grant, "text": "hi" }),
    )
    .await;
    env.refused(env.bravo, "disconnect", json!({ "id": alpha_grant }))
        .await;

    env.manage(env.alpha, "reply", json!({ "id": sent, "text": "first" }))
        .await;
    env.manage(
        env.alpha,
        "send",
        json!({ "grant_id": alpha_grant, "text": "second" }),
    )
    .await;
    env.manage(
        env.bravo,
        "send",
        json!({ "grant_id": bravo_grant, "text": "for bravo" }),
    )
    .await;
    let inbox = env.tool(&alpha.access, "get_inbox", json!({})).await;
    assert_eq!(column(&inbox["items"], "text"), ["first", "second"]);
    let ids = column(&inbox["items"], "id");
    let later = env
        .tool(&alpha.access, "get_inbox", json!({ "after": ids[0] }))
        .await;
    assert_eq!(column(&later["items"], "text"), ["second"]);
    let other = env.tool(&bravo.access, "get_inbox", json!({})).await;
    assert_eq!(column(&other["items"], "text"), ["for bravo"]);

    // A reply answers only a message to the same grant.
    let reply = |id: &Value| json!({ "id": id, "text": "thanks" });
    env.denied(&bravo.access, "reply", reply(ids[0]), "invalid")
        .await;
    let same_bot = env.connect(env.alpha, &SCOPES).await;
    env.denied(&same_bot.access, "reply", reply(ids[0]), "invalid")
        .await;
    let own = env.tool(&same_bot.access, "get_inbox", json!({})).await;
    assert_eq!(own["items"], json!([]));
    env.tool(&alpha.access, "reply", reply(ids[0])).await;
    env.denied(&alpha.access, "reply", reply(&sent), "invalid")
        .await;

    // Nothing external entered the chats.
    assert_eq!(
        env.count("SELECT count(*) FROM croffle.events WHERE text IN ('hello', 'thanks')")
            .await,
        0
    );
    env.finish(&[&alpha.access, &bravo.access]).await;
}

/// A search reads the MEMORY and documents of the grant's own bot as they
/// are at that moment, without copying them; earlier versions and archived
/// documents are gone.
#[tokio::test]
async fn searches_read_the_live_knowledge_of_one_bot() {
    const HIDDEN: &str = "metadata-sentinel";
    let env = Env::start().await;
    let alpha = env.connect(env.alpha, &["knowledge:read"]).await;
    let bravo = env.connect(env.bravo, &["knowledge:read"]).await;
    let nothing = json!({ "documents": [] });
    assert_eq!(env.search(&alpha.access, "deployment").await, nothing);

    // All of it was written after the app connected.
    let memory = env
        .remember(env.alpha, "Deployment runs from the harbor branch.")
        .await;
    let plan = json!({
        "title": "Release plan",
        "content": "Deployment waits for the staging check.",
        "tags": ["zeppelin"],
        "status": "proposed",
        "metadata": { "kind": "project", "source": HIDDEN },
    });
    let plan = env.document(env.alpha, "create", plan).await;
    let topic = env
        .learned(
            env.alpha,
            "topic",
            "active",
            "Deployment happens on Fridays.",
        )
        .await;
    let other_memory = env
        .remember(env.bravo, "Deployment is a Bravo secret.")
        .await;
    let other = env
        .write(env.bravo, "Bravo plan", "Deployment by hand.")
        .await;
    let stored = env.count("SELECT count(*) FROM croffle.documents").await;

    let found = env.search(&alpha.access, "deployment").await;
    assert_eq!(documents(&found), ids(&[&memory, &plan["id"], &topic]));
    assert!(text(&found, &memory).contains("the harbor branch"));
    assert!(text(&found, &plan["id"]).contains("the staging check"));
    assert!(text(&found, &topic).contains("on Fridays"));
    assert!(!found.to_string().contains(HIDDEN), "{found}");
    assert_eq!(env.search(&alpha.access, HIDDEN).await, nothing);
    // A tag helps to find a document but is not shown.
    let found = env.search(&alpha.access, "zeppelin").await;
    assert_eq!(documents(&found), ids(&[&plan["id"]]));
    assert!(!found.to_string().contains("zeppelin"), "{found}");
    let found = env.search(&bravo.access, "deployment").await;
    assert_eq!(documents(&found), ids(&[&other_memory, &other["id"]]));
    assert_eq!(env.search(&alpha.access, "Bravo").await, nothing);
    assert_eq!(
        env.count("SELECT count(*) FROM croffle.documents").await,
        stored,
        "reading copies nothing"
    );

    // The same connection sees every later change, and only the result.
    env.remember(env.alpha, "Deployment runs from the island branch.")
        .await;
    let changes = json!({ "content": "Deployment needs two approvals." });
    env.rewrite(env.alpha, &plan, changes).await;
    let added = env
        .write(env.alpha, "배포 절차", "서울 서버부터 배포합니다.")
        .await;
    let found = env.search(&alpha.access, "deployment").await;
    assert!(text(&found, &memory).contains("the island branch"));
    assert!(text(&found, &plan["id"]).contains("two approvals"));
    let found = env.search(&alpha.access, "배포").await;
    assert_eq!(documents(&found), ids(&[&added["id"]]));
    for replaced in ["harbor", "staging"] {
        assert_eq!(env.search(&alpha.access, replaced).await, nothing);
    }
    let archived = json!({ "status": "archived" });
    env.rewrite(env.alpha, &plan, archived).await;
    assert_eq!(env.search(&alpha.access, "approvals").await, nothing);
    env.finish(&[&alpha.access, &bravo.access]).await;
}

/// No search reaches SOUL, USER, tasks, skills, archived or superseded
/// documents, the engine's private archive, chats, notes of a chat, or a
/// document with a credential in it, and a long document is quoted only
/// around what was searched for.
#[tokio::test]
async fn searches_leave_other_context_out() {
    let env = Env::start().await;
    for (title, status, metadata) in [
        (
            "Task",
            "active",
            json!({ "kind": "task", "state": "pending", "priority": "normal" }),
        ),
        ("Skill", "active", json!({ "kind": "skill" })),
        ("Old plan", "archived", json!({})),
        ("Replaced plan", "superseded", json!({})),
    ] {
        let fields = json!({
            "title": title, "summary": "Hidden.", "content": PRIVATE,
            "status": status, "metadata": metadata,
        });
        env.document(env.alpha, "create", fields).await;
    }
    for (kind, status) in [
        ("archive", "archived"),
        // Still private when somebody changed its status.
        ("archive", "active"),
        ("skill", "active"),
    ] {
        env.learned(env.alpha, kind, status, PRIVATE).await;
    }
    let credential = format!("ghp_{}", "a1B2c3D4e5F6".repeat(3));
    let keyed = format!("The {PRIVATE} key is {credential}");
    env.learned(env.alpha, "topic", "active", &keyed).await;
    let session: i64 = sqlx::query_scalar(
        "UPDATE croffle.sessions SET notes = $2, notes_version = 1 \
         WHERE bot_id = $1 RETURNING id",
    )
    .bind(env.alpha)
    .bind(PRIVATE)
    .fetch_one(&env.harness.pool)
    .await
    .expect("keep notes in the chat");
    let said = v1::Event {
        kind: "user".to_owned(),
        bot_id: env.alpha,
        session_id: session,
        text: PRIVATE.to_owned(),
        ..v1::Event::default()
    };
    Events::new(env.harness.pool.clone())
        .append(env.device, said)
        .await
        .expect("say something in the chat");

    let reader = env.connect(env.alpha, &["knowledge:read"]).await;
    let nothing = json!({ "documents": [] });
    assert_eq!(env.search(&reader.access, PRIVATE).await, nothing);
    // The one ordinary document with one of these words is found alone.
    let filler = "lorem ipsum ".repeat(2500);
    let long = format!("{filler}The sentinel host is Juniper. {filler}");
    let guide = env.write(env.alpha, "Guide", &long).await;
    let found = env.search(&reader.access, PRIVATE).await;
    assert_eq!(documents(&found), ids(&[&guide["id"]]));
    let excerpt = text(&found, &guide["id"]);
    assert!(excerpt.contains("The sentinel host is Juniper."));
    assert!(excerpt.len() <= 4096, "{}", excerpt.len());
    env.finish(&[&reader.access]).await;
}

/// Refreshing rotates both tokens; replaying a spent refresh token, a
/// disconnect, a revoked device, and an expiry each end the access.
#[tokio::test]
async fn rotated_and_revoked_credentials_stop_working() {
    let env = Env::start().await;
    let scopes = ["messages:read"];
    let first = env.connect(env.alpha, &scopes).await;
    let bystander = env.connect(env.bravo, &scopes).await;
    let stranger = env.refresh(&bystander.client, &first.refresh).await;
    oauth_error(&stranger, "invalid_grant");
    let first = env.connect(env.alpha, &scopes).await;
    let second = tokens(
        &first.client,
        &env.refresh(&first.client, &first.refresh).await,
    );
    assert_ne!(second.access, first.access);
    assert_ne!(second.refresh, first.refresh);
    env.tool(&second.access, "get_inbox", json!({})).await;
    env.locked_out(&first.access).await;
    oauth_error(
        &env.refresh(&first.client, &first.refresh).await,
        "invalid_grant",
    );
    env.locked_out(&second.access).await;
    oauth_error(
        &env.refresh(&second.client, &second.refresh).await,
        "invalid_grant",
    );
    env.tool(&bystander.access, "get_inbox", json!({})).await;

    let view = env.manage(env.bravo, "get", json!({})).await;
    let grant = only_grant(&view);
    let view = env
        .manage(env.bravo, "disconnect", json!({ "id": grant }))
        .await;
    assert_eq!(view["grants"], json!([]));
    env.locked_out(&bystander.access).await;
    oauth_error(
        &env.refresh(&bystander.client, &bystander.refresh).await,
        "invalid_grant",
    );

    // A lapsed access token is replaced by refreshing, until the grant
    // itself lapses.
    let lapsed = env.connect(env.bravo, &scopes).await;
    sqlx::query("UPDATE croffle.connect_grants SET access_expires_at = now()")
        .execute(&env.harness.pool)
        .await
        .expect("expire the access tokens");
    env.locked_out(&lapsed.access).await;
    let expired = tokens(
        &lapsed.client,
        &env.refresh(&lapsed.client, &lapsed.refresh).await,
    );
    env.tool(&expired.access, "get_inbox", json!({})).await;
    sqlx::query("UPDATE croffle.connect_grants SET expires_at = now() - interval '1 second'")
        .execute(&env.harness.pool)
        .await
        .expect("expire the grants");
    env.locked_out(&expired.access).await;
    oauth_error(
        &env.refresh(&expired.client, &expired.refresh).await,
        "invalid_grant",
    );

    // The grant ends with the device that allowed it.
    let last = env.connect(env.alpha, &scopes).await;
    let client = env.register().await;
    let code = env.code(&client, env.alpha, &scopes).await;
    let (_, other_key) = pair(&env.harness, Kind::Device).await;
    let bearer = format!("Authorization: Bearer {other_key}");
    let revoked = env
        .send(
            &format!("/api/devices/{}/revoke", env.device),
            &[JSON, &bearer],
            "{}",
        )
        .await;
    assert!((200..300).contains(&revoked.status), "{revoked:?}");
    env.locked_out(&last.access).await;
    oauth_error(
        &env.refresh(&last.client, &last.refresh).await,
        "invalid_grant",
    );
    oauth_error(
        &env.exchange(&client, &code, VERIFIER).await,
        "invalid_grant",
    );
    env.finish(&[
        &first.refresh,
        &second.access,
        &second.refresh,
        &last.access,
        &last.refresh,
    ])
    .await;
}

/// The protocol handshake, the tools each scope adds, the refusal of the
/// rest, a narrowed grant, and tasks through the owner's hands.
#[tokio::test]
async fn tools_need_their_scope_and_wait_for_the_owner() {
    let env = Env::start().await;
    let full = env.connect(env.alpha, &SCOPES).await;
    let grant = only_grant(&env.manage(env.alpha, "get", json!({})).await);
    let hello = json!({
        "protocolVersion": "2025-11-25",
        "capabilities": {},
        "clientInfo": { "name": "example-agent", "version": "0.0.0" },
    });
    let started = env.result(&full.access, "initialize", hello).await;
    assert_eq!(started["protocolVersion"], "2025-11-25");
    assert!(started["capabilities"]["tools"].is_object(), "{started}");
    assert_eq!(env.result(&full.access, "ping", json!({})).await, json!({}));
    let bearer = format!("Authorization: Bearer {}", full.access);
    let ready = env
        .send(
            "/mcp",
            &[JSON, "Accept: application/json, text/event-stream", &bearer],
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        )
        .await;
    assert_eq!((ready.status, ready.body.as_str()), (202, ""));
    let foreign = env
        .send(
            "/mcp",
            &[
                JSON,
                "Accept: application/json, text/event-stream",
                "Origin: https://attacker.example.com",
                &bearer,
            ],
            r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
        )
        .await;
    assert_eq!(foreign.status, 403, "{foreign:?}");
    assert_eq!(
        env.offered(&full.access).await,
        [
            "ask",
            "get_inbox",
            "get_profile",
            "get_task_status",
            "reply",
            "request_task",
            "search_knowledge",
            "send_message",
            "submit_information",
        ]
    );

    let text = json!({ "text": "Please look." });
    let calls = [
        ("send_message", text.clone()),
        ("ask", text.clone()),
        ("get_inbox", json!({})),
        ("reply", json!({ "id": 1, "text": "x" })),
        ("submit_information", text.clone()),
        ("search_knowledge", json!({ "query": "x" })),
        ("request_task", text.clone()),
        ("get_task_status", json!({ "id": 1 })),
    ];
    let bare = env.connect(env.bravo, &[]).await;
    assert_eq!(env.offered(&bare.access).await, ["get_profile"]);
    assert_eq!(
        env.tool(&bare.access, "get_profile", json!({})).await,
        json!({ "name": "Bravo" })
    );
    for (name, args) in &calls {
        env.denied(&bare.access, name, args.clone(), "forbidden")
            .await;
    }
    for private in ["bash", "history", "documents", "croffle", "get_user"] {
        env.denied(&full.access, private, json!({}), "invalid")
            .await;
    }
    let credential = format!("ghp_{}", "a1B2c3D4e5F6".repeat(3));
    for refused in [String::new(), "x".repeat(8193), credential.clone()] {
        let refused = json!({ "text": refused });
        env.denied(&full.access, "send_message", refused, "invalid")
            .await;
    }
    // Without an AI account there is no answer, and the grant is not blamed.
    env.denied(&full.access, "ask", text.clone(), "unavailable")
        .await;

    // A task runs nothing: the owner answers or declines it.
    let mut tasks = Vec::new();
    for _ in 0..2 {
        let task = env.tool(&full.access, "request_task", text.clone()).await;
        let id = task["id"].clone();
        assert_eq!(
            env.tool(&full.access, "get_task_status", json!({ "id": id }))
                .await,
            json!({ "id": id, "status": "pending", "result": null })
        );
        tasks.push(id);
    }
    env.manage(
        env.alpha,
        "reply",
        json!({ "id": tasks[0], "text": "All good." }),
    )
    .await;
    env.manage(env.alpha, "dismiss", json!({ "id": tasks[1] }))
        .await;
    for (id, status, result) in [
        (&tasks[0], "done", json!("All good.")),
        (&tasks[1], "declined", Value::Null),
    ] {
        assert_eq!(
            env.tool(&full.access, "get_task_status", json!({ "id": id }))
                .await,
            json!({ "id": id, "status": status, "result": result })
        );
    }
    let neighbor = env.connect(env.alpha, &["tasks:read"]).await;
    env.denied(
        &neighbor.access,
        "get_task_status",
        json!({ "id": tasks[0] }),
        "invalid",
    )
    .await;
    assert_eq!(env.fakes.records(), "", "no AI ran");

    // Narrowing applies to the token in use, and without `tasks:read` a
    // task result is neither shown in the inbox nor answerable; consent
    // stays the ceiling.
    let note = json!({ "grant_id": grant, "text": "Owner note." });
    env.manage(env.alpha, "send", note).await;
    let inbox = env.tool(&full.access, "get_inbox", json!({})).await;
    assert_eq!(
        column(&inbox["items"], "text"),
        ["All good.", "Owner note."]
    );
    let result = json!({ "id": inbox["items"][0]["id"], "text": "Thanks." });
    let narrowed = json!({ "id": grant, "scopes": ["messages:write", "messages:read"] });
    env.manage(env.alpha, "permissions", narrowed).await;
    assert_eq!(
        env.offered(&full.access).await,
        ["get_inbox", "get_profile", "reply", "send_message"]
    );
    let inbox = env.tool(&full.access, "get_inbox", json!({})).await;
    assert_eq!(column(&inbox["items"], "text"), ["Owner note."]);
    env.denied(&full.access, "reply", result, "invalid").await;
    env.denied(&full.access, "request_task", text, "forbidden")
        .await;
    // Without any permission left, the name of the bot is all there is.
    let nothing = json!({ "id": grant, "scopes": [] });
    env.manage(env.alpha, "permissions", nothing).await;
    assert_eq!(env.offered(&full.access).await, ["get_profile"]);
    assert_eq!(
        env.tool(&full.access, "get_profile", json!({})).await,
        json!({ "name": "Alpha" })
    );
    env.denied(&full.access, "get_inbox", json!({}), "forbidden")
        .await;
    let bare_grant = only_grant(&env.manage(env.bravo, "get", json!({})).await);
    env.refused(
        env.bravo,
        "permissions",
        json!({ "id": bare_grant, "scopes": ["messages:read"] }),
    )
    .await;
    env.finish(&[&full.access, &bare.access, &credential]).await;
}

/// Information an app submits waits for the owner, who can answer and
/// dismiss it. No search finds it, and the operations that once described
/// the bot to apps or shared notes with them are refused like unknown ones
/// and change nothing.
#[tokio::test]
async fn submitted_information_is_never_shared() {
    let env = Env::start().await;
    let scopes = ["information:write", "messages:read", "knowledge:read"];
    let app = env.connect(env.alpha, &scopes).await;
    let submit = async |text: &str| {
        let fact = json!({ "text": text });
        env.tool(&app.access, "submit_information", fact).await["id"].clone()
    };
    let answered = submit("Closed in August.").await;
    let dismissed = submit("Open in September.").await;
    let assert_item = |view: &Value, id: &Value, text: &str, status: &str| {
        let item = view["items"]
            .as_array()
            .expect("items")
            .iter()
            .find(|item| item["id"] == *id)
            .unwrap_or_else(|| panic!("no item {id}: {view}"));
        assert_eq!(item["kind"], "information", "{item}");
        assert_eq!(item["text"], text, "{item}");
        assert_eq!(item["status"], status, "{item}");
    };
    let stored = env.count("SELECT count(*) FROM croffle.documents").await;

    let unknown = json!({ "op": "unknown", "bot_id": env.alpha });
    let unknown = env.post("/api/connect", &unknown).await;
    assert_eq!(unknown.status, 400, "{unknown:?}");
    for mut old in [
        json!({ "op": "profile", "name": "Desk", "description": "", "capabilities": [] }),
        json!({ "op": "share", "title": "Hours", "body": "Closed in August." }),
        json!({ "op": "unshare", "id": 1 }),
        json!({ "op": "publish", "id": answered, "title": "Summer" }),
    ] {
        old["bot_id"] = json!(env.alpha);
        let response = env.post("/api/connect", &old).await;
        assert_eq!(response.status, 400, "{old}: {response:?}");
        assert_eq!(response.body, unknown.body, "{old}");
    }
    assert_eq!(
        env.tool(&app.access, "get_profile", json!({})).await,
        json!({ "name": "Alpha" })
    );
    let view = env.manage(env.alpha, "get", json!({})).await;
    assert_item(&view, &answered, "Closed in August.", "pending");
    assert_item(&view, &dismissed, "Open in September.", "pending");

    // An answer does not settle information; dismissing it does, once.
    let reply = json!({ "id": answered, "text": "Noted." });
    let view = env.manage(env.alpha, "reply", reply).await;
    assert_item(&view, &answered, "Closed in August.", "pending");
    let inbox = env.tool(&app.access, "get_inbox", json!({})).await;
    assert_eq!(column(&inbox["items"], "text"), ["Noted."]);
    assert_eq!(column(&inbox["items"], "reply_to"), [&answered]);
    let dismiss = json!({ "id": dismissed });
    let view = env.manage(env.alpha, "dismiss", dismiss).await;
    assert_item(&view, &answered, "Closed in August.", "pending");
    assert_item(&view, &dismissed, "Open in September.", "declined");
    let again = json!({ "op": "dismiss", "bot_id": env.alpha, "id": dismissed });
    let again = env.post("/api/connect", &again).await;
    assert_eq!(again.status, 409, "{again:?}");

    let nothing = json!({ "documents": [] });
    for word in ["August", "September", "Noted"] {
        assert_eq!(env.search(&app.access, word).await, nothing);
    }
    assert_eq!(
        env.count("SELECT count(*) FROM croffle.documents").await,
        stored,
        "nothing became a document"
    );
    env.finish(&[&app.access, &app.refresh]).await;
}

/// Taking `knowledge:read` away ends the searches of the token in use at
/// once, and only an explicit yes brings it back: a page still showing the
/// earlier permissions cannot restore it by accident.
#[tokio::test]
async fn knowledge_is_turned_on_again_only_on_purpose() {
    let env = Env::start().await;
    let memory = env.remember(env.alpha, "Daniel ships from Busan.").await;
    let scopes = ["messages:read", "knowledge:read"];
    let reader = env.connect(env.alpha, &scopes).await;
    let grant = only_grant(&env.manage(env.alpha, "get", json!({})).await);
    let permit = async |scopes: &[&str]| {
        let scopes = json!({ "id": grant, "scopes": scopes });
        env.manage(env.alpha, "permissions", scopes).await;
    };
    let held = async || {
        let view = env.manage(env.alpha, "get", json!({})).await;
        view["grants"][0]["scopes"].clone()
    };
    let found = env.search(&reader.access, "ships").await;
    assert_eq!(documents(&found), ids(&[&memory]));

    permit(&["messages:read"]).await;
    let query = json!({ "query": "ships" });
    env.denied(
        &reader.access,
        "search_knowledge",
        query.clone(),
        "forbidden",
    )
    .await;
    // Nothing else of a refused request is applied either.
    for stale in [
        json!({ "id": grant, "scopes": scopes }),
        json!({ "id": grant, "scopes": scopes, "enable_knowledge": false }),
        json!({ "id": grant, "scopes": ["knowledge:read"] }),
    ] {
        env.refused(env.alpha, "permissions", stale).await;
        assert_eq!(held().await, json!(["messages:read"]));
    }

    // Allowed again on purpose, it reads what the bot knows by now. While
    // it is on, other changes need no confirmation to keep it.
    env.remember(env.alpha, "Daniel ships from Jeju.").await;
    let enable = json!({ "id": grant, "scopes": scopes, "enable_knowledge": true });
    env.manage(env.alpha, "permissions", enable).await;
    permit(&["knowledge:read"]).await;
    assert_eq!(held().await, json!(["knowledge:read"]));
    permit(&scopes).await;
    assert_eq!(held().await, json!(scopes));
    let found = env.search(&reader.access, "ships").await;
    assert_eq!(text(&found, &memory), "Daniel ships from Jeju.");

    // Consent is the ceiling: what was never allowed cannot be turned on.
    let other = env.connect(env.bravo, &["messages:read"]).await;
    let grant = only_grant(&env.manage(env.bravo, "get", json!({})).await);
    let more = json!({ "id": grant, "scopes": scopes, "enable_knowledge": true });
    env.refused(env.bravo, "permissions", more).await;
    env.denied(&other.access, "search_knowledge", query, "forbidden")
        .await;
    env.finish(&[&reader.access, &other.access]).await;
}
