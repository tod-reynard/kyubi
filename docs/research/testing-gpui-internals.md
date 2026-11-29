# Research: agent-driven testing, gpui-internals (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Scope and evidence

Sources read (nothing was built or run):

- The published **gpui-pre 0.3.14** crate (described as the "gpui-pre
  snapshot of zed@f126950"), plus gpui-pre-platform, -windows, -linux,
  -macos, -wgpu and -web 0.3.14 from crates.io.
- **Zed main @ ec7624f1** (2026-11-28), as a sparse clone.
- **longbridge/gpui-kit main @ 1c59d661** (2026-11-28), plus the
  published gpui-kit 0.11.0 and gpui-base 0.11.0 crates.

Local copies were kept in a temporary scratch directory during the
research and are not part of the repository.

How findings are labelled:

- **Verified** means I read it in source. It does not mean I ran it.
- **Inferred** means it is reasoned from source but not confirmed.

The snapshot and main match for this topic. These files are
byte-identical between gpui-pre 0.3.14 and main (verified with
`diff -rq`):

- `app/test_context.rs`, `visual_test_context.rs`,
  `headless_app_context.rs`, `test_app.rs`
- `window/a11y.rs`, `a11y/debug.rs`, `inspector.rs`
- `platform/test/*`
- `gpui_platform.rs`

`window.rs` and `app.rs` differ, but `App::debug_state` exists in both.

## Bottom line

1. GPUI gives kyubi a strong, deterministic, in-process UI test harness
   that works on Windows: `TestAppContext`/`VisualTestContext`,
   `#[gpui::test]` seeds, `property_test`, and simulated keystrokes and
   actions. Agents can write and run these with `cargo test` (or
   nextest).

2. GPUI has no element query engine. The only built-in lookup is
   `debug_bounds(selector)`. gpui-kit's `gpui_kit::test` (built on
   gpui-base's public-API observer) adds find-by-id, find-by-label and
   find-by-role. It works on Windows under gpui-pre.

3. GPUI's own AccessKit tree is
   **not built in `TestAppContext` under gpui-pre**, so
   `Window::debug_a11y_tree_json()` returns `None` there. gpui-kit's
   AccessKit-JSON tests compile only with its `gpui-fast` engine.

4. Windows has no headless screenshot renderer. A **real** Windows
   window can render itself to an image through
   `Window::render_to_image()` when built with `test-support`.

5. GPUI has every primitive a live automation endpoint needs:
   - `App::build_action(name, Option(source: serde_json::Value))` and
     `all_action_names()` / `action_schemas()`
   - `Window::dispatch_action`, `dispatch_keystroke`, `dispatch_event`
   - `App::windows()`, `available_actions`, `context_stack`,
     `debug_state()`

   Neither GPUI nor Zed ships a remote-control server you can reuse.
   kyubi must build its own small one.

## 1. In-process test harnesses (all verified)

### Contexts

| Context | Platform | Text shaping | Pixels | OS |
|---|---|---|---|---|
| `TestAppContext` / `VisualTestContext` (`#[gpui::test]`) | `TestPlatform`, `TestDispatcher` | `NoopTextSystem` by default; `build_with_text_system(...)` for real shaping | No | All |
| `TestApp` (`app/test_app.rs`, plain `#[test]`, flushes effects after every update) | `TestPlatform` | Optional real | No | All |
| `HeadlessAppContext::with_platform(text_system, assets, renderer_factory)` | `TestPlatform` plus an optional `PlatformHeadlessRenderer` | Real if supplied | Yes, if the renderer is `Some` | Renderer: macOS (Metal), Linux (wgpu) only |
| `VisualTestAppContext` | Real `MacPlatform` with off-screen windows | Real | `capture_screenshot` | `#[cfg(target_os="macos")]` only |

**TestAppContext API** (`test_context.rs`):

- Driving the app: `dispatch_action(window, action)` (runs until
  parked), `simulate_keystrokes(window, "ctrl-k down enter")`
  (space-separated, parsed with `Keystroke::parse_with_os`),
  `simulate_input`, `dispatch_keystroke`, `run_until_parked`,
  `condition`, `notifications`, `events`.
- Platform simulation: windows and resizing, prompt and path answers,
  clipboard, `simulate_display_*`,
  `simulate_window_scale_factor_change`.
- Rendering switches: `skip_drawing`, `disable_accessibility`.
- `VisualTestContext` adds mouse, click, modifier and resize simulation,
  `draw(origin, space, f)`, `simulate_event`, `window_title`, and
  `debug_bounds(&'static str)`.

**Seeds and iterations** (`gpui_macros` docs, `seeds.rs`):

- `#[gpui::test]` supports `seed = N`, `seeds(a,b,..)`,
  `iterations = N`, `retries = N` and `on_failure = "path"`.
- The `SEED` and `ITERATIONS` env vars override these, so one `SEED`
  reproduces a failure.
- Tests can take `StdRng`, and many `&mut TestAppContext` parameters for
  multi-client tests, as Zed's collab tests do.
- `#[gpui::property_test]` wraps proptest. It uses `#[strategy = ...]`
  on arguments, injects the scheduler seed without shrinking it, and
  seeds proptest's RNG from `SEED`.

**Executor controls** (verified):

- `advance_clock`, `allow_parking` and `forbid_parking` exist.
- **Inferred, and important for kyubi:** `TestDispatcher` controls only
  GPUI's executors. Work spawned on tokio (matrix-rust-sdk) is invisible
  to `run_until_parked`. Zed's `gpui_tokio` bridge (Apache-2.0,
  `Tokio::spawn` returns a GPUI `Task`) spawns on a real runtime. No
  `gpui-pre-tokio` crate exists on crates.io. Keep the SDK behind a
  trait and use a fake in UI tests.

