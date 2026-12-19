# Check ledger

The record of every check that failed when its author expected it to
pass: a unit, view or end-to-end test, a property test, a fuzzer, a type
check or build, clippy, a lint script, or a CI job (D105 in
[architecture.md](architecture.md#decision-records)). Together with
[bug-ledger.md](bug-ledger.md) it says which checks catch what, so that
the choice of checks rests on evidence. Proof attempts are recorded in
[verification-ledger.md](verification-ledger.md) instead.

Write the entry in the commit that deals with the failure: the fix, the
test's repair, or the `TODO.md` item that leaves it open. Entries are
never deleted; a later finding about the same failure is a new entry
that links the earlier one.

## What counts

A failure counts when the code or the change was believed finished: a
push for CI's feedback, a landing, an on-demand run, a nightly, a fuzzer
or a mutation pass. A test written to fail first, and a run started to
reproduce a failure already recorded, do not count. Nothing compiles on
the owner's machine (D93), so every type error CI reports counts, a
typing slip included: slips say what the compiler catches, and they are
cheap to record.

## How to write an entry

Add a `###` section under *Entries*, newest last, titled
`YYYY-MM-DD, <check>, <verdict>`. The verdict is one of:

- `bug`: the check caught a real defect in kyubi's code. Add the bug to
  [bug-ledger.md](bug-ledger.md) and name its number.
- `upstream`: it caught a defect in a dependency or a tool.
- `slip`: it caught a mistake made while writing (a typo, a missing
  import, a wrong type) before anything ran.
- `wrong check`: the check was wrong, not the code.
- `flake`: it failed and passed again with nothing changed, cause known.
- `environment`: the runner, network or tool failed, not kyubi.
- `unknown`: the cause was not found. Leave a `TODO.md` item.

Then these fields, writing "none" rather than leaving one out:

- **Check**: its name, its kind (unit, view, end-to-end, property,
  fuzzer, type check, clippy, lint, Verus erasure, CI job), and where it
  ran (CI run and job ID, or the recipe).
- **Change under test**: the commit or branch, and what it changed.
- **What failed**: the message's gist. Synthetic test data may be
  quoted; nothing from a real account (AGENTS.md).
- **Cause**: what was wrong, or what is known of it.
- **Bug**: the bug ledger's number, or "none".
- **Follow-up**: the fixing commit, or the `TODO.md` item.
- **Model**: the model and harness that wrote the code that failed, when
  known.

## Entries

Backfilled on 2026-12-18 from failures that `TODO.md` recorded before
this ledger existed.

### 2026-12-12, `leak::direct_account_ignores_the_hostile_environment`, unknown

- **Check**: end-to-end test, `kyubi-e2e`; CI run 48982864250, Windows.
- **Change under test**: `ci/answers-d80`, documentation only.
- **What failed**: "0 of 1 logins completed ... login: the client could
  not be built", after 17.2 s. The rerun of the failed job passed.
- **Cause**: not known: a client build timing out against the mock
  server under load, or the hostile proxy variables reaching the build.
- **Bug**: none known.
- **Follow-up**: the `TODO.md` item "Find why
  `leak::direct_account_ignores_the_hostile_environment` failed once on
  Windows".
- **Model**: not recorded.

### 2026-12-12, `a_peer_user_asks_kyubi_to_verify_in_the_room_they_share`, upstream

- **Check**: end-to-end test (T1a), flaky in CI.
- **Change under test**: unrelated changes; the test failed at random.
- **What failed**: the peer's verification request never reached kyubi.
- **Cause**: matrix-sdk hands an in-room verification request to its
  verification machine only if it decrypts while its sync response is
  processed (Q247; matrix-org/matrix-rust-sdk#7490).
- **Bug**: B1.
- **Follow-up**: the `TODO.md` item "A verification request kyubi cannot
  decrypt when its sync brings ...".
- **Model**: not recorded.

### 2026-12-13, `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`, unknown

- **Check**: end-to-end GUI test; CI run 49177882196, `gui-windows`,
  first attempt; again in run 49207666917 on 2026-12-14.
- **Change under test**: changes that touch no space path.
- **What failed**: the step "vault removed from team" timed out; the
  last snapshot still lists the child. The reruns passed.
- **Cause**: not known: the remove failing, or the browser's reload
  reading a hierarchy from before it.
- **Bug**: none known.
- **Follow-up**: the `TODO.md` item on this test.
- **Model**: not recorded.

### 2026-12-18, clippy on `kyubi-core`, slip

- **Check**: clippy with warnings denied, the `clippy` job of
  `check.yml`, run 50398854366 (job 155495766853).
- **Change under test**: `1fc622c44` on `t3/log-viewer-panel`, the
  frozen spec of `kyubi-core::log_filter` (LV-1 to LV-16).
- **What failed**: `doc_markdown` on the words "ORed" and "ANDed" in the
  doc comment of `keeps`, and `len_zero` on the stub body
  `query.terms.len() == 0`.
- **Cause**: two words clippy reads as code, and a stub written without
  `is_empty`. The same words in a `spec fn`'s doc comment were not
  flagged, since the plain build erases spec functions.
- **Bug**: none.
- **Follow-up**: the next commit on the branch rewords the comments and
  makes the stub keep every record.
- **Model**: `claude-opus-5-5`, as the verus-specifier, Claude Code.

### 2026-12-18, type check and clippy on `kyubi-ui`, slip

- **Check**: type check and clippy with warnings denied, the `clippy`
  job of `check.yml`, run 50400471831, the first run to reach `kyubi-ui`
  on the branch.
- **Change under test**: `1794794f4` on `t3/log-viewer-panel`, the log
  viewer's panel (D106).
- **What failed**: E0599, `focus_handle` not found on `InputBaseState`
  and `new` not found on `&mut Context<Workspace>` in `log_view.rs`;
  `unused_qualifications` on `secret_clipboard::ClipboardError` in the
  view test, which `crate::clipboard` re-exports.
- **Cause**: the traits `gpui::Focusable` and `gpui::AppContext` were
  not imported, and the test named a type by a path it already had in
  scope.
- **Bug**: none.
- **Follow-up**: the next commit on the branch imports both traits and
  drops the qualification.
- **Model**: `claude-opus-5-5`, Claude Code.

### 2026-12-18, the log viewer's view tests, slip

- **Check**: three view tests, `kyubi-ui`'s
  `workspace::view_tests::log_view`, on demand: `on-ci.yml` run
  50404055935 (Linux).
- **Change under test**: `1e15f1645` on `t3/log-viewer-panel`.
- **What failed**: `a_range_of_two_records_copies_as_two_outline_lines`
  and `the_focused_panels_account_and_the_keys_filter_the_log` found an
  empty query after `log::SetLevel` and `log::FilterFocusedAccount`;
  `an_ignored_term_is_named` found no malformed term.
- **Cause**: the run was started while `kyubi_core::log_filter` held the
  frozen spec's stubs (D71), whose `with_level` gives an empty text,
  `with_account` none and `parse` no term; the tests go through them.
  The other 45 tests in the run passed.
- **Bug**: none.
- **Follow-up**: they pass once the `verus-prover` writes the bodies;
  run again then, before landing. They passed against the proved core in
  `on-ci.yml` run 50420472811.
- **Model**: `claude-opus-5-5`, Claude Code.

### 2026-12-18, clippy on the log viewer's `kyubi-ui` code, slip

- **Check**: clippy with warnings denied, the `clippy` job of
  `check.yml`, runs 50405628931 and 50408502689.
- **Change under test**: `1e15f1645` and `78d292274` on
  `t3/log-viewer-panel`, the log viewer's second check and its answer to
  the shell review, as built on `3e24d048a` and `656eaca0b`.
- **What failed**: twenty pedantic lints in `log_view.rs`, `labels.rs`,
  `log_filter_tests.rs` and `view_tests/log_view.rs`: `map_unwrap_or`,
  `format_push_string`, `trivially_copy_pass_by_ref`,
  `redundant_closure_for_method_calls`, `unused_self`,
  `single_match_else`, `items_after_test_module`, `type_complexity`,
  `doc_markdown`, string slicing and `assert!` on `is_empty`.
- **Cause**: the code was written without a local clippy run (D93) and
  pushed before the first run on `kyubi-ui` had been read in full; the
  earlier type errors hid these lints.
- **Bug**: none.
- **Follow-up**: `fc3928fba` fixes each site. Its fix of
  `format_push_string` used `let _ = write!(..)`, which run 50419087449
  on `892c48807` refused as `let_underscore_must_use` at three sites;
  the commit after it pushes each part of the row's label instead.
- **Model**: `claude-opus-5-5`, Claude Code.

### 2026-12-19, type check of the log viewer query's proofs, slip

- **Check**: the Verus build of `kyubi-core` (type check of the proof
  code), on demand: `on-ci.yml` runs 50414201424 and 50415069863
  (Linux), each
  `cargo verus focus -p kyubi-core -- --verify-only-module log_filter --expand-errors`.
- **Change under test**: scratch commits on `ci/log-filter-proof`, built
  on `fc3928fba` of `t3/log-viewer-panel`: the bodies and proofs of
  `kyubi-core::log_filter`.
- **What failed**: first, E0308 twice, `nat` given where `int` was
  wanted (`t.len() + 1` to `Seq::subrange`, `ws.len() + 1` to
  `spec_query_of`); then, once those were fixed, "triggers cannot
  contain array literals" in the `ensures` of the private lemma
  `lemma_keeps_two`, a quantifier over `seq![a, b]`.
- **Cause**: proof code written without a local build (D93): a `nat` sum
  not cast, and a quantifier whose trigger term held a sequence literal.
- **Bug**: none.
- **Follow-up**: the commit that records the proof (its entry in
  verification-ledger.md, 2026-12-19) casts the sums and passes the
  query to `lemma_keeps_two` as an argument.
- **Model**: `claude-opus-5-5`, as the verus-prover, Claude Code.

### 2026-12-19, clippy on the log viewer query's proof, slip

- **Check**: clippy with warnings denied, the `clippy` job of
  `check.yml`, run 50418322922; the erasure stage of check-verus run
  50418322835 failed on the same unused `q`.
- **Change under test**: `795f75898` on `t3/log-viewer-panel`, the
  bodies and proofs of `kyubi-core::log_filter`.
- **What failed**: 28 sites in `log_filter.rs`: `byte_char_slices` on 22
  arrays of byte literals (`[b'l', b'e', b'v', b'e', b'l']` and the
  like), `semicolon_if_nothing_returned` on 5 `proof` blocks that end a
  unit branch, and `unused_variables` on the ghost argument `q` of
  `group_holds`, read only by its contract and invariants.
- **Cause**: the exec code was written without a local clippy run (D93),
  and the module lacked the two `#![expect]`s other verified modules
  carry for these Verus idioms.
- **Bug**: none.
- **Follow-up**: the next commit on the branch adds the two
  `#![expect]`s of `attachment/keep.rs` and `ids.rs`, with their
  reasons, and names the argument `_q`.
- **Model**: `claude-opus-5-5`, as the verus-prover, Claude Code.
