//! Keep the original daemon parent under systemd/launchd while a verified
//! replacement child proves it can authenticate. A failed trial never removes
//! the old executable. No service-manager command is needed during an update.
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::net::UnixListener;
use tokio::process::{Child, Command};
use tokio::time::{Instant, timeout};

use super::transaction::Workspace;
use crate::update::CONTROL_ENV;
use crate::update::control::{Control, Message, receive};

#[cfg(test)]
mod tests;

const RECONNECT: Duration = Duration::from_secs(60);
const DRAIN: Duration = Duration::from_secs(15);

struct PrivateDirectory(PathBuf);
impl Drop for PrivateDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn nonce() -> Result<String, String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "could not create private supervisor identity")?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(super) fn run(command: std::process::Command) -> Result<(), String> {
    let exe = PathBuf::from(command.get_program());
    let workspace = if cfg!(any(target_os = "linux", target_os = "macos")) {
        Workspace::open(exe).ok()
    } else {
        None
    };
    let recovered = workspace
        .as_ref()
        .map(Workspace::recover)
        .transpose()?
        .flatten();
    let directory = Path::new("/tmp").join(format!("croffle-supervisor-{}", nonce()?));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&directory)
        .map_err(|_| "could not create private daemon supervisor directory")?;
    let directory = PrivateDirectory(directory);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "could not start daemon supervisor")?;
    runtime.block_on(async {
        let listener = UnixListener::bind(directory.0.join("control"))
            .map_err(|_| "could not bind private daemon supervisor socket")?;
        let control = Control {
            socket: directory.0.join("control"),
            token: String::new(),
            directory: workspace
                .as_ref()
                .map(|workspace| workspace.directory.clone()),
            target: recovered
                .as_ref()
                .map_or_else(String::new, |(target, _)| target.clone()),
            error: recovered.map_or_else(String::new, |(_, error)| error),
        };
        supervise(
            Command::from(command),
            &listener,
            workspace.as_ref(),
            control,
            RECONNECT,
        )
        .await
    })
}

async fn terminate(child: &mut Child) {
    if let Some(pid) = child
        .id()
        .and_then(|pid| i32::try_from(pid).ok())
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
    }
    if !matches!(timeout(DRAIN, child.wait()).await, Ok(Ok(_))) {
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

async fn supervise(
    mut command: Command,
    listener: &UnixListener,
    workspace: Option<&Workspace>,
    mut control: Control,
    reconnect: Duration,
) -> Result<(), String> {
    let stop = crate::shutdown::signal()?;
    tokio::pin!(stop);
    let mut trial: Option<String> = None;
    let mut current_version = crate::release::version().to_owned();
    loop {
        control.token = nonce()?;
        command.env(
            CONTROL_ENV,
            serde_json::to_string(&control).map_err(|_| "could not describe daemon supervisor")?,
        );
        command.kill_on_drop(true);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(_) if trial.is_some() => {
                workspace.ok_or("missing update workspace")?.rollback()?;
                trial = None;
                control.error =
                    "the new node could not start; restored the previous version".to_owned();
                continue;
            }
            Err(_) => return Err("could not start the daemon node child".to_owned()),
        };
        let deadline = Instant::now() + reconnect;
        let mut authenticated = false;
        loop {
            tokio::select! {
                biased;
                _ = &mut stop => {
                    terminate(&mut child).await;
                    if trial.is_some() { workspace.ok_or("missing update workspace")?.rollback()?; }
                    return Ok(());
                }
                ended = child.wait() => {
                    if trial.take().is_some() {
                        workspace.ok_or("missing update workspace")?.rollback()?;
                        control.error = "the new node exited before authenticated reconnect; restored the previous version".to_owned();
                        break;
                    }
                    return match ended {
                        Ok(status) if status.success() => Ok(()),
                        _ => Err("the daemon node child stopped unexpectedly".to_owned()),
                    };
                }
                _ = tokio::time::sleep_until(deadline), if trial.is_some() => {
                    terminate(&mut child).await;
                    workspace.ok_or("missing update workspace")?.rollback()?;
                    trial = None;
                    control.error = "the new node did not authenticate within 60 seconds; restored the previous version".to_owned();
                    break;
                }
                accepted = listener.accept() => {
                    let Ok((mut socket, _)) = accepted else {
                        terminate(&mut child).await;
                        return Err("the daemon supervisor socket failed".to_owned());
                    };
                    let message = receive(&mut socket).await;
                    let Ok(message) = message else { continue; };
                    if message.token() != control.token {
                        let _ = socket.write_all(&[0]).await;
                        continue;
                    }
                    match message {
                        Message::Ready { version, .. } => {
                            if trial.as_ref().is_some_and(|target| *target != version) {
                                let _ = socket.write_all(&[0]).await;
                                continue;
                            }
                            if let Some(target) = &trial {
                                if let Err(error) = workspace.ok_or("missing update workspace")?.commit(target) {
                                    terminate(&mut child).await;
                                    workspace.ok_or("missing update workspace")?.rollback()?;
                                    trial = None;
                                    control.error = error;
                                    break;
                                }
                                trial = None;
                            }
                            current_version = version;
                            authenticated = true;
                            let _ = socket.write_all(&[1]).await;
                        }
                        Message::Update { version, candidate, .. } => {
                            let allowed = authenticated && trial.is_none()
                                && workspace.is_some_and(|workspace| workspace.candidate_metadata(&candidate).is_ok())
                                && crate::release::validate_upgrade(&current_version, &version).is_ok();
                            if !allowed {
                                let _ = socket.write_all(&[0]).await;
                                continue;
                            }
                            let _ = socket.write_all(&[1]).await;
                            // The child has already gated and drained its work. It exits
                            // itself only after this acknowledgement and link cleanup.
                            tokio::select! {
                                _ = &mut stop => { terminate(&mut child).await; return Ok(()); }
                                ended = timeout(DRAIN, child.wait()) => {
                                    if !matches!(ended, Ok(Ok(status)) if status.success()) {
                                        terminate(&mut child).await;
                                        let _ = workspace.ok_or("missing update workspace")?.discard(&candidate);
                                        control.target = version;
                                        control.error = "the old node did not drain cleanly; kept the previous version".to_owned();
                                        break;
                                    }
                                }
                            }
                            control.target = version.clone();
                            let workspace = workspace.ok_or("missing update workspace")?;
                            match workspace.install(&candidate, &version) {
                                Ok(()) => {
                                    trial = Some(version);
                                    control.error.clear();
                                }
                                Err(error) => {
                                    let _ = workspace.discard(&candidate);
                                    control.error = error;
                                }
                            }
                            break;
                        }
                    }
                }
            }
        }
    }
}
