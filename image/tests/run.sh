#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Offline, deterministic tests for the node installer (image/install.sh), the
# VM seed builder (image/build.sh seed, iso, and the pin checks of
# artifacts), the first-boot bundle verification (image/vm/firstboot.sh
# verify), and the macOS node packager (image/package-macos.sh, run from a
# fake checkout with stand-ins for cargo, rustc, and Apple's tools, so it
# proves nothing about a real Mac). Uses fake artifacts in a private temporary
# directory. docker, curl, wget, and xorriso are shadowed by stubs that fail
# the run if called, so no test builds, pulls, downloads, or boots anything.
#
#   bash image/tests/run.sh
set -euo pipefail

image=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
readonly image
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

mkdir "$work/guard"
for tool in docker curl wget xorriso; do
	printf '#!/bin/sh\n: >"%s/called-%s"\nexit 99\n' "$work" "$tool" >"$work/guard/$tool"
	chmod 0755 "$work/guard/$tool"
done
export PATH="$work/guard:$PATH"

posix_sh=$(command -v dash || command -v sh)
readonly posix_sh

passed=0
ok() {
	passed=$((passed + 1))
	printf 'ok %s\n' "$1"
}
die() {
	printf 'FAIL %s\n' "$*" >&2
	exit 1
}

# expect_fail <name> <expected stderr text> <command...>
expect_fail() {
	local name=$1 want=$2
	shift 2
	if "$@" >/dev/null 2>"$work/stderr"; then
		die "$name: unexpectedly succeeded"
	fi
	grep -Fq -- "$want" "$work/stderr" || die "$name: wrong error: $(cat "$work/stderr")"
	ok "$name"
}

sha256_of() {
	if command -v sha256sum >/dev/null 2>&1; then
		sha256sum "$1" | cut -d ' ' -f 1
	else
		shasum -a 256 "$1" | cut -d ' ' -f 1
	fi
}

# A file with the executable magic number of this OS and the given payload.
fake_binary() {
	case $(uname -s) in
	Darwin) printf '\317\372\355\376' >"$1" ;;
	*) printf '\177ELF\002\001\001\000' >"$1" ;;
	esac
	printf 'fake croffle %s\n' "$2" >>"$1"
}

install_sh() {
	"$posix_sh" "$image/install.sh" "$@"
}

# ---------------------------------------------------------------- installer
bin=$work/bin
target=$bin/croffle
fake_binary "$work/node-a" a
fake_binary "$work/node-b" b
hash_a=$(sha256_of "$work/node-a")
hash_b=$(sha256_of "$work/node-b")

install_sh --source "$work/node-a" --sha256 "$hash_a" --bin-dir "$bin" >/dev/null
cmp -s "$work/node-a" "$target" || die 'install: installed bytes differ'
[[ $(ls -l "$target" | cut -c1-10) == -rwxr-xr-x ]] || die 'install: mode is not 0755'
ok 'install: matching SHA-256 installs the binary with mode 0755'

upper=$(printf '%s' "$hash_b" | tr 'abcdef' 'ABCDEF')
install_sh --sha256 "$upper" --source "$work/node-b" --bin-dir "$bin" >/dev/null
cmp -s "$work/node-b" "$target" || die 'install: replacement differs'
ok 'install: upper-case hash accepted and an existing binary replaced'

expect_fail 'install: wrong SHA-256 is refused' 'SHA-256 mismatch' \
	install_sh --source "$work/node-a" --sha256 "$hash_b" --bin-dir "$bin"
cmp -s "$work/node-b" "$target" || die 'install: failed install changed the binary'
[[ -z $(find "$bin" -name '.croffle.*') ]] || die 'install: staged file left behind'
ok 'install: refused install leaves the existing binary and no staged file'

expect_fail 'install: SHA-256 is mandatory' '--sha256 is required' \
	install_sh --source "$work/node-a" --bin-dir "$bin"
expect_fail 'install: short hash refused' '64 hexadecimal digits' \
	install_sh --source "$work/node-a" --sha256 "${hash_a:1}" --bin-dir "$bin"
expect_fail 'install: non-hex hash refused' '64 hexadecimal digits' \
	install_sh --source "$work/node-a" --sha256 "g${hash_a:1}" --bin-dir "$bin"
expect_fail 'install: source is mandatory' '--source is required' \
	install_sh --sha256 "$hash_a" --bin-dir "$bin"
expect_fail 'install: plain http refused' 'only https:// URLs or local files' \
	install_sh --source http://engine.example.com/croffle --sha256 "$hash_a" --bin-dir "$bin"
expect_fail 'install: file URL refused' 'only https:// URLs or local files' \
	install_sh --source "file://$work/node-a" --sha256 "$hash_a" --bin-dir "$bin"
expect_fail 'install: URL credentials refused' 'credentials' \
	install_sh --source https://user:secret@engine.example.com/croffle --sha256 "$hash_a" --bin-dir "$bin"
