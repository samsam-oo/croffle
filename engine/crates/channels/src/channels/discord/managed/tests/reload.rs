use super::*;

struct Snapshot {
    current: Mutex<Connection>,
    accepted: Mutex<Vec<policy::Incoming>>,
}

#[async_trait::async_trait]
impl Inbox for Snapshot {
    fn connected(&self) {}

    async fn connection(&self) -> Result<Connection, Fault> {
        Ok(self.current.lock().expect("configuration").clone())
    }

    async fn accept(&self, c: &Connection, message: policy::Incoming) -> Result<(), Fault> {
        assert_eq!(
            c.revision,
            self.current.lock().expect("configuration").revision
        );
        self.accepted.lock().expect("accepted").push(message);
        Ok(())
    }
}

#[tokio::test]
async fn reload_changes_room_user_bot_and_dm_filters_without_replacing_the_handler() {
    let (_, api) = mock().await;
    let link = linked(&api).await;
    let initial = connection();
    let inbox = Snapshot {
        current: Mutex::new(initial.clone()),
        accepted: Mutex::default(),
    };
    let live = Live {
        inbox: &inbox,
        intake: Intake::new(&link, &initial),
    };
    live.message(&event(json!({"id": "201"})), None)
        .await
        .expect("before");
    {
        let mut current = inbox.current.lock().expect("configuration");
        current.revision += 1;
        current.config.rooms = vec!["101".into()];
        current.config.users = vec!["8".into()];
        current.config.roles.clear();
        current.config.rules.read_bots = false;
        current.config.rules.dm = false;
    }
    live.message(&event(json!({"id": "202"})), None)
        .await
        .expect("old access removed");
    let changed = |id, extra: Value| {
        let mut message = event(json!({"id": id, "channel_id": "101", "author": {"id": "8"}}));
        message
            .as_object_mut()
            .expect("message")
            .extend(extra.as_object().expect("extra").clone());
        message
    };
    live.message(&changed("203", json!({})), None)
        .await
        .expect("new route");
    live.message(
        &changed("204", json!({"author": {"id": "8", "bot": true}})),
        None,
    )
    .await
    .expect("bot disabled");
    live.message(
        &changed("205", json!({"guild_id": null, "channel_id": "501"})),
        None,
    )
    .await
    .expect("DM disabled");
    {
        let mut current = inbox.current.lock().expect("configuration");
        current.revision += 1;
        current.config.rules.read_bots = true;
        current.config.rules.dm = true;
    }
    live.message(
        &changed("206", json!({"author": {"id": "8", "bot": true}})),
        None,
    )
    .await
    .expect("bot enabled");
    live.message(
        &changed("207", json!({"guild_id": null, "channel_id": "501"})),
        None,
    )
    .await
    .expect("DM enabled");
    let heard: Vec<_> = inbox
        .accepted
        .lock()
        .expect("accepted")
        .iter()
        .map(|message| message.id.clone())
        .collect();
    assert_eq!(heard, ["201", "203", "206", "207"]);
}
