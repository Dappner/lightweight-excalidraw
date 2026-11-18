// Open files saved by crates/edit with the real @excalidraw/excalidraw `restore` + `exportToSvg` and
// report every element it dropped or repaired.
// Usage: node src/restore-check.mjs [file.json|file.excalidraw ...]   (default: out/edit-check/*)
// Files named like a fixture are compared against `restore` of that fixture, so only what *we* broke is
// reported. Exit code 1 if we caused a dropped element, a repaired field (other than the benign ones
// below) or an SVG export failure.
import fs from "node:fs";
import path from "node:path";
import { chromium } from "playwright-core";
import { ROOT, listFixtures, heartbeat } from "./common.mjs";
import { bundlePage, serve, launch } from "./reference.mjs";

const DEFAULT_DIR = path.join(ROOT, "out/edit-check");

function inputs(args) {
  if (args.length) return args;
  if (!fs.existsSync(DEFAULT_DIR)) {
    console.error(`no files given and ${DEFAULT_DIR} does not exist; run scripts/edit-check.sh`);
    process.exit(2);
  }
  // Plain JSON drawings, plus the JSON extracted from the Obsidian markdown samples.
  return fs
    .readdirSync(DEFAULT_DIR)
    .filter((f) => f.endsWith(".excalidraw") || f.endsWith(".md.json"))
    .sort()
    .map((f) => path.join(DEFAULT_DIR, f));
}

// Fields restore normalises on every file: bumped by any repair, or reset by design.
//  - version / versionNonce / updated: restore bumps them when it repairs something
//  - boundElements: null -> []        - lastCommittedPoint: reset to null
//  - index: restore (re)generates fractional indices when the file has none (or invalid ones)
const BENIGN = new Set(["version", "versionNonce", "updated", "boundElements", "lastCommittedPoint", "index"]);

const fixturesByFile = new Map(listFixtures().map((f) => [path.basename(f.file), f.file]));
const files = inputs(process.argv.slice(2));
const stopBeat = heartbeat("restore-check");
try {
  console.log("bundling page with esbuild...");
  await bundlePage();
  const server = await serve();
  const base = `http://127.0.0.1:${server.address().port}/`;
  const browser = await launch();
  let failed = false;
  try {
    const page = await (await browser.newContext({ viewport: { width: 1200, height: 900 } })).newPage();
    page.on("pageerror", (e) => console.error(`[page error] ${e.message}`));
    await page.goto(base);
    await page.waitForFunction(() => window.__ready === true, null, { timeout: 60000 });
    for (const file of files) {
      const base = fixturesByFile.get(path.basename(file).replace(/\.md\.json$/, "").replace(/^obsidian-.*$/, "text.excalidraw"));
      const r = await page.evaluate(([j, b]) => window.checkRestore(j, b), [
        fs.readFileSync(file, "utf8"),
        base ? fs.readFileSync(base, "utf8") : null,
      ]);
      // Without a starting fixture every element is ours, so its indices must be valid as written.
      const real = r.repaired.filter((x) => !BENIGN.has(x.key) || (!base && x.key === "index"));
      const bad = r.dropped.length > 0 || real.length > 0 || r.svgError !== null || r.invented.length > 0;
      failed ||= bad;
      console.log(
        `${bad ? "FAIL" : "ok  "} ${path.basename(file)}: ${r.original} elements -> ${r.restored} after restore, ` +
          `${r.dropped.length} dropped by us (${r.baselineDropped} already in the original), ` +
          `${real.length} repaired fields (${r.repaired.length - real.length} benign, ${r.baselineRepaired} already in the original), ` +
          (r.svgError ? "SVG export FAILED" : `SVG ${r.svgLength} bytes`),
      );
      if (r.dropped.length) console.log(`     dropped: ${r.dropped.slice(0, 5).join(", ")}`);
      const byKey = {};
      for (const x of real) (byKey[`${x.type}.${x.key}`] ||= []).push(x);
      for (const [k, xs] of Object.entries(byKey)) {
        const e = xs[0];
        console.log(`     repaired ${k} x${xs.length}, e.g. ${e.id}: ${JSON.stringify(e.from)} -> ${JSON.stringify(e.to)}`);
      }
      if (r.svgError) console.log(`     ${r.svgError.split("\n").slice(0, 4).join("\n     ")}`);
    }
  } finally {
    await browser.close();
    server.close();
  }
  console.log(failed ? "restore-check: PROBLEMS FOUND" : "restore-check: Excalidraw opened every file without dropping or repairing anything we wrote");
  process.exitCode = failed ? 1 : 0;
} finally {
  stopBeat();
}
