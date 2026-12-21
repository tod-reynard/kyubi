# Emoji and icon sets for Kyubi (research, 2026-12-21)

Read-only research for the question "why is the heart a text symbol on
Windows, which emoji and icon sets could Kyubi bundle, and could icons
be switchable themes". Nothing in the repository was changed. Checked
against kyubi `master` at `b2f96a1`, the locked `gpui-pre` 0.3.14
sources from crates.io, and the font files themselves (fontTools and
HarfBuzz). Claims that rest on search or recall are marked.

## 1. Why the heart is drawn as a symbol

Kyubi already sends the right string: the reaction picker and the `h`
quick reaction use `"\u{2764}\u{fe0f}"`
(`crates/kyubi-ui/src/palette.rs:120`, `keymap.rs:943`). The problem is
the font, not the text.

- The bundled UI faces, Source Sans 3 and Source Code Pro, have their
  own glyphs for U+2764 ❤, U+2665 ♥, U+263A ☺, U+2714 ✔ (Sans only),
  U+2611 ☑, U+25B6 ▶, U+203C ‼, U+2049 ⁉, U+2122 ™, U+00A9 ©, U+00AE ®
  and U+2194 ↔ (checked with fontTools on the files in
  `crates/kyubi-ui/assets/fonts/`). None has a `cmap` format 14 table,
  so they ignore U+FE0F.
- Fonts are chosen per character: another font is used only for a
  character the primary font lacks. On Windows, DirectWrite keeps ❤ in
  Source Sans even with U+FE0F after it, which is what the user sees;
  gpui-pre 0.3.14 adds no emoji-presentation step of its own. 😀 is
  missing from Source Sans and falls through to Segoe UI Emoji in
  colour.
- The same is likely on Linux and macOS for the characters above, but
  that was not checked there (CoreText may honour VS16 itself).

