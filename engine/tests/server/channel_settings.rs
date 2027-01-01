//! Channel configuration kept in the `channels` setting: rooms saved at
//! startup and reused after a restart, tokens only from the environment and
//! never stored, invalid rooms and partial configurations refused without
//! saving, the sponsor checked before a change is saved, and saved rooms
//! never carried over to a different sponsor.

use std::ffi::OsString;

use croffle_engine::auth::Auth;
use croffle_engine::channels::Channels;
use croffle_engine::db::PgPool;
use croffle_engine::settings::EVENT_KIND;
use croffle_engine::{Fault, outbound};
use serde_json::{Value, json};

use crate::fakes::assert_no_secret;
use crate::support::TestDb;

const SLACK_ROOM: &str = "C0TESTROOM";
const OTHER_SLACK_ROOM: &str = "C0OTHERROOM";
const DISCORD_ROOM: &str = "100";
const TELEGRAM_ROOM: &str = "-100123";

/// Placeholder tokens, built at run time so the leak scan stays clean.
struct Tokens {
    slack_bot: String,
    slack_app: String,
    discord: String,
    telegram: String,
}

impl Tokens {
    fn new() -> Self {
        Self {
            slack_bot: format!("test-{}-credential", "slack-bot"),
            slack_app: format!("test-{}-credential", "slack-app"),
            discord: format!("test-{}-credential", "discord"),
            telegram: format!("12345:test-{}", "telegram-token"),
        }
    }

    fn slack(&self) -> [(&'static str, String); 2] {
        [
            ("CROFFLE_SLACK_TOKEN", self.slack_bot.clone()),
            ("CROFFLE_SLACK_APP_TOKEN", self.slack_app.clone()),
        ]
    }

    fn discord(&self) -> (&'static str, String) {
        ("CROFFLE_DISCORD_TOKEN", self.discord.clone())
    }

    fn telegram(&self) -> (&'static str, String) {
        ("CROFFLE_TELEGRAM_TOKEN", self.telegram.clone())
    }
}

fn sponsor(id: i64) -> (&'static str, String) {
    ("CROFFLE_CHANNEL_DEVICE", id.to_string())
}

fn room(platform: &str, room: &str) -> (&'static str, String) {
    let name = match platform {
        "slack" => "CROFFLE_SLACK_ROOM",
        "discord" => "CROFFLE_DISCORD_ROOM",
        "telegram" => "CROFFLE_TELEGRAM_ROOM",
        _ => unreachable!("unknown platform"),
    };
    (name, room.to_owned())
}

fn saved(
    sponsor: i64,
    slack: Option<&str>,
    discord: Option<&str>,
    telegram: Option<&str>,
) -> Value {
    json!({"sponsor": sponsor, "slack": slack, "discord": discord, "telegram": telegram})
}

struct Fixture {
    db: TestDb,
    pool: PgPool,
    devices: u8,
}

impl Fixture {
    async fn start() -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        Self {
            db,
            pool,
            devices: 0,
        }
    }

    async fn finish(self) {
        self.pool.close().await;
        self.db.drop_database().await;
    }

    /// A new active device row of `kind`.
    async fn device(&mut self, kind: &str) -> i64 {
        self.devices += 1;
        sqlx::query_scalar(
            "INSERT INTO croffle.devices (kind, key_hash) VALUES ($1, $2) RETURNING id",
        )
        .bind(kind)
        .bind(vec![self.devices; 32])
        .fetch_one(&self.pool)
        .await
        .expect("insert device")
    }

    async fn revoke(&self, device: i64) {
        Auth::new(self.pool.clone())
            .revoke(device)
            .await
            .expect("revoke device");
    }

