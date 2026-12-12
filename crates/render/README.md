# excalidraw-render

Parses `.excalidraw` (and Obsidian `.excalidraw.md`) files and renders them the way excalidraw.com
does: same Rough.js wobble for the same `seed`, same fonts, same text placement.

```
file --load--> Scene --DisplayList::build--> styled paths per element --+--> render()         (tiny-skia)
                                                                        +--> render_to_svg()  (self-contained SVG)
```

Public API (`src/lib.rs`): `load`, `load_str`, `Scene::bounds`, `Scene::background`, `render`,
`render_to_pixmap`, `render_to_svg`, `ExportOptions`. The geometry is built once per `Scene`
(cached) and `render` only rasterises what intersects the pixmap, so the viewer can call it every
frame.

## Editing support

- Geometry is cached **per element** (id + `version` + `versionNonce` + geometry) in a cache shared by
  all clones of a `Scene`, so editing one element rebuilds only that element.
- `Renderer` (`src/renderer.rs`) remembers the last frame drawn into a pixmap and redraws only the
  rectangle covering the changed items (sub-millisecond for a dragged shape instead of a full
  viewport raster). `Renderer::patch` hands out just those pixels, for a caller that keeps no
  pixmap between frames (the app: its only copy of a frame is the GPU texture).
- Large canvas draws split the destination into up to six horizontal tiles. Each worker walks its
  visible items in paint order and writes directly into disjoint rows. Small draws stay serial.
  Label masks cover only their item, and children crossing the same frame edge share clip
  coverage within a tile. Local raster coordinates can change antialiasing at edges, so PNG
  exports continue to use one serial pass.
- On consecutive draws at the same scale and subpixel offset, the renderer reuses rasterized
  coverage for eligible opaque text and shapes. The cache charges up to 4 MiB per renderer,
  reduced to 1 MiB by `trim_cache` when the worker rests. `clear_cache` drops it on a document
  switch. Zooming, translucent paint, clipping and large paths use the direct rasterizer.
- Embedded images are decoded when they are drawn, at the size they are drawn at (`ImageSource`,
  `src/image.rs`): a mip of the file, so a 1440 px screenshot shown 300 px wide costs a sixteenth of
  its pixels, and it is drawn from an average of the pixels it covers, like a browser does. The
  pixels are a process-wide cache (`image_cache`): the caller says when a frame starts and when the
  view is at rest, and images off the canvas are dropped beyond a budget. A file's data is the
  scene's `dataURL` text (`Arc<str>`), shared by everything that draws it and never copied; images
  a frame needs and doesn't have are decoded side by side.
- `Scene::hidden` (a text element while its editor is open) and `Scene::faded` (eraser preview) are
  render-only overlays, not part of the file. `linear_geometry` exposes a line's hand-drawn curve for
  hit testing; `text::font_bytes` gives GUIs the TTF of each font family.

## Source of truth

Everything is ported from Excalidraw's TypeScript, not guessed:

| Here | Excalidraw |
| --- | --- |
| `rough/` | Rough.js 4.6.4 (`renderer`, `generator`, fillers) plus `points-on-curve` 0.2.0, `points-on-path`, `path-data-parser`, `hachure-fill` |
| `shape.rs` | `generateRoughOptions`, `_generateElementShape`, `getCornerRadius`, `adjustRoughness`, `getElementBounds` |
| `linear.rs`, `arrow.rs` | line/arrow shapes, `getArrowheadPoints`, `getArrowheadShapes`, `generateElbowArrowShape` (0.18.1) |
| `freedraw.rs` | perfect-freehand 1.2.0 `getStroke` with Excalidraw's options, `getSvgPathFromStroke` |
| `text.rs` | `FONT_METADATA` metrics, `getVerticalOffset`, the SVG scene's line placement |
| `display.rs` | `renderSceneToSvg` ordering: bound labels right after their container, frame clips and labels, root-element bounds |

