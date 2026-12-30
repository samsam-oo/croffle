//! The language of what the app itself says: Korean if the system's first
//! language is Korean, else English. The language chosen in the page's
//! settings does not change it. Tests run in English on every computer.

#[cfg(not(test))]
pub(crate) fn korean() -> bool {
    static KOREAN: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| starts_with_korean(&system()));
    *KOREAN
}

pub(crate) fn text(english: &'static str, in_korean: &'static str) -> &'static str {
    if korean() { in_korean } else { english }
}

/// Whether the first language of `languages` is Korean. Takes a tag, a locale
/// such as `ko_KR.UTF-8`, or a list, also as macOS prints one.
fn starts_with_korean(languages: &str) -> bool {
    languages
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find(|part| !part.is_empty())
        .is_some_and(|language| language.eq_ignore_ascii_case("ko"))
}

/// The preferred languages of the user. The global domain has no language
/// chosen for a single app.
#[cfg(all(target_os = "macos", not(test)))]
fn system() -> String {
    std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default()
}

/// The display language: the user's own, else that of the computer. Not the
/// regional format, which can be another one. WebView2 gets the same.
#[cfg(all(windows, not(test)))]
fn system() -> String {
    [
        (r"Control Panel\Desktop", "PreferredUILanguages"),
        (
            r"Control Panel\Desktop\MuiCached",
            "MachinePreferredUILanguages",
        ),
    ]
    .into_iter()
    .filter_map(|(key, name)| {
        let key = winreg::HKCU.open_subkey(key).ok()?;
        key.get_value::<String, _>(name).ok()
    })
    .find(|languages| !languages.is_empty())
    .unwrap_or_default()
}

#[cfg(all(target_os = "linux", not(test)))]
fn system() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|locale| !locale.is_empty())
        .unwrap_or_default()
}

#[cfg(test)]
thread_local! {
    static KOREAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn korean() -> bool {
    KOREAN.get()
}

/// Runs `work` on this thread as on a Korean system.
#[cfg(test)]
pub(crate) fn in_korean<T>(work: impl FnOnce() -> T) -> T {
    KOREAN.set(true);
    let result = work();
    KOREAN.set(false);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_language_of_the_system_counts() {
        for korean in [
            "ko",
            "ko-KR",
            "ko_KR.UTF-8",
            "ko-KR\nen-US",
            "(\n    \"ko-KR\",\n    \"en-US\"\n)\n",
            "(\n    ko,\n    en\n)\n",
        ] {
            assert!(starts_with_korean(korean), "{korean}");
        }
        for other in [
            "",
            "C.UTF-8",
            "en_US.UTF-8",
            "kok-IN",
            "en-US\nko-KR",
            "en-KR",
            "(\n    \"en-KR\",\n    \"ko-KR\"\n)\n",
        ] {
            assert!(!starts_with_korean(other), "{other}");
        }
    }
}
