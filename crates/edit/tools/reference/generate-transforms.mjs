// Runs Excalidraw 0.18.1's own element code (resize, rotate, drag, binding) under node and records
// inputs and results for the Rust port's tests.
//
// It shallow-clones github.com/excalidraw/excalidraw at the tag v0.18.1 into a scratch directory
// (EXCALIDRAW_SRC, default ./.excalidraw-src, git-ignored), bundles `capture-transforms.js` against
// that source with esbuild (browser globals stubbed) and runs it.
//   pnpm install && pnpm run generate:transforms
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.resolve(process.argv[2] ?? "transforms_reference.json");
const src = path.resolve(process.env.EXCALIDRAW_SRC ?? path.join(here, ".excalidraw-src"));

if (!fs.existsSync(path.join(src, "packages"))) {
  console.log(`cloning excalidraw v0.18.1 into ${src} ...`);
  execFileSync("git", ["clone", "--depth", "1", "--branch", "v0.18.1", "https://github.com/excalidraw/excalidraw.git", src], { stdio: "inherit" });
}
const sha = execFileSync("git", ["-C", src, "rev-parse", "HEAD"]).toString().trim();
console.log(`excalidraw source at ${sha}`);

const bundle = path.join(here, "build/capture.mjs");
await build({
  entryPoints: [path.join(here, "capture-transforms.js")],
  outfile: bundle,
  bundle: true,
  format: "esm",
  platform: "node",
  target: "node20",
  logLevel: "error",
  alias: {
    "@excalidraw/math": path.join(src, "packages/math"),
    "@excalidraw/utils": path.join(src, "packages/utils"),
    "@excalidraw/excalidraw": path.join(src, "packages/excalidraw"),
    "EXCALIDRAW_SRC": path.join(src, "packages/excalidraw"),
  },
  nodePaths: [path.join(here, "node_modules")],
  loader: { ".css": "empty", ".scss": "empty", ".woff2": "empty", ".png": "empty", ".svg": "empty" },
  define: { "process.env.NODE_ENV": '"test"', "import.meta.env.MODE": '"production"', "import.meta.env.DEV": "false", "import.meta.env": '{"MODE":"production","DEV":false}' },
  banner: {
    js:
      "globalThis.location = { origin: 'http://localhost', href: 'http://localhost/' };" +
      "globalThis.window = globalThis; globalThis.devicePixelRatio = 1;" +
      "globalThis.document = globalThis.document || { createElement: () => ({ getContext: () => ({ measureText: (t) => ({ width: t.length * 10 }) }) }), addEventListener() {} };" +
      "globalThis.matchMedia = () => ({ matches: false, addEventListener() {}, addListener() {} });" +
      "globalThis.localStorage = { getItem: () => null, setItem() {} }; globalThis.addEventListener = () => {};",
  },
});
const { cases, wrapCases } = await import(bundle);
fs.writeFileSync(out, JSON.stringify({ excalidrawCommit: sha, cases, wrapCases }));
console.log(`${cases.length} transform cases and ${wrapCases.length} wrap cases written to ${out}`);
process.exit(0);
