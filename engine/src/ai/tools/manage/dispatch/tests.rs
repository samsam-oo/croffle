use super::*;

fn plan(request: Value) -> Plan {
    match Plan::parse(request.clone()) {
        Ok(plan) => plan,
        Err(fault) => panic!("{fault}: {request}"),
    }
}

fn refuses(request: Value) {
    let refused = Plan::parse(request.clone()).err();
    assert_eq!(refused, Some(Fault::Invalid), "{request}");
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(fields) => fields,
        other => panic!("not an object: {other}"),
    }
}

fn channels(body: Value) -> Value {
    json!({"op": "change_channels", "body": body})
}

#[test]
fn only_complete_requests_of_known_operations_pass() {
    for request in [
        json!([]),
        json!({"op": "pair"}),
        json!({"op": "/api/bots"}),
        json!({"op": "bots", "path": "/api/ai"}),
        json!({"op": "bots", "id": 1}),
        json!({"op": "bots", "body": {"limit": 1}}),
        json!({"op": "create_bot"}),
        json!({"op": "create_bot", "id": 1, "body": {"name": "A"}}),
        json!({"op": "revoke_device"}),
        json!({"op": "revoke_device", "id": 0}),
        json!({"op": "revoke_device", "id": null}),
        json!({"op": "revoke_device", "id": 1, "body": {"all": true}}),
        json!({"op": "mcp_node"}),
        json!({"op": "chat", "body": {"op": "delete", "id": 1}}),
        json!({"op": "login", "body": {"account_id": 1}}),
        // Creating, changing, and running schedules is for people alone.
        json!({"op": "schedules", "body": {"op": "create", "session_id": 1}}),
        json!({"op": "schedules", "body": {"op": "update", "id": 1, "revision": 1}}),
        json!({"op": "schedules", "body": {"op": "pause", "id": 1}}),
        json!({"op": "schedules", "body": {"op": "resume", "id": 1}}),
        json!({"op": "schedules", "body": {"op": "run", "session_id": 1, "id": 1}}),
        json!({"op": "schedules", "body": {"op": "runs", "id": 1}}),
        json!({"op": "schedules", "body": {"op": "cancel", "id": 1}}),
        // Connected apps have no profile or notes of their own to change.
        json!({"op": "connected_apps", "body": {"op": "profile", "bot_id": 1, "name": "A",
            "description": "", "capabilities": []}}),
        json!({"op": "connected_apps", "body": {"op": "share", "bot_id": 1, "title": "T",
            "body": "B"}}),
        json!({"op": "connected_apps", "body": {"op": "unshare", "bot_id": 1, "id": 1}}),
        json!({"op": "connected_apps", "body": {"op": "publish", "bot_id": 1, "id": 1,
            "title": "T"}}),
        json!({"op": "set_telemetry", "body": {"enabled": true, "page": {"offset": 1}}}),
        json!({"op": "history", "body": {"session_id": 1, "after": 0, "page": {"offset": -1}}}),
    ] {
        refuses(request);
    }
    for request in [
        json!({"op": "bots"}),
        json!({"op": "bots", "body": {"page": {"offset": 3}}}),
        json!({"op": "mcp_node", "id": 4}),
        json!({"op": "pair_node"}),
        json!({"op": "revoke_device", "id": 4}),
        json!({"op": "history", "body": {"session_id": 1, "after": 0, "page": {"offset": 1}}}),
    ] {
        plan(request);
    }
    let names: std::collections::HashSet<_> = OPS.iter().map(|(name, _)| name).collect();
    assert_eq!(names.len(), OPS.len());
}

