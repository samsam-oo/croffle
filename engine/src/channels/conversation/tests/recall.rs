//! What people say to the bot on Discord is learned on its own, like the
//! user's chats in the app, and known in a later conversation: from the
//! posted answer over the review of the real `channel` events to the prompt
//! that quotes MEMORY. What the rules or the bot's settings leave out never
//! gets there.

use super::*;
use crate::documents::idle;

const ANSWER: &str = "Noted.";
/// Two people, the ID of one the start of the other's.
const SPEAKER: &str = "71";
const OTHER: &str = "710";

/// A Discord connection that answers everyone and shares the notes with them.
async fn open() -> Live {
    let rules = json!({
        "receive_only": false, "reply": "same", "typing": false, "memory": true,
        "user_profile": true, "memory_scope": "all", "memory_in_rooms": true,
    });
    let mut live = Live::with(ANSWER, "discord", rules).await;
    live.c.config.all_users = true;
    live
}

/// A message to the bot in the room.
fn said(id: &str, sender: &str, text: &str) -> Incoming {
    let name = if sender == SPEAKER { "Daniel" } else { "Mina" };
    Incoming {
        room: GUILD_ROOM.to_owned(),
        sender_name: Some(name.to_owned()),
        ..message(id, sender, text)
    }
}

/// Lets every later run answer `text`.
fn answer(live: &Live, text: &str) {
    let quoted = json!(text).to_string();
    let escaped = &quoted[1..quoted.len() - 1];
    fs::write(live.dir.path().join("answer"), escaped).expect("set the answer");
}

fn fact(source: i64, evidence: &str, text: &str) -> Value {
    json!({ "source": source, "evidence": evidence, "text": text })
}

/// One pass of the background review, without a quiet period.
async fn pass(live: &Live) -> Result<usize, Fault> {
    let state = &live.state;
    idle::pass(&state.pool, &state.events, &state.ai, Duration::ZERO).await
}

/// An answered Discord message as it is kept for the review.
#[derive(sqlx::FromRow)]
struct Kept {
    /// Cursor of the answer.
    source: i64,
    sender: String,
    memory: bool,
    request: String,
    reply: String,
}

/// All of them with the `channel` events they name, oldest first.
async fn kept(live: &Live) -> Vec<Kept> {
    sqlx::query_as(
        "SELECT t.reply_cursor AS source, t.sender, t.memory, q.text AS request, \
             a.text AS reply \
         FROM croffle.discord_turns t \
         JOIN croffle.events q ON q.cursor = t.request_cursor AND q.kind = 'channel' \
         JOIN croffle.events a ON a.cursor = t.reply_cursor AND a.kind = 'channel' \
         ORDER BY t.reply_cursor",
    )
    .fetch_all(&live.db.pool)
    .await
    .expect("answered messages")
}

/// The turns that the last run was sent to review.
fn reviewed(live: &Live) -> Vec<Value> {
    let prompts = fs::read_to_string(live.dir.path().join("prompts")).expect("prompts");
    let line = prompts.lines().last().expect("a prompt");
    let line: Value = serde_json::from_str(line).expect("a prompt");
    let prompt = line["message"]["content"].as_str().expect("text");
    prompt
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|turn| turn["source"].is_i64())
        .collect()
}

/// The lines of the answering bot's MEMORY.
async fn notes(live: &Live) -> Vec<String> {
    let memory: String = sqlx::query_scalar(
        "SELECT d.content FROM croffle.bot_contexts x \
         JOIN croffle.documents d ON d.id = x.memory_document_id WHERE x.bot_id = $1",
    )
    .bind(live.c.config.owner)
    .fetch_one(&live.db.pool)
    .await
    .expect("MEMORY");
    memory.lines().map(str::to_owned).collect()
}

/// Turns the bot's own Memory switch.
async fn learn(live: &Live, memory: bool) {
    let key = settings::learning_key(live.c.config.owner);
    let value = json!({
        "memory": memory, "skills": true, "skill_steps": 10, "auto_enable": true,
        "dream": true, "dream_hour": 3, "dream_zone": "UTC",
    });
    let mut tx = live.db.pool.begin().await.expect("begin");
    settings::put(&mut tx, live.c.sponsor, &key, &value, false)
        .await
        .expect("store the setting");
    tx.commit().await.expect("commit");
}

