use std::collections::BTreeMap;

use super::*;

const CALLER: Caller = Caller {
    device: 1,
    session: 2,
    turn: 3,
    bot: 4,
    epoch: 0,
};
const ORIGIN: &str = "https://example.com";

fn input(kind: &str) -> Input {
    Input {
        id: "login".into(),
        label: "Sign in".into(),
        kind: kind.into(),
        target: "login".into(),
    }
}

fn form(kind: &str, allow_save: bool) -> Form {
    Form::new(
        CALLER,
        ORIGIN.into(),
        "Sign in".into(),
        vec![input(kind)],
        allow_save,
        None,
        None,
    )
    .expect("form")
}

fn proposing(account: &str, allow_save: bool, item_id: Option<String>) -> Result<Form, Fault> {
    Form::new(
        CALLER,
        ORIGIN.into(),
        "Sign in".into(),
        vec![input("password")],
        allow_save,
        Some(account.into()),
        item_id,
    )
}

#[test]
fn a_proposed_account_is_short_trimmed_text_and_never_names_an_item() {
    let longest = "é".repeat(200);
    for account in ["alex@example.com", "alex", "Alex Example", &longest] {
        for allow_save in [false, true] {
            let form = proposing(account, allow_save, None).expect("account");
            assert_eq!(form.account.as_deref(), Some(account));
        }
        assert!(matches!(
            proposing(account, false, Some("saved".into())),
            Err(Fault::Invalid)
        ));
    }
    let long = "a".repeat(201);
    for account in ["", " ", " alex", "alex ", "alex\n", "al\u{7}ex", &long] {
        assert!(matches!(
            proposing(account, false, None),
            Err(Fault::Invalid)
        ));
    }
    let mut request = json!({
        "op":"request", "origin":ORIGIN, "title":"Sign in",
        "fields":[{"id":"login", "label":"Sign in", "kind":"password", "target":"login"}],
        "account":"alex@example.com", "choose_login":true, "allow_save":true
    });
    assert!(matches!(
        serde_json::from_value(request.clone()),
        Ok(Action::Request { account: Some(account), .. }) if account == "alex@example.com"
    ));
    for account in [Value::Null, json!(1), json!(["alex@example.com"])] {
        request["account"] = account;
        assert!(serde_json::from_value::<Action>(request.clone()).is_err());
    }
}

fn values() -> Values {
    Values(BTreeMap::from([("login".to_owned(), "example".to_owned())]))
}

#[test]
fn save_requires_both_consents_and_never_copies_a_saved_item() {
    let Action::Request { allow_save, .. } = serde_json::from_value(json!({
        "op":"request", "origin":ORIGIN, "title":"Sign in",
        "fields":[{"id":"login", "label":"Sign in", "kind":"password", "target":"login"}]
    }))
    .expect("secure request") else {
        panic!("request")
    };
    let one_shot = form("password", allow_save);
    assert!(matches!(
        one_shot.decision(&[], Some(values()), None, true, false),
        Err(Fault::Invalid)
    ));
    assert!(matches!(
        one_shot.decision(&[], Some(values()), None, false, false),
        Ok(Decision::Enter { save: false, .. })
    ));
    let reusable = form("password", true);
    assert!(matches!(
        reusable.decision(&[], Some(values()), None, true, false),
        Ok(Decision::Enter { save: true, .. })
    ));
    assert!(matches!(
        reusable.decision(&[], Some(values()), None, false, false),
        Ok(Decision::Enter { save: false, .. })
    ));
    assert!(matches!(
        reusable.decision(&[], None, Some("saved".into()), true, true),
        Err(Fault::Invalid)
    ));
    assert!(matches!(
        reusable.decision(&[], Some(values()), Some("saved".into()), false, true),
        Err(Fault::Invalid)
    ));
    assert!(matches!(
        form("otp", true).decision(&[], Some(values()), None, true, false),
        Err(Fault::Invalid)
    ));
}

