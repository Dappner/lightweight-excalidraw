#!/usr/bin/env python3
"""Generates tests/fixtures/synthetic/*.excalidraw: small drawings that exercise every renderer feature.

Usage: python3 crates/render/tools/synthetic/gen_synth.py tests/fixtures/synthetic
Then: scripts/reference.sh synthetic/shapes synthetic/lines-arrows synthetic/text synthetic/freedraw synthetic/images synthetic/frames synthetic/diagram
(the fixtures use fixed random seeds, so regenerating produces identical files).
"""
import json, math, os, random, sys

OUT = sys.argv[1] if len(sys.argv) > 1 else "."
_ids = [0]

def nid(prefix="e"):
    _ids[0] += 1
    return f"{prefix}{_ids[0]:03d}"

def seed():
    return random.randint(1, 2**31 - 1)

def base(kind, x, y, w, h, **kw):
    e = {
        "id": kw.pop("id", None) or nid(), "type": kind, "x": x, "y": y, "width": w, "height": h,
        "angle": 0, "strokeColor": "#1e1e1e", "backgroundColor": "transparent", "fillStyle": "solid",
        "strokeWidth": 2, "strokeStyle": "solid", "roughness": 1, "opacity": 100, "groupIds": [],
        "frameId": None, "roundness": None, "seed": seed(), "version": 1, "versionNonce": seed(),
        "isDeleted": False, "boundElements": None, "updated": 1, "link": None, "locked": False,
    }
    e.update(kw)
    return e

def rect(x, y, w, h, **kw):
    return base("rectangle", x, y, w, h, **kw)

def ellipse(x, y, w, h, **kw):
    return base("ellipse", x, y, w, h, **kw)

def diamond(x, y, w, h, **kw):
    return base("diamond", x, y, w, h, **kw)

def linear(kind, x, y, points, **kw):
    xs = [p[0] for p in points]; ys = [p[1] for p in points]
    e = base(kind, x, y, max(xs) - min(xs), max(ys) - min(ys), **kw)
    e.update({"points": points, "lastCommittedPoint": None, "startBinding": None, "endBinding": None,
              "startArrowhead": kw.get("startArrowhead"), "endArrowhead": kw.get("endArrowhead")})
    if kind == "arrow":
        e.setdefault("elbowed", False)
    return e

def text(x, y, s, size=20, family=5, align="left", valign="top", container=None, w=None, h=None, **kw):
    line_height = {5: 1.25, 1: 1.25, 3: 1.2, 6: 1.25, 7: 1.15, 8: 1.25, 9: 1.15, 2: 1.15}.get(family, 1.25)
    lines = s.split("\n")
    width = w if w is not None else max(len(l) for l in lines) * size * 0.55
    height = h if h is not None else len(lines) * size * line_height
    e = base("text", x, y, width, height, **kw)
    e.update({"text": s, "originalText": s, "fontSize": size, "fontFamily": family, "textAlign": align,
              "verticalAlign": valign, "containerId": container, "autoResize": True, "lineHeight": line_height})
    return e

def freedraw(x, y, pts, pressures=None, simulate=True, **kw):
    xs = [p[0] for p in pts]; ys = [p[1] for p in pts]
    e = base("freedraw", x, y, max(xs) - min(xs), max(ys) - min(ys), **kw)
    e.update({"points": pts, "pressures": pressures if pressures is not None else [], "simulatePressure": simulate,
              "lastCommittedPoint": pts[-1]})
    return e

def scene(elements, bg="#ffffff"):
    return {"type": "excalidraw", "version": 2, "source": "synthetic", "elements": elements,
            "appState": {"viewBackgroundColor": bg, "gridSize": None}, "files": {}}

def save(name, elements, bg="#ffffff"):
    with open(os.path.join(OUT, name + ".excalidraw"), "w") as f:
        json.dump(scene(elements, bg), f, indent=1)

