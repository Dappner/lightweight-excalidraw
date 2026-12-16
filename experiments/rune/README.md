# Rune canvas experiment

This separate Cargo workspace pins [Rune](https://github.com/anomalyco/rune/tree/c3f06a50a57bc0b7cd6edc7335913e764c13f573)
and its patched graphics stack. The shipping editor, renderer and CLI retain their usual dependencies.
The experimental app uses the existing document, undo history, hit tests, Rough.js geometry and
glyph outlines. Rune handles the native window, events, shape tessellation and CPU painting. A custom Rune compositor draws the GPU canvas.

From the repository root, use a scratch copy of a vector file.

```sh
mkdir -p out
cp tests/fixtures/synthetic/diagram.excalidraw out/try.excalidraw
cargo run --release --locked --manifest-path experiments/rune/Cargo.toml -- out/try.excalidraw
```

Add `--cpu` before the path to open a software-painted window. Rune can still request a GPU
if a window needs unsupported effects. For a strictly CPU-only benchmark, use the command
below. It starts no GPU device and fails if a frame requires GPU features.

```sh
cargo run --release --locked --manifest-path experiments/rune/Cargo.toml -- --bench-cpu
```

Press R, D, O, A, L or P and drag once to draw a rectangle, diamond, ellipse, arrow,
line or freehand stroke. V or Escape clears the tool. Drag an element to move it, or empty
space to pan. Use + and − to zoom and 0 to fit. Ctrl+Z undoes and Ctrl+Shift+Z redoes.
Use Cmd on macOS. **Ctrl+S or Cmd+S writes to the input file.** Closing discards unsaved
edits without a prompt. Save errors go to stderr.

This is a canvas prototype with keyboard controls. It has no toolbars, selection handles,
text editing, autosave or dark theme. It rejects images and frames. Arrow lines can show
through their labels because the port omits the cutout under the text.

## What changed since 161207a

* Both Rune paths keep triangulated fills, including glyph outlines, for one viewport with a
  half-screen margin on every side. Edits, moving outside the margin or scaling outside
  0.67–1.5 times the cached zoom rebuild that geometry.
* Large, unrotated solid rectangles (area at least 100,000 square scene units) use one rounded
  box for the fill. This reduces repeated shading of overlapping triangle bounds. The seeded
  outline stays unchanged, but the smooth fill edge can differ from the original sketch.
* The GPU compositor retains Rune instances in a vertex buffer and updates a 32-byte camera
  uniform for ordinary pans and zooms. The shader adapts Rune’s MIT-licensed coverage routines
  (see RUNE-LICENSE). Linux uses precompiled SPIR-V. The Mac path requests Metal WGSL compilation.

## Reproduce on Linux or macOS

With an idle hardware GPU, Rust and Python 3, run from the repository root.

```sh
cargo test --workspace
cargo test --workspace --release --locked --manifest-path experiments/rune/Cargo.toml
experiments/rune/compare.sh
```

The script builds both release workspaces before timing. Check the logged adapter names and
backend on each run. On Mac verify Metal on both GPU paths. Compare machines separately.
The three rounds write logs and fitted PNGs for tiny-skia, Rune GPU and Rune CPU to `out/rune`.
Inspect the PNGs for missing strokes, text, transparency and fill holes before interpreting timings.

Each case changes the zoom about the viewport centre from fit to 119% of fit in 1% steps,
repeating the cycle. The logical viewport is 1440 × 900 points at 1× and 2×.
Five warm-up frames precede 60 measured frames. The summary reports the median across runs
of each run's median and nearest-rank 95th percentile, in milliseconds. Lower is faster.

* CPU uses the editor's tiny-skia worker with a fresh full redraw, ending at the pixel buffer.
* GPU uses the existing Vello worker, including path encoding, texture allocation and the GPU wait.
  CPU and Vello alternate order per frame.
* RuneCPU and RuneGPU each run in a separate process. Both include the Rune runtime frame and view update.
  The measured zoom cycle reuses geometry after warm-up. The second timer covers painting after preparation.
* RuneGPU includes submission and GPU completion on a reused offscreen texture.
* RuneCPU uses Rune’s desktop thread count (available parallelism capped at 12), a reused
  BGRA buffer and `CpuPainter::forget` to force all tiles to repaint on each zoom.
  PNG capture, readback and BGRA conversion are outside timing.

After each case, a separate jump to 160% of fit forces a geometry rebuild. This frame is
logged separately and excluded from the 60-frame distribution.

These measurements omit file loading, pipeline startup, presentation, display refresh, the CPU
texture upload and editor chrome. They compare the cost of producing a full canvas during zoom.
Dragging an element in the existing editor uses incremental CPU patches, a different workload.

## Linux results

Measured on devbox, Core i3-1220P, Intel integrated graphics (ADL GT2), Vulkan,
Mesa 26.2.5, rustc 1.99.1. The editor baseline was 369598e. Each cell gives median / p95
milliseconds across three rounds as described above.

| Drawing | Scale | tiny-skia | Vello | Rune CPU | Rune GPU |
| --- | --- | ---: | ---: | ---: | ---: |
| Diagram | 1x | 8.75 / 10.38 | 5.90 / 7.02 | 11.76 / 12.30 | 6.03 / 6.33 |
| Diagram | 2x | 16.02 / 17.67 | 27.21 / 30.64 | 17.88 / 18.86 | 7.23 / 7.62 |
| Freedraw | 1x | 1.19 / 1.49 | 2.86 / 3.04 | 1.70 / 2.10 | 0.81 / 0.96 |
| Freedraw | 2x | 4.96 / 5.60 | 14.17 / 16.97 | 3.92 / 4.11 | 1.71 / 1.86 |
| Shapes | 1x | 6.88 / 7.58 | 5.29 / 5.58 | 6.17 / 6.51 | 1.66 / 1.72 |
| Shapes | 2x | 14.66 / 15.53 | 18.96 / 21.27 | 9.27 / 9.84 | 2.53 / 2.68 |
| Text | 1x | 3.60 / 4.21 | 6.21 / 6.49 | 6.31 / 6.96 | 2.34 / 2.71 |
| Text | 2x | 8.12 / 8.92 | 18.16 / 20.83 | 8.03 / 8.73 | 2.84 / 3.38 |

Rune GPU beat tiny-skia on all eight warm zoom cases and was fastest overall in seven.
Vello led on the 1× diagram. Compared with the earlier Rune GPU prototype at 161207a,
the 2× diagram fell from 155.15 to 7.23 ms. Median preparation fell from about 23 to
0.91 ms and drawing plus waiting fell from about 133 to 6.37 ms. The changes were
measured together, so the results do not isolate each optimization’s contribution.

The 2× diagram jump to 160% took 41.92 ms on Rune GPU (median of three rebuilds).
It also changes the visible area, so the difference is not a pure measure of cache cost.
Edits invalidate this cache. Keep the existing tiny-skia editor as the default until
editing, fidelity and memory on representative documents justify a change.

For the CPU benchmark, the largest sampled live heap grew from 64.88 to 65.65 MB
under gperftools. These samples exclude GPU memory and can miss short-lived peaks.
Across eight fitted PNG pairs, Rune GPU differed from tiny-skia by 0.010% to 0.447%
of full scale in ImageMagick mean absolute error. Background pixels dilute local differences.
The Metal path has not been built or measured on a Mac.
