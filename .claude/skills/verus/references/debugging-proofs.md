# Debugging proofs

How to turn a failing or slow `cargo verus` run into a passing one
without weakening anything. Flags and messages are from upstream Verus
at release `release/0.2026.11.22.1ce6a59` (commit `1ce6a59bd727`):
option definitions in [`rust_verify/src/config.rs`][config] and message
strings in `vir/src` and `rust_verify/src`, read 2026-11-29. They are
read from source and not reproduced in a run.

## Contents

- [The focused loop](#the-focused-loop)
- [Reading the output](#reading-the-output)
- [Error messages and first fixes](#error-messages-and-first-fixes)
- [Localising a failure with assert and assume](#localising-a-failure-with-assert-and-assume)
- [Timeouts: rlimit exceeded](#timeouts-rlimit-exceeded)
- [Profiling quantifier triggers](#profiling-quantifier-triggers)
- [Splitting a proof](#splitting-a-proof)
- [Flaky proofs and spinoff_prover](#flaky-proofs-and-spinoff_prover)
- [Measuring time](#measuring-time)
- [Other diagnostic flags](#other-diagnostic-flags)
- [What not to do](#what-not-to-do)

## The focused loop

Verify one function, without dependencies and without `--no-cheating`:

```text
cargo verus focus -p <crate> -- --verify-only-module <module> --verify-function <function> --expand-errors
```

- `focus` skips re-verifying dependencies, stores its artifacts in
  `target/verus-partial`, and forwards the arguments after `--` to the
  root crates only ([cargo_verus.md][cargo-guide]).
- `--verify-module` takes a module path such as `parser` or
  `parser::header` and verifies that module and its descendants.
  `--verify-only-module` takes the same path but excludes descendants.
  `--verify-function` "matches on unique substring (foo) or wildcards at
  ends of the argument (*foo, foo*, *foo*)" within exactly one
  `--verify-only-module` or `--verify-root`. Verus rejects
  `--verify-function` together with `--verify-module`; the flag's help
  text still names `--verify-module`, but the argument check does not
  accept it ([config.rs][config], read 2026-11-29).
- `--no-cheating` refuses all four focus flags (`--verify-root`,
  `--verify-module`, `--verify-only-module`, `--verify-function`), so
  every command on this page that uses them is an iterate run, and the
  gate run is always unfocused (SKILL.md gotcha 5).
- For a crate in another workspace, add
  `--manifest-path <dir>/Cargo.toml` before `--`.

A passing focused run proves nothing about the crate. Finish with the
unfocused gate from SKILL.md.

## Reading the output

Read all of it before editing. A run prints, for each failure, the
failing obligation with its span and, usually, a second span pointing at
the clause it came from ("failed this postcondition"). Under the errors
it prints notes, then a summary line that starts
`verification results::` and counts verified items and errors.

- **`--expand-errors`** ("When the proof fails, try to minimize the
  failing predicate", [config.rs][config]) unfolds the failing assertion
  through spec function definitions and conjunctions and points at the
  innermost conjunct that could not be proved. The upstream tests show
  it reaching through `match` arms and nested spec calls
  ([expand_errors.rs][expand-tests]). Fix that conjunct first.
- **Recommends notes.** After a failure Verus re-checks the `recommends`
  of spec functions used in the failing function (on by default;
  `--no-auto-recommends-check` turns it off). A "recommendation not met"
  note often names the real problem, such as an index that may be out of
  range or an `as` cast that may truncate.
- **Trigger notes.** A note that Verus chose a trigger with low
  confidence is a warning about future performance, not about this
  failure.
- **`--multiple-errors N`** (default 2) controls how many extra errors
  per function Verus looks for after the first.

## Error messages and first fixes

The exact strings, so a search of the output finds the row.

| Message (verbatim) | What it means | First fix |
|---|---|---|
| `postcondition not satisfied` | An `ensures` clause is not proved on some path | `--expand-errors`; assert the clause at the end of each branch to find the path |
| `precondition not satisfied` | A call's `requires` is not proved at the call site | Assert each `requires` of the callee just before the call |
| `assertion failed` | An `assert` is not proved | Assert the facts it depends on, one step earlier |
| `invariant not satisfied before loop` | The invariant is false on entry | Check the initial values; an invariant with `<` where `<=` is needed fails on exit, not entry |
| `invariant not satisfied at end of loop body` | The body does not preserve it | Add the facts the body needs to the invariant, including the function's `requires` (loop isolation) |
| `decreases not satisfied at end of loop` | The measure did not shrink on some path through the body | Choose a measure that every path reduces, and add the bounds that show it to the invariant |
| ``loop must have a `decreases` clause`` | A `while` or `loop` has no `decreases` | Add one; do not add `exec_allows_no_decreases_clause` |
| ``recursive function must have a `decreases` clause`` | Recursion without a measure | Add `decreases` on the argument that shrinks |
| `possible arithmetic underflow/overflow` | Exec arithmetic may leave the type's range | Bound the operands in `requires` (private fns) or `invariant`, or use `checked_*` |
| `recommendation not met` | A spec function's `recommends` may not hold | Usually points at the real bug; fix the bound, or `#[verifier::truncate]` on an intended truncating cast |
| `Resource limit (rlimit) exceeded; consider rerunning with --profile for more details` | Z3 gave up within the budget | [Timeouts](#timeouts-rlimit-exceeded) |
| ``could not automatically infer triggers for this quantifier; use `#[trigger]` annotations to manually mark trigger terms instead`` | No usable trigger term | Mark one with `#[trigger]` that mentions every bound variable |
| ``cannot call function `NAME` with mode proof`` | A lemma called from exec code outside `proof { }` | Wrap the call in `proof { ... }` |
| ``to dereference a mutable reference parameter in a postcondition, disambiguate by wrapping it in either `old` or `final` `` | Bare `*x` in `ensures` | `*final(x)` or `*old(x)` |
| ``safe API violation: `requires` clause is nontrivial for function `vstd::…` `` or `` `core::…` `` (or `` `unwind` clause is nontrivial for trait method `core::ops::try_trait::Try::branch` ``) | `-V check-api-safety` refuses a call to a library function with a `requires` (indexing, `for`, `?`, `unwrap`, `vec!`), not a fault in your API | Rewrite without the call, or drop the flag and enforce its rule another way ([cargo-and-ci.md](cargo-and-ci.md#what--v-check-api-safety-costs)) |
| ``safe API violation: `requires` clause is nontrivial`` | `-V check-api-safety` found a public fn with `requires` | Remove it: validate inside and return `Result`/`Option`, or make the fn private |
| ``unexpected extended option `-V check-safe-api` `` | Misspelled flag from the guide | `-V check-api-safety` |
| `` `--verify-function` is not allowed with `--no-cheating` `` | Focus flag in a gate run | Drop the focus flags, or drop `--no-cheating` while iterating |
| `` `--is-vstd` is not allowed with `--no-cheating` `` | `--no-cheating` forwarded to `vstd` (expected from source, not yet observed) | Add `--fwd-verus-args-to roots` |

The table's backticked strings are from `vir/src/ast_to_sst.rs`,
`vir/src/recursion.rs`, `vir/src/triggers_auto.rs`,
`rust_verify/src/rust_to_vir_expr.rs`, `rust_verify/src/config.rs` and
`rust_verify_test/tests/safe_api.rs` at the pinned commit. The CLI
prefixes its own errors with `error: `.

## Localising a failure with assert and assume

The guide's method ([assert_assume.md][assert-assume]) bisects a failure
with temporary `assume`s:

1. `assume` the failing postcondition at the end of the function. If
   everything else now verifies, the failure is in reaching that
   postcondition.
2. Move a copy of the `assume` into each branch. Turn one copy into an
   `assert`. The branch that fails is where to work.
3. Inside that branch, `assert` the intermediate facts you expect, one
   at a time, from the top. The first `assert` that fails marks the
   missing step.
4. Supply that step: an earlier `assert`, a lemma call, `reveal`, a
   `=~=`, a nonlinear lemma from `vstd::arithmetic`, or a stronger loop
   invariant.
5. Delete every `assume`. The gate's `--no-cheating` rejects any that
   remain.

If no supplied step closes the gap, the function stays where it is, with
its real `ensures`, failing. Report it as an open item and ask. Do not
move it out of the proof (SKILL.md gotcha 1).

Iterate on the focused command, which does not carry `--no-cheating`,
while `assume`s are present.

## Timeouts: rlimit exceeded

The default rlimit is 10, "meant to be around 2 seconds"
([reference-attributes.md][attrs]). Follow the project's ceiling for a
single function's `#[verifier::rlimit(n)]`; without one, 30 (three times
the default) with a comment saying why is a sound limit, and CI never
passes `--rlimit`. The guide's checklist ([checklist.md][checklist])
gives this order:

1. **Profile the triggers** ([below](#profiling-quantifier-triggers)). A
   quantifier that instantiates thousands of times is the usual cause.
2. **Add intermediate asserts** so the solver does not search for the
   steps.
3. **Hide definitions** the proof does not need: make a heavy spec
   function `#[verifier::opaque]` and `reveal` it only where used, or
   keep it `closed` and export lemmas about it.
4. **Split the proof** into lemmas ([below](#splitting-a-proof)).
5. **Isolate the function** with `#[verifier::spinoff_prover]`.
6. Only then raise that one function's rlimit, within the ceiling.

Other common causes: nonlinear arithmetic left to the default solver
(use `by (nonlinear_arith)` with a `requires` that lists only the needed
facts, or a `vstd::arithmetic` lemma), a recursive spec function
revealed with too much fuel, and too many ambient `broadcast use`
groups.

## Profiling quantifier triggers

From [profiling.md][profiling]:

- `--profile` collects prover data when a resource limit is hit and
  launches the analysis. The guide "strongly recommend[s]" combining it
  with `--rlimit 1`, so the log stays small.
- `--profile-all` profiles a function that verifies but slowly; combine
  it with one `--verify-only-module` (Verus rejects `--verify-module`
  here; [config.rs][config], read 2026-11-29) and `--verify-function` in
  an iterate run, without `--no-cheating`.
- The report lists each user-level quantifier with its instantiation
  count and a cost that weights instantiations which cause further
  instantiations. The top entry is usually the culprit; a quantifier
  with the same count but lower cost is often an "innocent bystander"
  fed by it.
- If every quantifier has few instantiations, quantifiers are not the
  cause; look at nonlinear arithmetic or the size of the function
  instead.

Fixes for a hot quantifier: a more specific trigger (a spec function
application rather than an index or arithmetic term), a trigger that
avoids matching loops (a trigger term that reappears with new arguments
in the quantifier's own body), a `closed` or `opaque` wrapper that keeps
the quantifier out of scope, or a lemma that states the instance you
need. `--triggers` prints the triggers Verus chose;
`--triggers-mode verbose` prints all of them.

## Splitting a proof

Solver time grows faster than proof size, so smaller queries are often
the difference between a timeout and a quick pass
([breaking_proofs_into_pieces.md][split]). Two patterns:

- **Extract a sub-proof.** Find a piece `P` that establishes facts `S`.
  Move `P` into a `proof fn` whose `ensures` are `S` and whose
  `requires` are the parts of the context `P` needs, passing local
  variables as parameters. Call the lemma where `P` was. Often parts of
  `P` become unnecessary once the lemma's context is small.
- **Chain lemmas.** Cut a long proof into lemmas 1 to n, where lemma k's
  `ensures` are lemma k+1's `requires`, the first takes the original
  `requires`, and the last gives the original `ensures`. Name the
  intermediate conditions as spec functions.

Name a lemma that carries a documented property after that property
(with its ID, if the project numbers properties); keep a helper lemma
private and name it for what it states.

## Flaky proofs and spinoff_prover

By default Verus uses one solver instance per module, so a function sees
every fact in its module. `#[verifier::spinoff_prover]` "runs the
verification of the given proof or exec function in a fresh SMT solver
instance", which makes it less sensitive to unrelated edits and lets it
run in parallel with the rest of the module, at some setup cost
([spinoff_prover.md][spinoff]). `-V spinoff-all` does this for every
function; use it to test whether a failure is caused by cross-talk, not
as a permanent setting.

A proof that passes or fails with unrelated changes is flaky. Treat it
as a timeout waiting to happen: add asserts, hide definitions, or split
it.

## Measuring time

- `--time` reports where verification time went; `--time-expanded`
  breaks it down by module; `--output-json` emits results and timing as
  JSON ([performance.md][perf]). These flags also report the SMT
  resources (rlimit) used.
- `--num-threads N` sets verification parallelism (default: available
  parallelism).
- Keep CI's `--time` output as an artifact so a slowdown shows up in
  review ([cargo-and-ci.md](cargo-and-ci.md#ci-recipe)).

## Other diagnostic flags

| Flag | Use |
|---|---|
| `-V axiom-usage-info` | Lists the broadcast lemmas and groups each function's proof may have used; narrow with `--verify-only-module` and `--verify-function` in an iterate run, without `--no-cheating` ([broadcast_proof.md][broadcast]) |
| `--triggers`, `--triggers-mode MODE` | Show chosen triggers (`silent`, `selective` default, `all-modules`, `verbose`, `verbose-all-modules`) |
| `--log-all`, `--log smt`, `--log-dir DIR` | Dump VIR, AIR and SMT queries (default directory `.verus-log`) |
| `--record` | Rerun and zip the sources and output for an upstream bug report; check the zip for private data first |
| `#![verifier::proof_note("text")]` on a clause | Adds text such as a property ID to the error when that clause fails ([reference-attributes.md][attrs]) |

## What not to do

- Raise `--rlimit` globally, or a function's rlimit above the ceiling,
  or use `rlimit(infinity)`.
- Add `#[verifier::loop_isolation(false)]` to avoid restating facts in
  an invariant.
- Leave an `assume` "for now", or add `external_body` to get past a hard
  function.
- Weaken an `ensures`, strengthen a `requires`, or change a spec
  function to make the proof go through. Replacing the property with a
  trivially true `ensures` is the same defect.
- Move the hard part out of the proof: into an unverified crate, outside
  `verus!{}`, or under `#[verifier::external]`. `--no-cheating` does not
  catch this; review does (SKILL.md gotcha 1).
- Guess a `vstd` lemma name and iterate on "not found" errors; look it
  up ([vstd-map.md](vstd-map.md)).

[config]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify/src/config.rs
[cargo-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/cargo_verus.md
[expand-tests]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify_test/tests/expand_errors.rs
[assert-assume]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/assert_assume.md
[attrs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/reference-attributes.md
[checklist]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/checklist.md
[profiling]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/profiling.md
[split]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/breaking_proofs_into_pieces.md
[spinoff]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/spinoff_prover.md
[perf]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/performance.md
[broadcast]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/broadcast_proof.md