expect_fail 'install: directory source refused' 'not a regular file' \
	install_sh --source "$work" --sha256 "$hash_a" --bin-dir "$bin"
: >"$work/empty"
expect_fail 'install: empty source refused' 'empty' \
	install_sh --source "$work/empty" --sha256 "$(sha256_of "$work/empty")" --bin-dir "$bin"
printf '#!/bin/sh\necho hi\n' >"$work/script"
expect_fail 'install: non-executable format refused even with matching hash' 'executable' \
	install_sh --source "$work/script" --sha256 "$(sha256_of "$work/script")" --bin-dir "$bin"
cmp -s "$work/node-b" "$target" || die 'install: format check changed the binary'
mkdir "$work/linkbin"
ln -s "$work/node-a" "$work/linkbin/croffle"
expect_fail 'install: symlinked target refused' 'symbolic link' \
	install_sh --source "$work/node-a" --sha256 "$hash_a" --bin-dir "$work/linkbin"
expect_fail 'install: unknown argument refused' 'unknown argument' \
	install_sh --source "$work/node-a" --sha256 "$hash_a" --bin-dir "$bin" --pair

# ------------------------------------------------------------- seed builder
make_artifacts() {
	local dir=$1
	mkdir -p "$dir/images" "$dir/deploy/caddy" "$dir/deploy/postgres/initdb" "$dir/LICENSES" "$dir/source"
	fake_binary "$dir/croffle" bundle
	for name in engine postgres caddy; do
		printf 'fake %s image archive\n' "$name" >"$dir/images/$name.tar"
	done
	printf 'name: croffle\n' >"$dir/deploy/compose.yaml"
	printf 'services: {}\n' >"$dir/deploy/compose.cli.yaml"
	printf 'http://:8080 {}\n' >"$dir/deploy/caddy/Caddyfile"
	printf '#!/bin/sh\n' >"$dir/deploy/postgres/initdb/10-role.sh"
	printf 'AGPL text\n' >"$dir/LICENSES/AGPL-3.0-or-later.txt"
	printf 'Apache text\n' >"$dir/LICENSES/Apache-2.0.txt"
	printf 'source notice\n' >"$dir/SOURCE"
	printf 'commit 0000000000000000000000000000000000000000\n' >"$dir/VERSION"
	printf 'fake source archive\n' >"$dir/source/croffle-0000000000000000000000000000000000000000.tar.gz"
}

manifest_hash() {
	sha256_of "$1/croffle/SHA256SUMS"
}

key_file=$work/id.pub
printf 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIPlaceholderPlaceholderPlaceholderPlace operator@example\n' >"$key_file"
make_artifacts "$work/artifacts"

bash "$image/build.sh" seed --artifacts "$work/artifacts" --out "$work/seed1" --ssh-key "$key_file" >/dev/null
hash=$(manifest_hash "$work/seed1")
grep -Fqx "  - [/usr/local/libexec/croffle-firstboot, install, \"$hash\"]" "$work/seed1/user-data" ||
	die 'seed: user-data does not pin the manifest hash'
grep -Fq 'operator@example' "$work/seed1/user-data" || die 'seed: SSH key missing'
! grep -q '@[A-Z0-9_]*@' "$work/seed1/user-data" || die 'seed: placeholder left'
sed -n 's/^    content: //p' "$work/seed1/user-data" | base64 -d >"$work/firstboot.decoded"
cmp -s "$work/firstboot.decoded" "$image/vm/firstboot.sh" || die 'seed: embedded first-boot script differs'
grep -Fqx "instance-id: croffle-${hash:0:16}" "$work/seed1/meta-data" || die 'seed: meta-data'
sh "$image/vm/firstboot.sh" verify "$work/seed1/croffle" "$hash" >/dev/null
ok 'seed: renders user-data pinning the manifest, embeds the first-boot script, verifies'

bash "$image/build.sh" seed --artifacts "$work/artifacts" --out "$work/seed2" --ssh-key "$key_file" >/dev/null
diff -r "$work/seed1" "$work/seed2" >/dev/null || die 'seed: output is not deterministic'
ok 'seed: identical inputs give an identical seed'

expect_fail 'seed: existing output refused' 'already exists' \
	bash "$image/build.sh" seed --artifacts "$work/artifacts" --out "$work/seed1" --ssh-key "$key_file"

seed_fails() {
	local name=$1 want=$2 dir=$3 key=${4:-$key_file}
	expect_fail "$name" "$want" bash "$image/build.sh" seed --artifacts "$dir" --out "$work/seed-bad" --ssh-key "$key"
	[[ ! -e $work/seed-bad ]] || die "$name: partial seed left behind"
}

make_artifacts "$work/a-link"
ln -s ../croffle "$work/a-link/images/link.tar"
seed_fails 'seed: symlink in artifacts refused' 'symbolic link' "$work/a-link"
make_artifacts "$work/a-missing"
rm "$work/a-missing/VERSION"
seed_fails 'seed: missing required file refused' 'required file missing: VERSION' "$work/a-missing"
for required in images/engine.tar images/postgres.tar images/caddy.tar deploy/compose.cli.yaml; do
	make_artifacts "$work/a-offline"
	rm "$work/a-offline/$required"
	seed_fails "seed: offline startup requires $required" "required file missing: $required" "$work/a-offline"
