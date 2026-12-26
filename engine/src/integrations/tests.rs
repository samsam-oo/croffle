//! Integrations end to end and offline: Settings over the real HTTP API, the
//! agent's `/mcp` calls through [`tools::execute`](crate::ai::tools::execute)
//! under turns stored as the chat stores them, and a loopback
//! [`composio::Composio`] that records every tool that ran and as whom. A
//! profile there is a project of the user's or, with the user's own key,
//! the user in one organization.
//!
//! They need `DATABASE_URL`, like the tests in `engine/tests/integration`:
//! each makes a database of its own there and drops it. The engine's secret
//! key and the AI home are read once per process, so a test that stores a
//! profile key runs itself again as a child process with an AI home of its
//! own, beside which the engine generates its key ([`isolated`]).

mod composio;
mod engine;

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use self::composio::{Composio, Membership, Run};
use self::engine::{
    Database, Engine, Gmail, LAN_ORIGIN, Turn, files, finish, id, import, pair, personal,
};
use super::registry::{self, NewAccount};
use super::{
    Account, COMPOSIO, COMPOSIO_PERSONAL, CONNECTED, Profile, RECONNECT, REVOCATION_FAILED, Target,
    vault,
};
use crate::{Fault, ai};

/// Set only for the child process of [`isolated`].
const CHILD: &str = "CROFFLE_TEST_INTEGRATIONS_CHILD";
/// Longest run of a child process.
const CHILD_WAIT: Duration = Duration::from_secs(180);

/// Keys of the mock's projects; never real ones.
const HOME_KEY: &str = "offline-mock-home-project";
const NEW_HOME_KEY: &str = "offline-mock-home-project-second";
const ACME_KEY: &str = "offline-mock-acme-project";
/// A key of the shape Composio's have, which [`crate::guard`] knows also
/// where another key is in use. In two parts, so that none is in the source.
const SHAPED_KEY: &str = concat!("ak_", "OfflineMockProject01");
/// Keys of people, in the exact shape Composio's have, in two parts too.
const DANA_KEY: &str = concat!("uak_", "OfflineMockUserKeyDana000000000000000000000");
const NEW_DANA_KEY: &str = concat!("uak_", "OfflineMockUserKeyDanaNew000000000000000000");
const MINJI_KEY: &str = concat!("uak_", "OfflineMockUserKeyMinji00000000000000000000");
const KEYS: [&str; 7] = [
    HOME_KEY,
    NEW_HOME_KEY,
    ACME_KEY,
    SHAPED_KEY,
    DANA_KEY,
    NEW_DANA_KEY,
    MINJI_KEY,
];
/// Users at the mock that made connections outside croffle.
const OWNERS: [&str; 3] = [
    "offline-mock-dana",
    "auth0|offline-mock-minji",
    "offline-mock+team@owner.example",
];
/// Where the people are members at the mock. Everybody in an organization
/// keeps their connections in one project.
const DANA_AT_ACME: Membership = Membership {
    organization: "org_OfflineMockAcme",
    name: "Acme",
    project: "proj_OfflineMockAcme",
    user: "consumer-offline-mock-dana-acme",
};
const DANA_AT_HOME: Membership = Membership {
    organization: "org_OfflineMockHome",
    name: "Home",
    project: "proj_OfflineMockHome",
    user: "consumer-offline-mock-dana-home",
};
const DANA_AT_LAB: Membership = Membership {
    organization: "org_OfflineMockLab",
    name: "Lab",
    project: "proj_OfflineMockLab",
    user: "consumer-offline-mock-dana-lab",
};
const MINJI_AT_ACME: Membership = Membership {
    user: "consumer-offline-mock-minji-acme",
    ..DANA_AT_ACME
};
const DANA: [Membership; 3] = [DANA_AT_ACME, DANA_AT_HOME, DANA_AT_LAB];
/// The scopes of the people's keys, which only the engine knows.
const SCOPES: [&str; 7] = [
    DANA_AT_ACME.project,
    DANA_AT_HOME.project,
    DANA_AT_LAB.project,
    DANA_AT_ACME.user,
    DANA_AT_HOME.user,
    DANA_AT_LAB.user,
    MINJI_AT_ACME.user,
];

const HOME: &str = "dana@home.example";
const WORK: &str = "dana@work.example";
const READ: &str = "GMAIL_FETCH_EMAILS";
const SEND: &str = "GMAIL_SEND_EMAIL";

/// Runs `test`, whose body is `body`, in a child process with an AI home of
/// its own and no engine setting of this process. Neither the secret key
/// generated there nor one of [`KEYS`], [`OWNERS`], or [`SCOPES`] may be in
/// what the child, which logs everything down to `DEBUG`, prints.
async fn isolated(test: &str, body: impl Future<Output = ()>) {
    use std::os::unix::fs::DirBuilderExt as _;

    if std::env::var_os(CHILD).is_some() {
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .init();
        return body.await;
    }
    // Holds the AI home and, beside it, a generated secret key.
    let area = tempfile::tempdir().expect("temp dir");
    let home = area.path().join("ai");
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&home)
        .expect("private AI home");
    let (_, module) = module_path!().split_once("::").expect("crate prefix");
    let test = format!("{module}::{test}");
    let mut command = tokio::process::Command::new(std::env::current_exe().expect("test binary"));
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"CROFFLE_") {
            command.env_remove(name);
        }
    }
    command
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env(ai::HOME, &home)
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
    let generated = generated_key(&home);
    let secrets = KEYS.into_iter().chain(OWNERS).chain(SCOPES);
    for secret in secrets.chain(generated.as_deref()) {
        assert!(
            !stdout.contains(secret) && !stderr.contains(secret),
            "secret logged"
        );
    }
}

/// The secret key an engine with the AI home `home` generated, if it did.
fn generated_key(home: &Path) -> Option<String> {
    let path = home.with_file_name("ai.secrets").join("engine.key");
    path.exists()
        .then(|| std::fs::read_to_string(path).expect("read the generated key"))
}

/// The AI home of a child process.
fn home() -> PathBuf {
    std::env::var_os(ai::HOME).expect("AI home").into()
}

fn call(account: &str, tool: &str, arguments: &Value) -> Value {
    json!({"op": "call", "id": account, "name": tool, "arguments": arguments})
}

fn read(account: &Gmail) -> Value {
    call(&account.id, READ, &json!({"query": "from:minji"}))
}

fn send(account: &Gmail) -> Value {
    call(&account.id, SEND, &json!({"to": "minji@work.example"}))
}

/// What the provider records for `request` once it ran as `account`.
fn ran(account: &Gmail, request: &Value) -> Run {
    Run {
        connection: account.connection.clone(),
        tool: request["name"].as_str().expect("a tool").to_owned(),
        arguments: request["arguments"].clone(),
    }
}

/// The connection of each `offered` one and why it cannot be reused, if so.
fn reasons(offered: &[Value]) -> Vec<(String, Option<&str>)> {
    offered
        .iter()
        .map(|account| {
            // Left out, not `null`, when there is none.
            let reason = account.get("reason");
            let reason = reason.map(|reason| reason.as_str().expect("a reason"));
            (id(account), reason)
        })
        .collect()
}

/// Dana's accounts of ADR 0070 item 7: Work, in one profile, for Assistant
/// and Ops, and Personal, in another profile, for Assistant alone.
struct Dana {
    engine: Engine,
    home: String,
    work: Gmail,
    personal: Gmail,
    assistant: Turn,
    ops: Turn,
}

impl Dana {
    async fn new() -> Self {
        let engine = Engine::start().await;
        engine.accept(ACME_KEY, "acme");
        engine.accept(HOME_KEY, "home");
        let assistant = engine.bot("Assistant").await;
        let ops = engine.bot("Ops").await;
        let acme = engine.add_profile("Acme", ACME_KEY).await;
        let home = engine.add_profile("Home", HOME_KEY).await;
        let bots = json!([assistant.bot, ops.bot]);
        let work = engine.connect(&acme, WORK, "Work", bots).await;
        let bots = json!([assistant.bot]);
        let personal = engine.connect(&home, HOME, "Personal", bots).await;
        Self {
            engine,
            home,
            work,
            personal,
            assistant,
            ops,
        }
    }

    /// Selects `account` for `turn`, whose first call it is.
    async fn select(&self, turn: Turn, account: &Gmail) {
        let request = read(account);
        let held = self.engine.spawn(turn, &request);
        let choice = self.engine.choice(turn, "").await;
        assert_eq!(self.engine.choose(&choice, &[&account.id]).await, 200);
        held.ended().await.expect("the selected account answers");
        assert_eq!(self.engine.composio.runs(), [ran(account, &request)]);
    }
}

fn target(name: &str, choice: Option<&str>) -> (String, Option<String>) {
    (name.to_owned(), choice.map(str::to_owned))
}

#[tokio::test]
async fn a_single_account_is_used_without_asking_and_only_by_its_bots() {
    isolated(
        "a_single_account_is_used_without_asking_and_only_by_its_bots",
        single_account(),
    )
    .await;
}

