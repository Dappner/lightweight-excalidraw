#!/bin/bash
# Embed Sparkle and sign inside out. A dash is only for local integration tests.
set -euo pipefail
contents="$1/Contents"
arch=$2
sparkle=$3
identity=$4
plist="$contents/Info.plist"
framework="$contents/Frameworks/Sparkle.framework"
mkdir -p "$contents/Frameworks"
ditto "$sparkle/Sparkle.framework" "$framework"
cp "$sparkle/LICENSE" "$contents/Resources/SPARKLE_LICENSE.txt"
plutil -insert SUFeedURL -string "https://github.com/Dappner/lightweight-excalidraw/releases/latest/download/appcast-$arch.xml" "$plist"
plutil -insert SUPublicEDKey -string "${SPARKLE_PUBLIC_KEY:?}" "$plist"
plutil -insert SUScheduledCheckInterval -integer 86400 "$plist"
plutil -insert SURequireSignedFeed -bool YES "$plist"
options=(--force --sign "$identity")
if [[ $identity != - ]]; then options+=(--options runtime --timestamp); fi
version="$framework/Versions/Current"
for component in "$version"/XPCServices/*.xpc "$version/Autoupdate" "$version/Updater.app" "$framework" "$1"; do
    codesign "${options[@]}" "$component"
done
codesign --verify --deep --strict "$1"
