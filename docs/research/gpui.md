# Research: gpui (2026-11-28)

> Research record made on 2026-11-28 by a research agent, before the
> design docs were written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## GPUI for the kyubi Matrix client: research report (as of 2026-11-28)

Snapshot points. Unless noted, all API claims were read from source at
these points:

- **zed-industries/zed `main`**:
  `ec7624f16526fe9756bcb9e097e6a38c4d919d23`. The Zed release tag
  `v1.30.2` is `610ea4b8…`.
- **longbridge/gpui-kit `main`**:
  `1c59d661e04f95ffa6afa7f751675118689bec63`.
- **Published-crate spot checks**: I grepped the published `.crate`
  tarballs of `gpui-pre 0.3.14`, `gpui-unofficial 1.30.2` and
  `gpui 0.2.2`.

Evidence labels used throughout:

- **[V]**: read in source or official metadata.
- **[S]**: search snippet only.
- **[I]**: inferred.

---

### 1. How to depend on GPUI today

#### 1.1 The official `gpui` crate on crates.io is stale [V]

- The latest release is `gpui 0.2.2`, published 2025-10-22. Releases
  0.2.0 (2025-10-09) and 0.2.1 (2025-10-14) came just before it. Its
  license is Apache-2.0 and its owners are Zed staff plus the
  `github:zed-industries:crates-io` team.
- `crates/gpui/Cargo.toml` on Zed `main` still says `version = "0.2.2"`.
  Nothing has been republished in 13 months.
- Since then, `main` has split platform code into separate crates:
  `gpui_platform`, `gpui_windows`, `gpui_linux`, `gpui_macos`,
  `gpui_wgpu`, `gpui_web`, `gpui_ios` and `gpui_apple`.
- The official README now tells users to depend on `gpui` plus
  `gpui_platform` and to start with
  `gpui_platform::application().run(...)`. However,
  **`gpui_platform` does not exist on crates.io**, so the official
  README instructions only work as a git dependency.
- I grepped the published `gpui 0.2.2` tarball:
  - It **lacks AccessKit entirely**: no `accesskit`, no `.role()`, no
    `Application::new_inaccessible`.
  - It also lacks `ListState::set_follow_mode` and
    `App::set_window_appearance`.
  - It does have `observe_window_appearance`, `EntityInputHandler`,
    `splice_focusable`, `ListAlignment::Bottom` and `focus_next`.
- **Do not build on 0.2.2.**

#### 1.2 Three ways to get current GPUI [V]

| Option | What it is | Cadence | Publisher |
|---|---|---|---|
| **Git dep** on `zed-industries/zed` (`gpui`, `gpui_platform`, optionally `gpui_tokio`) | Upstream, official | Continuous; Zed ships weekly stable and preview tags (`v1.30.2` and `v1.31.0-pre`, both 2026-11-25) | Zed Industries |
| **`gpui-pre`** 0.3.x plus `gpui-pre-platform`, `-windows`, `-linux`, `-macos`, `-wgpu`, `-web`, `-macros`, `-sum-tree`, `-scheduler`, … | Weekly snapshot of Zed `main`. The crate description names the commit, e.g. `0.3.14` = "snapshot of zed@f126950", published 2026-11-23 | Roughly every Monday at 00:30 UTC since 0.3.0 on 2026-09-03 (one week skipped in mid-October) | Single crates.io user **`huacnlee`** (the gpui-kit maintainer). `trustpub_data: null`, so no trusted publishing |
| **`gpui-unofficial`** 1.x plus `gpui-platform-gpui-unofficial`, … | Automated republish of each **Zed release tag**; the version mirrors the Zed tag (`1.30.2` = Zed `v1.30.2`, 2026-11-25) | Every Zed release; CI polls every 6 h | `gpui-archipelago` org (owners `iamnbutler`, `Vanuan`, plus a team). It states it is not affiliated with Zed |

Other variants:

- `gpui-ce` 0.3.0 is a community fork from a single owner.
- `gpui-fast` 0.1.19 is Longbridge's fork with rendering and layout
  optimizations.
- `parallax-gpui` is another snapshot family.

Avoid these unless there is a specific reason.

`gpui-pre` uses `[lib] name = "gpui"`, so code still says `use gpui::*`
[V]. The usual alias is
`gpui = { package = "gpui-pre", version = "=0.3.14" }`, which gpui-kit's
own workspace uses.

#### 1.3 Licensing [V]

- **Apache-2.0 crates** (each has `LICENSE-APACHE` in Zed): `gpui`,
  `gpui_macros`, `gpui_platform`, `gpui_windows`, `gpui_linux`,
  `gpui_macos`, `gpui_wgpu`, `gpui_web`, `gpui_ios`, `gpui_apple`,
  `gpui_tokio`, `gpui_util`, `gpui_shared_string`, `sum_tree`,
  `collections`, `refineable`, `scheduler`, `http_client`,
  `reqwest_client`, `util`, `syntax_theme`, `zlog`, `ztracing`, and a
  few cloud and http crates.

- **GPL-3.0-or-later crates**: the other ~218 crates. These include
  everything a Matrix client might be tempted to borrow from:
  - `workspace` (PaneGroup, Pane, Dock)
  - `ui`, `theme`, `theme_settings`
  - `settings`, `settings_content`, `settings_json`, `settings_ui`,
    including `crates/settings/src/keymap_file.rs`, the JSON keymap
    loader
  - `keymap_editor`, `menu`, `picker`, `command_palette`, `which_key`
  - `markdown`, `editor`, `ui_input`, `vim`, `json_schema_store`

  For an Apache/MIT client,
  **read these for ideas only. Do not copy code.**

