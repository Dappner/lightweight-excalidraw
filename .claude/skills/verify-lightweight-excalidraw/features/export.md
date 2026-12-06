# CLI export

## Sub-features

Export a drawing to PNG or SVG, including scaled PNGs and dark exports.

## How to get to it (user POV)

Invoke exrender with an input drawing and output filename. Use --dark for a dark export and --scale for PNG resolution.

## Driving it with the CLI

After the workspace build, run from the checkout root (default Cargo target directory).

```sh
mkdir -p out/verify
proof=$(mktemp -d out/verify/export-XXXXXX)
src=tests/fixtures/synthetic/diagram.excalidraw
(
  set -ex
  target/debug/exrender "$src" "$proof/light.png"
  target/debug/exrender "$src" "$proof/large.png" --scale 2
  target/debug/exrender "$src" "$proof/dark.svg" --dark
  identify "$proof/"*.png
) >"$proof/transcript" 2>&1
```

Check exit status and compare pixel dimensions in the transcript. Inspect the PNGs and open the SVG to verify the same diagram with dark colors.

## Gotchas

Use the lowercase .svg extension for SVG output. For a custom Cargo target directory, use the debug binaries in the target_directory reported by cargo metadata.
