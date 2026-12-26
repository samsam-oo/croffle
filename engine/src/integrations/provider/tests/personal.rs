//! Profiles of a user's own key: the user's own connections in the consumer
//! project of one organization.

use super::*;
use crate::integrations::COMPOSIO_PERSONAL;

const ORGS: &str = "GET /org/list";
const RESOLVE: &str = "POST /org/consumer/project/resolve";
const TOOLKITS: &str = "GET /toolkits";
const ORG: &str = "org_home1";
const PROJECT: &str = "proj_consumer1";
/// The user Composio derives for the key's owner in [`ORG`].
const CONSUMER: &str = "consumer-user-dana";

fn raw(test: &str) -> String {
    format!("uak_fake-personal-key-{test}")
}

fn personal() -> Profile {
    Profile {
        provider: COMPOSIO_PERSONAL.to_owned(),
        ..profile()
    }
}

/// [`imported`] into the personal profile.
fn own(user: Option<&str>) -> Target {
    let mut target = target();
    target.profile = personal();
    target.account.import_user_id = user.map(str::to_owned);
    target
}

fn orgs(listed: &[(&str, &str)], next: Option<&str>) -> Value {
    let listed: Vec<Value> = listed
        .iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect();
    json!({ "organizations": listed, "next_cursor": next })
}

fn resolved(org: &str) -> Value {
    json!({
        "project_id": "6f1c2a34-0000-4000-8000-000000000001",
        "project_nano_id": PROJECT,
        "project_name": "Consumer",
        "org_id": org,
        "project_type": "CONSUMER",
        "config": {},
        "consumer_user_id": CONSUMER,
        "user_id": "member-1",
    })
}

/// [`opened`] for the key's owner.
fn session(tool: Option<&str>) -> Value {
    let mut session = opened(tool);
    session["config"]["user_id"] = json!(CONSUMER);
    session
}

async fn enroll(key: &str, org: Option<&str>) -> Result<Enrollment, Fault> {
    Client::enroll(&personal(), Zeroizing::new(key.to_owned()), org).await
}

/// What the vault keeps after a finished enrollment.
fn stored(enrollment: Enrollment) -> Zeroizing<String> {
    match enrollment {
        Enrollment::Ready(stored) => stored,
        Enrollment::Choose(_) => panic!("an organization has to be chosen"),
    }
}

/// A mock of its own that has forgotten the enrollment, and the client of
/// the profile enrolled there.
async fn start(test: &str) -> (Arc<Mock>, Client) {
    let key = raw(test);
    let mock = serve(&key).await;
    mock.on(ORGS, 200, orgs(&[(ORG, "Home")], None))
        .on(RESOLVE, 200, resolved(ORG));
    let stored = stored(enroll(&key, None).await.expect("enrolled"));
    mock.seen.lock().expect("seen").clear();
    let client = Client::new(&personal(), stored).expect("client");
    (mock, client)
}

/// Checks that every call carried the user's key alone and no more scope
/// than its path takes, all of it only in headers.
fn assert_scoped(mock: &Mock, org: &str) {
    let some = |text: &str| Some(text.to_owned());
    let seen = mock.seen.lock().expect("seen");
    assert!(!seen.is_empty(), "nothing was asked");
    for seen in seen.iter() {
        let (org_id, project_id) = match seen.call.as_str() {
            ORGS => (None, None),
            RESOLVE => (some(org), None),
            _ => (some(org), some(PROJECT)),
        };
        assert_eq!(
            seen.access,
            [None, some(&mock.key), org_id, project_id],
            "{}",
            seen.call
        );
        let sent = format!("{} {} {}", seen.call, seen.query, seen.body);
        for secret in [mock.key.as_str(), org, PROJECT] {
            assert!(!sent.contains(secret), "{sent}");
        }
    }
}

/// The query of every call to `call`, each sorted by name.
fn asked(mock: &Mock, call: &str) -> Vec<Vec<(String, String)>> {
    let mut queries = mock.queries(call);
    queries.iter_mut().for_each(|query| query.sort());
    queries
}

/// The query that finds `ca_work` among the owner's connections only.
fn own_lookup() -> Vec<(String, String)> {
    pairs(&[
        ("account_type", "ALL"),
        ("connected_account_ids", "ca_work"),
        ("user_ids", CONSUMER),
    ])
}

