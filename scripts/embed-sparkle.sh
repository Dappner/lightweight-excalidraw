#!/bin/bash
# Embeds Sparkle in an app bundle and signs it inside out: embed-sparkle.sh <app> <feed-url> <sparkle-dir> <identity>
# An identity of "-" signs ad hoc, for local update tests only.
set -euo pipefail
contents="$1/Contents"
feed=$2
sparkle=$3
identity=$4
plist="$contents/Info.plist"
framework="$contents/Frameworks/Sparkle.framework"
mkdir -p "$contents/Frameworks"
rm -rf "$framework"
ditto "$sparkle/Sparkle.framework" "$framework"
cp "$sparkle/LICENSE" "$contents/Resources/SPARKLE_LICENSE.txt"
plutil -replace SUFeedURL -string "$feed" "$plist"
plutil -replace SUPublicEDKey -string "${SPARKLE_PUBLIC_KEY:?}" "$plist"
plutil -replace SUScheduledCheckInterval -integer 86400 "$plist"
# Check daily and download in the background without asking; the app offers the install itself.
plutil -replace SUEnableAutomaticChecks -bool YES "$plist"
plutil -replace SUAutomaticallyUpdate -bool YES "$plist"
plutil -replace SURequireSignedFeed -bool YES "$plist"
plutil -replace SUVerifyUpdateBeforeExtraction -bool YES "$plist"
# Every Sparkle 2.10 binary requires macOS 12; source builds without it keep the lower minimum.
plutil -replace LSMinimumSystemVersion -string 12.0 "$plist"
# No --preserve-metadata=entitlements: Sparkle's Autoupdate carries an application-identifier
# entitlement that is invalid under a Developer ID signature, and nothing else has entitlements.
options=(--force --sign "$identity")
if [[ $identity != - ]]; then options+=(--options runtime --timestamp); fi
version="$framework/Versions/Current"
for component in "$version"/XPCServices/*.xpc "$version/Autoupdate" "$version/Updater.app" "$framework" "$1"; do
    codesign "${options[@]}" "$component"
done
codesign --verify --deep --strict "$1"
! codesign -d --entitlements - "$version/Autoupdate" 2>/dev/null | grep -q application-identifier ||
    { echo "Autoupdate kept its application-identifier entitlement" >&2; exit 1; }
