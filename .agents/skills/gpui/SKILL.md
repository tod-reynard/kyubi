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

1. **The workspace is core data (D8, D17, accepted).** A workspace's
   regions (the free centre and the left, right and bottom docks), the
   layout tree in each, the panels in them and the links between panels
   live in `kyubi-core`. A layout change is a core edit; `kyubi-ui`
   reconciles GPUI entities from the core's state after it changes.
   Never keep split sizes, tab order, panel membership, dock state or
   links in a GPUI entity or in gpui-component's `DockArea`/`PaneTree`.
   Directional focus (`ctrl-w h/j/k/l`) is computed on the trees'
   integer geometry, never by hit-testing pixels, and stays inside the
   focused region. Views never decide where opened content goes or how a
   dock behaves. These are the core's answers
   ([D17](../../../docs/architecture.md#decision-records); the rules are
   in ui-and-keyboard.md's
   [Regions](../../../docs/ui-and-keyboard.md#regions),
   [Navigation panels and links](../../../docs/ui-and-keyboard.md#navigation-panels-and-links)
   and
   [Where an open lands](../../../docs/ui-and-keyboard.md#where-an-open-lands)).
   That the core decides each of these is accepted; many of the specific
   rules, such as auto-hide, which docks yield and the thread place, are
   proposed there:
   - the tab group an open lands in: the navigation panel's target link,
     or by default the most recently focused tab group in the centre,
     and never a dock unless a link points there;
   - whether an open focuses a panel already showing that context,
     replaces a preview panel, or adds a panel, and where a thread opens
     beside its timeline;
   - which panels a filter link filters, and with what;
   - a dock's size in text units, whether it is shown, hidden or
     auto-hidden, which docks yield when the window is too narrow, and
     which centre-wide operations (equalize, rotate, close-others, focus
     moves across the centre) skip it;
   - collapsing, zoom, and moving a panel between regions or windows.

   A view renders the regions, panels and link chips the core returns,
   and turns a key or click into a core edit. Converting a dock's text
   units to pixels, and the window's pixel size to whole text units, is
   rendering geometry and stays in `kyubi-ui`.

2. **Views decide nothing (D15, accepted).** Anything that can be
   computed over plain data once its inputs are converted is a
   `kyubi-core` function, inside `verus!`, with `ensures` clauses. A
   view reads GPUI values (`WindowAppearance`, keystrokes, bindings,
   focus, rounded bounds), converts them to plain data, calls the core
   and renders or carries out the answer. What stays in `kyubi-ui` is
   GPUI calls and rendering plus the exception classes in
   [verification.md](../../../docs/verification.md#exception-classes):
   floating-point pixel geometry, text shaping, Unicode tables and other
   work delegated to a library, async control flow, and parsing and
   serializing formats. A helper written in `kyubi-ui` because it is
   quicker there is a defect. The full table of UI decisions, with the
   inputs the view converts, is in
   [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#what-kyubi-core-decides);
   the rule is decided, each placement in it is proposed. Among them:
   - the directional focus target and every other layout edit, including
     where an opened context lands (rule 1);
   - which-key entries: which pending bindings are shown, their grouping
     and labels, and whether the show delay has passed;
   - hint labels: assignment, narrowing, completion and cancel;
   - the theme mode, from `appearance.mode` and the OS appearance;
   - what a panel shows for its context: whether a feature module's gate
     is open, and so whether its view and action listeners are present;
   - palette ranking, keymap conflict findings, the `ListState` splice
     for each `VectorDiff`, timeline selection, the back-pagination
     trigger, whether a receipt or typing notice is sent and from which
     account, and which events are announced.

3. **Every panel has a context.** A panel is created with its (account,
   room) or (account, space) and keeps it for life. Actions, settings
   lookups, receipts and typing resolve their account from the focused
   panel's context, never from a "current account" global (D11,
   proposed). Whether a receipt or typing notice goes out, and from
   which account, is the core's sending-account check (rule 2).
   Key-context values and element IDs never carry MXIDs, room IDs or
   `acct-id`s.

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
   Whether gpui-component fetches URLs itself is
   [Q42](../../../docs/open-questions.md#settled-by-a-test-or-prototype).

6. **No GPL or AGPL code (D3, accepted).** Zed's `ui`, `workspace`,
   `theme`, `settings` (including `keymap_file.rs`), `editor`,
   `markdown`, `picker`, `command_palette` and `which_key` crates, and
   the theGrid, Huddle and Rivet clients, are read for ideas only. Write
   kyubi's code independently. Zed's Apache-2.0 crates (`gpui`,
   `gpui_tokio`, `sum_tree`) and gpui-component and gpui-base
   (Apache-2.0) may be vendored with their notices.

7. **One GPUI in the graph (D2, proposed).** Use the workspace alias
   `gpui = { package = "gpui-pre", version = "=<the pin>" }` and bump it
   only when gpui-component bumps. Every crate that uses GPUI declares
   that alias as a direct dependency, because GPUI's macros expand to
   literal `gpui::` paths: `kyubi-ui`, `kyubi-feature-api`, each
   `kyubi-feature-*` crate, the vendored `gpui_tokio`, and the `kyubi`
   binary (gotcha 24;
   [crate map](../../../docs/architecture.md#crate-map)). D2 states the
   split: only `kyubi-ui` uses gpui-component and gpui-base;
   `kyubi-feature-api` and the feature crates use plain `gpui` through
   the alias, and modules draw with plain GPUI elements and the
   widget-kit trait from `kyubi-feature-api`.

8. **The mouse is optional (R2).** Every click, drag and hover
   affordance is also an action with a key binding, reachable from the
   palette. A new button or drag target ships with its action in the
   same change
   ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#mouse-gestures-and-their-keyboard-equivalents)).

## Gotchas

Each entry is the form that fails, then the form that works, then where
it was read. All paths are relative to the crate root of the pinned
version.

1. **A view that computes an answer is in the wrong crate.** A handler
   that picks the panel to the left from element bounds, picks the tab
   group a room opens into, filters `possible_bindings_for_input` into
   which-key entries, assigns hint labels, chooses light or dark,
   decides whether a module's view or actions appear, or checks "at the
   tail, window active" before sending a receipt, is a decision written
   in `kyubi-ui`. Convert the GPUI values to plain data (keystroke
   strings, action names, integer bounds, enums, stable IDs), call the
   `kyubi-core` function and render what it returns (rule 2; D15). If no
   core function exists yet, add it to `kyubi-core` with its property,
   or leave the gap as an open item. Never write a stand-in in the view.
2. **Docs describe APIs that do not exist.**
   `gpui-pre/docs/key_dispatch.md` shows `#[gpui::action]`;
   `gpui-pre-macros` exports no such attribute. Use
   `actions!(ns, [A, B])` or
   `#[derive(Action)] #[action(namespace = ns)]` (`src/action.rs`).
3. **`KeyBinding::new` panics.** It unwraps both the keystroke parse and
   the predicate parse, and it rejects `secondary-` because it parses
   without an OS. Use it only for literal defaults written with explicit
   `ctrl`/`cmd`. User keymaps, feature fragments and anything with
   `secondary-` go through the fallible
   `KeyBinding::load(keys, action, predicate, use_key_equivalents, input, cx)`
   (`src/keymap/binding.rs`,
   `src/platform/keystroke.rs::parse_internal`).
4. **`focus` takes two arguments.** `handle.focus(cx)` does not compile;
   write `handle.focus(window, cx)` or `window.focus(&handle, cx)`
   (`src/window.rs`).
5. **`spawn` takes an async closure.**
   `cx.spawn(|this, cx| async move { … })` is the old API's shape; a
   plain closure cannot return a future that borrows its
   `&mut AsyncApp`. Write `cx.spawn(async move |this, cx| { … })`; the
   bound is `AsyncFnOnce(WeakEntity<T>, &mut AsyncApp)`
   (`src/app/context.rs`).
6. **tokio futures do not belong on GPUI's executors.** GPUI's executors
   are not tokio, so a reqwest, tokio-IO or matrix-sdk future awaited
   directly in `cx.spawn` or `background_spawn` runs outside any tokio
   runtime. Wrap it: `gpui_tokio::Tokio::spawn(cx, fut)`, which returns
   a GPUI `Task<Result<R, JoinError>>` (vendored `crates/gpui_tokio`).
7. **Dropping a `Task` cancels it.** `let _ = cx.spawn(…)` or an
   unstored task is cancelled. Store the `Task` in the view, or
   `.detach()`. For `Tokio::spawn`, dropping the GPUI task also aborts
   the tokio task.
8. **Off-screen list rows must not change height silently.** `list()`
   caches row heights. When a row's content changes, call
   `splice`/`splice_focusable`, or `remeasure_items(ix..ix + 1)`; for
   late media, see `set_item_measurement_readiness`
   (`src/elements/list.rs`, module docs).
9. **The scroll handler runs inside the `ListState` borrow.**
   `set_scroll_handler` callbacks are invoked from
   `list_state.0.borrow_mut().scroll(…)`, so calling
   `logical_scroll_top()` or any other `ListState` method in the handler
   panics with a `RefCell` borrow error. Use the `ListScrollEvent`
   fields (`visible_range`, `count`, `is_following_tail`), or `cx.defer`
   the work, as gpui-component's `MessageScrollerState::new` does
   (`src/elements/list.rs` `StateInner::scroll`;
   `gpui-component/src/message_scroller.rs`).
10. **`text!` in a closure gives every row one ID.**
    `.map(|m| text!(m))` hashes the call site, so all rows share a
    `GlobalElementId` and release builds silently drop AccessKit nodes.
    Write `text!(m).with_id(ix)`, `text!(id = ix, m)`, or wrap the row
    in `div().id(stable_key)` (`src/elements/text.rs`,
    `src/_accessibility.rs`).
11. **Only elements with an ID and a role reach AccessKit.** `role()`
    and the `aria_*` setters live on `StatefulInteractiveElement`, so
    they need `.id(…)` first; an element without a role is not exported.
    IDs must be stable across frames (`src/elements/div.rs`,
    `src/_accessibility.rs`).
12. **`accessibility_id` leaves the process.** It becomes the UIA
    `AutomationId`, `AXIdentifier` or AT-SPI ID. Never put an MXID, room
    ID or `acct-id` in it (`src/elements/div.rs`).
13. **There is no live-region API in the pin.** Core GPUI has none, and
    neither `gpui-component` 0.11.0 nor `gpui-base` 0.11.0 contains
    `LiveRegion` (it is on gpui-kit `main`;
    [Q66](../../../docs/open-questions.md#waiting-on-upstream)).
    Announcements go through kyubi's own element built on
    `Element::a11y_role` and `write_a11y_info`; see
    `references/focus-and-a11y.md`.
14. **`set_window_appearance` is macOS-only.** On Windows and Linux it
    is a no-op, and on macOS a forced value stops windows tracking the
    system until `None` is passed (`src/app.rs`).
15. **Read the appearance from the window.** Use `window.appearance()`,
    not `cx.window_appearance()`; the app-level value is wrong on Linux
    (gpui-kit issue #104, cited in
    `gpui-component/src/theme/mod.rs::sync_system_appearance`).
16. **gpui-component's `Theme` does not follow the OS.** `ThemeMode` has
    only `Light` and `Dark`, `theme::init` starts in `Light`, and
    neither gpui-component nor gpui-base subscribes to appearance
    changes. Subscribe with `cx.observe_window_appearance(window, …)` in
    every window. The callback passes `window.appearance()` to the
    workspace, which converts it to the core's enum, asks `kyubi-core`
    for the mode and applies it with `Theme::change`. Do not call
    `Theme::sync_system_appearance`: it picks the mode from the OS
    itself and skips the `appearance.mode` setting
    ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#following-the-os)).
17. **The multi-stroke timeout is a fixed 1 s.** `PENDING_INPUT_TIMEOUT`
    is `pub(crate)` in `src/window.rs`. It is armed only in some cases;
    design the keymap around it as
    [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#multi-stroke-sequences-and-the-1-s-timeout)
    describes. Its edge cases on macOS and Linux are
    [Q43](../../../docs/open-questions.md#settled-by-a-test-or-prototype).
18. **Bubble-phase action handlers stop propagation.** A handler
    registered with `on_action` consumes the action. Call
    `cx.propagate()` to let an outer handler see it
    (`src/app.rs::propagate`, `src/window.rs` dispatch).
19. **A bad key-context string fails quietly.** `.key_context("…")` logs
    a parse error and drops the context; it does not panic. Test that
    bindings fire (`src/elements/div.rs::key_context`).
20. **The test dispatcher does not drive tokio.** `run_until_parked`
    neither runs nor waits for tokio tasks, and awaiting a future that
    waits on anything outside GPUI (a tokio `JoinHandle`, another
    thread) panics unless `cx.executor().allow_parking()` is called
    (`examples/testing.rs`). Give views a fake `AccountHandle` instead.
21. **`simulate_appearance_change` is not reachable from kyubi.** It is
    a method on the test platform's `TestWindow`, which `gpui-pre`
    re-exports only `pub(crate)`, and `TestAppContext::test_window` is
    `pub(crate)`. Test appearance-following through a seam; see
    `references/testing.md` and
    [Q58](../../../docs/open-questions.md#settled-by-a-test-or-prototype).
22. **`ImageSource::Image` ignores `image_cache`.** It always goes
    through the app's asset cache (`img.rs::ImageSource::use_data`); an
    `Image`'s ID is a hash of its bytes. Release decrypted media with
    `Image::remove_asset(cx)` or render from an `Arc<RenderImage>` kyubi
    owns and drop it with `App::drop_image`. Whether either actually
    frees the decoded data and textures is
    [Q59](../../../docs/open-questions.md#settled-by-a-test-or-prototype).
    A `&str`/`String` passed to `img()` becomes `Resource::Uri` if it
    parses as a URL, otherwise an embedded asset path.
23. **Two different `ListState`s.** `gpui::ListState` is the
    variable-height list state; `gpui_component::list::ListState<D>` is
    the delegate-driven widget. Import with the full path when both are
    in scope.
24. **GPUI's macros emit literal `gpui::` paths.** `derive(Action)`,
    `actions!` and `#[gpui::test]` expand to `gpui::Action`,
    `gpui::private::serde_json`, and so on, so the calling crate needs
    `gpui` resolvable by that name. A re-export such as
    `use kyubi_ui::gpui;` is not the pattern: the crate map gives
    `kyubi-ui`, `kyubi-feature-api` and every `kyubi-feature-*` crate a
    direct dependency on the workspace `gpui` alias. If the calling
    crate depends on the `gpui-kit` umbrella, the macros rewrite those
    paths to `gpui_kit::`
    (`gpui-pre-macros/src/gpui_pre_facade_paths.rs`). Do not add
    `gpui-kit` as a dependency.
25. **Two `gpui` crates means two `App` types.** A git `gpui`,
    `gpui-unofficial` or a second `gpui-pre` version beside the pinned
    one compiles into separate `Entity`, `App` and `Window` types that
    do not unify. `cargo tree -d` must not list `gpui-pre`, and no git
    `gpui` may appear in `Cargo.lock`.
26. **Test helpers need `test-support`.** `TestAppContext` and
    `VisualTestContext` exist only with `gpui`'s `test-support` feature,
    so the dev-dependency is
    `gpui = { workspace = true, features = ["test-support"] }`
    (`src/app.rs`).

## Reviewing a UI change

Check each of these before calling a view, binding or test finished:

- No handler or `render` computes an answer that could be computed over
  plain data: filtering, ranking, sorting, thresholds, "should this be
  sent or shown". Each is a call into `kyubi-core`, or falls in an
  exception class of
  [verification.md](../../../docs/verification.md#exception-classes)
  (rule 2, gotcha 1). Branching on an answer the core returned, to
  render it, is fine. Focus targets, which-key entries, hint labels, the
  theme mode and gate checks are never computed in the view.
- Layout state comes from `kyubi-core`; no split size, tab order, panel
  membership, dock state or link is stored in a GPUI entity (rule 1).
- An open, a dock toggle or a move between regions is a core edit. The
  view does not choose the target tab group, the region or whether a
  preview is replaced (rule 1, D17).
- The view reaches its account only through `AccountHandle`, and no
  tokio future is awaited on a GPUI executor (rule 4, gotcha 6).
- No URL reaches `img()` or an HTTP client (rule 5).
- No MXID, room ID or `acct-id` appears in a key context, element ID or
  `accessibility_id` (rule 3, gotcha 12).
- Every new click or drag target has an action and a binding (rule 8).
- The crate declares `gpui` directly if it defines actions or uses
  `#[gpui::test]`, and only `kyubi-ui` uses gpui-component (rule 7).
- Each GPUI call was checked against the pinned source, and the tests
  assert on kyubi's state rather than on pixels.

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
