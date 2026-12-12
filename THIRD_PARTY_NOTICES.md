# Third-party notices

Lightweight Excalidraw is an independent project. It is not affiliated with, or endorsed by,
Excalidraw. It opens and edits `.excalidraw` files and aims to draw them the way excalidraw.com
does, so parts of it are ports (translations into Rust) of the open-source projects below. Each is
MIT licensed, except fractional-indexing, which is dedicated to the public domain (CC0 1.0); their
copyright notices and the license text follow.

| Project | What this project takes from it | Where |
| --- | --- | --- |
| [Excalidraw](https://github.com/excalidraw/excalidraw) | Rendering, hit testing, transforms, binding and editing behaviour, constants and colours; the toolbar and panel icons' path data (`components/icons.tsx`) | `crates/render`, `crates/edit`, `app` |
| [Rough.js](https://github.com/rough-stuff/rough) 4.6.4 | The hand-drawn renderer and fillers | `crates/render/src/rough` |
| [points-on-curve](https://github.com/pshihn/bezier-points) 0.2.0, [points-on-path](https://github.com/pshihn/points-on-path) 0.2.1, [path-data-parser](https://github.com/pshihn/path-data-parser) 0.1.0, [hachure-fill](https://github.com/pshihn/hachure-fill) 0.5.2 | Rough.js' curve sampling, SVG path parsing and hachure filling | `crates/render/src/rough` |
| [perfect-freehand](https://github.com/steveruizok/perfect-freehand) 1.2.0 | The outline of freehand strokes (`getStroke`) | `crates/render/src/freedraw.rs` |
| [fractional-indexing](https://github.com/rocicorp/fractional-indexing) 3.2.0 | The keys that order elements front to back (`generateKeyBetween`) | `crates/edit/src/findex.rs` |
| [Tabler Icons](https://github.com/tabler/tabler-icons) | Icon path data that Excalidraw uses in its toolbar | `app/src/icons.rs` |

See [font licenses](assets/fonts/LICENSES.md) for the fonts in this repository (SIL OFL 1.1 and MIT)
and [Rust dependency notices](RUST_NOTICES.txt) for third-party crates and their embedded fonts.
Installed copies include these as `FONT_LICENSES.md` and `RUST_NOTICES.txt`.

## Copyright notices

- Excalidraw: Copyright (c) 2020 Excalidraw
- Rough.js: Copyright (c) 2019 Preet Shihn
- points-on-curve, points-on-path, path-data-parser: Copyright (c) 2020 Preet Shihn
- hachure-fill: Copyright (c) 2023 Preet Shihn
- perfect-freehand: Copyright (c) 2021 Stephen Ruiz Ltd
- Tabler Icons: Copyright (c) 2020-2026 Paweł Kuna

## MIT License

The license text below applies to each project with a copyright notice above, with its own
notice.

```
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Independent JPEG Group

Images larger than 1440 pixels are re-encoded with the
[`jpeg-encoder`](https://github.com/vstroebel/jpeg-encoder) crate, which is licensed
"(MIT OR Apache-2.0) AND IJG". This software is based in part on the work of the Independent JPEG
Group.