# ---------------------------------------------------------------- shapes
def shapes():
    random.seed(1001)
    els = []
    colors = {"solid": "#ffc9c9", "hachure": "#a5d8ff", "cross-hatch": "#b2f2bb", "zigzag": "#ffec99"}
    x0 = 20
    # fill styles on rectangles, sharp and rounded
    for row, rnd in enumerate((None, {"type": 3})):
        for i, (fs, col) in enumerate(colors.items()):
            els.append(rect(x0 + i * 170, 20 + row * 130, 150, 100, fillStyle=fs, backgroundColor=col,
                            strokeColor="#e03131", roundness=rnd))
    # ellipses and diamonds with each fill style
    for i, (fs, col) in enumerate(colors.items()):
        els.append(ellipse(x0 + i * 170, 290, 150, 100, fillStyle=fs, backgroundColor=col, strokeColor="#2f9e44",
                           roundness={"type": 2}))
        els.append(diamond(x0 + i * 170, 410, 150, 100, fillStyle=fs, backgroundColor=col, strokeColor="#1971c2",
                           roundness={"type": 2} if i % 2 else None))
    # stroke widths, styles, roughness, opacity
    y = 540
    for i, sw in enumerate((1, 2, 4)):
        els.append(rect(x0 + i * 100, y, 80, 60, strokeWidth=sw, backgroundColor="#d0bfff"))
    els.append(rect(x0 + 310, y, 90, 60, strokeStyle="dashed", strokeWidth=2))
    els.append(rect(x0 + 410, y, 90, 60, strokeStyle="dotted", strokeWidth=2))
    els.append(ellipse(x0 + 520, y, 90, 60, strokeStyle="dashed", strokeWidth=1))
    els.append(diamond(x0 + 620, y - 10, 90, 80, strokeStyle="dotted", strokeWidth=4, roundness=None))
    y = 640
    for i, r in enumerate((0, 1, 2)):
        els.append(rect(x0 + i * 120, y, 100, 70, roughness=r, backgroundColor="#ffd8a8", fillStyle="hachure"))
        els.append(ellipse(x0 + 370 + i * 120, y, 100, 70, roughness=r, backgroundColor="#ffd8a8", fillStyle="cross-hatch"))
    # opacity, rotation, tiny shapes
    els.append(rect(x0 + 740, y, 100, 70, opacity=40, backgroundColor="#ff8787", strokeColor="#c92a2a"))
    els.append(rect(x0 + 700, y + 20, 100, 70, opacity=40, backgroundColor="#74c0fc", strokeColor="#1864ab"))
    y = 760
    els.append(rect(x0, y, 120, 70, angle=0.5, backgroundColor="#c5f6fa", strokeColor="#0b7285", roundness={"type": 3}))
    els.append(ellipse(x0 + 160, y, 120, 70, angle=-0.4, backgroundColor="#fcc2d7", fillStyle="hachure"))
    els.append(diamond(x0 + 320, y, 120, 80, angle=0.3, backgroundColor="#d8f5a2", fillStyle="zigzag"))
    for i, s in enumerate((4, 8, 12, 18, 30)):
        els.append(rect(x0 + 480 + i * 50, y, s, s, backgroundColor="#e599f7", roundness={"type": 3} if i % 2 else None))
        els.append(ellipse(x0 + 480 + i * 50, y + 45, s, s, backgroundColor="#e599f7"))
    return els

