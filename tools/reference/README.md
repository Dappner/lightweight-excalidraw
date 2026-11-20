# tools/reference

Reference renders from the real excalidraw.com renderer, plus a tool that compares our Rust renderer
against them. The renderer work uses the committed output in `tests/reference/`, so day to day you
only need `scripts/compare.sh`. Node is needed only to regenerate references.

| | |
| --- | --- |
| `@excalidraw/excalidraw` | **0.18.1** (latest stable on npm, dist-tag `latest`), React 18.3.1 |
| Rough.js used by it | roughjs 4.6.4 (pinned by `@excalidraw/excalidraw` 0.18.1), perfect-freehand 1.2.0 |
| Browser | headless Chromium via `playwright-core` 1.65.1 (falls back to `/usr/bin/chromium`) |
| Bundler | esbuild 0.28.2 |
| Image diff | pixelmatch 7.0.0, pngjs 7.0.0 |

pnpm only (never npm/npx). First run: `pnpm install` is done automatically by the scripts if
`node_modules` is missing.

## Reference renders: `scripts/reference.sh [fixture...]`

Renders every `tests/fixtures/**/*.excalidraw` (or just the named fixtures, e.g. `synthetic/diagram`) and writes, mirroring the fixture path:

- `tests/reference/<name>.svg`: the output of `exportToSvg` at scale 1, fonts embedded as
  `data:font/woff2` `@font-face` rules (subsetted to the characters used). This is the *actual*
  Excalidraw SVG export, so it is also the ground truth for path data, text placement and dashes.
- `tests/reference/<name>.png`: that SVG rasterized in Chromium at device scale 2, canvas size exactly
  `ceil(svgWidth*2) x ceil(svgHeight*2)`, which is what `exrender --scale 2` produces.

