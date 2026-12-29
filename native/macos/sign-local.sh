#!/bin/bash
# Sign a Croffle.app built for your own Macs, so that macOS keeps its privacy
# permissions when a newer build replaces it. An ad hoc signature names one
# exact build: macOS then drops them, while System Settings still shows them on.
# Not for distribution or for the APNs app, which embed-push.sh signs.
set -euo pipefail
if [[ $# -lt 1 || $# -gt 2 || $1 != *.app || ! -d $1 || ${2-} == - ]]; then
  echo 'Usage: bash macos/sign-local.sh <Croffle.app> [signing-identity]' >&2
  exit 1
fi
here=$(cd "$(dirname "$0")" && pwd)
app=$(cd "$1" && pwd)
identity=${2-Apple Development}
bundle=dev.croffle.client
if [[ $(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist") != "$bundle" ]]; then
  echo "Use the $bundle app." >&2
  exit 1
fi

# The login keychain is locked for SSH. Terminal runs in the session of the
# user logged in at this Mac, who may have to allow codesign to use the key.
if [[ $(launchctl managername) != Aqua ]]; then
  run=$(mktemp -d)
  trap 'rm -rf "$run"' EXIT
  printf '#!/bin/bash\nbash %q %q %q >%q 2>&1\necho $? >%q\n' \
    "$here/sign-local.sh" "$app" "$identity" "$run/log" "$run/status" >"$run/sign-croffle.command"
  chmod 700 "$run/sign-croffle.command"
  open -g -a Terminal "$run/sign-croffle.command"
  for ((i = 0; i < 120; i++)); do
    [[ -s $run/status ]] && break
    sleep 1
  done
  [[ ! -f $run/log ]] || cat "$run/log"
  if [[ ! -s $run/status ]]; then
    echo 'No answer from Terminal. Log in at this Mac, unlock it and try again.' >&2
    exit 1
  fi
  exit "$(<"$run/status")"
fi

sign() { codesign --force --options runtime --timestamp=none --sign "$identity" "$@"; }
sign --identifier croffle-node "$app/Contents/MacOS/croffle-node"
team=$(codesign -dv "$app/Contents/MacOS/croffle-node" 2>&1 | sed -n 's/^TeamIdentifier=//p')
if [[ ! $team =~ ^[A-Z0-9]{10}$ ]]; then
  echo 'The signing identity belongs to no Apple team.' >&2
  exit 1
fi
# The team, not one certificate, so a renewed one or a Developer ID also fits.
requirement="anchor apple generic and identifier \"$bundle\" and certificate leaf[subject.OU] = \"$team\""
sign --entitlements "$here/Camera.entitlements" -r "=designated => $requirement" "$app"
codesign --verify --deep --strict -R "=$requirement" "$app"
echo "Signed $app for team $team"
