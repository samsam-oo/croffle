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
        Some("--fixture-hold") => {
            unix::hold(&std::path::PathBuf::from(args.next().expect("socket")))
        }
        _ => {
            // A direct invocation with no operator profile cannot opt itself
            // in through inherited reader settings or command line options.
            let denied = std::process::Command::new(std::env::current_exe().expect("host"))
                .arg(croffle_provider::WORKER)
                .env_clear()
                .output()
                .expect("launch without a profile");
            assert_eq!(denied.status.code(), Some(1));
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

    use croffle_provider::{Config, Registry};
    use tokio::io::AsyncReadExt;
    use tokio::net::UnixListener;
    use tokio::time::timeout;

    pub fn exercise() {
        let exe = std::env::current_exe().expect("host");
        let dir = tempfile::tempdir().expect("private directory");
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

    pub fn hold(socket: &Path) -> ExitCode {
        let mut pipe = std::os::unix::net::UnixStream::connect(socket).expect("connect");
        let _ = pipe.read(&mut [0]);
        ExitCode::FAILURE
    }
}
