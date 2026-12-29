//! The Windows tray alone can register the current executable at sign-in.
//! The Run value is the setting: neither an app preference nor an engine
//! request can silently restore one the user removed.

#[cfg(windows)]
use super::{Action, Desktop, Item, Question, lock, refresh_menu};
#[cfg(windows)]
use tauri::{AppHandle, Manager as _};

/// A single quoted executable, without a shell, arguments or a server name.
/// Windows limits a Run command line to 260 UTF-16 units, quotes included.
fn command(exe: &str) -> Option<String> {
    if exe.is_empty()
        || exe.contains('"')
        || exe.chars().any(char::is_control)
        || exe.ends_with('\\')
        || exe.encode_utf16().count() + 2 > 260
    {
        return None;
    }
    Some(format!("\"{exe}\""))
}

#[cfg(windows)]
mod registry {
    use std::io::{self, ErrorKind};
    use winreg::enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE};
    use winreg::types::ToRegValue;
    use winreg::{RegKey, RegValue};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "croffle";

    fn executable() -> io::Result<String> {
        let exe = std::env::current_exe()?;
        exe.to_str()
            .and_then(super::command)
            .ok_or_else(|| ErrorKind::InvalidInput.into())
    }

    /// Never replace or delete another installation's registration. Compare
    /// the type and exact bytes so an expandable string isn't ours either.
    fn registered(key: &RegKey, expected: &RegValue<'_>) -> io::Result<bool> {
        match key.get_raw_value(NAME) {
            Ok(value) if &value == expected => Ok(true),
            Ok(_) => Err(ErrorKind::AlreadyExists.into()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(super) fn enabled() -> io::Result<bool> {
        let command = executable()?;
        match RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN, KEY_QUERY_VALUE) {
            Ok(key) => registered(&key, &command.to_reg_value()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(super) fn set(enable: bool) -> io::Result<()> {
        let command = executable()?;
        let expected = command.to_reg_value();
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let flags = KEY_QUERY_VALUE | KEY_SET_VALUE;
        let key = if enable {
            user.create_subkey_with_flags(RUN, flags)?.0
        } else {
            match user.open_subkey_with_flags(RUN, flags) {
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
                result => result?,
            }
        };
        if registered(&key, &expected)? == enable {
            return Ok(());
        }
        if enable {
            key.set_raw_value(NAME, &expected)
        } else {
            key.delete_value(NAME)
        }
    }
}

#[cfg(windows)]
pub(super) fn item() -> Item {
    match registry::enabled() {
        Ok(false) => Item::Action(Action::LoginOn, "Start at login…"),
        Ok(true) => Item::Action(Action::LoginOff, "Turn off Start at login"),
        Err(_) => Item::Text("Start at login unavailable"),
    }
}

#[cfg(windows)]
pub(super) fn refresh(app: &AppHandle) {
    let desktop = app.state::<Desktop>();
    let mut current = lock(&desktop.login);
    let next = item();
    if *current != next {
        *current = next;
        refresh_menu(app);
    }
}

#[cfg(windows)]
pub(super) fn change(app: &AppHandle, enable: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if enable {
            let desktop = app.state::<Desktop>();
            desktop.dismiss_notice();
            let question = Question {
                title: "Start Croffle at Windows login?",
                accept: Some("Start at login"),
                details: Vec::new(),
                paragraphs: vec![
                    "Croffle will open automatically when you sign in to this Windows account."
                        .into(),
                    "A linked node you left on can start again without asking. Bots and paired \
                     devices may then use this computer with the access you allowed."
                        .into(),
                    "Choose “Stop node” to keep the node off. To stop opening Croffle at login, \
                     choose “Turn off Start at login” in the tray."
                        .into(),
                ],
            };
            if desktop.present(&app, question, || Ok(())).await.is_err() {
                return;
            }
        }
        let saved = registry::set(enable);
        refresh(&app);
        if saved.is_err() {
            rfd::AsyncMessageDialog::new()
                .set_title("Croffle couldn’t change Start at login")
                .set_description("Check Startup apps in Windows Settings for this account.")
                .set_level(rfd::MessageLevel::Warning)
                .show()
                .await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_runs_only_the_quoted_program_including_spaces_and_unicode() {
        let exe = r"C:\Program Files\크로플 & tools\croffle.exe";
        assert_eq!(
            command(exe).as_deref(),
            Some(r#""C:\Program Files\크로플 & tools\croffle.exe""#)
        );
        for invalid in [
            "",
            "C:\\app.exe\" --argument",
            "C:\\app.exe\0",
            "C:\\folder\\",
        ] {
            assert_eq!(command(invalid), None);
        }
    }

    #[test]
    fn the_run_limit_counts_utf16_units_not_bytes_or_unicode_scalars() {
        let exe = format!(r"C:\{}x.exe", "𐐀".repeat(125));
        assert!(command(&exe).is_some());
        assert_eq!(command(&format!("x{exe}")), None);
    }
}
