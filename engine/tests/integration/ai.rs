//! AI adapter contract tests. Vendor CLIs are replaced by fake executables
//! written per test; no real CLI, login, or credential is ever used.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use croffle_engine::Fault;
use croffle_engine::ai::{
    self, Adapter, CLAUDE_ARGS, CODEX_ARGS, Cli, Echo, MAX_CREDENTIAL, MAX_OUTPUT, Provider, Vault,
};
use croffle_engine::db;
use sqlx::PgPool;
use tokio::sync::mpsc;

use crate::support::{TestDb, unreachable_options};

/// Obviously fake 256-bit keys; never real secrets.
fn test_key() -> String {
    "42".repeat(32)
}

fn other_key() -> String {
    "17".repeat(32)
}

const CODEX_AUTH: &str = r#"{"tokens":{"access_token":"fake-access-placeholder"}}"#;
const CLAUDE_TOKEN: &str = "fake-oauth-placeholder";

/// Fake CLI preamble: records argv, environment, working directory, stdin,
/// and the listings of `$HOME` and the working directory into `$REC`.
const RECORD: &str = r#"rec="$REC"
printf '%s\n' "$@" > "$rec/argv"
env > "$rec/env"
pwd > "$rec/cwd"
ls -A "$HOME" > "$rec/listing"
ls -A . > "$rec/worklisting"
stat -c %a "$HOME" > "$rec/dirmode"
cat > "$rec/stdin"
if [ -n "$CODEX_HOME" ]; then
  cat "$CODEX_HOME/auth.json" > "$rec/auth"
  stat -c %a "$CODEX_HOME/auth.json" > "$rec/authmode"
fi
"#;

