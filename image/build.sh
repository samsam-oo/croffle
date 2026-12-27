#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Builds the croffle VM image (OLLO Linux VM image definition): a NoCloud
# cloud-init seed for a Debian 13 (trixie) cloud image with the engine
# (Docker Compose) and the node preinstalled. Nothing is published or
# deployed; every step writes only to the given output path.
#
#   image/build.sh artifacts --pins <file> --out <dir> [--platform linux/amd64|linux/arm64]
#     Needs Docker with BuildKit and network access for base images and
#     crates; run it on your own build machine. Requires a clean git tree and
#     builds from an export of HEAD, so the bundled corresponding source is
#     exactly what the binaries were built from:
#       - croffle via image/vm/node.Dockerfile;
#       - croffle-engine:local and croffle-ai-clis:local via
#         deploy/engine.Dockerfile (neither contains vendor AI CLIs);
#       - every third-party image in deploy/compose.yaml, pulled by the
#         digest pinned in <file> (one `<image>:<tag>@sha256:<digest>` per
#         line, `#` comments allowed, one per third-party image). Get a
#         digest you have reviewed with, for example:
#           docker pull postgres:18-alpine
#           docker image inspect --format '{{index .RepoDigests 0}}' postgres:18-alpine
#
#   image/build.sh seed --artifacts <dir> --out <dir> --ssh-key <file.pub>
#     Offline and deterministic. Copies the artifacts into <out>/croffle,
#     writes SHA256SUMS, verifies the bundle with image/vm/firstboot.sh, and
#     renders <out>/user-data (pinning the SHA256SUMS hash, the first-boot
#     script, and your SSH public key for the image's default user) and
#     <out>/meta-data.
#
#   image/build.sh iso --seed <dir> --out <file.iso>
#     Verifies the seed again and packs it as a NoCloud volume labelled
#     CIDATA with xorriso. Attach it to a VM booted from a Debian 13 cloud
#     image you downloaded and verified against Debian's signed checksums.
set -euo pipefail
umask 022

here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$here/.." && pwd)
readonly here repo_root

