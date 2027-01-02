# Plan: themes

Status: **decided** in outline
([D880 to D889](../architecture.md#decision-records)), approved by the
owner on 2026-12-25, and being built in the five steps below. Researched
2026-12-08 and 2026-12-25. The first version of this plan, with one file
for one mode, is in this file's history. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## Goal

A theme can change every colour, corner, font and icon in Kyubi. The
user's own values always win over it, and parts of several themes can be
combined. A theme is safe to take from a stranger.

The editor can be tried in the
[workspace mockup](../design/mockups/workspace.html), scene "Theming"
(`?scene=theming`, with `&look=`, `&theme=` and `&tab=` for a theme, a
scheme and a tab).

## Choices the owner approved

| Question | Answer | Why |
|---|---|---|
| Is a see-through window on by default? | No, only in themes that ask for it | GPUI turns subpixel text (ClearType) off for the whole window once it is see-through |
| What does saving a bundled theme write? | Only what the user changed | The copy extends the bundled theme, so later fixes to that theme still arrive |
| May a downloaded theme load its own fonts? | After asking once for each theme | The system parses font files, and a font can make one letter look like another |
| Is Liquid Glass built now? | No, macOS gets ordinary blur first | GPUI has no support for it, and nobody here can look at the result |
| Which themes are ported first? | Gruvbox, Nord, Catppuccin, Solarized | They are widely known, and different enough to test the format |

## What a theme is

A directory `<config>/themes/<id>/` with one `theme.toml`, `theme.jsonc`
or `theme.yaml`, and `fonts/`, `icons/` and `images/` where it brings
any. Kyubi writes `theme.schema.json` beside its other schemas.

```toml
name = "Aizome"

[palette]
indigo = "oklch(0.40 0.14 268)"
persimmon = "oklch(0.52 0.13 50)"

[light]
link = "indigo"
accent = "persimmon"

[dark]
link = "oklch(0.79 0.10 268)"

[shape]
corners = 10
gaps = 8

[fonts]
interface = "zen-kaku" # the folder fonts/zen-kaku

[window]
material = "solid"
grain = 0.09
```

- **Schemes.** `[light]`, `[dark]`, `[light_high_contrast]` and
  `[dark_high_contrast]` each hold the tokens of
  [ui-and-keyboard.md](../ui-and-keyboard.md#theme-files-and-tokens). A
  theme need not set all four: a high-contrast scheme that it leaves out
  is made from its ordinary one (D1003).
- **Colours** are `"#rrggbb"`, `"#rgb"`, `"oklch(L C H)"` or a name from
  the theme's own `[palette]`. All are opaque.
- **Everything is optional** but `name`. What a theme leaves out comes
  from the theme that it extends, and in the end from Kyubi's own, which
  no theme needs to name (D885).
- **Shape** covers corners, spacing, gaps between panels, the thickness
  of lines, shadows, raised edges and focus borders.
- **Assets** come from the theme's directory, from Kyubi or from the
  system's fonts.
- **One theme for each system** is possible with the `[os=windows]`
  blocks that settings have (D530), once those have landed.

## Which value wins

1. The user's own value: a colour in `appearance.custom`, with the names
   of a theme file, and for the rest the setting itself, such as
   `appearance.shape.corners` (D886).
2. The theme that part is taken from, `appearance.from.<part>`, with
   what it extends.
3. The chosen theme, `appearance.colours.theme`, with what it extends. A
   theme can name others to take parts from, in its `[from]` table,
   which come after its own values (D1210).
4. Kyubi's own theme, which has every value.

Each value is looked up by itself, so one missing or changed value never
affects the rest. Light or dark, contrast and zoom stay the user's
alone. A theme can suggest an emoji set, the thickness of icons and the
focus border, and the user's setting still wins.

[D881](../architecture.md#decision-records) has the rules for names,
chains and mistakes.

## What a theme may not do

A theme may come from a stranger, so it is treated like received media
([D882, D885](../architecture.md#decision-records)).

- **No code and no network.** Scripts and shaders have no place in the
  format, and a web address in a theme is an error.
- **No false security marks.** The lock, the shield, the key and their
  colours always come from Kyubi, so that no theme can make an
  unencrypted room look encrypted. They are no values of a theme file.
- **No disguised addresses.** User IDs, room addresses and server names
  keep Kyubi's code face, whatever font is chosen (D888).
  *Changed 2026-12-26:* they follow the code font, which a theme may set
  (D1009).
- **No window without a way back.** Sizes and gaps have wide bounds, and
  text is kept readable over what shows through unless the theme or the
  user turns that off (D1008). "Use Kyubi's own theme" always works.
- **Images and fonts are checked** in the locked-down process that
  decodes received pictures. For fonts that is new work.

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
and Kyubi can set through the window's handle. Tried on Windows Server
2025 on 2026-12-26, the first is black there, and so are the second and
Mica until `DwmExtendFrameIntoClientArea` extends the frame, which GPUI
0.3.0 does not do. So Kyubi sets both itself (B915, B916). The machine
has no graphics card, where Windows draws one colour instead of a blur;
the blur itself has not been seen yet. Microsoft keeps acrylic for
flyouts and menus and Mica for a window's base
([materials](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/materials),
read 2026-12-25), so `wallpaper` is what the bundled system theme uses.

Rules that keep it readable (D884). *Changed 2026-12-26:* the first two
are defaults that the theme's author and the user can change (D1008).

- Only the window bar, the navigator and the status bar are see-through.
  Messages and the composer stay solid.
- The window is solid when the system's transparency is off and in high
  contrast.
- Text over a see-through part has its contrast against both black and
  white behind it.

Kyubi reads the accent colour itself: `UISettings` on Windows,
`NSColor.controlAccentColor` on macOS, and `accent-color` of the
[settings portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html)
on Linux, where a value out of range means that none is set.

## The theme editor

A panel in the right dock beside the live interface, so that each change
shows at once in the user's own rooms.

- **Pick and mix.** The tabs are Colours, Shape, Text and Icons, and
  Window with step 4. Each can take its part from another theme.
- **Point at a colour.** A click in the interface opens the colour that
  the element is drawn with.
- **Contrast in place.** A colour that is hard to read says so and
  offers "Fix it" (D883).
- **The editor stays readable.** It corrects its own text, so that a bad
  choice can always be taken back.
- **Saving** a bundled theme writes the user's own copy, which is used
  in its place. Putting the copy aside brings the original back. "Save
  as a new theme" makes a separate one.
- **The file is equal.** "Open the folder" shows the theme's files, and
  Kyubi reads one again when it is saved (with D530; until then "Read
  your themes again" does it). A file with a mistake keeps the last good
  version on screen and names the line.
- **By keyboard and by mouse.** Every control is a named action (D25).
  "Use Kyubi's own theme" always works, whatever is on screen.

## Fonts from a theme

A font file is hostile input: DirectWrite, Core Text or FreeType parses
it inside Kyubi's own process, and it can hold a program (hinting
instructions). So a theme's font goes through a cleaner in the process
that also decodes received pictures (D841), and only its output is given
to GPUI. *Built 2026-12-26* with fontsan (D1005, D1006). What was
weighed:

- [fontsan](https://docs.rs/crate/fontsan/0.8.0) 0.8.0 (BSD-3-Clause),
  Servo's wrapper of the
  [OpenType Sanitizer](https://github.com/khaledhosny/ots). It is C++,
  in a process without rights.
- [verilith-font](https://docs.rs/crate/verilith-font/0.1.0) 0.1.0,
  verified Rust. It flattens variable fonts, drops colour tables,
  refuses CFF2 and passes hinting instructions on unchecked, so it takes
  fewer fonts.

Hinting (`fpgm`, `prep`, `cvt` and the instructions of each glyph) is
removed after either. The system still parses the cleaned font in
Kyubi's process, so the risk gets smaller and does not go away, which is
why a downloaded theme's fonts are asked about once.

fontsan can drop whole tables (`TableAction::Drop`), and with them the
shared hinting programs. The sanitizer keeps the instructions of each
glyph, so `write-fonts` 0.56.0 takes those out in a second step.

## Themes to bundle

| Group | Themes |
|---|---|
| Default | Kyubi, in the colours of [Suzuri](../design-language.md) |
| Ports of editor themes | Gruvbox, Nord, Catppuccin and Solarized first, then Dracula, Tokyo Night and Rosé Pine |
| What a theme can do | Iron 98, Terminal, System, a paper theme with grain, and one with panels and messages on cards |
| Easier to see | Clear Sight, and a low-glare theme |
| Made from colour theory | Aizome, and one each with neighbouring hues, three even hues, and greys |

Each passes the contrast tests of the built-in theme in all four
schemes; those from Dracula on leave the high-contrast ones to Kyubi
(D1003). A port that has no light or no dark side gets one made for it.
A port's licence is checked, and its notice kept, before it goes in.

## Steps

1. **Colours.** Theme directories, the schema, four schemes, the user's
   own values, the picker, and the first four ports. *Built 2026-12-25.*
   A theme is read again when a file of it is saved, its pictures and
   fonts too (2026-12-26).
2. **Shape, fonts and icons.** *Built 2026-12-26* (D886 to D888):
   corners, spacing, gaps, lines, shadows, raised edges, icons, and
   fonts by the name of an installed one, and font files that a theme
   brings, which are cleaned in the locked-down process before the
   system reads them ([above](#fonts-from-a-theme)).
3. **The editor.** *Built 2026-12-26* (D889,
   [how it works](../ui-and-keyboard.md#the-theme-editor)).
4. **See-through windows, accent colour, grain and images.**
   *Built 2026-12-26* (D1000 to D1002, D1004). The opacity of each part,
   and what of it stays in high contrast, are settings since then
   (D1008), and so are cards for panels and messages.
5. **The other themes**, and high-contrast schemes made from the others.
   *Built 2026-12-26* (D1003).

Left for later: Liquid Glass, a place to share themes, a converter for
[design tokens](https://www.designtokens.org/tr/2025.10/format/), and
different themes in two windows
([Q424](../open-questions.md#for-the-user)).

## Sources

Read on 2026-12-25 unless noted.

- GPUI 0.3.0 and gpui-component 1.0.0: the locked source. Not run yet.
- Windows:
  [Mica](https://learn.microsoft.com/windows/apps/design/style/mica) and
  [materials](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/materials).
- macOS:
  [Adopting Liquid Glass](https://developer.apple.com/documentation/technologyoverviews/adopting-liquid-glass),
  and [rio-window 0.4.11](https://docs.rs/crate/rio-window/0.4.11), a
  Rust library that already does it.
- Linux:
  [the portal's settings](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html),
  [blur in the beta of GNOME 51](https://www.phoronix.com/news/GNOME-Shell-Mutter-51-Beta)
  and
  [Zed's work on blur in Wayland](https://github.com/zed-industries/zed/pull/59842).

Not confirmed: whether two open pull requests of GPUI, 999 and 1020, add
blur inside a window.
