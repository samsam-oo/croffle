//! Stand-ins for the chat platforms in unit tests.

use std::cell::RefCell;

use url::Url;

thread_local! {
    static PLATFORMS: RefCell<Option<[Url; 2]>> = const { RefCell::new(None) };
}

/// While it lives, Slack and Discord are the loopback APIs given here, for
/// whatever runs on this thread. A `TEST_API` ends at a spawned task, but
/// every task of a `#[tokio::test]` shares the test's thread.
pub struct Loopback(());

impl Loopback {
    pub fn set(slack: Url, discord: Url) -> Self {
        PLATFORMS.set(Some([slack, discord]));
        Self(())
    }

    pub fn slack() -> Option<Url> {
        PLATFORMS.with_borrow(|apis| apis.as_ref().map(|[slack, _]| slack.clone()))
    }

    pub fn discord() -> Option<Url> {
        PLATFORMS.with_borrow(|apis| apis.as_ref().map(|[_, discord]| discord.clone()))
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        PLATFORMS.set(None);
    }
}
