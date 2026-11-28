---
name: gpui
description: >-
  Write or change kyubi's GPUI interface code in kyubi-ui and feature-module
  views: views and entities, elements and div styling, actions, key bindings
  and key contexts, the user keymap loader, focus and tab order, uniform_list
  and list/ListState timelines, text input and IME, themes and system
  appearance, images, AccessKit accessibility, gpui-component widgets, async
  tasks and the gpui_tokio bridge, and #[gpui::test] tests. Pins gpui-pre
  0.3.14 and gpui-component 0.11.0, whose APIs differ from the gpui 0.2.2
  docs on docs.rs. Not for non-UI crates such as kyubi-core, kyubi-matrix,
  kyubi-net, kyubi-settings or kyubi-tor: Matrix SDK code takes the matrix-sdk
  skill and Verus specs and proofs take the verus skill.
---

# GPUI in kyubi

Kyubi's interface is GPUI from the `gpui-pre` snapshot that
gpui-component pins, plus gpui-component (D2, proposed). GPUI's API
moves weekly and its prose docs lag its code, so this skill puts source
before memory. Everything here was read in the source of `gpui-pre`
0.3.14 (a snapshot of Zed commit `f126950`, per its crates.io
description), `gpui-pre-macros` 0.3.14, `gpui-pre-platform` 0.3.14,
`gpui-component` 0.11.0 and `gpui-base` 0.11.0 on 2026-11-28. Snippets
in the references are adapted from the cited files and are
**unchecked against a compiler**.

The design these rules serve is in
[ui-and-keyboard.md](../../../docs/ui-and-keyboard.md) and
[architecture.md](../../../docs/architecture.md). Decisions are the
[D-records](../../../docs/architecture.md#decision-records); open
questions are in
[open-questions.md](../../../docs/open-questions.md).

## First move: read the pinned source

Before writing or reviewing any GPUI call, find the versions the
workspace actually resolves and read their source. Never use the docs.rs
pages of the crates.io `gpui` crate (0.2.2, October 2025): it lacks
AccessKit, `ListState::set_follow_mode`, `App::set_window_appearance`
and the `gpui_platform` crate
([research/gpui.md](../../../docs/research/gpui.md) §1.1).

1. Read the versions from `Cargo.lock`:

   ```sh
   grep -A2 -E '^name = "(gpui-pre|gpui-pre-macros|gpui-pre-platform|gpui-component|gpui-base)"$' Cargo.lock
   ```

   If there is no `Cargo.lock` yet, the versions are the ones in the
   workspace `Cargo.toml`; `gpui-component`'s own manifest pins
   `gpui-pre` with `=`.

2. Locate the sources. `cargo metadata --format-version 1` gives each
   package's `manifest_path`; otherwise they are under
   `$CARGO_HOME/registry/src/index.crates.io-*/<name>-<version>/`. If
   they are not there, `cargo fetch` downloads them without building.

3. Read the file that defines the API, not only its doc comment. The
   files that matter most:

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

   `gpui-pre/examples/` has a runnable example for most topics
   (`a11y.rs`, `tab_stop.rs`, `focus_visible.rs`, `list_example.rs`,
   `uniform_list.rs`, `input.rs`, `testing.rs`).

4. When this skill and the source disagree, the source wins. Fix this
   skill in the same change.

## Kyubi's UI rules

1. **The layout tree is the source of truth (D8, accepted).** The
   workspace layout lives in `kyubi-core::layout`. A layout change is a
   core edit; `kyubi-ui` reconciles GPUI entities from the tree after it
   changes. Never keep split sizes, tab order or panel membership in a
   GPUI entity or in gpui-component's `DockArea`/`PaneTree`. Directional
   focus (`ctrl-w h/j/k/l`) is computed on the tree's integer geometry,
   never by hit-testing pixels.
2. **Decisions go in the verified core (D15, accepted).** A view
   converts GPUI values (`WindowAppearance`, keystrokes, focus) into
   plain data, calls a `kyubi-core` function, and carries out the
   answer. Which panel gets focus and which account a receipt goes from
   are D15's own examples; the theme mode for a setting and an OS
   appearance, and hint-label assignment, pass its placement test too.
   Pixel geometry, text shaping and async control flow are the
   exceptions ([verification.md](../../../docs/verification.md)).
3. **Every panel has a context.** A panel is created with its (account,
   room) or (account, space) and keeps it for life. Actions, settings
   lookups, receipts and typing resolve their account from the focused
   panel's context, never from a "current account" global (D11,
   proposed). Key-context values and element IDs never carry MXIDs, room
   IDs or `acct-id`s.