Where the checked-out `master` and the published `@excalidraw/excalidraw` 0.18.1 differ, the port
follows **0.18.1**, because that is what `tools/reference` renders with (arrowhead sizing and the
`cardinality_*` markers are the main differences; `cardinality_one`, `_many` and `_one_or_many` are
mapped to their 0.18.1 `crowfoot_*` equivalents).

### Why not `roughr`

`roughr` / `rough_tiny_skia` are Rust ports of Rough.js, but they draw from a `rand::StdRng`
seeded with a `u64`, so a given Excalidraw `seed` does not produce the same wobble (the whole point
of this renderer), and `roughr` has no `fillShapeRoughnessGain`, which Rough.js 4.6.4 uses for solid
fills of curves and paths. Rough.js' own generator (`Math.imul(48271, seed)`) is small, so it is ported
directly and unit-tested against captured output (below).

## Tests

- `rough/tests.rs`: 32 shapes (every fill style, rounded paths, ellipses, curves, dashes, roughness
  0/1/2, large seeds) compared op by op with the real Rough.js. Regenerate with
  `cd crates/render/tools/rough-reference && pnpm install && pnpm run generate`.
- `freedraw.rs`: 10 strokes compared point by point with the real perfect-freehand
  (`pnpm run generate:freehand`).
- `obsidian.rs`: `.excalidraw.md` with a payload produced by the npm `lz-string`
  (`pnpm run generate:obsidian`) and a plain `json` block.
- `tests/fixtures.rs`: every fixture renders at exactly the size of Excalidraw's reference export,
  SVG export is well formed, renders are deterministic, degenerate elements do not panic.

For pixel-level checks use `scripts/compare.sh` (side-by-side PNGs in `out/compare/`).

## Synthetic fixtures

`tests/fixtures/synthetic/*.excalidraw` exercise every renderer feature: all fill styles,
diamonds, roundness, arrowheads, elbow and curved arrows, labelled arrows, all font families,
bound text, freedraw, images, frames, and a busy flowchart (`diagram`) for benchmarks. They come from
`crates/render/tools/synthetic/gen_synth.py` (fixed seeds, reproducible); references are rendered
with `scripts/reference.sh synthetic/<name>`.

## Fonts

`assets/fonts/*.ttf` (see `LICENSES.md` there), embedded with `include_bytes!`, shaped with
rustybuzz (kerning and ligatures on), drawn as outlines. Characters missing from the element's
font fall back to Liberation Sans, then to monochrome Noto Sans Symbols 2 / Noto Sans Math subsets.

## Known differences from excalidraw.com

- **Text positions in `tests/reference/*.png`.** The reference PNGs are made by drawing the SVG as
  an `<img>` onto a canvas; Chromium lays text out with rounded advances there, so strings drift up to
  about 1.5 scene units from the real layout. Our advances equal Chromium's DOM layout (checked with
  `getStartPositionOfChar`). Against a DOM rasterisation of the same SVG the mismatch is ~0.1% instead
  of ~0.4%.
- **Emoji and CJK.** No colour emoji font and no CJK fallback (Excalidraw uses Xiaolai). Missing
  characters leave a gap. Symbol glyphs such as `⏮ ▶ ⟳` come from the Noto subsets in monochrome;
  browsers use system (often colour) fonts.
- **Frames and rounded images.** Clipping to frames and the rounded image clip are implemented the way
  the live canvas does it. The 0.18.1 *SVG export* has a bug (`setAttributeNS` produces `ns1:clip-path`)
  that disables both, so `synthetic/frames` and `synthetic/images` differ from the reference there.
- **Labels on curved arrows** are placed at the chord midpoint, not at the curve's midpoint, and the
  cut-out behind a label is not rotated with a rotated arrow.
- Not drawn: embeddables/iframes. Images other than PNG and JPEG (SVG, WebP, GIF) show a grey
  placeholder.
- Seed `0` makes Rough.js use `Math.random()`; here it uses a fixed pseudo-random sequence.
- Fonts: Helvetica (id 2) is a system font in browsers; Liberation Sans stands in.
