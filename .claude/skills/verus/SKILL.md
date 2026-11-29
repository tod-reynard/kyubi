---
name: verus
description: >-
  Write, prove, debug and review Verus-verified Rust in kyubi: the verified
  crates kyubi-core and kyubi-socks, and verified islands in shell crates.
  Use for any change to kyubi-core or kyubi-socks; for code inside verus!{}
  anywhere; for trusted library specifications; for verification-ledger
  entries; for spec, proof or exec functions, requires, ensures,
  invariant and decreases clauses, lemmas, triggers, View impls, type
  invariants, ghost state and vstd lookups; when cargo verus verify fails,
  exceeds rlimit, times out or is flaky; when reviewing a spec, proof or
  trusted-module diff; and when bumping Verus, vstd or
  rust-toolchain.toml. Also use before writing a shell-crate function that
  decides over plain data (D15 places it in kyubi-core) or a synchronous
  step that could become an island. Not for the unverified code of
  kyubi-ui, kyubi-matrix, kyubi-settings, kyubi-net or kyubi-tor (use
  rust).
---

# Verus in kyubi

kyubi verifies two crates with Verus. `kyubi-core` holds the layout
tree, the settings resolver, gate evaluation, the key-share policy, the
identifier parsers and every other decision
[D15](../../../docs/architecture.md#decision-records) places there.
`kyubi-socks`, in the `tor/` workspace, holds the SOCKS5 subset parser
and the credential-to-account map. Beyond them, verification reaches as
far as Verus can express and is never narrowed to save effort
([D18](../../../docs/architecture.md#decision-records), decided): agents
also try *verified islands*, synchronous kernels on library types inside
shell crates, and every attempt is recorded in
[verification-ledger.md](../../../docs/verification-ledger.md). The rest
is the unverified shell. The design is in
[docs/verification.md](../../../docs/verification.md); the crate map and
decision records are in
[docs/architecture.md](../../../docs/architecture.md).

Verus releases weekly, and recent releases changed mutable-reference
postconditions and iterator specs ([migration-mut-ref.md][mig-mut],
[migration-iterators.md][mig-iter]), so recalled syntax is often stale.
Every example in this skill's references is quoted from upstream Verus
at release `release/0.2026.11.22.1ce6a59` (commit `1ce6a59bd727`) with a
permalink. Copy from those, from `vstd`, or from
`rust_verify_test/tests/` at the repository's pinned commit, never from
memory.

Rules marked *(skill)* below are proposed by this skill and not yet
recorded in verification.md; whether to adopt them is
[Q32](../../../docs/open-questions.md#for-the-user). The rest come from
the decision records, verification.md or upstream.

- [First move](#first-move)
- [One change, start to finish](#one-change-start-to-finish)
- [Gotchas](#gotchas)
- [Reviewing a Verus diff](#reviewing-a-verus-diff)

## First move

1. **Read the pins.** `rust-toolchain.toml` (channel `1.100.0` under
   [D1](../../../docs/architecture.md#decision-records)), the Verus
   release named in
   [verification.md#pins](../../../docs/verification.md#pins) and in CI,
   and the exact `vstd = "=0.0.0-…"` pin in the crate's `Cargo.toml`. If
   the repository's Verus release is not `0.2026.11.22.1ce6a59`,
   re-check every snippet you take from this skill against upstream at
   the repository's commit, and read `source/docs/migration-*.md`
   between the two.
2. **Read the component's section of verification.md** before touching
   its spec: its property IDs (`LT-`, `SR-`, `KS-`, ...), what is
   proved, and what is listed as not proved. The spec says what those
   properties say, no more and no less. A decision D15 places in the
   core that has no section yet is listed under
   [Placement under D15](../../../docs/verification.md#placement-under-d15);
   it needs a section with properties before its code lands.
3. **Read the crate's `src/trusted.rs`.** In `kyubi-core` and
   `kyubi-socks` it is expected to be empty; in an island's crate it
   holds only the library specifications the island needs. Anything in
   it is an assumption your proof may lean on.

## One change, start to finish

### Specify

1. **Place it (gotcha 1).** If the function could be written over plain
   data once its inputs were converted, it goes in `kyubi-core`, inside
   `verus!{}`, with `ensures` that state its property. That includes a
   helper a shell change needs. It stays in a shell crate only if it
   falls in one of verification.md's
   [exception classes](../../../docs/verification.md#exception-classes).
2. State the property in plain language, with its property ID, as the
   doc comment of the `spec fn` that will carry it. If verification.md
   has no such property, add it there in the same change rather than
   inventing one in code.
3. Write or adjust the `spec fn` model and the `View` impl that maps
   exec state to it.
4. Write the exec code with `requires` and `ensures`. Every public exec
   function's `ensures` states its documented property. Public functions
   get no `requires` (gotcha 10).

**Iterate** (focused, no `--no-cheating`, which rejects the focus flags)

5. Verify one function:
   `cargo verus focus -p kyubi-core -- --verify-module layout --verify-function split --expand-errors`.
   For `kyubi-socks`, use
   `-p kyubi-socks --manifest-path tor/Cargo.toml` before `--`.
   `--verify-function` needs `--verify-module` or `--verify-root`.
6. Read the whole error output, every note and every `--expand-errors`
   span, before editing.
   [references/debugging-proofs.md](references/debugging-proofs.md) maps
   each error to a fix.
7. Fix with intermediate `assert`s, `assert … by`, and extracted lemmas.
   Temporary `assume`s may bisect a failure during this phase only.
8. Once it verifies, trim: delete each assert or lemma call you added
   and keep it only if verification fails without it. If it will not
   verify, stop. A core function stays in `kyubi-core` with its real
   `ensures`, failing, and is reported as an open item (gotcha 1). An
   island stays as ordinary tested code, listed under its exception
   class ([islands](references/project-layout.md#verified-islands)).

**Gate** (unfocused, with `--no-cheating`)

9. `cargo verus verify -p kyubi-core --fwd-verus-args-to roots -- --no-cheating -V check-api-safety`
   (for `kyubi-socks`: `--manifest-path tor/Cargo.toml -p kyubi-socks`).
   CI also passes `--check-toolchain`. Whether CI verifies through the
   whole graph or narrows to `-p kyubi-core` as here is
   [Q50](../../../docs/open-questions.md#settled-by-a-test-or-prototype).
10. Plain `cargo build` and `cargo test` of the workspace on the same
    toolchain. This proves ghost erasure and runs the shell's property
    tests
    ([Q13](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
11. `cargo verus fmt` (CI runs `cargo verus fmt --check`; it needs
    `verusfmt` on `PATH`).
12. Diff every `spec fn`, `requires`, `ensures`, `invariant` and type
    invariant against the base revision, and grep the diff for `assume`,
    `admit`, `external_body`, `axiom`, `assume_specification`,
    `verus::trusted` and `verifier::external`. Check that no deciding
    code was added outside `verus!{}` or in a shell crate; neither the
    gate nor `--no-cheating` sees that. State in the report any exec
    behaviour you changed.
13. **Write the ledger entry** in the same commit, for every attempt,
    verified or not: the fields
    [verification-ledger.md](../../../docs/verification-ledger.md)
    lists, "none" where empty. Record failures, the stop and human help
    as plainly as success
    ([fields](references/project-layout.md#the-verification-ledger)).

Read [references/syntax.md](references/syntax.md) before writing any
Verus construct you have not copied from the surrounding file. Read
[references/project-layout.md](references/project-layout.md) when adding
a module, a type, a public function, a trusted item, a verified island,
a sans-IO step or a CI step, or when changing `Cargo.toml`. Read
[references/vstd-map.md](references/vstd-map.md) before calling or
naming any `vstd` lemma, spec function or broadcast group.

## Gotchas

Each of these defeats a reasonable assumption. Hold them before writing.

1. **Logic goes in the verified core, with a real proof
   ([D15](../../../docs/architecture.md#decision-records)).** A function
   that could be written over plain data (integers, strings, `Vec`,
   enums, structs) once its inputs were converted belongs in
   `kyubi-core`, inside `verus!{}`, with `ensures` that state the
   property verification.md names for it. Shell crates keep only I/O,
   async orchestration, library and OS calls, rendering, parsing and
   serializing, and conversion at the boundary; code stays out of the
   core only under one of the listed
   [exception classes](../../../docs/verification.md#exception-classes).
   "Faster to write outside the core" is not one, and D18 never narrows
   D15 to save effort. So:
   - Do not write a deciding helper in a shell crate, outside
     `verus!{}`, or under `#[verifier::external]` to avoid a proof.
     `--no-cheating` does not reject any of these, so only review
     catches them.
   - A public exec function with no `ensures`, or with an `ensures` that
     is trivially true (`r == r`, implied by the return type, or a
     restated `requires`), is a defect, not a proof
     ([What counts as verified](../../../docs/verification.md#what-counts-as-verified)).
   - Additions to the crate's one `#[verus::trusted]` module
     (`src/trusted.rs`) need the user's review, and the commit says so.
     Only an island's crate may add library specifications there, each
     sourced, tested against the library and listed in verification.md
     and the ledger.
   - A proof you cannot finish stays in the core, failing, with its real
     `ensures`. Report it as an open item and ask.
2. **Mutable-reference postconditions changed.** In `ensures`, write
   `*final(x)` for the value at return and `*old(x)` for the value at
   entry. A bare `*x` in a postcondition is an error: "to dereference a
   mutable reference parameter in a postcondition, disambiguate by
   wrapping it in either `old` or `final`". In `requires`, `*x` is the
   entry value. Two guide pages still show the old form
   ([syntax.md](references/syntax.md)). Never add
   `#[verifier::deprecated_postcondition_mut_ref_style(true)]`
   *(skill)*; upstream says it will be removed.
3. **Iterator specs changed.** In `for x in it: expr` invariants use
   `it.index()`, `it.seq()` and `it.history()`. `iter.cur`, `iter@`,
   `.pos`, `.elements` and the `ForLoopGhostIterator` traits are gone.
   Iterators over `&T` give `Seq<&T>`; call `.unref()`. Copy
   `examples/guide/iterators.rs`, not the migration guide's sketch.
4. **No cheating outside the trusted module, and no moving the
   goalposts.** Never add `assume`, `admit`, `axiom fn`,
   `#[verifier::external_body]`, `assume_specification`,
   `external_fn_specification` or `assume_termination` outside
   `src/trusted.rs`, and add nothing there without the user's review.
   Never weaken an `ensures`, strengthen a `requires`, or change a spec
   function's meaning to make a proof pass. If the property is wrong,
   say so and change it deliberately, with verification.md, in the same
   change. `--no-cheating` catches the first list; only the spec diff
   catches the second.
5. **`--no-cheating` cannot be combined with focus flags.** It rejects
   `--verify-module`, `--verify-only-module`, `--verify-function` and
   `--verify-root`, failing with "`--verify-function` is not allowed
   with `--no-cheating`". Iterate without it; gate unfocused with it.
6. **Forward Verus flags to the root crate only.** The crates.io `vstd`
   declares `is-vstd = true`, and `--no-cheating` rejects `--is-vstd`.
   With the default `--fwd-verus-args-to all`,
   `cargo verus verify -- --no-cheating` reaches `vstd` and fails. Use
   `--fwd-verus-args-to roots` (`focus` already defaults to it).
   Inferred from source, not yet run
   ([Q51](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
7. **The API-safety flag is `-V check-api-safety`.** The guide page says
   `-V check-safe-api`, which aborts with "unexpected extended option
   `-V check-safe-api`".
8. **rlimit stays at the default** (10, about 2 s). CI never raises
   `--rlimit`; a function may carry `#[verifier::rlimit(n)]` with
   `n <= 30` and a comment saying why. On
   `Resource limit (rlimit) exceeded`, profile triggers, add asserts,
   split into lemmas, then try `#[verifier::spinoff_prover]`.
9. **Loops are isolated and must terminate.** Inside a loop body,
   nothing from before the loop is known, not even the function's
   `requires`, unless an `invariant` restates it. Every `while` and
   `loop` needs `decreases` ("loop must have a `decreases` clause"). A
   `for` over a range gets one inserted by the macro; other iterators
   depend on their spec's `decrease()`, and an infinite iterator has
   none. Recursive exec and proof functions need `decreases` too. Do not
   add `#[verifier::exec_allows_no_decreases_clause]` or
   `loop_isolation(false)` *(skill)*; every component lists totality as
   a property.
10. **Public functions take no `requires`.** A precondition on a public
    function is an assumption about the unverified caller.
    `-V check-api-safety` fails on "safe API violation: `requires`
    clause is nontrivial". Validate inside and return `Result` or
    `Option`; carry invariants in private-field types with
    `#[verifier::type_invariant]`. kyubi forbids `unsafe`, so the
    guide's `unsafe fn` wrapper pattern is not available.
11. **Exec arithmetic is overflow-checked.** `x + y` on `u64` fails with
    "possible arithmetic underflow/overflow" unless bounds are known.
    Carry bounds in `requires` (private functions) or `invariant`, use
    `checked_add` and friends for outside data, and write specs in
    `int`/`nat` with `as int` casts. Nonlinear facts need
    `by (nonlinear_arith)` or `vstd::arithmetic` lemmas; bit operations
    need `by (bit_vector)`.
12. **Collection equality is extensional.** Verus promotes `==` to `=~=`
    at the top of `assert`, `ensures` and `invariant` only. Equality of
    structs whose fields are `Seq`, `Set` or `Map` needs `=~=` on each
    field or `#[verifier::ext_equal]` on the type; nested collections
    need `=~~=`.
13. **`HashMap` and `HashSet` keys must obey the key model.** `vstd`
    gives `obeys_key_model` for `String`, `str`, the integer types,
    `bool` and some `Box`es, and `builds_valid_hashers` for
    `RandomState`. Any other key type or hasher needs an `assume` in
    `src/trusted.rs`, which in the core stays empty. Use those key
    types, or a `Vec`-backed map.
14. **`cfg(verus_only)` goes only on `use` items and `cfg_attr`
    attributes.** Anything else under it means Verus checks one body
    while rustc builds another, which the guide calls unsound.
15. **Cargo metadata keys are spelled as `metadata.rs` spells them:**
    `verify`, `trusted_crates`, and hyphenated `no-vstd`, `is-vstd`,
    `fmt-as-rust`. `CARGO-VERUS.md`'s `no_vstd` and `is_vstd` are
    silently ignored. Pin `vstd` with `=` to the exact version for the
    release, and move it, the Verus binary and `rust-toolchain.toml` in
    one commit ([D1](../../../docs/architecture.md#decision-records)).
16. **Keep unsupported Rust out of `verus!{}`.** No `async`/`.await`,
    function pointers, `Pin`, std `Mutex`/`RwLock`, user `Drop`,
    `transmute`, destructuring assignment, I/O, printing, closures with
    mutable captures, or `Debug`/serde derives. Floats and `dyn` are
    partial; the core uses neither. `Debug` and `Display` impls go
    outside `verus!{}`; whether `kyubi-core` may hold them at all is
    [Q26](../../../docs/open-questions.md#for-the-user), and whether
    derives inside `verus!{}` behave as documented is
    [Q13](../../../docs/open-questions.md#settled-by-a-test-or-prototype).
    The decision itself stays inside `verus!{}` (gotcha 1).
17. **On Windows, `link` may be Git's coreutils.** Git for Windows'
    `/usr/bin/link` can shadow MSVC's `link.exe`. Run cargo from
    PowerShell, or put the MSVC tools first on `PATH`. Installing Verus
    and the toolchain needs the user's go-ahead
    ([Q3](../../../docs/open-questions.md#for-the-user)).
18. **One function or one lemma per task.** Success falls with task
    size. Prove one item, trim it, record it, commit, then take the
    next.
19. **Inductive invariants need a human skeleton.** The layout tree's
    well-formedness, opaque or closed specs, and relational properties
    are where models fail. If the invariant or lemma structure is not
    already written, stop and ask for one, or propose a skeleton for
    review, before filling in proofs. Every skeleton, invariant or lemma
    a person wrote or corrected goes into the ledger entry's "Human
    help" field.
20. **Grep `vstd`, never guess a lemma name.** Models guess names such
    as `len_mono` that do not exist; the real one here is
    `vstd::set_lib::lemma_len_subset`. Find the name in `vstd`
    ([references/vstd-map.md](references/vstd-map.md)) first.

## Reviewing a Verus diff

Run the gate (steps 9 to 11) first. Then spend attention on what Verus
cannot check:

- whether each changed `spec fn` still says what its verification.md
  property says;
- whether any `requires` grew or `ensures` shrank, and whether a new or
  changed public `ensures` is missing or trivially true;
- whether exec behaviour changed;
- whether `src/trusted.rs` changed, whether the commit records the
  user's review, and whether each island specification is sourced,
  tested and listed;
- whether the commit adds its ledger entry, failed attempts included;
- whether a change to `kyubi-core::egress` (component 13) still proves
  its D16 safety properties; a new path still needs its inventory row
  and, for a third party, the egress review, which no proof replaces,
  and `kyubi-net` still gives each client one explicit route (D20);
- whether the diff adds deciding code to a shell crate, outside
  `verus!{}`, or under `#[verifier::external]` that the placement test
  puts in `kyubi-core` (gotcha 1).

Report each finding as the property ID, the clause, what changed, and
the consequence for the shell. For a misplaced function, name it and the
core module it belongs in.

[mig-mut]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/migration-mut-ref.md
[mig-iter]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/migration-iterators.md
