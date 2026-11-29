# Verification ledger

The record of Kyubi's experiment in verifying a practical application
with AI-written Verus proofs (R8, D18 in
[architecture.md](architecture.md#decision-records)). Every attempt to
verify a component or a verified island gets an entry here. That
includes attempts that failed and attempts that were abandoned. Write
the entry in the same commit as the work it describes.

[verification.md](verification.md) says *what* is to be proved. This
file says *what happened*. The aggregate of these entries is the
experiment's result. Entries are never deleted. A later attempt at the
same component is a new entry that links the earlier one.

## How to write an entry

Add a `###` section under *Entries*, newest last, titled
`YYYY-MM-DD, <component>, <outcome>`. The outcome is one of `verified`,
`partly verified`, `not verified` or `abandoned`. Then fill in these
fields, writing "none" rather than leaving one out:

- **Component and properties**: the component's section in
  verification.md, and the property IDs attempted, proved and not
  proved.
- **Kind**: core (in `kyubi-core` or `kyubi-socks`) or island (in which
  shell crate).
- **Versions**: the Verus release, `vstd` pin and Rust toolchain.
- **Model and effort**: the model ID and effort level that did the work
  (for example `claude-fable-5-2`, `xhigh`), the harness (Claude Code,
  Codex, ...), and any switch to another model during the task, such as
  a cyber-flag rerun or a fallback to another provider. If several
  models worked on the component, give one line per attempt. Without
  this field, entries cannot be compared across models, and the
  experiment cannot say which model reached how far.
- **Size**: exec lines and proof lines (spec, proof functions,
  invariants and hints together), and their ratio. Count with the same
  method every time and name it.
- **Effort**: agent sessions and wall-clock time, attempts until the
  proof first went through, and verification time of the final version.
- **Human help**: skeletons, invariants or lemmas a person wrote or
  corrected, and what each was.
- **Unsupported features met**: each Verus limitation hit, and the
  workaround (restructured code, a trusted assumption) or the stop.
- **Trusted assumptions added**: every `assume_specification`,
  `external_body`, `external_type_specification` or axiom, with what it
  assumes about which library function. Only islands may add them for
  library calls, and the user reviews them.
- **Spec review**: who reviewed the specification against
  verification.md, and what the review changed. A proof of a wrong spec
  proves nothing, so this field matters more than the proof time.
- **Upgrade breakage**: on later Verus upgrades, what broke and what it
  took to fix. Append these as dated lines to the original entry.
- **Left unverified**: what remains ordinary tested code and why, by
  exception class from verification.md.
- **Notes**: anything a later reader of the experiment should know.

## Entries

No entries yet. The first planned entry is the workspace layout
(TODO.md, *Verified core*).

Milestone M0 (2026-11-29) attempted no component, so it adds no entry.
It ran the gate (`--no-cheating`, `-V check-api-safety`) on the empty
`kyubi-core` and `kyubi-socks`, and on a temporary probe module in
`kyubi-core` that tested derives and lints inside `verus!` (4 verified,
not committed). The model was `claude-opus-5-5` in Claude Code, and the
verus-prover subagent was not used, since there was no proof to write.
The toolchain facts it found are the answers to Q13, Q51, Q55 and Q56 in
[open-questions.md](open-questions.md#settled-by-a-test-or-prototype).
