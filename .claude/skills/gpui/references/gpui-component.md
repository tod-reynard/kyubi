# gpui-component and gpui-base

What `gpui-component` 0.11.0 and `gpui-base` 0.11.0 offer, the pieces
with sharp edges, and what to avoid. Both crates are Apache-2.0, from
the `longbridge/gpui-kit` repository
(<https://github.com/longbridge/gpui-kit>), and pin
`gpui-pre = "=0.3.14"` in their manifests
(<https://crates.io/api/v1/crates/gpui-component/0.11.0/dependencies>).
Read on 2026-11-28. Snippets are adapted from the cited files and are
unchecked against a compiler. Paths are relative to each crate's root.
For moving the pin, see
[versions-and-sources.md](versions-and-sources.md#upgrading-the-pin).

## Contents

- [How the crates fit](#how-the-crates-fit)
- [Pieces worth knowing](#pieces-worth-knowing)
- [Input and Textarea](#input-and-textarea)
- [A composer that sends on enter](#a-composer-that-sends-on-enter)
- [Theme](#theme)
- [Pieces to avoid or treat with care](#pieces-to-avoid-or-treat-with-care)
- [The dock data model](#the-dock-data-model)

## How the crates fit

- `gpui-base` holds unstyled behaviour: `Root`, the input engine
  (`InputBaseState<M>`), focus traps, the dock data tree, reduce-motion,
  headless test support.
- `gpui-component` holds the styled widgets and re-exports much of
  gpui-base, including `Root` (`src/lib.rs`).
- `gpui-kit` is an umbrella crate. Depending on it makes GPUI's macros
  rewrite `gpui::` paths to `gpui_kit::`
  (`gpui-pre-macros/src/gpui_pre_facade_paths.rs`), so a workspace that
  depends on `gpui` directly should not add it.

Keep gpui-component and gpui-base in the crate that hosts the widgets.
Plugin or feature crates that only define views can use plain `gpui`
through the workspace alias, and reach a widget by having the host crate
render it (for example through a small widget-kit trait the host
implements), rather than each adding gpui-component.

`gpui_component::init(cx)` must run once before any window opens. It
initializes the theme (starting in `Light`), registers `Root`'s window
plugin used by dialogs, sheets and notifications, and installs the
components' default key bindings (`src/lib.rs::init`). Every window's
root view is `Root::new(view, window, cx)` (`gpui-base/src/root.rs`).

## Pieces worth knowing

| Piece | Path | Notes |
|---|---|---|
| `Root` | `gpui-base/src/root.rs` | every window's root; binds `tab`/`shift-tab` to focus traversal in the `Root` context |
| `InputState` + `Input` | `gpui-base/src/input/input/`, `src/input/input.rs` | single-line fields, filters, palette queries |
| `TextareaState` + `Textarea` | `gpui-base/src/input/textarea/`, `src/input/textarea.rs` | multi-line editors and chat composers |
| `Theme`, `ActiveTheme`, `ThemeMode` | `src/theme/mod.rs` | the colour palette all widgets read; map the app's own tokens onto it |
| `Kbd` | `src/kbd.rs` | shortcut hints in palettes, overlays and menus |
| `TabBar`, `Tab` | `src/tab/` | tab-group chrome, fed from the app's layout model |
| `TitleBar` | `src/title_bar.rs` | themed caption on Windows and macOS |
| `FocusTrapElement` | `gpui-base/src/focus_trap.rs` | overlays |
| `Command`, `CommandState`, `CommandItem`, `CommandGroup` | `src/command/` | a command palette; see below |
| `List`, `ListState<D>`, `ListDelegate` | `src/list/` | palette-style pick lists; not for chat logs |
| reduce-motion | `gpui-base/src/reduce_motion.rs` | `init` reads the OS preference into the app; transitions should respect it |

**`Command`** is "a command palette: a search field over a filtered list
of commands, with groups, Action keybinding hints and keyboard
navigation" (`src/command/mod.rs`). Its builder is
`Command::new(&state)` with `.item(…)`, `.group(…)`, `.on_confirm(…)`,
`.on_cancel(…)`, `.placeholder(…)`; an item is
`CommandItem::new().label(…).action(Box<dyn Action>).keywords(…)`
(`src/command/command.rs`, `src/command/item.rs`). A palette that must
check availability against the previously focused element, offer preset
arguments, or show an order the app computes itself needs more than the
default. Before adopting `Command`, check that it can show items in an
order you supply with its own filtering and scoring turned off; if it
cannot, write your own palette.

**`Kbd`**: `Kbd::binding_for_action_in(&action, &focus_handle, window)`
resolves the handle in the previous frame, so it returns `None` for an
element drawn for the first time (`src/kbd.rs`).

**Two `ListState`s.** `gpui_component::list::ListState<D: ListDelegate>`
is this widget's state; `gpui::ListState` is GPUI's variable-height
list. Name them with full paths where both are in scope.

## Input and Textarea

Both are `InputBaseState<M>` in gpui-base (`src/input/base/state.rs`):
`InputState = InputBaseState<InputMode>`,
`TextareaState = InputBaseState<TextareaMode>`. The engine implements
GPUI's `EntityInputHandler`, so IME composition works without app code
(`impl<M> EntityInputHandler for InputBaseState<M>`). GPUI's IME ranges
are UTF-16.

- `InputEvent` is `Change`, `PressEnter { secondary, shift }`, `Focus`,
  `Blur`. `set_value(…, window, cx)` replaces the text without emitting
  `Change`; `value()` returns the text; `focus(window, cx)` focuses it.
- The engine pushes key context `Input` for every mode, the textarea
  included, and binds, among others, `enter`, `shift-enter`,
  `ctrl-enter` or `cmd-enter`, `escape`, arrows, `tab`, and on Windows
  and Linux `ctrl-a/c/x/v/z/y/f/h` (`src/input/base/state.rs`). Override
  them for one widget with a `MyContext > Input` predicate added after
  gpui-component's bindings.
- **What gpui-base does with enter.** Its `Input` context binds `enter`,
  `shift-enter`, and `cmd-enter` on macOS or `ctrl-enter` elsewhere, to
  its own `Enter { secondary, shift }` action (`init` in
  `src/input/base/state.rs`). `InputBaseState::enter` emits
  `PressEnter`. In a multi-line state it also inserts a newline unless
  `submit_on_enter(true)` is set and `shift` is not held; the secondary
  form never inserts one.

## A composer that sends on enter

There are two routes: the event route (`submit_on_enter(true)` and a
`PressEnter` subscription) and the binding route below. Use one, never
both. The binding route keeps "send" a named action that the palette,
keymap and tests can reach.

```rust
// Adapted from gpui-base/src/input/base/state.rs and gpui-component/src/input/.
// Unchecked against a compiler.
mod composer {
    gpui::actions!(composer, [Send]);   // a module, so `Send` does not shadow std's
}

// The app's default keymap layer, bound after gpui-component's bindings.
// `secondary-` needs KeyBinding::load (SKILL.md, gotcha 2):
//   enter            composer::Send   "Composer > Input"
//   secondary-enter  composer::Send   "Composer > Input"
//   shift-enter      left to gpui-base's `Input` binding: a new line

let draft = cx.new(|cx| {
    TextareaState::new(window, cx)       // submit_on_enter stays unset
        .auto_grow(1, 10)
        .placeholder("Message")
});
let sub = cx.subscribe_in(&draft, window, |this, state, event: &InputEvent, window, cx| {
    match event {
        InputEvent::Change => this.on_draft_changed(state.read(cx).value(), cx),
        InputEvent::Focus | InputEvent::Blur => this.update_focus_facts(window, cx),
        InputEvent::PressEnter { .. } => {}  // not the send route; never send from here
    }
});

// in render: the element that carries `Composer` handles the action.
div()
    .key_context("Composer")
    .on_action(cx.listener(|this, _: &composer::Send, window, cx| {
        this.send(window, cx);           // never cx.propagate() here
    }))
    .child(Textarea::new(&draft))
```

- **Why the app binding wins.** Both predicates match at the depth of
  the `Input` context, so the binding added later wins
  (`Keymap::bindings_for_input` sorts by depth, then by reverse
  insertion order, in `gpui-pre/src/keymap.rs`; `depth_of` in
  `src/keymap/context.rs`). `InputBaseState::enter` then never runs for
  `enter` or `secondary-enter`: no newline is inserted and no
  `PressEnter` is emitted. Leave `submit_on_enter` unset and ignore
  `PressEnter`.
- **The handler must consume the action.** GPUI tries the matching
  bindings in precedence order and stops at the first action a listener
  handles (`dispatch_key_event` in `gpui-pre/src/window.rs`). If no
  listener on the focus path handles `composer::Send`, or the handler
  calls `cx.propagate()`, GPUI dispatches gpui-base's `Enter` next and a
  newline appears. Register the listener on the element that carries the
  `Composer` context.
- **Unverified:** whether the override leaves IME composition (an
  `enter` that commits a candidate) and the input's context menus
  working was not tested as of 2026-11-28. If it breaks IME, switch to
  the event route and drop the `enter` binding.
- When a completion popup is open, `enter` usually accepts the
  completion; branch on that state in the handler.
- `update_focus_facts` in the snippet only gathers facts (input focus,
  whether the draft is empty) as plain data; whether a typing notice or
  similar side effect goes out is decided elsewhere.

## Theme

From `src/theme/mod.rs`:

- `Theme` is an app-wide `Global`; `Theme::global(cx)` reads it,
  `cx.theme()` via `ActiveTheme`, and it derefs to `ThemeColor`
  (`background`, `foreground`, `border`, `accent`, `muted_foreground`,
  `ring`, …).
- `ThemeMode` is `Light` or `Dark`. There is no `System` variant, and
  `From<WindowAppearance> for ThemeMode` maps the vibrant variants to
  their plain ones.
- `Theme::change(mode, None, cx)` loads the registered theme for the
  mode, through `Theme::update`, and refreshes every window. Its second
  parameter is `Option<&mut Window>`, kept for compatibility and not
  read. `Theme::sync_system_appearance(Some(window), cx)` reads
  `window.appearance()` and calls `change`; it falls back to
  `cx.window_appearance()` only when given `None`, which is wrong on
  Linux (gpui-kit issue #104, cited in the source).
- `Theme::update(cx, |theme| …)` is the edit path that keeps `colors`,
  `tokens` and the gpui-base projection in step; prefer it to
  `Theme::global_mut`.
- Nothing in gpui-component or gpui-base subscribes to appearance
  changes (no `observe_window_appearance` in either crate's source). The
  app subscribes in every window, converts `window.appearance()` to
  plain data, resolves the mode against the user's setting and applies
  it with `Theme::change`. `sync_system_appearance` chooses the mode
  without any user setting, so an app with a light/dark/system setting
  does not call it.
- `App::set_window_appearance` is macOS-only: on Windows and Linux it is
  a no-op, and on macOS a forced value stops windows tracking the system
  until `None` is passed (`gpui-pre/src/app.rs`). On Windows, forcing
  dark mode in the app against a light system probably leaves the native
  title bar following the system (inferred from the no-op, not tested).

Because the theme is one global, every window shows the same mode.

## Pieces to avoid or treat with care

| Piece | Caveat |
|---|---|
| `DockArea`, `PaneTree`, `DockAreaState`, `PanelRegistry` | own their layout data with pixel sizes; a project with its own layout model must not keep a second copy here |
| `ThemeRegistry` for user themes | reads JSON only; a project whose theme files are JSONC, YAML or TOML parses them itself. Its built-in defaults may still feed `Theme` |
| Markdown and HTML `text` module | an app that renders remote rich text (chat, mail) usually needs its own sanitizer and span model; check what the module accepts before feeding it untrusted HTML |
| `MessageScroller` | wraps `gpui::ListState` with `ListAlignment::Top` and `FollowMode::Tail`; a list that needs direct control of `splice_focusable` and its own diff mapping uses `gpui::ListState` itself. Read it for the scroll-handler `cx.defer` pattern |
| `gpui-fast` feature | swaps the GPUI backend for Longbridge's fork; a workspace that keeps one GPUI does not enable it |
| `gpui-kit` umbrella, `gpui-webview`, `gpui-shell` | the umbrella changes macro paths; add the others only when needed |
| `LiveRegion` | **not in 0.11.0**; it exists only on gpui-kit `main` (`crates/component/src/live_region.rs`). Carry your own announcer until a pinned release ships it |

## The dock data model

Worth reading for design. `gpui-base/src/dock/` is a pure-data
`PaneTree` with stable `NodeId`/`PanelId`, `Split` and `Tabs`
containers, edits that return `EditResult` (`insert_panel`,
`remove_panel`, `move_panel`, `split`, `set_active`, `set_sizes` in
`src/dock/layout/edit.rs`), sizes as `Vec<Option<Pixels>>`, and a
`DockArea` that projects the tree into entities. gpui-component adds
only two dock actions, `dock::ToggleZoom` and `dock::ClosePanel`
(`src/dock/mod.rs`). Sources:
<https://github.com/longbridge/gpui-kit/blob/main/crates/base/src/dock/mod.rs>,
<https://github.com/longbridge/gpui-kit/blob/main/crates/base/src/dock/layout/edit.rs>.

A project that wants integer weights, generational IDs, proved edits or
directional focus keeps its own tree; the gpui-base tree's normalization
is still a useful reference for a reconcile step, and it may be vendored
with its Apache-2.0 notice and an origin record.

The word "dock" can mean two things in a GPUI app: gpui-base's pane tree
and `DockArea`, or the app's own side regions. Name which one you mean.
