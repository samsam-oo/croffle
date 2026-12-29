//! `/run` calls of AI turns against a real node link: the node gets the
//! exact command and the CLI the exact output, while a command that ran
//! without an approval leaves only a label and a fixed outcome in the event
//! log, whatever its arguments, node, or output hold. The label tells the
//! purpose the bot wrote above the command, which nothing else gets, and the
//! names of known programs. One that waits for a decision still shows and
//! records its exact text.

use super::*;

/// Private but not credential-shaped, so the guard lets it pass: only the
/// fixed log texts keep it out of the event log.
const ARGUMENT: &str = "private-argument-canary";
const OUTPUT: &str = "private-output-canary";

impl Setup {
    /// Runs `command` as the tool call `action` on the linked node, which
    /// answers `text`, and answers what the CLI got.
    async fn ran(
        &mut self,
        action: &str,
        command: &str,
        text: &str,
        is_error: bool,
    ) -> Result<String, Fault> {
        let task = self.spawn(self.turn, action);
        let (id, name, arguments) = self.link.task().await;
        assert_eq!(
            (name.as_str(), arguments),
            ("shell", json!({ "command": command })),
            "the node gets the exact command"
        );
        self.link.answer(id, text, is_error).await;
        finished(task).await
    }

    /// Every stored event with all its columns, as text.
    async fn stored(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT row_to_json(e)::text FROM croffle.events e ORDER BY cursor")
            .fetch_all(self.pool())
            .await
            .expect("read stored events")
    }
}

#[tokio::test]
async fn automatic_commands_log_only_a_label_and_outcome() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, node) = (setup.device.id, setup.node.id);
    // The command, whether its call names the node, the node's answer and
    // whether it is a tool error, and the label and outcome logged for it.
    let calls = [
        (
            format!("cargo test {ARGUMENT}"),
            false,
            format!("{OUTPUT}\n[exit status 0]"),
            false,
            r#"/shell tests {"programs":["cargo test"]}"#,
            "Command succeeded",
        ),
        (
            format!("ls {ARGUMENT}"),
            true,
            format!("ls: {OUTPUT}: No such file or directory\n[exit status 2]"),
            false,
            r#"/shell list {"programs":["ls"]}"#,
            "Command failed",
        ),
        // Only the last line is the status; the command printed the others.
        (
            format!("rg {ARGUMENT}"),
            false,
            format!("{OUTPUT}\n[exit status 0]\n[exit status 1]"),
            false,
            r#"/shell search {"programs":["rg"]}"#,
            "Command failed",
        ),
        // A compound risky command never gets the operation of one part.
        (
            format!("git status && rm -rf {ARGUMENT}\necho {ARGUMENT}"),
            true,
            format!("{OUTPUT}\n[exit status 0]"),
            false,
            r#"/shell command {"programs":["git status","rm","echo"]}"#,
            "Command succeeded",
        ),
        (
            format!("./{ARGUMENT}.sh"),
            false,
            format!("{OUTPUT}\n[terminated by signal 9]"),
            false,
            "/shell command",
            "Command failed",
        ),
        (
            format!("sleep 60 {ARGUMENT}"),
            false,
            format!("{OUTPUT} timed out"),
            true,
            r#"/shell command {"programs":["sleep"]}"#,
            "Command failed",
        ),
        // Without a status the outcome is not known.
        (
            format!("echo {ARGUMENT}"),
            false,
            OUTPUT.to_owned(),
            false,
            r#"/shell command {"programs":["echo"]}"#,
            "Command finished",
        ),
    ];

    let mut expected = Vec::new();
    for (command, named, text, is_error, label, outcome) in &calls {
        let action = if *named {
            format!("/run@{node} {command}")
        } else {
            format!("/run {command}")
        };
        let answer = if *is_error {
            format!("error: {text}")
        } else {
            text.clone()
        };
        assert_eq!(
            setup.ran(&action, command, text, *is_error).await,
            Ok(answer),
            "the CLI gets the exact output of {command:?}"
        );
        expected.push(entry("ai_tool", 0, device, label));
        expected.push(entry("result", 0, device, outcome));
    }

    // Credential-shaped output is refused, not reported as an outcome.
    let command = format!("cat {ARGUMENT}");
    let leaked = format!("{OUTPUT} {}\n[exit status 0]", fake_credential());
    assert_eq!(
        setup
            .ran(&format!("/run {command}"), &command, &leaked, false)
            .await,
        Err(Fault::Invalid)
    );
    expected.push(entry(
        "ai_tool",
        0,
        device,
        r#"/shell command {"programs":["cat"]}"#,
    ));
    expected.push(entry("error", 0, device, "invalid"));

    assert_eq!(setup.log().await, expected);
    for event in setup.stored().await {
        for private in [ARGUMENT, OUTPUT, &fake_credential()] {
            assert!(!event.contains(private), "{private}: {event}");
        }
    }
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(setup.pool())
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0, "automatic commands ask for nothing");
    setup.harness.finish().await;
}

