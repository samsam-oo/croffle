//! Fake vendor CLIs and the secret leak scan shared by the AI tests.
//!
//! The fakes are POSIX `sh` scripts written per test into a private
//! directory. They speak just enough of the real Codex app-server and
//! Claude Code stream-json protocols to drive the engine, record what they
//! saw into a record directory outside the database, and use fabricated
//! tokens that match no real token format. No test ever runs a real CLI,
//! logs in, or touches real credentials. The models, efforts, and Fast
//! modes they report are synthetic fixtures of each test ([`Model`]).

use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use croffle_engine::db::PgPool;
use serde_json::{Value, json};

/// One model a fake CLI reports for an account ([`Fakes::models`]): a
/// synthetic fixture, never a real model's name or levels.
#[derive(Clone, Copy, Debug)]
pub struct Model<'a> {
    pub id: &'a str,
    pub label: &'a str,
    /// The efforts it takes, the first being its default.
    pub efforts: &'a [&'a str],
    pub fast: bool,
    /// Whether it is the CLI's default model.
    pub default: bool,
}

impl Model<'_> {
    /// A Codex `model/list` entry; Fast mode as the `priority` service
    /// tier.
    fn codex(&self) -> Value {
        json!({
            "id": self.id,
            "model": self.id,
            "displayName": self.label,
            "description": "",
            "hidden": false,
            "isDefault": self.default,
            "supportedReasoningEfforts": self.efforts
                .iter()
                .map(|effort| json!({"reasoningEffort": effort, "description": ""}))
                .collect::<Vec<_>>(),
            "defaultReasoningEffort": self.efforts.first(),
            "serviceTiers": if self.fast {
                json!([{"id": "priority", "name": "Fast", "description": ""}])
            } else {
                json!([])
            },
            "additionalSpeedTiers": [],
        })
    }

    /// A Claude Code `initialize` model.
    fn claude(&self) -> Value {
        json!({
            "value": self.id,
            "resolvedModel": self.id,
            "displayName": self.label,
            "description": "",
            "supportsEffort": !self.efforts.is_empty(),
            "supportedEffortLevels": self.efforts,
            "supportsFastMode": self.fast,
        })
    }

    /// What `POST /api/ai/models` lists for it.
    pub fn listed(&self) -> Value {
        json!({
            "id": self.id,
            "label": self.label,
            "efforts": self.efforts,
            "fast": self.fast,
            "default": self.default,
        })
    }
}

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
# Records one run: argv (the value of Claude Code's
# `--append-system-prompt`, the engine's memory skill, as `<skill>` and
# itself in `skill-<cli>-<account>` and, for this run alone, in
# `run-<cli>-<account>-<pid>-skill`), environment (values of the per-run
# `CROFFLE_*` helper variables withheld), working directory, and process ID.
# The environment is replaced whole: a prepared process records its own
# while a test may be reading that of the turn before.
remember() {
  rm -f "$REC/skill-$NAME-$tag"
  skill=
  for arg in "$@"; do
    if [ -n "$skill" ]; then
      printf '%s' "$arg" > "$REC/skill-$NAME-$tag"
      printf '%s' "$arg" > "$REC/run-$NAME-$tag-$$-skill"
      arg='<skill>'
      skill=
    fi
    [ "$arg" != --append-system-prompt ] || skill=1
    printf '%s\n' "$arg"
  done > "$REC/argv-$NAME-$tag"
  env | sed 's/^\(CROFFLE_[A-Za-z0-9_]*\)=.*/\1=<redacted>/' > "$REC/env-$NAME-$tag.$$"
  mv "$REC/env-$NAME-$tag.$$" "$REC/env-$NAME-$tag"
  pwd > "$REC/cwd-$NAME-$tag"
  printf '%s\n' "$$" > "$REC/pid-$NAME-$tag"
}
# Records the environment of a status probe or login as `$1`.
noted() {
  env | sed 's/^\(CROFFLE_[A-Za-z0-9_]*\)=.*/\1=<redacted>/' > "$REC/env-$NAME-$tag-$1"
}
# Whether the user message line `$1` asks the engine's helper model to
# name a new chat (`engine/src/chat/title.rs`). Such a run comes in the
# background, at the same time as a reply, so its request is a line of
# `title-<cli>-<account>` and it leaves every other record alone.
naming() {
  case "$1" in *'Name a new Croffle chat from its opening message.'*) ;; *) return 1 ;; esac
  printf '%s\n' "$1" >> "$REC/title-$NAME-$tag"
}
# Waits while the test holds the runs of `$1` (`review`, `title` or `loop`).
held() {
  while [ -f "$REC/$1-hold" ]; do sleep 0.05; done
}
# Prints the chat title to answer, `$REC/title` as JSON string content,
# or fails without one; each one read is a line of `titled-<cli>-<account>`.
titled() {
  held title
  cat "$REC/title" 2>/dev/null
  read=$?
  printf 'read\n' >> "$REC/titled-$NAME-$tag"
  return "$read"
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
"app-server --listen")
  if [ "$plan" = measured ] && [ -n "$CROFFLE_HELPER_SESSION" ]; then
    printf '%s\n' "$$" >> "$REC/launched-codex-$tag"
  fi ;;
*) exit 64 ;;
esac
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
# A catalog probe: `model/list` pages from `$REC/models-codex-<tag>` (one
# `result` per line, each later page asked for with the cursor the page
# before named), one empty page without it, or no answer at all for
# `fail`. It never starts a thread or a turn; every probe is a line of
# `$REC/catalog-codex`.
catalog() {
  printf '%s catalog\n' "$tag" >> "$REC/catalog-codex"
  [ "$(cat "$REC/models-codex-$tag" 2>/dev/null)" != fail ] || exit 1
  n=0
  while :; do
    need '"limit":' '"includeHidden":false'
    case "$line" in *'"cursor"'*) [ "$n" -gt 0 ] || exit 3 ;; esac
    [ "$n" -eq 0 ] || need "\"cursor\":\"$cursor\""
    n=$((n + 1))
    page=$(sed -n "${n}p" "$REC/models-codex-$tag" 2>/dev/null)
    [ -n "$page" ] || page='{"data":[],"nextCursor":null}'
    say "{\"id\":$(rid "$line"),\"result\":$page}"
    cursor=$(printf '%s\n' "$page" | sed -n 's/.*"nextCursor":"\([^"]*\)".*/\1/p')
    [ -n "$cursor" ] || break
    take
    case "$line" in *'"method":"model/list"'*) ;; *) exit 3 ;; esac
  done
  cat > /dev/null
  exit 0
}
expect initialize
say "{\"id\":$(rid "$line"),\"result\":{\"userAgent\":\"fake/0.0.0\",\"codexHome\":\"$CODEX_HOME\"}}"
expect initialized
expect account/read
if [ "$tag" = none ]; then
  remember "$@"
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
thread=$(cat "$REC/session-codex-$tag" 2>/dev/null || printf '%s' "$thread")
review=
take
model=$(printf '%s\n' "$line" | sed -n 's/.*"model":"\([^"]*\)".*/\1/p')
# Effort and Fast mode belong to the turn, never to the thread.
case "$line" in *'"effort"'*|*'"serviceTier'*) exit 3 ;; esac
case "$line" in
*'"method":"model/list"'*) remember "$@"; catalog ;;
*'"web_search":"live"'*) web=live ;;
*'"web_search":"disabled"'*) web=disabled ;;
*) exit 3 ;;
esac
need '"sandbox":"read-only"' '"approvalPolicy":"never"' '"agents":{"enabled":false}' '"useSearchMcp":false'
# Isolated runs, including lookups with a dynamic tool, have no helper.
[ -n "$CROFFLE_HELPER_SESSION" ] || [ "$web" = disabled ] || exit 3
case "$line" in
*'"method":"thread/resume"'*)
  remember "$@"
  need '"excludeTurns":true'
  # A resumed thread keeps the empty execution environments it started with.
  case "$line" in *'"environments":['[!]]*) exit 3 ;; esac
  asked=$(printf '%s\n' "$line" | sed -n 's/.*"threadId":"\([^"]*\)".*/\1/p')
  if [ "$plan" = lost ]; then
    printf '%s lost %s\n' "$tag" "$asked" >> "$REC/threads-codex"
    say "{\"id\":$(rid "$line"),\"error\":{\"code\":-32600,\"message\":\"no rollout found for thread id $asked\"}}"
    cat > /dev/null
    exit 1
  fi
  [ "$plan" != overflow ] || plan=overflow-resume
  thread="$asked"
  printf '%s resume %s %s\n' "$tag" "$thread" "${model:--}" >> "$REC/threads-codex" ;;