/// A new operation or verb asks, unless it is added here on purpose. Only
/// what changes nothing, and shows nothing meant for the user alone, needs no
/// card on Manual; the looks at a sign-in need one in every mode.
#[test]
fn only_what_changes_nothing_is_a_lookup() {
    let mut always = Vec::new();
    let mut automatic = Vec::new();
    let mut setup = Vec::new();
    for &(name, op) in OPS {
        let (field, verbs) = op.verbs().unwrap_or(("op", &[""]));
        for &verb in verbs {
            let plan = Plan {
                name,
                op,
                id: None,
                body: Map::from_iter([(field.to_owned(), verb.into())]),
                fields: &[],
                page: None,
            };
            let unasked = match plan.unasked() {
                None => continue,
                Some(Unasked::Permitted) => &mut always,
                Some(Unasked::Automatic) => &mut automatic,
                Some(Unasked::Setup(_)) => &mut setup,
            };
            unasked.push(format!("{name} {verb}").trim_end().to_owned());
        }
    }
    assert_eq!(
        always,
        [
            "bots",
            "nodes",
            "devices",
            "chats",
            "ai",
            "image_accounts",
            "helper",
            "approvals",
            "learning",
            "telemetry",
            "mcp_node",
            "channels",
            "history",
            "schedules list",
            "models",
            "change_channels test",
            "connected_apps get",
        ]
    );
    assert_eq!(
        automatic,
        ["change_integrations apps", "change_integrations existing"]
    );
    assert_eq!(
        setup,
        [
            "mcp",
            "mcp_oauth",
            "integrations",
            "change_mcp add",
            "change_mcp update",
            "change_mcp assign",
            "change_mcp remove",
            "change_integrations rename",
        ],
        "`set_up` still refuses some of `change_mcp`"
    );
}

#[test]
fn a_model_can_never_supply_a_secret() {
    for request in [
        channels(json!({"op": "save", "config": {"provider": "discord"}, "secrets": {}})),
        channels(json!({"op": "save", "config": {"provider": "discord"}, "token": "x"})),
        channels(json!({"op": "save", "config": {"provider": "slack", "App-Token": "x"}})),
        json!({"op": "login", "body": {"account_id": 1, "action": "submit", "code": "x"}}),
        json!({"op": "change_integrations", "body": {
            "op": "add_profile", "provider": "composio", "name": "A", "api_key": "x"}}),
        json!({"op": "create_bot", "body": {"name": "A", "ai": [{"deep": {"password": "x"}}]}}),
        // As a value, however it is wrapped.
        json!({"op": "create_bot", "body": {"name": concat!("xoxb-", "1234567890-abcdefghij")}}),
        json!({"op": "change_mcp", "body": {"op": "add", "name": "A", "node_id": 1,
            "bot_ids": null, "stdio": {"command": "a", "args": ["--token", "short"]}}}),
        json!({"op": "change_mcp", "body": {"op": "update", "id": "a", "name": "A",
            "node_id": 1, "stdio": {"command": "a", "args": ["--token", "short"]}}}),
    ] {
        refuses(request);
    }
}

#[test]
fn asking_to_replace_credentials_is_no_credential() {
    let request = json!({
        "op": "change_channels",
        "body": {"op": "patch", "id": "a1", "revision": 2, "config": {"provider": "slack"}},
        "credentials": true,
    });
    assert_eq!(guard::check(&request.to_string()), Ok(()));
    assert_eq!(
        plan(request.clone()).review(),
        json!({"request": request, "fields": ["token", "app_token"]})
    );
}

#[test]
fn each_operation_asks_for_its_own_secrets_only() {
    let discord = json!({"name": "Home", "provider": "discord", "owner": 1});
    let kept = json!({"op": "save", "id": "a1", "revision": 1, "config": discord});
    for (request, fields) in [
        (
            json!({"op": "login", "body": {"account_id": 1, "action": "submit"}}),
            json!(["code"]),
        ),
        (
            json!({"op": "login", "body": {"account_id": 1, "action": "start"}}),
            json!([]),
        ),
        (
            json!({"op": "change_integrations", "body": {"op": "replace_key", "id": "p"}}),
            json!(["api_key"]),
        ),
        (
            channels(json!({"op": "save", "config": discord})),
            json!(["token"]),
        ),
        (
            channels(json!({"op": "save", "config": {"provider": "slack"}})),
            json!(["token", "app_token"]),
        ),
        (channels(kept), json!([])),
    ] {
        assert_eq!(
            plan(request.clone()).review()["fields"],
            fields,
            "{request}"
        );
    }
    let mut unnamed = channels(json!({"op": "patch", "id": "a", "revision": 1, "config": {}}));
    unnamed["credentials"] = true.into();
    refuses(unnamed);
    refuses(json!({"op": "bots", "credentials": true}));
    refuses(json!({"op": "pair_node", "credentials": false}));

    let slack = plan(channels(
        json!({"op": "save", "config": {"provider": "slack"}}),
    ));
    for values in [
        json!({"token": "a"}),
        json!({"token": "a", "app_token": ""}),
        json!({"token": "a", "app_token": 1}),
        json!({"token": "a", "code": "b"}),
        json!({"token": "a", "app_token": "b", "code": "c"}),
        json!(["a", "b"]),
    ] {
        assert_eq!(
            slack.entered(values.clone()),
            Err(Fault::Invalid),
            "{values}"
        );
    }
    assert!(
        slack
            .entered(json!({"token": "a", "app_token": "b"}))
            .is_ok()
    );
    assert!(
        plan(json!({"op": "bots"}))
            .entered(json!({"code": "a"}))
            .is_err()
    );
}

