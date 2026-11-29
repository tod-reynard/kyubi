# Dependencies: adding, upgrading, looking things up

Every planned dependency, with version, date, licence, MSRV and
features, is recorded in
[docs/dependencies.md](../../../../docs/dependencies.md), which is the
design; this file is the procedure for changing it and for checking what
a dependency actually does. **Proposed** unless a D-record is named.

## Contents

- [Before adding a crate](#before-adding-a-crate)
- [Declaring it](#declaring-it)
- [Pinning](#pinning)
- [Features unify across the graph](#features-unify-across-the-graph)
- [Lockfiles](#lockfiles)
- [Looking things up](#looking-things-up)
- [Checking an API exists](#checking-an-api-exists)
- [deny.toml](#denytoml)
- [Two workspaces](#two-workspaces)
- [Vendoring](#vendoring)
- [Upgrading](#upgrading)
- [API churn](#api-churn)

## Before adding a crate

Answer each from a primary source, and write the answers in the commit
body and in docs/dependencies.md:

| Check | Source | Bar |
|---|---|---|
| Needed at all? | std ([modern-rust.md](modern-rust.md#crates-std-replaced)); crates already in `Cargo.lock` (`cargo tree -i <name>`) | A crate already in the graph beats a new one; std beats both |
| Version and date | `https://crates.io/api/v1/crates/<name>` (`max_stable_version`, `versions[].created_at`) | The newest stable release, matching matrix-sdk's major where it has one ([libraries.md](libraries.md)) |
| Licence | `versions[].license` | On the provisional allow-list in [docs/dependencies.md](../../../../docs/dependencies.md#cargo-deny), which follows D21 (kyubi is GPL-3.0-or-later): permissive, MPL-2.0, `GPL-3.0-or-later`, AGPL-3.0, and LGPL-2.1/3.0-or-later only when named; never GPL-2.0-only. GNU identifiers match exactly, so `GPL-2.0-or-later` or `GPL-3.0-only` is a review, not a pass |
| MSRV | `versions[].rust_version` | At or below 1.100. Absent means unknown, not "any" |
| Advisories | RustSec (`cargo deny check advisories`, or the advisory-db repository) | No open advisory; unmaintained is a finding to state |
| Maintenance | Release history, repository activity | A last release years ago is a finding to state, not an automatic no |
| Publisher | `published_by`, `trustpub_data` in the version record | Note a single publisher without trusted publishing, as D2 does for `gpui-pre` |
| Build script, native code | `build.rs` and `links` in the source | Read the build script. Two crates with the same `links` value cannot resolve: the reason `tor/` is separate (D5) |
| Network and files | Features and source | Nothing reaches the network except through `kyubi-net` |
| Unsafe | `rg -n unsafe` over the source | Note how much and where |

Send a generic User-Agent header to the crates.io API; its access policy
requires one, and it must not identify the user.

## Declaring it

- Declare every external crate once in the root
  `[workspace.dependencies]`; members write
  `name = { workspace = true }` and add features there. cargo-deny's
  `[bans.workspace-dependencies]` `duplicates` check (default `deny`)
  fails a declaration without `workspace = true` only when another
  member also depends on that crate. A crate one member declares by
  itself passes, so review enforces that case; `unused` (default `deny`)
  catches only stale `[workspace.dependencies]` entries.
- `[dev-dependencies]` for test-only crates and features (proptest,
  insta, matrix-sdk's `testing`, tokio's `test-util`). Never in
  `[dependencies]`.
- `kyubi-core` and `kyubi-socks` depend on `vstd` alone, at the exact
  pin the Verus release names
  ([verification.md](../../../../docs/verification.md#pins)). Anything
  else there is a design change.
- `rust-version = "1.100"` through `[workspace.package]`, so resolver 3
  prefers compatible versions and a wrong toolchain fails early.

## Pinning

From
[docs/dependencies.md](../../../../docs/dependencies.md#lockfiles-and-pins):

- **Exact `=` pins** only where the upstream graph requires lockstep or
  the crate moves weekly:
  `gpui = { package = "gpui-pre", version = "=0.3.14" }` and
  `gpui-pre-platform`, the snapshot gpui-component 0.11 pins (D2);
  `gpui-component` and `gpui-base` `=0.11.0`; `vstd` in both workspaces
  (D1, **decided**). Test companions are pinned to the same release
  (`matrix-sdk-test =0.20.0`).
- **Caret requirements plus the committed lockfile** for everything
  else. For 0.x crates a caret already excludes the next minor, which is
  where they break.
- Advisory floors are written as the minimum of the caret requirement
  ([libraries.md](libraries.md#advisory-floors)).
- No `[patch.crates-io]` and no git dependencies without a D-record
  naming the reason and the exit condition.

## Features unify across the graph

Cargo unifies features across every crate in one workspace. A feature
turned on anywhere is on everywhere.

- Write `default-features = false` and list what you use for any crate
  whose defaults reach the network or the filesystem.
- **reqwest:** never `system-proxy` (reads the OS proxy settings),
  `native-tls` (a second TLS stack), `cookies` or `hickory-dns`. In
  0.13.5 `default-tls` is just `rustls`, so it adds no stack; it arrives
  only through reqwest's default features. The `deny.toml` design's
  `[[bans.features]]` denies `system-proxy` and `default-tls`, so a
  transitive enable of the defaults fails the check
  ([docs/dependencies.md, kyubi-net](../../../../docs/dependencies.md#kyubi-net-http)).
  Adding `native-tls` to that list is proposed for the design. reqwest
  still reads proxy environment variables unless `.proxy()` or
  `.no_proxy()` is called, so the explicit call stays mandatory.
- **jsonschema:** never `resolve-http` or `resolve-file`; its defaults
  would also pull reqwest and a second path to a TLS provider.
- **matrix-sdk:** its default `rustls-aws-lc-rs` is the one provider
  path, and matrix-sdk-ui's defaults re-enable it.
- Before adding or removing a feature, run
  `cargo tree -e features -i <crate>` and read who enables what. CI runs
  a fixed set of these audits
  ([docs/dependencies.md](../../../../docs/dependencies.md#feature-unification-audits)).
- Since 1.99, an edition-2024 member may write
  `default-features = false` beside `workspace = true`, and it takes
  effect; older editions ignored it with a warning.

## Lockfiles

- Both `Cargo.lock` files are committed (root and `tor/`). CI builds
  with `--locked`.
- A dependency change is one commit: manifest, lockfile, and the line in
  docs/dependencies.md. A lockfile change without a manifest change says
  why (`cargo update -p <name> --precise <version>` for an advisory).
- Never run a bare `cargo update` inside another change. It moves the
  whole graph and makes the diff unreviewable.
- The 1.100 publish-age cooldown applies to resolution, and exempts only
  versions already in `Cargo.lock`, not `=` pins. The first lockfile and
  each `gpui-pre` or `vstd` bump need it waived on that one command
  ([tooling.md](tooling.md#cargo-changes-agents-miss)).

## Looking things up

The environment is the referee: versions, features, API names and
signatures come from the locked graph, never from memory. Use the first
source that answers; each later one is weaker.

1. **The locked source.** `cargo metadata --format-version 1` gives
   every package's `manifest_path`; read the code beside it. By default
   that is under
   `$CARGO_HOME/registry/src/index.crates.io-*/<name>-<version>/`.
2. **Local docs for the locked graph:** `cargo doc -p <crate> --no-deps`
   renders the locked version with kyubi's feature set. docs.rs renders
   its own feature set, so an item behind a feature kyubi does not
   enable can appear there and not exist in the build.
3. **docs.rs at the locked version:**
   `https://docs.rs/<crate>/<version>/`, never `/latest/`, for a claim
   about kyubi's code.
4. **Upstream at the release tag:** for example
   `https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/...`.
   `main` only for what is coming.
5. **The research records** in
   [docs/research/](../../../../docs/research/): frozen evidence from
   2026-11-28. Check again when the locked version has moved. For crate
   choices, start at
   [rust-libraries.md](../../../../docs/research/rust-libraries.md).
6. **Documentation servers and web search**, for discovery only. A
   snippet is a lead to read in source, not evidence.

Before the workspace exists, steps 1 and 2 are unavailable: use 3 and 4
at the version docs/dependencies.md names. For Rust itself:
`RELEASES.md` in rust-lang/rust, `https://doc.rust-lang.org/1.100.0/`,
the edition guide, and Clippy's index at
`https://clippy.rust-lang.org/rust-1.100.0/index.html`. The old
`rust-lang.github.io/rust-clippy` address redirects there, and its
`lints.json` returns 404.

## Checking an API exists

Before calling an unfamiliar function, type, method or feature:

- [ ] It is `pub` and reachable. matrix-sdk's `OlmMachine` is
      `pub(crate)` on `Client`, so no search makes it callable (Q15).
- [ ] Its `#[cfg(...)]` gates are satisfied. `matrix_sdk::test_utils`
      exists only under `cfg(any(test, feature = "testing"))`.
- [ ] The signature matches, including GPUI's context types, which
      change between snapshots (the gpui skill).
- [ ] It is not deprecated. Deprecated APIs still compile, so a green
      `cargo build` does not prove an API is current; the CI gate's
      denied warnings turn them into failures.
- [ ] Where the docs and the source disagree, the source wins, and the
      commit body says so. Known cases: GPUI's `key_dispatch.md` shows a
      `#[gpui::action]` attribute that does not exist; Verus's
      `CARGO-VERUS.md` writes metadata keys with underscores the parser
      rejects.
- [ ] For GPUI: it exists in the pinned `gpui-pre` snapshot, not only on
      Zed `main`. The crates.io `gpui` 0.2.2 is not what kyubi builds on
      (D2).

An API that "should exist" and is not in the locked source is a
hallucination until shown otherwise. Say so instead of writing a shim.

## deny.toml

One `deny.toml` at the root, run against each workspace. Its contents
are designed in
[docs/dependencies.md, cargo-deny](../../../../docs/dependencies.md#cargo-deny);
edit that design and the file together. cargo-deny 0.22.2 facts that
make older configs wrong (CHANGELOG and book, 2026-11-28):

- The `version` field is unused. `vulnerability`, `notice`,
  `severity-threshold` and `unsound` as a level were removed and now
  error.
- `unmaintained` and `unsound` are **scopes** (`all`, `workspace`,
  `transitive`, `none`), both defaulting to `workspace`, so those
  advisories on GPUI's transitive crates do not fail by default. Set
  them deliberately.
- `ignore` entries take `id`, `reason` and a per-entry `expiry`;
  `advisories.ignore-expiry` exists. RUSTSEC-2026-0543 (chrono),
  RUSTSEC-2024-0384 (instant) and RUSTSEC-2024-0436 (paste) all arrive
  through GPUI; if the scope reports them, ignore each with a reason and
  an expiry.
- The config may also live under `.config/`. cargo-deny shells out to
  `git` for the advisory database.
- `bans.deny` entries take `crate`, `wrappers` and `reason`;
  `bans.build` controls which crates may run build scripts (whether to
  adopt it is
  [Q57](../../../../docs/open-questions.md#settled-by-a-test-or-prototype));
  `multiple-versions = "warn"`, with a skip list built from the first
  lockfile (rand, getrandom, parking_lot, syn and notify are already
  known duplicates).
- `[sources]`: crates.io only, `unknown-registry = "deny"`,
  `unknown-git = "deny"`.

Proposed additions to the design, each to be written into
docs/dependencies.md with the file:

- `[bans.std-replacements]` with `scope = "workspace"` (since 0.20.0;
  skipped entirely when absent). It flags crates.io crates that std or
  core has partly or fully replaced, honouring `rust-version`: the
  machine check for "std first" ([libraries.md](libraries.md)).
- `native-tls` in reqwest's `[[bans.features]]` entry, beside
  `system-proxy` and `default-tls`.
- `[licenses] private = { ignore = true }`, with `publish = false` on
  every member ([style.md](style.md#cargotoml-and-other-toml)), so
  kyubi's own crates, all `license = "GPL-3.0-or-later"` (D21), are not
  checked against the allow-list meant for dependencies.

## Two workspaces

`tor/` is a separate workspace because arti-client 0.48 and matrix-sdk
0.20 link incompatible `libsqlite3-sys` versions, both with
`links = "sqlite3"` (D5).

- Never add matrix-sdk, matrix-sdk-sqlite or anything pulling rusqlite
  0.41 to `tor/`, and never add arti or `tor-*` crates to the root.
  `cargo tree -i libsqlite3-sys` in each shows one version.
- Every dependency command runs in the workspace it concerns;
  `cargo tree` at the root does not see `tor/`.
- Shared crates (tokio, rustls, tracing, secrecy, zeroize, vstd) stay on
  the same versions in both lockfiles where semver allows.

## Vendoring

- Code under a licence D21 allows (permissive, GPL-3.0-or-later, or
  AGPL-3.0 with its AGPL notice kept), with its licence notice beside it
  and its origin (crate, commit, path) recorded. Never GPL-2.0-only.
  `gpui_tokio` is the planned case: copied from Zed at the commit the
  pinned `gpui-pre` snapshot names (`f126950` for 0.3.14), not from
  `main` and not from another repository that also vendored it, so the
  origin record names the real source, and re-copied with every
  `gpui-pre` bump.
- Record the upstream commit at the top of the vendored crate's manifest
  and in docs/dependencies.md. List any local change in its README.

## Upgrading

Cadence per family is in
[docs/dependencies.md, bump cadence](../../../../docs/dependencies.md#bump-cadence).
The rules most often broken:

- `gpui-pre` never moves alone: only when gpui-component pins a new
  snapshot, with every `gpui-pre*` crate, gpui-component, gpui-base and
  the re-vendored `gpui_tokio` in one commit, after the snapshot check
  (D2).
- The matrix-sdk crates, ruma and ruma's features move together, in one
  commit, after reading every CHANGELOG.
- The Verus binary, `vstd` and `rust-toolchain.toml` move together (D1;
  the verus skill).
- arti moves in `tor/` only, promptly: an obsolete arti can `exit(1)` on
  a new consensus.
- After an upgrade, rerun every check in both workspaces and reread the
  churn table below for the crates that moved.

## API churn

Recalled forms from training data, against the current ones. Most of
kyubi's graph is already on the new side (matrix-sdk 0.20 requires
reqwest 0.13, rand 0.10, thiserror 2 and tokio 1.54), so recalled code
will not compile against it. Rows were checked in each crate's CHANGELOG
or docs on 2026-11-28, except where a cell says *inferred*.

| Crate | Recalled | Current |
|---|---|---|
| rand 0.9 | `thread_rng()`, `gen()`, `gen_range`, `gen_bool`, `rand::distributions`, `Standard` | `rand::rng()`, `random()`, `random_range`, `random_bool`, `rand::distr`, `StandardUniform` |
| rand 0.10 (current 0.10.4) | `use rand::Rng;` for `.random_range(..)`; `RngCore`; `OsRng`; `from_os_rng()`, `from_entropy()`; `choose_multiple` | `use rand::RngExt;` (`rand::Rng` is now the old `RngCore`); `SysRng`; `rand::make_rng::<R>()` or `R::try_from_rng(&mut SysRng)`; `sample`. `StdRng` is not `Clone` |
| getrandom 0.3 and 0.4 | `getrandom::getrandom(&mut buf)`; `js` feature | `getrandom::fill(&mut buf)`; `wasm_js` feature or cfg flags; `SysRng` behind `sys_rng` (0.4) |
| thiserror 2 | `#[error("{r#type}")]`; derive through a re-export | `{type}`; a direct dependency in each crate using it |
| reqwest 0.13 | native-tls by default; feature `rustls-tls`; `.query()` and `.form()` always there; `trust-dns`; `use_rustls_tls()` | rustls with aws-lc-rs by default; feature `rustls` (`rustls-no-provider` to choose another); `query` and `form` are opt-in features; `hickory-dns`; `tls_backend_rustls()`; roots through rustls-platform-verifier |
| rustls 0.23 | `ClientConfig::builder().with_safe_defaults()` (removed in 0.22, *inferred*); ring implied | A process-level `CryptoProvider`, aws-lc-rs by default. With two providers enabled in the graph and no `CryptoProvider::install_default()`, builders panic with "no process-level CryptoProvider available" (panic text *inferred*). Check `cargo tree -e features -i rustls` |
| rustls-pemfile | `rustls_pemfile::certs(..)` | Unmaintained; `rustls_pki_types::pem::PemObject` |
| hyper 1 | `hyper::Body`, `hyper::Client`, `hyper::Server::bind` | `Body` is a trait (bodies in http-body-util); `hyper_util::client::legacy::Client`; an accept loop with `hyper_util::server::conn::auto::Builder` (*inferred*) |
| tokio 1.53.3+ | `AsyncFd::new` | `AsyncFd::register` (`unsafe`); MSRV 1.85 since 1.54 |
| clap 4 | `App`, `Arg::with_name`, `takes_value`, `value_of`, `is_present` | `Command`, `Arg::new`, `ArgAction`, `num_args`, `get_one`, `get_flag`; derive `#[arg]`/`#[command]` (*inferred*) |
| base64 0.21+ (current 0.23.1) | `base64::encode(x)` | `use base64::prelude::*; BASE64_STANDARD.encode(x)`. The free functions are deprecated, not removed |
| bincode | `bincode::serialize` | Unmaintained; 3.0.0 is `compile_error!` only. Use postcard or rmp-serde |
| serde_yaml, serde_yml | `serde_yaml::from_str` | Deprecated or unsound; serde-saphyr 2.2.0 |
| schemars 1 | `schemars::schema::{RootSchema, SchemaObject}`; `schema_name() -> String`; `schemars::gen`; draft 7 `definitions` | `schemars::Schema` over `serde_json::Value`, `json_schema!`; `Cow<'static, str>`; `schemars::generate`; draft 2020-12 `$defs`; features `chrono04`, `uuid1` |
| toml 0.9+ (current 1.2.3) | `from_str` keeps table order; `default-features = false` keeps serde; `Value::from_str` parses a document | Order needs `preserve_order`; `serde` and `std` are separate default features; `Value::from_str` parses a value. Kyubi edits files through `toml_edit` |
| winnow 1.0 | `PResult`; all features on | `ModalResult` or `winnow::Result`; the default features (`std`, `ascii`, `binary`) turn on `parser`, so with `default-features = false` list `parser` or the parts that imply it; tuples implement `Parser` only up to 10 elements |
| nom 8 | `tag("a")(input)` | `tag("a").parse(input)`; `VerboseError` in nom-language (*inferred*) |
| criterion 0.6+ | `criterion::black_box` | `std::hint::black_box` |
| indexmap 2.2+ | `map.remove(&k)` | `swap_remove` or `shift_remove` (`remove` deprecated) |
| jiff 1.0 | `jiff::Zoned`, `ts.to_zoned(tz)`, `Timestamp - Timestamp` giving `Span` | `ZonedDateTime`, `to_zoned_datetime`, `SignedDuration` |
| chrono | `NaiveDateTime::from_timestamp`, `.timestamp()` | Unmaintained; use jiff |
| aead 0.6 (chacha20poly1305 0.11) | `AeadInPlace`, `GenericArray`, `Aead::generate_nonce(&mut OsRng)` | `AeadInOut`, `hybrid-array`, the `Generate` trait; `stream` moved to aead-stream |
| argon2 0.6 | feature `simple` | feature `password-hash`; `core::error::Error` |
| syn 3 | `Type::BareFn`, `Arm::guard`, `Signature::unsafety`; `Punctuated::pop` returning a pair | `Type::FnPtr`, `Pat::Guard`, `Safety`; `pop` returns `Option<T>` (`pop_pair` for the old behaviour) |
| keyring 2 and 3 | `keyring::Entry::new(service, user)`; features `windows-native`, `apple-native` | `keyring_core::set_default_store(..)` with a platform store crate, then `keyring_core::Entry` ([libraries.md](libraries.md)) |
| tracing-subscriber 0.3.20+ | Field values printed verbatim | ANSI sequences escaped. Escaping is not redaction |
