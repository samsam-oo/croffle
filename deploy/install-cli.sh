#!/bin/sh
# Compose's one-shot, non-root writer of the CLI volume. Only bin/ is on the
# engine's PATH; vault/bin/ is for absolute paths in the provider allowlist.
# The optional volume root is for the offline tests.
set -eu
umask 077
export LC_ALL=C

if [ "$#" -gt 1 ]; then
    echo 'usage: install-cli.sh [cache-directory]' >&2
    exit 2
fi
checker=$(realpath "$(dirname "$0")/vendor-cli-check.sh")
cache=${1:-/opt/croffle/cli}
[ ! -L "$cache" ]
install -d -m 0755 -- "$cache"
CDPATH='' cd -- "$cache"
# A second Compose invocation must not remove another installer's staging
# tree. Lock the mount itself so a crash cannot leave a stale lock file.
exec 9<.
flock 9

# These directories contain only published links, never cached releases.
# Start empty so disabled, broken or interrupted installs cannot leave a
# stale executable visible, and never follow links left in the cache.
if [ -L vault ] || [ ! -d vault ]; then
    rm -f vault
fi
install -d -m 0755 vault
rm -rf bin vault/bin
mkdir -m 0755 bin vault/bin

fetch() { # official URL, destination, optional seconds and bytes for large assets
    curl -q --proto '=https' --proto-redir '=https' --tlsv1.2 -fsSL \
        --connect-timeout 8 --max-time "${3:-20}" --max-filesize "${4:-1048576}" \
        -o "$2" "$1"
}

verify_sha256() {
    actual=$(sha256sum <"$1")
    if [ "${actual%% *}" != "$2" ]; then
        echo "$cli: SHA-256 mismatch" >&2
        exit 1
    fi
}

# Allow only glibc, libgcc and libstdc++, not extra libraries pulled in by
# installer tools. Run ldd and compatibility probes only after verification.
check_libraries() {
    status=0
    report=$(ldd "$1" 2>&1) || status=$?
    case "$report" in
        *'statically linked'* | *'not a dynamic executable'*) return 0 ;;
    esac
    if [ "$status" != 0 ]; then
        echo "$cli: cannot check runtime libraries" >&2
        exit 1
    fi
    printf '%s\n' "$report" | awk '
        { n = split($1, part, "/"); lib = part[n] }
        /not found/ || lib !~ /^(linux-vdso\.so\.1|ld-linux-(x86-64|aarch64)\.so\.[12]|lib(c|m|dl|rt|pthread)\.so\.[0-9]+|libgcc_s\.so\.1|libstdc\+\+\.so\.6)$/ {
            print "not in the runtime image: " $0 > "/dev/stderr"
            bad = 1
        }
        END { exit bad }'
}

install_codex() {
    asset="codex-package-$target.tar.gz"
    fetch "https://github.com/openai/codex/releases/download/rust-v$version/$asset" \
        "$work/$asset" 180 536870912
    verify_sha256 "$work/$asset" "$pin"
    # Keep the whole verified package: Codex locates its bundled companions
    # (including ripgrep and bubblewrap) relative to its real executable.
    tar -xzf "$work/$asset" -C "$package" --no-same-owner
    chmod -R u=rwX,go=rX "$package"
    [ ! -L "$package/bin" ]
    [ ! -L "$package/codex-package.json" ]
    jq -se --arg v "$version" --arg t "$target" '
        length == 1 and (.[0] | .version == $v and .target == $t and .entrypoint == "bin/codex")' \
        "$package/codex-package.json" >/dev/null
}

verify_manifest() (
    GNUPGHOME=$(mktemp -d)
    export GNUPGHOME
    trap 'gpgconf --kill all; rm -rf "$GNUPGHOME"' EXIT
    gpg --batch --quiet --import "$work/claude-code.asc"
    gpg --batch --no-auto-key-retrieve --status-fd 3 --verify \
        "$work/manifest.json.sig" "$work/manifest.json" 3>"$work/gpg-status"
    # VALIDSIG ends with the primary key fingerprint, even for a signing subkey.
    if ! grep -Eq "^\\[GNUPG:\\] VALIDSIG .* $pin$" "$work/gpg-status"; then
        echo 'claude: manifest is not signed by the Claude Code release signing key' >&2
        exit 1
    fi
)