    /// A start with exactly the variables in `vars`.
    async fn configure(&self, vars: &[(&'static str, String)]) -> Result<Channels, Fault> {
        let client = outbound::client().expect("client");
        Channels::configured_from(&self.pool, client, |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        })
        .await
    }

    /// The `channels` value and the device that wrote it.
    async fn saved(&self) -> Option<(Value, Option<i64>)> {
        sqlx::query_as("SELECT value, updated_by FROM croffle.settings WHERE key = 'channels'")
            .fetch_optional(&self.pool)
            .await
            .expect("read the channels setting")
    }

    /// Actor of every `settings_changed` event for `channels`, oldest first.
    async fn changes(&self) -> Vec<i64> {
        sqlx::query_scalar(
            "SELECT actor_id FROM croffle.events \
             WHERE kind = $1 AND text = 'channels' AND bot_id = 0 AND session_id = 0 \
             AND approval_id = 0 ORDER BY cursor",
        )
        .bind(EVENT_KIND)
        .fetch_all(&self.pool)
        .await
        .expect("read settings events")
    }
}

fn rooms(channels: &Channels) -> [Option<&str>; 3] {
    ["slack", "discord", "telegram"].map(|platform| channels.room(platform))
}

#[tokio::test]
async fn saved_routing_reloads_for_all_credentialled_platforms_without_a_restart() {
    let mut fixture = Fixture::start().await;
    let tokens = Tokens::new();
    let sponsor_id = fixture.device("device").await;
    let [bot, app] = tokens.slack();
    let source = fixture
        .configure(&[
            sponsor(sponsor_id),
            bot,
            app,
            tokens.discord(),
            tokens.telegram(),
            room("slack", SLACK_ROOM),
            room("discord", DISCORD_ROOM),
            room("telegram", TELEGRAM_ROOM),
        ])
        .await
        .expect("initial channels");
    let changed = saved(
        sponsor_id,
        Some(OTHER_SLACK_ROOM),
        Some("101"),
        Some("-200"),
    );
    let mut tx = fixture.pool.begin().await.expect("begin");
    croffle_engine::settings::put(&mut tx, sponsor_id, "channels", &changed, false)
        .await
        .expect("save live routing");
    tx.commit().await.expect("commit");
    let current = source.linked(&fixture.pool).await.expect("live snapshot");
    assert_eq!(
        rooms(&current),
        [Some(OTHER_SLACK_ROOM), Some("101"), Some("-200")]
    );
    for (platform, old) in [
        ("slack", SLACK_ROOM),
        ("discord", DISCORD_ROOM),
        ("telegram", TELEGRAM_ROOM),
    ] {
        let action = format!("/say {platform} must not go to the old room");
        assert_eq!(
            source
                .dispatch(&fixture.pool, sponsor_id, &action, old)
                .await,
            Err(Fault::Conflict)
        );
    }
    let mut tx = fixture.pool.begin().await.expect("begin");
    croffle_engine::settings::put(
        &mut tx,
        sponsor_id,
        "channels",
        &saved(sponsor_id, None, None, None),
        false,
    )
    .await
    .expect("unlink all");
    tx.commit().await.expect("commit");
    let current = source
        .linked(&fixture.pool)
        .await
        .expect("unlinked snapshot");
    assert_eq!(rooms(&current), [None, None, None]);
    assert_eq!(
        source
            .dispatch(
                &fixture.pool,
                sponsor_id,
                "/say slack do not send",
                OTHER_SLACK_ROOM
            )
            .await,
        Err(Fault::Unavailable),
    );
    drop(current);
    fixture.finish().await;
}
#[tokio::test]
async fn rooms_are_saved_once_and_reused_after_a_restart() {
    let mut fixture = Fixture::start().await;
    let tokens = Tokens::new();
    let owner = fixture.device("device").await;
    let [bot, app] = tokens.slack();

    let mut first = vec![sponsor(owner), bot.clone(), app.clone(), tokens.telegram()];
    first.extend([room("slack", SLACK_ROOM), room("telegram", TELEGRAM_ROOM)]);
    let channels = fixture.configure(&first).await.expect("first start");
    assert_eq!(
        rooms(&channels),
        [Some(SLACK_ROOM), None, Some(TELEGRAM_ROOM)]
    );
    let expected = saved(owner, Some(SLACK_ROOM), None, Some(TELEGRAM_ROOM));
    assert_eq!(fixture.saved().await, Some((expected.clone(), Some(owner))));
    assert_eq!(fixture.changes().await, [owner]);

    // Only the tokens: the sponsor and rooms come from the setting, and an
    // unchanged result writes nothing.
    let restart = [bot.clone(), app.clone(), tokens.telegram()];
    let channels = fixture.configure(&restart).await.expect("restart");
    assert_eq!(
        rooms(&channels),
        [Some(SLACK_ROOM), None, Some(TELEGRAM_ROOM)]
    );
    assert_eq!(fixture.saved().await, Some((expected.clone(), Some(owner))));
    assert_eq!(fixture.changes().await, [owner]);

    // A platform without tokens stays disabled and keeps its saved room.
    let channels = fixture
        .configure(&[bot.clone(), app.clone()])
        .await
        .expect("start without the Telegram token");
    assert_eq!(rooms(&channels), [Some(SLACK_ROOM), None, None]);
    let channels = fixture.configure(&[]).await.expect("start without tokens");
    assert_eq!(rooms(&channels), [None, None, None]);
    assert_eq!(fixture.saved().await, Some((expected, Some(owner))));
    assert_eq!(fixture.changes().await, [owner]);

    // A room variable replaces the saved room in one write.
    let moved = [
        bot,
        app,
        tokens.discord(),
        room("slack", OTHER_SLACK_ROOM),
        room("discord", DISCORD_ROOM),
    ];
    let channels = fixture.configure(&moved).await.expect("change rooms");
    assert_eq!(
        rooms(&channels),
        [Some(OTHER_SLACK_ROOM), Some(DISCORD_ROOM), None]
    );
    let expected = saved(
        owner,
        Some(OTHER_SLACK_ROOM),
        Some(DISCORD_ROOM),
        Some(TELEGRAM_ROOM),
    );
    assert_eq!(fixture.saved().await, Some((expected, Some(owner))));
    assert_eq!(fixture.changes().await, [owner, owner]);

    fixture.finish().await;
}

#[tokio::test]
async fn tokens_are_never_stored() {
    let mut fixture = Fixture::start().await;
    let tokens = Tokens::new();
    let owner = fixture.device("device").await;
    let [bot, app] = tokens.slack();
    let vars = [
        sponsor(owner),
        bot,
        app,
        tokens.discord(),
        tokens.telegram(),
        room("slack", SLACK_ROOM),
        room("discord", DISCORD_ROOM),
        room("telegram", TELEGRAM_ROOM),
    ];
    let channels = fixture.configure(&vars).await.expect("start");
    assert_eq!(
        rooms(&channels),
        [Some(SLACK_ROOM), Some(DISCORD_ROOM), Some(TELEGRAM_ROOM)]
    );
    let secret = tokens
        .telegram
        .split_once(':')
        .expect("bot id and secret")
        .1;
    assert_no_secret(
        &fixture.pool,
        &[],
        &[
            &tokens.slack_bot,
            &tokens.slack_app,
            &tokens.discord,
            &tokens.telegram,
            secret,
        ],
    )
    .await;
    fixture.finish().await;
}

#[tokio::test]
async fn invalid_or_partial_configurations_fail_without_saving() {
    let mut fixture = Fixture::start().await;
    let tokens = Tokens::new();
    let owner = fixture.device("device").await;
    let [bot, app] = tokens.slack();
    let cases: Vec<Vec<(&'static str, String)>> = vec![
        // Not a channel ID, or a direct message.
        vec![
            sponsor(owner),
            bot.clone(),
            app.clone(),
            room("slack", "general"),
        ],
        vec![
            sponsor(owner),
            bot.clone(),
            app.clone(),
            room("slack", "D0DIRECTMSG"),
        ],
        vec![sponsor(owner), tokens.telegram(), room("telegram", "042")],
        vec![
            sponsor(owner),
            tokens.discord(),
            room("discord", "#general"),
        ],
        // Tokens without any room, and a room without its tokens.
        vec![sponsor(owner), tokens.telegram()],
        vec![sponsor(owner), room("discord", DISCORD_ROOM)],
        vec![sponsor(owner), bot.clone(), room("slack", SLACK_ROOM)],
        // No usable sponsor once a channel is enabled.
        vec![bot.clone(), app.clone(), room("slack", SLACK_ROOM)],
        vec![
            ("CROFFLE_CHANNEL_DEVICE", "first".to_owned()),
            tokens.telegram(),
            room("telegram", TELEGRAM_ROOM),
        ],
        vec![
            sponsor(0),
            tokens.telegram(),
            room("telegram", TELEGRAM_ROOM),
        ],
        // One valid channel does not save another one's broken room.
        vec![
            sponsor(owner),
            tokens.telegram(),
            room("telegram", TELEGRAM_ROOM),
            tokens.discord(),
            room("discord", "general"),
        ],
    ];
    for vars in &cases {
        let names: Vec<_> = vars.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            fixture.configure(vars).await.err(),
            Some(Fault::Invalid),
            "{names:?}"
        );
    }
    assert_eq!(fixture.saved().await, None);
    assert!(fixture.changes().await.is_empty());

