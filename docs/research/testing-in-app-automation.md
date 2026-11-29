# Research: agent-driven testing, in-app-automation (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Bottom line

kyubi should ship a dev-only `kyubi-automation` crate. It serves a small
line-delimited JSON-RPC protocol over a per-user local socket: a named
pipe on Windows, a Unix domain socket on macOS and Linux. A separate
`kyubi-mcp` binary bridges that socket to MCP over stdio using `rmcp`.
The same protocol also backs a `kyubi-ctl` CLI and a Rust test client.
The agent's primary view is a semantic snapshot that kyubi builds from
its own view models and the verified layout tree, not from pixels or the
AccessKit tree. Every interaction goes through GPUI's action registry by
name.

The current GPUI snapshot already provides most of what this needs:
name-based action building, JSON schemas for actions, focus-context
action lists, keystroke injection, an AccessKit tree with a JSON debug
dump, and `render_to_image` behind `test-support`. Each of these has a
gap, covered below. This is the pattern egui settled on: its upstream
`egui_inspection` crate puts a protocol inside the app, and `egui_mcp`
is the external MCP server that talks to it. Tauri's docs now recommend
the same shape, an embedded WebDriver server inside the app.

Verification labels: **[V]** means I read it in primary source, docs, or
the crates.io API. **[I]** means inferred. **[S]** means seen only in a
search snippet.

## 1. Version facts that pin the design

- **MCP spec.** The current revision is **2026-07-28** [V,
  modelcontextprotocol.io/specification/versioning]. It removes the
  `initialize` handshake: every request declares its version in `_meta`,
  and there is an optional `server/discover` RPC. Streamable HTTP in
  this revision drops the GET stream and protocol-level sessions. Local
  HTTP servers "MUST validate the Origin header", "SHOULD bind only to
  localhost (127.0.0.1)", and "SHOULD implement proper authentication"
  [V, the 2026-07-28 streamable-http page].
- **rmcp.** The latest version is **3.12.0**, published 2026-11-26, with
  MSRV 1.88 [V, crates.io]. The README says it "implements the stable
  MCP 2026-07-28 specification while remaining fully compatible with the
  2025-11-25 release and earlier". `ProtocolVersion::LATEST` is
  `V_2026_07_28` and `LATEST_WITH_INITIALIZE` is `V_2025_11_25` [V,
  rust-sdk main `model.rs`].
  - Transports: `transport-io` (stdio), `transport-child-process`,
    `transport-streamable-http-server` (a Tower service),
    `transport-streamable-http-client-reqwest`, `transport-worker`
    (in-process), and `transport-async-rw`. The last accepts any tokio
    `AsyncRead + AsyncWrite`, so it can run over a named pipe or a Unix
    socket.
  - Legacy HTTP+SSE is deliberately not provided [V, README and
    `async_rw.rs`].
  - rmcp uses `schemars` 1.0, and gpui-pre depends on `schemars ^1.0`.
    Action schemas can therefore pass straight into tool `inputSchema`
    [V, both manifests].
- **GPUI.** gpui-pre is 0.3.14, a snapshot of zed@f126950. Platform
  crates `gpui-pre-{platform,windows,macos,linux}` are also 0.3.14.
  gpui-component 0.11.0 pins `gpui-pre =0.3.14` [V, crates.io]. The
  snapshot pins `accesskit 0.24`, `accesskit_windows 0.34`,
  `accesskit_macos 0.26`, and `accesskit_unix 0.22` [V, zed workspace
  `Cargo.toml` at f126950]. The upstream accesskit is 0.25.2.
- **Agent clients.**
  - Claude Code: `claude mcp add [options] <name> -- <command>` for
    stdio, and
    `--transport http <name> <url> --header "Authorization: Bearer …"`
    for HTTP. `.mcp.json` expands `${VAR}` [V,
    code.claude.com/docs/en/mcp].
  - Codex: `[mcp_servers.<name>]` with `command`/`args`/`env`, or `url`
    plus `bearer_token_env_var`/`http_headers` [V,
    learn.chatgpt.com/docs/extend/mcp?surface=cli, reached through a
    redirect from developers.openai.com/codex/mcp].
  - I could not find which MCP revision either client negotiates (open
    question). Stdio through rmcp covers both revisions, which is
    another reason to prefer the stdio bridge.

## 2. Prior art: what each system teaches

