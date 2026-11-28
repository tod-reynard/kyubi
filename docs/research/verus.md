# Research: verus (2026-11-28)

> Research record made on 2026-11-28 by a research agent, before the
> design docs were written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Verus for kyubi: state of the tool (2026-11-28) and where to use it

**Evidence base.** I read upstream source and docs from a shallow clone
of `verus-lang/verus` at rolling commit `507b5da` (2026-11-28). The
latest weekly stable release is `release/0.2026.11.22.1ce6a59`. Docs at
the rolling commit may run slightly ahead of that release. I also
queried the GitHub releases API and the crates.io API, and read the
SOSP'24 Verus paper and the Atmosphere SOSP'25 paper excerpts.

**Not verified here:**

- I never ran Verus on this machine. Running the downloaded binary was
  denied, and I did not install the 1.100.0 toolchain.
- The plain-`cargo build` test against `vstd` on Rust 1.90 failed at
  link time, before vstd itself compiled. No MSVC Build Tools were
  found. Git's GNU `link` also appeared on PATH ahead of any MSVC
  linker, so `link.exe` resolved to coreutils.
- Every Verus snippet below is unchecked and written to match the
  current docs.

---

### 1. Installation

**Binary releases.** The weekly point releases are
`release/0.YYYY.MM.DD.<sha>`. A rolling pre-release tracks `main`.

- Release `0.2026.11.22.1ce6a59` (published 2026-11-23) ships zips for
  x86/arm64 on Linux, macOS and Windows.
- The x86-win zip contains `verus.exe`, `rust_verify.exe`,
  `cargo-verus.exe`, `z3.exe`, `libvstd.rlib`, `vstd.vir`,
  `libverus_builtin.rlib`, `verus_builtin_macros.dll`,
  `verus_state_machines_macros.dll` and `version.json`.
- Z3 is bundled, so no separate install is needed for binary users.
- `INSTALL.md` lists first-tier support as macOS 14 arm, macOS 15
  x86_64, Windows 2022 x86_64 and Ubuntu 24.04 x86_64. Arm64-win and
  arm64-linux zips exist anyway, starting with the 2026-10-26 release.
- Verus's own CI runs a `windows-2022` build job.

**Pinned toolchain.**

- `rust-toolchain.toml` pins `channel = "1.100.0"`, with components
  including `rustc-dev` and `llvm-tools`.
- The release's `version.json` says
  `"toolchain": "1.100.0-x86_64-pc-windows-msvc"`.
- `INSTALL.md` examples still show 1.86.0. Those are stale; trust the
  toml and `version.json`.
- The `verus` launcher (`source/verus/src/main.rs`) checks
  `rustup toolchain list`, then runs
  `rustup run 1.100.0 -- rust_verify`. Setting `VERUS_USE_RUSTUP=0`
  skips that check.
- So the Verus pin coexists with the app's own toolchain, and Rust 1.90
  can stay the default.
- The toolchain is a one-time
  `rustup install 1.100.0-x86_64-pc-windows-msvc`. Windows also needs
  the MSVC C++ build tools, like any msvc Rust.

**Z3.** `tools/get-z3.sh` and `tools/get-z3.ps1` pin Z3 4.16.0. The
cargo-verus toolchain manifest for `0.2026.11.22.1ce6a59` lists
`z3 = "4.16.0"`, `cvc5 = "1.3.4"` and `singular = "4.3.2"`. cvc5 and
Singular are optional, for special prover modes.

**IDE.** verus-analyzer releases exist; the latest is tagged
`2026-09-25`. verusfmt is covered in section 7.

### 2. Cargo integration

`cargo-verus` ships in the release zip. The crates.io
`cargo-verus 0.0.0` from 2025-07-01 is a placeholder, so don't
`cargo install` it.

**Subcommands** (from `cargo-verus/src/cli.rs`): `new --bin|--lib`,
`verify`, `focus`, `build`, `check`, `fmt [--check]`, and
`toolchain list`.

- `verify` verifies every crate with `verify = true`, including verified
  dependencies. It produces no binary.
- `focus` skips re-verifying dependencies and uses
  `target/verus-partial`.
- `build` verifies and compiles.

Arguments before `--` go to cargo; arguments after `--` go to every
verus invocation, for example
`cargo verus verify -p kyubi_core -- --rlimit 20 --expand-errors`.