done
make_artifacts "$work/a-extra-image"
printf 'unexpected image\n' >"$work/a-extra-image/images/extra.tar"
seed_fails 'seed: extra image refused even with a matching manifest' 'not allowed' "$work/a-extra-image"
make_artifacts "$work/a-nosource"
rm "$work/a-nosource"/source/*
seed_fails 'seed: missing corresponding source refused' 'source archive is missing' "$work/a-nosource"
make_artifacts "$work/a-extra"
printf 'x\n' >"$work/a-extra/notes.txt"
seed_fails 'seed: unexpected file name refused' 'not allowed' "$work/a-extra"
make_artifacts "$work/a-sums"
: >"$work/a-sums/SHA256SUMS"
seed_fails 'seed: pre-existing SHA256SUMS refused' 'already contain SHA256SUMS' "$work/a-sums"
printf 'ssh-ed25519 AAAA bad|comment\n' >"$work/bad.pub"
seed_fails 'seed: malformed SSH key refused' 'OpenSSH public key' "$work/artifacts" "$work/bad.pub"
cat "$key_file" "$key_file" >"$work/two.pub"
seed_fails 'seed: more than one SSH key refused' 'exactly one key' "$work/artifacts" "$work/two.pub"

# ------------------------------------------------------- first-boot verify
copy_bundle() {
	rm -rf "$work/b"
	cp -RP "$work/seed1/croffle" "$work/b"
}
verify_fails() {
	expect_fail "$1" "$2" sh "$image/vm/firstboot.sh" verify "$work/b" "${3:-$hash}"
}
# Rewrites SHA256SUMS through a filter and prints the hash of the result.
rewrite_manifest() {
	"$@" <"$work/b/SHA256SUMS" >"$work/sums.new"
	mv "$work/sums.new" "$work/b/SHA256SUMS"
	sha256_of "$work/b/SHA256SUMS"
}

copy_bundle
printf 'tampered' >>"$work/b/images/engine.tar"
verify_fails 'verify: tampered file refused' 'SHA-256 mismatch: images/engine.tar'
copy_bundle
verify_fails 'verify: manifest not matching the pinned hash refused' 'does not match the pinned hash' \
	"$(printf '%064d' 0)"
copy_bundle
verify_fails 'verify: upper-case pinned hash refused' '64 lowercase' "$(printf '%s' "$hash" | tr 'a-f' 'A-F')"
copy_bundle
printf 'x\n' >"$work/b/images/extra.tar"
verify_fails 'verify: unlisted file refused' 'does not list'
copy_bundle
rm "$work/b/SOURCE"
verify_fails 'verify: missing listed file refused' 'missing file: SOURCE'
copy_bundle
ln -s ../croffle "$work/b/images/link.tar"
verify_fails 'verify: symlink refused' 'symbolic link'
copy_bundle
mkfifo "$work/b/images/pipe.tar"
verify_fails 'verify: special file refused' 'special file'
copy_bundle
h=$(rewrite_manifest sed 's|  VERSION$|  ../VERSION|')
verify_fails 'verify: traversal path refused' 'not allowed' "$h"
copy_bundle
h=$(rewrite_manifest sed 's|  VERSION$|  /etc/VERSION|')
verify_fails 'verify: absolute path refused' 'not allowed' "$h"
copy_bundle
h=$(rewrite_manifest sort -r)
verify_fails 'verify: unsorted manifest refused' 'sorted and unique' "$h"
copy_bundle
h=$(rewrite_manifest sed 's|  VERSION$| VERSION|')
verify_fails 'verify: malformed manifest line refused' 'malformed line' "$h"
copy_bundle
h=$(rewrite_manifest sed '/  VERSION$/d')
rm "$work/b/VERSION"
verify_fails 'verify: bundle without a required file refused' 'required file missing: VERSION' "$h"

copy_bundle
printf 'tampered' >>"$work/b/croffle"
mkdir "$work/seed3"
cp -RP "$work/b" "$work/seed3/croffle"
cp "$work/seed1/user-data" "$work/seed1/meta-data" "$work/seed3/"
expect_fail 'iso: tampered seed refused before packing' 'SHA-256 mismatch: croffle' \
	bash "$image/build.sh" iso --seed "$work/seed3" --out "$work/seed.iso"
[[ ! -e $work/seed.iso ]] || die 'iso: output written for a tampered seed'

# ------------------------------------------------------ artifacts pin checks
compose_ref() {
	sed -n "s/^[[:space:]]*image:[[:space:]]*\\($1:[^[:space:]]*\\).*/\\1/p" "$image/../deploy/compose.yaml"
}
pg_ref=$(compose_ref postgres)
caddy_ref=$(compose_ref caddy)
[[ -n $pg_ref && -n $caddy_ref ]] || die 'pins: compose.yaml images not found'
digest=sha256:$(printf '%064d' 1)
artifacts_fails() {
	expect_fail "$1" "$2" bash "$image/build.sh" artifacts --pins "$work/pins" --out "$work/art-out" "${@:3}"
	[[ ! -e $work/art-out ]] || die "$1: output created"
}
printf '# reviewed pins\n%s@%s\n' "$pg_ref" "$digest" >"$work/pins"
artifacts_fails 'pins: missing pin refused' "missing pin for $caddy_ref"
printf '%s@%s\n' "$caddy_ref" "$digest" >"$work/pins"
artifacts_fails 'pins: shared engine image needs no operator pin' "missing pin for $pg_ref"
printf '%s@%s\n%s@%s\ncroffle-engine:local@%s\n' "$pg_ref" "$digest" "$caddy_ref" "$digest" "$digest" >"$work/pins"
artifacts_fails 'pins: operator cannot replace the shared engine build' 'does not use: croffle-engine:local'
printf '%s@%s\n%s@%s\n%s@%s\n' "$pg_ref" "$digest" "$caddy_ref" "$digest" "$pg_ref" "$digest" >"$work/pins"
artifacts_fails 'pins: duplicate pin refused' "duplicate pin: $pg_ref"
printf '%s\n%s@%s\n' "$pg_ref" "$caddy_ref" "$digest" >"$work/pins"
artifacts_fails 'pins: tag without digest refused' 'malformed pin'
printf '%s@sha256:abc\n%s@%s\n' "$pg_ref" "$caddy_ref" "$digest" >"$work/pins"
artifacts_fails 'pins: short digest refused' 'malformed pin'
printf '%s@%s\n%s@%s\nredis:8@%s\n' "$pg_ref" "$digest" "$caddy_ref" "$digest" "$digest" >"$work/pins"
artifacts_fails 'pins: image not used by Compose refused' 'does not use: redis:8'
printf '%s@%s\n%s@%s\n' "$pg_ref" "$digest" "$caddy_ref" "$digest" >"$work/pins"
artifacts_fails 'pins: unsupported platform refused' '--platform must be' --platform windows/amd64
rm "$work/pins"
artifacts_fails 'pins: missing pins file refused' 'pins file does not exist'

