//! Programs of `/browser {"type":"script"}`, each run by the engine's own
//! executable in a process of its own, against the default browser's service.
//! Each call of `page` is one the service answers like that of a single
//! action, and a program is ended where a single action would be refused.

use std::collections::BTreeSet;
use std::fs;

use super::*;

/// Longest time a program that never ends by itself takes to be ended, also
/// on a busy computer: its limit is computing time.
const ENDED: Duration = Duration::from_secs(90);
const FORM: &str = "url: https://example.com/form\n\n- textbox \"Name\" [ref=e1]\n\
                    - combobox \"City\" [expanded=false, ref=e2]: Berlin\n\
                    - button \"Send\" [ref=e3]\n- button \"Send later\" [ref=e4]";
/// The arguments of a process that runs a program.
const WORKER: &[u8] = b"--croffle-script\0";

fn script(source: &str) -> String {
    let body = json!({ "type": "script", "script": source });
    format!("/browser {body}")
}

/// The answer of a browser at `url`.
fn at(url: &str) -> String {
    landed("t1", url).to_string()
}

impl Setup {
    /// Runs `source` against a browser that gives each call its `answer`,
    /// where `error: ` starts a failure; also the calls that came.
    async fn plays(
        &self,
        service: &BrowserService,
        source: &str,
        mut answer: impl FnMut(&Value) -> String,
    ) -> (String, Vec<Value>) {
        let mut task = self.spawn(self.turn, &script(source));
        let mut calls = Vec::new();
        let ended = async {
            loop {
                tokio::select! {
                    ended = &mut task => return ended.expect("tool call task"),
                    call = service.accept() => {
                        assert_eq!(call.bot, self.bot);
                        let given = answer(&call.action);
                        let failure = given.strip_prefix("error: ");
                        calls.push(call.action.clone());
                        call.answer(failure.unwrap_or(&given), failure.is_some(), &[]).await;
                    }
                }
            }
        };
        let ended = tokio::time::timeout(ENDED, ended).await;
        (ended.expect("the program ends").expect("an answer"), calls)
    }

    async fn last_event(&self) -> (String, String) {
        self.events().await.pop().expect("an event")
    }
}

/// Answers as a browser that stays on [`PAGE`], which shows [`FORM`].
fn form(action: &Value) -> String {
    match action["type"].as_str() {
        Some("snapshot") => FORM.to_owned(),
        Some("read") => format!("url: {PAGE}\n\nHello"),
        Some("observe") => observation("page", "t1", PAGE, FORM),
        _ => at(PAGE),
    }
}

fn kinds(calls: &[Value]) -> Vec<&str> {
    calls
        .iter()
        .map(|call| call["type"].as_str().expect("a type"))
        .collect()
}

