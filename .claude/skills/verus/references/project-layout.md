# How kyubi's verified crates are organised

The layout of `kyubi-core` and `kyubi-socks` and of verified islands in
shell crates, the rules that keep the shell from undermining their
proofs, the ledger every attempt is recorded in, and the cargo-verus
commands and CI steps that check them. The design record is
[docs/verification.md](../../../../docs/verification.md); this file
condenses the parts a change touches and links there for the rest.
Status words follow that document: **decided** (backed by a decision
record in
[architecture.md](../../../../docs/architecture.md#decision-records)),
**proposed**, or **open**
([open-questions.md](../../../../docs/open-questions.md)). No code
exists yet; every path below is planned.

## Contents

- [The two crates](#the-two-crates)
- [Module shape: spec next to exec](#module-shape-spec-next-to-exec)
- [The trusted module](#the-trusted-module)
- [Precondition-free public API](#precondition-free-public-api)
- [Capability tokens](#capability-tokens)
- [Property tests live in the shell](#property-tests-live-in-the-shell)
- [Verified islands](#verified-islands)
- [Sans-IO step functions](#sans-io-step-functions)
- [The verification ledger](#the-verification-ledger)
- [Cargo.toml](#cargotoml)
- [cargo-verus subcommands and flags](#cargo-verus-subcommands-and-flags)
- [Verus flags kyubi uses](#verus-flags-kyubi-uses)
- [CI recipe](#ci-recipe)
- [Updating Verus](#updating-verus)

## The two crates

**Decided** by the crate map in
[architecture.md](../../../../docs/architecture.md#crate-map).

| Crate | Workspace | Modules | Depends on |
|---|---|---|---|
| `kyubi-core` | root workspace, under `crates/` | `layout`, `settings`, `key_share`, `ids`, `device_name`, `redact`, `gate`, `send`, `notify`, `timing`, `appearance`, `trusted`, and a module for each further decision D15 places there | `vstd` only |
| `kyubi-socks` | `tor/` (separate workspace, [D5](../../../../docs/architecture.md#decision-records)) | SOCKS5 subset parser, credential map, `trusted` | `vstd` only |

Both are pure: synchronous, deterministic, no I/O, no async, no GPUI,
matrix-sdk, ruma, tokio or serde. Randomness arrives as a seed argument
and time is never read
([verification.md, The two verified crates](../../../../docs/verification.md#the-two-verified-crates)).
The only other crates that set `verify = true` are shell crates that
hold a verified island ([below](#verified-islands)), and the crate map
marks each one in the same commit.

`kyubi-core` is where logic goes by default
([D15](../../../../docs/architecture.md#decision-records)). A new
decision gets a module here, with a section and property IDs in
verification.md, rather than a helper in the shell crate that needed it.
The decisions already placed and those still waiting for a section are
listed in
[verification.md, Placement under D15](../../../../docs/verification.md#placement-under-d15).

Commands for `kyubi-socks` run against the `tor/` workspace:
`--manifest-path tor/Cargo.toml -p kyubi-socks`.

## Module shape: spec next to exec

**Proposed.** The parts (spec functions with prose doc comments, `View`
impls, type invariants, lemmas named by property ID) are from
[verification.md](../../../../docs/verification.md#verified-components)
and [research/verus.md](../../../../docs/research/verus.md). The order
and the `closed` default are this skill's proposal
([Q32](../../../../docs/open-questions.md#for-the-user));
verification.md's sketches write `open spec fn` and do not decide it.
Each component module holds, in this order:

1. **The spec model.** `spec fn`s over `Seq`, `Map`, `Set`, `int` and
   `nat` that define what the component means. Each carries a doc
   comment stating the requirement in prose and naming its property ID
   (`LT-3`, `SR-2`, `KS-5`, ...). Make a public spec function `closed`
   when callers need only lemmas about it, and `open` when the shell's
   specs or other modules must unfold it.
2. **The exec types** with private fields, a `View` impl mapping each to
   its spec model, and a `#[verifier::type_invariant]` for
   well-formedness ([syntax.md, View](syntax.md#view-and-the--operator)
   and [Type invariants](syntax.md#type-invariants)).
3. **The exec functions**, each `ensures` stated against the spec model
   through `@`. A public exec function whose `ensures` is missing or
   trivially true is a defect
   ([verification.md, What counts as verified](../../../../docs/verification.md#what-counts-as-verified)).
4. **The property lemmas**, named with the property ID
   (`lemma_lt3_split_adds_one_panel`), and private helper lemmas.

Each component's verification.md section lists its properties and what
is not proved. A new property goes into that list in the same change as
its lemma.

The layout tree is a flat arena with generational IDs, not a `Box` tree
([D8](../../../../docs/architecture.md#decision-records)); its type
invariant cannot be broken temporarily, so multi-step edits operate on
an inner field with its own private pre- and postconditions and
re-establish the outer invariant on return
([verification.md, Precondition-free public APIs](../../../../docs/verification.md#precondition-free-public-apis)).

`vstd` ships `exec_spec_verified!`, which generates exec code and
equivalence proofs from spec definitions in a supported fragment
([exec_spec.md][exec-spec]). It relies on unverified exec translations
of some `vstd` functions, and its sibling `exec_spec_unverified!` marks
generated code `external_body`. kyubi has not evaluated it; do not
introduce either without a design change in verification.md.

## The trusted module

**Proposed**
([verification.md, One trusted module per verified crate](../../../../docs/verification.md#one-trusted-module-per-verified-crate)).

- Each verified crate has exactly one trusted module, `src/trusted.rs`,
  declared at the crate root as `#[verus::trusted] mod trusted;`
  ([tcb.md][tcb]).
- Every `assume_specification`, `external_body`,
  `external_type_specification`, `axiom fn` and `assume` in the crate
  lives there and nowhere else. `--no-cheating` rejects them elsewhere.
- In `kyubi-core` and `kyubi-socks` its expected content is nothing. In
  a crate with a verified island it holds the trusted specifications of
  the library calls the island makes ([below](#verified-islands)) and
  nothing else. An item added to it carries a comment naming the
  upstream API it describes, why `vstd` does not cover it, and the test
  that exercises it. It needs the user's review, and the commit that
  adds it says so
  ([D15](../../../../docs/architecture.md#decision-records)).
- Trusted code must be transitively closed within its crate: every local
  item it references must also be trusted ([tcb.md][tcb]). Untrusted
  code may reference trusted code freely.
- `#[verus::trusted(spec)]` trusts only a function's interface, leaving
  its body checked ([tcb.md][tcb]). It is still a trusted item and still
  goes through review.
- The trusted module is not a way around a hard proof. A function you
  cannot prove stays in its component module with its real `ensures`,
  failing, and is reported as an open item.
- `vstd`'s own assumptions are trusted as a whole; `--no-cheating`
  exempts them
  ([verification.md, What kyubi trusts](../../../../docs/verification.md#what-kyubi-trusts)).

## Precondition-free public API

**Proposed**
([verification.md, How the shell uses the core](../../../../docs/verification.md#how-the-shell-uses-the-core)).

A `requires` on a public function is an assumption about an unverified
caller that nothing checks
([calling-verified-from-unverified.md][safe-api-guide]). So:

- Public exec functions in both crates have no `requires`. Private
  functions may.

- Input from disk, matrix-sdk or the network enters through a checked
  constructor that returns `Result` and is proved to return `Ok` exactly
  when the input is well formed.

- Arithmetic on outside values uses `checked_*` and returns an error or
  `None` rather than requiring bounds
  ([syntax.md, Overflow-free exec arithmetic](syntax.md#overflow-free-exec-arithmetic)).

- Structured state is a type with crate-private fields and a type
  invariant, so the shell cannot build an ill-formed value.

- Errors are enumerated `Result` variants; the shell maps them to UI
  text. The core never panics on any input.

- No `unsafe` code, so the guide's `unsafe fn` wrapper pattern is not
  used.

- `-V check-api-safety` enforces the first rule. Reading
  [`vir/src/safe_api.rs`][safe-api-rs] at the pinned commit, it also
  rejects:
  - any `impl Trait` return type;
  - `requires` on a provided method, or on an implementation of a public
    trait's method that has one;
  - on a public, safe trait, method declarations whose `ensures` would
    not hold for an arbitrary implementation, or that restrict unwinding
    (`no_unwind`) or opened invariants. Unverified code could implement
    such a trait.

  So keep traits in the verified crates private, or give their methods
  no specs (proposed by this skill,
  [Q32](../../../../docs/open-questions.md#for-the-user)). The check
  does not look at type invariants or tokens, which rest on Rust privacy
  ([verification.md, API-safety check](../../../../docs/verification.md#api-safety-check)).

## Capability tokens

**Proposed**
([verification.md, How the shell uses the core](../../../../docs/verification.md#how-the-shell-uses-the-core)).

A permission the shell must hold before an effect is a value only the
core can construct: `ShareGrant` for a key share in
`kyubi-core::key_share`, `SendPermit` for a message and `ReceiptPermit`
for a receipt or typing notice in `kyubi-core::send`, and `Authorized`
for a SOCKS connection in `kyubi-socks`. A token:

- is a `pub struct` with private fields, so code outside the crate
  cannot build or alter one;
- has no public constructor other than the verified decision function
  that issues it;
- does not implement or derive `Clone` or `Copy`;
- carries a `#[verifier::type_invariant]` recording the facts that held
  when it was issued, which Verus requires of every constructor
  ([reference-type-invariants.md][type-inv]).

The effect code in the shell (`kyubi-matrix`'s key-export executor and
send paths, `kyubi-tor`'s connect path) accepts only the token. The core
can make a permission unforgeable; it cannot make the shell ask for one,
so an integration test in the shell checks that the effect path takes
the token
([verification.md, Property tests in the shell](../../../../docs/verification.md#property-tests-in-the-shell)).

## Property tests live in the shell

**Proposed.** A proof shows the code meets its spec; a property test
checks that the spec says what was intended. Tests live in the consuming
shell crates, never in the verified crates, so those keep `vstd` as
their only dependency: settings resolver in `kyubi-settings`, layout
tree in `kyubi-ui`, key-share policy, identifiers and device names in
`kyubi-matrix`, log redactor in `kyubi`, `kyubi-socks` in `kyubi-tor`.
Each test names the property IDs it exercises. When a test and a proof
disagree about intent, the spec is wrong: fix it, re-prove, and keep the
case as a fixed test. The full table is in
[verification.md](../../../../docs/verification.md#property-tests-in-the-shell).

## Verified islands

**Decided** by [D18](../../../../docs/architecture.md#decision-records)
in principle: verification reaches as far as Verus can express and is
never narrowed to save effort, so beyond the core agents also try
verified islands. The mechanics are **proposed** in
[verification.md, Verified islands](../../../../docs/verification.md#verified-islands).

- An island is a synchronous kernel in a shell crate whose inputs or
  outputs are library types. Where its logic splits into a conversion
  and a decision over plain data, the decision still goes to
  `kyubi-core` (D15); the island is the rest. The first candidates are
  timeline merge and local-echo reconciliation in `kyubi-matrix`, the
  SOCKS handshake step in `kyubi-tor`, format-to-core conversions in
  `kyubi-settings`, and attachment decision inputs in `kyubi-media`.
- It is one module of its crate, inside `verus!{}`. The crate sets
  `[package.metadata.verus] verify = true` and pins `vstd` exactly as
  `kyubi-core` does. Items outside `verus!{}` are treated as external
  automatically, so the rest of the crate builds as ordinary Rust.
- Library types the island reads get
  `#[verifier::external_type_specification]` (or `external_body`), and
  library functions it calls get `assume_specification`, all in the
  crate's `src/trusted.rs`. Each trusted item is the weakest
  specification the proof needs; names the upstream crate, the locked
  version and the path, and cites the source lines with the date read;
  names the property test that checks it against the real library; is
  reviewed by the user, with the commit saying so; and is re-read on
  every bump of that dependency.
- Each item is listed one line per item in
  [verification.md, What kyubi trusts](../../../../docs/verification.md#what-kyubi-trusts)
  and in the island's ledger entry, so every result states what it rests
  on.
- Public functions follow the same rules as the core: no `requires`,
  invariants in types, capability tokens, `-V check-api-safety`.
- An island needs its own section with numbered properties in
  verification.md before its code lands.
- **Failure differs from the core.** A core function that will not
  verify stays in the core, failing, with its real `ensures`. An island
  that will not verify is not deleted and does not block the shell: it
  stays as ordinary tested code, its attempt goes into the ledger with
  what stopped it, and the code is listed under its exception class. If
  no class fits, adding one is the user's decision.
- Whether `cargo verus verify` runs acceptably on a crate that depends
  on matrix-sdk, arti or GPUI is part of
  [Q50](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).

## Sans-IO step functions

**Decided** by D18; the review rule is **proposed**
([verification.md, Sans-IO shells](../../../../docs/verification.md#sans-io-shells)).
Async shell code keeps every `.await`, task, timeout and I/O call. The
logic between two awaits is a synchronous step function: the input that
just arrived and the current state go in, the next state and the actions
to perform come out. A step that decides over plain data is a core
function; one that converts or works on library types is a candidate
island; the rest is shell code tested without a network.
`Handshake::feed` (component 7), `restart_step` (component 13) and the
actor's `UnknownToken` step (`after_unknown_token`, component 18) are
the existing examples. A decision written inside an `async fn` is a
review finding.

## The verification ledger

**Decided** by D18.
[verification-ledger.md](../../../../docs/verification-ledger.md) gets
one entry for every attempt at a component or a verified island:
verified, partly verified, not verified or abandoned. The agent that did
the work writes it, in the same commit as the work. Entries are never
deleted; a later attempt is a new entry that links the earlier one. The
ledger owns the format: a `###` heading
`YYYY-MM-DD, <component>, <outcome>`, then every field it lists, with
"none" rather than a gap:

- component and properties (attempted, proved, not proved);
- kind (core, or island and its crate);
- versions (Verus release, `vstd` pin, toolchain);
- size (exec and proof lines and their ratio; counting with Verus's
  `line_count` tool is proposed in verification.md);
- effort (sessions, wall-clock time, attempts, final verification time);
- human help;
- unsupported features met, and the workaround or the stop;
- trusted assumptions added;
- spec review;
- upgrade breakage (dated lines appended later);
- left unverified, by exception class;
- notes.

Record human help plainly: every skeleton, invariant or lemma a person
wrote or corrected, and what each was. Record failures as plainly as
successes. The figures are results, not gates: a high ratio, a long time
or many skeletons is reported, and does not stop the work or narrow D15.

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

Both workspace roots carry this block, because `tor/` is a separate
workspace. For member crates the guide writes
`[lints.rust] workspace = true`; kyubi uses Cargo's documented form, a
top-level `[lints]` table with `workspace = true`
([verification.md, Cargo.toml](../../../../docs/verification.md#cargotoml)).

Rules:

- **Key spellings** come from [`metadata.rs`][metadata-rs]: `verify`,
  `trusted_crates`, `no-vstd`, `is-vstd`, `is-core`, `is-builtin`,
  `is-builtin-macros`, `fmt-as-rust`. `CARGO-VERUS.md` shows `no_vstd`
  and `is_vstd`, which are not read.
- **`trusted_crates = ["vstd"]`** in each verified crate's metadata
  (proposed) makes cargo-verus compile `vstd` without re-verifying it.
  Whether that saves meaningful time is part of
  [Q51](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).
- **Edition and lints.** Whether a `verify = true` crate may use edition
  2024 while `vstd` is 2021 is
  [Q55](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).
  Whether the workspace lint table passes on code inside `verus!{}` is
  [Q56](../../../../docs/open-questions.md#settled-by-a-test-or-prototype);
  verified crates must inherit it, because Cargo forbids mixing
  `[lints] workspace = true` with crate-level keys.
- **`vstd` is pinned exactly**, `vstd = "=0.0.0-2026-11-22-0344"` for
  release `0.2026.11.22.1ce6a59` (read the current pin in
  [verification.md, Pins](../../../../docs/verification.md#pins)). Both
  workspaces name the same version. `verus_builtin`,
  `verus_builtin_macros` and `verus_state_machines_macros` come in
  through `vstd` with `=` pins ([vstd Cargo.toml][vstd-toml]).
- **`cfg(verus_only)`** appears only on `use` items that import
  spec-only names and on `cfg_attr(verus_only, verifier::...)`
  attributes ([erasure.md][erasure]).
- **One toolchain.** The repository-root `rust-toolchain.toml` pins
  `1.100.0` for both workspaces; `tor/` has none of its own
  ([D1](../../../../docs/architecture.md#decision-records)).

## cargo-verus subcommands and flags

From [`cargo-verus/src/cli.rs`][cli-rs] and
[cargo_verus.md][cargo-guide] at the pinned commit. `cargo-verus` ships
in the Verus release zip; the crates.io `cargo-verus 0.0.0` is a
placeholder and is never installed
([research/verus.md](../../../../docs/research/verus.md)).

| Subcommand | Does |
|---|---|
| `cargo verus verify` | Verifies every `verify = true` crate in the graph, dependencies included (minus `trusted_crates`); builds no binary |
| `cargo verus focus` | Verifies the selected crates only; dependencies are built but not re-verified; artifacts in `target/verus-partial` |
| `cargo verus build` | Verifies and compiles |
| `cargo verus check` | "Runs the 'cargo check' subcommand" (its help text) |
| `cargo verus fmt [--check] [-p PKG] [--all]` | Runs `verusfmt` on packages with Verus metadata (unless `fmt-as-rust`) and `cargo fmt` on the rest; the `verusfmt` binary comes from `PATH` or the `VERUSFMT` environment variable |
| `cargo verus new --bin NAME` or `--lib NAME` | Creates a configured project (not used in kyubi) |
| `cargo verus toolchain list` | Lists known toolchains |

Flags on `verify`, `focus`, `build` and `check`:

| Flag | Effect |
|---|---|
| `--fwd-verus-args-to all\|roots\|deps` | Which crates receive the arguments after `--`; default `all`, `roots` for `focus`. kyubi always uses `roots` (SKILL.md gotcha 6; [Q51](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)) |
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

## Verus flags kyubi uses

After `--`. From [`config.rs`][config-rs]; debugging flags are in
[debugging-proofs.md](debugging-proofs.md).

| Flag | When |
|---|---|
| `--no-cheating` | Every gate and CI run. Rejects assumptions outside `#[verus::trusted]`, and also rejects the focus flags and `--is-vstd`. It does not reject `#[verifier::external]` or code moved outside `verus!{}` (SKILL.md gotcha 1) |
| `-V check-api-safety` | Every gate and CI run (marked experimental upstream) |
| `--expand-errors` | Every iterate run |
| `--verify-module M`, `--verify-only-module M`, `--verify-function F` | Iterate runs only, never with `--no-cheating`. `--verify-function` needs one `--verify-only-module` or `--verify-root` and is rejected with `--verify-module` |
| `--time` | CI, saved as an artifact |
| `--rlimit` | Never raised (lowered to 1 only with `--profile`); per-function `#[verifier::rlimit(n)]`, `n <= 30` |

## CI recipe

**Proposed**; the job table, release download, SHA-256 digests and
Windows notes are in
[verification.md, CI](../../../../docs/verification.md#ci). In short, on
Linux x86_64 and Windows x86_64:

1. **`verus-verify`.** Download the pinned release zip, check its
   SHA-256, put it on `PATH`, install the toolchain named in
   `rust-toolchain.toml`, then run `cargo verus verify` with
   `--fwd-verus-args-to roots --check-toolchain` and
   `-- --no-cheating -V check-api-safety`, once for the root workspace
   and once with `--manifest-path tor/Cargo.toml`. Whether the root
   workspace run covers the whole graph or narrows to `-p kyubi-core` is
   [Q50](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).
2. **`verus-fmt`.** `cargo verus fmt --check` in both workspaces with
   verusfmt 0.7.4 on `PATH`.
3. **`erasure`.** Plain `cargo build` and `cargo test` of both
   workspaces on the same toolchain with no Verus on `PATH`
   ([Q13](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
4. **`pins`.** Compare `rust-toolchain.toml`, both `vstd` pins, both
   lockfiles and the CI release name with the release's toolchain
   manifest.
5. **`trust-audit`.** Grep both verified crates for `assume`, `admit`,
   `external_body`, `assume_specification`, `axiom`, `#[verus::trusted]`
   and `cfg(verus_only)` outside their allowed places. It cannot tell
   whether deciding code was placed in a shell crate; review checks that
   (SKILL.md, Reviewing a Verus diff).
6. **`verus-times`.** Keep the `--time` output as an artifact.

On Windows, run the cargo steps under PowerShell, or put the MSVC tools
ahead of Git's `/usr/bin` on `PATH`, and print which `link` resolves
first (SKILL.md gotcha 17).

## Updating Verus

**Decided** in outline by
[D1](../../../../docs/architecture.md#decision-records); the steps are
in
[verification.md, Updating Verus](../../../../docs/verification.md#updating-verus).
The update is its own pull request. One commit moves
`rust-toolchain.toml` (if the toolchain changed), both `vstd` pins, both
lockfiles, the CI release name and digests, and the pin table. Read
`source/docs/migration-*.md` and the changelog between the two commits
before running the proofs, and fix breakage without weakening any spec.
The snippets in this skill's [syntax.md](syntax.md) are pinned to
`1ce6a59bd727`; re-quote any that the update changes.

[exec-spec]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/exec_spec.md
[tcb]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/tcb.md
[safe-api-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/calling-verified-from-unverified.md
[type-inv]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/reference-type-invariants.md
[cargo-optin]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/cargo_verus.md?plain=1#L52-L53
[cargo-ws-lints]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/cargo_verus.md?plain=1#L104-L105
[cargo-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/cargo_verus.md
[metadata-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/cargo-verus/src/metadata.rs
[vstd-toml]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/Cargo.toml
[erasure]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/erasure.md
[cli-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/cargo-verus/src/cli.rs
[config-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify/src/config.rs
[safe-api-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vir/src/safe_api.rs
