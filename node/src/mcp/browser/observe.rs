//! What a page shows, and what an action changed about it.
//!
//! One look runs a single `agent-browser batch` for the controls, the text,
//! and which document they belong to. The latest one a bot was shown stays in
//! memory as the baseline [`Seen`], so that `observe` can answer with the
//! difference instead of the whole page. [`Browser::glance`] is the only way
//! to a look, and it masks filled passwords at once: neither a baseline nor a
//! difference ever holds one.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use serde_json::{Value, json};
use tokio::time::{Duration, Instant, sleep};
use url::{Position, Url};

use super::page::{MAX_PAGE, page};
use super::{Browser, CHANGING, DIALOG, FAILED, State, Turn, cut, forms, guard, page_text};

/// When `observe` looks first, when it looks again until the page has reacted
/// and come to rest, and when it stops doing so.
const FIRST: Duration = Duration::from_millis(300);
const AGAIN: Duration = Duration::from_millis(300);
const SETTLE: Duration = Duration::from_millis(1_500);

/// Most lines and bytes of a reported difference, and bytes of one line.
const MAX_LINES: usize = 40;
const MAX_CHANGES: usize = 6 * 1024;
const MAX_LINE: usize = 1_000;
/// Largest page kept for a comparison, in bytes. Any larger one is answered
/// as a page each time.
const MAX_SEEN: usize = 1024 * 1024;
/// Most tabs with such a page.
const MAX_BASELINES: usize = 4;
/// Longest line that counts as a notice such as "Loading...", in characters.
const MAX_NOTICE: usize = 40;

const SAME: &str = "Nothing on the page changed.";
const BLOCKED: &str = "The page cannot be read while the dialog is open.";
const UNSEEN: &str = "the page could not be read; take a snapshot to see it";
/// What a snapshot without any control says.
const NO_CONTROLS: &str = "(no interactive elements)";

/// The page a bot was shown last. `document` holds the tab's target and its
/// loader, `url` has no fragment. All of it is masked.
#[derive(Debug, PartialEq)]
pub(super) struct Seen {
    document: (String, String),
    url: String,
    controls: String,
    /// The visible text, `None` if it could not be read along with the
    /// controls.
    text: Option<String>,
}

/// The pages shown last, one for each of the latest tabs, so that chats which
/// take turns in one browser still learn only what changed in their own tab.
#[derive(Default)]
pub(super) struct Baselines(Vec<Seen>);

impl Baselines {
    pub(super) fn take(&mut self, target: &str) -> Option<Seen> {
        let at = self.0.iter().position(|seen| seen.document.0 == target)?;
        Some(self.0.remove(at))
    }

    /// Takes the place of what that tab showed before.
    pub(super) fn put(&mut self, seen: Seen) {
        let _older = self.take(&seen.document.0);
        if self.0.len() == MAX_BASELINES {
            self.0.remove(0);
        }
        self.0.push(seen);
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
}

/// The answers of one look.
struct View {
    /// The URL and the controls in the answer to `snapshot`, and the visible
    /// text, all masked.
    url: String,
    controls: String,
    text: Option<String>,
    /// The rest of that answer, and those to `tab list`, `dialog status`,
    /// `get cdp-url`, and `get title`, as they came.
    page: Value,
    tabs: Value,
    dialog: Value,
    endpoint: Value,
    title: Value,
    document: Option<(String, String)>,
}

impl View {
    /// The target of the active tab, empty if it is not known.
    fn target(&self) -> String {
        let tabs = self.tabs["tabs"].as_array();
        let active = tabs.and_then(|tabs| tabs.iter().find(|tab| tab["active"] == true));
        let target = active.and_then(|tab| tab["targetId"].as_str());
        target.unwrap_or_default().to_owned()
    }

    /// The tab moved on while the look was taken.
    fn torn(&self) -> bool {
        let active = self.tabs["tabs"]
            .as_array()
            .and_then(|tabs| tabs.iter().find(|tab| tab["active"] == true));
        active.is_some_and(|tab| tab["url"] != self.page["origin"])
    }

