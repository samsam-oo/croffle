/**
 * Fake vendor CLIs for the end-to-end demo (web/e2e/demo.mjs).
 *
 * `installFakeClis(dir)` writes POSIX `sh` stand-ins for `codex` and
 * `claude` into `dir`, which the demo's engine searches as its PATH. They
 * know only the sign-in and status commands the engine runs, the model
 * listing of each CLI's control protocol, plus a scripted Claude Code chat
 * turn, and exit 64 on anything else, so no model request or network
 * access can happen through them. Every value they print or store is
 * fabricated and matches no real token format or model:
 *
 * - `codex login --device-auth` checks that CODEX_HOME exists (the real CLI
 *   refuses a missing one), prints the device page and a one-time code, and
 *   then waits until the engine stops it (or a minute passes). It signs in
 *   only once `approveCodex(dir)` has run, as the user approving the code
 *   would: it then writes a fabricated `auth.json` into CODEX_HOME and
 *   succeeds. `codex login status` reports "Not logged in" unless an
 *   `auth.json` exists in CODEX_HOME.
 * - `codex app-server --listen stdio://` answers `initialize`, takes
 *   `initialized`, reports the account of `account/read` (none without an
 *   `auth.json`, and never an e-mail address), and lists `CODEX_MODELS`
 *   plus one hidden model for `model/list`; it then exits when its stdin
 *   closes. Any other request, such as a thread or a turn, fails it, so no
 *   Codex chat turn is answered.
 * - `claude auth login --claudeai` prints a sign-in link whose redirect is
 *   the vendor's code page, reads one line from stdin, and on exactly
 *   `CLAUDE_CODE` writes a fabricated credential into CLAUDE_CONFIG_DIR;
 *   any other code fails the sign-in. `claude auth status --json` answers
 *   like the real CLI, without an e-mail address.
 * - `claude -p` with the engine's stream-json flags answers the
 *   `initialize` control request with `CLAUDE_MODELS` in the CLI's model
 *   list (its "default" entry naming the default model) and the account's
 *   token source ("none" signed out). Closing stdin then ends it without a
 *   turn, as the model listing does. Signed in, a user message instead
 *   plays one synthetic turn of the CLI's stream-json protocol: it streams
 *   back the message's text, plus the `--model`, the `--effort`, and Fast
 *   mode (`--settings` with `"fastMode":true`) the engine passed
 *   (`fakeReply`), reporting `CLAUDE_SESSION` (or the `--resume` session)
 *   and success; then it exits when its stdin closes. It never calls the
 *   `croffle` tool. Signed out, or with any other input, it fails the turn.
 *   In a group turn whose bot (the `you` line of the `<croffle-group>`
 *   block) and current message (all after the block and any
 *   `<croffle-skills>` block, without leading `@` mentions) are a `RELAY`
 *   pair, it streams that bot's scripted reply as it is instead. A group
 *   message holding `ROLL_CALL` is answered with only `bot: message` and
 *   what was passed, as `fakeReply` adds it, not the whole room; one
 *   holding `HOLD` with `bot: message` after `HOLD_SECONDS`, long enough
 *   to stop it. Two of the engine's own prompts, sent outside any chat, are
 *   answered instead of echoed: the one naming a new chat with
 *   `fakeTitle` of its opening message, and the one organizing chats with
 *   one folder `INVOICES.folder` of every chat whose title, bots, or
 *   messages hold `INVOICES.word`, or none.
 */
import fs from "node:fs/promises";
import path from "node:path";

/** The device page and one-time code the fake Codex shows. */
export const CODEX_URL = "https://auth.openai.com/codex/device";
export const CODEX_CODE = "E2EK-7QW4P";
/** The sign-in link the fake Claude Code shows and the code it accepts. */
export const CLAUDE_URL =
  "https://claude.com/cai/oauth/authorize?code=true&client_id=00000000-e2e0-4000-8000-000000000000&response_type=code&redirect_uri=https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback&scope=user%3Ainference&code_challenge=RTJFRmFrZUNoYWxsZW5nZQ&code_challenge_method=S256&state=e2eFakeState";
