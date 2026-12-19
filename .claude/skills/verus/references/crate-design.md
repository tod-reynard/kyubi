# Designing verified crates

How to lay out a Verus-verified crate and the unverified code around it
so the unverified side cannot undermine the proofs: module shape, the
trusted module, the public API, capability tokens, tests, verified
kernels inside unverified crates, sans-IO steps, and recording proof
attempts. Facts about Verus are from upstream at release
`release/0.2026.11.22.1ce6a59` (commit `1ce6a59bd727`, as of
2026-11-29). The layout rules are recommendations: a project's own
design docs override them.

## Contents

- [Verified core, unverified shell](#verified-core-unverified-shell)
- [Module shape: spec next to exec](#module-shape-spec-next-to-exec)
- [The trusted module](#the-trusted-module)
- [Precondition-free public API](#precondition-free-public-api)
- [Capability tokens](#capability-tokens)
- [Property tests live on the unverified side](#property-tests-live-on-the-unverified-side)
- [Verified kernels in unverified crates](#verified-kernels-in-unverified-crates)
- [Sans-IO step functions](#sans-io-step-functions)
- [Recording proof attempts](#recording-proof-attempts)

## Verified core, unverified shell

A common and effective shape is one or more small verified crates (the
core) used by ordinary Rust crates (the shell).

- Keep a core crate pure: synchronous, deterministic, no I/O, no async,
  no UI, network or serialization libraries, and `vstd` as its only
  dependency. Randomness arrives as a seed argument, and time is passed
  in rather than read.
- Make the core the default home for logic. A new decision gets a module
  there, with its properties written down, rather than a helper in the
  shell crate that needed it.
- Keep in the shell only what the core cannot hold: I/O, async
  orchestration, library and OS calls, rendering, parsing and
  serializing, and conversion at the boundary. If the project lists
  further exceptions, those are the only others.
- A crate in a separate Cargo workspace needs
  `--manifest-path <dir>/Cargo.toml` on every `cargo verus` command.

## Module shape: spec next to exec

A recommended order for each component module:

1. **The spec model.** `spec fn`s over `Seq`, `Map`, `Set`, `int` and
   `nat` that define what the component means. Each carries a doc
   comment stating the requirement in prose and naming its property, by
   ID if the project numbers them. Make a public spec function `closed`
   when callers need only lemmas about it, and `open` when other modules
   or the shell's specs must unfold it.
2. **The exec types** with private fields, a `View` impl mapping each to
   its spec model, and a `#[verifier::type_invariant]` for
   well-formedness ([syntax.md, View](syntax.md#view-and-the--operator)
   and [Type invariants](syntax.md#type-invariants)).
3. **The exec functions**, each `ensures` stated against the spec model
   through `@`. A public exec function whose `ensures` is missing or
   trivially true is a defect.
4. **The property lemmas**, named for the property they carry (for
   example `lemma_<property-id>_<what_it_states>`), and private helper
   lemmas. A property lemma that matters states the rule in terms other
   than the spec function it is about: in values, cases or a relation. A
   lemma that only unfolds the definition holds for any definition
   ([spec-quality.md](spec-quality.md#state-each-rule-twice-in-another-form)).

Keep each component's list of properties, and of what is not proved,
next to the design. A new property goes into that list in the same
change as its lemma.

A type invariant cannot be broken temporarily. For a structure that
needs multi-step edits (for example a flat arena with generational IDs
rather than a `Box` tree), operate on an inner field with its own
private pre- and postconditions, and re-establish the outer invariant on
return ([reference-type-invariants.md][type-inv]).

`vstd` ships `exec_spec_verified!`, which generates exec code and
equivalence proofs from spec definitions in a supported fragment
([exec_spec.md][exec-spec]). It relies on unverified exec translations
of some `vstd` functions, and its sibling `exec_spec_unverified!` marks
generated code `external_body`. Evaluate both before adopting them, and
record the decision in the project's design.

## The trusted module

- Give each verified crate exactly one trusted module, conventionally
  `src/trusted.rs`, declared at the crate root as
  `#[verus::trusted] mod trusted;` ([tcb.md][tcb]).
- Every `assume_specification`, `external_body`,
  `external_type_specification`, `axiom fn` and `assume` in the crate
  lives there and nowhere else. `--no-cheating` rejects them elsewhere.
- In a pure core its expected content is nothing. In a crate with a
  verified kernel over library types it holds the trusted specifications
  of the library calls the kernel makes
  ([below](#verified-kernels-in-unverified-crates)) and nothing else.
- Each item carries a comment naming the upstream API it describes, why
  `vstd` does not cover it, and the test that exercises it. It needs a
  human review, and the commit that adds it says so.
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
  exempts them.

## Precondition-free public API

A `requires` on a public function is an assumption about an unverified
caller that nothing checks
([calling-verified-from-unverified.md][safe-api-guide]). For a crate
whose public API unverified code calls:

- Public exec functions have no `requires`. Private functions may.

- Input from disk, libraries or the network enters through a checked
  constructor that returns `Result` and is proved to return `Ok` exactly
  when the input is well formed.

- Arithmetic on outside values uses `checked_*` and returns an error or
  `None` rather than requiring bounds
  ([syntax.md, Overflow-free exec arithmetic](syntax.md#overflow-free-exec-arithmetic)).

- Structured state is a type with crate-private fields and a type
  invariant, so the shell cannot build an ill-formed value.

- Errors are enumerated `Result` variants that the shell maps to its own
  messages. The core never panics on any input.

- The guide's `unsafe fn` wrapper pattern hands the obligation to the
  caller; prefer the rules above, and do not use it where the project
  forbids `unsafe`.

- `-V check-api-safety` (marked experimental upstream) enforces the
  first rule, but also refuses every call to a function with a
  `requires`, `vstd`'s standard-library specifications included
  ([cargo-and-ci.md](cargo-and-ci.md#what--v-check-api-safety-costs)),
  so a project may enforce the rules below with a source scan instead.
  Reading [`vir/src/safe_api.rs`][safe-api-rs] at the pinned commit, it
  also rejects:
  - any `impl Trait` return type;
  - `requires` on a provided method, or on an implementation of a public
    trait's method that has one;
  - on a public, safe trait, method declarations whose `ensures` would
    not hold for an arbitrary implementation, or that restrict unwinding
    (`no_unwind`) or opened invariants. Unverified code could implement
    such a trait.

  So keep traits in verified crates private, or give their methods no
  specs. The check does not look at type invariants or tokens, which
  rest on Rust privacy.

## Capability tokens

A permission the shell must hold before an effect (sending, sharing a
key, opening a connection) can be a value only the core can construct. A
token:

- is a `pub struct` with private fields, so code outside the crate
  cannot build or alter one;
- has no public constructor other than the verified decision function
  that issues it;
- does not implement or derive `Clone` or `Copy`;
- carries a `#[verifier::type_invariant]` recording the facts that held
  when it was issued, which Verus requires of every constructor
  ([reference-type-invariants.md][type-inv]).

The effect code in the shell accepts only the token. The core can make a
permission unforgeable; it cannot make the shell ask for one, so an
integration test on the shell side checks that the effect path takes the
token.

## Property tests live on the unverified side

A proof shows the code meets its spec; a property test checks that the
spec says what was intended. Put the tests in the consuming shell
crates, not in the verified crates, so those keep `vstd` as their only
dependency. Each test names the properties it exercises. When a test and
a proof disagree about intent, the spec is wrong: fix it, re-prove, and
keep the case as a fixed test.

A test is a check on the spec only if it does not come from the spec:

- Take expected values from the requirement's prose and worked examples,
  or from a reference model or an established library written apart from
  the spec. A test that calls the spec's logic for its expected values,
  or was written by reading the spec function, repeats its mistakes.
- For a function over a few enums and booleans, test every input, and
  build the input list through a `match` with no wildcard so that a new
  variant breaks the test until it is covered.
- For a parser or encoder that stands in for an existing library,
  compare the two on random and corpus input, and record each
  disagreement with the side the specification text takes.
- Commit every such check. A randomized comparison run once during proof
  work and thrown away guards no later change.

A component whose tests do not exist yet is verified against a spec
nothing has checked; record that where its status is kept
([spec-quality.md](spec-quality.md#the-second-check-outside-the-prover)).

A capability token's effect path needs its own test: that the effect
cannot run without the token, and that it acts on what the token names
(the account, room or destination) rather than on a value passed beside
it. A parameter taken as `_permit` and never read passes the type check
and checks nothing.

Where the proofs stop, in the unverified shell around them, a bounded
model checker can still cover the arithmetic, indexing, numeric
conversions and small hand-written parsers that convert inputs for the
core: the rust skill's
[Kani section](../../rust/references/testing.md#bounded-model-checking-with-kani)
says when to choose it over a property test or a fuzzer. A Kani harness
is a bounded check, not a proof, and never a reason to keep a decision
out of the verified core.

## Verified kernels in unverified crates

Verification need not stop at the core. A verified kernel (sometimes
called an island) is a synchronous piece of an otherwise unverified
crate whose inputs or outputs are library types.

- Where its logic splits into a conversion and a decision over plain
  data, the decision still goes to the core; the kernel is the rest.
- It is one module of its crate, inside `verus!{}`. The crate sets
  `[package.metadata.verus] verify = true` and pins `vstd` exactly as
  the core does. Items outside `verus!{}` are treated as external
  automatically, so the rest of the crate builds as ordinary Rust.
- Library types the kernel reads get
  `#[verifier::external_type_specification]` (or `external_body`), and
  library functions it calls get `assume_specification`, all in the
  crate's trusted module. Each trusted item is the weakest specification
  the proof needs; names the upstream crate, the locked version and the
  path, and cites the source lines with the date read; names the
  property test that checks it against the real library; is reviewed by
  a person; and is re-read on every bump of that dependency.
- List each trusted item wherever the project lists its assumptions, so
  every result states what it rests on.
- Public functions follow the same rules as the core: no `requires`,
  invariants in types, capability tokens, and whatever enforces the
  first rule in the core (`-V check-api-safety` or a source scan).
- Write the kernel's properties down before its code lands.
- If a kernel will not verify, the project decides what happens. A
  common rule: unlike a core function, it is not deleted and does not
  block the shell; it stays as ordinary tested code, and the attempt is
  recorded with what stopped it.
- Verifying a crate that depends on large libraries (UI toolkits, async
  runtimes, protocol SDKs) may be slow or may fail on unsupported code
  in the graph; measure it before relying on it in CI.

## Sans-IO step functions

Async code keeps every `.await`, task, timeout and I/O call. The logic
between two awaits is a synchronous step function: the input that just
arrived and the current state go in, the next state and the actions to
perform come out. A step that decides over plain data is a core
function; one that converts or works on library types is a candidate
verified kernel; the rest is shell code tested without a network. A
protocol handshake's `feed(bytes) -> (state, actions)` is the typical
example. A decision written inside an `async fn` is a review finding.

## Recording proof attempts

Projects that measure how far verification reaches keep a ledger or
proof log with one entry for every attempt at a component or kernel:
verified, partly verified, not verified or abandoned. If the project
keeps one, it owns the format. The agent that did the work writes the
entry in the same commit as the work; entries are never deleted, and a
later attempt is a new entry that links the earlier one. Useful fields,
with "none" rather than a gap:

- component and properties (attempted, proved, not proved);
- kind (core, or kernel and its crate);
- versions (Verus release, `vstd` pin, toolchain);
- size (exec and proof lines and their ratio; Verus's `line_count` tool
  sorts lines into trusted, spec, proof and exec
  ([line_count README][line-count]));
- effort (sessions, wall-clock time, attempts, final verification time);
- human help: every skeleton, invariant or lemma a person wrote or
  corrected, and what each was;
- unsupported features met, and the workaround or the stop;
- trusted assumptions added;
- spec review: who reviewed the spec against what, and whether a person
  did;
- second checks: the tests or differential comparisons that check the
  spec, committed or not yet written;
- mutants: which misreadings and slips were seeded, and which Verus
  rejected;
- bugs a failed proof exposed in exec code: what, and the input it
  failed on (this is the datum that shows what the proofs caught; a
  failed run that only needed a hint is effort, not a bug);
- failed runs, itemised with their cause, not only counted;
- upgrade breakage (dated lines appended later);
- what was left unverified, and why;
- notes.

Record failures as plainly as successes. The figures are results, not
gates: a high ratio, a long time or many skeletons is reported, and does
not stop the work.

[exec-spec]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/exec_spec.md
[tcb]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/tcb.md
[safe-api-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/calling-verified-from-unverified.md
[type-inv]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/reference-type-invariants.md
[safe-api-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vir/src/safe_api.rs
[line-count]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/tools/line_count/README.md