install_claude() {
    releases="https://downloads.claude.ai/claude-code-releases/$version"
    fetch https://downloads.claude.ai/keys/claude-code.asc "$work/claude-code.asc"
    fetch "$releases/manifest.json" "$work/manifest.json"
    fetch "$releases/manifest.json.sig" "$work/manifest.json.sig"
    verify_manifest
    checksum=$(jq -ser --arg v "$version" --arg p "$target" '
        select(length == 1) | .[0] | select(.version == $v) | .platforms[$p].checksum
        | select(type == "string" and test("\\A[0-9a-f]{64}\\z"))' "$work/manifest.json")
    fetch "$releases/$target/claude" "$package/claude" 180 536870912
    verify_sha256 "$package/claude" "$checksum"
    chmod 0755 "$package/claude"
}

install_dcli() {
    fetch "https://github.com/Dashlane/dashlane-cli/releases/download/v$version/dcli-$target" \
        "$package/dcli" 180 100663296
    verify_sha256 "$package/dcli" "$pin"
    chmod 0755 "$package/dcli"
}

install_vault() {
    case "$cli" in
        op) url="https://cache.agilebits.com/dist/1P/op2/pkg/v$version/op_linux_${target}_v$version.zip" ;;
        bws) url="https://github.com/bitwarden/sdk-sm/releases/download/bws-v$version/bws-$target-$version.zip" ;;
        bw) url="https://github.com/bitwarden/clients/releases/download/cli-v$version/bw-oss-$target-$version.zip" ;;
    esac
    archive="$work/$cli.zip"
    fetch "$url" "$archive" 180 67108864
    verify_sha256 "$archive" "$pin"
    # Require one exact root member. Stream only its contents to a new
    # regular file, never archive paths, permissions, links or extra files.
    members=$(unzip -Z1 "$archive" "$cli")
    [ "$members" = "$cli" ]
    (ulimit -f 524288; unzip -p "$archive" "$cli" </dev/null) >"$package/$cli"
    chmod 0755 "$package/$cli"
}

# Only this installer can write the volume. Keep a receipt from the verified
# installation: bind it to the release and trust pin and inventory the entire
# package, not just its entrypoint. Recompute rather than accepting paths or
# commands from the receipt. Missing, changed or extra files invalidate it.
receipt() (
    cd "$1" || exit 1
    printf '%s\n' "$cli" "$version" "$target" "$pin" || exit 1
    find package -printf '%y %m %p -> %l\0' -type f -exec sha256sum --zero {} + \
        >"$work/files" || exit 1
    sort -z "$work/files"
)

cached() {
    [ -d "$cli" ] && [ ! -L "$cli" ] && [ "$(stat -c %a "$cli")" = 755 ] &&
        [ -d "$cli/package" ] && [ ! -L "$cli/package" ] &&
        [ -f "$cli/verified" ] && [ ! -L "$cli/verified" ] &&
        receipt "$cli" >"$work/current" && cmp -s "$cli/verified" "$work/current"
}

