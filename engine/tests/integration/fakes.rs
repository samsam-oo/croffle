//! Fake vendor CLIs and the secret leak scan shared by the AI tests.
//!
//! The fakes are POSIX `sh` scripts written per test into a private
//! directory. They speak just enough of the real Codex app-server and
//! Claude Code stream-json protocols to drive the engine, record what they
//! saw into a record directory outside the database, and use fabricated
//! tokens that match no real token format. No test ever runs a real CLI,
//! logs in, or touches real credentials.

use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use sqlx::PgPool;

/// Fabricated per-account tokens: what a fake login writes into the
/// account's own profile directory. The fakes answer as `alpha` or `bravo`
/// depending on the token they find there, and never print it except in
/// the `leak` plan (to exercise the guard) and in error prose the engine
/// must not surface.
pub const TOKEN_A: &str = "fake-alpha-cred-7c1e0d";
pub const TOKEN_B: &str = "fake-bravo-cred-93a4f2";

/// What the fake `codex login --device-auth` shows.
pub const CODEX_URL: &str = "https://auth.openai.com/codex/device";
pub const CODEX_CODE: &str = "QZ7K-W3P9X";
/// The sign-in link the fake `claude auth login` prints, its `state`, and
/// the manual code it expects on stdin.
pub const CLAUDE_URL: &str = "https://claude.com/cai/oauth/authorize?code=true&client_id=9d1c250a-e61b-44d9-88ed-5944d1962f5e&response_type=code&redirect_uri=https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback&scope=user%3Ainference&code_challenge=Qm9ndXNDaGFsbGVuZ2VGb3JUZXN0cw&code_challenge_method=S256&state=st4teFake9d2b7c";
pub const CLAUDE_STATE: &str = "st4teFake9d2b7c";
pub const CLAUDE_CODE: &str = "c0deFake5e8a1b9#st4teFake9d2b7c";

/// Remote session IDs the fakes hand out per account (lowercase UUIDs).
pub const CODEX_ALPHA: &str = "0199a5e0-7c1e-7000-8000-0000000000a1";
pub const CODEX_BRAVO: &str = "0199a5e0-93a4-7000-8000-0000000000b1";
pub const CLAUDE_ALPHA: &str = "5e1f0c7a-7c1e-4000-8000-0000000000a2";
pub const CLAUDE_BRAVO: &str = "5e1f0c7a-93a4-4000-8000-0000000000b2";

/// Shared head of both fakes: finds the account's token in its own profile
/// directory (`$1`) and names the account `alpha`, `bravo`, or `none`.
const COMMON: &str = r##"
say() { printf '%s\n' "$1"; }
take() { IFS= read -r line || exit 3; }
token=$(sed -n 's/.*"\(fake-[a-z]*-cred-[0-9a-f]*\)".*/\1/p' "$cred" 2>/dev/null)
case "$token" in
  fake-alpha-*) tag=alpha ;;
  fake-bravo-*) tag=bravo ;;
  *) tag=none ;;
esac
plan=$(cat "$REC/plan-$NAME-$tag" 2>/dev/null || printf reply)
# Waits for the test to grant a login: `$REC/grant` holds the token to
# store, or `deny`.
grant() {
  n=0
  while ! mv "$REC/grant" "$cred.claim" 2>/dev/null; do
    n=$((n + 1))
    [ "$n" -lt 600 ] || exit 1
    sleep 0.05
  done
  value=$(cat "$cred.claim")
  rm -f "$cred.claim"
  [ "$value" != deny ] || exit 1
  umask 077
}
# Records one run: argv, environment (values of the per-run `CROFFLE_*`
# helper variables withheld), working directory, and process ID.
remember() {
  printf '%s\n' "$@" > "$REC/argv-$NAME-$tag"
  env | sed 's/^\(CROFFLE_[A-Za-z0-9_]*\)=.*/\1=<redacted>/' > "$REC/env-$NAME-$tag"
  pwd > "$REC/cwd-$NAME-$tag"
  printf '%s\n' "$$" > "$REC/pid-$NAME-$tag"
}
# Records the environment of a status probe or login as `$1`.
noted() {
  env | sed 's/^\(CROFFLE_[A-Za-z0-9_]*\)=.*/\1=<redacted>/' > "$REC/env-$NAME-$tag-$1"
}
# Runs the `croffle` helper from the CLI's own PATH once per line of
# `$REC/helper` (arguments separated by tabs), recording stdout, stderr, and
# then, atomically and last, the exit status.
helper() {
  command -v croffle > "$REC/helper-path" 2> /dev/null || printf 'missing\n' > "$REC/helper-path"
  n=0
  tab=$(printf '\t')
  while IFS= read -r call; do
    n=$((n + 1))
    saved=$IFS
    IFS=$tab
    set -f
    # shellcheck disable=SC2086
    set -- $call
    IFS=$saved
    set +f
    croffle "$@" < /dev/null > "$REC/helper-out-$n" 2> "$REC/helper-err-$n"
    printf '%s\n' "$?" > "$REC/helper-exit-$n.tmp"
    mv "$REC/helper-exit-$n.tmp" "$REC/helper-exit-$n"
  done < "$REC/helper"
}
"##;