- The two existing GPUI Matrix clients are also copyleft. **theGrid** is
  GPL-3.0 [V, repo metadata]. **Huddle** is GPL-3.0 [S]. Treat them the
  same way.

- **gpui-kit**: Apache-2.0 software. Its documentation prose is
  additionally CC BY 4.0. It bundles Lucide icons under
  `crates/assets/LICENSE-LUCIDE`.

### 2. Platform support [V]

- **Windows** (`gpui_windows`):
  - Win32 windowing, DirectWrite text, and a Direct3D 11 +
    DirectComposition renderer (`directx_renderer.rs`, `shaders.hlsl`).
  - DirectManipulation for touchpad input and `accesskit_windows`.
  - No cargo features are needed. `gpui_platform` turns on
    `gpui/windows-manifest` on Windows.
- **Linux/FreeBSD** (`gpui_linux`):
  - Separate `wayland` (wayland-client 0.31, wayland-protocols, plus
    plasma and wlr protocols, layer-shell) and `x11` (x11rb 0.13, XIM
    handler) features. Enable at least one.
  - Rendering goes through `gpui_wgpu` (wgpu git rev `cddb2f5d…` with
    Vulkan and GLES).
  - `ashpd` handles XDG portals, `xkbcommon` handles keyboards,
    `accesskit_unix` handles AT-SPI, and `oo7` handles the secret
    service.
  - Headless mode lives in `linux/headless.rs`.
- **macOS**: Metal. Text needs the `font-kit` feature on
  `gpui_platform`; without it no glyphs render. Xcode is required.
- **Also present**: Web/WASM (`gpui_web`) and iOS (`gpui_ios`).
- **Maturity**: Zed itself ships on all three desktop OSes. The weekly
  v1.30 releases are evidence of production use on each.

### 3. Actions, keybindings, dispatch tree, keymaps [V]

- **Defining actions.**
  - `actions!(namespace, [A, B])` creates unit-struct actions named
    `namespace::A`.
  - `#[derive(Clone, PartialEq, serde::Deserialize, schemars::JsonSchema, Action)] #[action(namespace = x)]`
    creates data-carrying actions.
  - `#[action(...)]` options are `name = "…"`, `no_json`, `no_register`,
    `deprecated_aliases = [...]` and `deprecated = "…"`.
  - The `Action` trait provides `name()`, `build(serde_json::Value)`,
    `action_json_schema(&mut SchemaGenerator)`, `deprecated_aliases()`
    and `documentation()`. Doc comments become `documentation()`.
  - The action registry exposes names, aliases, documentation and JSON
    schemas. That is exactly what you need to
    **generate a JSON schema for a user keymap file** and to build a
    command palette.
  - Registering two actions with the same name panics at `App` creation.
  - `register_action!` supports manual implementations.
  - **Pitfall**: `crates/gpui/docs/key_dispatch.md` shows a
    `#[gpui::action]` attribute that **does not exist**. `gpui_macros`
    exports only `derive(Action)`, `register_action`, `test`, `bench`,
    `property_test`, and so on.
- **Binding keys.**
  - `KeyBinding::new("ctrl-k left", action, Some("Pane"))` takes a
    static string and panics on a parse error. Keystrokes separated by
    whitespace form **multi-stroke sequences**.
  - `KeyBinding::load(keystrokes, Box(source: dyn Action), Option<Rc<KeyBindingContextPredicate>>, use_key_equivalents, action_input, cx)`
    is the fallible form for user keymaps. It resolves the
    **`secondary-`** modifier per OS: cmd on macOS, ctrl elsewhere.
  - `cx.bind_keys(...)` and `cx.clear_key_bindings()` manage the set of
    bindings.
  - `Keymap` provides `bindings_for_input`, `bindings_for_action` and
    `possible_next_bindings_for_input`. A binding to
    `null`/`NoAction`/`Unbind` disables lower-precedence bindings. Later
    bindings win.
  - A pending multi-stroke sequence times out after
    `PENDING_INPUT_TIMEOUT = 1s` (in `window.rs`).
  - `Window::pending_input_keystrokes()` and the pending-input observers
    let you build a which-key style hint overlay.
- **Contexts.**
  - `div().key_context("Room")` pushes a `KeyContext`, which can include
    key=value pairs.
  - The predicate language (`KeyBindingContextPredicate`) supports
    identifiers, `a == b`, `a != b`, `!x`, `x && y`, `x || y`, and
    descendant matching `Parent > Child`.
  - `Window::context_stack()` returns the current stack.
    `Window::bindings_for_action(_in)`,
    `highest_precedence_binding_for_action` and `keystroke_text_for`
    support showing shortcuts in menus and tooltips.
    `is_action_available` reports whether an action is currently
    available.
- **Dispatch.**
  - Every frame builds a dispatch tree from the elements, with their
    focus handles, key contexts and action listeners. The key is
    resolved against the context stack along the path from the focused
    node to the root.
  - Listeners run in two phases (`DispatchPhase`): `Capture` runs root
    to focused, and `Bubble` (the default) runs focused to root.
  - Use `on_action` for bubble and `capture_action` for capture.
    `cx.listener(Self::method)` adapts a method into a listener.
  - Inner contexts win: Editor beats Pane, which beats Workspace.
  - Global hooks are `App::on_action`, `App::dispatch_action`,
    `Window::dispatch_action`, `observe_keystrokes` and
    `intercept_keystrokes`.
