//! The tabs of several chats in one bot's browser.
//!
//! agent-browser acts on one active tab. With a `pin` beside an action's own
//! fields the engine says which tabs belong to the chat that acts and which
//! to other chats: `"pin":{"own":["t2.1f0c9ab3"],"others":["t1.77aa01de"]}`.
//! `own` ends with the tab the chat works in. A name is a tab's ID and the
//! start of its target, which no tab of a later Chrome has, although that
//! counts its IDs from 1 again; the ID alone does too.
//!
//! The switch to the chat's tab and the action are one step under the bot's
//! `order`, so no other action comes in between. A tab that a page opened
//! belongs to the chat of the tab it came from, and that chat goes on in it.
//! A chat without a tab of its own looks at the active one, unless that is
//! another chat's, and opens a page in a new tab, unless the active one is
//! blank and nobody's. An action never moves on to another tab by itself when
//! the chat's is gone: what it aimed at is gone too.
//!
//! `tab` goes by `to`, the name of a tab, and not by its `index`, which other
//! tabs move. A tab of another chat is refused.
//!
//! agent-browser forgets every element reference when it switches. The ones of
//! a page that did not change are the same in the next snapshot, and no two
//! tabs ever share one, so a snapshot after the switch brings back those that
//! still hold and leaves the others unknown.
//!
//! The answer starts with a line for the engine alone, [`HEADER`] and
//! `{"own":[…],"open":[…]}`: the chat's tabs after the action, the current one
//! last, and all open tabs in the order of their index. An engine from before
//! sends no `pin` and gets no such line.
//!
//! agent-browser cannot go back to a tab with an open `confirm` or `prompt`.
//! Such a dialog is dismissed, never accepted, before another chat's action
//! leaves the tab, and the chat's next action there is refused once. One that
//! opens later, while the tab is not active, leaves that tab unusable for the
//! bot; it is told so at once instead of at the end of its time.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Duration, timeout};
use url::Url;

use super::cdp::{Connection, endpoint};
use super::{
    Action, Browser, CHANGING, CLOSED, FAILED, State, Tab, Turn, dialog, is_id, lines, tabs,
};

/// Starts the first line of an answer to an action with a `pin`.
const HEADER: &str = "Croffle-tab/1 ";
/// Answers a `pin` that is none. The engine tells by it, asking with `null`,
/// a browser that knows the field from an older one.
const BAD_PIN: &str = "pin must name the tabs of the chat that acts and those of others";
const MAX_OWN: usize = 64;
const MAX_OTHERS: usize = 256;
/// Longest way back from a tab over those that opened it.
const MAX_CHAIN: usize = 8;
/// Bytes of a target in a tab's name.
const TARGET: usize = 8;
/// Time for Chrome to name the openers of tabs.
const OPENERS: Duration = Duration::from_secs(1);
/// Time for a page to answer before it counts as blocked. agent-browser takes
/// 13 seconds or more to find that out.
const ANSWER: Duration = Duration::from_secs(3);

const NO_TAB_YET: &str = "this chat has no tab in this browser yet, so nothing was done; take a \
                          snapshot, use tabs, or open a page first";
const NOT_YOURS: &str = "the tab shown now belongs to another chat; open the page you need, or \
                         use tabs and switch to one that is not another chat's";
const TAKEN: &str = "that tab belongs to another chat, so nothing was done; open its address with \
                     new_tab to work in a tab of your own";
const GONE: &str = "the tab this chat worked in is closed, so nothing was done; take a snapshot \
                    to see what is open now, or open the page again";
const DISMISSED: &str = "another chat used this browser meanwhile, which dismissed the dialog of \
                         this tab without accepting it, so nothing was done; take a new snapshot";
const STUCK: &str = "the tab does not answer, perhaps because a dialog opened there, so nothing \
                     was done; open its address with new_tab, or ask the user to look at it";

/// Whose tabs are whose, as the engine knows it.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Pin<'a> {
    #[serde(borrow)]
    own: Vec<&'a str>,
    others: Vec<&'a str>,
    #[serde(default)]
    to: Option<&'a str>,
}

