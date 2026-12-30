//! `/images` with files on a node: a PNG or JPEG is shown byte for byte, and
//! anything else says why it was not. A file has the approval of a `/read` of
//! the same path, and a node that is not open to the bot is not asked at all.

use super::*;

/// A 1x1 PNG file.
const RED: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";
const SEND: &str = "/images send";
/// Most bytes of a file in one frame.
const CHUNK: usize = 512 * 1024;

fn png() -> Vec<u8> {
    STANDARD.decode(RED).expect("base64")
}

fn show(file: &Value) -> String {
    format!(
        "/images {}",
        json!({ "images": [file], "caption": "Sales" })
    )
}

impl Node {
    /// The next task, which must read `path` from `offset`; its ID.
    async fn read(&mut self, path: &str, offset: usize) -> u64 {
        let (id, name, arguments) = self.task().await;
        assert_eq!(name, "read_file_chunk", "{arguments}");
        assert_eq!(
            (&arguments["path"], &arguments["offset"]),
            (&json!(path), &json!(offset))
        );
        id
    }

    /// Answers the read `id` with `text`, the size of the whole file or an
    /// error, and `data`.
    async fn give(&mut self, id: u64, text: &str, is_error: bool, data: &[u8]) {
        let reply = json!({
            "jsonrpc": "2.0", "id": id,
            "result": { "content": [{ "type": "text", "text": text }], "isError": is_error },
        });
        self.send(Frame {
            kind: "file_result".to_owned(),
            id,
            text: reply.to_string(),
            data: data.to_vec(),
            ..Frame::default()
        })
        .await;
    }
}

impl Setup {
    /// The type and bytes of every picture shown so far.
    async fn shown(&self) -> Vec<(String, Vec<u8>)> {
        sqlx::query_as(
            "SELECT i.mime, i.data FROM croffle.chat_images i \
             JOIN croffle.events e ON e.cursor = i.event_cursor \
             WHERE e.kind = 'assistant_images' ORDER BY i.event_cursor, i.position",
        )
        .fetch_all(self.pool())
        .await
        .expect("read pictures")
    }
}

