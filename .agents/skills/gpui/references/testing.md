# Testing GPUI code

`#[gpui::test]`, `TestAppContext`, `VisualTestContext`, keystroke and
action simulation, the deterministic clock, appearance tests, a backend
fake, accessibility assertions, and semantic snapshots for automation.
Read on 2026-11-28 in `gpui-pre` 0.3.14 (`src/app/test_context.rs`,
`examples/testing.rs`, `gpui-pre-macros/src/gpui_macros.rs`),
`gpui-component` 0.11.0 and `gpui-base` 0.11.0. Snippets are adapted
from the cited files and are unchecked against a compiler.

## Contents

- [Setup](#setup)
- [The test attribute](#the-test-attribute)
- [Contexts](#contexts)
- [Driving a window](#driving-a-window)
- [Time and the deterministic dispatcher](#time-and-the-deterministic-dispatcher)
- [A backend fake](#a-backend-fake)
- [Testing appearance following](#testing-appearance-following)
- [Accessibility assertions](#accessibility-assertions)
- [Semantic snapshots and the action registry](#semantic-snapshots-and-the-action-registry)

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
        my_ui::keymap::load_defaults(cx);             // illustrative
    });
    let backend = FakeBackend::new();
    let mut workspace = None;
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let ws = cx.new(|cx| Workspace::new_for_test(backend.clone(), window, cx));
        workspace = Some(ws.clone());
        gpui_component::Root::new(ws, window, cx)
    });
    let workspace = workspace.unwrap();
    cx.simulate_keystrokes("ctrl-w v ctrl-w l");
    // assert on the layout model and the focused panel, not on pixels
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.layout().panel_count(), 2);
        assert_eq!(ws.layout().focused_panel(), ws.layout().panels()[1]);
    });
}
```

Assert on application state (the layout model, the focused panel,
commands the fake recorded), not on rendered pixels. When decisions live
in plain functions, those are tested (or proved) on their own; a view
test checks the wiring: that the keystroke reached the decision and the
view carried out its answer. If a view test is the only thing checking a
decision, the decision is in the wrong place.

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
  needs it is reaching past the backend handle. Test the tokio-side
  backend under `#[tokio::test]` against a mock server instead.

## A backend fake

When views reach the backend only through a handle, a fake implements
the same handle with scripted streams and records every command. The
shape below is **illustrative**.

- Back each stream with a `futures::channel::mpsc` channel. The test
  holds the sender, the view's drain task holds the receiver, and both
  run on GPUI's dispatcher.
- Push a batch, then `cx.run_until_parked()`, then assert on the view.
- Record commands in an `Rc<RefCell<Vec<Command>>>` or `Arc<Mutex<…>>`
  the test can read.
- Build the app's own row values directly; SDK item types with private
  constructors cannot be built in tests.

```rust
// Illustrative. Unchecked against a compiler.
let (fake, script) = FakeBackend::new();
// ... open a list panel served by the fake ...
script.feed_tx.unbounded_send(vec![VectorDiff::Append { values: rows(3) }]).unwrap();
cx.run_until_parked();
script.feed_tx.unbounded_send(vec![VectorDiff::Set { index: 1, value: edited_row() }]).unwrap();
cx.run_until_parked();
// the selected row kept focus; exactly one side-effect command went out
assert_eq!(fake.commands().iter().filter(|c| c.is_read_marker()).count(), 1);
```

Tests worth having for a diff-fed list: a `Set` keeps the selected row's
focus; a `Reset` re-selects by stable ID; with two fake backends behind
two panels, only the focused panel's backend receives focus-dependent
commands.

## Testing appearance following

`TestWindow::simulate_appearance_change` exists, but code outside GPUI
cannot call it: the test platform's `TestWindow` is re-exported only
`pub(crate)` (`src/platform/test.rs`, `src/platform.rs`), and
`TestAppContext::test_window` is `pub(crate)`
(`src/app/test_context.rs`). Zed's own test
`test_appearance_change_runs_after_app_update` in `src/window.rs` uses
it from inside the crate.

A seam that works:

1. A plain function decides the mode over plain enums: the user's
   setting (`system | light | dark`) and the OS appearance
   (`light | dark`) in, mode out. Test it on its own. The view layer
   converts GPUI's `WindowAppearance` (`Light`, `VibrantLight`, `Dark`,
   `VibrantDark`) into that enum at the boundary, mapping the vibrant
   variants as gpui-component's `From<WindowAppearance> for ThemeMode`
   does (`gpui-component/src/theme/mod.rs`).
2. A workspace method `on_os_appearance(os, window, cx)` converts `os`,
   calls the function and applies the mode with `Theme::change`. The
   `observe_window_appearance` callback only calls it with
   `window.appearance()`. A `#[gpui::test]` calls the method directly
   with `WindowAppearance::Dark` and asserts `Theme::global(cx).mode`,
   for `system` (follows) and `light` (ignores).
3. The one line of glue between the callback and the method stays
   untested in CI.

## Accessibility assertions

- Render each view and assert that every element with a role has a
  unique `GlobalElementId` in the frame, since duplicates silently drop
  nodes in release builds.
- `gpui-base` 0.11.0 has `test_support`, "opt-in headless observation
  built exclusively on public GPUI APIs": `snapshots(window)`,
  `find(window, scope, id)`, `texts(window)`, with `ElementSnapshot`
  exposing role, label, value, selected, expanded, focused and bounds.
  Elements opt in with `.test_support()`
  (`gpui-base/src/test_support.rs`, behind gpui-base's `test-support`
  feature). Whether it suits accessibility assertions under `gpui-pre`
  was not tested as of 2026-11-28. Only a crate that depends on
  gpui-base can use it.
- Screen-reader behaviour is tested by hand.

## Semantic snapshots and the action registry

Apps that are driven by agents or scripts benefit from hooks that serve
view tests and automation alike:

- **A semantic snapshot.** Each panel's view model returns a tree of
  nodes such as `{ref, role, name, value?, states[], children}` built
  from the app's own state, not from pixels. Define the trait in a crate
  that plugin crates can depend on, and let the workspace walk its
  layout model and ask each panel. The same code runs inside
  `TestAppContext`, so golden tests assert on snapshot text (for example
  Playwright's ARIA snapshot form, `- role "name" [attr]`) instead of
  pixels.
- **No identifiers in snapshots.** Snapshot text can leave the process
  (to an automation client and from there to a model provider). Report
  the same interned keys as the element IDs, and redact user text by
  default.
- **Every behaviour is an action.** A test lists the action registry
  (`cx.all_action_names()`, `cx.action_documentation()`) and checks that
  every action is documented and buildable with `cx.build_action`. A
  behaviour reachable only by mouse, or only through a handler with no
  action, fails review.
- **`accessibility_id`s are a contract.** An in-process test checks, per
  view, that every structural control has an ID, a role, an `aria_label`
  and its `accessibility_id`
  ([focus-and-a11y.md](focus-and-a11y.md#how-elements-reach-accesskit)).
