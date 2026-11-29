# Focus and accessibility

Focus handles, tab order, focus styling, directional focus through
kyubi's layout tree, AccessKit roles and properties, and announcements.
Read in `gpui-pre` 0.3.14, `gpui-base` 0.11.0 and `gpui-component`
0.11.0. Snippets are adapted from the cited files and are unchecked
against a compiler. Kyubi's focus rules and role table are **proposed**
in [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#focus-rules)
and
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#accessibility);
this file covers the GPUI mechanics.

## Contents

- [Focus handles](#focus-handles)
- [Tab order](#tab-order)
- [Focus styling](#focus-styling)
- [Directional focus comes from the layout tree](#directional-focus-comes-from-the-layout-tree)
- [Overlays and focus traps](#overlays-and-focus-traps)
- [Focus is a privacy-relevant act](#focus-is-a-privacy-relevant-act)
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

Kyubi (**proposed**): each panel's root element is a `.tab_group()` so a
panel's stops stay together; inside a text input `tab` belongs to the
input. `gpui-pre/examples/tab_stop.rs` shows nested groups.

## Focus styling

- `.focus(|s| …)` styles whenever the element has focus.
- `.focus_visible(|s| …)` styles only when focus came from the keyboard,
  like CSS `:focus-visible`. It needs a focusable element
  (`.track_focus`) (`src/elements/div.rs`; `examples/focus_visible.rs`).

Kyubi draws its keyboard focus ring with `focus_visible`, and draws the
focused tab group's frame and active tab bar unconditionally, because
the focused panel's account is the one receipts and typing notices may
go from (D11, proposed, ui-and-keyboard.md). The user must always be
able to see it.

## Directional focus comes from the layout tree

GPUI has no spatial focus navigation. Zed's
`PaneGroup::find_pane_in_direction` hit-tests pixels, so it is no model
even though D21 would allow adapting it. Kyubi's rule
(**D8, accepted**): directional moves are computed by
`kyubi-core::layout`'s verified `focus_move` on the tree's integer
geometry. The GPUI side is a thin handler:

```rust
// Illustrative; the core API names follow D8 and ui-and-keyboard.md. Unchecked.
fn focus_left(&mut self, _: &FocusLeft, window: &mut Window, cx: &mut Context<Self>) {
    match self.layout.focus_move(Direction::Left) {   // kyubi-core, pure
        Ok(edit) => {
            self.apply(edit, cx);                     // reconcile, bump version
            if let Some(view) = self.panel_view(self.layout.focused_panel()) {
                view.focus_handle(cx).focus(window, cx);
            }
        }
        Err(_) => {}                                  // the core found no target: nothing moves
    }
}
```

Never decide the target from element bounds, and never let a GPUI focus
change that the tree did not produce go unrecorded: clicking a panel is
a `focus` edit in the core first.

Under D17 (accepted) the workspace has several regions, the centre and
three docks, each with its own tree
([glossary](../../../../docs/architecture.md#glossary)). `self.layout`
above stands for the core's whole `Workspace` value. Under D17 as
revised, a focus move across the centre never stops in a dock, but a
move off the centre's edge may step into the dock on that side, and a
move off a dock's inner edge leads back to the centre. Hidden docks and
docks with no tree are not entered, and there is no wrap. A dock is
otherwise reached by its own keys. The edge step (the core's
`edge_step`) and the setting `keyboard.focus_enters_docks` that turns it
off are **proposed**
([Regions](../../../../docs/ui-and-keyboard.md#regions),
[Directional focus](../../../../docs/ui-and-keyboard.md#directional-focus)).
All of it is the core's answer: the handler carries out whatever edit
`focus_move` returns, and adds no fallback of its own, such as stepping
into the nearest dock or wrapping around.

## Overlays and focus traps

The palette, switcher, hint mode, dialogs and the media viewer trap
focus and restore it on close (proposed). `gpui-base` provides
`FocusTrapElement::focus_trap(id, &container_handle)` on any interactive
element, re-exported by gpui-component; `Root` keeps tab cycling inside
the active trap (`gpui-base/src/focus_trap.rs`, `src/root.rs`). Remember
the previous handle as a `WeakFocusHandle` (`handle.downgrade()`) and
refocus it on dismiss.

The which-key overlay is the exception: it never takes focus, because
pending input is dropped on a focus change.

## Focus is a privacy-relevant act

Receipts and typing notices go only from the focused panel's account
(D11, proposed). So:

- Focus moves only on user action. Sync, incoming messages and
  notifications never call `focus`.
- Whether a receipt or typing notice is sent, and from which account, is
  a `kyubi-core` decision (D15;
  [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#focus-rules)).
  The view supplies the facts as plain data: which panel is focused,
  whether the composer's handle `is_focused`, whether the draft is
  empty, whether the timeline is at its tail, and whether the window is
  active. It sends what the core allows through the panel's
  `AccountHandle`, and nothing else.

## How elements reach AccessKit

AccessKit support is compiled into `gpui-pre` 0.3.14 (`accesskit` 0.24).
An element is exported only when it has a `GlobalElementId` and a role
(`src/_accessibility.rs`):

- `role(Role::…)` and every `aria_*` setter are on
  `StatefulInteractiveElement`, so call `.id(…)` first.
  `Role::GenericContainer` is filtered out and `debug_assert`s.
- The AccessKit node identity is the `GlobalElementId`, the chain of
  ancestor IDs. A changed ID is a removed node plus a new node to a
  screen reader. Derive IDs from stable keys: `NodeId`/`PanelId`, the
  `TimelineRow` stable ID, an interned integer per (account, room) row.
- Duplicate global IDs in one frame silently drop nodes in release
  builds.
- `text!("…")` derives its ID from the call site. In a loop use
  `text!(s).with_id(ix)` or `text!(id = ix, s)`
  (`src/elements/text.rs`), or wrap each row in `div().id(key)`.
  ui-and-keyboard.md proposes banning `gpui::text!` with clippy's
  `disallowed_macros` in favour of a helper that requires an ID.
- `.accessibility_id(…)` sets the platform automation ID, which other
  processes can read. Never put an MXID, room ID or `acct-id` in it.
  Every structural control gets one from the dotted scheme proposed in
  [testing-and-automation.md](../../../../docs/testing-and-automation.md#what-kyubis-ui-must-do-for-automation)
  (D19, kept by D25; `kyubi-ctl a11y` drives the tree by these IDs):
  `kyubi.region.centre`, `kyubi.dock.left`, `kyubi.dock.right`,
  `kyubi.dock.bottom`, `kyubi.group.<i>.<g>` (a tab group's `NodeId`
  index and generation), `kyubi.panel.<view>.<p>` (`<p>` the raw
  `PanelId`, as in `kyubi.panel.timeline.<p>`), the panel's composer as
  `kyubi.panel.<view>.<p>.composer`, and
  `kyubi.palette.item.<action-name>`, with `.<j>` appended for the `j`th
  preset entry of an action that has several.
  [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#accessibility)
  owns the scheme. IDs are unique per window and are a public test
  contract, so renaming one is a reviewed change. Rows and entries use
  the interned per-process keys, never a Matrix identifier.
- Every user-facing action also has an accessibility action: palette and
  menu entries as options or menu items with Click, panels with Focus,
  and `aria_keyshortcuts` with the real binding. Passwords and recovery
  keys are masked inputs that publish no value.
- `Application::new_inaccessible` turns all of this off. Kyubi does not
  use it.

```rust
// Adapted from gpui-pre/examples/a11y.rs. Unchecked against a compiler.
div()
    .id(("event", row.element_key))
    .role(Role::Article)
    .aria_label(SharedString::from(format!("{}, {}, {}", row.sender_name, row.time_text, row.plain_text)))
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
- Split dividers are `Role::Splitter` with `aria_numeric_value` and
  `Increment`/`Decrement` handlers that issue `resize` edits (proposed).
- `aria_keyshortcuts(window.keystroke_text_for(&action, cx))` advertises
  a binding.
- A custom element exposes its role through `Element::a11y_role`, its
  properties through
  `write_a11y_info(&self, node: &mut accesskit::Node)`, and extra nodes
  through `a11y_synthetic_children` (`src/element.rs`,
  `src/_accessibility.rs`).

## Virtualized lists

Rows outside a list's viewport and overdraw are not rendered, so they
are not in the AccessKit tree. Give every rendered row
`aria_position_in_set` and `aria_size_of_set`; `aria_size_of_set` takes
a `usize`, so a partly loaded timeline reports its loaded count.
`j`/`k`, which move real focus, are kyubi's supported way to read
history. How NVDA, Orca and VoiceOver behave with this is
[Q11](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).

## Announcements without a live-region API

Core GPUI has no live-region API (no `set_live` anywhere in `gpui-pre`
0.3.14's source), and **neither `gpui-component` 0.11.0 nor `gpui-base`
0.11.0 contains a `LiveRegion`**. gpui-kit's `main` branch has one in
`crates/component/src/live_region.rs` (Apache-2.0); its doc comment says
"GPUI elements cannot mark themselves live".

**Proposed:** until a pinned gpui-component release ships it
([Q66](../../../../docs/open-questions.md#waiting-on-upstream)),
`kyubi-ui` carries its own element on the same hooks. Either write it
independently or vendor gpui-kit's file (Apache-2.0) with its notice and
an origin comment naming the crate, commit and path (D21). Its shape:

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
new node; an announcer with no visible text can be sized to zero.
Kyubi's announcement policy (focused room only, coalesced, at most every
2 s; send failures and Tor loss assertive; typing not announced) is
proposed in
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#accessibility).
Which events are announced, how they are coalesced and at which
politeness is a `kyubi-core` decision over the focused panel's events
and the clock (D15). The announcer element only writes the text and
politeness the core returns; the timer that waits out the interval is
async control flow and stays in `kyubi-ui`.