#[tokio::test]
async fn a_picture_file_of_the_node_is_shown_byte_for_byte() {
    // An ordinary file waits for nobody, on Manual either.
    let mut setup = Setup::start().await;
    let device = setup.device.id;
    // Data of its own after the end of a JPEG, as phones add it, takes the
    // file over one frame.
    let gray = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAKBueIx4ZKCMgoy0qqC+8P//8Nzc8P//////////////////////////////////////////////////////////wAALCAACAAMBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAAAP/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AP//Z";
    let mut large = STANDARD.decode(gray).expect("base64");
    large.resize(CHUNK + 23, 7);

    let task = setup.spawn(setup.turn, &show(&json!({"path": "plots/sales.png"})));
    let id = setup.link.read("plots/sales.png", 0).await;
    let size = png().len().to_string();
    setup.link.give(id, &size, false, &png()).await;
    assert_eq!(finished(task).await, Ok(r#"{"sent":1}"#.to_owned()));

    let file = json!({"path": "photo", "node": setup.node.id});
    let task = setup.spawn(setup.turn, &show(&file));
    let size = large.len().to_string();
    for (index, chunk) in large.chunks(CHUNK).enumerate() {
        let id = setup.link.read("photo", index * CHUNK).await;
        setup.link.give(id, &size, false, chunk).await;
    }
    assert_eq!(finished(task).await, Ok(r#"{"sent":1}"#.to_owned()));

    let step = [
        entry("ai_tool", 0, device, SEND),
        entry("result", 0, device, "ok"),
        entry("assistant_images", 0, device, "Sales"),
    ];
    assert_eq!(setup.log().await, [step.clone(), step].concat());
    assert_eq!(
        setup.shown().await,
        [
            ("image/png".to_owned(), png()),
            ("image/jpeg".to_owned(), large)
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_file_that_cannot_be_shown_says_why() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let device = setup.device.id;
    let webp = b"RIFF\x1a\0\0\0WEBPVP8L\x0d\0\0\0\x2f\0\0\0\x10\x07\x10\x11\x11\x88\x88\xfe\x07\0";
    let mut cut = png();
    cut.truncate(cut.len() - 20);
    let file = |data: &[u8]| (data.len().to_string(), false, data.to_vec());
    let refused = |why: &str| (why.to_owned(), true, Vec::new());
    let why = |code: &str| json!({ "why": code }).to_string();
    for ((text, failed, data), code, event, told) in [
        (file(webp), "format", why("format"), "a WebP picture"),
        (file(&cut), "broken", why("broken"), "damaged"),
        // Only the first frame of it is ever asked for.
        (
            ("4194305".to_owned(), false, vec![0; CHUNK]),
            "too_large",
            why("too_large"),
            "4 MiB",
        ),
        (refused("not found"), "no_file", why("no_file"), "no file"),
        (
            refused("absolute paths are not allowed"),
            "invalid",
            "invalid".to_owned(),
            "no leading /",
        ),
        (
            refused("hidden files, settings, keys, and programs in the home folder are off limits"),
            "forbidden",
            "forbidden".to_owned(),
            "off limits",
        ),
    ] {
        let before = setup.log().await.len();
        let task = setup.spawn(setup.turn, &show(&json!({"path": "a.png"})));
        let id = setup.link.read("a.png", 0).await;
        setup.link.give(id, &text, failed, &data).await;
        let answer = finished(task).await.expect("an answer with the reason");
        assert!(answer.starts_with(&format!("error: {code}. ")), "{answer}");
        assert!(answer.contains(told), "{answer}");
        assert_eq!(
            setup.log().await[before..],
            [
                entry("ai_tool", 0, device, SEND),
                entry("error", 0, device, &event),
            ]
        );
    }
    assert!(setup.shown().await.is_empty());
    setup.probe().await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_node_that_is_not_open_to_the_bot_is_not_asked_for_a_picture() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, node) = (setup.device.id, setup.node.id);
    let named = show(&json!({"path": "a.png", "node": node}));
    let every = SHELL | FILES | SCREEN;
    nodes_tools::assign(&setup, node, every, json!([])).await;
    assert_eq!(setup.execute(&named).await, Err(Fault::Forbidden));
    let unnamed = setup.execute(&show(&json!({"path": "a.png"}))).await;
    let unnamed = unnamed.expect("an answer with the reason");
    assert!(unnamed.starts_with("error: node_offline. "), "{unnamed}");
    // Open to the bot again, which proves that nothing was asked before.
    nodes_tools::assign(&setup, node, every, Value::Null).await;
    setup.probe().await;

    let before = setup.log().await.len();
    nodes::grant(setup.pool(), node, SHELL | SCREEN)
        .await
        .expect("withdraw the files");
    assert_eq!(setup.execute(&named).await, Err(Fault::Forbidden));
    assert_eq!(
        setup.log().await[before..],
        [
            entry("ai_tool", 0, device, SEND),
            entry("error", 0, device, "forbidden"),
        ]
    );
    assert!(setup.shown().await.is_empty());
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_sensitive_path_waits_for_its_approval() {
    let mut setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    // No file is read before the decision: the probe comes first.
    let action = show(&json!({"path": "keys/server.key"}));
    let shown = format!(
        r#"{SEND} {{"images":["node {}: keys/server.key"],"caption":"Sales"}}"#,
        setup.node.id
    );

    let task = setup.spawn(setup.turn, &action);
    let denied = setup.pending(setup.turn, 0).await;
    setup.probe().await;
    let decided = setup.chat.decide(other, denied, false).await;
    assert_eq!(decided, Ok(None));
    assert_eq!(finished(task).await, Err(Fault::Forbidden));
    assert!(setup.shown().await.is_empty());
    setup.probe().await;

    let before = setup.log().await.len();
    let task = setup.spawn(setup.turn, &action);
    let approved = setup.pending(setup.turn, denied).await;
    let decided = setup.chat.decide(other, approved, true).await;
    assert_eq!(decided, Ok(None));
    let id = setup.link.read("keys/server.key", 0).await;
    let size = png().len().to_string();
    setup.link.give(id, &size, false, &png()).await;
    assert_eq!(finished(task).await, Ok(r#"{"sent":1}"#.to_owned()));
    let log = setup.log().await;
    assert_eq!(
        log[before],
        entry("approval_requested", approved, device, &shown)
    );
    assert_eq!(
        log[log.len() - 2..],
        [
            entry("result", approved, other, "ok"),
            entry("assistant_images", 0, device, "Sales"),
        ]
    );
    assert_eq!(setup.shown().await, [("image/png".to_owned(), png())]);
    setup.harness.finish().await;
}
