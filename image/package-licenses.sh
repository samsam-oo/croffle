#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Shared node packaging notices. Source only; the caller supplies die,
# repo_root, release, triple, WORK and cargo_home. Notice files live one
# directory below the node LICENSE, as in the ready-to-run Mac bundle.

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

# Writes the license files of third-party crates linked into croffle to $1.
write_crate_licenses() {
	local out=$1 package license name version dir candidate file
	cargo tree --locked -p croffle-node --target "$triple" -e normal,no-proc-macro --prefix none \
		-f '{p}|{l}' >"$WORK/tree" || die 'cargo tree failed'
	# Cargo marks repeated crates with " (*)".
	sed 's/ (\*)$//' "$WORK/tree" | sort -u >"$WORK/crates"
	printf 'croffle-node, croffle-channel and croffle-provider are covered by ../LICENSE.\n' >"$out"
	printf 'croffle contains the following third-party Rust crates.\n' >>"$out"
	while IFS='|' read -r package license; do
		read -r name version _ <<<"$package"
		case $name in
		croffle-node | croffle-channel | croffle-provider) continue ;;
		esac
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