export const CLAUDE_CODE = "e2eFakeCode#e2eFakeState";
/** The fabricated credential the fake Claude Code stores on success. */
export const CLAUDE_CREDENTIAL = "fake-e2e-cred-5b2d91";
/** The fabricated credential the fake Codex stores once approved. */
export const CODEX_CREDENTIAL = "fake-e2e-codex-3c7a40";
/** The file in the fakes' directory that lets the fake Codex sign in. */
const CODEX_APPROVAL = "codex-approved";
/** The session id the fake Claude Code reports for a new chat turn. */
export const CLAUDE_SESSION = "0e2e0000-0000-4000-8000-00000000c1a0";
/**
 * The fake Claude Code's scripted group replies: to the user's message
 * `prompt`, each bot named in `replies` answers with exactly its reply.
 */
export const RELAY = Object.freeze({
  prompt: "Scout한테 뭐 하는지 물어봐",
  replies: Object.freeze({
    croffle: "@Scout 뭐 하고 있어?",
    Scout: "@croffle 할 일 목록을 정리하고 있어.",
  }),
});

/** The `case` branches of the fake Claude Code's scripted group replies. */
function relayCases() {
  return Object.entries(RELAY.replies)
    .map(([bot, reply]) => `'${bot}|${RELAY.prompt}') text='${reply}' ;;`)
    .join("\n");
}

/**
 * A word that has the fake Claude Code answer a group message short, so
 * that replies to several bots stay small and tell their speakers apart.
 */
export const ROLL_CALL = "e2eroll";

/** A word that has the fake Claude Code wait before it answers a group. */
export const HOLD = "e2ehold";
/** The first line of the engine's prompt naming a new chat (ai/assist). */
const TITLE_PROMPT = "Name a new Croffle chat from its opening message.";
/** The first line of the engine's prompt filing chats into folders. */
const ORGANIZE_PROMPT = "This is a multi-chat organization batch,";

/**
 * The name the fake Claude Code gives a chat opened with `opening`, with
 * the `--model` the engine passed, if any. An opening message with
 * characters JSON escapes, or longer than `TITLED_CHARS`, gets none, so its
 * chat keeps showing the message.
 */
export function fakeTitle(opening, model = "") {
  return `About ${opening}${model === "" ? "" : ` on ${model}`}`;
}
/** The longest opening message the fake names a chat after. */
const TITLED_CHARS = 50;

/**
 * How the fake Claude Code organizes chats: those whose title, bots, or
 * messages hold `word` (in lower case) go into the folder `folder`, every
 * other chat into none.
 */
export const INVOICES = Object.freeze({ word: "invoice", folder: "Invoices" });

/** How long a `HOLD` reply waits, longer than any step's wait for a stop. */
const HOLD_SECONDS = 25;

/** A synthetic catalog entry, as the engine reports it to the app. */
const model = (id, label, efforts, fast, isDefault) =>
  Object.freeze({
    id,
    label,
    efforts: Object.freeze(efforts),
    fast,
    default: isDefault,
  });

/**
 * The models the fake Claude Code lists, in its order: the CLI's default
 * with a few efforts, one with more efforts and Fast mode, and one without
 * effort levels or Fast mode.
 */
export const CLAUDE_MODELS = Object.freeze([
  model("e2e-steady", "E2E Steady", ["low", "medium", "high"], false, true),
  model(
    "e2e-swift",
    "E2E Swift",
    ["low", "medium", "high", "max"],
    true,
    false,
  ),
  model("e2e-plain", "E2E Plain", [], false, false),
]);

/**
 * The visible models the fake Codex lists, in its order: one with Fast
 * mode, then the CLI's default without it.
 */
export const CODEX_MODELS = Object.freeze([
  model(
    "e2e-prime",
    "E2E Prime",
    ["low", "medium", "high", "max"],
    true,
    false,
  ),
  model("e2e-base", "E2E Base", ["low", "medium", "high"], false, true),
]);

/** A model the fake Codex lists as hidden, which the app must not offer. */
export const CODEX_HIDDEN = "e2e-hidden";

/**
 * The `initialize` result of the fake Claude Code: its model list in the
 * CLI's shape, where the "default" entry names the default model and a
 * model without levels says it has no effort, and the token source, which
 * the script fills in where `@SOURCE@` stands.
 */
