# Tooling: Cargo, checks, CI, editors

The local check pipeline, CI and the tools around Cargo. Everything is
**proposed** and nothing in it runs yet: there is no workspace, and
installing the toolchain and tools waits on the user (Q3). Versions are
from the crates.io API and GitHub releases on 2026-11-28; Cargo facts
from `RELEASES.md` and the Cargo book at 1.100. The research record is
[rust-tooling-testing.md](../../../../docs/research/rust-tooling-testing.md).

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
  restored it, and it is on by default in rustup 1.29.0. In kyubi that
  first command downloads Rust 1.100.0, which needs the user's go-ahead
  (Q3). Opt out with `RUSTUP_AUTO_INSTALL=0`.
- `rustup show` in the repository confirms the active toolchain.
  `cargo +x`, `RUSTUP_TOOLCHAIN` and a directory override all beat
  `rust-toolchain.toml`.
- Install tools as prebuilt binaries where they exist (in CI,
  `taiki-e/install-action` v2.90.11, or `cargo binstall --secure`).
  Otherwise `cargo install <tool> --version <x.y.z>`, run from inside
  the repository so the pinned toolchain builds it. `--locked` is a
  no-op since Cargo 1.100, which uses the packaged lockfile by default.
  Tool MSRVs: nextest 1.91, cargo-deny 1.95, cargo-outdated 1.98, all
  within 1.100.

## Cargo changes agents miss

| Version | Change | For kyubi |
|---|---|---|
| 1.82 | `cargo info` | Crate metadata without a browser |
| 1.84 | Resolver 3, the default for edition 2024 | A virtual workspace must write `resolver = "3"` itself |
| 1.89 | `cargo fix` and `cargo clippy --fix` select targets like other commands | Pass `--all-targets` to fix tests too |
| 1.90 | lld is the default linker on `x86_64-unknown-linux-gnu` only | Windows MSVC still uses `link.exe` |
| 1.91 | `build.build-dir` with `{workspace-root}`, `{cargo-cache-home}`, `{workspace-path-hash}` | Put intermediates on a Dev Drive ([windows.md](windows.md)) |
| 1.94 | Config `include`; TOML 1.1 manifests | Keep manifests TOML 1.0 ([style.md](style.md)) |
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
default `deny`; the Cargo 1.100 resolver chapter). An `=` requirement
gets no exemption: only the lockfile does. This bites kyubi's
**first resolve**, because no lockfile exists and, as of 2026-11-28,
several required versions are under seven days old: matrix-sdk,
matrix-sdk-ui and matrix-sdk-test 0.20.0 (2026-11-25), gpui-pre 0.3.14
and gpui-component and gpui-base 0.11.0 (2026-11-23), and vstd
`0.0.0-2026-11-22-0344` (2026-11-22). With no older version matching an
`=` pin or `^0.20`, resolution should fail (inferred). Every later
weekly `gpui-pre` or `vstd` bump meets the same block.

- Create the first lockfile, and do each `gpui-pre` or `vstd` bump, with
  `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow` on that one command,
  or wait out the cooldown. Say which in the commit body.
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

Planned `just` recipes, added to the justfile only when each runs
(AGENTS.md). Each runs for both workspaces. The justfile uses `sh`; on
Windows that is Git for Windows' `sh`, whose `/usr/bin/link` can shadow
MSVC's linker ([windows.md](windows.md)). If a recipe must run under
PowerShell, use just's conditional setting (`set windows-shell` was
deprecated in just 1.56.0):

```just
[windows]
set shell := ["pwsh", "-NoLogo", "-NoProfile", "-Command"]
```

| Recipe | Commands |
|---|---|
| `fmt` | `cargo verus fmt --all -- --edition 2024` (and `-m tor/Cargo.toml`); `uvx tombi@1.11.3 format --offline`; then the existing rumdl and `just sync-skills` steps, never dropped ([style.md](style.md#verified-crates-cargo-verus-fmt)) |
| `lint` | `CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --all-features --locked`; `CARGO_BUILD_WARNINGS=deny cargo doc --workspace --no-deps --locked` ([lints.md](lints.md)) |
| `test` | `cargo nextest run --workspace --locked`; `cargo test --doc --workspace --locked` ([testing.md](testing.md)) |
| `deny` | `cargo deny check`, then `cargo deny --manifest-path tor/Cargo.toml check` |
| `verify` | the `cargo verus verify` line from verification.md, with `--no-cheating` (the verus skill) |
| `check` | `fmt-check lint test deny verify md-check skills-check` |
| `watch` | `bacon clippy` (bacon 3.26.0, AGPL-3.0, a separately installed tool); never cargo-watch, which is archived |

Edit loop: `cargo check` (shares dependency artifacts with clippy, which
recompiles only workspace members), then `just check` before a commit.

## CI

Runners: `windows-2025` (`windows-latest` ships Visual Studio 2026),
`ubuntu-26.04` (`ubuntu-latest`), `macos-26` (`macos-latest`, arm64).
`actions/checkout` is at v7.0.1, `Swatinem/rust-cache` at v2.9.3.

| Job | Windows | Linux | macOS |
|---|---|---|---|
| fmt-check, `cargo verus fmt --check` | | yes | |
| clippy and rustdoc with `CARGO_BUILD_WARNINGS=deny` | yes | yes | yes |
| nextest, then `cargo test --doc` | yes | yes | yes |
| Verus verify, erasure, pins, trust audit (verification.md) | yes | yes | |
| `cargo deny check`, both workspaces | | yes | |
| `cargo insta test --check --unreferenced=reject` | in the tests | yes | |
| `cargo hack check --workspace --each-feature`, weekly | | yes | |
| Fuzz smoke and Miri, on a dated nightly, once unsafe or the parsers exist | | yes | |
| cargo-llvm-cov (optional) | | yes | |

Pins:

- `rust-toolchain.toml` at 1.100.0 with rustfmt and clippy (and
  `llvm-tools-preview` if coverage is adopted); a separate dated nightly
  for Miri and fuzzing, checked to have the miri component.
- Tool versions exact: `cargo-nextest@0.9.152`, `cargo-deny@0.22.2`,
  `cargo-insta@1.49.0`, `cargo-hack@0.6.46`, `cargo-llvm-cov@0.9.2`,
  `just@1.59.0`, verusfmt 0.7.4, and the Verus zip's SHA-256.
- Actions pinned by commit SHA.
- Both `Cargo.lock` files committed, `--locked` everywhere.
- Linux runners need GPUI's system packages (xkbcommon, Wayland and X11,
  Vulkan, fontconfig); copy the list from gpui-component's CI (inferred,
  unchecked).