    /// Nothing is there yet, as right after a navigation began.
    fn empty(&self) -> bool {
        self.page["refs"]
            .as_object()
            .is_none_or(|refs| refs.is_empty())
            && self.text.as_ref().is_none_or(|text| text.trim().is_empty())
    }

    /// The baseline of this look: none for an unknown document.
    fn seen(self) -> Option<Seen> {
        let document = self.document?;
        let url = Url::parse(&self.url).ok()?;
        let size = self.controls.len() + self.text.as_ref().map_or(0, String::len);
        (size <= MAX_SEEN).then(|| Seen {
            document,
            url: url[..Position::AfterQuery].to_owned(),
            controls: self.controls,
            text: self.text,
        })
    }
}

impl Browser {
    /// The page of the snapshot at `offset`. The first one also becomes the
    /// baseline, and with `forms` carries the private form header if any.
    pub(super) async fn snapshot(
        &self,
        bot: i64,
        forms: bool,
        offset: usize,
        state: &mut State,
    ) -> Result<String, &'static str> {
        let view = self.glance(bot, &state.guard).await?;
        let text = page_text(&view.url, &view.controls);
        let mut header = String::new();
        if offset == 0 {
            if forms
                && let Some((target, loader)) = &view.document
                && let Some((line, review)) =
                    forms::review(&view.page, &view.tabs, &view.endpoint, loader).await
            {
                header = line;
                state.reviews.insert(target.clone(), review);
            }
            let _older = state.seen.take(&view.target());
            if let Some(seen) = view.seen() {
                state.seen.put(seen);
            }
        }
        Ok(page(&header, &text, offset))
    }

