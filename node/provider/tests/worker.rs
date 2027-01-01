//! The host must be a real executable: libtest consumes argv and stdout.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some(croffle_provider::WORKER) => {
            // Check the worker itself, not only the inner CLI environment.
            for name in [
                "CROFFLE_VAULT_PROVIDERS",
                "CROFFLE_MANAGED_VAULT_CLI",
                "OP_SERVICE_ACCOUNT_TOKEN",
                "DASHLANE_SERVICE_DEVICE_KEYS",
                "BWS_ACCESS_TOKEN",
                "BW_SESSION",
                "HOST_ONLY",
                "DATABASE_URL",
            ] {
                assert!(std::env::var_os(name).is_none());
            }
            croffle_provider::run_worker(false)
        }
        #[cfg(unix)]
        Some("--fixture-host") if std::env::var("HOST_ONLY").as_deref() == Ok("test-env") => {
            unix::host(&std::path::PathBuf::from(args.next().expect("socket")))
        }
        #[cfg(unix)]
        Some("--fixture-op") => unix::op_host(args.next().is_some()),
        #[cfg(unix)]
        Some("--fixture-account") => unix::account_host(),
        #[cfg(unix)]
        Some("--fixture-dcli") => unix::dcli_host(args.next().is_some()),
        #[cfg(unix)]
        Some("--fixture-hold") => {
            unix::hold(&std::path::PathBuf::from(args.next().expect("socket")))
        }
        // cargo-nextest asks every test binary for its tests, and once more
        // for the ignored ones. This one is a single test, run below.
        Some("--list") => {
            if !args.any(|arg| arg == "--ignored") {
                println!("worker: test");
            }
            ExitCode::SUCCESS
        }
        _ => {
            // A direct invocation with no operator profile cannot opt itself
            // in through inherited reader settings or command line options.
            let denied = std::process::Command::new(std::env::current_exe().expect("host"))
                .arg(croffle_provider::WORKER)
                .env_clear()
                .output()
                .expect("launch without a profile");
            assert!(!denied.status.success());
            assert!(denied.stdout.is_empty() && denied.stderr.is_empty());
            #[cfg(unix)]
            unix::exercise();
            ExitCode::SUCCESS
        }
    }
}

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::io::Read;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Path;
    use std::process::{Command, ExitCode};
    use std::time::Duration;

    use croffle_provider::{Browse, Config, Edit, Failure, MAX_LOGINS, Registry};
    use serde_json::json;
    use tokio::io::AsyncReadExt;
    use tokio::net::UnixListener;
    use tokio::time::timeout;

    pub fn exercise() {
        let exe = std::env::current_exe().expect("host");
        let dir = tempfile::tempdir().expect("private directory");
        exercise_op(&exe, dir.path());
        exercise_account(&exe, dir.path());
        if cfg!(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )) {
            exercise_dcli(&exe, dir.path());
        }
        let path = dir.path().join("test-reader");
        symlink(&exe, path.with_extension("runner")).expect("descendant fixture");
        fs::write(
            &path,
            r#"#!/bin/sh
[ "$#" -eq 0 ] && [ -z "${HOST_ONLY+x}${CROFFLE_VAULT_READER_PROFILE+x}" ] || exit 1
request=$(cat)
printf '%s' "$request" >&2
case "$request" in
'{"reference":"one","config":{"key":"test-input"}}') printf '{"value":"test-output"}' ;;
'{"reference":"hang","config":{"key":"test-input"}}') "$0.runner" --fixture-hold "$0.socket" & wait ;;
*) printf '{"value":"unexpected"}' ;;
esac
"#,
        )
        .expect("test reader");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("executable");
        let settings = serde_json::json!([{
            "kind":"reader", "program":path, "allow":["one", "hang"],
            "fields":[{"id":"key","kind":"api_key","label":"Test key"}]
        }]);
        let output = Command::new(exe)
            .arg("--fixture-host")
            .arg(path.with_extension("socket"))
            .env_clear()
            .env("CROFFLE_VAULT_PROVIDERS", settings.to_string())
            .env("CROFFLE_MANAGED_VAULT_CLI", "1")
            .env("OP_SERVICE_ACCOUNT_TOKEN", "ambient-op")
            .env("DASHLANE_SERVICE_DEVICE_KEYS", "ambient-dcli")
            .env("BWS_ACCESS_TOKEN", "ambient-bws")
            .env("BW_SESSION", "ambient-bw")
            .env("HOST_ONLY", "test-env")
            .env("DATABASE_URL", "test-database")
            .output()
            .expect("launch host");
        assert!(
            output.status.success(),
            "worker isolation or cancellation failed"
        );
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
    }

    pub fn host(socket: &Path) -> ExitCode {
        tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime")
            .block_on(async {
                let registry = Registry::load(false);
                let config = Config::from([("key".into(), "test-input".into())]);
                assert!(registry.resolve("reader", &config, "unlisted").await.is_none());
                let answer = registry.resolve("reader", &config, "one").await;
                assert!(answer.as_deref() == Some("test-output"));
                let listener = UnixListener::bind(socket).expect("listener");
                let mut lookup = Box::pin(registry.resolve("reader", &config, "hang"));
                let (mut pipe, _) = tokio::select! {
                    _ = &mut lookup => panic!("reader exited before cancellation"),
                    result = timeout(Duration::from_secs(5), listener.accept()) => result.expect("deadline").expect("descendant"),
                };
                // Only the CLI's grandchild holds the other end. Killing only
                // the worker (or only the CLI) would leave it open.
                drop(lookup);
                let n = timeout(Duration::from_secs(2), pipe.read(&mut [0])).await
                    .expect("orphaned descendant").expect("pipe");
                assert_eq!(n, 0);
            });
        ExitCode::SUCCESS
    }

    const VAULT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
    const ITEM: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn exercise_op(exe: &Path, dir: &Path) {
        let path = dir.join("op");
        fs::write(&path, r#"#!/bin/sh
set -eu
[ -z "${HOST_ONLY+x}${CROFFLE_VAULT_READER_PROFILE+x}${OP_SESSION+x}${OP_INCLUDE_ARCHIVE+x}" ] || exit 1
[ "$HOME" -ef . ] && [ "$OP_CONFIG_DIR" -ef . ] || exit 1
[ "$OP_CACHE" = false ] && [ "$OP_BIOMETRIC_UNLOCK_ENABLED" = false ] || exit 1
printf '%s' "$OP_SERVICE_ACCOUNT_TOKEN" >&2
case "$OP_SERVICE_ACCOUNT_TOKEN" in
    fixture-token|search-token) ;;
    echoed-login) printf '[{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbb","vault":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa"},"category":"LOGIN","version":2,"title":"echoed-login","urls":[{"href":"https://example.com:8443"}]}]'; exit 0 ;;
    echoed) printf '[{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa","name":"echoed credential"}]'; exit 0 ;;
    failed) printf '[{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa","name":"discard"}]'; exit 1 ;;
    oversized) awk 'BEGIN {printf "["; for(i=0;i<1100;i++) printf "%s{\"id\":\"%026d\",\"name\":\"Example project\"}",(i?",":""),i; print "]"}'; exit 0 ;;
    *) exit 1 ;;
