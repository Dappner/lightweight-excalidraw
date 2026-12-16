# Rune canvas experiment

This separate Cargo workspace pins [Rune](https://github.com/anomalyco/rune/tree/c3f06a50a57bc0b7cd6edc7335913e764c13f573)
and its patched graphics stack. The shipping editor, renderer and CLI retain their usual dependencies.
The experimental app uses the existing document, undo history, hit tests, Rough.js geometry and
glyph outlines. Rune handles the native window, events, shape tessellation and GPU drawing.

From the repository root, use a scratch copy of a vector file.

```sh
mkdir -p out
cp tests/fixtures/synthetic/diagram.excalidraw out/try.excalidraw
cargo run --release --locked --manifest-path experiments/rune/Cargo.toml -- out/try.excalidraw
```

Press R, D, O, A, L or P and drag once to draw a rectangle, diamond, ellipse, arrow,
line or freehand stroke. V or Escape clears the tool. Drag an element to move it, or empty
space to pan. Use + and − to zoom and 0 to fit. Ctrl+Z undoes and Ctrl+Shift+Z redoes.
Use Cmd on macOS. **Ctrl+S or Cmd+S writes to the input file.** Closing discards unsaved
edits without a prompt. Save errors go to stderr.

This is a canvas prototype with keyboard controls. It has no toolbars, selection handles,
text editing, autosave or dark theme. It rejects images and frames. Arrow lines can show
through their labels because the port omits the cutout under the text.

## Reproduce on Linux or macOS

With an idle hardware GPU, Rust and Python 3, run from the repository root.

```sh
cargo test --workspace
cargo test --workspace --release --locked --manifest-path experiments/rune/Cargo.toml
experiments/rune/compare.sh
```

The script builds both release workspaces before timing. Check the logged adapter names and
backend on each run. On Mac verify Metal on both GPU paths. Compare machines separately.
The three rounds write logs and paired fitted CPU/Rune PNGs to `out/rune`.
Inspect the PNGs for missing strokes, text, transparency and fill holes before interpreting timings.

Each case changes the zoom about the viewport centre from fit to 119% of fit in 1% steps,
repeating the cycle. The logical viewport is 1440 × 900 points with no overscan at 1× and 2×.
Five warm-up frames precede 60 measured frames. The summary reports the median across runs
of each run's median and nearest-rank 95th percentile, in milliseconds. Lower is faster.

* CPU uses the editor's tiny-skia worker with a fresh full redraw, ending at the pixel buffer.
* GPU uses the existing Vello worker, including path encoding, texture allocation and the GPU wait.
  CPU and Vello alternate order per frame.
* Rune uses a separate process, including the view rebuild, path conversion, Rune runtime frame
  and GPU completion on a reused offscreen texture. PNG capture and readback are outside timing.

These measurements omit file loading, pipeline startup, presentation, display refresh, the CPU
texture upload and editor chrome. They compare the cost of producing a full canvas during zoom.
Dragging an element in the existing editor uses incremental CPU patches, a different workload.

## Linux results

Measured on devbox, Core i3-1220P, Intel integrated graphics (ADL GT2), Vulkan,
Mesa 26.2.5, rustc 1.99.1. The editor baseline was 369598e. Each cell gives median / p95
milliseconds across three rounds as described above.

| Drawing | Scale | CPU | Vello | Rune |
| --- | --- | ---: | ---: | ---: |
| Diagram | 1x | 8.89 / 10.43 | 8.02 / 8.57 | 64.54 / 72.26 |
| Diagram | 2x | 15.94 / 17.73 | 26.92 / 30.83 | 155.41 / 175.37 |
| Freedraw | 1x | 1.20 / 1.42 | 2.98 / 3.08 | 11.74 / 12.91 |
| Freedraw | 2x | 4.97 / 5.68 | 14.32 / 16.90 | 23.06 / 26.23 |
| Shapes | 1x | 6.93 / 7.63 | 5.32 / 5.60 | 7.29 / 8.68 |
| Shapes | 2x | 14.53 / 15.44 | 18.85 / 21.15 | 12.63 / 13.82 |
| Text | 1x | 3.65 / 4.15 | 6.20 / 6.46 | 28.57 / 30.09 |
| Text | 2x | 8.10 / 8.84 | 18.52 / 21.08 | 34.60 / 37.94 |

Rune won one case, the 2× shapes drawing. The CPU won five cases and Vello won two.
Keep the CPU default on this machine. The 2× diagram took about 23 ms to prepare and
133 ms to submit and wait for completion in Rune. For 1× text, preparation alone took
22 ms. A future experiment could cache triangulated glyph outlines and measure the
effect on preparation separately. Rune's timings include the cost of translating
the current display list into fresh shapes on each zoom.

The eight fitted image pairs had mean absolute channel differences between 0.01% and
0.44% of full scale using ImageMagick compare with MAE. Background pixels contribute to
that average, so it can hide local differences. No Mac measurements have been taken.
