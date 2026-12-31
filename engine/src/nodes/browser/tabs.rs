//! Which chat works in which tab of one bot's browser.
//!
//! All chats of a bot share its browser, which acts on one active tab. This
//! [`Board`] remembers the tabs of each chat, and every call of the agent is
//! sent with a [`Pin`] that names them, so the browser switches to the chat's
//! tab and acts there in one step. A call that opens another tab, or a page
//! that does, moves the chat there. The browser answers a pinned call with a
//! line that names the chat's tabs and all open ones ([`Board::settle`]); it
//! never leaves the engine.
//!
//! - A chat never acts in, switches to, or loads a page into the tab of
//!   another chat. Its first `open` gets a new tab.
//! - A tab goes by a name that no other tab gets, also not after the browser
//!   started anew. The index the agent gives for `tab` is that of the listing
//!   it got last, whatever was opened or closed since.
//! - Closed tabs are dropped with the next answer, those of a browser that
//!   started anew included, and those of chats that ended when another turn
//!   begins to use the browser. No tab is ever closed for it.
//! - The Board is in memory. After a restart of the engine no tab has a chat;
//!   a chat then opens pages in new tabs or takes on the active one by looking
//!   at it.
//!
//! A browser from before `pin` refuses the field. It has one tab in use, so
//! the Board only knows whose that is, by the ID its actions answer: another
//! chat gets a tab of its own with `open`, `new_tab`, or `tab` before it may
//! do anything else there, and an index means what it means to that browser.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::time::Instant;

use super::{Action, Page, is_tab};

/// Starts the line for the engine before the answer to a pinned call.
const HEADER: &str = "Croffle-tab/1 ";
/// Most chats remembered for one browser; the one that used it least recently
/// goes first.
const MAX_CHATS: usize = 64;
/// Most tabs of one chat, and of all others in one pin, as the browser takes
/// them.
const MAX_OWN: usize = 64;
const MAX_OTHERS: usize = 256;
/// Most open tabs in an answer. No browser has that many.
const MAX_OPEN: usize = 4096;
/// Apart from each other where the revisions of two chats begin, so that a
/// chat that is remembered anew never has one it had before.
const APART: u64 = 1 << 32;

/// Refuses an index the chat got no listing with.
const UNLISTED: &str = "error: conflict. Nothing was sent. You have no list of the tabs with that \
                        index: use tabs first.";
/// Refuses the tab of another chat.
const TAKEN: &str = "error: conflict. Nothing was sent. That tab belongs to another chat of \
                     yours. To see its page, open its address with new_tab in a tab of your own.";
/// Refuses anything else in the only tab in use, where the browser is from
/// before `pin`.
const OTHERS: &str = "error: conflict. Nothing was sent. Another chat of yours works in the tab \
                      that is shown. Use tabs first. Then switch to your own tab, or open your \
                      page with open or new_tab.";

/// The tabs an action may and may not act in, as the browser takes them.
#[derive(Serialize)]
pub(super) struct Pin {
    /// Those of the chat, the current one last.
    own: Vec<String>,
    others: Vec<String>,
    /// The one that `tab` means.
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<String>,
}

