//! Pictures of an automatic answer, those of `/images` and those the model
//! itself produced, are posted where the answer goes.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::*;
use crate::channels::testing::uploaded;

const ROOM_600: &str = "channels/600/messages";

/// The files `name` posted since the last look, with where they went.
fn posted(live: &Live, name: &str) -> Vec<(String, Vec<u8>)> {
    let raw = std::mem::take(&mut *live.fake.raw.lock().expect("raw"));
    raw.into_iter()
        .map(|(path, body)| {
            let file = uploaded(&body, name).expect("the picture").to_vec();
            (path, file)
        })
        .collect()
}

/// The texts posted since the last look.
fn texts_posted(live: &Live) -> Vec<String> {
    let calls = live.calls().into_iter();
    calls
        .filter_map(|(_, body)| body["content"].as_str().map(str::to_owned))
        .collect()
}

fn drawn() -> Vec<u8> {
    STANDARD.decode(DRAWN).expect("a picture")
}

#[tokio::test]
async fn an_images_request_posts_in_the_answered_thread() {
    let live = with_setup(false, "auto").await;
    let request =
        format!(r#"/images {{"images":["data:image/png;base64,{DRAWN}"],"caption":"A dot"}}"#);
    let broken = r#"/images {"images":["data:image/png;base64,bm90IGFuIGltYWdl"]}"#;
    live.look_up(&[&request, &request, broken]);
    live.process(&live.state, &connect_request("600"))
        .await
        .expect("answer");
    assert_eq!(
        live.replies(),
        [
            Ok(r#"{"sent":1}"#.to_owned()),
            // As for any other write, one answer posts the same thing once.
            Err("conflict".to_owned()),
            Err("invalid".to_owned()),
        ]
    );
    let raw = live.fake.raw.lock().expect("raw").clone();
    assert!(String::from_utf8_lossy(&raw[0].1).contains("A dot"));
    let sent = posted(&live, "image-1.png");
    assert_eq!(sent, [(ROOM_600.to_owned(), drawn())]);
    assert_eq!(texts_posted(&live), ["Done."]);
    live.db.drop().await;
}

#[tokio::test]
async fn a_picture_of_the_model_comes_with_its_answer() {
    let live = with_setup(false, "auto").await;
    draw(&live);
    live.process(&live.state, &connect_request("600"))
        .await
        .expect("answer");
    let sent = posted(&live, "image-1.png");
    assert_eq!(sent, [(ROOM_600.to_owned(), drawn())]);
    assert_eq!(texts_posted(&live), ["Done."]);
    let log: Vec<String> = sqlx::query_scalar(
        "SELECT text FROM croffle.events WHERE kind IN ('ai_tool', 'result') ORDER BY cursor",
    )
    .fetch_all(&live.db.pool)
    .await
    .expect("the log");
    assert_eq!(log, ["/discord upload", "ok"]);

    // It can be the whole answer.
    fs::write(live.dir.path().join("answer"), "").expect("say nothing");
    live.process(&live.state, &connect_request("601"))
        .await
        .expect("the picture is the answer");
    assert_eq!(posted(&live, "image-1.png").len(), 1);
    assert!(texts_posted(&live).is_empty());
    let last = shown(&live.db).await.pop().expect("an event").1;
    assert!(last.starts_with("discord 601 out "), "{last}");
    live.db.drop().await;
}

#[tokio::test]
async fn a_picture_that_cannot_be_posted_costs_no_answer() {
    // Turned off for the bot, or denied by the user.
    let mut live = with_setup(false, "auto").await;
    draw(&live);
    permissions(&mut live, &[("files.upload", false)]).await;
    live.process(&live.state, &connect_request("600"))
        .await
        .expect("answer");
    let lost = "Done.\n\n(그림을 여기에 올리지 못했어요.)";
    assert_eq!(texts_posted(&live), [lost]);

    permissions(&mut live, &[]).await;
    approve(&live, "channels", "manual").await;
    let denying = async {
        let (id, action, _) = timeout(Duration::from_secs(10), async {
            loop {
                if let Some(asked) = approvals(&live).await.pop() {
                    return asked;
                }
                sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("an approval");
        assert!(action.contains("generated"), "{action}");
        live.state
            .chat
            .decide(live.c.sponsor, id, false)
            .await
            .expect("deny the picture");
    };
    let asked = connect_request("601");
    let ((), answered) = tokio::join!(denying, live.process(&live.state, &asked));
    answered.expect("answer");
    assert_eq!(texts_posted(&live).last().map(String::as_str), Some(lost));
    assert!(live.fake.raw.lock().expect("raw").is_empty());
    live.db.drop().await;
}
