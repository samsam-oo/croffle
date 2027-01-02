use super::*;
use std::os::unix::fs::PermissionsExt;

// Independent peer: check the exact sequence, requests and correlated responses
// across the process boundary, including a split frame and agent-initiated calls.
const PEER: &str = r#"#!/usr/bin/env node
const assert = require('node:assert/strict');
const lines = require('node:readline').createInterface({input:process.stdin})[Symbol.asyncIterator]();
async function read(){const v=JSON.parse((await lines.next()).value);assert.equal(v.jsonrpc,'2.0');return v;}
function send(v){process.stdout.write(JSON.stringify({jsonrpc:'2.0',...v})+'\n');}
function ask(id,method,params){send({id,method,params:{sessionId:'s',...params}});}
function update(update){send({method:'session/update',params:{sessionId:'s',update}});}
(async()=>{
 const init=await read(); assert.equal(init.method,'initialize'); assert.equal(init.params.protocolVersion,1);
 assert.deepEqual(init.params.clientCapabilities.elicitation.form,{});
 const mode=require('node:path').basename(process.cwd());
 send({id:init.id,result:{protocolVersion:1,agentInfo:{name:'@agentclientprotocol/claude-agent-acp',version:mode==='version'?'0.1.0':'0.120.1'}}});
 const open=await read();assert.equal(open.method,'session/new');assert.equal(open.params.cwd,process.cwd());
 if(mode==='login')return send({id:open.id,error:{code:-32000,message:'private text'}});
 send({id:open.id,result:{sessionId:'s'}});
 const task=await read();assert.equal(task.method,'session/prompt');assert.match(task.params.prompt[0].text,/first$/);
 if(mode==='crash')process.exit(2);
 if(mode==='oversize')return process.stdout.write('x'.repeat(4194304));
 const edit={sessionUpdate:'tool_call_update',toolCallId:'edit'};
 update({...edit,rawInput:{file_path:'a'},content:[{type:'diff',path:'a',newText:'not yet approved'}]});
 ask(20,'session/request_permission',{toolCall:{name:'Bash',rawInput:{command:'echo test'}},options:[{optionId:'always',kind:'allow_always'},{optionId:'once',kind:'allow_once'},{optionId:'no',kind:'reject_once'}]});
 const grant=await read();assert.equal(grant.id,20);assert.equal(grant.result.outcome.optionId,mode==='deny'?'no':'once');
 ask('form','elicitation/create',{mode:'form',message:'Which?',requestedSchema:{properties:{question_0:{type:'string',oneOf:[{const:'Vitest'}]},question_0_custom:{type:'string'}}}});
 const answer=await read();assert.equal(answer.id,'form');assert.equal(answer.result.content.question_0_custom,'Vitest');
 const plan=status=>update({sessionUpdate:'plan',entries:[{content:'Edit',status},{content:'Verify',status:'pending'}]});
 plan('in_progress');plan('in_progress');plan('completed');
 update({...edit,sessionUpdate:'tool_call',status:'pending',title:'Edit',rawInput:{}});
 for(const rawInput of [{file_path:'a'},{file_path:'a',old_string:'b'}])update({...edit,title:'Edit a',rawInput});
 update({...edit,title:'Edit a',rawInput:{file_path:'a',new_string:'x'},content:[{type:'diff',path:'a',newText:'unconfirmed'}]});
 update({...edit,status:'in_progress',title:'Edit',content:[{type:'diff',path:'a',newText:'pending'}]});
 update({...edit,status:'completed',title:'Edit'});
 const patch={...edit,content:[{type:'diff',path:'a',oldText:'a\nb\nc',newText:'a\nx\ny\nc'}]};
 update(patch);update(patch);
 update({...edit,content:[{type:'content',content:{type:'text',text:'가'.repeat(10000)+'end'}}]});
 update({...edit,content:[{type:'content',content:{type:'text',text:'line\n'.repeat(4000)+'PASSWORD='+'a'.repeat(30000)+'\nsafe end'}}]});
 update({...edit,content:[{type:'content',content:{type:'text',text:'line\n'.repeat(4000)+'-----BEGIN PRIVATE KEY-----\n'+'YQ==\n'.repeat(4000)+'-----END PRIVATE KEY-----\nsafe end'}}]});
 update({...edit,content:[{type:'content',content:{type:'text',text:'-----BEGIN PRIVATE KEY-----\n'+'YQ==\n'.repeat(6000)}}]});
 for(const text of ['all',' done'])update({sessionUpdate:'agent_message_chunk',content:{type:'text',text}});
 process.stdout.write('{"jsonrpc":');process.stdout.write('"2.0","id":'+task.id+',"result":{"stopReason":"end_turn"}}\n');
 const follow=await read();assert.match(follow.params.prompt[0].text,/second$/);assert.equal(follow.params.sessionId,'s');
 send({id:follow.id,result:{stopReason:'end_turn'}});
})().catch(()=>process.exit(1));
"#;