/// How an action of the agent goes to the browser.
pub(super) enum Way {
    /// As it is, with this pin.
    Pinned(Pin),
    /// As it is.
    Plain,
    /// Not at all, for this reason.
    Refused(&'static str),
}

/// What the browser says about its tabs in [`HEADER`]'s line.
#[derive(Deserialize)]
struct Header {
    own: Vec<String>,
    /// All of them, by index.
    open: Vec<String>,
}

#[derive(Default)]
struct Chat {
    /// Names of its tabs, the current one last.
    own: Vec<String>,
    /// The tab at each index the chat was told.
    told: BTreeMap<u32, String>,
    /// Where its revisions begin, and how many there were.
    first: u64,
    count: u64,
    /// The [`Board::taken`] its last look came after.
    looked: u64,
    /// Turns that use this browser.
    turns: usize,
    used: Option<Instant>,
}

/// The tabs of one browser and the chats in them.
#[derive(Default)]
pub(super) struct Board {
    /// By session ID; 0 stands for a caller without a chat.
    chats: HashMap<i64, Chat>,
    /// How many chats there ever were here.
    known: u64,
    /// Counts what concerns every chat; see [`Board::revision`].
    shared: u64,
    /// How often a viewer took control.
    taken: u64,
    /// The chat that acted last, and in a browser from before `pin` the tab
    /// that is active.
    last: Option<i64>,
    active: Option<String>,
}

/// The tab IDs of a pinned name and of one from an older browser are alike.
fn id(name: &str) -> &str {
    name.split_once('.').map_or(name, |(id, _)| id)
}

impl Board {
    fn chat(&mut self, chat: i64) -> &mut Chat {
        if !self.chats.contains_key(&chat) {
            if self.chats.len() >= MAX_CHATS {
                let idle = self.chats.iter().filter(|(_, chat)| chat.turns == 0);
                let oldest = idle.min_by_key(|(_, chat)| chat.used).map(|(id, _)| *id);
                if let Some(oldest) = oldest {
                    self.chats.remove(&oldest);
                }
            }
            self.known += 1;
        }
        let first = self.known.wrapping_mul(APART);
        self.chats.entry(chat).or_insert_with(|| Chat {
            first,
            ..Chat::default()
        })
    }

    /// Counts what a turn of `chat` may have to know of: its own chat's
    /// actions and looks, submitted forms and a viewer that took control.
    pub(super) fn revision(&mut self, chat: i64) -> u64 {
        let shared = self.shared;
        let chat = self.chat(chat);
        shared.wrapping_add(chat.first).wrapping_add(chat.count)
    }

    /// Notes one more of them by `chat`, or with `all` one that concerns
    /// every chat; the revision before it.
    pub(super) fn revise(&mut self, chat: i64, all: bool) -> u64 {
        let before = self.revision(chat);
        if all {
            self.shared = self.shared.wrapping_add(1);
        } else {
            self.chat(chat).count += 1;
        }
        before
    }

    /// Whether `chat` must look at the page before it acts, since a viewer had
    /// control. Without a tab of its own there is nothing to look at: its
    /// first page gets a new one.
    pub(super) fn must_look(&mut self, chat: i64, pinned: bool) -> bool {
        let taken = self.taken;
        let chat = self.chat(chat);
        chat.looked != taken && !(pinned && chat.own.is_empty())
    }

    pub(super) fn looked(&mut self, chat: i64) {
        self.chat(chat).looked = self.taken;
    }

    /// A viewer took control. The chat that acted last, which goes along to a
    /// free tab that the viewer leaves active.
    pub(super) fn taken(&mut self) -> Option<i64> {
        self.taken += 1;
        self.shared = self.shared.wrapping_add(1);
        self.last
    }

    /// How `action` of `chat` goes to a browser that takes a pin, or not.
    pub(super) fn way(&mut self, chat: i64, action: &mut Action, pinned: bool) -> Way {
        self.chat(chat).used = Some(Instant::now());
        self.last = Some(chat);
        if !pinned {
            let active = self.active.as_deref();
            let taken = active.is_some_and(|tab| self.taker(chat, tab).is_some());
            return match action {
                Action::Resume { url } if taken => {
                    *action = Action::NewTab {
                        url: std::mem::take(url),
                    };
                    Way::Plain
                }
                Action::Tabs {} | Action::Tab { .. } | Action::NewTab { .. } => Way::Plain,
                _ if taken => Way::Refused(OTHERS),
                _ => Way::Plain,
            };
        }
        let mut to = None;
        if let Action::Tab { index } = action {
            let Some(name) = self.chat(chat).told.get(index).cloned() else {
                return Way::Refused(UNLISTED);
            };
            if self.taker(chat, &name).is_some() {
                return Way::Refused(TAKEN);
            }
            to = Some(name);
        }
        let others = self.chats.iter().filter(|(other, _)| **other != chat);
        let others = others.flat_map(|(_, other)| &other.own);
        let others = others.take(MAX_OTHERS).cloned().collect();
        Way::Pinned(Pin {
            own: self.chat(chat).own.clone(),
            others,
            to,
        })
    }

