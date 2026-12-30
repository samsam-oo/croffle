//! Use the actual engine binary for local readers: the isolated provider worker
//! re-execs its host, which cannot be a libtest harness. A node reader also
//! works with the in-process browser fixture.

use super::super::{manage_tools::caused, nodes_tools::assign};
use super::*;
use crate::support::engine::EngineProcess;
use croffle_engine::ingress::PROXY_KEY;
use croffle_engine::node_wire::{MCP, VAULT_HEADER};
use serde::Serialize;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

#[path = "dashlane.rs"]
mod dashlane;
#[path = "logins.rs"]
mod logins;
#[path = "mcp_logins.rs"]
mod mcp_logins;

pub(super) const PROXY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const TEAM: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
const LOGIN: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";
const SECOND_LOGIN: &str = "cccccccccccccccccccccccccc";
pub(super) const FIRST_USER: &str = "first@example.test";
const SECOND_USER: &str = "second@example.test";
pub(super) const LIVE_METADATA: [&str; 11] = [
    dashlane::UUID,
    "Fixture Personal",
    TEAM,
    LOGIN,
    SECOND_LOGIN,
    FIRST_USER,
    SECOND_USER,
    "Fixture Team",
    "Fixture Login",
    "Fixture Code",
    "fiXTure loG",
];
const OP: &str = r#"#!/bin/sh
set -eu
# Listed ahead whenever a connection is saved or Vault is unlocked.
[ "$*" != 'item list --categories Login --format=json' ] || { echo '[]'; exit 0; }
echo x >> "$0.calls"
[ "$OP_SERVICE_ACCOUNT_TOKEN" = test-only-provider-token ] || exit 1
echo "$OP_SERVICE_ACCOUNT_TOKEN" >&2
case "$*" in
  'vault list --format=json')
    echo '[{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa","name":"Fixture Team","description":"test-only-disposable-value"}]' ;;
  'item list --vault aaaaaaaaaaaaaaaaaaaaaaaaaa --format=json')
    echo '[{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbb","vault":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa"},"title":"Fixture Login","category":"LOGIN","version":7,"additional_information":"test-only-retained-value","fields":[
      {"id":"username","type":"STRING","purpose":"USERNAME","value":"first@example.test"},
      {"id":"password","type":"CONCEALED","purpose":"PASSWORD","value":"test-only-disposable-value"}
    ]}]' ;;
  'item get bbbbbbbbbbbbbbbbbbbbbbbbbb --vault aaaaaaaaaaaaaaaaaaaaaaaaaa --format=json')
    echo '{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbb","vault":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa"},"title":"Fixture Login","category":"LOGIN","version":7,"fields":[
      {"id":"username","label":"Username","type":"STRING","purpose":"USERNAME","value":"first@example.test"},
      {"id":"password","label":"password","type":"CONCEALED","purpose":"PASSWORD","value":"test-only-retained-value","reference":"op://example-vault/example-login/example-password"}
    ]}' ;;
  *) echo test-only-disposable-value; exit 1 ;;
esac
"#;

pub(super) async fn assert_unlogged(pool: &PgPool, logs: &[String]) {
    let mut private = Vec::with_capacity(PRIVATE.len() + LIVE_METADATA.len());
    private.extend(PRIVATE);
    private.extend(LIVE_METADATA);
    crate::fakes::assert_no_secret(pool, logs, &private).await;
}

pub(super) fn ingress() -> IngressPolicy {
    IngressPolicy::from_lookup(|name| (name == PROXY_KEY).then(|| PROXY.into()))
        .expect("trusted proxy")
}

const HAS_DCLI: bool = cfg!(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
));

struct Catalog {
    engine: EngineProcess,
    db: TestDb,
    pool: PgPool,
    device: Device,
    bot: i64,
    dir: tempfile::TempDir,
}

