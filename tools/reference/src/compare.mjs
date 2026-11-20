// Compare our renderer (crates/exrender) against the Excalidraw reference PNGs.
// Usage: node src/compare.mjs [--skip-render] [--strict] [fixture...]   (or scripts/compare.sh)
//   --strict  exit 3 on a size mismatch, 4 when a fixture's tiles score exceeds its tolerance
//             (or it has none) in tests/reference/tolerances.json
//
// For each fixture:
//   1. cargo run --release --bin exrender -- tests/fixtures/<name>.excalidraw out/compare/<name>.ours.png --scale 2
//   2. out/compare/<name>.side.png   reference | ours | heat map of the blurred difference
//      out/compare/<name>.diff.png   raw pixelmatch diff (red = mismatching pixel)
//   3. a score table on stdout, appended to out/compare/scores.txt (and out/compare/scores.json)
//
// Scores (lower is better, 0 = identical):
//   mismatch %  pixelmatch (threshold 0.1) mismatching pixels / total pixels of the union canvas
//   tolerant    mean absolute RGB difference (0-100 %) after a ~3 px blur, so wobble that is
//               "close" to the reference is forgiven but missing/misplaced shapes are not
//   tiles       the regression metric shared with crates/render/tests/fixtures.rs (`block_diff`):
//               tiles of block x block px (tolerances.json) whose mean colour over white differs
//               by more than `threshold` levels (mean of the per-channel absolute differences)
// If the two images differ in size, both are placed top-left on a union canvas; the missing area is
// drawn magenta in the side-by-side and counts as fully mismatching. That is also reported loudly:
// a size mismatch means wrong bounds or padding, which makes every other number meaningless.
import fs from "node:fs";
import path from "node:path";
import { spawnSync, spawn } from "node:child_process";
import { PNG } from "pngjs";
import pixelmatch from "pixelmatch";
import { ROOT, REFERENCE_DIR, COMPARE_DIR, resolveFixtures, heartbeat } from "./common.mjs";

const TOLERANCES = JSON.parse(fs.readFileSync(path.join(REFERENCE_DIR, "tolerances.json"), "utf8"));

const SCALE = 2;
const BLUR_RADIUS = 3; // box radius in px, applied 3 times (~gaussian, sigma ~3.5 px)
const HEAT_GAIN = 2; // blurred diff (0-255) is multiplied by this before mapping to the heat ramp
const GAP = 12;
const MISSING = [255, 0, 255]; // magenta: pixels outside an image that is smaller than the union

const args = process.argv.slice(2);
const flags = new Set(args.filter((a) => a.startsWith("--")));
const names = args.filter((a) => !a.startsWith("--"));
for (const f of flags) {
  if (!["--skip-render", "--strict"].includes(f)) {
    console.error(`unknown option ${f}\nusage: compare.sh [--skip-render] [--strict] [fixture...]`);
    process.exit(2);
  }
}

function readPng(file) {
  return PNG.sync.read(fs.readFileSync(file));
}

/** Place `img` top-left on a w x h canvas. Pixels outside the image are flagged in `valid`. Composites alpha over white. */
function toCanvas(img, w, h) {
  const rgb = new Uint8Array(w * h * 3).fill(255);
  const valid = new Uint8Array(w * h);
  for (let y = 0; y < Math.min(h, img.height); y++) {
    for (let x = 0; x < Math.min(w, img.width); x++) {
      const s = (y * img.width + x) * 4;
      const d = y * w + x;
      const a = img.data[s + 3] / 255;
      for (let c = 0; c < 3; c++) rgb[d * 3 + c] = Math.round(img.data[s + c] * a + 255 * (1 - a));
      valid[d] = 1;
    }
  }
  return { rgb, valid, w, h };
}

/**
 * Mean colour over white of each block x block tile, as [r, g, b] per tile, row-major. Over white is
 * computed as premultiplied `c * a / 255 + 255 - a` without rounding, matching the Rust test's
 * premultiplied pixmaps up to their own rounding.
 */
