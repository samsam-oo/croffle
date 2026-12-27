use super::*;

const MEMORY: &str = "Private reason: attending the violet workshop.";
const RULES: &str = "Never name my workshops.";
const DRAFT: &str = "Unapproved suggestion: Thursday after the workshop.";
const PROPOSAL: &str = "Suggested rule: tell them about Thursdays.";
const PERMISSION: &str = "You may share the next free weekday with this group.";
const BRIEF: &str = "My private goal is a surprise party. Ask when to meet.";
const INSTRUCTION: &str = "Mention the day only, omit my travel plans.";
const PREVIEW: &str = "I can meet on Friday.";
const DECLINE: &str = "I can’t answer that.";
const RECORD: &str = "review-codex-alpha";

struct Engine {
    owner: Owner,
    state: AppState,
    fakes: Fakes,
    bot: i64,
}

impl Engine {
    async fn start(name: &str) -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrate(&pool).await.expect("migrate");
        secrets::initialize(&pool).await.expect("engine key");
        let fakes = Fakes::new();
        fakes.install();
        let ai = Ai::new(fakes.home()).with_bins(fakes.codex(), fakes.claude());
        let state = AppState::with_ai(pool.clone(), ai);
        let server = TestServer::serve(http::router(state.clone()), IngressPolicy::default()).await;
        let owner = Owner::new(Harness { db, pool, server }, name).await;
        let addr = owner.harness.addr();
        parsed(
            post(addr, "/api/bots", &owner.auth, &json!({"name":"Planner"})).await,
            201,
        );
        let bot = owner.get("/api/bots").await[0]["id"]
            .as_i64()
            .expect("room bot");
        let account = parsed(
            post(
                addr,
                "/api/ai/accounts",
                &owner.auth,
                &json!({"provider":"codex", "label":"Main"}),
            )
            .await,
            201,
        );
        let id = account["id"].as_i64().expect("account");
        let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
            .bind(id)
            .fetch_one(&owner.harness.pool)
            .await
            .expect("AI profile");
        fakes.sign_in("codex", &dir, TOKEN_A);
        parsed(
            post(
                addr,
                "/api/ai/settings",
                &owner.auth,
                &json!({
                    "bot_id":bot, "steps":[{"provider":"codex", "account_id":id, "model":""}]
                }),
            )
            .await,
            200,
        );
        Self {
            owner,
            state,
            fakes,
            bot,
        }
    }

    async fn remember(&self) {
        let id: i64 = sqlx::query_scalar(
            "SELECT memory_document_id FROM croffle.bot_contexts WHERE bot_id = $1",
        )
        .bind(self.bot)
        .fetch_one(&self.owner.harness.pool)
        .await
        .expect("bot memory");
        let edit = json!({"bot_id":self.bot, "op":"edit", "id":id, "version":1, "content":MEMORY});
        parsed(
            post(
                self.owner.harness.addr(),
                "/api/documents",
                &self.owner.auth,
                &edit,
            )
            .await,
            200,
        );
    }

    async fn tick(&self) {
        people::tick(&self.state).await.expect("worker pass");
    }

    fn prompt_contains(&self, text: &str) {
        let turns = self.fakes.record(RECORD);
        let turn = turns.lines().next_back().expect("one-shot CLI turn");
        assert!(turn.contains(text), "last one-shot request missing {text}");
    }
}

struct Room {
    host: Engine,
    guest: Engine,
    id: String,
}

fn messages(listing: &Value) -> &[Value] {
    listing["rooms"][0]["room"]["messages"]
        .as_array()
        .expect("shared timeline")
}

