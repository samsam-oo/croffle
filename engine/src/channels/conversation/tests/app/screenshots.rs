//! An automatic answer sends the screenshot its own turn took to the
//! conversation it answers, on Discord and on Slack.

use super::*;
use crate::channels::testing::{JPEG, Screen, last_call, png, uploaded};

const SCREENSHOT: &str = r#"/computer {"type":"screenshot"}"#;

async fn with_app_tools(provider: &str) -> Live {
    let rules = json!({
        "receive_only": false, "reply": "thread", "typing": false, "app_tools": true,
    });
    Live::with("Here it is.", provider, rules).await
}

/// Processes `m` with an AI that takes `image` and uploads it as `name` by
/// the number its call was given; returns that upload.
async fn send_screen(
    live: &Live,
    screen: &mut Screen,
    m: &Incoming,
    name: &str,
    image: &[u8],
) -> String {
    live.look_up(&[SCREENSHOT]);
    let capturing = async {
        let id = screen.asked().await;
        let file = json!({ "name": name, "screenshot": last_call(&live.db.pool).await });
        let upload = json!({ "op": "upload", "files": [file] });
        let upload = format!("/{} {upload}", live.c.config.provider);
        // The CLI reads its next line once it has the answer to the first.
        live.look_up(&[SCREENSHOT, &upload]);
        screen.answer(id, image).await;
        (file, upload)
    };
    let ((file, upload), answered) = tokio::join!(capturing, live.process(&live.state, m));
    answered.expect("answer");
    let replies = live.replies();
    let [Ok(captured), Ok(_)] = replies.as_slice() else {
        panic!("a screenshot and its upload: {replies:?}");
    };
    assert!(captured.contains(&file.to_string()), "{captured}");
    upload
}

/// The calls the platform got since the last look that sent no JSON.
fn raw(live: &Live) -> Vec<(String, Bytes)> {
    std::mem::take(&mut *live.fake.raw.lock().expect("raw"))
}

#[tokio::test]
async fn a_discord_answer_posts_its_screenshot_which_the_next_turn_cannot() {
    let live = with_app_tools("discord").await;
    let mut screen = Screen::link(&live.state).await;
    let image = png(1);
    let asked = connect_request("600");
    let upload = send_screen(&live, &mut screen, &asked, "screen.png", &image).await;
    let sent = raw(&live);
    let [(path, body)] = sent.as_slice() else {
        panic!("one upload: {sent:?}");
    };
    assert_eq!(path, "channels/600/messages");
    assert_eq!(uploaded(body, "screen.png"), Some(image.as_slice()));

    live.look_up(&[&upload]);
    live.process(&live.state, &connect_request("601"))
        .await
        .expect("a refused upload does not fail the answer");
    let replies = live.replies();
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[2], Err("conflict".to_owned()));
    assert!(raw(&live).is_empty());
    live.db.drop().await;
}

#[tokio::test]
async fn a_slack_answer_posts_its_screenshot_in_the_thread() {
    const ASKED: &str = "1700000000.000311";
    let live = with_app_tools("slack").await;
    let mut screen = Screen::link(&live.state).await;
    let target = live.api.join("/upload/screen").expect("URL");
    live.fake.answer(
        "files.getUploadURLExternal",
        Duration::ZERO,
        json!({ "ok": true, "file_id": "F0FAKESHOT", "upload_url": target.as_str() }),
    );
    send_screen(&live, &mut screen, &asked_as(ASKED), "screen.jpg", &JPEG).await;

    let sent = raw(&live);
    let [(_, ticket), (path, body), (complete, form)] = sent.as_slice() else {
        panic!("the three steps of one upload: {sent:?}");
    };
    let field = |form: &[u8], name: &str| {
        url::form_urlencoded::parse(form)
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    assert_eq!(field(ticket, "filename").as_deref(), Some("screen.jpg"));
    assert_eq!((path.as_str(), &body[..]), ("/upload/screen", &JPEG[..]));
    assert_eq!(complete, "files.completeUploadExternal");
    assert_eq!(field(form, "channel_id").as_deref(), Some(LIVE_ROOM));
    assert_eq!(field(form, "thread_ts").as_deref(), Some(ASKED));
    live.db.drop().await;
}
