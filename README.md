# Lightweight Excalidraw

A native viewer and editor for `.excalidraw` files, written in Rust. With a drawing open it uses
about 60 MB of RAM on macOS. No browser, no Electron.

I love Excalidraw, but didn't want to open Obsidian or a browser just to look at a drawing. This
opens `.excalidraw` files and Obsidian's `.excalidraw.md` notes directly, and saves them in place.

[Download for macOS](https://github.com/Dappner/lightweight-excalidraw/releases/latest) · [Build on macOS or Linux](#build-from-source) · [Contribute](CONTRIBUTING.md)

![The app with a flowchart open and one shape selected](docs/images/app.png)

## Features

- Renders like excalidraw.com: Rough.js strokes from each element's `seed`, fills, dashes,
  arrowheads, freedraw, frames, images, bundled fonts. Checked against Excalidraw's own export.
- Edits like excalidraw.com: select, move, resize, rotate, duplicate, copy/paste, undo, bound
  arrows, text, images (paste, drop, or `9`), groups, frames, layers, lock, element links, the
  right-click menu, style panel. Ported from Excalidraw's interaction code.
- Links on elements show Excalidraw's link icon; clicking it opens web and mail links in your
  browser (nothing else is ever handed to the system) or zooms to the element an `?element=`
  link names. SVG export makes linked elements clickable.
- Grid mode like excalidraw.com's (Cmd+' or the right-click menu): the same grid, kept in the
  file, with drawing, moving, resizing and line points snapping to it (press Cmd mid-drag to
  place freely).
- A dark canvas that follows the Appearance setting: Excalidraw's dark theme (its colour filter,
  with images kept in their own colours) and its dark islands. Files are not changed by it.
- Obsidian `.excalidraw.md` notes open and save in place; the Markdown around the drawing is kept.
- In-place autosave preserves unknown fields and detects conflicting edits from other apps.
- Tabs, PNG/SVG export, and an `exrender` CLI (`exrender in.excalidraw out.png|out.svg [--scale N] [--dark]`).
  Exports from the app are light, like Excalidraw's default; `--dark` is its "export with dark mode".

Not supported yet: alignment, flip, copy/paste styles, snapping to other elements, flowchart shortcuts, libraries,
collaboration, re-routing elbow arrows, Excalidraw's frame actions (wrap selection in frame, select
or remove all in frame), copying a link to an element (links to elements are followed, not made),
and the magic (AI) frame.

## Numbers

Intel Core i3-1220P, Linux (Wayland, Intel GPU), the `diagram.excalidraw` fixture in a 1872x980 px
window. Memory from `/proc/<pid>/smaps_rollup` while idle.

| Memory (Linux) | First frame (warm start) | Release binary |
| --- | --- | --- |
| 79 MB RSS, 39 MB private | about 50 ms | 16 MB |

