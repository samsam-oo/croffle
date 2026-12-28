#!/bin/sh
# Offline, as an ordinary user. Only the transport, GPG and vendor releases
# are fixtures. Use the production installer, checksums, extraction, jq and
# compatibility probes, including Codex's generated app-server schema.
set -eu

deploy=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cache=$work/cache
mkdir "$cache" "$work/bin" "$work/tmp" "$work/home"

fail() {
    echo "installer test: $scenario: $1" >&2
    cat "$work/requests" "$work/log" >&2
    exit 1
}

# Serve only the official URLs for the requested versions and architecture.
cat >"$work/bin/curl" <<'CURL'
#!/bin/sh
set -eu
while [ "$#" -gt 0 ]; do
    case $1 in
        -o|--output) shift; out=$1 ;;
        https://*) url=$1 ;;
    esac
    shift
done
echo "$url" >>"$FIXTURES/requests"
releases=https://downloads.claude.ai/claude-code-releases/$CLAUDE_CLI_VERSION
case $TARGETARCH in
    amd64) bw_platform=linux ;;
    arm64) bw_platform=linux-arm64 ;;
esac
case $url in
    "https://github.com/openai/codex/releases/download/rust-v$CODEX_CLI_VERSION/codex-package-$TARGET.tar.gz") file=codex.tar.gz ;;
    https://downloads.claude.ai/keys/claude-code.asc) file=signer ;;
    "$releases/manifest.json"|"$releases/manifest.json.sig") file=${url##*/} ;;
    "$releases/$PLATFORM/claude") file=claude ;;
    "https://cache.agilebits.com/dist/1P/op2/pkg/v$OP_CLI_VERSION/op_linux_${TARGETARCH}_v$OP_CLI_VERSION.zip") file=op.zip ;;
    "https://github.com/Dashlane/dashlane-cli/releases/download/v$DCLI_CLI_VERSION/dcli-$PLATFORM") file=dcli ;;
    "https://github.com/bitwarden/sdk-sm/releases/download/bws-v$BWS_CLI_VERSION/bws-${TARGET%%-*}-unknown-linux-gnu-$BWS_CLI_VERSION.zip") file=bws.zip ;;
    "https://github.com/bitwarden/clients/releases/download/cli-v$BW_CLI_VERSION/bw-oss-$bw_platform-$BW_CLI_VERSION.zip") file=bw.zip ;;
    *) exit 22 ;;
esac
if [ -f "$FIXTURES/$file.partial" ]; then
    head -c 10 "$FIXTURES/$file" >"$out"
    exit 18
fi
cp "$FIXTURES/$file" "$out"
CURL

# The fixture key contains its fingerprint. The detached signature is an
# exact copy of the signed data, so GPG failure and wrong signer are distinct.
cat >"$work/bin/gpg" <<'GPG'
#!/bin/sh
set -eu
while [ "$#" -gt 0 ]; do
    case $1 in
        --import) cp "$2" "$GNUPGHOME/signer"; exit 0 ;;
        --verify)
            cmp "$2" "$3"
            echo "[GNUPG:] VALIDSIG fixture $(cat "$GNUPGHOME/signer")" >&3
            exit 0 ;;
    esac
    shift
done
exit 1
GPG
chmod +x "$work/bin/curl" "$work/bin/gpg"
# A noexec temp directory must not make PATH fall through to the host tools.
if [ ! -x "$work/bin/curl" ] || [ ! -x "$work/bin/gpg" ]; then
    echo 'installer test: TMPDIR must allow execution of fixtures' >&2
    exit 1
fi

sha() { sha256sum "$1" | cut -d ' ' -f 1; }

