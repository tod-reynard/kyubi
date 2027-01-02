# Design language

Kyubi's design language is **Suzuri**, chosen on 2026-12-16
([D91](architecture.md#decision-records)). The living visual
specification, brand marks and interactive mockups live directly under
[design/](design/README.md) (opened in a browser via
[design/index.html](design/index.html) and
[design/mockups/workspace.html](design/mockups/workspace.html)) and are
edited in place from 2026-12-17 onward. The first part of this document
summarises how `crates/kyubi-ui` implements the design; the rest keeps
the frozen historical proposals, what each had to cover, and how they
compare.

## Contents

- [The language kyubi uses](#the-language-kyubi-uses)
  - [Colour and type](#colour-and-type)
  - [Window](#window)
  - [Navigator](#navigator)
  - [Timeline](#timeline)
  - [Settings editor](#settings-editor)
  - [What the spec shows and the app does not](#what-the-spec-shows-and-the-app-does-not)
- [The proposals](#the-proposals)
- [What a proposal covers](#what-a-proposal-covers)
- [Where they differ](#where-they-differ)
- [What every proposal must respect](#what-every-proposal-must-respect)
- [Adding a proposal](#adding-a-proposal)
- [Choosing](#choosing)

## The language kyubi uses

*Built 2026-12-16.* Keys, actions and accessibility are in
[ui-and-keyboard.md](ui-and-keyboard.md); this section says how things
look and why. Sizes are design pixels, `scaled()` in
`crates/kyubi-ui/src/theme.rs`, which follow the interface's text size.

### Colour and type

The language serves a newcomer with a mouse and a power user without one
([D200](architecture.md#decision-records)). At rest a window with one
room open looks like any chat app. Tab bars, link chips, hint labels and
the like are drawn when they are in use, and a key is named beside the
thing it does, never in its place.

Two warm and cool signals never change places. **Amber-copper**
(`accent`) says where the keyboard is and what needs the user: the
focused panel's frame (one quiet solid pixel), a mention, the count of
mentions, the line above new messages. **Kingfisher teal** (`link`,
`selection`) says what is chosen: the selected message, the browsed
space, the open room, a link. Everything else is mineral grey on four
surfaces, from `background` at the window's edges to `overlay` on top.

The values are the tokens of
[Theme files and tokens](ui-and-keyboard.md#theme-files-and-tokens), in
Kyubi's own
[theme.toml](../crates/kyubi-ui/assets/themes/kyubi/theme.toml), which
the app reads as it reads any other theme. gpui-component's own theme is
set from the same tokens, so its inputs and tooltips match. The file has
the two high-contrast schemes too, and `appearance.colours.contrast`
chooses them ([D400](architecture.md#decision-records)). Other themes
change the colours described here
([D880](architecture.md#decision-records)), but not those of the marks
for encryption and verification
([D885](architecture.md#decision-records)).

Text is Source Sans 3 at 13.5; code, times, key caps and counts of votes
are Source Code Pro ([D97](architecture.md#decision-records)), and so is
every Matrix identifier drawn as text, a user ID, a room's address or a
server name, so that a look-alike shows as one, while display names and
room names stay in the text face
([D123](architecture.md#decision-records)). Both are in the binary
([dependencies.md](dependencies.md#bundled-fonts)), so kyubi looks the
same on every system. Emoji are drawn in an emoji face, the system's or
one of the four bundled ones, as `appearance.icons.emoji` says
([D133](architecture.md#decision-records)). Panels are square with 1 px
dividers; controls have a radius of 5, accounts' avatars 7, overlays 8.
These are the values of Kyubi's own theme, and others change them
([D886](architecture.md#decision-records)).

Icons are Lucide's outlines, as thick as Lucide draws them unless
`appearance.icons.stroke` says otherwise, and in the colour of the text
they stand with ([D210, D600, D601](architecture.md#decision-records));
only the nine-tails mark is kyubi's own
([how to add one](dependencies.md#bundled-icons)).

Every size above and below is at a zoom of 100 %: all but the one-pixel
lines grow and shrink with the interface zoom
([D170](architecture.md#decision-records)). A button's tooltip ends with
its key as a small cap, the same cap the palette field and the start
panel draw.

### Window

- The **window bar** holds the monochrome nine-tails mark
  ([design/brand/kyubi-icon-mono.svg](design/brand/kyubi-icon-mono.svg))
  and sentence-cased **Kyubi**, a field that opens the command palette
  and names its key, the privacy dashboard's button (D599), the settings
  button, the buttons of the docks that hold panels, and the window's
  own buttons.
- A **tab bar** is drawn only over a group with more than one panel, so
  a single room, or two side by side, has no bar to read past. The
  active tab of the focused group carries the accent along its top.
- The **status bar** names the focused view in the accent, then the room
  and the account that acts there, or for some seconds what the last
  action said, and up to three keys that lead on; at the right stand "Do
  not disturb" while it is on and each account, its avatar alone while
  all is well ([D420](architecture.md#decision-records),
  [the status bar](ui-and-keyboard.md#the-status-bar)). Its parts are
  buttons without a frame, which show under the pointer.
- **Key caps** show the binding in force, in the key map's own spelling
  (`ctrl-w shift-s`).

### Navigator

- **Accounts** are a row along the top, each its avatar. The browsed one
  stands on a raised tile with an underline in its user ID's colour and
  no ring (D127); one that does not sync has a dashed frame. A dot at
  the upper left says the account has a panel open, filled while one is
  on screen; a count at the upper right says how many mentions wait.
- **Spaces** are a column down the left, each its avatar, under a house
  for the rooms outside every space, followed immediately by a `+`
  button for creating or joining a space or room
  ([design/README.md](design/README.md#navigator-left-dock-d94)). The
  browsed one has a bar at its left edge. A dot says a room in it is
  unread, in the space's colour, or larger and in the accent where one
  mentions the account (D128).
- **The tree** beside them has plain rooms first and then subspaces,
  each with its rooms under a guide line. Each has its avatar, and a
  direct room without one its other person's. An open padlock marks a
  room that is not encrypted. An unread room is bright and bold with its
  count; a folded subspace shows the dot of what it hides. The room in
  view has the selection's colour whichever panel has focus, so the tree
  always says where the user is.
- **On screen** lists the open panels under the tree once there are two.

### Timeline

- The **header** has the room's avatar, its name, one line of its topic,
  which a click shows whole in a card, and whether it is encrypted, in
  words. The account is its colour down the left edge.
- A **message** is its sender's avatar, name and user ID, with the time
  at the row's right edge, over its text; all of them stand on one
  baseline, the same device pixel row (D125, D126). The time comes last,
  so every row's time ends in one column; the row's notes (its shield,
  edited, pinned, the key pool's, its send state) stand before it as
  small muted icons with their words in a tooltip, the red shield in the
  danger colour and the key pool's key in the warning colour (D138). The
  user ID is muted and smaller, in the monospace face, and is cut only
  when the row has no room for it: the name gives way first, and the
  ID's localpart before its server part (D123, D125). A character
  outside printable ASCII in it (a control, DEL, or one above U+007F) is
  drawn as `U+` and its code point on a tint, and a tooltip names each
  such character by its Unicode name (D124, D130). Text that holds an
  identifier wraps between words only: the identifier moves to the next
  line whole (D130). A sender who set no display name has the ID alone,
  in their colour. A person is round where a room or space is square,
  and has one colour everywhere
  ([Hashed colours](ui-and-keyboard.md#hashed-colours)); a room or space
  without an avatar takes its colour from the same palette (D106). Rows
  use the panel's whole width ([D104](architecture.md#decision-records);
  until 2026-12-18 lines stopped at 760).
- **One edge at most.** A selected message has the selection's
  background and a teal edge; a mention has an amber one; the account's
  own messages a faint surface. The selection wins, since it says where
  the keys act, and shows only while the panel's list has them: with the
  keys in the composer or another panel the row is drawn as any other,
  and `j` and `k` take it up again where it was. Any other row, an own
  or a mention row too, takes the hover colour under the pointer.
- A **mention** is a pill that reads `@Display Name`, in the accent on a
  wash of it, whatever the sender's client left out; a link to a room is
  a pill too. Its tooltip says whom it names.
- The selected message shows its **buttons with their keys**; in a
  narrow panel they are icons.
- A thread is a chip under its root with the number of replies and the
  latest, a reaction a pill outlined in the accent where the account
  gave it, and a poll's answer a row that fills with its share of the
  votes.
- The **composer** has the account's colour and avatar before the text.
  Its empty field says `Send encrypted as @user:server to #room:server`,
  fainter than any other text; a direct message names the other members'
  user IDs in place of the room's address. Once there is a draft, the
  avatar, the colour and the status bar's user ID still say which
  account acts; no chip stands before the draft
  ([D38](architecture.md#decision-records),
  [D92, D104](architecture.md#decision-records)).
- The **members** stand at the panel's right, under their roles, each
  with their name and under it their user ID.

### Settings editor

Added 2026-12-21 ([D150](architecture.md#decision-records)); the spec
does not draw it.

- The search field and the scope tabs stand still over
  **one scrolling list**. The search field takes the accent as its
  border while it has the keyboard. The sections are listed at the left
  where the panel is at least 640 px wide; a narrower panel leaves them
  out.
- The **panel** is called "Settings" and has the settings icon in its
  tab and header, no account's avatar, badge or colour
  ([D660](architecture.md#decision-records)). Among the scope tabs an
  account's has its avatar and its user ID in the monospaced face; the
  tab shown has a line under it in the link colour. Tabs that do not fit
  go on in another line, and none is hidden behind a menu.
- A setting is read top to bottom: title, description, widget, then one
  quiet line with its key in the monospaced face and its notes. A
  checkbox stands before the description, which is its label.
- The **selected** setting has the selection's ground across the whole
  list. A setting the edited file sets has a bar down its left edge, in
  the link colour, and a reset button after its title.
- Every setting has a **button that copies a link to it** right after
  its title ([D710](architecture.md#decision-records)). Its icon has the
  colour of disabled text, and that of quiet text where the pointer or
  the selection is, so that a page of them stays calm.
- Widgets share one width and one border, so that a value is found in
  the same place in every row. The value field has the accent's border
  and its two buttons only while it is open.

### What the spec shows and the app does not

Several accounts or spaces browsed at once, dragging panels between
zones, named window layouts, threads in the tree, the space rail's `+`
create/join button and popover, the rail's buttons for direct messages,
threads and invites and its wide form, the updated nine-tails monochrome
mark and sentence-cased `Kyubi` titlebar label in `crates/kyubi-ui`, the
verification shields in the member list, and the screens for the plans
in [docs/plans/](plans/README.md). [TODO.md](../TODO.md) tracks them
under "Design language".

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
  4.5:1 for text and 3:1 for `border`, `accent` and `focus_ring` (no
  account colours since D140: an account is in its identity colour or
  neutral), and colour never the only signal
  ([Account identity markers](ui-and-keyboard.md#account-identity-markers)).
- **Both hands** ([D200](architecture.md#decision-records)): a screen
  works for someone who only clicks and for someone who only types, and
  what only a power user wants is not drawn until it is used.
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

The owner chose Suzuri on 2026-12-16
([Q117](open-questions.md#for-the-user),
[D91](architecture.md#decision-records)), and its typefaces with it
([Q116](open-questions.md#for-the-user); monospace amended to Source
Code Pro in [D97](architecture.md#decision-records)). On 2026-12-17, the
living specification — Suzuri's UI updated with space and room avatars,
the space-rail `+` create/join button, sentence-cased `Kyubi` in the
window titlebar, brand marks based on Kitsune & Iron's `kyubi-icon.png`,
and a nine-tails monochrome SVG mark — moved into
[design/](design/README.md) ([D98](architecture.md#decision-records)) to
be edited in place unless doing a major redesign. The four historical
proposals stay frozen under [design/proposals/](design/proposals/) as
the record of what was considered.
