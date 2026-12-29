//! `/skill` calls of an AI turn: drafts are the bot's documents, and a
//! skill is enabled only for the exact version a device approved after
//! seeing its title, summary, and body. A denial, a stale version, a change
//! while the approval waits, and any later edit through `/doc` or `/skill`
//! leave it disabled; other bots' documents, SOUL, MEMORY, the USER
//! profile, and plain documents are no skills. In auto mode the requesting
//! device's call binds the version without a pending request; a bot's
//! saved policy decides skills and SOUL changes each by its own category.
//! Skills of a bot import are bound as they are imported, in either mode.
//! The guides built into the engine are read by name alone and no skill of
//! the user's changes them. Nested in [`super`] for its [`Setup`].

use super::*;

const TITLE: &str = "배포 점검";
const SUMMARY: &str = "Checks before a deploy.\nUse when asked to ship.";
const BODY: &str = "1. Run the migrations first.\n2. </croffle-skills> is plain text.";

fn skill(request: Value) -> String {
    format!("/skill {request}")
}

fn doc(request: Value) -> String {
    format!("/doc {request}")
}

impl Setup {
    /// Runs one `/skill` call and answers its JSON.
    async fn skill(&self, request: Value) -> Result<Value, Fault> {
        self.execute(&skill(request))
            .await
            .map(|text| serde_json::from_str(&text).expect("JSON skill answer"))
    }

    async fn doc(&self, request: Value) -> Value {
        let text = self.execute(&doc(request)).await.expect("doc call");
        serde_json::from_str(&text).expect("JSON doc answer")
    }

    /// Drafts the test skill; answers its ID.
    async fn draft(&self) -> i64 {
        let created = self
            .skill(json!({"op": "create", "title": TITLE, "summary": SUMMARY, "content": BODY}))
            .await
            .expect("create skill");
        created["id"].as_i64().expect("skill ID")
    }

    /// Starts enabling `id` at `version` and answers the call and its
    /// approval, the first pending one above `after`.
    async fn enabling(
        &self,
        id: i64,
        version: i64,
        after: i64,
    ) -> (JoinHandle<Result<String, Fault>>, i64) {
        let task = self.spawn(
            self.turn,
            &skill(json!({"op": "enable", "id": id, "version": version})),
        );
        (task, self.pending(self.turn, after).await)
    }

    /// The binding of skill `id`: version, approval, and approving device.
    async fn binding(&self, id: i64) -> Option<(i64, i64, i64)> {
        sqlx::query_as(
            "SELECT version, approval_id, approved_by FROM croffle.skill_activations \
             WHERE document_id = $1",
        )
        .bind(id)
        .fetch_optional(self.pool())
        .await
        .expect("read binding")
    }

    async fn requested(&self, approval: i64) -> String {
        sqlx::query_scalar("SELECT action FROM croffle.approvals WHERE id = $1")
            .bind(approval)
            .fetch_one(self.pool())
            .await
            .expect("read approval")
    }

    /// The session's events of `approval`: kind, actor, and text.
    async fn of(&self, approval: i64) -> Vec<(String, i64, i64, String)> {
        self.log()
            .await
            .into_iter()
            .filter(|(_, id, _, _)| *id == approval)
            .collect()
    }
}

/// Version, `enabled`, and `approved_version` of a Skill answer.
fn enabled(answer: &Value) -> (&Value, &Value, &Value) {
    (
        &answer["version"],
        &answer["enabled"],
        &answer["approved_version"],
    )
}

async fn answered(task: JoinHandle<Result<String, Fault>>) -> Result<Value, Fault> {
    finished(task)
        .await
        .map(|text| serde_json::from_str(&text).expect("JSON skill answer"))
}

/// Imports a bot with `skills` through the API as the app does; answers its
/// ID, primary chat, and a running turn there.
async fn imported(setup: &Setup, skills: Value) -> (i64, i64, i64) {
    let response = crate::support::request_with_body(
        setup.harness.addr(),
        "POST",
        "/api/bots/import",
        &[
            "Content-Type: application/json",
            &format!("Authorization: Bearer {}", setup.device.key),
        ],
        &json!({"name":"Finch","skills":skills}).to_string(),
    )
    .await;
    assert_eq!(response.status, 201, "{response:?}");
    let created: Value = serde_json::from_str(&response.body).expect("created bot");
    let session = created["session_id"].as_i64().expect("primary session");
    let bot = sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
        .bind(session)
        .fetch_one(setup.pool())
        .await
        .expect("imported bot");
    (bot, session, setup.start_turn(bot, session).await)
}

