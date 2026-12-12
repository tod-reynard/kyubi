---
name: verus
description: >-
  Write, prove, debug and review Verus-verified Rust. Use for any code
  inside verus!{}; for spec, proof and exec functions, requires, ensures,
  recommends, invariant and decreases clauses, lemmas, quantifier
  triggers, View impls, type invariants, ghost and tracked state, and
  vstd lookups; for trusted specifications (assume_specification,
  external_body, external_type_specification, the verus::trusted
  module); when cargo verus verify fails, exceeds rlimit, times out or is
  flaky; when reviewing a spec, proof or trusted-code diff, or judging
  whether a specification is strong enough to catch a wrong rule; when
  setting
  up cargo-verus, package.metadata.verus, verusfmt or CI for verified
  crates; and when bumping Verus, vstd or the pinned Rust toolchain. Also
  use before writing unverified code that decides over plain data in a
  project that keeps a verified core, or a synchronous step that could
  be verified. Not for Rust outside verus!{} in unverified crates (use a
  general Rust skill).
---

# Verus

Verus releases weekly, and recent releases changed mutable-reference
postconditions and iterator specs ([migration-mut-ref.md][mig-mut],
[migration-iterators.md][mig-iter]), so recalled syntax is often stale.
Every example in this skill's references is quoted from upstream Verus
at release `release/0.2026.11.22.1ce6a59` (commit `1ce6a59bd727`, as of
2026-11-29) with a permalink, or, where a reference says so, was run
with that release's `verus` binary. Copy from those, from `vstd`, or
from `rust_verify_test/tests/` at the project's pinned commit, never
from memory.

