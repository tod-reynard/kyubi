# gpui\_tokio (vendored)

Zed's bridge between GPUI tasks and a tokio runtime, vendored because it
is not published on crates.io
([docs/dependencies.md](../../docs/dependencies.md#gpui_tokio-vendored)).

- **Origin:** `zed-industries/zed`, commit
  `d68056de83980c92283bc9db0479ab0576e06b15`, `crates/gpui_tokio/`. That
  is the commit whose release workflow published `gpui` 0.3.0 (the
  `trustpub_data` of the crates.io release). GPUI itself now lives in
  `zed-industries/gpui`, which has no `gpui_tokio`. The file is byte for
  byte the one first vendored from `f126950` (the commit `gpui-pre`
  0.3.14 named), checked 2026-12-21.
- **Licence:** Apache-2.0, as upstream. `LICENSE-APACHE` is Zed's
  licence file, identical at both commits, copied because upstream's is
  a link to the repository root's.
- **Dependency mapping:** `gpui` and `gpui_util` are the crates.io
  `gpui` and `gpui_util` 0.3.0 (D137), and `anyhow` and `tokio` are the
  workspace's.
- **Local changes:** the SPDX and origin header,
  `#![forbid(unsafe_code)]`, and an inner `#![allow]` of the clippy
  groups so the file can stay as upstream wrote it. The manifest keeps
  upstream's `[lib]` settings and has an empty `[lints]` table.
- **Re-vendoring:** every GPUI bump compares the file with Zed's copy at
  the commit that published the release, and copies it again if it
  changed, in the same commit as the bump.