function blockMeans(img, block) {
  const bw = Math.ceil(img.width / block);
  const bh = Math.ceil(img.height / block);
  const sums = new Float64Array(bw * bh * 4);
  for (let y = 0; y < img.height; y++) {
    for (let x = 0; x < img.width; x++) {
      const s = (y * img.width + x) * 4;
      const a = img.data[s + 3];
      const t = (Math.floor(y / block) * bw + Math.floor(x / block)) * 4;
      for (let c = 0; c < 3; c++) sums[t + c] += (img.data[s + c] * a) / 255 + 255 - a;
      sums[t + 3]++;
    }
  }
  return { sums, n: bw * bh };
}

/** The `tiles` score: tiles whose mean colours differ by more than the threshold. Same-size images only. */
function blockDiff(ref, ours) {
  const { block, threshold } = TOLERANCES;
  const A = blockMeans(ref, block);
  const B = blockMeans(ours, block);
  let count = 0;
  for (let t = 0; t < A.n; t++) {
    let d = 0;
    for (let c = 0; c < 3; c++) d += Math.abs(A.sums[t * 4 + c] / A.sums[t * 4 + 3] - B.sums[t * 4 + c] / B.sums[t * 4 + 3]);
    if (d / 3 > threshold) count++;
  }
  return count;
}

/** In-place 1D box blur along rows (stride 1) or columns, one channel as Float32Array. */
function boxPass(src, dst, w, h, r, horizontal) {
  const len = horizontal ? w : h;
  const lines = horizontal ? h : w;
  const step = horizontal ? 1 : w;
  const lineStep = horizontal ? w : 1;
  const inv = 1 / (2 * r + 1);
  for (let l = 0; l < lines; l++) {
    const base = l * lineStep;
    let sum = 0;
    // window [i-r, i+r], clamped at the edges
    for (let i = -r; i <= r; i++) sum += src[base + Math.min(len - 1, Math.max(0, i)) * step];
    for (let i = 0; i < len; i++) {
      dst[base + i * step] = sum * inv;
      sum += src[base + Math.min(len - 1, i + r + 1) * step] - src[base + Math.max(0, i - r) * step];
    }
  }
}

function blurChannel(plane, w, h) {
  let a = plane;
  let b = new Float32Array(plane.length);
  for (let pass = 0; pass < 3; pass++) {
    boxPass(a, b, w, h, BLUR_RADIUS, true);
    boxPass(b, a, w, h, BLUR_RADIUS, false);
  }
  return a;
}

function blurRgb(canvas) {
  const { rgb, w, h } = canvas;
  const planes = [];
  for (let c = 0; c < 3; c++) {
    const plane = new Float32Array(w * h);
    for (let i = 0; i < w * h; i++) plane[i] = rgb[i * 3 + c];
    planes.push(blurChannel(plane, w, h));
  }
  return planes;
}

/** White -> yellow -> red -> dark red ramp for v in [0,1]. */
function heat(v) {
  v = Math.min(1, Math.max(0, v));
  if (v < 0.5) {
    const t = v / 0.5; // white -> orange
    return [255, Math.round(255 - t * 100), Math.round(255 - t * 255)];
  }
  const t = (v - 0.5) / 0.5; // orange -> dark red
  return [Math.round(255 - t * 120), Math.round(155 - t * 155), 0];
}

// Tiny 3x5 glyphs for the panel labels.
const GLYPHS = {
  R: ["110", "101", "110", "101", "101"],
  E: ["111", "100", "110", "100", "111"],
  F: ["111", "100", "110", "100", "100"],
  O: ["111", "101", "101", "101", "111"],
  U: ["101", "101", "101", "101", "111"],
  S: ["111", "100", "111", "001", "111"],
  D: ["110", "101", "101", "101", "110"],
  I: ["111", "010", "010", "010", "111"],
  H: ["101", "101", "111", "101", "101"],
  A: ["010", "101", "111", "101", "101"],
  T: ["111", "010", "010", "010", "010"],
  " ": ["000", "000", "000", "000", "000"],
};

