//! Approval policies of bots.

use croffle_engine::db::PgPool;
use croffle_engine::settings;
use serde_json::{Value, json};

/// Every category of a bot's approval policy.
pub const CATEGORIES: [&str; 10] = [
    "commands",
    "computer",
    "channels",
    "soul",
    "skills",
    "schedules",
    "bots",
    "mcp",
    "mcp_setup",
    "manage",
];

/// Stores `bot`'s approval policy as `device` saves it: the categories in
/// `manual` wait for a device's decision, every other one is `auto`.
pub async fn store_approvals(pool: &PgPool, device: i64, bot: i64, manual: &[&str]) {
    let policy: serde_json::Map<String, Value> = CATEGORIES
        .iter()
        .map(|category| {
            let mode = if manual.contains(category) {
                "manual"
            } else {
                "auto"
            };
            ((*category).to_owned(), json!(mode))
        })
        .collect();
    let mut tx = pool.begin().await.expect("begin");
    let written = settings::put(
        &mut tx,
        device,
        &format!("bot.{bot}.approvals"),
        &Value::Object(policy),
        false,
    )
    .await;
    assert_eq!(written, Ok(true), "store approvals of bot {bot}");
    tx.commit().await.expect("commit approvals");
}
