# Verification

This document designs the Verus part of requirement R1 ("Rust, with
parts verified with Verus",
[architecture.md](architecture.md#requirements)). It says which code is
verified, against which properties, with which pinned tools, how CI
enforces it, and in what order the proofs get written.

Status: **design only**. No proof exists yet. "Verified" has the
glossary meaning from [architecture.md](architecture.md#glossary):
proved by Verus against a written specification. Each design element is
marked **decided** (backed by a decision record), **proposed** (the
recommendation, open to revision before code depends on it) or **open**
(a question in [open-questions.md](open-questions.md)).

Every Verus code block in this document is either quoted from the
upstream Verus repository at the pinned release commit, with a link, or
labelled **unchecked sketch**. No sketch has been run through Verus.
Sketches show the shape of a spec; the syntax must be checked against
`vstd` and the guide at the pinned commit before use.

## Contents

- [Summary](#summary)
- [Why Verus](#why-verus)
- [Verified core, unverified shell](#verified-core-unverified-shell)
- [Toolchain and pinning](#toolchain-and-pinning)
- [Crate configuration](#crate-configuration)
- [Trusted computing base](#trusted-computing-base)
- [Verified components](#verified-components)
  - [1. Layout tree](#1-layout-tree)
  - [2. Settings resolver](#2-settings-resolver)
  - [3. Key-share policy](#3-key-share-policy)
  - [4. Matrix identifier and URI parsers](#4-matrix-identifier-and-uri-parsers)
  - [5. Device-name generator](#5-device-name-generator)
  - [6. Log redactor](#6-log-redactor)
  - [7. kyubi-socks](#7-kyubi-socks)
- [Order of work](#order-of-work)
- [Property tests in the shell](#property-tests-in-the-shell)
- [CI](#ci)
- [Proof maintenance](#proof-maintenance)
- [Expected scale](#expected-scale)
- [Open questions](#open-questions)

## Summary

Two crates are verified: `kyubi-core` in the main workspace and
`kyubi-socks` in the `tor/` workspace. Both depend on `vstd` only.
Everything else is the unverified shell, which calls the core and treats
its answers as decisions.

| # | Component | Crate and module | Property IDs | Main guarantee |
|---|---|---|---|---|
| 1 | Layout tree | `kyubi-core::layout` | LT-0 to LT-12 | Every edit keeps the tree well formed and loses no panel ([D8](architecture.md#decision-records)) |
| 2 | Settings resolver | `kyubi-core::settings` | SR-0 to SR-10 | Room and space state cannot change a setting whose max scope is broader ([D9](architecture.md#decision-records)) |
| 3 | Key-share policy | `kyubi-core::keyshare` | KS-0 to KS-10 | Keys move only between local, confirmed, joined, opted-in accounts, and only `shared_history` sessions ([D12](architecture.md#decision-records)) |
| 4 | Identifier and URI parsers | `kyubi-core::ids` | ID-1 to ID-11 | Accepted exactly when the spec grammar holds; round-trip |
| 5 | Device-name generator | `kyubi-core::device_name` | DN-1 to DN-5 | Output drawn only from fixed word lists and alphabet ([D7](architecture.md#decision-records)) |
| 6 | Log redactor | `kyubi-core::redact` | LR-1 to LR-6 | Every matched identifier or secret replaced; bounded output |
| 7 | SOCKS5 subset parser and credential map | `kyubi-socks` | SX-1 to SX-8 | Reads no more than declared lengths; only authorised credentials map to an account ([D6](architecture.md#decision-records)) |

CI runs `cargo verus verify` with `--no-cheating` and the API-safety
check on both workspaces, checks formatting with verusfmt, and builds
and tests both workspaces with plain `cargo` on the same toolchain to
prove ghost erasure.

## Why Verus

kyubi's riskiest decisions are small, pure functions over plain data:
which keys may leave an account, which setting value wins, whether a
SOCKS client presented the right credentials, whether a layout edit
dropped a panel. Tests sample these functions; a proof covers every
input. Verus fits this shape for four reasons.

- **It verifies ordinary Rust.** The verified code is the code that
  ships. There is no extraction step and no second implementation to
  keep in sync. Spec and proof code are erased when the crate is built
  ([erasure.md][erasure]).
- **It works with Cargo.** `cargo verus` opts crates in one at a time
  with `[package.metadata.verus] verify = true`, and unannotated crates
  compile normally ([cargo_verus.md][cargo-verus-guide]).
- **It scales to this size.** Published Verus systems verify a few
  thousand lines of exec code at proof-to-code ratios between 2.9 and
  13.3, most in under a minute on 8 cores
  ([Expected scale](#expected-scale)). kyubi's core is estimated at
  2,400 to 3,800 lines of exec code.
- **It confines assumptions.** `--no-cheating` rejects `assume`,
  `admit`, `external_body` and `assume_specification` outside code
  marked `#[verus::trusted]` ([tcb.md][tcb]). That makes the trusted
  base a file a reviewer can read.

The cost is a pinned, weekly-moving tool with its own Rust toolchain.
[D1](architecture.md#decision-records) absorbs it by pinning the whole
workspace to that toolchain.

## Verified core, unverified shell

### The two verified crates

**Decided** (crate map in [architecture.md](architecture.md#crate-map);
first boundary in
[Shape of the system](architecture.md#shape-of-the-system)).

- **`kyubi-core`** holds the layout tree, the settings resolver, the
  key-share policy, the Matrix identifier and URI parsers, the
  device-name generator and the log redactor. It is synchronous and
  deterministic, does no I/O, and depends on `vstd` only: no GPUI,
  matrix-sdk, ruma, tokio or serde.
- **`kyubi-socks`** lives in the `tor/` workspace
  ([D5](architecture.md#decision-records)) and holds the SOCKS5 subset
  parser and the credential-to-account map used by `kyubi-tor`. It also
  depends on `vstd` only.

No other crate is verified. In particular, no crate in the main
workspace other than `kyubi-core` sets `verify = true`.

```mermaid
flowchart LR
    subgraph shell["unverified shell"]
        ui["kyubi-ui<br/>GPUI views"]
        settings["kyubi-settings<br/>files, schema, serde"]
        matrix["kyubi-matrix<br/>matrix-sdk actors"]
        tor["kyubi-tor<br/>arti, tokio I/O"]
    end
    subgraph verified["verified (Verus)"]
        core["kyubi-core<br/>layout, resolver, key-share policy,<br/>ids, device names, redactor"]
        socks["kyubi-socks<br/>SOCKS5 parser, credential map"]
        tcb1["kyubi-core::trusted"]
        tcb2["kyubi-socks::trusted"]
    end
    ui -- "edits, focus moves" --> core
    settings -- "layer stacks" --> core
    matrix -- "snapshots, share requests" --> core
    tor -- "bytes, read sizes" --> socks
    core --- tcb1
    socks --- tcb2
```

### What is never verified

**Decided** for the crates (the crate map fixes them); the reasons are
recorded here.

| Never verified | Reason |
|---|---|
| GPUI views, focus handling, rendering, reconciliation of the layout tree into entities | GPUI's types and closures are outside Verus's supported subset, and their correctness is visual. `kyubi-ui` is tested with GPUI's test dispatcher. |
| Async code: account actors, sync loops, the Tor supervisor, file watching | Verus does not support `async fn`, async blocks or `.await` ([features.md][features]). |
| Networking: `kyubi-net`, reqwest, SOCKS I/O in `kyubi-tor`, arti | I/O is unsupported, and the property that matters (fail-closed routing) is about configuration. [privacy-and-security.md](privacy-and-security.md#tor) tests it. |
| matrix-sdk and ruma glue in `kyubi-matrix` | Third-party types and async APIs. The glue converts SDK state into the plain snapshots the core decides on. |
| serde, JSON Schema, JSONC, YAML and TOML parsing and lossless editing in `kyubi-settings` | `Debug` and `serde::Serialize` are listed as not supported ([features.md][features]), and the editors are third-party CSTs. Property tests and fuzzing cover them ([configuration.md](configuration.md)). |
| Cryptography: Megolm, Olm, store encryption, Argon2id, key export files | Owned by matrix-sdk-crypto and audited crates. kyubi decides *whether* a key moves, never *how* it is encrypted. |
| `Debug`, `Display` and log formatting | Unsupported for verification; implemented outside `verus!{}`. |

`kyubi-core` never holds secrets: the key-share policy sees session IDs
and flags, never key material. `kyubi-socks` is the exception by design.
Its credential map holds the per-account SOCKS credentials, which
`kyubi-tor` passes in; how they are generated and handed over is
designed in
[privacy-and-security.md](privacy-and-security.md#tor).

### How the shell uses the core

**Proposed** (pattern), following
[calling-verified-from-unverified.md][safe-api-guide].

The shell builds plain input values, calls one core function and acts on
the value it returns. Four rules keep a careless shell from undermining
the proofs:

1. **No preconditions on public functions.** A `requires` clause on a
   function the shell calls is an assumption about the shell, and
   nothing checks it. Public exec functions in both verified crates have
   no `requires`. CI enforces this with the API-safety check
   ([below](#api-safety-check)).
2. **Invariants live in types.** Structured state (`Layout`,
   `LayerStack`, `KeySharePolicy`, `CredentialMap`) is a struct with
   crate-private fields and a `#[verifier::type_invariant]`. The shell
   cannot construct or mutate it except through verified functions.
3. **Checked constructors for outside data.** Anything that arrives from
   disk, from matrix-sdk or from the network enters through a
   constructor that returns `Result` and is proved to return `Ok`
   exactly when the input is well formed (properties LT-12, SR-0 and
   SX-4).
4. **Capability tokens for permissions.** A permission the shell must
   hold before an effect is a value only the core can construct:
   `ShareGrant` for a key share, `Authorized` for a SOCKS connection. It
   has private fields, no public constructor and no `Clone`. Its type
   invariant records the facts that held when it was issued.

Errors are `Result` values with enumerated reasons that the shell maps
to UI text. The core never panics on any input; every component lists
totality as a property.

## Toolchain and pinning

### Pins

**Decided** by [D1](architecture.md#decision-records). The values below
were checked on 2026-11-28 against the sources linked.

| Item | Pin | Source checked |
|---|---|---|
| Verus release | `release/0.2026.11.22.1ce6a59`, published 2026-11-23, commit `1ce6a59bd72713cf486a7660097fe5ac57519617` | [GitHub releases API][release-api]; [research/verus.md](research/verus.md) |
| Rust toolchain | `1.100.0` in the repository-root `rust-toolchain.toml`, components rustfmt and clippy | Verus's own [`rust-toolchain.toml`][verus-toolchain] at the release commit says `channel = "1.100.0"` |
| `vstd` | `=0.0.0-2026-11-22-0344` (exact pin) | [crates.io API][vstd-crate] (published 2026-11-22); cargo-verus's [toolchain manifest for the release][manifest] maps the release to this version |
| Verus's own dependencies | `verus_builtin`, `verus_builtin_macros`, `verus_state_machines_macros` at `=0.0.0-2026-11-22-0344`, pulled in by `vstd` | `vstd`'s [`Cargo.toml`][vstd-toml] at the release commit |
| Z3 | 4.16.0, bundled in the release zip | [`source/tools/get-z3.sh`][get-z3] at the release commit sets `z3_version="4.16.0"`; the manifest agrees |
| cvc5, Singular | not used | The manifest lists cvc5 1.3.4 and Singular 4.3.2 for optional prover modes. kyubi's proofs must not need them. |
| verusfmt | 0.7.4 (2026-09-26) | [crates.io API][verusfmt-crate] |

The toolchain manifest does not exist at the release commit itself;
cargo-verus added it later. It is linked at rolling commit `507b5da`
(2026-11-28), where it reads `verus = "0.2026.11.22.1ce6a59"`,
`vstd = "0.0.0-2026-11-22-0344"`, `z3 = "4.16.0"`.

**One `rust-toolchain.toml` for both workspaces** (proposed). rustup
finds `rust-toolchain.toml` by walking up from the current directory
([rustup overrides][rustup-overrides]), so the file at the repository
root also governs `tor/`. `tor/` must not have its own. arti-client 0.48
needs Rust 1.92 ([research/tor-privacy.md](research/tor-privacy.md)),
which 1.100.0 meets. The `verus` launcher runs
`rustup run 1.100.0 -- rust_verify` itself
([research/verus.md](research/verus.md)), so it uses the same toolchain
either way.

The two workspaces pin `vstd` separately, in `kyubi-core`'s manifest and
in `kyubi-socks`'s manifest in `tor/` (or through each workspace's
`[workspace.dependencies]`). They must always name the same version,
because one Verus binary is paired with exactly one `vstd` release (the
toolchain manifest). Within one workspace a second `vstd` cannot appear
anyway: cargo-verus asserts at most one per resolve set, since every
`0.0.0-*` version is semver-compatible with every other
([`metadata.rs`][metadata-rs]).

### Release archives

**Proposed.** CI and developers download the release zip and check its
SHA-256 before use. The digests below are the `digest` fields the GitHub
releases API reports for each asset. They were read from the API, not
computed from downloaded files.

| Asset | SHA-256 |
|---|---|
| `verus-0.2026.11.22.1ce6a59-x86-linux.zip` | `c955d5958877f4f907cce80aa996d4239a481984829d82e325938c7bf242b0db` |
| `verus-0.2026.11.22.1ce6a59-x86-win.zip` | `3e7d238871baf6fe90d4fa978ee2fdf99f2f4589b198e3eeb1f2ddc7038f08a5` |
| `verus-0.2026.11.22.1ce6a59-x86-macos.zip` | `9833442c8d402f329a1ea2cff0117e77e04009031260d6c88b8c771df1b69982` |
| `verus-0.2026.11.22.1ce6a59-arm64-macos.zip` | `8efd216b6d104bfa4fe946373fe7d260ad0db613c2c71d074744f1c91eda1e4d` |
| `verus-0.2026.11.22.1ce6a59-arm64-linux.zip` | `69e059e0256cdfd48ce5f65b72b68dc54ac5c40e2878e07195dd87fb2b582c0e` |
| `verus-0.2026.11.22.1ce6a59-arm64-win.zip` | `57625f016b71cbe72f758edeb6080e33a3942eab9b3427bb0e4fd58e171cbfd9` |

Download URLs have the form
`https://github.com/verus-lang/verus/releases/download/release/<version>/verus-<version>-<platform>.zip`.
The zip contains `cargo-verus`, so the crates.io `cargo-verus 0.0.0`
placeholder is never installed ([research/verus.md](research/verus.md)).
Installing the toolchain and the release on the development machine
needs the user's go-ahead
([Q3](open-questions.md)).

### Updating Verus

**Decided** in outline by [D1](architecture.md#decision-records) (one
commit moves Verus, `vstd` and the toolchain together); the steps are
**proposed**. A Verus update is its own pull request, containing nothing
else.

1. Pick a weekly release. Read its toolchain from the release's
   `version.json` and its `vstd` version from cargo-verus's toolchain
   manifest for that release.
2. Read the upstream changelog and the migration documents
   (`source/docs/migration-*.md`) between the old and new commits. Two
   breaking changes in 2026 (mutable references in `ensures`, iterator
   specs) show that proofs written against an older release can stop
   parsing.
3. In one commit, change:
   - the root `rust-toolchain.toml`, if the toolchain changed;
   - the `vstd` pin in both workspaces;
   - both `Cargo.lock` files (`cargo update -p vstd` in the root and in
     `tor/`);
   - the release name and SHA-256 table in CI and in this document;
   - the pin table above.
4. If the toolchain changed, check that matrix-sdk, arti and
   gpui-component still build on it, as
   [D1](architecture.md#decision-records) requires. A Verus release that
   moves to a toolchain the application stack cannot use is skipped
   until the stack catches up.
5. Run the full CI. Fix proofs that broke without weakening any
   `ensures` or strengthening any `requires`
   ([Proof maintenance](#proof-maintenance)).
6. Record the new verification times, so a slowdown is visible in
   review.

Skipping releases is normal. kyubi updates Verus when it needs a fix or
a feature, or at least before each kyubi release, not weekly.

## Crate configuration

### Cargo.toml

**Decided** by the crate map (`verify = true` for `kyubi-core` and
`kyubi-socks`). The keys below are quoted from
[cargo_verus.md][cargo-verus-guide] at the release commit:

```toml
[package.metadata.verus]
verify = true
```

The `verus_only` cfg is set during verification only, so Rust's
`unexpected_cfgs` check warns about it. In a workspace the guide puts
the declaration in the root `Cargo.toml`:

```toml
[workspace.lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ['cfg(verus_only)'] }
```

For member crates the guide writes `[lints.rust] workspace = true`. The
Cargo reference's form is a top-level `[lints]` table with
`workspace = true` ([Cargo workspaces, the lints table][cargo-lints]);
kyubi uses Cargo's form. Both workspace roots carry the declaration,
because `tor/` is a separate workspace.

**Proposed.** Each verified crate adds `trusted_crates = ["vstd"]` to
its `[package.metadata.verus]`. cargo-verus then compiles `vstd` without
re-verifying it ([`subcommands.rs`][subcommands-rs] removes trusted
crates from the set to verify), which avoids spending CI time re-proving
a library that kyubi trusts anyway
([Trusted computing base](#trusted-computing-base)). The time saved has
not been measured.

### Metadata key names

cargo-verus parses `[package.metadata.verus]` with serde renames. In
[`metadata.rs`][metadata-rs] at the release commit the keys are
`verify`, `trusted_crates` (underscore), and the hyphenated `no-vstd`,
`is-vstd`, `is-core`, `is-builtin`, `is-builtin-macros` and
`fmt-as-rust`. The table in [`CARGO-VERUS.md`][cargo-verus-md] at the
same commit writes `no_vstd` and `is_vstd`; those spellings would not be
read. kyubi uses only `verify` and `trusted_crates`, but anyone adding
another key must copy it from `metadata.rs`, not from the documentation.

### The `verus_only` cfg

Verus sets `cfg(verus_only)` while verifying and leaves it unset in a
plain build. Its one legitimate use is guarding `use` items that import
spec-only names, which are erased in a plain build and would otherwise
fail to resolve. This form is quoted from [erasure.md][erasure], with
the guide's comment lines left out:

```rust
pub mod test_mod {
    #[cfg(verus_only)]
    use crate::ghost_mod::ghost_fn;
}
```

The guide also allows it on configuration attributes, such as
`#![cfg_attr(verus_only, verifier::loop_isolation(false))]`.

Any other use is **unsound**. The guide's caution says conditional
compilation under this cfg "can introduce unsoundness, breaking the
verification guarantees", because Verus verifies one body while the
compiler builds another. kyubi's rule (**proposed**): `cfg(verus_only)`
appears only on `use` items and on `cfg_attr(verus_only, verifier::...)`
attributes. A CI grep rejects any other occurrence in both verified
crates.

### Building without Verus

The guide says Verus-annotated crates build with plain `cargo build`
([cargo_verus.md][cargo-verus-guide]). In a plain build
`verus_builtin_macros` erases spec, proof and ghost code, and `vstd`'s
nightly features sit behind a cfg that plain builds do not set
([research/verus.md](research/verus.md)). This is documented, not yet
tested for kyubi: whether `kyubi-core` builds and tests with plain
`cargo` on 1.100.0, and how derives behave inside `verus!{}`, is
question [Q13](open-questions.md). The erasure job in [CI](#ci) settles
it.

Which build produces release binaries is open:
`cargo verus build --release` compiles the verified crates in the same
run that verified them, while plain `cargo build --release` trusts the
erasure macros to produce the verified code. Both are expected to work
on the [D1](architecture.md#decision-records) toolchain, but neither has
been run against the full workspace graph (see open-questions.md).

### Rust subset inside `verus!{}`

**Proposed** coding rules for both verified crates, from
[features.md][features] and
[research/verus.md](research/verus.md):

- No `async`, function pointers, `Pin`, std `Mutex` or `RwLock`, user
  `Drop`, `transmute`, destructuring assignment, I/O or printing.
- No closures with mutable captures; avoid `dyn` and `impl Trait` in
  public signatures. The API-safety check rejects `impl Trait` return
  types outright ([`safe_api.rs`][safe-api-rs]).
- Exec integers are fixed-width and overflow-checked by Verus; specs use
  `int` and `nat`. Geometry and weights are integers, never floats.
- Maps are `Vec`-backed or keyed by `String` or integer types. `HashMap`
  specs need `obeys_key_model::<K>()`, which vstd provides for `String`,
  `str`, integers, `bool` and some `Box` types, and a custom key type
  would need an assumption ([research/verus.md](research/verus.md)).
- No `Debug`, `Display` or serde derives inside `verus!{}` until
  [Q13](open-questions.md) is answered. The shell crates own all
  formatting and serialization.
- No `unsafe` code. With no public `unsafe fn`, the API-safety check
  reduces to "no public function has a `requires` clause".

## Trusted computing base

### What kyubi trusts

A verified property holds only as far as the following are correct. None
of them is proved by kyubi.

1. **The specifications themselves.** A proof shows the code meets its
   spec, not that the spec says what was meant. Each spec function
   carries a doc comment stating the requirement in prose, and the
   [property tests](#property-tests-in-the-shell) check the spec against
   independently written expectations.
2. **Verus and Z3.** `rust_verify`, its VIR and AIR encodings, and Z3
   4.16.0.
3. **rustc 1.100.0** code generation, and ghost erasure
   ([Q13](open-questions.md)).
4. **`vstd`.** Its specifications of `std` (`assume_specification`
   items) and its axioms. At the release commit, Verus treats
   assumptions inside `vstd` as allowed under `--no-cheating`
   (`assumptions_allowed` in [`well_formed.rs`][well-formed-rs] exempts
   `vstd` paths).
5. **The trusted module in each verified crate**, described next.
6. **The shell's use of decisions.** The core can only make a permission
   unforgeable; it cannot make the shell ask for one. Each component's
   "not proved" list names what the shell must do and how it is tested.

### One trusted module per verified crate

**Proposed.** Each verified crate has exactly one trusted module,
`src/trusted.rs`, declared at the crate root. Every
`assume_specification`, `external_body`, `external_type_specification`,
`axiom fn` and `assume` in the crate lives there. No other file may
contain them. The declaration form is quoted from [tcb.md][tcb]:

```rust
// lib.rs (crate root)
// Trusted models of the environment and external dependencies live here:
#[verus::trusted]
mod trusted;
```

Trusted code must be transitively closed within its crate: every local
item it references must also be trusted, so a change to untrusted code
cannot alter what the trusted code assumes ([tcb.md][tcb]).

The expected content of both trusted modules is **nothing**. The design
avoids every need for one: inputs are plain data, randomness arrives as
a seed argument, time is not read, and `vstd` already specifies the
`std` operations the components use. If a real need appears (for example
a `std` method that `vstd` does not specify), the item goes into
`trusted.rs` with a comment that names the upstream API, why it is
needed, and the test that exercises it.

Changes to `trusted.rs` need review by a second maintainer
(**proposed**: a CODEOWNERS entry for both files). A non-empty trusted
module is listed in this section with one line per item.

### No-cheating mode

**Proposed** for every CI run and every local "done" check from the
first commit. `--no-cheating` rejects, anywhere not marked
`#[verus::trusted]`
([tcb.md][tcb]):

- `assume` and `admit`;
- `#[verifier::external_body]` on functions, including axioms;
- `assume_specification` and `#[verifier::external_fn_specification]`;
- `#[verifier::assume_termination]`;
- calls enabled by `externals_available_without_declaration`.

`#[verifier::external]` is not affected, because on its own it adds no
assumption.

At the release commit, `rust_verify` refuses to combine `--no-cheating`
with `--is-vstd` ([`config.rs`][config-rs] lists `--is-vstd` among the
flags "not allowed with `--no-cheating`"), and cargo-verus passes
`--is-vstd` to `vstd` and, by default, forwards every argument after
`--` to every `verify = true` package, `vstd` included
([`subcommands.rs`][subcommands-rs]). Read together,
`cargo verus verify -- --no-cheating` would fail while processing
`vstd`. kyubi therefore forwards Verus arguments to the root crates
only, with `--fwd-verus-args-to roots`. This conclusion comes from
reading the source; the first CI run confirms it (see
open-questions.md).

### API-safety check

The guide page [calling-verified-from-unverified.md][safe-api-guide]
names the flag `-V check-safe-api`. At the release commit the source
spells it **`-V check-api-safety`** ([`config.rs`][config-rs],
`EXTENDED_CHECK_API_SAFETY`), the tests use that spelling
([`safe_api.rs` tests][safe-api-tests]), and an unknown `-V` key is an
error ("unexpected extended option"). kyubi uses `-V check-api-safety`.

The option is marked "Experimental". Its implementation
([`vir/src/safe_api.rs`][safe-api-rs]) rejects a public, non-`unsafe`
exec function with a non-trivial `requires`, a provided trait method
with one, a trait-method implementation of a public trait whose
declaration has one, and any `impl Trait` return type. It does not check
type invariants or capability tokens; those rest on Rust's privacy
rules.

### Precondition-free public APIs

**Proposed.** The rules in
[How the shell uses the core](#how-the-shell-uses-the-core) apply.
Private functions inside a verified crate may have `requires` clauses
freely; the API-safety check looks only at public items.

Type invariants have two consequences the designs below account for. A
type invariant "applies to any exec object" and the type must have "no
fields public outside of the crate"
([reference-type-invariants.md][type-inv-ref]). The declaration form,
quoted from the same page, is:

```rust
impl X {
    #[verifier::type_invariant]
    spec fn type_inv(self) -> bool { ... }
}
```

Verus checks the invariant after every constructor, field assignment and
call that takes `&mut X`. It cannot be broken temporarily, and the page
adds: "This can often be worked around by taking mutable references to
the fields" ([same page][type-inv-ref]). Multi-step edits therefore
operate on an inner field that has no type invariant of its own, with
explicit private pre- and postconditions, and the invariant on the outer
type is re-established when the call returns. The layout tree shows the
pattern.

## Verified components

Conventions for this section:

- **Property IDs.** Each property has an ID such as `LT-3`. Proof
  functions carry the ID in their name
  (`lemma_lt3_split_adds_one_panel`) and in their doc comment. Property
  tests cite the same IDs.

- **Property 0**, where a component has one, covers its constructor.

- **Status.** A property backed by a decision record is marked with it.
  Everything else is proposed. A property whose exact statement depends
  on a rule another document owns states the rule as a named spec
  function and links the owner.

- **Sketches.** Spec signatures are unchecked sketches. Most omit
  bodies, end a signature with `;` where a body would go, and use names
  (`Rect`, `Facts`, `AccountSlot`) that the implementation defines.
  Postconditions on `&mut` parameters use the current form, quoted here
  from [migration-mut-ref.md][mut-ref]: `*old(x)` is the entry value and
  `*final(x)` the updated value.

  ```rust
  fn test(a: &mut u8)
      requires *a < 255,
      ensures *final(a) == *old(a) + 1
  {
      *a = *a + 1;
  }
  ```

  A bare `*x` in an `ensures` clause now means the entry value. Agents
  trained on older Verus get this wrong.

- **Effort** figures are estimates: exec lines, proof lines (specs,
  lemmas and hints together, at the 3x to 5x ratio from
  [Expected scale](#expected-scale)), and engineer-weeks for someone
  already fluent in Verus. They have not been validated.

### 1. Layout tree

**Purpose.** The workspace of each window is a layout tree
([D8](architecture.md#decision-records),
[ui-and-keyboard.md](ui-and-keyboard.md#the-layout-tree)): splits with
an axis, two or more children and integer weights, and tab groups
holding an ordered list of panels with one active. Every panel lives in
exactly one tab group. `kyubi-ui` reconciles the tree into GPUI
entities; the tree, not gpui-component's dock widgets, is the source of
truth.

**Exec data structure.** A flat arena with generational IDs (decided,
[D8](architecture.md#decision-records)). A flat arena rather than a
`Box` tree follows the Atmosphere result that a flat page table verified
at a 4.3:1 ratio against 13.3:1 for a recursive one
([research/verus.md](research/verus.md)).

*Unchecked sketch:*

```rust
pub struct NodeId { index: u32, generation: u32 }
pub struct PanelId { raw: u64 }
pub enum Axis { Horizontal, Vertical }

enum Node {
    Split { parent: Option<NodeId>, axis: Axis, children: Vec<NodeId>, weights: Vec<u32> },
    Tabs { parent: Option<NodeId>, panels: Vec<PanelId>, active: usize },
}

struct Slot { generation: u32, node: Option<Node> }

struct Arena {
    slots: Vec<Slot>,
    free: Vec<u32>,
    root: NodeId,
    focus: PanelId,
    next_panel: u64,
}

pub struct Layout { arena: Arena }

impl Layout {
    #[verifier::type_invariant]
    spec fn inv(self) -> bool { self.arena@.wf() }
}
```

The core allocates `PanelId`s from a counter, so uniqueness holds by
construction; the shell maps each `PanelId` to its GPUI entity and its
context. Counter exhaustion returns an error instead of wrapping. Edits
are methods on `Layout` that call private `Arena` functions taking
`&mut self.arena`, which carry `requires` and `ensures` on `wf()`;
`Layout`'s type invariant is re-established when they return.

**Spec model.** `Arena` implements `View` as a `LayoutModel`.

*Unchecked sketch:*

```rust
pub struct LayoutModel {
    pub nodes: Map<NodeId, NodeModel>,
    pub root: NodeId,
    pub focus: PanelId,
}

pub enum NodeModel {
    Split { parent: Option<NodeId>, axis: Axis, children: Seq<NodeId>, weights: Seq<nat> },
    Tabs { parent: Option<NodeId>, panels: Seq<PanelId>, active: nat },
}

impl LayoutModel {
    pub open spec fn panels(self) -> Set<PanelId>;          // union of every tab group's panels
    pub open spec fn group_of(self, p: PanelId) -> NodeId;   // the tab group holding p
    pub open spec fn depth(self, n: NodeId) -> nat;          // steps from n to the root
    pub open spec fn wf(self) -> bool;                       // WF-1 to WF-8 below
    pub open spec fn rects(self, area: Rect) -> Map<NodeId, Rect>;
}
```

**Well-formedness** (`wf`, the type invariant):

- WF-1. The root is in `nodes` and has no parent.
- WF-2. Every non-root node has a parent in `nodes`, and appears exactly
  once among that parent's children.
- WF-3. Every child listed by a split is in `nodes` and names that split
  as its parent.
- WF-4. The parent relation is acyclic: `depth` is defined for every
  node and is less than the number of nodes.
- WF-5. Every split has at least two children, one weight per child,
  every weight at least `MIN_WEIGHT`, and weights summing to
  `WEIGHT_TOTAL`.
- WF-6. Every tab group has at least one panel, and `active` indexes one
  of them.
- WF-7. Every `PanelId` appears in at most one tab group, at most once;
  `panels()` is non-empty.
- WF-8. `focus` is in `panels()`. Every `NodeId` in the model resolves
  to a live slot whose generation matches; free slots hold no node.
- WF-9. Every live `PanelId` is below `next_panel`, so the next
  allocated ID is fresh.

`MIN_WEIGHT` and `WEIGHT_TOTAL` are constants owned by
[ui-and-keyboard.md](ui-and-keyboard.md#the-layout-tree) (proposed
defaults: 1 and 10,000). Whether a window may hold zero panels is also
owned there. This design assumes it may not: closing the last panel
returns an error and the UI shows its empty state some other way (see
open-questions.md).

**Properties to prove.**

- LT-0. Every public constructor (`Layout::single()`, one panel) returns
  a well-formed layout. With the type invariant, this and LT-1 are proof
  obligations Verus raises automatically.
- LT-1. Every edit (`split`, `close`, `move`, `swap`, `resize`,
  `focus_move`, and `set_active`) leaves the layout well formed
  ([D8](architecture.md#decision-records)).
- LT-2. Every edit that returns an error leaves the layout unchanged.
- LT-3. `split(p, axis, side)` succeeds only if `p` is a panel, and then
  adds exactly one panel: the new panel set is the old set plus one
  fresh `PanelId`, which is returned and focused.
- LT-4. `close(p)` on a panel of a layout with two or more panels
  removes exactly `p`: the new panel set is the old set minus `p`. No
  other panel is lost ([D8](architecture.md#decision-records)). A split
  left with one child is replaced in its parent by that child. If `p`
  had focus, focus moves to a panel chosen by a stated rule (the next
  active panel in the same tab group, else the nearest tab group in tree
  order).
- LT-5. `move(p, target_group, index)` leaves the panel set unchanged
  and puts `p` in `target_group` at `index`. The source group, if
  emptied, is removed as in LT-4.
- LT-6. `swap(a, b)` leaves the panel set unchanged and exchanges the
  tab group and position of `a` and `b`.
- LT-7. `resize(split, child, delta)` changes only that split's weights,
  keeps their sum at `WEIGHT_TOTAL` and every weight at least
  `MIN_WEIGHT`, and clamps rather than fails when `delta` would break a
  bound.
- LT-8. `focus_move(dir)` is total. It either returns `None` and leaves
  the layout unchanged, or sets focus to `q` and returns `Some(q)`,
  where `q` is in the panel set, `q` is not the focused panel, and `q`'s
  tab group lies in direction `dir` from the focused tab group in
  `rects`. It never changes the tree's structure. Among candidates it
  picks by a stated rule (largest overlap on the cross axis, then
  smallest coordinate, then smallest `NodeId`), so the result is a
  function of the tree alone. Geometry is the tree's own integer
  geometry, not pixels ([D8](architecture.md#decision-records)).
- LT-9. `rects(area)` for an area at least the minimum size: the
  rectangles of the tab groups lie within `area` and are pairwise
  disjoint, and along each split's axis the children's extents sum to
  the split's extent. All arithmetic is on integers, with remainders
  assigned to the last child.
- LT-10. Stale or unknown IDs (wrong generation, freed slot, absent
  panel) make every edit return an error, never act on another node.
- LT-11. Edits never change any panel's identity: a `PanelId` present
  before and after an edit refers to the same panel (the shell's entity
  map stays valid).
- LT-12. `Layout::from_parts(nodes, root, focus)`, used to restore a
  saved layout, returns `Ok` exactly when its input satisfies WF-1 to
  WF-8. It sets `next_panel` to one more than the largest `PanelId`
  present, which establishes WF-9.

*Unchecked sketch* of one edit's contract:

```rust
pub fn close(&mut self, p: PanelId) -> (r: Result<(), CloseError>)
    ensures
        r is Ok ==> (*final(self))@.panels() == (*old(self))@.panels().remove(p),
        r is Err ==> (*final(self))@ == (*old(self))@,
```

**Not proved.** That the GPUI reconciliation renders the tree
faithfully; pixel rounding when integer units become pixels;
drag-and-drop and mouse gestures; the keymap that maps keys to edits;
the serialization format of saved layouts (only that restoring checks
well-formedness, LT-12); and that the focus rule matches what users
expect (a property test with hand-drawn layouts from ui-and-keyboard.md
checks it). A normal form, such as "no split has a child split on the
same axis", is not part of `wf`; adding it later is a strengthening.

**Effort.** 700 to 1,000 exec lines; 2,500 to 5,000 proof lines; 5 to 8
weeks. The inductive invariant (WF-2 to WF-4 under `close` with
promotion, and `move` between groups) is the hard part and needs a
human-written skeleton.

### 2. Settings resolver

**Purpose.** The resolver combines a setting's values across scopes into
the one effective value for a context
([D9](architecture.md#decision-records),
[configuration.md](configuration.md#scopes)). The scopes, in increasing
precedence, are `default`, `application`, `profile`, `account`, `space`,
`room`, `session` and `policy`. Each setting has a max scope and a merge
kind (`replace`, `deep-merge`, `union`, `tighten-only`), and scope files
may hold condition blocks such as `"[dm]"`. `kyubi-settings` parses the
files, validates them against the schema and converts them into the
resolver's layer model; the resolver decides.

The security reason to verify it: room state and space membership are
controlled by other users (a space admin can attach any room to a space,
[research/config.md](research/config.md)). The resolver must guarantee
that such state cannot change settings that were meant to be set only at
broader scopes, such as network policy or key sharing.

**Exec data structure.** *Unchecked sketch:*

```rust
pub enum Scope { Default, Application, Profile, Account, Space, Room, Session, Policy }
pub enum MergeKind { Replace, DeepMerge, Union, TightenOnly }
pub enum Value { Bool(bool), Int(i64), Str(String), List(Vec<Value>), Map(Vec<(String, Value)>) }

pub struct SettingMeta {
    max_scope: Scope,
    merge: MergeKind,
    order: Vec<Value>,        // tighten-only: values from safest to least safe
    default: Value,
}

pub struct Layer {
    scope: Scope,
    space_depth: u8,                  // position in the space chain, outermost first
    block: Option<Vec<Condition>>,    // None for plain values, Some for a condition block
    entries: Vec<(String, Value)>,
}

pub struct LayerStack { layers: Vec<Layer> }   // sorted by the core, type invariant

pub struct Resolved { value: Value, source: Option<LayerRef>, ignored: Vec<Ignored> }

pub fn resolve(stack: &LayerStack, key: &str, meta: &SettingMeta, facts: &Facts) -> (r: Resolved)
    ensures r@ == spec_resolve(stack@, key@, meta@, facts@);
```

`LayerStack::new(layers)` sorts the layers itself, so the result cannot
depend on the order the shell supplied them in. `String` keys keep
`HashMap` usable without assumptions if a later index needs one.

**Spec model.** `LayerStack` views as `Seq<LayerModel>` in application
order; `LayerModel` views its entries as `Map<Seq<char>, ValueModel>`.
`spec_resolve` is written as a fold over that sequence. Three spec
functions encode rules that [configuration.md](configuration.md) owns;
their definitions below are the proposed defaults:

- `applicable(layer, meta)`: the layer counts for this setting. Default
  reading: `default`, `session` and `policy` layers always count;
  `application` to `room` layers count when their scope is not narrower
  than `meta.max_scope`.
- `block_applies(layer, meta, facts)`: a condition block's conditions
  hold for the context, and the setting may be set in condition blocks.
  Condition facts come from room state, so the proposed rule treats them
  as room-scope input: a condition block may set a setting only if its
  max scope is `room` (see open-questions.md).
- `locked(stack, key)`: the policy layer defines the key.

**Properties to prove.**

- SR-0. `LayerStack::new` returns `Ok` exactly when no two layers share
  `(scope, space_depth, block)` and no layer defines a key twice. The
  result is sorted scope-major (SR-7).
- SR-1. Precedence. For `replace`: if an applicable layer defines the
  key, the result is the value of the highest such layer; otherwise it
  is `meta.default`. For `deep-merge`: at every path inside nested maps,
  the value is that of the highest applicable layer defining the path,
  and a non-map value replaces a map. For `union`: the result is the
  applicable layers' lists concatenated in precedence order, with later
  duplicates of an element removed.
- SR-2. Scope non-interference (the key security property). For a
  setting with max scope `s`, two stacks that differ only in layers
  narrower than `s`, or only in condition facts when the setting may not
  be set in condition blocks, resolve to the same value. In particular,
  nothing in a room's state, its space chain or its condition blocks can
  change an `application` or `account` setting.
- SR-3. Tighten-only. Unless the key is locked by policy (SR-4), the
  result is no less safe than any applicable layer's value in
  `meta.order`, and it is one of those values or the default. A narrower
  value that would loosen is not applied and is listed in `ignored` with
  its layer, so the UI can show a diagnostic (glossary, *merge kind*).
- SR-4. Policy dominance. If `locked(stack, key)`, the result is the
  policy layer's value whatever the other layers hold and whatever the
  merge kind. This lock semantics is proposed; configuration.md owns it.
- SR-5. Edit and reset correctness. After a `Set(s, key, v)` edit
  applied to layer `s` with `merge = replace`, if layer `s` is
  applicable and no higher applicable layer defines the key, the result
  is `v`. After `Remove(s, key)`, the result equals the result for the
  stack with that one entry deleted, which is the next-lower defining
  layer's value or the default. Edits to one key never change the result
  for another key.
- SR-6. Primary-parent chain selection. Given a room and the space graph
  as the shell observed it (candidate parents with their pinned,
  canonical, validity and joined-by-this-account flags and the user's
  sidebar order), `space_chain` returns the chain of spaces whose layers
  apply, using the primary-parent rule from
  [research/config.md](research/config.md) (user-pinned parent, then
  valid canonical parents by lowest room ID, then joined spaces in
  sidebar order, then lowest room ID). It terminates; it is a function
  of the graph alone and does not depend on the order candidates are
  listed in; it contains no duplicates and never the room itself; its
  length is at most `DEPTH_CAP` (proposed 8); each element is a parent
  candidate of the element before it.
- SR-7. Condition-block ordering. Layers apply scope-major: every layer
  of a scope precedes every layer of a higher-precedence scope. Within a
  scope, plain values apply first, then single-condition blocks, then
  combined blocks, with ties broken by the sorted list of condition
  names. The space chain applies outermost first.
- SR-8. Source attribution. `source` names the layer whose value was
  returned (for `replace` and `tighten-only`), and the layers listed as
  overridden are exactly the other applicable layers that define the
  key. The UI's "Overridden by" text comes from this.
- SR-9. Storage-order independence. `resolve` gives the same result for
  every permutation of the layers passed to `LayerStack::new`.
- SR-10. Totality. `resolve` never panics, and deep-merge recursion
  terminates (decreasing on value size).

*Unchecked sketch* of the non-interference lemma:

```rust
proof fn lemma_sr2_non_interference(a: StackModel, b: StackModel, key: Seq<char>, meta: MetaModel, f: Facts)
    requires
        agree_at_or_above(a, b, meta.max_scope),
    ensures
        spec_resolve(a, key, meta, f) == spec_resolve(b, key, meta, f),
```

**Not proved.** File discovery, parsing, schema validation and lossless
editing in `kyubi-settings`; the conversion from parsed values into
`Value`; that `kyubi-settings` builds the right stack for a context (the
right account file, the right room table); that each setting's metadata
(max scope, merge kind, order) is the right choice, which is a review
question for each `#[derive(Setting)]`; that the space graph the shell
observed matches the homeserver's; file watching; and display in the
settings editor.

**Effort.** 400 to 700 exec lines; 1,500 to 3,000 proof lines; 3 to 5
weeks. SR-2 and SR-9 are relational (two runs compared) and are the most
work; SR-1, SR-3 and SR-4 are direct from the fold.

### 3. Key-share policy

**Purpose.** R4's "sharing session keys" is read as making Megolm room
keys that one local account holds usable by another, where both are
members of the room
([Q1](open-questions.md)).
[D12](architecture.md#decision-records) makes the in-process copy opt-in
and local, and allows it only when the verified policy says so: both
accounts joined, the session marked `shared_history`, and the user opted
in for that account pair and room or space. The policy decides; the
copying is matrix-sdk's file export and import, executed by
`kyubi-matrix`
([accounts-and-crypto.md](accounts-and-crypto.md#sharing-room-keys-between-own-accounts),
[Q15](open-questions.md)).

The spec defines a session as shareable when, among other cases, its
keys arrived in an `m.room_key` with `shared_history` set to true, or it
was created while history visibility was `shared` or `world_readable`
([spec v1.19, Shareable encryption sessions][spec-shareable]). The
policy relies on the flag matrix-sdk records; it does not recompute it.

**Exec data structure.** *Unchecked sketch:*

```rust
pub enum NetworkKind { Direct, Proxy, Tor, TorExternal }

pub struct AccountInfo {
    acct: AcctId,              // the local acct-id
    owner_confirmed: bool,     // the user confirmed this account is theirs
    network: NetworkKind,
    isolated: bool,
    joined: Vec<RoomId>,       // rooms this account is joined to, from its sync state
}

pub struct SessionInfo { session_id: String, room: RoomId, shared_history: bool }

pub struct ShareRequest {
    from: AcctId,
    to: AcctId,
    room: RoomId,
    covering_spaces: Vec<RoomId>,   // spaces in the room's chain (SR-6) as seen by `to`
    sessions: Vec<SessionInfo>,
}

pub enum OptInTarget { Room(RoomId), Space(RoomId) }
pub struct OptIn { from: AcctId, to: AcctId, target: OptInTarget, linkability_ack: bool }

pub struct KeySharePolicy { opt_ins: Vec<OptIn>, epoch: u64 }   // type invariant

pub struct ShareGrant {          // capability token: private fields, no Clone
    from: AcctId, to: AcctId, room: RoomId, session_ids: Vec<String>, epoch: u64,
}

impl KeySharePolicy {
    pub fn new() -> Self;                                  // no opt-ins
    pub fn add_opt_in(&mut self, o: OptIn);
    pub fn revoke(&mut self, which: Revocation);           // bumps epoch
    pub fn decide(&self, accounts: &[AccountInfo], req: &ShareRequest)
        -> (r: Result<ShareGrant, Denial>)
        ensures r is Ok ==> spec_allowed(self@, accounts@, req@, r->Ok_0@);
    pub fn admits(&self, g: &ShareGrant) -> bool;          // still valid at this epoch
}
```

`RoomId` is the parsed type from component 4. `kyubi-matrix` builds
`AccountInfo` and `ShareRequest` from its actors' state, calls `decide`,
then calls `admits` immediately before the import and passes the grant's
session IDs as the export predicate. No key material passes through the
core.

**Spec model.** `KeySharePolicy` views as `(Set<OptInModel>, nat)`;
accounts view as `Map<AcctId, AccountModel>`; a grant views as its
fields with `session_ids` as a set. Two spec functions encode rules
owned elsewhere, with proposed definitions:

- `covers(opt_in, req)`: same ordered pair `(from, to)`, and the target
  is the room or one of `covering_spaces`. Opt-ins are directional;
  whether the UI always sets both directions together is owned by
  accounts-and-crypto.md (see open-questions.md).
- `isolation_forbids(a, b, opt_in)`: true if either account is marked
  isolated, or if either uses network policy `tor` or `tor-external` and
  the opt-in lacks `linkability_ack`. Owned by
  [privacy-and-security.md](privacy-and-security.md#tor) and
  accounts-and-crypto.md (see open-questions.md).

**Properties to prove.**

- KS-0. `KeySharePolicy::new()` holds no opt-ins, so with no user action
  every request is denied ([D12](architecture.md#decision-records)
  default off).
- KS-1. Locality and ownership. A grant names two different accounts,
  both present in the account snapshot (that is, local), both with
  `owner_confirmed`.
- KS-2. Membership. A grant for room R exists only if both accounts list
  R among their joined rooms in the snapshot
  ([D12](architecture.md#decision-records)).
- KS-3. Session filter. A grant's sessions are a subset of the request's
  sessions, and every one has `shared_history` true and belongs to room
  R ([D12](architecture.md#decision-records)). Sessions left out are
  returned in the denial or withheld list with a reason.
- KS-4. Opt-in. A grant exists only if some opt-in `covers` the request
  ([D12](architecture.md#decision-records)).
- KS-5. Network isolation. No grant exists where `isolation_forbids`
  holds for the pair and the covering opt-in.
- KS-6. Revocation. After `revoke` of an opt-in, an account or an
  account pair, `decide` denies every request that only the revoked item
  covered, and `admits` returns false for every grant issued before the
  revocation.
- KS-7. Anti-monotonicity. Removing an opt-in, an account, a joined
  room, an owner confirmation or a `shared_history` flag from the inputs
  never adds a session to any grant.
- KS-8. Token integrity. Every `ShareGrant` value satisfies its type
  invariant: a non-empty session list, `from != to`, and the epoch it
  was issued at. Only `decide` constructs one. (Unforgeability itself is
  Rust privacy plus the absence of `Clone`, not a Verus proof.)
- KS-9. Determinism. The decision is a function of the policy, the
  snapshot and the request, independent of the order of accounts,
  opt-ins and sessions in their vectors.
- KS-10. Totality. `decide`, `admits` and the mutators never panic, and
  the epoch counter's exhaustion is an error, not a wrap.

*Unchecked sketch* of the safety predicate:

```rust
pub open spec fn spec_allowed(p: PolicyModel, accts: Map<AcctId, AccountModel>,
                              req: RequestModel, g: GrantModel) -> bool {
    &&& g.from == req.from && g.to == req.to && g.room == req.room && g.from != g.to
    &&& accts.contains_key(g.from) && accts[g.from].owner_confirmed
    &&& accts.contains_key(g.to) && accts[g.to].owner_confirmed
    &&& accts[g.from].joined.contains(g.room) && accts[g.to].joined.contains(g.room)
    &&& exists|o: OptInModel| p.opt_ins.contains(o) && covers(o, req)
            && !isolation_forbids(accts[g.from], accts[g.to], o)
    &&& forall|s| g.sessions.contains(s) ==> req.sessions.contains(s)
            && s.shared_history && s.room == g.room
    &&& g.epoch == p.epoch
}
```

**Not proved.** That the snapshot is true: membership comes from each
account's sync state, which its homeserver controls and which may lag.
That `kyubi-matrix` calls `admits` before importing, and passes exactly
the grant's session IDs to `export_room_keys`; integration tests in
`kyubi-matrix` check both. The export and import mechanics, the
temporary file and its passphrase ([Q15](open-questions.md)). Whether
account B's key backup uploads imported sessions
([Q9](open-questions.md)). How imported sessions decrypt under strict
trust ([Q10](open-questions.md)). Timing correlation between accounts
([D11](architecture.md#decision-records)). The cryptography. That the
user understood the opt-in prompt. Whether `covering_spaces` reflects a
space the user meant: space membership is attacker-influenced, so a
space-level opt-in reaches rooms a space admin attached (see
open-questions.md).

**Effort.** 200 to 350 exec lines; 600 to 1,500 proof lines; 2 to 3
weeks.

### 4. Matrix identifier and URI parsers

**Purpose.** Parse untrusted text into typed identifiers before it
reaches ruma, matrix-sdk, settings tables or the redactor: identifiers
the user types or pastes, `matrix:` URIs handed over by the operating
system, links in messages, and room IDs used as keys in account scope
files. The redactor (component 6) reuses the same grammars as spec
functions.

The grammars come from the spec's appendices at v1.19:
[server names][spec-server-name], [user IDs][spec-user-ids] and
[historical user IDs][spec-historical], [room IDs][spec-room-ids],
[room aliases][spec-aliases], [event IDs][spec-event-ids] and the
[`matrix:` URI scheme][spec-matrix-uri]; and the client-server API's
[`mxc://` URIs][spec-mxc]. The transcription into spec functions, in
brief:

| Kind | Grammar as read in v1.19 |
|---|---|
| Server name | `hostname [ ":" port ]`; `port = 1*5DIGIT`; hostname is an IPv4 literal (four decimal numbers 0 to 255), `"[" 2*45IPv6char "]"`, or `1*255` of DIGIT, ALPHA, `-`, `.` |
| User ID, compliant | `"@" 1*(a-z / 0-9 / - . = _ / +) ":" server_name`, at most 255 bytes in total |
| User ID, historical | Clients MUST accept localparts of any non-surrogate code points except `:` and NUL, including the empty localpart |
| Room ID | `"!" opaque_id`, either with `":" server_name` (localpart excludes `:` and NUL) or, in newer room versions, without a domain; at most 255 bytes |
| Room alias | `"#" localpart ":" server_name`, localpart excludes `:` and NUL, at most 255 bytes |
| Event ID | `"$" opaque_id`, format by room version, at most 255 bytes including any domain |
| `mxc` URI | `mxc://<server-name>/<media-id>`, media ID only `A-Z a-z 0-9 _ -` |
| `matrix:` URI | `matrix:[//authority/]type/id[/type/id][?query][#fragment]` with types `u`, `r`, `roomid`, `e` (and the old `user`, `room`, `event` to be read as `u`, `r`, `e`); query items `action=join|chat` and `via=<server>` |

Parsing works on the bytes of a `&str`. Because UTF-8 never uses an
ASCII byte value inside a multi-byte character
([RFC 3629, section 1][rfc3629]), checks for `:`, NUL and the ASCII
grammar characters on bytes give the same answer as checks on code
points, and splitting at an ASCII byte splits at a character boundary.
vstd relates `str::as_bytes` to a spec byte sequence
(`b@ == s.spec_bytes()` in [`string.rs`][vstd-string]); whether it has
the lemma that an ASCII byte position is a character boundary has not
been checked.

**Exec data structure.** One struct per kind with private fields holding
the original string and the split offsets:
`UserId { raw: String, colon: usize, compliant: bool }`, `RoomId`,
`RoomAlias`, `EventId`, `ServerName`, `MxcUri`, and
`MatrixUri { segments: Vec<Entity>, action: Option<Action>, via: Vec<ServerName> }`.
Each has `parse(&str) -> Result<Self, IdError>` and `as_str()` or
`format()`.

**Spec model.** One `spec fn` predicate per grammar over `Seq<u8>`
(`server_name_ok`, `user_id_compliant`, `user_id_acceptable`, and so
on), and each type's view is its byte sequence plus its components.

*Unchecked sketch:*

```rust
pub open spec fn user_id_char(b: u8) -> bool {
    (b'0' <= b && b <= b'9') || (b'a' <= b && b <= b'z')
        || b == b'-' || b == b'.' || b == b'=' || b == b'_' || b == b'/' || b == b'+'
}

pub fn parse_user_id(s: &str) -> (r: Result<UserId, IdError>)
    ensures
        r is Ok <==> user_id_acceptable(s.spec_bytes()),
        r is Ok ==> r->Ok_0.compliant() == user_id_compliant(s.spec_bytes()),
```

**Properties to prove.**

- ID-1. Soundness. For each kind, `parse` returns `Ok` only if the input
  satisfies that kind's grammar predicate. Each predicate is the spec
  grammar from the table above plus kyubi's stated restrictions: ports
  at most 65535 (ID-7) and no NUL in opaque event and room IDs (below).
- ID-2. Completeness. For each kind, every input satisfying the grammar
  predicate parses. With ID-1, `parse` decides the predicate exactly, so
  it rejects a spec-valid identifier only where a listed kyubi
  restriction does.
- ID-3. Totality. No parser panics or indexes out of bounds on any
  input.
- ID-4. Length limits. Accepted user IDs, room aliases, event IDs and
  room IDs are at most 255 bytes.
- ID-5. Exact decomposition. For an accepted user ID, alias or room ID
  with a domain, the sigil, the localpart, `:` and the server name
  concatenate to the input, and the split is at the first `:` (the
  localpart cannot contain one).
- ID-6. Compliance flag. `UserId::compliant()` is true exactly when the
  input meets the strict grammar. The UI warns before creating anything
  addressed to a non-compliant ID; parsing still accepts it, as the spec
  requires.
- ID-7. Server names. An accepted IPv4 literal has four octets each at
  most 255. kyubi additionally rejects ports above 65535 (a kyubi
  choice; the grammar allows five digits).
- ID-8. `mxc`. `MxcUri::parse` accepts exactly `"mxc://"`, a server
  name, `"/"` and a non-empty media ID over `A-Z a-z 0-9 _ -`.
- ID-9. `matrix:` URIs. Accepted URIs have a supported type sequence
  (`u`, `r`, `roomid`, or `roomid` followed by `e`; `r` followed by `e`
  is accepted and flagged deprecated). Each identifier is
  percent-decoded and then accepted by the matching identifier parser,
  and the decoded bytes are valid UTF-8. `via` values are server names.
  Unknown custom query items are ignored.
- ID-10. Identifier round trip. For every accepted identifier `x`,
  `parse(x.as_str()) == Ok(x)`, and `as_str()` returns the input
  unchanged.
- ID-11. URI round trip. For every value `u`,
  `MatrixUri::parse(u.format()) == Ok(u)`. The reverse (formatting a
  parsed URI gives back the input) holds only for inputs in canonical
  percent-encoding and is not claimed in general.

Event IDs and domain-less room IDs are checked only for sigil,
non-emptiness and length. kyubi additionally rejects NUL in them (a
proposed kyubi choice, to be checked against the room-versions
specification before implementation).

**Not proved.** Room-version-specific formats such as the encoding of
hash-based event IDs; that a server agrees an identifier exists; RFC
3513 validity of IPv6 literals beyond the grammar's character set;
internationalised domain names; `matrix.to` links (a later addition);
agreement with ruma's parsers, which a differential property test
checks.

**Effort.** 500 to 800 exec lines; 1,500 to 3,000 proof lines; 3 to 5
weeks. Byte-level grammar proofs are routine but long; ID-2 and ID-11
dominate.

### 5. Device-name generator

**Purpose.** [D7](architecture.md#decision-records): the default device
display name is `kyubi`, and a user who wants to tell devices apart may
pick a name from the verified generator. Device display names are
publicly visible ([spec v1.19, device management][spec-devices]), so the
generator must be unable to emit a hostname, an OS user name or an MXID.
Proving that the output is drawn only from fixed word lists is easier
and stronger than proving the absence of PII substrings
([research/verus.md](research/verus.md)).

**Exec data structure.** Two constant word lists in
`kyubi-core::device_name` (`FIRST: [&[u8]; N]`, `SECOND: [&[u8]; M]`)
and `pub fn generate(seed: u64) -> String`. The shell draws the seed
from the OS random number generator. The output format (proposed:
`first-second`, lowercase ASCII) and the word lists are owned by
[privacy-and-security.md](privacy-and-security.md).

**Spec model.** `spec fn language() -> Set<Seq<u8>>` = every
`f + "-" + s` with `f` in `FIRST` and `s` in `SECOND`.

**Properties to prove.**

- DN-1. Language. For every seed, `generate(seed)@` is in `language()`.
- DN-2. Alphabet. Every byte of the output is in `a-z` or is `-`. Proved
  for the constant word lists themselves, for example with
  `assert(...) by (compute)` over the constants (unchecked: whether
  `compute` mode handles the arrays as written).
- DN-3. Length. The output is at most `max(FIRST) + 1 + max(SECOND)`
  bytes.
- DN-4. Coverage. Every element of `language()` is produced by some
  seed.
- DN-5. Totality. `generate` never panics.

The function's only input is the seed. That it cannot read the hostname
or any account data is a fact about its signature and the crate's lack
of I/O, not a proof.

**Not proved.** That the words are inoffensive and non-identifying
(reviewed by hand); seed quality and uniformity of the distribution;
that the shell sends this string and not another; that the homeserver
keeps the name, including after OAuth login ([Q12](open-questions.md)).

**Effort.** 50 to 100 exec lines; 100 to 300 proof lines; 2 to 4 days.

### 6. Log redactor

**Purpose.** Logs must not carry MXIDs, room IDs, other identifiers or
secrets ([privacy-and-security.md](privacy-and-security.md)). The
shell's log writer passes every formatted record through `redact` before
it reaches a file or a terminal.

**Exec data structure.** `pub fn redact(input: &[u8]) -> Vec<u8>`, a
single left-to-right scan. At each position it tries each pattern and
takes the leftmost, longest match, emits that pattern's placeholder, and
continues after the match. The patterns are the identifier grammars from
component 4 (broad forms, including historical user IDs) and secret
patterns such as bearer tokens and `access_token=` query values. The
categories, placeholders and secret patterns are owned by
privacy-and-security.md (see open-questions.md); the proposed
placeholders are short ASCII strings such as `[user]` and `[room]`.

**Spec model.**
`spec fn next_match(s: Seq<u8>, i: nat) -> Option<(nat, nat, Kind)>`
(leftmost, longest), and `spec fn spec_redact(s) -> Seq<u8>` defined by
recursion on the scan position.

**Properties to prove.**

- LR-1. Functional correctness. `redact(input)@` equals
  `spec_redact(input@)`, truncated as in LR-5.
- LR-2. Coverage. For every match the scan finds, the output holds that
  kind's placeholder in its place, and no byte of the matched span is
  copied to the output.
- LR-3. Preservation. Bytes outside matches are copied unchanged and in
  order, so redacted logs stay readable.
- LR-4. No residue (stretch goal). `spec_redact` is idempotent: the
  output contains no match. This holds only if placeholders and their
  neighbours cannot combine into a new match, so it constrains the
  placeholder design.
- LR-5. Bounded output. The output is at most `MAX_RECORD_BYTES`
  (proposed 16 KiB). Truncation is applied after redaction, so a cut can
  never expose part of a matched span, and a truncated record ends with
  a fixed marker.
- LR-6. Totality. `redact` never panics on any bytes, including invalid
  UTF-8.

**Not proved.** That the pattern list catches every kind of PII: display
names, room names and message bodies have no pattern and must never be
logged, which is a shell rule enforced by review and tests. That every
log path uses the redactor, including panic messages and third-party
crates' log records. Running time (Verus proves termination, not
complexity); a benchmark covers it.

**Effort.** 300 to 500 exec lines; 1,000 to 2,500 proof lines; 3 to 4
weeks, after component 4.

### 7. kyubi-socks

**Purpose.** `kyubi-tor` accepts SOCKS5 connections from kyubi's
per-account HTTP clients on a loopback port and maps each connection's
username and password to that account's isolated arti client
([D5](architecture.md#decision-records),
[D6](architecture.md#decision-records),
[research/tor-privacy.md](research/tor-privacy.md)). Another local
process must not be able to borrow an account's circuits. The subset
accepted: SOCKS version 5, method `X'02'` username/password only,
command `CONNECT` only, address types IPv4, domain name and IPv6. The
message formats are from [RFC 1928][rfc1928] and
[RFC 1929][rfc1929]:

| Message | Fields (bytes) |
|---|---|
| Method selection | `VER` (1, `X'05'`), `NMETHODS` (1), `METHODS` (1 to 255) |
| Username/password request | `VER` (1, `X'01'`), `ULEN` (1), `UNAME` (1 to 255), `PLEN` (1), `PASSWD` (1 to 255) |
| Connect request | `VER` (1), `CMD` (1, `CONNECT` is `X'01'`), `RSV` (1, `X'00'`), `ATYP` (1: `X'01'` IPv4, `X'03'` domain, `X'04'` IPv6), `DST.ADDR` (4, or 1 length octet plus that many, or 16), `DST.PORT` (2, network order) |

**Exec data structure.** A sans-I/O pull parser: the async shell asks
how many bytes the parser needs next, reads exactly that many, and feeds
them in.

*Unchecked sketch:*

```rust
pub struct CredentialMap { entries: Vec<(Vec<u8>, Vec<u8>, AccountSlot)> }   // type invariant
pub struct Handshake { state: State }
pub struct Authorized { account: AccountSlot, host: Target, port: u16 }    // capability token

pub enum Step {
    Need(u16),                     // read exactly this many bytes next
    Reply(Vec<u8>),                // write these bytes, then continue
    Connect(Authorized),           // open the stream through this account's client
    Close(Vec<u8>),                // write these bytes, then close
}

impl Handshake {
    pub fn new() -> Self;
    pub fn feed(&mut self, bytes: &[u8], creds: &CredentialMap) -> Step;
}
```

**Spec model.** The handshake views as a state in a small state machine,
plus the sequence of bytes consumed so far. `CredentialMap` views as
`Map<(Seq<u8>, Seq<u8>), AccountSlot>`.

**Properties to prove.**

- SX-1. Declared lengths. Every `Need(n)` asks for a fixed header size
  or a length the peer declared (`NMETHODS`, `ULEN`, `PLEN`, the domain
  length octet), never more. `feed` with a slice of the wrong length
  returns `Close` without reading it.
- SX-2. Bound. A complete handshake consumes at most 1,032 bytes: 257
  for method selection, 513 for authentication, 262 for the request.
- SX-3. Authorisation. `Connect(a)` is returned only if the received
  username and password are an entry of the credential map, and
  `a.account` is that entry's account.
- SX-4. Map construction. `CredentialMap::new(entries)` returns `Ok`
  exactly when usernames are pairwise distinct, accounts are pairwise
  distinct, and every username and password is 1 to 255 bytes. So each
  credential maps to at most one account.
- SX-5. Order. `Connect` happens only after the client offered method
  `X'02'` and the parser replied with authentication status `X'00'`. If
  `X'02'` is not offered the reply is `X'05' X'FF'` and the connection
  closes. There is no path through method `X'00'` (no authentication).
- SX-6. Rejections. A command other than `CONNECT` closes with reply
  code `X'07'`; an address type other than `X'01'`, `X'03'` or `X'04'`
  closes with `X'08'`; a wrong version or a non-zero `RSV` closes;
  failed authentication closes with a non-zero status, as RFC 1929
  requires.
- SX-7. Target fidelity. The target host is the `DST.ADDR` bytes
  unchanged (a domain name is never resolved locally, keeping DNS at the
  proxy as [D6](architecture.md#decision-records) requires), and the
  port is the big-endian value of `DST.PORT`.
- SX-8. Totality and termination. `feed` never panics, and every
  handshake ends in `Connect` or `Close` within a fixed number of steps.

Credential comparison is written to touch every byte regardless of where
a mismatch occurs. Verus proves the comparison's result, not its timing.

**Not proved.** Timing side channels; that the listener binds only to
loopback; the async I/O and `copy_bidirectional` in `kyubi-tor`; arti's
isolation between `isolated_client` handles; the randomness of the
credentials; that `kyubi-net` uses the right credentials for each
account; the helper's stdout protocol.

**Effort.** 200 to 300 exec lines (the research estimate for the parser
is about 200, [research/tor-privacy.md](research/tor-privacy.md)); 600
to 1,500 proof lines; 2 to 3 weeks.

## Order of work

**Proposed.** Every function in a verified crate verifies from its first
commit. Code may land with weaker `ensures` (at first, only what Verus
checks by default: no overflow, no out-of-bounds indexing, termination),
and the functional properties are added later. Postconditions only ever
get stronger. This lets the shell build against a stable API while
proofs catch up.

```mermaid
flowchart LR
    p0["0. Plumbing<br/>pins, CI, empty trusted.rs,<br/>erasure job (Q13)"]
    sr["1. Settings resolver<br/>SR-0 to SR-10"]
    lt["2. Layout tree<br/>LT-0 to LT-12"]
    id["3. Identifier parsers<br/>ID-1 to ID-11"]
    ks["4. Key-share policy<br/>KS-0 to KS-10"]
    dn["5. Device names<br/>DN-1 to DN-5"]
    lr["6. Log redactor<br/>LR-1 to LR-6"]
    sx["7. kyubi-socks<br/>SX-1 to SX-8"]
    p0 --> sr --> lt
    p0 --> id --> ks
    sr --> ks
    id --> lr
    p0 --> dn
    p0 --> sx
```

0. **Plumbing first.** Pins, both trusted modules (empty), the CI jobs,
   and one trivial verified function per crate. The erasure job answers
   [Q13](open-questions.md) before anything depends on it.
1. **The settings resolver first among components.** Its data is
   sequences of maps, its main properties are functional correctness
   against a fold, and its security property (SR-2) is the one R5 and R7
   lean on most. It is the cheaper of the two candidates for "first real
   proof" and exercises the parts of the toolchain every later proof
   needs (`Seq` and `Map` models, `View`, type invariants, a relational
   lemma) on a problem whose spec is easy to state. The key-share policy
   later reuses its chain selection (SR-6).
2. **The layout tree second**, started as soon as the resolver's CI is
   green. The UI needs the layout tree early, so its API and exec code
   land first with safety-only `ensures`, and LT-1 to LT-12 follow while
   `kyubi-ui` builds against it. Starting here instead would front-load
   the hardest inductive invariant onto a team still learning the tool.
3. **Identifier parsers**, because the key-share policy and the redactor
   use their types and grammars.
4. **Key-share policy**, before
   [D12](architecture.md#decision-records)'s in-process copy is enabled
   in any build. Until its proofs pass, key sharing stays compiled out.
5. **Device-name generator**, small, any time before the first release
   ([D7](architecture.md#decision-records)).
6. **Log redactor**, after the parsers.
7. **kyubi-socks**, before Tor routing ships. It is independent of the
   others and can run in parallel from step 0.

## Property tests in the shell

A proof shows the code meets its spec. A property test checks that the
spec says what was intended, which is the one bug class proofs cannot
catch ([research/verus.md](research/verus.md)). The tests run the same
exec functions the proofs cover, built with plain `cargo`.

**Proposed: tests live in the consuming shell crates**, not in
`kyubi-core`, so the verified crates keep `vstd` as their only
dependency, and so the question of how cargo-verus treats test targets
never arises. `kyubi-socks` tests live in `kyubi-tor`.

| Component | Test crate | What the tests check, written independently of the spec |
|---|---|---|
| Settings resolver | `kyubi-settings` | Random layer stacks against a naive reference resolver written from configuration.md's prose; the worked examples in configuration.md as fixed cases; "a room-scope change never alters an account-only setting" as an executable check |
| Layout tree | `kyubi-ui` | Random edit sequences conserve the panel set and tile the area; hand-drawn layouts from ui-and-keyboard.md with expected `focus_move` answers |
| Key-share policy | `kyubi-matrix` | Scenario tables from accounts-and-crypto.md; an integration test that the executor calls `admits` and exports only the grant's sessions |
| Identifier parsers | `kyubi-matrix` | Differential testing against ruma's parsers on random and corpus inputs, with disagreements reviewed and recorded; the spec appendix's own examples |
| Device names | `kyubi-matrix` | Every output over many seeds is in the reviewed word lists |
| Log redactor | `kyubi` (the binary's log setup) | A corpus of realistic log lines with seeded identifiers and tokens; nothing seeded survives; placeholders stay readable |
| kyubi-socks | `kyubi-tor` | Handshake bytes recorded from reqwest's SOCKS5 client as fixtures; random and truncated inputs; a fuzz target on `feed` |

Each test names the property IDs it exercises. When a test and a proof
disagree about intent, the spec is wrong: fix the spec, re-prove, and
add the case as a fixed test.

## CI

**Proposed** job layout. Each verification job runs on Linux x86_64 and
Windows x86_64 (both first-tier in Verus's `INSTALL.md`, per
[research/verus.md](research/verus.md)).

| Job | Runs | Fails when |
|---|---|---|
| `verus-verify` | For the root workspace and for `tor/`: download the pinned zip, check SHA-256, put it on `PATH`, then `cargo verus verify` with `--no-cheating` and `-V check-api-safety` | Any proof fails, any assumption appears outside `trusted.rs`, or a public function has a `requires` |
| `verus-fmt` | `cargo verus fmt --check` in both workspaces, with verusfmt 0.7.4 on `PATH` | Formatting differs |
| `erasure` | Plain `cargo build` and `cargo test` of both workspaces on the same 1.100.0 toolchain, no Verus on `PATH` | Ghost code is not erased, or a shell crate cannot link the core ([Q13](open-questions.md)) |
| `pins` | A script that compares `rust-toolchain.toml`, both `vstd` pins, both lockfiles and the CI release name with the release's toolchain manifest | Any pin disagrees |
| `trust-audit` | A grep over both verified crates for `assume`, `admit`, `external_body`, `assume_specification`, `axiom`, `#[verus::trusted]` and `cfg(verus_only)` outside their allowed places | One appears elsewhere (a second check behind `--no-cheating`) |
| `verus-times` | `--time` output saved as an artifact | Never fails; reviewers compare it across pull requests |

*Unchecked sketch* of the `verus-verify` steps (POSIX shell, Linux; the
Windows job uses the same commands under PowerShell with
`Get-FileHash`):

```sh
V=0.2026.11.22.1ce6a59
curl -fsSLO "https://github.com/verus-lang/verus/releases/download/release/$V/verus-$V-x86-linux.zip"
echo "c955d5958877f4f907cce80aa996d4239a481984829d82e325938c7bf242b0db  verus-$V-x86-linux.zip" | sha256sum -c -
unzip -q "verus-$V-x86-linux.zip" -d "$RUNNER_TEMP/verus"
export PATH="$RUNNER_TEMP/verus/<unpacked directory>:$PATH"
rustup toolchain install 1.100.0  # the channel in rust-toolchain.toml
cargo verus verify --workspace --fwd-verus-args-to roots --check-toolchain -- --no-cheating -V check-api-safety
cargo verus verify --manifest-path tor/Cargo.toml --workspace --fwd-verus-args-to roots --check-toolchain -- --no-cheating -V check-api-safety
```

The argument split (cargo options before `--`, Verus options after) and
the `--fwd-verus-args-to` values `all`, `roots` and `deps` are from
[cargo_verus.md][cargo-verus-guide]; `--check-toolchain` checks that the
Verus and `vstd` versions match
([research/verus.md](research/verus.md)). `--fwd-verus-args-to roots` is
there because of the `--is-vstd` conflict described under
[No-cheating mode](#no-cheating-mode). With `--workspace`, the roots are
every member, but cargo-verus attaches Verus arguments only to packages
with `verify = true`.

`cargo verus verify --workspace` runs the whole root workspace graph,
GPUI and matrix-sdk included, through the Verus compiler wrapper, which
compiles unverified crates with the pinned rustc
([research/verus.md](research/verus.md)). If that proves slow or
fragile, the job narrows to `-p kyubi-core`, which compiles only `vstd`
and its dependencies. Which form CI keeps is settled by the first runs
(see open-questions.md).

**Windows.** Rust's MSVC target needs the MSVC linker, and Git for
Windows puts its coreutils `link` on `PATH`, where it can shadow
`link.exe` (seen on the development machine,
[research/verus.md](research/verus.md)). The Windows jobs run their
cargo steps under PowerShell rather than Git Bash, or put the MSVC tools
directory ahead of Git's `/usr/bin` on `PATH`, and print which `link`
resolves before building. Developers on Windows need the MSVC C++ build
tools, which needs the user's go-ahead
([Q3](open-questions.md)).

## Proof maintenance

**Proposed** rules for humans and coding agents working on the verified
crates.

1. **Never weaken a spec to pass a proof.** Do not remove or weaken an
   `ensures`, add or strengthen a `requires`, or change a spec
   function's meaning to make verification succeed. If a property is
   wrong, say so in the pull request, change the spec deliberately, and
   update the property list in this document in the same change.
   Reviewers diff every `spec fn`, `requires` and `ensures` against the
   base branch.
2. **Do not change exec behaviour silently.** A proof fix that changes
   what exec code does says so in the commit message.
3. **Keep the rlimit low.** The default is 10, roughly 2 seconds
   ([reference-attributes.md][attrs]). The global `--rlimit` is never
   raised in CI. A function may carry `#[verifier::rlimit(n)]` with `n`
   at most 30 and a comment saying why; above that, the proof is
   restructured. The guide's LLM chapter warns that some models set
   limits like 2000 and wait for hours
   ([llmforverusproof.md][llm-guide]).
4. **Restructure before raising limits.** The order when a proof times
   out: profile the quantifier triggers, add intermediate `assert`s,
   split the proof into lemmas
   ([breaking_proofs_into_pieces.md][split-proofs]), and only then
   consider the rlimit.
5. **Isolate flaky functions.** `#[verifier::spinoff_prover]` "Runs the
   verification of the given proof or exec function in a fresh SMT
   solver instance" ([reference-attributes.md][attrs]). That reduces
   instability from unrelated facts and lets slow functions verify in
   parallel, at some setup cost ([spinoff_prover.md][spinoff]).
6. **One lemma at a time.** Agents prove one function or lemma per task,
   then trim the proof once it verifies; LLM proofs run 2 to 3 times
   longer than needed ([llmforverusproof.md][llm-guide]). Inductive
   invariants, opaque specs and relational properties get a
   human-written skeleton first.
7. **Read vstd, do not guess.** Look up lemma names in `vstd` at the
   pinned commit; use `*final(x)` and `*old(x)` in postconditions; use
   the iterator API from `docs/migration-iterators.md`; restate
   preconditions inside loop invariants, since loops are isolated by
   default ([research/verus.md](research/verus.md)).
8. **Keep verification fast.** The whole of `kyubi-core` should verify
   in under a minute on a CI runner. A pull request that adds more than
   10 seconds explains why.

## Expected scale

Published Verus projects, as reported by their authors
([research/verus.md](research/verus.md)):

| System | Trusted lines | Proof lines | Exec lines | Proof/code | Verification time |
|---|---|---|---|---|---|
| IronKV port (SOSP'24) | 1,613 | 4,509 | 1,533 | 2.9 | 41 s on 1 core, 18 s on 8 |
| Node Replication (SOSP'24) | 369 | 5,237 | 736 | 7.1 | 17 s, 9 s |
| Page table (SOSP'24) | 1,117 | 5,329 | 400 | 13.3 | 63 s, 34 s |
| Mimalloc (SOSP'24) | 282 | 13,703 | 3,178 | 4.3 | 262 s, 55 s |
| Persistent log (SOSP'24) | 1,284 | 2,913 | 739 | 3.9 | 12 s, 6 s |
| Atmosphere (SOSP'25) | | about 20,100 | about 6,000 | 3.32 | 3m29s on 1 thread, 1m7s on 8 |

Atmosphere took under 2.5 person-years in total, about 1.5 of them on
verification. Its flat page table reached 4.3:1 against 13.3:1 for a
recursive one, which is the reason
[D8](architecture.md#decision-records)'s layout tree is an arena.

kyubi's estimate, from the component sections:

| Component | Exec lines | Proof lines | Weeks |
|---|---|---|---|
| Layout tree | 700 to 1,000 | 2,500 to 5,000 | 5 to 8 |
| Settings resolver | 400 to 700 | 1,500 to 3,000 | 3 to 5 |
| Key-share policy | 200 to 350 | 600 to 1,500 | 2 to 3 |
| Identifier parsers | 500 to 800 | 1,500 to 3,000 | 3 to 5 |
| Device names | 50 to 100 | 100 to 300 | 0.5 to 1 |
| Log redactor | 300 to 500 | 1,000 to 2,500 | 3 to 4 |
| kyubi-socks | 200 to 300 | 600 to 1,500 | 2 to 3 |
| **Total** | **about 2,400 to 3,800** | **about 7,800 to 16,800** | **about 19 to 29** |

That is roughly half of Atmosphere's exec size, at a similar ratio, for
roughly 4 to 7 person-months of verification work. The trusted modules
are expected to stay empty. These figures are estimates for planning,
not measurements.

## Open questions

Existing questions this design depends on:

- [Q1](open-questions.md): the reading of "sharing session keys" that
  the key-share policy implements.
- [Q3](open-questions.md): installing Rust 1.100.0, the Verus release
  and the MSVC build tools on the development machine.
- [Q9](open-questions.md), [Q10](open-questions.md),
  [Q15](open-questions.md): what happens to keys after the policy grants
  a share.
- [Q12](open-questions.md): whether a generated device name survives
  OAuth login.
- [Q13](open-questions.md): plain-`cargo` builds of erased `vstd` and
  derives inside `verus!{}`.

New questions raised here (see open-questions.md):

- Whether `cargo verus verify --workspace` and `cargo verus build` work
  through the whole root workspace graph in acceptable time, and which
  build produces release binaries.
- Whether the first CI run confirms that forwarding `--no-cheating` to
  `vstd` fails, and that `--fwd-verus-args-to roots` avoids it.
- Which settings may be set inside condition blocks, and how a policy
  lock combines with non-`replace` merge kinds (SR-2, SR-4).
- Whether key-share opt-ins are directional, and the exact Tor and
  isolation rule (KS-4, KS-5).
- Whether a space-level key-share opt-in should cover a room only when
  the room's `m.space.parent` and the space's `m.space.child` agree,
  given that a space admin can attach any room.
- What a window holds when its last panel closes (LT-4).
- The redaction categories, placeholders and secret patterns, and
  whether the no-residue property LR-4 is required.

<!-- Upstream references. Verus links point at the release commit unless noted. -->

[release-api]: https://api.github.com/repos/verus-lang/verus/releases/tags/release/0.2026.11.22.1ce6a59
[verus-toolchain]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/rust-toolchain.toml
[manifest]: https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/cargo-verus/toolchain-manifests/0.2026.11.22.1ce6a59.toml
[vstd-crate]: https://crates.io/api/v1/crates/vstd
[vstd-toml]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/Cargo.toml
[vstd-string]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/string.rs
[get-z3]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/tools/get-z3.sh
[verusfmt-crate]: https://crates.io/api/v1/crates/verusfmt
[rustup-overrides]: https://rust-lang.github.io/rustup/overrides.html
[cargo-lints]: https://doc.rust-lang.org/cargo/reference/workspaces.html#the-lints-table
[cargo-verus-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/cargo_verus.md
[cargo-verus-md]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/CARGO-VERUS.md
[metadata-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/cargo-verus/src/metadata.rs
[subcommands-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/cargo-verus/src/subcommands.rs
[config-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify/src/config.rs
[well-formed-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vir/src/well_formed.rs
[safe-api-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vir/src/safe_api.rs
[safe-api-tests]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify_test/tests/safe_api.rs
[safe-api-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/calling-verified-from-unverified.md
[tcb]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/tcb.md
[erasure]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/erasure.md
[features]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/features.md
[type-inv-ref]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/reference-type-invariants.md
[mut-ref]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/migration-mut-ref.md
[attrs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/reference-attributes.md
[spinoff]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/spinoff_prover.md
[split-proofs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/breaking_proofs_into_pieces.md
[llm-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/llmforverusproof.md
[spec-server-name]: https://spec.matrix.org/v1.19/appendices/#server-name
[spec-user-ids]: https://spec.matrix.org/v1.19/appendices/#user-identifiers
[spec-historical]: https://spec.matrix.org/v1.19/appendices/#historical-user-ids
[spec-room-ids]: https://spec.matrix.org/v1.19/appendices/#room-ids
[spec-aliases]: https://spec.matrix.org/v1.19/appendices/#room-aliases
[spec-event-ids]: https://spec.matrix.org/v1.19/appendices/#event-ids
[spec-matrix-uri]: https://spec.matrix.org/v1.19/appendices/#matrix-uri-scheme
[spec-mxc]: https://spec.matrix.org/v1.19/client-server-api/#matrix-content-mxc-uris
[spec-shareable]: https://spec.matrix.org/v1.19/client-server-api/#shareable-encryption-sessions
[spec-devices]: https://spec.matrix.org/v1.19/client-server-api/#device-management
[rfc1928]: https://www.rfc-editor.org/rfc/rfc1928
[rfc1929]: https://www.rfc-editor.org/rfc/rfc1929
[rfc3629]: https://www.rfc-editor.org/rfc/rfc3629#section-1
