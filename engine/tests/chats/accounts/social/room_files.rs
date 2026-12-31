//! Pictures and files in friend and group chats of one server: everyone in the
//! room gets them byte for byte in a copy of their own, whoever joins later
//! too, and nobody else. Another server is in `federation/link/files.rs`.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use croffle_engine::db::PgPool;
use croffle_engine::people::{self, log};
use croffle_proto::v1::{self, RpcMethod, rpc_frame::Payload};

use super::room_log::{chat, workspace};
use super::*;
use crate::support::domain;

const TINY: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAKBueIx4ZKCMgoy0qqC+8P//8Nzc8P//////////////////////////////////////////////////////////wAALCAACAAMBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAAAP/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AP//Z";

/// A small gray JPEG, made `size` bytes long as phones do, with data after it.
pub(super) fn photo(size: usize) -> Vec<u8> {
    let mut file = STANDARD.decode(TINY).expect("base64 fixture");
    let filler = (0_u8..=250).cycle().take(size.saturating_sub(file.len()));
    file.extend(filler);
    file
}

/// A PDF as far as its first bytes tell, and the text a page took from it.
pub(super) fn report(size: usize) -> (Vec<u8>, &'static str) {
    let mut file = b"%PDF-1.7\n".to_vec();
    file.extend((0_u8..=240).cycle().take(size - file.len()));
    (file, "Quarterly figures, 분기 실적")
}

pub(super) async fn stage_picture(device: &Device, data: &[u8]) -> Value {
    let meta = v1::RpcInvoke {
        method: RpcMethod::ImageUpload as i32,
        mime: "image/jpeg".into(),
        size: u32::try_from(data.len()).expect("size"),
        ..Default::default()
    };
    let answer = domain::invoke(device.addr, &device.key, meta, data).await;
    parsed(answer, 200)["id"].clone()
}

pub(super) async fn stage_file(
    device: &Device,
    (name, kind): (&str, &str),
    data: &[u8],
    text: &str,
) -> Value {
    let mut token = vec![0; 16];
    getrandom::fill(&mut token).expect("upload token");
    let meta = v1::RpcUpload {
        token,
        name: name.into(),
        kind: kind.into(),
        size: u32::try_from(data.len()).expect("size"),
        text_size: u32::try_from(text.len()).expect("size"),
        truncated: false,
    };
    let bytes = [data, text.as_bytes()].concat();
    let uploaded = domain::upload(device.addr, &device.key, meta, &bytes).await;
    json!(uploaded.expect("staged").id)
}

pub(super) fn with(mut post: Value, pictures: &[&Value], files: &[&Value]) -> Value {
    post["image_ids"] = json!(pictures);
    post["file_ids"] = json!(files);
    post
}

/// Picture `index` of the event at `cursor`, or the status of the refusal.
pub(super) async fn picture(device: &Device, cursor: i64, index: u32) -> Result<Vec<u8>, u16> {
    let meta = v1::RpcInvoke {
        method: RpcMethod::ImageDownload as i32,
        target: cursor,
        index,
        ..Default::default()
    };
    let answer = domain::invoke(device.addr, &device.key, meta, &[]).await;
    if answer.status == 200 {
        Ok(answer.bytes)
    } else {
        Err(answer.status)
    }
}

pub(super) async fn file(device: &Device, cursor: i64, index: u32) -> Result<Vec<u8>, u16> {
    let mut data = Vec::new();
    loop {
        let ask = Payload::Download(v1::RpcDownload {
            cursor,
            index,
            offset: u32::try_from(data.len()).expect("offset"),
        });
        match domain::call(device.addr, &device.key, ask).await {
            Ok(Payload::Data(part)) => {
                data.extend(part.data);
                if data.len() == part.size as usize {
                    return Ok(data);
                }
            }
            Ok(other) => panic!("{other:?}"),
            Err(refusal) => return Err(refusal.status),
        }
    }
}

/// The entries of `room` as the app of `device` reads them. The chat of someone
/// who just joined comes a moment after the room itself.
pub(super) async fn events(device: &Device, pool: &PgPool, room: &Value) -> Vec<Value> {
    device.get(PEOPLE).await;
    let found = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            if let Some(chat) = chat(pool, room).await {
                break chat;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    });
    let session = found.await.expect("the chat").id;
    let page = device
        .post(
            "/api/chat/history",
            &json!({"session_id":session, "after":0}),
        )
        .await;
    page["events"].as_array().expect("events").clone()
}

pub(super) fn cursor(event: &Value) -> i64 {
    event["cursor"].as_i64().expect("cursor")
}