- **Keymap files.** GPUI has **no keymap file loader**. Zed's
  `KeymapFile` is GPL. Write your own loader: parse JSONC/YAML/TOML into
  context, keystrokes and action-plus-arguments, then call
  `KeyBinding::load`. The action JSON schemas let you validate the
  files.

### 4. Focus and tab order [V]

- **`FocusHandle`.** Create one with `cx.focus_handle()`.
  - Builder methods are `.tab_index(isize)` and `.tab_stop(bool)`.
  - Methods are `.focus(window, cx)` (note the newer two-argument
    signature), `is_focused`, `contains_focused` and `within_focused`.
  - Views implement the `Focusable` trait
    (`fn focus_handle(&self, cx) -> FocusHandle`).
- **On elements**: `.track_focus(&handle)`, `.tab_index(i)`,
  `.tab_stop(b)`, `.tab_group()`, `.focusable()`,
  `.focus_visible(|s| …)` (styles for keyboard focus only), and
  `.key_context(...)`.
- **Moving focus**: `Window::focus_next`/`focus_prev` walk `TabStopMap`
  (`tab_stop.rs`), which orders stops by tab index and nests tab groups.
  There are also `Window::focus(&handle, cx)`, `blur` and
  `disable_focus`.
- **Focus events**: `cx.on_focus`, `on_focus_in`, `on_blur` and
  `on_focus_out`.
- **Examples**: `examples/tab_stop.rs` and `examples/focus_visible.rs`.
- **Lists**: `ListState::splice_focusable` keeps a focused row rendered
  after it scrolls off screen, which matters for keyboard navigation in
  a timeline.
- **Directional pane navigation** (spatial, not tab order) is **not** in
  GPUI. Zed does it in `workspace::PaneGroup::find_pane_in_direction`,
  using bounding-box hit-tests. Section 9 covers this.

### 5. System light/dark appearance and theming [V]

- **Reading the appearance**: `Window::appearance() -> WindowAppearance`
  (`Light`, `VibrantLight`, `Dark`, `VibrantDark`) and
  `App::window_appearance()`.
- **Observing changes**:
  - `Window::observe_window_appearance(|window, cx| …) -> Subscription`.
  - In a view,
    `cx.observe_window_appearance(window, |this, window, cx| …)`.
- **Forcing light/dark**:
  `App::set_window_appearance(Option<WindowAppearance>)`. This is
  macOS-only in effect (`NSApplication.appearance`) and a no-op
  elsewhere. While forced, macOS windows stop tracking the system.
- **Per-platform detection**:
  - Windows reads the initial value via `system_appearance()`. It
    handles `WM_SETTINGCHANGE` with `"ImmersiveColorSet"` in
    `gpui_windows/src/events.rs`, fires the appearance callback, and
    calls `configure_dwm_dark_mode` so the title bar matches.
  - Linux reads `ashpd::desktop::settings::ColorScheme` from the XDG
    Settings portal (`gpui_linux/src/linux/xdg_desktop_portal.rs`) and
    receives change events.
  - Zed's test `test_appearance_change_runs_after_app_update` uses
    `simulate_appearance_change`.
- **Theming**: GPUI has no theme system of its own. Zed's `theme` crate
  is GPL. gpui-component's `Theme`:
  - is a Global with `ThemeMode::{Light, Dark}` only (no "System"
    variant);
  - provides `Theme::change(mode, window, cx)` and
    `Theme::sync_system_appearance(window, cx)`, which prefers
    `window.appearance()` because of a Linux bug (issue #104);
  - provides a JSON `ThemeRegistry` with `watch_dir` hot reload via
    `notify`, plus semantic, color, spacing and motion token APIs.
- **Following the system** [I]: I found no automatic subscription in
  gpui-component's `init` or `Root` (four files grepped). Plan for
  kyubi's config to hold `appearance = "system" | "light" | "dark"`. In
  "system" mode, subscribe to `observe_window_appearance` on each window
  and call `sync_system_appearance`.

### 6. Text input, IME, rich text, images [V]

- **IME.**
  - Implement `EntityInputHandler`: `text_for_range`,
    `selected_text_range`, `marked_text_range`, `unmark_text`,
    `replace_text_in_range`, `replace_and_mark_text_in_range`,
    `bounds_for_range`, `character_index_for_point`, plus optional
    `selection_bounds_for_range`, `text_length_utf16` and
    `accepts_text_input`.
  - Wrap it in `ElementInputHandler::new(bounds, entity)` and register
    it each frame with
    `Window::handle_input(&focus_handle, handler, cx)` during paint.
  - After programmatic edits, call `Window::notify_text_input_changed`
    or `notify_text_selection_changed`.
  - The reference is `examples/input.rs`. Ranges are UTF-16.
  - gpui-base's `InputBaseState` implements `EntityInputHandler`, so its
    Input, Textarea and Editor get IME support (verified in
    `crates/base/src/input/base/state.rs`). It also has `a11y_text.rs`
    and `spelling.rs`.
- **Rich text.**
  - `StyledText::new(text).with_highlights(…)`,
    `.with_default_highlights(…)` or `.with_runs(Vec<TextRun>)` handle
    styled spans.
  - `InteractiveText` adds `on_click(ranges, …)`, `on_hover` and
    `tooltip` for links, mentions and pills. `TextLayout` provides
    hit-testing.
  - The `text!` macro produces an accessible `Text` whose ID is derived
    from the call site (a11y pitfall below).
  - There is no HTML renderer in GPUI. gpui-component ships Markdown and
    HTML rendering (`text` module) and a `highlighter` using tree-sitter
    or syntect. Matrix `formatted_body` HTML needs a sanitizing
    converter into your own span model either way.
- **Images.**
  - `img(source)` takes an `ImageSource`: `Resource(Uri|Path|Embedded)`,
    `Render(Arc<RenderImage>)`, `Image(Arc<Image>)`, or
    `Custom(Arc(source: dyn Fn(&mut Window,&mut App)-)Option<Result<Arc<RenderImage>,_>>>)`.
  - The loader decodes GIF (animated) and WebP. SVG goes through
    resvg/usvg.
  - `.image_cache(&Entity(source: impl ImageCache))` scopes caching.
  - **Privacy pitfall**: a `Resource::Uri` string is fetched through
    `App`'s `HttpClient` (`Application::with_http_client`; the default
    is `NullHttpClient`). Never pass mxc or https URLs to `img()`. Fetch
    authenticated media through matrix-sdk (over Tor when enabled),
    decrypt it, and hand GPUI `ImageSource::Image` or `Render` bytes.
    Leave the HTTP client null so nothing can bypass the proxy.

