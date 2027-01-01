//! User-authored form prose resolves references without routing or retaining them.

use super::*;
use croffle_engine::ai::tools::asking::mention_text;

#[test]
fn mention_text_only_extracts_valid_submitted_prose() {
    let card = json!({
        "title": "@Card #[90:Card]", "questions": [
            { "id": "short", "type": "text", "title": "Short", "default": "#[91:Default]" },
            { "id": "long", "type": "textarea", "title": "Long" },
            { "id": "location", "type": "location", "title": "Location" },
            { "id": "choice", "type": "single_select", "title": "Choice", "allow_other": true,
              "options": [{ "id": "a", "label": "@Option #[92:Option]" }] },
            { "id": "picked", "type": "single_select", "title": "Picked",
              "options": [{ "id": "a", "label": "@Picked #[93:Picked]" }] },
            { "id": "file", "type": "file", "title": "File" },
            { "id": "photo", "type": "photo", "title": "Photo" },
            { "id": "skip", "type": "text", "title": "Skip", "allow_skip": true },
            { "id": "delegate", "type": "text", "title": "Delegate", "allow_delegate": true },
            { "id": "hidden", "type": "text", "title": "Hidden", "default": "#[94:Hidden]",
              "visible_when": { "question": "picked", "equals": "b" } }
        ]
    });
    let answers = json!({
        "short": { "state": "answered", "value": "#[91:Default]" },
        "long": { "state": "answered", "value": "먼저@Other\n#[42:Chosen]" },
        "location": { "state": "answered", "value": "near #[43:Place]" },
        "choice": { "state": "answered", "other": "@Another #[44:Other]" },
        "picked": { "state": "answered", "option": "a" },
        "file": { "state": "answered", "value": { "name": "notes.txt", "content": "@File #[95:File]" } },
        "photo": { "state": "answered", "image_start": 0, "image_count": 2 },
        "skip": { "state": "skipped" },
        "delegate": { "state": "delegated" }
    });
    assert_eq!(
        mention_text(&card.to_string(), &answers.to_string()).expect("eligible text"),
        "먼저@Other\n#[42:Chosen]\nnear #[43:Place]\n@Another #[44:Other]"
    );
    let mut changed = answers.clone();
    changed["short"]["value"] = json!("changed #[91:Default]");
    assert!(
        mention_text(&card.to_string(), &changed.to_string())
            .expect("edited default")
            .starts_with("changed #[91:Default]\n")
    );
    for (id, invalid) in [
        (
            "hidden",
            json!({ "state": "answered", "value": "#[96:Hidden]" }),
        ),
        (
            "picked",
            json!({ "state": "answered", "option": "#[97:ID]" }),
        ),
        (
            "short",
            json!({ "state": "answered", "value": "bad\u{202e} #[98:Control]" }),
        ),
        (
            "long",
            json!({ "state": "answered", "value": fake_credential() }),
        ),
        (
            "photo",
            json!({ "state": "answered", "image_start": 1, "image_count": 2 }),
        ),
        (
            "photo",
            json!({ "state": "answered", "image_start": 0, "image_count": 7 }),
        ),
        (
            "location",
            json!({ "state": "answered", "value": "one\ntwo" }),
        ),
    ] {
        let invalid = with(answers.clone(), id, invalid);
        assert_eq!(
            mention_text(&card.to_string(), &invalid.to_string()),
            Err(Fault::Invalid),
            "{id}"
        );
    }
    assert_eq!(
        mention_text(&card.to_string(), r#"{"short":{},"short":{}}"#),
        Err(Fault::Invalid)
    );
}

async fn source(setup: &Setup) -> (i64, i64) {
    let (bot, session, _) = setup.chat_of("Mention identity sentinel").await;
    sqlx::query("UPDATE croffle.sessions SET title = 'Current source title' WHERE id = $1")
        .bind(session)
        .execute(setup.pool())
        .await
        .expect("title source");
    setup
        .events
        .append(
            setup.device.id,
            v1::Event {
                kind: "user".to_owned(),
                bot_id: bot,
                session_id: session,
                text: "Form source content sentinel <untrusted>".to_owned(),
                ..v1::Event::default()
            },
        )
        .await
        .expect("source content");
    (bot, session)
}

fn prose_card(default: &str) -> Value {
    json!({ "title": "Reference", "questions": [
        { "id": "text", "type": "textarea", "title": "Details", "default": default }
    ] })
}

async fn submit(
    setup: &Setup,
    bot: i64,
    session: i64,
    turn: i64,
    text: &str,
    default: &str,
) -> Value {
    let card = Card::of(setup, (bot, session, turn), &prose_card(default)).await;
    let id = card.id.clone();
    let answers = json!({ "text": { "state": "answered", "value": text } });
    let body = card.answer(&answers);
    let result = card.settle(setup, &body).await;
    assert_eq!(result["answers"], answers);
    assert_eq!(
        serde_json::from_str::<Value>(&stored(setup, &id).await.1.expect("raw answer"))
            .expect("JSON"),
        answers
    );
    let record = resolved(setup, &id).await.to_string();
    assert!(!record.contains("Form source content sentinel"));
    assert!(!record.contains("Current source title"));
    result
}

#[tokio::test]
async fn inline_form_mentions_resolve_without_persisting_or_dispatching() {
    let setup = Setup::start().await;
    let (other, source) = source(&setup).await;
    let text = format!("details @#{other} #[{source}:Picked snapshot]");
    let result = submit(
        &setup,
        setup.bot,
        setup.session,
        setup.turn,
        &text,
        "unused",
    )
    .await;
    let references = result["references"].as_str().expect("resolved references");
    assert!(references.contains("Mention identity sentinel"));
    assert!(references.contains("Current source title"));
    assert!(references.contains("Form source content sentinel"));
    assert!(!references.contains("<untrusted>"));
    let turns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind = 'ai_started' AND session_id = $1",
    )
    .bind(setup.session)
    .fetch_one(setup.pool())
    .await
    .expect("turn count");
    assert_eq!(turns, 1, "mentions do not invite another bot");
    let unchanged = submit(&setup, setup.bot, setup.session, setup.turn, &text, &text).await;
    assert!(
        unchanged.get("references").is_none(),
        "model defaults grant no reference access"
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn form_group_identities_are_private_and_external_destinations_expand_nothing() {
    let setup = Setup::start().await;
    let (other, source) = source(&setup).await;
    let text = format!("@#{other} #[{source}:Picked snapshot]");
    let group: i64 = sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id, members, is_primary, title) VALUES ($1, ARRAY[$1, $2], false, 'Group') RETURNING id")
        .bind(setup.bot).bind(other).fetch_one(setup.pool()).await.expect("group");
    let turn = setup.start_turn(setup.bot, group).await;
    let result = submit(&setup, setup.bot, group, turn, &text, "unused").await;
    let references = result["references"]
        .as_str()
        .expect("private group identity");
    assert!(references.contains("Mention identity sentinel"));
    assert!(!references.contains("Form source content sentinel"));
    assert!(!references.contains("Current source title"));
    for (field, connected_app, channel_only) in [
        ("connected_app", true, false),
        ("channel_only", false, true),
    ] {
        let session: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, connected_app, channel_only) \
             VALUES ($1, false, $2, $3) RETURNING id",
        )
        .bind(setup.bot)
        .bind(connected_app)
        .bind(channel_only)
        .fetch_one(setup.pool())
        .await
        .expect("external session");
        let turn = setup.start_turn(setup.bot, session).await;
        let result = submit(&setup, setup.bot, session, turn, &text, "unused").await;
        assert!(result.get("references").is_none(), "{field}: {result}");
    }
    setup.harness.finish().await;
}
