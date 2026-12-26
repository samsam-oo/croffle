//! A screenshot the turn took is posted under the number its call was given:
//! from memory, with no file or command of a node, under the approvals and
//! permissions of any upload.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::*;
use crate::channels::testing::{Screen, last_call, png, uploaded};

const SCREENSHOT: &str = r#"/computer {"type":"screenshot"}"#;

/// Takes any upload and keeps its body in base64.
async fn keep(State((calls, _)): State<Mock>, uri: Uri, body: Bytes) -> impl IntoResponse {
    let call = (uri.path().to_owned(), STANDARD.encode(&body).into());
    calls.lock().expect("calls").push(call);
    let json = [(header::CONTENT_TYPE, "application/json")];
    (json, json!({"id": DISCORD_POSTED}).to_string())
}

/// An engine whose Discord is [`keep`], and a node with a screen.
async fn start() -> (Engine, Screen) {
    let engine = Engine::serve(Router::new().fallback(keep)).await;
    let screen = Screen::link(&engine.state).await;
    (engine, screen)
}

/// The file the engine offers for the PNG captured by the call at `cursor`.
fn file(cursor: i64) -> Value {
    json!({"name": "screen.png", "screenshot": cursor})
}

fn upload(cursor: i64) -> String {
    let request = json!({"op": "upload", "channel": DISCORD_ROOM, "files": [file(cursor)]});
    format!("/discord {request}")
}

impl Engine {
    /// Has `turn` take `image`; returns the number to send it by.
    async fn capture(
        &self,
        screen: &mut Screen,
        turn: Turn,
        focus: &Arc<Focus>,
        image: &[u8],
    ) -> i64 {
        let action = SCREENSHOT.to_owned();
        let call = self.spawn_with(Arc::clone(focus), turn, ApprovalMode::Auto, action);
        let id = screen.asked().await;
        let cursor = last_call(&self.database.pool).await;
        screen.answer(id, image).await;
        let answer = call.ended().await.expect("a screenshot");
        assert!(answer.contains(&file(cursor).to_string()), "{answer}");
        cursor
    }

    async fn upload(&self, turn: Turn, focus: &Arc<Focus>, cursor: i64) -> Result<Value, Fault> {
        let focus = Arc::clone(focus);
        self.spawn_with(focus, turn, ApprovalMode::Auto, upload(cursor))
            .json()
            .await
    }

    /// Expects that Discord got `image` once in its room, and nothing else.
    fn posted(&self, image: &[u8]) {
        let calls = self.calls();
        let [(path, body)] = calls.as_slice() else {
            panic!("one upload: {calls:?}");
        };
        assert_eq!(*path, format!("/api/channels/{DISCORD_ROOM}/messages"));
        let body = STANDARD.decode(body.as_str().expect("a body"));
        let body = body.expect("base64");
        assert_eq!(uploaded(&body, "screen.png"), Some(image));
    }
}

#[tokio::test]
async fn a_screenshot_is_posted_byte_for_byte_after_both_approvals() {
    let (engine, mut screen) = start().await;
    let turn = engine.bot("Owner").await;
    engine.discord(turn.bot).await;
    let focus = Arc::<Focus>::default();
    let run = |action| engine.spawn_with(Arc::clone(&focus), turn, ApprovalMode::Manual, action);
    let image = png(1);

    let call = run(SCREENSHOT.to_owned());
    let (approval, shown) = engine.approval(turn).await;
    assert_eq!(shown, SCREENSHOT);
    let cursor = last_call(&engine.database.pool).await;
    engine.decide(approval, true).await;
    let id = screen.asked().await;
    screen.answer(id, &image).await;
    let answer = call.ended().await.expect("a screenshot");
    assert!(answer.contains(&file(cursor).to_string()), "{answer}");

    let call = run(upload(cursor));
    let (approval, shown) = engine.approval(turn).await;
    let review = shown.strip_prefix("/discord ").expect("an upload");
    let review: Value = serde_json::from_str(review).expect("a review");
    assert_eq!(review["channel"], DISCORD_ROOM);
    let origin = json!({"type": "screenshot", "cursor": cursor});
    assert_eq!(
        review["sources"],
        json!([{"name": "screen.png", "origin": origin}])
    );
    assert!(engine.calls().is_empty(), "nothing leaves before the OK");
    engine.decide(approval, true).await;
    assert_eq!(call.json().await, Ok(json!({"message": DISCORD_POSTED})));
    engine.posted(&image);

    // The picture itself is stored nowhere.
    let encoded = STANDARD.encode(&image);
    let log = engine.log(turn).await;
    assert!(log.iter().all(|(_, text)| !text.contains(&encoded)));
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.chat_images")
        .fetch_one(&engine.database.pool)
        .await
        .expect("count the stored images");
    assert_eq!(stored, 0);
    engine.finish().await;
}

#[tokio::test]
async fn a_screenshot_needs_the_permissions_for_uploads_and_for_images() {
    let (engine, mut screen) = start().await;
    let turn = engine.bot("Owner").await;
    let mut c = engine.discord(turn.bot).await;
    let focus = Arc::default();
    let image = png(1);
    let cursor = engine.capture(&mut screen, turn, &focus, &image).await;

    for denied in ["files.source.image", "files.upload"] {
        let rules = [(denied.to_owned(), false)].into();
        c = engine
            .change(&c, |config| {
                config.permissions.insert(turn.bot, rules);
            })
            .await;
        let refused = engine.upload(turn, &focus, cursor).await;
        assert_eq!(refused, Err(Fault::Forbidden), "{denied}");
        assert!(engine.calls().is_empty(), "{denied}");
    }

    // A refusal does not use the screenshot up.
    engine.change(&c, |config| config.permissions.clear()).await;
    assert!(engine.upload(turn, &focus, cursor).await.is_ok());
    engine.posted(&image);
    engine.finish().await;
}

#[tokio::test]
async fn a_replaced_screenshot_is_not_sent_nor_the_newer_one_in_its_place() {
    let (engine, mut screen) = start().await;
    let turn = engine.bot("Owner").await;
    engine.discord(turn.bot).await;
    let focus = Arc::default();
    let first = engine.capture(&mut screen, turn, &focus, &png(1)).await;
    let second = engine.capture(&mut screen, turn, &focus, &png(2)).await;

    let stale = engine.upload(turn, &focus, first).await;
    assert_eq!(stale, Err(Fault::Conflict));
    assert!(engine.calls().is_empty());
    assert!(engine.upload(turn, &focus, second).await.is_ok());
    engine.posted(&png(2));
    engine.finish().await;
}
