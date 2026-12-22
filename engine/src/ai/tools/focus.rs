//! What one AI turn last saw and where it works: the guard of its inputs,
//! the reminders that lead it back to its window or tab, and the images it
//! need not get twice.
//!
//! A [`Focus`] lives in memory for one turn and ends with it. It keeps node,
//! process, window, and tab numbers, times, and digests, never a title, an
//! address, typed text, or an image, and nothing of it is logged.
//!
//! On a node's screen:
//!
//! - An input bound to a window needs a look at that window
//!   (`get_window_state`) that is the last window looked at, at most
//!   [`FRESH`] ago or since its last input that worked. `click` and
//!   `scroll` also need its image, at most [`FRESH`] old, as the latest
//!   whole image of that screen and with no input since: the window may
//!   have changed under those pixels.
//! - A desktop input needs a `screenshot` at most [`FRESH`] ago. Any input
//!   uses it up, and so does looking at a window: whatever is in front may
//!   have changed. Only the turn's very first action on a node's screen may
//!   be a desktop input without one.
//! - An input or a look that failed takes the window's look back, so the
//!   turn looks again instead of trying the same input elsewhere.
//!
//! In a bot's browser, `click` and `fill` need a new snapshot once the turn
//! moved to another page or tab, met `conflict`, or had an action fail.
//!
//! A refused action reaches no node and asks for no approval. The guard
//! only ever refuses; it allows nothing the approvals and grants do not.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use crate::Fault;
use crate::nodes::ToolOutput;
use crate::nodes::observe::{Action, Observation, Window};

/// How long a look at a window or the desktop holds for inputs.
const FRESH: Duration = Duration::from_secs(120);
/// Starts every refusal, as a tool's own failure starts.
const REFUSED: &str = "error: conflict. Nothing was sent.";
/// Stands for an image the turn already has.
const UNCHANGED: &str =
    "The image is identical to the last one you received, so it is not repeated.";

type Digest = [u8; 32];

/// What one AI turn last saw and where it works, for all its tool calls.
#[derive(Default)]
pub struct Focus(Mutex<State>);

#[derive(Default)]
struct State {
    /// By node, once an action of the turn went to its screen.
    screens: HashMap<i64, Screen>,
    /// The bot's browsers, by node.
    browsers: HashMap<i64, Browser>,
    /// The last image the turn received.
    image: Option<Image>,
}

#[derive(Default)]
struct Screen {
    /// The last window looked at, and when it was last known to be there.
    window: Option<(Window, Instant)>,
    /// The last `screenshot`, until an input or a look at a window.
    desktop: Option<Instant>,
    /// The window the latest whole image shows, and when it was taken;
    /// `None` when that image shows the desktop or an input came since.
    image: Option<(Window, Instant)>,
    /// Where the turn works, a hint that outlives the looks: the window of
    /// its last input that worked, or before any the last one looked at.
    working: Option<Window>,
    /// Whether an input worked in `working`.
    acted: bool,
}

#[derive(Default)]
struct Browser {
    /// Element refs the turn has may belong to another page.
    moved: bool,
    /// An action met `conflict` since the turn last looked.
    lost: bool,
    /// Where the turn works.
    tab: Option<Tab>,
}

/// A browser tab as its node names it.
#[derive(Clone, Copy)]
struct Tab {
    id: u32,
    index: u32,
}

/// An image the turn received.
struct Image {
    source: Source,
    digest: Digest,
}

/// What an image shows: the node, and what was captured there.
#[derive(PartialEq)]
enum Source {
    Screen(i64, Observation),
    /// With the tab's ID, if known.
    Browser(i64, Option<u32>),
}

impl Focus {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Why `action` must not run on the screen of `node` now; `None` when
    /// it may.
    pub(super) fn refuse(&self, node: i64, action: &Action) -> Option<String> {
        self.state().refuse(node, action, Instant::now())
    }

    /// Notes the `outcome` of `action`, which ran on the screen of `node`,
    /// adds a reminder to its text where one helps, and leaves out an image
    /// the turn already has.
    pub(super) fn settle(
        &self,
        node: i64,
        action: &Action,
        outcome: &mut Result<ToolOutput, Fault>,
    ) {
        self.state().settle(node, action, outcome, Instant::now());
    }