# -------------------------------------------------------- macOS node package
# A fake checkout: the packager, and the real installer with fake pins and
# with stand-ins for the tools it calls by absolute path. The fake programs
# are shell scripts whose "# <field>: <value>" lines the fake xcrun reports.
repo=$work/repo
mac=$work/mac
driver=cua-driver-rs-0.78.0-darwin-universal
crates=$mac/cargo-home/registry/src/index
mkdir -p "$repo/image" "$repo/node" "$mac/bin" "$mac/abs" "$mac/sysroot/share/doc/rust" \
	"$mac/homebrew/share/doc/rustc" \
	"$crates/dep-a-1.2.3/src" "$crates/dep-b-0.1.0" "$crates/dep-c-0.1.0" "$work/pkg"
cp "$image/package-macos.sh" "$image/package-licenses.sh" "$repo/image/"
cp "$image/../node/LICENSE" "$repo/node/"
# rust_notices <crate...>: a notice page listing these third-party crates
rust_notices() {
	printf '<h1>Copyright notices for The Rust Standard Library</h1>\n'
	(($# == 0)) || printf '<a href="https://crates.io/crates/%s/1.0.0">\n' "$@"
}
rust_notices cfg-if hashbrown libc rustc-demangle >"$mac/sysroot/share/doc/rust/COPYRIGHT-library.html"
printf 'dep-a MIT text\n' >"$crates/dep-a-1.2.3/LICENSE-MIT"
printf 'dep-a copyright\n' >"$crates/dep-a-1.2.3/COPYRIGHT"
printf 'not a license\n' >"$crates/dep-a-1.2.3/README.md"

printf '#!/bin/sh\necho "${FAKE_OS:-Darwin}"\n' >"$mac/bin/uname"
printf '#!/bin/sh\necho /fake/developer\n' >"$mac/bin/xcode-select"
cat >"$mac/bin/rustc" <<EOF
#!/bin/sh
case \$1 in
-vV) printf 'rustc fake\nhost: %s\nrelease: 1.100.1\n' "\${FAKE_HOST:-aarch64-apple-darwin}" ;;
*) echo "\${FAKE_SYSROOT:-$mac/sysroot}" ;;
esac
EOF
cat >"$mac/bin/cargo" <<EOF
#!/bin/sh
case \$1 in
build)
	pwd >"$mac/build-dir"
	printf '%s\n' "\$*" >"$mac/build-args"
	printf '%s\n' "\$MACOSX_DEPLOYMENT_TARGET" >"$mac/build-target"
	printf '%s\n' "\$SDKROOT" >"$mac/build-sdk"
	while [ \$# -gt 0 ]; do
		case \$1 in
		--target) triple=\$2 ;;
		--target-dir) dir=\$2 ;;
		esac
		shift
	done
	mkdir -p "\$dir/\$triple/release"
	cp "$mac/node" "\$dir/\$triple/release/croffle"
	;;
