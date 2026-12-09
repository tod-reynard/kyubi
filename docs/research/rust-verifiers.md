# Research: Rust verifiers in addition to or in place of Verus (2026-12-09)

> Research record made on 2026-12-09. It is kept as frozen evidence and
> is not maintained: where it and the design docs disagree, the design
> docs decide.

## Answers

**Was Verus the wrong choice to begin with, and should kyubi replace
it?** No. Neither retrospectively from day zero nor as a migration today
does any other Rust verifier beat Verus for kyubi's verified core. Kani,
Creusot, hax and Aeneas all lack native Windows support and all require
pinned Rust nightlies or separate OCaml, Why3 or Lean toolchains. Verus
is the only general-purpose deductive verifier for Rust in December 2026
that ships first-tier Windows binaries, targets a stable Rust release
(`1.100.0`, [D1](../architecture.md#decision-records)), enforces a
mechanical anti-cheat boundary (`--no-cheating` with
`#[verus::trusted]`) for AI-written proofs, and checks the compiled Rust
directly without an extraction layer. Just as important, the defects
found in kyubi's own
[2026-12-06 Verus audit](../audits/2026-12-06-verus.md) — unreviewed
specifications, consistent code-and-spec misreadings, shell boundary
bugs, async ordering and GPUI lifecycle defects — would happen under
Creusot, hax or Aeneas as well. Replacing Verus would trade a working
gate on 3,719 verified items for a harder toolchain without touching the
dominant bug classes.

**Should kyubi use other verifiers in addition to Verus?** Only one
earns a place: **Kani**, in a narrow, Linux-CI-only supplementary role
([Q84](../open-questions.md#for-the-user)), contingent on a short
compatibility spike. Kani covers three concrete surfaces Verus cannot
reach well: EX-1 floating-point arithmetic (isolated from GPUI), EX-5
hand-written byte scanners such as `kyubi-media`'s JPEG/GIF walkers and
format sniffer, and bounded differential checks over erased `kyubi-core`
and `kyubi-socks`. Kani does *not* cover kyubi's `unsafe` code (all 48
`unsafe` blocks are Win32 FFI calls, which Kani neither runs on Windows
nor models) or any async/GPUI code. **Creusot**, **hax**, **Aeneas**,
**Prusti** and **VeriFast** add too little disjoint coverage over Verus
to justify a second proof stack. **Flux** is the only other
Windows-native verifier and stays on a long-term watchlist for
lightweight numeric/bounds checks in shell crates, blocked today by its
quantifier-free logic, nightly pin and compiler-crash rate on complex
crates.

## Scope, method and retrieval limits

This record evaluates **hax**, **Kani**, **Creusot** and **Aeneas** (and
briefly **Flux**, **Prusti**, **VeriFast**, **ESBMC**, **KMIR**,
**RAPx** and **Corten**) against kyubi's actual codebase and constraints
as of **2026-12-09**:

- **Measured repository baseline (2026-12-09):** 38 components (across
  40 public modules) in `kyubi-core` (121,052 raw `.rs` lines, 3,595
  verified items as of the last ledger entry on 2026-12-07) and 1
  component in `kyubi-socks` (3,539 raw `.rs` lines, 124 verified
  items), totalling 39 numbered components in
  [verification.md](../verification.md#summary) and 124,591 of 242,351
  `.rs` lines across `crates/` and `tor/` (51.4%). Four shell crates
  (`kyubi-matrix`, `kyubi-settings`, `kyubi-media`, `kyubi-tor`) were
  wired as empty verified-island crates on 2026-12-07 (`89c1da1`);
  `verify-heavy` runs on Linux CI only because `kyubi-matrix`'s
  39,141-character rustc command line exceeded Windows' 32,767-character
  limit (`22ff077`). Across the entire repository, `rg` counts 48
  `unsafe {` blocks (plus one `unsafe fn`): 34 blocks and 1 `unsafe fn`
  in `crates/kyubi-platform/src/windows.rs`, 13 blocks in
  `crates/kyubi-ui/src/secret_clipboard.rs`, and 1 block in
  `crates/kyubi-ui/src/capture.rs` — every one a Win32 FFI call (the
  planned Linux `prctl` call in D35 is not yet implemented).
- **Primary sources checked (2026-12-09):** upstream repositories,
  changelogs, CI workflows, release assets and user guides for
  `cryspen/hax`, `model-checking/kani`, `creusot-rs/creusot`,
  `AeneasVerif/aeneas`, `AeneasVerif/charon`, `flux-rs/flux`,
  `prusti/prusti`, `verus-lang/verus`, `model-checking/verify-rust-std`,
  `microsoft/SymCrypt` (`feature/verifiedcrypto`),
  `Beneficial-AI-Foundation/curve25519-dalek-lean-verify` and
  `SparsePostQuantumRatchet-verify`; crates.io metadata for
  `kani-verifier` and `creusot-std`; and 2025–2026 peer-reviewed and
  preprint studies retrieved via Machine Library (`arXiv:2607.01504`,
  `arXiv:2606.17374`, `arXiv:2605.30106`, `arXiv:2610.03994`,
  `arXiv:2512.18436`, `arXiv:2509.22908`, `arXiv:2609.04372`,
  `arXiv:2610.26464`, plus the June 2026 ETH Zurich Prusti thesis).

Following the repository glossary, **verified** means proved by Verus;
**checked** means a primary source or repository file was read;
**model-checked** describes Kani's CBMC analysis; **inferred** marks a
fit judgment not established by an experiment in kyubi; **untested**
marks tool behavior not run locally here.

**Retrieval and testing limits:**

- None of hax, Kani, Creusot, Aeneas, Flux or Prusti was installed or
  executed on this machine (per the toolchain rule in
  [AGENTS.md](../../AGENTS.md#the-toolchain)). In particular, whether
  erased `vstd` (`0.0.0-2026-11-22-0344`) compiles cleanly under Kani's
  nightly rustc (`nightly-2026-08-21` in Kani 0.68.0) is **untested**.
- `creusot-rs/creusot`'s main `.github/workflows/ci.yml` returned not
  found; Creusot CI observations rest on its `nightly.yml`,
  `guide.creusot.rs/installation.html`, `CHANGELOG.md` and open issue
  `#1017`.
- `arXiv:2607.01504` (Kani) and `arXiv:2606.17374` (`verify-rust-std`)
  were read up to 28,000 characters each (covering architecture,
  contracts, Autoharness, VeriFast and tool comparisons, but not their
  closing evaluation appendices).

## 1. Comparison of Rust verifiers (December 2026)

Every version, platform and toolchain cell below was checked against
upstream sources on 2026-12-09.

| Verifier | Checked version / date | Paradigm & backend | Rust toolchain | Native Windows | Plain stable `cargo build` | Unsafe / floats / async | Anti-cheat & TCB | Licence |
|---|---|---|---|---|---|---|---|---|
| **Verus** (baseline) | `0.2026.12.06.d8ac11a` (kyubi pins `0.2026.11.22.1ce6a59`) | Deductive SMT (Z3; optional cvc5, Singular); inline Rust + ghost/tracked | **Stable** `1.100.0` | **Yes** (x86_64 & arm64 zips, bundled Z3) | Yes (`vstd` erases macros) | Unsafe pointers via tracked perms; partial floats; **no async** | `--no-cheating` + `#[verus::trusted]` confinement; `-V check-api-safety`; trusts Verus + Z3 | MIT |
| **Kani** | `0.68.0` (2026-09-16; `main` on `nightly-2026-11-23`) | Bit-precise BMC on MIR -> GOTO -> CBMC (MiniSat/CaDiCaL/Z3/cvc5/Bitwuzla); experimental contracts | Pinned **nightly** (`nightly-2026-08-21` in 0.68.0, isolated in `~/.kani/`) | **No** (`#1954` open 2026-11-06; Linux x86_64, macOS; WSL only) | Yes (`#[cfg(kani)]` harnesses invisible to `cargo build`) | **Yes** unsafe (no aliasing/unaligned UB); **yes** IEEE-754 floats (trig/sqrt over-approx); **no async** | No anti-cheat for `kani::assume`; experimental loop invariants unchecked for purity; trusts Kani + CBMC + solver | MIT OR Apache-2.0 |
| **Creusot** | `0.16.0` (2026-12-02) | Deductive SMT (Why3/Coma + `why3find`: Z3, CVC5, CVC4, Colibri2, Alt-Ergo); Pearlite + linear ghost | Pinned **nightly** (`nightly-2026-10-26`) + OCaml/opam | **No** (`#1017` open; Linux & macOS; WSL only) | Yes since `0.4.0` (`creusot-std` erases on stable; `#[erasure]` check since `0.6.0`) | Linear ghost pointers; **no raw-ptr reasoning without ghost perms**; no trait objects; **no async** | `#[trusted]` (module-inheritable) + `extern_spec!`; no `--no-cheating` flag or API-safety check; partial correctness by default (`#[check(terminates)]` opt-in) | LGPL-2.1 (Alt-Ergo non-commercial, avoidable) |
| **hax** | `0.5.0` (2026-11-09) | Extraction from THIR/MIR to Lean 4 (via Charon+Aeneas since `0.4.0`), F* (stable), ProVerif/Rocq/SSProve/EasyCrypt (exp.) | Stable `cargo-hax` + Charon pinned **nightly** (`nightly-2026-10-31` / `11-25`) + target prover (Lean/F*/opam) | **No** (explicitly dropped in `0.4.0`; Linux & macOS arm64; WSL only) | Yes (`hax-lib` erases attributes; lockstep version check) | **No unsafe**, no interior mutability, no `&mut` returns/aliasing (hax engine); **no async** | Proof checked by target prover kernel (Lean/F*); trusts extractor + `hax-lib`/`Assumptions/` models | Apache-2.0 |
| **Aeneas** (+ Charon) | `nightly-2026.12.07-7d2dc39` | Extraction from MIR -> LLBC (Charon) -> pure functional Lean 4 (most mature), HOL4, Coq/Rocq, F* | Charon pinned **nightly** (`nightly-2026-11-25`) + OCaml 5 / Nix + Lean 4 (`v4.31`–`v4.36`) | **No** prebuilt Aeneas binary (Charon runs on Windows since Apr 2025; Aeneas releases Linux/macOS only) | Yes (zero Rust-source dependency required; external extraction) | **No unsafe**, no concurrency, no interior mutability, no `&mut` in generics, no nested-loop `return`; **no async** | Lean kernel checks proofs (`#print axioms`); trusts Charon + Aeneas + `FunsExternal.lean` stdlib models | Apache-2.0 |
| **Flux** | `nightly-2026-12-05` | Liquid refinement types on MIR (`liquid-fixpoint` + Z3); automatic loop-invariant inference | Pinned **nightly** (`nightly-2026-10-22`) | **Yes** (x86_64 Windows `install.ps1`, bundled solvers) | `flux-rs` git dep (`#[flux::...]` / `flux_rs::attrs`) | Limited/conservative unsafe (no pointer-stored values); quantifier-free FOL only; **no async** | `#[flux::trusted]`; trusts Flux + liquid-fixpoint + Z3 | MIT |
| **Prusti** | `v-2026-11-27-1309` (nightly; last stable `v-2024-02-28`) | Deductive SMT via Viper (mid-rewrite to Place Capability Graphs) | Pinned nightly + Java/Viper | **Yes** (prebuilt Win/Linux/macOS zips) | Yes (`prusti-contracts`) | Safe Rust focus; June 2026 study: 51.5% of `core`/`alloc` doctests fail/ICE/timeout | `#[trusted]`; trusts Prusti + Viper + Z3 | MPL-2.0 |

Other tools active in the 2026 `verify-rust-std` campaign and recent
literature — **VeriFast for Rust** (separation logic for raw-pointer
`unsafe` structures such as `LinkedList`, `arXiv:2606.17374`), **ESBMC**
(bounded model checker overlapping with Kani), **KMIR** (K-framework
symbolic execution of MIR), **RAPx** (abstract interpretation for
`unsafe` API safety conditions), **Gillian-Rust** (PLDI 2025 separation
logic + Creusot), and **Corten** (`arXiv:2609.04372`, Sep 2026,
foundational THIR semantics in Rocq/Iris) — target `unsafe` memory
safety or foundational proof-assistant research rather than safe
application logic. None changes the main conclusions below.

## 2. Was Verus the wrong choice to begin with?

### 2.1 Evaluating Verus from day zero

Even setting aside the 124,591 lines already written in `kyubi-core` and
`kyubi-socks`, Verus was the strongest fit in the 2026 Rust verifier
ecosystem for kyubi's founding requirements (R1, R8, D1, D15, D18):

1. **Windows development and dual-OS CI.** Kyubi's development machine
   is Windows x86_64 MSVC and CI gates Linux and Windows together
   ([ci.yml](../../.github/workflows/ci.yml)). Of the five serious
   functional verifiers (Verus, Kani, Creusot, hax, Aeneas),
   **Verus is the only one that runs natively on Windows.** Putting the
   primary core verifier behind WSL would break the single-shell local
   workflow and drop Windows from the core verification gate.
2. **One stable Rust compiler across the workspace (D1).** Verus pins a
   stable release (`1.100.0`, matching Zed/GPUI and exceeding
   `matrix-sdk` 0.20's MSRV of 1.96). Kani, Creusot, Charon/Aeneas and
   Flux all pin dated Rust nightlies, which drifts from the app's build
   toolchain and exposes large dependency graphs (`gpui-pre`,
   `matrix-sdk`, `arti`) to nightly breakage.
3. **Inline Rust with no extraction sync problem.** Kyubi's core is
   evolving application code (38 core components spanning layout,
   settings, key-pool policy, egress, polls, notifications, redaction,
   custom events, plus `kyubi-socks`). Extraction pipelines (hax,
   Aeneas) split every module into Rust source plus committed Lean/F*
   artifacts and external-model stubs that break across both application
   refactors and extractor bumps.
4. **Mechanical anti-cheat enforcement for AI provers.** Requirement R8
   explicitly tests AI-written proofs without human skeletons. Verus's
   `--no-cheating` combined with `#[verus::trusted]` module confinement
   and an empty `src/trusted.rs` makes proof cheating a hard CI error
   rather than a code-review hope. Creusot and Kani lack an equivalent
   compiler-enforced confinement gate; Creusot also leaves termination
   opt-in (`#[check(terminates)]`) rather than default.
5. **Property domain fit.** Kyubi implements no cryptographic primitives
   or protocols of its own (`matrix-sdk-crypto`, `rustls` and `arti` own
   all cryptography). Its core properties are quantified graph
   invariants, precedence lattices, finite-state policies, byte-grammar
   equivalences and ordering rules over unbounded `Vec`/`Seq`/`Map` —
   precisely the domain where SMT automation keeps proof-to-code ratios
   around 3:1 (kyubi measured 3.3:1 in the 2026-12-06 audit) and
   verification times around a minute.

### 2.2 Separating Verus's flaws from kyubi's methodology flaws

The [2026-12-06 Verus audit](../audits/2026-12-06-verus.md) documented
real costs and disappointing defect-yield numbers in kyubi's first week:
only 1 unreachable exec bug exposed by a failed proof against 44 shell
defects and 8 boundary defects in commit history; 12 of 30 twin mutants
(same mistake in code and spec) accepted; 0 human specification reviews
across 62 ledger entries; 63 rewrites of valid Rust for the tool; 48
whole-arena clones in `kyubi-core::layout`; and a Windows command-line
failure in `verify-heavy` on `kyubi-matrix` (`22ff077`).

Those pain points split cleanly into **three buckets**, and only the
smallest bucket is a Verus-specific disadvantage against a rival tool:

- **Bucket 1 — Shared by every deductive/extraction verifier (the
  biggest defects in kyubi).** Unreviewed specifications, twin bugs, 17
  undocumented grammar disagreements with `ruma`, finite tables copied
  verbatim into specs, `network.require_tor` passed as hardcoded
  `false`, ignored `_permit` parameters, GPUI focus/re-entrancy bugs and
  async actor races are *not* Verus failures. Moving `kyubi-core` to
  Creusot, hax or Aeneas would leave every one of them intact.
- **Bucket 2 — Self-inflicted by kyubi's experimental flag.** As the
  2026-12-06 audit showed (section 6), most of the awkward Rust in
  `kyubi-core` — no `?` operator in 121k lines, 342 `while` loops
  instead of `for`, no `vec[i]` or `vec!`, five hand-written string
  comparisons, `String ==` panicking `vir/src/safe_api.rs:212` — comes
  from enabling Verus's experimental `-V check-api-safety` flag, not
  from Verus itself. Replacing that flag with a lightweight source scan
  for kyubi's three actual public-API rules (no `requires`, no public
  traits with specs, no `impl Trait` returns) recovers idiomatic Rust
  inside Verus without switching verifiers.
- **Bucket 3 — Genuine Verus limitations where a rival is ahead today.**
  There are three real ones:
  1. **Mutable field borrows under `#[verifier::type_invariant]`**
     ([verus#1851](https://github.com/verus-lang/verus/discussions/1851),
     still open as of July 2026): forces `kyubi-core::layout` to clone
     the entire arena on every edit. **Creusot** already solves this
     with its `Invariant` trait (allowing invariants to be temporarily
     broken inside a function and restored when `&mut` lifetimes end).
  2. **Lack of concrete counterexamples and single-solver default
     (Z3):** Verus names the failing clause but prints no witness input.
     **Kani** produces concrete counterexamples; **Creusot**
     orchestrates multiple SMT solvers automatically via `why3find`.
     (Verus already has `-V cvc5-smtlib` with `cvc5 1.3.4` for solver
     diversity;
     [correctness-frontiers.md](correctness-frontiers.md#13-solver-diversity-with-cvc5).)
  3. **Inability to analyze floats, `unsafe` raw pointers without ghost
     permissions, or unmodified third-party crates:** **Kani** handles
     all three on bounded inputs.

None of Bucket 3 justifies replacing Verus. Two of the three
(counterexamples on bounded inputs and third-party/float checking) are
precisely what an additive Kani layer supplies; the first (`#1851`) is
an ergonomic workaround in an already-proved module whose arena holds
tens of panels.

### 2.3 What 2026 AI proof-generation evidence actually shows

Because kyubi is an AI-driven verification experiment (R8), the decisive
question is which verifier frontier coding agents prove reliably. The
2025–2026 literature shows two clear leaders — **Verus** and
**Lean 4 (via Aeneas/hax)** — and sparse published LLM-agent tooling for
Creusot or Flux:

- **Verus has the densest Rust LLM-verification ecosystem:** `AutoVerus`
  (OOPSLA/PACMPL 2025, `doi:10.1145/3763174`), `RAG-Verus` /
  `RepoVBench` (`arXiv:2502.05344`), `SAFE` (`arXiv:2410.15756`),
  `VeruSAGE-Bench` (`arXiv:2512.18436`, 849 system-level proof tasks
  across 8 Verus systems), `VerusEval` (`arXiv:2610.26464`) and kyubi's
  own ledger (39 components proved with zero human proof skeletons,
  including Opus 5.5 proving frozen specs written by Fable 5.2 under
  [D71](../architecture.md#decision-records)).
- **Lean 4 with Aeneas/Charon has strong 2026 AI-proving results — with
  major caveats for application code.** In October 2026,
  `arXiv:2610.03994`
  (*Solving VeriContest with a Lean-Backed Rust Verifier*, Asymptotic)
  translated 1,007 Verus competitive-programming problems into Lean 4
  via proprietary forks of Charon and Aeneas (`Rust-Prover`). Claude
  Opus 5.5 proved all 1,325 theorems (70% on the first iteration, median
  3.2 min and USD 1.17 per proof), and Sonnet 5.5 at low effort proved
  the 50 hardest theorems. On the 50 longest reference proofs under
  VeriContest's own Verus protocol, Opus 5.5 still proved 49 of 50 (36%
  first attempt, median 6.1 min and USD 0.92 per proof — slightly
  cheaper per proof than Lean, though slower and with possible
  training-data exposure).
- **Why `arXiv:2610.03994` does not overturn Verus for kyubi:**
  1. `Rust-Prover` relies on custom, non-upstream `#[spec]`/`#[pure]`/
     `#derive_spec` macros and forked Charon/Aeneas; even on small
     single-function LeetCode/Codeforces problems, 27 required manual
     re-encoding because of missing `char`/string specs, missing tuple
     element types, nested-loop exits and `HashMap` hasher axioms.
  2. In the Ethereum Foundation zkEVM experience report
     (`arXiv:2605.30106`, May 2026), AI provers (Aristotle, Aleph)
     closed control-flow and linear-arithmetic lemmas in Lean 4 well,
     while **loop invariants on Aeneas-extracted recursive functions and
     axiomatization of external interfaces remained manual**.
  3. On multi-module cryptographic crates (`microsoft/SymCrypt`
     `feature/verifiedcrypto`, checked 2026-12-09), Lean/Aeneas proofs
     ran 9.2:1 (SHA-3: 15,211 Lean lines for 1,656 Rust lines) to 17.9:1
     (ML-KEM: 37,989 Lean lines for 2,125 Rust lines) and took ~15
     minutes for `lake build` — 3x to 5x kyubi's Verus proof ratio and
     8x kyubi's CI verification time.

## 3. Tool-by-tool evaluation against kyubi's codebase

### 3.1 Kani (`kani-verifier` 0.68.0)

**What it is (checked 2026-12-09).** Kani compiles Rust MIR into CBMC
GOTO programs and dispatches bit-precise SAT/SMT queries (`MiniSat`,
`CaDiCaL`, `Z3`, `cvc5`, `Bitwuzla`), checking OOB access, integer
overflow, division/shift UB, panics, invalid discriminants, raw pointer
dereferences and custom `assert!`s automatically, with concrete
counterexamples on failure (`arXiv:2607.01504`, July 2026). Release
`0.68.0` (2026-09-16, CBMC 6.11.0, `nightly-2026-08-21`) added
`#[kani::loop_decreases]`, trait-method stubbing, JSON/SARIF export, and
major `Autoharness` expansions (slices, strings, `Vec`, raw pointers,
generic instantiation, `Debug`/`Display`, constructor-mined invariants).
In `verify-rust-std` (`arXiv:2606.17374`), `Autoharness` generated
16,748 harnesses with zero source edits and model-checked 11,970 stdlib
functions.

**Where Kani genuinely helps kyubi (*inferred* from source
inspection):**

1. **EX-5 hand-written byte scanners over untrusted attachment and
   protocol bytes:**
   - `crates/kyubi-media/src/parts.rs` (487 lines): hand-written JPEG
     marker/entropy-coded-data scanner (`jpeg`) and GIF block/sub-block
     walker (`gif`) plus `strip`, which slice arbitrary attachment bytes
     and wrap `img-parts` (`Png`, `WebP`). Bounded Kani harnesses (for
     example slices up to 16–32 bytes) exhaustively prove absence of
     panics, OOB slices and length-addition overflows across all byte
     patterns up to the bound — complementing `cargo-fuzz` with complete
     coverage of short malformed headers and concrete byte
     counterexamples.
   - `crates/kyubi-media/src/sniff.rs` (167 lines): `sniff`, `mime_of`,
     `iso_bmff`, `mpeg_layer3_sync` and `plain_text` inspect fixed
     header prefixes (at most 64 bytes for EBML/WebM). Because header
     inspection is naturally bounded, Kani can model-check exact
     allow-list properties (for example, magic bytes for TIFF/BMP/EXR
     never return `Some(_)`) with zero unwinding approximations.
   - Pure protocol/ref parsers in `tor/kyubi-tor/src/protocol.rs`,
     `crates/kyubi-net/src/tor.rs` (helper stdout lines),
     `crates/kyubi-ctl/src/view.rs` (`parse_ref`) and
     `crates/kyubi-ui/src/workspace/rich_rows.rs` (link scheme
     splitting).
2. **EX-1 floating-point geometry in `kyubi-ui`:**
   - `window_units` (`crates/kyubi-ui/src/workspace.rs:2749`), split
     weight shares (`workspace.rs:1737`), dock rem scaling
     (`workspace.rs:2715`) and divider-drag rounding. Verus only
     partially supports floats and kyubi excludes them under EX-1. Kani
     encodes IEEE-754 `f32`/`f64` bit-precisely (only trig and `sqrt`
     are over-approximated, and none of these functions uses them), so a
     three-line harness checks all 4 billion `f32` values — `NaN`,
     infinities, `-0.0`, subnormals — for finite clamped integer output.
   - **Isolation requirement:** running `cargo kani -p kyubi-ui` would
     force Kani's nightly rustc to compile GPUI and platform crates.
     Those pure `f32` functions should live in a small GPUI-free module
     or leaf crate if Kani checks them.
3. **Independent bounded cross-checks of `kyubi-core` and
   `kyubi-socks`:**
   - Because Kani uses CBMC + SAT/Bitwuzla instead of Verus + Z3,
     bounded Kani harnesses (optionally shared with `proptest` and
     `cargo-fuzz` via `bolero`,
     [correctness-frontiers.md](correctness-frontiers.md#53-unified-fuzzpropertykani-harnesses-and-differential-fuzzing))
     can cross-check erased `kyubi-core` finite-domain tables
     (`egress::route`, `appearance`, `capture`, `send`) and run bounded
     differential checks between `kyubi-core::ids` and `ruma`'s parsers
     (addressing the 17 disagreements found by the 2026-12-06 audit).

**Where Kani does NOT help kyubi:**

- **Kyubi's `unsafe` code (Win32 FFI).** Kani's flagship use case is
  unsafe memory/pointer code, but kyubi has no custom unsafe data
  structures. All 48 `unsafe {` blocks in `kyubi-platform` and
  `kyubi-ui` call Win32 APIs (`CreateWellKnownSid`, `OpenProcessToken`,
  `SetNamedSecurityInfoW`, `CreateProcessW`, `SetClipboardData`,
  `SetWindowDisplayAffinity`). Kani has no native Windows support
  ([kani#1954](https://github.com/model-checking/kani/issues/1954),
  still open 2026-11-06) and its maintainers explicitly note in `#1954`
  that Kani does not model Windows API functions.
- **Replacing Verus on unbounded core invariants.** Kani's function and
  loop contracts remain behind `-Z function-contracts` and
  `-Z loop-contracts`, require nightly
  `#![feature(stmt_expr_attributes, proc_macro_hygiene)]`, have no
  inductive lemmas for recursive/graph structures (`RFC 0009`), do not
  check loop invariants for side-effect freedom (an impure invariant is
  unsound), and carry open `#[kani::loop_decreases]` bugs (`#3168`,
  `#4585`: arithmetic measures like `n - i` fail; multi-dimensional
  lexicographic decreases are broken). Even in Kani's own July 2026
  paper (`arXiv:2607.01504` §2.2), Z3 could not discharge the full
  divisibility postcondition of a 10-line `gcd` over 64-bit bitvectors,
  forcing a weakened `result > 0` postcondition.
- **Async/tokio, GPUI, `matrix-sdk`, `arti`, pointer aliasing UB and
  unwinding.** Kani explicitly marks `.await`, concurrency, data races,
  stack unwinding, unaligned raw pointers and Stacked/Tree Borrows
  aliasing UB as unsupported (`rust-feature-support.html`, checked
  2026-12-09).

**Verdict on Kani:** **Yes, as a targeted Linux-CI-only addition**
(answering [Q84](../open-questions.md#for-the-user)), **after** a 1-day
spike verifying three untested items: (1) `cargo kani` overrides kyubi's
root `rust-toolchain.toml` cleanly, (2) erased `vstd` builds under
Kani's nightly, and (3) `kyubi-media::parts` and `sniff` harnesses
finish within a few minutes on Linux CI. Keep Kani strictly out of
Windows `just quick` and out of `kyubi-ui`/`kyubi-matrix`/`kyubi-tor`
dependency graphs.

### 3.2 Creusot (`0.16.0`)

**What it is (checked 2026-12-09).** Creusot is a deductive verifier
that translates Rust MIR to Why3's Coma intermediate language and
discharges verification conditions via `why3find` across multiple SMT
solvers (Z3, CVC5, CVC4, Colibri2, and optionally Alt-Ergo). It ships
active monthly releases (`0.16.0` on 2026-12-02, pinning
`nightly-2026-10-26`), uses Pearlite contracts that erase cleanly on
stable Rust since `0.4.0` (2025-03-03), added THIR-level `#[erasure]`
checking in `0.6.0`, added Verus-inspired linear ghost types for unsafe
pointer code in 2025–2026, and was cleared for `verify-rust-std` CI in
September 2026 without Alt-Ergo
([verify-rust-std#493](https://github.com/model-checking/verify-rust-std/issues/493)).
Its licence (`LGPL-2.1-or-later` on Creusot, Why3 and `creusot-std`) is
compatible with kyubi's `GPL-3.0-or-later`
([D27](../architecture.md#decision-records)).

**Where Creusot is genuinely ahead of Verus today:**

- **Mutable borrows with type invariants.** Creusot's `Invariant` trait
  lets a function temporarily break a struct's invariant through `&mut`
  field borrows and checks restoration at function boundaries and borrow
  resolution (`guide.creusot.rs/type_invariants`). Verus's
  [Discussion #1851](https://github.com/verus-lang/verus/discussions/1851)
  explicitly cites Creusot's 2026 paper as its design reference while
  remaining unimplemented. In kyubi, this is what forced
  `kyubi-core::layout` to clone its arena at 48 sites.
- **Idiomatic `for` loops, iterators and `HashMap`.** `creusot-std`
  provides rich `IteratorSpec` and `HashMap` (`FMap`) specifications
  without the `-V check-api-safety` failures kyubi hit in Verus.
- **Multi-solver orchestration by default.** `why3find` tries multiple
  SMT solvers automatically, reducing single-solver fragility.

**Why Creusot should NOT replace Verus — and NOT run alongside Verus:**

- **No native Windows support.** Installation requires `opam`, `why3`,
  `why3find`, and C math headers (`libflint-dev`, `libmpfr-dev`, GMP)
  when building `colibri2`; Nix flakes target `x86_64-linux` and
  `aarch64-darwin`; binary distribution and Windows remain open in
  [creusot#1017](https://github.com/creusot-rs/creusot/issues/1017)
  (with WSL assumed in `#1138`).
- **Pinned nightly toolchain and explicit experimental status.** Creusot
  `0.16.0` pins `nightly-2026-10-26`, and its own `CHANGELOG.md` still
  carries the notice: *"Creusot is still very experimental software, you
  should expect some obscure crashes and missing features."*
- **Weaker agent guardrails.** Termination of exec functions is opt-in
  (`#[check(terminates)]`) rather than default; there is no
  `--no-cheating` confinement flag or API-safety checker; and there is
  no mature LLM-prover benchmark or agent literature comparable to
  Verus's.
- **Nearly 100% overlap in scope.** Creusot cannot verify `async`, trait
  objects, GPUI, `matrix-sdk`, `arti`, or Win32 FFI either. Running both
  Verus and Creusot in one workspace would duplicate proof languages
  (`verus!` vs `pearlite!`), stdlib specs (`vstd` vs `creusot-std`) and
  CI toolchains while leaving every shell gap open. For multi-solver
  assurance, running Verus's own `-V cvc5-smtlib` in nightly CI is far
  cheaper.

**Verdict on Creusot:** **No** (neither replacement nor addition). It is
the strongest runner-up to Verus among Rust deductive verifiers, and
would be a serious candidate for a Linux-only greenfield algorithm
library heavy on `&mut` borrows, not for kyubi.

### 3.3 hax (`0.5.0`)

**What it is (checked 2026-12-09).** Cryspen's `hax` (`0.5.0`,
2026-11-09, Apache-2.0) extracts a safe functional subset of Rust into
external formal languages. A major 2026 architectural change (`0.4.0`,
2026-09-04) replaced the legacy OCaml Lean backend:
`cargo hax into lean` now invokes **Charon + Aeneas** directly, managing
their binaries via `hax.toml` and `cargo hax tools`, and generating a
Lean package with separate `Extraction/`, `Verification/` and
`Assumptions/` trees. The **F*** backend is stable (used on `libcrux`
ML-KEM); **Rocq/Coq**, **ProVerif**, **SSProve** and **EasyCrypt** are
experimental (ProVerif underwent a breaking full rewrite under the Rust
engine in `0.5.0`). Version `0.4.0` explicitly dropped Windows and Intel
macOS support (*"Windows is not supported; use WSL there"*).

**Evaluating every hax backend against kyubi:**

- **Lean backend (`cargo hax into lean`):** Delegates to Charon +
  Aeneas, so it inherits Aeneas's evaluation below plus lockstep
  `cargo-hax`/`hax-lib` version coupling. Notice the maintenance churn
  recorded in hax `0.5.0` alone: bumping Lean to `v4.35.0` broke
  `Assumptions/` module syntax and `if_pos`/`if_neg` rewrites, and
  unreleased post-`0.5.0` commits moved again to Lean `v4.36.0` and
  `nightly-2026-11-25` with breaking range-iterator spec renames.
- **F* backend (`cargo hax into fstar`):** Stable and proves panic
  freedom at F* type-checking time, unlike Lean extraction. Still
  requires OCaml 5.4.1 / `opam` + F* + Z3 on Linux/macOS, forbids
  `unsafe`, interior mutability, `&mut` return types and `&mut`
  aliasing, and duplicates Verus's coverage at higher integration cost
  and lower AI-prover familiarity.
- **ProVerif backend (`cargo hax into proverif`) — the most plausible
  additive hypothesis.** Could kyubi extract its privacy/protocol logic
  (SOCKS5 bridge handshake, local key-pool requests, SAS
  cross-verification, MSC4268 invites) into ProVerif's applied
  pi-calculus to prove Dolev-Yao secrecy and authentication, as Cryspen
  did for the Bertie TLS 1.3 implementation (`RustVerify2024.pdf`)?
  **No, for a structural reason:** ProVerif models algebraic
  cryptographic terms over an active Dolev-Yao network adversary (no
  data structures, no polymorphism, strict `Result` consumption rules,
  handwritten framing/crypto primitive models). Kyubi does *not*
  implement any cryptographic protocol — Olm, Megolm, cross-signing, SAS
  key agreement, TLS and Tor onion encryption all live inside
  `matrix-sdk-crypto`, `rustls` and `arti`, which kyubi treats as opaque
  dependencies. Kyubi's own protocol risks are **multi-actor
  interleavings, stale state across `.await`, and missing shell checks**
  (for example `RebuildClients` ignored or Tor helper restarting
  mid-request). Those are distributed-systems state-machine properties,
  where an embedded Rust model checker (`stateright`, running natively
  on Windows and Linux over `kyubi-core`'s real step functions) fits
  directly and ProVerif does not.
- **Rocq / SSProve / EasyCrypt:** Experimental cryptographic-game
  backends with no target in kyubi.

**Verdict on hax:** **No** (neither replacement nor addition). Revisit
only if kyubi ever implements a custom cryptographic primitive or
protocol of its own — which current architecture explicitly avoids
([D4](../architecture.md#decision-records),
[verification.md](../verification.md#what-is-never-verified)).

### 3.4 Aeneas (+ Charon)

**What it is (checked 2026-12-09).** Charon extracts Rust MIR to LLBC;
Aeneas (OCaml 5, Apache-2.0, nightly releases such as
`nightly-2026.12.07-7d2dc39`) translates LLBC into pure functional code
for **Lean 4** (most mature), **HOL4**, **Coq/Rocq** or **F***, relying
on Rust's borrow checker to eliminate heap/aliasing reasoning. Major
2026 deployments include Microsoft's **SymCrypt-Rust** (SHA-3 and ML-KEM
proved against NIST standards in Lean 4, July 2026), Beneficial AI
Foundation's **curve25519-dalek** (dual-team Verus + Aeneas/Lean
verification, April 2026), and Ethereum Foundation's **zkEVM** Plonky3
and RISC Zero primitives (`arXiv:2605.30106`, May 2026).

**Where Aeneas + Lean 4 genuinely beats Verus:**

- **Connecting Rust to deep mathematics.** When a specification lives in
  Mathlib4, CompPoly, ArkLib or an algebraic FIPS/NIST standard (finite
  fields, elliptic-curve group laws, NTT/FRI polynomials), Lean 4's
  mathematical library and tactic ecosystem outperform SMT solvers, as
  the `curve25519-dalek` two-team report confirmed.
- **Small proof-checking kernel.** Lean's kernel re-checks proofs
  without trusting Z3, and `#print axioms` mechanically confirms absence
  of `sorry` or extra axioms (though the TCB still includes Charon,
  Aeneas and hand-written `FunsExternal.lean` models).
- **Zero-annotation Rust source (in principle).** Because extraction is
  out-of-band, crates do not need `verus!{}` macros.

**Why Aeneas should NOT replace Verus — and NOT run alongside Verus:**

1. **Wrong problem domain and 3–5x higher proof overhead.** Kyubi has no
   algebraic or Mathlib4-style theorems. Its core is business logic,
   arena invariants, byte grammars and finite-state policies — where
   SymCrypt-Rust's Aeneas/Lean proof ratios (9.2:1 for SHA-3, 17.9:1 for
   ML-KEM, 15-minute `lake build` for ~3.8k LoC) compare unfavorably
   with kyubi's 3.3:1 Verus ratio and <2-minute CI gate across ~20k exec
   lines.
2. **Real-crate extraction friction and breakage.** Practice does not
   match "extract unmodified Rust for free":
   - Beneficial AI Foundation's `SparsePostQuantumRatchet-verify` notes
     (checked 2026-12-09) document Charon **hanging indefinitely** on
     modules with deep generic trait hierarchies (`hkdf`/`sha2`, even
     with `--exclude`), and Aeneas emitting `sorry` or internal errors
     on iterator combinators (`.zip`, `.map`, `.collect`,
     `chunks_exact`), early `return` inside loops,
     `core::array::from_fn`, and `log::info!` macros (which expand to
     unsupported arrow/function-pointer types).
   - Aeneas's own README documents that `unsafe`, concurrency,
     nested-loop `return`/outer `break`, and `&mut` inside generic type
     arguments (`id(&mut x)`) remain unsupported.
   - Upgrading Aeneas causes large proof churn: one routine bump in
     `curve25519-dalek-lean-verify` (`cbe262e`, 2026-05-14) changed
     +2,053 / -1,493 lines across 71 files.
3. **No Windows binary and heavy multi-language CI.** While Charon
   gained Windows support in April 2025, Aeneas's own nightly release
   assets ship only `linux-x86_64`, `linux-aarch64` and `macos-aarch64`
   tarballs (checked on `nightly-2026.12.05-7d2dc39`), and its CI runs
   on Linux/Nix. Running Aeneas + Lean 4 adds OCaml/Nix + pinned nightly
   Charon + `elan`/`lake`/Mathlib4 caches alongside Verus.
4. **Zero disjoint shell coverage.** Aeneas covers the *same* safe
   synchronous subset as Verus — no `unsafe`, no floats, no `async`, no
   GPUI, no `matrix-sdk`. Running Aeneas alongside Verus adds no new
   surface; if kyubi wants solver independence on a critical core module
   like `redact` or `kyubi-socks`, Verus's own `cvc5 1.3.4` backend is
   orders of magnitude cheaper than maintaining a second proof tree in
   Lean 4.

**Verdict on Aeneas:** **No** (neither replacement nor addition).

### 3.5 Other Rust verifiers in 2026

- **Flux (`flux-rs/flux`, `nightly-2026-12-05`, MIT):** Ships native
  prebuilt **Windows x86_64** (`install.ps1`), Linux and macOS binaries
  with bundled `liquid-fixpoint` and `z3`, and opts crates in via
  `[package.metadata.flux] enabled = true`. Its liquid refinement types
  infer loop invariants automatically for numeric bounds, slice indices
  and non-emptiness with far less annotation than Verus. However, Flux
  cannot replace Verus because it restricts predicates to
  **quantifier-free** decidable first-order logic
  (`verify-rust-std/tools/flux.html`, checked 2026-12-09), which cannot
  state kyubi's quantified invariants (`layout`, `redact`, `ids`,
  `poll`, `key_pool`). It also pins a Rust nightly
  (`nightly-2026-10-22`), requires a git dependency on `flux-rs`, has
  limited `unsafe` support, and still triggers 200+ ICEs across `core`.
  **Verdict:** **Not now; watchlist only** — the sole candidate worth
  re-evaluating if kyubi later wants Windows-native, unbounded,
  low-annotation bounds checks on shell modules without writing Verus
  proofs.
- **Prusti (`prusti/prusti`, nightly `v-2026-11-27-1309`):** Ships
  Windows/Linux/macOS zips, undergoing a rewrite onto Place Capability
  Graphs (PCG). A June 2026 ETH Zurich evaluation
  (`Improving Standard Library Support in Prusti`, Richard Wohlbold,
  2026-06-04) found only 48.9% of `core`/`alloc` doctests succeed, with
  51.5% still failing, ICEing or timing out on standard-library
  features. Same safe-Rust subset as Verus, lower maturity. **Verdict:**
  **No.**
- **VeriFast for Rust, ESBMC, KMIR, RAPx, Gillian-Rust, Corten:**
  VeriFast (separation logic for raw-pointer `unsafe` data structures),
  KMIR (K-framework MIR execution) and RAPx (unsafe API abstract
  interpretation) target unsafe memory safety in low-level libraries;
  ESBMC overlaps with Kani with less Rust-specific automation than Kani
  `0.68.0`; Corten (`arXiv:2609.04372`, Sep 2026) is an early
  foundational Rocq/Iris framework. None fits kyubi's desktop-client
  architecture. **Verdict:** **No.**

## 4. Mapping verifiers onto kyubi's unverified surfaces

The [2026-12-06 Verus audit](../audits/2026-12-06-verus.md) showed that
almost every real bug in kyubi's history lived outside `kyubi-core`'s
exec code. Mapping each unverified surface against all five verifiers
makes clear why adding another deductive verifier misses the target,
where Kani fits, and what actually closes the remaining gaps
(cross-referenced with
[correctness-frontiers.md](correctness-frontiers.md)):

| Kyubi surface (actual files) | Verus today | Kani | Creusot / hax / Aeneas | Flux | Best fit for kyubi (*inferred*) |
|---|---|---|---|---|---|
| Pure core decisions (`kyubi-core`, `kyubi-socks`: 38 + 1 components) | **Proved** (3,719 items) | Bounded cross-check / differential vs `ruma` | Redundant overlap (no Windows) | Too weak (no quantifiers) | **Keep Verus**; drop/replace `-V check-api-safety` after trial; add reference tests + spec mutation |
| Spec fidelity & twin bugs (Surface C; 12/30 twins accepted) | Cannot detect | Concrete counterexamples on differential harnesses | Same blind spot | Same blind spot | **Exhaustive table tests, differential tests vs `ruma`, `VerusEval` vacuity checks, spec mutation, human review** |
| Single-solver TCB (Z3 soundness) | `-V cvc5-smtlib` (`cvc5 1.3.4`) | Independent engine (CBMC + SAT) on bounded inputs | Multi-solver / Lean kernel (high cost) | Z3 only | **Nightly Verus + `cvc5`** (plus bounded Kani on critical leaf logic) |
| EX-1 floating-point geometry (`kyubi-ui/src/workspace.rs` `window_units`, shares) | Excluded (partial float support) | **Exact IEEE-754** over all `f32` inputs (if extracted from GPUI) | No (no IEEE-754 models) | No | **Kani** (on extracted GPUI-free helper) + unit/property tests |
| EX-5 hand-written byte/text parsers (`kyubi-media/src/parts.rs`, `sniff.rs`, `kyubi-net` / `kyubi-tor` protocol, `kyubi-ctl` refs) | Only via manual islands/rewrites | **Strong fit** (bounded exhaustive panic/OOB/overflow + counterexamples on unmodified Rust) | Extraction friction / no Windows | Watchlist for slice bounds | **Kani (Linux CI)** + **`cargo-fuzz`** (already built) + `proptest` (optionally unified via `bolero`) |
| Shell-to-core boundary (44 shell + 8 boundary defects; hardcoded `false`, ignored `_permit`) | Cannot see callers | Cannot see async/GPUI callers | Cannot see callers | Cannot see callers | **`dylint`** custom lints + **`cargo-mutants`** + shell integration tests + **`D22` log trace checks** |
| Verified islands touching `matrix-sdk`, `arti`, `img-parts`, `yaml-edit` | 4 crates wired (`verify-heavy` Linux-only) | Blows up on `matrix-sdk`/`arti`; works on small pure crates (`img-parts` bounded) | Same external-dep / Charon hang issues | ICEs on large deps | **Evaluate Verus islands on 1–2 small kernels** (`kyubi-media`, `kyubi-settings`) before scaling; Kani bounded on `kyubi-media` |
| EX-4 async actors, Tokio races, Tor restart & key-pool interleavings | Unsupported | Unsupported | Unsupported | Unsupported | **`stateright`** over core step functions + **`shuttle`** / **`turmoil`** + live `just e2e` |
| `unsafe` Win32 FFI (48 blocks: `kyubi-platform/src/windows.rs`, `kyubi-ui/src/secret_clipboard.rs`, `capture.rs`) | Unsupported | Unsupported (no Windows, no Win32 models) | Unsupported | Unsupported | **OS integration tests** (Windows CI) + manual `SAFETY` audit (already isolated under D35) |
| GPUI views, focus sync, re-entrancy, accessibility (`kyubi-ui`) | Unsupported | Unsupported | Unsupported | Unsupported | **`#[gpui::test]`** + **`kyubi-ctl`** live GUI/a11y tiers (`gui-linux`, `gui-windows`) |

## 5. Recommendations and open checks

All recommendations below are **inferred** from the evidence above and
leave design decisions to the owner:

1. **Keep Verus as kyubi's sole deductive verifier; do not migrate to
   Creusot, hax or Aeneas, and do not add any of them alongside Verus.**
   Do not reopen the core verifier choice unless Verus drops Windows
   support, stalls upstream, or kyubi takes on hand-written
   cryptographic primitives (which would give Aeneas/Lean or hax a
   reason to exist).
2. **Fix Verus's own friction before shopping for another verifier.**
   Follow the
   [2026-12-06 audit](../audits/2026-12-06-verus.md#9-how-to-use-it-better):
   build the promised independent reference/differential tests (closing
   Surface C), trial removing `-V check-api-safety` in favor of a narrow
   source scan (closing most of the 63 Rust-rewriting incidents), and
   consider a nightly Linux Verus + `cvc5 1.3.4` run if single-solver Z3
   trust becomes a concern.
3. **Run a bounded Kani spike on Linux CI to settle
   [Q84](../open-questions.md#for-the-user).** Scope the spike to three
   concrete checks before adopting Kani:
   - Check that `cargo kani` (0.68.0) runs cleanly in a repo whose root
     `rust-toolchain.toml` pins `1.100.0`, and check whether erased
     `vstd` compiles under Kani's nightly toolchain.
   - Write small `#[cfg(kani)]` harnesses for
     `crates/kyubi-media/src/sniff.rs` (exact bounded header checks) and
     `crates/kyubi-media/src/parts.rs` (`jpeg`/`gif` scanners at small
     byte bounds), plus an extracted GPUI-free `window_units` helper
     (`f32` edge cases), and measure wall-clock time on `ubuntu-26.04`.
   - Test `cargo kani autoharness` on `kyubi-media` (or pure submodules)
     to measure false-positive rate vs real catches. If the spike
     completes in under a few minutes without fighting `vstd` or nightly
     breakage, adopt Kani as a **Linux-only nightly job** (never a
     Windows `just quick` gate) and share parser harnesses with
     `cargo-fuzz`/`proptest` where practical.
4. **Spend further assurance budget on the unverified shell, not on a
   second deductive prover.** The highest-yield additions remain the
   orthogonal tools already identified in
   [correctness-frontiers.md](correctness-frontiers.md#6-prioritization-summary-inferred)
   and
   [2026-12-06-verus.md](../audits/2026-12-06-verus.md#9-how-to-use-it-better):
   independent reference/differential tests, `dylint` boundary lints,
   `cargo-mutants` on shell crates, `D22` runtime log trace checking,
   and `stateright`/`turmoil` for async multi-actor and crash-recovery
   paths.

## Sources

- Verus releases and discussion `#1851`:
  <https://github.com/verus-lang/verus/releases>,
  <https://github.com/verus-lang/verus/discussions/1851>
- Kani `0.68.0` release, install guide, Rust feature support, function
  and loop contracts, Windows issue `#1954`, crates.io:
  <https://github.com/model-checking/kani/releases>,
  <https://model-checking.github.io/kani/install-guide.html>,
  <https://model-checking.github.io/kani/rust-feature-support.html>,
  <https://model-checking.github.io/kani/reference/experimental/contracts.html>,
  <https://model-checking.github.io/kani/reference/experimental/loop-contracts.html>,
  <https://model-checking.github.io/kani/rfc/rfcs/0009-function-contracts.html>,
  <https://github.com/model-checking/kani/issues/1954>,
  <https://crates.io/crates/kani-verifier>
- Kani paper (July 2026): Delmas et al.,
  *Kani: A Model Checker for Rust*,
  <https://doi.org/10.48550/arxiv.2607.01504>
- `verify-rust-std` (NFM 2026 / Sep 2026): Cook et al.,
  *Verifying the Rust Standard Library*,
  <https://doi.org/10.1007/978-3-032-28079-4_19>
  (<https://doi.org/10.48550/arxiv.2606.17374>); Rust Foundation update
  (2026-09-01),
  <https://rustfoundation.org/media/how-the-rust-standard-library-verification-contest-scaled-past-manual-proof-engineering/>;
  tools list and Creusot application `#493`,
  <https://model-checking.github.io/verify-rust-std/tools.html>,
  <https://github.com/model-checking/verify-rust-std/issues/493>
- Creusot `0.16.0` changelog, installation, type invariants,
  termination, erasure check, `creusot-std` manifest and issues
  `#1017`/`#1138`:
  <https://github.com/creusot-rs/creusot/blob/master/CHANGELOG.md>,
  <https://guide.creusot.rs/installation.html>,
  <https://guide.creusot.rs/type_invariants>,
  <https://guide.creusot.rs/termination.html>,
  <https://guide.creusot.rs/erasure.html>,
  <https://github.com/creusot-rs/creusot/blob/HEAD/creusot-std/Cargo.toml>,
  <https://github.com/creusot-rs/creusot/issues/1017>,
  <https://github.com/creusot-rs/creusot/issues/1138>
- hax `0.5.0` README, changelog, Lean quick start and RustVerify'24
  ProVerif slides: <https://github.com/cryspen/hax/blob/main/README.md>,
  <https://github.com/cryspen/hax/blob/main/CHANGELOG.md>,
  <https://hax.cryspen.com/manual/lean/quick_start/>,
  <https://cryspen.com/documents-and-slides/RustVerify2024.pdf>
- Aeneas and Charon READMEs, CI, nightly release assets, SymCrypt-Rust,
  `curve25519-dalek` and `SparsePostQuantumRatchet` extraction notes:
  <https://github.com/AeneasVerif/aeneas/blob/main/README.md>,
  <https://github.com/AeneasVerif/aeneas/releases/tag/nightly-2026.12.05-7d2dc39>,
  <https://github.com/AeneasVerif/charon/>,
  <https://github.com/microsoft/SymCrypt/blob/feature/verifiedcrypto/README-VERIFIEDCRYPTO.md>,
  <https://www.beneficialaifoundation.org/blog/curve-dalek>,
  <https://github.com/Beneficial-AI-Foundation/curve25519-dalek-lean-verify/commit/cbe262e738727674d5a491925482672d04550fab>,
  <https://github.com/Beneficial-AI-Foundation/SparsePostQuantumRatchet-verify/blob/main/notes.md>
- AI proof generation and Rust-to-Lean studies (2025–2026): Klaus,
  Tolmach & Conejero, *A Rust-to-Lean Verification Pipeline with AI
  Provers: An Experience Report* (May 2026),
  <https://doi.org/10.48550/arxiv.2605.30106>; Serbanuta et al.,
  *Solving VeriContest with a Lean-Backed Rust Verifier* (Oct 2026),
  <https://doi.org/10.48550/arxiv.2610.03994>; Yang et al., *AutoVerus*
  (2025), <https://doi.org/10.1145/3763174>; Yang et al.,
  *VeruSAGE-Bench* (Dec 2025),
  <https://doi.org/10.48550/arxiv.2512.18436>; Wang et al., *VerusEval*
  (Oct 2026), <https://doi.org/10.48550/arxiv.2610.26464>; Farka et al.,
  *Corten* (Sep 2026), <https://doi.org/10.48550/arxiv.2609.04372>
- Flux and Prusti: <https://flux-rs.github.io/flux/guide/install.html>,
  <https://github.com/flux-rs/flux/blob/main/rust-toolchain.toml>,
  <https://model-checking.github.io/verify-rust-std/tools/flux.html>,
  <https://github.com/prusti/prusti/releases>, Wohlbold,
  *Improving Standard Library Support in Prusti* (ETH Zurich,
  2026-06-04),
  <https://ethz.ch/content/dam/ethz/special-interest/infk/chair-program-method/pm/documents/Education/Theses/Richard_Wohlbold_PW_report.pdf>
