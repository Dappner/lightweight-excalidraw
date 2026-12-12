# Font licenses

Excalifont, Virgil, Nunito, Comic Shanns and Cascadia Code come from the Excalidraw repository
(`packages/excalidraw/fonts`, https://github.com/excalidraw/excalidraw, MIT). Excalidraw ships them as
`woff2` files split into unicode-range subsets; the subsets of each family were decoded and merged
back into a single `TTF` (no outline changes) so the renderer can embed one file per family.

| File | Excalidraw `fontFamily` id | Upstream copyright | License |
| --- | --- | --- | --- |
| `Excalifont-Regular.ttf` | 5 (Excalifont) | Copyright (c) 2024 by Excalidraw. Based on Virgil by Your Own Font Foundry; modifications by Jan Filipek / DizajnDesign | SIL OFL 1.1 |
| `Virgil-Regular.ttf` | 1 (Virgil) | Copyright (c) 2011 by Your Own Font Foundry | SIL OFL 1.1 |
| `Nunito-Regular.ttf` | 6 (Nunito) | Copyright 2014 The Nunito Project Authors (https://github.com/googlefonts/nunito) | SIL OFL 1.1 |
| `LilitaOne-Regular.ttf` | 7 (Lilita One) | Copyright (c) 2011 Juan Montoreano (juan@remolacha.biz), with Reserved Font Name "Lilita One" | SIL OFL 1.1 |
| `ComicShanns-Regular.ttf` | 8 (Comic Shanns) | Copyright (c) 2018 Shannon Miwa, (c) 2023 Jesus Gonzalez, (c) 2023 Rodrigo Batista de Moraes, (c) 2024 Fini Jastrow, (c) 2024 Kyle Beechly | MIT (text below) |
| `CascadiaCode-Regular.ttf` | 3 (Cascadia) | Copyright (c) 2019 Microsoft Corporation, https://github.com/microsoft/cascadia-code | SIL OFL 1.1 |
| `LiberationSans-Regular.ttf` | 9 (Liberation Sans); also stands in for 2 (Helvetica, a system font in browsers) | Digitized data copyright (c) 2010 Google Corporation, with Reserved Font Arimo, Tinos and Cousine. Copyright (c) 2012 Red Hat, Inc., with Reserved Font Name Liberation. | SIL OFL 1.1 |
| `Assistant-Regular.ttf` | none (excalidraw.com's UI font, `--ui-font`: frame names and their rename field) | Copyright 2020 The Assistant Project Authors (https://github.com/hafontia/Assistant). Copyright 2010 The Source Sans Pro Authors (https://github.com/adobe-fonts/source-sans-pro), with Reserved Font Name 'Source'. Source is a trademark of Adobe Systems Incorporated in the United States and/or other countries. | SIL OFL 1.1 |
| `Inter-Regular.ttf`, `Inter-SemiBold.ttf` | none (the app's UI font) | Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter), Inter 4.1 `extras/ttf` | SIL OFL 1.1 |
| `NotoSansSymbols2-Subset.ttf` | none (fallback) | Copyright 2022 The Noto Project Authors (https://github.com/notofonts/symbols) | SIL OFL 1.1 |
| `NotoSansMath-Subset.ttf` | none (fallback) | Copyright 2022 Google LLC (Noto Sans Math) | SIL OFL 1.1 |

Lilita One and Liberation Sans are unmodified upstream TTFs. Lilita One comes from
[Google Fonts](https://github.com/google/fonts/tree/0b03411188731f960e8fa7064e940407ade0e6d4/ofl/lilitaone)
(the accompanying OFL reserves “Lilita”, the font metadata reserves “Lilita One”).
Liberation Sans comes from the [2.1.5 TTF release](https://github.com/liberationfonts/liberation-fonts/releases/tag/2.1.5).

Inter is from the Inter project. It is the app's own UI font, unmodified from the Inter 4.1 release.

Assistant is not taken from Excalidraw's `woff2` files either: it is the static
`fonts/ttf/Assistant-Regular.ttf` of the upstream repository
(https://github.com/TypeNetwork/Assistant, commit `2b5ffdccb0216ccbdbdc8a623f3b935fc5b5e04a`, the
commit Google Fonts' `ofl/assistant` builds from), unmodified and not subset. Only the regular
weight is bundled: the label and the field set no `font-weight`.

The two Noto files are not from Excalidraw. They are subsets (arrows, math operators, miscellaneous
technical symbols, geometric shapes, dingbats; no outline changes) of Noto Sans Symbols 2 v2.008 and
Noto Sans Math v3.000. The renderer uses them, after the element's own font and Liberation Sans, for
symbol characters such as the media glyphs and arrows that the browser would take from a system font.

## SIL Open Font License 1.1 (Excalifont, Virgil, Nunito, Lilita One, Liberation Sans, Cascadia, Noto, Inter, Assistant)

The license text below is the one embedded in the Excalifont name table; the other OFL fonts are
covered by the same license text with their own copyright lines above.

```
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded, 
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION & CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
```

## MIT License (Comic Shanns)

```
MIT License

Copyright (c) 2018 Shannon Miwa
Copyright (c) 2023 Jesus Gonzalez
Copyright (c) 2023 Rodrigo Batista de Moraes
Copyright (c) 2024 Fini Jastrow
Copyright (c) 2024 Kyle Beechly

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