*'"method":"thread/start"'*)
  case "$line" in
  *'"dynamicTools"'*)
    # A chat turn with the croffle tool; a group turn's thread is
    # ephemeral too, but no review. The request, which alone carries the
    # tool, is `$REC/start-codex-<tag>`.
    remember "$@"
    printf '%s\n' "$line" > "$REC/start-codex-$tag"
    need '"environments":[]' '"name":"croffle"'
    printf '%s start %s %s\n' "$tag" "$thread" "${model:--}" >> "$REC/threads-codex" ;;
  *'"ephemeral":true'*)
    # A one-shot review: a throwaway thread without the croffle tool. It
    # is recorded once its request shows that it names no chat.
    need '"web_search":"disabled"' '"environments":[]'
    review=1
    plan=review ;;
  *) exit 3 ;;
  esac ;;
*) exit 3 ;;
esac
# A forgotten session is only forgotten on resume; a fresh one answers.
[ "$plan" != lost ] || plan=reply
# A plan for this model wins over the account's, reviews included.
[ ! -f "$REC/plan-codex-$tag-${model:--}" ] || plan=$(cat "$REC/plan-codex-$tag-${model:--}")
# Only a plan that writes the thread's file names one.
path=null
rollout="$CODEX_HOME/sessions/rollout-$thread.jsonl"
[ "$plan" != metered-compact ] || path="\"$rollout\""
say "{\"id\":$(rid "$line"),\"result\":{\"thread\":{\"id\":\"$thread\",\"path\":$path,\"preview\":\"\",\"cwd\":\"/\"},\"model\":\"fake\"}}"
say "{\"method\":\"thread/started\",\"params\":{\"thread\":{\"id\":\"$thread\"}}}"
take
case "$line" in
*'"method":"thread/compact/start"'*)
  [ "$web" = disabled ] || exit 3
  need "\"threadId\":\"$thread\""
  printf '%s\n' "$line" >> "$REC/compact-codex-$tag"
  case "$plan" in
  measured)
    say "{\"id\":$(rid "$line"),\"result\":{}}"
    say "{\"method\":\"turn/started\",\"params\":{\"threadId\":\"$thread\",\"turn\":{\"id\":\"tc\",\"status\":\"inProgress\"}}}"
    say "{\"method\":\"item/completed\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"tc\",\"item\":{\"type\":\"contextCompaction\",\"id\":\"c\"}}}"
    say "{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"$thread\",\"turn\":{\"id\":\"tc\",\"status\":\"completed\",\"error\":null}}}" ;;
  reject-compact)
    say "{\"id\":$(rid "$line"),\"error\":{\"code\":-32601,\"message\":\"not supported\"}}" ;;
  *) exit 3 ;;
  esac
  cat > /dev/null
  exit 0 ;;
*'"method":"turn/start"'*) ;;
*) exit 3 ;;
esac
need "\"threadId\":\"$thread\"" '"environments":[]' '"approvalPolicy":"never"'
# A question of a friend or a shared room, whatever the account's plan: a
# turn with the croffle tool, never an isolated run.
case "$line" in
*'"text":"Croffle People: answer'*|*'</croffle-files>\n\nCroffle People: answer'*)
  [ -z "$review" ] || exit 3; plan=people ;;
esac
if [ -n "$review" ]; then
  if naming "$line"; then
    plan=title
  else
    remember "$@"
    printf '%s review %s %s\n' "$tag" "$thread" "${model:--}" >> "$REC/threads-codex"
  fi
fi
# Effort and Fast mode ride on turn/start only, as the pinned v2
# `TurnStartParams.effort` (a non-empty level) and `serviceTierForTurn`
# (`priority`); Auto and off omit them. Every run that reaches its turn is
# a line of `$REC/tuning-codex`: account, model, effort, Fast mode.
effort=-
case "$line" in
*'"effort":'*)
  effort=$(printf '%s\n' "$line" | sed -n 's/.*"effort":"\([a-z][a-z0-9_-]*\)".*/\1/p')
  [ -n "$effort" ] || exit 3 ;;
esac
fast=-
case "$line" in
*'"serviceTierForTurn":"priority"'*) fast=fast ;;
*'"serviceTierForTurn"'*|*'"serviceTier"'*) exit 3 ;;
esac
if [ "$plan" != title ]; then
  printf '%s %s %s %s\n' "$tag" "${model:--}" "$effort" "$fast" >> "$REC/tuning-codex"
  if [ "$plan" = review ] || [ "$plan" = people ]; then
    printf '%s\n' "$line" >> "$REC/review-codex-$tag"
  else
    printf '%s\n' "$web" >> "$REC/web-codex-$tag"
    # The last turn of the account, and this run's alone.
    printf '%s\n' "$line" > "$REC/turn-codex-$tag"
    printf '%s\n' "$line" > "$REC/run-codex-$tag-$$-turn"
  fi
fi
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
web|webfail)
  [ "$plan" = webfail ] || delta m1 'Checking.'
  item() { say "{\"method\":\"item/$1\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"webSearch\",\"id\":\"$2\",$3}}}"; }
  search='"query":"lunar calendar","action":{"type":"search","query":"lunar calendar","queries":["lunar calendar"]}'
  item started w1 "$search"
  if [ "$plan" = webfail ]; then fail '"usageLimitExceeded"'; exit 0; fi
  results='[{"type":"text_result","url":"https://example.com/web-path-marker?q=1","title":"web-title-marker","snippet":"web-body-marker"},{"type":"text_result","url":"https://EXAMPLE.com/other"},{"type":"text_result","url":"https://localhost/private"},{"type":"text_result","url":"https://example.org/info"}]'
  item completed w1 "$search,\"results\":$results"
  page='"query":"web-path-marker","action":{"type":"openPage","url":"https://example.com/web-path-marker?q=1"}'
  item started w2 "$page"
  item completed w2 "$page"
  bad="\"query\":\"Bearer $token\",\"action\":{\"type\":\"search\",\"query\":\"Bearer $token\"}"
  item started w3 "$bad"
  item completed w3 "$bad,\"status\":\"failed\",\"error\":\"web-error-marker\""
  delta m2 'Done.'
  finish ;;
searches|spent)
  # As many searches as `$REC/searches` says, all reported at once; the
  # first five fail. `spent` then makes the croffle call of `$REC/action`,
  # whose answer is appended to the record.
  searches=$(cat "$REC/searches")
  n=0
  while [ "$n" -lt "$searches" ]; do
    n=$((n + 1))
    state=completed
    [ "$n" -gt 5 ] || state=failed
    say "{\"method\":\"item/completed\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"webSearch\",\"id\":\"w$n\",\"query\":\"page $n\",\"action\":{\"type\":\"search\",\"query\":\"page $n\"},\"status\":\"$state\"}}}"
  done
  if [ "$plan" = spent ]; then
    say "{\"id\":\"t1\",\"method\":\"item/tool/call\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"callId\":\"c1\",\"tool\":\"croffle\",\"arguments\":{\"action\":\"$(cat "$REC/action")\"}}}"
    take
    printf '%s\n' "$line" >> "$REC/tool-codex-$tag"
  fi
  delta m1 'searches done'
  finish ;;
measured|auto-native|auto-native-many|native-broken|native-hang)
  say "{\"method\":\"thread/tokenUsage/updated\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"tokenUsage\":{\"last\":{\"totalTokens\":12345},\"total\":{\"totalTokens\":987654},\"modelContextWindow\":200000}}}"
  if [ "$plan" != measured ]; then
    say "{\"method\":\"item/completed\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"contextCompaction\",\"id\":\"c\"}}}"
    # Modern and legacy reports of the same applied operation are one.
    say "{\"method\":\"item/completed\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"contextCompaction\",\"id\":\"c\"}}}"
    say "{\"method\":\"thread/compacted\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\"}}"
  fi
  if [ "$plan" = auto-native-many ]; then
    say "{\"method\":\"item/started\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"contextCompaction\",\"id\":\"next\"}}}"
    say "{\"method\":\"item/completed\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"old\",\"item\":{\"type\":\"contextCompaction\",\"id\":\"old\"}}}"
    say "{\"method\":\"item/completed\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"contextCompaction\",\"id\":\"failed\",\"status\":\"failed\"}}}"
    say "{\"method\":\"item/completed\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"contextCompaction\",\"id\":\"next\"}}}"
    say "{\"method\":\"thread/compacted\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\"}}"
  fi
  case "$plan" in
  native-broken) fail '"internalServerError"' ;;
  native-hang)
    # A finished word: the chat holds back an unfinished one.
    delta m1 'partial '
    exec sleep 30 ;;
  *)
    delta m1 'measured reply'
    finish ;;
  esac ;;