fn bind(form: &Form, targets: Value, direct: Value) -> FormBinding {
    use crate::nodes::ToolOutput;
    use crate::nodes::browser::Target;

    let focus = Focus::default();
    let header = json!({
        "origin":form.origin, "binding":"private", "targets":targets, "direct":direct
    });
    let mut snapshot = Ok(ToolOutput {
        text: format!(
            "Croffle-private-form/1 {header}\nurl: {}/login",
            form.origin
        ),
        images: Vec::new(),
        observation: true,
    });
    focus.settle_browser(
        Target::Default,
        "snapshot",
        1,
        CALLER.epoch,
        None,
        &mut snapshot,
    );
    form.bind(&focus).expect("bound login")
}

#[test]
fn automatic_saved_use_requires_the_grant_and_exact_targets_even_without_an_item_id() {
    let mut form = form("password", false);
    let post = |form: &Form, input_type: &str| {
        bind(
            form,
            json!([{"form":0, "target":form.targets[0], "type":input_type}]),
            json!([]),
        )
    };
    let bound = post(&form, "password");
    let mut item = Item {
        id: "saved".into(),
        name: "Account".into(),
        fields: form.fields.clone(),
        origin: ORIGIN.into(),
        approval: "auto".into(),
        bots: Some(vec![CALLER.bot]),
        desktop: false,
        commands: false,
        expires_at: None,
        provider: None,
    };
    for id in [None, Some(item.id.clone())] {
        form.item_id = id;
        assert!(form.automatic_saved(&item, &bound));
        item.approval = "ask".into();
        assert!(!form.automatic_saved(&item, &bound));
        item.approval = "auto".into();
        assert!(!form.automatic_saved(&item, &post(&form, "text")));
        form.targets[0] = "displayName".into();
        assert!(!form.automatic_saved(&item, &post(&form, "password")));
        form.targets[0] = "@fill:1".into();
        for (mut direct, automatic) in [
            (json!({"type":"password","name":"login"}), true),
            (json!({"type":"password","name":"other"}), false),
            (json!({"type":"password"}), false),
            (json!({"type":"text","name":"login"}), false),
            (json!({"type":"textarea","name":"login"}), false),
        ] {
            direct["target"] = json!("@fill:1");
            let bound = bind(&form, json!([]), json!([direct]));
            assert_eq!(form.automatic_saved(&item, &bound), automatic);
        }
        form.targets[0] = "login".into();
    }
    assert!(matches!(
        form.decision(&[], None, Some("other".into()), false, true),
        Err(Fault::Invalid)
    ));
    assert!(matches!(
        form.decision(&[], Some(values()), None, false, false),
        Err(Fault::Invalid)
    ));
    item.fields[0].kind = "text".into();
    assert!(!form.matches(&item));
    assert!(!form.automatic_saved(&item, &bound));
    item.fields[0].kind = "password".into();
    item.id = "other".into();
    assert!(!form.automatic_saved(&item, &bound));

    form.item_id = None;
    form.fields[0].kind = "otp".into();
    item.fields[0].kind = "otp".into();
    form.targets[0] = "@fill:1".into();
    for (input_type, automatic) in [("tel", true), ("email", false)] {
        let direct = json!([{"target":"@fill:1","type":input_type,"name":"login"}]);
        let bound = bind(&form, json!([]), direct);
        assert_eq!(form.automatic_saved(&item, &bound), automatic);
    }
}

#[test]
fn github_login_can_map_a_username_to_login_but_not_a_password_to_text() {
    let site = "https://github.com";
    for (kind, password_type, compatible) in [
        ("text", "password", true),
        ("email", "password", true),
        ("text", "text", false),
    ] {
        let form = Form::new(
            CALLER,
            site.into(),
            "Sign in".into(),
            vec![
                Input {
                    id: "username".into(),
                    ..input(kind)
                },
                Input {
                    id: "password".into(),
                    target: "password".into(),
                    ..input("password")
                },
            ],
            true,
            None,
            None,
        )
        .expect("login");
        let bound = bind(
            &form,
            json!([
                {"form":0, "target":"password", "type":password_type},
                {"form":0, "target":"login", "type":"text"}
            ]),
            json!([]),
        );
        assert_eq!(bound.binding, "private");
        assert_eq!(bound.compatible, compatible);
        assert_eq!(bound.password_safe, compatible);
    }
}

