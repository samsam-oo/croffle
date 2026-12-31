//! A fake reader under a paused clock: no process, no database.

use super::*;

const ELSEWHERE: &str = "https://elsewhere.example.com";

/// What the reader was asked, and how it behaves.
struct Reader {
    asked: Mutex<Vec<Browse>>,
    logins: usize,
    version: Mutex<u32>,
    list: Duration,
    each: Duration,
    /// The login it can't read, if any.
    broken: Option<usize>,
    fault: Mutex<Option<Fault>>,
}

impl Reader {
    fn new(logins: usize) -> Self {
        Self {
            asked: Mutex::default(),
            logins,
            version: Mutex::new(1),
            list: Duration::from_secs(1),
            each: Duration::from_millis(50),
            broken: None,
            fault: Mutex::default(),
        }
    }

    fn id(&self, index: usize) -> String {
        let version = self.version.lock().expect("version");
        format!("{}/{index:026}/{version}", "a".repeat(26))
    }

    fn choice(&self, index: usize, username: Option<String>) -> Choice {
        Choice {
            id: self.id(index),
            label: "Example".into(),
            reference: None,
            kind: None,
            username,
            version: None,
            editable: None,
            website_editable: None,
            sites: Vec::new(),
        }
    }

    async fn answer(&self, browse: Browse) -> Result<Listing, Fault> {
        self.asked.lock().expect("asked").push(browse.clone());
        let entries = match &browse {
            Browse::AllLogins => {
                time::sleep(self.list).await;
                (0..self.logins)
                    .map(|index| Choice {
                        sites: vec![format!("https://site{index}.example.com")],
                        ..self.choice(index, None)
                    })
                    .collect()
            }
            Browse::Usernames { logins } => {
                time::sleep(self.each * logins.len() as u32).await;
                let wanted: Vec<_> = (0..self.logins)
                    .filter(|index| logins.contains(&self.id(*index)))
                    .collect();
                if self.broken.is_some_and(|broken| wanted.contains(&broken)) {
                    return Err(Fault::Unavailable);
                }
                wanted
                    .into_iter()
                    .map(|index| self.choice(index, Some(user(index))))
                    .collect()
            }
            Browse::OtherLogins { query, .. } => {
                time::sleep(self.list).await;
                let query = query.as_deref().expect("narrowed");
                (0..self.logins)
                    .filter(|index| user(*index).contains(query))
                    .map(|index| self.choice(index, Some(user(index))))
                    .collect()
            }
            _ => panic!("not asked for a form"),
        };
        match *self.fault.lock().expect("fault") {
            Some(fault) => Err(fault),
            None => Ok(Listing {
                entries,
                partial: false,
            }),
        }
    }

    fn ask(self: &Arc<Self>) -> Ask {
        let reader = self.clone();
        Arc::new(move |browse| {
            let reader = reader.clone();
            Box::pin(async move { reader.answer(browse).await })
        })
    }

    fn lists(&self) -> usize {
        let asked = self.asked.lock().expect("asked");
        asked
            .iter()
            .filter(|browse| matches!(browse, Browse::AllLogins))
            .count()
    }

    fn calls(&self) -> usize {
        self.asked.lock().expect("asked").len()
    }
}

fn user(index: usize) -> String {
    format!("user{index}@example.com")
}

fn first() -> Connection<'static> {
    Connection {
        epoch: 1,
        revision: "a",
        usernames: true,
    }
}

async fn search(
    names: &Inventory,
    reader: &Arc<Reader>,
    connection: Connection<'_>,
    how: Names,
    origin: &str,
    query: &str,
) -> Answer {
    let Names::Kept(need) = how else {
        panic!("kept names only");
    };
    let want = Want {
        exact: origin != ELSEWHERE,
        origin: origin.into(),
        query: query.into(),
    };
    let matches = |choice: &Choice| {
        choice.label.to_lowercase().contains(query)
            || choice
                .username
                .as_ref()
                .is_some_and(|name| name.contains(query))
    };
    names
        .find(connection, want, need, matches, 256, reader.ask())
        .await
}