install_one() {
    cli=$1
    enabled=$2
    version=$3
    work="$PWD/.install-$cli"
    rm -rf "$work"
    trap 'rm -rf "$work"' EXIT
    case "$enabled" in
        0) return ;;
        1) ;;
        *) echo "$cli: install flag must be 0 or 1" >&2; exit 1 ;;
    esac
    case "$cli:${TARGETARCH:-}" in
        codex:amd64) target=x86_64-unknown-linux-musl; pin=${CODEX_CLI_SHA256_AMD64:-} ;;
        codex:arm64) target=aarch64-unknown-linux-musl; pin=${CODEX_CLI_SHA256_ARM64:-} ;;
        claude:amd64) target=linux-x64 ;;
        claude:arm64) target=linux-arm64 ;;
        op:amd64) target=amd64; pin=${OP_CLI_SHA256_AMD64:-} ;;
        op:arm64) target=arm64; pin=${OP_CLI_SHA256_ARM64:-} ;;
        dcli:amd64) target=linux-x64; pin=${DCLI_CLI_SHA256_AMD64:-} ;;
        dcli:arm64) target=linux-arm64; pin=${DCLI_CLI_SHA256_ARM64:-} ;;
        bws:amd64) target=x86_64-unknown-linux-gnu; pin=${BWS_CLI_SHA256_AMD64:-} ;;
        bws:arm64) target=aarch64-unknown-linux-gnu; pin=${BWS_CLI_SHA256_ARM64:-} ;;
        bw:amd64) target=linux; pin=${BW_CLI_SHA256_AMD64:-} ;;
        bw:arm64) target=linux-arm64; pin=${BW_CLI_SHA256_ARM64:-} ;;
        *) echo "$cli: only amd64 and arm64 are supported" >&2; exit 1 ;;
    esac
    jq -en --arg v "$version" '$v | test("\\A[0-9]+\\.[0-9]+\\.[0-9]+\\z")' >/dev/null
    if [ "$cli" = claude ]; then
        pin=31DDDE24DDFAB679F42D7BD2BAA929FF1A7ECACE
    else
        jq -en --arg sha "$pin" '$sha | test("\\A[0-9a-f]{64}\\z")' >/dev/null
    fi
    entry=$cli
    case "$cli" in
        codex) entry=bin/codex; bin=bin; parent=.. ;;
        claude) bin=bin; parent=.. ;;
        *) bin=vault/bin; parent=../.. ;;
    esac

    mkdir "$work"
    if cached; then
        echo "$cli $version: using cached release"
        release="$PWD/$cli"
    else
        echo "$cli $version: downloading official release"
        release="$work/release"
        package="$release/package"
        mkdir -m 0755 "$release" "$package"
        case "$cli" in
            codex) install_codex ;;
            claude) install_claude ;;
            dcli) install_dcli ;;
            *) install_vault ;;
        esac
    fi
    exe="$release/package/$entry"
    [ -f "$exe" ]
    [ ! -L "$exe" ]
    [ -x "$exe" ]
    check_libraries "$exe"
    timeout -k 5 30 sh "$checker" "$cli" "$exe" "$version"
    if [ "$cli" = dcli ]; then
        # The probe materializes Node addons from the pinned binary. The
        # engine can only read them; include them in the same receipt.
        find "$release/package/pkg" -type f -name '*.node' >"$work/addons"
        [ -s "$work/addons" ]
        while IFS= read -r addon; do
            check_libraries "$addon"
        done <"$work/addons"
    fi

    # One release per provider. Both renames stay on the same filesystem;
    # nothing in staging can appear on PATH, even after an interrupted run.
    if [ "$release" = "$work/release" ]; then
        if [ "$cli" = dcli ]; then
            chmod -R u=rwX,go=rX "$package/pkg"
        fi
        receipt "$release" >"$release/verified"
        rm -rf "$cli"
        mv -T "$release" "$cli"
    fi
    ln -s "$parent/$cli/package/$entry" "$work/link"
    mv -Tf "$work/link" "$bin/$cli"
}

# Keep errexit active throughout each provider (calling a shell function in
# an if/|| condition would disable it). A failed download or check must not
# prevent the other providers or the engine from starting.
launch() {
    install_one "$@" &
    jobs="$jobs $!:$1"
}

jobs=
launch codex "${INSTALL_CODEX_CLI-1}" "${CODEX_CLI_VERSION:-}"
launch claude "${INSTALL_CLAUDE_CLI-1}" "${CLAUDE_CLI_VERSION:-}"
launch op "${INSTALL_OP_CLI-1}" "${OP_CLI_VERSION:-}"
launch dcli "${INSTALL_DCLI_CLI-1}" "${DCLI_CLI_VERSION:-}"
launch bws "${INSTALL_BWS_CLI-1}" "${BWS_CLI_VERSION:-}"
launch bw "${INSTALL_BW_CLI-1}" "${BW_CLI_VERSION:-}"
for job in $jobs; do
    if ! wait "${job%:*}"; then
        provider=${job#*:}
        echo "warning: $provider installation or verification failed; continuing without $provider" >&2
    fi
done
