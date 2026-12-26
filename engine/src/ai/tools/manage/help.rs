//! What the agent is told about `/manage`. In an app chat, direct or group,
//! the memory skill (`memory.md`) says what it is for and sends the agent to
//! [`GUIDE`], the whole reference, which it reads when it needs it. A channel
//! turn gets no memory skill; the tool's description there sends the agent to
//! [`HELP`]: the only two requests [`super::execute_channel`] takes.

/// The built-in skill `channel-setup`: how the agent sets up an MCP server
/// from Discord or Slack. Like [`GUIDE`] it holds no data of the engine and
/// allows nothing.
pub(crate) const HELP: &str = "/manage <JSON object> here only connects a remote MCP server, such \
as Notion's, to you: only when the current message asks for that, and only while the user has \
turned on Manage croffle for this bot (in the croffle app, Settings > Bot settings > this bot > \
Access). It takes exactly these two requests, without any other field. \
{\"op\":\"change_mcp\",\"body\":{\"op\":\"add\",\"name\":\"Notion\",\
\"url\":\"https://mcp.notion.com/mcp\"}} adds a server for you alone and answers its id. url is the \
service's official public https address, without a query: use the one the person gave or the one \
you are sure the service publishes, never a guess. \
{\"op\":\"change_mcp_oauth\",\"body\":{\"op\":\"start\",\"id\":\"<id>\"}} starts the sign-in of a \
server from /mcp list. Do it in this order: /mcp list, and add the server only if it is not there; \
then /mcp tools with a query for it: tools mean that it works; unauthorized means that it needs a \
sign-in, so start that. An add waits only where the user left MCP setup on Manual, and a sign-in \
always waits, until someone opens the request in the croffle app on a paired device; croffle \
itself says so in this conversation. \
The start then keeps waiting, about 11 minutes at most, while the person signs in: never ask \
anyone to write here afterwards. {\"status\":\"connected\"} means that the sign-in is done: go on \
at once, in this same answer, with /mcp tools and what the message asked for, but look first \
before you repeat an earlier /mcp call that may have changed something. If the start answers \
unavailable, the sign-in failed or took too long; conflict, it was cancelled or replaced; invalid, \
the server is not or no longer yours. After any error say so, and start another only when a new \
message asks for it. You never get the link, so do not offer or make one. Say that a server is \
connected only once /mcp tools answered. forbidden means that Manage croffle is off or \
that the request was denied, and nothing was done: say so, name that setting, and do not repeat it \
or try another way. conflict on an add means that the name is taken, maybe by a server that is not \
for you: the user can give you access to it in the app under Settings > MCP servers; do not add it \
again under another name. After unavailable on an add it may have happened: look at /mcp list \
first. Never ask for or accept a password, token, key, or code here. A server that needs a key, one \
on a computer, and every other change of croffle are only possible in the croffle app: say so.";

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