fn now() -> Names {
    Names::known(Instant::now())
}

fn usernames(answer: &Answer) -> Vec<&str> {
    let choices = answer.choices.iter();
    choices
        .filter_map(|choice| choice.username.as_deref())
        .collect()
}

/// Lets everything that runs in the background finish.
async fn settle() {
    time::sleep(LONGEST).await;
}

#[tokio::test(start_paused = true)]
async fn a_lookup_longer_than_a_form_waits_answers_the_next_one() {
    let names = Inventory::default();
    let reader = Arc::new(Reader {
        list: Duration::from_secs(40),
        ..Reader::new(3)
    });
    let began = Instant::now();
    let site = "https://site1.example.com";
    let answer = search(&names, &reader, first(), now(), site, "").await;
    assert_eq!(began.elapsed(), WAIT);
    assert!(answer.loading && answer.unavailable && answer.choices.is_empty());
    // The same search again is held until there is something new.
    let began = Instant::now();
    let how = Names::rest(began);
    let answer = search(&names, &reader, first(), how, site, "").await;
    assert_eq!(began.elapsed(), WAIT);
    assert!(answer.loading);
    settle().await;
    assert_eq!(reader.lists(), 1, "nobody started it again");
    let (calls, began) = (reader.calls(), Instant::now());
    let answer = search(&names, &reader, first(), Names::rest(began), site, "").await;
    assert_eq!(usernames(&answer), ["user1@example.com"]);
    assert!(!answer.loading);
    // Known names answer at once. This list is just past its fresh time.
    let answer = search(&names, &reader, first(), Names::at_once(), site, "").await;
    assert_eq!(usernames(&answer), ["user1@example.com"]);
    assert!(reader.calls() <= calls + 2);
}

#[tokio::test(start_paused = true)]
async fn waiting_forms_share_one_lookup_and_every_site_and_search_uses_it() {
    let names = Inventory::default();
    let reader = Arc::new(Reader::new(20));
    let (one, two) = tokio::join!(
        search(
            &names,
            &reader,
            first(),
            now(),
            "https://site3.example.com",
            ""
        ),
        search(&names, &reader, first(), now(), ELSEWHERE, "user7@"),
    );
    assert_eq!(usernames(&one), ["user3@example.com"]);
    assert_eq!(usernames(&two), ["user7@example.com"]);
    assert_eq!(reader.lists(), 1);
    time::sleep(Duration::from_secs(10)).await;
    let (calls, began) = (reader.calls(), Instant::now());
    for (site, query, user) in [
        ("https://site9.example.com", "", "user9@example.com"),
        (ELSEWHERE, "user12@", "user12@example.com"),
    ] {
        let answer = search(&names, &reader, first(), now(), site, query).await;
        assert_eq!(usernames(&answer), [user]);
        assert!(!answer.loading && !answer.unavailable && !answer.unnamed);
    }
    assert_eq!(reader.calls(), calls);
    assert_eq!(began.elapsed(), Duration::ZERO);
    // That nothing matches is never said from a list older than the search.
    let answer = search(&names, &reader, first(), now(), ELSEWHERE, "nobody").await;
    assert!(answer.choices.is_empty() && !answer.unavailable);
    assert_eq!(reader.lists(), 2);
}

