//! `croffle-engine delete-invitation-rooms`: only what was counted goes, and
//! only the rooms of invitation codes.

use std::process::Output;

use croffle_engine::db::PgPool;
use croffle_engine::people::invitation_rooms::{self, Peer, Stopped, Untold};

use super::*;
use crate::support::accounts::{Device, finish, start};
use crate::support::engine::{run, stdout};
use crate::support::invitations::{admitted, credential, hosted, joined, lobby, member, text};

const COMMAND: &str = "delete-invitation-rooms";
/// Nothing listens there.
const NOWHERE: &str = "http://127.0.0.1:1";
const SAID: &str = "The harbor at nine";

async fn command(db: &TestDb, args: &[&str]) -> Output {
    let (url, _) = db.url_with_password();
    let args = [&[COMMAND], args].concat();
    let env = [
        ("DATABASE_URL", url.as_str()),
        (secrets::KEY_VAR, invitations::ROOT),
    ];
    run(&args, &env).await
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

async fn execute(pool: &PgPool, sql: &'static str) {
    sqlx::query(sql).execute(pool).await.expect(sql);
}

/// `status` and one post of its host.
fn used(mut room: Value, status: &str) -> Value {
    room["status"] = json!(status);
    room["messages"] = json!([{"id":"5a".repeat(16), "author":room["host"], "kind":"message",
        "target":null, "reply_to":null, "text":SAID, "via_bot":false}]);
    room
}

/// Two accounts of one installation with four copies of old rooms, one of
/// them joined elsewhere, and a chat of the two as friends.
struct World {
    harness: Harness,
    _home: Fakes,
    alice: Device,
    bob: Device,
    bobs: PgPool,
    /// Started by Alice, joined by Bob.
    shared: Value,
    friends: Value,
}

impl World {
    async fn new() -> Self {
        let (harness, home) = start().await;
        let alice = Device::owner(&harness).await;
        let bob = alice.invite("bob").await;
        let bobs = harness.pool.workspace(&bob.user);
        let pool = &harness.pool;
        let origin = format!("http://{}", harness.addr());
        let [a, b, c] = [
            (alice.user.as_str(), "Alice"),
            (bob.user.as_str(), "Bob"),
            (&"cd".repeat(16), "Carol"),
        ]
        .map(|(id, name)| member(id, name, None, false));

        let shared = used(lobby("Harbor walk", &[a.clone(), b.clone()]), "active");
        hosted(pool, pool, &shared, None).await;
        admitted(pool, &shared, &bob.user, &"ab".repeat(32)).await;
        joined(&bobs, &shared, &bob.user, None, &origin).await;
        let elsewhere = lobby("Carol's garden", &[c, a]);
        joined(pool, &elsewhere, &alice.user, None, NOWHERE).await;
        let ended = lobby("Old plans", &[b]);
        let ended = used(ended, "closed");
        hosted(pool, &bobs, &ended, None).await;

        let request = json!({"op":"request", "username":"bob"});
        alice.post("/api/social", &request).await;
        bob.post("/api/social", &json!({"op":"accept", "user":alice.user}))
            .await;
        let chat = json!({"op":"chat", "members":[{"user":bob.user, "bot_id":null}],
                          "bot_id":null, "title":""});
        let friends = alice.post("/api/social", &chat).await["room"].take();
        let post = json!({"op":"send", "room":friends, "target":null, "text":"Still here",
                          "via_bot":false});
        alice.post(PEOPLE, &post).await;
        bob.get(PEOPLE).await;
        Self {
            harness,
            _home: home,
            alice,
            bob,
            bobs,
            shared,
            friends,
        }
    }

    /// All rows about any room, by workspace.
    async fn rows(&self, local: bool) -> Vec<Value> {
        let mut rows = Vec::new();
        for pool in [&self.harness.pool, &self.bobs] {
            let found: Value = sqlx::query_scalar(
                "SELECT jsonb_build_object( \
                     'rooms', (SELECT jsonb_agg(to_jsonb(r) - 'worker_until' ORDER BY id) \
                         FROM croffle.people_rooms r WHERE (local_version IS NOT NULL) = $1), \
                     'guests', (SELECT jsonb_agg(to_jsonb(g) ORDER BY g.room, member) \
                         FROM croffle.people_guests g JOIN croffle.people_rooms r ON r.id = g.room \
                         WHERE (local_version IS NOT NULL) = $1), \
                     'reads', (SELECT jsonb_agg(to_jsonb(s) ORDER BY s.room) \
                         FROM croffle.room_reads s JOIN croffle.people_rooms r ON r.id = s.room \
                         WHERE (local_version IS NOT NULL) = $1), \
                     'timelines', (SELECT jsonb_agg(to_jsonb(l) ORDER BY id) \
                         FROM croffle.local_rooms l WHERE $1))",
            )
            .bind(local)
            .fetch_one(pool)
            .await
            .expect("rows of rooms");
            rows.push(found);
        }
        rows
    }

    async fn total(&self) -> i64 {
        let accounts = invitation_rooms::survey(&self.harness.pool)
            .await
            .expect("count");
        invitation_rooms::total(&accounts)
    }

    async fn finish(self) {
        finish(self.harness).await;
    }
}

#[tokio::test]
async fn counting_changes_nothing_and_only_the_exact_total_deletes() {
    let world = World::new().await;
    let db = &world.harness.db;
    let before = world.rows(false).await;

    let output = command(db, &["--dry-run"]).await;
    assert!(output.status.success(), "{output:?}");
    let today: String =
        sqlx::query_scalar("SELECT to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD')")
            .fetch_one(&world.harness.pool)
            .await
            .expect("date");
    let [first, second, total] = stdout(&output).lines().collect::<Vec<_>>()[..] else {
        panic!("two accounts and the total: {output:?}")
    };
    // Rooms of a test that began before midnight are from yesterday.
    let undated = |line: &str| line.rsplit_once(' ').expect("date").0.to_owned();
    assert!(first.ends_with(&today) || first[first.len() - 10..] < today[..]);
    assert_eq!(
        undated(first),
        format!(
            "account {}: started here 1 open, 0 closed; joined 1 open, 0 closed; with posts 1; \
             latest",
            world.alice.user
        )
    );
    assert_eq!(
        undated(second),
        format!(
            "account {}: started here 0 open, 1 closed; joined 1 open, 0 closed; with posts 2; \
             latest",
            world.bob.user
        )
    );
    assert_eq!(total, "total 4");
    let hint = stderr(&output);
    assert!(hint.contains("Back up the database"), "{hint}");
    for private in ["Alice", "Harbor", SAID, NOWHERE] {
        assert!(!stdout(&output).contains(private) && !hint.contains(private));
    }
    assert_eq!(world.rows(false).await, before);

    for wrong in ["3", "5", "0"] {
        let output = command(db, &["--confirm", wrong]).await;
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(stderr(&output).contains("there are 4 such rooms"));
    }
    for incomplete in [&[][..], &["--confirm"], &["4"], &["--dry-run", "4"]] {
        let output = command(db, incomplete).await;
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(stderr(&output).contains("after a backup"));
    }
    // Closing comes first, whatever the caller does.
    let early = invitation_rooms::erase(&world.harness.pool, 5).await;
    assert_eq!(early, Err(Stopped::Total(4)));
    assert_eq!(world.rows(false).await, before);
    world.finish().await;
}

/// Everything that refers to the shared room in Alice's workspace, of which
/// a chat of its own answered with a bot.
async fn attach(world: &World) -> i64 {
    let pool = &world.harness.pool;
    let room = text(&world.shared["id"]);
    let friends = text(&world.friends);
    world.alice.bot("Planner").await;
    let bot = world.alice.get("/api/bots").await[0]["id"]
        .as_i64()
        .expect("bot ID");
    let session: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only, lease, lease_expires) \
         VALUES ($1, false, 'Harbor walk · Shared chat', true, 1, \
                 now() + interval '2 seconds') RETURNING id",
    )
    .bind(bot)
    .fetch_one(pool)
    .await
    .expect("hidden chat with a turn that is ending");
    sqlx::query(
        "INSERT INTO croffle.people_sessions (room, bot_id, session_id) VALUES ($1, $2, $3)",
    )
    .bind(room)
    .bind(bot)
    .bind(session)
    .execute(pool)
    .await
    .expect("link of the hidden chat");
    for statement in [
        "INSERT INTO croffle.people_invites (room, token_hash) VALUES ($1, sha256('invite'))",
        "INSERT INTO croffle.people_sent (room, id, digest) VALUES ($1, repeat('6', 32), sha256('x'))",
        "INSERT INTO croffle.room_reads (room, count) VALUES ($1, 1)",
        "INSERT INTO croffle.people_turns (room) VALUES ($1)",
        "INSERT INTO croffle.people_requests (room, question, revision) \
         VALUES ($1, jsonb_build_object('id', repeat('5', 32), 'kind', 'message'), 0)",
        "INSERT INTO croffle.inbox_posts (room, target, pos, kind, mentions, received_at) \
         VALUES ($1, repeat('5', 32), 0, 'reply', '{}', now())",
        "INSERT INTO croffle.chat_order (position, room_id) \
         SELECT 1000, roster_id FROM croffle.people_rooms r WHERE id = $1 \
             AND NOT EXISTS (SELECT 1 FROM croffle.chat_order o WHERE o.room_id = r.roster_id)",
        "INSERT INTO croffle.people_joining (room, attempt) VALUES ($1, 'left over')",
    ] {
        sqlx::query(statement)
            .bind(room)
            .execute(pool)
            .await
            .expect(statement);
    }
    for id in [room, friends] {
        for statement in [
            "INSERT INTO croffle.inbox_reads (id, resolved) \
             VALUES ('room:' || $1 || ':' || repeat('5', 32), false)",
            "UPDATE croffle.devices SET alert_chats = alert_chats || \
             jsonb_build_object('room:' || $1::text, 'muted')",
        ] {
            sqlx::query(statement)
                .bind(id)
                .execute(pool)
                .await
                .expect(statement);
        }
    }
    session
}

