#!/bin/bash
# Builds, signs, notarizes and staples both macOS apps on this Mac, then signs the Sparkle feeds
# and writes the Homebrew cask. Assets land in target/release-assets/<tag>/.
#   scripts/release-macos.sh            build and check everything, publish nothing
#   scripts/release-macos.sh --publish  also create the GitHub release (and its tag) at HEAD
# One-time setup is in docs/macos-release.md. For an update test, LWX_SIGN_IDENTITY=- signs ad hoc
# and skips notarization, LWX_UPDATE_BASE points the feed and downloads at a local server and
# LWX_SPARKLE_ACCOUNT picks a test key (see .claude/skills/verify-lightweight-excalidraw/features/updates.md).
set -euo pipefail
cd "$(dirname "$0")/.."

publish=false
case "${1:-}" in
    --publish) publish=true ;;
    "") ;;
    *) echo "usage: $0 [--publish]" >&2; exit 2 ;;
esac

version=$(awk -F'"' '/^version = / {print $2; exit}' Cargo.toml)
tag="v$version"
slug="Dappner/lightweight-excalidraw"
repo="https://github.com/$slug"
update_base=${LWX_UPDATE_BASE:-}
update_base=${update_base%/}
profile=${LWX_NOTARY_PROFILE:-lightweight-excalidraw}
sparkle_account=(--account "${LWX_SPARKLE_ACCOUNT:-ed25519}")
# bundle.sh builds here too, whatever CARGO_TARGET_DIR the shell has.
export CARGO_TARGET_DIR="$PWD/target"
out="target/release-assets/$tag"
head=$(git rev-parse HEAD)
sparkle="target/sparkle"
feed_dir=""
trap 'rm -rf "$feed_dir"' EXIT

# Publishing releases exactly the commit that was built: a clean main, pushed and current, with no
# tag yet.
check_publishable() {
    [[ -z $(git status --porcelain) ]] || { echo "Commit or stash changes before publishing" >&2; exit 1; }
    [[ $(git rev-parse HEAD) == "$head" ]] || { echo "HEAD moved during the build" >&2; exit 1; }
    gh auth status >/dev/null || { echo "Sign in with gh auth login first" >&2; exit 1; }
    git fetch -q origin main
    [[ $(git rev-parse origin/main) == "$head" ]] || { echo "HEAD must be origin/main (pull or push first)" >&2; exit 1; }
    local remote_tag
    remote_tag=$(git ls-remote --tags origin "refs/tags/$tag")
    [[ -z $remote_tag ]] || { echo "Tag $tag already exists on origin" >&2; exit 1; }
    ! gh release view "$tag" --repo "$slug" >/dev/null 2>&1 || { echo "$tag is already released" >&2; exit 1; }
}
if $publish; then
    [[ -z $update_base && -z ${LWX_SPARKLE_ACCOUNT:-} && ${LWX_SIGN_IDENTITY:-} != - ]] || { echo "Test builds are never published" >&2; exit 1; }
    check_publishable
fi

# LWX_SIGN_IDENTITY takes anything codesign does (a hash or a name); otherwise the keychain must
# hold exactly one Developer ID Application identity.
identity=${LWX_SIGN_IDENTITY:-}
if [[ -z $identity ]]; then
    identity=$(security find-identity -v -p codesigning | awk '/"Developer ID Application: / {print $2}')
    [[ $identity =~ ^[A-F0-9]{40}$ ]] || {
        echo "Expected exactly one Developer ID Application identity in the keychain (or set LWX_SIGN_IDENTITY)" >&2
        exit 1
    }
fi
if [[ $identity != - ]]; then
    xcrun notarytool history --keychain-profile "$profile" >/dev/null ||
        { echo "Store notarization credentials as keychain profile '$profile' first" >&2; exit 1; }
fi

scripts/prepare-sparkle.sh "$sparkle"
SPARKLE_PUBLIC_KEY=$("$sparkle/bin/generate_keys" "${sparkle_account[@]}" -p) ||
    { echo "No Sparkle key in the keychain: run $sparkle/bin/generate_keys once and back it up" >&2; exit 1; }
export SPARKLE_PUBLIC_KEY

