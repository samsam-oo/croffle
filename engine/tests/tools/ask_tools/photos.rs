//! Device-uploaded answers share message-photo validation and durable storage.

use super::*;

const RED: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mP4z8AAAAMBAQD3A0FDAAAAAElFTkSuQmCC";
const GREEN: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR42mNg+M8ARAAHAAH/v/VSwQAAAABJRU5ErkJggg==";
const JPEG: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAKBueIx4ZKCMgoy0qqC+8P//8Nzc8P//////////////////////////////////////////////////////////2wBDAaq0tPDS8P//////////////////////////////////////////////////////////////////////////////wAARCAACAAMDAREAAhEBAxEB/8QAFAABAAAAAAAAAAAAAAAAAAAAAv/EABQQAQAAAAAAAAAAAAAAAAAAAAD/xAAVAQEBAAAAAAAAAAAAAAAAAAABA//EABQRAQAAAAAAAAAAAAAAAAAAAAD/2gAMAwEAAhEDEQA/ACFH/9k=";
const MAX_BYTES: usize = 4 * 1024 * 1024;

fn prompt() -> Value {
    // Deliberately not key order: normalization follows the visible prompt.
    json!({ "title": "Show the result", "questions": [
        { "id": "z", "type": "photo", "title": "Before" },
        { "id": "a", "type": "photo", "title": "After" },
        { "id": "skipped", "type": "photo", "title": "Optional", "required": false },
        { "id": "delegated", "type": "photo", "title": "Decide for me", "allow_delegate": true },
    ] })
}

fn answers(first: &[String], second: &[String]) -> Value {
    json!({
        "a": { "state": "answered", "image_ids": second },
        "z": { "state": "answered", "image_ids": first },
        "skipped": { "state": "skipped" },
        "delegated": { "state": "delegated" },
    })
}

