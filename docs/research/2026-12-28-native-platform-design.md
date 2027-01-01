# Native platform design languages, GPUI capabilities, and Kyubi theming gaps

Researched on **2026-12-28** to inform
[plans/native-platform-looks.md](../plans/native-platform-looks.md).
Kyubi's own code was inspected at commit `93229cc9d` against pinned
crates.io `gpui 0.3.0` (with `gpui_platform_* 0.3.0`) and
`gpui-component 1.0.0`. Eight reference GPUI and desktop-UI projects
were inspected at the upstream commits listed in §3.1 and §5 on
2026-12-28 from their source trees and screenshots. External platform
guidelines and API specifications were read on 2026-12-28; every
versioned claim is dated and linked below.

## Contents

- [1. Platform design languages and native OS APIs](#1-platform-design-languages-and-native-os-apis)
  - [1.1 Windows 11 (Fluent 2 and WinUI 3)](#11-windows-11-fluent-2-and-winui-3)
  - [1.2 macOS (Tahoe 26, Golden Gate 27, and Sequoia fallback)](#12-macos-tahoe-26-golden-gate-27-and-sequoia-fallback)
  - [1.3 GNOME (GTK 4 and Libadwaita 1.8–1.9)](#13-gnome-gtk-4-and-libadwaita-1819)
  - [1.4 KDE Plasma 6 (Kirigami and Breeze) and portable Linux / Flatpak](#14-kde-plasma-6-kirigami-and-breeze-and-portable-linux--flatpak)
  - [1.5 Cross-platform accessibility API matrix](#15-cross-platform-accessibility-api-matrix)
- [2. Stock GPUI 0.3.0 capabilities and boundaries](#2-stock-gpui-030-capabilities-and-boundaries)
- [3. Reference apps and libraries](#3-reference-apps-and-libraries)
  - [3.1 Native-UI GPUI apps and libraries](#31-native-ui-gpui-apps-and-libraries)
  - [3.2 Native Matrix clients](#32-native-matrix-clients)
  - [3.3 Native-style tiling and split-pane applications](#33-native-style-tiling-and-split-pane-applications)
- [4. Audit of gaps in Kyubi today](#4-audit-of-gaps-in-kyubi-today)
- [5. Sources](#5-sources)

## 1. Platform design languages and native OS APIs

### 1.1 Windows 11 (Fluent 2 and WinUI 3)

Checked against Microsoft Learn's materials, Mica, title-bar, WinRT
`UISettings`, and Win32 `GetSysColor` documentation, Windows Settings
screenshots, and WinUI 3 XAML theme resources (`libwinui` Fluent 2
reference) on 2026-12-28.

- **Three material classes, each with one job.** Microsoft classifies
  materials into occluding base layers (**Mica**, **Mica Alt**,
  **Acrylic**) and transparent scrims (**Smoke**):
  - **Mica** (`DWMSBT_MAINWINDOW`, Windows 11 build 22000+, public
    `DWMWA_SYSTEMBACKDROP_TYPE` from build 22621 / 22H2): samples the
    desktop wallpaper once, applies a wide blur and theme tint
    (`#F3F3F3` at 0.5 in light, `#202020` at 0.8 in dark), and drops to
    `SolidBackgroundFillColorBase` when the window is inactive,
    transparency is off, battery saver is on, or a Contrast Theme is
    active. Used as the base layer of Windows Settings and
    single-document apps.
  - **Mica Alt** (`DWMSBT_TABBEDWINDOW`, build 22621+): stronger
    wallpaper tint with higher contrast between title/tab strip and
    content (`SolidBackgroundFillColorBaseAlt`: `#DADADA` light,
    `#0A0A0A` dark). Recommended for apps with tabbed title bars (File
    Explorer, Windows Terminal, Notepad).
  - **Acrylic** (`DWMSBT_TRANSIENTWINDOW` for background acrylic; in-app
    acrylic in WinUI): frosted Gaussian blur, luminosity blend, and
    noise (`#FCFCFC` / 0.85 luminosity light, `#2C2C2C` / 0.15 tint /
    0.96 luminosity dark). Reserved strictly for transient,
    light-dismiss surfaces: context menus, flyouts, dropdowns, and
    command popups.
  - **Smoke** (`SmokeFillColorDefault`, `#4D000000` — 30% black in
    **both** light and dark modes): dims underlying content behind modal
    dialogs to signal blocked interaction. Not mode-aware.
- **Layering over Mica (why Windows Settings feels airy).** In Windows
  Settings, the window bar, left navigation column, and outer canvas sit
  directly on pure Mica with zero opaque fill and no enclosing border.
  Content sits inside translucent elevated layers or cards:
  - Content layer over Mica: `LayerFillColorDefault` (`#80FFFFFF` 50%
    light, `#4C3A3A3A` 30% dark).
  - Commanding layer over Mica Alt: `LayerOnMicaBaseAltFillColorDefault`
    (`#B3FFFFFF` light, `#733A3A3A` dark).
  - Content cards (Settings rows, expanders):
    `CardBackgroundFillColorDefault` (`#B3FFFFFF` 70% light, `#0DFFFFFF`
    5% dark) paired with a barely visible translucent hairline
    `CardStrokeColorDefault` (`#0F000000` 6% black light, `#19000000`
    10% black dark — dark alpha even in dark mode!).
  - Generous spacing on a 4 epx grid (Settings cards have ~16 px inner
    padding, 4–8 px spacing between stacked cards, and wide open Mica
    margins).
- **Two-tier corner radii.** Fluent 2 uses `ControlCornerRadius = 4` epx
  for buttons, inputs, and list items, and `OverlayCornerRadius = 8` epx
  for window corners, content cards, navigation content containers,
  dialogs, and flyouts (`ToolTip` stays 4 epx). Touching edges flatten
  to 0.
- **Navigation and list selection.** `NavigationViewItem` (36 epx
  height) and `ListViewItem` (40 epx min height) stay transparent at
  rest (`SubtleFillColor*`), take a faint translucent wash on hover and
  selection (`SubtleFillColorSecondary`), and mark the selected row with
  a **`3 × 16` epx leading accent pill** (`radius 1.5`, inset 4 epx from
  the leading edge, shortening by 6 epx while pressed).
- **Native tabs (`TabView`).** Tabs sit on a `Mica Alt` strip above a
  hairline `TabViewBorderBrush`. The active tab uses 8 epx top corners,
  breaks through the bottom rule seamlessly into the content sheet
  (`SolidBackgroundFillColorTertiary`), and flares 4 epx outward at its
  bottom feet. Inactive tabs stay transparent on Mica Alt with short
  inset vertical separators (`margin 0,8,0,8`) that disappear next to
  the active and hovered tabs. No coloured top accent stripe is drawn.
- **Title bar and caption buttons.** Standard title bar height is 32 px
  (40–48 px when carrying a search box or tabs), blending into Mica with
  no harsh bottom divider. Caption buttons are **`46 × 32` px** flush
  with the top-right corner, using 10 px thin monoline glyphs from
  `Segoe Fluent Icons` / `Segoe MDL2 Assets` (`U+E921` minimize,
  `U+E922` maximize, `U+E923` restore, `U+E8BB` close). Close turns
  `#C42B1C` (pressed `#B7281C`) with a white glyph. Inactive windows dim
  title-bar text and caption glyphs. Returning `HTMAXBUTTON` on maximize
  enables Windows 11's native Snap Layouts flyout.
- **Typography.** `Segoe UI Variable` (optical sizes Small / Text /
  Display; falls back to `Segoe UI` on Windows 10) at 14 epx body / 20
  epx line height, 12 epx caption, SemiBold for emphasis; monospace is
  `Cascadia Mono` (or `Consolas`). OpenType tabular figures (`tnum`)
  keep timestamps and counts aligned.
- **System colour APIs beyond `Accent`.**
  - `Windows.UI.ViewManagement.UISettings::GetColorValue(UIColorType)`
    exposes **9 active values**: `Accent`, `AccentLight1`,
    `AccentLight2`, `AccentLight3`, `AccentDark1`, `AccentDark2`,
    `AccentDark3`, `Background`, and `Foreground` (`Complement` throws
    and is unsupported).
  - Win32 `GetSysColor` and `UISettings::UIElementColor(UIElementType)`
    expose **8 live colours** under Windows **Contrast Themes**
    (Aquatic, Desert, Dusk, Night Sky, and user-custom schemes):
    `COLOR_WINDOW`, `COLOR_WINDOWTEXT`, `COLOR_HOTLIGHT` (links),
    `COLOR_GRAYTEXT` (disabled), `COLOR_HIGHLIGHT`,
    `COLOR_HIGHLIGHTTEXT`, `COLOR_3DFACE` (`ButtonFace`), and
    `COLOR_BTNTEXT`. In normal light/dark mode these stay static legacy
    colours, so they should be bound only when `SPI_GETHIGHCONTRAST`
    reports `HCF_HIGHCONTRASTON` (matching WinUI 3's own `HighContrast`
    dictionary, which authors no hardcoded colours at all).
  - Focus visuals use a **two-layer outer ring**
    (`FocusStrokeColorOuter` and `FocusStrokeColorInner`) so keyboard
    focus reads on any fill.

### 1.2 macOS (Tahoe 26, Golden Gate 27, and Sequoia fallback)

Checked against Apple Human Interface Guidelines (Color, Materials,
Sidebars, Typography), WWDC25 sessions 310, 323, and 356, Apple's
`NSGlassEffectView` / `NSGlassEffectContainerView` API docs, and PRISM
UI / `gpui-native-look` observations on macOS 26–27 on 2026-12-28.

- **Liquid Glass is a native compositor material (macOS 26+).** AppKit
  provides `NSGlassEffectView` and `NSGlassEffectContainerView` (SwiftUI
  `.glassEffect()` and `GlassEffectContainer`). Unlike plain Gaussian
  blur, Liquid Glass refracts and lenses pixels from a region wider than
  the view, draws curvature-aware specular rim highlights, adapts
  foreground `NSAppearance` automatically between light and dark based
  on underlying brightness, and merges nearby glass shapes inside an
  `NSGlassEffectContainerView`.
  - **Architectural rule:** Apple restricts Liquid Glass to the
    **navigation and control layer** (sidebars, floating toolbar
    clusters, tab bars, popovers) floating over an opaque or standard
    content layer. Liquid Glass is *not* meant as a full-window flat
    backdrop behind message text.
  - **macOS 26 vs 27 nuance:** macOS 26 (Tahoe) introduced an inset
    floating glass sidebar concentric with the window corner; macOS 27
    (Golden Gate, WWDC26) also supports edge-to-edge glass sidebars and
    user-adjustable glass transparency. Older macOS (13–25) falls back
    cleanly to `NSVisualEffectView` with
    `NSVisualEffectMaterial::Sidebar` / `Titlebar` / `Menu` / `Popover`
    and `NSVisualEffectState::FollowsWindowActiveState` (so vibrancy
    drops flat when inactive).
- **Concentric geometry.** Apple aligns inner and outer radii around a
  shared centre (`inner_radius = outer_radius - padding`). Toolbar
  windows carry larger outer radii (~20–26 pt on macOS 26+; ~10–12 pt on
  Sequoia), cards ~10 pt, controls ~6 pt, and toolbar button clusters
  use capsule (`9999`) shapes.
- **Window chrome and traffic lights.** Native close/minimize/zoom
  traffic lights sit top-left (`~12–16` pt inset, centered vertically in
  a 38–52 pt unified toolbar). The sidebar toggle stands directly right
  of the traffic lights. Apple HIG explicitly advises against showing
  the application name as the window title; the active document or room
  name leads instead.
- **Tabs.** Native macOS tabs (`NSTabBar`, Safari, Finder, Ghostty) use
  equal-width or pill segments with subtle lifted active state (no top
  colour bar) and place the tab's close `×` button on the **left** edge
  on hover.
- **Typography.** System font is `SF Pro` (`NSFont.systemFontOfSize`,
  internal family `.AppleSystemUIFont`), 13 pt default body (16 pt line
  height), 11 pt secondary/callout, Semibold for emphasis, and `SF Mono`
  (`NSFont.monospacedSystemFontOfSize_weight`) for code. macOS has no
  Dynamic Type slider, so system font size stays fixed unless the app
  offers its own zoom.
- **System colour APIs (`NSColor`).** macOS exposes the richest standard
  OS colour API of all three platforms:
  - **Two separate user-chosen colours:** `NSColor.controlAccentColor`
    (System Settings -> Appearance -> Accent color; note that when
    `AppleAccentColor` is unset in `NSUserDefaults`, macOS is in
    "Multicolor" mode, where apps are encouraged to use their own brand
    accent!) and `NSColor.selectedTextBackgroundColor` (configured
    independently as "Highlight color").
  - **~35 dynamic semantic UI colours:** `windowBackgroundColor`,
    `controlBackgroundColor`, `underPageBackgroundColor`,
    `textBackgroundColor`, `labelColor`, `secondaryLabelColor`,
    `tertiaryLabelColor`, `quaternaryLabelColor`, `linkColor`,
    `placeholderTextColor`, `separatorColor`, `gridColor`,
    `keyboardFocusIndicatorColor`, `selectedContentBackgroundColor`,
    `unemphasizedSelectedContentBackgroundColor`, `findHighlightColor`,
    and more.
  - **12 adaptive system hues:** `systemRed` through `systemBrown` plus
    `systemGray`. All adapt dynamically to Light, Dark, and Increase
    Contrast, and post `NSSystemColorsDidChangeNotification`.

### 1.3 GNOME (GTK 4 and Libadwaita 1.8–1.9)

Checked against the GNOME Human Interface Guidelines, Libadwaita 1.9 CSS
variables reference, and Libadwaita 1.8 typography notes on 2026-12-28.

- **Flat tonal hierarchy, no default blur.** Libadwaita deliberately
  avoids window translucency and builds depth through clean tonal steps,
  subtle hairline borders, and soft card shadows:

| Role | Libadwaita variable | Light | Dark |
|---|---|---|---|
| Window canvas | `--window-bg-color` | `#fafafb` | `#222226` |
| Content / view | `--view-bg-color` | `#ffffff` | `#1d1d20` |
| Primary sidebar | `--sidebar-bg-color` | `#ebebed` | `#2e2e32` |
| Sidebar (unfocused) | `--sidebar-backdrop-color` | `#f2f2f4` | `#28282c` |
| Secondary sidebar | `--secondary-sidebar-bg-color` | `#f3f3f5` | `#28282c` |
| Cards / boxed lists | `--card-bg-color` | `#ffffff` | `rgb(255 255 255 / 8%)` |
| Header bar (raised) | `--headerbar-bg-color` | `#ffffff` | `#2e2e32` |
| Popovers | `--popover-bg-color` | `#ffffff` | `#36363a` |
| Dialogs | `--dialog-bg-color` | `#fafafb` | `#36363a` |
| Primary ink | `--window-fg-color` | `rgb(0 0 6 / 80%)` | `#ffffff` |
| Sidebar / card border | `--sidebar-border-color`, `--card-shade-color` | `rgb(0 0 6 / 7%)` | `rgb(0 0 6 / 36%)` |
| Control border | `--border-color` | `15%` of `currentColor` (`50%` high contrast) | `15%` (`50%` high contrast) |

- **Split-header layout (`AdwNavigationSplitView`).** A GNOME app splits
  cleanly into sidebar (`--sidebar-bg-color`) and content
  (`--view-bg-color` / `--window-bg-color`), each carrying its own 46–47
  px flat `AdwHeaderBar` directly above it with
  **no full-width top window bar sitting above the split** and no bottom
  border on the header bar until content scrolls underneath (undershoot
  shadow). Header-bar buttons are borderless icon buttons.
- **Generous rounding and boxed lists.** `--window-radius` is `15px` (0
  when maximized), cards and `.boxed-list` containers are `12px` with
  soft shadow and subtle `--card-shade-color` hairlines between rows (50
  px boxed-list row height), controls are `9px`, and pill buttons /
  sidebar active rows use generous rounding (`6–9px` or full capsule).
- **Window controls.** Circular **`24 × 24` px** buttons in a subtle
  translucent grey circle with crisp 2 px pixel-snapped symbolic glyphs
  and 6–8 px spacing. Placement and which buttons appear (GNOME defaults
  to close-only on the right, `:close`) come live from XDG Desktop
  Portal `org.freedesktop.appearance` `button-placement`.
- **Tabs (`AdwTabBar`).** Full-width stretching tabs (`flex-1`) in a
  compact bar beneath the header bar, right-side close button, flat
  clean active surface with subtle vertical dividers between inactive
  tabs, hidden when only one tab is open.
- **Typography.** GNOME 48+ replaced Cantarell with **`Adwaita Sans`**
  (based on Inter; 11 pt = ~14.7 px UI, 12 pt = 16 px `.document`
  reading text in Libadwaita 1.8+) and **`Adwaita Mono`**.
- **Accent and system colours.** GNOME exposes a quantized 9-colour enum
  (`AdwAccentColor`: blue `#3584e4`, teal `#2190a4`, green `#3a944a`,
  yellow `#c88800`, orange `#ed5b00`, red `#e62d42`, pink `#d56199`,
  purple `#9141ac`, slate `#6f8396`) through the portal's `accent-color`
  key, plus Oklab standalone foreground derivation (`min(l, 0.5)` light,
  `max(l, 0.85)` dark). User customisations outside Flatpak occasionally
  override `@define-color` rules in `~/.config/gtk-4.0/gtk.css` (`gds`
  parses these).

### 1.4 KDE Plasma 6 (Kirigami and Breeze) and portable Linux / Flatpak

Checked against KDE Human Interface Guidelines, `KColorScheme` KF6 API
docs, `KDE/breeze` `BreezeDark.colors`, and `xdg-desktop-portal` /
`xdg-desktop-portal-kde` source on 2026-12-28.

- **`KColorScheme` multi-role colour system.** KDE Plasma is the richest
  desktop for full user-authored system colour schemes. `kdeglobals`
  defines **seven colour sets** (`View`, `Window`, `Button`,
  `Selection`, `Tooltip`, `Complementary`, `Header` plus
  `Header][Inactive` and `[WM]`), each carrying 12 roles
  (`BackgroundNormal`, `BackgroundAlternate`, `ForegroundNormal`,
  `ForegroundInactive`, `ForegroundActive`, `ForegroundLink`,
  `ForegroundVisited`, `ForegroundPositive`, `ForegroundNeutral`,
  `ForegroundNegative`, `DecorationFocus`, `DecorationHover`).
  - Default Breeze Light: Window `#eff0f1`, View `#fcfcfc`, Button
    `#eff0f1`, Header `#dee0e2`, Text `#232629`, Muted `#7f8c8d`,
    Selection / Plasma Blue `#3daee9`.
  - Default Breeze Dark (`BreezeDark.colors`): Window `#202326`, View
    `#141618`, Button `#292c30`, Header `#292c30` (Inactive `#202326`),
    Text `#fcfcfc`, Muted `#a1a9b1`, Selection `#3daee9`.
- **Flatpak-safe access via portal (`org.kde.kdeglobals.*`)!** Verified
  in `gpui-native-look/core/src/preferences/linux/breeze.rs`:
  `xdg-desktop-portal-kde` republishes `org.kde.kdeglobals.General`,
  `Colors:Window`, `Colors:View`, `Colors:Button`, `Colors:Header`,
  `Colors:Header][Inactive`, `Colors:Selection`, and `Colors:Tooltip`
  over `org.freedesktop.portal.Settings`. That works inside Flatpak
  sandboxes without filesystem access, with `~/.config/kdeglobals` as a
  fallback when no portal runs.
- **Visual grammar of Breeze.** Consistent **`5 px` corner radius**
  across buttons, inputs, cards, and dialogs; crisp 1 px borders
  separating views and chrome (`Kirigami.Theme` frames); full-bleed
  accent-filled selection rows with white text (`Colors:Selection`);
  distinct shaded header area (`Colors:Header`) that shifts colour on
  inactive windows; Kirigami spacing units (`smallSpacing` 4 px,
  `mediumSpacing` 6 px, `largeSpacing` 8 px, `gridUnit` 18 px);
  `Noto Sans` UI font and `Hack` / `Noto Sans Mono` monospace font.
- **Window chrome and blur on KDE.** KDE users strongly expect either
  **server-side decorations (SSD)** drawn by KWin (matching their chosen
  Aurorae/Klassy/Breeze window decoration and accessibility border
  width) or, under CSD, right-aligned Breeze icon buttons whose close
  icon turns into a red-filled/inverted circle on hover. KWin offers
  native Wayland background blur via both
  `ext_background_effect_manager_v1` and legacy
  `org_kde_kwin_blur_manager`, which can blur translucent sidebars and
  Wayland `xdg_popup` menus.
- **Portable Linux / Flatpak baseline.** Standard
  `org.freedesktop.portal.Settings` (`org.freedesktop.appearance`,
  version 2) guarantees only five keys across desktop environments:
  `color-scheme` (`u`), `accent-color` (`(ddd)` sRGB), `contrast` (`u`),
  `reduced-motion` (`u`), and `button-placement` (`(asas)`). Backend
  coverage is uneven: e.g. `xdg-desktop-portal-kde` implements
  `color-scheme`, `accent-color`, and `reduced-motion`, while `contrast`
  has historically been missing on KDE backends, and some deployed GNOME
  portals return `NotFound` for `reduced-motion` while answering
  `org.gnome.desktop.interface.enable-animations`. Every key must be
  probed individually, treating `NotFound` as unknown rather than `0`.
  For non-GNOME, non-KDE desktops (Sway, Hyprland, Niri, COSMIC, XFCE),
  a portable baseline reads those five portal keys, checks Wayland blur
  globals or X11 `_NET_WM_CM_Sn`, and falls back cleanly to a neutral
  theme (`adwaita` or `kyubi`) with live accent and button placement.

### 1.5 Cross-platform accessibility API matrix

Checked against platform docs, `gpui 0.3.0`, `gpui-native-look`, and
Kyubi's source on 2026-12-28:

| Accessibility setting | Windows 10/11 | macOS | Linux (XDG Portal / DE) | Stock GPUI 0.3.0 | Kyubi today |
|---|---|---|---|---|---|
| Light / Dark mode | `UISettings` / DWM | `NSAppearance` | `org.freedesktop.appearance.color-scheme` | Live (`window.appearance()`) | Wired (`appearance.mode = "system"`) |
| High Contrast | `SPI_GETHIGHCONTRAST` + 8 live `GetSysColor` / `UIElementColor` | `NSWorkspace.accessibilityDisplayShouldIncreaseContrast` + dynamic `NSColor` | `org.freedesktop.appearance.contrast` + GNOME `org.gnome.desktop.a11y.interface.high-contrast` | None | Boolean only (`os_contrast`); ignores Windows' 8 live Contrast Theme colours and GNOME fallback |
| Reduced Transparency | `UISettings.AdvancedEffectsEnabled` / `EnableTransparency` | `NSWorkspace.accessibilityDisplayShouldReduceTransparency` | None standardised (desktop-specific) | None | Wired in `kyubi-platform`; no explicit user opt-in/opt-out tri-state |
| Reduced Motion | `SPI_GETCLIENTAREAANIMATION` | `NSWorkspace.accessibilityDisplayShouldReduceMotion` | `org.freedesktop.appearance.reduced-motion` + GNOME `enable-animations` + KDE `AnimationDurationFactor` | `App::reduce_motion` exists (`false` default) but **no platform sets it** | **Broken in production:** `wheel.rs` reads `cx.reduce_motion()`, but nothing ever calls `cx.set_reduce_motion(...)` outside tests |
| System Text Scale | `UISettings.TextScaleFactor` (100–225%) | Fixed 13 pt (no Dynamic Type on macOS) | `org.gnome.desktop.interface.text-scaling-factor` (portal) | `text_scale_factor()` on **Wayland only** (stubbed on X11; absent on Windows) | Unused (only `appearance.zoom`) |
| Scrollbar style | `UISettings.AutoHideScrollBars` | `NSScroller.preferredScrollerStyle` | GNOME `org.gnome.desktop.interface.overlay-scrolling` | None | Not queried |
| Differentiate without colour | None separate | `NSWorkspace.accessibilityDisplayShouldDifferentiateWithoutColor` | None standardised | None | Already upheld for security marks (D885) and avatars (`round_people`), not queried for secondary cues |
| Window button placement | Fixed right | Fixed left | `org.freedesktop.appearance.button-placement` | Live on Linux (`cx.button_layout()`, `on_button_layout_changed`) | Read on Linux; `on_button_layout_changed` unobserved; no user override |

## 2. Stock GPUI 0.3.0 capabilities and boundaries

Verified directly in the pinned registry sources of `gpui 0.3.0`,
`gpui_platform_windows 0.3.0`, `gpui_platform_macos 0.3.0`, and
`gpui_platform_linux 0.3.0` on 2026-12-28:

1. **`gpui::NativeView` exists in stock `gpui 0.3.0`**
   (`gpui-0.3.0/src/window/native_view.rs`). It embeds a platform native
   view pointer directly in GPUI's layout and syncs bounds.
   `gpui-native-look/chrome/src/macos/sidebar.rs` proves this attaches a
   real macOS 26+ `NSGlassEffectView` (Liquid Glass) or older macOS
   `NSVisualEffectView` (`NSVisualEffectMaterial::Sidebar`,
   `FollowsWindowActiveState`) behind a GPUI sidebar with
   **zero GPUI fork or patch**.
2. **`WindowBackgroundAppearance::MicaAltBackdrop` exists in stock
   `gpui 0.3.0`** (`gpui-0.3.0/src/platform.rs:3145`,
   `gpui_platform_windows-0.3.0/src/window.rs:958`,
   `DWMSBT_TABBEDWINDOW`). Kyubi currently ignores it and sets only
   `DWMSBT_MAINWINDOW` or `DWMSBT_TRANSIENTWINDOW`.
3. **Native popup windows:**
   - `WindowKind::AnchoredPopup(PopupOptions)` is implemented on
     **Wayland** (`xdg_popup`, with compositor blur support via
     `ext_background_effect_surface_v1` / `org_kde_kwin_blur`), and
     returns `PopupNotSupportedError` on Windows, macOS, and X11.
   - `WindowKind::PopUp` IS implemented on **Windows**
     (`WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP`,
     `WINDOW_STYLE(0)`, `focus: false` -> `SW_SHOWNOACTIVATE`),
     **macOS**, and **X11** (`override_redirect`). A Windows popup
     `HWND` can receive `DWMSBT_TRANSIENTWINDOW` (native Acrylic) +
     `DwmExtendFrameIntoClientArea` + `DWMWCP_ROUND` (8 px native
     corners and shadow), and a macOS popup window can host
     `NSGlassEffectView` or `NSVisualEffectMaterial::Menu`, allowing
     context menus and popovers to refract/blur Kyubi's own window and
     extend past the window edge.
4. **Windows Snap Layouts work via `WindowControlArea::Max`.**
   `gpui_platform_windows-0.3.0/src/events.rs:994` maps
   `WindowControlArea::Max` to `HTMAXBUTTON`, enabling Windows 11's
   native Snap Layouts flyout on hover.
5. **macOS `BlurredView` hardcodes one material and state.**
   `gpui_platform_macos-0.3.0/src/window.rs:4294-4297` fixes
   `WindowBackgroundAppearance::Blurred` to
   `NSVisualEffectMaterial::UnderWindowBackground` and
   `NSVisualEffectState::Active` (not `FollowsWindowActiveState`). Using
   `gpui::NativeView` for the sidebar avoids both limitations and lets
   the content region remain opaque (preserving subpixel rendering where
   the root window can stay opaque, or giving proper sidebar material).
6. **macOS traffic light positioning is dynamic**
   (`TitlebarOptions::traffic_light_position` and
   `set_traffic_light_position`), whereas hiding native traffic lights
   (only needed if a macOS user explicitly opts into right-side or
   custom-styled controls) requires calling AppKit's
   `standardWindowButton(_:).setHidden(true)` via
   `RawWindowHandle::AppKit`.
7. **In-window backdrop blur and refraction do not exist in stock
   `gpui 0.3.0`.** Floating elements rendered *inside* the main GPUI
   window cannot blur or refract Kyubi's own scrolling content behind
   them. Two proven paths exist: (a) native child popup windows for
   menus/popovers/palettes (works on stock `gpui 0.3.0`, proven by
   `arke` and `prism-ui`), and (b) a future GPUI renderer primitive like
   `quill`'s `BackdropLens` dual-Kawase mip-atlas shader on
   D3D11/Metal/wgpu (requires upstream GPUI adoption or a fork, which
   Kyubi avoids under D137).
8. **Subpixel text and transparent windows.** `gpui 0.3.0` disables
   subpixel antialiasing for any non-opaque window
   (`should_use_subpixel_rendering`, recorded in D884).

## 3. Reference apps and libraries

### 3.1 Native-UI GPUI apps and libraries

All eight projects below were inspected from upstream source and
screenshots on 2026-12-28 at the commits noted:

| Project | Licence | Target OS / focus | Key takeaways for Kyubi |
|---|---|---|---|
| **gpui-native-look** (`a6d077e`) | MIT OR Apache-2.0 | Windows, macOS, GNOME, KDE on **stock `gpui 0.3.0`** | Proves all four platform design languages can be drawn convincingly on stock `gpui 0.3.0` (`metrics.rs`, `presets.rs`). Demonstrates `gpui::NativeView` `NSGlassEffectView` / `NSVisualEffectView` sidebar on macOS, `org.kde.kdeglobals.*` portal queries on KDE (Flatpak-safe!), Windows `GetSysColor` contrast themes, `46 × 32` `Segoe Fluent Icons` caption buttons, and 24 px pixel-snapped Adwaita circular window controls. |
| **Argus** (`8224a9a`) | AGPL-3.0-or-later | Windows 11 Task Manager | Pure Mica across the whole window chrome, airy white/translucent content cards with barely visible hairline strokes, borderless unified title bar, `46 × 32` Fluent caption buttons (`caption.rs`), and full 7-step Windows `UISettings` accent ramp (`argus-core/src/theme.rs`). |
| **Arke** (`00edfa5`) | AGPL-3.0-only (+§7) | Windows 11 File Explorer (+ Linux beta) | Benchmark for **native Windows 11 split views** (`split-view.webp`): pure Mica/Mica Alt chrome, rounded elevated content sheets (`paper_gap`, `r_paper`, `list_inset`), zero box borders on the sidebar, muted unfocused-pane tab vs bright active-pane tab, `Segoe UI Variable Text` + `tnum` tabular figures, system `TextScaleFactor` support, and non-activating popup windows (`popup.rs`) so context menus extend past window edges with real shadows. |
| **PRISM UI** (`7d40167`) | MIT OR Apache-2.0 | macOS 26/27 Liquid Glass design system | Real `NSGlassEffectView` floating sidebar and native child overlay windows (`overlay_host.rs`). Introduces a clean honesty architecture (`Material` + `SurfaceRole` + `Placement` -> `Strategy` + `Reason`) that never labels emulated translucency as native glass. |
| **Quiet.md** (`14f8803`) | MIT | macOS-first notes app | Clean macOS translucent vibrant sidebar paired with a solid full-bleed content plane (`readme-home.webp`), automatic opaque fallback in fullscreen (`theme.rs`), and OKLab lightness mirroring + contrast lifting. |
| **rustyfiles** (`44cfca8`) | MIT | Windows Fluent + macOS Liquid Glass file manager | Dual-pane Fluent explorer; its `rf-glass` crate implements behind-window refraction on Windows 11 via DirectComposition + Windows.Graphics.Capture (24H2) / DXGI Desktop Duplication + `WDA_EXCLUDEFROMCAPTURE`. Its own docs confirm why screen-capture glass is unsuitable for Kyubi: capture permission/border friction, `WDA_EXCLUDEFROMCAPTURE` hiding the app from normal screenshots, and continuous GPU/battery overhead. |
| **Quill** (`31b4e45`) | MIT | Cross-platform GPUI Telegram client | Closest app-category peer (chat client on `gpui 0.3.0`). Demonstrates `BackdropLens` (dual-Kawase mip-atlas in-window glass shader on D3D11/Metal/wgpu in its GPUI fork) and runtime Windows native-frame switching (`native_frame.rs`). |
| **GDS** (`d8e24b9`) | Apache-2.0 | Wayland Linux suite (now `zgui`) | Clean pure-Rust `kdeglobals` reader (`kde.rs`), `gtk-3.0` / `gtk-4.0` CSS `@define-color` evaluator (`gnome.rs`), and per-region Wayland translucency controls. |

The four screenshots below are reproduced unmodified from
`gpui-native-look` (`a6d077e`, `MIT OR Apache-2.0`, Copyright 2025 Alex
Sørlie), illustrating all four target platform looks rendered by stock
`gpui 0.3.0` from one shared component model:

- **Windows 11 (Fluent 2):** 4 px control radius, 3 × 16 px leading
  accent pill in sidebar, Segoe UI Variable, 46 × 32 caption buttons.
  ![Windows 11 Fluent look in GPUI](assets/2026-12-28-native-platform-design/gpui-native-look-windows.png)
- **macOS:** 6 px control radius, 10 px cards, compact 24 px controls,
  muted pill sidebar selection, SF Pro typography.
  ![macOS look in GPUI](assets/2026-12-28-native-platform-design/gpui-native-look-macos.png)
- **GNOME (Libadwaita):** 9 px control radius, 12 px elevated boxed
  cards, `#ebebed` sidebar against `#fafafb` canvas, full-pill
  selection, Adwaita Sans.
  ![GNOME Adwaita look in GPUI](assets/2026-12-28-native-platform-design/gpui-native-look-gnome.png)
- **KDE Plasma (Breeze):** 5 px uniform radius, crisp 1 px framed
  containers, shaded header bar, full-width Plasma Blue selection row,
  Noto Sans.
  ![KDE Breeze look in GPUI](assets/2026-12-28-native-platform-design/gpui-native-look-kde.png)

Additional reference screenshots inspected (linked rather than copied
because of AGPL-3.0 §7, CC-BY-SA, proprietary, or embedded third-party
artwork terms):

- [Windows Settings](https://support.microsoft.com/en-us/windows/experience/exploring-windows-settings)
  and
  [Windows Materials](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/materials)
  (pure Mica canvas + card rows + Mica Alt tabbed header)
- [Argus light screenshot](https://github.com/Ray-lea/Argus/blob/main/docs/images/screenshot-en-light.png)
- [Arke hero and context menu](https://github.com/Koimsurai/Arke/blob/main/.github/assets/hero.webp)
  and
  [Arke split view](https://github.com/Koimsurai/Arke/blob/main/.github/assets/split-view.webp)
- [PRISM UI Liquid Glass dashboard](https://github.com/luisfarfan/prism-ui/blob/main/docs/evidence/gallery-dashboard-liquid-glass-light.png)
  (real `NSGlassEffectView` sidebar on macOS 27.2.1)
- [Quiet.md home view](https://github.com/s1dashu/quiet-md/blob/main/docs/images/readme-home.webp)
- [GDS Files overview](https://github.com/GanDesktop/gds/blob/main/bin/files/docs/assets/overview.png)

### 3.2 Native Matrix clients

- **Fractal** (GNOME, GTK 4 + Libadwaita + `matrix-sdk`, v14.4 /
  15.beta.1 as of Dec 2026;
  [repo](https://gitlab.gnome.org/World/fractal)): Uses
  `AdwNavigationSplitView` — a flat `#ebebed` / `#2e2e32` room sidebar
  with its own header bar on the left, separated by a 1 px
  `--sidebar-border-color` hairline from the `#ffffff` / `#1d1d20` room
  timeline on the right, whose header bar carries the room name, topic,
  and info button directly at the top of the window (no global title bar
  above it, no bottom status bar). Uses Libadwaita 1.8's `.document`
  font class (`Adwaita Sans` 12 pt with generous line height) for
  readable messages and boxed-list cards for room details and settings.
- **NeoChat** (KDE, Kirigami + Breeze + libQuotient;
  [apps.kde.org](https://apps.kde.org/neochat/),
  [repo](https://invent.kde.org/network/neochat)): Uses
  `Kirigami.ApplicationWindow` with a narrow `SpaceDrawer` rail, a
  `RoomListPage` sidebar, a `RoomPage` timeline with optional message
  bubbles and a collapsible right `RoomInformation` drawer — almost
  identical in spatial topology to Kyubi's default single-room layout!
  Inherits every colour from `KColorScheme` (`Colors:Window` for
  sidebars/chrome, `Colors:View` for timelines, `Colors:Selection` for
  active room, `Colors:Header` for headers) and supports optional KWin
  background blur.
- **Relay** (macOS, SwiftUI + `MatrixKit`;
  [subpop/Relay](https://github.com/subpop/Relay),
  [screenshot](https://github.com/subpop/Relay/blob/main/docs/Screenshot.png)):
  First-class macOS `NavigationSplitView` layout: translucent sidebar
  with room avatars and unread pills, unified macOS toolbar with traffic
  lights top-left and zero global bottom bar, spacious grouped message
  timeline with overlapping reply bubbles and standalone link-preview
  cards.

**Key takeaway for Kyubi:** In its default single-room layout (left
navigator dock + single centre timeline + optional right inspector dock,
with tab bar hidden by D200), Kyubi ALREADY shares the exact
three-column topology of Fractal, NeoChat, and Relay. What makes Kyubi
look "un-native" today is not its panel topology — it is the extra
global window-bar + status-bar framing, opaque borders, tight horizontal
spacing, non-native window buttons, and lack of platform
material/colour/type tokens.

### 3.3 Native-style tiling and split-pane applications

How native apps keep single-pane mode familiar while keeping splits
visually coherent within their platform's design language:

| App | Platform | Single-pane chrome | Multi-tab / Split-pane treatment | Focus indicator when split |
|---|---|---|---|---|
| **Arke** | Windows 11 (Fluent) | Pure Mica sidebar + single rounded elevated content sheet (`r_paper = 8`), no tab bar when sidebar tabs are used | Two rounded elevated content sheets separated by a `4–8 px` Mica gutter; each pane gets its own Mica Alt tab strip above its sheet | **Muted inactive tab** blends into Mica while focused pane's tab is crisp white/bright; zero loud outer box borders |
| **Windows Terminal** | Windows 11 (Fluent) | `Mica Alt` title bar with merged WinUI `TabView` (flared active tab, inset inactive dividers) | `1–2 px` crisp splitter between panes inside a tab | Thin focused-pane accent border + optional `unfocusedAppearance` subtle dimming/opacity |
| **Ghostty** | macOS | Unified native titlebar/toolbar, no tab bar with 1 tab | Native macOS tab bar; `1 px` visible split divider with `6 px` invisible drag hitbox (`SplitView.swift`) | `unfocused-split-opacity` dark scrim (`unfocusedOverlayNSColor`) over inactive panes; no loud coloured frame |
| **GNOME Builder (`libpanel`)** | GNOME (Libadwaita) | Flat `AdwHeaderBar`, sidebar + editor canvas | `PanelFrame` panes divided by `1 px` `--sidebar-border-color`, `AdwTabBar`-style full-width tabs per frame | Subtle brighter active tab / header title weight; calm flat aesthetic with zero neon outlines |
| **KDE Konsole & Dolphin** | KDE (Breeze) | Tab bar hidden with 1 tab (`ShowTabBarWhenNeeded`), SSD titlebar | `1 px` Breeze splitter; Konsole split header hidden when single pane | Subtle darkening/tinting of inactive pane (Dolphin dims inactive view background; Konsole darkens inactive split + optional active border) |

**Common pattern across all five:**

1. **Progressive disclosure:** Hide tab bars and split focus cues
   completely when there is only one pane and one tab (Kyubi already
   does this in `has_tab_bar` and `focus_frame`).
2. **Quiet focus cues in splits:** Native apps avoid wrapping an entire
   chat/document pane in a bright coloured border by default. They
   distinguish the focused split through
   **active vs. muted tab / header surface**,
   **subtle dark scrim (`Smoke` / inactive darkening)**, or a
   **hairline accent rule** — reserving high-contrast solid outlines for
   accessibility contrast modes (and keeping Kyubi's account/room
   identity clear in the header and optional frame for multi-account
   safety per D11/D141).

## 4. Audit of gaps in Kyubi today

Inspected directly in `crates/kyubi-settings`, `crates/kyubi-core`,
`crates/kyubi-platform`, `crates/kyubi-ui`, and `crates/kyubi` on
2026-12-28:

1. **Theme file & colour grammar (`crates/kyubi-settings/src/theme.rs`,
   `colour.rs`, `parts.rs`):**
   - No `[platform.windows]` / `[platform.macos]` / `[platform.gnome]` /
     `[platform.kde]` / `[platform.linux]` tables, so a single `System`
     theme cannot vary shape, fonts, window chrome, or materials per OS.
   - `Colour` (`colour.rs`) accepts only opaque `#rrggbb`, `#rgb`, and
     `oklch(...)`. Themes cannot express translucent hairlines
     (`CardStrokeColorDefault` 6% black, Adwaita 15% border) or
     translucent surfaces (`LayerFillColorDefault` 50% white, Fluent
     `Smoke` 30% black).
   - No system colour keyword syntax (`system(accent)`,
     `system(highlight)`, `system(window)`, etc.); instead a
     side-channel boolean `appearance.window.system_accent` in
     `[window]` hardcodes overwriting only `accent`, `focus_ring`, and
     `link`.
2. **Backdrop materials & popups
   (`crates/kyubi-platform/src/windows.rs`, `lib.rs`,
   `crates/kyubi-ui/src/theme/window.rs`,
   `crates/kyubi-ui/src/workspace/context_menu.rs`):**
   - `WindowEffect` (`solid`, `wallpaper`, `blur`, `glass`, `clear`)
     cannot distinguish **Mica** (`DWMSBT_MAINWINDOW`) from **Mica Alt**
     (`DWMSBT_TABBEDWINDOW`, already in GPUI 0.3.0!), nor request
     **Acrylic** for menus/popovers or **Smoke** for modal scrims.
   - `glass` maps to flat `Blurred` everywhere; stock GPUI 0.3.0's
     `NativeView` is not used on macOS for `NSGlassEffectView` /
     `NSVisualEffectMaterial::Sidebar`.
   - Context menus, dropdowns, and popovers render as in-window `div`s
     under `Root`, where GPUI cannot blur Kyubi's own content and the
     menu is clipped to the main window. Neither Wayland's
     `WindowKind::AnchoredPopup` nor Windows/macOS `WindowKind::PopUp`
     is used yet.
3. **Borders, cards, gaps, and density
   (`crates/kyubi-ui/src/workspace.rs:3444-3506`, `chrome.rs:1370`,
   `timeline_view.rs:1978-2025`, `theme/shape.rs`):**
   - When `gaps > 0`, `group_frame` unconditionally returns `t.divider`
     and `render_group_itself` draws `.border(OUTLINE)` on every panel —
     including the navigator and a lone centre panel — contradicting
     Windows 11's borderless Mica sidebar and elevated content card
     model.
   - When `message_cards = true`, `timeline_view.rs:2015-2024`
     unconditionally draws `.border(OUTLINE).border_color(t.divider)`
     around every message card; there is no `none` or translucent
     hairline option.
   - `appearance.shape.spacing` scales only vertical padding (`spaced()`
     / `row_height()`). Horizontal padding (`px(scaled(10.))`), card
     inner padding, and outer window margins stay tightly fixed.
   - No toggle to remove the window bar's bottom divider or style the
     navigator selection as a Windows 3 × 16 px leading accent pill vs.
     a GNOME/macOS rounded pill vs. a KDE full-width accent bar.
4. **Tabs, headers, and split focus
   (`crates/kyubi-ui/src/workspace/chrome.rs:95-1416`):**
   - Tabs have one hardcoded visual treatment: flat 32 px strip with
     `border_r(OUTLINE)` vertical separators, a full bottom divider, and
     a 2 px top accent bar. No Fluent `TabView`, macOS
     capsule/left-close, Adwaita full-width, or Breeze tab style.
   - Single-room mode still stacks a 36 px global window bar above the
     room header (and a bottom status bar by default), unlike Fractal,
     NeoChat, Relay, and Windows Settings.
   - `focus_border = "dim"` applies `self.tokens.surface.opacity(0.35)`
     — a 35% *white* wash in light mode that washes out text instead of
     a Fluent **Smoke** (`#000000` alpha) dark scrim. Modal dialogs also
     lack a Smoke scrim option.
5. **Window controls and chrome
   (`crates/kyubi-ui/src/workspace/window_buttons.rs`, `chrome.rs`):**
   - Windows buttons are 34 px wide (native Fluent is `46 × 32` px with
     10 px `Segoe Fluent Icons` glyphs and `#C42B1C` close hover,
     dimming when inactive).
   - Linux buttons reuse the same rectangular 34 px style instead of
     Adwaita's 24 px circular buttons or Breeze's circular-hover icons;
     `on_button_layout_changed` is never subscribed.
   - No user setting to override button placement (`system` / `left` /
     `right` / `none`) or button style (`auto` / `system` / `theme` /
     `fluent` / `macos` / `adwaita` / `breeze`), nor to opt into
     server-side window frames on KDE/Linux.
6. **System fonts and accessibility wiring
   (`crates/kyubi-ui/src/theme/fonts.rs`, `workspace/wheel.rs`,
   `crates/kyubi-platform/src/windows.rs`, `lib.rs`,
   `crates/kyubi/src/window_looks.rs`):**
   - `AppearanceFonts::default()` hardcodes `Source Sans 3` /
     `Source Code Pro`; there is no `"system"` font keyword, and
     `fonts.rs:146` strips `.`-prefixed names (excluding macOS's
     `.AppleSystemUIFont`).
   - **Live bug:** `App::reduce_motion` is never set from any OS
     (`wheel.rs:244` reads `cx.reduce_motion()`, which stays `false` in
     production), and `smooth_scrolling: bool` offers no way to opt out
     of OS reduced motion once wired.
   - System text scaling (`UISettings::TextScaleFactor` on Windows,
     `text-scaling-factor` on Linux) is ignored.
   - Windows' 8 live Contrast Theme colours (`GetSysColor`), 6 derived
     accent shades (`AccentLight1..3`, `AccentDark1..3`), macOS's
     separate `selectedTextBackgroundColor` + semantic `NSColor`s, and
     KDE's Flatpak-safe `org.kde.kdeglobals.*` portal colours are
     unread.

## 5. Sources

All external pages and local repositories read on **2026-12-28**:

- **Windows 11 / Fluent 2:**
  - [Materials used in Windows apps](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/materials)
  - [Mica material](https://learn.microsoft.com/en-us/windows/apps/design/style/mica)
  - [Windows app title bar](https://learn.microsoft.com/en-us/windows/apps/design/basics/titlebar-design)
  - [Exploring Windows Settings](https://support.microsoft.com/en-us/windows/experience/exploring-windows-settings)
  - [`UIColorType` enum](https://learn.microsoft.com/en-us/uwp/api/windows.ui.viewmanagement.uicolortype?view=winrt-28000)
    and
    [`GetSysColor`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getsyscolor)
  - [Fluent 2 WinUI token reference (libwinui)](https://libwinui.com/background/themes/fluent2/)
  - [Windows Terminal panes](https://github.com/microsoft/terminal/blob/main/src/cascadia/TerminalApp/Pane.cpp)
- **macOS (Tahoe 26 / Golden Gate 27 / Sequoia):**
  - [Adopting Liquid Glass](https://developer.apple.com/documentation/technologyoverviews/adopting-liquid-glass)
  - [Apple HIG: Materials](https://developer.apple.com/design/human-interface-guidelines/materials),
    [Color](https://developer.apple.com/design/human-interface-guidelines/color),
    [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars)
  - [WWDC25 Session 310: Build an AppKit app with the new design](https://developer.apple.com/videos/play/wwdc2025/310/)
  - [`NSGlassEffectContainerView`](https://developer.apple.com/documentation/appkit/nsglasseffectcontainerview),
    [`NSColor.controlAccentColor`](https://developer.apple.com/documentation/appkit/nscolor/controlaccentcolor)
  - [Ghostty `SplitView.swift`](https://github.com/ghostty-org/ghostty/blob/main/macos/Sources/Features/Splits/SplitView.swift)
  - [Relay native macOS Matrix client](https://github.com/subpop/Relay)
- **GNOME (GTK 4 / Libadwaita):**
  - [GNOME HIG: Header Bars](https://developer.gnome.org/hig/patterns/containers/header-bars.html),
    [Sidebars](https://developer.gnome.org/hig/patterns/nav/sidebars.html),
    [UI Styling](https://developer.gnome.org/hig/guidelines/ui-styling.html)
  - [Libadwaita 1.9 CSS Variables](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/1.9/css-variables.html)
    and
    [Adaptive Layouts](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/adaptive-layouts.html)
  - [Libadwaita 1.8 typography notes](https://nyaa.place/blog/libadwaita-1-8/)
  - [Fractal Matrix client](https://gitlab.gnome.org/World/fractal)
- **KDE Plasma 6 (Kirigami / Breeze) and XDG Portal:**
  - [KDE HIG: Layout and Navigation](https://develop.kde.org/hig/layout_and_nav/),
    [Displaying Content](https://develop.kde.org/hig/displaying_content/),
    [Kirigami Colors](https://develop.kde.org/docs/getting-started/kirigami/style-colors/)
  - [`KColorScheme` API](https://api.kde.org/kcolorscheme.html) and
    [`BreezeDark.colors`](https://raw.githubusercontent.com/KDE/breeze/master/colors/BreezeDark.colors)
  - [XDG Desktop Portal Settings interface](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html)
    and
    [`xdg-desktop-portal-kde` settings.cpp](https://github.com/KDE/xdg-desktop-portal-kde/blob/master/src/settings.cpp)
  - [NeoChat Matrix client](https://apps.kde.org/neochat/) and
    [Konsole `konsole.kcfg`](https://lxr.kde.org/source/utilities/konsole/src/settings/konsole.kcfg)
- **Pinned GPUI and reference repositories:**
  - Stock `gpui 0.3.0`, `gpui_platform_windows 0.3.0`,
    `gpui_platform_macos 0.3.0`, `gpui_platform_linux 0.3.0` (Cargo
    registry)
  - Upstream reference repositories inspected on 2026-12-28:
    [Argus](https://github.com/Ray-lea/Argus) (`8224a9a`),
    [Arke](https://github.com/Koimsurai/Arke) (`00edfa5`),
    [Quiet.md](https://github.com/s1dashu/quiet-md) (`14f8803`),
    [rustyfiles](https://github.com/gelenmedya/rustyfiles) (`44cfca8`),
    [Quill](https://github.com/shinycake/quill) (`31b4e45`),
    [GDS](https://github.com/GanDesktop/gds) (`d8e24b9`),
    [gpui-native-look](https://tangled.org/alex.sorlie.io/gpui-native-look)
    (`a6d077e`), and [PRISM UI](https://github.com/luisfarfan/prism-ui)
    (`7d40167`)