fn unique() -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    format!(
        "{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// Directories for one test: fake executables and records on disk, scratch
/// base on tmpfs (`/dev/shm`).
struct Fixture {
    root: PathBuf,
    runtime: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let id = unique();
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ai-{id}"));
        let runtime = Path::new("/dev/shm").join(format!("croffle-test-ai-{id}"));
        for dir in [root.join("bin"), root.join("rec"), runtime.clone()] {
            fs::create_dir_all(dir).expect("create fixture directory");
        }
        Self { root, runtime }
    }

    fn rec(&self) -> PathBuf {
        self.root.join("rec")
    }

    /// Writes an executable named after `provider` whose body follows the
    /// recording preamble; `$REC` is the record directory.
    fn fake(&self, provider: Provider, body: &str) -> PathBuf {
        let path = self.root.join("bin").join(provider.as_str());
        let script = format!(
            "#!/bin/sh\nREC='{}'\n{RECORD}{body}\n",
            self.rec().display()
        );
        fs::write(&path, script).expect("write fake CLI");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod fake CLI");
        path
    }

    fn record(&self, name: &str) -> String {
        fs::read_to_string(self.rec().join(name)).expect("fake CLI wrote its record")
    }

    fn invoked(&self) -> bool {
        self.rec().join("argv").exists()
    }

    fn env(&self) -> BTreeMap<String, String> {
        self.record("env")
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect()
    }

    fn runtime_is_empty(&self) -> bool {
        fs::read_dir(&self.runtime)
            .expect("read runtime directory")
            .next()
            .is_none()
    }

    fn cli(&self, vault: &Vault, provider: Provider, body: &str) -> Cli {
        Cli::new(
            vault.clone(),
            provider,
            self.fake(provider, body),
            self.runtime.clone(),
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
        let _ = fs::remove_dir_all(&self.runtime);
    }
}

async fn migrated() -> (TestDb, PgPool) {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrate(&pool).await.expect("apply migrations");
    (db, pool)
}

async fn finish(db: TestDb, pool: PgPool) {
    pool.close().await;
    db.drop_database().await;
}

/// Runs `adapter` and returns the reply plus the concatenated deltas.
async fn complete(adapter: &dyn Adapter, prompt: &str) -> (Result<String, Fault>, String) {
    let (tx, mut rx) = mpsc::channel(1024);
    let reply = adapter.complete(prompt, tx).await;
    let mut streamed = String::new();
    while let Ok(delta) = rx.try_recv() {
        streamed.push_str(&delta);
    }
    (reply, streamed)
}

fn lookup(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
    let vars: BTreeMap<String, OsString> = vars
        .iter()
        .map(|(key, value)| ((*key).to_owned(), OsString::from(value)))
        .collect();
    move |name| vars.get(name).cloned()
}

#[tokio::test]
async fn echo_replies_with_the_prompt_even_without_a_listener() {
    let (reply, streamed) = complete(&Echo, "hello").await;
    assert_eq!(reply, Ok("hello".to_owned()));
    assert_eq!(streamed, "hello");

    let (tx, rx) = mpsc::channel(1);
    drop(rx);
    assert_eq!(Echo.complete("still", tx).await, Ok("still".to_owned()));
}

#[tokio::test]
async fn configuration_defaults_to_echo_and_fails_closed() {
    let pool = db::connect_lazy(unreachable_options());
    let defaults: [&[(&str, &str)]; 2] = [&[], &[("CROFFLE_AI", "echo")]];
    for vars in defaults {
        let adapter = ai::configured_from(pool.clone(), lookup(vars)).expect("echo needs no key");
        assert_eq!(
            complete(adapter.as_ref(), "hi").await.0,
            Ok("hi".to_owned())
        );
    }

    let fixture = Fixture::new();
    fixture.fake(Provider::Codex, "");
    let bin = fixture.root.join("bin");
    let bin = bin.to_str().expect("UTF-8 fixture path");
    let key = test_key();
    let bad_hex = "zz".repeat(32);
    let runtime = fixture.runtime.to_str().expect("UTF-8 fixture path");
    let invalid: [&[(&str, &str)]; 6] = [
        &[("CROFFLE_AI", "")],
        &[("CROFFLE_AI", "gpt")],
        &[("CROFFLE_AI", "codex"), ("PATH", bin)],
        &[
            ("CROFFLE_AI", "codex"),
            ("PATH", bin),
            ("CROFFLE_ACCOUNT_KEY", &key[1..]),
        ],
        &[
            ("CROFFLE_AI", "codex"),
            ("PATH", bin),
            ("CROFFLE_ACCOUNT_KEY", &bad_hex),
        ],
        &[
            ("CROFFLE_AI", "codex"),
            ("PATH", bin),
            ("CROFFLE_ACCOUNT_KEY", &key),
            ("CROFFLE_AI_RUNTIME_DIR", "relative/dir"),
        ],
    ];
    for vars in invalid {
        assert_eq!(
            ai::configured_from(pool.clone(), lookup(vars)).err(),
            Some(Fault::Invalid)
        );
    }

    let missing = [
        ("CROFFLE_AI", "claude"),
        ("PATH", bin),
        ("CROFFLE_ACCOUNT_KEY", &key),
    ];
    assert_eq!(
        ai::configured_from(pool.clone(), lookup(&missing)).err(),
        Some(Fault::Unavailable)
    );
    let found = [
        ("CROFFLE_AI", "codex"),
        ("PATH", bin),
        ("CROFFLE_ACCOUNT_KEY", &key),
        ("CROFFLE_AI_RUNTIME_DIR", runtime),
    ];
    assert!(ai::configured_from(pool, lookup(&found)).is_ok());
    assert!(!fixture.invoked());
}

#[tokio::test]
async fn import_seals_credentials_per_provider() {
    let (db, pool) = migrated().await;
    let vault = Vault::new(pool.clone(), &test_key()).expect("valid key");

    vault
        .import(Provider::Codex, CODEX_AUTH.as_bytes())
        .await
        .expect("import codex");
    let first: Vec<u8> =
        sqlx::query_scalar("SELECT nonce FROM croffle.accounts WHERE provider = 'codex'")
            .fetch_one(&pool)
            .await
            .expect("row stored");
    vault
        .import(Provider::Codex, CODEX_AUTH.as_bytes())
        .await
        .expect("re-import replaces");
    vault
        .import(Provider::Claude, format!("{CLAUDE_TOKEN}\n").as_bytes())
        .await
        .expect("import claude");

    let rows: Vec<(String, Vec<u8>, Vec<u8>)> =
        sqlx::query_as("SELECT provider, nonce, sealed FROM croffle.accounts ORDER BY provider")
            .fetch_all(&pool)
            .await
            .expect("read rows");
    assert_eq!(rows.len(), 2);
    for (provider, nonce, sealed) in &rows {
        assert_eq!(nonce.len(), 12);
        let plain: &[u8] = if provider == "codex" {
            b"fake-access-placeholder"
        } else {
            CLAUDE_TOKEN.as_bytes()
        };
        assert!(!sealed.windows(plain.len()).any(|window| window == plain));
    }
    assert_ne!(rows[1].1, first, "every seal uses a fresh nonce");

    for (provider, bytes) in [
        (Provider::Codex, &b"not json"[..]),
        (Provider::Codex, b"[1]"),
        (Provider::Claude, b"two words"),
        (Provider::Claude, b"\n"),
        (Provider::Claude, &vec![b'a'; MAX_CREDENTIAL + 1]),
    ] {
        assert_eq!(vault.import(provider, bytes).await, Err(Fault::Invalid));
    }
    assert_eq!(
        ai::import(&pool, "gpt", CODEX_AUTH.as_bytes()).await,
        Err(Fault::Invalid)
    );
    for key in ["", "42", &"zz".repeat(32), &"4".repeat(65)] {
        assert_eq!(Vault::new(pool.clone(), key).err(), Some(Fault::Invalid));
    }
    finish(db, pool).await;
}

#[tokio::test]
async fn codex_runs_isolated_with_ephemeral_credentials() {
    let (db, pool) = migrated().await;
    let vault = Vault::new(pool.clone(), &test_key()).expect("valid key");
    vault
        .import(Provider::Codex, CODEX_AUTH.as_bytes())
        .await
        .expect("import codex");
    let fixture = Fixture::new();
    let cli = fixture.cli(
        &vault,
        Provider::Codex,
        "printf '  hello '\nprintf 'world\\n\\n'",
    );

    let (reply, streamed) = complete(&cli, "say hello").await;
    assert_eq!(reply, Ok("hello world".to_owned()));
    assert_eq!(streamed, "hello world");

    assert_eq!(
        fixture.record("argv"),
        format!("{}\n", CODEX_ARGS.join("\n"))
    );
    assert_eq!(fixture.record("stdin"), "say hello");
    assert_eq!(fixture.record("auth"), CODEX_AUTH);
    assert_eq!(fixture.record("authmode").trim(), "600");
    assert_eq!(fixture.record("dirmode").trim(), "700");
    assert_eq!(fixture.record("listing"), "auth.json\n");
    assert_eq!(fixture.record("worklisting"), "", "working directory empty");

    let env = fixture.env();
    let work = PathBuf::from(fixture.record("cwd").trim());
    let scratch = work.parent().expect("work has a parent");
    let runtime = fixture.runtime.canonicalize().expect("runtime exists");
    assert_eq!(scratch.parent(), Some(runtime.as_path()));
    assert!(work.ends_with("work"));
    let home = scratch.join("home").display().to_string();
    assert_eq!(env.get("HOME"), Some(&home));
    assert_eq!(
        env.get("TMPDIR"),
        Some(&scratch.join("tmp").display().to_string())
    );
    assert_eq!(env.get("CODEX_HOME"), Some(&home));
    let path = format!(
        "{}:/usr/local/bin:/usr/bin:/bin",
        fixture.root.join("bin").display()
    );
    assert_eq!(env.get("PATH"), Some(&path));
    for key in env.keys() {
        assert!(
            [
                "HOME",
                "TMPDIR",
                "CODEX_HOME",
                "PATH",
                "PWD",
                "SHLVL",
                "_",
                "OLDPWD"
            ]
            .contains(&key.as_str()),
            "unexpected inherited variable {key}"
        );
    }
    assert!(fixture.runtime_is_empty(), "scratch directory removed");
    finish(db, pool).await;
}

#[tokio::test]
async fn codex_refreshed_credentials_are_sealed_again() {
    let (db, pool) = migrated().await;
    let vault = Vault::new(pool.clone(), &test_key()).expect("valid key");
    vault
        .import(Provider::Codex, CODEX_AUTH.as_bytes())
        .await
        .expect("import codex");
    let fixture = Fixture::new();
    let refreshed = r#"{"tokens":{"access_token":"fake-refreshed-placeholder"}}"#;
    let cli = fixture.cli(
        &vault,
        Provider::Codex,
        &format!("printf '%s' '{refreshed}' > \"$CODEX_HOME/auth.json\"\necho ok"),
    );
    assert_eq!(complete(&cli, "one").await.0, Ok("ok".to_owned()));
    assert_eq!(fixture.record("auth"), CODEX_AUTH);
    assert_eq!(complete(&cli, "two").await.0, Ok("ok".to_owned()));
    assert_eq!(fixture.record("auth"), refreshed);

    // An invalid rewrite is not stored.
    let cli = fixture.cli(
        &vault,
        Provider::Codex,
        "echo broken > \"$CODEX_HOME/auth.json\"\necho ok",
    );
    assert_eq!(complete(&cli, "three").await.0, Ok("ok".to_owned()));
    assert_eq!(complete(&cli, "four").await.0, Ok("ok".to_owned()));
    assert_eq!(fixture.record("auth"), refreshed);
    finish(db, pool).await;
}

#[tokio::test]
async fn claude_gets_its_token_only_through_the_environment() {
    let (db, pool) = migrated().await;
    let vault = Vault::new(pool.clone(), &test_key()).expect("valid key");
    vault
        .import(Provider::Claude, format!("  {CLAUDE_TOKEN}\n").as_bytes())
        .await
        .expect("import claude");
    let fixture = Fixture::new();
    let cli = fixture.cli(&vault, Provider::Claude, "printf 'answer\\n'");

    assert_eq!(complete(&cli, "question").await.0, Ok("answer".to_owned()));
    assert_eq!(
        fixture.record("argv"),
        format!("{}\n", CLAUDE_ARGS.join("\n"))
    );
    assert_eq!(fixture.record("stdin"), "question");
    assert_eq!(fixture.record("listing"), "", "no credential file");
    assert_eq!(fixture.record("worklisting"), "");
    let env = fixture.env();
    let work = PathBuf::from(fixture.record("cwd").trim());
    let home = work.with_file_name("home").display().to_string();
    assert_eq!(
        env.get("CLAUDE_CODE_OAUTH_TOKEN").map(String::as_str),
        Some(CLAUDE_TOKEN)
    );
    assert_eq!(env.get("CLAUDE_CONFIG_DIR"), Some(&home));
    assert_eq!(env.get("HOME"), Some(&home));
    assert!(!env.contains_key("DATABASE_URL"));
    assert!(fixture.runtime_is_empty());
    finish(db, pool).await;
}

#[tokio::test]
async fn cli_failures_are_bounded_and_opaque() {
    let (db, pool) = migrated().await;
    let vault = Vault::new(pool.clone(), &test_key()).expect("valid key");
    let fixture = Fixture::new();

    // No stored credential: the CLI never starts.
    let cli = fixture.cli(&vault, Provider::Claude, "echo never");
    assert_eq!(complete(&cli, "hi").await.0, Err(Fault::Unavailable));
    assert!(!fixture.invoked());

    vault
        .import(Provider::Claude, CLAUDE_TOKEN.as_bytes())
        .await
        .expect("import claude");
    for prompt in ["", "  ", &"x".repeat(ai::MAX_PROMPT + 1)] {
        assert_eq!(complete(&cli, prompt).await.0, Err(Fault::Invalid));
    }
    assert!(!fixture.invoked());

    // A key other than the sealing one cannot open the credential.
    let foreign = Vault::new(pool.clone(), &other_key()).expect("valid key");
    let cli = fixture.cli(&foreign, Provider::Claude, "echo never");
    assert_eq!(complete(&cli, "hi").await.0, Err(Fault::Unavailable));
    assert!(!fixture.invoked());

    // Disk-backed scratch space is refused.
    let disk = Cli::new(
        vault.clone(),
        Provider::Claude,
        fixture.fake(Provider::Claude, "echo never"),
        fixture.root.clone(),
    );
    assert_eq!(complete(&disk, "hi").await.0, Err(Fault::Unavailable));
    assert!(!fixture.invoked());

    let failing = format!("printf '{CLAUDE_TOKEN}'\nexit 3");
    for body in [&failing[..], "printf '\\377\\376'", "true"] {
        let cli = fixture.cli(&vault, Provider::Claude, body);
        assert_eq!(complete(&cli, "hi").await.0, Err(Fault::Unavailable));
    }

    let cli = fixture.cli(
        &vault,
        Provider::Claude,
        "head -c 20000 /dev/zero | tr '\\000' x\nexec sleep 30",
    );
    let (reply, streamed) = complete(&cli, "long").await;
    assert_eq!(reply.as_ref().map(String::len), Ok(MAX_OUTPUT));
    assert_eq!(reply, Ok(streamed));

    let cli = fixture
        .cli(&vault, Provider::Claude, "exec sleep 30")
        .with_timeout(Duration::from_millis(300));
    let started = Instant::now();
    assert_eq!(complete(&cli, "slow").await.0, Err(Fault::Unavailable));
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(fixture.runtime_is_empty());
    finish(db, pool).await;
}

#[tokio::test]
async fn sealed_rows_are_bound_to_their_provider() {
    let (db, pool) = migrated().await;
    let vault = Vault::new(pool.clone(), &test_key()).expect("valid key");
    vault
        .import(Provider::Codex, br#"{"token":"fake"}"#)
        .await
        .expect("import codex");
    sqlx::query(
        "INSERT INTO croffle.accounts (provider, nonce, sealed) \
         SELECT 'claude', nonce, sealed FROM croffle.accounts WHERE provider = 'codex'",
    )
    .execute(&pool)
    .await
    .expect("copy row");
    let fixture = Fixture::new();
    let cli = fixture.cli(&vault, Provider::Claude, "echo never");
    assert_eq!(complete(&cli, "hi").await.0, Err(Fault::Unavailable));
    assert!(!fixture.invoked());
    let adapter: Arc<dyn Adapter> = Arc::new(fixture.cli(&vault, Provider::Codex, "echo ok"));
    assert_eq!(
        complete(adapter.as_ref(), "hi").await.0,
        Ok("ok".to_owned())
    );
    finish(db, pool).await;
}