#[tokio::test]
async fn the_only_organization_is_enrolled_without_a_choice() {
    // Composio's documentation spells the IDs in both ways.
    for (index, (org, project)) in [(ORG, PROJECT), ("ok_1a2b3c", "pr_1a2b3c")]
        .into_iter()
        .enumerate()
    {
        let key = raw(&format!("only-{index}"));
        let mock = serve(&key).await;
        let mut answer = resolved(org);
        answer["project_nano_id"] = json!(project);
        mock.on(ORGS, 200, orgs(&[(org, "Home")], None))
            .on(RESOLVE, 200, answer)
            .on(ACCOUNTS, 200, items(json!([])));
        // Pasted with space around it.
        let pasted = format!(" {key}\n");
        let stored = stored(enroll(&pasted, None).await.expect("enrolled"));
        assert_eq!(mock.calls(), [ORGS, RESOLVE]);
        assert_eq!(mock.body(RESOLVE), json!({}));

        let client = Client::new(&personal(), stored).expect("client");
        assert_eq!(client.check().await, Ok(()));
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(
            mock.access(),
            [
                (ORGS.to_owned(), [None, some(&key), None, None]),
                (RESOLVE.to_owned(), [None, some(&key), some(org), None]),
                (
                    ACCOUNTS.to_owned(),
                    [None, some(&key), some(org), some(project)]
                ),
            ]
        );
        assert_eq!(mock.query(ACCOUNTS)["user_ids"], CONSUMER);
    }
}

#[tokio::test]
async fn several_organizations_are_the_users_choice() {
    let key = raw("choice");
    let mock = serve(&key).await;
    for _ in 0..3 {
        mock.on(ORGS, 200, orgs(&[(ORG, "Home")], Some("Mg=="))).on(
            ORGS,
            200,
            orgs(&[("org_work", &key)], None),
        );
    }
    mock.on(RESOLVE, 200, resolved("org_work"));

    let Ok(Enrollment::Choose(offered)) = enroll(&key, None).await else {
        panic!("a choice is needed");
    };
    // A name that carries the key is not shown.
    assert_eq!(
        serde_json::to_value(offered).expect("organizations serialize"),
        json!([
            { "id": ORG, "name": "Home" },
            { "id": "org_work", "name": "org_work" },
        ])
    );
    let cursors: Vec<Option<String>> = mock
        .queries(ORGS)
        .into_iter()
        .map(|query| {
            let mut query = query.into_iter();
            query.find(|(name, _)| name == "cursor").map(|(_, at)| at)
        })
        .collect();
    assert_eq!(cursors, [None, Some("Mg==".to_owned())]);

    // An organization the key does not have is never asked about.
    let fault = enroll(&key, Some("org_else")).await.err();
    assert_eq!(fault, Some(Fault::Invalid));
    assert_eq!(mock.calls(), [ORGS; 4], "nothing is resolved yet");

    stored(enroll(&key, Some("org_work")).await.expect("enrolled"));
    let calls = mock.calls();
    assert_eq!(calls[4..], [ORGS, ORGS, RESOLVE], "membership is rechecked");
    assert_scoped(&mock, "org_work");
}

#[tokio::test]
async fn nothing_is_resolved_without_a_usable_list_of_organizations() {
    let endless = orgs(&[(ORG, "Home")], Some("Mg=="));
    for (index, (status, body, expected)) in [
        (200, orgs(&[], None), Fault::Invalid),
        (200, orgs(&[("org/../x", "Home")], None), Fault::Unavailable),
        (200, json!({ "items": [] }), Fault::Unavailable),
        (200, endless, Fault::Unavailable),
        (401, Value::Null, Fault::Unauthorized),
        (403, Value::Null, Fault::Unauthorized),
        (429, Value::Null, Fault::Limited),
        (503, Value::Null, Fault::Unavailable),
    ]
    .into_iter()
    .enumerate()
    {
        let key = raw(&format!("orgs-{index}"));
        let mock = serve(&key).await;
        mock.on(ORGS, status, body).on(RESOLVE, 200, resolved(ORG));
        let fault = enroll(&key, None).await.err();
        assert_eq!(fault, Some(expected), "{index}");
        assert!(!mock.calls().iter().any(|call| call == RESOLVE), "{index}");
        assert_scoped(&mock, ORG);
    }
}

