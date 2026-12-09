# Plan: remappable scoped keybindings, `when` clauses and modern defaults

Status: **proposed** (researched 2026-12-09). No code depends on this
plan yet. Adopting the new default keymap would
**supersede accepted [D28](../architecture.md#decision-records)**
(moving `vim-like` to an opt-in preset); do not change code until
recorded as a new D-record. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## Current state vs intent (answering "what are presets?")

Inspected `crates/kyubi-ui/src/keymap.rs` and
[ui-and-keyboard.md](../ui-and-keyboard.md#keymap-files-feature-bindings-and-conflicts)
on **2026-12-09**:

- **In the design:** presets (`keymap.preset`) are
  **only selectable default bases**, sitting beneath full user remapping
  of every action, a generated `keymap.schema.json`, and an interactive
  keymap editor.
- **In the currently built M6 code (`crates/kyubi-ui/src/keymap.rs`):**
  only the built-in `vim-like` and `standard` preset tables are wired so
  far; the user keymap file loader, `keymap.schema.json`, conflict UI
  and palette rebinding are not built yet. That is why presets currently
  look like "all there is".
- **Four gaps relative to the desired design:**
  1. [configuration.md](../configuration.md#keymap-files) placed keymaps
     in an application-wide `keymap.*` file (plus optional profile file)
     *outside* the settings scope resolver, so per-account, per-space
     and per-room keybinding overrides are not supported.
  2. Rebinding from the command palette only proposed opening the full
     keymap editor (`alt-enter`), rather than capturing a binding
     inline.
  3. The current `vim-like` default copies Vim's `ctrl-w h/j/k/l` window
     prefix, binds `ctrl-w` in `Input` to word-delete instead of closing
     the panel, lacks `ctrl-h/j/k/l` direct panel movement, lacks `f4` /
     context-aware `ctrl-b` sidebar toggling, lacks single-letter quick
     reactions (`l`, `h`, `d`) and multi-select (`s`), and puts delete
     on `shift-d` instead of `x`.
  4. User-facing binding syntax calls the condition field `context`
     instead of VS Code's more familiar `when`, and uses a key-to-action
     map that makes binding multiple keys to one action slightly
     verbose.

## How GPUI already supports VS Code-style `when` clauses

Checked directly in locked `gpui-pre` 0.3.14
(`src/keymap/context.rs:170,554-755` and `src/keymap/binding.rs:10-40`)
on **2026-12-09**:

- GPUI's `KeyBindingContextPredicate::parse`
  **already implements a boolean `when`-clause engine** inherited from
  Zed:
  - Identifiers (`Workspace`, `Timeline`, `Composer`, `Input`, `own`,
    `empty`, `completing`)
  - Negation (`!Input` — matches only when `Input` appears *nowhere* on
    the active context stack)
  - Logical AND / OR and parentheses (`a && (b == c || d != e)`)
  - Equality / inequality (`view == timeline`, `region != left`)
  - Ancestor matching (`Composer > Input`, `Palette > Input`)
- **Multiple bindings per action** are natively supported by GPUI (bind
  any number of `KeyBinding`s pointing to the same action, in the same
  or different `when` contexts).
- **Exact `ctrl-b` example works cleanly out of the box:**
  - `keys = ["f4"]`, `when = "Workspace"` -> `workspace::ToggleLeftDock`
  - `keys = ["ctrl-b"]`, `when = "Workspace && !Composer"` ->
    `workspace::ToggleLeftDock`
  - `keys = ["ctrl-b"]`, `when = "Composer > Input"` ->
    `composer::ToggleBold` Because `Composer > Input` is deeper on the
    focus stack than `Workspace`, and `!Composer` excludes the sidebar
    binding whenever the composer is active, `ctrl-b` toggles bold
    inside the composer and toggles the navigation sidebar everywhere
    else, while `f4` toggles the sidebar everywhere including inside the
    composer!

### Richer context keys for `when` predicates

Keep existing privacy rule
([ui-and-keyboard.md](../ui-and-keyboard.md#views)): **never** place
MXIDs, room IDs, event IDs or `acct-id`s into a GPUI `KeyContext`.
Expose only clean behavioural state keys:

- Panel & region: `Workspace`, `TabGroup`, `Panel`, `view=<kind>`,
  `region=centre|left|right|bottom`, `preview`, `zoomed`,
  `sidebar_visible`, `tabs_count` (or `single_tab`).
- Input & overlays: `Input`, `Composer`, `empty`, `completing`,
  `Palette`, `mode=commands|switcher`, `Dialog`, `HintMode`.
- Timeline & selection: `Timeline`, `TimelineEvent`, `own`,
  `can_redact`, `can_pin`, `kind=message|media|poll|state`,
  `has_selection`, `multi_select` (when ≥ 1 messages are checked via
  `s`).
- Room traits (coarse booleans only): `room_encrypted`, `is_dm`,
  `is_public`, `has_threads`, `in_thread`.
- Platform: `os=linux|macos|windows`.

## Integrating keybindings into the config scope system

Every action stays remappable, and bindings live inside Kyubi's existing
scope hierarchy (`default` -> `preset` -> `application` -> `profile` ->
`account` -> pinned `space` -> `room` -> `session` -> `policy`), using
the same TOML / JSONC / YAML adapters, lossless writer, schema
validation and `kyubi config check` pipeline
([configuration.md](../configuration.md)).

### TOML-first declarative syntax (equal in JSONC & YAML)

Support an ergonomic rule list (`[[keymap.bindings]]`) directly inside
any scope file (and keep standalone `<config>/keymap.toml` as an
optional alias/include for users who prefer a separate file at the
application or profile scope):

```toml
[keymap]
preset = "modern"   # "modern" (proposed default) | "vim-like" | "standard" | "none"

[[keymap.bindings]]
keys = ["f4"]
action = "workspace::ToggleLeftDock"
when = "Workspace"

[[keymap.bindings]]
keys = ["ctrl-b"]
action = "workspace::ToggleLeftDock"
when = "Workspace && !Composer"

[[keymap.bindings]]
keys = ["ctrl-b"]
action = "composer::ToggleBold"
when = "Composer > Input"

[[keymap.bindings]]
keys = ["l"]
action = "timeline::React"
args = { key = "👍" }
when = "TimelineEvent && !Input"

# Unbind a preset binding in this scope
[[keymap.bindings]]
keys = ["d"]
action = false
when = "TimelineEvent && !Input"
```

- Accept `context` as a documented alias for `when` so Zed users' muscle
  memory still works (canonical form in schemas and generated writes is
  `when`).

- `keys` accepts either a single string (`"ctrl-w"`) or an array of
  strings (`["f4", "ctrl-b"]`), making multiple bindings per action
  concise.

- Per-room override example inside
  `<config>/accounts/<acct-id>/settings.toml`:

  ```toml
  [rooms."!Vb3q...:example.org".keymap]
  # In an announcement room, require ctrl-enter to send and disable single-key delete
  [[rooms."!Vb3q...:example.org".keymap.bindings]]
  keys = ["enter"]
  action = "input::Newline"
  when = "Composer > Input"

  [[rooms."!Vb3q...:example.org".keymap.bindings]]
  keys = ["x"]
  action = false
  when = "TimelineEvent && !Input"
  ```

### Zero-rebuild per-room scoping in GPUI

Rebuilding GPUI's global `Keymap` on every panel focus click would add
latency and risk dropping pending chords. Instead:

1. **Assign each distinct active scope override table an opaque local
   integer tag** (e.g. `keymap_scope=s1`, `s2`, …) whenever config files
   load or change. Rooms with no custom keybindings get no tag (the 99%
   case).
2. **Compile scoped overrides once into GPUI's `Keymap`** by conjoining
   the rule's `when` predicate with `keymap_scope == s<n>` (preserving
   layer precedence order: application -> profile -> account -> pinned
   space -> room -> policy).
3. **Push `keymap_scope=s<n>` onto the panel's `KeyContext`** when
   rendering that panel.

Result: **zero keymap rebuilds on focus change**, zero room IDs or MXIDs
in `KeyContext` or logs, full support in
`Window::possible_bindings_for_input` (which-key),
`highest_precedence_binding_for_action_in` (command palette), and
`kyubi-core`'s conflict checker (`KT-12`..`KT-18`)!

### Scope trust rule (upholding D9)

Unpinned `space` scopes and untrusted condition blocks (`[public]`,
etc.) are **never** allowed to override keybindings, because another
room member could otherwise hijack keys (for example mapping `j` to
`composer::Send` or `account_manager::RemoveAccount`). Keymap overrides
are permitted only in **trusted layers**: `application`, `profile`,
`account`, **pinned** `space`, `room`, `session`, and `policy` (checked
by `kyubi-core::settings::permits`, matching `D9` / `SR-2`).

## Inline rebinding from the command palette

Extend the command palette
([ui-and-keyboard.md](../ui-and-keyboard.md#palette)):

- **Shortcut in palette:** `alt-enter` (or `ctrl-k ctrl-b` / row button
  `"Bind key"`) on any highlighted action opens an
  **inline key-capture bar** inside the palette (`PaletteBind` focus
  trap):
  1. Press desired key chord or multi-stroke sequence (live preview,
     `backspace` removes last stroke, `enter` accepts or auto-accepts
     single chord after clicking Save).
  2. Pick target **scope** (`Application` default, `Active profile`,
     `Focused account`, or `Focused room`).
  3. Pick **`when` condition** (defaults to the action's registered
     recommended `when`, e.g. `TimelineEvent && !Input`, with quick
     presets `"Everywhere"`, `"Outside text"`, `"In composer"`, or free
     edit with live `KeyBindingContextPredicate::parse` validation).
  4. Inline **conflict check** via `kyubi-core::keys::conflict_findings`
     (`KT-12`..`KT-18`): warns immediately if the key shadows another
     binding, collides with text input, or arms the 1 s prefix timeout,
     with a one-click `"Replace existing binding"` or `"Keep both"`
     choice.
  5. Writes losslessly to the target scope file via `kyubi-settings`
     (preserving comments and formatting) and reloads GPUI bindings
     immediately.
- Additional palette row actions: **Add secondary binding** (keeps
  existing key), **Remove / unbind key** (writes `action = false`), and
  **Reset to preset default**.

## Proposed modern default keymap (`keymap.preset = "modern"`)

Designed around familiar browser, code-editor and chat conventions while
preserving Kyubi's fast single-key non-text navigation (focus-as-mode:
the composer always uses normal OS/editor text editing, never modal Vim
insert/normal inside the text box).

### 1. Workspace, panels, tabs and docks

| Keys | `when` | Action | Notes |
|---|---|---|---|
| `secondary-shift-p`, `f1` | `Workspace` | `palette::Open` | Command palette (also `:` when `!Input`) |
| `secondary-k` | `Workspace` | `switcher::Open` | Quick room/thread/panel switcher (also `space space` when `!Input`) |
| `f4` | `Workspace` | `workspace::ToggleLeftDock` | Toggle navigator sidebar everywhere |
| `ctrl-b` | `Workspace && !Composer` | `workspace::ToggleLeftDock` | VS Code-style sidebar toggle outside composer |
| `secondary-b` | `Composer > Input` | `composer::ToggleBold` | Bold Markdown (`**…**`) inside composer |
| `secondary-i` / `` secondary-` `` | `Composer > Input` | `composer::ToggleItalic` / `ToggleCode` | Italic / inline code in composer |
| `ctrl-h` / `ctrl-j` / `ctrl-k` / `ctrl-l` | `Workspace && !Input` (or `Workspace`; see note below) | `workspace::FocusDirection(left/down/up/right)` | Direct panel/dock focus movement — no `ctrl-w` prefix! |
| `ctrl-shift-h` / `j` / `k` / `l` | `TabGroup && !Input` | `workspace::MovePanelDirection(...)` | Move panel into neighbouring group or new edge split |
| `secondary-w` | `TabGroup` | `workspace::ClosePanel` | Close focused panel/tab (browsers, VS Code, Zed). Word-delete in `Input` stays on `ctrl-backspace` (`alt-backspace` macOS) |
| `secondary-shift-t` | `Workspace` | `workspace::ReopenClosed` | Reopen closed panel |
| `secondary-\` | `TabGroup` | `workspace::SplitRight` | VS Code-style split right (plus `secondary-shift-\` split down, and `space v` / `space s` outside text) |
| `ctrl-tab` / `ctrl-shift-tab` | `TabGroup` | `workspace::NextTab` / `PrevTab` | Cycle tabs in group |
| `secondary-1` … `secondary-9` | `Workspace` | `workspace::FocusGroup(n)` | Jump to nth centre group |
| `alt-left` / `alt-right` | `Workspace && !Input` | `workspace::JumpBack` / `JumpForward` | Browser-style panel history |
| `secondary-,` | `Workspace` | `workspace::OpenSettings` | Settings for focused context |
| `f` / `shift-f` | `Workspace && !Input` | `hint::Start` / `hint::StartSplit` | Vimium-style hint labels |
| `?` | `Workspace && !Input` | `help::Bindings` | Cheat sheet for current context |

*Note on `ctrl-h` inside `Input`:* `gpui-base` 0.11.0 binds `ctrl-h` in
`Input` to Find-and-Replace (`docs/ui-and-keyboard.md:1347`). Putting
`ctrl-h/j/k/l` on `Workspace && !Input` keeps `Input` untouched
(`escape` returns to timeline, then `ctrl-h/j/k/l` moves panels);
alternatively, overriding `gpui-base`'s `ctrl-h` in `Composer > Input`
lets `ctrl-h/j/k/l` move between panels directly *from* the composer
without pressing `escape` first (since a chat composer does not need
regex replace, while `ctrl-f` still opens search). Flagged as Candidate
Question 2 below.

### 2. Focus flow between content and composer

- **`i`** (`Timeline && !Input`, also `a` optional): focus composer.
- **`escape`** (`Composer > Input`): closes completion -> cancels
  pending reply/edit -> returns focus to timeline.
- Inside the **composer**: standard desktop editing (`arrows`,
  `home`/`end`, `ctrl-left/right`, `ctrl-backspace`, `ctrl-a/c/v/x/z/y`,
  `enter` send, `shift-enter` newline, `secondary-u` attach,
  `secondary-b/i/\`` Markdown formatting).

### 3. Content navigation (`j`/`k` and what `h`/`l` do)

- **`j` / `k` (and `down` / `up`)** in every content panel (`!Input`):
  move down / up through items (messages in timeline, rooms/threads in
  room tree, members in member list, tasks in tasks view).
- **`h` / `l` depend on the focused panel's `view`:**
  - **Tree / hierarchy views (`Navigator`, `SpaceBrowser`,
    `ThreadList`):** `h` (`left`) collapses an expanded
    space/room-threads node or jumps to parent; `l` (`right`) expands or
    opens the selected item.
  - **Timeline (`TimelineEvent && !Input`):** `h` and `l` are far more
    valuable as high-frequency message actions (`h` heart ❤️, `l` like
    👍) than as horizontal scroll! Use `left` / `right` (or `[` / `]`)
    when stepping across attachments or reaction chips inside a selected
    message.

### 4. Single-letter timeline actions and multi-select (`TimelineEvent && !Input`)

| Keys | `when` | Action | Notes |
|---|---|---|---|
| `i` | `Timeline && !Input` | `timeline::FocusComposer` | Start typing immediately |
| `r` | `TimelineEvent && !Input` | `timeline::Reply` | Reply to selected message |
| `t` | `TimelineEvent && !Input` | `threads::OpenOrStart` | Open or start thread |
| `e` | `TimelineEvent && own && !Input` | `timeline::Edit` | Edit own message |
| `x` | `TimelineEvent && !Input` | `timeline::Redact` | Delete / redact: opens reason + confirmation dialog (acts on all selected rows when `multi_select` is active!) |
| `s` | `TimelineEvent && !Input` | `timeline::ToggleSelect` | Toggle selection on current row for batch actions (`shift-s` or `shift-j`/`shift-k` extends range; `escape` clears selection) |
| `u` | `TimelineEvent && !Input` | `timeline::ShowUserInfo` | Show sender info card / jump to member |
| `l` | `TimelineEvent && !Input` | `timeline::QuickReact { slot: 1 }` (default `👍`) | Configurable emoji slot ("like") |
| `h` | `TimelineEvent && !Input` | `timeline::QuickReact { slot: 2 }` (default `❤️`) | Configurable emoji slot ("heart") |
| `d` | `TimelineEvent && !Input` | `timeline::QuickReact { slot: 3 }` (default `👎`) | Configurable emoji slot ("dislike") |
| `+` | `TimelineEvent && !Input` | `timeline::OpenReactionPicker` | Full emoji reaction picker; `1`..`9` toggle existing reactions |
| `y` / `shift-y` | `TimelineEvent && !Input` | `timeline::CopyText` / `CopyPermalink` | Copy text or Matrix permalink (supports `multi_select` copy) |
| `o`, `enter` | `TimelineEvent && !Input` | `timeline::OpenPrimary` | Open media viewer or link |
| `>` / `@` | `TimelineEvent && !Input` | `timeline::Quote` / `MentionSender` | Quote / mention into composer |
| `/` | `Timeline && !Input` | `search::OpenInRoom` | Search this room (also `secondary-f`) |
| `g g` / `shift-g` | `Timeline && !Input` | `timeline::SelectOldest` / `SelectNewest` | Also `home` / `end` |
| `g u` | `Timeline && !Input` | `timeline::JumpToFirstUnread` | Jump to read marker |
| `.`, `shift-f10` | `TimelineEvent && !Input` | `timeline::OpenContextMenu` | Full action menu |

- **Batch actions on multi-select (`s`):** selecting several messages
  pushes `multi_select` onto `Timeline`'s `KeyContext` and shows a
  compact selection bar
  (`"3 selected — x Delete · y Copy · Esc Clear"`). Batch redactions
  execute sequentially through the account's rate-limited task queue
  ([background-tasks-view.md](background-tasks-view.md)), with one
  shared reason/confirmation dialog upfront.
- **Configurable quick reactions:** binding `l`/`h`/`d` to
  `timeline::QuickReact { slot: 1..3 }` (backed by
  `timeline.quick_reactions = ["👍", "❤️", "👎"]`, settable per room or
  account!) OR directly to `timeline::React { key: "👍" }` lets users
  change the emojis either in settings or straight in their keymap.
- **Presets remain shortcuts for defaults:**
  - `modern` (proposed new default, superseding D28): the tables above.
  - `vim-like` (opt-in preset): keeps `ctrl-w h/j/k/l` window prefix,
    `ctrl-w` word-delete in `Input`, `shift-d` redact, etc.
  - `standard` (opt-in preset, D50): chord-only everywhere, no bare
    single-letter keys.
  - `none`: empty base (only `gpui-base` `Input` essentials + palette
    `f1` / `secondary-shift-p` escape hatch) for users authoring a full
    keymap from scratch.

## Phased delivery

1. **Phase 1 — User keymap loader, `when` alias &
   `keymap.schema.json`:** implement TOML/JSONC/YAML keymap loading over
   GPUI's `KeyBinding::load` and `KeyBindingContextPredicate::parse`
   (completing Q60 snapshot reload), support `keys = [...]`, `when`
   (alias `context`), `action = false`, and generate
   `schemas/keymap.schema.json`.
2. **Phase 2 — Scoped keybindings inside settings files:** wire
   `[keymap]` / `[[keymap.bindings]]` into `kyubi-settings` trusted
   scopes (`application`, `profile`, `account`, pinned `space`, `room`,
   `policy`), compile per-scope opaque `keymap_scope=s<n>` predicates,
   and add Verus tests proving untrusted scopes cannot bind keys.
3. **Phase 3 — Inline command-palette rebinding & conflict UX:** add
   `palette::BindSelected` (`alt-enter`), key-capture popover, scope and
   `when` picker, live `kyubi-core::keys::conflict_findings` preview,
   and lossless writes through `kyubi-settings`.
4. **Phase 4 — `modern` preset + multi-select (`s`) + quick reactions:**
   record D-record superseding D28 (if approved), add `QuickReact`,
   `ToggleSelect` + batch redact/copy, `ShowUserInfo`, and ship `modern`
   as default while retaining `vim-like` and `standard`.

## Candidate open questions

Not yet assigned `Q`-numbers in
[open-questions.md](../open-questions.md):

1. Should `modern` replace `vim-like` as the default `keymap.preset`
   (requiring a new D-record superseding D28), keeping `vim-like` and
   `standard` as opt-in presets?
2. Should `ctrl-h/j/k/l` move between panels
   *even when focus is inside the composer* (overriding `gpui-base`'s
   `ctrl-h` replace binding in `Composer > Input`), or only when
   `!Input` (requiring `escape` first)?
3. Should `secondary-w` (`ctrl-w` on Linux/Windows, `cmd-w` on macOS)
   close the focused panel everywhere including inside `Input` (leaving
   word-delete on `ctrl-backspace`), or delete the previous word inside
   `Input`?
4. Should `l` / `h` / `d` quick-react immediately on keypress, or show a
   subtle toast with undo / require confirmation on pooled messages (D46
   already requires confirmation on pooled messages)?
5. Should standalone `<config>/keymap.toml` stay supported alongside
   inline `[keymap]` sections inside `settings.toml` and per-room
   tables, or merge everything into `settings.toml`?

## Sources checked (2026-12-09)

- Locked `gpui-pre` 0.3.14: `src/keymap/context.rs:170,554-755`
  (`KeyBindingContextPredicate::parse`), `src/keymap/binding.rs:10-40`
  (`KeyBinding`).
- Codebase: `crates/kyubi-ui/src/keymap.rs`,
  `crates/kyubi-core/src/keys.rs` (`KT-1`..`KT-18`),
  [docs/ui-and-keyboard.md](../ui-and-keyboard.md),
  [docs/configuration.md](../configuration.md),
  [docs/architecture.md](../architecture.md#decision-records) (`D9`,
  `D17`, `D25`, `D28`, `D40`, `D50`).
- External references: VS Code `when` clause contexts
  (<https://code.visualstudio.com/api/references/when-clause-contexts>),
  Zed key bindings & context predicates
  (<https://zed.dev/docs/key-bindings>).
