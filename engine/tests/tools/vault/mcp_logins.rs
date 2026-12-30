//! Real `/mcp` calls resolve fresh provider logins before attempting HTTPS.
//! The local probe accepts only a TLS ClientHello and closes: bundled production
//! roots are unchanged, so this proves transport entry, not a successful MCP
//! exchange. No plaintext credentials are sent to the probe.

use super::super::super::mcp_tools::{self, Turn};
use super::super::mcp_secret_templates;
use super::*;
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;

const URL: &str = "CROFFLE_TEST_LIVE_MCP_URL";

/// Give only the isolated child an operator-listed HTTPS loopback endpoint.
/// Observe actual TLS attempts, rather than treating any Unavailable as proof
/// that provider resolution and destination checks reached the transport.
async fn with_transport(test: &str, expected_attempts: usize, run: impl AsyncFnOnce(&Setup, &str)) {
    let inherited = std::env::var(URL).ok();
    let listener = if inherited.is_none() {
        Some(TcpListener::bind("127.0.0.1:0").await.expect("TLS probe"))
    } else {
        None
    };
    let url = inherited.unwrap_or_else(|| {
        format!(
            "https://{}/mcp",
            listener
                .as_ref()
                .expect("parent probe")
                .local_addr()
                .expect("probe address")
        )
    });
    let origin = url.strip_suffix("/mcp").expect("endpoint origin");
    // Endpoint exceptions match the whole URL, including the path. Both
    // fixture targets must be valid registrations before testing withdrawal
    // of the exact target shown on an approval.
    let listed = format!("{url},{origin}/changed");
    let env = [(mcp_tools::ENDPOINTS, listed.as_str()), (URL, url.as_str())];
    let child = isolated_with(test, &env, async |setup| run(setup, origin).await);
    let Some(listener) = listener else {
        child.await;
        return;
    };
    tokio::pin!(child);
    let mut attempts = 0;
    loop {
        tokio::select! {
            () = &mut child => break,
            accepted = listener.accept() => {
                let (mut stream, _) = accepted.expect("HTTPS connection");
                let mut hello = [0; 6];
                tokio::time::timeout(WAIT, stream.read_exact(&mut hello))
                    .await.expect("TLS ClientHello arrives").expect("TLS header");
                assert_eq!(hello[0], 22, "TLS handshake record, never plaintext HTTP");
                assert_eq!(hello[1], 3, "TLS record version");
                assert_eq!(hello[5], 1, "ClientHello, never a tool argument");
                attempts += 1;
            }
        }
    }
    assert_eq!(
        attempts, expected_attempts,
        "exact number of protected transport attempts"
    );
}

async fn provider(setup: &Setup, kind: &str) -> (Node, Value) {
    let (node, mut link) = connect(setup.pool(), setup.harness.addr()).await;
    wait_for_reader(node, true, async || device(setup, VAULT, None).await).await;
    let overview = device(
        setup,
        VAULT,
        Some(&save_provider(kind, Some(node), setup.bot)),
    )
    .await;
    if kind == "op" {
        names(&mut link, &none()).await;
    }
    let provider = overview["providers"]
        .as_array()
        .expect("connections")
        .iter()
        .find(|provider| provider["kind"] == kind)
        .expect("saved connection")
        .clone();
    (link, provider)
}

fn listing(kind: &str, version: u32) -> Value {
    let (id, label) = if kind == "op" {
        (format!("{TEAM}/{LOGIN}/{version}"), "Fixture Login")
    } else {
        (
            format!("dashlane/{}/{version}", dashlane::UUID),
            "Fixture Personal",
        )
    };
    json!({"entries":[{"id":id,"label":label}]})
}

async fn metadata(
    link: &mut Node,
    kind: &str,
    action: Value,
    listing: &Value,
    before_reply: impl Future<Output = ()>,
) {
    let token = if kind == "op" { TOKEN } else { DEVICE_KEYS };
    answer(
        link,
        json!({"kind":kind,"config":{"token":token},"browse":action}),
        listing.to_string().into_bytes(),
        before_reply,
    )
    .await;
}

