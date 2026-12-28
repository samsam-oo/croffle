//! Exercise the actual engine binary: the isolated provider worker re-execs
//! its host, which cannot be a libtest harness.

use super::*;
use crate::binary::EngineProcess;
use croffle_engine::ingress::PROXY_KEY;
use croffle_engine::node_wire::{MCP, VAULT_HEADER};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const PROXY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const TEAM: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
const LOGIN: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";
const OP: &str = r#"#!/bin/sh
set -eu
echo x >> "$0.calls"
[ "$OP_SERVICE_ACCOUNT_TOKEN" = test-only-provider-token ] || exit 1
echo "$OP_SERVICE_ACCOUNT_TOKEN" >&2
case "$*" in
  'vault list --format=json')
    echo '[{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa","name":"Fixture Team","description":"test-only-disposable-value"}]' ;;
  'item list --vault aaaaaaaaaaaaaaaaaaaaaaaaaa --format=json')
    echo '[{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbb","vault":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa"},"title":"Fixture Login","additional_information":"test-only-retained-value"}]' ;;
  'item get bbbbbbbbbbbbbbbbbbbbbbbbbb --vault aaaaaaaaaaaaaaaaaaaaaaaaaa --format=json')
    echo '{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbb","vault":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa"},"fields":[{"id":"password","label":"password","type":"CONCEALED","purpose":"PASSWORD","value":"test-only-retained-value","reference":"op://example-vault/example-login/example-password"}]}' ;;
  *) echo test-only-disposable-value; exit 1 ;;
esac
"#;

struct Catalog {
    engine: EngineProcess,
    db: TestDb,
    pool: PgPool,
    device: Credentials,
    bot: i64,
    dir: tempfile::TempDir,
}

impl Catalog {
    async fn start() -> Self {
        let dir = tempfile::tempdir().expect("provider directory");
        let op = dir.path().join("op");
        fs::write(&op, OP).expect("fake op");
        fs::set_permissions(&op, fs::Permissions::from_mode(0o700)).expect("executable");
        let providers = json!([{"kind":"op","program":op},{"kind":"bws","program":op}]);
        let db = TestDb::create().await;
        let (url, _) = db.url_with_password();
        let engine = EngineProcess::start(
            &url,
            &[
                (PROXY_KEY, PROXY),
                ("CROFFLE_VAULT_PROVIDERS", &providers.to_string()),
            ],
        )
        .await;
        let pool = db.pool().await;
        let device = pair(&pool, Kind::Device, 1).await;
        let bot = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('Catalog', $1) RETURNING id",
        )
        .bind(device.id)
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
        let mut private = PRIVATE.to_vec();
        private.extend([TEAM, LOGIN, "Fixture Team", "Fixture Login"]);
        crate::fakes::assert_no_secret(&self.pool, &logs, &private).await;
        self.pool.close().await;
        self.db.drop_database().await;
    }

    async fn request(&self, body: Option<&Value>) -> RawResponse {
        let auth = format!("Authorization: Bearer {}", self.device.key);
        let response = if let Some(body) = body {
            support::request_with_body(
                self.engine.addr,
                "POST",
                VAULT,
                &[&auth, "Content-Type: application/json"],
                &body.to_string(),
            )
            .await
        } else {
            support::request(self.engine.addr, "GET", VAULT, &[&auth]).await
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

    async fn wait_for_reader(&self, node: i64, online: bool) -> Value {
        tokio::time::timeout(WAIT, async {
            loop {
                let overview = accounts::parsed(self.request(None).await, 200);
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

    async fn save(&self, kind: &str, node: Option<i64>) -> Value {
        let label = if kind == "op" {
            "Service account token"
        } else {
            "Access token"
        };
        let overview = self
            .post(&json!({"op":"save_provider","epoch":0,"provider":{
            "id":"","name":kind,"kind":kind,"node":node,"bots":[self.bot],
            "fields":[{"id":"token","label":label,"kind":"api_key"}]
        },"values":{"token":TOKEN}}))
            .await;
        overview["providers"]
            .as_array()
            .expect("providers")
            .iter()
            .find(|p| p["kind"] == kind)
            .expect("saved provider")
            .clone()
    }
}

fn browse(provider: &Value, action: Value) -> Value {
    json!({"op":"browse_provider","id":provider["id"],"epoch":0,"browse":action})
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
        json!({"entries":[{"id":LOGIN,"label":"Fixture Login"}]})
    );
    let fields = browse(
        &provider,
        json!({"action":"fields","vault":TEAM,"item":LOGIN}),
    );
    assert_eq!(
        client.post(&fields).await,
        json!({"entries":[{
            "id":"password","label":"password","kind":"password",
            "reference":format!("op://{TEAM}/{LOGIN}/password")
        }]})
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

async fn connect(client: &Catalog) -> (i64, Node) {
    let node = pair(&client.pool, Kind::Node, 2).await;
    nodes::grant(&client.pool, node.id, MCP)
        .await
        .expect("grant MCP");
    let mut upgrade = format!("ws://{}/node", client.engine.addr)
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
    let schemas = json!([{"kind":"op","fields":[{"id":"token","label":"Service account token","kind":"api_key"}]}]);
    link.send(Frame {
        kind: "vault_catalog".into(),
        data: schemas.to_string().into_bytes(),
        ..Frame::default()
    })
    .await;
    client.wait_for_reader(node.id, true).await;
    (node.id, link)
}

async fn reply(link: &mut Node, listing: &Value, before_reply: impl Future<Output = ()>) {
    let frame = link.next().await;
    assert_eq!(frame.kind, "vault");
    let request: Value = serde_json::from_slice(&frame.data).expect("private request");
    assert!(request == json!({"kind":"op","config":{"token":TOKEN},"browse":{"action":"vaults"}}));
    before_reply.await;
    link.send(Frame {
        kind: "vault_result".into(),
        id: frame.id,
        data: listing.to_string().into_bytes(),
        ..Frame::default()
    })
    .await;
}

#[tokio::test]
async fn node_browsing_rejects_excess_data_and_revoked_authority() {
    let client = Catalog::start().await;
    let (node, mut link) = connect(&client).await;
    let provider = client.save("op", Some(node)).await;
    let body = browse(&provider, json!({"action":"vaults"}));
    let listing = json!({"entries":[{"id":TEAM,"label":"Fixture Team"}]});
    let (received, ()) = tokio::join!(client.post(&body), reply(&mut link, &listing, async {}));
    assert_eq!(received, listing);

    let mut excess = listing.clone();
    excess["entries"][0]["value"] = json!(SAVED);
    let (response, ()) = tokio::join!(
        client.request(Some(&body)),
        reply(&mut link, &excess, async {})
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
        reply(&mut link, &listing, revoke)
    );
    response.assert_json(409, r#"{"error":"conflict"}"#);
    client.rejected(&body, 409).await;
    drop(link);
    let overview = client.wait_for_reader(node, false).await;
    let offline = browse(&overview["providers"][0], json!({"action":"vaults"}));
    client.rejected(&offline, 503).await;
    assert!(!client.dir.path().join("op.calls").exists());
    client.finish().await;
}
