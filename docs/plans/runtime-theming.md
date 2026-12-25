# Plan: themes

Status: **decided** in outline
([D880 to D884](../architecture.md#decision-records)), approved by the
owner on 2026-12-25, and being built in the five steps below. Researched
2026-12-08 and 2026-12-25. The first version of this plan, with one file
for one mode, is in this file's history. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## Goal

A theme can change every colour, corner, font and icon in Kyubi. The
user's own values always win over it, and parts of several themes can be
combined. A theme is safe to take from a stranger.

## What a theme is

A directory `<config>/themes/<id>/` with one `theme.toml`, `theme.jsonc`
or `theme.yaml`, and `fonts/`, `icons/` and `images/` where it brings
any. Kyubi writes `theme.schema.json` beside its other schemas.

```toml
name = "Aizome"
extends = "kyubi"

[palette]
indigo = "oklch(0.40 0.14 268)"
persimmon = "oklch(0.52 0.13 50)"

[light]
link = "indigo"
accent = "persimmon"

[dark]
link = "oklch(0.79 0.10 268)"

[shape]
corner = 10
gap = 8

[fonts]
interface = { file = "fonts/ZenKakuGothicNew.ttf" }

[window]
material = "solid"
grain = 0.09
```

- **Schemes.** `[light]`, `[dark]`, `[light_high_contrast]` and
  `[dark_high_contrast]` each hold the tokens of
  [ui-and-keyboard.md](../ui-and-keyboard.md#theme-files-and-tokens). A
  theme need not set all four. Until step 5, a high-contrast scheme that
  it leaves out comes from what it extends.
- **Colours** are `"#rrggbb"`, `"#rgb"`, `"oklch(L C H)"` or a name from
  the theme's own `[palette]`. All are opaque.
- **Everything is optional** but `name`.

## Which value wins

1. The user's own value, `appearance.custom.<part>.<name>`, with the
   names of a theme file.
2. The theme that part is taken from, `appearance.from.<part>`, with
   what it extends.
3. The chosen theme, `appearance.theme`, with what it extends.
4. Kyubi's own theme, which has every value.

[D881](../architecture.md#decision-records) has the rules for names,
chains and mistakes.

## What GPUI 0.3.0 can draw

Read in the locked sources on 2026-12-25; the first row was read on
2026-12-08 in `gpui-pre` 0.3.14 too.

| Wanted | Possible |
|---|---|
| A radius for each corner, a width for each side, dashed borders, outer and inset shadows, opacity, two-colour gradients | Yes |
| Raised and sunken edges | Yes, as two inset shadows without blur, light at the top left and dark at the bottom right |
| Two colours in one border, gradients of three colours or more | No |
| Blur of Kyubi's own content behind a popover | No |
| Grain, and images as tiles | Not by itself. Kyubi would make one tile on the CPU and paint it many times |
| A see-through window | `WindowBackgroundAppearance`, changeable while running. It turns subpixel text off for the whole window |
| Fonts from a theme | `add_fonts`, for the whole process, and they are never removed |
| The system's accent colour | Not reported |

## See-through windows and the accent colour

| Theme says | Windows | macOS | Linux |
|---|---|---|---|
| `solid` | Solid | Solid | Solid |
| `wallpaper` | Mica, from build 22621 | Blur | Blur |
| `blur` | Acrylic, from build 17763 | `NSVisualEffectView` | Wayland's `ext-background-effect-v1` or KDE's older protocol, otherwise solid |
| `glass` | Blur | Blur at first, `NSGlassEffectView` later | Blur |

GPUI's acrylic uses the undocumented `SetWindowCompositionAttribute`.
Windows documents `DWMSBT_TRANSIENTWINDOW`, which GPUI does not offer
and Kyubi can set through the window's handle. Both are to be tried.
Microsoft keeps acrylic for flyouts and menus and Mica for a window's
base
([materials](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/materials),
read 2026-12-25), so `wallpaper` is what the bundled system theme uses.

Kyubi reads the accent colour itself: `UISettings` on Windows,
`NSColor.controlAccentColor` on macOS, and `accent-color` of the
[settings portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html)
on Linux, where a value out of range means that none is set.

## The theme editor

A docked panel beside the live interface, with the themes as cards,
light, dark and high contrast, and a tab each for colours, shape, text,
icons and window. Each tab can take its part from another theme. A
colour that lacks contrast says so and offers to be fixed (D883).
Pointing at something in the interface opens the value it is drawn with.
The editor's own text stays readable whatever is chosen. Every control
is a named action (D25).

## Themes to bundle

| Group | Themes |
|---|---|
| Default | Kyubi, in the colours of [Suzuri](../design-language.md) |
| Ports of editor themes | Gruvbox, Nord, Catppuccin and Solarized first, then Dracula, Tokyo Night and Rosé Pine |
| What a theme can do | Iron 98, Terminal, System, a paper theme with grain |
| Easier to see | Clear Sight, and a low-glare theme |
| Made from colour theory | Aizome, and one each with neighbouring hues, three even hues, and greys |

Each has all four schemes and passes the contrast tests of the built-in
theme. A port's licence is checked, and its notice kept, before it goes
in.

## Steps

1. **Colours.** Theme directories, the schema, four schemes, the user's
   own values, the picker, reload on save, and the first four ports.
2. **Shape, fonts and icons.** The corners, spacing and shadows that are
   constants in `kyubi-ui` today come from the theme.
3. **The editor.**
4. **See-through windows, accent colour, grain and images.**
5. **The other themes**, and high-contrast schemes made from the others.

Left for later: Liquid Glass, a place to share themes, a converter for
[design tokens](https://www.designtokens.org/tr/2025.10/format/), and
different themes in two windows
([Q424](../open-questions.md#for-the-user)).