async fn discovered(link: &mut Node, kind: &str, origin: &str, rows: &Value) {
    metadata(
        link,
        kind,
        json!({"action":"logins","origin":origin}),
        rows,
        async {},
    )
    .await;
}

async fn password_value(link: &mut Node, kind: &str) {
    let (vault, item, reference, token) = if kind == "op" {
        (TEAM, LOGIN, format!("op://{TEAM}/{LOGIN}/password"), TOKEN)
    } else {
        (
            "dashlane",
            dashlane::UUID,
            format!("dl://{}/password", dashlane::UUID),
            DEVICE_KEYS,
        )
    };
    let fields = json!({"entries":[{
        "id":"password","label":"Password","kind":"password","reference":reference
    }]});
    metadata(
        link,
        kind,
        json!({"action":"fields","vault":vault,"item":item}),
        &fields,
        async {},
    )
    .await;
    answer(
        link,
        json!({"kind":kind,"config":{"token":token},"reference":reference}),
        SAVED.as_bytes().to_vec(),
        async {},
    )
    .await;
}

async fn resolve(
    link: &mut Node,
    kind: &str,
    origin: &str,
    final_rows: &Value,
    before_confirmation: impl Future<Output = ()>,
) {
    let rows = listing(kind, 1);
    discovered(link, kind, origin, &rows).await;
    discovered(link, kind, origin, &rows).await;
    password_value(link, kind).await;
    metadata(
        link,
        kind,
        json!({"action":"logins","origin":origin}),
        final_rows,
        before_confirmation,
    )
    .await;
}

fn call(server: &str, provider: &Value) -> Value {
    let id = provider["id"].as_str().expect("public connection revision");
    mcp_tools::call(
        server,
        "echo",
        &json!({"nested":[
            format!("prefix <login:{id}:password> suffix"),
            {"encoded":format!("<login:{id}:password|base64>"),
             "url":format!("<login:{id}:password|url>"),
             "header":format!("<login:{id}:password|bearer>")}
        ]}),
    )
}

async fn approvals(setup: &Setup) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("approval count")
}

async fn no_leaks(setup: &Setup) {
    let encoded = STANDARD.encode(SAVED);
    let bearer = format!("Bearer {SAVED}");
    crate::fakes::assert_no_secret(setup.pool(), &[], &[SAVED, &encoded, &bearer]).await;
}

async fn idle(link: &mut Node) {
    assert!(
        tokio::time::timeout(Duration::from_millis(30), link.next())
            .await
            .is_err(),
        "a refused call must not ask the provider for metadata or values"
    );
}

#[tokio::test]
async fn automatic_live_logins_resolve_for_the_exact_origin_without_approval() {
    with_transport(
        "catalog::mcp_logins::automatic_live_logins_resolve_for_the_exact_origin_without_approval",
        2,
        async |setup, origin| {
            let turn = Turn::main(setup);
            for kind in ["op", "dcli"] {
                let (mut link, provider) = provider(setup, kind).await;
                let server =
                    mcp_tools::register(setup, kind, &format!("{origin}/mcp"), Value::Null).await;
                let other = Turn::of(setup, &format!("ungranted-{kind}")).await;
                let request = call(&server, &provider);
                assert_eq!(
                    mcp_tools::ask(setup, other, &request).await,
                    Err(Fault::Forbidden)
                );
                let before = device(setup, VAULT, None).await;
                let task = mcp_tools::spawn(setup, turn, &request);
                resolve(&mut link, kind, origin, &listing(kind, 1), async {
                    assert_eq!(approvals(setup).await, 0);
                    assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
                })
                .await;
                // The parent observes a ClientHello at this exact destination.
                // With no trusted local TLS certificate, the exchange fails closed.
                assert_eq!(finished(task).await, Err(Fault::Unavailable));
                assert_eq!(
                    approvals(setup).await,
                    0,
                    "no approval row, even a resolved one"
                );
                assert!(
                    !setup
                        .log()
                        .await
                        .iter()
                        .any(|(kind, ..)| kind == "approval_requested")
                );
                let after = device(setup, VAULT, None).await;
                assert_eq!(
                    after["items"],
                    json!([]),
                    "live use never imports a saved item"
                );
                assert_eq!(after["providers"], before["providers"]);
                no_leaks(setup).await;
            }
        },
    )
    .await;
}