| System | Transport | Ops surface | Determinism | Security | Lesson for kyubi |
|---|---|---|---|---|---|
| **egui_inspection + egui_mcp** [V, crate sources] | TCP 127.0.0.1:5719, request→response, msgpack | GetTree (AccessKit), HandleEvents, Screenshot, Resize. MCP tools: attach, widget_tree, get_widget, click, hover, scroll, drag, type_text, press_key, resize, wait_for, screenshot, batch | `wait_for` polls the tree. Hover is followed by a wait for tooltips | Off unless the cargo feature is on and `EGUI_INSPECTION` is set. A non-loopback bind logs a warning. **No auth** | Closest analogue. Copy the split (in-app protocol, external MCP server), the hex node IDs, and the text truncation (`MAX_TEXT_CHARS=100` with an explicit marker). Add auth. Screenshots need a visible window |
| **Tauri** [V, v2.tauri.app/develop/tests/webdriver, updated 2026-11-25] | WebDriver | Standard WebDriver, `browser.tauri.execute()`, IPC mocking, log capture | WebDriver waits | Plugins are dev-only | Tauri moved from an external `tauri-driver` to an **embedded in-app WebDriver server**, because macOS has no WKWebView driver. Same conclusion as kyubi: put the endpoint inside the app |
| **tauri-plugin-mcp** [S] | stdio MCP → IPC socket or TCP → plugin | Screenshots (full image to disk, thumbnail inline), DOM "map" with element refs, input, log query, dialog stubbing | — | Dev-only capability | Return large screenshots as files plus a small inline image. Stub modal dialogs so they cannot deadlock tool calls |
| **Flutter / Dart MCP server** [V, dart-lang/ai README] | Dart Tooling Daemon over a WebSocket URI that contains a token, VM service | `widget_inspector` (`summaryOnly`), `flutter_driver_command` (tap, enter_text, screenshot, waitFor), `get_runtime_errors`, `hot_reload`, `launch_app`, `get_app_logs` | `set_frame_sync`. **The semantics tree builds only when accessibility is on**, so agents call `set_semantics` | Driver extension behind a compile-time `--dart-define` ("release builds never ship it"). No pixel clicks | Matches GPUI exactly: AccessKit builds only when activated. Gate at compile time, offer a summary mode, and let the agent launch the app and read its logs |
| **Playwright MCP** [V, microsoft/playwright-mcp README] | stdio or HTTP | `browser_snapshot` (accessibility YAML with refs, `depth`, `boxes`), `browser_find` (search the snapshot), click/type by ref, `browser_wait_for` text/textGone, screenshot opt-in. Coordinate clicks only with `--caps=vision` | Auto-waiting, wait_for | Capabilities are opt-in | Make the text snapshot with refs the default and screenshots secondary. Add a cheap `find` |
| **Playwright ariaSnapshot** [V, playwright.dev] | — | YAML `- role "name" [attr]` | — | — | Use this format for kyubi's text snapshot, and for golden snapshot assertions |
| **Electron + Playwright** [V, class-electron] | CDP via node inspect fuse | `evaluate` in main process, dialog stubbing | — | Requires the inspect fuse | Main-process eval is too powerful for kyubi. Use typed ops instead |
| **Neovim** [V, runtime/doc/api.txt] | msgpack-RPC over default socket or named pipe, `--listen`, `--embed` stdio | `nvim_get_api_info` / `--api-info` (self-describing API), `nvim_input` (async keys), `nvim_feedkeys` (blocking), `nvim_exec_lua`, `nvim_get_mode` with `blocking` | Requests processed in order. "Deferred" calls block during modal prompts. `blocking` tells the client why | "localhost TCP sockets are generally less secure than named pipes, and can lead to vulnerabilities like remote code execution" | The best model for a keyboard-only app. Self-describing command registry, keys versus commands as separate ops, a mode/blocking query, and named pipes by default |
| **Emacs server** [V, GNU manual] | Unix socket; on Windows, TCP on a random localhost port | emacsclient eval | — | TCP needs a 64-char auth key written to a server file in `server-auth-dir`. Directory permissions decide who can connect | If TCP is needed, generate a random key and publish it in a per-user, permission-restricted discovery file |
| **Kitty** [V, rc_protocol] | `\eP@kitty-cmd{json}\e\\` over tty or socket | `action`, `ls`, … | async and streaming request IDs | `allow_remote_control=socket-only`. Optional password with X25519 + AES-256-GCM, and a 5-minute timestamp window against replay | Versioned commands (reject a client newer than the server). Request IDs for async ops |
| **WezTerm cli** [V] | Unix socket, `$WEZTERM_UNIX_SOCKET` | list, get-text, send-text, activate-pane, split-pane… | — | Socket permissions | Instance discovery through an env var and a socket path. A CLI as the first client |
| **Zed CLI** [V, zed main `cli.rs`, `windows_only_instance.rs`] | `ipc-channel` handshake on macOS/Linux. Named pipe `\\.\pipe\{id}-Named-Pipe` plus a single-instance mutex on Windows | Open paths/URLs only | — | OS IPC | Zed has no automation surface of its own. Reuse its per-OS IPC choice |
| **VS Code extension tests** [V] | Runs tests inside an "Extension Development Host" | Full API in-process | Mocha | Test instance only | In-process tests are the most reliable tier. kyubi's equivalent is GPUI `TestAppContext` |