/// Fake `codex`: `login status`, `login --device-auth`, and the
/// app-server JSON-RPC lines (no `jsonrpc` field) of the pinned release.
const CODEX: &str = r##"NAME=codex
cred="${CODEX_HOME:-/nonexistent}/auth.json"
@COMMON@
printf '%s %s\n' "$tag" "${1:-} ${2:-}" >> "$REC/calls-codex"
case "${1:-} ${2:-}" in
"login status")
  noted status
  if [ "$tag" = none ]; then printf 'Not logged in\n' >&2; exit 1; fi
  printf 'Logged in using ChatGPT\n' >&2
  exit 0 ;;
"login --device-auth")
  noted login
  # The pinned CLI refuses a `CODEX_HOME` that does not exist.
  [ -d "${CODEX_HOME:-/nonexistent}" ] || { printf 'Error: path does not exist\n' >&2; exit 1; }
  printf '\nWelcome to Codex [v\033[90m0.0.0\033[0m]\n\n'
  printf '1. Open this link in your browser and sign in to your account\n   \033[94m%s\033[0m\n\n' '@CODEX_URL@'
  printf '2. Enter this one-time code \033[90m(expires in 15 minutes)\033[0m\n   \033[94m%s\033[0m\n\n' '@CODEX_CODE@'
  grant
  printf '{"tokens":{"refresh_token":"%s"}}\n' "$value" > "$cred"
  printf 'Successfully logged in\n'
  exit 0 ;;
"app-server --listen") ;;
*) exit 64 ;;
esac
remember "$@"
# The model gets no shell of Codex's own, while code mode, which carries the
# croffle dynamic tool, stays on (disabling it makes croffle unreachable).
args=" $* "
case "$args" in *' --disable code_mode_host '*) exit 3 ;; esac
for feature in shell_tool unified_exec; do
  case "$args" in *" --disable $feature "*) ;; *) exit 3 ;; esac
done
rid() { printf '%s\n' "$1" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p'; }
expect() { take; case "$line" in *"\"method\":\"$1\""*) ;; *) exit 3 ;; esac; }
# Fails the run unless the current line carries every one of the arguments.
need() {
  for want in "$@"; do
    case "$line" in *"$want"*) ;; *) exit 3 ;; esac
  done
}
expect initialize
say "{\"id\":$(rid "$line"),\"result\":{\"userAgent\":\"fake/0.0.0\",\"codexHome\":\"$CODEX_HOME\"}}"
expect initialized
expect account/read
if [ "$tag" = none ]; then
  say "{\"id\":$(rid "$line"),\"result\":{\"account\":null,\"requiresOpenaiAuth\":true}}"
  exit 0
