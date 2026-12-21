# Plan: runtime declarative theming in GPUI

Status: **proposed** (researched 2026-12-08). No code depends on this
plan yet. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## Problem and goals

Kyubi's current theme specification
([ui-and-keyboard.md](../ui-and-keyboard.md#theme-files-and-tokens))
defines ~34 semantic colour tokens, and `crates/kyubi-ui/src/theme.rs`
still holds 11 placeholder colours. The user wants runtime theming that
goes well beyond swapping a colour palette:

- Control **widget geometry and surface style**: rounded vs squared vs
  folder vs pill tabs, flat vs faux-3D bevelled buttons and panels, drop
  shadows, gradients, hairline vs chunky borders, compact IRC vs
  spacious card/bubble timelines, panel gaps vs flush dividers.
- Load safely **at runtime** from plain declarative files (TOML, JSONC
  or YAML — matching R7's three equal formats,
  [D9, D40](../architecture.md#decision-records)), with hot reload and
  JSON Schema validation.
- Require **no compilation**, execute **no code or shaders**, and never
  compromise Kyubi's security, privacy or multi-account identity cues.

## Research findings: what GPUI 0.3.14 can actually paint

Unlike Tauri/HTML, GPUI has no runtime CSS stylesheet engine or DOM
cascade — every `div()` style is assembled in Rust from typed structs.
However, inspecting the **locked registry sources** (`gpui-pre` 0.3.14,
`gpui-pre-wgpu` 0.3.14, `gpui-pre-windows` 0.3.14, `gpui-component`
0.11.0) on **2026-12-08** shows that GPUI natively supports almost every
visual primitive needed for flat, glass-tinted, material, *and* classic
faux-3D bevelled UIs:

| Primitive | Available in locked `gpui-pre` 0.3.14? | Exact source |
|---|---|---|
| Per-corner radii (`[tl, tr, br, bl]`) | **Yes** (`corner_radii: Corners<AbsoluteLength>`) | `gpui-pre-0.3.14/src/style.rs:289` |
| Per-side border widths (`[top, right, bottom, left]`) | **Yes** (`border_widths: Edges<AbsoluteLength>`) | `gpui-pre-0.3.14/src/style.rs:251` |
| Border style (`Solid` / `Dashed`) | **Yes** (`border_style: BorderStyle`) | `gpui-pre-0.3.14/src/style.rs:285` |
| Solid fills & 2-stop linear gradients | **Yes** (`Background::Solid`, `LinearGradient` with angle + 2 `LinearColorStop`s, `PatternSlash`, `Checkerboard`) | `gpui-pre-0.3.14/src/color.rs:779` |
| CSS-like `linear-gradient(...)` parser | **Yes**, already in `gpui-component` (`try_parse_background`) | `gpui-component-0.11.0/src/theme/color.rs:765` |
| Outer drop shadows (`Vec<BoxShadow>`) | **Yes** (offset, blur, spread, colour) | `gpui-pre-0.3.14/src/style.rs:349` |
| **Inset shadows (`inset: true`)** | **Yes — rendered in WGSL and HLSL GPU shaders!** | `gpui-pre-0.3.14/src/window.rs:5033`; `gpui-pre-wgpu-0.3.14/src/shaders.wgsl:1123`; `gpui-pre-windows-0.3.14/src/shaders.hlsl:996` |
| `StyleRefinement` serde / schema | **Yes** (`#[derive(Refineable)]`) | `gpui-pre-0.3.14/src/style.rs` |
| `opacity` | **Yes** | `gpui-pre-0.3.14/src/style.rs:302` |
| **Per-side border colours** | **No** (single `border_color: Option<Hsla>` per quad) | `gpui-pre-0.3.14/src/style.rs:282` |
| Multi-stop (3+) or radial gradients | **No** on `Background` (2 stops max) | `gpui-pre-0.3.14/src/color.rs:785` |
| Arbitrary per-div `backdrop-filter: blur` | **No** (only OS window vibrancy where backend supports it) | `gpui-pre` |
| Arbitrary user shaders / CSS selectors | **No** (deliberately absent; also prevents GPU DoS & spoofing) | `gpui-pre` |

**How faux-3D bevels work without per-side border colours:** because
`gpui-pre` 0.3.14 renders `inset: true` `BoxShadow`s directly in its SDF
shader, stacking two zero-blur inset shadows — a light top-left
highlight (`offset: (1, 1), blur: 0, inset: true`) and a dark
bottom-right shadow (`offset: (-1, -1), blur: 0, inset: true`) — paints
a sharp classic bevel on any rectangular or rounded control with
**zero custom shaders and zero extra wrapper divs**! Double-stacking at
`±2 px` creates deep Win95/CDE `ridge`/`groove` frames; inverting the
pair on `:active` plus a `1 px` downward label shift (`shift_y`)
produces tactile pressed buttons.

### Existing GPUI theming prior art

- **`gpui-component` 0.11.0 (`src/theme/schema.rs`):** already has both
  `ThemeConfig` (`font.*`, `mono_font.*`, `radius`, `radius.lg`,
  `window.radius`, `shadow: bool`, `colors`) **and**
  `SemanticThemeConfig` (`colors`, `radius.{none,sm,md,lg,xl,full}`,
  `spacing.{xxs..xxl}`, `typography`,
  `shadow.{sm,md,lg}: Vec<BoxShadow>`). Kyubi should map *into* both
  structs rather than exposing `gpui-component`'s JSON-only
  `ThemeRegistry` directly (which lacks TOML/YAML support and couples
  user theme files to upstream internal field names).
- **Zed themes (`crates/theme/src/schema.rs`):** JSON theme families
  with ~255 semantic colour tokens and syntax highlights, *but* radii,
  borders and shadows remain mostly inlined in Zed's Rust code. Kyubi
  goes further by exposing structural & widget tokens declaratively.
- **`native-theme-gpui`:** connector syncing OS native colours, radii
  and focus rings into `gpui-component` — worth watching as an optional
  `"system-native"` preset later, not a replacement for user theme
  files.
- **W3C Design Tokens Format Module `v2025.10`** (final Community Group
  report, 2025-10-28,
  <https://www.designtokens.org/tr/2025.10/format/>): useful vocabulary
  reference (colour, dimension, border, shadow, gradient, typography).
  Too verbose (`$value` / `$type` wrappers) as a hand-edited TOML
  format, though a future `kyubi theme import --dtcg` converter is
  straightforward.

## Recommended design: three-layer declarative theme files

Theme files live in `<config>/themes/<name>.{toml|yaml|jsonc}`, reuse
`kyubi-settings`'s three format adapters and `notify` file watcher, and
validate against `<config>/schemas/theme.schema.json` generated with
`schemars`.

### Metadata and safe inheritance

```toml
schema_version = 1
name = "Retro Iron 98"
mode = "light"            # "light" | "dark"
inherits = "kyubi-light"  # optional; built-in or another local theme name
```

- Single inheritance (`inherits`) lets users create tiny tweak themes
  (e.g. changing only tab shape and accent colour in 6 lines) without
  copying 100 keys.
- `kyubi-core::theme` enforces **cycle detection** and max inheritance
  depth (`<= 8`), failing with a clear `miette` diagnostic naming the
  cycle.

### Layer 1 — Palette and semantic colours

- Optional `[palette]` map of local reusable hex/rgba/hsla names
  referenced via `"$slate_900"` inside the same file (resolved once at
  load, zero arbitrary expressions).
- `[colors]` keeps every semantic token from
  [ui-and-keyboard.md](../ui-and-keyboard.md#theme-files-and-tokens)
  (`background`, `surface`, `surface_raised`, `overlay`, `border`,
  `divider`, `text`, `text_muted`, `text_disabled`, `link`,
  `code_background`, `accent`, `on_accent`, `focus_ring`, `selection`,
  `hover`, `danger`, `warning`, `success`, `mention_highlight`,
  `unread_badge`, `highlight_badge`, `own_message`, `spoiler`,
  `shield_warning`, `shield_error` (`account_1..account_8` until D140),
  `hashed_colors` (list of swatches for sender display names and the
  fallback avatars of people, rooms and spaces; hashed IDs map to the
  nearest entry, see
  [ui-and-keyboard.md](../ui-and-keyboard.md#hashed-colours); named
  `user_colors` until D106), `hint_label_background`,
  `hint_label_text`), plus optional `bevel_light` and `bevel_dark`
  defaults.
- Fill-capable surface slots accept **either** a colour string
  (`"#16191F"`) **or** a 2-stop gradient table
  (`{ gradient = 180, from = "#222731", to = "#16191F" }`).

### Layer 2 — Global geometry, material, typography and motion

- **`[radii]`** (px, scalar or `[tl, tr, br, bl]`): `panel`, `tab`,
  `space_tab`, `control`, `input`, `badge`, `avatar_account`,
  `avatar_user`, `overlay`, `message_bubble`.
- **`[borders]`**: `divider_width`, `control_width`, `focus_width`,
  `style` (`"solid"` or `"dashed"`), `bevel` (`"none"`, `"raised"`,
  `"sunken"`, `"ridge"` or `"groove"`). Setting `bevel`
  deterministically generates paired 0-blur inset `BoxShadow`s from
  `bevel_light` / `bevel_dark` without forcing theme authors to
  hand-write shadow arrays.
- **`[shadows]`**: named elevation presets (`none`, `control`,
  `control_pressed`, `raised`, `overlay`, `popover`), each a bounded
  list (≤ 6 entries) of `{ x, y, blur, spread, color, inset }`.
- **`[density]`**: `panel_gap` (`0` = flush split dividers; `4..12` =
  floating rounded cards!), `row_pad_x`, `row_pad_y`, `tab_height`,
  `composer_height`, `tree_indent`, `message_gap`, `message_max_ch`.
- **`[typography]`**: `ui_family`, `mono_family`, `base_size`,
  `mono_size`, `line_height`, `heading_weight`, `tabular_timestamps`.
  Families select **only** bundled fonts or fonts already installed on
  the OS — never URLs, never arbitrary disk paths.
- **`[motion]`**: `enabled`, `duration_ms` (forced to `0` whenever OS
  `App::reduce_motion` is true).

### Layer 3 — Curated per-widget style recipes (`[widgets.<name>]`)

Every visual component exposes a small typed recipe (`variant` enum +
optional per-state `SurfaceStyle` overrides for `normal`, `hover`,
`active`, `focused`, `disabled`, where `SurfaceStyle` holds `fill`,
`text`, `border_color`, `border_width`, `radius`, `bevel`, `shadow`,
`shift_y`):

| Widget table | Curated `variant` values | Notable controls |
|---|---|---|
| `[widgets.tab]` | `"flat"`, `"underline"`, `"pill"`, `"folder"`, `"bevel"`, `"floating"` | `active_indicator = "top" \| "bottom" \| "left" \| "fill" \| "none"`, `indicator_width`, per-corner `radius` (`[6, 6, 0, 0]` for browser/folder tabs!) |
| `[widgets.space_tab]` | same as `tab`, plus `"icon_rail"` | `pip_style = "dot" \| "bar" \| "ring"` |
| `[widgets.button]` | `"flat"`, `"outlined"`, `"tinted"`, `"bevel"`, `"gloss"` | `pressed.shift_y` (e.g. `1` px tactile press!) |
| `[widgets.panel]` | `"flush"`, `"card"`, `"bevel"` | `focus_style = "frame" \| "header_bar" \| "top_rule" \| "glow"`, `gap` |
| `[widgets.message]` | `"flat_log"`, `"bubbles"`, `"cards"`, `"irc_compact"` | `own_align = "left" \| "right"`, `show_avatars`, `timestamp_position = "inline" \| "gutter" \| "header"` |
| `[widgets.composer]` | `"bar"`, `"box"`, `"bevel"`, `"pill"` | `account_stripe_width` |
| `[widgets.room_row]` | `"flat"`, `"pill"`, `"stripe"`, `"bevel"` | `selected_indicator`, `unread_weight` |
| `[widgets.input]` | `"flat"`, `"outlined"`, `"sunken"`, `"underline"` | `focus_ring_width` |
| `[widgets.overlay]` | `"flat"`, `"elevated"`, `"bevel"` | backdrop scrim opacity |
| `[widgets.badge]` | `"pill"`, `"square"`, `"bevel"`, `"dot_only"` | padding, font weight |
| `[widgets.progress_bar]` | `"flat"`, `"rounded"`, `"segmented"`, `"sunken"` | height (used by [background tasks view](background-tasks-view.md)) |
| `[widgets.scrollbar]` | `"minimal"`, `"classic"`, `"bevel"` | thumb width, radius |

#### Concrete proof of range: two contrasting themes in the same schema

Flat minimal (`kurogane`-style, inheriting built-in dark):

```toml
schema_version = 1
name = "Kurogane Floating Cards"
mode = "dark"
inherits = "kyubi-dark"

[density]
panel_gap = 8

[radii]
panel = 8
tab = [6, 6, 0, 0]
control = 6

[widgets.panel]
variant = "card"
focus_style = "frame"

[widgets.tab]
variant = "underline"
active_indicator = "top"
```

Classic faux-3D bevelled retro (`Win98 / CDE`-style):

```toml
schema_version = 1
name = "Iron 98"
mode = "light"
inherits = "kyubi-light"

[colors]
background = "#C0C0C0"
surface = "#D4D0C8"
surface_raised = "#DFDBD2"
overlay = "#D4D0C8"
bevel_light = "#FFFFFF"
bevel_dark = "#404040"
accent = "#0A246A"
on_accent = "#FFFFFF"

[radii]
panel = 0
tab = [2, 2, 0, 0]
control = 0
input = 0
badge = 0

[borders]
control_width = 1
bevel = "raised"

[widgets.panel]
variant = "bevel"
focus_style = "header_bar"
header_focused.fill = { gradient = 90, from = "#0A246A", to = "#A6CAF0" }

[widgets.tab]
variant = "folder"
bevel = "raised"

[widgets.button]
variant = "bevel"
bevel = "raised"
active.bevel = "sunken"
active.shift_y = 1

[widgets.input]
variant = "sunken"
bevel = "sunken"
```

### Security, privacy and anti-spoofing invariants

Runtime themes are **untrusted user-installed files** (people download
community themes from forums and chat rooms). The loader enforces four
layers of safety:

1. **Zero code, zero scripting, zero shaders.** Deserialized strictly
   through `serde` and validated by `jsonschema` with
   `default-features = false` (no HTTP or file `$ref` resolution —
   already configured in `Cargo.toml:95`).
2. **Zero network egress
   ([D16, D20, D23](../architecture.md#decision-records)).** No remote
   image/font URLs. If optional local tile/background textures are ever
   added in a later phase, confine paths strictly inside
   `<config>/themes/<pack>/` (no `..`, no symlinks escaping the root),
   decode via `kyubi-media` (`image` with strict byte/dimension caps),
   and never allow SVGs with external references.
3. **Verified bounds & clamping in `kyubi-core::theme` (D15).** Integer
   or milli-pixel (`u32`) representation inside `verus!{}` proves:
   - theme file size `<= 512 KiB`; inheritance depth `<= 8`, cycle-free;
   - `shadows.len() <= 6` per slot, `blur <= 64 px`, `spread <= 32 px`,
     `|offset| <= 64 px`;
   - `border_width <= 8 px`, `radius <= 999 px`, `panel_gap <= 24 px`;
   - `font_size` in `8..=36 px`, `line_height` in `1.0..=2.5`;
   - no `NaN` or `Infinity` enters GPUI layout; `panel_gap` and padding
     cannot collapse the centre below `CENTRE_MIN`.
4. **Anti-spoofing & accessibility protections.**
   - Extend `kyubi_core::theme::contrast_findings` (§37, `BC-1..BC-5`)
     to check **both endpoints** of any 2-stop gradient against text
     drawn over it. Report WCAG 2.2 AA failures as non-blocking
     diagnostics in the theme picker and settings editor.
   - A theme **cannot turn invisible** security or multi-account
     identity indicators: enforce minimum alpha (e.g. `>= 0.85`) and
     minimum non-zero stroke on `shield_warning`, `shield_error`,
     `danger`, `focus_ring`, encryption lock icons, local key-pool
     badges (D46), and sending-account markers (D11). Themes cannot
     hide, rewrite or suppress text labels or confirmation dialogs.
   - **Panic-free fallback & rescue action:** if a hot-reloaded edit
     fails validation, keep the last valid theme loaded and show a
     diagnostic. Ship a built-in palette/CLI rescue command
     (`theme::ResetToBuiltIn`, and
     `kyubi --set appearance.theme=kyubi-dark`) in case a user loads an
     unreadable black-on-black theme.
   - Feature modules ([D10](../architecture.md#decision-records)) draw
     through `kyubi-feature-api`'s `WidgetKit` trait, so every module's
     buttons, bubbles and progress bars automatically obey the active
     theme without touching theme internals!

### Limitations worth stating clearly

Even with all three layers, declarative GPUI theming is **not** full
CSS:

- Themes cannot invent new DOM structure, reposition unrelated widgets
  arbitrarily (dock/panel arrangement is controlled by D17's layout tree
  instead), apply SVG filter graphs or arbitrary backdrop blurs, or run
  CSS keyframe animations beyond the curated transitions.
- Mapping Kyubi's widget styles onto `gpui-component` controls covers
  colours, radii, spacing, typography and shadow elevations; custom
  variants like `folder` tabs or `bevel` buttons apply cleanly to
  Kyubi's own `WidgetKit` / workspace wrappers and progressively replace
  any hardcoded `gpui-component` styling.

## Phased implementation plan

1. **Phase 1 — Colour theme loader + verified contrast (existing M6
   path).** Built-in theme values are now settled by D91 and D98
   ([docs/design/themes/](../design/themes/)); finish
   `kyubi_core::theme::contrast_findings` integration and Q177
   (`BC-1..BC-5`, including `user_colors` 4.5:1 checks and deterministic
   nearest-swatch sender-colour selection); implement
   `<config>/themes/*.{toml|yaml|jsonc}` loading, `inherits` resolution,
   `theme.schema.json`, hot reload and `theme::ResetToBuiltIn`.
2. **Phase 2 — Global structural tokens (`[radii]`, `[borders]`,
   `[shadows]`, `[density]`, `[typography]`, `[motion]`).** Expand
   `kyubi_core::theme` with integer bounds clamping and bevel-to-shadow
   expansion; feed `SemanticThemeTokens` on `gpui-component` 0.11.0; add
   2-stop `linear_gradient` fills and gradient-endpoint contrast checks.
3. **Phase 3 — Per-widget style recipes & live theme preview.** Add
   `[widgets.*]` typed recipes to `WidgetKit` and workspace chrome; ship
   at least one contrasting example theme (e.g. `compact-irc` or
   `bevel-classic`) to prove the schema is general, not hardcoded to one
   look; add live-preview theme picker (`appearance::SelectTheme`).
4. **Phase 4 — Optional extras.** DTCG `v2025.10` importer command
   (`kyubi theme import`), optional sandboxed local background patterns,
   and per-profile themes (once `kyubi-ui` reads a per-window theme
   handle instead of `gpui-component`'s single global `Theme`!).

## Candidate open questions

1. Should themes be assignable **per profile** (e.g. visually distinct
   work vs private windows, helping prevent accidental cross-account
   sends under D11)? Note: requires passing window-scoped theme tokens
   instead of relying solely on `gpui-component`'s app-wide `Theme`
   global.
2. Should contrast violations remain warnings (`the theme still loads`)
   while anti-spoofing rules (minimum opacity on encryption shields,
   key-pool badges and account markers) are hard clamps? (Recommended:
   yes.)
3. Should Kyubi ever allow local raster images/tile textures inside
   theme folders, or stick purely to colours, gradients, GPUI patterns
   (`PatternSlash`, `Checkerboard`), borders, radii and shadows?
4. Is one extra contrasting bundled theme (e.g. `compact` or `bevel`)
   wanted in the shipping binary to exercise non-flat widget recipes in
   CI screenshot tests?

## Sources

Inspected **2026-12-08**:

- Locked `gpui-pre` 0.3.14: `src/style.rs` (`Style`, `BoxShadow`,
  `corner_radii`, `border_widths`, `border_style`), `src/color.rs`
  (`Background`, `LinearGradient`, `pattern_slash`), `src/window.rs`
  (outer and inset shadow insertion).
- Locked `gpui-pre-wgpu` 0.3.14 (`src/shaders.wgsl:1123`) and
  `gpui-pre-windows` 0.3.14 (`src/shaders.hlsl:996`) — GPU inset shadow
  implementation.
- Locked `gpui-component` 0.11.0: `src/theme/schema.rs` (`ThemeConfig`,
  `SemanticThemeConfig`), `src/theme/color.rs` (`try_parse_background`,
  `parse_linear_gradient`).
- W3C Design Tokens Format Module `v2025.10` (2025-10-28):
  <https://www.designtokens.org/tr/2025.10/format/>
- Zed theme schema reference:
  <https://github.com/zed-industries/zed/blob/998f6cf80d3de4c289869edfa20e52c5ab52ff877f7e4c32/crates/theme/src/schema.rs>
  (via search snapshot; `native-theme-gpui`:
  <https://github.com/tiborgats/native-theme/blob/main/connectors/native-theme-gpui/README.md>).
- Local docs:
  [ui-and-keyboard.md](../ui-and-keyboard.md#themes-and-appearance),
  [design-language.md](../design-language.md).
