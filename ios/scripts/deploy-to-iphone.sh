#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "$0")/.." && pwd)"
DEVICE="${1:-00008150-000E54910AD9401C}"

echo "1/4 Checking login keychain..."
if [[ -n "${LUMENFIN_KEYCHAIN_PASSWORD:-}" ]]; then
  security unlock-keychain -p "$LUMENFIN_KEYCHAIN_PASSWORD" ~/Library/Keychains/login.keychain-db
elif [[ -t 0 ]]; then
  security unlock-keychain ~/Library/Keychains/login.keychain-db
else
  echo "    Non-interactive session; using current keychain state."
fi

echo "2/4 Generating Xcode project..."
cd "$DIR"
xcodegen generate

echo "3/4 Building signed Lumenfin.app for iPhone..."
xcodebuild -project "$DIR/Lumenfin.xcodeproj" \
  -scheme Lumenfin \
  -configuration Debug \
  -destination "id=$DEVICE" \
  -derivedDataPath "$DIR/DerivedData" \
  -allowProvisioningUpdates \
  build

echo "4/4 Installing and launching Lumenfin on iPhone..."
xcrun devicectl device install app --device "$DEVICE" \
  "$DIR/DerivedData/Build/Products/Debug-iphoneos/Lumenfin.app"
xcrun devicectl device process launch --device "$DEVICE" com.juanix.lumenfin
echo "Done! Lumenfin is running on your iPhone."
