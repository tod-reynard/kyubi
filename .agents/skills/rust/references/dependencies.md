# Dependencies

Every planned dependency, with version and date, is recorded in
[docs/dependencies.md](../../../../docs/dependencies.md). This file is
the procedure for changing that list. Status: **proposed**, except where
a D-record is named. Config blocks are unchecked sketches.

## Contents

- [Before adding a crate](#before-adding-a-crate)
- [Declaring it](#declaring-it)
- [Pinning policy](#pinning-policy)
- [Features](#features)
- [The lockfiles](#the-lockfiles)
- [Reading the locked source](#reading-the-locked-source)
- [deny.toml](#denytoml)
- [Two workspaces](#two-workspaces)
- [Vendoring](#vendoring)
- [Upgrading the fast movers](#upgrading-the-fast-movers)

## Before adding a crate

Answer each from a primary source, and write the answers in the commit
body and in docs/dependencies.md:

| Check | Source | Bar |
|---|---|---|
| Needed at all? | The standard library, crates already in `Cargo.lock` | A crate already in the graph beats a new one; `cargo tree -i <name>` shows whether it is |
| Licence | `license` in `https://crates.io/api/v1/crates/<name>/<version>` | Permissive or MPL-2.0. Never GPL or AGPL (D3). The final allowlist waits on kyubi's own licence (Q2) |
| MSRV | `rust_version` in the same response | At or below 1.100.0 (D1). Absent means unknown, not "any" |
| Maintenance | Release dates in `/versions`, the repository | A last release years ago is a finding to state, not an automatic no: secrecy 0.10.3 dates from 2024-10-09 and is still the plan |
| Publisher | `published_by`, `trustpub_data` in the version record | Note a single publisher without trusted publishing, as D2 does for `gpui-pre` |
| Build script and native code | `build.rs` and `links` in the locked source | Read the build script. A second crate with the same `links` value refuses to resolve: that is why `kyubi-tor` is a separate workspace (D5) |
| Network and file access | The crate's features and source | Nothing reaches the network except through `kyubi-net` ([security.md](security.md)) |
| Unsafe | `grep -rn unsafe` over the locked source | Note how much and where; [security.md](security.md#reviewing-unsafe) |

Query the crates.io API with a generic User-Agent header; its access
policy requires one.

## Declaring it

- Declare every external crate once in the root
  `[workspace.dependencies]`, and in members as
  `name = { workspace = true }`, adding member-specific features there.
  cargo-deny's `[bans.workspace-dependencies]` `duplicates` check denies
  a member that declares the same crate itself, by default
  ([cargo-deny bans](https://embarkstudios.github.io/cargo-deny/checks/bans/cfg.html)).
- `[dev-dependencies]` for test-only crates and features: proptest,
  insta, matrix-sdk's `testing` feature. Never in `[dependencies]`.
- `kyubi-core` and `kyubi-socks` depend on `vstd` alone, at the exact
  pin the Verus release names
  ([verification.md, pins](../../../../docs/verification.md#pins)).
  Adding anything else there is a design change, not a dependency
  change.

## Pinning policy

The policy is recorded in
[docs/dependencies.md, lockfiles and pins](../../../../docs/dependencies.md#lockfiles-and-pins)
(**proposed** there, except `vstd`). In short:

- **Exact `=` pins** only where the upstream graph requires lockstep or
  the crate moves weekly:
  `gpui = { package = "gpui-pre", version = "=0.3.14" }` and
  `gpui-pre-platform`, the snapshot `gpui-component` 0.11 pins (D2);
  `gpui-component` and `gpui-base` `=0.11.0`; `vstd` in both workspaces
  (D1, decided).
- **Caret requirements plus the committed lockfile** for everything
  else. For 0.x crates (matrix-sdk 0.20, arti-client 0.48, ruma 0.18) a
  caret already excludes the next minor, which is where they put
  breaking changes.
- No `[patch.crates-io]` and no git dependencies without a decision
  record naming the reason and the exit condition.
- Every crate sets `rust-version = "1.100"` through
  `[workspace.package]`, so a wrong toolchain fails with an MSRV error
  before dependencies compile.

## Features

Cargo unifies features across every crate that depends on a package in
one workspace. A feature turned on anywhere is on everywhere.

- Write `default-features = false` and list the features you use, for
  any crate whose defaults reach the network or the filesystem.
  jsonschema 0.63.2's defaults include `resolve-http` and
  `resolve-file`, so a settings file's `$ref` could fetch a URL
  ([research/config.md](../../../../docs/research/config.md)).
- Features that must never be on in the root workspace: reqwest
  `cookies` and `hickory-dns`
  ([privacy-and-security.md, pitfalls](../../../../docs/privacy-and-security.md#pitfalls-checklist)).
  docs/dependencies.md also bans reqwest's `system-proxy` and
  `default-tls` through `[[bans.features]]`, so a transitive enable
  fails the check.
- reqwest's `socks` feature is enabled by `kyubi-net`, which builds
  every client. matrix-sdk's own `socks` feature only forwards to
  `reqwest/socks`
  ([research/matrix-sdk.md](../../../../docs/research/matrix-sdk.md)).
- Before adding or removing a feature, run
  `cargo tree -e features -i <crate>` and read who enables what. CI runs
  a fixed set of these audits
  ([docs/dependencies.md, feature-unification audits](../../../../docs/dependencies.md#feature-unification-audits)).

## The lockfiles

- Both `Cargo.lock` files are committed: the root one and
  `tor/Cargo.lock`. Kyubi ships binaries.
- A dependency change is one commit with the manifest, the lockfile and
  the line in docs/dependencies.md. A `Cargo.lock` change with no
  manifest change says why (`cargo update -p <name> --precise <version>`
  for an advisory, for example).
- Never run a bare `cargo update` as part of another change. It moves
  every crate in the graph at once, and the diff becomes unreviewable.
- CI builds with `--locked`, so a stale lockfile fails instead of being
  rewritten.

## Reading the locked source

The locked source is the referee for what an API does
([documentation.md](documentation.md)).

- `cargo metadata --format-version 1` lists every package with its
  `manifest_path`; that is the reliable way to find the directory. By
  default it is
  `$CARGO_HOME/registry/src/index.crates.io-<hash>/<name>-<version>/`,
  and `CARGO_HOME` defaults to `.cargo` in the user's home directory.
- `cargo tree -i <name>` shows why a crate is in the graph;
  `cargo tree -d` shows duplicate versions; `cargo tree -e features`
  shows feature edges.
- Read the version in the lockfile, not the newest release. docs.rs
  pages take the version in the URL:
  `https://docs.rs/<name>/<version>/`.

## deny.toml

`cargo deny check` runs four checks: advisories, bans, licences,
sources. cargo-deny 0.22.2 (2026-11-27, MSRV 1.95). Its advisories check
reads the RustSec database, the same one cargo-audit reads, so kyubi
does not run cargo-audit separately.

The contents are designed in
[docs/dependencies.md, cargo-deny](../../../../docs/dependencies.md#cargo-deny):
one `deny.toml` at the root, run against each workspace's manifest; a
provisional licence allowlist (MPL-2.0 is already needed by `eyeball`
and `eyeball-im`; GPL, AGPL and LGPL never while D3 stands, with the
final list after Q2); bans on every GPUI but `gpui-pre`, on HTTP clients
other than reqwest, and on the feature defaults that reach the network
(`[[bans.features]]` for reqwest and jsonschema); crates.io as the only
source. Edit that design and the file together; do not grow a second
list here.

Mechanics worth knowing, checked against the cargo-deny book on
2026-11-28 (the book is not versioned):

- The `[advisories] version` field is obsolete; the old `vulnerability`,
  `unsound`, `notice` and `severity-threshold` keys are now errors. An
  `ignore` entry takes `id`, `reason` and `expiry`.
- Licences not in `allow` are denied. `[[licenses.exceptions]]` allows a
  licence for one named crate only, which is the right shape for an odd
  licence that one dependency needs.
- The licence check skips `[dev-dependencies]` by default
  (`include-dev`).
- The book's `[[bans.features]]` example names the crate with `name`,
  while `deny` entries use `crate`; confirm both on the first
  `cargo deny check`.
- The fuzz crate (`fuzz/`) is its own workspace and adds libfuzzer-sys,
  licensed `(MIT OR Apache-2.0) AND NCSA`. Allow NCSA for that crate
  alone, through an exception.
- A vendored path dependency such as `gpui_tokio` is checked by reading
  its notice; review it as code, not as a registry crate.

## Two workspaces

`tor/` is a separate Cargo workspace because arti-client 0.48 and
matrix-sdk 0.20 link incompatible `libsqlite3-sys` versions, both with
`links = "sqlite3"` (D5).

- Never add matrix-sdk, matrix-sdk-sqlite or anything that pulls
  `rusqlite` 0.41 into `tor/`, and never add arti or `tor-*` crates to
  the root. `cargo tree -i libsqlite3-sys` in each workspace shows one
  version.
- Every dependency command runs in the workspace it is about;
  `cargo tree` from the root does not show `tor/`.
- Q6 tracks when arti's widened `rusqlite` range is released. D5 keeps
  the helper process anyway.

## Vendoring

- Only Apache-2.0 or MIT code, with its licence notice copied beside it
  (D3). `gpui_tokio` from Zed is the planned case. Take it from Zed at
  the commit the pinned `gpui-pre` snapshot names, not from `main` and
  not from a GPL repository that also vendored it
  ([docs/dependencies.md](../../../../docs/dependencies.md#gpui_tokio-vendored);
  [research/gpui.md](../../../../docs/research/gpui.md#8-async-executors-tokio-v)).
- Record the upstream commit the copy came from in a comment at the top
  of the vendored crate's manifest and in docs/dependencies.md.
- A vendored crate gets kyubi's lints and tests, and any local change is
  listed in its README.

## Upgrading the fast movers

The cadence and policy per family are in
[docs/dependencies.md, bump cadence](../../../../docs/dependencies.md#bump-cadence).
The rules an agent most often breaks:

- `gpui-pre` never moves on its own: only when `gpui-component` pins a
  new snapshot, with every `gpui-pre*` crate, `gpui-component`,
  `gpui-base` and the re-vendored `gpui_tokio` in one commit, after the
  snapshot check (D2).
- The matrix-sdk crates, ruma and ruma's features move together, in one
  commit, with every CHANGELOG read.
- The Verus binary, `vstd` and `rust-toolchain.toml` move together (D1);
  the `verus` skill.
- arti moves in `tor/` only, promptly: an obsolete arti can `exit(1)` on
  a new consensus.

After an upgrade, rerun every check in both workspaces, and reread the
gotchas in SKILL.md that name a version.
