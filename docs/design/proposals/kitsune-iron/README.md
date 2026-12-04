# Proposal: Kitsune & Iron

One of the competing design-language proposals listed in
[design-language.md](../../../design-language.md); none has been chosen
([Q117](../../../open-questions.md#for-the-user)). This proposal
specifies a visual identity for Kyubi: the nine-tailed fox mascot, the
icon and logotype derived from it, the Fox and Rust colourscheme
("Kitsune & Iron") with values for all four built-in themes, and the
visual rules for tiling panels, account markers and keyboard overlays.
It complements [ui-and-keyboard.md](../../../ui-and-keyboard.md), which
owns the workspace layout, keymap, token names and accessibility rules.

Status: **proposed**, 2026-11-30. No crate embeds these assets. The TOML
themes, marks and mockups live in this folder. It was written in a
separate session on branch `t3/kyubi-design-language` (commit `3be9f12`)
and moved here unchanged except for its links, this header and the
[Provenance and open issues](#provenance-and-open-issues) section.

## Contents

- [Visual thesis](#visual-thesis)
- [Local-only identity (D23)](#local-only-identity-d23)
- [The Kyūbi mascot](#the-kyūbi-mascot)
- [Icon and logotype](#icon-and-logotype)
- [Colourscheme: Kitsune & Iron](#colourscheme-kitsune--iron)
- [Typography and spacing](#typography-and-spacing)
- [Chrome, focus and account identity](#chrome-focus-and-account-identity)
- [Asset inventory](#asset-inventory)
- [Provenance and open issues](#provenance-and-open-issues)
- [Who made what](#who-made-what)

## Visual thesis

Kyubi is a keyboard-driven, formally verified Rust Matrix client where
several accounts stay live side by side in one window. Its visual
language draws from two concrete materials: Japanese woodblock print
craft (*shin-hanga* and *kamon* heraldry) and forged ironware (*tetsu*
iron and oxidized rust).

Four rules govern every visual choice:

- **One fox, nine tails.** The mascot's nine fanning tails stand for
  independent accounts running in parallel from one composed body. The
  interface makes that multiplicity legible at a glance through
  colour-plus-text account markers, never hiding accounts behind a
  switcher.
- **Structure carries meaning, not decoration.** Panels meet along 1 px
  hairline dividers with square (`0 px`) outer corners. Colour shifts
  between docks (`background`) and the centre (`surface`), focus frames
  (`accent` and `focus_ring`) and link chips all report real workspace
  state from `kyubi-core::layout`.
- **Warm iron, never flat black or soft cream.** Dark mode uses forged
  cast-iron soot (`#120F0D`) and charred cedar (`#1A1613`). Light mode
  uses unbleached mineral paper (`#FAF8F5`) inside the centre against
  cooler ash washi (`#EFECE6`) in the docks, so reading canvases stay
  bright and quiet while regions stay distinct.
- **Calm clarity under density.** Every built-in theme passes WCAG 2.2
  SC 1.4.3 (at least 4.5:1 for text) and SC 1.4.11 (at least 3.0:1 for
  `focus_ring`, `border`, `accent` and all eight account marker
  colours), with colour never used as the only signal (SC 1.4.1).

## Local-only identity (D23)

**Decided ([D23](../../../architecture.md#decision-records)).** Nothing
that leaves the machine names Kyubi. The mascot, icon, logotype and
theme colours exist strictly locally: in the OS application bundle,
taskbar and window title bar, the empty centre's start panel,
documentation and the repository. They are never sent as an OAuth
`logo_uri`, device display name, User-Agent or custom Matrix event type.

## The Kyūbi mascot

The mascot is **Kyūbi**, a seated nine-tailed red fox (*kitsune*)
rendered in faceted geometric planes inspired by Japanese woodblock
printmaking.

- **Posture and character.** Seated upright in a calm three-quarter
  stance, front paws tucked neatly together, head alert and facing the
  reader. Eyes are narrow, steady amber-gold slits — watchful rather
  than aggressive or cartoonish.
- **Exact nine-tail fan.** Exactly nine distinct, crescent-curved tails
  fan symmetrically behind the body: four arching left, four arching
  right and one taller central crown tail rising behind the head. Each
  tail ends in a sharp, white-tipped chevron tuft.
- **Coat and materials.** Oxidized iron-rust vermilion (`#EC642B` /
  `#C74315`) across the body and tails, burnt sienna shadow facets
  (`#9E2E0C`), amber-ochre highlights (`#E8963A`), unbleached washi bone
  (`#F2ECE4` / `#FFFFFF`) on the muzzle, chest ruff and all nine tail
  tips, and cast-iron soot (`#14100E` / `#1C1613`) on the ear tips,
  paws, nose and structural contours.
- **Two grounds.** Full editorial illustrations on both dark
  ([kyubi-mascot-dark.png](brand/kyubi-mascot-dark.png)) and light
  ([kyubi-mascot-light.png](brand/kyubi-mascot-light.png)) grounds are
  used in documentation, release notes, the empty centre's start panel
  and showcase banners.

## Icon and logotype

### App icon

[kyubi-icon.png](brand/kyubi-icon.png) distils the nine-tailed mascot
into a single bold silhouette inside a forged cast-iron rounded squircle
(`1024 × 1024`, dark charcoal gradient with a top-lit bronze chamfered
rim).

- **Coiled nine-tail *kamon* spiral.** Rather than radiating thin
  separate spikes that break down at small taskbar sizes, the nine tails
  wrap smoothly around the head in a unified circular vortex inspired by
  Japanese *tomoe* and *kamon* crests. Layered oxidized rust (`#C74315`,
  `#EC642B`), burnished copper-amber (`#F29B44`) and crisp washi-bone
  tips (`#F2ECE4`) keep the spiral legible from `512 px` down to
  `32 px`.
- **Three-quarter fox head.** Centered inside the negative-space core of
  the spiral, with dark-tipped upright ears, sculpted bone-white cheek
  fur and calm narrow eyes.

### Monochrome mark

[kyubi-icon-mono.svg](brand/kyubi-icon-mono.svg) reduces the coiled
spiral crest to a single `currentColor` geometric silhouette (`64 × 64`
native, tested down to `16 × 16` px): three sweeping outer swirl arcs
enclosing a simplified fox head with `evenodd` eye cutouts. Use it where
colour is disallowed, such as monochrome system trays or high-contrast
badges.

### Logotype

[kyubi-logotype-dark.png](brand/kyubi-logotype-dark.png) and
[kyubi-logotype-light.png](brand/kyubi-logotype-light.png)
pair the circular coiled nine-tail spiral mark (without the squircle
container) with a geometric lowercase wordmark **`kyubi`** (matching
[AGENTS.md](../../../../AGENTS.md): lowercase in marks and code,
sentence case "Kyubi" in prose).

- **Wordmark cues.** Bold geometric-humanist lowercase sans-serif in
  Washi Bone (`#F2ECE4` on dark) or Sumi Iron (`#1C1613` on light), with
  the tittle of the `i` set in Kitsune Rust (`#EC642B` dark, `#C74315`
  light) to tie the wordmark back to the crest.
- **Light adaptation.** On `#FAF8F5` mineral paper, crisp `#1C1613` sumi
  contours separate the white tail tips and cheek highlights from the
  background without losing the spiral's weight.
- **Clearspace and minimum size.** Keep at least the height of the `i`
  tittle clear on all four sides. Do not render the horizontal lockup
  narrower than `120 px`; below that width, use the icon or monochrome
  mark alone. Never place the dark lockup on a light surface.

## Colourscheme: Kitsune & Iron

The palette implements every semantic token group defined in
[ui-and-keyboard.md](../../../ui-and-keyboard.md#theme-files-and-tokens)
across all four built-in themes: `kyubi-dark`, `kyubi-light`,
`kyubi-high-contrast-dark` and `kyubi-high-contrast-light`.

### Core brand anchors

| Swatch | Dark hex | Light hex | Role |
|---|---|---|---|
| Kitsune Rust | `#EC642B` | `#C74315` | Primary accent, focused group frame, active brand energy |
| Ember Ochre | `#F69648` | `#9E5E0A` | Keyboard focus ring (dark), warnings, hint badges |
| Washi Bone | `#F2ECE4` | `#FAF8F5` | Primary ink (dark), primary reading canvas (light) |
| Tetsu Soot | `#120F0D` | `#1C1613` | Outer dock ground (dark), primary sumi ink (light) |
| Iron Ash | `#B5A89C` | `#5E5249` | Muted metadata, timestamps, secondary labels |
| Copper Patina | `#4DBA97` | `#1C7A5C` | Verified E2EE shields, Tor ready status, success |

### Standard themes (`kyubi-dark` and `kyubi-light`)

Every contrast ratio below was computed directly from sRGB relative
luminance against each theme's `surface` (`#1A1613` dark, `#FAF8F5`
light) on 2026-11-30. Every text token also exceeds 4.5:1 against
`background`, `surface_raised`, `overlay`, `code_background`,
`selection`, `own_message` and `mention_highlight`; every UI and account
token exceeds 3.0:1 against `background`, `surface` and
`surface_raised`.

| Group | Token | `kyubi-dark` | Ratio on dark `surface` | `kyubi-light` | Ratio on light `surface` |
|---|---|---|---|---|---|
| Surfaces | `background` | `#120F0D` | — | `#EFECE6` | — |
| Surfaces | `surface` | `#1A1613` | — | `#FAF8F5` | — |
| Surfaces | `surface_raised` | `#231E1A` | — | `#FFFFFF` | — |
| Surfaces | `overlay` | `#2B2520` | — | `#FFFFFF` | — |
| Surfaces | `border` | `#78695E` | 3.41:1 | `#887C72` | 3.83:1 |
| Surfaces | `divider` | `#2F2823` | — | `#DCD5CB` | — |
| Text | `text` | `#F2ECE4` | 15.32:1 | `#1C1613` | 16.88:1 |
| Text | `text_muted` | `#B5A89C` | 7.74:1 | `#5E5249` | 7.13:1 |
| Text | `text_disabled` | `#7A6E65` | 3.74:1 | `#8A7E74` | 3.74:1 |
| Text | `link` | `#F5864D` | 7.19:1 | `#B83B12` | 5.39:1 |
| Text | `code_background` | `#151210` | — | `#F0EBE3` | — |
| State | `accent` | `#EC642B` | 5.50:1 | `#C74315` | 4.67:1 |
| State | `focus_ring` | `#F69648` | 8.03:1 | `#B83B12` | 5.39:1 |
| State | `selection` | `#3A2318` | — | `#F7DFD3` | — |
| State | `hover` | `#2A231E` | — | `#EAE3D9` | — |
| State | `danger` | `#F0564A` | 5.25:1 | `#C42B23` | 5.33:1 |
| State | `warning` | `#E8A43C` | 8.40:1 | `#9E5E0A` | 4.88:1 |
| State | `success` | `#4DBA97` | 7.52:1 | `#1C7A5C` | 4.97:1 |
| Matrix | `mention_highlight` | `#442616` | — | `#FCE6D8` | — |
| Matrix | `unread_badge` | `#E86A33` | 5.77:1 | `#C74315` | 4.67:1 |
| Matrix | `highlight_badge` | `#F0564A` | 5.25:1 | `#C42B23` | 5.33:1 |
| Matrix | `own_message` | `#201915` | — | `#F5EFE8` | — |
| Matrix | `spoiler` | `#362E28` | — | `#DDD5CA` | — |
| Matrix | `shield_warning` | `#E8A43C` | 8.40:1 | `#9E5E0A` | 4.88:1 |
| Matrix | `shield_error` | `#F0564A` | 5.25:1 | `#C42B23` | 5.33:1 |
| Hints | `hint_label_background` | `#F6A63B` | 9.49:1 (pair) | `#1C1613` | 12.55:1 (pair) |
| Hints | `hint_label_text` | `#120F0D` | 9.49:1 (pair) | `#FCD28B` | 12.55:1 (pair) |

Notice the intentional split between `border` and `divider`: `divider`
separates adjacent regions and timeline days quietly without visual
noise, while `border` outlines interactive controls (inputs, chips,
buttons, inactive checkboxes) at over 3:1 so Kyubi's contrast validator
passes SC 1.4.11 on every control.

### Account identity palette (`account_1` to `account_8`)

When `accounts.marker_color = "auto"`, `kyubi-core` assigns each account
an indexed slot from `account_1` to `account_8` in registry order.
Adjacent slots alternate warm and cool hues so the first four accounts
in a multi-account window stay clearly distinguishable even under
red-green colour-vision deficiency.

| Slot | Name | `kyubi-dark` | Dark ratio | `kyubi-light` | Light ratio |
|---|---|---|---|---|---|
| `account_1` | Kitsune Rust | `#F06E35` | 5.98:1 | `#C74315` | 4.67:1 |
| `account_2` | Copper Patina | `#4DBA97` | 7.52:1 | `#18785B` | 5.11:1 |
| `account_3` | Slate Indigo | `#67A4E8` | 6.89:1 | `#265EA8` | 6.10:1 |
| `account_4` | Amber Ochre | `#E5A93B` | 8.62:1 | `#9A5E08` | 4.98:1 |
| `account_5` | Wisteria Plum | `#C882E0` | 6.61:1 | `#8439A3` | 6.40:1 |
| `account_6` | Camellia Rose | `#E8718C` | 6.14:1 | `#B5315A` | 5.58:1 |
| `account_7` | Moss Cedar | `#8FC454` | 8.73:1 | `#4B751C` | 5.13:1 |
| `account_8` | River Frost | `#57B9D1` | 7.93:1 | `#16728C` | 5.19:1 |

### High-contrast themes

`kyubi-high-contrast-dark` (`#0A0908` / `#12100E` grounds, `#FFFFFF`
ink, 18.98:1 text contrast, 6.88:1 `border`, 11.09:1 `focus_ring`) and
`kyubi-high-contrast-light` (`#F2EFEA` / `#FFFFFF` grounds, `#0D0A08`
ink, 19.74:1 text contrast, 8.22:1 `border`, 8.58:1 `focus_ring`) exceed
WCAG 2.2 AAA (7.0:1) on all text tokens and 4.5:1 on every border, focus
ring, state and account marker colour. Their full token sets live in
[kyubi-high-contrast-dark.toml](themes/kyubi-high-contrast-dark.toml)
and
[kyubi-high-contrast-light.toml](themes/kyubi-high-contrast-light.toml).

## Typography and spacing

### Typeface pairing

- **UI sans:** `IBM Plex Sans`, falling back to `Segoe UI Variable`,
  `SF Pro Text`, `Noto Sans` and system sans-serif. Chosen for open
  counters in compact room lists, crisp sentence-case legibility and
  native tabular figures (`font-variant-numeric: tabular-nums`) on
  timestamps and unread counts.
- **Technical monospace:** `IBM Plex Mono`, falling back to
  `Cascadia Code`, `JetBrains Mono`, `SF Mono` and system monospace.
  Used for keycaps (`ctrl-w v`, `space l t`), account tags (`WRK`,
  `TOR`), link chips, code blocks, MXIDs and status readouts.

### Type scale

All sizes scale uniformly with Kyubi's UI scale (`secondary-=` /
`secondary--` / `secondary-0`), anchored to a `13.5 px` base body size:

| Role | Family | Size | Weight | Line height | Notes |
|---|---|---|---|---|---|
| Panel title | Sans | `13.5 px` | 600 | `18 px` | Sentence case, never all-caps |
| Message body | Sans | `13.5 px` | 400 | `20 px` | Max readable measure ~74 ch |
| Room list entry | Sans | `13 px` | 500 | `18 px` | Unread entries step to 600 |
| Tab title | Sans | `12.5 px` | 500 | `16 px` | Italic with `preview` pill for preview panels |
| Metadata, timestamp | Mono / Sans | `11.5 px` | 400 | `16 px` | `tabular-nums`, `text_muted` |
| Account tag, keycap, hint | Mono | `10.5 px` | 600 | `14 px` | High-contrast chips and `Kbd` |

### Spacing and radii

- **Base grid:** `4 px` rhythm (`4`, `8`, `12`, `16`, `24`).
- **Dock widths:** Measured in `em` of the UI font (`28 em` left dock,
  `32 em` right dock, `12 lines` bottom dock), per
  [ui-and-keyboard.md](../../../ui-and-keyboard.md#regions).
- **Corner radii:** Deliberately tight so tiling seams stay
  architectural:
  - `0 px`: region edges, split dividers, panel frames, tab bars;
  - `3 px`: keycaps (`Kbd`), hint labels, account tag chips, unread
    counters;
  - `4 px`: composer textarea, filter inputs, link chips, selected
    timeline rows, code blocks;
  - `6 px`: floating overlays (command palette, quick switcher,
    which-key sheet, confirmation dialogs).

## Chrome, focus and account identity

### Focus frame and keyboard ring

Focus determines which account sends read receipts and typing notices
([D11](../../../architecture.md#decision-records)), so focus visibility
is a privacy control, not a stylistic flourish:

- **Focused tab group (always visible, mouse or keyboard):** a `1 px`
  frame in `accent` (`#EC642B` dark / `#C74315` light) plus a `2 px` top
  accent rule on the active tab in `surface_raised`. Unfocused tab
  groups step back into `background` tab strips with `divider` seams.
- **Focused interactive element (keyboard focus):** a `2 px` ring in
  `focus_ring` (`#F69648` dark / `#B83B12` light), offset by `1 px`.
- **Selected timeline event:** tinted with `selection` and bordered on
  the left by a `2 px` `focus_ring` bar, revealing full timestamp,
  encryption shield detail and inline key hints (`r`, `t`, `+`, `e`)
  that replace hover-only affordances.

### Account identity markers

Every room-list entry, tab, panel header and composer carries an account
identity marker combining colour and text (WCAG 2.2 SC 1.4.1):

- **Room-list entry:** a `3 px` left edge bar in the account's
  `account_N` colour plus a monospace tag pill (`WRK`, `TOR`, `PRV`, up
  to 3 characters, or the full label when no tag is set). Tor accounts
  add a subtle `tor` route cue in `text_muted` or `success`.
- **Tab:** the `account_N` colour dot and tag beside the room name.
- **Panel header and composer guard:** full account label, tag, MXID and
  network/E2EE status in words
  (`Sending as Work [WRK] · @kai:work.example · E2EE`), with a `2 px`
  top or left rail in the account's colour on the composer so the user
  cannot mistake which account is about to transmit.

### Links, previews and overlays

- **Link chips** sit quietly in panel headers and tab bars using
  `surface_raised`, `1 px` `divider` (or `border` when hovered/focused)
  and monospace labels: `→ Rooms` on a filter driver,
  `filtered by: Spaces = Matrix Core` on a driven room list, `← Rooms`
  or `← threads of #rust-verus` on incoming target tab bars, and
  `threads: beside` on a timeline with a live thread place.
- **Preview tabs** set their title in italics with a muted `preview`
  badge so glances stay visually distinct from committed tabs.
- **Hint mode** paints `hint_label_background` / `hint_label_text`
  (`9.49:1` dark, `12.55:1` light) badges directly on targets with a
  `1 px` dark halo so labels never blend into avatars or message text.
- **Which-key and command palette** float on `overlay` with a crisp
  `1 px` `border`, never blurred or shadowed into softness, and respect
  `App::reduce_motion`.

## Asset inventory

| Path | Description |
|---|---|
| [brand/kyubi-mascot-dark.png](brand/kyubi-mascot-dark.png) | Full nine-tailed fox mascot illustration on `#120F0D` cast-iron ground (`1024 × 1024`) |
| [brand/kyubi-mascot-light.png](brand/kyubi-mascot-light.png) | Full nine-tailed fox mascot illustration on `#FAF8F5` mineral washi ground (`1024 × 1024`) |
| [brand/kyubi-icon.png](brand/kyubi-icon.png) | Flagship desktop app icon (`1024 × 1024` squircle, coiled nine-tail spiral crest) |
| [brand/kyubi-icon-mono.svg](brand/kyubi-icon-mono.svg) | Single-colour monochrome coiled mark for `16 px`–`64 px` tray and badge use |
| [brand/kyubi-logotype-dark.png](brand/kyubi-logotype-dark.png) | Coiled nine-tail crest + geometric `kyubi` wordmark on `#120F0D` dark ground |
| [brand/kyubi-logotype-light.png](brand/kyubi-logotype-light.png) | Coiled nine-tail crest + geometric `kyubi` wordmark on `#FAF8F5` light ground |
| [themes/kyubi-dark.toml](themes/kyubi-dark.toml) | Candidate `kyubi-dark` semantic theme tokens |
| [themes/kyubi-light.toml](themes/kyubi-light.toml) | Candidate `kyubi-light` semantic theme tokens |
| [themes/kyubi-high-contrast-dark.toml](themes/kyubi-high-contrast-dark.toml) | Candidate `kyubi-high-contrast-dark` AAA theme tokens |
| [themes/kyubi-high-contrast-light.toml](themes/kyubi-high-contrast-light.toml) | Candidate `kyubi-high-contrast-light` AAA theme tokens |
| [mockups/kyubi-app-dark.png](mockups/kyubi-app-dark.png) | Desktop workspace mockup render in `kyubi-dark` (`1440 × 900`) |
| [mockups/kyubi-app-light.png](mockups/kyubi-app-light.png) | Desktop workspace mockup render in `kyubi-light` (`1440 × 900`) |
| [mockups/kyubi-app-dark.html](mockups/kyubi-app-dark.html) | Self-contained HTML source for the dark mode desktop mockup |
| [mockups/kyubi-app-light.html](mockups/kyubi-app-light.html) | Self-contained HTML source for the light mode desktop mockup |

## Provenance and open issues

Added when the proposals were merged, 2026-11-30.

- **The marks are raster images.** The mascots, the app icon and the
  logotypes are PNG files converted from JPEG output of image-generation
  subagents ([Who made what](#who-made-what)); no prompt, vector source
  or generator is in the repository. Only the monochrome mark
  (`brand/kyubi-icon-mono.svg`) is vector. Shipping the icon at every
  platform size, or editing the marks, would need them redrawn as
  vectors.
- **The mockups fetch fonts.** Both mockup pages `@import` IBM Plex Sans
  and Mono from `fonts.googleapis.com`, so opening them contacts Google.
  Without the network they fall back to the system fonts listed in their
  CSS.
- **Contrast is computed, not verified.** The theme files said they were
  "verified against WCAG". In this repository *verified* is reserved for
  Verus proofs, so their comments now say "checked". The ratios were
  computed by the authoring session's script, which is not in the
  repository.
- **IBM Plex** is OFL-1.1 with the Reserved Font Name "Plex" (IBM/plex
  `LICENSE.txt`, read 2026-11-30); bundling it is part of
  [Q116](../../../open-questions.md#for-the-user).

## Who made what

Made on 2026-11-30 in one session of the T3 Code thread "Ninetails
Mascot Design Language", through the Antigravity provider, on branch
`t3/kyubi-design-language`. This record was reconstructed from that
thread's activity log during the merge, by Claude Opus 5.5; the
authoring session did not write one. Model names are as the thread
records them.

| Part | Made by | How |
|---|---|---|
| This README, the palette and the four TOML themes | Gemini 4 Neon (`gemini-4-neon`, run as `gemini-4-neon-high`), the session's lead | Hand-written; contrast computed by a Python script that is not in the repository |
| The mascots (`brand/kyubi-mascot-dark.png`, `-light.png`) | Two image-generation subagents the lead started, "Mascot Illustrator" and "Light Mascot Illustrator" | Generated JPEGs, converted to PNG with ffmpeg. The thread does not name the image model |
| The app icon (`brand/kyubi-icon.png`) | An image-generation subagent, "App Icon Designer" | As above. It replaced the lead's first icon, an SVG of radiating spikes drawn by a script, which the user called horrible |
| The logotypes (`brand/kyubi-logotype-dark.png`, `-light.png`) | Image-generation subagents, "Logotype Designer", "Dark Logotype Designer" and "Light Logotype Designer" | As above |
| The monochrome mark (`brand/kyubi-icon-mono.svg`) | Gemini 4 Neon | Hand-written SVG |
| The mockups (`mockups/*.html`, `*.png`) | Gemini 4 Neon | HTML generated by a Python script that is not in the repository, with the icon embedded as base64; PNGs captured from T3 Code's HTML preview |
| The move into this folder, the header and the [Provenance and open issues](#provenance-and-open-issues) section | Claude Opus 5.5 (`claude-opus-5-5`), in the session that merged the proposals | Links and framing only; the design is unchanged |
