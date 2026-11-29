# Research: Rust tooling-testing (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Scope and method

I checked every version below against the crates.io API on 2026-11-28,
looking at the newest non-yanked version and its publish date. Behaviour
claims come from primary sources I read in full: Rust `RELEASES.md` on
master, the Cargo book (changelog, lints, resolver, config,
build-performance), the Rust 1.100.0 blog post, the nextest site,
cargo-deny's CHANGELOG, template and book, the matrix-rust-sdk source at
tag `matrix-sdk-0.20.0`, the READMEs of Miri, cargo-fuzz, afl.rs,
cargo-llvm-cov, cargo-shear, cargo-watch, sccache and just, the Rust
Fuzz Book, the unstable book's sanitizer page, the rustup book and
CHANGELOG, rust-analyzer's configuration page, the clippy book,
rustfmt's Configurations.md, Microsoft's Dev Drive page and GitHub's
runner-images README. Each claim is labelled **[verified]** (I read the
source or docs) or **[inferred]** (my judgement or recall, not checked).

**Retrieval limits:**

- GitHub's REST API rate-limited me after a few calls, and `gh` is not
  authenticated. For most repos, "maintenance status" therefore rests on
  crates.io release dates.
- I confirmed archived status only for cargo-watch.
- docs.rs does not document `matrix_sdk::test_utils`, because docs.rs
  builds without the `testing` feature. I read the source at the tag
  instead.

**Date correction:** Rust 1.100.1 was published **2026-11-27**
(`channel-rust-stable.toml` has `date = "2026-11-27"`, and the blog URL
is dated 11/27). Its version string carries the commit date 2026-11-25,
which explains the 11-25 in the task brief. It fixes only one
regression: some types were not inferred as implementing `Iterator`,
caused by the unstable const `Iterator`. kyubi stays on 1.100.0 for
Verus (D1). If code hits a spurious "does not implement Iterator" error,
that is this known 1.100.0 regression, not a bug in kyubi
**[verified: RELEASES.md]**.

## 1. Cargo and toolchain changes the skill must teach (2025–2026)

All **[verified: RELEASES.md and Cargo book CHANGELOG]** unless marked.

| Version | Change | What it means for kyubi |
|---|---|---|
| 1.82 | `cargo info` | Look up crate metadata without a browser |
| 1.84 | resolver `"3"` stabilized. It is the default on edition 2024 and changes `resolver.incompatible-rust-versions` to `fallback` | A **virtual workspace has no package edition, so set `resolver = "3"` in `[workspace]` explicitly** (resolver doc: "If using a virtual workspace, the version should be…") |
| 1.89 | `cargo fix` and `cargo clippy --fix` select targets like other commands | Pass `--all-targets` when tests should be fixed too |
| 1.90 | `cargo publish --workspace`; **lld by default on `x86_64-unknown-linux-gnu` only** | Windows MSVC still uses `link.exe` by default |
| 1.91 | `build.build-dir`, with templates `{workspace-root}`, `{cargo-cache-home}`, `{workspace-path-hash}` | Useful for putting intermediates on a Dev Drive |
| 1.92 | New Cargo book chapter "Optimizing Build Performance" | Its advice includes `debug = "line-tables-only"` for workspace crates and `debug = false` for `profile.dev.package."*"` |
| 1.94 | Config `include` key; TOML 1.1 parsing (using it raises the development MSRV); `pubtime` in the index | |
| 1.96 | Fixes CVE-2026-5222 and CVE-2026-5223 | Older Cargo is vulnerable |
| 1.97 | **`build.warnings`** (`CARGO_BUILD_WARNINGS=deny`), `resolver.lockfile-path`, `-m` for `--manifest-path` | Replaces `RUSTFLAGS=-Dwarnings` in CI. Changing RUSTFLAGS invalidates the build cache **[inferred]** |
| 1.99 | Built-in `debug` profile, the same as `dev` for now; edition-2024 members can override an inherited dependency's `default-features = false` | |
| **1.100** | `[lints.cargo]` with **`cargo::unused_dependencies`** (warn by default); **minimum publish age** (`registry.global-min-publish-age`, `registries.<name>.min-publish-age`, `resolver.incompatible-publish-age`, default `deny`); **new build-dir layout**, which tools should not parse; **`cargo install --locked` is now a no-op** because the tarball's lockfile is used by default | See below |
| 1.101 (beta, stable 2026-12-24) | **`profile.trim-paths` stable**; `build.profile` and `install.profile`; Cargo fetches with the git CLI by default; `OUT_DIR` no longer leaks into `cargo run` | Not available on 1.100.0. On 1.100, kyubi's privacy posture needs `--remap-path-prefix` to keep the user's paths out of panic messages and binaries **[inferred]** |

**Still unstable:**

- `-Zscript`: every entry for it in 1.100 and 1.101 is under "Nightly
  only" **[verified]**.
- `-Zfeature-unification` / `resolver.feature-unification`
  **[verified]**.
