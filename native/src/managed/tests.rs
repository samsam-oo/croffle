use super::engine::FILES;
use super::*;

const DEVICE: i64 = 7;

fn record(device_id: i64, node_id: i64) -> Record {
    Record {
        device_id,
        node_id,
        key: "cd".repeat(32),
        root: "/srv/work".to_owned(),
        home: false,
        scopes: FILES,
        resume: false,
    }
}

#[test]
fn only_the_record_of_this_device_and_its_node_counts() {
    let judged = |node_id, stored| {
        let link = Link {
            device_id: DEVICE,
            node_id,
        };
        let (phase, record) = judge(link, stored);
        (phase, record.is_some())
    };
    let own = || Some(record(DEVICE, 11));
    let earlier = || Some(record(DEVICE - 1, 11));
    assert_eq!(judged(None, None), (Phase::Off, false));
    assert_eq!(judged(None, own()), (Phase::Removed, false));
    assert_eq!(judged(None, earlier()), (Phase::Off, false));
    assert_eq!(judged(Some(11), own()), (Phase::Stopped, true));
    assert_eq!(judged(Some(12), own()), (Phase::Orphan, false));
    assert_eq!(judged(Some(11), earlier()), (Phase::Orphan, false));
    assert_eq!(judged(Some(11), None), (Phase::Orphan, false));
}

