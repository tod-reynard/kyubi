# gpui\_tokio (vendored)

Zed's bridge between GPUI tasks and a tokio runtime, vendored because it
is not published on crates.io or in the `gpui-pre` family
([docs/dependencies.md](../../docs/dependencies.md#gpui_tokio-vendored)).

- **Origin:** `zed-industries/zed`, commit
  `f126950f9d3b62666f97437ae5d4ccac2272c4db`, `crates/gpui_tokio/`. That
  is the commit `gpui-pre` 0.3.14 names ("snapshot of zed@f126950").
- **Licence:** Apache-2.0, as upstream. `LICENSE-APACHE` is Zed's
  licence file at that commit, copied because upstream's is a link to
  the repository root's.
- **Dependency mapping:** `gpui` is `gpui-pre =0.3.14` (renamed `gpui`),
  `gpui_util` is `gpui-pre-util =0.3.14` (renamed `gpui_util`), and
  `anyhow` and `tokio` are the workspace's.
- **Local changes:** the SPDX and origin header,
  `#![forbid(unsafe_code)]`, and an inner `#![allow]` of the clippy
  groups so the file can stay as upstream wrote it. The manifest keeps
  upstream's `[lib]` settings and has an empty `[lints]` table.
- **Re-vendoring:** every `gpui-pre` bump copies the file again from the
  new snapshot's commit, in the same commit as the bump.