metered|metered-compact)
  # Two calls, the first reported twice. A resumed thread first repeats
  # where its earlier turn left the running total. With `metered-compact`
  # the thread's file has them too, and between the two of a new thread a
  # compaction, which the total leaves out.
  response() {
    [ "$plan" = metered-compact ] || return 0
    mkdir -p "${rollout%/*}"
    printf '%s\n' "{\"timestamp\":\"t\",\"type\":\"token_usage_record\",\"payload\":{\"thread_id\":\"$thread\",\"turn_id\":\"u1\",\"response_id\":\"$1\",\"model\":\"fake\",\"usage\":{\"input_tokens\":$2,\"cached_input_tokens\":$3,\"output_tokens\":$4,\"reasoning_output_tokens\":$5}}}" >> "$rollout"
  }
  usage() {
    say "{\"method\":\"thread/tokenUsage/updated\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"$1\",\"tokenUsage\":{\"last\":{\"totalTokens\":$2,\"inputTokens\":$3,\"cachedInputTokens\":$4,\"outputTokens\":$5,\"reasoningOutputTokens\":$6},\"total\":{\"totalTokens\":$7,\"inputTokens\":$8,\"cachedInputTokens\":$9,\"outputTokens\":${10},\"reasoningOutputTokens\":${11}},\"modelContextWindow\":200000}}}"
  }
  if [ -n "${asked:-}" ]; then
    usage old 330 300 200 30 6 440 400 260 40 10
    usage u1 880 800 700 80 8 1320 1200 960 120 18
    response r4 800 700 80 8
  else
    response r1 100 60 10 4
    usage u1 110 100 60 10 4 110 100 60 10 4
    usage u1 110 100 60 10 4 110 100 60 10 4
    if [ "$plan" = metered-compact ]; then
      response r2 900 800 50 5
      printf '%s\n' '{"timestamp":"t","type":"compacted","payload":{"message":"","compaction_response_id":"r2"}}' >> "$rollout"
      say "{\"method\":\"item/completed\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"contextCompaction\",\"id\":\"c\"}}}"
    fi
    response r3 300 200 30 6
    usage u1 330 300 200 30 6 440 400 260 40 10
  fi
  delta m1 'metered reply'
  finish ;;
overflow-resume) fail '"contextWindowExceeded"' ;;
overflow) delta m1 'recovered'; finish ;;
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
gate)
  # Holds the reply after its first output until the test opens the gate.
  delta m1 'held '
  while [ ! -f "$REC/gate" ]; do sleep 0.05; done
  delta m1 'released'
  finish ;;
steer)
  # Holds the reply after its first output until the engine steers the
  # turn with `turn/steer` (each request a line of
  # `$REC/steer-codex-<tag>`), then answers as `$REC/steering-codex-<tag>`
  # says: `accept` (default; the next words follow the steered message),
  # `reject` (a JSON-RPC error, as for a turn that can no longer take
  # input), `garbled` (a result naming another turn: neither accepted nor
  # refused), or `silent` (no answer; the run hangs until stopped).
  # `hold` accepts once the test opens the gate. The reply then ends.
  delta m1 'held 😀 '
  take
  case "$line" in *'"method":"turn/steer"'*) ;; *) exit 3 ;; esac
  need "\"threadId\":\"$thread\"" '"expectedTurnId":"u1"' '"input":[{' '"type":"text"'
  printf '%s\n' "$line" >> "$REC/steer-codex-$tag"
  how=$(cat "$REC/steering-codex-$tag" 2>/dev/null || printf accept)
  if [ "$how" = hold ]; then
    while [ ! -f "$REC/gate" ]; do sleep 0.05; done
    how=accept
  fi
  case "$how" in
  accept)
    say "{\"id\":$(rid "$line"),\"result\":{\"turnId\":\"u1\"}}"
    delta m1 "$(cat "$REC/steered" 2>/dev/null || printf steered)" ;;
  reject)
    say "{\"id\":$(rid "$line"),\"error\":{\"code\":-32600,\"message\":\"no active turn to steer\"}}"
    delta m1 'released' ;;
  garbled)
    say "{\"id\":$(rid "$line"),\"result\":{\"turnId\":\"u2\"}}"
    delta m1 'released' ;;
  silent) exec sleep 30 ;;
  *) exit 1 ;;
  esac
  finish ;;
tool)
  action=$(cat "$REC/action")
  say "{\"id\":\"t1\",\"method\":\"item/tool/call\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"callId\":\"c1\",\"tool\":\"croffle\",\"arguments\":{\"action\":\"$action\"}}}"
  take
  printf '%s\n' "$line" > "$REC/tool-codex-$tag"
  delta m1 'tool done'
  finish ;;
toolfail|tooloverflow)
  action=$(cat "$REC/action")
  say "{\"id\":\"t1\",\"method\":\"item/tool/call\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"callId\":\"c1\",\"tool\":\"croffle\",\"arguments\":{\"action\":\"$action\"}}}"
  take
  printf '%s\n' "$line" > "$REC/tool-codex-$tag"
  if [ "$plan" = tooloverflow ]; then fail '"contextWindowExceeded"'; else fail '"usageLimitExceeded"'; fi ;;
pictures)
  # Generated pictures: one item per line of `$REC/pictures` (base64),
  # each completed twice, as a repeated notification would be, after the
  # words of `$REC/words`, if any.
  words=$(cat "$REC/words")
  [ -z "$words" ] || delta m1 "$words"
  n=0
  while IFS= read -r picture <&3; do
    n=$((n + 1))
    say "{\"method\":\"item/started\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"imageGeneration\",\"id\":\"g$n\",\"status\":\"in_progress\",\"revisedPrompt\":null,\"result\":\"\"}}}"
    for _ in 1 2; do
      say "{\"method\":\"item/completed\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"item\":{\"type\":\"imageGeneration\",\"id\":\"g$n\",\"status\":\"completed\",\"revisedPrompt\":null,\"result\":\"$picture\"}}}"
    done
  done 3< "$REC/pictures"
  finish ;;
