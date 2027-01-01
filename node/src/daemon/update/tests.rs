use super::*;
use std::os::unix::fs::PermissionsExt;

const TARGET: &str = "999999999.0.0";

fn private_home() -> tempfile::TempDir {
    let tmp = std::env::temp_dir().canonicalize().expect("temporary root");
    tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(tmp)
        .expect("private home")
}

fn script(report: &Path, marker: &str, crash: bool) -> Vec<u8> {
    format!("#!/bin/sh\n# {marker}\ntrap 'exit 0' TERM\nprintf '%s\\n%s\\n' \"$CROFFLE_NODE_SUPERVISOR\" \"$$\" > '{0}.new'\n/bin/mv '{0}.new' '{0}'\n{1}\n", report.display(), if crash { "exit 17" } else { "while :; do /bin/sleep 0.01; done" }).into_bytes()
}

fn executable(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).expect("write executable");
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("chmod");
}

async fn record(path: &Path, previous: &str, failed: bool) -> (Control, u32) {
    timeout(Duration::from_secs(3), async {
        loop {
            if let Ok(text) = fs::read_to_string(path) {
                let mut lines = text.lines();
                if let Some(control) = lines
                    .next()
                    .and_then(|line| serde_json::from_str::<Control>(line).ok())
                    && control.token != previous
                    && (!failed || !control.error.is_empty())
                    && let Some(pid) = lines.next().and_then(|line| line.parse().ok())
                {
                    return (control, pid);
                }
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("fake child reports its private link")
}

fn stop(pid: u32) {
    let pid =
        rustix::process::Pid::from_raw(i32::try_from(pid).expect("pid")).expect("nonzero pid");
    rustix::process::kill_process(pid, rustix::process::Signal::TERM).expect("stop our child");
}

async fn replacement(crash: bool, authenticate: bool) {
    let home = private_home();
    let exe = home.path().join("croffle");
    let report = home.path().join("child");
    let old = script(&report, "old", false);
    let new = script(&report, "new", crash);
    executable(&exe, &old);
    let workspace = Workspace::open(exe.clone()).expect("safe update workspace");
    let candidate = workspace.directory.join("verified-candidate");
    executable(&candidate, &new);
    let socket = home.path().join("control");
    let listener = UnixListener::bind(&socket).expect("private fake link");
    let control = Control {
        socket,
        token: String::new(),
        directory: Some(workspace.directory.clone()),
        target: String::new(),
        error: String::new(),
    };
    let task = tokio::spawn(async move {
        let result = supervise(
            Command::new(&workspace.exe),
            &listener,
            Some(&workspace),
            control,
            if authenticate {
                Duration::from_secs(3)
            } else {
                Duration::from_millis(40)
            },
        )
        .await;
        (result, workspace)
    });
    let (first, pid) = record(&report, "", false).await;
    let mut stale = first.clone();
    stale.token = "0".repeat(64);
    assert!(
        stale
            .authenticated(crate::release::version())
            .await
            .is_err(),
        "another child cannot authorize the handoff"
    );
    first
        .authenticated(crate::release::version())
        .await
        .expect("old child authenticated");
    let outside = home.path().join("do-not-delete");
    executable(&outside, b"outside sentinel");
    assert!(
        first.restart(TARGET, outside.clone()).await.is_err(),
        "outside candidate is refused before draining"
    );
    assert_eq!(
        fs::read(outside).expect("outside file preserved"),
        b"outside sentinel"
    );
    let lock = first
        .directory
        .as_ref()
        .expect("staging directory")
        .join("lock");
    assert!(
        first.restart(TARGET, lock.clone()).await.is_err(),
        "reserved state is not a candidate"
    );
    assert!(
        lock.exists(),
        "rejected requests must not unlink the supervisor lock"
    );
    first
        .restart(TARGET, candidate)
        .await
        .expect("explicit verified update accepted");
    stop(pid); // The old child completes its clean drain.
    if authenticate {
        let (second, pid) = record(&report, &first.token, false).await;
        assert!(second.error.is_empty());
        assert_eq!(second.target, TARGET);
        assert!(
            second.authenticated("1.0.0").await.is_err(),
            "wrong-version ready must not commit"
        );
        second
            .authenticated(TARGET)
            .await
            .expect("authenticated new child");
        assert_eq!(fs::read(&exe).expect("installed executable"), new);
        assert!(
            !exe.with_file_name("croffle.update").join("backup").exists(),
            "successful reconnect releases rollback inode"
        );
        stop(pid);
    } else {
        let (restored, pid) = record(&report, &first.token, true).await;
        assert_eq!(restored.target, TARGET);
        assert!(restored.error.contains(if crash {
            "exited"
        } else {
            "did not authenticate"
        }));
        assert_eq!(fs::read(&exe).expect("restored executable"), old);
        restored
            .authenticated(crate::release::version())
            .await
            .expect("old child reconnects after rollback");
        stop(pid);
    }
    let (result, workspace) = timeout(Duration::from_secs(3), task)
        .await
        .expect("supervisor ends")
        .expect("supervisor task");
    result.expect("clean daemon stop");
    assert!(
        workspace
            .recover()
            .expect("journal is reconciled")
            .is_none()
    );
}

#[tokio::test]
async fn verified_swap_commits_only_after_authenticated_matching_child_reconnect() {
    replacement(false, true).await;
}

#[tokio::test]
async fn crashing_replacement_restores_old_binary_and_starts_old_child() {
    replacement(true, false).await;
}

#[tokio::test]
async fn reconnect_timeout_restores_old_binary_and_starts_old_child() {
    replacement(false, false).await;
}

#[test]
fn parent_crash_recovers_uncommitted_swap_before_another_child_starts() {
    let home = private_home();
    let exe = home.path().join("croffle");
    executable(&exe, b"old verified executable");
    let workspace = Workspace::open(exe.clone()).expect("workspace");
    let candidate = workspace.directory.join("verified-candidate");
    executable(&candidate, b"new verified executable");
    workspace.install(&candidate, TARGET).expect("atomic swap");
    assert_eq!(
        fs::read(&exe).expect("new executable"),
        b"new verified executable"
    );
    drop(workspace); // Simulate losing the original daemon parent before ready.
    let workspace = Workspace::open(exe.clone()).expect("next service start");
    let (target, error) = workspace
        .recover()
        .expect("recover")
        .expect("rollback report");
    assert_eq!(target, TARGET);
    assert!(error.contains("stopped before authenticated reconnect"));
    assert_eq!(fs::read(exe).expect("restored"), b"old verified executable");
}

#[test]
fn startup_finishes_a_rollback_interrupted_after_atomic_restore() {
    let home = private_home();
    let exe = home.path().join("croffle");
    executable(&exe, b"old");
    let workspace = Workspace::open(exe.clone()).expect("workspace");
    let candidate = workspace.directory.join("verified-candidate");
    executable(&candidate, b"new");
    workspace.install(&candidate, TARGET).expect("swap");
    fs::rename(workspace.directory.join("backup"), &exe).expect("restore before parent crashes");
    let (target, _) = workspace
        .recover()
        .expect("reconcile rollback")
        .expect("failed update");
    assert_eq!(target, TARGET);
    assert_eq!(fs::read(exe).expect("restored"), b"old");
    assert!(workspace.recover().expect("reconciled").is_none());
}

#[test]
fn pre_swap_crash_releases_same_inode_backup_so_an_update_can_be_retried() {
    use std::os::unix::fs::MetadataExt;
    let home = private_home();
    let exe = home.path().join("croffle");
    executable(&exe, b"old");
    let workspace = Workspace::open(exe.clone()).expect("workspace");
    let original = fs::metadata(&exe).expect("original inode");
    fs::hard_link(&exe, workspace.directory.join("backup")).expect("saved original before swap");
    let journal = workspace.directory.join("journal");
    fs::write(
        &journal,
        serde_json::to_vec(&serde_json::json!({
            "target": TARGET, "committed": false,
            "old_device": original.dev(), "old_inode": original.ino(),
        }))
        .expect("journal"),
    )
    .expect("persist pending transaction");
    fs::set_permissions(&journal, fs::Permissions::from_mode(0o600)).expect("private journal");
    workspace
        .recover()
        .expect("recover pre-swap crash")
        .expect("failed update");
    assert!(!workspace.directory.join("backup").exists());
    let candidate = workspace.directory.join("verified-candidate");
    executable(&candidate, b"new");
    workspace
        .install(&candidate, TARGET)
        .expect("explicit retry can install");
    workspace.rollback().expect("retry can still roll back");
    assert_eq!(fs::read(&exe).expect("restored old executable"), b"old");
    assert!(!workspace.directory.join("backup").exists());
}

#[test]
fn crash_recovery_never_restores_a_backup_with_a_different_inode() {
    let home = private_home();
    let exe = home.path().join("croffle");
    executable(&exe, b"old");
    let workspace = Workspace::open(exe.clone()).expect("workspace");
    let candidate = workspace.directory.join("verified-candidate");
    executable(&candidate, b"new");
    workspace.install(&candidate, TARGET).expect("swap");
    let backup = workspace.directory.join("backup");
    let foreign = workspace.directory.join("not-the-original");
    executable(&foreign, b"wrong original");
    fs::rename(foreign, &backup).expect("replace backup with another inode");
    assert!(
        workspace.recover().is_err(),
        "the journal must identify the saved inode"
    );
    assert_eq!(
        fs::read(exe).expect("do not restore unrecognized inode"),
        b"new"
    );
}

#[test]
fn writable_by_others_executable_or_parent_cannot_enable_updates() {
    let home = private_home();
    let exe = home.path().join("croffle");
    executable(&exe, b"old");
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o777)).expect("loose executable");
    assert!(Workspace::open(exe.clone()).is_err());
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).expect("safe executable");
    fs::set_permissions(home.path(), fs::Permissions::from_mode(0o777)).expect("loose directory");
    assert!(Workspace::open(exe).is_err());
    fs::set_permissions(home.path(), fs::Permissions::from_mode(0o700))
        .expect("restore private directory");
}

#[test]
fn unsafe_install_paths_cannot_replace_the_running_executable() {
    let home = private_home();
    let exe = home.path().join("croffle");
    executable(&exe, b"old");
    let workspace = Workspace::open(exe.clone()).expect("workspace");
    let foreign = home.path().join("outside");
    executable(&foreign, b"untrusted");
    assert!(workspace.install(&foreign, TARGET).is_err());
    assert!(workspace.discard(&foreign).is_err());
    assert_eq!(
        fs::read(&foreign).expect("outside file remains"),
        b"untrusted"
    );
    let journal = workspace.directory.join("journal");
    executable(&journal, b"journal sentinel");
    assert!(workspace.discard(&journal).is_err());
    assert_eq!(
        fs::read(journal).expect("reserved file remains"),
        b"journal sentinel"
    );
    let link = workspace.directory.join("symlink");
    std::os::unix::fs::symlink(&foreign, &link).expect("symlink");
    assert!(workspace.install(&link, TARGET).is_err());
    assert!(workspace.discard(&link).is_err());
    assert!(
        fs::symlink_metadata(&link)
            .expect("symlink remains")
            .is_symlink()
    );
    let hard = workspace.directory.join("hardlink");
    fs::hard_link(&foreign, &hard).expect("hard link");
    assert!(workspace.install(&hard, TARGET).is_err());
    assert!(workspace.discard(&hard).is_err());
    assert!(hard.exists());
    assert_eq!(fs::read(exe).expect("unchanged"), b"old");
}
