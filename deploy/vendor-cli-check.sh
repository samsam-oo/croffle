#!/bin/sh
# Offline check after integrity verification, as the installer's non-root user:
#   sh vendor-cli-check.sh codex|claude|op|dcli|bws|bw <absolute executable> <version>
# With an empty environment and a private throwaway home, check the version,
# flags, commands and app-server protocol the engine relies on. Only --version,
# --help, offline status and schema generation run: no account or credentials.
set -eu

if [ "$#" -ne 3 ]; then
    echo "usage: vendor-cli-check.sh codex|claude|op|dcli|bws|bw <executable> <version>" >&2
    exit 2
fi
cli=$1
exe=$2
version=$3

home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
install -d -m 0700 "$home/profile" "$home/tmp"
cd "$home"

# The engine's temporary home is noexec. Extract dcli's native modules
# beside the verified executable, never under the throwaway home.
native_cache=
if [ "$cli" = dcli ]; then
    native_cache=${exe%/*}
fi

# TMPDIR is a child of the home, since Codex warns when CODEX_HOME is at or
# under TMPDIR. The dead proxy keeps any unexpected request off the network.
run() {
    env -i PATH=/usr/bin:/bin HOME="$home" TMPDIR="$home/tmp" \
        CODEX_HOME="$home/profile" CLAUDE_CONFIG_DIR="$home/profile" \
        OP_CONFIG_DIR="$home/profile" OP_CACHE=false OP_BIOMETRIC_UNLOCK_ENABLED=false \
        BITWARDENCLI_APPDATA_DIR="$home/profile" \
        ${native_cache:+"PKG_NATIVE_CACHE_PATH=$native_cache"} \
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

# bw may announce profile creation on stderr before printing its version.
reported=$(run --version 2>/dev/null) || fail "--version failed"
case "$cli:$reported" in
    "op:$version" | "dcli:$version" | "bw:$version" | "bws:bws $version") ;;
    codex:* | claude:*)
        case " $reported " in
            *" $version "*) ;;
            *) fail "--version did not report the pinned version" ;;
        esac
        ;;
    *) fail "--version did not report the pinned version" ;;
esac

case "$cli" in
    op)
        offers "inject" "op inject"
        ;;
    dcli)
        offers "password" "--output" "json" "--field" "otp" "filters"
        offers "configure save-master-password" "save-master-password" "<boolean>"
        # status skips SQLite if the database doesn't exist. Open an empty
        # one so its lazy native binding is available on the read-only mount.
        mkdir -p "$home/.local/share/dashlane-cli"
        : >"$home/.local/share/dashlane-cli/userdata.db"
        status=$(run status) || fail "status failed"
        [ "$status" = "Logged in: No" ] || fail "could not open empty database"
        ;;
    bws)
        offers "secret get" "bws secret get" "--output" "json"
        ;;
    bw)
        offers "" "get" "--response" "--nointeraction"
        offers "get" "username" "password"
        ;;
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
        has ClientRequest.json initialize account/read model/list thread/start thread/resume \
            turn/start turn/steer turn/interrupt
        has ServerRequest.json item/tool/call
        has ServerNotification.json item/agentMessage/delta item/started item/completed turn/completed error
        jq -e '.definitions
            | (.ThreadStartParams.properties | has("dynamicTools") and has("environments")
                and has("ephemeral") and has("sandbox") and has("approvalPolicy")
                and has("useSearchMcp"))
            and (.ThreadResumeParams.properties | has("useSearchMcp"))
            and (.ModelListParams.properties | has("cursor") and has("limit") and has("includeHidden"))
            and (.ModelListResponse.properties | has("data") and has("nextCursor"))
            and (.Model.properties | has("model") and has("hidden") and has("defaultReasoningEffort"))
            and (.TurnStartParams.properties | has("environments") and has("additionalContext"))
            and (.TurnSteerParams.required | index("expectedTurnId") != null
                and index("input") != null and index("threadId") != null)
            and (.TurnSteerResponse.properties | has("turnId"))
            and (.AdditionalContextEntry.properties | has("kind") and has("value"))
            and (.AdditionalContextKind.enum | index("application") != null)
            and (.InitializeCapabilities.properties | has("experimentalApi"))' \
            "$schema/codex_app_server_protocol.v2.schemas.json" >/dev/null ||
            fail "app-server schema lacks required model, thread, turn, steer, additional context, or dynamic tool fields"
        ;;
esac
