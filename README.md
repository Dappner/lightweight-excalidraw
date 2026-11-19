# Lightweight Excalidraw

A small, fast, native viewer and editor for `.excalidraw` files, written in Rust.

Excalidraw's hand-drawn look is lovely, but opening a drawing usually means a browser tab or an
Electron app (Obsidian, VS Code) that takes seconds to start. This app opens a file instantly,
draws it the way excalidraw.com does, and saves your edits back to the same file without dropping
anything Excalidraw or Obsidian wrote.

![A flowchart rendered by exrender](docs/images/diagram.png)

*Rendered by `exrender` from `tests/fixtures/synthetic/diagram.excalidraw`.*

## Features

- **Looks like excalidraw.com.** The Rough.js wobble (driven by each element's `seed`), stroke widths,
  dashes, rounded corners, fills, arrowheads, freedraw, frames, images and the bundled fonts
  (Excalifont, Virgil, Nunito, Lilita One, Comic Shanns, Cascadia, Liberation Sans). Renders are
  checked against the real `@excalidraw/excalidraw` export.
- **Edits like excalidraw.com.** Select, move, resize, rotate, duplicate, delete, undo/redo, bound
  arrows, text editing, the shape toolbar and the style panel, ported from Excalidraw's own
  interaction code.
- **Lossless saves.** Autosaves to the same file and keeps unknown fields, key order and metadata,
  so the file still opens cleanly in Excalidraw and Obsidian.
- **Obsidian drawings.** Opens and saves `.excalidraw.md` files from the Obsidian Excalidraw plugin,
  including compressed ones.
- **Native and light.** No web view. egui + wgpu, tiny-skia for rasterising, redraws only the part
  of the canvas that changed while you drag.

## Install

You need a Rust toolchain (1.90 or newer).

```sh
git clone https://github.com/Dappner/lightweight-excalidraw
cd lightweight-excalidraw
scripts/install.sh
```

- **macOS** builds `Lightweight Excalidraw.app` into `~/Applications` and registers it for
  `.excalidraw` files, so you can double-click a drawing in Finder. The app is ad-hoc signed, not
  notarised: you built it locally, so Gatekeeper does not complain.
- **Linux** installs the binary to `~/.local/bin` (or `$LIGHTWEIGHT_EXCALIDRAW_PREFIX`) with a desktop
  entry, an icon and MIME types for `.excalidraw` and `.excalidraw.md`.

To just run it from the checkout:

```sh
cargo run --release --bin lightweight-excalidraw -- path/to/drawing.excalidraw
```

## Command-line rendering

`exrender` turns a drawing into a PNG or a self-contained SVG, with no window:

```sh
cargo run --release --bin exrender -- drawing.excalidraw out.png --scale 2
cargo run --release --bin exrender -- drawing.excalidraw out.svg
```

## Layout

| Path | What it is |
| --- | --- |
| [`crates/render`](crates/render) | `excalidraw-render`: parsing and rendering (PNG via tiny-skia, SVG). No GUI. |
| [`crates/edit`](crates/edit) | `excalidraw-edit`: the editable document: lossless load/save, hit testing, transforms, bindings, undo. No GUI. |
| [`crates/exrender`](crates/exrender) | The `exrender` CLI. |
| [`app`](app) | The viewer/editor window (eframe/egui). |
| [`tools/reference`](tools/reference) | Renders the fixtures with the real Excalidraw in headless Chromium, and the compare tool. |
| `tests/fixtures`, `tests/reference` | Test drawings and Excalidraw's own renders of them. |

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt
```

Excalidraw's TypeScript source is the spec: behaviour and constants are ported from it rather than
guessed. The reference renders in `tests/reference/` are committed, so Rust work needs no Node. To
regenerate them, or compare our output pixel by pixel, see [`tools/reference`](tools/reference/README.md)
(pnpm + Playwright). Project conventions are in [`AGENTS.md`](AGENTS.md).

## Status

Viewing and core editing work. Not yet supported: copy/paste, grouping, alignment, libraries and
collaboration.

## License

MIT, see [LICENSE](LICENSE). Parts of the code are ports of Excalidraw, Rough.js and related MIT
projects, and the bundled fonts carry their own licenses; see
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [assets/fonts/LICENSES.md](assets/fonts/LICENSES.md).

This is an independent project, not affiliated with or endorsed by Excalidraw.
