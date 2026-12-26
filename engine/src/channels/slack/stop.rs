//! Slack's stop button on an answer that is being written.
//!
//! A turn that shows its progress in a thread [`listen`]s for as long as it
//! may be stopped; dropping the [`Listener`] ends that, also when the turn
//! fails or is aborted. The button reaches it through [`received`] only from
//! the person being answered, in the same thread and through the same
//! revision of the connection. Nothing else running in croffle hears of it.
//!
//! Slack may deliver an event late or again. A stop therefore counts once,
//! for what is running when it first arrives, and only if it was pressed
//! after the message being answered was sent. Both times are Slack's own.

use std::collections::VecDeque;
use std::future::pending;
use std::sync::{Arc, MutexGuard, PoisonError};

use tokio::sync::watch;

use super::timestamp;
use crate::channels::policy::{self, Incoming};
use crate::channels::registry::Connection;
use crate::channels::{Channels, Managed};

/// Most stops remembered to recognize them when delivered again.
const MAX_SEEN: usize = 256;

#[derive(Default)]
pub(in crate::channels) struct Turns {
    /// The ID of the next listener.
    next: u64,
    active: Vec<Active>,
    /// The latest stop of each place, the one received last at the back.
    seen: VecDeque<(Place, Stamp)>,
}

struct Active {
    id: u64,
    place: Place,
    /// Only a later stop counts.
    since: Stamp,
    stop: watch::Sender<bool>,
}

/// Whose answer it is, and where.
#[derive(PartialEq, Eq)]
struct Place {
    connection: String,
    revision: i64,
    room: String,
    thread: String,
    user: String,
}

impl Place {
    fn new(c: &Connection, room: &str, thread: &str, user: &str) -> Self {
        Self {
            connection: c.id.clone(),
            revision: c.revision,
            room: room.to_owned(),
            thread: thread.to_owned(),
            user: user.to_owned(),
        }
    }
}

/// Seconds and microseconds of a Slack timestamp.
type Stamp = (u64, u32);

fn stamp(value: &str) -> Option<Stamp> {
    let (secs, micros) = value.split_once('.')?;
    if !timestamp(value) || micros.len() != 6 {
        return None;
    }
    Some((secs.parse().ok()?, micros.parse().ok()?))
}

fn turns(managed: &Managed) -> MutexGuard<'_, Turns> {
    managed.stops.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hears of a stop until dropped.
pub(crate) struct Listener {
    managed: Arc<Managed>,
    id: u64,
    stopped: watch::Receiver<bool>,
}

impl Listener {
    /// Whether the turn was stopped by now.
    pub(crate) fn fired(&self) -> bool {
        *self.stopped.borrow()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        turns(&self.managed)
            .active
            .retain(|turn| turn.id != self.id);
    }
}

/// Lets the sender of `m` stop its answer in `thread`. `None` where Slack
/// shows no button: outside threads, for apps and webhooks, and with typing
/// turned off. Call it before showing any progress, so that no stop is
/// missed.
pub(crate) fn listen(
    channels: &Channels,
    c: &Connection,
    m: &Incoming,
    thread: Option<&str>,
) -> Option<Listener> {
    let thread = thread?;
    if c.config.provider != "slack" || m.automated() || !policy::rules(c, m).typing {
        return None;
    }
    let sent = stamp(&m.id)?;
    let place = Place::new(c, &m.room, thread, &m.sender);
    let (stop, stopped) = watch::channel(false);
    let mut turns = turns(&channels.managed);
    let seen = turns.seen.iter().find(|(at, _)| *at == place);
    let since = seen.map_or(sent, |(_, last)| sent.max(*last));
    let id = turns.next;
    turns.next += 1;
    turns.active.push(Active {
        id,
        place,
        since,
        stop,
    });
    Some(Listener {
        managed: Arc::clone(&channels.managed),
        id,
        stopped,
    })
}