#[test]
fn model_cannot_supply_values_or_ambiguous_targets() {
    let mut second = input("text");
    second.id = "name".into();
    assert!(matches!(
        Form::new(
            CALLER,
            ORIGIN.into(),
            "Login".into(),
            vec![input("password"), second],
            false,
            None,
            None
        ),
        Err(Fault::Invalid)
    ));
    for origin in [
        "",
        "ftp://example.com",
        "https://example.com/path",
        "https://example.com@other.example",
    ] {
        assert!(matches!(
            Form::new(
                CALLER,
                origin.into(),
                "Login".into(),
                vec![input("password")],
                false,
                None,
                None
            ),
            Err(Fault::Invalid)
        ));
    }
    assert!(serde_json::from_value::<Action>(json!({
        "op":"request", "origin":ORIGIN, "title":"Login",
        "fields":[{"id":"login", "label":"Name", "kind":"text", "target":"login", "value":"example"}]
    })).is_err());
    for field in ["direct", "input_name", "input_type"] {
        let mut request = json!({
            "op":"request", "origin":ORIGIN, "title":"Login",
            "fields":[{"id":"login", "label":"Name", "kind":"text", "target":"@fill:1"}]
        });
        if field == "direct" {
            request[field] = json!(true);
        } else {
            request["fields"][0][field] = json!("login");
        }
        assert!(serde_json::from_value::<Action>(request).is_err());
    }
    let mut extra = values();
    extra.0.insert("extra".into(), "example".into());
    assert!(matches!(
        form("password", false).decision(&[], Some(extra), None, false, false),
        Err(Fault::Invalid)
    ));
}

#[test]
fn saved_item_needs_one_use_consent_and_manual_entry_cannot_reuse_it() {
    let form = form("password", true);
    assert!(matches!(
        form.decision(&[], None, Some("saved".into()), false, false),
        Err(Fault::Invalid)
    ));
    assert!(matches!(
        form.decision(&[], Some(values()), None, false, true),
        Err(Fault::Invalid)
    ));
    assert!(matches!(
        form.decision(&[], None, Some("saved".into()), false, true),
        Ok(Decision::Use(Selection::Saved(id))) if id == "saved"
    ));
}

#[test]
fn live_choices_cannot_be_named_by_the_bot_or_replayed_on_another_card() {
    let form = form("password", true);
    for id in ["op:other-card", "dcli:other-card"] {
        assert!(matches!(
            Form::new(
                CALLER,
                ORIGIN.into(),
                "Sign in".into(),
                vec![input("password")],
                false,
                None,
                Some(id.into())
            ),
            Err(Fault::Invalid)
        ));
        assert!(matches!(
            form.decision(&[], None, Some(id.into()), false, true),
            Err(Fault::Invalid)
        ));
    }
}

fn other_item(id: &str) -> Item {
    Item {
        id: id.into(),
        name: "Account".into(),
        fields: form("password", false).fields,
        origin: "https://accounts.example.com".into(),
        approval: "auto".into(),
        bots: Some(vec![CALLER.bot]),
        desktop: false,
        commands: false,
        expires_at: None,
        provider: None,
    }
}

fn listed(item: Item) -> OtherLogins {
    OtherLogins {
        device: 5,
        saved: HashMap::from([(item.id.clone(), item)]),
        live: vec![],
    }
}

#[test]
fn trust_comes_only_from_a_listed_login_that_is_already_automatic() {
    let form = form("password", false);
    let id = "0123456789abcdef0123456789abcdef";
    let choices = listed(other_item(id));
    let selection = choices.select(5, id.into(), true).expect("listed");
    let site = choices.trust(&selection, &form).expect("trust");
    assert!(site.matches_saved(&other_item(id)));
    assert!(matches!(
        choices.trust(&Selection::Saved(id.into()), &form),
        Err(Fault::Invalid)
    ));

    let mut ask = other_item(id);
    ask.approval = "ask".into();
    let choices = listed(ask);
    let selection = choices.select(5, id.into(), true).expect("one-time use");
    assert!(choices.trust(&selection, &form).is_err());
}

