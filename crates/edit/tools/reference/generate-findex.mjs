// Replays random insertions with the real `fractional-indexing` package (the one Excalidraw 0.18.1
// uses for element `index`) and records every (a, b) -> key call for the Rust port's test.
import fs from "node:fs";
import { generateKeyBetween } from "fractional-indexing";

const out = process.argv[2];
// Small deterministic PRNG so the file is reproducible.
let state = 123456789;
const rnd = () => ((state = (Math.imul(state, 1664525) + 1013904223) >>> 0) / 2 ** 32);

const calls = [];
const record = (a, b) => {
  const key = generateKeyBetween(a, b);
  calls.push({ a, b, key });
  return key;
};
for (let round = 0; round < 6; round++) {
  const keys = [];
  for (let i = 0; i < 400; i++) {
    // Mostly append (what drawing does), sometimes insert between neighbours or at the front.
    const r = rnd();
    const pos = r < 0.6 ? keys.length : r < 0.7 ? 0 : Math.floor(rnd() * (keys.length + 1));
    const key = record(keys[pos - 1] ?? null, keys[pos] ?? null);
    keys.splice(pos, 0, key);
  }
  if (!keys.every((k, i) => i === 0 || keys[i - 1] < k)) throw new Error("not ordered");
}
fs.writeFileSync(out, JSON.stringify(calls));
console.log(`${calls.length} calls written to ${out}`);
