//! Windows: the Task Scheduler task `croffle-<user SID>`, which starts when
//! that user signs in, with the user's ordinary rights.
//!
//! Like [`crate::acl`], it runs a constant script in Windows PowerShell and
//! passes values only through environment variables. The script answers in
//! Base64, as the console's code page could not hold every path.
//!
//! The task runs `croffle daemon run` in a console without a window, made by
//! `conhost.exe --headless`. That process cannot become `croffle run`, so it
//! stays as its supervisor, sharing the console: when the task is stopped the
//! console closes, both get `CTRL_CLOSE`, and the node ends by itself (see
//! [`crate::shutdown`]). If the supervisor is killed instead, its job object
//! takes the node along.
//!
//! NOT VERIFIED on a real Windows: all of the above, that a user without
//! administrator rights may register the task, and that Task Scheduler stops
//! `conhost.exe` in a way that closes its console.

use super::Service;

/// Exit status 3 means there is no such task, 5 a failure explained in the
/// output, 0 success. It looks through all tasks, because asking for a
/// missing one by name is an error like any other.
const SCRIPT: &str = r"$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
function Say($text) {
    [Console]::Out.Write([Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes([string]$text)))
}
try {
    $mode = $env:CROFFLE_TASK_MODE
    $me = [System.Security.Principal.WindowsIdentity]::GetCurrent()
    $name = 'croffle-' + $me.User.Value
    $task = Get-ScheduledTask | Where-Object { $_.TaskPath -eq '\' -and $_.TaskName -eq $name }
    if ($mode -eq 'register') {
        if ($task) { Stop-ScheduledTask -TaskPath '\' -TaskName $name }
        $action = New-ScheduledTaskAction -Execute '%SystemRoot%\System32\conhost.exe' -Argument $env:CROFFLE_TASK_ARGUMENTS
        $trigger = New-ScheduledTaskTrigger -AtLogOn -User $me.Name
        $principal = New-ScheduledTaskPrincipal -UserId $me.Name -LogonType Interactive -RunLevel Limited
        $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew -StartWhenAvailable
        [void](Register-ScheduledTask -TaskPath '\' -TaskName $name -Description 'Croffle node' -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force)
        exit 0
    }
    if (-not $task) { exit 3 }
    if ($mode -eq 'query') { Say ([string]$task.State + [char]10 + @($task.Actions)[0].Arguments) }
    if ($mode -eq 'start') { Start-ScheduledTask -TaskPath '\' -TaskName $name }
    if ($mode -eq 'stop' -or $mode -eq 'unregister') { Stop-ScheduledTask -TaskPath '\' -TaskName $name }
    if ($mode -eq 'unregister') { Unregister-ScheduledTask -TaskPath '\' -TaskName $name -Confirm:$false }
    exit 0
} catch {
    Say $_.Exception.Message
    exit 5
}
";

const HEADLESS: &str = "--headless ";
const RUN: &str = " daemon run ";

/// The arguments of `conhost.exe` that run `service`.
fn arguments(service: &Service) -> Result<String, String> {
    Ok(format!(
        "{HEADLESS}{}{RUN}{}",
        quote(&service.exe)?,
        quote(&service.state)?
    ))
}

/// `path` as one argument. Task Scheduler expands `%NAME%` and `$(Arg0)` in
/// arguments and has no way to escape them, so a path with them is refused.
fn quote(path: &str) -> Result<String, String> {
    if path.contains('"') || path.contains("$(") || path.matches('%').count() > 1 {
        return Err(format!(
            "Task Scheduler cannot use the path {path}; move it to one without quotes, `$(`, or \
             more than one percent sign"
        ));
    }
    // Backslashes before the closing quote would escape it.
    let end = path.len() - path.trim_end_matches('\\').len();
    Ok(format!("\"{path}{}\"", "\\".repeat(end)))
}

/// The service in arguments made by [`arguments`].
fn parse(arguments: &str) -> Option<Service> {
    let quoted = arguments
        .strip_prefix(HEADLESS)?
        .strip_prefix('"')?
        .strip_suffix('"')?;
    let (exe, state) = quoted.split_once(&format!("\"{RUN}\""))?;
    let path = |quoted: &str| {
        let path = quoted.trim_end_matches('\\');
        let end = (quoted.len() - path.len()) / 2;
        (!path.contains('"')).then(|| format!("{path}{}", "\\".repeat(end)))
    };
    Some(Service {
        exe: path(exe)?,
        state: path(state)?,
    })
}

#[cfg(windows)]
pub(super) mod manager {
    use std::fs::File;
    use std::path::Path;
    use std::pin::pin;
    use std::process::Stdio;
    use std::time::Duration;

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use process_wrap::tokio::{ChildWrapper, CommandWrap, JobObject, KillOnDrop};
    use tokio::time::sleep;

    use super::super::{Installed, Service, Settings, is_locked, note, open_log};
    use super::{SCRIPT, arguments, parse};
    use crate::paths::{LOG, beside};

    const RESTART: Duration = Duration::from_secs(30);

    /// Runs [`SCRIPT`] in `mode`; `None` means there is no task.
    fn task(mode: &str, arguments: &str) -> Result<Option<String>, String> {
        const FAILED: &str = "Task Scheduler could not be used through Windows PowerShell, which \
                              must be available in full language mode";
        let output = crate::acl::powershell(SCRIPT)
            .ok_or(FAILED)?
            .env("CROFFLE_TASK_MODE", mode)
            .env("CROFFLE_TASK_ARGUMENTS", arguments)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|_| FAILED)?;
        let text = STANDARD
            .decode(output.stdout.trim_ascii())
            .ok()
            .and_then(|text| String::from_utf8(text).ok());
        match (output.status.code(), text) {
            (Some(0), Some(text)) => Ok(Some(text)),
            (Some(3), _) => Ok(None),
            (Some(5), Some(text)) => Err(format!("Task Scheduler failed: {}", text.trim())),
            _ => Err(FAILED.to_owned()),
        }
    }

    /// Waits a while for a stopped node to end: until then the new one would
    /// refuse to run and try again only after [`RESTART`].
    fn ended(service: &Service) {
        for _ in 0..40 {
            if !is_locked(Path::new(&service.state)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn start(service: &Service) -> Result<(), String> {
        ended(service);
        task("start", "")?
            .map(|_| ())
            .ok_or_else(|| "the task is gone".to_owned())
    }

    fn query() -> Result<Option<(String, String)>, String> {
        let Some(text) = task("query", "")? else {
            return Ok(None);
        };
        let (state, arguments) = text.split_once('\n').unwrap_or((&text, ""));
        Ok(Some((state.to_owned(), arguments.to_owned())))
    }

    pub(in super::super) fn registered() -> Result<Option<Service>, String> {
        query()?
            .map(|(_, arguments)| {
                parse(&arguments).ok_or_else(|| {
                    "the croffle task in Task Scheduler was changed; remove it there first"
                        .to_owned()
                })
            })
            .transpose()
    }

    /// The task also counts as running while its supervisor waits to start
    /// the node again, so the node's lock decides.
    pub(in super::super) fn running(service: &Service) -> Result<bool, String> {
        Ok(query()?.is_some_and(|(state, _)| state == "Running")
            && is_locked(Path::new(&service.state)))
    }

    pub(in super::super) fn install(
        service: &Service,
        before: Option<&Service>,
    ) -> Result<Installed, String> {
        task("register", &arguments(service)?)?;
        if let Err(message) = start(service) {
            // The message matters, not whether this can be undone as well.
            let _ = match before.map(arguments) {
                Some(Ok(before)) => task("register", &before),
                _ => task("unregister", ""),
            };
            return Err(message);
        }
        Ok(Installed {
            started: true,
            at_boot: false,
            notes: Vec::new(),
        })
    }

    pub(in super::super) fn restart(service: &Service) -> Result<bool, String> {
        task("stop", "")?;
        start(service).map(|()| true)
    }

    pub(in super::super) fn uninstall(service: &Service) -> Result<(), String> {
        task("unregister", "")?;
        ended(service);
        Ok(())
    }

    pub(in super::super) fn log(service: &Service) -> String {
        beside(Path::new(&service.state), LOG).display().to_string()
    }

    /// Runs the node until it ends cleanly or the console closes, and starts
    /// it again after a failure.
    pub(in super::super) fn run(state: &Path) -> Result<(), String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "could not start the async runtime")?;
        runtime.block_on(async {
            // Without a handler this process would end at once, and its job
            // would take the node along before it has closed its browsers.
            let mut closing = pin!(crate::shutdown::signal()?);
            loop {
                // Without a log the node still runs.
                let log = open_log(state).ok();
                match spawn(state, log.as_ref()) {
                    Ok(mut node) => {
                        let status = tokio::select! {
                            status = node.wait() => status,
                            () = &mut closing => {
                                let _ = node.wait().await;
                                return Ok(());
                            }
                        };
                        if status.is_ok_and(|status| status.success()) {
                            return Ok(());
                        }
                    }
                    Err(message) => note(log.as_ref(), &message),
                }
                tokio::select! {
                    () = sleep(RESTART) => {}
                    () = &mut closing => return Ok(()),
                }
            }
        })
    }

    fn spawn(state: &Path, log: Option<&File>) -> Result<Box<dyn ChildWrapper>, String> {
        let mut command = Settings::load(state)?.command()?;
        let output = || match log {
            Some(log) => log.try_clone().map(Stdio::from),
            None => Ok(Stdio::null()),
        };
        let failed = |error| format!("could not start `croffle run`: {error}");
        command
            .env(crate::update::DAEMON_ENV, "1")
            .stdin(Stdio::null())
            .stdout(output().map_err(failed)?)
            .stderr(output().map_err(failed)?);
        let mut wrap = CommandWrap::from(tokio::process::Command::from(command));
        wrap.wrap(JobObject);
        wrap.wrap(KillOnDrop);
        wrap.spawn().map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(exe: &str, state: &str) -> Service {
        Service {
            exe: exe.to_owned(),
            state: state.to_owned(),
        }
    }

    #[test]
    fn arguments_keep_awkward_paths() {
        for (exe, state) in [
            (
                r"C:\Program Files\croffle.exe",
                r"C:\Users\한 é\100% $HOME & <b> 'q'\node.state",
            ),
            (r"C:\croffle.exe", r"C:\state\\"),
        ] {
            let text = arguments(&service(exe, state)).expect("arguments");
            assert_eq!(parse(&text), Some(service(exe, state)));
        }
        assert_eq!(
            arguments(&service(r"C:\a b\croffle.exe", r"C:\s\")).as_deref(),
            Ok(r#"--headless "C:\a b\croffle.exe" daemon run "C:\s\\""#)
        );
        for refused in [r"C:\%TEMP%\x", r"C:\$(Arg0)\x", "C:\\a\"b"] {
            assert!(arguments(&service(r"C:\croffle.exe", refused)).is_err());
            assert!(arguments(&service(refused, r"C:\s")).is_err());
        }
    }

    #[test]
    fn other_arguments_are_not_croffles() {
        for text in [
            "",
            r#""C:\croffle.exe" daemon run "C:\s""#,
            r#"--headless "C:\croffle.exe" run"#,
            r#"--headless "C:\croffle.exe" daemon run "C:\s" "x""#,
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    /// CreateProcess takes at most 32,767 characters.
    #[test]
    fn the_script_fits_a_command_line() {
        assert!(crate::acl::encoded(SCRIPT).len() < 30_000);
    }
}