impl<'a> Pin<'a> {
    /// The `pin` of `action`, if it has one.
    pub(super) fn parse(action: &'a Value) -> Result<Option<Self>, &'static str> {
        let Some(pin) = action.get("pin") else {
            return Ok(None);
        };
        Self::deserialize(pin)
            .ok()
            .filter(|pin| {
                let mut names = pin.own.iter().chain(&pin.others).chain(&pin.to);
                pin.own.len() <= MAX_OWN
                    && pin.others.len() <= MAX_OTHERS
                    && names.all(|name| is_id(name))
            })
            .map(Some)
            .ok_or(BAD_PIN)
    }
}

/// What a pin changes about how an action is carried out.
#[derive(Default)]
pub(super) struct Room {
    /// The target of the tab the action is for. Without a pin it is not known.
    pub(super) target: Option<String>,
    /// Tabs of other chats, by ID.
    pub(super) taken: Vec<String>,
    /// A page opens in a new tab and not in the active one.
    pub(super) fresh: bool,
}

/// The open tabs and whose they are.
struct Places {
    tabs: Vec<Tab>,
    /// Those of the chat, the one it works in last.
    own: Vec<usize>,
    /// Whether each is another chat's.
    taken: Vec<bool>,
}

impl Places {
    async fn new(tabs: Vec<Tab>, pin: &Pin<'_>, chrome: Option<&Url>) -> Self {
        let mut taken: Vec<bool> = tabs
            .iter()
            .map(|tab| pin.others.iter().any(|name| is_named(tab, name)))
            .collect();
        let mut own = Vec::new();
        for name in &pin.own {
            if let Some(at) = tabs.iter().position(|tab| is_named(tab, name))
                && !taken[at]
                && !own.contains(&at)
            {
                own.push(at);
            }
        }
        let strange: Vec<usize> = (0..tabs.len())
            .filter(|at| !taken[*at] && !own.contains(at))
            .collect();
        if !strange.is_empty()
            && strange.len() < tabs.len()
            && let Some(chrome) = chrome
            && let Ok(Some(openers)) = timeout(OPENERS, openers(chrome)).await
        {
            for at in strange {
                let mut target = &tabs[at].target;
                for _ in 0..MAX_CHAIN {
                    let Some(opener) = openers.get(target) else {
                        break;
                    };
                    let from = tabs.iter().position(|tab| tab.target == *opener);
                    if from.is_some_and(|from| taken[from]) {
                        taken[at] = true;
                        break;
                    }
                    if from.is_some_and(|from| own.contains(&from)) {
                        own.push(at);
                        break;
                    }
                    target = opener;
                }
            }
        }
        Self { tabs, own, taken }
    }

    fn active(&self) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.active)
    }

    /// The tab the chat works in is `at` from now on.
    fn enter(&mut self, at: usize) {
        self.own.retain(|own| *own != at);
        self.own.push(at);
    }

    /// The tabs for the AI, one per line. `active` is the one the chat's next
    /// action goes to.
    fn listing(&self) -> String {
        let shown = self.active().filter(|at| !self.taken[*at]);
        let active = self.own.last().copied().or(shown);
        lines(&self.tabs, |at| {
            if active == Some(at) {
                " (active)"
            } else if self.taken[at] {
                " (another chat)"
            } else if shown == Some(at) {
                " (shown to the user)"
            } else {
                ""
            }
        })
    }

    fn header(&self) -> String {
        let own: Vec<String> = self.own.iter().map(|at| name(&self.tabs[*at])).collect();
        let open: Vec<String> = self.tabs.iter().map(name).collect();
        format!("{HEADER}{}\n", json!({"own": own, "open": open}))
    }
}

/// The first bytes of a target.
fn start(target: &str) -> &str {
    &target[..target.floor_char_boundary(TARGET)]
}

/// What the engine calls a tab.
pub(super) fn name(tab: &Tab) -> String {
    match start(&tab.target) {
        "" => tab.id.clone(),
        start => format!("{}.{start}", tab.id),
    }
}

fn is_named(tab: &Tab, name: &str) -> bool {
    name.strip_prefix(tab.id.as_str()).is_some_and(|rest| {
        rest.is_empty()
            || rest
                .strip_prefix('.')
                .is_some_and(|rest| rest == start(&tab.target))
    })
}

/// The target that opened each tab a page opened, also without giving it a
/// way back (`noopener`).
async fn openers(chrome: &Url) -> Option<BTreeMap<String, String>> {
    let mut chrome = Connection::open(chrome).await?;
    let filter = json!({"filter": [{"type": "page"}]});
    let targets = chrome.call(None, "Target.getTargets", filter).await?;
    let targets = targets["targetInfos"].as_array()?.iter();
    let opened = targets.filter_map(|target| {
        let text = |name: &str| target[name].as_str().map(str::to_owned);
        text("targetId").zip(text("openerId"))
    });
    Some(opened.collect())
}

