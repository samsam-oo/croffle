use serde_json::{Value, json};

use super::*;
use crate::browse::project;

const VAULT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
const ITEM: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";
const OTHER: &str = "cccccccccccccccccccccccccc";
const ORIGIN: &str = "https://example.com";

fn items() -> Browse {
    Browse::Items {
        vault: VAULT.into(),
    }
}

fn logins() -> Browse {
    Browse::Logins {
        origin: ORIGIN.into(),
    }
}

fn login() -> Value {
    json!({
        "id":ITEM,"vault":{"id":VAULT,"name":"private vault"},"title":"Example",
        "category":"LOGIN","version":7,"additional_information":"private summary",
        "urls":[{"href":"https://example.com/path?secret=private"}]
    })
}

fn field() -> Value {
    json!({
        "id":"username","purpose":"USERNAME","type":"STRING","label":"User",
        "reference":"op://private/item/username","value":"사용자@example.org"
    })
}

#[test]
fn inline_only_projects_the_builtin_username_on_logins() {
    let mut row = login();
    row["fields"] = json!([
        {"id":"password","type":"CONCEALED","purpose":"PASSWORD","value":"private"},
        {"id":"notesPlain","type":"STRING","purpose":"NOTES","value":"private"},
        {"id":"otp","type":"OTP","totp":"private","value":"private"},
        {"id":"custom","label":"username","type":"STRING","value":"private"},
        field()
    ]);
    let bytes = serde_json::to_vec(&[&row]).expect("fixture");
    let (list, pending) = project(&items(), &bytes).expect("items");
    assert!(pending.is_empty());
    assert!(list.contains("사용자"));
    assert_eq!(
        json!(list),
        json!({"entries":[{
            "id":ITEM,"label":"Example","version":7,"website_editable":true,
            "username":"사용자@example.org"
        }]})
    );
    let (list, pending) = project(&logins(), &bytes).expect("logins");
    assert!(pending.is_empty());
    assert_eq!(
        json!(list),
        json!({"entries":[{
            "id":format!("{VAULT}/{ITEM}/7"),"label":"Example","username":"사용자@example.org"
        }]})
    );
    for category in ["PASSWORD", "DATABASE", "DOCUMENT", "SSH_KEY", "UNKNOWN"] {
        row["category"] = json!(category);
        let (list, pending) = project(&items(), json!([row]).to_string().as_bytes()).expect("item");
        assert!(pending.is_empty());
        assert!(list.entries[0].username.is_none());
        assert_eq!(
            list.entries[0].version.is_some(),
            matches!(category, "PASSWORD" | "DATABASE")
        );
        assert_eq!(
            list.entries[0].website_editable.is_some(),
            category == "PASSWORD"
        );
    }
}

#[test]
fn ambiguous_custom_and_hidden_fields_cannot_become_usernames() {
    let mut row = login();
    let mut reject = |fields| {
        row["fields"] = fields;
        let (list, pending) = project(&items(), json!([row]).to_string().as_bytes()).expect("item");
        assert!(pending.is_empty());
        assert!(list.entries[0].username.is_none());
    };
    for (key, bad) in [
        ("id", json!("other")),
        ("purpose", json!("PASSWORD")),
        ("purpose", json!(null)),
        ("type", json!("CONCEALED")),
        ("type", json!("OTP")),
        ("section", json!({"id":"custom"})),
        ("section", json!(null)),
        ("hidden", json!(true)),
        ("password_details", json!({})),
        ("value", json!(["private"])),
        ("value", json!("op://v/i/f")),
        ("value", json!("ops_private")),
        ("value", json!("name\nprivate")),
    ] {
        let mut candidate = field();
        candidate[key] = bad;
        reject(json!([candidate]));
    }
    reject(json!([{"id":"username","type":"STRING","value":"private"}]));
    reject(json!([field(), field()]));
    reject(json!([field(),{"id":"password","purpose":"USERNAME"}]));
    reject(json!([field(),{"id":"USERNAME","type":"CONCEALED"}]));
    reject(json!([["username", "STRING", "USERNAME", "private"]]));
    let duplicate = r#"[{"id":"username","type":"STRING","purpose":"USERNAME","value":"private","value":"other"}]"#;
    assert!(canonical(serde_json::from_str(duplicate).expect("fields")).is_none());
}

