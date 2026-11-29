---
name: gpui
description: >-
  Write or change kyubi's GPUI interface code in kyubi-ui and feature-module
  views: views and entities, elements and div styling, actions, key bindings
  and key contexts, the user keymap loader, focus and tab order, uniform_list
  and list/ListState timelines, text input and IME, themes and system
  appearance, images, AccessKit accessibility, accessibility_ids and the
  Snapshot trait for automation, gpui-component widgets, async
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
0.3.14 (Zed commit `f126950`), `gpui-pre-macros` and `gpui-pre-platform`
0.3.14, and `gpui-component` and `gpui-base` 0.11.0 on 2026-11-28.
Snippets in the references are **unchecked against a compiler**. The
design is in [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md) and
the [D-records](../../../docs/architecture.md#decision-records).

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

2. Locate the sources: `cargo metadata --format-version 1` gives each
   `manifest_path`, or look under
   `$CARGO_HOME/registry/src/index.crates.io-*/<name>-<version>/` after
   `cargo fetch`.

3. Read the file that defines the API, not only its doc comment.
   [Where to read each API](references/gpui-component.md#where-to-read-each-api)
   lists the files that matter most; `gpui-pre/examples/` has a runnable
   example for most topics.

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
   - **Views never decide placement.** The tab group an open lands in
     (never a dock unless a link points there), whether it focuses an
     existing panel, replaces a preview or adds one, where a thread
     opens, what a filter link filters, a dock's size and visibility,
     and every move between regions are the core's answers. That the
     core decides them is accepted; many specific rules are proposed in
     ui-and-keyboard.md's
     [Regions](../../../docs/ui-and-keyboard.md#regions),
     [Navigation panels and links](../../../docs/ui-and-keyboard.md#navigation-panels-and-links)
     and
     [Where an open lands](../../../docs/ui-and-keyboard.md#where-an-open-lands).
   - **Directional focus** (`ctrl-w h/j/k/l`) is the core's `focus_move`
     on the trees' integer geometry, never a pixel hit-test. A move
     across the centre never stops in a dock; at the centre's edge it
     may step off into the dock on that side (D17). The step and the
     setting that turns it off are proposed in
     [Directional focus](../../../docs/ui-and-keyboard.md#directional-focus).
     The handler carries out the edit the core returns and adds no
     fallback of its own.
   - Converting a dock's text units to pixels, and the window's pixel
     size to whole text units, is rendering geometry and stays in
     `kyubi-ui`.

2. **Views decide nothing (D15, accepted).** Anything that can be
   computed over plain data once its inputs are converted is a
   `kyubi-core` function, inside `verus!`, with `ensures` clauses. A
   view reads GPUI values (`WindowAppearance`, keystrokes, bindings,
   focus, rounded bounds), converts them to plain data, calls the core
   and renders or carries out the answer. What stays in `kyubi-ui` is
   GPUI calls and rendering plus the
   [exception classes](../../../docs/verification.md#exception-classes).
   Which-key entries, hint labels, the theme mode, gate checks, palette
   ranking, the `ListState` splice for each `VectorDiff` and whether a
   receipt is sent are core work; the full table is
   [What kyubi-core decides](../../../docs/ui-and-keyboard.md#what-kyubi-core-decides);
   the rule is decided, each placement in it is proposed. A helper
   written in `kyubi-ui` because it is quicker there is a defect.

3. **Every panel has a context.** A panel is created with its (account,
   room) or (account, space) and keeps it for life. Actions, settings
   lookups, receipts and typing resolve their account from the focused
   panel's context, never from a "current account" global (D11,
   proposed), through the core's sending-account check. Key-context
   values and element IDs never carry MXIDs, room IDs or `acct-id`s.

4. **Views talk to accounts only through `AccountHandle`.** No view
   holds a `matrix_sdk::Client`, a tokio handle or an SDK stream.
   Commands go out through the handle; `VectorDiff` batches and status
   values come back over channels
   ([architecture.md](../../../docs/architecture.md#runtimes-and-threads)).
   This is what lets view tests use a fake.

5. **GPUI never touches the network (D16, D20, accepted).** GPUI's
   `HttpClient` stays `NullHttpClient` (the default of
   `Application::with_platform`); never call
   `Application::with_http_client`. Media is fetched and decrypted by
   the account actor and handed to `img()` as bytes
   (`ImageSource::Image` or `Render`), never as a URL string. No view
   builds a client, reads a proxy setting or opens a URL itself.
   Anything a view or feature module adds that reaches a third party, or
   sends new content off the machine, passes the
   [third-party egress review](../../../docs/privacy-and-security.md#third-party-egress-review)
   and goes through `kyubi-net` under the core's `EgressPermit`. Whether
   gpui-component fetches URLs itself is
   [Q42](../../../docs/open-questions.md#settled-by-a-test-or-prototype).

6. **Licence: GPL-3.0-or-later (D21, accepted).** Code from Zed's
   GPL-3.0-or-later crates (`ui`, `workspace`, `theme`, `settings`,
   `picker`, `which_key`, ...), theGrid, Huddle and Apache-2.0 sources
   (`gpui`, `gpui_tokio`, gpui-component) may be adapted. Keep its
   copyright and licence notices, and record its origin (crate, commit,
   path) in a comment at the top of what you adapt. AGPL-3.0 code
   (Rivet) may be reused the same way and keeps its AGPL notice. Never
   GPL-2.0-only. Zed's crates need GPUI at Zed's commit, not the
   `gpui-pre` snapshot, so adapt their code rather than depend on them
   ([Q4](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).

7. **One GPUI in the graph (D2, proposed).** Use the workspace alias
   `gpui = { package = "gpui-pre", version = "=<the pin>" }` and bump it
   only when gpui-component bumps. Every crate that uses GPUI declares
   that alias directly (gotcha 22): `kyubi-ui`, `kyubi-feature-api`,
   each `kyubi-feature-*` crate, the vendored `gpui_tokio` and the
   `kyubi` binary
   ([crate map](../../../docs/architecture.md#crate-map)). Only
   `kyubi-ui` uses gpui-component and gpui-base; modules draw with plain
   GPUI elements and the widget-kit trait from `kyubi-feature-api`.
   `cargo tree -d` must not list `gpui-pre`, and no git `gpui` may
   appear in `Cargo.lock`: two GPUI crates give two `App` types that do
   not unify.

8. **Every behaviour is a named action (R2; D19, proposed).** Every
   click, drag and hover affordance, and every other behaviour, is a
   GPUI action with a key binding, reachable from the palette. The
   automation endpoint lists and dispatches the action registry, and a
   test checks that every action is documented and buildable. A new
   button or drag target ships with its action in the same change
   ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#mouse-gestures-and-their-keyboard-equivalents)).

9. **Views are readable without pixels (D19, proposed).** Each panel's
   view model implements the `Snapshot` trait from `kyubi-feature-api`,
   which returns nodes `{ref, role, name, value?, states[], children}`.
   It runs in `TestAppContext` too. Every structural control carries an
   ID, a role, an `aria_label` and an `accessibility_id` from the dotted
   scheme (`kyubi.region.centre`, `kyubi.dock.left`,
   `kyubi.panel.timeline.<n>`, `kyubi.composer.input`,
   `kyubi.palette.item.<action-name>`), unique per window and treated as
   a public test contract. Snapshot text and IDs leave the process, so
   they carry no Matrix identifier, and the endpoint redacts text by
   default (D16). Design:
   [The semantic snapshot](../../../docs/testing-and-automation.md#the-semantic-snapshot)
   and
   [What kyubi's UI must do for automation](../../../docs/testing-and-automation.md#what-kyubis-ui-must-do-for-automation).

## Gotchas

Each entry is the form that fails, then the form that works, then where
it was read. All paths are relative to the crate root of the pinned
version.

1. **A view that computes an answer is in the wrong crate.** A handler
   that picks the panel to the left from element bounds, picks the tab
   group a room opens into, filters `possible_bindings_for_input` into
   which-key entries, assigns hint labels, chooses light or dark,
   decides whether a module's view appears, or checks "at the tail,
   window active" before sending a receipt, is a decision written in
   `kyubi-ui`. Convert the GPUI values to plain data, call the
   `kyubi-core` function and render what it returns (rule 2). If no core
   function exists yet, add it with its property, or leave the gap as an
   open item. Never write a stand-in in the view.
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
4. **`focus` takes two arguments.** Write `handle.focus(window, cx)` or
   `window.focus(&handle, cx)` (`src/window.rs`).
5. **`spawn` takes an async closure.** Write
   `cx.spawn(async move |this, cx| { … })`; the bound is
   `AsyncFnOnce(WeakEntity<T>, &mut AsyncApp)`. The old
   `|this, cx| async move` shape does not compile
   (`src/app/context.rs`).
6. **tokio futures do not belong on GPUI's executors.** A reqwest,
   tokio-IO or matrix-sdk future awaited directly in `cx.spawn` or
   `background_spawn` runs outside any tokio runtime. Wrap it:
   `gpui_tokio::Tokio::spawn(cx, fut)`, which returns a GPUI
   `Task<Result<R, JoinError>>` (vendored `crates/gpui_tokio`).
7. **Dropping a `Task` cancels it.** Store the `Task` in the view, or
   `.detach()`. For `Tokio::spawn`, dropping the GPUI task also aborts
   the tokio task.
8. **Off-screen list rows must not change height silently.** `list()`
   caches row heights. Call `splice`/`splice_focusable` or
   `remeasure_items(ix..ix + 1)` when a row's content changes
   (`src/elements/list.rs`).
9. **The scroll handler runs inside the `ListState` borrow.** Calling
   any `ListState` method in a `set_scroll_handler` callback panics with
   a `RefCell` borrow error. Use the `ListScrollEvent` fields, or
   `cx.defer` the work (`src/elements/list.rs` `StateInner::scroll`).
10. **`text!` in a closure gives every row one ID.**
    `.map(|m| text!(m))` hashes the call site, so release builds
    silently drop AccessKit nodes. Write `text!(m).with_id(ix)`,
    `text!(id = ix, m)`, or wrap the row in `div().id(stable_key)`
    (`src/elements/text.rs`).
11. **Only elements with an ID and a role reach AccessKit.** `role()`
    and the `aria_*` setters live on `StatefulInteractiveElement`, so
    they need `.id(…)` first. IDs must be stable across frames
    (`src/elements/div.rs`, `src/_accessibility.rs`).
12. **`accessibility_id` leaves the process.** It becomes the UIA
    `AutomationId`, `AXIdentifier` or AT-SPI ID. Use the dotted scheme
    of rule 9, with interned per-process keys for rows and entries;
    never an MXID, room ID or `acct-id` (`src/elements/div.rs`).
13. **There is no live-region API in the pin.** Neither core GPUI,
    `gpui-component` 0.11.0 nor `gpui-base` 0.11.0 has `LiveRegion`
    ([Q66](../../../docs/open-questions.md#waiting-on-upstream)).
    Announcements go through kyubi's own element built on
    `Element::a11y_role` and `write_a11y_info`
    (`references/focus-and-a11y.md`).
14. **Nothing follows the OS appearance for you.** gpui-component's
    `ThemeMode` has only `Light` and `Dark` and nothing subscribes to
    appearance changes; `set_window_appearance` is macOS-only. Subscribe
    with `cx.observe_window_appearance` in every window, read
    `window.appearance()` (not `cx.window_appearance()`, wrong on
    Linux), ask `kyubi-core` for the mode and apply it with
    `Theme::change`. Never `Theme::sync_system_appearance`, which skips
    the `appearance.mode` setting. Tests use a seam
    ([Q58](../../../docs/open-questions.md#settled-by-a-test-or-prototype);
    `references/testing.md`).
15. **The multi-stroke timeout is a fixed 1 s.** `PENDING_INPUT_TIMEOUT`
    is `pub(crate)` in `src/window.rs`; design the keymap around it as
    [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#multi-stroke-sequences-and-the-1-s-timeout)
    describes
    ([Q43](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
16. **Bubble-phase action handlers stop propagation.** A handler
    registered with `on_action` consumes the action; call
    `cx.propagate()` to let an outer handler see it
    (`src/app.rs::propagate`).
17. **A bad key-context string fails quietly.** `.key_context("…")` logs
    a parse error and drops the context. Test that bindings fire
    (`src/elements/div.rs::key_context`).
18. **The test dispatcher does not drive tokio.** `run_until_parked`
    neither runs nor waits for tokio tasks, and awaiting anything
    outside GPUI panics unless `cx.executor().allow_parking()` is called
    (`examples/testing.rs`). Give views a fake `AccountHandle` instead.
19. **`ImageSource::Image` ignores `image_cache`.** It goes through the
    app's asset cache, keyed by a hash of the bytes. Release decrypted
    media with `Image::remove_asset(cx)`, or render from an
    `Arc<RenderImage>` kyubi owns and drop it with `App::drop_image`
    ([Q59](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
    A string passed to `img()` that parses as a URL becomes
    `Resource::Uri` (`img.rs`).
20. **Two different `ListState`s.** `gpui::ListState` is the
    variable-height list; `gpui_component::list::ListState<D>` is the
    delegate-driven widget. Use the full path when both are in scope.
21. **Test helpers need `test-support`.** `TestAppContext` and
    `VisualTestContext` exist only with `gpui`'s `test-support` feature:
    `gpui = { workspace = true, features = ["test-support"] }` as a
    dev-dependency (`src/app.rs`).
22. **GPUI's macros emit literal `gpui::` paths.** `derive(Action)`,
    `actions!` and `#[gpui::test]` expand to `gpui::Action`,
    `gpui::private::serde_json` and so on, so the calling crate needs a
    direct dependency on the workspace `gpui` alias; a re-export such as
    `use kyubi_ui::gpui;` is not the pattern. A crate that depends on
    the `gpui-kit` umbrella gets `gpui_kit::` paths instead
    (`gpui-pre-macros/src/gpui_pre_facade_paths.rs`); do not add
    `gpui-kit`.

## Reviewing a UI change

Check each of these before calling a view, binding or test finished:

- No handler or `render` computes an answer that could be computed over
  plain data (filtering, ranking, sorting, thresholds, "should this be
  sent or shown"); each is a call into `kyubi-core` or falls in an
  exception class (rule 2, gotcha 1). Branching on an answer the core
  returned, to render it, is fine.
- Layout state comes from `kyubi-core`. An open, a dock toggle, a focus
  move or a move between regions is a core edit, and the view adds no
  fallback (rule 1).
- The view reaches its account only through `AccountHandle`, and no
  tokio future is awaited on a GPUI executor (rule 4, gotcha 6).
- No URL reaches `img()` or an HTTP client, and any new egress has
  passed its review (rule 5).
- Adapted code keeps its notices and names its origin (rule 6).
- Every new behaviour has an action and a binding; every new structural
  control has its ID, role, label and `accessibility_id`, and its view
  model's `Snapshot` covers it (rules 8 and 9).
- No MXID, room ID or `acct-id` appears in a key context, element ID,
  `accessibility_id` or snapshot (rule 3, gotcha 12).
- The crate declares `gpui` directly if it defines actions or uses
  `#[gpui::test]`, and only `kyubi-ui` uses gpui-component (rule 7).
- Each GPUI call was checked against the pinned source, and the tests
  assert on kyubi's state rather than on pixels.

## References

Load the one that matches the work before writing code:

- [references/elements-and-views.md](references/elements-and-views.md):
  views and entities, `Render`, `div` styling, `uniform_list` lists, the
  `list`/`ListState` timeline, images, the workspace reconcile.
- [references/actions-and-keymaps.md](references/actions-and-keymaps.md):
  actions, key bindings and contexts, predicates, the keymap loader, the
  which-key overlay and command palette.
- [references/focus-and-a11y.md](references/focus-and-a11y.md): focus,
  tab order, focus styling, directional panel focus, AccessKit roles,
  `accessibility_id`s, announcements.
- [references/async-and-tokio.md](references/async-and-tokio.md):
  spawning tasks, crossing into tokio, draining account streams,
  applying `VectorDiff`s.
- [references/testing.md](references/testing.md): `#[gpui::test]`,
  simulated keys and actions, appearance, the `AccountHandle` fake, the
  `Snapshot` trait.
- [references/gpui-component.md](references/gpui-component.md): any
  gpui-component or gpui-base widget, where each API is defined, and
  upgrading the pin.
