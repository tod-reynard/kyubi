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
| crates.io `gpui` 0.3 line plus `gpui_platform`, `gpui_util`, `gpui_platform_*`, `gpui_renderer_*` | Zed's own releases from `zed-industries/gpui` since 0.3.0 (2026-12-09); `.cargo_vcs_info.json` names the commit (`531fd5d` for 0.3.0) | **Current** (checked 2026-12-21). `gpui` is trusted-published; the platform crates were uploaded by hand by a Zed team member. Only one release so far, cadence unknown; Zed itself depends on `zed-industries/gpui` by git revision. gpui-component 1.0.0 pins it exactly. `gpui_tokio` is not published (it stays in Zed's repository). <https://crates.io/api/v1/crates/gpui> |
| crates.io `gpui` 0.2.2 | The previous release line | **Stale.** 0.2.2 (2025-10-22). It lacks AccessKit (`accesskit`, `.role()`, `Application::new_inaccessible`), `ListState::set_follow_mode` and `App::set_window_appearance`, and `gpui_platform` is not published at all. Do not build on it. <https://crates.io/api/v1/crates/gpui> |
| Git dependency on `zed-industries/zed` | `gpui`, `gpui_platform`, optionally `gpui_tokio`, at a commit | Upstream and current. Zed's README tells users to depend on `gpui` plus `gpui_platform` and start with `gpui_platform::application().run(…)`, which only works as a git dependency. See the patches note below. <https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md> |
| `gpui-pre` 0.3.x plus `gpui-pre-platform`, `-macros`, `-util`, `-windows`, `-linux`, `-macos`, `-wgpu`, … | Weekly snapshot of Zed `main`; the crate description names the commit ("snapshot of zed@f126950" for 0.3.14) | Roughly weekly from 0.3.0 to 0.3.16 (2026-12-07); none since the official 0.3.0 (checked 2026-12-21). gpui-kit's bump script edits it (macro facade paths, crate-relative `actions!` paths). Published by a single crates.io account without trusted publishing. `[lib] name = "gpui"`, so code still says `use gpui::*`. gpui-component up to 0.13.0 pinned it exactly. <https://crates.io/api/v1/crates/gpui-pre> |
| `gpui-unofficial` 1.x plus `gpui-platform-gpui-unofficial`, … | Automated republish of each Zed release tag; the version mirrors the tag | States it is not affiliated with Zed. <https://github.com/gpui-archipelago/gpui-unofficial> |

Other forks exist (`gpui-ce`, Longbridge's `gpui-fast`,
`parallax-gpui`); avoid them without a specific reason.

**Default:** when the project uses gpui-component, depend on exactly the
GPUI that gpui-component pins. From gpui-component 1.0.0 (2026-12-14)
that is the official crate:

```toml
[workspace.dependencies]
gpui = "=0.3.0"
gpui_platform = { version = "=0.3.0", features = ["font-kit", "wayland", "x11"] }
gpui-component = "=1.0.0"
```

gpui-component 1.x still depends on `gpui-pre-macros` 0.3.16 for one
derive; that proc macro is the one `gpui-pre` crate left in such a
graph. Up to gpui-component 0.13.0, the pin was a `gpui-pre` snapshot
through an alias such as
`gpui = { package = "gpui-pre", version = "=0.3.14" }`
(<https://crates.io/api/v1/crates/gpui-component/1.0.0/dependencies>).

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

gpui-component pins one GPUI exactly (a `gpui-pre` snapshot up to
0.13.0, the official `gpui` from 1.0.0), so the two move together.

1. **Find the new pair.** Read the new gpui-component version's
   dependencies
   (`https://crates.io/api/v1/crates/gpui-component/<version>/dependencies`)
   and note its exact `gpui` (or `gpui-pre`) requirement. gpui-base must
   be the same version as gpui-component.
2. **Identify the source.** An official `gpui` release names its
   `zed-industries/gpui` commit in each crate's `.cargo_vcs_info.json`;
   a `gpui-pre` snapshot names its Zed commit in the crate description.
   Before a public release, compare the published source with the
   repository at that commit, or record a `cargo vet` audit.
3. **Bump together, in one commit:** `gpui`, `gpui_platform`,
   `gpui_util` (needed by a vendored `gpui_tokio`), `gpui-component` and
   `gpui-base`, each with `=` (on a snapshot, the `gpui-pre*` crates
   instead). If the project vendors `gpui_tokio`, diff it against Zed's
   `crates/gpui_tokio/src/gpui_tokio.rs` at the commit that published
   the release and update it if it changed.
4. **Check the graph:** `Cargo.lock` holds one GPUI: no second `gpui`
   and no `gpui-pre` beside it (gpui-component 1.x's `gpui-pre-macros`
   excepted).
5. **Re-check the skill's gotchas against the new source**, in
   particular: `#[gpui::action]` still absent; `KeyBinding::new` still
   panics; `PENDING_INPUT_TIMEOUT` still 1 s and crate-private;
   `TestWindow` still `pub(crate)`; whether `LiveRegion` has landed;
   whether `Theme` gained a system mode or an appearance subscription;
   whether `ImageSource::Image` still bypasses `image_cache`; the
   `ListState` scroll-handler borrow; the `schemars` major version.
6. **Run the UI tests**, then update the skill's version line and the
   project's dependency record, if it keeps one, in the same commit.
