# Native platform looks and system accessibility

A design plan for making Kyubi look genuinely native on Windows 11,
macOS, GNOME, KDE Plasma, and portable Linux/Flatpak — both through a
single adaptive `System` theme and through standalone platform themes
that approximate each look on other operating systems — while respecting
OS accessibility settings by default (with explicit opt-outs). Written
on **2026-12-28** from the research in
[2026-12-28-native-platform-design.md](../research/2026-12-28-native-platform-design.md).

**Being built since 2027-01-01**, in the phases of section 5, with the
recommended answers of section 6 as defaults that can be changed. Phase
1 is D1220, phase 2 is D1221 and D1222, phase 3 is D1223 and phase 4 is
D1224 in [architecture.md](../architecture.md#decision-records); where
they differ from this document, they win. Phase 5 is built for Windows
alone, as an experiment that is off by default (D1225), and the rest of
it is **proposed**. It builds on
[runtime-theming.md](runtime-theming.md), D880–D889, D1000–D1008, D25,
D137, D170, D200, D400–D401, and D885.

## Contents

- [1. Goals and invariants](#1-goals-and-invariants)
- [2. Theme architecture: `System` plus four platform themes](#2-theme-architecture-system-plus-four-platform-themes)
  - [2.1 Per-platform overrides in `theme.toml`](#21-per-platform-overrides-in-themetoml)
  - [2.2 The four bundled platform themes and cross-OS fallbacks](#22-the-four-bundled-platform-themes-and-cross-os-fallbacks)
  - [2.3 Single-room familiarity vs. split-pane coherence](#23-single-room-familiarity-vs-split-pane-coherence)
- [3. Settings and theming API design](#3-settings-and-theming-api-design)
  - [3.1 System colour keywords vs. a boolean switch](#31-system-colour-keywords-vs-a-boolean-switch)
  - [3.2 Backdrop materials: explicit names, per-surface roles, and honest fallbacks](#32-backdrop-materials-explicit-names-per-surface-roles-and-honest-fallbacks)
  - [3.3 Surfaces, borders, spacing, cards, and Smoke](#33-surfaces-borders-spacing-cards-and-smoke)
  - [3.4 Tabs and split-pane focus indication](#34-tabs-and-split-pane-focus-indication)
  - [3.5 Window chrome, frame, and window controls](#35-window-chrome-frame-and-window-controls)
  - [3.6 System fonts and typography](#36-system-fonts-and-typography)
  - [3.7 Accessibility defaults and opt-outs](#37-accessibility-defaults-and-opt-outs)
- [4. Implementation architecture](#4-implementation-architecture)
  - [4.1 `kyubi-core` (Verus-verified decisions)](#41-kyubi-core-verus-verified-decisions)
  - [4.2 `kyubi-platform` and `kyubi` (OS probes and live observers)](#42-kyubi-platform-and-kyubi-os-probes-and-live-observers)
  - [4.3 `kyubi-ui` (NativeView glass, Acrylic popups, chrome, and cards)](#43-kyubi-ui-nativeview-glass-acrylic-popups-chrome-and-cards)
  - [4.4 Stock GPUI 0.3.0 vs. future upstream work](#44-stock-gpui-030-vs-future-upstream-work)
- [5. Phased roadmap and verification](#5-phased-roadmap-and-verification)
- [6. Candidate open questions](#6-candidate-open-questions)

## 1. Goals and invariants

- **Native feel without losing Kyubi's identity.** Suzuri (`kyubi`)
  remains Kyubi's own signature look; `system` and the four platform
  themes (`fluent`, `macos`, `adwaita`, `breeze`) let users who want a
  native desktop app get one that matches Windows Settings / Arke /
  Windows Terminal, macOS Relay / Quiet.md / Tahoe, GNOME Fractal, or
  KDE NeoChat / Breeze.
- **Zero regressions on Kyubi's core rules:**
  - **D15 / Verus core:** platform selection, colour fallback, contrast
    verification, material fallback, accessibility tri-state resolution,
    and window-button layout resolution live in `kyubi-core` inside
    `verus!`.
  - **D885:** security marks (encryption/verification shields) stay
    non-themeable and readable over every surface.
  - **D25 / D200:** every mouse affordance keeps its named action and
    keyboard binding; single-room mode looks like a familiar native chat
    app while multi-tab and split layouts remain first-class.
  - **D23 / D16 / D842:** no OS theme value ever leaves the machine or
    appears in logs, and all new OS integrations use crates already in
    the lockfile (`windows`, `objc2-app-kit`, `ashpd`, stock
    `gpui 0.3.0`).

## 2. Theme architecture: `System` plus four platform themes

### 2.1 Per-platform overrides in `theme.toml`

Add optional `[platform.<target>]` tables to the theme schema, where
`<target>` is one of `windows`, `macos`, `linux`, `gnome`, or `kde`. A
platform table may contain `extends` plus any scheme table (`[light]`,
`[dark]`, `[light_high_contrast]`, `[dark_high_contrast]`) and any part
table (`[shape]`, `[fonts]`, `[icons]`, `[window]`, `[chrome]`).

The runtime host reports a two-level platform tag (`windows`, `macos`,
`gnome`, `kde`, or `linux` for other Wayland/X11/FreeBSD sessions).
Resolution follows a deterministic specificity order proved in
`kyubi-core::theme_lookup`:

- On Windows: `platform.windows` -> base theme -> `extends` chain
- On macOS: `platform.macos` -> base theme -> `extends` chain
- On GNOME: `platform.gnome` -> `platform.linux` -> base theme ->
  `extends` chain
- On KDE Plasma: `platform.kde` -> `platform.linux` -> base theme ->
  `extends` chain
- On other Linux/BSD desktops: `platform.linux` -> base theme ->
  `extends` chain

With this one mechanism, the bundled `system` theme becomes a clean
15-line dispatcher with zero special-case code in `kyubi-ui`:

```toml
name = "System"
description = "Follows your desktop's look, colours, fonts, and controls."
author = "The Kyubi contributors"
licence = "GPL-3.0-or-later"

[platform.windows]
extends = "fluent"

[platform.macos]
extends = "macos"

[platform.gnome]
extends = "adwaita"

[platform.kde]
extends = "breeze"

[platform.linux]
extends = "adwaita"
```

Users who sync one config across Windows, macOS, and Linux get native
appearance everywhere with `appearance.colours.theme = "system"`. Users
who want GNOME Adwaita on Windows or Windows Fluent on Linux simply pick
`adwaita` or `fluent` directly. Third-party theme authors gain per-OS
tuning for free.

### 2.2 The four bundled platform themes and cross-OS fallbacks

Each platform theme ships complete light, dark, and high-contrast
schemes with static hex fallbacks on every `system(...)` colour token,
so it works cleanly on any host OS:

| Theme ID | Native target | Window & surface grammar | Cross-OS approximation |
|---|---|---|---|
| `fluent` | Windows 11 (Fluent 2 / WinUI 3) | `mica` (or `mica-alt` when tabs are shown) across window bar and borderless transparent navigator; content on rounded `8 px` translucent `LayerFillColorDefault` sheet (`panel_borders = "hairline"`, `card_borders = "hairline"`, `CardStrokeColorDefault`); `4 px` controls; `3 × 16 px` leading accent pill in navigator; `fluent` tabs; `46 × 32` Fluent caption buttons; `acrylic` popups; `smoke` modal scrim; `Segoe UI Variable` + `tnum` | On macOS/Wayland: falls back from `mica`/`mica-alt` to `vibrancy`/`blur` (or tinted `SolidBackgroundFillColorBase` where blur is unavailable), keeping Fluent's cards, hairline strokes, `3 × 16` nav pill, Fluent tabs, and generous padding |
| `macos` | macOS 26/27 Liquid Glass + Sequoia vibrancy | `liquid-glass` sidebar via `gpui::NativeView` (`NSGlassEffectView` on macOS 26+, `NSVisualEffectMaterial::Sidebar` on macOS 13–25), opaque crisp content sheet, concentric `10 px` cards / `6 px` controls, unified toolbar with traffic lights inset top-left and no app-name wordmark, `macos` capsule tabs with left close button, `NSColor` semantic palette + separate `system(highlight)` text selection, `SF Pro` | On Windows/Linux: `vibrancy` / `acrylic` / Wayland `blur` on the sidebar with specular rim highlight (`inset` top-left highlight + soft border) and opaque content sheet, drawn traffic lights when `controls_style = "macos"`, `macos` tabs and spacing |
| `adwaita` | GNOME (GTK 4 / Libadwaita 1.9) | `solid` flat tonal hierarchy (`#ebebed` / `#2e2e32` sidebar, `#ffffff` / `#1d1d20` content, `#fafafb` / `#222226` window, `1 px` `--sidebar-border-color`), `12 px` boxed-list cards with soft shadow and hairline row dividers, `9 px` controls, generous spacing, flat split header bar (`header_merge = "unified"`, no bottom divider), `adwaita` full-width stretch tabs, `24 px` circular window buttons following `button-placement`, `Adwaita Sans` / `Adwaita Mono`, system accent via portal | Looks virtually identical on Windows and macOS because Libadwaita requires no compositor blur (as `gpui-native-look`'s GNOME screenshot demonstrates); adapts smoothly to the host's accent colour |
| `breeze` | KDE Plasma 6 (Kirigami / Breeze) | `solid` by default (optional KWin `blur`), live `KColorScheme` roles via `org.kde.kdeglobals.*` portal (`Colors:Window`, `View`, `Button`, `Selection`, `Header`, `Header][Inactive`, `Tooltip`), uniform `5 px` corners, crisp `1 px` Breeze frames, full-width accent selection rows, `breeze` tabs, optional SSD (`frame = "system"`) or Breeze circular-hover CSD buttons, `Noto Sans` / `Hack` | On Windows/macOS/GNOME: uses Breeze Light and Breeze Dark static palettes with host accent colour, crisp 1 px frames, shaded header bar, and `5 px` geometry |

### 2.3 Single-room familiarity vs. split-pane coherence

Kyubi's progressive disclosure (D200) already hides tab bars when a
single room is open. Three additions finish the bridge between
single-room native chat apps (Fractal, NeoChat, Relay) and power-user
tiling (Arke, Windows Terminal, Ghostty, GNOME Builder, Konsole):

1. **Unified single-room header (`header_merge`):** When the centre has
   one unsplit group with a single tab (no tab bar), platform themes can
   merge the room header into the top chrome (sidebar header over the
   left dock, room title/topic/actions over the content, drag area in
   empty space, window controls at the platform end) — eliminating the
   double-stacked bar visible in Kyubi today. As soon as a second tab or
   a split opens, the global window bar and per-group tab bars appear
   cleanly without losing drag space or controls.
2. **Quiet default status bar on consumer platform themes:** Platform
   themes default `interface.status_bar.shown = false` (still
   auto-surfacing transiently for errors, refusals, or hint-mode keys as
   `StatusBar` already documents), while `kyubi` (Suzuri) and
   keyboard-centric themes keep it always on.
3. **Native split-pane grammar:**
   - **Fluent:** `gaps = 6`, `panel_borders = "hairline"`,
     `sidebar_chrome = "embedded"` (navigator stays borderless on pure
     Mica while each split centre group becomes a rounded `8 px`
     elevated sheet separated by a 6 px Mica gutter), and
     `focus_border = "tab-only"` or `"dim"` (rendered with Fluent Smoke
     via the theme's `dim_scrim` token, matching Arke's
     `split-view.webp`).
   - **macOS:** `1 px` Ghostty-style split divider (with `6 px`
     invisible drag hitbox) and `focus_border = "dim"` (rendered as a
     subtle dark scrim on inactive panes, e.g. 14–20% black).
   - **Adwaita:** `1 px` `--sidebar-border-color` splitters and
     `focus_border = "tab-only"` (matching GNOME Builder `libpanel`).
   - **Breeze:** `1 px` Breeze splitters and `focus_border = "dim"` or
     `"accent"` (matching Dolphin / Konsole).
   - In all high-contrast schemes, split focus falls back to a crisp
     solid outline so the active account/room remains unmistakable (D11,
     D400).

## 3. Settings and theming API design

### 3.1 System colour keywords vs. a boolean switch

**Question:** Keep `appearance.window.system_accent: bool`, replace it
with colour keywords like `"system-accent"`, or combine both?

| Approach | Pros | Cons |
|---|---|---|
| **A. Booleans (`system_accent`, `system_highlight`, `system_palette`, ...)** | Simple single checkbox for one colour | Explosively awkward for Windows' 7-step accent ramp, 8 Contrast Theme colours, macOS's separate highlight + 35 semantic colours, and KDE's `kdeglobals` roles; side-channel overrides fight with `[light]`/`[dark]` tables |
| **B. Colour keywords only (`system(accent, #005fb8)`)** | Expresses every OS colour role cleanly inside the colour tables, including `[light_high_contrast]`; per-token fallbacks; no hidden overrides | A user on a non-system theme (e.g. Nord or Suzuri) who just wants their OS accent colour has to edit `appearance.custom` by hand |
| **C. Keywords in themes + tri-state user override (recommended)** | Full expressive power for platform and third-party themes **and** one-click user control (force system accent on any theme, or opt out of all system colours) | Slightly richer colour parser (`ColourSpec`), still simple and deterministic |

**Recommended design (Option C):**

1. **Extend `Colour` to `ColourSpec`** in
   `crates/kyubi-settings/src/theme/colour.rs`:
   - Existing opaque literals: `#rrggbb`, `#rgb`, `oklch(L C H)`.
   - Translucent literals (allowed on surface, border, divider, card,
     overlay, hover, selection, and scrim tokens; rejected on primary
     text tokens unless composited): `#rrggbbaa` and `oklch(L C H / A)`
     (e.g. `#0000000f`, `oklch(1 0 0 / 70%)`).
   - **System colour references with inline fallback:** `system(<role>)`
     or `system(<role>, <fallback>)`. If the host OS does not provide
     `<role>` (or the user opted out), resolution uses `<fallback>` (or
     falls through to `extends`).
   - **Integer-verifiable combinators** (optional, small set):
     `alpha(<colour>, <0..=100>%)` and
     `mix(<a_colour>, <b_colour>, <0..=100>%)` — letting a theme derive
     e.g. `selection = "alpha(system(accent, #005fb8), 16%)"` without
     hardcoding hex.

2. **Standardised system colour roles** (mapped per OS in
   `kyubi-platform` and passed as a plain `SystemPalette` table to
   `kyubi-core`):

| Keyword role | Windows 10/11 | macOS (`NSColor`) | GNOME / XDG Portal | KDE Plasma (`kdeglobals` portal) |
|---|---|---|---|---|
| `accent` | `UIColorType::Accent` | `controlAccentColor` (when not Multicolor) | `accent-color` | `Colors:Selection.BackgroundNormal` / `accent-color` |
| `accent-light-1`..`3`, `accent-dark-1`..`3` | `UIColorType::AccentLight1..3` / `Dark1..3` | Derived or fallback | Derived or fallback | Derived or fallback |
| `highlight` / `on-highlight` | `COLOR_HIGHLIGHT` / `COLOR_HIGHLIGHTTEXT` (Contrast Theme) | `selectedTextBackgroundColor` / `selectedTextColor` | Fallback to `accent` | `Colors:Selection.BackgroundNormal` / `ForegroundNormal` |
| `window` | `COLOR_WINDOW` (Contrast Theme) | `windowBackgroundColor` | `gtk.css` `@window_bg_color` | `Colors:Window.BackgroundNormal` |
| `surface` | `COLOR_WINDOW` (Contrast Theme) | `textBackgroundColor` / `controlBackgroundColor` | `gtk.css` `@view_bg_color` | `Colors:View.BackgroundNormal` |
| `sidebar` | — (uses Mica) | `underPageBackgroundColor` | `gtk.css` `@sidebar_bg_color` | `Colors:Window.BackgroundNormal` |
| `header` / `header-inactive` | — | — | `gtk.css` `@headerbar_bg_color` | `Colors:Header.BackgroundNormal` / `Header][Inactive` |
| `button` / `on-button` | `COLOR_3DFACE` / `COLOR_BTNTEXT` (Contrast Theme) | `controlColor` / `controlTextColor` | — | `Colors:Button.BackgroundNormal` / `ForegroundNormal` |
| `text` / `text-muted` / `text-disabled` | `COLOR_WINDOWTEXT` / — / `COLOR_GRAYTEXT` (Contrast Theme) | `labelColor` / `secondaryLabelColor` / `disabledControlTextColor` | `gtk.css` `@view_fg_color` | `Colors:View.ForegroundNormal` / `ForegroundInactive` |
| `link` | `COLOR_HOTLIGHT` (Contrast Theme) | `linkColor` | — | `Colors:View.ForegroundLink` |
| `border` / `divider` | `COLOR_WINDOWTEXT` (Contrast Theme) | `separatorColor` / `gridColor` | — | `Colors:Window.ForegroundInactive` |
| `danger` / `warning` / `success` | — | `systemRed` / `systemOrange` / `systemGreen` | — | `ForegroundNegative` / `ForegroundNeutral` / `ForegroundPositive` |

Example in `fluent/theme.toml`:

```toml
[light]
accent = "system(accent-dark-1, #005fb8)"
link = "system(accent-dark-2, #003e92)"
focus_ring = "system(accent, #005fb8)"
surface = "#ffffff80"          # LayerFillColorDefault (50% white over Mica)
surface_raised = "#ffffffb3"   # CardBackgroundFillColorDefault (70% white)
divider = "#0000000f"          # CardStrokeColorDefault (6% black hairline)

[light_high_contrast]
background = "system(window, #ffffff)"
surface = "system(window, #ffffff)"
surface_raised = "system(button, #ffffff)"
text = "system(text, #000000)"
text_disabled = "system(text-disabled, #600000)"
link = "system(link, #00009f)"
accent = "system(highlight, #37006e)"
on_accent = "system(on-highlight, #ffffff)"
border = "system(text, #000000)"
```

3. **User-level override setting (`appearance.colours.system`):**
   Replaces `appearance.window.system_accent` outright (no legacy alias
   needed pre-alpha):
   - `theme` (**default**): resolve `system(...)` keywords as written by
     the active theme.
   - `accent`: also apply `system(accent)` to `accent`, `focus_ring`,
     and `link` even on themes that hardcode hex (giving Nord / Gruvbox
     / Suzuri users one-click OS accent matching).
   - `off`: ignore all `system(...)` keywords and always use each
     token's static fallback (clean opt-out, including opting out of
     Windows Contrast Theme colours while keeping high-contrast
     geometry/7:1 contrast).
   - As in D1001, `appearance.custom` always wins over system colours,
     and D885 security marks are never affected.

### 3.2 Backdrop materials: explicit names, per-surface roles, and honest fallbacks

**Question:** Keep abstract names (`wallpaper`, `glass`) or use real
material names (`mica`, `mica-alt`, `liquid-glass`, `acrylic`,
`vibrancy`, `smoke`)?

**Recommendation: replace `wallpaper` and `glass` outright with explicit
material names** (no deprecated aliases needed pre-alpha), and
**separate materials by surface role**.

Why: `wallpaper` cannot express the distinction between `mica` and
`mica-alt`, users already search Settings by the real OS names, and one
window-wide enum cannot express Windows' combination of `mica-alt`
window + `acrylic` right-click menus + `smoke` dialogs, or macOS's
`liquid-glass` sidebar + opaque content canvas.

Proposed `[window]` material settings:

- `appearance.window.effect` (or `material`): `solid` | `mica` |
  `mica-alt` | `acrylic` | `vibrancy` | `liquid-glass` | `blur` |
  `clear`
- `appearance.window.sidebar_effect`: `auto` | `solid` | `mica` |
  `mica-alt` | `acrylic` | `vibrancy` | `liquid-glass` | `blur` |
  `clear`
  - On macOS, setting `effect = "solid"` and
    `sidebar_effect = "liquid-glass"` (or `"vibrancy"`) mounts a
    `gpui::NativeView` `NSGlassEffectView` / `NSVisualEffectView` behind
    the left dock alone while leaving the message pane opaque!
- `appearance.window.popup_effect`: `auto` | `solid` | `acrylic` |
  `vibrancy` | `liquid-glass` | `blur`
  - Governs context menus, dropdowns, and popovers when hosted in native
    popup windows (`auto` uses `acrylic` on Windows 11, `liquid-glass` /
    `vibrancy` on macOS, `blur` on Wayland compositors with blur, and
    `solid` otherwise).
- `appearance.window.modal_scrim`: `none` | `smoke` | `tint`
  - `smoke` draws `#4D000000` (30% black in both light and dark mode)
    behind modal dialogs (`deed_dialog`, `text_dialog`, palettes).

**Deterministic fallback table (verified in
`kyubi-core::see_through`):**

| Requested material | Windows 11 (22621+) | Windows 10 (17763+) | macOS 26+ | macOS 13–25 | Wayland (blur) | Other / No transparency |
|---|---|---|---|---|---|---|
| `mica` | `Mica` (`DWMSBT_MAINWINDOW`) | `Blur` | `Vibrancy` | `Vibrancy` | `Blur` | `Solid` |
| `mica-alt` | `MicaAlt` (`DWMSBT_TABBEDWINDOW`) | `Blur` | `Vibrancy` | `Vibrancy` | `Blur` | `Solid` |
| `acrylic` | `Acrylic` (`DWMSBT_TRANSIENTWINDOW`) | `Blur` | `Vibrancy` | `Vibrancy` | `Blur` | `Solid` |
| `liquid-glass` | `Acrylic` (popup) / `Mica` (window) | `Blur` | `LiquidGlass` (`NSGlassEffectView`) | `Vibrancy` | `Blur` | `Solid` |
| `vibrancy` | `Mica` | `Blur` | `Vibrancy` (`NSVisualEffectView`) | `Vibrancy` | `Blur` | `Solid` |
| `blur` | `Acrylic` | `Blur` | `Vibrancy` | `Vibrancy` | `Blur` | `Solid` |
| `clear` | `Clear` | `Clear` | `Clear` | `Clear` | `Clear` | `Clear` (if composited) / `Solid` |
| `solid` | `Solid` | `Solid` | `Solid` | `Solid` | `Solid` | `Solid` |

Following `prism-ui`'s honesty principle, the Theme Editor and
`kyubi-ctl` snapshot report both the requested material and the realised
material with its reason (e.g. `"mica-alt -> blur (not Windows 11)"` or
`"liquid-glass -> solid (Reduce Transparency)"`).

### 3.3 Surfaces, borders, spacing, cards, and Smoke

New `[shape]` settings (all optional in themes, with Suzuri defaults):

- **`panel_borders`:** `none` | `hairline` | `solid` (default `solid`
  for Suzuri when `gaps > 0`, `hairline` or `none` for platform themes).
  Decouples panel gaps from heavy outlines so `fluent` can float rounded
  content sheets on pure Mica with hairline `CardStrokeColorDefault` or
  no borders at all, and leave the navigator dock completely borderless
  (`sidebar_chrome = "embedded"`).
- **`sidebar_chrome`:** `panel` (default, treated like any other
  panel) | `embedded` (navigator sits directly on the window backdrop
  with zero border and zero card wrapper, as in Windows Settings and
  Arke) | `floating` (inset rounded glass pane concentric with window
  corners, as in macOS 26 Tahoe).
- **`card_borders`:** `none` | `hairline` | `solid` (default `solid` for
  `floating-cards`, `hairline` for `fluent`, `none` for `adwaita`).
  Fixes the forced `t.divider` border on `message_cards`
  (`timeline_view.rs:2015-2024`) and settings cards.
- **`card_padding`:** `Within<4, 24, 10>` (design px) — lets Fluent and
  Adwaita give message/settings cards airy 14–16 px inner padding and
  lets horizontal spacing scale with `spacing` (or a `density` preset)
  instead of scaling only vertically.
- **`window_bar_divider`:** `bool` (default `true` for Suzuri; `false`
  for Fluent, macOS, and Adwaita where the top chrome flows seamlessly
  into the sidebar/content).
- **`nav_selection_style`:** `fill` (default subtle/selection fill) |
  `leading-bar` (Windows 11 `3 × 16 px` rounded accent pill + subtle
  wash) | `pill` (GNOME/macOS inset rounded pill) | `bar` (KDE Breeze
  full-width accent bar with `on_accent` text).
- **`focus_ring_style`:** `single` (default 2 px `focus_ring`) | `dual`
  (Fluent two-layer outer + inner contrasting ring).

### 3.4 Tabs and split-pane focus indication

- **`appearance.shape.tab_style`:** `kyubi` (default) | `fluent` |
  `macos` | `adwaita` | `breeze`:
  - `fluent`: `Mica Alt` strip, active tab breaks through the bottom
    rule with `8 px` top corners and subtle outward-flared bottom feet
    (drawn via GPUI `canvas` / `PathBuilder`), inset short vertical
    separators only between inactive tabs, no top accent stripe.
  - `macos`: recessed track or full-width pill segments, lifted rounded
    active capsule, close `×` on the left on hover.
  - `adwaita`: full-width stretch tabs (`flex_1`), flat clean active
    sheet, right close button, no top stripe.
  - `breeze`: `5 px` top corners, Breeze frame + subtle accent bar.
- **`appearance.shape.tab_close_side`:** `auto` (`left` for `macos` tab
  style, `right` otherwise) | `left` | `right`.
- **`interface.panels.focus_mark` and theme scrim rendering:**
  - Keep **`dim`** as the user preference ("dim unfocused splits") and
    render it through a theme colour token (**`dim_scrim`**, defaulting
    to translucent black instead of `surface.opacity(0.35)`'s white wash
    in light mode). That separates user intent (`dim`) from theme
    rendering: `fluent` sets `dim_scrim` to Fluent Smoke (`#00000028` /
    `#0000001a`, alongside `modal_scrim = "#0000004d"`), while other
    themes pick their own scrim tint.
  - Add **`tab-only`** (no outer box border; dims/mutes unfocused
    group's tab/header surface while keeping the focused group's tab
    bright, as in Arke and GNOME Builder). High-contrast mode still
    upgrades both `dim` and `tab-only` to a crisp solid accent outline
    (verified in `kyubi-core::identity`).

### 3.5 Window chrome, frame, and window controls

New `[chrome]` theme part and `appearance.window.*` settings:

- **`appearance.window.frame`:** `integrated` (default CSD / transparent
  title bar) | `system` (OS-drawn server-side window decorations where
  supported — Wayland `xdg-decoration` / X11 / macOS standard title bar;
  Windows requires either a future GPUI API or opening the window with
  `appears_transparent = false`).
- **`appearance.window.controls_placement`:** `system` (default) |
  `left` | `right` | `none` (plus optional explicit button order such as
  `close,minimize,maximize:` for advanced users).
  - `system` uses left on macOS, right on Windows, and live
    `cx.button_layout()` on Linux/FreeBSD — subscribing to
    `window.on_button_layout_changed` so live GNOME/KDE tweaks update
    immediately!
- **`appearance.window.controls_style`:** `auto` (default) | `system` |
  `theme` | `fluent` | `macos` | `adwaita` | `breeze`.
  - `auto` means platform themes (`system`, `fluent`, `macos`,
    `adwaita`, `breeze`) mimic the platform's native buttons while
    non-platform themes (`kyubi`, `iron-98`, `terminal`, etc.) draw
    buttons matching their own design language (`theme`).
  - `fluent`: `46 × 32 px` full-bleed hit targets, 10 px
    `Segoe Fluent Icons` / `Segoe MDL2 Assets` glyphs on Windows
    (matching thin SVGs elsewhere), `#C42B1C` close hover, dimmed glyph
    when inactive, `WindowControlArea` on Windows for Snap Layouts.
  - `macos`: native `NSWindow` traffic lights on macOS when placed on
    the left (`set_traffic_light_position` aligned to toolbar height);
    drawn 12 px red/yellow/green circles (`#ff5f57`, `#febc2e`,
    `#28c840`, grey when inactive, group-hover `×`/`−`/`+` glyphs) when
    previewing the macOS theme on Windows/Linux (or if a macOS user
    explicitly overrides placement to `right`, hiding native buttons via
    `standardWindowButton(_:).setHidden(true)`).
  - `adwaita`: `24 × 24 px` circular buttons with `6–8 px` gap,
    translucent grey circle fill, crisp pixel-snapped 2 px symbolic
    glyphs (adapted from `gpui-native-look`'s MIT/Apache-2.0
    `gnome.rs`).
  - `breeze`: `24–28 px` icons with Breeze circular hover fill and red
    hover circle on close.
- **`appearance.window.header_merge`:** `auto` (`unified` for platform
  themes, `separate` for Suzuri) | `unified` | `separate`.
- **`appearance.window.show_app_name`:** `auto` (`false` on macOS /
  unified GNOME headers, `true` on Suzuri) | `true` | `false`.

### 3.6 System fonts and typography

- Accept **`"system"`** as a first-class value for
  `appearance.fonts.interface` and `appearance.fonts.code` (resolved
  live per OS, falling back to bundled `Source Sans 3` /
  `Source Code Pro` if unavailable):
  - **Windows:** `Segoe UI Variable Text` -> `Segoe UI` (with OpenType
    `tnum` tabular figures for aligned timestamps/counts); mono:
    `Cascadia Mono` -> `Consolas` -> `Source Code Pro`.
  - **macOS:** `NSFont.systemFontOfSize` (`.AppleSystemUIFont` / SF Pro
    — remove the `.`-prefix exclusion in `fonts.rs:146` for the explicit
    system font while keeping hidden system fonts out of the font
    picker!); mono: `NSFont.monospacedSystemFontOfSize_weight`.
  - **GNOME / Portable Linux:** portal `org.gnome.desktop.interface`
    `font-name` / `monospace-font-name` -> `Adwaita Sans` -> `Cantarell`
    -> `Source Sans 3`, and `Adwaita Mono` -> `Source Code Pro`.
  - **KDE Plasma:** portal `org.kde.kdeglobals.General` `font` / `fixed`
    (or `~/.config/kdeglobals`) -> `Noto Sans` / `Hack`.
- **Security invariant (D123):** Matrix IDs, room addresses, keys, and
  server names remain in the monospace `code` face; warn in the Theme
  Editor if a chosen monospace font fails `l`/`I`/`1` or `0`/`O`
  distinguishability checks (or keep `Source Code Pro` / `Cascadia Mono`
  / `Adwaita Mono` as defaults).

### 3.7 Accessibility defaults and opt-outs

Group OS accessibility overrides under `appearance.accessibility`
(alongside `appearance.colours.contrast` as the top-level contrast
switch), replacing any separate transparency/effect override flags
outright with one consistent **`system | on | off`** tri-state pattern
wherever the OS has a preference (no legacy aliases needed pre-alpha):

| Setting | Values | Default | OS source respected by `system` | Opt-out behaviour |
|---|---|---|---|---|
| `appearance.colours.contrast` | `system` \| `normal` \| `high` | `system` | Windows `SPI_GETHIGHCONTRAST`, macOS `Increase Contrast`, Linux portal `contrast` + GNOME `a11y.high-contrast` | `normal` opts out of OS high contrast |
| `appearance.accessibility.contrast_theme_colours` | `system` \| `off` | `system` | Windows 8 live `GetSysColor` / `UIElementColor` Contrast Theme colours (verbatim preservation over WCAG shift, while still protecting D885 security marks) | `off` uses Kyubi's own high-contrast scheme instead |
| `appearance.accessibility.reduce_transparency` | `system` \| `on` \| `off` | `system` | Windows `AdvancedEffectsEnabled`, macOS `Reduce Transparency` | `off` draws requested material even when OS transparency is off (note: Windows DWM still flattens Mica natively) |
| `appearance.accessibility.reduce_motion` | `system` \| `on` \| `off` | `system` | Windows `SPI_GETCLIENTAREAANIMATION`, macOS `Reduce Motion`, Linux portal `reduced-motion` + GNOME `enable-animations` + KDE `AnimationDurationFactor`. **Drives `cx.set_reduce_motion(...)` live**, fixing the current production bug in `wheel.rs` and pausing GPUI animated images/SVGs! | `off` allows smooth scrolling / motion even when OS reduce-motion is on |
| `appearance.accessibility.follow_text_scale` | `true` \| `false` | `true` | Windows `UISettings.TextScaleFactor` (100–225%), Linux `text-scaling-factor` (portal + GPUI Wayland), multiplied with `appearance.size.zoom` and clamped in `kyubi-core` | `false` uses `appearance.size.zoom` alone |
| `appearance.accessibility.scrollbars` | `system` \| `overlay` \| `always` | `system` | Windows `AutoHideScrollBars`, macOS `NSScroller.preferredScrollerStyle`, GNOME `overlay-scrolling`, KDE `always` | `always` or `overlay` forces one style |
| `appearance.accessibility.differentiate_without_color` | `system` \| `on` \| `off` | `system` | macOS `Differentiate Without Color` (adds explicit shape/icon cues on unread/status indicators alongside D885 security marks) | `off` keeps default cues |

## 4. Implementation architecture

### 4.1 `kyubi-core` (Verus-verified decisions)

All new policy and resolution logic stays pure and verified inside
`kyubi-core` (D15):

1. **`theme_lookup` extension (component 156):** Add deterministic
   per-platform table precedence (`gnome -> linux -> base`,
   `kde -> linux -> base`, `windows -> base`, `macos -> base`) and
   `system(<role>, <fallback>)` resolution under
   `SystemColoursMode { Theme, Accent, Off }`, proving that every token
   always resolves to a concrete colour and D885 security marks remain
   untouchable.
2. **`see_through` extension (component 171):** Replace the 5-variant
   `Effect` enum with the explicit material enum (`Solid`, `Mica`,
   `MicaAlt`, `Acrylic`, `Vibrancy`, `LiquidGlass`, `Blur`, `Clear`),
   per-surface resolution (`window`, `sidebar`, `popup`), honest
   fallback `(Realised, Reason)` verdicts, and translucent-surface
   contrast proofs covering alpha surface fills and `Smoke` scrims.
3. **`appearance` extension (component 12):** Add Verus-verified
   tri-state resolvers (`resolve_tri_state(setting, os)`) for
   `reduce_transparency`, `reduce_motion`, `scrollbars`, and
   `differentiate_without_color`, plus clamped effective zoom
   `effective_zoom(user_zoom, os_text_scale_pct, follow_text_scale)`.
4. **`window_chrome` (new small core module):** Pure decision for
   resolved
   `(controls_placement, controls_style, header_merge, show_app_name)`
   given
   `(host_os, desktop_env, os_button_layout, decorations_mode, theme_is_platform, user_settings, single_unsplit_tab)`.
5. **`identity` extension:** Add `FocusBorder::TabOnly` alongside
   `FocusBorder::Dim`, proving that high contrast still guarantees a
   crisp focus frame on splits.

### 4.2 `kyubi-platform` and `kyubi` (OS probes and live observers)

All OS probes live in `crates/kyubi-platform/` (D35) and Linux portal
streams in `crates/kyubi/src/window_looks.rs`, adding
**zero new crates** to the root workspace (`windows`, `objc2-app-kit`,
and `ashpd` are already locked; only extra `windows` / `objc2-app-kit`
Cargo features are enabled if needed):

- **Windows (`crates/kyubi-platform/src/windows.rs`):**
  - Read `UISettings::GetColorValue` for all 7 accent shades (`Accent`,
    `AccentLight1..3`, `AccentDark1..3`), `AdvancedEffectsEnabled`,
    `AutoHideScrollBars`, and `TextScaleFactor`.
  - Read `SPI_GETCLIENTAREAANIMATION` for reduced motion.
  - When `SPI_GETHIGHCONTRAST` is active, read the 8 live `GetSysColor`
    values into `SystemPalette`.
  - Extend `draw_behind` with `Backdrop::MicaAlt`
    (`DWMSBT_TABBEDWINDOW`) and add
    `configure_popup_backdrop(hwnd, backdrop, dark)` setting
    `DWMWA_SYSTEMBACKDROP_TYPE`,
    `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND`, and
    `DwmExtendFrameIntoClientArea` for popup windows.
  - Detect `Segoe UI Variable Text` / `Segoe Fluent Icons` /
    `Cascadia Mono`.
- **macOS (`crates/kyubi-platform/src/macos.rs` — new module split out
  of `lib.rs`):**
  - Read `AppleAccentColor` (distinguishing Multicolor from explicit
    accent), `NSColor.controlAccentColor`,
    `selectedTextBackgroundColor`, and key semantic `NSColor`s in sRGB;
    `NSWorkspace` Reduce Transparency, Reduce Motion, Increase Contrast,
    Differentiate Without Color; `NSScroller` preferred style;
    `NSFont.systemFontOfSize` / `monospacedSystemFontOfSize`.
  - Observe `NSSystemColorsDidChangeNotification`,
    `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification`, and
    `NSPreferredScrollerStyleDidChangeNotification` live (following
    `gpui-native-look`'s clean channel pattern, never reentering GPUI
    from AppKit callbacks).
  - Add a runtime-checked helper (`supports_liquid_glass()` via
    `NSClassFromString("NSGlassEffectView")`, no macOS 26 SDK build
    requirement) to create `NSGlassEffectView` or `NSVisualEffectView`
    (`Sidebar` / `Menu` / `Popover` with `FollowsWindowActiveState`) for
    `gpui::NativeView`.
- **Linux / FreeBSD (`crates/kyubi/src/window_looks.rs`):**
  - Detect desktop environment (`XDG_CURRENT_DESKTOP` /
    `DESKTOP_SESSION` -> `gnome` | `kde` | `linux`).
  - Through `ashpd::desktop::settings::Settings`, read and subscribe to:
    `org.freedesktop.appearance` (`color-scheme`, `accent-color`,
    `contrast`, `reduced-motion`, `button-placement`); GNOME's
    `org.gnome.desktop.interface` (`font-name`, `monospace-font-name`,
    `text-scaling-factor`, `overlay-scrolling`, `enable-animations`) and
    `org.gnome.desktop.a11y.interface` (`high-contrast`); and KDE's
    `org.kde.kdeglobals.*` (`General`, `Colors:Window`, `View`,
    `Button`, `Header`, `Header][Inactive`, `Selection`, `Tooltip`) with
    `~/.config/kdeglobals` file fallback when the portal returns empty.

### 4.3 `kyubi-ui` (NativeView glass, Acrylic popups, chrome, and cards)

1. **macOS Liquid Glass / vibrancy sidebar (`gpui::NativeView`):** Host
   a lazily managed `SidebarMaterial` (`NativeView`) behind the left
   dock when `sidebar_effect` resolves to `LiquidGlass` or `Vibrancy`,
   dropping it immediately when Reduce Transparency is on or the window
   is fullscreen. Keep the main content pane opaque.
2. **Native popup windows for context menus and flyouts:**
   - **Wayland:** open `ContextMenu` / dropdowns in
     `WindowKind::AnchoredPopup(PopupOptions)` with
     `WindowBackgroundAppearance::Blurred` when `popup_effect` resolves
     to `Blur`.
   - **Windows 11:** prototype opening `ContextMenu` in
     `WindowKind::PopUp` (`focus: false`, `SW_SHOWNOACTIVATE`) styled
     with `DWMSBT_TRANSIENTWINDOW` (Acrylic) + `DWMWCP_ROUND` +
     `DwmExtendFrameIntoClientArea`, keeping keyboard dispatch on the
     parent window (as Arke's `popup.rs` does) and falling back cleanly
     to the existing in-window menu if popup creation fails, in headless
     tests, or when `popup_effect = "solid"`.
   - **macOS:** open popup `WindowKind::PopUp` hosting
     `NSGlassEffectView` or `NSVisualEffectMaterial::Menu` so menus
     refract/blur Kyubi's own content underneath (as PRISM UI's
     `overlay_host.rs` does).
   - Preserve every `kyubi.menu.*` accessibility ID, `Role::Menu`,
     keyboard navigation, and `kyubi-ctl` snapshot contract across both
     native popup and in-window paths.
3. **Window controls, tabs, and surfaces:**
   - Refactor `window_buttons.rs` to dispatch on resolved
     `ControlsStyle` (`Fluent`, `MacOs`, `Adwaita`, `Breeze`, `Theme`)
     and `ControlsPlacement`, subscribing to
     `window.on_button_layout_changed`.
   - Add `TabStyle` renderers in `chrome.rs` (including a clean GPUI
     `canvas` / `PathBuilder` helper for Fluent's outward-flared active
     tab feet).
   - Decouple `panel_borders`, `card_borders`, `sidebar_chrome`,
     `card_padding`, `nav_selection_style`, and `window_bar_divider`
     across `workspace.rs`, `chrome.rs`, `navigator_view.rs`, and
     `timeline_view.rs`.
   - Update `veil()` to draw the theme's `dim_scrim` token (Fluent Smoke
     in `fluent`, translucent dark veil by default instead of
     `surface.opacity(0.35)`) when `focus_border = "dim"`, and draw
     `modal_scrim` (Fluent `#4D000000` Smoke) behind dialogs.

### 4.4 Stock GPUI 0.3.0 vs. future upstream work

Everything in Sections 4.1–4.3 runs on **stock `gpui 0.3.0`** (keeping
D137 intact with zero GPUI fork). Three capabilities remain gated on
future upstream GPUI releases and should be tracked in
`docs/upstream.toml` if promoted:

1. Native `WindowKind::AnchoredPopup` on Windows and macOS (today
   Wayland-only in `gpui 0.3.0`).
2. In-window backdrop blur / refraction shaders (like Quill's
   `BackdropLens` dual-Kawase pass on D3D11/Metal/wgpu) so floating
   toolbars and in-window overlays can blur/refract scrolling messages
   without spawning child windows.
3. Runtime toggling of `TitlebarOptions::appears_transparent` on Windows
   (like Quill's `native_frame.rs`) so
   `appearance.window.frame = "system"` switches live on Windows without
   reopening the window.

## 5. Phased roadmap and verification

Each phase lands as coherent verified commits (Verus specs frozen first
per D71, audited per D89, checked on Linux/Windows/macOS CI):

- **Phase 1 — Accessibility wiring & OS preference foundation.** Wire
  live `reduce_motion` -> `App::set_reduce_motion` on all three OSes
  (fixing the production bug and recording it in `docs/bug-ledger.md`
  per D105); add `appearance.accessibility.*` tri-states
  (`reduce_transparency`, `reduce_motion`, `follow_text_scale`,
  `scrollbars`, `differentiate_without_color`); wire Windows
  `TextScaleFactor`, 7-step accent ramp, and 8 live Contrast Theme
  colours; wire macOS live notifications and semantic `NSColor`s; wire
  Linux portal `org.gnome.desktop.interface`,
  `org.gnome.desktop.a11y.interface`, and `org.kde.kdeglobals.*`
  (Flatpak-safe) + `on_button_layout_changed`; add `"system"` font
  keyword and fix `.AppleSystemUIFont` resolution.
- **Phase 2 — Theme schema, `ColourSpec`, `[platform.*]`, and explicit
  materials.** Extend `Colour` to `ColourSpec` (alpha literals +
  `system(<role>, <fallback>)` + `alpha()`/`mix()`); replace
  `appearance.window.system_accent` with `appearance.colours.system`;
  add `[platform.<target>]` tables and Verus-verified lookup; replace
  `WindowEffect` with explicit material names (`mica`, `mica-alt`,
  `acrylic`, `vibrancy`, `liquid-glass`, `blur`, `clear`, `solid`) with
  no pre-alpha legacy aliases; wire `DWMSBT_TABBEDWINDOW` (Mica Alt) on
  Windows and `gpui::NativeView` `NSGlassEffectView` /
  `NSVisualEffectView` sidebar on macOS.
- **Phase 3 — Native surfaces, borders, cards, tabs, Smoke, and window
  controls.** Decouple `panel_borders`, `card_borders`,
  `sidebar_chrome`, `card_padding`, `window_bar_divider`,
  `nav_selection_style`, and `focus_ring_style`; add `tab_style`
  (`fluent`, `macos`, `adwaita`, `breeze`), theme-driven `dim_scrim`
  (Fluent Smoke) for `focus_border = "dim"`,
  `focus_border = "tab-only"`, modal Smoke scrim, unified single-room
  `header_merge`, `controls_placement`, and `controls_style` (`fluent`
  46×32, `macos` traffic lights, `adwaita` 24 px circles, `breeze`,
  `theme`).
- **Phase 4 — Ship `fluent`, `macos`, `adwaita`, `breeze`, and
  platform-adaptive `system` themes.** Author all four standalone themes
  with light, dark, and high-contrast schemes, update
  `system/theme.toml` to dispatch via `[platform.*]`, update Theme
  Editor UI to edit `system(...)` tokens and show realised-material
  honesty diagnostics, and capture live screenshots on Windows 11,
  macOS, GNOME, and KDE CI / `on-ci.yml` for visual review in both
  single-room and split-pane layouts.
- **Phase 5 — Native Acrylic / Glass / Blurred popup windows.**
  Prototype and ship native popup windows (`AnchoredPopup` on Wayland,
  `PopUp` + Acrylic/`DWMWCP_ROUND` on Windows 11, `PopUp` +
  `NSGlassEffectView`/`NSVisualEffectView` on macOS) for context menus
  and dropdowns, verifying non-activating keyboard focus, screen
  readers, multi-monitor DPI placement, and `kyubi-ctl` parity.

## 6. Candidate open questions

Not yet assigned `Q`-numbers in
[open-questions.md](../open-questions.md):

1. **Default theme on first launch:** Keep Kyubi's Suzuri (`kyubi`) as
   the default theme and offer `system` prominently in onboarding /
   Settings, or default new installations to `system`?
2. **Windows Contrast Theme colour clamping:** When a Windows Contrast
   Theme is active and the theme binds `system(window)` /
   `system(text)`, should Kyubi preserve the user's exact Contrast Theme
   colours verbatim (matching WinUI 3, while still protecting D885
   security marks), or push them through Kyubi's 7:1 lightness adjuster
   if a custom Windows scheme happens to pick low-contrast colours?
3. **Unified single-room header (`header_merge`):** Should platform
   themes merge the room header into the top chrome by default when only
   one room is open (matching Fractal, NeoChat, and Relay), and where
   should Kyubi's global command-palette / switcher field live in that
   merged header (inline search icon, compact pill, or overlay trigger)?
4. **macOS controls override:** When a user on macOS explicitly sets
   `controls_placement = "right"` or picks a non-macOS `controls_style`
   (e.g. `fluent` or `iron-98`), should Kyubi hide AppKit's native
   traffic lights and draw custom controls, or keep native macOS traffic
   lights immutable on macOS?
5. **Mica vs. Mica Alt default in `fluent`:** Should `fluent` use `mica`
   when no tab bar is shown (like Windows Settings) and automatically
   step to `mica-alt` when tabs open (like File Explorer and Windows
   Terminal), or keep one static choice unless the user changes it?
6. **Popup window scope:** Should native Acrylic/glass popup windows
   apply only to context menus and dropdowns, or also to the command
   palette and quick switcher (which are larger centred modals that
   currently rely on `Root` focus trapping and Smoke scrims)?
7. **Server-side decorations (`frame = "system"`) on KDE/Linux:** Should
   the `breeze` theme default to `frame = "system"` on KDE Plasma
   (letting KWin draw the user's native Breeze/Klassy title bar) or stay
   integrated CSD with Breeze-styled buttons?