impl Room {
    async fn open() -> Self {
        let host = Engine::start("Alice").await;
        let guest = Engine::start("Bob").await;
        guest.remember().await;
        assert_ne!(host.owner.id, guest.owner.id);
        let room = host
            .owner
            .change(json!({
                "op":"create", "title":"Outing", "bot_id":host.bot, "allow_bots":false
            }))
            .await;
        let id = room["room"].as_str().expect("room ID").to_owned();
        let code = host.owner.invite(&room["room"]).await;
        let join = json!({"op":"join", "code":code, "bot_id":guest.bot, "allow_bots":true});
        assert_eq!(guest.owner.change(join).await, room);
        let foreign = format!("Authorization: {}", host.owner.auth);
        refused(support::request(guest.owner.harness.addr(), "GET", PEOPLE, &[&foreign]).await);
        guest.owner.deny(json!({"op":"start", "room":id})).await;
        let update = json!({"op":"rules", "room":id, "revision":0, "rules":RULES});
        guest.owner.deny(update.clone()).await;
        host.owner.change(json!({"op":"start", "room":id})).await;
        guest.tick().await;
        for owner in [&host.owner, &guest.owner] {
            assert_eq!(owner.get("/api/social").await["contacts"], json!([]));
            let accounts = owner.get("/api/accounts").await;
            assert_eq!(accounts["members"], json!([accounts["me"]]));
        }

        // Polling can skip an unchanged response, but a private rule edit
        // must invalidate the tag even though the public timeline is identical.
        let addr = guest.owner.harness.addr();
        let auth = format!("Authorization: {}", guest.owner.auth);
        let first = support::request(addr, "GET", PEOPLE, &[&auth]).await;
        assert_eq!(first.status, 200);
        let tag = format!(
            "If-None-Match: {}",
            first.header("etag").expect("room listing ETag")
        );
        let headers = [auth.as_str(), tag.as_str()];
        let unchanged = support::request(addr, "GET", PEOPLE, &headers).await;
        assert_eq!(unchanged.status, 304);
        assert!(unchanged.body.is_empty());
        guest.owner.change(update.clone()).await;
        guest.owner.deny(update).await;
        let alice = host.owner.get(PEOPLE).await;
        let bob = parsed(support::request(addr, "GET", PEOPLE, &headers).await, 200);
        assert_eq!(alice["rooms"][0]["room"], bob["rooms"][0]["room"]);
        assert_eq!(bob["rooms"][0]["room"]["status"], "active");
        assert_eq!(bob["rooms"][0]["me"], guest.owner.id);
        assert_eq!(alice["rooms"][0]["me"], host.owner.id);
        assert_eq!(alice["rooms"][0]["rules"], "");
        assert_eq!(bob["rooms"][0]["rules"], RULES);
        let (_, key) = code.split_once("&key=").expect("invite key");
        assert!(!alice.to_string().contains(key));
        assert!(!bob.to_string().contains(key));
        Self { host, guest, id }
    }

    async fn people_only(&self) {
        let bob = &self.guest.owner;
        bob.deny(
            json!({"op":"send", "room":self.id, "target":self.host.owner.id,
                        "text":"Not opted in", "via_bot":true}),
        )
        .await;
        bob.change(json!({"op":"send", "room":self.id, "target":null,
                          "text":"Hello Alice", "via_bot":false}))
            .await;
        self.host.tick().await;
        self.guest.tick().await;
        let timeline = self.host.owner.get(PEOPLE).await;
        let [message] = messages(&timeline) else {
            panic!("only the human post")
        };
        assert_eq!(message["author"], bob.id);
        assert_eq!(message["text"], "Hello Alice");
        for engine in [&self.host, &self.guest] {
            assert!(engine.fakes.tuning("codex").is_empty());
        }
    }

