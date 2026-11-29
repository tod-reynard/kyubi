# Dependencies and toolchain

This is the record of the Rust toolchain, the verification tools and
every planned third-party crate: the version, what it is for, which
features are enabled, and why. Other documents quote versions from here.
When this document and another one disagree on a version, this one is
corrected first and the other follows.

Status: **design only**. No `Cargo.toml` or `Cargo.lock` exists yet.
Every version below was read from the crates.io API, the Rust channel
manifests or the upstream repository on **2026-11-28**, unless the row
says it comes from a research record made the same day. A row is a plan,
not a lock: the first `Cargo.lock` replaces the "version" column as the
source of truth, and this document then records the reasons for each
pin.

Evidence labels in the tables:

- **API**: read from the crates.io API on 2026-11-28 for this document.
- **src**: read in the published crate source or upstream repository.
- **R**: taken from a research record in [research/](research/), which
  says how it was checked.
- **inferred**: reasoning that no test or source has confirmed. Listed
  again in [Unverified claims](#unverified-claims).

Decisions are cited by ID (for example
[D5](architecture.md#decision-records)); open questions by ID in
[open-questions.md](open-questions.md). Design elements are marked
**decided** (backed by a D-record), **proposed** (the recommendation,
open to revision before code depends on it) or **open**.

## Contents

- [Toolchain](#toolchain)
  - [Rust](#rust)
  - [Why Rust 1.90 cannot build kyubi](#why-rust-190-cannot-build-kyubi)
  - [Windows: MSVC build tools and native code](#windows-msvc-build-tools-and-native-code)
  - [Verus, vstd and Z3](#verus-vstd-and-z3)
  - [Development tools](#development-tools)
- [Planned dependencies](#planned-dependencies)
  - [kyubi-ui: GPUI and components](#kyubi-ui-gpui-and-components)
  - [gpui\_tokio (vendored)](#gpui_tokio-vendored)
  - [kyubi-matrix: the Matrix stack](#kyubi-matrix-the-matrix-stack)
  - [kyubi-net: HTTP](#kyubi-net-http)
  - [kyubi-settings and kyubi-settings-macros](#kyubi-settings-and-kyubi-settings-macros)
  - [kyubi-feature-api](#kyubi-feature-api)
  - [kyubi-core](#kyubi-core)
  - [Shared crates without an owner in the crate map](#shared-crates-without-an-owner-in-the-crate-map)
  - [Errors, tests and fuzzing](#errors-tests-and-fuzzing)
  - [tor/: kyubi-tor and kyubi-socks](#tor-kyubi-tor-and-kyubi-socks)
- [TLS: one crypto provider](#tls-one-crypto-provider)
- [SQLite: bundled](#sqlite-bundled)
- [Rejected crates](#rejected-crates)
- [Two workspaces and the libsqlite3-sys conflict](#two-workspaces-and-the-libsqlite3-sys-conflict)
- [Supply-chain policy](#supply-chain-policy)
  - [Lockfiles and pins](#lockfiles-and-pins)
  - [cargo-deny](#cargo-deny)
  - [gpui-pre snapshots: commit checks](#gpui-pre-snapshots-commit-checks)
  - [Feature-unification audits](#feature-unification-audits)
  - [Bump cadence](#bump-cadence)
- [How to check a version claim](#how-to-check-a-version-claim)
- [Unverified claims](#unverified-claims)

## Toolchain

### Rust

**Decided** by [D1](architecture.md#decision-records). One toolchain
builds both workspaces and runs Verus.

| Item | Value | Evidence |
|---|---|---|
| Channel | `1.100.0` | Verus's [`rust-toolchain.toml` at `release/0.2026.11.22.1ce6a59`](https://github.com/verus-lang/verus/blob/release/0.2026.11.22.1ce6a59/rust-toolchain.toml) says `channel = "1.100.0"` (src). Zed's [`rust-toolchain.toml`](https://github.com/zed-industries/zed/blob/main/rust-toolchain.toml) on `main` also says `channel = "1.100.0"` (src) |
| rustc build | `1.100.0 (0ef1bc386 2026-11-09)`, manifest dated 2026-11-12 | [channel-rust-1.100.0.toml](https://static.rust-lang.org/dist/channel-rust-1.100.0.toml) (src) |
| Components | `rustfmt`, `clippy` | D1 |
| Current stable, not used | `1.100.1 (20ddd0171 2026-11-25)` | [channel-rust-stable.toml](https://static.rust-lang.org/dist/channel-rust-stable.toml), manifest dated 2026-11-27 (src) |
| File | `rust-toolchain.toml` at the repository root only; `tor/` inherits it | [verification.md](verification.md#pins) |

kyubi pins 1.100.0 and not the newer 1.100.1 because the Verus launcher
runs `rustup run 1.100.0 -- rust_verify` and the release's
`version.json` names `1.100.0-x86_64-pc-windows-msvc`
([research/verus.md](research/verus.md) §1). With 1.100.1 in
`rust-toolchain.toml`, `cargo build` and `cargo verus` would compile the
graph with two compilers, which D1 exists to prevent.

Verus's own toolchain file also lists `rustc-dev` and `llvm-tools`.
Those are for building Verus from source. The binary release's
[`INSTALL.md`](https://github.com/verus-lang/verus/blob/release/0.2026.11.22.1ce6a59/INSTALL.md)
asks binary users only for `rustup install <toolchain>` (src). kyubi
uses the binary release, so it does not add them. Zed adds
`rust-analyzer` and `rust-src`. They are developer conveniences, and a
developer may add them locally.

Proposed `rust-toolchain.toml`:

```toml
[toolchain]
channel = "1.100.0"
components = ["rustfmt", "clippy"]
```

Each kyubi crate sets `rust-version = "1.100"` through
`[workspace.package]` in each workspace (**proposed**). Then a wrong
toolchain fails with a clear MSRV error before any dependency starts
compiling.

### Why Rust 1.90 cannot build kyubi

The development machine had rustc 1.90.0 on 2026-11-28 (cargo
`1.90.0 (840b83a10 2025-07-30)`). Several planned crates declare a
higher `rust-version`, and Cargo refuses to build a crate whose
`rust-version` exceeds the compiler's:

| Crate | Version | `rust_version` | Evidence |
|---|---|---|---|
| `matrix-sdk`, `-ui`, `-crypto`, `-sqlite`, `-base` | 0.20.0 | 1.96 | API |
| `arti-client`, `tor-dirmgr` | 0.48.0 | 1.92 | API |
| `notify`, `notify-debouncer-full` | 9.0.0, 0.8.0 | 1.91 | API |
| `cargo-deny` (tool) | 0.22.2 | 1.95 | API |
| `cargo-nextest` (tool) | 0.9.152 | 1.91 | API |

There is no fallback for matrix-sdk on 1.90: the newest release that
builds there is 0.16.1
([research/prior-art.md](research/prior-art.md#pitfalls)). The local
`vstd` build attempt on 1.90 also failed at link time, because no MSVC
linker was installed ([research/verus.md](research/verus.md)).
Installing 1.100.0 waits for the user's go-ahead
([Q3](open-questions.md#for-the-user)).

### Windows: MSVC build tools and native code

Kyubi targets `x86_64-pc-windows-msvc` on Windows. Every MSVC-target
Rust binary needs Microsoft's linker, so nothing links until the Visual
Studio C++ build tools are installed
([Q3](open-questions.md#for-the-user)). Several planned crates also
compile C or assembly, which needs the C compiler from the same install:

| Native component | Comes from | Needs on Windows | Evidence |
|---|---|---|---|
| AWS-LC | `aws-lc-sys` 0.47.0, through `aws-lc-rs` 1.19.0 (the rustls provider; see [TLS](#tls-one-crypto-provider)) | C/C++ compiler, and NASM or prebuilt NASM objects. CMake is needed only for FIPS builds, which kyubi does not use | [aws-lc-rs Windows requirements](https://aws.github.io/aws-lc-rs/requirements/windows.html) (src; the page is not versioned) |
| SQLite | `libsqlite3-sys` with `bundled`, in both workspaces ([SQLite](#sqlite-bundled)) | C compiler | inferred from the `bundled` feature compiling SQLite's amalgamation |
| arti's `compression` | `tor-dirmgr/compression` | C compiler | [research/tor-privacy.md](research/tor-privacy.md#27-storage-windows-size) (R) |
| Windows application manifest | `gpui-pre`'s default `windows-manifest` feature, which pulls `embed-resource` | resource compiler from the Windows SDK (inferred) | API for the feature; the requirement is inferred |

**NASM** (**open**, [Q29](open-questions.md#for-the-user)). aws-lc-sys
assembles its x86-64 code with NASM when NASM is on `PATH`. Without
NASM, it uses object files that upstream checks into its repository, if
`AWS_LC_SYS_PREBUILT_NASM=1` is set or the `prebuilt-nasm` feature is
enabled. That feature exists on both `aws-lc-sys` 0.47.0 and `aws-lc-rs`
1.19.0 (API). Upstream's CI checks that the checked-in objects match
objects rebuilt from source.

**Linker shadowing.** Git for Windows puts a GNU coreutils `link` on
`PATH`. If it comes before MSVC's, `link.exe` resolves to the wrong
program, which is what broke the local vstd test
([research/verus.md](research/verus.md) §11). Build from a Visual Studio
developer shell, or put MSVC's directory first.

### Verus, vstd and Z3

**Decided** by [D1](architecture.md#decision-records). The pins,
release-archive digests and the update procedure are in
[verification.md](verification.md#pins). This table repeats only the
values a dependency reader needs.

| Item | Pin | Evidence |
|---|---|---|
| Verus release | `release/0.2026.11.22.1ce6a59`, published 2026-11-23 | [research/verus.md](research/verus.md) and [verification.md](verification.md#pins) (R; the date was not rechecked against the GitHub releases API) |
| Toolchain it requires | `1.100.0` | [Rust](#rust) above (src) |
| `vstd` | `=0.0.0-2026-11-22-0344`, MIT, published 2026-11-22, no `rust_version` | API |
| `verus_builtin`, `verus_builtin_macros`, `verus_state_machines_macros` | `=0.0.0-2026-11-22-0344`, MIT, each published 2026-11-22. Not direct dependencies; `vstd` pins them exactly | API (`vstd`'s dependency list has `=` requirements on all three) |
| `vstd` features | default `["std"]`; also `alloc`, `allocator`, `allow_panic`, `strict_provenance_atomic_ptr` | API |
| Z3 | 4.16.0, bundled in the release zip | [research/verus.md](research/verus.md) §1 (R) |
| cvc5, Singular | not used | [verification.md](verification.md#pins) |
| `cargo-verus` | from the release zip. The crates.io `cargo-verus 0.0.0` is a placeholder and is never installed | [research/verus.md](research/verus.md) §2 (R) |
| verusfmt | 0.7.4, MIT, 2026-09-26, no `rust_version` | API |

cargo-verus maps each Verus release to one `vstd` version in its
toolchain manifest. The manifest for this release does not exist at the
release commit. It was added later and is read at rolling commit
`507b5da` ([verification.md](verification.md#pins)). The manifest's path
at the release tag,
`source/cargo-verus/toolchain-manifests/0.2026.11.22.1ce6a59.toml`, does
not exist (src).

### Development tools

These tools stay outside the build graph. The Cargo tools are installed
with `cargo install --locked <tool>@<version>` (**proposed**).
Installing them needs the user's go-ahead
([Q3](open-questions.md#for-the-user)).

| Tool | Version | Released | Licence | `rust_version` | Installed by | Use |
|---|---|---|---|---|---|---|
| `cargo-deny` | 0.22.2 | 2026-11-27 | MIT OR Apache-2.0 | 1.95 | `cargo install` | licences, bans, advisories, sources ([cargo-deny](#cargo-deny)) |
| `cargo-vet` | 0.10.3 | 2026-10-22 | Apache-2.0/MIT | 1.85 | `cargo install` | audits of `gpui-pre` snapshots and other single-publisher crates |
| `cargo-nextest` | 0.9.152 | 2026-11-13 | Apache-2.0 OR MIT | 1.91 | `cargo install` | test runner for the plain-cargo test jobs ([verification.md](verification.md#ci)) |
| `verusfmt` | 0.7.4 | 2026-09-26 | MIT | not declared | `cargo install` | formatting inside `verus!` |
| `cargo-insta` | 1.49.0 | 2026-10-03 | Apache-2.0 | 1.66.0 | `cargo install` | `cargo insta review` for insta snapshots ([Errors, tests and fuzzing](#errors-tests-and-fuzzing)) |
| `cargo-fuzz` | 0.13.2 | 2026-06-09 | MIT OR Apache-2.0 | not declared | `cargo install`; runs on a nightly toolchain | fuzz targets in `fuzz/` ([Errors, tests and fuzzing](#errors-tests-and-fuzzing)) |
| `kani-verifier` | 0.68.0 | 2026-09-16 | MIT OR Apache-2.0 | not declared | `cargo install`, then `cargo kani setup` | candidate only: bounded model checking of shell parsers (below) |
| `rumdl` | 0.3.8 | 2026-11-27 | MIT | 1.98.0 | nothing: the `justfile` pins it and runs `uvx rumdl@0.3.8` | Markdown formatter and linter for every `.md` file (`just fmt`, `just check`), with settings in `.rumdl.toml` |

All rows are API (crates.io). uvx fetches rumdl from PyPI, where 0.3.8
was uploaded on 2026-11-27, the same day as the crates.io release. rumdl
0.3.9 (2026-11-28) exists and is not used until the `justfile` pin
moves. rumdl needs only uv, so it is not part of
[Q3](open-questions.md#for-the-user).

cargo-nextest is a convenience. `cargo test` remains sufficient, and
nothing depends on nextest's behaviour. cargo-fuzz needs nightly, a
second toolchain beside D1's ([fuzzing](#errors-tests-and-fuzzing)).

**Kani** (candidate, not proposed). kani-verifier is a bounded model
checker for Rust. It could check the parsers that stay in shell crates
under D15's exception for file and wire formats, where Verus does not
reach, for panics and overflow on every input up to a bound. That would
complement fuzzing. Its install guide offers prebuilt binaries for
x86_64 Linux and x86_64 and aarch64 macOS only, and says other platforms
are unsupported or need a source build
([Kani install guide](https://model-checking.github.io/kani/install-guide.html),
an unversioned page, read 2026-11-28). Windows support is therefore
unverified. `cargo kani setup` downloads Kani's own compiler, so it
would run as a separate Linux CI job, as fuzzing does (inferred; the
toolchain it downloads was not checked). No open question records its
adoption yet.

## Planned dependencies

Grouped by the kyubi crate that declares the dependency, following the
[crate map](architecture.md#crate-map). In each workspace, all versions
are declared once in `[workspace.dependencies]` and members use
`workspace = true` (**proposed**). "Transitive" rows are not declared by
kyubi. They are listed because kyubi depends on their exact version or
licence.

### kyubi-ui: GPUI and components

**Proposed** by [D2](architecture.md#decision-records): one GPUI, from
the `gpui-pre` snapshot that gpui-component pins exactly.

| Crate | Version | Released | Licence | MSRV | Used by | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `gpui-pre`, renamed `gpui` | `=0.3.14` | 2026-11-23 | Apache-2.0 | not declared | `kyubi-ui`, `kyubi-feature-api`, `kyubi-feature-*` (its macros expand to literal `gpui::` paths), `gpui_tokio` | defaults: `font-kit`, `wayland`, `x11`, `windows-manifest`. Not `inspector`, `profiler`, `hot-reload`, `screen-capture`, `leak-detection` in release builds | API. Description: "snapshot of zed@f126950" |
| `gpui-pre-platform` | `=0.3.14` | 2026-11-23 | Apache-2.0 | not declared | `kyubi` (calls `application()` at startup) | default `multithreaded`; add `font-kit` (macOS has no glyphs without it), `wayland`, `x11` | API; [research/gpui.md](research/gpui.md#2-platform-support-v) (R) |
| `gpui-pre-windows`, `-linux`, `-macos`, `-wgpu` | `=0.3.14`, transitive | 2026-11-23 | Apache-2.0 | not declared | through `gpui-pre-platform`, per target | none | API (`gpui-pre-platform`'s target-specific dependencies; `-wgpu` is Linux-only and optional) |
| `gpui-pre-util` | `=0.3.14` | 2026-11-23 | Apache-2.0 | not declared | `gpui_tokio`, renamed `gpui_util` (for `defer`); also transitive through `gpui-pre` | none | API. Description: "Zed's `gpui_util` crate (gpui-pre snapshot of zed@f126950)" |
| `gpui-pre-macros`, `-sum-tree`, `-collections`, `-refineable`, `-scheduler`, `-shared-string`, `-http-client` | `=0.3.14`, transitive | 2026-11-23 | Apache-2.0 | not declared | through `gpui-pre` | none | API. `gpui-pre-http-client` depends only on `http`, `http-body`, `serde_urlencoded` and `url`. It ships no client, consistent with GPUI's `NullHttpClient` default |
| `accesskit` | `^0.24.0`, transitive | not checked | not checked | | through `gpui-pre` | none | API (requirement only) |
| `gpui-component` | `=0.11.0` | 2026-11-23 | Apache-2.0 | not declared | `kyubi-ui` only (D2) | none by default. Do not enable `gpui-fast`: it swaps in a second GPUI. `tree-sitter-*` and `syntect` stay off until a code-highlighting need exists | API. Requires `gpui-pre =0.3.14` |
| `gpui-base` | `=0.11.0` | 2026-11-23 | Apache-2.0 | not declared | `kyubi-ui` (the composer's `Input`, [ui-and-keyboard.md](ui-and-keyboard.md)) | none; not `gpui-fast` | API. Requires `gpui-pre =0.3.14` |

gpui-component 0.11.0 depends on `notify ^8.2.0` (API), while
`kyubi-settings` uses notify 9.0.0. Both versions will be in the graph
until gpui-component moves to 9. That is an accepted duplicate, listed
as a `cargo-deny` skip with its reason.

### gpui\_tokio (vendored)

**Decided** by the crate map: Zed's Apache-2.0 crate is copied into
`crates/gpui_tokio` with its licence notice
([D3](architecture.md#decision-records)). It is not published on
crates.io or in the `gpui-pre` family
([research/gpui.md](research/gpui.md#8-async-executors-tokio-v), R).

| Item | Value | Evidence |
|---|---|---|
| Source | `crates/gpui_tokio/` at Zed commit `f126950`, the commit `gpui-pre 0.3.14` names | src: [Cargo.toml at f126950](https://github.com/zed-industries/zed/blob/f126950/crates/gpui_tokio/Cargo.toml) |
| Upstream licence | `license = "Apache-2.0"`; `LICENSE-APACHE` in the crate directory is a link to the repository's root `LICENSE-APACHE` | src |
| Upstream size | `src/gpui_tokio.rs`, 100 lines | src |
| Upstream dependencies | `anyhow`, `gpui`, `gpui_util`, `tokio` with `rt-multi-thread` | src |
| kyubi's mapping | `gpui` becomes `gpui-pre =0.3.14` (renamed `gpui`). `gpui_util` becomes `gpui-pre-util =0.3.14`, whose description is "Zed's `gpui_util` crate (gpui-pre snapshot of zed@f126950)". `anyhow` is 1.0.105 (2026-11-23, MIT OR Apache-2.0, MSRV 1.68). `tokio` is the workspace version | API |
| Re-vendoring | Every `gpui-pre` bump re-copies the file from the new snapshot's commit, in the same commit as the bump (**proposed**) | |

Vendoring from the snapshot's own commit should make the copy match the
GPUI it compiles against. Nobody has compiled it against
`gpui-pre 0.3.14` yet
([Q52](open-questions.md#settled-by-a-test-or-prototype)).

### kyubi-matrix: the Matrix stack

**Decided** by [D4](architecture.md#decision-records): crates.io
releases, never git `main`.

| Crate | Version | Released | Licence | MSRV | Used by | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `matrix-sdk` | `0.20.0` | 2026-11-25 | Apache-2.0 | 1.96 | `kyubi-matrix`; `kyubi-feature-*` through `kyubi-matrix` | keep defaults (`e2e-encryption`, `automatic-room-key-forwarding`, `sqlite`, `rustls-aws-lc-rs`). Add `bundled-sqlite`, `qrcode` (QR login), `sso-login` (legacy SSO; starts a local `axum` server). Add `unstable-msc4388` and `unstable-msc4354` only when a default-set feature module needs them ([features-and-mscs.md](features-and-mscs.md#ruma-unstable-features-versus-runtime-gating)). `socks` not needed: it only forwards to `reqwest/socks`, which `kyubi-net` enables | API; [research/matrix-sdk.md](research/matrix-sdk.md#1-versions-and-msrv-verified-source) (R) |
| `matrix-sdk-ui` | `0.20.0` | 2026-11-25 | Apache-2.0 | 1.96 | `kyubi-matrix` | default `rustls-aws-lc-rs` (= `matrix-sdk/rustls-aws-lc-rs`), kept. Add `experimental-search` (= `matrix-sdk/experimental-search`) for the Search view's `SearchService` ([ui-and-keyboard.md](ui-and-keyboard.md)). Its `unstable-msc4354` forwards to matrix-sdk's; other opt-ins are `unstable-msc3956`, `unstable-msc4274`, `unstable-msc4426`, `unstable-msc4546` | API |
| `matrix-sdk-crypto`, `matrix-sdk-sqlite`, `matrix-sdk-base` | `0.20.0`, transitive | 2026-11-25 | Apache-2.0 | 1.96 | through `matrix-sdk` | `matrix-sdk-sqlite/bundled` through `bundled-sqlite` | API |
| `matrix-sdk-search` | `0.20.0`, transitive | 2026-11-25 | Apache-2.0 | 1.96 | through `experimental-search` | none | API. Brings `tantivy ^0.27.0` (0.27.0, 2026-10-17, MIT, MSRV 1.88) and its own `aes`, `ctr`, `hkdf`, `hmac` dependencies |
| `ruma` | `0.18.0` | 2026-11-16 | MIT | 1.89 | `kyubi-feature-api`, `kyubi-feature-*`, `kyubi-matrix` | per module: each module enables the `unstable-mscNNNN` features it needs ([features-and-mscs.md](features-and-mscs.md#ruma-unstable-features-versus-runtime-gating)). The cfg `ruma_unstable_exhaustive_types` stays unset | API; matrix-sdk 0.20.0 requires `ruma ^0.18.0` (API) |
| `vodozemac` | `0.11.2`, transitive | 2026-11-05 | Apache-2.0 | 1.89 | through `matrix-sdk-crypto` | none | API; matrix-sdk requires `^0.11.2` |
| `tokio` | `1.54.1` (latest 1.54.x) | 2026-10-21 | MIT | 1.85 | `kyubi` (creates the runtime), `kyubi-matrix`, `kyubi-net`, `gpui_tokio` | `rt-multi-thread`, `sync`, `time`, `macros`; `fs` and `io-util` where used | API; matrix-sdk requires `^1.54.1` |
| `eyeball` | `0.8.8` | 2024-06-22 | MPL-2.0 | 1.70 | `kyubi-matrix` (observable values to the UI) | none | API; matrix-sdk requires `^0.8.8` |
| `eyeball-im` | `0.9.1` | 2026-09-14 | MPL-2.0 | 1.64 | `kyubi-matrix`, `kyubi-ui` (`VectorDiff` application) | default (empty) | API; matrix-sdk requires `^0.9.1` |

Notes:

- **ruma version.** kyubi declares `ruma = "0.18.0"` itself so feature
  modules can enable ruma features. Cargo unifies it with matrix-sdk's
  `^0.18.0` into one crate. A ruma release that matrix-sdk has not
  adopted must not be taken separately (**proposed**).
- **`automatic-room-key-forwarding`** stays on. It is the own-device
  mechanism
  [accounts-and-crypto.md](accounts-and-crypto.md#the-same-user-id-logged-in-twice)
  relies on.
- **eyeball licence.** MPL-2.0 is file-level copyleft. Using the crates
  unmodified is compatible with any licence kyubi chooses
  ([Q2](open-questions.md#for-the-user)). Copying their source files
  into kyubi would carry MPL-2.0 with those files. Under
  [D3](architecture.md#decision-records)'s spirit, kyubi does not copy
  them.

### kyubi-net: HTTP

**Decided**: only `kyubi-net` builds a `reqwest::Client`
([privacy-and-security.md](privacy-and-security.md)). The client is
passed to matrix-sdk through `ClientBuilder::http_client`.

| Crate | Version | Released | Licence | MSRV | Used by | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `reqwest` | `0.13.5` | 2026-09-08 | MIT OR Apache-2.0 | 1.85 | `kyubi-net` | `default-features = false`, then `rustls`, `socks`, `http2`, `gzip`, `stream` | API |
| `hyper-util` | `0.1.21`, transitive | 2026-09-24 | MIT | 1.85 | through reqwest | none added | API; parses SOCKS credentials from the proxy URL ([research/tor-privacy.md](research/tor-privacy.md#1-three-findings-that-block-the-design), R) |
| `rustls-platform-verifier` | `0.7.1` (reqwest allows `>=0.6.0, <0.8.0`), transitive | 2026-09-24 | MIT OR Apache-2.0 | 1.85 | through reqwest's `rustls` feature | none | API |

Why each reqwest feature, from reqwest 0.13.5's feature table (API):

- `default-features = false` drops `default-tls`, `charset`, `http2` and
  **`system-proxy`**. `system-proxy` enables
  `hyper-util/client-proxy-system`, which reads the OS proxy settings.
  kyubi never reads OS proxy settings implicitly. A `proxy` account uses
  the explicit URL the user entered, `tor` and `tor-external` use their
  SOCKS URL, and `direct` calls `no_proxy()`
  ([privacy-and-security.md](privacy-and-security.md#network-policies)).
  The route is a `kyubi-core` decision
  ([D16](architecture.md#decision-records)), and `kyubi-net` builds the
  client it names. The feature stays banned ([cargo-deny](#cargo-deny)),
  which removes the OS-reading code path entirely. reqwest still
  consults proxy environment variables unless `.proxy()` or
  `.no_proxy()` is called
  ([research/tor-privacy.md](research/tor-privacy.md#28-other-ways-to-route-through-tor),
  R), so the explicit call stays mandatory. A later "use the OS proxy"
  option would read the setting in kyubi's own code, show it to the user
  and pass it to reqwest as an explicit URL. It is not in the first
  release.
- `rustls` is `__rustls-aws-lc-rs` plus `rustls-platform-verifier`: TLS
  through rustls with the aws-lc-rs provider, and the OS trust store for
  certificates.
- `socks` maps to an empty list in the table, so it enables no other
  crate's features. It gates reqwest's own SOCKS code (inferred from the
  empty list;
  [research/tor-privacy.md](research/tor-privacy.md#1-three-findings-that-block-the-design)
  read the SOCKS path in reqwest's source). It is required for every
  `tor` and `tor-external` account
  ([D6](architecture.md#decision-records)).
- `http2`, `gzip`, `stream` match what matrix-sdk 0.20.0 already enables
  on its own reqwest dependency (`stream`, `gzip`, `http2`,
  `rustls-no-provider`, with `default-features = false`; src, matrix-sdk
  0.20.0 `Cargo.toml`). Cargo unifies them anyway. Naming them keeps
  `kyubi-net`'s needs readable.
- `cookies` stays off
  ([research/tor-privacy.md](research/tor-privacy.md#5-per-account-isolation),
  R).

Feature unification is graph-wide. One dependency that enables reqwest's
defaults would bring `system-proxy` back for every client. matrix-sdk,
matrix-sdk-ui and `oauth2-reqwest` 0.1.0-alpha.3 all declare reqwest
with `default-features = false` (API). jsonschema's defaults would add
reqwest and rustls, which is a second reason to turn them off
([kyubi-settings](#kyubi-settings-and-kyubi-settings-macros)). A CI
check confirms the result
([Feature-unification audits](#feature-unification-audits)).

### kyubi-settings and kyubi-settings-macros

The design is in [configuration.md](configuration.md#crates-used), which
lists the same versions.

| Crate | Version | Released | Licence | MSRV | Used by | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `schemars` | `1.2.3` | 2026-10-12 | MIT | 1.74 | `kyubi-settings`, `kyubi-feature-api` (action argument schemas) | defaults `derive`, `std` | API |
| `jsonschema` | `0.63.2` | 2026-11-26 | MIT | 1.85 | `kyubi-settings` | **`default-features = false`**. Defaults are `resolve-http`, `resolve-file`, `tls-aws-lc-rs` and `idna`. `resolve-http` pulls reqwest and rustls, and the two resolvers let a `$ref` reach the network or the filesystem. Dropping `idna` presumably weakens internationalised hostname formats (inferred from the name; no kyubi setting uses them) | API; [research/config.md](research/config.md#3-crates-versions-from-the-cratesio-api) (R) |
| `jsonc-parser` | `0.34.0` | 2026-09-27 | MIT | not declared | `kyubi-settings` | `cst` | API |
| `toml_edit` | `0.25.21+spec-1.1.0` | 2026-11-25 | MIT OR Apache-2.0 | 1.85 | `kyubi-settings` | defaults `parse`, `display` | API |
| `toml` | `1.2.3+spec-1.1.0` | 2026-11-25 | MIT OR Apache-2.0 | 1.85 | `kyubi-settings`, only if typed serde reads from TOML are needed. [configuration.md](configuration.md) reads through `toml_edit`'s `Document` | defaults `std`, `serde`, `parse`, `display` | API; **proposed**, not in the crate map |
| `serde-saphyr` | `2.2.0` (3.0.0-rc.1 exists and is not used) | 2026-11-18 | MIT OR Apache-2.0 | 1.89 | `kyubi-settings` | defaults `serialize`, `deserialize`, `comments` | API |
| `yaml-edit` | `0.3.6` | 2026-10-31 | Apache-2.0 | 1.70 | `kyubi-settings` | default `binary` (YAML `!!binary` through `base64`) | API. Round-trip quality is [Q8](open-questions.md#settled-by-a-test-or-prototype) |
| `notify` | `9.0.0` | 2026-11-21 | CC0-1.0 | 1.91 | `kyubi-settings` | default `macos_fsevent` | API |
| `notify-debouncer-full` | `0.8.0` | 2026-11-21 | MIT OR Apache-2.0 | 1.91 | `kyubi-settings` | default | API; requires `notify ^9.0.0` |
| `serde_path_to_error` | `0.1.20` | 2025-09-15 | MIT OR Apache-2.0 | 1.61 | `kyubi-settings` | none | API |
| `miette` | `7.6.0` | 2025-04-27 | Apache-2.0 | 1.70 | `kyubi` (the `config check` CLI only) | as needed for terminal output | API |
| `serde`, `serde_json` | `1.0.229`, `1.0.154` | 2026-07-18, 2026-10-11 | MIT OR Apache-2.0 | 1.56, 1.71 | `kyubi-settings`, `kyubi-feature-api`, `kyubi-matrix` | `serde/derive` | API |
| `inventory` | `0.3.25` | 2026-10-07 | MIT OR Apache-2.0 | 1.68 | `kyubi-settings`, `kyubi-feature-api`; `kyubi-feature-*` register through it (D10) | none | API. `inventory::submit!` expands unsafe code into the calling crate, which may clash with `forbid(unsafe_code)` ([Q53](open-questions.md#settled-by-a-test-or-prototype)) |
| `syn` | `3.0.10` | 2026-11-09 | MIT OR Apache-2.0 | 1.71 | `kyubi-settings-macros` | `full` as needed | API (**proposed**; see below) |
| `quote`, `proc-macro2` | `1.0.47`, `1.0.107` | 2026-07-19 | MIT OR Apache-2.0 | 1.71 | `kyubi-settings-macros` | none | API |

**syn 2 or 3** (**proposed**). The graph already contains both majors:
`gpui-pre-macros` 0.3.14 requires `syn ^2.0`, `ruma-macros` 0.18.0
`^2.0.2`, and `schemars_derive` 1.2.3 `^3` (API). Whichever major
`kyubi-settings-macros` picks, the other stays in the graph. syn 3 is
the current line and is proposed. Revisit only if build time shows the
choice matters.

### kyubi-feature-api

Depends on `kyubi-core`, `kyubi-settings`, `kyubi-matrix`, `ruma`,
`gpui`, `schemars`, `serde`, `serde_json` and `inventory`, all at the
versions above. It adds no crate of its own.

### kyubi-core

**Decided** by the crate map: `vstd` only, at `=0.0.0-2026-11-22-0344`,
with `[package.metadata.verus] verify = true`. No other dependency may
be added. A dependency of a verified crate would also be compiled by the
Verus-pinned rustc, and it would have to be erasure-safe
([verification.md](verification.md#toolchain-and-pinning)). No test
crate is added either: the core's property tests live in the shell
crates that consume it, and `kyubi-socks`'s live in `kyubi-tor`
([verification.md](verification.md#property-tests-in-the-shell)).

Under [D15](architecture.md#decision-records), the decisions the shell
crates carry out are made here. Every crate in the other tables is a
library the shell calls, a format it parses or a test tool. Choosing a
crate for a shell crate never moves a decision there with it: the shell
converts the crate's output into core types and asks `kyubi-core`.

### Shared crates without an owner in the crate map

The crate map names `kyubi-matrix` as the owner of `keyring-core` and
the platform store crates. It does not say which crate declares the
others, so their "used by" column is **proposed**.

| Crate | Version | Released | Licence | MSRV | Used by (proposed) | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `keyring-core` | `1.1.0` | 2026-11-20 | MIT OR Apache-2.0 | 1.85 | `kyubi-matrix` (store keys and sessions, [D14](architecture.md#decision-records)) | none; not `sample` | API |
| `windows-native-keyring-store` | `1.1.0` | 2026-05-24 | MIT OR Apache-2.0 | 1.88 | `kyubi-matrix`, `cfg(windows)` | default `search` | API. Entries use `Local` persistence ([privacy-and-security.md](privacy-and-security.md)) |
| `apple-native-keyring-store` | `1.0.3` | 2026-11-22 | MIT OR Apache-2.0 | 1.85 | `kyubi-matrix`, `cfg(target_os = "macos")` | `keychain` (no default features; `protected` also exists) | API |
| `zbus-secret-service-keyring-store` | `1.0.1` | 2026-08-15 | MIT OR Apache-2.0 | 1.88 | `kyubi-matrix`, Linux and BSD | `rt-tokio-crypto-rust`: the tokio runtime kyubi already has, and no OpenSSL. No default features exist, so one runtime-and-crypto pair must be chosen | API |
| `argon2` | `0.6.0` | 2026-08-27 | MIT OR Apache-2.0 | 1.85 | `kyubi-matrix` (passphrase fallback, D14) | default | API; [privacy-and-security.md](privacy-and-security.md) |
| `chacha20poly1305` | `0.11.0` | 2026-06-28 | Apache-2.0 OR MIT | 1.85 | `kyubi-matrix` (key wrapping, kyubi's own caches) | default | API |
| `zeroize` | `1.9.2` | 2026-11-17 | Apache-2.0 OR MIT | 1.85 | `kyubi-matrix`, `kyubi-net` | default `alloc` | API; matrix-sdk already requires `^1.9.2` |
| `secrecy` | `0.10.3` | 2024-10-09 | Apache-2.0 OR MIT | 1.60 | `kyubi-matrix`, `kyubi-net` (SOCKS credentials) | none | API |
| `uuid` | `1.29.3` | 2026-11-17 | Apache-2.0 OR MIT | 1.89 | `kyubi-matrix` (`acct-id`s, cache file names) | `v4` | API |
| `directories` | `6.0.0` | 2025-01-12 | MIT OR Apache-2.0 | not declared | `kyubi` (resolves `ProjectDirs` once and passes paths down) | none | API. Last release about 22 months ago; it has no known defect that matters here |
| `tracing` | `0.1.44` | 2025-12-18 | MIT | 1.65 | every non-verified crate | defaults `std`, `attributes` | API |
| `tracing-subscriber` | `0.3.23` | 2026-03-13 | MIT | 1.65 | `kyubi` only (installs the one formatting layer that feeds the redactor, [privacy-and-security.md](privacy-and-security.md)) | defaults (`smallvec`, `fmt`, `ansi`, `tracing-log`, `std`); `env-filter` if the log view needs runtime filters | API |
| `windows` or `windows-sys` (one of them) | `0.62.2` or `0.61.2` | both 2025-10-06 | MIT OR Apache-2.0 | 1.82 or 1.71 | `cfg(windows)` only. Which kyubi crates call it, including the one that carries the directory ACL code, is part of [Q28](open-questions.md#for-the-user) | the API features for `WerAddExcludedApplication`, `SetWindowDisplayAffinity`, directory ACLs and clipboard formats, chosen with the crate | API. The choice between the two crates is [Q28](open-questions.md#for-the-user) |

`keyring` 4.2.0 is not used directly. Its README tells applications to
depend on `keyring-core` and store crates
([Rejected crates](#rejected-crates)). `linux-keyutils-keyring-store`
1.0.0 is not used for keys, because the kernel keyring does not persist
across reboots
([privacy-and-security.md](privacy-and-security.md)).

### Errors, tests and fuzzing

**Proposed**, following the rust skill's error-handling and testing
references. Test-only crates and features go in `[dev-dependencies]`,
never in `[dependencies]`. None of them is a dependency of `kyubi-core`
or `kyubi-socks` ([kyubi-core](#kyubi-core)).

| Crate | Version | Released | Licence | MSRV | Used by | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `thiserror` | `2.0.21` | 2026-09-23 | MIT OR Apache-2.0 | 1.77 | library crates: `kyubi-net`, `kyubi-matrix`, `kyubi-settings`, `kyubi-ui`, `kyubi-feature-*` | default | API |
| `anyhow` | `1.0.105` | 2026-11-23 | MIT OR Apache-2.0 | 1.68 | kyubi's own code: the `kyubi` and `kyubi-tor` binaries' startup code, and tests. The vendored `gpui_tokio` also uses it, as upstream does | default | API |
| `proptest` | `1.12.0` | 2026-10-10 | MIT OR Apache-2.0 | 1.88 | dev: the shell crates that test core components (`kyubi-settings`, `kyubi-ui`, `kyubi-matrix`, `kyubi`, `kyubi-tor`; [verification.md](verification.md#property-tests-in-the-shell)) | default | API |
| `proptest-state-machine` | `0.9.0` | 2026-10-10 | MIT OR Apache-2.0 | 1.88 | dev: candidate for `kyubi-ui`'s random layout-edit sequences checked against a reference model ([verification.md](verification.md#property-tests-in-the-shell)) | default | API. No design document names it yet |
| `insta` | `1.49.0` | 2026-10-03 | Apache-2.0 | 1.66.0 | dev: output too large to write by hand, such as the generated schemas and diagnostics in `kyubi-settings` | `json`, `redactions` | API |
| `matrix-sdk`, feature `testing` | `0.20.0` | 2026-11-25 | Apache-2.0 | 1.96 | dev: `kyubi-matrix` (`MatrixMockServer`) | `testing` = `matrix-sdk-base/testing`, `matrix-sdk-sqlite?/testing`, `matrix-sdk-indexeddb?/testing`, `wiremock`, `matrix-sdk-test`, `strass`, `dep:regex` | API |
| `matrix-sdk-test` | `0.20.0`, through `testing` | 2026-11-25 | Apache-2.0 | 1.96 | dev: sync-response builders, `EventFactory`, `async_test` | none | API; matrix-sdk requires `^0.20.0` |
| `wiremock` | `0.6.5`, through `testing` | 2025-08-24 | MIT/Apache-2.0 | not declared | dev: the mock server under `MatrixMockServer`, re-exported as `matrix_sdk::test_utils::wiremock` for endpoints it lacks | none | API; matrix-sdk requires `^0.6.5` |
| `libfuzzer-sys` | `0.4.13` | 2026-06-04 | (MIT OR Apache-2.0) AND NCSA | not declared | the `fuzz/` crate only | default | API |

Notes:

- **`testing` stays a dev feature.** In `[dependencies]` it would
  compile wiremock and the test helpers into the shipped binary.
- **`fuzz/` is a third Cargo workspace.** `cargo fuzz init` creates it
  with its own `[workspace]`, outside the two in
  [Two workspaces](#two-workspaces-and-the-libsqlite3-sys-conflict).
  cargo-fuzz needs nightly, so fuzzing runs as its own Linux CI job with
  `cargo +nightly fuzz run <target>`. Installing nightly waits on the
  user. Targets: `kyubi-socks`'s `feed`, the settings readers, the
  `formatted_body` sanitizer and the keymap parser.
- **rstest** (0.29.0, 2026-11-22) is not planned. No design document or
  skill uses it.

### tor/: kyubi-tor and kyubi-socks

**Decided** by [D5](architecture.md#decision-records): a separate
workspace with its own `Cargo.lock`.

| Crate | Version | Released | Licence | MSRV | Used by | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `arti-client` | `0.48.0` | 2026-11-04 | MIT OR Apache-2.0 | 1.92 | `kyubi-tor` only | `default-features = false`, then `tokio`, `rustls`, `compression`, `onion-service-client`, `vanguards`, `static-sqlite`, `bridge-client`, `pt-client`. Never `experimental-api` | API for the feature table; the list follows [privacy-and-security.md](privacy-and-security.md#tor) |
| `tor-dirmgr` and the other `tor-*` crates | `0.48.0`, transitive | 2026-11-04 | MIT OR Apache-2.0 | 1.92 | through `arti-client` | via arti-client features | API |
| `rustls` | `0.23.46` | 2026-10-14 | Apache-2.0 OR ISC OR MIT | 1.71 | `kyubi-tor` (installs the crypto provider at startup) | defaults: `aws_lc_rs`, `logging`, `prefer-post-quantum`, `std`, `tls12`. Not `ring` | API for the version and features. tor-rtcompat 0.48.0 requires `rustls 0.23.46` (src) |
| `tokio` | `1.54.1` | 2026-10-21 | MIT | 1.85 | `kyubi-tor` | `rt-multi-thread`, `net`, `io-util`, `macros`, `sync`, `time` | API; tor-rtcompat 0.48.0 requires `tokio 1.54.1` (src) |
| `vstd` | `=0.0.0-2026-11-22-0344` | 2026-11-22 | MIT | not declared | `kyubi-socks` only | default | Must equal the root workspace's pin ([verification.md](verification.md#pins)) |
| `secrecy`, `zeroize`, `tracing`, `tracing-subscriber` | as above | | | | `kyubi-tor` | as above | |

What the arti-client features do, from its 0.48.0 feature table (API):

- The defaults are `tokio`, **`native-tls`** and `compression`. Turning
  defaults off removes native-tls (OpenSSL or SChannel), so `rustls`
  must be named.
- `rustls`, `static-sqlite` and `static` are marked `__is_nonadditive`
  by arti. tor-rtcompat's comment explains that `rustls` is marked this
  way because of licence text, not code behaviour (src, tor-rtcompat
  0.48.0 `Cargo.toml`).
- `static-sqlite` is `tor-dirmgr/static`: bundled SQLite for arti's
  directory cache. `static` additionally vendors native-tls, which kyubi
  does not use.
- `experimental-api` turns on `__is_experimental`. It is never enabled
  ([Rejected crates](#rejected-crates)).

## TLS: one crypto provider

**Proposed** (no D-record yet). Both workspaces use rustls with the
**aws-lc-rs** provider, and nothing else provides TLS.

How the provider gets into each graph:

| Workspace | Who brings the provider | Mechanism | Evidence |
|---|---|---|---|
| root | `kyubi-net`, through reqwest's `rustls` feature | `rustls` = `__rustls-aws-lc-rs` + platform verifier. matrix-sdk's own reqwest dependency uses `rustls-no-provider`, and matrix-sdk's default `rustls-aws-lc-rs` adds `reqwest/rustls`. matrix-sdk-ui's default turns the same feature on in matrix-sdk | API; src (matrix-sdk 0.20.0 `Cargo.toml`) |
| `tor/` | `kyubi-tor`, through its direct `rustls` dependency (default features, which include `aws_lc_rs`) | tor-rtcompat's rustls backend does not choose a provider. Its docs say "The application is responsible for calling `CryptoProvider::install_default()` … If they do not, rustls will fail, and arti will not run". `kyubi-tor`'s `main` calls it with the aws-lc-rs provider before building the `TorClient` | src: [tor-rtcompat 0.48.0 `src/impls/rustls.rs`](https://docs.rs/crate/tor-rtcompat/0.48.0/source/src/impls/rustls.rs) |

Reasons for aws-lc-rs:

1. It is what matrix-sdk enables by default, so kyubi builds the
   configuration upstream tests. Opting out would need
   `default-features = false` on **both** matrix-sdk and matrix-sdk-ui,
   because matrix-sdk-ui's default re-enables it.
2. arti's documentation recommends it: better performance than ring and
   hybrid post-quantum handshakes. It also says aws-lc's licence problem
   "has been fixed … since March 2026" (src, the same file).
3. jsonschema would also pull aws-lc-rs through `tls-aws-lc-rs`, but
   kyubi turns that off. kyubi's main graph then has exactly one path to
   a provider: reqwest's `rustls` feature.

The cost is the Windows native build: a C compiler, plus NASM or
prebuilt objects ([Windows](#windows-msvc-build-tools-and-native-code)).
A ring provider is the alternative: matrix-sdk and matrix-sdk-ui with
defaults off, reqwest with `rustls-no-provider`, and kyubi installing
ring itself. Its Windows build needs and whether matrix-sdk works that
way have not been checked, so it is not proposed.

## SQLite: bundled

**Proposed.** Both workspaces compile SQLite from source:

- root: matrix-sdk's `bundled-sqlite` = `sqlite` +
  `matrix-sdk-sqlite?/bundled`, and matrix-sdk-sqlite's `bundled` =
  `rusqlite/bundled` (API);
- `tor/`: arti-client's `static-sqlite` = `tor-dirmgr/static` (API).

Windows has no system `sqlite3` library for `libsqlite3-sys` to link,
and bundling gives every platform the same SQLite version, pinned by the
lockfile. The two workspaces compile different SQLite versions, which is
fine because they are different processes.

## Rejected crates

| Crate | Status on 2026-11-28 | Why rejected | Evidence |
|---|---|---|---|
| `gpui` (crates.io) | 0.2.2, 2025-10-22, Apache-2.0 | 13 months stale. No AccessKit, no `ListState::set_follow_mode`, no `App::set_window_appearance`. Its README's `gpui_platform` is not on crates.io. A second GPUI in the graph would also bring incompatible `App` and `Entity` types ([D2](architecture.md#decision-records)) | API; [research/gpui.md](research/gpui.md#11-the-official-gpui-crate-on-cratesio-is-stale-v) (R) |
| `gpui-unofficial`, `gpui-fast`, `gpui-ce` | 1.30.2 (2026-11-25), and others | Any of them alongside `gpui-pre` is a second GPUI. `gpui-unofficial` is Option B under [Q4](open-questions.md#settled-by-a-test-or-prototype), not a co-dependency | API; [research/gpui.md](research/gpui.md) (R) |
| Zed's GPL crates (`workspace`, `ui`, `theme`, `settings`, `keymap_file`, `editor`, `markdown`, `picker`, `command_palette`, ...) | GPL-3.0-or-later, git only | [D3](architecture.md#decision-records): read for design only. The same rule covers theGrid and Huddle (GPL-3.0) and Rivet (AGPL) | [research/gpui.md](research/gpui.md#13-licensing-v) (R) |
| `serde_yaml` | 0.9.34+deprecated, 2024-03-25 | Deprecated and archived by its author | API |
| `serde_yml` | 0.0.13, 2026-05-27 | RUSTSEC-2025-0068 (unsound, unmaintained). Its `libyml` dependency has RUSTSEC-2025-0067. The final release is a deprecation shim | API; [research/config.md](research/config.md#3-crates-versions-from-the-cratesio-api) (R) |
| `serde_norway` | 0.9.42, 2024-12-21 | No release in 23 months. Built on `unsafe-libyaml-norway`. It also does not preserve comments, and lossless editing is what kyubi needs ([D9](architecture.md#decision-records)) | API; (R) |
| `figment` | 0.10.19, 2024-05-17 | No release in 30 months. It has no scope allow-lists, no conditional blocks and no lossless write-back. kyubi's resolver is custom and verified (D9) | API; [research/config.md](research/config.md) (R) |
| `arti-hyper` | 0.19.0, 2024-06-05, still listed | Arti stopped publishing it in Arti 1.2.5 (2024-06-27). In any case reqwest cannot take an arti stream as a connector ([D5](architecture.md#decision-records)) | API; [research/tor-privacy.md](research/tor-privacy.md#1-three-findings-that-block-the-design) (R) |
| `arti` (the binary crate) and arti-client's `experimental-api` | `arti` 2.8.0, 2026-11-04 | Since Arti 2.0.0 every `arti` crate API except `main()` is behind `experimental-api`, so `arti::run_proxy` is not a stable API. `kyubi-tor` writes its own SOCKS bridge on `arti-client` | API; (R) |
| `tor-socksproto` | 0.48.0 | Lower-level and less stable than arti-client. kyubi's SOCKS5 subset is a small verified parser in `kyubi-socks` instead | [research/tor-privacy.md](research/tor-privacy.md#22-how-the-socks-bridge-works) (R) |
| `keyring` as a direct dependency | 4.2.0, 2026-08-29 | Now a sample and compatibility wrapper. Its README directs applications to `keyring-core` plus store crates | API; [research/tor-privacy.md](research/tor-privacy.md#6-local-protection-at-rest) (R) |
| `linux-keyutils-keyring-store` for keys | 1.0.0 | Kernel keyring does not persist across reboot | (R) |
| `cargo-verus` from crates.io | 0.0.0, 2025-07-01 | Placeholder; the real binary is in the Verus release zip | (R) |
| HTTP clients other than reqwest (`ureq`, `isahc`, `surf`, `arti-ureq`) | | One network constructor ([privacy-and-security.md](privacy-and-security.md)) | design rule |

## Two workspaces and the libsqlite3-sys conflict

**Decided** by [D5](architecture.md#decision-records). The repository
has two Cargo workspaces: the root (all of `crates/`) and `tor/`
(`kyubi-tor`, `kyubi-socks`). Each has its own `Cargo.lock`. One
`rust-toolchain.toml` at the root governs both.

The conflict, with each requirement as published:

```mermaid
flowchart LR
    subgraph root["root workspace"]
        msdk["matrix-sdk-sqlite 0.20.0"] --> rq41["rusqlite 0.41.1"]
        rq41 --> l39["libsqlite3-sys 0.39<br/>links sqlite3"]
    end
    subgraph tor["tor/ workspace"]
        dm["tor-dirmgr 0.48.0"] --> rq40["rusqlite 0.40.2"]
        rq40 --> l38["libsqlite3-sys 0.38<br/>links sqlite3"]
    end
```

| Edge | Requirement | Evidence |
|---|---|---|
| matrix-sdk-sqlite 0.20.0 → rusqlite | `^0.41.1`, features `limits`, `fallible_uint`, `cache` | API |
| rusqlite 0.41.1 → libsqlite3-sys | `^0.39.0` | API |
| tor-dirmgr 0.48.0 → rusqlite | `>=0.36.0, <0.41.0`, feature `time`. The newest match is 0.40.2 (2026-08-08) | API |
| rusqlite 0.40.2 → libsqlite3-sys | `^0.38.2` on every target except `wasm`/`unknown` (`^0.38.1` there) | API |
| libsqlite3-sys 0.38.2 and 0.39.1 manifests | both `links = "sqlite3"` | src (read from both `.crate` tarballs) |

Cargo allows at most one package per `links` value in a graph. `^0.41.1`
means `>=0.41.1, <0.42.0`, and it does not overlap `<0.41.0`. No
resolution exists, and the research reproduced the failure with
`cargo generate-lockfile`
([research/tor-privacy.md](research/tor-privacy.md#1-three-findings-that-block-the-design),
R).

**When it goes away.** Arti `main` widened the range to
`>=0.36.0, <0.43.0` on 2026-11-26 (R). That range contains rusqlite
0.41.1, which satisfies both sides. The newer rusqlite 0.42.0 and 0.43.0
(2026-11-11, 2026-11-15) require `libsqlite3-sys ^0.40.0` (API), so
matrix-sdk-sqlite's `^0.41.1` keeps the shared graph on 0.41.x. Even
after an arti release with the wider range, D5 keeps the helper process,
because of arti's `exit(1)` on an obsolete consensus
([Q6](open-questions.md#waiting-on-upstream)).

What the two workspaces share, and how drift is prevented
(**proposed**):

| Shared item | Rule |
|---|---|
| Rust toolchain | root `rust-toolchain.toml` only; `tor/` has none ([verification.md](verification.md#pins)) |
| `vstd` | same exact pin in both; bumped in one commit (D1) |
| `tokio`, `rustls`, `tracing`, `secrecy`, `zeroize` | same versions in both lockfiles where semver allows; CI compares the two lockfiles and warns on a difference |
| `cargo-deny` config | one `deny.toml` at the root, run against each workspace's manifest |

## Supply-chain policy

Compromise of kyubi's build or dependencies is out of scope for the
threat model ([privacy-and-security.md](privacy-and-security.md)). This
section reduces the chance of it. Everything here is **proposed** unless
marked.

### Lockfiles and pins

- Both `Cargo.lock` files are committed. CI builds with `--locked`.
- Exact `=` pins, because the upstream graph requires them or because
  the crate moves weekly:
  - `gpui-pre =0.3.14`, `gpui-pre-platform =0.3.14` and
    `gpui-pre-util =0.3.14` (D2; gpui-component pins the same snapshot
    exactly);
  - `gpui-component =0.11.0`, `gpui-base =0.11.0`;
  - `vstd =0.0.0-2026-11-22-0344` in both workspaces (**decided**, D1).
- Every other dependency uses Cargo's default caret requirement at the
  version in the tables above. For 0.x crates (`matrix-sdk 0.20`,
  `arti-client 0.48`, `ruma 0.18`), a caret already excludes the next
  minor, which is where those crates put breaking changes.
- `[patch.crates-io]` and git dependencies are not used. A patch needs a
  decision record that names the reason and the exit condition. Zed's
  own `[patch.crates-io]` entries (for example `async-task`) do not
  reach kyubi, which consumes published crates
  ([research/gpui.md](research/gpui.md#15-pitfalls), R).

### cargo-deny

`cargo-deny` 0.22.2 runs in CI against both workspaces. Section names
and keys below are from the cargo-deny documentation for
[licences](https://embarkstudios.github.io/cargo-deny/checks/licenses/cfg.html),
[bans](https://embarkstudios.github.io/cargo-deny/checks/bans/cfg.html),
[advisories](https://embarkstudios.github.io/cargo-deny/checks/advisories/cfg.html)
and
[sources](https://embarkstudios.github.io/cargo-deny/checks/sources/cfg.html).
That documentation is not versioned, so the first `deny.toml` is checked
against 0.22.2's behaviour when it is written.

**Licences (`[licenses]`).** cargo-deny denies every licence not in
`allow`. The allow-list below is **provisional**. It covers the licences
found in the tables above. The first real `Cargo.lock` will show
transitive licences this document has not seen, and each addition is
reviewed against D3 and
[Q2](open-questions.md#for-the-user).

| SPDX identifier | Needed by (examples from this document) |
|---|---|
| `Apache-2.0`, `MIT` | most crates |
| `ISC` | `aws-lc-rs` (`ISC AND (Apache-2.0 OR ISC)`), `aws-lc-sys` |
| `BSD-3-Clause` | `aws-lc-sys`, whose expression is `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)` (API). Its OR groups are satisfied by `Apache-2.0` or `ISC` |
| `MPL-2.0` | `eyeball`, `eyeball-im` |
| `CC0-1.0` | `notify` |

Other identifiers are added only when the first lockfile shows a crate
that needs them, each with the crate named in a comment.

`NCSA` is not on the allow-list. libfuzzer-sys needs it, and only the
`fuzz/` workspace uses libfuzzer-sys, so that workspace's check allows
it for libfuzzer-sys alone through a `[[licenses.exceptions]]` entry.

GPL, AGPL and LGPL identifiers are never allowed while D3 stands. A
crate under one of them fails the check, which is the intended
enforcement of D3 at the dependency level.

One licence note depends on [Q2](open-questions.md#for-the-user).
tor-rtcompat 0.48.0's manifest still marks its `rustls` feature
non-additive because the TLS stack once carried code under the old
OpenSSL licence, which is GPL-incompatible. Its source says aws-lc was
relicensed in March 2026 (src). The `aws-lc-sys` expression above
contains no OpenSSL identifier (API). If kyubi chooses GPL-3.0-or-later,
the licence check must still confirm that no `OpenSSL` or `SSLeay`
identifier appears in either graph.

**Bans (`[bans]`).**

- `deny`: `gpui` (crates.io), `gpui-unofficial`, `gpui-fast`, `gpui-ce`
  (one GPUI); `serde_yaml`, `serde_yml`, `libyml`; `arti-hyper`;
  `keyring`; `ureq`, `isahc`, `surf`, `arti-ureq` (HTTP clients other
  than reqwest, [privacy-and-security.md](privacy-and-security.md)).
  `tor/` has no HTTP client at all, which the `cargo tree -i reqwest`
  audit below checks.
- `multiple-versions = "warn"`. The skip list, with a reason for each
  entry, is built from the first lockfile. Two duplicates are already
  known from the published requirements: `notify` 8.x (gpui-component)
  beside 9.0.0 (kyubi), and `syn` 2.x beside 3.x. A real graph of this
  size will have more.
- `[[bans.features]]` for reqwest denies `system-proxy` and
  `default-tls`, and for jsonschema denies `resolve-http` and
  `resolve-file`. Then a stray default fails the build instead of
  passing silently.
- Whether to add a `[bans.build]` allowlist of the crates permitted to
  run build scripts (`aws-lc-sys` and `libsqlite3-sys` are known) is
  [Q57](open-questions.md#settled-by-a-test-or-prototype), decided once
  the first lockfile exists.

**Advisories (`[advisories]`).** The RustSec database, checked on every
CI run and daily on the default branch. A vulnerability fails the check.
An entry in `ignore` needs a reason and an expiry date, which the
documented `ignore` table format supports.

**Sources (`[sources]`).** crates.io only. `unknown-git = "deny"` and
`unknown-registry = "deny"`. A Zed git dependency (option B of
[Q4](open-questions.md#settled-by-a-test-or-prototype)) would be an
explicit `allow-git` entry added with that decision.

### gpui-pre snapshots: commit checks

`gpui-pre` and its companion crates are published weekly by one
crates.io account, without trusted publishing (`trustpub_data` was null
when the research read the crates.io API,
[research/gpui.md](research/gpui.md#12-three-ways-to-get-current-gpui-v),
R). D2, a proposed record, calls for checking each snapshot against Zed
before a public release
([Q4](open-questions.md#settled-by-a-test-or-prototype)). The check, per
bump:

1. Read the commit from the crate description, for example "gpui-pre
   snapshot of zed@f126950" (API).
2. Unpack every `gpui-pre*` tarball at the pinned version from the cargo
   registry
   ([How to check a version claim](#how-to-check-a-version-claim)) or
   with `cargo vet inspect`.
3. Check out Zed at that commit and diff each crate's `src/` against the
   matching `crates/<name>/src/`. Expected differences are the rewritten
   `Cargo.toml` and crate renames. Anything else in source files blocks
   the bump.
4. Record the result. With cargo-vet, that is `cargo vet certify` for
   the version, with notes naming the Zed commit. Later bumps use
   `cargo vet diff` between snapshot versions, together with step 3
   against the new commit.

The same check applies to the vendored `gpui_tokio`: its file must equal
Zed's at the snapshot commit, apart from the licence header.

cargo-vet (0.10.3) also covers the other crates with one maintainer that
sit on a sensitive path: `yaml-edit` (parses user files),
`jsonc-parser`, `serde-saphyr`. For the large ecosystems (tokio, rustls,
matrix-sdk, arti), audits are imported from other organisations'
published audit sets where they exist, through `cargo vet import`. This
is not a full-graph audit. It targets the places where a single
compromised account would reach kyubi directly.

### Feature-unification audits

CI runs these against the locked graph and fails on an unexpected answer
(**proposed**). The flags are from `cargo tree --help`. Their first run,
with the first MSVC build, settles
[Q52](open-questions.md#settled-by-a-test-or-prototype).

| Check | Command | Expected |
|---|---|---|
| No system proxy code | `cargo tree -e features -i reqwest` | no `system-proxy` feature node |
| One TLS provider | `cargo tree -i aws-lc-sys`, `cargo tree -i ring` | aws-lc-sys present; ring absent, or present only through a path listed in `deny.toml` with a reason |
| No native-tls in `tor/` | `cargo tree -i native-tls` in `tor/` | not found |
| No HTTP client in `tor/` | `cargo tree -i reqwest` in `tor/` | not found |
| One GPUI | `cargo tree -i gpui-pre` | one version, 0.3.14 |
| No jsonschema resolvers | `cargo tree -e features -i jsonschema` | no `resolve-http`, `resolve-file` |
| Duplicates | `cargo tree -d` | only the duplicates `deny.toml`'s skip list names; a new one is reviewed, then added or removed |

### Bump cadence

| Dependency | Upstream cadence (observed) | kyubi policy |
|---|---|---|
| matrix-sdk family (and ruma with it) | A breaking minor every one to five months, about every three on average: 0.16.0 2025-12-04, 0.17.0 2026-05-08, 0.18.0 2026-06-02, 0.19.0 2026-09-16, 0.20.0 2026-11-25 (API) | Bump within a few weeks of each release, in one PR that moves every matrix-sdk crate, ruma and the ruma features together. Read the CHANGELOGs. Re-run the integration tests ([accounts-and-crypto.md](accounts-and-crypto.md)) and re-check the facts other documents cite at the old tag |
| arti-client and `tor-*` | Monthly: 0.45.0 2026-08-03, 0.46.0 2026-09-02, 0.47.0 2026-10-01, 0.48.0 2026-11-04 (API). Releases carry RUSTSEC fixes, and an obsolete arti can stop working | Bump `tor/` every release, promptly. A security fix triggers a kyubi release, because users run the `kyubi-tor` binary kyubi ships |
| gpui-pre | Weekly, Mondays: 0.3.11 2026-11-02 to 0.3.14 2026-11-23 (API) | Never on its own. Only when gpui-component publishes a release that pins a new snapshot, with gpui-component, gpui-base, every `gpui-pre*` crate and the vendored `gpui_tokio` in one commit, after the snapshot check above |
| gpui-component, gpui-base | Weekly: 0.8.0 2026-10-19 to 0.11.0 2026-11-23 (API) | Monthly at most unless a fix is needed. Each bump includes the GPUI bump it implies |
| Verus, vstd | Weekly releases | Deliberate, as its own PR ([verification.md](verification.md#updating-verus)) |
| Rust toolchain | Six-weekly stable | Only with a Verus release that moves (D1) |
| Everything else | | Monthly `cargo update` within the declared requirements, reviewed as a lockfile diff. RustSec advisories are handled when they appear |

## How to check a version claim

Never take a version, date, licence, MSRV or feature name from memory or
from an older document. Check it at its source. These are the sources
this document used.

**crates.io API.** It is public and needs a descriptive `User-Agent`
header. Use a generic one that names no person.

| URL | Gives |
|---|---|
| `https://crates.io/api/v1/crates/<name>` | `crate.max_stable_version`, `crate.newest_version`, `crate.description`, and `versions[]` with `num`, `created_at`, `license`, `rust_version`, `yanked` |
| `https://crates.io/api/v1/crates/<name>/<version>` | `version.features`, the feature table as published |
| `https://crates.io/api/v1/crates/<name>/<version>/dependencies` | each dependency's `req`, `features`, `default_features`, `optional`, `kind` and `target` |
| `https://crates.io/api/v1/crates/<name>/versions` | release history, for cadence claims |
| `https://static.crates.io/crates/<name>/<name>-<version>.crate` | the published tarball (gzip tar), for reading `Cargo.toml` keys the API does not expose, such as `links` |

Encode `+` as `%2B` in versions with build metadata, for example
`toml_edit/0.25.21%2Bspec-1.1.0`.

In Nushell:

```nu
http get -H [User-Agent kyubi-docs-check] https://crates.io/api/v1/crates/matrix-sdk
| get crate.max_stable_version
```

**docs.rs.** `https://docs.rs/<name>/<version>/<crate_name>/` for the
API docs of an exact version, and
`https://docs.rs/crate/<name>/<version>/source/` for the published
source. Always put the version in the URL: `latest` changes under you.

**Locked source.** Once a lockfile exists, the exact code kyubi compiles
is under `$CARGO_HOME/registry/src/<index>/<crate>-<version>/` (with
`$CARGO_HOME` defaulting to `.cargo` in the home directory). Read it
there before relying on an API. It is the code in the lockfile, which
docs.rs might not match if a different version was looked up.

**Toolchains.**
`https://static.rust-lang.org/dist/channel-rust-<version>.toml` (for
example `channel-rust-1.100.0.toml`) and `channel-rust-stable.toml`. The
`date` line and `[pkg.rustc] version` give the release and build date.
For Verus, the release's `rust-toolchain.toml` at
`https://github.com/verus-lang/verus/blob/<release-tag>/rust-toolchain.toml`
and the release assets' `version.json`.

**Recording the check.** Write the date and the source next to the
claim, as the tables here do. If a claim rests on a search snippet or on
inference, label it and add it to
[Unverified claims](#unverified-claims).

## Unverified claims

These rest on inference or unversioned pages. Each needs a test or a
source before code depends on it.

- **GPUI's minimum Rust.** No `gpui-pre*` or gpui-component crate
  declares `rust_version` (API). That 1.100.0 builds them rests on Zed
  pinning 1.100.0 for the commit range the snapshot comes from.
- **The vendored `gpui_tokio` compiles against `gpui-pre 0.3.14` and
  `gpui-pre-util 0.3.14`.** Inferred from both coming from commit
  `f126950` ([Q52](open-questions.md#settled-by-a-test-or-prototype)).
- **Kani on Windows**, and the compiler `cargo kani setup` downloads.
  The install guide is unversioned and lists no Windows build.
- **Windows resource compiler.** That `windows-manifest`
  (`embed-resource`) needs the Windows SDK's resource compiler is
  inferred.
- **Bundled SQLite needs only a C compiler on Windows.** Inferred from
  the feature; not built.
- **aws-lc-sys Windows requirements** come from an unversioned
  documentation page. They match aws-lc-sys 0.47.0's features
  (`prebuilt-nasm`, `disable-prebuilt-nasm`), but nobody has built it
  locally.
- **A ring-based alternative.** Whether matrix-sdk 0.20 works with its
  TLS defaults off and an application-installed ring provider was not
  tried.
- **cargo-deny configuration keys** come from current, unversioned
  documentation, not from the 0.22.2 source.
- **The Verus release date** (2026-11-23) comes from the research record
  and verification.md, not from a fresh read of the GitHub releases API.
- **`idna`'s effect in jsonschema** and
  **reqwest's empty `socks` feature gating SOCKS code** are inferred
  from feature names and lists.
- **The licence allow-list** covers only the crates named here, not the
  full transitive graph.
- **Feature lists for tokio and tracing-subscriber** (`macros`,
  `env-filter`, `net` and the rest) are the expected needs, not checked
  against code that doesn't exist yet.
