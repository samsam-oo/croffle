#!/bin/bash
# Package the final direct-distribution app, including any push extension.
# Run after embed-push.sh (if used), Developer ID signing and stapling.
set -euo pipefail
if [[ $# -lt 1 || $# -gt 2 || $1 != *.app || ! -d $1 ]]; then
  echo 'Usage: bash macos/package-update.sh <path-to-Croffle.app> [OWNER/REPO]' >&2
  exit 1
fi
app=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
name=$(basename "$app")
plist=$app/Contents/Info.plist
codesign --verify --deep --strict "$app"
xcrun stapler validate "$app"
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$plist")
if [[ $# == 2 ]]; then
  executable=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$plist")
  [[ $name == Croffle.app && -n $executable && $executable != */* ]] || {
    echo 'GitHub packaging requires Croffle.app with a bundle executable.' >&2
    exit 1
  }
  archs=$(lipo -archs "$app/Contents/MacOS/$executable")
fi

# One top-level .app. AppleDouble entries added by macOS tar would be
# extracted as ordinary files rather than metadata by the Rust updater.
tmp=$(mktemp -d "$(dirname "$app")/.croffle-update.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
archive=$tmp/$name.tar.gz
COPYFILE_DISABLE=1 tar -czf "$archive" -C "$(dirname "$app")" -- "$name"
cargo tauri signer sign --app-version "$version" "$archive"
if [[ $# == 2 ]]; then
  node "$(dirname "$0")/github-feed.mjs" "$2" "$version" "$archs" "$archive" > "$tmp/latest.json"
fi
mv "$archive" "$app.tar.gz"
mv "$archive.sig" "$app.tar.gz.sig"
printf 'Update %s: %s.tar.gz and %s.tar.gz.sig\n' "$version" "$app" "$app"
if [[ $# == 2 ]]; then
  mv "$tmp/latest.json" "$(dirname "$app")/latest.json"
  printf 'GitHub release %s v%s: %s/latest.json\n' "$2" "$version" "$(dirname "$app")"
fi