Small GPUI-specific attempts already exist: `gpui-mcp` 0.1.0 (a semantic
tree, token, and stdio bridge, with no GPUI dependency, 530 downloads),
`gpui-agentic-http` 0.1.0 (HTTP plus MCP that rebuilds tools from
`GET /`, 11 downloads), and `gpui-testing-library` 0.1.0, which pins
`gpui-pre =0.3.9` and so cannot be used with 0.3.14 [V, crates.io].
Treat them as design references, not dependencies. I saw
`gpui-storybook-mcp`, `rust-use-gpui`, and `gpui-agentation` only in
crates.io search listings [S].

## 3. What GPUI (gpui-pre 0.3.14) gives the endpoint

**Action registry [V, `action.rs` and `app.rs` at f126950, identical on
main]**

- `cx.all_action_names()`
- `cx.action_schema_by_name(name, &mut SchemaGenerator)`, which returns
  `None` for an unknown name, `Some(None)` for an action with no params,
  and `Some(Some(schema))` otherwise
- `cx.action_schemas(gen)`, `cx.action_documentation()`,
  `cx.deprecated_actions_to_preferred_actions()`
- `cx.build_action(name, Option(source: serde_json::Value))`, which
  returns `ActionBuildError::{NotFound, BuildError}`

**Window [V, `window.rs`]**

- `dispatch_action(Box(source: dyn Action), cx)`,
  `is_action_available(&dyn Action, cx)`
- `available_actions(cx)`, which covers the focus path plus global
  listeners
- `context_stack()`, `bindings_for_action`,
  `highest_precedence_binding_for_action`, `keystroke_text_for`
- `dispatch_keystroke(Keystroke, cx) -> bool`, which simulates IME.
  Keystrokes come from `Keystroke::parse("ctrl-k")`
- `focused(cx)`, `on_next_frame(cb)`, `bounds()`

**Caveats [V]**

- `Window::dispatch_action` **defers** through `cx.defer`. It returns
  nothing and targets the focus node *in the rendered frame*.
  `available_actions` and `context_stack` also read `rendered_frame`, so
  they are one frame stale. The endpoint must therefore:
  1. pre-check `is_action_available` and report "not available in this
     context" as an error;
  2. dispatch;
  3. reply only after `on_next_frame` fires, plus kyubi's own state
     revision bump.
- **AccessKit.** GPUI now has a full AccessKit integration
  (`window/a11y.rs`, the `examples/a11y.rs` example, and
  `Window::debug_a11y_tree_json()`). The JSON contains the root,
  `gpui_focus`, frame metadata (frame_number, node_count, viewport,
  scale), and per-node data. In debug builds each node also records its
  view type name and source location. gpui-component 0.11.0 calls
  `.role(...)` 46 times across buttons, inputs, lists, and menus [V].
  However, the tree is built
  **only while assistive technology has activated it**. `draw_roots`
  skips `begin_frame` unless `a11y.is_active()`, and the only writes to
  `active_flag` are inside the platform activation callbacks. I found no
  public force-activate API in gpui-pre or `gpui_windows` [V]. On
  Windows, activation comes from `WM_GETOBJECT` reaching
  `accesskit_windows`.
  - Workarounds: an out-of-process UIA, AX, or AT-SPI query, or an
    in-process `SendMessageW(hwnd, WM_GETOBJECT, 0, UiaRootObjectId)`
    [I, untested]. A tiny upstream or `[patch]` change could add a
    test-support `force_a11y_active`.
  - Like Flutter's `set_semantics`, this makes AccessKit a secondary,
    opt-in view. The dump contains label and value text, so it goes
    through the same redaction as everything else.
- **Screenshots.**
  - `Window::render_to_image()` is gated on
    `any(test, feature="test-support")`. It is implemented for the live
    Windows DirectX renderer (reads back a texture, converts BGRA to
    RGBA) and the live macOS Metal window. I found no implementation in
    the Linux X11 or Wayland window code [V, grep]. That it works on a
    live window is [I].
  - Enabling `gpui-pre-platform/test-support` in a dev binary pulls in
    `proptest`, `postage`, `futures-concurrency`, and `web-time`. The
    executor still picks `PlatformScheduler` unless the dispatcher is a
    test dispatcher, so runtime scheduling appears unchanged [V for the
    cfgs, I for "no behavioural change"].
  - Headless: `HeadlessAppContext::capture_screenshot` works with
    `current_headless_renderer()`, which is Metal on macOS, wgpu on
    Linux, and **`None` on Windows** [V, `gpui_platform.rs`].
    `VisualTestAppContext` is macOS-only.