esac
case "$(env)" in *replacement-fixture*) exit 1 ;; esac
version=17
password='private password'
login() {
    printf '{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbb","vault":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa"},"category":"LOGIN","state":"ACTIVE","version":%s,"title":"Équipe","urls":[{"href":"https://example.com:8443/login?token=private","primary":true}],"fields":[{"id":"username","type":"STRING","purpose":"USERNAME","label":"Username","value":"actual-user"},{"id":"password","type":"CONCEALED","purpose":"PASSWORD","label":"Password","value":"%s"}]}' "$version" "$password"
}
case "$*" in
    'vault list --format=json')
        [ -z "$(cat)" ] || exit 1
        printf '[{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa","name":"보관함 / Work","description":"private"}]' ;;
    'item list --categories Login --format=json')
        [ "$#" -eq 5 ] && [ -z "$(cat)" ] || exit 1
        [ "$OP_SERVICE_ACCOUNT_TOKEN" = fixture-token ] || {
            printf '[{"id":"cccccccccccccccccccccccccc","vault":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa"},"title":"Other","category":"LOGIN","version":3,"additional_information":"sam@example.com"},{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbb","vault":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa"},"title":"Équipe","category":"LOGIN","version":17,"additional_information":"alex@example.com"}]'
            exit 0
        }
        printf '[{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbb","vault":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa","name":"private vault"},"title":"Équipe","category":"LOGIN","version":17,"additional_information":"private summary","urls":[{"href":"https://example.com:8443/login?token=private"}]}]' ;;
    'item list --vault aaaaaaaaaaaaaaaaaaaaaaaaaa --format=json')
        [ -z "$(cat)" ] || exit 1
        printf '[{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbb","vault":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa"},"title":"Équipe","category":"LOGIN","version":17,"additional_information":"private summary","urls":[{"href":"private"}]}]' ;;
    'item get - --format=json')
        [ "$(cat)" = '[{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbb","vault":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa"}}]' ] || exit 1
        login ;;
    'item get bbbbbbbbbbbbbbbbbbbbbbbbbb --vault aaaaaaaaaaaaaaaaaaaaaaaaaa --reveal --format=json')
        [ -z "$(cat)" ] || exit 1
        login ;;
    'item edit bbbbbbbbbbbbbbbbbbbbbbbbbb --vault aaaaaaaaaaaaaaaaaaaaaaaaaa --format=json')
        printf 'x' >> "$0.attempts"
        [ "$#" -eq 6 ] || exit 1
        update=$(cat)
        printf '%s' "$update" >&2
        case "$update" in *'"value":"actual-user"'*) ;; *) exit 1 ;; esac
        case "$update" in
            *'"value":"replacement-fixture"'*) version=18; password=replacement-fixture; login ;;
            *'"value":"denied-replacement-fixture"'*) login; exit 1 ;;
            *) exit 1 ;;
        esac ;;
    'item get bbbbbbbbbbbbbbbbbbbbbbbbbb --vault aaaaaaaaaaaaaaaaaaaaaaaaaa --format=json')
        [ -z "$(cat)" ] || exit 1
        printf '{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbb","vault":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaa"},"fields":[{"id":"username","type":"STRING","purpose":"USERNAME","label":"Username","value":"actual-user"},{"id":"password","type":"CONCEALED","purpose":"PASSWORD","label":"Password","value":"private","reference":"op://wrong/item/field"},{"id":"code","label":"인증 / OTP","type":"OTP","section":{"id":"add more"},"value":"private seed","totp":"private code"}]}' ;;
    inject)
        [ "$(cat)" = '[{{ op://v/i/f }}]' ] || exit 1
        printf '[manual]' ;;
    *) exit 1 ;;