    /// The receiving engine may see the same timeline repeatedly. Check
    /// both the public delivery count and the number of private CLI calls.
    async fn ask(&self, question: &str, delegated: bool, answer: Value) -> Value {
        let alice = &self.host.owner;
        let before = messages(&alice.get(PEOPLE).await).len();
        let calls = self.guest.fakes.lines(RECORD).len();
        let host_calls = self.host.fakes.lines(RECORD).len();
        if delegated {
            self.host
                .fakes
                .review(&json!({"text":question}).to_string());
        }
        self.guest.fakes.review(&answer.to_string());
        alice
            .change(
                json!({"op":"send", "room":self.id, "target":self.guest.owner.id,
            "text":if delegated { BRIEF } else { question }, "via_bot":delegated}),
            )
            .await;
        self.guest.tick().await;
        self.guest.tick().await;
        self.host.tick().await;
        let listing = alice.get(PEOPLE).await;
        let [sent, response] = &messages(&listing)[before..] else {
            panic!("one question and one response")
        };
        assert_eq!(sent["author"], alice.id);
        assert_eq!(sent["via_bot"], delegated);
        assert_eq!(sent["text"], question);
        assert_eq!(response["reply_to"], sent["id"]);
        assert_eq!(response["author"], self.guest.owner.id);
        assert_eq!(response["via_bot"], true);
        self.guest.prompt_contains(question);
        self.guest.prompt_contains(MEMORY);
        self.guest.prompt_contains(RULES);
        assert_eq!(self.guest.fakes.lines(RECORD).len(), calls + 1);
        assert_eq!(
            self.host.fakes.lines(RECORD).len(),
            host_calls + usize::from(delegated)
        );
        if delegated {
            self.host.prompt_contains(BRIEF);
            assert!(!self.guest.fakes.record(RECORD).contains(BRIEF));
        }
        self.no_inbox().await;
        response.clone()
    }

    async fn no_inbox(&self) {
        for owner in [&self.host.owner, &self.guest.owner] {
            assert_eq!(owner.get(PEOPLE).await["pending"], json!([]));
            assert_eq!(owner.get(NOTICES).await["pending"], json!([]));
        }
    }

    async fn offer(&self, question: &str, delegated: bool, accept: bool) -> Option<String> {
        let response = self
            .ask(
                question,
                delegated,
                json!({
                    "kind":"offer", "draft":DRAFT, "rule":PROPOSAL, "language":"en"
                }),
            )
            .await;
        assert_eq!(response["kind"], "offer");
        assert_eq!(response["text"], "Shall I ask?");
        let alice = &self.host.owner;
        let bob = &self.guest.owner;
        let yes = json!({"op":"confirm", "room":self.id, "offer":response["id"]});
        bob.deny(yes.clone()).await;
        if accept {
            alice.change(yes.clone()).await;
        } else {
            alice
                .change(json!({"op":"cancel", "room":self.id, "offer":response["id"]}))
                .await;
        }
        alice.deny(yes).await;
        self.guest.tick().await;
        self.guest.tick().await;
        let listing = alice.get(PEOPLE).await;
        assert_eq!(listing["pending"], json!([]));
        let choice = messages(&listing).last().expect("requester choice");
        assert_eq!(choice["reply_to"], response["id"]);
        if !accept {
            assert_eq!(choice["kind"], "cancel");
            self.no_inbox().await;
            return None;
        }
        assert_eq!(choice["kind"], "confirm");
        let request = choice["id"].as_str().expect("confirm ID");
        assert_eq!(
            bob.get(PEOPLE).await["pending"],
            json!([{
                "room":self.id, "request":request, "question":question, "requester":alice.id,
                "via_bot":delegated, "draft":DRAFT, "rule":PROPOSAL
            }])
        );
        assert_eq!(
            bob.get(NOTICES).await,
            json!({"pending":[{"room":self.id, "bot_id":self.guest.bot}]})
        );
        Some(request.to_owned())
    }

