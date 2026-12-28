#!/bin/sh
# AGENT_BROWSER_EXECUTABLE_PATH of the browser image: Debian's Chromium
# with its sandbox on. agent-browser adds --no-sandbox whenever it runs in a
# container and has no switch against it, which would leave a hostile page
# one renderer bug away from every bot's sign-ins. This drops that argument.
# deploy/browser/seccomp.json lets Chromium create the user namespaces its
# sandbox needs; where the host forbids them, Chromium does not start.
for arg do
	shift
	[ "$arg" = --no-sandbox ] || set -- "$@" "$arg"
done

chromium=/usr/lib/chromium/chromium
case ${CROFFLE_BROWSER_PLATFORM:-linux} in
	linux) exec "$chromium" "$@" ;;
	windows) platform='Windows NT 10.0; Win64; x64' ;;
	macos) platform='Macintosh; Intel Mac OS X 10_15_7' ;;
	*)
		echo 'CROFFLE_BROWSER_PLATFORM must be windows, macos or linux' >&2
		exit 1
		;;
esac

# Keep version queries native. For launches, use Chrome's reduced desktop UA.
case ${1-} in
	--version|--product-version) exec "$chromium" "$@" ;;
esac
version=$("$chromium" --product-version) || exit 1
major=${version%%.*}
case $major in
	''|*[!0-9]*) exit 1 ;;
esac
exec "$chromium" "--user-agent=Mozilla/5.0 ($platform) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/$major.0.0.0 Safari/537.36" "$@"