#[test]
fn bulk_get_uses_only_selected_login_ids_and_binds_results_by_version() {
    let first = login();
    let mut second = login();
    second["id"] = json!(OTHER);
    second["vault"]["id"] = json!(OTHER);
    let mut unrelated = login();
    unrelated["id"] = json!(VAULT);
    unrelated["urls"] = json!([{"href":"https://elsewhere.example"}]);
    let bytes = serde_json::to_vec(&[&first, &unrelated, &second]).expect("fixture");
    let (mut list, pending) = project(&logins(), &bytes).expect("logins");
    assert_eq!(
        json!(pending.0),
        json!([
            {"id":ITEM,"vault":{"id":VAULT}},
            {"id":OTHER,"vault":{"id":OTHER}}
        ])
    );
    assert!(!json!(list).to_string().contains("private"));
    let mut details = first;
    details["fields"] = json!([field()]);
    second["fields"] = json!([field()]);
    second["fields"][0]["value"] = json!("another");
    let stream = format!("{second}\n{details}\n");
    Pending::apply(&pending.0, &mut list, stream.as_bytes()).expect("bulk");
    assert_eq!(
        list.entries[0].username.as_deref(),
        Some("사용자@example.org")
    );
    assert_eq!(list.entries[1].username.as_deref(), Some("another"));
    assert!(!json!(list).to_string().contains("private"));

    let others = Browse::OtherLogins {
        origin: ORIGIN.into(),
    };
    let (list, pending) = project(&others, &bytes).expect("other logins");
    assert_eq!(json!(pending.0), json!([{"id":VAULT,"vault":{"id":VAULT}}]));
    assert_eq!(
        json!(list),
        json!({"entries":[{"id":format!("{VAULT}/{VAULT}/7"),"label":"Example"}]})
    );

    unrelated["id"] = json!(ITEM);
    unrelated["version"] = json!(8);
    let duplicate = serde_json::to_vec(&[details, unrelated]).expect("fixture");
    for query in [logins(), others] {
        assert!(project(&query, &duplicate).is_none());
    }
}

#[test]
fn malformed_stale_or_ambiguous_enrichment_keeps_the_original_listing() {
    let mut details = login();
    details["fields"] = json!([field()]);
    let reject = |bytes: &[u8]| {
        let (mut list, pending) =
            project(&items(), json!([login()]).to_string().as_bytes()).expect("items");
        assert!(Pending::apply(&pending.0, &mut list, bytes).is_none());
        assert_eq!(
            json!(list),
            json!({"entries":[{
                "id":ITEM,"label":"Example","version":7,"website_editable":true
            }]})
        );
    };
    for (key, bad) in [
        ("id", json!(OTHER)),
        ("vault", json!({"id":OTHER})),
        ("vault", json!([VAULT])),
        ("version", json!(8)),
        ("version", json!(null)),
        ("category", json!("PASSWORD")),
        ("state", json!("ARCHIVED")),
    ] {
        let mut wrong = details.clone();
        wrong[key] = bad;
        reject(json!([wrong]).to_string().as_bytes());
    }
    reject(json!([details, details]).to_string().as_bytes());
    reject(format!("{details}diagnostics").as_bytes());
}

#[test]
fn bulk_is_batched_and_never_selects_inactive_or_unversioned_items() {
    let mut archived = login();
    archived["state"] = json!("ARCHIVED");
    let mut unknown = login();
    unknown["id"] = json!(OTHER);
    unknown.as_object_mut().expect("item").remove("version");
    let mut rows = vec![archived, unknown];
    for number in 0..=BATCH_SIZE {
        let mut row = login();
        row["id"] = json!(format!("{number:026}"));
        rows.push(row);
    }
    let (mut list, pending) =
        project(&items(), &serde_json::to_vec(&rows).expect("rows")).expect("items");
    assert_eq!(list.entries.len(), rows.len());
    assert_eq!(pending.0.len(), BATCH_SIZE + 1);
    assert!(pending.0.iter().all(|target| target.index >= 2));
    assert!(list.entries[..2].iter().all(|row| row.version.is_none()));

    let (first, last) = pending.0.split_at(BATCH_SIZE);
    rows[2]["fields"] = json!([field()]);
    let bytes = serde_json::to_vec(&rows[2]).expect("first details");
    Pending::apply(first, &mut list, &bytes).expect("first batch");
    assert!(Pending::apply(last, &mut list, &bytes).is_none());
    assert!(list.entries[2].username.is_some());
    assert_eq!(list.entries[BATCH_SIZE + 2].label, "Example");
    rows[BATCH_SIZE + 2]["fields"] = json!([field()]);
    let bytes = serde_json::to_vec(&rows[BATCH_SIZE + 2]).expect("last details");
    Pending::apply(last, &mut list, &bytes).expect("last batch");
    assert!(list.entries[BATCH_SIZE + 2].username.is_some());
}

#[cfg(unix)]
#[tokio::test]
async fn later_logins_still_get_names_when_an_earlier_batch_fails() {
    use std::os::unix::fs::PermissionsExt as _;

    let mut rows = Vec::new();
    for number in 0..BATCH_SIZE {
        let mut row = login();
        row["id"] = json!(format!("{number:026}"));
        rows.push(row);
    }
    rows.push(login());
    let (mut list, pending) =
        project(&items(), &serde_json::to_vec(&rows).expect("rows")).expect("items");
    let dir = tempfile::tempdir().expect("fixture");
    let program = dir.path().join("op");
    let mut details = login();
    details["fields"] = json!([field()]);
    let selector = json!([{"id":ITEM,"vault":{"id":VAULT}}]);
    let script =
        format!("#!/bin/sh\n[ \"$(cat)\" = '{selector}' ] || exit 1\nprintf '%s' '{details}'\n");
    std::fs::write(&program, script).expect("write fixture");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).expect("chmod");
    let config = Config::from([("token".into(), "fixture".into())]);
    pending
        .enrich(&program, &config, &mut list)
        .await
        .expect("bulk");
    assert_eq!(list.entries[0].label, "Example");
    assert!(list.entries[0].username.is_none());
    assert_eq!(
        list.entries[BATCH_SIZE].username.as_deref(),
        Some("사용자@example.org")
    );
}
