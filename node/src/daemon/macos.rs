//! macOS: the LaunchAgent `~/Library/LaunchAgents/dev.croffle.node.plist`,
//! which launchd runs from sign-in at the desktop, in the domain `gui/<uid>`.
//!
//! NOT VERIFIED on a real Mac. It relies on `launchctl print` failing for a
//! domain or service that does not exist and showing `state = running` for a
//! running one, and on `bootout` ending the node with `SIGTERM`.

use super::Service;

const LABEL: &str = "dev.croffle.node";

/// The property list of `service`. launchd starts it again after a failure,
/// but not sooner than 30 s after its last start.
fn plist(service: &Service) -> String {
    format!(
        "\
<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">
<plist version=\"1.0\">
<dict>
\t<key>Label</key>
\t<string>{LABEL}</string>
\t<key>ProgramArguments</key>
\t<array>
\t\t<string>{}</string>
\t\t<string>daemon</string>
\t\t<string>run</string>
\t\t<string>{}</string>
\t</array>
\t<key>RunAtLoad</key>
\t<true/>
\t<key>KeepAlive</key>
\t<dict>
\t\t<key>SuccessfulExit</key>
\t\t<false/>
\t</dict>
\t<key>ThrottleInterval</key>
\t<integer>30</integer>
</dict>
</plist>
",
        escape(&service.exe),
        escape(&service.state),
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The service in a property list made by [`plist`].
fn parse(plist: &str) -> Option<Service> {
    let (_, rest) = plist.split_once("<array>")?;
    let (array, _) = rest.split_once("</array>")?;
    let words: Vec<String> = array
        .split_terminator("</string>")
        .filter_map(|word| word.trim_start().strip_prefix("<string>"))
        .map(|word| {
            word.replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&")
        })
        .collect();
    match <[String; 4]>::try_from(words).ok()? {
        [exe, daemon, run, state] if daemon == "daemon" && run == "run" => {
            Some(Service { exe, state })
        }
        _ => None,
    }
}

/// Whether the output of `launchctl print` is that of a running service.
fn is_running(printed: &str) -> bool {
    printed.lines().any(|line| line.trim() == "state = running")
}

#[cfg(target_os = "macos")]
pub(super) mod manager {
    use std::ffi::OsStr;
    use std::fs::{self, File};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};
    use std::time::Duration;

    use super::super::{
        Installed, Service, Settings, directory, note, open_log, read_definition, reason, remove,
        write,
    };
    use super::{LABEL, is_running, parse, plist};
    use crate::paths::{LOG, beside};

    /// How often, and how far apart, to look again while launchd is busy.
    const TRIES: u32 = 40;
    const PAUSE: Duration = Duration::from_millis(250);

    fn path() -> Result<PathBuf, String> {
        let home = directory("HOME").ok_or("HOME is not set to an absolute path")?;
        Ok(home
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist")))
    }

    fn domain() -> String {
        format!("gui/{}", rustix::process::getuid().as_raw())
    }

    fn target() -> String {
        format!("{}/{LABEL}", domain())
    }

    fn launchctl<A: AsRef<OsStr>>(args: impl IntoIterator<Item = A>) -> Result<Output, String> {
        Command::new("/bin/launchctl")
            .env_remove(crate::update::CONTROL_ENV)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("launchctl could not start: {error}"))
    }

    fn exists(name: &str) -> Result<bool, String> {
        Ok(launchctl(["print", name])?.status.success())
    }

    /// Stops the service, if launchd has it, and waits until it is gone.
    fn unload() -> Result<(), String> {
        let target = target();
        if !exists(&target)? {
            return Ok(());
        }
        let output = launchctl(["bootout", &target])?;
        for _ in 0..TRIES {
            if !exists(&target)? {
                return Ok(());
            }
            std::thread::sleep(PAUSE);
        }
        Err(format!(
            "launchctl bootout did not stop the service: {}",
            reason(&output)
        ))
    }

    /// Starts the service, or returns false without a desktop session, as
    /// over SSH: launchd then loads it at the next sign-in.
    fn load(path: &Path) -> Result<bool, String> {
        let domain = domain();
        if !exists(&domain)? {
            return Ok(false);
        }
        // Only matters if it was disabled before; `bootstrap` tells then.
        launchctl(["enable", &target()])?;
        let mut tries = 0;
        loop {
            // Fails for a moment while an old job is still unloading.
            let output = launchctl([
                OsStr::new("bootstrap"),
                OsStr::new(&domain),
                path.as_os_str(),
            ])?;
            if output.status.success() {
                return Ok(true);
            }
            tries += 1;
            if tries == TRIES {
                return Err(format!("launchctl bootstrap failed: {}", reason(&output)));
            }
            std::thread::sleep(PAUSE);
        }
    }

    pub(in super::super) fn registered() -> Result<Option<Service>, String> {
        read_definition(&path()?, parse)
    }

    pub(in super::super) fn running(_: &Service) -> Result<bool, String> {
        let output = launchctl(["print", &target()])?;
        Ok(output.status.success() && is_running(&String::from_utf8_lossy(&output.stdout)))
    }

    pub(in super::super) fn install(
        service: &Service,
        _: Option<&Service>,
    ) -> Result<Installed, String> {
        let path = path()?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|_| format!("could not create {}", dir.display()))?;
        }
        let written = write(path.clone(), plist(service).as_bytes())?;
        match unload().and_then(|()| load(&path)) {
            Ok(started) => Ok(Installed {
                started,
                at_boot: false,
                notes: Vec::new(),
            }),
            Err(message) => {
                written.undo();
                Err(message)
            }
        }
    }

    pub(in super::super) fn restart(_: &Service) -> Result<bool, String> {
        unload()?;
        load(&path()?)
    }

    pub(in super::super) fn uninstall(_: &Service) -> Result<(), String> {
        unload()?;
        remove(&path()?)
    }

    pub(in super::super) fn log(service: &Service) -> String {
        beside(Path::new(&service.state), LOG).display().to_string()
    }

    pub(in super::super) fn run(state: &Path) -> Result<(), String> {
        // Without a log the node still runs.
        let log = open_log(state).ok();
        let result = start(state, log.as_ref()).and_then(super::super::update::run);
        if let Err(error) = &result {
            note(log.as_ref(), error);
        }
        result
    }

    fn start(state: &Path, log: Option<&File>) -> Result<Command, String> {
        let mut command = Settings::load(state)?.command()?;
        if let Some(log) = log {
            let output = || log.try_clone().map_err(|_| "could not open the log");
            command.stdout(output()?).stderr(output()?);
        }
        Ok(command)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::awkward;
    use super::*;

    #[test]
    fn property_lists_keep_awkward_paths() {
        for service in awkward() {
            assert_eq!(parse(&plist(&service)), Some(service));
        }
        let [_, second, third] = awkward().map(|service| plist(&service));
        assert!(
            second.contains(
                "<string>/home/é 한/100%h $HOME $$ ${X} &amp; &lt;b&gt; 'q'/node.state</string>"
            ),
            "{second}"
        );
        assert!(
            third.contains("<string>/a&amp;amp;b&lt;/string&gt;/croffle</string>"),
            "{third}"
        );
    }

    #[test]
    fn other_property_lists_are_not_croffles() {
        for plist in [
            "",
            "<array></array>",
            "<array><string>/croffle</string><string>run</string></array>",
        ] {
            assert_eq!(parse(plist), None, "{plist}");
        }
    }

    #[test]
    fn only_a_running_service_counts_as_running() {
        assert!(is_running(
            "gui/501/dev.croffle.node = {\n\tstate = running\n\tpid = 7\n}\n"
        ));
        assert!(!is_running(
            "gui/501/dev.croffle.node = {\n\tstate = not running\n}\n"
        ));
    }
}
