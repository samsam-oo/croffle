use super::*;
use crate::channels::mocks::Routing;

#[tokio::test]
async fn linked_rooms_reload_inside_one_poll_batch_without_replaying_offsets() {
    let (telegram, mock) = bot().await;
    mock.queue([
        ok(json!([
            message(1, CHAT, 11, "before"),
            message(2, CHAT, 12, "old room"),
            message(3, -200, 13, "after"),
            message(4, -200, 14, "unlinked"),
            message(5, CHAT, 15, "relinked"),
        ])),
        (StatusCode::UNAUTHORIZED, json!({"ok": false})),
    ]);
    let sink = Routing::new([
        Some("-100123"),
        Some("-200"),
        Some("-200"),
        None,
        Some("-100123"),
    ]);
    assert!(telegram.receive(&sink).await.is_err());
    assert_eq!(
        sink.accepted(),
        [
            (Some("-100123".into()), Some("11".into()), Some("2".into())),
            (Some("-200".into()), None, Some("3".into())),
            (Some("-200".into()), Some("13".into()), Some("4".into())),
            (None, None, Some("5".into())),
            (Some("-100123".into()), Some("15".into()), Some("6".into())),
        ]
    );
    let requests = mock.requests();
    assert!(requests[0].1.get("offset").is_none());
    assert_eq!(requests[1].1["offset"], 6);
}

#[tokio::test]
async fn relinking_sends_to_the_current_chat_without_changing_the_token() {
    let (telegram, mock) = bot().await;
    mock.queue([ok(json!({"message_id": 9}))]);
    let linked = telegram.relink("-200").expect("new chat");
    assert_eq!(linked.send(Command::Say("hello")).await, Ok(()));
    let requests = mock.requests();
    assert_eq!(requests[0].0, path("sendMessage"));
    assert_eq!(requests[0].1["chat_id"], -200);
    assert!(matches!(telegram.relink("0"), Err(Fault::Invalid)));
}
