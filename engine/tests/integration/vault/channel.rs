//! A person's message in a channel conversation: its turn has the private
//! user turn's use of the Vault and the protected browser, but no card.

use croffle_engine::nodes::browser::Target;

use super::super::browser_tools::Viewer;
use super::super::manage_tools::caused;
use super::flow::{save, uses};
use super::login::{LOGIN, filled_in, secret, show, show_text, username, waited};
use super::*;

const READ: &str = r#"/browser {"type":"read"}"#;
const RECEIVED: &str = "discord 100 in 7\nSign in";

/// The running turn of a hidden conversation, as the engine starts it.
pub(super) struct Answer<'a> {
    setup: &'a Setup,
    session: i64,
    turn: i64,
    focus: Focus,
}

impl<'a> Answer<'a> {
    pub(super) async fn start(setup: &'a Setup) -> Self {
        Self::after(setup, RECEIVED).await
    }

    /// A turn that names no cause, after the conversation's one `line`.
    async fn after(setup: &'a Setup, line: &str) -> Self {
        let session = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
             VALUES ($1, false, 'Channel', true) RETURNING id",
        )
        .bind(setup.bot)
        .fetch_one(setup.pool())
        .await
        .expect("add a conversation");
        let mut answer = Self {
            setup,
            session,
            turn: 0,
            focus: Focus::default(),
        };
        answer.append("channel", line).await;
        answer.again().await;
        answer
    }

    /// Runs the answer once more, after what the first run left.
    async fn again(&mut self) {
        self.turn = self.append("ai_started", "").await;
        self.focus = Focus::default();
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, \
             lease = nextval('croffle.session_leases'), \
             lease_expires = now() + interval '1 hour' WHERE id = $1",
        )
        .bind(self.session)
        .bind(self.turn)
        .execute(self.setup.pool())
        .await
        .expect("lease the conversation");
    }

    async fn append(&self, kind: &str, text: &str) -> i64 {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: self.setup.bot,
            session_id: self.session,
            text: text.to_owned(),
            ..v1::Event::default()
        };
        let stored = self.setup.events.append(self.setup.device.id, event).await;
        stored.expect("append event").cursor
    }

    pub(super) async fn run(&self, action: &str) -> Result<String, Fault> {
        let context = Context {
            session: self.session,
            turn: self.turn,
            ..self.setup.context()
        };
        let output = tools::execute(&context, &self.focus, action).await?;
        private_free(&output.text);
        Ok(output.text)
    }

    /// Shows the turn a page of [`SITE`] with one password field.
    async fn look(&self, service: &BrowserService) {
        let header = json!({"binding":BINDING, "origin":SITE,
            "targets":[{"form":0, "target":"password", "type":"password"}]});
        let page = format!("Croffle-private-form/1 {header}\nurl: {SITE}/");
        let (shown, ()) = tokio::join!(
            self.run(r#"/browser {"type":"snapshot"}"#),
            show_text(service, &page)
        );
        assert!(shown.expect("a page").contains("Secure form targets: "));
    }
}

/// Nothing was filled, and no device is asked anything.
async fn untouched(setup: &Setup) {
    assert!(uses(setup).await.is_empty());
    assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);
}