#[tokio::test]
async fn a_script_fills_a_form_and_reads_the_next_page_in_one_call() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, service) = (setup.device.id, setup.browser.serve());
    let done = "https://example.com/done?q=illness";
    let (here, there) = (at(PAGE), at(done));
    let read = format!("url: {done}\n\nThanks. Order number 4711");
    let page = observation("page", "t1", done, "url: x\n\nThanks");
    let snapshot = || json!({ "type": "snapshot" });
    let source = r#"
        await page.open("https://example.com/form");
        await page.fill(await page.find({ role: "textbox", name: "name" }), "my illness");
        const city = await page.find({ role: "combobox" });
        console.log("city", city.value, city.expanded);
        await page.select(city, "Seoul");
        await page.click(await page.find({ name: "Send", exact: true }));
        await page.wait({ text: "Order number" });
        const [, order] = (await page.read()).match(/number (\d+)/);
        return { order: Number(order), at: await page.url() };
    "#;
    let exchange = [
        (json!({ "type": "resume", "url": PAGE }), here.as_str()),
        (snapshot(), FORM),
        (
            json!({ "type": "fill", "ref": "@e1", "text": "my illness" }),
            &here,
        ),
        (snapshot(), FORM),
        (
            json!({ "type": "select", "ref": "@e2", "value": "Seoul" }),
            &here,
        ),
        // It may have led elsewhere.
        (json!({ "type": "wait", "ms": 300 }), &here),
        (snapshot(), FORM),
        (json!({ "type": "click", "ref": "@e3" }), &here),
        (json!({ "type": "wait", "text": "Order number" }), &there),
        (json!({ "type": "read" }), &read),
        (check(), &there),
        (observe(false), &page),
    ];
    let answer = setup.browses(&service, &script(source), &exchange).await;
    assert_eq!(
        answer,
        Ok(format!(
            "The script finished after 10 calls.\n\n\
             Returned: {{\"order\":4711,\"at\":\"{done}\"}}\n\n\
             Console:\ncity Berlin false\n\n{page}"
        ))
    );
    service.idle().await;
    let screen = format!("{}:browser", setup.turn);
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, "/browser script"),
            entry(AI_SCREEN, 0, device, &screen),
            entry("result", 0, device, BROWSED),
        ],
        "one call, and neither its source nor an address"
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_script_repeats_over_pages_until_there_is_no_next_one() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    let mut number = 1;
    let url = |number: usize| format!("https://example.com/list?p={number}");
    let (answer, calls) = setup
        .plays(
            &service,
            r#"
            const names = [];
            await page.open("https://example.com/list?p=1");
            for (;;) {
                for (const link of await page.find_all({ role: "link", name: "item" }))
                    names.push(link.name);
                const next = await page.find({ role: "link", name: "Next" });
                if (!next) return names;
                await page.click(next);
            }
            "#,
            |action| {
                let page = {
                    let next = if number < 3 {
                        "- link \"Next\" [ref=e9]"
                    } else {
                        ""
                    };
                    format!(
                        "url: {}\n\n- link \"Item {number}a\" [ref=e1]\n\
                         - link \"Item {number}b\" [ref=e2]\n{next}",
                        url(number)
                    )
                };
                match action["type"].as_str() {
                    Some("snapshot") => page,
                    Some("observe") => observation("page", "t1", &url(number), &page),
                    Some("click") => {
                        // The answer still names the page the link was on.
                        number += 1;
                        at(&url(number - 1))
                    }
                    _ => at(&url(number)),
                }
            },
        )
        .await;
    assert!(
        answer
            .contains(r#"Returned: ["Item 1a","Item 1b","Item 2a","Item 2b","Item 3a","Item 3b"]"#),
        "{answer}"
    );
    let clicks = kinds(&calls).into_iter().filter(|kind| *kind == "click");
    assert_eq!(clicks.count(), 2);
    setup.harness.finish().await;
}

/// The old page counts as loaded until the next one arrives, so a wait for that
/// begins with the moment in which a browser lets a page come up.
#[tokio::test]
async fn waiting_for_a_page_to_load_after_a_click_is_no_look_at_the_old_one() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    let source = "await page.click((await page.find({ name: 'send later' })));\n\
                  await page.wait({ load: 'load' });\nreturn await page.title()";
    let (answer, calls) = setup.plays(&service, source, form).await;
    assert!(answer.contains(r#"Returned: "Form""#), "{answer}");
    let sent = [
        json!({ "type": "snapshot" }),
        json!({ "type": "click", "ref": "@e4" }),
        json!({ "type": "wait", "ms": 300 }),
        json!({ "type": "wait", "load": "load" }),
        check(),
        observe(false),
    ];
    assert_eq!(calls, sent);
    setup.harness.finish().await;
}

/// None is no error, but several are: a program must not click just any.
#[tokio::test]
async fn find_answers_one_element_none_or_an_error() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    let (answer, calls) = setup
        .plays(
            &service,
            r#"
            const tried = async (query) => {
                try { return (await page.find(query))?.ref ?? null } catch (e) { return e.message }
            };
            const found = [];
            for (const query of [
                { role: "link" }, { name: "Send", nth: 1 }, { name: "Send", nth: 2 },
                { text: "berlin" }, { name: "send" }, { css: "a" },
            ]) found.push(await tried(query));
            found.push((await page.find_all({ role: "button" })).length);
            try { await page.click(await page.find({ role: "link" })) }
            catch (e) { found.push(e.message) }
            return found;
            "#,
            form,
        )
        .await;
    let returned = answer
        .split_once("Returned: ")
        .and_then(|(_, rest)| serde_json::from_str::<Value>(rest).ok());
    assert_eq!(
        returned,
        Some(json!([
            null,
            "@e4",
            null,
            "@e2",
            "2 elements match: add exact, a longer name, or nth from 0, or use find_all",
            "nothing was sent: this is not how that call is written",
            2,
            "there is no element: find answers null where nothing matches",
        ])),
        "{answer}"
    );
    // It only looked, so the page is not shown.
    assert!(kinds(&calls).iter().all(|kind| *kind == "snapshot"));

    // The turn did not see those looks, and what it saw before is old now.
    conflicts(setup.execute(CLICK).await);
    setup.harness.finish().await;
}

