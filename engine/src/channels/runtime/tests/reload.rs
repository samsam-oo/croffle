use super::*;

fn parked(state: &AppState, c: &Connection) -> Running {
    let wake = open(state, c);
    Running {
        id: c.id.clone(),
        managed: Arc::clone(&state.channels.managed),
        connection: c.clone(),
        task: tokio::spawn(std::future::pending()),
        listener: matches!(c.config.provider.as_str(), "slack" | "discord")
            .then(|| tokio::spawn(std::future::pending())),
        wake,
        changes: state.changes.clone(),
    }
}

#[tokio::test]
async fn reload_replaces_only_the_rotated_provider_session() {
    let db = Database::create().await;
    let state = AppState::new(db.pool.clone());
    let mut slack = slack('1');
    let mut discord = connection(
        '2',
        json!({"provider": "discord", "rooms": ["100"], "users": ["7"]}),
    );
    discord.identity = "900".into();
    store(&db, &mut slack).await;
    store(&db, &mut discord).await;
    let mut running = HashMap::from([
        (slack.id.clone(), parked(&state, &slack)),
        (discord.id.clone(), parked(&state, &discord)),
    ]);
    let slack_worker = running[&slack.id].task.id();
    let slack_session = running[&slack.id].listener.as_ref().expect("session").id();
    let discord_worker = running[&discord.id].task.id();
    let discord_session = running[&discord.id]
        .listener
        .as_ref()
        .expect("session")
        .id();

    slack.config.name = "Renamed".into();
    slack.config.rules.memory = false;
    slack.config.rules.app_tools = false;
    slack.config.user_rate = 3;
    update(&db, &mut slack).await;
    discord.config.blocked_rooms.push("101".into());
    update(&db, &mut discord).await;
    refresh(&state, &mut running).await.expect("live policy");
    assert_eq!(running[&slack.id].task.id(), slack_worker);
    assert_eq!(
        running[&slack.id].listener.as_ref().expect("session").id(),
        slack_session
    );
    assert_eq!(running[&discord.id].task.id(), discord_worker);
    assert_eq!(
        running[&discord.id]
            .listener
            .as_ref()
            .expect("session")
            .id(),
        discord_session
    );

    sqlx::query("UPDATE croffle.channel_connections SET generation = $2, revision = revision + 1 WHERE id = $1")
        .bind(&slack.id)
        .bind("3".repeat(64))
        .execute(&db.pool)
        .await
        .expect("rotate the Slack credential");
    refresh(&state, &mut running)
        .await
        .expect("rotate one session");
    assert_eq!(running[&slack.id].task.id(), slack_worker);
    assert_ne!(
        running[&slack.id].listener.as_ref().expect("session").id(),
        slack_session
    );
    assert_eq!(running[&discord.id].task.id(), discord_worker);
    assert_eq!(
        running[&discord.id]
            .listener
            .as_ref()
            .expect("session")
            .id(),
        discord_session
    );
    drop(running);
    db.drop().await;
}

#[tokio::test]
async fn reload_decodes_and_deduplicates_with_the_latest_policy() {
    let db = Database::create().await;
    let state = AppState::new(db.pool.clone());
    let mut c = slack('3');
    store(&db, &mut c).await;
    let initial = c.clone();
    let inbox = Open {
        state: &state,
        c: &initial,
    };
    c.config.rooms = vec!["C0NEWROOM".into()];
    c.config.users = vec!["U0NEWUSER".into()];
    c.config.rules.memory = false;
    c.config.rules.user_profile = false;
    c.config.rules.app_tools = false;
    c.config.rules.typing = false;
    c.config.instructions = "Use the new channel instructions".into();
    update(&db, &mut c).await;
    let latest = inbox
        .connection()
        .await
        .expect("current policy on the old session");
    assert_eq!(latest.revision, c.revision);
    assert!(!latest.config.rules.memory && !latest.config.rules.user_profile);
    assert!(!latest.config.rules.app_tools && !latest.config.rules.typing);
    assert_eq!(latest.config.instructions, c.config.instructions);
    inbox
        .accept(&latest, message("1", "old route"))
        .await
        .expect("ignored");
    let current = Incoming {
        room: "C0NEWROOM".into(),
        sender: "U0NEWUSER".into(),
        ..message("2", "new route")
    };
    inbox
        .accept(&latest, current.clone())
        .await
        .expect("new route");
    inbox
        .accept(&latest, current)
        .await
        .expect("provider replay");
    assert_eq!(rows(&db).await, [row("2", Some("new route"))]);

    sqlx::query("UPDATE croffle.channel_connections SET generation = $2, revision = revision + 1 WHERE id = $1")
        .bind(&c.id)
        .bind("4".repeat(64))
        .execute(&db.pool)
        .await
        .expect("replace credentials");
    assert!(matches!(inbox.connection().await, Err(Fault::Conflict)));
    db.drop().await;
}