- `--fwd-verus-args-to all|roots|deps` narrows which crates receive
  them.
- `--check-toolchain` checks that the verus and vstd versions match.

**Mechanism** (`docs/CARGO-VERUS.md`). cargo-verus runs `cargo build`
with `RUSTC_WRAPPER=verus` and per-package environment variables
(`VERUS_DRIVER_VERIFY_<id>` and others).

- Crates without `verify = true` go through
  `run_rustc_compiler_directly` in the driver.
- Under `cargo verus`, the whole dependency graph is therefore compiled
  by the Verus-pinned rustc. This is inferred from the driver being
  linked against `rustc_driver` 1.100.
- Each verified crate exports a `.vir` file next to its `.rlib`, and
  dependents import it.

**Cargo.toml keys.** Where the docs and source disagree, the source
wins. `cargo-verus/src/metadata.rs` uses hyphenated serde names:
`verify`, `trusted_crates` (underscore), `no-vstd`, `is-vstd`,
`is-core`, `is-builtin`, `is-builtin-macros`, `fmt-as-rust`. The table
in `docs/CARGO-VERUS.md` writes `no_vstd` and `is_vstd`, which would
silently not parse. For example:

```toml
[package.metadata.verus]
verify = true
[lints.rust]   # or [workspace.lints.rust] in the root, plus `[lints] workspace = true` in members
unexpected_cfgs = { level = "warn", check-cfg = ['cfg(verus_only)'] }
```

`trusted_crates` in a root crate's metadata names dependencies whose
proofs are trusted rather than re-verified. `--verify-trusted` overrides
it.

**Mixed workspace.** Each crate opts in independently; unannotated
crates compile normally. The guide still lists "Multi-crate projects"
and "Verified crate + unverified crates" as *Partially supported*
(`features.md`, last updated 2026-05-13).

### 3. Does `verus!{}` code build with plain cargo?

**Docs claim yes.** `cargo_verus.md` says "you can still use normal
`cargo` commands (e.g., `cargo build`)" on annotated crates. The Amazon
Science post (2026-08-31) says normal compilers ignore the annotations.

**How it works.**

- In vstd and builtin, every nightly `feature(...)` sits behind
  `cfg_attr(verus_keep_ghost, ...)`, which plain builds don't set.
- `verus_builtin_macros` erases spec, proof and ghost code when
  `verus_keep_ghost` is unset.
- `vstd/Cargo.toml` says it "may optionally be used for compiling an
  erased vstd library for linking with non-Verus Rust code".

**crates.io versions.** These are published weekly and lockstep, with
date-stamped pre-release versions. As of 2026-11-22: `vstd`,
`verus_builtin`, `verus_builtin_macros` and
`verus_state_machines_macros` are all at `0.0.0-2026-11-22-0344`;
`verus_syn` and `verus_prettyplease` are at `0.0.0-2026-11-01-0251`.

- vstd depends on the others with `=` exact pins.
- The old crate names `builtin` and `builtin_macros` do not exist on
  crates.io.
- cargo-verus maps each Verus release to one vstd version
  (`cargo-verus/toolchain-manifests/0.2026.11.22.1ce6a59.toml`). **Pin
  `vstd = "=0.0.0-2026-11-22-0344"` exactly, and bump it together with
  the Verus binary.**

**Erasure pitfall** (`erasure.md`). Importing a spec item from exec code
breaks the plain build, because the item is erased. Guard such imports
with `#[cfg(verus_only)]`. Use that cfg only on `use` items and config
attributes. Conditional code under it is documented as **unsound**.

**Unknown: MSRV of erased vstd.** No `rust-version` is declared. Whether
erased vstd builds on Rust 1.90 is untested; add a CI job for it.

### 4. Crossing the verified/unverified boundary

From `calling-unverified-from-verified.md`, `tcb.md` and
`reference-assume-specification.md`:

- **`#[verifier::external_body]`** on a function: the spec is trusted
  and the body is ignored. This is an axiom.
- **`#[verifier::external]`**: the item is ignored entirely, and
  verified code may not call it. Code outside `verus!{}` is external by
  default. The `--no-external-by-default` flag is deprecated.