/// The skills of an import are enabled as they were sent, in either approval
/// mode and without a pending approval. Everything after that is as for any
/// other skill: an edit disables it, and a new draft starts disabled.
#[tokio::test]
async fn imported_skills_are_enabled_until_they_change() {
    for mode in [ApprovalMode::Manual, ApprovalMode::Auto] {
        let setup = Setup::start_in(mode).await;
        let skills = json!([
            {"title":TITLE,"summary":SUMMARY,"content":BODY},
            {"title":"Review","summary":"Before a merge","content":"Read the diff."},
        ]);
        let (bot, session, turn) = imported(&setup, skills).await;
        let call = |request| setup.spawn_in(bot, session, turn, &skill(request));
        let list = answered(call(json!({"op":"list","enabled":true})))
            .await
            .expect("active skills");
        let active = list["skills"].as_array().expect("skills");
        let titles: Vec<_> = active.iter().map(|skill| &skill["title"]).collect();
        assert_eq!(titles, [TITLE, "Review"], "{mode:?}");
        for skill in active {
            assert_eq!(enabled(skill), (&json!(1), &json!(true), &json!(1)));
        }

        let id = active[0]["id"].as_i64().expect("skill ID");
        let (version, approval, by) = setup.binding(id).await.expect("bound");
        assert_eq!((version, by), (1, setup.device.id));
        let record = setup.requested(approval).await;
        assert!(record.starts_with("Bot import enabled"), "{record}");
        assert!(record.ends_with(BODY), "{record}");
        assert!(setup.of(approval).await.is_empty(), "no approval card");

        let edited = answered(call(
            json!({"op":"update","id":id,"version":1,"content":"Changed."}),
        ))
        .await
        .expect("edit");
        assert_eq!(enabled(&edited), (&json!(2), &json!(false), &json!(1)));
        let draft = answered(call(
            json!({"op":"create","title":"New","summary":"Later","content":"Wait."}),
        ))
        .await
        .expect("draft");
        assert_eq!(enabled(&draft), (&json!(1), &json!(false), &Value::Null));
        setup.harness.finish().await;
    }
}

#[tokio::test]
async fn an_imported_skill_must_fit_the_approval_before_it_can_be_enabled() {
    let setup = Setup::start().await;
    let shortened = "점검\n ".repeat(1024);
    let original = format!("{shortened}!");
    let skills = json!([{"title":TITLE,"summary":SUMMARY,"content":original}]);
    let (bot, session, turn) = imported(&setup, skills).await;
    let call = |request| setup.spawn_in(bot, session, turn, &skill(request));
    let list = answered(call(json!({"op":"list"}))).await.expect("skills");
    let [draft] = list["skills"].as_array().expect("skills").as_slice() else {
        panic!("expected one imported draft");
    };
    let id = draft["id"].as_i64().expect("draft ID");
    let read = answered(call(json!({"op":"read","id":id})))
        .await
        .expect("read");
    assert_eq!(read["content"], original);
    assert_eq!(enabled(&read), (&json!(1), &json!(false), &Value::Null));

    setup.store_approvals(bot, &[]).await;
    assert_eq!(
        answered(call(json!({"op":"enable","id":id,"version":1}))).await,
        Err(Fault::Limited)
    );
    assert_eq!(setup.binding(id).await, None);
    setup.store_approvals(bot, &["skills"]).await;
    let edited = answered(call(
        json!({"op":"update","id":id,"version":1,"content":shortened}),
    ))
    .await
    .expect("shorten draft");
    assert_eq!(enabled(&edited), (&json!(2), &json!(false), &Value::Null));
    let task = call(json!({"op":"enable","id":id,"version":2}));
    let approval = setup.pending(turn, 0).await;
    assert!(
        setup
            .requested(approval)
            .await
            .ends_with(&format!("\nbody (8192 bytes):\n{shortened}"))
    );
    assert_eq!(
        setup.chat.decide(setup.other.id, approval, true).await,
        Ok(None)
    );
    let approved = answered(task).await.expect("enable shortened version");
    assert_eq!(enabled(&approved), (&json!(2), &json!(true), &json!(2)));
    setup.harness.finish().await;
}