codex_release() {
    codex=$1
    pkg=$work/package
    mkdir -p "$pkg/bin"
    echo "{\"version\":\"$codex\",\"target\":\"$target\",\"entrypoint\":\"bin/codex\"}" >"$pkg/codex-package.json"
    printf '#!/bin/sh\nversion=%s\n' "$codex" >"$pkg/bin/codex"
    cat >>"$pkg/bin/codex" <<'CODEX'
case "$*" in
    --version) echo "codex-cli $version" ;;
    'login --help') echo '--device-auth status' ;;
    'app-server --help') echo 'generate-json-schema --listen <URL>' ;;
    'app-server generate-json-schema --experimental --out '*)
        mkdir -p "$5"
        cd "$5" || exit 1
        echo '{"oneOf":[{"properties":{"method":{"enum":["initialize","account/read","model/list","thread/start","thread/resume","turn/start","turn/steer","turn/interrupt"]}}}]}' >ClientRequest.json
        echo '{"oneOf":[{"properties":{"method":{"enum":["item/tool/call"]}}}]}' >ServerRequest.json
        echo '{"oneOf":[{"properties":{"method":{"enum":["item/agentMessage/delta","item/started","item/completed","turn/completed","error"]}}}]}' >ServerNotification.json
        cat >codex_app_server_protocol.v2.schemas.json <<'SCHEMA'
{"definitions":{
  "ThreadStartParams":{"properties":{"dynamicTools":{},"environments":{},"ephemeral":{},"sandbox":{},"approvalPolicy":{},"useSearchMcp":{}}},
  "ThreadResumeParams":{"properties":{"useSearchMcp":{}}},
  "ModelListParams":{"properties":{"cursor":{},"limit":{},"includeHidden":{}}},
  "ModelListResponse":{"properties":{"data":{},"nextCursor":{}}},
  "Model":{"properties":{"model":{},"hidden":{},"defaultReasoningEffort":{}}},
  "TurnStartParams":{"properties":{"environments":{},"additionalContext":{}}},
  "TurnSteerParams":{"required":["expectedTurnId","input","threadId"]},
  "TurnSteerResponse":{"properties":{"turnId":{}}},
  "AdditionalContextEntry":{"properties":{"kind":{},"value":{}}},
  "AdditionalContextKind":{"enum":["application"]},
  "InitializeCapabilities":{"properties":{"experimentalApi":{}}}
}}
SCHEMA
        ;;
    *) exit 1 ;;
esac
CODEX
    printf '#!/bin/sh\necho bundled-rg\n' >"$pkg/bin/rg"
    chmod +x "$pkg/bin/"*
    tar -czf "$work/codex.tar.gz" -C "$pkg" codex-package.json bin
    digest=$(sha "$work/codex.tar.gz")
}

claude_release() {
    claude=$1
    printf '#!/bin/sh\nversion=%s\n' "$claude" >"$work/claude"
    cat >>"$work/claude" <<'CLAUDE'
case "$*" in
    --version) echo "$version (Claude Code)" ;;
    --help) cat <<'HELP'
-p, --print --input-format <format> --output-format <format> "stream-json"
--include-partial-messages --verbose -r, --resume [value] --model <model>
--mcp-config <configs...> --strict-mcp-config --tools <tools...>
--allowedTools, --allowed-tools <tools...> --permission-mode <mode> "dontAsk"
--setting-sources <sources> --disable-slash-commands --append-system-prompt <prompt>
--system-prompt-snapshot <on|off> --replay-user-messages
HELP
        ;;
    'auth --help') echo 'login [options] status [options]' ;;
    'auth login --help') echo 'options --claudeai' ;;
    'auth status --help') echo 'options --json' ;;
    *) exit 1 ;;
esac
CLAUDE
    if [ "${2:-}" = incompatible ]; then
        sed -i 's/--replay-user-messages//' "$work/claude"
    fi
    printf '{"version":"%s","platforms":{"%s":{"checksum":"%s"}}}\n' \
        "$claude" "$platform" "$(sha "$work/claude")" >"$work/manifest.json"
    cp "$work/manifest.json" "$work/manifest.json.sig"
}