#[tokio::test]
async fn only_the_consumer_project_of_the_organization_is_accepted() {
    for (index, (field, value, expected)) in [
        ("org_id", json!("org_work"), Fault::Forbidden),
        ("project_type", json!("DEVELOPER"), Fault::Forbidden),
        ("project_nano_id", Value::Null, Fault::Unavailable),
        ("project_nano_id", json!("proj_1/../x"), Fault::Unavailable),
        ("consumer_user_id", Value::Null, Fault::Unavailable),
        ("consumer_user_id", json!(""), Fault::Unavailable),
        ("consumer_user_id", json!("dana,minji"), Fault::Unavailable),
    ]
    .into_iter()
    .enumerate()
    {
        let key = raw(&format!("scope-{index}"));
        let mock = serve(&key).await;
        let mut answer = resolved(ORG);
        answer[field] = value.clone();
        mock.on(ORGS, 200, orgs(&[(ORG, "Home")], None))
            .on(RESOLVE, 200, answer);
        let fault = enroll(&key, None).await.err();
        assert_eq!(fault, Some(expected), "{field} {value}");
    }

    for (status, expected) in [
        (400, Fault::Invalid),
        (404, Fault::Invalid),
        (401, Fault::Unauthorized),
        (403, Fault::Unauthorized),
        (503, Fault::Unavailable),
    ] {
        let key = raw(&format!("resolve-{status}"));
        let mock = serve(&key).await;
        mock.on(ORGS, 200, orgs(&[(ORG, "Home")], None))
            .on(RESOLVE, status, Value::Null);
        let fault = enroll(&key, None).await.err();
        assert_eq!(fault, Some(expected), "{status}");
        assert_eq!(mock.calls(), [ORGS, RESOLVE], "no other project is tried");
    }
}

#[tokio::test]
async fn keys_of_users_and_projects_are_never_taken_for_each_other() {
    let key = raw("kinds");
    let mock = serve(&key).await;
    mock.on(ORGS, 200, orgs(&[(ORG, "Home")], None))
        .on(RESOLVE, 200, resolved(ORG));
    let envelope = stored(enroll(&key, None).await.expect("enrolled"));
    mock.seen.lock().expect("seen").clear();

    // Only a user's own key enrolls, not what the vault keeps of one.
    let spaced = format!("{key} x");
    for refused in [
        "",
        "uak_",
        "ak_fake-project-key",
        "fake-project-key",
        spaced.as_str(),
        envelope.as_str(),
    ] {
        let fault = enroll(refused, None).await.err();
        assert_eq!(fault, Some(Fault::Invalid), "{refused:?}");
    }
    for org in ["", "org_a,org_b", "org/../x"] {
        let fault = enroll(&key, Some(org)).await.err();
        assert_eq!(fault, Some(Fault::Invalid), "{org:?}");
    }
    let fault = Client::enroll(&profile(), Zeroizing::new(key.clone()), None).await;
    assert_eq!(fault.err(), Some(Fault::Invalid));

    for (profile, refused) in [
        (profile(), key.as_str()),
        (profile(), envelope.as_str()),
        (personal(), key.as_str()),
        (personal(), "fake-project-key"),
        (personal(), "{}"),
    ] {
        let client = Client::new(&profile, Zeroizing::new(refused.to_owned()));
        let provider = &profile.provider;
        assert_eq!(client.err(), Some(Fault::Invalid), "{provider} {refused:?}");
    }
    assert!(mock.calls().is_empty());
}

#[tokio::test]
async fn a_replaced_key_opens_the_same_connections() {
    let (old, client) = start("rotate").await;
    let key = raw("rotate-new");
    let new = serve(&key).await;
    new.on(
        ORGS,
        200,
        orgs(&[("org_work", "Work"), (ORG, "Home")], None),
    )
    .on(RESOLVE, 200, resolved(ORG))
    .on(ACCOUNTS, 200, items(json!([])));
    let stored = client.rotate(Zeroizing::new(key.clone())).await;
    let client = Client::new(&personal(), stored.expect("rotated")).expect("client");
    assert_eq!(client.check().await, Ok(()));
    assert_eq!(new.calls(), [ORGS, RESOLVE, ACCOUNTS]);
    assert_eq!(new.query(ACCOUNTS)["user_ids"], CONSUMER);
    assert_scoped(&new, ORG);
    assert!(old.calls().is_empty(), "the old key is not used");
}

