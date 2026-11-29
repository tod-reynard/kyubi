# Actions and keymaps

Defining actions, binding keys, key contexts and predicates, dispatch,
multi-stroke sequences, the which-key overlay's pending-input API, and
kyubi's user keymap loader and schema. Everything was read in `gpui-pre`
0.3.14 and `gpui-pre-macros` 0.3.14. Snippets are adapted from the cited
files and are unchecked against a compiler. Kyubi's keymap design
(default bindings, the `!Input` rule, the file format, conflict
detection) is **proposed** in
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#the-keyboard-model);
this file covers the GPUI mechanics under it.

## Contents

- [Defining actions](#defining-actions)
- [Handling actions](#handling-actions)
- [Key contexts and predicates](#key-contexts-and-predicates)
- [Binding keys](#binding-keys)
- [How a keystroke is resolved](#how-a-keystroke-is-resolved)
- [Multi-stroke sequences and pending input](#multi-stroke-sequences-and-pending-input)
- [Showing bindings in the UI](#showing-bindings-in-the-ui)
- [The user keymap loader](#the-user-keymap-loader)
- [Generating the keymap schema](#generating-the-keymap-schema)

## Defining actions

Two forms exist (`src/action.rs`,
`gpui-pre-macros/src/derive_action.rs`). The `#[gpui::action]` attribute
in `docs/key_dispatch.md` does not exist.

```rust
// Adapted from gpui-pre/src/action.rs (doc examples). Unchecked against a compiler.
use gpui::{Action, actions};

// Unit actions: workspace::FocusLeft, workspace::FocusRight, ...
actions!(workspace, [
    /// Move focus to the panel on the left.
    FocusLeft,
    /// Move focus to the panel on the right.
    FocusRight,
]);

/// Split the focused tab group.
#[derive(Clone, PartialEq, serde::Deserialize, schemars::JsonSchema, Action)]
#[action(namespace = workspace)]
pub struct Split {
    pub axis: SplitAxis,
    pub side: SplitSide,
}
```

- Names are `namespace::Name`. Kyubi's glossary uses the same form
  ([architecture.md](../../../../docs/architecture.md#glossary)). A
  feature module's actions use only its own namespace.
- Doc comments become `Action::documentation()`, which the which-key
  overlay and the palette show.
- `#[action(...)]` options: `namespace = …`, `name = "…"` (no `::`),
  `no_json` (no JSON construction, no schema, no serde derives needed),
  `no_register`, `deprecated_aliases = ["old::Name"]`,
  `deprecated = "message"`.
- Data actions need `serde::Deserialize` and `schemars::JsonSchema`.
  gpui-pre 0.3.14 depends on `schemars` 1.0, and the derive calls
  `<Self as gpui::private::schemars::JsonSchema>`, so the crate's
  `schemars` must be the same major version.
- Registration is at link time through `inventory`. Two actions with the
  same name panic when the `App` is created.
- The derive expands to literal `gpui::` paths, so the defining crate
  needs a dependency named `gpui`, and must not depend on `gpui-kit`
  (`gpui-pre-macros/src/gpui_pre_facade_paths.rs`). The crate map gives
  `kyubi-ui`, `kyubi-feature-api` and every `kyubi-feature-*` crate that
  direct dependency
  ([architecture.md](../../../../docs/architecture.md#crate-map)).
- `zed::NoAction` and `zed::Unbind(name)` are built in. A binding to
  `NoAction` disables lower-precedence bindings for those keys in that
  context; `Unbind` removes the named action from those keys.

## Handling actions

Register listeners on elements during render (`src/elements/div.rs`):

| Builder | Phase | Order |
|---|---|---|
| `.on_action(cx.listener(Self::method))` | `DispatchPhase::Bubble` | focused element to root |
| `.capture_action(cx.listener(…))` | `DispatchPhase::Capture` | root to focused element |

- A bubble handler stops propagation by default. Call `cx.propagate()`
  inside it to pass the action outward (`src/app.rs`, `src/window.rs`
  `dispatch_action_on_node`).
- An action with no listener on the dispatch path is "unavailable":
  `window.is_action_available(&action, cx)` is false and the keystroke
  falls through to the next binding or to text input. Kyubi gates
  feature-module actions this way: a view registers a module's listeners
  only when the module's gate is open for its context
  ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#feature-module-bindings),
  proposed). Gate evaluation is a `kyubi-core` decision (D15). The view
  asks the core for the panel's context and registers or omits the
  listeners as it answers; it never tests spec versions, flags or room
  state itself.
- App-wide actions (quit, open settings) use
  `cx.on_action(|action, cx| …)` on the `App`. These run at the end of
  the bubble phase, only if no element handler took the action or one
  called `cx.propagate()` (`src/app.rs`).
- To run an action as if pressed at a given element, as the palette does
  after restoring focus:
  `focus_handle.dispatch_action(&action, window, cx)` or
  `window.dispatch_action(action.boxed_clone(), cx)` (`src/window.rs`).

## Key contexts and predicates

`.key_context("Timeline")` pushes a `KeyContext` onto the dispatch path.
A context string is identifiers and `key=value` pairs separated by
whitespace, for example `"Panel view=timeline"`
(`src/keymap/context.rs`, `KeyContext::parse`). A string that fails to
parse is logged and dropped.

Predicates (`KeyBindingContextPredicate::parse`) support identifiers,
`a == b`, `a != b`, `!x`, `x && y`, `x || y`, parentheses, and the
descendant operator `Parent > Child`. Three matching facts shape kyubi's
keymap, read in `src/keymap.rs` and `src/keymap/context.rs`:

1. The deepest match on the context stack wins; at equal depth the
   binding added later wins.
2. `!X` is false if `X` appears anywhere on the stack.
3. A bare identifier matches whenever it is on the stack, including when
   a child `Input` is focused.

Kyubi's key-context names (`Workspace`, `TabGroup`, `Panel`, `RoomList`,
`Timeline`, `TimelineEvent`, `Composer`, `ThreadPanel`, `Palette`,
`HintMode`) and its rule that printable-key bindings carry `!Input` are
in
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#key-contexts).
Context values never contain identifiers.

## Binding keys

Keystroke syntax is `[ctrl-][alt-][shift-][cmd-][fn-]key`; `secondary-`
means `cmd` on macOS and `ctrl` elsewhere; whitespace separates the
strokes of a sequence (`src/platform/keystroke.rs`).

| Constructor | Use | Failure |
|---|---|---|
| `KeyBinding::new("ctrl-w l", action, Some("TabGroup"))` | literal defaults in Rust with explicit modifiers | panics on a bad keystroke or predicate, and on any `secondary-` |
| `KeyBinding::load(keys, Box<dyn Action>, Option<Rc<Predicate>>, use_key_equivalents, action_input, cx)` | user files, feature fragments, anything with `secondary-` | returns `InvalidKeystrokeError` |

Both are in `src/keymap/binding.rs`.
`.with_meta(KeyBindingMetaIndex(n))` tags a binding with its source
layer. `cx.bind_keys(iter)` adds bindings and `cx.clear_key_bindings()`
removes them all (`src/app.rs`).

## How a keystroke is resolved

Every frame builds a dispatch tree of focus handles, key contexts and
listeners. On a key-down, GPUI takes the context stack from the focused
element to the root, finds bindings whose keystrokes and predicates
match, and dispatches the winning action; if it is unavailable, it tries
the next. When a binding matches, it is dispatched before text input
unless the key event has `prefer_character_input` set
([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#key-contexts)
records where that flag is set on Windows). Global hooks:
`cx.observe_keystrokes` and `cx.intercept_keystrokes` (`src/app.rs`).

## Multi-stroke sequences and pending input

`PENDING_INPUT_TIMEOUT` is a `pub(crate)` constant of one second in
`src/window.rs`. It is armed only when the typed prefix is itself a
complete binding, when a text input would receive the keystroke's
character, when the pending input is a lone modifier, or when a timeout
is already running; otherwise the sequence waits for the next key.
Pending input belongs to the focus it started in, so a focus change
drops it. The consequences for kyubi's keymap are listed in
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#multi-stroke-sequences-and-the-1-s-timeout).

API for the which-key overlay (**proposed** design in
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#which-key-overlay)):

| Call | Returns | Source |
|---|---|---|
| `cx.observe_pending_input(window, \|this, window, cx\| …)` | a `Subscription`; fires when pending input changes | `src/app/context.rs` |
| `window.pending_input_keystrokes()` | `Option<&[Keystroke]>` | `src/window.rs` |
| `window.pending_input()` | `Option<PendingInputStatus>`: `keystrokes()`, `timeout()` with `duration()`, `remaining(cx)`, `is_paused()` | `src/window.rs` |
| `window.possible_bindings_for_input(&keys)` | the bindings that can follow, including `NoAction`/`Unbind` entries that disable candidates | `src/window.rs`, `src/keymap.rs` |
| `window.set_pending_input_timeout_paused(&entity, paused, cx)` | `bool`; the pause is owned by `entity` and lifts when it is released | `src/window.rs` |

The view's part is to read these, convert them to plain data and render
what `kyubi-core` returns. Which entries are shown, how they are grouped
and labelled, and whether the show delay has passed are core decisions
(D15;
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#which-key-overlay)).
Do not filter or group the candidates in the view.

```rust
// GPUI calls adapted from gpui-pre/src/app/context.rs and src/window.rs.
// The kyubi-core call and the plain-data types are illustrative. Unchecked against a compiler.
let sub = cx.observe_pending_input(window, |this: &mut Workspace, window, cx| {
    let Some(keys) = window.pending_input_keystrokes() else {
        this.which_key = None;
        cx.notify();
        return;
    };
    // Convert: keystroke strings and action names, nothing GPUI-typed.
    let pending: Vec<String> = keys.iter().map(keystroke_text).collect(); // kyubi-ui conversion
    let candidates: Vec<PendingBinding> = window
        .possible_bindings_for_input(keys)
        .iter()
        .map(PendingBinding::from_gpui) // kyubi-ui conversion at the boundary
        .collect();
    // Decide: kyubi-core returns the entries to draw, or None while the delay runs.
    this.which_key = kyubi_core::which_key::entries(
        &pending, &candidates, &this.key_groups, this.pending_elapsed_ms(), this.delay_ms,
    );
    if this.which_key.is_some() && window.pending_input().and_then(|p| p.timeout()).is_some() {
        window.set_pending_input_timeout_paused(&cx.entity(), true, cx);
    }
    cx.notify();
});
```

The overlay must never take focus: pending input is discarded on a focus
change. The 300 ms show delay is kyubi's (`keyboard.which_key_delay`,
proposed). A stored `cx.background_executor().timer(…)` task wakes the
view when the delay may have passed; the view then asks the core again
rather than deciding from the timer alone.

## Showing bindings in the UI

- `window.keystroke_text_for(&action, cx)` gives a display string for
  the highest precedence binding at the current focus.
- `window.highest_precedence_binding_for_action_in(&action, &focus_handle)`
  gives the binding as seen from another focus, which the palette needs
  for the focus it will restore (`src/window.rs`).
- gpui-component's
  `Kbd::binding_for_action_in(&action, &focus_handle, window)` renders
  one. It resolves the handle in the previous frame, so it finds nothing
  for an element drawn for the first time (`gpui-component/src/kbd.rs`).
- `KeyBinding::keystrokes()`, `action()`, `predicate()` and
  `action_input()` read a binding back (`src/keymap/binding.rs`).

## The user keymap loader

GPUI has no keymap-file loader. Zed's `keymap_file.rs`
(GPL-3.0-or-later) may be adapted under D21, keeping its notices and
recording its origin (crate, commit, path), but it is bound to Zed's
settings crates and to GPUI at Zed's commit (Q4). Kyubi's file format is
**proposed** in
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#user-keymap-files).
Parsing JSONC, YAML and TOML belongs to `kyubi-settings`; the GPUI side
turns each parsed entry into a binding:

```rust
// Adapted from gpui-pre/src/keymap/binding.rs, src/keymap/context.rs and src/app.rs.
// Unchecked against a compiler.
fn binding_from_entry(
    entry: &KeymapEntry,          // kyubi-settings' parsed entry; illustrative
    layer: KeyBindingMetaIndex,
    cx: &App,
) -> Result<KeyBinding, KeymapDiagnostic> {
    let predicate = match &entry.context {
        Some(src) => Some(Rc::new(
            KeyBindingContextPredicate::parse(src).map_err(|e| entry.diag(e))?,
        )),
        None => None,
    };
    let action: Box<dyn Action> = match &entry.value {
        BindingValue::Disable => Box::new(gpui::NoAction),
        BindingValue::Action { name, args } => cx
            .build_action(name, args.clone())
            .map_err(|e| entry.diag(e))?,
    };
    KeyBinding::load(&entry.keys, action, predicate, false, entry.args_text(), cx)
        .map(|b| b.with_meta(layer))
        .map_err(|e| entry.diag(e))
}
```

- On every reload, rebuild the whole keymap with
  `cx.clear_key_bindings()` and `cx.bind_keys(…)` in a fixed order:
  gpui-component defaults, kyubi defaults, feature modules by ID, the
  user file. Clearing removes gpui-component's and gpui-base's own
  bindings too (for example `Root`'s `tab`/`shift-tab` and `Input`'s),
  and their `init` functions that install them are mostly `pub(crate)`.
  Snapshot them once, right after `gpui_component::init(cx)`:
  `cx.key_bindings().borrow().bindings().cloned().collect::<Vec<_>>()`
  (`src/app.rs::key_bindings`, `src/keymap.rs::Keymap::bindings`;
  `KeyBinding: Clone`), and re-add that snapshot as the first layer of
  every rebuild. **Proposed**; not yet tried
  ([Q60](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
- A bad entry becomes a diagnostic with file, line and reason; the rest
  of the file still loads.
- Conflict detection asks GPUI's matcher
  (`Keymap::bindings_for_input(sequence, stack)`) which bindings win for
  each context stack, converts those results and each binding's source
  layer into plain data, and passes them to `kyubi-core`, which returns
  the findings and their severities (D15;
  [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#conflict-detection)).
  Evaluating predicates stays a GPUI call; classifying the results does
  not.
- `use_key_equivalents` selects macOS keyboard-layout key-equivalent
  mapping (`src/platform/keyboard.rs`, `PlatformKeyboardMapper`); pass
  `false` unless the file asks for it.

## Generating the keymap schema

The action registry supplies everything a JSON Schema for the keymap
needs (`src/app.rs`):

| Call | Gives |
|---|---|
| `cx.all_action_names()` | every registered name |
| `cx.action_schemas(&mut generator)` | `(name, Option<Schema>)`; `None` for unit and `no_json` actions |
| `cx.action_schema_by_name(name, &mut generator)` | one action's schema |
| `cx.action_documentation()` | name to doc comment |
| `cx.deprecated_actions_to_preferred_actions()` | alias to canonical name |
| `cx.action_deprecation_messages()` | name to deprecation message |

The generator is a `schemars::SchemaGenerator` (schemars 1.0). The
schema's shape (a `oneOf` of `false`, the names of argument-free
actions, and one `{action, args}` object per data action) is
**proposed** in
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#user-keymap-files).
Predicates are strings: JSON Schema cannot check them, so the loader
does.
