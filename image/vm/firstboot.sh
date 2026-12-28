#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
#
# croffle VM first boot. image/build.sh embeds this script into the cloud-init
# user-data together with the SHA-256 of the seed's SHA256SUMS manifest.
#
#   firstboot.sh verify <bundle-dir> <manifest-sha256>
#     Checks a bundle without changing anything: the manifest hash, a
#     canonical manifest (sorted, unique, safe relative paths, allowed names
#     only), the exact set of files (no unlisted, missing, symlinked, or
#     special files), and the SHA-256 of every file.
#
#   firstboot.sh install <manifest-sha256>
#     Root only, run once by cloud-init. Copies the bundle from the NoCloud
#     seed volume (label CIDATA or cidata) into a private directory, verifies
#     the copy, then installs:
#       - /usr/local/bin/croffle and the unprivileged user croffle-node
#         (not paired, not started, no service);
#       - /usr/local/sbin/croffle-node-session, which runs croffle as that
#         user with a fixed environment, for the operator;
#       - the Compose bundle in /opt/croffle, a fresh /etc/croffle/engine.env
#         (0600, random secrets generated on this VM, engine on loopback),
#         the loaded engine, PostgreSQL and Caddy images, and
#         /usr/local/sbin/croffle-compose; then starts the engine stack.
#     Never pairs, approves, or starts the node.
set -eu
umask 077

readonly installed_marker=/var/lib/croffle/installed
readonly node_home=/var/lib/croffle-node
readonly image_archives='images/engine.tar images/postgres.tar images/caddy.tar'

scratch=""
cleanup() {
	if [ -n "$scratch" ]; then
		rm -rf "$scratch"
	fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

fail() {
	printf 'croffle-firstboot: %s\n' "$*" >&2
	exit 1
}

sha256_of() {
	if command -v sha256sum >/dev/null 2>&1; then
		sha256sum "$1" | cut -d ' ' -f 1
	elif command -v shasum >/dev/null 2>&1; then
		shasum -a 256 "$1" | cut -d ' ' -f 1
	else
		openssl dgst -sha256 -r "$1" | cut -d ' ' -f 1
	fi
}

is_sha256() {
	case $1 in
	*[!0-9a-f]*) return 1 ;;
	esac
	[ "${#1}" -eq 64 ]
}

