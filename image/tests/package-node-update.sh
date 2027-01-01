#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Isolated packaging tests: fake compiler/Cargo, no install or network.
#   bash image/tests/package-node-update.sh
set -euo pipefail
image=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
die() { printf 'FAIL standalone package: %s\n' "$*" >&2; exit 1; }
repo=$work/builder-account/private-checkout
export FIXTURE_REPO=$repo
export CARGO_HOME=$work/cargo-home
export FIXTURE_SYSROOT=$work/toolchain
mkdir -p "$repo/image" "$repo/node" "$work/bin" "$FIXTURE_SYSROOT/share/doc/rust" \
    "$CARGO_HOME/registry/src/index/dep-a-1.2.3"
cp "$image/package-node-update.sh" "$image/package-licenses.sh" "$repo/image/"
printf 'fixture node Apache-2.0 license\n' >"$repo/node/LICENSE"
printf 'fixture MIT license\n' >"$CARGO_HOME/registry/src/index/dep-a-1.2.3/LICENSE"
printf '%s\n' 'Copyright notices for The Rust Standard Library' \
    'https://crates.io/crates/hashbrown/' 'https://crates.io/crates/libc/' \
    'https://crates.io/crates/rustc-demangle/' >"$FIXTURE_SYSROOT/share/doc/rust/COPYRIGHT-library.html"
cat >"$work/bin/git" <<'EOF'
#!/bin/sh
case $1 in
status) [ "${FAKE_DIRTY:-0}" = 0 ] || printf ' M node/src/lib.rs\n' ;;
log) printf '1800000000\n' ;;
*) exit 99 ;;
esac
EOF
cat >"$work/bin/rustc" <<'EOF'
#!/bin/sh
case "$*" in
-vV) printf 'host: %s\nrelease: 1.99.1\n' "${FAKE_HOST:-x86_64-unknown-linux-gnu}" ;;
'--print sysroot') printf '%s\n' "$FIXTURE_SYSROOT" ;;
*) exit 99 ;;
esac
EOF
cat >"$work/bin/cargo" <<'EOF'
#!/bin/sh
case $1 in
pkgid) printf 'path+file://fixture/node#croffle-node@%s\n' "${FAKE_VERSION:-1.2.3}" ;;
build)
    while [ "$#" -gt 0 ]; do
        if [ "$1" = --target ]; then triple=$2; fi
        shift
    done
    dir=$FIXTURE_REPO/target/$triple/release
    mkdir -p "$dir"
    printf '#!/bin/sh\n[ "$*" = --version ] || exit 99\nprintf "croffle %s\\n"\n' \
        "${FAKE_BINARY_VERSION:-1.2.3}" >"$dir/croffle"
    ;;
tree)
    printf '%s\n' 'croffle-node v1.2.3|Apache-2.0' 'dep-a v1.2.3|MIT' 'dep-a v1.2.3|MIT (*)'
    ;;
*) exit 99 ;;
esac
EOF
printf '#!/bin/sh\nprintf "Linux\\n"\n' >"$work/bin/uname"
for tool in curl wget docker systemctl launchctl; do
    printf '#!/bin/sh\n: >"%s/called-%s"\nexit 99\n' "$work" "$tool" >"$work/bin/$tool"
done
chmod 0755 "$work/bin/"*
export PATH="$work/bin:$PATH"
package() { bash "$repo/image/package-node-update.sh" "$@"; }