async fn single_account() {
    let engine = Engine::start().await;
    let assistant = engine.bot("Assistant").await;
    let ops = engine.bot("Ops").await;
    let list = json!({"op": "list"});
    let nothing = Ok(json!({"servers": []}));

    // Without a profile, `/mcp` reads as before and nothing is contacted.
    let empty = json!({"enabled": true, "profiles": [], "accounts": []});
    assert_eq!(engine.overview().await, empty);
    assert_eq!(engine.ask(assistant, &list).await, nothing);
    assert_eq!(engine.composio.requests(), 0);

    engine.accept(HOME_KEY, "home");
    let home = engine.add_profile("Home", HOME_KEY).await;
    let bots = json!([assistant.bot]);
    let gmail = engine.connect(&home, HOME, "Personal", bots).await;
    // A later connection of the same user that croffle did not assign.
    let stray = engine.connect(&home, WORK, "Stray", json!([])).await;

    assert_eq!(
        engine.listed(assistant).await,
        [target("Gmail · Personal", None)]
    );
    assert_eq!(engine.ask(ops, &list).await, nothing);
    let tools = json!({"op": "tools", "id": gmail.id});
    let page = engine.ask(assistant, &tools).await.expect("tools");
    let names: Vec<&Value> = page["tools"]
        .as_array()
        .expect("a page")
        .iter()
        .map(|tool| &tool["name"])
        .collect();
    assert_eq!(names, [READ, SEND]);

    let request = send(&gmail);
    let answer = engine.ask(assistant, &request).await.expect("an answer");
    assert_eq!(answer["isError"], false);
    assert!(answer.to_string().contains(HOME), "{answer}");
    assert_eq!(engine.composio.runs(), [ran(&gmail, &request)]);
    assert!(engine.choices(assistant).await.is_empty());
    // The log names the app and the tool, not the account.
    let called = format!(r#"/mcp call {{"service":"Gmail","tool":"{SEND}"}}"#);
    assert_eq!(
        engine.steps(assistant).await,
        [
            "/mcp list",
            "/mcp list",
            r#"/mcp tools {"service":"Gmail","page":1}"#,
            called.as_str(),
        ]
    );

    // An ID that is not the bot's own is refused without the provider.
    let before = engine.composio.requests();
    let unknown = format!("app_{}", "0".repeat(32));
    for (turn, request) in [
        (ops, tools.clone()),
        (ops, send(&gmail)),
        (assistant, send(&stray)),
        (assistant, call(&unknown, SEND, &json!({}))),
        (assistant, call(&gmail.connection, SEND, &json!({}))),
    ] {
        let refused = engine.ask(turn, &request).await;
        assert_eq!(refused, Err(Fault::Invalid), "{request}");
    }
    assert_eq!(engine.composio.requests(), before);
    assert_eq!(
        engine.steps(ops).await,
        ["/mcp list", "/mcp tools", "/mcp call"]
    );

    // Composio's meta tools and another app's tools never run.
    for tool in [
        "COMPOSIO_MULTI_EXECUTE_TOOL",
        "composio_search_tools",
        "GITHUB_CREATE_AN_ISSUE",
    ] {
        let request = call(&gmail.id, tool, &json!({}));
        let refused = engine.ask(assistant, &request).await;
        assert_eq!(refused, Err(Fault::Invalid), "{tool}");
    }
    assert_eq!(engine.composio.runs(), []);
    engine.finish().await;
}

#[tokio::test]
async fn the_user_picks_between_accounts_once_per_request() {
    isolated(
        "the_user_picks_between_accounts_once_per_request",
        picking(),
    )
    .await;
}

async fn picking() {
    let dana = Dana::new().await;
    let Dana {
        engine,
        work,
        personal,
        assistant,
        ops,
        ..
    } = &dana;
    let (turn, ops) = (*assistant, *ops);
    let listed = |of_work, of_personal| {
        [
            target("Gmail · Work", Some(of_work)),
            target("Gmail · Personal", Some(of_personal)),
        ]
    };
    assert_eq!(
        engine.listed(turn).await,
        listed("required", "required"),
        "both profiles count together"
    );

    // The first call, also a read, waits before anything is sent.
    let before = engine.composio.requests();
    let held = engine.spawn(turn, &read(work));
    let choice = engine.choice(turn, "").await;
    assert_eq!(
        choice,
        json!({
            "id": choice["id"],
            "session_id": choice["session_id"],
            "bot_id": turn.bot,
            "turn": turn.cursor,
            "app": "gmail",
            "suggested": work.id,
            "multiple": true,
            "denied": false,
            "selected": [],
            "accounts": [
                {"id": work.id, "label": "Work", "identity": WORK,
                 "profile": "Acme", "provider": "composio"},
                {"id": personal.id, "label": "Personal", "identity": HOME,
                 "profile": "Home", "provider": "composio"},
            ],
        })
    );
    assert_eq!(engine.composio.requests(), before);
    let (status, notice) = engine.notice(&choice["id"]).await;
    assert_eq!(status, 200, "{notice}");
    assert_eq!(notice["kind"], "answer_needed");
    assert_eq!(notice["session_id"], choice["session_id"].to_string());
    assert_eq!(notice["body"], "Open the chat to choose an account.");

    // Only an offered account can be the answer.
    let unknown = format!("app_{}", "0".repeat(32));
    assert_eq!(engine.choose(&choice, &[&unknown]).await, 409);
    assert_eq!(engine.choose(&choice, &[&work.id, &work.id]).await, 400);
    let nowhere = json!({"id": "0".repeat(32)});
    assert_eq!(engine.choose(&nowhere, &[&work.id]).await, 400);

    // Another account than the suggested one: the held call is not moved.
    assert_eq!(engine.choose(&choice, &[&personal.id]).await, 200);
    assert_eq!(engine.notice(&choice["id"]).await.0, 400);
    assert_eq!(held.ended().await, Err(Fault::Conflict));
    assert_eq!(engine.composio.requests(), before);
    assert_eq!(
        engine.listed(turn).await,
        listed("not_selected", "selected")
    );
    for request in [read(personal), send(personal)] {
        engine.ask(turn, &request).await.expect("runs unasked");
        assert_eq!(engine.composio.runs(), [ran(personal, &request)]);
    }
    assert_eq!(engine.ask(turn, &send(work)).await, Err(Fault::Conflict));

    // Another bot with one of the accounts is not asked, nor bound by it.
    engine.ask(ops, &send(work)).await.expect("runs unasked");
    assert_eq!(engine.composio.runs(), [ran(work, &send(work))]);
    assert!(engine.choices(ops).await.is_empty());

    // The user may change the answer for later calls.
    assert_eq!(engine.choose(&choice, &[&work.id]).await, 200);
    engine.ask(turn, &send(work)).await.expect("runs unasked");
    assert_eq!(engine.composio.runs(), [ran(work, &send(work))]);
    assert_eq!(
        engine.ask(turn, &send(personal)).await,
        Err(Fault::Conflict)
    );

    // It does not outlive the request.
    let next = engine.next_turn(turn).await;
    assert_eq!(engine.listed(next).await, listed("required", "required"));
    assert_eq!(engine.choose(&choice, &[&work.id]).await, 409);
    dana.select(next, work).await;

    // Another bot of the same accounts needs its own answer, and the first
    // bot keeps its one, about an account that did not change.
    engine
        .assign(&personal.id, json!([turn.bot, ops.bot]))
        .await;
    let held = engine.spawn(ops, &read(work));
    let choice = engine.choice(ops, "").await;
    engine.ask(next, &read(work)).await.expect("runs unasked");
    assert_eq!(engine.composio.runs(), [ran(work, &read(work))]);
    assert_eq!(engine.choose(&choice, &[&personal.id]).await, 200);
    assert_eq!(held.ended().await, Err(Fault::Conflict));

    // An account taken away and given back has to be picked again.
    engine.assign(&work.id, json!([])).await;
    engine.assign(&work.id, json!([turn.bot])).await;
    assert_eq!(engine.listed(next).await, listed("required", "required"));
    assert_eq!(engine.composio.runs(), []);
    dana.engine.finish().await;
}

#[tokio::test]
async fn refused_unattended_and_stopped_calls_send_nothing() {
    isolated(
        "refused_unattended_and_stopped_calls_send_nothing",
        nothing_sent(),
    )
    .await;
}

async fn nothing_sent() {
    let dana = Dana::new().await;
    let Dana {
        engine,
        work,
        personal,
        assistant,
        ops,
        ..
    } = &dana;
    let turn = *assistant;
    let before = engine.composio.requests();

    // Refusing every account holds for the rest of the request. The call
    // shows while it waits.
    let held = engine.spawn(turn, &send(work));
    let choice = engine.choice(turn, "").await;
    let called = format!(r#"/mcp call {{"service":"Gmail","tool":"{SEND}"}}"#);
    assert_eq!(engine.steps(turn).await.last(), Some(&called));
    assert_eq!(engine.choose(&choice, &[]).await, 200);
    assert_eq!(held.ended().await, Err(Fault::Forbidden));
    for request in [read(work), read(personal)] {
        assert_eq!(engine.ask(turn, &request).await, Err(Fault::Forbidden));
    }
    let [refused] = engine.choices(turn).await.try_into().expect("one card");
    assert_eq!(
        (&refused["id"], &refused["denied"]),
        (&choice["id"], &json!(true))
    );

    // Nobody answers a scheduled turn, so nobody is asked.
    let scheduled = engine.scheduled_turn(turn).await;
    for request in [read(work), send(personal)] {
        let stopped = engine.ask(scheduled, &request).await;
        assert_eq!(stopped, Err(Fault::Conflict));
    }
    assert!(engine.choices(scheduled).await.is_empty());

    // Stopping the reply ends the wait and withdraws the card.
    let stopped = engine.next_turn(turn).await;
    let held = engine.spawn(stopped, &send(work));
    let choice = engine.choice(stopped, "").await;
    engine.cancel(stopped).await;
    assert_eq!(held.ended().await, Err(Fault::Conflict));
    assert!(engine.choices(stopped).await.is_empty());
    assert_eq!(engine.choose(&choice, &[&work.id]).await, 409);
    assert_eq!(engine.composio.requests(), before);

    // A single account is itself a clear choice for unattended work.
    let ops = engine.scheduled_turn(*ops).await;
    engine.ask(ops, &read(work)).await.expect("runs unasked");
    assert_eq!(engine.composio.runs(), [ran(work, &read(work))]);
    dana.engine.finish().await;
}

#[tokio::test]
async fn several_accounts_serve_reads_and_never_a_write() {
    isolated(
        "several_accounts_serve_reads_and_never_a_write",
        several_accounts(),
    )
    .await;
}

async fn several_accounts() {
    let dana = Dana::new().await;
    let Dana {
        engine,
        work,
        personal,
        assistant,
        ..
    } = &dana;
    let turn = *assistant;
    let both = [work.id.as_str(), personal.id.as_str()];

    let held = engine.spawn(turn, &read(work));
    let choice = engine.choice(turn, "").await;
    assert_eq!(engine.choose(&choice, &both).await, 200);
    held.ended().await.expect("Work is one of them");
    engine.ask(turn, &read(personal)).await.expect("so is this");
    assert_eq!(
        engine.composio.runs(),
        [ran(work, &read(work)), ran(personal, &read(personal))]
    );

    // A write needs one of them alone, asked anew.
    let held = engine.spawn(turn, &send(work));
    let last = choice["id"].as_str().expect("an ID");
    let single = engine.choice(turn, last).await;
    assert_eq!(single["multiple"], false);
    assert_eq!(single["selected"], json!([]));
    assert_eq!(engine.choose(&single, &both).await, 400);
    assert_eq!(
        engine.choose(&choice, &[&work.id]).await,
        409,
        "the replaced question takes no answer"
    );
    assert_eq!(engine.composio.runs(), []);
    assert_eq!(engine.choose(&single, &[&work.id]).await, 200);
    held.ended().await.expect("Work was picked");
    assert_eq!(engine.composio.runs(), [ran(work, &send(work))]);
    assert_eq!(
        engine.ask(turn, &read(personal)).await,
        Err(Fault::Conflict)
    );
    dana.engine.finish().await;
}

#[tokio::test]
async fn an_approval_is_for_one_unchanged_account() {
    isolated("an_approval_is_for_one_unchanged_account", approvals()).await;
}

async fn approvals() {
    let dana = Dana::new().await;
    let Dana {
        engine,
        home,
        work,
        personal,
        assistant,
        ops,
    } = &dana;
    let turn = assistant.manual();

    // The account comes first, then the exact call on it.
    let request = send(personal);
    let held = engine.spawn(turn, &request);
    let choice = engine.choice(turn, "").await;
    assert_eq!(engine.approvals().await, 0);
    assert_eq!(engine.choose(&choice, &[&personal.id]).await, 200);
    let (approval, text) = engine.approval(turn, 0).await;
    for shown in [
        "composio",
        "\"Home\"",
        "gmail",
        "\"Personal\"",
        HOME,
        &personal.id,
        SEND,
        &request["arguments"].to_string(),
    ] {
        assert!(text.contains(shown), "{shown} in {text}");
    }
    assert!(!text.contains(&work.id) && !text.contains(&personal.connection));
    assert_eq!(engine.composio.runs(), []);
    engine.decide(approval, true).await;
    held.ended().await.expect("approved");
    assert_eq!(engine.composio.runs(), [ran(personal, &request)]);

    // The account stays chosen; the next call still needs its approval.
    let held = engine.spawn(turn, &request);
    let (mut last, _) = engine.approval(turn, approval).await;
    engine.decide(last, false).await;
    assert_eq!(held.ended().await, Err(Fault::Forbidden));

    // What changes while an approval waits stops the approved call.
    let rename = |label: &str| json!({"op": "rename", "id": personal.id, "label": label});
    let changes = ["reassigned", "renamed", "new key", "reconnected", "revoked"];
    for change in changes {
        let turn = engine.next_turn(turn).await;
        let request = send(personal);
        let held = engine.spawn(turn, &request);
        let choice = engine.choice(turn, "").await;
        assert_eq!(engine.choose(&choice, &[&personal.id]).await, 200);
        (last, _) = engine.approval(turn, last).await;
        match change {
            // Also when the bot has the account again.
            "reassigned" => {
                engine.assign(&personal.id, json!([])).await;
                engine.assign(&personal.id, json!([turn.bot])).await;
            }
            "renamed" => {
                engine.change(rename("Private")).await;
            }
            "new key" => {
                engine.accept(NEW_HOME_KEY, "home");
                let op = json!({"op": "replace_key", "id": home, "api_key": NEW_HOME_KEY});
                engine.change(op).await;
            }
            "reconnected" => {
                let again = engine.signed_in(home, Some(&personal.id), Some(HOME)).await;
                let op = finish(&again.attempt, "ignored", json!([]));
                assert_eq!(id(&engine.change(op).await), personal.id);
            }
            _ => {
                let op = json!({"op": "disconnect", "id": personal.id, "revoke": true});
                engine.change(op).await;
            }
        }
        engine.decide(last, true).await;
        assert_eq!(held.ended().await, Err(Fault::Forbidden), "{change}");
        assert_eq!(engine.composio.runs(), [], "{change}");
    }

    // An account added meanwhile makes a clear one ambiguous.
    let bots = json!([ops.bot]);
    let ops = ops.manual();
    let held = engine.spawn(ops, &send(work));
    let (last, _) = engine.approval(ops, last).await;
    engine.connect(home, "ops@home.example", "Ops", bots).await;
    engine.decide(last, true).await;
    assert_eq!(held.ended().await, Err(Fault::Conflict));

    // So does the user's other pick.
    let held = engine.spawn(ops, &send(work));
    let choice = engine.choice(ops, "").await;
    assert_eq!(engine.choose(&choice, &[&work.id]).await, 200);
    let (last, _) = engine.approval(ops, last).await;
    let offered = choice["accounts"].as_array().expect("accounts");
    let other = offered.iter().map(id).find(|id| *id != work.id);
    let other = other.expect("the added account");
    assert_eq!(engine.choose(&choice, &[&other]).await, 200);
    engine.decide(last, true).await;
    assert_eq!(held.ended().await, Err(Fault::Conflict));
    assert_eq!(engine.composio.runs(), []);
    dana.engine.finish().await;
}

#[tokio::test]
async fn a_lost_account_never_makes_the_other_the_default() {
    isolated(
        "a_lost_account_never_makes_the_other_the_default",
        lost_account(),
    )
    .await;
}

async fn lost_account() {
    let dana = Dana::new().await;
    let Dana {
        engine,
        work,
        personal,
        assistant,
        ops,
        ..
    } = &dana;
    let turn = *assistant;

    // The chosen account expires at the provider.
    dana.select(turn, work).await;
    engine.composio.set_status(&work.connection, "EXPIRED");
    let expired = Err(Fault::Unauthorized);
    assert_eq!(engine.ask(turn, &read(work)).await, expired);
    assert_eq!(engine.account(&work.id).await["status"], RECONNECT);
    assert_eq!(engine.account(&personal.id).await["status"], CONNECTED);
    let before = engine.composio.requests();
    assert_eq!(engine.ask(turn, &read(work)).await, expired);
    assert_eq!(engine.composio.requests(), before);
    assert_eq!(
        engine.ask(turn, &read(personal)).await,
        Err(Fault::Conflict),
        "the user chose Work"
    );

    // It still counts in the next request, and removing it settles nothing.
    let mut turn = engine.next_turn(turn).await;
    let required = Some("required");
    assert_eq!(engine.listed(turn).await[1].1.as_deref(), required);
    let op = json!({"op": "disconnect", "id": work.id, "revoke": false});
    let kept = json!({"revoked": false, "deleted": false});
    assert_eq!(engine.change(op).await, kept);
    assert!(engine.composio.has(&work.connection));
    assert_eq!(
        engine.account(&personal.id).await["confirm_bot_ids"],
        json!([turn.bot])
    );
    let only = [target("Gmail · Personal", required)];
    assert_eq!(engine.listed(turn).await, only);
    assert!(engine.listed(*ops).await.is_empty());
    let scheduled = engine.scheduled_turn(turn).await;
    let stopped = engine.ask(scheduled, &read(personal)).await;
    assert_eq!(stopped, Err(Fault::Conflict));
    // Picking it in the chat is for that request alone.
    for _ in 0..2 {
        turn = engine.next_turn(turn).await;
        dana.select(turn, personal).await;
    }

    let confirm = |bot: i64| json!({"op": "confirm", "id": personal.id, "bot_id": bot});
    assert_eq!(engine.refused(confirm(ops.bot)).await, 409);
    engine.change(confirm(turn.bot)).await;
    turn = engine.next_turn(turn).await;
    engine.ask(turn, &read(personal)).await.expect("confirmed");
    assert!(engine.choices(turn).await.is_empty());
    dana.engine.finish().await;
}

#[tokio::test]
async fn a_sign_in_changes_only_its_own_account() {
    isolated("a_sign_in_changes_only_its_own_account", sign_ins()).await;
}

async fn sign_ins() {
    let dana = Dana::new().await;
    let Dana {
        engine,
        home,
        personal,
        assistant,
        ops,
        ..
    } = &dana;
    let first = engine.account(&personal.id).await;
    let failed = json!({"status": "failed", "identity": null, "same_account": false});

    // A second sign-in that fails leaves the first account alone.
    let second = engine.start_sign_in(home, "gmail", None).await;
    assert_eq!(engine.poll(&second.attempt).await["status"], "pending");
    let early = finish(&second.attempt, "Other", json!([assistant.bot]));
    assert_eq!(engine.refused(early).await, 409);
    engine.composio.set_status(&second.connection, "FAILED");
    assert_eq!(engine.poll(&second.attempt).await, failed);
    assert_eq!(engine.account(&personal.id).await, first);

    // Only the device that started a sign-in can see or finish it.
    let second = engine.signed_in(home, None, Some("eve@home.example")).await;
    let ask = async |body: Value| {
        let key = &engine.other.key;
        let path = "/api/integrations";
        engine.request(key, "localhost", path, Some(&body)).await
    };
    let poll = json!({"op": "poll", "attempt": second.attempt});
    assert_eq!(ask(poll).await, (200, failed));
    let stolen = finish(&second.attempt, "Eve", json!(null));
    assert_eq!(ask(stolen).await.0, 400);

    // A label is unique for the app over all profiles; another one works.
    let taken = finish(&second.attempt, "wORK", json!([ops.bot]));
    assert_eq!(engine.refused(taken).await, 409);
    let free = finish(&second.attempt, "Eve", json!([ops.bot]));
    let eve = id(&engine.change(free).await);
    assert_eq!(engine.account(&eve).await["bot_ids"], json!([ops.bot]));

    // An identity of the profile is not added twice, and what the user
    // confirmed must still be what the provider reports.
    let twice = engine.signed_in(home, None, Some(HOME)).await;
    let twice = finish(&twice.attempt, "Twice", json!([ops.bot]));
    assert_eq!(engine.refused(twice).await, 409);
    let swapped = engine.signed_in(home, None, Some("a@home.example")).await;
    let connection = &swapped.connection;
    engine.composio.sign_in(connection, Some("b@home.example"));
    let swapped = finish(&swapped.attempt, "Swapped", json!([ops.bot]));
    assert_eq!(engine.refused(swapped).await, 400);
    assert_eq!(engine.account(&personal.id).await, first);

    // Reconnecting as someone else, or as nobody known, is a new account
    // without bots.
    for (identity, label) in [(Some("mallory@home.example"), "Mallory"), (None, "Nobody")] {
        let again = engine.signed_in(home, Some(&personal.id), identity).await;
        assert_eq!(engine.poll(&again.attempt).await["same_account"], false);
        let op = finish(&again.attempt, label, json!([assistant.bot]));
        let added = id(&engine.change(op).await);
        assert_ne!(added, personal.id);
        let added = engine.account(&added).await;
        assert_eq!(added["bot_ids"], json!([]), "{label}");
        assert_eq!(added["identity"], json!(identity));
        assert_eq!(engine.account(&personal.id).await, first);
        assert!(engine.composio.has(&personal.connection));
    }

    // As the same identity, the account goes on under its own ID, with the
    // bots it was given meanwhile, over the new connection.
    engine.composio.set_status(&personal.connection, "EXPIRED");
    let again = engine.signed_in(home, Some(&personal.id), Some(HOME)).await;
    assert_eq!(engine.poll(&again.attempt).await["same_account"], true);
    let bots = json!([assistant.bot, ops.bot]);
    engine.assign(&personal.id, bots.clone()).await;
    let op = finish(&again.attempt, "ignored", json!([]));
    let expected = json!({"id": personal.id, "old_connection_kept": false});
    assert_eq!(engine.change(op).await, expected);
    let mut same = first.clone();
    same["bot_ids"] = bots;
    assert_eq!(engine.account(&personal.id).await, same);
    assert!(!engine.composio.has(&personal.connection));
    let renewed = Gmail {
        id: personal.id.clone(),
        connection: again.connection,
    };
    dana.select(*assistant, &renewed).await;
    dana.engine.finish().await;
}

#[tokio::test]
async fn existing_connections_run_as_their_own_users() {
    isolated("existing_connections_run_as_their_own_users", reused()).await;
}

async fn reused() {
    let engine = Engine::start().await;
    for (key, project) in [
        (SHAPED_KEY, "home"),
        (NEW_HOME_KEY, "home"),
        (ACME_KEY, "acme"),
    ] {
        engine.accept(key, project);
    }
    let assistant = engine.bot("Assistant").await;
    let ops = engine.bot("Ops").await;
    let composio = &engine.composio;
    let [dana, minji, team] = OWNERS;
    let personal = composio.hold("home", dana, "gmail", HOME);
    let work = composio.hold("home", minji, "gmail", WORK);
    composio.update(&work, |work| work.names_user = false);
    let shared = composio.hold("home", team, "github", "acme-bot");
    composio.update(&shared, |shared| shared.shared = true);
    // Dana's newest is not the one picked below.
    let stray = composio.hold("home", dana, "gmail", "stray@home.example");
    composio.update(&stray, |stray| stray.alias = Some(SHAPED_KEY.to_owned()));
    let mut expected: Vec<(String, Option<&str>)> = [&personal, &work, &shared, &stray]
        .map(|usable| (usable.clone(), None))
        .into();
    for (status, reason) in [
        ("EXPIRED", "expired"),
        ("INITIALIZING", "pending"),
        ("INITIATED", "pending"),
        ("FAILED", "failed"),
        ("REVOKED", "unavailable"),
        ("INACTIVE", "unavailable"),
        ("UNHEARD_OF", "unavailable"),
    ] {
        let unusable = composio.hold("home", dana, "gmail", "old@home.example");
        composio.set_status(&unusable, status);
        expected.push((unusable, Some(reason)));
    }
    let disabled = composio.hold("home", dana, "gmail", "off@home.example");
    composio.update(&disabled, |disabled| disabled.disabled = true);
    expected.push((disabled, Some("disabled")));
    let disabled = composio.hold("home", dana, "gmail", "off@home.example");
    composio.update(&disabled, |disabled| disabled.config_disabled = true);
    expected.push((disabled, Some("disabled")));
    expected.reverse();
    let foreign = composio.hold("acme", dana, "gmail", "dana@acme.example");
    let held = composio.held();

    // Every connection of the project is listed, on whichever page and
    // whoever made it, and one that cannot be used now says why.
    let home = engine.add_profile("Home", SHAPED_KEY).await;
    let offered = engine.existing(&home).await;
    assert_eq!(reasons(&offered), expected);
    let pick = |id: &str| {
        let found = offered.iter().find(|account| account["id"] == id);
        found.expect("offered").clone()
    };
    for (id, needed) in [(&personal, false), (&work, true), (&shared, false)] {
        assert_eq!(pick(id)["needs_user_id"], needed, "{id}");
    }

    // Nothing is added without its owner, its bots, or in another project.
    let of_work = |user: &str| {
        let mut op = import(&home, &pick(&work), "Work", json!([ops.bot]));
        op["user_id"] = user.into();
        op
    };
    let bots = json!([assistant.bot]);
    let of_personal = import(&home, &pick(&personal), "Personal", bots.clone());
    let mut botless = of_personal.clone();
    botless.as_object_mut().expect("a change").remove("bot_ids");
    let mut elsewhere = of_personal.clone();
    elsewhere["id"] = foreign.as_str().into();
    let ownerless = import(&home, &pick(&work), "Work", json!([ops.bot]));
    for op in [ownerless, of_work(dana), botless, elsewhere] {
        assert_eq!(engine.refused(op.clone()).await, 400, "{op}");
    }
    // Neither is one that was listed as unusable.
    for (unusable, reason) in expected.iter().filter(|(_, reason)| reason.is_some()) {
        let op = import(&home, &pick(unusable), "Unusable", json!([]));
        let status = engine.refused(op).await;
        assert!(matches!(status, 409 | 503), "{reason:?} {status}");
    }
    assert_eq!(engine.overview().await["accounts"], json!([]));

    let personal = engine.reuse(of_personal).await;
    let work = engine.reuse(of_work(minji)).await;
    let both = json!([assistant.bot, ops.bot]);
    let shared = engine
        .reuse(import(&home, &pick(&shared), "Team", both))
        .await;
    assert_eq!(composio.held(), held, "no sign-in was started");
    assert_eq!(
        engine.account(&personal.id).await,
        json!({
            "id": personal.id, "profile_id": home, "app": "gmail", "label": "Personal",
            "identity": HOME, "status": CONNECTED, "bot_ids": bots, "confirm_bot_ids": [],
            "imported": true,
        })
    );

    // Each bot reaches its own accounts, as the users that connected them.
    let issue = call(&shared.id, "GITHUB_CREATE_AN_ISSUE", &json!({"title": "x"}));
    for (turn, account, request) in [
        (assistant, &personal, send(&personal)),
        (ops, &work, send(&work)),
        (assistant, &shared, issue.clone()),
        (ops, &shared, issue),
    ] {
        let tools = json!({"op": "tools", "id": account.id});
        let tools = engine.ask(turn, &tools).await.expect("tools").to_string();
        assert!(tools.contains(request["name"].as_str().expect("a tool")));
        // A search finds the tool too, as the account's session describes it.
        let query = json!({"op": "tools", "id": account.id, "query": request["name"]});
        let found = engine.ask(turn, &query).await.expect("a search");
        assert_eq!(found["tools"][0]["name"], request["name"]);
        assert_eq!(
            found["tools"][0]["inputSchema"],
            json!({"type": "object"}),
            "{found}"
        );
        assert_eq!(found["nextCursor"], Value::Null);
        engine.ask(turn, &request).await.expect("runs unasked");
        assert_eq!(composio.runs(), [ran(account, &request)]);
        let list = engine.ask(turn, &json!({"op": "list"})).await;
        let list = list.expect("a list").to_string();
        for hidden in OWNERS.into_iter().chain([account.connection.as_str()]) {
            assert!(!list.contains(hidden) && !tools.contains(hidden));
        }
    }
    let refused = engine.ask(ops, &read(&personal)).await;
    assert_eq!(refused, Err(Fault::Invalid));
    // Nor is another bot's account searched, or a credential sent on.
    let before = composio.requests();
    for (turn, account, query) in [
        (ops, &personal, "send email"),
        (assistant, &personal, SHAPED_KEY),
    ] {
        let search = json!({"op": "tools", "id": account.id, "query": query});
        assert_eq!(engine.ask(turn, &search).await, Err(Fault::Invalid));
    }
    assert_eq!(composio.requests(), before);

    // An ordinary sign-in goes on beside them. An account in use is listed
    // as added and not added again, also not through another profile of the
    // project.
    let helper = engine.bot("Helper").await;
    let bots = json!([helper.bot]);
    let own = engine.connect(&home, "own@home.example", "Own", bots).await;
    composio.update(&own.connection, |own| own.names_user = true);
    assert!(engine.account(&own.id).await["imported"].is_null());
    engine.ask(helper, &send(&own)).await.expect("runs unasked");
    assert_eq!(composio.runs(), [ran(&own, &send(&own))]);
    let again = engine.add_profile("Home again", NEW_HOME_KEY).await;
    for (connection, reason) in &mut expected {
        if [&personal, &work, &shared]
            .map(|used| &used.connection)
            .contains(&&*connection)
        {
            *reason = Some("added");
        }
    }
    expected.insert(0, (own.connection.clone(), Some("added")));
    // Its alias is withheld when it is the key in use, whatever its shape,
    // or another key that Composio could have issued.
    for (profile, alias) in [
        (&home, SHAPED_KEY),
        (&again, SHAPED_KEY),
        (&again, NEW_HOME_KEY),
    ] {
        composio.update(&stray, |stray| stray.alias = Some(alias.to_owned()));
        let offered = engine.existing(profile).await;
        assert_eq!(reasons(&offered), expected);
        // Nobody is asked for the owner of one that cannot be added, such as
        // Work, whose owner had to be entered before.
        for account in offered.iter().filter(|account| account["id"] != stray) {
            assert_eq!(account["needs_user_id"], false, "{account}");
        }
        let stray = offered.iter().find(|account| account["id"] == stray);
        assert_eq!(stray.expect("listed")["alias"], Value::Null);
    }
    for (account, identity) in [(&personal, HOME), (&own, "own@home.example")] {
        let used = json!({"id": account.connection, "app": "gmail", "identity": identity});
        let op = import(&again, &used, "Twice", json!([]));
        assert_eq!(engine.refused(op).await, 409);
    }
    engine.assert_unanswered(&OWNERS);
    engine.assert_secret_free(&self::home(), &KEYS, &[]).await;
    engine.finish().await;
}

#[tokio::test]
async fn a_reused_connection_is_checked_again_and_never_revoked() {
    isolated(
        "a_reused_connection_is_checked_again_and_never_revoked",
        kept_connection(),
    )
    .await;
}

async fn kept_connection() {
    let engine = Engine::start().await;
    engine.accept(HOME_KEY, "home");
    engine.accept(NEW_HOME_KEY, "home");
    engine.accept(ACME_KEY, "acme");
    let assistant = engine.bot("Assistant").await;
    let composio = &engine.composio;
    let connection = composio.hold("home", OWNERS[0], "gmail", HOME);
    let held = composio.held();
    let home = engine.add_profile("Home", HOME_KEY).await;
    let [offered] = engine.existing(&home).await.try_into().expect("one");
    let op = import(&home, &offered, "Personal", json!([assistant.bot]));

    // What the user picked must still be what the provider reports.
    composio.set_status(&connection, "EXPIRED");
    assert_eq!(engine.refused(op.clone()).await, 409);
    composio.sign_in(&connection, Some("eve@home.example"));
    assert_eq!(engine.refused(op.clone()).await, 409);
    assert_eq!(engine.overview().await["accounts"], json!([]));
    composio.sign_in(&connection, Some(HOME));
    let first = engine.reuse(op.clone()).await;
    let mut twice = op.clone();
    twice["label"] = "Twice".into();
    assert_eq!(engine.refused(twice).await, 409);

    // It is the provider's to revoke or repair; croffle only forgets it.
    let account = engine.account(&first.id).await;
    for op in [
        json!({"op": "disconnect", "id": first.id, "revoke": true}),
        json!({"op": "start", "profile_id": home, "app": "gmail", "reconnect_id": first.id}),
    ] {
        assert_eq!(engine.refused(op).await, 409);
    }
    assert_eq!(engine.account(&first.id).await, account);
    assert_eq!(composio.held(), held);

    // A new key proves its project by the reused connection.
    let replace = |key: &str| json!({"op": "replace_key", "id": home, "api_key": key});
    assert_eq!(engine.refused(replace(ACME_KEY)).await, 409);
    engine.change(replace(NEW_HOME_KEY)).await;
    let request = read(&first);
    engine.ask(assistant, &request).await.expect("the new key");
    assert_eq!(composio.runs(), [ran(&first, &request)]);

    // Once expired it is removed here, repaired there, and added again.
    composio.set_status(&connection, "EXPIRED");
    let expired = engine.ask(assistant, &request).await;
    assert_eq!(expired, Err(Fault::Unauthorized));
    assert_eq!(engine.account(&first.id).await["status"], RECONNECT);
    let listed = engine.existing(&home).await;
    assert_eq!(reasons(&listed), [(connection.clone(), Some("added"))]);
    let forget = json!({"op": "disconnect", "id": first.id, "revoke": false});
    let kept = json!({"revoked": false, "deleted": false});
    assert_eq!(engine.change(forget).await, kept);
    let listed = engine.existing(&home).await;
    assert_eq!(reasons(&listed), [(connection.clone(), Some("expired"))]);
    composio.set_status(&connection, "ACTIVE");
    assert_eq!(engine.existing(&home).await, [offered]);
    let renewed = engine.reuse(op).await;
    let request = read(&renewed);
    engine.ask(assistant, &request).await.expect("repaired");
    assert_eq!(composio.runs(), [ran(&renewed, &request)]);

    engine
        .change(json!({"op": "remove_profile", "id": home}))
        .await;
    assert_eq!(composio.held(), held, "the connection outlives its profile");
    engine.finish().await;
}

#[tokio::test]
async fn a_persons_key_is_added_for_the_organization_the_user_picks() {
    isolated(
        "a_persons_key_is_added_for_the_organization_the_user_picks",
        organizations(),
    )
    .await;
}

async fn organizations() {
    let engine = Engine::start().await;
    engine.accept(HOME_KEY, "home");
    engine.admit(DANA_KEY, &DANA);
    engine.admit(MINJI_KEY, &[MINJI_AT_ACME]);
    let composio = &engine.composio;

    // Several organizations are a question, over all their pages, that
    // stores and creates nothing.
    let asked = engine.change(personal("Dana", DANA_KEY, None)).await;
    let offered = DANA.map(|at| json!({"id": at.organization, "name": at.name}));
    assert_eq!(asked, json!({"organizations": offered}));

    // Only one of the person's own is an answer.
    engine.admit(DANA_KEY, &[DANA_AT_HOME, DANA_AT_LAB]);
    for organization in [
        DANA_AT_ACME.organization,
        "org_OfflineMockNowhere",
        "org_OfflineMockHome/../org_OfflineMockAcme",
        DANA_AT_HOME.project,
        "",
    ] {
        let op = personal("Dana", DANA_KEY, Some(organization));
        assert_eq!(engine.refused(op).await, 400, "{organization}");
    }
    let op = personal("Minji", MINJI_KEY, Some(DANA_AT_HOME.organization));
    assert_eq!(engine.refused(op).await, 400, "also when there is only one");
    let op = personal("Project", HOME_KEY, Some(DANA_AT_HOME.organization));
    assert_eq!(engine.refused(op).await, 400, "a project has none");
    composio.refuse(DANA_KEY);
    for organization in [None, Some(DANA_AT_HOME.organization)] {
        let op = personal("Dana", DANA_KEY, organization);
        assert_eq!(engine.refused(op).await, 400, "a refused key");
    }
    engine.admit(DANA_KEY, &DANA);
    // The kind of a profile follows from its key, not from the device.
    let mut op = personal("Dana", DANA_KEY, Some(DANA_AT_ACME.organization));
    op["provider"] = COMPOSIO_PERSONAL.into();
    assert_eq!(engine.refused(op).await, 400);
    assert_eq!(engine.overview().await["profiles"], json!([]));
    assert_eq!(sealed(), 0, "no key is left behind");
    assert!(composio.resolved().is_empty(), "no project was created");

    // One key serves several organizations, beside a project's profile. The
    // only organization of a person needs no question.
    let work = DANA_AT_ACME.organization;
    let work = engine.add_personal("Dana at work", DANA_KEY, work).await;
    assert_eq!(composio.resolved(), [DANA_AT_ACME.organization]);
    let home = DANA_AT_HOME.organization;
    let pasted = format!(" {DANA_KEY}\n");
    let home = engine.add_personal("Dana at home", &pasted, home).await;
    let minji = engine.add_profile("Minji", MINJI_KEY).await;
    let project = engine.add_profile("Project", HOME_KEY).await;
    let resolved = [DANA_AT_ACME.organization, DANA_AT_HOME.organization];
    assert_eq!(composio.resolved(), resolved);
    let listed = |id: &str, name: &str, of: &str| json!({"id": id, "name": name, "provider": of});
    assert_eq!(
        engine.overview().await,
        json!({
            "enabled": true,
            "profiles": [
                listed(&work, "Dana at work", COMPOSIO_PERSONAL),
                listed(&home, "Dana at home", COMPOSIO_PERSONAL),
                listed(&minji, "Minji", COMPOSIO_PERSONAL),
                listed(&project, "Project", COMPOSIO),
            ],
            "accounts": [],
        })
    );
    assert_eq!(sealed(), 4);

    engine.assert_unanswered(&SCOPES);
    engine
        .assert_secret_free(&self::home(), &KEYS, &SCOPES)
        .await;
    engine
        .change(json!({"op": "remove_profile", "id": work}))
        .await;
    assert_eq!(sealed(), 3, "the key goes with its profile");
    assert!(engine.existing(&home).await.is_empty());
    engine.finish().await;
}

#[tokio::test]
async fn a_persons_profile_reaches_only_the_persons_own_connections() {
    isolated(
        "a_persons_profile_reaches_only_the_persons_own_connections",
        own_connections(),
    )
    .await;
}

async fn own_connections() {
    let engine = Engine::start().await;
    engine.accept(HOME_KEY, "home");
    engine.admit(DANA_KEY, &DANA);
    engine.admit(MINJI_KEY, &[MINJI_AT_ACME]);
    let assistant = engine.bot("Assistant").await;
    let ops = engine.bot("Ops").await;
    let composio = &engine.composio;
    let Membership {
        organization,
        project,
        user,
        ..
    } = DANA_AT_ACME;

    // Dana's own at Acme, more than a page of them.
    let work = composio.hold(project, user, "gmail", WORK);
    composio.update(&work, |work| {
        work.names_user = false;
        work.alias = Some("Work mail".to_owned());
    });
    let private = composio.hold(project, user, "gmail", HOME);
    let team = composio.hold(project, user, "github", "acme-bot");
    composio.update(&team, |team| team.shared = true);
    let expired = composio.hold(project, user, "gmail", "old@work.example");
    composio.set_status(&expired, "EXPIRED");
    // Those of others there, of Dana elsewhere, and of a project, whose
    // expired aliases croffle once made.
    let minji = MINJI_AT_ACME.user;
    let theirs = composio.hold(project, minji, "gmail", "minji@work.example");
    let unnamed = composio.hold(project, minji, "gmail", "minji@home.example");
    composio.update(&unnamed, |unnamed| unnamed.names_user = false);
    let theirs_shared = composio.hold(project, minji, "github", "minji-bot");
    composio.update(&theirs_shared, |theirs| theirs.shared = true);
    let at_home = composio.hold(DANA_AT_HOME.project, DANA_AT_HOME.user, "gmail", HOME);
    let alias = composio.hold("home", OWNERS[0], "gmail", "alias@home.example");
    composio.update(&alias, |alias| {
        alias.status = "EXPIRED";
        alias.alias = Some("croffle-0123456789abcdef".to_owned());
    });
    let held = composio.held();

    let acme = engine.add_personal("Acme", DANA_KEY, organization).await;
    let home = DANA_AT_HOME.organization;
    let home = engine.add_personal("Home", DANA_KEY, home).await;
    let minjis = engine.add_profile("Minji", MINJI_KEY).await;
    let developer = engine.add_profile("Project", HOME_KEY).await;
    let offered = engine.existing(&acme).await;
    assert_eq!(
        reasons(&offered),
        [
            (expired.clone(), Some("expired")),
            (team.clone(), None),
            (private.clone(), None),
            (work.clone(), None),
        ]
    );
    // Whose they are is known, and never asked for or told.
    for account in &offered {
        assert_eq!(account["needs_user_id"], false, "{account}");
    }
    assert_eq!(offered[3]["alias"], "Work mail");
    for (profile, expected) in [
        (&home, vec![(at_home.clone(), None)]),
        (
            &minjis,
            [&theirs_shared, &unnamed, &theirs]
                .map(|own| (own.clone(), None))
                .into(),
        ),
        (&developer, vec![(alias.clone(), Some("expired"))]),
    ] {
        assert_eq!(reasons(&engine.existing(profile).await), expected);
    }
    let overview = engine.overview().await;
    assert_eq!(overview["accounts"], json!([]), "nothing is granted");
    let list = json!({"op": "list"});
    let nothing = Ok(json!({"servers": []}));
    assert_eq!(engine.ask(assistant, &list).await, nothing);

    // Nothing else is added by its ID, whoever is said to own it.
    for (connection, app, identity) in [
        (&theirs, "gmail", "minji@work.example"),
        (&unnamed, "gmail", "minji@home.example"),
        (&theirs_shared, "github", "minji-bot"),
        (&at_home, "gmail", HOME),
        (&alias, "gmail", "alias@home.example"),
    ] {
        let used = json!({"id": connection, "app": app, "identity": identity});
        let op = import(&acme, &used, "Foreign", json!([assistant.bot]));
        assert_eq!(engine.refused(op.clone()).await, 400, "{connection}");
        for owner in [minji, DANA_AT_HOME.user, OWNERS[0]] {
            let mut op = op.clone();
            op["user_id"] = owner.into();
            assert_eq!(engine.refused(op).await, 400, "{connection} of {owner}");
        }
    }
    let mut forged = import(&acme, &offered[3], "Work", json!([assistant.bot]));
    forged["user_id"] = minji.into();
    assert_eq!(engine.refused(forged).await, 400);
    assert_eq!(engine.overview().await["accounts"], json!([]));
    assert!(composio.users(project).is_empty(), "no session was opened");

    let bots = json!([assistant.bot]);
    let work = import(&acme, &offered[3], "Work", bots.clone());
    let work = engine.reuse(work).await;
    let private = import(&acme, &offered[2], "Private", bots.clone());
    let private = engine.reuse(private).await;
    let team = import(&acme, &offered[1], "Team", json!([ops.bot]));
    let team = engine.reuse(team).await;
    assert_eq!(composio.held(), held, "no sign-in was started");
    assert_eq!(
        engine.account(&work.id).await,
        json!({
            "id": work.id, "profile_id": acme, "app": "gmail", "label": "Work",
            "identity": WORK, "status": CONNECTED, "bot_ids": bots, "confirm_bot_ids": [],
            "imported": true,
        })
    );

    // The bot of two accounts asks which, and then runs as that one alone.
    assert_eq!(
        engine.listed(assistant).await,
        [
            target("Gmail · Work", Some("required")),
            target("Gmail · Private", Some("required")),
        ]
    );
    let request = read(&private);
    let pending = engine.spawn(assistant, &request);
    let choice = engine.choice(assistant, "").await;
    assert_eq!(engine.choose(&choice, &[&private.id]).await, 200);
    pending.ended().await.expect("the selected account answers");
    assert_eq!(composio.runs(), [ran(&private, &request)]);
    assert_eq!(
        engine.ask(assistant, &send(&work)).await,
        Err(Fault::Conflict)
    );
    // Another bot has only its own, and no ID gives it more.
    let issue = call(&team.id, "GITHUB_CREATE_AN_ISSUE", &json!({"title": "x"}));
    engine.ask(ops, &issue).await.expect("runs unasked");
    assert_eq!(composio.runs(), [ran(&team, &issue)]);
    for foreign in [&work.id, &private.id, &theirs] {
        let refused = engine.ask(ops, &call(foreign, READ, &json!({}))).await;
        assert_eq!(refused, Err(Fault::Invalid), "{foreign}");
    }

    // Neither what a bot may read nor a result says whose they are, also
    // when Composio repeats it.
    let tools = json!({"op": "tools", "id": private.id});
    let request = send(&private);
    for note in [DANA_KEY, organization, project, user] {
        composio.set_note(&format!("sent with {note}"));
        for request in [&list, &tools, &request] {
            let answer = engine.ask(assistant, request).await.expect("an answer");
            let answer = answer.to_string();
            for hidden in [note, private.connection.as_str()] {
                assert!(!answer.contains(hidden), "{answer}");
            }
        }
        assert_eq!(composio.runs(), [ran(&private, &request)]);
    }
    composio.set_note("");

    // A sign-in made here is Dana's own there too, and is croffle's to
    // delete, unlike those that were there before.
    let apps = json!({"op": "apps", "profile_id": acme, "search": ""});
    assert_eq!(engine.change(apps).await["apps"][0]["slug"], "gmail");
    let helper = engine.bot("Helper").await;
    let bots = json!([helper.bot]);
    let new = "new@work.example";
    let own = engine.connect(&acme, new, "New", bots).await;
    let owner = (project.to_owned(), user.to_owned());
    assert_eq!(composio.owner(&own.connection), owner);
    engine.ask(helper, &send(&own)).await.expect("runs unasked");
    assert_eq!(composio.runs(), [ran(&own, &send(&own))]);
    let used = |connection: &str| (connection.to_owned(), Some("added"));
    assert_eq!(
        reasons(&engine.existing(&acme).await),
        [
            used(&own.connection),
            (expired, Some("expired")),
            used(&team.connection),
            used(&private.connection),
            used(&work.connection),
        ]
    );
    let revoke = |id: &str| json!({"op": "disconnect", "id": id, "revoke": true});
    let gone = json!({"revoked": false, "deleted": true});
    assert_eq!(engine.change(revoke(&own.id)).await, gone);
    assert_eq!(engine.account(&own.id).await, Value::Null);
    assert_eq!(engine.refused(revoke(&work.id)).await, 409);
    assert_eq!(composio.held(), held);

    assert_eq!(composio.users(project), [user], "every session is Dana's");
    engine.closed().await;
    engine.assert_unanswered(&OWNERS);
    engine.assert_unanswered(&SCOPES);
    engine
        .assert_secret_free(&self::home(), &KEYS, &[project])
        .await;
    engine.finish().await;
}

#[tokio::test]
async fn a_persons_key_is_replaced_only_by_one_of_the_same_person() {
    isolated(
        "a_persons_key_is_replaced_only_by_one_of_the_same_person",
        person_keys(),
    )
    .await;
}

async fn person_keys() {
    let engine = Engine::start().await;
    engine.accept(HOME_KEY, "home");
    engine.admit(DANA_KEY, &DANA);
    engine.admit(MINJI_KEY, &[MINJI_AT_ACME]);
    let assistant = engine.bot("Assistant").await;
    let composio = &engine.composio;
    let Membership { project, user, .. } = DANA_AT_ACME;
    // Minji could use the shared one as well.
    let team = composio.hold(project, user, "github", "acme-bot");
    composio.update(&team, |team| team.shared = true);
    let acme = DANA_AT_ACME.organization;
    let acme = engine.add_personal("Acme", DANA_KEY, acme).await;
    let home = DANA_AT_HOME.organization;
    let home = engine.add_personal("Home", DANA_KEY, home).await;
    let developer = engine.add_profile("Project", HOME_KEY).await;
    let [offered] = engine.existing(&acme).await.try_into().expect("one");
    let team = import(&acme, &offered, "Team", json!([assistant.bot]));
    let team = engine.reuse(team).await;
    let issue = call(&team.id, "GITHUB_CREATE_AN_ISSUE", &json!({"title": "x"}));
    let replace = |id: &str, key: &str| json!({"op": "replace_key", "id": id, "api_key": key});

    // What is stored for a profile is no key that a device could enter.
    let profile = registry::profile(engine.pool(), &acme).await;
    let stored =
        vault::read(engine.pool(), &profile.expect("the profile")).expect("the stored credential");
    let add = personal("Copy", &stored, None);
    for op in [add, replace(&acme, &stored), replace(&developer, &stored)] {
        assert_eq!(engine.refused(op).await, 400);
    }
    // Another person, also one of the same organization, is not Dana, with
    // or without accounts; nor does a profile change its kind.
    for profile in [&acme, &home] {
        assert_eq!(engine.refused(replace(profile, MINJI_KEY)).await, 409);
        assert_eq!(engine.refused(replace(profile, HOME_KEY)).await, 400);
    }
    assert_eq!(engine.refused(replace(&developer, DANA_KEY)).await, 400);
    // Neither is Dana's own new key good without the organization.
    engine.admit(NEW_DANA_KEY, &[DANA_AT_LAB]);
    assert_eq!(engine.refused(replace(&acme, NEW_DANA_KEY)).await, 409);
    composio.refuse(NEW_DANA_KEY);
    assert_eq!(engine.refused(replace(&acme, NEW_DANA_KEY)).await, 400);
    assert_eq!(sealed(), 3, "no refused key is left behind");
    engine.ask(assistant, &issue).await.expect("the old key");
    assert_eq!(composio.runs(), [ran(&team, &issue)]);

    engine.admit(NEW_DANA_KEY, &DANA);
    for profile in [&acme, &home] {
        engine.change(replace(profile, NEW_DANA_KEY)).await;
    }
    composio.refuse(DANA_KEY);
    assert_eq!(sealed(), 3, "the old keys are deleted");
    engine.ask(assistant, &issue).await.expect("the new key");
    assert_eq!(composio.runs(), [ran(&team, &issue)]);
    assert!(engine.existing(&home).await.is_empty());

    // A refused key is no revoked device, and marks no account.
    composio.refuse(NEW_DANA_KEY);
    let existing = json!({"op": "existing", "profile_id": acme});
    assert_eq!(engine.refused(existing).await, 403);
    assert!(engine.ask(assistant, &issue).await.is_err());
    assert_eq!(engine.account(&team.id).await["status"], CONNECTED);
    assert_eq!(composio.runs(), []);

    assert_eq!(composio.users(project), [user]);
    engine.assert_unanswered(&SCOPES);
    engine
        .assert_secret_free(&self::home(), &KEYS, &[DANA_AT_ACME.project])
        .await;
    engine.finish().await;
}

#[tokio::test]
async fn keys_stay_sealed_and_prove_their_project() {
    isolated("keys_stay_sealed_and_prove_their_project", keys()).await;
}

async fn keys() {
    let engine = Engine::start().await;
    engine.accept(HOME_KEY, "home");
    engine.accept(ACME_KEY, "acme");
    let assistant = engine.bot("Assistant").await;
    let add = json!({
        "op": "add_profile", "provider": "composio", "name": "Home", "api_key": HOME_KEY,
    });

    // A key is taken only from a paired device, and only when the provider
    // accepts it.
    let path = "/api/integrations";
    let (status, _) = engine
        .request("not-a-device", "localhost", path, Some(&add))
        .await;
    assert_eq!(status, 401);
    engine.composio.refuse(HOME_KEY);
    assert_eq!(engine.refused(add.clone()).await, 400);
    assert_eq!(engine.overview().await["profiles"], json!([]));
    assert_eq!(sealed(), 0, "no key is left behind");
    engine.accept(HOME_KEY, "home");
    let home = id(&engine.change(add.clone()).await);
    assert_eq!(engine.refused(add).await, 409, "the name is taken");
    assert_eq!(sealed(), 1);

    // A replacement has to read a connection the profile has.
    let replace = |key: &str| json!({"op": "replace_key", "id": home, "api_key": key});
    engine.accept(NEW_HOME_KEY, "home");
    assert_eq!(engine.refused(replace(NEW_HOME_KEY)).await, 409);
    let bots = json!([assistant.bot]);
    let started = engine.start_sign_in(&home, "gmail", None).await;
    let gmail = engine.connect(&home, HOME, "Personal", bots).await;
    assert_eq!(engine.refused(replace(ACME_KEY)).await, 409);
    let request = read(&gmail);
    engine.ask(assistant, &request).await.expect("the old key");
    engine.change(replace(NEW_HOME_KEY)).await;
    engine.composio.refuse(HOME_KEY);
    assert_eq!(sealed(), 1, "the old key is deleted");
    assert_eq!(engine.composio.runs(), [ran(&gmail, &request)]);

    // A result that repeats the key reaches the agent without it.
    engine
        .composio
        .set_note(&format!("x-api-key was {NEW_HOME_KEY}"));
    let answer = engine.ask(assistant, &request).await.expect("the new key");
    assert_eq!(answer["isError"], false);
    assert!(!answer.to_string().contains(NEW_HOME_KEY), "{answer}");
    assert_eq!(engine.composio.runs(), [ran(&gmail, &request)]);

    // A refused key is no revoked device, and marks no account.
    engine.composio.refuse(NEW_HOME_KEY);
    let apps = json!({"op": "apps", "profile_id": home, "search": ""});
    assert_eq!(engine.refused(apps).await, 403);
    assert!(engine.ask(assistant, &request).await.is_err());
    assert_eq!(engine.account(&gmail.id).await["status"], CONNECTED);
    engine.accept(NEW_HOME_KEY, "home");

    // A failed revocation leaves the account unusable but not forgotten.
    let revoke = json!({"op": "disconnect", "id": gmail.id, "revoke": true});
    engine.composio.set_stuck(true);
    let kept = json!({"revoked": false, "deleted": false});
    assert_eq!(engine.change(revoke.clone()).await, kept);
    let account = engine.account(&gmail.id).await;
    assert_eq!(account["status"], REVOCATION_FAILED);
    assert_eq!(account["bot_ids"], json!([]));
    assert_eq!(engine.ask(assistant, &request).await, Err(Fault::Invalid));
    let assign = json!({"op": "assign", "id": gmail.id, "bot_ids": [assistant.bot]});
    assert_eq!(engine.refused(assign).await, 409);
    engine.composio.set_stuck(false);
    let gone = json!({"revoked": true, "deleted": true});
    assert_eq!(engine.change(revoke).await, gone);
    assert_eq!(engine.account(&gmail.id).await, Value::Null);
    assert!(!engine.composio.has(&gmail.connection));
    assert_eq!(engine.composio.runs(), []);

    let link = started.url.rsplit('/').next().expect("a link token");
    engine
        .assert_secret_free(&self::home(), &KEYS, &[link])
        .await;
    engine
        .change(json!({"op": "remove_profile", "id": home}))
        .await;
    assert_eq!(sealed(), 0, "the key goes with its profile");
    engine.finish().await;
}

#[tokio::test]
async fn plain_http_on_another_host_takes_keys_and_starts_sign_ins() {
    isolated(
        "plain_http_on_another_host_takes_keys_and_starts_sign_ins",
        plain_http(),
    )
    .await;
}

async fn plain_http() {
    let engine = Engine::start().await;
    engine.accept(HOME_KEY, "home");
    engine.accept(NEW_HOME_KEY, "home");
    let assistant = engine.bot("Assistant").await;
    let key = engine.device.key.as_str();
    let empty = json!({"enabled": true, "profiles": [], "accounts": []});
    assert_eq!(engine.page(key, LAN_ORIGIN, None).await, (200, empty));

    // Still only a paired device, and only from the engine's own page.
    let add = json!({
        "op": "add_profile", "provider": "composio", "name": "Home", "api_key": HOME_KEY,
    });
    let other_scheme = LAN_ORIGIN.replacen("http:", "https:", 1);
    for (key, origin, expected) in [
        ("not-a-device", LAN_ORIGIN, 401),
        (key, "http://evil.example.com", 403),
        (key, other_scheme.as_str(), 403),
    ] {
        let (status, _) = engine.page(key, origin, Some(&add)).await;
        assert_eq!(status, expected, "{origin}");
    }
    assert_eq!(sealed(), 0);
    assert_eq!(engine.composio.requests(), 0);

    let change = async |op: Value| {
        let (status, answer) = engine.page(key, LAN_ORIGIN, Some(&op)).await;
        assert_eq!(status, 200, "{} {answer}", op["op"]);
        answer
    };
    let profile = id(&change(add).await);
    assert_eq!(sealed(), 1);

    let start = json!({"op": "start", "profile_id": profile, "app": "gmail"});
    let started = change(start).await;
    let url = started["url"].as_str().expect("a link");
    let attempt = started["attempt"].as_str().expect("an ID");
    let connection = Composio::behind(url);
    engine.composio.sign_in(&connection, Some(HOME));
    let polled = change(json!({"op": "poll", "attempt": attempt})).await;
    assert_eq!(
        (&polled["status"], &polled["identity"]),
        (&json!("ready"), &json!(HOME))
    );
    let bots = json!([assistant.bot]);
    let gmail = Gmail {
        id: id(&change(finish(attempt, "Personal", bots)).await),
        connection,
    };

    // The replacement is the one key left, and works.
    change(json!({"op": "replace_key", "id": profile, "api_key": NEW_HOME_KEY})).await;
    engine.composio.refuse(HOME_KEY);
    assert_eq!(sealed(), 1);
    let request = read(&gmail);
    engine.ask(assistant, &request).await.expect("the new key");
    assert_eq!(engine.composio.runs(), [ran(&gmail, &request)]);

    let link = url.rsplit('/').next().expect("a link token");
    engine.assert_secret_free(&home(), &KEYS, &[link]).await;
    engine.finish().await;
}

/// How many profile keys are stored.
fn sealed() -> usize {
    let dir = home().join("integrations");
    if dir.exists() { files(&dir).len() } else { 0 }
}

#[tokio::test]
async fn without_a_configured_key_integrations_use_a_generated_one() {
    isolated(
        "without_a_configured_key_integrations_use_a_generated_one",
        generated(),
    )
    .await;
}

async fn generated() {
    let engine = Engine::start().await;
    engine.accept(HOME_KEY, "home");
    let assistant = engine.bot("Assistant").await;
    assert_eq!(engine.overview().await["enabled"], true);
    let profile = engine.add_profile("Home", HOME_KEY).await;
    let bots = json!([assistant.bot]);
    let gmail = engine.connect(&profile, HOME, "Personal", bots).await;
    let request = read(&gmail);
    engine.ask(assistant, &request).await.expect("an answer");
    assert_eq!(engine.composio.runs(), [ran(&gmail, &request)]);

    // The generated key is beside the AI home and nowhere else.
    assert!(generated_key(&home()).is_some());
    engine.assert_secret_free(&home(), &KEYS, &[]).await;

    let sealed = files(&home().join("integrations"));
    assert_eq!(sealed.len(), 1);
    let owner = registry::profile(&engine.state.pool, &profile)
        .await
        .expect("profile");
    let original = Path::new(&sealed[0].0);
    isolated_vaults(&engine.state.pool, &owner, original);

    // An account whose sealed key is lost fails closed and stays connected.
    std::fs::remove_file(original).expect("lose the sealed key");
    let before = engine.composio.requests();
    let refused = engine.ask(assistant, &request).await;
    assert_eq!(refused, Err(Fault::Unavailable));
    assert_eq!(engine.account(&gmail.id).await["status"], CONNECTED);
    assert_eq!(engine.composio.requests(), before);
    engine.finish().await;
}

/// Even identical provider, profile and generation IDs cannot cause a
/// cross-workspace overwrite or make a misplaced sealed file readable.
fn isolated_vaults(primary: &sqlx::PgPool, profile: &Profile, original: &Path) {
    let [(one, first), (two, second)] = ['1', '2'].map(|digit| {
        let id = digit.to_string().repeat(32);
        let name = format!("croffle_user_{id}");
        let options = primary.connect_options().as_ref().clone().database(&name);
        let file = home()
            .join(format!("user-{id}"))
            .join(vault::DIR)
            .join(&profile.generation);
        (crate::db::connect_lazy(options), file)
    });
    vault::write(&one, profile, ACME_KEY).expect("seal for one");
    vault::write(&two, profile, NEW_HOME_KEY).expect("seal for two");
    assert!(vault::read(primary, profile).expect("primary").as_str() == HOME_KEY);
    assert!(vault::read(&one, profile).expect("one").as_str() == ACME_KEY);
    assert!(vault::read(&two, profile).expect("two").as_str() == NEW_HOME_KEY);
    for misplaced in [original, first.as_path()] {
        std::fs::copy(misplaced, &second).expect("misplace a sealed file");
        assert!(matches!(
            vault::read(&two, profile),
            Err(Fault::Unavailable)
        ));
    }
}

#[tokio::test]
async fn without_a_sealing_key_integrations_are_off() {
    isolated("without_a_sealing_key_integrations_are_off", unsealed()).await;
}

async fn unsealed() {
    // The real engine never serves without its keys; one that did could do
    // nothing.
    let engine = Engine::serving(Database::create().await).await;
    engine.accept(HOME_KEY, "home");
    let assistant = engine.bot("Assistant").await;
    assert_eq!(engine.overview().await["enabled"], false);
    let add = json!({
        "op": "add_profile", "provider": "composio", "name": "Home", "api_key": HOME_KEY,
    });
    assert_eq!(engine.refused(add).await, 503);

    // An account that is already stored fails closed.
    let (pool, device) = (engine.pool(), engine.device.id);
    let profile = Profile::new("Home", COMPOSIO).expect("a profile");
    let stored = registry::add_profile(pool, device, &profile).await;
    assert_eq!(stored, Ok(()));
    let new = gmail("Personal", HOME, "ca_1", Some(vec![assistant.bot]));
    let account = registry::add_account(pool, device, &profile, new)
        .await
        .expect("an account");
    let refused = engine
        .ask(assistant, &call(&account, READ, &json!({})))
        .await;
    assert_eq!(refused, Err(Fault::Unavailable));
    assert_eq!(engine.account(&account).await["status"], CONNECTED);
    assert_eq!(engine.composio.requests(), 0);
    engine.assert_secret_free(&home(), &KEYS, &[]).await;
    engine.finish().await;
}

// The registry's own rules, without a provider or a key.

fn gmail<'a>(
    label: &'a str,
    identity: &'a str,
    connection_id: &'a str,
    bot_ids: Option<Vec<i64>>,
) -> NewAccount<'a> {
    NewAccount {
        app: "gmail",
        label,
        identity: Some(identity),
        connection_id,
        bot_ids,
        import_user_id: None,
    }
}

