#!/bin/bash
# Package the final direct-distribution app, including any push extension.
# Run after embed-push.sh (if used), Developer ID signing and stapling.
set -euo pipefail
if [[ $# != 1 || $1 != *.app || ! -d $1 ]]; then
  echo 'Usage: bash macos/package-update.sh <path-to-croffle.app>' >&2
  exit 1
fi
app=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
name=$(basename "$app")
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
codesign --verify --deep --strict "$app"
xcrun stapler validate "$app"

# One top-level .app. AppleDouble entries added by macOS tar would be
# extracted as ordinary files rather than metadata by the Rust updater.
tmp=$(mktemp -d "$(dirname "$app")/.croffle-update.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
archive=$tmp/$name.tar.gz
COPYFILE_DISABLE=1 tar -czf "$archive" -C "$(dirname "$app")" -- "$name"
cargo tauri signer sign --app-version "$version" "$archive"
mv "$archive" "$app.tar.gz"
mv "$archive.sig" "$app.tar.gz.sig"
printf 'Update %s: %s.tar.gz and %s.tar.gz.sig\n' "$version" "$app" "$app"
