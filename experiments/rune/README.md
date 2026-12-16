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
repeating the cycle. The logical viewport is 1440 × 900 points with no overscan at 1× and 2×.
Five warm-up frames precede 60 measured frames. The summary reports the median across runs
of each run's median and nearest-rank 95th percentile, in milliseconds. Lower is faster.

* CPU uses the editor's tiny-skia worker with a fresh full redraw, ending at the pixel buffer.
* GPU uses the existing Vello worker, including path encoding, texture allocation and the GPU wait.
  CPU and Vello alternate order per frame.
* RuneCPU and RuneGPU each run in a separate process. Both include the same view rebuild,
  path conversion and Rune runtime frame. The second timer covers painting after preparation.
* RuneGPU includes submission and GPU completion on a reused offscreen texture.
* RuneCPU uses Rune’s desktop thread count (available parallelism capped at 12), a reused
  BGRA buffer and `CpuPainter::forget` to force all tiles to repaint on each zoom.
  PNG capture, readback and BGRA conversion are outside timing.

These measurements omit file loading, pipeline startup, presentation, display refresh, the CPU
texture upload and editor chrome. They compare the cost of producing a full canvas during zoom.
Dragging an element in the existing editor uses incremental CPU patches, a different workload.

## Linux results

Measured on devbox, Core i3-1220P, Intel integrated graphics (ADL GT2), Vulkan,
Mesa 26.2.5, rustc 1.99.1. The editor baseline was 369598e. Each cell gives median / p95
milliseconds across three rounds as described above.

| Drawing | Scale | tiny-skia | Vello | Rune CPU | Rune GPU |
| --- | --- | ---: | ---: | ---: | ---: |
| Diagram | 1x | 8.78 / 10.28 | 6.16 / 7.42 | 37.94 / 40.44 | 63.24 / 71.50 |
| Diagram | 2x | 15.96 / 17.72 | 24.30 / 29.27 | 53.05 / 56.45 | 155.15 / 175.48 |
| Freedraw | 1x | 1.17 / 1.43 | 2.99 / 3.06 | 7.46 / 8.51 | 11.77 / 12.83 |
| Freedraw | 2x | 4.83 / 5.59 | 13.28 / 15.40 | 9.33 / 9.94 | 23.07 / 26.24 |
| Shapes | 1x | 6.92 / 7.62 | 5.33 / 5.60 | 7.22 / 8.16 | 7.11 / 8.76 |
| Shapes | 2x | 14.56 / 15.54 | 18.18 / 19.48 | 10.67 / 11.30 | 13.40 / 14.56 |
| Text | 1x | 3.60 / 4.24 | 6.22 / 6.53 | 27.84 / 29.14 | 28.56 / 31.03 |
| Text | 2x | 8.25 / 8.83 | 17.43 / 19.20 | 28.44 / 31.40 | 34.82 / 37.27 |

Rune CPU took less time than Rune GPU in seven of eight cases. Its only overall win
was the 2× shapes drawing. Tiny-skia won five cases and Vello won two. Keep tiny-skia
as the default on this machine.

For the 2× diagram, Rune CPU spent about 26 ms preparing the frame and 27 ms painting.
Rune GPU spent 23 ms preparing and 133 ms submitting and waiting. Switching to CPU
removed much of the latter cost. Preparation alone still exceeded tiny-skia’s entire
16 ms redraw. For 1× text, preparation took 22–23 ms on both Rune paths. Caching
triangulated glyph outlines would be worth measuring separately.

Across eight fitted image pairs, Rune CPU and Rune GPU differed by less than 0.003%
of full scale in mean absolute channel value. Rune CPU and tiny-skia differed by
0.01% to 0.44% using ImageMagick compare with MAE. Background pixels contribute
to the average and can hide local differences. No Mac measurements have been taken.