#[tokio::test]
async fn manual_live_logins_ask_once_and_recheck_the_approved_target_and_grant() {
    with_transport(
        "catalog::mcp_logins::manual_live_logins_ask_once_and_recheck_the_approved_target_and_grant",
        2,
        async |setup, origin| {
            let turn = Turn::main(setup);
            let mut last = 0;
            let mut expected = 0;
            for kind in ["op", "dcli"] {
                let (mut link, provider) = provider(setup, kind).await;
                let url = format!("{origin}/mcp");
                let server = mcp_tools::register(setup, kind, &url, json!([setup.bot])).await;
                let request = call(&server, &provider);

                // A saved ask item still asks with MCP on Auto, even in the
                // same call as a live login which no longer asks by itself.
                setup.store_approvals(setup.bot, &[]).await;
                let saved = mcp_secret_templates::saved(
                    setup,
                    &mcp_secret_templates::item(setup, kind, origin, json!([setup.bot])),
                ).await;
                let mut mixed = request.clone();
                mixed["arguments"]["saved"] = json!(format!("<vault:{saved}:password>"));
                let task = mcp_tools::spawn(setup, turn, &mixed);
                last = setup.pending(turn.turn, last).await;
                expected += 1;
                assert_eq!(setup.chat.decide(setup.other.id, last, false).await, Ok(None));
                assert_eq!(finished(task).await, Err(Fault::Forbidden));
                idle(&mut link).await;

                setup.store_approvals(setup.bot, &["mcp"]).await;
                for approve in [false, true] {
                    let task = mcp_tools::spawn(setup, turn, &request);
                    last = setup.pending(turn.turn, last).await;
                    expected += 1;
                    assert_eq!(approvals(setup).await, expected, "one approval per call");
                    let text = mcp_tools::approval_text(setup, last).await;
                    assert!(text.contains(&url));
                    assert!(text.contains(&request["arguments"].to_string()));
                    private_free(&text);
                    idle(&mut link).await;
                    assert_eq!(setup.chat.decide(setup.other.id, last, approve).await, Ok(None));
                    if approve {
                        resolve(&mut link, kind, origin, &listing(kind, 1), async {}).await;
                        assert_eq!(finished(task).await, Err(Fault::Unavailable));
                        let outcomes: i64 = sqlx::query_scalar(
                            "SELECT count(*) FROM croffle.events WHERE approval_id = $1 AND kind = 'error'",
                        ).bind(last).fetch_one(setup.pool()).await.expect("approved outcome");
                        assert_eq!(outcomes, 1);
                    } else {
                        assert_eq!(finished(task).await, Err(Fault::Forbidden));
                        idle(&mut link).await;
                    }
                }

                // Approval binds the complete target, not just its origin.
                let task = mcp_tools::spawn(setup, turn, &request);
                last = setup.pending(turn.turn, last).await;
                expected += 1;
                crate::support::mcp::changed(
                    &setup.harness, &setup.device.key,
                    &crate::support::mcp::update(&server, kind, &format!("{origin}/changed")),
                ).await;
                assert_eq!(setup.chat.decide(setup.other.id, last, true).await, Ok(None));
                assert_eq!(finished(task).await, Err(Fault::Forbidden));
                idle(&mut link).await;
                crate::support::mcp::changed(
                    &setup.harness, &setup.device.key,
                    &crate::support::mcp::update(&server, kind, &url),
                ).await;

                let task = mcp_tools::spawn(setup, turn, &request);
                last = setup.pending(turn.turn, last).await;
                expected += 1;
                let mut edit = json!({"op":"save_provider","epoch":0,"provider":provider,"values":{}});
                edit["provider"]["bots"] = json!([]);
                device(setup, VAULT, Some(&edit)).await;
                assert_eq!(setup.chat.decide(setup.other.id, last, true).await, Ok(None));
                assert_eq!(finished(task).await, Err(Fault::Forbidden));
                idle(&mut link).await;
                assert_eq!(approvals(setup).await, expected);
                no_leaks(setup).await;
            }
        },
    ).await;
}