# Allowed bundle entries; anything else in the manifest is rejected.
allowed_path() {
	case $1 in
	'' | /* | */ | *//* | .* | */.* | -* | */-*) return 1 ;;
	*[!A-Za-z0-9._/-]*) return 1 ;;
	croffle | SOURCE | VERSION) return 0 ;;
	images/*)
		case " $image_archives " in
		*" $1 "*) return 0 ;;
		esac
		;;
	LICENSES/*/* | source/*/*) return 1 ;;
	LICENSES/*.txt | source/*.tar.gz | deploy/*) return 0 ;;
	esac
	return 1
}

verify() {
	dir=$1
	expected=$2
	is_sha256 "$expected" || fail 'the manifest hash must be 64 lowercase hexadecimal digits'
	[ -d "$dir" ] && [ ! -L "$dir" ] || fail 'the bundle is not a directory'
	manifest=$dir/SHA256SUMS
	[ -f "$manifest" ] && [ ! -L "$manifest" ] || fail 'SHA256SUMS is missing'
	[ "$(sha256_of "$manifest")" = "$expected" ] || fail 'SHA256SUMS does not match the pinned hash'

	if [ -n "$(find "$dir" -type l -print)" ]; then
		fail 'the bundle contains a symbolic link'
	fi
	if [ -n "$(find "$dir" ! -type f ! -type d -print)" ]; then
		fail 'the bundle contains a special file'
	fi

	scratch=$(mktemp -d)
	listed=$scratch/listed
	present=$scratch/present
	: >"$listed"
	while IFS= read -r line; do
		hash=${line%%' '*}
		rest=${line#"$hash"}
		case $rest in
		'  '*) path=${rest#'  '} ;;
		*) fail 'SHA256SUMS has a malformed line' ;;
		esac
		is_sha256 "$hash" || fail 'SHA256SUMS has a malformed hash'
		allowed_path "$path" || fail 'SHA256SUMS lists a path that is not allowed'
		[ -f "$dir/$path" ] || fail "missing file: $path"
		[ "$(sha256_of "$dir/$path")" = "$hash" ] || fail "SHA-256 mismatch: $path"
		printf '%s\n' "$path" >>"$listed"
	done <"$manifest"

	LC_ALL=C sort -u "$listed" | cmp -s - "$listed" || fail 'SHA256SUMS is not sorted and unique'
	(cd "$dir" && find . -type f ! -path ./SHA256SUMS -print) | sed 's|^\./||' | LC_ALL=C sort >"$present"
	cmp -s "$listed" "$present" || fail 'the bundle has files that SHA256SUMS does not list'

	for required in croffle SOURCE VERSION deploy/compose.yaml deploy/compose.cli.yaml \
		$image_archives \
		LICENSES/AGPL-3.0-or-later.txt LICENSES/Apache-2.0.txt; do
		grep -Fqx "$required" "$listed" || fail "required file missing: $required"
	done
	grep -q '^source/croffle-.*\.tar\.gz$' "$listed" || fail 'the corresponding source archive is missing'
}

find_seed() {
	for label in CIDATA cidata; do
		if [ -b "/dev/disk/by-label/$label" ]; then
			printf '%s\n' "/dev/disk/by-label/$label"
			return 0
		fi
	done
	fail 'no NoCloud seed volume (label CIDATA or cidata) found'
}

random_hex() {
	od -An -tx1 -N32 /dev/urandom | tr -d ' \n'
}

write_engine_env() {
	env_file=/etc/croffle/engine.env
	[ -e "$env_file" ] && return 0
	tmp=$(mktemp /etc/croffle/.engine.env.XXXXXX)
	cat >"$tmp" <<EOF
# Generated on this VM at first boot; never copy it off the machine.
# Format and meaning: see .env.example in the croffle repository.
POSTGRES_PASSWORD=$(random_hex)
CROFFLE_DB_PASSWORD=$(random_hex)
CROFFLE_PROXY_KEY=$(random_hex)
# Loopback only. Reach it through an SSH tunnel, or set the address of a
# trusted internal interface and run: croffle-compose up -d
CROFFLE_BIND_ADDR=127.0.0.1
CROFFLE_ALLOW_PUBLIC=0
# Keep this VM offline at Compose startup. The image includes no vendor
# CLIs, so AI sign-in, AI replies and managed vault CLIs are unavailable.
CROFFLE_AI=
INSTALL_CODEX_CLI=0
INSTALL_CLAUDE_CLI=0
INSTALL_OP_CLI=0
INSTALL_DCLI_CLI=0
INSTALL_BWS_CLI=0
INSTALL_BW_CLI=0
EOF
	chmod 0600 "$tmp"
	mv -f "$tmp" "$env_file"
}

install_node() {
	bundle=$1
	install -o root -g root -m 0755 "$bundle/croffle" /usr/local/bin/croffle
	if ! id -u croffle-node >/dev/null 2>&1; then
		useradd --system --user-group --home-dir "$node_home" --no-create-home \
			--shell /usr/sbin/nologin croffle-node
	fi
	# Keep the node user's home and its protected pairing state private.
	for dir in "$node_home" "$node_home/state"; do
		install -d -o croffle-node -g croffle-node -m 0700 "$dir"
	done
	cat >/usr/local/sbin/croffle-node-session <<EOF
#!/bin/sh
# Runs croffle as the unprivileged croffle-node user with a fixed, minimal
# environment. The operator starts it explicitly:
#   croffle-node-session pair   (paste the pairing link on stdin)
#   croffle-node-session run    (foreground; Ctrl-C stops it)
# CROFFLE_NODE_STATE is set, so pair installs no background service.
# Scopes offered: shell and files. Screen is not set up in this image.
set -eu
[ "\$(id -u)" -eq 0 ] || { printf 'croffle-node-session: run with sudo\n' >&2; exit 1; }
exec runuser -u croffle-node -- env -i \\
	PATH=/usr/local/bin:/usr/bin:/bin \\
	LANG=C.UTF-8 \\
	HOME=$node_home \\
	CROFFLE_NODE_STATE=$node_home/state/node.state \\
	CROFFLE_NODE_SCOPES=shell,files \\
	/usr/local/bin/croffle "\$@"
EOF
	chmod 0755 /usr/local/sbin/croffle-node-session
}

install_engine() {
	bundle=$1
	install -d -o root -g root -m 0755 /opt/croffle /opt/croffle/deploy /opt/croffle/source /opt/croffle/LICENSES
	install -d -o root -g root -m 0700 /etc/croffle
	(cd "$bundle" && find deploy source LICENSES -type f -print) | while IFS= read -r file; do
		mode=0644
		case $file in
		deploy/postgres/initdb/*.sh) mode=0755 ;;
		esac
		install -D -o root -g root -m "$mode" "$bundle/$file" "/opt/croffle/$file"
	done
	install -o root -g root -m 0644 "$bundle/SOURCE" "$bundle/VERSION" /opt/croffle/
	write_engine_env

	systemctl enable --now docker.service
	if docker compose version >/dev/null 2>&1; then
		compose='docker compose'
	elif command -v docker-compose >/dev/null 2>&1; then
		compose=docker-compose
	else
		fail 'Docker Compose is not installed'
	fi
	for archive in $image_archives; do
		docker load --quiet --input "$bundle/$archive" >/dev/null
	done
	cat >/usr/local/sbin/croffle-compose <<EOF
#!/bin/sh
# Docker Compose for the croffle engine stack on this VM, for example:
#   sudo croffle-compose ps
#   sudo croffle-compose exec engine croffle-engine pair node http://localhost:8080
exec $compose --env-file /etc/croffle/engine.env -f /opt/croffle/deploy/compose.yaml "\$@"
EOF
	chmod 0755 /usr/local/sbin/croffle-compose
	# Shell variables override --env-file. Use only the verified images and
	# the VM's download policy at first boot.
	unset CROFFLE_ENGINE_IMAGE INSTALL_CODEX_CLI INSTALL_CLAUDE_CLI
	unset INSTALL_OP_CLI INSTALL_DCLI_CLI INSTALL_BWS_CLI INSTALL_BW_CLI
	/usr/local/sbin/croffle-compose up --detach --no-build --pull never
}

install_all() {
	expected=$1
	is_sha256 "$expected" || fail 'the manifest hash must be 64 lowercase hexadecimal digits'
	[ "$(id -u)" -eq 0 ] || fail 'install must run as root'
	if [ -e "$installed_marker" ]; then
		printf 'croffle-firstboot: already installed\n'
		return 0
	fi
	device=$(find_seed)
	install -d -o root -g root -m 0700 /var/lib/croffle
	stage=/var/lib/croffle/stage
	rm -rf "$stage"
	install -d -o root -g root -m 0700 "$stage" "$stage/mnt"
	mount -o ro,nosuid,nodev,noexec "$device" "$stage/mnt"
	[ -d "$stage/mnt/croffle" ] && [ ! -L "$stage/mnt/croffle" ] || {
		umount "$stage/mnt"
		fail 'the seed volume has no croffle bundle'
	}
	# Copy first, then verify the copy, so the checked bytes are the used ones.
	copied=0
	cp -RP "$stage/mnt/croffle" "$stage/bundle" && copied=1
	umount "$stage/mnt"
	[ "$copied" -eq 1 ] || fail 'could not copy the bundle from the seed volume'
	verify "$stage/bundle" "$expected"

	install_node "$stage/bundle"
	install_engine "$stage/bundle"
	# The images are loaded; keep only what /opt/croffle holds.
	rm -rf "$stage"
	: >"$installed_marker"
	cat <<'EOF'
croffle-firstboot: done. The engine listens on 127.0.0.1:8080 inside the VM.
The node is installed but not paired and not running. As the operator:
  sudo croffle-compose exec engine croffle-engine pair node http://localhost:8080
  sudo croffle-node-session pair     # paste the link on stdin
  approve the node and its scopes in the app (or croffle-engine grant)
  sudo croffle-node-session run      # foreground
EOF
}

case ${1:-} in
verify)
	[ "$#" -eq 3 ] || fail 'usage: firstboot.sh verify <bundle-dir> <manifest-sha256>'
	verify "$2" "$3"
	printf 'croffle-firstboot: bundle verified\n'
	;;
install)
	[ "$#" -eq 2 ] || fail 'usage: firstboot.sh install <manifest-sha256>'
	install_all "$2"
	;;
*)
	fail 'usage: firstboot.sh verify <bundle-dir> <manifest-sha256> | install <manifest-sha256>'
	;;
esac