function drawLabel(out, ow, x0, y0, text, color) {
  const px = 4;
  let x = x0;
  // dark plate behind the label so it reads on any background
  const plateW = text.length * 4 * px + px;
  for (let y = y0 - px; y < y0 + 5 * px + px; y++) {
    for (let xx = x0 - px; xx < x0 - px + plateW + px; xx++) {
      const o = (y * ow + xx) * 4;
      out[o] = 40; out[o + 1] = 40; out[o + 2] = 40; out[o + 3] = 255;
    }
  }
  for (const ch of text) {
    const g = GLYPHS[ch] ?? GLYPHS[" "];
    for (let gy = 0; gy < 5; gy++) {
      for (let gx = 0; gx < 3; gx++) {
        if (g[gy][gx] !== "1") continue;
        for (let dy = 0; dy < px; dy++) {
          for (let dx = 0; dx < px; dx++) {
            const o = ((y0 + gy * px + dy) * ow + x + gx * px + dx) * 4;
            out[o] = color[0]; out[o + 1] = color[1]; out[o + 2] = color[2]; out[o + 3] = 255;
          }
        }
      }
    }
    x += 4 * px;
  }
}

function compareOne(fx) {
  const refFile = path.join(REFERENCE_DIR, fx.name + ".png");
  const oursFile = path.join(COMPARE_DIR, fx.name + ".ours.png");
  const ref = readPng(refFile);
  const ours = readPng(oursFile);
  const sizeMismatch = ref.width !== ours.width || ref.height !== ours.height;
  const w = Math.max(ref.width, ours.width);
  const h = Math.max(ref.height, ours.height);

  const A = toCanvas(ref, w, h);
  const B = toCanvas(ours, w, h);

  // pixelmatch on RGBA copies of the union canvas
  const toRgba = (c) => {
    const d = new Uint8Array(w * h * 4);
    for (let i = 0; i < w * h; i++) {
      d[i * 4] = c.rgb[i * 3]; d[i * 4 + 1] = c.rgb[i * 3 + 1]; d[i * 4 + 2] = c.rgb[i * 3 + 2]; d[i * 4 + 3] = 255;
    }
    return d;
  };
  const rgbaA = toRgba(A);
  const rgbaB = toRgba(B);
  const rawDiff = new PNG({ width: w, height: h });
  let mism = pixelmatch(rgbaA, rgbaB, rawDiff.data, w, h, { threshold: 0.1 });
  // pixels outside either image count as mismatching
  for (let i = 0; i < w * h; i++) {
    if (!A.valid[i] || !B.valid[i]) {
      // pixelmatch may already have counted it (white vs white padding would not be)
      if (rgbaA[i * 4] === rgbaB[i * 4] && rgbaA[i * 4 + 1] === rgbaB[i * 4 + 1] && rgbaA[i * 4 + 2] === rgbaB[i * 4 + 2]) mism++;
      rawDiff.data[i * 4] = 255; rawDiff.data[i * 4 + 1] = 0; rawDiff.data[i * 4 + 2] = 255; rawDiff.data[i * 4 + 3] = 255;
    }
  }
  const mismatchPct = (mism / (w * h)) * 100;

  // tolerant score + heat map
  const pa = blurRgb(A);
  const pb = blurRgb(B);
  const heatImg = new Uint8Array(w * h * 4);
  let total = 0;
  for (let i = 0; i < w * h; i++) {
    let d = 0;
    if (!A.valid[i] || !B.valid[i]) d = 255;
    else d = (Math.abs(pa[0][i] - pb[0][i]) + Math.abs(pa[1][i] - pb[1][i]) + Math.abs(pa[2][i] - pb[2][i])) / 3;
    total += d;
    const [r, g, b] = !A.valid[i] || !B.valid[i] ? MISSING : heat((d * HEAT_GAIN) / 255);
    heatImg[i * 4] = r; heatImg[i * 4 + 1] = g; heatImg[i * 4 + 2] = b; heatImg[i * 4 + 3] = 255;
  }
  const tolerant = (total / (w * h) / 255) * 100;

  // side-by-side: reference | ours | heat
  const ow = w * 3 + GAP * 2;
  const out = new PNG({ width: ow, height: h });
  for (let i = 0; i < out.data.length; i += 4) out.data.set([90, 90, 90, 255], i);
  const panel = (rgba, canvas, idx) => {
    const x0 = idx * (w + GAP);
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const s = (y * w + x) * 4;
        const o = (y * ow + x0 + x) * 4;
        const missing = canvas && !canvas.valid[y * w + x];
        out.data[o] = missing ? MISSING[0] : rgba[s];
        out.data[o + 1] = missing ? MISSING[1] : rgba[s + 1];
        out.data[o + 2] = missing ? MISSING[2] : rgba[s + 2];
        out.data[o + 3] = 255;
      }
    }
  };
  panel(rgbaA, A, 0);
  panel(rgbaB, B, 1);
  panel(heatImg, null, 2);
  drawLabel(out.data, ow, 16, 16, "REFERENCE", [120, 190, 255]);
  drawLabel(out.data, ow, w + GAP + 16, 16, "OURS", [120, 255, 150]);
  drawLabel(out.data, ow, 2 * (w + GAP) + 16, 16, "DIFF HEAT", [255, 140, 120]);
  fs.writeFileSync(path.join(COMPARE_DIR, fx.name + ".side.png"), PNG.sync.write(out));
  fs.writeFileSync(path.join(COMPARE_DIR, fx.name + ".diff.png"), PNG.sync.write(rawDiff));

  return {
    name: fx.name,
    ref: [ref.width, ref.height],
    ours: [ours.width, ours.height],
    sizeMismatch,
    mismatchPct,
    tolerant,
    tiles: sizeMismatch ? null : blockDiff(ref, ours),
    maxTiles: TOLERANCES.fixtures[fx.name]?.max ?? null,
    side: path.relative(ROOT, path.join(COMPARE_DIR, fx.name + ".side.png")),
  };
}