Settings (see `src/page.js`): `exportPadding: 10`, `exportBackground: true` with the file's
`viewBackgroundColor`, light theme, `exportScale: 1` (the default is `devicePixelRatio`, which would
bake the DPR into the SVG's width/height), no embedded scene, `skipInliningFonts: false`.

How it works (`src/reference.mjs`): esbuild bundles `src/page.js` (which exposes `renderSvg` and
`rasterize` on `window`), a tiny local HTTP server serves the bundle and Excalidraw's `dist/prod`
assets (`EXCALIDRAW_ASSET_PATH=/assets/`, so fonts and the font-subset worker/wasm load locally, no CDN),
Playwright drives Chromium, and each fixture is rendered after `document.fonts.ready`. The script
warns (and exits 1) if the SVG has no inlined `@font-face`. Output is deterministic: regenerating
without changing fixtures produces no git diff.

Run it again whenever fixtures change or you add synthetic fixtures under `tests/fixtures/synthetic/`,
and commit the results.

## Compare: `scripts/compare.sh [--skip-render] [--strict] [fixture...]`

Runs, per fixture,
`cargo run --release --bin exrender -- tests/fixtures/<name>.excalidraw out/compare/<name>.ours.png --scale 2`
(after one `cargo build --release --bin exrender`), then writes into `out/compare/` (gitignored):

- `<name>.side.png`: **reference | ours | diff heat map**, labelled, separated by grey gaps. The
  heat map is the blurred absolute difference (white = same, orange = some difference, dark red = large).
  Magenta marks area that exists in only one of the two images.
- `<name>.diff.png`: raw pixelmatch diff (red = mismatching pixels).
- `<name>.ours.png`: our render.
- `scores.txt` (appended, with timestamp and git rev), `scores.json` (latest run).

Scores (both lower is better, 0 = identical):

- **mismatch**: pixelmatch (threshold 0.1) mismatching pixels as a % of the canvas.
  Harsh for hand-drawn output, since a 1 px offset of a wobbly line counts as mismatch. Good for
  watching trends.
- **tolerant**: mean absolute RGB difference (0-100 %) after a ~3 px blur (3 box passes, radius 3 at
  output scale) so near misses are forgiven but missing or misplaced shapes, text and fills are not.
  This is the number to optimise.

**Size mismatch.** If the images differ in size the tool prints a `SIZE MISMATCH` line with the
width/height delta in pixels and scene units (output px / 2), because that usually means wrong
bounds or padding (the reference size is the union of the element bounds plus 10 units of padding on each side). Both images are placed top-left on a union canvas; the missing area
is magenta and counts as fully different, so the scores are not meaningful until sizes match. With
`--strict` the script exits with status 3 on any size mismatch. Other failures (exrender error, missing
reference PNG) exit 1.

**Tolerances.** The `tiles` column is the regression metric shared with `crates/render/tests/fixtures.rs`:
the number of 8 x 8 px tiles whose mean colour (over white) differs from the reference's by more than
32 levels. Each fixture's reviewed maximum is in `tests/reference/tolerances.json`; a fixture over it
(or without an entry) prints `OVER TOLERANCE` / `NO TOLERANCE`, and with `--strict` the script exits
with status 4. `cargo test` enforces the same numbers. When a change is meant to move pixels, look at
the side-by-side images, then update `measured` and `max` (measured + max(2, 15 %)).

`--skip-render` reuses the existing `out/compare/<name>.ours.png` (handy to re-score or tweak the
tool). Long steps print a heartbeat roughly every 10 s.

## What the Excalidraw SVG export does for text

(From `renderElementToSvg` in `@excalidraw/excalidraw` 0.18.1, confirmed against the fixture SVGs.)
Each text element becomes `<g transform="translate(x-minX+10, y-minY+10) rotate(angleDeg cx cy)">`
(cx, cy = width/2, height/2) containing one `<text>` per line (split on `\n`, no re-wrapping):

```
<text x="{0|w/2|w}" y="{i*lineHeightPx + verticalOffset}"
      font-family="Excalifont, Xiaolai, Segoe UI Emoji" font-size="{fontSize}px" fill="{strokeColor}"
      text-anchor="{start|middle|end}" style="white-space: pre;" direction="ltr"
      dominant-baseline="alphabetic">line</text>
```

- `x` = 0 for left, `width/2` for center, `width` for right. `text-anchor` start/middle/end to match
  (and `end` for RTL text).
- `lineHeightPx = fontSize * lineHeight` (lineHeight 1.25 for all fixtures).
- `verticalOffset` (the first line's baseline y inside the element box):
  `fs = fontSize/unitsPerEm; lineGap = (lineHeightPx - fs*ascender + fs*descender) / 2; offset = fs*ascender + lineGap`
  with `descender` negative. Note this Excalidraw formula subtracts the *absolute* descender in the
  gap, which is what the numbers below show; copy it as is. For Excalifont (unitsPerEm 1000,
  ascender 886, descender -374) and lineHeight 1.25 that is **0.881 x fontSize**:
  16px -> 14.096, 18px -> 15.858, 20px -> 17.62, 24px -> 21.144, 28px -> 24.668.
- `dominant-baseline="alphabetic"`: `y` is the baseline. Subsequent lines add `lineHeightPx`
  (16px lines at y = 14.096, 34.096, 54.096).
- Font stack is `Excalifont, Xiaolai, Segoe UI Emoji`: glyphs missing from Excalifont (the
  fixtures use symbols such as `▾ ⏮ ▶ → ·`) fall back to Xiaolai, then the system emoji font. Font metrics per
  family are in `FONT_METADATA` (Excalifont 886/-374, Nunito 1011/-353 lh 1.35, Lilita One 923/-220 lh 1.15,
  Comic Shanns 750/-250, Virgil 886/-374, Cascadia 1900/-480 per 2048, Liberation Sans 1854/-434 per 2048,
  Helvetica 1577/-471 per 2048).
- The SVG exporter skips text with a `containerId` that exists in the scene and draws it as part of
  the container (the fixtures have no bound text, so no example here). The exact placement for bound text
  is in Excalidraw's source, `ExcalidrawElement` text container code, not in these references.

Other structure worth knowing: shapes are `<g stroke-linecap="round" transform="translate(..) rotate(..)">`
with one `<path>` for the fill (`stroke="none"`) and one for the rough stroke (multi-stroke: two
passes per segment, so every edge appears twice with different wobble); dashed
lines use `stroke-width="2.5"` for an element with strokeWidth 2 (Excalidraw adds 0.5 for dashed/dotted) and
`stroke-dasharray="8 9"` or `"8 10"` (varies by line; Rough.js dash gap tweaks).
The whole drawing sits on `<rect width height fill=viewBackgroundColor>`; the svg
`viewBox` is `0 0 W H` with W = bounds width + 2 x 10 padding.
