# gpui-component in kyubi

What kyubi takes from `gpui-component` 0.11.0 and `gpui-base` 0.11.0,
what it does not, and how to move the exact pin. Both crates are
Apache-2.0, from the `longbridge/gpui-kit` repository, and pin
`gpui-pre = "=0.3.14"` in their manifests. Snippets are adapted from the
cited files and are unchecked against a compiler. Paths are relative to
each crate's root.

## Contents

- [How the crates fit](#how-the-crates-fit)
- [Used](#used)
- [Input and Textarea](#input-and-textarea)
- [Theme](#theme)
- [Not used, and why](#not-used-and-why)
- [The dock data model](#the-dock-data-model)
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

Only `kyubi-ui` depends on gpui-component (D2, proposed).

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
availability against the previous focus, recent-first ranking and preset
arguments; check that `Command` can take those from kyubi before
adopting it, and write kyubi's own if it cannot.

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

```rust
// Adapted from gpui-base/src/input/base/state.rs and gpui-component/src/input/.
// Unchecked against a compiler.
let draft = cx.new(|cx| {
    TextareaState::new(window, cx)
        .auto_grow(1, 10)
        .submit_on_enter(true)           // plain enter emits PressEnter without a newline
        .placeholder("Message")          // kyubi's label includes room and account
});
let sub = cx.subscribe_in(&draft, window, |this, state, event: &InputEvent, window, cx| {
    match event {
        InputEvent::PressEnter { secondary: false, shift: false } => this.send(window, cx),
        InputEvent::Change => this.on_draft_changed(state.read(cx).value(), cx),
        InputEvent::Focus | InputEvent::Blur => this.update_typing_state(window, cx),
        _ => {}
    }
});
// in render:
Textarea::new(&draft)
```

- `enter` always emits `PressEnter`. In a multi-line state it also
  inserts a newline unless `submit_on_enter(true)` is set and `shift` is
  not held; `secondary-enter` never inserts one (`InputBaseState::enter`
  in `src/input/base/state.rs`). ui-and-keyboard.md instead routes send
  through a `Composer > Input` binding (proposed); use one route, not
  both.
- `InputEvent` is `Change`, `PressEnter { secondary, shift }`, `Focus`,
  `Blur`. `set_value(…, window, cx)` replaces the text without emitting
  `Change`; `value()` returns the text; `focus(window, cx)` focuses it.
- The engine pushes key context `Input` and binds, among others,
  `enter`, `shift-enter`, `secondary-enter`, `escape`, arrows, `tab`,
  and on Windows and Linux `ctrl-a/c/x/v/z/y/f/h`
  (`src/input/base/state.rs`). Kyubi overrides them with
  `Composer > Input` predicates, added after gpui-component's
  ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#key-contexts),
  proposed).
- Typing notices follow the composer's focus and draft, through the
  panel's `AccountHandle` (D11).

## Theme

From `src/theme/mod.rs`:

- `Theme` is an app-wide `Global`; `Theme::global(cx)` reads it,
  `cx.theme()` via `ActiveTheme`, and it derefs to `ThemeColor`
  (`background`, `foreground`, `border`, `accent`, `muted_foreground`,
  `ring`, …).
- `ThemeMode` is `Light` or `Dark`. There is no `System` variant, and
  `From<WindowAppearance> for ThemeMode` maps the vibrant variants to
  their plain ones.
- `Theme::change(mode, window, cx)` loads the registered theme for the
  mode and refreshes every window.
  `Theme::sync_system_appearance(Some(window), cx)` reads
  `window.appearance()` and calls `change`; it falls back to
  `cx.window_appearance()` only when given `None`, which is wrong on
  Linux (gpui-kit issue #104, cited in the source).
- `Theme::update(cx, |theme| …)` is the edit path that keeps `colors`,
  `tokens` and the gpui-base projection in step; prefer it to
  `Theme::global_mut`.
- Nothing in gpui-component or gpui-base subscribes to appearance
  changes (no `observe_window_appearance` in either crate's source).
  Kyubi's `Workspace` subscribes in every window in `system` mode
  ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#following-the-os)).

Because the theme is one global, every window shows the same mode.

## Not used, and why

| Piece | Reason |
|---|---|
| `DockArea`, `PaneTree`, `DockAreaState`, `PanelRegistry` | the layout tree in `kyubi-core` is the source of truth (D8, accepted); pixel sizes break its integer geometry |
| `ThemeRegistry` for user themes | JSON only; kyubi's theme files are JSONC, YAML or TOML through `kyubi-settings` (R7). Its built-in defaults may still feed `Theme` |
| Markdown and HTML `text` module | Matrix `formatted_body` goes through kyubi's own sanitizer and span model ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model)) |
| `MessageScroller` | wraps `gpui::ListState` with `ListAlignment::Top` and `FollowMode::Tail`; kyubi needs direct control of `splice_focusable` and the diff mapping. Read it for the scroll-handler `cx.defer` pattern |
| `gpui-fast` feature | swaps the GPUI backend for Longbridge's fork; one GPUI only |
| `gpui-kit` umbrella, `gpui-webview`, `gpui-shell` | not needed; the umbrella changes macro paths |
| `LiveRegion` | **not in 0.11.0**; it exists only on gpui-kit `main` (`crates/component/src/live_region.rs`). Kyubi carries its own announcer until a pinned release ships it |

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
reference for the reconcile step; vendoring it with its notice is
allowed by D3, and nothing is planned.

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