function sizeNote(r) {
  const dw = r.ours[0] - r.ref[0];
  const dh = r.ours[1] - r.ref[1];
  const parts = [];
  if (dw) parts.push(`width ${dw > 0 ? "+" : ""}${dw}px (${(dw / SCALE).toFixed(1)} scene units)`);
  if (dh) parts.push(`height ${dh > 0 ? "+" : ""}${dh}px (${(dh / SCALE).toFixed(1)} scene units)`);
  return (
    `SIZE MISMATCH ${r.name}: reference ${r.ref[0]}x${r.ref[1]}, ours ${r.ours[0]}x${r.ours[1]} -> ours ${parts.join(", ")}. ` +
    `Check element bounds (rotation, text, rough wobble) and the 10-unit export padding.`
  );
}

function formatTable(results) {
  const rows = results.map((r) => [
    r.name,
    `${r.ref[0]}x${r.ref[1]}`,
    `${r.ours[0]}x${r.ours[1]}`,
    r.sizeMismatch ? "MISMATCH" : "ok",
    r.mismatchPct.toFixed(2) + "%",
    r.tolerant.toFixed(2) + "%",
    `${r.tiles ?? "-"}/${r.maxTiles ?? "?"}`,
  ]);
  const head = ["fixture", "ref size", "our size", "size", "mismatch", "tolerant", "tiles/max"];
  const widths = head.map((h, i) => Math.max(h.length, ...rows.map((r) => r[i].length)));
  const line = (cols) => cols.map((c, i) => (i === 0 ? c.padEnd(widths[i]) : c.padStart(widths[i]))).join("  ");
  const lines = [line(head), widths.map((w) => "-".repeat(w)).join("  "), ...rows.map(line)];
  if (results.length > 1) {
    const avg = (k) => (results.reduce((s, r) => s + r[k], 0) / results.length).toFixed(2) + "%";
    lines.push(widths.map((w) => "-".repeat(w)).join("  "));
    lines.push(line(["mean", "", "", "", avg("mismatchPct"), avg("tolerant"), ""]));
  }
  return lines.join("\n");
}

