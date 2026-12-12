#!/bin/bash
# Run after stapling and archiving. Both update channels must use the exact published ZIPs.
set -euo pipefail
tag=${RELEASE_TAG:?}
[[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for arch in aarch64 x86_64; do
    archive="Lightweight-Excalidraw-$tag-macos-$arch.zip"
    mkdir "$work/$arch"
    cp "$archive" "$work/$arch/"
    printf '%s' "${SPARKLE_PRIVATE_KEY:?}" | "$RUNNER_TEMP/sparkle/bin/generate_appcast" \
        --ed-key-file - --download-url-prefix "https://github.com/Dappner/lightweight-excalidraw/releases/download/$tag/" \
        -o "$PWD/appcast-$arch.xml" "$work/$arch"
    grep -Fq "download/$tag/$archive" "appcast-$arch.xml"
    grep -q 'sparkle:edSignature=' "appcast-$arch.xml"
    grep -q 'sparkle-signatures:' "appcast-$arch.xml"
done

checksum() {
    shasum -a 256 "Lightweight-Excalidraw-$tag-macos-$1.zip" | cut -d ' ' -f 1
}
cat > lightweight-excalidraw.rb <<RUBY
cask "lightweight-excalidraw" do
  arch arm: "aarch64", intel: "x86_64"

  version "${tag#v}"
  sha256 arm:   "$(checksum aarch64)",
         intel: "$(checksum x86_64)"

  url "https://github.com/Dappner/lightweight-excalidraw/releases/download/v#{version}/Lightweight-Excalidraw-v#{version}-macos-#{arch}.zip"
  name "Lightweight Excalidraw"
  desc "Native viewer and editor for Excalidraw drawings"
  homepage "https://github.com/Dappner/lightweight-excalidraw"

  auto_updates true
  depends_on macos: ">= :big_sur"

  app "Lightweight Excalidraw.app"
end
RUBY
ruby -c lightweight-excalidraw.rb