#[test]
fn channel_permissions_are_validated_before_an_approval_is_shown() {
    for config in [
        json!({"permissions": null}),
        json!({"permissions": {"01": {"*": true}}}),
        json!({"permissions": {"2": {"messages..edit": true}}}),
        json!({"permissions": {"2": {"messages.*.edit": true}}}),
        json!({"permissions": {"2": {"files.upload": "yes"}}}),
    ] {
        refuses(channels(json!({
            "op": "patch", "id": "a", "revision": 1, "config": config,
        })));
    }
    plan(channels(json!({
        "op": "patch", "id": "a", "revision": 1,
        "config": {"permissions": {"2": {"messages.delete": false}}},
    })));
}

#[test]
fn a_patch_changes_only_what_it_names() {
    let stored = json!({
        "name": "Home", "enabled": true, "rooms": ["1", "2"],
        "rules": {"dm": true, "context": 10},
        "overrides": {"1": {"dm": false, "context": 5}, "2": {"dm": true}},
    });
    let patch = Patch::read(object(json!({
        "op": "patch", "id": "a", "revision": 1,
        "config": {
            "rooms": ["1"],
            "rules": {"context": 3},
            "overrides": {"1": {"context": 4}, "2": null, "9": null},
        },
    })))
    .expect("patch");
    assert_eq!(
        patch.onto(stored),
        json!({
            "name": "Home", "enabled": true, "rooms": ["1"],
            "rules": {"dm": true, "context": 3},
            "overrides": {"1": {"dm": false, "context": 4}},
        })
    );
    for body in [
        json!({"op": "patch", "id": "a", "config": {}}),
        json!({"op": "patch", "id": "a", "revision": 1, "config": []}),
        json!({"op": "patch", "id": "a", "revision": 1, "config": {}, "extra": 1}),
    ] {
        refuses(channels(body));
    }
}

#[test]
fn private_results_stay_with_the_user() {
    let start = json!({"op": "start", "id": "a", "profile_id": "p", "app": "gmail"});
    for (request, answer, model, private) in [
        (
            json!({"op": "pair_node"}),
            json!({"token": "t"}),
            json!({"shown_to_user": ["token"]}),
            json!({"token": "t"}),
        ),
        (
            json!({"op": "login", "body": {"account_id": 1, "action": "poll"}}),
            json!({"phase": "waiting", "url": "u", "code": null}),
            json!({"phase": "waiting", "shown_to_user": ["url"]}),
            json!({"url": "u"}),
        ),
        (
            json!({"op": "login", "body": {"account_id": 1, "action": "start"}}),
            json!({"phase": "waiting", "url": null, "code": null}),
            json!({"phase": "waiting"}),
            json!({}),
        ),
        (
            json!({"op": "change_mcp_oauth", "body": start}),
            json!({"url": "u"}),
            json!({"shown_to_user": ["url"]}),
            json!({"url": "u"}),
        ),
        (
            json!({"op": "change_integrations", "body": start}),
            json!({"attempt": "a", "url": "u"}),
            json!({"attempt": "a", "shown_to_user": ["url"]}),
            json!({"url": "u"}),
        ),
    ] {
        let receipt = plan(request.clone()).receipt(object(answer));
        assert_eq!(receipt, (model, object(private)), "{request}");
    }
}