    async fn resolve(&self, action: &str, question: &str, text: &str) {
        let alice = &self.host.owner;
        let bob = &self.guest.owner;
        let request = self
            .offer(question, action == "once", true)
            .await
            .expect("owner request");
        let before = alice.get(PEOPLE).await;
        if action == "once" {
            let preview =
                json!({"op":"preview", "room":self.id, "request":request, "text":INSTRUCTION});
            alice.deny(preview.clone()).await;
            self.guest
                .fakes
                .review(&json!({"text":PREVIEW}).to_string());
            assert_eq!(bob.change(preview).await, json!({"text":PREVIEW}));
            self.guest.prompt_contains(INSTRUCTION);
            self.guest.prompt_contains(question);
            assert_eq!(alice.get(PEOPLE).await, before);
        }
        let mut decision = json!({"op":"resolve", "room":self.id, "request":request,
            "action":action, "text":text, "rule":""});
        if action == "always" {
            bob.deny(decision.clone()).await;
            decision["rule"] = json!(PERMISSION);
        }
        alice.deny(decision.clone()).await;
        bob.change(decision.clone()).await;
        bob.deny(decision).await;
        self.guest.tick().await;
        self.guest.tick().await;
        let after = alice.get(PEOPLE).await;
        let [sent] = &messages(&after)[messages(&before).len()..] else {
            panic!("one decision")
        };
        assert_eq!(sent["kind"], "decision");
        assert_eq!(sent["reply_to"], request);
        assert_eq!(sent["author"], bob.id);
        assert_eq!(sent["via_bot"], action != "direct");
        assert_eq!(
            sent["text"],
            if action == "decline" { DECLINE } else { text }
        );
        self.no_inbox().await;
        let guest = bob.get(PEOPLE).await;
        let local = &guest["rooms"][0];
        if action == "always" {
            assert_eq!(local["revision"], 2);
            let rules = local["rules"].as_str().expect("saved rules");
            assert!(rules.contains(RULES) && rules.contains(PERMISSION));
            assert!(!rules.contains(PROPOSAL));
        } else {
            assert_eq!(local["revision"], 1);
            assert_eq!(local["rules"], RULES);
        }
    }

    async fn leave(self) {
        let request = self
            .offer("How about next month?", false, true)
            .await
            .expect("pending before closing");
        let alice = self.host.owner;
        let bob = self.guest.owner;
        bob.change(json!({"op":"close", "room":self.id})).await;
        bob.deny(
            json!({"op":"resolve", "room":self.id, "request":request, "action":"direct",
                       "text":"Too late", "rule":""}),
        )
        .await;
        let closed = alice.get(PEOPLE).await;
        assert_eq!(closed["rooms"][0]["room"]["status"], "closed");
        assert_eq!(bob.get(PEOPLE).await["pending"], json!([]));
        assert_eq!(messages(&closed).last().expect("last")["kind"], "confirm");
        // Even the same people and same bots in a new room have no grant.
        let new = alice
            .change(json!({
                "op":"create", "title":"New plans", "bot_id":self.host.bot, "allow_bots":false
            }))
            .await;
        let code = alice.invite(&new["room"]).await;
        bob.change(json!({"op":"join", "code":code, "bot_id":self.guest.bot, "allow_bots":true}))
            .await;
        let listing = bob.get(PEOPLE).await;
        let local = listing["rooms"]
            .as_array()
            .expect("rooms")
            .iter()
            .find(|r| r["room"]["id"] == new["room"])
            .expect("new room");
        assert_eq!(local["rules"], "");
        assert_eq!(local["revision"], 0);
        fakes::assert_no_secret(
            &alice.harness.pool,
            &[closed.to_string()],
            &[
                MEMORY,
                RULES,
                DRAFT,
                PROPOSAL,
                PERMISSION,
                BRIEF,
                INSTRUCTION,
                PREVIEW,
                TOKEN_A,
            ],
        )
        .await;
        fakes::assert_no_secret(&bob.harness.pool, &[], &[BRIEF, TOKEN_A]).await;
        bob.harness.finish().await;
        alice.harness.finish().await;
    }
}

pub(super) async fn run() {
    let room = Room::open().await;
    room.people_only().await;
    let bad = room
        .ask(
            "Which workshop?",
            false,
            json!({"kind":"unknown", "text":MEMORY}),
        )
        .await;
    assert_eq!(bad["kind"], "reply");
    assert_eq!(bad["text"], DECLINE);
    room.offer("Are weekends possible?", false, false).await;
    room.resolve("once", "When could we meet?", "Friday afternoon works.")
        .await;
    room.resolve("direct", "What time?", "I will join at three.")
        .await;
    room.resolve("decline", "Who else is invited?", "").await;
    room.resolve("always", "What day is free?", "Tuesday.")
        .await;
    let reply = room
        .ask(
            "And next week?",
            false,
            json!({"kind":"reply", "text":"Monday."}),
        )
        .await;
    room.guest.prompt_contains(PERMISSION);
    assert_eq!(reply["kind"], "reply");
    assert_eq!(reply["text"], "Monday.");
    room.leave().await;
}