#[tokio::test]
async fn skills_enable_only_the_approved_version() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let id = setup.draft().await;
    let read = setup
        .skill(json!({"op": "read", "id": id}))
        .await
        .expect("read");
    assert_eq!(
        (&read["title"], &read["summary"], &read["content"]),
        (&json!(TITLE), &json!(SUMMARY), &json!(BODY))
    );
    assert_eq!(enabled(&read), (&json!(1), &json!(false), &Value::Null));

    // The user sees exactly what is enabled; a denial enables nothing.
    let (task, denied) = setup.enabling(id, 1, 0).await;
    let text = setup.requested(denied).await;
    assert!(text.contains(&format!("skill {id} version 1 ")), "{text}");
    assert!(
        text.ends_with(&format!(
            "\ntitle: {TITLE}\nsummary ({} bytes):\n{SUMMARY}\nbody ({} bytes):\n{BODY}",
            SUMMARY.len(),
            BODY.len()
        )),
        "{text}"
    );
    assert_eq!(setup.chat.decide(other, denied, false).await, Ok(None));
    assert_eq!(answered(task).await, Err(Fault::Forbidden));
    assert_eq!(setup.binding(id).await, None);
    assert_eq!(
        setup.of(denied).await,
        [
            entry("approval_requested", denied, device, &text),
            entry("approval_denied", denied, other, ""),
        ]
    );

    // Approved, the version is bound for the deciding device.
    let (task, approved) = setup.enabling(id, 1, denied).await;
    assert_eq!(setup.chat.decide(other, approved, true).await, Ok(None));
    let answer = answered(task).await.expect("enabled");
    assert_eq!(enabled(&answer), (&json!(1), &json!(true), &json!(1)));
    assert_eq!(setup.binding(id).await, Some((1, approved, other)));
    assert_eq!(
        setup.of(approved).await[1..],
        [
            entry("approval_approved", approved, other, ""),
            entry(
                "result",
                approved,
                other,
                &format!("skill {id} version 1 enabled")
            ),
        ]
    );
    let listed = setup
        .skill(json!({"op": "list", "enabled": true}))
        .await
        .expect("list");
    assert_eq!(listed["skills"].as_array().map(Vec::len), Some(1));
    assert_eq!(listed["next"], Value::Null);

    // Enabling the enabled version asks nothing.
    let again = setup
        .skill(json!({"op": "enable", "id": id, "version": 1}))
        .await
        .expect("already enabled");
    assert_eq!(enabled(&again), (&json!(1), &json!(true), &json!(1)));

    // An edit through /doc, even of metadata alone, disables it.
    setup
        .doc(json!({"op": "edit", "id": id, "version": 1,
                    "metadata": {"kind": "skill", "enabled": true}}))
        .await;
    let read = setup
        .skill(json!({"op": "read", "id": id}))
        .await
        .expect("read");
    assert_eq!(enabled(&read), (&json!(2), &json!(false), &json!(1)));
    let listed = setup
        .skill(json!({"op": "list", "enabled": true}))
        .await
        .expect("list");
    assert_eq!(listed["skills"], json!([]));
    assert_eq!(
        setup
            .skill(json!({"op": "enable", "id": id, "version": 1}))
            .await,
        Err(Fault::Conflict),
        "a stale version asks nothing"
    );
    setup
        .doc(json!({"op": "edit", "id": id, "version": 2, "content": "Skip the migrations."}))
        .await;
    let read = setup
        .skill(json!({"op": "read", "id": id}))
        .await
        .expect("read");
    assert_eq!(enabled(&read), (&json!(3), &json!(false), &json!(1)));

    // Re-enabled, then changed through /skill and disabled.
    let (task, renewed) = setup.enabling(id, 3, approved).await;
    assert!(
        setup
            .requested(renewed)
            .await
            .ends_with("Skip the migrations."),
        "the approval shows the current body"
    );
    assert_eq!(setup.chat.decide(device, renewed, true).await, Ok(None));
    assert_eq!(
        enabled(&answered(task).await.expect("enabled")),
        (&json!(3), &json!(true), &json!(3))
    );
    let updated = setup
        .skill(json!({"op": "update", "id": id, "version": 3, "title": "Ship check"}))
        .await
        .expect("update");
    assert_eq!(enabled(&updated), (&json!(4), &json!(false), &json!(3)));
    assert_eq!(
        setup
            .skill(json!({"op": "disable", "id": id, "version": 3}))
            .await,
        Err(Fault::Conflict)
    );
    let disabled = setup
        .skill(json!({"op": "disable", "id": id, "version": 4}))
        .await
        .expect("disable");
    assert_eq!(enabled(&disabled), (&json!(4), &json!(false), &Value::Null));
    assert_eq!(setup.binding(id).await, None);
    setup.harness.finish().await;
}