    /// [`Focus::refuse`] for the browser action `kind` on `node`.
    pub(super) fn refuse_browser(&self, node: i64, kind: &str) -> Option<String> {
        self.state().refuse_browser(node, kind)
    }

    /// [`Focus::settle`] for the browser action `kind` on `node`.
    pub(super) fn settle_browser(
        &self,
        node: i64,
        kind: &str,
        outcome: &mut Result<ToolOutput, Fault>,
    ) {
        self.state().settle_browser(node, kind, outcome);
    }
}

impl State {
    fn refuse(&self, node: i64, action: &Action, now: Instant) -> Option<String> {
        let Action::Input { action, window } = action else {
            return None;
        };
        let screen = self.screens.get(&node);
        let Some(window) = *window else {
            let screen = screen?;
            if screen.desktop.is_some_and(|at| fresh(at, now)) {
                return None;
            }
            let mut why = format!(
                "{REFUSED} An input without pid and window_id goes to whatever is in front on \
                 the desktop, which may have changed."
            );
            if let Some(working) = screen.working {
                let _ = write!(
                    why,
                    " This turn worked in {}: look at it with get_window_state and bind the \
                     input to it. Only if you mean the desktop, take a new screenshot first.",
                    named(node, working)
                );
            } else {
                why.push_str(
                    " Bind the input to its window after get_window_state, or take a new \
                     screenshot before each desktop input.",
                );
            }
            return Some(why);
        };
        let shows = |seen: Option<(Window, Instant)>| {
            seen.is_some_and(|(shown, at)| shown == window && fresh(at, now))
        };
        if !shows(screen.and_then(|screen| screen.window)) {
            let mut why =
                format!("{REFUSED} Look at this window with get_window_state right before.");
            if let Some(working) = screen.and_then(|screen| screen.working)
                && working != window
            {
                let _ = write!(why, " This turn worked in {}.", named(node, working));
            }
            return Some(why);
        }
        let pointer = matches!(action["type"].as_str(), Some("click" | "scroll"));
        if pointer && !shows(screen.and_then(|screen| screen.image)) {
            return Some(format!(
                "{REFUSED} x and y are pixels of this window's own image since the last input: \
                 take get_window_state with its image first."
            ));
        }
        None
    }

    fn settle(
        &mut self,
        node: i64,
        action: &Action,
        outcome: &mut Result<ToolOutput, Fault>,
        now: Instant,
    ) {
        let done = succeeded(outcome);
        // Also after a failure: what follows is no first action any more.
        let screen = self.screens.entry(node).or_default();
        let note = match action {
            Action::Observe(Observation::Screenshot) => {
                screen.desktop = done.then_some(now);
                if done {
                    screen.image = None;
                }
                screen.working.map(|working| {
                    format!(
                        "This turn worked in {}. To go on there, use get_window_state and inputs \
                         with that pid and window_id, whatever is in front on the desktop.",
                        named(node, working)
                    )
                })
            }
            Action::Observe(Observation::ListWindows { .. }) => screen.working.map(|working| {
                format!(
                    "This turn worked in {}. If it is still there, go on in it with \
                     get_window_state instead of opening another one.",
                    named(node, working)
                )
            }),
            Action::Observe(Observation::WindowState { window, screenshot }) if done => {
                screen.window = Some((*window, now));
                screen.desktop = None;
                if *screenshot {
                    screen.image = Some((*window, now));
                }
                if !screen.acted {
                    screen.working = Some(*window);
                }
                None
            }
            Action::Observe(Observation::Zoom { .. }) if done => None,
            Action::Observe(
                Observation::WindowState { window, .. } | Observation::Zoom { window, .. },
            ) => {
                screen.lose(*window);
                screen.working.map(|working| {
                    format!(
                        "This turn worked in {}. Use list_windows to find it again before you \
                         open anything new.",
                        named(node, working)
                    )
                })
            }
            Action::Input { window: None, .. } => {
                screen.desktop = None;
                None
            }
            Action::Input {
                window: Some(window),
                ..
            } => {
                screen.desktop = None;
                screen.image = None;
                if done {
                    screen.window = Some((*window, now));
                    screen.working = Some(*window);
                    screen.acted = true;
                    None
                } else {
                    screen.lose(*window);
                    Some(
                        "The input was not tried anywhere else. Look at the window again with \
                         get_window_state, or find it with list_windows, before the next input; \
                         do not open it anew or send the input to the desktop instead."
                            .to_owned(),
                    )
                }
            }
        };
        if let Ok(output) = outcome {
            if let Some(note) = note {
                remind(output, &note);
            }
            if let Action::Observe(observation) = action {
                self.unrepeated(output, || Source::Screen(node, observation.clone()));
            }
        }
    }