Memory follows what is on screen, not what is in the file. The frame exists once, as the GPU
texture. An embedded image is held at the size it is drawn at and dropped when it is off the canvas;
a file's data is held once. An 11 MB drawing of twelve 1440x900 screenshots, fitted in the window,
takes 17 MB of heap (11 MB of it the file's own data) and its first frame 80 ms.

Settings → **Canvas rendering** takes effect immediately and is saved across launches.
It changes only the editor canvas. PNG and SVG exports use the same renderer in every mode.

| Preset | Behavior |
| --- | --- |
| Low memory | CPU drawing with a 16-point pan margin. Drops cached rasterized elements and offscreen decoded images when idle. |
| Balanced (default) | CPU drawing with a 96-point margin for small pans. Keeps up to 32 MiB of offscreen image pixels at rest. |
| Performance | Experimental GPU vector rendering with cached meshes. Uses more active memory and falls back to CPU for unsupported content. |

For renderer experiments, run `LWX_GPU_CANVAS=1 target/release/lightweight-excalidraw drawing.excalidraw`
after a release build. Vello rasterizes vector drawings directly into the canvas texture on a
compatible GPU. Pipeline startup and GPU scratch buffers add overhead, and the app releases the
scratch memory after about six idle seconds. The experimental canvas uses the CPU rasterizer for
incremental redraws during drags, drawings with visible images, an active grid or a translucent
background, and when the GPU backend is unavailable.

Use `LWX_GPU_CANVAS=retained` for Vello with cached path encoding, or
`LWX_GPU_CANVAS=direct` for the experimental GPU triangle cache. The latter uses
four-sample antialiasing and also falls back to CPU for clipped items or large targets.
Leave the variable unset to follow Settings. See the
[benchmark instructions and limitations](experiments/rune/README.md#direct-wgpu).

## Install

Install with [Homebrew](https://brew.sh) on Apple silicon or Intel:

```sh
brew install --cask dappner/tap/lightweight-excalidraw
```

For a manual install, open the [releases page](https://github.com/Dappner/lightweight-excalidraw/releases/latest) and
choose the `aarch64` ZIP for Apple silicon or `x86_64` for Intel. Unzip it and drag
**Lightweight Excalidraw** into Applications. Releases after 0.1.0 are signed with Developer ID and notarized by Apple.
Version 0.1.0 is ad-hoc signed; if macOS blocks its first launch, see [Apple’s guidance](https://support.apple.com/en-us/102445).

To upgrade from 0.1.0, quit the app and replace it in Applications. Later releases update
themselves with [Sparkle](https://sparkle-project.org/): they check daily and download a new
version in the background, then show an update button at the right of the tab bar. Click it to
restart into the new version, or it installs when you quit. Settings (⌘,) shows the version and
checks on request. Source builds do not include Sparkle and make no update requests.

**Edits autosave in place.** Try a copy of important drawings first.

### Build from source

Install Rust 1.90+ and Git. On macOS, install Xcode Command Line Tools. On Ubuntu,
install `build-essential pkg-config libxkbcommon-dev libwayland-dev` and a Vulkan driver.

```sh
git clone https://github.com/Dappner/lightweight-excalidraw
cd lightweight-excalidraw
scripts/install.sh
```

macOS: an ad-hoc signed app in `~/Applications`, registered for `.excalidraw`. Linux: installs under
`~/.local` (or `$LIGHTWEIGHT_EXCALIDRAW_PREFIX`) with a desktop entry and MIME types. To run from the
checkout: `cargo run --release --bin lightweight-excalidraw -- drawing.excalidraw`.

## Usage

Cmd on macOS, Ctrl elsewhere.

| Keys | Action |
| --- | --- |
| `V` `R` `D` `O` `A` `L` `P` `T` `E` (or `1`-`8`, `0`), `9`, `F`, `H` | Select, rectangle, diamond, ellipse, arrow, line, draw, text, eraser; image; frame; hand |
| Cmd+Z, Cmd+Shift+Z | Undo, redo |
| Cmd+C, Cmd+X, Cmd+V | Copy, cut, paste (Excalidraw's clipboard format, or text; Shift: text as one element) |
| Cmd+D, Delete | Duplicate, delete |
| Cmd+G, Cmd+Shift+G | Group, ungroup |
| Cmd+Shift+L | Lock or unlock the selection (right-click a locked element to unlock it) |
| Cmd+K | Add or edit the link of the selected element (Enter keeps it, Escape leaves it); with no single element selected, recent files |
| Cmd+' | Grid on or off (while on, Cmd while dragging places freely, and arrow keys move by a grid cell) |
| Right-click | Context menu: cut, copy, paste, group, layers, link, duplicate, lock, delete; on empty canvas paste, select all, unlock all, toggle grid |
| Double-click, Cmd+click | Select inside a group (double-click again for nested groups); rename a frame by double-clicking its name |
| Cmd+drag | Box-select from the press even on an element (inside a big shape, say); nothing is moved |
| Cmd+[, Cmd+] | Send backward, bring forward (with Shift: to back, to front) |
| Arrows, Space+drag | Nudge the selection (Shift: 5, or 1 in grid mode); pan |
| Cmd+=, Cmd+-, Cmd+0 | Zoom in, out, to fit |
| Cmd+N, Cmd+O | New drawing, open |
| Cmd+S, Cmd+Shift+S, Cmd+Shift+E | Save, Save As, export PNG/SVG |
| Cmd+W, Ctrl+Tab, Cmd+1-9 | Close tab, next tab, go to tab |
| Cmd+, | Settings |

- Files open in tabs; drop them on the window. With no tabs, a start screen lists recent drawings.
- Edits autosave. Changes made on disk by other programs reload.
- New Drawing starts a draft in the drafts folder; Save names it and moves it out. Save As
  continues in the new file.
- Settings: window size, reopen tabs, drafts folder, appearance (System, Light or Dark: the app,
  the canvas and the thumbnails), Excalidraw's ellipse end hooks.
- `.excalidraw.md` files save in place, keeping the Markdown around the drawing.

![The start screen: a grid of recent drawings with thumbnails](docs/images/start.png)

## Development

```sh
cargo fmt --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
```

For user-visible changes, use the [verification skill](.claude/skills/verify-lightweight-excalidraw/SKILL.md) to exercise the native editor or CLI.

Excalidraw's TypeScript source is the spec. Reference renders in `tests/reference/` are committed;
[`tools/reference`](tools/reference/README.md) regenerates and compares them (pnpm). Crate layout and
conventions: [`AGENTS.md`](AGENTS.md).

See [Contributing](CONTRIBUTING.md) for setup and testing. Please [report vulnerabilities privately](SECURITY.md).

## License

MIT, see [LICENSE](LICENSE). Parts are ports of Excalidraw, Rough.js and related MIT projects; fonts
carry their own licenses ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md),
[assets/fonts/LICENSES.md](assets/fonts/LICENSES.md)). Not affiliated with or endorsed by Excalidraw.
