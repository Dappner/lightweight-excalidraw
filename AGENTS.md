# lightweight-excalidraw

A small, fast, **read-only** native viewer for `.excalidraw` files, targeting macOS (it also builds
and runs on Linux, where development happens). Sibling project and style reference:
`~/Coding/Projects/lightweight-pdf-viewer` (eframe/egui, `scripts/bundle.sh`, config + recent files).

## Layout

- `crates/render` (`excalidraw-render`): file parsing and rendering. Portable, no GUI. Public API in
  `src/lib.rs` is the contract the app and CLI code against: `load`, `load_str`, `Scene::bounds`,
  `render(scene, pixmap, transform)`, `render_to_pixmap`, `render_to_svg`. Extend it; don't break it
  without updating callers.
- `crates/exrender`: CLI, `exrender in.excalidraw out.png|out.svg [--scale N]`.
- `app` (`lightweight-excalidraw`): the viewer window.
- `tools/reference`: pnpm + Playwright script that renders fixtures with the real
  `@excalidraw/excalidraw` (`exportToSvg`) in headless Chromium, and the compare tool.
- `tests/fixtures/*.excalidraw`: real drawings from the user. `tests/reference/`: generated
  reference SVG/PNG from excalidraw.com's renderer (committed so Rust work doesn't need Node).

## Goal and fidelity bar

Render the way excalidraw.com does. Not pixel-identical, but "pretty close", especially the
hand-drawn style: same Rough.js wobble (driven by each element's `seed`), same stroke widths, same
fonts (Excalifont = fontFamily 5, etc.), same text placement, same rounded corners and dashes.
Excalidraw's TypeScript source is the spec: copy its constants and algorithms rather than guessing.

## Sprint 1 (current): rendering + a viewer that installs

1. Reference pipeline + compare tool (tools/reference).
2. Renderer: rectangle, ellipse, diamond, line, arrow, text, freedraw; solid/hachure/cross-hatch
   fills; roundness; dashed/dotted; opacity; angle. The fixtures only need rectangle, ellipse, line,
   text, solid fill, dashed, roundness, Excalifont, so those come first.
3. Viewer: open a file (CLI arg, file dialog, drag-drop), pan/zoom, reload on change, start screen
   listing recent files, export PNG/SVG. Prefs and recents in a dotfile config.
4. `scripts/install.sh`: macOS builds `Lightweight Excalidraw.app` into ~/Applications; Linux installs
   to ~/.local with a desktop entry.

Out of scope: any editing.

## Conventions

- Rust: `cargo build/test/clippy --workspace` always (never `-p`; stale feature mixes bloat
  target/). No ad-hoc RUSTFLAGS. `cargo fmt` (rustfmt.toml: width 120).
- JS: pnpm only, never npm/npx.
- Pin exact dependency versions you've verified exist.
- No backwards compatibility shims; there are no deployed versions.
- Long-running scripts print progress about every 10 s.
- Never kill processes by name pattern; only PIDs you spawned.
- Commit on your branch with clear messages. Remote: github.com/Dappner/lightweight-excalidraw (private); push only when asked.
