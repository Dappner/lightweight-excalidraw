# lightweight-excalidraw

A small, fast native viewer and editor for `.excalidraw` files, targeting macOS (it also builds
and runs on Linux, where development happens). Sibling project and style reference:
`~/Coding/Projects/lightweight-pdf-viewer` (eframe/egui, `scripts/bundle.sh`, config + recent files).

## Layout

- `crates/render` (`excalidraw-render`): file parsing and rendering. Portable, no GUI. Public API in
  `src/lib.rs` is the contract the app and CLI code against: `load`, `load_str`, `Scene::bounds`,
  `render(scene, pixmap, transform)`, `render_to_pixmap`, `render_to_svg`. Extend it; don't break it
  without updating callers.
- `crates/exrender`: CLI, `exrender in.excalidraw out.png|out.svg [--scale N]`.
- `crates/edit` (`excalidraw-edit`, sprint 2): editable document (lossless round-trip), hit testing,
  transforms, bindings, undo, save. Portable, no GUI.
- `app` (`lightweight-excalidraw`): the viewer/editor window.
- `tools/reference`: pnpm + Playwright script that renders fixtures with the real
  `@excalidraw/excalidraw` (`exportToSvg`) in headless Chromium, and the compare tool.
- `tests/fixtures/*.excalidraw`: real drawings from the user. `tests/reference/`: generated
  reference SVG/PNG from excalidraw.com's renderer (committed so Rust work doesn't need Node).

## Goal and fidelity bar

Render the way excalidraw.com does. Not pixel-identical, but "pretty close", especially the
hand-drawn style: same Rough.js wobble (driven by each element's `seed`), same stroke widths, same
fonts (Excalifont = fontFamily 5, etc.), same text placement, same rounded corners and dashes.
Excalidraw's TypeScript source is the spec: copy its constants and algorithms rather than guessing.

## Sprint 1 (done): rendering + a viewer that installs

Reference pipeline and compare tool, a renderer that matches excalidraw.com closely (Rough.js port,
text, arrows, freedraw, fills, frames), the viewer, and `scripts/install.sh`. See
docs/sprint1-handoff.md.

## Sprint 2 (current): editing

Select and manipulate (hover cursors, selection box and handles, move, resize, rotate, delete,
duplicate, undo/redo), the Excalidraw toolbar for creating shapes, text editing, and autosave to the
same file without losing anything Excalidraw or Obsidian wrote. Editing must feel like
excalidraw.com: port its interaction code (transformElements, binding, hit testing) rather than
inventing behaviour. See docs/sprint2-handoff.md.

Also the style panel and bottom bar (Brief F). Out of scope for now: copy/paste, grouping, alignment, flowchart shortcuts, libraries,
collaboration.

## Conventions

- Rust: `cargo build/test/clippy --workspace` always (never `-p`; stale feature mixes bloat
  target/). No ad-hoc RUSTFLAGS. `cargo fmt` (rustfmt.toml: width 120).
- UI consistency: build screens from the components in `app/src/ui/` (`chrome` for the app's own
  surfaces, following the system theme; `island` for the canvas islands, always Excalidraw-light)
  and its tokens (radii, control height, text sizes, `semibold`). Don't hand-draw buttons, fields,
  checkboxes or dialog frames in a screen, or hard-code radii; add or extend a component instead.
- JS: pnpm only, never npm/npx.
- Pin exact dependency versions you've verified exist.
- No backwards compatibility shims; there are no deployed versions.
- Long-running scripts print progress about every 10 s.
- Never kill processes by name pattern; only PIDs you spawned.
- Commit on your branch with clear messages. Remote: github.com/Dappner/lightweight-excalidraw (private); push only when asked.
