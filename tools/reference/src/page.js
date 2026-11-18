// Runs inside headless Chromium. Bundled by reference.mjs into build/page.js.
import { exportToSvg, restore } from "@excalidraw/excalidraw";

const EXPORT_PADDING = 10;

/** Render an .excalidraw JSON string to an SVG string using the real Excalidraw exporter. */
window.renderSvg = async (jsonText) => {
  const data = JSON.parse(jsonText);
  const restored = restore(data, null, null);
  const appState = {
    ...restored.appState,
    exportBackground: true,
    exportWithDarkMode: false,
    exportEmbedScene: false,
    exportScale: 1, // default is devicePixelRatio, which would bake the DPR into the SVG size
    theme: "light",
    viewBackgroundColor: data.appState?.viewBackgroundColor ?? "#ffffff",
  };
  const svg = await exportToSvg({
    elements: restored.elements,
    appState,
    files: restored.files ?? data.files ?? {},
    exportPadding: EXPORT_PADDING,
    // Embed the (subsetted) fonts into the SVG as data: URIs.
    skipInliningFonts: false,
  });
  await document.fonts.ready;
  return new XMLSerializer().serializeToString(svg);
};

/** Rasterize an SVG string to a PNG of exactly ceil(width*scale) x ceil(height*scale). */
window.rasterize = async (svgText, scale) => {
  const doc = new DOMParser().parseFromString(svgText, "image/svg+xml");
  const root = doc.documentElement;
  const w = parseFloat(root.getAttribute("width"));
  const h = parseFloat(root.getAttribute("height"));
  const url = URL.createObjectURL(new Blob([svgText], { type: "image/svg+xml" }));
  const img = new Image();
  await new Promise((resolve, reject) => {
    img.onload = resolve;
    img.onerror = () => reject(new Error("SVG failed to load as an image"));
    img.src = url;
  });
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.ceil(w * scale));
  canvas.height = Math.max(1, Math.ceil(h * scale));
  const ctx = canvas.getContext("2d");
  ctx.drawImage(img, 0, 0, w * scale, h * scale);
  URL.revokeObjectURL(url);
  const blob = await new Promise((r) => canvas.toBlob(r, "image/png"));
  const buf = new Uint8Array(await blob.arrayBuffer());
  let bin = "";
  for (let i = 0; i < buf.length; i += 0x8000) bin += String.fromCharCode(...buf.subarray(i, i + 0x8000));
  return { width: canvas.width, height: canvas.height, svgWidth: w, svgHeight: h, base64: btoa(bin) };
};

/**
 * Open a saved drawing the way excalidraw.com does (`restore`) and report what it had to change:
 * elements it dropped, fields it repaired (value differs from the file), fields it had to add,
 * and whether `exportToSvg` works on the result.
 */
window.checkRestore = async (jsonText, baselineText) => {
  const data = JSON.parse(jsonText);
  const restored = restore(data, null, null);
  const original = new Map(data.elements.map((e) => [e.id, e]));
  const kept = new Map(restored.elements.map((e) => [e.id, e]));
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  const dropped = [...original.keys()].filter((id) => !kept.has(id));
  const invented = [...kept.keys()].filter((id) => !original.has(id));
  const repaired = [];
  const added = [];
  for (const [id, r] of kept) {
    const o = original.get(id);
    if (!o) continue;
    for (const key of Object.keys(o)) {
      if (!(key in r)) repaired.push({ id, type: o.type, key, from: o[key], to: "(removed)" });
      else if (!same(o[key], r[key])) repaired.push({ id, type: o.type, key, from: o[key], to: r[key] });
    }
    for (const key of Object.keys(r)) {
      if (!(key in o) && r[key] !== undefined) added.push({ id, type: o.type, key, value: r[key] });
    }
  }
  // What restore already changes in the file we started from (not our doing): ignore those.
  let baseline = null;
  if (baselineText) {
    const b = JSON.parse(baselineText);
    const br = restore(b, null, null);
    const bo = new Map(b.elements.map((e) => [e.id, e]));
    const bk = new Map(br.elements.map((e) => [e.id, e]));
    baseline = {
      dropped: new Set([...bo.keys()].filter((id) => !bk.has(id))),
      repaired: new Set(),
    };
    for (const [id, r] of bk) {
      const o = bo.get(id);
      for (const key of Object.keys(o)) if (!(key in r) || !same(o[key], r[key])) baseline.repaired.add(`${id}.${key}`);
    }
  }
  const isBaseline = (x) => baseline && baseline.repaired.has(`${x.id}.${x.key}`);
  const droppedByUs = baseline ? dropped.filter((id) => !baseline.dropped.has(id)) : dropped;
  const repairedByUs = repaired.filter((x) => !isBaseline(x));
  let svgError = null;
  let svgLength = 0;
  try {
    const svg = await exportToSvg({
      elements: restored.elements,
      appState: { ...restored.appState, exportBackground: true, exportScale: 1, theme: "light" },
      files: restored.files ?? {},
      exportPadding: 10,
      skipInliningFonts: true,
    });
    svgLength = new XMLSerializer().serializeToString(svg).length;
  } catch (e) {
    svgError = String(e && e.stack ? e.stack : e);
  }
  return {
    original: data.elements.length,
    restored: restored.elements.length,
    dropped: droppedByUs,
    invented,
    repaired: repairedByUs,
    baselineDropped: baseline ? dropped.length - droppedByUs.length : 0,
    baselineRepaired: repaired.length - repairedByUs.length,
    added,
    svgError,
    svgLength,
  };
};

window.__ready = true;