    /// What the page shows after an action, see [`super`]. Neither creates
    /// nor keeps a review. The state is free between two looks, and the
    /// baseline is the one found at the look that answers.
    pub(super) async fn observe(
        &self,
        bot: i64,
        fresh: bool,
        turn: &Turn,
    ) -> Result<String, &'static str> {
        let start = Instant::now();
        let mut pause = FIRST;
        // The look before, to tell whether the page came to rest.
        let mut before: Option<(String, Option<Seen>)> = None;
        loop {
            sleep(pause).await;
            pause = AGAIN;
            let (mut state, _acting) = self.enter(bot, turn).await;
            let state = &mut *state;
            let last = start.elapsed() + AGAIN > SETTLE;
            let mut view = match self.glance(bot, &state.guard).await {
                Ok(view) => view,
                Err(CHANGING) if !last => continue,
                Err(DIALOG) => {
                    let (_, mut report) = self.act(bot, Vec::new(), &state.guard).await?;
                    if report.get("note").is_none() && !last {
                        continue;
                    }
                    report["observed"] = "page".into();
                    return Ok(format!("{report}\n\n{BLOCKED}"));
                }
                // An action's own failure must not be read into this one.
                Err(FAILED) => return Err(UNSEEN),
                Err(message) => return Err(message),
            };
            let torn = view.torn();
            if !last && (torn || view.empty()) {
                continue;
            }
            let full = page_text(&view.url, &view.controls);
            let target = view.target();
            let (mut tabs, dialog) = (super::tabs(&mut view.tabs), view.dialog.take());
            if let Value::String(title) = view.title["title"].take()
                && !torn
                && let Some(tab) = tabs.iter_mut().find(|tab| tab.active)
            {
                tab.title = title;
            }
            let mut seen = view.seen();
            if !last && !matches!(&before, Some((text, old)) if *text == full && *old == seen) {
                before = Some((full, seen));
                continue;
            }
            let old = state.seen.take(&target);
            let compared = match (&old, &seen) {
                (Some(old), Some(new)) if fresh => compare(old, new, full.len()),
                _ => Compared::Page,
            };
            // At rest, but it may not have reacted yet, or only said that it
            // is working on it.
            let pending = match &compared {
                Compared::Page => false,
                Compared::Same => true,
                Compared::Changes(_) => notice(old.as_ref(), seen.as_ref()),
            };
            if pending && !last {
                if let Some(old) = old {
                    state.seen.put(old);
                }
                before = Some((full, seen));
                continue;
            }
            // The next difference then covers a text that is unknown now.
            if let (Some(old), Some(new)) = (old, &mut seen)
                && new.text.is_none()
                && old.document == new.document
            {
                new.text = old.text;
            }
            if let Some(seen) = seen {
                state.seen.put(seen);
            }
            let mut report = super::whereabouts(&mut tabs, Some(&dialog), &state.guard);
            let (observed, body) = match compared {
                Compared::Page => ("page", None),
                Compared::Same => ("same", Some(SAME.to_owned())),
                Compared::Changes(changes) => ("changes", Some(changes)),
            };
            report["observed"] = observed.into();
            let report = format!("{report}\n\n");
            return Ok(match body {
                Some(body) => report + &body,
                None => page(&report, &full, 0),
            });
        }
    }

    /// One look.
    async fn glance(&self, bot: i64, guard: &guard::Guard) -> Result<View, &'static str> {
        let commands = [
            json!(["snapshot", "-i"]),
            json!(["tab", "list"]),
            json!(["dialog", "status"]),
            json!(["get", "cdp-url"]),
            // Last, since the first failure ends the batch. `read` would also
            // give hidden text, and miss it becoming visible. The tab list
            // keeps the title a page had early on.
            json!(["get", "text", "body"]),
            json!(["get", "title"]),
        ];
        let mut answers = self.batch(bot, &commands, 1).await?.into_iter();
        let mut next = || answers.next().unwrap_or_default();
        let (mut page, tabs, dialog, endpoint) = (next(), next(), next(), next());
        let (mut body, title) = (next(), next());
        let text = match body["text"].take() {
            // Otherwise the tab moved on after the snapshot.
            Value::String(text) if body["origin"] == page["origin"] => Some(masked(text, guard)),
            _ => None,
        };
        let controls = match page.get_mut("snapshot").map(Value::take) {
            Some(Value::String(controls)) => masked(controls, guard),
            _ => String::new(),
        };
        let url = guard.mask(page["origin"].as_str().unwrap_or_default());
        Ok(View {
            url: url.into_owned(),
            controls,
            text,
            document: forms::document(&page, &tabs, &endpoint).await,
            page,
            tabs,
            dialog,
            endpoint,
            title,
        })
    }
}

/// [`guard::Guard::mask`] without a copy of a text that holds no password.
fn masked(text: String, guard: &guard::Guard) -> String {
    match guard.mask(&text) {
        Cow::Owned(masked) => masked,
        Cow::Borrowed(_) => text,
    }
}

/// How a page differs from its baseline.
#[derive(Debug, PartialEq)]
enum Compared {
    /// Not comparable, or so different that the page itself says more.
    Page,
    Changes(String),
    Same,
}

/// Compares two looks. `size` is the length of the new snapshot's text.
fn compare(old: &Seen, new: &Seen, size: usize) -> Compared {
    if old.document != new.document || old.url != new.url {
        return Compared::Page;
    }
    let (controls, mut gone) = difference(&old.controls, &new.controls);
    // A control that is still there only changed.
    let kept: HashSet<&str> = controls.iter().filter_map(|line| reference(line)).collect();
    gone.retain(|line| reference(line).is_none_or(|reference| !kept.contains(reference)));
    let (appeared, disappeared) = match (&old.text, &new.text) {
        (Some(old), Some(new)) => difference(old, new),
        _ => Default::default(),
    };
    let sections = [
        ("Controls added or changed:", controls),
        ("Controls gone:", gone),
        ("Text that appeared:", appeared),
        ("Text that disappeared:", disappeared),
    ];
    let lines = || sections.iter().flat_map(|(_, lines)| lines);
    if lines().next().is_none() {
        return if new.text.is_some() && old.text.is_some() {
            Compared::Same
        } else {
            // An unread text may have changed.
            Compared::Page
        };
    }
    let count = lines().count();
    let bytes: usize = lines().map(|line| line.len() + 1).sum();
    if (count > MAX_LINES || bytes > MAX_CHANGES) && bytes > size.min(MAX_PAGE) {
        return Compared::Page;
    }
    Compared::Changes(render(&sections))
}

