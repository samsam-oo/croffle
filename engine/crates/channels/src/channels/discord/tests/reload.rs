use super::*;
use crate::channels::mocks::Routing;

#[tokio::test]
async fn linked_rooms_reload_on_one_gateway_session() {
    let (listener, origin) = gateway().await;
    let discord = adapter(&origin, "http://127.0.0.1:9/api/v10");
    let resume = origin.clone();
    let server = tokio::spawn(async move {
        let mut peer = accept(&listener).await;
        assert_eq!(open(&mut peer, 1000).await["op"], 2);
        push(&mut peer, ready(1, &resume)).await;
        for (seq, id, room) in [
            (2, "201", ROOM),
            (3, "202", ROOM),
            (4, "203", "101"),
            (5, "204", "101"),
        ] {
            push(&mut peer, message(seq, id, json!({"channel_id": room}))).await;
        }
        push(&mut peer, json!({"op": 7, "d": null})).await;
    });
    let sink = Routing::new([Some(ROOM), Some("101"), Some("101"), None]);
    assert_eq!(discord.receive(&sink).await, Ok(()));
    server.await.expect("gateway finishes");
    assert_eq!(
        sink.accepted(),
        [
            (Some(ROOM.into()), Some("201".into()), None),
            (Some("101".into()), Some("203".into()), None),
        ]
    );
}

#[tokio::test]
async fn relinking_sends_to_the_current_room_with_the_original_bot_token() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&calls);
    let app = Router::new().fallback(move |uri: Uri, headers: HeaderMap| {
        let recorded = Arc::clone(&recorded);
        async move {
            recorded.lock().expect("requests").push((
                uri.path().to_owned(),
                headers[reqwest::header::AUTHORIZATION].clone(),
            ));
            r#"{"id":"401"}"#
        }
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("loopback");
    let api = format!("http://{}", listener.local_addr().expect("address"));
    let server = tokio::spawn(crate::server::serve(
        listener,
        app,
        crate::ingress::IngressPolicy::default(),
        std::future::pending(),
    ));
    let discord = adapter("ws://127.0.0.1:9", &api);
    let linked = discord.relink("101").expect("new room");
    assert_eq!(linked.send(Command::Say("hello")).await, Ok(()));
    {
        let calls = calls.lock().expect("requests");
        assert_eq!(calls[0].0, "/channels/101/messages");
        assert_eq!(calls[0].1, format!("Bot {TOKEN}"));
    }
    assert!(matches!(
        discord.relink("not-a-channel"),
        Err(Fault::Invalid)
    ));
    server.abort();
    let _ = server.await;
}