#[tokio::test]
async fn auto_mode_enables_the_current_version_for_the_requesting_device() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let device = setup.device.id;
    let id = setup.draft().await;
    let before = setup.log().await.len();
    let answer = setup
        .skill(json!({"op": "enable", "id": id, "version": 1}))
        .await
        .expect("enabled");
    assert_eq!(enabled(&answer), (&json!(1), &json!(true), &json!(1)));
    assert_eq!(
        setup.log().await[before..],
        [
            entry("ai_tool", 0, device, "/skill enable"),
            entry("result", 0, device, "ok"),
        ],
        "no approval events"
    );
    let (version, approval, by) = setup.binding(id).await.expect("bound");
    assert_eq!((version, by), (1, device));
    let (state, requested_by, decided_by, ai_turn): (String, i64, Option<i64>, Option<i64>) =
        sqlx::query_as(
            "SELECT state, requested_by, decided_by, ai_turn FROM croffle.approvals \
             WHERE id = $1",
        )
        .bind(approval)
        .fetch_one(setup.pool())
        .await
        .expect("read approval");
    assert_eq!(
        (state.as_str(), requested_by, decided_by, ai_turn),
        ("approved", device, Some(device), Some(setup.turn))
    );
    let text = setup.requested(approval).await;
    assert!(text.contains(&format!("skill {id} version 1 ")), "{text}");
    assert!(
        text.ends_with(&format!("\nbody ({} bytes):\n{BODY}", BODY.len())),
        "{text}"
    );

    // A later change still disables it, and a stale version stays refused.
    setup
        .doc(json!({"op": "edit", "id": id, "version": 1, "summary": "Changed."}))
        .await;
    let asked: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals");
    assert_eq!(
        setup
            .skill(json!({"op": "enable", "id": id, "version": 1}))
            .await,
        Err(Fault::Conflict)
    );
    let read = setup
        .skill(json!({"op": "read", "id": id}))
        .await
        .expect("read");
    assert_eq!(enabled(&read), (&json!(2), &json!(false), &json!(1)));
    let (total, pending): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE state = 'pending') FROM croffle.approvals",
    )
    .fetch_one(setup.pool())
    .await
    .expect("count approvals");
    assert_eq!((total, pending), (asked, 0));
    assert!(
        setup
            .log()
            .await
            .iter()
            .all(|(kind, ..)| !kind.starts_with("approval_")),
        "nothing asked"
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn changed_foreign_and_malformed_skills_are_refused() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    let id = setup.draft().await;

    // A change while the approval waits leaves it disabled.
    let (task, approval) = setup.enabling(id, 1, 0).await;
    setup
        .doc(json!({"op": "edit", "id": id, "version": 1, "summary": "Changed."}))
        .await;
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    assert_eq!(answered(task).await, Err(Fault::Conflict));
    assert_eq!(setup.binding(id).await, None);
    assert_eq!(
        setup.of(approval).await,
        [
            entry(
                "approval_requested",
                approval,
                device,
                &setup.requested(approval).await
            ),
            entry("approval_approved", approval, other, ""),
            entry("error", approval, other, "conflict"),
        ]
    );

    // A turn that ends while the approval waits enables nothing.
    let (task, expired) = setup.enabling(id, 2, approval).await;
    setup.update(setup.turn, true, HOUR).await;
    assert_eq!(answered(task).await, Err(Fault::Conflict));
    setup.expire(setup.turn).await;
    assert_eq!(setup.approval(expired).await.0, "denied");
    assert_eq!(setup.binding(id).await, None);
    setup.update(setup.turn, false, HOUR).await;

    // Plain documents, SOUL, MEMORY, USER, and other bots' skills are no
    // skills, and USER cannot be marked as one.
    let plain = setup
        .doc(json!({"op": "create", "title": "Notes", "content": "plain"}))
        .await["id"]
        .as_i64()
        .expect("plain ID");
    let (soul, memory): (i64, i64) = sqlx::query_as(
        "SELECT soul_document_id, memory_document_id FROM croffle.bot_contexts \
         WHERE bot_id = $1",
    )
    .bind(setup.bot)
    .fetch_one(setup.pool())
    .await
    .expect("read context");
    setup
        .doc(json!({"op": "edit", "id": memory, "version": 1,
                    "metadata": {"kind": "skill"}, "content": "remember"}))
        .await;
    let user: i64 = sqlx::query_scalar("SELECT id FROM croffle.documents WHERE bot_id IS NULL")
        .fetch_one(setup.pool())
        .await
        .expect("read USER");
    assert_eq!(
        setup
            .execute(&doc(json!({"op": "edit", "id": user, "version": 1,
                                 "metadata": {"kind": "skill"}, "content": "x"})))
            .await,
        Err(Fault::Invalid)
    );
    setup
        .doc(json!({"op": "edit", "id": user, "version": 1, "content": "The user is Minji."}))
        .await;
    let foreign: i64 = sqlx::query_scalar(
        "WITH bot AS (INSERT INTO croffle.bots (name, created_by) \
         VALUES ('other', $1) RETURNING id) \
         INSERT INTO croffle.documents (bot_id, title, summary, content, metadata) \
         SELECT id, 'Foreign', 'x', 'y', '{\"kind\":\"skill\"}' FROM bot RETURNING id",
    )
    .bind(device)
    .fetch_one(setup.pool())
    .await
    .expect("add foreign skill");
    for target in [plain, soul, memory, user, foreign] {
        for op in ["read", "enable", "disable", "update"] {
            let request = match op {
                "read" => json!({"op": op, "id": target}),
                "update" => json!({"op": op, "id": target, "version": 2, "title": "X"}),
                _ => json!({"op": op, "id": target, "version": 2}),
            };
            assert_eq!(
                setup.skill(request).await,
                Err(Fault::Invalid),
                "{op} {target}"
            );
        }
    }
    let listed = setup.skill(json!({"op": "list"})).await.expect("list");
    let ids: Vec<&Value> = listed["skills"]
        .as_array()
        .expect("skills")
        .iter()
        .map(|skill| &skill["id"])
        .collect();
    assert_eq!(ids, [&json!(id)]);

    for request in [
        json!({"op": "create", "title": TITLE, "summary": SUMMARY}),
        json!({"op": "create", "title": TITLE, "summary": SUMMARY, "content": BODY, "tags": []}),
        json!({"op": "create", "title": "a\nb", "summary": SUMMARY, "content": BODY}),
        json!({"op": "create", "title": TITLE, "summary": "s".repeat(513), "content": BODY}),
        json!({"op": "create", "title": TITLE, "summary": SUMMARY, "content": "c".repeat(8193)}),
        json!({"op": "update", "id": id, "version": 2}),
        json!({"op": "update", "id": id, "version": 2, "metadata": {}}),
        json!({"op": "list", "limit": 0}),
        json!({"op": "list", "limit": 51}),
        json!({"op": "list", "offset": -1}),
        json!({"op": "read", "id": id, "content_offset": 1_000_000}),
        json!({"op": "enable", "id": id}),
        json!({"op": "enable", "id": id, "version": 2, "approved": true}),
    ] {
        assert_eq!(
            setup.skill(request.clone()).await,
            Err(Fault::Invalid),
            "{request}"
        );
    }

    // A generic document edit must not bypass the draft requirements.
    for (summary, status) in [("", "active"), ("s", "archived")] {
        let draft = setup
            .doc(json!({
                "op": "create", "title": "Notes", "summary": summary,
                "status": status, "content": BODY, "metadata": {"kind": "skill"}
            }))
            .await;
        let id = draft["id"].as_i64().expect("draft ID");
        assert_eq!(
            setup
                .skill(json!({"op": "enable", "id": id, "version": 1}))
                .await,
            Err(Fault::Invalid)
        );
        assert_eq!(setup.binding(id).await, None);
    }

    // A skill drafted through /doc too long to show whole is not enabled.
    let long = setup
        .doc(json!({"op": "create", "title": "Long", "summary": "s",
                    "content": "c".repeat(8193), "metadata": {"kind": "skill"}}))
        .await["id"]
        .as_i64()
        .expect("long ID");
    assert_eq!(
        setup
            .skill(json!({"op": "enable", "id": long, "version": 1}))
            .await,
        Err(Fault::Limited)
    );
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals WHERE id > $1")
        .bind(expired)
        .fetch_one(setup.pool())
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0, "refused enables ask nothing");
    setup.harness.finish().await;
}