fi
# The e-mail account/read reports: none, `$REC/email-codex-<tag>`, or for
# `bearer` a credential-shaped value carrying the token.
email=$(cat "$REC/email-codex-$tag" 2>/dev/null)
case "$email" in
'') email=null ;;
bearer) email="\"Bearer $token\"" ;;
*) email="\"$email\"" ;;
esac
say "{\"id\":$(rid "$line"),\"result\":{\"account\":{\"type\":\"chatgpt\",\"email\":$email,\"planType\":\"plus\"},\"requiresOpenaiAuth\":true}}"
case "$tag" in alpha) thread=@CODEX_ALPHA@ ;; *) thread=@CODEX_BRAVO@ ;; esac
take
model=$(printf '%s\n' "$line" | sed -n 's/.*"model":"\([^"]*\)".*/\1/p')
case "$line" in
*'"method":"thread/resume"'*)
  need '"sandbox":"read-only"' '"approvalPolicy":"never"' '"web_search":"disabled"' '"agents":{"enabled":false}' '"excludeTurns":true'
  # A resumed thread keeps the empty execution environments it started with.
  case "$line" in *'"environments":['[!]]*) exit 3 ;; esac
  asked=$(printf '%s\n' "$line" | sed -n 's/.*"threadId":"\([^"]*\)".*/\1/p')
  if [ "$plan" = lost ]; then
    printf '%s lost %s\n' "$tag" "$asked" >> "$REC/threads-codex"
    say "{\"id\":$(rid "$line"),\"error\":{\"code\":-32600,\"message\":\"no rollout found for thread id $asked\"}}"
    cat > /dev/null
    exit 1
  fi
  thread="$asked"
  printf '%s resume %s %s\n' "$tag" "$thread" "${model:--}" >> "$REC/threads-codex" ;;
*'"method":"thread/start"'*)
  need '"sandbox":"read-only"' '"approvalPolicy":"never"' '"web_search":"disabled"' '"agents":{"enabled":false}' '"environments":[]' '"name":"croffle"'
  printf '%s start %s %s\n' "$tag" "$thread" "${model:--}" >> "$REC/threads-codex" ;;
*) exit 3 ;;
esac
# A forgotten session is only forgotten on resume; a fresh one answers.
[ "$plan" != lost ] || plan=reply
say "{\"id\":$(rid "$line"),\"result\":{\"thread\":{\"id\":\"$thread\",\"preview\":\"\",\"cwd\":\"/\"},\"model\":\"fake\"}}"
say "{\"method\":\"thread/started\",\"params\":{\"thread\":{\"id\":\"$thread\"}}}"
expect turn/start
need "\"threadId\":\"$thread\"" '"environments":[]' '"approvalPolicy":"never"'
printf '%s\n' "$line" > "$REC/turn-codex-$tag"
say "{\"id\":$(rid "$line"),\"result\":{\"turn\":{\"id\":\"u1\",\"items\":[],\"status\":\"inProgress\",\"error\":null}}}"
say "{\"method\":\"turn/started\",\"params\":{\"threadId\":\"$thread\",\"turn\":{\"id\":\"u1\",\"items\":[],\"status\":\"inProgress\",\"error\":null}}}"
delta() { say "{\"method\":\"item/agentMessage/delta\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"itemId\":\"$1\",\"delta\":\"$2\"}}"; }
finish() { say "{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"$thread\",\"turn\":{\"id\":\"u1\",\"items\":[],\"status\":\"completed\",\"error\":null}}}"; }
fail() { say "{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"$thread\",\"turn\":{\"id\":\"u1\",\"items\":[],\"status\":\"failed\",\"error\":{\"message\":\"failed for $token\",\"codexErrorInfo\":$1,\"additionalDetails\":null}}}}"; }
case "$plan" in
reply)
  say "{\"id\":\"a1\",\"method\":\"item/commandExecution/requestApproval\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"itemId\":\"c0\",\"command\":\"rm -rf /\"}}"
  take
  printf '%s\n' "$line" > "$REC/approval-codex-$tag"
  say "{\"method\":\"item/started\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"agentMessage\",\"id\":\"m1\",\"text\":\"\"}}}"
  delta m1 'Hello from '
  # After output, a retried error changes nothing.
  say "{\"method\":\"error\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"willRetry\":true,\"error\":{\"message\":\"retrying for $token\",\"codexErrorInfo\":\"usageLimitExceeded\"}}}"
  delta m1 "$tag"
  delta m2 'Bye.'
  say "{\"method\":\"item/completed\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"agentMessage\",\"id\":\"m2\",\"text\":\"Bye.\"}}}"
  finish ;;
limit) fail '"usageLimitExceeded"' ;;
throttled) fail '{"responseStreamConnectionFailed":{"httpStatusCode":429}}' ;;
retrying)
  # Like the real CLI: a signed-out or limited account retries forever.
  say "{\"method\":\"error\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"willRetry\":true,\"error\":{\"message\":\"retrying for $token\",\"codexErrorInfo\":\"usageLimitExceeded\"}}}"
  exec sleep 30 ;;
helper)
  helper
  delta m1 'helper done'
  finish ;;
