# Proposal: Kurogane

One of the competing design-language proposals listed in
[design-language.md](../../../design-language.md); none has been chosen
([Q117](../../../open-questions.md#for-the-user)). Kurogane synthesizes
[Foxfire](../foxfire/README.md) and
[Kitsune & Iron](../kitsune-iron/README.md) and updates the workspace
layout for the design decisions that landed after 2026-11-30: profiles
([D37](../../../architecture.md#decision-records)), the navigator
([D38](../../../architecture.md#decision-records)), the local key pool
([D46](../../../architecture.md#decision-records)), polls and threads
([D49](../../../architecture.md#decision-records)) and space tabs
replacing the space list
([D59](../../../architecture.md#decision-records)).

Status: **proposed**, 2026-12-08. No code depends on it. The workspace
still draws with the placeholder colours in
`crates/kyubi-ui/src/theme.rs`.

## Contents

- [Files](#files)
- [The idea](#the-idea)
- [Reconciling the default shell with split views and multi-account](#reconciling-the-default-shell-with-split-views-and-multi-account)
- [The single-line composer](#the-single-line-composer)
- [Mascot and marks](#mascot-and-marks)
- [Colour](#colour)
- [Type](#type)
- [Chrome rules](#chrome-rules)
- [Mockup](#mockup)
- [Who made what](#who-made-what)

## Files

| Path | What it is |
|---|---|
| [themes/kyubi-dark.toml](themes/kyubi-dark.toml) | Candidate `kyubi-dark` semantic theme tokens |
| [themes/kyubi-light.toml](themes/kyubi-light.toml) | Candidate `kyubi-light` semantic theme tokens |
| [themes/kyubi-high-contrast-dark.toml](themes/kyubi-high-contrast-dark.toml) | Candidate `kyubi-high-contrast-dark` AAA theme tokens |
| [themes/kyubi-high-contrast-light.toml](themes/kyubi-high-contrast-light.toml) | Candidate `kyubi-high-contrast-light` AAA theme tokens |
| [mockups/workspace.html](mockups/workspace.html) | Self-contained, offline interactive HTML mockup: default single-room layout, split multi-account layout, all four themes, live composers, collapsible subspaces, focus-following members dock and keyboard overlays |
| [mockups/workspace-dark.png](mockups/workspace-dark.png) | Default single-room layout in `kyubi-dark` (`1440 × 928`) |
| [mockups/workspace-light.png](mockups/workspace-light.png) | Default single-room layout in `kyubi-light` (`1440 × 928`) |
| [mockups/workspace-hc-dark.png](mockups/workspace-hc-dark.png) | Default single-room layout in `kyubi-high-contrast-dark` (`1440 × 928`) |
| [mockups/workspace-hc-light.png](mockups/workspace-hc-light.png) | Default single-room layout in `kyubi-high-contrast-light` (`1440 × 928`) |
| [mockups/workspace-split-dark.png](mockups/workspace-split-dark.png) | Split multi-account layout in `kyubi-dark` (`1440 × 928`) |
| [mockups/workspace-split-light.png](mockups/workspace-split-light.png) | Split multi-account layout in `kyubi-light` (`1440 × 928`) |
| [mockups/workspace-palette-dark.png](mockups/workspace-palette-dark.png) | Command palette overlay in `kyubi-dark` (`1440 × 928`) |
| [mockups/workspace-which-key-dark.png](mockups/workspace-which-key-dark.png) | Which-key overlay in `kyubi-dark` (`1440 × 928`) |
| [mockups/workspace-hints-dark.png](mockups/workspace-hints-dark.png) | Hint mode over split multi-account layout in `kyubi-dark` (`1440 × 928`) |

The HTML mockup loads nothing from the network. Open it directly from
disk.

## The idea

*Kurogane* ("dark iron") sits between Foxfire's cool blue-grey steel and
Kitsune & Iron's warm cast-iron soot: neutral graphite-slate surfaces in
dark mode (`#101216` / `#16191F`) and milled stone paper in light mode
(`#ECEEF2` / `#F9FAFB`). That neutral base keeps Foxfire's strongest
colour decision — separating warm **fox ember** (`#F27D2C` dark,
`#C24E0E` light) for focus and mentions from cool **foxfire blue**
(`#6CB8F6` dark, `#1961A5` light) for links and keyboard selection —
while dropping the boxy bordered-pill clutter that made both early
mockups and the live M6 screenshots look dense and debug-like.

Hierarchy comes from tonal stepping and hairline `1 px` dividers rather
than outlines around every control. Panels remain square (`0 px`), while
interactive surfaces (the single-line composer, account avatars, active
space tabs and overlays) use restrained radii (`4 px` to `11 px`).

## Reconciling the default shell with split views and multi-account

The live M6 screenshot (`docs/screenshots/workspace.png`) exposed a
layout problem in [D38](../../../architecture.md#decision-records):
cramming the account rail, space tabs and room tree into one narrow left
dock clips account labels and leaves room for only two space tabs.

Kurogane proposes refining D38's geometry into an
**L-shaped navigator shell** around the free tiling **centre**
([D17](../../../architecture.md#decision-records)) and a focus-following
**right dock** for joined members:

1. **Far-left account dock (`56 px`).** Profile pictures (`36 px`
   squircles) for each account of the window's profile, followed by a
   `+` button to add an account and bottom-aligned symbolic action icons
   (notifications, Tor status, command palette, settings). Colour is
   never the sole cue: every account carries its avatar, colour bar,
   tooltip/accessible label with tag and MXID, and route badge for Tor.
2. **Top space bar (`42 px`).** Lists every space the browsed account
   has joined as browser-like tabs, preceded by a compact browsing
   account badge (`WRK @kai:work.example`) and pinned icon tabs (all
   rooms, direct messages, rooms outside any space).
3. **Left dock: room and subspace treeview.** Shows the chosen space's
   rooms and collapsible subspaces with vertical indent guides, unread
   and mention counts, a `/` filter bar and a hover/key split action
   (`v`).
4. **Centre stage.** Shows the active room cleanly with no redundant
   outer tab bar when only one room is open, and opens into D17's free
   tiling tree of splits and tab groups when split or multi-tabbed.
5. **Right dock: joined members.** Lists the focused room's joined
   members grouped by role, with presence dots and verification shields.

### Why this does not conflict with splits across spaces and accounts

An account dock feeding top space tabs feeding a left room tree looks
like a single-focus drill-down hierarchy, while D17 and R4 require
viewing rooms from different spaces and different accounts side by side.
Five concrete rules keep the two models coherent:

- **The L-shaped shell is a navigator, not a container.** Selecting an
  account on the left dock or a space tab across the top changes what
  you *browse* in the room tree without closing or replacing any open
  centre panel. Pressing `enter` opens a room in the target centre
  group; pressing `v` or `s` (or clicking the row's split icon) opens it
  beside whatever is already visible, even from a different space or
  account.
- **Two-tier presence on the account dock and space bar.** The browsed
  account gets a full left edge bar (`24 px`) and colour ring. Any
  *other* account that currently owns a visible split pane in the centre
  gets a secondary live-pane pip (`8 px`) and ring in its own account
  colour. Space tabs with open panes receive a subtle bottom underline
  pip. You always know both what you are browsing and which accounts are
  live on screen.
- **Zero chrome tax when unsplit; self-identifying tabs when split.**
  With one centre panel and one tab, the centre hides its tab strip and
  reads like a calm single-room client. Once you split or open a second
  tab, each tab group shows a compact `34 px` tab strip carrying each
  tab's mini account avatar, account colour top line, room name,
  optional account/space chip and incoming link chip (`← Nav`,
  `← threads`). The focused group carries the `1 px` ember focus frame
  that marks which account sends receipts and typing notices
  ([D11](../../../architecture.md#decision-records)).
- **The right members dock follows focus by default, and can be
  pinned.** Clicking or moving focus between split panes immediately
  switches the members dock to the focused room (shown in its sub-header
  `#room · follows focus`). Clicking its pin icon locks it to one room
  if you want to keep a member list open while reading elsewhere.
- **Explicit sync instead of jarring jumps.** Moving focus between
  splits does not yank the top space bar and room tree away while you
  are comparing two rooms. Instead, a sync button beside the browsing
  account pill (`space n s`) lights up when the navigator and focused
  pane differ; clicking it jumps the account dock, space tabs and tree
  to the focused room's account and space. Users who prefer automatic
  syncing can enable an optional `navigator.follow_focus` setting.

This preserves `kyubi-core::layout`'s verified four-region arena (D8,
D17): the room tree stays in the left dock, timelines and threads stay
in the centre, and members stay in the right dock. Lifting the account
rail and space tabs out of the left dock into the window's L-frame is a
proposed refinement to D38 that requires no change to the layout tree's
invariants.

## The single-line composer

The old mockups and live M6 build spend two to three vertical rows on
composer headers and footers. Kurogane collapses the composer to
**one `40 px` bar** that grows vertically only when the user inserts a
newline (`shift-enter`):

- **Left edge:** a `3.5 px` rail in the sending account's colour plus an
  encryption state icon (green closed lock for E2EE, amber open lock for
  unencrypted rooms).
- **Placeholder before typing:** names encryption state, exact Matrix
  user ID and room alias — never display names — so identity and
  destination are unambiguous:
  - `Send encrypted as @kai:work.example to #rust-verus:work.example`
  - `Send unencrypted as @fox:onion.example to #field-notes:onion.example`
- **While typing:** once the placeholder clears, a compact monospace
  MXID chip (`@kai:work.example`) appears beside the lock icon so the
  sending account stays visible mid-message (D11).
- **Right edge:** four monochrome symbolic icon buttons — formatting
  (Markdown), emoji, file attachment (metadata-stripped) and send.

## Mascot and marks

Kurogane does not invent a third mascot. Following
[design-language.md, Choosing](../../../design-language.md#choosing), it
reuses the editable vector marks already in the repository so every
asset has a vector source and zero raster-only lock-in:

- **Mascot:** Foxfire's seeded painterly SVG
  ([foxfire/brand/kyubi-mascot.svg](../foxfire/brand/kyubi-mascot.svg),
  generated by `kyubi-mascot.py`) for empty states and documentation.
- **App icon:** Foxfire's faceted nine-tail SVG
  ([foxfire/brand/kyubi-icon.svg](../foxfire/brand/kyubi-icon.svg)) for
  48 px and above, paired with Kitsune & Iron's monochrome coiled
  *kamon* mark
  ([kitsune-iron/brand/kyubi-icon-mono.svg](../kitsune-iron/brand/kyubi-icon-mono.svg))
  for 16 px–32 px window corners, tray icons and high-contrast badges.
- **Logotype:** Foxfire's vector wordmark
  ([foxfire/brand/kyubi-logotype.svg](../foxfire/brand/kyubi-logotype.svg)).

All marks remain strictly local
([D23](../../../architecture.md#decision-records)).

## Colour

Kurogane provides all four built-in themes as TOML files in the R7
shape, adding Foxfire's one extra token `on_accent` (text drawn on
`accent` and `highlight_badge`).

| Token | `kyubi-dark` | `kyubi-light` | `kyubi-high-contrast-dark` | `kyubi-high-contrast-light` |
|---|---|---|---|---|
| `background` | `#101216` | `#ECEEF2` | `#08090C` | `#EEF0F3` |
| `surface` | `#16191F` | `#F9FAFB` | `#0E1014` | `#FFFFFF` |
| `surface_raised` | `#1E232B` | `#FFFFFF` | `#171A21` | `#FFFFFF` |
| `overlay` | `#232933` | `#FFFFFF` | `#1C2028` | `#FFFFFF` |
| `border` | `#6F798B` | `#77808E` | `#9EA9BC` | `#505866` |
| `divider` | `#252A34` | `#DCE0E6` | `#384050` | `#B8C0CC` |
| `text` | `#ECEFF4` | `#171B21` | `#FFFFFF` | `#0A0C10` |
| `text_muted` | `#9EA8B8` | `#505966` | `#CAD4E3` | `#333C48` |
| `text_disabled` | `#5E6777` | `#8B94A2` | `#8C97AA` | `#5E6775` |
| `link` | `#6CB8F6` | `#1961A5` | `#96D1FF` | `#0B4075` |
| `code_background` | `#13161C` | `#EFF1F5` | `#0B0D10` | `#ECEEF2` |
| `accent` | `#F27D2C` | `#C24E0E` | `#FF9447` | `#963404` |
| `on_accent` | `#1A0D04` | `#FFFFFF` | `#08090C` | `#FFFFFF` |
| `focus_ring` | `#FF9A52` | `#C24E0E` | `#FFB375` | `#963404` |
| `selection` | `#1F3247` | `#DCEBFA` | `#162E4A` | `#DBEBFB` |
| `hover` | `#20252E` | `#E8ECF0` | `#1C212A` | `#E4E8EE` |
| `danger` | `#FF7C87` | `#BA1E2E` | `#FFA6AE` | `#8A0D1A` |
| `warning` | `#EDB745` | `#855800` | `#FFD470` | `#593800` |
| `success` | `#52C78E` | `#1A6E44` | `#7AE6B0` | `#0A4D2D` |
| `mention_highlight` | `#362417` | `#FCEAD8` | `#361D0A` | `#FCE8D4` |
| `unread_badge` | `#2E3643` | `#DFE4EB` | `#242B37` | `#E0E5EC` |
| `highlight_badge` | `#F27D2C` | `#C24E0E` | `#FF9447` | `#963404` |
| `own_message` | `#1A1D24` | `#F3F5F8` | `#13161C` | `#F3F5F8` |
| `spoiler` | `#323946` | `#CBD1DB` | `#2D3542` | `#BCC4D0` |
| `shield_warning` | `#EDB745` | `#855800` | `#FFD470` | `#593800` |
| `shield_error` | `#FF7C87` | `#BA1E2E` | `#FFA6AE` | `#8A0D1A` |
| `account_1` | `#6CB8F6` | `#1961A5` | `#96D1FF` | `#0B4075` |
| `account_2` | `#52C78E` | `#1A6E44` | `#7AE6B0` | `#0A4D2D` |
| `account_3` | `#C08AF4` | `#7E3EB8` | `#D7AEFF` | `#561E8A` |
| `account_4` | `#E5B342` | `#8A6000` | `#FFD470` | `#5E3D00` |
| `account_5` | `#3FC4BA` | `#0E7B73` | `#6BE5DC` | `#06524C` |
| `account_6` | `#F47EAE` | `#BA2F6D` | `#FFA3CA` | `#851548` |
| `account_7` | `#919DFF` | `#4654C9` | `#B2BCFF` | `#283499` |
| `account_8` | `#EB755C` | `#B03E22` | `#FF9780` | `#80240E` |
| `hint_label_background` | `#FFE5C0` | `#1F140E` | `#FFE8B3` | `#0A0C10` |
| `hint_label_text` | `#24170E` | `#FFE5C0` | `#08090C` | `#FFF0CC` |

### Contrast

Computed on 2026-12-08 with the WCAG 2.2 relative-luminance formula
against every surface the token sits on (`background`, `surface`,
`surface_raised`, `overlay`, plus `code_background`, `hover`,
`selection`, `mention_highlight`, `own_message` and `unread_badge` for
text tokens). This is computed, not verified.

| Token | Standard target | Dark min | Light min | HC target | HC Dark min | HC Light min |
|---|---|---|---|---|---|---|
| `text` | 4.5:1 | 10.56 | 13.52 | 7.0:1 | 13.78 | 15.46 |
| `text_muted` | 4.5:1 | 5.07 | 5.55 | 7.0:1 | 9.21 | 8.82 |
| `link` | 4.5:1 | 5.70 | 4.99 | 7.0:1 | 8.44 | 8.28 |
| `danger` | 4.5:1 | 4.92 | 4.96 | 7.0:1 | 7.43 | 7.70 |
| `warning` | 4.5:1 | 6.64 | 4.84 | 7.0:1 | 9.78 | 8.33 |
| `success` | 4.5:1 | 5.75 | 4.89 | 7.0:1 | 9.04 | 7.85 |
| `border` | 3.0:1 | 3.33 | 3.44 | 4.5:1 | 6.88 | 6.28 |
| `accent` | 3.0:1 | 5.39 | 4.12 | 4.5:1 | 7.45 | 6.59 |
| `focus_ring` | 3.0:1 | 6.96 | 4.12 | 4.5:1 | 9.29 | 6.59 |
| `account_1` … `account_8` | 3.0:1 | 5.03 | 4.41 | 4.5:1 | 7.76 | 7.93 |
| `on_accent` (on `accent`) | 4.5:1 | 7.02 | 4.78 | 7.0:1 | 9.08 | 7.53 |
| `hint_label_text` (on `hint_label_background`) | 4.5:1 | 14.30 | 14.79 | 7.0:1 | 16.54 | 17.32 |

## Type

Recommended bundled pair
([Q116](../../../open-questions.md#for-the-user)): **IBM Plex Sans** and
**IBM Plex Mono** (OFL-1.1 with Reserved Font Name "Plex", checked in
[Kitsune & Iron](../kitsune-iron/README.md#provenance-and-open-issues)),
with system fallbacks (`Segoe UI Variable Text`, `SF Pro Text`,
`Cascadia Mono`, `SF Mono`) so offline mockups make no network requests.

| Role | Family | Size | Weight | Line height |
|---|---|---|---|---|
| Room title | Sans | 13.5–14 px | 600 | 1.35 |
| Message body | Sans | 13.5 px | 400 | 1.50 (max ~72 ch) |
| Room tree entry | Sans | 13 px | 400 / 600 active | 1.35 |
| Space and panel tabs, members | Sans | 12.5 px | 500 / 600 active | 1.30 |
| Timestamps, metadata, MXIDs | Mono | 10.5–11.5 px | 400 | 1.35 (`tabular-nums`) |
| Keycaps, hint labels | Mono | 10 px | 600–700 | 1.40 |

## Chrome rules

- **Focus is warm ember (`accent`).** In split mode, the focused tab
  group gets a `1 px` `accent` border and a `2 px` `accent` top bar on
  its active tab. Unfocused tab groups step back to `divider` borders
  and a subtle top line in their own account colour.
- **Selection is cool foxfire (`selection` + `focus_ring`).** Selected
  room-tree rows and selected timeline messages use a cool blue wash so
  they stay visually distinct from warm `@mention` rows
  (`mention_highlight` + `accent` left bar).
- **Avatars distinguish hierarchy by shape.** Accounts on the far-left
  dock use `11 px`-radius squircles; people in timelines and the right
  members dock use circles (`50%`).
- **Polls and key-pool badges stay quiet.** Polls render on
  `surface_raised` with `1 px` `divider` rules and thin translucent
  progress fills instead of saturated fill boxes. D46 local key-pool
  events show a compact amber key notice naming the decrypting account
  tag and reminding the user that acting on the message asks first.
- **Overlays** (command palette, which-key, tooltips) sit on `overlay`
  with a `1 px` `border` and one restrained shadow. Hint mode paints
  high-contrast `hint_label_background` / `hint_label_text` tags
  directly over targets.

## Mockup

[mockups/workspace.html](mockups/workspace.html) is a single offline
HTML page with inline SVG avatars and symbolic icons. All names and
homeservers (`work.example`, `onion.example`, `home.example`) are
synthetic.

- Switch between **Default (Single room)** and **Split & Multi-Account**
  in the top control bar (or via the split icon in the window's top
  bar).
- Switch between **Dark**, **Light**, **HC Dark** and **HC Light**
  themes, and preview **Command Palette**, **Which-key** and **Hints**
  overlays.
- Click accounts on the left dock, space tabs along the top, subspace
  chevrons and rooms in the tree, or click between the two split panes
  to watch the focus frame and right members dock follow focus (or pin
  the members dock).
- Type in either single-line composer and press `Enter` to see the
  explicit MXID + room alias placeholder give way to the inline sender
  chip and append a local-echo message.
- Query parameters fix a state for deterministic captures:
  `?theme=light&layout=split&overlay=none&frameless=1`.

### Screenshots

All nine frameless `1440 × 928` renders were captured from
[mockups/workspace.html](mockups/workspace.html) on 2026-12-08:

- Default layout: [dark](mockups/workspace-dark.png),
  [light](mockups/workspace-light.png),
  [high-contrast dark](mockups/workspace-hc-dark.png),
  [high-contrast light](mockups/workspace-hc-light.png)
- Split and multi-account layout:
  [dark](mockups/workspace-split-dark.png),
  [light](mockups/workspace-split-light.png)
- Keyboard overlays:
  [command palette](mockups/workspace-palette-dark.png),
  [which-key](mockups/workspace-which-key-dark.png),
  [hint mode](mockups/workspace-hints-dark.png)

## Who made what

Made on 2026-12-08 in one Antigravity session in T3 Code on `master`.

| Part | Made by | How |
|---|---|---|
| Palette, contrast checks, four TOML themes | Gemini 4 Neon (`gemini-4-neon`, High) | Computed every WCAG 2.2 AA/AAA pair with an ephemeral Python script via `uv run` |
| Interactive HTML mockup (`mockups/workspace.html`) and variant screenshots (`mockups/workspace-*.png`) | Gemini 4 Neon | Hand-written offline HTML, CSS, JS and inline SVG portraits/icons; nine frameless PNG captures rendered through T3 Code's `html_preview` |
| Mascot and marks | Reused from Foxfire and Kitsune & Iron | References existing vector SVGs in the repository; no new raster assets added |
| This README and `docs/design-language.md` updates | Gemini 4 Neon | Hand-written and checked with `just md-check` and `just reuse` |
