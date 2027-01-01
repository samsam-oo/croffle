use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::{Action, Agent, CRASH, IDLE, INVALID, PACKAGE, Result, VERSION};

#[derive(Default)]
struct Tool {
    title: String,
    completed: bool,
    reported_diff: bool,
}

impl Agent {
    async fn request(&mut self, id: u64, method: &str, params: Value) -> Result<Value> {
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        loop {
            let frame = self.receive().await?;
            if frame.get("method").is_none() {
                return response(frame, id);
            }
            self.unsupported(&frame).await?;
        }
    }
    async fn unsupported(&mut self, frame: &Value) -> Result<()> {
        if let Some(id) = frame.get("id") {
            self.send(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}})).await?;
        }
        Ok(())
    }
    pub(super) async fn open(&mut self, cwd: &Path) -> Result<()> {
        let init=self.request(1,"initialize",json!({"protocolVersion":1,"clientCapabilities":{"elicitation":{"form":{}}},"clientInfo":{"name":"croffle","version":env!("CARGO_PKG_VERSION")}})).await?;
        if init["protocolVersion"] != 1
            || init["agentInfo"]["name"] != PACKAGE
            || init["agentInfo"]["version"] != VERSION
        {
            return Err("adapter_version");
        }
        let session=self.request(2,"session/new",json!({"cwd":cwd.to_str().ok_or("invalid_folder")?,"mcpServers":[],"_meta":{"claudeCode":{"options":{"settingSources":[],"strictMcpConfig":true,"allowDangerouslySkipPermissions":false}}}})).await?;
        self.session = session["sessionId"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 512)
            .ok_or(INVALID)?
            .to_owned();
        if session["modes"]["currentModeId"]
            .as_str()
            .is_some_and(|s| s != "default")
        {
            self.request(
                3,
                "session/set_mode",
                json!({"sessionId":self.session,"modeId":"default"}),
            )
            .await?;
        }
        Ok(())
    }
    pub(super) async fn run(
        &mut self,
        mut task: String,
        commands: &mut mpsc::Receiver<Action>,
    ) -> Result<()> {
        for id in 4u64.. {
            // A leading slash is an adapter command (including /plugin), never a worker instruction.
            self.send(json!({"jsonrpc":"2.0","id":id,"method":"session/prompt","params":{"sessionId":self.session,"prompt":[{"type":"text","text":format!("Coding task. Ask via AskUserQuestion when needed.\n{task}")}]}})).await?;
            let mut message = String::new();
            let mut tools = HashMap::new();
            let mut plan = Vec::new();
            loop {
                let mut frame = timeout(IDLE, self.receive())
                    .await
                    .map_err(|_| "adapter_timeout")??;
                let Some(method) = frame["method"].as_str() else {
                    match response(frame, id)?["stopReason"].as_str() {
                        Some("end_turn") => break,
                        Some("cancelled") => return Err("cancelled"),
                        _ => return Err("prompt_incomplete"),
                    }
                };
                let p = &frame["params"];
                if p["sessionId"] != self.session {
                    self.unsupported(&frame).await?;
                    continue;
                }
                match method {
                    "session/update" if frame.get("id").is_none() => {
                        let update = &p["update"];
                        match update["sessionUpdate"].as_str() {
                            Some("agent_message_chunk") => {
                                if let Some(chunk) = update["content"]["text"].as_str() {
                                    if message.len() + chunk.len() > 1024 * 1024 {
                                        return Err("output_limit");
                                    }
                                    message.push_str(chunk);
                                }
                            }
                            Some("tool_call" | "tool_call_update") => {
                                if !message.is_empty() {
                                    self.event("message", &message).await?;
                                    message.clear();
                                }
                                self.tool(update, &mut tools).await?;
                            }
                            Some("plan") => {
                                if let Some(Value::Array(entries)) =
                                    frame.pointer_mut("/params/update/entries")
                                {
                                    entries.truncate(64);
                                    for (index, entry) in entries.iter().enumerate() {
                                        if plan.get(index) == Some(entry) {
                                            continue;
                                        }
                                        if let Some(text) = entry["content"].as_str() {
                                            if let Some(status) = entry["status"].as_str() {
                                                self.event("step", &format!("{status}: {text}"))
                                                    .await?;
                                            } else {
                                                self.event("step", text).await?;
                                            }
                                        }
                                    }
                                    plan = std::mem::take(entries);
                                }
                            }
                            _ => {}
                        }
                    }
                    "session/request_permission" | "elicitation/create"
                        if !frame["id"].is_null() =>
                    {
                        let result = if method == "session/request_permission" {
                            self.permission(p, commands).await?
                        } else {
                            self.elicit(p, commands).await?
                        };
                        self.send(json!({"jsonrpc":"2.0","id":frame["id"],"result":result}))
                            .await?;
                    }
                    _ => self.unsupported(&frame).await?,
                }
            }
            self.event("done", &message).await?;
            match timeout(IDLE, commands.recv()).await {
                Ok(Some(Action::Instruct { text })) => task = text,
                Err(_) | Ok(None) => return Ok(()),
                _ => return Err(INVALID),
            }
        }
        Ok(())
    }
    async fn tool(&self, u: &Value, tools: &mut HashMap<String, Tool>) -> Result<()> {
        // The pinned adapter streams partial arguments (including proposed
        // edits) before authorization, then emits the actual patch separately.
        if u["sessionUpdate"] == "tool_call_update"
            && u.get("rawInput").is_some()
            && u.get("status").is_none()
        {
            return Ok(());
        }
        let id = u["toolCallId"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 512)
            .ok_or(INVALID)?;
        let tool = if let Some(tool) = tools.get_mut(id) {
            tool
        } else {
            if tools.len() >= 4096 {
                return Err("output_limit");
            }
            tools.entry(id.to_owned()).or_default()
        };
        if let Some(title) = u["title"].as_str()
            && title != tool.title
        {
            if title.len() > 4096 {
                return Err("output_limit");
            }
            self.event("step", title).await?;
            title.clone_into(&mut tool.title);
        }
        // The completion status and the resulting file diff can arrive in
        // separate notifications. A preview or a failed edit changes no file.
        if let Some(status) = u["status"].as_str() {
            tool.completed = status == "completed";
        }
        if u["content"].as_array().is_none_or(Vec::is_empty)
            && let Some(output) = u["rawOutput"].as_str()
        {
            self.event("output", output).await?;
        }
        if let Some(content) = u["content"].as_array() {
            let include_diffs = tool.completed && !tool.reported_diff;
            for item in content {
                match item["type"].as_str() {
                    Some("diff") if include_diffs => {
                        tool.reported_diff = true;
                        let file = item["path"]
                            .as_str()
                            .filter(|s| s.len() <= 1024)
                            .ok_or(INVALID)?;
                        let old = item["oldText"].as_str().unwrap_or_default();
                        let new = item["newText"].as_str().unwrap_or_default();
                        let (body, added, removed) = diff(old, new);
                        self.emit(json!({"kind":"diff","file":file,"text":body,"added":added,"removed":removed})).await?;
                    }
                    Some("content") => {
                        if let Some(text) = item["content"]["text"].as_str() {
                            self.event("output", text).await?;
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
    async fn input(&mut self, commands: &mut mpsc::Receiver<Action>) -> Result<Action> {
        tokio::select! {
            _=self.child.wait()=>Err(CRASH),
            answer=timeout(Duration::from_secs(3600),commands.recv())=>answer.map_err(|_|"request_expired")?.ok_or(CRASH),
        }
    }
    async fn permission(
        &mut self,
        p: &Value,
        commands: &mut mpsc::Receiver<Action>,
    ) -> Result<Value> {
        let call = &p["toolCall"];
        let options = p["options"].as_array().ok_or(INVALID)?;
        let option = |kind: &str| {
            options
                .iter()
                .find(|o| o["kind"] == kind)
                .and_then(|o| o["optionId"].as_str())
        };
        let cancelled = json!({"outcome":{"outcome":"cancelled"}});
        let raw = &call["rawInput"];
        if option("allow_once").is_none()
            || !raw.is_object()
            || raw.as_object().is_none_or(|v| v.is_empty())
        {
            return Ok(cancelled);
        }
        let name = call
            .pointer("/_meta/claudeCode/toolName")
            .or_else(|| call.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("Tool");
        let text = format!("{name} {raw}");
        self.event("approval", &text).await?;
        let Action::Decide { allow } = self.input(commands).await? else {
            return Err(INVALID);
        };
        let kind = if allow { "allow_once" } else { "reject_once" };
        Ok(match option(kind) {
            Some(id) => json!({"outcome":{"outcome":"selected","optionId":id}}),
            None => cancelled,
        })
    }
    async fn elicit(&mut self, p: &Value, commands: &mut mpsc::Receiver<Action>) -> Result<Value> {
        let decline = json!({"action":"decline"});
        if p["mode"] != "form" {
            return Ok(decline);
        }
        let properties = p["requestedSchema"]["properties"]
            .as_object()
            .ok_or(INVALID)?;
        // Only Claude's AskUserQuestion form, never OAuth, fallback consent or MCP forms.
        let count = properties.len() / 2;
        if !(1..=4).contains(&count) || properties.len() != count * 2 {
            return Ok(decline);
        }
        let mut answers = json!({});
        for i in 0..count {
            let key = format!("question_{i}");
            let custom = format!("{key}_custom");
            let Some(field) = properties.get(&key) else {
                return Ok(decline);
            };
            if properties
                .get(&custom)
                .is_none_or(|v| v["type"] != "string")
            {
                return Ok(decline);
            }
            let message = field["description"]
                .as_str()
                .or_else(|| p["message"].as_str())
                .ok_or(INVALID)?;
            let options = field
                .get("oneOf")
                .or_else(|| field.pointer("/items/anyOf"))
                .and_then(Value::as_array)
                .ok_or(INVALID)?;
            let mut text = message.to_owned();
            for choice in options {
                let label = choice["const"].as_str().ok_or(INVALID)?;
                text.push_str(&format!(
                    "\n- {label}: {}",
                    choice["description"].as_str().unwrap_or_default()
                ));
            }
            self.event("question", &text).await?;
            let Action::Answer { text } = self.input(commands).await? else {
                return Err(INVALID);
            };
            answers[custom] = text.into();
        }
        Ok(json!({"action":"accept","content":answers}))
    }
}

fn response(mut frame: Value, id: u64) -> Result<Value> {
    if frame["id"] != id {
        return Err(INVALID);
    }
    if let Some(error) = frame.get("error") {
        return Err(if error["code"] == -32000 {
            "login_required"
        } else {
            "adapter_error"
        });
    }
    if !frame["result"].is_object() {
        return Err(INVALID);
    }
    Ok(frame["result"].take())
}

// A single replacement hunk after trimming the common prefix and suffix. Linear even on generated files.
fn diff(old: &str, new: &str) -> (String, usize, usize) {
    let prefix = old
        .split_inclusive('\n')
        .zip(new.split_inclusive('\n'))
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum::<usize>();
    let (old, new) = (&old[prefix..], &new[prefix..]);
    let suffix = old
        .split_inclusive('\n')
        .rev()
        .zip(new.split_inclusive('\n').rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum::<usize>();
    let mut body = String::new();
    let mut counts = [0, 0];
    for (index, (prefix, lines)) in [('+', new), ('-', old)].into_iter().enumerate().rev() {
        for line in lines[..lines.len() - suffix].split_inclusive('\n') {
            counts[index] += 1;
            body.push(prefix);
            body.push_str(line);
            if !line.ends_with('\n') {
                body.push_str("\n\\ No newline at end of file\n");
            }
        }
    }
    (body, counts[0], counts[1])
}