esac
"#).expect("op fixture");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("executable");
        for restricted in [false, true] {
            let mut profile = json!({"kind":"op", "program":path});
            let mut host = Command::new(exe);
            host.arg("--fixture-op");
            if restricted {
                profile["allow"] = json!(["op://v/i/f", format!("op://{VAULT}/{ITEM}/password")]);
                host.arg("restricted");
            }
            let output = host
                .env_clear()
                .env("HOST_ONLY", "test-env")
                .env("OP_SESSION", "ambient")
                .env("OP_INCLUDE_ARCHIVE", "true")
                .env("CROFFLE_VAULT_PROVIDERS", json!([profile]).to_string())
                .output()
                .expect("op host");
            assert!(
                output.status.success(),
                "op discovery, edit or isolation failed"
            );
            assert!(output.stdout.is_empty() && output.stderr.is_empty());
        }
        // Only one successful edit and one provider refusal reached the CLI.
        let attempts = fs::read(path.with_extension("attempts")).expect("writes");
        assert_eq!(attempts.as_slice(), b"xx");
    }

    async fn exercise_edits(registry: &Registry, config: &Config, restricted: bool) {
        let mut edit = Edit {
            vault: VAULT.into(),
            item: ITEM.into(),
            version: 17,
            no_passkey: true,
            title: None,
            website: None,
            values: [("password".into(), "replacement-fixture".into())].into(),
        };
        let frame = json!({"kind":"op","config":config,"edit":edit});
        if restricted {
            assert!(registry.edit("op", config, &edit).await.is_none());
            let reply = registry.resolve_frame(frame.to_string().into_bytes()).await;
            assert!(reply.is_err());
            return;
        }
        for (key, extra) in [
            ("reference", json!("op://v/i/f")),
            ("browse", json!({"action":"test"})),
            ("config", json!({"token":"fixture-token","other":"ignored"})),
            ("kind", json!("dcli")),
        ] {
            let mut bad = frame.clone();
            bad[key] = extra;
            let reply = registry.resolve_frame(bad.to_string().into_bytes()).await;
            assert!(reply.is_err());
        }
        edit.no_passkey = false;
        assert!(registry.edit("op", config, &edit).await.is_none());
        edit.no_passkey = true;
        edit.version = 16;
        assert!(registry.edit("op", config, &edit).await.is_none());
        edit.version = 17;
        edit.values
            .insert("password".into(), "denied-replacement-fixture".into());
        assert!(registry.edit("op", config, &edit).await.is_none());
        let reply = registry.resolve_frame(frame.to_string().into_bytes()).await;
        assert!(reply.as_deref() == Ok("edited"));
    }

    pub fn op_host(restricted: bool) -> ExitCode {
        tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime")
            .block_on(async {
                let registry = Registry::load(true);
                let config = Config::from([("token".into(), "fixture-token".into())]);
                exercise_edits(&registry, &config, restricted).await;
                let test = registry.browse("op", &config, &Browse::Test).await.expect("connection");
                assert!(test.entries.is_empty());
                let items = Browse::Items { vault: VAULT.into() };
                let fields = Browse::Fields { vault: VAULT.into(), item: ITEM.into() };
                let logins = Browse::Logins { origin: "https://example.com:8443".into() };
                let others = Browse::OtherLogins { origin: "https://example.com".into(), query: None };
                let login_frame = json!({"kind":"op","config":config,"browse":logins}).to_string();
                let frame = json!({"kind":"op","config":config,"browse":fields}).to_string();
                if restricted {
                    for request in [Browse::Vaults, items, fields, logins, others] {
                        assert!(registry.browse("op", &config, &request).await.is_err());
                    }
                    assert!(registry.resolve_frame(frame.into_bytes()).await.is_err());
                    assert!(registry.resolve_frame(login_frame.into_bytes()).await.is_err());
                    assert!(registry.resolve("op", &config, "op://v/i/f").await.as_deref() == Some("manual"));
                    return;
                }
                for (token, reason) in [
                    ("failed", Failure::Exit),
                    ("echoed", Failure::Unreadable),
                    ("oversized", Failure::TooLarge),
                ] {
                    let invalid = Config::from([("token".into(), token.into())]);
                    let answer = registry.browse("op", &invalid, &Browse::Vaults).await;
                    assert!(answer.err() == Some(reason));
                }
                for (request, row) in [
                    (Browse::Vaults, json!({"id":VAULT,"label":"보관함 / Work"})),
                    (items, json!({"id":ITEM,"label":"Équipe","username":"actual-user","version":17,"website_editable":true})),
                ] {
                    let listing = registry.browse("op", &config, &request).await.expect("names");
                    assert!(json!(listing) == json!({"entries":[row]}));
                }
                let echoed = Config::from([("token".into(), "echoed-login".into())]);
                assert!(registry.browse("op", &echoed, &logins).await.is_err());
                let other_frame = json!({"kind":"op","config":config,"browse":others}).to_string();
                let expected = json!({"entries":[{"id":format!("{VAULT}/{ITEM}/17"),"label":"Équipe","username":"actual-user"}]});
                // The fixture answers `item get` only for the one matching login.
                let search = Browse::OtherLogins { origin: "https://example.com".into(), query: Some("Alex@example.com".into()) };
                let search_frame = json!({"kind":"op","config":{"token":"search-token"},"browse":search}).to_string();
                for request in [login_frame, other_frame, search_frame] {
                    let reply = registry.resolve_frame(request.into_bytes()).await.expect("login names");
                    assert_eq!(serde_json::from_str::<serde_json::Value>(&reply).expect("metadata"), expected);
                }
                let reply = registry.resolve_frame(frame.into_bytes()).await.expect("private response");
                let expected = json!({"entries":[
                    {"id":"username","label":"Username","kind":"text","editable":true,"reference":format!("op://{VAULT}/{ITEM}/username")},
                    {"id":"password","label":"Password","kind":"password","editable":true,"reference":format!("op://{VAULT}/{ITEM}/password")},
                    {"id":"add more/code","label":"인증 / OTP","kind":"otp","reference":format!("op://{VAULT}/{ITEM}/add more/code?attribute=otp")}
                ]});
                assert!(serde_json::from_str::<serde_json::Value>(&reply).ok() == Some(expected));
            });
        ExitCode::SUCCESS
    }

    /// The token says how many logins the account has. Login 7 can't be read,
    /// and its title is an address.
    fn exercise_account(exe: &Path, dir: &Path) {
        let path = dir.join("op-account");
        fs::write(&path, r#"#!/bin/sh
set -eu
vault=aaaaaaaaaaaaaaaaaaaaaaaaaa
case "$*" in
    'item list --categories Login --format=json' | "item list --vault $vault --format=json")
        awk -v n="$OP_SERVICE_ACCOUNT_TOKEN" -v vault="$vault" 'BEGIN {
            printf "["
            for (i = 0; i < n; i++) {
                title = i == 7 ? "https://site7.example.com/?key=private" : "Example service " i
                printf "%s{\n  \"id\": \"%026d\",\n  \"title\": \"%s\",\n  \"version\": 3,\n  \"vault\": {\n    \"id\": \"%s\",\n    \"name\": \"private vault\"\n  },\n", (i ? ",\n" : ""), i, title, vault
                printf "  \"category\": \"LOGIN\",\n  \"last_edited_by\": \"PRIVATE00000000000000EDITOR\",\n  \"created_at\": \"2024-03-01T10:00:00Z\",\n  \"updated_at\": \"2025-03-01T10:00:00Z\",\n  \"additional_information\": \"private%d@example.com\",\n", i
                printf "  \"urls\": [\n    {\n      \"label\": \"website\",\n      \"primary\": true,\n      \"href\": \"https://site%d.example.com/login?token=private\"\n    },\n    {\n      \"label\": \"website\",\n      \"href\": \"https://site%d.example.com:8443/account\"\n    }\n  ]\n}", i, i
            }
            print "]"
        }' ;;
    'item get - --format=json')
        cat | tr '{' '\n' | sed -n 's/^"id":"\([0-9]*\)".*/\1/p' | while read -r id; do
            [ "$id" != 00000000000000000000000007 ] || exit 1
            printf '{"id":"%s","vault":{"id":"%s"},"category":"LOGIN","version":3,"fields":[{"id":"username","type":"STRING","purpose":"USERNAME","value":"user-%s"},{"id":"password","type":"CONCEALED","purpose":"PASSWORD","value":"private"}]}' "$id" "$vault" "$id"
        done ;;
    *) exit 1 ;;