/// Whether the text that appeared has a short line ending in an ellipsis, in
/// whatever language it says that the page is working.
fn notice(old: Option<&Seen>, new: Option<&Seen>) -> bool {
    let (Some(old), Some(new)) = (
        old.and_then(|seen| seen.text.as_ref()),
        new.and_then(|seen| seen.text.as_ref()),
    ) else {
        return false;
    };
    difference(old, new).0.iter().any(|line| {
        (line.ends_with('…') || line.ends_with("...")) && line.chars().count() <= MAX_NOTICE
    })
}

/// The sections that have lines, within the limits. They take turns, so that
/// a long one does not crowd out the others.
fn render(sections: &[(&str, Vec<&str>); 4]) -> String {
    let mut shown: [Vec<String>; 4] = Default::default();
    let (mut lines, mut bytes) = (0, 0);
    'fill: for row in 0.. {
        let mut more = false;
        for (shown, (_, all)) in shown.iter_mut().zip(sections) {
            let Some(line) = all.get(row) else { continue };
            let mut short = cut(line, MAX_LINE);
            if line.len() > MAX_LINE {
                short.push('…');
            }
            lines += 1;
            bytes += short.len() + 1;
            if lines > MAX_LINES || bytes > MAX_CHANGES {
                break 'fill;
            }
            shown.push(short);
            more = true;
        }
        if !more {
            break;
        }
    }
    let mut text = String::new();
    for (shown, (title, all)) in shown.iter().zip(sections) {
        if all.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        let _ = writeln!(text, "{title}");
        for line in shown {
            let _ = writeln!(text, "{line}");
        }
        if shown.len() < all.len() {
            let _ = writeln!(text, "({} more left out)", all.len() - shown.len());
        }
    }
    text.truncate(text.trim_end().len());
    text
}

/// The lines only `new` has and those only `old` has, in their order there.
/// A line counts as often as it occurs; its place and indentation do not.
fn difference<'a>(old: &'a str, new: &'a str) -> (Vec<&'a str>, Vec<&'a str>) {
    let mut left: HashMap<&str, usize> = HashMap::new();
    for line in lines(old) {
        *left.entry(line).or_default() += 1;
    }
    let mut take = |line: &str| {
        left.get_mut(line)
            .filter(|count| **count > 0)
            .map(|count| *count -= 1)
            .is_some()
    };
    let added = lines(new).filter(|line| !take(line)).collect();
    let gone = lines(old).filter(|line| take(line)).collect();
    (added, gone)
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && *line != NO_CONTROLS)
}

/// The digits of a control's reference such as `e12`.
fn reference(line: &str) -> Option<&str> {
    let (_, rest) = line.rsplit_once("ref=e")?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    Some(&rest[..end]).filter(|digits| !digits.is_empty())
}