/// A database with a paired device and `profiles`.
async fn registry_of<const N: usize>(names: [&str; N]) -> (Database, i64, [Profile; N]) {
    let database = Database::create().await;
    let device = pair(&database.pool).await.id;
    let profiles = names.map(|name| Profile::new(name, COMPOSIO).expect("a profile"));
    for profile in &profiles {
        let added = registry::add_profile(&database.pool, device, profile).await;
        assert_eq!(added, Ok(()));
    }
    (database, device, profiles)
}

async fn add_bot(database: &Database, device: i64, name: &str) -> i64 {
    sqlx::query_scalar("INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id")
        .bind(name)
        .bind(device)
        .fetch_one(&database.pool)
        .await
        .expect("add a bot")
}

/// How many changes were announced so far.
async fn announced(database: &Database) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events \
         WHERE kind = 'settings_changed' AND text = 'integrations'",
    )
    .fetch_one(&database.pool)
    .await
    .expect("count events")
}

async fn stored(database: &Database, id: &str) -> Target {
    registry::target(&database.pool, id)
        .await
        .expect("a stored account")
}

#[tokio::test]
async fn changes_based_on_an_old_reading_are_refused() {
    let (database, device, [home, acme]) = registry_of(["Home", "Acme"]).await;
    let pool = &database.pool;
    let bot = add_bot(&database, device, "Assistant").await;
    let new = gmail("Personal", HOME, "ca_1", Some(vec![bot]));
    let id = registry::add_account(pool, device, &home, new)
        .await
        .expect("an account");
    let imported = NewAccount {
        import_user_id: Some(OWNERS[0]),
        ..gmail("Other", WORK, "ca_1", None)
    };
    for (profile, taken) in [
        (&acme, gmail("PERSONAL", WORK, "ca_2", None)),
        (&home, gmail("Other", HOME, "ca_2", None)),
        (&home, gmail("Other", WORK, "ca_1", None)),
        (&acme, imported),
    ] {
        let refused = registry::add_account(pool, device, profile, taken).await;
        assert_eq!(refused, Err(Fault::Conflict));
    }

    let before = stored(&database, &id).await;
    let events = announced(&database).await;
    // The same bots are no change; taking and giving them back is one.
    let assign = async |bots| registry::assign(pool, device, &id, Some(bots)).await;
    assert_eq!(assign(vec![bot]).await, Ok(()));
    assert_eq!(stored(&database, &id).await, before);
    assert_eq!(announced(&database).await, events);
    assert_eq!(assign(vec![]).await, Ok(()));
    assert_eq!(assign(vec![bot]).await, Ok(()));
    assert_eq!(announced(&database).await, events + 2);
    let assigned = stored(&database, &id).await;
    assert_ne!(assigned.account.generation, before.account.generation);
    assert_eq!(assigned.profile, before.profile);

    let next = registry::new_generation().expect("a generation");
    let replaced = registry::replace_key(pool, device, &home, &next).await;
    assert_eq!(replaced, Ok(()));
    let after = stored(&database, &id).await;
    let events = announced(&database).await;
    let conflict = Err(Fault::Conflict);
    assert_eq!(
        registry::replace_key(pool, device, &home, &next).await,
        conflict
    );
    let late = gmail("Late", WORK, "ca_3", None);
    assert!(
        registry::add_account(pool, device, &home, late)
            .await
            .is_err_and(|fault| fault == Fault::Conflict)
    );
    for old in [&before, &assigned] {
        let reconnected = registry::reconnect(pool, device, old, "ca_4", HOME).await;
        assert_eq!(reconnected, conflict);
        assert_eq!(registry::disconnecting(pool, device, old).await, conflict);
        assert_eq!(registry::mark_reconnect(pool, device, old).await, Ok(()));
    }
    assert_eq!(stored(&database, &id).await, after);
    assert_eq!(announced(&database).await, events);

    // The current reading is marked once, and reconnected as itself only.
    for _ in 0..2 {
        assert_eq!(registry::mark_reconnect(pool, device, &after).await, Ok(()));
    }
    assert_eq!(announced(&database).await, events + 1);
    let marked = stored(&database, &id).await;
    assert_eq!(marked.account.status, RECONNECT);
    let other = registry::reconnect(pool, device, &marked, "ca_4", WORK).await;
    assert_eq!(other, conflict);
    let same = registry::reconnect(pool, device, &marked, "ca_4", HOME).await;
    assert_eq!(same, Ok(()));
    let renewed = stored(&database, &id).await.account;
    assert_ne!(renewed.generation, marked.account.generation);
    let expected = Account {
        status: CONNECTED.to_owned(),
        connection_id: "ca_4".to_owned(),
        generation: renewed.generation.clone(),
        ..marked.account
    };
    assert_eq!(renewed, expected);
    database.remove().await;
}