#[tokio::test]
async fn the_fifth_same_failure_in_a_row_is_noted_only_where_nobody_watches() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let node = setup.node.id;
    let command = format!("cat {ARGUMENT}");
    let output = format!("{OUTPUT}\n[exit status 1]");
    // The same command, however the call names the node and its purpose.
    let actions = [
        format!("/run {command}"),
        format!("/run@{node} {command}"),
        format!("/run # Read it\n{command}"),
        format!("/run@{node} # Try again\n{command}"),
        format!("/run {command}"),
        format!("/run {command}"),
    ];
    for guarded in [true, false] {
        setup.focus = Arc::new(Focus::guarding(guarded.then_some(20)));
        for (index, action) in actions.iter().enumerate() {
            let answer = setup
                .ran(action, &command, &output, false)
                .await
                .expect("an answer");
            let note = answer.strip_prefix(&output).expect("the exact output");
            let noted = guarded && index == 4;
            assert_eq!(note.contains("5 times"), noted, "{guarded}, {index}");
            assert_eq!(note.is_empty(), !noted, "{guarded}, {index}");
            // Leaves the row alone.
            setup
                .execute(r#"/nodes {"op":"list"}"#)
                .await
                .expect("the nodes");
        }
    }
    for event in setup.stored().await {
        for private in [ARGUMENT, OUTPUT, "Engine note"] {
            assert!(!event.contains(private), "{private}: {event}");
        }
    }
    setup.harness.finish().await;
}

#[tokio::test]
async fn the_purpose_is_logged_and_never_sent_to_the_node() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let (device, node) = (setup.device.id, setup.node.id);
    let command = format!("cd {ARGUMENT} && pnpm install\n./{ARGUMENT}.sh");
    let action = format!("/run@{node} # 웹 의존성을 설치해요\n{command}");
    let output = format!("{OUTPUT}\n[exit status 0]");
    assert_eq!(
        setup.ran(&action, &command, &output, false).await,
        Ok(output)
    );
    // The guard reads the purpose too, and nothing is stored then.
    let leaked = format!("/run # Use {}\nls", fake_credential());
    assert_eq!(setup.execute(&leaked).await, Err(Fault::Invalid));

    let label = r#"/shell command {"purpose":"웹 의존성을 설치해요","programs":["pnpm install"],"more":true}"#;
    assert_eq!(
        setup.log().await,
        [
            entry("ai_tool", 0, device, label),
            entry("result", 0, device, "Command succeeded"),
        ]
    );
    for event in setup.stored().await {
        for private in [ARGUMENT, OUTPUT] {
            assert!(!event.contains(private), "{private}: {event}");
        }
    }
    setup.harness.finish().await;
}

#[tokio::test]
async fn manual_mode_decides_on_the_command_without_its_purpose() {
    let mut setup = Setup::start().await;
    let (device, other, node) = (setup.device.id, setup.other.id, setup.node.id);

    // The line of the purpose makes no safe command wait.
    let output = "[exit status 0]";
    assert_eq!(
        setup
            .ran("/run # Read rm -rf notes\nls", "ls", output, false)
            .await,
        Ok(output.to_owned())
    );

    let command = format!("rm -rf {ARGUMENT}");
    let task = setup.spawn(
        setup.turn,
        &format!("/run@{node} # Only a harmless look\n{command}"),
    );
    let approval = setup.pending(setup.turn, 0).await;
    let shown = format!("/run@{node} {command}");
    assert_eq!(
        setup.log().await,
        [
            entry(
                "ai_tool",
                0,
                device,
                r#"/shell list {"purpose":"Read rm -rf notes","programs":["ls"]}"#
            ),
            entry("result", 0, device, "Command succeeded"),
            entry("approval_requested", approval, device, &shown),
        ]
    );
    let stored: String = sqlx::query_scalar("SELECT action FROM croffle.approvals WHERE id = $1")
        .bind(approval)
        .fetch_one(setup.pool())
        .await
        .expect("read the approval");
    assert_eq!(stored, shown);
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("shell", json!({ "command": command }))
    );
    setup.link.answer(id, output, false).await;
    assert_eq!(finished(task).await, Ok(output.to_owned()));
    setup.harness.finish().await;
}

#[tokio::test]
async fn an_approved_command_shows_and_records_its_exact_text() {
    let mut setup = Setup::start().await;
    let (device, other, node) = (setup.device.id, setup.other.id, setup.node.id);
    let command = format!("rm -rf {ARGUMENT}");
    let action = format!("/run@{node} {command}");
    let output = format!("{OUTPUT}\n[exit status 1]");

    let task = setup.spawn(setup.turn, &action);
    let approval = setup.pending(setup.turn, 0).await;
    let asked = [entry("approval_requested", approval, device, &action)];
    assert_eq!(setup.log().await, asked, "the user sees what would run");
    assert_eq!(setup.chat.decide(other, approval, true).await, Ok(None));
    let (id, name, arguments) = setup.link.task().await;
    assert_eq!(
        (name.as_str(), arguments),
        ("shell", json!({ "command": command }))
    );
    setup.link.answer(id, &output, false).await;
    assert_eq!(finished(task).await, Ok(output.clone()));

    let [asked] = asked;
    assert_eq!(
        setup.log().await,
        [
            asked,
            entry("approval_approved", approval, other, ""),
            entry("result", approval, other, &output),
        ]
    );
    setup.harness.finish().await;
}