#[tokio::test]
async fn stale_pruning_cannot_drop_messages_admitted_by_new_settings() {
    let db = Database::create().await;
    let state = AppState::new(db.pool.clone());
    let mut c = slack('4');
    store(&db, &mut c).await;
    let stale = c.clone();
    c.config.rooms.push("C0NEWROOM".into());
    update(&db, &mut c).await;
    accept(
        &state,
        &c,
        Incoming {
            room: "C0NEWROOM".into(),
            ..message("1", "still waiting")
        },
    )
    .await
    .expect("accepted under the new settings");
    assert_eq!(prune(&db.pool, &stale).await, Err(Fault::Conflict));
    assert_eq!(rows(&db).await, [row("1", Some("still waiting"))]);
    db.drop().await;
}

#[tokio::test]
async fn a_cosmetic_edit_preserves_the_reply_but_a_policy_edit_bars_it() {
    use crate::channels::commands::Operation;
    use axum::routing::post;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let db = Database::create().await;
    let sponsor = db.pair().await;
    let (owner, _) = db.chat(sponsor, "Answering bot").await;
    let config = registry::Config {
        name: "Before".into(),
        provider: "slack".into(),
        owner,
        enabled: true,
        all_rooms: true,
        all_users: true,
        ..registry::Config::default()
    };
    let c = registry::insert(
        &db.pool,
        sponsor,
        config.clone(),
        registry::Secrets {
            token: "test-bot-credential".into(),
            app_token: "test-app-credential".into(),
        },
        "U0TESTBOT",
    )
    .await
    .expect("connection");
    let calls = Arc::new(AtomicUsize::new(0));
    let recorded = Arc::clone(&calls);
    let app = axum::Router::new().route(
        "/chat.postMessage",
        post(move || {
            let calls = Arc::clone(&recorded);
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                r#"{"ok":true,"ts":"1.1"}"#
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback");
    let api = url::Url::parse(&format!(
        "http://{}/",
        listener.local_addr().expect("address")
    ))
    .expect("URL");
    let server = tokio::spawn(crate::server::serve(
        listener,
        app,
        crate::ingress::IngressPolicy::default(),
        std::future::pending(),
    ));
    let mut renamed = config;
    renamed.name = "After".into();
    let renamed = registry::save(
        &db.pool,
        sponsor,
        Some(&c.id),
        Some(c.revision),
        renamed,
        None,
    )
    .await
    .expect("cosmetic save during the answer");
    let reply = Operation {
        op: "reply".into(),
        channel: "C0TESTROOM".into(),
        message: "0.1".into(),
        text: "the already prepared answer".into(),
        ..Operation::default()
    };
    let result = slack::TEST_API
        .scope(
            api.clone(),
            crate::channels::commands::deliver(&db.pool, &c, &reply),
        )
        .await;
    assert_eq!(result, Ok("1.1".into()));
    let mut restricted = renamed.config;
    restricted.rules.app_tools = !restricted.rules.app_tools;
    registry::save(
        &db.pool,
        sponsor,
        Some(&c.id),
        Some(renamed.revision),
        restricted,
        None,
    )
    .await
    .expect("change tool authority");
    let result = slack::TEST_API
        .scope(
            api,
            crate::channels::commands::deliver(&db.pool, &c, &reply),
        )
        .await;
    assert_eq!(result, Err(Fault::Conflict));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    server.abort();
    let _ = server.await;
    db.drop().await;
}

#[tokio::test]
async fn a_message_queued_before_rotation_is_recorded_once_with_the_new_snapshot() {
    let db = Database::create().await;
    let state = AppState::new(db.pool.clone());
    let mut c = slack('6');
    c.config.rules.receive_only = true;
    store(&db, &mut c).await;
    let (bot, _) = db.chat(c.sponsor, "Channel bot").await;
    c.config.owner = bot;
    update(&db, &mut c).await;
    accept(&state, &c, message("1", "queued before rotation"))
        .await
        .expect("queue");
    accept(&state, &c, message("1", "queued before rotation"))
        .await
        .expect("provider replay");
    sqlx::query("UPDATE croffle.channel_connections SET generation = $2, revision = revision + 1 WHERE id = $1")
        .bind(&c.id).bind("7".repeat(64)).execute(&db.pool).await.expect("rotate");
    let latest = registry::get(&db.pool, &c.id).await.expect("new snapshot");
    assert_eq!(next(&state, &latest).await, Ok(true));
    assert_eq!(next(&state, &latest).await, Ok(false));
    assert_eq!(rows(&db).await, [row("1", None)]);
    let recorded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind = 'channel' AND bot_id = $1",
    )
    .bind(bot)
    .fetch_one(&db.pool)
    .await
    .expect("one event");
    assert_eq!(recorded, 1);
    db.drop().await;
}
#[tokio::test]
async fn reload_bars_prepared_posts_to_an_old_outgoing_target_and_disabled_hooks() {
    use crate::channels::commands::{self, Operation};

    let db = Database::create().await;
    let sponsor = db.pair().await;
    let (owner, _) = db.chat(sponsor, "Webhook bot").await;
    let config = registry::Config {
        name: "Outgoing".into(),
        provider: "outgoing".into(),
        owner,
        enabled: true,
        ..registry::Config::default()
    };
    let secrets = |target: &str| registry::Secrets {
        token: target.into(),
        app_token: String::new(),
    };
    let before = registry::insert(
        &db.pool,
        sponsor,
        config.clone(),
        secrets("https://hooks.example.invalid/old"),
        "",
    )
    .await
    .expect("outgoing hook");
    let current = registry::save(
        &db.pool,
        sponsor,
        Some(&before.id),
        Some(before.revision),
        config,
        Some(secrets("https://hooks.example.invalid/new")),
    )
    .await
    .expect("replace target");
    let post = Operation {
        op: "send".into(),
        payload: Some(json!({"run": 1})),
        ..Operation::default()
    };
    assert_eq!(
        commands::deliver(&db.pool, &before, &post).await,
        Err(Fault::Conflict)
    );
    let mut paused = current.config.clone();
    paused.enabled = false;
    let paused = registry::save(
        &db.pool,
        sponsor,
        Some(&current.id),
        Some(current.revision),
        paused,
        None,
    )
    .await
    .expect("disable");
    assert_eq!(
        commands::deliver(&db.pool, &paused, &post).await,
        Err(Fault::Forbidden)
    );
    assert_eq!(
        commands::deliver(&db.pool, &current, &post).await,
        Err(Fault::Conflict)
    );
    db.drop().await;
}
#[tokio::test]
async fn the_same_inbox_worker_uses_new_receive_only_settings() {
    let db = Database::create().await;
    let state = AppState::new(db.pool.clone());
    let mut c = slack('5');
    store(&db, &mut c).await;
    let (bot, _) = db.chat(c.sponsor, "Channel bot").await;
    c.config.owner = bot;
    update(&db, &mut c).await;
    let original = c.clone();
    let wake = open(&state, &c);
    accept(&state, &c, message("1", "do not send an answer"))
        .await
        .expect("queue");
    c.config.rules.receive_only = true;
    update(&db, &mut c).await;
    let mut events = state.events.subscribe();
    let mut worker = Box::pin(work(&state, &original, &wake));
    time::timeout(Duration::from_secs(5), async {
        tokio::select! {
            _ = &mut worker => panic!("worker ended"),
            _ = events.recv() => {}
        }
    })
    .await
    .expect("the stored-only message is recorded");
    drop(worker);
    assert_eq!(rows(&db).await, [row("1", None)]);
    let stored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind = 'channel' AND bot_id = $1",
    )
    .bind(bot)
    .fetch_one(&db.pool)
    .await
    .expect("stored channel message");
    let answers: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.events WHERE kind = 'ai_started'")
            .fetch_one(&db.pool)
            .await
            .expect("no AI turn");
    assert_eq!(stored, 1);
    assert_eq!(answers, 0);
    db.drop().await;
}
