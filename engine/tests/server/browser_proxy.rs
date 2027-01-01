//! The proxy of each bot's browser, set over `POST /api/bots/profile`: every
//! call carries that of its bot and no other, and the password is seen by
//! nobody but the browser. Sealing one needs the engine's keys, which are set
//! up once per process from its AI home, so those tests run themselves again as
//! a child process with a home of its own ([`isolated`]).

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;

use croffle_engine::db::PgPool;
use croffle_engine::nodes::browser::Secrets;
use croffle_engine::{ai, secrets};
use tokio::sync::oneshot;

use super::*;
use crate::support::{engine, mcp::bot, request_with_body};

/// Set only for the child process.
const CHILD: &str = "CROFFLE_TEST_BROWSER_PROXY";
const CHILD_WAIT: Duration = Duration::from_secs(120);
/// Any chat; the browser is asked for its pins first for one.
const CHAT: i64 = 7;
const HTTP: &str = "http://proxy.example.com:80";
const SOCKS: &str = "socks5://other.example.com:1080";
/// Obviously fake.
const PASSWORD: &str = "not-a-real-proxy-password";
const NEXT_PASSWORD: &str = "another-fake-proxy-password";

impl Setup {
    async fn profile(&self, body: &Value) -> RawResponse {
        let auth = format!("Authorization: Bearer {}", self.device.key);
        let headers = ["Content-Type: application/json", &auth];
        let addr = self.harness.addr();
        let response = request_with_body(
            addr,
            "POST",
            "/api/bots/profile",
            &headers,
            &body.to_string(),
        )
        .await;
        assert_secret_free(&response.body);
        response
    }

    /// Saves `save`, which the same answer as to `proxy` follows.
    async fn save(&self, bot: i64, save: &Value) -> Value {
        let mut body = save.clone();
        body["op"] = json!("save_proxy");
        body["bot_id"] = json!(bot);
        let saved = self.profile(&body).await;
        assert_eq!(saved.status, 200, "{saved:?}");
        let read = self.profile(&json!({ "op": "proxy", "bot_id": bot })).await;
        assert_eq!((read.status, &read.body), (200, &saved.body));
        serde_json::from_str(&saved.body).expect("JSON")
    }

    async fn refuses(&self, bot: i64, save: &Value) {
        let mut body = save.clone();
        body["op"] = json!("save_proxy");
        body["bot_id"] = json!(bot);
        let response = self.profile(&body).await;
        response.assert_json(400, r#"{"error":"invalid"}"#);
    }

    /// Starts an action of a turn in [`CHAT`].
    fn turn(&self, target: Target, bot: i64) -> JoinHandle<Result<ToolOutput, Fault>> {
        let (hub, pool) = (self.hub.clone(), self.harness.pool.clone());
        let device = self.device.id;
        tokio::spawn(async move {
            let access = hub.check_chat_browser(&pool, target, bot, CHAT).await?;
            let look = json!({ "type": "snapshot" });
            let side = hub.browser_side(&pool, access, look).await?;
            hub.browser(&pool, device, side, None, ready(())).await
        })
    }
}

/// The sealed passwords in the AI home, by file name.
fn sealed() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var_os(ai::HOME).expect("private AI home"));
    let Ok(files) = fs::read_dir(home.join("browser-proxies")) else {
        return Vec::new();
    };
    files.map(|file| file.expect("entry").path()).collect()
}

fn assert_secret_free(text: &str) {
    for secret in [PASSWORD, NEXT_PASSWORD] {
        assert!(!text.contains(secret), "a password leaked");
    }
}

/// Neither the rows of the bots and events nor the sealed files show one.
async fn assert_stored_secret_free(pool: &PgPool) {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT to_jsonb(b)::text FROM croffle.bot_records b \
         UNION ALL SELECT to_jsonb(e)::text FROM croffle.event_records e",
    )
    .fetch_all(pool)
    .await
    .expect("read the rows");
    rows.iter().for_each(|row| assert_secret_free(row));
    for file in sealed() {
        let bytes = fs::read(file).expect("sealed file");
        assert_secret_free(&String::from_utf8_lossy(&bytes));
    }
}