tree)
	printf '%s\n' "\$*" >"$mac/tree-args"
	cat "$mac/tree"
	;;
*) exit 2 ;;
esac
EOF
cat >"$mac/bin/xcrun" <<'EOF'
#!/bin/sh
field() { sed -n "s/^# $1: //p" "$file"; }
case "$1 ${2:-}" in
'--find swift') echo /fake/swift ;;
'--sdk macosx')
	if [ "${FAKE_SDK-15.0}" = error ]; then
		echo 'xcrun: error: SDK "macosx" cannot be located' >&2
		exit 1
	fi
	case ${3:-} in
	--show-sdk-version) echo "${FAKE_SDK-15.0}" ;;
	--show-sdk-path) echo /fake/MacOSX.sdk ;;
	*) exit 2 ;;
	esac
	;;
'lipo -archs') file=$3; field arch ;;
'lipo '*) file=$2; case " $(field arch) " in *" $4 "*) ;; *) exit 1 ;; esac ;;
'otool -hv') file=$3; printf 'MH_MAGIC_64 CPU ALL 0x00 %s 23 1968 PIE\n' "$(field type)" ;;
'otool -l') file=$3; printf '      cmd LC_BUILD_VERSION\n    minos %s\n      sdk 15.0\n' "$(field minos)" ;;
'otool -L')
	file=$3
	printf '%s:\n' "$file"
	field lib | sed 's/$/ (compatibility version 1.0.0)/'
	;;
*) exit 2 ;;
esac
EOF
# Signs a program by appending a line; an app is signed when its seal names
# its signer and the checksum of its executable.
cat >"$mac/abs/codesign" <<'EOF'
#!/bin/sh
for last; do :; done
case $1 in
--force) [ "$2 $3" = '--sign -' ] && printf '# ad hoc signature\n' >>"$last" ;;
--verify)
	if [ -d "$last" ]; then
		case "$*" in *'anchor apple generic'*YCK386LBJ7*) ;; *) exit 2 ;; esac
		[ "$(cat "$last/Contents/_CodeSignature/CodeResources")" = \
			"Cua AI $(cksum <"$last/Contents/MacOS/cua-driver")" ]
	else
		[ "$(tail -n 1 "$last")" = '# ad hoc signature' ]
	fi
	;;