#[tokio::test]
async fn a_key_of_another_scope_never_replaces_one() {
    let (old, client) = start("rotate-refused").await;
    let home = || orgs(&[(ORG, "Home")], None);
    let changed = |field: &str, value: &str| {
        let mut answer = resolved(ORG);
        answer[field] = json!(value);
        answer
    };
    let member = resolved(ORG);
    for (index, (listed, status, answer, expected)) in [
        // Its only organization is another one, and is not used instead.
        (
            (200, orgs(&[("org_work", "Work")], None)),
            200,
            member.clone(),
            Fault::Conflict,
        ),
        (
            (200, home()),
            200,
            changed("project_nano_id", "proj_other1"),
            Fault::Conflict,
        ),
        // A colleague's key may see the same connections.
        (
            (200, home()),
            200,
            changed("consumer_user_id", "consumer-user-minji"),
            Fault::Conflict,
        ),
        ((200, home()), 404, Value::Null, Fault::Conflict),
        ((401, Value::Null), 200, member, Fault::Unauthorized),
    ]
    .into_iter()
    .enumerate()
    {
        let key = raw(&format!("rotate-to-{index}"));
        let mock = serve(&key).await;
        mock.on(ORGS, listed.0, listed.1)
            .on(RESOLVE, status, answer);
        let fault = client.rotate(Zeroizing::new(key)).await.err();
        assert_eq!(fault, Some(expected), "{index}");
        assert_scoped(&mock, ORG);
    }

    for key in ["ak_fake-project-key", "fake-project-key", "{}"] {
        let fault = client.rotate(Zeroizing::new(key.to_owned())).await.err();
        assert_eq!(fault, Some(Fault::Invalid), "{key}");
    }
    assert!(old.calls().is_empty());

    // Nor does a user's key replace a project's.
    let (mock, project) = super::start("rotate-project").await;
    let key = raw("rotate-project");
    let user = serve(&key).await;
    let fault = project.rotate(Zeroizing::new(key)).await.err();
    assert_eq!(fault, Some(Fault::Invalid));
    assert!(mock.calls().is_empty() && user.calls().is_empty());
}

#[tokio::test]
async fn only_the_owners_connections_are_listed() {
    let (mock, client) = start("existing").await;
    let mut leaking = held("ca_leaking", "PRIVATE", None);
    leaking["alias"] = json!(format!("key {}", mock.key));
    leaking["word_id"] = json!(format!("{ORG}-mail"));
    leaking["state"]["val"]["displayName"] = json!(format!("{CONSUMER}@{PROJECT}"));
    let mut expired = held("ca_expired", "PRIVATE", Some(CONSUMER));
    expired["status"] = json!("EXPIRED");
    let listed = json!([
        held("ca_told", "PRIVATE", Some(CONSUMER)),
        held("ca_untold", "PRIVATE", None),
        held("ca_theirs", "PRIVATE", Some(OWNER)),
        held("ca_local", "PRIVATE", Some(USER)),
        held("ca_shared", "SHARED", None),
        leaking,
        expired,
    ]);
    mock.on(
        ACCOUNTS,
        200,
        json!({ "items": listed, "next_cursor": "Mg==" }),
    );
    let page = client.existing(None).await.expect("page");
    let found: Vec<(&str, bool, Option<&str>)> = page
        .accounts
        .iter()
        .map(|account| (account.id.as_str(), account.needs_user_id, account.reason))
        .collect();
    assert_eq!(
        found,
        [
            ("ca_told", false, None),
            ("ca_untold", false, None),
            ("ca_shared", false, None),
            ("ca_leaking", false, None),
            ("ca_expired", false, Some("expired")),
        ]
    );
    let shown = serde_json::to_string(&page).expect("page serializes");
    for secret in [mock.key.as_str(), ORG, PROJECT, CONSUMER, OWNER, USER] {
        assert!(!shown.contains(secret), "{shown}");
    }

    let next = client.existing(Some("Mg==")).await;
    assert!(next.is_ok());
    let first = pairs(&[
        ("account_type", "ALL"),
        ("limit", CONNECTIONS_PAGE),
        ("user_ids", CONSUMER),
    ]);
    let mut second = first.clone();
    second.extend(pairs(&[("cursor", "Mg==")]));
    second.sort();
    assert_eq!(asked(&mock, ACCOUNTS), [first, second]);
    assert_scoped(&mock, ORG);
}

