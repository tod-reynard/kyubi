# Kyubi design specification

This directory holds Kyubi's **living design specification**: brand
assets, theme files, chrome and avatar rules, a token showcase
([index.html](index.html)), and an interactive offline workspace mockup
([mockups/workspace.html](mockups/workspace.html)).

**Status: living specification, edited in place.** It is neither frozen
nor complete. From 2026-12-17 onward, visual and interaction changes
update these files directly rather than creating new folders under
[proposals/](proposals/), unless a change is a full redesign. The four
earlier proposals remain frozen under [proposals/](proposals/) as the
historical record; [../design-language.md](../design-language.md)
summarises how `crates/kyubi-ui` implements the current design and
compares those proposals.

## Contents

- [Architecture of the visual system](#architecture-of-the-visual-system)
- [Brand marks and local-only identity](#brand-marks-and-local-only-identity)
- [Colour tokens and built-in themes](#colour-tokens-and-built-in-themes)
- [Typography and geometry](#typography-and-geometry)
- [Workspace chrome and avatar hierarchy](#workspace-chrome-and-avatar-hierarchy)
- [Mockups and rendered scenes](#mockups-and-rendered-scenes)
- [Provenance and licences](#provenance-and-licences)

## Architecture of the visual system

Kyubi's UI builds on the **Suzuri** design language chosen in
[D91](../architecture.md#decision-records), the identifier-placement
rules in [D92](../architecture.md#decision-records), the bundled Source
Code Pro pairing in [D97](../architecture.md#decision-records), and the
living spec and nine-tails brand decisions in
[D98](../architecture.md#decision-records), rooted in the coiled
nine-tails emblem from
[proposals/kitsune-iron/brand/kyubi-icon.png](proposals/kitsune-iron/brand/kyubi-icon.png):

- **Two semantic accents never swap roles.** Warm **amber-copper**
  (`accent`) marks keyboard focus and attention (focused tab-group
  frame, active tab top rule, mentions, unread divider, window mark).
  Cool **kingfisher teal** (`link`, `selection`) marks selection and
  navigation (selected message, active room bar, links). Everything else
  sits on four mineral-slate neutral tiers from `background` to
  `overlay`.
- **Every entity kind has its own avatar shape.** Accounts, spaces, and
  rooms use rounded squares sized to their slot; people and 1:1 direct
  messages use circles. Colour reinforces identity but is never the sole
  carrier
  ([ui-and-keyboard.md](../ui-and-keyboard.md#account-identity-markers)).
- **Glossary fidelity.** Regions, docks, the navigator, tab groups,
  panels, and scopes follow
  [architecture.md](../architecture.md#glossary).

## Brand marks and local-only identity

All marks live in [brand/](brand/) and are **strictly local**
([D23](../architecture.md#decision-records)): Kyubi never sends a brand
name, icon URL, device display name, or custom User-Agent over the wire.

| File | Format / size | Purpose |
|---|---|---|
| [brand/kyubi-icon.png](brand/kyubi-icon.png) | PNG RGBA, 1024 × 1024 | Desktop application icon: bronze-rimmed dark squircle containing nine clockwise coiled orange-cream tails around a 3/4 kitsune head (adapted from [proposals/kitsune-iron/brand/kyubi-icon.png](proposals/kitsune-iron/brand/kyubi-icon.png) with transparent exterior) |
| [brand/kyubi-crest.png](brand/kyubi-crest.png) | PNG RGBA, 1024 × 1024 | Circular nine-tails medallion extracted from `kyubi-icon.png` for lockups, start panels, and about views |
| [brand/kyubi-icon-small.svg](brand/kyubi-icon-small.svg), [brand/kyubi-icon-small.png](brand/kyubi-icon-small.png) | SVG `viewBox="0 0 64 64"`; PNG RGBA, 1024 × 1024 rendered from it | Application icon for 48 px and below ([D129](../architecture.md#decision-records)): the nine-stroke mark in seal amber (`#EA742E`) on an ink tile (`#1B1D1F`) |
| [brand/kyubi-icon-mono.svg](brand/kyubi-icon-mono.svg) | SVG, `viewBox="0 0 64 64"` | Single-colour vector mark using `fill="currentColor"` (D129): nine bushy tails turning clockwise around an open centre, each swelling from a thin root to a round end, with clear gaps down to 16 px. Replaces the coiled nine-tails mark of 2026-12-17 |
| [brand/kyubi-logotype-dark.png](brand/kyubi-logotype-dark.png) | PNG RGBA, 1280 × 360 | Transparent horizontal lockup for dark grounds: circular crest beside sentence-case **Kyubi** in Source Sans 3 Bold (`#EDF1F1`) |
| [brand/kyubi-logotype-light.png](brand/kyubi-logotype-light.png) | PNG RGBA, 1280 × 360 | Transparent horizontal lockup for light grounds: circular crest beside sentence-case **Kyubi** in Source Sans 3 Bold (`#151A1C`) |
| [brand/kyubi-mascot-dark.png](brand/kyubi-mascot-dark.png) | PNG RGBA, 1024 × 1024 | Transparent woodblock nine-tails fox illustration for dark empty states and local docs (adapted from Kitsune & Iron) |
| [brand/kyubi-mascot-light.png](brand/kyubi-mascot-light.png) | PNG RGBA, 1024 × 1024 | Transparent woodblock nine-tails fox illustration for light empty states and local docs (adapted from Kitsune & Iron) |

### Mark usage rules

- **Window titlebar:** Render `brand/kyubi-icon-mono.svg` at 18 px in
  `accent` beside sentence-cased **Kyubi** (12.5 px, weight 650) and the
  active profile badge (`daily`).
- **Minimum sizes:** `kyubi-icon-mono.svg` down to 16 px (tray icons,
  titlebar, small badges); `kyubi-icon-small.svg` for the application
  icon at 48 px and below, and `kyubi-icon.png` at 64 px and above for
  OS docks, taskbars, and launchers (D129).
- **Clearspace:** Maintain at least 25% of the mark's width around
  standalone icons and lockups; never distort the aspect ratio or add
  drop shadows behind `kyubi-icon-mono.svg`.

## Colour tokens and built-in themes

Kyubi's own colours are in its
[theme.toml](../../crates/kyubi-ui/assets/themes/kyubi/theme.toml), the
file the app itself reads ([D880](../architecture.md#decision-records)).
Its `light` and `dark` schemes are held to WCAG 2.2 AA (`>= 4.5:1` text,
`>= 3.0:1` UI) and the two high-contrast ones to AAA (`>= 7.0:1` text,
`>= 4.5:1` UI). The ports of other themes are beside it. Two sketches
stay in [themes/](themes/):

| File | Role | Builds on |
|---|---|---|
| [themes/suzuri-floating-cards.toml](themes/suzuri-floating-cards.toml) | Sketch in the first form of theme files, which D880 replaced (cards & bubbles) | `kyubi-dark` |
| [themes/iron-98.toml](themes/iron-98.toml) | Sketch in the first form of theme files, which D880 replaced (inset bevels) | `kyubi-light` |

### Account colours

The built-in themes have no account colour tokens since 2026-12-21
([D140](../architecture.md#decision-records)): an account is drawn in
the identity colour of its user ID, from `[hashed]`, or neutral. The
eight `account_1` … `account_8` slots that the themes carried until then
are in this file's history.

### Computed WCAG 2.2 contrast ratios

Checked on 2026-12-17 from the four files that Kyubi's `theme.toml`
replaced on 2026-12-25 with the same values (every figure is a
worst-case minimum across the applicable surfaces):

| Check | `kyubi-dark` | `kyubi-light` | `hc-dark` | `hc-light` |
|---|---|---|---|---|
| `text` across all 4 surfaces | `12.61:1` | `14.72:1` | `16.47:1` | `17.16:1` |
| `text_muted` across all 4 surfaces | `6.01:1` | `6.16:1` | `11.08:1` | `10.03:1` |
| `link` across all 4 surfaces | `7.12:1` | `5.34:1` | `11.41:1` | `9.10:1` |
| `border` on `overlay` / `background` | `3.43:1` | `3.61:1` | `6.90:1` | `6.38:1` |
| `accent` on `overlay` / `background` | `4.81:1` | `4.46:1` | `7.47:1` | `7.09:1` |
| `on_accent` on `accent` | `6.44:1` | `5.32:1` | `9.05:1` | `8.15:1` |
| `focus_ring` across all 4 surfaces | `6.61:1` | `4.46:1` | `9.39:1` | `7.09:1` |
| `danger` / `warning` / `success` min | `5.86:1` | `5.41:1` | `8.80:1` | `8.73:1` |
| `hashed_colors` (24 hues) on `bg` / `surface` | `7.08:1` | `5.15:1` | `10.31:1` | `8.15:1` |
| `hashed_colors` across all reading washes | `5.45:1` | `4.98:1` | `7.20:1` | `7.58:1` |
| `hint_label_text` on `hint_label_background` | `15.09:1` | `15.02:1` | `16.61:1` | `17.50:1` |

`[hashed].hashed_colors` (`[users].user_colors` until 2026-12-18, D106)
defined 24 evenly spaced hues (15° HSV steps, OKLCH-balanced) hashed
deterministically from Matrix IDs, for people, rooms and spaces
([ui-and-keyboard.md](../ui-and-keyboard.md#hashed-colours)); the ratios
above are those 24. Since 2026-12-20 (D116, D117, D120) a theme carries
every third of them as `[hashed].anchors`, and the core grows its
palette from them within `[hashed.expansion]`, holding each added colour
to the anchors' contrast on each surface. Fallback avatars pick
whichever of `background` or `text` gives higher contrast over the
swatch; the build draws them in `background`.

## Typography and geometry

- **Interface and timeline copy:** **Source Sans 3** (SIL OFL-1.1,
  bundled in `crates/kyubi-ui/assets/fonts/` per D91). Default body size
  is 13.5 px (`line-height: 1.44`). The timeline uses the panel's whole
  width (D104, 2026-12-18).
- **Addresses, code, timestamps, shortcuts, counters:**
  **Source Code Pro** (SIL OFL-1.1, bundled per D97) with
  `tabular-nums`, matching Source Sans 3's vertical proportions
  (`x-height` `0.486`, `cap-height` `0.660`).
- **Default geometry:** Flush square panels (`0 px` radius, `0 px`
  `panel_gap`, `1 px` `divider` seams), `5 px` controls, `6 px` inputs,
  `8 px` overlays. All geometry tokens remain overridable by declarative
  child themes
  ([plans/runtime-theming.md](../plans/runtime-theming.md)).

## Workspace chrome and avatar hierarchy

### Window titlebar

- Height 36 px on `background` with a 1 px bottom `divider`.
- Left: 18 px `brand/kyubi-icon-mono.svg` in `accent`, sentence-cased
  **Kyubi**, and the active profile pill (`daily`, D37).
- Centre: quick-switcher / command-palette trigger showing the active
  binding (`ctrl-k`).
- Right: dock and feature toggles plus window controls.

### Navigator (left dock, D94)

The navigator occupies the dedicated left dock with three layers:

1. **Top account strip:** Horizontal row of 24 px rounded-square account
   avatars (radius 7 px on the 32 px chip). The browsed account stands
   on a raised tile with a bottom underline in its user ID's colour and
   no ring (D127); paused offline accounts carry a dashed frame.
   Top-left dot, in the same colour, indicates a live panel (filled on
   screen, hollow in a background tab); top-right pill shows unread or
   mention counts.
2. **Vertical space rail:** 48 px narrow default (collapsible to wide
   170 px named rows or G5 switcher popover).
   - Fixed top utilities: All accounts, Direct messages, Thread inbox,
     Unspaced.
   - **Space avatars:** Each space displays its own pictorial avatar as
     a rounded square (28 px narrow / 22 px wide, radius 7 px / 5 px),
     or deterministic hue-hashed initials when a space has no avatar
     (built 2026-12-18 from `hashed_colors`, D106). Active spaces carry
     a 3 px left edge bar in the space's colour and no ring (D127), a
     bottom-left live pip when open on screen, and a top-right
     unread/mention badge, in the space's colour for unread and a size
     larger in the highlight colour for a mention (D128).
   - **Create or join (`+`):** Placed directly after the last space in
     the space rail (and at the bottom of the G5 space switcher popover)
     in a subtle dashed tile that illuminates on hover or open. Clicking
     `+` (or invoking the proposed `navigator::OpenCreateJoin` action,
     `space n c`) opens a popover scoped to the active account with
     **Create a room**, **Create a space**, **Start a direct message**,
     **Explore public directory**, and an inline
     **Join by address or Matrix link** input. *Built 2026-12-21*
     ([D177](../architecture.md#decision-records)) as a dialog in place
     of the tree with three pages, a new room, a new space and an
     address, the last of which also starts a direct message; the public
     directory is not built.
   - **Direct messages:** a pinned tab under the one of rooms outside
     spaces, with the chat icon (built 2026-12-21, D176).
3. **Room tree:** Shows the selected space's avatar and name in the
   header, filter input (`/`), optional `On screen` section once two or
   more panels are open, plain rooms, and collapsible subspaces.
   - **Order and rows (built 2026-12-21, D175):** two buttons at the end
     of the header. The first goes round latest activity, name and the
     space's own order; the second changes between one line for each
     room and a 32 px avatar with the room's latest message under its
     name.
   - **Room avatars in the room list:** Every room row leads with a 20
     px avatar — rounded square (radius 5 px) for rooms, circular
     (radius 999 px) for 1:1 direct messages, with deterministic
     hue-hashed fallback initials when no avatar is set (built
     2026-12-18 from `hashed_colors`, D106). Subspaces show a 16 px
     rounded-square avatar beside their fold chevron. Every row has a 12
     px chevron column, empty for rooms, so every avatar of one depth
     lines up and each level of depth indents by one 14 px step (Q345,
     D105; built 2026-12-18).
   - **Encryption exception:** Encrypted rooms stay visually quiet in
     the list; unencrypted rooms carry a muted open-padlock icon.
   - **Multi-account disambiguation:** When browsing more than one
     account at once, sections stay grouped per `(account, space)` and
     room rows carry a 15 px owning-account avatar.

### Room panel header ("titlebar") and composer (D92)

- **Tab bar:** Hidden when a tab group holds a single panel; drawn only
  for groups with two or more tabs. Tabs lead with 16 px room avatars
  and carry the owning account's colour along their top edge (plus a 13
  px account avatar when tabs mix accounts).
- **Room panel header:** Height 41 px with a 3 px left edge bar in the
  owning account's colour, a **24 px room avatar** (rounded square for
  rooms, circular person avatar for DMs), space breadcrumb in split
  layouts, room name, room topic (when unsplit), encryption status
  badge, and per-panel controls (threads, inline member sidebar toggle,
  split right, split below). Hover tooltip names both the owning account
  and canonical room address.
- **Inline member sidebar:** Opens inside the individual panel (never as
  a global focus-following right dock), using 22 px circular person
  avatars and per-user colours.
- **Composer:** Single-line 40 px bar with a 3.5 px left border in the
  account's colour, the sending account's
  **20 px rounded-square avatar**, lock/unlock status icon, explicit
  placeholder `Send [un]encrypted as @user:server to #room:server` (in a
  direct room, the other people's user IDs), and no chip before a draft
  (D104).

### Avatar summary

| Entity | Shape | Sizes | Where shown |
|---|---|---|---|
| Account | Rounded square | 24 px strip, 20 px composer, 13–15 px disambiguator | Top account strip, composer bar, multi-account tabs and rows |
| Space | Rounded square | 28 px narrow rail, 22 px wide rail / G5, 18 px tree header | Vertical space rail, G5 switcher, room-tree header |
| Room / subspace | Rounded square | 24 px panel header, 20 px room list, 16 px tabs / subspaces | Room list, room panel header, tabs, `On screen`, thread header |
| Person / DM | Circle (`999 px`) | 28 px timeline, 24 px DM header, 22 px members, 20 px DM row | Timeline rows, inline member sidebar, 1:1 DM rows and headers |

## Mockups and rendered scenes

Open [index.html](index.html) for the brand, token, and live WCAG
contrast showcase, or [mockups/workspace.html](mockups/workspace.html)
for the full offline interactive desktop workspace. Both run directly
from disk with zero network requests and synthetic `.example` fixture
data.

Key query parameters on `mockups/workspace.html`:

- `?scene=bots` (`&bots=menu|buttons|form`) shows the commands and
  buttons of bots.
- `?frameless=1` hides the top mockup control bar for clean captures.
- `?theme=dark|light|hc-dark|hc-light` selects a colour scheme.
- `?look=kyubi|system|fluent|macos|adwaita|breeze|gruvbox|aizome|iron|terminal|clear`
  chooses a theme ([runtime-theming.md](../plans/runtime-theming.md),
  [native-platform-looks.md](../plans/native-platform-looks.md)).
  `?platform=windows|macos|gnome|kde` simulates the host desktop for
  `system` dispatch and cross-OS material fallbacks; optional
  `?controls=system|left|right|none`,
  `?controls_style=auto|system|theme|fluent|macos|adwaita|breeze`,
  `?focus=room|accent|neutral|dim|tab-only`, `?cards=0|1`,
  `?status=0|1`, `?sys_colours=theme|accent|off`, and
  `?a11y=reduced-transparency|reduced-motion|large-text` exercise the
  native chrome and accessibility overrides. Their values are sketches
  until each is built.
- `?scene=video&video=row|playing|waiting|index|changed|refused` shows a
  video in a room and in the player.
- `?scene=theming&tab=colours|shape|text|icons|window` opens the theme
  editor at a tab.
- `?scene=tabs&overflow=scroll|shrink|wrap` shows more tabs than fit
  (`&names=1`, `&list=1`, `&menu=pinned` for variants).
- `?menu=create-join` opens the space-rail `+` Create / Join popover.
- `?scene=single|split|threads|redact|tasks|search|network|rooms|privacy|vpn|links|theming|avatars|i18n|plugins|ai|translate`
  selects a scene (`&layout=nested`, `&rail=wide&multi=1`, `&locale=pl`,
  `&ai=spam|script|injection|setup`, `&place=dock|split|tab`,
  `&square=1`, `&unsaid=1`, `&tr=timeline|setup`, `&slash=1`,
  `&display=below`, `&trpop=1`,
  `&link=tor|other-site|tor-open|settings`,
  `&net_acct=all|wrk|tor|prv|alt`, `&net_size=dual|members|activity`,
  `&net_cutoff=24h|7d|30d|all`, `&net_scale=dense`, `&net_select=<id>`,
  `&step=select|more|manage|review|review-room|settings|leave|running`
  for variants).

### Rendered frameless PNGs (`1440 × 900`)

| Scene | File | Covers |
|---|---|---|
| Single room — Dark | [mockups/workspace-dark.png](mockups/workspace-dark.png) | Default Suzuri dark, space avatars, rail `+`, room avatars in list & header, D92 composer, inline members |
| Single room — Light | [mockups/workspace-light.png](mockups/workspace-light.png) | Suzuri light mode |
| High contrast — Dark | [mockups/workspace-hc-dark.png](mockups/workspace-hc-dark.png) | WCAG AAA dark theme including AAA `user_colors` |
| High contrast — Light | [mockups/workspace-hc-light.png](mockups/workspace-hc-light.png) | WCAG AAA light theme including AAA `user_colors` |
| Space rail `+` menu | [mockups/workspace-create-join.png](mockups/workspace-create-join.png) | Create / Join popover anchored to the `+` button after the spaces |
| Multi-account split | [mockups/workspace-split-dark.png](mockups/workspace-split-dark.png) | Side-by-side splits across accounts with room avatars and D92 composers |
| Nested 3-panel split | [mockups/workspace-split-nested.png](mockups/workspace-split-nested.png) | Nested vertical + horizontal splits with `On screen` list |
| Wide rail & multi-select | [mockups/workspace-split-multi.png](mockups/workspace-split-multi.png) | Wide named space rail, `+ Create or join` row, multi-account room tree |
| More tabs than fit, scrolling | [mockups/workspace-tabs-scroll.png](mockups/workspace-tabs-scroll.png) | `interface.tabs.overflow = "scroll"`: the button that counts the hidden tabs, its list, and two pinned tabs |
| More tabs than fit, shrinking | [mockups/workspace-tabs-shrink.png](mockups/workspace-tabs-shrink.png) | `interface.tabs.overflow = "shrink"`, and a pinned tab's menu |
| More tabs than fit, in rows | [mockups/workspace-tabs-wrap.png](mockups/workspace-tabs-wrap.png) | `interface.tabs.overflow = "wrap"`, and pinned tabs with their names |
| Thread inbox | [mockups/workspace-threads-dark.png](mockups/workspace-threads-dark.png) | Cross-account inbox, per-thread policies, standalone thread panel |
| Attachment redaction | [mockups/workspace-redact-dark.png](mockups/workspace-redact-dark.png) | Pre-send redaction editor and hashed filename controls |
| Videos and sounds in a room | [mockups/workspace-video-room-dark.png](mockups/workspace-video-room-dark.png) | A video's card with its thumbnail, length and size, a voice message that plays, a sound file |
| Video player | [mockups/workspace-video-player-dark.png](mockups/workspace-video-player-dark.png) | The media viewer's page for a video that still loads: the bar shows what was seen and what is here; the other states are waiting ahead of the download, an index at the file's end, a hash that differs, and a file that can't be played ([plan](../plans/video-playback.md)) |
| Tasks | [mockups/workspace-tasks-dark.png](mockups/workspace-tasks-dark.png) | Bottom dock tasks view with rate-limit backoff |
| Search — All accounts | [mockups/workspace-search-dark.png](mockups/workspace-search-dark.png) | One search across accounts, what it covers, results by meaning, and fetching old messages as background tasks (`?scene=search`) |
| Search — The question asked once | [mockups/workspace-search-ask-dark.png](mockups/workspace-search-ask-dark.png) | How far back to fetch, asked at a profile's first search (`&search=ask`) |
| Search — Settings | [mockups/workspace-search-setup-dark.png](mockups/workspace-search-setup-dark.png) | Depth, age and space limits, finding by meaning, and per-room choices (`&search=setup`) |
| Network map — Profile | [mockups/workspace-network-dark.png](mockups/workspace-network-dark.png) | 2D offline `d3-force`-style profile graph: Kyubi identity hues, entity shapes (hexagon spaces, rounded-square rooms, circular people, framed account chips), dual room encoding (footprint = memberships, inner core + halo = msgs/day), solid canonical parent vs dashed non-canonical space arcs, and live message comets (`?scene=network`) |
| Network map — Room inspector | [mockups/workspace-network-inspector-dark.png](mockups/workspace-network-inspector-dark.png) | Inspecting a room (`Tor Harness`) with dual membership/activity bars, multi-account visibility, canonical parent (`Infrastructure`) vs non-canonical space listing (`Security Audits`), and live incoming message pulses (`?scene=network&net_select=rm:wrk:tor-harness`) |
| Privacy dashboard | [mockups/workspace-privacy-dark.png](mockups/workspace-privacy-dark.png) | Privacy findings, exclusive groups, account startup modes |
| VPN proxy pools | [mockups/workspace-vpn-dark.png](mockups/workspace-vpn-dark.png) | Per-account SOCKS5 relay assignments and reroll |
| Links — Choosing a browser | [mockups/workspace-links-dark.png](mockups/workspace-links-dark.png) | The panel at a clicked link: full address, the browsers found with the last one marked, `Don't ask again` for a room, account or profile (D900) |
| Links — Account over Tor | [mockups/workspace-links-tor-dark.png](mockups/workspace-links-tor-dark.png) | The same browsers under a warning, with Tor Browser marked (D901) |
| Links — Settings | [mockups/workspace-links-settings-dark.png](mockups/workspace-links-settings-dark.png) | Which browser opens links, which ones are offered and in what order, private windows, and what may open without asking outside Tor or a proxy |
| Theme editor — Kyubi | [mockups/workspace-theme-editor-dark.png](mockups/workspace-theme-editor-dark.png) | The editor beside a live room, a colour open with its contrast |
| Theme editor — Aizome | [mockups/workspace-theme-editor-aizome.png](mockups/workspace-theme-editor-aizome.png) | Round corners, gaps, shadows and grain; the Shape tab |
| Theme editor — Iron 98 | [mockups/workspace-theme-editor-iron98.png](mockups/workspace-theme-editor-iron98.png) | Raised edges and square corners; the lock keeps Kyubi's colour on its own ground |
| Theme editor — System | [mockups/workspace-theme-editor-system.png](mockups/workspace-theme-editor-system.png) | Platform-adaptive `System` dispatcher, explicit material names with realised-material honesty readout, native controls, and OS accessibility overrides |
| Native Windows 11 — Light | [mockups/workspace-native-fluent-light.png](mockups/workspace-native-fluent-light.png) | Fluent 2 / WinUI 3: pure Mica borderless navigator with 3 × 16 px accent pill, translucent Layer sheet and hairline cards, 46 × 32 caption buttons (`?look=fluent&theme=light`) |
| Native Windows 11 — Dark splits | [mockups/workspace-native-fluent-split-dark.png](mockups/workspace-native-fluent-split-dark.png) | Fluent 2 splits: Mica Alt connected tabs, 6 px Mica gutters, Smoke dim on unfocused panes (`?look=fluent&theme=dark&scene=split`) |
| Native macOS — Light | [mockups/workspace-native-macos-light.png](mockups/workspace-native-macos-light.png) | Tahoe 26 Liquid Glass: floating inset glass sidebar with specular rim, left traffic lights, opaque crisp content sheet (`?look=macos&theme=light`) |
| Native macOS — Dark splits | [mockups/workspace-native-macos-split-dark.png](mockups/workspace-native-macos-split-dark.png) | macOS splits: floating glass sidebar, 1 px internal splitters, capsule tabs with left close button, subtle Smoke dim (`?look=macos&theme=dark&scene=split`) |
| Native GNOME — Light | [mockups/workspace-native-adwaita-light.png](mockups/workspace-native-adwaita-light.png) | Libadwaita 1.9 / Fractal aesthetic: flat solid tonal surfaces, two-tone split headerbar, 24 px circular controls, neutral pill selection, 12 px boxed cards (`?look=adwaita&theme=light`) |
| Native GNOME — Dark splits | [mockups/workspace-native-adwaita-split-dark.png](mockups/workspace-native-adwaita-split-dark.png) | Libadwaita splits: full-width stretch `AdwTabBar` tabs, 1 px hairline splitters, `tab-only` focus (`?look=adwaita&theme=dark&scene=split`) |
| Native KDE Plasma — Light | [mockups/workspace-native-breeze-light.png](mockups/workspace-native-breeze-light.png) | Breeze / NeoChat aesthetic: shaded Breeze header, crisp 1 px frames, full-width Plasma Blue selection, circular-hover chevron controls (`?look=breeze&theme=light`) |
| Native KDE Plasma — Dark splits | [mockups/workspace-native-breeze-split-dark.png](mockups/workspace-native-breeze-split-dark.png) | Breeze splits: top-accented Breeze tabs, crisp frames, Smoke dim on unfocused panes (`?look=breeze&theme=dark&scene=split`) |
| SVG avatars — Dark | [mockups/workspace-svg-avatars-dark.png](mockups/workspace-svg-avatars-dark.png) | Setting a room's SVG avatar, its look in the four themes and as a PNG elsewhere, the three settings, and avatars filled with the room's colour in the room list |
| SVG avatars — Light, filled square | [mockups/workspace-svg-avatars-light.png](mockups/workspace-svg-avatars-light.png) | The warning for a picture with a filled background, and an avatar set for Sable filled by the third setting |
| Localisation (Polski) | [mockups/workspace-i18n-pl.png](mockups/workspace-i18n-pl.png) | Fluent plural forms, bidi isolation, and wire barrier |
| Plugins (exploratory) | [mockups/workspace-plugins-dark.png](mockups/workspace-plugins-dark.png) | Capability-scoped WASM plugin permissions |
| AI Agent — Right dock | [mockups/workspace-ai-dock-dark.png](mockups/workspace-ai-dock-dark.png) | VS Code-style right dock, `/ai` composer bar, NanoGPT Private Mode (EHBP), wire inspector and de-obfuscated approval card |
| AI Agent — Sealed script & tasks | [mockups/workspace-ai-script-dark.png](mockups/workspace-ai-script-dark.png) | Inspectable Monty Python script running local ONNX classification with zero raw text egress, plus AI jobs in the bottom tasks dock |
| AI Agent — Providers & permissions | [mockups/workspace-ai-setup-dark.png](mockups/workspace-ai-setup-dark.png) | Provider privacy tiers (local, TEE, NanoGPT, ACP), ZDR responsibility banner, Qwen 4 tuning, built-in Exa & MCP, system prompt/skills, switches, `Allow`/`Ask`/`Deny` matrix and per-room overrides |
| Translation — Timeline & composer | [mockups/workspace-translate-dark.png](mockups/workspace-translate-dark.png) | Silent local language detection, quiet clickable translate icon beside the timestamp (`g o` to toggle original), right-click menu, and slim outgoing composer preview |
| Translation — Bilingual & `/translate` | [mockups/workspace-translate-slash-dark.png](mockups/workspace-translate-slash-dark.png) | Optional bilingual stacked view, per-room translation popover, and `/translate` composer slash command draft preview |
| Translation — Engines & LLM privacy | [mockups/workspace-translate-setup-dark.png](mockups/workspace-translate-setup-dark.png) | Pure-Rust GlotLID, Bergamot (`fxtranslate`) vs `Hy-MT3-1.8B` vs opt-in AI Agent LLMs, privacy packs, fail-closed remote/auto gates (D16 item 9), and sealed per-space/per-room overrides |
| Bots — Commands | [mockups/workspace-bots-menu-dark.png](mockups/workspace-bots-menu-dark.png) | Bots' commands in the `/` menu, grouped by bot; Kyubi's own `/ban` keeps the bare name |
| Bots — Buttons & marks | [mockups/workspace-bots-buttons-dark.png](mockups/workspace-bots-buttons-dark.png) | Buttons under a bot's message, the "Bot" tag, "AI-generated" behind the text, the command that a press sent, and the typing line of a known bot |
| Bots — Values of a command | [mockups/workspace-bots-form-dark.png](mockups/workspace-bots-form-dark.png) | The form a button opens when its command needs values |
| Several rooms — Selected | [mockups/workspace-rooms-select.png](mockups/workspace-rooms-select.png) | Checkboxes in the navigator and on the space rail, the bar with what can be done to the ticked rooms |
| Several rooms — Manage | [mockups/workspace-rooms-manage.png](mockups/workspace-rooms-manage.png) | Rooms with different values on one page, an edited setting and what it changes |
| Several rooms — Review | [mockups/workspace-rooms-review.png](mockups/workspace-rooms-review.png) | Every change by room, old and new value, before anything is sent |
| Several rooms — Leave | [mockups/workspace-rooms-leave.png](mockups/workspace-rooms-leave.png) | The question before leaving several rooms, with what cannot be taken back |

Note that several scenes above illustrate post-M6 designs recorded under
[../plans/](../plans/README.md) rather than behaviour already shipped in
`crates/kyubi-ui`;
[../design-language.md](../design-language.md#what-the-spec-shows-and-the-app-does-not)
tracks that boundary.

## Provenance and licences

Every file in `docs/design/` is licensed `GPL-3.0-or-later`
([D21](../architecture.md#decision-records)). Bundled typefaces (Source
Sans 3 and Source Code Pro) are licensed `OFL-1.1`
([../dependencies.md](../dependencies.md#bundled-fonts)).

- UI structure, theme palette, and workspace mockup evolved from
  [proposals/suzuri/](proposals/suzuri/README.md).
- Application icon (`kyubi-icon.png`), circular crest
  (`kyubi-crest.png`), and woodblock mascots (`kyubi-mascot-*.png`)
  adapted from
  [proposals/kitsune-iron/brand/](proposals/kitsune-iron/README.md).
- Transparent Source Sans 3 logotypes (`kyubi-logotype-*.png`) authored
  fresh for this specification on 2026-12-17.
- Nine-stroke mark (`kyubi-icon-mono.svg`) and small application icon
  (`kyubi-icon-small.svg`) drawn by `scripts/make-small-mark.py`,
  2026-12-21 (D129); `kyubi-icon-small.png` rendered from the SVG in
  headless Chromium. Edit the script's parameters, not the SVGs.