    fn refuse_browser(&self, node: i64, kind: &str) -> Option<String> {
        let browser = self.browsers.get(&node)?;
        (browser.moved && matches!(kind, "click" | "fill")).then(|| {
            format!(
                "{REFUSED} Your refs may be from before the page changed: take a snapshot and \
                 use its refs."
            )
        })
    }

    fn settle_browser(&mut self, node: i64, kind: &str, outcome: &mut Result<ToolOutput, Fault>) {
        let done = succeeded(outcome);
        let browser = self.browsers.entry(node).or_default();
        if matches!(outcome, Err(Fault::Conflict)) {
            // Nothing was sent, but the user may have changed the page.
            browser.lost = true;
            browser.moved = true;
            return;
        }
        let looks = matches!(kind, "snapshot" | "read" | "screenshot" | "tabs");
        let acts = matches!(kind, "click" | "fill" | "press" | "scroll");
        let mut note = None;
        if looks {
            if done && std::mem::take(&mut browser.lost) {
                note = browser.tab.map(|tab| {
                    format!(
                        "The user may have changed the page. The tab this turn worked in was \
                         previously at index {}; check tabs and match your task before you \
                         switch, instead of starting over.",
                        tab.index
                    )
                });
            }
            if done && kind == "snapshot" {
                browser.moved = false;
            }
        } else {
            let tab = outcome.as_ref().ok().and_then(|output| tab(&output.text));
            if acts {
                browser.tab = tab.or(browser.tab);
                if !done {
                    browser.moved = true;
                    note = browser.tab.map(|tab| {
                        format!(
                            "Take a new snapshot before you act again. The tab this turn worked \
                             in was previously at index {}; check tabs and match your task before \
                             you switch or open the page again.",
                            tab.index
                        )
                    });
                }
            } else {
                // Moved to another page or tab, perhaps even when it failed.
                browser.moved = true;
                if done {
                    browser.lost = false;
                    browser.tab = tab;
                }
            }
        }
        let tab = browser.tab.map(|tab| tab.id);
        if let Ok(output) = outcome {
            if let Some(note) = note {
                remind(output, &note);
            }
            self.unrepeated(output, || Source::Browser(node, tab));
        }
    }

    /// Takes the image out of `output` when it is, byte for byte, the last
    /// one the turn received and shows the same `source`.
    fn unrepeated(&mut self, output: &mut ToolOutput, source: impl FnOnce() -> Source) {
        let Some(image) = &output.image else {
            return;
        };
        let (source, digest) = (source(), digest(&image.data));
        if let Some(last) = &self.image
            && last.source == source
            && last.digest == digest
        {
            output.image = None;
            remind(output, UNCHANGED);
            return;
        }
        self.image = Some(Image { source, digest });
    }
}

impl Screen {
    /// Forgets the looks at `window`.
    fn lose(&mut self, window: Window) {
        self.window.take_if(|(seen, _)| *seen == window);
        self.image.take_if(|(seen, _)| *seen == window);
    }
}

fn fresh(at: Instant, now: Instant) -> bool {
    now.saturating_duration_since(at) <= FRESH
}

/// Whether the node carried the action out.
fn succeeded(outcome: &Result<ToolOutput, Fault>) -> bool {
    matches!(outcome, Ok(output) if !output.text.starts_with("error: "))
}

fn named(node: i64, window: Window) -> String {
    format!(
        "the window with pid {} and window_id {} on node {node}",
        window.pid, window.id
    )
}