**Scene assertions without pixels** (verified, `test-support`):

- `Window::painted_quads()` and `painted_underlines()`.
- `rendered_scene()` is available only with `bench-support`.

## 2. Element lookup and introspection inside GPUI

- **`debug_selector(|| String)`** on interactive elements records bounds
  into `rendered_frame.debug_bounds`. The doc comment says selectors are
  recorded only with
  `any(test, all(debug_assertions, feature="test-support"))` and are a
  no-op otherwise. They are read via `VisualTestContext::debug_bounds`.
  No public `Window` getter exists outside the test contexts (verified).
  There is no lookup by `ElementId` in GPUI itself.
- **Inspector** (`inspector` feature or `debug_assertions`):
  - `Window::toggle_inspector`, `is_inspector_picking`,
    `Inspector::active_element_id`.
  - `InspectorElementId { path: InspectorElementPath { global_id, source_location }, instance_id }`.
  - It is an interactive picker: hover or click selects an element, and
    registered renderers show its state (Zed's `inspector_ui` shows div
    styles). It does not enumerate the tree, so it is not an automation
    API (verified).
- **`App::debug_state() -> serde_json::Value`**: per-window JSON with
  title, bounds, scale, active and visibility state, cached-vs-platform
  values, frame dirty flags and GPU specs, plus displays (verified in
  both the snapshot and main). The docs say the layout is unstable, so
  do not parse it for program logic.
- **Action introspection** (verified): `all_action_names`,
  `action_schemas(generator)`, `action_schema_by_name`,
  `action_documentation`, `Window::available_actions`,
  `bindings_for_action`, `context_stack`, `is_action_available`. Actions
  declared with `actions!`/`#[derive(Action)]` self-register through
  `inventory`.

## 3. AccessKit integration

- Each window owns an `A11y` that builds a `TreeUpdate` per frame
  **only if `active_this_frame`**. That flag comes from an `AtomicBool`
  set by the platform adapter's `A11yCallbacks.activation`, which fires
  when an assistive-technology client connects (verified in `window.rs`
  `draw_roots` and `a11y.rs`).
- `A11yDebug` keeps the last update. `Window::debug_a11y_tree_json()`
  serializes it to pretty JSON:
  - Root and per-node data: `root`, `gpui_focus`,
    `active_descendant_focus`,
    `frame{frame_number, node_count, tab_stop_count, viewport_size,...}`,
    and `nodes`.
  - Each node has `role`, `label`, `value`, `description`, states,
    `on_action`, and so on.
  - Debug builds also include `element_id`, `view` type name and
    `source_location` (verified).
