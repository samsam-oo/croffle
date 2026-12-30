//! Pictures a turn makes, as steps of the chat: by a bot on Claude through a
//! Codex account and without any node, and by Codex with its own tool.

use super::*;

const STEP: &str = "/images generate";

/// A `codex` that makes the picture of `$REC/drawn`, base64, in its one turn,
/// whose request it adds to `$REC/drawing`.
const DRAWING: &str = r##"[ "$1" != login ] || { printf 'Logged in using ChatGPT\n'; exit 0; }
case " $* " in *' --disable image_generation '*) exit 3 ;; esac
say() { printf '%s\n' "$1"; }
take() { IFS= read -r line || exit 3; }
id() { printf '%s\n' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p'; }
item() { say "{\"method\":\"item/$1\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"imageGeneration\",\"id\":\"g1\",\"status\":\"$2\",\"result\":\"$3\",\"failure\":null}}}"; }
thread=0199a5e0-93a4-7000-8000-0000000000b1
take; say "{\"id\":$(id),\"result\":{}}"
take
take; say "{\"id\":$(id),\"result\":{\"account\":{\"type\":\"chatgpt\",\"email\":null}}}"
take; say "{\"id\":$(id),\"result\":{\"thread\":{\"id\":\"$thread\"}}}"
take; printf '%s\n' "$line" >> "$REC/drawing"
say "{\"id\":$(id),\"result\":{\"turn\":{\"id\":\"u1\"}}}"
item started in_progress ''
item completed completed "$(cat "$REC/drawn")"
say "{\"method\":\"item/agentMessage/delta\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"itemId\":\"m1\",\"delta\":\"DONE\"}}"
say "{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"$thread\",\"turn\":{\"id\":\"u1\",\"status\":\"completed\"}}}""##;

/// The tool steps and galleries of `log`: kind and text.
fn steps(log: &[v1::Event]) -> Vec<(&str, &str)> {
    let kinds = ["ai_tool", "result", "error", "assistant_images"];
    log.iter()
        .filter(|event| kinds.contains(&event.kind.as_str()))
        .map(|event| (event.kind.as_str(), event.text.as_str()))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_claude_bot_has_a_picture_made_without_a_node() {
    let env = Env::on("claude").await;
    let bravo = env.account("codex", TOKEN_B).await;
    env.fakes.write("codex", DRAWING);
    std::fs::write(env.fakes.rec().join("drawn"), GREEN.1).expect("a picture to draw");
    env.fakes.plan("claude", TOKEN_A, "tools");
    let request = json!({
        "op": "generate", "prompt": "The same tower in green", "images": [{"image": 0}],
        "caption": "In green",
    });
    env.fakes.actions(&[format!("/images {request}")]);

    let mut page = env.page(&env.key).await;
    let sent = env.stage(&[TALL]).await;
    let log = page.turn(env.session, "make it green", &sent).await;
    let made = format!(r#"{{"account":{bravo}}}"#);
    assert_eq!(
        steps(&log),
        [
            ("ai_tool", STEP),
            ("result", made.as_str()),
            ("assistant_images", "In green"),
        ]
    );
    assert_eq!(reply(&log), "tools done");
    let gallery = of_kind(&log, "assistant_images")[0];
    env.assert_pictures(&env.key, gallery, &[GREEN]).await;
    let answers = env.fakes.lines("tool-claude-alpha");
    let answer = format!(
        r#"{{\"sent\":1,\"event\":{},\"account\":\"bravo\"}}"#,
        gallery.cursor
    );
    assert!(answers[0].contains(&answer), "{answers:?}");

    let (pictures, text) = seen("codex", &env.fakes.record("drawing"));
    assert_eq!(pictures, [TALL.url()]);
    assert!(text.contains("The same tower in green"), "{text}");
    env.finish(&["The same tower".to_owned()]).await;
}

/// Each picture Codex makes with its own tool is a step after the words before
/// it, whose outcome comes with the picture.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_codex_makes_itself_is_a_step_too() {
    let env = Env::start().await;
    let alpha = env.account("codex", TOKEN_A).await;
    env.choose(env.bot, &[("codex", alpha)]).await;
    env.fakes.plan("codex", TOKEN_A, "pictures");
    env.fakes.pictures("Here they are.", &[WIDE.1, GREEN.1]);
    let mut page = env.page(&env.key).await;
    let log = page.turn(env.session, "draw two", &[]).await;
    let made = format!(r#"{{"account":{alpha}}}"#);
    let step = [
        ("ai_tool", STEP),
        ("result", made.as_str()),
        ("assistant_images", ""),
    ];
    assert_eq!(steps(&log), [step, step].concat());
    let calls = of_kind(&log, "ai_tool");
    let ends = of_kind(&log, "result");
    let named: Vec<i64> = ends.iter().map(|event| event.call_id).collect();
    assert_eq!(named, [calls[0].cursor, calls[1].cursor]);
    let boundary = of_kind(&log, "ai_boundary");
    assert_eq!(boundary.len(), 1, "{:?}", kinds(&log));
    assert!(boundary[0].cursor < calls[0].cursor);
    let shown = of_kind(&log, "assistant_images");
    for (gallery, picture) in shown.into_iter().zip([WIDE, GREEN]) {
        env.assert_pictures(&env.key, gallery, &[picture]).await;
    }
    env.finish(&[]).await;
}
