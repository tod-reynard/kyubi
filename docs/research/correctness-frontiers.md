# Research: further correctness techniques for kyubi (2026-12-04)

> Research record made on 2026-12-04. It is kept as frozen evidence and
> is not maintained: where it and the design docs disagree, the design
> docs decide.

## Scope and method

This record investigates ways to improve kyubi's correctness beyond the
baseline already built and designed by 2026-12-04 (2,169 verified items
in `kyubi-core` and 124 in `kyubi-socks` under `--no-cheating` and
`-V check-api-safety`, capability tokens, `clippy.toml` with
`lint-canary`, `inventory.rs` and `log_events` checks, mock/real/GUI/tor
end-to-end tiers, and the network-leak harness).

Every claim below was checked on **2026-12-04** against primary sources:

- Verus upstream issues, pull requests, discussions and guide at
  `github.com/verus-lang/verus` and `verus-lang.github.io/verus/guide/`;
- Rust 2026 Project Goals (`goals.rust-lang.org/2026/`), rustc tracking
  issues and pull requests (`github.com/rust-lang/rust`), and the Rust
  Foundation's September 2026 update on `verify-rust-std`;
- crates.io pages for exact versions, release dates, licences and MSRVs;
- peer-reviewed and preprint papers retrieved through Machine Library
  (ICSE 2026, PLDI 2025, and October–November 2026 arXiv preprints);
- kyubi's own repository sources on 2026-12-04, including
  `crates/kyubi-matrix/src/storage/sealed.rs` and
  `crates/kyubi-settings/src/write.rs`.

In keeping with the repository glossary, **checked** means a primary
source was read; **verified** keeps its glossary meaning (proved by
Verus). Recommendations and kyubi-specific fit judgements are labelled
**inferred** where no experiment in kyubi has confirmed them yet.

**Retrieval limits:**

- GitHub search snippets were used to inspect several Verus issues
  (`#3177`, `#3185`, `#3188`, `#3190`, `#3209`, `#3213`, `#3215`,
  `#2737`) and rustc tracking issues (`#123646`, `#128044`, `#136574`,
  `#156016`) rather than cloning upstream repositories. Whether a fix
  for a given Verus issue has landed after kyubi's pinned
  `release/0.2026.11.22.1ce6a59` should be rechecked before upgrading
  Verus.
