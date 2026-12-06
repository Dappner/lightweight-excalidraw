# Draw and autosave

## Sub-features

Create a rectangle and persist it to an open file.

## How to get to it (user POV)

Open a drawing, then choose the rectangle in the toolbar, press R or press 2. Drag across the canvas and release.

## Driving it with Autopilot

Run the default drive helper. Its draw.input presses R and drags from (0, 0) to (80, 60). Compare before.png and after.png for the new shape. Check after.excalidraw for one live rectangle with those dimensions. For shortcut parity repeat with key 2. To cover the toolbar, click the rectangle icon on the private display using a desktop input driver.

## Gotchas

Closing can flush edits. To distinguish timed autosave from save-on-close, inspect the working drawing while the app is still open during a wait after the drag.