#[tokio::test]
async fn every_way_to_lose_an_account_leaves_the_last_unconfirmed() {
    let (database, device, [home, acme]) = registry_of(["Home", "Acme"]).await;
    let pool = &database.pool;
    let bot = add_bot(&database, device, "Assistant").await;
    let new = gmail("Personal", HOME, "ca_1", None);
    let kept = registry::add_account(pool, device, &home, new)
        .await
        .expect("an account");
    let due = async || stored(&database, &kept).await.account.confirm_bot_ids;

    for way in ["unassigned", "removed", "revoked", "profile removed"] {
        let new = gmail("Work", WORK, "ca_2", Some(vec![bot]));
        let lost = registry::add_account(pool, device, &acme, new)
            .await
            .expect("an account");
        assert!(due().await.is_empty(), "{way}: two are left to choose from");
        let confirmed = registry::confirm(pool, device, &kept, bot).await;
        assert_eq!(confirmed, Err(Fault::Conflict), "{way}");
        match way {
            "unassigned" => {
                let done = registry::assign(pool, device, &lost, Some(vec![])).await;
                assert_eq!(done, Ok(()));
            }
            "revoked" => {
                let target = stored(&database, &lost).await;
                let done = registry::disconnecting(pool, device, &target).await;
                assert_eq!(done, Ok(()));
                // Only its removal is left, which may be tried again.
                let target = stored(&database, &lost).await;
                assert_eq!(target.account.status, REVOCATION_FAILED);
                let again = registry::disconnecting(pool, device, &target).await;
                assert_eq!(again, Ok(()));
                let conflict = Err(Fault::Conflict);
                let assigned = registry::assign(pool, device, &lost, None).await;
                assert_eq!(assigned, conflict);
                let renamed = registry::rename(pool, device, &lost, "Old").await;
                assert_eq!(renamed, conflict);
                let back = registry::reconnect(pool, device, &target, "ca_3", WORK).await;
                assert_eq!(back, conflict);
            }
            "removed" => {}
            _ => {
                let done = registry::remove_profile(pool, device, &acme.id).await;
                assert_eq!(done, Ok(acme.generation.clone()));
            }
        }
        if way != "profile removed" {
            let done = registry::remove_account(pool, device, &lost).await;
            assert_eq!(done, Ok(()));
        }
        assert_eq!(due().await, [bot], "{way}");
        // A later bot never had the lost account.
        add_bot(&database, device, way).await;
        assert_eq!(due().await, [bot], "{way}");
        let events = announced(&database).await;
        for _ in 0..2 {
            let confirmed = registry::confirm(pool, device, &kept, bot).await;
            assert_eq!(confirmed, Ok(()), "{way}");
        }
        assert!(due().await.is_empty(), "{way}");
        assert_eq!(announced(&database).await, events + 1, "{way}");
    }
    database.remove().await;
}