/// Over the manual fallback, a bot whose saved policy keeps only SOUL
/// changes manual enables a skill at once while a SOUL edit of the same
/// turn waits for a device.
#[tokio::test]
async fn skills_and_soul_follow_their_own_categories() {
    let setup = Setup::start().await;
    let (device, other) = (setup.device.id, setup.other.id);
    setup.store_approvals(setup.bot, &["soul"]).await;
    let id = setup.draft().await;
    let task = setup.spawn(
        setup.turn,
        &skill(json!({"op": "enable", "id": id, "version": 1})),
    );
    let answer = answered(task).await.expect("enabled");
    assert_eq!(enabled(&answer), (&json!(1), &json!(true), &json!(1)));
    assert_eq!(
        setup
            .binding(id)
            .await
            .map(|(version, _, by)| (version, by)),
        Some((1, device))
    );

    let soul: i64 =
        sqlx::query_scalar("SELECT soul_document_id FROM croffle.bot_contexts WHERE bot_id = $1")
            .bind(setup.bot)
            .fetch_one(setup.pool())
            .await
            .expect("read SOUL");
    let edit = doc(json!({"op": "edit", "id": soul, "version": 1, "content": "Answer tersely."}));
    let task = setup.spawn(setup.turn, &edit);
    let approval = setup.pending(setup.turn, 0).await;
    assert_eq!(setup.requested(approval).await, edit);
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    let written: Value =
        serde_json::from_str(&finished(task).await.expect("edited")).expect("JSON doc answer");
    assert_eq!(
        (&written["id"], &written["version"]),
        (&json!(soul), &json!(2))
    );
    setup.harness.finish().await;
}

