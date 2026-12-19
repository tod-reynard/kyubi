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

### 2026-12-18, CI's `plan` job on a landing, environment

- **Check**: CI job `plan` of `ci.yml`; run 50389731304, job
  155464154096, on `ci/landing`.
- **Change under test**: 167e2ecd4, documentation only (milestones.md
  and the documents' status lines).
- **What failed**: the checkout step: "unable to access ... Connection
  timed out after 300043 milliseconds", then "could not fetch ... from
  promisor remote". No kyubi code ran.
- **Cause**: the runner could not reach GitHub during the checkout.
- **Bug**: none.
- **Follow-up**: landed again once, unchanged but for this entry
  (AGENTS.md, Committing).
- **Model**: Claude Opus 5.5 in Claude Code wrote the change; the
  failure is not in it.

### 2026-12-18, `just deny` in `clippy (ubuntu-26.04)`, environment

- **Check**: CI job, `clippy (ubuntu-26.04)` of `ci.yml` on the landing
  commit `ci/landing`; run 50390905354, job 155468485627.
- **Change under test**: the landing of "Line up the room tree's avatars
  with a chevron column on every row" (Q345), which changes the
  navigator's drawing, a view test, `TODO.md` and the design
  specification.
- **What failed**: `cargo deny --log-level error check` could not fetch
  the RustSec advisory database: the clone of
  `github.com/RustSec/advisory-db` timed out after 300 s.
- **Cause**: the runner could not reach GitHub for the advisory
  database; nothing the change touches.
- **Bug**: none.
- **Follow-up**: landed again unchanged, as AGENTS.md allows once for a
  failure the change cannot reach.
- **Model**: Claude Opus 5.5 in Claude Code (the change); the failure is
  not in code.

### 2026-12-18, `check.yml` clippy stage and an `on-ci.yml` test run, slip

- **Check**: type check under clippy, `check.yml` run 50390437342, and
  the build of `on-ci.yml` run 50390462566 (nextest over `kyubi-ui`,
  `kyubi-automation`, `kyubi-automation-proto`, `kyubi-ctl` and
  `kyubi-matrix`), both on Linux.
- **Change under test**: branch `t3/timeline-hover-composer-tabs-polish`
  at 96b2923c9: a timeline's `selection_shown` in its snapshot, carried
  into `kyubi-ctl view`.
- **What failed**: E0425, "cannot find value `selection_shown` in this
  scope", three times in `crates/kyubi-ctl/src/view.rs`.
- **Cause**: a `sed` meant for the timeline's arm matched the same
  `.attr_opt("selected", …)` line in three other panels' arms.
- **Bug**: none.
- **Follow-up**: the commit after 96b2923c9 on that branch.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-18, clippy `map_unwrap_or` in `chrome.rs`, slip

- **Check**: clippy (pedantic), `check.yml` run 50392306136, Linux.
- **Change under test**: branch `t3/timeline-hover-composer-tabs-polish`
  at its fix of `kyubi-ctl view`: the room avatars on tabs.
- **What failed**: "called `map(_).unwrap_or_default()` on an `Option`
  value" in `Workspace::tab_avatars`.
- **Cause**: written as `map` then `unwrap_or_default` where the crate
  writes `map_or_default`.
- **Bug**: none.
- **Follow-up**: the next commit on that branch.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-18, `golden_tests::a_timeline_panel_is_pinned`, wrong check

- **Check**: insta snapshot test, `on-ci.yml` run 50392314769, Linux.
- **Change under test**: the same branch: `selection_shown` added to a
  timeline's snapshot, its pinned value written by hand, since nothing
  compiles on the development machine (D93).
- **What failed**: the snapshot held `selection_shown: false`; the test
  drew `true`.
- **Cause**: the hand-written value guessed that the test window had not
  drawn since the room opened; it had, with the keys on the timeline's
  own handle.
- **Bug**: none.
- **Follow-up**: the next commit on that branch pins `true`.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-18, `timeline_look::tabs_lead_with_their_room_s_avatar`, wrong check

- **Check**: view test, `on-ci.yml` run 50392314769, Linux.
- **Change under test**: the same branch: the room avatars on tabs.
- **What failed**: "panel 2's tab has its room's avatar".
- **Cause**: the test opened both rooms from the first timeline, whose
  opens land in a new group beside it, so each room stood alone in its
  group and no tab bar was drawn. It now opens them from the navigator
  and checks they share a group.
- **Bug**: none.
- **Follow-up**: the next commit on that branch.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-18, the digit chords' view test, wrong check

- **Check**: the view test
  `the_digit_chords_choose_a_space_a_room_a_tab_and_a_group`
  (`kyubi-ui`, `workspace/view_tests/navigator.rs`), in an on-demand run
  on the branch of the `kyubi` preset's digit chords (D104); run
  50401815185, at 71f863df1.
- **Change under test**: the digit chords and `secondary-p`, with the
  frozen spec of `kyubi_core::navigator::nth_room` (NV-6, NV-7) whose
  body is still the stub that answers `None`.
- **What failed**: after `alt-2` the navigator kept focus where the room
  "reviews" was to open. The 19 other tests of the run passed, the
  keymap, drift and no-navigator tests among them.
- **Cause**: the run, not the test, was wrong: it asked for an open the
  stub cannot give, before the verus-prover had written `nth_room`'s
  body. The test is right as written.
- **Bug**: none.
- **Follow-up**: run again once the proof is on the branch.
- **Model**: Claude Opus 5.5 in Claude Code started the run.

### 2026-12-18, `drag_tests::a_panel_moves_by_key`, wrong check

- **Check**: the test `workspace::drag_tests::a_panel_moves_by_key`
  (`kyubi-ui`), in `test (ubuntu-26.04)` of `ci.yml` on the landing
  commit `ci/landing`; run 50409645953, job 155536318911.
- **Change under test**: the `kyubi` preset's digit chords (D104, D105),
  which moved "focus group n" from `secondary-1..9` to
  `secondary-shift-1..9` in that preset.
- **What failed**: after `secondary-1` the focused group was still the
  second one: the test runs the `kyubi` preset and pressed the old
  chord, which now shows a space tab.
- **Cause**: the test was older than the decision and named the old
  chord. The change's own runs had filtered the tests to the keymap, the
  navigator and the drift test, so the whole `kyubi-ui` suite first ran
  at landing.
- **Bug**: none.
- **Follow-up**: the test presses `secondary-shift-1` and
  `secondary-shift-2`; the whole `kyubi-ui` suite ran before landing
  again.

### 2026-12-18, `cargo nextest` build of `kyubi-ui`, slip

- **Check**: the compiler, in two on-demand test runs of the hashed
  palette's change on `ci/hashed-palette`: run 50403329990 at a816969b0,
  and run 50404584891 at 17e05e888 (and the pushes' `ci` and
  `a11y-linux` runs of the same commits).
- **Change under test**: one hashed palette for people, rooms and spaces
  (D106), which gave the space rail's avatar a debug selector and added
  the view test `fallback_avatars_take_the_hashed_colour_of_their_seed`.
- **What failed**: first E0596 in `render_space_rail`
  (`workspace/navigator_view.rs`): the selector named the space by
  `timeline_context`, which takes `&mut self`, inside a function that
  holds `&self`. Then, with that fixed, E0596 and E0501 in the view
  test: a closure that called `timeline_context` borrowed the workspace
  mutably while another read its tokens.
- **Cause**: two slips over one fact: `timeline_context` interns, so it
  takes `&mut self`.
- **Bug**: none.
- **Follow-up**: the rail's selector names the space by its place in the
  strip (`navigator-{p}-space-{at}`); the test takes the two keys before
  it reads the tokens.
- **Model**: Claude Opus 5.5 in Claude Code.

### 2026-12-18, clippy on `kyubi-core`, slip

- **Check**: `cargo clippy --workspace --all-targets` with warnings
  denied, clippy; CI run 50395897111, job `clippy-root`, on the push of
  the frozen spec of sync restarts.
- **Change under test**: commit 507ae431a on
  `t3/fix-sync-restart-after-error`, the frozen spec of
  `kyubi-core::sync_restart` (component 45) and AS-5 and AS-16.
- **What failed**: `trivially_copy_pass_by_ref` on
  `Restarts::failures(&self)`: a 4-byte `Copy` type passed by reference.
- **Cause**: the brief's signature took `&self`, and the specifier kept
  it; the pedantic lint fires on a public method too.
- **Bug**: none.
- **Follow-up**: the same frozen spec, amended before its audit:
  `failures` takes `self`.
- **Model**: `claude-opus-5-5`, as the verus-specifier, in Claude Code.

### 2026-12-18, clippy on `kyubi-matrix`'s tests, slip

- **Check**: `cargo clippy --workspace --all-targets` with warnings
  denied, clippy; CI run 50405540931 (`check.yml`) on the push of the
  shell of sync restarts.
- **Change under test**: commit f6f0e70be on
  `t3/fix-sync-restart-after-error`, the actor's restart of an account's
  sync (D107, bug B2) and its tests.
- **What failed**: two lints in `kyubi-matrix`'s
  `tests/sync_restart.rs`: `clippy::panic` in two helpers that read a
  restart plan, and `clippy::disallowed_methods` on
  `tokio::net::TcpStream::connect` ("no sockets outside kyubi-net (D6)")
  in a hand-written loopback link that cut the account's network.
- **Cause**: the test was written without a local clippy run (D93), and
  the link opened a socket in a crate where only `kyubi-net` may.
- **Bug**: none.
- **Follow-up**: the helpers return an `Option` read with `expect`; the
  network tests moved to `kyubi-e2e`'s `tests/outage.rs`, on the harness
  relay of `kyubi-e2e-peer`, whose one socket is already a sanctioned
  site, given a switch that cuts the network (`Relay::cut`).
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-18, `kyubi-matrix`'s account-state tests before the proof, slip

- **Check**: `cargo nextest run --workspace --locked --no-fail-fast`
  filtered to the `outage`, `sync_restart`, `account_state` and
  `account_edges` modules, nextest; CI run 50408233790 (`on-ci.yml`,
  Linux).
- **Change under test**: commit c997b506a on
  `t3/fix-sync-restart-after-error`, the outage tests on the harness
  relay, over the frozen spec of sync restarts.
- **What failed**: the tests of AS-5, AS-16 and the restart rules, among
  them `account_edges::as15_only_the_user_starts_an_account` and
  `account_state::as16_a_response_brings_sync_back`.
- **Cause**: the run was started while `kyubi-core::sync_restart` and
  `after_sync_response` still had the frozen spec's stub bodies; the
  tests were right and the bodies were not yet written.
- **Bug**: none.
- **Follow-up**: the same filter passed, 38 of 38, on run 50412290682
  after the proof (6f908238b).
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-18, clippy on `kyubi-core`'s log filter spec, slip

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
  viewer's panel (D108).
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

### 2026-12-18, the first Kani harnesses, wrong check

- **Check**: Kani bounded model checks (`#[kani::proof]` harnesses); CI
  runs 50394524216 (`kani.yml`, all harnesses in one job, cancelled
  after 48 minutes), then temporary per-harness trials on
  `t3/kani-bounded-model-checking`: 50403085880 (40 minutes a job),
  50413457337, 50418075626, 50419978863 and 50422170661 (30 minutes a
  job), until 50423750258 passed.
- **Change under test**: e2651136b, the first harnesses in
  `kyubi-media`, `kyubi-net` and `kyubi-settings`, and each rework after
  it.
- **What failed**: no harness reported a failed property. The first
  harness, the avatar `fit` over every `u32`, ran 47 minutes without an
  answer. In the trials, harnesses ran out their time, or lost their
  runner ("The operation was canceled", "The runner has received a
  shutdown signal") two to five minutes in, while solving.
- **Cause**: harnesses too costly for Kani, not defects in the code: the
  size properties of `fit` are a 64-bit product over a symbolic quotient
  (unsolved for sides up to 4096 with CaDiCaL and Kissat); the walks
  over a file of symbolic length push to a `Vec` in nested loops and
  never finished symbolic execution; the settings harnesses unrolled the
  recursive drop glue of the settings `Value` to the unwind bound, and
  the i64 round trip `plain_back`'s list and map arms; the JPEG and GIF
  harnesses reached `strip`, whose WebP arm clones img-parts' recursive
  RIFF chunks, and the frame harness `Bytes` reference counting; with
  those gone, copying the kept parts, and a GIF unwind of 19 where five
  iterations were possible, still ran the runners out of memory
  (*inferred* from the shutdown with the solver running); the
  condition-set round trip over heap strings grew to 521,225 steps
  before its runner shut down.
- **Bug**: none.
- **Follow-up**: 0ab7a4b88 (fixed lengths, `ManuallyDrop`, smaller
  bounds for `fit`, an exhaustive test for the condition sets),
  7f9594657 (the frame spans over a plain slice, each conversion
  direction alone), f25cba43a (the listings without the copy), fc9bdcb98
  and b3ef22fb6 (GIF lengths and a tight unwind); the criteria and the
  costs are recorded in
  [testing-and-automation.md §9](testing-and-automation.md#9-bounded-model-checking-with-kani)
  and the rust skill's Kani section.
- **Model**: Claude Opus 5.5 in Claude Code wrote the harnesses.

### 2026-12-19, clippy and the build of `kyubi-platform`'s wake watch, slip

- **Check**: clippy with warnings denied, CI run 50425898254 (`check`,
  Linux); the builds of `on-ci.yml` runs 50425917366 (Linux) and
  50425913062 (Windows), nextest filtered to `kyubi-platform`, the wake
  and log-event tests of `kyubi-matrix` and `kyubi-e2e`'s `outage`.
- **Change under test**: commit b58a69e07 on
  `t3/wake-sync-on-resume-network`, the platform's wake hooks (D111).
- **What failed**: five warnings in `kyubi-platform`'s `wake.rs` and
  `wake/linux.rs`: a field `inner` never read, an unused `self` in the
  two `reports_*` methods, a binding to an underscored name with no
  effect, and an unnecessary qualification. No test ran.
- **Cause**: the watch kept its registrations in a field read only by
  its drop, and answered what it reports from `cfg!` rather than from
  itself; written without a compiler on the machine (D93).
- **Bug**: none.
- **Follow-up**: the next commit of the branch keeps the registrations
  in an underscored field, stores what is reported, and drops the Linux
  module (bug B11).
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, clippy of `kyubi-platform`'s wake watch off Windows, slip

- **Check**: clippy with warnings denied, CI runs 50428460924 (`check`,
  Linux) and 50428482839 (`ci-macos`, its clippy job).
- **Change under test**: commit 02047fe54 on
  `t3/wake-sync-on-resume-network`, the answer to the shell review of
  the wake hooks (D111).
- **What failed**: `clippy::unnecessary_wraps` on `wake.rs`'s `watch`:
  off Windows it always returns `Ok`.
- **Cause**: dropping the Linux module left every platform but Windows
  with a body that cannot fail, behind a signature that must return
  Windows's error.
- **Bug**: none.
- **Follow-up**: the next commit expects the lint off Windows, with its
  reason.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, clippy of `kyubi-platform`'s wake tests off Windows, slip

- **Check**: clippy with warnings denied, the landing's CI run on
  `ci/landing` for ce0c61caf (job 155618293821, Linux).
- **Change under test**: the branch `t3/wake-sync-on-resume-network`
  merged with `origin/master` c3c767e18, the platform's wake hooks
  (D111).
- **What failed**: `clippy::drop_non_drop` on `drop(watch)` in
  `wake.rs`'s test `the_watch_registers_and_ends`: off Windows the watch
  holds nothing with a `Drop`.
- **Cause**: the same commit's `unnecessary_wraps` failure (the entry
  above) stopped the earlier clippy run before it reached the crate's
  tests, so this one was first seen at the landing.
- **Bug**: none.
- **Follow-up**: the next commit lets the watch end at the end of its
  scope.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, the build of `kyubi-matrix` after a merge of the log events, slip

- **Check**: the build in the landing's CI run 50435746606 (job
  `a11y-linux`, the first to compile `kyubi-matrix`) for 1830258e2.
- **Change under test**: the branch `t3/wake-sync-on-resume-network`
  merged with `origin/master` c3c767e18, which had added the layout log
  events beside this branch's wake events.
- **What failed**: E0062, the fields `name`, `level` and `fields`
  specified more than once in `log_events.rs`'s `EVENTS`.
- **Cause**: the conflict resolution kept both sides' entries but cut
  the boundary between them, so the last layout entry and the first wake
  entry became one struct; `just lint` does not compile.
- **Bug**: none.
- **Follow-up**: the next commit restores the entry's close and opens
  the next.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, clippy of the wake tests at the landing and on Windows, slip

- **Check**: clippy with warnings denied: the landing's CI run for
  cd91b8482 (job 155621799434, Linux), then `just clippy` on `on-ci.yml`
  run 50436805371 (Windows); the same on Linux, run 50436801921, passed.
- **Change under test**: the branch `t3/wake-sync-on-resume-network`,
  the platform's wake hooks (D111).
- **What failed**: on Linux, `clippy::unwrap_in_result` on the `expect`
  in the test fake's `command` in `kyubi-matrix`'s `account/wake.rs`; on
  Windows, an unfulfilled `#[expect(clippy::panic)]` on
  `wake/windows.rs`'s test of a panicking sink, since clippy does not
  apply that lint inside tests here.
- **Cause**: the tests had never been through clippy: the on-ci runs
  before ran nextest only, and each earlier clippy failure stopped the
  build first.
- **Bug**: none.
- **Follow-up**: commit f8619c83b reads the fake's record through a
  poisoned lock; the next commit drops the expectation.

### 2026-12-18, focused Verus run under `on-ci.yml`, wrong check

- **Check**: CI job, `on-ci.yml` run 50407340412, Linux, with
  `setup=verus`, running
  `cargo verus focus -p kyubi-core -- --verify-module layout::in_place --verify-module layout::profile --expand-errors`.
- **Change under test**: the proof of LT-57 (`open_in_place`,
  `open_in_place_within`), pushed as a probe commit to `ci/lt57-proof`.
- **What failed**: Verus reported "62 verified, 0 errors", then cargo
  stopped: "`kyubi-core` (lib) generated 1907 warnings", "warnings are
  denied by `build.warnings` configuration", exit code 101.
- **Cause**: `on-ci.yml` sets `CARGO_BUILD_WARNINGS=deny`, and under
  Verus `missing_docs` fires on the methods `verus!` adds to public
  enums (Q56). `just verus` sets warnings to warn for that reason; a
  hand-written focus command has to as well.
- **Bug**: none.
- **Follow-up**: the gate ran through `just verify` in run 50409413045.
- **Model**: `claude-opus-5-5`, as the verus-prover, in Claude Code.

### 2026-12-18, clippy `if_not_else` on `kyubi-core`, slip

- **Check**: clippy,
  `cargo clippy -p kyubi-core --all-targets --all-features --locked`
  with warnings denied; `on-ci.yml` run 50409413045, Linux.
- **Change under test**: the proof of LT-57, probe commit on
  `ci/lt57-proof`: the body of `Arena::open_in_place_op`.
- **What failed**: `clippy::if_not_else` (pedantic) on
  `if !start { .. } else { .. }` in `layout/in_place.rs`, whose `else`
  branch held only a proof block.
- **Cause**: a branch written for the proof, without thinking of the
  erased build, where it is an empty `else`.
- **Bug**: none.
- **Follow-up**: the proof moved after the branch under `if start`, and
  the `else` went; clippy passed in run 50412262280, in the proof's
  commit.
- **Model**: `claude-opus-5-5`, as the verus-prover, in Claude Code.

### 2026-12-18, clippy on `kyubi-ui`, slip

- **Check**: clippy with warnings denied, in `check.yml` run 50405646219
  on commit `5c8adc050` (and again in run 50413849421 on the proof's
  commit above it), Linux.
- **Change under test**: the new-tab panel's shell (D104 to D112),
  `crates/kyubi-ui/src/workspace.rs` and `workspace/new_tab.rs`.
- **What failed**: E0599 and E0609 in `workspace.rs`: no method
  `open_new_tab`, `new_tab_facts` or `settle_new_tabs`, and no field
  `new_tabs`, on `Workspace`.
- **Cause**: the commit held only part of the `workspace.rs` edits: the
  calls into `new_tab.rs`, but not `mod new_tab;`, the `new_tabs` field
  and its default, nor the arms that make a new-tab panel's kind, model
  and body, nor the reconcile call in `render`. Whether they were never
  written or a stale copy of the file was written over them while other
  sessions formatted the tree was not established; the commit was not
  compared with the edits made before it.
- **Bug**: none; the code had not run.
- **Follow-up**: the missing lines were written again in the next
  commit; before a commit, the diff of each file is now to be read
  against what the change needs, not only its line count.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, type check of `kyubi-ui`, slip

- **Check**: clippy in `check.yml` run 50415870296 and the build of
  `on-ci.yml` run 50415888505 (the shell's tests), Linux, on commit
  `94835372e`.
- **Change under test**: the new-tab panel's body,
  `crates/kyubi-ui/src/workspace/new_tab.rs`.
- **What failed**: E0061 twice: `flex_grow()` takes an `f32` in
  `gpui-pre` 0.3.14 (`styled.rs`).
- **Cause**: the zero-argument form was written from memory, not from
  the pinned source or the crate's own uses (`flex_1()`).
- **Bug**: none; the code had not run.
- **Follow-up**: both are `flex_1()`, as elsewhere in `kyubi-ui`.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, clippy on `kyubi-ui`, slip

- **Check**: clippy (pedantic, warnings denied), `check.yml` run
  50417045878, Linux, on commit `a7dccb33c`.
- **Change under test**: the new-tab panel's shell (D104 to D112).
- **What failed**: six warnings: `match_same_arms` in
  `ViewKind::empty_state` (the new `NewTab` arm repeated the navigator's
  `&[]`), four `map_unwrap_or` (`map(..).unwrap_or_default()`) and one
  `single_match_else` in `workspace/new_tab.rs`.
- **Cause**: idioms the crate's lint set rejects, written without
  checking it.
- **Bug**: none.
- **Follow-up**: merged arms, `map_or_default`, and a `let .. else`.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, view test `a_split_opens_a_new_tab_whose_room_may_be_a_second_view`, wrong check

- **Check**: `kyubi-ui` view test, `on-ci.yml` run 50417055682
  (`cargo nextest`, kyubi-ui and the automation crates), Linux: 416 of
  417 passed.
- **Change under test**: the split keys opening a new-tab panel (D105).
- **What failed**: the test's first step asserted that the fixture's
  focused panel is the start panel, to split it; it is the navigator in
  the left dock (`left: View(Navigator)`, `right: View(Start)`).
- **Cause**: the test assumed the fixture's focus without reading
  `joined`; the sidebar's split is refused anyway (SB-3).
- **Bug**: none: the code under test was not reached.
- **Follow-up**: the step went; the test splits a room's timeline, as
  its name says.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, view test `a_second_panel_on_a_room_keeps_the_first_one_s_place`, wrong check

- **Check**: `kyubi-ui` view test, `on-ci.yml` run 50420276786, Linux,
  on the merge of `origin/master` into the new-tab branch (`81e70efd4`):
  429 of 430 passed.
- **Change under test**: D105, the split keys opening a new-tab panel,
  merged with master's new test of a second panel's list.
- **What failed**: "a second panel on the room", `left: 1`, `right: 2`:
  the test made its second panel with `tab_group::SplitRight`, which no
  longer copies the room.
- **Cause**: two changes met in the merge: the test was written against
  the split before D105.
- **Bug**: none.
- **Follow-up**: the test chooses the room in the split's new tab
  (`palette::Confirm`), the way D105 and D112 make a second view.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, the landing's `a11y-linux` build, slip

- **Check**: the landing CI of `just land` (D93), job `at-spi-smoke` of
  `a11y-linux`, run 50427321061, on the landing commit `21567d8c8`.
- **Change under test**: the new-tab panel, after a merge of
  `origin/master` that renumbered its decision (then D108, now D112;
  `28d8393a4`).
- **What failed**: E0599, no method `open_in_place` on `Layout`, from
  `open_in_place_within` in `layout/profile.rs`.
- **Cause**: the renumbering script compared each changed file with
  master's copy, read with `git show origin/master:<path>`; for the
  three files master does not have (`layout/in_place.rs`,
  `workspace/new_tab.rs`, `view_tests/new_tab.rs`) that copy was empty,
  and an awk program keyed on `NR == FNR` then took the file itself for
  the list to compare with and printed nothing, so the merge committed
  them empty. The branch was pushed and landed without waiting for its
  own check run.
- **Bug**: none landed; the landing refused the commit.
- **Follow-up**: the three files were written again from the commit
  before the merge, renumbered; the branch's check run is read before
  landing again.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, Verus rlimit on `lemma_dp7_a_tab_lands_before_the_one_it_was_dropped_on`, flaky check

- **Check**: Verus on `kyubi-core`, `check-verus` run 50436422314,
  Linux, on the new-tab branch after its merge of `origin/master` at
  `c3c767e18` (the restored window, D110): 4661 verified, 1 error.
- **Change under test**: LT-57 and `open_in_place` (D112), merged with
  master's restored-window loaders; both verified apart, the branch in
  run 50433438096 and master in its landing CI run 50433050444.
- **What failed**: "function body check: resource limit (rlimit)
  exceeded" on DP-7's lemma in `layout/drop.rs`, a proof neither change
  touched.
- **Cause**: the solver's context, not the lemma: the merge changed what
  else the module's queries carry, the instability the companion records
  for `lemma_ce9_a_later_reaction_moves_nothing`.
- **Bug**: none.
- **Follow-up**: the lemma runs in a solver of its own
  (`#[verifier::spinoff_prover]`, rule 5 of the proof rules), with no
  change to its statement or body and no raised rlimit.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-15, clippy of `kyubi-ui`'s macOS secret copy, slip

Backfilled on 2026-12-19 (issue 2).

- **Check**: clippy with warnings denied, the nightly `ci-macos` run
  49465727213 on master at `05ec373b1`, its `lint` job; the nightly of
  2026-12-14 failed the same way (issue 2).
- **Change under test**: commit `30ada7e81`, which marks secret copies
  on macOS (A7); `secret_clipboard/macos.rs` compiles only there.
- **What failed**: two `clippy::doc_markdown` warnings, "item in
  documentation is missing backticks", on the word "AppKit" in
  `secret_clipboard/macos.rs`.
- **Cause**: a doc comment written without a compiler for the module's
  OS; Linux and Windows CI never compile it, so only the nightly saw it.
- **Bug**: none.
- **Follow-up**: `ec329d04a` added the backticks. Runs 49713442139,
  49970706840, 49813449601 and 49801558589 then got no macOS runner, and
  50220595804 was cancelled for want of one, so no run showed the fix
  until 50439735656 passed its clippy job.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, `the_start_panel_names_the_presets_own_keys` on macOS, bug

- **Check**: the view test
  `kyubi-ui::workspace::preset_tests::the_start_panel_names_the_presets_own_keys`,
  the nightly `ci-macos` run 50439735656 on master at `9a1f9d2b0`, its
  `test` job; also run 50428482839 on `t3/wake-sync-on-resume-network`.
- **Change under test**: master; the test came with `b4ba5856e` (the
  kyubi keymap), the first commit under it that a macOS run tested.
- **What failed**:
  `leads.contains(&("ctrl-h j k l", "move between panels"))` was false.
- **Cause**: `a11y::shortcut` spelled a binding through GPUI's
  `Keystroke::display`, which on macOS writes `ctrl-h` as `^H`, so the
  start panel named `^H J K L`; `key_text` lower-cased only a letter
  after a dash (bug B16).
- **Bug**: B16.
- **Follow-up**: the commit of this entry spells bindings with
  `KeybindingKeystroke::unparse`, as the automation endpoint does.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-16, fuzz target `settings_toml`, upstream

- **Check**: the fuzzer `settings_toml`, the nightly `fuzz` run
  49709356962 (job 153125788123) on master at `190593611`.
- **Change under test**: master; the target and toml_edit 0.25.21 had
  been in it unchanged for days.
- **What failed**: a panic in toml_edit 0.25.21,
  `src/parser/document.rs:201`, "setting a key should set a suffix", on
  a 487-byte synthetic input (`crash-410811e6…`, now the seed
  `toml-edit-1273-crash-2026-12-16`, rebuilt from the run's log).
- **Cause**: toml_edit's table-header parser expected a key that
  toml_parser's recursion guard had dropped, after an inline table's
  dotted key ran up to the limit with no `=` to reset the count; the
  guard reported an error, but the parser panicked before it was read
  (bug B17).
- **Bug**: B17.
- **Follow-up**: recorded as a `TODO.md` item the same day, which named
  the commit as `b8a11795`, a later one. Fixed upstream in toml_edit
  0.25.22
  ([toml-rs/toml#1274](https://github.com/toml-rs/toml/pull/1274), for
  the owner's report
  [toml-rs/toml#1273](https://github.com/toml-rs/toml/issues/1273)),
  which kyubi pinned on 2026-12-19 (`a7bde0f6a`).
- **Model**: none; upstream code.

### 2026-12-19, fuzz target `settings_toml`, upstream

- **Check**: the fuzzer `settings_toml`, the nightly `fuzz` run
  50436711571 (job 155622977281) on master at `c3c767e18`.
- **Change under test**: master, still on toml_edit 0.25.21; the fix of
  the entry above was released on 2026-12-17 and not yet pinned.
- **What failed**: the same panic at `src/parser/document.rs:198`,
  "setting a key should set a prefix", on a 1,754-byte synthetic input
  (`crash-97a2c7e4…`, now the seed `toml-edit-1273-crash-2026-12-19`,
  rebuilt from the run's log; the run uploads no artifacts).
- **Cause**: as above (bug B17).
- **Bug**: B17.
- **Follow-up**: toml_edit 0.25.22 pinned (`a7bde0f6a`); the two crash
  inputs and the 80- and 81-part inputs are seeds, and
  `kyubi-settings`'s `tests/it/toml.rs` asserts that the parser itself
  refuses each. D113 turns any later parser panic into a syntax error.
- **Model**: none; upstream code.

### 2026-12-19, clippy on `kyubi-settings`, slip

- **Check**: clippy with warnings denied, `check` run 50467107128 (job
  155719615929) on `t3/fix-toml-parser-panic`.
- **Change under test**: `89750e812`, which guards the settings readers'
  parser libraries (D113).
- **What failed**: three `clippy::doc_markdown` warnings, "item in
  documentation is missing backticks", on the crate names `toml_edit`
  and `toml_parser` in the doc comment of `jsonc::guarded`.
- **Cause**: crate names with an underscore written as prose; nothing
  compiles on the owner's machine (D93), so CI was the first to see it.
- **Bug**: none.
- **Follow-up**: the next commit on the branch puts them, and the same
  names in the new tests' doc comments, in backticks.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, `outage::a_wake_brings_an_offline_account_back_before_its_delay`, flake

- **Check**: the end-to-end test
  `kyubi-e2e::it outage::a_wake_brings_an_offline_account_back_before_its_delay`,
  mock tier, the landing's `e2e` job 155730060870 (`ci` run 50470402889)
  on `6410c04b1`, the landing commit of `t3/fix-toml-parser-panic` on
  master `eda4d4165`.
- **Change under test**: toml_edit 0.25.22 and D113's guard on the
  settings readers, which this test does not reach: it drives a
  `kyubi-matrix` account actor through a mock relay and reads no
  settings file.
- **What failed**: "no Syncing within 20s: []" at `outage.rs:135`: after
  the relay came back and the actor got `Command::Wake`, it published no
  state within 20 s. 29 of the tier's 30 tests passed.
- **Cause**: inferred, not shown: the order D111 leaves open (the
  shell-reviewer's F3), where a failure of an attempt the cut left in
  flight, reported after the wake, replaces the wake's 50 ms delay with
  the test's 120 s one.
- **Bug**: none new; the open limit of B2's remainder.
- **Follow-up**: landed again unchanged but for this entry, as AGENTS.md
  allows once for a test the change cannot reach; the race stays in
  `TODO.md`, "The platform's wake hooks beyond Windows".
- **Model**: not known for the test (D107, D111).

### 2026-12-19, clippy and the test build of the workspace walk, slip

- **Check**: clippy with warnings denied, `check` run 50480220170 on
  `t3/workspace-random-walk-test`; and the same branch's test build,
  `on-ci` run 50480233960 (`cargo nextest`, `package(kyubi-ui)`, which
  sets `CARGO_BUILD_WARNINGS=deny`), which stopped before any test ran.
- **Change under test**: `8df9b2fc6`, the first draft of the workspace
  walk (`workspace/walk_tests.rs`) and its paint checks (`paint.rs`).
- **What failed**: seven warnings: `unused_qualifications` on
  `super::Workspace::resolved_log_filter`; `let_underscore_drop` on
  `let _ = redraw(cx)`; `clippy::items_after_test_module` in
  `log_view.rs`, `receipts.rs` and `threads.rs`, where the new
  `#[cfg(test)]` `panel_keys` impls went after each file's `mod tests`;
  `clippy::missing_fields_in_debug` on the walk's `Debug` impl; and
  `clippy::manual_is_multiple_of` on `case % 2 == 0`.
- **Cause**: lints the draft was not written against; nothing compiles
  on the owner's machine (D93), so CI was the first to see them.
- **Bug**: none.
- **Follow-up**: the next commit on the branch clears all seven.
- **Model**: `claude-opus-5-5`, in Claude Code.