- **`assume_specification`** puts a spec on an existing function by
  path, for example
  `pub assume_specification<T>[core::mem::swap::<T>](a: &mut T, b: &mut T) ensures *a == *old(b), *b == *old(a);`.
  Methods use `Type::<T>::m` and trait methods use
  `(source: T as Tr)::m`. vstd already covers much of std; duplicate
  specs are rejected.
- **`#[verifier::external_type_specification]`**: write
  `struct ExFoo(Foo);` to make Verus aware of a foreign type. Add
  `external_body` to hide its fields. Caveat: Verus assumes no
  destructor panics.
- **`#[verifier::external_trait_specification]` and
  `#[verifier::external_trait_extension(SpecTrait via SpecImplTrait)]`**
  add specs to foreign traits. Every impl, including future unverified
  ones, is assumed to satisfy them.
- **`#[verifier::external_derive]` / `external_derive(Clone)`** stops
  Verus from processing particular derived impls. By default derived
  impls carry no verus-macro marker and are not processed; `Clone` is
  special-cased. This is inferred from the comments in
  `rust_verify_test/tests/std.rs`, so test `#[derive(Debug)]` and
  `serde` derives on core types before relying on them. `features.md`
  lists `Debug` and `serde::Serialize` as "Not supported" for
  verification.

**No-cheating mode.** `--no-cheating` rejects `assume`, `admit`,
`external_body` functions, `assume_specification`,
`external_fn_specification` and `assume_termination` outside code marked
`#[verus::trusted]`.

- The mark can be crate-level (`#![verus::trusted]`), module-level or
  item-level.
- `#[verus::untrusted]` re-enables checking for a child.
- Trusted code must be transitively closed within its crate.
- **Use `--no-cheating` in CI from day one.**

**Calling verified code from unverified code**
(`calling-verified-from-unverified.md`). Preconditions on public
functions are assumptions about the caller. Aim for precondition-free
public APIs:

- Use a checked wrapper plus an `unsafe` inner function.
- Or use opaque structs with private fields and
  `#[verifier::type_invariant]`.
- `-V check-safe-api` checks that a crate is safe to call from any
  non-`unsafe` code.

### 5. Unsupported or limited Rust features

From `features.md` (2026-05-13) and the migration notes:

| Status | Features |
|---|---|
| Not supported | async fns, async blocks and `.await`; function pointer types; `Pin`; std `Mutex`/`RwLock` (vstd has verified locks); user `Drop`; transmute; destructuring assignment; printing and I/O; `Debug`/`Serialize` |
| Partial | closures (no mutable captures); `dyn`; `impl Trait`; iterators; `for`; const generics; floats; the standard operator traits; GATs (lifetimes only); raw pointers |
| Supported | traits (associated types, default methods, HRTB); `&mut` (first-class since the "new mut-ref" upgrade); `Box`/`Rc`/`Arc`; `Vec`, `HashMap`, `HashSet`, `VecDeque`, `String`, slices; `?`; `match`; spawn/join via `vstd::thread` |

vstd std specs cover alloc, array, btree, hash, iter, option, result,
slice, vec, vecdeque, smart_ptrs, fmt, cmp and more (`vstd/std_specs/`).

**HashMap keys.** Correctness specs need `obeys_key_model::<K>()`.
Axioms cover `String`, `str`, the integer types, `bool` and some
`Box`es. A custom key type requires an `assume`, which no-cheating mode
rejects. Use `String` or integer keys, or an own map type.

**Two recent breaking changes that agents trained on older Verus will
get wrong:**

1. **New mutable references** (`docs/migration-mut-ref.md`). In
   `ensures`, the post-state of `x: &mut T` is written `*final(x)`; a
   bare `*x` there is no longer the new value. Pre-state is `*old(x)`,
   or `*x` in `requires`. The opt-out
   `#[verifier::deprecated_postcondition_mut_ref_style(true)]` is
   temporary.
2. **Iterators** (`docs/migration-iterators.md`). `iter.cur` and `iter@`
   are replaced by `iter.index()`, `iter.history()` and `iter.seq()`.
   The `ForLoopGhostIterator` traits are gone.

Newer vstd vocabulary includes `uninterp spec fn`, `broadcast axiom fn`,
`broadcast proof fn`, `broadcast use`, `axiom fn`,
`no_unwind [when ...]` and `opens_invariants none`.

### 6. Proof style in brief