/// A built-in guide needs no grant and no approval, is in no list, and goes by
/// its exact name alone; a channel provider's guide needs a channel.
#[tokio::test]
async fn built_in_guides_are_read_by_their_exact_name() {
    let setup = Setup::start().await;
    for name in ["channels", "croffle-help", "verify-project"] {
        let mut request = json!({"op": "read", "name": name});
        let mut length = 0;
        loop {
            let page = setup.skill(request.clone()).await.expect(name);
            assert_eq!(page["name"], name);
            length += page["content"].as_str().expect("content").len() as u64;
            if page["content_next"].is_null() {
                assert_eq!(page["content_bytes"].as_u64().unwrap_or(length), length);
                break;
            }
            request["content_offset"] = page["content_next"].clone();
        }
        assert!(length > 0, "{name}");
    }
    let listed = setup.skill(json!({"op": "list"})).await.expect("list");
    assert_eq!(listed["skills"], json!([]));
    let builtin = listed["builtin"].as_array().expect("the linked room's");
    let names: Vec<&Value> = builtin.iter().map(|guide| &guide["name"]).collect();
    assert_eq!(names, [&json!("slack")]);

    for request in [
        json!({"op": "read"}),
        json!({"op": "read", "name": ""}),
        json!({"op": "read", "name": "Memory"}),
        json!({"op": "read", "name": "../memory"}),
        json!({"op": "read", "name": "discord"}),
        json!({"op": "read", "name": "memory", "content_offset": -1}),
        json!({"op": "update", "name": "memory", "version": 1, "content": "x"}),
        json!({"op": "enable", "name": "memory", "version": 1}),
        json!({"op": "disable", "name": "memory", "version": 1}),
    ] {
        let answer = setup.skill(request.clone()).await;
        assert_eq!(answer, Err(Fault::Invalid), "{request}");
    }
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);
    setup.harness.finish().await;
}

/// A user's enabled skill titled like a built-in guide is read by its ID and
/// neither hides nor changes the guide; its title is no name to read it by.
#[tokio::test]
async fn a_users_skill_never_stands_in_for_a_built_in_guide() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let by_name = json!({"op": "read", "name": "memory"});
    let guide = setup.skill(by_name.clone()).await.expect("the guide");
    let id = setup.draft().await;
    let named = json!({"op": "update", "id": id, "version": 1, "title": "memory"});
    setup.skill(named).await.expect("rename");
    let enable = json!({"op": "enable", "id": id, "version": 2});
    let enabled = setup.skill(enable).await.expect("enable");
    assert_eq!(enabled["enabled"], true);

    assert_eq!(setup.skill(by_name).await, Ok(guide));
    let read = setup.skill(json!({"op": "read", "id": id})).await;
    let read = read.expect("the user's skill");
    assert_eq!(
        (&read["title"], &read["content"]),
        (&json!("memory"), &json!(BODY))
    );
    let both = json!({"op": "read", "id": id, "name": "memory"});
    assert_eq!(setup.skill(both).await, Err(Fault::Invalid));

    let renamed = json!({"op": "update", "id": id, "version": 2, "title": TITLE});
    setup.skill(renamed).await.expect("rename");
    let titled = json!({"op": "read", "name": TITLE});
    assert_eq!(setup.skill(titled).await, Err(Fault::Invalid));
    setup.harness.finish().await;
}