/// Adds the engine's own `note` after the node's text.
fn remind(output: &mut ToolOutput, note: &str) {
    output.text.push_str("\n\n[croffle] ");
    output.text.push_str(note);
}

fn digest(text: &str) -> Digest {
    Sha256::digest(text).into()
}

/// The tab a browser action's answer names. Only its numbers are read: the
/// rest of the answer is page data.
fn tab(text: &str) -> Option<Tab> {
    #[derive(Deserialize)]
    struct Landed {
        tab: String,
        index: u32,
    }
    let landed: Landed = serde_json::from_str(text).ok()?;
    Some(Tab {
        id: landed.tab.strip_prefix('t')?.parse().ok()?,
        index: landed.index,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::nodes;
    use crate::nodes::observe::classify;

    const LOOK: &str = r#"{"type":"get_window_state","pid":4,"window_id":7}"#;
    const TREE: &str = r#"{"type":"get_window_state","pid":4,"window_id":7,"screenshot":false}"#;
    const OTHER: &str = r#"{"type":"get_window_state","pid":4,"window_id":8}"#;
    const SHOT: &str = r#"{"type":"screenshot"}"#;
    const LIST: &str = r#"{"type":"list_windows"}"#;
    const TYPE: &str = r#"{"type":"type","pid":4,"window_id":7,"text":"hi"}"#;
    const CLICK: &str = r#"{"type":"click","pid":4,"window_id":7,"x":1,"y":2}"#;
    const PLAIN: &str = r#"{"type":"hotkey","keys":["cmd","t"]}"#;

    /// A turn's state with a clock the test moves.
    struct Turn {
        state: State,
        now: Instant,
    }

    impl Turn {
        fn new() -> Self {
            Self {
                state: State::default(),
                now: Instant::now(),
            }
        }

        fn refuses(&self, node: i64, action: &str) -> bool {
            let action = classify(action).expect("action");
            self.state.refuse(node, &action, self.now).is_some()
        }

        /// Notes that `action` ran on `node` and answered `text`, with the
        /// image `data` if any.
        fn ran(&mut self, node: i64, action: &str, text: &str, data: Option<&str>) -> ToolOutput {
            let action = classify(action).expect("action");
            let mut outcome = Ok(output(text, data));
            self.state.settle(node, &action, &mut outcome, self.now);
            outcome.expect("output")
        }

        fn browsed(&mut self, kind: &str, text: &str) -> ToolOutput {
            let mut outcome = Ok(output(text, None));
            self.state.settle_browser(1, kind, &mut outcome);
            outcome.expect("output")
        }

        fn refuses_browser(&self, kind: &str) -> bool {
            self.state.refuse_browser(1, kind).is_some()
        }
    }

    fn output(text: &str, data: Option<&str>) -> ToolOutput {
        ToolOutput {
            text: text.to_owned(),
            image: data.map(|data| nodes::Image {
                mime: "image/png",
                data: data.to_owned(),
            }),
            observation: true,
        }
    }

    #[test]
    fn a_window_input_needs_a_fresh_look_at_that_window_on_that_node() {
        let mut turn = Turn::new();
        assert!(turn.refuses(1, TYPE), "never looked at");
        turn.ran(1, TREE, "tree", None);
        assert!(!turn.refuses(1, TYPE));
        assert!(turn.refuses(2, TYPE), "another node");
        assert!(turn.refuses(1, CLICK), "a tree alone has no pixels");

        // Its inputs that work keep the look alive, silence does not.
        turn.now += FRESH;
        assert!(!turn.refuses(1, TYPE));
        turn.ran(1, TYPE, "ok", None);
        turn.now += FRESH;
        assert!(!turn.refuses(1, TYPE));
        turn.now += Duration::from_secs(1);
        assert!(turn.refuses(1, TYPE));

        // Another window looked at since.
        turn.ran(1, LOOK, "tree", Some("a"));
        assert!(!turn.refuses(1, CLICK));
        turn.ran(1, OTHER, "tree", Some("b"));
        assert!(turn.refuses(1, TYPE) && turn.refuses(1, CLICK));
    }

    #[test]
    fn a_pointer_needs_the_latest_image_to_be_its_windows() {
        let mut turn = Turn::new();
        turn.ran(1, LOOK, "tree", Some("a"));
        turn.ran(1, SHOT, "{}", Some("b"));
        assert!(turn.refuses(1, CLICK), "the desktop's pixels came later");
        assert!(!turn.refuses(1, TYPE), "typing takes no pixels");
        turn.ran(1, TREE, "tree", None);
        assert!(turn.refuses(1, CLICK));

        // A new tree keeps the window known, but its image grows old.
        turn.ran(1, LOOK, "tree", Some("a"));
        turn.now += FRESH;
        turn.ran(1, TREE, "tree", None);
        assert!(!turn.refuses(1, CLICK));
        turn.now += Duration::from_secs(1);
        assert!(!turn.refuses(1, TYPE));
        assert!(turn.refuses(1, CLICK));

        // Any input may have changed what the image shows.
        for input in [CLICK, TYPE] {
            turn.ran(1, LOOK, "tree", Some("a"));
            assert!(!turn.refuses(1, CLICK));
            turn.ran(1, input, "ok", None);
            assert!(turn.refuses(1, CLICK), "{input}");
            assert!(!turn.refuses(1, TYPE), "{input}");
        }
    }

    #[test]
    fn a_desktop_input_needs_its_own_screenshot_after_the_first_action() {
        let mut turn = Turn::new();
        assert!(!turn.refuses(1, PLAIN), "the turn's first action");
        turn.ran(1, PLAIN, "ok", None);
        assert!(turn.refuses(1, PLAIN), "not a second time");
        turn.ran(2, SHOT, "error: no display", None);
        assert!(turn.refuses(2, PLAIN), "a failed look is none");

        turn.ran(1, SHOT, "{}", Some("a"));
        assert!(!turn.refuses(1, PLAIN));
        turn.ran(1, PLAIN, "ok", None);
        assert!(turn.refuses(1, PLAIN), "one look, one input");
        assert!(!turn.refuses(3, PLAIN), "screens are apart");

        turn.ran(1, SHOT, "{}", Some("a"));
        turn.now += FRESH + Duration::from_secs(1);
        assert!(turn.refuses(1, PLAIN), "too long ago");
    }

    #[test]
    fn a_lost_window_never_turns_into_a_desktop_input() {
        let mut turn = Turn::new();
        turn.ran(1, SHOT, "{}", Some("a"));
        turn.ran(1, LOOK, "tree", Some("b"));
        assert!(turn.refuses(1, PLAIN), "the turn works in a window now");

        let answer = turn.ran(1, TYPE, "error: action failed", None);
        assert!(
            answer
                .text
                .starts_with("error: action failed\n\n[croffle] ")
        );
        assert!(turn.refuses(1, TYPE) && turn.refuses(1, CLICK) && turn.refuses(1, PLAIN));

        // A fault, such as a node that went offline, does the same.
        turn.ran(1, LOOK, "tree", Some("c"));
        let input = classify(TYPE).expect("action");
        let mut outcome = Err(Fault::Unavailable);
        turn.state.settle(1, &input, &mut outcome, turn.now);
        assert!(turn.refuses(1, TYPE) && turn.refuses(1, PLAIN));

        // Meaning the desktop takes a screenshot of it.
        turn.ran(1, SHOT, "{}", Some("d"));
        assert!(!turn.refuses(1, PLAIN));
    }

    #[test]
    fn the_working_window_is_named_again_with_later_looks_elsewhere() {
        let mut turn = Turn::new();
        assert_eq!(turn.ran(1, LIST, "[]", None).text, "[]");
        assert_eq!(turn.ran(1, SHOT, "{}", Some("a")).text, "{}");
        turn.ran(1, LOOK, "tree", Some("a"));
        turn.ran(1, TYPE, "ok", None);
        // Only looked at: the turn still works in the first one.
        turn.ran(1, OTHER, "tree", Some("b"));
        turn.ran(1, TYPE, "error: action failed", None);
        for look in [LIST, SHOT] {
            let text = turn.ran(1, look, "[]", None).text;
            assert!(text.contains("pid 4 and window_id 7 on node 1"), "{text}");
            assert!(turn.refuses(1, TYPE), "{look} is no look at the window");
        }
    }

    #[test]
    fn only_the_same_image_of_the_same_thing_in_a_row_is_left_out() {
        let mut turn = Turn::new();
        assert!(turn.ran(1, LOOK, "one", Some("a")).image.is_some());
        let again = turn.ran(1, LOOK, "two", Some("a"));
        assert!(again.image.is_none() && again.observation);
        assert_eq!(again.text, format!("two\n\n[croffle] {UNCHANGED}"));
        assert!(!turn.refuses(1, CLICK), "the turn has these pixels");

        // Other pixels, another window, another node, another crop.
        assert!(turn.ran(1, LOOK, "", Some("b")).image.is_some());
        assert!(turn.ran(1, OTHER, "", Some("b")).image.is_some());
        assert!(turn.ran(2, OTHER, "", Some("b")).image.is_some());
        let zoom = |x2: u32| {
            format!(r#"{{"type":"zoom","pid":4,"window_id":8,"x1":0,"y1":0,"x2":{x2},"y2":9}}"#)
        };
        assert!(turn.ran(2, &zoom(9), "", Some("b")).image.is_some());
        assert!(turn.ran(2, &zoom(8), "", Some("b")).image.is_some());
        // Seen before, but another image came since.
        assert!(turn.ran(1, LOOK, "", Some("b")).image.is_some());

        // Answers without an image do not come between.
        turn.ran(1, TYPE, "ok", None);
        turn.ran(1, TREE, "tree", None);
        assert!(turn.ran(1, LOOK, "", Some("b")).image.is_none());
    }

    #[test]
    fn a_browser_screenshot_is_left_out_only_for_its_own_tab() {
        let mut turn = Turn::new();
        let shot = |turn: &mut Turn| {
            let mut outcome = Ok(output("{}", Some("a")));
            turn.state.settle_browser(1, "screenshot", &mut outcome);
            outcome.expect("output").image.is_some()
        };
        assert!(shot(&mut turn));
        assert!(!shot(&mut turn));
        let landed = json!({ "ok": true, "tab": "t2", "index": 1 }).to_string();
        turn.browsed("tab", &landed);
        assert!(shot(&mut turn));
        assert!(!shot(&mut turn));
    }

    #[test]
    fn refs_of_an_earlier_page_need_a_new_snapshot() {
        let mut turn = Turn::new();
        assert!(!turn.refuses_browser("click"), "nothing known yet");
        turn.browsed("open", "done");
        assert!(turn.refuses_browser("click") && turn.refuses_browser("fill"));
        for kind in ["press", "open", "new_tab"] {
            assert!(!turn.refuses_browser(kind), "{kind}");
        }
        turn.browsed("snapshot", "error: no page");
        assert!(turn.refuses_browser("click"));
        turn.browsed("snapshot", "@e1");
        assert!(!turn.refuses_browser("click"));
        turn.browsed("click", "error: action failed");
        assert!(turn.refuses_browser("click"), "the page may have changed");
    }

    #[test]
    fn after_the_user_had_control_the_turn_is_led_back_to_its_tab() {
        let mut turn = Turn::new();
        turn.browsed("snapshot", "@e1");
        // Numbers alone are taken from an answer that holds page data.
        let landed = json!({
            "ok": true, "url": "https://example.com/", "title": "secret", "tab": "t9", "index": 3,
        });
        turn.browsed("click", &landed.to_string());
        let mut outcome = Err(Fault::Conflict);
        turn.state.settle_browser(1, "click", &mut outcome);
        assert_eq!(outcome, Err(Fault::Conflict));
        assert!(turn.refuses_browser("click"));

        let tabs = turn.browsed("tabs", "tabs").text;
        assert!(tabs.starts_with("tabs\n\n[croffle] ") && tabs.contains("index 3"));
        assert!(!tabs.contains("secret"), "{tabs}");
        assert_eq!(turn.browsed("tabs", "tabs").text, "tabs", "said once");
    }
}