#[tokio::test]
async fn concurrent_additions_keep_the_limits() {
    let (database, device, [home]) = registry_of(["Home"]).await;
    let pool = &database.pool;
    let added = (0..20).map(|n| async move {
        let profile = Profile::new(&format!("Profile {n}"), COMPOSIO).expect("a profile");
        registry::add_profile(pool, device, &profile).await
    });
    let added = futures_util::future::join_all(added).await;
    assert_eq!(added.iter().filter(|added| added.is_ok()).count(), 15);
    assert!(
        added
            .iter()
            .flat_map(|added| added.err())
            .all(|fault| fault == Fault::Limited)
    );

    let home = &home;
    let added = (0..70).map(|n| async move {
        let (label, user) = (format!("Label {n}"), format!("user{n}@home.example"));
        let connection = format!("ca_{n}");
        let new = gmail(&label, &user, &connection, Some(vec![]));
        registry::add_account(pool, device, home, new).await
    });
    let added = futures_util::future::join_all(added).await;
    assert_eq!(added.iter().filter(|added| added.is_ok()).count(), 64);
    let mut refused = added.into_iter().filter_map(Result::err);
    assert!(refused.all(|fault| fault == Fault::Limited));
    let (profiles, accounts) = registry::overview(pool).await.expect("an overview");
    assert_eq!((profiles.len(), accounts.len()), (16, 64));
    database.remove().await;
}
