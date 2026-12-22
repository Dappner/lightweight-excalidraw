# Signed macOS releases

Releases are built, signed and notarized on a maintainer's Mac with `scripts/release-macos.sh`.
Every release after 0.1.0 includes Sparkle, which checks daily and downloads updates in the
background; the app offers the install from its tab bar and Settings. Never replace the 0.1.0 ZIPs.

## One-time setup

Prerequisites: Xcode Command Line Tools, `rustup target add aarch64-apple-darwin x86_64-apple-darwin`,
`jq` (built in from macOS 15, otherwise `brew install jq`) and the GitHub CLI signed in with
`gh auth login`.

1. **Developer ID certificate.** In Xcode: Settings → Accounts → Manage Certificates → + →
   *Developer ID Application*. Only the team's Account Holder can create one. The script expects
   exactly one such identity in the login keychain.
2. **Notarization credentials.** Create an App Store Connect API key (Users and Access →
   Integrations → Team Keys, Developer role) and store it in the keychain:

   ```sh
   xcrun notarytool store-credentials lightweight-excalidraw \
       --key AuthKey_XXXXXXXXXX.p8 --key-id XXXXXXXXXX --issuer <issuer-uuid>
   ```

   Then delete the `.p8` or keep it somewhere safe outside the repo. An app-specific password
   (`--apple-id … --team-id …`) works too.
3. **Sparkle key.** Run `scripts/prepare-sparkle.sh target/sparkle`, then
   `target/sparkle/bin/generate_keys`. It stores the EdDSA private key in the login keychain.
   Back it up with `generate_keys -x sparkle-private-key` and keep that file outside the repo.
   Installed apps only accept updates signed with this key: losing it ends automatic updates.

## Releasing

1. Bump `version` in `Cargo.toml`, run `cargo update -w`, merge to main and push.
2. Run `scripts/release-macos.sh` on an up-to-date main (HEAD must equal `origin/main` to publish). It builds both architectures, signs them with the hardened
   runtime, notarizes, staples and checks Gatekeeper, then writes ZIPs, `SHA256SUMS`, both signed
   appcasts and the cask into `target/release-assets/<tag>/`.
3. Run it again with `--publish` to create the GitHub release and its tag at HEAD. It uploads as
   a draft and publishes once every file is there: the updater reads the feeds from GitHub's
   latest release, so every release must carry both appcasts.
4. Review `lightweight-excalidraw.rb` and copy it into `Casks/` in the
   [tap](https://github.com/Dappner/homebrew-tap). The cask declares automatic updates, so
   Homebrew users upgrade with `brew upgrade --cask --greedy lightweight-excalidraw`.

Before the first signed release, follow the
[update verification recipe](../.claude/skills/verify-lightweight-excalidraw/features/updates.md).
