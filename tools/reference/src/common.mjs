import { fileURLToPath } from "node:url";
import path from "node:path";
import fs from "node:fs";

export const TOOL_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const ROOT = path.resolve(TOOL_DIR, "../..");
export const FIXTURES_DIR = path.join(ROOT, "tests/fixtures");
export const REFERENCE_DIR = path.join(ROOT, "tests/reference");
export const OUT_DIR = path.join(ROOT, "out");
export const COMPARE_DIR = path.join(OUT_DIR, "compare");

/** Recursively list *.excalidraw under dir, sorted. Returns [{name, file}], name = path without extension. */
export function listFixtures(dir = FIXTURES_DIR) {
  const out = [];
  const walk = (d) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (e.name.endsWith(".excalidraw")) {
        out.push({ name: path.relative(dir, p).slice(0, -".excalidraw".length), file: p });
      }
    }
  };
  walk(dir);
  return out.sort((a, b) => a.name.localeCompare(b.name));
}

/**
 * Resolve CLI fixture arguments: a name ("synthetic/diagram"), a file name, or a path, with or without
 * the .excalidraw extension. No arguments means every fixture.
 */
export function resolveFixtures(args) {
  const all = listFixtures();
  if (args.length === 0) return all;
  return args.map((a) => {
    const stem = a.replace(/\.excalidraw$/, "");
    const hit =
      all.find((f) => f.name === stem) ||
      all.find((f) => path.resolve(f.file) === path.resolve(stem + ".excalidraw")) ||
      all.find((f) => path.basename(f.name) === path.basename(stem));
    if (!hit) {
      console.error(`unknown fixture "${a}". Available: ${all.map((f) => f.name).join(", ")}`);
      process.exit(2);
    }
    return hit;
  });
}

/** Print a progress line about every `ms` while a long task runs. Returns a stop function. */
export function heartbeat(label, ms = 10000) {
  const t0 = Date.now();
  const timer = setInterval(() => {
    console.log(`[${label}] still working... ${Math.round((Date.now() - t0) / 1000)}s elapsed`);
  }, ms);
  return () => clearInterval(timer);
}