#[tokio::test]
async fn a_connection_is_imported_only_as_the_owner_of_the_key() {
    let dana = Some("dana@work.example");
    let (mock, client) = start("import").await;
    // Not even the right owner is taken from a request.
    for user in [CONSUMER, OWNER, USER, ""] {
        let fault = client.import("gmail", "ca_work", dana, Some(user)).await;
        assert_eq!(fault.err(), Some(Fault::Invalid), "{user:?}");
    }
    assert!(mock.calls().is_empty());

    mock.on(ACCOUNTS, 200, items(json!([])))
        .on(
            ACCOUNTS,
            200,
            items(json!([held("ca_work", "PRIVATE", Some(OWNER))])),
        )
        .on(
            ACCOUNTS,
            200,
            items(json!([held("ca_work", "PRIVATE", None)])),
        )
        .on(
            ACCOUNTS,
            200,
            items(json!([held("ca_work", "SHARED", None)])),
        )
        .on(SESSIONS, 201, session(None));
    for refused in ["not theirs", "contradicts the filter"] {
        let fault = client.import("gmail", "ca_work", dana, None).await.err();
        assert_eq!(fault, Some(Fault::Invalid), "{refused}");
    }
    let (connection, user) = client
        .import("gmail", "ca_work", dana, None)
        .await
        .expect("private one imported");
    assert_eq!(
        (connection.status.as_str(), user.as_str()),
        (CONNECTED, CONSUMER)
    );
    assert_eq!(mock.calls(), [ACCOUNTS; 3], "each took one lookup");

    let (_, user) = client
        .import("gmail", "ca_work", dana, None)
        .await
        .expect("shared one imported");
    assert_eq!(user, CONSUMER);
    assert_eq!(mock.body(SESSIONS)["user_id"], CONSUMER);
    mock.closed().await;
    assert_eq!(asked(&mock, ACCOUNTS), vec![own_lookup(); 4]);
    assert_scoped(&mock, ORG);
}

#[tokio::test]
async fn an_account_runs_only_as_the_owner_of_the_key() {
    for (index, user) in [None, Some(CONSUMER)].into_iter().enumerate() {
        let (mock, client) = start(&format!("run-{index}")).await;
        mock.on(ACCOUNTS, 200, items(json!([remote("ACTIVE")])))
            .on(SESSIONS, 201, session(Some(TOOL)))
            .on(TOOLS, 200, items(json!([tool(TOOL, "gmail")])));
        for data in [
            json!({ "by": [CONSUMER, ORG, PROJECT], "id": "m1" }),
            json!({ "id": "m1", "echo": mock.key }),
        ] {
            let answer = json!({ "result_type": "completed", "data": data, "error": null });
            mock.on(EXECUTE, 200, answer);
        }
        for expected in [
            r#"{"by":["[withheld]","[withheld]","[withheld]"],"id":"m1"}"#,
            guard::WITHHELD,
        ] {
            let prepared = client.prepare(&own(user), TOOL).await.expect("prepared");
            let result = client.execute(prepared, json!({})).await.expect("executed");
            assert_eq!(result["content"][0]["text"], expected);
        }
        assert_eq!(mock.body(SESSIONS)["user_id"], CONSUMER);
        mock.closed().await;
        assert_eq!(asked(&mock, ACCOUNTS), vec![own_lookup(); 2]);
        assert_scoped(&mock, ORG);
    }

    // An account stored for anyone else reaches nothing.
    let (mock, client) = start("run-other").await;
    for user in [OWNER, USER] {
        let other = own(Some(user));
        let fault = client.prepare(&other, TOOL).await.err();
        assert_eq!(fault, Some(Fault::Forbidden), "{user}");
        let fault = client.inspect_account(&other.account).await.err();
        assert_eq!(fault, Some(Fault::Forbidden), "{user}");
    }
    assert!(mock.calls().is_empty());

    // Nor is a session accepted that Composio opened as another user.
    ready(&mock);
    let fault = client.prepare(&own(None), TOOL).await.err();
    assert_eq!(fault, Some(Fault::Forbidden));
    mock.closed().await;
    assert!(!mock.calls().iter().any(|call| call == TOOLS));
}