# ---------------------------------------------------------------- lines and arrows
def lines():
    random.seed(1002)
    els = []
    # polylines and curves
    els.append(linear("line", 20, 40, [[0, 0], [80, 50], [160, 0], [240, 60]], strokeColor="#e03131"))
    els.append(linear("line", 300, 40, [[0, 0], [80, 50], [160, 0], [240, 60]], strokeColor="#1971c2", roundness={"type": 2}))
    els.append(linear("line", 580, 40, [[0, 0], [60, -20], [120, 30], [180, 10]], strokeColor="#2f9e44", roundness={"type": 2}, strokeStyle="dashed"))
    # closed shapes made of lines
    els.append(linear("line", 20, 140, [[0, 0], [120, 10], [90, 90], [10, 70], [0, 0]], backgroundColor="#ffec99", fillStyle="solid", strokeColor="#f08c00"))
    els.append(linear("line", 180, 140, [[0, 0], [120, 10], [90, 90], [10, 70], [0, 0]], backgroundColor="#a5d8ff", fillStyle="hachure", strokeColor="#1971c2"))
    els.append(linear("line", 340, 140, [[0, 0], [80, -10], [120, 40], [60, 90], [-10, 50], [0, 0]], backgroundColor="#b2f2bb", fillStyle="solid", strokeColor="#2f9e44", roundness={"type": 2}))
    els.append(linear("line", 520, 150, [[0, 0], [150, 0]], strokeStyle="dotted", strokeWidth=3))
    els.append(linear("line", 520, 180, [[0, 0], [150, 20]], strokeStyle="dashed", strokeWidth=1))
    els.append(linear("line", 520, 210, [[0, 0], [150, -20]], strokeWidth=4, roughness=2))
    # arrowheads, end and start
    heads = ["arrow", "bar", "circle", "circle_outline", "triangle", "triangle_outline", "diamond", "diamond_outline",
             "crowfoot_one", "crowfoot_many", "crowfoot_one_or_many", None]
    for i, h in enumerate(heads):
        x = 20 + (i % 4) * 230
        y = 290 + (i // 4) * 90
        els.append(linear("arrow", x, y, [[0, 0], [190, 20]], endArrowhead=h, startArrowhead=None if i % 3 else "circle",
                          backgroundColor="transparent"))
    # arrow variants
    y = 580
    els.append(linear("arrow", 20, y, [[0, 0], [90, -40], [180, 20], [260, -30]], endArrowhead="arrow", roundness={"type": 2}))
    els.append(linear("arrow", 320, y, [[0, 0], [190, 0]], endArrowhead="triangle", strokeStyle="dashed", strokeColor="#e03131"))
    els.append(linear("arrow", 560, y, [[0, 0], [190, 0]], endArrowhead="arrow", startArrowhead="arrow", strokeStyle="dotted", strokeWidth=3, strokeColor="#1971c2"))
    els.append(linear("arrow", 20, y + 70, [[0, 0], [100, 0], [100, 60], [200, 60]], endArrowhead="arrow", elbowed=True, strokeColor="#2f9e44"))
    els.append(linear("arrow", 260, y + 70, [[0, 0], [60, 20]], endArrowhead="arrow", strokeWidth=1))  # short arrow: scaled head
    els.append(linear("arrow", 360, y + 70, [[0, 0], [30, 8]], endArrowhead="diamond", strokeWidth=2))
    els.append(linear("arrow", 440, y + 70, [[0, 0], [40, 20]], endArrowhead="triangle_outline", backgroundColor="transparent"))
    els.append(linear("arrow", 540, y + 100, [[0, 0], [150, -90]], endArrowhead="arrow", angle=0.2))
    # labelled arrow (bound text)
    aid = nid("arrow")
    label_w, label_h = 62.0, 25.0
    a = linear("arrow", 20, y + 190, [[0, 0], [300, 0]], endArrowhead="arrow", id=aid, strokeColor="#e8590c")
    a["boundElements"] = [{"type": "text", "id": aid + "t"}]
    t = text(20 + 150 - label_w / 2, y + 190 - label_h / 2, "label", size=20, container=aid, align="center", valign="middle",
             w=label_w, h=label_h, id=aid + "t")
    els += [a, t]
    return els

# ---------------------------------------------------------------- text
def texts():
    random.seed(1003)
    els = []
    sample = "The quick brown fox 0123 jumps"
    for i, fam in enumerate((5, 1, 6, 7, 8, 3, 9, 2)):
        els.append(text(20, 20 + i * 44, f"{sample} [{fam}]", size=22, family=fam))
    # alignment inside fixed-width boxes
    for i, al in enumerate(("left", "center", "right")):
        bx = 520 + i * 200
        els.append(rect(bx, 20, 180, 90, strokeColor="#adb5bd", strokeStyle="dashed", strokeWidth=1))
        els.append(text(bx if al == "left" else (bx + 90 - 60 if al == "center" else bx + 180 - 120), 30,
                        "multi\nline text\nalign " + al, size=18, align=al, w=120 if al != "center" else 120, h=67.5))
    # container-bound text (rectangle, ellipse, diamond)
    def labelled(shape, x, y, w, h, label, fam=5, size=20):
        sid = nid("c")
        lines_ = label.split("\n")
        tw = max(len(l) for l in lines_) * size * 0.55
        th = len(lines_) * size * 1.25
        s = shape(x, y, w, h, id=sid, roundness={"type": 3} if shape is rect else None)
        s["boundElements"] = [{"type": "text", "id": sid + "t"}]
        t = text(x + (w - tw) / 2, y + (h - th) / 2, label, size=size, family=fam, container=sid, align="center",
                 valign="middle", w=tw, h=th, id=sid + "t")
        return [s, t]
    els += labelled(rect, 20, 400, 200, 80, "In a rectangle")
    els += labelled(ellipse, 260, 400, 200, 80, "In an ellipse")
    els += labelled(diamond, 500, 390, 200, 100, "Diamond")
    els += labelled(rect, 740, 400, 120, 80, "Two\nlines", size=22)
    # rotation, opacity, colours, sizes
    els.append(text(60, 540, "Rotated text", size=28, angle=-0.35, strokeColor="#e03131"))
    els.append(text(320, 540, "Half opacity", size=28, opacity=50, strokeColor="#1971c2"))
    els.append(text(560, 540, "Big", size=64, strokeColor="#2f9e44"))
    els.append(text(20, 640, "tiny text 10px, small 12px, 14px", size=12))
    els.append(text(20, 670, "Symbols: ▶ ▾ ✓ ✕ → − · × – — ‹ ›", size=20))
    els.append(text(20, 710, "Ünïcödé: é à ñ ü ß ø å œ", size=20))
    els.append(text(420, 640, "Centered line 1\nand a longer line 2", size=18, align="center", w=180, h=45))
    return els

# ---------------------------------------------------------------- freedraw
def freedraws():
    random.seed(1004)
    els = []

    def wave(n, amp, length):
        return [[i * length / (n - 1), math.sin(i / (n - 1) * math.pi * 3) * amp + random.uniform(-1, 1)] for i in range(n)]

    pts = wave(40, 30, 220)
    els.append(freedraw(20, 60, pts, simulate=True, strokeColor="#e03131"))
    pts = wave(40, 25, 220)
    els.append(freedraw(280, 60, pts, pressures=[0.2 + 0.6 * math.sin(i / 39 * math.pi) for i in range(40)], simulate=False, strokeColor="#1971c2"))
    els.append(freedraw(540, 60, wave(30, 20, 200), strokeWidth=1, simulate=True, strokeColor="#2f9e44"))
    els.append(freedraw(540, 110, wave(30, 20, 200), strokeWidth=4, simulate=True, strokeColor="#f08c00"))
    # a closed loop with fill
    loop = [[60 * math.cos(t) + random.uniform(-1.5, 1.5), 45 * math.sin(t) + random.uniform(-1.5, 1.5)]
            for t in [i / 40 * 2 * math.pi for i in range(41)]]
    loop[-1] = list(loop[0])
    els.append(freedraw(80, 240, [[p[0] + 60, p[1] + 45] for p in loop], simulate=True, backgroundColor="#ffec99", fillStyle="solid", strokeColor="#f08c00"))
    els.append(freedraw(280, 240, [[p[0] + 60, p[1] + 45] for p in loop], simulate=True, backgroundColor="#a5d8ff", fillStyle="hachure", strokeColor="#1971c2"))
    # dot, tiny stroke, two points, rotated and translucent
    els.append(freedraw(520, 250, [[0, 0]], simulate=True, strokeColor="#862e9c"))
    els.append(freedraw(560, 250, [[0, 0], [2, 1]], simulate=True, strokeColor="#862e9c"))
    els.append(freedraw(600, 250, [[0, 0], [30, 10]], simulate=True, strokeColor="#862e9c"))
    els.append(freedraw(300, 380, wave(40, 20, 200), simulate=True, angle=0.4, opacity=60, strokeColor="#0b7285"))
    sig = []
    for i in range(80):
        t = i / 79 * 6 * math.pi
        sig.append([t * 14 + 8 * math.sin(t * 2), 24 * math.cos(t) * (1 - i / 120)])
    els.append(freedraw(20, 440, sig, simulate=True, strokeWidth=2, strokeColor="#1e1e1e"))
    return els

# ---------------------------------------------------------------- images
def images():
    import base64
    random.seed(1005)
    here = os.path.dirname(os.path.abspath(__file__))
    files = {}
    for fid, path, mime in (("png1", os.path.join(here, "img.png"), "image/png"), ("jpg1", os.path.join(here, "img.jpg"), "image/jpeg")):
        with open(path, "rb") as f:
            data = base64.b64encode(f.read()).decode()
        files[fid] = {"mimeType": mime, "id": fid, "dataURL": f"data:{mime};base64,{data}", "created": 1, "lastRetrieved": 1}

    def image(x, y, w, h, fid, **kw):
        e = base("image", x, y, w, h, **kw)
        e.update({"status": "saved", "fileId": fid, "scale": kw.get("scale", [1, 1]), "crop": kw.get("crop")})
        return e

    els = [
        image(20, 20, 160, 100, "png1"),
        image(200, 20, 160, 100, "png1", roundness={"type": 3}),
        image(380, 20, 160, 100, "png1", scale=[-1, 1]),
        image(560, 20, 160, 100, "png1", angle=0.3, opacity=60),
        image(20, 160, 120, 120, "jpg1"),
        image(160, 160, 120, 120, "jpg1", roundness={"type": 3}, scale=[1, -1]),
        image(300, 160, 80, 120, "png1", crop={"x": 40, "y": 0, "width": 80, "height": 100, "naturalWidth": 160, "naturalHeight": 100}),
        image(400, 160, 120, 80, "png1", strokeColor="#e03131"),
        rect(15, 155, 130, 130, strokeColor="#adb5bd", strokeStyle="dashed", strokeWidth=1),
    ]
    return els, files

# ---------------------------------------------------------------- frames
def frames():
    random.seed(1006)
    els = []
    for i, (fx, name) in enumerate(((20, "Frame A"), (360, "Frame B"))):
        fid = nid("frame")
        f = base("frame", fx, 40, 300, 200, id=fid, strokeColor="#bbbbbb", roughness=0)
        f["name"] = name
        els.append(f)
        # children that stick out of the frame get clipped
        els.append(rect(fx + 20, 60, 150, 90, frameId=fid, backgroundColor="#a5d8ff", fillStyle="hachure", strokeColor="#1971c2"))
        els.append(ellipse(fx + 200, 150, 160, 110, frameId=fid, backgroundColor="#ffc9c9", strokeColor="#e03131"))
        els.append(text(fx + 30, 180, "Clipped by the frame border", size=22, frameId=fid))
        els.append(linear("arrow", fx + 40, 120, [[0, 0], [380, 60]], frameId=fid, endArrowhead="arrow", strokeColor="#2f9e44"))
    # an element outside any frame, overlapping the first frame
    els.append(rect(260, 190, 120, 80, backgroundColor="#ffec99", strokeColor="#f08c00"))
    return els

# ---------------------------------------------------------------- diagram
def diagram():
    """A realistic, busy drawing (~180 elements): a labelled flowchart with bound arrows, arrow labels,
    sections, notes and a legend. The benchmarks drag `node-2-3` in it."""
    random.seed(1007)
    els = []
    fills = ["#a5d8ff", "#b2f2bb", "#ffec99", "#ffc9c9", "#d0bfff", "#99e9f2"]
    strokes = ["#1971c2", "#2f9e44", "#f08c00", "#e03131", "#6741d9", "#0c8599"]
    words = ["Ingest", "Validate", "Parse", "Enrich", "Route", "Queue", "Store", "Index", "Notify", "Render",
             "Cache", "Retry", "Audit", "Export", "Merge", "Split", "Score", "Review", "Publish", "Archive",
             "Fetch", "Decode", "Resize", "Upload", "Sync", "Batch", "Sign", "Verify", "Report", "Done"]
    cols, rows, cw, rh, x0, y0 = 6, 5, 230, 150, 60, 140
    els.append(text(x0, 40, "Processing pipeline", size=36))
    els.append(text(x0, 90, "synthetic fixture: shapes, bound labels and arrows, sections, notes", size=16,
                    strokeColor="#868e96"))
    # section backgrounds behind each pair of rows
    for i, (r0, r1, name) in enumerate(((0, 1, "Input"), (2, 3, "Core"), (4, 4, "Output"))):
        sy = y0 + r0 * rh - 20
        els.append(rect(x0 - 30, sy, cols * cw + 20, (r1 - r0 + 1) * rh, backgroundColor=["#f8f9fa", "#fff9db", "#ebfbee"][i],
                        strokeColor="#ced4da", strokeStyle="dashed", strokeWidth=1, roundness={"type": 3}))
        els.append(text(x0 + cols * cw - 120, sy + 8, name, size=16, strokeColor="#868e96"))
    shapes_ = {}
    for r in range(rows):
        for c in range(cols):
            sid = f"node-{r}-{c}"
            kind = (rect, rect, ellipse, rect, diamond, rect)[(r + c) % 6]
            w, h = (150, 80) if kind is not diamond else (160, 100)
            x, y = x0 + c * cw, y0 + r * rh + (80 - h) / 2
            k = (r * cols + c) % 6
            s = kind(x, y, w, h, id=sid, backgroundColor=fills[k], strokeColor=strokes[k],
                     fillStyle=("solid", "hachure", "cross-hatch")[(r + 2 * c) % 3],
                     roundness={"type": 3} if kind is rect else ({"type": 2} if kind is diamond else None))
            label = words[r * cols + c]
            tw, th = len(label) * 20 * 0.55, 25
            t = text(x + (w - tw) / 2, y + (h - th) / 2, label, size=20, container=sid, align="center",
                     valign="middle", w=tw, h=th, id=sid + "-t")
            s["boundElements"] = [{"type": "text", "id": t["id"]}]
            shapes_[(r, c)] = s
            els += [s, t]

    def connect(a, b, label=None, **kw):
        sa, sb = shapes_[a], shapes_[b]
        if a[0] == b[0]:  # same row: right edge to left edge
            sx, sy = sa["x"] + sa["width"] + 5, sa["y"] + sa["height"] / 2
            ex, ey = sb["x"] - 5, sb["y"] + sb["height"] / 2
        else:  # next row: bottom to top
            sx, sy = sa["x"] + sa["width"] / 2, sa["y"] + sa["height"] + 5
            ex, ey = sb["x"] + sb["width"] / 2, sb["y"] - 5
        aid = nid("a")
        pts = [[0, 0], [ex - sx, ey - sy]]
        if a[0] != b[0] and a[1] != b[1]:
            pts = [[0, 0], [0, (ey - sy) / 2], [ex - sx, (ey - sy) / 2], [ex - sx, ey - sy]]
        arrow = linear("arrow", sx, sy, pts, id=aid, endArrowhead="arrow", roundness={"type": 2},
                       startBinding={"elementId": sa["id"], "focus": 0, "gap": 5},
                       endBinding={"elementId": sb["id"], "focus": 0, "gap": 5}, **kw)
        arrow["x"], arrow["y"] = sx, sy
        sa["boundElements"].append({"type": "arrow", "id": aid})
        sb["boundElements"].append({"type": "arrow", "id": aid})
        els.append(arrow)
        if label:
            tw, th = len(label) * 16 * 0.55, 20
            mx, my = sx + pts[len(pts) // 2 - 1][0] / 2 + pts[len(pts) // 2][0] / 2, sy + pts[len(pts) // 2][1] / 2
            t = text(mx - tw / 2, my - th / 2, label, size=16, container=aid, align="center", valign="middle",
                     w=tw, h=th, id=aid + "-t")
            arrow["boundElements"] = [{"type": "text", "id": t["id"]}]
            els.append(t)

    labels = iter(["ok", "yes", "no", "retry", "async", "batch", "fail", "next", "done", "skip"])
    for r in range(rows):
        for c in range(cols - 1):
            connect((r, c), (r, c + 1), next(labels, None) if (r + c) % 3 == 0 else None,
                    strokeStyle=("solid", "dashed", "dotted")[(r + c) % 3])
        if r < rows - 1:
            connect((r, cols - 1), (r + 1, 0))
            connect((r, 2), (r + 1, 3), strokeColor="#868e96")
    # sticky notes with multi-line text
    for i in range(6):
        nx, ny = x0 + cols * cw + 20, y0 + i * 120
        note = rect(nx, ny, 200, 100, backgroundColor="#fff3bf", strokeColor="#f08c00", roughness=2, roundness={"type": 3})
        els.append(note)
        els.append(text(nx + 12, ny + 12, f"Note {i + 1}:\ncheck the {words[i * 5].lower()}\nstep first", size=16))
    # legend
    lx, ly = x0, y0 + rows * rh + 20
    els.append(text(lx, ly, "Legend", size=20))
    for i, (s, f) in enumerate(zip(strokes, fills)):
        els.append(rect(lx + i * 140, ly + 36, 30, 30, backgroundColor=f, strokeColor=s))
        els.append(text(lx + i * 140 + 40, ly + 40, f"stage {i + 1}", size=16))
    els.append(linear("line", lx, ly + 90, [[0, 0], [cols * cw, 0]], strokeColor="#ced4da", strokeWidth=1))
    # a few freehand marks and a circled area
    els.append(freedraw(x0 + 2 * cw - 30, y0 + 2 * rh - 30, [[110 * math.cos(t) + random.uniform(-2, 2) + 110,
                                                               70 * math.sin(t) + random.uniform(-2, 2) + 70]
                                                              for t in [i / 50 * 2 * math.pi for i in range(51)]],
                        strokeColor="#e03131"))
    els.append(text(x0 + 2 * cw + 200, y0 + 2 * rh - 40, "hot path", size=20, strokeColor="#e03131", angle=-0.2))
    return els

os.makedirs(OUT, exist_ok=True)
save("shapes", shapes())
save("lines-arrows", lines())
save("text", texts())
save("freedraw", freedraws())
els, files = images()
sc = scene(els); sc["files"] = files
with open(os.path.join(OUT, "images.excalidraw"), "w") as f:
    json.dump(sc, f, indent=1)
save("frames", frames())
save("diagram", diagram())
print("wrote synthetic fixtures to", OUT)