tools|people)
  # One croffle call per line of `$REC/actions`, in order, each answer
  # appended to the record. A `people` turn calls those of
  # `$REC/people-actions`, if any, into `people-codex-<tag>`, and answers as a
  # review does.
  calls=actions
  record=tool
  if [ "$plan" = people ]; then
    calls=people-actions
    record=people
    [ -f "$REC/$calls" ] || printf '' > "$REC/$calls"
    [ ! -s "$REC/$calls" ] || delta m1 'Working on it.'
  fi
  n=0
  while IFS= read -r action <&3; do
    n=$((n + 1))
    say "{\"id\":\"t$n\",\"method\":\"item/tool/call\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"callId\":\"c$n\",\"tool\":\"croffle\",\"arguments\":{\"action\":\"$action\"}}}"
    take
    printf '%s\n' "$line" >> "$REC/$record-codex-$tag"
  done 3< "$REC/$calls"
  if [ "$plan" = people ] && [ -f "$REC/people-pieces" ]; then
    while IFS= read -r piece <&3; do
      case "$piece" in
      @hold) held review ;;
      @pause) sleep 0.05 ;;
      @compact) say "{\"method\":\"thread/compacted\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\"}}" ;;
      @message) message=m3 ;;
      /*)
        n=$((n + 1))
        say "{\"id\":\"t$n\",\"method\":\"item/tool/call\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"callId\":\"c$n\",\"tool\":\"croffle\",\"arguments\":{\"action\":\"$piece\"}}}"
        take
        printf '%s\n' "$line" >> "$REC/people-codex-$tag" ;;
      *) delta "${message:-m2}" "$piece" ;;
      esac
    done 3< "$REC/people-pieces"
  elif [ "$plan" = people ]; then
    held review
    answer=$(cat "$REC/review" 2>/dev/null || printf NO_CHANGE)
    # A message of its own, as after every real tool call.
    delta m2 "$answer"
  else
    delta m1 'tools done'
  fi
  finish ;;
deltas)
  # One text delta per line of `$REC/deltas-<tag>`, or else `$REC/deltas`
  # (JSON string content), or a croffle call for a line starting with `/`,
  # its answer appended to the record; the text after one is a new message.
  pieces="$REC/deltas-$tag"
  [ -f "$pieces" ] || pieces="$REC/deltas"
  n=0
  while IFS= read -r piece <&3; do
    case "$piece" in
    /*)
      n=$((n + 1))
      say "{\"id\":\"t$n\",\"method\":\"item/tool/call\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"callId\":\"c$n\",\"tool\":\"croffle\",\"arguments\":{\"action\":\"$piece\"}}}"
      take
      printf '%s\n' "$line" >> "$REC/tool-codex-$tag" ;;
    !) fail '"internalServerError"'; exit 0 ;;
    *) delta "m$n" "$piece" ;;
    esac
  done 3< "$pieces"
  finish ;;
loop|heed)
  # The croffle call of `$REC/action` over and over, each answer appended to
  # the record: `loop` whatever it is answered, `heed` until a call is
  # refused, which ends the reply.
  action=$(cat "$REC/action")
  delta m1 'Looping. '
  n=0
  while :; do
    n=$((n + 1))
    say "{\"id\":\"t$n\",\"method\":\"item/tool/call\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"callId\":\"c$n\",\"tool\":\"croffle\",\"arguments\":{\"action\":\"$action\"}}}"
    take
    printf '%s\n' "$line" >> "$REC/tool-codex-$tag"
    case "$plan $line" in 'heed '*'runaway: '*) break ;; esac
    [ "$n" -ne 1 ] || held loop
  done
  delta m1 'Stopped.'
  finish ;;
parallel)
  # One croffle call per line of `$REC/actions`, all sent before any answer
  # is read, each answer appended to the record as it comes. A steering
  # that comes meanwhile is recorded and taken as in `steer`. The reply
  # ends once every call is answered.
  n=0
  while IFS= read -r action <&3; do
    n=$((n + 1))
    say "{\"id\":\"t$n\",\"method\":\"item/tool/call\",\"params\":{\"threadId\":\"$thread\",\"turnId\":\"u1\",\"callId\":\"c$n\",\"tool\":\"croffle\",\"arguments\":{\"action\":\"$action\"}}}"
  done 3< "$REC/actions"
  while [ "$n" -gt 0 ]; do
    take
    case "$line" in
    *'"method":"turn/steer"'*)
      need "\"threadId\":\"$thread\"" '"expectedTurnId":"u1"'
      printf '%s\n' "$line" >> "$REC/steer-codex-$tag"
      say "{\"id\":$(rid "$line"),\"result\":{\"turnId\":\"u1\"}}"
      delta m1 'steered ' ;;
    *)
      n=$((n - 1))
      printf '%s\n' "$line" >> "$REC/tool-codex-$tag" ;;
    esac
  done
  delta m1 'tools done'
  finish ;;
review)
  # The review's answer: `$REC/review` as JSON string content, or
  # `NO_CHANGE` without one.
  held review
  answer=$(cat "$REC/review" 2>/dev/null || printf NO_CHANGE)
  delta m1 "$answer"
  finish ;;
title)
  # A chat title, or a failed run without one.
  if answer=$(titled); then
    delta m1 "$answer"
    finish
  else
    fail '"internalServerError"'
  fi ;;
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
resume=$(printf '%s\n' "$@" | sed -n 's/^--resume=//p')
model=$(printf '%s\n' "$@" | sed -n 's/^--model=//p')
# `--effort <level>` (or `--effort=<level>`) and one settings argument.
# Prepared processes suppress idle compaction; forks disable hooks.
args=" $* "
settings=
effort=-
fast=-
tools=
allowed=
refused=
want=
for arg in "$@"; do
  if [ -n "$want" ]; then effort=$arg; want=; continue; fi
  case "$arg" in
  --tools=*) tools=$arg ;;
  --allowedTools=*) allowed=$arg ;;
  '--disallowedTools=WebFetch(domain:*)') refused=1 ;;
  --disallowedTools*) exit 2 ;;
  --effort) want=1; effort= ;;
  --effort=*) effort=${arg#--effort=} ;;
  --settings=*)
    [ -z "$settings" ] || exit 2
    settings=$arg
    case "$arg" in
    '--settings={"fastMode":true}'|'--settings={"idleCompaction":false,"fastMode":true}') fast=fast ;;
    '--settings={"idleCompaction":false}') ;;
    *'"disableAllHooks":true'*) case "$args" in *' --fork-session '*) ;; *) exit 2 ;; esac ;;
    *) exit 2 ;;
    esac ;;
  --settings) exit 2 ;;
  esac
done
case "$effort" in
-) ;;
[a-z]*[!a-z0-9_-]*|[!a-z]*|'')
  printf "error: option '--effort <level>' argument '%s' is invalid.\n" "$effort" >&2
  exit 1 ;;
esac
case "$tag" in alpha) session=@CLAUDE_ALPHA@ ;; *) session=@CLAUDE_BRAVO@ ;; esac
session=$(cat "$REC/session-claude-$tag" 2>/dev/null || printf '%s' "$session")
# The only allowed addition to the croffle server is the pair of web
# tools, which a fork has to refuse. A lookup may have the server, but like a
# review has no helper.
web=disabled
case "$tools $allowed $refused" in
'--tools=  '|'--tools= --allowedTools=mcp__croffle__croffle ') ;;
'--tools=WebSearch,WebFetch --allowedTools=mcp__croffle__croffle,WebSearch,WebFetch ')
  [ -n "$CROFFLE_HELPER_SESSION" ] || exit 3
  web=live ;;
'--tools=WebSearch,WebFetch  1') web=refused ;;
*) exit 3 ;;
esac
# A one-shot review runs without the croffle server and keeps no session.
fork=
case "$args" in
*' --fork-session '*)
  [ "$plan" = hot ] && [ -n "$resume" ] || exit 3
  case "$settings" in *'"disableAllHooks":true'*) ;; *) exit 3 ;; esac
  # The tools of the chat's turns, none of them allowed.
  case "$args" in *' --mcp-config='*) ;; *) exit 3 ;; esac
  case "$args" in *' --no-session-persistence '*|*' --allowedTools='*|*' --disable-slash-commands '*) exit 3 ;; esac
  fork=1
  review=
  remember "$@" ;;
*' --mcp-config='*) [ -n "$allowed" ] || exit 3; review=; remember "$@" ;;
*)
  review=1
  case "$args" in *' --allowedTools='*) exit 3 ;; esac
  case "$args" in *' --no-session-persistence '*) ;; *) exit 3 ;; esac
  [ -z "$resume" ] || exit 3 ;;
esac
take
case "$line" in *'"subtype":"initialize"'*) ;; *) exit 3 ;; esac
init=$(printf '%s\n' "$line" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
if [ -n "$review" ]; then
  # A review or a catalog probe: told apart by whether a user message
  # follows the answer to `initialize`.
  plan=review
elif [ -n "$resume" ]; then
  if [ "$plan" = lost ]; then
    printf '%s lost %s\n' "$tag" "$resume" >> "$REC/threads-claude"
    say "{\"type\":\"result\",\"subtype\":\"error_during_execution\",\"is_error\":true,\"num_turns\":0,\"session_id\":\"$resume\",\"errors\":[\"No conversation found with session ID: $resume\"]}"
    exit 1
  fi
  [ "$plan" != overflow ] || plan=overflow-resume
  session="$resume"
  printf '%s resume %s %s\n' "$tag" "$session" "${model:--}" >> "$REC/threads-claude"
else
  printf '%s start %s %s\n' "$tag" "$session" "${model:--}" >> "$REC/threads-claude"
  [ "$plan" != lost ] || plan=reply
fi
# A plan for this model wins over the account's, reviews included.
[ ! -f "$REC/plan-claude-$tag-${model:--}" ] || plan=$(cat "$REC/plan-claude-$tag-${model:--}")
# One MCP message to the engine's `croffle` server; the answer is recorded.
mcp() {
  say "{\"type\":\"control_request\",\"request_id\":\"$1\",\"request\":{\"subtype\":\"mcp_message\",\"server_name\":\"croffle\",\"message\":$2},\"flush\":true}"
  take
  printf '%s\n' "$line" >> "$REC/mcp-claude-$tag"
}
if [ -z "$review$fork" ]; then
  mcp 0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d4b01 '{"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"claude-code","version":"0.0.0"}},"jsonrpc":"2.0","id":0}'
  mcp 0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d4b02 '{"method":"notifications/initialized","jsonrpc":"2.0"}'
  mcp 0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d4b03 '{"method":"tools/list","jsonrpc":"2.0","id":1}'
fi
# The models the account has: `$REC/models-claude-<tag>` (the JSON array
# of the `initialize` answer), none without it, or no answer at all for
# `fail`; a signed-out profile has no token source.
models=$(cat "$REC/models-claude-$tag" 2>/dev/null)
if [ -n "$review" ] && [ "$models" = fail ]; then
  remember "$@"
  printf '%s catalog\n' "$tag" >> "$REC/catalog-claude"
  exit 1
fi
case "$models" in '['*) ;; *) models='[]' ;; esac
case "$tag" in none) source=none ;; *) source=claude.ai ;; esac
say "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"$init\",\"response\":{\"commands\":[],\"models\":$models,\"account\":{\"tokenSource\":\"$source\"}}}}"
if ! IFS= read -r line; then
  # A catalog probe: stdin closes without a user message. Every probe is
  # a line of `$REC/catalog-claude`.
  [ -n "$review" ] || exit 3
  remember "$@"
  printf '%s catalog\n' "$tag" >> "$REC/catalog-claude"
  exit 0
fi
case "$line" in *'"type":"user"'*) ;; *) exit 3 ;; esac
if [ -n "$fork" ]; then
  case "$line" in *'"content":"/compact '[!\"[:space:]]*) ;; *) exit 3 ;; esac
  noted fork
  printf '%s\n' "$resume" >> "$REC/fork-claude-$tag"
  printf '%s\n' "$web" >> "$REC/web-claude-$tag"
  # Keep the original reading observable even on a slow test worker.
  while [ ! -f "$REC/gate" ]; do sleep 0.05; done
  session=5e1f0c7a-7c1e-4000-8000-0000000000f2
  say "{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"$session\",\"tools\":[],\"model\":\"fake\"}"
  say "{\"type\":\"system\",\"subtype\":\"compact_boundary\",\"session_id\":\"$session\",\"compact_metadata\":{\"trigger\":\"manual\",\"pre_tokens\":165432}}"
  say "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"num_turns\":1,\"session_id\":\"$session\",\"result\":\"\"}"
  exit 0
fi
if [ -n "$review" ]; then
  if naming "$line"; then
    plan=title
  else
    remember "$@"
    printf '%s review %s %s\n' "$tag" "$session" "${model:--}" >> "$REC/threads-claude"
  fi
fi
# A question of a friend or a shared room, as in the fake Codex.
case "$line" in
*'"content":"Croffle People: answer'*|*'</croffle-files>\n\nCroffle People: answer'*)
  [ -z "$review" ] || exit 3; plan=people ;;
esac
# Every run that reaches its turn, naming a chat aside, is a line of
# `$REC/tuning-claude`: account, model, effort, Fast mode.
[ "$plan" = title ] || printf '%s %s %s %s\n' "$tag" "${model:--}" "$effort" "$fast" >> "$REC/tuning-claude"
if [ "$plan" = title ]; then
  :
elif [ -n "$review" ] || [ "$plan" = people ]; then
  printf '%s\n' "$line" >> "$REC/review-claude-$tag"
else
  # The last turn of the account, and this run's alone, which runs of
  # the account at the same time do not overwrite.
  printf '%s\n' "$web" >> "$REC/web-claude-$tag"
  printf '%s\n' "$line" > "$REC/turn-claude-$tag"
  printf '%s\n' "$line" > "$REC/run-claude-$tag-$$-turn"
fi
native=
[ "$web" != live ] || native=',"WebSearch","WebFetch"'
say "{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"$session\",\"tools\":[\"mcp__croffle__croffle\"$native],\"mcp_servers\":[{\"name\":\"croffle\",\"status\":\"connected\"}],\"model\":\"fake\"}"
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
people)
  # The calls of `$REC/people-actions`, then the answer of a review or the
  # pieces of `$REC/people-pieces`, each message with a start of its own.
  begin() { event null '{"type":"message_start","message":{"role":"assistant","content":[]}}'; }
  n=0
  use() {
    n=$((n + 1))
    mcp "0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d9$(printf '%03d' "$n")" "{\"method\":\"tools/call\",\"params\":{\"name\":\"croffle\",\"arguments\":{\"action\":\"$1\"}},\"jsonrpc\":\"2.0\",\"id\":$((n + 1))}"
    printf '%s\n' "$line" >> "$REC/people-claude-$tag"
  }
  begin
  if [ -s "$REC/people-actions" ]; then
    delta 'Working on it.'
    while IFS= read -r action <&3; do use "$action"; done 3< "$REC/people-actions"
    begin
  fi
  if [ -f "$REC/people-pieces" ]; then
    answer=
    while IFS= read -r piece <&3; do
      case "$piece" in
      @hold) held review ;;
      @pause) sleep 0.05 ;;
      @compact) say "{\"type\":\"system\",\"subtype\":\"compact_boundary\",\"session_id\":\"$session\",\"compact_metadata\":{\"trigger\":\"auto\",\"pre_tokens\":122000}}" ;;
      @message) begin; answer= ;;
      /*) use "$piece" ;;
      *) delta "$piece"; answer="$answer$piece" ;;
      esac
    done 3< "$REC/people-pieces"
  else
    held review
    answer=$(cat "$REC/review" 2>/dev/null || printf NO_CHANGE)
    delta "$answer"
  fi
  finish "$answer" ;;
limit)
  say '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected"}}'
  say "{\"type\":\"assistant\",\"message\":{\"model\":\"<synthetic>\",\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"limit reached for $token\"}]},\"error\":\"rate_limit\",\"parent_tool_use_id\":null,\"session_id\":\"$session\"}"
  fail 429 ;;
web|webfail)
  [ "$plan" = webfail ] || delta 'Checking.'
  use_web() { say "{\"type\":\"assistant\",\"session_id\":\"$session\",\"parent_tool_use_id\":null,\"message\":{\"role\":\"assistant\",\"model\":\"fake\",\"usage\":{\"input_tokens\":100},\"content\":[{\"type\":\"tool_use\",\"id\":\"$1\",\"name\":\"$2\",\"input\":$3}]}}"; }
  result() { say "{\"type\":\"user\",\"session_id\":\"$session\",\"parent_tool_use_id\":null,\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"tool_result\",\"tool_use_id\":\"$1\",\"is_error\":$2,\"content\":\"$3\"}]},\"tool_use_result\":$4}"; }
  use_web toolu_1 WebSearch '{"query":"lunar calendar"}'
  if [ "$plan" = webfail ]; then fail 429; exit 0; fi
  result toolu_1 false web-body-marker '{"query":"lunar calendar","results":[{"tool_use_id":"srvtoolu_1","content":[{"url":"https://example.com/web-path-marker?q=1","title":"web-title-marker"},{"url":"https://EXAMPLE.com/other"},{"url":"https://localhost/private"},{"url":"https://example.org/info"}]}]}'
  use_web toolu_2 WebFetch '{"url":"https://example.com/web-path-marker?q=1","prompt":"web-prompt-marker"}'
  result toolu_2 false web-body-marker '{"code":200,"result":"web-body-marker","url":"https://example.com/web-path-marker?q=1"}'
  use_web toolu_3 WebSearch "{\"query\":\"Bearer $token\"}"
  result toolu_3 true web-error-marker null
  delta '\n\nDone.'
  finish 'Done.' ;;
searches|spent)
  # As many searches as `$REC/searches` says, all reported at once; the
  # first five fail. `spent` then makes the croffle call of `$REC/action`,
  # whose answer is appended to the record.
  searches=$(cat "$REC/searches")
  n=0
  while [ "$n" -lt "$searches" ]; do
    n=$((n + 1))
    failed=false
    [ "$n" -gt 5 ] || failed=true
    say "{\"type\":\"assistant\",\"session_id\":\"$session\",\"parent_tool_use_id\":null,\"message\":{\"role\":\"assistant\",\"model\":\"fake\",\"content\":[{\"type\":\"tool_use\",\"id\":\"toolu_$n\",\"name\":\"WebSearch\",\"input\":{\"query\":\"page $n\"}}]}}"
    say "{\"type\":\"user\",\"session_id\":\"$session\",\"parent_tool_use_id\":null,\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"tool_result\",\"tool_use_id\":\"toolu_$n\",\"is_error\":$failed,\"content\":\"found\"}]}}"
  done
  if [ "$plan" = spent ]; then
    mcp 0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d6001 "{\"method\":\"tools/call\",\"params\":{\"name\":\"croffle\",\"arguments\":{\"action\":\"$(cat "$REC/action")\"}},\"jsonrpc\":\"2.0\",\"id\":2}"
    printf '%s\n' "$line" >> "$REC/tool-claude-$tag"
  fi
  delta 'searches done'
  finish 'searches done' ;;
hot)
  delta 'answer seven'
  say "{\"type\":\"assistant\",\"message\":{\"model\":\"fake\",\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"answer seven\"}],\"usage\":{\"input_tokens\":5000,\"cache_creation_input_tokens\":400,\"cache_read_input_tokens\":160000,\"output_tokens\":32}},\"parent_tool_use_id\":null,\"session_id\":\"$session\"}"
  say "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"num_turns\":1,\"result\":\"answer seven\",\"session_id\":\"$session\",\"modelUsage\":{\"fake\":{\"contextWindow\":200000,\"inputTokens\":320000,\"outputTokens\":12000}}}" ;;
metered|metered-hang|metered-side)
  # Two calls, each with its counts in the stream, a copy per content
  # block, and the result's sum; or the first alone, and then nothing.
  call() {
    usage="{\"input_tokens\":$2,\"cache_creation_input_tokens\":$3,\"cache_read_input_tokens\":$4,\"output_tokens\":1}"
    event null "{\"type\":\"message_start\",\"message\":{\"id\":\"$1\",\"model\":\"fake\",\"role\":\"assistant\",\"content\":[],\"usage\":$usage}}"
    for _ in 1 2; do
      say "{\"type\":\"assistant\",\"message\":{\"id\":\"$1\",\"model\":\"fake\",\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"x\"}],\"usage\":$usage},\"parent_tool_use_id\":null,\"session_id\":\"$session\"}"
    done
  }
  spent() { event null "{\"type\":\"message_delta\",\"usage\":{\"output_tokens\":$1}}"; }
  call m1 10 100 1000
  delta 'metered '
  [ "$plan" != metered-hang ] || exec sleep 30
  spent 40
  call m2 20 200 2000
  delta 'reply'
  spent 60
  models='{"fake":{"contextWindow":200000,"inputTokens":70000,"outputTokens":9000}}'
  if [ "$plan" = metered-side ]; then
    # Like the real CLI: totals over every process of the session, the
    # model that read a page for this one included. Each process leaves
    # its own at the end of the transcript for the next.
    transcript="$CLAUDE_CONFIG_DIR/projects/-work/$session.jsonl"
    mkdir -p "${transcript%/*}"
    n=$(grep -c '^{"type":"cost-state"' "$transcript" 2>/dev/null)
    n=$((${n:-0} + 1))
    models="{\"fake\":{\"contextWindow\":200000,\"inputTokens\":$((n * 30)),\"cacheCreationInputTokens\":$((n * 300)),\"cacheReadInputTokens\":$((n * 3000)),\"outputTokens\":$((n * 100))},\"claude-haiku-4-5-20251001\":{\"inputTokens\":$((n * 333)),\"cacheCreationInputTokens\":0,\"cacheReadInputTokens\":0,\"outputTokens\":$((n * 33))}}"
    printf '%s\n' "{\"type\":\"cost-state\",\"sessionId\":\"$session\",\"modelUsage\":$models}" '{"type":"last-prompt"}' >> "$transcript"
  fi
  say "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"num_turns\":2,\"result\":\"metered reply\",\"session_id\":\"$session\",\"usage\":{\"input_tokens\":30,\"cache_creation_input_tokens\":300,\"cache_read_input_tokens\":3000,\"output_tokens\":100},\"modelUsage\":$models}" ;;
overflow-resume)
  say "{\"type\":\"assistant\",\"message\":{\"model\":\"<synthetic>\",\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"Prompt is too long\"}]},\"error\":\"invalid_request\",\"parent_tool_use_id\":null,\"session_id\":\"$session\"}"
  fail 400 ;;
overflow) delta 'recovered'; finish 'recovered' ;;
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
gate)
  # Answers `Hello from <account>`, holding the reply after its first
  # output until the test opens the gate, unless `$REC/hold` names text
  # that the turn's user message line does not hold: then it answers at
  # once.
  delta 'Hello from '
  hold=$(cat "$REC/hold" 2>/dev/null)
  case "$line" in
  *"$hold"*) while [ ! -f "$REC/gate" ]; do sleep 0.05; done ;;
  esac
  delta "$tag"
  finish "Hello from $tag" ;;
echo)
  # Answers `echo <word>` for the last `[[<word>]]` of the turn's user
  # message, so that each turn has an answer of its own. It holds like
  # `gate`, but only the turns whose message holds the text of `$REC/hold`.
  word=$(printf '%s\n' "$line" | sed -n 's/.*\[\[\([a-z]*\)\]\].*/\1/p')
  delta 'echo '
  if hold=$(cat "$REC/hold" 2>/dev/null); then
    case "$line" in
    *"$hold"*) while [ ! -f "$REC/gate" ]; do sleep 0.05; done ;;
    esac
  fi
  delta "$word"
  finish "echo $word" ;;
