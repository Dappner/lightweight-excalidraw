#!/bin/bash
# Only run on an ephemeral macOS release runner after both architectures have built.
set -euo pipefail
umask 077
work=$(mktemp -d)
keychain="$work/release.keychain-db"
cleanup() {
    security delete-keychain "$keychain" >/dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT
password=$(openssl rand -hex 32)
security create-keychain -p "$password" "$keychain"
security unlock-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 21600 "$keychain"
printf %s "${APPLE_CERTIFICATE_P12:?}" | base64 -D > "$work/signing.p12"
security import "$work/signing.p12" -k "$keychain" -P "${APPLE_CERTIFICATE_PASSWORD:?}" -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
security list-keychains -d user -s "$keychain" "$HOME/Library/Keychains/login.keychain-db"
identity=$(security find-identity -v -p codesigning "$keychain" | awk '/"Developer ID Application: / {print $2}')
[[ $identity =~ ^[A-F0-9]{40}$ ]] || { echo 'Expected one Developer ID Application identity' >&2; exit 1; }
printf '%s\n' "${APPLE_API_PRIVATE_KEY:?}" > "$work/key.p8"
unset APPLE_CERTIFICATE_P12 APPLE_CERTIFICATE_PASSWORD APPLE_API_PRIVATE_KEY
for arch in aarch64 x86_64; do
    app="target/$arch-apple-darwin/release/Lightweight Excalidraw.app"
    scripts/embed-sparkle.sh "$app" "$arch" "$RUNNER_TEMP/sparkle" "$identity"
    ditto -c -k --keepParent "$app" "$work/$arch.zip"
    xcrun notarytool submit "$work/$arch.zip" --key "$work/key.p8" --key-id "${APPLE_API_KEY_ID:?}" \
        --issuer "${APPLE_API_ISSUER:?}" --wait --timeout 30m --output-format json > "$work/status.json"
    jq -e '.status == "Accepted"' "$work/status.json" || { cat "$work/status.json"; exit 1; }
    xcrun stapler staple "$app"
    xcrun stapler validate "$app"
    spctl --assess --type execute --verbose "$app"
done