vault_release() { # command, reported version, optional incompatible help
    printf '#!/bin/sh\ncli=%s\nversion=%s\n' "$1" "$2" >"$work/$1"
    cat >>"$work/$1" <<'VAULT'
case "$cli $*" in
    'op --version'|'dcli --version'|'bw --version') echo "$version" ;;
    'dcli password --help') echo 'password [filters...] --output json --field otp' ;;
    'dcli configure save-master-password --help') echo 'save-master-password <boolean>' ;;
    'dcli status')
        [ -f "$HOME/.local/share/dashlane-cli/userdata.db" ] || exit 1
        [ -n "$PKG_NATIVE_CACHE_PATH" ] || exit 1
        mkdir -p "$PKG_NATIVE_CACHE_PATH/pkg/sqlite"
        cp "$0" "$PKG_NATIVE_CACHE_PATH/pkg/sqlite/better_sqlite3.node"
        echo 'Logged in: No' ;;
    'bws --version') echo "bws $version" ;;
    'op inject --help') echo 'op inject' ;;
    'bws secret get --help') echo 'bws secret get --output json' ;;
    'bw --help') echo 'get --response --nointeraction' ;;
    'bw get --help') echo 'get password username' ;;
    *) exit 1 ;;
esac
VAULT
    if [ "${3:-}" = incompatible ]; then
        sed -i '/--help/s/echo .*/echo unsupported ;;/' "$work/$1"
    fi
    chmod +x "$work/$1"
    if [ "$1" = dcli ]; then
        return
    elif [ "$1" = op ]; then
        echo signature >"$work/op.sig"
        python3 -m zipfile -c "$work/op.zip" "$work/op" "$work/op.sig"
    else
        python3 -m zipfile -c "$work/$1.zip" "$work/$1"
    fi
}

check_vault() { # command, expected version or -
    [ ! -e "$cache/bin/$1" ] && [ ! -L "$cache/bin/$1" ] || fail "$1 on AI PATH"
    exe=$cache/vault/bin/$1
    if [ "$2" = - ]; then
        [ ! -e "$exe" ] && [ ! -L "$exe" ] || fail "$1 still exposed"
    else
        expected=$2
        if [ "$1" = bws ]; then expected="bws $2"; fi
        [ "$("$exe" --version)" = "$expected" ] || fail "wrong or missing $1"
    fi
}

# Assert what the engine can execute after each successful one-shot exit,
# including absence of stale or partially installed versions on failure.
run() { # scenario, expected codex version or -, expected claude version or -, optional env
    scenario=$1
    want_codex=$2
    want_claude=$3
    shift 3
    : >"$work/requests"
    env -i PATH="$work/bin:/usr/bin:/bin" LC_ALL=C HOME="$work/home" TMPDIR="$work/tmp" \
        FIXTURES="$work" TARGET="$target" PLATFORM="$platform" TARGETARCH="$arch" \
        CODEX_CLI_VERSION="$codex" "CODEX_CLI_SHA256_$suffix=$digest" CLAUDE_CLI_VERSION="$claude" \
        OP_CLI_VERSION="$op" "OP_CLI_SHA256_$suffix=$op_digest" \
        DCLI_CLI_VERSION="$dcli" "DCLI_CLI_SHA256_$suffix=$dcli_digest" \
        BWS_CLI_VERSION="$bws" "BWS_CLI_SHA256_$suffix=$bws_digest" \
        BW_CLI_VERSION="$bw" "BW_CLI_SHA256_$suffix=$bw_digest" \
        "$@" sh "$deploy/install-cli.sh" "$cache" >"$work/log" 2>&1 || fail 'nonzero installer exit'
    check_vault op "${want_op:-$op}"
    check_vault dcli "${want_dcli:-$dcli}"
    check_vault bws "${want_bws:-$bws}"
    check_vault bw "${want_bw:-$bw}"
    [ ! -e "$cache/vault/bin/op.sig" ] || fail 'exposed extra archive member'
    if [ "$want_codex" = - ]; then
        [ ! -x "$cache/bin/codex" ] || fail 'Codex still exposed'
    else
        [ "$("$cache/bin/codex" --version)" = "codex-cli $want_codex" ] || fail 'wrong or missing Codex'
        rg=$(dirname "$(realpath "$cache/bin/codex")")/rg
        [ "$("$rg")" = bundled-rg ] || fail 'missing bundled rg'
    fi
    if [ "$want_claude" = - ]; then
        [ ! -x "$cache/bin/claude" ] || fail 'Claude still exposed'
    else
        [ "$("$cache/bin/claude" --version)" = "$want_claude (Claude Code)" ] || fail 'wrong or missing Claude'
    fi
}

