#!/bin/bash
# Run on the Tauri APNs .app before notarizing or making a disk image.
set -euo pipefail
if [[ $# != 4 || $4 == - ]]; then
  echo 'Usage: bash macos/embed-push.sh <app> <app.profile> <extension.profile> <signing-identity>' >&2
  exit 1
fi
native=$(cd "$(dirname "$0")/.." && pwd)
app=$1/Contents
host_profile=$2
service_profile=$3
identity=$4
bundle=app.croffle.client
name=NotificationService
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

get() { /usr/libexec/PlistBuddy -c "Print :$2" "$1"; }
set_value() { /usr/libexec/PlistBuddy -c "Set :$2 $3" "$1"; }
add() { /usr/libexec/PlistBuddy -c "Add :$2 $3" "$1"; }

security cms -D -i "$host_profile" -o "$tmp/host.plist"
security cms -D -i "$service_profile" -o "$tmp/service.plist"
prefix=$(get "$tmp/host.plist" ApplicationIdentifierPrefix:0)
team=$(get "$tmp/host.plist" Entitlements:com.apple.developer.team-identifier)
environment=$(get "$tmp/host.plist" Entitlements:com.apple.developer.aps-environment)
if [[ $(get "$app/Info.plist" CFBundleIdentifier) != "$bundle" ||
      $(get "$tmp/host.plist" Entitlements:com.apple.application-identifier) != "$prefix.$bundle" ||
      $(get "$tmp/service.plist" Entitlements:com.apple.application-identifier) != "$prefix.$bundle.$name" ||
      $(get "$tmp/service.plist" Entitlements:com.apple.developer.team-identifier) != "$team" ||
      ( $environment != development && $environment != production ) ]]; then
  echo 'Use the APNs app bundle and matching app and extension profiles from one team.' >&2
  exit 1
fi

# The Mac app uses no Keychain. A group that starts with the team ID needs no
# registration, and macOS checks it against the signature.
group=$team.$bundle.notifications
host=$tmp/host.entitlements
service=$tmp/service.entitlements
cp "$native/macos/Push.entitlements" "$host"
set_value "$host" com.apple.developer.aps-environment "$environment"
plutil -create xml1 "$service"
add "$service" com.apple.security.app-sandbox 'bool true'
for file in "$host" "$service"; do
  add "$file" com.apple.developer.team-identifier "string $team"
  add "$file" com.apple.security.application-groups array
  add "$file" com.apple.security.application-groups:0 "string $group"
done
add "$host" com.apple.application-identifier "string $prefix.$bundle"
add "$service" com.apple.application-identifier "string $prefix.$bundle.$name"

# Match the slices actually shipped by Tauri, including universal bundles.
executable=$(get "$app/Info.plist" CFBundleExecutable)
architectures=$(xcrun lipo -archs "$app/MacOS/$executable")
slices=()
for arch in $architectures; do
  xcrun --sdk macosx swiftc -target "$arch-apple-macosx12.0" -O -application-extension \
    -module-name "$name" -parse-as-library -emit-executable -Xlinker -e -Xlinker _NSExtensionMain \
    "$native/ios/Sources/PreviewCrypto.swift" "$native/notification-service/$name.swift" \
    -o "$tmp/$arch"
  slices+=("$tmp/$arch")
done
extension=$app/PlugIns/$name.appex
mkdir -p "$extension/Contents/MacOS"
xcrun lipo -create "${slices[@]}" -output "$extension/Contents/MacOS/$name"
info=$extension/Contents/Info.plist
cp "$native/notification-service/Info.plist" "$info"
for key in CFBundleVersion CFBundleShortVersionString; do
  set_value "$info" "$key" "$(get "$app/Info.plist" "$key")"
done
add "$info" LSMinimumSystemVersion 'string 12.0'
# Only for iOS.
/usr/libexec/PlistBuddy -c 'Delete :CrofflePreviewKeychainGroup' "$info"
cp "$service_profile" "$extension/Contents/embedded.provisionprofile"
cp "$host_profile" "$app/embedded.provisionprofile"

# Sign inside out. Do not pass the host's push rights to the extension by
# re-signing nested code with --deep.
codesign --force --options runtime --sign "$identity" --entitlements "$service" "$extension"
# Tauri gives the bundled node the app's push entitlement, for which the node
# has no profile, or leaves it signed ad hoc. It needs no entitlements.
if [[ -f $app/MacOS/croffle-node ]]; then
  codesign --force --options runtime --sign "$identity" --identifier croffle-node \
    "$app/MacOS/croffle-node"
fi
codesign --force --options runtime --sign "$identity" --entitlements "$host" "$1"
codesign --verify --deep --strict "$1"
