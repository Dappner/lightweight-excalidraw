#!/usr/bin/env python3
"""Draws the app icon in a hand-drawn style and writes it as assets/icon.svg, assets/icon-512.png
and assets/AppIcon.icns.

Runs on Linux or macOS with python3 (standard library only) and rsvg-convert on the PATH
(librsvg: `pacman -S librsvg`, `apt install librsvg2-bin`, `brew install librsvg`).
The drawing is seeded, so the output is the same every run.
"""

import math
import pathlib
import random
import shutil
import struct
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"

VIOLET = "#5f3dc4"
GREEN = "#2f9e44"
GREEN_LIGHT = "#8ce99a"
INK = "#1e1e1e"
STROKE = 26


def smooth(points, closed=False):
    """A Catmull-Rom spline through `points`, as an SVG path."""
    n = len(points)
    if n < 3:
        return "M" + " L".join(f"{x:.1f},{y:.1f}" for x, y in points)

    def at(i):
        return points[i % n] if closed else points[max(0, min(n - 1, i))]

    d = [f"M{points[0][0]:.1f},{points[0][1]:.1f}"]
    for i in range(n if closed else n - 1):
        p0, p1, p2, p3 = at(i - 1), at(i), at(i + 1), at(i + 2)
        c1 = (p1[0] + (p2[0] - p0[0]) / 6, p1[1] + (p2[1] - p0[1]) / 6)
        c2 = (p2[0] - (p3[0] - p1[0]) / 6, p2[1] - (p3[1] - p1[1]) / 6)
        d.append(f"C{c1[0]:.1f},{c1[1]:.1f} {c2[0]:.1f},{c2[1]:.1f} {p2[0]:.1f},{p2[1]:.1f}")
    return " ".join(d)


def jitter(rng, amp):
    return rng.uniform(-amp, amp)


def line(p0, p1, rng, amp=5.0, overshoot=10.0):
    """A wobbly stroke from p0 to p1 that runs slightly past both ends, like a quick pen stroke."""
    dx, dy = p1[0] - p0[0], p1[1] - p0[1]
    length = math.hypot(dx, dy)
    ux, uy = dx / length, dy / length
    a = (p0[0] - ux * rng.uniform(0, overshoot), p0[1] - uy * rng.uniform(0, overshoot))
    b = (p1[0] + ux * rng.uniform(0, overshoot), p1[1] + uy * rng.uniform(0, overshoot))
    steps = max(2, int(length / 70))
    pts = []
    for i in range(steps + 1):
        t = i / steps
        # Bow the stroke a little (one sideways bend) plus small noise.
        bow = math.sin(t * math.pi) * amp * 0.8
        pts.append(
            (
                a[0] + (b[0] - a[0]) * t - uy * bow + jitter(rng, amp * 0.5),
                a[1] + (b[1] - a[1]) * t + ux * bow + jitter(rng, amp * 0.5),
            )
        )
    return smooth(pts)


def ellipse(cx, cy, rx, ry, rng, amp=5.0):
    """A wobbly ellipse drawn as one stroke that overshoots where it started."""
    start = rng.uniform(0, math.tau)
    sweep = math.tau + 0.35
    steps = 20
    pts = []
    for i in range(steps + 1):
        a = start + sweep * i / steps
        grow = 1 + 0.03 * (i / steps)  # the pen drifts outward as it comes round again
        pts.append(
            (
                cx + math.cos(a) * (rx + jitter(rng, amp)) * grow,
                cy + math.sin(a) * (ry + jitter(rng, amp)) * grow,
            )
        )
    return smooth(pts)


def stroke(d, color, width=STROKE, opacity=1.0):
    return (
        f'<path d="{d}" fill="none" stroke="{color}" stroke-width="{width}" '
        f'stroke-linecap="round" stroke-linejoin="round" opacity="{opacity}"/>'
    )


def rectangle(x, y, w, h, rng, color):
    """Four strokes, drawn twice with different wobble, the way Rough.js draws a box."""
    out = []
    for _ in range(2):
        corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
        for i in range(4):
            out.append(stroke(line(corners[i], corners[(i + 1) % 4], rng), color))
    return out