#[tokio::test]
async fn deleting_takes_all_of_the_old_rooms_and_nothing_of_friends() {
    let world = World::new().await;
    let pool = &world.harness.pool;
    let session = attach(&world).await;
    let friends = world.rows(true).await;
    assert!(friends[0]["timelines"].to_string().contains("Still here"));

    let output = command(&world.harness.db, &["--confirm", "4"]).await;
    assert!(output.status.success(), "{output:?}");
    // Bob is a guest of Alice on this installation, which needs no message.
    let report = stdout(&output);
    let untold: Vec<&str> = report.lines().filter(|l| l.contains("room ")).collect();
    assert_eq!(untold.len(), 1 + 1, "{report}");
    assert!(untold[1].ends_with(&format!("its host at {NOWHERE}")));
    assert!(report.contains("Deleted 4 rooms"), "{report}");
    assert!(report.contains("events of 1 hidden chats"), "{report}");
    for kept in ["notes", "AI providers", "backups", "other people"] {
        assert!(report.contains(kept), "{report}");
    }

    assert_eq!(world.total().await, 0);
    assert_eq!(world.rows(true).await, friends);
    for workspace in [pool, &world.bobs] {
        let left: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM croffle.people_invites) \
                 + (SELECT count(*) FROM croffle.people_guests) \
                 + (SELECT count(*) FROM croffle.people_sent) \
                 + (SELECT count(*) FROM croffle.people_requests) \
                 + (SELECT count(*) FROM croffle.people_turns) \
                 + (SELECT count(*) FROM croffle.people_sessions) \
                 + (SELECT count(*) FROM croffle.people_joining) \
                 + (SELECT count(*) FROM croffle.people_hosts) \
                 + (SELECT count(*) FROM croffle.room_reads r WHERE NOT EXISTS ( \
                       SELECT 1 FROM croffle.people_rooms p WHERE p.id = r.room)) \
                 + (SELECT count(*) FROM croffle.inbox_posts r WHERE NOT EXISTS ( \
                       SELECT 1 FROM croffle.people_rooms p WHERE p.id = r.room)) \
                 + (SELECT count(*) FROM croffle.chat_order r WHERE room_id IS NOT NULL \
                       AND NOT EXISTS (SELECT 1 FROM croffle.people_rooms p \
                           WHERE p.roster_id = r.room_id))",
        )
        .fetch_one(workspace)
        .await
        .expect("dependent rows");
        assert_eq!(left, 0);
    }
    let named: (Vec<String>, Value) = sqlx::query_as(
        "SELECT ARRAY(SELECT split_part(id, ':', 2) FROM croffle.inbox_reads \
                      WHERE starts_with(id, 'room:')), \
                (SELECT alert_chats FROM croffle.devices WHERE id = $1)",
    )
    .bind(world.alice.number)
    .fetch_one(pool)
    .await
    .expect("marks and alerts");
    let friend = text(&world.friends);
    assert_eq!(named.0, [friend]);
    assert_eq!(named.1, json!({format!("room:{friend}"): "muted"}));
    let deleted: bool = sqlx::query_scalar(
        "SELECT deleted_at IS NOT NULL FROM croffle.session_records WHERE id = $1",
    )
    .bind(session)
    .fetch_one(pool)
    .await
    .expect("hidden chat");
    assert!(deleted);

    for device in [&world.alice, &world.bob] {
        let listing = device.get(PEOPLE).await;
        let rooms = listing["rooms"].as_array().expect("rooms");
        assert_eq!(rooms.len(), 1);
        assert_eq!(rooms[0]["room"]["id"], world.friends);
        assert_eq!(rooms[0]["room"]["messages"][0]["text"], "Still here");
    }
    world.finish().await;
}

