//! MCP template approval and refusal before any server or secret reader is called.

use super::super::mcp_tools::{self, Turn};
use super::*;

const SITE: &str = "https://mcp.example.com";

pub(super) fn item(setup: &Setup, name: &str, origin: &str, bots: Value) -> Value {
    json!({"op":"save_item", "epoch":0, "item":{
        "id":"", "name":name, "origin":origin,
        "fields":[{"id":"username","kind":"text","label":"Username"},
                  {"id":"password","kind":"password","label":"Password"}],
        "bots":bots, "approval":"ask", "expires_at":null, "provider":null
    }, "values":{"username":format!("fixture-user-{}", setup.bot), "password":SAVED}})
}

pub(super) async fn saved(setup: &Setup, body: &Value) -> String {
    let overview = device(setup, VAULT, Some(body)).await;
    overview["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["name"] == body["item"]["name"])
        .expect("saved item")["id"]
        .as_str()
        .expect("public revision")
        .into()
}

#[tokio::test]
async fn mcp_templates_require_effective_grants_and_one_exact_approval_even_on_auto() {
    isolated(
        "mcp_secret_templates::mcp_templates_require_effective_grants_and_one_exact_approval_even_on_auto",
        async |setup| {
    let turn = Turn::main(setup);
    let server = mcp_tools::register(
        setup,
        "Secret fixture",
        &format!("{SITE}/mcp"),
        json!([setup.bot]),
    )
    .await;
    let own = saved(setup, &item(setup, "Own", SITE, json!([setup.bot]))).await;
    let other = Turn::of(setup, "other").await;
    let barred = saved(setup, &item(setup, "Other bot", SITE, json!([other.bot]))).await;
    let foreign = saved(
        setup,
        &item(
            setup,
            "Other site",
            "https://other.example.com",
            json!([setup.bot]),
        ),
    )
    .await;
    for id in [&barred, &foreign] {
        let request = mcp_tools::call(
            &server,
            "echo",
            &json!({"nested":[format!("<vault:{id}:password>")]}),
        );
        assert_eq!(
            mcp_tools::ask(setup, turn, &request).await,
            Err(Fault::Forbidden)
        );
    }
    let marker = format!("<vault:{own}:password>");
    for request in [
        mcp_tools::call(&server, &marker, &json!({})),
        mcp_tools::call(&marker, "echo", &json!({})),
        mcp_tools::call(&server, "echo", &json!({"nested":{(marker.clone()):"bad"}})),
        mcp_tools::call(
            &server,
            "echo",
            &json!({"literal":fake_credential(),"saved":marker}),
        ),
    ] {
        assert_eq!(
            mcp_tools::ask(setup, turn, &request).await,
            Err(Fault::Invalid)
        );
    }
    let request = mcp_tools::call(
        &server,
        "echo",
        &json!({
            "nested":[format!("prefix <vault:{own}:password|url> suffix"),
                      {"header":format!("<vault:{own}:username:password|basic>")}]
        }),
    );
    // Auto + ask and Manual + ask each show one approval, never two.
    let mut last = 0;
    for manual in [false, true] {
        if manual {
            setup.store_approvals(setup.bot, &["mcp"]).await;
        }
        let task = mcp_tools::spawn(setup, turn, &request);
        let approval = setup.pending(turn.turn, last).await;
        let text = mcp_tools::approval_text(setup, approval).await;
        assert!(text.contains(&server) && text.contains(&request["arguments"].to_string()));
        assert!(!text.contains(SAVED));
        assert_eq!(
            setup.chat.decide(setup.other.id, approval, false).await,
            Ok(None)
        );
        assert_eq!(finished(task).await, Err(Fault::Forbidden));
        last = approval;
    }
    setup.store_approvals(setup.bot, &[]).await;
    let task = mcp_tools::spawn(setup, turn, &request);
    let approval = setup.pending(turn.turn, last).await;
    // The exact approved server is withdrawn before values may be resolved.
    crate::support::mcp::changed(
        &setup.harness,
        &setup.device.key,
        &crate::support::mcp::assign(&server, json!([])),
    )
    .await;
    setup
        .chat
        .decide(setup.other.id, approval, true)
        .await
        .expect("approve");
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("approvals");
    assert_eq!(count, 3);
    let outcomes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE approval_id = $1 AND kind = 'error'",
    )
    .bind(approval)
    .fetch_one(setup.pool())
    .await
    .expect("outcomes");
    assert_eq!(outcomes, 1, "the Auto+ask outcome is recorded once");
    let dispatched: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.vault_activity WHERE dispatched_at_ms IS NOT NULL",
    )
    .fetch_one(setup.pool())
    .await
    .expect("secret dispatches");
    assert_eq!(dispatched, 0);
        },
    )
    .await;
}
