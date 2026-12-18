#!/usr/bin/env bash
set -euo pipefail

umask 077

usage() {
    cat <<'EOF'
Usage: setup-signing-keychain.sh [--p12 <path>]

Creates a dedicated passwordless signing keychain (~/Library/Keychains/ios-build.keychain-db)
holding only your Apple Development code-signing identity and WWDR intermediate certificates.
EOF
}

P12_INPUT=""
while (( $# > 0 )); do
    case "$1" in
        --p12)
            if (( $# < 2 )); then
                echo "Missing value for --p12" >&2
                usage >&2
                exit 2
            fi
            P12_INPUT="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

LOGIN_KEYCHAIN="${LUMENFIN_LOGIN_KEYCHAIN:-$HOME/Library/Keychains/login.keychain-db}"
BUILD_KEYCHAIN="${LUMENFIN_BUILD_KEYCHAIN:-$HOME/Library/Keychains/ios-build.keychain-db}"
BUILD_KEYCHAIN_PASS_FILE="${LUMENFIN_BUILD_KEYCHAIN_PASS_FILE:-$HOME/.config/lumenfin/ios-build-keychain.pass}"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf -- "$TMP_DIR"' EXIT

if [[ -n "$P12_INPUT" ]]; then
    if [[ ! -f "$P12_INPUT" ]]; then
        echo "Error: .p12 file not found: $P12_INPUT" >&2
        exit 1
    fi
    P12_PATH="$P12_INPUT"
    printf 'Enter passphrase for %s: ' "$P12_PATH"
    read -r -s P12_PASS
    printf '\n'
else
    echo "1/5 Unlocking login keychain to export your Apple Development identity..."
    security unlock-keychain "$LOGIN_KEYCHAIN"

    P12_PASS="$(openssl rand -hex 24)"
    P12_PATH="$TMP_DIR/signing.p12"
    echo "2/5 Exporting Apple Development identity..."
    if ! security export -k "$LOGIN_KEYCHAIN" -t identities -f pkcs12 -P "$P12_PASS" -o "$P12_PATH"; then
        cat >&2 <<'EOF'
Error: Failed to export signing identity from login.keychain-db.
If macOS blocked keychain export over SSH with a GUI ACL prompt:
  1) Run this script directly in Terminal on this Mac:
       bash ~/lumenfin-ios/scripts/setup-signing-keychain.sh
  OR
  2) Open Keychain Access, export your "Apple Development" identity as a .p12, and run:
       bash ~/lumenfin-ios/scripts/setup-signing-keychain.sh --p12 /path/to/cert.p12
EOF
        exit 1
    fi
fi

echo "3/5 Creating dedicated signing keychain at $BUILD_KEYCHAIN..."
PASS_DIR="$(dirname "$BUILD_KEYCHAIN_PASS_FILE")"
mkdir -p "$PASS_DIR"
chmod 700 "$PASS_DIR"
BUILD_PASS="$(openssl rand -hex 32)"
printf '%s\n' "$BUILD_PASS" > "$BUILD_KEYCHAIN_PASS_FILE"
chmod 600 "$BUILD_KEYCHAIN_PASS_FILE"

security delete-keychain "$BUILD_KEYCHAIN" 2>/dev/null || rm -f "$BUILD_KEYCHAIN"
security create-keychain -p "$BUILD_PASS" "$BUILD_KEYCHAIN"
security set-keychain-settings "$BUILD_KEYCHAIN"
security unlock-keychain -p "$BUILD_PASS" "$BUILD_KEYCHAIN"

echo "4/5 Importing signing identity and WWDR intermediate certificates..."
security import "$P12_PATH" -k "$BUILD_KEYCHAIN" -P "$P12_PASS" \
    -T /usr/bin/codesign -T /usr/bin/security

WWDR_BUNDLE="$TMP_DIR/wwdr-bundle.pem"
if security find-certificate -a -c "Apple Worldwide Developer Relations" -p "$LOGIN_KEYCHAIN" > "$WWDR_BUNDLE" 2>/dev/null && [[ -s "$WWDR_BUNDLE" ]]; then
    WWDR_SPLIT_DIR="$TMP_DIR/wwdr"
    mkdir -p "$WWDR_SPLIT_DIR"
    awk -v dir="$WWDR_SPLIT_DIR" '/-----BEGIN CERTIFICATE-----/{i++} i{print > (dir "/wwdr-" i ".pem")}' "$WWDR_BUNDLE"
    for cert_file in "$WWDR_SPLIT_DIR"/wwdr-*.pem; do
        [[ -f "$cert_file" ]] || continue
        security import "$cert_file" -k "$BUILD_KEYCHAIN" -t cert >/dev/null 2>&1 || true
    done
fi

security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$BUILD_PASS" "$BUILD_KEYCHAIN" >/dev/null

echo "5/5 Updating keychain search list and verifying signing identity..."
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

identity_output="$(security find-identity -v -p codesigning "$BUILD_KEYCHAIN")"
printf '%s\n' "$identity_output"
if ! printf '%s\n' "$identity_output" | grep -qE '[1-9][0-9]* valid identities found'; then
    echo "Error: No valid code-signing identities found in $BUILD_KEYCHAIN." >&2
    exit 1
fi

echo "Done! Passwordless iOS signing keychain is ready."
