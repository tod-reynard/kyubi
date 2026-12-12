# Cargo, cargo-verus and CI

How to configure a crate for Verus, which `cargo verus` subcommands and
Verus flags to use, what a CI pipeline for verified crates checks, and
how to update Verus. Facts are from upstream Verus at release
`release/0.2026.11.22.1ce6a59` (commit `1ce6a59bd727`, as of
2026-11-29). Re-check them against the project's pinned release before
relying on them.

## Contents

- [Installing Verus](#installing-verus)
- [Cargo.toml](#cargotoml)
- [cargo-verus subcommands and flags](#cargo-verus-subcommands-and-flags)
- [Verus flags for gating and iterating](#verus-flags-for-gating-and-iterating)
- [Cost of a cold run](#cost-of-a-cold-run)
- [CI recipe](#ci-recipe)
- [Updating Verus](#updating-verus)

## Installing Verus

- Verus ships as weekly binary releases named
  `release/0.YYYY.MM.DD.<sha>` ([releases][releases]), with zips for
  Linux, macOS and Windows. The Windows x86_64 zip of this release
  bundles `verus`, `rust_verify`, `cargo-verus`, Z3, `libvstd.rlib` and
  `vstd.vir`, but not the `vstd` `.rs` sources
  ([vstd-map.md](vstd-map.md#getting-the-source-to-search) says where to
  read them).
- The crates.io `cargo-verus 0.0.0` is a placeholder
  ([crates.io][cargo-verus-crate]); never `cargo install` it. Use the
  binary from the release zip.
- The release's toolchain manifest
  ([0.2026.11.22.1ce6a59.toml][toolchain-manifest]) names Z3 4.16.0
  (bundled), and cvc5 1.3.4 and Singular 4.3.2 for optional prover
  modes. `by (integer_ring)` needs Singular, which that zip's file
  listing does not include.
- The `verus` launcher runs `rustup run <toolchain> -- rust_verify`, so
  the Rust toolchain Verus needs (`1.100.0` at this release) coexists
  with a different default toolchain ([verus main.rs][verus-main]).
- `verusfmt` is a separate tool ([verusfmt][verusfmt-repo]); 0.7.4
  (released 2026-09-26) was current on 2026-11-29. Check
  [crates.io][verusfmt-crate] for the latest.
- Verify the downloaded zip against a recorded SHA-256 before putting it
  on `PATH`.

## Cargo.toml

Opting a crate in, quoted, guide prose, from
[cargo_verus.md L52-53][cargo-optin]:

```toml
[package.metadata.verus]
verify = true
```

Declaring the `verus_only` cfg in a workspace root, quoted, guide prose,
from
[cargo_verus.md L104-105][cargo-ws-lints]:

```toml
[workspace.lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ['cfg(verus_only)'] }
```

Every workspace root that holds a verified crate carries this block,
including a separate workspace. For member crates the guide writes
`[lints.rust] workspace = true`; Cargo's documented form is a top-level
`[lints]` table with `workspace = true`. Cargo forbids mixing
`[lints] workspace = true` with crate-level lint keys, so a verified
crate that inherits the workspace lints inherits all of them.

Rules:

- **Key spellings** come from [`metadata.rs`][metadata-rs]: `verify`,
  `trusted_crates`, `no-vstd`, `is-vstd`, `is-core`, `is-builtin`,
  `is-builtin-macros`, `fmt-as-rust`. `CARGO-VERUS.md` shows `no_vstd`
  and `is_vstd`, which are not read.
- **`trusted_crates = ["vstd"]`** in a verified crate's metadata makes
  cargo-verus compile `vstd` without re-verifying it. Worth trying; see
  [Cost of a cold run](#cost-of-a-cold-run).
- **Edition and lints are unconfirmed.** `vstd` is edition 2021. Whether
  a `verify = true` crate in edition 2024 verifies and builds under
  cargo-verus, and whether a strict workspace lint table (clippy
  `pedantic`, restriction lints) passes on code inside `verus!{}`, were
  untested as of 2026-11-29. Try both on one small crate first.
- **Pin `vstd` exactly.** At this release,
  `vstd = "=0.0.0-2026-11-22-0344"`. `verus_builtin`,
  `verus_builtin_macros` and `verus_state_machines_macros` come in
  through `vstd` with `=` pins ([vstd Cargo.toml][vstd-toml]). Every
  workspace in the repository names the same version. To read the
  resolved version: `rg -A1 '^name = "vstd"' Cargo.lock`, or
  `cargo metadata --format-version 1 | jq -r '.packages[] | select(.name == "vstd") | .version'`.
  The `vstd` version for a release is the one in
  `source/vstd/Cargo.toml` at the release's commit.
- **`cfg(verus_only)`** appears only on `use` items that import
  spec-only names and on `cfg_attr(verus_only, verifier::...)`
  attributes ([erasure.md][erasure]).
- **One toolchain.** Pin the release's Rust toolchain in one
  repository-root `rust-toolchain.toml` that every workspace uses.
- **Erasure works on stable.** A library crate with a `verus!` function
  and the exact `vstd` pin built and passed `cargo test` with plain
  cargo on toolchain `1.100.0` (Windows, MSVC), and `cargo verus verify`
  proved its `ensures` (checked 2026-11-29).

## cargo-verus subcommands and flags

From [`cargo-verus/src/cli.rs`][cli-rs] and
[cargo_verus.md][cargo-guide] at the pinned commit.

| Subcommand | Does |
|---|---|
| `cargo verus verify` | Verifies every `verify = true` crate in the graph, dependencies included (minus `trusted_crates`); builds no binary |
| `cargo verus focus` | Verifies the selected crates only; dependencies are built but not re-verified; artifacts in `target/verus-partial` |
| `cargo verus build` | Verifies and compiles |
| `cargo verus check` | "Runs the 'cargo check' subcommand" (its help text) |
| `cargo verus fmt [--check] [-p PKG] [--all]` | Runs `verusfmt` on packages with Verus metadata (unless `fmt-as-rust`) and `cargo fmt` on the rest; the `verusfmt` binary comes from `PATH` or the `VERUSFMT` environment variable |
| `cargo verus new --bin NAME` or `--lib NAME` | Creates a configured project |
| `cargo verus toolchain list` | Lists known toolchains |

Flags on `verify`, `focus`, `build` and `check`:

| Flag | Effect |
|---|---|
| `--fwd-verus-args-to all\|roots\|deps` | Which crates receive the arguments after `--`; default `all`, `roots` for `focus`. Use `roots` whenever the arguments include `--no-cheating` (SKILL.md gotcha 6) |
| `--check-toolchain` | Checks that the Verus and `vstd` versions match |
| `--verify-trusted` | Verifies `trusted_crates` too |
| `--override-verus-version V` | Overrides the version `verus --version` reports |
| `-v`, `-vv` | Verbosity |

Argument rules: cargo options (`-p`, `--workspace`, `--manifest-path`,
`--features`, `--locked`, `--target-dir`, ...) go before `--`, and
before generic flags such as `--release`. Verus options go after `--`.
`-Z` takes a space (`-Z unstable-options`). Crate-specific Verus flags
such as `--verify-module` work only when forwarded to one crate, which
`focus -p <crate>` does by default.

## Verus flags for gating and iterating

After `--`. From [`config.rs`][config-rs]; debugging flags are in
[debugging-proofs.md](debugging-proofs.md).

| Flag | When |
|---|---|
| `--no-cheating` | Every gate and CI run. Rejects assumptions outside `#[verus::trusted]`, and also rejects the focus flags and `--is-vstd`. It does not reject `#[verifier::external]` or code moved outside `verus!{}` (SKILL.md gotcha 1) |
| `-V check-api-safety` | Optional (marked experimental upstream). Enforces "no `requires` on public exec functions" for a crate that unverified code calls, and refuses much ordinary Rust besides; see [What `-V check-api-safety` costs](#what--v-check-api-safety-costs) before adopting it |
| `--expand-errors` | Every iterate run |
| `--verify-module M`, `--verify-only-module M`, `--verify-function F` | Iterate runs only, never with `--no-cheating`. `--verify-function` needs one `--verify-only-module` or `--verify-root` and is rejected with `--verify-module` |
| `--time` | CI, saved as an artifact |
| `--rlimit` | Never raised globally (lowered to 1 only with `--profile`); per-function `#[verifier::rlimit(n)]` under the project's ceiling |

## What `-V check-api-safety` costs

The check ([`vir/src/safe_api.rs`][safe-api-rs]) runs over the crate
merged with its dependencies ([`verifier.rs`][verifier-rs] lines
2827-2828), not over the crate's own public API alone, and stops at the
first violation. So a call to any function with a `requires`, `vstd`'s
specifications of the standard library included, fails it. Each row
below verifies without the flag and fails with it (standalone
`verus --crate-type=lib`, this release, run 2026-12-12):

| Ordinary Rust | Error with the flag |
|---|---|
| `v[0]` on a `Vec` | ``safe API violation: `requires` clause is nontrivial for function `vstd::std_specs::vec::vec_index` `` |
| `for i in 0..n` | ``… `requires` clause is nontrivial for function `vstd::std_specs::iter::impl&%12::next` `` |
| `let v = x?;` | ``safe API violation: `unwind` clause is nontrivial for trait method `core::ops::try_trait::Try::branch` `` |
| `x.unwrap()` | ``… `requires` clause is nontrivial for function `core::option::impl&%0::unwrap` `` |
| `vec![1, 2]` | ``… `requires` clause is nontrivial for function `alloc::boxed::box_assume_init_into_vec_unsafe` `` |
| `a == b` on two `&String` | Verus panics (`safe_api.rs:212`) |
| A public exec fn with `requires` | ``… `requires` clause is nontrivial for function `<crate>::<fn>` `` (the intended finding) |

Verus proves each callee's precondition at its call site in any case, so
the refusals of calls protect nothing; code written around them (index
loops instead of iterators, hand-written insert and string comparison,
no `?`) is longer and slower for no gain in what is proved. The flag's
intended findings are a `requires` on a public exec function, an
`impl Trait` return, and specs on public traits that unverified code
could implement. A project can enforce those with a source scan of its
`verus!` blocks instead, and drop the flag.

## Cost of a cold run

Without `trusted_crates`, `cargo verus verify` re-verifies `vstd`: a
cold run of a one-function crate also checked 2,354 `vstd` obligations
and took 3 min 26 s on one developer machine (measured 2026-11-29).
Measure whether `trusted_crates = ["vstd"]` removes that cost. Whether
`cargo verus verify` through a whole workspace graph that includes large
unverified dependencies runs in acceptable time, or whether CI should
narrow to `-p <verified crate>`, is worth measuring before choosing; so
is whether release binaries come from `cargo verus build --release` or
plain `cargo build --release`.

## CI recipe

A recommended set of jobs, on each target platform:

1. **`verus-verify`.** Download the pinned release zip, check its
   SHA-256, put it on `PATH`, install the toolchain named in
   `rust-toolchain.toml`, then run `cargo verus verify` with
   `--fwd-verus-args-to roots --check-toolchain` and `-- --no-cheating`
   (plus `-V check-api-safety` if the project chose it), once per
   workspace that holds a verified crate
   (`--manifest-path <dir>/Cargo.toml` for the others).
2. **`verus-fmt`.** `cargo verus fmt --check` in each such workspace,
   with the pinned `verusfmt` on `PATH`.
3. **`erasure`.** Plain `cargo build` and `cargo test` of every
   workspace on the same toolchain with no Verus on `PATH`.
4. **`pins`.** Compare `rust-toolchain.toml`, every `vstd` pin, the
   lockfiles and the CI release name with the release's toolchain
   manifest.
5. **`trust-audit`.** Grep the verified crates for `assume`, `admit`,
   `external_body`, `assume_specification`, `axiom`, `#[verus::trusted]`
   and `cfg(verus_only)` outside their allowed places. It cannot tell
   whether deciding code was placed in an unverified crate; review
   checks that (SKILL.md, Reviewing a Verus diff).
6. **`verus-times`.** Keep the `--time` output as an artifact so a
   slowdown shows up in review.

On Windows, run the cargo steps under PowerShell, or put the MSVC tools
ahead of Git's `/usr/bin` on `PATH`, and print which `link` resolves
first (SKILL.md gotcha 17).

## Updating Verus

Make the update its own pull request. One commit moves
`rust-toolchain.toml` (if the toolchain changed), every `vstd` pin, the
lockfiles, the CI release name and digests, and any pin table in the
docs. Read `source/docs/migration-*.md` and the changelog between the
two commits before running the proofs, and fix breakage without
weakening any spec. The snippets in this skill's [syntax.md](syntax.md)
are pinned to `1ce6a59bd727`; re-quote any that the update changes.
Re-read every trusted library specification whose dependency moved.

[releases]: https://github.com/verus-lang/verus/releases
[cargo-verus-crate]: https://crates.io/crates/cargo-verus
[toolchain-manifest]: https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/cargo-verus/toolchain-manifests/0.2026.11.22.1ce6a59.toml
[verus-main]: https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/verus/src/main.rs
[verusfmt-repo]: https://github.com/verus-lang/verusfmt
[verusfmt-crate]: https://crates.io/crates/verusfmt
[cargo-optin]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/cargo_verus.md?plain=1#L52-L53
[cargo-ws-lints]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/cargo_verus.md?plain=1#L104-L105
[cargo-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/cargo_verus.md
[metadata-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/cargo-verus/src/metadata.rs
[vstd-toml]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/Cargo.toml
[erasure]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/erasure.md
[cli-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/cargo-verus/src/cli.rs
[config-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify/src/config.rs
[safe-api-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vir/src/safe_api.rs
[verifier-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify/src/verifier.rs#L2827-L2828