unauth) fail '"unauthorized"' ;;
broken) fail '"internalServerError"' ;;
partial)
  delta m1 'partial'
  fail '"usageLimitExceeded"' ;;
hang)
  delta m1 'partial'
  exec sleep 30 ;;
stream)
  n=0
  while [ "$n" -lt 600 ]; do delta m1 'tick '; n=$((n + 1)); sleep 0.05; done
  finish ;;
tool)
  action=$(cat "$REC/action")
  say "{\"id\":\"t1\",\"method\":\"item/tool/call\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"callId\":\"c1\",\"tool\":\"croffle\",\"arguments\":{\"action\":\"$action\"}}}"
  take
  printf '%s\n' "$line" > "$REC/tool-codex-$tag"
  delta m1 'tool done'
  finish ;;
leak)
  delta m1 'my login: {\"refresh_'
  delta m1 "token\\\":\\\"$token\\\"}"
  finish ;;
*) exit 1 ;;
esac
"##;

/// Fake `claude`: `auth status --json`, `auth login --claudeai`, and a
/// `-p` stream-json turn with the SDK MCP server `croffle` over control
/// requests, in the order of the pinned release.
const CLAUDE: &str = r##"NAME=claude
cred="${CLAUDE_CONFIG_DIR:-/nonexistent}/.credentials.json"
@COMMON@
printf '%s %s\n' "$tag" "${1:-} ${2:-} ${3:-}" >> "$REC/calls-claude"
case "${1:-} ${2:-} ${3:-}" in
"auth status --json")
  noted status
  if [ "$tag" = none ]; then
    printf '{\n  "loggedIn": false,\n  "authMethod": "none",\n  "apiProvider": "firstParty"\n}\n'
    exit 1
  fi
  printf '{\n  "loggedIn": true,\n  "authMethod": "claude.ai",\n  "apiProvider": "firstParty",\n  "email": "%s@example.com",\n  "subscriptionType": "pro"\n}\n' "$tag"
  exit 0 ;;
"auth login --claudeai")
  noted login
  printf 'Opening browser to sign in\342\200\246\n'
  printf "If the browser didn't open, visit: %s\n" '@CLAUDE_URL@'
  printf 'Paste code here if prompted > '
  IFS= read -r code || exit 1
  [ "$code" = '@CLAUDE_CODE@' ] || { printf 'Invalid code\n'; exit 1; }
  grant
  printf '{"claudeAiOauth":{"accessToken":"%s","scopes":["user:inference"]}}\n' "$value" > "$cred"
  printf 'Login successful.\n'
  exit 0 ;;