steer)
  # Holds the reply after its first output until the engine steers the
  # turn with a user message of priority `now` (each a line of
  # `$REC/steer-claude-<tag>`), then answers as
  # `$REC/steering-claude-<tag>` says: `accept` (default; like the pinned
  # release, the stream is aborted, the command starts, and the model goes
  # on with the steered message in view), `reject` (the command is
  # cancelled; the reply goes on), or `silent` (no answer; the run hangs
  # until stopped). `hold` accepts once the test opens the gate. It first
  # runs `$REC/action`, if any.
  if [ -f "$REC/action" ]; then
    action=$(cat "$REC/action")
    mcp 0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d4b04 "{\"method\":\"tools/call\",\"params\":{\"name\":\"croffle\",\"arguments\":{\"action\":\"$action\"}},\"jsonrpc\":\"2.0\",\"id\":2}"
  fi
  delta 'held 😀 '
  take
  case "$line" in *'"type":"user"'*) ;; *) exit 3 ;; esac
  case "$line" in *'"priority":"now"'*) ;; *) exit 3 ;; esac
  uuid=$(printf '%s\n' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
  [ -n "$uuid" ] || exit 3
  printf '%s\n' "$line" >> "$REC/steer-claude-$tag"
  how=$(cat "$REC/steering-claude-$tag" 2>/dev/null || printf accept)
  if [ "$how" = hold ]; then
    while [ ! -f "$REC/gate" ]; do sleep 0.05; done
    how=accept
  fi
  case "$how" in
  accept)
    say "{\"type\":\"result\",\"subtype\":\"error_during_execution\",\"is_error\":true,\"terminal_reason\":\"aborted_streaming\",\"queued_turn_count\":1,\"duration_ms\":1,\"num_turns\":1,\"session_id\":\"$session\"}"
    say "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$uuid\",\"state\":\"queued\"}"
    say "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$uuid\",\"state\":\"started\"}"
    delta "$(cat "$REC/steered" 2>/dev/null || printf steered)"
    say "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$uuid\",\"state\":\"completed\"}"
    finish 'steered' ;;
  reject)
    say "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$uuid\",\"state\":\"cancelled\"}"
    delta 'released'
    finish 'held 😀 released' ;;
  silent) exec sleep 30 ;;
  *) exit 1 ;;
  esac ;;