### 7. Virtualized lists for timelines [V]

- **`uniform_list(id, count, |range, window, cx| Vec<…>)`** handles
  fixed-height rows such as room lists and member lists. Scroll it with
  `UniformListScrollHandle`.
- **`list(ListState, |ix, window, cx| AnyElement)`** handles
  variable-height rows and is the right choice for the timeline. Its
  state is stored in a sum-tree.
  - Construct it with
    `ListState::new(count, ListAlignment::Bottom /* chat log */, overdraw)`.
  - `splice(old_range, new_count)` and `splice_focusable(…)` map
    directly onto matrix-sdk-ui `Timeline` `VectorDiff`s.
  - Other methods: `reset`, `remeasure` and `remeasure_items(range)`
    (for images or link previews that load later),
    `scroll_to_reveal_item`, `scroll_to(ListOffset)`,
    `logical_scroll_top`, `is_scrolled_to_end`, `set_scroll_handler`,
    `item_is_above_viewport`/`below_viewport`, and `bounds_for_item`.
  - **`set_follow_mode(FollowMode::Tail)`** keeps the view pinned to the
    newest message and re-engages when the user scrolls back to the
    bottom. `pause_following_tail` exists too.
  - `set_item_measurement_readiness` defers measuring items until they
    are ready.
  - The module doc warns that rows outside the viewport must not change
    height unless you call splice or remeasure.
- gpui-component adds a 2-D `VirtualList`, a delegate-based `List`, and
  a `MessageScroller` (`message_scroller.rs`) aimed at chat.

### 8. Async, executors, tokio [V]

- **Spawning in GPUI.**
  - `cx.spawn(async move |this: WeakEntity<T>, cx: &mut AsyncApp| …)`
    runs a foreground task on the main thread and returns a `Task<R>`.
  - In a window, use
    `cx.spawn_in(window, async move |this, cx: &mut AsyncWindowContext| …)`.
  - `cx.background_spawn(fut)` (`BackgroundExecutor::spawn`, `Send`
    futures) runs on the thread pool. `spawn_with_priority`,
    `timer(Duration)` and `scoped` are also available.
  - A dropped `Task` cancels its work. Call `.detach()` or
    `.detach_and_log_err(cx)` to keep it running.
  - Entity access from async code is fallible (`this.update(cx, …)?`).
- **tokio.** GPUI's executors are not tokio. matrix-sdk 0.20.0
  (2026-11-25) depends on tokio with `rt`/`rt-multi-thread` on native
  targets, so **you need a tokio runtime**.
  - Zed's Apache-2.0 crate `crates/gpui_tokio/src/gpui_tokio.rs` is the
    bridge. `gpui_tokio::init(cx)` creates a 2-worker multi-thread
    runtime stored as a Global. `init_from_handle(cx, Handle)` lets you
    own the runtime yourself.
  - `Tokio::spawn(cx, fut) -> Task<Result(source: R, JoinError)>` and
    `Tokio::spawn_result` abort the tokio task when the GPUI `Task`
    drops. `Tokio::handle(cx)` returns the runtime handle.
  - **`gpui_tokio` is published neither on crates.io nor in the
    `gpui-pre` family.** It is about 100 lines. Vendor it from Zed with
    its Apache notice (theGrid also vendored it, but take it from Zed,
    not from a GPL repo).
- **Recommended shape** [I]:
  - Run one app-owned multi-thread tokio runtime that holds all
    `matrix_sdk::Client`s, one per account.
  - Each account actor runs sync and the timeline streams on tokio.
  - Stream diffs to the UI over `futures` or async-channel mpsc. A
    `cx.spawn` loop on the GPUI side drains the channel, applies
    `ListState::splice` and calls `cx.notify()`.
  - Never `.await` tokio-only futures (reqwest, tokio IO) directly in
    `cx.spawn`. Wrap them in `Tokio::spawn`.
  - Tor (arti-client) also runs on tokio, so it can share the runtime.

### 9. Accessibility [V for presence, not tested]