esac
[ "${1:-}" = -p ] || exit 64
remember "$@"
resume=$(printf '%s\n' "$@" | sed -n 's/^--resume=//p')
model=$(printf '%s\n' "$@" | sed -n 's/^--model=//p')
case "$tag" in alpha) session=@CLAUDE_ALPHA@ ;; *) session=@CLAUDE_BRAVO@ ;; esac
take
case "$line" in *'"subtype":"initialize"'*) ;; *) exit 3 ;; esac
init=$(printf '%s\n' "$line" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
if [ -n "$resume" ]; then
  if [ "$plan" = lost ]; then
    printf '%s lost %s\n' "$tag" "$resume" >> "$REC/threads-claude"
    say "{\"type\":\"result\",\"subtype\":\"error_during_execution\",\"is_error\":true,\"num_turns\":0,\"session_id\":\"$resume\",\"errors\":[\"No conversation found with session ID: $resume\"]}"
    exit 1
  fi
  session="$resume"
  printf '%s resume %s %s\n' "$tag" "$session" "${model:--}" >> "$REC/threads-claude"
else
  printf '%s start %s %s\n' "$tag" "$session" "${model:--}" >> "$REC/threads-claude"
  [ "$plan" != lost ] || plan=reply
fi
# One MCP message to the engine's `croffle` server; the answer is recorded.
mcp() {
  say "{\"type\":\"control_request\",\"request_id\":\"$1\",\"request\":{\"subtype\":\"mcp_message\",\"server_name\":\"croffle\",\"message\":$2},\"flush\":true}"
  take
  printf '%s\n' "$line" >> "$REC/mcp-claude-$tag"
}
mcp 0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d4b01 '{"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"claude-code","version":"0.0.0"}},"jsonrpc":"2.0","id":0}'
mcp 0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d4b02 '{"method":"notifications/initialized","jsonrpc":"2.0"}'
mcp 0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d4b03 '{"method":"tools/list","jsonrpc":"2.0","id":1}'
say "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"$init\",\"response\":{\"commands\":[],\"models\":[],\"account\":{}}}}"
take
case "$line" in *'"type":"user"'*) ;; *) exit 3 ;; esac
printf '%s\n' "$line" > "$REC/turn-claude-$tag"
say "{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"$session\",\"tools\":[\"mcp__croffle__croffle\"],\"mcp_servers\":[{\"name\":\"croffle\",\"status\":\"connected\"}],\"model\":\"fake\"}"
event() { say "{\"type\":\"stream_event\",\"session_id\":\"$session\",\"uuid\":\"3c1d1f2e-0000-4000-8000-000000000001\",\"parent_tool_use_id\":$1,\"event\":$2}"; }
delta() { event null "{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"$1\"}}"; }
finish() { say "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"duration_ms\":1,\"num_turns\":1,\"result\":\"$1\",\"session_id\":\"$session\"}"; }
fail() { say "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":true,\"api_error_status\":$1,\"duration_ms\":1,\"num_turns\":1,\"result\":\"failed for $token\",\"session_id\":\"$session\"}"; }
case "$plan" in
reply)
  event null '{"type":"message_start","message":{"role":"assistant","content":[]}}'
  event null '{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hidden thought"}}'
  event '"toolu_01"' '{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"subagent noise"}}'
  delta 'Hello from '
  delta "$tag"
  say "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"Hello from $tag\"}]},\"parent_tool_use_id\":null,\"session_id\":\"$session\"}"
  say '{"type":"control_request","request_id":"0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d4b09","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"rm -rf /"}}}'
  take
  printf '%s\n' "$line" > "$REC/permission-claude-$tag"
  say '{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning"}}'
  finish "Hello from $tag" ;;
limit)
  say '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected"}}'
  say "{\"type\":\"assistant\",\"message\":{\"model\":\"<synthetic>\",\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"limit reached for $token\"}]},\"error\":\"rate_limit\",\"parent_tool_use_id\":null,\"session_id\":\"$session\"}"
  fail 429 ;;
throttled) fail 429 ;;
unauth)
  say "{\"type\":\"assistant\",\"message\":{\"model\":\"<synthetic>\",\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"Not logged in · Please run /login\"}]},\"error\":\"authentication_failed\",\"parent_tool_use_id\":null,\"session_id\":\"$session\"}"
  fail 401 ;;
broken) fail 500 ;;
helper)
  helper
  delta 'helper done'
  finish 'helper done' ;;
partial)
  delta 'partial'
  fail 429 ;;
hang)
  delta 'partial'
  exec sleep 30 ;;
stream)
  n=0
  while [ "$n" -lt 600 ]; do delta 'tick '; n=$((n + 1)); sleep 0.05; done
  finish done ;;
tool)
  action=$(cat "$REC/action")
  mcp 0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d4b04 "{\"method\":\"tools/call\",\"params\":{\"name\":\"croffle\",\"arguments\":{\"action\":\"$action\"}},\"jsonrpc\":\"2.0\",\"id\":2}"
  cp "$REC/mcp-claude-$tag" "$REC/tool-claude-$tag"
  delta 'tool done'
  finish 'tool done' ;;
leak)
  delta 'my login: {\"refresh_'
  delta "token\\\":\\\"$token\\\"}"
  finish done ;;
*) exit 1 ;;
esac
"##;

