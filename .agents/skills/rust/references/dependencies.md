# Dependencies: adding, upgrading, looking things up

The procedure for changing a project's dependencies and for checking
what a dependency actually does. If the project keeps a dependency
record (a document listing each crate, version, licence and features),
that record is the design and is updated in the same commit; this file
is the procedure. Facts were checked on 2026-11-28 unless labelled
otherwise.

## Contents

- [Before adding a crate](#before-adding-a-crate)
- [Declaring it](#declaring-it)
- [Pinning](#pinning)
- [Features unify across the graph](#features-unify-across-the-graph)
- [Lockfiles](#lockfiles)
- [Looking things up](#looking-things-up)
- [Checking an API exists](#checking-an-api-exists)
- [deny.toml](#denytoml)
- [Several workspaces](#several-workspaces)
- [Vendoring](#vendoring)
- [Upgrading](#upgrading)
- [API churn](#api-churn)

## Before adding a crate

Answer each from a primary source, and write the answers in the commit
body and the project's dependency record:

| Check | Source | Bar |
|---|---|---|
| Needed at all? | std ([modern-rust.md](modern-rust.md#crates-std-replaced)); crates already in `Cargo.lock` (`cargo tree -i <name>`) | A crate already in the graph beats a new one; std beats both |
| Version and date | `https://crates.io/api/v1/crates/<name>` (`max_stable_version`, `versions[].created_at`) | The newest stable release, matching the major the graph's largest dependency already resolves ([libraries.md](libraries.md)) |
| Licence | `versions[].license` | On the project's allow-list. SPDX identifiers match exactly, so `GPL-2.0-or-later` or `GPL-3.0-only` against an allow-list naming `GPL-3.0-or-later` is a review, not a pass. GPL-2.0-only is incompatible with GPL-3.0 and Apache-2.0 projects |
| MSRV | `versions[].rust_version` | At or below the project's `rust-version`. Absent means unknown, not "any" |
| Advisories | RustSec (`cargo deny check advisories`, or <https://github.com/rustsec/advisory-db>) | No open advisory; unmaintained is a finding to state |
| Maintenance | Release history, repository activity | A last release years ago is a finding to state, not an automatic no |
| Publisher | `published_by`, `trustpub_data` in the version record | Note a single publisher without trusted publishing |
| Build script, native code | `build.rs` and `links` in the source | Read the build script. Two crates with the same `links` value cannot resolve in one workspace |
| Network and files | Features and source | Nothing reaches the network except through the project's sanctioned path, if it has one |
| Unsafe | `rg -n unsafe` over the source | Note how much and where |

Send a generic User-Agent header to the crates.io API; its access policy
(<https://crates.io/data-access>) requires one, and it must not identify
the user.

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
  insta, a library's `testing` feature, tokio's `test-util`). Never in
  `[dependencies]`.
- A Verus crate depends on `vstd` alone, at the exact pin the Verus
  release names (the verus skill).
- `rust-version` through `[workspace.package]`, so resolver 3 prefers
  compatible versions and a wrong toolchain fails early.

## Pinning

- **Exact `=` pins** only where the upstream graph requires lockstep or
  the crate moves weekly. Examples from 2026-11: `gpui-pre`
  (`gpui = { package = "gpui-pre", version = "=0.3.14" }`) and
  `gpui-pre-platform` at the snapshot gpui-component pins;
  `gpui-component` and `gpui-base`; `vstd` at the Verus release's pin.
  Test companions are pinned to their library's release
  (`matrix-sdk-test = "=0.20.0"` beside matrix-sdk 0.20.0).
- **Caret requirements plus the committed lockfile** for everything
  else. For 0.x crates a caret already excludes the next minor, which is
  where they break.
- Advisory floors are written as the minimum of the caret requirement
  ([libraries.md](libraries.md#advisory-floors)).
- No `[patch.crates-io]` and no git dependencies without a recorded
  decision naming the reason and the exit condition.

## Features unify across the graph

Cargo unifies features across every crate in one workspace. A feature
turned on anywhere is on everywhere.

- Write `default-features = false` and list what you use for any crate
  whose defaults reach the network or the filesystem.
- **reqwest 0.13:** never `system-proxy` (reads the OS proxy settings),
  `native-tls` (a second TLS stack), `cookies` or `hickory-dns` unless
  the project chose them. In 0.13.5 `default-tls` is just `rustls`, so
  it adds no stack; it arrives only through reqwest's default features.
  A `deny.toml` `[[bans.features]]` entry denying `system-proxy`,
  `default-tls` and `native-tls` for reqwest makes a transitive enable
  of the defaults fail the check. reqwest still reads proxy environment
  variables unless `.proxy()` or `.no_proxy()` is called, so an explicit
  call stays mandatory where ambient proxies must not apply.
- **jsonschema:** never `resolve-http` or `resolve-file` unless needed;
  its defaults would also pull reqwest and a second path to a TLS
  provider.
- **matrix-sdk 0.20:** its default `rustls-aws-lc-rs` is one provider
  path, and matrix-sdk-ui's defaults re-enable it.
- Before adding or removing a feature, run
  `cargo tree -e features -i <crate>` and read who enables what. A
  project that depends on a feature staying off can run these audits in
  CI.
- Since 1.99, an edition-2024 member may write
  `default-features = false` beside `workspace = true`, and it takes
  effect; older editions ignored it with a warning.

## Lockfiles

- Every workspace's `Cargo.lock` is committed. CI builds with
  `--locked`.
- A dependency change is one commit: manifest, lockfile, and the
  project's dependency record. A lockfile change without a manifest
  change says why (`cargo update -p <name> --precise <version>` for an
  advisory).
- Never run a bare `cargo update` inside another change. It moves the
  whole graph and makes the diff unreviewable.
- The Cargo 1.100 publish-age cooldown applies to resolution, and
  exempts only versions already in `Cargo.lock`, not `=` pins. A first
  lockfile that needs very fresh releases, and each bump of a crate that
  publishes weekly, needs it waived on that one command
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
   renders the locked version with the project's feature set. docs.rs
   renders its own feature set, so an item behind a feature the project
   does not enable can appear there and not exist in the build.
3. **docs.rs at the locked version:**
   `https://docs.rs/<crate>/<version>/`, never `/latest/`, for a claim
   about the project's code.
4. **Upstream at the release tag:** for example
   `https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/...`.
   `main` only for what is coming.
5. **The project's research records,** if it keeps any: evidence frozen
   at their date. Check again when the locked version has moved.
6. **Documentation servers and web search**, for discovery only. A
   snippet is a lead to read in source, not evidence.

Before a workspace exists, steps 1 and 2 are unavailable: use 3 and 4 at
the version the project's record names, or the crates.io API's newest.
For Rust itself: `RELEASES.md` in rust-lang/rust
(<https://github.com/rust-lang/rust/blob/master/RELEASES.md>),
`https://doc.rust-lang.org/<version>/`, the edition guide
(<https://doc.rust-lang.org/edition-guide/>), and Clippy's index at
`https://clippy.rust-lang.org/rust-<version>/index.html`. The old
`rust-lang.github.io/rust-clippy` address redirects there, and its
`lints.json` returns 404 (checked 2026-11-28).

## Checking an API exists

Before calling an unfamiliar function, type, method or feature:

- [ ] It is `pub` and reachable. matrix-sdk 0.20's `OlmMachine` is
      `pub(crate)` on `Client`, so no search makes it callable.
- [ ] Its `#[cfg(...)]` gates are satisfied. `matrix_sdk::test_utils`
      exists only under `cfg(any(test, feature = "testing"))`.
- [ ] The signature matches, including framework context types that
      change between releases (GPUI's change between snapshots; the gpui
      skill).
- [ ] It is not deprecated. Deprecated APIs still compile, so a green
      `cargo build` does not prove an API is current; a CI gate with
      denied warnings turns them into failures.
- [ ] Where the docs and the source disagree, the source wins, and the
      commit body says so. Known cases (2026-11): GPUI's
      `key_dispatch.md` shows a `#[gpui::action]` attribute that does
      not exist; Verus's `CARGO-VERUS.md` writes metadata keys with
      underscores the parser rejects.
- [ ] For a snapshot-published crate such as `gpui-pre`: it exists in
      the pinned snapshot, not only on upstream `main`. The crates.io
      `gpui` 0.2.2 is a different, older line.

An API that "should exist" and is not in the locked source is a
hallucination until shown otherwise. Say so instead of writing a shim.

## deny.toml

One `deny.toml` at the root, run against each workspace; keep it in step
with the project's dependency record. cargo-deny 0.22.2 facts that make
older configs wrong (its CHANGELOG
<https://github.com/EmbarkStudios/cargo-deny/blob/main/CHANGELOG.md>
and book <https://embarkstudios.github.io/cargo-deny/>, 2026-11-28):

- The `version` field is unused. `vulnerability`, `notice`,
  `severity-threshold` and `unsound` as a level were removed and now
  error.
- `unmaintained` and `unsound` are **scopes** (`all`, `workspace`,
  `transitive`, `none`), both defaulting to `workspace`, so those
  advisories on transitive crates do not fail by default. Set them
  deliberately.
- `ignore` entries take `id`, `reason` and a per-entry `expiry`;
  `advisories.ignore-expiry` exists. Advisories that arrive through a
  framework the project cannot change (in 2026-11, GPUI brought
  RUSTSEC-2026-0543 chrono, RUSTSEC-2024-0384 instant and
  RUSTSEC-2024-0436 paste) are ignored each with a reason and an expiry
  if the scope reports them.
- The config may also live under `.config/`. cargo-deny shells out to
  `git` for the advisory database.
- `bans.deny` entries take `crate`, `wrappers` and `reason`;
  `bans.build` controls which crates may run build scripts;
  `multiple-versions = "warn"`, with a skip list built from the first
  lockfile.
- `[sources]`: crates.io only, `unknown-registry = "deny"`,
  `unknown-git = "deny"`, unless the project needs more.
- `[bans.std-replacements]` with `scope = "workspace"` (since 0.20.0;
  skipped entirely when absent) flags crates.io crates that std or core
  has partly or fully replaced, honouring `rust-version`: the machine
  check for "std first" ([libraries.md](libraries.md)).
- `[licenses] private = { ignore = true }`, with `publish = false` on
  every member ([style.md](style.md#cargotoml-and-other-toml)), keeps
  the project's own crates out of the allow-list check meant for
  dependencies.

## Several workspaces

A second workspace is the answer when two crates link incompatible
versions of the same native library: two crates with the same `links`
value cannot resolve in one graph. Example (2026-11): arti-client 0.48
and matrix-sdk 0.20 link incompatible `libsqlite3-sys` versions, both
`links = "sqlite3"`. A later release may lift such a conflict
(arti-client 0.49 did for matrix-sdk 0.20), so check it at each bump.

- Keep each side's conflicting crates out of the other workspace.
  `cargo tree -i <native-sys-crate>` in each shows one version.
- Every dependency command runs in the workspace it concerns;
  `cargo tree` at the root does not see a nested workspace.
- Shared crates (tokio, rustls, tracing, secrecy, zeroize, vstd) stay on
  the same versions in both lockfiles where semver allows.

## Vendoring

- Only code under a licence compatible with the project's, with its
  licence notice beside it and its origin (crate, commit, path)
  recorded. Copy from the commit the pinned upstream release names, not
  from `main` and not from another repository that also vendored it, so
  the origin record names the real source; re-copy on every bump of that
  upstream. Example: `gpui_tokio` is copied from Zed at the commit the
  pinned `gpui-pre` snapshot names (`f126950` for 0.3.14).
- Record the upstream commit at the top of the vendored crate's manifest
  and in the project's dependency record. List any local change in its
  README.

## Upgrading

Families that move together, each in one commit:

- `gpui-pre` moves only when gpui-component pins a new snapshot, with
  every `gpui-pre*` crate, gpui-component, gpui-base and any vendored
  `gpui_tokio` together, after checking the snapshot (the gpui skill).
- The matrix-sdk crates, ruma and ruma's features move together, after
  reading every CHANGELOG.
- The Verus binary, `vstd` and `rust-toolchain.toml` move together (the
  verus skill).
- arti moves promptly: an obsolete arti can `exit(1)` on a new
  consensus.
- After an upgrade, rerun every check in every workspace and reread the
  churn table below for the crates that moved.

## API churn

Recalled forms from training data, against the current ones. A graph on
current releases (matrix-sdk 0.20 requires reqwest 0.13, rand 0.10,
thiserror 2 and tokio 1.54) will not compile recalled code. Rows were
checked in each crate's CHANGELOG or docs on 2026-11-28, except where a
cell says *inferred*.

| Crate | Recalled | Current |
|---|---|---|
| rand 0.9 | `thread_rng()`, `gen()`, `gen_range`, `gen_bool`, `rand::distributions`, `Standard` | `rand::rng()`, `random()`, `random_range`, `random_bool`, `rand::distr`, `StandardUniform` |
| rand 0.10 (current 0.10.4) | `use rand::Rng;` for `.random_range(..)`; `RngCore`; `OsRng`; `from_os_rng()`, `from_entropy()`; `choose_multiple` | `use rand::RngExt;` (`rand::Rng` is now the old `RngCore`); `SysRng`; `rand::make_rng::<R>()` or `R::try_from_rng(&mut SysRng)`; `sample`. `StdRng` is not `Clone` |
| getrandom 0.3 and 0.4 | `getrandom::getrandom(&mut buf)`; `js` feature | `getrandom::fill(&mut buf)`; `wasm_js` feature or cfg flags; `SysRng` behind `sys_rng` (0.4) |
| thiserror 2 | `#[error("{r#type}")]`; derive through a re-export | `{type}`; a direct dependency in each crate using it |
| reqwest 0.13 | native-tls by default; feature `rustls-tls`; `.query()` and `.form()` always there; `trust-dns`; `use_rustls_tls()` | rustls with aws-lc-rs by default; feature `rustls` (`rustls-no-provider` to choose another); `query` and `form` are opt-in features; `hickory-dns`; `tls_backend_rustls()`; roots through rustls-platform-verifier |
| rustls 0.23 | `ClientConfig::builder().with_safe_defaults()` (removed in 0.22, *inferred*); ring implied | A process-level `CryptoProvider`, aws-lc-rs by default. With two providers enabled in the graph and no `CryptoProvider::install_default()`, builders panic with "no process-level CryptoProvider available" (panic text *inferred*). Check `cargo tree -e features -i rustls`. Since 0.23.48 the default groups are X25519MLKEM768, P-384, X25519, P-256 whatever the features (before, `prefer-post-quantum` decided whether the hybrid came first); 0.23.49 deprecates `ClientConfig::builder()` for `builder_with_provider(..)` |
| rustls-pemfile | `rustls_pemfile::certs(..)` | Unmaintained; `rustls_pki_types::pem::PemObject` |
| hyper 1 | `hyper::Body`, `hyper::Client`, `hyper::Server::bind` | `Body` is a trait (bodies in http-body-util); `hyper_util::client::legacy::Client`; an accept loop with `hyper_util::server::conn::auto::Builder` (*inferred*) |
| tokio 1.53.3+ | `AsyncFd::new` | `AsyncFd::register` (`unsafe`); MSRV 1.85 since 1.54 |
| clap 4 | `App`, `Arg::with_name`, `takes_value`, `value_of`, `is_present` | `Command`, `Arg::new`, `ArgAction`, `num_args`, `get_one`, `get_flag`; derive `#[arg]`/`#[command]` (*inferred*) |
| base64 0.21+ (current 0.23.1) | `base64::encode(x)` | `use base64::prelude::*; BASE64_STANDARD.encode(x)`. The free functions are deprecated, not removed |
| bincode | `bincode::serialize` | Unmaintained; 3.0.0 is `compile_error!` only. Use postcard or rmp-serde |
| serde_yaml, serde_yml | `serde_yaml::from_str` | Deprecated or unsound; serde-saphyr 2.2.0 |
| schemars 1 | `schemars::schema::{RootSchema, SchemaObject}`; `schema_name() -> String`; `schemars::gen`; draft 7 `definitions` | `schemars::Schema` over `serde_json::Value`, `json_schema!`; `Cow<'static, str>`; `schemars::generate`; draft 2020-12 `$defs`; features `chrono04`, `uuid1` |
| toml 0.9+ (current 1.2.3) | `from_str` keeps table order; `default-features = false` keeps serde; `Value::from_str` parses a document | Order needs `preserve_order`; `serde` and `std` are separate default features; `Value::from_str` parses a value. Lossless edits of a user's file go through `toml_edit` |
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

Changelogs behind the table:
<https://github.com/rust-random/rand/blob/master/CHANGELOG.md>,
<https://rust-random.github.io/book/update-0.10.html>,
<https://github.com/rust-random/getrandom/blob/master/CHANGELOG.md>,
<https://github.com/dtolnay/thiserror/releases/tag/2.0.0>,
<https://github.com/seanmonstar/reqwest/blob/master/CHANGELOG.md>,
<https://hyper.rs/guides/1/upgrading/>,
<https://github.com/tokio-rs/tokio/blob/master/tokio/CHANGELOG.md>,
<https://github.com/clap-rs/clap/blob/master/CHANGELOG.md>,
<https://github.com/marshallpierce/rust-base64/blob/master/RELEASE-NOTES.md>,
<https://docs.rs/crate/bincode/3.0.0/source/src/lib.rs>,
<https://github.com/bourumir-wyngs/serde-saphyr/blob/master/CHANGELOG.md>,
<https://github.com/GREsau/schemars/blob/master/CHANGELOG.md>,
<https://github.com/toml-rs/toml/blob/main/crates/toml/CHANGELOG.md>,
<https://github.com/winnow-rs/winnow/blob/main/CHANGELOG.md>,
<https://github.com/rust-bakery/nom/blob/main/CHANGELOG.md>,
<https://github.com/criterion-rs/criterion.rs/blob/master/CHANGELOG.md>,
<https://github.com/indexmap-rs/indexmap/blob/main/RELEASES.md>,
<https://github.com/BurntSushi/jiff/blob/master/CHANGELOG.md>,
<https://github.com/dtolnay/syn/releases/tag/3.0.0>,
<https://github.com/tokio-rs/tracing/blob/main/tracing-subscriber/CHANGELOG.md>.
