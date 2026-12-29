//! What the menu of the icon says and offers.

use super::icon::Badge;

/// What the user can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Open,
    /// Opens the page's view of the node, which has everything about it.
    Node,
    #[cfg(any(windows, test))]
    Start,
    #[cfg(any(windows, test))]
    Stop,
    #[cfg(windows)]
    LoginOn,
    #[cfg(windows)]
    LoginOff,
    Update,
    Quit,
}

impl Action {
    const ALL: &[Self] = &[
        Self::Open,
        Self::Node,
        #[cfg(any(windows, test))]
        Self::Start,
        #[cfg(any(windows, test))]
        Self::Stop,
        #[cfg(windows)]
        Self::LoginOn,
        #[cfg(windows)]
        Self::LoginOff,
        Self::Update,
        Self::Quit,
    ];

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Open => "croffle-open",
            Self::Node => "croffle-node",
            #[cfg(any(windows, test))]
            Self::Start => "croffle-node-start",
            #[cfg(any(windows, test))]
            Self::Stop => "croffle-node-stop",
            #[cfg(windows)]
            Self::LoginOn => "croffle-login-on",
            #[cfg(windows)]
            Self::LoginOff => "croffle-login-off",
            Self::Update => "croffle-update",
            Self::Quit => "croffle-quit",
        }
    }

    /// `None` for an item of another menu.
    pub(super) fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|action| action.id() == id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    Text(&'static str),
    Action(Action, &'static str),
    Separator,
}

/// The state in words, for the node's item and the icon's tooltip. Takes a
/// state of the node, or `unsupported`, like everything here.
pub(super) fn status(state: &str) -> &'static str {
    match state {
        "stopped" => "Node: Stopped",
        "connecting" => "Node: Connecting…",
        "ready" => "Node: Running",
        "busy" => "Node: Running, in use",
        "waiting" => "Node: Waiting for approval",
        "denied" => "Node: No shared access",
        "error" => "Node: Needs attention",
        "removed" => "Node: Removed",
        "orphan" => "Node: Setup not finished",
        "unsupported" => "Node: Needs macOS 14 or later",
        _ => "Node: Off",
    }
}

/// Whether the node is starting or running.
pub(super) fn running(state: &str) -> bool {
    matches!(
        state,
        "connecting" | "ready" | "busy" | "waiting" | "denied"
    )
}

pub(super) fn badge(state: &str) -> Badge {
    match state {
        "ready" | "busy" => Badge::Running,
        "waiting" | "denied" | "error" | "removed" | "orphan" => Badge::Problem,
        _ => Badge::None,
    }
}

pub(super) fn update(step: Option<crate::desktop_update::Step>) -> Option<Item> {
    use crate::desktop_update::Step;

    match step? {
        Step::Idle => Some(Item::Action(Action::Update, "Check for Updates…")),
        Step::Checking => Some(Item::Text("Checking for Updates…")),
        Step::Downloading => Some(Item::Text("Downloading Update…")),
        Step::Installing => Some(Item::Text("Installing Update…")),
        Step::Leaving => None,
    }
}

#[derive(Default)]
pub(super) struct Shortcuts {
    pub node: Option<Item>,
    pub login: Option<Item>,
}

#[cfg(any(windows, test))]
pub(super) fn control(state: &str, starting: bool) -> Item {
    if starting || running(state) {
        return Item::Action(Action::Stop, "Stop node");
    }
    let text = match state {
        "stopped" | "error" => "Start node…",
        "orphan" => "Review node…",
        _ => "Set up node…",
    };
    Item::Action(Action::Start, text)
}

pub(super) fn items(
    state: &str,
    update: Option<Item>,
    shortcuts: Shortcuts,
) -> impl Iterator<Item = Item> {
    let node = status(state);
    let node = if state == "unsupported" {
        // There is nothing to open.
        Item::Text(node)
    } else {
        Item::Action(Action::Node, node)
    };
    let quit = if running(state) {
        "Quit Croffle and stop node"
    } else {
        "Quit Croffle"
    };
    [
        Item::Action(Action::Open, "Open Croffle"),
        Item::Separator,
        node,
    ]
    .into_iter()
    .chain(shortcuts.node)
    .chain([Item::Separator])
    .chain(shortcuts.login)
    .chain(update)
    .chain([Item::Action(Action::Quit, quit)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_opens_the_node_and_quitting_says_what_it_stops() {
        for (state, quit) in [
            ("off", "Quit Croffle"),
            ("stopped", "Quit Croffle"),
            ("connecting", "Quit Croffle and stop node"),
            ("ready", "Quit Croffle and stop node"),
            ("busy", "Quit Croffle and stop node"),
            ("waiting", "Quit Croffle and stop node"),
            ("denied", "Quit Croffle and stop node"),
            ("error", "Quit Croffle"),
            ("removed", "Quit Croffle"),
            ("orphan", "Quit Croffle"),
        ] {
            let items: Vec<_> = items(state, None, Shortcuts::default()).collect();
            let node = Item::Action(Action::Node, status(state));
            assert!(items.contains(&node), "{state}");
            assert!(items.contains(&Item::Action(Action::Quit, quit)), "{state}");
        }
    }

    #[test]
    fn a_system_without_the_node_only_says_so() {
        let items: Vec<_> = items("unsupported", None, Shortcuts::default()).collect();
        assert!(items.contains(&Item::Text("Node: Needs macOS 14 or later")));
        assert!(
            !items
                .iter()
                .any(|item| matches!(item, Item::Action(Action::Node, _)))
        );
    }

    #[test]
    fn update_checks_are_optional_and_cannot_be_started_twice() {
        use crate::desktop_update::Step;

        for step in [
            None,
            Some(Step::Checking),
            Some(Step::Downloading),
            Some(Step::Installing),
        ] {
            assert!(
                !items("ready", update(step), Shortcuts::default())
                    .any(|item| matches!(item, Item::Action(Action::Update, _)))
            );
        }
        // The app can still update on a Mac too old for the node.
        assert!(
            items(
                "unsupported",
                update(Some(Step::Idle)),
                Shortcuts::default()
            )
            .any(|item| matches!(item, Item::Action(Action::Update, _)))
        );
    }

    #[test]
    fn stop_is_available_during_a_review_and_even_without_a_usable_grant() {
        for (state, starting) in [
            ("stopped", true),
            ("connecting", false),
            ("waiting", false),
            ("denied", false),
            ("busy", false),
            ("ready", false),
        ] {
            let shortcuts = Shortcuts {
                node: Some(control(state, starting)),
                login: None,
            };
            let items: Vec<_> = items(state, None, shortcuts).collect();
            assert!(items.contains(&Item::Action(Action::Node, status(state))));
            assert!(items.contains(&Item::Action(Action::Stop, "Stop node")));
            assert!(
                !items
                    .iter()
                    .any(|item| matches!(item, Item::Action(Action::Start, _)))
            );
        }
        assert_eq!(
            control("stopped", false),
            Item::Action(Action::Start, "Start node…")
        );
    }

    #[test]
    fn items_of_other_menus_do_nothing() {
        for &action in Action::ALL {
            assert_eq!(Action::from_id(action.id()), Some(action));
        }
        assert_eq!(Action::from_id("quit"), None);
    }
}
