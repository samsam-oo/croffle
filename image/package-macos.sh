#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Builds the ready-to-run macOS node package on a Mac: a .tar.gz with one top
# directory, croffle-node-<version>/, that works from wherever it is unpacked,
# without an installer, Rust, or an app in /Applications:
#   - croffle-node, the compiled program for this Mac's CPU, macOS 14 or later;
#   - CuaDriver.app, the official Cua Driver app, byte for byte, with Cua AI's
#     own signature;
#   - LICENSE (croffle-node) and licenses/ (its Rust crates, the Rust standard
#     library, and Cua Driver's LICENSE and THIRD_PARTY_NOTICES.md).
#
#   bash image/package-macos.sh <out.tar.gz> [<cua-driver-rs-V-darwin-universal.tar.gz>]
#
# The Cua Driver release, its SHA-256, and the checks of the archive and the
# app come from node/install-macos.sh. Pass the official archive if you have
# it; without it the pinned release is downloaded over HTTPS. Cargo builds the
# locked dependencies into a private temporary target directory, fetching
# missing ones. Outside the full repository, this script and, as node/, the
# unpacked crate of `cargo package -p croffle-node` with install-macos.sh are
# enough.
#
# The notices of the Rust standard library come from the active toolchain. If
# its copy is missing or incomplete, as with Homebrew's Rust, the official one
# of the same Rust release must be next to this script, at
# licenses/rust-<release>-COPYRIGHT-library.html.
#
# croffle-node is signed ad hoc, not with an Apple Developer ID, and is not
# notarized. No Cua Driver code is run and no macOS permission or Gatekeeper
# setting is touched. <out.tar.gz> must not exist yet; it appears atomically,
# after the package was unpacked again and checked. Exit status: 0 written,
# 1 refused, 64 usage.
set -euo pipefail
umask 022
export LC_ALL=C

repo_root=$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
# Defines the pins, die, cleanup (of WORK and STAGE), and the checks used here.
# shellcheck source=../node/install-macos.sh
. "$repo_root/node/install-macos.sh"

package_usage() {
	printf 'usage: image/package-macos.sh <out.tar.gz> [<official cua-driver-rs darwin-universal .tar.gz>]\n' >&2
	exit 64
}