**Modes.** `spec fn` is mathematical, pure and total, uses `int`/`nat`,
and comes as `open` or `closed`. `proof fn` is a lemma and is erased.
`exec fn` is compiled. Variables can be ghost (`Ghost<T>`) or `tracked`
(linear ghost permissions, `Tracked<T>`).

**Contracts and loops.**

- Contracts use `requires`, `ensures` and `recommends`, and return
  values are named, as in `fn f(..) -> (r: u64) ensures r >= a`.
- Loops use `invariant` and `decreases`. Exec loops and recursion need
  `decreases` by default; it acts as a lint.
- Loops are isolated by default (`loop_isolation(true)`): facts from
  before the loop, including preconditions, are invisible inside it
  unless restated in the invariant or turned off with
  `#[verifier::loop_isolation(false)]`.

**Abstraction.** The `View` trait and `x@` map exec values to `Seq`,
`Map` or `Set`, with extensional equality `=~=`.

**Proof tools.**

- Quantifiers take `#[trigger]` annotations.
- `assert(..) by (nonlinear_arith | bit_vector | compute)` invokes
  special solver modes.
- `assert forall|x| P(x) implies Q(x) by { .. }` proves a quantified
  statement.
- `#[verifier::opaque]` with `reveal` controls when definitions unfold.
- `state_machine!` and `tokenized_state_machine!` (VerusSync) handle
  protocol and concurrency proofs.
- `exec_spec_verified!` generates exec code plus equivalence proofs from
  a supported spec fragment, which helps keep specs and code the same.

### 7. Performance and brittleness

- The default `rlimit` is 10, about 2 s (`DEFAULT_RLIMIT_SECS = 10f32`
  in `rust_verify/src/config.rs`). Set it per function with
  `#[verifier::rlimit(n)]` or globally with `--rlimit`.
- For flaky proofs, `#[verifier::spinoff_prover]` gives a function its
  own Z3 instance.
- Use `--time`, `--time-expanded` and `--output-json`, plus the
  quantifier profiler.
- When a proof times out, the guide's order is: profile triggers, then
  split the proof (`breaking_proofs_into_pieces.md`), and only then
  raise rlimit.
- The guide warns that Opus-series models tend to set `--rlimit 2000`
  and wait hours.

**verusfmt** is at 0.7.4 (crates.io and GitHub, 2026-09-26). It ships
prebuilt Windows binaries and a PowerShell installer, or
`cargo install verusfmt --locked`. It formats inside `verus!{}` and runs
rustfmt outside; `--verus-only` skips rustfmt. Opt an item out with
`#[verusfmt::skip]`. `cargo verus fmt --check` wraps it.

**CI recipe.** This is inferred; I found no official setup action.
Verus's own `ci.yml` uses `windows-2022` in a matrix.

1. Download the pinned release zip and check its sha256.
2. Read the toolchain from `version.json` and `rustup install` it.
3. Run `cargo verus verify --workspace -- --no-cheating` (or
   `--check-toolchain`).
4. Run `cargo verus fmt --check`.
5. Run a separate `cargo build` and `cargo test` with the app's
   toolchain, to prove erasure works.
6. Put Verus version bumps in their own PR. A third-party example of
   this shape is BasisResearch/toydb PR #23, which uses a `setup-verus`
   composite action that reads `version.json`.

### 8. What scale is feasible

All figures are as reported by the authors.

**SOSP'24 Verus paper (Fig. 9),** lines of trusted / proof / code,
proof-to-code ratio, and time on 1 core / 8 cores:

| System | Trusted | Proof | Code | P/C | Time (1 / 8 cores) |
|---|---|---|---|---|---|
| IronKV port | 1613 | 4509 | 1533 | 2.9 | 41 s / 18 s |
| Node Replication | 369 | 5237 | 736 | 7.1 | 17 s / 9 s |
| Page table | 1117 | 5329 | 400 | 13.3 | 63 s / 34 s |
| Mimalloc | 282 | 13703 | 3178 | 4.3 | 262 s / 55 s |
| Persistent log | 1284 | 2913 | 739 | 3.9 | 12 s / 6 s |

