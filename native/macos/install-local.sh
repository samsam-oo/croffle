#!/bin/bash
# Sign a Croffle.app built for your own Mac and install it in /Applications,
# replacing an earlier one. Works over SSH, like sign-local.sh.
set -euo pipefail
if [[ $# -lt 1 || $# -gt 2 || $1 != *.app || ! -d $1 ]]; then
  echo 'Usage: bash macos/install-local.sh <Croffle.app> [signing-identity]' >&2
  exit 1
fi
new=$(cd "$1" && pwd)
app=/Applications/Croffle.app
if [[ $new == "$app" ]]; then
  echo 'Give the new build, not the installed app.' >&2
  exit 1
fi
bash "$(dirname "$0")/sign-local.sh" "$@"

running() { pgrep -f "^$app/Contents/MacOS/" >/dev/null; }
if running; then
  osascript -e "tell application \"$app\" to quit" >/dev/null
  for ((i = 0; i < 60; i++)); do
    running || break
    sleep 0.5
  done
  if running; then
    echo 'Croffle is still running. Nothing was changed.' >&2
    exit 1
  fi
fi

# Only the contents move. The Dock and aliases follow a moved .app, and macOS
# may open any other copy that it finds.
mkdir -p "$app"
old=$(mktemp -d "$(dirname "$new")/previous.XXXXXX")
restore() {
  if [[ -d $old/Contents ]]; then
    rm -rf "$app/Contents"
    mv "$old/Contents" "$app/Contents"
  fi
  rm -rf "$old"
}
trap restore EXIT
[[ ! -d $app/Contents ]] || mv "$app/Contents" "$old/Contents"
ditto "$new/Contents" "$app/Contents"
codesign --verify --deep --strict "$app"
trap - EXIT
rm -rf "$old"
open "$app"
echo "Installed $app"