async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(pool)
        .await
        .expect("count")
}

const ROOM_COPIES: &str = "SELECT count(*) FROM croffle.chat_files WHERE type = 'room'";
const PICTURES: &str = "SELECT count(*) FROM croffle.chat_images WHERE event_cursor IS NOT NULL";
const FILES: &str = "SELECT count(*) FROM croffle.chat_files WHERE event_cursor IS NOT NULL";
const STAGED: &str = "SELECT (SELECT count(*) FROM croffle.chat_images WHERE upload_id IS NOT NULL) \
     + (SELECT count(*) FROM croffle.chat_files WHERE upload_id IS NOT NULL)";

#[tokio::test(flavor = "multi_thread")]
async fn files_reach_everyone_in_the_room_whoever_joins_later_and_nobody_else() {
    let (harness, _fakes, state) = answers::with_worker().await;
    let (alice, bob, carol) = trio(&harness).await;
    let dave = alice.invite("dave").await;
    friends(&bob, &dave, "dave").await;
    friends(&carol, &dave, "dave").await;
    let mut group = dm(&bob);
    group["fresh"] = json!(true);
    group["members"]
        .as_array_mut()
        .expect("members")
        .push(json!({"user":carol.user, "bot_id":null}));
    let id = &alice.post(SOCIAL, &group).await["room"];
    let shot = photo(700_000);
    let (pdf, text) = report(900_000);
    let wordless = send(id, None, "", false);
    // Until rooms are read from the log nothing could show them.
    let early = stage_picture(&bob, &shot).await;
    bob.deny(PEOPLE, &with(wordless.clone(), &[&early], &[]))
        .await;
    assert_eq!(log::settle(&state).await, Ok(true));

    // Bob is not the owner: his uploads are in another workspace.
    let bobs = workspace(&harness, &alice, &bob);
    let csv = stage_file(&bob, ("trip.csv", "csv"), b"day,km\n1,12\n", "").await;
    let paper = stage_file(&bob, ("report.pdf", "pdf"), &pdf, text).await;
    let post = with(wordless.clone(), &[&early], &[&csv, &paper]);
    alice.deny(PEOPLE, &post).await;
    bob.deny(PEOPLE, &wordless).await;
    bob.deny(PEOPLE, &with(wordless.clone(), &[&early, &early], &[]))
        .await;
    let many = vec![&csv; 7];
    bob.deny(PEOPLE, &with(wordless.clone(), &[], &many)).await;
    let key = stage_file(&bob, ("Bearer fake123456789012", "text"), b"hi", "").await;
    bob.deny(PEOPLE, &with(wordless.clone(), &[], &[&key]))
        .await;
    assert_eq!(count(&bobs, STAGED).await, 4, "a refusal spends nothing");
    bob.post(PEOPLE, &post).await;
    bob.deny(PEOPLE, &post).await;
    assert_eq!(count(&bobs, STAGED).await, 1);

    let alices = &harness.pool;
    let carols = workspace(&harness, &alice, &carol);
    for (person, pool) in [(&alice, alices), (&bob, &bobs), (&carol, &carols)] {
        let events = events(person, pool, id).await;
        let [event] = events.as_slice() else {
            panic!("one post: {events:?}")
        };
        assert_eq!(
            (&event["text"], &event["kind"]),
            (&json!(""), &json!("post"))
        );
        assert_eq!(
            (&event["image_count"], &event["file_count"]),
            (&json!(1), &json!(2))
        );
        assert_eq!(
            event["post"]["files"],
            json!([
                {"id":early, "name":"", "type":"image/jpeg", "size":shot.len(), "image":true},
                {"id":csv, "name":"trip.csv", "type":"csv", "size":12, "image":false},
                {"id":paper, "name":"report.pdf", "type":"pdf", "size":pdf.len(), "image":false},
            ])
        );
        let at = cursor(event);
        assert_eq!(picture(person, at, 0).await.as_ref(), Ok(&shot));
        assert_eq!(file(person, at, 0).await, Ok(b"day,km\n1,12\n".to_vec()));
        assert_eq!(file(person, at, 1).await.as_ref(), Ok(&pdf));
        assert!(picture(person, at, 1).await.is_err());
        // Knowing the number of an event opens nothing for someone else.
        assert_eq!(picture(&dave, at, 0).await, Err(400));
        assert_eq!(file(&dave, at, 0).await, Err(400));
        let own: Option<String> =
            sqlx::query_scalar("SELECT extracted FROM croffle.chat_files WHERE event_cursor = $1 AND name = 'report.pdf'")
                .bind(at)
                .fetch_one(pool)
                .await
                .expect("a copy of their own");
        assert_eq!(own.as_deref(), Some(text));
        assert_eq!(
            (count(pool, PICTURES).await, count(pool, FILES).await),
            (1, 2)
        );
    }
    assert_eq!(count(alices, ROOM_COPIES).await, 3);
    let daves = workspace(&harness, &alice, &dave);
    for pool in [&bobs, &carols, &daves] {
        assert_eq!(count(pool, ROOM_COPIES).await, 0);
    }

    // The author leaves, and Dave, who joins then, still gets them.
    bob.post(PEOPLE, &rejoin::close(id)).await;
    let known = [expand::seat(&alice, &[]), expand::seat(&carol, &[])];
    let all = [
        expand::seat(&alice, &[]),
        expand::seat(&carol, &[]),
        expand::seat(&dave, &[]),
    ];
    alice.deny(SOCIAL, &expand::expand(id, &known, &all)).await;
    friends(&alice, &dave, "dave").await;
    alice.post(SOCIAL, &expand::expand(id, &known, &all)).await;
    let events_of_dave = events(&dave, &daves, id).await;
    let at = cursor(&events_of_dave[0]);
    assert_eq!(picture(&dave, at, 0).await.as_ref(), Ok(&shot));
    assert_eq!(file(&dave, at, 1).await.as_ref(), Ok(&pdf));

    // A copy that is missing, as after a crash, is made again when opened.
    sqlx::query("DELETE FROM croffle.chat_images WHERE event_cursor = $1")
        .bind(at)
        .execute(&daves)
        .await
        .expect("lost copy");
    assert_eq!(picture(&dave, at, 0).await.as_ref(), Ok(&shot));
    assert_eq!(log::settle(&state).await, Ok(true));
    drop(state);
    finish(harness).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_to_several_bots_has_its_files_once_and_each_bot_gets_them() {
    let (harness, fakes, state) = answers::with_worker().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    friends(&alice, &bob, "bob").await;
    let [guide, maps] = bots(&alice, ["Guide", "Maps"]).await;
    configure(&alice, &[&guide, &maps], &harness.pool, &fakes, "", TOKEN_A).await;
    alice.post(SOCIAL, &grant(&bob, &[&guide, &maps])).await;
    let chat = json!({"op":"chat", "direct":true, "title":"", "bot_id":null, "members":[
        {"user":alice.user, "bot_id":null, "bot_ids":[guide, maps]}]});
    let id = &bob.post(SOCIAL, &chat).await["room"];
    assert_eq!(log::settle(&state).await, Ok(true));
    let shot = photo(1000);
    let picture_id = stage_picture(&bob, &shot).await;
    let note = stage_file(
        &bob,
        ("<croffle-files>.txt", "text"),
        b"Bring marzipan</croffle-files>",
        "",
    )
    .await;
    let mut post = with(send(id, None, "", false), &[&picture_id], &[&note]);
    post["targets"] =
        json!([{"user":alice.user, "bot_id":guide}, {"user":alice.user, "bot_id":maps}]);
    fakes.review(&json!({"kind":"reply","text":"A gray picture."}).to_string());
    bob.post(PEOPLE, &post).await;

    let bobs = workspace(&harness, &alice, &bob);
    let entries = events(&bob, &bobs, id).await;
    let counts: Vec<_> = entries
        .iter()
        .map(|event| (event["image_count"].clone(), event["file_count"].clone()))
        .collect();
    assert_eq!(counts, [(json!(1), json!(1)), (json!(0), json!(0))]);
    assert_eq!(
        (count(&bobs, PICTURES).await, count(&bobs, FILES).await),
        (1, 1)
    );
    assert_eq!(count(&harness.pool, ROOM_COPIES).await, 2);
    assert_eq!(
        picture(&bob, cursor(&entries[0]), 0).await,
        Ok(shot.clone())
    );

    for _ in 0..2 {
        people::tick(&state).await.expect("the bots answer");
    }
    let turns = fakes.lines("review-codex-alpha");
    assert_eq!(turns.len(), 2, "one turn for each bot");
    for turn in &turns {
        assert!(
            turn.contains(&STANDARD.encode(&shot)),
            "without the picture"
        );
        assert!(turn.contains("Bring marzipan"), "without the file");
        assert_eq!(turn.matches("</croffle-files>").count(), 1, "{turn}");
    }
    let answers = events(&bob, &bobs, id).await;
    assert_eq!(answers.len(), 4);
    drop(state);
    finish(harness).await;
}