- Incremental compilation is off by default in CI since 1.99 (detected
  through `CI`).

## Supply-chain and dependency tools

| Tool | Version | Use |
|---|---|---|
| cargo-deny | 0.22.2 (2026-11-27, MSRV 1.95) | Licences, bans, sources, advisories. Shells out to `git`, so git must be on `PATH`. Config facts in [dependencies.md](dependencies.md#denytoml) |
| cargo-vet | 0.10.3 | Audits `gpui-pre` snapshots and single-publisher crates before a public release (D2, Q4) |
| cargo-audit | 0.23.0 | Not run: it reads the same RustSec database cargo-deny does |
| cargo-shear | 1.14.1 | Occasional: also checks dev-dependencies and unlinked files, which Cargo's lint does not |
| cargo-machete | 0.10.1 | Not used: regex-based, imprecise |
| cargo-udeps | 0.1.61 | Not used: needs nightly |
| cargo-hack | 0.6.46 | `--each-feature` or `--feature-powerset --depth 2` for the per-module features (D10) |
| cargo-edit | 0.13.14 | `cargo upgrade` for deliberate major bumps |
| cargo-semver-checks | 0.51.0 | Not used: kyubi publishes no library |
| cargo-msrv | 0.19.6 | Not used: the toolchain is pinned |
| cargo-about | 0.9.3 (2026-10-26, MSRV 1.88) | Generates the third-party licence notices a shipped binary needs, as Zed's `script/generate-licenses` does. Adopt with the first release build (kyubi is GPL-3.0-or-later, D21) |
| cargo-expand | 1.0.128 (2026-11-28, MSRV 1.96) | Reads the expansion of `inventory::submit!` ([Q53](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)), `#[derive(Setting)]` and other macros. Debugging only, never in CI |

## Profiles

**Proposed**, root manifest only (Cargo ignores `[profile.*]` in
members). Cargo 1.100's release defaults are `debug = false`,
`overflow-checks = false` and `panic = "unwind"` (Cargo book, profiles).
A release profile copied from memory often adds `panic = "abort"`, which
turns any task panic into a process abort and defeats the actor
supervision that relies on a panic surfacing as a `JoinError`
([async.md](async.md#structured-concurrency-and-cancellation)).

```toml
[profile.release]
debug = "line-tables-only"   # symbolized crash backtraces (logging.md)
lto = "thin"
codegen-units = 1
# panic stays "unwind": account actors are supervised through JoinError. Never "abort".
# overflow-checks: decide explicitly with the first root manifest and say why in the commit;
# true turns a missed checked_* into a panic instead of a silent wrap.

[profile.dev.package]
taffy = { opt-level = 3 }    # GPUI layout (a gpui-pre 0.3.14 dependency); Zed does the same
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
  set without `SCCACHE_ALLOW_INCREMENTAL`. It helps CI and dependency
  builds, not the edit loop. In CI, rust-cache is simpler.
- The Cargo book's "Optimizing Build Performance" chapter (1.92)
  suggests `debug = "line-tables-only"` for workspace crates and
  `debug = false` for `[profile.dev.package."*"]`. That is the proposed
  `[profile.dev]` (Zed uses `debug = "limited"`, which keeps more
  module-level information).
- Windows MSVC links with `link.exe`; `rust-lld` is opt-in. Measure
  before switching.
- The 1.100 `build-dir` layout breaks tools that parse `target/` paths.
  Check cargo-verus, rust-cache and cargo-llvm-cov against it before
  relying on them together (inferred risk).

## rust-analyzer

Commit a root `rust-analyzer.toml` with the import settings from
[style.md](style.md#imports). Settings worth sharing in editor configs:

- `rust-analyzer.linkedProjects = ["Cargo.toml", "tor/Cargo.toml"]`,
  because there are two workspaces.
- `rust-analyzer.check.command = "clippy"` (default `check`) and
  `rust-analyzer.check.allTargets = true`.
- `rust-analyzer.cargo.targetDir = true`, so rust-analyzer does not lock
  the build directory against command-line builds, at the cost of
  duplicate artifacts.
- Inside `verus!`, verus-analyzer serves better than rust-analyzer
  (inferred).

## Unchecked or untested

- Where `cargo deny --manifest-path tor/Cargo.toml check` looks for
  `deny.toml` (the root file or none). Pass `--config deny.toml`
  explicitly if it does not find the root one; confirm with
  `cargo deny --help` on first use.
- Whether `--all-features` is safe across the workspace
  ([lints.md](lints.md#unchecked-or-untested)).
- The GPUI system packages for Linux CI.
