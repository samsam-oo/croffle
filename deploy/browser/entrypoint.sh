#!/bin/sh
# Entrypoint of the browser node image (deploy/browser.Dockerfile): runs
# `croffle-node "$@"` with the stack's Caddy reachable at
# http://localhost:8080, the address the app and `croffle-engine pair node`
# put in pairing links by default. The node accepts plain HTTP only for
# `localhost` or a private IP literal, so it cannot use the name `caddy`.
# socat listens on loopback inside this container only and resolves `caddy`
# for every connection, so a recreated Caddy is found again.
set -eu

# A background job's stdin is /dev/null, so a piped pairing link is left for
# croffle-node.
socat TCP4-LISTEN:8080,bind=127.0.0.1,reuseaddr,fork TCP:caddy:8080 &
forwarder=$!

# `pair` connects once: wait until 127.0.0.1:8080 is in the listen state (0A).
until grep -q ': 0100007F:1F90 [0-9A-F]*:[0-9A-F]* 0A ' /proc/net/tcp; do
	if ! kill -0 "$forwarder" 2>/dev/null; then
		echo 'croffle: could not forward localhost:8080 to caddy' >&2
		exit 1
	fi
	sleep 0.1
done

exec croffle-node "$@"
