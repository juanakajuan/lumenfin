#!/usr/bin/env bash
set -euo pipefail

export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"

DIR="$(cd "$(dirname "$0")/.." && pwd)"
DEVICE="${1:-00008150-000E54910AD9401C}"
CONFIGURATION="${LUMENFIN_IOS_CONFIGURATION:-Release}"
BUILD_KEYCHAIN="${LUMENFIN_BUILD_KEYCHAIN:-$HOME/Library/Keychains/ios-build.keychain-db}"
BUILD_KEYCHAIN_PASS_FILE="${LUMENFIN_BUILD_KEYCHAIN_PASS_FILE:-$HOME/.config/lumenfin/ios-build-keychain.pass}"
XCODEBUILD_EXTRA_ARGS=()

echo "1/4 Checking signing keychain..."
if [[ -f "$BUILD_KEYCHAIN" && -f "$BUILD_KEYCHAIN_PASS_FILE" ]]; then
  IFS= read -r BUILD_KEYCHAIN_PASS < "$BUILD_KEYCHAIN_PASS_FILE"
  security unlock-keychain -p "$BUILD_KEYCHAIN_PASS" "$BUILD_KEYCHAIN"

  existing_keychains=()
  while IFS= read -r line; do
    cleaned="${line#"${line%%[![:space:]]*}"}"
    cleaned="${cleaned#\"}"
    cleaned="${cleaned%\"}"
    [[ -n "$cleaned" ]] || continue
    [[ "$cleaned" != "$BUILD_KEYCHAIN" ]] || continue
    existing_keychains+=("$cleaned")
  done < <(security list-keychains -d user)

  security list-keychains -d user -s "$BUILD_KEYCHAIN" ${existing_keychains[@]+"${existing_keychains[@]}"}
  if [[ "$BUILD_KEYCHAIN" != *[[:space:]]* ]]; then
    XCODEBUILD_EXTRA_ARGS+=("OTHER_CODE_SIGN_FLAGS=--keychain $BUILD_KEYCHAIN")
  fi
  echo "    Unlocked dedicated iOS signing keychain."
elif [[ -n "${LUMENFIN_KEYCHAIN_PASSWORD:-}" ]]; then
  security unlock-keychain -p "$LUMENFIN_KEYCHAIN_PASSWORD" ~/Library/Keychains/login.keychain-db
elif [[ -t 0 ]]; then
  security unlock-keychain ~/Library/Keychains/login.keychain-db
else
  echo "    Non-interactive session; using current keychain state (run ios/scripts/setup-signing-keychain.sh once for passwordless signing)."
fi

echo "2/4 Generating Xcode project..."
cd "$DIR"
xcodegen generate --use-cache

echo "3/4 Building signed Lumenfin.app ($CONFIGURATION) for iPhone..."
xcodebuild -project "$DIR/Lumenfin.xcodeproj" \
  -scheme Lumenfin \
  -configuration "$CONFIGURATION" \
  -destination "id=$DEVICE" \
  -derivedDataPath "$DIR/DerivedData" \
  -allowProvisioningUpdates \
  ${XCODEBUILD_EXTRA_ARGS[@]+"${XCODEBUILD_EXTRA_ARGS[@]}"} \
  build

echo "4/4 Installing and launching Lumenfin on iPhone..."
xcrun devicectl device install app --device "$DEVICE" \
  "$DIR/DerivedData/Build/Products/${CONFIGURATION}-iphoneos/Lumenfin.app"
xcrun devicectl device process launch --device "$DEVICE" com.juanix.lumenfin
echo "Done! Lumenfin is running on your iPhone."
