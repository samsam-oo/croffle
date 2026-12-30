//! The Windows tray alone can register the current executable at sign-in.
//! The Run value is the setting: neither an app preference nor an engine
//! request can silently restore one the user removed.

#[cfg(windows)]
use super::{Action, Desktop, Item, Question, lock, refresh_menu};
#[cfg(windows)]
use crate::language::text;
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
        Ok(false) => Item::Action(Action::LoginOn, text("Start at login…", "로그인 시 시작…")),
        Ok(true) => Item::Action(
            Action::LoginOff,
            text("Turn off Start at login", "로그인 시 시작 끄기"),
        ),
        Err(_) => Item::Text(text(
            "Start at login unavailable",
            "로그인 시 시작을 쓸 수 없음",
        )),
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
                title: text(
                    "Start Croffle at Windows login?",
                    "Windows 로그인 시 Croffle을 시작할까요?",
                ),
                accept: Some(text("Start at login", "로그인 시 시작")),
                details: Vec::new(),
                paragraphs: vec![
                    text(
                        "Croffle will open automatically when you sign in to this Windows account.",
                        "이 Windows 계정으로 로그인하면 Croffle이 자동으로 열려요.",
                    )
                    .into(),
                    text(
                        "A linked node you left on can start again without asking. Bots and paired \
                         devices may then use this computer with the access you allowed.",
                        "연결된 노드를 켜 두었다면 묻지 않고 다시 시작될 수 있어요. 그러면 내 연결된 \
                         기기와 봇이 허용한 권한으로 이 컴퓨터를 쓸 수 있어요.",
                    )
                    .into(),
                    text(
                        "Choose “Stop node” to keep the node off. To stop opening Croffle at login, \
                         choose “Turn off Start at login” in the tray.",
                        "노드를 꺼 두려면 “노드 중지”를 선택해 주세요. 로그인할 때 Croffle이 열리지 \
                         않게 하려면 알림 영역의 메뉴에서 “로그인 시 시작 끄기”를 선택해 주세요.",
                    )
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
                .set_title(text(
                    "Croffle couldn’t change Start at login",
                    "로그인 시 시작을 바꾸지 못했어요",
                ))
                .set_description(text(
                    "Check Startup apps in Windows Settings for this account.",
                    "Windows 설정의 시작 프로그램에서 이 계정의 설정을 확인해 주세요.",
                ))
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