# Inspect USTAR identity fields directly, independently of tar's listing
# format (GNU and BSD tar format their numeric-owner columns differently).
anonymous_archive() {
    local archive=$1 offset=0 entry size owner group ids
    gzip -dc "$archive" >"$work/notices.tar"
    while :; do
        entry=$(dd if="$work/notices.tar" bs=1 skip="$offset" count=100 2>/dev/null | tr -d '\000')
        [[ -n $entry ]] || break
        ids=$(dd if="$work/notices.tar" bs=1 skip=$((offset + 108)) count=16 2>/dev/null | tr -d '\000 0')
        [[ -z $ids ]] || die 'archive contains builder uid/gid'
        owner=$(dd if="$work/notices.tar" bs=1 skip=$((offset + 265)) count=32 2>/dev/null | tr -d '\000')
        group=$(dd if="$work/notices.tar" bs=1 skip=$((offset + 297)) count=32 2>/dev/null | tr -d '\000')
        [[ $owner == root && $group == root ]] || die 'archive contains builder account/group'
        [[ $entry == "$asset.licenses/"* ]] || die 'archive exposes an unrelated directory'
        size=$(dd if="$work/notices.tar" bs=1 skip=$((offset + 124)) count=12 2>/dev/null | tr -d '\000 ')
        offset=$((offset + 512 + ((8#$size + 511) / 512) * 512))
    done
}

for arch in x86_64 aarch64; do
    out=$work/output-$arch
    FAKE_HOST=$arch-unknown-linux-gnu package "$out" >/dev/null
    asset=croffle-node-1.2.3-linux-$arch
    [[ $("$out/$asset" --version) == 'croffle 1.2.3' ]] || die 'packaged binary/version differs'
    (
        cd "$out"
        if command -v sha256sum >/dev/null 2>&1; then sha256sum -c "$asset.sha256";
        else shasum -a 256 -c "$asset.sha256"; fi
    ) >/dev/null || die 'published checksum differs from binary'
    anonymous_archive "$out/$asset.licenses.tar.gz"
    tar -tzf "$out/$asset.licenses.tar.gz" | LC_ALL=C sort >"$work/entries"
    printf '%s\n' "$asset.licenses/" "$asset.licenses/LICENSE" "$asset.licenses/licenses/" \
        "$asset.licenses/licenses/croffle-node-third-party.txt" \
        "$asset.licenses/licenses/rust-standard-library.html" >"$work/expected"
    cmp -s "$work/expected" "$work/entries" || die 'unexpected license archive entries'
    tar -xzOf "$out/$asset.licenses.tar.gz" "$asset.licenses/LICENSE" |
        cmp -s - "$repo/node/LICENSE" || die 'node license differs'
    tar -xzOf "$out/$asset.licenses.tar.gz" "$asset.licenses/licenses/rust-standard-library.html" |
        cmp -s - "$FIXTURE_SYSROOT/share/doc/rust/COPYRIGHT-library.html" || die 'Rust notices differ'
    tar -xzOf "$out/$asset.licenses.tar.gz" "$asset.licenses/licenses/croffle-node-third-party.txt" >"$work/third-party"
    [[ $(grep -Fxc 'fixture MIT license' "$work/third-party") == 1 ]] || die 'crate license omitted or duplicated'
    [[ $(grep -Fxc '==== dep-a 1.2.3 (MIT)' "$work/third-party") == 1 ]] || die 'crate identity omitted or duplicated'
done
printf 'ok standalone package: binaries, checksums, complete notices and anonymous archive\n'

reject() {
    local expected=$1
    if package "$work/refused" >"$work/stdout" 2>"$work/stderr"; then die 'invalid package accepted'; fi
    grep -Fq -- "$expected" "$work/stderr" || die "unexpected refusal: $(cat "$work/stderr")"
    [[ ! -e $work/refused ]] || die 'failed package was published'
    [[ -z $(find "$work" -maxdepth 1 -name '.croffle-node-update.*' -print) ]] || die 'failed package left staging files'
}
FAKE_BINARY_VERSION=1.2.2 reject 'built binary version differs'
FAKE_VERSION=01.2.3 reject 'canonical stable product version'
FAKE_DIRTY=1 reject 'committed node sources'
mv "$FIXTURE_SYSROOT/share/doc/rust/COPYRIGHT-library.html" "$work/rust-notices"
reject 'no complete COPYRIGHT-library.html'
mv "$work/rust-notices" "$FIXTURE_SYSROOT/share/doc/rust/COPYRIGHT-library.html"
rm "$CARGO_HOME/registry/src/index/dep-a-1.2.3/LICENSE"
reject 'has no license file to include'
# Existing outputs are never replaced, including when a new build would fail.
if package "$work/output-x86_64" >"$work/stdout" 2>"$work/stderr"; then die 'existing output replaced'; fi
grep -Fq 'already exists' "$work/stderr" || die 'wrong existing-output refusal'
[[ $("$work/output-x86_64/croffle-node-1.2.3-linux-x86_64" --version) == 'croffle 1.2.3' ]] || die 'existing output changed'
for tool in curl wget docker systemctl launchctl; do
    [[ ! -e $work/called-$tool ]] || die "unexpected $tool invocation"
done
printf 'ok standalone package: invalid inputs fail atomically without services or downloads\n'
