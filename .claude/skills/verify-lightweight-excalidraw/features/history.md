# Undo and redo

## Sub-features

Undo rectangle creation, then restore it with redo.

## How to get to it (user POV)

After drawing, press Ctrl+Z then Ctrl+Shift+Z (Cmd on macOS).

## Driving it with Autopilot

Copy draw.input into out/scenario.input. Before quit insert these lines and run the custom drive command against a blank drawing.

```
key Z cmd
wait 0.5
shot undone
key Z cmd shift
wait 0.5
shot redone
```

Compare undone.png with before.png and redone.png with after.png. Verify the rectangle disappears and returns at the same location. Confirm the saved file has one live rectangle.

## Gotchas

Selection handles can change between frames. Compare the shape itself.
