# UI and keyboard

This document designs kyubi's interface: the tiling workspace, the views
that fill it, the keyboard model that drives all of it, the timeline and
composer, themes, and accessibility. It covers requirements R2 and R3
from
[architecture.md](architecture.md#requirements).

Status: **design only**. Every element below is marked as one of:

- **Decided (Dn)**: backed by a decision record in
  [architecture.md](architecture.md#decision-records).
- **Proposed**: the recommendation, open to revision before code depends
  on it.
- **Open (Qn)**: waiting on a question in
  [open-questions.md](open-questions.md).

GPUI facts were read in the `gpui-pre` 0.3.14 crate (a snapshot of
`zed@f126950`), the version D2 pins, unless a line says otherwise.
gpui-component facts were read in the `gpui-component` 0.11.0 and
`gpui-base` 0.11.0 crates. Background is in
[research/gpui.md](research/gpui.md) and
[research/prior-art.md](research/prior-art.md).

## Contents

- [Requirements covered](#requirements-covered)
- [The workspace model](#the-workspace-model)
- [The layout tree](#the-layout-tree)
- [Views](#views)
- [The keyboard model](#the-keyboard-model)
- [Default keymap](#default-keymap)
- [Keyboard tools: which-key, palette, switcher, hints](#keyboard-tools-which-key-palette-switcher-hints)
- [Mouse gestures and their keyboard equivalents](#mouse-gestures-and-their-keyboard-equivalents)
- [Focus rules](#focus-rules)
- [Keymap files, feature bindings and conflicts](#keymap-files-feature-bindings-and-conflicts)
- [The timeline](#the-timeline)
- [The composer](#the-composer)
- [Themes and appearance](#themes-and-appearance)
- [Accessibility](#accessibility)
- [Testing](#testing)
- [Open items](#open-items)
- [Sources](#sources)

## Requirements covered

| # | Requirement | Where it is met |
|---|---|---|
| R2 | GPUI layout of tiling panels | [The workspace model](#the-workspace-model), [The layout tree](#the-layout-tree) |
| R2 | Optimized for the keyboard | [The keyboard model](#the-keyboard-model), [Default keymap](#default-keymap), [Keyboard tools](#keyboard-tools-which-key-palette-switcher-hints) |
| R2 | Mouse fully optional | [Mouse gestures and their keyboard equivalents](#mouse-gestures-and-their-keyboard-equivalents), the click rule below |
| R3 | Light and dark themes, following the system by default | [Themes and appearance](#themes-and-appearance) |

R2 is held to one testable rule (**proposed**): every mouse handler in
`kyubi-ui` dispatches a registered GPUI action instead of running a
closure. Every action is listed in the command palette with its binding,
so anything the mouse can do, the keyboard can do. A unit test walks the
action registry and fails on any action that is neither bound in the
default keymap nor listed in the palette.

## The workspace model

A **window** has one active profile and one **workspace**. The workspace
is the window's **layout tree** plus the **panels** in it (glossary,
[architecture.md](architecture.md#glossary)). A panel is one **view**
instance bound to its **context**, for example the timeline of (account
A, room R). Accounts are not switched: panels of different accounts sit
side by side in one window, which is how R4 shows up in the UI
([accounts-and-crypto.md](accounts-and-crypto.md)).

```mermaid
flowchart TB
    win["window (profile: default)"]
    ws["workspace"]
    root["split: horizontal, weights 2500 / 7500"]
    left["tab group 1"]
    right["split: vertical, weights 6000 / 4000"]
    tg2["tab group 2"]
    tg3["tab group 3"]
    p1["panel: room list (all accounts)"]
    p2["panel: timeline (acct A, room R)"]
    p3["panel: timeline (acct B, room S)"]
    p4["panel: thread (acct A, room R, root $e)"]
    win --> ws --> root
    root --> left
    root --> right
    right --> tg2
    right --> tg3
    left --> p1
    tg2 --> p2
    tg2 --> p3
    tg3 --> p4
```

Rules for the model:

- **Decided (D8).** The tree is pure data in `kyubi-core::layout`. GPUI
  renders it and does not own it.
- **Proposed.** Every panel carries an **account identity marker** in
  its tab title and header: the account's label, its badge shape and its
  accent colour ([Themes and appearance](#account-identity-markers)). A
  panel whose context has no account (settings, log viewer) carries
  none. The composer header names the sending account in words
  ([architecture.md](architecture.md#data-flow)). This follows the
  prior-art lesson that every row and composer needs an account marker
  so that the user never sends from the wrong account
  ([research/prior-art.md](research/prior-art.md), lesson 1).
- **Proposed.** The first window's default layout is two tab groups side
  by side: the merged room list at weight 2500 and an empty "pick a
  room" panel at 7500. The room list shows all accounts together,
  filterable by account. This is the SchildiChat Revenge model of a
  merged inbox with a per-account filter, rather than an account
  switcher ([research/prior-art.md](research/prior-art.md), Part 1).
- **Proposed.** A window can be zoomed: one tab group fills the window
  and the rest of the tree is kept but not drawn.

## The layout tree

**Decided (D8):** the layout is a flat arena of splits and tab groups
with generational IDs, in `kyubi-core::layout`. Verus proves that every
edit (`split`, `close`, `move`, `swap`, `resize`, `focus_move`)
preserves well-formedness and never loses a panel. Directional focus is
computed on the tree's own integer geometry. The constants, the extra
operations (`insert`, `activate`, `focus`, `toggle_zoom`) and the exact
semantics below are **proposed**. The proof obligations are listed here,
and [verification.md](verification.md) owns the specifications and
proofs.

### Data model

```rust
// kyubi-core::layout, inside verus! { }. Shapes are proposed; names are not final.
pub struct NodeId  { index: u32, generation: u32 }
pub struct PanelId { index: u32, generation: u32 }

pub enum Axis { Horizontal /* children left to right */, Vertical /* top to bottom */ }

pub enum Node {
    Split    { axis: Axis, children: Vec<NodeId>, weights: Vec<u32>, parent: Option<NodeId> },
    TabGroup { panels: Vec<PanelId>, active: usize, parent: Option<NodeId> },
}

pub struct Slot<T> { generation: u32, value: Option<T> }

pub struct Layout {
    nodes:  Vec<Slot<Node>>,
    panels: Vec<Slot<()>>,      // panel liveness only; specs live in kyubi-ui
    root:   NodeId,
    focus:  NodeId,             // a tab group; the focused panel is its active panel
    zoomed: Option<NodeId>,     // a tab group, or none
    mru:    Vec<NodeId>,        // focus history of tab groups, most recent first, bounded
}
```

A freed slot bumps its generation, so a stale `NodeId` or `PanelId` held
by the UI (a pending action, a closure) fails to resolve instead of
naming a new node. `kyubi-core` has no serde (architecture boundary 1),
so this type is never serialized directly. The panel's view kind,
context and view state live in `kyubi-ui`, keyed by `PanelId`.

**Well-formedness** (the invariant every edit preserves):

1. `root` is live and has no parent. Every other live node has exactly
   one parent, whose `children` lists it exactly once, and its `parent`
   field names that parent.
2. Every live node is reachable from `root`, and the parent relation has
   no cycles.
3. A split has from 2 to `MAX_CHILDREN` children and one weight per
   child. Each weight is at least `MIN_WEIGHT`, and the weights sum to
   exactly `WEIGHT_TOTAL`.
4. A tab group has at least one panel, and `active < panels.len()`.
5. Every live `PanelId` appears in exactly one tab group, exactly once.
6. `focus` is a live tab group. `zoomed` is none or a live tab group.
   `mru` holds only live tab groups, with no duplicates.
7. No path from `root` to a leaf passes more than `MAX_DEPTH` splits.

Two splits of the same axis may nest. Flattening them would need integer
rescaling of weights that could break invariant 3, so the tree does not
normalize them away.

### Weights and integer geometry

Proposed constants, chosen so that every rectangle is non-empty and no
product overflows `u64`:

| Constant | Value | Consequence |
|---|---|---|
| `WEIGHT_TOTAL` | 10 000 | Weights are basis points of the parent split |
| `MIN_WEIGHT` | 500 | No child is narrower than 5 % of its parent, so `MAX_CHILDREN` = 20 |
| `MAX_DEPTH` | 8 | Nesting limit; a `split` that would exceed it fails |
| `EXTENT` | 2^40 | Side of the root square in geometry units |
| `RESIZE_STEP` | 500 | One resize keystroke moves 5 % of the parent |

The root occupies `[0, EXTENT) × [0, EXTENT)`. A split on its axis gives
child `i` the interval `[start_i, start_{i+1})`, where
`start_i = s + floor(len · W_i / WEIGHT_TOTAL)`, `W_i` is the sum of the
weights before child `i`, and the last child ends at the parent's end.
The intervals tile the parent exactly, with no gaps or overlaps,
whatever the rounding. The smallest possible extent is
`EXTENT · (1/20)^8`, about 42 units, less at most 8 units of rounding,
so it is never zero. `len · W_i` is below `2^40 · 10^4 < 2^54`.

GPUI draws splits with flex ratios taken from the same weights, so the
pixel layout has the same adjacency as the integer geometry. Focus moves
never read pixels, and a window resize never changes which group is
"left of" which. kyubi sets no pixel minimum on panels (**proposed**),
because a pixel minimum could make the drawn layout diverge from the
geometry. The 5 % weight floor is the only minimum.

### Edit operations

Each operation is a pure function from `Layout` to
`Result<Layout, EditError>`. On error the tree is unchanged. The first
six are D8's; the rest are **proposed** additions with the same
obligations.

| Operation | Semantics |
|---|---|
| `split(group, axis, side, panel)` | Places a new tab group holding the new `panel` before or after `group` along `axis`. If `group`'s parent is a split on `axis` with fewer than `MAX_CHILDREN` children, the new group becomes a sibling and takes half of `group`'s weight. If that half would fall below `MIN_WEIGHT`, the operation fails with `TooSmall`. Otherwise `group` is replaced by a new split `[group, new]` (or `[new, group]`) with weights 5000 and 5000, which fails with `DepthLimit` past `MAX_DEPTH`. Focus moves to the new group. |
| `close(panel)` | Removes `panel` from its tab group. If it was active, the tab before it becomes active, or the one after it when it was first. If the group is now empty, the group is removed from its parent split and its weight goes to the preceding sibling, or to the following sibling when it was first. If the parent split is left with one child, that child is **promoted**: it takes the split's place in the grandparent, with the split's weight, or becomes `root`, and the split's slot is freed. If focus was on the removed group, focus goes to the most recent live group in `mru`, else to the promoted node's first tab group. A zoom on a removed group is cleared. Closing the only panel of the only group fails with `LastPanel` (below). |
| `move(panel, dest)` | `dest` is `Into(group, index)` or `Beside(group, direction)`. The destination is resolved before removal. The panel is removed with `close`'s collapse rules and inserted at the destination with `insert` or `split` rules. It keeps its `PanelId`, so `kyubi-ui` keeps its entity, scroll position and draft. When the destination would vanish in the collapse (moving a group's only panel beside that group), the result is `Ok` with the tree unchanged. |
| `swap(a, b)` | Exchanges two tab groups' positions. Weights stay with the positions. |
| `resize(split, i, delta)` | Moves `delta` weight from child `i + 1` to child `i` (negative `delta` moves it the other way), clamped so both stay at or above `MIN_WEIGHT`. The sum is unchanged. The variant `equalize(split)` sets every weight to `WEIGHT_TOTAL / n` and gives the remainder to the first children, one unit each. The keyboard uses `resize_toward(group, direction, RESIZE_STEP)`, which finds the nearest ancestor split on the matching axis. |
| `focus_move(direction)` | Moves focus to the neighbouring tab group (below). It pushes the old focus onto `mru`. If the window is zoomed, it first clears the zoom. |
| `insert(panel, group, index)` | Opens a panel as a tab in an existing group and makes it active. |
| `activate(group, index)` | Makes a tab active. |
| `focus(group)` | Focuses a group directly (from hint mode, the switcher, `secondary-1..9`). |
| `toggle_zoom(group)` | Sets or clears `zoomed`. Zoom also moves focus to `group`. |

**Closing the last panel.** The tree cannot be empty, because a tab
group has at least one panel. When the user closes the last panel of a
window, `kyubi-ui` first `insert`s the window's home panel (the merged
room list) into the same group and then `close`s the old panel. Both are
verified edits. Closing the window is a separate action,
`workspace::CloseWindow`.

### Directional focus

`focus_move(Right)` from the focused group F, with rectangle
`[x0, x1) × [y0, y1)`:

1. The candidates are the tab groups C with `C.x0 == F.x1` whose
   vertical interval overlaps `[y0, y1)`.
2. If no group qualifies, F is on the window's right edge and focus
   stays (no wrap).
3. Otherwise pick the candidate that appears first in `mru`. If none of
   them is in `mru`, pick the one with the largest overlap. If two tie,
   pick the one with the smallest `y0`.

The other directions are symmetric. Choosing by `mru` first means that
`ctrl-w l` then `ctrl-w h` returns to the group you came from, even when
the left side is split into several groups.

Proof obligations for [verification.md](verification.md):

- Geometry: the children's rectangles tile their parent exactly, and
  every tab group's rectangle is non-empty under the constants above.
- Edits: each operation maps a well-formed tree to a well-formed tree,
  and the multiset of live `PanelId`s changes exactly as the operation
  says (`close` removes one, `insert` and `split` add one, the rest
  preserve it).
- Focus: if `F.x1 < EXTENT`, at least one candidate exists for `Right`
  (likewise for the other directions), and `focus_move` is
  deterministic.
- Load: `Layout::from_nested` (below) returns a tree only if it is
  well-formed.

### Zoom

**Proposed.** While `zoomed` is set, `kyubi-ui` draws only that tab
group, full size, and shows a "zoomed" badge in its tab bar. The rest of
the tree and its entities stay alive. `toggle_zoom`, `focus_move`,
`split`, `move` and closing the zoomed group all clear the zoom. Opening
a room from the switcher while zoomed opens it as a tab in the zoomed
group.

### Persistence

**Proposed.** Persistence lives in `kyubi-ui`. The serialized form is
nested, not an arena, so files are readable:

```jsonc
{
  "version": 1,
  "root": { "split": { "axis": "horizontal", "children": [
    { "weight": 2500, "node": { "tabs": { "active": 0, "panels": [
      { "view": "room_list", "accounts": "all" } ] } } },
    { "weight": 7500, "node": { "tabs": { "active": 0, "panels": [
      { "view": "timeline", "account": "acct-…", "room": "!…" } ] } } }
  ] } },
  "focus": [1]        // path of child indices to the focused tab group
}
```

- **Loading.** `kyubi-ui` parses the file into a plain nested value and
  calls the verified `Layout::from_nested`. It returns a tree only if
  the result is well-formed (weights in range and summing to
  `WEIGHT_TOTAL`, depth, non-empty groups). If the check fails, the
  window opens the default layout and the log viewer shows a diagnostic.
  Weights that are out of range are not silently repaired.
- **Unknown views.** A panel spec whose view kind is not registered, for
  example because its feature module is compiled out or disabled, loads
  as an "unavailable view" placeholder that keeps the spec. Re-enabling
  the module restores the panel.
- **Per-window session.** Each window's layout and profile name are
  saved, debounced, after every edit and at exit. At startup each window
  reopens with its last layout
  ([architecture.md](architecture.md#data-flow)). Proposed path:
  `<data>/session/windows.json`. These files name `acct-id`s and room
  IDs. Whether and how to encrypt them is open: D14's keys are per
  account and a window spans accounts (see open-questions.md).
- **Named layouts.** `workspace::SaveLayout` saves the current window's
  tree under a name, and `workspace::OpenLayout` replaces the current
  window's tree with a saved one. Proposed path:
  `<config>/layouts/<name>.{jsonc|yaml|toml}`, written through
  `kyubi-settings`' lossless adapters
  ([configuration.md](configuration.md)). Saving offers two forms.
  *Shape only* keeps view kinds and weights, and replaces account and
  room contexts with "pick a room" panels. *With rooms* keeps the
  contexts, and the dialog warns that the file will hold room IDs in
  plain text ([privacy-and-security.md](privacy-and-security.md)).
  Neither path is in the spine's on-disk layout yet.
- **Drafts and scroll positions** are not part of the layout. Drafts are
  stored with the account's encrypted data
  ([privacy-and-security.md](privacy-and-security.md#at-rest)).

### Reconcile into GPUI entities

`kyubi-ui`'s `Workspace` entity owns the `Layout` value, a version
counter, and a map `PanelId → PanelEntry { spec, view: AnyView }`.
**Decided (D8):** it reconciles the tree into GPUI entities each frame
the tree changes. **Proposed** mechanics:

1. An action handler calls a core edit. On `Ok`, it bumps the version
   and compares the live `PanelId`s with the map. It creates entities
   for new panels from their specs through the view registry. It
   releases removed ones after the view's `on_close` hook has saved its
   draft. Then it calls `cx.notify()`.
2. `render` walks the tree from `root`. A split becomes a flex row or
   column whose children have `flex_grow` set to their weights, with a
   divider element between them. A tab group becomes a tab bar plus the
   active panel's view. Inactive panels keep their entities but are not
   drawn.
3. Every element ID derives from a `NodeId` or `PanelId` (index and
   generation), so IDs are stable across frames, which accessibility
   needs ([Accessibility](#accessibility)).

Dragging a divider with the mouse turns pixel deltas into one `resize`
edit when the drag ends. The tree stays the only source of truth.

### What gpui-component's dock is and is not used for

`gpui-base` 0.11.0's dock is a pure-data `PaneTree` with `Split` and
`Tabs` containers, edits that return `EditResult`, and a `DockArea` that
projects the tree into entities. Its sizes are `Vec<Option<Pixels>>`,
and its only keyboard actions are `dock::ToggleZoom` and
`dock::ClosePanel` ([research/gpui.md](research/gpui.md) §11.1,
confirmed in the 0.11.0 sources).

- **Not used for:** the layout data, edits, sizes, focus or persistence.
  `DockArea`, `PaneTree` and `DockAreaState` are not the source of truth
  (D8). Pixel sizes would break the integer geometry, and the tree is
  not verified.
- **Used for (proposed):** stateless presentation pieces that take
  kyubi's data as input: the tab-bar and tab components, `Kbd` for
  shortcut hints, and panel chrome where it can be rendered without a
  `DockArea`. If one of these cannot be used without the dock's state,
  kyubi writes its own.
- **Read for design:** `gpui-base`'s tree and normalization are
  Apache-2.0 and are a useful reference for the reconcile step (D3
  allows vendoring with notice; nothing is planned).

## Views

The catalogue of view kinds. "Context" is what a panel of that view
needs before it can open. "Key context" is the GPUI key-context
identifier it pushes, which the keymap matches.

Feature modules may not depend on `kyubi-ui`'s internals
([architecture.md](architecture.md#crate-map)), yet the thread view is a
timeline plus a composer. **Proposed:** views built from `kyubi-ui`'s
timeline, composer and list components (thread, thread list, space
browser) are hosted by `kyubi-ui` and enabled only while their module is
active and its gate passes for the panel's context. The module
contributes the actions, bindings, settings, gate and data wiring. A
view registry in `kyubi-feature-api`, which the crate map does not list
yet, is needed only for views a module builds entirely from
`kyubi-feature-api` primitives
([features-and-mscs.md](features-and-mscs.md) owns the trait).

| View | Key context | Context it needs | Data source | Provided by |
|---|---|---|---|---|
| Room list | `RoomList` | A set of accounts (all, or one), optionally a space filter per account | `RoomListService::all_rooms()` per account, merged in the UI | `kyubi-ui` |
| Timeline | `Timeline` | (account, room) | `Timeline` with `TimelineFocus::Live` | `kyubi-ui` |
| Thread | `ThreadPanel` around `Timeline` | (account, room) plus the thread root event | `TimelineFocus::Thread { thread_id }` | `kyubi-ui`, enabled by `kyubi-feature-threads` |
| Thread list | `ThreadList` | (account, room) | `ThreadListService` | `kyubi-ui`, enabled by `kyubi-feature-threads` |
| Members | `Members` | (account, room) | room membership, as a `uniform_list` | `kyubi-ui` |
| Space browser | `SpaceBrowser` | (account, space), or all accounts merged by space ID | `SpaceService::space_room_list` | `kyubi-ui`, enabled by `kyubi-feature-spaces` |
| Room info | `RoomInfo` | (account, room) | room state; a link to the room's settings scope | `kyubi-ui` |
| Search | `Search` | (account, room), one account, or all accounts | matrix-sdk-ui `SearchService` (behind `experimental-search`) | `kyubi-ui` |
| Settings editor | `SettingsEditor` | A scope: application, profile, account, space or room (space and room through an account) | `kyubi-settings` registry ([configuration.md](configuration.md)) | `kyubi-ui` |
| Keymap editor | `KeymapEditor` | none | the loaded keymap layers ([below](#keymap-files-feature-bindings-and-conflicts)) | `kyubi-ui` |
| Log viewer | `LogViewer` | none; optional filter by `acct-id` | the redacted in-memory log (`kyubi-core` redactor) | `kyubi-ui` |
| Account manager | `AccountManager` | none | account registry, login and logout, network policy | `kyubi-ui` |
| Tor status | `TorStatus` | none; one row per account whose network policy is `tor` or `tor-external` | `kyubi-net` bootstrap status stream | `kyubi-ui` |
| Notifications | `Notifications` | A set of accounts | per-account unread and highlight counts, `NotificationClient` | `kyubi-ui` |

Service names are from [research/matrix-sdk.md](research/matrix-sdk.md)
§3 (matrix-sdk-ui 0.20.0). Notes:

- **Every panel has a `Panel` key context** above its view's context,
  carrying `view=<kind>`. Key-context values never carry identifiers (no
  MXIDs, room IDs or `acct-id`s), because they show up in debugging
  tools and logs.
- **Room list rows across accounts.** A room that two accounts have both
  joined appears once per account, each row with its account marker.
  kyubi does not merge them, because the contexts differ: receipts,
  typing and sending go through one account.
- **Media viewer, dialogs and pickers** are overlays, not panels. They
  take focus and restore it on close ([Focus rules](#focus-rules)).

## The keyboard model

### Decision: focus is the mode

**Proposed.** kyubi has no global mode variable. What a key does depends
on what has focus:

- **Non-text elements** (room list rows, timeline events, tab bars,
  lists in views) take bare keys: `j`, `k`, `r`, `e`, `space`, `f`.
  These are the vim-like "normal mode" keys.
- **Text inputs** (the composer, filters, palette queries) take text.
  Commands there use modifier chords (`ctrl-w …`, `secondary-k`) or
  `escape`.
- `escape` leaves a text input for the nearest non-text element (from
  the composer, the selected timeline event). `i` or `a` on the timeline
  enters the composer. To a vim user this is normal and insert mode; the
  mode indicator is the focus ring.

Alternatives considered:

| Model | Example | Why not the default |
|---|---|---|
| Global modal state (normal, insert, visual) | iamb ([research/prior-art.md](research/prior-art.md)) | With several panels, each with its own composer, a window-wide "insert mode" is ambiguous about which input it means. GPUI dispatches on focus and key context already. A mode variable would have to be pushed into every key context and kept consistent with focus across panels and windows, and when it drifts the user types commands into a message. |
| Modeless chords only (every command uses `ctrl`, `alt` or `cmd`) | Element, Zed's default keymap | Fine for occasional use, but scrolling, selecting and replying to messages are frequent, and chords for all of them are slow. kyubi keeps this layer anyway: the palette, the switcher and every `ctrl-w` command are chords that work from anywhere, including the composer. |

Focus-as-mode gives the vim speed where nothing is being typed, and it
cannot get out of sync because the mode *is* the focus. The chord layer
means a user who never learns the bare keys can still drive everything
from the palette.

Whether the vim-like bare keys should be the default, or an opt-in
preset beside a "standard" preset that binds only chords, is a choice
for the user (see open-questions.md). The tables below are the vim-like
preset.

### Key contexts

```mermaid
flowchart TB
    Root["Root (gpui-component)"] --> Workspace
    Workspace --> TabGroup
    TabGroup --> Panel["Panel view=…"]
    Panel --> RoomList
    Panel --> Timeline
    Panel --> ThreadPanel
    ThreadPanel --> Timeline2["Timeline"]
    ThreadPanel --> Composer2["Composer"]
    Timeline --> TimelineEvent
    Timeline2 --> TimelineEvent2["TimelineEvent"]
    Panel --> Composer
    Composer --> Input["Input (gpui-base)"]
    Composer2 --> Input2["Input"]
    RoomList --> Input3["Input (filter)"]
    Root --> Palette["Palette mode=commands|switcher"]
    Palette --> Input4["Input (query)"]
    Root --> HintMode
    Root --> Dialog["dialogs, media viewer"]
```

Overlays are mounted under `Root`, outside `Workspace` (**proposed**).
GPUI runs key bindings before `on_key_down` listeners (`gpui-pre` 0.3.14
`src/window.rs`, the dispatch loop precedes
`finish_dispatch_key_event`). An overlay inside `Workspace` would
therefore see `f`, `space` and `:` taken by workspace bindings before
its own handlers ran, and hint mode's own alphabet contains `f`. Mounted
under `Root`, no workspace, tab-group or panel binding matches while an
overlay has focus. The overlay's focus trap keeps `Root`'s `tab` binding
from moving focus out.

Three facts about GPUI's matcher shape the keymap. All were read in
`gpui-pre` 0.3.14 (`src/keymap.rs`, `src/keymap/context.rs`,
`src/window.rs`):

1. **Deeper contexts win; later bindings win at equal depth.** A
   binding's depth is the deepest position in the focused element's
   context stack at which its predicate matches. Among bindings for the
   same keystrokes, the deepest wins, and at equal depth the one added
   later wins.
2. **Bindings beat typing.** When a binding matches, GPUI dispatches it
   before text input, unless the key event has `prefer_character_input`
   set. On Windows that flag is set only for dead keys and AltGr input
   (`gpui-pre-windows` 0.3.14, `src/events.rs::process_key`). So a
   bare-letter binding in `Workspace` would fire while the user types in
   the composer.
3. **`!X` means "X nowhere on the stack".** A `Not` predicate fails if
   `X` matches at any depth of the full stack. An identifier such as
   `RoomList` matches whenever `RoomList` is on the stack, including
   when its filter `Input` is focused.

Hence two rules (**proposed**):

- **Every binding whose first keystroke is a printable key without
  `ctrl`, `alt` or `cmd` has `!Input` in its predicate.** The tables
  mark these "not in text". The conflict checker reports violations
  ([below](#conflict-detection)).
- **Overrides of `gpui-base`'s `Input` bindings are written
  `Composer > Input`** (or `Palette > Input`, `RoomList > Input`). Such
  a predicate matches at the `Input`'s depth, which is the same depth as
  `gpui-base`'s own `Input` bindings. kyubi's bindings are added after
  `gpui_component::init` installs its own, so kyubi's win. `gpui-base`
  0.11.0 binds, among others, `enter`, `shift-enter`, `secondary-enter`,
  `escape`, `up`, `down`, `tab`, `shift-tab`, `pageup` and `pagedown` in
  `Input`, and, on Windows and Linux, `ctrl-a`, `ctrl-c`, `ctrl-x`,
  `ctrl-v`, `ctrl-z`, `ctrl-y`, `ctrl-f` (search) and `ctrl-h` (replace)
  (`src/input/base/state.rs`). It binds neither `ctrl-w` nor `ctrl-k`.

### Multi-stroke sequences and the 1 s timeout

GPUI keystrokes separated by spaces form sequences (`"ctrl-w l"`).
`gpui-pre` 0.3.14 declares
`pub(crate) const PENDING_INPUT_TIMEOUT: Duration = Duration::from_secs(1)`
in `src/window.rs`. kyubi cannot change it. The timeout is not armed for
every pending sequence. It is armed only when one of these holds:

- the keystrokes typed so far are themselves a complete binding, so GPUI
  must decide between the short and the long binding;
- the focused element's input handler accepts text and the keystroke has
  a character (`key_char`), so the character must eventually be typed;
- the pending input is a lone modifier key;
- a timeout was already running for this sequence.

Otherwise the sequence waits until the next keystroke, with no limit.
Pending input is also dropped when focus changes:
`Window::pending_input` returns it only for the focus it started in.

Consequences for kyubi (**proposed** rules):

1. **No default binding is a strict prefix of another in overlapping
   contexts.** Then no sequence has a one-second ambiguity, and `g`
   followed by a pause and then `g` still means `g g`. The conflict
   checker reports user bindings that create such prefixes.
2. **No sequence that starts with a printable key is bound in a context
   that can contain a text input.** Otherwise every typed `j` would wait
   a second to see whether `k` follows (the vim `jk` escape trick). This
   is the `!Input` rule again.
3. **Prefixes usable inside text inputs are chords.** `ctrl-w` is the
   workspace prefix. On Windows a `ctrl-letter` keystroke carries no
   `key_char`, because GPUI drops control characters from `ToUnicode`'s
   result (`process_key`), so the text-input timeout is not armed.
   Whether the same holds on macOS and Linux needs a test (see
   open-questions.md).
4. **The which-key overlay pauses an armed timeout while it is shown**,
   using `Window::set_pending_input_timeout_paused`, so reading the
   overlay never races the flush. Under rule 1 this rarely matters for
   the default keymap.

### Default keymap

**Proposed.** `secondary` is GPUI's portable modifier: `cmd` on macOS,
`ctrl` on Windows and Linux; `KeyBinding::load` resolves it per OS. "Not
in text" means the predicate includes `&& !Input`. Action names are
illustrative of their namespaces; the registry fixes them. Keys such as
`?`, `<`, `+` and `:` depend on the keyboard layout and need a test on
non-US layouts.

#### Workspace

Context `Workspace`. These work anywhere in the window unless marked.

| Keys | Action | Not in text |
|---|---|---|
| `secondary-shift-p`, `f1` | `palette::Open` | |
| `:` | `palette::Open` | yes |
| `secondary-k` | `switcher::Open` (quick switcher) | |
| `space space` | `switcher::Open` | yes |
| `f` | `hint::Start` (activate target) | yes |
| `shift-f` | `hint::StartSplit` (open target in a new split) | yes |
| `?` | `help::Bindings` (all bindings for the focused context) | yes |
| `secondary-,` | `settings::Open` | |
| `space o r` / `o s` / `o k` / `o a` | open room list / settings / keymap editor / account manager | yes |
| `space o n` / `o t` / `o l` | open notifications / Tor status / log viewer | yes |
| `space o m` / `o i` / `o h` / `o b` / `o /` | open members / room info / thread list / space browser / search for the focused room | yes |
| `space l s` / `l o` / `l r` | save named layout / open named layout / reset to default | yes |
| `secondary-1` … `secondary-9` | `workspace::FocusGroup(n)`, in reading order | |
| `secondary-shift-n` | `workspace::NewWindow` | |
| `secondary-=` / `secondary--` / `secondary-0` | UI scale up / down / reset | |
| `secondary-q` | `app::Quit` | |

#### TabGroup

Context `TabGroup`. The `ctrl-w` sequences work inside text inputs,
because `ctrl-w` is a chord and `gpui-base` does not bind it.

| Keys | Action | Layout edit | Not in text |
|---|---|---|---|
| `ctrl-w h` / `j` / `k` / `l` (or arrow keys) | focus left / down / up / right | `focus_move` | |
| `ctrl-w w` / `ctrl-w shift-w` | focus next / previous group in reading order | `focus` | |
| `ctrl-w p` | focus previous group (most recent in `mru`) | `focus` | |
| `ctrl-w v` | split right, new group shows a copy of the active panel | `split` | |
| `ctrl-w s` | split below, likewise | `split` | |
| `ctrl-w shift-h` / `shift-j` / `shift-k` / `shift-l` | move the active panel to the neighbouring group, or to a new group at that edge | `move` | |
| `ctrl-w x` | swap with the next sibling group | `swap` | |
| `ctrl-w q`, `ctrl-w c` | close the active panel | `close` | |
| `ctrl-w o`, `ctrl-w z` | toggle zoom | `toggle_zoom` | |
| `ctrl-w =` | equalize the parent split | `resize` (`equalize`) | |
| `ctrl-w <` / `ctrl-w >` | narrower / wider by `RESIZE_STEP` | `resize` | |
| `ctrl-w -` / `ctrl-w +` | shorter / taller | `resize` | |
| `ctrl-tab` / `ctrl-shift-tab` | next / previous tab | `activate` | |
| `g t` / `g shift-t` | next / previous tab | `activate` | yes |
| `alt-1` … `alt-9` | activate tab n | `activate` | |
| `ctrl-shift-pageup` / `ctrl-shift-pagedown` | move the tab left / right within its group | `move` | |
| `cmd-w` (macOS only) | close the active panel | `close` | |

`ctrl-w o` toggles zoom rather than closing the other windows as in vim:
zoom is reversible, and closing is one key away with `ctrl-w q`. Whether
`alt-digit` reaches the binding on macOS, where Option-digit types a
character, needs a test.

#### RoomList

Context `RoomList`. The filter field is `RoomList > Input`. "Target
group" means the most recently focused tab group other than the room
list's own, or a new split to the right when there is none.

| Keys | Action | Not in text |
|---|---|---|
| `j` / `down`, `k` / `up` | next / previous row | yes |
| `g g` / `home`, `shift-g` / `end` | first / last row | yes |
| `ctrl-d` / `ctrl-u` | half a page down / up | yes |
| `enter`, `o`, `l` | open the room as a tab in the target group, or activate it if already open there | yes |
| `v` / `s` | open in a new split right of / below the target group | yes |
| `/` | focus the filter | yes |
| `a` / `shift-a` | next / previous account filter (all, then each account) | yes |
| `u` / `shift-u` | next / previous room with unread messages | yes |
| `shift-r` | mark the room read, from that row's account only | yes |
| `i` / `m` | room info / members, in the target group | yes |
| `escape` (in the filter) | clear the filter and focus the list | `RoomList > Input` |

#### Timeline

Context `Timeline`. When the timeline has focus, one event row is always
selected and holds focus, so these bindings apply alongside the
`TimelineEvent` ones.

| Keys | Action | Not in text |
|---|---|---|
| `j` / `down`, `k` / `up` | select next / previous event | yes |
| `ctrl-d` / `ctrl-u`, `pagedown` / `pageup` | half a page / a page | yes |
| `shift-g`, `end` | select the newest event and resume following the tail | yes |
| `g g`, `home` | select the oldest loaded event and paginate backwards | yes |
| `g u` | jump to the first unread event (the read marker) | yes |
| `i`, `a` | focus the composer | yes |
| `/` | search this room | yes |

#### TimelineEvent

Context `TimelineEvent`, on the selected row. The row's context carries
`own` when the event was sent by the panel's account and
`kind=message|media|state|other`.

| Keys | Action | Not in text |
|---|---|---|
| `r` | reply | yes |
| `t` | open the thread, or start one from this event (threads module) | yes |
| `e` (`TimelineEvent && own`) | edit | yes |
| `shift-d` | redact, after a confirmation dialog | yes |
| `+` | open the reaction picker | yes |
| `1` … `9` | toggle the nth existing reaction | yes |
| `y` / `shift-y` | copy the plain text / copy a permalink | yes |
| `enter`, `o` | open: the media viewer, the event's one link, or link hints when there are several | yes |
| `shift-v` | open the event's text read-only, for keyboard selection and copying | yes |
| `>` / `@` | quote into the composer / mention the sender in the composer | yes |
| `u` | show the sender in the members view | yes |
| `g s` | view the event source (JSON) | yes |
| `.`, `shift-f10`, `menu` | the action menu for this event | yes for `.` |

#### Composer

Context `Composer`, around `gpui-base`'s `Input`. The composer adds
`empty` to its context when the draft is empty and `completing` while a
completion menu is open. Whether the predicate grammar accepts the
parenthesized forms below needs a test.

| Keys | Predicate | Action |
|---|---|---|
| `enter` | `Composer > Input` | send; with `completing`, accept the completion |
| `shift-enter` | `Input` (gpui-base default) | new line |
| `secondary-enter` | `Composer > Input` | send |
| `escape` | `Composer > Input` | in order: close the completion menu, cancel the pending reply or edit, leave the composer (focus the selected event) |
| `up` | `(Composer && empty) > Input` | edit the last message this account sent |
| `tab` / `shift-tab` | `Composer > Input` | next / previous completion; with no menu open, complete the word before the caret |
| `secondary-b` / `secondary-i` / `` secondary-` `` | `Composer > Input` | bold / italic / inline code (Markdown markers around the selection) |
| `secondary-u` | `Composer` | attach a file through the platform's file dialog |
| `secondary-shift-a` | `Composer` | send as: reopen this room through another account that has joined it |

`tab` completes instead of moving focus, so `escape` is the documented
way out of the composer. That keeps the composer from being a keyboard
trap (WCAG 2.2 SC 2.1.2,
<https://www.w3.org/TR/WCAG22/#no-keyboard-trap>).

#### ThreadPanel

Context `ThreadPanel`, around the thread's timeline and composer. The
bindings are `kyubi-feature-threads`' keymap fragment; the view is
hosted by `kyubi-ui`.

| Keys | Action | Not in text |
|---|---|---|
| `g r` | select the thread root | yes |
| `g p` | focus the parent room's timeline panel, opening it if closed | yes |
| `q` | close the thread panel and focus the parent timeline | yes |
| `shift-s` | toggle the thread subscription (MSC4306; gated per account) | yes |

#### Palette

Context `Palette`, with `mode=commands` for the command palette and
`mode=switcher` for the quick switcher. The query field is
`Palette > Input`.

| Keys | Predicate | Action |
|---|---|---|
| `up` / `down`, `ctrl-p` / `ctrl-n` | `Palette > Input` | previous / next entry |
| `enter` | `Palette > Input` | run the action, or open the room |
| `secondary-enter` / `shift-enter` | `Palette mode=switcher > Input` | open the room in a split right / below |
| `tab` | `Palette > Input` | fill the query with the selected entry |
| `alt-enter` | `Palette mode=commands > Input` | edit the selected action's binding in the keymap editor |
| `escape` | `Palette > Input` | close and restore the previous focus |

`HintMode` (below) reads raw key-down events instead of bindings,
because its labels change every time it opens.

## Keyboard tools: which-key, palette, switcher, hints

### Which-key overlay

**Proposed.** The `Workspace` entity subscribes with
`cx.observe_pending_input(window, …)`. When
`Window::pending_input_keystrokes()` returns a non-empty sequence that
is still pending after `keyboard.which_key_delay` (proposed default 300
ms, a setting in [configuration.md](configuration.md)), the overlay
appears at the bottom of the focused tab group:

- Its entries come from `Window::possible_bindings_for_input(pending)`,
  grouped by the next keystroke. An entry is labelled with the first
  line of the action's documentation (`App::action_documentation()`,
  built from doc comments), or, for a prefix, with the group name from
  kyubi's key-group registry (`ctrl-w` → "Window", `space o` → "Open",
  `g` → "Go to"). GPUI bindings carry no description, so the group names
  are kyubi data that the default keymap, feature modules and user
  keymap files can all contribute.
- When `Window::pending_input()` reports an armed timeout, the overlay
  shows the time remaining and pauses it with
  `set_pending_input_timeout_paused` while visible.
- **The overlay never takes focus.** Pending input belongs to the focus
  it started in, so a focus change would discard the sequence.
- `escape` while a sequence is pending should cancel it without also
  running the focused element's `escape` binding (leaving the composer,
  for instance). Whether GPUI's replay of the unmatched sequence
  dispatches `escape` afterwards needs a test. If it does, the overlay
  intercepts it with `App::intercept_keystrokes` (see
  open-questions.md).

All API names above exist in `gpui-pre` 0.3.14 (`src/window.rs`,
`src/app/context.rs`).

### Command palette

**Proposed.** The palette is the universal entry point. It lists every
action that can run where focus was when it opened, each with its
binding.

- **Entries.** All registered action names (`App::all_action_names()`)
  filtered with
  `Window::is_action_available_in(action, &previous_focus)`. kyubi's
  action registry adds a human title, a group and, for actions with
  arguments, preset entries ("Split right", "Split below", "Open
  settings: room scope"). A toggle shows unavailable actions, greyed
  out, with the reason.
- **Binding shown.** From
  `Window::highest_precedence_binding_for_action_in(action, &previous_focus)`,
  rendered with gpui-component's `Kbd`.
- **Running.** Closing the palette restores focus to `previous_focus`
  and then dispatches the action, so it runs exactly as if its key had
  been pressed there.
- **Ranking.** Fuzzy match on title and action name, with recently run
  actions first.

### Quick switcher

**Proposed.** `secondary-k` opens the palette in `mode=switcher`. It
lists the rooms and spaces of every account, plus the open panels:

- Each entry shows the room's name, canonical alias or DM partner, and
  its account marker. A room joined by two accounts appears twice.
- Matching is local, over the merged room lists. Nothing is sent to a
  server while typing.
- `enter` opens the room as a tab in the focused group, or activates it
  if it is already open there; `secondary-enter` and `shift-enter` open
  it in a split. Opening a room starts that one account's room
  subscription; no other account acts (D11).
- Rooms the user has not joined are reached through `room::Join` in the
  command palette, not the switcher.

### Hint mode

**Proposed.** `f` labels every visible actionable element, vimium-style,
so that any item on screen is two or three keystrokes away:

- **Targets.** Tab groups (focus), tabs (activate), room list rows
  (open), timeline events (select), links and mentions inside events
  (open), reactions (toggle), buttons (press) and the composer (focus).
  Elements opt in through a `kyubi-ui` wrapper,
  `hint_target(id, action)`, which records its bounds during prepaint
  into a window-scoped registry while hint mode is starting. Virtualized
  lists draw only visible rows, so only visible rows register.
- **Labels.** Drawn from `keyboard.hint_alphabet` (proposed default
  `asdfghjkl`). With `n` targets and an alphabet of `k` letters, every
  label has length `ceil(log_k n)`. Labels of equal length are
  prefix-free, so a label completes the moment its last letter is typed.
  They are assigned in reading order.
- **Input.** The overlay takes focus with key context `HintMode` and
  handles raw key-down events. Typing narrows the labels, `backspace`
  removes a letter, and `escape` or a letter that matches nothing
  cancels. Completing a label runs the target's action. `shift-f` runs
  the target's "open in a split" variant where it has one.
- **Focus.** On cancel, focus returns to where it was. On success, it
  goes wherever the action puts it.

## Mouse gestures and their keyboard equivalents

**Proposed.** Every mouse affordance has a keyboard path. The rows below
are the ones that most often lack one.

| Mouse gesture | Keyboard equivalent |
|---|---|
| Drag a split divider | `ctrl-w <`, `>`, `-`, `+`, `=`; the divider is also an accessibility `Splitter` with increment and decrement actions |
| Drag a tab to another group or an edge | `ctrl-w shift-h/j/k/l`; `ctrl-shift-pageup/pagedown` within a group |
| Click a panel to focus it | `ctrl-w h/j/k/l`, `ctrl-w w`, `secondary-1..9`, hint mode |
| Scroll the timeline | `j`/`k`, `ctrl-d`/`ctrl-u`, `pageup`/`pagedown`, `g g`, `shift-g` |
| Select part of a message's text | `shift-v` opens the text read-only; select with `shift`+arrows and copy |
| Right-click context menu | `.`, `shift-f10` or the `menu` key on the selected item |
| Hover to see a timestamp, read receipts or a reaction's senders | Shown on the selected row: selection reveals everything hover reveals |
| Click a link, mention or avatar | `o` on the event, hint mode, `u` for the sender |
| Click a reaction | `1` … `9` on the selected event, `+` for the picker |
| Drop a file on the composer | `secondary-u`, or paste an image from the clipboard |
| Click a room in the list | `enter`, the quick switcher |

## Focus rules

**Proposed** unless marked.

- **One focused panel per window** (glossary). Inside it, one element
  has GPUI focus: a row, the composer or a field.
- **Decided (D11).** Read receipts and typing notices go only from the
  focused panel's account. A typing notice is sent only while that
  panel's composer has focus and a non-empty draft. A read receipt is
  sent only when the focused panel's timeline is at its tail and the
  window is active. Moving focus between panels of different accounts is
  therefore a privacy-relevant act, and the focus frame makes it
  visible.
- **Panels without one account.** A focused merged room list,
  notifications view or any panel whose context spans accounts sends no
  receipts and no typing notices. Explicit commands on one row, such as
  `shift-r` (mark read) in the room list, act through that row's account
  alone. D11 restricts automatic sending and fan-out, and a deliberate
  action on one account is neither.
- **Focus moves only on user action.** Incoming messages, notifications
  and sync never move focus. Opening a room focuses its composer
  (setting `ui.focus_composer_on_open`, proposed default on); with the
  setting off, it focuses the newest event.
- **Closing** a panel moves focus as the `close` edit defines (the most
  recent live group in `mru`).
- **Overlays** (palette, switcher, hint mode, dialogs, the media viewer)
  trap focus while open and restore the previous focus on close.
  `gpui-base` 0.11.0 has a `focus_trap` module to build on.
- **Tab order.** `tab` and `shift-tab` walk tab stops in window order:
  `gpui-base`'s `Root` binds them to `Window::focus_next` and
  `focus_prev`. Each panel's root is a GPUI tab group (`.tab_group()`),
  so a panel's stops stay together. Inside a text input `tab` belongs to
  the input.

**Focus-visible styling.** GPUI's `.focus_visible(…)` applies a style
only when focus came from the keyboard
([research/gpui.md](research/gpui.md) §4). kyubi uses it for a 2 px ring
in the `focus_ring` token, offset 1 px, on the focused element. The
focused tab group gets a 1 px accent frame and an active-coloured tab
bar *always*, mouse or not, because which panel has focus decides which
account sends receipts. Both indicators must reach 3:1 contrast against
adjacent colours (WCAG 2.2 SC 1.4.11,
<https://www.w3.org/TR/WCAG22/#non-text-contrast>); the theme validator
checks this
([Themes and appearance](#themes-and-appearance)).

## Keymap files, feature bindings and conflicts

### User keymap files

**Proposed.** The user keymap is `<config>/keymap.{jsonc|yaml|toml}`
([architecture.md](architecture.md#on-disk-layout)), in any of the three
formats, read and edited through `kyubi-settings`' adapters
([configuration.md](configuration.md)). GPUI has no keymap-file loader,
and Zed's `keymap_file` is GPL-3.0-or-later, so kyubi writes its own
(D3; [research/gpui.md](research/gpui.md) §3). The file format is
kyubi's:

```jsonc
// <config>/keymap.jsonc
{
  "$schema": "./schemas/keymap.schema.json",
  "groups": { "space g": "Go to" },             // which-key labels for prefixes
  "sections": [
    {
      "context": "Timeline && !Input",
      "bindings": {
        "ctrl-j": "timeline::SelectNext",
        "space g u": "timeline::JumpToFirstUnread",
        "q": false                              // remove the default binding of q here
      }
    },
    {
      "context": "TabGroup",
      "bindings": {
        "ctrl-w |": { "action": "workspace::Split", "args": { "axis": "horizontal", "side": "after" } }
      }
    }
  ],
  "unbind": [ { "keys": "ctrl-w o", "action": "workspace::ToggleZoom" } ]
}
```

```toml
# <config>/keymap.toml: the same file
[groups]
"space g" = "Go to"

[[sections]]
context = "Timeline && !Input"
[sections.bindings]
"ctrl-j" = "timeline::SelectNext"
"space g u" = "timeline::JumpToFirstUnread"
"q" = false
```

- **Values.** A binding is an action name, an `{ action, args }` table,
  or `false`. `false` is used instead of `null` because TOML has no
  null. It becomes GPUI's `zed::NoAction`, which disables
  lower-precedence bindings for those keys in that context. An `unbind`
  entry becomes `zed::Unbind(action)`, which removes the named action
  from those keys in every context. Both actions exist in `gpui-pre`
  0.3.14 (`src/action.rs`).
- **Loading.** For each entry the loader builds the action with
  `App::build_action(name, args)`, parses the predicate with
  `KeyBindingContextPredicate::parse`, and builds the binding with the
  fallible `KeyBinding::load`. Each binding is tagged with a
  `KeyBindingMetaIndex` naming its source layer (defaults, a feature
  module by ID, or the user file). An invalid entry becomes a diagnostic
  with file, line and reason, and the rest of the file still applies.
- **Layers.** `App::clear_key_bindings` removes every binding, including
  the ones `gpui_component::init` installed, and `gpui-base`'s
  per-component `init` functions are `pub(crate)`. So right after
  `gpui_component::init`, kyubi snapshots that layer:
  `App::key_bindings()` returns the `Keymap`, whose `bindings()`
  iterator yields `KeyBinding`s, which are `Clone` (`gpui-pre` 0.3.14
  `src/app.rs`, `src/keymap.rs`). On every reload the keymap is rebuilt
  with `clear_key_bindings` and `bind_keys` in a fixed order: the
  snapshot, kyubi defaults, feature modules in ID order, the user file.
  Because later bindings win at equal depth, the user file overrides
  everything at the same context depth. A test asserts that the snapshot
  is non-empty and that `Input` editing keys still work after a reload.
- **Schema.** `kyubi-settings` generates
  `<config>/schemas/keymap.schema.json` at startup and whenever the set
  of active modules changes. It is built from GPUI's action registry:
  `App::all_action_names()`, `App::action_schemas(&mut generator)` for
  argument schemas, `App::action_documentation()` for descriptions, and
  `App::deprecated_actions_to_preferred_actions()` for deprecation
  messages ([research/gpui.md](research/gpui.md) §3). A binding value
  validates against a `oneOf` of `false`, the string names of actions
  that take no arguments, and one `{ action, args }` object per action
  with arguments. `context` is a string with the registered key-context
  names offered as completions; the expression itself is checked by the
  loader, since JSON Schema cannot parse it. The same schema validates
  all three formats after parsing, as for settings
  ([configuration.md](configuration.md)).
- **Profiles.** A profile may carry `profiles/<name>/keymap.*`, layered
  after the user file (proposed; [configuration.md](configuration.md)
  owns the profile scope).

The **keymap editor** view lists every binding with its source layer,
context and action, edits the user file losslessly, and shows the
conflict checker's findings. YAML editing depends on Q8
([open-questions.md](open-questions.md)).

### Feature-module bindings

**Proposed;** the trait is defined in
[features-and-mscs.md](features-and-mscs.md). A feature module
contributes a default keymap fragment as data: keystrokes, action name,
JSON arguments and a context string, plus key-group names and any new
key-context identifiers. Fragments go through the same loader as user
files, so they are validated the same way.

Fragments are installed for every compiled-in module whose user flag is
on. Gating per account and per room happens through action availability:
a view registers a module's action listeners only when the module's gate
passes for that panel's context. An action with no listener on the
dispatch path does not stop propagation, so GPUI tries the next matching
binding or lets the key through to text input (dispatch loop in
`gpui-pre` 0.3.14 `src/window.rs`). A module's bindings may only name
actions in its own namespace.

### Conflict detection

**Proposed.** GPUI's predicates are boolean expressions, so overlap
between two predicates is not decidable by inspecting them. kyubi checks
bindings against the context stacks it actually produces instead:

1. Every view and overlay registers the key-context stacks it can
   produce, for example
   `Workspace > TabGroup > Panel view=timeline > Timeline > TimelineEvent own`
   or `… > Composer empty > Input`.
2. For every stack and every keystroke sequence that appears in the
   keymap, the checker calls
   `Keymap::bindings_for_input(sequence, stack)`, which returns the
   winning bindings and whether the sequence is also pending (a prefix
   of a longer binding).

| Finding | Severity in defaults and modules | Severity in the user file |
|---|---|---|
| Two bindings for the same keys in the same stack from the same layer, different actions | error | warning |
| A user binding overriding a default | — | info |
| A sequence that is both complete and a prefix in some stack (arms the 1 s timeout) | error | warning |
| A printable first keystroke reachable in a stack containing `Input` | error | warning ("typing … will run …") |
| An unknown action, or arguments that fail the action's schema | error | error (entry skipped) |
| A deprecated action name | error | warning naming the replacement |
| A chord the OS reserves (for example `alt-f4` and `alt-space` on Windows, `cmd-space` and `cmd-tab` on macOS, `ctrl-space` for IME switching) | error | warning |
| An action bound only in stacks where no view handles it | warning | warning |

A unit test runs the checker over the defaults plus every feature module
and fails on any error. The keymap editor runs it on every user edit.

## The timeline

### Rendering with ListState

**Proposed.** Each timeline panel owns a GPUI `ListState` and a mirror
of the timeline's items. Verified API, all present in `gpui-pre` 0.3.14
`src/elements/list.rs`:

- `ListState::new(0, ListAlignment::Bottom, overdraw)`: `Bottom` is
  documented as "like a chat log".
- `set_follow_mode(FollowMode::Tail)`: the list scrolls with the tail
  while scrolled to the bottom, and re-engages when the user returns
  there. `pause_following_tail()` freezes the position without leaving
  tail mode.
- `splice(old_range, count)` and
  `splice_focusable(old_range, focus_handles)`, `reset`,
  `remeasure_items(range)`, `set_item_measurement_readiness`,
  `scroll_to_reveal_item`, `logical_scroll_top`, `set_scroll_handler`.

The list's module documentation warns that rows outside the viewport
must not change height unless the list is told through `splice` or
`reset`. kyubi follows that rule strictly.

### What the timeline stream carries

`matrix_sdk_ui::timeline::Timeline::subscribe()` returns the current
items and a stream of `Vec<VectorDiff<Arc<TimelineItem>>>`
(matrix-sdk-ui 0.20.0, `src/timeline/mod.rs`). `TimelineItem::new` is
`pub(crate)` there (`src/timeline/item.rs`), so code outside
matrix-sdk-ui cannot construct one, and a UI test fake could not produce
them. **Proposed:** the account actor converts each item into a
kyubi-owned `TimelineRow` (stable ID from `TimelineItem::unique_id()`,
sender, timestamp, a content enum, shield state, and access to the raw
JSON for feature renderers) and forwards `Vec<VectorDiff<TimelineRow>>`
through the `AccountHandle`. The renderer registry
([features-and-mscs.md](features-and-mscs.md)) then matches on
`TimelineRow` content.

### Applying VectorDiffs

A GPUI-side `cx.spawn` loop drains the stream, applies each batch to the
mirror and the `ListState` together, and calls `cx.notify()` once per
batch ([architecture.md](architecture.md#runtimes-and-threads)). The
`VectorDiff` variants are those of `eyeball-im` 0.9.1, the version
matrix-sdk 0.20.0 uses:

| `VectorDiff` | `ListState` call (`len` = item count before the diff) |
|---|---|
| `Append { values }` | `splice(len..len, values.len())` |
| `PushBack { value }` | `splice(len..len, 1)` |
| `PushFront { value }` | `splice(0..0, 1)` |
| `Insert { index, value }` | `splice(index..index, 1)` |
| `Set { index, value }` | `splice_focusable(index..index + 1, [handle])`, keeping the row's focus handle |
| `Remove { index }` | `splice(index..index + 1, 0)` |
| `PopBack` / `PopFront` | `splice(len - 1..len, 0)` / `splice(0..1, 0)` |
| `Truncate { length }` | `splice(length..len, 0)` |
| `Clear` | `reset(0)` |
| `Reset { values }` | `reset(values.len())`, then re-select by stable ID |

Rows that hold a focus handle are always spliced with
`splice_focusable`, passing the existing handle, so a `Set` (an edit, a
late decryption, a reaction) does not drop focus. Selection is stored as
the row's stable ID, not its index, and is re-resolved after every
batch.

**Back-pagination.** When the scroll handler reports that
`logical_scroll_top()` is within 10 items of the oldest loaded item, the
panel sends one paginate command to its account actor
(`paginate_backwards(20)` on the SDK side), with at most one request in
flight.

### Late media and remeasuring

Media arrives after the row is first laid out. Images are fetched
through the account actor (authenticated media, over Tor when the
account uses it), decrypted, decoded on GPUI's background executor, and
handed to `img()` as an in-memory `ImageSource`. A URL is never passed
to `img()` ([research/gpui.md](research/gpui.md) §6;
[privacy-and-security.md](privacy-and-security.md)).

- When the event's `info` carries `w` and `h`, the row reserves the
  scaled box at once, so its height never changes and no remeasure is
  needed.
- When it does not, `set_item_measurement_readiness` reports the row as
  not ready while its media is pending, so its measured height stays
  provisional. When the image decodes, the panel calls
  `remeasure_items(ix..ix + 1)` and requests a frame.
- While the user has a selection above the tail,
  `pause_following_tail()` keeps their place when rows below grow.

### Keyboard selection and focusable rows

**Proposed.**

- Selection is a `TimelineRow` stable ID. `j`/`k` skip virtual items
  (date dividers, the read marker, the timeline start).
- The selected row owns a `FocusHandle` and receives GPUI focus. Its
  element pushes the `TimelineEvent` key context. Because the row was
  spliced with `splice_focusable`, the list keeps rendering it when it
  scrolls out of view, so keyboard actions on it keep working
  ([research/gpui.md](research/gpui.md) §4, §7).
- Selecting any row but the newest calls `pause_following_tail()`.
  `shift-g` selects the newest and calls
  `set_follow_mode(FollowMode::Tail)` again.
- Moving the selection calls `scroll_to_reveal_item(ix)`.
- The selected row shows what hover shows elsewhere: full timestamp,
  read receipts, reaction senders, the shield explanation and the action
  hints.

### Rich text: formatted_body to kyubi's span model

**Proposed.** Received HTML is never rendered as HTML. A sanitizer in
`kyubi-ui` converts `formatted_body` (format `org.matrix.custom.html`)
into kyubi's own `RichText` model, and GPUI draws that with
`StyledText::with_runs` and `InteractiveText`. gpui-component's Markdown
and HTML renderer is not used for received messages: kyubi needs the
spec's allowlist, its own link and mention handling, and stable
accessibility IDs.

- **Allowlist.** The spec's suggested tags: `del`, `h1`–`h6`,
  `blockquote`, `p`, `a`, `ul`, `ol`, `sup`, `sub`, `li`, `b`, `i`, `u`,
  `strong`, `em`, `s`, `code`, `hr`, `br`, `div`, `table`, `thead`,
  `tbody`, `tr`, `th`, `td`, `caption`, `pre`, `span`, `img`, `details`,
  `summary`. Attributes are limited to the spec's list: `span` with
  `data-mx-bg-color`, `data-mx-color`, `data-mx-spoiler` and
  `data-mx-maths`; `a` with `href` only for the schemes `https`, `http`,
  `ftp`, `mailto` and `magnet`; `img` with `src` only for `mxc://`; `ol`
  with `start`; `code` with `language-*` classes; `div` with
  `data-mx-maths`. `mx-reply` is stripped together with its content, as
  are `script` and `style`. Any other tag is dropped and its text kept
  ([spec v1.19, m.room.message msgtypes](https://spec.matrix.org/v1.19/client-server-api/#mroommessage-msgtypes)).
- **Model.** Blocks: paragraph, heading (1–6), quote, list (ordered with
  `start`), list item, code block (language), rule, table, details and
  summary. Inlines: text, bold, italic, underline, strike, code,
  superscript, subscript, link, mention (user, room or event), colour,
  spoiler (with reason), image and line break.
- **Links and mentions.** `matrix:` URIs and `https://matrix.to/#/…`
  links are parsed with `kyubi-core`'s verified Matrix URI parser and
  become in-app navigation through the panel's account. Other links show
  their real target when the selection reaches them, and opening one
  goes through the OS after the confirmation policy in
  [privacy-and-security.md](privacy-and-security.md).
- **Inline images** render only if the setting allows; otherwise their
  `alt` text shows. Any image fetch goes through the account actor.
- **Limits.** Nesting is capped at 32 levels, with deeper content
  flattened into its parent block, and spans and text length are capped
  per event. Colours from `data-mx-color` must be `#RRGGBB`. They are
  adjusted to keep 4.5:1 contrast against the theme's background, and
  ignored under a high-contrast theme.
- **Fallback.** Without `formatted_body`, or when sanitizing leaves
  nothing, `body` is shown as plain text with URLs detected. Received
  plain text is not parsed as Markdown.
- **Testing.** The sanitizer is fuzzed and property-tested (no output
  contains a disallowed construct; output size is bounded by input
  size). It is tested, not verified.

## The composer

**Proposed** unless marked.

- **Binding.** A composer is part of its panel and bound to the panel's
  (account, room) or (account, room, thread root). Its header always
  names the sending account with its marker
  ([architecture.md](architecture.md#data-flow)). Sending goes to that
  account's actor and through matrix-sdk's send queue, so the local echo
  appears at once.
- **Input and IME.** The composer is `gpui-base`'s multi-line `Input`.
  Its `InputBaseState` implements `EntityInputHandler`, so platform IME
  composition, marked text and candidate-window placement work without
  kyubi code (UTF-16 ranges; [research/gpui.md](research/gpui.md) §6).
  kyubi implements its own `EntityInputHandler` only if mention pills
  turn out to need an element `Input` cannot host. Whether kyubi's
  `Composer > Input` overrides of `enter`, `escape`, `up` and `tab`
  interfere with an active IME composition or the input's own menus
  needs a test (see open-questions.md).
- **Markdown.** The draft is Markdown. On send, kyubi renders it to
  `formatted_body` restricted to the same allowlist the sanitizer
  accepts, and puts the plain text in `body`. If the Markdown produces
  no formatting, only `body` is sent. The setting `composer.markdown`
  turns this off.
- **Mentions.** `@` opens a completion menu over the room's members as
  seen by the panel's account; `#` completes rooms. A chosen mention is
  an atomic range in the draft model (deleted as a unit, kept in place
  by edits around it). On send it becomes a
  `https://matrix.to/#/@user:server` link in `formatted_body`, the
  display name in `body`, and an entry in `m.mentions`
  ([spec, user and room mentions](https://spec.matrix.org/v1.19/client-server-api/#user-and-room-mentions)).
  Room-wide `@room` requires an explicit completion and sets
  `m.mentions.room`.
- **Replies.** `r` on an event sets the draft's reply target, shown
  above the input with the quoted sender; `escape` clears it. Sending
  uses matrix-sdk-ui's `Timeline::send_reply`. Reply fallbacks are not
  added
  ([spec, rich replies](https://spec.matrix.org/v1.19/client-server-api/#rich-replies)).
- **Edits.** `e` on an own event, or `up` in an empty composer, loads
  the event's text into the draft in edit mode, shown with an "editing"
  bar. Sending calls `Timeline::edit`, which sends an `m.replace` with
  `m.new_content`
  ([spec, event replacements](https://spec.matrix.org/v1.19/client-server-api/#event-replacements)).
  `escape` cancels and restores the previous draft.
- **Typing notices** follow D11 (focused panel only) and the user's
  typing-notice setting.
- **Slash commands** come from feature modules' composer commands and
  complete like mentions ([features-and-mscs.md](features-and-mscs.md)).
- **Drafts** survive panel moves (the entity is kept) and restarts
  (stored encrypted with the account, not in the layout file).

## Themes and appearance

R3: light and dark themes, following the system by default.

### Appearance setting

**Proposed** (the setting's definition belongs to
[configuration.md](configuration.md)):

```toml
[appearance]
mode = "system"          # "system" | "light" | "dark"; default "system"
light_theme = "kyubi-light"
dark_theme = "kyubi-dark"
```

The default is `system`, so R3 holds with no configuration.
gpui-component's `Theme` is an app-wide `Global` with
`ThemeMode::{Light, Dark}` and no system variant (gpui-component 0.11.0
`src/theme/mod.rs`). Every window therefore shows the same mode, and
`appearance.mode` has max scope `application` until kyubi stops relying
on the global theme for colours.

### Following the OS

In `system` mode the `Workspace` entity of every window subscribes with
`cx.observe_window_appearance(window, …)`. On each callback it calls
`Theme::sync_system_appearance(Some(window), cx)`, which reads
`window.appearance()` rather than the app-level value because of a Linux
bug (gpui-kit issue #104, cited in the 0.11.0 source). All windows write
the same global, so the last callback wins. A window opened later reads
`window.appearance()` once at creation. gpui-component does not
subscribe to appearance changes itself
([research/gpui.md](research/gpui.md) §5), so without this code kyubi
would keep its startup theme.

How GPUI learns of the change on each platform:

| Platform | Mechanism | Evidence |
|---|---|---|
| Windows | Handles `WM_SETTINGCHANGE` whose parameter is `"ImmersiveColorSet"`, re-reads the system appearance, fires the appearance callback, and calls `configure_dwm_dark_mode` for the native title bar | read in `gpui-pre-windows` 0.3.14 `src/events.rs`, `src/util.rs` |
| Linux | Reads `ColorScheme` from the XDG Settings portal through `ashpd` and receives change events | [research/gpui.md](research/gpui.md) §5 (Zed main) |
| macOS | GPUI's macOS backend reports the window's effective appearance | not read for this document; covered by the appearance test below |

### Forcing light or dark, and the Windows title bar

`App::set_window_appearance(Option<WindowAppearance>)` forces the native
chrome. In `gpui-pre` 0.3.14 the platform trait's default implementation
is empty, and the documentation says it is a no-op except on macOS,
where it sets `NSApplication.appearance` and windows stop tracking the
system until `None` is passed (`src/app.rs`, `src/platform.rs`).

On Windows, GPUI calls `configure_dwm_dark_mode(hwnd, appearance)` at
window creation and on every system change, always with the *system*
appearance (`gpui-pre-windows` 0.3.14 `src/window.rs`, `src/events.rs`).
A user who forces `dark` on a light Windows desktop would get a dark
window under a light native title bar.

**Proposed:**

- On macOS, `mode = light|dark` calls `set_window_appearance(Some(…))`,
  and `mode = system` calls it with `None`.
- On Windows and macOS, kyubi draws its own title bar: windows open with
  `TitlebarOptions { appears_transparent: true, .. }`, and
  gpui-component's `TitleBar` draws the caption in theme colours. The
  native caption's colour then no longer matters.
- On Linux, kyubi requests client-side decorations
  (`WindowDecorations::Client`) and falls back to server-side
  decorations, which follow the desktop theme, where the compositor does
  not support them.

### Theme files and tokens

**Proposed.** A kyubi theme is a set of semantic tokens for one mode.
Files live in `<config>/themes/<name>.{jsonc|yaml|toml}`, are validated
against a generated `<config>/schemas/theme.schema.json`, and are
hot-reloaded through `kyubi-settings`' watcher. At load, kyubi maps its
tokens onto gpui-component's `Theme` colours, so gpui-component widgets
and kyubi's own elements share one palette. gpui-component's JSON
`ThemeRegistry` is not exposed to users; it accepts only JSON, and
kyubi's themes follow R7's three formats.

| Token group | Tokens |
|---|---|
| Surfaces | `background`, `surface`, `surface_raised`, `overlay`, `border`, `divider` |
| Text | `text`, `text_muted`, `text_disabled`, `link`, `code_background` |
| State | `accent`, `focus_ring`, `selection`, `hover`, `danger`, `warning`, `success` |
| Matrix | `mention_highlight`, `unread_badge`, `highlight_badge`, `own_message`, `spoiler`, `shield_warning`, `shield_error` |
| Accounts | `account_1` … `account_8`: accent colours for identity markers |
| Hints | `hint_label_background`, `hint_label_text` |

Built-in themes: `kyubi-light`, `kyubi-dark`,
`kyubi-high-contrast-light` and `kyubi-high-contrast-dark`. A theme
validator, run on load and in CI for the built-ins, checks text tokens
against their surfaces for 4.5:1 contrast and `focus_ring`, `border`,
`accent` and the account colours for 3:1 (WCAG 2.2 SC 1.4.3 and 1.4.11).
Failures are diagnostics; the theme still loads.

### High contrast

None of `gpui-pre` 0.3.14, `gpui-pre-windows` 0.3.14, `gpui-component`
0.11.0 or `gpui-base` 0.11.0 reads the operating system's high-contrast
or increased-contrast setting (a search of all four for those settings
found nothing). **Proposed:** high contrast is a user choice of the two
high-contrast themes, made in settings or the palette. Reading the OS
setting directly through each platform's API is open (see
open-questions.md). Under a high-contrast theme, message colours from
`data-mx-color` are ignored and spoilers render as labelled blocks.

Reduced motion is followed already: `gpui-base` 0.11.0's `init` reads
the platform's reduced-motion preference into `App::reduce_motion` on
macOS, Windows and Linux (`src/reduce_motion.rs`). kyubi's own
transitions read that flag too.

### Account identity markers

**Proposed.** Each account has three markers, so that identity never
depends on colour alone (WCAG 2.2 SC 1.4.1,
<https://www.w3.org/TR/WCAG22/#use-of-color>):

1. **A label**: the account's display label from the account registry
   ([architecture.md](architecture.md#on-disk-layout)), shown in words
   in panel headers, the composer header and the switcher. A short tag
   of up to three characters is derived from it for tabs and rows.
2. **A badge shape**: circle, square, diamond, triangle, hexagon, …
   assigned in registry order and changeable by the user. The tag is
   drawn inside it.
3. **An accent colour**: one of the theme's `account_n` tokens, so it
   adapts to light, dark and high contrast.

The markers are local presentation only. They are never sent to a server
or written into a device name
([privacy-and-security.md](privacy-and-security.md)).

## Accessibility

**State of GPUI.** AccessKit support is present in the pinned GPUI:
`gpui-pre` 0.3.14 depends on `accesskit` 0.24 and offers `.role(Role)`,
`aria_label`, `aria_description`, `aria_keyshortcuts`, `aria_selected`,
`aria_expanded`, `aria_level`, `aria_position_in_set`,
`aria_size_of_set`, `aria_row_index`, `aria_row_count`,
`aria_active_descendant`, `on_a11y_action` and `a11y_synthetic_children`
on elements (`src/elements/div.rs`), and the `Element` hooks `a11y_role`
and `write_a11y_info` (`src/element.rs`).
`Application::new_inaccessible` exists to opt out; kyubi does not use
it. The official `gpui` 0.2.2 on crates.io has none of this
([research/gpui.md](research/gpui.md) §1.1, §9).

**Stable element IDs.** Only elements with both an ID and a role are
exported, and the AccessKit node ID derives from the `GlobalElementId`.
Duplicate IDs in one frame silently drop nodes in release builds
(`gpui-pre` 0.3.14 `src/_accessibility.rs`). kyubi's rules
(**proposed**):

- IDs come from stable keys: `NodeId` and `PanelId` for workspace
  elements, the `TimelineRow` stable ID for events, and a per-process
  interned integer for (account, room) rows. The interning keeps room
  IDs and MXIDs out of element IDs, which appear in GPUI's inspector and
  logs.
- **The `text!` footgun.** `text!(x)` derives its ID from the macro's
  call site, so `.map(|m| text!(m))` gives every row the same ID.
  `kyubi-ui` forbids `gpui::text!` through clippy's `disallowed_macros`
  and provides a `label(id, text)` helper whose ID argument is required.

**Roles** (**proposed**; screen-reader behaviour is unknown until Q11 is
tested):

| Element | Role and properties |
|---|---|
| Window body | `Main`; room list panel `Navigation` |
| Split | `Group`; each divider `Splitter` with `aria_numeric_value` (the weight as a percentage), increment and decrement actions mapped to `resize` |
| Tab group | `TabList` of `Tab`s (`aria_selected` on the active one), the content `TabPanel` |
| Room list | `ListBox` of `ListBoxOption`s with `aria_selected`, `aria_position_in_set` and `aria_size_of_set`; the label includes the account label and unread count |
| Timeline | `Feed` of `Article`s. Each loaded event carries `aria_position_in_set` (its index among loaded events) and `aria_size_of_set` (the loaded count); the label is "sender, time, text". ARIA defines a feed as a list of articles "where scrolling may cause articles to be added to or removed from either end" ([WAI-ARIA 1.2](https://www.w3.org/TR/wai-aria-1.2/#feed)), which is what virtualization produces. |
| Composer | the input's own role (`MultilineTextInput`), labelled "Message to <room> as <account>" |
| Overlays | `Dialog`; hint labels expose their label text so a reader can speak them |
| Bound elements | `aria_keyshortcuts` from `Window::keystroke_text_for(action)` |

`aria_size_of_set` takes a `usize`, so kyubi cannot say "unknown" for a
timeline whose history is not fully loaded; it reports the loaded count.
Rows outside the list's overdraw are not in the tree at all, so a screen
reader's own virtual cursor cannot reach them. kyubi's `j`/`k`, which
move real focus, are the supported way to read history. How NVDA, Orca
and VoiceOver handle this is
[Q11](open-questions.md#settled-by-a-test-or-prototype).

**Live regions.** Core GPUI has no live-region API. gpui-component's
`LiveRegion` writes AccessKit's `live` property from `write_a11y_info`,
but it exists only on gpui-kit's `main` branch: neither `gpui-component`
0.11.0 nor `gpui-base` 0.11.0 contains it. **Proposed:** until a pinned
gpui-component release ships it, `kyubi-ui` carries its own element on
the same two hooks, which `gpui-pre` 0.3.14 has: role `Status`, `live`
polite or assertive, text written to both label and value. Vendoring
gpui-kit's Apache-2.0 file with its notice is equally acceptable under
D3. Announcement policy:

- New messages are announced politely only for the focused panel's room,
  coalesced ("3 new messages from Alice"), at most once every 2 seconds.
- Send failures and Tor connection loss for the focused panel's account
  are assertive.
- Typing notices are not announced by default.

## Testing

**Proposed**, building on [research/gpui.md](research/gpui.md) §10 and
the test boundary in
[architecture.md](architecture.md#runtimes-and-threads).

- **Layout core.** Verus proofs per [verification.md](verification.md),
  plus ordinary unit and property tests of the executable code (random
  edit sequences keep the tree well-formed and the panel multiset as
  specified).
- **Workspace and keyboard.** `#[gpui::test]` tests open the workspace
  with `TestAppContext::add_window_view` and drive it through
  `VisualTestContext`: `simulate_keystrokes("ctrl-w v ctrl-w l")`,
  `dispatch_action`, `simulate_input`, `run_until_parked`. They assert
  the core tree and the focused `PanelId`. The 1 s timeout is tested by
  advancing the deterministic clock past it with
  `BackgroundExecutor::advance_clock`. All of these exist in `gpui-pre`
  0.3.14 (`src/app/test_context.rs`, `src/executor.rs`).
- **The AccountHandle fake.** GPUI's test dispatcher does not run tokio
  tasks, so views never see a real `matrix_sdk::Client`. A `FakeAccount`
  implements `AccountHandle` with scripted streams: room-list diffs,
  `Vec<VectorDiff<TimelineRow>>` batches, send results, pagination
  responses and status values. It records every command the UI sends.
  Tests assert, for example, that a `Set` diff keeps the selected row's
  focus, that `Reset` re-selects by stable ID, and that with two fake
  accounts only the focused panel's account receives typing and receipt
  commands (D11).
- **Appearance.** The test platform's window offers
  `simulate_appearance_change` (`src/platform/test/window.rs`). Tests
  assert that `mode = system` follows it and that `mode = light` ignores
  it.
- **Keymap.** The conflict checker test over defaults and every module;
  a snapshot of the generated keymap schema; round trips of user keymap
  edits in JSONC, TOML and YAML (YAML subject to Q8).
- **Accessibility.** A test renders each view and asserts that every
  element with a role has a unique ID in the frame. gpui-kit's headless
  test support may also allow assertions on the AccessKit tree; that is
  still to be evaluated. Screen-reader behaviour is tested by hand
  (Q11).
- **Rich text.** Fuzzing and property tests of the sanitizer, and golden
  tests of representative `formatted_body` samples.

## Open items

Existing questions this document depends on:

- [Q5](open-questions.md#for-the-user): profiles per window or per
  account affects whether `appearance.mode` and the keymap could ever
  differ per account.
- [Q8](open-questions.md#settled-by-a-test-or-prototype): lossless YAML
  editing, for the keymap editor and named layouts in YAML.
- [Q11](open-questions.md#settled-by-a-test-or-prototype): screen
  readers and the virtualized timeline.

New questions raised here (see open-questions.md):

- Whether the vim-like bare-key preset or a chord-only "standard" preset
  is the default.
- How the per-window session file, which names `acct-id`s and room IDs,
  is protected at rest, given that D14's keys are per account and a
  window spans accounts.
- Whether kyubi should read the OS high-contrast setting itself, since
  GPUI and gpui-component do not.
- On macOS and Linux, whether `ctrl-letter` keystrokes carry a
  `key_char` (which would arm the 1 s timeout inside text inputs), and
  whether `escape` during a pending sequence is dispatched after the
  sequence is abandoned.
- Whether `Composer > Input` overrides of `enter`, `escape`, `up` and
  `tab`, and parenthesized predicates such as
  `(Composer && empty) > Input`, work without breaking IME composition
  or `Input`'s own menus.

## Sources

Crate sources were read from the published crates on 2026-11-28. Paths
in the text are relative to each crate's root.

| Source | Version | Where |
|---|---|---|
| `gpui-pre` (snapshot of `zed@f126950`) | 0.3.14 | <https://crates.io/crates/gpui-pre/0.3.14>; upstream <https://github.com/zed-industries/zed/tree/main/crates/gpui> |
| `gpui-pre-windows` | 0.3.14 | <https://crates.io/crates/gpui-pre-windows/0.3.14>; upstream <https://github.com/zed-industries/zed/tree/main/crates/gpui_windows> |
| `gpui-component` | 0.11.0 | <https://crates.io/crates/gpui-component/0.11.0>; upstream <https://github.com/longbridge/gpui-kit> |
| `gpui-base` | 0.11.0 | <https://crates.io/crates/gpui-base/0.11.0> |
| gpui-kit `LiveRegion` (main only) | `main` at `1c59d661` | <https://github.com/longbridge/gpui-kit/blob/main/crates/component/src/live_region.rs> |
| `accesskit` | 0.24.0 | <https://crates.io/crates/accesskit/0.24.0> |
| `matrix-sdk-ui` | 0.20.0 | <https://github.com/matrix-org/matrix-rust-sdk/tree/matrix-sdk-ui-0.20.0/crates/matrix-sdk-ui> |
| `eyeball-im` | 0.9.1 | <https://crates.io/crates/eyeball-im/0.9.1> |
| Matrix Client-Server API | v1.19 | <https://spec.matrix.org/v1.19/client-server-api/> |
| WCAG | 2.2 | <https://www.w3.org/TR/WCAG22/> |
| WAI-ARIA | 1.2 | <https://www.w3.org/TR/wai-aria-1.2/> |