impl Catalog {
    async fn start() -> Self {
        let dir = tempfile::tempdir().expect("provider directory");
        let op = dir.path().join("op");
        fs::write(&op, OP).expect("fake op");
        fs::set_permissions(&op, fs::Permissions::from_mode(0o700)).expect("executable");
        let mut providers = vec![
            json!({"kind":"op","program":op}),
            json!({"kind":"bws","program":op}),
        ];
        if HAS_DCLI {
            let dcli = dir.path().join("dcli");
            fs::write(&dcli, dashlane::DCLI).expect("fake dcli");
            fs::set_permissions(&dcli, fs::Permissions::from_mode(0o700)).expect("executable");
            providers.push(json!({"kind":"dcli","program":dcli}));
        }
        let providers = Value::Array(providers).to_string();
        let db = TestDb::create().await;
        let (url, _) = db.url_with_password();
        let engine = EngineProcess::start(
            &url,
            &[
                (PROXY_KEY, PROXY),
                ("CROFFLE_MANAGED_VAULT_CLI", "1"),
                ("CROFFLE_VAULT_PROVIDERS", &providers),
            ],
        )
        .await;
        let pool = db.pool().await;
        let paired = pair(&pool, Kind::Device, 1).await;
        let device = Device::authenticated(engine.addr, paired.id, paired.key).await;
        let bot = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('Catalog', $1) RETURNING id",
        )
        .bind(device.number)
        .fetch_one(&pool)
        .await
        .expect("bot");
        Self {
            engine,
            db,
            pool,
            device,
            bot,
            dir,
        }
    }

    async fn finish(self) {
        let (output, logs) = self.engine.stop().await;
        private_free(&String::from_utf8_lossy(&output.stderr));
        assert!(output.status.success() && output.stderr.is_empty());
        assert_unlogged(&self.pool, &logs).await;
        accounts::finish_databases(self.db, self.pool).await;
    }

    async fn request(&self, body: Option<&Value>) -> RawResponse {
        let response = if let Some(body) = body {
            self.device.write(VAULT, body).await
        } else {
            self.device.read(VAULT).await
        };
        private_free(&response.body);
        response.assert_security_headers();
        response
    }

    async fn post(&self, body: &Value) -> Value {
        accounts::parsed(self.request(Some(body)).await, 200)
    }

    async fn rejected(&self, body: &Value, status: u16) {
        assert_eq!(self.request(Some(body)).await.status, status);
    }

    async fn save(&self, kind: &str, node: Option<i64>) -> Value {
        let overview = self.post(&save_provider(kind, node, self.bot)).await;
        overview["providers"]
            .as_array()
            .expect("providers")
            .iter()
            .find(|p| p["kind"] == kind)
            .expect("saved provider")
            .clone()
    }
}

fn save_provider(kind: &str, node: Option<i64>, bot: i64) -> Value {
    let (label, token) = match kind {
        "op" => ("Service account token", TOKEN),
        "dcli" => ("Service device keys", DEVICE_KEYS),
        "bws" => ("Access token", TOKEN),
        _ => panic!("unknown test reader"),
    };
    json!({"op":"save_provider","epoch":0,"provider":{
        "id":"","name":kind,"kind":kind,"node":node,"bots":[bot],
        "fields":[{"id":"token","label":label,"kind":"api_key"}]
    },"values":{"token":token}})
}

fn browse(provider: &Value, action: Value) -> Value {
    json!({"op":"browse_provider","id":provider["id"],"epoch":0,"browse":action})
}