#[cfg(test)]
impl Seen {
    /// The baseline of a document that no real one equals.
    pub(super) fn fixture() -> Self {
        Self {
            document: ("target".into(), "loader".into()),
            url: "https://example.com/".into(),
            controls: String::new(),
            text: Some(String::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(controls: &str, text: Option<&str>) -> Seen {
        Seen {
            controls: controls.into(),
            text: text.map(Into::into),
            ..Seen::fixture()
        }
    }

    fn changes(old: &Seen, new: &Seen) -> String {
        match compare(old, new, MAX_PAGE) {
            Compared::Changes(text) => text,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn only_lines_that_came_went_or_changed_are_reported() {
        let old = seen(
            "- textbox \"Name\" [ref=e1]\n- button \"Save\" [disabled, ref=e2]\n- link \"Old\" [ref=e3]",
            Some("Hello\n\nLoading"),
        );
        let new = seen(
            "- textbox \"Name\" [ref=e1]: Ann\n- list [ref=e9]\n  - button \"Save\" [ref=e2]",
            Some("Hello\nSaved\nSaved"),
        );
        assert_eq!(
            changes(&old, &new),
            "Controls added or changed:\n- textbox \"Name\" [ref=e1]: Ann\n- list [ref=e9]\n\
             - button \"Save\" [ref=e2]\n\nControls gone:\n- link \"Old\" [ref=e3]\n\n\
             Text that appeared:\nSaved\nSaved\n\nText that disappeared:\nLoading"
        );
    }

    #[test]
    fn order_does_not_count_but_repetition_does() {
        let old = seen("- a\n- b\n- a", Some("x\ny"));
        assert_eq!(
            compare(&old, &seen("- b\n  - a\n- a\n", Some("y\n\nx")), 9),
            Compared::Same
        );
        assert_eq!(
            changes(&old, &seen("- a\n- b", Some("x\ny\nx"))),
            "Controls gone:\n- a\n\nText that appeared:\nx"
        );
        let nothing = seen(NO_CONTROLS, Some(""));
        assert_eq!(
            changes(&nothing, &seen("- a", Some(""))),
            "Controls added or changed:\n- a"
        );
    }

    #[test]
    fn a_long_difference_is_bounded_and_says_what_it_left_out() {
        let text = |name: &str, count: usize| -> String {
            (0..count).map(|n| format!("{name} {n}\n")).collect()
        };
        let old = seen("", Some(""));
        let new = seen(&text("- control", 100), Some("Saved"));
        let report = changes(&old, &new);
        // The one line of text is not crowded out by the controls.
        assert!(report.ends_with("(61 more left out)\n\nText that appeared:\nSaved"));
        assert_eq!(report.lines().filter(|l| l.starts_with("- ")).count(), 39);

        let long = "\"가".repeat(1_000);
        let report = changes(&old, &seen("", Some(&long)));
        assert!(report.ends_with('…') && report.len() < MAX_LINE + 100);
        let wide = format!("{}\n", "\u{1}".repeat(390)).repeat(40);
        let report = changes(&old, &seen("", Some(&wide)));
        assert!(report.len() < MAX_CHANGES + 200 && report.contains("more left out)"));
        assert!(!report.contains('\u{1}'));
    }

    #[test]
    fn a_page_is_shown_when_it_says_more_or_cannot_be_compared() {
        let old = seen("- a", Some("x"));
        let many: String = (0..100).map(|n| format!("- control {n}\n")).collect();
        assert_eq!(
            compare(&old, &seen(&many, Some("x")), many.len() - 1),
            Compared::Page
        );
        // A short difference is shown even on a shorter page.
        let new = seen("- a", Some("x\nYour order was placed"));
        assert!(matches!(compare(&old, &new, 5), Compared::Changes(_)));
        for (document, url) in [
            (("other", "loader"), "https://example.com/"),
            (("target", "other"), "https://example.com/"),
            (("target", "loader"), "https://example.com/?page=2"),
        ] {
            let new = Seen {
                document: (document.0.into(), document.1.into()),
                url: url.into(),
                ..seen("- a", Some("x"))
            };
            assert_eq!(compare(&old, &new, 9), Compared::Page);
        }
        // "Nothing changed" would be a guess without the text.
        assert_eq!(compare(&old, &seen("- a", None), 9), Compared::Page);
        assert!(changes(&old, &seen("- b", None)).contains("- b"));
    }

    #[test]
    fn an_unknown_document_is_never_a_baseline() {
        let view = |document| View {
            url: "https://example.com/?a#b".into(),
            controls: "- a".into(),
            text: Some("x".into()),
            page: Value::Null,
            tabs: Value::Null,
            dialog: Value::Null,
            endpoint: Value::Null,
            title: Value::Null,
            document,
        };
        let document = Some(("t".to_owned(), "l".to_owned()));
        let kept = view(document).seen().expect("baseline");
        assert_eq!(kept.url, "https://example.com/?a");
        assert!(view(None).seen().is_none());
    }
}