esac
"#).expect("op account fixture");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("executable");
        let output = Command::new(exe)
            .arg("--fixture-account")
            .env_clear()
            .env(
                "CROFFLE_VAULT_PROVIDERS",
                json!([{"kind":"op","program":path}]).to_string(),
            )
            .output()
            .expect("op host");
        assert!(output.status.success(), "a large account was lost");
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
    }

    pub fn account_host() -> ExitCode {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
            .block_on(async {
                let registry = Registry::load(true);
                let login = |index: usize| format!("{VAULT}/{index:026}/3");
                // 1,200 logins print about 750 KiB.
                let account = |count: usize| Config::from([("token".into(), count.to_string())]);
                let large = account(1200);
                let list = registry
                    .browse("op", &large, &Browse::AllLogins)
                    .await
                    .expect("logins");
                assert!(!list.partial && list.entries.len() == 1200);
                assert!(
                    json!(list.entries[7])
                        == json!({"id":login(7),"label":"Untitled login",
                    "sites":["https://site7.example.com","https://site7.example.com:8443"]})
                );
                assert!(!json!(list).to_string().contains("private"));
                let site = Browse::Logins {
                    origin: "https://site9.example.com".into(),
                };
                let list = registry
                    .browse("op", &large, &site)
                    .await
                    .expect("one site");
                assert!(
                    json!(list.entries)
                        == json!([{"id":login(9),"label":"Example service 9",
                    "username":format!("user-{:026}", 9)}])
                );
                // More than fits still answers, and says that it is cut.
                let list = registry
                    .browse("op", &account(9000), &Browse::AllLogins)
                    .await
                    .expect("cut");
                assert!(list.partial && list.entries.len() > 4000);
                assert!(json!(list).to_string().len() <= MAX_LOGINS);

                let names = |logins: &[usize]| Browse::Usernames {
                    logins: logins.iter().map(|index| login(*index)).collect(),
                };
                let list = registry
                    .browse("op", &large, &names(&[8, 9]))
                    .await
                    .expect("usernames");
                let told: Vec<_> = list
                    .entries
                    .iter()
                    .map(|row| (&row.id, row.username.as_deref()))
                    .collect();
                let users = [8, 9].map(|index| format!("user-{index:026}"));
                assert!(
                    told == [
                        (&login(8), Some(users[0].as_str())),
                        (&login(9), Some(users[1].as_str()))
                    ]
                );
                let answer = registry.browse("op", &large, &names(&[6, 7, 8])).await;
                assert!(answer.err() == Some(Failure::Exit));
                // A vault of any size, and more vaults at once than readers.
                let items = Browse::Items {
                    vault: VAULT.into(),
                };
                let list = registry
                    .browse("op", &large, &items)
                    .await
                    .expect("a large vault");
                assert!(!list.partial && list.entries.len() == 1200);
                let few = account(3);
                let ask = || registry.browse("op", &few, &items);
                let lists = tokio::join!(ask(), ask(), ask(), ask(), ask(), ask(), ask(), ask());
                for list in <[_; 8]>::from(lists) {
                    assert!(list.expect("every vault").entries.len() == 3);
                }
                let absent = registry
                    .browse("op", &large, &Browse::Usernames { logins: Vec::new() })
                    .await;
                assert!(absent.err() == Some(Failure::Refused));
            });
        ExitCode::SUCCESS
    }

    const UUID: &str = "00000000-ABCD-4000-8000-000000000001";

    fn exercise_dcli(exe: &Path, dir: &Path) {
        let path = dir.join("dcli");
        fs::write(&path, r#"#!/bin/sh
set -eu
[ -z "${HOST_ONLY+x}${CROFFLE_VAULT_READER_PROFILE+x}${OP_SERVICE_ACCOUNT_TOKEN+x}" ] || exit 1
[ "$DBUS_SESSION_BUS_ADDRESS" = unix:path=/dev/null ] && [ "$PKG_NATIVE_CACHE_PATH" -ef . ] || exit 1
[ "$HOME" -ef . ] && [ "$TMPDIR" -ef . ] && [ -z "$(cat)" ] || exit 1
printf '%s' "$DASHLANE_SERVICE_DEVICE_KEYS" >&2
id=00000000-ABCD-4000-8000-000000000001
case "$DASHLANE_SERVICE_DEVICE_KEYS" in
    dls_fixture_example) title="Équipe" ;;
    dls_fixture_echoed) title="unsafe $DASHLANE_SERVICE_DEVICE_KEYS" ;;
    dls_fixture_failed) printf '[]'; exit 1 ;;
    *) exit 1 ;;
