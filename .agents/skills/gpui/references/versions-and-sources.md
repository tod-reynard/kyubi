# Versions, licences and sources

Which GPUI to depend on, what each part is licensed under, where each
API is defined, and how to move the GPUI and gpui-component pins
together. Facts were checked on 2026-11-28 against crates.io, Zed's
repository and the `longbridge/gpui-kit` repository; re-check them
before relying on any version number.

## Contents

- [GPUI distributions](#gpui-distributions)
- [Licences](#licences)
- [Toolchain and workspace patches](#toolchain-and-workspace-patches)
- [Where to read each API](#where-to-read-each-api)
- [Upgrading the pin](#upgrading-the-pin)

## GPUI distributions

GPUI is developed in Zed's monorepo (`crates/gpui` and, since crates.io
`gpui` 0.2.2 was published, split platform crates `gpui_platform`,
`gpui_windows`, `gpui_linux`, `gpui_macos`, `gpui_wgpu`, `gpui_web` and
others). What reaches crates.io varies:

| Option | What it is | Notes (checked 2026-11-28) |
|---|---|---|
| crates.io `gpui` | Zed's own published crate | **Stale.** Latest is 0.2.2 (2025-10-22). It lacks AccessKit (`accesskit`, `.role()`, `Application::new_inaccessible`), `ListState::set_follow_mode` and `App::set_window_appearance`, and `gpui_platform` is not published at all. Do not build on it. <https://crates.io/api/v1/crates/gpui> |
| Git dependency on `zed-industries/zed` | `gpui`, `gpui_platform`, optionally `gpui_tokio`, at a commit | Upstream and current. Zed's README tells users to depend on `gpui` plus `gpui_platform` and start with `gpui_platform::application().run(…)`, which only works as a git dependency. See the patches note below. <https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md> |
| `gpui-pre` 0.3.x plus `gpui-pre-platform`, `-macros`, `-util`, `-windows`, `-linux`, `-macos`, `-wgpu`, … | Weekly snapshot of Zed `main`; the crate description names the commit ("snapshot of zed@f126950" for 0.3.14) | Roughly weekly since 0.3.0. Published by a single crates.io account without trusted publishing. `[lib] name = "gpui"`, so code still says `use gpui::*`. gpui-component pins it exactly. <https://crates.io/api/v1/crates/gpui-pre> |
| `gpui-unofficial` 1.x plus `gpui-platform-gpui-unofficial`, … | Automated republish of each Zed release tag; the version mirrors the tag | States it is not affiliated with Zed. <https://github.com/gpui-archipelago/gpui-unofficial> |

Other forks exist (`gpui-ce`, Longbridge's `gpui-fast`,
`parallax-gpui`); avoid them without a specific reason.

**Default:** when the project uses gpui-component, depend on exactly the
`gpui-pre` version that gpui-component pins, through one alias:

```toml
[workspace.dependencies]
gpui = { package = "gpui-pre", version = "=0.3.14" }
gpui_platform = { package = "gpui-pre-platform", version = "=0.3.14" }
gpui-component = "=0.11.0"
```

gpui-kit's own workspace uses the same alias
(<https://github.com/longbridge/gpui-kit/blob/main/Cargo.toml>,
<https://crates.io/api/v1/crates/gpui-component/0.11.0/dependencies>).

## Licences

Read from each crate's `LICENSE-*` file in Zed's repository
(<https://github.com/zed-industries/zed/tree/main/crates>):

- **Apache-2.0**: `gpui`, `gpui_macros`, `gpui_platform` and the
  platform crates, `gpui_tokio`, `gpui_util`, `gpui_shared_string`,
  `sum_tree`, `collections`, `refineable`, `scheduler`, `http_client`,
  `reqwest_client`, `util`, `syntax_theme`, `zlog`, `ztracing`.
- **GPL-3.0-or-later**: nearly everything else, including `workspace`
  (`PaneGroup`, `Pane`, `Dock`), `ui`, `theme`, `theme_settings`,
  `settings` (with `crates/settings/src/keymap_file.rs`, the JSON keymap
  loader), `keymap_editor`, `menu`, `picker`, `command_palette`,
  `which_key`, `markdown`, `editor`, `ui_input`, `vim`.
- **gpui-kit** (`gpui-component`, `gpui-base`): Apache-2.0; its
  documentation prose is also CC BY 4.0, and it bundles Lucide icons
  under `crates/assets/LICENSE-LUCIDE`.
- Existing GPUI apps are often copyleft; check each repository's licence
  before adapting.

A permissively licensed project reads the GPL crates for ideas only. A
project whose licence allows adapting them keeps their notices and
records the origin (crate, commit, path) in a comment at the top of the
adapted code.

## Toolchain and workspace patches

- GPUI's README asks for the latest stable Rust; Zed pins its toolchain
  in `rust-toolchain.toml`
  (<https://github.com/zed-industries/zed/blob/main/rust-toolchain.toml>).
  A workspace on GPUI usually needs a recent toolchain pinned the same
  way.
- Zed's root `Cargo.toml` carries `[patch.crates-io]` entries (among
  them `async-task`, a waker-identity fix GPUI depends on). Patches do
  not propagate to a git-dependency consumer, so a project on a Zed git
  dependency builds against crates.io `async-task` unless it copies the
  patch (<https://github.com/zed-industries/zed/blob/main/Cargo.toml>).

## Where to read each API

Paths are relative to each crate's root at the pinned version. In a Zed
checkout, `gpui-pre/` is `crates/gpui/`, `gpui-pre-macros/` is
`crates/gpui_macros/`, and gpui-kit's `gpui-base/` and `gpui-component/`
are `crates/base/` and `crates/component/`. Files that exist only in the
`gpui-pre` republish, such as
`gpui-pre-macros/src/gpui_pre_facade_paths.rs`, have no Zed counterpart.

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
| Tests | `gpui-pre/src/app/test_context.rs`, `examples/testing.rs`, `gpui-pre-macros/src/gpui_macros.rs` |
| Macro path rewriting | `gpui-pre-macros/src/gpui_pre_facade_paths.rs` |
| tokio bridge | Zed `crates/gpui_tokio/src/gpui_tokio.rs` (not published) |
| Root, Input, focus traps, dock data | `gpui-base/src/root.rs`, `src/input/`, `src/focus_trap.rs`, `src/dock/` |
| Theme, widgets | `gpui-component/src/theme/mod.rs`, `src/<widget>.rs` |

`gpui-pre/examples/` has a runnable example for most topics (`a11y.rs`,
`tab_stop.rs`, `focus_visible.rs`, `list_example.rs`, `uniform_list.rs`,
`input.rs`, `testing.rs`, `hello_world.rs`).

## Upgrading the pin

gpui-component pins one `gpui-pre` snapshot exactly, so the two move
together. Supply-chain checks matter because `gpui-pre` is republished
weekly by a single account without trusted publishing.

1. **Find the new pair.** Read the new gpui-component version's
   dependencies
   (`https://crates.io/api/v1/crates/gpui-component/<version>/dependencies`)
   and note its exact `gpui-pre` requirement. gpui-base must be the same
   version as gpui-component.
2. **Identify the snapshot.** The `gpui-pre` crate description names the
   Zed commit (`https://crates.io/api/v1/crates/gpui-pre/<version>`).
   Confirm the commit exists in `zed-industries/zed`. Before a public
   release, compare the published source with Zed's at that commit, or
   record a `cargo vet` audit.
3. **Bump together, in one commit:** the `gpui` alias (`gpui-pre`),
   `gpui-pre-platform`, `gpui-pre-macros` if used directly,
   `gpui-pre-util` (needed by a vendored `gpui_tokio`), `gpui-component`
   and `gpui-base`, each with `=`. If the project vendors `gpui_tokio`,
   diff it against Zed's `crates/gpui_tokio/src/gpui_tokio.rs` at the
   new commit and update it if it changed.
4. **Check the graph:** `cargo tree -d` lists no `gpui-pre` duplicate
   and no second `gpui`.
5. **Re-check the skill's gotchas against the new source**, in
   particular: `#[gpui::action]` still absent; `KeyBinding::new` still
   panics; `PENDING_INPUT_TIMEOUT` still 1 s and crate-private;
   `TestWindow` still `pub(crate)`; whether `LiveRegion` has landed;
   whether `Theme` gained a system mode or an appearance subscription;
   whether `ImageSource::Image` still bypasses `image_cache`; the
   `ListState` scroll-handler borrow; the `schemars` major version.
6. **Run the UI tests**, then update the skill's version line and the
   project's dependency record, if it keeps one, in the same commit.