- AccessKit integration landed in Zed PR #56065 (2026-05-27). Follow-ups
  added `Application::inaccessible()`/`new_inaccessible` (#57954),
  Settings UI a11y (#59429) and landmarks and menus (#60397,
  2026-07-13).
- Workspace dependencies are `accesskit 0.24`, `accesskit_windows 0.34`,
  `accesskit_macos 0.26` and `accesskit_unix 0.22`.
- **API**:
  - `div().id(..).role(Role::X)`. Only nodes with both a global ID and a
    role are exported. The node ID is derived from `GlobalElementId`, so
    keep IDs stable across frames.
  - `aria_label`, `aria_description`, `aria_keyshortcuts`,
    `aria_selected`, `aria_expanded`, `aria_toggled`, `aria_value`,
    numeric values, `aria_level`, and
    **`aria_position_in_set`/`aria_size_of_set`/`aria_row_index`/`aria_row_count`**.
    The set, position and row properties matter for virtualized
    timelines.
  - `on_a11y_action(AccessibleAction::…)`. `on_click` registers `Click`
    automatically.
  - `Element::a11y_synthetic_children` for custom text widgets.
  - Guide: `crates/gpui/src/_accessibility.rs`. Architecture:
    `crates/gpui/src/window/a11y.rs`. Example: `examples/a11y.rs`.
- **Footgun**: `text!` IDs come from the call site. A
  `.map(|m| text!(m))` gives every row the same ID, and release builds
  silently drop nodes. Use `.with_id(ix)` or wrap each row in
  `div().id(event_id)`.
- **Gap**: core GPUI has no live-region API. gpui-component's
  `live_region.rs` says "GPUI elements cannot mark themselves live" and
  implements `LiveRegion` by writing AccessKit's `live` property (polite
  or assertive). This is what new-message and typing announcements need.
- **Lists** [I]: off-screen virtualized rows are not in the tree.
  Announce position and size yourself.
- gpui-kit claims AccessKit roles, states and actions across its
  components, covered by tests [V, README claim].

### 10. Testing [V]

- **`#[gpui::test]`** provides a deterministic `TestDispatcher`. It
  accepts seeds and iterations, and `#[gpui::property_test]` exists too.
- **`TestAppContext`**:
  - Windows: `add_window`, `add_window_view`, and
    `add_empty_window -> &mut VisualTestContext`.
  - Driving: `run_until_parked`, `dispatch_action(window, A)`,
    `simulate_keystrokes(window, "ctrl-k left")` and `simulate_input`.
  - Environment: `simulate_window_resize`, prompts, displays and scale
    factor. The test window has `simulate_appearance_change`.
- **`VisualTestContext`** (in `app/test_context.rs`) is a window-scoped
  test context on the mocked `TestPlatform`. It works on every OS and
  offers `simulate_keystrokes`, `simulate_input`, mouse and modifier
  simulation, `simulate_resize` and `simulate_close`.
- **`VisualTestAppContext`** (`app/visual_test_context.rs`) is a
  separate type. It uses **real macOS rendering** with off-screen
  windows for screenshot tests.
- gpui-kit adds headless UI integration testing that includes a11y
  assertions (`crates/kit/src/test`).
- **Pitfall** [I]: tokio tasks are not run by the deterministic
  dispatcher. Put the Matrix layer behind traits or channels so UI tests
  use fakes, and test matrix-sdk code under `#[tokio::test]`.

### 11. Component libraries

#### 11.1 gpui-kit, formerly gpui-component [V]

- **Repo**: `longbridge/gpui-kit`, which `gpui-component` now points to.
  About 21.5k stars.
- **Crates** (weekly-ish, mostly Mondays):
  - `gpui-kit` 0.11.0, released 2026-11-23. It is the umbrella crate and
    re-exports gpui.
  - `gpui-component` 0.11.0: styled components.
  - `gpui-base` 0.11.0: unstyled behavior.
  - `gpui-kit-assets`: Lucide icons.
  - Also `gpui-shell` (JS extensions), `gpui-webview` and `gpui-fps`.
- **Version of record**: crates.io 0.11.0. README snippets mention both
  0.7 and 0.12, because `main` is ahead.
