//! The accounts chosen for each bot's pictures over `GET` and
//! `POST /api/ai/images`: strict writes, and what a removed account leaves.

use super::*;

const IMAGES: &str = "/api/ai/images";

impl Engine {
    /// `GET /api/ai/images`.
    async fn images(&self) -> Value {
        let key = format!("Authorization: Bearer {}", self.key);
        let response = support::request(self.addr(), "GET", IMAGES, &[&key]).await;
        assert_eq!(response.status, 200, "{response:?}");
        body(&response)
    }

    async fn set_images(&self, bot: i64, images: &Value) -> RawResponse {
        let body = json!({ "bot_id": bot, "images": images }).to_string();
        self.post(IMAGES, &body).await
    }
}

fn chosen(accounts: &[i64]) -> Value {
    json!({ "mode": "chosen", "accounts": accounts })
}

#[tokio::test]
async fn picture_accounts_are_chosen_per_bot_and_refusals_leave_no_trace() {
    let engine = Engine::start().await;
    let addr = engine.addr();
    let bot = engine.add_bot("Main").await;
    let other = engine.add_bot("Other").await;
    let first = engine.add_account("codex", "First").await;
    let claude = engine.add_account("claude", "Claude").await;
    let second = engine.add_account("codex", "Second").await;
    let auto = json!({ "mode": "auto" });
    let listing = |images: &Value| {
        json!({ "bots": [
            { "bot_id": bot, "images": images },
            { "bot_id": other, "images": auto },
        ] })
    };
    assert_eq!(engine.images().await, listing(&auto));

    let valid = json!({ "bot_id": bot, "images": chosen(&[first]) }).to_string();
    let response = support::request(addr, "GET", IMAGES, &[]).await;
    assert_eq!(response.status, 401, "{response:?}");
    let response = support::request_with_body(addr, "POST", IMAGES, &[JSON], &valid).await;
    assert_eq!(response.status, 401, "{response:?}");

    let before = engine.changes(None).await;
    let many: Vec<i64> = (1..=33).collect();
    let mut bodies: Vec<String> = [
        chosen(&[]),
        chosen(&[claude]),
        chosen(&[first, claude]),
        chosen(&[first, second + 1000]),
        chosen(&[first, first]),
        chosen(&[0]),
        chosen(&many),
        json!({ "mode": "chosen" }),
        json!({ "mode": "off", "accounts": [first] }),
        json!({ "mode": "chosen", "accounts": [first], "model": "" }),
        json!({ "mode": "all" }),
        json!(null),
    ]
    .iter()
    .map(|images| json!({ "bot_id": bot, "images": images }).to_string())
    .collect();
    bodies.extend([
        json!({ "bot_id": bot }).to_string(),
        json!({ "bot_id": 0, "images": auto }).to_string(),
        json!({ "bot_id": other + 1000, "images": auto }).to_string(),
        json!({ "bot_id": bot, "images": auto, "mode": "off" }).to_string(),
        format!(r#"{{"bot_id":{bot},"images":{{"mode":"off","mode":"auto"}}}}"#),
    ]);
    for refused in &bodies {
        let response = engine.post(IMAGES, refused).await;
        assert_eq!(response.status, 400, "{refused}: {response:?}");
        assert_eq!(body(&response), json!({ "error": "invalid" }), "{refused}");
    }
    assert_eq!(engine.images().await, listing(&auto));
    assert_eq!(engine.changes(None).await, before, "nothing was announced");

    // None of them is signed in, and the order is the user's.
    for images in [
        chosen(&[second, first]),
        json!({ "mode": "off" }),
        auto.clone(),
    ] {
        let response = engine.set_images(bot, &images).await;
        assert_eq!(response.status, 200, "{response:?}");
        assert_eq!(body(&response), json!({ "ok": true }));
        assert_eq!(engine.images().await, listing(&images));
    }
    assert_eq!(engine.changes(Some(bot)).await, 3);
    engine.finish().await;
}

#[tokio::test]
async fn a_removed_account_leaves_a_choice_that_never_widens() {
    let engine = Engine::start().await;
    let bot = engine.add_bot("Main").await;
    let only = engine.add_bot("Only").await;
    let auto = engine.add_bot("Auto").await;
    let off = engine.add_bot("Off").await;
    let first = engine.add_account("codex", "First").await;
    let second = engine.add_account("codex", "Second").await;
    let spare = engine.add_account("codex", "Spare").await;
    for (bot, images) in [
        (bot, chosen(&[second, first, spare])),
        (only, chosen(&[first])),
        (off, json!({ "mode": "off" })),
    ] {
        let response = engine.set_images(bot, &images).await;
        assert_eq!(response.status, 200, "{response:?}");
    }
    let changes = async || {
        let mut counts = Vec::new();
        for bot in [bot, only, auto, off] {
            counts.push(engine.changes(Some(bot)).await);
        }
        counts
    };
    assert_eq!(changes().await, [1, 1, 0, 1]);

    let response = engine.remove(first).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(
        engine.images().await,
        json!({ "bots": [
            { "bot_id": bot, "images": chosen(&[second, spare]) },
            { "bot_id": only, "images": chosen(&[]) },
            { "bot_id": auto, "images": { "mode": "auto" } },
            { "bot_id": off, "images": { "mode": "off" } },
        ] })
    );
    // Only the bots whose choice changed announce it.
    assert_eq!(changes().await, [2, 2, 0, 1]);
    engine.finish().await;
}