**Atmosphere (SOSP'25).**

- About 6K lines of exec code and 20.1K lines of proof (14.3K specs,
  5.8K hints and proofs), a ratio of 3.32:1.
- Under 2.5 person-years in total, of which about 1.5 went to
  verification.
- Full verification takes 3m29s on 1 thread and 1m7s on 8 threads on a
  server, and under 20 s on a 32-thread laptop.
- Its *flat* page table had a ratio of 4.3:1 against 13.3:1 for NrOS's
  *recursive-ownership* table, and verified more than 3x faster. That
  result argues for arena-style data structures.

**Others.**

- VeriSMo has a 2.0:1 ratio but took 61m24s on 1 thread. These numbers
  are secondhand, from Atmosphere's table.
- Anvil (OSDI'24 best paper) proved liveness of Kubernetes controllers;
  I did not quantify it.
- Vest (USENIX Sec'25) does verified binary parsing and serialization
  (TLS, CBOR, ASN.1).
- Verdict does X.509 validation, and OwlC compiles security protocols.
- microsoft/verified-storage (PoWER, OSDI'25) has not been quantified
  here.
- Amazon reports Verus use for Nitro Isolation Engine primitives.

**Takeaway for kyubi:** a few thousand lines of verified exec code is
realistic. Expect a 3–5x proof-to-code ratio, and keep verification
under a minute.

---

### 9. Recommended architecture: verified core, unverified shell

**Crate layout.**

- **`kyubi-core` (`verify = true`).** Pure, synchronous, deterministic
  logic. It depends only on vstd: no GPUI, matrix-sdk, tokio or serde
  inside `verus!{}`. It uses integers, `String`, `Vec`, enums and
  structs with private fields. Its public API is precondition-free,
  checked with `-V check-safe-api`, and it returns `Result` or a
  decision enum.
- **`kyubi-core-io` (unverified).** It holds the serde DTOs,
  JSONC/YAML/TOML parsing (serde, toml and similar), and conversions
  into core types. It owns all `Debug` and `Display` formatting.
- **App crates.** GPUI views and the matrix-sdk and Tor integration call
  the core through its API and treat its outputs as authoritative
  decisions.
- **A `#[verus::trusted]` module inside the core** holds any
  `assume_specification` or axioms. CI runs with `--no-cheating`, so new
  assumptions show up in review as diffs to that one module.

**Keeping specs next to code.**

- Each module pairs `spec fn` models with the exec code that `ensures`
  against them, and has an `impl View`.
- Doc comments on spec fns state the requirement in prose, and verusdoc
  renders them.
- Unverified property tests in the shell exercise the same exec
  functions on random inputs. This checks that the spec says what was
  intended, which is a bug class proofs cannot catch.
- For simple total functions, `exec_spec_verified!` generates the exec
  code from the spec.

### 10. Candidate components, ranked by value per effort

**1. Key-sharing policy between local accounts (highest value, medium
effort).**

- Write it as a pure decision function,
  `fn decide(req: &ShareRequest, accounts: &AccountSet, policy: &Policy) -> (d: Decision) ensures d == spec_decide(req@, accounts@, policy@)`.
- Prove the safety properties as lemmas over `spec_decide`:
  - Keys never flow to an account not in the local, owner-confirmed set.
  - Keys for room R go only to accounts that were joined members of R at
    or after the session's first index.
  - No sharing crosses the boundaries the policy forbids (homeserver,
    profile, "isolated" accounts).
  - Revoking an account removes all future grants.
- Make the shell unable to bypass the check. Have `decide` return a
  capability token type with a private field, which is the only value
  the key-export code accepts.
- Do not verify the cryptography or the matrix-sdk-crypto integration;
  that is out of scope.

**2. Configuration layering and precedence (high value, low-to-medium
effort).**

- Model each layer (default < user < profile < account < space < room,
  plus workspace and policy) as `Map(source: Key, Value)` in spec. The
  exec side uses `Vec(source: (String, Value))` or
  `HashMap(source: String, Value)`; `String` keys need no assumption.
- Prove the following:
  - Resolution returns the value from the highest-precedence layer that
    defines the key, else the schema default.
  - Resolution is deterministic and the same for every layer ordering in
    storage.
  - "Locked" or policy keys (Tor enforced, privacy minimums) cannot be
    overridden by lower-trust scopes.
  - Profile switching changes only profile-layer contributions.
- Optionally verify validating typed values against a small verified
  schema language (enum, range, string-pattern subset).
- File parsing (JSONC/YAML/TOML) stays unverified, in `kyubi-core-io`.

**3. Tiling layout tree (high UX value, medium effort; a natural place
to start).**

- Use a flat arena (`Vec<Node>` plus generational ids, with parent and
  child indices), not a `Box` tree. The Atmosphere flat-versus-recursive
  page-table result is the evidence.
- The `type_invariant` is well-formedness: acyclic; parent and child
  links consistent; every split has 2 or more children with positive
  ratios that sum to a fixed total; leaves hold panel ids, each
  appearing once; focus is a valid leaf.
- Prove `split`, `close` (promoting a lone sibling), `swap`, `resize`
  and `focus_move(dir)` preserve that invariant. Also prove that `close`
  never loses panels other than the one closed, and that `focus_move` is
  total, returning a leaf or none.
- Geometry can use integer layout units, avoiding the partial float
  support.

**4. Pure parsers and validators (medium value, low effort).**

- Targets are Matrix identifier grammars (user, room and event IDs,
  aliases, server names per the spec's identifier-grammar appendix),
  `mxc://` and `matrix:` URIs, and keybinding chord strings.
- Parse over `&[u8]`/`Seq<u8>`, with a spec grammar as a spec predicate.
  Prove soundness (accepted implies well-formed), completeness where
  practical, the absence of panics, and that format(parse(s))
  round-trips.
- Vest targets binary formats. For text grammars, a hand-written parser
  is simpler.

**5. Redaction and privacy filters (medium value, low-to-medium
effort).**

- **Device display-name generator.** Prove the output is drawn only from
  a fixed wordlist and alphabet. That makes it impossible to contain
  hostnames, OS usernames or MXIDs, which is easier than proving that no
  PII substring appears.
- **Log and crash-report redactor.** Prove every span matched by the
  redaction predicate is replaced, and that output length is bounded.
- Work on bytes, because string and char reasoning is expensive.

**6. Sync and timeline ordering state machine (lower priority, high
effort).**

- matrix-rust-sdk owns sync, the event cache and the timeline. Verifying
  a custom version means owning it.
- If kyubi writes its own merge kernel (dedup by event id, gap tracking,
  local-echo reconciliation by txn id), verify its safety invariants
  with `state_machine!`. Skip liveness.

**Do not verify:** GPUI views, async code, networking, matrix-sdk/Tor
glue, serde parsing or crypto.

### 11. Pitfalls for an agent skill file

1. **Pin and read the real version.** Verus changes weekly. Read `vstd/`
   and `rust_verify_test/tests/` at the pinned commit before writing
   syntax, and grep vstd for lemmas rather than guessing names (the
   guide shows models hallucinating `len_mono` and similar).
2. **New mut-ref semantics.** In postconditions write `*final(x)` and
   `*old(x)`. Bare `*x` in `ensures` is now the pre-state.
3. **New iterator specs.** Use `iter.index()`, `iter.history()` and
   `iter.seq()`, not `iter.cur` or `iter@`.
4. **No cheating.** Never add `assume`, `admit`, `external_body`,
   `axiom`, `assume_specification` or `assume_termination` outside the
   trusted module. Never weaken `ensures` or strengthen `requires` to
   make a proof pass. Do not change exec code without saying so. Run
   with `--no-cheating`, and diff specs against the base revision before
   finishing.
5. **Do not raise rlimit beyond about 30.** Profile the triggers, add
   intermediate `assert`s, extract lemmas, use `spinoff_prover`, and
   read `--expand-errors` output in full.
6. **Loop isolation.** Restate needed preconditions in `invariant`, or
   the loop body can't see them. Every exec loop needs `decreases`.
7. **Arithmetic.** Exec arithmetic is overflow-checked: carry bounds in
   invariants, cast with `as int` in specs, and use
   `by (nonlinear_arith)` or `by (bit_vector)`.
8. **Collections.** Equality of `Seq`, `Map` and `Set` usually needs
   `=~=`. Use `String` or integer keys in `HashMap` to avoid
   `obeys_key_model` assumptions.
9. **Erasure.** Guard only `use` statements of spec items with
   `#[cfg(verus_only)]`. Never write logic under that cfg; it is
   unsound.
10. **Cargo.toml.** Metadata keys are hyphenated (`no-vstd`);
    `trusted_crates` keeps its underscore. Pin vstd with `=` to the
    exact version for the Verus release.
11. **Unsupported features.** Avoid `async`, `dyn`-heavy designs,
    mutable-capture closures, `fn` pointers, `Drop` impls and std
    `Mutex` in the core. Keep `Debug` and serde in the shell.
12. **Windows.** Use PowerShell, or put MSVC's `link.exe` ahead of Git's
    `/usr/bin/link` on PATH. Verus needs `rustup` plus the 1.100.0-msvc
    toolchain.
13. **Keep tasks small.** LLM proofs run 2–3x longer than needed and
    success drops with task size. Have the agent prove one lemma or
    function at a time, then trim the proof once it verifies.
14. **Hard parts need a human-written skeleton.** Inductive invariants,
    opaque or closed specs, and macro-generated code are where models
    fail.

## Key facts

- Latest stable Verus release is release/0.2026.11.22.1ce6a59, published
  2026-11-23. A rolling pre-release 0.2026.11.28.507b5da exists. Zips
  are provided for x86 and arm64 on Linux, macOS and Windows (arm64-win
  from the 2026-10-26 release onward). (read-source-or-docs)
  <https://api.github.com/repos/verus-lang/verus/releases>
- Verus pins Rust toolchain 1.100.0 (rust-toolchain.toml; components
  include rustc-dev and llvm-tools). The release version.json states
  toolchain 1.100.0-x86_64-pc-windows-msvc. INSTALL.md examples still
  show the stale 1.86.0. (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/rust-toolchain.toml>
- The verus launcher runs `rustup run <TOOLCHAIN> -- rust_verify`, so it
  coexists with a different default or project toolchain.
  VERUS_USE_RUSTUP=0 skips the rustup check. (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/verus/src/main.rs>
- Z3 4.16.0 is pinned (tools/get-z3.sh and get-z3.ps1) and z3.exe is
  bundled in the Windows release zip. The toolchain manifest also lists
  cvc5 1.3.4 and singular 4.3.2. (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/cargo-verus/toolchain-manifests/0.2026.11.22.1ce6a59.toml>
- The crates vstd, verus_builtin, verus_builtin_macros and
  verus_state_machines_macros are all published at 0.0.0-2026-11-22-0344
  (2026-11-22) with exact = inter-dependencies. verus_syn and
  verus_prettyplease are at 0.0.0-2026-11-01-0251. The old names builtin
  and builtin_macros are not on crates.io. cargo-verus on crates.io is a
  0.0.0 placeholder; the real binary ships in the release zip.
  (read-source-or-docs) <https://crates.io/api/v1/crates/vstd>
- The cargo-verus subcommands are new, fmt (--check), toolchain list,
  verify, focus, build and check. Flags include --fwd-verus-args-to
  all|roots|deps, --check-toolchain, --verify-trusted and
  --override-verus-version. (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/cargo-verus/src/cli.rs>
- The [package.metadata.verus] keys are parsed as verify,
  trusted_crates, no-vstd, is-vstd, is-core, is-builtin,
  is-builtin-macros and fmt-as-rust (hyphens via serde rename).
  docs/CARGO-VERUS.md wrongly shows underscore forms.
  (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/cargo-verus/src/metadata.rs>
- cargo-verus runs cargo build with RUSTC_WRAPPER=verus. Crates not
  marked verify are passed to run_rustc_compiler_directly. Verified
  crates export .vir files next to their .rlib files for dependents.
  (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/docs/CARGO-VERUS.md>
- Verus-annotated crates can be built with plain cargo build. In vstd
  and builtin, nightly features are gated behind
  cfg_attr(verus_keep_ghost). On Rust 1.90 this is untested locally: the
  build failed at link time because no MSVC linker was available.
  (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/docs/guide/src/cargo_verus.md>
- The cfg(verus_only) flag is on during verification only. It is meant
  solely for guarding use statements and attributes; using it for
  conditional code is documented as unsound. (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/docs/guide/src/erasure.md>
- --no-cheating rejects assume, admit, external_body functions,
  assume_specification, external_fn_specification and assume_termination
  except in code marked #[verus::trusted]. Trusted code must be
  transitively closed within its crate. (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/docs/guide/src/tcb.md>
- The flag -V check-safe-api checks that a verified crate is
  unconditionally safe to call from non-unsafe unverified code.
  (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/docs/guide/src/calling-verified-from-unverified.md>
- Unsupported features: async/await, function pointer types, Pin, std
  Mutex/RwLock, user Drop, transmute, destructuring assignment, I/O, and
  Debug/serde::Serialize. Closures are partially supported (no mutable
  captures), as are dyn and iterators. The feature table was last
  updated 2026-05-13. (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/docs/guide/src/features.md>
- Under the new mutable-reference semantics, postconditions use
  *final(x) for the updated value and *old(x) for the entry value. The
  temporary opt-out
  is #[verifier::deprecated_postcondition_mut_ref_style(true)].
  (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/docs/migration-mut-ref.md>
- The iterator upgrade replaces iter.cur and iter@ with iter.index(),
  iter.history() and iter.seq(), and removes ForLoopGhostIterator.
  (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/docs/migration-iterators.md>
- The default rlimit is 10 (about 2 s). It can be set
  with #[verifier::rlimit(n)] or --rlimit; #[verifier::spinoff_prover]
  isolates a function in its own solver instance. (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/rust_verify/src/config.rs>
- HashMap specs require obeys_key_model::<K>(). Axioms are provided for
  String, str, the integer types, bool and Box; any other key type needs
  an assume. (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/vstd/std_specs/hash.rs>
- verusfmt 0.7.4 was released 2026-09-26, with Windows msvc binaries and
  a PowerShell installer. It runs rustfmt outside verus!{} unless
  --verus-only is given, and supports #[verusfmt::skip].
  (read-source-or-docs) <https://github.com/verus-lang/verusfmt>
- SOSP'24 Fig. 9 (trusted/proof/code lines, P/C ratio, time on 1 core/8
  cores): IronKV 1613/4509/1533, 2.9, 41 s/18 s. NR 369/5237/736, 7.1.
  Page table 1117/5329/400, 13.3. Mimalloc 282/13703/3178, 4.3, 262 s/55
  s. Persistent log 1284/2913/739, 3.9. (read-source-or-docs)
  <https://www.andrew.cmu.edu/user/bparno/papers/verus-sys.pdf>
- Atmosphere (SOSP'25) has about 6K lines of exec code and 20.1K lines
  of proof, a ratio of 3.32:1. It took under 2.5 person-years and
  verifies in 3m29s on 1 thread or 1m7s on 8. Its flat page table
  reached 4.3:1 against 13.3:1 for NrOS's recursive one.
  (read-source-or-docs)
  <https://mars-research.github.io/doc/2025-sosp-atmo.pdf>
- The Verus guide's LLM chapter recommends a coding agent, access to
  vstd, running Verus, and a cheat checker. It warns that models raise
  rlimit excessively and produce proofs 2-3x longer than needed.
  (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/docs/guide/src/llmforverusproof.md>
- Verus's own CI runs a Windows build on windows-2022. No official
  setup-verus GitHub Action was found; the CI recipe given in the report
  is inferred. (read-source-or-docs)
  <https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/.github/workflows/ci.yml>

## Open questions

- Does erased vstd 0.0.0-2026-11-22-0344 build with plain cargo on Rust
  1.90 stable, and what is its real MSRV? This was untested because no
  MSVC linker was available; check with a CI job.
- Under the default external-by-default mode, are #[derive(Debug)] and
  serde derives on structs inside verus!{} silently ignored or rejected?
  This was inferred from test comments and needs one test run.
- Does the cargo-verus build graph under the pinned 1.100.0 rustc
  conflict with GPUI/Zed's own MSRV or toolchain requirements? Note that
  cargo verus compiles all dependencies, including GPUI if it is in the
  graph, with the pinned rustc. Keeping the core crate free of GPUI
  avoids this.
- No Verus snippet in the report was machine-checked here. Running the
  downloaded verus.exe was denied, and the 1.100.0 toolchain and MSVC
  Build Tools were not installed. Installing them needs the user's
  approval.
- Does builds_valid_hashers cover std RandomState so that
  HashMap(source: String, V) needs no assumptions? This was not checked.
- Anvil and verified-storage scale numbers beyond the SOSP'24
  persistent-log row were not retrieved.
- Whether arm64-win and arm64-linux are officially supported or only
  built artifacts: INSTALL.md lists only x86_64 Windows and Linux.