- Crate versions for `seccompiler` (`^0.4` seen in dependents),
  `generativity` (`^1.0` seen in `qcell`'s dependencies) and
  `typed-index-collections` (`1.1.0`) were read from search snippets and
  crates.io metadata excerpts; verify exact latest versions and MSRVs
  against the crates.io API before adding any crate to `Cargo.toml`.

## Summary of gaps

Kyubi's existing assurance layers leave six concrete gaps:

1. **Verus toolchain and specification-fidelity blind spots:** upstream
   `cargo-verus` caching soundness bugs (`#3185`, `#2737`), silent
   `ensures` deletion (`#3188`), `-V check-api-safety` edge cases, and
   the lack of automated semantic-adequacy auditing on AI-written
   specifications.
2. **Verus expressiveness limits already hit in `kyubi-core`:** cloning
   the entire `Layout` arena on every edit because `type_invariant`
   forbids `&mut` field borrows, unused `tokenized_state_machine!`
   protocol proofs, and unverified async control flow (EX-4).
3. **Affine-only capability tokens:** `EgressPermit`, `KeyPoolPermit`,
   `SendPermit` and `ReceiptPermit` rely on `#[must_use]` rather than
   true linearity (`!Destruct`) or guaranteed destructors (`!Forget`).
4. **Syntactic shell enforcement limits:** `clippy.toml` cannot catch
   trait implementations such as
   `TryFrom<SystemTime> for jiff::ZonedDateTime`, cannot check sans-IO
   purity inside `async fn`, and cannot track permit provenance or
   tainted sensitive types across calls.
5. **Storage crash-durability and path-safety defects in current shell
   code:** missing parent-directory `fsync`, non-unique temp paths in
   settings writes, and symlink TOCTOU windows.
6. **Dynamic and runtime surfaces static checks cannot prove:**
   multi-actor interleavings, crash recovery, weak shell tests, native
   C/C++ dependency UB, OS-level egress containment for third-party
   dependencies and `ffmpeg`, empirical D11 timing unlinkability, and
   unzeroized secret copies in memory.

## 1. Verus toolchain soundness and specification fidelity

### 1.1 Upstream Verus issues affecting kyubi's pin

Kyubi pins Verus `release/0.2026.11.22.1ce6a59`
([verus.md](../implementation/verus.md#pins)). Several tracked upstream
issues directly affect kyubi's gate:

- **Cached verification bypasses
  ([verus#3185](https://github.com/verus-lang/verus/issues/3185),
  [verus#2737](https://github.com/verus-lang/verus/issues/2737),
  checked):** `cargo verus verify` relies on Cargo's mtime freshness
  check. The second rustc compilation pass overwrites `.d` `env-dep`
  lines, so changing Verus arguments, `trusted_crates` or the Verus
  version — or replacing a source file via atomic rename with an older
  mtime — can make `cargo verus verify` exit `0` without re-verifying.
  [verus.md](../implementation/verus.md#kyubi-gotchas) (Gotcha 10)
  already observed the silent cache-hit symptom. `#2737` reports that
  Cargo's `-Z checksum-freshness` catches stale-mtime renames with
  negligible no-op overhead. *Inferred mitigation for kyubi:* make
  `just verify` assert that `verification results::` appears in the
  output (rejecting silent cache hits in CI), and track upstream fixes
  to `#3185`.

- **Silent `ensures` deletion
  ([verus#3188](https://github.com/verus-lang/verus/issues/3188),
  checked):** A malformed `#![trigger]` attribute on an `ensures` clause
  silently deletes the `ensures` clause without an error.
  *Inferred mitigation:* ban `#![trigger]` on `ensures` blocks in a
  static check or Dylint lint.

- **`-V check-api-safety` blind spots
  ([verus#3213](https://github.com/verus-lang/verus/issues/3213),
  [verus#3190](https://github.com/verus-lang/verus/issues/3190),
  [verus#3209](https://github.com/verus-lang/verus/issues/3209),
  [verus#3215](https://github.com/verus-lang/verus/issues/3215),
  checked):** `-V check-api-safety` does not check:
  - `ensures` clauses on public safe traits imported from dependency
    crates (`#3213`);
  - verified callables passed to methods of a client-implemented trait
    (`#3190`);
  - unwinding `Drop` implementations on generic type parameters in
    `no_unwind` functions (`#3209`);
  - `Tracked<T>` parameters of public safe functions, which unverified
    callers could forge via `Tracked::assume_new` (`#3215`).

  Kyubi's existing rules (no public traits with specs under D31, no
  `Tracked<T>` in public APIs) avoid `#3213`, `#3190` and `#3215`. Those
  restrictions should remain explicit until upstream fixes land.

### 1.2 Automated auditing of AI-written specifications

Nearly every entry in
[verification-ledger.md](../verification-ledger.md) records
*"Spec review: none by a person"*. Recent 2026 literature isolates the
failure modes that survive even kyubi's frozen-spec workflow:

- **Three failure surfaces (`Verified but Vacuous`,
  [arXiv:2611.05590](https://doi.org/10.48550/arxiv.2611.05590),
  2026-11-03, checked):** Decomposes verification quality into
  *Surface A* (verifier acceptance), *Surface B* (syntactic
  specification binding), and *Surface C* (semantic specification
  fidelity). Even in an architecture enforcing 100% Surface B binding by
  construction, 11.48% (MBPP-Rust) and 14.82% (VeriContest LC) of
  structurally verified Rust artifacts still failed hidden functional
  tests.
- **Verus-native semantic triviality checks (`VerusEval`,
  [arXiv:2610.26464](https://doi.org/10.48550/arxiv.2610.26464),
  2026-10-20, checked):** Encodes vacuity checks directly as Verus proof
  functions discharged by Verus itself: $T_1: P \equiv \text{false}$
  (unsatisfiable precondition) and $T_2: Q \equiv \text{true}$
  (tautological postcondition, evaluated without assuming $P$). If Verus
  *proves* either obligation, the specification is certified vacuous.
  This automates and generalizes the manual `assert(false)` checks
  kyubi's provers currently plant by hand.
- **Specification mutation testing (`MutDafny`,
  [ICSE 2026 / arXiv:2511.15403](https://doi.org/10.48550/arxiv.2511.15403),
  2025-11-20; `When Verification Is Not Agreement`,
  [arXiv:2611.07073](https://doi.org/10.48550/arxiv.2611.07073),
  2026-11-04, checked):** Introduces faults (mutants) into verified
  function bodies — flipping comparisons, swapping match arms, dropping
  checks — and re-runs the verifier. A mutant that still verifies
  exposes an underspecified `ensures` clause (for example, missing
  converses such as those advisor review caught in
  `kyubi-core::registry`).
- **Executable spec oracles with `exec_spec_unverified!` (and why not
  `exec_spec_verified!` yet):**
  [testing-and-automation.md](../testing-and-automation.md#5-property-and-model-based-tests)
  notes that shell differential tests call `kyubi-core`'s exec functions
  because Verus erases specs. Verus
  [PR #2147](https://github.com/verus-lang/verus/commit/a0216a454d925296e8bcf14643996e19729f2f73)
  (2026-02-25, checked) renamed `exec_spec!` to `exec_spec_verified!`
  and added `exec_spec_unverified!` specifically to compile `spec fn`
  definitions (using primitive integers, `Seq`, `Map`, `Set`,
  `SpecString` and bounded quantifiers; not `int`/`nat`/`real`) into
  runnable Rust for testing specifications on example inputs and
  property-test suites
  ([Verus guide: `exec_spec`](https://verus-lang.github.io/verus/guide/exec_spec.html),
  checked).
  - *Warning on `exec_spec_verified!`:*
    [verus#3177](https://github.com/verus-lang/verus/issues/3177)
    (checked) documents soundness mismatches in
    `vstd::contrib::exec_spec`'s `#[verifier::external_body]`
    translations (for example, `Slice::exec_contains` calling
    `PartialEq` instead of `ExecSpecEq`, plus overflow and signed
    Euclidean division discrepancies). Keep `exec_spec_verified!` out of
    shipping `kyubi-core` code until `#3177` is fixed, while using
    `exec_spec_unverified!` only inside test harnesses.

### 1.3 Solver diversity with `cvc5`

Verus [PR #3205](https://github.com/verus-lang/verus/pull/3205) (merged
2026-10-15, checked) added `-V cvc5-smtlib` to decouple cvc5-compatible
SMT-LIB emission from solver invocation, and
[PR #3241](https://github.com/verus-lang/verus/pull/3241) (2026-10-16,
checked) upgraded the cvc5 pin from `1.1.2` to `1.3.4` (roughly twice as
fast on Verus queries: 7.1 s vs 13.0 s on `examples/vectors.rs`, against
1.1 s on Z3). Note that cvc5 does not support per-function `--rlimit`
(`source/CODE.md`, checked). *Inferred:* running a nightly Linux CI job
that cross-checks `kyubi-core` and `kyubi-socks` under `cvc5` reduces
single-solver trust in Z3 without affecting developer latency.

## 2. Planned Verus capabilities and complementary Rust verifiers

- **Field `&mut` borrows under `#[verifier::type_invariant]`
  ([verus#1851](https://github.com/verus-lang/verus/discussions/1851),
  active through 2026-07-16, checked):** Verus's first-class mutable
  reference overhaul (`migration-mut-ref.md`, now default without
  `-V new-mut-ref`) introduced prophetic `final(x)` and `&mut` pattern
  matching. `#1851` designs late invariant restoration so a type
  invariant may be temporarily broken while mutating fields via `&mut`
  and re-established at function boundaries. Once shipped,
  `kyubi-core::layout` can drop its whole-arena clone workaround
  ([verification-ledger.md](../verification-ledger.md#2026-11-29-workspace-and-layout-tree-partly-verified)).
- **`tokenized_state_machine!` (available today, unused in kyubi):**
  [verus.md](../implementation/verus.md#module-shape-and-naming) notes
  that no kyubi component uses `Tracked<T>` ghost state. Verus's
  `tokenized_state_machine!` macro proves multi-step protocol invariants
  using linear, zero-runtime-cost `Tracked` tokens. *Inferred:* for
  verified islands (D18) such as Tor slot leases, `ConnectGate` state
  transitions, or key-pool lifecycles, tokenized state machines allow
  proving protocol-level invariants across steps rather than isolated
  pure functions.
- **Async verification and Logical Atomicity in Verus (in progress):**
  [PR #1839](https://github.com/verus-lang/verus/pull/1839),
  [Discussion #1873](https://github.com/verus-lang/verus/discussions/1873)
  (open invariants around `.await` yield points),
  [PR #2589](https://github.com/verus-lang/verus/pull/2589) (2026-06-23,
  proxy async functions preserving `Send` auto-traits), and
  [PR #2326](https://github.com/verus-lang/verus/pull/2326) (updated
  2026-07-11, Iris-inspired logical atomicity) are active upstream
  efforts (checked). None is ready for production use today, but this is
  the long-term path to shrinking exception class EX-4.
- **Kani `Autoharness` for shell crates (informs Q84):** In September
  2026, the
  [Rust Foundation reported](https://rustfoundation.org/media/how-the-rust-standard-library-verification-contest-scaled-past-manual-proof-engineering/)
  (checked) that AWS Kani's MIR-level `Autoharness` automatically
  generated 16,748 harnesses across `core`/`alloc`/`std` with no source
  changes and verified 11,970 functions against OOB access,
  null/dangling pointers, uninitialized memory and overflow (skipping
  ~9,600 generic functions due to monomorphization). *Inferred:* this
  substantially lowers the maintenance burden of adopting Kani in Linux
  CI ([Q84](../open-questions.md#for-the-user)) for concrete EX-1/EX-5
  shell code (`kyubi-net` stdout parsing, `kyubi-ui` pixel rounding,
  `kyubi-media` header scanners).
- **Complementary refinement-type and deductive verifiers:** In
  `verify-rust-std` (checked 2026-12-04), **Flux** (liquid refinement
  types), **Kani**, **ESBMC**, **KMIR**, **RAPx** and **VeriFast** are
  approved tools, and **Creusot** (now supporting linear ghost types
  alongside prophecies, using Z3/cvc5 without Alt-Ergo) was cleared for
  CI integration in September 2026
  ([verify-rust-std#493](https://github.com/model-checking/verify-rust-std/issues/493)).
  **Thrust** ([PLDI 2025](https://dl.acm.org/doi/10.1145/3729333),
  checked) combines CHC-based refinement type inference with prophecy
  variables for automated mutable-borrow proofs, and **Gillian-Rust**
  ([PLDI 2025](https://dl.acm.org/doi/full/10.1145/3729289), checked)
  pairs separation-logic verification of unsafe code with Creusot for
  safe code. None replaces Verus for `kyubi-core`, but Flux is a
  watchlist candidate for lightweight shell invariants where full Verus
  proofs are disproportionate.

## 3. Upcoming Rust type system and language extensions (2026–2027)

Checked against
[Rust Project Goals 2026](https://goals.rust-lang.org/2026/goals.html)
and upstream tracking issues on 2026-12-04:

| Extension | Status (2026-12-04) | Relevance to kyubi (inferred) |
|---|---|---|
| **Immobile types and guaranteed destructors (`Move`, `Destruct`, `Forget`)** ([goals/2026/move-trait](https://goals.rust-lang.org/2026/move-trait.html), `rust-lang/goals#635`, `rust#149607`, plus *Control over Drop semantics*) | Accepted 2026–2027 goal; compiler MVP and RFC in progress | Upgrades kyubi's capability tokens (`EgressPermit`, `KeyPoolPermit`, `SendPermit`, `ReceiptPermit`) from *affine* (`#[must_use]`) to *linear* (`!Destruct` must-move types that cannot be silently dropped on error paths). `!Forget` guarantees cleanup destructors run — enabling safe scoped async spawn for account actors, guaranteed `zeroize`, and reliable throwaway-slot revocation. |
| **Rust Contracts and ownership assertions** (`#![feature(contracts)]`, [rust#128044](https://github.com/rust-lang/rust/issues/128044), [goals/2026/contracts-ownership-assertions](https://goals.rust-lang.org/2026/contracts-ownership-assertions.html), `goals#734`) | Experimental on nightly (`core::contracts::{requires, ensures}`); `owned`/`alloc_block` separation-logic assertions with Miri runtime checking accepted for 2026 | Gives unverified shell crates and `kyubi-platform` `unsafe` FFI wrappers a tool-agnostic contract syntax checked dynamically by Miri and statically by Kani/Flux. |
| **Pattern types** (`#![feature(pattern_types)]`, [rust#123646](https://github.com/rust-lang/rust/issues/123646), [rust#136574](https://github.com/rust-lang/rust/issues/136574), Kangrejos Sep 2026 talk) | On nightly; MVP in `core` and well-formedness work active (`#157841`) | Encodes range and variant invariants in types (`u16 is 1..=65535` for ports, `u8 is 0..8` for account markers, `Result is Ok(_)`), eliminating unchecked indexing and wrapper boilerplate in shell code. |
| **Polonius Alpha and View Types** ([roadmap-borrow-checker-within](https://goals.rust-lang.org/2026/roadmap-borrow-checker-within.html), `rust#156016` merged 2026-06-18) | Polonius Alpha pursuing stabilization in 2026; view types in compiler experiment with AST support merged | View types allow field-level borrow signatures (`&mut {arena, focus} self`), removing whole-struct borrow conflicts and interior-mutability workarounds in `kyubi-ui` reconciliation and actors. |
| **Native `dyn` async traits (AFIDT) and RTN** ([roadmap-just-add-async](https://goals.rust-lang.org/2026/roadmap-just-add-async.html)) | 2026–2027 goals, built on the next-gen trait solver | Removes `Pin<Box<dyn Future>>` / `async-trait` workarounds on `dyn FeatureModule` and `AccountHandle`, making `Send` bounds static and explicit. |
| **Executable Rust specification (`a-mir-formality` + `MiniRust`)** ([goals/2026/executable-spec](https://goals.rust-lang.org/2026/executable-spec.html)) | Accepted 2026 multi-year goal | Long-term soundness baseline for rustc's trait solver, borrow checker and unsafe operational semantics. |

## 4. Compiler-level enforcement and high-correctness crates

### 4.1 Custom rustc lints with `dylint`

[`dylint`](https://crates.io/crates/dylint) (`6.4.0`, 2026-11-10, MIT OR
Apache-2.0, MSRV 1.98; checked on crates.io) runs custom
project-specific lints as dynamic libraries inside `rustc` with full
HIR, MIR and type information, and pairs with `dylint_testing` (`6.4.0`)
for UI regression tests.

Kyubi's current `clippy.toml` and `syn` source walks (`inventory.rs`,
`log_events`) cannot see resolved types or trait implementations
([rust.md](../implementation/rust.md#sanctioned-sites) explicitly notes
that `TryFrom<SystemTime> for jiff::ZonedDateTime` escapes
`disallowed-methods`). *Inferred:* a workspace-local Dylint library
could enforce four rules statically:

1. **Trait-level and ambient-authority bans:** catch
   `TryFrom<SystemTime> for jiff::ZonedDateTime`, `std::env::var*`
   outside sanctioned startup code, and raw `std::fs` outside storage
   modules.
2. **Type-level log-privacy tainting (D22, R5):** mark sensitive types
   (`OwnedUserId`, `OwnedRoomId`, `OwnedEventId`, `SecretString`, raw
   homeserver URLs/tokens) with a marker trait `Sensitive` and reject
   passing any `Sensitive` value into `tracing::*!` fields, `format!` or
   `thiserror` display strings across macro expansions.
3. **Static sans-IO enforcement (D18):** flag domain branching or loops
   inside `async fn` bodies in `kyubi-matrix` and `kyubi-net`.
4. **Permit-linearity approximation (until `!Destruct` ships):** reject
   storing `EgressPermit`, `KeyPoolPermit`, `SendPermit` or
   `ReceiptPermit` in struct fields or dropping them without an explicit
   consumption/cancellation call.

### 4.2 Capability-based filesystem I/O and crash-safe atomic writes

Reading kyubi's current storage code on 2026-12-04 turned up two
concrete durability and race issues (checked in source):

- `crates/kyubi-matrix/src/storage/sealed.rs` (`write_atomically`,
  L161–183) writes a unique temp file with `File::create_new`, calls
  `file.sync_all()`, and calls `std::fs::rename(&temp, path)`, but
  **does not `fsync` the parent directory** on Unix and relies on
  directory ACLs rather than creating the temp file with `0600` mode
  bits. On Linux/ext4/XFS/APFS, a power loss after `rename` without a
  parent-directory `fsync` can leave the directory entry reverted or
  missing even after `Ok(())`.
- `crates/kyubi-settings/src/write.rs` (`write_atomic`, L294–325) uses
  `File::create` with `.{name}.{pid}.tmp` (not `create_new`, so two
  concurrent writes in one process collide on the same temp path),
  resolves symlinks via `symlink_metadata` + `canonicalize` (a TOCTOU
  window), applies old permissions *after* writing, and also omits
  parent-directory `fsync`.

[`cap-std`](https://crates.io/crates/cap-std) (`4.0.3`, 2026-08-20,
Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT; supports Linux,
macOS, FreeBSD and Windows; checked on crates.io) provides
capability-based `Dir` handles that prevent `..` traversal and symlink
escapes outside a root directory. *Inferred:* scoping
`<data>/accounts/`, `<config>/layouts/`, settings files and attachment
save targets through `cap_std::fs::Dir` and a single shared crash-safe
atomic writer (unique `create_new`, `0600` at open on Unix, file
`sync_all`, rename, parent directory `sync_all` on Unix) eliminates both
path-escape and power-loss bugs across crates.

### 4.3 Compile-time branding, typed indices and safe binary parsing

- **Lifetime branding
  ([`generativity`](https://crates.io/crates/generativity) and
  [`qcell`](https://crates.io/crates/qcell) `0.5.5`, 2025-09-17,
  MIT/Apache-2.0, MSRV 1.60; checked):** Invariant lifetime brands make
  it a compile-time error to pass a key or index minted for Account A
  (or Layout A) into Account B's actor or a different arena, replacing
  runtime `NoSuchRow` / wrong-account checks in scoped operations with
  zero runtime overhead (*inferred*).
- **Typed index vectors
  ([`typed-index-collections`](https://crates.io/crates/typed-index-collections)
  `1.1.0`; version from snippet):** `TiVec<RowIdx, T>` prevents
  accidentally indexing one `Vec` with another's `usize` in `kyubi-ui`
  lists and registries (*inferred*).
- **Audited zero-copy parsing
  ([`zerocopy`](https://crates.io/crates/zerocopy) `0.8.66`, 2026-11-25,
  BSD-2-Clause OR Apache-2.0 OR MIT, MSRV 1.56; checked):**
  `TryFromBytes` and byte-order-aware integer types replace hand-written
  slice indexing and endianness casts in binary format scanners
  (`kyubi-media` container/EXIF inspection or IPC framing) with
  compile-time size and alignment checks (*inferred*).

### 4.4 OS-kernel sandboxing as defense-in-depth

Even a fully verified `kyubi-core` cannot stop a bug in an unverified
dependency (`matrix-sdk`, `reqwest`, `rustls-platform-verifier`, `arti`,
`image`, or the user's `ffmpeg` under D51) from opening an unauthorized
socket or reading another account's files.

- **Linux:** [`landlock`](https://crates.io/crates/landlock) (`0.4.8`,
  2026-11-20, MIT OR Apache-2.0, MSRV 1.77; checked on crates.io) and
  [`seccompiler`](https://crates.io/crates/seccompiler) (seccomp-bpf
  jailing; checked) let unprivileged processes restrict themselves.
  *Inferred kyubi applications:*
  - confine `kyubi-tor` to `<data>/tor/state`, `<cache>/tor` and
    loopback bind, denying all access to `<data>/accounts/` and
    `<config>/`;
  - confine the `ffmpeg` child process (D51) with zero network access
    and read-only access to the single private input tempfile, directly
    addressing the Tor-leak risk in
    [Q107](../open-questions.md#settled-by-a-test-or-prototype);
  - when `network.require_tor = true`, apply a Landlock TCP / seccomp
    policy on `kyubi` itself blocking UDP (`SOCK_DGRAM`) and any
    non-loopback `connect()`, enforcing D6 in the kernel.
- **Windows (`kyubi-platform`):** *Inferred:* confine `kyubi-tor` and
  `ffmpeg` inside restricted Job Objects (kill-on-close, no child
  spawning), and run `ffmpeg` inside an AppContainer without
  `internetClient` capability so it cannot touch the network or user
  files.

### 4.5 Build-matrix and release-artifact hardening

- **[`cargo-hack`](https://crates.io/crates/cargo-hack) (`0.6.46`,
  2026-11-01, Apache-2.0 OR MIT, MSRV 1.85; checked):**
  `cargo hack check --feature-powerset` verifies that no combination of
  Cargo features (`automation`, `leak-harness`, `helper-override`,
  `kyubi-feature-*`) fails to compile or silently unifies banned
  features such as `reqwest/system-proxy` (*inferred*).
- **[`cargo-auditable`](https://crates.io/crates/cargo-auditable)
  (`0.7.8`, 2026-11-25, MIT OR Apache-2.0; checked):** Embeds a
  deterministic, timestamp-free dependency SBOM into compiled binaries
  (Linux, Windows and macOS supported) without breaking reproducible
  builds. *Inferred:* complements `just release-check` by allowing
  direct verification from the release binary that dev-only crates
  (`kyubi-automation`, `gpui/test-support`) and vulnerable transitive
  versions are absent.

## 5. Testing and dynamic verification for non-static properties

### 5.1 Multi-actor model checking and deterministic simulation

`kyubi-core` proves single synchronous step functions, not how Tokio
tasks, channels and external failures interleave (illustrated by the
intermittent cross-signing timeout in `TODO.md`).

- **[`stateright`](https://crates.io/crates/stateright) (`0.31.0`,
  2025-07-27, MIT; checked):** Embedded Rust actor model checker
  supporting safety (`always`), nontriviality (`sometimes`),
  experimental liveness (`eventually`), symmetry reduction and pluggable
  network semantics (lossy, reordering, duplicating). *Inferred:* plug
  `kyubi-core`'s actual step functions (Tor supervisor, helper restart
  and lease re-registration; key-pool coordinator across accounts
  starting/locking/lagging, settings watch/edit/reload) directly into
  Stateright to model-check interleavings and recovery liveness.
- **[`turmoil`](https://crates.io/crates/turmoil) (`0.7.2`, 2026-04-24,
  MIT; checked):** Single-threaded deterministic simulation of TCP/UDP
  networks (partitions, delays, drops) plus an `unstable-fs` feature
  providing simulated filesystem crash-consistency testing
  (`sim.crash()`, `Builder::fs_sync_probability()`). *Inferred:* tests
  both `kyubi-net` supervisor failure paths and `sealed.rs`/`write.rs`
  crash durability (where it would expose missing parent-dir `fsync`s).
- **[`shuttle`](https://crates.io/crates/shuttle) (`0.9.11`, 2026-12-02,
  Apache-2.0; checked) and [`loom`](https://crates.io/crates/loom)
  (`0.7.3`, 2026-11-08, MIT, MSRV 1.73; checked):** Previously noted in
  [rust-tooling-testing.md](rust-tooling-testing.md#2-testing) but not
  yet adopted in
  [testing-and-automation.md](../testing-and-automation.md). *Inferred:*
  use `loom` for exhaustive C11 memory-model checking of small
  primitives (`ConnectGate`, `kyubi-automation` log ring buffer) and
  `shuttle`'s Probabilistic Concurrency Testing (`check_pct`) for
  multi-account actor and key-pool interleavings.

### 5.2 Shell mutation testing

[`cargo-mutants`](https://crates.io/crates/cargo-mutants) (`27.1.0`,
2026-06-02, MIT, MSRV 1.88; works with `cargo nextest` and `--in-diff`
for PRs; checked; noted as optional in
[rust-tooling-testing.md](rust-tooling-testing.md#2-testing)).
*Inferred:* running `cargo mutants --in-diff` on `kyubi-net`,
`kyubi-matrix`, `kyubi-settings` and `kyubi-ui` directly tests
principle #1 of
[testing-and-automation.md](../testing-and-automation.md#principles) —
that shell tests actually fail when a core permit check or branch is
mutated.

### 5.3 Unified fuzz/property/Kani harnesses and differential fuzzing

- **[`bolero`](https://crates.io/crates/bolero) (`0.13.7`, 2026-10-03,
  MIT, MSRV 1.68; checked; noted in
  [rust-tooling-testing.md](rust-tooling-testing.md#2-testing)):** A
  single `bolero::check!` harness runs under `cargo test` on Windows,
  under `libFuzzer`/AFL in Linux CI, and under Kani, avoiding duplicate
  harnesses across `kyubi-socks`, `kyubi-settings`, `formatted_body`
  sanitization and `kyubi-media`.
- **Differential fuzzing (*inferred*):**
  - `kyubi-core::ids` against `ruma`'s own identifier and URI parsers;
  - `kyubi-media` metadata stripping checked by three independent
    readers (`kamadak-exif`, `nom-exif` and `exiftool` in CI);
  - `kyubi-core::rich_text` HTML sanitization compared against an
    independent sanitizer (`ammonia` / `nh3`) on adversarial markup.

### 5.4 Runtime temporal trace verification over `D22` logs

Because kyubi pins its structured JSONL log schema (`D22`), an e2e
post-processor can validate temporal invariants over every `just e2e`
trace (*inferred*):

- **D6 gate ordering:** no `net.request_sent` for a `tor` account
  between `tor.helper_exited` and `tor.gate_opened`;
- **D46 permit ordering:** every `key_pool.decrypt` preceded by
  `key_pool.permit_issued` for the same `(requester, decrypter, event)`
  with no intervening `key_pool.disabled` or `acct.unknown_token`;
- **AS-1 terminal sign-out:** after `acct.unknown_token`, no subsequent
  `acct.sync_started` or `acct.message_sent` for that `acct-id` until
  re-login.

### 5.5 Statistical timing-linkage tests, memory forensics and native sanitizers

- **Empirical D11 timing-linkage test (*inferred*):**
  `kyubi-core::timing` proves properties of the delay schedule, not that
  the live runtime avoids lockstep bursts across shared Tokio workers,
  SQLite checkpoints or Tor helper restarts. Recording fake-SOCKS
  request timestamps across 2–4 live accounts and testing inter-arrival
  independence (cross-correlation and two-sample Kolmogorov-Smirnov test
  against independent uniform draws) empirically checks D11 and informs
  [Q120](../open-questions.md#for-the-user).
- **Post-drop secret memory forensics (*inferred*):** `zeroize` does not
  prevent plaintext copies from lingering in `serde_json`, `reqwest`
  headers, `matrix-sdk` or GPUI `Input` buffers. A fixture test can
  inject unique 32-byte sentinel tokens/passphrases, run login →
  lock/sign-out → drop, then scan the process's own readable heap/stack
  pages (`/proc/self/mem` on Linux; `VirtualQuery` + read on Windows)
  for surviving sentinels.
- **Native C/C++ sanitizers and Miri (*inferred*, building on
  [rust-tooling-testing.md](rust-tooling-testing.md#2-testing)):**
  Rust's safety guarantees do not cover `libsqlite3-sys`, `aws-lc-sys`,
  `tor-dirmgr` compression or native font libraries. A nightly Linux job
  running ASan/UBSan (`-Z sanitizer=address`) on `kyubi-matrix`,
  `kyubi-media` and `kyubi-tor` tests covers that native surface, while
  `cargo +nightly miri test` (`-Zmiri-many-seeds`) checks erased
  `kyubi-core`, `kyubi-socks` and `kyubi-platform`'s pure helper logic.

## 6. Prioritization summary (inferred)

| Horizon | Technique | Effort | Primary risk closed |
|---|---|---|---|
| **Now** | Guard `just verify` against `#3185`/`#2737` silent cache hits; ban `#![trigger]` on `ensures` (`#3188`) | Low | Silent unverified pass or dropped `ensures` in CI |
| **Now** | Fix `sealed.rs` and `kyubi-settings/src/write.rs` (parent-dir `fsync`, unique `create_new`, `0600` on open) + `cap-std` for data/config dirs | Low–Med | Power-loss corruption; symlink/path-traversal TOCTOU |
| **Now** | `VerusEval`-style $T_1$/$T_2$ vacuity checks + exec mutation against Verus specs + `exec_spec_unverified!` test oracles | Medium | Weak or vacuous AI-written specifications (Surface B → C) |
| **Now** | Temporal trace verifier over `D22` JSONL logs in `just e2e` | Low | Cross-actor D6 / D11 / D46 ordering defects in live runs |
| **Next** | Workspace `dylint` library (`Sensitive` log taint, sans-IO check, `TryFrom<SystemTime>`, permit linearity) | Medium | Shell violations `clippy.toml` and `syn` walks miss |
| **Next** | `cargo-mutants --in-diff` on shell crates + `bolero` unified fuzz/proptest + `cargo-hack` powerset + `cargo-auditable` | Medium | Weak shell tests, parser panics, feature-unification regressions |
| **Next** | OS sandboxing (`landlock`/`seccompiler` on Linux; Job Objects/AppContainer on Windows) for `kyubi-tor`, `ffmpeg` (D51) and `require_tor` | Medium | Kernel-enforced D6/D16 against dependency bugs |
| **Next** | `stateright` + `turmoil` (`unstable-fs`) + `shuttle`/`loom` on Tor supervisor, key-pool coordinator, `ConnectGate` and atomic storage | Med–High | Async/concurrency races and crash-recovery defects |
| **Nightly CI** | `cvc5 1.3.4` cross-check (`-V cvc5-smtlib`) + Kani `Autoharness` (Q84) + Linux ASan/Miri + post-drop memory scan + D11 timing stats | Medium | Z3 soundness, native C/C++ UB, memory and timing side channels |
| **Watchlist (2026–2027)** | Rust `!Destruct`/`!Forget`, `pattern_types`, `core::contracts` + Miri ownership assertions, Polonius/View Types; Verus `#1851` (`type_invariant` + `&mut`) and async verification | Track on bumps | Linear capability tokens, zero-clone verified `Layout`, narrower EX-4 |
