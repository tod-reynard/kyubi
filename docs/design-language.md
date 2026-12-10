# Design language

Kyubi has no settled look. This document lists the competing proposals
for its design language, says what each must cover, and compares them.
Choosing one, or a mix, is [Q117](open-questions.md#for-the-user). Each
proposal is *proposed* in the sense of the status words in
[README.md](README.md), a recommendation that nothing depends on, and
none is *decided*. The workspace draws with the placeholder colours in
`crates/kyubi-ui/src/theme.rs`.

## Contents

- [The proposals](#the-proposals)
- [What a proposal covers](#what-a-proposal-covers)
- [Where they differ](#where-they-differ)
- [What every proposal must respect](#what-every-proposal-must-respect)
- [Adding a proposal](#adding-a-proposal)
- [Choosing](#choosing)

## The proposals

Each lives in its own folder under
[design/proposals/](design/proposals/), with a `README.md` that is its
write-up. The first two were written on 2026-11-30 from the same brief:
a nine-tailed fox mascot, an icon and logotype based on it, a colour
scheme from fox and rust colours, and mockups of the app in light and
dark mode; later proposals extend the design for accepted decisions and
exploratory plans.

| Proposal | Folder | Made by | In one line |
|---|---|---|---|
| **Foxfire** | [design/proposals/foxfire/](design/proposals/foxfire/README.md) | Claude Opus 5.5; the mascot by a Claude Fable 5.2 subagent | Fox and rust on cool blue-grey iron, with foxfire blue as the one cool hue for links and the keyboard selection; a painterly fur mascot drawn by a script; a flat faceted icon; interactive HTML mockups |
| **Kitsune & Iron** | [design/proposals/kitsune-iron/](design/proposals/kitsune-iron/README.md) | Gemini 4 Neon; the mascots, icon and logotypes by image-generation subagents whose model is not recorded | Woodblock-print fox and rust on warm cast-iron soot and washi paper; a coiled *kamon* spiral icon; all four built-in themes as TOML, high contrast included; static mockups |
| **Kurogane** | [design/proposals/kurogane/](design/proposals/kurogane/README.md) | Gemini 4 Neon (High); reuses Foxfire's and Kitsune & Iron's vector marks | Neutral graphite-iron and milled paper combining fox ember focus with foxfire-blue selection; an L-shaped navigator (left account avatar dock, top space tabs, left room/subspace tree) paired with D17 splits, a focus-following right members dock and a single-line MXID-placeholder composer; all four TOML themes and an offline interactive HTML mockup |
| **Suzuri** | [design/proposals/suzuri/](design/proposals/suzuri/README.md) | Gemini 4 Neon (XHigh); reuses Foxfire's and Kitsune & Iron's vector marks | Mineral basalt inkstone and cool stone-ash paper with seal amber-copper focus and kingfisher-teal selection; keeps the G2 navigator inside the left dock (avatar-only account strip over a single vertical space rail, optional multi-select), hides single-panel tab bars, embeds inline per-panel member sidebars, and showcases UIs for all nine exploratory plans under `docs/plans/` plus hashed attachment filenames |

Each proposal's README ends with a *Who made what* table: which model
made each part, and how.

Foxfire's mascot went through two rejected drafts and its icon through
one; its README records them. Kitsune & Iron replaced a first icon of
radiating spikes with the spiral.

## What a proposal covers

A proposal answers, for the whole app:

- **The mascot**, and how it is drawn and edited.
- **The marks**: the app icon at every platform size (16 px to 1024 px),
  a small-size or monochrome variant, and the logotype.
- **Colour**: a value for every token of
  [Theme files and tokens](ui-and-keyboard.md#theme-files-and-tokens) in
  `kyubi-light` and `kyubi-dark`, ideally also the two high-contrast
  themes, with contrast ratios for the validator's pairs. A proposal may
  add tokens; it says so, and the design record's table changes only
  when the proposal is chosen.
- **Type**: the interface and monospace faces and a scale, with each
  face's licence.
- **Chrome rules**: how focus, selection, account markers, link chips,
  overlays and hint labels use the tokens.
- **Mockups** of the workspace in both modes, using the glossary's
  regions, panels and tab groups.

## Where they differ

Values were read from Foxfire and Kitsune & Iron on 2026-11-30, from
Kurogane on 2026-12-08, and from Suzuri on 2026-12-10.

| Aspect | Foxfire | Kitsune & Iron | Kurogane | Suzuri |
|---|---|---|---|---|
| Neutrals | Cool blue-grey iron: dark `background` `#111519`, light `#E9EDF0` | Warm soot and washi: dark `background` `#120F0D`, light `#EFECE6` | Neutral graphite-iron and milled paper: dark `background` `#101216`, light `#ECEEF2` | Mineral basalt inkstone and cool stone-ash paper: dark `background` `#111415`, light `#E7ECEC` |
| Accent (dark / light) | `#F5822F` / `#BF4D0C` | `#EC642B` / `#C74315` | `#F27D2C` / `#C24E0E` | `#EA742E` / `#BA450B` |
| Links and selection | Foxfire blue (`link` `#72BDF2` dark); selection is cool, so it differs from the warm mention tint | Rust (`link` `#F5864D` dark); selection is a warm tint | Foxfire blue (`link` `#6CB8F6` dark); cool selection differs from warm mentions | Kingfisher teal (`link` `#5BC7C5` dark, `#0D6A6D` light); cool selection differs from warm mentions |
| `account_1` | Foxfire blue, so the first account differs from the accent | Kitsune Rust, the accent's own hue | Foxfire blue, so the first account differs from the accent | Kingfisher teal, distinct from the amber-copper accent |
| Layout shell | Stacked space list over merged room list in left dock (pre-D38) | Stacked space list over merged room list in left dock (pre-D38) | Far-left account avatar dock, top space tabs, left room/subspace treeview, centre single-or-split stage, right focus-following members dock (proposes refining D38) | G2 navigator strictly inside left dock (horizontal account avatar strip with profile pictures or MXID-hashed fallback initials, no 3-letter tags, over a single vertical space rail with wide/G5 toggle and optional multi-select), `On screen` list, auto-hidden single-panel tab bars, italic preview tabs, inline per-panel member sidebars, bottom-dock `Tasks`, slim window bar without perspective pills by default |
| Composer | Two-row header + input | Multi-row header, reply bar, input and footer | Single-line (`40 px`) bar with `Send [un]encrypted as @user:server to #room:server` placeholder, inline sender chip while typing and symbolic right-side icons | Single-line (`40 px`) bar with account colour rail, explicit `[un]encrypted` + MXID + canonical `#alias:host` (or room name) placeholder across room and thread composers, inline sender chip while typing and attachment button launching the pre-send image redaction editor |
| Mascot | Seated red fox, painterly fur, nine tails fanned; SVG generated by a seeded script | Seated red fox in faceted woodblock planes, nine tails fanned; two PNGs, one per background | Reuses Foxfire's scripted vector mascot | Reuses Foxfire's scripted vector mascot |
| App icon | Flat faceted head in front of a fan of nine tails, SVG; head alone at 32 px and below | Coiled nine-tail *kamon* spiral around a fox head, PNG; a monochrome SVG mark for 16 px to 64 px | Reuses Foxfire's faceted SVG (48 px+) and Kitsune & Iron's monochrome *kamon* SVG (16–32 px) | Reuses Foxfire's faceted SVG (48 px+) and Kitsune & Iron's monochrome *kamon* SVG (16–32 px, tinted via `currentColor`) |
| Logotype | Hand-drawn monoline `kyubi`, SVG, the *i* dotted with a fox-orange flame | Spiral crest beside a geometric `kyubi`, PNG, the *i* dotted in rust | Reuses Foxfire's vector logotype | Reuses Foxfire's vector logotype |
| Type | Atkinson Hyperlegible Next and Mono, 13 px base | IBM Plex Sans and Mono, 13.5 px base | IBM Plex Sans and Mono, 13.5 px base (offline system fallbacks in mockup) | Source Sans 3 and JetBrains Mono, 13.5 px base (offline system fallbacks in mockup) |
| Themes | `kyubi-light`, `kyubi-dark` as CSS custom properties | All four, high contrast included, as TOML in the R7 theme-file shape | All four, high contrast included, as TOML in the R7 theme-file shape | All four, high contrast included, plus two declarative child examples (`suzuri-floating-cards.toml`, `iron-98.toml`) exercising `runtime-theming.md`, each carrying 24 WCAG-checked `user_colors` (`15°` hue steps, AA in standard themes, AAA `>= 7:1` in both high-contrast themes) |
| Extra tokens | `on_accent` (text on `accent` and `highlight_badge`) | None | `on_accent` (text on `accent` and `highlight_badge`) | `on_accent`, optional `bevel_light` and `bevel_dark`, plus 24-swatch `[users].user_colors` ([User colours](ui-and-keyboard.md#user-colours)) |
| Radii | Panels 0, controls 4 px, overlays 8 px | Panels 0, keys 3 px, inputs 4 px, overlays 6 px | Panels 0, controls 4–8 px, account avatars 11 px, overlays 8 px | Panels 0, controls 5 px, account avatars 7 px (4 px inline), overlays 8 px (overridable at runtime via theme recipes) |
| Mockups | Two interactive HTML screens: the workspace with which-key, palette, switcher and hint mode, and a start panel with accounts and Tor; follow the system mode with a switch | One workspace screen per mode as HTML and PNG; the HTML fetches fonts from Google | One offline interactive HTML workspace plus nine frameless PNG renders covering all four themes, default and split multi-account layouts, and the palette, which-key and hint overlays | One offline interactive HTML workspace (10 scenes with recursive vertical/horizontal/nested splits, live 5-zone drag-and-drop and resizable dividers, covering default, splits/multi-select, threads, image redaction + hashed filenames, background tasks, privacy dashboard, VPN proxy pools, live runtime theming, live i18n/l10n and exploratory plugins) plus 16 frameless `1440 × 900` PNG renders |
| Editable sources | Every mark is SVG; the mascot has a generator | Only the monochrome mark is vector; the rest are generated raster images with no source | All referenced marks are SVG; inline SVG avatars and icons in the mockup | All referenced marks are SVG; inline SVG icons and redaction screenshot in the mockup |

All four proposals keep panels square with 1 px dividers by default,
frame the focused tab group in the accent, reserve `border` for controls
at 3:1 and `divider` for structure, and never rely on colour alone for
account identity (pairing colour with a profile picture, initials, text
tag or explicit MXID).

## What every proposal must respect

These are design decisions or requirements already in the record, not
choices a proposal makes:

- **The marks are local-only**
  ([D23](architecture.md#decision-records)): never an OAuth `logo_uri`,
  an avatar, a device name or anything else that leaves the machine.
- **Contrast**: the validator's pairs in
  [Theme files and tokens](ui-and-keyboard.md#theme-files-and-tokens),
  4.5:1 for text and 3:1 for `border`, `accent`, `focus_ring` and the
  account colours, and colour never the only signal
  ([Account identity markers](ui-and-keyboard.md#account-identity-markers)).
- **The glossary's terms** in mockups and rules: region, dock, tab
  group, panel, link.
- **Licences** ([D21](architecture.md#decision-records)): fonts and any
  reused artwork must be compatible with GPL-3.0-or-later and recorded
  with their source.
- **No network in the record.** Mockups in the repository should open
  from disk without contacting anyone. Kitsune & Iron's mockups do not
  yet meet this; its README says so.

## Adding a proposal

Put it in a new folder, `docs/design/proposals/<name>/`, with a
`README.md` that covers
[What a proposal covers](#what-a-proposal-covers) and says how its marks
were made. Add it to the tables above. Do not edit another proposal's
design to make yours fit; note a disagreement here instead. Every file
carries the REUSE header, or relies on `REUSE.toml`.

## Choosing

Choosing is [Q117](open-questions.md#for-the-user), and the typeface
within it is [Q116](open-questions.md#for-the-user). A choice may take
parts from several proposals, such as one proposal's mascot with
another's palette. The answer becomes a D-record. The chosen values then
move into `theme.rs` and the built-in theme files, the design record's
token table gains any tokens the choice adds, and the marks are prepared
for shipping ([TODO.md](../TODO.md)). The proposals not chosen stay in
the repository as the record of what was considered.