tmp=""
partial=""
cleanup() {
	local status=$?
	if [[ -n $partial ]]; then
		rm -rf -- "$partial"
	fi
	if [[ -n $tmp ]]; then
		rm -rf -- "$tmp"
	fi
	exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

fail() {
	printf 'build: %s\n' "$*" >&2
	exit 1
}

usage() {
	cat >&2 <<'EOF'
usage: image/build.sh artifacts --pins <file> --out <dir> [--platform linux/amd64|linux/arm64]
       image/build.sh seed --artifacts <dir> --out <dir> --ssh-key <file.pub>
       image/build.sh iso --seed <dir> --out <file.iso>
EOF
	exit 64
}

sha256_of() {
	if command -v sha256sum >/dev/null 2>&1; then
		sha256sum "$1" | cut -d ' ' -f 1
	else
		shasum -a 256 "$1" | cut -d ' ' -f 1
	fi
}

require_fresh() {
	[[ ! -e $1 && ! -L $1 ]] || fail "$1 already exists; choose a new output path"
}

# Only third-party images need pins. The VM always uses the two local builds,
# not image overrides from the build machine.
compose_images() {
	sed -n 's/^[[:space:]]*image:[[:space:]]*\([^[:space:]#]*\).*$/\1/p' "$repo_root/deploy/compose.yaml" |
		grep -Fvx -e '${CROFFLE_ENGINE_IMAGE:-croffle-engine:local}' \
			-e '${CROFFLE_AI_CLIS_IMAGE:-croffle-ai-clis:local}' | LC_ALL=C sort -u
}

# Prints the validated pins, one `<ref>@sha256:<hex>` per line.
read_pins() {
	local file=$1 line ref refs pinned="" out=""
	[[ -f $file ]] || fail 'the pins file does not exist'
	refs=$(compose_images)
	[[ -n $refs ]] || fail 'deploy/compose.yaml names no third-party images'
	while IFS= read -r line || [[ -n $line ]]; do
		[[ -z $line || $line == '#'* ]] && continue
		[[ $line =~ ^([a-z0-9][a-z0-9./_-]*:[A-Za-z0-9._-]+)@sha256:[0-9a-f]{64}$ ]] ||
			fail 'malformed pin; expected <image>:<tag>@sha256:<64 hex digits>'
		ref=${BASH_REMATCH[1]}
		grep -Fqx -- "$ref" <<<"$refs" || fail "pin for an image deploy/compose.yaml does not use: $ref"
		if grep -Fqx -- "$ref" <<<"$pinned"; then
			fail "duplicate pin: $ref"
		fi
		pinned+="$ref"$'\n'
		out+="$line"$'\n'
	done <"$file"
	while IFS= read -r ref; do
		grep -Fqx -- "$ref" <<<"$pinned" || fail "missing pin for $ref"
	done <<<"$refs"
	printf '%s' "$out"
}

archive_name() {
	local name=${1%%:*}
	printf '%s\n' "${name##*/}"
}

cmd_artifacts() {
	local pins_file="" out="" platform="" pins commit ctx pin ref name digest_ref
	while (($# > 0)); do
		case $1 in
		--pins | --out | --platform)
			(($# >= 2)) || usage
			case $1 in
			--pins) pins_file=$2 ;;
			--out) out=$2 ;;
			--platform) platform=$2 ;;
			esac
			shift 2
			;;
		*) usage ;;
		esac
	done
	[[ -n $pins_file && -n $out ]] || usage
	case ${platform:=linux/amd64} in
	linux/amd64 | linux/arm64) ;;
	*) fail '--platform must be linux/amd64 or linux/arm64' ;;
	esac
	require_fresh "$out"
	pins=$(read_pins "$pins_file")
	while IFS= read -r pin; do
		case $(archive_name "${pin%@*}") in
		engine | ai-clis) fail 'a third-party image may not overwrite a local image archive' ;;
		esac
	done <<<"$pins"

	[[ -z $(git -C "$repo_root" status --porcelain --untracked-files=normal) ]] ||
		fail 'the git tree is not clean; commit first so the bundled source matches the binaries'
	commit=$(git -C "$repo_root" rev-parse --verify 'HEAD^{commit}')
	command -v docker >/dev/null 2>&1 || fail 'docker is required'

	tmp=$(mktemp -d)
	partial=$out
	mkdir -p -- "$out/images" "$out/source" "$out/deploy" "$out/LICENSES"
	git -C "$repo_root" archive --format=tar --prefix="croffle-$commit/" "$commit" >"$tmp/source.tar"
	gzip -n -9 <"$tmp/source.tar" >"$out/source/croffle-$commit.tar.gz"
	mkdir "$tmp/ctx"
	tar -xf "$tmp/source.tar" -C "$tmp/ctx"
	ctx=$tmp/ctx/croffle-$commit

	# Export only this build, not other variants stored under a local tag.
	docker build --platform "$platform" -f "$ctx/deploy/engine.Dockerfile" \
		-t croffle-engine:local --output "type=docker,dest=$out/images/engine.tar" "$ctx"
	docker build --platform "$platform" -f "$ctx/deploy/engine.Dockerfile" \
		--target ai-clis -t croffle-ai-clis:local --output "type=docker,dest=$out/images/ai-clis.tar" "$ctx"
	docker build --platform "$platform" -f "$ctx/image/vm/node.Dockerfile" \
		--output "type=local,dest=$tmp/node" "$ctx"
	install -m 0755 "$tmp/node/croffle" "$out/croffle"

	while IFS= read -r pin; do
		ref=${pin%@*}
		digest_ref=${ref%:*}@${pin#*@}
		name=$(archive_name "$ref")
		docker pull --platform "$platform" "$digest_ref"
		docker tag "$digest_ref" "$ref"
		docker image save --output "$out/images/$name.tar" "$ref"
	done <<<"$pins"

	cp "$ctx"/deploy/*.yaml "$out/deploy/"
	cp -R "$ctx/deploy/caddy" "$ctx/deploy/postgres" "$out/deploy/"
	cp "$ctx/LICENSE" "$out/LICENSES/AGPL-3.0-or-later.txt"
	cp "$ctx/image/LICENSE" "$out/LICENSES/Apache-2.0.txt"
	{
		printf 'commit %s\n' "$commit"
		printf 'platform %s\n' "$platform"
		while IFS= read -r pin; do
			printf 'image %s\n' "$pin"
		done <<<"$pins"
	} >"$out/VERSION"
	cat >"$out/SOURCE" <<EOF
croffle bundle built from git commit $commit.

The engine and web app in images/engine.tar and the installer scripts in
images/ai-clis.tar are licensed under AGPL-3.0-or-later
(LICENSES/AGPL-3.0-or-later.txt). Neither image includes Codex or Claude Code.
The standalone croffle CLI, the engine's channel helper and the VM definition
are licensed under Apache-2.0 (LICENSES/Apache-2.0.txt). Their corresponding
source and that of the engine, web app and installer are in
source/croffle-$commit.tar.gz, kept on the VM in /opt/croffle/source.

Base images, system packages and other third-party software retain their
own licenses. VERSION lists the reviewed digests used to pull PostgreSQL
and Caddy. Third-party source is available from the upstream projects.
EOF
	partial=""
	printf 'Artifacts for commit %s written to %s\n' "$commit" "$out"
}

valid_ssh_key() {
	[[ $1 =~ ^(ssh-ed25519|ssh-rsa|ecdsa-sha2-nistp256|ecdsa-sha2-nistp384|ecdsa-sha2-nistp521|sk-ssh-ed25519@openssh\.com|sk-ecdsa-sha2-nistp256@openssh\.com)\ [A-Za-z0-9+/]+={0,3}(\ [A-Za-z0-9@._-]{1,64})?$ ]]
}

cmd_seed() {
	local artifacts="" out="" key_file="" key hash b64 path
	while (($# > 0)); do
		case $1 in
		--artifacts | --out | --ssh-key)
			(($# >= 2)) || usage
			case $1 in
			--artifacts) artifacts=$2 ;;
			--out) out=$2 ;;
			--ssh-key) key_file=$2 ;;
			esac
			shift 2
			;;
		*) usage ;;
		esac
	done
	[[ -n $artifacts && -n $out && -n $key_file ]] || usage
	[[ -f $key_file ]] || fail 'the SSH public key file does not exist'
	(($(wc -l <"$key_file") <= 1)) || fail 'the SSH public key file must hold exactly one key'
	key=$(<"$key_file")
	valid_ssh_key "$key" || fail 'not an OpenSSH public key line (type, base64, optional simple comment)'
	[[ -d $artifacts && ! -L $artifacts ]] || fail 'the artifacts directory does not exist'
	[[ -z $(find "$artifacts" -type l -print) ]] || fail 'the artifacts contain a symbolic link'
	[[ -z $(find "$artifacts" ! -type f ! -type d -print) ]] || fail 'the artifacts contain a special file'
	[[ ! -e $artifacts/SHA256SUMS ]] || fail 'the artifacts already contain SHA256SUMS'
	require_fresh "$out"

	partial=$out
	mkdir -p -- "$out/croffle"
	cp -RP "$artifacts/." "$out/croffle/"
	chmod -R u=rwX,go=rX "$out"
	(
		cd "$out/croffle"
		find . -type f -print | sed 's|^\./||' | LC_ALL=C sort | while IFS= read -r path; do
			printf '%s  %s\n' "$(sha256_of "$path")" "$path"
		done
	) >"$out/SHA256SUMS.new"
	mv "$out/SHA256SUMS.new" "$out/croffle/SHA256SUMS"
	hash=$(sha256_of "$out/croffle/SHA256SUMS")
	sh "$here/vm/firstboot.sh" verify "$out/croffle" "$hash" >/dev/null

	b64=$(base64 <"$here/vm/firstboot.sh" | tr -d '\n')
	sed -e "s|@MANIFEST_SHA256@|$hash|" -e "s|@FIRSTBOOT_B64@|$b64|" \
		-e "s|@SSH_PUBLIC_KEY@|$key|" "$here/vm/user-data.in" >"$out/user-data"
	if grep -q '@[A-Z0-9_]*@' "$out/user-data"; then
		fail 'user-data still has a placeholder'
	fi
	printf 'instance-id: croffle-%s\nlocal-hostname: croffle\n' "${hash:0:16}" >"$out/meta-data"
	partial=""
	printf 'Seed written to %s (SHA256SUMS %s)\n' "$out" "$hash"
}

cmd_iso() {
	local seed="" out="" hash
	while (($# > 0)); do
		case $1 in
		--seed | --out)
			(($# >= 2)) || usage
			case $1 in
			--seed) seed=$2 ;;
			--out) out=$2 ;;
			esac
			shift 2
			;;
		*) usage ;;
		esac
	done
	[[ -n $seed && -n $out ]] || usage
	[[ -f $seed/user-data && -f $seed/meta-data ]] || fail 'not a seed directory'
	require_fresh "$out"
	hash=$(sed -n 's/.*croffle-firstboot, install, "\([0-9a-f]\{64\}\)".*/\1/p' "$seed/user-data")
	[[ -n $hash ]] || fail 'user-data does not pin a manifest hash'
	sh "$here/vm/firstboot.sh" verify "$seed/croffle" "$hash" >/dev/null
	command -v xorriso >/dev/null 2>&1 || fail 'xorriso is required'
	partial=$out
	xorriso -as mkisofs -volid CIDATA -joliet -rational-rock -o "$out" "$seed"
	partial=""
	printf 'NoCloud seed volume written to %s\n' "$out"
}

case ${1:-} in
artifacts) shift && cmd_artifacts "$@" ;;
seed) shift && cmd_seed "$@" ;;
iso) shift && cmd_iso "$@" ;;
*) usage ;;
esac
