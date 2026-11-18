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

window.__ready = true;