def hachure(clip_id, cx, cy, rx, ry, rng, color):
    """Slanted fill lines inside an ellipse, clipped to it."""
    lines = []
    gap = 44
    x = cx - rx - ry
    while x < cx + rx + ry:
        lines.append(stroke(line((x, cy + ry + 10), (x + ry * 1.6, cy - ry - 10), rng, amp=3, overshoot=0), color, 14))
        x += gap
    return (
        [f'<clipPath id="{clip_id}"><ellipse cx="{cx}" cy="{cy}" rx="{rx}" ry="{ry}"/></clipPath>']
        + [f'<g clip-path="url(#{clip_id})">']
        + lines
        + ["</g>"]
    )


def arrow(points, rng, color):
    """An elbow arrow: a wobbly polyline with a two-stroke head."""
    out = []
    for a, b in zip(points, points[1:]):
        out.append(stroke(line(a, b, rng, amp=4, overshoot=4), color))
    (x0, y0), (x1, y1) = points[-2], points[-1]
    ang = math.atan2(y1 - y0, x1 - x0)
    for side in (-1, 1):
        wing = (x1 - math.cos(ang + side * 0.5) * 80, y1 - math.sin(ang + side * 0.5) * 80)
        out.append(stroke(line((x1, y1), wing, rng, amp=3, overshoot=0), color))
    return out


def build_svg():
    rng = random.Random(20260)
    body = []
    body.append(
        """<defs>
<filter id="shadow" x="-20%" y="-20%" width="140%" height="150%">
<feGaussianBlur in="SourceAlpha" stdDeviation="14"/>
<feOffset dy="10" result="blur"/>
<feComponentTransfer><feFuncA type="linear" slope="0.28"/></feComponentTransfer>
<feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge>
</filter>
</defs>"""
    )
    # The usual macOS icon grid: an 824 px rounded square centred on the 1024 px canvas.
    body.append(
        '<rect x="100" y="100" width="824" height="824" rx="185" fill="#fffdf8" '
        'stroke="#e9e4d8" stroke-width="3" filter="url(#shadow)"/>'
    )
    body += hachure("e", 690, 668, 140, 108, rng, GREEN_LIGHT)
    body += rectangle(235, 285, 300, 230, rng, VIOLET)
    ell = ellipse(690, 668, 140, 108, rng)
    body.append(stroke(ell, GREEN))
    body.append(stroke(ellipse(690, 668, 140, 108, rng), GREEN, 18, 0.55))
    body += arrow([(385, 540), (385, 668), (528, 668)], rng, INK)
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">\n'
        + "\n".join(body)
        + "\n</svg>\n"
    )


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


def write_icns(path, pngs):
    """An .icns file is a header and a list of PNG-compressed images; no Apple tools needed."""
    chunks = b"".join(
        code + struct.pack(">I", 8 + len(pngs[size])) + pngs[size] for size, code in ICNS_TYPES
    )
    path.write_bytes(b"icns" + struct.pack(">I", 8 + len(chunks)) + chunks)


def main():
    if not shutil.which("rsvg-convert"):
        sys.exit("make-icon: rsvg-convert not found (install librsvg)")
    ASSETS.mkdir(exist_ok=True)
    svg_path = ASSETS / "icon.svg"
    svg_path.write_text(build_svg())
    print(f"Wrote {svg_path.relative_to(ROOT)}")

    pngs = {}
    with tempfile.TemporaryDirectory() as tmp:
        for size in sorted({s for s, _ in ICNS_TYPES}):
            out = pathlib.Path(tmp) / f"{size}.png"
            subprocess.run(
                ["rsvg-convert", "-w", str(size), "-h", str(size), "-o", str(out), str(svg_path)], check=True
            )
            pngs[size] = out.read_bytes()
    (ASSETS / "icon-512.png").write_bytes(pngs[512])
    print("Wrote assets/icon-512.png")
    write_icns(ASSETS / "AppIcon.icns", pngs)
    print("Wrote assets/AppIcon.icns")


if __name__ == "__main__":
    main()