no_downloads() { [ ! -s "$work/requests" ] || fail 'unexpected download'; }

arch=amd64 suffix=AMD64 target=x86_64-unknown-linux-musl platform=linux-x64
signer=31DDDE24DDFAB679F42D7BD2BAA929FF1A7ECACE
echo "$signer" >"$work/signer"
codex_release 0.179.0
claude_release 2.1.352
op=2.44.0 dcli=6.2652.0 bws=2.1.0 bw=2026.11.2
vault_release op "$op"
vault_release dcli "$dcli"
dcli_digest=$(sha "$work/dcli")
vault_release bws "$bws"
vault_release bw "$bw"
op_digest=$(sha "$work/op.zip")
bws_digest=$(sha "$work/bws.zip")
bw_digest=$(sha "$work/bw.zip")
run 'first start' "$codex" "$claude"
run 'cached start' "$codex" "$claude"
no_downloads
run 'disable cached Codex' - "$claude" INSTALL_CODEX_CLI=0
no_downloads
run 'disable both' - - INSTALL_CODEX_CLI=0 INSTALL_CLAUDE_CLI=0
no_downloads
run 'disable only Claude' "$codex" - INSTALL_CLAUDE_CLI=0
run 're-enable both' "$codex" "$claude"

want_op=- want_dcli=- want_bws=- want_bw=- run 'disable cached vault CLIs' "$codex" "$claude" \
    INSTALL_OP_CLI=0 INSTALL_DCLI_CLI=0 INSTALL_BWS_CLI=0 INSTALL_BW_CLI=0
no_downloads
want_bw=- run 're-enable op, dcli and bws' "$codex" "$claude" INSTALL_BW_CLI=0
want_dcli=- run 'disable only dcli' "$codex" "$claude" INSTALL_DCLI_CLI=0
want_op=- run 'disable only op' "$codex" "$claude" INSTALL_OP_CLI=0
want_bws=- run 'disable only bws' "$codex" "$claude" INSTALL_BWS_CLI=0
run 're-enable all vault CLIs' "$codex" "$claude"
no_downloads

# The executables still report the pinned versions. Neither a damaged receipt
# nor an altered binary may survive an unsuccessful repair.
echo malformed >"$cache/op/verified"
printf '\n# corrupt\n' >>"$cache/vault/bin/bws"
mv "$work/op.zip" "$work/op.offline"
touch "$work/bws.zip.partial"
want_op=- want_bws=- run 'missing op and interrupted bws' "$codex" "$claude"
mv "$work/op.offline" "$work/op.zip"
rm "$work/bws.zip.partial"
run 'repair vault cache' "$codex" "$claude"
cmp "$work/bws" "$cache/vault/bin/bws" || fail 'corrupt bws retained'

# dcli must also work when its package is read-only and /tmp is noexec.
addon=$cache/dcli/package/pkg/sqlite/better_sqlite3.node
[ -f "$addon" ] || fail 'missing dcli native cache'
printf '\n# corrupt\n' >>"$addon"
touch "$work/dcli.partial"
want_dcli=- run 'damaged dcli addon and interrupted download' "$codex" "$claude"
rm "$work/dcli.partial"
run 'repair dcli native cache' "$codex" "$claude"
cmp "$work/dcli" "$addon" || fail 'corrupt dcli addon retained'
want_dcli=- run 'wrong dcli checksum' "$codex" "$claude" "DCLI_CLI_SHA256_AMD64=$op_digest"
want_dcli=- run 'unexpected dcli version' "$codex" "$claude" DCLI_CLI_VERSION=6.2652.1
vault_release dcli "$dcli" incompatible
want_dcli=- run 'incompatible dcli' "$codex" "$claude" "DCLI_CLI_SHA256_AMD64=$(sha "$work/dcli")"
vault_release dcli "$dcli"