#[tokio::test(start_paused = true)]
async fn old_names_answer_at_once_and_only_what_changed_is_asked_again() {
    let names = Inventory::default();
    let reader = Arc::new(Reader::new(40));
    let site = "https://site3.example.com";
    search(&names, &reader, first(), now(), site, "").await;
    settle().await;
    time::sleep(FRESH).await;
    let (calls, began) = (reader.calls(), Instant::now());
    let answer = search(&names, &reader, first(), now(), site, "").await;
    assert_eq!(usernames(&answer), ["user3@example.com"]);
    assert_eq!(began.elapsed(), Duration::ZERO);
    settle().await;
    assert_eq!(reader.calls(), calls + 1, "just the list");

    // An edit gives a login another version, here all of them.
    *reader.version.lock().expect("version") = 2;
    let answer = search(&names, &reader, first(), Names::again(), site, "").await;
    assert_eq!(answer.choices[0].id, reader.id(3));
    assert_eq!(usernames(&answer), ["user3@example.com"]);

    // Past a day nothing is shown before it is looked up again.
    time::sleep(OLDEST + Duration::from_secs(1)).await;
    let answer = search(&names, &reader, first(), Names::at_once(), site, "").await;
    assert!(answer.choices.is_empty() && answer.loading);
}

#[tokio::test(start_paused = true)]
async fn a_login_that_cannot_be_read_costs_no_other_its_name() {
    let names = Inventory::default();
    let reader = Arc::new(Reader {
        broken: Some(5),
        ..Reader::new(100)
    });
    search(
        &names,
        &reader,
        first(),
        now(),
        "https://site90.example.com",
        "",
    )
    .await;
    settle().await;
    let calls = reader.calls();
    let answer = search(&names, &reader, first(), Names::recent(), ELSEWHERE, "").await;
    assert_eq!(answer.choices.len(), 100);
    assert_eq!(usernames(&answer).len(), 99);
    assert!(!answer.loading);
    // It is asked for by itself, and not soon.
    assert!(reader.calls() <= calls + 1);
    time::sleep(UNREADABLE).await;
    search(&names, &reader, first(), now(), ELSEWHERE, "").await;
    settle().await;
    let asked = reader.asked.lock().expect("asked");
    let last = asked.last().expect("asked again");
    assert!(matches!(last, Browse::Usernames { logins } if *logins == [reader.id(5)]));
}

#[tokio::test(start_paused = true)]
async fn a_large_account_is_narrowed_by_the_reader_and_loaded_ahead_only_in_part() {
    let names = Inventory::default();
    let reader = Arc::new(Reader::new(1000));
    let began = Instant::now();
    let answer = search(&names, &reader, first(), now(), ELSEWHERE, "user777@").await;
    assert_eq!(usernames(&answer), ["user777@example.com"]);
    assert!(matches!(
        reader.asked.lock().expect("asked").as_slice(),
        [Browse::AllLogins, Browse::OtherLogins { .. }, ..]
    ));
    assert!(began.elapsed() < Duration::from_secs(3));
    settle().await;
    let asked = reader.asked.lock().expect("asked");
    let ahead: usize = asked
        .iter()
        .map(|browse| match browse {
            Browse::Usernames { logins } => logins.len(),
            _ => 0,
        })
        .sum();
    assert_eq!(ahead, SPARE);
}

#[tokio::test(start_paused = true)]
async fn a_failing_reader_ends_the_wait_and_is_asked_less_and_less() {
    let names = Inventory::default();
    let reader = Arc::new(Reader::new(3));
    *reader.fault.lock().expect("fault") = Some(Fault::Unavailable);
    let site = "https://site1.example.com";
    let answer = search(&names, &reader, first(), now(), site, "").await;
    assert!(answer.unavailable && !answer.loading);
    // While it pauses, a search ends at once and never claims to load.
    for _ in 0..3 {
        let began = Instant::now();
        let answer = search(&names, &reader, first(), Names::again(), site, "").await;
        assert!(answer.unavailable && !answer.loading);
        assert_eq!(began.elapsed(), Duration::ZERO);
    }
    assert_eq!(reader.calls(), 1);
    // An hour of a form that asks every second.
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(3600) {
        time::sleep(Duration::from_secs(1)).await;
        search(&names, &reader, first(), Names::again(), site, "").await;
    }
    assert!((12..=20).contains(&reader.calls()), "{}", reader.calls());
    *reader.fault.lock().expect("fault") = None;
    time::sleep(LONGEST_PAUSE).await;
    let answer = search(&names, &reader, first(), Names::again(), site, "").await;
    assert_eq!(usernames(&answer), ["user1@example.com"]);
    assert!(!answer.unavailable);
    // Names that are known stay in use when a refresh fails.
    *reader.fault.lock().expect("fault") = Some(Fault::Limited);
    let answer = search(&names, &reader, first(), Names::again(), site, "").await;
    assert_eq!(usernames(&answer), ["user1@example.com"]);
    assert!(answer.unavailable && !answer.loading);
}

