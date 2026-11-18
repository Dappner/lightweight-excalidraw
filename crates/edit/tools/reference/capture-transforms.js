// Bundled against Excalidraw's source by generate-transforms.mjs. Exports `cases`.
import Scene from "EXCALIDRAW_SRC/scene/Scene";
import { newElement, newArrowElement } from "EXCALIDRAW_SRC/element/newElement";
import { transformElements } from "EXCALIDRAW_SRC/element/resizeElements";
import { getCommonBounds, getElementAbsoluteCoords } from "EXCALIDRAW_SRC/element/bounds";
import { bindLinearElement, updateBoundElements } from "EXCALIDRAW_SRC/element/binding";
import { mutateElement } from "EXCALIDRAW_SRC/element/mutateElement";
import { ShapeCache } from "EXCALIDRAW_SRC/scene/ShapeCache";
import { pointRotateRads } from "@excalidraw/math";
import { wrapText } from "EXCALIDRAW_SRC/element/textWrapping";
import { setCustomTextMetricsProvider } from "EXCALIDRAW_SRC/element/textMeasurements";

export const cases = [];
const clone = (v) => JSON.parse(JSON.stringify(v));
let seed = 1000;

/** A scene holding clones of the given elements, like a document just loaded. */
const sceneOf = (elements) => {
  const scene = new Scene();
  for (const el of elements) scene.insertElement(clone(el));
  // In the app every element has been rendered once, which fills the shape cache; bounds of lines
  // and arrows come from the cached hand-drawn curve (without it Excalidraw falls back to a rough
  // estimate from the points).
  for (const el of scene.getNonDeletedElements()) ShapeCache.generateElementShape(el, null);
  return scene;
};
const record = (scene, ids) =>
  Object.fromEntries(
    ids.map((id) => {
      const e = scene.getNonDeletedElementsMap().get(id);
      return [
        id,
        {
          x: e.x, y: e.y, width: e.width, height: e.height, angle: e.angle,
          points: e.points ?? null, fontSize: e.fontSize ?? null,
          startBinding: e.startBinding ?? null, endBinding: e.endBinding ?? null,
          boundElements: e.boundElements ?? null,
        },
      ];
    }),
  );

const shape = (type, id, x, y, w, h, angle = 0, extra = {}) =>
  newElement({ type, id, x, y, width: w, height: h, angle, seed: seed++, roundness: type === "rectangle" ? { type: 3 } : { type: 2 }, ...extra });

const arrow = (id, x, y, points, angle = 0, extra = {}) =>
  newArrowElement({ type: "arrow", id, x, y, points, angle, seed: seed++, roundness: { type: 2 }, endArrowhead: "arrow", elbowed: false, ...extra });

const HANDLE_VEC = { n: [0, -1], s: [0, 1], e: [1, 0], w: [-1, 0], ne: [1, -1], nw: [-1, -1], se: [1, 1], sw: [-1, 1] };

/** Scene position of a handle's anchor on the (rotated) box of one element or an axis aligned box. */
const anchorOf = (handle, [x1, y1, x2, y2], angle) => {
  const [vx, vy] = HANDLE_VEC[handle];
  const cx = (x1 + x2) / 2, cy = (y1 + y2) / 2;
  const p = [vx === 0 ? cx : vx < 0 ? x1 : x2, vy === 0 ? cy : vy < 0 ? y1 : y2];
  return pointRotateRads(p, [cx, cy], angle);
};

const DELTAS = [[37, 23], [-61, -45], [-230, 17], [18, -150]];
const MODS = [
  { shift: false, alt: false },
  { shift: true, alt: false },
  { shift: false, alt: true },
];

function resizeCase(name, elements, selectedIds, handle, delta, mods) {
  const scene = sceneOf(elements);
  const map = scene.getNonDeletedElementsMap();
  const selected = selectedIds.map((id) => map.get(id));
  const original = new Map(selected.map((e) => [e.id, clone(e)]));
  const single = selected.length === 1;
  const box = single ? getElementAbsoluteCoords(selected[0], map).slice(0, 4) : getCommonBounds(selected);
  const from = anchorOf(handle, box, single ? selected[0].angle : 0);
  const to = [from[0] + delta[0], from[1] + delta[1]];
  const [bx1, by1, bx2, by2] = getCommonBounds(selected);
  transformElements(original, handle, selected, map, scene, false, mods.alt, mods.shift, to[0], to[1], (bx1 + bx2) / 2, (by1 + by2) / 2);
  cases.push({ name, kind: "resize", elements, selected: selectedIds, handle, from, to, mods, expected: record(scene, elements.map((e) => e.id)) });
}