/// Takes the stop that `user` pressed in `thread` of `room` at `event_ts`,
/// as Slack reported it to `c`. Does nothing if it is not for a turn that
/// listens.
pub(crate) fn received(
    channels: &Channels,
    c: &Connection,
    room: &str,
    thread: &str,
    user: &str,
    event_ts: &str,
) {
    let Some(mut pressed) = stamp(event_ts) else {
        return;
    };
    let place = Place::new(c, room, thread, user);
    let mut turns = turns(&channels.managed);
    for turn in &turns.active {
        if turn.place == place && turn.since < pressed {
            turn.stop.send_replace(true);
        }
    }
    if let Some(at) = turns.seen.iter().position(|(at, _)| *at == place) {
        if let Some((_, last)) = turns.seen.remove(at) {
            pressed = pressed.max(last);
        }
    } else if turns.seen.len() == MAX_SEEN {
        turns.seen.pop_front();
    }
    turns.seen.push_back((place, pressed));
}

/// Waits until the turn is stopped: forever without a listener, and not at
/// all once it was. Dropping the wait loses nothing.
pub(crate) async fn cancelled(listener: &mut Option<Listener>) {
    if let Some(listener) = listener
        && listener.stopped.wait_for(|stopped| *stopped).await.is_ok()
    {
        return;
    }
    pending().await
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::FutureExt as _;
    use serde_json::{Value, json};
    use tokio::time::timeout;

    use super::*;

    const ROOM: &str = "C0000000001";
    const USER: &str = "U0000000001";
    const THREAD: &str = "1700000000.000100";
    const ASKED: &str = "1700000100.000200";
    const PRESSED: &str = "1700000150.000000";

    /// A Slack connection with `id` as each digit of its ID.
    fn connection(id: char, rules: &Value) -> Connection {
        Connection {
            id: id.to_string().repeat(32),
            revision: 1,
            sponsor: 1,
            identity: "U0000000009".to_owned(),
            generation: String::new(),
            config: serde_json::from_value(json!({
                "name": "test", "provider": "slack", "owner": 1, "enabled": true,
                "all_rooms": true, "all_users": true, "rules": rules,
            }))
            .expect("config"),
        }
    }

    fn asked(id: &str) -> Incoming {
        Incoming {
            id: id.to_owned(),
            room: ROOM.to_owned(),
            thread: Some(THREAD.to_owned()),
            sender: USER.to_owned(),
            ..Incoming::default()
        }
    }

    fn turn(channels: &Channels, c: &Connection, id: &str) -> Option<Listener> {
        let listener = listen(channels, c, &asked(id), Some(THREAD));
        assert!(listener.is_some(), "listens");
        listener
    }

    fn press(channels: &Channels, c: &Connection, event_ts: &str) {
        received(channels, c, ROOM, THREAD, USER, event_ts);
    }

    fn stopped(listener: &mut Option<Listener>) -> bool {
        cancelled(listener).now_or_never().is_some()
    }

    fn listening(channels: &Channels, c: &Connection) -> usize {
        let turns = turns(&channels.managed);
        let own = turns.active.iter().filter(|t| t.place.connection == c.id);
        own.count()
    }

    #[test]
    fn only_the_asker_stops_the_answer_and_only_there() {
        let channels = Channels::default();
        let c = connection('1', &json!({}));
        let mut listener = turn(&channels, &c, ASKED);

        press(&Channels::default(), &c, PRESSED);
        received(&channels, &c, ROOM, THREAD, "U0000000002", PRESSED);
        received(&channels, &c, ROOM, "1700000000.000101", USER, PRESSED);
        received(&channels, &c, "C0000000002", THREAD, USER, PRESSED);
        press(&channels, &connection('2', &json!({})), PRESSED);
        let mut changed = connection('1', &json!({}));
        changed.revision = 2;
        press(&channels, &changed, PRESSED);
        assert!(!stopped(&mut listener));
        assert!(!listener.as_ref().is_some_and(Listener::fired));

        press(&channels, &c, PRESSED);
        assert!(listener.as_ref().is_some_and(Listener::fired));
        assert!(stopped(&mut listener));
        assert!(stopped(&mut listener), "stays stopped");
    }

    #[test]
    fn a_stop_from_before_the_question_or_without_a_time_is_ignored() {
        let channels = Channels::default();
        let c = connection('3', &json!({}));
        let mut listener = turn(&channels, &c, ASKED);
        for event_ts in [
            "1700000100.000199",
            ASKED,
            // Later only as text.
            "999999999.999999",
            "",
            "now",
            "1700000150",
            "1700000150.",
            "1700000150.1",
            "+1700000150.000000",
            "99999999999999999999.000000",
        ] {
            press(&channels, &c, event_ts);
            assert!(!stopped(&mut listener), "{event_ts:?}");
        }
        press(&channels, &c, "1700000100.000201");
        assert!(stopped(&mut listener));
    }

    #[test]
    fn a_stop_delivered_again_spares_the_next_answer() {
        let channels = Channels::default();
        let c = connection('4', &json!({}));
        let mut first = turn(&channels, &c, ASKED);
        press(&channels, &c, PRESSED);
        assert!(stopped(&mut first));
        drop(first);

        // Asked while the first answer was still being written.
        let mut next = turn(&channels, &c, "1700000120.000000");
        press(&channels, &c, PRESSED);
        press(&channels, &c, "1700000130.000000");
        assert!(!stopped(&mut next));
        drop(next);

        // An older stop did not replace the latest one.
        let mut last = turn(&channels, &c, "1700000120.000000");
        press(&channels, &c, PRESSED);
        assert!(!stopped(&mut last));
        press(&channels, &c, "1700000150.000001");
        assert!(stopped(&mut last));
    }

    #[tokio::test]
    async fn a_turn_that_ends_or_is_aborted_no_longer_listens() {
        let channels = Channels::default();
        let c = connection('5', &json!({}));
        let ended = turn(&channels, &c, ASKED);
        let mut other = turn(&channels, &c, ASKED);
        drop(ended);
        assert_eq!(listening(&channels, &c), 1);

        let mut held = turn(&channels, &c, ASKED);
        let task = tokio::spawn(async move { cancelled(&mut held).await });
        tokio::task::yield_now().await;
        assert_eq!(listening(&channels, &c), 2);
        task.abort();
        assert!(task.await.expect_err("aborted").is_cancelled());
        assert_eq!(listening(&channels, &c), 1);

        press(&channels, &c, PRESSED);
        assert!(stopped(&mut other), "the other turn still listens");
        drop(other);
        assert_eq!(listening(&channels, &c), 0);
    }

    #[tokio::test]
    async fn a_stop_wakes_the_waiting_turn() {
        let channels = Channels::default();
        let c = connection('6', &json!({}));
        let mut listener = turn(&channels, &c, ASKED);
        // Given up like the losing branch of a `select!`.
        assert!(!stopped(&mut listener));
        let task = tokio::spawn(async move { cancelled(&mut listener).await });
        tokio::task::yield_now().await;
        assert!(!task.is_finished());

        press(&channels, &c, PRESSED);
        timeout(Duration::from_secs(5), task)
            .await
            .expect("woken")
            .expect("turn");
        assert_eq!(listening(&channels, &c), 0);
    }

    #[test]
    fn only_people_in_slack_threads_that_show_typing_can_stop() {
        let channels = Channels::default();
        let c = connection('7', &json!({}));
        let m = asked(ASKED);
        assert!(listen(&channels, &c, &m, None).is_none());

        let mut app = asked(ASKED);
        app.bot = true;
        assert!(listen(&channels, &c, &app, Some(THREAD)).is_none());
        let mut webhook = asked(ASKED);
        webhook.webhook = true;
        assert!(listen(&channels, &c, &webhook, Some(THREAD)).is_none());

        let quiet = json!({ "typing": false });
        let silent = connection('7', &quiet);
        assert!(listen(&channels, &silent, &m, Some(THREAD)).is_none());

        // The rules of a room replace those of the connection, except in
        // direct messages.
        let mut room = connection('7', &json!({}));
        let rules = serde_json::from_value(quiet).expect("rules");
        room.config.overrides.insert(ROOM.to_owned(), rules);
        assert!(listen(&channels, &room, &m, Some(THREAD)).is_none());
        let mut direct = asked(ASKED);
        direct.dm = true;
        assert!(listen(&channels, &room, &direct, Some(THREAD)).is_some());

        let mut discord = connection('7', &json!({}));
        discord.config.provider = "discord".to_owned();
        assert!(listen(&channels, &discord, &m, Some(THREAD)).is_none());

        assert_eq!(listening(&channels, &c), 0);
        assert!(!stopped(&mut None), "waits without a listener");
    }
}
