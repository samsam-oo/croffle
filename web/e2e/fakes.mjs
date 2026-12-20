/**
 * Fake vendor CLIs for the end-to-end demo (web/e2e/demo.mjs).
 *
 * `installFakeClis(dir)` writes POSIX `sh` stand-ins for `codex` and
 * `claude` into `dir`, which the demo's engine searches as its PATH. They
 * know only the sign-in and status commands the engine runs and exit 64 on
 * anything else, so no chat turn, model request, or network access can
 * happen through them. Every value they print or store is fabricated and
 * matches no real token format:
 *
 * - `codex login --device-auth` checks that CODEX_HOME exists (the real CLI
 *   refuses a missing one), prints the device page and a one-time code, and
 *   then waits, never signing in, until the engine stops it (or a minute
 *   passes). `codex login status` reports "Not logged in" unless an
 *   `auth.json` exists in CODEX_HOME.
 * - `claude auth login --claudeai` prints a sign-in link whose redirect is
 *   the vendor's code page, reads one line from stdin, and on exactly
 *   `CLAUDE_CODE` writes a fabricated credential into CLAUDE_CONFIG_DIR;
 *   any other code fails the sign-in. `claude auth status --json` answers
 *   like the real CLI, without an e-mail address.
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
]);

const CODEX = `#!/bin/sh
home=\${CODEX_HOME:-/nonexistent}
case "\${1:-} \${2:-}" in
"login status")
  if [ -f "$home/auth.json" ]; then
    printf 'Logged in using ChatGPT\\n' >&2
    exit 0
  fi
  printf 'Not logged in\\n' >&2
  exit 1 ;;
"login --device-auth")
  [ -d "$home" ] || { printf 'path does not exist\\n' >&2; exit 1; }
  printf '\\nWelcome to Codex\\n\\n'
  printf '1. Open this link in your browser and sign in to your account\\n   %s\\n\\n' '${CODEX_URL}'
  printf '2. Enter this one-time code (expires in 15 minutes)\\n   %s\\n\\n' '${CODEX_CODE}'
  n=0
  while [ "$n" -lt 60 ]; do
    sleep 1
    n=$((n + 1))
  done
  exit 1 ;;
esac
exit 64
`;

const CLAUDE = `#!/bin/sh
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
exit 64
`;

/** Writes the fake `codex` and `claude` into `dir` (0700 scripts). */
export async function installFakeClis(dir) {
  for (const [name, script] of [
    ["codex", CODEX],
    ["claude", CLAUDE],
  ]) {
    await fs.writeFile(path.join(dir, name), script, { mode: 0o700 });
  }
}