# Exits unless $1 is a signed program for $arch and macOS $MIN_MACOS that
# loads only libraries every Mac has.
check_node() {
	local node=$1 archs header minos lib
	archs=$(xcrun lipo -archs "$node" | awk '{ $1 = $1; print }') || die 'croffle-node is not a Mach-O file'
	[ "$archs" = "$arch" ] || die "croffle-node is built for '$archs', not $arch"
	header=$(xcrun otool -hv "$node")
	[[ $header =~ [[:space:]]EXECUTE[[:space:]] ]] || die 'croffle-node is not a Mach-O executable'
	minos=$(xcrun otool -l "$node" | awk '$1 == "minos" { print $2 }')
	[ "$minos" = "$MIN_MACOS" ] || die "croffle-node is built for macOS '$minos', not $MIN_MACOS"
	xcrun otool -L "$node" | awk 'NR > 1 { print $1 }' >"$WORK/libraries"
	while IFS= read -r lib; do
		case $lib in
		/usr/lib/* | /System/Library/*) ;;
		*) die "croffle-node needs $lib, which is not part of macOS" ;;
		esac
	done <"$WORK/libraries"
	"$CODESIGN" --verify --strict "$node" || die 'the signature of croffle-node is not valid'
}

# True when $1 is the standard library's notice page with the notices of its
# third-party crates. Homebrew's copy, in share/doc/rustc, lists none of them.
rust_notices_complete() {
	local crate
	[ -f "$1" ] && grep -Fq 'Copyright notices for The Rust Standard Library' "$1" || return 1
	for crate in hashbrown libc rustc-demangle; do
		grep -Fq "https://crates.io/crates/$crate/" "$1" || return 1
	done
}

# Sets RUST_NOTICES to the notices for the standard library of the active
# toolchain, Rust $release, or exits with how to get them.
find_rust_notices() {
	local sysroot bundled official
	sysroot=$(rustc --print sysroot) || die 'rustc --print sysroot failed'
	bundled=$repo_root/image/licenses/rust-$release-COPYRIGHT-library.html
	for RUST_NOTICES in "$sysroot/share/doc/rust/COPYRIGHT-library.html" \
		"$sysroot/share/doc/rustc/COPYRIGHT-library.html" "$bundled"; do
		if rust_notices_complete "$RUST_NOTICES"; then return; fi
	done
	official=rustc-$release-$triple
	die "the Rust $release toolchain in $sysroot has no complete COPYRIGHT-library.html, which the package must include" \
		"Either build with Rust from https://rustup.rs, with its cargo and rustc first on PATH," \
		"or take $official/rustc/share/doc/rust/COPYRIGHT-library.html" \
		"out of https://static.rust-lang.org/dist/$official.tar.xz" \
		"and save it as $bundled" \
		"Then run this script again. Do not use the file of another Rust release."
}

# Writes the license files of every crate linked into croffle-node to $1.
write_crate_licenses() {
	local out=$1 package license name version dir candidate file
	cargo tree --locked -p croffle-node --target "$triple" -e normal,no-proc-macro --prefix none \
		-f '{p}|{l}' >"$WORK/tree" || die 'cargo tree failed'
	# Cargo marks repeated crates with " (*)".
	sed 's/ (\*)$//' "$WORK/tree" | sort -u >"$WORK/crates"
	printf 'croffle-node contains the following Rust crates.\n' >"$out"
	while IFS='|' read -r package license; do
		read -r name version _ <<<"$package"
		[ "$name" != croffle-node ] || continue
		version=${version#v}
		dir=
		for candidate in "$cargo_home"/registry/src/*/"$name-$version"; do
			if [ -d "$candidate" ]; then dir=$candidate; fi
		done
		[ -n "$dir" ] || die "the source of $name $version is not in $cargo_home/registry"
		printf '\n==== %s %s (%s)\n' "$name" "$version" "$license" >>"$out"
		find "$dir" -maxdepth 1 -type f \( -iname 'licen[cs]e*' -o -iname 'unlicense*' -o -iname 'copying*' \
			-o -iname 'copyright*' -o -iname 'notice*' \) -print | sort >"$WORK/license-files"
		if [ ! -s "$WORK/license-files" ]; then
			[ "$license" = Apache-2.0 ] || die "$name $version ($license) has no license file to include"
			printf '\nThe crate has no license file. The Apache License 2.0 is in ../LICENSE.\n' >>"$out"
			continue
		fi
		while IFS= read -r file; do
			printf '\n---- %s\n\n' "${file##*/}" >>"$out"
			cat -- "$file" >>"$out"
			printf '\n' >>"$out"
		done <"$WORK/license-files"
	done <"$WORK/crates"
}