- [First move](#first-move-read-the-projects-pins-and-conventions)
- [One change, start to finish](#one-change-start-to-finish)
- [Gotchas](#gotchas)
- [Reviewing a Verus diff](#reviewing-a-verus-diff)

## First move: read the project's pins and conventions

1. **Read the project's own rules first.** `AGENTS.md`, `CLAUDE.md` or
   the contributing guide, and its verification design docs: which
   crates are verified, each component's property list, what is trusted,
   and any record of proof attempts.
   **Project conventions win over the defaults in this skill** on
   placement, module layout, naming, limits, review and record-keeping.
   They do not license stale syntax or an assumption outside the trusted
   module; those are defects wherever they appear. Where the two
   collide, say so rather than diverging silently.
2. **Read the pins.** `rust-toolchain.toml`, the Verus release named in
   CI or the docs, the `vstd` requirement in the crate's `Cargo.toml`,
   and the resolved version in `Cargo.lock`
   (`rg -A1 '^name = "vstd"' Cargo.lock`). At this skill's release,
   `vstd` is `0.0.0-2026-11-22-0344` and the release's toolchain is
   `1.100.0` (as of 2026-11-29). If the project's release differs,
   re-check every snippet against upstream at its commit and read
   `source/docs/migration-*.md` between the two. `verus --version` names
   the installed release; `cargo verus verify --check-toolchain` checks
   that Verus and `vstd` match.
3. **Read the component's spec** before touching it: its properties,
   what is proved, and what is listed as not proved. The spec says what
   those properties say, no more and no less. If the project names or
   numbers its properties, use those names.
4. **Read the crate's trusted module** (the one marked
   `#[verus::trusted]`). Everything in it is an assumption your proof
   may lean on.

## One change, start to finish

### Specify

1. **Place it (gotcha 1).** If the project keeps a verified core and the
   function could be written over plain data once its inputs were
   converted, it goes in the core, inside `verus!{}`, with `ensures`
   that state its property. That includes a helper an unverified change
   needs.
2. State the property in plain language, from the requirement and not
   from existing code, as the doc comment of the `spec fn` that will
   carry it. If the project keeps a property list and has no such
   property, add it there in the same change rather than inventing one
   in code. List every reading you chose where the requirement is
   silent.
3. Write or adjust the `spec fn` model and the `View` impl that maps
   exec state to it.
4. Write the exec signatures with `requires` and `ensures`. Every public
   exec function's `ensures` states its documented property, determines
   the result (gotcha 22), and names every argument. Public functions
   called from unverified code get no `requires` (gotcha 10).
5. State each rule a second time, in another form: cases in literal
   terms, a lemma in values, worked examples, or a relational property
   (gotcha 21). Read the caller, or write it, before freezing the
   contract (gotcha 24).
   [references/spec-quality.md](references/spec-quality.md) shows each
   with a run example.

### Iterate

Focused runs, without `--no-cheating`, which rejects the focus flags.

6. Verify one function:
   `cargo verus focus -p <crate> -- --verify-only-module <module> --verify-function <function> --expand-errors`.
   For a crate in another workspace, add
   `--manifest-path <dir>/Cargo.toml` before `--`. `--verify-function`
   needs `--verify-only-module` or `--verify-root`, and Verus rejects it
   alongside `--verify-module`.
7. Read the whole error output, every note and every `--expand-errors`
   span, before editing.
   [references/debugging-proofs.md](references/debugging-proofs.md) maps
   each error to a fix.
8. Fix with intermediate `assert`s, `assert … by`, and extracted lemmas.
   Temporary `assume`s may bisect a failure during this phase only.
9. Once it verifies, trim: delete each assert or lemma call you added
   and keep it only if verification fails without it (the guide's LLM
   chapter finds model proofs two to three times longer than needed,
   [llmforverusproof.md][llm]). Trim proof hints only, never the second
   statement of a rule from step 5. If it will not verify, stop: the
   function keeps its real `ensures`, failing, and is reported as an
   open item (gotcha 1). If the project lets an unproved verified kernel
   in an unverified crate fall back to tested code, follow that rule and
   record why.
10. Check the spec by mutating it: seed a slip in the body, and one
    misreading of the rule in the body and the spec function together,
    and confirm Verus rejects both
    ([spec-quality.md](references/spec-quality.md#check-the-spec-by-mutating-it)).

### Gate

Unfocused, with `--no-cheating`.

11. `cargo verus verify -p <crate> --fwd-verus-args-to roots -- --no-cheating`.
    CI also passes `--check-toolchain`. Add `-V check-api-safety` only
    if the project has chosen it, knowing its cost (gotcha 10).
12. Plain `cargo build` and `cargo test` of the workspace on the same
    toolchain. This proves ghost erasure and runs the unverified side's
    tests, including the second check of the spec (gotcha 23).
13. `cargo verus fmt` (CI runs `cargo verus fmt --check`; it needs
    `verusfmt` on `PATH` or in `VERUSFMT`).
14. Diff every `spec fn`, `requires`, `ensures`, `invariant` and type
    invariant against the base revision, and grep the diff for `assume`,
    `admit`, `external_body`, `axiom`, `assume_specification`,
    `verus::trusted` and `verifier::external`. Check that no deciding
    code was added outside `verus!{}` or in an unverified crate; neither
    the gate nor `--no-cheating` sees that. State in the report any exec
    behaviour you changed.
15. **Record the attempt** if the project keeps a proof log or ledger:
    in the same commit, verified or not, with failures, the stop and any
    human help recorded as plainly as success. Record any exec bug a
    failed proof exposed (what, and on which input), the mutants tried
    and which survived, and what second check the spec has.

### References

- Read [references/spec-quality.md](references/spec-quality.md) before
  writing or reviewing any `ensures`, spec function or property lemma,
  and before calling a component verified.
- Read [references/syntax.md](references/syntax.md) before writing any
  Verus construct you have not copied from the surrounding file.
- Read [references/vstd-map.md](references/vstd-map.md) before calling
  or naming any `vstd` lemma, spec function or broadcast group.
- Read [references/crate-design.md](references/crate-design.md) when
  adding a module, a type, a public function, a trusted item, a
  capability token, a verified kernel inside an unverified crate, a
  sans-IO step or a proof-log entry.
- Read [references/cargo-and-ci.md](references/cargo-and-ci.md) when
  changing `Cargo.toml`, choosing `cargo verus` subcommands or flags,
  writing a CI step, or updating Verus, `vstd` or the toolchain.

## Gotchas

Each of these defeats a reasonable assumption. Hold them before writing.

1. **Logic placed outside the proof escapes every check.** In a project
   with a verified core, a function that could be written over plain
   data (integers, strings, `Vec`, enums, structs) once its inputs were
   converted belongs in the core, inside `verus!{}`, with `ensures` that
   state its property. The unverified shell keeps I/O, async
   orchestration, library and OS calls, rendering, parsing and
   serializing, conversion at the boundary, and whatever exceptions the
   project lists. "Faster to write outside the core" is not one. So:
   - Do not write a deciding helper in an unverified crate, outside
     `verus!{}`, or under `#[verifier::external]` to avoid a proof.
     `--no-cheating` does not reject any of these, so only review
     catches them.
   - A public exec function with no `ensures`, or with an `ensures` that
     is trivially true (`r == r`, implied by the return type, or a
     restated `requires`), is a defect, not a proof.
   - Every addition to the trusted module is an assumption. It carries a
     comment naming what it describes and why, gets a human review, and
     the commit says so.
   - A proof you cannot finish keeps its real `ensures`, failing. Report
     it as an open item and ask.
2. **Mutable-reference postconditions changed.** In `ensures`, write
   `*final(x)` for the value at return and `*old(x)` for the value at
   entry. A bare `*x` in a postcondition is an error: "to dereference a
   mutable reference parameter in a postcondition, disambiguate by
   wrapping it in either `old` or `final`". In `requires`, `*x` is the
   entry value. Two guide pages still show the old form
   ([syntax.md](references/syntax.md#mutable-references-in-contracts)).
   Never add
   `#[verifier::deprecated_postcondition_mut_ref_style(true)]`; upstream
   says it will be removed.
3. **Iterator specs changed.** In `for x in it: expr` invariants use
   `it.index()`, `it.seq()` and `it.history()`. `iter.cur`, `iter@`,
   `.pos`, `.elements` and the `ForLoopGhostIterator` traits are gone.
   Iterators over `&T` give `Seq<&T>`; call `.unref()`. Copy
   `examples/guide/iterators.rs`, not the migration guide's sketch.
4. **No cheating outside the trusted module, and no moving the
   goalposts.** Never add `assume`, `admit`, `axiom fn`,
   `#[verifier::external_body]`, `assume_specification`,
   `external_fn_specification` or `assume_termination` outside the
   `#[verus::trusted]` module, and add nothing there without review.
   Never weaken an `ensures`, strengthen a `requires`, or change a spec
   function's meaning to make a proof pass. If the property is wrong,
   say so and change it deliberately, with the project's property list,
   in the same change. `--no-cheating` catches the first list; only the
   spec diff catches the second.
5. **`--no-cheating` cannot be combined with focus flags.** It rejects
   `--verify-module`, `--verify-only-module`, `--verify-function` and
   `--verify-root`, failing with "`--verify-function` is not allowed
   with `--no-cheating`". Iterate without it; gate unfocused with it.
6. **Forward Verus flags to the root crate only.** The crates.io `vstd`
   declares `is-vstd = true`, and `--no-cheating` rejects `--is-vstd`.
   With the default `--fwd-verus-args-to all`,
   `cargo verus verify -- --no-cheating` reaches `vstd` and fails. Use
   `--fwd-verus-args-to roots` (`focus` already defaults to it). This is
   inferred from the cargo-verus and `rust_verify` source at this
   release, not yet observed in a run.
7. **The API-safety flag is `-V check-api-safety`.** The guide page says
   `-V check-safe-api`, which aborts with "unexpected extended option
   `-V check-safe-api`".
8. **Keep rlimit at the default** (10, about 2 s). Never raise
   `--rlimit` globally or in CI. Raise one function's budget with
   `#[verifier::rlimit(n)]` and a comment saying why, under the
   project's ceiling, or a small multiple of the default such as 30 when
   it has none. On `Resource limit (rlimit) exceeded`, profile triggers,
   add asserts, split into lemmas, then try
   `#[verifier::spinoff_prover]`. The guide's LLM chapter warns that
   some models set limits like 2000 and wait for many hours
   ([llmforverusproof.md][llm]).
9. **Loops are isolated and must terminate.** Inside a loop body,
   nothing from before the loop is known, not even the function's
   `requires`, unless an `invariant` restates it. Every `while` and
   `loop` needs `decreases` ("loop must have a `decreases` clause"). A
   `for` over a range gets one inserted by the macro; other iterators
   depend on their spec's `decrease()`, and an infinite iterator has
   none. Recursive exec and proof functions need `decreases` too. Do not
   add `#[verifier::exec_allows_no_decreases_clause]` (it drops the
   termination check) or `loop_isolation(false)` (it hides which facts
   the body relies on) to get a proof through.
10. **Public functions take no `requires`** when unverified code calls
    them. A precondition there is an assumption about a caller nothing
    checks. Validate inside and return `Result` or `Option`; carry
    invariants in private-field types with
    `#[verifier::type_invariant]`. The guide's other pattern, an
    `unsafe fn` wrapper, only hands the obligation to the caller, and is
    unavailable where the project forbids `unsafe`.
    `-V check-api-safety` (marked experimental) enforces the rule, at a
    price: it also refuses every call the crate makes to a function with
    a `requires`, `vstd`'s included, so Vec indexing, a `for` loop over
    a range, `?`, `unwrap` and `vec!` all fail it (run 2026-12-12), and
    `String ==` panics it. Verus already proves a callee's precondition
    at each call, so those refusals guard nothing. A source scan for
    `requires` on public exec functions enforces the rule without the
    cost
    ([cargo-and-ci.md](references/cargo-and-ci.md#what--v-check-api-safety-costs)).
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
    `RandomState`. Any other key type or hasher needs an `assume` in the
    trusted module. Use those key types, or a `Vec`-backed map.
14. **`cfg(verus_only)` goes only on `use` items and `cfg_attr`
    attributes.** Anything else under it means Verus checks one body
    while rustc builds another, which the guide calls unsound.
15. **Cargo metadata keys are spelled as `metadata.rs` spells them:**
    `verify`, `trusted_crates`, and hyphenated `no-vstd`, `is-vstd`,
    `fmt-as-rust`. `CARGO-VERUS.md`'s `no_vstd` and `is_vstd` are
    silently ignored. Pin `vstd` with `=`, and move it, the Verus binary
    and `rust-toolchain.toml` in one commit.
16. **Keep unsupported Rust out of `verus!{}`.** No `async`/`.await`,
    function pointers, `Pin`, std `Mutex`/`RwLock`, user `Drop`,
    `transmute`, destructuring assignment, I/O, printing, closures with
    mutable captures, or serde derives. Floats and `dyn` are partial.
    `#[derive(Debug, Clone, Copy, PartialEq, Eq)]` on a struct inside
    `verus!{}` builds and verifies at this release (run 2026-12-12), so
    hand-written `Debug` impls are needed only where a value must print
    differently from its fields, such as a secret printed as its length.
    `Display` impls go outside `verus!{}`. The decision itself stays
    inside `verus!{}` (gotcha 1).
17. **On Windows, `link` may be Git's coreutils.** Git for Windows'
    `/usr/bin/link` can shadow MSVC's `link.exe`. Run cargo from
    PowerShell, or put the MSVC tools first on `PATH`.
18. **One function or one lemma per task.** Success falls with task
    size. Prove one item, trim it, record it, commit, then take the
    next.
19. **Inductive invariants need a human skeleton.** Well-formedness of
    recursive or arena-shaped structures, opaque or closed specs, and
    relational properties are where models fail. If the invariant or
    lemma structure is not already written, stop and ask for one, or
    propose a skeleton for review, before filling in proofs. Record
    every skeleton, invariant or lemma a person wrote or corrected.
20. **Grep `vstd`, never guess a lemma name.** Models guess names such
    as `len_mono` that do not exist; the real one here is
    `vstd::set_lib::lemma_len_subset`. Find the name in `vstd`
    ([references/vstd-map.md](references/vstd-map.md)) first.
21. **A rule written in one place verifies however it is read.** An
    `ensures` of the form `r == spec_f(args)`, where `spec_f` is the
    body in other words, catches a slip in the body but not a misreading
    of the rule: change the body and `spec_f` together and everything
    verifies. Every lemma that reaches the rule only through `spec_f`
    agrees with it. State each rule a second time, in another form:
    cases in literal terms as extra `ensures`, a lemma in values, the
    requirement's worked examples, or a relational property. Write that
    statement from the requirement, not from `spec_f`
    ([spec-quality.md](references/spec-quality.md#state-each-rule-twice-in-another-form)).
22. **A contract that an always-failing implementation meets is
    under-determined.** `r is Ok ==> P` is satisfied by a function that
    always refuses, and an edit whose `ensures` only says the result is
    well formed is satisfied by one that changes nothing, or everything.
    State success and each refusal as `<==>`, give every refusal variant
    its condition, state a frame, and make every argument appear in the
    contract. Try the trivial implementations against a new contract
    ([spec-quality.md](references/spec-quality.md#contracts-that-determine-the-result)).
23. **Verified means the code meets the spec, not that the spec is
    right.** A spec needs a second check that its author did not write:
    tests or a differential comparison whose expected values come from
    the requirement or an established implementation, committed beside
    the consuming code, or a person's review of the top-level
    statements. A randomized comparison run once and thrown away guards
    nothing. For a function over a few enums and booleans, an exhaustive
    test is that check, and a mirror spec adds only totality. A
    component without its second check is verified against an unchecked
    spec; record it so.
24. **Specify against the caller and the world as it is.** A function
    verified before anything calls it gets properties chosen without
    knowing how they will be used, and inputs from a library encode an
    assumption about how that library delivers them (one batch or
    several, in order or not). Write or read the call site before
    freezing the contract, read the library's source at the pinned
    version, and write the assumption beside the property. When code
    moves into a verified crate, the old code is not the oracle: a spec
    written from it proves the new code agrees with the old, bugs
    included.

## Reviewing a Verus diff

Run the gate (steps 11 to 13) first. Then spend attention on what Verus
cannot check:

- whether each changed `spec fn` still says what its documented property
  says;
- whether any `requires` grew or `ensures` shrank, and whether a new or
  changed public `ensures` is missing or trivially true;
- whether each new or changed rule is stated a second time in another
  form, outside the spec function the contract names, and where (gotcha
  21);
- whether an always-refusing or do-nothing implementation would meet a
  new contract, and whether every argument appears in it (gotcha 22);
- which mutants were tried against the change and which survived;
- whether the spec has a committed second check, and whether the
  function has a caller that relies on what it proves (gotchas 23 and
  24);
- whether exec behaviour changed;
- whether the trusted module changed, whether the commit records its
  review, and whether each new trusted specification is sourced, tested
  against the real library and listed where the project lists its
  assumptions;
- whether the commit adds its proof-log entry, failed attempts included,
  if the project keeps one;
- whether a capability token still has no public constructor other than
  its verified decision function, and whether the unverified effect path
  still demands it;
- whether the diff adds deciding code to an unverified crate, outside
  `verus!{}`, or under `#[verifier::external]` that belongs in the
  verified core (gotcha 1).

Report each finding as the property, the clause, what changed, and the
consequence for unverified callers. For a misplaced function, name it
and the verified module it belongs in.

[mig-mut]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/migration-mut-ref.md
[mig-iter]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/migration-iterators.md
[llm]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/llmforverusproof.md