#[tokio::test]
async fn what_a_person_said_is_known_later_without_being_asked_to_remember() {
    let live = open().await;
    let pool = &live.db.pool;
    let profile = "Discord user 71 is Daniel, who runs this engine.";
    sqlx::query("UPDATE croffle.documents SET content = $1 WHERE bot_id IS NULL")
        .bind(profile)
        .execute(pool)
        .await
        .expect("write the profile");

    let text = "요즘은 심해 잠수정 조종사로 일해.\n주말에는 도자기를 빚고.";
    let m = said("701", SPEAKER, text);
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    let bot = bot_name(pool, live.c.config.owner).await.expect("bot");
    let turns = kept(&live).await;
    assert_eq!(turns.len(), 1);
    let turn = &turns[0];
    assert_eq!((turn.sender.as_str(), turn.memory), (SPEAKER, true));
    assert_eq!(turn.request, format!("discord 701 in {SPEAKER}\n{text}"));
    assert_eq!(
        turn.reply,
        format!("discord {GUILD_POSTED} out {bot}\n{ANSWER}")
    );
    let source = turn.source;
    // Nothing poses as a chat of the app.
    let posed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind IN ('user', 'ai_started', 'assistant')",
    )
    .fetch_one(pool)
    .await
    .expect("events");
    assert_eq!(posed, 0);

    let job = "Works as a deep-sea submersible pilot.";
    let craft = "Makes pottery on weekends.";
    let facts = json!({ "facts": [
        fact(source, "심해 잠수정 조종사로 일해", job),
        fact(source, "일해.\n주말에는 도자기를 빚고", craft),
    ] });
    answer(&live, &facts.to_string());
    assert_eq!(pass(&live).await, Ok(1));
    let sent = reviewed(&live);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["source"], source);
    assert_eq!(sent[0]["speaker"], "Discord user 71");
    assert_eq!(sent[0]["user"], text);
    assert_eq!(sent[0]["assistant"], ANSWER);
    let known = [job, craft].map(|text| format!("- Discord user 71: {text} (#{source})"));
    let notes = notes(&live).await;
    assert!(known.iter().all(|note| notes.contains(note)), "{notes:?}");

    // Another conversation, which has nothing of the first one but MEMORY.
    live.calls();
    let reply = "심해 잠수정 조종사이고, 주말에는 도자기를 빚으시죠.";
    answer(&live, reply);
    let m = within(GUILD_THREAD, said("702", SPEAKER, "내가 뭐하던 사람임"));
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    let asked = live.asked();
    assert_eq!(asked.len(), 3);
    let data = &asked[2];
    assert_eq!(data["message"]["from"], SPEAKER);
    assert_eq!(data["message"]["name"], "Daniel");
    assert_eq!(data["message"]["text"], "내가 뭐하던 사람임");
    assert_eq!(data["history"], json!([]));
    assert_eq!(data["user_profile"], profile);
    let memory = data["memory"].as_str().expect("MEMORY");
    assert!(known.iter().all(|note| memory.contains(note)), "{memory}");
    let calls = live.calls();
    assert_eq!(names(&calls), ["channels/300/messages"]);
    assert_eq!(calls[0].1["content"], reply);
    live.db.drop().await;
}

#[tokio::test]
async fn each_fact_stays_with_the_person_who_said_it() {
    let live = open().await;
    let bees = "I keep bees in Busan and share the honey.";
    let radios = "I restore old radios.";
    for (id, sender, text) in [("711", SPEAKER, bees), ("712", OTHER, radios)] {
        let m = said(id, sender, text);
        assert_eq!(live.process(&live.state, &m).await, Ok(()));
    }
    let turns = kept(&live).await;
    assert_eq!(turns.len(), 2);
    let (one, two) = (turns[0].source, turns[1].source);
    let facts = json!({ "facts": [
        fact(one, "I keep bees in Busan", "Keeps bees in Busan."),
        // Speaks of someone else, whose ID only begins alike.
        fact(one, "share the honey", "Discord user 710 gets some of the honey."),
        fact(two, "I restore old radios", "Discord user 710 restores old radios."),
        // Not the words of this one.
        fact(one, "I restore old radios", "Restores old radios."),
    ] });
    answer(&live, &facts.to_string());
    assert_eq!(pass(&live).await, Ok(1));
    let sent = reviewed(&live);
    let said_by: Vec<_> = sent
        .iter()
        .map(|turn| (turn["speaker"].as_str(), turn["user"].as_str()))
        .collect();
    assert_eq!(
        said_by,
        [
            (Some("Discord user 71"), Some(bees)),
            (Some("Discord user 710"), Some(radios)),
        ]
    );
    let expected = [
        format!("- Discord user 71: Keeps bees in Busan. (#{one})"),
        format!("- Discord user 71: Discord user 710 gets some of the honey. (#{one})"),
        format!("- Discord user 710 restores old radios. (#{two})"),
    ];
    let notes = notes(&live).await;
    assert!(expected.iter().all(|n| notes.contains(n)), "{notes:?}");
    assert!(notes.iter().all(|n| !n.contains("Restores old radios.")));

    // Whoever asks next is told apart from both notes by the same ID.
    answer(&live, ANSWER);
    let m = within(GUILD_THREAD, said("713", OTHER, "what do I do?"));
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    let asked = live.asked();
    let data = asked.last().expect("a prompt");
    assert_eq!(data["message"]["from"], OTHER);
    assert_eq!(data["message"]["name"], "Mina");
    let memory = data["memory"].as_str().expect("MEMORY");
    assert!(expected.iter().all(|n| memory.contains(n)), "{memory}");
    live.db.drop().await;
}

