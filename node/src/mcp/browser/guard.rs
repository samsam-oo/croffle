//! Limit accidental observations of direct fills. The site and the paired
//! viewer can see them. This is not a defense against a site that copies
//! them elsewhere, or against restored form data in a different document.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use serde_json::Value;

use super::{Tab, forms::Review, page_text, web_url};

/// Chrome can bring a document back from its history cache. Keep its IDs
/// across navigations and tab switches, not its URL, field names or values.
#[derive(Default)]
pub(super) struct Guard {
    tabs: BTreeMap<String, BTreeSet<String>>,
}

impl Guard {
    pub(super) fn protect(&mut self, review: &Review) {
        self.tabs
            .entry(review.target().to_owned())
            .or_default()
            .insert(review.loader().to_owned());
    }

    pub(super) fn active(&self) -> bool {
        !self.tabs.is_empty()
    }

    pub(super) fn protected(&self, (target, loader): &(String, String)) -> bool {
        self.tabs
            .get(target)
            .is_some_and(|documents| documents.contains(loader))
    }

    /// Tab listings include background pages whose document we can't check.
    /// Hide titles and dialog text for tabs that received a fill; strip query
    /// strings and fragments even on subsequent navigations (e.g. GET forms).
    /// Returns whether the active dialog must also be withheld.
    pub(super) fn redact(&self, tabs: &mut [Tab]) -> bool {
        if !self.active() {
            return false;
        }
        let mut hide_dialog = true;
        for tab in tabs {
            let private = tab.target.is_empty() || self.tabs.contains_key(&tab.target);
            if private {
                tab.title.clear();
            }
            if tab.active {
                hide_dialog = private;
            }
            tab.url.truncate(public_url(&tab.url).len());
        }
        hide_dialog
    }
}

pub(super) fn public_url(url: &str) -> &str {
    &url[..url.find(['?', '#']).unwrap_or(url.len())]
}

/// Never try to remove values from the printed accessibility tree: it
/// includes editable text and can contain arbitrary, even multiline, labels.
/// Rebuild from the CLI's structured refs. Only echo fixed action labels;
/// even a button or link can be named after the account just entered.
pub(super) fn snapshot(page: &Value, guarded: Option<bool>) -> String {
    if guarded != Some(true) {
        return page_text(page, "origin", "snapshot", guarded.is_some());
    }
    let origin = page["origin"]
        .as_str()
        .and_then(|url| web_url(url).ok())
        .map(|url| url.origin().ascii_serialization())
        .unwrap_or_default();
    let mut out = format!("url: {origin}\n\nSecure fill: page text and input values hidden.");
    let Some(refs) = page["refs"].as_object() else {
        return out;
    };
    for (id, entry) in refs {
        let Some(role @ ("button" | "link" | "checkbox" | "radio")) = entry["role"].as_str() else {
            continue;
        };
        if !id.strip_prefix('e').is_some_and(|digits| {
            (1..=6).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
        }) {
            continue;
        }
        let name = entry["name"].as_str().unwrap_or_default().trim();
        let label = [
            "Next",
            "Continue",
            "Sign in",
            "Log in",
            "Login",
            "Submit",
            "Verify",
            "Confirm",
            "Done",
            "Back",
            "Cancel",
            "Remember me",
            "다음",
            "계속",
            "계속하기",
            "로그인",
            "로그인하기",
            "제출",
            "인증",
            "확인",
            "완료",
            "이전",
            "뒤로",
            "취소",
            "로그인 상태 유지",
        ]
        .into_iter()
        .find(|label| label.eq_ignore_ascii_case(name));
        let _ = write!(out, "\n- {role}");
        if let Some(label) = label {
            let _ = write!(out, " \"{label}\"");
        }
        let _ = write!(out, " [ref={id}]");
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_control_refs_and_fixed_labels_survive_a_direct_fill() {
        let page = json!({
            "origin": "https://example.com/private?private#private",
            "snapshot": "- textbox [ref=e1]: private\n- button \"private\" [ref=e5]",
            "refs": {
                "e1": {"role":"textbox", "name":"private"},
                "e2": {"role":"button", "name":"NEXT", "value":"private"},
                "e3": {"role":"link", "name":"Continue as private"},
                "e6": {"role":"button", "name":"로그인"},
                "e4\nprivate": {"role":"button", "name":"Submit"}
            }
        });
        let text = snapshot(&page, Some(true));
        assert!(text.contains("button \"Next\" [ref=e2]"));
        assert!(text.contains("button \"로그인\" [ref=e6]"));
        assert!(text.contains("link [ref=e3]"));
        assert!(!text.contains("private") && !text.contains("textbox"));
        let missing = snapshot(&json!({"snapshot":"private"}), Some(true));
        assert!(!missing.contains("private"));
    }

    #[test]
    fn a_background_tabs_title_and_redirect_query_arent_returned_with_another_tab() {
        let mut guard = Guard::default();
        let review = Review::fixture();
        guard.protect(&review);
        let mut tabs = super::super::tabs(&mut json!({"tabs": [
            {"tabId": "t1", "targetId": review.target(), "title": "private",
             "url": "https://example.com/done?private#private"},
            {"tabId": "t2", "targetId": "other", "title": "Welcome", "active": true,
             "url": "https://example.com/done#private"}
        ]}));
        assert!(!guard.redact(&mut tabs));
        let output = super::super::lines(&tabs);
        assert!(!output.contains("private"));
        assert!(output.contains("1 (active): Welcome | https://example.com/done"));
    }
}
