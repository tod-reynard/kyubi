---
name: gpui
description: >-
  Write, review or debug GPUI (Zed's Rust UI framework) code in any Rust
  desktop app: views and entities, div styling, actions, key bindings and
  key contexts, keymap files, focus and tab order, uniform_list and
  list/ListState virtualized lists, text input and IME, themes and system
  light/dark appearance, images, AccessKit accessibility, async tasks and
  the gpui_tokio bridge, #[gpui::test] tests, and gpui-component or
  gpui-base widgets. Also for choosing, pinning or upgrading a GPUI
  distribution (the official crates.io gpui 0.3 line, gpui-pre snapshots,
  a Zed or zed-industries/gpui git dependency, gpui-unofficial) together
  with gpui-component. Source-first: read the resolved source, not
  docs.rs pages of an older gpui. Not for Rust code that does not touch
  GPUI.
---

# GPUI

GPUI's API moves weekly and its prose docs lag its code, so this skill
puts the pinned source before memory. Every versioned fact here was read
on 2026-11-28 in the source of `gpui-pre` 0.3.14 (a snapshot of Zed
commit `f126950`), `gpui-pre-macros` and `gpui-pre-platform` 0.3.14, and
`gpui-component` and `gpui-base` 0.11.0. On any other version or
distribution, treat each one as a lead to verify in that source.
Snippets in the references are **unchecked against a compiler**.

Since 2026-12-09 Zed publishes GPUI from its own repository,
`zed-industries/gpui`, as the crates.io `gpui` 0.3 line (0.3.0, with
`gpui_platform`, `gpui_util` and the other crates under their upstream
names), and gpui-component 1.0.0 (2026-12-14) depends on it by default.
`gpui` 0.3.0 is close to `gpui-pre` 0.3.16 (about 1,500 changed lines in
`src/`); notable breaks from 0.3.14: `App::open_window` returns a `Task`
and its build closure is `'static`, and `Window::is_action_available_in`
takes `cx` and counts global action handlers. The rest of this skill
still cites the 0.3.14 snapshot.

## First move: read the project, then the pinned source

1. **Read the project's own rules first**: its `AGENTS.md` or
   `CLAUDE.md`, contributing guide, UI or architecture design documents,
   and a few existing views. **Project conventions override every
   pattern, layout and style default in this skill.** They do not
   override an API fact read in the pinned source: when the project's
   docs and the source disagree about what GPUI does, the source is
   right, and you say so.

2. **Find the GPUI distribution and versions the workspace resolves.**
   Projects use one of the crates.io `gpui` 0.3 line (Zed's own releases
   since 2026-12-09), `gpui-pre` (weekly snapshots of Zed `main` until
   0.3.16, 2026-12-07), a git dependency on `zed-industries/gpui` or
   `zed-industries/zed`, `gpui-unofficial` (republished Zed release
   tags), or the stale `gpui` 0.2.2:

   ```sh
   grep -A2 -E '^name = "gpui[a-z_-]*"$' Cargo.lock
   ```

   A `source = "git+…"` line means a git dependency; its `#<sha>` is the
   commit to read. With no `Cargo.lock`, read the workspace
   `Cargo.toml`; `gpui-component`'s own manifest pins its GPUI with `=`
   (`gpui-pre` up to 0.13.0, `gpui` from 1.0.0).

3. **Locate the sources**: `cargo metadata --format-version 1` gives
   each package's `manifest_path`; after `cargo fetch` registry crates
   are under
   `$CARGO_HOME/registry/src/index.crates.io-*/<name>-<version>/` and
   git dependencies under `$CARGO_HOME/git/checkouts/`.

4. **Read the file that defines the API**, not only its doc comment.
   [references/versions-and-sources.md](references/versions-and-sources.md#where-to-read-each-api)
   maps each topic to its file; `gpui-pre/examples/` (Zed's
   `crates/gpui/examples/`) has a runnable example for most topics.

5. **When this skill and the source disagree, the source wins.** Fix
   this skill in the same change, or report the discrepancy if the skill
   is not the project's to edit.

Never write code from the docs.rs pages of crates.io `gpui` 0.2.2
(published 2025-10-22, the latest until 0.3.0 on 2026-12-09): it has no
AccessKit, no `ListState::set_follow_mode`, no
`App::set_window_appearance`, and no `gpui_platform` crate, which Zed's
current README tells users to start from
(<https://crates.io/api/v1/crates/gpui>,
<https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md>).

## Patterns that keep GPUI code reviewable

Defaults for a project with no rule of its own. Where the project's
`AGENTS.md` or design documents say otherwise, they win.

1. **One GPUI in the dependency graph.** Depend through one workspace
   alias, for example `gpui = "=<the pin>"` (or
   `gpui = { package = "gpui-pre", version = "=<the pin>" }` on a
   snapshot), and bump it only when gpui-component bumps its own exact
   pin. Every crate that uses GPUI's macros declares that alias directly
   (gotcha 21). `Cargo.lock` must hold one GPUI: `gpui` and `gpui-pre`
   (other than gpui-component 1.x's `gpui-pre-macros`), or a registry
   and a git `gpui`, give two `App` types that do not unify. Keep
   gpui-component in the crate that hosts the widgets; plugin or feature
   crates can draw with plain GPUI elements.

2. **Views convert, a plain function decides, views carry out.** A view
   reads GPUI values (`WindowAppearance`, keystrokes, bindings, focus,
   rounded bounds), converts them to plain data, calls a plain function
   and renders or carries out the answer. A handler that picks a focus
   target from element bounds, which-key entries from
   `possible_bindings_for_input`, a list's pagination threshold, light
   or dark, or whether a side effect fires has a decision in the wrong
   place. If the project keeps a pure or verified core crate, the
   function goes there; otherwise keep it GPUI-free so it is unit-tested
   without a window. Branching on the answer, to render it, is fine.

3. **Layout state lives in a model, not in entities.** If the project
   models its workspace (splits, tabs, docks, panel membership) as data,
   GPUI entities are reconciled from that model after each edit; never
   also keep split sizes, tab order or dock state in an entity or in
   gpui-component's `DockArea`/`PaneTree`. GPUI has no spatial focus
   navigation: compute directional focus from the model's geometry, not
   by hit-testing pixels.

4. **A panel keeps its context for life.** Create each panel with the
   context it serves (account, document, connection) and resolve actions
   and settings from the focused panel's context, never from a "current"
   global. Key-context values and element IDs carry no user identifiers.

5. **Views reach the backend only through a handle.** No view holds an
   SDK client, a tokio handle or a tokio-bound stream. Commands go out
   with a non-blocking channel send; diffs and status values come back
   over channels that poll without tokio, so view tests use a fake.

6. **GPUI's own network path stays closed if the project owns
   networking.** `Application::with_platform` (and
   `gpui_platform::application()`) installs `NullHttpClient`. If the
   project routes all HTTP through one constructor, never call
   `Application::with_http_client`, and hand `img()` bytes, never a URL
   string. Whether gpui-component fetches URLs on its own was not
   checked.

7. **Check the licence before adapting Zed code.** `gpui`,
   `gpui_platform`, `gpui_macros`, `gpui_tokio`, `gpui_util` and the
   platform crates are Apache-2.0; most of Zed's other crates (`ui`,
   `workspace`, `theme`, `settings` with its `keymap_file.rs`, `picker`,
   `command_palette`, `which_key`, `editor`) are GPL-3.0-or-later. Adapt
   only what the project's licence allows, keep the copyright and
   licence notices, and record the origin (crate, commit, path) in a
   comment at the top. Zed's app crates need GPUI at Zed's own commit,
   not a `gpui-pre` snapshot, so adapt their code rather than depend on
   them.

8. **Every behaviour is a named action** in a keyboard-driven or
   scriptable app: each click, drag and hover affordance is also an
   action with a binding, reachable from a palette. A test lists the
   registry (`cx.all_action_names()`) and checks each action is
   documented and buildable. A new button ships with its action.

9. **Views are readable without pixels.** Every structural control
   carries a stable ID, a role, an `aria_label` and an
   `accessibility_id` from a documented scheme, unique per window and
   treated as a public test contract. `accessibility_id` and any
   semantic snapshot text leave the process, so they carry no user
   identifiers.

## Gotchas

Each entry is the form that fails, then the form that works, then where
it was read. Paths are relative to the crate root of the pinned version.

1. **Docs describe APIs that do not exist.**
   `gpui-pre/docs/key_dispatch.md` shows `#[gpui::action]`;
   `gpui-pre-macros` exports no such attribute. Use
   `actions!(ns, [A, B])` or
   `#[derive(Action)] #[action(namespace = ns)]` (`src/action.rs`).
2. **`KeyBinding::new` panics.** It unwraps both the keystroke and the
   predicate parse, and rejects `secondary-` because it parses without
   an OS. Use it only for literal defaults with explicit `ctrl`/`cmd`.
   User keymaps, plugin fragments and anything with `secondary-` go
   through the fallible
   `KeyBinding::load(keys, action, predicate, use_key_equivalents, input, cx)`
   (`src/keymap/binding.rs`,
   `src/platform/keystroke.rs::parse_internal`).
3. **`focus` takes two arguments.** Write `handle.focus(window, cx)` or
   `window.focus(&handle, cx)` (`src/window.rs`).
4. **`spawn` takes an async closure.** Write
   `cx.spawn(async move |this, cx| { … })`; the bound is
   `AsyncFnOnce(WeakEntity<T>, &mut AsyncApp)`. The old
   `|this, cx| async move` shape does not compile
   (`src/app/context.rs`).
5. **tokio futures do not belong on GPUI's executors.** A reqwest,
   tokio-IO or other tokio-bound future awaited directly in `cx.spawn`
   or `background_spawn` runs outside any tokio runtime. Wrap it:
   `gpui_tokio::Tokio::spawn(cx, fut)` returns a GPUI
   `Task<Result<R, JoinError>>` (Zed `crates/gpui_tokio`).
6. **Dropping a `Task` cancels it.** Store the `Task` in the view, or
   `.detach()`. For `Tokio::spawn`, dropping the GPUI task also aborts
   the tokio task.
7. **Off-screen list rows must not change height silently.** `list()`
   caches row heights. Call `splice`/`splice_focusable` or
   `remeasure_items(ix..ix + 1)` when a row's content changes
   (`src/elements/list.rs`).
8. **The scroll handler runs inside the `ListState` borrow.** Calling
   any `ListState` method in a `set_scroll_handler` callback panics with
   a `RefCell` borrow error. Use the `ListScrollEvent` fields, or
   `cx.defer` the work (`src/elements/list.rs`, `StateInner::scroll`).
9. **`text!` in a closure gives every row one ID.** `.map(|m| text!(m))`
   hashes the call site, so release builds silently drop AccessKit
   nodes. Write `text!(m).with_id(ix)`, `text!(id = ix, m)`, or wrap the
   row in `div().id(stable_key)` (`src/elements/text.rs`).
10. **Only elements with an ID and a role reach AccessKit.** `role()`
    and the `aria_*` setters live on `StatefulInteractiveElement`, so
    they need `.id(…)` first. IDs must be stable across frames
    (`src/elements/div.rs`, `src/_accessibility.rs`).
11. **`accessibility_id` leaves the process.** It becomes the UIA
    `AutomationId`, `AXIdentifier` or AT-SPI ID, readable by any other
    process. Use a documented scheme with interned per-process keys for
    rows; never a user, account or document identifier
    (`src/elements/div.rs`).
12. **There is no live-region API in the pin.** Neither core GPUI,
    `gpui-component` 0.11.0 nor `gpui-base` 0.11.0 has `LiveRegion`.
    Announce through your own element built on `Element::a11y_role` and
    `write_a11y_info` (`references/focus-and-a11y.md`).
13. **Nothing follows the OS appearance for you.** gpui-component's
    `ThemeMode` has only `Light` and `Dark`, and nothing subscribes to
    appearance changes; `set_window_appearance` is macOS-only. Subscribe
    with `cx.observe_window_appearance` in every window, read
    `window.appearance()` (not `cx.window_appearance()`, which is wrong
    on Linux), resolve the mode against the user's setting, and apply it
    with `Theme::change`. `Theme::sync_system_appearance` ignores any
    user setting. Tests need a seam (`references/testing.md`).
14. **The multi-stroke timeout is a fixed 1 s.** `PENDING_INPUT_TIMEOUT`
    is `pub(crate)` in `src/window.rs`; no setting changes it, so design
    sequences around it (`references/actions-and-keymaps.md`).
15. **Bubble-phase action handlers stop propagation.** A handler
    registered with `on_action` consumes the action; call
    `cx.propagate()` to let an outer handler see it
    (`src/app.rs::propagate`).
16. **A bad key-context string fails quietly.** `.key_context("…")` logs
    a parse error and drops the context. Test that bindings fire
    (`src/elements/div.rs::key_context`).
17. **The test dispatcher does not drive tokio.** `run_until_parked`
    neither runs nor waits for tokio tasks, and awaiting anything
    outside GPUI panics unless `cx.executor().allow_parking()` is called
    (`examples/testing.rs`). Give views a fake backend handle instead.
18. **`ImageSource::Image` ignores `image_cache`.** It goes through the
    app's asset cache, keyed by a hash of the bytes. Release it with
    `Image::remove_asset(cx)`, or render from an `Arc<RenderImage>` you
    own and drop it with `App::drop_image`; whether `remove_asset` frees
    decoded data and textures was not verified. A string passed to
    `img()` that parses as a URL becomes `Resource::Uri`
    (`src/elements/img.rs`).
19. **Two different `ListState`s.** `gpui::ListState` is the
    variable-height list; `gpui_component::list::ListState<D>` is the
    delegate-driven widget. Use the full path when both are in scope.
20. **Test helpers need `test-support`.** `TestAppContext` and
    `VisualTestContext` exist only with `gpui`'s `test-support` feature:
    `gpui = { workspace = true, features = ["test-support"] }` as a
    dev-dependency (`src/app.rs`).
21. **GPUI's macros emit literal `gpui::` paths.** `derive(Action)`,
    `actions!` and `#[gpui::test]` expand to `gpui::Action`,
    `gpui::private::serde_json` and so on, so the calling crate needs a
    direct dependency named `gpui`; a re-export such as
    `use my_ui::gpui;` is not the pattern. A crate that depends on the
    `gpui-kit` umbrella gets `gpui_kit::` paths instead
    (`gpui-pre-macros/src/gpui_pre_facade_paths.rs`); do not add
    `gpui-kit` to a workspace that depends on `gpui` directly.
22. **Data actions need the same `schemars` major as GPUI.** The derive
    calls `<Self as gpui::private::schemars::JsonSchema>`; gpui-pre
    0.3.14 uses schemars 1.0 (`gpui-pre-macros/src/derive_action.rs`).
23. **A shrunk image aliases.** gpui 0.3.0 uploads an image to its
    sprite atlas at its own size with one mip level, and samples it once
    per screen pixel, bilinearly (`MipLevels: 1` in
    `gpui_renderer_d3d11`'s `directx_atlas.rs`, `mip_level_count: 1` in
    `gpui_renderer_wgpu`'s `wgpu_atlas.rs`). Drawn at less than about
    half its size, thin lines and edges break into stairs. Resize on the
    CPU to the device pixels the element covers and paint that with
    `Window::paint_image` from a `canvas`, which knows its bounds; it
    snaps each edge with `round_half_toward_zero(logical * scale)`.
    `RenderImage` holds BGRA, straight alpha. SVGs and glyphs are
    rasterized at device size and need none of this.

## Reviewing a GPUI change

Before calling a view, binding or test finished, check it against the
project's rules, the patterns above, and these, which reviews miss most:

- No handler or `render` filters, ranks, sorts, applies a threshold or
  decides whether something is sent or shown, unless the project allows
  it; branching on a returned answer to render it is fine.
- A layout change, dock toggle or focus move goes through the layout
  model, with no fallback in the view.
- Every new behaviour has an action and a binding; every new structural
  control has its ID, role, label and `accessibility_id`, none carrying
  a user identifier.
- Stored `Task`s and `Subscription`s are kept in fields, not dropped.
- Adapted code keeps its notices and names its origin.
- Each GPUI call was checked against the pinned source, and the tests
  assert on application state rather than on pixels.

## References

Read only the file the task needs. Each is self-contained; a sibling it
names is also listed here.

- [references/versions-and-sources.md](references/versions-and-sources.md):
  load before adding or bumping GPUI or gpui-component, choosing a GPUI
  distribution or checking a licence, or when an API is not where this
  skill says; it shows how to find the source file for an API.
- [references/elements-and-views.md](references/elements-and-views.md):
  load when writing views and entities, starting the app, styling a
  `div`, using `uniform_list` or the `list`/`ListState` chat-style list,
  showing images, or reconciling views from a layout model.
- [references/actions-and-keymaps.md](references/actions-and-keymaps.md):
  load when defining actions, key bindings or contexts, writing
  predicates, reasoning about dispatch order or multi-stroke sequences,
  using the which-key and palette APIs, or writing a user keymap loader
  and its JSON Schema.
- [references/focus-and-a11y.md](references/focus-and-a11y.md): load
  when touching focus, tab order, focus styling, directional focus or
  focus traps, AccessKit roles and properties, `accessibility_id`s, or
  announcements.
- [references/async-and-tokio.md](references/async-and-tokio.md): load
  when spawning tasks, using the `gpui_tokio` bridge, draining backend
  channels, or applying `VectorDiff` batches to a list.
- [references/testing.md](references/testing.md): load when writing a
  `#[gpui::test]`, simulating keys and actions, using the deterministic
  clock, testing appearance, building a backend fake, or asserting on
  accessibility and semantic snapshots.
- [references/gpui-component.md](references/gpui-component.md): load
  when using any gpui-component or gpui-base widget (`Root`, inputs and
  a send-on-enter composer, theme, `Command`, `Kbd`, the dock data
  model), and before adopting one, for what to avoid.
