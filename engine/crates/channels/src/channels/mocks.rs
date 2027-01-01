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

/// A settings source that changes between provider messages, not between
/// provider sessions. Used to exercise live routing on real adapter loops.
#[cfg(test)]
pub struct Routing {
    rooms: std::sync::Mutex<std::collections::VecDeque<Option<String>>>,
    accepted: std::sync::Mutex<Vec<Routed>>,
}

#[cfg(test)]
pub type Routed = (Option<String>, Option<String>, Option<String>);

#[cfg(test)]
impl Routing {
    pub fn new(rooms: impl IntoIterator<Item = Option<&'static str>>) -> Self {
        Self {
            rooms: std::sync::Mutex::new(
                rooms
                    .into_iter()
                    .map(|room| room.map(str::to_owned))
                    .collect(),
            ),
            accepted: std::sync::Mutex::default(),
        }
    }

    pub fn accepted(&self) -> Vec<Routed> {
        self.accepted.lock().expect("accepted").clone()
    }
}

#[cfg(test)]
#[async_trait::async_trait]
impl super::Sink for Routing {
    async fn cursor(&self) -> Result<Option<String>, crate::Fault> {
        Ok(None)
    }

    async fn room(&self, _configured: &str) -> Result<Option<String>, crate::Fault> {
        self.rooms
            .lock()
            .expect("rooms")
            .pop_front()
            .ok_or(crate::Fault::Conflict)
    }

    async fn accept_in(
        &self,
        room: Option<&str>,
        message: Option<super::Incoming>,
        next: Option<&str>,
    ) -> Result<(), crate::Fault> {
        self.accepted.lock().expect("accepted").push((
            room.map(str::to_owned),
            message.map(|message| message.id),
            next.map(str::to_owned),
        ));
        Ok(())
    }

    async fn accept(
        &self,
        message: Option<super::Incoming>,
        next: Option<&str>,
    ) -> Result<(), crate::Fault> {
        self.accept_in(None, message, next).await
    }
}
impl Drop for Loopback {
    fn drop(&mut self) {
        PLATFORMS.set(None);
    }
}