tool)
  action=$(cat "$REC/action")
  mcp 0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d4b04 "{\"method\":\"tools/call\",\"params\":{\"name\":\"croffle\",\"arguments\":{\"action\":\"$action\"}},\"jsonrpc\":\"2.0\",\"id\":2}"
  cp "$REC/mcp-claude-$tag" "$REC/tool-claude-$tag"
  delta 'tool done'
  finish 'tool done' ;;
toolfail)
  action=$(cat "$REC/action")
  mcp 0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d4b04 "{\"method\":\"tools/call\",\"params\":{\"name\":\"croffle\",\"arguments\":{\"action\":\"$action\"}},\"jsonrpc\":\"2.0\",\"id\":2}"
  cp "$REC/mcp-claude-$tag" "$REC/tool-claude-$tag"
  fail 429 ;;
pictures)
  # One assistant message with a picture block per line of
  # `$REC/pictures` (base64), after the words of `$REC/words`, if any. The
  # user's own message, whose pictures are no answer, is echoed first.
  words=$(cat "$REC/words")
  say "$line"
  [ -z "$words" ] || delta "$words"
  blocks=
  while IFS= read -r picture <&3; do
    case "$picture" in iVBORw0KGgo*) mime=image/png ;; *) mime=image/jpeg ;; esac
    blocks="$blocks${blocks:+,}{\"type\":\"image\",\"source\":{\"type\":\"base64\",\"media_type\":\"$mime\",\"data\":\"$picture\"}}"
  done 3< "$REC/pictures"
  say "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"content\":[$blocks]},\"parent_tool_use_id\":null,\"session_id\":\"$session\"}"
  finish "$words" ;;
tools)
  # One croffle call per line of `$REC/actions`, in order, each answer
  # appended to the record.
  n=0
  while IFS= read -r action <&3; do
    if [ "$action" = '@next' ]; then
      # Let the test choose the next call from the preceding result.
      while [ ! -f "$REC/gate" ]; do sleep 0.05; done
      action=$(cat "$REC/action")
    fi
    n=$((n + 1))
    mcp "0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d5$(printf '%03d' "$n")" "{\"method\":\"tools/call\",\"params\":{\"name\":\"croffle\",\"arguments\":{\"action\":\"$action\"}},\"jsonrpc\":\"2.0\",\"id\":$((n + 1))}"
    printf '%s\n' "$line" >> "$REC/tool-claude-$tag"
  done 3< "$REC/actions"
  delta 'tools done'
  finish 'tools done' ;;
loop|heed)
  # The croffle call of `$REC/action` over and over, each answer appended to
  # the record: `loop` whatever it is answered, `heed` until a call is
  # refused, which ends the reply.
  action=$(cat "$REC/action")
  delta 'Looping. '
  n=0
  while :; do
    n=$((n + 1))
    mcp "0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d8$(printf '%03d' "$n")" "{\"method\":\"tools/call\",\"params\":{\"name\":\"croffle\",\"arguments\":{\"action\":\"$action\"}},\"jsonrpc\":\"2.0\",\"id\":$((n + 1))}"
    printf '%s\n' "$line" >> "$REC/tool-claude-$tag"
    case "$plan $line" in 'heed '*'runaway: '*) break ;; esac
    [ "$n" -ne 1 ] || held loop
  done
  delta 'Stopped.'
  finish 'Looping. Stopped.' ;;
