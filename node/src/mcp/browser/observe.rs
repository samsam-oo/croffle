//! What a page shows, and what an action changed about it.
//!
//! One look runs a single `agent-browser batch` for the controls, the text,
//! and which document they belong to. The latest one a bot was shown stays in
//! memory as the baseline [`Seen`], so that `observe` can answer with the
//! difference instead of the whole page. A document that received a direct
//! fill is never kept: [`Browser::glance`] is the only way to a look, and it
//! applies the same rules as every other observation.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use serde_json::{Value, json};
use tokio::time::{Duration, Instant, sleep};
use url::{Position, Url};

use super::page::{MAX_PAGE, page};
use super::{Browser, CHANGING, DIALOG, FAILED, PRIVATE, State, Turn, cut, forms, guard};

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
/// Longest line that counts as a notice such as "Loading...", in characters.
const MAX_NOTICE: usize = 40;

const SAME: &str = "Nothing on the page changed.";
const BLOCKED: &str = "The page cannot be read while the dialog is open.";
const UNSEEN: &str = "the page could not be read; take a snapshot to see it";
/// What a snapshot without any control says.
const NO_CONTROLS: &str = "(no interactive elements)";

/// The page a bot was shown last. `document` holds the tab's target and its
/// loader, `url` has no fragment.
#[derive(Debug, PartialEq)]
pub(super) struct Seen {
    document: (String, String),
    url: String,
    controls: String,
    /// The visible text, `None` if it could not be read along with the
    /// controls.
    text: Option<String>,
}

/// The answers of one look.
struct View {
    /// The answers to `snapshot`, `tab list`, `dialog status`, and
    /// `get cdp-url`.
    page: Value,
    tabs: Value,
    dialog: Value,
    endpoint: Value,
    text: Option<String>,
    /// The answer to `get title`.
    title: Value,
    document: Option<(String, String)>,
    /// Only the controls of the document may be shown.
    limited: bool,
}

impl View {
    /// The whole text of the snapshot.
    fn controls(&self, guard: &guard::Guard) -> String {
        guard::snapshot(&self.page, guard.active().then_some(self.limited))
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

    /// The baseline of this look: none for a limited or unknown document.
    fn seen(&mut self) -> Option<Seen> {
        if self.limited {
            return None;
        }
        let document = self.document.take()?;
        let url = Url::parse(self.page["origin"].as_str()?).ok()?;
        let Value::String(controls) = self.page["snapshot"].take() else {
            return None;
        };
        let text = self.text.take();
        (controls.len() + text.as_ref().map_or(0, String::len) <= MAX_SEEN).then(|| Seen {
            document,
            url: url[..Position::AfterQuery].to_owned(),
            controls,
            text,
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
        let mut view = self.glance(bot, state).await?;
        let text = view.controls(&state.guard);
        let mut header = String::new();
        if offset == 0 {
            let loader = view.document.as_ref().map(|(_, loader)| loader.as_str());
            if forms
                && (view.limited || loader.is_some())
                && let Some((line, review)) =
                    forms::review(&view.page, &view.tabs, &view.endpoint, loader).await
            {
                header = line;
                state.review = Some(review);
            }
            state.seen = view.seen();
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
            let mut view = match self.glance(bot, state).await {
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
            if !last && !view.limited && (view.torn() || view.empty()) {
                continue;
            }
            let full = view.controls(&state.guard);
            // Redaction clears it again for a tab that received a fill.
            let torn = view.torn();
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
            let compared = match (&state.seen, &seen) {
                (Some(old), Some(new)) if fresh => compare(old, new, full.len()),
                _ => Compared::Page,
            };
            // At rest, but it may not have reacted yet, or only said that it
            // is working on it.
            let pending = match &compared {
                Compared::Page => false,
                Compared::Same => true,
                Compared::Changes(_) => notice(state.seen.as_ref(), seen.as_ref()),
            };
            if pending && !last {
                before = Some((full, seen));
                continue;
            }
            // The next difference then covers a text that is unknown now.
            if let (Some(old), Some(new)) = (state.seen.take(), &mut seen)
                && new.text.is_none()
                && old.document == new.document
            {
                new.text = old.text;
            }
            state.seen = seen;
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

    /// One look, limited to the controls when the active document received a
    /// direct fill or cannot be identified while the guard is active. Drops
    /// the baseline then, and also the review if the document changed on the
    /// way.
    async fn glance(&self, bot: i64, state: &mut State) -> Result<View, &'static str> {
        if !state.guard.active() {
            return self.view(bot, false).await;
        }
        // The state excludes other callers, not page-driven tab changes or
        // history traversals. Check both ends of an ordinary look. On
        // unknown identity only the limited snapshot is safe, and can still
        // refresh refs for the next step.
        let document = match self.active_loader(bot).await {
            Ok(id) if !state.guard.protected(&id) => id,
            Err(DIALOG) => return Err(DIALOG),
            _ => {
                state.seen = None;
                return self.view(bot, true).await;
            }
        };
        let view = self.view(bot, false).await?;
        let after = self.active_loader(bot).await;
        let ids = [view.document.as_ref(), after.as_ref().ok()];
        if after.is_ok() && ids.into_iter().flatten().all(|id| *id == document) {
            return Ok(view);
        }
        state.review = None;
        state.seen = None;
        // An ordinary navigation is worth another look.
        let known = after.is_ok()
            && !ids
                .into_iter()
                .flatten()
                .any(|id| state.guard.protected(id));
        Err(if known { CHANGING } else { PRIVATE })
    }

    async fn view(&self, bot: i64, limited: bool) -> Result<View, &'static str> {
        let mut commands = vec![
            json!(["snapshot", "-i"]),
            json!(["tab", "list"]),
            json!(["dialog", "status"]),
            json!(["get", "cdp-url"]),
        ];
        // Last, since the first failure ends the batch. `read` would also
        // give hidden text, and miss it becoming visible. The tab list keeps
        // the title a page had early on.
        if !limited {
            commands.push(json!(["get", "text", "body"]));
            commands.push(json!(["get", "title"]));
        }
        let mut answers = self.batch(bot, &commands, 1).await?.into_iter();
        let mut next = || answers.next().unwrap_or_default();
        let (page, tabs, dialog, endpoint) = (next(), next(), next(), next());
        let (mut body, title) = (next(), next());
        let text = match body["text"].take() {
            // Otherwise the tab moved on after the snapshot.
            Value::String(text) if body["origin"] == page["origin"] => Some(text),
            _ => None,
        };
        let document = if limited {
            None
        } else {
            forms::document(&page, &tabs, &endpoint).await
        };
        Ok(View {
            page,
            tabs,
            dialog,
            endpoint,
            text,
            title,
            document,
            limited,
        })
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
    fn a_limited_or_unknown_document_is_never_a_baseline() {
        let view = |limited, document| View {
            page: json!({"origin": "https://example.com/?a#b", "snapshot": "- a"}),
            tabs: Value::Null,
            dialog: Value::Null,
            endpoint: Value::Null,
            text: Some("private".into()),
            title: Value::Null,
            document,
            limited,
        };
        let document = Some(("t".to_owned(), "l".to_owned()));
        let kept = view(false, document.clone()).seen().expect("baseline");
        assert_eq!(kept.url, "https://example.com/?a");
        assert!(view(true, document).seen().is_none());
        assert!(view(false, None).seen().is_none());
    }
}
