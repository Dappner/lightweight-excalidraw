---
name: verify-lightweight-excalidraw
description: Drive the Lightweight Excalidraw native desktop editor and exrender CLI to verify drawing, history, autosave and export changes with screenshots and saved files.
---

## Launch

From the checkout root on Linux, run the following. The helper needs Bash, Python 3, Xvfb with xvfb-run and xauth, ImageMagick import, and a working wgpu backend.

```sh
cargo build --workspace
skill=.claude/skills/verify-lightweight-excalidraw
"$skill/drive"
```

The helper opens a scratch drawing with the debug binary on a private X display and points LIGHTWEIGHT_EXCALIDRAW_CONFIG_DIR at a fresh profile. Each invocation owns its display, drawing and profile. The first SHOT marker in app.log means the real window is processing frames. The input script ends with quit.

## Doctor

During a run, check the printed evidence directory's app.log for the expected SHOT line. At every capture the helper also reads /proc/$pid/exe and compares it with this checkout's Cargo binary. If readiness fails, inspect app.log for renderer startup errors or rejected input commands.

## Drive

Use the [feature map](features/README.md). To change the scenario, copy draw.input and edit the copy, then run the following from the checkout root.

```sh
"$skill/drive" out/scenario.input tests/fixtures/synthetic/shapes.excalidraw
```

Omit the fixture argument to start with an empty drawing. The helper accepts plain Excalidraw JSON. Autopilot feeds pointer and keyboard events into egui; move and drag use scene coordinates. Use one command per line, unique filename-safe shot labels and a final quit. Allow a frame to settle before each shot. See app/src/autopilot.rs for the grammar. It supports primary-button input. Native file choosers and secondary clicks need a separate desktop input driver.

## Evidence

Keep the action script, app.log, before/after PNGs and both drawing files in the printed out/verify/run-* directory. Inspect the screenshots and compare saved JSON for the intended change. The default run asserts one live rectangle of the requested size. Custom runs need their own assertions. Use actual UI inputs or CLI arguments and check outputs on disk. If a future scenario uses a mock, limit it to an existing external boundary. Verify any claimed dry-run side effects directly.

## Cleanup

quit closes the window. On failure the helper terminates its captured child PID. xvfb-run tears down its display and the helper removes the scratch profile and working drawing. The evidence directory survives.

## Helpers

`"$skill/drive"` executes draw.input and checks its result. `"$skill/drive" out/scenario.input` executes a custom scenario against a fresh blank drawing.