function rotateCase(name, elements, selectedIds, pointer, shift) {
  const scene = sceneOf(elements);
  const map = scene.getNonDeletedElementsMap();
  const selected = selectedIds.map((id) => map.get(id));
  const original = new Map(selected.map((e) => [e.id, clone(e)]));
  const [x1, y1, x2, y2] = getCommonBounds(selected);
  transformElements(original, "rotation", selected, map, scene, shift, false, false, pointer[0], pointer[1], (x1 + x2) / 2, (y1 + y2) / 2);
  cases.push({ name, kind: "rotate", elements, selected: selectedIds, pointer, shift, expected: record(scene, elements.map((e) => e.id)) });
}

// ---- single rectangles, ellipses, diamonds: every handle, modifier, angle
for (const type of ["rectangle", "ellipse", "diamond"]) {
  for (const angle of type === "rectangle" ? [0, 0.5, Math.PI / 2, 3.4] : [0, 0.9]) {
    for (const handle of Object.keys(HANDLE_VEC)) {
      for (const [mi, mods] of MODS.entries()) {
        for (const [di, delta] of DELTAS.entries()) {
          resizeCase(`${type} angle ${angle} ${handle} mods ${mi} delta ${di}`, [shape(type, "a", 100, 100, 200, 100, angle)], ["a"], handle, delta, mods);
        }
      }
    }
  }
}

// ---- lines and arrows (2 and 3 points, rotated or not)
for (const [pn, points] of [[2, [[0, 0], [120, 60]]], [3, [[0, 0], [50, 80], [120, 40]]]]) {
  for (const angle of [0, 0.7]) {
    for (const handle of pn === 2 ? ["se", "nw", "ne", "sw"] : Object.keys(HANDLE_VEC)) {
      for (const [mi, mods] of MODS.entries()) {
        for (const [di, delta] of DELTAS.slice(0, 2).entries()) {
          resizeCase(`arrow ${pn} points angle ${angle} ${handle} mods ${mi} delta ${di}`, [arrow("l", 100, 100, points, angle)], ["l"], handle, delta, mods);
        }
      }
    }
  }
}

// ---- standalone text: corners scale the font
for (const handle of ["se", "nw", "ne", "sw"]) {
  for (const [mi, mods] of MODS.entries()) {
    // Built by hand: `newTextElement` needs browser fonts to measure.
    const text = {
      ...newElement({ type: "text", id: "t", x: 50, y: 60, width: 100, height: 25, seed: seed++ }),
      text: "hello", originalText: "hello", fontSize: 20, fontFamily: 5, textAlign: "left", verticalAlign: "top",
      containerId: null, autoResize: true, lineHeight: 1.25,
    };
    resizeCase(`text ${handle} mods ${mi}`, [text], ["t"], handle, [30, 20], mods);
  }
}

// ---- several elements at once (one rotated, one arrow)
const group = () => [
  shape("rectangle", "r1", 0, 0, 100, 80),
  shape("ellipse", "e1", 160, 40, 90, 90, 0.4),
  arrow("ar", 40, 150, [[0, 0], [90, 30]]),
];
for (const handle of Object.keys(HANDLE_VEC)) {
  for (const [mi, mods] of MODS.entries()) {
    for (const [di, delta] of DELTAS.slice(0, 3).entries()) {
      resizeCase(`group ${handle} mods ${mi} delta ${di}`, group(), ["r1", "e1", "ar"], handle, delta, mods);
    }
    resizeCase(`plain group ${handle} mods ${mi}`, [shape("rectangle", "r1", 0, 0, 100, 80), shape("rectangle", "r2", 160, 40, 90, 60)], ["r1", "r2"], handle, [40, 30], mods);
  }
}

// ---- rotation
for (const angle of [0, 0.4]) {
  for (const pointer of [[400, 150], [200, 20], [60, 200], [310, 290]]) {
    for (const shift of [false, true]) {
      rotateCase(`rotate one angle ${angle}`, [shape("rectangle", "a", 100, 100, 200, 100, angle)], ["a"], pointer, shift);
      rotateCase("rotate group", group(), ["r1", "e1", "ar"], pointer, shift);
    }
  }
}