- **Test contexts [V].** `TestAppContext` and `VisualTestContext`
  provide `simulate_keystrokes`, `simulate_input`, `dispatch_action`,
  `run_until_parked`, and `debug_bounds`. These are deterministic. A
  live app has no public "parked" query [V for absence in the APIs I
  read].

## 4. Proposed kyubi design

### 4.1 Crates and gating

- **`kyubi-automation-proto`.** Serde types and the method list, with a
  `PROTOCOL_VERSION` checked the way Kitty does. No GPUI dependency.
- **`kyubi-automation`.** The in-app server. Optional dependency of the
  `kyubi` binary behind `features = ["automation"]`, which turns on
  `gpui-pre-platform/test-support` for screenshots.
  - Compile guard:
    `#[cfg(all(feature = "automation", not(debug_assertions)))] compile_error!("automation is dev-only")`,
    plus a CI check that the release artifact does not contain the
    symbol or the feature.
  - Runtime opt-in: `KYUBI_AUTOMATION=1`. With the variable unset the
    feature does nothing, as in egui.
- **`kyubi-mcp`.** An rmcp stdio server (features `server`,
  `transport-io`, `macros`, `schemars`) that connects to the app's
  socket and can launch it.
- **`kyubi-ctl`.** CLI over the same protocol, for shell scripts and
  humans.

### 4.2 Transport and auth

- **Windows.** Named pipe `\\.\pipe\kyubi-automation-<pid>-<random>`,
  created with a security descriptor that admits only the current user
  SID, plus `PIPE_REJECT_REMOTE_CLIENTS` [I].
- **macOS and Linux.** A Unix socket in `$XDG_RUNTIME_DIR` or a per-user
  temp directory, mode 0600.
- Use `interprocess` 2.4.10 (tokio support) for both [V for the version,
  I for the fit].
- **Discovery.** The app writes a discovery file
  `<data_dir>/automation/<pid>.json` (0600) containing
  `{pid, endpoint, token, protocol_version, build_id}`. This is the
  Emacs server-file pattern. The app also prints the endpoint on stdout
  when launched by `kyubi-mcp`, the way `--print-dtd` works.
- **Token.** A 256-bit random token is required in the first message
  even on the pipe, and is compared in constant time. This guards
  against other local processes and stale endpoints.
- **Optional TCP.** If TCP is ever needed (containers, remote VMs), bind
  127.0.0.1 only, require the token as a Bearer header, and validate
  `Origin` as the MCP spec requires. Never 0.0.0.0.
- Mounting rmcp's Streamable HTTP service in-app is possible, but the
  stdio bridge is preferred. It survives app restarts, can launch and
  kill the app, keeps tokio and rmcp out of the UI binary, and puts
  protocol-revision negotiation in one process.

### 4.3 Threading

The server runs on a tokio runtime thread kyubi already owns for
matrix-sdk. Each request travels over an `async_channel` to a GPUI
foreground task,
`cx.spawn(async move |cx| while let Ok(req) = rx.recv().await { cx.update(|cx| handle(req, cx)) })`,
and the reply goes back on a oneshot. This is how gpui-mcp and
gpui-agentic-http hand work to the foreground thread [V, their READMEs].
All GPUI calls happen on the main thread.

### 4.4 Operations

Every method returns `{revision, frame}` so the client can sequence
calls.

| Method | Backing | Notes |
|---|---|---|
| `hello` | — | version, token, build id, OS, window list |
| `list_actions {available_only?, filter?}` | `all_action_names`, `action_documentation`, `available_actions`, `highest_precedence_binding_for_action` | name, doc, has_params, current keybinding, available-now flag. This is kyubi's `nvim_get_api_info` |
| `describe_action {name}` | `action_schema_by_name` | JSON Schema 2020-12 for params |
| `dispatch_action {name, args?, window?}` | `build_action` → `is_action_available` → `dispatch_action` → await next frame and revision | Errors: NotFound, BuildError, NotAvailable{context_stack} |
| `send_keys {keys:"ctrl-k j enter", window?}` | `Keystroke::parse` + `dispatch_keystroke` per key | Returns which keystrokes matched bindings. `type_text` for text goes through the input handler |
| `get_layout` | serde of the verified core layout tree | tiles, splits, panel kinds, `focused_panel`, invariant-check result |
| `get_focus` | `window.focused`, `context_stack`, kyubi panel ID | equivalent of `nvim_get_mode` plus `blocking`: reports modal or prompt state |
| `snapshot {format: "aria"\|"json", root?, depth?, redact?}` | kyubi semantic tree (4.6) | default view for agents |
| `find {text\|regex}` | snapshot search | cheap lookup, like `browser_find` |
| `a11y_tree {activate?}` | `debug_a11y_tree_json` | secondary. Errors with a clear message if not active |
| `wait_for {predicate, timeout_ms}` | revision, idle, and predicate engine (4.8) | predicates: `idle`, `text`/`text_gone`, `focus_is`, `layout_matches`, `action_available` |
| `screenshot {window?, path?}` | 4.7 | writes a PNG to disk and returns the path plus a small inline thumbnail |
| `logs {since_seq, level?, target?}` | in-memory ring buffer from the `tracing` layer | redacted |
| `events/subscribe` | revision, focus, error, and toast stream | optional; polling also works |
| `test_fixture {name}` | debug-only hooks | load a seeded account or room set against a local homeserver; never a real account |

