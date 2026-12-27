#!/bin/sh
# Build-time check of a pinned vendor CLI, run in the engine image's vendor
# stage as root after the download is verified:
#   sh vendor-cli-check.sh codex|claude <executable> <version>
# It runs the CLI like the engine does (runtime user 65532, empty environment,
# private throwaway home) and fails the build when the CLI does not report the
# pinned version or no longer offers the flags, commands, and app-server
# protocol surface the engine relies on. Only --version, --help, and the
# offline schema generator run: no account, no credentials, no network use.
# Needs setpriv (util-linux), jq, and mktemp.
set -eu

if [ "$#" -ne 3 ]; then
    echo "usage: vendor-cli-check.sh codex|claude <executable> <version>" >&2
    exit 2
fi
cli=$1
exe=$2
version=$3

home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
install -d -m 0700 "$home/profile" "$home/tmp"
chown -R 65532:65532 "$home"

# TMPDIR is a child of the home, since Codex warns when CODEX_HOME is at or
# under TMPDIR. The dead proxy keeps any unexpected request off the network.
run() {
    setpriv --reuid=65532 --regid=65532 --clear-groups \
        env -i PATH=/usr/bin:/bin HOME="$home" TMPDIR="$home/tmp" \
        CODEX_HOME="$home/profile" CLAUDE_CONFIG_DIR="$home/profile" \
        DISABLE_AUTOUPDATER=1 CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 \
        HTTPS_PROXY=http://127.0.0.1:9 HTTP_PROXY=http://127.0.0.1:9 \
        "$exe" "$@" </dev/null
}

fail() {
    echo "$cli $version: $1" >&2
    exit 1
}

# Fails unless `<cli> <args> --help` mentions every pattern (fixed strings).
# Patterns are flag names and single words, since help text wraps by width.
offers() { # space-separated args, then patterns
    args=$1
    shift
    # shellcheck disable=SC2086 # args is a fixed word list
    help=$(run $args --help 2>&1) || fail "'${args:+$args }--help' failed"
    for pattern in "$@"; do
        case "$help" in
            *"$pattern"*) ;;
            *) fail "'${args:+$args }--help' does not offer $pattern" ;;
        esac
    done
}

case "$(run --version 2>&1)" in
    *"$version"*) ;;
    *) fail "--version did not report the pinned version" ;;
esac

case "$cli" in
    claude)
        offers "" "-p, --print" "--input-format <format>" "--output-format <format>" \
            '"stream-json"' "--include-partial-messages" "--verbose" \
            "-r, --resume [value]" "--model <model>" "--mcp-config <configs...>" \
            "--strict-mcp-config" "--tools <tools...>" \
            "--allowedTools, --allowed-tools <tools...>" "--permission-mode <mode>" \
            '"dontAsk"' "--setting-sources <sources>" "--disable-slash-commands" \
            "--append-system-prompt <prompt>" "--system-prompt-snapshot <on|off>" \
            "--replay-user-messages"
        offers "auth" "login [options]" "status [options]"
        offers "auth login" "--claudeai"
        offers "auth status" "--json"
        ;;
    codex)
        offers "login" "--device-auth" "status"
        offers "app-server" "generate-json-schema" "--listen <URL>"
        schema="$home/tmp/schema"
        run app-server generate-json-schema --experimental --out "$schema" >/dev/null 2>&1 ||
            fail "app-server generate-json-schema failed"
        methods() { # schema file
            jq -r '.oneOf[].properties.method.enum[]' "$schema/$1"
        }
        has() { # schema file, method...
            file=$1
            shift
            list=$(methods "$file") || fail "unreadable $file"
            for method in "$@"; do
                printf '%s\n' "$list" | grep -Fqx -- "$method" ||
                    fail "app-server $file lacks $method"
            done
        }
        has ClientRequest.json initialize account/read thread/start thread/resume \
            turn/start turn/steer turn/interrupt
        has ServerRequest.json item/tool/call
        has ServerNotification.json item/agentMessage/delta item/started item/completed turn/completed error
        jq -e '.definitions
            | (.ThreadStartParams.properties | has("dynamicTools") and has("environments")
                and has("ephemeral") and has("sandbox") and has("approvalPolicy")
                and has("useSearchMcp"))
            and (.ThreadResumeParams.properties | has("useSearchMcp"))
            and (.TurnStartParams.properties | has("environments") and has("additionalContext"))
            and (.TurnSteerParams.required | index("expectedTurnId") != null
                and index("input") != null and index("threadId") != null)
            and (.TurnSteerResponse.properties | has("turnId"))
            and (.AdditionalContextEntry.properties | has("kind") and has("value"))
            and (.AdditionalContextKind.enum | index("application") != null)
            and (.InitializeCapabilities.properties | has("experimentalApi"))' \
            "$schema/codex_app_server_protocol.v2.schemas.json" >/dev/null ||
            fail "app-server schema lacks the thread, turn, steer, additional context, or dynamic tool fields"
        ;;
    *)
        fail "unknown CLI (expected codex or claude)"
        ;;
esac
