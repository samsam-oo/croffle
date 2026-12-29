//! What the agent is told about `/manage`: [`GUIDE`], the whole reference,
//! which it reads when it needs it. In an app chat, direct or group, the
//! memory skill (`memory.md`) says what it is for and sends the agent there; a
//! channel turn gets no memory skill, so the tool's description does.

/// The built-in skill `manage`: every operation `dispatch` knows, with
/// examples. It holds no data of the engine, so reading it needs no approval.
pub(crate) const GUIDE: &str = include_str!("guide.md");

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::GUIDE;
    use crate::ai::tools::manage::dispatch::Plan;
    use crate::channels::registry::Config;

    /// The guide's whole requests, with IDs filled in, are ones the engine
    /// takes, ask the user for the right secrets, and name only settings a
    /// channel has.
    #[test]
    fn the_examples_are_requests_the_engine_takes() {
        let mut asked = Vec::new();
        for line in GUIDE.lines() {
            let Some(example) = line.trim_start().strip_prefix("/manage {") else {
                continue;
            };
            let example = ["<bot id>", "<node id>", "<revision>"]
                .iter()
                .fold(format!("{{{example}"), |text, id| text.replace(id, "1"));
            let request: Value = serde_json::from_str(&example).expect("a JSON request");
            let config = &request["body"]["config"];
            if !config.is_null() {
                let config: Config = serde_json::from_value(config.clone()).expect("settings");
                if !config.provider.is_empty() {
                    config.rules.validate(&config.provider).expect("rules");
                }
            }
            let Ok(plan) = Plan::parse(request) else {
                panic!("refused: {example}");
            };
            let review = plan.review();
            asked.push(review["fields"].as_array().expect("fields").len());
        }
        // Two MCP servers, Discord, Slack, a change, and two webhooks.
        assert_eq!(asked, [0, 0, 1, 2, 0, 1, 1]);
    }
}
