# Rune canvas experiment

This separate Cargo workspace pins [Rune](https://github.com/anomalyco/rune/tree/c3f06a50a57bc0b7cd6edc7335913e764c13f573)
and its patched graphics stack. The editor, renderer and CLI do not depend on Rune.
The direct wgpu editor experiment separately adds Lyon for tessellation. The CLI has no new
dependency. The Rune app uses the existing document, undo history, hit tests, Rough.js geometry and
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
The direct wgpu captures go to `out/direct`. All six paths run sequentially, with each
native GPU mode alternating with CPU. The summary uses nine CPU runs and three per GPU
mode and Rune CPU. Earlier four-way results below predate this script change.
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

For the cached paths, a separate jump to 160% of fit forces a geometry rebuild. This frame is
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
Edits invalidate this cache. Rune remains isolated from the production app.

For the CPU benchmark, the largest sampled live heap grew from 64.88 to 65.65 MB
under gperftools. These samples exclude GPU memory and can miss short-lived peaks.
Across eight fitted PNG pairs, Rune GPU differed from tiny-skia by 0.010% to 0.447%
of full scale in ImageMagick mean absolute error. Background pixels dilute local differences.

## Apple M1 Pro results

Both adapters reported Apple M1 Pro Metal. Headless Rune needs explicit registration
of the Metal WGSL compiler before drawing. The native experiment uses the editor's
existing wgpu and Vello dependencies. Run the editor with `LWX_GPU_CANVAS=retained`
to try it, `LWX_GPU_CANVAS=1` for stock Vello, or leave the variable unset for automatic direct wgpu with CPU fallback.

The native cache keeps one visible scene encoded in CPU memory, including glyph paths.
It reprojects the original transforms for each camera position. Vello still uploads
the streams, rasterizes and allocates the presentation texture every frame. Changes
to the visible set, document revision, theme or ellipse setting invalidate the cache.
Drags, grids and visible images still use CPU rendering. The worker drops the cache
with its GPU resources at rest and skips retention above 8 MiB of stream capacity.

The current script includes both Vello paths. To repeat just the paired test, run the following.

```sh
for round in 1 2 3; do
    first=1 second=retained
    if [ "$round" = 2 ]; then first=retained second=1; fi
    for mode in "$first" "$second"; do
        LWX_GPU_CANVAS="$mode" cargo test --workspace --release --locked canvas_benchmark -- --ignored --nocapture
    done
done
```

Median / p95 in milliseconds. The first four columns are the initial three rounds.
The final two columns are the paired rerun with identical readback-capable texture
usage for both native paths. Compare these two columns to isolate the cache effect.

| Drawing | tiny-skia | Vello | Rune CPU | Rune GPU | Paired Vello | Retained Vello |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Diagram 1× | 7.59 / 7.80 | 5.22 / 5.54 | 7.04 / 7.31 | 1.68 / 1.78 | 5.20 / 5.45 | 3.11 / 5.26 |
| Diagram 2× | 10.34 / 11.20 | 6.97 / 9.21 | 10.89 / 11.35 | 2.89 / 3.01 | 6.82 / 9.11 | 5.54 / 7.79 |
| Freehand 1× | 1.14 / 1.23 | 2.78 / 2.93 | 1.15 / 1.27 | 0.64 / 1.20 | 1.57 / 2.85 | 1.60 / 2.94 |
| Freehand 2× | 2.38 / 2.60 | 2.92 / 4.20 | 1.91 / 2.05 | 0.92 / 1.08 | 2.87 / 3.00 | 2.86 / 3.04 |
| Shapes 1× | 6.96 / 7.23 | 3.08 / 3.21 | 3.47 / 3.69 | 0.92 / 1.66 | 3.07 / 3.18 | 2.92 / 3.03 |
| Shapes 2× | 12.97 / 13.67 | 4.50 / 4.60 | 5.50 / 5.90 | 1.39 / 1.68 | 4.47 / 4.56 | 4.29 / 4.39 |
| Text 1× | 3.29 / 3.46 | 3.24 / 3.44 | 3.33 / 3.52 | 0.84 / 1.66 | 3.20 / 3.36 | 2.91 / 3.06 |
| Text 2× | 5.67 / 6.04 | 4.50 / 4.77 | 4.49 / 4.85 | 1.01 / 1.48 | 4.45 / 4.65 | 4.16 / 4.36 |

Rune GPU won all eight warm cases. Stock Vello on the 2× diagram took 6.97 ms
on Metal versus 27.21 ms on Linux, while tiny-skia took 10.34 versus 16.02 ms.
Hardware and drivers differ. The retained path was measured only on the Mac.
It reduced paired diagram medians by 40% at 1× and 19% at 2×. Freehand showed
little benefit and substantial between-run variation at 1×.

Median of three separate 160% jumps at 2×, in ms. The native test explicitly
clears the cache because a zoom alone need not change the visible set.

| Drawing | Retained Vello rebuild | Rune GPU rebuild | Native warm cache bytes |
| --- | ---: | ---: | ---: |
| Diagram | 7.76 | 28.78 | 572632 |
| Freehand | 4.40 | 7.71 | 35632 |
| Shapes | 4.49 | 4.03 | 139808 |
| Text | 4.63 | 25.29 | 558904 |

The first 1× diagram draw including pipeline setup took 31.49 ms for retained Vello
versus 8.01 ms for tiny-skia in the initial comparison. Vello remains opt-in.
These are redraws, not end-to-end input or presentation measurements.

Across 24 shifted views the retained and fresh Vello encoding streams matched.
Metal readbacks differed in at most three channels per frame by one level out of
255, also seen between repeated fresh draws. Rune GPU versus tiny-skia fitted PNG
mean absolute errors ranged from 0.010% to 0.446%. The native Mac autopilot saved
an 80 × 60 rectangle while open and switched to CPU for dragging, grid and images.

One macOS `heap -H` sample per mode on the diagram showed 26.1 / 26.3 MB live heap
and 227.5 / 233.2 MB physical footprint for stock / retained Vello while warm.
After six idle seconds these fell to 22.8 / 22.5 MB and 60.1 / 58.4 MB.
These snapshots include unrelated editor and driver allocations. Use the stream
capacities above for the cache itself.

## Direct wgpu

From the repository root, run `cargo build --workspace --release --locked` followed by
`LWX_GPU_CANVAS=direct target/release/lightweight-excalidraw drawing.excalidraw`.
For the full comparison run `experiments/rune/compare.sh`. To check just the new path,
including the readback tests, run the following.

```sh
mkdir -p out/direct
LWX_CAPTURE="$PWD/out/direct" LWX_GPU_CANVAS=direct cargo test --workspace --release --locked canvas_benchmark -- --ignored --nocapture
```

Lyon tessellates the existing seeded paths and text outlines in paint order. The GPU
keeps indexed triangles for one viewport plus half a screen on every side. Pan and zoom
only update a 16-byte camera uniform while that region covers the new viewport and the
scale ratio stays within 0.67–1.5. A theme or ellipse setting change also rebuilds the mesh.
On a new revision of the same document the renderer compares ordered display-item
keys. Only changed items are tessellated and uploaded if their vertex and index
counts still fit the same slots. Otherwise it rebuilds the region. CPU patches still handle dragging, and exports are unchanged.

The custom shader preserves arrow label gaps. Four-sample MSAA smooths edges. Its
private attachment is reused, while each resolved frame gets a separate texture so the
worker cannot overwrite an image still on display. Images or frame clips in the padded
region, meshes above 16 MiB, MSAA targets above 128 MiB or unsupported GPU capabilities
select CPU rendering. At 2880 × 1800 the MSAA attachment alone has a nominal size of
79.1 MiB before any editor margins. The preset build uses memoryless Metal
attachments on Apple7-family or newer Apple Silicon GPUs. Only the resolve texture
persists in system memory there. Other adapters keep the normal wgpu attachment. The GPU resources expire with the existing idle timer.

The benchmark checks one upload for 65 fit-to-119% frames, then compares fit, pan and
119% zoom readbacks against tiny-skia outside the timed loop. The 160% jump must upload
again. Full-frame errors average over blank space. Four-sample coverage, curve flattening,
overlapping translucent strokes and the hard label cutout can differ locally from tiny-skia.

### Six-way Metal comparison on Apple M1 Pro (64863d4)

Fresh release runs with the same camera sequence. Values are median / p95 milliseconds
for warm full redraws. The direct renderer includes resolution into a new display texture
and a wait for its actual submission. Rune GPU reuses its output texture. Neither
offscreen test measures the app's presentation queue.

| Fixture | tiny-skia | Vello | Retained Vello | Direct wgpu | Rune CPU | Rune GPU |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| diagram 1x | 7.579 / 7.775 | 4.345 / 5.494 | 3.103 / 4.426 | 1.398 / 1.515 | 7.083 / 7.593 | 1.687 / 1.923 |
| diagram 2x | 10.383 / 11.244 | 6.963 / 9.284 | 5.735 / 8.209 | 2.652 / 2.783 | 10.959 / 12.765 | 2.909 / 3.032 |
| freedraw 1x | 1.149 / 1.237 | 1.713 / 2.906 | 1.556 / 2.830 | 1.329 / 1.348 | 1.145 / 1.280 | 0.567 / 1.168 |
| freedraw 2x | 2.367 / 2.538 | 2.886 / 3.025 | 2.872 / 3.038 | 1.335 / 2.627 | 1.942 / 2.148 | 0.913 / 1.099 |
| shapes 1x | 6.968 / 7.210 | 3.156 / 3.288 | 2.946 / 3.078 | 1.375 / 1.424 | 3.476 / 3.710 | 0.938 / 1.258 |
| shapes 2x | 13.128 / 13.517 | 4.475 / 4.581 | 4.315 / 4.426 | 2.702 / 2.778 | 5.471 / 5.796 | 1.381 / 1.448 |
| text 1x | 3.248 / 3.421 | 3.236 / 3.397 | 2.890 / 2.962 | 1.336 / 1.365 | 3.333 / 3.545 | 0.829 / 0.934 |
| text 2x | 5.659 / 6.135 | 4.477 / 4.775 | 4.272 / 4.500 | 2.622 / 2.708 | 4.519 / 4.898 | 0.995 / 1.153 |

The direct path was fastest on the warm diagram at both scales. Rune GPU won the
other six cases. The first experimental draw took 491 ms in an early build. It did
not recur in the final three processes (13.12–13.23 ms for the first 1× diagram).
Those runs may benefit from driver caches and do not establish cold-start latency.

Median 160% redraw including rebuilding in milliseconds. The last column counts
warm vertex and index bytes only. Retained Vello is explicitly invalidated here.

| Fixture | Retained Vello | Direct wgpu | Rune GPU | Direct mesh bytes |
| --- | ---: | ---: | ---: | ---: |
| diagram 1x | 4.055 | 9.28 | 27.543 | 2330872 |
| diagram 2x | 7.862 | 12.407 | 28.804 | 3078036 |
| freedraw 1x | 3.021 | 1.865 | 6.889 | 74000 |
| freedraw 2x | 4.394 | 3.246 | 7.655 | 98512 |
| shapes 1x | 3.267 | 3.127 | 3.167 | 988244 |
| shapes 2x | 4.522 | 4.8 | 3.924 | 1430944 |
| text 1x | 3.36 | 6.683 | 25.175 | 730820 |
| text 2x | 4.646 | 9.206 | 25.125 | 911056 |

Across all 24 views in each round, direct wgpu differed from tiny-skia by 0.008% to
0.271% of full scale in mean absolute RGBA error. The Metal editor saved an 80 × 60
rectangle while open. The logs showed CPU patches during the drag, GPU on release,
CPU with the grid or embedded images, and GPU again after disabling the grid.

On the diagram, macOS `heap -H` showed live heap of 26.9 MB for retained Vello
and 18.7 MB for direct wgpu while warm. Physical footprints were 237.6 and 99.6 MB,
falling to 60.6 and 55.9 MB after idle cleanup. These are single editor samples,
not isolated GPU allocation counts. The window was zoomed again after cleanup.

### Historical editor presets on Apple M1 Pro

The initial window figures at 64863d4 are withdrawn. Injected Cmd+= and Cmd+−
bypassed the AppKit menu and changed egui's UI scale. The revised autopilot sends
these keys through the editor's native zoom commands. A diagnostic run alternated
between 0.954 and 1.193 canvas scale while the 2072 × 1188 target stayed fixed.
The earlier offscreen comparisons used explicit transforms and are unaffected.

The preset UI was removed. To reproduce this historical comparison use revision 6b9e791,
run `cargo build --workspace --release --locked`, then `python3 experiments/rune/presets.py`.
The script launches each preset three times in rotating order with separate
profiles and copies of the synthetic diagram. Each run issues 12 pairs of zoom
commands separated by 150 ms pauses. Process CPU time is the change in macOS
`ps` time between startup and completion of those 24 zooms. It includes UI work
and excludes GPU execution. Physical footprint comes from `heap -H` immediately
after the sequence and again after 6.5 seconds. Worker time includes the GPU wait
but excludes display presentation. Results depend on the window and display.

| Preset | Active MB | Idle MB | Process CPU seconds | Worker median ms |
| --- | ---: | ---: | ---: | ---: |
| Low memory | 42.4 | 41.0 | 1.25 | 17.95 |
| Balanced | 43.9 | 41.5 | 1.37 | 18.68 |
| Performance | 52.3 | 45.3 | 0.45 | 9.64 |

Medians of the three runs per mode. On this drawing Performance spent about
67% less CPU time than Balanced at the cost of 8.4 MB more active footprint
and 3.8 MB more after cleanup. Low memory saved 1.5 MB while active. This
fixture has no embedded images to test the effect of evicting offscreen pixels.
A single earlier comparison under continuous UI repainting measured 101.5 MB
with ordinary MSAA and 67.1 MB with memoryless samples. That diagnostic used
a different workload and window, so compare those figures only to each other.

The last timing samples before the GPU wait included several milliseconds
of submission overhead with a continuously repainting editor. GPU completion
usually added another 1–3 ms. The worker shares a queue with presentation.
The measurements do not isolate driver scheduling or measure display latency.

The direct GPU benchmark also moves the middle of three elements through
the edit API. It verifies one changed mesh slot, compares the readback with a
fresh reconstruction, checks CPU fallback during the drag, and repeats the
rebuild comparison in dark mode. These checks do not establish parity across
all documents, graphics drivers or embedded content.

### How drawing size affects the presets on the M1 Pro

The following runs used the release editor at 6c173a6 and the script at 6b9e791. Each tile repeats
the same 137 vector elements with fresh IDs and remapped bindings. The
overview starts at fit, subject to the editor's minimum zoom. Detail starts
12 zoom steps closer, approximately 14.6× the overview scale. The timed
sequence alternates between two nearby zoom levels. It tests camera reuse
and excludes initial opening and navigation to the detail view.

```sh
python3 experiments/rune/presets.py --side 2 --rounds 1
python3 experiments/rune/presets.py --side 3 --rounds 1
python3 experiments/rune/presets.py --side 8 --rounds 1 --interval 0.35
python3 experiments/rune/presets.py --side 8 --rounds 1 --interval 0.35 --steps 12
```

One sample per cell, so small differences can be noise. Each cell gives
**active MB / idle MB / process CPU seconds**. Compare across each row.
The 8×8 runs used 350 ms pauses because at 150 ms Performance only
reported 22 renders by the zoom marker in the overview. All tabulated
runs reported 24. Footprints are snapshots, not peaks.

| Elements and view | Low memory | Balanced | Performance | Performance backend during zoom |
| --- | --- | --- | --- | --- |
| 548 overview | 47.9 / 45.5 / 1.92 | 49.5 / 47.2 / 1.95 | 67.3 / 52.8 / 0.38 | GPU |
| 1,233 overview | 57.5 / 57.3 / 2.19 | 59.0 / 56.7 / 1.98 | 77.8 / 63.2 / 0.47 | GPU |
| 8,768 overview | 162.2 / 159.9 / 6.63 | 163.1 / 161.1 / 6.44 | 163.7 / 161.4 / 7.63 | CPU fallback |
| 8,768 detail | 163.1 / 160.9 / 0.83 | 164.1 / 162.8 / 1.14 | 178.7 / 166.3 / 0.56 | GPU after CPU overview |

The 16 MiB limit applies to retained geometry. Other allocations contribute
to the total footprint. The overview fell back to CPU and used 18% more
process CPU time than Balanced. The direct path retries mesh construction
each time a view fails to fit. Worker timing starts over at CPU fallback,
so it misses that preparation cost. The process measurement includes it.
In the same document, the detail view spent 51% less CPU time with the GPU.
The logs show the backend change during initial navigation. These examples
do not establish a universal element threshold or predict image-heavy files.

## Automatic canvas on Apple M1 Pro

The editor now selects direct wgpu automatically on compatible hardware.
`LWX_GPU_CANVAS=0` forces CPU drawing. The worker remembers the last rejected
camera without retaining its scene or failed mesh. It skips another build for
nearby views of the same size and revision within the region and scale limits
above. A substantial move or zoom, resize, edit, theme change or change to
ellipse hooks allows another attempt. Worker timing now includes failed GPU
preparation before CPU drawing.

Run these commands on macOS after a locked release build. Omit `--rounds 1`
for three alternating runs. Each run checks that the input file stays unchanged.

```sh
python3 experiments/rune/canvas.py --side 3 --rounds 1
python3 experiments/rune/canvas.py --side 8 --interval 0.35 --rounds 1
python3 experiments/rune/canvas.py --side 8 --interval 0.35 --steps 12 --rounds 1
```

Each pair below shows **forced CPU → automatic**. These are single runs of
24 zoom commands in the release editor on Metal. The 1,233-element case
used 150 ms pauses. The 8,768-element cases used 350 ms. Active and idle
measurements are physical footprint snapshots after zoom and 6.5 seconds later.

| View | Automatic path | CPU seconds | Active MB | Idle MB | Worker median ms |
| --- | --- | --- | --- | --- | --- |
| 1,233 overview | GPU | 2.07 → 0.46 | 59.2 → 77.9 | 56.9 → 63.4 | 36.89 → 10.80 |
| 8,768 overview | CPU | 6.87 → 6.72 | 161.8 → 163.0 | 160.7 → 161.7 | 119.13 → 115.52 |
| 8,768 detail | GPU | 1.08 → 0.52 | 163.8 → 177.5 | 161.6 → 168.4 | 9.41 → 2.92 |

The earlier 18% CPU penalty in the dense overview did not recur. Treat the small
remaining difference as inconclusive. Zooming in restored GPU rendering before
measurement began. CPU time fell by 52–78% in the two accelerated cases at a
cost of 13.7–18.7 MB of active memory. These figures exclude initial preparation
and do not predict energy use, peak memory, other GPUs or image-heavy files.
