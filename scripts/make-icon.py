#!/usr/bin/env python3
"""Renders the app icon from assets/icon.excalidraw with the app's own renderer (exrender) and
writes assets/icon.svg, assets/icon-512.png and assets/AppIcon.icns.

The icon is an Excalidraw drawing on a 1024 x 1024 canvas: macOS's 824 px rounded square with a
soft shadow, and the artwork on it. Two invisible 1 x 1 markers at (10, 10) and (1013, 1013) pin the
drawing's bounds to the canvas (exrender adds 10 units of padding), so every size renders the whole
canvas. To change the icon, edit assets/icon.excalidraw in the app and run this again.

Needs python3 (standard library only) and cargo; builds exrender if needed.
"""

import pathlib
import struct
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
SOURCE = ASSETS / "icon.excalidraw"
CANVAS = 1024

ICNS_TYPES = [  # (size in px, type code)
    (16, b"icp4"),
    (32, b"icp5"),
    (64, b"icp6"),
    (128, b"ic07"),
    (256, b"ic08"),
    (512, b"ic09"),
    (1024, b"ic10"),
    (32, b"ic11"),  # 16@2x
    (64, b"ic12"),  # 32@2x
    (256, b"ic13"),  # 128@2x
    (512, b"ic14"),  # 256@2x
]


def exrender():
    """Path to a release build of exrender, building it first."""
    print("make-icon: building exrender (cargo prints progress below)")
    subprocess.run(["cargo", "build", "--release", "--workspace"], cwd=ROOT, check=True)
    return ROOT / "target" / "release" / "exrender"


def render(tool, out, scale=None):
    args = [str(tool), str(SOURCE), str(out)]
    if scale is not None:
        args += ["--scale", repr(scale)]
    subprocess.run(args, check=True, stdout=subprocess.DEVNULL)


def write_icns(path, pngs):
    """An .icns file is a header and a list of PNG-compressed images; no Apple tools needed."""
    chunks = b"".join(
        code + struct.pack(">I", 8 + len(pngs[size])) + pngs[size] for size, code in ICNS_TYPES
    )
    path.write_bytes(b"icns" + struct.pack(">I", 8 + len(chunks)) + chunks)


def main():
    if not SOURCE.exists():
        sys.exit(f"make-icon: {SOURCE.relative_to(ROOT)} not found")
    tool = exrender()
    render(tool, ASSETS / "icon.svg")
    print("Wrote assets/icon.svg")
    pngs = {}
    with tempfile.TemporaryDirectory() as tmp:
        for size in sorted({s for s, _ in ICNS_TYPES}):
            out = pathlib.Path(tmp) / f"{size}.png"
            render(tool, out, size / CANVAS)
            pngs[size] = out.read_bytes()
    (ASSETS / "icon-512.png").write_bytes(pngs[512])
    print("Wrote assets/icon-512.png")
    write_icns(ASSETS / "AppIcon.icns", pngs)
    print("Wrote assets/AppIcon.icns")


if __name__ == "__main__":
    main()
