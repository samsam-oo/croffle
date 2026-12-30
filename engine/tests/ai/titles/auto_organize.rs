//! Automatic first-message filing and its account-wide switch, over HTTP
//! and the real database. Helpers are fake; no external model is used.

use super::*;

const CHOICE: &str = "/api/chat/auto-organize";

async fn folder(env: &Env, chat: i64) -> Option<i64> {
    sqlx::query_scalar("SELECT folder_id FROM croffle.sessions WHERE id = $1")
        .bind(chat)
        .fetch_one(&env.pool)
        .await
        .expect("chat folder")
}

async fn make_folder(env: &Env, title: &str, parent: Option<i64>) -> i64 {
    let id = env.change(json!({"op":"folder", "title":title})).await;
    if let Some(parent) = parent {
        env.change(json!({"op":"move", "kind":"folder", "id":id, "folder_id":parent}))
            .await;
    }
    id
}

#[tokio::test(flavor = "multi_thread")]
async fn automatic_choice_is_default_on_strict_authenticated_and_account_wide() {
    let env = Env::start().await;
    let bearer = format!("Authorization: Bearer {}", env.key);
    support::request(env.server.addr(), "GET", CHOICE, &[])
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    support::request(env.server.addr(), "GET", CHOICE, &[&bearer])
        .await
        .assert_json(200, r#"{"enabled":true}"#);
    for body in [
        json!({}),
        json!({"enabled":null}),
        json!({"enabled":1}),
        json!({"enabled":true,"extra":false}),
    ] {
        support::request_with_body(
            env.server.addr(),
            "POST",
            CHOICE,
            &[JSON, &bearer],
            &body.to_string(),
        )
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    }
    let token = env.auth.issue(Kind::Node).await.expect("node token");
    let node = env
        .auth
        .redeem(&token, Kind::Node, IpAddr::V4(Ipv4Addr::new(192, 0, 2, 3)))
        .await
        .expect("node");
    let node_bearer = format!("Authorization: Bearer {}", node.key);
    support::request(env.server.addr(), "GET", CHOICE, &[&node_bearer])
        .await
        .assert_json(403, r#"{"error":"forbidden"}"#);
    support::request_with_body(
        env.server.addr(),
        "POST",
        CHOICE,
        &[JSON, &node_bearer],
        r#"{"enabled":false}"#,
    )
    .await
    .assert_json(403, r#"{"error":"forbidden"}"#);
    assert_eq!(
        env.post(CHOICE, &json!({"enabled":false})).await,
        json!({"enabled":false})
    );
    let (other, key) = pair(&env.auth, 2).await;
    support::request(
        env.server.addr(),
        "GET",
        CHOICE,
        &[&format!("Authorization: Bearer {key}")],
    )
    .await
    .assert_json(200, r#"{"enabled":false}"#);
    let stored: bool = sqlx::query_scalar(
        "SELECT value = 'false'::jsonb AND updated_by = $1 FROM croffle.settings WHERE key = 'chats.auto_organize'",
    ).bind(env.device).fetch_one(&env.pool).await.expect("registered boolean setting");
    assert!(stored);
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind = 'settings_changed' AND text = 'chats.auto_organize'",
    ).fetch_one(&env.pool).await.expect("setting events");
    assert_eq!(events, 1);
    env.auth.revoke(other).await.expect("revoke device");
    support::request(
        env.server.addr(),
        "GET",
        CHOICE,
        &[&format!("Authorization: Bearer {key}")],
    )
    .await
    .assert_json(401, r#"{"error":"unauthorized"}"#);

    let disabled = env.new_chat(&[], "New chat").await;
    env.fakes.title("Rust ownership");
    env.say(disabled, "Explain Rust ownership").await;
    env.post(CHOICE, &json!({"enabled":true})).await;
    env.say(disabled, "And borrowing").await;
    let enabled = env.new_chat(&[], "New chat").await;
    env.say(enabled, "Explain Rust ownership again").await;
    env.titled(enabled, "Rust ownership").await;
    assert_eq!(env.openings(), ["Explain Rust ownership again"]);
    assert_eq!(env.title(disabled).await, "Explain Rust ownership");
    assert_eq!(folder(&env, disabled).await, None);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn automatic_unchanged_choice_preserves_pending_titles_and_malformed_settings_fail_closed() {
    let env = Env::start().await;
    let chat = env.new_chat(&[], "New chat").await;
    env.fakes.title("Rust ownership");
    env.fakes.hold_titles();
    env.say(chat, "Explain Rust ownership").await;
    env.asked(1).await;
    env.post(CHOICE, &json!({"enabled":true})).await;
    env.fakes.release_titles();
    env.titled(chat, "Rust ownership").await;
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind = 'settings_changed' \
            AND text = 'chats.auto_organize'",
    )
    .fetch_one(&env.pool)
    .await
    .expect("no change notice for unchanged default");
    assert_eq!(events, 0);

    env.post(CHOICE, &json!({"enabled":false})).await;
    env.post(CHOICE, &json!({"enabled":false})).await;
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind = 'settings_changed' \
            AND text = 'chats.auto_organize'",
    )
    .fetch_one(&env.pool)
    .await
    .expect("one notice for one actual change");
    assert_eq!(events, 1);

    sqlx::query(
        "UPDATE croffle.settings SET value = '[]'::jsonb \
            WHERE key = 'chats.auto_organize'",
    )
    .execute(&env.pool)
    .await
    .expect("simulate malformed stored setting");
    let bearer = format!("Authorization: Bearer {}", env.key);
    support::request(env.server.addr(), "GET", CHOICE, &[&bearer])
        .await
        .assert_json(503, r#"{"error":"unavailable"}"#);
    support::request_with_body(
        env.server.addr(),
        "POST",
        CHOICE,
        &[JSON, &bearer],
        r#"{"enabled":true}"#,
    )
    .await
    .assert_json(503, r#"{"error":"unavailable"}"#);
    let malformed = env.new_chat(&[], "New chat").await;
    env.say(malformed, "Another opening").await;
    assert_eq!(env.openings(), ["Explain Rust ownership"]);
    assert_eq!(env.title(malformed).await, "Another opening");
    assert_eq!(folder(&env, malformed).await, None);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn automatic_first_message_reuses_nested_folder_without_extra_helper_or_reordering() {
    let env = Env::start().await;
    let root = make_folder(&env, "Programming", None).await;
    let nested = make_folder(&env, "Rust", Some(root)).await;
    let placed = env.new_chat(&[], "Rust lifetimes").await;
    env.change(json!({"op":"move","kind":"chat","id":placed,"folder_id":root}))
        .await;
    let chat = env.new_chat(&[], "New chat").await;
    let before = env.tree_events().await;
    env.fakes.title("Rust ownership");
    env.say(chat, "Explain Rust ownership").await;
    env.titled(chat, "Rust ownership").await;
    assert_eq!(folder(&env, chat).await, Some(nested));
    assert_eq!(folder(&env, placed).await, Some(root));
    assert_eq!(env.tree_events().await, before + 1);
    env.say(chat, "Now discuss gardening").await;
    assert_eq!(folder(&env, chat).await, Some(nested));
    assert_eq!(env.openings(), ["Explain Rust ownership"]);
    assert!(env.fakes.lines("review-claude-alpha").is_empty());
    let changed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.chat_order) OR EXISTS (SELECT 1 FROM croffle.chat_organized)",
    ).fetch_one(&env.pool).await.expect("no broad organization");
    assert!(!changed);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn automatic_new_folder_needs_recurring_titles_and_moves_only_the_new_chat() {
    let env = Env::start().await;
    let first = env.new_chat(&[], "Orchid watering").await;
    let single = env.new_chat(&[], "New chat").await;
    env.fakes.title("Orchid sunlight");
    env.say(single, "Orchid sunlight").await;
    env.titled(single, "Orchid sunlight").await;
    assert_eq!(
        folder(&env, single).await,
        None,
        "one past title is too little evidence"
    );
    let recurring = env.new_chat(&[], "New chat").await;
    env.fakes.title("Orchid pruning");
    env.say(recurring, "Orchid pruning").await;
    env.titled(recurring, "Orchid pruning").await;
    let made = folder(&env, recurring)
        .await
        .expect("recurring topic folder");
    let title: String = sqlx::query_scalar("SELECT title FROM croffle.chat_folders WHERE id = $1")
        .bind(made)
        .fetch_one(&env.pool)
        .await
        .expect("folder title");
    assert_eq!(title, "orchid");
    assert_eq!(folder(&env, first).await, None);
    assert_eq!(folder(&env, single).await, None);
    assert_eq!(env.openings(), ["Orchid sunlight", "Orchid pruning"]);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn automatic_filing_honors_pending_manual_placements_and_archived_ancestors() {
    let env = Env::start().await;
    let root = make_folder(&env, "Programming", None).await;
    let rust = make_folder(&env, "Rust", Some(root)).await;
    let manual = make_folder(&env, "My picks", None).await;
    for (n, destination) in [None, Some(manual)].into_iter().enumerate() {
        let chat = env.new_chat(&[], "New chat").await;
        env.fakes.title("Rust ownership");
        env.fakes.hold_titles();
        env.say(chat, "Explain Rust ownership").await;
        env.asked(n + 1).await;
        env.change(json!({"op":"move","kind":"chat","id":chat,"folder_id":destination}))
            .await;
        env.fakes.release_titles();
        env.titled(chat, "Rust ownership").await;
        assert_eq!(folder(&env, chat).await, destination);
        // Keep the later archived-path case independent of the member-topic
        // match this title would otherwise supply to the manual folder.
        env.rename(chat, "Personal selection").await;
    }
    let reordered = env.new_chat(&[], "New chat").await;
    let target = env.new_chat(&[], "Manual target").await;
    env.fakes.hold_titles();
    env.say(reordered, "Explain Rust ownership").await;
    env.asked(3).await;
    env.change(json!({"op":"reorder","kind":"chat","id":reordered,
        "target_kind":"chat","target_id":target,"after":true}))
        .await;
    env.fakes.release_titles();
    env.titled(reordered, "Rust ownership").await;
    assert_eq!(folder(&env, reordered).await, None);

    let archived = env.new_chat(&[], "New chat").await;
    env.fakes.hold_titles();
    env.say(archived, "Explain Rust ownership").await;
    env.asked(4).await;
    env.change(json!({"op":"archive","kind":"folder","id":root,"archived":true}))
        .await;
    env.fakes.release_titles();
    env.titled(archived, "Rust ownership").await;
    assert_ne!(folder(&env, archived).await, Some(rust));
    assert_eq!(folder(&env, archived).await, None);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn automatic_filing_uses_member_topics_but_never_guesses_between_branches() {
    let env = Env::start().await;
    let opaque = make_folder(&env, "Q3", None).await;
    let member = env.new_chat(&[], "Orchid watering calendar").await;
    env.change(json!({"op":"move","kind":"chat","id":member,"folder_id":opaque}))
        .await;
    let chat = env.new_chat(&[], "New chat").await;
    env.fakes.title("Orchid watering routine");
    env.say(chat, "Orchid watering routine").await;
    env.titled(chat, "Orchid watering routine").await;
    assert_eq!(folder(&env, chat).await, Some(opaque));
    assert_eq!(folder(&env, member).await, Some(opaque));

    let a = make_folder(&env, "Personal", None).await;
    let b = make_folder(&env, "Professional", None).await;
    make_folder(&env, "Rust", Some(a)).await;
    make_folder(&env, "Rust", Some(b)).await;
    let ambiguous = env.new_chat(&[], "New chat").await;
    env.fakes.title("Rust ownership");
    env.say(ambiguous, "Explain Rust ownership").await;
    env.titled(ambiguous, "Rust ownership").await;
    assert_eq!(folder(&env, ambiguous).await, None);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn automatic_filing_keeps_creation_placement_when_shown_again_and_a_pending_pin() {
    let env = Env::start().await;
    make_folder(&env, "Rust", None).await;
    let personal = make_folder(&env, "Personal", None).await;
    let placed = env
        .change(json!({"op":"chat","bot_id":env.bot,"members":[],
        "title":"New chat","folder_id":personal}))
        .await;
    env.change(json!({"op":"archive","kind":"folder","id":personal,"archived":true}))
        .await;
    env.change(json!({"op":"hide","id":placed,"hidden":true}))
        .await;
    env.fakes.title("Rust ownership");
    env.say(placed, "Explain Rust ownership").await;
    env.titled(placed, "Rust ownership").await;
    assert_eq!(
        folder(&env, placed).await,
        None,
        "showing again leaves a user-selected archived folder for root, not a guessed folder"
    );
    let by_hand: bool =
        sqlx::query_scalar("SELECT placed_by_hand FROM croffle.sessions WHERE id = $1")
            .bind(placed)
            .fetch_one(&env.pool)
            .await
            .expect("creation placement persists");
    assert!(by_hand);

    let pinned = env.new_chat(&[], "New chat").await;
    env.fakes.hold_titles();
    env.say(pinned, "Explain Rust ownership").await;
    env.asked(2).await;
    env.change(json!({"op":"pin","id":pinned,"pinned":true}))
        .await;
    env.fakes.release_titles();
    env.titled(pinned, "Rust ownership").await;
    assert_eq!(folder(&env, pinned).await, None);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn automatic_toggle_off_during_helper_discards_title_and_filing_but_not_manual_organize() {
    let env = Env::start().await;
    make_folder(&env, "Rust", None).await;
    let pending = env.new_chat(&[], "New chat").await;
    env.fakes.title("Rust ownership");
    env.fakes.hold_titles();
    env.say(pending, "Opening message").await;
    env.asked(1).await;
    env.post(CHOICE, &json!({"enabled":false})).await;
    env.fakes.release_titles();
    env.answered(1).await;
    // Turning back on cannot revive work started under an older choice.
    env.post(CHOICE, &json!({"enabled":true})).await;
    let barrier = env.new_chat(&[], "New chat").await;
    env.fakes.title("Unrelated pottery");
    env.say(barrier, "Pottery").await;
    env.titled(barrier, "Unrelated pottery").await;
    assert_eq!(env.title(pending).await, "Opening message");
    assert_eq!(folder(&env, pending).await, None);
    env.post(CHOICE, &json!({"enabled":false})).await;
    let a = env.new_chat(&[], "Orchid watering").await;
    let b = env.new_chat(&[], "Orchid pruning").await;
    env.fakes.review(r#"{"folders":[]}"#);
    env.post(TREE, &json!({"op":"organize"})).await;
    assert!(folder(&env, a).await.is_some());
    assert_eq!(folder(&env, a).await, folder(&env, b).await);
    env.finish().await;
}