*) exit 2 ;;
esac
EOF
cat >"$mac/abs/PlistBuddy" <<'EOF'
#!/bin/sh
value=$(sed -n "s|^<key>${2#Print :}</key><string>\(.*\)</string>$|\1|p" "$3")
[ -n "$value" ] && printf '%s\n' "$value"
EOF
cat >"$mac/abs/curl" <<EOF
#!/bin/sh
printf '%s\n' "\$@" >"$mac/curl-args"
while [ \$# -gt 0 ]; do
	[ "\$1" = --output ] && out=\$2
	shift
done
cp "$work/driver.tar.gz" "\$out"
EOF
chmod 0755 "$mac"/bin/* "$mac"/abs/*

# make_node <arch> <minimum macOS> <Mach-O type> <library...>
make_node() {
	{
		printf '#!/bin/sh\n[ "$*" = --version ] && echo "croffle 0.0.0"\n'
		printf '# arch: %s\n# minos: %s\n# type: %s\n' "$1" "$2" "$3"
		shift 3
		printf '# lib: %s\n' "$@"
	} >"$mac/node"
	chmod 0755 "$mac/node"
}
good_node() {
	make_node "${1:-arm64}" 14.0 EXECUTE /usr/lib/libSystem.B.dylib /usr/lib/swift/libswiftCore.dylib \
		/System/Library/Frameworks/ScreenCaptureKit.framework/Versions/A/ScreenCaptureKit
}
good_tree() {
	printf '%s\n' "croffle-node v0.0.0 ($repo/node)|Apache-2.0" \
		"croffle-channel v0.0.0 ($repo/node/channel)|Apache-2.0" \
		"croffle-provider v0.0.0 ($repo/node/provider)|Apache-2.0" 'dep-a v1.2.3|MIT OR Apache-2.0' \
		'dep-b v0.1.0|Apache-2.0' 'dep-a v1.2.3|MIT OR Apache-2.0 (*)' >"$mac/tree"
}
# make_driver <signer> <version> <CPUs>: a release directory in $release
release=$work/driver-src/$driver
make_driver() {
	local app=$release/CuaDriver.app/Contents
	rm -rf "$work/driver-src"
	mkdir -p "$app/MacOS" "$app/_CodeSignature" "$app/Resources"
	printf 'MIT License (fake)\n' >"$release/LICENSE"
	printf 'Third-party notices (fake)\n' >"$release/THIRD_PARTY_NOTICES.md"
	printf 'not packaged\n' >"$release/libcua_driver_sdk.dylib"
	printf '<key>%s</key><string>%s</string>\n' CFBundleIdentifier com.trycua.driver \
		CFBundleExecutable cua-driver CFBundleShortVersionString "$2" >"$app/Info.plist"
	printf '#!/bin/sh\n: >"%s/driver-ran"\n# arch: %s\n' "$mac" "$3" >"$app/MacOS/cua-driver"
	printf '# arch: %s\n' "$3" >"$app/MacOS/cua-cursor-theme"
	chmod 0755 "$app"/MacOS/*
	printf 'icon\n' >"$app/Resources/AppIcon.icns"
	printf '%s %s\n' "$1" "$(cksum <"$app/MacOS/cua-driver")" >"$app/_CodeSignature/CodeResources"
}
# Packs $release as <archive> and pins it in the fake checkout.
pin_driver() {
	# COPYFILE_DISABLE: macOS tar would add "._" files for extended attributes.
	COPYFILE_DISABLE=1 tar -C "$work/driver-src" -cf - "$driver" | gzip -n >"$1"
	sed -e "s|^SHA256=.*|SHA256=$(sha256_of "$1")|" -e "s|^CODESIGN=.*|CODESIGN=$mac/abs/codesign|" \
		-e "s|^PLISTBUDDY=.*|PLISTBUDDY=$mac/abs/PlistBuddy|" -e "s|^CURL=.*|CURL=$mac/abs/curl|" \
		-e 's|^VERSION=.*|VERSION=0.78.0|' "$image/../node/install-macos.sh" >"$repo/node/install-macos.sh"
}
package_sh() {
	PATH="$mac/bin:$PATH" CARGO_HOME="$mac/cargo-home" bash "$repo/image/package-macos.sh" "$@"
}
pkg_fails() {
	local name=$1 want=$2
	shift 2
	expect_fail "$name" "$want" package_sh "$work/pkg/bad.tar.gz" "$@"
	[[ ! -e $work/pkg/bad.tar.gz && -z $(find "$work/pkg" -name '.croffle-node-package.*') ]] ||
		die "$name: output left behind"
}

good_node
good_tree
make_driver 'Cua AI' 0.78.0 'x86_64 arm64'
pin_driver "$work/driver.tar.gz"
cp -RP "$release" "$work/driver-good"

package_sh "$work/pkg/a.tar.gz" "$work/driver.tar.gz" >/dev/null
grep -Eqx 'build --release --locked -p croffle-node --target aarch64-apple-darwin --target-dir /.+' \
	"$mac/build-args" || die "package: unexpected cargo call: $(cat "$mac/build-args")"
grep -Fq -- '--locked -p croffle-node --target aarch64-apple-darwin -e normal,no-proc-macro ' "$mac/tree-args" ||
	die "package: licenses not collected for the built target: $(cat "$mac/tree-args")"
[[ $(cat "$mac/build-target") == 14.0 ]] || die 'package: not built for macOS 14.0'
[[ $(cat "$mac/build-dir") -ef $repo/node ]] || die 'package: cargo did not run in node/'
[[ ! -e $mac/curl-args ]] || die 'package: downloaded although an archive was given'
tar -tzf "$work/pkg/a.tar.gz" | LC_ALL=C sort >"$work/pkg-list"
diff - "$work/pkg-list" <<'EOF' || die 'package: unexpected entries'
croffle-node-0.0.0/
croffle-node-0.0.0/CuaDriver.app/
croffle-node-0.0.0/CuaDriver.app/Contents/
croffle-node-0.0.0/CuaDriver.app/Contents/Info.plist
croffle-node-0.0.0/CuaDriver.app/Contents/MacOS/
croffle-node-0.0.0/CuaDriver.app/Contents/MacOS/cua-cursor-theme
croffle-node-0.0.0/CuaDriver.app/Contents/MacOS/cua-driver
croffle-node-0.0.0/CuaDriver.app/Contents/Resources/
croffle-node-0.0.0/CuaDriver.app/Contents/Resources/AppIcon.icns
croffle-node-0.0.0/CuaDriver.app/Contents/_CodeSignature/
croffle-node-0.0.0/CuaDriver.app/Contents/_CodeSignature/CodeResources
croffle-node-0.0.0/LICENSE
croffle-node-0.0.0/croffle
croffle-node-0.0.0/licenses/
croffle-node-0.0.0/licenses/croffle-node-third-party.txt
croffle-node-0.0.0/licenses/cua-driver/
croffle-node-0.0.0/licenses/cua-driver/LICENSE
croffle-node-0.0.0/licenses/cua-driver/THIRD_PARTY_NOTICES.md
croffle-node-0.0.0/licenses/rust-standard-library.html
EOF
ok 'package: only the program, the app, and licenses; no source or installer'

mkdir "$work/elsewhere"
tar -xzf "$work/pkg/a.tar.gz" -C "$work/elsewhere"
px=$work/elsewhere/croffle-node-0.0.0
[[ $(cd "$px" && ./croffle --version) == 'croffle 0.0.0' ]] || die 'package: croffle does not run'
[[ $(ls -l "$px/croffle" | cut -c1-10) == -rwxr-xr-x ]] || die 'package: croffle is not 0755'
[[ $(ls -l "$px/CuaDriver.app/Contents/MacOS/cua-driver" | cut -c1-10) == -rwxr-xr-x ]] ||
	die 'package: cua-driver is not 0755'
diff -r "$work/driver-good/CuaDriver.app" "$px/CuaDriver.app" || die 'package: the app was modified'
"$mac/abs/codesign" --verify "$px/croffle" || die 'package: croffle is not signed'
ok 'package: unpacked elsewhere, the node runs and the app is unmodified and executable'

for notice in LICENSE THIRD_PARTY_NOTICES.md; do
	cmp -s "$work/driver-good/$notice" "$px/licenses/cua-driver/$notice" || die "package: Cua Driver $notice differs"
done
cmp -s "$repo/node/LICENSE" "$px/LICENSE" || die 'package: LICENSE differs'
cmp -s "$mac/sysroot/share/doc/rust/COPYRIGHT-library.html" "$px/licenses/rust-standard-library.html" ||
	die 'package: Rust notices differ'
third_party=$px/licenses/croffle-node-third-party.txt
for line in '==== dep-a 1.2.3 (MIT OR Apache-2.0)' 'dep-a MIT text' 'dep-a copyright' \
	'==== dep-b 0.1.0 (Apache-2.0)'; do
	[[ $(grep -Fcx -- "$line" "$third_party") == 1 ]] || die "package: third-party licenses: $line"
done
! grep -Fq 'not a license' "$third_party" || die 'package: a non-license file was included'
ok 'package: carries the licenses of the node, its crates, Rust, and Cua Driver'

package_sh "$work/pkg/fetched.tar.gz" >/dev/null
[[ $(tail -n 1 "$mac/curl-args") == "https://github.com/trycua/cua/releases/download/cua-driver-rs-v0.78.0/$driver.tar.gz" ]] ||
	die 'package: not the pinned release URL'
grep -Fqx '=https' "$mac/curl-args" || die 'package: download not restricted to HTTPS'
ok 'package: without a local archive the pinned HTTPS release is fetched'

good_node x86_64
FAKE_HOST=x86_64-apple-darwin package_sh "$work/pkg/intel.tar.gz" "$work/driver.tar.gz" >/dev/null
grep -Fq -- '--target x86_64-apple-darwin ' "$mac/build-args" || die 'package: Intel build target'
good_node
ok 'package: an Intel Rust toolchain gives an x86_64 package'

for sdk in 14.0 27.3; do
	rm -f "$mac/build-sdk"
	FAKE_SDK=$sdk SDKROOT=/stale/MacOSX.sdk package_sh "$work/pkg/sdk-$sdk.tar.gz" "$work/driver.tar.gz" >/dev/null
	[[ $(cat "$mac/build-sdk") == /fake/MacOSX.sdk ]] || die "package: not built with the checked macOS $sdk SDK"
	ok "package: the macOS $sdk SDK is accepted and replaces an inherited SDKROOT"
done
FAKE_SDK=error pkg_fails 'package: missing macOS SDK refused' 'xcrun could not find the macOS SDK' \
	"$work/driver.tar.gz"
grep -Fq 'xcrun: error: SDK "macosx" cannot be located' "$work/stderr" || die 'package: the xcrun error was hidden'
FAKE_SDK='' pkg_fails 'package: empty macOS SDK version refused' 'no usable macOS SDK version' \
	"$work/driver.tar.gz"
FAKE_SDK=13.3 pkg_fails 'package: macOS SDK before 14.0 refused' 'needs the macOS 14.0 SDK or later (found 13.3)' \
	"$work/driver.tar.gz"

# Homebrew's Rust 1.100.1 has only share/doc/rustc, and there a page without
# the third-party crates.
brew=$mac/homebrew
brew_notices=$brew/share/doc/rustc/COPYRIGHT-library.html
bundled=$repo/image/licenses
brew_fails() {
	rm -f "$mac/build-args" "$mac/curl-args"
	FAKE_SYSROOT=$brew pkg_fails "$1" "the Rust 1.100.1 toolchain in $brew has no complete COPYRIGHT-library.html"
	[[ ! -e $mac/build-args && ! -e $mac/curl-args ]] || die "$1: only after the download or the build"
}
# brew_uses <archive name> <notice file>
brew_uses() {
	FAKE_SYSROOT=$brew package_sh "$work/pkg/$1.tar.gz" "$work/driver.tar.gz" >/dev/null
	tar -xzOf "$work/pkg/$1.tar.gz" croffle-node-0.0.0/licenses/rust-standard-library.html | cmp -s - "$2" ||
		die "package: Rust notices are not $2"
}
brew_fails 'package: toolchain without Rust notices refused before the build'
rust_notices >"$brew_notices"
brew_fails 'package: Homebrew Rust notices without third-party crates refused'
grep -Fq 'https://static.rust-lang.org/dist/rustc-1.100.1-aarch64-apple-darwin.tar.xz' "$work/stderr" ||
	die 'package: the error does not name the official archive of this Rust release'
mkdir "$bundled"
rust_notices hashbrown libc rustc-demangle other >"$bundled/rust-1.100.0-COPYRIGHT-library.html"
brew_fails 'package: bundled notices of another Rust release refused'
rust_notices hashbrown >"$bundled/rust-1.100.1-COPYRIGHT-library.html"
brew_fails 'package: incomplete bundled Rust notices refused'
rust_notices hashbrown libc rustc-demangle bundled >"$bundled/rust-1.100.1-COPYRIGHT-library.html"
brew_uses brew-bundled "$bundled/rust-1.100.1-COPYRIGHT-library.html"
ok 'package: bundled notices of the same release replace incomplete Homebrew ones'
rust_notices hashbrown libc rustc-demangle homebrew >"$brew_notices"
brew_uses brew-own "$brew_notices"
ok 'package: complete Rust notices in share/doc/rustc are used'

a_hash=$(sha256_of "$work/pkg/a.tar.gz")
expect_fail 'package: existing output refused' 'already exists' \
	package_sh "$work/pkg/a.tar.gz" "$work/driver.tar.gz"
[[ $(sha256_of "$work/pkg/a.tar.gz") == "$a_hash" ]] || die 'package: existing output changed'
expect_fail 'package: missing output directory refused' 'does not exist' \
	package_sh "$work/pkg/none/x.tar.gz" "$work/driver.tar.gz"
pkg_fails 'package: missing archive refused' 'not a regular file' "$work/none.tar.gz"
FAKE_OS=Linux pkg_fails 'package: other systems refused' 'build it on a Mac' "$work/driver.tar.gz"
FAKE_HOST=x86_64-unknown-linux-gnu pkg_fails 'package: other Rust hosts refused' 'not for a Mac' \
	"$work/driver.tar.gz"

node_fails() {
	pkg_fails "$@" "$work/driver.tar.gz"
	good_node
}
make_node x86_64 14.0 EXECUTE /usr/lib/libSystem.B.dylib
node_fails 'package: node for another CPU refused' "built for 'x86_64', not arm64"
make_node arm64 15.0 EXECUTE /usr/lib/libSystem.B.dylib
node_fails 'package: node for a newer macOS refused' "built for macOS '15.0', not 14.0"
make_node arm64 14.0 DYLIB /usr/lib/libSystem.B.dylib
node_fails 'package: node that is not a program refused' 'not a Mach-O executable'
make_node arm64 14.0 EXECUTE /usr/lib/libSystem.B.dylib @rpath/libswift_Concurrency.dylib
node_fails 'package: node needing a developer library refused' 'needs @rpath/libswift_Concurrency.dylib'

printf 'dep-c v0.1.0|MIT\n' >>"$mac/tree"
pkg_fails 'package: crate without its license refused' 'dep-c 0.1.0 (MIT) has no license file' "$work/driver.tar.gz"
good_tree

printf 'not the release\n' >"$work/other.tar.gz"
pkg_fails 'package: archive not matching the pin refused' 'does not match the pinned SHA-256' "$work/other.tar.gz"
driver_fails() {
	pin_driver "$work/driver-bad.tar.gz"
	pkg_fails "$@" "$work/driver-bad.tar.gz"
}
make_driver 'Someone else' 0.78.0 'x86_64 arm64'
driver_fails 'package: app from another signer refused' 'is not signed by Cua AI'
make_driver 'Cua AI' 0.78.0 'x86_64 arm64'
printf 'patched\n' >>"$release/CuaDriver.app/Contents/MacOS/cua-driver"
driver_fails 'package: modified app refused' 'was modified after signing'
make_driver 'Cua AI' 0.77.0 'x86_64 arm64'
driver_fails 'package: app of another version refused' 'is version 0.77.0, not 0.78.0'
make_driver 'Cua AI' 0.78.0 x86_64
driver_fails 'package: app without this CPU refused' 'does not run on arm64'
make_driver 'Cua AI' 0.78.0 'x86_64 arm64'
rm "$release/THIRD_PARTY_NOTICES.md"
driver_fails 'package: release without notices refused' 'has unexpected contents'
make_driver 'Cua AI' 0.78.0 'x86_64 arm64'
ln -s cua-driver "$release/CuaDriver.app/Contents/MacOS/link"
driver_fails 'package: symlink in the release refused' 'has unexpected contents'
[[ ! -e $mac/driver-ran ]] || die 'package: Cua Driver was started'
ok 'package: Cua Driver was never started'

for tool in docker curl wget xorriso; do
	[[ ! -e $work/called-$tool ]] || die "$tool was called"
done
ok 'no docker, curl, wget, or xorriso call was made'

bash "$image/tests/package-node-update.sh"
ok 'standalone update package: isolated fake-toolchain checks'

printf '%d image tests passed\n' "$passed"