- **GPUI pin**: `gpui-component 0.11.0` depends on
  **`gpui-pre =0.3.14`**, an exact pin.
  - 0.5.1 (2026-02-05) was the last version on `gpui ^0.2.2`. 0.6.0
    (2026-09-03) moved to `gpui-pre ^0.3.1`.
  - A caret-pinned snapshot broke downstream builds (#3156), which led
    to the exact pin. Upgrades therefore happen in lockstep with
    gpui-kit.
  - The optional `gpui-fast` feature swaps the backend.
- **Components that matter here**:
  - Input, Textarea and Editor (IME, LSP, tree-sitter).
  - List, VirtualList and Table.
  - Dock, Resizable, Tabs, Sidebar and Command.
  - Menu, Dialog, Sheet, Popover, Tooltip, Kbd, Avatar, Bubble, Message,
    `MessageScroller` and Notification.
  - Settings UI (`setting`), Markdown/HTML text, and `LiveRegion`.
  - `TitleBar` and `WindowBorder`, themes with a JSON registry,
    `rust-i18n`, and AccessKit.
- **Dock design**, in `gpui-base::dock`:
  - The layout is a **pure-data `PaneTree`** with stable
    `NodeId`/`PanelId`, `Split` and `Tabs` containers, and no leaf
    variant.
  - Edits are `insert_panel`, `remove_panel`, `move_panel`, `split`,
    `set_active` and `set_sizes`, each returning `EditResult`.
    `normalize` is idempotent.
  - `DockArea` projects the tree into entities (center plus left, right
    and bottom docks) and serializes it with `DockAreaState` and a
    `PanelRegistry`.
  - Rendering is pluggable via `DockAreaRenderer` and
    `TabGroupRenderer`. The component `Panel` trait adds `tab_name`,
    `title`, `toolbar_buttons`, `dropdown_menu` and zoom.
  - Keyboard support is thin. The only actions are
    `dock::{ToggleZoom, ClosePanel}`, plus focus moving to a fallback
    panel when one closes. **There is no "focus pane
    left/right/up/down", "split", "move panel" or "resize" action.** You
    would add them on top of the public edit API.
  - The entity-free tree is a good target for Verus-style invariants
    (well-formed tree, normalization idempotent, every panel in exactly
    one Tabs node) [I].

#### 11.2 Other libraries

`gpuikit`, `herogpui`, `gpui-widgets`, `gpui-router`/`gpui-navigator`,
`native-theme-gpui` and `gpui-bidi` exist on crates.io [S, name and
version only]. None of them has gpui-kit's breadth.

### 12. Zed's workspace as a tiling reference [V, GPL: read only]

- **`crates/workspace/src/pane_group.rs`**:
  - `PaneGroup { root: Member }`, with
    `enum Member { Axis(PaneAxis), Pane(Entity<Pane>) }`.
  - `PaneAxis { axis, members: Vec<Member>, flexes: Arc<Mutex<Vec<f32>>>, bounding_boxes }`.
  - Operations: `split(old, new, SplitDirection)`, `remove`, `resize`,
    `swap`, `move_to_border`, `reset_pane_sizes` and `invert_axies`.
  - **`find_pane_in_direction`** projects a point just past the active
    pane's bounding box (by `HANDLE_HITBOX_SIZE`) and calls
    `pane_at_pixel_position`. This is a simple and robust technique for
    keyboard focus moves (vim-style `ctrl-w h/j/k/l`).
  - `SplitDirection::{Up, Down, Left, Right}`.
- **`pane.rs`**: tabbed item container.
- **`dock.rs`**: `Dock`, the `Panel` trait,
  `DockPosition::{Left, Bottom, Right}` and zoom.
- **Persistence**: `persistence.rs` stores layouts in SQLite.
- **Lesson**: Zed's tree holds entities, so layout logic needs an `App`
  to test. The gpui-base approach (data tree plus reconcile) is better
  for kyubi. Write the tree yourself if you want Verus proofs over it.

### 13. Notable apps on GPUI

- **[V]**:
  - Zed (about 95.9k stars).
  - Longbridge Pro (gpui-kit README).
  - **theGrid**, a GPL-3 Matrix client with multi-account, E2EE, spaces
    and Element Call. It uses `gpui-unofficial 1.11`, matrix-sdk 0.19,
    and a vendored `gpui_tokio` crate in its workspace.
- **[S]**:
  - Matrix clients: Huddle (GPL-3, threads and calls) and Rivet (AGPL,
    gpui-component).
  - Other: coop (nostr), Quill (Telegram, GPUI Kit), Matty (Mattermost),
    Loungy, hummingbird, Sonora, zedis, GitComet and Cap.
  - The catalogue is `zed-industries/awesome-gpui`.

### 14. Recommended dependency strategy

1. **Choose one GPUI source.** gpui-component pins `gpui-pre =0.3.14`,
   and Cargo will not unify a `gpui-pre` graph with a git or
   `gpui-unofficial` gpui. Two `gpui` crates means two incompatible
   `Entity` and `App` types.
   - **Option A, recommended for speed**:
     `gpui-kit`/`gpui-component 0.11` with its pinned `gpui-pre 0.3.14`
     and `gpui-pre-platform`. Write the `gpui` alias yourself with the
     exact same pin. Bump only when gpui-kit bumps.
   - **Option B, recommended if supply chain matters more**: GPUI from a
     pinned git `rev` of `zed-industries/zed`, or `gpui-unofficial`
     matched to a Zed release tag. Write your own components, borrowing
     gpui-base and gpui-component source under Apache-2.0 with
     attribution, in the "own your component source" model the gpui-kit
     README endorses.
   - **For kyubi**: start with A, behind a thin `kyubi_ui` facade crate.
     Keep the option to fork gpui-base pieces (dock tree, input) into
     the repo later.
2. **Supply chain for a privacy client.**
   - `gpui-pre` is republished by one individual without trusted
     publishing. `gpui-unofficial` comes from a third-party org.
   - Run `cargo vet`/`cargo deny`, commit `Cargo.lock`, and check that
     the snapshot's commit hash (in the crate description) matches
     upstream.
   - Option B reduces trust to Zed Industries plus git.
3. **Vendor `gpui_tokio`** from Zed (Apache-2.0) into
   `crates/gpui_tokio`, and own the tokio runtime (`init_from_handle`).
4. **Own the keymap and settings layer.** Use `KeyBinding::load` plus
   the action JSON schemas. Never copy Zed's GPL `settings` or
   `keymap_file`.
5. **Media through matrix-sdk only.** Keep GPUI's `HttpClient` null and
   use `ImageSource::Image`/`Custom`.

### 15. Pitfalls

- **Toolchain**:
  - Local Rust is **1.90.0**.
  - Current stable is **1.100.1** (2026-11-25), and Zed's
    `rust-toolchain.toml` pins **1.100.0**.
  - **matrix-sdk 0.20.0 declares `rust-version = 1.96`**.
  - The GPUI README says "use the latest stable Rust". The workspace
    needs a newer toolchain, ideally pinned via `rust-toolchain.toml`. I
    did not change anything.
  - Verus ships its own pinned toolchain, so check compatibility
    separately.
- **Workspace patches**: Zed's root `Cargo.toml` has `[patch.crates-io]`
  entries for `async-task` (a waker-identity fix GPUI depends on),
  `calloop`, `notify`, `cpal` and others. These do **not** propagate to
  a git-dependency consumer, so you build against crates.io
  `async-task`. Consider copying the relevant patches.
- **Fast-moving API**: GPUI is pre-1.0 in API terms. Recent breaks
  include the platform split, `FocusHandle::focus(window, cx)`, and
  `AsyncFnOnce`-based `spawn`. Pin exactly and budget for weekly churn.
- **Stale docs**: the `#[gpui::action]` attribute is documented but does
  not exist. Much of the documentation still lives only in Zed's source
  and Discord.
- **a11y IDs**: duplicate `GlobalElementId`s silently drop nodes in
  release builds. There is no core live-region API, and off-screen
  timeline rows are invisible to screen readers.
- **Test determinism**: tokio work escapes `run_until_parked`.
- **Multi-stroke timeout**: the 1 s pending timeout is a crate constant
  and not configurable.
- **Linux appearance**: use `window.appearance()` rather than
  `cx.window_appearance()` (gpui-kit #104).
- **Windows**: `App::set_window_appearance` is a no-op there. When the
  user forces dark mode against a light system, title-bar dark mode
  follows the system, not the app [V for no-op; I for chrome effect].

## Key facts

- Official gpui on crates.io is 0.2.2 (2025-10-22), Apache-2.0; Zed main
  still says version 0.2.2 and has not republished. The 0.2.2 tarball
  contains no accesskit, no set_follow_mode, no set_window_appearance.
  (read-source-or-docs) <https://crates.io/api/v1/crates/gpui> ;
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/Cargo.toml>>
- gpui_platform (required by the current README:
  gpui_platform::application()) is not published on crates.io under that
  name; current GPUI needs a git dep or a snapshot family
  (gpui-pre-platform / gpui-platform-gpui-unofficial).
  (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md>
- gpui-pre 0.3.14 (2026-11-23) is a weekly snapshot of zed@f126950,
  published by single crates.io user huacnlee with no trusted-publishing
  data; lib name is `gpui`; companion crates
  gpui-pre-platform/-windows/-linux/-macos/-wgpu exist; no
  gpui-pre-tokio. (read-source-or-docs)
  <https://crates.io/api/v1/crates/gpui-pre>
- gpui-unofficial 1.30.2 (2026-11-25) republishes GPUI at each Zed
  release tag (version mirrors tag), maintained by gpui-archipelago, not
  affiliated with Zed. (read-source-or-docs)
  <https://github.com/gpui-archipelago/gpui-unofficial>
- gpui-component 0.11.0 / gpui-kit 0.11.0 / gpui-base 0.11.0
  (2026-11-23, Apache-2.0, repo longbridge/gpui-kit) depend on gpui-pre
  =0.3.14 (exact pin); 0.5.1 was the last on gpui ^0.2.2.
  (read-source-or-docs)
  <https://crates.io/api/v1/crates/gpui-component/0.11.0/dependencies> ;
  <https://github.com/longbridge/gpui-kit/blob/main/Cargo.toml>>
- Apache-2.0 Zed crates include gpui, gpui_platform, gpui_windows,
  gpui_linux, gpui_macos, gpui_wgpu, gpui_tokio, sum_tree, refineable,
  scheduler; workspace, ui, theme, settings (incl. keymap_file.rs),
  menu, picker, markdown, editor are GPL-3.0-or-later.
  (read-source-or-docs)
  <https://github.com/zed-industries/zed/tree/main/crates>
  (LICENSE-APACHE / LICENSE-GPL per crate)>
- Windows backend uses Win32 + DirectWrite +
  Direct3D11/DirectComposition and accesskit_windows; Linux uses
  wayland/x11 features with gpui_wgpu (wgpu) rendering, ashpd portals,
  accesskit_unix; macOS uses Metal and needs font-kit for glyphs.
  (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui_windows/Cargo.toml> ;
  <https://github.com/zed-industries/zed/blob/main/crates/gpui_linux/Cargo.toml>>
- Actions: actions!(ns,[..]) and #[derive(Action)]
  with #[action(namespace, name, no_json, no_register,
  deprecated_aliases, deprecated)]; Action trait exposes
  build(serde_json::Value), action_json_schema, documentation. The
  documented #[gpui::action] attribute does not exist in gpui_macros.
  (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/action.rs> ;
  <https://github.com/zed-industries/zed/blob/main/crates/gpui_macros/src/gpui_macros.rs>>
- KeyBinding::new(&'static str, action, Option<&str>) panics on parse
  error; KeyBinding::load(keystrokes, Box(source: dyn Action),
  Option<Rc<KeyBindingContextPredicate>>, use_key_equivalents,
  action_input, cx) is fallible and resolves `secondary-`;
  whitespace-separated keystrokes form multi-stroke sequences with
  PENDING_INPUT_TIMEOUT = 1s. (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/keymap/binding.rs> ;
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/window.rs>>
- DispatchPhase::Capture runs keyboard listeners root->focused, Bubble
  (default) focused->root; key contexts via .key_context(); predicates
  support identifiers, ==, !=, !, &&, ||, and descendant `>`.
  (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/window.rs> ;
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/keymap/context.rs>>
- Window::observe_window_appearance /
  Context::observe_window_appearance(window, cb) and
  Window::appearance() -> WindowAppearance;
  App::set_window_appearance(Option<_>) is macOS-only (no-op elsewhere).
  Windows reacts to WM_SETTINGCHANGE 'ImmersiveColorSet'; Linux reads
  XDG portal ColorScheme via ashpd. (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/window.rs> ;
  <https://github.com/zed-industries/zed/blob/main/crates/gpui_windows/src/events.rs> ;
  <https://github.com/zed-industries/zed/blob/main/crates/gpui_linux/src/linux/xdg_desktop_portal.rs>>
- IME: implement EntityInputHandler, wrap in ElementInputHandler,
  register with Window::handle_input(&focus_handle, handler, cx) during
  paint; UTF-16 ranges. (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/input.rs>
- ListState::new(count, ListAlignment::Bottom, overdraw) supports
  splice, splice_focusable, remeasure_items, scroll_to_reveal_item,
  set_follow_mode(FollowMode::Tail); present in gpui-pre 0.3.14 and
  gpui-unofficial 1.30.2 tarballs. (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/elements/list.rs>
- img() with a URI string fetches via App's HttpClient (default
  NullHttpClient, set via Application::with_http_client);
  ImageSource::Image/Render/Custom accept in-memory images.
  (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/elements/img.rs> ;
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/app.rs>>
- gpui_tokio (Apache-2.0, unpublished): init(cx) builds a 2-worker tokio
  runtime as a Global; init_from_handle(cx, Handle);
  Tokio::spawn/spawn_result return gpui Task and abort the tokio task on
  drop. (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui_tokio/src/gpui_tokio.rs>
- matrix-sdk 0.20.0 (2026-11-25) declares rust-version 1.96 and depends
  on tokio ^1.54.1 with rt/rt-multi-thread on native targets.
  (read-source-or-docs)
  <https://crates.io/api/v1/crates/matrix-sdk/0.20.0/dependencies>
- Local toolchain is rustc 1.90.0; current stable is 1.100.1
  (2026-11-25); Zed pins channel 1.100.0. (read-source-or-docs)
  <https://static.rust-lang.org/dist/channel-rust-stable.toml> ;
  <https://github.com/zed-industries/zed/blob/main/rust-toolchain.toml>>
- AccessKit support landed in Zed PR #56065 (2026-05-27); API:
  div().id().role(Role), aria_* setters incl.
  position_in_set/size_of_set, on_a11y_action, a11y_synthetic_children,
  Application::new_inaccessible; text! IDs derive from call site; no
  core live-region API. (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/_accessibility.rs> ;
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/elements/div.rs>>
- gpui-component provides LiveRegion that writes AccessKit `live`
  because 'GPUI elements cannot mark themselves live'.
  (read-source-or-docs)
  <https://github.com/longbridge/gpui-kit/blob/main/crates/component/src/live_region.rs>
- Testing: #[gpui::test], TestAppContext (add_window, run_until_parked,
  simulate_keystrokes, dispatch_action), VisualTestContext
  (window-scoped, mocked platform); separate VisualTestAppContext uses
  real macOS rendering for screenshots. (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/app/test_context.rs> ;
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/app/visual_test_context.rs>>
- gpui-base dock: pure-data PaneTree (NodeId/PanelId stable; Split/Tabs)
  with insert_panel/remove_panel/move_panel/split/set_active/set_sizes,
  idempotent normalize, DockArea reconcile + DockAreaState
  serialization; only dock actions are ToggleZoom and ClosePanel; no
  directional pane navigation. (read-source-or-docs)
  <https://github.com/longbridge/gpui-kit/blob/main/crates/base/src/dock/mod.rs> ;
  <https://github.com/longbridge/gpui-kit/blob/main/crates/base/src/dock/layout/edit.rs> ;
  <https://github.com/longbridge/gpui-kit/blob/main/crates/component/src/dock/mod.rs>>
- Zed PaneGroup { root: Member }, enum Member { Axis(PaneAxis),
  Pane(Entity<Pane>) }, find_pane_in_direction hit-tests a point just
  past the active pane's bounding box (GPL). (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/workspace/src/pane_group.rs>
- Zed workspace [patch.crates-io] includes async-task (waker identity
  fix), calloop, notify, cpal; these do not apply to git-dependency
  consumers. (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/Cargo.toml>
- theGrid is a GPL-3.0 GPUI Matrix client using gpui-unofficial 1.11,
  matrix-sdk 0.19 and a vendored gpui_tokio crate. (read-source-or-docs)
  <https://github.com/theCheeseboard/theGrid/blob/master/Cargo.toml>
- Huddle (GPL-3) and Rivet (AGPL) are other GPUI Matrix clients;
  awesome-gpui lists many apps (coop, Quill, Loungy, hummingbird, zedis,
  Cap). (search-snippet-only)
  <https://github.com/zed-industries/awesome-gpui>
- gpui-component Theme has ThemeMode::{Light,Dark} and
  Theme::sync_system_appearance(window, cx); no automatic
  observe_window_appearance subscription found in init/root (app must
  subscribe). (inferred)
  <https://github.com/longbridge/gpui-kit/blob/main/crates/component/src/theme/mod.rs>

## Open questions

- GPUI has no published MSRV; the minimum Rust for gpui-pre 0.3.14 /
  gpui-unofficial 1.30.2 is unverified (Zed pins 1.100.0). The workspace
  must move off 1.90 anyway because matrix-sdk 0.20 needs 1.96; whether
  Verus's pinned toolchain can coexist is unverified.
- Will Zed Industries resume official crates.io releases of
  gpui/gpui_platform? No statement was found; current reality is
  snapshots or a git dependency.
- How screen readers handle off-screen virtualized timeline rows with
  GPUI AccessKit (aria_position_in_set/size_of_set exist but behavior
  with NVDA/Orca/VoiceOver was not tested).
- Does gpui-kit (or the app) automatically follow system appearance
  changes anywhere? Only four files were grepped; assume the app must
  subscribe.
- Whether a git-dependency build of GPUI is affected in practice by
  missing Zed [patch.crates-io] entries (notably async-task waker fix)
  was not tested.
- GitHub API rate limit prevented checking gpui-kit dock keyboard
  features beyond grep of source; no build of any option was attempted
  on Windows.
