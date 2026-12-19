#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Offline, deterministic tests for the node installer (image/install.sh), the
# VM seed builder (image/build.sh seed, iso, and the pin checks of
# artifacts), and the first-boot bundle verification
# (image/vm/firstboot.sh verify). Uses fake artifacts in a private temporary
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
	printf 'fake croffle-node %s\n' "$2" >>"$1"
}

install_sh() {
	"$posix_sh" "$image/install.sh" "$@"
}

# ---------------------------------------------------------------- installer
bin=$work/bin
target=$bin/croffle-node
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
[[ -z $(find "$bin" -name '.croffle-node.*') ]] || die 'install: staged file left behind'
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
	install_sh --source http://engine.example.com/croffle-node --sha256 "$hash_a" --bin-dir "$bin"
expect_fail 'install: file URL refused' 'only https:// URLs or local files' \
	install_sh --source "file://$work/node-a" --sha256 "$hash_a" --bin-dir "$bin"
expect_fail 'install: URL credentials refused' 'credentials' \
	install_sh --source https://user:secret@engine.example.com/croffle-node --sha256 "$hash_a" --bin-dir "$bin"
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
ln -s "$work/node-a" "$work/linkbin/croffle-node"
expect_fail 'install: symlinked target refused' 'symbolic link' \
	install_sh --source "$work/node-a" --sha256 "$hash_a" --bin-dir "$work/linkbin"
expect_fail 'install: unknown argument refused' 'unknown argument' \
	install_sh --source "$work/node-a" --sha256 "$hash_a" --bin-dir "$bin" --pair

# ------------------------------------------------------------- seed builder
make_artifacts() {
	local dir=$1
	mkdir -p "$dir/images" "$dir/deploy/caddy" "$dir/deploy/postgres/initdb" "$dir/LICENSES" "$dir/source"
	fake_binary "$dir/croffle-node" bundle
	for name in engine postgres caddy; do
		printf 'fake %s image archive\n' "$name" >"$dir/images/$name.tar"
	done
	printf 'name: croffle\n' >"$dir/deploy/compose.yaml"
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
ln -s ../croffle-node "$work/a-link/images/link.tar"
seed_fails 'seed: symlink in artifacts refused' 'symbolic link' "$work/a-link"
make_artifacts "$work/a-missing"
rm "$work/a-missing/VERSION"
seed_fails 'seed: missing required file refused' 'required file missing: VERSION' "$work/a-missing"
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
ln -s croffle-node "$work/b/images/link.tar"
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
printf 'tampered' >>"$work/b/croffle-node"
mkdir "$work/seed3"
cp -RP "$work/b" "$work/seed3/croffle"
cp "$work/seed1/user-data" "$work/seed1/meta-data" "$work/seed3/"
expect_fail 'iso: tampered seed refused before packing' 'SHA-256 mismatch: croffle-node' \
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

for tool in docker curl wget xorriso; do
	[[ ! -e $work/called-$tool ]] || die "$tool was called"
done
ok 'no docker, curl, wget, or xorriso call was made'

printf '%d image tests passed\n' "$passed"
