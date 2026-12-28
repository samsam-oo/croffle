#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
#
# Installs one croffle binary on a self-hosted Linux or macOS machine.
#
#   sh install.sh --source <file-or-https-url> --sha256 <64-hex-digits> [--bin-dir <dir>]
#
# The SHA-256 is mandatory and must come from a source you trust (for example
# `sha256sum` or `shasum -a 256` run on a binary you built yourself). Nothing is
# installed unless the bytes match it. There is no default download location:
# croffle publishes no releases, so --source is mandatory too.
#
# What it does: copies or downloads the file into a private temporary
# directory, checks its size, SHA-256, and executable format (ELF on Linux,
# Mach-O on macOS), then atomically renames it to <bin-dir>/croffle with
# mode 0755. Default <bin-dir>: $HOME/.local/bin, or /usr/local/bin for root.
#
# What it never does: pair, start the node, install a service or autostart
# entry, edit shell profiles or PATH, or follow plain-http, file, or
# credential-bearing URLs. Pairing is a separate, explicit step for the
# operator: `croffle pair` also installs and starts a background service for
# that user; with `croffle pair --no-daemon` it only runs when you start it
# (`croffle run`).
#
# The hash protects the binary, not this script. Read this script before
# running it; piping a download straight into `sh` runs whatever the server
# sent.
set -eu
umask 077

readonly max_bytes=268435456 # 256 MiB

fail() {
	printf 'install: %s\n' "$*" >&2
	exit 1
}

usage() {
	printf 'usage: sh install.sh --source <file|https-url> --sha256 <hex> [--bin-dir <dir>]\n' >&2
	exit 64
}

sha256_of() {
	if command -v sha256sum >/dev/null 2>&1; then
		sha256sum "$1" | cut -d ' ' -f 1
	elif command -v shasum >/dev/null 2>&1; then
		shasum -a 256 "$1" | cut -d ' ' -f 1
	elif command -v openssl >/dev/null 2>&1; then
		openssl dgst -sha256 -r "$1" | cut -d ' ' -f 1
	else
		fail 'no SHA-256 tool found (need sha256sum, shasum, or openssl)'
	fi
}

source_arg=""
sha_arg=""
bin_dir=""
while [ "$#" -gt 0 ]; do
	case $1 in
	--source | --sha256 | --bin-dir)
		[ "$#" -ge 2 ] || usage
		case $1 in
		--source) source_arg=$2 ;;
		--sha256) sha_arg=$2 ;;
		--bin-dir) bin_dir=$2 ;;
		esac
		shift 2
		;;
	-h | --help)
		usage
		;;
	*)
		printf 'install: unknown argument\n' >&2
		usage
		;;
	esac
done

[ -n "$sha_arg" ] || fail '--sha256 is required: get the expected hash from a source you trust'
[ -n "$source_arg" ] || fail '--source is required: there is no default download location'

expected=$(printf '%s' "$sha_arg" | tr 'ABCDEF' 'abcdef')
case $expected in
*[!0-9a-f]*) fail '--sha256 must be 64 hexadecimal digits' ;;
esac
[ "${#expected}" -eq 64 ] || fail '--sha256 must be 64 hexadecimal digits'

case $(uname -s) in
Linux) platform=linux ;;
Darwin) platform=macos ;;
*) fail 'unsupported operating system (Linux and macOS only)' ;;
esac

if [ -z "$bin_dir" ]; then
	if [ "$(id -u)" -eq 0 ]; then
		bin_dir=/usr/local/bin
	else
		[ -n "${HOME:-}" ] || fail 'HOME is not set; pass --bin-dir'
		bin_dir=$HOME/.local/bin
	fi
fi
target=$bin_dir/croffle
if [ -L "$target" ]; then
	fail "refusing to replace the symbolic link $target"
fi
if [ -e "$target" ] && [ ! -f "$target" ]; then
	fail "$target exists and is not a regular file"
fi

work=$(mktemp -d "${TMPDIR:-/tmp}/croffle-install.XXXXXX")
staged=""
cleanup() {
	if [ -n "$staged" ]; then
		rm -f "$staged"
	fi
	rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
download=$work/croffle

case $source_arg in
https://*)
	authority=${source_arg#https://}
	authority=${authority%%/*}
	case $authority in
	*@*) fail 'refusing a URL with credentials' ;;
	esac
	case $source_arg in
	*[!A-Za-z0-9._~:/?#@!\$\&\'\(\)*+,\;=%-]*) fail 'the URL contains characters that are not allowed' ;;
	esac
	command -v curl >/dev/null 2>&1 || fail 'curl is required for https sources'
	# Redirects may only go to https; TLS certificates are always verified.
	curl --proto '=https' --proto-redir '=https' --tlsv1.2 --fail --silent \
		--show-error --location --max-redirs 5 --max-filesize "$max_bytes" \
		--output "$download" "$source_arg" || fail 'download failed'
	;;
*://*)
	fail 'only https:// URLs or local files are accepted'
	;;
*)
	[ -f "$source_arg" ] || fail 'the source is not a regular file'
	cp "$source_arg" "$download" || fail 'could not read the source file'
	;;
esac

# Everything below checks the private copy, never the original source.
size=$(wc -c <"$download" | tr -d ' ')
[ "$size" -gt 0 ] || fail 'the source is empty'
[ "$size" -le "$max_bytes" ] || fail 'the source is larger than 256 MiB'

actual=$(sha256_of "$download")
if [ "$actual" != "$expected" ]; then
	fail "SHA-256 mismatch: expected $expected, got $actual; nothing was installed"
fi

magic=$(od -An -tx1 -N4 "$download" | tr -d ' \n')
case $platform:$magic in
linux:7f454c46) ;;
macos:cffaedfe | macos:cefaedfe | macos:cafebabe) ;;
linux:*) fail 'the file is not a Linux (ELF) executable' ;;
macos:*) fail 'the file is not a macOS (Mach-O) executable' ;;
esac

mkdir -p "$bin_dir"
staged=$(mktemp "$bin_dir/.croffle.XXXXXX")
cp "$download" "$staged"
chmod 0755 "$staged"
mv -f "$staged" "$target"
staged=""

printf 'Installed %s (SHA-256 %s).\n' "$target" "$actual"
printf 'It is not paired and not running; pair and run it yourself when you choose.\n'
