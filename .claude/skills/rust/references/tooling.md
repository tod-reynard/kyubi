# Tooling: Cargo, checks, CI, editors

A local check pipeline, CI and the tools around Cargo. A project's own
recipes and CI win; propose changes to them. Versions are from the
crates.io API and GitHub releases on 2026-11-28; Cargo facts from
`RELEASES.md`, the Cargo CHANGELOG
(<https://doc.rust-lang.org/nightly/cargo/CHANGELOG.html>) and the Cargo
book at 1.100 (<https://doc.rust-lang.org/1.100.0/cargo/>). Nothing here
had been run on that date.

## Contents

- [Before running cargo at all](#before-running-cargo-at-all)
- [Cargo changes agents miss](#cargo-changes-agents-miss)
- [The local pipeline](#the-local-pipeline)
- [CI](#ci)
- [Supply-chain and dependency tools](#supply-chain-and-dependency-tools)
- [Profiles](#profiles)
- [Build speed](#build-speed)
- [rust-analyzer](#rust-analyzer)
- [Unchecked or untested](#unchecked-or-untested)

## Before running cargo at all

- **rustup auto-installs the toolchain** named in `rust-toolchain.toml`
  on the first `cargo` command. rustup 1.28.0 removed this, 1.28.1
  restored it, and it is on by default in rustup 1.29.0
  (<https://github.com/rust-lang/rustup/blob/main/CHANGELOG.md>). That
  first command can download a whole toolchain; where installs need the
  user's go-ahead, get it first. Opt out with `RUSTUP_AUTO_INSTALL=0`.
- `rustup show` in the repository confirms the active toolchain.
  `cargo +x`, `RUSTUP_TOOLCHAIN` and a directory override all beat
  `rust-toolchain.toml`.
- Install tools as prebuilt binaries where they exist (in CI,
  `taiki-e/install-action` v2.90.11, or `cargo binstall --secure`).
  Otherwise `cargo install <tool> --version <x.y.z>`, run from inside
  the repository so the pinned toolchain builds it. `--locked` is a
  no-op since Cargo 1.100, which uses the packaged lockfile by default.
  Tool MSRVs: nextest 1.91, cargo-deny 1.95, cargo-outdated 1.98.

## Cargo changes agents miss

| Version | Change | Consequence |
|---|---|---|
| 1.82 | `cargo info` | Crate metadata without a browser |
| 1.84 | Resolver 3, the default for edition 2024 | A virtual workspace must write `resolver = "3"` itself |
| 1.89 | `cargo fix` and `cargo clippy --fix` select targets like other commands | Pass `--all-targets` to fix tests too |
| 1.90 | lld is the default linker on `x86_64-unknown-linux-gnu` only | Windows MSVC still uses `link.exe` |
| 1.91 | `build.build-dir` with `{workspace-root}`, `{cargo-cache-home}`, `{workspace-path-hash}` | Put intermediates on a fast drive such as a Windows Dev Drive ([windows.md](windows.md)) |
| 1.94 | Config `include`; TOML 1.1 manifests | Keep manifests TOML 1.0 for other tools ([style.md](style.md)) |
| 1.96 | Fixes CVE-2026-5222 and CVE-2026-5223 | Older Cargo is vulnerable |
| 1.97 | `build.warnings` (`CARGO_BUILD_WARNINGS=deny`); `-m` for `--manifest-path`; `resolver.lockfile-path` | Replaces `-D warnings` without busting the cache |
| 1.99 | A built-in `debug` profile (same as `dev`); inherited `default-features = false` overrides | |
| 1.100 | `[lints.cargo]` with `cargo::unused_dependencies`; minimum publish age; a new `build-dir` layout that tools must not parse; `cargo install --locked` is a no-op | See below |

Not available on 1.100: `profile.trim-paths` (stable in 1.101, due
2026-12-24), `-Zscript`, `feature-unification`, and Cranelift as a
backend. `cargo update --breaking` was removed from nightly entirely;
use `cargo upgrade` from cargo-edit 0.13.14. Until trim-paths, a release
build that must keep the build machine's paths out of panic messages
passes `--remap-path-prefix` (inferred).

**Dependency cooldown (1.100).** In `.cargo/config.toml`:

```toml
[registry]
global-min-publish-age = "7 days"
```

The resolver then ignores any version younger than the cooldown unless
it is already in `Cargo.lock` (`resolver.incompatible-publish-age`,
default `deny`; the Cargo 1.100 resolver chapter,
<https://doc.rust-lang.org/1.100.0/cargo/reference/resolver.html>). An
`=` requirement gets no exemption: only the lockfile does. So a
**first resolve** with no lockfile fails if any required version is
younger than the cooldown and no older version matches its requirement
(inferred): an `=` pin, or `^0.20` when 0.20.0 is days old. Every later
bump of a crate published weekly (`gpui-pre`, `vstd` in 2026) meets the
same block.

- Create a first lockfile that needs fresh releases, and do each such
  bump, with `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow` on that one
  command, or wait out the cooldown. Say which in the commit body.
- For a security fix younger than the cooldown:
  `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update -p <name> --precise <version>`.

**`cargo::unused_dependencies`** lints the `[dependencies]` and
`[build-dependencies]` of the selected packages only, so pass
`--workspace`. A target filter such as `--bin foo` stops it linting
`[dependencies]`; `--all-targets` adds nothing, because
`[dev-dependencies]` are never checked (Cargo 1.100 lints reference).
Depending on a crate only to turn on a feature of a transitive
dependency can be a false positive. List what it considered with
`CARGO_LOG=cargo::diagnostics::rules::unused_dependencies=debug cargo check --workspace`.

## The local pipeline

Example `just` recipes (<https://github.com/casey/just>); add one to the
justfile only once it runs. Each runs for every workspace. just uses
`sh` by default; on Windows that is Git for Windows' `sh`, whose
`/usr/bin/link` can shadow MSVC's linker ([windows.md](windows.md)). If
a recipe must run under PowerShell, use just's conditional setting
(`set windows-shell` was deprecated in just 1.56.0):

```just
[windows]
set shell := ["pwsh", "-NoLogo", "-NoProfile", "-Command"]
```

| Recipe | Commands |
|---|---|
| `fmt` | `cargo fmt` (or `cargo verus fmt --all -- --edition 2024` with Verus crates, [style.md](style.md#verus-crates-cargo-verus-fmt)), for each workspace; `uvx tombi@1.11.3 format --offline`; plus the project's existing formatters |
| `lint` | `CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --all-features --locked`; `CARGO_BUILD_WARNINGS=deny cargo doc --workspace --no-deps --locked` ([lints.md](lints.md)) |
| `test` | `cargo nextest run --workspace --locked`; `cargo test --doc --workspace --locked` ([testing.md](testing.md)) |
| `deny` | `cargo deny check`, then `cargo deny --manifest-path nested/Cargo.toml check` for each nested workspace |
| `verify` | `cargo verus verify` with `--no-cheating`, for Verus crates (the verus skill) |
| `check` | `fmt-check lint test deny` (and `verify`), plus the project's other checks |
| `watch` | `bacon clippy` (bacon 3.26.0, AGPL-3.0, a separately installed tool); never cargo-watch, which is archived |

Edit loop: `cargo check` (shares dependency artifacts with clippy, which
recompiles only workspace members), then the full check before a commit.

## CI

Runners on 2026-11-28 (<https://github.com/actions/runner-images>):
`windows-2025` (`windows-latest` ships Visual Studio 2026),
`ubuntu-26.04` (`ubuntu-latest`), `macos-26` (`macos-latest`, arm64).
`actions/checkout` is at v7.0.1, `Swatinem/rust-cache` at v2.9.3.

| Job | Windows | Linux | macOS |
|---|---|---|---|
| fmt-check | | yes | |
| clippy and rustdoc with `CARGO_BUILD_WARNINGS=deny` | yes | yes | yes |
| nextest, then `cargo test --doc` | yes | yes | yes |
| Verus verify, for Verus crates | yes | yes | |
| `cargo deny check`, every workspace | | yes | |
| `cargo insta test --check --unreferenced=reject` | in the tests | yes | |
| `cargo hack check --workspace --each-feature`, weekly | | yes | |
| Fuzz smoke and Miri, on a dated nightly, once unsafe or parsers exist | | yes | |
| cargo-llvm-cov (optional) | | yes | |

Pins:

- `rust-toolchain.toml` at an exact release with rustfmt and clippy (and
  `llvm-tools-preview` if coverage is adopted); a separate dated nightly
  for Miri and fuzzing, checked to have the miri component.
- Tool versions exact: for example `cargo-nextest@0.9.152`,
  `cargo-deny@0.22.2`, `cargo-insta@1.49.0`, `cargo-hack@0.6.46`,
  `cargo-llvm-cov@0.9.2`, `just@1.59.0`, verusfmt 0.7.4, and the Verus
  zip's SHA-256.
- Actions pinned by commit SHA.
- Every `Cargo.lock` committed, `--locked` everywhere.
- Linux runners for a GPUI application need GPUI's system packages
  (xkbcommon, Wayland and X11, Vulkan, fontconfig); copy the list from
  gpui-component's CI (inferred, unchecked).
- Incremental compilation is off by default in CI since 1.99 (detected
  through `CI`).

## Supply-chain and dependency tools

| Tool | Version | Use |
|---|---|---|
| cargo-deny | 0.22.2 (2026-11-27, MSRV 1.95) | Licences, bans, sources, advisories. Shells out to `git`, so git must be on `PATH`. Config facts in [dependencies.md](dependencies.md#denytoml) |
| cargo-vet | 0.10.3 | Audits snapshot-published and single-publisher crates before a public release |
| cargo-audit | 0.23.0 | Redundant beside cargo-deny: it reads the same RustSec database |
| cargo-shear | 1.14.1 | Occasional: also checks dev-dependencies and unlinked files, which Cargo's lint does not |
| cargo-machete | 0.10.1 | Not recommended: regex-based, imprecise |
| cargo-udeps | 0.1.61 | Not recommended: needs nightly |
| cargo-hack | 0.6.46 | `--each-feature` or `--feature-powerset --depth 2` for crates with many features |
| cargo-edit | 0.13.14 | `cargo upgrade` for deliberate major bumps |
| cargo-semver-checks | 0.51.0 | For published libraries; an application need not run it |
| cargo-msrv | 0.19.6 | For libraries with an MSRV policy; a pinned toolchain makes it moot |
| cargo-about | 0.9.3 (2026-10-26, MSRV 1.88) | Generates the third-party licence notices a shipped binary needs, as Zed's `script/generate-licenses` does. Adopt with the first release build |
| cargo-expand | 1.0.128 (2026-11-28, MSRV 1.96) | Reads the expansion of `inventory::submit!`, derives and other macros. Debugging only, never in CI |

## Profiles

Root manifest only (Cargo ignores `[profile.*]` in members). Cargo
1.100's release defaults are `debug = false`, `overflow-checks = false`
and `panic = "unwind"` (Cargo book, profiles). A release profile copied
from memory often adds `panic = "abort"`, which turns any task panic
into a process abort and defeats supervision that relies on a panic
surfacing as a `JoinError`
([async.md](async.md#structured-concurrency-and-cancellation)).

```toml
[profile.release]
debug = "line-tables-only"   # symbolized crash backtraces
lto = "thin"
codegen-units = 1
# panic stays "unwind" where tasks are supervised through JoinError. Never "abort" there.
# overflow-checks: decide explicitly and say why in the commit;
# true turns a missed checked_* into a panic instead of a silent wrap.

[profile.dev.package]
taffy = { opt-level = 3 }    # GPUI layout; Zed does the same
resvg = { opt-level = 3 }
```

Zed's release profile is `debug = "limited"`, `lto = "thin"`,
`codegen-units = 1`, with no `panic` key; its `[profile.dev.package]`
raises `taffy`, `resvg`, `syn`, `quote`, `proc-macro2` and `serde_json`.
Measure before adding more `opt-level` overrides. For `[profile.dev]`'s
`debug`, see the next section.

## Build speed

- sccache 0.20.1 does not cache incrementally compiled crates (workspace
  members in dev builds) by default, nor crates that invoke the linker
  (bins, dylibs, proc macros), and errors when `CARGO_INCREMENTAL=1` is
  set without `SCCACHE_ALLOW_INCREMENTAL`
  (<https://github.com/mozilla/sccache/blob/main/docs/Rust.md>). It
  helps CI and dependency builds, not the edit loop. In CI, rust-cache
  is simpler.
- The Cargo book's "Optimizing Build Performance" chapter (1.92)
  suggests `debug = "line-tables-only"` for workspace crates and
  `debug = false` for `[profile.dev.package."*"]` (Zed uses
  `debug = "limited"`, which keeps more module-level information).
- Windows MSVC links with `link.exe`; `rust-lld` is opt-in. Measure
  before switching.
- The 1.100 `build-dir` layout breaks tools that parse `target/` paths.
  Check cargo-verus, rust-cache and cargo-llvm-cov against it before
  relying on them together (inferred risk).

## rust-analyzer

Commit a root `rust-analyzer.toml` with the import settings from
[style.md](style.md#imports). Settings worth sharing in editor configs
(<https://rust-analyzer.github.io/book/configuration.html>):

- `rust-analyzer.linkedProjects = ["Cargo.toml", "nested/Cargo.toml"]`
  when there are several workspaces.
- `rust-analyzer.check.command = "clippy"` (default `check`) and
  `rust-analyzer.check.allTargets = true`.
- `rust-analyzer.cargo.targetDir = true`, so rust-analyzer does not lock
  the build directory against command-line builds, at the cost of
  duplicate artifacts.
- Inside `verus!`, verus-analyzer serves better than rust-analyzer
  (inferred).

## Unchecked or untested

- Where `cargo deny --manifest-path nested/Cargo.toml check` looks for
  `deny.toml` (the root file or none). Pass `--config deny.toml`
  explicitly if it does not find the root one; confirm with
  `cargo deny --help` on first use.
- Whether `--all-features` is safe across a workspace
  ([lints.md](lints.md#unchecked-or-untested)).
- The GPUI system packages for Linux CI.
