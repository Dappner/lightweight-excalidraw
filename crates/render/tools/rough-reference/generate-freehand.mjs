// Captures perfect-freehand 1.2.0 outlines with the options Excalidraw 0.18.1 passes, for the
// Rust port's unit tests (crates/render/src/freedraw.rs).
//
//   pnpm run generate:freehand
import fs from "node:fs";
import { getStroke } from "perfect-freehand";

let state = 12345;
const rand = () => ((state = (state * 48271) % 2147483647) / 2147483647);

const wave = (n, amp, len) => Array.from({ length: n }, (_, i) => [(i * len) / (n - 1), Math.sin((i / (n - 1)) * Math.PI * 3) * amp + (rand() * 2 - 1)]);
const loop = (n, rx, ry) => {
  const pts = Array.from({ length: n + 1 }, (_, i) => { const t = (i / n) * 2 * Math.PI; return [rx * Math.cos(t) + (rand() - 0.5) * 3, ry * Math.sin(t) + (rand() - 0.5) * 3]; });
  pts[n] = [...pts[0]];
  return pts;
};

const cases = [
  { name: "wave-simulated", points: wave(40, 30, 220), simulatePressure: true, strokeWidth: 2, last: true },
  { name: "wave-simulated-open", points: wave(40, 30, 220), simulatePressure: true, strokeWidth: 2, last: false },
  { name: "wave-pressures", points: wave(40, 25, 220), pressures: Array.from({ length: 40 }, (_, i) => 0.2 + 0.6 * Math.sin((i / 39) * Math.PI)), simulatePressure: false, strokeWidth: 2, last: true },
  { name: "wave-thin", points: wave(30, 20, 200), simulatePressure: true, strokeWidth: 1, last: true },
  { name: "wave-thick", points: wave(30, 20, 200), simulatePressure: true, strokeWidth: 4, last: true },
  { name: "loop", points: loop(40, 60, 45), simulatePressure: true, strokeWidth: 2, last: true },
  { name: "single-point", points: [[0, 0]], simulatePressure: true, strokeWidth: 2, last: true },
  { name: "two-points-tiny", points: [[0, 0], [2, 1]], simulatePressure: true, strokeWidth: 2, last: true },
  { name: "two-points", points: [[0, 0], [30, 10]], simulatePressure: true, strokeWidth: 2, last: true },
  { name: "sharp-corners", points: [[0, 0], [40, 0], [40, 40], [0, 40], [0, 5], [30, 5]], simulatePressure: true, strokeWidth: 2, last: true },
];

const out = cases.map((c) => {
  const input = c.simulatePressure ? c.points : c.points.map(([x, y], i) => [x, y, c.pressures[i]]);
  const outline = getStroke(input, {
    simulatePressure: c.simulatePressure,
    size: c.strokeWidth * 4.25,
    thinning: 0.6,
    smoothing: 0.5,
    streamline: 0.5,
    easing: (t) => Math.sin((t * Math.PI) / 2),
    last: c.last,
  });
  return { ...c, outline };
});

fs.writeFileSync("../../tests/data/freehand_reference.json", JSON.stringify(out));
console.log(`wrote ${out.length} cases`);
