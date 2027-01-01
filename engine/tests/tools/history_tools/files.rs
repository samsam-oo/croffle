//! `/files` calls: which messages' files a turn may read, and how a long
//! text is read in pages.

use super::*;

impl Setup {
    /// Appends a `user` event of `bot` in `session` with these files as
    /// `(name, type, text)`, the text of an `xlsx` as taken from it; answers
    /// its cursor.
    async fn attach(&self, bot: i64, session: i64, files: &[(&str, &str, &str)]) -> i64 {
        let event = v1::Event {
            kind: "user".to_owned(),
            bot_id: bot,
            session_id: session,
            file_count: u32::try_from(files.len()).expect("few files"),
            ..v1::Event::default()
        };
        let cursor = self
            .events
            .append(self.device, event)
            .await
            .expect("append a message with files")
            .cursor;
        for (position, (name, kind, text)) in (0_i16..).zip(files) {
            let extracted = (*kind == "xlsx").then_some(*text);
            let data = if extracted.is_some() { "PK" } else { *text };
            sqlx::query(
                "INSERT INTO croffle.chat_files \
                     (event_cursor, position, name, type, data, extracted, truncated) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(cursor)
            .bind(position)
            .bind(name)
            .bind(kind)
            .bind(data.as_bytes())
            .bind(extracted)
            .bind(extracted.is_some())
            .execute(&self.pool)
            .await
            .expect("store a file");
        }
        cursor
    }

    /// A `/files` call of the running turn.
    async fn files(&self, request: Value) -> Result<Value, Fault> {
        let context = Context {
            ai: &croffle_engine::ai::Ai::new("/nonexistent".into()),
            pool: &self.pool,
            events: &self.events,
            nodes: &self.hub,
            channels: &self.channels,
            device: self.device,
            session: self.session,
            bot: self.bot,
            turn: self.turn,
            approval_mode: ApprovalMode::default(),
            calls: None,
            question_cursor: None,
            reaction_room: None,
            call: None,
        };
        let action = format!("/files {request}");
        let answer = tools::execute(&context, &Focus::default(), &action).await?;
        let answer: Value = serde_json::from_str(&answer.text).expect("answer is JSON");
        assert!(answer["untrusted"].is_string(), "{answer}");
        Ok(answer)
    }

    async fn listed(&self) -> Vec<String> {
        let answer = self.files(json!({"op": "list"})).await.expect("list");
        assert_eq!(answer["more"], false);
        answer["files"]
            .as_array()
            .expect("files")
            .iter()
            .map(|file| file["id"].as_str().expect("id").to_owned())
            .collect()
    }
}

/// The files of the current and earlier messages and of one that steered the
/// turn, but of none that waits behind it or belongs to another chat.
#[tokio::test]
async fn a_turn_reads_only_files_it_may_see() {
    let mut setup = Setup::start().await;
    let (bot, session) = (setup.bot, setup.session);
    let foreign = setup
        .attach(
            setup.other_bot,
            setup.other_session,
            &[("other.txt", "text", "other bot")],
        )
        .await;
    let second = setup.direct_chat(bot, false).await;
    let elsewhere = setup
        .attach(bot, second, &[("own.txt", "text", "other chat")])
        .await;
    let earlier = setup
        .attach(
            bot,
            session,
            &[("a.csv", "csv", "a,b"), ("b.xlsx", "xlsx", "sheet")],
        )
        .await;
    let current = setup
        .attach(bot, session, &[("now.txt", "text", "current")])
        .await;
    setup.run("").await;
    let steering = setup
        .attach(bot, session, &[("more.txt", "text", "steering")])
        .await;
    let queued = setup
        .attach(bot, session, &[("later.txt", "text", "queued")])
        .await;
    let seen = [
        format!("{current}/0"),
        format!("{earlier}/0"),
        format!("{earlier}/1"),
    ];
    assert_eq!(setup.listed().await, seen);
    setup.add("ai_steered", &format!("{steering}:0")).await;
    let mut with_steering = vec![format!("{steering}/0")];
    with_steering.extend(seen);
    assert_eq!(setup.listed().await, with_steering);

    let read = async |id: String| setup.files(json!({"op": "read", "id": id})).await;
    let sheet = read(format!("{earlier}/1")).await.expect("read");
    assert_eq!(
        sheet["file"],
        json!({"id": format!("{earlier}/1"), "name": "b.xlsx", "type": "xlsx", "bytes": 5,
            "truncated": true})
    );
    assert_eq!(
        (&sheet["text"], &sheet["next"]),
        (&json!("sheet"), &Value::Null)
    );
    for id in [
        format!("{foreign}/0"),
        format!("{elsewhere}/0"),
        format!("{queued}/0"),
        format!("{current}/1"),
        format!("{current}"),
    ] {
        assert_eq!(read(id.clone()).await, Err(Fault::Invalid), "{id}");
    }

    // What /history says of a message leads to its files.
    let read = setup
        .search(json!({"op": "read", "id": earlier, "after": 0}))
        .await;
    assert_eq!(read["message"]["files"], 2, "{read}");
    assert!(read["message"].get("images").is_none(), "{read}");
    setup.finish().await;
}

/// Pages end between characters, together are the whole text, and are not
/// held back for a line that looks like a key.
#[tokio::test]
async fn long_text_is_read_in_pages_between_characters() {
    let mut setup = Setup::start().await;
    let key = format!("Authorization: Bearer {}\n", "Ab1".repeat(8));
    let text = format!("{key}{}", "가".repeat(9000));
    let cursor = setup
        .attach(
            setup.bot,
            setup.session,
            &[("long.txt", "text", &text), ("long.xlsx", "xlsx", &text)],
        )
        .await;
    setup.run("").await;
    for index in 0..2 {
        let id = format!("{cursor}/{index}");
        let (mut whole, mut offset, mut pages) = (String::new(), Some(0), 0);
        while let Some(at) = offset {
            let page = setup
                .files(json!({"op": "read", "id": id, "offset": at}))
                .await
                .expect("read a page");
            assert_eq!(page["offset"], at);
            whole.push_str(page["text"].as_str().expect("text"));
            offset = page["next"].as_u64();
            pages += 1;
        }
        assert_eq!(whole, text);
        assert_eq!(pages, 3);

        // An offset inside a character starts with that character.
        let inside = key.len() + 4;
        let page = setup
            .files(json!({"op": "read", "id": id, "offset": inside}))
            .await
            .expect("read from inside a character");
        assert_eq!(page["offset"], key.len() + 3);
        let past = json!({"op": "read", "id": id, "offset": text.len() + 1});
        assert_eq!(setup.files(past).await, Err(Fault::Invalid));
    }
    // The log says only that files were read.
    let logged: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT text FROM croffle.events WHERE kind IN ('ai_tool', 'result') \
         ORDER BY text",
    )
    .fetch_all(&setup.pool)
    .await
    .expect("read the log");
    assert_eq!(logged, ["/files read", "ok"]);
    setup.finish().await;
}