#[tokio::test]
async fn an_interruption_between_accounts_leaves_whole_accounts_to_repeat() {
    let world = World::new().await;
    let db = &world.harness.db;
    let admin = db.pool().await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE FUNCTION public.interrupted() RETURNS trigger LANGUAGE plpgsql AS \
             $$ BEGIN RAISE EXCEPTION 'interrupted'; END $$; \
         CREATE TRIGGER interrupted BEFORE DELETE ON croffle.people_rooms FOR EACH ROW \
             WHEN (OLD.workspace_id = '{}') EXECUTE FUNCTION public.interrupted()",
        world.bob.user
    )))
    .execute(admin.raw())
    .await
    .expect("interruption");

    let output = command(db, &["--confirm", "4"]).await;
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(stderr(&output).contains("Accounts that were done stay done"));
    assert!(!stdout(&output).contains("Deleted"));
    // Alice's are gone, with the entries of the host directory. Bob has all
    // of his, now closed.
    assert_eq!(world.total().await, 2);
    let hosts: Vec<String> = sqlx::query_scalar("SELECT user_id FROM croffle.people_hosts")
        .fetch_all(&world.harness.pool)
        .await
        .expect("host directory");
    assert_eq!(hosts, [world.bob.user.as_str()]);
    let open: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.people_rooms WHERE local_version IS NULL AND status <> 'closed'")
            .fetch_one(&world.bobs)
            .await
            .expect("open rooms");
    assert_eq!(open, 0);

    execute(&admin, "DROP TRIGGER interrupted ON croffle.people_rooms").await;
    admin.close().await;
    let stale = command(db, &["--confirm", "4"]).await;
    assert_eq!(stale.status.code(), Some(1), "{stale:?}");
    assert_eq!(world.total().await, 2);
    let output = command(db, &["--confirm", "2"]).await;
    assert!(output.status.success(), "{output:?}");
    // Both sides of the shared room were closed by the first attempt.
    assert!(!stdout(&output).contains("did not confirm"), "{output:?}");
    assert_eq!(world.total().await, 0);
    assert_eq!(
        world.bob.get(PEOPLE).await["rooms"][0]["room"]["id"],
        world.friends
    );
    world.finish().await;
}