    /// The other chat than `chat` whose tab `name` is.
    fn taker(&self, chat: i64, name: &str) -> Option<i64> {
        let mut others = self.chats.iter().filter(|(other, _)| **other != chat);
        let taker = others.find(|(_, other)| other.own.iter().any(|own| own == name));
        taker.map(|(other, _)| *other)
    }

    /// Takes the line about tabs off `text`, the answer that worked to a
    /// pinned `action` of `chat`. `None` for an answer without one.
    pub(super) fn settle(&mut self, chat: i64, action: &Action, text: &mut String) -> Option<()> {
        let (line, _) = text.strip_prefix(HEADER)?.split_once('\n')?;
        let Header { mut own, open } = serde_json::from_str(line).ok()?;
        let end = HEADER.len() + line.len() + 1;
        let known: HashSet<&str> = open.iter().map(String::as_str).collect();
        if open.len() > MAX_OPEN
            || !open.iter().all(|name| is_tab(name))
            || !own.iter().all(|name| known.contains(name.as_str()))
        {
            return None;
        }
        // The first call to come decides about a tab that two could claim.
        own.retain(|name| self.taker(chat, name).is_none());
        own.drain(..own.len().saturating_sub(MAX_OWN));
        for other in self.chats.values_mut() {
            other.own.retain(|name| known.contains(name.as_str()));
        }
        let current = own.last().and_then(|own| {
            let at = open.iter().position(|name| name == own)?;
            Some((u32::try_from(at).ok()?, own.clone()))
        });
        let state = self.chat(chat);
        state.own = own;
        match action {
            // These list every tab with its index,
            Action::Tabs {} | Action::Screenshot {} => {
                state.told = (0..).zip(open).collect();
            }
            // these no tab at all,
            Action::Snapshot { .. } | Action::Read { .. } => {}
            // and any other the one it left the chat in.
            _ => state.told.extend(current),
        }
        text.replace_range(..end, "");
        Some(())
    }

    /// Notes the tab in the answer `text` to an action of `chat` in a browser
    /// from before `pin`.
    pub(super) fn landed(&mut self, chat: i64, text: &str) {
        let Some(tab) = tab(text) else { return };
        if self.taker(chat, &tab).is_none() {
            self.chat(chat).own = vec![tab.clone()];
        }
        self.active = Some(tab);
    }

    /// Notes the tab in the answer `text` to an action of a viewer. `chat`,
    /// which acted last before that viewer took control, goes on in it unless
    /// it is another chat's.
    pub(super) fn left(&mut self, chat: Option<i64>, text: &str) {
        let Some(tab) = tab(text) else { return };
        let taken = |(other, state): (&i64, &Chat)| {
            Some(*other) != chat && state.own.iter().any(|own| id(own) == tab)
        };
        if let Some(chat) = chat
            && !self.chats.iter().any(taken)
        {
            let own = &mut self.chat(chat).own;
            let known = own.iter().position(|own| id(own) == tab);
            let name = known.map_or_else(|| tab.clone(), |at| own.remove(at));
            own.push(name);
        }
        self.active = Some(tab);
    }

    /// Forgets every tab: another browser answers now, one that takes a pin
    /// or no longer does.
    pub(super) fn forget_tabs(&mut self) {
        self.shared = self.shared.wrapping_add(1);
        self.active = None;
        for chat in self.chats.values_mut() {
            chat.own.clear();
            chat.told.clear();
        }
    }

