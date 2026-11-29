# Research: GPL GPUI code worth reusing (2026-11-29)

> Research record made on 2026-11-29 by a research agent, after the
> owner accepted GPL and AGPL reuse ([D21], [Q2]). It is kept as
> evidence and is not maintained: where it and the design docs disagree,
> the design docs decide.

## Scope and evidence

The question: now that kyubi is GPL-3.0-or-later ([D21]), which
GPL-3.0-or-later and AGPL-3.0 GPUI code is worth taking, by which route,
and how each route sits with [D2] (the `gpui-pre` snapshot that
gpui-component pins) and [Q4] (switching to a pinned Zed git revision).

Source points, all read on 2026-11-29:

- **Zed `main`** at
  [`9fa23a0`](https://github.com/zed-industries/zed/tree/9fa23a0cf0d173f29afc19998b029855ba298326)
  (committed 2026-11-29T00:23:21Z). Every licence, dependency list and
  dependency closure below was read here.
- **Zed at the snapshot commit**
  [`f126950`](https://github.com/zed-industries/zed/tree/f126950f9d3b62666f97437ae5d4ccac2272c4db)
  (committed 2026-11-22T20:21:18Z). `gpui-pre` 0.3.14's crate
  description says it is the "gpui-pre snapshot of zed@f126950".
  GitHub's compare API puts `9fa23a0` 107 commits ahead of it.
- **theGrid** at
  [`60ac8b1`](https://github.com/theCheeseboard/theGrid/tree/60ac8b1e28cf17cd59ee4704cbb0801344c7bf61)
  (2026-10-23), **Huddle** at
  [`1f0105c`](https://github.com/Cattens-Roses/Huddle/tree/1f0105ce182d47f2b9a2df93974d323e157e9288)
  (2026-11-27), **Rivet** at
  [`fccc61b`](https://github.com/Mjoyufull/Rivet/tree/fccc61b47153f7d58e9e07114473af7f46eeb736)
  (2026-03-18). "Huddle" here is `Cattens-Roses/Huddle`, the GPUI
  client; `elquimista/huddle` is an unrelated macOS Matrix app.
- **crates.io API**: `gpui-pre`, `gpui-component`, `gpui-base` and the
  `gpui-pre-*` companion crates.

Evidence labels:

- **verified**: read in source, in a manifest, or in registry metadata
  at the points above.
- **inferred**: my reasoning from what was read.
  **No cargo command was run.** Every statement about how Cargo would
  resolve a graph (a git dependency on a Zed crate, `gpui-pre` beside a
  git `gpui`, any `[patch]` route, a vendored crate compiling against
  `gpui-pre`) is inferred and untested.

**How the closures were counted (verified method).** For each crate, its
`[dependencies]` and `[target.*.dependencies]` entries that name a Zed
workspace member, followed transitively. Optional, dev and build
dependencies are excluded. A crate's licence is its `license` field;
where a crate has none, its `LICENSE-*` file was used. The counts are of
Zed crates only, not of crates.io dependencies.

## Bottom line

- **GPL reuse and [Q4] are nearly independent.** Ten Zed crates have
  small closures: `ui`, `theme`, `menu`, `icons`, `component`,
  `ui_macros`, `syntax_theme`, `ui_input`, `fuzzy` and `settings_json`.
  Each needs only those GPL siblings plus Apache-2.0 crates, all of
  which `gpui-pre` republishes except `path` (needed by `fuzzy` only).
  Only these could be depended on or vendored whole (verified closure;
  inferred conclusion).
- **Everything else drags in most of Zed.** `picker`, `command_palette`,
  `which_key`, `workspace`, `editor`, `vim`, `notifications`,
  `title_bar` and `settings_ui` each reach 88 to 128 Zed crates. Those
  closures include `client`, `telemetry`, `cloud_api_client`, `project`,
  `language`, `lsp`, `node_runtime`, `remote` and `extension`
  (verified). Their useful parts can only be adapted by copying, on
  either GPUI source (inferred).
- **What moving to Zed git ([Q4]) would buy** is direct dependencies on
  the small set only. The price is gpui-component and gpui-base, which
  pin `gpui-pre =0.3.14` and so cannot share a graph with a git `gpui`
  (inferred; [research/gpui.md](gpui.md) §14 says the same). Zed has no
  standalone text input: `ui_input` gets its editor from a factory that
  the `editor` crate fills (`crates/editor/src/editor.rs`, verified; no
  other setter was found in the crates read), and `editor` reaches 95
  Zed crates (verified).
- **The pieces most worth adapting** are not in the small set. They are
  the which-key overlay, the picker, the keymap loader's action-schema
  generator and the split-rendering element. Of the Matrix clients,
  Huddle's HTML message renderer is the most worth reading.
- **Recommendation:** stay on [D2] and adapt selected code from Zed at
  `f126950` (the snapshot commit), recording its origin as [D21]
  requires. Treat [Q4] as the supply-chain question it already is, not
  as the way to GPL reuse.

## Zed: licences

- Zed has 255 crate directories at `9fa23a0`. Of these, 210 declare
  `GPL-3.0-or-later` and 37 declare `Apache-2.0`. The other 8 have no
  `license` field: `language_core`, `grammars`, `dev_container`,
  `tabular_data_preview` and four benchmark crates. The four named ones
  carry a `LICENSE-GPL` file (verified).
- Every crate this record was asked about declares `GPL-3.0-or-later`:
  `ui`, `theme`, `theme_settings`, `picker`, `fuzzy`, `fuzzy_nucleo`,
  `command_palette`, `which_key`, `menu`, `markdown`, `settings`,
  `settings_json`, `settings_content`, `settings_ui`, `workspace`,
  `editor`, `vim`, `notifications`, `title_bar`, `ui_input`,
  `component`, `icons` (verified). **`fuzzy` is GPL-3.0-or-later**, not
  Apache.
- `keymap_file` is not a crate. It is the module
  `crates/settings/src/keymap_file.rs` (2,805 lines) inside `settings`
  (verified).
- **`syntax_theme` conflicts with an earlier record.**
  [research/gpui.md](gpui.md) §1 lists it among the Apache-2.0 crates.
  Its `Cargo.toml` at `9fa23a0` says `license = "GPL-3.0-or-later"`,
  while its directory carries both `LICENSE-APACHE` and `LICENSE-GPL`
  (verified). Treat it as GPL-3.0-or-later. `theme` depends on it, and
  so does `ui` through `theme`.
- Assets that the small crates point at: `assets/icons/LICENSES` is the
  Lucide ISC licence (with Feather's MIT portions). The three bundled
  theme families (`one`, `ayu`, `gruvbox`) each carry an MIT `LICENSE`
  (verified).
- The Apache-2.0 crates that the small set needs are `collections`,
  `gpui`, `gpui_macros`, `gpui_shared_string`, `gpui_util`,
  `http_client`, `refineable`, `scheduler`, `sum_tree`, `ztracing`,
  `ztracing_macro` and `path` (verified). Each except `path` is
  republished at 0.3.14 as a `gpui-pre-*` crate: `gpui-pre-collections`,
  `gpui-pre-refineable`, `gpui-pre-sum-tree`, `gpui-pre-util`,
  `gpui-pre-ztracing` and so on. crates.io has no `gpui-pre-path`
  (verified 2026-11-29), so a vendored `fuzzy` would need `path`
  vendored too.

## Zed: crate by crate

"Closure" is the number of Zed crates reached, split into GPL and
Apache. "Route" says how kyubi could use the crate: *depend* on it from
Zed git, *vendor* it whole onto `gpui-pre`, *adapt* parts by copying, or
*no*.

| Crate | Direct Zed deps | Closure (GPL / Apache) | Network-facing crates in closure | Route |
|---|---|---|---|---|
| `menu` | `gpui` | 11 (0 / 11) | none | depend or vendor; trivial (36 lines of actions) |
| `icons` | none | 0 | none | depend or vendor; needs the SVG assets |
| `settings_json` | none | 0 | none | depend or vendor; low value |
| `fuzzy` | `gpui`, `gpui_util`, `path` | 12 (0 / 12) | none | algorithm reference for `kyubi-core` |
| `theme` | `collections`, `gpui`, `syntax_theme`, `refineable` | 12 (1 / 11) | none | depend or vendor |
| `component` | `collections`, `gpui`, `theme` | 13 (2 / 11) | none | vendor with `ui` |
| `ui` | `component`, `gpui`, `gpui_macros`, `icons`, `menu`, `theme`, `ui_macros`, `gpui_util` | 17 (6 / 11) | none | depend or vendor; or adapt single components |
| `ui_input` | `component`, `gpui`, `ui` | 18 (7 / 11) | none | vendor, with kyubi supplying the editor |
| `settings_content` | 6 | 17 (3 / 14) | none | no |
| `settings` (with `keymap_file`) | 10 | 32 (18 / 14) | `telemetry`, `git`, `fs` | adapt `keymap_file` parts |
| `theme_settings` | 6 | 35 (21 / 14) | `telemetry`, `git`, `fs` | adapt the appearance-following logic |
| `markdown` | 10 | 52 (36 / 16) | `telemetry`, `git`, `fs`, `lsp`, `language` | no |
| `workspace` | 28 | 88 (65 / 23) | `client`, `telemetry`, `cloud_api_client`, `http_client_tls`, `remote`, `node_runtime`, `project` | adapt the split element only |
| `picker` | 13 | 89 (66 / 23) | as `workspace` | adapt |
| `notifications` | 9 | 89 (66 / 23) | as `workspace` | no |
| `command_palette` | 14 | 91 (68 / 23) | as `workspace` | adapt pieces |
| `which_key` | 9 | 93 (70 / 23) | as `workspace` | adapt |
| `editor` | 38 | 95 (72 / 23) | as `workspace` | no |
| `vim` | 23 | 101 (78 / 23) | as `workspace` | no |
| `title_bar` | 27 | 112 (89 / 23) | as `workspace`, plus `auto_update`, `call`, `livekit_client` | no |
| `settings_ui` | 43 | 128 (104 / 24) | as `workspace`, plus `copilot`, `agent` | no |

All counts verified at `9fa23a0`. "Closure (GPL)" counts `language_core`
and `dev_container`, which have no licence field, as GPL by their
licence files.

**Why the large closures are adapt-only (inferred).** Depending on
`picker` or `workspace` links Zed's collaboration client, telemetry,
cloud API client, remote-server and Node runtime crates into kyubi.
kyubi would never call them, but [D16] requires every egress path to be
inventoried, and the one-network-constructor rule needs `kyubi-net` to
be the only place that builds HTTP clients. Linked code whose purpose is
talking to Zed's servers is code a reviewer would have to prove
unreachable. Through `language`, `language_core` and `migrator` they
also pull `tree-sitter`, which Zed's workspace pins to a git revision
(`cf5d3a6`, verified). Copying the few hundred lines that matter avoids
all of that.

### `ui`, `theme`, `component`, `icons`, `menu`, `ui_macros`, `syntax_theme`

- **What it is (verified).** `ui` is Zed's component library, 31,498
  lines in 110 files. Its components include `button`, `label`, `list`
  and `list_item`, `context_menu`, `dropdown_menu`, `popover_menu`,
  `right_click_menu`, `modal`, `tab` and `tab_bar`, `tooltip`,
  `keybinding` and `keybinding_hint`, `disclosure`, `toggle`, `callout`,
  `banner`, `notification`, `scrollbar`, `data_table`, `indent_guides`,
  `tree_view_item`, `avatar` and `facepile`. Nine of its files set
  AccessKit roles (`Role::Button`, `Role::Menu`, `Role::Switch`). Its
  external dependencies are small: `chrono`, `documented`, `itertools`,
  `schemars`, `serde`, `smallvec`, `strum`, `web-time`, `log`.
- **The settings seam (verified).** `theme` does not depend on
  `settings`. It defines `ThemeSettingsProvider` (`ui_font`,
  `buffer_font`, `ui_font_size`, `buffer_font_size`, `ui_density`),
  registered as a global with `set_theme_settings_provider`.
  `theme_settings` is Zed's implementation. kyubi could implement it
  from `kyubi-settings` without taking `settings`. `theme` also holds
  `ThemeRegistry`, Zed's theme JSON schema and the fallback themes.
- **Icons (verified).** `IconName` maps to SVG paths that Zed's `assets`
  crate serves. kyubi would have to ship those SVGs (Lucide-derived,
  ISC) through its own `AssetSource`.
- **What kyubi would gain.** A coherent, keyboard-first component set
  with keybinding hints in menus and lists, which is the look of Zed
  that [ui-and-keyboard.md] often cites.
- **The cost: two theme systems (inferred).** Zed's `ui` renders from
  Zed's `theme::ActiveTheme`, and gpui-component and gpui-base render
  from their own `Theme`. With both in one window, every colour, font
  size and density change must reach both, and [R3]'s light and dark
  switch must drive both. Adopting `ui` whole only makes sense if it
  becomes kyubi's component library and gpui-component is kept for what
  `ui` lacks (text input, virtual lists, accessibility helpers).
- **Routes.** On [D2], vendor the seven crates from `f126950`, renaming
  their dependencies to the `gpui-pre-*` crates (inferred to work:
  `gpui-pre` 0.3.14's `window.rs`, `app.rs`, `keymap.rs` and
  `elements/list.rs` are byte-identical to Zed's at `f126950`, and
  `action.rs` differs only in the `actions!` derive path, verified). On
  Zed git, depend on them directly. Between `f126950` and `9fa23a0` the
  seven crates changed in three files (`icons.rs`, `loading_label.rs`,
  `spinner_label.rs`), so vendoring would cost little to keep current
  (verified diff).

### `ui_input`

- 312 lines (verified). `InputField` wraps an `Arc<dyn ErasedEditor>`
  created by `ERASED_EDITOR_FACTORY`, a `OnceLock` that the `editor`
  crate fills. `ErasedEditor` has text, placeholder, selection, masking,
  read-only, multi-line, focus, subscribe and render methods.
- **What kyubi would gain (inferred).** The trait is the seam that lets
  `picker` run without `editor`. kyubi could fill the factory with an
  implementation backed by gpui-base's `Input`.

### `picker`

- **What it is (verified).** `Picker<D: PickerDelegate>`, 4,625 lines.
  The delegate supplies the match count, the query update, confirm and
  dismiss, and the rendering of each entry. The heavy dependencies sit
  in a few files: `parts.rs` (`project::Project`), `preview.rs`
  (`language::Buffer`, `project::Symbol`), `persistence.rs` (`db::kvp`),
  `ModalView` from `workspace`, `ThemeSettings` from `theme_settings`,
  and `ErasedEditor` for the query field.
- **What kyubi would gain.** One list-with-query component for the
  command palette, the quick switcher, the reaction picker and the
  move-to-window picker ([ui-and-keyboard.md] uses pickers for all of
  these).
- **Route: adapt by copying (inferred).** Take `picker.rs`, `head.rs`,
  `render.rs` and `footer.rs`. Drop `parts.rs`, `preview.rs` and
  `persistence.rs`, replace `ModalView` with kyubi's overlay host, and
  supply the query editor through `ErasedEditor`. Ranking stays out of
  it: the palette's order is a `kyubi-core` function
  ([ui-and-keyboard.md], [D15]).

### `fuzzy` and `fuzzy_nucleo`

- `fuzzy` is 1,210 lines. Its matcher scores with `f64` penalties
  (`BASE_DISTANCE_PENALTY = 0.6` and others) and a score matrix, and
  `match_strings` runs on a GPUI `BackgroundExecutor`. `fuzzy_nucleo`
  wraps the `nucleo` crate and is also GPL-3.0-or-later (verified).
- **Route (inferred).** Under [D15] the palette's score and order are
  `kyubi-core` decisions, and `kyubi-core` depends on `vstd` only. Zed's
  matcher can therefore serve only as an algorithm reference for a Verus
  rewrite with integer scores; its code cannot be depended on from the
  core. Floating-point scoring is not one of the [D15] exception
  classes.

### `command_palette`

- 2,145 lines. It reaches `client` and `telemetry` (verified), and it
  keeps its run history in Zed's `db`. Its entries come from the GPUI
  APIs that [ui-and-keyboard.md] already names.
- **Route: adapt pieces (inferred).** Its action names for display
  (`humanize_action_name`), its matching on both the humanized and the
  keymap-style name, and its query history are worth reading. The `db`
  history store and telemetry are not wanted.

### `which_key`

- **What it is (verified).** 3,004 lines. `which_key.rs` collects the
  bindings for the pending keystrokes with
  `Window::possible_bindings_for_input` and reacts to
  `Window::pending_input_keystrokes()`. `pending_bindings.rs` (778
  lines) groups the bindings by next keystroke and renders the entries,
  and imports only `gpui` and `ui`. The rest of the crate needs
  `workspace`, `command_palette`, `vim_mode_setting` and Zed's status
  bar. Both GPUI calls exist in `gpui-pre` 0.3.14 (`src/window.rs`,
  verified).
- **What kyubi would gain.** The closest existing implementation of
  kyubi's which-key overlay, on the same GPUI calls the design proposes.
- **Route: adapt (inferred).** The grouping in `group_bindings` is a
  decision over plain data, so under [D15] it is rewritten in
  `kyubi-core`, with Zed's code as the reference. The entry rendering
  can be adapted into `kyubi-ui`.

### `settings`, `settings_json`, `keymap_file`

- **`settings`** reaches 32 Zed crates, including `fs`, `git` and
  `telemetry` (verified). Its `SettingsStore` serves Zed's settings
  model, not kyubi's scopes, condition blocks and verified resolver
  ([D9]). **No.**
- **`settings_json`** (2,809 lines) has no Zed dependencies. Its default
  `editing` feature edits JSON values in place with `tree-sitter` and
  `tree-sitter-json`, and it parses JSON with comments through
  `serde_json_lenient` (verified). kyubi-settings already plans
  `jsonc-parser` for lossless JSONC edits ([D9]). It is worth reading
  only if `jsonc-parser` falls short, and it brings tree-sitter's C code
  with it (inferred). Taken from Zed git, its `tree-sitter` would be
  Zed's git-pinned one through workspace inheritance (inferred).
- **`keymap_file`** (`KeymapFile`, `KeymapSection`, `KeymapAction`)
  parses Zed's JSON keymap and builds `KeyBinding`s. It also generates a
  JSON Schema for every registered action from the action registry
  (`generate_json_schema_for_registered_actions`,
  `generate_json_schema_from_inventory`, `action_schema_generator`) and
  validates bindings through registered `KeyBindingValidator`s. It edits
  keymap text with `update_keybinding` (verified). The GPUI items it
  imports, among them `KeyBindingMetaIndex`, `Unbind` and
  `generate_list_of_all_registered_actions`, exist in `gpui-pre` 0.3.14
  (verified).
- **What kyubi would gain.** The action-schema generator feeds [R7]'s
  schema validation for keymap files directly, and the binding error
  messages are worth matching. [ui-and-keyboard.md] already plans
  kyubi's own loader for three formats; this is code to adapt into it
  (inferred).

### `theme_settings`

- 2,464 lines; reaches 35 Zed crates through `settings` (verified). It
  holds Zed's theme selection (light, dark, system) and font settings.
- **Route (inferred).** Its appearance-following logic is a reference
  for [R3]. The setting types belong in kyubi's own settings registry.

### `markdown`

- 17,209 lines, built on `pulldown-cmark`, `html5ever`,
  `markup5ever_rcdom`, `linkify` and `mermaid_render`, with code
  highlighting through `language` (verified). It reaches `language`,
  `lsp`, `git` and `fs`.
- **Route: no.** gpui-base 0.11 already has a `text` module with
  Markdown and HTML formatting (verified by its file list). Matrix
  messages need `formatted_body` HTML more than Markdown, and Huddle's
  renderer is a closer fit (below).

### `workspace`: `pane_group` and `dock`

- `pane_group.rs` (1,544 lines) holds `PaneGroup` and `Member`, Zed's
  entity tree, and a private `element` module whose `PaneAxisElement`
  (lines 1073 to 1544) lays out children by flex weights and handles
  drag-resizing of the dividers. The element refers to `Workspace` only
  through a `WeakEntity` and reads two `WorkspaceSettings` values for
  its overlay (verified). `dock.rs` (1,764 lines) holds the `Panel`
  trait and `Dock`, and uses `client::proto`, `db::kvp` and
  `SettingsStore` (verified).
- **Route (inferred).** Under [D8] and [D17] the layout tree, the
  regions and the links are `kyubi-core` data, so neither `PaneGroup`
  nor `Dock` can be a source of truth. Only `PaneAxisElement` is a
  candidate, adapted to take kyubi's integer weights (converted to
  flexes at the boundary) and a resize callback in place of the
  workspace handle. gpui-base's `resizable` module is the
  Apache-licensed alternative to compare it with.

### `editor`, `vim`, `notifications`, `title_bar`, `settings_ui`

- **`editor`** would give kyubi Zed's text editing for the composer, at
  the price of 95 Zed crates including `project`, `lsp`, `dap` and
  `client` (verified closure). **No.**
- **`vim`** is modal editing built on `editor`, 101 crates (verified).
  kyubi's vim-like preset ([Q17]) is bindings on non-text elements, not
  modal text editing. **No.**
- **`notifications`** holds Zed's collaboration notification store
  (`notification_store.rs` starts from `client::Client` and
  `rpc::Notification`) and a status toast (`status_toast.rs`) built on
  `workspace`'s `ToastView` (verified). Zed's general toasts live in
  `workspace::notifications`. **No.**
- **`title_bar`** is Zed's own title bar, with collaboration, plan and
  update widgets; 112 crates (verified). Its window-control parts live
  in `platform_title_bar`, which also reaches 89 crates through
  `workspace` and `project` (verified). **No**, beyond reading how it
  draws window controls.
- **`settings_ui`** reaches 128 crates, including `agent`, `copilot` and
  `edit_prediction` (verified). kyubi's settings editor is generated
  from its own registry ([configuration.md]). **No.**

## The GPUI Matrix clients

| Client | Licence | GPUI source | Matrix SDK | Size | Activity |
|---|---|---|---|---|---|
| theGrid | GPL-3.0 "or at your option, any later version" (README, verified) | `gpui-unofficial` 1.11 | matrix-sdk 0.19, matrix-sdk-ui 0.19 | 40,520 lines of Rust | last commit 2026-10-23 |
| Huddle | GPL-3.0-or-later (`Cargo.toml` and README, verified) | `sonorahq/gpui` git rev `5ff26c7`, an Apache-2.0 GPUI fork "with layer filters: optional blur, backdrop blur and edge masks", reporting version 0.2.2 | matrix-sdk 0.19.1, no matrix-sdk-ui | 47,723 lines | last commit 2026-11-27 |
| Rivet | AGPL-3.0 licence text; no version qualifier or file notices found (verified) | `gpui` 0.2.2 from crates.io, `gpui-component` 0.5.1 | matrix-sdk 0.16, matrix-sdk-ui 0.16 | 14,691 lines | last commit 2026-03-18 |

None of the three builds on `gpui-pre` or matrix-sdk 0.20 (verified), so
nothing in them can be depended on. Anything taken is adapted by
copying, with its origin recorded ([D21]).

### theGrid

- **`thegrid_text_rendering`** (6,919 lines) is a copy of
  gpui-component's `text` module. Its `LICENSE` is Longbridge's
  Apache-2.0 notice, and its files match gpui-base's layout
  (`format/html5minify`, `highlighter/registry.rs`, `node.rs`,
  verified). kyubi already has this through gpui-base. It adds nothing
  new.
- **Its own Matrix code** covers device verification (SAS and
  reciprocation pages), a UIAA client (288 lines), registration, OAuth
  account-management redirects, and caches for rooms, spaces, media and
  verification requests in `thegrid_common`.
- **Multi-account is a switcher (inferred).** Its `SessionManager` holds
  one `current_session` and one `current_session_client`. [R4] asks for
  accounts live at once, so this part does not carry over.
- **Its UI is built on `contemporary-rs`.** GitHub reports that
  repository as GPL-3.0, and no "or later" statement was found in its
  README (verified). Its widgets would need porting off `contemporary`
  and `gpui-unofficial`.
- **Worth it:** read the verification and UIAA flows when kyubi designs
  its own. Low value as code.

### Huddle

- **`crates/baseapp/src/matrix/rich.rs`** (1,017 lines) turns a message
  body into styled GPUI text. It parses `formatted_body` with
  `ruma::html`, tracks bold, italic, strike, underline, code and spoiler
  marks, finds URLs, and renders selectable lines (verified). It is the
  most directly useful piece of any of the three clients for kyubi's
  timeline. Its rendering uses ordinary GPUI elements (`StyledText`,
  `TextLayout`, hitboxes) and Huddle's `ui::ActiveTheme` (verified).
  Under [D15] the HTML-to-spans conversion is decision logic and a
  candidate for `kyubi-core` or a verified island; the GPUI rendering
  goes in `kyubi-ui` (inferred).
- **Native media playback** (`playback.rs`, 1,663 lines, with Symphonia
  decoders and its own audio and video paths) is a reference if kyubi
  plays audio and video inline. `kyubi-media` as designed processes
  attachments for sending, so this would be new scope.
- **Its own `ui` crate** (16,955 lines) is Huddle's design system. Four
  of its files and two of the app's call the fork's blur and backdrop
  features (verified by grep), so they do not port to `gpui-pre`
  unchanged.
- **Not wanted:** its updater and HTTP code (`updater.rs`, `http.rs`)
  would each be an egress path under [D16].

### Rivet

- Self-described as "in HEAVY deep HEAVY development" (README,
  verified). It targets matrix-sdk 0.16 and `gpui` 0.2.2, both far
  behind kyubi's stack.
- Its pieces (verification and recovery pages, a space-hierarchy model
  with a Criterion benchmark, a 1,674-line room details panel) are
  written against gpui-component 0.5.1.
- **Worth it:** little. If code is taken, it keeps its AGPL notice
  ([D21]), and its origin record has to name the repository and commit,
  because the files carry no notices of their own.

## How each route sits with D2 and Q4

- **A git dependency on a Zed crate while on [D2]: not workable
  (inferred).** Zed's `ui` depends on Zed's own `gpui`, a different
  package from the crates.io `gpui-pre`, so the graph would hold two
  GPUIs with incompatible `App`, `Entity` and `Window` types. Patching
  Zed's git `gpui` with `gpui-pre` would have to cover every companion
  crate whose types cross APIs (`refineable`, `collections`, `sum_tree`
  and the rest). This is untested, and kyubi should not rely on it.
- **Vendoring onto `gpui-pre` ([D2]): workable for the small set
  (inferred).** Copy the crates from `f126950`, the commit `gpui-pre`
  0.3.14 was cut from, so the GPUI APIs they call are the snapshot's.
  Rename their GPUI-family dependencies to the `gpui-pre-*` crates. Bump
  the copies when gpui-component bumps `gpui-pre`. Zed's toolchain at
  `f126950` was Rust 1.98.1 and is 1.100.0 at `9fa23a0` (verified), so
  [D1]'s 1.100.0 is at or above both.
- **Adapting by copying: works on either source.** This is the only
  route for `picker`, `which_key`, `command_palette`, `keymap_file`,
  `PaneAxisElement` and the Matrix clients' code. Each copy carries its
  notice and a header naming crate, commit and path ([D21]).
- **Moving to Zed git ([Q4]).** kyubi could then depend on `ui`,
  `theme`, `menu`, `icons`, `component`, `ui_input` and `fuzzy`
  directly, and would drop the `gpui-pre` supply-chain question that
  [D2] records. But:
  - gpui-component and gpui-base go. With them go the text input, the
    virtual lists, the dock data model kyubi does not use anyway, and
    the accessibility work (37 gpui-base 0.11.0 files match `a11y_role`,
    `accesskit` or `.role(`, against 9 in Zed's `ui`, verified by grep).
    gpui-component 0.11.0 pins `gpui-pre =0.3.14` in its published
    dependencies (crates.io, verified).
  - kyubi must write a text input or port gpui-base's (Apache-2.0) to
    Zed's git GPUI, because Zed's own input is `editor`.
  - Zed's `[patch.crates-io]` entries (`async-task`'s waker fix,
    `calloop`, `notify`, `cpal` and others) do not apply to a consumer
    (verified that they exist; their effect on kyubi is inferred, as in
    [research/gpui.md](gpui.md)).
  - `picker`, `which_key` and the rest are still adapt-only, because
    their closures do not shrink.

## Ranked recommendation

1. **Adapt `which_key`.** Port the grouping into `kyubi-core` ([D15])
   and adapt `pending_bindings.rs`'s rendering into `kyubi-ui`. High
   value, small and self-contained, on GPUI calls the design already
   uses.
2. **Adapt `picker`'s core** (`picker.rs`, `head.rs`, `render.rs`,
   `footer.rs`) for the palette, the switcher and the other pickers,
   with gpui-base's `Input` behind an `ErasedEditor`-shaped seam.
   Without `project`, `language`, `db` or `workspace`.
3. **Adapt `keymap_file`'s action-schema generation and binding
   validation** into `kyubi-settings`' keymap loader. It feeds [R7]
   directly.
4. **Read Huddle's `rich.rs`** for the timeline's HTML rendering, and
   put the conversion in the core or a verified island.
5. **Use Zed's `fuzzy` as the algorithm reference** for the core's
   ranking function, rewritten with integer scores.
6. **Adapt `PaneAxisElement`** for split rendering if gpui-base's
   `resizable` proves a worse fit. Compare the two first.
7. **Vendor the `ui` family** only if the owner wants Zed's look as
   kyubi's component library, accepting two theme systems while
   gpui-component stays.
8. **Read only:** `command_palette`, `theme_settings`, theGrid's
   verification and UIAA flows, `settings_json`. **Not at all:**
   `markdown`, `editor`, `vim`, `notifications`, `title_bar`,
   `settings_ui`, `workspace` beyond the split element, Rivet.

## The decision the owner faces

- **Option A: stay on [D2] and adapt.** Keep `gpui-pre` and
  gpui-component, and copy the pieces ranked 1 to 6 from Zed at
  `f126950` and from Huddle, each with its notice and origin. [Q4] stays
  open as a supply-chain question for the first public build. This
  record recommends A. Items 1 to 6 are adapt-by-copy under either
  option, so A loses none of them.
- **Option A′: A plus a vendored Zed `ui`.** Adopt Zed's `ui`, `theme`
  and their five siblings as kyubi's component library, vendored onto
  `gpui-pre`, and keep gpui-component for input, lists and
  accessibility. The cost is keeping two theme systems in step.
- **Option B: move to Zed git now (answer [Q4] that way).** Depend on
  `ui`, `theme`, `menu`, `icons`, `component`, `ui_input` and `fuzzy`
  directly, and drop gpui-component and gpui-base. kyubi must then
  provide its own text input and lists, and redo the accessibility work
  gpui-base supplies, before the composer works. The large crates are
  still adapt-only.

## Open points

- No cargo resolution or build was run for any route. Vendoring the `ui`
  family onto `gpui-pre` and B's dependency on Zed git are inferred to
  work and are untested.
- Whether a `[patch]` can make a Zed git crate use `gpui-pre` was not
  tried.
- contemporary-rs's exact GPL version qualifier was not found.
- Rivet's AGPL version qualifier is not stated in the repository; only
  the licence text is present.
- `syntax_theme` carries both licence files while its manifest says
  GPL-3.0-or-later. Upstream's intent was not checked further.

[D1]: ../architecture.md#decision-records
[D2]: ../architecture.md#decision-records
[D8]: ../architecture.md#decision-records
[D9]: ../architecture.md#decision-records
[D15]: ../architecture.md#decision-records
[D16]: ../architecture.md#decision-records
[D17]: ../architecture.md#decision-records
[D21]: ../architecture.md#decision-records
[Q2]: ../open-questions.md#for-the-user
[Q4]: ../open-questions.md#settled-by-a-test-or-prototype
[Q17]: ../open-questions.md#for-the-user
[R3]: ../architecture.md#requirements
[R4]: ../architecture.md#requirements
[R7]: ../architecture.md#requirements
[ui-and-keyboard.md]: ../ui-and-keyboard.md
[configuration.md]: ../configuration.md