/// An element may be on a later part of a long page.
#[tokio::test]
async fn find_reads_a_long_page_to_its_end() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    let (answer, calls) = setup
        .plays(
            &service,
            r#"return (await page.find({ name: "Pay" })).ref"#,
            |action| match action["offset"].as_u64() {
                None => format!("{FORM}\n[more: use offset 20400]"),
                Some(_) => "- button \"Pay\" [ref=e700]".to_owned(),
            },
        )
        .await;
    assert!(answer.ends_with(r#"Returned: "@e700""#), "{answer}");
    assert_eq!(
        calls,
        [
            json!({ "type": "snapshot" }),
            json!({ "type": "snapshot", "offset": 20_400 })
        ]
    );
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_failed_call_can_be_caught_and_else_ends_the_script() {
    const COVERED: &str = "error: that element is covered";
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    let covered = |action: &Value| match action["type"].as_str() {
        Some("click") => COVERED.to_owned(),
        _ => form(action),
    };
    let find = r#"const send = await page.find({ name: "Send", exact: true });"#;

    let caught = format!(
        "{find}\ntry {{ await page.click(send) }} catch (e) {{ console.log(e.message) }}\n\
         await page.find({{ role: 'textbox' }});\nreturn 'went on'"
    );
    let (answer, _) = setup.plays(&service, &caught, covered).await;
    assert!(
        answer.starts_with(
            "The script finished after 3 calls. Call 2 (click) failed: that element is covered. \
             It may still have had an effect: check before you repeat it.\n\n\
             Returned: \"went on\"\n\nConsole:\nthat element is covered. It may"
        ),
        "{answer}"
    );
    assert_eq!(setup.last_event().await.1, BROWSED);

    // One that nothing waits for ends it as well, before the next call.
    for (click, line) in [("await page.click(send);", 2), ("page.click(send);", 2)] {
        let uncaught = format!("{find}\n{click}\nawait page.fill('@e1', 'x')");
        let (answer, calls) = setup.plays(&service, &uncaught, covered).await;
        assert!(
            answer.starts_with(&format!(
                "error: the script did not finish. Call 2 (click) at line {line} failed: that \
                 element is covered. It may still have had an effect: check before you repeat \
                 it. Nothing was done before.\n\n{{"
            )),
            "{answer}"
        );
        assert_eq!(kinds(&calls), ["snapshot", "click", "observe"]);
        assert_eq!(setup.last_event().await.1, BROWSE_FAILED);
    }

    // The browser is gone before it answers: nobody knows.
    let task = setup.spawn(setup.turn, &script("await page.press('Enter')"));
    let asked = service_call(&service, setup.bot).await;
    asked.answer(&at(PAGE), false, &[]).await;
    drop(service_call(&service, setup.bot).await);
    let look = service_call(&service, setup.bot).await;
    look.answer(&form(&observe(false)), false, &[]).await;
    let answer = finished(task).await.expect("an answer");
    assert!(
        answer.contains("Call 1 (press) at line 1 failed: its outcome is unknown: it may have"),
        "{answer}"
    );
    setup.harness.finish().await;
}

/// Its process ends and the engine goes on.
#[tokio::test]
async fn a_script_without_end_or_measure_harms_only_itself() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    for (source, why) in [
        ("for (;;) {}", "3 seconds of computing time"),
        ("for (;;) await null", "3 seconds of computing time"),
        // One step of the interpreter takes long here.
        (
            "for (;;) new Array(1e6).fill(1.5)",
            "3 seconds of computing time",
        ),
        (
            "/(a+)+$/.test('a'.repeat(50) + 'b')",
            "3 seconds of computing time",
        ),
        (
            "const a = []; for (;;) a.push(new Array(1e5).fill(a.length))",
            "out of memory",
        ),
        ("let s = 'x'; for (;;) s += s", "too long"),
        ("const f = () => f() + 1; f()", "call stack"),
        ("await new Promise(() => {})", "waits for something"),
        ("for (;;) await page.url()", "made 100 calls"),
        ("let", "SyntaxError"),
    ] {
        let (answer, _) = setup.plays(&service, source, form).await;
        assert!(
            answer.starts_with("error: the script did not finish.") && answer.contains(why),
            "{source}: {answer}"
        );
        assert_eq!(setup.last_event().await.1, BROWSE_FAILED);
    }

    let much = "for (let i = 0; i < 1e4; i++) console.log('é'.repeat(100));\n\
                return 'é'.repeat(1e6)";
    let (answer, _) = setup.plays(&service, much, form).await;
    assert!(answer.len() < 25 * 1024, "{}", answer.len());
    assert_eq!(answer.matches("[the rest is left out]").count(), 2);
    setup.look(&service).await;
    setup.harness.finish().await;
}

/// The processes that run programs for this one.
fn programs() -> BTreeSet<u32> {
    let own = format!("PPid:\t{}\n", std::process::id());
    fs::read_dir("/proc")
        .expect("processes")
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter(|id: &u32| {
            let read = |name| fs::read(format!("/proc/{id}/{name}")).unwrap_or_default();
            read("cmdline").ends_with(WORKER)
                && String::from_utf8_lossy(&read("status")).contains(&own)
        })
        .collect()
}

/// Dropping the call is what a Stop does.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_stop_ends_the_process_of_a_script_at_once() {
    // In a process of its own, whose only program is that of this test.
    const CHILD: &str = "CROFFLE_TEST_SCRIPT_STOP";
    if std::env::var_os(CHILD).is_none() {
        let (_, module) = module_path!().split_once("::").expect("crate prefix");
        let name = format!("{module}::a_stop_ends_the_process_of_a_script_at_once");
        let output = tokio::process::Command::new(std::env::current_exe().expect("test binary"))
            .args([name.as_str(), "--exact", "--nocapture"])
            .env(CHILD, "1")
            .kill_on_drop(true)
            .output()
            .await
            .expect("run child test");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("test result: ok. 1 passed"),
            "child test failed:\n{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    let task = setup.spawn(
        setup.turn,
        &script("await page.read(); for (;;) await sleep(15000)"),
    );
    let call = service_call(&service, setup.bot).await;
    let running = programs();
    assert!(!running.is_empty());
    for id in &running {
        let Ok(environment) = fs::read(format!("/proc/{id}/environ")) else {
            continue;
        };
        assert_eq!(environment, b"", "nothing of the engine's environment");
    }
    call.answer("Hello", false, &[]).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    task.abort();
    let begun = std::time::Instant::now();
    while !programs().is_disjoint(&running) {
        assert!(begun.elapsed() < Duration::from_secs(12), "it still runs");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    service.idle().await;
    setup.harness.finish().await;
}

/// A cancelled turn sends nothing more, whatever the program catches.
#[tokio::test]
async fn a_script_ends_with_its_turn() {
    const AGAIN: &str = "for (;;) { try { await page.hover('@e1') } catch {} await sleep(200) }";
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve());
    setup.look(&service).await;
    let task = setup.spawn(setup.turn, &script(AGAIN));
    let call = service_call(&service, bot).await;
    setup.update(setup.turn, true, HOUR).await;
    call.answer(&at(PAGE), false, &[]).await;
    let answer = finished(task).await.expect("an answer");
    assert!(
        answer.starts_with("error: the script did not finish."),
        "{answer}"
    );
    service.idle().await;
    setup.harness.finish().await;
}

