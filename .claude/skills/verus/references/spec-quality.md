# Specifications that catch mistakes

A proof shows that code meets its specification, nothing more. Verus
cannot tell a specification that says what was meant from one that
repeats the code's mistake. This file is about writing specifications
that fail when the code is wrong: what makes a spec weak, how to state a
rule so a misreading is caught, how to check a spec before trusting it,
and what to check outside the prover.

The examples were run with the standalone `verus` binary
(`verus --crate-type=lib <file>`) at release
`release/0.2026.11.22.1ce6a59` on 2026-12-12. The failure counts quoted
are from those runs.

## Contents

- [The rule written in one place](#the-rule-written-in-one-place)
- [State each rule twice, in another form](#state-each-rule-twice-in-another-form)
- [Contracts that determine the result](#contracts-that-determine-the-result)
- [Lemmas that only unfold a definition](#lemmas-that-only-unfold-a-definition)
- [Where the spec comes from](#where-the-spec-comes-from)
- [Small finite inputs](#small-finite-inputs)
- [Check the spec by mutating it](#check-the-spec-by-mutating-it)
- [The second check outside the prover](#the-second-check-outside-the-prover)
- [Reviewing a specification](#reviewing-a-specification)

## The rule written in one place

The most common shape of an exec contract is a mirror:

```rust
/// A retry is allowed while fewer than `max` attempts have been made.
pub open spec fn spec_may_retry(attempts: u64, max: u64) -> bool {
    attempts < max
}

pub fn may_retry_mirror(attempts: u64, max: u64) -> (r: bool)
    ensures
        r == spec_may_retry(attempts, max),
{
    attempts < max
}
```

The `ensures` pins the result to the spec function, and the spec
function is the body written again. It does catch a slip in the body:
change the body's `<` to `<=` and the postcondition fails. It does not
catch a misreading of the rule. A writer who reads "fewer than `max`" as
"at most `max`" changes the spec function and the body together, and
everything verifies. The rule exists in one place, and every other
statement refers to that place by name.

A mirror is not wrong. It is the right way to tie exec code to a model
when the model is written differently from the code: a recursive
definition against a loop, a `Map` against a `Vec`, a ghost history
against a compressed state. When the spec function is the body in other
words, though, the proof checks only that the two copies agree. Treat
such a contract as half done until the rule is stated a second time.

The same shape hides in larger code. A property section whose every
statement goes through one closed predicate, a type invariant defined by
one spec function, or a lemma whose `requires` and `ensures` both name
the same definition all carry the rule once.

## State each rule twice, in another form

Add a statement of the rule that does not go through the spec function,
so that a misreading has to be made twice, in two different forms, to
pass. Any of these works:

- **Cases in literal terms**, as extra `ensures` clauses on the exec
  function:

  ```rust
  pub fn may_retry(attempts: u64, max: u64) -> (r: bool)
      ensures
          r == spec_may_retry(attempts, max),
          attempts == 0 && max > 0 ==> r,
          attempts >= max ==> !r,
  {
      attempts < max
  }
  ```

  With the misreading applied to the spec function and the body, the
  mirror version verified and this one failed on
  `attempts >= max ==> !r` (one error).

- **A lemma in literal terms**, in the module that defines the spec
  function (a `closed` spec cannot be unfolded elsewhere):

  ```rust
  proof fn lemma_may_retry_cases(max: u64)
      ensures
          !spec_may_retry(max, max),
          max > 0 ==> spec_may_retry((max - 1) as u64, max),
  {
  }
  ```

  The empty body is fine here: the statement is what matters, and it is
  written in values, not in terms of the definition. The same misreading
  failed this lemma too.

- **Concrete examples** as `assert`s in a proof function: the design's
  own worked examples, each one input and its expected answer. They pin
  single points and suit small rules.

- **A relational property**: monotone, idempotent, a round trip, a
  conservation law, a frame ("nothing else changes"), a refinement to a
  separately written model. These state what the rule must satisfy
  without restating the rule, and catch whole classes of misreading.

Write the second statement from the requirement, not by reading the spec
function: a second statement derived from the first repeats its
mistakes.

## Contracts that determine the result

A contract can be satisfied by code that does nothing useful. Check
every new contract against two trivial implementations: one that always
refuses and one that always does nothing. If either verifies, the
contract is under-determined.

```rust
pub fn check_name_weak(n: &Vec<u8>) -> (r: Result<(), Refusal>)
    ensures
        r is Ok ==> 0 < n.len() <= 32,
{
    Err(Refusal::Empty)   // verifies: a refusal is never wrong under this contract
}

pub fn check_name(n: &Vec<u8>) -> (r: Result<(), Refusal>)
    ensures
        r is Ok <==> 0 < n.len() <= 32,
        r == Err::<(), Refusal>(Refusal::Empty) <==> n.len() == 0,
        r == Err::<(), Refusal>(Refusal::TooLong) <==> n.len() > 32,
{
    if n.len() == 0 {
        Err(Refusal::Empty)
    } else if n.len() > 32 {
        Err(Refusal::TooLong)
    } else {
        Ok(())
    }
}
```

The weak version verifies with a body that always refuses. So:

- State success and each refusal as "exactly when" (`<==>`), not only
  "if" (`==>`). A one-way refusal clause lets a function refuse inputs
  it should accept.
- Give each refusal variant its condition, so the reason reported is
  checked too.
- State a frame for an edit: what it changes, and that nothing else
  changes. An edit whose contract only says the result is well formed
  can reorder, drop or duplicate everything else.
- Make every argument appear in the contract. A destination, a side or a
  mode that the `ensures` never mentions is unconstrained, and any value
  of it verifies.
- When a public wrapper calls an inner operation, pass the inner
  operation's facts through the wrapper's `ensures`. Dropping them at
  the wrapper leaves callers with the weaker contract.

## Lemmas that only unfold a definition

A lemma whose body is empty and whose statement follows from unfolding
one definition holds for whatever that definition says. It is useful as
documentation, and as a named fact other proofs can call. It is not a
second statement of the rule, and it does not show that the property was
proved in any sense beyond the definition. When counting which
properties a component states independently, leave such lemmas out.

## Where the spec comes from

- **Write the specification from the requirement, before reading the
  code.** When existing unverified code moves into a verified crate, the
  old code is not the oracle: a spec written from it proves that the new
  code agrees with the old, bugs included.
- **Mark every reading.** Where the requirement is silent and you chose
  a reading, list the choice with the property. A reading said to be
  fixed by proof names the clause or lemma that fixes it; a reading that
  lives only in the code is not fixed by anything.
- **Specify against the caller.** Write the call site in the same
  change, or at least read the code that will call the function, before
  freezing the contract. A function verified before any caller exists
  gets its properties chosen without knowing how they will be used, and
  is easily proved correct for inputs the caller never sends.
- **Model a library from its observed behaviour.** A spec that takes
  input from an SDK, a protocol or the operating system encodes an
  assumption about how that input arrives: in one batch or several,
  ordered or not, possibly repeated. Read the library's source at the
  pinned version, or record what it does in a test, and write the
  assumption next to the property. Nothing checks it otherwise.

## Small finite inputs

When a function's inputs are a few enums and booleans, its spec function
is usually the same `match` as its body. The proof then adds totality
(no panic, no overflow, termination), which is real, and checks that the
two copies agree, which is little. The independent check for such a
function is one of:

- an exhaustive test whose expected values are written from the
  requirement, by someone who has not read the spec function, over every
  input; build the input list through a `match` with no wildcard arm, so
  that a new variant breaks the test until it is covered;
- per-case `ensures` clauses written in literal terms, as above.

Either one costs less than a spec model plus property lemmas that read
the model back.

## Check the spec by mutating it

Before trusting a specification, seed the mistakes it should catch and
confirm that Verus objects:

1. **A slip in the body.** Change one comparison, constant, branch or
   default in an exec body only. Verus should fail, inside that
   function. If it verifies, the contract does not determine that part
   of the result.
2. **A consistent misreading.** Apply one wrong idea to the exec body
   and to the spec function it names, together, and leave every lemma
   statement and every other `ensures` alone. Verus should fail
   somewhere. If it verifies, the rule is written in one place; add a
   second statement.

Mechanics:

- Run the misreading unfocused, or at least over every module that uses
  the spec function. The clause that catches it is often a lemma in
  another module, which a focused run of the changed module skips.
- Several mutants may share one run to save time, but attribute each
  error by the function it falls in, and confirm every mutant that
  seemed to pass, and every one credited with an error outside its own
  function, by a run of its own. A result that follows a failure in the
  same run can be wrong.
- Keep the mutants that Verus caught as a record of what the spec pins,
  and fix the spec for each one it did not.

Under release `release/0.2026.11.22.1ce6a59` a full gate run of a large
crate takes minutes, so mutate the module you are specifying with the
standalone binary on a small harness where you can, and leave the full
run for the misreadings.

## The second check outside the prover

Verification shows code meets the spec; it does not show the spec is
right. That needs a check that does not come from the spec's author:

- property and differential tests in the consuming crates, with expected
  values or a reference model written from the requirement, or the
  behaviour of an established library the code stands in for
  ([crate-design.md, Property tests](crate-design.md#property-tests-live-on-the-unverified-side));
- review of the top-level statements by a person, for the components
  whose failure would matter most.

Commit these checks. A randomized comparison run once and thrown away
guards no later change. A component whose second check does not exist
yet is verified against an unchecked spec; say so where its status is
recorded.

## Reviewing a specification

For each new or changed property:

- Is every rule stated a second time, in another form, outside the spec
  function the exec contract names? Where?
- Would an always-refusing or do-nothing implementation verify? Does
  every argument appear in the contract?
- Are success and refusal stated as "exactly when"?
- Was the spec written from the requirement, with its readings listed?
- Does a caller exist, and does the contract give the caller what it
  relies on?
- Which mutants were tried, and which survived?
- Where is the second check, and is it committed?
