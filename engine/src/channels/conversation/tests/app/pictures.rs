//! Pictures of an automatic answer, those of `/images` and those the model
//! itself produced, are posted where the answer goes.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::*;
use crate::channels::testing::{codex, uploaded};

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

/// Puts a fake `codex` beside the CLI of `live`, with an account that makes
/// pictures; answers its ID.
async fn painter(live: &Live) -> i64 {
    let dir = live.dir.path();
    let (cli, claude) = (dir.join("claude"), dir.join("claude-itself"));
    fs::rename(&cli, &claude).expect("move the CLI");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in login | app-server) exec '{}' \"$@\" ;; esac\n\
         exec '{}' \"$@\"\n",
        codex(dir).display(),
        claude.display(),
    );
    fs::write(&cli, script).expect("write the CLI");
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).expect("chmod");
    sqlx::query_scalar(
        "INSERT INTO croffle.ai_accounts (provider, label, dir) \
         VALUES ('codex', 'painter', repeat('b', 32)) RETURNING id",
    )
    .fetch_one(&live.db.pool)
    .await
    .expect("add an account")
}

/// Sets what that `codex` does in each turn from now on.
fn plan(live: &Live, plan: &str) {
    fs::write(live.dir.path().join("plan"), plan).expect("a plan");
}

/// The calls of every turn and their outcomes so far.
async fn steps(live: &Live) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT text FROM croffle.events WHERE kind IN ('ai_tool', 'result', 'error') \
         ORDER BY cursor",
    )
    .fetch_all(&live.db.pool)
    .await
    .expect("the log")
}

/// A bot on Claude has a picture made and posted, and none where it may not
/// post it.
#[tokio::test]
async fn a_picture_a_bot_has_made_is_posted_with_its_caption() {
    let mut live = with_setup(false, "auto").await;
    let account = painter(&live).await;
    plan(&live, &format!("begin; picture '{DRAWN}'; answer DONE"));
    live.look_up(&[r#"/images {"op":"generate","prompt":"A dot","caption":"A red dot"}"#]);
    live.process(&live.state, &connect_request("600"))
        .await
        .expect("answer");
    assert_eq!(
        live.replies(),
        [Ok(r#"{"sent":1,"account":"painter"}"#.to_owned())]
    );
    let raw = live.fake.raw.lock().expect("raw").clone();
    assert!(String::from_utf8_lossy(&raw[0].1).contains("A red dot"));
    let sent = posted(&live, "image-1.png");
    assert_eq!(sent, [(ROOM_600.to_owned(), drawn())]);
    let made = format!(r#"{{"account":{account}}}"#);
    let log = ["/images generate", made.as_str(), "/discord upload", "ok"];
    assert_eq!(steps(&live).await, log);

    permissions(&mut live, &[("files.source.image", false)]).await;
    live.process(&live.state, &connect_request("601"))
        .await
        .expect("answer");
    let refused = live.replies().pop().expect("a reply").expect("a reason");
    assert!(refused.starts_with("error: forbidden. "), "{refused}");
    assert_eq!(steps(&live).await, log);
    let turns = fs::read_to_string(live.dir.path().join("turns")).expect("turns");
    assert_eq!(turns.lines().count(), 1, "nothing was made in vain");
    live.db.drop().await;
}

/// What Codex makes with its own tool goes the same way, and where there is no
/// picture the answer says why.
#[tokio::test]
async fn a_picture_codex_makes_itself_is_posted_or_explained() {
    let mut live = with_setup(false, "auto").await;
    let account = painter(&live).await;
    store(&live, "ai.default", json!("codex")).await;
    plan(&live, &format!("begin; picture '{DRAWN}'; answer Done."));
    live.process(&live.state, &connect_request("600"))
        .await
        .expect("answer");
    let sent = posted(&live, "image-1.png");
    assert_eq!(sent, [(ROOM_600.to_owned(), drawn())]);
    assert_eq!(texts_posted(&live), ["Done."]);
    let made = format!(r#"{{"account":{account}}}"#);
    assert_eq!(
        steps(&live).await,
        ["/images generate", made.as_str(), "/discord upload", "ok"]
    );

    permissions(&mut live, &[("files.upload", false)]).await;
    live.process(&live.state, &connect_request("601"))
        .await
        .expect("answer");
    assert_eq!(
        texts_posted(&live),
        ["Done.\n\n(그림을 여기에 올리지 못했어요: 허용되지 않았어요.)"]
    );

    let failure = r#"{"type":"usageLimitExceeded","resetsAt":null}"#;
    plan(&live, &format!("begin; failed '{failure}'; answer Done."));
    live.process(&live.state, &connect_request("602"))
        .await
        .expect("answer");
    assert_eq!(
        texts_posted(&live),
        ["Done.\n\n(그림을 만들지 못했어요: 지금은 그림 사용 한도를 다 썼어요.)"]
    );
    let lost = format!(r#"{{"why":"limited","account":{account}}}"#);
    assert_eq!(steps(&live).await.pop(), Some(lost));
    live.db.drop().await;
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
    let lost = "Done.\n\n(그림을 여기에 올리지 못했어요: 허용되지 않았어요.)";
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