#[tokio::test]
async fn a_person_uses_the_protected_browser_until_the_vault_locks() {
    isolated(
        "channel::a_person_uses_the_protected_browser_until_the_vault_locks",
        async |setup| {
            let service = setup.browser.serve();
            let mut viewer = Viewer::open(setup, Target::Default).await;
            viewer.ask("take").await;
            viewer.ask("release").await;
            assert_eq!(
                device(setup, VAULT, None).await["protected_bots"],
                json!([setup.bot])
            );
            let read = async |answer: &Answer<'_>| {
                let (page, ()) = tokio::join!(answer.run(READ), async {
                    let call = service.next().await;
                    assert_eq!(call.action, json!({"type":"read"}));
                    call.answer("signed in", false, &[]).await;
                });
                assert_eq!(page, Ok("signed in".to_owned()));
            };
            let mut answer = Answer::start(setup).await;
            read(&answer).await;
            // Another message came meanwhile, and the answer starts over.
            answer.append("channel", "discord 101 out Bot\nHi").await;
            answer.append("assistant", "").await;
            answer.again().await;
            read(&answer).await;

            for cause in ["scheduled", "assignment", "check_back", "channel", "user"] {
                answer.turn = caused(setup, answer.session, &[setup.bot], cause).await[0];
                assert_eq!(answer.run(READ).await, Err(Fault::Forbidden), "{cause}");
            }
            let unasked = Answer::after(setup, "discord 100 out Bot\nHi").await;
            assert_eq!(unasked.run(READ).await, Err(Fault::Forbidden));
            answer.again().await;
            read(&answer).await;
            sqlx::query("UPDATE croffle.sessions SET connected_app = true WHERE id = $1")
                .bind(answer.session)
                .execute(setup.pool())
                .await
                .expect("connected app");
            assert_eq!(answer.run(READ).await, Err(Fault::Forbidden));

            let answer = Answer::start(setup).await;
            device(setup, VAULT, Some(&json!({"op":"lock"}))).await;
            assert_eq!(answer.run(READ).await, Err(Fault::Forbidden));
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn the_only_automatic_login_signs_in_without_a_card() {
    isolated(
        "channel::the_only_automatic_login_signs_in_without_a_card",
        async |setup| {
            let service = setup.browser.serve();
            save(setup, "Work", &[setup.bot], "auto", true).await;
            let answer = Answer::start(setup).await;
            let search = format!("/secrets {}", json!({"op":"search", "origin":SITE}));
            let found = answer.run(&search).await.expect("search");
            assert!(found.contains("Work"), "{found}");
            let inputs = json!([["@fill:1", "example"], ["@fill:2", SAVED]]);
            let args = filled_in(&inputs, setup, true);
            let (signed_in, ()) = tokio::join!(answer.run(LOGIN), async {
                show(&service, SITE, &[username(1), secret(2)]).await;
                service.submitted(&args, "submitted").await;
                waited(&service).await;
                show_text(&service, &format!("url: {SITE}")).await;
            });
            let signed_in = signed_in.expect("an answer");
            assert!(
                signed_in.starts_with(r#"{"status":"advanced""#),
                "{signed_in}"
            );
            assert_eq!(uses(setup).await, [(true, "submitted".to_owned())]);
            assert_eq!(device(setup, REQUESTS, None).await["requests"], json!([]));
            service.idle().await;
        },
    )
    .await;
}

#[tokio::test]
async fn whatever_needs_a_card_is_refused_with_nothing_pending() {
    isolated(
        "channel::whatever_needs_a_card_is_refused_with_nothing_pending",
        async |setup| {
            let service = setup.browser.serve();
            let answer = Answer::start(setup).await;
            let sign_in = async || {
                let fields = [username(1), secret(2)];
                let (refused, ()) = tokio::join!(answer.run(LOGIN), show(&service, SITE, &fields));
                assert_eq!(refused, Err(Fault::Forbidden));
                untouched(setup).await;
            };
            let prompt = format!("/secrets {}", password_request());
            let refused = async |action: &str| {
                assert_eq!(answer.run(action).await, Err(Fault::Forbidden), "{action}");
                untouched(setup).await;
            };

            sign_in().await;
            let ask = save(setup, "Asks", &[setup.bot], "ask", true).await;
            sign_in().await;
            answer.look(&service).await;
            refused(&format!("/secrets {}", item_request(&ask))).await;
            let delete = json!({"op":"delete_item", "id":ask});
            device(setup, VAULT, Some(&delete)).await;

            // With one login that may be used, only without a choice of it,
            // without an account the user would have to confirm, and on Auto.
            save(setup, "Work", &[setup.bot], "auto", true).await;
            refused(r#"/secrets {"op":"login","choose_login":true}"#).await;
            answer.look(&service).await;
            let mut choose = password_request();
            choose["choose_login"] = json!(true);
            refused(&format!("/secrets {choose}")).await;
            answer.look(&service).await;
            let mut proposed = password_request();
            proposed["account"] = json!("someone@example.com");
            refused(&format!("/secrets {proposed}")).await;
            answer.look(&service).await;
            setup.store_approvals(setup.bot, &["computer"]).await;
            refused(&prompt).await;
            refused(LOGIN).await;
            setup.store_approvals(setup.bot, &[]).await;

            save(setup, "Personal", &[setup.bot], "auto", true).await;
            sign_in().await;
            service.idle().await;
        },
    )
    .await;
}