    // A saved room is checked like a variable before it is used.
    sqlx::query(
        "INSERT INTO croffle.settings (key, value, updated_by) VALUES ('channels', $1, $2)",
    )
    .bind(saved(owner, Some("D0DIRECTMSG"), None, None))
    .bind(owner)
    .execute(&fixture.pool)
    .await
    .expect("store a bad room");
    assert_eq!(
        fixture.configure(&[bot, app]).await.err(),
        Some(Fault::Invalid)
    );
    fixture.finish().await;
}

#[tokio::test]
async fn a_change_is_saved_only_for_an_active_device_sponsor() {
    let mut fixture = Fixture::start().await;
    let tokens = Tokens::new();
    let node = fixture.device("node").await;
    let revoked = fixture.device("device").await;
    fixture.revoke(revoked).await;
    let with = |id: i64| {
        vec![
            sponsor(id),
            tokens.telegram(),
            room("telegram", TELEGRAM_ROOM),
        ]
    };
    assert_eq!(
        fixture.configure(&with(node)).await.err(),
        Some(Fault::Forbidden)
    );
    assert_eq!(
        fixture.configure(&with(revoked)).await.err(),
        Some(Fault::Unauthorized)
    );
    assert_eq!(
        fixture.configure(&with(i64::MAX)).await.err(),
        Some(Fault::Unauthorized)
    );
    assert_eq!(fixture.saved().await, None);
    assert!(fixture.changes().await.is_empty());

    // An unchanged start after a revocation saves nothing; the revoked
    // sponsor is refused per message and per send instead.
    let owner = fixture.device("device").await;
    fixture.configure(&with(owner)).await.expect("start");
    fixture.revoke(owner).await;
    let channels = fixture
        .configure(&[tokens.telegram()])
        .await
        .expect("unchanged start");
    assert_eq!(rooms(&channels), [None, None, Some(TELEGRAM_ROOM)]);
    assert_eq!(fixture.changes().await, [owner]);
    // A change would need the revoked sponsor as actor.
    assert_eq!(
        fixture
            .configure(&[tokens.telegram(), room("telegram", "42")])
            .await
            .err(),
        Some(Fault::Unauthorized)
    );
    let expected = saved(owner, None, None, Some(TELEGRAM_ROOM));
    assert_eq!(fixture.saved().await, Some((expected, Some(owner))));
    fixture.finish().await;
}

