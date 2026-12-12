# excalidraw-edit

The editing core: a portable, GUI-free editable Excalidraw document. The app (`app/`) owns the
window, the pointer state machine, the toolbar and the overlay drawing; everything about the
*document* is here. API overview and the gesture/undo model are in the crate docs (`src/lib.rs`).

```
file --Document::load--> Document ---- gestures / edits ----> Document
                             |   (selection, history, raw JSON kept per element)
                             +--snapshot()--> Arc<Scene> --Renderer::render--> pixels
                             +--save()-------> same file, atomically, returns the bytes written
```

## Ported from Excalidraw 0.18.1

Everything follows `@excalidraw/excalidraw` 0.18.1 (git tag `v0.18.1`), not guesses.

| Here | Excalidraw |
| --- | --- |
| `document.rs` | `mutateElement` / `newElementWith` (version, versionNonce, updated), `restore`-compatible output |
| `findex.rs` | `fractional-indexing` 3.2.0 `generateKeyBetween` (element `index`) |
| `elements.rs`, `create.rs` | `newElement`, `newLinearElement`, `newArrowElement`, `newFreeDrawElement`, `dragNewElement`, `getPerfectElementSize`, `App.createGenericElementOnPointerDown` and the default `appState.currentItem*` |
| `hit.rs` | `collision.ts` (`hitElementItself`, `shouldTestInside`), `shapes.tsx` `getElementShape`, `utils/geometry`, `App.getElementAtPosition` / `getElementsAtPosition` / `hitElement`, `handleEraser`, `selection.ts` `getElementsWithinSelection`, `resizeTest.ts` |
| `handles.rs` | `transformHandles.ts`, `renderInteractiveScene.ts` (selection border and handle geometry) |
| `transform.rs` | `dragElements.ts`, `resizeElements.ts` (`transformElements`, `resizeSingleElement`, `resizeMultipleElements`, `resizeSingleTextElement`, rotate), `linearElementEditor.ts` point dragging |
| `bind.rs`, `curves.rs`, `linear.rs` | `binding.ts` (`bindOrUnbindLinearElement`, `updateBoundElements`, `updateBoundPoint`, focus/gap), `distance.ts`, `collision.ts` intersections, `element/utils.ts` (`deconstructRectanguloidElement` / `DiamondElement`), `math/curve.ts`, `LinearElementEditor.movePoints` |
| `text_edit.rs` | `textMeasurements.ts` `measureText`, `textWrapping.ts` `wrapText`, `textElement.ts` (`redrawTextBoundingBox`, `handleBindTextResize`, `getBoundTextMaxWidth`, `computeBoundTextPosition`, `getContainerCoords`), `newElement.ts` `getAdjustedDimensions`, the commit logic of `textWysiwyg.tsx` |
| `ops.rs` | `actionDeleteSelected`, `actionDuplicateSelection`, `fixBindingsAfterDeletion` / `fixBindingsAfterDuplication`, `ELEMENT_READY_TO_ERASE_OPACITY` |
| `history.rs` | the idea of `history.ts` / `store.ts` (one entry per gesture), simplified to element snapshots |
| `markdown.rs` | the Obsidian plugin's file layout (`## Text Elements`, `compressed-json`) |

## Tests

- `src/tests/roundtrip.rs`: every fixture loads and saves with nothing lost (unknown fields, key
  order, `files`, deleted elements), `.excalidraw.md` in both encodings, atomic save.
- `src/tests/editing.rs`: move, resize (all handles, shift, alt, rotated, flipped), rotate, hit testing,
  handles, creation, delete, duplicate, undo/redo, bindings, bound text, frames, eraser.