- **`TestWindow` does not override `a11y_init`**, so in `TestAppContext`
  the tree is never activated and `debug_a11y_tree_json()` is `None`
  (verified by source reading). gpui-kit confirms this indirectly: its
  AccessKit-JSON tests (`a11y_text`, `menu_a11y`, `popover_a11y`,
  `live_region`) are
  `#[cfg(all(feature="test-support", feature="gpui-fast"))]`, and they
  re-exec themselves with `GPUI_A11Y_ACTIVE=1`. That variable does not
  appear anywhere in gpui-pre or Zed's gpui.
- Zed uses the same dump in `dev::DumpAccessibilityTree` and
  `dev::CopyAccessibilityTree`. When no AT is connected it prints a
  placeholder that says the tree is only produced once AT is active
  (verified, `crates/zed/src/zed.rs`).
- Inbound actions (`Window::handle_a11y_action`) take this order:
  1. Per-node listeners registered with `on_a11y_action`.
  2. Otherwise `Click` synthesizes mouse down and up at the node's
     centre, and `Focus` focuses the node's `FocusHandle` (verified).
- **Platform adapters** (verified):
  - Windows uses `accesskit_windows::Adapter` on the HWND, which is a UI
    Automation provider.
  - Linux uses `accesskit_unix` (AT-SPI).
  - macOS uses `accesskit_macos`.
  - The a11y code is `cfg(not(wasm))`, so `gpui_web` has no a11y.
- **Inferred:** in the live app on Windows, an out-of-process UIA client
  (Inspect.exe, FlaUI, pywinauto, Appium Windows driver, or UIA-based
  MCP servers) activates the adapter. It can then read the tree and
  Invoke or Focus nodes without screenshots or coordinates. Once
  activated, the in-process `debug_a11y_tree_json()` is also populated.
- Only elements with an id **and** a role become nodes. Bare string
  children are not exposed (verified in the gpui-kit test comment and in
  `A11y::note_focus_without_node`).
- A custom `PlatformWindow` wrapper could call `activation()` itself,
  because `A11yCallbacks` fields are public. That is a deep integration
  and I would not choose it (inferred).

## 4. gpui-kit `crates/kit/src/test` (gpui-kit 0.11.0, verified)