#[tokio::test]
async fn nothing_is_learned_where_the_rules_keep_memory_out() {
    let mut live = open().await;
    live.c.config.rules.retention = 600;
    live.c.config.rules.read_bots = true;
    live.c.config.rules.read_webhooks = true;
    live.c.config.rules.answer_bots = true;
    let shared = live.c.config.rules.clone();

    let mut off = shared.clone();
    off.memory = false;
    let mut selected = shared.clone();
    selected.memory_scope = "selected".to_owned();
    selected.memory_users = vec![OTHER.to_owned()];
    let mut direct_only = shared.clone();
    direct_only.memory_in_rooms = false;
    for (id, rules) in [
        ("721", off.clone()),
        ("722", selected.clone()),
        ("723", direct_only),
    ] {
        live.c.config.rules = rules;
        let m = said(id, SPEAKER, "I repair clocks.");
        assert_eq!(live.process(&live.state, &m).await, Ok(()));
    }
    // A room's own rules opt out for that room.
    live.c.config.rules = shared;
    live.c.config.overrides.insert(GUILD_ROOM.to_owned(), off);
    let m = said("724", SPEAKER, "I repair clocks.");
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    live.c.config.overrides.clear();
    let turns = kept(&live).await;
    assert_eq!(turns.len(), 4);
    assert!(turns.iter().all(|turn| !turn.memory));

    // Answered, but no person; then said to nobody; then never answered.
    live.calls();
    let bot = Incoming {
        bot: true,
        ..said("725", "72", "I repair clocks.")
    };
    let hook = Incoming {
        webhook: true,
        ..said("726", "73", "I repair clocks.")
    };
    for m in [bot, hook] {
        assert_eq!(live.process(&live.state, &m).await, Ok(()));
    }
    assert_eq!(names(&live.calls()), ["channels/100/messages"; 2]);
    let aside = Incoming {
        mentioned: false,
        ..said("727", SPEAKER, "I repair clocks.")
    };
    assert_eq!(live.process(&live.state, &aside).await, Ok(()));
    let fail = live.dir.path().join("fail");
    fs::write(&fail, "").expect("make the AI fail");
    let m = said("728", SPEAKER, "I repair clocks.");
    assert!(live.process(&live.state, &m).await.is_err());
    fs::remove_file(&fail).expect("let it answer again");
    assert_eq!(kept(&live).await.len(), 4);

    let before = live.asked().len();
    assert_eq!(pass(&live).await, Ok(0));
    assert_eq!(live.asked().len(), before);

    // What may be learned later takes none of it along.
    live.c.config.rules = selected;
    let m = said("729", OTHER, "I tune pianos.");
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    answer(&live, idle::NO_CHANGE);
    assert_eq!(pass(&live).await, Ok(1));
    let sent = reviewed(&live);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["speaker"], "Discord user 710");
    assert_eq!(sent[0]["user"], "I tune pianos.");
    live.db.drop().await;
}

#[tokio::test]
async fn the_memory_switch_of_the_bot_covers_discord_too() {
    let live = open().await;
    learn(&live, false).await;
    let m = said("731", SPEAKER, "I sail on Sundays.");
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    assert_eq!(pass(&live).await, Ok(0));
    // What was said meanwhile is not caught up on.
    learn(&live, true).await;
    assert_eq!(pass(&live).await, Ok(0));
    assert_eq!(live.asked().len(), 1);

    let m = said("732", SPEAKER, "I teach chemistry.");
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    answer(&live, idle::NO_CHANGE);
    assert_eq!(pass(&live).await, Ok(1));
    let sent = reviewed(&live);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["user"], "I teach chemistry.");
    live.db.drop().await;
}

#[tokio::test]
async fn slack_is_not_learned_from() {
    let mut live = Live::start(ANSWER).await;
    live.c.config.rules.memory = true;
    live.c.config.rules.memory_scope = "all".to_owned();
    live.c.config.rules.memory_in_rooms = true;
    let m = asked("I repair clocks.");
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    assert!(kept(&live).await.is_empty());
    assert_eq!(pass(&live).await, Ok(0));
    assert_eq!(live.asked().len(), 1);
    live.db.drop().await;
}
