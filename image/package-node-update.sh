#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Produce standalone node update assets locally. Never publish or install.
# Run on each native Linux/macOS architecture with the pinned Rust toolchain:
#   bash image/package-node-update.sh <new-output-directory>
# Identical locked source/toolchain/platform inputs are required to reproduce
# a build; this does not claim bit-for-bit builds across different SDKs/libcs.
set -euo pipefail
umask 022
export LC_ALL=C

die() { printf 'package-node-update: %s\n' "$*" >&2; exit 1; }
[[ $# == 1 && -n $1 && $1 != -* ]] || die 'usage: bash image/package-node-update.sh <new-output-directory>'
root=$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
repo_root=$root
# shellcheck source=package-licenses.sh
. "$repo_root/image/package-licenses.sh"
out=$1
[[ $out == /* ]] || out=$PWD/$out
[[ ! -e $out && ! -L $out ]] || die 'output directory already exists'
parent=$(cd -- "$(dirname -- "$out")" && pwd)
out=$parent/$(basename -- "$out")
cd -- "$root"
[[ -z $(git status --porcelain --untracked-files=all -- node Cargo.toml Cargo.lock) ]] ||
    die 'package only committed node sources and lockfile'

rust=$(rustc -vV)
triple=$(sed -n 's/^host: //p' <<<"$rust")
release=$(sed -n 's/^release: //p' <<<"$rust")
case $triple in
x86_64-unknown-linux-gnu) platform=linux-x86_64 ;;
aarch64-unknown-linux-gnu) platform=linux-aarch64 ;;
x86_64-apple-darwin) platform=macos-x86_64 ;;
aarch64-apple-darwin) platform=macos-aarch64 ;;
*) die 'build natively on GNU Linux or macOS, x86_64 or aarch64' ;;
esac
case $platform:$(uname -s) in
linux-*:Linux | macos-*:Darwin) ;;
*) die 'the compiler host must match the packaging host' ;;
esac

id=$(cargo pkgid --locked -p croffle-node)
version=${id##*[#@]}
[[ $version =~ ^(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})$ ]] || die 'node must have a canonical stable product version'
asset=croffle-node-$version-$platform
stage=$(mktemp -d "$parent/.croffle-node-update.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP
cargo_home=${CARGO_HOME:-$HOME/.cargo}
find_rust_notices
export SOURCE_DATE_EPOCH
SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)
# Preserve the normal worktree target/; path remapping removes builder paths.
sep=$(printf '\037')
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$cargo_home=cargo${sep}--remap-path-prefix=$root=croffle"
if [[ $platform == macos-* ]]; then export MACOSX_DEPLOYMENT_TARGET=14.0; fi
cargo build --release --locked -p croffle-node --bin croffle --target "$triple"
cp -- "target/$triple/release/croffle" "$stage/$asset"
chmod 0755 "$stage/$asset"
if [[ $platform == macos-* ]]; then
    /usr/bin/codesign --force --sign - --timestamp=none --identifier croffle-node "$stage/$asset"
fi
[[ $("$stage/$asset" --version) == "croffle $version" ]] || die 'built binary version differs from product version'
size=$(wc -c <"$stage/$asset")
((size > 0 && size <= 134217728)) || die 'binary exceeds updater size limit'

# These accompany the raw binary; the installed driver is not replaced.
WORK=$stage/.work
mkdir -p "$WORK" "$stage/$asset.licenses/licenses"
cp node/LICENSE "$stage/$asset.licenses/LICENSE"
write_crate_licenses "$stage/$asset.licenses/licenses/croffle-node-third-party.txt"
cp -- "$RUST_NOTICES" "$stage/$asset.licenses/licenses/rust-standard-library.html"
rm -r -- "$WORK"
# As in the Mac bundle, omit builder identity, xattrs and AppleDouble files.
case $(tar --version) in
*bsdtar*) tar_flags=(--uid 0 --gid 0 --uname root --gname root --no-xattrs --no-mac-metadata) ;;
*) tar_flags=(--owner=root:0 --group=root:0) ;;
esac
COPYFILE_DISABLE=1 tar --format=ustar "${tar_flags[@]}" -C "$stage" -cf - "$asset.licenses" |
    gzip -n >"$stage/$asset.licenses.tar.gz"
rm -r -- "$stage/$asset.licenses"
(
    cd -- "$stage"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$asset" >"$asset.sha256"
    else
        shasum -a 256 "$asset" >"$asset.sha256"
    fi
)
mv -- "$stage" "$out"
printf 'Prepared %s and its SHA-256 in %s; nothing published or installed.\n' "$asset" "$out"