4. **Views talk to accounts only through `AccountHandle`.** No view
   holds a `matrix_sdk::Client`, a tokio handle or an SDK stream.
   Commands go out through the handle; `VectorDiff` batches and status
   values come back over channels
   ([architecture.md](../../../docs/architecture.md#runtimes-and-threads)).
   This is what lets view tests use a fake.
5. **GPUI never touches the network.** GPUI's `HttpClient` stays
   `NullHttpClient` (the default of `Application::with_platform`); never
   call `Application::with_http_client`. Media is fetched and decrypted
   by the account actor and handed to `img()` as bytes
   (`ImageSource::Image` or `Render`), never as a URL string
   ([privacy-and-security.md](../../../docs/privacy-and-security.md)).
6. **No GPL or AGPL code (D3, accepted).** Zed's `ui`, `workspace`,
   `theme`, `settings` (including `keymap_file.rs`), `editor`,
   `markdown`, `picker`, `command_palette` and `which_key` crates, and
   the theGrid, Huddle and Rivet clients, are read for ideas only. Write
   kyubi's code independently. Zed's Apache-2.0 crates (`gpui`,
   `gpui_tokio`, `sum_tree`) and gpui-component and gpui-base
   (Apache-2.0) may be vendored with their notices.
7. **One GPUI in the graph (D2, proposed).** Use the workspace alias
   `gpui = { package = "gpui-pre", version = "=<the pin>" }` and bump it
   only when gpui-component bumps. gpui-component is used only inside
   `kyubi-ui`.
8. **The mouse is optional (R2).** Every click, drag and hover
   affordance is also an action with a key binding, reachable from the
   palette. A new button or drag target ships with its action in the
   same change
   ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#mouse-gestures-and-their-keyboard-equivalents)).

## Gotchas

Each entry is the form that fails, then the form that works, then where
it was read. All paths are relative to the crate root of the pinned
version.

1. **Docs describe APIs that do not exist.**
   `gpui-pre/docs/key_dispatch.md` shows `#[gpui::action]`;
   `gpui-pre-macros` exports no such attribute. Use
   `actions!(ns, [A, B])` or
   `#[derive(Action)] #[action(namespace = ns)]` (`src/action.rs`).
2. **`KeyBinding::new` panics.** It unwraps both the keystroke parse and
   the predicate parse, and it rejects `secondary-` because it parses
   without an OS. Use it only for literal defaults written with explicit
   `ctrl`/`cmd`. User keymaps, feature fragments and anything with
   `secondary-` go through the fallible
   `KeyBinding::load(keys, action, predicate, use_key_equivalents, input, cx)`
   (`src/keymap/binding.rs`,
   `src/platform/keystroke.rs::parse_internal`).
3. **`focus` takes two arguments.** `handle.focus(cx)` does not compile;
   write `handle.focus(window, cx)` or `window.focus(&handle, cx)`
   (`src/window.rs`).
4. **`spawn` takes an async closure.**
   `cx.spawn(|this, cx| async move { … })` is the old API's shape; a
   plain closure cannot return a future that borrows its
   `&mut AsyncApp`. Write `cx.spawn(async move |this, cx| { … })`; the
   bound is `AsyncFnOnce(WeakEntity<T>, &mut AsyncApp)`
   (`src/app/context.rs`).
5. **tokio futures do not belong on GPUI's executors.** GPUI's executors
   are not tokio, so a reqwest, tokio-IO or matrix-sdk future awaited
   directly in `cx.spawn` or `background_spawn` runs outside any tokio
   runtime. Wrap it: `gpui_tokio::Tokio::spawn(cx, fut)`, which returns
   a GPUI `Task<Result<R, JoinError>>` (vendored `crates/gpui_tokio`).
6. **Dropping a `Task` cancels it.** `let _ = cx.spawn(…)` or an
   unstored task is cancelled. Store the `Task` in the view, or
   `.detach()`. For `Tokio::spawn`, dropping the GPUI task also aborts
   the tokio task.
7. **Off-screen list rows must not change height silently.** `list()`
   caches row heights. When a row's content changes, call
   `splice`/`splice_focusable`, or `remeasure_items(ix..ix + 1)`; for
   late media, see `set_item_measurement_readiness`
   (`src/elements/list.rs`, module docs).
8. **The scroll handler runs inside the `ListState` borrow.**
   `set_scroll_handler` callbacks are invoked from
   `list_state.0.borrow_mut().scroll(…)`, so calling
   `logical_scroll_top()` or any other `ListState` method in the handler
   panics with a `RefCell` borrow error. Use the `ListScrollEvent`
   fields (`visible_range`, `count`, `is_following_tail`), or `cx.defer`
   the work, as gpui-component's `MessageScrollerState::new` does
   (`src/elements/list.rs` `StateInner::scroll`;
   `gpui-component/src/message_scroller.rs`).
9. **`text!` in a closure gives every row one ID.** `.map(|m| text!(m))`
   hashes the call site, so all rows share a `GlobalElementId` and
   release builds silently drop AccessKit nodes. Write
   `text!(m).with_id(ix)`, `text!(id = ix, m)`, or wrap the row in
   `div().id(stable_key)` (`src/elements/text.rs`,
   `src/_accessibility.rs`).
10. **Only elements with an ID and a role reach AccessKit.** `role()`
    and the `aria_*` setters live on `StatefulInteractiveElement`, so
    they need `.id(…)` first; an element without a role is not exported.
    IDs must be stable across frames (`src/elements/div.rs`,
    `src/_accessibility.rs`).
11. **`accessibility_id` leaves the process.** It becomes the UIA
    `AutomationId`, `AXIdentifier` or AT-SPI ID. Never put an MXID, room
    ID or `acct-id` in it (`src/elements/div.rs`).
12. **There is no live-region API in the pin.** Core GPUI has none, and
    neither `gpui-component` 0.11.0 nor `gpui-base` 0.11.0 contains
    `LiveRegion` (it is on gpui-kit `main`). Announcements go through
    kyubi's own element built on `Element::a11y_role` and
    `write_a11y_info`; see `references/focus-and-a11y.md`.
13. **`set_window_appearance` is macOS-only.** On Windows and Linux it
    is a no-op, and on macOS a forced value stops windows tracking the
    system until `None` is passed (`src/app.rs`).
14. **Read the appearance from the window.** Use `window.appearance()`,
    not `cx.window_appearance()`; the app-level value is wrong on Linux
    (gpui-kit issue #104, cited in
    `gpui-component/src/theme/mod.rs::sync_system_appearance`).
15. **gpui-component's `Theme` does not follow the OS.** `ThemeMode` has
    only `Light` and `Dark`, `theme::init` starts in `Light`, and
    neither gpui-component nor gpui-base subscribes to appearance
    changes. In `system` mode, subscribe with
    `cx.observe_window_appearance(window, …)` in every window and call
    `Theme::sync_system_appearance(Some(window), cx)`.
16. **The multi-stroke timeout is a fixed 1 s.** `PENDING_INPUT_TIMEOUT`
    is `pub(crate)` in `src/window.rs`. It is armed only in some cases;
    design the keymap around it as
    [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#multi-stroke-sequences-and-the-1-s-timeout)
    describes.
17. **Bubble-phase action handlers stop propagation.** A handler
    registered with `on_action` consumes the action. Call
    `cx.propagate()` to let an outer handler see it
    (`src/app.rs::propagate`, `src/window.rs` dispatch).
18. **A bad key-context string fails quietly.** `.key_context("…")` logs
    a parse error and drops the context; it does not panic. Test that
    bindings fire (`src/elements/div.rs::key_context`).
19. **The test dispatcher does not drive tokio.** `run_until_parked`
    neither runs nor waits for tokio tasks, and awaiting a future that
    waits on anything outside GPUI (a tokio `JoinHandle`, another
    thread) panics unless `cx.executor().allow_parking()` is called
    (`examples/testing.rs`). Give views a fake `AccountHandle` instead.
20. **`simulate_appearance_change` is not reachable from kyubi.** It is
    a method on the test platform's `TestWindow`, which `gpui-pre`
    re-exports only `pub(crate)`, and `TestAppContext::test_window` is
    `pub(crate)`. Test appearance-following through a seam; see
    `references/testing.md`.
21. **`ImageSource::Image` ignores `image_cache`.** It always goes
    through the app's asset cache (`img.rs::ImageSource::use_data`); an
    `Image`'s ID is a hash of its bytes. Release decrypted media with
    `Image::remove_asset(cx)` or render from an `Arc<RenderImage>` kyubi
    owns and drop it with `App::drop_image`. A `&str`/`String` passed to
    `img()` becomes `Resource::Uri` if it parses as a URL, otherwise an
    embedded asset path.
22. **Two different `ListState`s.** `gpui::ListState` is the
    variable-height list state; `gpui_component::list::ListState<D>` is
    the delegate-driven widget. Import with the full path when both are
    in scope.
23. **GPUI's macros emit literal `gpui::` paths.** `derive(Action)`,
    `actions!` and `#[gpui::test]` expand to `gpui::Action`,
    `gpui::private::serde_json`, and so on, so the calling crate needs
    `gpui` resolvable by that name. If the calling crate depends on the
    `gpui-kit` umbrella, the macros rewrite those paths to `gpui_kit::`
    (`gpui-pre-macros/src/gpui_pre_facade_paths.rs`). Do not add
    `gpui-kit` as a dependency.
24. **Two `gpui` crates means two `App` types.** A git `gpui`,
    `gpui-unofficial` or a second `gpui-pre` version beside the pinned
    one compiles into separate `Entity`, `App` and `Window` types that
    do not unify. `cargo tree -d` must not list `gpui-pre`, and no git
    `gpui` may appear in `Cargo.lock`.
25. **Test helpers need `test-support`.** `TestAppContext` and
    `VisualTestContext` exist only with `gpui`'s `test-support` feature,
    so the dev-dependency is
    `gpui = { workspace = true, features = ["test-support"] }`
    (`src/app.rs`).

## References

Load the one that matches the work before writing code:

- Read
  [references/elements-and-views.md](references/elements-and-views.md)
  when creating a view or entity, implementing `Render`, styling with
  `div`, building a room list or member list with `uniform_list`,
  building or changing the timeline with `list`/`ListState`, or
  rendering an image.
- Read
  [references/actions-and-keymaps.md](references/actions-and-keymaps.md)
  when defining an action, adding a key binding or key context, writing
  a predicate, touching the keymap loader or its schema, or building the
  which-key overlay or command palette.
- Read [references/focus-and-a11y.md](references/focus-and-a11y.md) when
  handling focus, tab order, focus styling, directional panel focus,
  AccessKit roles and properties, or screen-reader announcements.
- Read [references/async-and-tokio.md](references/async-and-tokio.md)
  when spawning any task, crossing into tokio, draining an account
  stream, or applying `VectorDiff`s.
- Read [references/testing.md](references/testing.md) when writing or
  fixing a `#[gpui::test]`, simulating keys or actions, testing
  appearance, or building the `AccountHandle` fake.
- Read [references/gpui-component.md](references/gpui-component.md) when
  using any gpui-component or gpui-base widget (`Root`, `Input`,
  `Textarea`, `List`, `Kbd`, `Command`, `TabBar`, `TitleBar`, `Theme`),
  or when upgrading the pin.
