use serde_json::json;

use super::*;

const ITEM: &str = "AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE";
const ORIGIN: &str = "https://example.com";
const OUTPUT: &[u8] = br#"[{
    "id":"{aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee}",
    "modificationDatetime":"1730000010", "title":"Work",
    "url":"https://EXAMPLE.com:443/account?private-query",
    "login":"private-user", "email":"private-email", "secondaryLogin":"private-second",
    "password":"private-\"password\"\n", "note":"private-note",
    "otpSecret":"private-seed", "otpUrl":"otpauth://totp/private",
    "reference":"dl://private/otpSecret"
}]"#;

fn logins() -> Browse {
    Browse::Logins {
        origin: ORIGIN.into(),
    }
}

fn other_logins() -> Browse {
    Browse::OtherLogins {
        origin: ORIGIN.into(),
        query: None,
    }
}

fn fields() -> Browse {
    Browse::Fields {
        vault: DASHLANE.into(),
        item: ITEM.into(),
    }
}

#[test]
fn full_credentials_are_projected_to_metadata_only() {
    let items = Browse::Items {
        vault: DASHLANE.into(),
    };
    for (query, expected) in [
        (Browse::Test, json!([])),
        (
            Browse::Vaults,
            json!([{"id":"dashlane","label":"Dashlane"}]),
        ),
        (items, json!([{"id":ITEM,"label":"Work"}])),
        (other_logins(), json!([])),
        (
            logins(),
            json!([{"id":format!("dashlane/{ITEM}/1730000010"),"label":"Work"}]),
        ),
        (
            fields(),
            json!([
                {"id":"username","label":"Username","kind":"text","reference":format!("dl://{ITEM}/login")},
                {"id":"password","label":"Password","kind":"password","reference":format!("dl://{ITEM}/password")},
                {"id":"otp","label":"One-time password","kind":"otp","reference":format!("dl://{ITEM}/otp")}
            ]),
        ),
    ] {
        let listing = project(&query, OUTPUT).expect("valid vendor output");
        assert_eq!(
            serde_json::to_value(listing.entries).expect("rows"),
            expected
        );
    }
    let read = |field| selected(ITEM, OUTPUT)?.value(field);
    assert_eq!(read("password").as_deref(), Some("private-\"password\"\n"));
    assert_eq!(read("login").as_deref(), Some("private-user"));
    for key in [
        "email",
        "otp",
        "otpUrl",
        "otpSecret",
        "note",
        "secondaryLogin",
    ] {
        assert!(read(key).is_none());
    }
}

#[test]
fn only_populated_fields_are_offered_with_email_as_fallback() {
    let bytes = serde_json::to_vec(&json!([{
        "id":ITEM, "login":"", "password":"", "email":"private-email",
        "otpUrl":"otpauth://totp/private", "secondaryLogin":"private-second"
    }]))
    .expect("fixture");
    let result = project(&fields(), &bytes).expect("fields");
    assert_eq!(result.entries.len(), 2);
    let username = &result.entries[0];
    assert_eq!(username.id, "username");
    assert_eq!(username.kind.as_deref(), Some("email"));
    assert_eq!(username.reference, Some(format!("dl://{ITEM}/email")));
    assert_eq!(result.entries[1].id, "otp");
    assert!(!result.contains("private"));
    let selected = selected(ITEM, &bytes).expect("one credential");
    assert_eq!(selected.value("email").as_deref(), Some("private-email"));
}

#[test]
fn a_login_for_http_is_not_one_for_https() {
    for (url, origin, expected) in [
        ("http://example.com/login", "http://example.com", true),
        ("http://example.com/login", ORIGIN, false),
        ("https://example.com/login", "http://example.com", false),
        ("example.com", "http://example.com", false),
    ] {
        let data = json!([{"id":ITEM,"url":url,"modificationDatetime":"1"}]);
        let logins = Browse::Logins {
            origin: origin.into(),
        };
        let result = project(&logins, data.to_string().as_bytes()).expect("valid rows");
        assert_eq!(!result.entries.is_empty(), expected, "{url} on {origin}");
    }
}

