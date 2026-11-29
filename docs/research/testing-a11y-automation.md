# Research: agent-driven testing, a11y-automation (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Summary

The GPUI snapshot kyubi uses (gpui-pre 0.3.14, built from zed@f126950f,
published 2026-11-23) ships a working AccessKit bridge. A GPUI window
exposes a real UI Automation tree on Windows and an AT-SPI tree on
Linux. The tree contains only elements the app gives an id and a role,
so how useful any OS-level driver is depends on what kyubi publishes.
Zed has already used this path itself: its repo contains a NixOS VM test
that drives the GPUI a11y example over AT-SPI with pyatspi.

My recommendation is xa11y (MIT; Rust, Python and JS; UIA, AT-SPI and AX
behind one API; released 2026-11-27) as the Playwright-like driver.
Agents would reach it through a small project-local CLI or MCP wrapper
limited to the kyubi process. The same scripts should run on Windows
first and then on Linux CI. In-process GPUI tests cannot see the
AccessKit tree today, because the test platform never activates it, so
kittest does not work without patching GPUI. Nothing below was run.
Every Windows and Linux claim comes from source and docs, so a short
empirical spike should come first.

## 1. What GPUI at f126950 actually exports (all verified from source unless marked)

- **Merge and versions.** AccessKit was merged as zed PR #56065 on
  2026-05-27. The workspace pins `accesskit 0.24`,
  `accesskit_windows 0.34`, `accesskit_unix 0.22` and
  `accesskit_macos 0.26`. `gpui-pre-windows` and `gpui-pre-linux` 0.3.14
  depend on them, and the Linux `x11` and `wayland` features both pull
  in `accesskit_unix`.
- **Node creation.** A node is created only for an element that has both
  a `GlobalElementId` (`.id(...)`) and a role other than
  `GenericContainer` (`.role(...)`). Everything else is invisible to
  every driver.
- **Builders.** The available builders are `role`, `aria_label`,
  `aria_description`, `aria_value`, `aria_placeholder`,
  `aria_keyshortcuts`, `on_a11y_action` and `accessibility_id`.
  - `accessibility_id` maps to `Node::author_id`.
  - On Windows, `accesskit_windows` 0.34 maps `author_id` to
    `UIA_AutomationIdPropertyId`.
  - On Linux, `accesskit_unix` 0.22.1 exports it as the AT-SPI
    `AccessibleId` D-Bus property.
  - On macOS, GPUI's doc comment says it becomes `AXIdentifier`. I did
    not check that in the macOS adapter source.
- **Actions.** `.on_click()` registers the AccessKit `Click` action
  automatically. Other actions are registered only where someone calls
  `on_a11y_action`. In gpui-base 0.11.0, which sits under gpui-component
  0.11.0:
  - Input registers `Focus` and `SetValue`.
  - Slider registers `Increment`, `Decrement` and `SetValue`.
  - Select registers `Click`.
  - The components set roles (Button, Tab, Dialog, CheckBox, Switch and
    others) and some labels, but none sets `accessibility_id` by
    default. Input only offers an opt-in `with_accessibility_id`.
- **Lazy activation.** No tree is built until a client asks for one.
  - On Windows, GPUI handles `WM_GETOBJECT` through
    `accesskit_windows::Adapter`, so any UIA client that touches the
    HWND activates it.
  - On Linux, `accesskit_unix` watches `org.a11y.Status.IsEnabled` on
    the session bus.
  - On activation GPUI calls `window.refresh()`, so the next frame sends
    a populated tree without user input. The very first answer is only
    the root `Window` node, so drivers must wait or poll.
  - Each frame sends a full `TreeUpdate` (all nodes plus
    `tree: Some(..)`).