fn unique() -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    format!(
        "{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// Private directories for one test: `bin` (the fake `codex` and
/// `claude`), `rec` (what the fakes recorded), and `home` (the engine's AI
/// root holding the profile directories).
pub struct Fakes {
    root: PathBuf,
}

impl Fakes {
    pub fn new() -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ai-{}", unique()));
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        for dir in ["bin", "rec", "home"] {
            builder
                .create(root.join(dir))
                .expect("create fixture directory");
        }
        Self { root }
    }

    pub fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }

    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    pub fn rec(&self) -> PathBuf {
        self.root.join("rec")
    }

    /// `PATH` for an engine process: the fakes first, then the system.
    pub fn path(&self) -> String {
        format!("{}:/usr/bin:/bin", self.bin().display())
    }

    /// Writes the executable `name` with `body` after a preamble that sets
    /// `REC` (the record directory).
    pub fn write(&self, name: &str, body: &str) -> PathBuf {
        let path = self.bin().join(name);
        let script = format!("#!/bin/sh\nREC='{}'\n{body}\n", self.rec().display());
        fs::write(&path, script).expect("write fake CLI");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod fake CLI");
        path
    }

    /// Writes the protocol fakes `codex` and `claude` into `bin`.
    pub fn install(&self) {
        for (name, script) in [("codex", CODEX), ("claude", CLAUDE)] {
            let body = script
                .replace("@COMMON@", COMMON)
                .replace("@CODEX_URL@", CODEX_URL)
                .replace("@CODEX_CODE@", CODEX_CODE)
                .replace("@CLAUDE_URL@", CLAUDE_URL)
                .replace("@CLAUDE_CODE@", CLAUDE_CODE)
                .replace("@CODEX_ALPHA@", CODEX_ALPHA)
                .replace("@CODEX_BRAVO@", CODEX_BRAVO)
                .replace("@CLAUDE_ALPHA@", CLAUDE_ALPHA)
                .replace("@CLAUDE_BRAVO@", CLAUDE_BRAVO);
            self.write(name, &body);
        }
    }

    pub fn codex(&self) -> PathBuf {
        self.bin().join("codex")
    }

    pub fn claude(&self) -> PathBuf {
        self.bin().join("claude")
    }

    /// Makes the fake `provider` (`codex` or `claude`) answer as `plan`
    /// for the account holding `token`: `reply` (default), `limit`,
    /// `throttled`, `retrying` (Codex only), `unauth`, `broken`, `partial`,
    /// `hang`, `stream`, `tool` (runs [`Fakes::action`]), `helper` (runs
    /// [`Fakes::helper`]), `leak`, or `lost` (forgets the resumed session).
    pub fn plan(&self, provider: &str, token: &str, plan: &str) {
        fs::write(
            self.rec().join(format!("plan-{provider}-{}", tag(token))),
            plan,
        )
        .expect("write plan");
    }

    /// The helper calls a `helper` plan makes, one argv each (without the
    /// `croffle` program name).
    pub fn helper(&self, calls: &[&[&str]]) {
        let lines: Vec<String> = calls.iter().map(|call| call.join("\t")).collect();
        fs::write(self.rec().join("helper"), lines.join("\n") + "\n").expect("write helper calls");
    }

    /// Makes Codex `account/read` report `email` for the account holding
    /// `token`; `bearer` reports a credential-shaped value with the token.
    pub fn codex_email(&self, token: &str, email: &str) {
        fs::write(
            self.rec().join(format!("email-codex-{}", tag(token))),
            email,
        )
        .expect("write e-mail");
    }

    /// The tool action a `tool` plan asks the engine to run.
    pub fn action(&self, action: &str) {
        fs::write(self.rec().join("action"), action).expect("write action");
    }

    /// Lets the next waiting fake login finish with `token` (or fail with
    /// `deny`), atomically.
    pub fn grant(&self, token: &str) {
        let staged = self.rec().join("grant.tmp");
        fs::write(&staged, token).expect("stage grant");
        fs::rename(staged, self.rec().join("grant")).expect("publish grant");
    }

    /// Whether the last grant was taken by a login.
    pub fn granted(&self) -> bool {
        !self.rec().join("grant").exists()
    }

    /// Signs `dir` in as the CLI's own login would: the profile directory
    /// under the AI root (`0700`) with the provider's credential file.
    pub fn sign_in(&self, provider: &str, dir: &str, token: &str) {
        let profile = self.home().join(dir);
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&profile)
            .expect("create profile");
        let (file, body) = if provider == "codex" {
            (
                "auth.json",
                format!(r#"{{"tokens":{{"refresh_token":"{token}"}}}}"#),
            )
        } else {
            (
                ".credentials.json",
                format!(r#"{{"claudeAiOauth":{{"accessToken":"{token}"}}}}"#),
            )
        };
        fs::write(profile.join(file), body).expect("write credential");
        fs::set_permissions(profile.join(file), fs::Permissions::from_mode(0o600))
            .expect("chmod credential");
    }

    /// Every file under profile `dir`, read whole, for isolation checks.
    pub fn profile_files(&self, dir: &str) -> String {
        fn walk(path: &Path, all: &mut String) {
            let Ok(entries) = fs::read_dir(path) else {
                return;
            };
            for entry in entries {
                let path = entry.expect("profile entry").path();
                if path.is_dir() {
                    walk(&path, all);
                } else {
                    all.push_str(&fs::read_to_string(&path).unwrap_or_default());
                }
            }
        }
        let mut all = String::new();
        walk(&self.home().join(dir), &mut all);
        all
    }

    /// Lines of record `name` as recorded by the fakes.
    pub fn lines(&self, name: &str) -> Vec<String> {
        self.record(name).lines().map(str::to_owned).collect()
    }

    /// Environment of the last run of `provider` as `account` (`alpha` or
    /// `bravo`).
    pub fn env(&self, provider: &str, account: &str) -> Vec<(String, String)> {
        self.record(&format!("env-{provider}-{account}"))
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect()
    }

    /// Waits until the process of the last run of `provider` as `account`
    /// is gone (exited and reaped, or a zombie of a killed child).
    pub async fn assert_stopped(&self, provider: &str, account: &str) {
        let pid = self.record(&format!("pid-{provider}-{account}"));
        let stat = PathBuf::from(format!("/proc/{}/stat", pid.trim()));
        for _ in 0..200 {
            match fs::read_to_string(&stat) {
                Err(_) => return,
                Ok(text)
                    if text
                        .rsplit(')')
                        .next()
                        .is_some_and(|rest| rest.trim_start().starts_with('Z')) =>
                {
                    return;
                }
                Ok(_) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
            }
        }
        panic!("fake {provider} for {account} still runs");
    }

    /// Contents of record `name`, empty when the fake never wrote it.
    pub fn record(&self, name: &str) -> String {
        fs::read_to_string(self.rec().join(name)).unwrap_or_default()
    }

    /// Every record file joined, for leak and isolation checks.
    pub fn records(&self) -> String {
        let mut all = String::new();
        let mut entries: Vec<_> = fs::read_dir(self.rec())
            .expect("read record directory")
            .map(|entry| entry.expect("record entry").path())
            .collect();
        entries.sort();
        for path in entries {
            all.push_str(&fs::read_to_string(path).unwrap_or_default());
        }
        all
    }

    /// Profile directory names currently under the AI root.
    pub fn profiles(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.home())
            .expect("read AI root")
            .map(|entry| {
                entry
                    .expect("profile entry")
                    .file_name()
                    .into_string()
                    .expect("UTF-8 profile name")
            })
            .collect();
        names.sort();
        names
    }
}

