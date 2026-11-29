# Testing GPUI code

`#[gpui::test]`, `TestAppContext`, `VisualTestContext`, keystroke and
action simulation, the deterministic clock, appearance tests, and the
`AccountHandle` fake, and the hooks the automation endpoint reads (and
`kyubi-ctl` prints). Read in `gpui-pre` 0.3.14
(`src/app/test_context.rs`, `examples/testing.rs`,
`gpui-pre-macros/src/gpui_macros.rs`), `gpui-component` 0.11.0 and
`gpui-base` 0.11.0. Snippets are adapted from the cited files and are
unchecked against a compiler. Kyubi's test plan is **proposed** in
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#testing).

## Contents

- [Setup](#setup)
- [The test attribute](#the-test-attribute)
- [Contexts](#contexts)
- [Driving a window](#driving-a-window)
- [Time and the deterministic dispatcher](#time-and-the-deterministic-dispatcher)
- [The AccountHandle fake](#the-accounthandle-fake)
- [Testing appearance following](#testing-appearance-following)
- [Accessibility assertions](#accessibility-assertions)
- [Snapshots and actions for automation](#snapshots-and-actions-for-automation)

## Setup

`TestAppContext` and `VisualTestContext` exist only with `gpui`'s
`test-support` feature (`src/app.rs`); gpui-component has its own
`test-support` feature that enables gpui's and gpui-base's:

```toml
[dev-dependencies]
gpui = { workspace = true, features = ["test-support"] }
gpui-component = { workspace = true, features = ["test-support"] }
```

A test that renders gpui-component widgets calls `gpui_component::init`
first and wraps the root view in `Root`, as gpui-component's own tests
do (`gpui-component/src/setting/tests.rs`).

## The test attribute

`#[gpui::test]` wraps a sync or async function and supplies one or more
`&mut TestAppContext` arguments and optionally a `StdRng`
(`gpui-pre-macros/src/gpui_macros.rs`, doc comment on `test`):

| Form | Runs |
|---|---|
| `#[gpui::test]` | once, seed 0 or `$SEED` |
| `#[gpui::test(seed = 10)]` | once with seed 10 |
| `#[gpui::test(seeds(10, 20))]` | once per seed |
| `#[gpui::test(iterations = 5)]` | seeds `0..5`; `$ITERATIONS` overrides |
| `#[gpui::test(retries = 3)]` | up to four attempts |
| `#[gpui::test(on_failure = "path::to::fn")]` | calls the function after a failure |

Several `&mut TestAppContext` parameters give several apps on one
dispatcher, interleaved by the seed (`examples/testing.rs`,
`test_random_interleaving`).

## Contexts

| Call | Gives | Source |
|---|---|---|
| `cx.new(\|cx\| T::new(cx))` | an entity outside any window | `src/app/test_context.rs` |
| `entity.update(cx, \|t, cx\| …)`, `entity.read_with(cx, \|t, cx\| …)` | access; `TestAppContext` has no `read(cx)` | `src/app/entity_map.rs` |
| `cx.add_window_view(\|window, cx\| V)` | `(Entity<V>, &mut VisualTestContext)`; shadow `cx` with it | `src/app/test_context.rs` |
| `cx.add_window(\|window, cx\| V)` | `WindowHandle<V>` | `src/app/test_context.rs` |
| `cx.add_empty_window()` | `&mut VisualTestContext` | `src/app/test_context.rs` |
| `VisualTestContext::from_window(handle.into(), cx)` | a window context for an existing window | `src/app/test_context.rs` |

`VisualTestContext` runs on the mocked test platform on every OS. The
separate `VisualTestAppContext` (`src/app/visual_test_context.rs`)
renders for real and is macOS-only.

## Driving a window

On a `VisualTestContext` (`src/app/test_context.rs`):

- `simulate_keystrokes("ctrl-w v ctrl-w l")`: space-separated, parsed
  with the test platform's OS, so `secondary-` resolves; runs until
  parked afterwards.
- `simulate_input("hello")`: types text into the focused input.
- `dispatch_action(action)`, or
  `focus_handle.dispatch_action(&action, window, cx)` inside
  `cx.update(|window, cx| …)` to dispatch from a specific element.
- `simulate_click`, `simulate_mouse_move`, `simulate_mouse_down`/`up`,
  `simulate_modifiers_change`, `simulate_resize`, `simulate_event`.
- `debug_bounds("selector")` finds an element marked
  `.debug_selector(…)`.

```rust
// Adapted from gpui-pre/examples/testing.rs and gpui-component/src/setting/tests.rs.
// Unchecked against a compiler.
#[gpui::test]
fn ctrl_w_v_splits_and_moves_focus(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        kyubi_ui::keymap::load_defaults(cx);          // illustrative
    });
    let accounts = FakeAccounts::new([fake_account("acct-a")]);
    let mut workspace = None;
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let ws = cx.new(|cx| Workspace::new_for_test(accounts.clone(), window, cx));
        workspace = Some(ws.clone());
        gpui_component::Root::new(ws, window, cx)
    });
    let workspace = workspace.unwrap();
    cx.simulate_keystrokes("ctrl-w v ctrl-w l");
    // assert on kyubi-core's tree and the focused PanelId, not on pixels
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.layout().panel_count(), 2);
        assert_eq!(ws.layout().focused_panel(), ws.layout().panels()[1]);
    });
}
```

Assert on kyubi's own state (the core tree, the focused `PanelId`,
commands the fake recorded), not on rendered pixels. The decisions
themselves (which panel is to the left, which which-key entries show,
which labels hint mode assigns) are proved in `kyubi-core` (D15). A view
test checks the wiring: that the keystroke reached the core and the view
carried out its answer. If a view test is the only thing checking a
decision, the decision is in the wrong crate.

## Time and the deterministic dispatcher

- Spawned GPUI tasks do not run until the test yields:
  `cx.run_until_parked()` runs everything runnable.
  `simulate_keystrokes` and `simulate_input` do this themselves
  (`examples/testing.rs`, `test_async_operations`).
- Timers advance only with `cx.executor().advance_clock(duration)`
  (`src/executor.rs`). To test the 1 s multi-stroke timeout, send the
  first stroke, `advance_clock(Duration::from_millis(1001))`,
  `run_until_parked()`, then assert the pending input was flushed.
- **tokio does not run here.** Work on a tokio runtime is invisible to
  `run_until_parked`, and awaiting a future that waits on something
  outside GPUI (another thread, a socket, a tokio `JoinHandle`) panics.
  `cx.executor().allow_parking()` disables that check
  (`examples/testing.rs`, `test_allow_parking`), but a view test that
  needs it is reaching past `AccountHandle`. Test `kyubi-matrix` under
  `#[tokio::test]` against a mock homeserver instead
  ([architecture.md](../../../../docs/architecture.md#runtimes-and-threads)).

## The AccountHandle fake

**Proposed** in ui-and-keyboard.md: a `FakeAccount` implements
`AccountHandle` with scripted streams and records every command.
`AccountHandle`'s methods are not defined yet, so the shape below is
**illustrative**.

- Back each stream with a `futures::channel::mpsc` channel. The test
  holds the sender, the view's drain task holds the receiver, and both
  run on GPUI's dispatcher.
- Push a batch, then `cx.run_until_parked()`, then assert on the view.
- Record commands in an `Rc<RefCell<Vec<Command>>>` or `Arc<Mutex<…>>`
  the test can read.
- Build `TimelineRow` values directly. matrix-sdk-ui's
  `TimelineItem::new` is `pub(crate)`, which is why rows are kyubi's own
  type.

```rust
// Illustrative. Unchecked against a compiler.
let (fake, script) = FakeAccount::new("acct-a");
// ... open a timeline panel for (acct-a, room) ...
script.timeline_tx.unbounded_send(vec![VectorDiff::Append { values: rows(3) }]).unwrap();
cx.run_until_parked();
script.timeline_tx.unbounded_send(vec![VectorDiff::Set { index: 1, value: edited_row() }]).unwrap();
cx.run_until_parked();
// the selected row kept focus; only the focused panel's account got a receipt command
assert_eq!(fake.commands().iter().filter(|c| c.is_receipt()).count(), 1);
```

Tests worth having from the design: a `Set` keeps the selected row's
focus; a `Reset` re-selects by stable ID; with two fake accounts only
the focused panel's account receives typing and receipt commands (D11).

## Testing appearance following

`TestWindow::simulate_appearance_change` exists, but kyubi cannot call
it: the test platform's `TestWindow` is re-exported only `pub(crate)`
(`src/platform/test.rs`, `src/platform.rs`), and
`TestAppContext::test_window` is `pub(crate)`
(`src/app/test_context.rs`). Zed's own test
`test_appearance_change_runs_after_app_update` in `src/window.rs` uses
it from inside the crate.

**Proposed seam:**

1. A function in `kyubi-core::appearance` decides the mode over plain
   enums (D15, accepted;
   [verification.md](../../../../docs/verification.md#12-appearance-resolution)):
   setting `system | light | dark` and OS appearance `light | dark` in,
   mode out. Verus proves its property; the view test below does not
   re-test the decision, only that the workspace applies it. `kyubi-ui`
   converts GPUI's `WindowAppearance` (`Light`, `VibrantLight`, `Dark`,
   `VibrantDark`) into the core's enum at the boundary, mapping the
   vibrant variants as gpui-component's
   `From<WindowAppearance> for ThemeMode` does
   (`gpui-component/src/theme/mod.rs`).
2. The workspace method `on_os_appearance(os, window, cx)` converts
   `os`, calls the core and applies the mode with `Theme::change`
   ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#following-the-os)).
   The `observe_window_appearance` callback only calls it with
   `window.appearance()`. A `#[gpui::test]` calls the method directly
   with `WindowAppearance::Dark` and asserts `Theme::global(cx).mode`,
   for `system` (follows) and `light` (ignores).
3. The one line of glue between the callback and the method stays
   untested in CI
   ([Q58](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).

## Accessibility assertions

- Render each view and assert that every element with a role has a
  unique `GlobalElementId` in the frame (proposed in
  ui-and-keyboard.md).
- `gpui-base` 0.11.0 has `test_support`, "opt-in headless observation
  built exclusively on public GPUI APIs": `snapshots(window)`,
  `find(window, scope, id)`, `texts(window)`, with `ElementSnapshot`
  exposing role, label, value, selected, expanded, focused and bounds.
  Elements opt in with `.test_support()`
  (`gpui-base/src/test_support.rs`, behind gpui-base's `test-support`
  feature). Whether it suits kyubi's accessibility assertions under
  `gpui-pre` is
  [Q75](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).
  Only `kyubi-ui` depends on gpui-base (D2), so only its tests could use
  it.
- Screen-reader behaviour is tested by hand
  ([Q11](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).

## Snapshots and actions for automation

**Proposed** in
[testing-and-automation.md](../../../../docs/testing-and-automation.md#the-semantic-snapshot),
under D19's rules as
[D25](../../../../docs/architecture.md#decision-records) keeps them. An
agent drives the running app from the shell with `kyubi-ctl` (`actions`,
`do`, `keys`, `snapshot`, `wait idle`), which goes through GPUI's action
registry and reads text kyubi builds from its own state, so the same
hooks serve view tests.

- **The `Snapshot` trait** lives in `kyubi-feature-api`, because feature
  crates cannot depend on `kyubi-ui`. Each panel's view model implements
  it and returns nodes `{ref, role, name, value?, states[], children}`.
  The workspace walks the core's regions and trees and asks each panel.
  The trait, the state revision (in `kyubi-ui`) and the busy counter (in
  `kyubi-ui` and `kyubi-matrix`) exist in every build, not only behind
  the `automation` feature; `kyubi-automation` only reads and serves
  them.
- **Golden snapshots run headless.** The same snapshot code runs inside
  `TestAppContext`, so a view test asserts on the snapshot text
  (Playwright's ARIA snapshot form, `- role "name" [attr]`) instead of
  pixels.
- **No identifiers in snapshots.** Snapshot text leaves the process and
  may reach an agent's model provider. Panels report the same interned
  keys and aliases as their element IDs, and the endpoint redacts text
  by default (D16).
- **Every behaviour is an action.** A test lists the action registry and
  checks that every action is documented and buildable (D19, kept by
  D25). A behaviour reachable only by mouse, or only through a handler
  with no action, fails review.
- **`accessibility_id`s are a contract.** The in-process accessibility
  contract test checks, per view, that every structural control has an
  ID, a role, an `aria_label` and its `accessibility_id`
  ([focus-and-a11y.md](focus-and-a11y.md)).