#[test]
fn a_change_answers_a_receipt_instead_of_every_entry() {
    let connections = json!({"enabled": true, "connections": [
        {"id": "a", "revision": 7, "config": {"provider": "slack", "name": "Home"}},
        {"id": "b", "revision": 9, "config": {"provider": "discord", "name": "Home"}},
    ]});
    let config = json!({"provider": "discord", "name": " home "});
    for (request, answer, receipt) in [
        (
            channels(json!({"op": "save", "config": config})),
            connections.clone(),
            json!({"ok": true, "id": "b", "revision": 1}),
        ),
        // The list already holds a later change of someone else.
        (
            channels(json!({"op": "patch", "id": "a", "revision": 5, "config": {}})),
            connections,
            json!({"ok": true, "id": "a", "revision": 6}),
        ),
        (
            json!({"op": "change_mcp", "body": {"op": "add", "name": "B", "url": "u",
                "bot_ids": []}}),
            json!({"servers": [{"id": "a"}, {"id": "b"}]}),
            json!({"ok": true, "id": "b"}),
        ),
        (
            json!({"op": "change_mcp", "body": {"op": "update", "id": "a", "name": "C",
                "url": "u"}}),
            json!({"servers": [{"id": "a"}, {"id": "b"}]}),
            json!({"ok": true}),
        ),
        (
            json!({"op": "connected_apps", "body": {"op": "dismiss", "bot_id": 1, "id": 4}}),
            json!({"url": null, "grants": [{"id": 2}], "items": [{"id": 4}]}),
            json!({"ok": true}),
        ),
        (
            json!({"op": "chat", "body": {"op": "folder", "title": "T"}}),
            json!({"id": 8}),
            json!({"id": 8}),
        ),
    ] {
        let (answer, private) = plan(request.clone()).receipt(object(answer));
        assert_eq!(answer, receipt, "{request}");
        assert!(private.is_empty());
    }
}

/// Reads `whole` page by page as the model would, and puts it together.
fn read_all(whole: &Value) -> Value {
    let mut read = whole.clone();
    for list in read.as_object_mut().expect("answer").values_mut() {
        if let Value::Array(entries) = list {
            entries.clear();
        }
    }
    let mut pieces = String::new();
    let mut page = Page::default();
    loop {
        let answer = paged(object(whole.clone()), page).expect("page");
        assert!(size(&answer) <= MAX_DOC_ANSWER, "{}", size(&answer));
        for (name, value) in read.as_object_mut().expect("answer") {
            match (value, &answer[name]) {
                (Value::Array(read), Value::Array(more)) => read.extend(more.iter().cloned()),
                (value, same) => assert_eq!(value, same),
            }
        }
        let next: Option<Page> = answer
            .get("next_page")
            .map(|next| serde_json::from_value(next.clone()).expect("next page"));
        if let Some(partial) = answer.get("partial") {
            pieces.push_str(partial["json"].as_str().expect("piece"));
            if next.is_none_or(|next| next.part == 0) {
                let entry = serde_json::from_str(&pieces).expect("the whole entry");
                let list = partial["list"].as_str().expect("list");
                read[list].as_array_mut().expect("list").push(entry);
                pieces.clear();
            }
        }
        match next {
            Some(next) => {
                assert!((next.offset, next.part) > (page.offset, page.part));
                page = next;
            }
            None => return read,
        }
    }
}

#[test]
fn pages_lose_and_repeat_nothing() {
    let short = |n: usize| json!({"id": n, "text": "\"가\n".repeat(200)});
    let long = json!({"id": 0, "text": "\\\"\u{1}가".repeat(9000)});
    for whole in [
        json!({"url": null, "a": [], "b": []}),
        json!({"kept": {"x": [1, 2]}, "a": (0..90).map(short).collect::<Vec<_>>(), "b": [1, 2]}),
        json!({"a": [short(1), long, short(2)], "b": [long]}),
    ] {
        assert_eq!(read_all(&whole), whole);
    }
    let small = object(json!({"a": [1, 2]}));
    let past = paged(small.clone(), Page { offset: 2, part: 0 }).expect("page");
    assert_eq!(past, json!({"a": []}));
    // Behind the end of the entry, as after a change of it.
    assert_eq!(
        paged(small, Page { offset: 0, part: 9 }),
        Err(Fault::Invalid)
    );
}

