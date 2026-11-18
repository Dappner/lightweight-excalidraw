// Render tests/fixtures/**/*.excalidraw with the real @excalidraw/excalidraw in headless Chromium.
// Usage: node src/reference.mjs [fixture...]   (or scripts/reference.sh [fixture...])
// Writes tests/reference/<name>.svg and <name>.png (PNG rasterized at device scale 2).
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { TOOL_DIR, REFERENCE_DIR, resolveFixtures, heartbeat } from "./common.mjs";

const SCALE = 2;
export const BUILD_DIR = path.join(TOOL_DIR, "build");
const EXCALIDRAW_PKG = path.join(TOOL_DIR, "node_modules/@excalidraw/excalidraw");
const ASSETS_DIR = path.join(EXCALIDRAW_PKG, "dist/prod");
const SYSTEM_CHROMIUM = "/usr/bin/chromium";

const MIME = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".woff2": "font/woff2",
  ".wasm": "application/wasm",
  ".json": "application/json",
};

const HTML = `<!doctype html>
<html><head><meta charset="utf-8">
<script>window.EXCALIDRAW_ASSET_PATH = "/assets/";</script>
</head><body style="margin:0"><script type="module" src="/page.js"></script></body></html>`;

export async function bundlePage() {
  fs.mkdirSync(BUILD_DIR, { recursive: true });
  await build({
    entryPoints: [path.join(TOOL_DIR, "src/page.js")],
    outdir: BUILD_DIR,
    bundle: true,
    format: "esm",
    splitting: true,
    platform: "browser",
    target: "es2022",
    minify: true,
    loader: { ".css": "empty", ".woff2": "file", ".png": "file", ".svg": "file" },
    define: { "process.env.NODE_ENV": '"production"', "process.env.IS_PREACT": '"false"' },
    logLevel: "warning",
  });
}

export function serve() {
  const server = http.createServer((req, res) => {
    const url = new URL(req.url, "http://localhost");
    let file;
    if (url.pathname === "/") {
      res.writeHead(200, { "content-type": MIME[".html"] });
      return res.end(HTML);
    } else if (url.pathname.startsWith("/assets/")) {
      file = path.join(ASSETS_DIR, decodeURIComponent(url.pathname.slice("/assets/".length)));
      if (!file.startsWith(ASSETS_DIR)) file = null;
    } else {
      file = path.join(BUILD_DIR, decodeURIComponent(url.pathname));
      if (!file.startsWith(BUILD_DIR)) file = null;
    }
    if (!file || !fs.existsSync(file) || !fs.statSync(file).isFile()) {
      res.writeHead(404);
      return res.end("not found");
    }
    res.writeHead(200, { "content-type": MIME[path.extname(file)] || "application/octet-stream" });
    fs.createReadStream(file).pipe(res);
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

export async function launch() {
  try {
    return await chromium.launch({ headless: true });
  } catch (e) {
    if (!fs.existsSync(SYSTEM_CHROMIUM)) throw e;
    console.log(`playwright's bundled chromium unavailable (${String(e.message).split("\n")[0]}); using ${SYSTEM_CHROMIUM}`);
    return await chromium.launch({ headless: true, executablePath: SYSTEM_CHROMIUM });
  }
}

/** Render one SVG string to PNG bytes with Chromium. Also verifies fonts are embedded and used. */
function checkSvg(name, svg) {
  const problems = [];
  if (!/@font-face/.test(svg)) problems.push("no @font-face in SVG (fonts not embedded)");
  else if (!/url\(\s*["']?data:font/.test(svg)) problems.push("@font-face present but fonts are not inlined as data: URIs");
  return problems;
}

export async function renderReferences(fixtures) {
  const t0 = Date.now();
  const stopBeat = heartbeat("reference");
  try {
    console.log(`bundling page with esbuild...`);
    await bundlePage();
    const server = await serve();
    const base = `http://127.0.0.1:${server.address().port}/`;
    const browser = await launch();
    const results = [];
    try {
      const context = await browser.newContext({ deviceScaleFactor: SCALE, viewport: { width: 1200, height: 900 } });
      const page = await context.newPage();
      page.on("pageerror", (e) => console.error(`[page error] ${e.message}`));
      page.on("console", (m) => {
        if (m.type() === "error" || m.type() === "warning") console.error(`[page ${m.type()}] ${m.text()}`);
      });
      page.on("requestfailed", (r) => console.error(`[request failed] ${r.url()}`));
      await page.goto(base);
      await page.waitForFunction(() => window.__ready === true, null, { timeout: 60000 });
      for (const fx of fixtures) {
        const t = Date.now();
        const json = fs.readFileSync(fx.file, "utf8");
        const svg = await page.evaluate((j) => window.renderSvg(j), json);
        await page.evaluate(() => document.fonts.ready);
        const problems = checkSvg(fx.name, svg);
        const png = await page.evaluate(([s, sc]) => window.rasterize(s, sc), [svg, SCALE]);
        const outBase = path.join(REFERENCE_DIR, fx.name);
        fs.mkdirSync(path.dirname(outBase), { recursive: true });
        fs.writeFileSync(outBase + ".svg", svg);
        fs.writeFileSync(outBase + ".png", Buffer.from(png.base64, "base64"));
        console.log(
          `${fx.name}: svg ${png.svgWidth}x${png.svgHeight} -> png ${png.width}x${png.height} ` +
            `(${((Date.now() - t) / 1000).toFixed(1)}s)` +
            (problems.length ? `  WARNING: ${problems.join("; ")}` : ""),
        );
        results.push({ name: fx.name, ...png, problems });
      }
    } finally {
      await browser.close();
      server.close();
    }
    console.log(`done: ${results.length} fixture(s) in ${((Date.now() - t0) / 1000).toFixed(1)}s -> ${REFERENCE_DIR}`);
    return results;
  } finally {
    stopBeat();
  }
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const fixtures = resolveFixtures(process.argv.slice(2));
  const results = await renderReferences(fixtures);
  process.exit(results.some((r) => r.problems.length) ? 1 : 0);
}
