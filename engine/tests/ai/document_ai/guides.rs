//! The guides built into the engine, end to end with the fake vendor CLIs: a
//! turn gets one when it asks for it, and what every turn gets stays small and
//! the same, whatever was read before.

use serde_json::{Value, json};

use super::{Env, answer, entry, skill, tool_log};
use crate::fakes::TOKEN_A;

/// Most bytes of guidance and tool description every app turn may carry; the
/// exact requests of the actions belong in the guides.
const BUDGET: usize = 12 * 1024;

/// The guidance and the tool description the CLI last got. Codex gets the tool
/// only as it starts a thread.
fn offered(env: &Env, provider: &str) -> (String, String) {
    let last = |name: &str| -> Value {
        let lines = env.fakes.lines(&format!("{name}-{provider}-alpha"));
        serde_json::from_str(lines.last().expect("a record")).expect("JSON record")
    };
    let (guidance, tool) = if provider == "codex" {
        let turn = last("turn");
        let guidance = &turn["params"]["additionalContext"]["croffle-memory-skill"]["value"];
        let tool = last("start")["params"]["dynamicTools"][0].clone();
        (guidance.as_str().expect("guidance").to_owned(), tool)
    } else {
        let tools = last("mcp")["response"]["response"]["mcp_response"]["result"]["tools"].clone();
        (env.fakes.record("skill-claude-alpha"), tools[0].clone())
    };
    let description = tool["description"].as_str().expect("description");
    (guidance, description.to_owned())
}

async fn a_guide_comes_only_on_demand(provider: &str) {
    let env = Env::start(provider).await;
    let (_, bravo_session) = env.bot("Bravo", provider).await;
    env.say(env.session, "hello").await;
    let before = offered(&env, provider);
    let bytes = before.0.len() + before.1.len();
    assert!(bytes <= BUDGET, "{bytes} bytes in every turn");

    env.fakes.plan(provider, TOKEN_A, "tools");
    env.fakes
        .actions(&[skill(json!({"op": "read", "name": "schedule"}))]);
    let turn = env.say(env.session, "remind me tomorrow").await;
    assert_eq!(
        tool_log(&turn),
        [entry("ai_tool", "/skill read"), entry("result", "ok")]
    );
    let guide = answer(&env.answers(provider)[0]);
    assert_eq!(guide["name"], "schedule");
    assert!(
        guide["content"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );

    // Neither the resumed session nor another bot's new one carries it along.
    env.fakes.plan(provider, TOKEN_A, "reply");
    for (session, text) in [(env.session, "thanks"), (bravo_session, "hi bravo")] {
        env.say(session, text).await;
        assert_eq!(env.prompt(provider), text);
        assert_eq!(offered(&env, provider), before);
    }
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guide_comes_only_on_demand_to_codex() {
    a_guide_comes_only_on_demand("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guide_comes_only_on_demand_to_claude() {
    a_guide_comes_only_on_demand("claude").await;
}