#[test]
fn a_page_gets_only_known_local_actions() {
    let local = |body: Value| json!({"op": "local", "body": body});
    for body in [
        json!({"op": "theme", "theme": "dark"}),
        json!({"op": "pane_width", "width": null}),
        json!({"op": "new_chat", "bot_ids": [2, 1]}),
        json!({"op": "chat_model", "model": "", "account_id": 1}),
        json!({"op": "open_settings", "page": "channels", "id": "new", "view": "slack"}),
        json!({"op": "open_settings", "page": "nodes", "id": 3}),
        json!({"op": "open_settings", "page": "ai-accounts"}),
        json!({"op": "open_settings"}),
        json!({"op": "open_browser", "chat_id": 1, "node_id": 2, "bot_id": 3}),
        json!({"op": "chat_model"}),
        json!({"op": "screen_view", "corner": "top-left", "width": null}),
        json!({"op": "draft", "text": "Hello", "chat_id": 1}),
    ] {
        let review = plan(local(body.clone())).review();
        assert_eq!(review["request"]["body"], body);
    }
    for body in [
        json!({"op": "eval", "script": "1"}),
        json!({"op": "theme", "theme": "dark", "url": "/x"}),
        json!({"op": "open_chats", "chat_id": 1}),
        json!({"op": "pane_width"}),
        json!({"op": "open_chat", "chat_id": 0}),
        json!({"op": "open_chat", "chat_id": 9_007_199_254_740_992_i64}),
        json!({"op": "open_chat", "chat_id": 1, "cursor": null}),
        json!({"op": "new_chat", "bot_ids": []}),
        json!({"op": "new_chat", "bot_ids": [1, 1]}),
        json!({"op": "chat_model", "account_id": 1}),
        json!({"op": "open_settings", "id": 3}),
        json!({"op": "open_settings", "page": "nodes", "view": "scopes"}),
        json!({"op": "open_settings", "page": {"offset": 1}}),
        json!({"op": "open_settings", "page": "../x"}),
        json!({"op": "screen_view"}),
        json!({"op": "draft", "text": " \n"}),
        json!({"op": "draft", "text": " /run ls"}),
    ] {
        refuses(local(body));
    }
}