parallel)
  # One croffle call per line of `$REC/actions`, all sent before any answer
  # is read, each answer appended to the record as it comes. A steering
  # that comes meanwhile is recorded and started, with the calls still
  # waiting. The reply ends once every call is answered.
  n=0
  while IFS= read -r action <&3; do
    n=$((n + 1))
    say "{\"type\":\"control_request\",\"request_id\":\"0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d7$(printf '%03d' "$n")\",\"request\":{\"subtype\":\"mcp_message\",\"server_name\":\"croffle\",\"message\":{\"method\":\"tools/call\",\"params\":{\"name\":\"croffle\",\"arguments\":{\"action\":\"$action\"}},\"jsonrpc\":\"2.0\",\"id\":$((n + 1))}},\"flush\":true}"
  done 3< "$REC/actions"
  while [ "$n" -gt 0 ]; do
    take
    case "$line" in
    *'"type":"user"'*)
      uuid=$(printf '%s\n' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
      [ -n "$uuid" ] || exit 3
      printf '%s\n' "$line" >> "$REC/steer-claude-$tag"
      say "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$uuid\",\"state\":\"started\"}"
      delta 'steered ' ;;
    *)
      n=$((n - 1))
      printf '%s\n' "$line" >> "$REC/tool-claude-$tag" ;;
    esac
  done
  delta 'tools done'
  finish 'tools done' ;;
review)
  # The review's answer: `$REC/review` as JSON string content, or
  # `NO_CHANGE` without one.
  held review
  answer=$(cat "$REC/review" 2>/dev/null || printf NO_CHANGE)
  delta "$answer"
  finish "$answer" ;;
title)
  # A chat title, or a failed run without one.
  if answer=$(titled); then
    delta "$answer"
    finish "$answer"
  else
    fail 500
  fi ;;