#[tokio::test]
async fn a_script_ends_at_its_time() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve());
    setup.look(&service).await;
    let task = setup.spawn(
        setup.turn,
        &script("await page.hover('@e1'); await sleep(15000)"),
    );
    let call = service_call(&service, bot).await;
    call.answer(&at(PAGE), false, &[]).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    pass(Duration::from_secs(66)).await;
    let look = service_call(&service, bot).await;
    look.answer(&form(&observe(false)), false, &[]).await;
    let answer = finished(task).await.expect("an answer");
    assert!(
        answer.starts_with(
            "error: the script did not finish. Its 65 seconds were over. Done before, do not \
             repeat it: hover."
        ),
        "{answer}"
    );
    setup.harness.finish().await;
}

/// Also when it is over again by the next call: the page may be another one.
#[tokio::test]
async fn a_script_ends_when_a_person_takes_control() {
    const CATCHES: &str = "for (const ref of ['@e1', '@e2']) {\n\
                           try { await page.click(ref) } catch {}\nawait sleep(1000) }\nreturn 1";
    for returned in [false, true] {
        let mut setup = Setup::start_in(ApprovalMode::Auto).await;
        let (bot, service) = (setup.bot, setup.browser.serve());
        // Whoever takes control protects the profile, for private turns only.
        setup.turn =
            super::super::manage_tools::caused(&setup, setup.session, &[bot], "user").await[0];
        let mut viewer = Viewer::open(&setup, Target::Default).await;
        setup.look(&service).await;
        let task = setup.spawn(setup.turn, &script(CATCHES));
        let call = service_call(&service, bot).await;
        viewer.send("take").await;
        setup.until_held(Target::Default, true).await;
        call.answer(&at(PAGE), false, &[]).await;
        viewer.answered("ok").await;
        if returned {
            viewer.ask("release").await;
        }
        let answer = finished(task).await.expect("an answer");
        assert!(
            answer.starts_with(
                "error: the script did not finish. The user took control, or the page was \
                 changed from elsewhere. Done before, do not repeat it: click."
            ) && answer.contains("take a snapshot"),
            "{answer}"
        );
        service.idle().await;
        assert_eq!(setup.last_event().await.1, BROWSE_FAILED);
        setup.harness.finish().await;
    }
}