- **In-process access.**
  - `Window::debug_a11y_tree_json()` is public and dumps the last frame
    (debug builds add provenance), but only while accessibility is
    active.
  - `handle_a11y_action` is `pub(crate)`.
  - The test platform's `TestWindow` doesn't implement `a11y_init`, so
    `TestAppContext` and `VisualTestContext` windows never build a tree.
    Neither f126950 nor current zed main has a "force accessibility"
    switch.
  - The community fork gpui-ce documents `Window::set_a11y_forced`,
    `a11y_tree()`, `perform_a11y_action` and
    `Application::with_accessibility_forced`. kyubi does not have these
    APIs.
  - `Application::new_inaccessible` (opt-out) and
    `TestAppContext::disable_accessibility` exist.
- **Known gaps at this commit.**
  - Cached views (`.cached(...)`) replay hitboxes and other state
    through `reuse_prepaint` and `reuse_paint`, but no accessibility
    nodes. A cached subtree vanishes from the tree on frames where it is
    reused (issue #66690, reported on b5cd310; the code at f126950 has
    no a11y replay).
  - Elements clipped out of a scroll container are still reported as
    visible (issue #66730; `element.rs` has no `set_hidden`).
  - On macOS, the focused element is reported as the window
    (issue #66691).
  - In May, PR testers found that NVDA and Narrator saw the demo's
    controls only after an Alt-Tab away and back. JAWS was fine.

## 2. Tool survey

Versions and dates were checked on 2026-11-28 against crates.io, PyPI,
npm, NuGet and the GitHub API, unless marked as a snippet.

| Tool | Platform / kind | Version, activity | Licence | Find by role/name/id; read; invoke; type; focus | Fit for kyubi |
|---|---|---|---|---|---|
| **xa11y** | Win UIA, Linux AT-SPI2, macOS AX; Rust + Python (`pytest-xa11y`) + JS | 0.16.2 (2026-11-27); PRs merged 2026-11-26; 93 stars | MIT | CSS-like selectors on role, name, value, states and `raw` platform keys (Windows `[automation_id='…']`); auto-waiting locators; press, focus, toggle, expand, select, set_value, type_text (through the a11y API), increment, show_menu, plus input simulation and screenshots | **Best fit.** One API across all three OSes, built for tests and agents. `agent-desktop` (0.1.3, MCP and CLI) and `strands-xa11y` are built on it. Its docs don't list an AT-SPI `AccessibleId` key; the Linux `stable_id` is the D-Bus path and doesn't survive a restart |
| **terminator** (mediar-ai) | Windows UIA only; Rust, TS, Python, MCP (`terminator-mcp-agent`) | GitHub release v0.24.32 (2026-04-05), last push 2026-06-02; npm MCP 0.24.28 (Jan 2026); crates.io `terminator-rs` 0.23.35 (Dec 2025); 1.7k stars | GitHub MIT; crates.io field says "non-standard" | Selectors `role:`, `name:`, `nativeid:` (AutomationId), `classname:`; click, type, invoke, validate; YAML workflows | Good Windows MCP option, but activity has slowed while the company moves to its Mediar IDE product |
| **Windows-MCP** (CursorTouch) | Windows; Python 3.14+ MCP | 0.9.0 (2026-11-22); 12.3k stars; very active | MIT | `Snapshot` (UIA tree to element ids), but `Click`, `Type` and `Move` act on coordinates through real input; also ships PowerShell, Registry, FileSystem and Process tools | Weak fit. It controls the whole desktop, is pointer-based, and has telemetry on by default (PostHog; `ANONYMIZED_TELEMETRY=false` turns it off) |
| **Microsoft UFO² / UFO³** | Windows agent OS (UIA + Win32 + vision); Galaxy layer adds Linux and Android | Repo push 2026-10-30; 10.2k stars | MIT | LLM-driven hybrid control detection; needs LLM API keys | An autonomous agent framework, not a test driver |
| **pywinauto** (`uia` backend) | Windows; Python | 0.6.9 (Jan 2025); repo push 2026-11 | BSD-3 | `auto_id`, `title` and `control_type` lookups; invoke, set_text, type_keys | Usable fallback; releases have stalled |
| **FlaUI** | Windows; .NET (UIA2/UIA3) | 5.0.0 (NuGet 2025-02); repo push 2026-08 | MIT | ByAutomationId, ByName, ByControlType; all UIA patterns | Solid if you want C#; otherwise not needed |
| **`uiautomation` crate** | Windows; Rust UIA wrapper | 0.25.3 (2026-11-21) | Apache-2.0 | Raw UIA (matchers and patterns; details inferred) | Use for a custom Rust driver; xa11y covers more |
| **WinAppDriver** | Windows | Last push 2025-04; Appium's WinCore README marks it unmaintained | MIT | WebDriver over UIA | Avoid |
| **Appium WinCore driver** | Windows; Appium 4 | 4.1.5 (2026-11-27); replaces the deprecated `appium-windows-driver` 6.3.1; `wincore-mcp` exists | Apache-2.0 | XPath 2.0 over the UIA tree, RawView, layout-independent text input; no WinAppDriver needed | Standard WebDriver if you want Appium; heavy for agents |
| **NovaWindows driver** | Windows; Appium 2/3; PowerShell backend | 1.5.0 (2026-10-24) | Apache-2.0 | XPath, RawView, text input | Superseded in practice by WinCore |
| **pyatspi / dogtail** | Linux AT-SPI; Python | pyatspi is not on PyPI (distro package only); dogtail 2.1.2 (PyPI 2026-10-26) | dogtail GPL-2.0 | Role and name search, Action, Value, Text, Component | pyatspi is what Zed's own GPUI test uses, which makes it the proven Linux path |
| **`atspi` crate** | Linux; Rust (zbus) | 0.30.0 (2026-05-06); repo push 2026-11-20; `accesskit_unix` uses 0.29 | Apache-2.0 OR MIT | Full protocol client | For a custom Rust AT-SPI driver |
| Linux AT-SPI MCP servers | `computer-use-linux` (Rust, 0.7.66, 2026-11-27, MIT); `kwin-mcp` (PyPI 0.12.0, isolated `kwin_wayland --virtual` sessions, Plasma 6 only); `kde-mcp`, `linux-desktop-mcp` | Feature details are search-snippet only | MIT | Role/name selectors, `perform_action`, `set_value` | `kwin-mcp`'s isolated virtual-session model is worth copying for headless Wayland |
| macOS | `macos-automator-mcp` (AppleScript/JXA, archived on GitHub); `mcp-server-macos-use` (Swift, AX + CGEvent; snippet); `accessibility` crate 0.2.0 (2025-03) | — | MIT | AX tree, `AXPress`, set value | xa11y covers macOS. gpui-kit's own guide drives the AX tree of a signed `.app` bundle, because unbundled binaries are unreliable |
| **kittest** | In-process AccessKit consumer, framework-agnostic | 0.5.0 (2026-10-05, needs accesskit ^0.25, so it doesn't fit kyubi); **0.4.0** (2026-03-24, accesskit ^0.24 and accesskit_consumer ^0.35, so it fits gpui-pre 0.3.14) | crates.io MIT OR Apache-2.0; GitHub shows Apache-2.0 | `State::new` and `update(TreeUpdate)`; Testing-Library queries (`get_by_label`, by role); the integration supplies actions | Usable only if kyubi can get `TreeUpdate` structs, which needs a GPUI patch (see §4) |
| **accesskit_consumer** | In-process tree model | 0.39.2 latest; 0.35 pairs with accesskit 0.24 | MIT OR Apache-2.0 (GitHub shows BSD-3) | Tree queries and change handler | The layer under kittest |
| gpui-kit `test-support` | In-process, headless, element-wrapper snapshots (no AccessKit activation) | gpui-component/gpui-kit 0.11.0 (2026-11-23) | Apache-2.0 | `find`, `find_by_label`, `find_all_by_role`, `click`, `press`, `input`, `wait_for`; real hit testing and key dispatch | Already in kyubi's dependency tree. Use it for fast headless tests. `gpui-testing-library` 0.1.0 is similar |

Every OS-level tool in the table can only act on what the tree exposes.
With no ids and roles in kyubi, each of them falls back to coordinates.

## 3. Recommended agent-drivable live-testing setup

### Windows (primary)

1. **Run the spike first.** Build a debug kyubi with a handful of tagged
   controls. Inspect it with Accessibility Insights or Inspect.exe, and
   with an xa11y one-liner. Confirm four things:
   - the tree fills in without an Alt-Tab;
   - `AutomationId` matches `accessibility_id`;
   - `Invoke` fires `on_click`;
   - `ValuePattern.SetValue` reaches gpui-component Input.

2. **Driver.** A project-local `kyubi-drive` built on xa11y. Python with
   `pytest-xa11y` gives the shortest path to agent-written tests; Rust
   works if you want everything in Cargo. It should expose a few verbs
   as a CLI, plus optionally a stdio MCP server:
   - `launch`: start kyubi with a test profile and wait for the window;
   - `snapshot`: compact JSON of role, name, automation_id, value,
     states, focused and bounds;
   - `find`;
   - `invoke`;
   - `set_value`;
   - `focus`;
   - `keys`: focus kyubi, then send a chord;
   - `wait_for`;
   - `dump-gpui`: optional, reads `debug_a11y_tree_json` through the dev
     hook described below.

   Scope every call to the kyubi PID, so the agent never reads other
   apps. Agents then drive the live app in a loop of snapshot, action,
   re-snapshot. Element handles must be re-resolved after every action,
   which xa11y locators already do. `terminator-mcp-agent` with
   `nativeid:` selectors is an off-the-shelf alternative for ad-hoc use.
   Avoid Windows-MCP for this work.

3. **Keyboard-only actuation.** UIA Invoke exists only where kyubi
   registered a Click or other a11y handler. A UI whose actions are
   reachable only through keybindings is read-only to a11y clients.
   Synthesized keys (`SendInput`) also need kyubi in the foreground,
   which steals the developer's focus and fails on a locked or minimized
   session. Run live-driving sessions in a separate Windows session (a
   VM, Windows Sandbox or a second user; inferred to work, not tested).
   Prefer a11y actions wherever kyubi can provide them.

4. **Fixtures.** Use a local throwaway homeserver and test accounts,
   never real accounts or keys (see §6).

### Linux CI

**Proven template (verified).** zed's `nix/tests/a11y.nix` and
`a11y_atspi_test.py` run the GPUI a11y example in a NixOS QEMU VM with
these settings:

- a real X11 session (xfce + lightdm, `WAYLAND_DISPLAY=` unset);
- `services.gnome.at-spi2-core`;
- dconf `toolkit-accessibility=true` and `screen-reader-enabled=true`;
- Orca running.

The test waits for the log line "Accessibility activated" and then uses
pyatspi to:

- find nodes by role and label;
- call `doAction("click")`;
- read `queryValue()`, `STATE_CHECKED` and `getExtents`.

Copying this is the lowest-risk route and works on any Nix-capable
runner.

**Cheaper GitHub Actions variant (inferred, unverified).** On
`ubuntu-latest`:

- `xvfb`, `at-spi2-core`, `dbus`, `mesa-vulkan-drivers` (lavapipe;
  gpui-kit's CI installs it for GPUI offscreen rendering), and
  `python3-pyatspi` or xa11y;
- inside `dbus-run-session`, start Xvfb and `at-spi-bus-launcher`;
- set the a11y bus to enabled (gsettings `toolkit-accessibility`, or set
  `org.a11y.Status.IsEnabled` to true, which is the property
  `accesskit_unix` watches);
- launch kyubi with `DISPLAY=:99` and no `WAYLAND_DISPLAY`, then run the
  same driver scripts.

**Headless Wayland (inferred).** Use `kwin_wayland --virtual` inside its
own `dbus-run-session`, as `kwin-mcp` does, or weston's headless
backend.

**Selectors on Linux.** Use role plus an exact label as the portable
contract. Run tests in a pinned locale so labels are deterministic.
`AccessibleId` is exported but xa11y doesn't surface it, so read it
through libatspi when needed.

### macOS (later)

- Drive a signed `.app` bundle, not `cargo run`; both gpui-kit and the
  Zed PR note this.
- Grant Accessibility permission to the terminal that hosts the agent
  (TCC).
- Expect focus queries to report the window until issue #66691 is fixed.

## 4. In-process complement (one paragraph)

Use gpui-kit `test-support` (`.test_support()` plus `TestWindowExt`) for
fast headless tests on every OS. Its snapshots read the same
`write_a11y_info` facts, so they double as a check that every control
has a role and a label. kittest 0.4.0 would work in-process only after a
small GPUI patch: implement `a11y_init` on `TestWindow` so it activates
immediately and records each `TreeUpdate`, and make action dispatch
public. gpui-ce's API shows the shape. That is a reasonable upstream PR,
but don't plan on it.

## 5. What kyubi must do in its UI

1. **Id and role on every element a driver should see.** That means
   every control, pane, tile, list row, dialog and status area. Never
   use `GenericContainer` for these.
2. **An accessible name (`aria_label`) on everything.** Labels are the
   only portable selector on Linux, and screen readers need them anyway.
   Tests run with a fixed locale.
3. **`accessibility_id` on every structural control.** Use a dotted,
   versioned scheme such as `kyubi.pane.timeline`,
   `kyubi.composer.input`, `kyubi.tile.<slot>` or
   `kyubi.palette.item.<action-name>`. Treat it as a public test
   contract, unique per window.
   - Keep Matrix identifiers out of it: no room, user or event IDs. For
     rows, use per-run opaque keys (a salted hash or a session-local
     counter).
   - Derive GPUI `ElementId`s for rows from domain keys, so nodes stay
     stable across reorders.
4. **An a11y action for every named GPUI action.** Expose
   command-palette and menu entries as `ListBoxOption` or `MenuItem`
   nodes with `Click`. Give panes and tiles `Focus`. Declare
   `aria_keyshortcuts` with the real binding. Then an agent, and a
   voice-control user, can do anything without synthesized keys.
5. **Focus and state.**
   - `track_focus` on panes and tiles, so the tree's focus field is
     truthful.
   - `Role::Status` nodes for mode, sync and send state.
   - Selected, expanded or toggled flags on tiles and rooms.
   - Labels that encode the tiling layout (for example "Tile 2 of
     3: #room-name").
6. **Avoid `.cached()` views** for anything a test must see,
   until #66690 is fixed or patched. Assert visibility from bounds,
   because clipped nodes still report as visible (#66730).
7. **Masked inputs** for passwords and recovery keys; they publish no
   value. Note that gpui-component Input registers `SetValue` even in
   read-only mode.
8. **A CI gate.** An in-process test asserts the role, label and id
   contract for each view. An out-of-process smoke test asserts that the
   expected `AutomationId`s, or role and label pairs on Linux, appear in
   the live tree.

## 6. Security on a privacy client

- **Exposure.** Any client can trigger AccessKit's lazy activation.
  After that, the decrypted timeline text, room names and the composer
  are readable, and actions can be invoked.
  - On Windows, any process at the same integrity level or higher on the
    same desktop has this access. Microsoft's UIA security overview
    documents only the higher-privilege `uiAccess` and signing gate, so
    the same-level openness is inferred from that.
  - On Linux, any client on the session's a11y bus has it.
  - On macOS, TCC gates the client.
- **The tree is needed.** Assistive-technology users need it, so keep it
  on by default. Consider a user setting backed by
  `Application::new_inaccessible` for people who use no AT, and document
  what it trades away.
- **Keep new data out of the tree.** `accessibility_id` and labels must
  not reveal more than what is on screen; that means no Matrix IDs and
  no hidden metadata. Masked fields must never publish a value.
- **Test-only hooks.** Put any dev hook (for example a
  `debug_a11y_tree_json` or action-dispatch endpoint) behind a Cargo
  feature that release builds don't compile. Bind it to a per-user named
  pipe or a 0600 Unix socket with a random token.
- **Agent tooling.** Run it against throwaway accounts on a local
  homeserver only. Turn off Windows-MCP telemetry and its PowerShell,
  Registry and FileSystem tools if you use it at all. Scope drivers to
  the kyubi PID. Never point a desktop-wide agent at a session where a
  real kyubi profile is logged in.

## Verification limits

The GitHub API rate limit ran out partway through. Statuses of the GPUI
issues (#66690, #66730, #66691, #61925) after f126950 were inferred from
the code, not read on the issue pages. The Linux and macOS MCP server
details and the macOS AX tool claims are search-snippet only.

## Key facts

- gpui-pre 0.3.14 (published 2026-11-23, Apache-2.0) is built from zed
  commit f126950f9d3b62666f97437ae5d4ccac2272c4db (2026-11-22) and
  depends on accesskit ^0.24.0; gpui-pre-windows depends on
  accesskit_windows 0.34 and gpui-pre-linux on accesskit_unix 0.22
  (optional, enabled by the default x11 and wayland features)
  (read-source-or-docs) (source: crates.io API; GitHub commit API; crate
  tarballs gpui-pre-windows/linux 0.3.14 Cargo.toml)
- AccessKit support was merged into GPUI by zed PR #56065 on 2026-05-27
  (merge commit 1d029c5) (read-source-or-docs)
  <https://github.com/zed-industries/zed/pull/56065>
- GPUI reports an element only if it has a GlobalElementId (.id) and a
  non-GenericContainer role (.role) (read-source-or-docs) (source:
  zed@f126950 crates/gpui/src/_accessibility.rs and window/a11y.rs)
- StatefulInteractiveElement::accessibility_id sets AccessKit author_id;
  accesskit_windows 0.34 maps author_id to UIA_AutomationIdPropertyId;
  accesskit_unix 0.22.1 exports it as the AT-SPI AccessibleId D-Bus
  property (read-source-or-docs) (source: zed@f126950
  crates/gpui/src/elements/div.rs:1373; accesskit_windows-0.34.0
  src/node.rs automation_id(); accesskit_unix-0.22.1
  src/atspi/interfaces/accessible.rs)
- GPUI's doc comment says accessibility_id maps to AXIdentifier on macOS
  (not checked in accesskit_macos source) (read-source-or-docs) (source:
  zed@f126950 crates/gpui/src/elements/div.rs doc comment)
- On Windows, GPUI creates accesskit_windows::Adapter and handles
  WM_GETOBJECT, so any UIA client activates the tree; on activation GPUI
  calls window.refresh() so the next frame sends a populated tree (the
  first reply is only the root Window node) (read-source-or-docs)
  (source: zed@f126950 crates/gpui_windows/src/window.rs:1086,
  events.rs:847; crates/gpui/src/window.rs:1762-1870)
- accesskit_unix activates lazily by watching the org.a11y.Status
  IsEnabled property on the session bus (read-source-or-docs) (source:
  accesskit_unix-0.22.1 src/context.rs:185 and CHANGELOG (#715))
- GPUI's TestWindow does not implement a11y_init and there is no
  forced-accessibility API in zed@f126950 or zed main, so TestAppContext
  windows never build an AccessKit tree; handle_a11y_action is
  pub(crate); Window::debug_a11y_tree_json() is public but returns data
  only while a11y is active (read-source-or-docs) (source: zed@f126950
  crates/gpui/src/platform.rs:1524, platform/test/window.rs,
  window.rs:7551/7574; main window.rs grep)
- The gpui-ce fork documents Window::set_a11y_forced, Window::a11y_tree,
  perform_a11y_action and Application::with_accessibility_forced; these
  are not in gpui-pre (search-snippet-only)
  <https://docs.rs/gpui-ce/latest/gpui/_documentation/guides/accessibility/index.html>
- Cached views (ViewElement::cached) reuse prepaint/paint through
  reuse_prepaint/reuse_paint without replaying a11y nodes, so reused
  cached subtrees drop out of the tree (matches zed issue #66690)
  (read-source-or-docs) (source: zed@f126950
  crates/gpui/src/view.rs:540-560, window.rs:4423-4560;
  <https://github.com/zed-industries/zed/issues/66690>)
- Elements clipped out of scroll containers are not marked hidden (no
  set_hidden in element.rs at f126950), matching zed issue #66730
  (read-source-or-docs) (source: zed@f126950 crates/gpui/src/element.rs;
  issue #66730 snippet)
- Zed's own NixOS VM test drives the GPUI a11y example over AT-SPI with
  pyatspi on X11, with at-spi2-core, dconf toolkit-accessibility=true,
  screen-reader-enabled=true and Orca running, then clicks, reads Value
  and states, and checks extents (read-source-or-docs) (source:
  zed@f126950 nix/tests/a11y.nix and nix/tests/a11y_atspi_test.py)
- gpui-base 0.11.0 components set many roles (Button, Tab, Dialog,
  CheckBox, Switch, Slider, etc.); Input registers Focus and SetValue
  a11y actions, Slider Increment/Decrement/SetValue, Select Click; only
  Input offers an opt-in accessibility id, and no component sets
  accessibility_id by default (read-source-or-docs) (source:
  gpui-base-0.11.0 crate source grep)
- gpui-kit 0.11.0 test-support provides headless in-process queries
  (find, find_by_label, find_all_by_role) and interactions via
  .test_support() wrappers, because GPUI's test platform does not
  activate AccessKit; its own manual verification guide drives the macOS
  AX tree of a signed .app bundle (read-source-or-docs) (source:
  longbridge/gpui-kit v0.11.0 crates/kit/TESTING.md,
  docs/ACCESSIBILITY-UI-TESTING.md, crates/base/src/test_support.rs)
- gpui-kit CI installs mesa-vulkan-drivers for Linux GPUI offscreen
  rendering tests and skips the rendering target on Windows
  (read-source-or-docs) (source: longbridge/gpui-kit v0.11.0
  .github/workflows/ci.yml)
- kittest is framework-agnostic:
  State::new(TreeUpdate)/update(TreeUpdate) wraps
  accesskit_consumer::Tree; kittest 0.4.0 requires accesskit ^0.24 and
  accesskit_consumer ^0.35; kittest 0.5.0 (2026-10-05) requires
  accesskit ^0.25 (read-source-or-docs) (source: rerun-io/kittest 0.4.0
  src/state.rs, integration_example; crates.io dependency API)
- xa11y 0.16.2 (crates.io 2026-11-27, MIT) is a Playwright-style
  cross-platform driver (UIA, AT-SPI2, AX) with CSS-like selectors, raw
  platform keys (Windows raw automation_id), and actions
  press/focus/toggle/expand/select/set_value/type_text; on Linux its
  stable_id is the D-Bus object path and no AccessibleId key is
  documented (read-source-or-docs) <<https://github.com/xa11y/xa11y>
  README; <https://xa11y.dev/reference/selectors/>;
  <https://xa11y.dev/reference/platform-details/>>
- terminator (mediar-ai) is Windows-only; last GitHub release v0.24.32
  on 2026-04-05, last push 2026-06-02; npm terminator-mcp-agent 0.24.28;
  crates.io terminator-rs 0.23.35 with licence listed as non-standard
  while GitHub says MIT; selectors include role:, name:, nativeid:
  (AutomationId), classname: (read-source-or-docs) (source: GitHub API;
  npm registry; crates.io; terminator crates/terminator/src/selector.rs)
- Windows-MCP 0.9.0 (PyPI 2026-11-22, MIT, Python 3.14+) snapshots the
  UIA tree but Click/Type/Move act on coordinates; it includes
  PowerShell, Registry and FileSystem tools; anonymous PostHog telemetry
  is on by default (ANONYMIZED_TELEMETRY=false disables it)
  (read-source-or-docs) (source: CursorTouch/Windows-MCP README; PyPI
  JSON)
- appium-windows-driver 6.3.1 is deprecated on npm in favour of
  appium-wincore-driver 4.1.5 (2026-11-27, Apache-2.0, Appium 4, no
  WinAppDriver, XPath over UIA); WinCore README marks WinAppDriver as
  not actively maintained; NovaWindows driver is at 1.5.0 (2026-10-24)
  (read-source-or-docs) (source: npm registry; appium-wincore-driver
  README via unpkg; NovaWindows README)
- pywinauto latest is 0.6.9 (Jan 2025, BSD-3); FlaUI.UIA3 latest is
  5.0.0 (Feb 2025, MIT); Rust uiautomation crate 0.25.3 (2026-11-21,
  Apache-2.0); atspi crate 0.30.0 (2026-05-06); dogtail 2.1.2
  (2026-10-26, GPL-2.0); pyatspi is not published on PyPI
  (read-source-or-docs) (source: PyPI, NuGet, crates.io APIs)
- steipete/macos-automator-mcp (AppleScript/JXA) is archived on GitHub;
  microsoft/UFO (MIT) last pushed 2026-10-30, UFO² is a Windows
  UIA+vision LLM agent needing API keys (read-source-or-docs) (source:
  GitHub API; repo READMEs)
- Linux AT-SPI MCP servers exist: computer-use-linux 0.7.66 (Rust, MIT,
  crates.io 2026-11-27), kwin-mcp (PyPI 0.12.0, isolated kwin_wayland
  --virtual sessions, KDE Plasma 6 only), kde-mcp, linux-desktop-mcp
  (search-snippet-only) (source: crates.io/PyPI APIs; Exa search
  highlights of READMEs)
- Microsoft's UIA security overview documents that accessing
  higher-privilege or protected UI requires a signed app with
  uiAccess=true; access to same-level apps is not gated (inferred from
  that model) (read-source-or-docs)
  <https://learn.microsoft.com/en-us/dotnet/framework/ui-automation/ui-automation-security-overview>
- In PR #56065 testing (May 2026), NVDA and Narrator saw the demo's
  controls only after switching focus away and back; JAWS worked
  immediately (read-source-or-docs)
  <https://github.com/zed-industries/zed/pull/56065 comments>
- GPUI exposes App::build_action, App::all_action_names,
  Window::dispatch_action and Window::dispatch_keystroke publicly at
  f126950 (read-source-or-docs) (source: zed@f126950
  crates/gpui/src/app.rs:2891-3049, window.rs:2915, 6068)
- AccessKit's licence shows as BSD-3-Clause on GitHub's API but MIT OR
  Apache-2.0 in its workspace Cargo.toml and crates.io; kittest shows
  Apache-2.0 on GitHub but MIT OR Apache-2.0 on crates.io
  (read-source-or-docs) (source: GitHub API; AccessKit Cargo.toml;
  crates.io)

## Open questions

- Empirical spike needed (nothing was run): on Windows 11, does a fresh
  kyubi window expose a populated UIA tree with the expected
  AutomationIds to xa11y or Inspect without an Alt-Tab, and do Invoke
  and ValuePattern.SetValue reach on_click and gpui-component Input's
  SetValue?
- Does Xvfb plus at-spi-bus-launcher plus IsEnabled=true activate
  accesskit_unix without Orca or dconf? Zed's verified test ran Orca and
  set screen-reader-enabled.
- Does GPUI's wgpu/Vulkan renderer present a live window under Xvfb with
  Mesa lavapipe on GitHub Actions? gpui-kit only verifies offscreen
  rendering.
- Can xa11y, or a raw-key selector, read the AT-SPI AccessibleId that
  accesskit_unix exports, or must Linux tests use role plus label or
  libatspi directly?
- What is the status of zed issues #66690 (cached views drop
  nodes), #66730 (clipped nodes reported visible), #66691 (macOS focus
  reported as the window) and #61925 after f126950? The GitHub API rate
  limit prevented checking.
- Would upstream Zed accept a TestWindow a11y_init and TreeUpdate
  capture plus a public action-dispatch hook, so kittest 0.4 can run
  in-process against GPUI?
- Is the terminator project still maintained given no release since
  2026-04, and what does its telemetry collect?
- On Windows, can live-driving sessions with synthesized keystrokes run
  reliably in Windows Sandbox, a VM or a second user session with GPUI's
  DirectX renderer?