Flags: Segoe UI Emoji has no country flags (Microsoft's choice), so on
Windows a flag falls back to two regional-indicator letters. Nothing in
Kyubi can fix that without bundling flag glyphs.

### What GPUI can draw in colour (read from source)

| Backend | gpui-pre 0.3.14 (locked) | gpui-pre 0.3.16 (2026-12-07) |
|---|---|---|
| Windows, DirectWrite | Any font's COLR **v0** glyphs (`direct_write.rs`, "todo: support formats other than COLR"). No CBDT, sbix, SVG or COLRv1 | Unchanged |
| Linux, cosmic-text + swash | Colour only if the font's PostScript name is exactly `NotoColorEmoji` (`check_is_known_emoji_font`); swash draws COLRv0 and CBDT, not COLRv1 | Any font with a `COLR`, `CBDT` or `sbix` table |
| macOS, CoreText | Colour only for `AppleColorEmoji` by name | Any font with a `COLR`, `CBDT` or `sbix` table (whether CoreText paints COLRv0 there is not verified) |

Two more limits that matter for bundling:

- On Windows a `FontFallbacks` list is looked up only in the system font
  collection, so a bundled emoji font cannot be a fallback. It can be
  the explicit family of a text run, because a named family is looked up
  in the bundled collection first.
- `HighlightStyle` (what `StyledText::with_highlights` takes) has no
  font family, so emoji runs need `TextRun`s (`StyledText::with_runs`),
  as `head_line.rs` already builds.

gpui-component 0.13.0 (2026-12-07) is the last release on gpui-pre
(`=0.3.16`); 1.0.0 and 1.1.0 moved to the `gpui` 0.3.0 crate. Kyubi is
on gpui-component 0.11.0 / gpui-pre 0.3.14 (D2).

**COLRv0 is the only colour format every GPUI backend can draw** (after
0.3.16 on macOS/Linux). COLRv1 is drawn nowhere.

## 2. Emoji sets

Coverage measured on the font files: "E16/E17" = all 7 sampled Emoji
16.0 / 17.0 code points present; flags = regional-indicator pairs that
shape to one glyph with HarfBuzz (RGI has 258); England tag flag,
rainbow ZWJ flag and a ZWJ family checked too.

| Set | Licence (primary source) | GPL-3.0+ | Latest | Unicode | Flags | Ready-made font, size | Draws in GPUI |
|---|---|---|---|---|---|---|---|
| **Twemoji** (jdecked fork) | Graphics CC BY 4.0, code MIT ([LICENSE-GRAPHICS](https://github.com/jdecked/twemoji/blob/main/LICENSE-GRAPHICS)) | Yes, FSF: CC BY 4.0 "is compatible with all versions of the GNU GPL" ([gnu.org](https://www.gnu.org/licenses/license-list.en.html)) | 17.0.3, 2026-06-01 ([npm `@twemoji/api`](https://www.npmjs.com/package/@twemoji/api)); active | Emoji 17.0 (SVGs) | 258, all RGI | No current font. Mozilla's `twemoji-colr` is 0.7.0 from 2022; npm `twemoji-colr-font` 15.0.3 (2024-01) is Emoji 15, COLRv0, 1.45 MB TTF. We would build COLRv0 from the 17.0.3 SVGs (nanoemoji) | COLRv0: Windows today; macOS/Linux with 0.3.16 |
| **Noto Color Emoji** | OFL-1.1 for fonts, Apache-2.0 tools/images ([README](https://github.com/googlefonts/noto-emoji)) | Yes, as Kyubi already bundles OFL fonts (docs/dependencies.md, Bundled fonts) | build 2026-09-11 (v2.057) | Emoji 17.0 | 258 + all RI pairs | CBDT 10.7 MB; COLRv1 5.0 MB (Google Fonts copy 25 MB). No COLRv0 build | CBDT: Linux only. COLRv1: nowhere. Not usable on Windows |
| **Noto Emoji** (monochrome) | OFL-1.1 ([google/fonts](https://github.com/google/fonts/tree/main/ofl/notoemoji)) | Yes | v3.002 | **Emoji 15 only** (no 16.0/17.0) | Yes, as outlines | Variable font (weight axis), 2.0 MB | Everywhere today: a plain outline font, tinted by text colour |
| **OpenMoji** | Graphics CC BY-SA 4.0, code LGPL-3.0 ([README](https://github.com/hfg-gmuend/openmoji)) | Yes, one-way into GPLv3 ([CC, 2015](https://wiki.creativecommons.org/wiki/ShareAlike_compatibility:_GPLv3)); Kyubi is GPL-3.0-or-later. Glyph changes stay BY-SA/GPLv3; attribution required | 17.0.0 npm 2026-04-23; font metadata says 18.0 | Emoji 17.0 + extras (PUA) | 258 | COLRv0 2.76 MB and black outline 1.52 MB, both official | COLRv0 colour as Twemoji; black version everywhere today |
| **Fluent Emoji** (Microsoft) | MIT ([LICENSE](https://github.com/microsoft/fluentui-emoji/blob/main/LICENSE)) | Yes | repo assets stop at Emoji 15.0 ("Shaking face" present, "Face with bags under eyes" absent) | 15.0 | **No country flags** (rainbow and chequered only) | No font; SVG and 3D PNG | Would need our own COLRv0 build; flat style only |
| Blobmoji | OFL/Apache (Noto fork) | Yes | hobby-maintained | not checked | | | Not recommended |
| Tossface | Custom Toss licence (Korean) | Not checked; not a standard free licence | | | | | Skip |
| Apple, Samsung, JoyPixels | Proprietary | No | | | | | Skip |

Notes on licences:

- CC BY 4.0 and CC BY-SA 4.0 need visible attribution: an "About /
  licences" entry plus `LICENSES/` and `REUSE.toml`, as the bundled
  Source fonts have.
- Noto fonts carry no Reserved Font Name, so a subset or a rebuilt
  COLRv0 copy may keep the name; Source Sans' "Source" RFN is why
  subsetting the UI font to drop ❤ is the wrong fix.

## 3. Icons today

`crates/kyubi-ui/assets/icons/` holds 33 hand-written SVGs (16 px grid,
stroke 1.6, `currentColor`-style masks), 14.9 KB in all, SPDX "The Kyubi
contributors". They were added in `901d337` (2026-12-18, Co-Authored-By
Claude Opus 5.5) for the Suzuri design. So yes: drawn by an AI, not
taken from a set. `assets.rs` exposes them as an `Icon` enum; `icon()`
draws them with GPUI's `svg()`, which paints a mask in the text colour.
`COMPONENT_ICONS` already answers four gpui-component title-bar paths
with Kyubi's own icons.

gpui-component 0.11.0 depends on `gpui-kit-assets` 0.11.0, which
contains all 1,818 Lucide 1.43.0 SVGs (ISC, Feather-derived parts MIT).
gpui-component's widgets ask for Lucide names (`icons/*.svg`).

## 4. Icon sets

| Set | Licence (from repo LICENSE) | Latest (npm) | Styles | Grid | Fit for Kyubi |
|---|---|---|---|---|---|
| **Lucide** | ISC (+MIT for Feather parts) | 1.94.0, 2026-12-17 | Outline | 24, stroke 2 | Already in the dependency tree, matches gpui-component's own icons. Best default |
| **Phosphor** | MIT | core 2.1.1, 2024-03-29 (slow) | Thin, Light, Regular, Bold, Fill, Duotone | 256 | Six themes from one set; slower upstream |
| **Tabler** | MIT | 3.60.0, 2026-12-18 | Outline, Filled | 24, stroke 2 | Largest free set, very active |
| **Material Symbols** | Apache-2.0 | 0.51.0, 2026-12-11 | Outlined, Rounded, Sharp; fill/weight/grade axes | 24 (opsz 20–48) | Familiar Google look; SVGs per style |
| **Fluent UI System Icons** | MIT | 1.1.348, 2026-12-09 | Regular, Filled | 16, 20, 24 … | Native Windows 11 look, has real 16 px drawings |
| **Codicons** | CC BY 4.0 | 0.0.46-24, 2026-07-23 | One | 16 | VS Code look, keyboard-tool feel; smaller set |
| Iconoir | MIT | 7.12.2, 2026-11-04 | Regular, Solid | 24 | Fine alternative |
| ~~Remix Icon~~ | **Changed in January 2026 to "Remix Icon License v1.0"**, which forbids redistributing the icons as a pack ([License](https://github.com/Remix-Design/RemixIcon/blob/master/License)); npm still says Apache-2.0 | 4.9.1 | | | Avoid: not a free licence, and icon themes are packs |
| ~~Pictogrammers MDI~~ | Custom "Pictogrammers Free License" | | | | Avoid for the same reason |

Icon font or SVG? SVG. GPUI's `svg()` already tints masks with the theme
colour; an icon font needs private-use code points or ligatures through
the text system and the per-platform shaping above, and gives nothing an
SVG set lacks. Material Symbols' variable axes are the only real gain of
a font, and its SVGs cover each style.

## 5. How switching would fit Kyubi

Emoji:

1. A pure `kyubi-core` function (D15) splits text into runs: emoji
   presentation (an Extended_Pictographic character followed by VS16, an
   Emoji_Presentation character, a regional-indicator pair, a keycap, a
   tag sequence, ZWJ and modifier sequences) versus text (VS15, or
   default text presentation). Unicode tables are plain data in the
   core.
2. The shell turns runs into `TextRun`s, giving emoji runs the family of
   the chosen emoji set: the platform's (Segoe UI Emoji, Apple Color
   Emoji, Noto Color Emoji) or a bundled one. This fixes ❤️ on every
   platform with nothing bundled.
3. A setting
   `appearance.emoji = "system" | "twemoji" | "openmoji" | "noto-mono"`.
   Which set applies is the core's answer, like the colour theme (AP-1).
   Bundled faces are registered with the UI fonts.
4. The composer is gpui-component's `Input`, which Kyubi does not lay
   out; it keeps the platform behaviour until that widget takes runs.

Icons:

1. `Icon` stays the semantic vocabulary (33 names now). An icon theme
   maps every `Icon`, and every gpui-component path Kyubi answers, to an
   SVG. Built-in themes are compiled in under
   `kyubi/icons/<theme>/<name>.svg`; changing theme changes the asset
   path, so GPUI's image cache needs no invalidation.
2. Each theme has a small manifest (name, licence, origin commit, the
   upstream file for each `Icon`). A script under `scripts/` copies and
   normalises the chosen upstream SVGs (stroke width for 16 px) into the
   tree with their notices kept (D21); a test asserts every theme covers
   every `Icon` and every SVG parses (like `Icon::ALL`).
3. A setting `appearance.icon_theme`, applied through the same core
   answer as the colour theme. The current drawings can stay as the
   `suzuri` theme.
4. User-supplied icon themes from `<config>/icon-themes/` contradict
   "nothing is read from disk" in `assets.rs` and add an SVG-parser
   surface for untrusted files. Leave them for later, with a decision.

Cost: about 15 KB per 33-icon theme; a Twemoji COLRv0 font about 1.5 MB;
a flags-only Twemoji COLRv0 subset 0.18 MB (measured by subsetting the
15.0.3 build).

## 6. Recommendation

1. **Fix the heart now**, with no new dependency: the core run splitter
   plus `TextRun`s with the platform emoji family. On Windows, bundle a
   flags-only Twemoji COLRv0 subset (about 0.18 MB, CC BY 4.0) for
   regional-indicator and tag flags; GPUI 0.3.14 draws it in colour
   there today.
2. **Optional emoji sets after moving to gpui-pre 0.3.16**
   (gpui-component 0.13.0), which detects colour fonts by table on macOS
   and Linux: Twemoji (built by us as COLRv0 from 17.0.3, the
   Sable-style choice), OpenMoji colour, and Noto Emoji or OpenMoji
   black as the symbolic option (Noto Emoji lacks Emoji 16 and 17;
   OpenMoji black has them). Default stays "system". Noto Color Emoji
   waits until GPUI draws COLRv1 (or until someone builds a COLRv0 copy,
   which flattens its gradients). Fluent Emoji is out: no flags, stops
   at 15.0.
3. **Icons: bundle Lucide as the default theme**, since gpui-component
   already draws Lucide and the two would match, and add Phosphor or
   Tabler as a second theme; keep the current drawings as `suzuri`. Ship
   SVGs, not an icon font. Avoid Remix and MDI.

Each of these needs a D-record (emoji rendering, bundled emoji fonts,
icon themes), entries in docs/dependencies.md and `LICENSES/`, and the
gpui-pre bump is its own dependency change under D2.