#[tokio::test]
async fn a_script_is_refused_on_manual_and_ends_when_that_is_chosen() {
    let setup = Setup::start().await;
    let (device, service) = (setup.device.id, setup.browser.serve());
    let answer = setup.execute(&script("return 1")).await.expect("a reason");
    assert!(
        answer.starts_with("error: ") && answer.contains("one at a time"),
        "{answer}"
    );
    service.idle().await;
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, "/browser script"),
            entry("error", 0, device, "invalid"),
        ]
    );
    setup.harness.finish().await;

    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    setup.look(&service).await;
    let source = "await page.click('@e1'); try { await page.read() } catch {} return 1";
    let task = setup.spawn(setup.turn, &script(source));
    let call = service_call(&service, setup.bot).await;
    setup.store_approvals(setup.bot, &["computer"]).await;
    call.answer(&at(PAGE), false, &[]).await;
    let answer = finished(task).await.expect("an answer");
    assert!(
        answer.starts_with("error: ") && answer.contains("Computer use is now on Manual"),
        "{answer}"
    );
    service.idle().await;
    setup.harness.finish().await;
}

/// What was read before is not shown either once the access is gone.
#[tokio::test]
async fn a_script_ends_when_the_vault_is_locked_or_the_device_revoked() {
    const READS: &str = "const text = await page.read();\nconsole.log(text);\n\
                         try { await page.click('@e1') } catch {}\nthrow new Error(text)";
    for lock in [true, false] {
        let mut setup = Setup::start_in(ApprovalMode::Auto).await;
        let (bot, service) = (setup.bot, setup.browser.serve());
        setup.protect().await;
        setup.look(&service).await;
        let task = setup.spawn(setup.turn, &script(&format!("{READS} // {lock}")));
        let call = service_call(&service, bot).await;
        call.answer("my illness", false, &[]).await;
        let call = service_call(&service, bot).await;
        assert_eq!(call.action, json!({ "type": "click", "ref": "@e1" }));
        if lock {
            sqlx::query("UPDATE croffle.vault_control SET locked = true, epoch = epoch + 1")
                .execute(setup.pool())
                .await
                .expect("lock the Vault");
        } else {
            Auth::new(setup.pool().clone())
                .revoke(setup.device.id)
                .await
                .expect("revoke the turn's device");
        }
        call.answer(&at(PAGE), false, &[]).await;
        let answer = finished(task).await.expect("an answer");
        assert!(
            answer.contains("It threw at line 4: (not shown).")
                && answer.contains("Call 2 (click) failed: its outcome is unknown")
                && answer.ends_with("Access ended meanwhile, so what it read is not shown."),
            "{answer}"
        );
        assert!(!answer.contains("illness") && !answer.contains("example.com"));
        service.idle().await;
        setup.harness.finish().await;
    }
}

/// Another turn of the chat may have moved on in the same tab.
#[tokio::test]
async fn a_script_ends_when_another_turn_acts() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (bot, service) = (setup.bot, setup.browser.serve());
    let beside = setup.parallel().await;
    setup.look(&service).await;
    let source = "await page.click('@e1'); await sleep(1500); await page.press('Enter')";
    let task = setup.spawn(setup.turn, &script(source));
    let call = service_call(&service, bot).await;
    call.answer(&at(PAGE), false, &[]).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    setup.looks_in(&service, beside).await;
    let look = service_call(&service, bot).await;
    assert_eq!(look.action, observe(false));
    look.answer(&form(&observe(false)), false, &[]).await;
    let answer = finished(task).await.expect("an answer");
    assert!(answer.contains("changed from elsewhere"), "{answer}");
    setup.harness.finish().await;
}