function claudeInitialize() {
  const steady = CLAUDE_MODELS.find((entry) => entry.default);
  const models = [
    {
      value: "default",
      resolvedModel: steady.id,
      displayName: "Default (recommended)",
      supportedEffortLevels: steady.efforts,
      supportsFastMode: steady.fast,
    },
    ...CLAUDE_MODELS.map((entry) => ({
      value: entry.id,
      resolvedModel: entry.id,
      displayName: entry.label,
      description: "Synthetic e2e model",
      // Levels of a model without effort must be ignored.
      ...(entry.efforts.length === 0
        ? { supportsEffort: false, supportedEffortLevels: ["low"] }
        : { supportsEffort: true, supportedEffortLevels: entry.efforts }),
      supportsFastMode: entry.fast,
    })),
  ];
  return JSON.stringify({ models, account: { tokenSource: "@SOURCE@" } });
}

/** The `model/list` result of the fake Codex, in the CLI's shape. */
function codexModels() {
  const entry = (id, label, efforts, { fast, isDefault, hidden }) => ({
    id,
    model: id,
    displayName: label,
    description: "Synthetic e2e model",
    hidden,
    isDefault,
    supportedReasoningEfforts: efforts.map((reasoningEffort) => ({
      reasoningEffort,
      description: "",
    })),
    defaultReasoningEffort: efforts[0] ?? null,
    serviceTiers: fast
      ? [{ id: "priority", name: "Fast", description: "" }]
      : [],
    additionalSpeedTiers: [],
  });
  return JSON.stringify({
    data: [
      ...CODEX_MODELS.map((listed) =>
        entry(listed.id, listed.label, listed.efforts, {
          fast: listed.fast,
          isDefault: listed.default,
          hidden: false,
        }),
      ),
      entry(CODEX_HIDDEN, "E2E Hidden", ["low"], {
        fast: true,
        isDefault: false,
        hidden: true,
      }),
    ],
    nextCursor: null,
  });
}

/**
 * The fake Claude Code's reply to `text`: the text itself, followed by
 * what the engine passed of `--model`, `--effort`, and Fast mode, such as
 * `text (model opus, effort high, fast)`.
 */
export function fakeReply(
  text,
  { model = "", effort = "", fast = false } = {},
) {
  const passed = [
    ...(model === "" ? [] : [`model ${model}`]),
    ...(effort === "" ? [] : [`effort ${effort}`]),
    ...(fast ? ["fast"] : []),
  ];
  return passed.length === 0 ? text : `${text} (${passed.join(", ")})`;
}

/**
 * Values that must never reach the engine's logs: the sign-in link and
 * codes are shown only to the device that started the sign-in, and the
 * credential stays in the profile directory.
 */
export const SIGN_IN_VALUES = Object.freeze([
  CODEX_CODE,
  "e2eFakeCode",
  "e2eFakeState",
  "code_challenge",
  CLAUDE_CREDENTIAL,
  CODEX_CREDENTIAL,
]);