#[test]
fn a_proposal_names_a_trusted_login_only_by_its_whole_account_or_name() {
    let mut item = other_item("0123456789abcdef0123456789abcdef");
    item.name = "Example · Alex@example.com".into();
    let site = Site::saved(&item, CALLER.bot, ORIGIN).expect("trust");
    for (account, same) in [
        ("alex@EXAMPLE.com", true),
        ("example · alex@example.com", true),
        ("Example", false),
        ("example.com", false),
        ("lex@example.com", false),
        ("sam@example.com", false),
    ] {
        let form = proposing(account, false, None).expect("account");
        assert_eq!(form.proposes(&site), same, "{account}");
    }
    assert!(form("password", false).proposes(&site));
}

#[test]
fn trusted_use_needs_a_complete_list_with_the_same_automatic_revision() {
    let form = form("password", false);
    let bound = |input_type: &str| {
        bind(
            &form,
            json!([{"form":0, "target":"login", "type":input_type}]),
            json!([]),
        )
    };
    let password = bound("password");
    let id = "0123456789abcdef0123456789abcdef";
    let other = "fedcba9876543210fedcba9876543210";
    let site = Site::saved(&other_item(id), CALLER.bot, ORIGIN).expect("trust");
    let choose = |saved, unavailable, bound: &FormBinding| {
        let live = vault::Logins {
            unavailable,
            ..Default::default()
        };
        form.trusted_login(&site, saved, live, bound)
    };
    // Other untrusted accounts neither win nor block the trusted one.
    assert!(matches!(
        choose(vec![other_item(other), other_item(id)], false, &password),
        Some(Selection::OtherSaved { id: chosen, origin })
            if chosen == id && origin == "https://accounts.example.com"
    ));
    assert!(choose(vec![other_item(id)], true, &password).is_none());
    assert!(choose(vec![other_item(other)], false, &password).is_none());
    assert!(choose(vec![other_item(id)], false, &bound("text")).is_none());
    let mut ask = other_item(id);
    ask.approval = "ask".into();
    assert!(choose(vec![ask], false, &password).is_none());
}

#[test]
fn only_the_listing_device_can_approve_the_issued_saved_revision_at_its_original_origin() {
    let listed = listed(other_item("other"));
    for (device, id, other_site) in [
        (CALLER.device, "other", true),
        (5, "other", false),
        (5, "exact", true),
        (5, "op:other-card", true),
        (5, "op:other-card", false),
    ] {
        assert!(matches!(
            listed.select(device, id.into(), other_site),
            Err(Fault::Invalid)
        ));
    }
    assert!(matches!(
        listed.select(5, "other".into(), true),
        Ok(Selection::OtherSaved { id, origin })
            if id == "other" && origin == "https://accounts.example.com"
    ));
}

#[test]
fn a_pinned_request_cannot_list_and_a_refresh_does_not_block_cancellation() {
    let pending = Pending::default();
    let mut pinned = form("password", false);
    pinned.item_id = Some("saved".into());
    let (send, _rx) = oneshot::channel();
    let registration = pending
        .open(
            Arc::new(pinned),
            vec![],
            vault::Logins::default(),
            false,
            send,
        )
        .expect("pending");
    assert!(matches!(
        registration.card.other_choices(),
        Err(Fault::Invalid)
    ));
    drop(registration);

    let (send, _rx) = oneshot::channel();
    let registration = pending
        .open(
            Arc::new(form("password", false)),
            vec![],
            vault::Logins::default(),
            false,
            send,
        )
        .expect("pending");
    let card = &registration.card;
    let _refresh = card.other_choices().expect("first lookup");
    assert!(matches!(card.other_choices(), Err(Fault::Conflict)));
    let _cancel = pending.claim(card).expect("cancellation");
    assert!(matches!(pending.find(&card.id), Err(Fault::Conflict)));
}

#[test]
fn alternate_search_and_confirmation_are_not_model_operations() {
    for body in [
        json!({"op":"other_logins","origin":ORIGIN}),
        json!({"op":"search","origin":ORIGIN,"choose_login":true}),
        json!({"op":"request","origin":ORIGIN,"title":"Login","fields":[],"other_site":ORIGIN}),
        json!({"op":"request","origin":ORIGIN,"title":"Login","fields":[],"trust_site":true}),
        json!({"op":"request","origin":ORIGIN,"title":"Login","fields":[],"choose_login":null}),
    ] {
        assert!(serde_json::from_value::<Action>(body).is_err());
    }
}