**MCP surface in `kyubi-mcp`.** About 12 fixed tools: `launch`,
`attach`, `list_actions`, `describe_action`, `dispatch_action`,
`send_keys`, `snapshot`, `find`, `get_layout`, `wait_for`, `screenshot`,
`logs`, and `batch`. `dispatch_action` takes
`{name: string, args?: object}`. Generating one MCP tool per GPUI action
is possible, since schemars versions match, but kyubi will have hundreds
of actions. That would inflate the tool list and change whenever an
action is renamed. Lazy `describe_action` matches what Neovim, Dart MCP,
and egui_mcp do [I as a recommendation]. Read-only tools carry
`read_only_hint = true` annotations, as egui_mcp does.

### 4.5 Action names and schemas

Because every interaction is a named GPUI action, the action registry
*is* the automation API. Rules for agents writing kyubi code:

- derive actions through GPUI's `actions!` or `#[derive(Action)]` with
  `JsonSchema` on parameterised actions;
- give every action a doc comment, which flows into
  `action_documentation`;
- never add behaviour that is reachable only through a raw key handler.

A unit test enumerates `all_action_names()` and asserts that each one
has documentation and is either parameterless or has a schema. This is
the same registry drift test that gpui-agentic-http ships [V].

### 4.6 Semantic snapshot (primary)

kyubi builds the snapshot itself from the verified layout tree and the
view models. It does not read pixels or GPUI elements. A `Snapshot`
trait on each panel view model returns nodes
`{ref, role, name, value?, state[], children}`.

- **Refs are stable and semantic**: `panel:timeline#2`, `room:r7`,
  `msg:r7/e12`. Room and event IDs are mapped to per-session aliases, so
  no Matrix identifiers leak.

- **Output format** follows Playwright's ariaSnapshot YAML:

  ```text
  - window "kyubi" [focused-panel=timeline#2]
    - panel "Rooms" [ref=panel:rooms#1]
      - listitem "room r7" [selected] [unread=3]
    - panel "Timeline" [ref=panel:timeline#2] [focused]
      - article "msg e12" [from=user u2] text="(source: redacted 42 chars)"
  ```

- **Redaction** is on by default. Message bodies, display names, MXIDs,
  room names, avatars, and URLs are replaced by aliases or length
  markers. `redact=false` works only when the session runs against the
  bundled test homeserver fixture (`test_fixture` was called), which
  keeps synthetic data the only thing that can appear unredacted.

- **Text truncation** follows egui_mcp (about 100 characters with an
  explicit marker).

- The same `Snapshot` code runs inside `TestAppContext` tests, so golden
  snapshots are produced headlessly and deterministically.

AccessKit stays a secondary check for accessibility regressions, such as
a focused element with no node. It is available when activated [V that
activation is required, I for the activation tricks].

### 4.7 Screenshots per OS

- **Windows.** `window.render_to_image()` (DirectX readback) with
  `test-support` enabled [V that the code exists, I that it works live].
  Fallback: `xcap` 0.9.11 window capture, which supports Windows 8.1 and
  later [V, xcap README]. Because GPUI renders the scene itself, the
  renderer path works even when the window is occluded. That is an
  advantage over egui's OS capture [I].
- **macOS.** `render_to_image()` through Metal [V that the code exists].
  Fallback: xcap or ScreenCaptureKit, which needs Screen Recording
  permission.
- **Linux.** No live `render_to_image` in the X11 or Wayland windows
  [V]. Use xcap on X11. On Wayland, xcap's window capture is marked ⛔,
  which its README defines as "available, but not fully supported in
  some special scenarios" [V]. For CI, prefer `HeadlessAppContext` with
  the wgpu headless renderer.

Always write the full PNG to disk and return the path plus an inline
thumbnail around 512 px wide (the tauri-plugin-mcp pattern [S]).
Screenshots skip redaction because pixels can't be scrubbed, so allow
them only in fixture sessions or with an explicit per-call
`allow_unredacted` [I recommendation].

### 4.8 Determinism: "wait until idle"

A live app has no `run_until_parked`, so kyubi supplies its own idle
signal:

1. a monotonically increasing **state revision** bumped by every model
   mutation;