/// Whether the page of `target` is not blocked, as far as Chrome says.
async fn answers(chrome: &Url, target: &str) -> bool {
    let asked = async {
        let mut chrome = Connection::open(chrome).await?;
        let attach = json!({"targetId": target, "flatten": true});
        let session = chrome.call(None, "Target.attachToTarget", attach).await?;
        let session = session["sessionId"].as_str()?;
        let nothing = json!({"expression": "0"});
        chrome
            .call(Some(session), "Runtime.evaluate", nothing)
            .await
    };
    timeout(ANSWER, asked).await.is_ok()
}

/// Whether a tab shows no page yet.
fn is_blank(tab: &Tab) -> bool {
    matches!(
        tab.url.as_str(),
        "" | "about:blank" | "chrome://newtab/" | "chrome://new-tab-page/"
    )
}

/// Whether `action` only looks, also at a tab that is not the chat's yet.
fn looks(action: &Action<'_>) -> bool {
    matches!(
        action,
        Action::Snapshot { .. }
            | Action::Read { .. }
            | Action::Screenshot
            | Action::Observe { .. }
            | Action::Wait(_)
    )
}

/// What there is to know before an action runs in the chat's tab.
struct Arrived {
    places: Places,
    chrome: Option<Url>,
    room: Room,
}

impl Browser {
    /// Runs `action` in the tab of the chat that `pin` is about, see the
    /// module. The caller holds the bot's `order`.
    pub(super) async fn pinned(
        &self,
        bot: i64,
        action: &Action<'_>,
        pin: &Pin<'_>,
        turn: &Turn,
    ) -> Result<(String, Vec<u8>), &'static str> {
        if matches!(
            action,
            Action::Frame | Action::Zoom(_) | Action::CloseTab(Some(_))
        ) {
            return Err(BAD_PIN);
        }
        let Arrived {
            mut places,
            chrome,
            room,
        } = self.arrive(bot, action, pin, turn).await?;
        if matches!(action, Action::Tabs) {
            let text = {
                let state = turn.state.lock().await;
                state.guard.mask_tabs(&mut places.tabs);
                places.listing()
            };
            return Ok((places.header() + &text, Vec::new()));
        }
        let there = places.own.last().map(|at| places.tabs[*at].id.clone());
        let chosen = matches!(action, Action::Tab(_));
        let shown = there.clone().filter(|_| chosen).map(Action::Show);
        let action = shown.as_ref().unwrap_or(action);
        let (mut text, image) = self.perform(bot, action, turn, &room).await?;