// ---- bindings: bind, then move / rotate / resize the shape and let the arrow follow
const bindingScene = (typeB, angleB) => {
  const a = shape("rectangle", "A", 0, 0, 100, 100);
  const b = shape(typeB, "B", 300, 40, 100, 100, angleB);
  const ar = arrow("ar", 100, 50, [[0, 0], [200, 40]]);
  const scene = sceneOf([a, b, ar]);
  const map = scene.getNonDeletedElementsMap();
  bindLinearElement(map.get("ar"), map.get("A"), "start", map);
  bindLinearElement(map.get("ar"), map.get("B"), "end", map);
  return { scene, map, elements: clone(scene.getNonDeletedElements()) };
};

for (const typeB of ["rectangle", "diamond", "ellipse"]) {
  for (const angleB of [0, 0.3]) {
    const bound = bindingScene(typeB, angleB);
    const ids = ["A", "B", "ar"];
    cases.push({
      name: `bind ${typeB} ${angleB}`,
      kind: "bind",
      // the unbound arrow, as created by dragging from (100, 50) to (300, 90)
      elements: [shape("rectangle", "A", 0, 0, 100, 100), shape(typeB, "B", 300, 40, 100, 100, angleB)],
      arrowFrom: [100, 50],
      arrowTo: [300, 90],
      expected: record(bound.scene, ids),
    });
    for (const [di, [dx, dy]] of [[0, 120], [-80, -60], [150, 90], [40, 0]].entries()) {
      // move B
      const s1 = sceneOf(bound.elements);
      const m1 = s1.getNonDeletedElementsMap();
      mutateElement(m1.get("B"), { x: m1.get("B").x + dx, y: m1.get("B").y + dy });
      updateBoundElements(m1.get("B"), m1, { simultaneouslyUpdated: [m1.get("B")] });
      cases.push({ name: `move B ${typeB} ${angleB} ${di}`, kind: "move", elements: bound.elements, selected: ["B"], delta: [dx, dy], expected: record(s1, ids) });
      // move A
      const s2 = sceneOf(bound.elements);
      const m2 = s2.getNonDeletedElementsMap();
      mutateElement(m2.get("A"), { x: m2.get("A").x + dx, y: m2.get("A").y + dy });
      updateBoundElements(m2.get("A"), m2, { simultaneouslyUpdated: [m2.get("A")] });
      cases.push({ name: `move A ${typeB} ${angleB} ${di}`, kind: "move", elements: bound.elements, selected: ["A"], delta: [dx, dy], expected: record(s2, ids) });
    }
    for (const handle of ["se", "nw", "e", "s"]) {
      for (const delta of [[40, 30], [-30, -20]]) {
        resizeCase(`resize bound B ${typeB} ${angleB} ${handle}`, bound.elements, ["B"], handle, delta, MODS[0]);
      }
    }
    for (const pointer of [[500, 90], [350, -40]]) {
      rotateCase(`rotate bound B ${typeB} ${angleB}`, bound.elements, ["B"], pointer, false);
    }
  }
}

// ---- text wrapping: Excalidraw's `wrapText` with a width model of 10 units per character, so the
// line breaking rules (word boundaries, hyphens, trailing spaces, breaking long words) can be
// compared independently of the font.
setCustomTextMetricsProvider({ getLineWidth: (text) => text.length * 10 });
export const wrapCases = [];
const SAMPLES = [
  "hello world",
  "one two three four five six seven eight nine ten",
  "a-b-c-d-e-f-g-h well-known state-of-the-art thing",
  "supercalifragilisticexpialidocious is a long word",
  "trailing spaces   here and  double  spaces",
  "line one\nline two is a bit longer than line one\n\nafter an empty line",
  "word    ",
  "   leading spaces and some more words to wrap around",
  "Mixed (punctuation), such as: commas; dots. And question marks? Yes!",
  "x",
  "",
  "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa bbb",
  "path/to/some/file.txt and a_snake_case_identifier here",
];
for (const text of SAMPLES) {
  for (const maxWidth of [0, 25, 40, 60, 80, 100, 150, 240, 1000]) {
    wrapCases.push({ text, maxWidth, wrapped: wrapText(text, "20px Excalifont", maxWidth) });
  }
}
