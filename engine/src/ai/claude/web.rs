//! Claude Code runs its web tools itself. A completed assistant block names
//! the call; a later user block carries its result. Only the structured CLI
//! output beside that block supplies search links, never the text it read.

use std::collections::HashMap;

use serde_json::Value;

use super::Turn;
use crate::Fault;

/// Most calls remembered of one run: more than the turn's limit on tool calls
/// (`chat::runaway`) lets it make, which ends such a turn first.
const MAX_KEPT: usize = 2048;

#[derive(Default)]
pub(super) struct Web {
    // Keep the id after completion: a repeated pair is still just one call.
    calls: HashMap<String, Option<Call>>,
}

enum Call {
    Search(Option<String>),
    Read(Option<String>),
}

fn web_tool(block: &Value) -> bool {
    block["type"] == "tool_use" && matches!(block["name"].as_str(), Some("WebSearch" | "WebFetch"))
}

impl Web {
    pub(super) async fn observe(&mut self, frame: &Value, turn: &Turn<'_>) -> Result<(), Fault> {
        if !frame["parent_tool_use_id"].is_null()
            || !frame["agent_id"].is_null()
            || frame["isReplay"] == true
            || frame["origin"]["kind"] == "human"
        {
            return Ok(());
        }
        if frame["type"] == "stream_event" {
            let event = &frame["event"];
            if event["type"] == "content_block_start" && web_tool(&event["content_block"]) {
                // Suppress retries even if the stream breaks before the
                // completed block. Do not assemble partial JSON input.
                turn.web_started();
            }
            return Ok(());
        }
        let Some(blocks) = frame["message"]["content"].as_array() else {
            return Ok(());
        };
        match frame["type"].as_str() {
            Some("assistant") if frame["error"].is_null() => {
                for block in blocks.iter().filter(|b| web_tool(b)) {
                    turn.web_started();
                    self.remember(block)?;
                }
            }
            Some("user") => {
                // tool_use_result belongs to the frame, not a block. Never
                // attribute one result's links or status to another call.
                let output = if blocks.len() == 1 {
                    &frame["tool_use_result"]
                } else {
                    &Value::Null
                };
                for block in blocks {
                    if block["type"] == "tool_result"
                        && let Some(id) = block["tool_use_id"].as_str()
                        && let Some(call) = self.calls.get_mut(id).and_then(Option::take)
                    {
                        call.report(turn, output, block["is_error"] == true).await?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn remember(&mut self, block: &Value) -> Result<(), Fault> {
        let Some(id) = block["id"].as_str().filter(|id| !id.is_empty()) else {
            return Ok(());
        };
        if self.calls.contains_key(id) {
            return Ok(());
        }
        // Bound even a stream that never returns any results (so never
        // reaches the shared tool-call limit). Never retain a whole block.
        if self.calls.len() >= MAX_KEPT || id.len() > 256 {
            return Err(Fault::Unavailable);
        }
        let input = |key: &str| {
            block["input"][key]
                .as_str()
                .filter(|s| s.len() <= 8192)
                .map(str::to_owned)
        };
        let call = if block["name"] == "WebSearch" {
            Call::Search(input("query"))
        } else {
            Call::Read(input("url"))
        };
        self.calls.insert(id.to_owned(), Some(call));
        Ok(())
    }
}

impl Call {
    async fn report(self, turn: &Turn<'_>, output: &Value, failed: bool) -> Result<(), Fault> {
        match self {
            Self::Search(query) => {
                // Results mix prose with groups of {title, url} hits.
                let urls = output["results"]
                    .as_array()
                    .filter(|_| !failed)
                    .into_iter()
                    .flatten()
                    .flat_map(|hit| {
                        std::iter::once(hit).chain(hit["content"].as_array().into_iter().flatten())
                    })
                    .filter_map(|link| link["url"].as_str());
                turn.web_step("search", query.as_deref(), urls, failed)
                    .await
            }
            Self::Read(url) => {
                let failed = failed
                    || output["code"]
                        .as_u64()
                        .is_some_and(|code| !(200..300).contains(&code));
                let target = url.as_deref().or_else(|| output["url"].as_str());
                turn.web_step("read", None, target.into_iter(), failed)
                    .await
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{IDLE, Piece};
    use serde_json::json;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn pairs_parallel_calls_once_without_reporting_replays_or_tool_prose() {
        let (tx, mut rx) = mpsc::channel(8);
        let mut turn = Turn::new("hi", "", None, &tx, IDLE);
        turn.web = true;
        let mut web = Web::default();
        let calls = json!({"type":"assistant","message":{"role":"assistant","content":[
            {"type":"tool_use","id":"s","name":"WebSearch","input":{"query":"seasons"}},
            {"type":"tool_use","id":"e","name":"WebSearch","input":{"query":"rain"}},
            {"type":"tool_use","id":"f","name":"WebFetch","input":{
                "url":"https://example.org/path","prompt":"ignored"}}
        ]}});
        let mut nested = calls.clone();
        nested["parent_tool_use_id"] = "outer".into();
        web.observe(&nested, &turn).await.expect("nested");
        assert!(!turn.acted());
        web.observe(&calls, &turn).await.expect("calls");
        assert!(turn.acted());
        let result = |id: &str| {
            json!({"type":"user","message":{"role":"user","content":[{
                "type":"tool_result","tool_use_id":id,"content":"https://example.net/fake"
            }]},"tool_use_result":{"results":["ignored",{"tool_use_id":"inner","content":[
                {"title":"ignored","url":"https://example.com/a"},
                {"url":"https://example.com/b"}
            ]}]}})
        };
        let mut replay = result("s");
        replay["isReplay"] = true.into();
        web.observe(&replay, &turn).await.expect("replay");
        let mut child = result("s");
        child["agent_id"] = "child".into();
        web.observe(&child, &turn).await.expect("nested result");
        web.observe(&result("unknown"), &turn).await.expect("other");
        let mut fetch = result("f");
        fetch["tool_use_result"] = json!({"code":404,"result":"ignored"});
        web.observe(&fetch, &turn).await.expect("fetch");
        web.observe(&result("s"), &turn).await.expect("search");
        let mut error = result("e");
        error["message"]["content"][0]["is_error"] = true.into();
        web.observe(&error, &turn).await.expect("failed search");
        web.observe(&calls, &turn).await.expect("duplicate");
        web.observe(&result("s"), &turn).await.expect("duplicate");
        for (expected, error) in [
            (r#"/web read {"sources":["example.org"]}"#, true),
            (
                r#"/web search {"query":"seasons","sources":["example.com"]}"#,
                false,
            ),
            (r#"/web search {"query":"rain"}"#, true),
        ] {
            let Piece::Web { label, failed } = rx.try_recv().expect("step") else {
                panic!("web step expected")
            };
            assert_eq!(label, expected);
            assert_eq!(failed, error);
        }
        assert!(rx.try_recv().is_err());
    }
}
