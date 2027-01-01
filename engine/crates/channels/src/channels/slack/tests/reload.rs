use super::*;
use crate::channels::mocks::Routing;

#[tokio::test]
async fn linked_rooms_reload_on_one_socket_mode_session() {
    let steps = vec![
        Step::Send(HELLO.into()),
        envelope("e1", message(ROOM, "1.1", "before")),
        envelope("e2", message(ROOM, "1.2", "old room")),
        envelope("e3", message("C0OTHERROOM", "1.3", "after")),
        envelope("e4", message("C0OTHERROOM", "1.4", "unlinked")),
        Step::Send(REFRESH.into()),
    ];
    let (mock, slack) = serve(opened(), Value::Null, steps).await;
    let sink = Routing::new([Some(ROOM), Some("C0OTHERROOM"), Some("C0OTHERROOM"), None]);
    assert_eq!(slack.receive(&sink).await, Ok(()));
    assert_eq!(
        sink.accepted(),
        [
            (Some(ROOM.into()), Some("1.1".into()), None),
            (Some("C0OTHERROOM".into()), Some("1.3".into()), None),
        ]
    );
    assert_eq!(
        mock.log(),
        ["connect", "ack:e1", "ack:e2", "ack:e3", "ack:e4"]
    );
}

#[tokio::test]
async fn relinking_sends_to_the_current_room_with_the_original_bot_token() {
    let (mock, slack) = serve(opened(), json!({"ok": true}), vec![]).await;
    let linked = slack.relink("C0OTHERROOM").expect("new room");
    assert_eq!(linked.send(Command::Say("hello")).await, Ok(()));
    let calls = mock.calls();
    assert_eq!(calls[0].0, "chat.postMessage");
    assert_eq!(calls[0].1, format!("Bearer {BOT}"));
    assert_eq!(calls[0].2["channel"], "C0OTHERROOM");
    assert!(matches!(slack.relink("not-a-channel"), Err(Fault::Invalid)));
}