#[test]
fn a_setup_has_to_say_which_bots_and_scopes() {
    let setup = |text| {
        serde_json::from_str::<Setup>(text)
            .map_err(|_| "malformed")
            .and_then(Setup::checked)
            .map(|setup| (setup.scopes, setup.bot_ids))
    };
    assert_eq!(setup(r#"{"scopes":31,"bot_ids":null}"#), Ok((ALL, None)));
    assert_eq!(
        setup(r#"{"scopes":1,"bot_ids":[2,1,2]}"#),
        Ok((1, Some(vec![1, 2])))
    );
    for refused in [
        r#"{"scopes":31,"bot_ids":[]}"#,
        r#"{"scopes":0,"bot_ids":null}"#,
        r#"{"scopes":32,"bot_ids":null}"#,
    ] {
        assert_eq!(setup(refused), Err(INVALID), "{refused}");
    }
    for malformed in [
        r#"{"scopes":31}"#,
        r#"{"bot_ids":null}"#,
        r#"{"scopes":-1,"bot_ids":null}"#,
        // Which folder is shared cannot be chosen.
        r#"{"scopes":31,"bot_ids":null,"home":true}"#,
        r#"{"scopes":31,"bot_ids":null,"root":"/a"}"#,
    ] {
        assert_eq!(setup(malformed), Err("malformed"), "{malformed}");
    }
}

#[test]
fn a_record_belongs_to_one_engine_and_is_not_brought_back() {
    let (one, other) = ("https://one.example.com", "https://one.example.com:8443");
    assert_eq!(record::save(one, &record(DEVICE, 11), || true), Ok(true));
    assert!(record::load(other).expect("store").is_none());
    let stored = record::load(one).expect("store").expect("record");
    assert_eq!((stored.device_id, stored.node_id), (DEVICE, 11));

    record::clear(other).expect("nothing to clear");
    assert!(record::load(one).expect("store").is_some());
    record::clear(one).expect("clear");
    assert_eq!(record::save(one, &record(DEVICE, 11), || false), Ok(false));
    assert!(record::load(one).expect("store").is_none());

    // Lost, so that setting up again is possible.
    let entry = record::entry(one).expect("entry");
    entry.set_password("{}").expect("store");
    assert!(record::load(one).expect("store").is_none());
}

/// The rest runs a shell script in place of the bundled node.
#[cfg(unix)]
mod running {
    use std::fs;
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::os::unix::fs::symlink;
    use std::sync::{Mutex as Lock, MutexGuard, PoisonError};
    use std::thread;
    use std::time::Duration;

    use serde_json::{Value, json};
    use tauri::async_runtime::block_on;
    use tokio::time::timeout;

    use super::super::*;
    use super::{DEVICE, FILES};
    use crate::origin::EngineOrigin;
    use crate::shell::Shell;

    /// Answers with the node that the token names, see [`World::answer`].
    const PAIR: &str = r#"
key=${line#*\"token\":\"}
key=${key%%\"*}
printf '{"id":%s,"key":"%s"}\n' "$((1${key#"${key%???}"} - 1000))" "$key"
cat >/dev/null
"#;
    const SERVE: &str = r#"
echo '{"state":"connecting"}'
echo '{"state":"ready"}'
cat >/dev/null
"#;

    /// What the engine knows.
    #[derive(Default)]
    struct World {
        device: i64,
        node: Option<i64>,
        added: i64,
        scopes: u32,
        bot_ids: Option<Vec<i64>>,
        /// Another device changes the grant just before the next write.
        before_grant: Option<Setup>,
        /// An older engine rejects the new conditional field.
        legacy_grants: bool,
        /// Whether the node is linked; it then offers only files.
        online: bool,
        /// Hangs up instead of answering.
        offline: bool,
        /// The engine origin whose record cannot be reached the next time
        /// after the grant was read.
        breaks: Option<String>,
        /// Every request that changes something.
        changes: Vec<String>,
    }

    impl World {
        /// Unlike a real engine, adds the node with the invitation already:
        /// the script cannot redeem it. The token ends in the node's ID.
        fn answer(&mut self, line: &str, body: &str) -> (u16, Value) {
            if line.starts_with("POST") {
                self.changes.push(format!("{line} {body}"));
            }
            match line {
                "GET /api/nodes/linked" => {
                    (200, json!({"device_id": self.device, "node_id": self.node}))
                }
                "POST /api/nodes/linked" if self.node.is_some() => {
                    (409, json!({"error": "conflict"}))
                }
                "POST /api/nodes/linked" => {
                    self.added += 1;
                    let id = 100 + self.added;
                    self.node = Some(id);
                    self.scopes = 0;
                    self.bot_ids = None;
                    (200, json!({"token": format!("{id:064}")}))
                }
                "GET /api/bots" => (
                    200,
                    json!([
                        {"id": 1, "name": "One", "session_id": 1},
                        {"id": 2, "name": "Two", "session_id": 2},
                    ]),
                ),
                "GET /api/nodes" => {
                    if let Some(origin) = self.breaks.take() {
                        break_store(&origin);
                    }
                    let nodes: Vec<Value> = self
                        .node
                        .iter()
                        .map(|id| {
                            json!({"id": id, "scopes": self.scopes,
                                "effective": if self.online { self.scopes & FILES } else { 0 },
                                "online": self.online, "bot_ids": self.bot_ids})
                        })
                        .collect();
                    (200, json!(nodes))
                }
                _ if line.ends_with("/scopes") => {
                    let body: Value = serde_json::from_str(body).expect("grant");
                    if let Some(other) = self.before_grant.take() {
                        self.scopes = other.scopes;
                        self.bot_ids = other.bot_ids;
                    }
                    if let Some(expected) = body.get("expected") {
                        if self.legacy_grants {
                            return (400, json!({"error": "invalid"}));
                        }
                        let bots = if self.scopes == 0 {
                            Some(&[][..])
                        } else {
                            self.bot_ids.as_deref()
                        };
                        if expected != &json!({"scopes": self.scopes, "bot_ids": bots}) {
                            return (403, json!({"error": "forbidden"}));
                        }
                    }
                    self.scopes = serde_json::from_value(body["scopes"].clone()).expect("scopes");
                    self.bot_ids = serde_json::from_value(body["bot_ids"].clone()).expect("bots");
                    (200, json!({}))
                }
                _ if line.ends_with("/revoke") => {
                    self.node = None;
                    (200, json!({}))
                }
                _ => (404, json!({"error": "not_found"})),
            }
        }
    }

    /// Lets the next access to the record of `origin` fail.
    fn break_store(origin: &str) {
        let entry = record::entry(origin).expect("entry");
        let mock = entry.as_any().downcast_ref::<keyring_core::mock::Cred>();
        let error = keyring_core::Error::Invalid(String::new(), String::new());
        mock.expect("mock").set_error(error);
    }

    fn serve(mut stream: TcpStream, world: &Lock<World>) {
        let mut reader = BufReader::new(stream.try_clone().expect("stream"));
        let mut line = String::new();
        // Opened by a request that was dropped before it was sent.
        if !reader.read_line(&mut line).is_ok_and(|read| read > 0) {
            return;
        }
        let mut length = 0;
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).expect("header");
            let header = header.trim_end().to_ascii_lowercase();
            if header.is_empty() {
                break;
            }
            if let Some(value) = header.strip_prefix("content-length:") {
                length = value.trim().parse().expect("length");
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).expect("body");
        let body = String::from_utf8(body).expect("text");
        let request = line.rsplit_once(' ').expect("request").0;
        let (status, answer) = {
            let mut world = lock(world);
            if world.offline {
                return;
            }
            world.answer(request, &body)
        };
        let answer = answer.to_string();
        // The app may have hung up.
        let _ = write!(
            stream,
            "HTTP/1.1 {status} \r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
            answer.len()
        );
    }

    fn lock(world: &Lock<World>) -> MutexGuard<'_, World> {
        world.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A paired app at a loopback engine, with an empty home folder.
    struct Fixture {
        directory: tempfile::TempDir,
        world: Arc<Lock<World>>,
        shell: Shell,
        session: Session,
        manager: Manager,
    }

    impl Fixture {
        fn new() -> Self {
            let world = Arc::new(Lock::new(World {
                device: DEVICE,
                ..World::default()
            }));
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
            let address = listener.local_addr().expect("address");
            thread::spawn({
                let world = Arc::clone(&world);
                move || {
                    for stream in listener.incoming() {
                        serve(stream.expect("accept"), &world);
                    }
                }
            });
            let shell = Shell::launcher(None, None, None);
            let attempt = shell.attempt().expect("attempt");
            let origin = EngineOrigin::parse(&format!("http://{address}")).expect("origin");
            let session = shell
                .open(attempt, origin, false, |_| true)
                .expect("session");
            let key = "ab".repeat(32);
            session.engine().keys.save(&key).expect("device key");

            let directory = tempfile::tempdir().expect("directory");
            let home = directory.path().join("home");
            let app = directory.path().join("app");
            fs::create_dir(&home).expect("home");
            fs::create_dir(&app).expect("app");
            // Given `managed` alone, sh runs the file of that name.
            symlink("/bin/sh", app.join("croffle-node")).expect("node");
            let fixture = Self {
                manager: Manager::new(Some(home), Some(app.join("croffle-node"))),
                directory,
                world,
                shell,
                session,
            };
            fixture.script(PAIR, SERVE);
            fixture
        }

        fn script(&self, pair: &str, serve: &str) {
            let script = format!(
                "[ \"$#\" -eq 0 ] || exit 64\n\
                 read -r line\ncase $line in\n*'\"token\"'*)\n{pair}\n;;\n*)\n\
                 printf '%s\\n' \"$line\" >>served\n{serve}\n;;\nesac\n"
            );
            fs::write(self.directory.path().join("app/managed"), script).expect("script");
        }

        /// What the running nodes were given, one JSON value each.
        fn served(&self) -> Vec<Value> {
            fs::read_to_string(self.directory.path().join("app/served"))
                .unwrap_or_default()
                .lines()
                .map(|line| serde_json::from_str(line).expect("input"))
                .collect()
        }

        fn world(&self) -> MutexGuard<'_, World> {
            lock(&self.world)
        }

        fn changes(&self) -> usize {
            self.world().changes.len()
        }

        fn look(&self) -> Snapshot {
            block_on(self.manager.snapshot(&self.session)).expect("snapshot")
        }

        fn start(&self, shown: &Snapshot, setup: Option<Setup>) -> Result<(), &'static str> {
            block_on(self.manager.start(&self.session, shown, setup))
        }

        fn apply(
            &self,
            shown: &Snapshot,
            scopes: u32,
            bots: Option<&[i64]>,
        ) -> Result<(), &'static str> {
            let setup = setup_of(scopes, bots).expect("setup");
            block_on(self.manager.apply(&self.session, shown, setup))
        }

        fn resume(&self) -> Result<(), &'static str> {
            block_on(self.manager.resume_on_launch(&self.session))
        }

        /// What "Stop node" does.
        fn turn_off(&self) -> Result<(), &'static str> {
            block_on(self.manager.stop_by_user(&self.session))
        }

        /// `name` in the fixture's directory, as the app shows it.
        fn path(&self, name: &str) -> String {
            let directory = self.directory.path().canonicalize().expect("directory");
            directory.join(name).to_str().expect("path").to_owned()
        }

        fn wait(&self, phase: &str) {
            let mut phases = self.manager.phases();
            block_on(async {
                let reached = phases.wait_for(|now| *now == phase);
                let reached = timeout(Duration::from_secs(10), reached).await.is_ok();
                assert!(reached, "{phase}, not {}", self.manager.status());
            });
        }

        /// A node that is set up for bot 1 and running.
        fn running() -> Self {
            Self::running_with(ALL)
        }

        fn running_with(scopes: u32) -> Self {
            let fixture = Self::new();
            let setup = setup_of(scopes, Some(&[1]));
            assert_eq!(fixture.start(&fixture.look(), setup), Ok(()));
            fixture.wait("ready");
            fixture
        }

        /// The app after it was quit and opened again.
        fn relaunch(&mut self) {
            self.move_home("home");
        }

        /// The app after a restart with another home folder.
        fn move_home(&mut self, home: &str) {
            let program = self.path("app/croffle-node");
            self.manager.stop();
            self.manager = Manager::new(Some(self.path(home).into()), Some(program.into()));
        }

        /// Lets the link `name` lead to `target`.
        fn relink(&self, name: &str, target: &str) {
            let link = self.path(name);
            let _ = fs::remove_file(&link);
            symlink(self.path(target), link).expect("link");
        }

        fn stored(&self) -> Option<Record> {
            record::load(self.session.engine().origin.as_str()).expect("store")
        }

        /// Changes the stored record to one of an earlier version.
        fn rewrite(&self, change: impl FnOnce(&mut serde_json::Map<String, Value>)) {
            let entry = record::entry(self.session.engine().origin.as_str()).expect("entry");
            let text = entry.get_password().expect("record");
            let mut stored: Value = serde_json::from_str(&text).expect("record");
            change(stored.as_object_mut().expect("record"));
            entry.set_password(&stored.to_string()).expect("store");
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            self.manager.stop();
        }
    }

    fn setup_of(scopes: u32, bots: Option<&[i64]>) -> Option<Setup> {
        Some(Setup {
            scopes,
            bot_ids: bots.map(<[i64]>::to_vec),
        })
    }

    #[test]
    fn a_driver_check_answers_with_one_known_state_or_unknown() {
        let fixture = Fixture::new();
        let check = |step, answer: &str| {
            fixture.script("", answer);
            block_on(fixture.manager.driver(step))
        };
        let needed = r#"echo '{"driver":"needs_permissions"}'; cat >/dev/null"#;
        assert_eq!(check(DriverStep::Status, needed), Driver::NeedsPermissions);
        let available = r#"echo '{"driver":"available"}'; cat >/dev/null"#;
        assert_eq!(check(DriverStep::Driver, available), Driver::Available);
        let granted = r#"echo '{"driver":"granted"}'; cat >/dev/null"#;
        let found = check(DriverStep::Status, granted);
        assert_eq!(found, Driver::Granted);
        assert_eq!(json!(found), "granted");
        let outdated = r#"echo '{"driver":"outdated"}'; cat >/dev/null"#;
        assert_eq!(check(DriverStep::Status, outdated), Driver::Outdated);
        for (state, answer) in [
            (
                Driver::Included,
                r#"echo '{"driver":"included"}'; cat >/dev/null"#,
            ),
            (
                Driver::Damaged,
                r#"echo '{"driver":"damaged"}'; cat >/dev/null"#,
            ),
        ] {
            let found = check(DriverStep::Status, answer);
            assert_eq!(found, state);
            // The page gets the child's own word for it.
            assert!(answer.contains(&json!({ "driver": found }).to_string()));
        }
        for other in [
            "exit 69",
            r#"echo '{"driver":"allowed"}'"#,
            r#"echo '{"state":"ready"}'"#,
        ] {
            let found = check(DriverStep::Status, other);
            assert_eq!(found, Driver::Unknown, "{other}");
        }
        assert_eq!(
            fixture.served()[..2],
            [
                json!({"screen_setup": "status"}),
                json!({"screen_setup": "driver"})
            ]
        );
        fs::remove_file(fixture.path("app/managed")).expect("script");
        let program = fixture.directory.path().join("app/croffle-node");
        fs::remove_file(program).expect("node");
        let missing = block_on(fixture.manager.driver(DriverStep::Status));
        assert_eq!(missing, Driver::Unknown);
    }

    #[test]
    fn a_driver_check_leaves_a_running_node_alone() {
        let fixture = Fixture::running();
        fixture.script("", r#"echo '{"driver":"ready"}'; cat >/dev/null"#);
        let found = block_on(fixture.manager.driver(DriverStep::Status));
        assert_eq!(found, Driver::Ready);
        assert_eq!(fixture.manager.status(), "ready");
    }

    #[test]
    fn a_node_is_set_up_once_and_later_only_resumed() {
        let fixture = Fixture::new();
        let shown = fixture.look();
        assert_eq!(shown.state, "off");
        assert_eq!((shown.node_id, &shown.bot_ids), (None, &None));
        assert_eq!((shown.scopes, shown.granted_scopes), (ALL, 0));
        assert_eq!((shown.home_available, shown.needs_review), (true, false));
        assert!(!shown.can_start());
        assert!(fixture.apply(&shown, ALL, Some(&[2])).is_err());
        assert_eq!(fixture.changes(), 0);

        assert_eq!(fixture.start(&shown, setup_of(ALL, Some(&[2]))), Ok(()));
        fixture.wait("ready");
        {
            let mut world = fixture.world();
            assert_eq!(world.scopes, ALL);
            assert_eq!(world.bot_ids, Some(vec![2]));
            world.online = true;
        }
        let shown = fixture.look();
        assert_eq!((shown.state.as_str(), shown.node_id), ("ready", Some(101)));
        assert_eq!(shown.bot_ids, Some(vec![2]));
        assert_eq!((shown.scopes, shown.granted_scopes), (ALL, ALL));
        assert_eq!(shown.effective_scopes, Some(FILES));

        fixture.manager.stop();
        assert_eq!(fixture.manager.status(), "stopped");
        let changes = fixture.changes();
        let shown = fixture.look();
        assert_eq!(shown.state, "stopped");
        assert_eq!(shown.effective_scopes, None);
        assert_eq!(fixture.start(&shown, None), Ok(()));
        fixture.wait("ready");
        assert_eq!(fixture.changes(), changes);

        let served = fixture.served();
        assert_eq!(served.len(), 2);
        assert_eq!(served[0], served[1]);
        assert_eq!(served[0]["root"], json!(fixture.path("home")));
        assert_eq!(served[0]["scopes"], json!(ALL));
        assert_eq!(served[0]["key"], json!(format!("{:064}", 101)));
    }

    #[test]
    fn changed_settings_keep_the_node() {
        let fixture = Fixture::running();
        let shown = fixture.look();
        assert_eq!(fixture.start(&shown, setup_of(5, None)), Ok(()));
        fixture.wait("ready");
        let shown = fixture.look();
        assert_eq!((shown.node_id, shown.bot_ids), (Some(101), None));
        assert_eq!((shown.scopes, shown.granted_scopes), (5, 5));
        assert_eq!(fixture.world().bot_ids, None);
        assert_eq!(fixture.world().scopes, 5);
        assert_eq!(fixture.world().added, 1);
        assert_eq!(fixture.stored().expect("record").scopes, 5);
        let served = fixture.served();
        assert_eq!(served.len(), 2);
        assert_eq!(served[1]["scopes"], json!(5));
    }

    #[test]
    fn editing_bots_keeps_the_busy_child_and_both_scope_limits() {
        let fixture = Fixture::new();
        fixture.script(PAIR, "echo '{\"state\":\"busy\"}'\ncat >/dev/null");
        let local = FILES | 1;
        let server = FILES | 4;
        let setup = setup_of(local, Some(&[1]));
        assert_eq!(fixture.start(&fixture.look(), setup), Ok(()));
        fixture.wait("busy");
        let phases = fixture.manager.phases();
        let shown = fixture.look();
        assert_eq!(fixture.apply(&shown, local, Some(&[1, 2])), Ok(()));
        assert_eq!(fixture.world().bot_ids, Some(vec![1, 2]));

        fixture.world().scopes = server;
        let shown = fixture.look();

        // Even a fresh read before the POST would miss this edit.
        fixture.world().before_grant = setup_of(server, Some(&[2]));
        assert_eq!(fixture.apply(&shown, FILES, None), Err(FORBIDDEN));
        assert_eq!(fixture.world().bot_ids, Some(vec![2]));

        // The editor shows only Files, but neither limit should become Files.
        assert_eq!(fixture.apply(&fixture.look(), FILES, None), Ok(()));
        let shown = fixture.look();
        assert_eq!(shown.bot_ids, None);
        assert_eq!(fixture.apply(&shown, FILES, Some(&[2, 1])), Ok(()));
        let shown = fixture.look();
        assert_eq!(shown.bot_ids, Some(vec![1, 2]));
        assert_eq!((shown.scopes, shown.granted_scopes), (local, server));
        let changes = fixture.changes();
        assert_eq!(fixture.apply(&shown, FILES, Some(&[2, 1, 2])), Err(INVALID));
        assert_eq!(fixture.apply(&shown, FILES, Some(&[3])), Err(INVALID));
        assert_eq!(fixture.changes(), changes);
        assert_eq!(fixture.manager.status(), "busy");
        assert!(!phases.has_changed().expect("phases"));
        assert_eq!(fixture.served().len(), 1);
        assert!(fixture.stored().expect("record").resume);
    }

    #[test]
    fn only_a_new_local_limit_restarts_a_running_child() {
        let fixture = Fixture::running_with(FILES);
        fixture.manager.stop();
        fixture.script(PAIR, "echo '{\"state\":\"waiting\"}'\ncat >/dev/null");
        fixture.world().scopes = 0;
        assert_eq!(fixture.start(&fixture.look(), None), Ok(()));
        fixture.wait("waiting");
        let shown = fixture.look();
        assert_eq!(shown.bot_ids, Some(vec![]));
        fixture.script(PAIR, SERVE);
        assert_eq!(fixture.apply(&shown, FILES, Some(&[2])), Ok(()));
        let shown = fixture.look();
        assert_eq!(shown.granted_scopes, FILES);
        assert_eq!(shown.bot_ids, Some(vec![2]));
        assert_eq!(fixture.served().len(), 2);

        // A conflicting scope change must not stop or replace the child.
        fixture.world().before_grant = setup_of(FILES | 1, Some(&[2]));
        assert_eq!(fixture.apply(&shown, ALL, None), Err(FORBIDDEN));
        assert_eq!(fixture.world().scopes, FILES | 1);
        assert_eq!(fixture.stored().expect("record").scopes, FILES);
        assert_eq!(fixture.manager.status(), "waiting");
        assert_eq!(fixture.served().len(), 2);

        assert_eq!(fixture.apply(&fixture.look(), ALL, None), Ok(()));
        fixture.wait("ready");
        let served = fixture.served();
        assert_eq!(served.len(), 3);
        assert_eq!(served[2]["scopes"], json!(ALL));
        assert_eq!(served[2]["key"], served[1]["key"]);
        let stored = fixture.stored().expect("record");
        assert!(stored.resume);
        assert_eq!(stored.scopes, ALL);
        assert_eq!(fixture.world().scopes, ALL);
        assert_eq!(fixture.world().bot_ids, None);
    }

    #[test]
    fn a_review_cannot_be_applied_to_a_different_record_or_pairing() {
        let fixture = Fixture::running();
        assert_eq!(fixture.turn_off(), Ok(()));
        let shown = fixture.look();
        let changes = fixture.changes();
        let edit = |shown| fixture.apply(shown, ALL, None);

        let mut other = shown.clone();
        other.origin = "https://other.example.com".to_owned();
        assert_eq!(edit(&other), Err(FORBIDDEN));
        fixture.rewrite(|record| {
            record.insert("scopes".to_owned(), json!(FILES));
        });
        assert_eq!(edit(&shown), Err(FORBIDDEN));
        let shown = fixture.look();
        fixture.world().device += 1;
        assert_eq!(edit(&shown), Err(FORBIDDEN));
        assert_eq!(fixture.changes(), changes);
        assert_eq!(fixture.served().len(), 1);
        assert!(!fixture.stored().expect("record").resume);
    }

    #[test]
    fn applying_while_stopped_preserves_the_choice_for_the_next_launch() {
        let mut fixture = Fixture::running();
        let running = fixture.look();
        assert_eq!(fixture.turn_off(), Ok(()));
        let changes = fixture.changes();
        assert!(fixture.apply(&running, FILES, None).is_err());
        assert_eq!(fixture.changes(), changes);

        let shown = fixture.look();
        fixture.world().legacy_grants = true;
        assert_eq!(fixture.apply(&shown, FILES, None), Err(INVALID));
        assert_eq!(fixture.world().scopes, ALL);
        assert_eq!(fixture.stored().expect("record").scopes, ALL);
        fixture.world().legacy_grants = false;
        assert_eq!(fixture.apply(&shown, ALL, None), Ok(()));
        let shown = fixture.look();
        assert_eq!(shown.state, "stopped");
        assert_eq!(shown.bot_ids, None);
        assert_eq!(fixture.apply(&shown, FILES, Some(&[2])), Ok(()));
        let shown = fixture.look();
        assert_eq!(shown.state, "stopped");
        assert_eq!((shown.scopes, shown.granted_scopes), (FILES, FILES));
        assert_eq!(shown.bot_ids, Some(vec![2]));
        assert!(!fixture.stored().expect("record").resume);
        fixture.relaunch();
        assert_eq!(fixture.resume(), Ok(()));
        assert_eq!(fixture.served().len(), 1);
        assert_eq!(fixture.start(&fixture.look(), None), Ok(()));
        fixture.wait("ready");
        assert_eq!(fixture.served()[1]["scopes"], json!(FILES));

        // A child may also be gone without the user having turned it off.
        fixture.manager.stop();
        assert_eq!(fixture.apply(&fixture.look(), ALL, None), Ok(()));
        assert_eq!(fixture.manager.status(), "stopped");
        assert_eq!(fixture.served().len(), 2);
        fixture.relaunch();
        assert_eq!(fixture.resume(), Ok(()));
        fixture.wait("ready");
        assert_eq!(fixture.served()[2]["scopes"], json!(ALL));
    }

    #[test]
    fn what_the_page_gets_has_no_path_and_no_key() {
        let fixture = Fixture::running();
        let page = serde_json::to_value(fixture.look()).expect("snapshot");
        assert_eq!(page["can_apply"], true);
        let mut names: Vec<_> = page.as_object().expect("object").keys().collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "bot_ids",
                "bots",
                "can_apply",
                "effective_scopes",
                "granted_scopes",
                "home_available",
                "needs_review",
                "node_id",
                "origin",
                "problem",
                "scopes",
                "state",
            ]
        );
        let text = page.to_string();
        assert!(!text.contains(&fixture.path("home")));
        assert!(!text.contains(&fixture.stored().expect("record").key));
    }

    #[test]
    fn a_setup_not_for_the_home_folder_waits_for_a_review_and_gains_nothing() {
        let fixture = Fixture::running_with(FILES);
        fixture.manager.stop();
        let home = fixture.path("home");
        let work = fixture.path("home/work");
        fs::create_dir(&work).expect("folder");
        // The last is from before the home folder could be told apart.
        for (root, marker) in [(&work, None), (&work, Some(false)), (&home, None)] {
            fixture.rewrite(|record| {
                record.insert("root".to_owned(), json!(root));
                record.remove("home");
                record.remove("scopes");
                if let Some(marker) = marker {
                    record.insert("home".to_owned(), json!(marker));
                }
            });
            // Granted more elsewhere, which nobody allowed here.
            fixture.world().scopes = ALL;
            let (changes, served) = (fixture.changes(), fixture.served().len());

            let shown = fixture.look();
            assert_eq!(shown.state, "stopped");
            assert_eq!((shown.home_available, shown.needs_review), (true, true));
            assert_eq!((shown.scopes, shown.granted_scopes), (FILES, ALL));
            assert_eq!(shown.bot_ids, Some(vec![1]));
            assert!(fixture.apply(&shown, ALL, None).is_err());
            assert_eq!(fixture.start(&shown, None), Err(FORBIDDEN));
            assert_eq!(fixture.manager.status(), "stopped");
            assert_eq!(fixture.changes(), changes);
            assert_eq!(fixture.served().len(), served);
            assert_eq!(&fixture.stored().expect("record").root, root);

            let same = setup_of(shown.scopes, shown.bot_ids.as_deref());
            assert_eq!(fixture.start(&shown, same), Ok(()));
            fixture.wait("ready");
            fixture.manager.stop();
            let shown = fixture.look();
            assert!(!shown.needs_review);
            assert_eq!(shown.node_id, Some(101));
            assert_eq!((shown.scopes, shown.granted_scopes), (FILES, FILES));
            assert_eq!(shown.bot_ids, Some(vec![1]));

            // Once is enough.
            assert_eq!(fixture.start(&shown, None), Ok(()));
            fixture.wait("ready");
            fixture.manager.stop();
            for input in &fixture.served()[served..] {
                assert_eq!(input["root"], json!(home));
                assert_eq!(input["scopes"], json!(FILES));
            }
        }

        // Nor does setting up again suggest more than the last setup.
        fixture.world().node = None;
        let shown = fixture.look();
        assert_eq!((shown.state.as_str(), shown.scopes), ("removed", FILES));
        assert_eq!(shown.bot_ids, Some(vec![]));
        assert!(fixture.apply(&shown, ALL, None).is_err());
        assert_eq!(fixture.world().node, None);
    }

    #[test]
    fn a_later_pairing_or_another_server_gets_nothing() {
        let fixture = Fixture::new();
        let mut shown = fixture.look();
        fixture.world().device += 1;
        let start = |shown: &Snapshot| fixture.start(shown, setup_of(ALL, None));
        assert_eq!(start(&shown), Err(FORBIDDEN));
        let cancel = fixture.manager.cancel(&fixture.session, &shown);
        assert_eq!(block_on(cancel), Err(FORBIDDEN));

        shown = fixture.look();
        shown.origin = "https://other.example.com".to_owned();
        assert_eq!(start(&shown), Err(FORBIDDEN));

        shown = fixture.look();
        assert!(fixture.shell.leave(&fixture.session, None));
        assert_eq!(start(&shown), Err(FORBIDDEN));
        assert_eq!(fixture.changes(), 0);
        assert_eq!(fixture.manager.status(), "off");
    }

    #[test]
    fn an_unfinished_node_is_replaced_only_after_it_was_shown() {
        let fixture = Fixture::new();
        fixture.script("exit 1", SERVE);
        let shown = fixture.look();
        let setup = || setup_of(ALL, Some(&[1]));
        assert_eq!(fixture.start(&shown, setup()), Err(UNAVAILABLE));
        assert_eq!(fixture.manager.status(), "orphan");
        assert!(fixture.stored().is_none());

        fixture.script(PAIR, SERVE);
        let changes = fixture.changes();
        assert_eq!(fixture.start(&shown, setup()), Err(ORPHAN));
        assert_eq!(fixture.changes(), changes);

        let shown = fixture.look();
        assert_eq!((shown.state.as_str(), shown.node_id), ("orphan", Some(101)));
        assert!(fixture.apply(&shown, ALL, Some(&[1])).is_err());
        assert_eq!(fixture.changes(), changes);
        assert_eq!(fixture.start(&shown, None), Err(ORPHAN));
        assert_eq!(fixture.start(&shown, setup()), Ok(()));
        fixture.wait("ready");
        assert_eq!(fixture.world().node, Some(102));
        assert!(fixture.world().changes[changes].starts_with("POST /api/devices/101/revoke"));
    }

    #[test]
    fn cancelling_removes_an_unfinished_node_but_never_a_finished_one() {
        let fixture = Fixture::new();
        fixture.script("exit 1", SERVE);
        let stale = fixture.look();
        let failed = fixture.start(&stale, setup_of(ALL, None));
        assert_eq!(failed, Err(UNAVAILABLE));
        let cancel = |shown: &Snapshot| block_on(fixture.manager.cancel(&fixture.session, shown));
        assert_eq!(cancel(&stale), Err(ORPHAN));
        assert_eq!(cancel(&fixture.look()), Ok(()));
        assert_eq!(fixture.world().node, None);
        assert_eq!(fixture.manager.status(), "off");

        let fixture = Fixture::running();
        let shown = fixture.look();
        let cancelled = block_on(fixture.manager.cancel(&fixture.session, &shown));
        assert_eq!(cancelled, Err(INVALID));
        assert_eq!(fixture.world().node, Some(101));
        assert_eq!(fixture.manager.status(), "ready");
    }

    #[test]
    fn an_unknown_bot_adds_no_node() {
        let fixture = Fixture::new();
        let shown = fixture.look();
        let unknown = setup_of(ALL, Some(&[1, 3]));
        assert_eq!(fixture.start(&shown, unknown), Err(INVALID));
        assert_eq!(fixture.changes(), 0);
        assert_eq!(fixture.manager.status(), "off");
    }

    #[test]
    fn without_the_home_folder_nothing_starts_but_all_can_be_ended() {
        let fixture = Fixture::running();
        let home = fixture.path("home");
        fs::remove_dir(&home).expect("remove");
        let shown = fixture.look();
        assert_eq!(shown.state, "ready");
        assert_eq!((shown.home_available, shown.needs_review), (false, false));
        assert!(!shown.can_start());
        let changes = fixture.changes();
        // Not even ended for a change that is refused.
        assert_eq!(fixture.start(&shown, setup_of(ALL, None)), Err(FOLDER));
        assert_eq!(fixture.manager.status(), "ready");
        fixture.manager.stop();
        assert_eq!(fixture.manager.status(), "stopped");
        assert_eq!(fixture.start(&shown, None), Err(FOLDER));
        let shown = fixture.look();
        let state = (shown.state.as_str(), shown.problem, shown.node_id);
        assert_eq!(state, ("error", Some(FOLDER), Some(101)));
        assert_eq!(fixture.changes(), changes);

        // Back again, which the user has to see first.
        fs::create_dir(&home).expect("home");
        assert_eq!(fixture.start(&shown, None), Err(FORBIDDEN));
        assert_eq!(fixture.served().len(), 1);
        assert_eq!(fixture.start(&fixture.look(), None), Ok(()));
        fixture.wait("ready");

        let fixture = Fixture::new();
        fixture.script("exit 1", SERVE);
        let failed = fixture.start(&fixture.look(), setup_of(ALL, None));
        assert_eq!(failed, Err(UNAVAILABLE));
        fs::remove_dir(fixture.path("home")).expect("remove");
        let shown = fixture.look();
        assert_eq!(fixture.start(&shown, setup_of(ALL, None)), Err(FOLDER));
        assert_eq!(fixture.manager.status(), "orphan");
        let cancelled = block_on(fixture.manager.cancel(&fixture.session, &shown));
        assert_eq!(cancelled, Ok(()));
        assert_eq!(fixture.world().node, None);
    }

    #[test]
    fn another_home_folder_is_shared_only_after_a_review() {
        let mut fixture = Fixture::running();
        fs::create_dir(fixture.path("other")).expect("folder");
        fixture.move_home("other");
        let shown = fixture.look();
        assert_eq!((shown.home_available, shown.needs_review), (true, true));
        assert_eq!(fixture.start(&shown, None), Err(FORBIDDEN));
        assert_eq!(fixture.served().len(), 1);
        let setup = setup_of(ALL, Some(&[1]));
        assert_eq!(fixture.start(&shown, setup), Ok(()));
        fixture.wait("ready");
        assert_eq!(fixture.served()[1]["root"], json!(fixture.path("other")));
        assert!(!fixture.look().needs_review);
    }

    #[test]
    fn a_home_folder_that_changes_after_it_was_shown_is_not_shared() {
        let mut fixture = Fixture::new();
        fs::create_dir(fixture.path("other")).expect("folder");
        fixture.relink("link", "home");
        fixture.move_home("link");
        let stale = fixture.look();
        fixture.relink("link", "other");
        let setup = || setup_of(ALL, None);
        assert_eq!(fixture.start(&stale, setup()), Err(FORBIDDEN));
        assert_eq!(fixture.changes(), 0);
        assert_eq!(fixture.manager.status(), "off");

        assert_eq!(fixture.start(&fixture.look(), setup()), Ok(()));
        fixture.wait("ready");
        assert_eq!(fixture.served()[0]["root"], json!(fixture.path("other")));
        fixture.manager.stop();
        let stale = fixture.look();
        fixture.relink("link", "home");
        let changes = fixture.changes();
        assert_eq!(fixture.apply(&stale, ALL, Some(&[2])), Err(FORBIDDEN));
        assert_eq!(fixture.changes(), changes);
        assert_eq!(fixture.start(&stale, None), Err(FORBIDDEN));
        assert_eq!(fixture.served().len(), 1);
        assert!(fixture.look().needs_review);
    }

    #[test]
    fn a_withdrawn_grant_is_not_given_again_by_resuming() {
        let fixture = Fixture::running_with(FILES);
        fixture.manager.stop();
        fixture.script(PAIR, "echo '{\"state\":\"waiting\"}'\ncat >/dev/null");
        let changes = fixture.changes();
        for (scopes, phase, bot_ids) in [(0, "waiting", vec![]), (1, "denied", vec![1])] {
            fixture.world().scopes = scopes;
            let shown = fixture.look();
            assert_eq!(shown.bot_ids, Some(bot_ids));
            assert_eq!((shown.scopes, shown.granted_scopes), (FILES, scopes));
            assert_eq!(fixture.start(&shown, None), Ok(()));
            fixture.wait(phase);
            assert_eq!(fixture.look().state, phase);
            fixture.manager.stop();
        }
        assert_eq!(fixture.changes(), changes);
    }

    #[test]
    fn scopes_changed_elsewhere_are_shown_before_resuming() {
        let fixture = Fixture::running_with(FILES | 1);
        fixture.manager.stop();
        for scopes in [ALL, FILES] {
            let stale = fixture.look();
            fixture.world().scopes = scopes;
            let served = fixture.served().len();
            assert_eq!(fixture.start(&stale, None), Err(FORBIDDEN));
            assert_eq!(fixture.served().len(), served);

            // The engine's grant stays, and so does the limit here.
            let shown = fixture.look();
            assert_eq!(fixture.start(&shown, None), Ok(()));
            fixture.wait("ready");
            assert_eq!(fixture.world().scopes, scopes);
            assert_eq!(fixture.served()[served]["scopes"], json!(FILES | 1));
            fixture.manager.stop();
        }
        let mut other = fixture.look();
        other.scopes = ALL;
        assert_eq!(fixture.start(&other, None), Err(FORBIDDEN));
    }

    #[test]
    fn bots_changed_elsewhere_are_shown_before_resuming() {
        let fixture = Fixture::running();
        fixture.manager.stop();
        for bot_ids in [None, Some(vec![1, 2]), Some(vec![2])] {
            let stale = fixture.look();
            fixture.world().bot_ids = bot_ids.clone();
            let served = fixture.served().len();
            assert_eq!(fixture.start(&stale, None), Err(FORBIDDEN));
            assert_eq!(fixture.manager.status(), "stopped");
            assert_eq!(fixture.served().len(), served);

            let shown = fixture.look();
            assert_eq!(shown.bot_ids, bot_ids);
            assert_eq!(fixture.start(&shown, None), Ok(()));
            fixture.wait("ready");
            fixture.manager.stop();
        }
    }

    #[test]
    fn a_node_removed_elsewhere_is_not_set_up_again_unseen() {
        // Once finished, and once left behind by a failed setup.
        let finished = Fixture::running();
        finished.manager.stop();
        let unfinished = Fixture::new();
        unfinished.script("exit 1", SERVE);
        let failed = unfinished.start(&unfinished.look(), setup_of(ALL, None));
        assert_eq!(failed, Err(UNAVAILABLE));
        unfinished.script(PAIR, SERVE);

        for fixture in [finished, unfinished] {
            let stale = fixture.look();
            assert_eq!(stale.node_id, Some(101));
            fixture.world().node = None;
            let changes = fixture.changes();
            let setup = || setup_of(ALL, Some(&[1]));
            assert_eq!(fixture.start(&stale, setup()), Err(REMOVED));
            assert_eq!(fixture.changes(), changes);

            assert_eq!(fixture.start(&fixture.look(), setup()), Ok(()));
            fixture.wait("ready");
            assert_eq!(fixture.world().node, Some(102));
        }
    }

    #[test]
    fn a_node_that_ends_by_itself_is_not_started_again() {
        let fixture = Fixture::running();
        fixture.manager.stop();
        for (serve, phase, problem) in [
            ("exit 1", "error", Some(UNAVAILABLE)),
            (
                "echo '{\"state\":\"error\"}'\nexit 66",
                "error",
                Some(FOLDER),
            ),
            ("echo '{\"state\":\"rejected\"}'\nexit 1", "removed", None),
        ] {
            fixture.script(PAIR, serve);
            let served = fixture.served().len();
            let shown = fixture.look();
            assert_eq!(fixture.start(&shown, None), Ok(()));
            fixture.wait(phase);
            assert_eq!(fixture.manager.shared.state.borrow().problem, problem);
            assert_eq!(fixture.served().len(), served + 1);
        }
    }

    #[test]
    fn a_node_that_is_on_starts_with_the_app_until_the_user_stops_it() {
        let mut fixture = Fixture::running_with(FILES);
        let changes = fixture.changes();
        for _ in 0..2 {
            fixture.relaunch();
            assert_eq!(fixture.resume(), Ok(()));
            fixture.wait("ready");
        }
        let served = fixture.served();
        assert_eq!(served.len(), 3);
        assert!(served.iter().all(|input| *input == served[0]));

        fixture.world().offline = true;
        assert_eq!(fixture.turn_off(), Ok(()));
        assert_eq!(fixture.manager.status(), "stopped");
        for offline in [true, false, false] {
            fixture.world().offline = offline;
            fixture.relaunch();
            assert_eq!(fixture.resume(), Ok(()));
            assert_eq!(fixture.manager.status(), "off");
        }
        assert_eq!(fixture.served().len(), 3);

        assert_eq!(fixture.start(&fixture.look(), None), Ok(()));
        fixture.wait("ready");
        fixture.relaunch();
        assert_eq!(fixture.resume(), Ok(()));
        fixture.wait("ready");
        assert_eq!(fixture.served().len(), 5);
        assert_eq!(fixture.changes(), changes);
    }

    #[test]
    fn a_record_of_an_earlier_version_does_not_start_with_the_app() {
        let mut fixture = Fixture::running();
        for missing in ["home", "resume"] {
            fixture.relaunch();
            fixture.rewrite(|record| {
                record.insert("home".to_owned(), json!(true));
                record.insert("resume".to_owned(), json!(true));
                record.remove(missing);
            });
            // Not even asked.
            fixture.world().offline = true;
            assert_eq!(fixture.resume(), Ok(()), "{missing}");
            assert_eq!(fixture.manager.status(), "off");
            assert_eq!(fixture.served().len(), 1);
        }
    }

    #[test]
    fn only_the_same_device_node_and_home_folder_start_with_the_app() {
        let mut fixture = Fixture::running();
        fs::create_dir(fixture.path("other")).expect("folder");
        let changes = fixture.changes();
        for (device, node, code, phase) in [
            (DEVICE + 1, Some(101), ORPHAN, "orphan"),
            (DEVICE + 1, None, INVALID, "off"),
            (DEVICE, Some(102), ORPHAN, "orphan"),
            (DEVICE, None, REMOVED, "removed"),
        ] {
            {
                let mut world = fixture.world();
                world.device = device;
                world.node = node;
            }
            fixture.relaunch();
            assert_eq!(fixture.resume(), Err(code), "{device} {node:?}");
            assert_eq!(fixture.manager.status(), phase);
        }
        fixture.world().node = Some(101);

        fixture.move_home("other");
        assert_eq!(fixture.resume(), Err(FORBIDDEN));
        assert_eq!(fixture.manager.status(), "stopped");
        let shown = fixture.look();
        assert!(shown.needs_review);
        assert!(!shown.can_start());

        fs::remove_dir(fixture.path("home")).expect("remove");
        fixture.relaunch();
        assert_eq!(fixture.resume(), Err(FOLDER));
        assert_eq!(fixture.manager.status(), "error");
        fs::create_dir(fixture.path("home")).expect("home");

        fixture.world().offline = true;
        fixture.relaunch();
        assert_eq!(fixture.resume(), Err(UNAVAILABLE));
        assert_eq!(fixture.manager.status(), "stopped");
        fixture.world().offline = false;
        assert_eq!(fixture.served().len(), 1);

        // None of this turned it off.
        fixture.relaunch();
        assert_eq!(fixture.resume(), Ok(()));
        fixture.wait("ready");
        assert_eq!(fixture.changes(), changes);
    }

    #[test]
    fn stopping_wins_over_starting_with_the_app() {
        let mut fixture = Fixture::running();
        fixture.relaunch();
        let mut phases = fixture.manager.phases();
        let (resumed, stopped) = block_on(async {
            let stop = async {
                let _ = phases.wait_for(|phase| *phase == "connecting").await;
                fixture.manager.stop_by_user(&fixture.session).await
            };
            tokio::join!(fixture.manager.resume_on_launch(&fixture.session), stop)
        });
        assert_eq!((resumed, stopped), (Err(STOPPED), Ok(())));
        assert_eq!(fixture.manager.status(), "stopped");
        assert!(!fixture.stored().expect("record").resume);

        // Also when it begins before the stop is stored.
        fixture.rewrite(|record| {
            record.insert("resume".to_owned(), json!(true));
        });
        fixture.relaunch();
        let (stopped, resumed) = block_on(async {
            tokio::join!(
                fixture.manager.stop_by_user(&fixture.session),
                fixture.manager.resume_on_launch(&fixture.session),
            )
        });
        assert_eq!((stopped, resumed), (Ok(()), Ok(())));
        assert_eq!(fixture.manager.status(), "off");
        assert_eq!(fixture.served().len(), 1);
    }

    #[test]
    fn a_tray_stop_is_immediate_and_its_save_cannot_undo_a_later_start() {
        let fixture = Fixture::running();
        let manager = &fixture.manager;
        let session = &fixture.session;
        let save = manager.stop_by_user(session);
        assert_eq!(manager.status(), "stopped");
        let shown = fixture.look();
        // The later click gets to run first, before the save has even begun.
        let (started, saved) = block_on(async {
            tokio::join!(biased; manager.start_from_tray(session, &shown), save)
        });
        assert_eq!((started, saved), (Ok(()), Ok(())));
        fixture.wait("ready");
        assert!(fixture.stored().expect("record").resume);

        // A stop after the review was opened invalidates that review.
        assert_eq!(fixture.turn_off(), Ok(()));
        assert_eq!(
            block_on(manager.start_from_tray(session, &shown)),
            Err(STOPPED)
        );
        assert!(!fixture.stored().expect("record").resume);
    }

    #[test]
    fn a_choice_that_cannot_be_stored_is_an_error() {
        let fixture = Fixture::running();
        let origin = fixture.session.engine().origin.as_str();
        break_store(origin);
        assert_eq!(fixture.turn_off(), Err(STORE));
        assert_eq!(fixture.manager.status(), "stopped");
        assert!(fixture.stored().expect("record").resume);
        assert_eq!(fixture.turn_off(), Ok(()));
        assert!(!fixture.stored().expect("record").resume);

        let shown = fixture.look();
        fixture.world().breaks = Some(origin.to_owned());
        assert_eq!(fixture.start(&shown, None), Err(STORE));
        assert_eq!(fixture.manager.status(), "stopped");
        assert!(!fixture.stored().expect("record").resume);
        assert_eq!(fixture.start(&shown, None), Ok(()));
        fixture.wait("ready");
        assert!(fixture.stored().expect("record").resume);
    }

    #[test]
    fn stopping_ends_a_setup_in_progress() {
        let fixture = Fixture::new();
        fixture.script("cat >/dev/null", SERVE);
        let shown = fixture.look();
        let mut phases = fixture.manager.phases();
        let result = block_on(async {
            let start = fixture
                .manager
                .start(&fixture.session, &shown, setup_of(ALL, None));
            let stop = async {
                let _ = phases.wait_for(|phase| *phase == "connecting").await;
                while fixture.world().node.is_none() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                fixture.manager.stop();
            };
            tokio::join!(start, stop).0
        });
        assert_eq!(result, Err(STOPPED));
        assert!(fixture.stored().is_none());
        assert!(fixture.served().is_empty());
        assert_eq!(fixture.look().state, "orphan");
    }

    #[test]
    fn a_removed_or_forgotten_node_does_not_come_back() {
        let fixture = Fixture::running();
        fixture.manager.stop();
        let shown = fixture.look();
        fixture.world().node = None;
        assert_eq!(fixture.start(&shown, None), Err(REMOVED));
        assert_eq!(fixture.look().state, "removed");

        // Without the device key, as after disconnecting.
        fixture.session.engine().keys.clear().expect("clear");
        let forgotten = block_on(fixture.manager.forget(&fixture.session));
        assert_eq!(forgotten, Ok(()));
        assert!(fixture.stored().is_none());
        let looked = block_on(fixture.manager.snapshot(&fixture.session));
        assert_eq!(looked, Err(UNPAIRED));
        assert_eq!(fixture.manager.status(), "off");
    }
}