- **What it is.** `gpui_kit::test`, behind the `test-support` feature,
  run with `#[gpui_kit::test]` (a re-export of GPUI's test macro). The
  docs say it does not inspect rendered pixels.
- **API:**
  - `TestWindowExt` on `Window`: `find(id)`, `try_find`, `find_all`,
    `within(id)` for scoping, `render_frame`, `click`, `click_at`,
    `click_with_options`, `right_click`, `double_click`, `hover`,
    `scroll`, `drag`, `drag_to`, `press("ctrl-a")`, `input(text)`.
  - `TestQueryExt`: `elements()`, `find_by_label`, `find_all_by_label`,
    `find_all_by_role(Role)`.
  - `TestEventExt`: low-level pointer and key steps.
  - `TestAppContextExt::wait_for`.
  - `ElementSnapshot` fields: `role`, `path`, `checked`,
    `indeterminate`, `selected`, `expanded`, `value`, `bounds`,
    `visible`, `focused`, `disabled`, `label`, `description`,
    `placeholder`, `text`.
- **How it reads accessibility.** It does **not** read the window's
  AccessKit tree. Elements opt in with `.test_support()` (gpui-base
  `Observed<E>`). In `prepaint`, the wrapper calls the element's public
  `a11y_role()` and `write_a11y_info(&mut accesskit::Node)` into a
  scratch node and stores the facts in element state. It works without
  AT activation, so it works under gpui-pre's `TestPlatform`. The
  gpui-base docs describe this as "built exclusively on public GPUI
  APIs".
- **Windows support.**
  - CI runs `cargo test --workspace` on windows-latest, which covers the
    headless UI integration tests.
  - The `rendering` pixel tests are skipped on Windows. Their `main`
    prints "GPUI does not supply a headless renderer on this platform".
  - Some tests have Windows-specific `cfg` branches.
- **Version note.** Published gpui-kit 0.11.0 `src/` equals main.
  gpui-base 0.11.0's `test_support.rs` differs from main by one small
  focus-reading fix. kyubi already gets gpui-base 0.11.0 through
  gpui-component 0.11.0.

## 5. Capturing a rendered frame to an image (verified)

- `Window::render_to_image()`, under `test-support`, calls
  `PlatformWindow::render_to_image(scene)`. The default bails with "not
  implemented".
- **Windows:** `WindowsWindow` implements it under
  `gpui_windows/test-support`. DirectX renders the scene into the
  window's render target without presenting, copies it to a
  `D3D11_USAGE_STAGING` texture, and converts BGRA to RGBA. This works
  on a real, live window. `HeadlessAppContext` gets nothing on Windows,
  because `current_headless_renderer()` returns `Ok(None)`.
- **macOS:** `MacWindow` goes through Metal. There is also
  `MetalHeadlessRenderer` and
  `VisualTestAppContext::capture_screenshot`.
- **Linux:** `WgpuHeadlessRenderer` serves `HeadlessAppContext`.
  gpui-kit CI installs `mesa-vulkan-drivers` for it. No X11 or Wayland
  window override exists, so a live Linux window cannot self-capture.
- `scap` (`screen-capture` feature) is OS screen capture, which is a
  different thing.

## 6. Headless platforms (verified)

- **Linux:** `gpui_linux::current_platform(headless)`, or the
  `ZED_HEADLESS` env var, gives a `HeadlessConnection`. Its
  `HeadlessWindow`s run layout, text and input but discard drawing.
- **Windows:** `WindowsPlatform::new(true)` uses `NoopTextSystem`, and
  `open_window` errors with "cannot open windows while headless". It
  also starts headless automatically when it cannot show windows, for
  example over SSH.
- Windowing can be switched at runtime (`WindowingRequest`,
  `App::request_windowing`, `examples/toggle_headless.rs`).
- For real Windows glyph metrics in tests, pass
  `gpui_platform::current_platform(false).text_system()`, which is
  DirectWrite (inferred). `DirectWriteTextSystem` itself is not
  exported.
- `gpui_web` would let Playwright drive a canvas, but with no a11y DOM.
  It would also need matrix-sdk on wasm. Not recommended (inferred).

## 7. How Zed tests itself (verified)

- **Unit and integration tests.** `#[gpui::test]` in each crate. Collab
  integration tests use `crates/collab/tests/integration/test_server.rs`
  (`TestServer::start(executor)`, `create_client(cx, name)`, an
  in-process server, a fake LiveKit and a SQLite DB), with
  `#[gpui::test(iterations = 10)]` and several `cx_a..cx_d`. Randomized
  tests live in `random_*_tests.rs`. Windows tests run in CI
  (`run_tests_windows`).
- **Visual regression.** `zed-visual-test-runner`
  (`--features visual-tests`, `UPDATE_BASELINE=1`) is macOS-only because
  it uses `VisualTestAppContext`. Its non-mac `main` prints "only
  supported on macOS".
- **Talking to a running instance.**
  - The CLI uses `ipc-channel`: `IpcHandshake` carrying
    `CliRequest::{Open, SetOpenBehavior, DebugState}`.
  - `zed --debug-state` prints `cx.debug_state()` and deliberately does
    not activate the app.
  - There is no request to dispatch actions, and no remote-control or
    automation server.
  - `zed_actions::remote_debug::{SimulateDisconnect, SimulateTimeout,...}`
    are fault-injection actions, not automation.
- **Agent tooling.**
  - `eval_cli` runs Zed's AI agent headlessly. It does not drive the UI.
  - `crates/context_server/src/listener.rs` has an in-process
    `McpServer`: a socket listener on GPUI's executor, with `add_tool`
    handlers taking `&mut AsyncApp`. It is a good pattern, but it is
    **GPL-3.0-or-later**, so copy the design, not the code.

## 8. A live automation endpoint: what GPUI provides

These are all public APIs:

- **Finding windows:** `App::windows()`, `active_window()`,
  `window_stack()`.
- **Building actions:**
  `App::build_action(name, Option<Value>) -> Result(source: Box(source: dyn Action), ActionBuildError)`.
  The error is `NotFound` or `BuildError`.
- **Dispatching:**
  - `Window::dispatch_action(Box(source: dyn Action), cx)` runs on the
    focused node through `cx.defer`.
  - `FocusHandle::dispatch_action(&dyn Action, window, cx)` targets a
    specific focus handle.
  - `App::dispatch_action(&dyn Action)` targets the active window.
- **Real key paths:**
  `Window::dispatch_keystroke(Keystroke::parse_with_os(s, os)?, cx)`
  goes through the real keymap. `dispatch_event(PlatformInput)` sends
  raw pointer or key input.
- **Synchronizing:** `Window::on_next_frame(cb)` replies after the
  post-dispatch frame.
- **Async plumbing:** `AsyncApp::update` returns `R` directly in this
  snapshot and panics if the app is gone.
  `AnyWindowHandle::update(cx, |_, window, cx| ..)` returns `Result`.
  Use `AsyncWindowContext` per window.

Design sketch (inferred, standard tokio and GPUI usage):

```rust
// behind cargo feature `automation` + env KYUBI_AUTOMATION=<token>
cx.spawn(async move |cx| while let Some(req) = rx.recv().await {   // rx fed by a tokio task on localhost / named pipe
    let r = (|| {
        let action = cx.update(|cx| cx.build_action(&req.name, req.args))?;
        let win = cx.update(|cx| cx.active_window()).context("no window")?;
        win.update(cx, |_, window, cx| {
            window.dispatch_action(action, cx);
            window.on_next_frame(move |w, cx| reply(snapshot(w, cx)));  // kyubi state JSON + w.debug_a11y_tree_json() + render_to_image (test-support)
        })
    })();
}).detach();
```

Endpoint methods:

- `list_actions`, using names, schemas and docs from the registry.
- `dispatch {name, args}`.
- `keys "ctrl-k j"`.
- `snapshot`. Its primary content should be kyubi's own serialized
  state: the tiling layout data, the focused pane and key context
  (`context_stack()`), and the visible rooms and timeline rows. Append
  `debug_state()` and the AccessKit JSON when available.
- `screenshot` (PNG via `render_to_image`, on Windows and macOS only).
- `wait_for {predicate}`.

Expose it as a tiny `kyubi-ctl` CLI and/or an MCP stdio shim. Bind to
localhost with a token. Compile it out of release builds.

## 9. Recommended UI test structure for kyubi

1. **Core crate (no GPUI).** The layout and focus model, plus the action
   reducer, as pure data. Use proptest and the verification work here.
   Most behaviour lives here, so agents get the fastest feedback.
2. **View tests in `TestAppContext`.**
   - One `tests/ui/` crate, or `#[cfg(test)]` modules, with
     `#[gpui::test]` and `gpui::property_test`.
   - A `kyubi_test::App` fixture that installs `gpui_component::init`,
     the keymap and a **fake Matrix service** (trait object; no tokio in
     UI tests).
   - Tests drive the app only through
     `cx.dispatch_action(win, kyubi::FocusNextPane)` and
     `simulate_keystrokes("...")`, which keeps the keyboard-only
     contract honest.
   - Assert on (a) the core state, (b) gpui-kit
     `find`/`find_by_label`/`find_all_by_role` after marking key
     elements `.id(..).role(..).aria_label(..).test_support()`, and (c)
     `debug_bounds` where geometry matters.
   - Add `ITERATIONS=50` CI runs. Report `SEED` on failure.
3. **Keymap completeness test.** Iterate `all_action_names()` and check
   each kyubi action has a binding and docs (`action_documentation`),
   and that `build_action(name, None)` succeeds.
4. **Pixel tests.** Use `HeadlessAppContext` plus
   `current_headless_renderer` on a Linux CI job with Mesa, comparing
   against baselines. They are skipped on Windows. Optionally add a
   Windows-only smoke test that opens a real hidden window and calls
   `render_to_image`. That one is inferred to work and needs a desktop
   session.
5. **Live app.** Build the `automation` feature into dev builds, so
   agents on Windows drive the real binary through `kyubi-ctl`/MCP:
   dispatch by name, read the state snapshot, and take an optional PNG.
   An external UIA client is a second path that needs no app code beyond
   roles and labels.

Enabling `gpui/test-support` (and `gpui_platform/test-support`) in a dev
binary pulls in proptest and other dependencies. The `debug_selector`
docs say test-support can stay on in release without per-frame cost
(verified comment). Keep it in dev builds anyway.

## Third-party options (search-snippet only)

These crates exist on crates.io. I did not check whether they are
compatible with gpui-pre:

- gpui-devtools 0.6.0
- gpui-testing-library 0.1.0 ("query views the way users perceive them")
- gpui-scan 0.1.1

## Key facts

- Test-infrastructure files (test_context.rs, visual_test_context.rs,
  headless_app_context.rs, test_app.rs, window/a11y.rs, a11y/debug.rs,
  inspector.rs, platform/test/*, gpui_platform.rs) are identical between
  gpui-pre 0.3.14 (zed@f126950) and Zed main ec7624f1.
  (read-source-or-docs) (source: diff of crates.io gpui-pre-0.3.14 vs
  zed main crates/gpui/src)
- TestAppContext provides dispatch_action(window, action),
  simulate_keystrokes(window, "space separated"), simulate_input,
  dispatch_keystroke, run_until_parked, disable_accessibility,
  skip_drawing; VisualTestContext adds mouse simulation, draw(),
  simulate_event and debug_bounds(selector). (read-source-or-docs)
  (source: gpui-pre 0.3.14 src/app/test_context.rs)
- #[gpui::test] supports seed, seeds(..), iterations, retries,
  on_failure; SEED and ITERATIONS env vars
  override; #[gpui::property_test] wraps proptest and seeds both
  scheduler and proptest RNG from SEED. (read-source-or-docs) (source:
  zed main crates/gpui_macros/src/gpui_macros.rs; gpui src/seeds.rs,
  src/test.rs)
- The AccessKit tree is only built when the platform adapter's
  activation callback sets the active flag; TestWindow does not override
  a11y_init, so Window::debug_a11y_tree_json() returns None in
  TestAppContext under gpui-pre. (read-source-or-docs) (source: gpui-pre
  src/window.rs draw_roots (~4087-4210), src/window/a11y.rs,
  src/platform/test/window.rs)
- debug_a11y_tree_json serializes the last TreeUpdate to JSON with
  role/label/value/states/on_action per node and, in debug builds,
  element_id, view type name and source_location. (read-source-or-docs)
  (source: gpui-pre src/window/a11y/debug.rs)
- gpui-kit's AccessKit-JSON tests (a11y_text, menu_a11y, popover_a11y,
  live_region) are cfg'd to feature gpui-fast only and use
  GPUI_A11Y_ACTIVE=1, which does not appear in gpui-pre.
  (read-source-or-docs) (source: gpui-kit
  crates/kit/tests/integration/main.rs and a11y_text.rs)
- gpui-kit's test API (TestWindowExt find/within/click/press/input,
  TestQueryExt find_by_label/find_all_by_role, ElementSnapshot) reads
  accessibility facts via an Observed wrapper (.test_support()) calling
  public Element::a11y_role/write_a11y_info into a scratch
  accesskit::Node, so it works without AT activation; CI runs it on
  windows-latest. (read-source-or-docs) (source: gpui-kit
  crates/kit/src/test.rs, test/query.rs,
  crates/base/src/test_support.rs, .github/workflows/ci.yml)
- gpui_platform::current_headless_renderer returns Metal on macOS, wgpu
  on Linux, and Ok(None) on Windows; gpui-kit's rendering test prints
  that GPUI supplies no headless renderer on Windows.
  (read-source-or-docs) (source: gpui-pre-platform 0.3.14
  src/gpui_platform.rs; gpui-kit crates/kit/tests/rendering.rs)
- WindowsWindow implements render_to_image under gpui_windows
  test-support via DirectX render-without-present plus staging-texture
  readback; macOS window also implements it; Linux X11/Wayland windows
  do not. (read-source-or-docs) (source: gpui-pre-windows 0.3.14
  src/window.rs:1046, src/directx_renderer.rs:468; gpui-pre-macos
  src/window.rs:2526; grep of gpui-pre-linux)
- VisualTestAppContext is cfg(target_os = "macos") only; Zed's
  zed-visual-test-runner is macOS-only. (read-source-or-docs) (source:
  gpui-pre src/app.rs mod declarations; zed
  crates/zed/src/visual_test_runner.rs)
- Windows headless platform uses NoopTextSystem and refuses to open
  windows ('cannot open windows while headless'); Linux headless opens
  HeadlessWindows that lay out and take input but draw nothing
  (ZED_HEADLESS env var). (read-source-or-docs) (source:
  gpui-pre-windows src/platform.rs:184-200, 740-750; gpui-pre-linux
  src/linux.rs, src/linux/headless.rs)
- App::build_action(name, Option(source: serde_json::Value)),
  all_action_names, action_schemas, action_documentation,
  Window::dispatch_action (deferred), dispatch_keystroke,
  dispatch_event, available_actions, context_stack and on_next_frame are
  public APIs usable from a live endpoint. (read-source-or-docs)
  (source: gpui-pre src/app.rs:2891-3055, src/window.rs:2915, 3076,
  6068, 6110, 7270-7300; src/action.rs)
- Zed's CLI talks to a running instance via ipc-channel with
  CliRequest::{Open, SetOpenBehavior, DebugState}; --debug-state prints
  App::debug_state JSON; there is no action-dispatch or remote-control
  request. (read-source-or-docs) (source: zed main
  crates/cli/src/cli.rs, cli/src/main.rs,
  crates/zed/src/zed/open_listener.rs)
- Zed has an in-process McpServer (socket listener with AsyncApp tool
  handlers) in crates/context_server, licensed GPL-3.0-or-later; gpui
  itself is Apache-2.0. (read-source-or-docs) (source: zed main
  crates/context_server/src/listener.rs and Cargo.toml)
- Windows platform window wires accesskit_windows::Adapter (UI
  Automation provider); Linux uses accesskit_unix, macOS
  accesskit_macos; a11y code is cfg(not(wasm)). (read-source-or-docs)
  (source: gpui-pre-windows src/window.rs:1082-1120; platform Cargo.toml
  files; gpui window.rs:1764)
- An external UIA client on Windows can activate the AccessKit adapter
  and read/Invoke nodes of the live app, after which in-process
  debug_a11y_tree_json is populated. (inferred) (source: reasoning from
  accesskit_windows adapter wiring and GPUI activation flag)
- GPUI's TestDispatcher does not control tokio tasks, so matrix-rust-sdk
  work on tokio is not awaited by run_until_parked; gpui_tokio spawns on
  a real runtime and no gpui-pre-tokio crate exists on crates.io.
  (inferred) (source: zed crates/gpui_tokio/src/gpui_tokio.rs; crates.io
  API)

## Open questions

- Does Window::render_to_image on a live Windows window (built with
  gpui/test-support and gpui_windows/test-support) work reliably while
  the window is hidden, minimized or occluded? Not tested.
- Can an in-process trick (for example self-sending WM_GETOBJECT on
  Windows) reliably activate the AccessKit adapter so a live endpoint
  can always return debug_a11y_tree_json, or must an external UIA client
  be attached?
- Does gpui-fast's test window, which activates a11y via
  GPUI_A11Y_ACTIVE, offer enough to justify running a subset of kyubi
  tests on the gpui-fast engine, given kyubi targets gpui-pre?
- Are third-party crates gpui-testing-library 0.1.0, gpui-devtools 0.6.0
  and gpui-scan 0.1.1 compatible with gpui-pre 0.3.14? Only their
  crates.io descriptions were seen.
- Does enabling gpui test-support in a dev binary on Windows have any
  side effects beyond extra dependencies (proptest and others) and
  compile time? Inferred safe, not tested.
- How fast and reliable are Windows UIA automation clients (FlaUI,
  pywinauto, UIA-based MCP servers) against a GPUI/AccessKit tree for a
  large virtualized timeline list?