/// The program is told that the page changed before a key, a text, or a ref
/// from before can meet it.
#[tokio::test]
async fn nothing_is_sent_to_a_page_that_the_script_does_not_know() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    let next = "https://example.com/pay";
    let mut opened = false;
    let mut pay = |action: &Value| {
        let url = if opened { next } else { PAGE };
        match action["type"].as_str() {
            Some("click") => opened = true,
            Some("snapshot") => return FORM.replace(PAGE, url),
            Some("observe") => return observation("page", "t1", url, FORM),
            _ => {}
        }
        at(url)
    };
    let source = r#"
        const send = await page.find({ name: "Send", exact: true });
        const tried = async (act) => { try { await act(); return "sent" } catch { return "refused" } };
        await page.click(send);
        return [
            await tried(() => page.press("Enter")),
            await tried(() => page.type("x")),
            await tried(() => page.fill(send, "x")),
            await page.url(),
            await tried(() => page.press("Tab")),
            await tried(() => page.hover(send)),
            await tried(async () => page.hover(await page.find({ role: "textbox" }))),
        ];
    "#;
    let (answer, calls) = setup.plays(&service, source, &mut pay).await;
    assert!(
        answer.contains(&format!(
            r#"Returned: ["refused","refused","refused","{next}","sent","refused","sent"]"#
        )),
        "{answer}"
    );
    let acts = kinds(&calls).into_iter();
    let acts: Vec<_> = acts
        .filter(|kind| !matches!(*kind, "wait" | "snapshot" | "observe"))
        .collect();
    assert_eq!(acts, ["click", "press", "hover"]);

    // A key would answer the dialog.
    let mut asks = landed("t1", PAGE);
    asks["note"] = "a dialog is open".into();
    let dialog = |action: &Value| match action["type"].as_str() {
        Some("click") => asks.to_string(),
        _ => form(action),
    };
    let source = "await page.click((await page.find_all({ name: 'Send' }))[0]);\n\
                  try { await page.press('Enter') } catch {}";
    let (answer, calls) = setup.plays(&service, source, dialog).await;
    assert!(answer.contains("A dialog is open: answer it"), "{answer}");
    assert_eq!(kinds(&calls), ["snapshot", "click", "observe"]);
    setup.harness.finish().await;
}

/// A program sees no more than the bot: neither a password the browser masks
/// nor the engine's private part of a snapshot, and it leaves none to sign in
/// with.
#[tokio::test]
async fn a_script_sees_what_the_bot_would_see() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let service = setup.browser.serve();
    setup.turn =
        super::super::manage_tools::caused(&setup, setup.session, &[setup.bot], "user").await[0];
    let binding = "0123456789abcdef0123456789abcdef";
    let private = json!({
        "binding": binding, "origin": "https://example.com", "targets": [],
        "direct": [{ "target": "@fill:1", "type": "password" }],
    });
    let shown = format!("url: {PAGE}\n\n- textbox \"Password\" [ref=e1]: ••••••");
    let snapshot = format!("Croffle-private-form/1 {private}\n{shown}");
    let source = "const { value } = await page.find({ name: 'Password' });\n\
                  return [value, await page.snapshot()]";
    let (answer, _) = setup.plays(&service, source, |_| snapshot.clone()).await;
    assert!(
        answer.contains(r#"Returned: ["••••••","#) && !answer.contains(binding),
        "{answer}"
    );
    let request = json!({
        "op": "request", "origin": "https://example.com", "title": "Sign in",
        "fields": [{ "id": "p", "label": "P", "kind": "password", "target": "@fill:1" }],
    });
    let refused = setup.execute(&format!("/secrets {request}")).await;
    assert_eq!(refused, Err(Fault::Conflict));

    // The rules for what a bot may send hold for what a program makes up.
    let key = fake_credential();
    let (start, end) = key.split_at(6);
    let source = format!(
        "const tried = async (act) => {{ try {{ await act(); return 1 }} catch {{ return 0 }} }};\n\
         await page.find({{ role: 'textbox' }});\n\
         return [await tried(() => page.fill('@e1', '{start}' + '{end}')),\n\
         await tried(() => page.open('file:///etc/passwd')),\n\
         await tried(() => page.open('javascript:1'))]"
    );
    let (answer, calls) = setup.plays(&service, &source, form).await;
    assert!(answer.contains("Returned: [0,0,0]"), "{answer}");
    assert_eq!(kinds(&calls), ["snapshot"]);
    setup.harness.finish().await;
}
