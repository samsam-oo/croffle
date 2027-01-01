//! Linux: the systemd user unit `croffle.service` below
//! `$XDG_CONFIG_HOME/systemd/user` or `~/.config/systemd/user`.
//!
//! `systemctl` and `loginctl` are found through `PATH`, as not every
//! distribution has them in `/usr/bin`.

use super::Service;

/// The unit file of `service`. `KillMode=mixed` sends the stop signal to the
/// node alone, so that it can close its browsers before the rest is killed.
fn unit(service: &Service) -> String {
    format!(
        "\
# Written by `croffle daemon install`; `croffle daemon uninstall` removes it.
[Unit]
Description=Croffle node
StartLimitIntervalSec=0

[Service]
ExecStart={} daemon run {}
Restart=on-failure
RestartSec=30
KillMode=mixed

[Install]
WantedBy=default.target
",
        // systemd expands variables in the arguments, but not in the path of
        // the executable, where `$$` would stay as it is.
        quote(&service.exe),
        quote(&service.state.replace('$', "$$")),
    )
}

/// `text` as one word of `ExecStart`.
fn quote(text: &str) -> String {
    let text = text
        .replace('\\', r"\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    format!("\"{text}\"")
}

/// The service in a unit file made by [`unit`].
fn parse(unit: &str) -> Option<Service> {
    let line = unit
        .lines()
        .find_map(|line| line.strip_prefix("ExecStart="))?;
    let (exe, rest) = unquote(line)?;
    let (state, rest) = unquote(rest.strip_prefix(" daemon run ")?)?;
    rest.is_empty().then(|| Service {
        exe,
        state: state.replace("$$", "$"),
    })
}

