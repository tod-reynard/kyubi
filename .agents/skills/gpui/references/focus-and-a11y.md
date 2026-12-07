# Focus and accessibility

Focus handles, tab order, focus styling, directional focus through a
layout model, focus traps, AccessKit roles and properties, and
announcements. Read in `gpui-pre` 0.3.14, `gpui-base` 0.11.0 and
`gpui-component` 0.11.0 on 2026-11-28. Snippets are adapted from the
cited files and are unchecked against a compiler. The project's own
focus rules and role table belong in its design documents; this file
covers the GPUI mechanics.

## Contents

- [Focus handles](#focus-handles)
- [Tab order](#tab-order)
- [Focus styling](#focus-styling)
- [Directional focus comes from the layout model](#directional-focus-comes-from-the-layout-model)
- [Overlays and focus traps](#overlays-and-focus-traps)
- [When focus has side effects](#when-focus-has-side-effects)
- [How elements reach AccessKit](#how-elements-reach-accesskit)
- [Properties and actions](#properties-and-actions)
- [Virtualized lists](#virtualized-lists)
- [Announcements without a live-region API](#announcements-without-a-live-region-api)

## Focus handles

| Call | Notes | Source |
|---|---|---|
| `cx.focus_handle()` | new handle; store it on the view | `src/app.rs` |
| `.tab_index(isize)`, `.tab_stop(bool)` | builder methods on the handle | `src/window.rs` |
| `handle.focus(window, cx)` / `window.focus(&handle, cx)` | two-argument form only | `src/window.rs` |
| `handle.is_focused(window)` | this element has focus | `src/window.rs` |
| `handle.contains_focused(window, cx)` | this element or a descendant has focus | `src/window.rs` |
| `handle.within_focused(window, cx)` | this element is inside the focused one | `src/window.rs` |
| `window.focused(cx)`, `window.blur(cx)`, `window.disable_focus(cx)` | window-level | `src/window.rs` |
| `impl Focusable for View { fn focus_handle(&self, cx: &App) -> FocusHandle }` | lets others focus a view | `src/window.rs` |
| `cx.on_focus(&handle, window, …)`, `on_focus_in`, `on_blur`, `on_focus_out` | return a `Subscription` | `src/app/context.rs` |

A handle only does anything once an element tracks it:
`.track_focus(&handle)` in render. A handle that is not rendered in a
frame cannot be focused into the dispatch path for that frame.

## Tab order

`window.focus_next(cx)` and `focus_prev(cx)` walk tab stops ordered by
tab index, with tab groups nested (`src/tab_stop.rs`). Element builders:
`.tab_index(i)`, `.tab_stop(b)`, `.tab_group()`, `.focusable()`
(`src/elements/div.rs`). `gpui-base`'s `Root` binds `tab` and
`shift-tab` in the `Root` context to these, and keeps focus inside an
active focus trap (`gpui-base/src/root.rs`).

Making each panel's root element a `.tab_group()` keeps a panel's stops
together. Inside a text input, `tab` belongs to the input.
`gpui-pre/examples/tab_stop.rs` shows nested groups.

## Focus styling

- `.focus(|s| …)` styles whenever the element has focus.
- `.focus_visible(|s| …)` styles only when focus came from the keyboard,
  like CSS `:focus-visible`. It needs a focusable element
  (`.track_focus`) (`src/elements/div.rs`; `examples/focus_visible.rs`).

Draw the keyboard focus ring with `focus_visible`. If which panel is
focused matters to what the app does (see
[When focus has side effects](#when-focus-has-side-effects)), draw the
focused panel's frame unconditionally, so the user can always see it.

## Directional focus comes from the layout model

GPUI has no spatial focus navigation. Zed's
`PaneGroup::find_pane_in_direction` (GPL-3.0-or-later,
<https://github.com/zed-industries/zed/blob/main/crates/workspace/src/pane_group.rs>)
hit-tests pixels, so it is no model for a project whose layout lives in
data. When the project has a layout model, compute directional moves
from the model's own geometry, and keep the GPUI side a thin handler:

```rust
// Illustrative; the layout-model API is the project's. Unchecked against a compiler.
fn focus_left(&mut self, _: &FocusLeft, window: &mut Window, cx: &mut Context<Self>) {
    match self.layout.focus_move(Direction::Left) {   // pure model function
        Ok(edit) => {
            self.apply(edit, cx);                     // reconcile entities
            if let Some(view) = self.panel_view(self.layout.focused_panel()) {
                view.focus_handle(cx).focus(window, cx);
            }
        }
        Err(_) => {}                                  // no target: nothing moves
    }
}
```

Never decide the target from element bounds, and never let a GPUI focus
change that the model did not produce go unrecorded: clicking a panel is
a focus edit in the model first. Rules about docks, edges and wrapping
belong to the model, and the handler adds no fallback of its own (such
as stepping into the nearest dock or wrapping around).

## Overlays and focus traps

Palettes, switchers, dialogs and viewers usually trap focus and restore
it on close. `gpui-base` provides
`FocusTrapElement::focus_trap(id, &container_handle)` on any interactive
element, re-exported by gpui-component; `Root` keeps tab cycling inside
the active trap (`gpui-base/src/focus_trap.rs`, `src/root.rs`). Remember
the previous handle as a `WeakFocusHandle` (`handle.downgrade()`) and
refocus it on dismiss.

A which-key overlay is the exception: it never takes focus, because
pending input is dropped on a focus change.

## When focus has side effects

In some apps focus is observable to others: a chat client sends read
receipts or typing notices for the focused room, an editor marks the
focused document as viewed. Then:

- Move focus only on user action. Background updates, incoming messages
  and notifications never call `focus`.
- Whether the side effect fires is a decision over plain facts: which
  panel is focused, whether the input's handle `is_focused`, whether the
  draft is empty, whether a list is at its tail, whether the window is
  active. The view gathers those facts and carries out the answer
  through the panel's backend handle, nothing else.

## How elements reach AccessKit

AccessKit support is compiled into `gpui-pre` 0.3.14 (`accesskit` 0.24).
An element is exported only when it has a `GlobalElementId` and a role
(`src/_accessibility.rs`):

- `role(Role::…)` and every `aria_*` setter are on
  `StatefulInteractiveElement`, so call `.id(…)` first.
  `Role::GenericContainer` is filtered out and `debug_assert`s.
- The AccessKit node identity is the `GlobalElementId`, the chain of
  ancestor IDs. A changed ID is a removed node plus a new node to a
  screen reader. Derive IDs from stable keys: model node or panel IDs, a
  row's stable ID, an interned integer per row.
- Duplicate global IDs in one frame silently drop nodes in release
  builds.
- `text!("…")` derives its ID from the call site. In a loop use
  `text!(s).with_id(ix)` or `text!(id = ix, s)`
  (`src/elements/text.rs`), or wrap each row in `div().id(key)`. A
  project can ban `gpui::text!` with clippy's `disallowed_macros` in
  favour of a helper that requires an ID.
- `.accessibility_id(…)` sets the platform automation ID, which other
  processes can read. Never put a user, account or document identifier
  in it. Give every structural control one from a documented dotted
  scheme (for example `app.region.<name>`, `app.panel.<view>.<n>`,
  `app.palette.item.<action-name>`), unique per window, and treat the
  scheme as a public test contract: renaming an ID is a reviewed change.
- Every user-facing action also has an accessibility action: palette and
  menu entries as options or menu items with Click, panels with Focus,
  and `aria_keyshortcuts` with the real binding. Passwords and secret
  keys are masked inputs that publish no value.
- `Application::new_inaccessible` turns all of this off.

```rust
// Adapted from gpui-pre/examples/a11y.rs. Unchecked against a compiler.
div()
    .id(("row", row.element_key))
    .role(Role::Article)
    .aria_label(SharedString::from(format!("{}, {}, {}", row.author, row.time_text, row.plain_text)))
    .aria_position_in_set(ix + 1)
    .aria_size_of_set(loaded_count)
    .aria_selected(self.selected == Some(row.stable_id))
    .track_focus(&row.focus_handle)
    .child(render_body(row, cx))
```

## Properties and actions

Setters on `StatefulInteractiveElement` (`src/elements/div.rs`):
`aria_label`, `aria_description`, `aria_keyshortcuts`,
`aria_active_descendant`, `aria_selected`, `aria_expanded`,
`aria_toggled`, `aria_value`, `aria_numeric_value`,
`aria_numeric_value_step`, `aria_min_numeric_value`,
`aria_max_numeric_value`, `aria_placeholder`, `aria_orientation`,
`aria_level`, `aria_position_in_set`, `aria_size_of_set`,
`aria_row_index`, `aria_column_index`, `aria_row_count`,
`aria_column_count`.

- `on_a11y_action(AccessibleAction::Increment, |data, window, cx| …)`
  answers a screen reader's request. `AccessibleAction` is
  `accesskit::Action` re-exported (`src/gpui.rs`); it is unrelated to
  GPUI's `Action`. `on_click` registers `Click` automatically.
- Split dividers can be `Role::Splitter` with `aria_numeric_value` and
  `Increment`/`Decrement` handlers that issue resize edits.
- `aria_keyshortcuts` advertises a binding. Take it from
  `window.highest_precedence_binding_for_action_in(&action, &focus)`
  with the focus the action will run from, and set nothing when that is
  `None`: `keystroke_text_for` returns the action's name for an action
  no binding reaches (`src/window.rs`).
- A custom element exposes its role through `Element::a11y_role`, its
  properties through
  `write_a11y_info(&self, node: &mut accesskit::Node)`, and extra nodes
  through `a11y_synthetic_children` (`src/element.rs`,
  `src/_accessibility.rs`).

## Virtualized lists

Rows outside a list's viewport and overdraw are not rendered, so they
are not in the AccessKit tree. Give every rendered row
`aria_position_in_set` and `aria_size_of_set`; `aria_size_of_set` takes
a `usize`, so a partly loaded list reports its loaded count. Keys that
move real focus row by row (`j`/`k`, arrows) are the dependable way for
a screen-reader user to read history. How NVDA, Orca and VoiceOver
behave with this was not tested as of 2026-11-28.

## Announcements without a live-region API

Core GPUI has no live-region API (no `set_live` anywhere in `gpui-pre`
0.3.14's source), and **neither `gpui-component` 0.11.0 nor `gpui-base`
0.11.0 contains a `LiveRegion`**. gpui-kit's `main` branch has one in
`crates/component/src/live_region.rs` (Apache-2.0,
<https://github.com/longbridge/gpui-kit/blob/main/crates/component/src/live_region.rs>);
its doc comment says "GPUI elements cannot mark themselves live".

Until a pinned gpui-component release ships it, carry your own element
on the same hooks: write it independently, or vendor gpui-kit's file
with its Apache-2.0 notice and an origin comment naming the crate,
commit and path. Its shape:

```rust
// Adapted from gpui-kit main, crates/component/src/live_region.rs, whose
// Element signatures match gpui-pre 0.3.14 src/element.rs. Unchecked against a compiler.
impl Element for Announcer {
    // id() returns a stable ElementId; layout, prepaint and paint delegate to a div child.
    fn a11y_role(&self) -> Option<Role> {
        Some(Role::Status)
    }
    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        node.set_live(self.live);   // accesskit::Live::Polite or ::Assertive
        if !self.text.is_empty() {
            node.set_label(self.text.to_string());  // read on Windows and Linux
            node.set_value(self.text.to_string());  // read on macOS
        }
    }
}
```

Facts from that file to keep: platforms announce a change of text, so
repeating the same text is silent; a new element ID is announced as a
new node; an announcer with no visible text can be sized to zero. Which
events are announced, how they are coalesced and at which politeness is
a policy decision over plain data; the announcer element only writes the
text and politeness it is given, and the timer that waits out a
coalescing interval is async control flow in the view layer.
