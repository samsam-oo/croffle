use super::*;

#[test]
fn only_one_literal_op_reference_can_enter_the_template() {
    for reference in [
        "op://Work/Account ID/password",
        "op://work/app/code/one-time password?attribute=otp",
        "op://v/i/private key?ssh-format=openssh",
    ] {
        assert!(valid_reference("op", reference));
    }
    for reference in [
        "op://$HOME/login/password",
        "op://v/i/f }} {{ op://v/i/g",
        "op://v/i/f\nop://other/i/f",
        "op://v/i/f?attribute=otp&x=2",
        "op://v//f",
        "op://v/i/%7D",
        "op://v/i/a/b/c",
    ] {
        assert!(!valid_reference("op", reference));
    }
}

#[test]
fn no_search_flags_or_path_traversal() {
    let id = "00000000-0000-4000-8000-000000000001";
    assert!(valid_reference("bw", &format!("{id}/totp")));
    assert!(valid_reference("bws", id));
    for bad in [
        "search/password",
        "--help/username",
        "00000000-0000-4000-8000-000000000001/item",
    ] {
        assert!(!valid_reference("bw", bad));
    }
    assert!(!valid_reference("bws", "--server-url"));
    assert!(valid_reference("vault", "kv/team/record#field"));
    for bad in [
        "kv/../sys#field",
        "kv/%2e%2e#field",
        "kv/secret?version=1#token",
        "kv//path#user",
        "kv/path#user#pass",
    ] {
        assert!(!valid_reference("vault", bad));
    }
    assert!(!valid_reference("keychain", "service/"));
    assert!(!valid_reference("keychain", " service/account"));
    assert!(!valid_reference("keychain", "service/ account"));
    assert!(!valid_reference("custom", &"a".repeat(2049)));
}