#[test]
fn login_uses_only_the_exact_site_and_never_falls_back_to_account_data() {
    for url in [
        "example.com",
        "http://example.com/",
        "https://sub.example.com/",
        "https://example.com:444/",
        "https://example.com@other.example/",
        "https://user@example.com/",
        "https://example.com\\@other.example/",
        "https:///example.com/",
    ] {
        let data = json!([{"id":ITEM,"url":url,"modificationDatetime":"1"}]);
        let result = project(&logins(), data.to_string().as_bytes()).expect("valid rows");
        assert!(result.entries.is_empty());
    }
    for title in [None, Some(""), Some("bad\nlabel"), Some("https://private")] {
        let mut data = json!([{
            "id":ITEM,"url":ORIGIN,"modificationDatetime":"1","login":"private-user"
        }]);
        if let Some(title) = title {
            data[0]["title"] = json!(title);
        }
        let result = project(&logins(), data.to_string().as_bytes()).expect("valid rows");
        assert_eq!(result.entries[0].label, "Untitled login");
    }
}

#[test]
fn other_logins_include_missing_sites_but_not_exact_or_inactive_credentials() {
    let mut data: serde_json::Value = serde_json::from_slice(OUTPUT).expect("fixture");
    let project_rows = |rows: &serde_json::Value| {
        let bytes = serde_json::to_vec(rows).expect("fixture");
        let list = project(&other_logins(), &bytes).expect("valid metadata");
        json!(list.entries)
    };
    let expected = json!([{"id":format!("dashlane/{ITEM}/1730000010"),"label":"Work"}]);
    data[0].as_object_mut().expect("login").remove("url");
    assert_eq!(project_rows(&data), expected);
    for url in [
        "",
        "example.com",
        "http://example.com",
        "https://example.com:8443/?private",
    ] {
        data[0]["url"] = json!(url);
        assert_eq!(project_rows(&data), expected);
    }
    for status in ["ACCOUNT_VERIFIED", "ACCOUNT_NOT_VERIFIED"] {
        data[0]["status"] = json!(status);
        assert_eq!(project_rows(&data), expected);
    }
    for status in ["ACCOUNT_INVALID", "DISABLED", "UNKNOWN"] {
        data[0]["status"] = json!(status);
        assert_eq!(project_rows(&data), json!([]));
    }
}

#[test]
fn identifiers_versions_and_single_result_are_not_inferred() {
    for version in ["", "0", "+1", "01", "1/2", "18446744073709551616"] {
        let data = json!([{"id":ITEM,"url":ORIGIN,"modificationDatetime":version}]);
        assert!(project(&logins(), data.to_string().as_bytes()).is_none());
        let data = json!([{"id":ITEM,"modificationDatetime":version}]);
        assert!(project(&other_logins(), data.to_string().as_bytes()).is_none());
    }
    let duplicate = json!([
        {"id":ITEM,"url":ORIGIN,"modificationDatetime":"1"},
        {"id":format!("{{{}}}", ITEM.to_ascii_lowercase()),"url":"https://other.example","modificationDatetime":"2"}
    ]);
    assert!(project(&logins(), duplicate.to_string().as_bytes()).is_none());
    assert!(project(&other_logins(), duplicate.to_string().as_bytes()).is_none());
    for data in [
        duplicate,
        json!([]),
        json!([[ITEM, "private-password"]]),
        json!([{"id":"AAAAAAAA-BBBB-CCCC-DDDD-FFFFFFFFFFFF"}]),
        json!([{"id":format!("x{ITEM}")}]),
        json!([{"id":format!("{{{ITEM}")}]),
        json!([{"id":ITEM,"password":null}]),
        json!([{"id":ITEM,"otpSecret":true}]),
    ] {
        let bytes = data.to_string();
        assert!(selected(ITEM, bytes.as_bytes()).is_none());
        assert!(project(&fields(), bytes.as_bytes()).is_none());
    }
}

#[test]
fn only_the_known_headless_warning_may_precede_json_or_console_code() {
    let warning = "\x1b[33mwarn: \x1b[0mUnable to reach OS keychain because of error: \"Operation not permitted\", so its use has been disabled. To retry using it, please execute `dcli configure save-master-password true`. Until then, you will have to retype your master password each time you run the CLI.\n";
    let data = [warning.as_bytes(), OUTPUT].concat();
    assert!(project(&fields(), &data).is_some());
    let otp = format!("{warning}001234\n");
    assert_eq!(code(otp.as_bytes()).as_deref(), Some("001234"));
    assert_eq!(code(b"00012345\n").as_deref(), Some("00012345"));
    for payload in [
        "warn: error\n123456\n",
        "123456\n123456\n",
        "123456\n\n",
        "123456789",
        "12345",
        "12345x",
        "otpauth://totp/private",
        "[{}]",
    ] {
        assert!(code(payload.as_bytes()).is_none());
    }
    assert!(project(&Browse::Test, b"unexpected\n[]").is_none());
    assert!(project(&Browse::Test, b"[]\n[]").is_none());
}
