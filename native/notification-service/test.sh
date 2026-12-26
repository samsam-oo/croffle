#!/bin/bash
# Offline check of the envelope and of the Mac's preview file, in a temporary
# folder. No app signing, Keychain or app group access.
set -euo pipefail
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
xcrun --sdk macosx swiftc -parse-as-library -application-extension \
  ../ios/Sources/PreviewCrypto.swift NotificationService.swift PreviewCryptoTests.swift \
  -o "$tmp/preview-tests"
"$tmp/preview-tests" ../../engine/tests/notification_v1.txt
