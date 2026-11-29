# gpui-component in kyubi

What kyubi takes from `gpui-component` 0.11.0 and `gpui-base` 0.11.0,
what it does not, how to move the exact pin, and where each GPUI API is
defined in the pinned source. Both crates are Apache-2.0, from the
`longbridge/gpui-kit` repository, and pin `gpui-pre = "=0.3.14"` in
their manifests. Snippets are adapted from the cited files and are
unchecked against a compiler. Paths are relative to each crate's root.

## Contents

- [How the crates fit](#how-the-crates-fit)
- [Used](#used)
- [Input and Textarea](#input-and-textarea)
- [Theme](#theme)
- [Not used, and why](#not-used-and-why)
- [The dock data model](#the-dock-data-model)
- [Where to read each API](#where-to-read-each-api)
- [Upgrading the pin](#upgrading-the-pin)

## How the crates fit

- `gpui-base` holds unstyled behaviour: `Root`, the input engine
  (`InputBaseState<M>`), focus traps, the dock data tree, reduce-motion,
  headless test support.
- `gpui-component` holds the styled widgets and re-exports much of
  gpui-base, including `Root` (`src/lib.rs`).
- `gpui-kit` is an umbrella crate. Kyubi does not depend on it: its
  presence makes GPUI's macros rewrite `gpui::` paths to `gpui_kit::`
  (`gpui-pre-macros/src/gpui_pre_facade_paths.rs`).

Only `kyubi-ui` uses gpui-component and gpui-base
([D2](../../../../docs/architecture.md#decision-records), proposed;
[crate map](../../../../docs/architecture.md#crate-map)).
`kyubi-feature-api` and the `kyubi-feature-*` crates use plain `gpui`
through the workspace alias, as its macros require, and modules draw
through the widget-kit trait that `kyubi-feature-api` defines and
`kyubi-ui` implements. A component a module's view needs is reached only
by hosting that view in `kyubi-ui`, never by adding gpui-component to
the module's crate.

`gpui_component::init(cx)` must run once before any window opens. It
initializes the theme (starting in `Light`), registers `Root`'s window
plugin used by dialogs, sheets and notifications, and installs the
components' default key bindings (`src/lib.rs::init`). Every window's
root view is `Root::new(view, window, cx)` (`gpui-base/src/root.rs`).

## Used

**Proposed** unless marked; the design is in
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md).

| Piece | Path | kyubi use |
|---|---|---|
| `Root` | `gpui-base/src/root.rs` | every window's root; binds `tab`/`shift-tab` to focus traversal in the `Root` context |
| `InputState` + `Input` | `gpui-base/src/input/input/`, `src/input/input.rs` | filters, palette query, single-line fields |
| `TextareaState` + `Textarea` | `gpui-base/src/input/textarea/`, `src/input/textarea.rs` | the composer |
| `Theme`, `ActiveTheme`, `ThemeMode` | `src/theme/mod.rs` | the colour palette all widgets read; kyubi's tokens are mapped onto it |
| `Kbd` | `src/kbd.rs` | shortcut hints in the palette, which-key and menus |
| `TabBar`, `Tab` | `src/tab/` | tab-group chrome, fed from kyubi's layout tree |
| `TitleBar` | `src/title_bar.rs` | themed caption on Windows and macOS |
| `FocusTrapElement` | `gpui-base/src/focus_trap.rs` | overlays |
| `Command`, `CommandState`, `CommandItem`, `CommandGroup` | `src/command/` | candidate for the palette and quick switcher; see below |
| `List`, `ListState<D>`, `ListDelegate` | `src/list/` | candidate for palette-style pick lists; not for the timeline |
| reduce-motion | `gpui-base/src/reduce_motion.rs` | `init` reads the OS preference into the app; kyubi's transitions respect it |

**`Command`** is "a command palette: a search field over a filtered list
of commands, with groups, Action keybinding hints and keyboard
navigation" (`src/command/mod.rs`). Its builder is
`Command::new(&state)` with `.item(…)`, `.group(…)`, `.on_confirm(…)`,
`.on_cancel(…)`, `.placeholder(…)`; an item is
`CommandItem::new().label(…).action(Box<dyn Action>).keywords(…)`
(`src/command/command.rs`, `src/command/item.rs`). Kyubi's palette needs
availability against the previous focus, preset arguments, and an order
that `kyubi-core` computes (palette ranking is a core function, D15;
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#command-palette)).
Before adopting `Command`, check that it can show items in an order
kyubi supplies, with its own filtering and scoring turned off. If it
cannot, write kyubi's own palette.

**`Kbd`**: `Kbd::binding_for_action_in(&action, &focus_handle, window)`
resolves the handle in the previous frame, so it returns `None` for an
element drawn for the first time (`src/kbd.rs`).

**Two `ListState`s.** `gpui_component::list::ListState<D: ListDelegate>`
is this widget's state; `gpui::ListState` is GPUI's variable-height list
used by the timeline. Name them with full paths where both are in scope.

## Input and Textarea

Both are `InputBaseState<M>` in gpui-base (`src/input/base/state.rs`):
`InputState = InputBaseState<InputMode>`,
`TextareaState = InputBaseState<TextareaMode>`. The engine implements
GPUI's `EntityInputHandler`, so IME composition works without kyubi code
(`impl<M> EntityInputHandler for InputBaseState<M>`). GPUI's IME ranges
are UTF-16.

The composer sends through a key binding, not through `PressEnter`
([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#the-composer),
proposed). `enter` and `secondary-enter` under `Composer > Input`
dispatch kyubi's `composer::Send`, and the composer handles that action.

```rust
// Adapted from gpui-base/src/input/base/state.rs and gpui-component/src/input/.
// Unchecked against a compiler.
mod composer {
    gpui::actions!(composer, [Send]);   // a module, so `Send` does not shadow std's
}

// Kyubi's default keymap layer, bound after the snapshot of gpui-component's
// bindings. `secondary-` needs KeyBinding::load (SKILL.md gotcha 3):
//   enter            composer::Send   "Composer > Input"
//   secondary-enter  composer::Send   "Composer > Input"
//   shift-enter      left to gpui-base's `Input` binding: a new line

let draft = cx.new(|cx| {
    TextareaState::new(window, cx)       // submit_on_enter stays unset
        .auto_grow(1, 10)
        .placeholder("Message")          // kyubi's label includes room and account
});
let sub = cx.subscribe_in(&draft, window, |this, state, event: &InputEvent, window, cx| {
    match event {
        InputEvent::Change => this.on_draft_changed(state.read(cx).value(), cx),
        InputEvent::Focus | InputEvent::Blur => this.update_typing_state(window, cx),
        InputEvent::PressEnter { .. } => {}  // not the send route; never send from here
    }
});

// in render: the element that carries `Composer` handles the action.
div()
    .key_context("Composer")
    .on_action(cx.listener(|this, _: &composer::Send, window, cx| {
        // With `completing`, enter accepts the completion instead
        // (ui-and-keyboard.md, Composer bindings).
        this.send(window, cx);           // never cx.propagate() here
    }))
    .child(Textarea::new(&draft))
```

- **What gpui-base does with enter.** Its `Input` context binds `enter`,
  `shift-enter`, and `cmd-enter` on macOS or `ctrl-enter` elsewhere, to
  its own `Enter { secondary, shift }` action (`init` in
  `src/input/base/state.rs`). `InputBaseState::enter` emits
  `PressEnter`. In a multi-line state it also inserts a newline unless
  `submit_on_enter(true)` is set and `shift` is not held; the secondary
  form never inserts one.
- **Why the kyubi binding wins.** Both predicates match at the depth of
  the `Input` context, so the binding added later wins
  (`Keymap::bindings_for_input` sorts by depth, then by reverse
  insertion order, in `gpui-pre/src/keymap.rs`; `depth_of` in
  `src/keymap/context.rs`). `InputBaseState::enter` then never runs for
  `enter` or `secondary-enter`: no newline is inserted and no
  `PressEnter` is emitted. The composer leaves `submit_on_enter` unset
  and ignores `PressEnter`.
- **The handler must consume the action.** GPUI tries the matching
  bindings in precedence order and stops at the first action a listener
  handles (`dispatch_key_event` in `gpui-pre/src/window.rs`). If no
  listener on the focus path handles `composer::Send`, or the handler
  calls `cx.propagate()`, GPUI dispatches gpui-base's `Enter` next and a
  newline appears. Register the listener on the element that carries the
  `Composer` context.
- **One route only.** The event route (`submit_on_enter(true)` and a
  `PressEnter` subscription) replaces the binding only if the test for
  [Q44](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)
  shows that the override breaks IME composition. The two are never used
  together.
- **Sending.** `send` reads the draft and asks `kyubi-core`'s send-as
  check for a `SendPermit`, then sends through the panel's
  `AccountHandle` (D15;
  [verification.md](../../../../docs/verification.md#9-sending-account-checks)).
  The view does not decide which account sends.
- `InputEvent` is `Change`, `PressEnter { secondary, shift }`, `Focus`,
  `Blur`. `set_value(…, window, cx)` replaces the text without emitting
  `Change`; `value()` returns the text; `focus(window, cx)` focuses it.
- The engine pushes key context `Input` for every mode, the textarea
  included, and binds, among others, `enter`, `shift-enter`,
  `ctrl-enter` or `cmd-enter`, `escape`, arrows, `tab`, and on Windows
  and Linux `ctrl-a/c/x/v/z/y/f/h` (`src/input/base/state.rs`). Kyubi
  overrides the composer's with `Composer > Input` predicates, added
  after gpui-component's
  ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#key-contexts),
  proposed).
- `update_typing_state` in the snippet only gathers facts (composer
  focus, whether the draft is empty) as plain data. Whether a typing
  notice is sent, and from which account, is a `kyubi-core` decision
  (D11, D15); the view sends what it allows through the panel's
  `AccountHandle`.
- Whether the composer's overrides parse and leave IME composition and
  the input's menus working is
  [Q44](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).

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
  changes (no `observe_window_appearance` in either crate's source).
  Kyubi's `Workspace` subscribes in every window, converts
  `window.appearance()` to the core's enum, gets the mode from
  `kyubi-core::appearance` and applies it with `Theme::change`
  ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#following-the-os)).
  It does not call `sync_system_appearance`, which would choose the mode
  without the `appearance.mode` setting.
- `App::set_window_appearance` is macOS-only: on Windows and Linux it is
  a no-op, and on macOS a forced value stops windows tracking the system
  until `None` is passed (`gpui-pre/src/app.rs`).

Because the theme is one global, every window shows the same mode.

## Not used, and why

| Piece | Reason |
|---|---|
| `DockArea`, `PaneTree`, `DockAreaState`, `PanelRegistry` | the workspace in `kyubi-core` is the source of truth (D8, D17, accepted); pixel sizes break its integer geometry. Kyubi's docks are regions of that workspace, not gpui-base's dock |
| `ThemeRegistry` for user themes | JSON only; kyubi's theme files are JSONC, YAML or TOML through `kyubi-settings` (R7). Its built-in defaults may still feed `Theme` |
| Markdown and HTML `text` module | Matrix `formatted_body` goes through kyubi's own sanitizer and span model ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model)) |
| `MessageScroller` | wraps `gpui::ListState` with `ListAlignment::Top` and `FollowMode::Tail`; kyubi needs direct control of `splice_focusable` and the diff mapping. Read it for the scroll-handler `cx.defer` pattern |
| `gpui-fast` feature | swaps the GPUI backend for Longbridge's fork; one GPUI only |
| `gpui-kit` umbrella, `gpui-webview`, `gpui-shell` | not needed; the umbrella changes macro paths |
| `LiveRegion` | **not in 0.11.0**; it exists only on gpui-kit `main` (`crates/component/src/live_region.rs`). Kyubi carries its own announcer until a pinned release ships it ([Q66](../../../../docs/open-questions.md#waiting-on-upstream)) |

## The dock data model

Read for design only. `gpui-base/src/dock/` is a pure-data `PaneTree`
with stable `NodeId`/`PanelId`, `Split` and `Tabs` containers, edits
that return `EditResult` (`insert_panel`, `remove_panel`, `move_panel`,
`split`, `set_active`, `set_sizes` in `src/dock/layout/edit.rs`), sizes
as `Vec<Option<Pixels>>`, and a `DockArea` that projects the tree into
entities. gpui-component adds only two dock actions, `dock::ToggleZoom`
and `dock::ClosePanel` (`src/dock/mod.rs`).

Kyubi's tree in `kyubi-core::layout` differs on purpose: integer
weights, generational IDs in a flat arena, Verus-proved edits, and
directional focus (D8). The gpui-base tree's normalization is a useful
reference for the reconcile step; vendoring it with its notice and an
origin record is allowed (D21), and nothing is planned.

The word "dock" means two things. In gpui-base it is this pane tree and
`DockArea`. In kyubi it is a **region**: the left, right or bottom dock
of a workspace, beside the free **centre**
([glossary](../../../../docs/architecture.md#glossary),
[D17](../../../../docs/architecture.md#decision-records), accepted).
Kyubi's docks, their sizes in text units, their show, hide and auto-hide
state, and the links between panels are `kyubi-core` data. No gpui-base
dock type holds any of it
([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#what-gpui-components-dock-is-and-is-not-used-for)).

## Where to read each API

Read the file that defines an API, not only its doc comment. Paths are
relative to each crate's root at the pinned version.

| Topic | File |
|---|---|
| Actions, `actions!`, `NoAction`, `Unbind` | `gpui-pre/src/action.rs`, `gpui-pre-macros/src/derive_action.rs` |
| Key bindings, keystroke syntax | `gpui-pre/src/keymap/binding.rs`, `src/platform/keystroke.rs` |
| Contexts and predicates | `gpui-pre/src/keymap/context.rs`, `src/keymap.rs` |
| Dispatch, focus, pending input, appearance | `gpui-pre/src/window.rs` |
| `Context<T>`: spawn, listener, observers | `gpui-pre/src/app/context.rs` |
| Elements, focus and a11y builders | `gpui-pre/src/elements/div.rs`, `src/element.rs` |
| Lists | `gpui-pre/src/elements/list.rs`, `src/elements/uniform_list.rs` |
| Images | `gpui-pre/src/elements/img.rs`, `src/platform.rs` (`Image`) |
| Accessibility guide | `gpui-pre/src/_accessibility.rs` |
| Tests | `gpui-pre/src/app/test_context.rs`, `examples/testing.rs` |
| Root, Input, dock data | `gpui-base/src/root.rs`, `src/input/`, `src/dock/` |
| Theme, widgets | `gpui-component/src/theme/mod.rs`, `src/<widget>.rs` |

`gpui-pre/examples/` has a runnable example for most topics (`a11y.rs`,
`tab_stop.rs`, `focus_visible.rs`, `list_example.rs`, `uniform_list.rs`,
`input.rs`, `testing.rs`).

## Upgrading the pin

gpui-component pins one `gpui-pre` snapshot exactly, and kyubi follows
it (D2). Supply-chain checks matter because `gpui-pre` is republished
weekly by a single crates.io account without trusted publishing
([research/gpui.md](../../../../docs/research/gpui.md) §1.2,
[Q4](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).

1. **Find the new pair.** Read the new gpui-component version's
   dependencies
   (`https://crates.io/api/v1/crates/gpui-component/<version>/dependencies`)
   and note its exact `gpui-pre` requirement. gpui-base must be the same
   version.
2. **Identify the snapshot.** The `gpui-pre` crate description names the
   Zed commit ("snapshot of zed@<sha>",
   `https://crates.io/api/v1/crates/gpui-pre/<version>`). Confirm the
   commit exists in `zed-industries/zed`. Before a public release,
   compare the published source with Zed's at that commit, or record a
   `cargo vet` audit.
3. **Bump together, in one commit:** the workspace `gpui` alias
   (`gpui-pre`), `gpui-pre-platform`, `gpui-pre-macros` if used
   directly, `gpui-pre-util` (used by the vendored `gpui_tokio`),
   `gpui-component` and `gpui-base`, each with `=`. Diff
   `crates/gpui_tokio` against Zed's
   `crates/gpui_tokio/src/gpui_tokio.rs` at the new commit and update it
   if it changed.
4. **Check the graph:** `cargo tree -d` lists no `gpui-pre` duplicate
   and no second `gpui`.
5. **Re-check the gotchas in SKILL.md against the new source**, in
   particular: `#[gpui::action]` still absent; `KeyBinding::new` still
   panics; `PENDING_INPUT_TIMEOUT` still 1 s and crate-private;
   `TestWindow` still `pub(crate)`; whether `LiveRegion` has landed;
   whether `Theme` gained a system mode or an appearance subscription;
   whether `ImageSource::Image` still bypasses `image_cache`; the
   `ListState` scroll-handler borrow.
6. **Run the UI tests**, then update this skill's version line and
   [dependencies.md](../../../../docs/dependencies.md) in the same
   commit.