esac
case "$*" in
    'password -o json'|"password id=$id -o json")
        printf '[{"id":"{%s}","modificationDatetime":"17","title":"%s","url":"https://example.com:8443/login?token=private","login":"private username","email":"private email","password":"private password","otpSecret":"private seed","note":"private note"}]' "$id" "$title" ;;
    "password id=$id -f otp -o console")
        printf '012345\n' ;;
    *) exit 1 ;;
esac
"#).expect("dcli fixture");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("executable");
        for restricted in [false, true] {
            let mut profile = json!({"kind":"dcli","program":path});
            let mut host = Command::new(exe);
            host.arg("--fixture-dcli");
            if restricted {
                profile["allow"] = json!([format!("dl://{UUID}/password")]);
                host.arg("restricted");
            }
            let settings = json!([{"kind":"op","program":dir.join("op")},profile]);
            let output = host
                .env_clear()
                .env("HOST_ONLY", "test-env")
                .env("OP_SERVICE_ACCOUNT_TOKEN", "ambient-op")
                .env("DASHLANE_SERVICE_DEVICE_KEYS", "ambient-dcli")
                .env("DBUS_SESSION_BUS_ADDRESS", "ambient-bus")
                .env("CROFFLE_VAULT_PROVIDERS", settings.to_string())
                .output()
                .expect("dcli host");
            assert!(
                output.status.success(),
                "dcli discovery or isolation failed"
            );
            assert!(output.stdout.is_empty() && output.stderr.is_empty());
        }
    }

    pub fn dcli_host(restricted: bool) -> ExitCode {
        tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime")
            .block_on(async {
                let registry = Registry::load(true);
                let config = Config::from([("token".into(), "dls_fixture_example".into())]);
                let frame = |browse: &Browse| {
                    json!({"kind":"dcli","config":config,"browse":browse}).to_string().into_bytes()
                };
                let test = registry.resolve_frame(frame(&Browse::Test)).await.expect("connection");
                assert_eq!(test, r#"{"entries":[]}"#);
                let items = Browse::Items { vault: "dashlane".into() };
                let fields = Browse::Fields { vault: "dashlane".into(), item: UUID.into() };
                let logins = Browse::Logins { origin: "https://example.com:8443".into() };
                // The engine filters Dashlane titles, not the reader.
                let others = Browse::OtherLogins { origin: "https://example.com".into(), query: Some("alex@example.com".into()) };
                let password = format!("dl://{UUID}/password");
                let otp = format!("dl://{UUID}/otp");
                assert!(registry.resolve("dcli", &config, &password).await.as_deref() == Some("private password"));
                assert!(registry.resolve("dcli", &config, "op://v/i/f").await.is_none());
                assert!(registry.browse("op", &config, &items).await.is_err());
                if restricted {
                    for request in [Browse::Vaults, items, fields, logins, others] {
                        assert!(registry.resolve_frame(frame(&request)).await.is_err());
                    }
                    assert!(registry.resolve("dcli", &config, &otp).await.is_none());
                    return;
                }
                for token in ["dls_fixture_failed", "dls_fixture_echoed"] {
                    let invalid = Config::from([("token".into(), token.into())]);
                    assert!(registry.browse("dcli", &invalid, &items).await.is_err());
                }
                for (request, expected) in [
                    (Browse::Vaults, json!([{"id":"dashlane","label":"Dashlane"}])),
                    (items, json!([{"id":UUID,"label":"Équipe"}])),
                    (logins, json!([{"id":format!("dashlane/{UUID}/17"),"label":"Équipe"}])),
                    (others, json!([{"id":format!("dashlane/{UUID}/17"),"label":"Équipe"}])),
                    (Browse::AllLogins, json!([{"id":format!("dashlane/{UUID}/17"),"label":"Équipe","sites":["https://example.com:8443"]}])),
                    (fields, json!([
                        {"id":"username","label":"Username","kind":"text","reference":format!("dl://{UUID}/login")},
                        {"id":"password","label":"Password","kind":"password","reference":password},
                        {"id":"otp","label":"One-time password","kind":"otp","reference":otp}
                    ])),
                ] {
                    let reply = registry.resolve_frame(frame(&request)).await.expect("metadata");
                    assert!(serde_json::from_str::<serde_json::Value>(&reply).ok() == Some(json!({"entries":expected})));
                }
                let request = json!({"kind":"dcli","config":config,"reference":otp}).to_string();
                assert!(registry.resolve_frame(request.into_bytes()).await.as_deref() == Ok("012345"));
            });
        ExitCode::SUCCESS
    }

    pub fn hold(socket: &Path) -> ExitCode {
        let mut pipe = std::os::unix::net::UnixStream::connect(socket).expect("connect");
        let _ = pipe.read(&mut [0]);
        ExitCode::FAILURE
    }
}