(($# == 1 || $# == 2)) || package_usage
out=$1
given=${2:-}
[[ -n $out && $out != -* && $given != -* ]] || package_usage
[ "$(uname -s)" = Darwin ] || die 'the package holds a compiled macOS program; build it on a Mac'
[[ ! -e $out && ! -L $out ]] || die "$out already exists; choose a new output path"
out_dir=$(cd -- "$(dirname -- "$out")" 2>/dev/null && pwd) ||
	die "the output directory $(dirname -- "$out") does not exist"
out=$out_dir/$(basename -- "$out")
case $given in
'' | /*) ;;
*) given=$PWD/$given ;;
esac

check_build_tools
# Finds the workspace in the repository, and the crate alone without it.
cd -- "$repo_root/node"
rustc_version=$(rustc -vV) || die 'rustc -vV failed'
triple=$(sed -n 's/^host: //p' <<<"$rustc_version")
release=$(sed -n 's/^release: //p' <<<"$rustc_version")
case $triple in
aarch64-apple-darwin) arch=arm64 ;;
x86_64-apple-darwin) arch=x86_64 ;;
*) die "the active Rust toolchain is for '$triple', not for a Mac" ;;
esac
# Before the download and the build, so that a missing file costs no time.
find_rust_notices
cargo_home=${CARGO_HOME:-$HOME/.cargo}

trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP
WORK=$(mktemp -d "${TMPDIR:-/tmp}/croffle-package.XXXXXX") || die 'could not create a temporary directory'
WORK=$(cd -P -- "$WORK" && pwd)

fetch_archive "$given"
mkdir "$WORK/driver"
unpack_release "$WORK/driver"
for program in "$RELEASE"/CuaDriver.app/Contents/MacOS/*; do
	xcrun lipo "$program" -verify_arch "$arch" || die "${program##*/} in CuaDriver.app does not run on $arch"
done

# The remaps keep this machine's paths out of panic messages.
sep=$(printf '\037')
MACOSX_DEPLOYMENT_TARGET=$MIN_MACOS \
	CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$cargo_home=cargo$sep--remap-path-prefix=$repo_root=croffle$sep--remap-path-prefix=$WORK=build" \
	cargo build --release --locked -p croffle-node --target "$triple" --target-dir "$WORK/target" ||
	die 'cargo build failed'
built=$WORK/target/$triple/release/croffle-node
version_line=$("$built" --version) || die 'the built croffle-node does not run'
[[ $version_line =~ ^croffle-node\ [0-9][0-9A-Za-z.+-]*$ ]] || die "unexpected croffle-node version: $version_line"
top=croffle-node-${version_line#croffle-node }

pkg=$WORK/stage/$top
mkdir -p "$pkg/licenses/cua-driver"
cp -- "$built" "$pkg/croffle-node"
chmod 0755 "$pkg/croffle-node"
"$CODESIGN" --force --sign - --identifier croffle-node "$pkg/croffle-node" || die 'could not sign croffle-node'
mv -- "$RELEASE/CuaDriver.app" "$pkg/CuaDriver.app"
cp -- "$repo_root/node/LICENSE" "$pkg/LICENSE"
for notice in $NOTICES; do
	cp -- "$RELEASE/$notice" "$pkg/licenses/cua-driver/$notice"
done
cp -- "$RUST_NOTICES" "$pkg/licenses/rust-standard-library.html"
write_crate_licenses "$pkg/licenses/croffle-node-third-party.txt"
chmod 0644 "$pkg/LICENSE" "$pkg"/licenses/*.* "$pkg"/licenses/cua-driver/*
if [[ ${HOME:-} == /?* ]] && grep -Fq -- "$HOME/" "$pkg/croffle-node"; then
	say "Note: croffle-node contains this account's home directory path, $HOME."
fi

# No builder account, extended attributes, or AppleDouble files in the
# archive. macOS has bsdtar; the offline tests also run this with GNU tar.
case $("$TAR" --version) in
*bsdtar*) tar_flags=(--uid 0 --gid 0 --uname root --gname root --no-xattrs --no-mac-metadata) ;;
*) tar_flags=(--owner=root:0 --group=root:0) ;;
esac
# Next to the output, so that publishing is one link on the same volume.
STAGE=$(mktemp -d "$out_dir/.croffle-node-package.XXXXXX") || die "could not write in $out_dir"
COPYFILE_DISABLE=1 "$TAR" --format=ustar "${tar_flags[@]}" -C "$WORK/stage" -cf - "$top" |
	gzip -n -9 >"$STAGE/package.tar.gz"

mkdir "$WORK/unpacked"
"$TAR" -xzf "$STAGE/package.tar.gz" -C "$WORK/unpacked"
diff -r "$WORK/stage" "$WORK/unpacked" >/dev/null || die 'the unpacked package differs from what was packed'
check_node "$WORK/unpacked/$top/croffle-node"
[ "$("$WORK/unpacked/$top/croffle-node" --version)" = "$version_line" ] || die 'the unpacked croffle-node does not run'
inspect_app "$WORK/unpacked/$top/CuaDriver.app" || die "the unpacked CuaDriver.app $PROBLEM"

if ! ln -- "$STAGE/package.tar.gz" "$out"; then
	[[ ! -e $out && ! -L $out ]] || die "$out appeared while packaging; it was left untouched"
	die "could not create $out"
fi
say "Package $top/ for macOS $MIN_MACOS or later on $arch written to $out (SHA-256 $(sha256_of "$out"))"