deltas)
  # One text delta per line of `$REC/deltas-<tag>`, or else `$REC/deltas`
  # (JSON string content), or a croffle call for a line starting with `/`,
  # its answer appended to the record.
  pieces="$REC/deltas-$tag"
  [ -f "$pieces" ] || pieces="$REC/deltas"
  n=0
  while IFS= read -r piece <&3; do
    case "$piece" in
    /*)
      n=$((n + 1))
      mcp "0b8e6f0e-1f4a-4c1e-9a55-2f0e1c3d6$(printf '%03d' "$n")" "{\"method\":\"tools/call\",\"params\":{\"name\":\"croffle\",\"arguments\":{\"action\":\"$piece\"}},\"jsonrpc\":\"2.0\",\"id\":$((n + 1))}"
      printf '%s\n' "$line" >> "$REC/tool-claude-$tag" ;;
    !) fail 500; exit 0 ;;
    *) delta "$piece" ;;
    esac
  done 3< "$pieces"
  finish done ;;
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
    pub(crate) fn new() -> Self {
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
    /// `hang`, `stream`, `gate` (holds the reply until
    /// [`Fakes::open_gate`]; in Claude Code after [`Fakes::hold`], only
    /// the runs it names), `echo` (Claude only, answers `echo <word>` to a
    /// message with `[[<word>]]`, holding only the runs [`Fakes::hold`]
    /// names), `steer` (holds the reply until the engine
    /// steers the turn, answering as [`Fakes::steering`] says; in Claude
    /// Code after running [`Fakes::action`], if set), `tool` (runs
    /// [`Fakes::action`]), `toolfail` (runs
    /// [`Fakes::action`], then fails as `limit`), `tools` (runs
    /// [`Fakes::actions`]), `parallel` (runs [`Fakes::actions`] all at
    /// once, taking steering meanwhile), `loop` (runs [`Fakes::action`] over
    /// and over without end), `heed` (the same until a call is refused,
    /// then ends the reply), `pictures` (answers [`Fakes::pictures`]), `web`
    /// (search, read, failed search), `webfail` (limit after search starts),
    /// `searches` (as many as [`Fakes::searches`] says), `spent` (the same,
    /// then runs [`Fakes::action`]),
    /// `helper` (runs [`Fakes::helper`]), `deltas`
    /// (streams [`Fakes::deltas`]), `leak`, or `lost`
    /// (forgets the resumed session). `overflow` exceeds a resumed
    /// context only. Codex `measured` supports manual compaction,
    /// `auto-native` reports one mid-turn, `auto-native-many` reports two
    /// with duplicate, stale and failed notifications, `native-broken` fails and
    /// `native-hang` hangs after one, `reject-compact` refuses
    /// it, and `tooloverflow` overflows after a tool call. `metered` reports
    /// the tokens of two calls, and Claude `metered-hang` those of one before
    /// it hangs. Claude `metered-side` and Codex `metered-compact` also make
    /// a call beside the conversation and save their own accounts. Claude `hot`
    /// reports heavy cache use and holds a `/compact` fork until
    /// [`Fakes::open_gate`].
    /// A one-shot review (a Codex
    /// `ephemeral` thread, a Claude run without the croffle server)
    /// answers [`Fakes::review`] unless [`Fakes::plan_model`] says
    /// otherwise.
    pub fn plan(&self, provider: &str, token: &str, plan: &str) {
        fs::write(
            self.rec().join(format!("plan-{provider}-{}", tag(token))),
            plan,
        )
        .expect("write plan");
    }

    /// The ID a new session reports for this account, without changing the
    /// ID an explicit resume asks for. Defaults to the per-account fixture.
    pub fn session(&self, provider: &str, token: &str, remote: &str) {
        fs::write(
            self.rec()
                .join(format!("session-{provider}-{}", tag(token))),
            remote,
        )
        .expect("write session ID");
    }

    /// Like [`Fakes::plan`], for runs of `model` only (empty for the CLI's
    /// default), reviews included; it wins over the account's plan once
    /// the session is open, so `lost` does not apply.
    pub fn plan_model(&self, provider: &str, token: &str, model: &str, plan: &str) {
        let model = if model.is_empty() { "-" } else { model };
        fs::write(
            self.rec()
                .join(format!("plan-{provider}-{}-{model}", tag(token))),
            plan,
        )
        .expect("write model plan");
    }

    /// The helper calls a `helper` plan makes, one argv each (without the
    /// `croffle` program name).
    pub fn helper(&self, calls: &[&[&str]]) {
        let lines: Vec<String> = calls.iter().map(|call| call.join("\t")).collect();
        fs::write(self.rec().join("helper"), lines.join("\n") + "\n").expect("write helper calls");
    }

    /// The text deltas a `deltas` plan streams, in order; each is JSON
    /// string content on one line, a tool action when it starts with `/`,
    /// or `!`, which fails the turn there.
    pub fn deltas(&self, pieces: &[&str]) {
        fs::write(self.rec().join("deltas"), pieces.join("\n") + "\n").expect("write deltas");
    }

    /// Like [`Fakes::deltas`], for the account holding `token` only; it
    /// wins over [`Fakes::deltas`] for that account.
    pub fn deltas_for(&self, token: &str, pieces: &[&str]) {
        fs::write(
            self.rec().join(format!("deltas-{}", tag(token))),
            pieces.join("\n") + "\n",
        )
        .expect("write account deltas");
    }

    /// The pictures a `pictures` plan answers with, in order and each in
    /// base64, and the words before them, empty for none.
    pub fn pictures(&self, words: &str, pictures: &[&str]) {
        fs::write(self.rec().join("words"), escaped(words)).expect("write words");
        fs::write(self.rec().join("pictures"), pictures.join("\n") + "\n").expect("write pictures");
    }

    /// What an accepted `steer` run says after the steering, `steered` unless
    /// set.
    pub fn steered(&self, words: &str) {
        fs::write(self.rec().join("steered"), words).expect("write steered words");
    }

    /// How every later `steer` run of `provider` answers the engine's
    /// steering of the account holding `token`: `accept` (the default),
    /// `hold` (accepts after [`Fakes::open_gate`]), `reject`, `garbled`
    /// (Codex only; neither), or `silent` (no answer until the run is
    /// stopped).
    pub fn steering(&self, provider: &str, token: &str, answer: &str) {
        fs::write(
            self.rec()
                .join(format!("steering-{provider}-{}", tag(token))),
            answer,
        )
        .expect("write steering answer");
    }

    /// Lets every `gate` run waiting now or later finish its reply.
    pub fn open_gate(&self) {
        fs::write(self.rec().join("gate"), "").expect("open gate");
    }

    /// Makes a Claude Code `gate` or `echo` run hold its reply only when the
    /// user message line it reads, as the engine sent it, holds `text`.
    pub fn hold(&self, text: &str) {
        fs::write(self.rec().join("hold"), text).expect("write hold");
    }

    /// Every Claude Code chat turn that reached its user message since
    /// the last [`Fakes::forget_runs`], each with the message text it was
    /// sent and its guidance (the `--append-system-prompt` value), in no
    /// fixed order: unlike `turn-claude-<account>`, runs of one account at
    /// the same time keep their own.
    pub fn runs(&self) -> Vec<(String, String)> {
        let mut runs = Vec::new();
        for entry in fs::read_dir(self.rec()).expect("read record directory") {
            let name = entry
                .expect("record entry")
                .file_name()
                .into_string()
                .expect("UTF-8 record name");
            let Some(run) = name
                .strip_prefix("run-claude-")
                .and_then(|rest| rest.strip_suffix("-turn"))
            else {
                continue;
            };
            let line = self.record(&name);
            let message: Value = serde_json::from_str(line.trim_end()).expect("JSON turn record");
            let prompt = message["message"]["content"]
                .as_str()
                .expect("prompt text")
                .to_owned();
            runs.push((prompt, self.record(&format!("run-claude-{run}-skill"))));
        }
        runs
    }

    /// Forgets the runs [`Fakes::runs`] answers so far.
    pub fn forget_runs(&self) {
        for entry in fs::read_dir(self.rec()).expect("read record directory") {
            let path = entry.expect("record entry").path();
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("run-"))
            {
                fs::remove_file(path).expect("remove run record");
            }
        }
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

    /// Makes the fake `provider` report `pages` of models for the account
    /// holding `token`, in its own catalog wire: Codex `model/list` pages
    /// linked by `nextCursor`, Claude Code one `initialize` list (the
    /// pages joined) with a `default` row for the default model.
    pub fn models(&self, provider: &str, token: &str, pages: &[&[Model<'_>]]) {
        let wire = if provider == "codex" {
            let last = pages.len().saturating_sub(1);
            let lines: Vec<String> = pages
                .iter()
                .enumerate()
                .map(|(n, page)| {
                    let next = if n < last {
                        Value::String(format!("page-{}", n + 2))
                    } else {
                        Value::Null
                    };
                    json!({
                        "data": page.iter().map(Model::codex).collect::<Vec<_>>(),
                        "nextCursor": next,
                    })
                    .to_string()
                })
                .collect();
            lines.join("\n") + "\n"
        } else {
            let mut rows = Vec::new();
            for model in pages.iter().flat_map(|page| page.iter()) {
                if model.default {
                    rows.insert(
                        0,
                        json!({
                            "value": "default",
                            "resolvedModel": model.id,
                            "displayName": "Default (recommended)",
                            "description": "",
                            "supportsEffort": !model.efforts.is_empty(),
                            "supportedEffortLevels": model.efforts,
                            "supportsFastMode": model.fast,
                        }),
                    );
                }
                rows.push(model.claude());
            }
            Value::Array(rows).to_string()
        };
        self.models_wire(provider, token, &wire);
    }

    /// Writes the catalog the fake `provider` answers for the account
    /// holding `token` as it is: for Codex one `model/list` result per
    /// line, for Claude Code the JSON array of `initialize` models; `fail`
    /// makes the probe end without an answer.
    pub fn models_wire(&self, provider: &str, token: &str, wire: &str) {
        fs::write(
            self.rec().join(format!("models-{provider}-{}", tag(token))),
            wire,
        )
        .expect("write models");
    }

    /// Catalog probes of `provider` so far, one `<account> catalog` line
    /// each; a probe never starts a thread or a turn.
    pub fn probes(&self, provider: &str) -> Vec<String> {
        self.lines(&format!("catalog-{provider}"))
    }

    /// The tool action a `tool` plan asks the engine to run.
    pub fn action(&self, action: &str) {
        fs::write(self.rec().join("action"), action).expect("write action");
    }

    /// The tool actions a `tools` plan asks the engine to run, one call
    /// each in order, or a `parallel` plan all at once; each answer is a
    /// line of the `tool-<provider>-<tag>` record, as it comes.
    /// In Claude Code's `tools` plan, `@next` waits for [`Fakes::open_gate`]
    /// and runs [`Fakes::action`] (set it with [`escaped`] after reading the result).
    pub fn actions(&self, actions: &[String]) {
        let lines: Vec<String> = actions.iter().map(|action| escaped(action)).collect();
        fs::write(self.rec().join("actions"), lines.join("\n") + "\n").expect("write actions");
    }

    /// The tool actions of every later turn that answers a friend or a shared
    /// room, one call each in order; each answer is a line of the
    /// `people-codex-<tag>` record. The turn's request is recorded, and its
    /// final answer set and held, like a one-shot review's.
    pub fn people(&self, actions: &[String]) {
        let lines: String = actions
            .iter()
            .map(|action| escaped(action) + "\n")
            .collect();
        fs::write(self.rec().join("people-actions"), lines).expect("write people actions");
    }

    pub fn ask_owner(&self, draft: &str) {
        let args = json!({"text":"Would you like me to check with them?", "draft":draft});
        self.people(&[format!("/ask_owner {args}")]);
    }

    /// What every later turn that answers a friend or a shared room writes
    /// after its [`Fakes::people`] calls instead of [`Fakes::review`], one text
    /// delta each: `@hold` waits like a held review, `@pause` 50 ms, `@message` begins another
    /// message, and one that starts with `/` is a tool call.
    pub fn people_pieces(&self, pieces: &[&str]) {
        let lines: String = pieces.iter().map(|piece| escaped(piece) + "\n").collect();
        fs::write(self.rec().join("people-pieces"), lines).expect("write people pieces");
    }

    /// How many native web searches a `searches` plan reports, all at once;
    /// the first five fail.
    pub fn searches(&self, count: usize) {
        fs::write(self.rec().join("searches"), count.to_string()).expect("write searches");
    }

    /// Pauses a loop after its first answer until the test has queued
    /// another message, even when the whole burst would finish in one poll.
    pub fn hold_loop(&self) {
        self.set_hold("loop", true);
    }

    pub fn release_loop(&self) {
        self.set_hold("loop", false);
    }

    /// What every later one-shot review answers; `NO_CHANGE` until set.
    /// Each review's request is a line of the `review-<provider>-<tag>`
    /// record.
    pub fn review(&self, answer: &str) {
        fs::write(self.rec().join("review"), escaped(answer)).expect("write review");
    }

    /// Holds the answer of every one-shot review until
    /// [`Fakes::release_review`]; its request is recorded first.
    pub fn hold_review(&self) {
        self.set_hold("review", true);
    }

    pub fn release_review(&self) {
        self.set_hold("review", false);
    }

    /// What every later helper run that names a new chat answers; it fails
    /// until set. These runs leave only their request, a line of the
    /// `title-<provider>-<tag>` record, and a line of
    /// `titled-<provider>-<tag>` once they read their answer.
    pub fn title(&self, answer: &str) {
        fs::write(self.rec().join("title"), escaped(answer)).expect("write title");
    }

    /// Holds the answer of every run that names a chat until
    /// [`Fakes::release_titles`]; its request is recorded first.
    pub fn hold_titles(&self) {
        self.set_hold("title", true);
    }

    pub fn release_titles(&self) {
        self.set_hold("title", false);
    }

    fn set_hold(&self, what: &str, held: bool) {
        let path = self.rec().join(format!("{what}-hold"));
        if held {
            fs::write(path, "").expect("hold answers");
        } else {
            fs::remove_file(path).expect("release answers");
        }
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

    /// What each run of `provider` that reached its turn ran with, in
    /// order: `<account> <model> <effort> <fast>`, `-` for the CLI's
    /// default model, Auto effort, and Fast mode off.
    pub fn tuning(&self, provider: &str) -> Vec<String> {
        self.lines(&format!("tuning-{provider}"))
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

/// `text` as the content of a JSON string, for the fakes to embed in the
/// JSON lines they print.
pub fn escaped(text: &str) -> String {
    let quoted = serde_json::to_string(text).expect("JSON string");
    quoted[1..quoted.len() - 1].to_owned()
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

async fn rows(pool: &PgPool, table: &str) -> Vec<String> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT t::text FROM {table} t"
    )))
    .fetch_all(pool)
    .await
    .expect("read table rows")
}

/// Fails if a model picked for one message is kept anywhere but in the
/// usage records of the runs it chose.
pub async fn assert_not_saved(pool: &PgPool, models: &[&str]) {
    let tables = tables(pool).await;
    assert!(tables.iter().any(|table| table == "croffle.settings"));
    let usage = ["croffle.ai_usage", "croffle.ai_usage_parts"];
    for table in tables.iter().filter(|t| !usage.contains(&t.as_str())) {
        for row in &rows(pool, table).await {
            for model in models {
                assert!(!row.contains(model), "{model} saved in {table}");
            }
        }
    }
}

/// Fails if any of `needles` (or its hex encoding, as `bytea` renders)
/// appears in any row of any table, or in any of `logs`. The AI account
/// and settings tables must exist so the scan is never vacuous.
pub async fn assert_no_secret(pool: &PgPool, logs: &[String], needles: &[&str]) {
    let tables = tables(pool).await;
    for required in [
        "croffle.ai_accounts",
        "croffle.settings",
        "croffle.event_records",
    ] {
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
        for row in &rows(pool, table).await {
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