- `src/tests/reference.rs`: **1166 scenarios recorded from Excalidraw's own code** (resize of every
  element kind with every handle and modifier, rotation, dragging with bound arrows, arrow binding
  focus and gap) and 117 `wrapText` cases, all matching to 1e-6; `src/findex.rs` replays 2400
  `generateKeyBetween` calls from the real package. Regenerate with
  `cd crates/edit/tools/reference && pnpm install && pnpm run generate:transforms` (clones
  `v0.18.1`, bundles its source with esbuild, runs it under node) and `pnpm run generate`.
- `scripts/edit-check.sh`: edits every fixture with the public API, saves, and opens the result
  with the real `@excalidraw/excalidraw` `restore` + `exportToSvg`; it reports anything Excalidraw
  dropped or repaired (see `tools/reference/src/restore-check.mjs`).

## Benchmark: `cargo run --release --example rerender_bench`

Moves one element of `tests/fixtures/synthetic/diagram.excalidraw` (137 elements) and times what the
app does per frame. Release build, p50:

| viewport | element update + snapshot | display rebuild | full raster | incremental `Renderer` |
| --- | --- | --- | --- | --- |
| 1440x900 @1x, medium rectangle | 0.04 ms | 0.10 ms | 21.7 ms | 0.89 ms |
| 1440x900 @1x, smallest rectangle | 0.02 ms | 0.06 ms | 21.7 ms | 0.11 ms |
| 2880x1800 @2x, medium rectangle | 0.04 ms | 0.13 ms | 53.2 ms | 2.18 ms |
| 2880x1800 @2x, smallest rectangle | 0.02 ms | 0.08 ms | 53.0 ms | 0.16 ms |

Geometry is cached per element (id + `version`), so a drag rebuilds only the touched elements; the
raster dominates, which is why `excalidraw_render::Renderer` redraws only the rectangle covering the
old and new bounds of the changed items.

## Measuring full canvas redraws

Run `cargo run --release --example canvas_bench` with an optional drawing path. It measures the
editor's CPU `Renderer` during whole-pixel pans and changing zoom, including the background fill
and excluding texture upload. Each case reports median and p95 over 100 full frames after five
warmups. The full raster column above uses the serial export renderer as a comparison for edits.

## Known differences from excalidraw.com

- **Elbow arrows** are not re-routed when their shapes move or resize (they keep their points and
  bindings), have no handles, and cannot be created.
- **Lines and arrows:** two-point creation and dragging end points only. No adding, removing or
  dragging of middle points, no multi-click polylines, no line editor mode.
- **Alt-drag duplicate** (`duplicate` with a zero offset, then move) drags the copies and leaves the
  originals where they were; Excalidraw drags the originals. Binding roles are reversed accordingly.
- **Groups** (`groupIds`) are preserved but ignored by selection and transforms. **Frames:** moving or
  deleting a frame takes its children along; dragging an element into or out of a frame does not
  change `frameId`.
- **Line breaking** in `wrap_text` is identical for Latin text (checked against Excalidraw); CJK and
  emoji use a simplified tokenisation (every CJK character is a break opportunity, no pairing with
  punctuation).
- **Text widths** come from the renderer's font shaping (rustybuzz) instead of the browser's
  `measureText`; they agree to a fraction of a pixel, so wrapped text can differ by a character at
  an exact boundary.
- **Hit threshold** is `8 / zoom` (`DEFAULT_COLLISION_THRESHOLD`, the source of truth), not the
  `10 / zoom` mentioned in the sprint brief. Rounded rectangles hit-test as their polygon, like
  Excalidraw 0.18.1.
- **Handles:** desktop Excalidraw draws only the four corner handles and the rotation handle; sides
  are resized by dragging the selection border (`handle_at` reports `N`/`E`/`S`/`W` there).
- **Undo** restores snapshots of the elements a gesture changed (and the selection); history is not
  capped. Every mutation bumps `version` (like `mutateElement`), so one drag advances it by the number
  of pointer moves.
- **The incremental renderer** differs from a full render on a few anti-aliased edge pixels (the
  rasteriser's fixed-point rounding depends on the path's offset).