2. a **busy counter** that kyubi's async layer increments and decrements
   around sync requests, sends, media loads, and debounced searches;
3. **frame settled**, meaning an `on_next_frame` callback has fired
   after the last revision bump.

`wait_for{idle}` returns when the busy counter is zero, no revision
change has happened for N ms (default 50), and a frame has rendered.
Every mutating op waits for this by default (`settle: true`). Animations
respect `App::reduce_motion`, which the endpoint forces on [I: kyubi
sets it at startup].

Mock the network edge: a local homeserver with deterministic fixtures,
or matrix-sdk's mock server in Rust tests. Time-based UI (typing
indicators, relative timestamps) reads from an injectable clock.

### 4.9 Tiers an agent can run

1. **Pure core** (`cargo test -p kyubi-core`): layout invariants and
   property tests.
2. **GPUI in-process** (`TestAppContext`/`VisualTestContext`):
   `dispatch_action`, `simulate_keystrokes`, `run_until_parked`, and
   golden `snapshot` YAML. These are fast and deterministic, and every
   bug fix should end up here.
3. **Live app through `kyubi-mcp`**, the Playwright-style loop:
   - `launch {fixture:"two-rooms"}`, which builds with
     `--features automation`, sets `KYUBI_AUTOMATION=1`, reads the
     discovery file, and attaches;
   - `snapshot`, then `list_actions{available_only}`;
   - `dispatch_action{name:"workspace::SplitRight"}` or
     `send_keys{"ctrl-w l"}`, which auto-waits for idle;
   - check the result with `get_layout`, `snapshot`, or `find`, and take
     a `screenshot` only when visual checks matter;
   - read `logs{since_seq}` for errors;
   - after a code change, `launch` again (there is no hot reload);
   - promote the reproduced sequence into a tier-2 test. `batch` and
     `kyubi-ctl run script.jsonl` replay a recorded session.

## 5. Risks

- **AccessKit activation.** A clean, deterministic self-activation path
  does not exist in the public API. It needs an upstream PR or a
  `[patch.crates-io]` against gpui-pre, which gpui-component's exact
  `=0.3.14` pin makes awkward.
- **Live `render_to_image`.** It is only verified to exist. Its
  behaviour under DPI changes, device loss, and transparency needs a
  spike on Windows 11.
- **`dispatch_keystroke` versus real input.** It simulates IME. Real IME
  composition (CJK) is not exercised, so it still needs manual or
  OS-level tests.
- **Trust in the endpoint.** Even with gating, any process running as
  the same user can drive the app while the endpoint is enabled. Test
  against a dedicated fixture homeserver, never against real accounts.
- **Retrieval limits.** The GitHub API was rate-limited and `gh` was
  unauthenticated, so I read files through raw.githubusercontent.com at
  the abbreviated ref `f126950` and on `main`. I could not resolve the
  full SHA or commit date. I did not run or install anything, so every
  runtime claim above is labelled [I].

## Key facts

- Current MCP protocol revision is 2026-07-28; it removes the initialize
  handshake in favor of per-request _meta protocolVersion and an
  optional server/discover RPC. (read-source-or-docs)
  <https://modelcontextprotocol.io/specification/versioning>
- MCP 2026-07-28 Streamable HTTP: servers MUST validate Origin, SHOULD
  bind 127.0.0.1 when local, SHOULD authenticate; GET stream and
  protocol sessions removed. (read-source-or-docs)
  <https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http>
- rmcp latest is 3.12.0 (2026-11-26, MSRV 1.88); implements MCP
  2026-07-28 and stays compatible with 2025-11-25;
  ProtocolVersion::LATEST = V_2026_07_28, LATEST_WITH_INITIALIZE =
  V_2025_11_25. (read-source-or-docs) (source: crates.io API;
  github.com/modelcontextprotocol/rust-sdk README.md and
  crates/rmcp/src/model.rs (main))
- rmcp transports: transport-io (stdio), transport-child-process,
  transport-streamable-http-server/client, transport-worker,
  transport-async-rw (any tokio AsyncRead+AsyncWrite); legacy HTTP+SSE
  intentionally not provided; schemars 1.0. (read-source-or-docs)
  (source: rust-sdk README Transports section;
  crates/rmcp/src/transport/async_rw.rs; crates/rmcp/Cargo.toml)
- GPUI ActionRegistry/App expose all_action_names(),
  action_schema_by_name(name, &mut SchemaGenerator) ->
  Option<Option<Schema>>, action_schemas(), action_documentation(),
  deprecated_actions_to_preferred_actions(), build_action(name,
  Option(source: serde_json::Value)) -> Result(source: Box(source: dyn
  Action), ActionBuildError). (read-source-or-docs) (source:
  zed-industries/zed@f126950 crates/gpui/src/action.rs and app.rs
  (registry identical on main))