#[test]
fn reject_mixed_operator_settings_and_untrusted_discovery() {
    for raw in [
        r#"[{"kind":"keychain","allow":["svc/account"]}]"#,
        r#"[{"kind":"vault","address":"https://vault.example.com","allow":null}]"#,
        r#"[{"kind":"vault","address":"https://vault.example.com","allow":[]}]"#,
        r#"[{"kind":"vault","address":"https://vault.example.com","allow":["kv/a#b","kv/a#b"]}]"#,
        r#"[{"kind":"vault","address":"https://vault.example.com","allow":["kv/a#b","kv/../#b"]}]"#,
        r#"[{"kind":"vault","address":"http://vault.example.com"}]"#,
        r#"[{"kind":"vault","address":"https://vault.example.com/chosen"}]"#,
        r#"[{"kind":"vault","address":"https://user@vault.example.com"}]"#,
        r#"[{"kind":"vault","address":"https://vault.example.com","program":"/bin/sh"}]"#,
        r#"[{"kind":"op","program":"op"}]"#,
        r#"[{"kind":"vault","address":"https://a.example.com"},{"kind":"vault","address":"https://b.example.com"}]"#,
    ] {
        assert!(Registry::parse(raw, false).is_none());
    }
    assert!(parse_catalog(br#"[{"kind":"op","fields":[]}]"#).is_none());
    assert!(parse_catalog(br#"[{"kind":"custom","fields":[],"program":"/bin/sh"}]"#).is_none());
    assert!(parse_catalog(br#"[{"kind":"custom","fields":[{"id":"key","label":"One","kind":"text"},{"id":"key","label":"Two","kind":"password"}]}]"#).is_none());
    let registry = Registry::parse(
        r#"[{"kind":"vault","address":"https://vault.example.com"}]"#,
        false,
    )
    .expect("valid settings");
    let schema = registry.schemas().next().expect("vault");
    assert!(schema.accepts(&Config::from([("token".into(), "test".into())])));
    assert!(!schema.accepts(&Config::from([(
        "token".into(),
        "test\r\nx-evil: set".into()
    )])));
    assert!(!schema.accepts(&Config::from([(
        "address".into(),
        "https://other.example.com".into()
    )])));
    let json = serde_json::to_string(schema).expect("public schema");
    assert!(!json.contains("example.com"));
}

#[cfg(unix)]
#[test]
fn a_non_executable_file_is_not_advertised_as_a_reader() {
    let file = tempfile::NamedTempFile::new().expect("non-executable");
    let raw = serde_json::json!([{"kind":"op","program":file.path()}]);
    assert!(Registry::parse(&raw.to_string(), false).is_none());
}

#[cfg(unix)]
#[tokio::test]
async fn custom_program_uses_private_pipes_not_argv_or_inherited_environment() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().expect("program directory");
    let path = dir.path().join("reader");
    std::fs::write(
        &path,
        r#"#!/bin/sh
[ "$#" -eq 0 ] && [ "$HOME" -ef . ] && [ "$TMPDIR" -ef . ] && [ -z "${USER+x}" ] || exit 1
request=$(cat)
printf '%s' "$request" >&2
case "$request" in
'{"reference":"one","config":{"key":"input-only"}}') printf '{"value":"answer"}' ;;
'{"reference":"two","config":{"key":"input-only"}}') printf '{"value":"discarded"}'; exit 2 ;;
*) printf '{"value":"unauthorized"}' ;;
esac
"#,
    )
    .expect("script");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).expect("permissions");
    let mut raw = serde_json::json!([{"kind":"reader","program":path,"fields":[{"id":"key","label":"Access key","kind":"api_key"}]}]);
    assert!(Registry::parse(&raw.to_string(), false).is_none());
    raw[0]["allow"] = serde_json::json!(["one", "two"]);
    let registry = Registry::parse(&raw.to_string(), false).expect("configured");
    let catalog =
        serde_json::to_string(registry.schemas().next().expect("schema")).expect("catalog");
    assert!(!catalog.contains("one") && !catalog.contains("two"));
    let config = Config::from([("key".into(), "input-only".into())]);
    assert_eq!(
        registry.execute("reader", &config, "one").await.as_deref(),
        Some("answer")
    );
    assert!(registry.execute("reader", &config, "two").await.is_none());
    for reference in ["One", "one ", "one/other", "on", "*"] {
        assert!(
            registry
                .execute("reader", &config, reference)
                .await
                .is_none()
        );
    }
    assert!(
        registry
            .execute("reader", &Config::new(), "one")
            .await
            .is_none()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn bitwarden_reads_one_field_with_explicit_authority_and_no_session_cache() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().expect("program directory");
    let path = dir.path().join("reader");
    std::fs::write(&path, r#"#!/bin/sh
id=00000000-0000-4000-8000-000000000001
[ -z "$(cat)" ] || exit 1
case "$*" in
"get password $id --response --nointeraction")
    [ "$BITWARDENCLI_APPDATA_DIR" -ef "$(dirname "$0")" ] && [ "$BW_SESSION" = session-key ] || exit 1
    printf '{"success":true,"data":{"object":"string","data":"password-value"}}'
    ;;
"secret get $id --output json")
    [ "$BWS_ACCESS_TOKEN" = token-value ] && [ "$BWS_CONFIG_FILE" -ef ./config ] || exit 1
    grep -qx 'state_opt_out=true' ./config && ! grep -q 'token-value' ./config || exit 1
    printf '{"id":"%s","value":"private-value","note":"not selected"}' "$id"
    ;;
*) exit 1 ;;
esac
"#).expect("program");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).expect("permissions");
    let id = "00000000-0000-4000-8000-000000000001";
    let reference = format!("{id}/password");
    let mut settings = serde_json::json!([
        {"kind":"bw","program":path,"data_dir":dir.path()},
        {"kind":"bws","program":path},
    ]);
    assert!(Registry::parse(&settings.to_string(), false).is_none());
    settings[0]["allow"] = serde_json::json!([reference]);
    let registry = Registry::parse(&settings.to_string(), false).expect("configured");
    let session = Config::from([("session".into(), "session-key".into())]);
    let token = Config::from([("token".into(), "token-value".into())]);
    assert_eq!(
        registry
            .execute("bw", &session, &reference)
            .await
            .as_deref(),
        Some("password-value")
    );
    assert_eq!(
        registry.execute("bws", &token, id).await.as_deref(),
        Some("private-value")
    );
}

#[cfg(unix)]
#[tokio::test]
async fn only_the_allowed_op_field_is_injected_fresh_without_ambient_auth_or_caching() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().expect("program directory");
    let path = dir.path().join("reader");
    std::fs::write(
        &path,
        r#"#!/bin/sh
[ "$#" -eq 1 ] && [ "$1" = inject ] || exit 1
[ "$OP_SERVICE_ACCOUNT_TOKEN" = "test-token" ] && [ "$OP_CACHE" = false ] || exit 1
[ "$OP_BIOMETRIC_UNLOCK_ENABLED" = false ] && [ -z "${OP_SESSION+x}" ] || exit 1
[ "$HOME" -ef . ] && [ "$OP_CONFIG_DIR" -ef . ] || exit 1
[ "$(cat)" = '[{{ op://v/i/f }}]' ] || { printf '[wrong field]'; exit 0; }
if [ -f "$0.called" ]; then printf '[new]'; else : > "$0.called"; printf '[first]'; fi
"#,
    )
    .expect("program");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).expect("permissions");
    let reference = "op://v/i/f";
    let raw = serde_json::json!([{"kind":"op","program":path,"allow":[reference]}]);
    let registry = Registry::parse(&raw.to_string(), true).expect("configured");
    let config = Config::from([("token".into(), "test-token".into())]);
    assert!(
        registry
            .execute("op", &config, "op://v/i/g")
            .await
            .is_none()
    );
    assert!(
        registry
            .execute("op", &Config::new(), reference)
            .await
            .is_none()
    );
    assert!(!path.with_extension("called").exists());
    for expected in ["first", "new"] {
        assert_eq!(
            registry.execute("op", &config, reference).await.as_deref(),
            Some(expected)
        );
    }
}
