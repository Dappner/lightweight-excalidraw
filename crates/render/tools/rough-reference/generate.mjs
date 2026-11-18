// Captures operation sequences from the real Rough.js (the version Excalidraw pins) so the Rust
// port in crates/render/src/rough can be tested for identical wobble.
//
//   pnpm install && pnpm run generate
import fs from "node:fs";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
// The CommonJS bundle: the ESM build uses extensionless imports that Node cannot resolve.
const rough = require("roughjs/bundled/rough.cjs.js");

const out = process.argv[2] ?? "rough_reference.json";
const gen = rough.generator();

// Excalidraw's generateRoughOptions, reduced to what varies in these cases.
const base = (o) => ({
  seed: 1234567,
  strokeWidth: 2,
  roughness: 1,
  fillWeight: (o.strokeWidth ?? 2) / 2,
  hachureGap: (o.strokeWidth ?? 2) * 4,
  preserveVertices: (o.roughness ?? 1) < 2,
  stroke: "#000000",
  ...o,
});

const cases = [
  { name: "rect-plain", call: "rectangle", args: [0, 0, 120, 310], options: base({ seed: 960414117, strokeWidth: 3 }) },
  { name: "rect-solid", call: "rectangle", args: [0, 0, 180, 60], options: base({ seed: 326066158, fill: "#ffc9c9", fillStyle: "solid" }) },
  { name: "rect-hachure", call: "rectangle", args: [0, 0, 150, 90], options: base({ seed: 42, fill: "#a5d8ff", fillStyle: "hachure" }) },
  { name: "rect-crosshatch", call: "rectangle", args: [0, 0, 100, 80], options: base({ seed: 77, fill: "#a5d8ff", fillStyle: "cross-hatch", strokeWidth: 1 }) },
  { name: "rect-zigzag", call: "rectangle", args: [0, 0, 100, 80], options: base({ seed: 99, fill: "#a5d8ff", fillStyle: "zigzag" }) },
  { name: "rect-dashed", call: "rectangle", args: [0, 0, 200, 50], options: base({ seed: 5, strokeWidth: 2.5, strokeLineDash: [8, 10], disableMultiStroke: true }) },
  { name: "rect-roughness2", call: "rectangle", args: [0, 0, 120, 80], options: base({ seed: 31337, roughness: 2, preserveVertices: false }) },
  { name: "rect-large-seed", call: "rectangle", args: [0, 0, 120, 80], options: base({ seed: 2147483000 }) },
  {
    name: "rounded-rect-path",
    call: "path",
    d: "M 30 0 L 170 0 Q 200 0, 200 30 L 200 70 Q 200 100, 170 100 L 30 100 Q 0 100, 0 70 L 0 30 Q 0 0, 30 0",
    options: base({ seed: 123456789, preserveVertices: true }),
  },
  {
    name: "rounded-rect-path-solid",
    call: "path",
    d: "M 30 0 L 170 0 Q 200 0, 200 30 L 200 70 Q 200 100, 170 100 L 30 100 Q 0 100, 0 70 L 0 30 Q 0 0, 30 0",
    options: base({ seed: 987654, preserveVertices: true, fill: "#b2f2bb", fillStyle: "solid" }),
  },
  {
    name: "rounded-rect-path-hachure",
    call: "path",
    d: "M 12 0 L 88 0 Q 100 0, 100 12 L 100 48 Q 100 60, 88 60 L 12 60 Q 0 60, 0 48 L 0 12 Q 0 0, 12 0",
    options: base({ seed: 555, preserveVertices: true, fill: "#ffec99", fillStyle: "hachure" }),
  },
  {
    name: "diamond-path",
    call: "path",
    d: "M 50 15 L 90 40 C 100 50, 100 50, 90 60 L 60 85 C 50 95, 50 95, 40 85 L 10 60 C 0 50, 0 50, 10 40 L 40 15 C 50 5, 50 5, 60 15",
    options: base({ seed: 4242, preserveVertices: true, fill: "#d0bfff", fillStyle: "solid" }),
  },
  { name: "ellipse-small-solid", call: "ellipse", args: [7, 7, 14, 14], options: base({ seed: 752494410, fill: "#69db7c", fillStyle: "solid", curveFitting: 1 }) },
  { name: "ellipse-plain", call: "ellipse", args: [100, 50, 200, 100], options: base({ seed: 8, curveFitting: 1 }) },
  { name: "ellipse-hachure", call: "ellipse", args: [60, 40, 120, 80], options: base({ seed: 91, fill: "#ffc9c9", fillStyle: "hachure", curveFitting: 1 }) },
  { name: "ellipse-roughness0", call: "ellipse", args: [60, 40, 120, 80], options: base({ seed: 91, roughness: 0, curveFitting: 1, fill: "#ffc9c9", fillStyle: "solid" }) },
  { name: "ellipse-dashed", call: "ellipse", args: [60, 40, 120, 80], options: base({ seed: 17, curveFitting: 1, strokeLineDash: [8, 10], disableMultiStroke: true }) },
  { name: "line-short", call: "linearPath", args: [[[0, 0], [0, 40]]], options: base({ seed: 945161047, strokeWidth: 3 }) },
  { name: "line-300", call: "linearPath", args: [[[0, 0], [300, 20]]], options: base({ seed: 278218446 }) },
  { name: "line-700", call: "linearPath", args: [[[0, 0], [700, 5]]], options: base({ seed: 1 }) },
  { name: "line-dashed", call: "linearPath", args: [[[0, 0], [0, 250]]], options: base({ seed: 278218446, strokeWidth: 1.5, strokeLineDash: [8, 9], disableMultiStroke: true }) },
  { name: "linear-path-3", call: "linearPath", args: [[[0, 0], [40, 60], [100, 30]]], options: base({ seed: 600 }) },
  { name: "polygon-solid", call: "polygon", args: [[[0, 0], [100, 10], [60, 80]]], options: base({ seed: 12, fill: "#a5d8ff", fillStyle: "solid" }) },
  { name: "polygon-hachure", call: "polygon", args: [[[0, 0], [100, 10], [60, 80]]], options: base({ seed: 12, fill: "#a5d8ff", fillStyle: "hachure", roughness: 1 }) },
  { name: "curve-4", call: "curve", args: [[[0, 0], [40, 50], [90, 30], [140, 80]]], options: base({ seed: 700 }) },
  { name: "curve-3", call: "curve", args: [[[0, 0], [50, 40], [100, 0]]], options: base({ seed: 701 }) },
  { name: "curve-2", call: "curve", args: [[[0, 0], [100, 40]]], options: base({ seed: 702 }) },
  { name: "curve-loop-solid", call: "curve", args: [[[0, 0], [60, 10], [60, 70], [0, 60], [1, 1]]], options: base({ seed: 703, fill: "#ffd8a8", fillStyle: "solid" }) },
  { name: "curve-loop-hachure", call: "curve", args: [[[0, 0], [60, 10], [60, 70], [0, 60], [1, 1]]], options: base({ seed: 704, fill: "#ffd8a8", fillStyle: "hachure" }) },
  { name: "arrow-head-line", call: "line", args: [10, 10, 30, 22], options: base({ seed: 55, roughness: 0.7, disableMultiStroke: false }) },
  { name: "arrowhead-polygon", call: "polygon", args: [[[100, 50], [88, 44], [88, 56]]], options: base({ seed: 56, roughness: 1, disableMultiStroke: true, preserveVertices: true, fill: "#000000", fillStyle: "solid" }) },
  { name: "circle-small", call: "circle", args: [20, 20, 12], options: base({ seed: 57, roughness: 0.5, disableMultiStroke: true, curveFitting: 1, fill: "#000000", fillStyle: "solid" }) },
];

const results = cases.map((c) => {
  const options = { ...c.options };
  if (options.fill === undefined) delete options.fill;
  let drawable;
  if (c.call === "path") drawable = gen.path(c.d, options);
  else drawable = gen[c.call](...c.args, options);
  return {
    name: c.name,
    call: c.call,
    args: c.args,
    d: c.d,
    options: c.options,
    shape: drawable.shape,
    sets: drawable.sets.map((s) => ({ type: s.type, ops: s.ops.map((o) => ({ op: o.op, data: o.data })) })),
  };
});

fs.writeFileSync(out, JSON.stringify(results));
console.log(`wrote ${results.length} cases to ${out}`);