#[tokio::test]
async fn other_installations_learn_that_a_room_closed_or_are_listed() {
    let (host, _host_home) = start().await;
    let (guest, _guest_home) = start().await;
    let alice = Device::owner(&host).await;
    let bob = Device::owner(&guest).await;
    let origin = format!("http://{}", host.addr());
    let people = [
        member(&alice.user, "Alice", None, false),
        member(&bob.user, "Bob", None, false),
    ];
    let mut keys = Vec::new();
    let mut rooms = Vec::new();
    for title in ["Left by the guest", "Closed by the host", "Never fetched"] {
        let room = used(lobby(title, &people), "active");
        let key = credential(&origin, &room, &bob.user);
        hosted(&host.pool, &host.pool, &room, None).await;
        admitted(&host.pool, &room, &bob.user, &key).await;
        keys.push(format!("Croffle-Room {key}"));
        rooms.push(room);
    }
    joined(&guest.pool, &rooms[0], &bob.user, None, &origin).await;

    // The guest's side goes: its host hears of it.
    let output = command(&guest.db, &["--confirm", "1"]).await;
    assert!(output.status.success(), "{output:?}");
    assert!(!stdout(&output).contains("did not confirm"), "{output:?}");
    let status: String =
        sqlx::query_scalar("SELECT status FROM croffle.people_rooms WHERE id = $1")
            .bind(text(&rooms[0]["id"]))
            .fetch_one(&host.pool)
            .await
            .expect("room of the host");
    assert_eq!(status, "closed");

    // The host's side: a guest that asks in time learns it, whoever else
    // does not is named.
    let fetch = async {
        let pull = json!({"op":"pull", "room":rooms[1]["id"], "known":121});
        loop {
            let response = post(host.addr(), EXCHANGE, &keys[1], &pull).await;
            if response.status == 200 {
                break parsed(response, 200);
            }
            assert_eq!(response.status, 204, "{response:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let close = invitation_rooms::close(&host.pool, 3, Duration::from_secs(2));
    let (untold, fetched) = tokio::join!(close, fetch);
    assert_eq!(fetched["status"], "closed");
    assert_eq!(
        untold,
        Ok(vec![Untold {
            room: text(&rooms[2]["id"]).to_owned(),
            peer: Peer::Guest(bob.user.clone()),
        }])
    );
    // Still there until deleted, and then unknown to its guests.
    let known = json!({"op":"pull", "room":rooms[2]["id"], "known":null});
    let timeline = parsed(post(host.addr(), EXCHANGE, &keys[2], &known).await, 200);
    assert_eq!(timeline["status"], "closed");
    let erased = invitation_rooms::erase(&host.pool, 3).await;
    assert_eq!(erased.map(|erased| erased.rooms), Ok(3));
    refused(post(host.addr(), EXCHANGE, &keys[2], &known).await);
    finish(guest).await;
    finish(host).await;
}