#[tokio::test(start_paused = true)]
async fn what_ends_the_right_to_ask_does_not_count_as_a_failure() {
    let names = Inventory::default();
    let reader = Arc::new(Reader::new(3));
    let site = "https://site1.example.com";
    // The form that began it lost its bot or device. The other goes on.
    let gone = Arc::new(Reader::new(3));
    *gone.fault.lock().expect("fault") = Some(Fault::Forbidden);
    let (lost, other) = tokio::join!(
        search(&names, &gone, first(), now(), site, ""),
        search(&names, &reader, first(), now(), site, ""),
    );
    assert_eq!(usernames(&other), ["user1@example.com"]);
    assert_eq!((gone.calls(), reader.lists()), (1, 1));
    assert!(!lost.loading);
}

#[tokio::test(start_paused = true)]
async fn what_a_lookup_brings_after_a_lock_or_an_edit_is_for_nobody() {
    let site = "https://site1.example.com";
    let forget: [fn(&Inventory); 2] = [Inventory::clear, |names| names.forget("a")];
    for forget in forget {
        let names = Inventory::default();
        let reader = Arc::new(Reader::new(3));
        let (answer, ()) = tokio::join!(search(&names, &reader, first(), now(), site, ""), async {
            time::sleep(Duration::from_millis(500)).await;
            forget(&names);
        });
        assert!(answer.choices.is_empty() && answer.unavailable && !answer.loading);
        settle().await;
        assert_eq!(reader.calls(), 1, "it ended");
        let next = search(&names, &reader, first(), Names::at_once(), site, "").await;
        assert!(next.choices.is_empty());
    }
    // Another revision or epoch never sees these names.
    let names = Inventory::default();
    let reader = Arc::new(Reader::new(3));
    search(&names, &reader, first(), now(), site, "").await;
    for other in [
        Connection {
            revision: "b",
            ..first()
        },
        Connection {
            epoch: 2,
            ..first()
        },
    ] {
        let answer = search(&names, &reader, other, Names::at_once(), site, "").await;
        assert!(answer.choices.is_empty() && answer.unavailable);
    }
    // A login changed while a list was on its way: that list may be too old.
    let names = Inventory::default();
    let reader = Arc::new(Reader::new(3));
    tokio::join!(search(&names, &reader, first(), now(), site, ""), async {
        time::sleep(Duration::from_millis(500)).await;
        names.outdate("a");
    });
    assert_eq!(reader.lists(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_list_ahead_is_one_step_and_saves_the_first_form_that_step() {
    let names = Inventory::default();
    let reader = Arc::new(Reader::new(300));
    names.warm(first(), reader.ask());
    names.warm(first(), reader.ask());
    settle().await;
    assert_eq!(reader.calls(), 1);
    let (began, site) = (Instant::now(), "https://site250.example.com");
    let answer = search(&names, &reader, first(), now(), site, "").await;
    assert_eq!(usernames(&answer), ["user250@example.com"]);
    assert!(began.elapsed() <= reader.each * 2 + reader.list);
    names.warm(first(), reader.ask());
    settle().await;
    let began = Instant::now();
    let answer = search(&names, &reader, first(), now(), ELSEWHERE, "user299@").await;
    assert_eq!(usernames(&answer), ["user299@example.com"]);
    assert_eq!(began.elapsed(), Duration::ZERO);
}