async fn upload(setup: &Setup, key: &str, mime: &str, bytes: &[u8]) -> String {
    let response = support::domain::invoke(
        setup.harness.addr(),
        key,
        v1::RpcInvoke {
            method: v1::RpcMethod::ImageUpload.into(),
            mime: mime.to_owned(),
            size: u32::try_from(bytes.len()).expect("picture size"),
            ..Default::default()
        },
        bytes,
    )
    .await;
    assert!([200, 201].contains(&response.status), "{response:?}");
    let body: Value = serde_json::from_str(&response.body).expect("upload response");
    let id = body["id"].as_str().expect("upload id").to_owned();
    assert_eq!(body, json!({ "id": id }));
    assert_eq!(id.len(), 32);
    assert!(id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    id
}

async fn download(setup: &Setup, key: &str, cursor: i64, index: u32) -> RawResponse {
    support::domain::invoke(
        setup.harness.addr(),
        key,
        v1::RpcInvoke {
            method: v1::RpcMethod::ImageDownload.into(),
            target: cursor,
            index,
            ..Default::default()
        },
        &[],
    )
    .await
}

async fn photo_cards(setup: &Setup) -> Vec<Value> {
    let shown = read(setup, ASKING).await;
    assert_eq!(
        shown["requests"],
        json!([]),
        "old clients never see photo cards"
    );
    shown["photo_requests"]
        .as_array()
        .expect("photo requests")
        .clone()
}

async fn resolution_cursor(setup: &Setup, id: &str) -> i64 {
    sqlx::query_scalar("SELECT answer_cursor FROM croffle.asking WHERE request_id = $1")
        .bind(id)
        .fetch_one(setup.pool())
        .await
        .expect("resolution cursor")
}

#[tokio::test]
async fn photo_answers_are_ordered_readable_and_retryable_after_answer_cleanup() {
    let setup = Setup::start().await;
    let red = STANDARD.decode(RED).expect("PNG");
    let green = STANDARD.decode(GREEN).expect("PNG");
    let jpeg = STANDARD.decode(JPEG).expect("JPEG");
    let mut ids = Vec::new();
    for (mime, bytes) in [
        ("image/png", &green),
        ("image/jpeg", &jpeg),
        ("image/png", &red),
    ] {
        ids.push(upload(&setup, &setup.other.key, mime, bytes).await);
    }
    let card = Card::new(&setup, &prompt()).await;
    let id = card.id.clone();
    let ordinary = Card::of(&setup, setup.chat_of("Ordinary").await, &pick()).await;
    let snapshot = read(&setup, ASKING).await;
    assert_eq!(
        snapshot["requests"]
            .as_array()
            .expect("ordinary requests")
            .len(),
        1
    );
    assert_eq!(snapshot["requests"][0]["request_id"], ordinary.id);
    assert_eq!(
        snapshot["photo_requests"]
            .as_array()
            .expect("photo requests")
            .len(),
        1
    );
    assert_eq!(snapshot["photo_requests"][0]["request_id"], id);
    let answer = ordinary.answer(&picked("weekly"));
    assert_eq!(ordinary.settle(&setup, &answer).await, answer);
    let shown = photo_cards(&setup).await;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["request_id"], id);
    let body = card.answer(&answers(&ids[..2], &ids[2..]));
    let before = setup.events.latest().await.expect("cursor before answer");
    let (mut live, _, _) =
        support::log::Client::connect(setup.harness.addr(), &setup.device.key, before).await;
    let result = card.settle(&setup, &body).await;
    let normalized = json!({
        "request_id": id, "status": "answered", "answers": {
            "z": { "state": "answered", "image_start": 0, "image_count": 2 },
            "a": { "state": "answered", "image_start": 2, "image_count": 1 },
            "skipped": { "state": "skipped" }, "delegated": { "state": "delegated" },
        }
    });
    assert_eq!(result, normalized);
    let kept = stored(&setup, &id)
        .await
        .1
        .expect("normalized stored answer");
    assert_eq!(
        serde_json::from_str::<Value>(&kept).expect("JSON"),
        normalized["answers"]
    );
    let record = resolved(&setup, &id).await;
    assert_eq!(record["image_count"], 3);
    let cursor = resolution_cursor(&setup, &id).await;
    loop {
        if let v1::envelope::Payload::Event(event) = live.next().await
            && event.cursor == cursor
        {
            assert_eq!(event.kind, "ask_resolved");
            assert_eq!(event.image_count, 0);
            assert_eq!(
                serde_json::from_str::<Value>(&event.text).expect("live record"),
                record
            );
            break;
        }
    }
    let database_count: i32 =
        sqlx::query_scalar("SELECT image_count FROM croffle.events WHERE cursor = $1")
            .bind(cursor)
            .fetch_one(setup.pool())
            .await
            .expect("stored count");
    assert_eq!(database_count, 3);
    for key in [&setup.device.key, &setup.other.key] {
        let (_, replay, _) =
            support::log::Client::connect(setup.harness.addr(), key, setup.start).await;
        let event = replay
            .iter()
            .find(|event| event.cursor == cursor)
            .expect("readable resolution");
        assert_eq!(event.kind, "ask_resolved");
        assert_eq!(
            event.image_count, 0,
            "older clients see no message-photo attachment"
        );
        assert_eq!(
            serde_json::from_str::<Value>(&event.text).expect("record"),
            record
        );
        for (index, (mime, bytes)) in [
            ("image/png", &green),
            ("image/jpeg", &jpeg),
            ("image/png", &red),
        ]
        .into_iter()
        .enumerate()
        {
            let picture = download(&setup, key, cursor, index as u32).await;
            assert_eq!(picture.status, 200, "{picture:?}");
            assert_eq!(picture.header("content-type"), Some(mime));
            assert_eq!(&picture.bytes, bytes);
        }
        assert_eq!(download(&setup, key, cursor, 3).await.status, 400);
    }
    for value in [
        shown[0].to_string(),
        kept,
        record.to_string(),
        result.to_string(),
    ] {
        for upload in &ids {
            assert!(
                !value.contains(upload),
                "upload identifier escaped into {value}"
            );
        }
        assert!(!value.contains("image_ids"), "{value}");
    }
    setup.expire(setup.turn).await;
    assert_eq!(stored(&setup, &id).await, ("answered".to_owned(), None));
    // The exact submitting device/body can retry without staging the bytes
    // again, even once the temporary answer and upload identifiers are gone.
    for _ in 0..2 {
        post(&setup, &setup.other.key, &body)
            .await
            .assert_json(200, r#"{"ok":true}"#);
    }
    assert_eq!(post(&setup, &setup.device.key, &body).await.status, 409);
    let mut different = body.clone();
    different["answers"]["z"]["image_ids"] = json!([ids[1], ids[0]]);
    assert_eq!(post(&setup, &setup.other.key, &different).await.status, 409);
    let cancelled = json!({ "request_id": id, "status": "cancelled" });
    assert_eq!(post(&setup, &setup.other.key, &cancelled).await.status, 409);
    assert_eq!(
        events(&setup, &id).await.len(),
        2,
        "retry emits no duplicate resolution"
    );
    assert_eq!(resolution_cursor(&setup, &id).await, cursor);
    assert!(photo_cards(&setup).await.is_empty());
    assert_eq!(
        download(&setup, &setup.device.key, cursor, 0).await.bytes,
        green
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn hidden_chat_answers_are_readable_without_revealing_its_other_pictures() {
    let setup = Setup::start().await;
    let png = STANDARD.decode(RED).expect("PNG");
    let upload_id = upload(&setup, &setup.other.key, "image/png", &png).await;
    let hidden: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, 'private-channel-sentinel', true) RETURNING id",
    )
    .bind(setup.bot)
    .fetch_one(setup.pool())
    .await
    .expect("hidden chat");
    let turn = setup.start_turn(setup.bot, hidden).await;
    let gallery = setup
        .events
        .append(
            setup.device.id,
            v1::Event {
                kind: "assistant_images".to_owned(),
                bot_id: setup.bot,
                session_id: hidden,
                image_count: 1,
                ..Default::default()
            },
        )
        .await
        .expect("hidden gallery");
    sqlx::query(
        "INSERT INTO croffle.chat_images (event_cursor, position, mime, data) \
         VALUES ($1, 0, 'image/png', $2)",
    )
    .bind(gallery.cursor)
    .bind(&png)
    .execute(setup.pool())
    .await
    .expect("hidden picture");
    let prompt = json!({ "title": "Show the result", "questions": [
        { "id": "photo", "type": "photo", "title": "Result" },
    ] });
    let card = Card::of(&setup, (setup.bot, hidden, turn), &prompt).await;
    let shown = photo_cards(&setup).await;
    assert_eq!(shown[0]["session_id"], "0");
    assert!(!shown[0].to_string().contains("private-channel-sentinel"));
    let id = card.id.clone();
    let body = card.answer(&json!({ "photo": { "state": "answered", "image_ids": [upload_id] } }));
    let result = card.settle(&setup, &body).await;
    assert_eq!(
        result["answers"]["photo"],
        json!({ "state": "answered", "image_start": 0, "image_count": 1 })
    );
    let cursor = resolution_cursor(&setup, &id).await;
    for key in [&setup.device.key, &setup.other.key] {
        let answer = download(&setup, key, cursor, 0).await;
        assert_eq!(answer.status, 200, "{answer:?}");
        assert_eq!(answer.bytes, png);
        assert_eq!(download(&setup, key, gallery.cursor, 0).await.status, 400);
    }
    let mut tx = setup.pool().begin().await.expect("cleanup");
    tools::expire(&mut tx, hidden, turn).await.expect("expire");
    tx.commit().await.expect("commit");
    assert_eq!(stored(&setup, &id).await.1, None);
    post(&setup, &setup.other.key, &body)
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(
        download(&setup, &setup.other.key, cursor, 0).await.bytes,
        png
    );
    setup.harness.finish().await;
}

/// Complete JPEGs padded by legal comment segments, not compressed pixel data.
fn padded() -> Vec<u8> {
    let small = STANDARD.decode(JPEG).expect("JPEG");
    let mut file = Vec::with_capacity(MAX_BYTES);
    file.extend_from_slice(&small[..2]);
    let mut left = MAX_BYTES - small.len();
    while left > 0 {
        let part = match left {
            0..=65_537 => left,
            65_538..=65_540 => 65_000,
            _ => 65_537,
        };
        file.extend_from_slice(&[0xff, 0xfe]);
        file.extend_from_slice(
            &u16::try_from(part - 2)
                .expect("comment length")
                .to_be_bytes(),
        );
        file.resize(file.len() + part - 4, b' ');
        left -= part;
    }
    file.extend_from_slice(&small[2..]);
    file
}

#[tokio::test]
async fn invalid_photo_uploads_and_aggregate_size_roll_back_the_whole_answer() {
    let setup = Setup::start().await;
    let png = STANDARD.decode(RED).expect("PNG");
    let good = upload(&setup, &setup.other.key, "image/png", &png).await;
    let foreign = upload(&setup, &setup.device.key, "image/png", &png).await;
    let heavy = padded();
    let first = upload(&setup, &setup.other.key, "image/jpeg", &heavy).await;
    let second = upload(&setup, &setup.other.key, "image/jpeg", &heavy).await;
    let expired = upload(&setup, &setup.other.key, "image/png", &png).await;
    sqlx::query("UPDATE croffle.chat_images SET expires_at = now() - interval '1 second' WHERE upload_id = $1")
        .bind(&expired).execute(setup.pool()).await.expect("expire upload");
    let card = Card::new(&setup, &prompt()).await;
    for bad in ["0".repeat(32), foreign, expired] {
        let body = card.answer(&answers(std::slice::from_ref(&good), &[bad]));
        post(&setup, &setup.other.key, &body)
            .await
            .assert_json(400, r#"{"error":"invalid_upload"}"#);
        assert_eq!(stored(&setup, &card.id).await, ("pending".to_owned(), None));
        assert_eq!(events(&setup, &card.id).await.len(), 1);
    }
    let too_large = card.answer(&answers(
        &[first.clone(), second.clone()],
        std::slice::from_ref(&good),
    ));
    post(&setup, &setup.other.key, &too_large)
        .await
        .assert_json(400, r#"{"error":"invalid_upload"}"#);
    let still_staged: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.chat_images WHERE upload_id = ANY($1) AND event_cursor IS NULL")
        .bind(vec![good.clone(), first.clone(), second.clone()]).fetch_one(setup.pool()).await.expect("rollback");
    assert_eq!(still_staged, 3);
    assert!(!card.call.is_finished());
    assert_eq!(photo_cards(&setup).await[0]["request_id"], card.id);
    // Exactly eight MiB is legal, and both uploads survived the rejected answer.
    let accepted = card.answer(&answers(
        std::slice::from_ref(&first),
        std::slice::from_ref(&second),
    ));
    let id = card.id.clone();
    card.settle(&setup, &accepted).await;
    assert_eq!(resolved(&setup, &id).await["image_count"], 2);
    let next = Card::new(&setup, &prompt()).await;
    let used = next.answer(&answers(
        std::slice::from_ref(&good),
        std::slice::from_ref(&first),
    ));
    post(&setup, &setup.other.key, &used)
        .await
        .assert_json(400, r#"{"error":"invalid_upload"}"#);
    let fresh = upload(&setup, &setup.other.key, "image/png", &png).await;
    // Bad shapes are not upload failures and cannot consume good uploads.
    for invalid in [
        vec![],
        vec![good.clone(); 2],
        vec![good.clone(); 7],
        vec!["NOT-AN-UPLOAD".to_owned()],
    ] {
        let body = next.answer(&answers(&invalid, std::slice::from_ref(&fresh)));
        post(&setup, &setup.other.key, &body)
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
    }
    let repeated = next.answer(&answers(
        std::slice::from_ref(&good),
        std::slice::from_ref(&good),
    ));
    post(&setup, &setup.other.key, &repeated)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    let mut six = vec![good.clone()];
    for _ in 0..5 {
        six.push(upload(&setup, &setup.other.key, "image/png", &png).await);
    }
    let seven = next.answer(&answers(&six, std::slice::from_ref(&fresh)));
    post(&setup, &setup.other.key, &seven)
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    let accepted = next.answer(&answers(&six[..5], std::slice::from_ref(&fresh)));
    let id = next.id.clone();
    next.settle(&setup, &accepted).await;
    assert_eq!(resolved(&setup, &id).await["image_count"], 6);
    let cursor = resolution_cursor(&setup, &id).await;
    assert_eq!(
        download(&setup, &setup.other.key, cursor, 5).await.bytes,
        png
    );
    assert_eq!(
        download(&setup, &setup.other.key, cursor, 6).await.status,
        400
    );
    setup.harness.finish().await;
}
