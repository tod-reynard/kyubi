# Dependencies and toolchain

This is the record of the Rust toolchain, the verification tools and
every planned third-party crate: the version, what it is for, which
features are enabled, and why. Other documents quote versions from here.
When this document and another one disagree on a version, this one is
corrected first and the other follows.

Status: **in the manifests** since milestone M0 (2026-11-29), and used
by the code built since M1 (checked 2026-12-18). Both workspaces exist,
every crate in the crate map has code, the five first-release
`kyubi-feature-*` crates since 2026-12-03, and the two `Cargo.lock`
files are the source of truth for versions
([The first lockfiles](#the-first-lockfiles)). `proptest` is in both
lockfiles and `insta` in the root one; candidates that wait on a
question, or on the code that uses them, are still not declared on
2026-12-18: `xcap`, `fast-socks5`, `mockall` and `rstest`. Every version
below was read from the crates.io API, the Rust channel manifests or the
upstream repository on **2026-11-28**, unless the row says it comes from
a research record made the same day or gives a later date. The rows for
`kyubi-media`, the dev-only crates, `mockall`, `matrix-sdk-base` as a
direct dependency, tracing-subscriber's feature table, `rstest` and the
cargo-deny licence and ban additions were read on **2026-11-29**. A row
is a plan, not a lock: the first `Cargo.lock` replaces the "version"
column as the source of truth, and this document then records the
reasons for each pin.

Evidence labels in the tables:

- **API**: read from the crates.io API for this document, on 2026-11-28
  or, for the rows listed above, on 2026-11-29.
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
  - [Installed on the development machine](#installed-on-the-development-machine)
  - [Rust](#rust)
  - [Why Rust 1.90 cannot build kyubi](#why-rust-190-cannot-build-kyubi)
  - [Windows: MSVC build tools and native code](#windows-msvc-build-tools-and-native-code)
  - [Verus, vstd and Z3](#verus-vstd-and-z3)
  - [Development tools](#development-tools)
- [Planned dependencies](#planned-dependencies)
  - [kyubi-ui: GPUI and components](#kyubi-ui-gpui-and-components)
  - [Bundled fonts](#bundled-fonts)
  - [Bundled dictionaries](#bundled-dictionaries)
  - [gpui\_tokio (vendored)](#gpui_tokio-vendored)
  - [kyubi-matrix: the Matrix stack](#kyubi-matrix-the-matrix-stack)
  - [kyubi-net: HTTP](#kyubi-net-http)
  - [kyubi-settings and kyubi-settings-macros](#kyubi-settings-and-kyubi-settings-macros)
  - [kyubi-feature-api](#kyubi-feature-api)
  - [kyubi-decoder: received media](#kyubi-decoder-received-media)
  - [kyubi-player: FFmpeg, dav1d and zlib](#kyubi-player-ffmpeg-dav1d-and-zlib)
  - [kyubi-fonts: the fonts of themes](#kyubi-fonts-the-fonts-of-themes)
  - [kyubi-spelling: dictionaries](#kyubi-spelling-dictionaries)
  - [kyubi-media: attachments](#kyubi-media-attachments)
  - [kyubi-core](#kyubi-core)
  - [Shared crates without an owner in the crate map](#shared-crates-without-an-owner-in-the-crate-map)
  - [Errors, tests and fuzzing](#errors-tests-and-fuzzing)
  - [Dev-only crates: automation and end-to-end tests](#dev-only-crates-automation-and-end-to-end-tests)
  - [tor/: kyubi-tor and kyubi-socks](#tor-kyubi-tor-and-kyubi-socks)
- [TLS: one crypto provider](#tls-one-crypto-provider)
- [matrix-sdk-crypto: a patched copy](#matrix-sdk-crypto-a-patched-copy)
- [SQLite: bundled](#sqlite-bundled)
- [The message bus on Linux: two copied crates](#the-message-bus-on-linux-two-copied-crates)
- [Rejected crates](#rejected-crates)
- [Two workspaces and the libsqlite3-sys conflict](#two-workspaces-and-the-libsqlite3-sys-conflict)
- [Supply-chain policy](#supply-chain-policy)
  - [Acceptance rule](#acceptance-rule)
  - [The audit of 2026-12-18](#the-audit-of-2026-12-18)
  - [Lockfiles and pins](#lockfiles-and-pins)
  - [cargo-deny](#cargo-deny)
  - [The first lockfiles](#the-first-lockfiles)
  - [GPUI releases: source checks](#gpui-releases-source-checks)
  - [Feature-unification audits](#feature-unification-audits)
  - [Bump cadence](#bump-cadence)
- [How to check a version claim](#how-to-check-a-version-claim)
- [Unverified claims](#unverified-claims)

## Toolchain

### Installed on the development machine

**Recorded** on 2026-11-29. The user answered
[Q3](open-questions.md#for-the-user) with "install them", and these
tools were installed on the Windows development machine that day.
Versions were read afterwards from each tool's `--version`,
`scoop list`, `winget list` and `vswhere`. Paths are given through
environment variables. CI installs its own tools
([verification.md](verification.md#ci)).

| Tool | Version | How it was installed | Notes |
|---|---|---|---|
| Rust toolchain | `1.100.0-x86_64-pc-windows-msvc`, cargo `1.100.0 (3acc79c0c 2026-11-05)`, with `rustfmt` and `clippy` | rustup (1.29.3) | rustup's default is still `stable` at rustc 1.90.0. No `rust-toolchain.toml` exists yet, so a bare `cargo` runs 1.90.0 until it does ([Rust](#rust)) |
| Verus | release `0.2026.11.22.1ce6a59`, asset `verus-0.2026.11.22.1ce6a59-x86-win.zip` | the release zip, checked against its SHA-256 in [verification.md](verification.md#release-archives), unpacked to `%LOCALAPPDATA%\verus\0.2026.11.22.1ce6a59\verus-x86-win`, a directory added to the user `PATH` | the directory holds `verus.exe`, `cargo-verus.exe`, `rust_verify.exe`, `z3.exe` and the prebuilt `vstd`. Q3's answer records a minimal proof verified; that was not rerun for this table |
| cargo-binstall | 1.29.0 | Scoop, `main` bucket | used only to install the four Cargo tools below |
| cargo-deny | 0.22.2 | cargo-binstall, prebuilt binary | |
| cargo-nextest | 0.9.152 (`26ebeda79`, 2026-11-13) | cargo-binstall, prebuilt binary | |
| cargo-vet | 0.10.3 | cargo-binstall, prebuilt binary | |
| verusfmt | 0.7.4 | cargo-binstall, prebuilt binary | |
| cargo-insta | 1.49.0 | cargo-binstall, prebuilt binary, on 2026-12-06 with the owner's go-ahead | `cargo insta review` for insta snapshots |
| cargo-fuzz | 0.13.2 | cargo-binstall, prebuilt binary, on 2026-12-06 with the owner's go-ahead | runs under the nightly toolchain below |
| Rust nightly | `rustc 1.102.0-nightly (61893d563 2026-12-04)` | rustup, `--profile minimal`, on 2026-12-06 with the owner's go-ahead | for cargo-fuzz only; the workspace stays on the pinned 1.100.0 (D1) |
| Visual Studio 2022 Build Tools | 17.14 (winget package `Microsoft.VisualStudio.2022.BuildTools`) | winget, with the C++ workload | provides `link.exe` and the C compiler ([Windows](#windows-msvc-build-tools-and-native-code)) |
| NASM | 3.02 (`nasm -v`: "NASM version 3.02 compiled on Jun 28 2026") | Scoop, `main` bucket, on 2026-11-29 ([Q29](open-questions.md#for-the-user)) | assembles aws-lc-sys's x86-64 code ([Windows](#windows-msvc-build-tools-and-native-code)) |

Not installed: kani-verifier, which runs on Linux CI only (D105). The
owner approved the nightly toolchain, cargo-fuzz and cargo-insta on
2026-12-06, for M6's test layers. Q3's record says cargo-binstall
fetched the first four Cargo tools as prebuilt binaries, so none was
compiled locally; cargo-insta and cargo-fuzz were fetched the same way.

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
| `matrix-sdk`, `-ui`, `-crypto`, `-sqlite`, `-base` | 0.21.0 | 1.96 | API |
| `arti-client`, `tor-dirmgr` | 0.49.0 | 1.92 | API |
| `notify` | 9.0.0 | 1.91 | API |
| `cargo-deny` (tool) | 0.22.2 | 1.95 | API |
| `cargo-nextest` (tool) | 0.9.152 | 1.91 | API |

There is no fallback for matrix-sdk on 1.90: the newest release that
builds there is 0.16.1
([research/prior-art.md](research/prior-art.md#pitfalls)). The local
`vstd` build attempt on 1.90 also failed at link time, because no MSVC
linker was installed ([research/verus.md](research/verus.md)). With the
user's go-ahead ([Q3](open-questions.md#for-the-user)), 1.100.0 was
installed beside 1.90.0 on 2026-11-29. 1.90.0 is still rustup's default
`stable`, so until `rust-toolchain.toml` exists a bare `cargo` in the
repository runs 1.90.0, and `cargo +1.100.0` is needed
([Installed on the development machine](#installed-on-the-development-machine)).

### Windows: MSVC build tools and native code

Kyubi targets `x86_64-pc-windows-msvc` on Windows. Every MSVC-target
Rust binary needs Microsoft's linker. The development machine has the
Visual Studio 2022 Build Tools with the C++ workload, installed through
winget on 2026-11-29 ([Q3](open-questions.md#for-the-user)); no kyubi
crate has been linked with them yet, because none exists. Several
planned crates also compile C or assembly, which needs the C compiler
from the same install:

| Native component | Comes from | Needs on Windows | Evidence |
|---|---|---|---|
| AWS-LC | `aws-lc-sys` 0.47.0, through `aws-lc-rs` 1.19.0 (the rustls provider; see [TLS](#tls-one-crypto-provider)) | C/C++ compiler, and NASM or prebuilt NASM objects. CMake is needed only for FIPS builds, which kyubi does not use | [aws-lc-rs Windows requirements](https://aws.github.io/aws-lc-rs/requirements/windows.html) (src; the page is not versioned) |
| SQLite | `libsqlite3-sys` with `bundled`, in both workspaces ([SQLite](#sqlite-bundled)) | C compiler | inferred from the `bundled` feature compiling SQLite's amalgamation |
| arti's `compression` | `tor-dirmgr/compression` | C compiler | [research/tor-privacy.md](research/tor-privacy.md#27-storage-windows-size) (R) |
| Windows application manifest | `gpui`'s default `windows-manifest` feature, which pulls `embed-resource` | resource compiler from the Windows SDK (inferred) | API for the feature; the requirement is inferred |
| HLSL shaders | `gpui_renderer_d3d11` 0.3.0's build script, in every profile ([D137](architecture.md#decision-records)) | `fxc.exe` from the Windows SDK, found through `GPUI_FXC_PATH`, `PATH` or the SDK's registry key | API (`build.rs`, `find_fxc_compiler`); the hosted `windows-2025` runner has it (release-check's release builds) |

**NASM** (**decided** by the user,
[Q29](open-questions.md#for-the-user), 2026-11-29: NASM is installed and
the prebuilt objects are not used). aws-lc-sys assembles its x86-64 code
with NASM when NASM is on `PATH`. Without NASM, it uses object files
that upstream checks into its repository, if
`AWS_LC_SYS_PREBUILT_NASM=1` is set or the `prebuilt-nasm` feature is
enabled. That feature exists on both `aws-lc-sys` 0.47.0 and `aws-lc-rs`
1.19.0 (API). Upstream's CI checks that the checked-in objects match
objects rebuilt from source.

**Shaders built in, not read at run time**
([D137](architecture.md#decision-records), 2026-12-21, superseding D86).
`gpui_renderer_d3d11` 0.3.0 compiles its HLSL with `fxc.exe` in every
profile, with `/Od /Zi` under debug assertions and `/O3` without, and
embeds the result (`build.rs`, `compile_shaders`). A dev or automation
binary built by CI therefore opens a window on any machine, and the root
`Cargo.toml` no longer overrides the crate's profile. Every Windows
build still runs `fxc.exe`.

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

Since 2026-12-07 `vstd` is also a dependency of the four crates that
hold a verified island
([verification.md](verification.md#verified-islands)): `kyubi-matrix`,
`kyubi-settings` and `kyubi-media` in the root workspace and `kyubi-tor`
in `tor/`, each through its workspace's pin. Both lockfiles gained only
the `vstd` line in those packages' dependency lists, since `vstd` was
already locked for `kyubi-core` and `kyubi-socks`; nothing was resolved
anew, so the publish-age cooldown did not come into it.

cargo-verus maps each Verus release to one `vstd` version in its
toolchain manifest. The manifest for this release does not exist at the
release commit. It was added later and is read at rolling commit
`507b5da` ([verification.md](verification.md#pins)). The manifest's path
at the release tag,
`source/cargo-verus/toolchain-manifests/0.2026.11.22.1ce6a59.toml`, does
not exist (src).

### Development tools

These tools stay outside the build graph. On the development machine,
cargo-deny, cargo-vet, cargo-nextest and verusfmt were installed on
2026-11-29 as prebuilt binaries through cargo-binstall
([Installed on the development machine](#installed-on-the-development-machine)).
Elsewhere, and for the tools not yet installed, the Cargo tools are
installed with `cargo install --locked <tool>@<version>` or with
cargo-binstall at the same version (**proposed**). Installing a tool not
yet on the development machine still needs the user's go-ahead.

| Tool | Version | Released | Licence | `rust_version` | Installed by | Use |
|---|---|---|---|---|---|---|
| `cargo-deny` | 0.22.2 | 2026-11-27 | MIT OR Apache-2.0 | 1.95 | cargo-binstall (installed) | licences, bans, advisories, sources ([cargo-deny](#cargo-deny)) |
| `cargo-vet` | 0.10.3 | 2026-10-22 | Apache-2.0/MIT | 1.85 | cargo-binstall (installed) | audits of `gpui-pre` snapshots and other single-publisher crates |
| `cargo-nextest` | 0.9.152 | 2026-11-13 | Apache-2.0 OR MIT | 1.91 | cargo-binstall (installed) | test runner for the plain-cargo test jobs ([verification.md](verification.md#ci)) |
| `verusfmt` | 0.7.4 | 2026-09-26 | MIT | not declared | cargo-binstall (installed) | formatting inside `verus!` |
| `cargo-insta` | 1.49.0 | 2026-10-03 | Apache-2.0 | 1.66.0 | cargo-binstall (installed 2026-12-06) | `cargo insta review` for insta snapshots ([Errors, tests and fuzzing](#errors-tests-and-fuzzing)) |
| `cargo-fuzz` | 0.13.2 | 2026-06-09 | MIT OR Apache-2.0 | not declared | cargo-binstall (installed 2026-12-06); runs on a nightly toolchain | fuzz targets in `fuzz/` ([Errors, tests and fuzzing](#errors-tests-and-fuzzing)); Linux CI, and Windows with MSVC's AddressSanitizer runtime ([Q94](open-questions.md#settled-by-a-test-or-prototype), answered 2026-12-06) |
| `kani-verifier` | 0.68.0 | 2026-09-16 | MIT OR Apache-2.0 | not declared | on Linux CI only (`kani.yml`): `cargo install --locked`, then `cargo kani setup`; never on the development machine (D105) | bounded model checking of unverified shell code (below; [testing-and-automation.md §9](testing-and-automation.md#9-bounded-model-checking-with-kani)) |
| `rumdl` | 0.3.8 | 2026-11-27 | MIT | 1.98.0 | nothing: the `justfile` pins it and runs `uvx rumdl@0.3.8` | Markdown formatter and linter for every `.md` file (`just fmt`, `just ci`), with settings in `.rumdl.toml` |

All rows are API (crates.io, 2026-11-28; the cargo-insta, cargo-fuzz and
kani-verifier rows were read again on 2026-11-29 and had not changed).
uvx fetches rumdl from PyPI, where 0.3.8 was uploaded on 2026-11-27, the
same day as the crates.io release. rumdl 0.3.9 (2026-11-28) exists and
is not used until the `justfile` pin moves. rumdl needs only uv, so it
was not part of [Q3](open-questions.md#for-the-user). The "Installed by"
column names the method; "(installed)" marks the tools on the
development machine as of 2026-11-29, whose versions were read from each
tool's `--version` that day.

cargo-nextest is a convenience. `cargo test` remains sufficient, and
nothing depends on nextest's behaviour. cargo-fuzz needs nightly, a
second toolchain beside D1's ([fuzzing](#errors-tests-and-fuzzing)).

**Kani** (adopted for Linux CI, D105; harnesses since 2026-12-18).
kani-verifier is a bounded model checker for Rust. It checks shell code
that D15's exception classes leave outside the core for panics, overflow
and failed assertions on every input up to a bound, which complements
fuzzing
([testing-and-automation.md §9](testing-and-automation.md#9-bounded-model-checking-with-kani)).
0.68.0 is the newest release on crates.io (API, read 2026-12-18), and
the GitHub release `kani-0.68.0` (published 2026-09-16) carries prebuilt
bundles for x86_64 and aarch64 Linux and x86_64 and aarch64 macOS only
(GitHub API, read 2026-12-18); the install guide lists no Windows build
([Kani install guide](https://model-checking.github.io/kani/install-guide.html),
`docs/src/install-guide.md` at tag `kani-0.68.0`, read 2026-12-18).
`cargo install --locked kani-verifier --version 0.68.0` builds only the
launcher; `cargo kani setup` downloads the bundle into `~/.kani/` and
installs the nightly Kani pins.

**Kani's toolchain beside D1's.** Kani 0.68.0 pins `nightly-2026-08-21`
with `llvm-tools`, `rustc-dev`, `rust-src` and `rustfmt`
(`rust-toolchain.toml` at tag `kani-0.68.0`, read 2026-12-18). Its
launcher sets `RUSTUP_TOOLCHAIN` to that nightly before it runs cargo
(`set_kani_rust_toolchain` in `src/lib.rs` at `kani-0.68.0`), and rustup
lets the environment variable win over `rust-toolchain.toml`, so
`cargo kani` builds kyubi with Kani's nightly and its own compiler,
`kani-compiler`, and never with 1.100.0. Two consequences: the crates
with harnesses, and all their dependencies, must also build on that
nightly (a 1.100.0 nightly, so a feature stabilized after 2026-08-21
would break the Kani job and nothing else); and a Kani release that
moves its nightly is a dependency change like any other, made in
`kani.yml`'s pin and this file together.

**`cfg(kani)` and check-cfg.** Kani needs no entry in any manifest. Its
[usage page](https://model-checking.github.io/kani/usage.html)
(unversioned, read 2026-11-29) says that `cargo kani` sets `cfg(kani)`
for the target crate and its dependencies, sets `cfg(kani_host)` for
build scripts and proc macros, and injects the `kani` crate. Harnesses
therefore live under `#[cfg(kani)]`, so `cargo build` never sees
`kani::`. The same page recommends declaring the cfg, because since Rust
1.80 every `#[cfg]` is checked against the expected names. In kyubi the
workspace lint table declares it beside Verus's cfg (**decided**, D105):

```toml
[workspace.lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ["cfg(verus_only)", "cfg(kani)"] }
```

Without the entry, every `#[cfg(kani)]` raises `unexpected_cfgs`, and
`CARGO_BUILD_WARNINGS=deny` turns that into a failed build. The
`cfg(verus_only)` entry comes from
[verification.md](verification.md#cargotoml), which uses the same
`[workspace.lints.rust]` table, and from
[implementation/rust.md, The workspace block](implementation/rust.md#the-workspace-block),
which enables the entry the rust skill leaves commented out. The
`cfg(kani)` entry was added with the first harnesses on 2026-12-18
(D105), so the table never declared a cfg nothing set.

### Packaging tools

What `packages.yml` makes the Windows installer and the AppImage with
([D800](architecture.md#decision-records)). None is installed on the
development machine or linked into kyubi; two of them leave code in what
users download.

| Tool | Version | Licence | From | In the package |
|---|---|---|---|---|
| NSIS | 3.10 (Ubuntu's `3.10-2ubuntu2`, read 2026-12-23) | zlib, and bzip2 and CPL-1.0 for two compression modules; the LZMA module's CPL-1.0 has an exception for installers ([licence](https://nsis.sourceforge.io/License)) | the CI runner's apt | the installer's and the uninstaller's own program |
| AppImage type 2 runtime | release `20251108`, pinned by SHA-256 | MIT; static with musl, libfuse (LGPL-2.1) and squashfuse (BSD-2-Clause) ([source](https://github.com/AppImage/type2-runtime)) | its GitHub release | the start of the AppImage |
| `mksquashfs`, `patchelf`, `strip` | the runner's | GPL-2.0-or-later, GPL-3.0-or-later | apt | nothing |
| Docker's official Rust image `1.100-bookworm` | pinned by digest | Debian 12's packages | Docker Hub | `libxkbcommon`, `libxkbcommon-x11` and `libxcb-xkb` (MIT), for systems that lack them, with their copyright files |

## Planned dependencies

Grouped by the kyubi crate that declares the dependency, following the
[crate map](architecture.md#crate-map). In each workspace, all versions
are declared once in `[workspace.dependencies]` and members use
`workspace = true` (**proposed**). "Transitive" rows are not declared by
kyubi. They are listed because kyubi depends on their exact version or
licence.

### kyubi-ui: GPUI and components

**Decided** by [D137](architecture.md#decision-records) (2026-12-21,
superseding D2): one GPUI, the official crates.io release that
gpui-component pins exactly. Read from crates.io and the published
sources on 2026-12-21.

| Crate | Version | Released | Licence | MSRV | Used by | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `gpui` | `=0.3.0` | 2026-12-09 | Apache-2.0 | not declared | `kyubi-ui`, `kyubi-feature-api`, `kyubi-feature-*` (its macros expand to literal `gpui::` paths), `gpui_tokio` | defaults: `font-kit`, `wayland`, `x11`, `windows-manifest`. Not `inspector`, `profiler`, `hot-reload`, `screen-capture`, `leak-detection` in release builds | API. From `zed-industries/gpui` commit `531fd5d` (`.cargo_vcs_info.json`); trusted publishing (`trustpub_data` names a workflow in `zed-industries/zed` at `d68056d`) |
| `gpui_platform` | `=0.3.0` | 2026-12-09 | Apache-2.0 | not declared | `kyubi` (calls `application()` at startup); `kyubi-ui`'s tests since 2026-12-26 (the system's own text, B1052) | default `multithreaded`; add `font-kit` (macOS has no glyphs without it), `wayland`, `x11` | API. Uploaded by hand by a Zed team member, no trusted publishing |
| `gpui_platform_windows`, `_linux`, `_macos`, `_apple`, `gpui_renderer_wgpu`, `gpui_renderer_d3d11` | `=0.3.0`, transitive | 2026-12-09 | Apache-2.0 | not declared | through `gpui_platform`, per target | none | API (`gpui_platform`'s target-specific dependencies; `gpui_renderer_wgpu` is Linux-only and optional, on wgpu 31.0.1) |
| `gpui_util` | `=0.3.0` | 2026-12-09 | Apache-2.0 | not declared | `gpui_tokio` (for `defer`); also transitive through `gpui` | none | API |
| `gpui-macros`, `gpui_sum_tree`, `gpui_refineable`, `gpui_scheduler`, `gpui_shared_string`, `gpui_http_client` | `=0.3.0`, transitive | 2026-12-09 | Apache-2.0 | not declared | through `gpui` | none | API. `gpui_http_client` 0.3.0 depends on `http`, `http-body`, `url`, `serde_urlencoded`, `serde`, `serde_json`, `bytes`, `futures`, `parking_lot`, `anyhow` and `log` (API, read 2026-12-21). None of them is an HTTP client or transport, so it ships no client, consistent with GPUI's `NullHttpClient` default |
| `gpui-pre-macros` | `=0.3.16`, transitive | 2026-12-07 | Apache-2.0 | not declared | through `gpui-component` and `gpui-base` 1.0.0, for `derive_inspector_reflection` | none | API. The one `gpui-pre` crate in the graph (D137); a proc macro that expands to `gpui::` paths, published by gpui-kit's maintainer without trusted publishing |
| `accesskit` | `0.24.1` | 2026-06-12 | MIT OR Apache-2.0 | 1.85 | through `gpui` (`^0.24.0`), and directly by `kyubi-ui` since 2026-12-05: the live-region announcer implements `Element::write_a11y_info`, which takes an `accesskit::Node`, and sets `live`, which `gpui` does not re-export | none | API. The workspace's requirement is the version the lockfile already held, so the lockfile gains no package |
| `gpui-component` | `=1.0.0` | 2026-12-14 | Apache-2.0 | not declared | `kyubi-ui` only (D137) | defaults only: its `gpui-pre` feature, which since 1.0.0 selects the official `gpui`. Do not enable `gpui-fast`: it swaps in a second GPUI. `tree-sitter-*` and `syntect` stay off: kyubi highlights code with `syntect` directly (D136), since the crate's own highlighter is not public | API. Requires `gpui =0.3.0`. 1.1.0 (2026-12-21) passes the seven-day cooldown on 2026-12-28 |
| `gpui-base` | `=1.0.0` | 2026-12-14 | Apache-2.0 | not declared | `kyubi-ui` (the composer's `Input`, [ui-and-keyboard.md](ui-and-keyboard.md)) | defaults; not `gpui-fast` | API. Requires `gpui =0.3.0` |
| `html5ever` | `0.39.0` | 2026-03-13 | MIT OR Apache-2.0 | 1.71.0 | `kyubi-matrix` (`kyubi_matrix::html`, the parser behind the rich-text sanitizer, EX-3 and EX-5, [verification.md §16](verification.md#16-rich-text-sanitizer)), chosen 2026-12-05 | defaults | API. Already in the lockfile through `ruma-html` 0.10.0, which `ruma` 0.18.0 pulls, so the lockfile gains no package. It builds its own tree in a flat arena rather than using `ruma-html`'s reference-counted nodes, whose drop recurses once per level of nesting |
| `comrak` | `1.4.0` | 2026-12-09 | BSD-2-Clause | 1.89 | `kyubi-matrix` (`kyubi_matrix::markdown`: reads the composer's Markdown, D180, EX-3), chosen 2026-12-21 | no defaults (no command line, no `syntect`) | API and licence (crates.io and the locked source, read 2026-12-21). It parses spoilers, `-#` and `__underline__` itself and gives each node's place in the source; kyubi uses its parser and tree, not its HTML output. Its build script only writes the HTML entity table to `OUT_DIR` (read 2026-12-21), so `deny.toml` admits it. The lockfile gains 12 packages: `comrak`, `caseless` 0.2.2, `entities` 1.0.1, `fearless_simd` 1.3.0 and its macros, `finl_unicode` 1.5.1 (its tables are Unicode-DFS-2016, allowed for this crate alone), `memchr-n` 0.1.10, `typed-arena` 2.0.2 and `phf` 0.14.0 with its three companions; none opens a file or a socket (their sources searched for `std::net`, `std::fs` and `std::process`, 2026-12-21). `pulldown-cmark` 0.13.6 (MIT) was the alternative |
| `syntect` | `5.3.0` | 2025-09-27 | MIT | not declared | `kyubi-ui` (syntax highlighting of a message's code blocks, D136, `kyubi_ui::syntax`), chosen 2026-12-21 | no defaults; `parsing`, `regex-fancy` (pure-Rust `fancy-regex` 0.16.2, no Oniguruma C library) | API (locked source; crates.io, read 2026-12-21). The pair `gpui-component` 0.11.0's optional `syntect` feature names, which stays off: its highlighter is crate-private. Brings `bincode` 1.3.3, which RustSec marks unmaintained (RUSTSEC-2025-0141); it only decodes the syntax dump compiled into the binary, so the advisory is ignored in `deny.toml` with that reason until 2027-06-01 (class *Act* of the [acceptance rule](#acceptance-rule)) |
| `two-face` | `0.5.3+bat-0.27.0` | 2026-11-28 | MIT OR Apache-2.0 | 1.82.0 | `kyubi-ui`: bat's syntax collection for `syntect`, about two hundred languages, loaded once on first use (D136), chosen 2026-12-21 | no defaults; `syntect-fancy` | API (crates.io, read 2026-12-21) |
| `image` | `0.25.10` | 2026-03-10 | MIT OR Apache-2.0 | 1.88.0 | directly by `kyubi-ui` since 2026-12-21: the `RgbaImage` a `Picture` holds and the `Frame` GPUI's `RenderImage::new` takes, which `gpui` does not re-export (D143) | the workspace's (`kyubi-media` row below), and `bmp` since 2026-12-22: a screenshot pasted on Windows is a bitmap, made a PNG before `kyubi-media` sees it (D290); on macOS also `tiff` since 2026-12-26: the system draws an application's icon as one, and no received file is read with it (D901) | API (`gpui` 0.3.0's `assets.rs` builds `RenderImage` from `image::Frame`). The version `gpui` and `kyubi-media` already build, so the lockfile gains no package |
| `jiff` | `1.1.1` | 2026-12-09 | Unlicense OR MIT | 1.85 | through `gpui-base`, `gpui-component` and `matrix-sdk-ui`, and directly by `kyubi-ui` since 2026-12-13: a timeline row's label carries its time in the local zone (`TimeZone::system`, `TimeZone::to_datetime`), [ui-and-keyboard.md](ui-and-keyboard.md#accessibility); `kyubi` since 2026-12-23: the UTC time in a log file's name (D635) | defaults, which `gpui-base` already enables | API. The workspace's requirement is the version the lockfile already held, so the lockfile gains no package and no feature; 1.1.1 (2026-12-09) is the newest release, read from crates.io on 2026-12-13. `kyubi-core` stays free of it: the label is display, not a decision |
| `unicode_names2` | `4.0.0` | 2026-09-08 | (MIT OR Apache-2.0) AND Unicode-DFS-2016 | 1.65.0 | `kyubi-ui` since 2026-12-21: the Unicode name an identifier's tooltip gives each escaped character (`U+200B ZERO WIDTH SPACE`, [D130](architecture.md#decision-records); EX-3), Unicode 17.0's names; C0 and C1 controls have none, and their aliases are a table in `id_draw` | none (defaults are empty; `no_std` off) | API and licence (crates.io, read 2026-12-21; `name` read in the crate's source, which returns no name for a control). The lockfile gained it and `unicode_names2_generator` 4.0.0, its build dependency, whose `phf_codegen` 0.11.3 and `rand` 0.8.8 it already held. Its build script generates the name tables from the Unicode data it ships, so `deny.toml` admits it among the build scripts and allows Unicode-DFS-2016 for this crate alone; `just deny` passes. No crate in the lockfile held Unicode names (the `unicode-*` crates there hold properties, not names) |
| `objc2-app-kit` | `0.3.2` | 2025-10-04 | Zlib OR Apache-2.0 OR MIT | 1.71 | `kyubi-ui`, `cfg(target_os = "macos")` only: `NSPasteboard` for the marked secret copy (`kyubi_ui::secret_clipboard`, M6, 2026-12-13); `kyubi-platform` since 2026-12-22: `NSWorkspace`'s "Increase contrast" (D401), and since 2026-12-23 its notice of sleep (D636) and the Dock tile's label and the attention request (D832), and since 2026-12-26 "Reduce transparency" and `NSColor`'s accent colour (D1001) | no defaults; `std`, `NSPasteboard`, and in `kyubi-platform` `NSWorkspace`, `NSAccessibility`, `NSColor`, `NSColorSpace` and `objc2-core-foundation`, all among `gpui-pre-macos`' own, `NSApplication`, `NSDockTile` and `NSResponder`, and since 2027-01-01 `NSAppearance` and `block2`, for the system's colours in its light and its dark look (D1221) | API (crates.io, read 2026-12-13; signatures read in the registry source). Already in the lockfile through `gpui-pre-macos`, so the lockfile gains no package |
| `ashpd` | `0.13.13` | 2026-07-17 | MIT | 1.87 | `kyubi`, Linux and FreeBSD, since 2026-12-22: the settings portal's `contrast` (D401), and since 2026-12-26 its `accent-color` (D1001) | no defaults; `async-io`, `settings`, both among `gpui_platform_linux`'s own | API (crates.io, read 2026-12-22; signatures read in the registry source). Already in the lockfile through `gpui_platform_linux`, so the lockfile gains no package |
| `zbus` | `5.19.3` | 2026-12-31 | MIT | 1.87 | `kyubi` and `kyubi-matrix`, Linux and FreeBSD, since 2026-12-23: logind's notices of the session's lock and of sleep, and its delay lock (D636), NetworkManager's state (D795), the signal with the taskbar's badge (D832), and the shared bus connection (D990) | no defaults; `async-io`, as `ashpd` has it; `p2p` in the tests | API. Moved from `5.19.2` to `5.19.3` (and the transitive `zbus` 6 from `6.10.0` to `6.12.0`, `zgvariant` with its derive from `2.0.0` to `2.1.0`, and with them `zbus_macros` `5.19.3`/`6.12.0`, `zbus_utils` `6.3.0`, `zruntime` `0.3.1`, `zocket` `0.3.0` and `zoter` `0.3.1`, which `zbus` 6.12 asks for; none with a build script) on 2027-01-01 for RUSTSEC-2026-0751 and RUSTSEC-2026-0752 ([bug-ledger.md](bug-ledger.md), B1433), with the seven-day publish-age cooldown waived for these releases of 2026-12-28 to 2026-12-31. Before that, moved from `5.19.1` to `5.19.2` (and the transitive `zbus` 6 copy from `6.9.0` to `6.10.0`, with `zbus_macros` `5.19.2`/`6.10.0`, `zbus_utils` `6.2.1`, `zvariant` `5.15.1` to `5.15.2`, `zvariant_utils` `4.2.0` to `4.2.1`, `zruntime` `0.2.5`/`0.3.0`, and no change to `zocket` `0.2.1` or `zoter` `0.3.0`; none with a build script) on 2026-12-30 for RUSTSEC-2026-0740 and RUSTSEC-2026-0741 (patched in `^5.19.2`, `>= 6.10.0` and `zvariant >= 5.15.2`, [bug-ledger.md](bug-ledger.md), B1220). The seven-day publish-age cooldown was waived for those six releases, all published 2026-12-29; `zruntime` `0.3.0` of 2026-12-27 is the oldest release the patched `zbus` 6 takes, and `zocket` stayed at `0.2.1` so no second `zocket` enters the graph. The workspace requirement rose to `5.19.2` so no resolve can fall back to `5.19.1`. Its earlier move from `5.19.0` to `5.19.1` on 2026-12-29 was for RUSTSEC-2026-0724 (B1213) |
| `objc2-foundation` | `0.3.2` | 2025-10-04 | MIT | 1.71 | `kyubi-ui`, `cfg(target_os = "macos")` only: the `NSData` and `NSString` the pasteboard calls take; `kyubi-platform` since 2026-12-23: the notification centres (D636) | no defaults; `std`, `NSData`, `NSString`, and in `kyubi-platform` `NSDistributedNotificationCenter`, `NSNotification`, `NSOperation` and `block2`, all among `gpui-pre-macos`' own | API (crates.io, read 2026-12-13). Already in the lockfile through `gpui-pre-macos` |
| `block2` | `0.6.2` | 2025-10-04 | MIT | 1.71 | `kyubi-platform`, `cfg(target_os = "macos")` only, since 2026-12-23: the blocks the notification centres call at a screen's lock and at sleep (D636) | defaults | API. Already in the lockfile through `gpui-pre-macos`, so the lockfile gains no package |
| `x11rb` | `0.13.2` | 2025-08-29 | MIT OR Apache-2.0 | 1.64 | `kyubi-ui`, `cfg(any(target_os = "linux", target_os = "freebsd"))`: the secret copy's own X11 connection and selection owner, in pure Rust (`RustConnection`, no libxcb) | defaults (none); `gpui-pre-linux` enables more on the same crate | API (crates.io, read 2026-12-13). The version `gpui-pre-linux` resolves; 0.14.0 is in the lockfile too, through `xa11y-linux` (`kyubi-ctl`). The lockfile gains no package |
| `wayland-client` | `0.31.15` | 2026-07-22 | MIT | 1.71 | `kyubi-ui`, Linux and FreeBSD: the secret copy's own Wayland connection; `kyubi` since 2026-12-26: whether the compositor offers a blur (D1001) | defaults | API (crates.io, read 2026-12-13). Already in the lockfile through `gpui-pre-linux` |
| `wayland-protocols` | `0.32.13` | 2026-06-19 | MIT | 1.86 | `kyubi-ui`, Linux and FreeBSD: `ext-data-control-v1` | `client`, `staging`, both among `gpui-pre-linux`' own | API (crates.io, read 2026-12-13). Already in the lockfile through `gpui-pre-linux` |
| `wayland-protocols-wlr` | `0.3.12` | 2026-03-31 | MIT | 1.71 | `kyubi-ui`, Linux and FreeBSD: `wlr-data-control-unstable-v1`, for compositors without the `ext` protocol | `client`, among `gpui-pre-linux`' own | API (crates.io, read 2026-12-13). Already in the lockfile through `gpui-pre-linux` |
| `unicode-segmentation` | `1.13.3` | 2026-06-01 | MIT OR Apache-2.0 | 1.85.0 | `kyubi-ui` since 2026-12-21: the extended grapheme clusters of a text, whose starts the shell hands the core's emoji presentation (D133, EX-3) | defaults | API (`UnicodeSegmentation::graphemes`, read in the registry source; Unicode 17.0.0) and licence (crates.io, read 2026-12-21). Already in the lockfile through `gpui-pre`, `cosmic-text` and `matrix-sdk-ui`, so the lockfile gains no package; 1.14.0 is the newest release |
| `url` | `2.5.9` | 2026-11-20 | MIT OR Apache-2.0 | 1.63 | `kyubi-ui` since 2026-12-26: a link's address taken apart and written as browsers read it, before the core judges it and a browser gets it ([D902](architecture.md#decision-records); EX-5) | defaults | API (`Url::parse`, `host_str`, `Position`, read in the registry source) and licence (crates.io, read 2026-12-25). Already in the lockfile through `ruma` and `gpui_http_client` |
| `emojis` | `0.9.1` | 2026-10-17 | (MIT OR Apache-2.0) AND Unicode-3.0 | 1.66 | `kyubi-ui` since 2026-12-22: every emoji with its Unicode name, group and GitHub short codes, for the composer's completion and the emoji picker (D410, D411); `kyubi-matrix` since 2026-12-23: which emoji a reaction's key means (D513) | defaults (none) | API (`iter`, `get`, `get_by_shortcode`, `Group::emojis`, `Emoji::{as_str, name, shortcode, shortcodes}`, read in the 0.9.1 source; a static table, no I/O) and licence (crates.io, read 2026-12-22; `Unicode-3.0` is already allowed in `deny.toml`). Already in the lockfile through matrix-sdk-ui, so the lockfile gains no package |
| `fend-core` | `1.5.9` | 2026-10-21 | MIT | none stated; edition 2024 | `kyubi-ui` since 2026-12-25: the arithmetic and the units of `/calculate` and `/convert` (D465) | defaults (none) | API (`Context::new`, `evaluate_with_interrupt`, `Interrupt`, `FendResult::get_main_result`, read in the 1.5.9 source) and licence (crates.io, read 2026-12-25). `forbid(unsafe_code)`, no dependencies, no I/O; without handlers for random numbers and exchange rates it refuses both. It nests one call per bracket, so it runs on a thread with a stack of its own. The lockfile gains one package |
| `unicode-properties` | `0.1.3` | 2024-09-30 | (MIT OR Apache-2.0) AND Unicode-3.0 | not declared | `kyubi-ui` since 2026-12-21: each character's `Emoji` and `Emoji_Presentation` properties for the core's emoji presentation (D133, EX-3) | no defaults; `emoji` | API (`UnicodeEmoji::emoji_status`, `is_emoji_char`, `EmojiStatus`, read in the 0.1.3 source; Unicode 16.0.0) and licence (crates.io, read 2026-12-21; `Unicode-3.0` is already allowed in `deny.toml`). Held at 0.1.3 because `gpui_platform_web` 0.3.0 requires `=0.1.3` (D137); 0.1.5 has Unicode 18.0.0 and the same API. Already in the lockfile through gpui, `rustybuzz` and `stringprep`, so the lockfile gains no package |

gpui-component 0.11.0 depended on `notify ^8.2.0` while `kyubi-settings`
uses notify 9.0.0; with gpui-component 1.0.0 the lockfile holds notify
9.0.0 alone (2026-12-21).

### Bundled fonts

Unmodified static fonts in `crates/kyubi-ui/assets/fonts/`, added
2026-12-16 ([D91](architecture.md#decision-records)) and updated
2026-12-17 ([D97](architecture.md#decision-records)), compiled into the
binary and given to GPUI's text system at startup
(`kyubi_ui::assets::add_fonts`). Their licence is
[OFL-1.1](../LICENSES/OFL-1.1.txt), and `REUSE.toml` names their
holders. OFL-1.1 lets a font be bundled with software under another
licence as long as it is not sold by itself.

| Face | Files | Holder |
|---|---|---|
| Source Sans 3 | regular, italic, semibold, semibold italic, bold | Adobe, with the Reserved Font Name "Source" |
| Source Code Pro | regular, semibold (release `2.042R-u/1.062R-i/1.026R-vf`) | Adobe, with the Reserved Font Name "Source" |

The four emoji faces `appearance.icons.emoji` chooses from
([D133, D212](architecture.md#decision-records)), the first two added
2026-12-21 and the others 2026-12-22, are compiled in and registered the
same way. Their licences ask that their authors be named, which
`REUSE.toml` and this table do, and an "About" view will when kyubi has
one.

| Face | File | Version and source | Licence | Size | Holder |
|---|---|---|---|---|---|
| Twemoji | `Twemoji.ttf` | Twemoji v17.0.3 (Emoji 17.0) SVGs from [jdecked/twemoji](https://github.com/jdecked/twemoji), built as a COLRv0 font by `scripts/build-twemoji-font.sh` with nanoemoji 0.16.0, since no current font build exists, with `U+FE0F` mapped to an empty glyph, then fitted by `scripts/fit-emoji-font.py --em 1120 --advance 1540` (D211): glyphs spaced as an emoji face spaces them, and the flags of England, Scotland and Wales mapped to private code points too; SHA-256 `66673acd63c67d3d46d99d54f3bbb855e8d6b48337c0a37f25a536c661db0817` | [CC-BY-4.0](../LICENSES/CC-BY-4.0.txt), which the FSF lists as compatible with every version of the GPL | 1.79 MB | Twitter, Inc and other contributors (2014 to 2021); Jason Sofonia, Justine De Caires and other contributors (since 2022) |
| OpenMoji | `OpenMoji.ttf` | OpenMoji 17.0.0's `OpenMoji-color-glyf_colr_0.ttf` from [hfg-gmuend/openmoji](https://github.com/hfg-gmuend/openmoji) (tag `17.0.0`; SHA-256 `8376fee074649ece235faba0d157d851f3d93632f0540ad1165feba1aba9ba37`), its name table changed by `scripts/rename-openmoji-font.py` to family "OpenMoji", style "Regular", without the weight-width-slope family "OpenMoji Color" (names 21 and 22) by which DirectWrite finds the released face (B93), then fitted by `scripts/fit-emoji-font.py` (D211): 1,008 ligatures added for the sequences spelled without `U+FE0F`, and the same three flags mapped; its drawings and widths unchanged. SHA-256 `f775070462aaed8fbe8f4d125140cb91ad9d8db3cad1112ba3cf5ba8536358c7` | [CC-BY-SA-4.0](../LICENSES/CC-BY-SA-4.0.txt), which may be used one way in GPLv3 work ([Creative Commons, 2015](https://wiki.creativecommons.org/wiki/ShareAlike_compatibility:_GPLv3)); kyubi is GPL-3.0-or-later | 2.69 MB | HfG Schwäbisch Gmünd and the OpenMoji contributors |
| Noto | `KyubiNotoEmoji.ttf` | Noto Emoji's SVGs (Emoji 18.0) from [googlefonts/noto-emoji](https://github.com/googlefonts/noto-emoji) at `3f09871a`, `2D/svg` and `third_party/region-flags/waved-svg`, built by `scripts/build-noto-font.sh`: gradients and layers reduced to what COLRv0 holds by `scripts/flatten-noto-emoji.py`, the font made with nanoemoji 0.16.0, named by `scripts/name-emoji-font.py` and fitted as Twemoji is (D212); SHA-256 `5d8c4d8e0590970060b7356572b6cc7fa40fffecd2101450b93bc00ff189ea53` | [OFL-1.1](../LICENSES/OFL-1.1.txt) for its fonts, no reserved font name; its images are Apache-2.0 and its flags in the public domain or otherwise exempt (the project's `README.md`, read 2026-12-22) | 4.45 MB | Google Inc. and the Noto Emoji contributors |
| Blobmoji2 | `Blobmoji2.ttf` | `fonts/Noto-COLRv0.ttf` (Emoji 18.0) of [DavidBerdik/blobmoji2](https://github.com/DavidBerdik/blobmoji2) at `9b35516a`, 2026-12-04 (SHA-256 `4436d2b4996777e62da490d5e3617f89bf08905b500db8e7cc799afbb661dbf7`), its drawings unchanged, named and fitted by `scripts/build-blobmoji-font.sh` in the same way (D212); SHA-256 `b439abf45f62426125674f833d9fda69940cdcb5034193e61210729c0967ac14` | [OFL-1.1](../LICENSES/OFL-1.1.txt), no reserved font name | 3.68 MB | Google Inc. and the Noto Emoji contributors; David Berdik and the Blobmoji2 contributors |

One face is kyubi's own. `KyubiBlank.ttf` (2026-12-23,
[D510](architecture.md#decision-records)) draws nothing: its one
character keeps the place of a custom emoji in a line of text. It is
built by `scripts/build-blank-font.py`, which reads the height of a line
from Source Sans 3 and copies no glyph of it, is 1,032 bytes, and has
the SHA-256
`cf75e2cbdc6074aff6b65f276dd5b90b84b6fab0462f3de70be47979b48c6d0d`. To
build it again:

```sh
uv run --with fonttools==4.60.1 scripts/build-blank-font.py crates/kyubi-ui/assets/fonts/SourceSans3-Regular.ttf crates/kyubi-ui/assets/fonts/KyubiBlank.ttf
```

### Bundled icons

The interface's icons ([D210](architecture.md#decision-records)), added
2026-12-22, are unmodified files of
[Lucide](https://github.com/lucide-icons/lucide) in
`crates/kyubi-ui/assets/icons/lucide/`, compiled into the binary by
`kyubi_ui::assets`. `history`, added 2026-12-23, and `sun`, `moon`,
`contrast` and `pipette`, added 2027-01-01, were not among those
compared below. Kyubi's own mark, `kamon.svg` beside them, is not
Lucide's. `shield-with-key.svg` beside them, added 2027-01-02, is
Lucide's `shield-alert` with its corner cut out for `key-of-shield.svg`,
which is Kyubi's own ([D1430](architecture.md#decision-records)); it
keeps Lucide's notice.

| Item | Value |
|---|---|
| Release | `lucide-static` 1.92.0 on npm, published 2026-12-15; 1.95.0 of 2026-12-22 was younger than the workspace's seven-day cooldown and has the same drawings of these icons (compared 2026-12-22, but for `flag` and `refresh-cw`, added later that day, and `bell-ring`, added 2026-12-26) |
| Checksum | the package's `integrity` on npm, compared 2026-12-22: `sha512-MEcHLzHewcNABIscsl7c/t9gFpx4SFsCaAE/S0oHBc/oD3+0+Xig6gDMyJNzR+gSoNd5GrPr8IAIrldXKpA49A==` |
| Licence | [ISC](../LICENSES/ISC.txt), "Copyright (c) 2026 Lucide Icons and Contributors"; the icons that Lucide's licence lists as derived from Feather also [MIT](../LICENSES/MIT.txt), "Copyright (c) 2013-present Cole Bemis". `REUSE.toml` names which |

To add an icon:

1. Find it on [lucide.dev](https://lucide.dev/icons/) and copy
   `icons/<name>.svg` from the release above, unchanged. A name the
   release lacks is an old one or a newer one: look for the drawing's
   current name first.
2. Add a line to `icons!` in `crates/kyubi-ui/src/assets.rs`, a name for
   what the icon is for and `"lucide/<name>"`.
3. If the package's `LICENSE` lists the icon as derived from Feather,
   add its path to the second Lucide entry in `REUSE.toml`.

An upgrade replaces every file from one newer release, and changes this
table with them.

### Bundled tables

Which country and which network an address belongs to
([D980](architecture.md#decision-records)), added 2026-12-26: packed
tables in `crates/kyubi-matrix/assets/networks/` (2.8 MB), compiled into
the binary and read by `kyubi_matrix::networks`. Nothing is downloaded
while kyubi runs. `sources.toml` beside them names the day, each source
and its checksum.

| Table | Source | Licence |
|---|---|---|
| Country of an address (`country-v4.br`, `country-v6.br`) | `user-country` of [sapics/ip-location-db](https://github.com/sapics/ip-location-db) | [PDDL-1.0](../LICENSES/PDDL-1.0.txt) |
| Network of an address and its owner's name (`network-v4.br`, `network-v6.br`, `names.br`) | `origin-asn` of the same | PDDL-1.0 |
| Networks that sell a VPN (`vpn.txt`, 27) or hosting (`hosting.txt`, 945) | the hand-kept lists in `input/` of [X4BNet/lists_vpn](https://github.com/X4BNet/lists_vpn), whose generated lists of addresses, made from IPLocate's CC BY-SA data, are not used | [MIT](../LICENSES/MIT.txt), "Copyright (c) 2026 X4B (Mathew Heard)" |

`uv run scripts/build-network-tables.py` makes them anew; do that before
a release, since networks change hands. The dashboard shows the table's
day.

### Bundled dictionaries

The words of sixteen languages and countries for the composer's spelling
([D1383](architecture.md#decision-records)), added 2027-01-02: 9 MB in
`crates/kyubi-spelling/assets/`, compiled into the binary, from
[LibreOffice's collection](https://github.com/LibreOffice/dictionaries)
at commit `79195b017` of 2026-11-24, in UTF-8 and else unchanged.
`sources.toml` beside them has the addresses and checksums. Where the
authors leave a choice of licences, the table names the one Kyubi takes
each under, as `REUSE.toml` does; GPL-3.0 can take in every one.

| Dictionary | Authors' terms | Taken under |
|---|---|---|
| `en-US`, `en-AU`, `en-CA` | SCOWL's permissive notices | [SCOWL](../LICENSES/LicenseRef-SCOWL.txt) |
| `en-GB` | LGPL, no version named | LGPL-2.1-or-later |
| `de-DE`, `de-AT`, `de-CH` | GPL-2.0 or GPL-3.0 | GPL-3.0-only |
| `fr-FR` | MPL-2.0 | MPL-2.0 |
| `es-ES` | GPL-3.0-or-later, LGPL-3.0-or-later or MPL-1.1-or-later | GPL-3.0-or-later |
| `pt-BR` | LGPL-3.0 or MPL | LGPL-3.0-only |
| `pt-PT` | GPL-2.0, LGPL-2.1 or MPL-1.1 | LGPL-2.1-only, whose section 3 allows any later GPL |
| `it-IT` | GPL-3.0 | GPL-3.0-only |
| `nl-NL` | BSD-3-Clause or CC-BY-3.0 | BSD-3-Clause |
| `pl-PL` | GPL-2.0, LGPL-2.1, MPL-1.1, Apache-2.0 or CC-BY-4.0 | Apache-2.0 |
| `ru-RU` | a BSD licence that asks for changed versions to be marked | [its own text](../LICENSES/LicenseRef-Lebedev.txt) |
| `sv-SE` | LGPL-3.0 | LGPL-3.0-only |

`uv run scripts/build-dictionaries.py` makes them anew from the commit
it names. Read each licence again when that changes.

### gpui\_tokio (vendored)

**Proposed.** The [crate map](architecture.md#crate-map) lists Zed's
Apache-2.0 crate as vendored, and no decision record chooses vendoring
it. [D21](architecture.md#decision-records) (accepted, superseding D3)
sets the terms: the copy in `crates/gpui_tokio` keeps its licence notice
and records its origin. It is not published on crates.io, and GPUI's own
repository (`zed-industries/gpui`) does not hold it; it stays in Zed's
(checked 2026-12-21).

| Item | Value | Evidence |
|---|---|---|
| Source | `crates/gpui_tokio/` at Zed commit `d68056d`, the commit whose release workflow published `gpui` 0.3.0 (D137). The file is byte for byte the one first vendored from `f126950`, the commit `gpui-pre` 0.3.14 named | src (raw file at both commits, compared 2026-12-21); API (`trustpub_data`) |
| Upstream licence | `license = "Apache-2.0"`; `LICENSE-APACHE` in the crate directory is a link to the repository's root `LICENSE-APACHE`, identical to the copy in `crates/gpui_tokio` | src |
| Upstream size | `src/gpui_tokio.rs`, 100 lines | src |
| Upstream dependencies | `anyhow`, `gpui`, `gpui_util`, `tokio` with `rt-multi-thread` | src |
| kyubi's mapping | `gpui` and `gpui_util` are the crates.io releases at `=0.3.0`, under their own names. `anyhow` and `tokio` are the workspace versions | API |
| Re-vendoring | Every GPUI bump compares the file with Zed's at the commit that published the release, and copies it again if it changed, in the same commit as the bump (**proposed**) | |

The first MSVC build on 2026-11-29 compiled it against `gpui-pre 0.3.14`
with only the renames
([Q52](open-questions.md#settled-by-a-test-or-prototype)), and on
2026-12-21 it type-checked against `gpui` 0.3.0 unchanged.

### kyubi-matrix: the Matrix stack

**Decided** by [D4](architecture.md#decision-records): crates.io
releases, never git `main`.

| Crate | Version | Released | Licence | MSRV | Used by | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `matrix-sdk` | `0.21.0` | 2026-12-17 | Apache-2.0 | 1.96 | `kyubi-matrix`; `kyubi-feature-*` through `kyubi-matrix` | keep defaults (`e2e-encryption`, `automatic-room-key-forwarding`, `sqlite`, `rustls-aws-lc-rs`). Add `bundled-sqlite`, `qrcode` (QR login), `sso-login` (legacy SSO; starts a local `axum` server) and, since 2026-12-26, `experimental-send-custom-to-device`, which sends the address of a bundle of room keys (D1100; it adds no crate). Add `unstable-msc4388` and `unstable-msc4354` only when a default-set feature module needs them ([features-and-mscs.md](features-and-mscs.md#ruma-unstable-features-versus-runtime-gating)). `socks` not needed: it only forwards to `reqwest/socks`, which `kyubi-net` enables | API; [research/matrix-sdk.md](research/matrix-sdk.md#1-versions-and-msrv-verified-source) (R). Every matrix-sdk crate moved from 0.20.0 to 0.20.1 on 2026-12-21 for RUSTSEC-2026-0699 to RUSTSEC-2026-0704 (patched in `>= 0.20.1`, which `cargo deny` reported that day), inside the publish-age cooldown, which was waived for that one `cargo update -p matrix-sdk --precise 0.20.1`; the manifests' `0.20.0` requirements already allow it. Its CHANGELOG lists two security fixes and the base and UI crates none; the source diff from 0.20.0 changes no public item (read 2026-12-21) |
| `matrix-sdk-ui` | `0.21.0` | 2026-12-17 | Apache-2.0 | 1.96 | `kyubi-matrix`; dev, since 2026-12-13, `kyubi-ui` (the custom-event T0 test) | default `rustls-aws-lc-rs` (= `matrix-sdk/rustls-aws-lc-rs`), kept. `experimental-search` (= `matrix-sdk/experimental-search`) left on 2026-12-22 with `matrix-sdk-search`, tantivy and some forty crates below them: the search view reads the event cache instead (D360). Its `unstable-msc4354` forwards to matrix-sdk's; other opt-ins are `unstable-msc3956`, `unstable-msc4274`, `unstable-msc4426`, `unstable-msc4546` | API |
| `matrix-sdk-base` | `0.21.0` | 2026-12-17 | Apache-2.0 | 1.96 | `kyubi-matrix`, directly: the crypto settings types matrix-sdk does not re-export ([crate map](architecture.md#crate-map)) | none of its own. Its default set is empty, and `e2e-encryption` arrives through matrix-sdk's default (API, read 2026-11-29). `testing` only as a dev feature | API. Since 2026-12-21 the workspace requires `0.21.0` of `matrix-sdk`, `matrix-sdk-ui`, `matrix-sdk-base` and `matrix-sdk-test`, the release that fixes RUSTSEC-2026-0699 to RUSTSEC-2026-0704 ([bug-ledger.md](bug-ledger.md), B91), so no resolve can fall back to 0.20.0 |
| `matrix-sdk-crypto`, `matrix-sdk-sqlite` | `0.21.0`, transitive | 2026-12-17 | Apache-2.0 | 1.96 | through `matrix-sdk` | `matrix-sdk-sqlite/bundled` through `bundled-sqlite` | API. Since 2026-12-23 `matrix-sdk-crypto` is [a patched copy](#matrix-sdk-crypto-a-patched-copy) (D444) |
| `ruma` | `0.18.0` | 2026-11-16 | MIT | 1.89 | `kyubi-feature-api`, `kyubi-feature-*`, `kyubi-matrix` | per module: each module enables the `unstable-mscNNNN` features it needs ([features-and-mscs.md](features-and-mscs.md#ruma-unstable-features-versus-runtime-gating)). `kyubi-feature-polls` enables `events` and `unstable-msc3381` (2026-12-03), which matrix-sdk-ui already turns on, so the lockfile does not change. The cfg `ruma_unstable_exhaustive_types` stays unset | API; matrix-sdk 0.21.0 requires `ruma ^0.18.0` (API) |
| `vodozemac` | `0.12.0`, transitive | 2026-12-02 | Apache-2.0 | 1.96 | through `matrix-sdk-crypto` | none | API; matrix-sdk requires `^0.12.0` |
| `tokio` | `1.54.1` (latest 1.54.x) | 2026-10-21 | MIT | 1.85 | `kyubi` (creates the runtime), `kyubi-matrix`, `kyubi-net`, `gpui_tokio`; since 2026-12-16 `kyubi-ui` (`sync` alone: the channel a drawn frame asks for avatars through, polled without a runtime); dev, since 2026-12-13, `kyubi-ui` (`rt`, `time`: the custom-event T0 test's current-thread runtime) | `rt-multi-thread`, `sync`, `time`, `macros`; `fs` and `io-util` where used; since 2026-12-23 `signal` in `kyubi`, for the end of `kyubi config edit` (D623) | API; matrix-sdk requires `^1.54.1` |
| `brotli-decompressor` | `5.0.3` | 2026-06-14 | BSD-3-Clause/MIT | not declared | `kyubi-spelling` since 2027-01-02 ([Bundled dictionaries](#bundled-dictionaries)) and `kyubi-matrix` since 2026-12-26 (`networks`: unpacks the bundled tables of countries and networks, [D980](architecture.md#decision-records); [Bundled tables](#bundled-tables)) | default (`std`); it reads only what is compiled into the binary | API (crates.io, read 2026-12-26). Already in the lockfile through `lopdf`, so no version changed |
| `eyeball` | `0.8.8` | 2024-06-22 | MPL-2.0 | 1.70 | `kyubi-matrix` (observable values to the UI) | none | API; matrix-sdk requires `^0.8.8` |
| `eyeball-im` | `0.9.1` | 2026-09-14 | MPL-2.0 | 1.64 | `kyubi-matrix`, `kyubi-ui` (`VectorDiff` application) | default (empty) | API; matrix-sdk requires `^0.9.1` |
| `futures-util` | `0.3.34` | 2026-08-11 | MIT OR Apache-2.0 | 1.71 | `kyubi-matrix` (`StreamExt::next` on the SDK's room-list, timeline and state streams, which matrix-sdk and matrix-sdk-ui return as `impl Stream` and do not re-export a trait for) | `default-features = false`: the stream combinators need none | API (crates.io, read 2026-11-30); already in the lockfile through matrix-sdk, so adding it changed no version |
| `async-trait` | `0.1.92` | 2026-08-08 | MIT OR Apache-2.0 | 1.71 | `kyubi-matrix` since 2026-12-25: `matrix_sdk_base::event_cache::store::EventCacheStore`, which the message index wraps (D891), is an `async_trait` trait, and matrix-sdk-base does not re-export the macro in a form for outside use | none | API (crates.io, read 2026-12-25: 0.1.92 is the newest release); already in the lockfile through matrix-sdk-base |
| `futures-channel` | `0.3.34` | 2026-08-11 | MIT OR Apache-2.0 | 1.71 | `kyubi-ui` since 2026-12-23: `gpui::Platform`, which `kyubi_ui::platform` wraps, returns its `oneshot::Receiver` ([D640](architecture.md#decision-records)), and `gpui` does not re-export it | defaults, as `gpui` | API (crates.io and the locked `gpui` source, read 2026-12-23). Already in the lockfile through `gpui` |
| `smallvec` | `1.16.6` | 2026-11-18 | MIT OR Apache-2.0 | not declared | `kyubi-ui` since 2026-12-23: the same trait takes a `SmallVec` | defaults, as `gpui` | API (crates.io and the locked `gpui` source, read 2026-12-23). Already in the lockfile through `gpui` |

Notes:

- **ruma version.** kyubi declares `ruma = "0.18.0"` itself so feature
  modules can enable ruma features. Cargo unifies it with matrix-sdk's
  `^0.18.0` into one crate. A ruma release that matrix-sdk has not
  adopted must not be taken separately (**proposed**).
- **matrix-sdk-base moves with matrix-sdk.** It is declared directly
  only because `kyubi-matrix` names types matrix-sdk does not re-export.
  Its requirement is the same `0.21.0`, changed in the same commit as
  every other matrix-sdk crate ([Bump cadence](#bump-cadence)). A
  version that matrix-sdk does not require would put two copies of the
  base crate, and two incompatible sets of its types, in the graph.
  Since 2026-12-26 it is the copy in
  [crates/matrix-sdk-base](../crates/matrix-sdk-base/KYUBI.md) (D1095),
  so a bump unpacks the new version there.
- **`experimental-encrypted-state-events`** of matrix-sdk is on since
  2026-12-26, to encrypt room state (D1092, D1095). It turns on ruma's
  `unstable-msc4362`.
- **New with 0.21.0** (2027-01-01): `fs4` 1.1.1 (MIT OR Apache-2.0),
  with which matrix-sdk-sqlite reads how much space a disk has left
  before it copies a database, is the one crate that was not in the
  lockfile before.
- **`automatic-room-key-forwarding`** stays on. It is the own-device
  mechanism
  [accounts-and-crypto.md](accounts-and-crypto.md#the-same-user-id-logged-in-twice)
  relies on.
- **eyeball licence.** MPL-2.0 is file-level copyleft. Its section 3.3
  lets a larger work combine MPL-2.0 code with GPL code unless the code
  is marked "Incompatible With Secondary Licenses"
  ([MPL-2.0 text](https://www.mozilla.org/media/MPL/2.0/index.txt), read
  2026-11-29). Neither `eyeball` 0.8.8 nor `eyeball-im` 0.9.1 contains
  that notice (src: both `.crate` tarballs, searched 2026-11-29), so
  they can be used in GPL-3.0-or-later kyubi
  ([D21](architecture.md#decision-records)). Their files keep MPL-2.0 in
  any case, so kyubi depends on the crates and does not copy their files
  into its own.

### kyubi-net: HTTP

**Decided** by [D16](architecture.md#decision-records) and
[D20](architecture.md#decision-records): `kyubi-net` builds or uses a
client only with the core's `EgressPermit`, and every client's proxy is
explicit. That only `kyubi-net` builds a `reqwest::Client` is the
spine's one-network-constructor boundary
([architecture](architecture.md#shape-of-the-system),
[privacy-and-security.md](privacy-and-security.md)), enforced by
clippy's `disallowed-methods`. The client is passed to matrix-sdk
through `ClientBuilder::http_client`.

| Crate | Version | Released | Licence | MSRV | Used by | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `reqwest` | `0.13.5` | 2026-09-08 | MIT OR Apache-2.0 | 1.85 | `kyubi-net` | `default-features = false`, then `rustls`, `socks`, `http2`, `gzip`, `stream` | API |
| `hyper-util` | `0.1.21`, transitive | 2026-09-24 | MIT | 1.85 | through reqwest | none added | API; parses SOCKS credentials from the proxy URL ([research/tor-privacy.md](research/tor-privacy.md#1-three-findings-that-block-the-design), R) |
| `rustls` | `0.23.49` | 2026-12-11 | Apache-2.0 OR ISC OR MIT | 1.71 | `kyubi-net` (since 2026-12-23, D720): the TLS configuration it hands to reqwest, for the order of the key exchange groups | `default-features = false`, then `aws_lc_rs`, `std`, `tls12`, all of which reqwest's dependencies turn on anyway | API; src. Moved from 0.23.46, past the cooldown: 0.23.48 puts X25519MLKEM768 and P-384 first by default, 0.23.49 adds the second key share and `ClientConfig::kx_selector`. The source diff from 0.23.46 was read 2026-12-23; the rest is a stricter limit on writes under one TLS 1.2 key, deprecations and the server side |
| `aws-lc-rs` | `1.19.0` | 2026-10-28 | ISC AND (Apache-2.0 OR ISC) | 1.71 | `kyubi-net`, dev-dependency (since 2026-12-23): a fresh key pair for the test servers of its TLS tests; `kyubi-matrix` (since 2027-01-02, D1414): checks Ed25519 signatures a second time and computes public keys from private ones, where matrix-sdk has vodozemac's library | `default-features = false`, then `aws-lc-sys`, `prebuilt-nasm`, as rustls asks | already in the lockfile through rustls |
| `rustls-platform-verifier` | `0.7.1` (reqwest allows `>=0.6.0, <0.8.0`) | 2026-09-24 | MIT OR Apache-2.0 | 1.85 | `kyubi-net`, directly since 2026-12-23 (D720), and through reqwest's `rustls` feature. Used only by clients with the core's revocation permit (below, [Q76](open-questions.md#settled-by-a-test-or-prototype)) | none | API; src for the revocation note below |
| `serde`, `serde_json` | as below | | MIT OR Apache-2.0 | | `kyubi-net` (M4, 2026-12-01): reading the helper's protocol-v1 lines and writing its own | `serde/derive` | API; already in the lockfile |
| `tokio` | `1.54.1` | 2026-10-21 | MIT | 1.85 | `kyubi-net`: `rt-multi-thread`, `sync`, `time`, `macros`, and since M4 `process` and `io-util` (the supervisor spawns the helper and reads its pipes); dev, since 2027-01-01, `test-util`, for the paused clock of the test of the HTTP/2 pings (D1170) | as listed | API |
| `tower-layer`, `tower-service` | `0.3.3`, `0.3.3` | 2024-08-13, 2024-08-13 | MIT | not declared | `kyubi-net` (M4, 2026-12-01): the connect gate is a reqwest `connector_layer`, written against tower's `Layer` and `Service` traits | default | API; already in the lockfile through reqwest |
| `webpki-root-certs` | `1.0.12` | 2026-11-10 | CDLA-Permissive-2.0 (cargo-deny exception for this crate alone) | 1.71 | `kyubi-net`: the bundled Mozilla roots that clients without the core's revocation permit (every `tor`, `tor-external` and `proxy` client) verify against ([Q76](open-questions.md#settled-by-a-test-or-prototype)) | defaults | API (crates.io, read 2026-12-01); already in the lockfile through rustls-platform-verifier (M4, 2026-12-01) |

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
  certificates. The OS verifier can reach the network itself (below), so
  `tor`, `tor-external` and `proxy` clients are proposed to bypass it
  (Q76).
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

**Revocation fetching outside the proxy
([Q76](open-questions.md#settled-by-a-test-or-prototype)).** The
platform verifier hands the chain to the OS. If the OS fetches
revocation data, it does so through its own network stack, which knows
nothing of the account's SOCKS or HTTP proxy (inferred, strongly, as in
[privacy-and-security.md](privacy-and-security.md); no test has observed
a fetch). What rustls-platform-verifier 0.7.1 asks for per platform
(src: the published `.crate`, read 2026-11-29):

- **Windows** (`src/verification/windows.rs`). The production chain
  engine sets `CERT_CHAIN_REVOCATION_CHECK_END_CERT` and
  `CERT_CHAIN_REVOCATION_ACCUMULATIVE_TIMEOUT`, and lowers
  `dwUrlRetrievalTimeout` to 10 s. That asks CryptoAPI to check the end
  certificate's revocation and allows it to retrieve URLs for it; that
  it then fetches CRL or OCSP data when none is cached is inferred.
  `CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL`, which would stop network
  retrieval, appears only in `new_with_fake_root`, under
  `cfg(any(test, feature = "ffi-testing", feature = "dbg"))`. It is a
  test setting, not a switch kyubi can use.
- **macOS** (`src/verification/apple.rs`). A comment in the test-root
  path says the code "does not currently limit revocation from fetching
  information online, or prevent the downloading of root CAs".
- **Linux and the BSDs** (`src/verification/others.rs`). The verifier
  wraps rustls's `WebPkiServerVerifier` over the platform's root
  certificates, and the only revocation input it passes on is the OCSP
  response stapled in the handshake. The file contains no fetch.

For a `tor` account, a fetch made by the OS reaches the CA from the real
address, and an OCSP request names the certificate and so the
homeserver. [privacy-and-security.md](privacy-and-security.md) proposes
that `tor`, `tor-external` and `proxy` clients verify against locally
loaded roots with rustls's WebPKI verifier instead of the platform one.
The root source and its crate are chosen with Q76. If Q76 picks bundled
Mozilla roots, the candidates are `webpki-roots` 1.0.12 and
`webpki-root-certs` 1.0.12 (both 2026-11-10, MSRV 1.71; webpki-roots
describes itself as "Mozilla's CA root certificates for use with
webpki"; API, read 2026-11-29), whose licence `CDLA-Permissive-2.0` is
then added to the allow-list with the crate named
([cargo-deny](#cargo-deny)). *Built, 2026-12-01 (M4):* `kyubi-net` takes
`webpki-root-certs` 1.0.12, already in the lockfile and already under a
cargo-deny exception for that licence. It gives DER certificates, which
rustls's `RootCertStore::add` takes as they are. A client gets the
platform verifier only with the core's permit for the operating system's
revocation fetches, which the core gives under `direct` alone, so every
`tor` and `tor-external` client verifies against these roots.

Feature unification is graph-wide. One dependency that enables reqwest's
defaults would bring `system-proxy` back for every client. matrix-sdk
0.20.0 and `oauth2-reqwest` 0.1.0-alpha.3 declare reqwest with
`default-features = false`. matrix-sdk-ui 0.20.0 has no reqwest
dependency of its own and reaches it only through matrix-sdk (API, read
2026-11-29). jsonschema's defaults would add reqwest and rustls, which
is a second reason to turn them off
([kyubi-settings](#kyubi-settings-and-kyubi-settings-macros)). A CI
check confirms the result
([Feature-unification audits](#feature-unification-audits)).

### kyubi-settings and kyubi-settings-macros

The design is in [configuration.md](configuration.md#crates-used), which
lists the same versions.

| Crate | Version | Released | Licence | MSRV | Used by | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `schemars` | `1.2.3` | 2026-10-12 | MIT | 1.74 | `kyubi-settings`, `kyubi-feature-api` (action argument schemas), `kyubi-feature-threads` (its settings' value schemas) | defaults `derive`, `std` | API |
| `jsonschema` | `0.63.2` | 2026-11-26 | MIT | 1.85 | `kyubi-settings`; `kyubi-ui`'s tests | **`default-features = false`**. Defaults are `resolve-http`, `resolve-file`, `tls-aws-lc-rs` and `idna`. `resolve-http` pulls reqwest and rustls, and the two resolvers let a `$ref` reach the network or the filesystem. Dropping `idna` presumably weakens internationalised hostname formats (inferred from the name; no kyubi setting uses them) | API; [research/config.md](research/config.md#3-crates-versions-from-the-cratesio-api) (R) |
| `jsonc-parser` | `0.34.0` | 2026-09-27 | MIT | not declared | `kyubi-settings` | `cst` | API |
| `toml_edit` | `0.25.22+spec-1.1.0` | 2026-12-17 | MIT OR Apache-2.0 | 1.85 | `kyubi-settings` | defaults `parse`, `display` | API. Moved from 0.25.21 on 2026-12-19, inside the publish-age cooldown, because 0.25.21 panics on a malformed file instead of returning an error (the owner's report [toml-rs/toml#1273](https://github.com/toml-rs/toml/issues/1273), filed 2026-12-16, fixed by [toml-rs/toml#1274](https://github.com/toml-rs/toml/pull/1274), merged 2026-12-17 as `b8ed94d1b0ef`; `TODO.md`, the TOML parser item in *Done*). The release changes only `parser/document.rs` (source diff read 2026-12-19). It returns an error for the reproducer, not a document without the header's key (`kyubi-settings` `tests/it/toml.rs`, on-ci run 50467121139) |
| `toml` | `1.2.3+spec-1.1.0` | 2026-11-25 | MIT OR Apache-2.0 | 1.85 | `kyubi-settings`, only if typed serde reads from TOML are needed. [configuration.md](configuration.md) reads through `toml_edit`'s `Document` | defaults `std`, `serde`, `parse`, `display` | API; **proposed**, not in the crate map |
| `serde-saphyr` | `2.2.0` (3.0.0-rc.1 exists and is not used) | 2026-11-18 | MIT OR Apache-2.0 | 1.89 | `kyubi-settings` | defaults `serialize`, `deserialize`, `comments` | API |
| `yaml-edit` | `0.3.6` | 2026-10-31 | Apache-2.0 | 1.70 | `kyubi-settings` | default `binary` (YAML `!!binary` through `base64`) | API. Failed the full round-trip test ([Q8](open-questions.md#settled-by-a-test-or-prototype), 2026-12-01); kept under [D40](architecture.md#decision-records) for YAML edits, whose weaker guarantee has its own property test. Kyubi uses only its lossless lexer (`yaml_edit::lex`), to bound values and find anchors, aliases and merge keys (M3, 2026-12-01) |
| `notify` | `9.0.0` | 2026-11-21 | CC0-1.0 | 1.91 | `kyubi-settings` | default `macos_fsevent` | API |
| `serde_path_to_error` | `0.1.20` | 2025-09-15 | MIT OR Apache-2.0 | 1.61 | `kyubi-settings` | none | API |
| `miette` | `7.6.0` | 2025-04-27 | Apache-2.0 | 1.70 | `kyubi` (the `config check` CLI only) | as needed for terminal output | API |
| `serde`, `serde_json` | `1.0.229`, `1.0.157` | 2026-07-18, 2026-12-07 | MIT OR Apache-2.0 | 1.56, 1.71 | `kyubi-settings`, `kyubi-feature-api`, `kyubi-matrix`, `kyubi-feature-threads` (`serde` alone, its settings' values); `serde_json` also in `kyubi` (D22's log layer, `kyubi logs` and `kyubi config`) and `kyubi-ui` (the settings editor's values, M3) | `serde/derive` | API. `serde_json` moved from 1.0.154 to 1.0.157 on 2026-12-07 for RUSTSEC-2026-0649 and RUSTSEC-2026-0650 (patched in `>= 1.0.157`, read in the advisory database that day), inside the publish-age cooldown, which was waived for that one `cargo update -p serde_json --precise 1.0.157` in each workspace |
| `roxmltree` | `0.21.2` | 2026-10-24 | MIT OR Apache-2.0 | 1.60 | `kyubi-settings`, and since 2027-01-02 `kyubi-media` | **`default-features = false`**, `std` | API. Reads the icons a theme brings ([D887](architecture.md#decision-records)) and the SVG files the user sends ([D1375](architecture.md#decision-records)), there after `kyubi-media` has put in the entities and taken out the DTD, both within a bound; already in the lockfile through `usvg`. It refuses a file with a DTD unless told otherwise, so no entity grows (`ParsingOptions::allow_dtd` in its source, read 2026-12-26, and held by a test) |
| `inventory` | `0.3.25` | 2026-10-07 | MIT OR Apache-2.0 | 1.68 | `kyubi-settings`, `kyubi-feature-api`; `kyubi-feature-*` register through it (D10) | none | API. `inventory::submit!` expands unsafe code into the calling crate; it still compiles under `forbid(unsafe_code)` ([Q53](open-questions.md#settled-by-a-test-or-prototype), Windows, 2026-11-29) |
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
`gpui`, `schemars`, `serde`, `serde_json`, `thiserror` (its binding
error, 2026-12-03) and `inventory`, all at the versions above. It adds
no crate of its own.

`kyubi-ui` takes `gpui` with `test-support` as a dev-dependency
(2026-12-03), for the GPUI test dispatcher its feature-module tests run
in. It changes no release build: dev-dependencies are not in `kyubi`'s
release graph, and the workspace test build already has the feature
through `kyubi-automation`.

Since 2026-12-13 (M6 task 12A) `kyubi-ui` also takes `matrix-sdk` with
`testing`, `matrix-sdk-test`, `matrix-sdk-ui` and `tokio` (`rt`, `time`)
as dev-dependencies, for the custom-event T0 test in `features::tests`,
which syncs an event through `MatrixMockServer` into a live timeline
under kyubi's filter. All four were in the workspace test build already,
with those features, through `kyubi-matrix`, so the lockfile gains four
edges and no package.

### kyubi-decoder: received media

`kyubi-decoder` ([D850](architecture.md#decision-records)) brings no
package of its own (2026-12-25). It takes `image`, `thiserror` and
`tracing` as the workspace declares them, and confines itself through
`kyubi-platform`, whose `windows` features grew by
`Win32_System_JobObjects` and others that the lockfile's crate already
has. `fuzz/` depends on it and on `kyubi-platform` since the same day,
for the `decoder_answer` target, which adds `windows` and the `objc2`
crates to `fuzz/Cargo.lock` at the root's versions.

`resvg` 0.49.0 (Apache-2.0 OR MIT) is declared since 2026-12-26 to draw
received SVG pictures ([D930, D931](architecture.md#decision-records)),
in this crate alone. It is the version that `gpui` 0.3.0 has in the
build, so the root lockfile gains an edge and no package;
`fuzz/Cargo.lock` gains the packages below it, at the root's versions,
for the `drawing` target. Of its features it takes `raster-images`, for
the pictures an SVG embeds, and `text`, and leaves out `memmap-fonts`
and `system-fonts`: the process can open no font, and text is drawn with
the fonts in the program. An upgrade goes with GPUI's. Upstream's fixes
are followed as `resvg-hostile-files` in [upstream.toml](upstream.toml);
the time limit stays after them.

`flate2` 1.1.11 (MIT OR Apache-2.0) is declared since 2027-01-01 to
unpack an SVG that was sent packed
([D1203](architecture.md#decision-records)), in the decoding process
alone, with its default features (`miniz_oxide`, safe Rust). The
lockfile had it already, through `image`'s `png` among others, so it
gains an edge and no package. Version and licence read in the registry
source on that day.

### kyubi-fonts: the fonts of themes

`kyubi-fonts` ([D1005](architecture.md#decision-records)) cleans a font
file that a theme brings, in `kyubi-decoder`'s process. All rows are API
(crates.io, read 2026-12-26).

| Crate | Version | Released | Licence | MSRV | Used for | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `fontsan` | `0.8.0` | 2026-12-04 | BSD-3-Clause | not declared | the OpenType Sanitizer, which reads the hostile file and writes a well-formed one with only the tables Kyubi keeps | **`default-features = false`**, then `libz-rs` and `wuff`: WOFF and WOFF2 are unpacked by Rust crates | API, and its source. C++ built by `cc`, so a build needs a C++ compiler, as the workspace's other C++ does |
| `write-fonts` | `0.56.0` | 2026-11-10 | MIT OR Apache-2.0 | 1.85 | taking the instructions out of every glyph, writing the names, and reading the result again in Kyubi's process | the defaults and `read` | API, and its source. Reads through `read-fonts` 0.47.0, beside the 0.37.0 and 0.41.0 the lockfile already has |

`kyubi-settings` takes `sha2` too since 2026-12-26, for the digest that
the user's answer about a theme's font files is kept under (D1006). The
lockfile already had it.

### kyubi-spelling: dictionaries

`kyubi-spelling` ([D1382](architecture.md#decision-records)) reads
Hunspell dictionaries and asks them about words. All rows are API
(crates.io, read 2027-01-02).

| Crate | Version | Released | Licence | MSRV | Used for | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `spellbook` | `0.4.2` | 2026-06-03 | MPL-2.0 | 1.70 | checking a word and suggesting others | default (`default-hasher`) | API, and its source, which has `unsafe` in its string type and where it cuts a word into parts. Helix, an editor, uses it |
| `encoding_rs` | `0.8.44` | with the lockfile | (Apache-2.0 OR MIT) AND BSD-3-Clause | 1.88 | the user's own and the system's dictionaries, many of which are in an old encoding | default | already in the lockfile, through `lopdf` |
| `sys-locale` | `0.3.2` | with the lockfile | MIT OR Apache-2.0 | 1.56 | the system's language, for which the composer checks while none is set | default | already in the lockfile, through `gpui-base` |

It takes `brotli-decompressor` too, for the bundled dictionaries.

### kyubi-player: FFmpeg, dav1d and zlib

`kyubi-player` ([D851](architecture.md#decision-records)) links three C
libraries that no package manager brings. `scripts/ffmpeg.py` holds
their addresses and the SHA-256 of each archive, and builds them from
source, static and without anything of the system's. FFmpeg's signature
was checked with the project's key on 2026-12-25. A new version is one
commit that changes the script and this table.

| Library | Version | Licence as built | Used for | Evidence |
|---|---|---|---|---|
| [FFmpeg](https://ffmpeg.org/download.html) | 9.1 | LGPL-2.1-or-later (no `--enable-gpl`, no `--enable-nonfree`) | `libavformat`, `libavcodec`, `libswscale`, `libswresample` and `libavutil`: demuxers, decoders, scaling and resampling. No encoder, muxer, protocol, device or filter | its release archive and `LICENSE.md`, read 2026-12-25 |
| [dav1d](https://code.videolan.org/videolan/dav1d) | 1.5.5 | BSD-2-Clause | AV1, which FFmpeg has no software decoder of its own for | its release archive, 2026-12-25 |
| [zlib](https://zlib.net) | 1.4 | Zlib | compressed headers in MP4 and Matroska, and a few old screen codecs | its release archive, 2026-12-25 |

Of crates it adds none: `cc`, which compiles the two C files, and
`image`, whose type a HEIC or AVIF picture is handed over in
([D856](architecture.md#decision-records)), are the workspace's.

### kyubi-sound: the sound card

`kyubi-sound` ([D853](architecture.md#decision-records)) takes one crate
for each system. Neither opens a network connection: `pulseaudio` reads
`PULSE_SERVER`, and takes only a socket on this computer from it.

| Crate | Version | Released | Licence | MSRV | Used for | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `pulseaudio` | `0.3.2` | 2026-10-16 | MIT | not declared | Linux: the sound server's protocol over the session's socket | none exist | API and source, read 2026-12-26. Brings `enum-primitive-derive`; its `mio`, `futures`, `byteorder`, `log` and `thiserror` 1 were in the lockfile |
| `cpal` | `0.18.2` | 2026-08-16 | Apache-2.0 | 1.85 | Windows and macOS: the default output | defaults, which are none | API and source, read 2026-12-26. Brings `dasp_sample`, `coreaudio-rs` and three `objc2` crates. The lockfile also lists what it takes on systems where kyubi doesn't use it, such as `alsa` |
| `futures-executor` | `0.3.34` | with `futures` | MIT OR Apache-2.0 | 1.71 | Linux: waits for the stream to open, on the thread that plays | `std` | already in the lockfile |

### kyubi-media: attachments

**Proposed.** The [crate map](architecture.md#crate-map) gives
attachment processing to `kyubi-media`: decoding, orientation, metadata
stripping, re-encoding, thumbnails and blurhash. The pipeline and its
rules are in
[privacy-and-security.md](privacy-and-security.md#metadata-in-content),
which names the crates below. What may be sent is a `kyubi-core`
decision over the inventory these crates produce, and the send permit is
the core's ([D15](architecture.md#decision-records),
[D16](architecture.md#decision-records)). None of these crates opens a
socket or decides anything. All rows are API, read 2026-11-29.

| Crate | Version | Released | Licence | MSRV | Used for | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `image` | `0.25.10` | 2026-03-10 | MIT OR Apache-2.0 | 1.88.0 | decoding with `Limits`, `apply_orientation`, downscaling, JPEG and PNG encoding | **`default-features = false`**, then `jpeg`, `png`, `gif`, `webp`. Not `avif` (an AVIF encoder through `ravif`), `avif-native` (the C `dav1d` decoder; HEIC and AVIF are to go through FFmpeg's libraries instead, [D852](architecture.md#decision-records)), `nasm` or `rayon` | API. Defaults are `rayon` and `default-formats`, which is 15 formats including `avif`, `exr`, `tiff` and `dds`. `moxcms ^0.8.0` is a non-optional dependency |
| `moxcms` | `0.8.1` | 2026-03-07 | BSD-3-Clause OR Apache-2.0 | 1.85.0 | ICC profile to sRGB conversion | default (SIMD code paths, `lut`) | API. 0.9.2 (2026-11-07, MSRV 1.89.0) is newer. Declaring it would put a second moxcms beside the 0.8.x line that image requires, so kyubi declares `0.8.1` and moves with image |
| `img-parts` | `0.4.2` | 2026-11-03 | MIT OR Apache-2.0 | 1.63 | original-quality path: segment and chunk allow-lists for JPEG, PNG and WebP | default `std` | API |
| `nom-exif` | `3.8.0` | 2026-09-07 | MIT, by licence file (the API reports `non-standard`) | 1.83 | reading video metadata for the review panel | none; not `tokio` | API. The manifest has `license-file = "LICENSE"` and no `license` key, and that file is the MIT licence text (src: the 3.8.0 `.crate`, read 2026-11-29). Depends on `chrono ^0.4` and `regex` unconditionally |
| `kamadak-exif` | `0.6.2` | 2026-11-05 | BSD-2-Clause | 1.60 | the independent re-parse of encoded images ([D51](architecture.md#decision-records), Q112), and the EXIF fields of an item as given | none exist | API, read again 2026-12-07: still the newest release. Declared on 2026-12-07 (M6 R4-A), when the pipeline's first code needed it. Its one dependency is `mutate_once` (BSD-2-Clause; the lockfile takes 0.1.2, published 2025-08-16) |
| `lofty` | `0.25.5` | 2026-10-25 | MIT OR Apache-2.0 | 1.89 | removing audio tags; listing what remains | default `id3v2_compression_support` (`flate2`, to read compressed ID3v2 frames) | API |
| `simplecss` | `0.2.2` | 2025-01-06 | Apache-2.0 OR MIT | 1.65 | reading the style sheets of an SVG the user sends, so that their rules can be written into its elements ([D1375](architecture.md#decision-records)) | none exist | API, 2027-01-02; already in the lockfile through `usvg`, which reads style sheets with it too, so both read one the same way |
| `base64` | `0.23.1` | 2026-08-04 | MIT OR Apache-2.0 | 1.71.0 | the pictures an SVG the user sends embeds as `data:` addresses ([D1375](architecture.md#decision-records)) | default `std` | API, 2027-01-02; already in the lockfile |
| `lopdf` | `0.47.0` | 2026-11-04 | MIT | 1.88 | reading a PDF's Info dictionary and XMP for the panel; never writing | **`default-features = false`**. Defaults are `chrono-clock` and `rayon` | API. Unconditional dependencies include `aes`, `cbc`, `md-5`, `sha2`, `rand`, `flate2`, `nom` 8 and `brotli-decompressor` |
| `zip` | `9.9.0` | 2026-11-28 | MIT | 1.89 | reading entry timestamps and extra fields (Info-ZIP `0x7875`) for the panel; never extracting | **`default-features = false`**, no features. Defaults are `aes-crypto`, `bzip2`, `deflate64`, `deflate`, `lzma`, `ppmd`, `time`, `zstd`, `xz`. `zstd` and `bzip2` bring native code | API. Published with trusted publishing, the only crate in this table that is. Released one day before this read, so it falls inside the proposed seven-day publish-age cooldown ([rust skill, tooling](../.agents/skills/rust/references/tooling.md)) |
| `blurhash` | `0.2.3` | 2024-07-23 | Apache-2.0/MIT | not declared | the blurhash of the processed pixels | default `fast-linear-to-srgb`; not `image` or `gdk-pixbuf` (kyubi passes the pixel buffer) | API. Last release 16 months before this read; no known defect that matters here |

Notes:

- **The EXIF re-parser is `kamadak-exif`**, chosen by the owner on
  2026-12-03 ([D51](architecture.md#decision-records), Q112). nom-exif's
  licence was checked (MIT, as above), and one parser for both would
  have meant one fewer crate, but kamadak-exif gives images a parser
  that shares no code with the video reader.
- **nom-exif in cargo-deny.** Its licence comes only from a file.
  cargo-deny identifies a licence file's text with askalono and rejects
  a match below `confidence-threshold` (default 0.8), and a crate it
  cannot identify is "considered unlicensed"
  ([licences configuration](https://embarkstudios.github.io/cargo-deny/checks/licenses/cfg.html),
  read 2026-11-29). An unmodified MIT text should pass (inferred). The
  proposal is to pin it anyway with a `[[licenses.clarify]]` entry for
  `nom-exif`, `expression = "MIT"`, and the `LICENSE` file's hash, which
  is not computed yet. cargo-deny uses a clarification only "as long as
  the source files in the crate exactly match the clarification's
  hashes", so a release whose `LICENSE` changes is reviewed again.
- **Defaults off.** image, lopdf and zip default to far more than
  kyubi's reading and re-encoding needs: other formats, rayon thread
  pools, decompressors and encryption. That the listed features suffice
  for the pipeline is inferred from the feature tables, not built
  ([Unverified claims](#unverified-claims)).
- **Native code.** With the features above, no crate in this table
  compiles C (inferred from the dependency lists: `zune-jpeg`, `png`,
  `gif` and `image-webp` are Rust crates, and `dav1d`, `zstd` and
  `bzip2` stay off).
- **HEIC and AVIF decoding** needs no crate: FFmpeg's libraries, which
  come with the player, do it
  ([D856](architecture.md#decision-records)). The candidate that was
  weighed, `libheif-rs` 3.0.0 (2026-08-18, MSRV 1.82.0) with
  `libheif-sys` 5.3.2+1.23.7 (2026-11-20), is MIT on crates.io (API,
  read 2026-11-29). It binds the C libheif library, which Q106 describes
  as LGPL. cargo-deny reads a crate's manifest and licence files, not
  what the crate links, so the licence of a linked C library is reviewed
  by hand.
- **`little_exif`** (0.6.23, 2026-01-13, MIT OR Apache-2.0; API, read
  2026-11-29) is not used: privacy-and-security.md reports that its docs
  say unsupported types panic.

### kyubi-core

**Decided** in part. [D15](architecture.md#decision-records) keeps the
core to decisions over plain data, with no I/O and no calls into GPUI,
matrix-sdk, arti or the OS, and [D1](architecture.md#decision-records)
pins `vstd` at `=0.0.0-2026-11-22-0344`. The stricter rule, `vstd` and
no other dependency, with `[package.metadata.verus] verify = true`, is
stated in the crate map and AGENTS.md but has no D-record of its own, so
it is **proposed** here. No other dependency is planned. A dependency of
a verified crate would also be compiled by the Verus-pinned rustc, and
it would have to be erasure-safe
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
| `zbus-secret-service-keyring-store` | `1.0.1` | 2026-08-15 | MIT OR Apache-2.0 | 1.88 | `kyubi-matrix`, Linux and BSD; since 2026-12-26 the vendored [crates/zbus-secret-service-keyring-store](../crates/zbus-secret-service-keyring-store/README.md) through `[patch.crates-io]`, which can be given its connection ([D990](architecture.md#decision-records)) | `rt-tokio-crypto-rust`: the tokio runtime kyubi already has, and no OpenSSL. No default features exist, so one runtime-and-crypto pair must be chosen | API |
| `async-io` | `2.6.0` | 2025-09-14 | Apache-2.0 OR MIT | 1.71 | `kyubi`, Linux only, since 2026-12-26: waits for the greeting of the connection to the message bus, outside tokio as GPUI does ([D990](architecture.md#decision-records)) | defaults | API (crates.io, read 2026-12-26); already in the lockfile through zbus and GPUI |
| `rustix` | `1.1.6` | 2026-10-27 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | 1.65 | `kyubi`, Linux only, since 2026-12-26: hands a socket from one process to another without `unsafe` (`SCM_RIGHTS`, D990) | `net`, `process` | API (crates.io, read 2026-12-26); already in the lockfile |
| `argon2` | `0.6.0` | 2026-08-27 | MIT OR Apache-2.0 | 1.85 | `kyubi-matrix` (passphrase, D14, D392, D634) | `alloc`, `zeroize`; no default features, which are for password hash strings | API; [privacy-and-security.md](privacy-and-security.md) |
| `rpassword` | `7.5.5` | 2026-11-10 | Apache-2.0 | 1.85 | `kyubi` since 2026-12-23: `kyubi logs` asks for the passphrase on the terminal without showing it (D635) | none | API and source (crates.io, read 2026-12-23): it opens the terminal and nothing else. The lockfile gains it and `rtoolbox` 0.0.6 (Apache-2.0), its own helper |
| `chacha20poly1305` | `0.11.0` | 2026-06-28 | Apache-2.0 OR MIT | 1.85 | `kyubi-matrix` (key wrapping, kyubi's own caches) | default | API |
| `zeroize` | `1.9.2` | 2026-11-17 | Apache-2.0 OR MIT | 1.85 | `kyubi-matrix`, `kyubi-net`; since 2026-12-21 `kyubi` and `kyubi-ui`, for the log's values in the clear ([D155](architecture.md#decision-records)); since 2026-12-23 `kyubi-sqlite` (D630) and since 2026-12-25 `kyubi-platform` (D639) | default `alloc` | API; matrix-sdk already requires `^1.9.2` |
| `secrecy` | `0.10.3` | 2024-10-09 | Apache-2.0 OR MIT | 1.60 | `kyubi-matrix`, `kyubi-net` (SOCKS credentials) | none | API |
| `uuid` | `1.29.3` | 2026-11-17 | Apache-2.0 OR MIT | 1.89 | `kyubi-matrix` (`acct-id`s, cache file names) | `v4` | API |
| `directories` | `6.0.0` | 2025-01-12 | MIT OR Apache-2.0 | not declared | `kyubi` (resolves `ProjectDirs` once as the platform defaults that `kyubi-core`'s directory decision takes, with `--data-root` and, in development builds, `KYUBI_DATA_ROOT` ([D26](architecture.md#decision-records)), and passes the chosen paths down) | none | API. Last release about 22 months ago; it has no known defect that matters here |
| `embed-resource` | `3.0.12` | 2026-10-06 | MIT | 1.76 | `kyubi`, as a build-dependency: its build script compiles `resources/kyubi.rc`, which names `resources/kyubi.ico` (made from the brand mark by `scripts/make-icons.py`) as icon resource 1, the one `gpui-pre-windows` 0.3.14 loads for the window and the taskbar (`platform.rs`, `load_icon`); on other targets it compiles nothing | none | API and licence (crates.io, read 2026-12-20; the latest release); already in the lockfile through `gpui-pre`'s `windows-manifest` feature, so adding it changed no version |
| `tracing` | `0.1.44` | 2025-12-18 | MIT | 1.65 | every non-verified crate | defaults `std`, `attributes` | API |
| `tracing-subscriber` | `0.3.23` | 2026-03-13 | MIT | 1.65 | `kyubi` (installs kyubi's own JSON Lines layer, which redacts before it serializes, [privacy-and-security.md](privacy-and-security.md#logs-and-the-verified-redactor)); `kyubi-tor` has its own row in [tor/](#tor-kyubi-tor-and-kyubi-socks) | defaults (`smallvec`, `fmt`, `ansi`, `tracing-log`, `std`); `fmt` brings `registry`, which kyubi's layer sits on. **Not `json`** (below). `env-filter` if the log view needs runtime filters. Built (M2, 2026-11-30): the filter is `filter::Targets` (in the default set), which reads the `target=level` subset of `EnvFilter` syntax, so `env-filter` stays off | API (feature table read 2026-11-29; `fmt` = `registry`, `std`) |
| `blake3` | `1.8.9` | 2026-12-01 | CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception | not declared | `kyubi` (the log redactor's tags: `keyed_hash` of each span's text under a key drawn at startup, cut to 8 hex digits, D33); `kyubi-matrix` since 2026-12-16 (the colour seed of a Matrix ID, a whole degree, [User colours](ui-and-keyboard.md#user-colours)); `kyubi-sqlite` since 2026-12-23 (the page key, D630) | `default-features = false`, `std` | API (crates.io, read 2026-11-30); already in the lockfile through `matrix-sdk-store-encryption`, so adding it changed no version |
| `sqlite3mc-src` | `=208.0.0` | 2026-12-14 | MIT AND CC0-1.0 AND Unlicense AND (CC0-1.0 OR Apache-2.0) | 1.81 | `libsqlite3-sys`, the vendored copy, as a build dependency ([SQLite](#sqlite-bundled), [D630](architecture.md#decision-records)) | none; it has no build script and holds the C source alone | API (crates.io, read 2026-12-23); the three C files compared with the release archive of SQLite3 Multiple Ciphers 2.8.0 by SHA-256 the same day |
| `rusqlite`, `libsqlite3-sys` | `0.43.0`, `0.40.0` | 2026-11-15, 2026-11-11 | MIT | 1.89, 1.88 | `kyubi-sqlite` (D631), at the versions matrix-sdk-sqlite 0.21.0 uses; `rusqlite` also `kyubi-matrix` since 2026-12-25, for the message index (D890) | `libsqlite3-sys`: `bundled` | already in the lockfile through matrix-sdk; `libsqlite3-sys` is the vendored copy |
| `cc` | `1.11.3` | 2026-11-20 | MIT OR Apache-2.0 | 1.65 | the vendored `libsqlite3-sys`'s build script | defaults | already in the lockfile |
| `getrandom` | `0.4.4` | 2026-12-07 | MIT OR Apache-2.0 | 1.85 | `kyubi` (the log tag key at startup), `kyubi-net` (SOCKS slot credentials, M4), `kyubi-matrix` (the seed of each wait before a failed poll back-fill is asked for again, M6, 2026-12-07; a dev-dependency before), besides the dev-only crates below | defaults | API (crates.io, read 2026-11-30); already in the lockfile (M2, 2026-11-30) |
| `windows` | `0.62.2` | 2025-10-06 | MIT OR Apache-2.0 | 1.82 | `kyubi-platform`, `cfg(windows)` only ([D35](architecture.md#decision-records), from Q28); `kyubi-ui` for `SetWindowDisplayAffinity` and clipboard formats | `UI` and `UI_ViewManagement` (the accent colour and the transparency setting, D1001) and `Wdk_System_SystemServices` (`RtlGetVersion`, the build that has Mica), both 2026-12-26; `Win32_Foundation`, `Win32_Security`, `Win32_Security_Authorization` and `Win32_System_Threading` (M2, 2026-11-30: the directory ACL, its reader and process creation with a handle list), beside the 129 that gpui-pre already enables; since 2026-12-23 `Win32_System_ErrorReporting` (D632), `Win32_Storage_FileSystem` (whether a drive keeps rights, D633), `Win32_System_RemoteDesktop` and `Win32_Graphics_Gdi` (the session's lock and the window that hears of it, D636); since 2026-12-25 `Win32_System_Memory` (the locked pages of keys, D639). `kyubi-ui` (M4, 2026-12-01) enables `Win32_Foundation` and `Win32_UI_WindowsAndMessaging` for `SetWindowDisplayAffinity`, both already among gpui-pre's, and (M6, 2026-12-05) `UI_Notifications` for `ToastNotificationManager::History` and `ToastNotificationHistory::ClearWithId` ([D62](architecture.md#decision-records)), also among gpui-pre-windows', so the lockfile does not change; and (M6, 2026-12-07) `Win32_System_DataExchange`, `Win32_System_Memory` and `Win32_System_Ole` for the marked secret copy (`kyubi_ui::secret_clipboard`), all three among gpui-pre-windows' own, so the lockfile does not change either; and (M6, 2026-12-12) `Win32_System_SystemInformation` (`GetComputerNameExW`) and `Win32_System_WindowsProgramming` (`GetUserNameW`) in `kyubi-platform` for the host and OS user names the device rename checks a name against, the first among gpui-pre-windows' own and the second among gpui-pre's, so the lockfile does not change; and (2026-12-19, [D111](architecture.md#decision-records)) `Win32_System_Power` and `Win32_System_LibraryLoader` (both among gpui-pre's), `Win32_NetworkManagement_IpHelper` and `Win32_Networking_WinSock` in `kyubi-platform` for the resume and connectivity-hint notifications; a feature of `windows` adds no crate, so the lockfile does not change. `NotifyNetworkConnectivityHintChange`, from Windows 10 version 2004 (build 19041), is looked up at run time, so older builds still start; and (2026-12-23, [D832](architecture.md#decision-records)) `Win32_System_Com` and `Win32_UI_Shell` in `kyubi-platform` for the taskbar button's badge | API; signatures read in the registry source on 2026-11-30, the two name calls' on 2026-12-12, and the power and network notifications' on 2026-12-19. A workspace dependency since M2 |
| `windows-registry` | `0.6.1` | 2025-10-06 | MIT OR Apache-2.0 | 1.82 | `kyubi-platform`, `cfg(windows)` only: the browsers registered under `StartMenuInternet` and the one the user chose ([D901](architecture.md#decision-records)), with no `unsafe` of kyubi's; `kyubi`, `cfg(windows)` only: the entries that say what opens a link ([D712](architecture.md#decision-records)) | defaults | API (crates.io, read 2026-12-25; source read in the registry). Already in the lockfile through `gpui_platform_windows`, so the lockfile gains no package |
| `backtrace` | `0.3.77` | 2026-10-27 | MIT OR Apache-2.0 | 1.88 | `kyubi-platform`, feature `stack` only, since 2027-01-01: the functions a thread is in, for the reports of freezes and crashes ([D1160](architecture.md#decision-records)) | default (`std`) | API (crates.io, read 2027-01-01); already in the lockfile through other crates, so the lockfile gains no package |
| `libc` | `0.2.191` | 2026-10-16 | MIT OR Apache-2.0 | 1.65 | `kyubi-platform`, `cfg(unix)` only ([D35](architecture.md#decision-records)): `gethostname`, `geteuid` and `getpwuid_r` for the host and OS user names the device rename checks a name against (M6, 2026-12-12); since 2026-12-23 `prctl`, `setrlimit` and macOS's `ptrace` (D632), and the folders' owners (D633); since 2026-12-25 `mmap`, `mlock` and `madvise` (D639) | defaults | API (crates.io, read 2026-12-12: 0.2.191 is the newest release); already in the lockfile through many crates, so adding it changed no version, only `kyubi-platform`'s list. Signatures read in the registry source on 2026-12-12 |
| `raw-window-handle` | `0.6.2` | 2024-05-17 | MIT OR Apache-2.0 OR Zlib | 1.64 | `kyubi-ui`, `cfg(windows)` only: the `HWND` behind GPUI's `HasWindowHandle for Window`, for `SetWindowDisplayAffinity` (D42) | defaults | API (crates.io, read 2026-12-01); already in the lockfile through gpui-pre (M4, 2026-12-01) |

**Opening a file in the user's text editor** (2026-12-23,
[D532](architecture.md#decision-records)) takes the feature
`Win32_UI_Shell` of `windows` in `kyubi-platform`, for
`AssocQueryStringW` and `ShellExecuteW`. GPUI enables it already, so the
lockfile does not change.

**D22's JSON Lines layer is kyubi's own** (**proposed**, with
[D22](architecture.md#decision-records)).
[privacy-and-security.md](privacy-and-security.md#logs-and-the-verified-redactor)
designs one layer that passes every string value through `kyubi-core`'s
redactor and only then serializes the record with `serde_json`, which is
already in the graph. Redaction has to happen before serialization, so
tracing-subscriber's `json` feature, whose `fmt::format::Json` formatter
would do the serializing, is not enabled. The feature would also bring
`tracing-serde` 0.2.0 (2024-11-27, MIT, MSRV 1.63; API, read
2026-11-29), which is not added either
([Rejected crates](#rejected-crates)). `kyubi logs` reads the files back
with `serde_json` and needs no further crate.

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
| `thiserror` | `2.0.21` | 2026-09-23 | MIT OR Apache-2.0 | 1.77 | library crates: `kyubi-net`, `kyubi-matrix`, `kyubi-settings`, `kyubi-ui`, `kyubi-feature-api`, `kyubi-feature-*` | default | API |
| `anyhow` | `1.0.105` | 2026-11-23 | MIT OR Apache-2.0 | 1.68 | kyubi's own code: the `kyubi` and `kyubi-tor` binaries' startup code, and tests. The vendored `gpui_tokio` also uses it, as upstream does | default | API |
| `proptest` | `1.12.0` | 2026-10-10 | MIT OR Apache-2.0 | 1.88 | dev: the shell crates that test core components, first `kyubi-ui`'s layout property test (M1, 2026-11-29) (`kyubi-settings`, `kyubi-ui`, `kyubi-matrix`, `kyubi-media`, `kyubi`, `kyubi-tor`, `kyubi-feature-polls`; [verification.md](verification.md#property-tests-in-the-shell)) | default | API |
| `proptest-state-machine` | `0.9.0` | 2026-10-10 | MIT OR Apache-2.0 | 1.88 | dev (since 2026-12-19, approved by the owner that day): `kyubi-ui`'s workspace walk, random sequences of actions, keys, pointer moves and background events judged after every step ([testing-and-automation.md](testing-and-automation.md#5-property-and-model-based-tests), family W of [bug-ledger.md](bug-ledger.md#checks-the-entries-call-for)) | default | API. Still the newest release on 2026-12-19 (crates.io), well past the publish-age cooldown; its one dependency is `proptest` 1.12.0, already locked, so the lockfile added only this package |
| `insta` | `1.49.0` | 2026-10-03 | Apache-2.0 | 1.66.0 | dev (since 2026-12-06): `kyubi-settings` (the generated scope schemas), `kyubi-ui` (`formatted_body` rendering), `kyubi-automation-proto` (the protocol schema); since 2026-12-13 `kyubi-matrix` (its pinned log-event list) and `kyubi-ui`'s golden semantic snapshots of views; planned: the keymap schema ([testing-and-automation.md](testing-and-automation.md#6-snapshot-tests)) | `json`, `yaml` (the semantic snapshots). Default `colors` kept. `redactions` stays off until a snapshot needs one: it pulls pest, whose stack guard brings `psm`, `stacker`, `object` and `pest_stack_guard`, four build scripts `deny.toml` does not admit (checked with `cargo deny check bans`, 2026-12-06) | API (rechecked 2026-11-29: `json` = `serde`; `yaml` and `redactions` exist). The lockfile added `console` 0.16.6 and `encode_unicode` 1.0.0 with it |
| `skrifa` | `0.44.0` | 2026-07-04 | MIT OR Apache-2.0 | 1.85 | dev (since 2026-12-20): `kyubi-ui`'s check that the bundled monospace face tells look-alike characters apart and gives every printable ASCII character one advance (`assets::tests`, [D123](architecture.md#decision-records)); on Windows also `kyubi`'s check of how the bundled emoji are drawn, since 2026-12-23 (`tests/faces.rs`, with `image`, D641); not only dev since 2026-12-23: on Windows `kyubi-ui` draws the taskbar badge's digits from its outlines (`taskbar/picture.rs`, D832) | defaults (`std`, `autohint_shaping`; neither adds a crate) | API (`FontRef::new`, `MetadataProvider`'s `metrics`, `charmap`, `glyph_metrics` and `outline_glyphs`, `OutlinePen`, `DrawSettings::unhinted`, read in the registry source) and licence (crates.io, read 2026-12-20). Already in the lockfile through `swash`, so adding it changed no version, only `kyubi-ui`'s list; `cargo metadata --locked` accepted it. Not the newest release (0.50.0, crates.io, read 2026-12-20), which would add a second copy for a test. Chosen over `ttf-parser`, also locked, after `cargo deny` failed the first landing on RUSTSEC-2026-0192 (unmaintained) for it as a direct dependency |
| `tiny-skia` | `0.12.0` | 2026-02-02 | BSD-3-Clause | not declared | `kyubi-ui`, since 2026-12-23: fills the picture of the taskbar's badge (`taskbar/picture.rs`, D832); on Windows alone, and in the tests everywhere | no defaults; `std`, `simd` | API (crates.io, read 2026-12-23; signatures read in the registry source). Already in the lockfile through `resvg`, so the lockfile gains no package |
| `rstest` | `0.29.0` | 2026-11-22 | MIT OR Apache-2.0 | 1.85.0 | dev: fixtures and named parameter tables (`#[case::name]`) in any shell crate's tests ([rust skill, testing](../.agents/skills/rust/references/testing.md#fixtures-with-rstest)). A `const` table with one loop is an equal alternative that needs no crate | defaults `async-timeout`, `crate-name` | API, read 2026-11-29. The rust skill's testing reference says breaking 0.x releases are frequent; the caret on `0.29` pins the minor |
| `mockall` | `0.15.0` | 2026-06-28 | MIT OR Apache-2.0 | 1.77.0 | dev, **candidate only**: only where the call expectations are themselves the assertion. Hand-written fakes behind kyubi-owned traits come first ([testing-and-automation.md](testing-and-automation.md)) | none (its one feature, `nightly`, stays off) | API, read 2026-11-29. No design names a use yet |
| `matrix-sdk`, feature `testing` | `0.21.0` | 2026-12-17 | Apache-2.0 | 1.96 | dev: `kyubi-matrix` (`MatrixMockServer`), and since 2026-12-13 `kyubi-ui` (the custom-event T0 test) | `testing` = `matrix-sdk-base/testing`, `matrix-sdk-sqlite?/testing`, `matrix-sdk-indexeddb?/testing`, `wiremock`, `matrix-sdk-test`, `strass`, `dep:regex` | API |
| `matrix-sdk-test` | `0.21.0`, through `testing` | 2026-12-17 | Apache-2.0 | 1.96 | dev: `kyubi-matrix`, and since 2026-12-13 `kyubi-ui` (the custom-event T0 test); sync-response builders, `EventFactory`, `async_test` | none | API; matrix-sdk 0.21.0 requires `^0.21.0` |
| `wiremock` | `0.6.5`, through `testing` | 2025-08-24 | MIT/Apache-2.0 | not declared | dev: the mock server under `MatrixMockServer`, re-exported as `matrix_sdk::test_utils::wiremock` for endpoints it lacks | none | API; matrix-sdk requires `^0.6.5`; since 2026-12-26 the copy in [crates/wiremock](../crates/wiremock/README.md), whose drop cannot hang a test (D337) |
| `libfuzzer-sys` | `0.4.13` | 2026-06-04 | (MIT OR Apache-2.0) AND NCSA | not declared | the `fuzz/` crate only (since 2026-12-06, pinned `=0.4.13` in `fuzz/Cargo.toml`, with `html5ever` `=0.39.0` beside it for the `formatted_body` target, since 2026-12-12 `serde`, `serde_json` and `jsonschema` as the root workspace declares them, for the `helper_stdout` and settings targets, and since 2026-12-21 `comrak` `=1.4.0` and `thiserror` for `composer_markdown`) | default | API |

Notes:

- **`testing` stays a dev feature.** In `[dependencies]` it would
  compile wiremock and the test helpers into the shipped binary. The one
  exception is the dev-only crates
  ([below](#dev-only-crates-automation-and-end-to-end-tests)):
  `kyubi-e2e-peer` is a library that `kyubi-ctl` and `kyubi-e2e` link,
  so it needs matrix-sdk, and possibly wiremock, in `[dependencies]`.
  The exception covers only `publish = false` members that no shipping
  crate depends on, and the release check proves that no shipping crate
  does
  ([testing-and-automation.md](testing-and-automation.md#gating-dev-builds-only)).
- **`fuzz/` is a third Cargo workspace.** `cargo fuzz init` creates it
  with its own `[workspace]`, outside the two in
  [Two workspaces](#two-workspaces-and-the-libsqlite3-sys-conflict).
  cargo-fuzz needs nightly, so fuzzing runs as its own Linux CI job
  (`.github/workflows/fuzz.yml`) and locally through `just fuzz`, with
  `cargo +nightly fuzz run <target>`. It also runs on Windows with MSVC
  AddressSanitizer
  ([Q94](open-questions.md#settled-by-a-test-or-prototype), answered
  2026-12-06). `fuzz/` keeps its own `Cargo.lock` and its build output
  in `fuzz/target/`, and `cargo deny` does not check it. Since
  2026-12-12 that lockfile holds every crate the root lockfile also
  holds at the root's version (written from the root's lockfile, then
  pruned by cargo), so the targets fuzz the parser versions kyubi ships.
  A version change in the root's lockfile does not reach it by itself:
  the same commit brings the crate's `fuzz/Cargo.lock` entry to the new
  version where the fuzz graph holds it. The targets are listed in
  [testing-and-automation.md](testing-and-automation.md#8-fuzzing).
  libfuzzer-sys's `NCSA` licence is allowed for it alone
  ([cargo-deny](#cargo-deny)).
- **rstest** is planned because the rust skill's testing reference names
  it for fixtures and parameter tables. No design document names a use
  yet, so its "used by" column is a proposal.

### Dev-only crates: automation and end-to-end tests

**Decided** by [D25](architecture.md#decision-records), which keeps
D19's dev-only, local-socket, redaction and egress rules and replaces
D19's MCP server with the `kyubi-ctl` shell command. The crates'
third-party dependencies below are proposals. These five kyubi crates
are root-workspace members in the
[crate map](architecture.md#crate-map), and every one of them is
**never part of a release build**. They exist so agents and scripts can
drive the running app from the shell and so end-to-end tests can run
against a throwaway local homeserver
([testing-and-automation.md](testing-and-automation.md#live-automation-of-the-running-app)).

| Crate | Kind | How it reaches a build | Third-party crates it adds |
|---|---|---|---|
| `kyubi-automation` | lib | optional dependency of `kyubi` behind the `automation` feature; `compile_error!` without `debug_assertions` | `interprocess`; `gpui-pre` with `test-support` (for `render_to_image`; `kyubi`'s `automation` feature also turns on `gpui-pre-platform/test-support`, without which the Windows backend compiles `render_to_image` out); `getrandom` 0.4.3 (the 256-bit token), `image` (PNG output, the workspace's 0.25.10) and, on Windows, `widestring` 1.2.1 (the pipe's SDDL string), all already in the lockfile (M1, 2026-11-29); `xcap` if the screenshot fallback lives here (below) |
| `kyubi-automation-proto` | lib | through `kyubi-automation` and `kyubi-ctl` only | none beyond `serde`, `serde_json` (the `do` arguments) and `schemars` |
| `kyubi-ctl` | bin, dev tool | built on its own, never with `-p kyubi` | `clap` (subcommands); `interprocess` (the client side of the local socket); `directories` 6.0.0 (the per-user fixture parent, M1); `xa11y` (the `a11y` subcommand); `xcap` if the screenshot fallback lives here (below); `serde_json` and tokio, already in the graph |
| `kyubi-e2e-peer` | lib, `publish = false` | through `kyubi-ctl` (scripted peers for its `peer` subcommand, and the live port) and `kyubi-e2e` | matrix-sdk in `[dependencies]` (the exception [above](#errors-tests-and-fuzzing)); `serde`, `serde_json` (the fixture file), `thiserror` and tokio, all already in the lockfile (M2, 2026-11-30). Since M6 (2026-12-13) also `toml_edit` (reading `e2e/scenarios/*.toml`, without its serde feature) and `getrandom` (the seeder's passwords and run IDs), both already in the lockfile, so it gains edges and no package. The fake SOCKS recorder of the leak harness (M4, 2026-12-01) is a small tokio server of its own, so `fast-socks5` is not used |
| `kyubi-e2e` | tests and the `kyubi-e2e-seed` bin (since M4 also `kyubi-net`'s `helper-override` feature, D45, and `tracing` and `tracing-subscriber` as dev-dependencies for the `tor` tier's log check; all already in the lockfile) | `cargo nextest run -p kyubi-e2e` only | `anyhow`, `clap` and `getrandom` (the seeder's errors, arguments and passwords) and tokio; matrix-sdk with `testing` as a dev-dependency (the T0 tests against `MatrixMockServer`). All already in the lockfile (M2, 2026-11-30). Since M4 (2026-12-01) also the `kyubi-leak-probe` and `kyubi-fake-tor` bins, with `kyubi-core`, `kyubi-matrix`, `kyubi-net` (its `leak-harness` feature, which only this crate enables), `secrecy`, `serde` and `serde_json` as normal dependencies, and tokio's `process` feature for the tests; no new crate. Since M6 (2026-12-04) also `kyubi-settings` as a dev-dependency, a real settings store that answers the room-scope lookups of the T1a `room_settings` test; a workspace crate, so the lockfile gains an edge and no package |

How "never in a release build" is kept, from D19's rules (kept by D25)
and
[testing-and-automation.md](testing-and-automation.md#gating-dev-builds-only):

- Release artifacts are built with `cargo build --release -p kyubi`.
  Cargo unifies features only across the packages one command selects,
  so no dev crate's features reach `kyubi`'s dependencies. The
  workspace's `default-members` lists only shipping crates.
- `kyubi-automation`'s compile guard stops any `--release --workspace`
  build.
- The release job fails if `kyubi`'s release graph contains any of the
  five crates or wiremock, or enables `gpui`'s or `gpui_platform`'s
  `test-support` or matrix-sdk's `testing`. It also searches the binary
  for a sentinel string.
- cargo-deny still checks these crates' dependencies. They are in the
  workspace graph, and a licence or advisory problem in a dev tool is
  still a problem.

`test-support` exists on both GPUI crates in 0.3.0. On `gpui` it enables
`proptest`, `wayland`, `x11` and the test-support features of
`bench_metrics` and `http_client`, among others. On `gpui_platform` it
enables the same feature on `gpui` and on the macOS, Windows and wgpu
platform crates (API, read 2026-12-21).

Third-party crates, all API, read 2026-11-29:

| Crate | Version | Released | Licence | MSRV | Used by | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `clap` | `4.6.10` | 2026-11-24 | MIT OR Apache-2.0 | 1.85 | `kyubi-ctl` (subcommands and flags). Whether `kyubi`'s own argument parsing, `--data-root` and the `config` subcommands included, uses it too is not decided | proposed: the defaults (`std`, `color`, `help`, `usage`, `error-context`, `suggestions`) and `derive`; not `env`, `cargo` or any `unstable-*` feature | API. Requires `clap_builder =4.6.10`; `derive` adds `clap_derive =4.6.9` |
| `interprocess` | `2.4.10` | 2026-11-25 | 0BSD OR Apache-2.0 | 1.75 | `kyubi-automation` (named pipe or Unix socket listener); `kyubi-ctl` (the client side, proposed) | `tokio` (= `dep:tokio`, `async`); default set empty | API; the source facts are in testing-and-automation.md. Peer credentials without `unsafe` are [Q101](open-questions.md#settled-by-a-test-or-prototype) |
| `xa11y` | `0.16.2` | 2026-11-27 | MIT | 1.88 | `kyubi-ctl` (the `a11y` subcommand, as the crate map lists it) | default `cli`, which maps to an empty list; not `test-support` or `testing` | API. Pulls `xa11y-windows`, `xa11y-linux` or `xa11y-macos` `=0.16.2` per target. Working against kyubi: on Windows, [Q88](open-questions.md#settled-by-a-test-or-prototype), answered 2026-12-03 and 2026-12-14 (it works with a minimized window when kyubi-ctl acts on the resolved `Element`, Invoke included; a split divider's RangeValue is refused, [Q314](open-questions.md#waiting-on-upstream)); on Linux, [Q89](open-questions.md#settled-by-a-test-or-prototype), open |
| `xcap` | `0.9.11` | 2026-11-28 | Apache-2.0 | not declared | screenshot fallback where `render_to_image` is unavailable or fails; owner not decided (`kyubi-automation`, inside the app, or `kyubi-ctl`, capturing the window from outside) | none by default; `wgc` (Windows Graphics Capture) only if the fallback needs it | API. Requires `image ^0.25` with `png`, which unifies with `kyubi-media`'s image, and on Windows `windows ^0.62`. On Linux it adds `pipewire`, `xcb` and `ashpd`, which link system libraries (inferred from the crate names). Published one day before this read |
| `fast-socks5` | `1.0.0` | 2026-01-20 | MIT | not declared | not used: the fake SOCKS5 recorder is a small tokio server of kyubi's own in `kyubi-e2e-peer` (M4, 2026-12-01; [testing-and-automation.md](testing-and-automation.md#11-the-network-leak-harness)) | default set empty; not `socks4` | API. Depends on `thiserror ^1`, a second major beside kyubi's 2, and on `anyhow`, `socket2 ^0.5.8` and tokio |
| `sha2` | `0.11.3` | 2026-11-30 | MIT OR Apache-2.0 | 1.88 | `kyubi-e2e`, dev-dependency: SHA-256 for the JA4 fingerprint of the ClientHello golden test. `kyubi-settings`: the digest of a theme's font files (D1006) | defaults | API (crates.io, read 2026-12-01). Already in the lockfile at 0.11.1 through `rust-embed-utils` and `ed25519-dalek`, so the lock gains no package; RustCrypto's implementation |

Notes:

- **Release ages.** clap, interprocess, xa11y and xcap were all
  published in the seven days before 2026-11-29. Under the proposed
  publish-age cooldown, the first lockfile already needs it waived
  ([rust skill, tooling](../.agents/skills/rust/references/tooling.md)),
  and the commit says so.
- **Owners in the crate map.** The crate map lists `interprocess` under
  `kyubi-automation` and `xa11y` under `kyubi-ctl`; it named
  `fast-socks5` under `kyubi-e2e-peer` until M4 wrote the recorder
  without it. It does not list `clap`, `interprocess` or `xcap` under
  `kyubi-ctl`, or `xcap` anywhere, so those uses are proposals until it
  does.
- **`sha2` is no longer only for tests.** `kyubi-matrix` depends on it
  since 2026-12-23, for the hash a sent file can be named by (D583).
- **rmcp is rejected** ([Rejected crates](#rejected-crates)): kyubi
  builds no MCP server (D25).

### Harness programs

Programs the end-to-end harness installs inside the `kyubi-harness` WSL2
distribution (or on a Linux CI runner), never on Windows and never in a
build. tuwunel's pin is in `e2e/harness/install-tuwunel.sh` and
[testing-and-automation.md](testing-and-automation.md#a-throwaway-local-homeserver).
The two below serve the `tor` and `tor-live` tiers (D44, M4, 2026-12-01)
and are installed by `e2e/harness/install-tor.sh`, which
`just e2e-setup` runs. The user allowed both on 2026-12-01. tor is
pinned per distribution: the Debian package in the harness's WSL2
distribution, and since 2026-12-13 Ubuntu's own build on CI's runners.

| Program | Pin | Released | Licence | Installed by | Use |
|---|---|---|---|---|---|
| `tor` (Debian package) | `0.4.9.15-0+deb13u1` | 2026-10-28 (trixie-security upload, from the package's `changelog.Debian`) | BSD-3-Clause | `apt-get install tor=<pin>`, with the package's units masked and `policy-rc.d` refusing every start, so no tor runs on the public network by installing it | chutney's relays and authorities; the onion-service host of both tiers |
| `tor` (Ubuntu 26.04 package, CI only) | `0.4.9.11-0ubuntu0.26.04.1` | 2026-08-26 (published to `resolute-updates`, universe; read from [Launchpad](https://launchpad.net/ubuntu/+source/tor)'s `getPublishedSources` API for `resolute` on 2026-12-13) | BSD-3-Clause | the same script on CI's `ubuntu-26.04` runners, picked by `/etc/os-release`, with the same masking; since 2026-12-13 (M6 12C), so the `e2e` job runs the `tor` tier; the M6 plan (task 12C) allowed installing it in that job | as above, in CI's `e2e` job |
| chutney | commit `d82e6a36ba961543fbf846b3673216ac24aa4b13` | 2026-11-25 | BSD-3-Clause | `git clone` of `gitlab.torproject.org/tpo/core/chutney` at that commit, `pip install` into `/opt/chutney/venv` | the private Tor network, and the arti configuration it writes for embedded clients |

### tor/: kyubi-tor and kyubi-socks

**Decided** by [D5](architecture.md#decision-records): a separate
workspace with its own `Cargo.lock`.

| Crate | Version | Released | Licence | MSRV | Used by | Features | Evidence |
|---|---|---|---|---|---|---|---|
| `arti-client` | `0.49.0` | 2026-12-01 | MIT OR Apache-2.0 | 1.92 | `kyubi-tor` only | `default-features = false`, then `tokio`, `rustls`, `compression`, `onion-service-client`, `vanguards`, `static-sqlite`, `bridge-client`, `pt-client`. Never `experimental-api` | API for the feature table; the list follows [privacy-and-security.md](privacy-and-security.md#tor) |
| `tor-dirmgr` and the other `tor-*` crates | `0.49.0`, transitive | 2026-12-01 | MIT OR Apache-2.0 | 1.92 | through `arti-client` | via arti-client features | API |
| `rustls` | `0.23.46` | 2026-10-14 | Apache-2.0 OR ISC OR MIT | 1.71 | `kyubi-tor` (installs the crypto provider at startup) | defaults: `aws_lc_rs`, `logging`, `prefer-post-quantum`, `std`, `tls12`. Not `ring` | API for the version and features. tor-rtcompat 0.49.0 requires `rustls 0.23.46` (src) |
| `tokio` | `1.54.1` | 2026-10-21 | MIT | 1.85 | `kyubi-tor` | `rt-multi-thread`, `net`, `io-util`, `io-std` (stdin and stdout, M4), `macros`, `sync`, `time`; `test-util` for the tests' paused clock | API; tor-rtcompat 0.49.0 requires `tokio 1.54.1` (src) |
| `tor-rtcompat` | `0.49.0` | 2026-12-01 | MIT OR Apache-2.0 | 1.92 | `kyubi-tor` (M4, 2026-12-01): names `PreferredRuntime`, the runtime type of the helper's `TorClient`, which arti-client does not re-export | `default-features = false`; arti-client's `tokio` and `rustls` unify into it | API; already in the lockfile through arti-client |
| `tor-proto` | `0.49.0` | 2026-12-01 | MIT OR Apache-2.0 | 1.92 | `kyubi-tor` (2027-01-01, D1351): names the handle of an open stream, through which the helper reads the circuit it uses. arti-client re-exports the stream, not this handle | `default-features = false`, `stream-ctrl`, which adds no crate | src; already in the lockfile through arti-client |
| `tor-linkspec` | `0.49.0` | 2026-12-01 | MIT OR Apache-2.0 | 1.92 | `kyubi-tor` (2027-01-01, D1351): `HasAddrs`, the addresses of a relay of a circuit | `default-features = false` | src; already in the lockfile through arti-client |
| `futures` | `0.3.34` | 2026-08-11 | MIT OR Apache-2.0 | 1.71 | `kyubi-tor` (M4): `StreamExt` over `TorClient::bootstrap_events()` | `default-features = false`, `std` | API; already in the lockfile through arti |
| `serde`, `serde_json` | `1.0.229`, `1.0.154` | as in the root workspace | MIT OR Apache-2.0 | 1.56, 1.71 | `kyubi-tor` (M4): the protocol-v1 lines, and the `configure` and test-network configuration in the builder's serde form | `serde/derive` | API; already in the lockfile through arti |
| `proptest` | `1.12.0` | 2026-10-10 | MIT OR Apache-2.0 | 1.88 | dev: `kyubi-tor`'s property tests of `kyubi-socks` (M4) | default | API; new to `tor/Cargo.lock` (2026-12-01) with its own dependencies |
| `vstd` | `=0.0.0-2026-11-22-0344` | 2026-11-22 | MIT | not declared | `kyubi-socks`; `kyubi-tor` since 2026-12-07, for its verified island | default | Must equal the root workspace's pin ([verification.md](verification.md#pins)) |
| `secrecy`, `zeroize`, `tracing`, `tracing-subscriber` | as above | | | | `kyubi-tor` | as above. The helper's subscriber writes its log lines to stderr, and kyubi wraps each line as a redacted record of its own event; stdout carries only the bootstrap protocol | [privacy-and-security.md](privacy-and-security.md#logs-and-the-verified-redactor) |

`anyhow` is no longer a dependency of `kyubi-tor` (M4, 2026-12-01): its
`main` returns an `ExitCode`, and each failure is a named log event.
`kyubi-tor`'s `test-network` feature adds no crate (D45).

What the arti-client features do, from its feature table (API, read at
0.48.0; 0.49.0 has the same):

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
- `deny.toml` denies arti-client's `native-tls`, `static-native-tls` and
  `static` features (`static` = `static-sqlite` plus
  `tor-rtcompat/static`; API, read 2026-11-29), so a dependency that
  re-enables arti's defaults fails the check
  ([cargo-deny](#cargo-deny)).

## TLS: one crypto provider

**Decided** for the root workspace by
[D23](architecture.md#decision-records), **proposed** for `tor/`. Both
workspaces use rustls with the **aws-lc-rs** provider, and nothing else
provides TLS. In the root workspace D23 fixes the result rather than the
mechanism: kyubi's HTTP and TLS behaviour is what matrix-sdk's default
feature set produces, with no cipher change of its own. The key exchange
is a setting ([D720](architecture.md#decision-records)), and
[testing-and-automation.md](testing-and-automation.md#12-what-kyubi-presents-on-the-wire)
checks the ClientHello against a golden fingerprint. `tor/` has no
D-record yet.

How the provider gets into each graph:

| Workspace | Who brings the provider | Mechanism | Evidence |
|---|---|---|---|
| root | `kyubi-net`, through its own `rustls` dependency (`aws_lc_rs`, since 2026-12-23) and reqwest's `rustls` feature | `kyubi-net` builds the `ClientConfig` with rustls's `aws_lc_rs::default_provider()` and hands it to reqwest (D720). `rustls` = `__rustls-aws-lc-rs` + platform verifier. matrix-sdk's own reqwest dependency uses `rustls-no-provider`, and matrix-sdk's default `rustls-aws-lc-rs` adds `reqwest/rustls`. matrix-sdk-ui's default turns the same feature on in matrix-sdk | API; src (matrix-sdk 0.20.0 `Cargo.toml`) |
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
   kyubi turns that off. kyubi's main graph then has exactly one
   provider, whichever of the paths above enables it.

The cost is the Windows native build: a C compiler, plus NASM or
prebuilt objects ([Windows](#windows-msvc-build-tools-and-native-code)).
A ring provider is the alternative: matrix-sdk and matrix-sdk-ui with
defaults off, reqwest with `rustls-no-provider`, and kyubi installing
ring itself. Its Windows build needs and whether matrix-sdk works that
way have not been checked, so it is not proposed.

## matrix-sdk-crypto: a patched copy

Since 2026-12-23 ([D444](architecture.md#decision-records))
`[patch.crates-io]` of the root workspace puts
[crates/matrix-sdk-crypto](../crates/matrix-sdk-crypto/README.md) in the
place of `matrix-sdk-crypto` 0.21.0: upstream's source with seven
changes, five marked "Kyubi (D444)", so that a device the user blocked
is given no room key under any setting, and since 2027-01-02 one marked
"Kyubi (D1301)", so that somebody blocked as a person stays so with the
devices they add later. The seventh, "Kyubi (D1421)" and of the same
day, makes a batch of room keys for the backup anew when it could not be
sent, so that a room left out meanwhile stays out. A bump of matrix-sdk
copies the crate again with the same seven, and the `device_block` and
`backup_rooms` tests of `kyubi-matrix` fail if one is forgotten. It goes
when an upstream release keeps all of them (upstream wait
`sdk-device-block`).

## SQLite: bundled

Both workspaces compile SQLite from source:

- root: matrix-sdk's `bundled-sqlite` = `sqlite` +
  `matrix-sdk-sqlite?/bundled`, and matrix-sdk-sqlite's `bundled` =
  `rusqlite/bundled` (API). Since 2026-12-23
  ([D630](architecture.md#decision-records)) `[patch.crates-io]` puts
  [crates/libsqlite3-sys](../crates/libsqlite3-sys/README.md) in the
  place of `libsqlite3-sys` 0.40.0: the same bindings over SQLite3
  Multiple Ciphers 2.8.0 (SQLite 3.54.1), whose C source is the
  `sqlite3mc-src` crate's, pinned to `=208.0.0`. A bump of `rusqlite` or
  matrix-sdk that moves `libsqlite3-sys` copies the bindings again;
- `tor/`: arti-client's `static-sqlite` = `tor-dirmgr/static` (API).

Windows has no system `sqlite3` library for `libsqlite3-sys` to link,
and bundling gives every platform the same SQLite version, pinned by the
lockfile. The two workspaces compile different SQLite versions, which is
fine because they are different processes. Since 2026-12-23 both hold
SQLite 3.54.1: `tor/` through `libsqlite3-sys` 0.40.0 from crates.io,
which the patch of the root workspace does not reach.

## The message bus on Linux: two copied crates

Since 2026-12-26 ([D990](architecture.md#decision-records))
`[patch.crates-io]` puts two copies in the place of releases that cannot
be given their connection to the message bus:

- [crates/ashpd](../crates/ashpd/README.md) for `ashpd` 0.13.13, GPUI's
  use of it included. A bump of GPUI that moves `ashpd` copies it again;
- [crates/zbus-secret-service-keyring-store](../crates/zbus-secret-service-keyring-store/README.md)
  for that crate's 1.0.1.

The connection is a `zbus` one, which `kyubi` opens and `kyubi-matrix`
passes on; the tests of `kyubi` ask `zbus` for `p2p` as well, to be a
bus themselves.

## Rejected crates

| Crate | Status on 2026-11-28 | Why rejected | Evidence |
|---|---|---|---|
| `gpui` (crates.io) | 0.2.2, 2025-10-22, Apache-2.0 | 13 months stale. No AccessKit, no `ListState::set_follow_mode`, no `App::set_window_appearance`. Its README's `gpui_platform` is not on crates.io. A second GPUI in the graph would also bring incompatible `App` and `Entity` types ([D2](architecture.md#decision-records)) | API; [research/gpui.md](research/gpui.md#11-the-official-gpui-crate-on-cratesio-is-stale-v) (R) |
| `gpui-unofficial`, `gpui-fast`, `gpui-ce`, `gpui-pre` | 1.30.2 (2026-11-25), and others | Any of them alongside `gpui` is a second GPUI (D137); `gpui-pre-macros` alone is allowed. `gpui-unofficial` is Option B under [Q4](open-questions.md#settled-by-a-test-or-prototype), not a co-dependency | API; [research/gpui.md](research/gpui.md) (R) |
| Zed's GPL crates (`workspace`, `ui`, `theme`, `settings`, `keymap_file`, `editor`, `markdown`, `picker`, `command_palette`, ...) as Cargo dependencies | GPL-3.0-or-later, git only | Not for their licence: [D21](architecture.md#decision-records) (2026-11-29) allows GPL-3.0-or-later code, and AGPL code such as Rivet's, with notices and a recorded origin. They are not on crates.io, they are coupled to Zed's application crates, and they need GPUI at Zed's commit rather than the `gpui-pre` snapshot ([D2](architecture.md#decision-records), [Q4](open-questions.md#settled-by-a-test-or-prototype)). Adapting their code into kyubi's crates is allowed under D21 | [research/gpui.md](research/gpui.md#13-licensing-v) (R); D21 |
| `serde_yaml` | 0.9.34+deprecated, 2024-03-25 | Deprecated and archived by its author | API |
| `serde_yml` | 0.0.13, 2026-05-27 | RUSTSEC-2025-0068 (unsound, unmaintained). Its `libyml` dependency has RUSTSEC-2025-0067. The final release is a deprecation shim | API; [research/config.md](research/config.md#3-crates-versions-from-the-cratesio-api) (R) |
| `serde_norway` | 0.9.42, 2024-12-21 | No release in 23 months. Built on `unsafe-libyaml-norway`. It also does not preserve comments, and lossless editing is what kyubi needs ([D9](architecture.md#decision-records)) | API; (R) |
| `figment` | 0.10.19, 2024-05-17 | No release in 30 months. It has no scope allow-lists, no conditional blocks and no lossless write-back. kyubi's resolver is custom and verified (D9) | API; [research/config.md](research/config.md) (R) |
| `arti-hyper` | 0.19.0, 2024-06-05, still listed | Arti stopped publishing it in Arti 1.2.5 (2024-06-27). In any case reqwest cannot take an arti stream as a connector ([D5](architecture.md#decision-records)) | API; [research/tor-privacy.md](research/tor-privacy.md#1-three-findings-that-block-the-design) (R) |
| `arti` (the binary crate) and arti-client's `experimental-api` | `arti` 2.9.0, 2026-12-01 | Since Arti 2.0.0 every `arti` crate API except `main()` is behind `experimental-api`, so `arti::run_proxy` is not a stable API. `kyubi-tor` writes its own SOCKS bridge on `arti-client` | API; (R) |
| `tor-socksproto` | 0.48.0 | Lower-level and less stable than arti-client. kyubi's SOCKS5 subset is a small verified parser in `kyubi-socks` instead | [research/tor-privacy.md](research/tor-privacy.md#22-how-the-socks-bridge-works) (R) |
| `keyring` as a direct dependency | 4.2.0, 2026-08-29 | Now a sample and compatibility wrapper. Its README directs applications to `keyring-core` plus store crates | API; [research/tor-privacy.md](research/tor-privacy.md#6-local-protection-at-rest) (R) |
| `linux-keyutils-keyring-store` for keys | 1.0.0 | Kernel keyring does not persist across reboot | (R) |
| `cargo-verus` from crates.io | 0.0.0, 2025-07-01 | Placeholder; the real binary is in the Verus release zip | (R) |
| HTTP clients other than reqwest (`ureq`, `isahc`, `surf`, `arti-ureq`) | | One network constructor ([privacy-and-security.md](privacy-and-security.md)) | design rule |
| tracing-subscriber's `json` feature, and `tracing-serde` with it | tracing-subscriber 0.3.23; tracing-serde 0.2.0, 2024-11-27 (read 2026-11-29) | D22's records are redacted before they are serialized, so kyubi's own layer serializes them with `serde_json` ([Shared crates](#shared-crates-without-an-owner-in-the-crate-map)) | API; [privacy-and-security.md](privacy-and-security.md#logs-and-the-verified-redactor) |
| `rmcp` | 3.12.0, 2026-11-26, Apache-2.0 (read 2026-11-29) | kyubi builds no MCP server ([D25](architecture.md#decision-records), 2026-11-29). Agents drive kyubi from the shell through `kyubi-ctl`, because an MCP server would need configuring in every agent harness, would cost context in every session and would be unusable from CI scripts. If a harness ever needs MCP, a thin adapter over `kyubi-ctl` can be added without changing the protocol | API; D25, [Q82](open-questions.md#for-the-user) |

## Two workspaces and the libsqlite3-sys conflict

**Decided** by [D5](architecture.md#decision-records). The repository
has two Cargo workspaces: the root (all of `crates/`) and `tor/`
(`kyubi-tor`, `kyubi-socks`). Each has its own `Cargo.lock`. One
`rust-toolchain.toml` at the root governs both.

Each brings a SQLite of its own, with each requirement as published:

```mermaid
flowchart LR
    subgraph root["root workspace"]
        msdk["matrix-sdk-sqlite 0.21.0"] --> rq43["rusqlite 0.43.0"]
        rq43 --> l40p["libsqlite3-sys 0.40, patched<br/>links sqlite3"]
    end
    subgraph tor["tor/ workspace"]
        dm["tor-dirmgr 0.49.0"] --> rq42["rusqlite 0.42.0"]
        rq42 --> l40["libsqlite3-sys 0.40<br/>links sqlite3"]
    end
```

| Edge | Requirement | Evidence |
|---|---|---|
| matrix-sdk-sqlite 0.21.0 → rusqlite | `^0.43.0`, features `limits`, `fallible_uint`, `cache` | API |
| rusqlite 0.43.0 → libsqlite3-sys | `^0.40.0` | API |
| tor-dirmgr 0.49.0 → rusqlite | `>=0.36.0, <0.43.0`, feature `time`. The newest match is 0.42.0 (2026-11-11) | API |
| rusqlite 0.42.0 → libsqlite3-sys | `^0.40.0` | API |
| libsqlite3-sys 0.40.0 manifest | `links = "sqlite3"` | src (read from the `.crate` tarball) |

Cargo allows at most one package per `links` value in a graph. Until
arti 0.48 the two requirements did not overlap (matrix-sdk 0.20's
`^0.41.1` against `<0.41.0`), so no resolution existed
([research/tor-privacy.md](research/tor-privacy.md#1-three-findings-that-block-the-design),
R). Since tor-dirmgr 0.49.0 (2026-12-01) one graph would resolve. The
workspaces stay apart all the same
([D761](architecture.md#decision-records)): the root's SQLite is patched
to encrypt matrix-sdk's databases (D630), and the helper process stays
because of arti's `exit(1)` on an obsolete consensus
([Q6](open-questions.md#waiting-on-upstream)). matrix-sdk-sqlite 0.21.0
requires rusqlite `^0.43.0`, which arti's range leaves out. One graph
resolves all the same, with two rusqlites on one libsqlite3-sys 0.40.0
(tried with `cargo generate-lockfile`, 2026-12-23).

What the two workspaces share, and how drift is prevented
(**proposed**):

| Shared item | Rule |
|---|---|
| Rust toolchain | root `rust-toolchain.toml` only; `tor/` has none ([verification.md](verification.md#pins)) |
| `vstd` | same exact pin in both; bumped in one commit (D1) |
| `tokio`, `rustls`, `tracing`, `secrecy`, `zeroize` | same versions in both lockfiles where semver allows; CI compares the two lockfiles and warns on a difference. `rustls` differs since 2026-12-23: 0.23.49 in the root, 0.23.46 in `tor/`, where a newer one changes how arti's connections to relays start ([TODO.md](../TODO.md)) |
| `cargo-deny` config | one `deny.toml` at the root, run against each workspace's manifest |

## Supply-chain policy

Compromise of kyubi's build or dependencies is out of scope for the
threat model ([privacy-and-security.md](privacy-and-security.md)). This
section reduces the chance of it. Everything here is **proposed** unless
marked.

### Acceptance rule

**Decided** ([D842](architecture.md#decision-records), the owner,
2026-12-23), as a guideline to weigh each dependency against and not as
a hard rule. The signals and classes below say where to look first. They
decide nothing alone: a crate is judged on its own merits, and a
judgement that departs from its class says why.

- **At one end, what kyubi must not write itself.** A Matrix library,
  its cryptography above all, and a UI toolkit are far too large, and a
  first version of kyubi's own would be worse than what many people use
  and read. Kyubi takes these with the unsafe and C code beneath them,
  audited or not. It prefers the audited and the widely used, and asks
  what safety it can add on top: a sandbox
  ([D841](architecture.md#decision-records)), limits and checks on what
  goes in and comes out, fewer features, fuzzing, its own review.
- **At the other end, what kyubi should write itself.** A crate that is
  small enough to be easily written over plain data, and that is little
  used, inactive or unaudited enough to be suspicious of, is likely
  better replaced by kyubi's own verified code
  ([D15](architecture.md#decision-records)). A proof covers only what
  its specification says, so a small crate that very many projects use
  may still be the better choice.
- **In between, weigh**: what the crate reads (another party's bytes,
  the network, keys), what a fault in it could do, how many people use
  and maintain it, who audited it and when, how much of it kyubi
  reaches, and what replacing it costs now and at every later update.
- **All the way down.** The same questions go to every crate that a
  dependency brings along, and to theirs. An audit of one crate says
  nothing about what lies beneath it: an audited library can still pull
  in a small crate that nobody has maintained for years. Such a crate is
  dealt with through its parent first: a feature that drops it, another
  parent, a report or a change offered upstream. Where a fault in it
  could do harm and the parent does not move, `[patch.crates-io]` can
  put kyubi's own version in its place. That is kyubi's to maintain from
  then on, so it needs a decision record with an exit condition
  ([Lockfiles and pins](#lockfiles-and-pins)).

It is asked of every locked crate of both workspaces, at each dependency
change and at the monthly `cargo update`
([Bump cadence](#bump-cadence)).

The signals, each from a named source:

| Signal | Threshold | Source |
|---|---|---|
| Maintenance | *active*: the newest non-yanked release is at most 12 months old; *quiet*: 12 to 24 months; *stale*: older than 24 months. A RustSec `unmaintained` advisory makes a crate stale whatever its dates | `pubtime` in the crates.io sparse index; RustSec |
| Size | *large*: at least 1,000,000 downloads in crates.io's last 90 days, at least 200 reverse dependencies, or a project run by an organisation (a team owner or at least three human owners) whose locked crates from the same repository hold at least 20,000 lines of Rust; *small*: none of these, under 100,000 downloads in 90 days and under 50 reverse dependencies; *medium* between. The project path is what makes matrix-sdk and arti large: their crates are downloaded less than general-purpose ones | crates.io API `recent_downloads`, `/reverse_dependencies`, `/owners`; non-blank lines of `.rs` files outside `tests/`, `benches/` and `examples/` in the locked source |
| Maintainers | at least two human owners on crates.io, or a GitHub team owner | crates.io API `/owners` |
| Audit | the locked version passes `cargo vet` at `safe-to-deploy` from the published audit sets in cargo-vet's registry (Bytecode Alliance, Embark, Google, ISRG, Mozilla, Zcash, Fermyon, Actix, Ariel OS), or a published third-party security audit of the crate is at most five years old | cargo-vet 0.10.3; the audit report |
| Unsafe and FFI | unsafe sites (`unsafe` blocks, functions, impls and traits) in the crate's own source; FFI is a `links` key, an `extern "C"` or `extern "system"` block, or C, C++ or assembly files in the package | the locked source in the cargo registry |
| Advisories | a RustSec vulnerability, `unsound` or `unmaintained` advisory on the locked version, or a yanked locked version | `cargo deny check advisories` against a fresh advisory database |

The class is the first that matches. It sorts more than a thousand
crates, so that the judging starts where it matters, and what it says to
do is the usual course:

1. **Act.** The locked version is yanked or has an advisory. Update it,
   or ignore the advisory in `deny.toml` with a reason and an expiry
   ([cargo-deny](#cargo-deny)).
2. **Accept.** Large, active and audited. Unsafe code and C beneath it
   are accepted: the crate's own audit and its users carry that risk
   better than a rewrite would.
3. **Accept, audit pending.** Large, active, at least two maintainers,
   not audited. Accepted. Before a public release, such a crate on a
   sensitive path (network, TLS, cryptography, keys, or parsing input
   another party wrote) gets kyubi's own `cargo vet certify` or an
   imported audit that covers it.
4. **Watch.** Medium or large and active or quiet, or audited and not
   stale. Accepted and recorded; read again at each bump, and a
   single-owner crate on a sensitive path gets kyubi's own audit before
   a public release, as `gpui-pre-macros` does
   ([GPUI releases: source checks](#gpui-releases-source-checks)).
5. **Review.** Everything else: a stale crate, or a small one that is
   not audited. A *direct* dependency here is a candidate for
   replacement by kyubi's own verified code when what kyubi uses of it
   passes D15's placement test and is small enough to verify (a guide,
   not a limit: under about 2,000 lines of the crate's code reach
   kyubi's calls). Otherwise it is kept, with kyubi's own
   `cargo vet certify` before a public release. A *transitive* crate
   here is dealt with through its parent: a feature that drops it,
   another parent, or a report upstream.

Three refinements of the classes:

- **Unsafe and FFI raise priority, they do not decide.** In Watch and
  Review they move a crate up the replacement list; in Accept they are
  what the audit already covers.
- **Platform bindings** (`windows`, `libc`, `objc2-*`, `wayland-*`,
  `x11rb` and the like) exist to make FFI calls, so no pure-Rust
  replacement exists. They are judged on maintenance and maintainers
  alone.
- **A replacement never lowers the bar.** It is code in `kyubi-core` (or
  a verified island, D15 and [verification.md](verification.md)), or a
  crate that itself reaches Accept. A formally verified crate from
  elsewhere is weighed like any other
  ([research/2026-12-18-verified-rust-crates.md](research/2026-12-18-verified-rust-crates.md)).

### The audit of 2026-12-18

Every locked crate of both workspaces was sorted into the classes on
2026-12-18, at `origin/master` `fd907e3ed`. That was a sorting by
numbers: the crates in Review that others bring in were not judged one
by one, and the move to the official `gpui` on 2026-12-21
([D137](architecture.md#decision-records)) came after it. The full
tables, the method and the sources are in
[research/2026-12-18-dependency-audit.md](research/2026-12-18-dependency-audit.md);
the verified crates that might replace a dependency are surveyed in
[research/2026-12-18-verified-rust-crates.md](research/2026-12-18-verified-rust-crates.md).

| Workspace | Locked | Built | Act | Accept | Accept, audit pending | Watch | Review |
|---|---:|---:|---:|---:|---:|---:|---:|
| root | 1,191 | 1,066 | 13 | 79 | 363 | 465 | 146 |
| `tor/` | 528 | 478 | 8 | 42 | 195 | 173 | 60 |

What it found:

- **Act.** `serde`, `serde_core` and `serde_derive` 1.0.229 and
  `pin-project-lite` 0.2.18 are yanked in both lockfiles. Ten transitive
  crates carry RustSec `unmaintained` advisories that `just deny` does
  not report, because cargo-deny fails on unmaintained and unsound
  advisories only for direct dependencies unless `unmaintained` and
  `unsound` are set to `"all"`: `chrono`, `instant`, `paste`,
  `rustls-pemfile`, `rustybuzz`, `ttf-parser`, `zbus_names`, `zvariant`,
  `zvariant_derive` in the root graph, `paste` and `humantime` in
  `tor/`. The two ignored vulnerabilities in `tor/` are unchanged.
- **The large ecosystems are accepted, most with audits pending.**
  matrix-sdk, ruma, arti, tokio, hyper, rustls, aws-lc-rs and the
  RustCrypto and dalek crates are "accept, audit pending": large,
  active, run by several maintainers, but no imported cargo-vet audit
  covers the locked versions, and their third-party audits are older
  than five years (rustls 2020, RustCrypto AEADs 2020, dalek 2019) or
  were not found (matrix-sdk and matrix-sdk-crypto). vodozemac is
  "accept" through Least Authority's 2022 audit.
- **cargo-vet's published audit sets cover 169 root and 94 `tor/`
  packages.** The rest would need kyubi's own audits or exemptions.
- **Seven direct dependencies are in Review**: `blurhash`, `eyeball`,
  `secrecy`, `tower-layer`, `tower-service`, `raw-window-handle` (stale)
  and `xa11y` (small, dev-only). **Watch** holds the single-owner crates
  on sensitive paths: the media parsers (`img-parts`, `kamadak-exif`,
  `nom-exif`, `lofty`, `lopdf`, `moxcms`), the keyring crates, the
  settings parsers, and `widestring`.

The replacement candidates and the audits this calls for are TODO items
([TODO.md](../TODO.md#testing-and-automation), after the Kani item).

### Lockfiles and pins

- Both `Cargo.lock` files are committed. CI builds with `--locked`.
- Exact `=` pins, because the upstream graph requires them or because
  the crate moves weekly:
  - `gpui =0.3.0`, `gpui_platform =0.3.0` and `gpui_util =0.3.0` (D137;
    gpui-component pins the same release exactly);
  - `gpui-component =1.0.0`, `gpui-base =1.0.0`;
  - `vstd =0.0.0-2026-11-22-0344` in both workspaces (**decided**, D1).
- Every other dependency uses Cargo's default caret requirement at the
  version in the tables above. For 0.x crates (`matrix-sdk 0.21`,
  `arti-client 0.49`, `ruma 0.18`), a caret already excludes the next
  minor, which is where those crates put breaking changes.
- Git dependencies are not used, and `[patch.crates-io]` has three
  entries: `libsqlite3-sys` (D630), `matrix-sdk-base` (D1095) and, for
  the tests alone, `wiremock` (D337). A patch needs a decision record
  that names the reason and the exit condition. Zed's own
  `[patch.crates-io]` entries (for example `async-task`) do not reach
  kyubi, which consumes published crates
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
`allow`. The policy follows [D21](architecture.md#decision-records)
(accepted 2026-11-29, superseding D3, answering
[Q2](open-questions.md#for-the-user)): kyubi is GPL-3.0-or-later; GPL
and AGPL code may be reused with notices and a recorded origin;
GPL-2.0-only code is never used; permissive licences are used as before.
The allow-list below was **provisional**; D27 (2026-11-29, Q111) fixed
the GNU forms, and the first lockfiles added the permissive ones
([The first lockfiles](#the-first-lockfiles)). It covers kyubi's own
licence, the licences D21 admits, and the licences found in the tables
above. The first real `Cargo.lock` will show transitive licences this
document has not seen, and each addition is reviewed against D21.

| SPDX identifier | Needed by (examples from this document) |
|---|---|
| `GPL-3.0-or-later` | kyubi's own crates, which set `license = "GPL-3.0-or-later"` through `[workspace.package]`, and dependencies under the same licence (D21). The vendored `gpui_tokio` keeps upstream's `Apache-2.0` ([gpui\_tokio](#gpui_tokio-vendored)) |
| `GPL-3.0-only`, `GPL-2.0-or-later` | D27. No crate in the first lockfiles needs either |
| `AGPL-3.0-only`, `AGPL-3.0-or-later` | D21 admits AGPL-3.0 code, such as Rivet's; D27 lists both. No crate in the first lockfiles needs either |
| `LGPL-2.1-or-later`, `LGPL-2.1-only`, `LGPL-3.0-or-later`, `LGPL-3.0-only` | D27. `r-efi` is `MIT OR Apache-2.0 OR LGPL-2.1-or-later` and passes through MIT |
| `Unlicense` | `async_executors` in `tor/` (D27) |
| `Apache-2.0`, `MIT` | most crates |
| `ISC` | `aws-lc-rs` (`ISC AND (Apache-2.0 OR ISC)`), `aws-lc-sys` |
| `BSD-3-Clause` | `aws-lc-sys`, whose expression is `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)` (API). Its OR groups are satisfied by `Apache-2.0` or `ISC` |
| `BSD-2-Clause` | `kamadak-exif` and its dependency `mutate_once` ([kyubi-media](#kyubi-media-attachments)) |
| `MPL-2.0` | `eyeball`, `eyeball-im` |
| `CC0-1.0` | `notify` |

Other identifiers are added only when the first lockfile shows a crate
that needs them, each with the crate named in a comment. One is already
expected on a condition: `CDLA-Permissive-2.0` for `webpki-roots` or
`webpki-root-certs` if Q76 picks them ([kyubi-net](#kyubi-net-http)),
added as a `[[licenses.exceptions]]` entry for that crate.

**GNU identifiers are matched exactly.** Since cargo-deny 0.18.4, GPL,
AGPL, LGPL and GFDL identifiers are "treated pedantically": allowing
`GPL-3.0-or-later` does not allow `GPL-3.0-only`, and a crate that
declares the deprecated `GPL-2.0` matches only that string
([licences configuration](https://embarkstudios.github.io/cargo-deny/checks/licenses/cfg.html),
"Note on GNU licenses", read 2026-11-29). So each admitted form is
listed, and the forms D21 excludes need no deny rule:

- `GPL-2.0-only` and the deprecated `GPL-2.0` are never listed, so a
  crate under either fails the check. This is D21's GPL-2.0-only rule
  enforced at the dependency level.
- `GPL-2.0-or-later`, `GPL-3.0-only`, `AGPL-3.0-only` and the LGPL forms
  are listed, by D27. The deprecated `GPL-3.0`, `AGPL-3.0`, `LGPL-2.1`
  and `LGPL-3.0` are admitted by D27 and added when a crate declares
  one.
- The licence check reads a crate's manifest and licence files, not what
  it links. A C library that a `-sys` crate links, such as libheif would
  have been, is reviewed by hand.

**kyubi's own crates are checked, not ignored.** The rust skill proposed
`[licenses] private = { ignore = true }` while Q2 left kyubi's `license`
field unset. With D21 every member except the vendored `gpui_tokio`
(Apache-2.0, as upstream) declares `GPL-3.0-or-later`, which is on the
allow-list, so the check covers kyubi's crates like any other
(**proposed**; the skill's proposal is superseded). That a member which
loses the field is then reported is inferred, not checked against
0.22.2.

`NCSA` is not on the allow-list. libfuzzer-sys needs it, and only the
`fuzz/` workspace uses libfuzzer-sys, so that workspace's check allows
it for libfuzzer-sys alone through a `[[licenses.exceptions]]` entry.

nom-exif declares its licence by file only, so it gets a
`[[licenses.clarify]]` entry ([kyubi-media](#kyubi-media-attachments)).

**OpenSSL licence text.** tor-rtcompat 0.49.0's manifest still marks its
`rustls` feature non-additive because the TLS stack once carried code
under the old OpenSSL licence, which is GPL-incompatible. Its source
says aws-lc was relicensed in March 2026 (src). The `aws-lc-sys`
expression above contains no OpenSSL identifier (API). Kyubi is
GPL-3.0-or-later (D21), so neither `OpenSSL` nor `SSLeay` goes on the
allow-list: a crate in either graph that declares one fails the check.

**Bans (`[bans]`).**

- `deny`: `gpui` (crates.io), `gpui-unofficial`, `gpui-fast`, `gpui-ce`
  (one GPUI); `serde_yaml`, `serde_yml`, `libyml`; `arti-hyper`;
  `keyring`; `ureq`, `isahc`, `surf`, `arti-ureq` (HTTP clients other
  than reqwest, [privacy-and-security.md](privacy-and-security.md));
  `native-tls` (one TLS stack). `tor/` has no HTTP client at all, which
  the `cargo tree -i reqwest` audit below checks.

- `multiple-versions = "warn"`. The skip list, with a reason for each
  entry, is built from the first lockfile. Two duplicates are already
  known from the published requirements: `notify` 8.x (gpui-component)
  beside 9.0.0 (kyubi), and `syn` 2.x beside 3.x. A real graph of this
  size will have more.

- `[[bans.features]]` turns a stray default into a failed check instead
  of a silent pass. Each entry takes `crate`, `deny` and a `reason`
  (bans configuration page, read 2026-11-29):

  | Crate | Denied features | Why |
  |---|---|---|
  | `reqwest` | `system-proxy`, `default-tls`, and every native-tls feature: `native-tls`, `native-tls-no-alpn`, `native-tls-vendored`, `native-tls-vendored-no-alpn` | the OS proxy ([D20](architecture.md#decision-records)); a second TLS stack. All four native-tls features enable `__native-tls` in reqwest 0.13.5 (API, read 2026-11-29) |
  | `jsonschema` | `resolve-http`, `resolve-file` | a `$ref` must not reach the network or the filesystem |
  | `arti-client` (in `tor/`) | `native-tls`, `static-native-tls`, `static` | rustls is the one TLS stack ([tor/](#tor-kyubi-tor-and-kyubi-socks)) |

  The native-tls entry is the rust skill's proposal, written into the
  design here (**proposed**). The crate `native-tls` itself is also on
  the `deny` list above, in both workspaces, so a path that does not go
  through these features fails too.

- `[bans.std-replacements]` with `scope = "workspace"` (**proposed**,
  from the rust skill). cargo-deny 0.20.0 (2026-07-09) added it to flag
  crates.io crates that std or core has partly or fully replaced
  ([CHANGELOG at 0.22.2](https://github.com/EmbarkStudios/cargo-deny/blob/0.22.2/CHANGELOG.md),
  read 2026-11-29). Without the table the check is skipped entirely.
  `workspace` limits it to crates that kyubi's own members depend on,
  which kyubi can change. `level` defaults to `deny`. By default a hit
  needs a `rust-version` at or above the version that stabilized the
  replacement, and every kyubi member declares `rust-version = "1.100"`
  ([Rust](#rust)). The entry is the machine check for the skill's "std
  first" rule.

- `[bans.build]` lists every crate allowed to run a build script (134,
  from the first lockfiles) and sets `executables = "deny"`
  ([Q57](open-questions.md#settled-by-a-test-or-prototype), answered
  2026-11-29). A dependency change that adds a build script fails
  `just deny` until the crate is reviewed and added.

**Advisories (`[advisories]`).** The RustSec database, checked on every
CI run and daily on the default branch. A vulnerability fails the check.
An entry in `ignore` needs a reason and an expiry date, which the
documented `ignore` table format supports.

cargo-deny 0.22.2 skips a crate without a source
(`src/advisories/helpers/db.rs`, read 2026-12-23), which is what
`[patch.crates-io]` makes of the vendored `libsqlite3-sys`,
`matrix-sdk-crypto` and `matrix-sdk-base`. So since 2026-12-23
`just deny` also runs `scripts/patched-advisories.py`, which asks
osv.dev, where the RustSec database is carried, about each of them by
name and version.

**Sources (`[sources]`).** crates.io only. `unknown-git = "deny"` and
`unknown-registry = "deny"`. A Zed git dependency (option B of
[Q4](open-questions.md#settled-by-a-test-or-prototype)) would be an
explicit `allow-git` entry added with that decision.

### The first lockfiles

Recorded on 2026-11-29 from the M0 workspace commit.

- **Size.** The root `Cargo.lock` holds 1,200 packages and
  `tor/Cargo.lock` 519.
- **The publish-age cooldown.** `.cargo/config.toml` sets
  `global-min-publish-age = "7 days"`. Cargo 1.100 accepts only `allow`
  or `deny` for `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE`, and `allow`
  takes the newest version of *every* package, one of them published 7
  minutes earlier. So each lockfile was made in two steps:
  `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo generate-lockfile`,
  then, under the default `deny`, `cargo update -p <name>@<version>` for
  each package younger than seven days. That moved 35 root and 21 `tor/`
  packages back to an older release. The ones left (55 in the root, 1 in
  `tor/`) are those the pins require: `gpui-pre*`, gpui-component and
  gpui-base, the matrix-sdk family, jsonschema, toml_edit, clap,
  interprocess, xa11y, zip, anyhow, and a few they pull. One package is
  newer than the cooldown on purpose: `curve25519-dalek` 5.1.0 (11 hours
  old), in both lockfiles, because it fixes RUSTSEC-2026-0620, published
  the same day. It was set with
  `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update -p curve25519-dalek --precise 5.1.0`,
  the procedure for a security fix. `toml_edit` 0.25.22 (2 days old on
  2026-12-19) followed the same procedure in the root and `fuzz/`
  lockfiles, because 0.25.21 panics on a malformed settings file.
- **Duplicates.** The root graph has about 110 crates in two or more
  versions, nearly all from upstream requirements (the `windows-*`
  family, `syn` 2 and 3, `notify` 8 and 9, `thiserror` 1 and 2, `rand`,
  `getrandom`, `hashbrown` and more). `multiple-versions` stays `warn`
  and `just deny` prints errors only; `just deny-dups` lists them. The
  skip list with a reason per entry is still to be written
  ([TODO.md](../TODO.md#workspace)).
- **Build scripts.** 134 crates across both graphs run a build script.
  They are `deny.toml`'s `allow-build-scripts` list (Q57). Since
  2026-12-21 `unicode_names2` is among them (D130): its build script,
  read, generates its name tables from the Unicode data it ships.
- **Licences outside the provisional table.** `CDLA-Permissive-2.0`
  (`webpki-root-certs`, through rustls-platform-verifier), allowed for
  that crate alone; `Unicode-DFS-2016` (`unicode_names2`, D130), allowed
  for that crate alone; `Unlicense` (`async_executors` in `tor/`);
  `0BSD`, `BSL-1.0`, `MIT-0`, `Unicode-3.0` and `Zlib`, each named in a
  `deny.toml` comment. `nom-exif` gets its `[[licenses.clarify]]` entry,
  with the LICENSE file's CRC-32 `0x96600c02`. `self_cell` is
  `Apache-2.0 OR GPL-2.0-only` and passes through Apache-2.0.
- **Advisories in `tor/`.** RUSTSEC-2023-0071 (`rsa` 0.9.10, through
  arti) is ignored with a reason and an expiry date in `deny.toml`.
  RUSTSEC-2026-0459 (`libsqlite3-sys` 0.38.2) was too, until arti 0.49
  (2026-12-23) allowed the fixed version. The root graph has none.
- **wasm-only crates.** gpui-kit-assets 0.11.0, under gpui-component,
  depended on `gpui-pre-reqwest` 0.12.15 (an HTTP client, with rustls on
  ring) only for `cfg(target_family = "wasm")`. gpui-kit-assets 1.0.0
  depends on `gpui` alone, so since D137 (2026-12-21) the lockfile holds
  no second HTTP client.

### GPUI releases: source checks

**Proposed.** Since D137 (2026-12-21) GPUI comes from Zed's own
crates.io releases. `gpui` 0.3.0 was published through trusted
publishing; its platform and renderer crates were uploaded by hand by a
Zed team member, and every one carries `.cargo_vcs_info.json` naming the
`zed-industries/gpui` commit (`531fd5d` for 0.3.0). Before a public
release, and at each bump:

1. Read the commit from `.cargo_vcs_info.json` in each `gpui*` tarball
   (`cargo vet inspect`, or the registry source,
   [How to check a version claim](#how-to-check-a-version-claim)).
2. Diff each crate's `src/` against `crates/<name>/src/` of
   `zed-industries/gpui` at that commit. Expected differences are the
   normalised `Cargo.toml` alone.
3. Record the result with `cargo vet certify`, with notes naming the
   commit. Later bumps use `cargo vet diff` between releases.

`gpui-pre-macros`, the one `gpui-pre` crate left (D137), is one person's
upload without trusted publishing, and its macros carry gpui-kit's added
path-rewriting module (`gpui_pre_facade_paths.rs`). It gets kyubi's own
audit before a public release. The vendored `gpui_tokio` must equal
Zed's file at the commit that published the release, apart from the
licence header.

The `gpui-pre` snapshots kyubi used until 2026-12-21 were checked the
same way against the Zed commit each crate's description named; that
line has had no release since 0.3.16 (2026-12-07).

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
[Q52](open-questions.md#settled-by-a-test-or-prototype). They were run
by hand on 2026-11-29 for the Windows, Linux and macOS targets and every
expected answer held; Q52 records what `--target all` adds (wasm-only
ring and `gpui-pre-reqwest`). They are not yet a `just` recipe or a CI
job.

| Check | Command | Expected |
|---|---|---|
| No system proxy code | `cargo tree -e features -i reqwest` | no `system-proxy` feature node |
| One TLS provider | `cargo tree -i aws-lc-sys`, `cargo tree -i ring` | aws-lc-sys present; ring absent, or present only through a path listed in `deny.toml` with a reason |
| No native-tls | `cargo tree -i native-tls`, in both workspaces | not found |
| rustls new enough for its default to start with X25519MLKEM768 ([D720](architecture.md#decision-records)) | `cargo tree -i rustls`, root workspace | one rustls, 0.23.49 or later. Up to 0.23.47 the feature `prefer-post-quantum` decided the order, and this row asked that nothing turn it on. The golden ClientHello test ([testing-and-automation.md](testing-and-automation.md#12-what-kyubi-presents-on-the-wire)) checks the result |
| One moxcms | `cargo tree -i moxcms` | one version, the 0.8.x line image requires |
| No HTTP client in `tor/` | `cargo tree -i reqwest` in `tor/` | not found |
| One GPUI | `cargo tree -i gpui`; `cargo tree -i gpui-pre` | one `gpui`, 0.3.0; no `gpui-pre` (`gpui-pre-macros` alone is expected) |
| No jsonschema resolvers | `cargo tree -e features -i jsonschema` | no `resolve-http`, `resolve-file` |
| Duplicates | `cargo tree -d` | only the duplicates `deny.toml`'s skip list names; a new one is reviewed, then added or removed |

### Bump cadence

| Dependency | Upstream cadence (observed) | kyubi policy |
|---|---|---|
| matrix-sdk family (and ruma with it) | A breaking minor every one to five months, about every three on average: 0.16.0 2025-12-04, 0.17.0 2026-05-08, 0.18.0 2026-06-02, 0.19.0 2026-09-16, 0.20.0 2026-11-25, 0.21.0 2026-12-17 (API) | Bump within a few weeks of each release, in one PR that moves every matrix-sdk crate, ruma and the ruma features together. Read the CHANGELOGs. Re-run the integration tests ([accounts-and-crypto.md](accounts-and-crypto.md)) and re-check the facts other documents cite at the old tag |
| arti-client and `tor-*` | Monthly: 0.45.0 2026-08-03, 0.46.0 2026-09-02, 0.47.0 2026-10-01, 0.48.0 2026-11-04, 0.49.0 2026-12-01 (API). Releases carry RUSTSEC fixes, and an obsolete arti can stop working | Bump `tor/` every release, promptly. A security fix triggers a kyubi release, because users run the `kyubi-tor` binary kyubi ships |
| gpui | One release of the new line so far: 0.3.0 2026-12-09 (API); before it, `gpui-pre` snapshots weekly until 0.3.16 2026-12-07 | Never on its own. Only when gpui-component publishes a release that pins a new one, with gpui-component, gpui-base, every `gpui*` crate and the vendored `gpui_tokio` checked in one commit, after the source check above |
| gpui-component, gpui-base | Weekly: 0.8.0 2026-10-19 to 0.13.0 2026-12-07, then 1.0.0 2026-12-14 and 1.1.0 2026-12-21 (API) | Monthly at most unless a fix is needed. Each bump includes the GPUI bump it implies |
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
- **Kani on Windows.** The `kani-0.68.0` release has no Windows bundle
  and the install guide lists none; Kani runs on Linux CI only (D105).
- **Windows resource compiler.** That `windows-manifest`
  (`embed-resource`) needs the Windows SDK's resource compiler is
  inferred.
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
- **`kyubi-media` with defaults off.** That `image` with `jpeg`, `png`,
  `gif` and `webp`, `lopdf` with no features, and `zip` with no features
  are enough for the attachment pipeline is inferred, since no pipeline
  code exists. The first build showed one thing the feature list cannot
  control: `gpui-pre` and `gpui-pre-windows` enable `image`'s `exr`,
  `tiff`, `dds`, `hdr`, `bmp`, `ico`, `pnm`, `qoi`, `tga`, `ff` and
  `rayon` features, so feature unification gives `kyubi-media` those
  decoders too (2026-11-29, `cargo tree -e features -i image`). The
  pipeline must name the format it decodes rather than let `image` guess
  ([TODO.md](../TODO.md#workspace)).
- **nom-exif's licence in cargo-deny.** The `LICENSE` file is the MIT
  text, read in the 3.8.0 tarball. The `[[licenses.clarify]]` entry pins
  its CRC-32, `0x96600c02`, computed 2026-11-29.
- **OS revocation fetches outside the proxy.** The flags and comments
  are read in rustls-platform-verifier 0.7.1's source. That Windows and
  macOS then fetch CRL, OCSP or AIA URLs outside the account's proxy is
  inferred, and a test settles it
  ([Q76](open-questions.md#settled-by-a-test-or-prototype)).
- **xcap on Linux** links system libraries through `pipewire` and `xcb`.
  Inferred from the crate names, not built.
- **Dev-crate owners.** Which crate declares `xcap`, and whether
  `kyubi-ctl` declares `clap` and `interprocess`, is a proposal; the
  crate map does not list them there. It lists `xa11y` under `kyubi-ctl`
  and no longer lists `fast-socks5` (M4, 2026-12-01).
- **The licence allow-list** covers only the crates named here, not the
  full transitive graph.
- **Feature lists for tokio and tracing-subscriber** (`macros`,
  `env-filter`, `net` and the rest) are the expected needs, not checked
  against code that doesn't exist yet.