async function main() {
  const fixtures = resolveFixtures(names);
  fs.mkdirSync(COMPARE_DIR, { recursive: true });

  const missingRef = fixtures.filter((f) => !fs.existsSync(path.join(REFERENCE_DIR, f.name + ".png")));
  if (missingRef.length) {
    console.error(`missing reference PNG for: ${missingRef.map((f) => f.name).join(", ")}. Run scripts/reference.sh first.`);
    process.exit(1);
  }

  if (!flags.has("--skip-render")) {
    console.log("building exrender (cargo build --release --bin exrender)...");
    const stop = heartbeat("cargo build");
    const build = await new Promise((resolve) => {
      const p = spawn("cargo", ["build", "--release", "--bin", "exrender"], { cwd: ROOT, stdio: "inherit" });
      p.on("close", resolve);
    });
    stop();
    if (build !== 0) {
      console.error("cargo build failed");
      process.exit(1);
    }
  }

  const results = [];
  const failures = [];
  for (const fx of fixtures) {
    const t = Date.now();
    const oursFile = path.join(COMPARE_DIR, fx.name + ".ours.png");
    fs.mkdirSync(path.dirname(oursFile), { recursive: true });
    if (!flags.has("--skip-render")) {
      fs.rmSync(oursFile, { force: true });
      const run = spawnSync(
        "cargo",
        ["run", "--release", "-q", "--bin", "exrender", "--", path.relative(ROOT, fx.file), path.relative(ROOT, oursFile), "--scale", String(SCALE)],
        { cwd: ROOT, encoding: "utf8" },
      );
      if (run.status !== 0 || !fs.existsSync(oursFile)) {
        const msg = (run.stderr || run.stdout || "").trim().split("\n").slice(-3).join(" | ");
        console.error(`${fx.name}: exrender FAILED (exit ${run.status}): ${msg}`);
        failures.push(fx.name);
        continue;
      }
    } else if (!fs.existsSync(oursFile)) {
      console.error(`${fx.name}: no ${path.relative(ROOT, oursFile)} (drop --skip-render)`);
      failures.push(fx.name);
      continue;
    }
    const r = compareOne(fx);
    results.push(r);
    console.log(
      `${fx.name}: mismatch ${r.mismatchPct.toFixed(2)}%  tolerant ${r.tolerant.toFixed(2)}%  ` +
        `tiles ${r.tiles ?? "-"}/${r.maxTiles ?? "?"}  (${((Date.now() - t) / 1000).toFixed(1)}s)`,
    );
  }

  console.log("");
  const mismatches = results.filter((r) => r.sizeMismatch);
  for (const r of mismatches) console.log(sizeNote(r));
  if (mismatches.length) console.log("");

  if (results.length) {
    const table = formatTable(results);
    console.log(table);
    console.log("");
    for (const r of results) console.log(`  ${r.side}`);

    let rev = "";
    try {
      rev = spawnSync("git", ["rev-parse", "--short", "HEAD"], { cwd: ROOT, encoding: "utf8" }).stdout.trim();
    } catch {}
    const stamp = `# ${new Date().toISOString()}  git ${rev}  scale ${SCALE}  blur ~${BLUR_RADIUS}px\n`;
    fs.appendFileSync(
      path.join(COMPARE_DIR, "scores.txt"),
      stamp + table + "\n" + mismatches.map(sizeNote).join("\n") + (mismatches.length ? "\n" : "") + "\n",
    );
    fs.writeFileSync(path.join(COMPARE_DIR, "scores.json"), JSON.stringify({ git: rev, scale: SCALE, results }, null, 2) + "\n");
  }
  if (failures.length) {
    console.error(`\nFAILED: ${failures.join(", ")}`);
    process.exit(1);
  }
  if (flags.has("--strict") && mismatches.length) process.exit(3);
  const overTolerance = results.filter((r) => r.maxTiles === null || r.tiles > r.maxTiles);
  for (const r of overTolerance) {
    console.log(
      r.maxTiles === null
        ? `NO TOLERANCE ${r.name}: add it to tests/reference/tolerances.json`
        : `OVER TOLERANCE ${r.name}: ${r.tiles} tiles differ, max ${r.maxTiles} (tests/reference/tolerances.json)`,
    );
  }
  if (flags.has("--strict") && overTolerance.length) process.exit(4);
}

await main();
