//! Explicit, negotiated node updates. The daemon supervisor owns replacement;
//! the serving child only downloads a verified candidate and drains its work.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::wire::Frame;

#[cfg(unix)]
pub(crate) mod control;
#[cfg(test)]
mod tests;

/// Private capability of the serving child only, never another subprocess.
pub(crate) const CONTROL_ENV: &str = "CROFFLE_NODE_SUPERVISOR";

#[cfg(windows)]
pub(crate) const DAEMON_ENV: &str = "CROFFLE_NODE_DAEMON";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub version: String,
    pub force: bool,
}

#[derive(Clone, Serialize)]
struct Status {
    version: &'static str,
    platform: &'static str,
    daemon: bool,
    can_update: bool,
    busy: bool,
    state: String,
    target: String,
    error: String,
}

pub(crate) struct Prepared {
    path: PathBuf,
    transferred: bool,
}

impl Drop for Prepared {
    fn drop(&mut self) {
        if !self.transferred {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub(crate) struct Runtime {
    status: Mutex<Status>,
    #[cfg(unix)]
    control: Option<control::Control>,
}

impl Runtime {
    pub fn new(standalone: bool) -> Self {
        #[cfg(unix)]
        let control = standalone.then(control::Control::from_env).flatten();
        #[cfg(unix)]
        let (daemon, can_update, target, error) =
            control
                .as_ref()
                .map_or((false, false, String::new(), String::new()), |control| {
                    (
                        true,
                        control.directory.is_some()
                            && matches!(
                                crate::release::platform(),
                                "linux-x86_64" | "linux-aarch64" | "macos-x86_64" | "macos-aarch64"
                            ),
                        control.target.clone(),
                        control.error.clone(),
                    )
                });
        #[cfg(not(unix))]
        let (daemon, can_update, target, error) = {
            #[cfg(windows)]
            let daemon =
                standalone && std::env::var_os(DAEMON_ENV).is_some_and(|value| value == "1");
            #[cfg(not(windows))]
            let daemon = {
                let _ = standalone;
                false
            };
            (daemon, false, String::new(), String::new())
        };
        let state = if !error.is_empty() {
            "failed"
        } else if !target.is_empty() {
            "done"
        } else {
            "idle"
        };
        Self {
            status: Mutex::new(Status {
                version: crate::release::version(),
                platform: crate::release::platform(),
                daemon,
                can_update,
                busy: false,
                state: state.to_owned(),
                target,
                error,
            }),
            #[cfg(unix)]
            control,
        }
    }

    fn status(&self) -> std::sync::MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn announce(&self, tx: &mpsc::Sender<Frame>, busy: bool) {
        let mut status = self.status();
        status.busy = busy;
        if matches!(status.state.as_str(), "idle" | "busy") && status.error.is_empty() {
            status.state = if busy { "busy" } else { "idle" }.to_owned();
        }
        let _ = tx.try_send(Frame {
            kind: "update_status".to_owned(),
            text: serde_json::to_string(&*status).expect("serializable update status"),
            ..Frame::default()
        });
    }

    pub fn set(&self, state: &str, target: &str, error: &str) {
        let mut status = self.status();
        status.state = state.to_owned();
        status.target = target.to_owned();
        status.error = error.to_owned();
    }

    /// Called on the sole admission loop, before any further task can start.
    pub fn admit(&self, request: &Request, busy: bool) -> Result<(), String> {
        crate::release::validate_upgrade(crate::release::version(), &request.version)?;
        if !self.status().can_update {
            return Err("updates require a writable Linux or macOS daemon installation".to_owned());
        }
        if busy && !request.force {
            return Err("node is busy; explicit force is required".to_owned());
        }
        self.set("downloading", &request.version, "");
        Ok(())
    }

    pub async fn prepare(
        &self,
        version: &str,
        tx: &mpsc::Sender<Frame>,
    ) -> Result<Prepared, String> {
        #[cfg(unix)]
        {
            let directory = self
                .control
                .as_ref()
                .and_then(|control| control.directory.as_deref())
                .ok_or("the daemon cannot replace this executable")?;
            let path = crate::release::prepare(version, directory, || {
                self.set("verifying", version, "");
                self.announce(tx, true);
            })
            .await?;
            Ok(Prepared {
                path,
                transferred: false,
            })
        }
        #[cfg(not(unix))]
        {
            let _ = (version, tx);
            Err("this platform does not support daemon updates".to_owned())
        }
    }

    /// The supervisor must observe authentication, not merely process startup.
    pub async fn authenticated(&self) -> Result<(), String> {
        #[cfg(unix)]
        if let Some(control) = &self.control {
            control.authenticated(crate::release::version()).await?;
        }
        Ok(())
    }

    pub async fn restart(&self, target: &str, mut candidate: Prepared) -> Result<(), String> {
        #[cfg(unix)]
        if let Some(control) = &self.control {
            control.restart(target, candidate.path.clone()).await?;
            candidate.transferred = true;
            return Ok(());
        }
        let _ = (target, &mut candidate);
        Err("the daemon supervisor is unavailable".to_owned())
    }

    pub fn interrupted(&self) {
        let mut status = self.status();
        if matches!(status.state.as_str(), "downloading" | "verifying") {
            status.state = "failed".to_owned();
            status.error = "engine disconnected before the update could restart".to_owned();
        }
    }
}
