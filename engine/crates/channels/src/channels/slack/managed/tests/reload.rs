use super::*;
use std::sync::Mutex;

#[tokio::test]
async fn reload_applies_new_access_and_context_on_the_same_socket() {
    let steps = vec![
        Step::Send(HELLO.into()),
        Step::Send(envelope("e1", event(json!({}))).to_string()),
        Step::Send(envelope("e2", event(json!({}))).to_string()),
        Step::Send(
            envelope(
                "e3",
                event(json!({"channel": "C0OTHERROOM", "user": "U0OTHERUSER", "ts": "2.2"})),
            )
            .to_string(),
        ),
        Step::Send(REFRESH.into()),
    ];
    let (mock, slack) = serve(opened(), Value::Null, steps).await;
    let mut initial = connection();
    initial.config.all_rooms = false;
    initial.config.all_users = false;
    initial.config.users = vec![USER.into()];
    initial.config.rules.memory = true;
    let current = Mutex::new(initial);
    let accepted = Mutex::new(Vec::new());
    let mut link = slack.api.open("xapp-fake").await.expect("socket");
    session(
        &mut link,
        || ready(Ok(current.lock().expect("configuration").clone())),
        OWN,
        || mock.record("connected".into()),
        |_, _| panic!("no stop event"),
        |c, message| {
            if crate::channels::policy::refusal(&c, &message).is_none() {
                accepted
                    .lock()
                    .expect("accepted")
                    .push((message.id, c.config.rules.memory));
                if c.revision == 1 {
                    let mut current = current.lock().expect("configuration");
                    current.revision += 1;
                    current.config.rooms = vec!["C0OTHERROOM".into()];
                    current.config.users = vec!["U0OTHERUSER".into()];
                    current.config.rules.memory = false;
                }
            }
            ready(Ok(()))
        },
    )
    .await
    .expect("session completes");
    assert_eq!(
        *accepted.lock().expect("accepted"),
        [(TS.to_owned(), true), ("2.2".to_owned(), false)]
    );
    assert_eq!(
        mock.log(),
        ["connect", "connected", "ack:e1", "ack:e2", "ack:e3"]
    );
}