#[test]
fn only_what_the_user_takes_part_in_is_personal() {
    for request in [
        json!({"op": "pair_node"}),
        json!({"op": "login", "body": {"account_id": 1, "action": "start"}}),
        json!({"op": "login", "body": {"account_id": 1, "action": "poll"}}),
        json!({"op": "login", "credentials": true, "body": {"account_id": 1, "action": "submit"}}),
        json!({"op": "change_mcp_oauth", "body": {"op": "start", "id": "a"}}),
        json!({"op": "change_integrations",
            "body": {"op": "start", "profile_id": "p", "app": "gmail"}}),
        json!({"op": "change_integrations",
            "body": {"op": "add_profile", "provider": "composio", "name": "P"}}),
        json!({"op": "change_integrations", "body": {"op": "replace_key", "id": "p"}}),
        channels(json!({"op": "save", "config": {"name": "A", "provider": "slack"}})),
        json!({"op": "change_channels", "credentials": true, "body": {"op": "patch", "id": "a",
            "revision": 1, "config": {"provider": "discord"}}}),
        json!({"op": "local", "body": {"op": "open_chats"}}),
    ] {
        assert!(plan(request.clone()).personal(), "{request}");
    }
    for request in [
        json!({"op": "create_bot", "body": {"name": "A"}}),
        json!({"op": "delete_bot", "body": {"bot_id": 1}}),
        json!({"op": "node_scopes", "id": 1, "body": {"scopes": 1}}),
        json!({"op": "node_name", "id": 1, "body": {"name": "A"}}),
        json!({"op": "revoke_device", "id": 1}),
        json!({"op": "chat", "body": {"op": "organize"}}),
        json!({"op": "cancel_turn", "body": {"session_id": 1, "turn": 1}}),
        json!({"op": "schedules", "body": {"op": "cancel", "session_id": 1, "id": 1}}),
        json!({"op": "add_account", "body": {"provider": "codex", "label": "A"}}),
        json!({"op": "rename_account", "body": {"account_id": 1, "label": "A"}}),
        json!({"op": "remove_account", "body": {"account_id": 1}}),
        json!({"op": "login", "body": {"account_id": 1, "action": "cancel"}}),
        json!({"op": "login", "body": {"account_id": 1, "action": "check"}}),
        json!({"op": "set_ai", "body": {}}),
        json!({"op": "set_image_accounts", "body": {}}),
        json!({"op": "set_helper", "body": {}}),
        json!({"op": "set_approvals", "body": {}}),
        json!({"op": "set_learning", "body": {}}),
        json!({"op": "set_telemetry", "body": {"enabled": false}}),
        json!({"op": "change_mcp", "body": {"op": "update", "id": "a", "name": "A",
            "url": "https://mcp.example.com/mcp"}}),
        json!({"op": "change_mcp", "body": {"op": "remove", "id": "a"}}),
        json!({"op": "change_mcp_oauth", "body": {"op": "cancel", "id": "a"}}),
        json!({"op": "change_mcp_oauth", "body": {"op": "disconnect", "id": "a"}}),
        json!({"op": "change_integrations", "body": {"op": "finish", "attempt": "a"}}),
        json!({"op": "change_integrations", "body": {"op": "disconnect", "id": "a"}}),
        channels(json!({"op": "save", "id": "a", "revision": 1,
            "config": {"provider": "slack"}})),
        channels(json!({"op": "patch", "id": "a", "revision": 1, "config": {"rate": 1}})),
        channels(json!({"op": "remove", "id": "a", "revision": 1})),
        json!({"op": "connected_apps", "body": {"op": "send", "bot_id": 1}}),
    ] {
        assert!(!plan(request.clone()).personal(), "{request}");
    }
}

#[test]
fn a_label_tells_what_changes_but_nothing_private() {
    let label = |request| plan(request).label();
    assert_eq!(label(json!({"op": "bots"})), "/manage bots");
    assert_eq!(
        label(json!({"op": "history", "body": {"session_id": 1, "after": 0}})),
        "/manage history"
    );
    assert_eq!(
        label(json!({"op": "node_scopes", "id": 4, "body": {"scopes": 17, "bot_ids": null}})),
        format!(
            "/manage node_scopes {}",
            json!({"id": 4, "scopes": 17, "bot_ids": null})
        )
    );
    let images = json!({"bot_id": 1, "images": {"mode": "chosen", "accounts": [5, 3]}});
    assert_eq!(
        label(json!({"op": "set_image_accounts", "body": images})),
        format!("/manage set_image_accounts {images}")
    );
    let config = json!({"name": "Team", "provider": "discord", "rate": 3, "rooms": ["100"],
        "instructions": "Dana is on leave", "rules": {"reply": "thread", "keywords": ["raise"]}});
    let shown = json!({"name": "Team", "provider": "discord", "rate": 3, "rooms": ["…"],
        "instructions": "…", "rules": {"reply": "thread", "keywords": ["…"]}});
    let patch = |config| json!({"op": "patch", "id": "a", "revision": 2, "config": config});
    assert_eq!(
        label(channels(patch(config))),
        format!("/manage change_channels {}", patch(shown))
    );
    assert_eq!(
        label(json!({"op": "connected_apps",
            "body": {"op": "send", "bot_id": 1, "grant_id": 2, "text": "See you at 9"}})),
        format!(
            "/manage connected_apps {}",
            json!({"op": "send", "bot_id": 1, "grant_id": 2, "text": "…"})
        )
    );
    // Too long to keep whole.
    let bots: Vec<i64> = (0..5000).collect();
    assert_eq!(
        label(json!({"op": "change_mcp", "body": {"op": "assign", "id": "a", "bot_ids": bots}})),
        format!("/manage change_mcp {}", json!({"op": "assign", "id": "a"}))
    );
}