fn start(mode: &str) -> (tempfile::TempDir, Worker) {
    let home = tempfile::tempdir().expect("home");
    let exe = home.path().join("agent");
    std::fs::write(&exe, PEER).expect("write peer");
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).expect("executable");
    std::fs::create_dir(home.path().join(mode)).expect("folder");
    let worker = Worker::start(exe, home.path().to_owned(), mode.into(), "first".into());
    (home, worker)
}
async fn event(w: &mut Worker, kind: &str) -> Value {
    let v = timeout(Duration::from_secs(10), w.events.recv())
        .await
        .expect("progress")
        .expect("event");
    assert_eq!(v["kind"], kind, "{v}");
    v
}
#[tokio::test]
async fn real_stdio_permissions_questions_diffs_and_warm_follow_up() {
    for mode in ["allow", "deny"] {
        let (_home, mut w) = start(mode);
        assert_eq!(
            event(&mut w, "approval").await["text"],
            "Bash {\"command\":\"echo test\"}"
        );
        w.input
            .send(Action::Decide {
                allow: mode == "allow",
            })
            .await
            .expect("decide");
        assert!(
            event(&mut w, "question").await["text"]
                .as_str()
                .expect("question")
                .contains("Vitest")
        );
        w.input
            .send(Action::Answer {
                text: "Vitest".into(),
            })
            .await
            .expect("answer");
        for text in [
            "in_progress: Edit",
            "pending: Verify",
            "completed: Edit",
            "Edit",
        ] {
            assert_eq!(event(&mut w, "step").await["text"], text);
        }
        let diff = event(&mut w, "diff").await;
        assert_eq!(
            diff,
            json!({"kind":"diff","text":"-b\n+x\n+y\n","added":2,"removed":1,"file":"a"})
        );
        let output = event(&mut w, "output").await;
        assert_eq!(output["cut"], true);
        assert_eq!(output["size"], 30003);
        assert_eq!(output["text"], "", "a partial over-long line is omitted");
        assert!(output.to_string().len() <= 24576);
        let lines = event(&mut w, "output").await;
        assert_eq!(lines["text"], "safe end");
        for _ in 0..2 {
            let pem = event(&mut w, "output").await;
            assert_eq!(pem["text"], "[withheld: credential-shaped text]");
            assert_eq!(pem["cut"], true);
        }
        assert_eq!(event(&mut w, "done").await["text"], "all done");
        w.input
            .send(Action::Instruct {
                text: "second".into(),
            })
            .await
            .expect("follow up");
        assert_eq!(event(&mut w, "done").await["text"], "");
        let task = w.task.abort_handle();
        let mut workers = Workers(std::collections::HashMap::from([("warm".to_owned(), w)]));
        assert!(
            workers.busy(),
            "a warm ACP session requires explicit update force"
        );
        workers.close().await;
        assert!(!workers.busy());
        assert!(
            task.is_finished(),
            "forced shutdown joins the adapter owner"
        );
    }
}
#[tokio::test]
async fn broken_or_unauthenticated_agents_report_only_stable_failures() {
    for (mode, reason) in [
        ("login", "login_required"),
        ("version", "adapter_version"),
        ("crash", CRASH),
        ("oversize", "frame_limit"),
    ] {
        let (_home, mut w) = start(mode);
        assert_eq!(event(&mut w, "failed").await["text"], reason);
    }
}
#[tokio::test]
async fn revoked_scopes_stop_and_reconnect_cannot_continue_a_worker() {
    let (root, mut w) = start("stop");
    event(&mut w, "approval").await;
    let input = w.input.clone();
    let key = "a".repeat(32);
    let mut workers = Workers::default();
    workers.0.insert(key.clone(), w);
    let mut call = |op: &str, scope| {
        let req =
            json!({"jsonrpc":"2.0","id":3,"method":"croffle/acp","params":{"op":op,"id":key}});
        let reply = workers
            .serve(root.path(), scope, 3, &req.to_string())
            .expect("ACP");
        serde_json::from_str::<Value>(&reply).expect("response")["result"].take()
    };
    assert_eq!(call("poll", SHELL)["error"], "access_revoked");
    assert_eq!(call("stop", 0), json!({}));
    timeout(Duration::from_secs(2), input.closed())
        .await
        .expect("worker cancelled");
    assert_eq!(call("poll", SHELL | FILES)["error"], "session_lost");
    std::os::unix::fs::symlink(root.path(), root.path().join("escape")).expect("link");
    for folder in ["../", "escape", "/", "missing"] {
        assert_eq!(
            folder_path(root.path(), folder).await,
            Err("invalid_folder")
        );
    }
}