- Window::dispatch_action defers via cx.defer and returns nothing,
  targeting the focus node in rendered_frame; available_actions() and
  context_stack() read rendered_frame; is_action_available() exists for
  pre-checking. (read-source-or-docs) (source: zed@f126950
  crates/gpui/src/window.rs (~lines 2915, 3758, 7270-7300))
- Window::dispatch_keystroke(Keystroke, cx) -> bool simulates a keydown
  with simulated IME and routes key_char to the input handler;
  Keystroke::parse exists; on_next_frame(cb) exists.
  (read-source-or-docs) (source: gpui-pre 0.3.14 src/window.rs and
  src/platform/keystroke.rs)
- GPUI at the snapshot has AccessKit integration (window/a11y.rs,
  examples/a11y.rs, Window::debug_a11y_tree_json, on_a11y_action,
  is_a11y_active) using accesskit 0.24, accesskit_windows 0.34,
  accesskit_macos 0.26, accesskit_unix 0.22. (read-source-or-docs)
  (source: zed@f126950 crates/gpui/src/window/a11y.rs, window.rs, root
  Cargo.toml)
- The GPUI a11y tree is built only when assistive technology activates
  it: draw_roots calls begin_frame only if a11y.is_active(), and
  active_flag is set only in platform activation callbacks; no public
  force-activation API was found. (read-source-or-docs) (source:
  gpui-pre 0.3.14 src/window.rs (draw_roots, a11y_init callbacks); grep
  of crate and gpui_windows)
- debug_a11y_tree_json emits root, gpui_focus, frame metadata and
  per-node data; in debug builds nodes also carry the view type name and
  source location. (read-source-or-docs) (source: zed@f126950
  crates/gpui/src/window/a11y/debug.rs)
- gpui-component 0.11.0 sets accessibility roles (.role(...) 46
  occurrences across button, input, list, menu, etc.) and pins gpui-pre
  =0.3.14. (read-source-or-docs) (source: gpui-component-0.11.0.crate
  source; crates.io dependencies API)
- Window::render_to_image() is cfg(any(test, feature="test-support"));
  implemented for the live Windows DirectX renderer and the macOS
  window; no implementation found in the Linux X11/Wayland window files.
  (read-source-or-docs) (source: zed@f126950 crates/gpui/src/window.rs,
  gpui_windows/src/window.rs and directx_renderer.rs,
  gpui_macos/src/window.rs, gpui_linux x11/wayland window.rs)
- current_headless_renderer() returns Metal on macOS, wgpu on Linux, and
  None on other OSes (including Windows);
  HeadlessAppContext::capture_screenshot depends on it;
  VisualTestAppContext is macOS-only. (read-source-or-docs) (source:
  zed@f126950 crates/gpui_platform/src/gpui_platform.rs; gpui-pre
  src/app/headless_app_context.rs, visual_test_context.rs)
- gpui test-support adds proptest, postage, futures-concurrency and
  web-time; the executor still uses PlatformScheduler when the
  dispatcher is not a test dispatcher. (read-source-or-docs) (source:
  gpui-pre 0.3.14 Cargo.toml and src/executor.rs)
- Live-window render_to_image and the in-process WM_GETOBJECT
  self-activation of AccessKit on Windows are expected to work but are
  unverified. (inferred) (source: analysis of the code paths above)
- egui_inspection 0.37.0 (upstream emilk/egui) is an in-app plugin
  serving GetTree (AccessKit), HandleEvents, Screenshot and Resize over
  TCP 127.0.0.1:5719, enabled by a cargo feature plus the
  EGUI_INSPECTION env var, with no authentication; egui_mcp 0.3.0
  (rerun-io) is the external rmcp-based MCP server with widget_tree,
  click, type, press_key, wait_for, screenshot and batch tools.
  (read-source-or-docs) (source: egui_inspection-0.37.0 and
  egui_mcp-0.3.0 crate sources/READMEs)
- Tauri docs now recommend WebdriverIO's @wdio/tauri-service with an
  embedded in-app WebDriver server (tauri-plugin-wdio-webdriver), which
  is how macOS is supported; driving tauri-driver directly works only on
  Windows and Linux. (read-source-or-docs)
  <https://v2.tauri.app/develop/tests/webdriver/ (updated Nov 25, 2026)>
- tauri-plugin-mcp: stdio MCP server to IPC socket/TCP to Tauri plugin;
  screenshots saved to disk with an inline thumbnail; DOM map with
  element refs; stubs dialogs to avoid deadlocks. (search-snippet-only)
  (source: Brave search snippets of github.com/P3GLEG/tauri-plugin-mcp)