rm -rf "$out"
mkdir -p "$out"
for arch in aarch64 x86_64; do
    echo "release: building $tag for $arch"
    CARGO_BUILD_TARGET="$arch-apple-darwin" LWX_REGISTER=0 scripts/bundle.sh >/dev/null
    app="target/$arch-apple-darwin/release/Lightweight Excalidraw.app"
    cpu=$arch
    [[ $arch == aarch64 ]] && cpu=arm64
    lipo "$app/Contents/MacOS/lightweight-excalidraw" -verify_arch "$cpu"

    feed="${update_base:-$repo/releases/latest/download}/appcast-$arch.xml"
    scripts/embed-sparkle.sh "$app" "$feed" "$sparkle" "$identity"
    archive="$out/Lightweight-Excalidraw-$tag-macos-$arch.zip"
    if [[ $identity != - ]]; then
        echo "release: notarizing $arch (usually a few minutes)"
        ditto -c -k --norsrc --keepParent "$app" "$archive"
        if ! xcrun notarytool submit "$archive" --keychain-profile "$profile" --wait --timeout 30m \
            --output-format json > "$out/notary-$arch.json" ||
            ! jq -e '.status == "Accepted"' "$out/notary-$arch.json" >/dev/null; then
            cat "$out/notary-$arch.json" >&2
            echo "Details: xcrun notarytool log <id> --keychain-profile $profile" >&2
            exit 1
        fi
        xcrun stapler staple "$app"
        xcrun stapler validate "$app"
        spctl --assess --type execute --verbose "$app"
    fi
    for notice in LICENSE THIRD_PARTY_NOTICES.md FONT_LICENSES.md RUST_NOTICES.txt SPARKLE_LICENSE.txt; do
        test -s "$app/Contents/Resources/$notice"
    done
    # --norsrc: extended attributes would otherwise become ._ files inside the bundle, which break
    # its signature when an unzip tool writes them out.
    rm -f "$archive"
    ditto -c -k --norsrc --keepParent "$app" "$archive"
    ! unzip -Z1 "$archive" | grep -q '/\._' || { echo "AppleDouble files in $archive" >&2; exit 1; }

    # Each architecture has its own feed, so it is generated from a folder holding only its ZIP.
    # generate_appcast signs with the EdDSA key in the login keychain.
    feed_dir=$(mktemp -d)
    cp "$archive" "$feed_dir/"
    "$sparkle/bin/generate_appcast" "${sparkle_account[@]}" --download-url-prefix "${update_base:-$repo/releases/download/$tag}/" \
        -o "$PWD/$out/appcast-$arch.xml" "$feed_dir"
    rm -rf "$feed_dir"
    feed_dir=""
    grep -q 'sparkle:edSignature=' "$out/appcast-$arch.xml"
    grep -q 'sparkle-signatures:' "$out/appcast-$arch.xml"
done

cd "$out"
shasum -a 256 Lightweight-Excalidraw-*.zip > SHA256SUMS
checksum() { awk -v f="Lightweight-Excalidraw-$tag-macos-$1.zip" '$2 == f {print $1}' SHA256SUMS; }
cat > lightweight-excalidraw.rb <<RUBY
cask "lightweight-excalidraw" do
  arch arm: "aarch64", intel: "x86_64"

  version "$version"
  sha256 arm:   "$(checksum aarch64)",
         intel: "$(checksum x86_64)"

  url "$repo/releases/download/v#{version}/Lightweight-Excalidraw-v#{version}-macos-#{arch}.zip"
  name "Lightweight Excalidraw"
  desc "Native viewer and editor for Excalidraw drawings"
  homepage "$repo"

  auto_updates true
  depends_on macos: ">= :monterey"

  app "Lightweight Excalidraw.app"
end
RUBY
ruby -c lightweight-excalidraw.rb >/dev/null
rm -f notary-*.json

if $publish; then
    (cd ../../.. && check_publishable)
    # A draft until every file is uploaded: installed apps read the feeds from the latest release.
    gh release create "$tag" Lightweight-Excalidraw-*.zip SHA256SUMS appcast-*.xml lightweight-excalidraw.rb \
        --repo "$slug" --target "$head" --title "$tag" --notes-file ../../../.github/RELEASE.md --draft
    gh release edit "$tag" --repo "$slug" --draft=false
    echo "Published $tag. Copy $out/lightweight-excalidraw.rb into the tap's Casks/ folder."
else
    echo "Built $tag in $out (not published; pass --publish to release)"
fi