#[tokio::test]
async fn a_new_sponsor_never_inherits_saved_rooms() {
    let mut fixture = Fixture::start().await;
    let tokens = Tokens::new();
    let first = fixture.device("device").await;
    let second = fixture.device("device").await;
    let [bot, app] = tokens.slack();
    let linked = [
        sponsor(first),
        bot.clone(),
        app.clone(),
        tokens.telegram(),
        room("slack", SLACK_ROOM),
        room("telegram", TELEGRAM_ROOM),
    ];
    fixture.configure(&linked).await.expect("first sponsor");
    let before = fixture.saved().await;

    // Without a room variable the saved room is not routed to the new
    // sponsor.
    for vars in [
        vec![sponsor(second), bot.clone(), app.clone()],
        vec![
            sponsor(second),
            bot.clone(),
            app.clone(),
            tokens.telegram(),
            room("slack", SLACK_ROOM),
        ],
    ] {
        assert_eq!(fixture.configure(&vars).await.err(), Some(Fault::Invalid));
    }
    assert_eq!(fixture.saved().await, before);
    assert_eq!(fixture.changes().await, [first]);

    // Explicit rooms move to the new sponsor; the rooms of disabled
    // platforms are cleared instead of carried over.
    let moved = [sponsor(second), bot, app, room("slack", OTHER_SLACK_ROOM)];
    let channels = fixture.configure(&moved).await.expect("new sponsor");
    assert_eq!(rooms(&channels), [Some(OTHER_SLACK_ROOM), None, None]);
    let expected = saved(second, Some(OTHER_SLACK_ROOM), None, None);
    assert_eq!(fixture.saved().await, Some((expected, Some(second))));
    assert_eq!(fixture.changes().await, [first, second]);
    assert_eq!(
        fixture.configure(&[tokens.telegram()]).await.err(),
        Some(Fault::Invalid)
    );

    // A set sponsor that matches the saved one keeps the saved rooms.
    let channels = fixture
        .configure(&[
            sponsor(second),
            tokens.telegram(),
            room("telegram", TELEGRAM_ROOM),
        ])
        .await
        .expect("relink Telegram");
    assert_eq!(rooms(&channels), [None, None, Some(TELEGRAM_ROOM)]);
    let expected = saved(second, Some(OTHER_SLACK_ROOM), None, Some(TELEGRAM_ROOM));
    assert_eq!(fixture.saved().await, Some((expected, Some(second))));
    fixture.finish().await;
}
