// Writes ../../tests/data/obsidian_compressed.txt: a real LZString.compressToBase64 payload wrapped
// at 64 columns, for the .excalidraw.md unit test.
import fs from "node:fs";
import LZString from "lz-string";

const json = '{"type":"excalidraw","elements":[{"id":"a","type":"rectangle","x":1,"y":2,"width":30,"height":40}],"appState":{"viewBackgroundColor":"#ffffff"}}';
const b64 = LZString.compressToBase64(json);
const wrapped = b64.match(/.{1,64}/g).join("\n");
fs.writeFileSync("../../tests/data/obsidian_compressed.txt", wrapped + "\n");
console.log(wrapped);