/** The fake `codex`, signing in once `approval` exists. */
const codex = (approval) => `#!/bin/sh
home=\${CODEX_HOME:-/nonexistent}
case "\${1:-} \${2:-}" in
"login status")
  if [ -f "$home/auth.json" ]; then
    printf 'Logged in using ChatGPT\\n' >&2
    exit 0
  fi
  printf 'Not logged in\\n' >&2
  exit 1 ;;
"app-server --listen")
  [ "\${3:-}" = "stdio://" ] || exit 64
  # The JSON-RPC id of a request line, answered with the same id.
  id() { printf '%s\\n' "$1" | sed -nE 's/.*"id":([0-9]+)[,}].*/\\1/p'; }
  IFS= read -r line || exit 1
  case "$line" in *'"method":"initialize"'*) ;; *) exit 1 ;; esac
  printf '{"id":%s,"result":{"userAgent":"e2e-fake"}}\\n' "$(id "$line")"
  IFS= read -r line || exit 1
  case "$line" in *'"method":"initialized"'*) ;; *) exit 1 ;; esac
  while IFS= read -r line; do
    case "$line" in
    *'"method":"account/read"'*)
      if [ -f "$home/auth.json" ]; then
        account='{"type":"chatgpt","planType":"plus"}'
      else
        account=null
      fi
      printf '{"id":%s,"result":{"account":%s,"requiresOpenaiAuth":true}}\\n' "$(id "$line")" "$account" ;;
    *'"method":"model/list"'*)
      [ -f "$home/auth.json" ] || exit 1
      printf '{"id":%s,"result":%s}\\n' "$(id "$line")" '${codexModels()}' ;;
    *) exit 1 ;;
    esac
  done
  exit 0 ;;
"login --device-auth")
  [ -d "$home" ] || { printf 'path does not exist\\n' >&2; exit 1; }
  printf '\\nWelcome to Codex\\n\\n'
  printf '1. Open this link in your browser and sign in to your account\\n   %s\\n\\n' '${CODEX_URL}'
  printf '2. Enter this one-time code (expires in 15 minutes)\\n   %s\\n\\n' '${CODEX_CODE}'
  n=0
  while [ "$n" -lt 60 ]; do
    if [ -f '${approval}' ]; then
      umask 077
      printf '{"tokens":{"access_token":"%s"}}\\n' '${CODEX_CREDENTIAL}' > "$home/auth.json"
      printf 'Successfully logged in\\n'
      exit 0
    fi
    sleep 1
    n=$((n + 1))
  done
  exit 1 ;;
esac
exit 64
`;

const claude = () => `#!/bin/sh
home=\${CLAUDE_CONFIG_DIR:-/nonexistent}
cred="$home/.credentials.json"
case "\${1:-} \${2:-} \${3:-}" in
"auth status --json")
  if [ -f "$cred" ]; then
    printf '{\\n  "loggedIn": true,\\n  "authMethod": "claude.ai",\\n  "apiProvider": "firstParty"\\n}\\n'
    exit 0
  fi
  printf '{\\n  "loggedIn": false,\\n  "authMethod": "none",\\n  "apiProvider": "firstParty"\\n}\\n'
  exit 1 ;;
"auth login --claudeai")
  [ -d "$home" ] || exit 1
  printf 'Opening browser to sign in\\n'
  printf "If the browser didn't open, visit: %s\\n" '${CLAUDE_URL}'
  printf 'Paste code here if prompted > '
  IFS= read -r code || exit 1
  [ "$code" = '${CLAUDE_CODE}' ] || { printf 'Invalid code\\n'; exit 1; }
  umask 077
  printf '{"claudeAiOauth":{"accessToken":"%s","scopes":["user:inference"]}}\\n' '${CLAUDE_CREDENTIAL}' > "$cred"
  printf 'Login successful.\\n'
  exit 0 ;;
esac
[ "\${1:-}" = "-p" ] || exit 64
case " $* " in
*" --input-format stream-json --output-format stream-json "*) ;;
*) exit 64 ;;
esac
model=
effort=
fast=
session=${CLAUDE_SESSION}
for arg do
  case "$arg" in
  --model=*) model=\${arg#--model=} ;;
  --effort=*) effort=\${arg#--effort=} ;;
  --settings=*'"fastMode":true'*) fast=1 ;;
  --resume=*) session=\${arg#--resume=} ;;
  esac
done
IFS= read -r line || exit 1
case "$line" in
*'"subtype":"initialize"'*) ;;
*) exit 1 ;;
esac
request=$(printf '%s\\n' "$line" | sed -nE 's/.*"request_id":"([A-Za-z0-9_-]+)".*/\\1/p')
[ -n "$request" ] || exit 1
if [ -f "$cred" ]; then source=oauth; else source=none; fi
printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":%s}}\\n' "$request" '${claudeInitialize().replace("@SOURCE@", `'"$source"'`)}'
# The model listing closes stdin here, without a turn.
IFS= read -r line || exit 0
[ -f "$cred" ] || exit 1
case "$line" in
*'"type":"user"'*) ;;
*) exit 1 ;;
esac
# The message text stays JSON-escaped, so it goes back into JSON as it is.
text=$(printf '%s\\n' "$line" | sed -nE 's/.*"content":"(([^"\\\\]|\\\\.)*)".*/\\1/p')
[ -n "$text" ] || exit 1
passed=
[ -z "$model" ] || passed="model $model"
[ -z "$effort" ] || passed="\${passed:+$passed, }effort $effort"
[ -z "$fast" ] || passed="\${passed:+$passed, }fast"
# A group turn's bot is named by the block's "you" line, and the user's
# current message is everything after the block and the enabled skills'
# block a turn may carry, as a direct turn does.
you=$(printf '%s\\n' "$text" | sed -nE 's/.*\\\\"you\\\\":[{]\\\\"id\\\\":[0-9]+,\\\\"name\\\\":\\\\"([^"\\\\]*)\\\\".*/\\1/p')
asked=\${text##*'</croffle-group>\\n\\n'}
asked=\${asked#'<croffle-skills>'*'</croffle-skills>\\n\\n'}
# A message to several participants may still start with their mentions.
while :; do
  case "$asked" in
  @*' '*) asked=\${asked#*' '} ;;
  *) break ;;
  esac
done
hold=
case "$text" in
'${TITLE_PROMPT}'*)
  # The last line holds the opening message in JSON, escaped once more here.
  opening=\${text##*'{\\"opening_message\\":\\"'}
  opening=\${opening%'\\"}'*}
  case "$opening" in
  *\\\\*) exit 1 ;;
  esac
  [ "\${#opening}" -le ${TITLED_CHARS} ] || exit 1
  text="About $opening\${model:+ on $model}" you= asked= passed= ;;
'${ORGANIZE_PROMPT}'*)
  # One line per chat: its number, then what is known of it in JSON.
  picks=$(printf '%s\\n' "$text" | awk '{
    count = split($0, lines, /\\\\n/)
    for (i = 1; i <= count; i++)
      if (tolower(lines[i]) ~ /^[0-9]+: .*${INVOICES.word}/) {
        split(lines[i], chat, ":")
        picks = picks (picks == "" ? "" : ",") chat[1]
      }
    print picks
  }')
  if [ -n "$picks" ]; then
    text='{\\"folders\\":[{\\"title\\":\\"${INVOICES.folder}\\",\\"chats\\":['"$picks"']}]}'
  else
    text='{\\"folders\\":[]}'
  fi
  you= asked= passed= ;;
esac
case "$you|$asked" in
${relayCases()}
*)
  if [ -n "$you" ]; then
    case "$asked" in
    *'${HOLD}'*) hold=1 text="$you: $asked" passed= ;;
    *'${ROLL_CALL}'*) text="$you: $asked" ;;
    esac
  fi
  [ -z "$passed" ] || text="$text ($passed)" ;;
esac
printf '{"type":"system","subtype":"init","session_id":"%s"}\\n' "$session"
[ -z "$hold" ] || sleep ${HOLD_SECONDS}
printf '{"type":"stream_event","parent_tool_use_id":null,"session_id":"%s","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"%s"}}}\\n' "$session" "$text"
printf '{"type":"result","subtype":"success","is_error":false,"session_id":"%s"}\\n' "$session"
cat >/dev/null
exit 0
`;