- Cranelift as a codegen backend **[verified]**.
- `cargo update --breaking` was **removed entirely** from nightly in the
  1.100 cycle (PR #17333). Use `cargo upgrade` from cargo-edit
  **[verified]**.

**`[lints.cargo]`.** Its groups are `cargo::default`, `correctness`,
`style`, `suspicious`, `pedantic` and `restriction`. The warn-by-default
lints include `unused_dependencies`, `unused_workspace_dependencies`,
`unused_workspace_package_fields`, `missing_lints_inheritance` and
`unknown_lints`. `unused_dependencies` is limited:

- It only fires when every target that could use a dependency table is
  built.
- It never checks `[dev-dependencies]`.
- `cargo check --bin foo` skips `[dependencies]`.
- Hidden candidates can be listed with
  `CARGO_LOG=cargo::diagnostics::rules::unused_dependencies=debug cargo check --workspace --all-targets`.

**[verified: Cargo lints page and build-performance guide]**

**Dependency cooldown for kyubi:**

- Set `registry.global-min-publish-age = "7 days"` in
  `.cargo/config.toml`. This suits the supply-chain worry in D2.
- Versions already in `Cargo.lock` stay allowed. For a security fix
  younger than the cooldown, run `cargo update -p X --precise V` with
  `resolver.incompatible-publish-age = "allow"` set for that one
  command.
- `gpui-pre` is pinned `=0.3.14` and locked, so the cooldown does not
  block it.

**[verified for the keys; inferred for the policy]**

**rustup 1.29.0 (2026-03-05).**

- Automatic install of the toolchain named in `rust-toolchain.toml` is
  **on by default**. 1.28.0 removed it and 1.28.1 restored it.
- You can opt out with `RUSTUP_AUTO_INSTALL=0` or
  `rustup set auto-install disable`.
- For kyubi this matters because the first `cargo` command in the
  repository downloads 1.100.0. Q3 says installing toolchains needs the
  user's go-ahead, so agents must not run cargo there until Q3 is
  answered.

**[verified: rustup CHANGELOG; the Q3 link is inferred]**

## 2. Testing

**Test runner: cargo-nextest 0.9.152 (2026-11-13; MSRV 1.91; active,
roughly weekly releases)** **[verified]**

- Configuration lives in `.config/nextest.toml` at the workspace root.
  Profiles are chosen with `-P`/`--profile`, and `inherits` has worked
  since 0.9.115. Do not start a profile name with `default-`, which is
  reserved.
- Useful keys:
  `nextest-version = { required = "…", recommended = "…" }`, `fail-fast`
  (bool or `{ max-fail = N }`), `retries` (count or
  `{ backoff, count, delay }`),
  `slow-timeout = { period, terminate-after, grace-period }` (default 60
  s with no termination), `leak-timeout`, `test-threads`,
  `threads-required`, `[test-groups.<name>] max-threads`,
  `[profile.<name>.junit] path`.
- Setup and wrapper scripts are still behind
  `experimental = ["setup-scripts" | "wrapper-scripts"]`.
- **Doctests are not supported.** nextest's docs say "run doctests in a
  separate step with `cargo test --doc`". Miri's README says the same
  (nextest issue #16).
- Prebuilt binaries exist for Windows x86_64. In CI, install with
  `taiki-e/install-action` (v2.90.11) or
  `cargo binstall cargo-nextest --secure`.
- The nextest-runner library is at 0.130.0.

Proposed `.config/nextest.toml` **[inferred policy, verified keys]**:

```toml
nextest-version = { required = "0.9.152" }
[profile.default]
slow-timeout = { period = "60s", terminate-after = 3 }
[profile.ci]
fail-fast = false
[profile.ci.junit]
path = "junit.xml"
```

Keep `retries = 0`. A flaky test is a bug to fix, not something to
retry.

**Organizing tests** **[inferred house style]**:

- Unit tests go in `#[cfg(test)] mod tests { use super::*; … }` at the
  bottom of the file.
- Integration tests go in `tests/`. Prefer one binary per crate
  (`tests/it/main.rs` with submodules), because each file in `tests/`
  links a separate executable, which is slow on MSVC.
- `#[cfg(test)]` code is invisible to other crates. Share helpers in two
  ways:
  - A `kyubi-test-support` crate with `publish = false`, used only as a
    dev-dependency.
  - A `testing` feature gating
    `#[cfg(any(test, feature = "testing"))] pub mod test_utils;`. This
    is exactly matrix-sdk's pattern
    **[verified: matrix-sdk lib.rs L113-114]**.
- Clippy has the config keys `allow-unwrap-in-tests`,
  `allow-expect-in-tests`, `allow-panic-in-tests`,
  `allow-indexing-slicing-in-tests`, `allow-print-in-tests` and
  `allow-dbg-in-tests`. It also has the lints
  `tests_outside_test_module` (restriction), `redundant_test_prefix`
  (restriction) and `ignore_without_reason` (pedantic)
  **[verified: clippy book and CHANGELOG]**.

**Fixtures and parametrized tests:** rstest **0.29.0** (2026-11-22, MSRV
1.85; frequent breaking 0.x bumps, so pin the minor version)
**[verified]**. test-case 3.4.1 is the lighter alternative.

**Property testing:**

| Crate | Version (date) | Use |
|---|---|---|
| **proptest** | **1.12.0** (2026-10-10, proptest-rs org); proptest-derive 0.9.0, proptest-state-machine 0.9.0 | **Default.** It suits TODO.md's random-edit-sequence tests for the layout tree, the lossless-edit property test, and the differential parser tests against ruma. Commit the `proptest-regressions/` files |
| quickcheck | 1.1.0 (2026-02-10) | First release since 2021, so maintained but minimal |
| bolero | 0.13.7 (2026-10-03); cargo-bolero 0.13.5 | One harness runs under `cargo test` and under fuzz engines. Worth considering only if fuzz and property targets should share code |

**[verified versions; recommendation inferred]**

**Snapshot testing: insta 1.49.0 and cargo-insta 1.49.0** (2026-10-03)
**[verified: insta lib.rs and cargo-insta cli.rs]**

- Features: `json`, `yaml`, `csv`, `redactions` (redactions are opt-in),
  and others.
- `INSTA_UPDATE` modes are `auto` (the default: `no` on CI, `new`
  otherwise), `new`, `always`, `unseen`, `no` and `force`.
- CI: `cargo insta test --check --unreferenced=reject`. `--unreferenced`
  accepts `auto|reject|delete|warn|ignore`.
- cargo-insta can drive nextest with `--test-runner nextest` (plus
  `--nextest-profile`). It runs doctests separately unless
  `--disable-nextest-doctest` is given.
- Use redactions for nondeterministic values: event IDs, timestamps,
  `acct-` UUIDs, ports.
- **Agents must not run `cargo insta accept` or set
  `INSTA_UPDATE=always` to make a test pass.** Show the diff with
  `cargo insta review` or `pending-snapshots` and justify each change
  **[inferred policy]**.

**Mocking:**

- mockall **0.15.0** (2026-06-28) is active **[verified]**.
- House rule: put a boundary behind a trait you own and write a
  hand-written fake. The design's `AccountHandle` fake is the model. Use
  mockall only for wide traits where call expectations themselves are
  the assertion **[inferred]**.
- For HTTP, wiremock **0.6.5** (2025-08-24) has had no release for 15
  months, but no RustSec advisory exists and matrix-sdk 0.20 depends on
  it (`^0.6.5`) **[verified]**. Alternatives are httpmock 0.9.0 and
  mockito 1.7.2.
- No RustSec package page exists for any of: cargo-watch, wiremock,
  mockall, quickcheck, divan, proptest, criterion, insta, rstest,
  serial_test, loom, tokio-test, pretty_assertions, assert_matches,
  mockito, httpmock, test-case **[verified via
  rustsec.org/packages/<name>.html returning 404, with known-advisory
  crates returning 200 as a control]**.

**Matrix test helpers** **[verified: matrix-sdk 0.20.0 source]**:

- matrix-sdk 0.20.0 has a **`testing`** feature that enables `wiremock`,
  `matrix-sdk-test`, `matrix-sdk-base/testing`, the sqlite testing
  helpers, `strass` and `regex`. It exposes
  `matrix_sdk::test_utils::mocks::MatrixMockServer`, a wiremock
  `MockServer` with more than 100 `mock_*` endpoint builders.
- Usage: `MatrixMockServer::new().await`, then
  `.client_builder().build().await`,
  `.mock_room_state_encryption().plain().mount().await`,
  `.sync_joined_room(&client, room_id)`, `.mock_room_send().ok(...)`.
  Each mock can be `mount` or `mount_as_scoped`, with `error500` and
  `respond_with` available.
- **matrix-sdk-test 0.20.0** (2026-11-25, Apache-2.0, MSRV 1.96) is
  published on crates.io. It provides `async_test`, `event_factory`,
  `SyncResponseBuilder`,
  `JoinedRoomBuilder`/`InvitedRoomBuilder`/`KnockedRoomBuilder`/`LeftRoomBuilder`,
  `test_json`, `DEFAULT_TEST_ROOM_ID` and `ruma_response_from_json`.
- **Neither appears on docs.rs**, which builds matrix-sdk without
  `testing`. Read the source at the pinned tag.
- Recommendation for kyubi-matrix:
  `[dev-dependencies] matrix-sdk = { workspace = true, features = ["testing"] }`
  and `matrix-sdk-test = "=0.20.0"`, both locked to the same release as
  matrix-sdk. The wiremock version then comes from matrix-sdk
  **[inferred]**.

**Concurrency testing:**

- loom 0.7.3 (2026-11-08, first release since 2024-04) and shuttle
  0.9.10 (awslabs, several releases in October and November 2026)
  **[verified]**.
- kyubi's design is channels between actors with no custom lock-free
  code, so neither is needed at first. Use loom only for a hand-written
  synchronization primitive. Shuttle is the randomized-scheduler option,
  including for async code.
- For D11's random start delays, use tokio's paused clock:
  `#[tokio::test(start_paused = true)]`, which needs tokio's `test-util`
  feature.

**[inferred]**

**Benchmarks:**

- criterion **0.8.2** (2026-02-04; the repo moved to the `criterion-rs`
  org) is the safe default.
- divan 0.1.21 has had no release since 2025-04-10, although Cargo
  ported its own benchmark to divan in the 1.102 cycle.
- gungraun 0.20.1 (2026-11-28, the renamed iai-callgrind) counts
  instructions under Valgrind, so it runs on Linux only. It is the
  option for stable numbers in CI.

**[verified versions; recommendation inferred]**

**Fuzzing:**

- cargo-fuzz 0.13.2 with libfuzzer-sys 0.4.13 needs **nightly**. The
  **README says "only on Unix-like operating systems (not Windows)"**,
  but the **Rust Fuzz Book has a "Fuzzing on Windows" chapter** using
  MSVC AddressSanitizer: the Visual Studio component "C++
  AddressSanitizer" plus the ASan DLL directory on PATH. The two
  upstream sources conflict.
- afl / cargo-afl 0.19.0 (2026-11-27) supports "x86-64 Linux, x86-64
  macOS, and ARM64 macOS".
- Recommendation: put the planned `kyubi-socks` `feed` fuzz target under
  `fuzz/`, built with cargo-fuzz. Run a short smoke fuzz in Linux CI on
  a pinned nightly. Seed the corpus with the recorded handshake
  fixtures.

**[verified docs; recommendation inferred]**

**Coverage:** cargo-llvm-cov **0.9.2** (2026-11-20).

- It is "confirmed to work" on `{x86_64,i686}-pc-windows-msvc`. It does
  not work by default on `x86_64-pc-windows-gnu` or
  `aarch64-pc-windows-msvc`, as of the README's 2025-12-30 note.
- It supports `cargo llvm-cov nextest`.
- Branch coverage (`--branch`) and doctest coverage (`--doctests`) need
  nightly.
- It needs the rustup component `llvm-tools-preview`.

**[verified]**

**Miri** **[verified: Miri README]**:

- Nightly only: `rustup +nightly component add miri`.
- Every Tier 1 target is supported, but "Windows is supported less
  well". On a Windows host, use `--target x86_64-unknown-linux-gnu`.
- No networking and no FFI, so matrix-sdk, tokio I/O, GPUI and arti are
  out of scope.
- `cargo miri nextest run` runs tests in parallel. It cannot detect
  races between tests.
- `-Zmiri-many-seeds` explores more executions.
- For kyubi: put `#![forbid(unsafe_code)]` in every crate except a
  documented few, such as vendored `gpui_tokio` if it needs unsafe. Add
  a Linux Miri job only for crates that contain `unsafe` **[inferred]**.

**Sanitizers:** still `-Zsanitizer=…` on nightly, which needs
`-Zbuild-std`. The unstable book lists AddressSanitizer targets as
Apple, Fuchsia, FreeBSD and Linux (x86_64 and aarch64);
**windows-msvc is not listed** **[verified]**. Priority for kyubi is
low.

## 3. Quality gates and supply chain

**cargo-deny 0.22.2 (2026-11-27; MSRV 1.95)**
**[verified: CHANGELOG, template, book]**

- Sections: `[graph]`, `[output]`, `[advisories]`, `[licenses]` (plus
  `[licenses.private]`), `[bans]` (plus `bans.build` and
  `bans.std-replacements`), and `[sources]` (plus
  `[sources.allow-org]`).
- Changes since 2025 that make old configurations or old knowledge
  wrong:
  - The `version` field is unused. `vulnerability`,
    `unsound`-as-a-level, `notice` and `severity-threshold` were
    **removed and now error**.
  - `unsound` and `unmaintained` became **scopes**
    (`all|workspace|transitive|none`). Both now
    **default to `workspace`**: `unsound` since 0.19.0 and
    `unmaintained` since 0.22.0.
  - 0.19.1 dropped the `rustsec` crate for its own advisory parser and
    **shells out to `git`**, so `git` must be on PATH. It also fixed
    `maximum-db-staleness` to 90 days.
  - 0.20 reworked the CLI and removed deprecated flags.
  - 0.21 also looks for its configuration under `.config/`. It added
    `advisories.ignore-expiry` and per-ignore `expiry` and `allow`, plus
    the diagnostics `unmatched-allow-build-script` and
    `allowed-crate-without-build-script`. It deprecated
    `git-fetch-with-cli`.
  - 0.22 added the `advisory-withdrawn` diagnostic.
  - 0.22.1 added `advisories.patched`.
- Other useful keys: `bans.deny` entries take
  `{ crate, wrappers, reason }`; `bans.build.executables` (default
  `deny`) and `interpreted`; `bans.std-replacements`;
  `bans.allow-workspace`; `licenses.include-build`.

kyubi's `deny.toml` **[inferred]**:

- An explicit `licenses.allow` list that leaves out GPL and AGPL until
  Q2 decides the licence (D3).
- A `bans.deny` entry for each HTTP client crate, with `reason` and with
  `wrappers` limited to the crates that may use it. This is the plan in
  privacy-and-security.md.
- `sources`: `unknown-registry = "deny"`, `unknown-git = "deny"`, and
  `allow-git` empty. The Zed git URL goes there only if Q4 moves to a
  git pin.
- `multiple-versions = "warn"`. The GPUI plus matrix-sdk graph will have
  many duplicates.
- Use `ignore` entries with `expiry` and `reason`.
- Run it in both workspaces.

**Other supply-chain tools:**

- cargo-audit **0.23.0** (2026-11-10) mostly duplicates `deny`'s
  advisories check, so skip it **[verified version; inferred]**.
- cargo-vet **0.10.3** (2026-10-22, Mozilla) is the tool D2 already
  names for auditing the `gpui-pre` snapshot before a release.
- cargo-crev 0.27.1 (2026-04-12) is maintained but seldom used
  **[inferred]**.

**Unused dependencies:**

- Cargo's own `cargo::unused_dependencies` is now the first line.
- cargo-shear **1.14.1** (2026-11-13) is self-described as
  feature-complete. Its README compares it with Cargo's lints: it also
  checks dev-dependencies and finds unlinked files without compiling.
- cargo-machete 0.10.1 is fast and imprecise (regex-based).
- cargo-udeps 0.1.61 needs nightly.
- Recommendation: rely on Cargo's lint and run cargo-shear now and then
  **[verified; recommendation inferred]**.

**Feature combinations:** cargo-hack **0.6.46** runs
`cargo hack check --workspace --each-feature` (or
`--feature-powerset --depth 2`). It fits the per-module features in D10
**[verified flags]**.

**Other tools:**

| Tool | Version | Recommendation |
|---|---|---|
| cargo-semver-checks | 0.51.0 | Irrelevant: kyubi publishes no libraries |
| cargo-msrv | 0.19.6, 0.20 in beta | Unneeded with a pinned toolchain. Set `rust-version = "1.100"` in `[workspace.package]` so resolver 3's `fallback` takes effect |
| cargo-edit | 0.13.14 | Provides `cargo upgrade` |
| cargo-outdated | 0.20.0 | Needs Rust 1.98+ to build |
| bacon | 3.26.0 | Use for watch mode |
| cargo-watch | 8.5.3 | **Repository archived; last release 2024-10-02.** Use bacon or watchexec-cli 2.8.0 instead **[verified: GitHub `archived: true`]** |
| cargo-mutants | 27.1.0 | Optional, for testing the tests on parsers |

**Build speed:**

- sccache **0.20.1** does **not cache incrementally compiled crates
  (workspace members in dev builds) by default, or crates that invoke
  the linker (bin, dylib, cdylib, proc-macro)**. It errors when
  `CARGO_INCREMENTAL=1` is set unless `SCCACHE_ALLOW_INCREMENTAL` is
  set. So it helps CI and dependency builds, not the edit loop
  **[verified: sccache docs/Rust.md]**.
- In CI, `Swatinem/rust-cache@v2.9.3` is simpler **[verified tag]**.
- Linkers:
  - Linux x86_64 already defaults to lld since 1.90.
  - mold or wild are optional on Linux.
  - Windows MSVC still uses `link.exe` by default. `rust-lld` (lld-link
    flavour) is opt-in; measure before switching, as the Cargo guide
    advises **[verified; Windows option inferred]**.

## 4. rust-analyzer settings worth sharing

These keys exist **[verified: rust-analyzer configuration page]**:

- `rust-analyzer.check.command = "clippy"` (the default is `"check"`).
- `rust-analyzer.cargo.targetDir = true`. It uses a separate target
  directory so rust-analyzer does not lock `Cargo.lock` against CLI
  builds, at the cost of duplicated artifacts.
- `rust-analyzer.linkedProjects = ["Cargo.toml", "tor/Cargo.toml"]`,
  because kyubi has **two workspaces** (D5).
- `rust-analyzer.check.allTargets`, `rust-analyzer.cargo.features` and
  `rust-analyzer.rustfmt.extraArgs`.

Code inside `verus!{}` is better served by verus-analyzer
**[inferred]**.

## 5. Proposed local pipeline (just 1.59.0)

On Windows, just uses `sh` from Git for Windows unless told otherwise.
kyubi's current justfile depends on that (`rm`, `cp`, `diff`). Git's
`/usr/bin` is the path on which coreutils' `link` can shadow MSVC's
`link.exe` (verification.md already records this).

`set windows-shell` was **deprecated in just 1.56.0**. The current form
is a conditional setting:

```just
[windows]
set shell := ["pwsh", "-NoLogo", "-NoProfile", "-Command"]
```

**[verified: just README and CHANGELOG]**. The `-NoProfile` choice is
mine. Rewrite the skills recipes portably, or give them
`[unix]`/`[windows]` variants.

Recipes **[inferred; commands verified unless noted]**:

```just
fmt:     cargo fmt --all -- --check
         cargo fmt --all --manifest-path tor/Cargo.toml -- --check
         cargo verus fmt --check            # verusfmt 0.7.4 (verification.md)
lint:    CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --locked   (and -m tor/Cargo.toml)
test:    cargo nextest run --workspace --locked   (and tor/)
         cargo test --doc --workspace --locked
deny:    cargo deny check   (and for tor/: check where --manifest-path goes after the 0.20 CLI refactor; unverified)
verify:  the cargo verus verify line from verification.md, with --no-cheating
check:   fmt lint test deny verify skills-check
watch:   bacon clippy
```

The `CARGO_BUILD_WARNINGS=deny` prefix is POSIX syntax. Under pwsh, set
the variable through just's `export` or `set` instead.

## 6. CI matrix and pins

**Runners** **[verified: runner-images README]**:

- `windows-2025` (`windows-latest` now ships Visual Studio 2026:
  `windows-2025-vs2026`).
- `ubuntu-26.04` (`ubuntu-latest`) or `ubuntu-24.04`.
- `macos-26` (`macos-latest`, arm64).
- `actions/checkout` is at **v7.0.1** **[verified tag]**.

| Job | Windows | Linux | macOS |
|---|---|---|---|
| fmt, verus fmt | | yes | |
| clippy with `CARGO_BUILD_WARNINGS=deny` | yes | yes | yes |
| nextest, then `cargo test --doc` | yes | yes | yes |
| verus verify, erasure, pins, trust-audit (verification.md) | yes | yes | |
| cargo deny (both workspaces) | | yes | |
| insta `--check --unreferenced=reject` | covered by the tests | yes | |
| cargo-hack `--each-feature` (weekly) | | yes | |
| llvm-cov (optional) | | yes | |
| fuzz smoke and Miri (pinned nightly, only once unsafe or the parser exists) | | yes | |

**Pins:**

- `rust-toolchain.toml` = 1.100.0 with rustfmt and clippy, plus
  `llvm-tools-preview` if coverage is used.
- A separate **dated** nightly for Miri and fuzzing. Confirm the date
  has the miri component before pinning it.
- Exact tool versions through `taiki-e/install-action`
  (`cargo-nextest@0.9.152`, `cargo-deny@0.22.2`, `cargo-insta@1.49.0`,
  `cargo-hack@0.6.46`, `cargo-llvm-cov@0.9.2`, `just@1.59.0`).
- Actions pinned by commit SHA.
- `nextest-version` in `nextest.toml`.
- The Verus zip SHA-256 and verusfmt 0.7.4.
- **Both `Cargo.lock` files committed**, and `--locked` everywhere.
- Install prebuilt binaries rather than `cargo install`. Inside the
  repository, `rust-toolchain.toml` applies to `cargo install` too. The
  tools' MSRVs (nextest 1.91, deny 1.95, outdated 1.98) are all at or
  below 1.100, so source builds still work.

Linux runners will need GPUI's system packages (xkbcommon, Wayland/X11,
Vulkan, fontconfig) **[inferred; check gpui-component's CI]**.

**1.100 build-dir layout risk:** the new layout breaks tools that
inspect `target/` paths. Before relying on cargo-verus, rust-cache and
llvm-cov together on 1.100, check each against the new layout
**[inferred risk; the layout change itself is verified]**.

## 7. Windows specifics

- **MSVC.** The rustup book asks for the "Desktop Development with C++"
  workload, or at minimum "MSVC v143 – VS 2022 C++ x64/x86 build tools"
  and a Windows 11 SDK. Its winget line is
  `winget install --id Microsoft.VisualStudio.2022.Community … --add Microsoft.VisualStudio.Component.VC.Tools.x86.x64 --add Microsoft.VisualStudio.Component.Windows11SDK.22621`.
  Build Tools alone "requires you already have a license". Installing
  needs the user's go-ahead (Q3) **[verified]**.
- **Git Bash `link`.** Git for Windows' `/usr/bin/link` (coreutils) can
  be found before `link.exe`. It happened on the development machine
  when no MSVC was installed (research/verus.md). Run cargo from
  PowerShell, or check `where link` / `Get-Command link` first. rustc
  normally finds MSVC through the registry or vswhere, so shadowing
  mostly bites when MSVC is missing or PATH is trusted, for example when
  `VCINSTALLDIR` is set **[inferred mechanism]**.
- **Antivirus.** Use a **Dev Drive**: ReFS with Defender performance
  mode. It needs Windows 11 build 22621.2338 or later and at least 50
  GB. Microsoft's page says to put **`CARGO_HOME`** there
  (`setx /M CARGO_HOME D:\packages\cargo`), along with repositories and
  build output **[verified: Microsoft Learn]**. With 1.91+,
  `build.build-dir` can point there too. The alternative is a Defender
  exclusion, which needs admin **[inferred]**.
- **Long paths.** Use `git config core.longpaths true` and the
  `LongPathsEnabled` policy, and keep target and build directories short
  **[inferred]**.
- **Line endings.** kyubi's `.gitattributes` already has
  `* text=auto eol=lf`. rustfmt's `newline_style` defaults to `"Auto"`
  (detected per file; `Native`, `Unix` and `Windows` are the other
  values). Set `newline_style = "Unix"` in `rustfmt.toml` so a CRLF
  checkout cannot produce CRLF output. Snapshot `.snap` files should be
  LF as well **[verified option; policy inferred]**.

## Things an agent would get wrong

These are listed in `stale_beliefs`. The biggest:

- It would add cargo-machete or cargo-udeps where Cargo now has a lint.
- It would use `RUSTFLAGS=-Dwarnings` instead of `build.warnings`.
- It would write cargo-deny configurations with `version = 2` or
  `unmaintained = "deny"`.
- It would recommend cargo-watch.
- It would assume `cargo update --breaking` is coming.
- It would assume rustup no longer auto-installs toolchains.
- It would expect docs.rs to show `MatrixMockServer`.
- It would treat nextest as running doctests.
- It would think trim-paths and `-Zscript` are stable on 1.100.

## Key facts

- Rust 1.100.1 published 2026-11-27 (commit dated 2026-11-25); only
  fixes an Iterator-impl inference regression from const Iterator
  (read-source-or-docs)
  <https://static.rust-lang.org/dist/channel-rust-stable.toml> ;
  <https://github.com/rust-lang/rust/blob/master/RELEASES.md>>
- Cargo 1.100 stabilized [lints.cargo] with cargo::unused_dependencies
  (warn), min-publish-age (registry.global-min-publish-age,
  resolver.incompatible-publish-age default deny), a new build-dir
  layout, and made cargo install --locked a no-op (read-source-or-docs)
  <https://doc.rust-lang.org/nightly/cargo/CHANGELOG.html> ;
  <https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/>>
- cargo::unused_dependencies never checks [dev-dependencies] and only
  fires when all targets using a table are built (read-source-or-docs)
  <https://doc.rust-lang.org/stable/cargo/reference/lints.html>
- build.warnings (CARGO_BUILD_WARNINGS=deny) stabilized in Cargo 1.97 as
  the replacement for -Dwarnings in CI (read-source-or-docs)
  <https://doc.rust-lang.org/stable/cargo/reference/config.html#buildwarnings>
- build.build-dir stabilized 1.91; config include 1.94; cargo publish
  --workspace 1.90; cargo info 1.82; resolver 3 in 1.84 (edition 2024
  default; virtual workspaces must set it explicitly)
  (read-source-or-docs)
  <RELEASES.md; <https://doc.rust-lang.org/stable/cargo/reference/resolver.html>>
- profile.trim-paths stabilizes in Cargo 1.101 (2026-12-24), not
  available on 1.100; -Zscript and feature-unification remain
  nightly-only; cargo update --breaking removed entirely
  (read-source-or-docs)
  <https://doc.rust-lang.org/nightly/cargo/CHANGELOG.html>
- lld is the default linker only on x86_64-unknown-linux-gnu (since
  1.90); Windows MSVC still uses link.exe (read-source-or-docs) (source:
  RELEASES.md 1.90.0)
- rustup 1.29.0 (2026-03-05) current; toolchain auto-install is enabled
  by default (removed in 1.28.0, restored in 1.28.1, opt out with
  RUSTUP_AUTO_INSTALL=0 or rustup set auto-install disable)
  (read-source-or-docs)
  <https://github.com/rust-lang/rustup/blob/main/CHANGELOG.md>
- cargo-nextest 0.9.152 (2026-11-13), config at .config/nextest.toml,
  doctests unsupported: run cargo test --doc separately
  (read-source-or-docs) <https://nexte.st/docs/configuration/> ;
  crates.io>
- matrix-sdk 0.20.0 'testing' feature exposes
  matrix_sdk::test_utils::mocks::MatrixMockServer (wiremock-based);
  matrix-sdk-test 0.20.0 is published with SyncResponseBuilder,
  JoinedRoomBuilder, event_factory, async_test; neither on docs.rs
  (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/tree/matrix-sdk-0.20.0>
  (crates/matrix-sdk/src/lib.rs, test_utils/mocks/mod.rs,
  testing/matrix-sdk-test)>
- cargo-deny 0.22.2 (2026-11-27): unmaintained defaults to workspace
  scope (0.22), unsound workspace (0.19), ignore-expiry (0.21), config
  searched in .config (0.21), shells out to git and no longer uses
  rustsec crate (0.19.1); removed fields
  vulnerability/notice/severity-threshold error (read-source-or-docs)
  <https://github.com/EmbarkStudios/cargo-deny/blob/main/CHANGELOG.md> ;
  <https://embarkstudios.github.io/cargo-deny/checks/advisories/cfg.html>>
- cargo-watch repository is archived; last release 8.5.3 on 2024-10-02
  (read-source-or-docs) <https://github.com/watchexec/cargo-watch> ;
  crates.io>
- insta/cargo-insta 1.49.0; CI: cargo insta test --check
  --unreferenced=reject; INSTA_UPDATE auto = no on CI; redactions is an
  opt-in feature (read-source-or-docs)
  <https://github.com/mitsuhiko/insta> (insta/src/lib.rs,
  cargo-insta/src/cli.rs)>
- Miri is nightly-only; Windows supported less well, use --target
  x86_64-unknown-linux-gnu on Windows hosts; no networking/FFI
  (read-source-or-docs)
  <https://github.com/rust-lang/miri/blob/master/README.md>
- cargo-fuzz README says not Windows; Rust Fuzz Book documents Windows
  fuzzing via MSVC AddressSanitizer; afl.rs supports x86-64 Linux and
  macOS only (read-source-or-docs)
  <https://github.com/rust-fuzz/cargo-fuzz> ;
  <https://rust-fuzz.github.io/book/cargo-fuzz/windows.html> ;
  <https://rust-fuzz.github.io/book/afl/setup.html>>
- cargo-llvm-cov 0.9.2 confirmed on x86_64/i686-pc-windows-msvc; branch
  and doctest coverage need nightly; supports cargo llvm-cov nextest
  (read-source-or-docs)
  <https://github.com/taiki-e/cargo-llvm-cov/blob/main/README.md>
- AddressSanitizer target list in unstable book excludes windows-msvc;
  sanitizers still -Zsanitizer nightly (read-source-or-docs)
  <https://doc.rust-lang.org/nightly/unstable-book/compiler-flags/sanitizer.html>
- sccache 0.20.1 does not cache incremental crates by default nor linked
  crates (bin, dylib, cdylib, proc-macro) (read-source-or-docs)
  <https://github.com/mozilla/sccache/blob/main/docs/Rust.md>
- rust-analyzer keys: check.command (default check), cargo.targetDir,
  linkedProjects, check.allTargets (read-source-or-docs)
  <https://rust-analyzer.github.io/book/configuration.html>
- just 1.59.0; set windows-shell deprecated in 1.56.0; use [windows] set
  shell := [...] (read-source-or-docs) <https://github.com/casey/just>
  README and CHANGELOG>
- Microsoft Dev Drive docs recommend placing CARGO_HOME on the Dev
  Drive; requires Windows 11 22621.2338+, 50 GB min
  (read-source-or-docs)
  <https://learn.microsoft.com/en-us/windows/dev-drive/>
- Tool versions: rstest 0.29.0, proptest 1.12.0, quickcheck 1.1.0,
  bolero 0.13.7, mockall 0.15.0, wiremock 0.6.5 (2025-08), criterion
  0.8.2, divan 0.1.21 (2025-04), gungraun 0.20.1, cargo-fuzz 0.13.2, afl
  0.19.0, loom 0.7.3, shuttle 0.9.10, cargo-vet 0.10.3, cargo-crev
  0.27.1, cargo-audit 0.23.0, cargo-machete 0.10.1, cargo-udeps 0.1.61,
  cargo-shear 1.14.1, cargo-semver-checks 0.51.0, cargo-hack 0.6.46,
  cargo-outdated 0.20.0, cargo-edit 0.13.14, cargo-msrv 0.19.6, bacon
  3.26.0, sccache 0.20.1, cargo-mutants 27.1.0 (read-source-or-docs)
  <https://crates.io/api/v1/crates/<name>>
- GitHub runners: windows-latest = windows-2025 with VS 2026,
  ubuntu-latest = 26.04, macos-latest = macos-26 arm64; actions/checkout
  v7.0.1; Swatinem/rust-cache v2.9.3; taiki-e/install-action v2.90.11
  (read-source-or-docs) <https://github.com/actions/runner-images>
  README; GitHub releases/latest redirects>
- rustfmt newline_style defaults to Auto (per-file detection)
  (read-source-or-docs)
  <https://github.com/rust-lang/rustfmt/blob/main/Configurations.md>
- Git Bash /usr/bin/link shadowing mainly bites when MSVC is missing or
  PATH is trusted (VCINSTALLDIR set) (inferred) (source: kyubi
  docs/research/verus.md plus reasoning)

## Stale beliefs

- **Belief:** Use cargo-machete or cargo-udeps to find unused
  dependencies **Correction:** Cargo 1.100 has the built-in
  cargo::unused_dependencies lint (warn by default, configured in
  [lints.cargo]). Use cargo-shear only for dev-dependencies and unlinked
  files; cargo-udeps still needs nightly
  <https://doc.rust-lang.org/stable/cargo/reference/lints.html>
- **Belief:** Fail CI on warnings with RUSTFLAGS="-D warnings"
  **Correction:** Use build.warnings = "deny" /
  CARGO_BUILD_WARNINGS=deny (stable since 1.97). It does not change
  RUSTFLAGS, so it does not invalidate the cache
  <https://doc.rust-lang.org/stable/cargo/reference/config.html#buildwarnings>
- **Belief:** cargo-deny config needs version = 2, and
  unmaintained/unsound take deny/warn levels **Correction:** In 0.22.2,
  version is unused and the removed fields error. unmaintained and
  unsound are scopes (all|workspace|transitive|none) that default to
  workspace. ignore-expiry and per-ignore expiry/allow exist. cargo-deny
  needs git on PATH
  <https://embarkstudios.github.io/cargo-deny/checks/advisories/cfg.html>
- **Belief:** cargo-watch is the standard watch tool **Correction:**
  cargo-watch is archived (last release 2024-10). Use bacon 3.26 or
  watchexec-cli 2.8 <https://github.com/watchexec/cargo-watch>
- **Belief:** cargo update --breaking will replace cargo upgrade
  **Correction:** The unstable --breaking option was removed entirely in
  the 1.100 cycle. Use cargo-edit's cargo upgrade
  <https://doc.rust-lang.org/nightly/cargo/CHANGELOG.html (PR #17333)>
- **Belief:** Always pass --locked to cargo install **Correction:**
  Since Cargo 1.100, cargo install uses the tarball's lockfile by
  default and --locked is a no-op (source: RELEASES.md 1.100.0 Cargo)
- **Belief:** rustup no longer auto-installs the toolchain from
  rust-toolchain.toml (1.28 change) **Correction:** 1.28.1 restored
  auto-install and it is on by default in rustup 1.29.0. Opt out with
  RUSTUP_AUTO_INSTALL=0 or rustup set auto-install disable. In kyubi,
  running cargo therefore installs Rust 1.100.0, which needs the user's
  go-ahead (Q3)
  <https://github.com/rust-lang/rustup/blob/main/CHANGELOG.md>
- **Belief:** profile.trim-paths and cargo scripts (-Zscript) are stable
  **Correction:** trim-paths stabilizes in 1.101 (2026-12-24), so it is
  unavailable on the pinned 1.100.0. -Zscript is still nightly-only
  <https://doc.rust-lang.org/nightly/cargo/CHANGELOG.html>
- **Belief:** Edition 2024 automatically gives resolver 3 everywhere
  **Correction:** A virtual workspace has no package edition, so set
  resolver = "3" in [workspace] explicitly
  <https://doc.rust-lang.org/stable/cargo/reference/resolver.html#resolver-versions>
- **Belief:** cargo nextest run covers doctests **Correction:** nextest
  does not support doctests. Run cargo test --doc as a separate step
  <https://nexte.st/docs/>
- **Belief:** MatrixMockServer and other matrix-sdk test helpers are
  internal or documented on docs.rs **Correction:** They are public
  behind matrix-sdk's 'testing' feature
  (matrix_sdk::test_utils::mocks::MatrixMockServer), and matrix-sdk-test
  0.20.0 is published. docs.rs builds without 'testing', so read the
  source at the matrix-sdk-0.20.0 tag
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/lib.rs>
- **Belief:** rust-lld is now the default linker on Windows as well
  **Correction:** lld became the default only on
  x86_64-unknown-linux-gnu (1.90). MSVC targets still use link.exe
  (source: RELEASES.md 1.90.0)
- **Belief:** just on Windows: use set windows-shell /
  windows-powershell **Correction:** Both are deprecated (set
  windows-shell since just 1.56.0). Use a conditional setting: [windows]
  set shell := [...] <https://github.com/casey/just CHANGELOG/README>
- **Belief:** criterion is unmaintained and lives at
  bheisler/criterion.rs; iai-callgrind is the Valgrind bench crate
  **Correction:** criterion 0.8.2 (2026-02) is maintained under the
  criterion-rs org. iai-callgrind was renamed gungraun (0.20.1,
  2026-11-28). divan has had no release since 2025-04 (source: crates.io
  API)
- **Belief:** sccache speeds up the local edit-compile loop
  **Correction:** sccache skips incrementally compiled workspace crates
  by default and never caches linked crates (bins, proc-macros). It
  mainly helps CI and dependency builds
  <https://github.com/mozilla/sccache/blob/main/docs/Rust.md>
- **Belief:** Miri and sanitizers work with the stable toolchain or
  natively on Windows **Correction:** Both are nightly-only. Miri
  supports Windows less well (use --target x86_64-unknown-linux-gnu),
  and ASan's supported-target list excludes windows-msvc
  <https://github.com/rust-lang/miri> README; unstable book sanitizer
  page>
- **Belief:** Rust 1.100.1 was released 2026-11-25 **Correction:** It
  was published 2026-11-27. 2026-11-25 is the commit date in its version
  string <https://static.rust-lang.org/dist/channel-rust-stable.toml>
- **Belief:** actions/checkout@v4 is current **Correction:**
  actions/checkout is at v7.0.1, and windows-latest now ships Visual
  Studio 2026 (windows-2025-vs2026) (source: GitHub releases/latest;
  actions/runner-images README)