- Dart MCP server connects to running apps through DTD; tools include
  widget_inspector (summaryOnly), flutter_driver_command,
  get_runtime_errors, hot_reload, launch_app and get_app_logs; the
  Flutter driver extension is gated at compile time; the semantics tree
  builds only when accessibility is on (set_semantics).
  (read-source-or-docs)
  <https://github.com/dart-lang/ai/blob/main/pkgs/dart_mcp_server/README.md>
- Neovim RPC is msgpack-RPC over a default socket or named pipe (or
  --listen TCP); nvim_get_api_info and --api-info make the API
  self-describing; nvim_input is non-blocking; nvim_get_mode returns a
  blocking flag; the docs warn that localhost TCP sockets are less
  secure than named pipes and can lead to RCE. (read-source-or-docs)
  (source: neovim/neovim runtime/doc/api.txt (master))
- Emacs TCP server requires a 64-char auth key published in a server
  file under server-auth-dir; on Windows it uses TCP because local
  sockets are unavailable. (read-source-or-docs)
  <https://www.gnu.org/software/emacs/manual/html_node/emacs/TCP-Emacs-server.html>
- Kitty remote control sends JSON in an ESC P @kitty-cmd DCS envelope
  with version checks; an optional password uses X25519 ECDH plus
  AES-256-GCM with a 5-minute timestamp window. (read-source-or-docs)
  <https://sw.kovidgoyal.net/kitty/rc_protocol/>
- Zed CLI uses ipc-channel (IpcHandshake, CliRequest/CliResponse) and on
  Windows a named pipe \\.\pipe\{app_id}-Named-Pipe with a
  single-instance mutex. (read-source-or-docs) (source: zed main
  crates/cli/src/cli.rs, crates/zed/src/zed/windows_only_instance.rs)
- Playwright MCP defaults to accessibility snapshots with element refs
  (browser_snapshot with depth/boxes, browser_find, browser_wait_for
  text/textGone); coordinate clicks require --caps=vision.
  (read-source-or-docs) (source: github.com/microsoft/playwright-mcp
  README.md)
- Claude Code adds stdio servers with `claude mcp add <name> -- <cmd>`
  and HTTP servers with `--transport http <name> <url> --header`;
  .mcp.json supports ${VAR} expansion. Codex config.toml
  [mcp_servers.<name>] supports command/args/env or url with
  bearer_token_env_var/http_headers. (read-source-or-docs)
  <https://code.claude.com/docs/en/mcp>;
  <https://learn.chatgpt.com/docs/extend/mcp?surface=cli> (redirected
  from developers.openai.com/codex/mcp)>
- xcap 0.9.11 supports window capture on Windows 8.1+, macOS and X11;
  Wayland is marked as available but not fully supported in some
  scenarios. (read-source-or-docs) (source: crates.io API;
  github.com/nashaofu/xcap README)
- Existing GPUI automation crates are low-adoption: gpui-mcp 0.1.0 (530
  downloads, no GPUI dependency, token-based), gpui-agentic-http 0.1.0
  (11 downloads, loopback HTTP plus MCP), gpui-testing-library 0.1.0
  (pins gpui-pre =0.3.9, incompatible with 0.3.14).
  (read-source-or-docs) (source: crates.io API and crate READMEs)
- interprocess crate latest is 2.4.10 and is suitable for named pipes
  and Unix sockets. (inferred) (source: crates.io API (version);
  suitability is inferred)

## Open questions

- Which MCP protocol revision do current Claude Code and Codex clients
  negotiate (2026-07-28 or 2025-11-25)? Using a stdio bridge with rmcp
  avoids depending on the answer, but it is unverified.
- Can GPUI's AccessKit tree be activated deterministically for
  automation (for example an in-process WM_GETOBJECT on Windows, AX or
  AT-SPI on macOS/Linux), or is an upstream test-support
  force_a11y_active API or a [patch.crates-io] fork of gpui-pre needed?
  gpui-component's exact =0.3.14 pin makes patching awkward.
- Does Window::render_to_image() work on a live (non-test) Windows
  DirectX window and macOS window with test-support enabled, including
  under DPI changes, device loss and transparent backgrounds? Needs a
  spike on Windows 11.
- Linux live-window screenshots: no render_to_image in X11/Wayland; how
  reliable is xcap on Wayland compositors, or should Linux CI rely only
  on HeadlessAppContext with wgpu?
- What is the full SHA and commit date of zed@f126950? The GitHub API
  was rate-limited and gh was unauthenticated, so files were read via
  raw.githubusercontent.com at the abbreviated ref.
- Exact Windows named-pipe ACL and PIPE_REJECT_REMOTE_CLIENTS setup
  through interprocess or the windows crate needs implementation-time
  verification.
- How should real IME composition (CJK input) be tested, given
  dispatch_keystroke uses simulated IME?
- Which local Matrix homeserver fixture (and seeding approach) gives
  deterministic, redaction-safe data for live-app automation sessions?
