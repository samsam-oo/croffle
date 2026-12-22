#!/bin/sh
# AGENT_BROWSER_EXECUTABLE_PATH of the browser node image: Debian's Chromium
# with its sandbox on. agent-browser adds --no-sandbox whenever it runs in a
# container and has no switch against it, which would leave a hostile page
# one renderer bug away from the node key and every bot's sign-ins. This
# drops that argument. deploy/browser/seccomp.json lets Chromium create the
# user namespaces its sandbox needs; where the host forbids them, Chromium
# does not start.
for arg do
	shift
	[ "$arg" = --no-sandbox ] || set -- "$@" "$arg"
done
exec /usr/lib/chromium/chromium "$@"
