# macOS updates

Build two test releases with `scripts/release-macos.sh` and serve them from a local feed. Test
builds use a throwaway Sparkle key so the release key never signs test content:

```sh
scripts/prepare-sparkle.sh target/sparkle
target/sparkle/bin/generate_keys --account lwx-test   # once
export LWX_SPARKLE_ACCOUNT=lwx-test LWX_UPDATE_BASE=http://localhost:8765
```

Set `LWX_SIGN_IDENTITY=-` to sign ad hoc and skip notarization, or leave it unset to test the
Developer ID path. Build the older version and copy its app aside. Bump the version in
`Cargo.toml`, run `cargo update -w` (builds use `--locked`), build the newer one and serve its
`target/release-assets/<tag>/` with `python3 -m http.server 8765 --bind 127.0.0.1`. Revert the
bump afterwards and never publish these builds (the script refuses while any variable is set).

The test app shares the release bundle ID, so Sparkle writes its `SU*` keys into
`com.dappner.lightweight-excalidraw`: run `defaults delete com.dappner.lightweight-excalidraw`
after each run when it held nothing before. A relaunch after updating drops the
`LIGHTWEIGHT_EXCALIDRAW_CONFIG_DIR` given to `open --env`, so quit the updated app promptly.

1. Confirm a source install (`scripts/bundle.sh`) has no **Check for Updates…** item and no
   Updates section in Settings.
2. Start the older build. No Sparkle window appears. Choose **Lightweight Excalidraw → Check for
   Updates…**: Settings opens, shows the version and "Checking…", then "Version <new> is ready to
   install" with **Restart to Update**, and the update button appears at the right of the tab bar.
3. Edit a drawing, then click the tab bar's update button straight away. The app relaunches at the
   new version and the drawing contains the edit. Make one drawing unwritable and confirm the
   button keeps the app open with a notice instead.
4. Check again and confirm "up to date". From fresh copies of the older app, serve a modified
   appcast, then a modified ZIP. Each must report an error without replacing the app.
5. On an Intel Mac, confirm it reads `appcast-x86_64.xml`. Record versions and the saved drawing.