# Even a valid executable at an old version must disappear on failed upgrade.
bw=2026.11.3
vault_release bw "$bw"
bw_digest=$(sha "$work/bw.zip")
mv "$work/bw.zip" "$work/bw.good"
cp "$work/bw.good" "$work/bw.zip"
echo altered >>"$work/bw.zip"
want_bw=- run 'wrong bw archive checksum' "$codex" "$claude"
mv "$work/bw.good" "$work/bw.zip"
run 'retry bw upgrade' "$codex" "$claude"

# Integrity alone isn't sufficient: the executable must support the commands
# used by the engine, and the reported version must match the pin.
for tool in op bws bw; do mv "$work/$tool.zip" "$work/$tool.good"; done
vault_release op "$op" incompatible
vault_release bws "$bws" incompatible
vault_release bw "$bw" incompatible
want_op=- want_bws=- want_bw=- run 'incompatible vault CLIs' "$codex" "$claude" \
    "OP_CLI_SHA256_AMD64=$(sha "$work/op.zip")" "BWS_CLI_SHA256_AMD64=$(sha "$work/bws.zip")" \
    "BW_CLI_SHA256_AMD64=$(sha "$work/bw.zip")"
for tool in op bws bw; do mv "$work/$tool.good" "$work/$tool.zip"; done
want_op=- run 'unexpected op version' "$codex" "$claude" OP_CLI_VERSION=2.44.1
run 'restore vault pins' "$codex" "$claude"

# Damage that does not change --version or the help text must still be caught.
printf '\n# corrupt\n' >>"$rg"
printf '\n# corrupt\n' >>"$cache/bin/claude"
touch "$work/codex.tar.gz.partial" "$work/claude.partial"
run 'corrupt cache and interrupted downloads' - -
rm "$work/claude.partial"
run 'repair Claude while Codex is offline' - "$claude"
rm "$work/codex.tar.gz.partial"
run 'repair cache' "$codex" "$claude"
cmp "$work/package/bin/rg" "$rg" || fail 'corrupt helper retained'
cmp "$work/claude" "$cache/bin/claude" || fail 'corrupt Claude retained'

codex_release 0.180.0
touch "$work/codex.tar.gz.partial"
run 'interrupted Codex upgrade' - "$claude"
rm "$work/codex.tar.gz.partial"
run 'retry Codex upgrade' "$codex" "$claude"
if grep -q downloads.claude.ai "$work/requests"; then fail 'Codex upgrade downloaded Claude'; fi
run 'changed package checksum at same version' - "$claude" "CODEX_CLI_SHA256_AMD64=$(sha "$work/claude")"
run 'restore Codex pin' "$codex" "$claude"

claude_release 2.1.358
echo 0000000000000000000000000000000000000000 >"$work/signer"
run 'unexpected manifest signer' "$codex" -
echo "$signer" >"$work/signer"
echo ' ' >>"$work/manifest.json.sig"
run 'bad signature' "$codex" -
cp "$work/manifest.json" "$work/manifest.json.sig"
printf '\n# altered\n' >>"$work/claude"
run 'wrong manifest checksum' "$codex" -
claude_release 2.1.358 incompatible
run 'signed but incompatible CLI' "$codex" -
claude_release 2.1.358
run 'retry Claude upgrade' "$codex" "$claude"
if grep -q github.com "$work/requests"; then fail 'Claude upgrade downloaded Codex'; fi

arch=arm64 suffix=ARM64 target=aarch64-unknown-linux-musl platform=linux-arm64
codex_release "$codex"
claude_release "$claude"
run 'same versions on arm64' "$codex" "$claude"
grep -q "$target" "$work/requests" && grep -q "$platform" "$work/requests" || fail 'wrong architecture reused'
for asset in op_linux_arm64 dcli-linux-arm64 bws-aarch64 bw-oss-linux-arm64; do
    grep -q "$asset" "$work/requests" || fail "$asset not requested"
done