        // The latest list, which every action that can change it asks for.
        let mut now = Places::new(turn.cast.tabs(), pin, chrome.as_ref()).await;
        if let Some(there) = &there
            && let Some(at) = now.tabs.iter().position(|tab| tab.id == *there)
        {
            now.enter(at);
        }
        let active = now.active();
        let astray = active.is_some_and(|at| now.taken[at]);
        if looks(action) {
            if astray {
                return Err(CHANGING);
            }
            // A page of the chat opened this one just now.
            if let Some(at) = active.filter(|at| now.own.contains(at)) {
                now.enter(at);
            }
        } else if matches!(action, Action::CloseTab(_)) || astray {
            // Chrome shows whatever tab, or another chat's page just opened
            // one. The answer is about this chat's, if it has one left.
            let mut state = json!({"ok": true});
            if let Some(at) = now.own.last() {
                let (mut held, _acting) = self.enter(bot, turn).await;
                let id = json!(["tab", now.tabs[*at].id]);
                (_, state) = self.act(bot, vec![id], &held.guard).await?;
                held.pointed = false;
                self.keep_zoom(bot, &state["tab"], &mut held).await;
            }
            text = state.to_string();
        } else if let Some(at) = active {
            now.enter(at);
        }
        Ok((now.header() + &text, image))
    }

    /// Has the tab active that `action` is for, and finds out whose the
    /// others are.
    async fn arrive(
        &self,
        bot: i64,
        action: &Action<'_>,
        pin: &Pin<'_>,
        turn: &Turn,
    ) -> Result<Arrived, &'static str> {
        let (mut state, _acting) = self.enter(bot, turn).await;
        let state = &mut *state;
        if matches!(action, Action::Tabs) {
            self.unzoom(bot, action, state).await;
        }
        let commands = [
            json!(["tab", "list"]),
            json!(["get", "cdp-url"]),
            json!(["dialog", "status"]),
        ];
        let mut found = self.batch(bot, &commands, 1).await?;
        let list = tabs(&mut found[0]);
        turn.cast.listed(&list, found.get(2));
        let chrome = found.get(1).and_then(endpoint);
        let blocked = found.get(2).and_then(dialog).is_some();
        state.keep(&list);
        let mut places = Places::new(list, pin, chrome.as_ref()).await;
        let mut room = Room {
            target: None,
            taken: Vec::new(),
            fresh: false,
        };
        for (tab, taken) in places.tabs.iter().zip(&places.taken) {
            if *taken {
                room.taken.push(tab.id.clone());
            }
        }
        let active = places.active();
        let current = places.own.last().copied();
        let free = active.filter(|at| !places.taken[*at]);
        let opens = matches!(action, Action::Open(_) | Action::Resume(_));
        let mut goal = match action {
            Action::Tabs | Action::NewTab(_) => None,
            Action::Tab(_) => {
                let to = pin.to.ok_or(BAD_PIN)?;
                let at = places.tabs.iter().position(|tab| is_named(tab, to));
                let at = at.ok_or(CLOSED)?;
                if places.taken[at] {
                    return Err(TAKEN);
                }
                Some(at)
            }
            _ if opens => current,
            action if looks(action) => Some(current.or(free).ok_or(NOT_YOURS)?),
            _ if pin.own.is_empty() => Some(current.ok_or(NO_TAB_YET)?),
            _ => Some(current.ok_or(GONE)?),
        };
        if let Some(at) = goal
            && !places.tabs[at].active
            && let Some(chrome) = &chrome
            && !answers(chrome, &places.tabs[at].target).await
        {
            if !opens {
                return Err(STUCK);
            }
            goal = None;
        }
        if opens && goal.is_none() {
            room.fresh = !free.is_some_and(|at| is_blank(&places.tabs[at]) && !blocked);
        }
        let leaves = match goal {
            Some(at) => !places.tabs[at].active,
            None => room.fresh || matches!(action, Action::NewTab(_)),
        };
        if leaves && blocked {
            self.batch(bot, &[json!(["dialog", "dismiss"])], 1).await?;
            if let Some(at) = active {
                state.dismissed.insert(places.tabs[at].target.clone());
            }
        }
        if let Some(at) = goal {
            let tab = &places.tabs[at];
            let dismissed = state.dismissed.remove(&tab.target);
            room.target = Some(tab.target.clone());
            if !tab.active && !matches!(action, Action::Tab(_)) {
                let id = tab.id.clone();
                self.show(bot, &id, state, turn).await?;
            }
            if dismissed && !opens && !looks(action) && !matches!(action, Action::Tab(_)) {
                return Err(DISMISSED);
            }
            places.enter(at);
        }
        Ok(Arrived {
            places,
            chrome,
            room,
        })
    }

    /// Makes the tab `id` the active one, with the references that still hold
    /// there.
    async fn show(
        &self,
        bot: i64,
        id: &str,
        state: &mut State,
        turn: &Turn,
    ) -> Result<(), &'static str> {
        let commands = [
            json!(["tab", id]),
            json!(["tab", "list"]),
            json!(["snapshot", "-i"]),
        ];
        let mut done = self.batch(bot, &commands, 2).await?;
        turn.cast.listed(&tabs(&mut done[1]), None);
        // The pointer was over the page before.
        state.pointed = false;
        self.keep_zoom(bot, &id.into(), state).await;
        Ok(())
    }

    /// Makes the tab with the reviewed form the active one, for the engine's
    /// own submission. [`super::forms`] still checks that tab, its document
    /// and its origin.
    pub(super) async fn face(
        &self,
        bot: i64,
        target: &str,
        state: &mut State,
        turn: &Turn,
    ) -> Result<(), &'static str> {
        let commands = [
            json!(["tab", "list"]),
            json!(["get", "cdp-url"]),
            json!(["dialog", "status"]),
        ];
        let mut found = self.batch(bot, &commands, 1).await?;
        let list = tabs(&mut found[0]);
        let tab = list.iter().find(|tab| tab.target == target).ok_or(FAILED)?;
        if tab.active {
            return Ok(());
        }
        if let Some(chrome) = found.get(1).and_then(endpoint)
            && !answers(&chrome, target).await
        {
            return Err(STUCK);
        }
        if found.get(2).and_then(dialog).is_some() {
            self.batch(bot, &[json!(["dialog", "dismiss"])], 1).await?;
            if let Some(active) = list.iter().find(|tab| tab.active) {
                state.dismissed.insert(active.target.clone());
            }
        }
        self.show(bot, &tab.id, state, turn).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: &str, target: &str) -> Tab {
        Tab {
            id: id.into(),
            target: target.into(),
            title: String::new(),
            url: String::new(),
            active: false,
        }
    }

    #[test]
    fn a_name_is_of_one_tab_of_one_chrome() {
        let first = tab("t1", "AAAAAAAABBBB");
        assert_eq!(name(&first), "t1.AAAAAAAA");
        assert_eq!(name(&tab("t1", "")), "t1");
        for named in ["t1", "t1.AAAAAAAA"] {
            assert!(is_named(&first, named), "{named}");
        }
        // The first tab of a Chrome started since, another one, and none.
        for other in ["t1.CCCCCCCC", "t10", "t10.AAAAAAAA", "t1.", "t1.AAAA", "t"] {
            assert!(!is_named(&first, other), "{other}");
        }
    }

    #[test]
    fn a_pin_is_exact_and_bounded() {
        let parse = |pin: Value| {
            let action = json!({"type": "tabs", "pin": pin});
            Pin::parse(&action).map(|pin| pin.is_some())
        };
        assert_eq!(Pin::parse(&json!({"type": "tabs"})), Ok(None));
        for pin in [
            json!({"own": [], "others": []}),
            json!({"own": ["t1.AAAAAAAA"], "others": ["t2"], "to": "t3"}),
            json!({"own": vec!["t1"; MAX_OWN], "others": vec!["t2"; MAX_OTHERS]}),
        ] {
            assert_eq!(parse(pin.clone()), Ok(true), "{pin}");
        }
        for pin in [
            Value::Null,
            json!([]),
            json!({}),
            json!({"own": []}),
            json!({"own": ["--all x"], "others": []}),
            json!({"own": [1], "others": []}),
            json!({"own": [], "others": [], "to": ""}),
            json!({"own": [], "others": [], "profile": "x"}),
            json!({"own": vec!["t1"; MAX_OWN + 1], "others": []}),
            json!({"own": [], "others": vec!["t1"; MAX_OTHERS + 1]}),
        ] {
            assert_eq!(parse(pin.clone()), Err(BAD_PIN), "{pin}");
        }
    }

    /// A stand-in for agent-browser with tabs of its own: `tabs` has a line
    /// with ID, target and URL for each and `active` the ID of the active one.
    /// `keys` gets the tab and every command that acts on a page, `dialog` has
    /// the ID of a tab with an open one.
    #[cfg(unix)]
    mod chats {
        use futures_util::{SinkExt, StreamExt};
        use tokio::net::TcpListener;
        use tokio_tungstenite::accept_async;
        use tokio_tungstenite::tungstenite::Message;

        use super::super::super::forms::Review;
        use super::super::super::tests::commands::Fake;
        use super::super::super::{LIMIT, NO_ELEMENT, turn};
        use super::*;

        const BODY: &str = r#"cd "$HOME"; a=$(cat active)
        list() { s=; printf '{"tabs":['; while read -r i t u; do
            [ "$i" = "$a" ] && on=true || on=false
            printf '%s{"tabId":"%s","targetId":"%s","title":"%s","url":"%s","active":%s}' \
                "$s" "$i" "$t" "$i" "$u" "$on"; s=,; done < tabs; printf ']}'; }
        say() { printf '%s{"success":true,"result":%s}' "$sep" "$1"; sep=,; }
        fail() { printf '%s{"success":false,"error":"%s"}' "$sep" "$1"; }
        printf '['; sep=
        sed 's/^\[\[/[/; s/\]\]$/]/; s/\],\[/]\n[/g' "input$n" > commands
        while read -r c || [ -n "$c" ]; do
            v=${c%\"]}; v=${v##*\"}
            case $c in
            '["tab","list"]') say "$(list)";;
            '["get","cdp-url"]') say "{\"cdpUrl\":\"$(cat chrome)\"}";;
            '["dialog","status"]')
                [ "$(cat dialog 2>/dev/null)" = "$a" ] && d=true || d=false
                say "{\"hasDialog\":$d,\"message\":\"Sure?\"}";;
            '["dialog","dismiss"]') echo "$a dismiss" >> keys; rm dialog; say '{}';;
            '["tab","new"]') a=t$(($(cat next) + 1)); echo "${a#t}" > next
                echo "$a new$a about:blank" >> tabs; rm -f refs; say '{}';;
            '["tab","close"]') grep -v "^$a " tabs > left; mv left tabs
                a=$(tail -n 1 tabs | cut -d ' ' -f 1); say '{}';;
            '["tab",'*) if grep -q "^$v " tabs; then a=$v; rm -f refs
                    u=$(grep "^$v " tabs | cut -d ' ' -f 3); say "{\"url\":\"$u\"}"
                else fail 'no such tab'; break; fi;;
            '["open",'*) sed "s|^\($a [^ ]*\) .*|\1 $v|" tabs > left; mv left tabs; say '{}';;
            '["snapshot",'*) echo "$a" > refs; say '{"origin":"x","snapshot":"- a","refs":{}}';;
            '["click",'*) if [ "$(cat refs 2>/dev/null)" = "$a" ]
                then echo "$a click" >> keys; say '{}'; else fail 'Unknown ref: e1'; break; fi;;
            '["press",'*) echo "$a $v" >> keys; say '{}';;
            *) say '{}';;
            esac
        done < commands
        printf ']'; echo "$a" > active; exit"#;

        struct Chats {
            fake: Fake,
            bot: i64,
        }

        impl Chats {
            fn new(bot: i64, tabs: &str, active: &str) -> Self {
                let chats = Self {
                    fake: Fake::new(BODY, &[]),
                    bot,
                };
                chats.write("tabs", tabs);
                chats.write("active", active);
                chats.write("next", "20");
                chats.write("chrome", "ws://127.0.0.1:1/devtools/browser/none");
                chats
            }

            fn write(&self, name: &str, text: &str) {
                std::fs::write(self.fake.dir.path().join(name), text).expect("write");
            }

            fn read(&self, name: &str) -> String {
                let path = self.fake.dir.path().join(name);
                std::fs::read_to_string(path).unwrap_or_default()
            }

            /// Runs `action` for a chat with the tabs `own` beside `others`:
            /// its tabs after that, and the answer without that line.
            async fn act(
                &self,
                mut action: Value,
                own: &[&str],
                others: &[&str],
            ) -> Result<(Vec<String>, String), &'static str> {
                action["pin"]["own"] = json!(own);
                action["pin"]["others"] = json!(others);
                let pin = Pin::parse(&action)?;
                let action = Action::parse(&action, false)?;
                let ran = self
                    .fake
                    .browser
                    .run(self.bot, &action, pin.as_ref(), LIMIT);
                let (text, _) = ran.await?;
                let (line, text) = text.split_once('\n').expect("a line for the engine");
                let line = line.strip_prefix(HEADER).expect("the header");
                let line: Value = serde_json::from_str(line).expect("JSON");
                let own = serde_json::from_value(line["own"].clone()).expect("names");
                Ok((own, text.to_owned()))
            }
        }

        fn press(key: &str) -> Value {
            json!({"type": "press", "key": key})
        }

        fn resume(url: &str) -> Value {
            json!({"type": "resume", "url": url})
        }

        const ONE: &str = "https://one.example/";
        const TABS: &str = "t1 aaa https://one.example/\nt2 bbb https://two.example/\n";

        #[tokio::test]
        async fn chats_that_act_at_once_each_stay_in_their_own_tab() {
            let chats = Chats::new(170, "t1 aaa about:blank\n", "t1");
            // The blank tab is free; the second chat gets one of its own even
            // for the page that the first one has open.
            let (own, _) = chats.act(resume(ONE), &[], &[]).await.expect("opened");
            assert_eq!(own, ["t1.aaa"]);
            let (own, text) = chats
                .act(resume(ONE), &[], &["t1.aaa"])
                .await
                .expect("opened");
            assert_eq!(own, ["t21.newt21"]);
            assert!(text.contains(r#""tab":"t21""#), "{text}");
            assert!(
                chats
                    .read("tabs")
                    .starts_with("t1 aaa https://one.example/\n")
            );

            let (first, second) = (["t1.aaa"], ["t21.newt21"]);
            let click = json!({"type": "click", "ref": "@e1"});
            for _ in 0..3 {
                let (a, b, c) = tokio::join!(
                    chats.act(press("a"), &first, &second),
                    chats.act(press("b"), &second, &first),
                    chats.act(click.clone(), &first, &second),
                );
                let (a, b, c) = (a.expect("a"), b.expect("b"), c.expect("click"));
                assert_eq!(
                    (a.0, b.0, c.0),
                    (
                        first.map(Into::into).into(),
                        second.map(Into::into).into(),
                        first.map(Into::into).into()
                    )
                );
                assert!(a.1.contains(r#""tab":"t1""#) && b.1.contains(r#""tab":"t21""#));
            }
            let keys = chats.read("keys");
            let mut keys: Vec<&str> = keys.lines().collect();
            assert_eq!(keys.len(), 9);
            keys.sort_unstable();
            keys.dedup();
            assert_eq!(keys, ["t1 a", "t1 click", "t21 b"]);

            // An engine from before is answered as ever, in the active tab.
            let old = Action::Press("z".into());
            let ran = chats.fake.browser.run(170, &old, None, LIMIT).await;
            assert!(ran.expect("pressed").0.starts_with('{'));
        }

        #[tokio::test]
        async fn a_first_page_replaces_none_that_is_open() {
            let chats = Chats::new(171, TABS, "t1");
            let new = "https://three.example/";
            let (own, text) = chats.act(resume(new), &[], &[]).await.expect("opened");
            assert_eq!(own, ["t21.newt21"]);
            assert!(text.contains(r#""resumed":false"#), "{text}");
            assert!(chats.read("tabs").starts_with(TABS));
            // One that nobody has may be taken on, and shows it already.
            let (own, text) = chats
                .act(resume("https://two.example"), &[], &["t1"])
                .await
                .expect("found");
            assert_eq!(own, ["t2.bbb"]);
            assert!(text.contains(r#""resumed":true"#), "{text}");
            // Afterwards the chat stays in that tab for another page.
            let (own, _) = chats
                .act(resume(new), &["t2.bbb"], &["t1", "t21.newt21"])
                .await
                .expect("opened");
            assert_eq!(own, ["t2.bbb"]);
        }

        #[tokio::test]
        async fn a_chat_is_told_when_a_tab_is_gone_or_not_its_own() {
            let chats = Chats::new(172, TABS, "t2");
            let snapshot = json!({"type": "snapshot"});
            for (own, others, action, refused) in [
                // Closed since, or that of a Chrome that ran before.
                (&["t9"][..], &["t2.bbb"][..], press("a"), GONE),
                (&["t2.zzz"], &[], press("a"), GONE),
                (&[], &[], press("a"), NO_TAB_YET),
                (&[], &["t2.bbb"], press("a"), NO_TAB_YET),
                (&[], &["t2.bbb"], snapshot.clone(), NOT_YOURS),
                (&["t9"], &["t2.bbb"], snapshot.clone(), NOT_YOURS),
            ] {
                let answer = chats.act(action.clone(), own, others).await;
                assert_eq!(answer, Err(refused), "{action} {own:?} {others:?}");
            }
            assert_eq!(chats.read("keys"), "");
            // A look takes on a tab that nobody has.
            let (own, _) = chats.act(snapshot, &["t9"], &[]).await.expect("a look");
            assert_eq!(own, ["t2.bbb"]);
        }

        #[tokio::test]
        async fn a_tab_goes_by_its_name_whatever_its_index() {
            let chats = Chats::new(173, TABS, "t2");
            let tab = |to: &str| json!({"type": "tab", "index": 0, "pin": {"to": to}});
            let (own, text) = chats
                .act(tab("t2.bbb"), &["t1.aaa"], &[])
                .await
                .expect("switched");
            assert_eq!(own, ["t1.aaa", "t2.bbb"]);
            assert!(text.contains(r#""tab":"t2","#) || text.contains(r#""tab":"t2""#));
            assert_eq!(
                chats.act(tab("t2.bbb"), &["t1.aaa"], &["t2.bbb"]).await,
                Err(TAKEN)
            );
            assert_eq!(chats.act(tab("t7"), &["t1.aaa"], &[]).await, Err(CLOSED));
            let (_, list) = chats
                .act(json!({"type": "tabs"}), &["t1.aaa"], &["t2.bbb"])
                .await
                .expect("listed");
            assert_eq!(
                list,
                "0 (active): t1 | https://one.example/\n1 (another chat): t2 | https://two.example/\n"
            );
        }

        #[tokio::test]
        async fn a_closed_tab_leads_back_to_the_chats_own_and_never_to_anothers() {
            let tabs = format!("{TABS}t3 ccc https://three.example/\n");
            let chats = Chats::new(174, &tabs, "t2");
            let close = json!({"type": "close_tab"});
            // Chrome shows the last tab after that.
            let (own, text) = chats
                .act(close.clone(), &["t1.aaa", "t2.bbb"], &["t3.ccc"])
                .await
                .expect("closed");
            assert_eq!(own, ["t1.aaa"]);
            assert!(text.contains("https://one.example/"), "{text}");
            let (own, text) = chats
                .act(close, &["t1.aaa"], &["t3.ccc"])
                .await
                .expect("closed");
            assert_eq!((own.len(), text.as_str()), (0, r#"{"ok":true}"#));
        }

        #[tokio::test]
        async fn a_dialog_is_dismissed_before_another_chat_goes_on() {
            let chats = Chats::new(175, TABS, "t1");
            chats.write("dialog", "t1");
            let there = chats.act(press("b"), &["t2.bbb"], &["t1.aaa"]).await;
            assert!(there.is_ok());
            // The Enter that was to accept it reaches nothing.
            let (own, others) = (&["t1.aaa"][..], &["t2.bbb"][..]);
            let enter = chats.act(press("Enter"), own, others).await;
            assert_eq!(enter, Err(DISMISSED));
            assert!(chats.act(press("Enter"), own, others).await.is_ok());
            assert_eq!(chats.read("keys"), "t1 dismiss\nt2 b\nt1 Enter\n");
        }

        #[tokio::test]
        async fn a_reference_of_another_tab_is_unknown() {
            let chats = Chats::new(176, TABS, "t1");
            let click = json!({"type": "click", "ref": "@e1"});
            assert!(chats.act(click.clone(), &["t2.bbb"], &["t1"]).await.is_ok());
            // The tab in use already gets no other snapshot than the chat's.
            chats.write("refs", "t1");
            let stale = chats.act(click, &["t2.bbb"], &["t1"]).await;
            assert_eq!(stale, Err(NO_ELEMENT));
            assert_eq!(chats.read("keys"), "t2 click\n");
        }

        #[tokio::test]
        async fn a_tab_that_a_page_opened_belongs_to_the_chat_of_that_page() {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("listen");
            let address = listener.local_addr().expect("address");
            let served = tokio::spawn(async move {
                loop {
                    let (stream, _) = listener.accept().await.expect("connection");
                    let mut socket = accept_async(stream).await.expect("handshake");
                    while let Some(Ok(request)) = socket.next().await {
                        let Ok(request) = serde_json::from_slice::<Value>(&request.into_data())
                        else {
                            break;
                        };
                        let result = json!({"sessionId": "s", "targetInfos": [
                            {"targetId": "aaa"}, {"targetId": "bbb"},
                            {"targetId": "ccc", "openerId": "aaa"},
                            {"targetId": "ddd", "openerId": "ccc"},
                        ]});
                        let answer = json!({"id": request["id"], "result": result});
                        let answer = Message::Text(answer.to_string().into());
                        let _gone = socket.send(answer).await;
                    }
                }
            });
            // Both came after the first chat's last action, and the second one
            // from a page that the first one had opened.
            let tabs = format!("{TABS}t3 ccc https://c.example/\nt4 ddd https://d.example/\n");
            let chats = Chats::new(177, &tabs, "t4");
            chats.write("chrome", &format!("ws://{address}/devtools/browser/test"));
            let snapshot = json!({"type": "snapshot"});
            let seen = chats.act(snapshot.clone(), &[], &["t1.aaa"]).await;
            assert_eq!(seen, Err(NOT_YOURS));
            let (own, _) = chats
                .act(press("b"), &["t2.bbb"], &["t1.aaa"])
                .await
                .expect("pressed");
            assert_eq!(own, ["t2.bbb"]);
            let (own, _) = chats
                .act(press("a"), &["t1.aaa"], &["t2.bbb"])
                .await
                .expect("pressed");
            assert_eq!(own, ["t1.aaa", "t3.ccc", "t4.ddd"]);
            assert_eq!(chats.read("keys"), "t2 b\nt4 a\n");
            served.abort();
        }

        #[tokio::test]
        async fn a_reviewed_form_is_sent_in_its_own_tab_and_once() {
            const FORM: &str = "abcdef0123456789abcdef0123456789";
            let tabs = format!("{TABS}t3 {FORM} https://example.com/\n");
            let chats = Chats::new(178, &tabs, "t1");
            let turn = turn(178);
            let mut state = turn.state.lock().await;
            state.reviews.insert(FORM.into(), Review::fixture());
            assert!(state.claim(&"c".repeat(32)).is_err());
            let (target, _) = state.claim(&"b".repeat(32)).expect("its review");
            assert_eq!(target, FORM);
            assert!(state.claim(&"b".repeat(32)).is_err());
            let browser = &chats.fake.browser;
            let faced = browser.face(178, &target, &mut state, &turn).await;
            assert_eq!(faced, Ok(()));
            assert_eq!(chats.read("active").trim(), "t3");
            let gone = browser.face(178, "gone", &mut state, &turn).await;
            assert_eq!(gone, Err(FAILED));

            // Only what happens in its tab makes a review void.
            state.reviews.insert(FORM.into(), Review::fixture());
            drop(state);
            let others = ["t3.abcdef01"];
            let there = chats.act(press("a"), &["t1.aaa"], &others).await;
            assert!(there.is_ok());
            assert_eq!(turn.state.lock().await.reviews.len(), 1);
            let there = chats.act(press("a"), &others, &["t1.aaa"]).await;
            assert!(there.is_ok());
            assert!(turn.state.lock().await.reviews.is_empty());
        }
    }
}