/// Fills and submits nothing but a made-up form for `bot`.
async fn submit(setup: &Setup, service: &BrowserService, bot: i64, proxy: &Value) {
    let (hub, pool) = (&setup.hub, &setup.harness.pool);
    let binding = "a".repeat(32);
    let inputs = [("login".to_owned(), "example".to_owned())];
    let access = hub.check_browser(pool, Target::Default, bot).await;
    let epoch = access.expect("browser").epoch;
    let permit = hub.protect_browser(pool, bot, CHAT, epoch).await;
    let secrets = Secrets {
        origin: "https://example.com",
        binding: &binding,
        inputs: &inputs,
        submit: false,
    };
    let submitted = hub
        .dispatch_secrets(
            permit.expect("its turn"),
            setup.device.id,
            secrets,
            oneshot::channel().0,
        )
        .expect("dispatched");
    let mut arguments = json!({
        "bot_id": bot, "origin": "https://example.com", "binding": binding, "inputs": inputs,
    });
    if !proxy.is_null() {
        arguments["proxy"] = proxy.clone();
    }
    service.submission(&arguments, None).await;
    assert_eq!(submitted.await, Ok(false));
}

/// Looks, takes control, acts and looks at another tab.
async fn view_all(setup: &Setup, service: &BrowserService, bot: i64, proxy: &Value) {
    let mut viewer = setup.open(Target::Default, bot, &setup.device.key).await;
    assert_eq!(viewer.0.bytes().await, READY);
    let next = async |kind: &str| {
        let call = service.proxied().await;
        assert_eq!((call.bot, &call.proxy), (bot, proxy));
        assert_eq!(call.action["type"], kind);
        call
    };
    assert_eq!(viewer.ask(&json!({ "type": "take" })).await, ok());
    viewer.send(&json!({ "type": "reload" })).await;
    next("reload").await.answer("{}", false, &[]).await;
    assert_eq!(viewer.answer().await, ok());
    let thumbnail = json!({ "type": "thumbnail", "tab": "t2" });
    viewer.send(&thumbnail).await;
    let picture = next("thumbnail").await;
    picture.answer(r#"{"tab":"t2"}"#, false, &JPEG).await;
    assert_eq!(viewer.answer().await, thumbnail);
    assert_eq!(viewer.0.bytes().await, JPEG);
    viewer.watch().await;
    drop(next("watch").await);
}

async fn each_bot_has_its_own_proxy() {
    let setup = Setup::start().await;
    let pool = &setup.harness.pool;
    secrets::initialize(pool).await.expect("engine keys");
    let (first, device) = (setup.bot, setup.device.id);
    let second = bot(pool, device, "Second").await;
    let third = bot(pool, device, "Third").await;
    let sign_in = json!({ "server": HTTP, "username": "u", "password": PASSWORD });
    setup.save(first, &sign_in).await;
    let plain = json!({ "server": SOCKS, "username": "" });
    setup.save(second, &plain).await;
    let proxies = [
        (first, sign_in),
        (second, json!({ "server": SOCKS })),
        (third, Value::Null),
    ];

    let service = setup.browser.serve();
    let turns = proxies
        .each_ref()
        .map(|(bot, _)| setup.turn(Target::Default, *bot));
    for _ in &turns {
        let call = service.proxied().await;
        let own = proxies.iter().find(|(bot, _)| *bot == call.bot);
        assert_eq!(call.proxy, own.expect("one of these bots").1);
        call.answer("@e1", false, &[]).await;
    }
    for turn in turns {
        assert_eq!(turn.await.expect("joined").expect("looked").text, "@e1");
    }

    let node = setup.node().await;
    let (mut link, _) = MockNode::connect(setup.harness.addr(), &node.key).await;
    for (bot, proxy) in &proxies {
        let look = json!({ "type": "snapshot" });
        let turn = setup.agent_of(*bot, Target::Node(node.id), look.clone());
        let task = link.next().await.expect("task");
        let call: Value = serde_json::from_str(&task.text).expect("task is JSON");
        let mut arguments = json!({ "bot_id": bot, "action": look });
        if !proxy.is_null() {
            arguments["proxy"] = proxy.clone();
        }
        assert_eq!(call["params"]["arguments"], arguments);
        reply(&mut link, task.id, "@e1", false, &[]).await;
        turn.await.expect("joined").expect("looked");
    }

    // After the submission the profile is protected, and a viewer's call is
    // sent under a claim.
    for (bot, proxy) in &proxies {
        submit(&setup, &service, *bot, proxy).await;
        view_all(&setup, &service, *bot, proxy).await;
    }
    assert_stored_secret_free(pool).await;
    setup.harness.finish().await;
}

async fn a_password_belongs_to_one_proxy_and_is_never_shown() {
    let setup = Setup::start().await;
    let pool = &setup.harness.pool;
    secrets::initialize(pool).await.expect("engine keys");
    let bot = bot(pool, setup.device.id, "Second").await;
    let service = setup.browser.serve();
    let carries = async |proxy: Value| {
        let turn = setup.turn(Target::Default, bot);
        let call = service.proxied().await;
        assert_eq!((call.bot, &call.proxy), (bot, &proxy));
        call.answer("@e1", false, &[]).await;
        turn.await.expect("joined").expect("looked");
    };
    let shown = |server: &str, username: &str, has_password: bool| json!({ "server": server, "username": username, "has_password": has_password });

    let answer = setup
        .save(
            bot,
            &json!({ "server": HTTP, "username": "u", "password": PASSWORD }),
        )
        .await;
    assert_eq!(answer, shown(HTTP, "u", true));
    let profile = setup.profile(&json!({ "op": "get", "bot_id": bot })).await;
    assert_eq!(profile.status, 200, "{profile:?}");
    assert_stored_secret_free(pool).await;
    let first = sealed();
    assert_eq!(first.len(), 1);

    // Kept for the same proxy however it is written, and for no other one.
    let same = json!({ "server": "HTTP://Proxy.Example.com:80", "username": "u" });
    assert_eq!(setup.save(bot, &same).await, shown(HTTP, "u", true));
    assert_eq!(sealed(), first);
    for other in [
        json!({ "server": "http://proxy.example.com:81", "username": "u" }),
        json!({ "server": "https://proxy.example.com:80", "username": "u" }),
        json!({ "server": HTTP, "username": "v" }),
        json!({ "server": SOCKS, "username": "" }),
        json!({ "server": SOCKS, "username": "u", "password": PASSWORD }),
        json!({ "server": HTTP, "username": "u", "password": null }),
        json!({ "server": HTTP, "username": "u", "password": PASSWORD, "extra": 1 }),
    ] {
        setup.refuses(bot, &other).await;
    }
    setup
        .refuses(
            bot + 1,
            &json!({ "server": HTTP, "username": "u", "password": PASSWORD }),
        )
        .await;
    assert_eq!(sealed(), first, "a refused one leaves no file");
    carries(json!({ "server": HTTP, "username": "u", "password": PASSWORD })).await;

    // Replaced, then taken away, then all of it.
    let next = json!({ "server": HTTP, "username": "v", "password": NEXT_PASSWORD });
    assert_eq!(setup.save(bot, &next).await, shown(HTTP, "v", true));
    assert_eq!(sealed().len(), 1);
    assert_ne!(sealed(), first);
    carries(next.clone()).await;
    let none = json!({ "server": HTTP, "username": "v", "password": "" });
    assert_eq!(setup.save(bot, &none).await, shown(HTTP, "v", false));
    assert!(sealed().is_empty());
    carries(json!({ "server": HTTP, "username": "v" })).await;
    setup.save(bot, &next).await;
    let removed = json!({ "server": "", "username": "" });
    assert_eq!(setup.save(bot, &removed).await, shown("", "", false));
    assert!(sealed().is_empty());
    carries(Value::Null).await;

    // Without its file nobody reaches the browser.
    setup.save(bot, &next).await;
    let file = sealed().remove(0);
    let bytes = fs::read(&file).expect("sealed file");
    fs::remove_file(&file).expect("lose it");
    let turn = setup.turn(Target::Default, bot).await.expect("joined");
    assert_eq!(turn, Err(Fault::Unavailable));
    let mut viewer = setup.open(Target::Default, bot, &setup.device.key).await;
    assert_eq!(viewer.0.bytes().await, READY);
    viewer.watch().await;
    assert_eq!(viewer.answer().await, missed("unavailable"));
    drop(viewer);
    service.idle().await;
    fs::write(&file, bytes).expect("restore it");
    carries(next.clone()).await;

    assert_startup_needs_the_key(&setup).await;

    let auth = format!("Authorization: Bearer {}", setup.device.key);
    request_with_body(
        setup.harness.addr(),
        "POST",
        "/api/bots/delete",
        &["Content-Type: application/json", &auth],
        &json!({ "bot_id": bot }).to_string(),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
    assert!(sealed().is_empty());
    let left: bool = sqlx::query_scalar(
        "SELECT (browser_proxy, browser_proxy_username) <> ('', '') \
             OR browser_proxy_generation IS NOT NULL FROM croffle.bot_records WHERE id = $1",
    )
    .bind(bot)
    .fetch_one(pool)
    .await
    .expect("deleted bot");
    assert!(!left);
    assert_stored_secret_free(pool).await;
    setup.harness.finish().await;
}

/// An engine started with another key, or without the one it had, stops: no
/// new key is made while a password is sealed.
async fn assert_startup_needs_the_key(setup: &Setup) {
    let (url, _) = setup.harness.db.url_with_password();
    let home = std::env::var(ai::HOME).expect("private AI home");
    let other = "5a".repeat(32);
    let empty = tempfile::tempdir().expect("temporary directory");
    let fresh = empty.path().join("ai");
    let fresh = fresh.to_str().expect("UTF-8 temporary path");
    for (home, key, why) in [
        (
            home.as_str(),
            other.as_str(),
            "does not open with the secret key",
        ),
        (fresh, "", "its secret key is missing"),
    ] {
        let env = [
            ("DATABASE_URL", url.as_str()),
            ("BIND_ADDR", "127.0.0.1:0"),
            (ai::HOME, home),
            (secrets::KEY_VAR, key),
        ];
        let output = tokio::time::timeout(engine::STARTUP_TIMEOUT, engine::run(&[], &env)).await;
        let output = output.expect("startup fails promptly");
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(engine::stdout(&output).contains(why), "{output:?}");
    }
    assert!(!empty.path().join("ai.secrets").exists(), "no new key");
}

#[tokio::test]
async fn a_browser_from_before_proxies_is_not_used_without_one() {
    let setup = Setup::start().await;
    let proxy = json!({ "server": HTTP });
    setup
        .save(setup.bot, &json!({ "server": HTTP, "username": "" }))
        .await;
    let service = setup.browser.serve();
    let turn = setup.turn(Target::Default, setup.bot);
    // The question for its pins, then the call.
    for _ in 0..2 {
        service.refuse(&proxy).await;
    }
    let output = turn.await.expect("joined").expect("told");
    assert!(
        output.text.starts_with("error: ") && output.text.contains("too old"),
        "{}",
        output.text
    );

    let mut viewer = setup.view(Target::Default).await;
    viewer.watch().await;
    service.refuse(&proxy).await;
    assert_eq!(viewer.answer().await, missed("unavailable"));
    viewer.send(&json!({ "type": "pause" })).await;
    assert_eq!(viewer.ask(&json!({ "type": "take" })).await, ok());
    viewer.send(&json!({ "type": "reload" })).await;
    service.refuse(&proxy).await;
    assert_eq!(viewer.answer().await, error("unavailable"));
    service.idle().await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn every_call_carries_the_proxy_of_its_bot() {
    isolated(
        "every_call_carries_the_proxy_of_its_bot",
        each_bot_has_its_own_proxy(),
    )
    .await;
}

#[tokio::test]
async fn a_proxy_password_is_sealed_for_its_proxy() {
    isolated(
        "a_proxy_password_is_sealed_for_its_proxy",
        a_password_belongs_to_one_proxy_and_is_never_shown(),
    )
    .await;
}

/// Runs `test`, whose body is `body`, in a child process with an AI home of
/// its own. The child logs everything down to `DEBUG`, which must not hold a
/// password.
async fn isolated(test: &str, body: impl Future<Output = ()>) {
    if std::env::var_os(CHILD).is_some() {
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .init();
        return body.await;
    }
    let place = tempfile::tempdir().expect("temporary directory");
    fs::set_permissions(place.path(), Permissions::from_mode(0o700)).expect("private directory");
    let (_, module) = module_path!().split_once("::").expect("crate prefix");
    let test = format!("{module}::{test}");
    let mut command = tokio::process::Command::new(std::env::current_exe().expect("test binary"));
    command
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env(ai::HOME, place.path().join("ai"))
        .env_remove(secrets::KEY_VAR)
        .kill_on_drop(true);
    let output = tokio::time::timeout(CHILD_WAIT, command.output())
        .await
        .expect("child test ends in time")
        .expect("run child test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("test result: ok. 1 passed"),
        "child test failed:\n{stdout}\n{stderr}"
    );
    assert_secret_free(&stdout);
    assert_secret_free(&stderr);
}
