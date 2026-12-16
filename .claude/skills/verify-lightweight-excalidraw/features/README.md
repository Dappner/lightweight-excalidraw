# Lightweight Excalidraw feature map

| Feature | Entry point | Last live result |
| --- | --- | --- |
| [Draw and autosave](draw.md) | Rectangle tool and canvas drag | Passed with R |
| [Canvas rendering presets](gpu-canvas.md#presets) | Settings → Canvas rendering | Passed on macOS, including relaunch |
| [GPU vector canvas](gpu-canvas.md) | `LWX_GPU_CANVAS=1`, `retained` or `direct` | Passed on macOS with Metal |
| [Rune experiment](gpu-canvas.md#rune-experiment) | `experiments/rune/compare.sh` and Rune window | Draw, save, move and undo passed on Linux |
| [Undo and redo](history.md) | Keyboard shortcuts | Unverified |
| [CLI export](export.md) | exrender command | Unverified |

Remaining surfaces include tabs, gallery, native export dialog, other settings, Obsidian notes, grid, links, clipboard and style controls.