#[test]
fn search_filters_live_names_without_disclosing_selectors_or_field_metadata() {
    let login = Item {
        id: "op:private".into(),
        name: "Work · alex@example.com".into(),
        fields: form("password", false).fields,
        origin: ORIGIN.into(),
        approval: "ask".into(),
        bots: Some(vec![CALLER.bot]),
        desktop: false,
        commands: false,
        expires_at: None,
        provider: Some("revision".into()),
    };
    for query in [" wORK ", " Alex@ "] {
        assert_eq!(
            search_result(vec![], vec![&login], true, query),
            json!({
                "items":[],
                "live_logins":[{"name":"Work · alex@example.com"}],
                "live_logins_unavailable":true
            })
        );
    }
    assert_eq!(
        search_result(vec![], vec![&login], false, "private"),
        json!({"items":[]})
    );
    let partial = search_result(vec![], vec![&login; 2048], false, "");
    assert_eq!(partial["live_logins_unavailable"], true);
    assert_eq!(
        partial["live_logins"][0],
        json!({"name":"Work · alex@example.com"})
    );
    assert!(super::super::answer(partial).is_ok());
}

#[test]
fn search_rejects_non_string_queries_and_provider_selectors() {
    for query in [Value::Null, json!(1), json!(["login"])] {
        assert!(
            serde_json::from_value::<Action>(json!({
                "op":"search", "origin":ORIGIN, "query":query
            }))
            .is_err()
        );
    }
    assert!(
        serde_json::from_value::<Action>(json!({
            "op":"search", "origin":ORIGIN, "query":"login", "provider":"op"
        }))
        .is_err()
    );
}

#[test]
fn catalog_resumes_at_the_first_omitted_login_when_escaped_names_fill_the_page() {
    let row = json!({"id":"item","label":"\"".repeat(512),"username":"\\".repeat(512)});
    let page = json!({"entries":vec![&row; 20],"next":null});
    let answer = catalog_answer(page, 20).expect("bounded answer");
    let page: Value = serde_json::from_str(&answer).expect("page");
    let entries = page["entries"].as_array().expect("entries");
    assert!((1..20).contains(&entries.len()));
    assert_eq!(page["next"], 20 + entries.len());
    assert!(entries.iter().all(|entry| *entry == row));
}

#[test]
fn catalog_rejects_ambiguous_selectors_invalid_pages_and_form_parameters() {
    for body in [
        json!({"op":"catalog","provider_id":null}),
        json!({"op":"catalog","provider_id":"p","vault":null}),
        json!({"op":"catalog","provider_id":"p","vault":"v","item":null}),
        json!({"op":"catalog","query":false}),
        json!({"op":"catalog","offset":-1}),
        json!({"op":"catalog","offset":1.5}),
        json!({"op":"catalog","item_id":"saved"}),
        json!({"op":"catalog","origin":ORIGIN}),
        json!({"op":"catalog","reference":"field"}),
    ] {
        assert!(serde_json::from_value::<Action>(body).is_err());
    }
}

#[test]
fn duplicate_value_keys_and_cancel_with_payload_are_not_decisions() {
    for body in [
        r#"{"action":"submit","id":"request","values":{"login":"first","login":"second"}}"#,
        r#"{"action":"submit","id":"request","values":{"login":"first"},"save":false,"save":true}"#,
        r#"{"action":"cancel","id":"request","values":{"login":"first"}}"#,
        r#"{"action":"cancel","id":"request","save":true}"#,
        r#"{"action":"cancel","id":"request","direct":true}"#,
        r#"{"action":"submit","id":"request","direct":null}"#,
        r#"{"action":"submit","id":"request","direct":false,"direct":true}"#,
        r#"{"action":"submit","id":"request","other_site":null}"#,
        r#"{"action":"submit","id":"request","other_site":true}"#,
        r#"{"action":"submit","id":"request","trust_site":null}"#,
        r#"{"action":"submit","id":"request","trust_site":"true"}"#,
        r#"{"action":"cancel","id":"request","trust_site":true}"#,
        r#"{"action":"other_logins","id":"request","trust_site":true}"#,
        r#"{"action":"submit","id":"request","next_steps":null}"#,
        r#"{"action":"submit","id":"request","next_steps":"true"}"#,
        r#"{"action":"cancel","id":"request","next_steps":true}"#,
        r#"{"action":"other_logins","id":"request","next_steps":true}"#,
        r#"{"action":"other_logins","id":"request","query":null}"#,
        r#"{"action":"other_logins","id":"request","item_id":"other"}"#,
        r#"{"action":"other_logins","id":"request","origin":"https://example.com"}"#,
    ] {
        assert!(serde_json::from_str::<Answer>(body).is_err());
    }
}

