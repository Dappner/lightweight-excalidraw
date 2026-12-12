# Signed macOS releases

Keep this rollout blocked until Apple Developer Program membership is active.
The first signed release must have a higher version than 0.1.0. Never replace the old ZIPs.

## One-time setup

Create a GitHub Actions environment named `macos-release`. Require maintainer approval,
restrict deployments to protected release tags and main, and review the **target tag's**
commit and build scripts before approving a manual retry. A retry checks out code from
the tag. Only approve tags from reviewed main history that include the signing scripts.

Set the following environment secrets. Keep credentials and backups outside Git.

| Secret | Value |
| --- | --- |
| APPLE_CERTIFICATE_P12 | Base64 of one Developer ID Application certificate and its private key exported as a password-protected PKCS#12 file |
| APPLE_CERTIFICATE_PASSWORD | Export password |
| APPLE_API_PRIVATE_KEY | Raw contents of the App Store Connect team API key (.p8) for notarization |
| APPLE_API_KEY_ID | Key ID for that team key |
| APPLE_API_ISSUER | Team API issuer UUID |
| SPARKLE_PRIVATE_KEY | Contents of Sparkle's exported EdDSA private key |

Use `scripts/prepare-sparkle.sh out/sparkle` and follow the
[Sparkle key setup](https://sparkle-project.org/documentation/) with the bundled
`bin/generate_keys`. Store the matching public key as the environment **variable**
`SPARKLE_PUBLIC_KEY`. Back up this keypair before the first release. Future updates
must verify against the public key in installed apps.

## Validate before enabling distribution

1. On a disposable Mac runner, build both targets as in the release workflow. Test
   Developer ID signing, notarization, stapling, and Gatekeeper assessment for both.
   Never run the keychain setup script on a personal machine.
2. Follow the [update verification recipe](../.claude/skills/verify-lightweight-excalidraw/features/updates.md)
   with two builds and a staging feed. Verify both architectures and reject tampered content.
3. Publish only when both ZIPs, signed feeds, checksums and the cask are ready together.
   The updater uses GitHub's latest release URL. Every future stable release must include
   both appcasts. A missing credential fails the job. Local source installs stay ad-hoc.
4. Review the generated `lightweight-excalidraw.rb` and copy it into the `Casks/` directory
   of a separately maintained Homebrew tap. Audit and test the cask on both architectures
   before advertising it. Repeat for each release. This workflow has no tap write access.
   The cask declares automatic updates, so use `brew upgrade --cask --greedy lightweight-excalidraw`
   to explicitly include it in a Homebrew upgrade.