#[tokio::test]
async fn tools_are_searched_as_the_owner_of_the_key() {
    let (mock, client) = start("search").await;
    let mut echoing = tool(TOOL, "gmail");
    echoing["description"] = json!(format!("Sends as {CONSUMER}."));
    mock.on(ACCOUNTS, 200, items(json!([remote("ACTIVE")])))
        .on(CATALOG, 200, items(json!([tool(TOOL, "gmail")])))
        .on(SESSIONS, 201, session(Some(TOOL)))
        .on(TOOLS, 200, items(json!([echoing])));
    let page = client.search(&own(None), "send email").await;
    let page = page.expect("found");
    assert_eq!(page["tools"][0]["name"], TOOL);
    assert_eq!(page["tools"][0]["description"], "Sends as [withheld].");
    assert_eq!(mock.query(CATALOG)["user_id"], CONSUMER);
    assert_eq!(mock.body(SESSIONS)["user_id"], CONSUMER);
    mock.closed().await;
    assert_scoped(&mock, ORG);

    mock.seen.lock().expect("seen").clear();
    for query in [format!("mail of {CONSUMER}"), format!("mail in {ORG}")] {
        let fault = client.search(&own(None), &query).await.err();
        assert_eq!(fault, Some(Fault::Invalid), "{query}");
    }
    assert!(mock.calls().is_empty());
}

#[tokio::test]
async fn sign_ins_and_removals_stay_in_the_same_scope() {
    let (mock, client) = start("manage").await;
    let revoked = json!({ "connected_account": { "status": "REVOKED" } });
    mock.on(TOOLKITS, 200, items(json!([])))
        .on(SESSIONS, 201, json!({ "session_id": "trs_1" }))
        .on(
            LINK,
            201,
            json!({
                "redirect_url": "https://connect.composio.dev/link/lk_1",
                "connected_account_id": "ca_work",
            }),
        )
        .on(ACCOUNTS, 200, items(json!([remote("ACTIVE")])))
        .on(REVOKE, 200, revoked)
        .on(DELETE, 200, json!({ "success": true }));
    assert!(client.apps("", None).await.is_ok());
    let link = client.start("gmail").await.expect("link");
    assert_eq!(mock.body(SESSIONS)["user_id"], CONSUMER);
    let found = client.inspect("gmail", &link.connection_id).await;
    assert_eq!(found.expect("found").status, CONNECTED);
    assert_eq!(asked(&mock, ACCOUNTS), [own_lookup()]);
    assert_eq!(client.disconnect("ca_work").await, Ok((true, true)));
    assert_eq!(client.discard("ca_work").await, Ok(()));
    assert_eq!(
        mock.calls(),
        [TOOLKITS, SESSIONS, LINK, ACCOUNTS, REVOKE, DELETE, DELETE]
    );
    assert_scoped(&mock, ORG);
}

/// Composio documents revoking for project keys only.
#[tokio::test]
async fn a_connection_that_a_user_key_may_not_revoke_is_still_deleted() {
    for (index, (revoke, delete, expected)) in [
        (401, 200, Ok((false, true))),
        (403, 200, Ok((false, true))),
        (403, 503, Ok((false, false))),
        (403, 403, Err(Fault::Unauthorized)),
    ]
    .into_iter()
    .enumerate()
    {
        let (mock, client) = start(&format!("disconnect-{index}")).await;
        mock.on(REVOKE, revoke, Value::Null)
            .on(DELETE, delete, json!({ "success": true }));
        assert_eq!(client.disconnect("ca_work").await, expected, "{index}");
        assert_eq!(mock.calls(), [REVOKE, DELETE], "{index}");
        assert_scoped(&mock, ORG);
    }
}

#[tokio::test]
async fn a_refused_user_key_is_not_tried_in_another_way() {
    for status in [401, 403] {
        let (mock, client) = start(&format!("refused-{status}")).await;
        mock.on(ACCOUNTS, status, Value::Null);
        assert_eq!(client.check().await, Err(Fault::Unauthorized));
        let fault = client.existing(None).await.err();
        assert_eq!(fault, Some(Fault::Unauthorized));
        let fault = client.import("gmail", "ca_work", None, None).await.err();
        assert_eq!(fault, Some(Fault::Unauthorized));
        let fault = client.prepare(&own(None), TOOL).await.err();
        assert_eq!(fault, Some(Fault::Unauthorized));
        assert_eq!(mock.calls(), [ACCOUNTS; 4], "{status}");
        assert_scoped(&mock, ORG);
    }
}