/** Writes the fake `codex` and `claude` into `dir` (0700 scripts). */
export async function installFakeClis(dir) {
  const approval = path.join(dir, CODEX_APPROVAL);
  if (approval.includes("'")) {
    throw new Error("the fakes' directory must not contain a quote");
  }
  // The catalogs are embedded in single quotes and printf formats.
  if (/['%\\]/u.test(claudeInitialize() + codexModels())) {
    throw new Error("the fake catalogs must not contain ' % or \\");
  }
  // The scripted group replies are embedded in single quotes and JSON
  // strings, and each pair is matched as `bot|prompt`.
  const scripted = [RELAY.prompt, ...Object.entries(RELAY.replies).flat()];
  if (scripted.some((value) => /['"\\|]/u.test(value))) {
    throw new Error("the scripted group replies must not contain ' \" \\ or |");
  }
  for (const [name, script] of [
    ["codex", codex(approval)],
    ["claude", claude()],
  ]) {
    await fs.writeFile(path.join(dir, name), script, { mode: 0o700 });
  }
}

/**
 * Lets the fake Codex in `dir` sign in: its waiting and every later
 * device sign-in succeed.
 */
export async function approveCodex(dir) {
  await fs.writeFile(path.join(dir, CODEX_APPROVAL), "", { mode: 0o600 });
}
