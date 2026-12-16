# GPU vector canvas

Build with `cargo build --workspace --release`. Launch the native app with `LWX_GPU_CANVAS=1`
and a scratch drawing. The render worker prints `Canvas renderer: GPU (Vello)` once a vector
frame has been drawn. Use `shapes.excalidraw` and `diagram.excalidraw` under `tests/fixtures/synthetic`
to check rough strokes, fills, text and arrows against a second run with the switch off.

## Presets

With a fresh profile and LWX_GPU_CANVAS unset, open Settings with Cmd+, or Ctrl+,.
Balanced should be selected. Switch to Low memory, Performance and back while
a drawing is open. Check the drawing, pan, zoom and undo history survive. Close
and reopen the app on each preset and check the selection persisted. Repeat
the draw and grid checks below with Performance on a supported GPU.

On macOS, scripted Cmd+= and Cmd+− go through the canvas zoom commands. Use
`pause 0.15` to allow event-driven repainting between steps and `wait 0.15`
to force continuous repaints. `LWX_GPU_TIMINGS=1` logs canvas size, zoom,
submission and completion waits. Confirm only zoom changes in a fixed window.
Run `python3 experiments/rune/presets.py` after a locked workspace release build
to compare the three presets with scratch files and fresh profiles.

## Draw and switch rendering paths

Start from an empty scratch drawing. Use the same rectangle drag as in [Draw and autosave](draw.md)
and check for the 80 × 60 rectangle on screen and in the file while the app is open. Check the
CPU log during the drag and the GPU log on release. Toggle the
grid with Cmd+' on macOS or Ctrl+' on Linux, take a screenshot, and confirm the log switched to
`Canvas renderer: CPU (tiny-skia)`. Toggle it back and confirm the drawing matches the pre-grid
screenshot. Reopen with `images.excalidraw` and verify both the CPU log and the visible images.

## Timing and memory

Use the autopilot `stats` command before and after an identical sequence of zooms or drags in both
launch modes. Time startup separately because the GPU backend compiles pipelines on first use.
For memory on macOS, record `footprint -p <pid>` and `heap -H <pid>` with the drawing open. Wait at
least six seconds without editing, panning, zooming, resizing or switching tabs and verify that
the displayed drawing survives GPU scratch cleanup. Zoom once more to check that rendering resumes.

## Retained Vello experiment

Repeat the native checks with `LWX_GPU_CANVAS=retained`. Zoom the diagram repeatedly,
pan until different elements become visible, then edit and change theme. Check for
stale geometry or colours. After six idle seconds, zoom again. Run the paired benchmark
in the [Mac results](../../../../experiments/rune/README.md#apple-m1-pro-results).
The retained run checks encoded streams and reads back shifted frames at both scales.
Compare reported channel differences with repeated uncached draws.

## Direct wgpu experiment

Repeat the draw, grid, image and idle checks with `LWX_GPU_CANVAS=direct`.
Look for `Canvas renderer: GPU (direct wgpu)` before and after dragging. Check
that arrow label gaps, dashed outlines and glyph holes survive zooming. The
[comparison script](../../../../experiments/rune/compare.sh) requires one upload
per zoom cycle and another at 160%. Inspect the fit, shifted and zoomed images in
`out/direct` against tiny-skia. Record heap and footprint separately since the
multisample attachment lives on the GPU.

## Rune experiment

Use the [Rune build and comparison instructions](../../../../experiments/rune/README.md).
The normal drive helper launches the shipping editor. For Rune, use the native keyboard and
pointer in its own window. Start with a scratch copy of an empty drawing at 1×. Repeat with `--cpu` before the path.
On Linux, set `VK_DRIVER_FILES=/dev/null` for the CPU window to rule out Vulkan handover.
Also run `lwx-rune --bench-cpu` with that setting and check all eight RuneCPU results.

1. Press R, drag 80 points right and 60 down, then press Ctrl+S (Cmd+S on Mac).
   Check that the file contains one live 80 × 60 rectangle while the window remains open.
2. Drag the top edge 40 right and 20 down. Save again and verify that only the position
   changed geometrically. Undo, save and check that the old position returned.
3. Press + once, then pan 120 right and 80 down from empty space. The rectangle
   should grow by 25% and follow the pan. Press + again to cross the cache limit.
   Check that the rectangle grows again without disappearing or duplicating. Press 0 to fit.
4. Run the comparison script on an idle hardware GPU. Inspect both adapter lines, all
   160% zoom rebuild timings, 48 summary rows and the three PNGs per case in `out/rune`. Compare arrow labels, text holes,
   freehand curves, dashed strokes and transparent fills at both scales.