    /// The other chats that have tabs here.
    pub(super) fn others(&self, chat: i64) -> Vec<i64> {
        let others = self.chats.iter();
        let others = others.filter(|(other, state)| **other != chat && !state.own.is_empty());
        others.map(|(other, _)| *other).collect()
    }

    /// Leaves the tabs of `chat`, which has ended, to whoever wants them.
    pub(super) fn end(&mut self, chat: i64) {
        if self.chats.get(&chat).is_some_and(|chat| chat.turns == 0) {
            self.chats.remove(&chat);
        }
    }

    /// A turn of `chat` begins to use the browser, or with `false` ends.
    pub(super) fn turn(&mut self, chat: i64, begins: bool) {
        let chat = self.chat(chat);
        chat.turns = if begins {
            chat.turns + 1
        } else {
            chat.turns.saturating_sub(1)
        };
    }

    /// Writes the chats into the tabs of `page` that they work in.
    pub(super) fn label(&self, page: &mut Page) {
        for tab in &mut page.tabs {
            let name = tab.pin.as_deref().or(tab.id.as_deref());
            let found = name.and_then(|name| {
                let mut chats = self.chats.iter();
                chats.find(|(_, chat)| {
                    chat.own
                        .last()
                        .is_some_and(|own| own == name || own == id(name))
                })
            });
            let found = found.filter(|(chat, _)| **chat > 0);
            tab.chat = found.map(|(chat, _)| chat.to_string());
            tab.busy = found.is_some_and(|(_, chat)| chat.turns > 0);
        }
    }
}

/// The ID of the active tab that the answer of an action names.
fn tab(text: &str) -> Option<String> {
    let state: Value = serde_json::from_str(text).ok()?;
    let tab = state.get("tab")?.as_str().filter(|tab| is_tab(tab))?;
    Some(tab.to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const A: i64 = 7;
    const B: i64 = 8;

    fn resume() -> Action {
        Action::Resume {
            url: "https://example.com/".into(),
        }
    }

    fn sent(way: Way) -> Value {
        match way {
            Way::Pinned(pin) => serde_json::to_value(pin).expect("a pin"),
            Way::Plain => json!("plain"),
            Way::Refused(why) => json!(why),
        }
    }

    impl Board {
        /// Runs `action` for `chat` in a browser that answers with these tabs.
        fn ran(&mut self, chat: i64, mut action: Action, own: &[&str], open: &[&str]) -> Value {
            let way = sent(self.way(chat, &mut action, true));
            let line = json!({"own": own, "open": open});
            let mut text = format!("{HEADER}{line}\nCroffle-tab/1 is page text");
            assert!(self.settle(chat, &action, &mut text).is_some());
            assert_eq!(text, "Croffle-tab/1 is page text");
            way
        }
    }

    #[test]
    fn every_chat_is_sent_with_its_own_tabs_and_those_of_the_others() {
        let mut board = Board::default();
        let first = board.ran(A, resume(), &["t1.a"], &["t1.a"]);
        assert_eq!(first, json!({"own": [], "others": []}));
        let second = board.ran(B, resume(), &["t2.b"], &["t1.a", "t2.b"]);
        assert_eq!(second, json!({"own": [], "others": ["t1.a"]}));
        // A page opened another tab, where the chat goes on.
        let click = || Action::Click {
            target: "@e1".into(),
        };
        let popup = board.ran(A, click(), &["t1.a", "t3.c"], &["t1.a", "t2.b", "t3.c"]);
        assert_eq!(popup, json!({"own": ["t1.a"], "others": ["t2.b"]}));
        // Both of them were closed, and the browser named them no more.
        let closed = board.ran(B, click(), &["t2.b"], &["t2.b"]);
        assert_eq!(closed, json!({"own": ["t2.b"], "others": ["t1.a", "t3.c"]}));
        assert_eq!(
            sent(board.way(A, &mut click(), true)),
            json!({"own": [], "others": ["t2.b"]})
        );
    }

    #[test]
    fn an_index_means_the_tab_the_chat_was_told_of() {
        let mut board = Board::default();
        let tab = |index| Action::Tab { index };
        assert_eq!(sent(board.way(A, &mut tab(0), true)), json!(UNLISTED));
        let open = ["t1.a", "t2.b", "t3.c"];
        board.ran(B, resume(), &["t2.b"], &open);
        board.ran(A, Action::Tabs {}, &["t1.a"], &open);
        // The first tab closes, which moves the others.
        board.ran(B, Action::Back {}, &["t2.b"], &["t2.b", "t3.c"]);
        let way = sent(board.way(A, &mut tab(2), true));
        assert_eq!(way["to"], "t3.c");
        assert_eq!(sent(board.way(A, &mut tab(1), true)), json!(TAKEN));
        assert_eq!(sent(board.way(A, &mut tab(3), true)), json!(UNLISTED));
    }

    #[test]
    fn a_line_that_is_none_changes_nothing() {
        let mut board = Board::default();
        board.ran(A, resume(), &["t1.a"], &["t1.a"]);
        for bad in [
            "url: https://example.com/\n\npage",
            "Croffle-tab/1 {}\npage",
            "Croffle-tab/1 {\"own\":[\"t9\"],\"open\":[\"t1.a\"]}\npage",
            "Croffle-tab/1 {\"own\":[],\"open\":[\"a b\"]}\npage",
            "Croffle-tab/1 {\"own\":[],\"open\":[]}",
        ] {
            let mut text = bad.to_owned();
            assert_eq!(board.settle(A, &Action::Back {}, &mut text), None, "{bad}");
            assert_eq!(text, bad);
        }
        let way = sent(board.way(B, &mut resume(), true));
        assert_eq!(way["others"], json!(["t1.a"]));
    }

    #[test]
    fn a_revision_counts_for_one_chat_or_for_all_and_never_repeats() {
        let mut board = Board::default();
        let (a, b) = (board.revision(A), board.revision(B));
        assert_eq!(board.revise(A, false), a);
        assert_eq!((board.revision(A), board.revision(B)), (a + 1, b));
        board.revise(A, true);
        assert_eq!((board.revision(A), board.revision(B)), (a + 2, b + 1));
        assert!(!board.must_look(A, false));
        board.taken();
        assert_eq!((board.revision(A), board.revision(B)), (a + 3, b + 2));
        board.end(A);
        let anew = board.revision(A);
        assert!(anew > a + 3 && anew != board.revision(B));
    }

    #[test]
    fn after_a_viewer_every_chat_looks_for_itself() {
        let mut board = Board::default();
        board.ran(A, resume(), &["t1.a"], &["t1.a"]);
        board.ran(B, resume(), &["t2.b"], &["t1.a", "t2.b"]);
        board.taken();
        assert!(board.must_look(A, true) && board.must_look(B, true));
        board.looked(A);
        assert!(!board.must_look(A, true) && board.must_look(B, true));
        // One without a tab opens its first page anywhere but there.
        assert!(!board.must_look(9, true) && board.must_look(9, false));
    }

    #[test]
    fn the_chat_that_acted_last_follows_the_viewer_into_a_free_tab_only() {
        let mut board = Board::default();
        board.ran(A, resume(), &["t1.a"], &["t1.a"]);
        board.ran(B, resume(), &["t2.b"], &["t1.a", "t2.b"]);
        let follows = board.taken();
        assert_eq!(follows, Some(B));
        board.left(follows, r#"{"ok":true,"tab":"t1"}"#);
        assert_eq!(board.chat(B).own, ["t2.b"]);
        board.left(follows, r#"{"ok":true,"tab":"t5"}"#);
        assert_eq!(board.chat(B).own, ["t2.b", "t5"]);
        board.left(follows, r#"{"ok":true,"tab":"t2"}"#);
        assert_eq!(board.chat(B).own, ["t5", "t2.b"]);
        assert_eq!(board.chat(A).own, ["t1.a"]);
    }

    #[test]
    fn an_older_browser_keeps_one_chat_out_of_the_tab_of_another() {
        let mut board = Board::default();
        let mut open = resume();
        assert_eq!(sent(board.way(A, &mut open, false)), "plain");
        assert!(matches!(open, Action::Resume { .. }));
        board.landed(A, r#"{"ok":true,"tab":"t1","index":0}"#);
        for mut action in [
            Action::Snapshot { offset: 0 },
            Action::Press {
                key: "Enter".into(),
            },
            Action::Reload {},
            Action::CloseTab { tab: None },
        ] {
            assert_eq!(sent(board.way(B, &mut action, false)), OTHERS);
            assert_eq!(sent(board.way(A, &mut action, false)), "plain");
        }
        assert_eq!(sent(board.way(B, &mut open, false)), "plain");
        assert!(matches!(open, Action::NewTab { .. }));
        board.landed(B, r#"{"ok":true,"tab":"t2","index":1}"#);
        assert_eq!(sent(board.way(A, &mut Action::Back {}, false)), OTHERS);
        // Its own index took it to the other's tab, where it may do nothing.
        board.landed(A, r#"{"ok":true,"tab":"t2","index":1}"#);
        assert_eq!(sent(board.way(A, &mut Action::Back {}, false)), OTHERS);
        board.landed(A, r#"{"ok":true,"tab":"t1","index":0}"#);
        assert_eq!(sent(board.way(A, &mut Action::Back {}, false)), "plain");
    }

    #[test]
    fn only_the_tab_a_chat_works_in_names_it_and_no_later_browsers() {
        let mut board = Board::default();
        board.ran(A, resume(), &["t1.a", "t2.b"], &["t1.a", "t2.b", "t3.c"]);
        board.turn(A, true);
        let page = json!({"url": "", "tabs": [
            {"index": 0, "title": "", "active": false, "id": "t1", "pin": "t1.a"},
            {"index": 1, "title": "", "active": true, "id": "t2", "pin": "t2.b",
                "chat": "99", "busy": true},
            {"index": 2, "title": "", "active": false, "id": "t2", "pin": "t2.z",
                "chat": "99", "busy": true}
        ]});
        let mut page: Page = serde_json::from_value(page).expect("a page");
        let labels = |page: &Page| {
            let page = serde_json::to_value(page).expect("JSON");
            let tabs = page["tabs"].as_array().expect("tabs").iter();
            tabs.map(|tab| {
                assert_eq!(tab.get("pin"), None);
                (tab.get("chat").cloned(), tab.get("busy").cloned())
            })
            .collect::<Vec<_>>()
        };
        // What the browser itself says of chats counts for nothing.
        assert_eq!(labels(&page), [(None, None), (None, None), (None, None)]);
        board.label(&mut page);
        let named = Some(json!("7"));
        assert_eq!(
            labels(&page),
            [
                (None, None),
                (named.clone(), Some(json!(true))),
                (None, None)
            ]
        );
        board.turn(A, false);
        board.label(&mut page);
        assert_eq!(labels(&page)[1], (named, None));
        board.end(A);
        board.label(&mut page);
        assert_eq!(labels(&page)[1], (None, None));
    }

    #[test]
    fn the_board_stays_bounded_and_keeps_chats_at_work() {
        let mut board = Board::default();
        board.turn(1, true);
        for chat in 1..=300 {
            board.way(chat, &mut resume(), true);
        }
        assert_eq!(board.chats.len(), MAX_CHATS);
        assert!(board.chats.contains_key(&1) && board.chats.contains_key(&300));
    }
}