#[test]
fn claim_is_single_use_workspace_local_and_bound_to_the_waiting_call() {
    let pending = Pending::default();
    let form = Arc::new(form("text", false));
    let (send, mut rx) = oneshot::channel();
    let registration = pending
        .open(form.clone(), vec![], vault::Logins::default(), false, send)
        .expect("pending");
    let card = &registration.card;
    assert!(matches!(
        Pending::default().claim(card),
        Err(Fault::Conflict)
    ));
    let sender = pending.clone().claim(card).expect("first claim");
    assert!(matches!(pending.claim(card), Err(Fault::Conflict)));
    assert!(sender.send(Reply::Cancel).is_ok());
    assert!(matches!(rx.try_recv(), Ok(Reply::Cancel)));
    let (send, mut rx) = oneshot::channel();
    let next = pending
        .open(form, vec![], vault::Logins::default(), false, send)
        .expect("next");
    let stale = next.card.clone();
    drop(next);
    assert!(matches!(pending.claim(&stale), Err(Fault::Conflict)));
    assert!(matches!(
        rx.try_recv(),
        Err(oneshot::error::TryRecvError::Closed)
    ));
}

#[test]
fn emergency_lock_closes_all_waiters_but_not_another_workspace() {
    let pending = Pending::default();
    let other = Pending::default();
    fn open(registry: &Pending, turn: i64) -> (Registration<'_>, oneshot::Receiver<Reply>) {
        let mut form = form("password", false);
        form.caller.turn = turn;
        let (send, rx) = oneshot::channel();
        (
            registry
                .open(
                    Arc::new(form),
                    vec![],
                    vault::Logins::default(),
                    false,
                    send,
                )
                .expect("form"),
            rx,
        )
    }
    let (first, mut a) = open(&pending, 1);
    let (second, mut b) = open(&pending, 2);
    let (live, _) = open(&other, 1);
    pending.cancel_all();
    assert!(matches!(
        a.try_recv(),
        Err(oneshot::error::TryRecvError::Closed)
    ));
    assert!(matches!(
        b.try_recv(),
        Err(oneshot::error::TryRecvError::Closed)
    ));
    assert!(matches!(pending.claim(&first.card), Err(Fault::Conflict)));
    assert!(matches!(pending.claim(&second.card), Err(Fault::Conflict)));
    assert!(other.claim(&live.card).is_ok());
}

#[test]
fn expired_card_cannot_be_claimed_before_waiter_wakes() {
    let card = Arc::new(Card {
        id: "old".into(),
        logins: vault::Logins::default(),
        next_steps: false,
        other: Default::default(),
        direct: vec![],
        form: Arc::new(form("text", false)),
        deadline: Instant::now(),
    });
    let pending = Pending::default();
    let (send, _rx) = oneshot::channel();
    pending.lock().push(Waiting {
        card: card.clone(),
        send,
    });
    assert!(matches!(pending.find(&card.id), Err(Fault::Conflict)));
    assert!(matches!(pending.claim(&card), Err(Fault::Conflict)));
}

/// A step of a sign-in with the account ACCOUNT.
fn step(kind: &str) -> Form {
    let mut form = form(kind, false);
    form.account = Some(ACCOUNT.into());
    form
}

const ACCOUNT: &str = "alex@example.com";

fn entering(value: &str, save: bool) -> Decision {
    Decision::Enter {
        values: Values(BTreeMap::from([("login".to_owned(), value.to_owned())])),
        save,
    }
}

