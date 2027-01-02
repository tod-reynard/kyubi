# Plan: remappable scoped keybindings, `when` clauses, base keymaps and modal modes

Status: **partly adopted** (researched 2026-12-09, updated 2026-12-23).
The default table became the `kyubi` preset, as a third value of
`controls.keyboard.preset`, on 2026-12-17
([D101](../architecture.md#decision-records), which supersedes D28;
[The kyubi preset](../ui-and-keyboard.md#the-kyubi-preset) has what is
built). Its chords were replaced on 2026-12-20 by
[D119](../architecture.md#decision-records)'s, built the same day: a
panel modifier (`alt`, `ctrl-alt` on macOS) for panels and docks,
`secondary` chords for the app, no `space` leader and no `ctrl-alt` on
Windows or Linux, so the `kyubi` rows of the tables below
(`ctrl-h/j/k/l`, `f4`, `ctrl-b`, `secondary-\`, `secondary-1..9` for
groups) are history. Keymap files, `when` and `os=` followed on
2026-12-23 as one application-wide file
([D531](../architecture.md#decision-records)): its form is phase 1's,
with the list at the top level of `keymap.*` and not in the settings
files. The Vim mode was adopted the same day
([D560 to D563](../architecture.md#decision-records);
[Vim keys](../ui-and-keyboard.md#vim-keys) is the design), with
`keymap.modal` and `keymap.modal_scope` as proposed here and these
differences: `controls.keyboard.preset` keeps its name and loses
`vim-like`, `enter` in Insert does what `writing.composer.send_key`
says, the engine is `kyubi_core::vim` with properties of its own in
place of `kyubi-core::modal` and `MD-1` to `MD-5`, and registers belong
to an account. Since 2026-12-26 Vim is a preset and the two modal
settings are gone ([D566](../architecture.md#decision-records)), which
decides against option B below. The rest is **proposed** and no code
depends on it: scoped bindings, rebinding from the palette, other
programs' keymaps and the Helix mode. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## Current state vs intent (answering "what are presets?")

Inspected `crates/kyubi-ui/src/keymap.rs` and
[ui-and-keyboard.md](../ui-and-keyboard.md#keymap-files-feature-bindings-and-conflicts)
on **2026-12-09**:

- **In the design:** presets are **only selectable default bases**,
  sitting beneath full user remapping of every action, a generated
  `keymap.schema.json`, and an interactive keymap editor.
- **In the currently built M6 code (`crates/kyubi-ui/src/keymap.rs`):**
  only the built-in `vim-like` and `standard` preset tables are wired so
  far; the user keymap file loader, `keymap.schema.json`, conflict UI
  and palette rebinding are not built yet. That is why presets currently
  look like "all there is".
- **Five gaps relative to the desired design:**
  1. [configuration.md](../configuration.md#keymap-files) placed keymaps
     in an application-wide `keymap.*` file (plus optional profile file)
     *outside* the settings scope resolver, so per-account, per-space
     and per-room keybinding overrides are not supported.
  2. Rebinding from the command palette only proposed opening the full
     keymap editor (`alt-enter`), rather than capturing a binding
     inline.
  3. The current `vim-like` default is only half-Vim: it copies Vim's
     `ctrl-w` window prefix without offering real modal editing inside
     the composer, while imposing Vim window chords on users who want
     browser/editor panel ergonomics (`ctrl-h/j/k/l`, `ctrl-w` close,
     `f4` / context-aware `ctrl-b`).
  4. There is no Helix modal option and no base keymaps for users coming
     from VS Code, Emacs, tmux, tiling WMs or mainstream chat apps
     (Discord/Slack/Element).
  5. User-facing binding syntax calls the condition field `context`
     instead of VS Code's more familiar `when`, and uses a key-to-action
     map that makes binding multiple keys to one action verbose.

## Configuration model: single preset vs Zed's orthogonal split

Checked Zed's settings design (`zed.dev/docs/vim`,
`zed.dev/docs/reference/all-settings`, `crates/vim/src/vim.rs`) on
**2026-12-12**. Zed separates **Base Keymap** (`Zed`, `VSCode`, `Emacs`,
etc.) from mutually exclusive **Modal Editing** toggles (`vim_mode` XOR
`helix_mode`).

| Model | Settings shape | Strengths | Drawbacks |
|---|---|---|---|
| **Option A — Single flat preset** | `controls.keyboard.preset = "kyubi" \| "vim" \| "helix" \| "vscode" \| "emacs" \| "tmux" \| "chat" \| "none"` | One dropdown; zero interaction questions between layers | Forces false choices: you cannot pair VS Code chords with a Vim composer, tmux splits with a Helix composer, or Kyubi timeline shortcuts with Vim editing without maintaining `N × 3` presets |
| **Option B — Orthogonal split (recommended)** | `keymap.base` + `keymap.modal` (`"none" \| "vim" \| "helix"`) + optional `keymap.modal_scope` | Composes cleanly with zero preset explosion; mirrors Zed's proven mental model; a single `keymap.modal` enum prevents invalid `vim + helix` states in TOML | Needs a clear, documented precedence rule where `modal` overrides conflicting keys in `base` |

### Recommended settings shape

```toml
[keymap]
base = "kyubi"              # "kyubi" (default) | "vscode" | "chat" | "emacs" | "tmux" | "i3" | "none"
modal = "none"              # "none" (default) | "vim" | "helix"
modal_scope = "everywhere"  # "everywhere" (composer + window/nav) | "composer_only"
```

- **Why a single `keymap.modal` enum beats two booleans:** Zed stores
  separate `vim_mode: bool` and `helix_mode: bool` flags and resets one
  when toggling the other in UI code. A single 3-variant enum (`"none"`,
  `"vim"`, `"helix"`) makes impossible states unrepresentable in
  TOML/JSONC/YAML files and JSON Schema while still letting the Settings
  UI render Zed-style sections (**Base Keymap** dropdown above
  **Modal Editing**: `Off` / `Vim` / `Helix`).
- **Why `modal_scope` solves the chat-client tension:** in a code
  editor, almost every panel is a text buffer. In Kyubi, most panels are
  timelines, room trees and member lists, with a composer at the bottom.
  - `modal_scope = "everywhere"` (default when `modal != "none"`): gives
    the **full** Vim or Helix experience — modal editing in the composer
    *plus* Vim/Helix workspace and navigation keys (`ctrl-w` splits, `:`
    command palette, `/` search, `g` goto, Helix `space` leader).
  - `modal_scope = "composer_only"`: keeps `keymap.base`'s panel and
    timeline keys untouched (for example Kyubi's `ctrl-h/j/k/l` panel
    focus, `secondary-w` close, `enter` reply, `r` reactions,
    `l`/`h`/`d` quick reactions) while turning on full Vim or Helix
    modal editing strictly inside the composer.
- **Layer precedence order** (later wins at equal GPUI context depth):
  1. `gpui-base` input snapshot (essential cursor/clipboard defaults)
  2. `keymap.base`
  3. `keymap.modal` (`vim` or `helix`, scoped by `modal_scope`)
  4. Feature-module fragments (`threads`, `pins`, `polls`, `reporting`,
     `spaces`)
  5. User scoped overrides (`application` -> `profile` -> `account` ->
     pinned `space` -> `room` -> `session` -> `policy`)
- **First-run onboarding cards:** can still show friendly one-click
  choices (*Kyubi*, *Vim*, *Helix*, *VS Code*, *Chat / Discord*,
  *Emacs*, *Tmux*) that simply set `(base, modal)` underneath (for
  example clicking *Vim* sets
  `base = "kyubi", modal = "vim", modal_scope = "everywhere"`).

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
    `composer::ToggleBold`

  Because `Composer > Input` is deeper on the focus stack than
  `Workspace`, and `!Composer` excludes the sidebar binding whenever the
  composer is active, `ctrl-b` toggles bold inside the composer and
  toggles the navigation sidebar everywhere else, while `f4` toggles the
  sidebar everywhere including inside the composer.

### Richer context keys for `when` predicates

Keep the existing privacy rule
([ui-and-keyboard.md](../ui-and-keyboard.md#views)): **never** place
MXIDs, room IDs, event IDs or `acct-id`s into a GPUI `KeyContext`.
Expose only clean behavioural state keys:

- Panel & region: `Workspace`, `TabGroup`, `Panel`, `view=<kind>`,
  `region=centre|left|right|bottom`, `preview`, `zoomed`,
  `sidebar_visible`, `single_tab`.
- Input & overlays: `Input`, `Composer`, `empty`, `completing`,
  `Palette`, `mode=commands|switcher`, `ReactionPicker`, `Dialog`,
  `HintMode`.
- Modal composer state (when `keymap.modal != "none"`, matching Zed's
  context vocabulary): `modal=vim|helix`,
  `vim_mode=normal|insert|visual|visual_line|replace|operator|waiting`,
  `vim_operator=none|d|c|y|...`, `VimControl` (alias for non-insert
  modal control),
  `helix_mode=normal|select|insert|goto|match|space|window`.
- Timeline & selection: `Timeline`, `TimelineEvent`, `own`,
  `can_redact`, `can_pin`, `kind=message|media|poll|state`,
  `has_selection`, `multi_select` (when ≥ 1 messages are checked via
  `s`).
- Room traits (coarse booleans only): `room_encrypted`, `is_dm`,
  `is_public`, `has_threads`, `in_thread`.
- Platform: `os=linux|macos|windows`.

## Integrating keybindings into the config scope system

Every action stays remappable, and bindings live inside Kyubi's existing
scope hierarchy (`default` -> `base` -> `modal` -> `application` ->
`profile` -> `account` -> pinned `space` -> `room` -> `session` ->
`policy`), using the same TOML / JSONC / YAML adapters, lossless writer,
schema validation and `kyubi config check` pipeline
([configuration.md](../configuration.md),
[configuration-ergonomics.md](configuration-ergonomics.md)).

### TOML-first declarative syntax (equal in JSONC & YAML)

Support an ergonomic rule list (`[[keymap.bindings]]`) directly inside
any scope file (and keep standalone `<config>/keymap.toml` as an
optional alias/include for users who prefer a separate file at the
application or profile scope):

```toml
[keymap]
base = "kyubi"
modal = "none"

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

# Unbind a base binding in this scope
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
`kyubi-core`'s conflict checker (`KT-12`..`KT-18`).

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
     `backspace` removes last stroke, `enter` confirms).
  2. Pick target **scope** (`Application` default, `Active profile`,
     `Focused account`, or `Focused room`).
  3. Pick **`when` condition** (defaults to the action's registered
     recommended `when`, e.g. `TimelineEvent && !Input`, with quick
     presets `"Everywhere"`, `"Outside text"`, `"In composer"`,
     `"In composer (Normal mode)"`, or free edit with live
     `KeyBindingContextPredicate::parse` validation).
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
  **Reset to base default**.

## Proposed default base keymap: `Kyubi` (`keymap.base = "kyubi"`)

Designed around familiar browser, code-editor and chat conventions while
preserving fast single-key navigation outside text inputs
(focus-as-mode: with `keymap.modal = "none"`, the composer always uses
normal OS/editor text editing).

### 1. Workspace, panels, tabs and docks

| Keys | `when` | Action | Notes |
|---|---|---|---|
| `secondary-shift-p`, `f1` | `Workspace` | `palette::Open` | Command palette (also `:` when `!Input`) |
| `secondary-k` | `Workspace` | `switcher::Open` | Quick room/thread/panel switcher (also `space space` when `!Input`) |
| `f4` | `Workspace` | `workspace::ToggleLeftDock` | Toggle navigator sidebar everywhere |
| `ctrl-b` | `Workspace && !Composer` | `workspace::ToggleLeftDock` | VS Code-style sidebar toggle outside composer |
| `secondary-b` | `Composer > Input` | `composer::ToggleBold` | Bold Markdown (`**…**`) inside composer |
| `secondary-i` / `` secondary-` `` | `Composer > Input` | `composer::ToggleItalic` / `ToggleCode` | Italic / inline code in composer |
| `ctrl-h` / `ctrl-j` / `ctrl-k` / `ctrl-l` | `Workspace && !Input` (or `Workspace`; see Candidate Question 2) | `workspace::FocusDirection(left/down/up/right)` | Direct panel/dock focus movement — no `ctrl-w` prefix |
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
`ctrl-h/j/k/l` on `Workspace && !Input` leaves `Input` untouched;
alternatively, overriding `gpui-base`'s `ctrl-h` in `Composer > Input`
lets `ctrl-h/j/k/l` jump between panels directly *from* the composer
without pressing `escape` first. Flagged as Candidate Question 2 below.

### 2. Focus flow and content navigation

- **`i`** (`Timeline && !Input`): focus the composer (with
  `modal = "none"`, standard desktop editing: arrows, `home`/`end`,
  `ctrl-left/right`, `ctrl-backspace`, `ctrl-a/c/v/x/z/y`, `enter` send,
  `shift-enter` newline, `secondary-u` attach, `secondary-b/i/\``
  Markdown formatting).
- **`escape`** (`Composer > Input` when `modal = "none"`): closes
  completion -> cancels pending reply/edit -> returns focus to timeline.
- **`j` / `k` (and `down` / `up`)** in every content panel (`!Input`):
  move down / up through items (messages in timeline, rooms/threads in
  room tree, members in member list, tasks in tasks view).
- **`h` / `l` depend on the focused panel's `view`:**
  - **Tree / hierarchy views (`Navigator`, `SpaceBrowser`,
    `ThreadList`):** `h` (`left`) collapses an expanded node or jumps to
    parent; `l` (`right`) expands or opens the selected item.
  - **Timeline (`TimelineEvent && !Input`):** `h` and `l` serve as
    high-frequency quick-reaction shortcuts (`h` heart ❤️, `l` like 👍).
    Use `left` / `right` (or `[` / `]`) to step across attachments or
    reaction chips inside a selected message.

### 3. Single-letter timeline actions, fuzzy reactions and multi-select

| Keys | `when` | Action | Notes |
|---|---|---|---|
| `i` | `Timeline && !Input` | `timeline::FocusComposer` | Focus composer to write a new message |
| `enter` | `TimelineEvent && !Input` | `timeline::Reply` | Reply to selected message and focus composer |
| `r` | `TimelineEvent && !Input` | `timeline::OpenReactionPicker` | Open fuzzy-search emoji reaction menu (recent reactions first; type to filter shortcodes/names, `enter` sends, `escape` closes) |
| `t` | `TimelineEvent && !Input` | `threads::OpenOrStart` | Open or start thread |
| `e` | `TimelineEvent && own && !Input` | `timeline::Edit` | Edit own message |
| `x` | `TimelineEvent && !Input` | `timeline::Redact` | Delete / redact: opens reason + confirmation dialog (acts on all selected rows when `multi_select` is active) |
| `s` | `TimelineEvent && !Input` | `timeline::ToggleSelect` | Toggle multi-select on current row (`shift-s` / `shift-j` / `shift-k` extends range; `escape` clears selection) |
| `u` | `TimelineEvent && !Input` | `timeline::ShowUserInfo` | Show sender info card / jump to member |
| `l` | `TimelineEvent && !Input` | `timeline::QuickReact { slot: 1 }` (default `👍`) | Configurable quick-reaction slot ("like") |
| `h` | `TimelineEvent && !Input` | `timeline::QuickReact { slot: 2 }` (default `❤️`) | Configurable quick-reaction slot ("heart") |
| `d` | `TimelineEvent && !Input` | `timeline::QuickReact { slot: 3 }` (default `👎`) | Configurable quick-reaction slot ("dislike") |
| `1` … `9` | `TimelineEvent && !Input` | `timeline::ToggleNthReaction` | Toggle an existing reaction already on this message |
| `o` | `TimelineEvent && !Input` | `timeline::OpenPrimary` | Open media viewer, attachment or link on the selected message |
| `y` / `shift-y` | `TimelineEvent && !Input` | `timeline::CopyText` / `CopyPermalink` | Copy text or Matrix permalink (supports `multi_select` copy) |
| `>` / `@` | `TimelineEvent && !Input` | `timeline::Quote` / `MentionSender` | Quote / mention into composer |
| `/` | `Timeline && !Input` | `search::OpenInRoom` | Search this room (also `secondary-f`) |
| `g g` / `shift-g` | `Timeline && !Input` | `timeline::SelectOldest` / `SelectNewest` | Also `home` / `end` |
| `g u` | `Timeline && !Input` | `timeline::JumpToFirstUnread` | Jump to read marker |
| `.`, `shift-f10` | `TimelineEvent && !Input` | `timeline::OpenContextMenu` | Full action menu |

- **Fuzzy reaction menu (`r`):** opens a lightweight popover anchored to
  the selected message (`ReactionPicker > Input`), immediately focused
  for typing:
  - Backed strictly offline by **`emojis` 0.9.1** (checked on crates.io
    **2026-12-12**: licence `(MIT OR Apache-2.0) AND Unicode-3.0`, MSRV
    1.66 — both licences are already allowed in `deny.toml`; zero
    network requests, full Unicode CLDR names and GitHub/Slack-style
    shortcodes).
  - Ranked via `kyubi-core::keys::rank` over shortcodes and CLDR names
    with per-account recently used emojis boosted first (stored inside
    encrypted local state, D32). Also accepts literal custom text/emoji
    reactions on `ctrl-enter`.
  - On a key-pooled message (D46), confirming a reaction still passes
    through the pooled-message confirmation dialog before sending.
- **Batch actions on multi-select (`s`):** pushes `multi_select` onto
  `Timeline`'s `KeyContext` and shows a compact selection bar
  (`"3 selected — x Delete · y Copy · Esc Clear"`). Batch redactions run
  sequentially through the account's rate-limited task queue
  ([background-tasks-view.md](background-tasks-view.md)) behind one
  shared reason/confirmation dialog.
- **Configurable quick reactions:** `l`, `h`, `d` bind to
  `timeline::QuickReact { slot: 1..3 }` (driven by
  `messages.reactions.quick = ["👍", "❤️", "👎"]`, settable per account
  or per room) or directly to `timeline::React { key = "..." }`.

## Modal editing modes (`keymap.modal = "vim"` and `"helix"`)

### Feasibility on locked `gpui-base` 0.11.0 (inspected 2026-12-12)

Checked `gpui-base-0.11.0/src/input/base/state.rs` directly:
`TextareaState` already exposes `cursor()`, `cursor_position()`,
`set_cursor_position()`, `selected_range()`, `is_selection_reversed()`,
`set_selected_range()`, `set_selected_range_with_direction()`,
`add_selection()` (multi-selection), `selected_text()`, `insert()`,
`replace()`, `set_value()`, and `range_to_bounds()`.

That means Kyubi can implement **both** real Vim and real Helix modal
editing inside the composer **without forking `gpui-base`**:

- **`kyubi-core::modal` (new verified module inside `verus!`):** pure
  synchronous state machine taking `(ModalState, KeyOp, TextSnapshot)`
  and returning `(ModalState, Vec<EditOp>, CursorRange, ModeContext)`.
  Proves mode-transition safety (`MD-1`: `escape` always reaches Normal
  or leaves composer cleanly), range bounds (`MD-2`: computed selection
  and edit offsets stay within valid char/UTF-8 boundaries), count caps
  (`MD-3`: repeat counts clamped, e.g. ≤ 10,000, preventing DoS),
  register bounds (`MD-4`), and non-insertion outside Insert/Replace
  (`MD-5`).
- **`kyubi-ui` composer modal adapter:** pushes `modal=vim|helix` and
  mode attributes onto `Composer > Input`, dispatches
  `kyubi-core::modal` edits onto `TextareaState`, and paints a
  mode-aware cursor overlay (block in Normal/Visual, underline in
  Replace/Operator, bar in Insert) using
  `TextareaState::range_to_bounds()` plus a small mode badge (`NOR` /
  `INS` / `VIS` / `SEL`) in the composer status strip.

### Full `Vim` mode (`keymap.modal = "vim"`)

*Adopted 2026-12-23 in another form (D560 to D563):*
[Vim keys](../ui-and-keyboard.md#vim-keys) says what holds, and the list
below is the proposal as it was.

Replaces the old half-Vim `vim-like` preset (D28) with real modal Vim:

- **Composer Normal / Visual / Visual-Line / Replace /
  Operator-Pending:**
  - Motions: `h`/`j`/`k`/`l`, `w`/`b`/`e`/`W`/`B`/`E`, `0`/`^`/`$`,
    `g g`/`G`, `%` (matching bracket/delimiter), `f`/`t`/`F`/`T` +
    `;`/`,`, `{`/`}` paragraphs, numeric counts (`3dw`, `2j`).
  - Operators + text objects: `d`, `c`, `y`, `>`, `<`, `~`, `gu`/`gU`,
    combining with motions and `i`/`a` text objects (`iw`/`aw`,
    `i"`/`a"`, `i'`/`a'`, `i(`/`)`, `i[`/`]`, `i{`/`}`, plus Markdown
    objects `i*`/`a*`, `` i` ``/`` a` ``), doubled line forms
    (`dd`/`yy`/`cc`), `D`/`C`/`Y`/`x`/`s`/`r`/`R`/`p`/`P`.
  - Entering Insert: `i`/`a`/`I`/`A`/`o`/`O`; Undo/Redo: `u`/`ctrl-r`;
    Dot-repeat: `.`; Registers: unnamed `""`, numbered, named `a..z`,
    and system clipboard `"+` (controlled by
    `keymap.vim.use_system_clipboard`, default `"on_yank"` or
    `"always"`, matching Zed).
  - Visual selection: `v` (charwise) and `shift-v` (linewise) with
    operator application (`d`/`c`/`y`/`>`/`<`).
- **Composer Insert mode:**
  - `escape` or `ctrl-[` returns to Composer **Normal** mode (never
    exits the composer mid-edit). Pressing `escape` a **second time** in
    Composer Normal mode unwinds pending reply/edit target and returns
    focus to the timeline.
  - `ctrl-w` deletes previous word, `ctrl-u` deletes to line start,
    `ctrl-h` deletes previous char, `ctrl-r <reg>` inserts register.
  - **Sending messages in Vim mode:** `enter` in Insert mode inserts a
    newline (or optional
    `keymap.modal_insert_enter = "newline" | "send"`, default
    `"newline"` so multiline drafts feel like Vim), while `enter` in
    Composer Normal mode and `secondary-enter` in both Insert and Normal
    send the message!
- **Workspace & timeline layer (`modal_scope = "everywhere"`):**
  - Full Vim window prefix: `ctrl-w h/j/k/l` focus, `ctrl-w v`/`s`
    splits, `ctrl-w q`/`c` close, `ctrl-w o` zoom/only, `ctrl-w w`/`p`
    cycle/previous, `ctrl-w H/J/K/L` move, `ctrl-w =`/`<`/`>`/`-`/`+`
    resize.
  - `:` opens command palette (supporting ex-style aliases like `:q`,
    `:vsp`, `:sp`, `:join`, `:settings`), `/` and `?` search + `n`/`N`,
    `g g`/`G`, `ctrl-d`/`ctrl-u`, `ctrl-o`/`ctrl-i` jump list.
  - `shift-v` on a received timeline message opens a read-only modal
    buffer so users can navigate and yank arbitrary substrings with real
    Vim motions (`y`, `"+y`).

### Full `Helix` mode (`keymap.modal = "helix"`)

Checked directly against Helix's official keymap
(`docs.helix-editor.com/keymap.html`) on **2026-12-12**. Helix uses a
**selection-first (`selection -> action`)** grammar instead of Vim's
`operator -> motion`:

- **Composer Normal & Select (`v`) modes:**
  - Movement (extends/replaces selection as it moves): `h`/`j`/`k`/`l`,
    `w`/`b`/`e`/`W`/`B`/`E`, `f`/`t`/`F`/`T` (multi-line find, as in
    Helix), `alt-.` repeat last motion.
  - Selection commands: `v` enter Select (extend) mode, `x` select or
    extend full line downward, `%` select entire draft, `;` collapse
    selection to single cursor, `alt-;` flip cursor and anchor, `alt-:`
    ensure forward direction.
  - Edits on selection: `d` delete (yanking), `alt-d` delete without
    yanking, `c` / `alt-c` change, `y` yank, `p` / `P` paste after /
    before, `R` replace selection with yanked text, `r <ch>` replace
    with char, `~` / `` ` `` / `` alt-` `` case transforms, `>` / `<`
    indent, `u` / `U` undo / redo, `.` repeat last insert.
  - Entering Insert: `i`/`a`/`I`/`A`/`o`/`O`.
- **Helix minor modes inside the composer:**
  - **`g` (Goto):** `g g` start of draft, `g e` end of draft, `g h` /
    `g l` / `g s` line start / end / first non-whitespace, `g j` / `g k`
    logical line down/up.
  - **`m` (Match & surround — ideal for Markdown!):** `m m` jump to
    matching bracket, `m s <ch>` surround selection (for example
    `w m s *` bold/italicizes a word, `` w m s ` `` wraps inline code),
    `m r <from> <to>` replace surrounding pair, `m d <ch>` delete
    surrounding pair, `m i <obj>` / `m a <obj>` select inner/around text
    object (`w`, `"`, `'`, `(`, `[`, `{`, `*`, `` ` ``).
- **Composer Insert mode:** `escape` -> Normal, `ctrl-w` /
  `alt-backspace` delete previous word, `alt-d` delete next word,
  `ctrl-u` / `ctrl-k` kill to line start/end, `ctrl-h` / `ctrl-d` delete
  char backward/forward, `enter` / `ctrl-j` newline (with Normal-mode
  `enter` and Insert/Normal `secondary-enter` sending). Second `escape`
  in Normal returns to timeline.
- **Workspace & timeline layer (`modal_scope = "everywhere"`):**
  - **`ctrl-w` or `space w` (Window mode):** `h`/`j`/`k`/`l` jump split,
    `v`/`s` vertical/horizontal split, `q` close panel, `o` only/zoom,
    `w` rotate/next panel, `H`/`J`/`K`/`L` swap/move panel.
  - **`space` (Space leader):** `space f` quick room switcher, `space b`
    open panels picker, `space /` global search, `space ?` command
    palette, `space y` / `space p` yank/paste system clipboard,
    `space j` jump list.
  - **`g` on timeline/tabs:** `g g` oldest message, `g e` newest
    message, `g u` first unread, `g r` thread root, `g n` / `g p`
    next/previous tab, `g a` last accessed panel.
- **Multi-cursor scoping:** ship single-selection Helix first (covers
  almost all chat editing cleanly); optional later phase can wire
  Helix's `C` (copy selection onto next line), `s` (select regex matches
  within selection) and `,` (keep primary selection) directly onto
  `gpui-base`'s `TextareaState::add_selection()`.

## Other base keymaps to consider (`keymap.base`)

Evaluated against Kyubi's concrete workload — **tiled panels, docks,
quick switching across accounts/spaces/rooms, and messaging** — rather
than copying IDE-specific presets (JetBrains, Sublime Text, Atom,
TextMate, Cursor) whose distinctive bindings are mostly code refactoring
and multi-caret commands that do not map to chat.

| `keymap.base` | Target users | Workspace / splits / tabs / docks | Navigation, switcher & editing highlights | Trade-offs & GPUI notes |
|---|---|---|---|---|
| **`kyubi`** *(proposed default)* | Default desktop & keyboard-first users | `ctrl-h/j/k/l` panels, `secondary-w` close, `secondary-\` split, `f4` + `ctrl-b` (outside composer) sidebar, `ctrl-tab` tabs, `secondary-1..9` groups | `j`/`k` navigate, `enter` reply, `r` fuzzy reaction menu, `o` open media/link, `l`/`h`/`d` quick reactions, `x` delete, `s` multi-select, `t` thread, `u` user info, `i`/`escape` composer | Fast without modal complexity in the composer; supersedes D28 if approved |
| **`vscode`** | VS Code, Zed and Cursor users | `secondary-shift-p` / `f1` palette, `secondary-p` / `secondary-k` quick switcher, `secondary-b` sidebar (`!Composer`) / bold (`Composer`), `secondary-\` split, `secondary-w` close, `secondary-1..9` groups, `secondary-k secondary-arrows` move panel, `alt-left/right` history | Chord-driven everywhere (no bare single-letter triggers on timelines); `secondary-f` room search, `secondary-shift-f` global search, `secondary-,` settings; normal OS text editing | Pairs cleanly with `keymap.modal = "vim"` or `"helix"` (exact Zed workflow) |
| **`chat`** *(replaces `standard`, D50)* | Discord, Slack and Element users | `secondary-k` quick switcher, `secondary-w` close tab, `secondary-.` toggle right dock (Slack), `f6` / `shift-f6` cycle regions (Slack/WCAG), `secondary-,` settings | **Zero bare single-letter keys.** `alt-up`/`down` prev/next room, `alt-shift-up`/`down` prev/next unread room (Discord/Slack), `secondary-u` toggle members (Discord), `secondary-p` pins (Discord), `secondary-e` reaction/emoji picker (Discord), `secondary-shift-t` threads (Slack), `up` edit last message, `escape` cancel / mark read | Safest preset for users who never want bare keys firing actions; checked against Discord, Slack and Element docs (2026-12-12) |
| **`emacs`** | Emacs users (including non-Evil Emacs) | `alt-x` palette, `ctrl-x b` switcher, `ctrl-x 2` / `ctrl-x 3` split below/right, `ctrl-x 0` close panel, `ctrl-x 1` zoom/only, `ctrl-x o` cycle panels, `ctrl-x k` close tab, `ctrl-g` universal cancel/escape | Emacs editing in composer (`ctrl-f/b/n/p/a/e/d/k/y`, `ctrl-w` kill region, `alt-w` copy, `alt-f/b/d` word motions, `ctrl-/` undo) and `ctrl-s` / `ctrl-r` search | **GPUI caveat:** multi-stroke `ctrl-x …` sequences inside `Input` depend on `Q43` (whether `ctrl-x` carries `key_char` on macOS/Linux and arms GPUI's 1 s timeout; safe on Windows per `ui-and-keyboard.md:1402`). Intentionally replaces CUA `ctrl-x/c/v` cut/copy/paste in composer |
| **`tmux`** | Terminal multiplexers (`tmux` / `screen` / `zellij`) | Prefix chord (`keymap.tmux_prefix`, default `ctrl-b`, 1-line switch to `ctrl-a`): `<prefix> %` split right, `<prefix> "` split below, `<prefix> h/j/k/l` or arrows focus, `<prefix> x` close, `<prefix> z` zoom, `<prefix> c` new panel, `<prefix> n`/`p`/`0..9` tabs, `<prefix> w` tree/switcher, `<prefix> [` timeline scroll/copy mode, `<prefix> :` palette, `<prefix> o` cycle | Zero conflicts with non-prefix keys or composer editing; pairs naturally with `modal = "vim"` or `"helix"` | Configurable `tmux_prefix` avoids locking out `ctrl-a` users; prefix replaces `ctrl-b` bold/sidebar when set to `ctrl-b` |
| **`i3`** *(optional tier 2)* | Linux tiling-WM users (`i3`, `Sway`, `Hyprland`, `AeroSpace`) | `alt-h/j/k/l` (or `alt-arrows`) focus, `alt-shift-h/j/k/l` move, `alt-shift-q` close, `alt-v` / `alt-b` split axis, `alt-f` toggle zoom, `alt-d` switcher, `alt-1..9` groups | Works directly from inside the composer without a prefix chord | Caveat: on macOS `Option+letter` types accented chars (`Q45`), and an outer WM bound to `Alt` (instead of `Super`) intercepts first. Keep as tier-2 opt-in |
| **`none`** | Power users writing a full custom keymap | None (retains only `gpui-base` `Input` essentials and `f1` / `secondary-shift-p` palette escape hatch) | Clean blank slate | Prevents accidental conflicts with custom bindings |

**Recommended rollout tiers:**

- **Tier 1 (ship first):** `kyubi` (default), `chat` (chord-only,
  replacing `standard`), `vscode`, `none` + `modal = "vim"` and
  `modal = "helix"`.
- **Tier 2 (follow-up data tables, zero new engine code once `when` and
  prefix sequences work):** `emacs`, `tmux` (with configurable
  `keymap.tmux_prefix`), and `i3`.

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
4. **Phase 4 — `Kyubi` default base + Tier-1 bases + fuzzy reactions +
   multi-select:** record D-record superseding D28 (if approved); ship
   `keymap.base` (`kyubi`, `chat`, `vscode`, `none`); add offline fuzzy
   `ReactionPicker` (`r`, backed by `emojis` 0.9.1), `enter` reply, `o`
   open, `QuickReact` (`l`/`h`/`d`), `ToggleSelect` (`s`) + batch
   redact/copy, and `ShowUserInfo` (`u`).
5. **Phase 5 — Full `Vim` and `Helix` modal engine
   (`kyubi-core::modal`):** specify and verify `kyubi-core::modal`
   (`MD-1`..`MD-5`), wire `keymap.modal` (`none` / `vim` / `helix`) and
   `keymap.modal_scope` onto `gpui-base`'s `TextareaState` with mode
   cursor overlay and status badge, and add read-only modal message
   inspection (`shift-v`).
6. **Phase 6 — Tier-2 base keymaps:** add `emacs` (after resolving Q43
   for `ctrl-x` sequences in `Input`), `tmux` (with configurable
   `keymap.tmux_prefix`), and `i3`, plus optional Helix multi-selection
   via `TextareaState::add_selection()`.

## Candidate open questions

Not yet assigned `Q`-numbers in
[open-questions.md](../open-questions.md):

1. Confirm replacing single `controls.keyboard.preset` with orthogonal
   `keymap.base` (default `"kyubi"`, superseding D28) plus
   `keymap.modal` (`"none"`, `"vim"` or `"helix"`, default `"none"`) and
   `keymap.modal_scope` (`"everywhere"` or `"composer_only"`).
2. In `keymap.base = "kyubi"`, should `ctrl-h/j/k/l` move between panels
   *even when focus is inside the composer* (overriding `gpui-base`'s
   `ctrl-h` replace binding in `Composer > Input`), or only when
   `!Input` (requiring `escape` first)?
3. In `keymap.base = "kyubi"`, should `secondary-w` (`ctrl-w` on
   Linux/Windows, `cmd-w` on macOS) close the focused panel everywhere
   including inside `Input` (leaving word-delete on `ctrl-backspace`),
   or delete the previous word inside `Input`?
4. In `keymap.modal = "vim"` and `"helix"`, should `enter` inside
   Composer Insert mode insert a newline (sending via Normal-mode
   `enter` or `secondary-enter`), or send immediately unless shifted?
   *Settled for Vim on 2026-12-23 (D561, proposed):* it does what
   `writing.composer.send_key` says, and Normal-mode `enter` always
   sends.
5. Should `l` / `h` / `d` quick-react immediately on keypress, or show a
   subtle toast with undo (pooled messages still confirm under D46)?
6. Should standalone `<config>/keymap.toml` stay supported alongside
   inline `[keymap]` sections inside `settings.toml` and per-room
   tables, or merge everything into `settings.toml`?

## Sources checked (2026-12-09 and 2026-12-12)

- Locked `gpui-pre` 0.3.14: `src/keymap/context.rs:170,554-755`
  (`KeyBindingContextPredicate::parse`), `src/keymap/binding.rs:10-40`
  (`KeyBinding`).
- Locked `gpui-base` 0.11.0 (inspected 2026-12-12):
  `src/input/base/state.rs` (`cursor`, `selected_range`,
  `set_selected_range_with_direction`, `add_selection`, `selected_text`,
  `range_to_bounds`, `insert`, `replace`).
- Crates.io API (checked 2026-12-12): `emojis` 0.9.1
  (`(MIT OR Apache-2.0) AND Unicode-3.0`, MSRV 1.66).
- Codebase: `crates/kyubi-ui/src/keymap.rs`,
  `crates/kyubi-core/src/keys.rs` (`KT-1`..`KT-18`),
  [docs/ui-and-keyboard.md](../ui-and-keyboard.md),
  [docs/configuration.md](../configuration.md),
  [docs/architecture.md](../architecture.md#decision-records) (`D9`,
  `D17`, `D25`, `D28`, `D40`, `D50`).
- External references (checked 2026-12-09 and 2026-12-12):
  - Zed base keymaps, Vim mode & Helix mode: <https://zed.dev/docs/vim>,
    <https://zed.dev/docs/key-bindings>,
    <https://zed.dev/docs/reference/all-settings>,
    <https://github.com/zed-industries/zed/blob/master/crates/vim/src/vim.rs>
  - Helix official keymap: <https://docs.helix-editor.com/keymap.html>
  - VS Code `when` clause contexts:
    <https://code.visualstudio.com/api/references/when-clause-contexts>
  - Discord, Slack & Element keyboard shortcuts:
    <https://support.discord.com/hc/en-us/articles/31232432266647-Discord-Commands-Shortcuts-and-Navigation-Guide>,
    <https://slack.com/help/articles/201374536-slack-keyboard-shortcuts>,
    <https://shortcutskeys.com/applications/element/shortcuts/>