/// The word that starts `text`, undoing [`quote`], and what follows it.
fn unquote(text: &str) -> Option<(String, &str)> {
    let text = text.strip_prefix('"')?;
    let mut word = String::new();
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return Some((word.replace("%%", "%"), &text[at + 1..])),
            '\\' => word.push(chars.next()?.1),
            _ => word.push(c),
        }
    }
    None
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(super) mod manager {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};
    use std::time::Duration;

    use super::super::{
        Installed, Service, Settings, directory, read_definition, reason, remove, write,
    };
    use super::{parse, unit};

    const UNIT: &str = "croffle.service";

    /// Where systemd looks for the units of this user.
    fn path() -> Result<PathBuf, String> {
        let config = directory("XDG_CONFIG_HOME")
            .or_else(|| directory("HOME").map(|home| home.join(".config")))
            .ok_or("HOME is not set to an absolute path")?;
        Ok(config.join("systemd/user").join(UNIT))
    }

    /// `name` from an absolute directory in `PATH`; never from the default
    /// path that the C library uses when `PATH` is unset.
    fn tool(name: &str) -> Result<Command, String> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let program = std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(name))
            .find(|program| program.is_file())
            .ok_or_else(|| format!("{name} was not found"))?;
        let mut command = Command::new(program);
        command
            .env_remove(crate::update::CONTROL_ENV)
            .stdin(Stdio::null());
        Ok(command)
    }

    /// Where the user manager's sockets are when `XDG_RUNTIME_DIR` does not
    /// say so, as after `su` or in a cron job.
    fn runtime_dir() -> Option<PathBuf> {
        std::env::var_os("XDG_RUNTIME_DIR")
            .is_none_or(|dir| dir.is_empty())
            .then(|| format!("/run/user/{}", rustix::process::getuid().as_raw()).into())
    }

    fn systemctl(args: &[&str]) -> Result<Output, String> {
        let mut command = tool("systemctl")?;
        command.arg("--user").args(args);
        if let Some(dir) = runtime_dir().filter(|dir| dir.is_dir()) {
            command.env("XDG_RUNTIME_DIR", dir);
        }
        command
            .output()
            .map_err(|error| format!("systemctl could not start: {error}"))
    }

    fn done(args: &[&str]) -> Result<(), String> {
        let output = systemctl(args)?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "systemctl --user {} failed: {}",
                args.join(" "),
                reason(&output)
            ))
        }
    }

    /// Lets the user manager run from boot and after sign-out. That may start
    /// it, which takes a moment.
    fn linger() -> Result<(), String> {
        let uid = rustix::process::getuid().as_raw().to_string();
        let output = tool("loginctl")?
            .args(["--no-ask-password", "enable-linger", &uid])
            .output()
            .map_err(|error| format!("loginctl could not start: {error}"))?;
        if !output.status.success() {
            return Err(reason(&output));
        }
        if let Some(socket) = runtime_dir().map(|dir| dir.join("systemd/private")) {
            for _ in 0..50 {
                if socket.exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Ok(())
    }

    pub(in super::super) fn registered() -> Result<Option<Service>, String> {
        read_definition(&path()?, parse)
    }

    pub(in super::super) fn running(_: &Service) -> Result<bool, String> {
        let output = systemctl(&["is-active", UNIT])?;
        // It prints the state unless it could not ask for it.
        if !output.status.success() && output.stdout.trim_ascii().is_empty() {
            return Err(format!(
                "the systemd user manager does not answer: {}",
                reason(&output)
            ));
        }
        Ok(output.status.success())
    }

    pub(in super::super) fn install(
        service: &Service,
        before: Option<&Service>,
    ) -> Result<Installed, String> {
        let path = path()?;
        let linger = linger();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|_| format!("could not create {}", dir.display()))?;
        }
        let written = write(path, unit(service).as_bytes())?;
        let started = done(&["daemon-reload"])
            .map_err(|error| {
                format!(
                    "the systemd user manager is not available, only `croffle run` works \
                     without it ({error})"
                )
            })
            .and_then(|()| done(&["enable", UNIT]))
            .and_then(|()| done(&["restart", UNIT]));
        if let Err(message) = started {
            // The message matters, not whether there was something to undo.
            if before.is_none() {
                let _ = systemctl(&["disable", "--now", UNIT]);
            }
            written.undo();
            let _ = systemctl(&["daemon-reload"]);
            return Err(message);
        }
        let at_boot = linger.is_ok();
        let notes = linger
            .err()
            .map(|error| {
                format!(
                    "it runs only while you are signed in, because `loginctl enable-linger` \
                     failed: {error}"
                )
            })
            .into_iter()
            .collect();
        Ok(Installed {
            started: true,
            at_boot,
            notes,
        })
    }

    pub(in super::super) fn restart(_: &Service) -> Result<bool, String> {
        done(&["restart", UNIT]).map(|()| true)
    }

    pub(in super::super) fn uninstall(_: &Service) -> Result<(), String> {
        done(&["disable", "--now", UNIT])?;
        remove(&path()?)?;
        // The unit is stopped and gone; a stale copy in memory is harmless.
        let _ = systemctl(&["daemon-reload"]);
        Ok(())
    }

    pub(in super::super) fn log(_: &Service) -> String {
        "journalctl --user -u croffle".to_owned()
    }

    pub(in super::super) fn run(state: &Path) -> Result<(), String> {
        super::super::update::run(Settings::load(state)?.command()?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::awkward;
    use super::*;

    #[test]
    fn units_keep_awkward_paths() {
        for service in awkward() {
            assert_eq!(parse(&unit(&service)), Some(service));
        }
        let [_, second, third] = awkward().map(|service| unit(&service));
        assert!(
            second.contains(
                "\nExecStart=\"/home/a b/50%%%% $HOME ${X} $$/croffle\" daemon run \
                 \"/home/é 한/100%%h $$HOME $$$$ $${X} & <b> 'q'/node.state\"\n"
            ),
            "{second}"
        );
        assert!(
            third.contains(r#" daemon run "/x\" daemon run \"\\\\y\\""#),
            "{third}"
        );
    }

    #[test]
    fn other_units_are_not_croffles() {
        for unit in [
            "",
            "[Service]\nExecStart=/usr/bin/croffle run\n",
            "[Service]\nExecStart=\"/usr/bin/croffle\" daemon run \"/s\" --more\n",
            "[Service]\nExecStart=\"/usr/bin/croffle\n",
        ] {
            assert_eq!(parse(unit), None, "{unit}");
        }
    }
}