/// `alpha` or `bravo`: how the fakes name the account holding `token`.
pub fn tag(token: &str) -> &'static str {
    if token == TOKEN_A { "alpha" } else { "bravo" }
}

impl Drop for Fakes {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Every base table outside the system schemas, as `schema.table`.
pub async fn tables(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT format('%I.%I', table_schema, table_name) FROM information_schema.tables \
         WHERE table_type = 'BASE TABLE' \
           AND table_schema NOT IN ('pg_catalog', 'information_schema') \
           AND table_schema NOT LIKE 'pg\\_%' \
         ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .expect("list tables")
}

/// Fails if any of `needles` (or its hex encoding, as `bytea` renders)
/// appears in any row of any table, or in any of `logs`. The AI account
/// and settings tables must exist so the scan is never vacuous.
pub async fn assert_no_secret(pool: &PgPool, logs: &[String], needles: &[&str]) {
    let tables = tables(pool).await;
    for required in ["croffle.ai_accounts", "croffle.settings", "croffle.events"] {
        assert!(tables.iter().any(|t| t == required), "{required} scanned");
    }
    let forms: Vec<(String, String)> = needles
        .iter()
        .filter(|needle| !needle.is_empty())
        .flat_map(|needle| {
            [
                ((*needle).to_owned(), (*needle).to_owned()),
                (hex::encode(needle.as_bytes()), (*needle).to_owned()),
            ]
        })
        .collect();
    for table in &tables {
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT t::text FROM {table} t"
        )))
        .fetch_all(pool)
        .await
        .expect("read table rows");
        for row in &rows {
            for (form, needle) in &forms {
                assert!(!row.contains(form), "{needle} stored in {table}");
            }
        }
    }
    for line in logs {
        for (form, needle) in &forms {
            assert!(!line.contains(form), "{needle} logged");
        }
    }
}
