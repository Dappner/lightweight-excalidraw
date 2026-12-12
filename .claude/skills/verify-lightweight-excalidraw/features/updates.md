# macOS updates

Use two isolated test builds with increasing bundle versions and the same test keypair.
Set SUFeedURL to a staging HTTPS endpoint before signing each build. Keep staging assets
off the public releases page. Generate a signed feed for the newer ZIP with the staging
download prefix. Test on Apple silicon and Intel.

1. Confirm a source install has no **Check for Updates…** item.
2. Start the older packaged build twice. Decline automatic checks, then choose
   **Lightweight Excalidraw → Check for Updates…** manually.
3. Confirm the newer version is offered. Edit a scratch drawing and let it autosave.
   Install the update, confirm the app relaunches at the new version, and reopen the drawing.
4. Check again and confirm the app reports it is current. Repeat with a modified feed
   and a modified ZIP separately. Each must fail verification without replacing the app.
5. Repeat with automatic checks enabled. Verify a daily interval and the correct feed
   for the installed architecture. Record versions, screenshots and saved drawing contents.