#[tokio::test]
async fn explicit_engine_readers_stay_in_the_original_workspace() {
    let client = Catalog::start().await;
    let member = client.device.invite("bob").await;
    member.bot("Personal").await;
    let bot = member.get("/api/bots").await[0]["id"]
        .as_i64()
        .expect("member bot");
    let original = client.device.get(VAULT).await;
    let available = original["available"].as_array().expect("engine readers");
    for kind in ["op", "bws"].into_iter().chain(HAS_DCLI.then_some("dcli")) {
        assert!(available.iter().any(|reader| reader["kind"] == kind));
        let saved = client.save(kind, None).await;

        // A valid local bot and a known setup schema do not authorize the
        // operator's program, even with managed discovery enabled.
        member
            .write(VAULT, &save_provider(kind, None, bot))
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
        if kind != "bws" {
            member
                .write(VAULT, &browse(&saved, json!({"action":"test"})))
                .await
                .assert_json(409, r#"{"error":"conflict"}"#);
        }
    }
    let overview = member.get(VAULT).await;
    assert_eq!(overview["available"], json!([]));
    assert_eq!(overview["providers"], json!([]));
    assert_eq!(overview["provider_states"], json!({}));
    assert!(!client.dir.path().join("op.calls").exists());
    client.finish().await;
}

#[tokio::test]
async fn paired_browsing_projects_only_metadata_and_never_imports() {
    let client = Catalog::start().await;
    let provider = client.save("op", None).await;
    let other = client.save("bws", None).await;
    let calls = client.dir.path().join("op.calls");
    let vaults = browse(&provider, json!({"action":"vaults"}));
    client
        .rejected(&browse(&other, json!({"action":"test"})), 400)
        .await;
    let mut invalid_id = vaults.clone();
    invalid_id["id"] = json!("");
    client.rejected(&invalid_id, 400).await;
    for invalid in [
        json!({"action":"test","config":{"token":ONCE}}),
        json!({"action":"logins","origin":SITE}),
        json!({"action":"other_logins","origin":SITE}),
        json!({"action":"items","vault":"--help"}),
        json!({"action":"fields","vault":TEAM,"item":LOGIN,"program":"op"}),
    ] {
        client.rejected(&browse(&provider, invalid), 400).await;
    }
    assert!(!calls.exists());
    assert_eq!(
        client
            .post(&browse(&provider, json!({"action":"test"})))
            .await,
        json!({"entries":[]})
    );
    assert_eq!(
        client.post(&vaults).await,
        json!({"entries":[{"id":TEAM,"label":"Fixture Team"}]})
    );
    assert_eq!(
        client
            .post(&browse(&provider, json!({"action":"items","vault":TEAM})))
            .await,
        json!({"entries":[{
            "id":LOGIN,"label":"Fixture Login","username":FIRST_USER,
            "version":7,"website_editable":true
        }]})
    );
    let fields = browse(
        &provider,
        json!({"action":"fields","vault":TEAM,"item":LOGIN}),
    );
    assert_eq!(
        client.post(&fields).await,
        json!({"entries":[
            {"id":"username","label":"Username","kind":"text","editable":true},
            {"id":"password","label":"password","kind":"password","editable":true}
        ]})
    );
    let overview = accounts::parsed(client.request(None).await, 200);
    assert_eq!(overview["items"], json!([]));
    assert_eq!(
        overview["provider_states"][provider["id"].as_str().expect("revision")],
        "ready"
    );

    // A real nonzero provider exit must not return its stdout or stderr.
    let missing = browse(&provider, json!({"action":"items","vault":LOGIN}));
    client
        .request(Some(&missing))
        .await
        .assert_json(503, r#"{"error":"unavailable"}"#);
    let locked = client.post(&json!({"op":"lock"})).await;
    let mut current = vaults.clone();
    current["epoch"] = locked["epoch"].clone();
    client.rejected(&current, 409).await;
    client
        .post(&json!({"op":"unlock","epoch":locked["epoch"]}))
        .await;
    client.rejected(&vaults, 409).await;
    assert_eq!(
        fs::read_to_string(calls)
            .expect("provider calls")
            .lines()
            .count(),
        5
    );
    client.finish().await;
}

async fn wait_for_reader(node: i64, online: bool, read: impl AsyncFn() -> Value) -> Value {
    tokio::time::timeout(WAIT, async {
        loop {
            let overview = read().await;
            let available = overview["available"].as_array().expect("catalog");
            if available.iter().any(|p| p["node"] == node) == online {
                return overview;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("reader availability changed")
}

async fn connect(pool: &PgPool, addr: SocketAddr) -> (i64, Node) {
    let node = pair(pool, Kind::Node, 2).await;
    nodes::grant(pool, node.id, MCP).await.expect("grant MCP");
    let mut upgrade = format!("ws://{addr}/node")
        .into_client_request()
        .expect("upgrade");
    let headers = upgrade.headers_mut();
    headers.insert("x-croffle-proxy-key", PROXY.parse().expect("proof"));
    headers.insert("x-forwarded-for", "127.0.0.2".parse().expect("address"));
    headers.insert("x-forwarded-proto", "https".parse().expect("protocol"));
    let (ws, response) = connect_async(upgrade).await.expect("trusted proxy");
    assert_eq!(response.headers()[VAULT_HEADER], "1");
    let mut link = Node(ws);
    link.send(Frame {
        kind: "auth".into(),
        text: node.key,
        scopes: MCP,
        ..Frame::default()
    })
    .await;
    assert_eq!(link.next().await.kind, "ready");
    let schemas = json!([
        {"kind":"op","fields":[{"id":"token","label":"Service account token","kind":"api_key"}]},
        {"kind":"dcli","fields":[{"id":"token","label":"Service device keys","kind":"api_key"}]}
    ]);
    link.send(Frame {
        kind: "vault_catalog".into(),
        data: schemas.to_string().into_bytes(),
        ..Frame::default()
    })
    .await;
    (node.id, link)
}

async fn reply(
    link: &mut Node,
    action: &Value,
    listing: &Value,
    before_reply: impl Future<Output = ()>,
) {
    answer(
        link,
        json!({"kind":"op","config":{"token":TOKEN},"browse":action}),
        listing.to_string().into_bytes(),
        before_reply,
    )
    .await;
}

/// The list of all logins, asked for ahead and by a form for any site.
async fn names(link: &mut Node, rows: &Value) {
    reply(link, &json!({"action":"all_logins"}), rows, async {}).await;
}

fn none() -> Value {
    json!({"entries":[]})
}

/// Rows as that list has them, with their site.
fn on_site(rows: &Value) -> Value {
    let mut rows = rows.clone();
    for row in rows["entries"].as_array_mut().expect("rows") {
        row["sites"] = json!([SITE]);
    }
    rows
}

/// Usernames of listed logins that came without one. Null: there is none.
async fn usernames(link: &mut Node, told: &[(&str, Value)]) {
    let ids: Vec<_> = told.iter().map(|(id, _)| *id).collect();
    let rows: Vec<_> = told
        .iter()
        .map(|(id, username)| {
            let mut row = json!({"id":id,"label":"Username"});
            if !username.is_null() {
                row["username"] = username.clone();
            }
            row
        })
        .collect();
    let action = json!({"action":"usernames","logins":ids});
    reply(link, &action, &json!({"entries":rows}), async {}).await;
}

pub(super) async fn answer(
    link: &mut Node,
    expected: Value,
    data: Vec<u8>,
    before_reply: impl Future<Output = ()>,
) {
    let frame = link.next().await;
    assert_eq!(frame.kind, "vault");
    let request: Value = serde_json::from_slice(&frame.data).expect("private request");
    assert!(request == expected);
    before_reply.await;
    link.send(Frame {
        kind: "vault_result".into(),
        id: frame.id,
        data,
        ..Frame::default()
    })
    .await;
}

#[tokio::test]
async fn node_browsing_rejects_excess_data_and_revoked_authority() {
    let client = Catalog::start().await;
    let (node, mut link) = connect(&client.pool, client.engine.addr).await;
    let read = async || accounts::parsed(client.request(None).await, 200);
    wait_for_reader(node, true, read).await;
    let provider = client.save("op", Some(node)).await;
    names(&mut link, &none()).await;
    let action = json!({"action":"vaults"});
    let body = browse(&provider, action.clone());
    let listing = json!({"entries":[{"id":TEAM,"label":"Fixture Team"}]});
    let (received, ()) = tokio::join!(
        client.post(&body),
        reply(&mut link, &action, &listing, async {})
    );
    assert_eq!(received, listing);

    let mut excess = listing.clone();
    excess["entries"][0]["value"] = json!(SAVED);
    let (response, ()) = tokio::join!(
        client.request(Some(&body)),
        reply(&mut link, &action, &excess, async {})
    );
    response.assert_json(503, r#"{"error":"unavailable"}"#);

    let revoke = async {
        let mut edit = json!({"op":"save_provider","epoch":0,"provider":provider,"values":{}});
        edit["provider"]["bots"] = json!([]);
        let changed = client.post(&edit).await;
        let denied = browse(&changed["providers"][0], json!({"action":"vaults"}));
        client.rejected(&denied, 403).await;
    };
    let (response, ()) = tokio::join!(
        client.request(Some(&body)),
        reply(&mut link, &action, &listing, revoke)
    );
    response.assert_json(409, r#"{"error":"conflict"}"#);
    client.rejected(&body, 409).await;
    drop(link);
    let overview = wait_for_reader(node, false, read).await;
    let offline = browse(&overview["providers"][0], json!({"action":"vaults"}));
    client.rejected(&offline, 503).await;
    assert!(!client.dir.path().join("op.calls").exists());
    client.finish().await;
}

#[tokio::test]
async fn paired_edit_requires_current_authority_and_private_node_confirmation() {
    let client = Catalog::start().await;
    let (node, mut link) = connect(&client.pool, client.engine.addr).await;
    wait_for_reader(node, true, async || client.device.get(VAULT).await).await;
    let provider = client.save("op", Some(node)).await;
    names(&mut link, &none()).await;
    let other = client.save("dcli", Some(node)).await;
    let edit = json!({
        "vault":TEAM,"item":LOGIN,"version":7,"no_passkey":true,
        "title":"Fixture Login","website":SITE,
        "values":{"username":FIRST_USER,"password":SAVED,"section/field":ONCE}
    });
    let mut body = json!({"op":"edit_provider_item","id":provider["id"],"epoch":0,"edit":edit});
    let mut wrong = body.clone();
    wrong["id"] = other["id"].clone();
    client.rejected(&wrong, 400).await;
    let mut missing = body.clone();
    missing["edit"]
        .as_object_mut()
        .expect("edit")
        .remove("no_passkey");
    client.rejected(&missing, 400).await;
    for (field, value) in [
        ("no_passkey", json!(false)),
        ("vault", json!("--help")),
        ("item", json!("Fixture Login")),
        ("version", json!(0)),
        ("website", json!("https://example.test/?secret=private")),
    ] {
        let mut invalid = body.clone();
        invalid["edit"][field] = value;
        client.rejected(&invalid, 400).await;
    }

    let locked = client.post(&json!({"op":"lock"})).await;
    body["epoch"] = locked["epoch"].clone();
    client.rejected(&body, 409).await;
    let unlocked = client
        .post(&json!({"op":"unlock","epoch":locked["epoch"]}))
        .await;
    names(&mut link, &none()).await;
    client.rejected(&body, 409).await;
    body["epoch"] = unlocked["epoch"].clone();
    let mut rename = json!({
        "op":"save_provider","epoch":body["epoch"],"provider":provider,"values":{}
    });
    rename["provider"]["name"] = json!("Renamed");
    let changed = client.post(&rename).await;
    names(&mut link, &none()).await;
    client.rejected(&body, 409).await;
    let current = changed["providers"]
        .as_array()
        .expect("providers")
        .iter()
        .find(|p| p["kind"] == "op")
        .expect("renamed provider");
    body["id"] = current["id"].clone();

    // No rejection above should queue a write. Even a nonempty response is
    // not confirmation unless it is the exact private success marker.
    let expected = json!({"kind":"op","config":{"token":TOKEN},"edit":edit});
    let (response, ()) = tokio::join!(
        client.request(Some(&body)),
        answer(
            &mut link,
            expected.clone(),
            SAVED.as_bytes().to_vec(),
            async {}
        )
    );
    response.assert_json(503, r#"{"error":"unavailable"}"#);
    let (overview, ()) = tokio::join!(
        client.post(&body),
        answer(&mut link, expected, b"edited".to_vec(), async {})
    );
    let text = overview.to_string();
    assert!(!text.contains(FIRST_USER) && !text.contains("Fixture Login") && !text.contains(SITE));
    assert_eq!(overview, accounts::parsed(client.request(None).await, 200));
    assert_eq!(overview["items"], json!([]));
    assert_eq!(overview["providers"], changed["providers"]);
    assert!(!client.dir.path().join("op.calls").exists());
    client.finish().await;
}

/// `bots` as the API takes them: a list, or null for every bot.
pub(super) async fn reader(setup: &Setup, bots: impl Serialize) -> (i64, Node, Value) {
    let (node, mut link) = connect(setup.pool(), setup.harness.addr()).await;
    wait_for_reader(node, true, async || device(setup, VAULT, None).await).await;
    let create = json!({"op":"save_provider", "epoch":0, "provider":{
        "id":"", "name":"Work", "kind":"op", "node":node, "bots":bots,
        "fields":[{"id":"token", "label":"Service account token", "kind":"api_key"}]
    }, "values":{"token":TOKEN}});
    let overview = device(setup, VAULT, Some(&create)).await;
    assert_eq!(overview["items"], json!([]));
    names(&mut link, &none()).await;
    (node, link, overview["providers"][0].clone())
}

async fn lookup(setup: &Setup, mut args: Value) -> Result<Value, Fault> {
    args["op"] = json!("catalog");
    let text = setup.execute(&format!("/secrets {args}")).await?;
    private_free(&text);
    Ok(serde_json::from_str(&text).expect("catalog page"))
}

async fn page(
    setup: &Setup,
    link: &mut Node,
    args: Value,
    action: &Value,
    listing: &Value,
) -> Value {
    let (result, ()) = tokio::join!(lookup(setup, args), reply(link, action, listing, async {}));
    result.expect("private catalog lookup")
}

#[tokio::test]
async fn a_new_connection_serves_live_metadata_without_saved_items() {
    isolated(
        "catalog::a_new_connection_serves_live_metadata_without_saved_items",
        async |setup| {
            let (_, mut link, provider) = reader(setup, &[setup.bot]).await;
            let id = &provider["id"];
            let bitwarden = json!({"op":"save_provider", "epoch":0, "provider":{
                "id":"", "name":"Other", "kind":"bws", "node":null, "bots":[setup.bot],
                "fields":[{"id":"token", "label":"Access token", "kind":"api_key"}]
            }, "values":{"token":TOKEN}});
            device(setup, VAULT, Some(&bitwarden)).await;
            assert_eq!(
                lookup(setup, json!({})).await,
                Ok(json!({"entries":[{"id":id,"name":"1Password"}],"next":null}))
            );
            assert_eq!(
                lookup(setup, json!({"query":"Other"})).await,
                Ok(json!({"entries":[],"next":null}))
            );
            let vaults = json!({"entries":[{"id":TEAM,"label":"Fixture Team"}]});
            assert_eq!(
                page(
                    setup,
                    &mut link,
                    json!({"provider_id":id}),
                    &json!({"action":"vaults"}),
                    &vaults
                )
                .await,
                json!({"entries":vaults["entries"],"next":null})
            );

            // Match before paging. Neither the filter nor the page goes to the reader.
            let mut items = vec![json!({"id":TEAM,"label":"Alpha"})];
            for n in 0..20 {
                items.push(json!({
                    "id":format!("{n:026}"),"label":format!("Fixture Login {n:02}")
                }));
            }
            items[1]["username"] = json!(FIRST_USER);
            items.push(json!({"id":LOGIN,"label":"Fixture Login Z","username":SECOND_USER}));
            let mut listing = json!({"entries":items});
            listing["entries"][1]["version"] = json!(7);
            listing["entries"][1]["website_editable"] = json!(true);
            let action = json!({"action":"items","vault":TEAM});
            let mut args = json!({"provider_id":id,"vault":TEAM,"query":"fiXTure loG"});
            let first = page(setup, &mut link, args.clone(), &action, &listing).await;
            assert_eq!(first, json!({"entries":&items[1..21],"next":20}));
            args["offset"] = first["next"].clone();
            assert_eq!(
                page(setup, &mut link, args, &action, &listing).await,
                json!({"entries":[items[21]],"next":null})
            );

            let action = json!({"action":"fields","vault":TEAM,"item":LOGIN});
            let args = json!({"provider_id":id,"vault":TEAM,"item":LOGIN});
            let mut fields = json!({"entries":[{
                "id":"totp","label":"Fixture Code","kind":"otp",
                "reference":format!("op://{TEAM}/{LOGIN}/totp?attribute=otp")
            }]});
            assert_eq!(
                page(setup, &mut link, args.clone(), &action, &fields).await,
                json!({"entries":[{"label":"Fixture Code","kind":"otp"}],"next":null})
            );
            // A second lookup must go back to the node, not use a cached page.
            fields["entries"][0]["value"] = json!(SAVED);
            let (result, ()) = tokio::join!(
                lookup(setup, args),
                reply(&mut link, &action, &fields, async {})
            );
            assert_eq!(result, Err(Fault::Unavailable));

            let search = format!("/secrets {}", json!({"op":"search","origin":SITE}));
            let logins = json!({"action":"logins","origin":SITE});
            let listing = json!({"entries":[
                {"id":format!("{TEAM}/{LOGIN}/7"),"label":"Fixture Login","username":FIRST_USER},
                {"id":format!("{TEAM}/{SECOND_LOGIN}/8"),"label":"Fixture Login","username":SECOND_USER}
            ]});
            let (result, ()) = tokio::join!(
                setup.execute(&search),
                reply(&mut link, &logins, &listing, async {})
            );
            let found = result.expect("live search");
            private_free(&found);
            assert_eq!(
                serde_json::from_str::<Value>(&found).expect("account names"),
                json!({"items":[], "live_logins":[
                    {"name":"Fixture Login · first@example.test"},
                    {"name":"Fixture Login · second@example.test"}
                ]})
            );
            // A distinct HTTPS port is a different site.
            let origin = format!("{SITE}:8443");
            let search = format!("/secrets {}", json!({"op":"search","origin":origin}));
            let action = json!({"action":"logins","origin":origin});
            let empty = json!({"entries":[]});
            let (result, ()) = tokio::join!(
                setup.execute(&search),
                reply(&mut link, &action, &empty, async {})
            );
            assert_eq!(
                serde_json::from_str::<Value>(&result.expect("other site")).expect("metadata"),
                json!({"items":[]})
            );
            let overview = device(setup, VAULT, None).await;
            assert_eq!(overview["items"], json!([]));
            assert_eq!(overview["activity"], json!([]));
            assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));

            // Equal titles on one connection must still offer two distinct
            // choices, not silently auto-fill either one.
            let service = setup.browser.serve();
            let (form, ()) = tokio::join!(
                Form::open(setup, &service, true, None),
                reply(&mut link, &logins, &listing, async {})
            );
            let pending = device(setup, REQUESTS, None).await;
            let choices = pending["requests"][0]["items"].as_array().expect("choices");
            let [first, second] = choices.as_slice() else {
                panic!("expected both logins");
            };
            assert_ne!(first["id"], second["id"]);
            assert_eq!(first["name"], "Fixture Login · first@example.test");
            assert_eq!(second["name"], "Fixture Login · second@example.test");
            device(
                setup,
                REQUESTS,
                Some(&json!({"action":"cancel","id":form.id})),
            )
            .await;
            assert_outcome(setup, form.call, "cancelled").await;
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn catalog_requires_a_valid_selection_and_a_live_turn() {
    isolated(
        "catalog::catalog_requires_a_valid_selection_and_a_live_turn",
        async |setup| {
            let (_, mut link, provider) = reader(setup, &[setup.bot]).await;
            let id = &provider["id"];
            let edit = json!({"op":"edit_provider_item","id":id,"epoch":0,"edit":{
                "vault":TEAM,"item":LOGIN,"version":7,"no_passkey":true,
                "title":"New title","values":{}
            }});
            assert!(matches!(
                setup.execute(&format!("/secrets {edit}")).await,
                Err(Fault::Invalid | Fault::Forbidden)
            ));
            for invalid in [
                json!({"vault":TEAM}),
                json!({"item":LOGIN}),
                json!({"provider_id":id,"item":LOGIN}),
                json!({"provider_id":id,"vault":"--help"}),
                json!({"provider_id":id,"vault":TEAM,"item":"Fixture Login"}),
                json!({"provider_id":id,"query":["Fixture"]}),
                json!({"provider_id":id,"query":null}),
                json!({"provider_id":id,"query":fake_credential()}),
                json!({"provider_id":id,"offset":-1}),
                json!({"provider_id":id,"reference":REFERENCE}),
            ] {
                assert_eq!(lookup(setup, invalid).await, Err(Fault::Invalid));
            }

            let args = json!({"provider_id":id});
            let vaults = json!({"entries":[{"id":TEAM,"label":"Fixture Team"}]});
            let action = json!({"action":"vaults"});
            let (result, ()) = tokio::join!(
                lookup(setup, args),
                reply(
                    &mut link,
                    &action,
                    &vaults,
                    setup.update(setup.start, false, HOUR)
                )
            );
            assert_eq!(result, Err(Fault::Conflict));
            // An automatic turn finds what the user's own does, live names
            // included, and looks on Manual too.
            let root = r#"/secrets {"op":"catalog"}"#;
            let search = format!("/secrets {}", json!({"op":"search","origin":SITE}));
            let action = json!({"action":"logins","origin":SITE});
            let accounts = logins::listing(1);
            for (cause, manual) in [
                ("assignment", None),
                ("scheduled", None),
                ("scheduled", Some("computer")),
            ] {
                setup.store_approvals(setup.bot, manual.as_slice()).await;
                let turn = caused(setup, setup.session, &[setup.bot], cause).await[0];
                let page = finished(setup.spawn(turn, root)).await.expect("a lookup");
                assert_eq!(
                    serde_json::from_str::<Value>(&page).expect("page"),
                    json!({"entries":[{"id":id,"name":"1Password"}],"next":null})
                );
                let (found, ()) = tokio::join!(
                    finished(setup.spawn(turn, &search)),
                    reply(&mut link, &action, &accounts, async {})
                );
                assert_eq!(
                    serde_json::from_str::<Value>(&found.expect("a search")).expect("names"),
                    json!({"items":[],"live_logins":[{"name":"Fixture Login"}]})
                );
            }
        },
    )
    .await;
}

#[tokio::test]
async fn catalog_cannot_borrow_another_bots_connection_or_node_grant() {
    isolated(
        "catalog::catalog_cannot_borrow_another_bots_connection_or_node_grant",
        async |setup| {
            let (other, _, _) = setup.chat_of("Other").await;
            let (node, mut link, mut provider) = reader(setup, &[other]).await;
            let empty = json!({"entries":[],"next":null});
            let search = format!("/secrets {}", json!({"op":"search","origin":SITE}));
            let matches = async || {
                let text = setup.execute(&search).await.expect("site search");
                private_free(&text);
                serde_json::from_str::<Value>(&text).expect("site metadata")
            };
            assert_eq!(matches().await, json!({"items":[]}));
            assert_eq!(lookup(setup, json!({})).await, Ok(empty.clone()));
            assert_eq!(
                lookup(setup, json!({"provider_id":provider["id"]})).await,
                Err(Fault::Forbidden)
            );

            provider["bots"] = json!([setup.bot, other]);
            let edit = json!({"op":"save_provider","epoch":0,"provider":provider,"values":{}});
            let changed = device(setup, VAULT, Some(&edit)).await;
            names(&mut link, &none()).await;
            let args = json!({"provider_id":changed["providers"][0]["id"]});
            let action = json!({"action":"vaults"});
            let vaults = json!({"entries":[{"id":TEAM,"label":"Fixture Team"}]});
            // Another bot retains both permissions throughout this read.
            let (result, ()) = tokio::join!(
                lookup(setup, args.clone()),
                reply(
                    &mut link,
                    &action,
                    &vaults,
                    assign(setup, node, MCP, json!([other]))
                )
            );
            assert_eq!(result, Err(Fault::Forbidden));
            assert_eq!(lookup(setup, json!({})).await, Ok(empty));
            assert_eq!(lookup(setup, args.clone()).await, Err(Fault::Forbidden));
            assert_eq!(matches().await, json!({"items":[]}));

            assign(setup, node, MCP, Value::Null).await;
            drop(link);
            wait_for_reader(node, false, async || device(setup, VAULT, None).await).await;
            assert_eq!(lookup(setup, args).await, Err(Fault::Unavailable));
            assert_eq!(
                matches().await,
                json!({"items":[], "live_logins_unavailable":true})
            );
            device(setup, VAULT, Some(&json!({"op":"lock"}))).await;
            assert_eq!(lookup(setup, json!({})).await, Err(Fault::Forbidden));
        },
    )
    .await;
}

#[tokio::test]
async fn a_connection_for_every_bot_serves_later_ones_within_the_nodes_grant() {
    isolated(
        "catalog::a_connection_for_every_bot_serves_later_ones_within_the_nodes_grant",
        async |setup| {
            // Its logins are listed ahead as for any granted bot.
            let (node, mut link, mut provider) = reader(setup, Value::Null).await;
            assert_eq!(provider["bots"], Value::Null);
            let (later, session, _) = setup.chat_of("Later").await;
            let turn = caused(setup, session, &[later], "scheduled").await[0];
            let lookup = async |mut args: Value| {
                args["op"] = json!("catalog");
                let call = setup.spawn_in(later, session, turn, &format!("/secrets {args}"));
                let text = finished(call).await?;
                private_free(&text);
                Ok::<Value, Fault>(serde_json::from_str(&text).expect("catalog page"))
            };
            let id = provider["id"].clone();
            assert_eq!(
                lookup(json!({})).await,
                Ok(json!({"entries":[{"id":id,"name":"1Password"}],"next":null}))
            );
            let action = json!({"action":"vaults"});
            let vaults = json!({"entries":[{"id":TEAM,"label":"Fixture Team"}]});
            let (found, ()) = tokio::join!(
                lookup(json!({"provider_id":id})),
                reply(&mut link, &action, &vaults, async {})
            );
            assert_eq!(found, Ok(json!({"entries":vaults["entries"],"next":null})));

            assign(setup, node, MCP, json!([setup.bot])).await;
            assert_eq!(
                lookup(json!({})).await,
                Ok(json!({"entries":[],"next":null}))
            );
            assert_eq!(
                lookup(json!({"provider_id":id})).await,
                Err(Fault::Forbidden)
            );
            // The user's own look needs some bot that both grants cover.
            let body = browse(&provider, action.clone());
            let (listed, ()) = tokio::join!(
                device(setup, VAULT, Some(&body)),
                reply(&mut link, &action, &vaults, async {})
            );
            assert_eq!(listed, vaults);
            assign(setup, node, MCP, json!([])).await;
            let refused = request(setup, Some(&setup.device.key), VAULT, Some(&body)).await;
            assert_eq!(refused.status, 403);
            assign(setup, node, MCP, Value::Null).await;

            // Linked items have the connection's grant, whatever they ask for.
            let mut item = json!({"op":"save_item", "epoch":0, "item":{
                "id":"", "name":"Website", "origin":SITE, "fields":[password()],
                "bots":[], "approval":"ask", "expires_at":null, "provider":id
            }, "values":{"password":REFERENCE}});
            device(setup, VAULT, Some(&item)).await;
            item["item"]["name"] = json!("Storage");
            item["item"]["origin"] = json!("");
            let saved = device(setup, VAULT, Some(&item)).await;
            let grants = |overview: &Value| {
                let items = overview["items"].as_array().expect("items");
                let grant = |item: &Value| json!([item["bots"], item["approval"]]);
                items.iter().map(grant).collect::<Vec<_>>()
            };
            assert_eq!(grants(&saved), [json!([null, "auto"]), json!([[], "ask"])]);

            // Without the node access can only be taken away.
            drop(link);
            wait_for_reader(node, false, async || device(setup, VAULT, None).await).await;
            let mut edit = json!({"op":"save_provider","epoch":0,"values":{}});
            provider["bots"] = json!([setup.bot]);
            edit["provider"] = provider;
            let narrowed = device(setup, VAULT, Some(&edit)).await;
            assert_eq!(
                grants(&narrowed),
                [json!([[setup.bot], "auto"]), json!([[], "ask"])]
            );
            assert_eq!(
                lookup(json!({})).await,
                Ok(json!({"entries":[],"next":null}))
            );
            edit["provider"] = narrowed["providers"][0].clone();
            edit["provider"]["bots"] = Value::Null;
            let refused = request(setup, Some(&setup.device.key), VAULT, Some(&edit)).await;
            assert_eq!(refused.status, 400);
            assert_eq!(
                device(setup, VAULT, None).await["providers"],
                narrowed["providers"]
            );
        },
    )
    .await;
}

#[tokio::test]
async fn onepassword_submits_without_item_consent_but_rechecks_the_connection() {
    isolated(
        "catalog::onepassword_submits_without_item_consent_but_rechecks_the_connection",
        async |setup| {
            let service = setup.browser.serve();
            let (_, mut link, mut provider) = reader(setup, &[setup.bot]).await;
            let item = json!({"op":"save_item", "epoch":0, "item":{
                "id":"", "name":"Login", "origin":SITE, "fields":[password()],
                "bots":[], "approval":"ask", "expires_at":null, "provider":provider["id"]
            }, "values":{"password":REFERENCE}});
            let saved = device(setup, VAULT, Some(&item)).await;
            let action = format!("/secrets {}", item_request(&saved["items"][0]["id"]));
            for revoke in [false, true] {
                snapshot(setup, &service, BINDING).await;
                let call = setup.spawn(setup.turn, &action);
                let frame = link.next().await;
                assert_eq!(frame.kind, "vault");
                let request: Value = serde_json::from_slice(&frame.data).expect("private request");
                assert!(
                    request == json!({"kind":"op","config":{"token":TOKEN},"reference":REFERENCE})
                );
                assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
                if revoke {
                    // A successful read cannot outlive its connection grant.
                    provider["bots"] = json!([]);
                    let edit =
                        json!({"op":"save_provider","epoch":0,"provider":provider,"values":{}});
                    device(setup, VAULT, Some(&edit)).await;
                }
                link.send(Frame {
                    kind: "vault_result".into(),
                    id: frame.id,
                    data: SAVED.as_bytes().to_vec(),
                    ..Frame::default()
                })
                .await;
                if !revoke {
                    let args = json!({"bot_id":setup.bot, "origin":SITE, "binding":BINDING,
                        "inputs":[["password",SAVED]]});
                    service.submission(&args, None).await;
                }
                let text = finished(call).await.expect("fixed status");
                private_free(&text);
                let status = if revoke { "failed" } else { "submitted" };
                assert_eq!(
                    serde_json::from_str::<Value>(&text).expect("outcome"),
                    json!({"status":status})
                );
            }
            assert_eq!(setup.execute(&action).await, Err(Fault::Forbidden));
            service.idle().await;
        },
    )
    .await;
}