#[tokio::test]
async fn automatic_live_logins_fail_closed_on_incomplete_ambiguous_or_changed_matches() {
    isolated(
        "catalog::mcp_logins::automatic_live_logins_fail_closed_on_incomplete_ambiguous_or_changed_matches",
        async |setup| {
            let turn = Turn::main(setup);
            for kind in ["op", "dcli"] {
                let (mut link, provider) = provider(setup, kind).await;
                let server = mcp_tools::register(setup, kind, &format!("{SITE}/mcp"), json!([setup.bot])).await;
                let request = call(&server, &provider);
                let rows = listing(kind, 1);
                let mut partial = rows.clone();
                partial["partial"] = json!(true);
                let mut ambiguous = rows.clone();
                let mut second = rows["entries"][0].clone();
                // Two accounts, not conflicting versions of one account:
                // duplicate provider objects are malformed reader output.
                second["id"] = json!(if kind == "op" {
                    format!("{TEAM}/{SECOND_LOGIN}/1")
                } else {
                    "dashlane/ABCD1234-5678-4000-8000-123456789ABD/1".into()
                });
                ambiguous["entries"].as_array_mut().expect("logins").push(second);
                let mut duplicate = rows.clone();
                duplicate["entries"].as_array_mut().expect("logins").push(listing(kind, 2)["entries"][0].clone());
                for (invalid, fault) in [
                    (none(), Fault::Conflict),
                    (partial, Fault::Conflict),
                    (ambiguous.clone(), Fault::Conflict),
                    (duplicate, Fault::Unavailable),
                ] {
                    let task = mcp_tools::spawn(setup, turn, &request);
                    discovered(&mut link, kind, SITE, &invalid).await;
                    assert_eq!(finished(task).await, Err(fault));
                    idle(&mut link).await;
                }

                // A second discovery is mandatory before any field is read.
                let task = mcp_tools::spawn(setup, turn, &request);
                discovered(&mut link, kind, SITE, &rows).await;
                discovered(&mut link, kind, SITE, &listing(kind, 2)).await;
                assert_eq!(finished(task).await, Err(Fault::Conflict));
                idle(&mut link).await;

                // The account must remain the same sole match after value reads.
                for final_rows in [listing(kind, 2), ambiguous] {
                    let task = mcp_tools::spawn(setup, turn, &request);
                    resolve(&mut link, kind, SITE, &final_rows, async {}).await;
                    assert_eq!(finished(task).await, Err(Fault::Conflict));
                    idle(&mut link).await;
                }

                // A successful lookup at one origin never supplies another.
                let foreign = "https://other.example.com";
                let other = mcp_tools::register(setup, &format!("other-{kind}"), &format!("{foreign}/mcp"), json!([setup.bot])).await;
                let task = mcp_tools::spawn(setup, turn, &call(&other, &provider));
                discovered(&mut link, kind, foreign, &none()).await;
                assert_eq!(finished(task).await, Err(Fault::Conflict));
                idle(&mut link).await;

                // Destination withdrawal during resolution prevents even a handshake.
                let task = mcp_tools::spawn(setup, turn, &request);
                resolve(&mut link, kind, SITE, &rows, async {
                    crate::support::mcp::changed(
                        &setup.harness, &setup.device.key,
                        &crate::support::mcp::assign(&server, json!([])),
                    ).await;
                }).await;
                assert_eq!(finished(task).await, Err(Fault::Forbidden));

                crate::support::mcp::changed(
                    &setup.harness,
                    &setup.device.key,
                    &crate::support::mcp::assign(&server, json!([setup.bot])),
                )
                .await;
                let task = mcp_tools::spawn(setup, turn, &request);
                // Values already read are discarded when the connection grant
                // changes before its final exact-site confirmation returns.
                resolve(&mut link, kind, SITE, &rows, async {
                    let mut edit = json!({
                        "op":"save_provider","epoch":0,"provider":provider,"values":{}
                    });
                    edit["provider"]["bots"] = json!([]);
                    device(setup, VAULT, Some(&edit)).await;
                })
                .await;
                assert_eq!(finished(task).await, Err(Fault::Conflict));
                idle(&mut link).await;
                assert_eq!(approvals(setup).await, 0);
                no_leaks(setup).await;
            }
        },
    ).await;
}