#[test]
fn only_the_proposed_account_or_an_automatic_login_counts_for_the_next_steps() {
    let username = step("text");
    let new = |form: &Form, decision: &Decision, items: &[Item]| {
        Approval::new(form, 5, decision, items).is_ok()
    };
    assert!(new(&username, &entering(ACCOUNT, false), &[]));
    assert!(!new(&username, &entering("sam@example.com", false), &[]));
    assert!(!new(&username, &entering(ACCOUNT, true), &[]));
    // A password is typed for one step, even if it looks like the account.
    assert!(!new(&step("password"), &entering(ACCOUNT, false), &[]));
    assert!(!new(&form("text", false), &entering(ACCOUNT, false), &[]));

    let mut item = other_item("saved");
    let saved = Decision::Use(Selection::Saved("saved".into()));
    assert!(new(&username, &saved, std::slice::from_ref(&item)));
    assert!(!new(&username, &saved, &[]));
    item.approval = "ask".into();
    assert!(!new(&username, &saved, &[item.clone()]));
    item.approval = "auto".into();
    let elsewhere = Decision::Use(Selection::OtherSaved {
        id: item.id.clone(),
        origin: item.origin.clone(),
    });
    assert!(!new(&username, &elsewhere, &[item]));
}

#[test]
fn an_approval_covers_other_steps_of_the_same_sign_in_once_until_it_ends() {
    use Role::{Otp, Password, Username};

    let username = step("text");
    let mut item = other_item("saved");
    item.name = "Work · sam@example.com".into();
    let pending = Pending::default();
    let give = || {
        let saved = Decision::Use(Selection::Saved("saved".into()));
        let approval = Approval::new(&username, 5, &saved, std::slice::from_ref(&item));
        pending
            .approvals()
            .keep(approval.expect("approval"), &username);
    };
    let taken = |form: &Form, role| {
        let taken = pending.approvals().take(form, &[role]);
        taken.map(|approval| pending.approvals().keep(approval, form))
    };
    give();
    let password = step("password");
    let mut other = step("password");
    other.origin = "https://example.com:8443".into();
    assert!(taken(&other, Password).is_none(), "another site");
    let mut changes = [password.caller; 3];
    changes[0].session += 1;
    changes[1].bot += 1;
    changes[2].epoch += 1;
    for caller in changes {
        let mut other = step("password");
        other.caller = caller;
        assert!(taken(&other, Password).is_none());
    }
    let mut unlike = step("password");
    unlike.account = Some("pat@example.com".into());
    assert!(taken(&unlike, Password).is_none(), "another account");
    assert!(taken(&username, Username).is_none(), "already filled");
    // As proposed on the card, as the chosen login is named, or not at all,
    // and whatever turn of the chat asks.
    unlike.account = Some("SAM@example.com".into());
    unlike.caller.turn += 1;
    assert!(taken(&unlike, Password).is_some());
    assert!(taken(&password, Password).is_none(), "already filled");
    assert!(taken(&form("otp", false), Otp).is_some());
    assert!(taken(&step("otp"), Otp).is_none());

    // A later step doesn't make it last longer.
    give();
    let approval = pending.approvals().take(&password, &[Password]);
    let mut approval = approval.expect("current");
    let until = approval.until;
    assert!(until <= Instant::now() + Duration::from_secs(600));
    pending.approvals().keep(approval, &password);
    approval = pending
        .approvals()
        .take(&step("otp"), &[Otp])
        .expect("kept");
    assert_eq!(approval.until, until);
    approval.until = Instant::now();
    pending.approvals().keep(approval, &password);
    assert!(taken(&step("otp"), Otp).is_none());

    give();
    pending.approvals().end(CALLER.session + 1);
    pending.cancel_all();
    assert!(taken(&password, Password).is_none());

    // Any answer to a card of the chat ends it, a cancellation too.
    give();
    let (send, _rx) = oneshot::channel();
    let registration = pending
        .open(
            Arc::new(step("otp")),
            vec![],
            vault::Logins::default(),
            false,
            send,
        )
        .expect("card");
    pending.claim(&registration.card).expect("an answer");
    assert!(taken(&password, Password).is_none());
}
