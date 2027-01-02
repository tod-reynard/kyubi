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

### 2026-12-27, `items::a_damaged_file_is_refused_or_read_in_one_way`, code

- **Check**: property test in `kyubi-player`, over five million damaged
  files instead of the seven thousand it reads in CI.
- **Change under test**: the file that FFmpeg gets of a HEIC or AVIF
  picture is written anew (D856).
- **What failed**: one new file read differently from the file it was
  made from.
- **Cause**: an item whose bytes would begin at the file's end had none,
  and the length 0 that was written for it stands for every byte that
  follows.
- **Bug**: none on `master`; such an item is refused now.
- **Follow-up**: `an_item_without_bytes_is_refused`.
- **Model**: `claude-opus-5-6`.

### 2026-12-27, `cargo check` of the fuzz targets, code

- **Check**: type check of `fuzz/`, in a cloud container.
- **Change under test**: videos that are sent clean, and HEIC and AVIF
  pictures (D855, D856).
- **What failed**: the target `attachment` still gave
  `kyubi_media::Settings` a network policy, which D855 took away.
- **Cause**: `fuzz/` is a workspace of its own, which a check of the
  root one doesn't build.
- **Bug**: none; it never landed.
- **Follow-up**: none.
- **Model**: `claude-opus-5-6`.

### 2026-12-18, CI's `plan` job on a landing, environment

- **Check**: CI job `plan` of `ci.yml`; run 50389731304, job
  155464154096, on `ci/landing`.
- **Change under test**: 9c3c63be3, documentation only (milestones.md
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
  at 805096c7b: a timeline's `selection_shown` in its snapshot, carried
  into `kyubi-ctl view`.
- **What failed**: E0425, "cannot find value `selection_shown` in this
  scope", three times in `crates/kyubi-ctl/src/view.rs`.
- **Cause**: a `sed` meant for the timeline's arm matched the same
  `.attr_opt("selected", …)` line in three other panels' arms.
- **Bug**: none.
- **Follow-up**: the commit after 805096c7b on that branch.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-27, `a_member_shares_history_with_somebody_who_joined_through_the_space`, wrong check

- **Check**: the end-to-end test on the local homeserver.
- **Change under test**: that sharing reads who every account of Kyubi
  is, those of closed profiles too, and shares nothing where one can't
  be read (B1242).
- **What failed**: the question never came; the answer was that the
  accounts could not be read.
- **Cause**: the test starts an account without the account manager and
  did not say who Kyubi's accounts are. The tests with a mocked
  homeserver say it.
- **Bug**: none in what ships, which refused as it must.
- **Follow-up**: the test says it. The end-to-end tests are run again
  after the answers to a review, not only before it.
- **Model**: Claude Opus 5.6.

### 2026-12-26, `check.yml` clippy on the sharing of older messages, slip

- **Check**: clippy; run 52015846892 on b60d8bd87, a branch.
- **Change under test**: sharing an encrypted room's older messages with
  somebody already in it (D1100 to D1103).
- **What failed**: `ok_expect` and `assert_is_empty` in a test,
  `obfuscated_if_else` in the question's label.
- **Cause**: clippy last ran before the answers to the review were
  written.
- **Bug**: none; how code is written.
- **Follow-up**: none.
- **Model**: Claude Opus 5.6.

### 2026-12-26, `no_key_moves_between_own_accounts`, wrong check

- **Check**: unit test of `kyubi-matrix` against its mock server, in a
  run of the whole workspace; alone it passed.
- **Change under test**: sharing an encrypted room's older messages
  (D1100 to D1103), with the answer to B1248.
- **What failed**: taking an offer of the user's own other account ended
  with "gone", where the test expected "own account".
- **Cause**: the account looks at its offers again once the sharer's
  devices are read. Where that comes before the user's yes, it has
  already put the offer away. Both are right, and no key moves.
- **Bug**: none.
- **Follow-up**: the test takes either answer, in this entry's commit.
- **Model**: Claude Opus 5.6.

### 2026-12-27, `context_menu_tests::a_member_has_a_menu`, slip

- **Check**: view test of `kyubi-ui`, in a run of all of them.
- **Change under test**: sharing an encrypted room's older messages
  (D1100 to D1103).
- **What failed**: the member's menu has one entry more than the test
  lists.
- **Cause**: the entry is new, and only the tests that name the change
  were run after it was added.
- **Bug**: none.
- **Follow-up**: the test names the entry, in this entry's commit.
- **Model**: Claude Opus 5.6.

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
  50401815185, at 9dd218fc6.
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
  palette's change on `ci/hashed-palette`: run 50403329990 at 65a8b3298,
  and run 50404584891 at 82a2d4c0f (and the pushes' `ci` and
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
- **Change under test**: commit 5d72a7811 on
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
- **Change under test**: commit f325f689d on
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
- **Change under test**: commit 650bb8483 on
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
  after the proof (e13846b1c).
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-18, clippy on `kyubi-core`'s log filter spec, slip

- **Check**: clippy with warnings denied, the `clippy` job of
  `check.yml`, run 50398854366 (job 155495766853).
- **Change under test**: `10cb2c636` on `t3/log-viewer-panel`, the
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
- **Change under test**: `79543f2df` on `t3/log-viewer-panel`, the log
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
- **Change under test**: `33894b867` on `t3/log-viewer-panel`.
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
- **Change under test**: `33894b867` and `0afbd3356` on
  `t3/log-viewer-panel`, the log viewer's second check and its answer to
  the shell review, as built on `271fa26c2` and `84a15d0b1`.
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
- **Follow-up**: `ca3193c52` fixes each site. Its fix of
  `format_push_string` used `let _ = write!(..)`, which run 50419087449
  on `fde741fd9` refused as `let_underscore_must_use` at three sites;
  the commit after it pushes each part of the row's label instead.
- **Model**: `claude-opus-5-5`, Claude Code.

### 2026-12-19, type check of the log viewer query's proofs, slip

- **Check**: the Verus build of `kyubi-core` (type check of the proof
  code), on demand: `on-ci.yml` runs 50414201424 and 50415069863
  (Linux), each
  `cargo verus focus -p kyubi-core -- --verify-only-module log_filter --expand-errors`.
- **Change under test**: scratch commits on `ci/log-filter-proof`, built
  on `ca3193c52` of `t3/log-viewer-panel`: the bodies and proofs of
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
- **Change under test**: `42b658c5e` on `t3/log-viewer-panel`, the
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
- **Change under test**: 16aa96368, the first harnesses in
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
- **Follow-up**: 76de49da4 (fixed lengths, `ManuallyDrop`, smaller
  bounds for `fit`, an exhaustive test for the condition sets),
  782d4f575 (the frame spans over a plain slice, each conversion
  direction alone), 4e9bcd637 (the listings without the copy), 64cdb0e25
  and d7cc844c0 (GIF lengths and a tight unwind); the criteria and the
  costs are recorded in
  [testing-and-automation.md §9](testing-and-automation.md#9-bounded-model-checking-with-kani)
  and the rust skill's Kani section.
- **Model**: Claude Opus 5.5 in Claude Code wrote the harnesses.

### 2026-12-19, clippy and the build of `kyubi-platform`'s wake watch, slip

- **Check**: clippy with warnings denied, CI run 50425898254 (`check`,
  Linux); the builds of `on-ci.yml` runs 50425917366 (Linux) and
  50425913062 (Windows), nextest filtered to `kyubi-platform`, the wake
  and log-event tests of `kyubi-matrix` and `kyubi-e2e`'s `outage`.
- **Change under test**: commit 56ec82c22 on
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
- **Change under test**: commit 5b4cd8c04 on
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
  `ci/landing` for 14d5fd703 (job 155618293821, Linux).
- **Change under test**: the branch `t3/wake-sync-on-resume-network`
  merged with `origin/master` 119279b80, the platform's wake hooks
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
  `a11y-linux`, the first to compile `kyubi-matrix`) for 4e7aa39ad.
- **Change under test**: the branch `t3/wake-sync-on-resume-network`
  merged with `origin/master` 119279b80, which had added the layout log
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
  bd513ab3c (job 155621799434, Linux), then `just clippy` on `on-ci.yml`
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
- **Follow-up**: commit 2a7c5340b reads the fake's record through a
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
  on commit `d2db74ee0` (and again in run 50413849421 on the proof's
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
  `c82411543`.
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
  50417045878, Linux, on commit `df6c6202e`.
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
  on the merge of `origin/master` into the new-tab branch (`a7071eb80`):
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
  `a11y-linux`, run 50427321061, on the landing commit `813e63a02`.
- **Change under test**: the new-tab panel, after a merge of
  `origin/master` that renumbered its decision (then D108, now D112;
  `364b397b9`).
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
  `119279b80` (the restored window, D110): 4661 verified, 1 error.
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
  49465727213 on master at `6fa9cd1e4`, its `lint` job; the nightly of
  2026-12-14 failed the same way (issue 2).
- **Change under test**: commit `12d776016`, which marks secret copies
  on macOS (A7); `secret_clipboard/macos.rs` compiles only there.
- **What failed**: two `clippy::doc_markdown` warnings, "item in
  documentation is missing backticks", on the word "AppKit" in
  `secret_clipboard/macos.rs`.
- **Cause**: a doc comment written without a compiler for the module's
  OS; Linux and Windows CI never compile it, so only the nightly saw it.
- **Bug**: none.
- **Follow-up**: `1d7a1841c` added the backticks. Runs 49713442139,
  49970706840, 49813449601 and 49801558589 then got no macOS runner, and
  50220595804 was cancelled for want of one, so no run showed the fix
  until 50439735656 passed its clippy job.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, `the_start_panel_names_the_presets_own_keys` on macOS, bug

- **Check**: the view test
  `kyubi-ui::workspace::preset_tests::the_start_panel_names_the_presets_own_keys`,
  the nightly `ci-macos` run 50439735656 on master at `e8b5dbb38`, its
  `test` job; also run 50428482839 on `t3/wake-sync-on-resume-network`.
- **Change under test**: master; the test came with `ab54be151` (the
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
  49709356962 (job 153125788123) on master at `6720f32c9`.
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
  the commit as `62a688f1`, a later one. Fixed upstream in toml_edit
  0.25.22
  ([toml-rs/toml#1274](https://github.com/toml-rs/toml/pull/1274), for
  the owner's report
  [toml-rs/toml#1273](https://github.com/toml-rs/toml/issues/1273)),
  which kyubi pinned on 2026-12-19 (`66d7be1bd`).
- **Model**: none; upstream code.

### 2026-12-19, fuzz target `settings_toml`, upstream

- **Check**: the fuzzer `settings_toml`, the nightly `fuzz` run
  50436711571 (job 155622977281) on master at `119279b80`.
- **Change under test**: master, still on toml_edit 0.25.21; the fix of
  the entry above was released on 2026-12-17 and not yet pinned.
- **What failed**: the same panic at `src/parser/document.rs:198`,
  "setting a key should set a prefix", on a 1,754-byte synthetic input
  (`crash-97a2c7e4…`, now the seed `toml-edit-1273-crash-2026-12-19`,
  rebuilt from the run's log; the run uploads no artifacts).
- **Cause**: as above (bug B17).
- **Bug**: B17.
- **Follow-up**: toml_edit 0.25.22 pinned (`66d7be1bd`); the two crash
  inputs and the 80- and 81-part inputs are seeds, and
  `kyubi-settings`'s `tests/it/toml.rs` asserts that the parser itself
  refuses each. D113 turns any later parser panic into a syntax error.
- **Model**: none; upstream code.

### 2026-12-19, clippy on `kyubi-settings`, slip

- **Check**: clippy with warnings denied, `check` run 50467107128 (job
  155719615929) on `t3/fix-toml-parser-panic`.
- **Change under test**: `44eeaa653`, which guards the settings readers'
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
  on `ff72fd8cf`, the landing commit of `t3/fix-toml-parser-panic` on
  master `35e602d4c`.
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

### 2026-12-19, clippy `needless_range_loop` on `timeline::first_registration`, slip

- **Check**: clippy, `check.yml`'s clippy job 155660868536 (run
  50448453917), on Linux.
- **Change under test**: `bc8b742af` on
  `t3/verified-core-spec-audit-fixes`: the timeline filter's `claim_set`
  and `rebuild_due` bodies and the proofs of EF-1 to EF-3.
- **What failed**: "the loop variable `j` is only used to index `table`"
  on `for j in it: 0..at` (`clippy::needless_range_loop`).
- **Cause**: the new `for` loop over a range (D75) read `table[j]` and
  nothing else of `j`; clippy's suggestion, `table.iter().take(at)`,
  would need vstd's prophetic `Take` specification in the proof. The
  same run's lint job 155660868136 failed on verusfmt's layout of six
  hunks of `timeline.rs`, kept by hand: the prover leaves formatting to
  the coordinator.
- **Bug**: none.
- **Follow-up**: `4deb43a4b`, a private `registers_at(table, j, ..)`
  that takes the index, and verusfmt's diff applied.
- **Model**: `claude-opus-5-5`, Claude Code (verus-prover subagent).

### 2026-12-19, `just lint` and clippy on the log redactor's proof, slip

- **Check**: lint (verusfmt `--check`) and clippy, `check.yml` on push;
  runs 50448941997 (`d4fc24f68`), 50449659973 (`9c6c6a6ef`) and
  50450047604 (`dcccbb93d`, which holds them).
- **Change under test**: the proof of the log redactor's LR-10 to LR-12
  (`redact/pattern.rs`, `redact/scan.rs`).
- **What failed**: verusfmt found both files not formatted; clippy
  warned `many_single_char_names` in `longest_auth` and
  `semicolon_if_nothing_returned` on a `proof { }` block in `grow`
  (warnings denied).
- **Cause**: the prover may not run the formatter in the shared tree and
  kept verusfmt's layout by hand, missing several spots; and single-
  letter names and an `if`/`else` holding a proof block in exec code.
- **Bug**: none.
- **Follow-up**: `ff18336cf` (verusfmt `--check` clean on the four
  redact files; push check 50450821692 shows no redact finding).
- **Model**: `claude-opus-5-5`, Claude Code subagent (verus-prover).

### 2026-12-19, on-ci focus run of the log redactor, wrong check

- **Check**: Verus focus run of `redact::pattern`, `redact::scan` and
  `redact::residue`, `on-ci.yml` run 50448947670.
- **Change under test**: `d4fc24f68`, the redactor's first proof.
- **What failed**: Verus reported 141 verified, 0 errors, and the job
  exited 101: cargo denied the warnings of other, unfinished modules.
- **Cause**: the command did not set `CARGO_BUILD_WARNINGS=warn`.
- **Bug**: none.
- **Follow-up**: later runs set it (50449661572).
- **Model**: `claude-opus-5-5`, Claude Code subagent (verus-prover).

### 2026-12-19, on-ci timing run of the earlier redactor body, wrong check

- **Check**: a timing run, `on-ci.yml` run 50449957914.
- **Change under test**: none; a release timing of `find` at
  `d4fc24f68`.
- **What failed**: `git checkout d4fc24f68` exited 128: the commit was
  not in the runner's shallow clone.
- **Cause**: the command did not deepen the clone first.
- **Bug**: none.
- **Follow-up**: run 50450169533 with `git fetch --deepen=40` first.
- **Model**: `claude-opus-5-5`, Claude Code subagent (verus-prover).

### 2026-12-19, on-ci gate of the log redactor, wrong check

- **Check**: Verus gate (`--no-cheating`) and API scan, `on-ci.yml` run
  50450834156.
- **Change under test**: `ff18336cf`, the redactor's clippy and verusfmt
  fixes.
- **What failed**: the job printed "4720 verified, 48 errors" and exited
  101 before it counted the errors by file or ran the API scan.
- **Cause**: the command piped Verus into `tail`; under the runner's
  `pipefail` and `-e` the expected failure of other components' proofs
  ended the script.
- **Bug**: none.
- **Follow-up**: run 50451239845 with `set +e +o pipefail` and the log
  written to a file.
- **Model**: `claude-opus-5-5`, Claude Code subagent (verus-prover).

### 2026-12-19, clippy on the rich-text sanitizer's proof, slip

- **Check**:
  `cargo clippy --workspace --all-targets --all-features --locked`
  (stage `clippy-root`), clippy, check run 50451428623.
- **Change under test**: `22a88697f` on
  `t3/verified-core-spec-audit-fixes`, the rich-text sanitizer's proof
  bodies.
- **What failed**: `semicolon_if_nothing_returned` (pedantic) at
  `rich_text.rs` in `class_language`: a `proof { }` block that ended a
  loop body.
- **Cause**: a proof block written as the last statement of an exec loop
  body.
- **Bug**: none.
- **Follow-up**: `307d35b65` (the proof before the push it speaks of).
- **Model**: `claude-opus-5-5`, verus-prover, Claude Code.

### 2026-12-19, verusfmt check on the rich-text sanitizer's proof, slip

- **Check**: `fmt-check-changed` (verusfmt `--check`), lint, check run
  50451428623.
- **Change under test**: `22a88697f`, as above.
- **What failed**: `rich_text.rs` not in verusfmt's layout (long
  `forall`s and `seq!` literals on one line, a broken signature).
- **Cause**: layout kept by hand, the protocol leaving `cargo verus fmt`
  to the coordinator; the generated HS-2 example lines were long.
- **Bug**: none.
- **Follow-up**: `307d35b65`, verusfmt's diff from the run's log
  applied.
- **Model**: `claude-opus-5-5`, verus-prover, Claude Code.

### 2026-12-19, on-demand shell tests built with the `gui` setup, slip

- **Check**: the automation build of `on-ci.yml`'s `gui` setup (a type
  check under `build.warnings = deny`), on-demand run 50453466179,
  Linux.
- **Change under test**: the branch `t3/verified-core-spec-audit-fixes`,
  for shell tests against proved bodies, with `origin/master`'s
  `kyubi-core` swapped in by the run's command.
- **What failed**: the setup compiled the branch as pushed, before the
  run's command swapped in master's core, and the branch's frozen
  timeline-list stub held an unused import (`PAGE_THRESHOLD`,
  `kyubi-core/src/timeline_list/event_panel.rs` line 28) that the denied
  warnings refused; no test ran. The timeline filter's prover met the
  same failure in run 50448935946.
- **Cause**: the `gui` setup builds before the run's command runs, so a
  swap in the command comes too late; the import was the frozen stub's.
- **Bug**: none.
- **Follow-up**: rerun with `setup=build`.
- **Model**: `claude-opus-5-5`, Claude Code (the coordinating session).

### 2026-12-19, on-ci focus run of the account state, wrong check

- **Check**: on-demand CI job `on-ci (linux, verus)`, run 50456038309:
  `cargo verus focus -p kyubi-core -- --verify-only-module account_state --expand-errors`
  and three further commands.
- **Change under test**: `317208e76`, account state's `after_stop` body
  and the AS-11 run induction.
- **What failed**: after `verification results:: 21 verified, 0 errors`,
  "`kyubi-core` (lib) generated 2003 warnings ... warnings are denied by
  `build.warnings` configuration", exit 101; the following commands did
  not run (the job's shell is `bash -e`).
- **Cause**: the run's environment sets `CARGO_BUILD_WARNINGS=deny`, and
  the Verus driver reports lints (`unreachable_pub`, missing docs on
  ghost enums, unnecessary qualifications) across the crate that clippy
  does not; the command lacked the `export CARGO_BUILD_WARNINGS=warn`
  earlier proof runs on this branch use. None of the warnings is on a
  line the commit added.
- **Bug**: none.
- **Follow-up**: run 50456326686 with
  `export CARGO_BUILD_WARNINGS=warn`.
- **Model**: `claude-opus-5-5`, Claude Code subagent (verus-prover).

### 2026-12-19, on-ci focus run of the timeline list, wrong check

- **Check**: Verus focus runs of `timeline_list` and then
  `timeline_list::event_panel`, `on-ci.yml` run 50456869792.
- **Change under test**: `85056d2f9`, the proof of the timeline list's
  paging (TL-11, TL-19, TL-20).
- **What failed**: `timeline_list` gave 94 verified, 0 errors; the job
  then stopped with exit 101, "warnings are denied by `build.warnings`
  configuration" (2011 warnings of the Verus build across `kyubi-core`,
  `missing_docs` and `unreachable_pub` among them, none new), so the
  second module was not run.
- **Cause**: the command left `CARGO_BUILD_WARNINGS=deny`, which
  `on-ci.yml` sets, and chained the commands under `bash -e`; the other
  provers' runs of the day set it to `warn`.
- **Bug**: none.
- **Follow-up**: run 50457117432 with `export CARGO_BUILD_WARNINGS=warn`
  and `|| true` after each command.
- **Model**: `claude-opus-5-5`, Claude Code subagent (verus-prover).

### 2026-12-19, on-demand account-state shell tests that named no test target, wrong check

- **Check**: the account state's shell tests, on-demand run 50457177674.
- **Change under test**: `27271d39c`, `kyubi-matrix`'s
  `tests/account_state.rs` rewritten for AS-6 as amended, against the
  proved body.
- **What failed**: the command named test targets `account_state` and
  `account_edges`, which are modules of `kyubi-matrix`'s `it` test
  binary, not targets, so cargo ran no test and the run checked nothing.
- **Cause**: the command, not the code.
- **Bug**: none.
- **Follow-up**: run 50457439177,
  `cargo test -p kyubi-matrix --test it -- account_state:: account_edges::`:
  27 passed.
- **Model**: `claude-opus-5-5`, Claude Code (the coordinating session).

### 2026-12-19, `check.yml` lint (verusfmt) of the settings resolver's proof, slip

- **Check**: CI job, `check.yml`'s `lint` job (`just lint`, its
  `fmt-check-changed` recipe, `verusfmt --check`), push run 50458149290,
  job 155691306514.
- **Change under test**: `e9f85d90f` on
  `t3/verified-core-spec-audit-fixes`, the settings resolver's proof
  (S-3, S-5, S-11).
- **What failed**: "Input found not to be well formatted" for
  `crates/kyubi-core/src/settings/layer.rs`, `props.rs` and `value.rs`:
  a `||` chain of `matches!` calls, two `assert forall ... #[trigger]`
  line breaks, one `forall` in an `ensures`, four calls over 100 columns
  and one struct literal that fits on one line. The same run's `clippy`
  job failed on six warnings in `key_pool.rs`, another component's; none
  in `settings`.
- **Cause**: the prover wrote the layout by hand (the protocol of the
  parallel provers leaves `cargo verus fmt` to the coordinator) and did
  not run `verusfmt --check` before the push.
- **Bug**: none.
- **Follow-up**: `bd928018e` (layout as verusfmt gives it;
  `verusfmt --check` on the six files then gave nothing).
- **Model**: `claude-opus-5-5`, Claude Code subagent (verus-prover).

### 2026-12-19, `kyubi-settings`' schema snapshot built alone, wrong check

- **Check**: on-demand run 50458624670, `cargo test -p kyubi-settings`
  (the settings prover's run of the crate's tests).
- **Change under test**: the settings resolver's proof on
  `t3/verified-core-spec-audit-fixes`.
- **What failed**: `schema::the_generated_schemas_are_pinned`: the
  application schema came out with its keys in another order than the
  pinned snapshot.
- **Cause**: the crate built alone, not the change. Run 50460501342
  gives the same failure with master's `kyubi-settings` and `kyubi-core`
  checked out. That a feature of a shared dependency (the JSON map's key
  order) is turned on only by another workspace member is inferred, not
  traced; master's workspace CI pins the snapshot.
- **Bug**: none.
- **Follow-up**: keep `--workspace` and narrow by test filter; the
  landing's CI runs the test in the workspace.
- **Model**: `claude-opus-5-5`, Claude Code (the coordinating session).

### 2026-12-19, `cargo test -p kyubi-ui conflict` on CI, wrong check

- **Check**: the on-demand CI job (`on-ci.yml`, Linux, setup `build`),
  run 50459883387, building `kyubi-ui`'s tests after restoring master's
  versions of the shells that are mid-change on the branch.
- **Change under test**: `a915d7b94`, the rewritten
  `crates/kyubi-ui/src/conflict_tests.rs`.
- **What failed**: `kyubi-core` did not compile: E0533 in
  `crates/kyubi-core/src/fmt.rs` (`Self::Winner`, a unit pattern for
  what the branch's settings now make a struct variant). Run 50460883828
  then failed in `kyubi-ui`: E0061, `workspace.rs` calling
  `reconcile_focused()` without the `cx` that master's
  `workspace/focused.rs` takes.
- **Cause**: the CI command's restore list, not the test: master's
  `fmt.rs` lags the branch's settings, and `workspace.rs` was left at
  the branch's version beside master's `workspace/`. The run command now
  restores `workspace.rs` too and patches master's `fmt.rs` (CI only)
  for the settings role and the new `ProfileCut`.
- **Bug**: none.
- **Follow-up**: run 50461710421 built and ran the tests.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, `conflict_tests` exhaustive runs on CI, wrong check

- **Check**: `one_probe_gives_the_tables_rows`,
  `two_matches_give_the_tables_rows`,
  `longer_lists_and_two_full_probes_give_the_tables_rows` and
  `real_keymaps_give_what_typing_does`, unit (property-style exhaustive
  comparison with an oracle), CI run 50461710421.
- **Change under test**: `a915d7b94`.
- **What failed**: the oracle and the proved body disagreed on 47944 of
  123624, 18975 of 38176, 146452 of 218624 and 1212 of 40520 cases. The
  named situations, the two-probe KT-17 run and the kept tests passed.
- **Cause**: the oracle's, on rows the amendment did not touch and on
  probes no conversion gives: (1) it reported an override of a binding
  with the same action; (2) it made the text rows on the winning binding
  only, where the body makes them on every binding the sequence matches;
  (3) it let a place the keymap does not hold take part in an ambiguity;
  (4) the generator built probes the shell never gives (one binding
  matched twice, a place both complete and extending, the winner listed
  as its own longer binding), on which the body's answers follow from no
  design sentence.
- **Bug**: none.
- **Follow-up**: `d9a632364` (probes kept to the shell's invariants;
  readings (1) to (3) taken).
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, `kyubi-ui` paging view tests and `the_selection_follows_its_row_across_a_splice`, bug

- **Check**: view tests in `crates/kyubi-ui/src/workspace/view_tests/`
  (`paging::twelve_messages_that_fit_ask_after_their_first_layout`,
  `paging::a_focused_row_scrolled_off_screen_is_not_counted`,
  `the_selection_follows_its_row_across_a_splice`); on-ci run
  50460834827, job `linux`, with master's announcer and key pool
  restored in the run.
- **Change under test**: 513c8cd3f, the timeline list's rows on screen
  read from its latest layout (component 36, readings 38 to 44).
- **What failed**: two paging tests found no rows on screen ("the
  panel's list was laid out with its rows"); `j` from no selection over
  five messages selected row 5 where the test expected row 1, the oldest
  on screen.
- **Cause**: two. `Record::on_screen` answered "never laid out" before
  comparing revisions, so a list first laid out empty and then filled
  was not stale, and `j` moved at once with no screen (TL-18 then picks
  the newest row). And `timeline_batch` did not notify, so the tests'
  batches drew no frame; production's pump notifies after it.
- **Bug**: B49 (`j` before the first layout of a filled list).
- **Follow-up**: 6366dec00 (revision compared first; a changed batch
  notifies).
- **Model**: Claude Opus 5.5, Claude Code (delegated shell agent).

### 2026-12-19, clippy on `kyubi-ui` after the timeline's layout reading, slip

- **Check**: `cargo clippy --workspace --all-targets`, clippy, on-ci run
  50460834827, job `linux`.
- **Change under test**: 513c8cd3f.
- **What failed**: three warnings in new code:
  `redundant_closure_for_method_calls` (`|ws, cx| ws.laid_out(cx)`),
  `single_match_else` (the fan-out's seed match) and `dead_code`
  (`FocusedUi::screen_of`, a test accessor no test used).
- **Cause**: writing slips; nothing compiles locally.
- **Bug**: none.
- **Follow-up**: 6366dec00.
- **Model**: Claude Opus 5.5, Claude Code (delegated shell agent).

### 2026-12-19, `paging::a_second_taller_panel_with_six_messages_above_its_screen_asks_once`, wrong check

- **Check**: view test, on-ci runs 50460834827 and 50462000738, job
  `linux`.
- **Change under test**: 513c8cd3f and 6366dec00.
- **What failed**: "the zoomed panel shows more rows: 8 and 8"; the
  second run's diagnostics gave both lists 410 px before, under and
  after `ToggleZoom`.
- **Cause**: the test made the second panel taller with a zoom, and the
  shell draws no zoom: `render` walks the centre's tree whatever
  `zoomed` says (the open L2-6 render step in `TODO.md`). The
  two-account test also hid its panels behind a zoom and passed for
  another reason (the fan-out's gaps), so it did not test what it said.
- **Bug**: none new (the zoom is the open L2-6 item).
- **Follow-up**: 65ae7ea50: the taller test uses `Taller` and
  `Equalize`; the two-account test collapses both groups and restores
  them in one edit, and checks that the collapsed lists draw no row.
- **Model**: Claude Opus 5.5, Claude Code (delegated shell agent).

### 2026-12-19, on-ci run with master's key pool restored, environment

- **Check**: on-ci run 50463180828, job `linux` (`cargo clippy` and the
  view tests).
- **Change under test**: 65ae7ea50.
- **What failed**: `kyubi-matrix` did not build:
  `unresolved import kyubi_core::key_pool::OwnDecryption`.
- **Cause**: the run restored master's `key_pool.rs` as the brief's
  workaround said, but by then the branch's `kyubi-matrix` had been
  wired to the branch's key pool (aef47cc92), so the workaround itself
  broke the build. Not kyubi's code.
- **Bug**: none.
- **Follow-up**: the next run built the branch as it is (run
  50464099674).
- **Model**: none (CI command).

### 2026-12-19, `cargo clippy -p kyubi-core --all-targets` on the key pool's proof, slip

- **Check**: clippy (pedantic set of the workspace), CI run 50462201674
  (`on-ci.yml`, linux, `setup=verus`).
- **Change under test**: 9cc0ba13b on
  `t3/verified-core-spec-audit-fixes`, the proved bodies of the key-pool
  policy's own-answer stubs.
- **What failed**: `needless_range_loop`: "the loop variable `at` is
  only used to index `events`" (`seen_before`) and "the loop variable
  `i` is used to index `rows`" (`reread_targets`), each in the lib and
  the test build.
- **Cause**: the two loops were written as `for x in it: 0..len` with
  indexing, which D75 allows in Verus but clippy's pedantic set refuses.
- **Bug**: none.
- **Follow-up**: 5866d2038 writes both as `while` loops; clippy 0
  warnings and the module 182 verified, 0 errors in CI run 50462973888.
- **Model**: `claude-opus-5-5`, Claude Code subagent (verus-prover).

### 2026-12-19, kyubi-matrix live tests of the key pool's own read, wrong check

- **Check**:
  `key_pool::live_tests::a_row_first_seen_in_an_event_focused_panel_is_taken_and_asked_for`,
  `with_the_pool_off_nothing_is_read_and_turning_it_on_reads_and_asks`
  and `an_account_alone_is_not_read_until_another_joins_its_profile`;
  unit tests with `MatrixMockServer`
  (`cargo test -p kyubi-matrix --lib -- key_pool`), on-demand
  `on-ci.yml` run 50462209915 (Linux).
- **Change under test**: aef47cc92, the key pool's shell wired to the
  account's own answer (KS-30, KS-32, KS-33, KS-37, KS-43 to KS-45,
  D114), with these tests new.
- **What failed**: the first two timed out waiting for the second
  account to be asked ("B is asked in time: Elapsed(())"); the third
  found the own read's answer `Some(Failed(Other))` where
  `Some(Failed(MissingSession))` was expected.
- **Cause**: the fixture's `m.room.encrypted` event carried a ciphertext
  ("AwgAEnAC") and sender key ("sender-key") that are not a valid
  vodozemac `MegolmMessage` and Curve25519 key. matrix-sdk-crypto 0.20.0
  deserializes both before it looks the session up
  (`types/events/room/encrypted.rs` L316–322, `machine/mod.rs` L2483),
  so `Room::decrypt_event` gave a malformed-event UTD, `Failed(Other)`,
  which the pool rightly never takes or asks for. The sight with no
  permit asks only `get_encryption_info`, so it read a missing session.
- **Bug**: none.
- **Follow-up**: edeca350a (a well-formed Megolm message from
  matrix-sdk-ui 0.20.0's test data).
- **Model**: Claude Opus 5.5, Claude Code (subagent).

### 2026-12-19, clippy on kyubi-matrix, slip

- **Check**: `cargo clippy -p kyubi-matrix --all-targets` with
  `CARGO_BUILD_WARNINGS=warn`, clippy, on-demand `on-ci.yml` run
  50462209915 (Linux).
- **Change under test**: aef47cc92, the key pool's shell wired to the
  account's own answer.
- **What failed**: three warnings in
  `crates/kyubi-matrix/src/key_pool.rs`: `single_match_else` on the
  key-batch `match` in `watch_keys`, `duration_suboptimal_units` on
  `Duration::from_millis(2 * 5_000)` in a unit test, and
  `cloned_ref_to_slice_refs` on `[event.clone()]` in a unit test.
- **Cause**: written without a local clippy run (D93).
- **Bug**: none.
- **Follow-up**: edeca350a.
- **Model**: Claude Opus 5.5, Claude Code (subagent).

### 2026-12-19, kyubi-ui's AN-9 tests did not build: a helper's name taken

- **Check**: on-demand run 50463157539,
  `cargo test -p kyubi-ui announce` (linux, `setup=build`).
- **Change under test**: `8d80c4c4a` on
  `t3/verified-core-spec-audit-fixes`, the announcer's conversion to the
  restated AN-9 and its tests.
- **What failed**: the lib test build, 56 errors (E0061 "this function
  takes 0 arguments but 1 argument was supplied" and E0308) at every
  call of the new held-row helper `event(key)` in
  `crates/kyubi-ui/src/announce_tests.rs`.
- **Cause**: the file already had `fn event()`, the proptest strategy of
  the announcer's heard events; the new helper of the same name was
  written without checking the module's names, and nothing compiles on
  the agent's machine.
- **Bug**: none.
- **Follow-up**: `6665e0601` (the helper is `remote(key)`); run
  50464109940 built and passed the 18 tests.
- **Model**: `claude-opus-5-5`, Claude Code subagent (the AN-9 shell
  task).

### 2026-12-19, `cargo clippy -p kyubi-core --all-targets` on the announcer's proof, slip

- **Check**: clippy with warnings denied (`CARGO_BUILD_WARNINGS=deny`);
  CI run 50464075943, Linux, `on-ci.yml` with `setup=verus`.
- **Change under test**: `aae3849ed`, the first body of
  `announce::rows::new_messages` and its helpers.
- **What failed**: 20 warnings in
  `crates/kyubi-core/src/announce/rows.rs`: `needless_range_loop` (a
  `for` over `0..flags.len()` in `collect`), `manual_find`
  (`first_anchor`), `many_single_char_names` (`step`), an unused
  variable `n` (`step`), `len_zero` (`held.len() == 0` in `decide`), and
  13 `semicolon_if_nothing_returned` on proof blocks that ended the arms
  of `apply`.
- **Cause**: forms written without the workspace's pedantic lint set in
  mind; the Verus run verified the same code.
- **Bug**: none.
- **Follow-up**: `85e0dc4e7` (`while` loops, renamed bindings,
  `is_empty`, arms that end in their value); CI run 50464613237 clean.
- **Model**: `claude-opus-5-5`, Claude Code subagent (verus-prover).

### 2026-12-19, clippy's `trivially_copy_pass_by_ref` in the announcer's conversion

- **Check**: on-demand run 50464109940,
  `cargo clippy -p kyubi-ui --all-targets` (warnings shown; `check.yml`
  denies them).
- **Change under test**: `6665e0601` on
  `t3/verified-core-spec-audit-fixes`.
- **What failed**: one warning, `row_origin(state: &SendState)` in
  `crates/kyubi-ui/src/workspace/announcer.rs`: a one-byte `Copy` enum
  passed by reference (pedantic `trivially_copy_pass_by_ref`).
- **Cause**: the helper was factored out of the old `carried_row`, which
  matched on the field in place, and took a reference by habit.
- **Bug**: none.
- **Follow-up**: `6eda60d1e` (by value); run 50464825887 shows no clippy
  warning or error for `kyubi-ui`, and the 18 tests pass.
- **Model**: `claude-opus-5-5`, Claude Code subagent (the AN-9 shell
  task).

### 2026-12-19, `conflict_tests` exhaustive runs on CI, second round, wrong check

- **Check**: the same four tests, CI runs 50463953531 (`d9a632364`),
  50465066468 (`59ad09ac4`) and 50466181058 (`1bc0d2184`), and
  50467188664 (`481ec7cd2`), whose remaining failures were the bug
  alone, an expected failure that is B50's evidence. Run 50462998087 did
  not build (master's `key_pool.rs` no longer fits the branch's
  `kyubi-matrix`: environment of the CI command, not the test); from
  50463953531 on the branch is built as it is, with `announce_tests.rs`
  (another agent's, mid-change) emptied on the runner only.
- **Change under test**: the oracle's readings of the rows the amendment
  did not touch, and of the ambiguity's named binding.
- **What failed**: disagreements falling from 4512/8072/31203/658 to
  960/1200/5744/4 cases over the four runs; with the oracle reading the
  body's way on that one point (a CI-only one-line change), every
  synthetic run passes on 50467188664.
- **Cause**: the oracle's readings where the design is silent, each then
  taken from the body: an ambiguity names the first of its owner's among
  the bindings that keep the wait where only the flag shows it,
  otherwise the first longer binding in GPUI's order; a winning place
  the keymap does not hold makes no ambiguity; a binding clashes with
  the first above it at its depth of its column with another action; an
  override is the user's winner over the first binding after it that is
  not the user's and has another action. What remains is the
  disagreement below (B-draft), which the oracle keeps.
- **Bug**: B50: the coordinator read the design as the test does, and
  KT-15 was amended (`101b10477`).
- **Follow-up**: `59ad09ac4`, `1bc0d2184`, `481ec7cd2`.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, `a_binding_bound_before_the_winner_keeps_no_wait`, bug

- **Check**: unit, named situation on a real `gpui::Keymap`, CI run
  50466181058 (and the exhaustive runs on the same point).
- **Change under test**: `1bc0d2184`.
- **What failed**: "proved body: the user's dead g g before the
  component library's g": body
  `[(Ambiguous, User, Some(Warning), Some(1), 2, Some(0))]`, expected
  `[]`.
- **Cause**: see B50.
- **Bug**: B50.
- **Follow-up**: the coordinator took the test's reading: KT-15 amended
  in `101b10477` and proved in `b7eef0a2a` and `efe7fda6b`; the test
  passes (run 50469268621).
- **Model**: `claude-opus-5-5`, in Claude Code (test); the body is the
  prover's.

### 2026-12-19, Verus rlimit on `lemma_rt_cases_shared_subspace`, environment

- **Check**: Verus on `kyubi-core`'s `room_tree` module, on-demand run
  50467483052 (`on-ci.yml`, Linux, `setup=verus`), on
  `t3/verified-core-spec-audit-fixes`: 167 verified, 1 error.
- **Change under test**: the branch as it stood, with the one-time
  audit's proofs of other components; nothing in `room_tree.rs` changed.
- **What failed**: "resource limit (rlimit) exceeded" on the room tree's
  value lemma `lemma_rt_cases_shared_subspace`. The same run gave 168 of
  168 with master's `kyubi-core` checked out, and the announcer prover's
  gate (run 50466712244) had the same one error.
- **Cause**: the solver's context, not the lemma (so the verdict is the
  tool's, not kyubi's; it did not pass again unchanged): changes to
  other modules of the crate moved a lemma at the default rlimit's edge
  over it, as the companion records for heavy lemmas.
- **Bug**: none.
- **Follow-up**: `b33012c8b`, `#[verifier::rlimit(20)]` on the lemma
  with a comment saying why (verus.md allows up to 30 on one function);
  run 50467782562 verified the module 168 of 168.
- **Model**: `claude-opus-5-5`, in Claude Code (the coordinating
  session); the lemma is the room tree prover's of 2026-12-17.

### 2026-12-19, clippy on kyubi-matrix's tests, slip

- **Check**: `cargo clippy -p kyubi-matrix --all-targets` with
  `CARGO_BUILD_WARNINGS=warn`, clippy, on-demand `on-ci.yml` run
  50468350860 (Linux).
- **Change under test**: 858cc4363, the answers to the D90 review of the
  key pool's shell, with nine new tests.
- **What failed**: six warnings in test code: four
  `unused_qualifications` in the thread memory test of
  `account/threads.rs` (its `std::sync::Arc` and
  `crate::storage::AcctId` paths, made unnecessary when the test module
  imported both for the new forwarder test), one in `key_pool.rs`
  (`matrix_sdk::ruma::OwnedRoomId`), and `fn_params_excessive_bools` on
  `Scene::start_as` in `key_pool/live_tests.rs`.
- **Cause**: written without a local clippy run (D93); the first kind
  came from imports added to a module whose older test spelled the paths
  out.
- **Bug**: none.
- **Follow-up**: 3b2d4dd6c.
- **Model**: Claude Opus 5.5, Claude Code (subagent).

### 2026-12-19, rustdoc of kyubi-matrix in `just clippy`, slip

- **Check**: `just clippy` (its rustdoc step, with
  `-D rustdoc::private-intra-doc-links`), on-demand `on-ci.yml` run
  50472773509 (Linux, `setup=gui`), the pre-landing run of
  `t3/verified-core-spec-audit-fixes` at 936ac5959.
- **Change under test**: the branch merged with `origin/master`: the key
  pool's shell rewrite (aef47cc92) and its review answers.
- **What failed**: "public documentation for `key_pool` links to private
  item" three times in `crates/kyubi-matrix/src/key_pool.rs`: the module
  docs' links to `take_seat` and `Seat::report`, and `set_enabled`'s to
  `KeyPool::change_facts`. rustdoc stopped there, so `just test` did not
  run.
- **Cause**: the shell agents ran clippy alone
  (`cargo clippy -p kyubi-matrix --all-targets`), which builds no docs;
  only the recipe's rustdoc step denies links from public docs to
  private items.
- **Bug**: none.
- **Follow-up**: the commit of this entry writes the three names as
  plain code. Rerun with `just clippy && just test`.
- **Model**: `claude-opus-5-5`, in Claude Code (the coordinating
  session); the docs are the key pool shell agent's.

### 2026-12-19, `kyubi-settings`' schema snapshot in the workspace, slip

- **Check**: `just test` (nextest over the workspace), unit/snapshot,
  `kyubi-settings::it` `schema::the_generated_schemas_are_pinned`,
  on-demand `on-ci.yml` run 50473390998 (Linux, `setup=gui`), the
  pre-landing run of `t3/verified-core-spec-audit-fixes` at ea1ce414f:
  1307 of 1308 passed.
- **Change under test**: the branch before landing; the test's binary
  gained the `Allow` setting group in fb51d0588 (the settings resolver's
  worked examples).
- **What failed**: all four pinned schemas lacked the `allow` group and
  its `allow.members` property, which the test binary registers beside
  its other test settings.
- **Cause**: fb51d0588 added a setting to the `it` binary without
  updating the snapshots. The settings work ran the crate's tests alone,
  where the snapshot fails on key order anyway (the entry
  "`kyubi-settings`' schema snapshot built alone" above), which hid this
  diff behind the first one; that entry's "the crate built alone, not
  the change" was right about the order and missed this.
- **Bug**: none.
- **Follow-up**: snapshots regenerated in the workspace with
  `INSTA_UPDATE=always` (run 50474293544, the test passing there); each
  of the four differs only by the `allow` group.
- **Model**: `claude-opus-5-5`, in Claude Code (the coordinating
  session); the test is the settings test agent's.

### 2026-12-19, verusfmt in the landing's `fmt` job, slip

- **Check**: the `fmt` job of the landing CI (`just fmt-check`, its
  `cargo verus fmt --check --all`), job 155744440664, on b54bb0083, the
  landing of `t3/verified-core-spec-audit-fixes` on master 5f1659665.
- **Change under test**: the one-time audit's spec fixes, proofs and
  shells.
- **What failed**: `crates/kyubi-core/src/layout/props.rs` was not as
  verusfmt 0.7.4 writes it: an `assert forall` header split over two
  lines and `lemma_merged_regions`' signature over 100 columns.
- **Cause**: the layout restore prover's d5cc2be8c was committed
  unformatted, and the coordinating session's `just lint` runs stopped
  on the CRLF checkout of `view_tests.rs` before its verusfmt stage, so
  each commit was checked file by file on the coordinator's own files
  only, never the provers'.
- **Bug**: none.
- **Follow-up**: the commit of this entry formats the file with
  verusfmt; every kyubi-core and kyubi-socks file was checked with
  `verusfmt --check` before landing again.
- **Model**: `claude-opus-5-5`, in Claude Code (the coordinating
  session); the file is the layout restore prover's.

### 2026-12-19, `outage::a_wake_brings_an_offline_account_back_before_its_delay` again, flake

- **Check**: the same end-to-end test, the landing's `test` job
  155745822028 on 0b17047dd, the landing commit of
  `t3/verified-core-spec-audit-fixes` on master 5f1659665: 1312 of 1313
  passed.
- **Change under test**: the one-time audit's spec fixes, proofs and
  shells. Its key-pool answers moved the account actor's forwarders to
  subscribe before their first report (858cc4363), which runs in the
  actor this test drives.
- **What failed**: "no Syncing within 20s: []" at `outage.rs:135`, the
  same message as the entry above, seen on another branch's landing the
  same day.
- **Cause**: inferred, as above: the order D111 leaves open. Run
  50475941989 on the branch passed all six outage tests, this one
  included.
- **Bug**: none new; the open limit of B2's remainder.
- **Follow-up**: landed again once, as AGENTS.md allows; a second
  failure would be treated as real. The race stays in `TODO.md`, "The
  platform's wake hooks beyond Windows".
- **Model**: `claude-opus-5-5`, in Claude Code (the coordinating
  session).

### 2026-12-19, `secret_clipboard::readback_tests::readback_linux`, unknown

- **Check**: the read-back test of secret copies, run by name in the
  landing's `test (ubuntu-26.04)` job 155748665697 on a884b8455, the
  landing commit of `t3/verified-core-spec-audit-fixes` on master
  5f1659665; the workspace's own tests had passed, 1313 of 1313.
- **Change under test**: the one-time audit's spec fixes, proofs and
  shells; nothing in `kyubi-ui`'s `secret_clipboard` or its dependencies
  changed.
- **What failed**: "the secret copied again: Os" at
  `readback_tests.rs:117`: the second `copy` of the test, after a clear,
  returned `ClipboardError::Os`. The first copy, its read-back and the
  clear had passed.
- **Cause**: not found. The error comes from the display's clipboard
  (Xvfb with `xclip`, or the headless sway), not from kyubi's decisions;
  no earlier failure of this test is recorded.
- **Bug**: none known.
- **Follow-up**: landed again once, as AGENTS.md allows for a test the
  change cannot reach. `TODO.md`, "The secret read-back test's second
  copy failed once on Linux", stays open until the cause is found or the
  test is seen to pass repeatedly.
- **Model**: `claude-opus-5-5`, in Claude Code (the coordinating
  session).

### 2026-12-19, clippy and the test build of the workspace walk, slip

- **Check**: clippy with warnings denied, `check` run 50480220170 on
  `t3/workspace-random-walk-test`; and the same branch's test build,
  `on-ci` run 50480233960 (`cargo nextest`, `package(kyubi-ui)`, which
  sets `CARGO_BUILD_WARNINGS=deny`), which stopped before any test ran.
- **Change under test**: `31c150cbf`, the first draft of the workspace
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

### 2026-12-19, the workspace walk's first findings, bug

- **Check**: `walk_tests::the_workspace_holds_under_a_random_walk`,
  property (proptest-state-machine), on CI: `on-ci` runs 50482034286 and
  50483450340 (stale frame), 50486196524 (focus, seeds 1, 8 and 9), and
  the mutation runs 50527467287 and 50528681723 at 48 cases from seed 1
  (focus); later at 200 cases, 50530802693 (paint order, seed 2),
  50535500216 and 50537484100 (focus, seed 1).
- **Change under test**: `t3/workspace-random-walk-test`, the walk
  itself, over the workspace as it stood on master.
- **What failed**: "stale frame": after `OpenAccountManager` from the
  start panel, 27 quads only in the forced redraw (the window bar's key
  chip and the status line's hints); "focus rests on panel 2's own
  handle, and the panel's rule gives its keys to another element" after
  a press in a new-tab panel; "the focused element is not in the frame
  drawn" after `hint::Start` twice and a key, and after a press outside
  the open palette and `secondary-w`, and after `navigator::FocusFilter`
  with the navigator closed; "paint order" for a new-tab row's marker in
  the right dock.
- **Cause**: seven bugs in the shell, none described before.
- **Bug**: B66, B67, B68, B70, B71, B72, and B73, still open.
- **Follow-up**: fixed on the branch, each with a regression test that
  fails without its fix (`on-ci` runs 50525933318 for B66 to B68,
  50530284156 for B70, 50531798067 for B71, 50537479470 for B72); B73 is
  open, `TODO.md`, "Keys left with an element not drawn after a zoom and
  a corner press".
- **Model**: the code at fault predates the walk; its authors are not
  recorded here.

### 2026-12-19, the workspace walk's stale-frame check over hover styles, upstream

- **Check**: `walk_tests::the_workspace_holds_under_a_random_walk`,
  property, `on-ci` run 50525926742, seeds 8 and 12.
- **Change under test**: `ca80d0a03` on `t3/workspace-random-walk-test`.
- **What failed**: "stale frame": four or five quads only in the frame
  drawn, hover fills of navigator rows and of the window bar's palette
  field under a pointer that had moved off them.
- **Cause**: `gpui-pre` 0.3.14 paints a hover style by where the pointer
  is but repaints only when a move finds the hover changed from what
  earlier moves saw.
- **Bug**: B69.
- **Follow-up**: the walk reports a resting pointer after each step
  (`pointer_rests`); `TODO.md`, "A hover style stays drawn after the
  pointer leaves".
- **Model**: none: upstream code.

### 2026-12-19, the workspace walk's judgements, wrong check

- **Check**: `walk_tests::the_workspace_holds_under_a_random_walk` and
  `paint.rs`'s paint-order check, property, `on-ci` runs 50481016509 to
  50484802863 and 50486202916 (seed 8), 50525926742 (seed 11).
- **Change under test**: `4869ee77d` to `ca80d0a03` on
  `t3/workspace-random-walk-test`, the walk's drafts.
- **What failed**: "paint order: 78 border(s) painted over a fill" where
  a border and a fill only met at an edge; a palette's divider judged
  over a chip under the palette; "stale frame" from gpui-base's
  scrollbar fading in on the wall clock; "save, restore, save gives
  another file" after the walk's removal left the account's panels open;
  "MembersUi.panels keeps panel 2, which is a Timeline" for a timeline's
  member sidebar; "selection: panel 1 had 1:1 selected, which is still
  listed, and now has 1:2" after a press racing an event, which rightly
  moved the selection.
- **Cause**: the checks, not the code: edges that meet are no crossing
  (a crossing now needs a run of 2 px along the border and the fill's
  full width across it); a fill hidden by an opaque fill painted between
  them is not seen; animations were left running (the walk now sets
  reduced motion); the walk's removal did less than a removal's end does
  (it now closes the account's panels); member sidebars keep their state
  by their timeline panel; a selection is judged only after a background
  event alone, not after a press.
- **Bug**: none.
- **Follow-up**: each corrected on the branch before `fa739caa2`.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, the workspace walk at 200 cases, wrong check

- **Check**: `walk_tests::the_workspace_holds_under_a_random_walk`,
  property, 200 cases from seeds 1 to 4, `on-ci` run 50531801765 (seeds
  2 and 4); diagnosed in 50533378039.
- **Change under test**: `f490f4e86` on `t3/workspace-random-walk-test`.
- **What failed**: seed 2, "paint order: 4 border(s) painted over a
  fill" after `space w o` (the palette listing layouts) and a load of
  the "two chats" layout; seed 4, "not implemented" after a new tab and
  one action.
- **Cause**: the checks. GPUI drew the palette's border in strips, each
  clipped to an edge, and `overlay_mark` lies inside its overlay's
  border, so the border fell outside the mark and was judged against the
  two panels it spans; the check now grows a mark by the judged border's
  width. And the walk took `input::ShowCharacterPalette`, which calls
  `Window::show_character_palette`, `unimplemented!()` in gpui-pre
  0.3.14's test window; the walk no longer takes it.
- **Bug**: none.
- **Follow-up**: the next commit on the branch, with
  `walk_tests::the_palette_over_two_panels_is_an_overlay` and the strips
  in `paint`'s unit test.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, clippy of the workspace walk's later drafts, slip

- **Check**: clippy with warnings denied, `check` runs 50483447800 to
  50535499991 on `t3/workspace-random-walk-test`, nine runs in a row.
- **Change under test**: `42d8a10a8` to `9d44beb7c`, the walk's drafts.
- **What failed**: `clippy::format_collect` on the stale-frame report's
  list (`paint.rs`, from `42d8a10a8`), and from `ae7e91286`
  `clippy::needless_pass_by_value` on the walk's `end` helper.
- **Cause**: lints the code was not written against; the runs' results
  went unread while the `on-ci` runs were read, until the ninth.
- **Bug**: none.
- **Follow-up**: the next commit on the branch clears both.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-19, rustdoc in the workspace walk's landing, slip

- **Check**: rustdoc with `-D rustdoc::broken-intra-doc-links`, the
  landing's `clippy` job (job 155943264368) on `4b449b0c4`.
- **Change under test**: the workspace walk's landing commit.
- **What failed**: "unresolved link to `frame_is_current`" and "to
  `crossings`" in `paint.rs`'s module documentation.
- **Cause**: the module's documentation linked items that exist only
  under `cfg(test)`, which rustdoc does not see; rustdoc runs only in
  the landing's CI, not in `check`.
- **Bug**: none.
- **Follow-up**: the next commit on the branch names them as code, not
  links.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-20, `outage::a_recovered_account_starts_its_delays_over`, unknown

- **Check**: the end-to-end test
  `kyubi-e2e::it outage::a_recovered_account_starts_its_delays_over`,
  mock tier, the landing's `test (windows-2025)` job 156212282895 on
  `58db650a1`, the landing commit of the Windows icon and the window
  bar's `Kyubi` on master `b1c70d5f2`: 1 of 1337 failed.
- **Change under test**: a build script that embeds an icon resource in
  the `kyubi` binary, an SVG asset and two strings in `kyubi-ui`, none
  of which this test reaches: it drives a `kyubi-matrix` account actor
  through a mock relay.
- **What failed**: "back after 3.9767681s, as from a count that did not
  start over" at `outage.rs:472`: after a long outage and a short one,
  the account came back after about 4 s, where the test allows 1.2 s.
- **Cause**: not known. Inferred, not shown: the test gives the room
  list's `Running`, which starts the delays over (D107), 500 ms after
  the account is `Syncing` again; on a slow runner it may come later, so
  the short outage still counts from the long one.
- **Bug**: none known.
- **Follow-up**: landed again unchanged but for this entry, as AGENTS.md
  allows once for a test the change cannot reach; a second failure is to
  be treated as real.
- **Model**: not known for the test (D107).

### 2026-12-20, `just clippy` on `ci/d118`, slip

- **Check**: clippy, the `on-ci.yml` run 50640771476 (`just clippy`
  before nextest, Linux) and the `clippy` jobs of `ci.yml` run
  50640759438 (Linux and Windows), on the throwaway commit `6b152128c`.
- **Change under test**: D118, each profile's own window layout, with
  each timeline's member list and each account's navigator, in
  `kyubi-ui`'s `workspace::session` and `session_file`.
- **What failed**: four warnings, denied by `build.warnings`: two
  `map_err_ignore` (`map_err(|_: ParseError| …)` in the profile switch),
  one `single_match_else` (a `match` on an `Option` there), and one
  `option_option` (`Option<Option<String>>` for an entry's profile).
- **Cause**: lints of the workspace's set, missed while writing; nothing
  compiles locally (D93). The same run's tests, end-to-end tests, Verus,
  fuzzing and GUI jobs passed.
- **Bug**: none.
- **Follow-up**: fixed in the D118 commit: named ignored errors, an
  `if let`, and a predicate in place of the nested option.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-20, rustdoc on `ci/d119`, slip

- **Check**: rustdoc with `-D rustdoc::broken-intra-doc-links` and
  private-link checks, inside `just clippy`, the `on-ci.yml` runs
  50646648808 (Linux) and 50646678243 (Windows) on `45ccca16c`.
- **Change under test**: D119, the `kyubi` preset's chords, in
  `kyubi-ui`'s `keymap.rs`.
- **What failed**: "public documentation for `keymap` links to private
  item `digit_rows`" in the module's documentation. Clippy itself
  passed; the tests did not run, as the recipe stopped first.
- **Cause**: a link to a private function from a public module's
  documentation, missed while writing; rustdoc runs only on CI (D93).
- **Bug**: none.
- **Follow-up**: the next commit names it as code, not a link.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-20, `just clippy` on `ci/d118fix`, slip

- **Check**: `just clippy` with warnings denied, the `on-ci.yml` run
  50649317304 (Linux) on `a9aea2344`.
- **Change under test**: the fixes of the D90 review of D118 (B74 to
  B79), in `kyubi-ui`'s `workspace::session` and its tests.
- **What failed**: one `redundant_closure_for_method_calls` in
  `session_tests.rs`, a closure around `Workspace::save_at_quit`.
  Everything else checked; the tests did not run, as the recipe stopped
  first.
- **Cause**: a pedantic lint of the workspace's set, missed while
  writing; nothing compiles locally (D93).
- **Bug**: none.
- **Follow-up**: the next commit passes the method itself.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-20, `drag_tests` on `ci/d119`, slip

- **Check**: `cargo nextest run --workspace` after `just clippy`, the
  `on-ci.yml` runs 50648548837 (Linux, 8 of 1337 failed) and 50648553899
  (Windows, 8 of 1348 failed) on `8804a070d`.
- **Change under test**: D119, the `kyubi` preset's chords, in
  `kyubi-ui`'s `keymap.rs`.
- **What failed**: eight tests of `workspace::drag_tests`, the same on
  both systems: the two that move a panel or a group by key, and six
  whose setup splits the centre by key. Each found one group where it
  expected two.
- **Cause**: the tests typed `ctrl-shift-h`/`l`, `ctrl-h` and
  `alt-shift-h`/`l`, chords of the `kyubi` preset that D119 replaced
  with the panel modifier's. A search for the removed chords before the
  commit covered the keymap's own tests and the view tests of the
  navigator, not this module.
- **Bug**: none; the tests named the old chords.
- **Follow-up**: the next commit types D119's chords, `P-` in the
  module's `press` standing for the host system's panel modifier.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-20, `cargo nextest` on `ci/d118fix`, wrong check

- **Check**: `cargo nextest run --workspace`, the `on-ci.yml` run
  50650174196 (Linux) on `e7c9a8a81`.
- **Change under test**: the fixes of the D90 review of D118 (B74 to
  B79).
- **What failed**:
  `session_tests::an_unparsed_entry_keeps_the_other_profiles_entries`:
  GPUI's test scheduler panicked with "Detected activity on thread
  tokio-rt-worker". The manager's writer, on a blocking thread, answered
  the set-aside's `oneshot` after the window's task had begun waiting on
  it, so the wake came from another thread. The same run's eight
  `drag_tests` failures were D119's chords, fixed in `054be6e05` by that
  change's author.
- **Cause**: the test ran the set-aside through a real manager while the
  window waited on its answer; whether it fails depends on which thread
  gets there first. `a_read_file_is_restored_set_aside_and_saved` takes
  the same path and has won that race so far.
- **Bug**: none.
- **Follow-up**: the next commit checks the same rule without the
  manager, through the bytes the save writes, as the other set-aside
  tests do.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-20, `a_panel_moves_by_key` on `ci/d119`, slip

- **Check**: `cargo nextest run --workspace` after `just clippy`, the
  `on-ci.yml` runs 50650794605 (Linux) and 50650798128 (Windows) on
  `054be6e05`.
- **Change under test**: `054be6e05`, which types D119's chords in
  `workspace::drag_tests`.
- **What failed**: `drag_tests::a_panel_moves_by_key` on both systems;
  `secondary-shift-1` left the second room's group focused. (The other
  failure of these runs is D118's, in the entry above.)
- **Cause**: the test's end typed `secondary-shift-1` and `-2` for the
  n-th group, which D119 makes the focused group's n-th tab and leaves
  the n-th group to the palette. The fix searched for removed chords,
  not for chords whose action changed.
- **Bug**: none; the test named the old meaning.
- **Follow-up**: the next commit dispatches `FocusGroup` there.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-20, clippy of the identity-colour switches, slip

- **Check**: clippy with warnings denied, `check` run 50631513050 on
  `t3/identity-colours-per-element`, `0ebd1c2e5`.
- **Change under test**: the first draft of D116's and D117's shell (the
  per-element switches, `appearance.focus_border`).
- **What failed**: `dead_code` on `composer_hint`, which only tests
  called once the drawing code took `composer_hint_parts`;
  `clippy::single_match_else` on two avatar functions and the hint's
  builder; and in the test build `private_interfaces` and "type `Said`
  is private", a test module's helper made `pub(super)` while returning
  a private type, and the lint against an `assert!` on `is_empty` ("used
  `assert!` to check that a value is empty").
- **Cause**: lints the code was not written against, and a helper's
  visibility widened without its return type's.
- **Bug**: none.
- **Follow-up**: `1c9309a95` clears them; the next `check` run,
  50632975374, passed.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-20, `session_tests::a_read_file_is_restored_set_aside_and_saved`, unknown

- **Check**: the view test
  `kyubi-ui workspace::session_tests::a_read_file_is_restored_set_aside_and_saved`,
  the landing's `test-ui (windows-2025)` job 156242169825 on
  `0a01cdfcc`, the landing commit of the identity-colour switches on
  master `ef9144445`: it failed at seed 18 of the 50-seed run.
- **Change under test**: per-element identity-colour switches and the
  focused frame's colour (D116, D117), drawing code and settings, none
  of which this test reaches: it restores, sets aside and saves a
  session file.
- **What failed**: GPUI's test scheduler panicked, "Detected activity on
  thread tokio-rt-worker ... Your test is not deterministic": the
  layouts writer's `WindowsWriter::drain`, on a tokio blocking thread
  (`manager.rs` `windows_op`), completed a oneshot whose waker scheduled
  a GPUI foreground task off the test's thread.
- **Cause**: not known beyond the trace. Inferred, not shown: the test
  lets a blocking write finish while the scheduler runs, and at some
  seeds the write's answer arrives during a step instead of before the
  test waits for it.
- **Bug**: none known in kyubi's behaviour; the test's determinism is in
  doubt.
- **Follow-up**: landed again unchanged but for this entry and its
  `TODO.md` item, as AGENTS.md allows once for a test the change cannot
  reach; a second failure is to be treated as real.
- **Model**: `claude-opus-5-5`, in Claude Code, for this entry; the
  test's author not known.

### 2026-12-20, the a11y tier on the D118 and D119 landing, slip

- **Check**: `a11y-linux` (`just e2e --tier a11y`), run 50656235848 of
  `just land` on `5897121b1`, the landing commit of D118 and D119 on
  master `eba296bcf`.
- **Change under test**: the `kyubi` preset without a leader (D119).
- **What failed**: `a11y::every_view_meets_the_accessibility_contract`:
  "which-key: no \"Pending keys\" status with hints after `space`".
  `which_key_in_the_tree` typed `space` to start a sequence, and D119
  took the `space` sequences out of the default preset.
- **Cause**: the D119 build searched the nextest tiers for removed
  chords; the a11y tier runs only in its own workflow and at landing,
  and no run before the landing held it.
- **Bug**: none; the test named the old preset.
- **Follow-up**: the test types `g`, which starts `g t` in the focused
  tab group in every preset, and the a11y workflow ran on the fix before
  landing again.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-20, clippy on the whole-list branch, slip

- **Check**: `check.yml`'s clippy stage, run 50660021133 on `62c84a3e7`,
  pushed for feedback.
- **Change under test**: the room-list views send every room (bug B80).
- **What failed**: `clippy::needless_pass_by_value` on the new test
  module `room_list_whole`: its `state` helper took a JSON value by
  value and only read it inside `json!`.
- **Cause**: `json!` serialises an interpolated value by reference, so
  the helper never consumed its argument; nothing compiles locally
  (D93).
- **Bug**: none.
- **Follow-up**: the helper moves the value into the event.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-20, `outage::a_recovered_account_starts_its_delays_over` again, unknown

- **Check**: the end-to-end test
  `kyubi-e2e::it outage::a_recovered_account_starts_its_delays_over`,
  mock tier, the landing's `test (windows-2025)` job 156327104355 on
  `d39227f86`, the landing commit of bug B80's fix on master
  `c9f4149a7`: 1 of 1362 failed.
- **Change under test**: the page size of the account actor's room-list
  views (`WHOLE_LIST`), which this test does not reach: its account
  holds one room, so the entry streams are the same under either page
  size, and D107's count reads the room list service's state, not the
  entries.
- **What failed**: "back after 1.7259242s, as from a count that did not
  start over" at `outage.rs:472`, where the test allows 1.2 s. The same
  test failed the same way on an earlier landing the same day (4.0 s,
  entry "2026-12-20,
  `outage::a_recovered_account_starts_its_delays_over`, unknown").
- **Cause**: not known; the inference of the earlier entry (a fixed 500
  ms wait for the room list's `Running`) stands, unshown.
- **Bug**: none known.
- **Follow-up**: `TODO.md`, "The end-to-end test
  `outage::a_recovered_account_starts_its_delays_over` failed twice";
  landed again unchanged but for this entry and that item, once, as
  AGENTS.md allows for a test the change cannot reach.
- **Model**: Claude Opus 5.5, in Claude Code, for this entry; not known
  for the test (D107).

### 2026-12-20, `check-verus` of the identity colours' spec, slip

- **Check**: the Verus stage of `check-verus` on
  `t3/identity-colours-per-element`, runs 50642678001 (`db64d9c9a`) and
  50643024298 (`0e41e1fa0`), type check of the spec before verification.
- **Change under test**: the first drafts of the frozen spec of UC-7 to
  UC-13 and PX-1 to PX-8 (D116, D117).
- **What failed**: in the first, nine "mismatched types: expected `u64`,
  found `nat`" where a lemma passed a product of literals such as
  `360 * 16` as a `u64` seed; in the second, "in `ensures` clause of
  public function, cannot refer to private function", two public lemmas
  naming private specification functions that hold their literal points.
- **Cause**: arithmetic on literals in a specification is of type `nat`,
  and the `ensures` of a public function may name only public functions.
- **Bug**: none.
- **Follow-up**: the seeds written as their values and the helpers made
  public, in the frozen spec; run 50644786539.
- **Model**: `claude-opus-5-5`, in Claude Code, as the verus-specifier.

### 2026-12-20, clippy of the identity colours' spec, slip

- **Check**: clippy with warnings denied, `check` run 50642677870 on
  `t3/identity-colours-per-element`, `db64d9c9a`.
- **Change under test**: the first draft of the frozen spec of UC-7 to
  UC-13 and PX-1 to PX-8.
- **What failed**: `clippy::doc_markdown`, "item in documentation is
  missing backticks", seven times, on "OKLab" in doc comments.
- **Cause**: the lint reads a word with a capital inside as an
  identifier.
- **Bug**: none.
- **Follow-up**: the doc comments write Ottosson's own spelling,
  "Oklab"; the next `check` run, 50643024321, passed.
- **Model**: `claude-opus-5-5`, in Claude Code, as the verus-specifier.

### 2026-12-20, `lemma_uc3_turning_the_channels_turns_the_hue` beside the identity colours' spec, unknown

- **Check**: the Verus stage of `check-verus`, run 50643734437 on
  `t3/identity-colours-per-element`, `cb2264489`, of `kyubi-core` whole.
- **Change under test**: the frozen spec's new functions and lemmas of
  UC-7 to UC-13 added to `kyubi-core::theme`, whose own items did not
  change.
- **What failed**: "postcondition not satisfied" for the turned hue,
  `spec_hue` of the turned colour equal to the hue plus a third of the
  wheel, in that proved lemma of UC-3, beside the expected failures of
  the new stubs and lemmas.
- **Cause**: not found; the lemma's own text and the functions it
  reaches did not change, so what changed is the module's context for
  the solver, as in the verus companion's finding of 2026-12-17 that a
  heavy lemma passes alone and fails in the module.
- **Bug**: none.
- **Follow-up**: the new items moved to their own module,
  `kyubi-core::identity`, and `theme.rs` is as it was (run 50644786539);
  the `TODO.md` item "Identity colours on every element" tells the
  prover to recheck the lemma if a proof adds to `theme.rs`.
- **Model**: `claude-opus-5-5`, in Claude Code, as the verus-specifier.

### 2026-12-20, `kyubi-core` with the audited identity-colours spec, slip

- **Check**: rustc with warnings denied, `check` run 50650492712 and the
  erasure stage of `check-verus` 50650492663 on
  `t3/identity-colours-per-element`, `003491e9e`.
- **Change under test**: the audit's changes to the frozen spec of UC-7
  to UC-13: `Palette` gained a private field `grown`, read only by the
  specification.
- **What failed**: `dead_code`, "field `grown` is never read", in
  `kyubi-core` (lib and lib test).
- **Cause**: the stub of `identity_colour` read `points` but not the new
  field, and the type's only reader, the spec function `grown`, is
  erased.
- **Bug**: none.
- **Follow-up**: the stub reads `palette.grown`, as the verus companion
  asks of a frozen spec's stubs (every private field read).
- **Model**: `claude-opus-5-5`, in Claude Code, as the verus-specifier.

### 2026-12-20, `kyubi-core` with the identity colours' proof, slip

- **Check**: rustc with warnings denied, `check` run 50658973168 and
  `check-verus` 50658973185 on `t3/identity-colours-per-element`,
  `5c8f7b3dc`.
- **Change under test**: the first proof of UC-7 to UC-13 and PX-1 to
  PX-8: the exec bodies of `identity.rs` and `palette.rs`.
- **What failed**: E0382, `points` borrowed after it moved into the
  `Palette` it built (`grown: anchors < points.len()`); and
  `unused_variables` on five arguments that only contracts read
  (`score`'s seed, the colours and surfaces of the contrast checks, the
  colour of `nearest_to`).
- **Cause**: Verus checks the body before erasure, so neither showed
  until rustc ran; arguments read only by `requires` and `ensures` are
  erased.
- **Bug**: none.
- **Follow-up**: `grown` computed before the move; the five arguments
  passed as `Ghost`, in `fd4de2074`.
- **Model**: `claude-opus-5-5`, in Claude Code, as the verus-prover.

### 2026-12-20, clippy of the identity colours' proof, slip

- **Check**: clippy with warnings denied, `check` runs 50659929160 on
  `fd4de2074` and 50661625468 on `0e4007d05`,
  `t3/identity-colours-per-element`.
- **Change under test**: the exec bodies of `identity.rs` and
  `palette.rs`.
- **What failed**: first, 15 warnings: `ptr_arg` on seven `&Vec`
  arguments, `manual_unwrap_or_default`, `comparison_chain` in `ahead`,
  `if_same_then_else` in the chord table's last part, four
  `semicolon_if_nothing_returned` on `proof` blocks that end a branch,
  and `theme` unused in `is_candidate` once its uses were ghost. Then 2:
  `theme` unused in `candidates` for the same reason, and
  `manual_unwrap_or`.
- **Cause**: clippy reads the erased code, where a `proof` block is an
  expression and a ghost-only argument is unused; Verus does not run
  clippy.
- **Bug**: none.
- **Follow-up**: slices for the `&Vec` arguments, `unwrap_or`, ghost
  `theme` arguments, one branch less in the table, a module-level
  `expect` of `semicolon_if_nothing_returned` with the reason `layout`
  gives, and an `expect` of `comparison_chain` on `ahead`.
- **Model**: `claude-opus-5-5`, in Claude Code, as the verus-prover.

### 2026-12-20, clippy of the identity palette's shell, slip

- **Check**: clippy with warnings denied, `ci` run 50670083165's
  `clippy` jobs on Linux and Windows, on `ci/identity-colours-shell`
  (`cd1bd5687`), the shell's calls into the verified identity colours.
- **Change under test**: the built-in themes' anchors and grown palette
  in `kyubi-ui`'s `theme.rs`, the seed's ninth byte,
  `appearance.expand_palette`, and the calls of `focus_frame` and
  `element_paint`.
- **What failed**: `clippy::doc_markdown` on "OKLab" in a doc comment,
  and `clippy::clone_on_ref_ptr` on `.clone()` of the cached palette's
  `Arc`.
- **Cause**: lints the code was not written against: the mixed-case
  spelling reads as an identifier, and the workspace asks for
  `Arc::clone`.
- **Bug**: none.
- **Follow-up**: `Oklab`, Ottosson's spelling, and `Arc::clone`, in the
  next commit; the landing's CI checks it.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-20, clippy of the identity palette's property tests, slip

- **Check**: clippy with warnings denied on the test target
  `layout_props`, the landing's `clippy` jobs on Linux and Windows
  (156356357934, 156356357954) on landing commit `ecb6c5080` over master
  `222093798`.
- **Change under test**: the shell's calls into the verified identity
  colours, with the new `tests/core/identity_colours.rs`.
- **What failed**: `clippy::assert_is_empty` on
  `assert!(expand_palette(&[], ..).is_empty())`. The run of the entry
  above was cancelled before its clippy reached the test targets.
- **Cause**: the lint the phase 1 entry above names ("used `assert!` to
  check that a value is empty"), written again in a new file.
- **Bug**: none.
- **Follow-up**: `assert_eq!` against an empty `Vec`; the next landing's
  CI checks it.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-20, Verus rlimit on `lemma_expansion_says` in a mutation pass's copy, environment

- **Check**: Verus on `kyubi-core`'s `palette` module, on-demand runs
  50676793043 and 50677474118 (`on-ci.yml`, Linux, `setup=verus`,
  `cargo verus focus ... --verify-only-module palette`), on scratch
  commits of the identity colours' mutation pass on
  `ci/identity-mutants` (`b606369db`, `fad56007f`): `master`'s
  `palette.rs` at `e1347d85a` with mutant clones, controls and a
  refutation appended to its `verus!` block.
- **Change under test**: none to `lemma_expansion_says` or anything it
  calls; the module gained functions only.
- **What failed**: "function body check: resource limit (rlimit)
  exceeded" on `lemma_expansion_says`, the prover's private lemma that
  gives `expand_palette`'s literal clauses of PX-2 to PX-7 from
  `spec_expansion`, in both runs at the default rlimit. The same copy
  verified it with `--rlimit 60` (run 50677474118, third command), and
  `master`'s gate verified it unchanged (run 50664716119 of the proof's
  entry).
- **Cause**: the solver's context, not the lemma, as in the two rlimit
  entries of 2026-12-19: functions added to the module moved a proof at
  the default rlimit's edge over it.
- **Bug**: none.
- **Follow-up**: none in the tree, since the copy is scratch. Noted in
  the pass's verification-ledger entry; a change to `palette.rs` may
  meet it, and the fixes those entries used
  (`#[verifier::spinoff_prover]` or a raised rlimit on the lemma) are
  the prover's to choose.
- **Model**: `claude-opus-5-5`, in Claude Code (the mutation pass).

### 2026-12-20, clippy of the saved window geometry, slip

- **Check**: `just clippy` with warnings denied, on-ci runs 50666932690
  (Linux) and 50666936635 (Windows) and the push's `ci` run 50666927735,
  on `ci/d120`, `2576e513f`.
- **Change under test**: D121, the window's size, place and state saved
  per profile.
- **What failed**: `clippy::assertions_on_result_states` on
  `assert!(switched.is_ok())` in
  `session_tests::the_windows_state_and_bounds_are_saved_per_profile`.
- **Cause**: a lint the test was not written against; the file's other
  switch tests already use `is_ok_and`.
- **Bug**: none.
- **Follow-up**: the test asserts the switch restored something, with
  `is_ok_and`, in the commit holding this entry.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-20, the `session_file` fuzz build on `ci/d120`, slip

- **Check**: the `fuzz` workflow's build of `session_file`, run
  50666927662 on `ci/d120`, `2576e513f`.
- **Change under test**: D121; the target includes `kyubi-ui`'s
  `window_place.rs` through `#[path]`.
- **What failed**: `unexpected_cfgs` on `cfg(kani)`, twice, denied as
  warnings: the fuzz workspace declared no `check-cfg` for it.
- **Cause**: the first included file holding Kani harnesses; the root
  workspace declares `cfg(kani)`, the fuzz workspace did not.
- **Bug**: none.
- **Follow-up**: `fuzz/Cargo.toml` declares `cfg(kani)` in
  `[lints.rust]`, in the commit holding this entry.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-20, Kani on `kyubi-ui`, upstream

- **Check**: `kani.yml` dispatched with crate `kyubi-ui`, run
  50666940293 on `ci/d120`, `2576e513f`: the first try of Kani on a
  crate that builds GPUI (testing-and-automation.md §9).
- **Change under test**: D121's `window_place` harnesses.
- **What failed**: the build, before any harness ran: Kani 0.68.0's
  nightly rejects `backtrace` 0.3.77 (`src/types.rs:74`, E0659, an
  `unreachable!` ambiguous between the std prelude glob and the crate's
  `#[macro_use]`), which `gpui-pre` and `gpui-pre-scheduler` depend on.
- **Cause**: a dependency that does not build on Kani's nightly; it
  stands for every crate that builds GPUI.
- **Bug**: none in kyubi.
- **Follow-up**: `kyubi-ui` is left out of `scripts/kani.sh`, and
  `kyubi-media` includes `window_place.rs` under `cfg(kani)` through
  `#[path]`, so its harnesses run with that crate's; §9 records why.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-20, `session_tests::a_read_file_is_restored_set_aside_and_saved` again, flake

- **Check**: the same view test as the entry of 2026-12-20 above, in the
  push's `ci` run 50666927735, `test-ui (windows-2025)`, on `ci/d120`,
  `2576e513f`.
- **Change under test**: D121; it changes the save this test reaches
  (the debounced save reads the window first), not the writer.
- **What failed**: the same panic, "Detected activity on thread
  tokio-rt-worker ... Your test is not deterministic", from
  `TestScheduler::schedule_local`.
- **Cause**: shown in gpui-pre-scheduler 0.3.14's `test_scheduler.rs`:
  `assert_correct_thread` records an error whenever a task is scheduled
  from a thread other than the test's, unless parking was allowed. The
  layouts writer completes its oneshot on a tokio thread; when a GPUI
  task already waits on it, the wake schedules that task from there.
  Whether it does depends on whether the write finishes before the task
  first polls, hence the seed.
- **Bug**: none in kyubi's behaviour; the test mixed real I/O into a
  deterministic run without saying so.
- **Follow-up**: the test, and D121's end-to-end test through the
  manager, call `allow_parking`, GPUI's switch for a test that mixes I/O
  into the test scheduler; the `TODO.md` item stays open until the
  50-seed runs it asks for pass.
- **Model**: Claude Opus 5.5, in Claude Code.

### 2026-12-20, the hint mode build of D122 on `ci/d121`, slip

- **Check**: the build of `kyubi-ui` in on-ci runs 50674587847 (Linux,
  `just clippy && cargo nextest run`), 50674595543 (Windows, the same),
  50674608945 (Linux, the gui tier) and a11y-linux run 50674603362, on
  `ci/d121`, `7ec91c352`.
- **Change under test**: D122's hint mode over every element that can be
  pressed (`a11y::Pressable`, `workspace/hints.rs`).
- **What failed**: E0631 in `hints.rs`, `Option::map(PanelId::raw)`
  where `raw` takes `&self`; with it, `unused_qualifications` on
  `gpui::ClickEvent` and `gpui::px` where both were imported, and an
  unused `self` in the `a11y` import of `workspace.rs`.
- **Cause**: code written without a compiler (D93): a method path passed
  as a function without checking its receiver, and qualified paths left
  after the imports grew.
- **Bug**: none; nothing ran.
- **Follow-up**: a closure, the paths unqualified and the import
  narrowed, in the next commit on `ci/d121`.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-20, clippy and three hint view tests of D122 on `ci/d121`, slip

- **Check**: the push's `ci` run 50676001465 on `ci/d121`, `72aa8d92a`:
  the `clippy` jobs on Linux and Windows, and `test`/`test-ui` on both.
- **Change under test**: D122's hint mode over every element that can be
  pressed, with its new view tests (`workspace/hint_tests.rs`).
- **What failed**: clippy denied `single_match_else` in `hints.rs`,
  `case_sensitive_file_extension_comparisons` in the click-handler guard
  test of `a11y.rs`, and `map(..).unwrap_or_else(..)` in two tests.
  `a_tabs_label_focuses_its_panel`,
  `every_kind_of_pressable_element_is_labelled` and
  `the_label_reaches_nothing_but_its_target` found no `kyubi.tab.<p>`:
  the second `open_room(.., OpenKind::Target, ..)` opened a group of its
  own, and a group of one room draws the lone room's header, not a tab
  bar. The other new tests passed, as did gui-linux, gui-windows and
  a11y-linux.
- **Cause**: lints not checked before pushing (the memory note names
  `single_match_else`), and a fixture that assumed where a second room
  opens instead of reading the existing tests' way of making two tabs
  (`shift-enter` twice from the navigator, `drag_tests.rs`).
- **Bug**: none in the shell; the tests' fixture was wrong.
- **Follow-up**: the lints fixed, and the fixture keeps both rooms by
  `shift-enter` in the navigator, in the next commit on `ci/d121`.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-20, `outage::a_wake_brings_an_offline_account_back_before_its_delay` again, flake

- **Check**: the same end-to-end test, the `e2e` job (mock tier) of the
  push's `ci` run 50676001465 on `ci/d121`, `72aa8d92a`: 29 of 30
  passed.
- **Change under test**: D122's hint mode, in `kyubi-ui`, the settings
  default and the automation protocol's version; none of it runs in the
  account actor this test drives.
- **What failed**: "no Syncing within 20s: []" at `outage.rs:135`, the
  message of both entries of 2026-12-19.
- **Cause**: inferred, as there: the order D111 leaves open.
- **Bug**: none new; the open limit of B2's remainder.
- **Follow-up**: run again with the next push; a second failure on this
  branch would be treated as real.

### 2026-12-20, clippy of the monospace identifiers' shell, slip

- **Check**: clippy with warnings denied, `check.yml` run 50683165828 on
  `t3/monospace-matrix-ids-timeline` at `f0d3eecca`.
- **Change under test**: D123's identifiers in the monospace face, in
  the space browser, tab chrome and timeline rows.
- **What failed**: two `E0500` ("closure requires unique access to
  `*self` but it is already borrowed") in `space_browser.rs`: the
  account's drawn user ID was an `Option<&str>` borrowed from
  `self.accounts` and captured by the row closures, which call
  `self.timeline_context` and so borrow `self` uniquely. Two
  `unused_qualifications` warnings followed (`crate::accounts::` where
  `accounts` was imported) in `chrome.rs` and `timeline_view.rs`.
- **Cause**: a borrow written without compiling, in a function whose
  closures take `&mut self`; and a path written for files that do not
  import `accounts`, copied into two that do.
- **Bug**: none.
- **Follow-up**: the ID is now an owned `Option<String>`; the paths are
  shortened. The next push's check confirms both.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-20, clippy of the monospace identifiers' shell and tests, slip

- **Check**: clippy with warnings denied, `check.yml` run 50684060646 on
  `t3/monospace-matrix-ids-timeline` at `b6679fdf7`, the first run past
  the borrow errors of the entry above.
- **Change under test**: D123's identifiers in the monospace face, with
  the font check, the colour separation property test and the sender
  line's view tests.
- **What failed**: `single_range_in_vec_init` on the composer hint's
  `vec![0..address.len()]`, `redundant_closure_for_method_calls` on the
  sender line's `|d, family| d.font_family(family)`,
  `trivially_copy_pass_by_ref` on the property test's `oklab(&Rgb)`, and
  `assert_is_empty` on a view test, which had been turned from
  `assert_eq!` to `assert!(.. .is_empty())` to pre-empt the opposite
  lint.
- **Cause**: pedantic lints the code was not written against, unseen
  while the borrow errors stopped clippy; one of them written in by a
  wrong guess at the lint's direction.
- **Bug**: none.
- **Follow-up**: each written as the lint asks; the next push's check
  confirms it. The kyubi-ui and polls tests passed on the same commit
  (`on-ci.yml` run 50684069917).
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-20, `cargo deny` on the monospace identifiers' landing, slip

- **Check**: `cargo deny` in the clippy job of the landing CI run of
  `ecb4620a6` (the branch's one commit on master `58029c1db`).
- **Change under test**: D123's font check, which made `ttf-parser`
  0.25.1 a dev-dependency of `kyubi-ui`.
- **What failed**: `error[unmaintained]`, RUSTSEC-2026-0192, on
  `ttf-parser`. The crate was locked already, through `gpui-pre`, and
  passes there; the advisory fails only a crate the workspace names
  itself.
- **Cause**: the crate was picked because it was locked and its
  advisories were not read;
  `docs/research/2026-12-18-dependency-audit.md` lists this advisory.
  `check.yml` does not run `just deny`, which builds nothing and passes
  locally with `skrifa` (2026-12-20).
- **Bug**: none.
- **Follow-up**: the check reads the face with `skrifa` 0.44.0, the
  advisory's named alternative, locked through `swash`; the next
  landing's CI checks it.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-20, type check of a row head on one baseline, slip

- **Check**: `check.yml` run 50695803086 at `283708235` (clippy's type
  check of `kyubi-ui`), with the same error in the kyubi-ui test run
  50695811070 and the automation build of screenshot run 50695970872.
- **Change under test**: D125's row head: one line height, offsets from
  the text system's metrics, the time at the right edge.
- **What failed**: `E0308` in `timeline_view.rs`'s `row_frame`: the
  head's offsets were bound to `at`, which shadowed the `at` the frame
  takes from its `RowFrame` and later passes to `when_some`.
- **Cause**: a name reused in a long function, written without
  compiling.
- **Bug**: none.
- **Follow-up**: the offsets are `lowered`; the next push's check
  confirms it.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-20, row head geometry tests held to sub-pixel tolerances, wrong expectation

- **Check**: the kyubi-ui tests, on-ci.yml run 50696572504 at
  `11f377cf3`: 529 passed, 2 failed.
- **Change under test**: D125's row head, by the view tests
  `a_row_head_stands_on_one_baseline_with_the_time_at_its_right_edge`
  and `a_user_id_is_cut_only_where_its_row_has_no_room_for_it`.
- **What failed**: the first found the ID's baseline 0.125 px above the
  name's and the time's 0.0625 px below; the second found a display name
  149 px wide where its text is 148.2 px. Both asked for agreement
  within 0.01 or 0.5 px.
- **Cause**: layout rounds each box's edges to whole pixels, so a margin
  of 1.125 px is drawn as 1 and a width can gain up to a pixel. The
  tests compared drawn boxes as if they were the text's own float
  geometry. The head is right; the expectations were finer than a pixel.
- **Bug**: none.
- **Follow-up**: the tests allow half a pixel for a baseline and one for
  a width, and leave out a row within a pixel of either edge of the
  shrink order, which rounding decides. A misaligned baseline of the
  kind B82 records is several pixels off and still fails.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-20, clippy on the identifier escapes' shell, slip

- **Check**: `check.yml` run 50697944549 at `fa520f451` (clippy of the
  workspace, warnings denied).
- **Change under test**: D124's shell, `workspace::id_draw` and its
  callers.
- **What failed**: `single_range_in_vec_init` on one-element arrays of
  ranges (`&[0..id.len()]`, the reply quote's range and six test
  literals) and `map_unwrap_or` on a style lookup.
- **Cause**: written without compiling; the lint reads `[a..b]` as a
  possible typo for a range of numbers.
- **Bug**: none.
- **Follow-up**: `std::slice::from_ref` for the one-range slices, a
  range helper in the tests, `map_or_else` for the lookup; the next
  push's check confirms it.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, clippy on the identifier escapes' proof, slip

- **Check**: `check.yml` run 50699888214 (clippy, `clippy-root`) at
  `473c467e5`.
- **Change under test**: the verus-prover's body of
  `kyubi-core::id_escape::escape_identifier` and its proof.
- **What failed**: four `semicolon_if_nothing_returned` warnings,
  denied, on the `proof` blocks that ended the branches of the loop's
  `if`.
- **Cause**: a proof block written after the statement it supports, at
  the end of a branch, which the companion's findings of 2026-12-05
  already name.
- **Bug**: none.
- **Follow-up**: `4cf8675bc` states each step about the value the push
  will make, ahead of the push; clippy on `kyubi-core` passed in run
  50700950043.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, a relaxed baseline test let B82 through, wrong expectation

- **Check**: the kyubi-ui view test
  `a_row_head_stands_on_one_baseline_with_the_time_at_its_right_edge`,
  which passed in on-ci run 50702554760 and in the landing of
  `a1d77eb50`.
- **Change under test**: D125's row head on one baseline (bug B82).
- **What failed**: nothing failed, and that was the failure. The owner
  measured the CI screenshot of the same build by ink profile: the user
  ID and the time stood one device pixel below the display name.
- **Cause**: the test compared laid-out boxes plus font metrics, not the
  rows GPUI paints on, and the entry "2026-12-20, row head geometry
  tests held to sub-pixel tolerances" relaxed it to half a pixel for
  layout rounding. That rounding was the bug: a margin of 1.125 px drawn
  as 1 moves a baseline across a device row. The relaxation read a wrong
  result as a wrong expectation.
- **Bug**: B82, reopened.
- **Follow-up**: D126. The test now reads the device row each text's
  baseline is painted on and compares the rows exactly, at scale factors
  1, 1.25, 1.5 and 2 and four text sizes; CI screenshots are measured by
  an ink profile before landing. A tolerance on a check of where text is
  painted is to be justified against the device pixel, not against
  layout rounding.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, type check of a row head painted on one device row, slip

- **Check**: `check.yml` run 50759008156 at `868e63588` (clippy's type
  check of `kyubi-ui`), with the same errors in the kyubi-ui test run
  50759034247.
- **Change under test**: D126's `OnBaseline` element, which paints each
  text of a row head with its baseline on one device pixel row.
- **What failed**: `E0119`, a second `IntoElement` for `OnBaseline`
  beside GPUI's blanket impl for every `Element`; and `E0277` in
  `row_frame`: the head's baseline was bound to `below`, which shadowed
  the elements below the head that the frame takes and later passes to
  `children`.
- **Cause**: the same reused name as the entry "2026-12-20, type check
  of a row head on one baseline", in the same function, and an impl
  written from the custom-element pattern for views without checking the
  locked `element.rs`. Both written without compiling.
- **Bug**: none.
- **Follow-up**: the baseline is `baseline` in both the sender line and
  the frame, and the duplicate impl is gone; the next push's check
  confirms it.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, a row head's time held to the head's edge past its marks, wrong expectation

- **Check**: the kyubi-ui view test
  `a_row_head_paints_one_baseline_row_with_the_time_at_its_right_edge`
  in on-ci run 50760795337 at `15ad24a9b`.
- **Change under test**: D126's row head, painted on one device pixel
  row.
- **What failed**: at scale 1, 16 px a rem and 1600 px wide, row 1's
  time ended 48 px short of the head's right edge. Every baseline row
  compared equal before it.
- **Cause**: the test marks row 1 edited, so its baseline is probed for
  a mark as well as for the time, and the "edited" mark stands after the
  time. D125 puts the time and the marks after it at the right edge, not
  the time alone; the test asked for the time alone.
- **Bug**: none.
- **Follow-up**: the marks' group carries a debug selector; the test
  holds the group's right edge to the head's and the time to the group's
  left edge.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, a row head's marks past its edge in a squeezed centre, bug found

- **Check**: the kyubi-ui view test
  `a_row_head_paints_one_baseline_row_with_the_time_at_its_right_edge`
  in on-ci run 50762228024 at `8a69cede7`.
- **Change under test**: D126's row head, painted on one device pixel
  row.
- **What failed**: at scale 1, 22 px a rem and 640 px wide, row 1's
  marks (107 px) ended 24 px past the head's right edge; the head was
  154 px wide. Every baseline row compared equal.
- **Cause**: at 22 px a rem a 640 px window is 29 text units, less than
  the centre's least width, so the left dock yields (LT-23); its frame
  was still drawn at its full width, empty, and squeezed the centre
  (B84). In a head that narrow the sender line's least width and the
  marks do not fit (B85).
- **Bug**: B84, fixed in the same commit; B85, open.
- **Follow-up**: a yielded dock draws no frame, and a view test holds
  it; `TODO.md` has B85.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, a cut-ID property found no row to cut once yielded docks gave back their width, wrong expectation

- **Check**: the kyubi-ui view test
  `a_user_id_is_cut_only_where_its_row_has_no_room_for_it` in on-ci run
  50763787459 at `924ecf588`.
- **Change under test**: B84's fix: a dock the core hides draws no
  frame.
- **What failed**: the test's closing assertion that its draws hold rows
  that fit and rows that do not; every per-row assertion held.
- **Cause**: its narrowest windows, 700 and 600 px, are under the left
  dock and the centre's least width, so the dock yields. While the
  yielded dock's empty frame still took its width (B84), those windows
  left lines narrow enough to cut an ID; with the frame gone, the centre
  has the whole window and every drawn ID fits. The widths were chosen
  against the bug.
- **Bug**: none new; B84.
- **Follow-up**: the test also draws at 480 and 400 px.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, clippy refused D135's first two commits, a lint and missing fields

- **Check**: `check.yml`'s clippy stage
  (`cargo clippy --workspace --all-targets --all-features`) in runs
  50780047282 and 50782013679 on a branch of its own.
- **Change under test**: D135: `encryption.send_to` registered, and the
  key pool's shown result carrying a shield.
- **What failed**: `clippy::enum_variant_names` on both `SendTo` enums,
  whose variants all end in `Devices`; then E0433 and E0063 in
  `kyubi-matrix`'s `key_pool` unit tests, which named `Shield` without
  its path and built an `Answer::Decrypted` without the new field.
- **Cause**: nothing compiles where the change was written, and the
  struct literals in the module's own tests were not searched for.
- **Bug**: none in shipped code.
- **Follow-up**: `#[expect]` with a reason on both enums, since the
  variants are the setting's values; the tests name the field.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, the settings schema snapshots differed when one package was tested alone, wrong expectation

- **Check**: the kyubi-settings test
  `schema::the_generated_schemas_are_pinned` in on-ci runs 50780072245
  and 50782011298, run as `cargo nextest run -p kyubi-settings`.
- **Change under test**: D135's hand-written `encryption.send_to`
  entries in the four schema snapshots.
- **What failed**: every snapshot, with every object's keys in sorted
  order where the pinned files keep declaration order.
- **Cause**: with `-p` the package's features are resolved alone, and
  the feature of `serde_json` that keeps insertion order, which another
  workspace member turns on, is off. CI's test job builds the whole
  workspace.
- **Bug**: none.
- **Follow-up**: run the test with `--workspace` and a package filter.

### 2026-12-21, `just deny` on the escaped characters' names, slip

- **Check**: `just deny`, run locally before the commit that adds the
  dependency (it builds nothing).
- **Change under test**: D130's tooltip names, which made
  `unicode_names2` 4.0.0 a dependency of `kyubi-ui`.
- **What failed**: `build-script-not-allowed` on `unicode_names2`, and
  its licence `Unicode-DFS-2016`, which the allow list lacks.
- **Cause**: the crate's licence was read before it was added, but not
  whether it has a build script; `deny.toml` lists every crate allowed
  one. Its `build.rs` only generates the name tables from the Unicode
  data the crate ships and reaches no network or tool.
- **Bug**: none.
- **Follow-up**: `deny.toml` allows its build script and the licence for
  this crate alone, with the reasons; [dependencies.md](dependencies.md)
  records both. `just deny` passes both workspaces.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, clippy of identifiers that wrap whole, slip

- **Check**: clippy in `check` run 50780494755 at `17704dad5`, and the
  build of on-ci run 50780521668 (`kyubi-ui` and `kyubi-media` tests),
  which never reached a test.
- **Change under test**: D130's tooltip names and whole-identifier
  wrapping in `kyubi-ui`.
- **What failed**: seven warnings, denied: six `unused_qualifications`
  in `navigator_view.rs`, whose `gpui::Div` paths the new `Div` import
  made redundant, and `needless_pass_by_value` on the timeline dialog's
  answers, which the change iterated by reference.
- **Cause**: the code was written without a local clippy run (D93), and
  the file's existing qualified paths were not searched when the import
  was added.
- **Bug**: none.
- **Follow-up**: the paths use the import, and the dialog consumes its
  answers; the next push's `check` reads them.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, a cut identifier held to the hint's whole width, wrong expectation

- **Check**: the kyubi-ui view test
  `the_composer_s_hint_never_splits_an_identifier` in on-ci run
  50782277867 at `85588f5ff`; the other 603 tests passed.
- **Change under test**: D130's whole-identifier wrapping in the
  composer's hint.
- **What failed**: at a 400 px window the own user ID's localpart was
  cut, and the test asked that the identifier's box then be as wide as
  the hint; it was narrower.
- **Cause**: the identifier is a word with the space after it, so a word
  that fills a line leaves the identifier the line less that space. The
  layout was right; the test forgot the space.
- **Bug**: none.
- **Follow-up**: a cut identifier must start its line and end at most
  one character's width short of the hint's right edge.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, Kani on the words of a wrapped text lost its runner, bound too wide

- **Check**: `kani.yml` run 50780577995, dispatched for
  `id_words::model_check::words_cover_the_text_and_never_cut_an_identifier`
  in `kyubi-media`.
- **Change under test**: D130's word splitter, `id_words`, and its
  harness.
- **What failed**: the harness step was cancelled after about an hour
  with no verdict, and the job hung in its closing step: the runner was
  lost, as §9 of testing-and-automation.md records for wide bounds
  before.
- **Cause**: the first bound, texts of up to five characters from an
  alphabet of eight built in a symbolic `String`, was not tried smaller
  first.
- **Bug**: none known; the harness gave no answer.
- **Follow-up**: up to four characters from an alphabet of six, run
  50793885551, had no verdict after 45 minutes and was cancelled. The
  harness is replaced by an exhaustive unit test of the same property
  over every text of up to five characters of the eight, and §9 lists
  `id_words` among the code Kani does not cover, with why.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, clippy's doc_markdown on a face's name, slip

- **Check**: the `check` workflow's clippy job, run 50801657767 at
  `a550ae0`.
- **Change under test**: D133's emoji faces: the shell side in `e531e6f`
  and the draft spec of component 50 in `a550ae0`.
- **What failed**: `clippy::doc_markdown` (pedantic, denied by
  `build.warnings`) on "OpenMoji" in three doc comments of
  `kyubi-core::emoji`. The build stopped there, so `kyubi-ui` and
  `kyubi-settings` were not reached; their doc comments name OpenMoji
  and COLRv0 too and would have failed the same way.
- **Cause**: clippy takes a word with two capitals and a lower-case
  letter for an identifier wanting backticks. Both are proper names in
  prose.
- **Bug**: none.
- **Follow-up**: both names join `doc-valid-idents` in `clippy.toml`.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, clippy's pedantic lints in the emoji shell, slip

- **Check**: the `check` workflow's clippy job, run 50802179807 at
  `02e6b44`.
- **Change under test**: D133's shell side, `kyubi-ui::emoji`.
- **What failed**: `trivially_copy_pass_by_ref` on `family(&Face)`, and
  `assert_is_empty` on five test assertions of the form
  `assert!(….is_empty())`. Everything type-checked.
- **Cause**: written without a local clippy run (D93); the core's `Face`
  is `Copy`, and the house lint set prefers `assert_eq!` so a failure
  shows the value.
- **Bug**: none.
- **Follow-up**: `family` takes `Face` by value; the tests compare with
  an empty list.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, the revised emoji spec did not parse, slip

- **Check**: `cargo verus verify -p kyubi-core` and verusfmt 0.7.4,
  through `on-ci.yml` on `ci/emoji-spec`, runs 50809042986 and
  50809047643 at `b4fdd44`.
- **Change under test**: the revised spec of component 50, emoji
  presentation, with the argument `kind: TextKind` (EP-8).
- **What failed**: both stopped at a parse error in `emoji.rs`:
  `expected =>` at a `TextKind::Prose,` line inside `spec_face`'s
  `match setting`.
- **Cause**: the new argument was put into the lemmas' calls of
  `spec_char_faces` by a pattern over lines that begin with twelve
  spaces and `EmojiSetting::`, which also matched the three arms of
  `spec_face`'s `match`. Nothing local parses a `verus!` body (D93).
- **Bug**: none.
- **Follow-up**: the three lines taken out of the `match`; every other
  match of the pattern checked to be a call's argument.
- **Model**: `claude-opus-5-5`, in Claude Code, as the verus-specifier.

### 2026-12-21, clippy's ptr_arg on the emoji proof's helpers, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets --all-features`
  through `on-ci.yml` on `ci/emoji-spec`, run 50817152327 at `c9b9a16`.
- **Change under test**: the first proof of component 50, emoji
  presentation: the body of `emoji_runs` and its private helpers in
  `kyubi-core::emoji`.
- **What failed**: `clippy::ptr_arg` (on by default, denied by
  `build.warnings`) on `holds_mark`, `cluster_end` and
  `cluster_is_flag`, which took `&Vec<EmojiChar>` where a slice will do.
- **Cause**: the private helpers copied the public function's argument
  type, which the frozen signature fixes; nothing local runs clippy
  (D93).
- **Bug**: none.
- **Follow-up**: `d2305fa`: the helpers take `&[EmojiChar]`, and
  `emoji_runs` passes `text.as_slice()`; clippy clean in runs
  50820264982 and 50821283405.
- **Model**: `claude-opus-5-5`, in Claude Code, as the verus-prover.

### 2026-12-21, emoji branch fails to resolve on gpui 0.3.0, conflict

- **Check**: `cargo clippy -q -p kyubi-ui --all-targets` in the cloud
  container, on a trial merge of `origin/master` at `1809115` into the
  emoji branch, before landing.
- **Change under test**: D133's shell in `kyubi-ui`, which asked for
  `unicode-properties` `^0.1.5`.
- **What failed**: dependency resolution: `gpui_platform_web` 0.3.0,
  which D137 brought in through `gpui_platform`, requires
  `unicode-properties = "=0.1.3"`.
- **Cause**: two branches changed the dependency graph at once; the
  merge of the lockfile was clean as text and wrong as a graph, and
  `land.py` merges without resolving.
- **Bug**: none.
- **Follow-up**: the workspace asks for `0.1.3` (same API, Unicode
  16.0.0); `docs/dependencies.md` and §50's inputs say why. Clippy and
  `kyubi-ui`'s emoji tests clean afterwards.

### 2026-12-21, the end-to-end test of SAS with a peer device timed out once, unknown

- **Check**: the end-to-end test
  `e2ee::sas_verification_between_a_peer_device_and_kyubi_ends_trusted`,
  in the `e2e` job 156837694474 of landing run 50819309863 on Linux.
- **Change under test**: `f161ee0d4`, D130's identifier escapes and
  whole-identifier wrapping in `kyubi-ui`, which no end-to-end test of
  verification reaches.
- **What failed**: the test timed out "waiting for the incoming
  request": kyubi's side never saw the peer device's verification
  request.
- **Cause**: found on 2026-12-22: matrix-sdk drops a request whose
  sending device it has not stored yet (Q247). Landed again unchanged,
  as AGENTS.md allows once for a test the change cannot reach, the same
  test passed (`1d8ad1557`).
- **Bug**: none known.
- **Follow-up**: the [TODO.md](../TODO.md) item on this test's timeout.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, clippy of a row's notes, slip

- **Check**: clippy in `check` run 50839514738 at `602918671`, and the
  build of on-ci run 50839549590 (`kyubi-ui` tests), which never reached
  a test.
- **Change under test**: D138's row notes as icons and the time last, in
  `kyubi-ui`.
- **What failed**: four warnings, denied: an `unused_qualifications` on
  `gpui::Context` in `row_notes.rs`, and in its view tests
  `unnecessary_wraps` on a fixture returning `Option`, `type_complexity`
  on the expected notes' table and `map_unwrap_or`.
- **Cause**: the code was written without a local clippy run (D93), and
  the pedantic lints that recur were not scanned for before the push.
- **Bug**: none.
- **Follow-up**: `Context` is imported, the fixture returns the source,
  the table's element has a type alias and the fold is `map_or_default`;
  the next push's `check` reads them.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, cargo deny on matrix-sdk 0.20.0, upstream

- **Check**: `cargo deny` (the `deny` recipe) in the clippy job
  156977561284 of a landing run on Linux, at `23b2c98ef`.
- **Change under test**: D138's row notes, merged with master at
  `1809115d4`; neither changed a dependency.
- **What failed**: six advisories published against the locked
  `matrix-sdk` and `matrix-sdk-crypto` 0.20.0, RUSTSEC-2026-0699 to
  RUSTSEC-2026-0704, among them a homeserver injecting a master signing
  key during verification and messages sent unencrypted in a new
  encrypted room; all patched in 0.20.1.
- **Cause**: the advisory database gained them after master's last run;
  the defects are matrix-rust-sdk's.
- **Bug**: none in kyubi.
- **Follow-up**: every matrix-sdk crate moves to 0.20.1 in the lockfile
  ([dependencies.md](dependencies.md)), landed before D138.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, the User-Agent test's matrix-sdk pin, slip

- **Check**: the end-to-end test
  `wire::pinned_user_agent_equals_the_sdk_source_literal`, in the `test`
  job 156992274014 of a landing run on Linux, at `fe5dadba6`.
- **Change under test**: the move of every matrix-sdk crate to 0.20.1
  (`67cad4c5b`), with D138 after it.
- **What failed**: the test pins the exact matrix-sdk version it reads
  the User-Agent literal from, and found 0.20.1 where it expected
  0.20.0; the other 1430 tests passed.
- **Cause**: the bump was made without searching the tests for the old
  version. The pin is deliberate (D23): a new SDK release must be read
  before its literal is trusted. The literal is `matrix-rust-sdk` in
  0.20.1 as in 0.20.0 (`src/http_client/native.rs` L242).
- **Bug**: none.
- **Follow-up**: the pin and the three documents that name the version
  say 0.20.1, in the bump's commit.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, a focused Verus run of `kyubi-core` stopped by warnings denied, wrong check

- **Check**: Verus, `cargo verus focus -p kyubi-core` on the `theme`
  module, on-ci run 50816289642 (`setup=verus`).
- **Change under test**: `c67e8bb21` on `ci/theme-contrast-proof`, the
  body and proof of `contrast_findings` (component 37).
- **What failed**: "warnings are denied by `build.warnings`
  configuration", over 2,019 warnings, before Verus reported anything.
- **Cause**: the command left out `CARGO_BUILD_WARNINGS=warn`, which
  `just verus` sets because `missing_docs` fires on the methods `verus!`
  adds to `pub` enums (Q56); on-ci's environment denies warnings.
- **Bug**: none.
- **Follow-up**: the run again with `CARGO_BUILD_WARNINGS=warn`, on-ci
  50817150292, passed.
- **Model**: `claude-opus-5-5`, in Claude Code, as the verus-prover.

### 2026-12-21, clippy's `semicolon_if_nothing_returned` on a proof block ending `check_surface`, slip

- **Check**: clippy (pedantic) of `kyubi-core` with all targets, on-ci
  run 50817773562 (`setup=gui`).
- **Change under test**: `c67e8bb21` on `ci/theme-contrast-proof`, the
  body and proof of `contrast_findings` (component 37).
- **What failed**: `semicolon_if_nothing_returned` at the `proof { }`
  block that ended the private `check_surface`, under warnings denied.
- **Cause**: the erased `proof` block is the function's last expression;
  the same slip as the earlier entries on proof blocks that end a
  function or a branch.
- **Bug**: none.
- **Follow-up**: `1175e42ea` states the last step about the value the
  last `check` will make, ahead of it, so the function ends on the call;
  clippy passed in on-ci 50818905245. Landed in the proof's commit.
- **Model**: `claude-opus-5-5`, in Claude Code, as the verus-prover.

### 2026-12-21, an account's hollow presence dot read for its fill alone, wrong expectation

- **Check**: nextest, `kyubi-ui`'s
  `workspace::view_tests::identity::no_account_takes_a_colour_from_its_place`,
  on-ci run 50814670252 (`setup=gui`).
- **Change under test**: `a4b9fc1f6`, the shell of D140 (an account in
  its identity colour or neutral, never by its place).
- **What failed**: with a new-tab panel in front of the third account's
  only panel, the account rail's presence dot over `rail-<p>-3-presence`
  held only the background colour, not the account's identity colour.
- **Cause**: the test's. While every panel of an account is behind other
  tabs the dot is hollow: its colour is on the edge around the fill,
  which the selector did not name. The drawing was right.
- **Bug**: none.
- **Follow-up**: the edge carries its own selector,
  `rail-<p>-<n>-presence-edge`, and the test reads the dot's fill and
  edge together.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, D140's colour test never drew a tab's account avatar, wrong setup

- **Check**: nextest, `kyubi-ui`'s
  `workspace::view_tests::identity::no_account_takes_a_colour_from_its_place`,
  on-ci run 50824986783 (`setup=gui`).
- **Change under test**: `2c2ab0696`, D140's docs and the presence dot's
  edge selector.
- **What failed**: the test's last assertion, that every account element
  was drawn at least once: `tab_account_avatar` never was.
- **Cause**: the test's. It opened the second account's room from the
  first account's timeline, which was alone in the centre, so the room
  landed in a new group to its right (LT-16) and no group held two
  accounts' tabs. A tab shows its account's avatar only in such a group.
- **Bug**: none.
- **Follow-up**: every room opens from the navigator, so the first two
  share its target group.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, D141's solid frame looked for as one bordered quad, wrong expectation

- **Check**: nextest, `kyubi-ui`'s
  `workspace::view_tests::identity::the_focused_frame_is_one_quiet_solid_pixel`,
  on-ci runs 50838702130 and 50840874809 (`setup=gui`).
- **Change under test**: `be4abb284`, the focused panel's frame one
  quiet solid pixel (D141).
- **What failed**: no painted quad over the focused group's bounds had
  border widths, so the frame was "not drawn". The screenshots of the
  same commit (on-ci 50838692863) showed it drawn, solid and quiet.
- **Cause**: the test's. gpui-pre 0.3.14's `Window::insert_quad`, like
  gpui 0.3.0's, draws a plain border (square corners, solid, opaque) as
  four quads of the border's colour as background over the whole bounds,
  each clipped by its content mask to one edge's strip; only the dashed
  border of D128 stayed one quad with border widths, which the test had
  read.
- **Bug**: none.
- **Follow-up**: the test reads the four strips: their background in the
  frame's colour, each mask one device pixel thick, solid.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, clippy refused single-letter names in D141's frame test

- **Check**: `just land`'s CI, the clippy stage (ubuntu-26.04) on the
  landing commit `34689c246`, job 156975347042.
- **Change under test**: D140 and D141 together, rebased on gpui 0.3.0
  (D137).
- **What failed**: `clippy::many_single_char_names` (pedantic, warnings
  denied) in `the_focused_frame_is_one_quiet_solid_pixel`: five
  single-letter bindings in scope, the frame's, room's and border's
  channels and the weight.
- **Cause**: the test's names. No run before the landing ran clippy on
  the test: the CI test runs on the branch build tests without clippy,
  and the branch's `check.yml` runs only on a push of the branch itself.
- **Bug**: none.
- **Follow-up**: the bindings have names. Push the branch, so
  `check.yml` lints it, before landing a test written after the last
  push.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, `outage::a_wake_brings_an_offline_account_back_before_its_delay` again, flake

- **Check**: the same end-to-end test, the `e2e` job 157044545493 (mock
  tier) of landing run 50878691541 on `ci/landing` at `f16654168`: 29 of
  30 passed.
- **Change under test**: the workspace requirements of the matrix-sdk
  family raised to 0.20.1 and documents; the lockfile is master's, so
  the built graph is the one master's landing tested.
- **What failed**: "no Syncing within 20s: []" at `outage.rs:136`, the
  message of the entries of 2026-12-19 and 2026-12-20.
- **Cause**: inferred, as there: the order D111 leaves open.
- **Bug**: none new; the open limit of B2's remainder.
- **Follow-up**: landed again unchanged but for this entry, as AGENTS.md
  allows once; a second failure would be treated as real.
- **Model**: none; the test's code predates this change.

### 2026-12-21, the faces test fails on the first OpenMoji rename, wrong cause

- **Check**: `cargo test -p kyubi --test faces` through `on-ci.yml` on
  Windows, run 50891499752.
- **Change under test**: B93's first fix, which renamed only OpenMoji's
  style from "Color" to "Regular".
- **What failed**: "OpenMoji" still did not resolve through DirectWrite.
- **Cause**: DirectWrite finds a face by its weight-width-slope family,
  name 21, which the release sets to "OpenMoji Color"; the style was not
  what it read.
- **Bug**: B93 (not fixed by that commit).
- **Follow-up**: the script drops names 21 and 22 as well.
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-21, a second device's verification request timed out once, unknown

- **Check**: the end-to-end test
  `e2ee::a_second_device_verified_by_the_first_reads_old_messages`, in
  the `e2e` job 157146473802 of landing run 50908343904 on Linux, at
  `a2f7d7901`.
- **Change under test**: D142, which changes the landing script, its
  workflow and documents, on matrix-sdk 0.20.1. It builds nothing the
  test runs; the same job had passed on the commit below it.
- **What failed**: the test timed out after 60 s "waiting for the
  request at the first device": the first device never saw the second
  one's verification request. The other 37 tests of the tier passed.
- **Cause**: most likely that of the SAS test with a peer device, which
  failed the same way earlier the same day (job 156837694474, above),
  before the move to 0.20.1, and whose cause was found on 2026-12-22:
  matrix-sdk drops a request whose sending device it has not stored yet
  (Q247).
- **Bug**: none known.
- **Follow-up**: landed again once with only this record and the TODO
  item's change added. The [TODO.md](../TODO.md) item on the other
  test's timeout now names both.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-21, `outage::a_recovered_account_starts_its_delays_over` a third time, unknown

- **Check**: the end-to-end test
  `kyubi-e2e::it outage::a_recovered_account_starts_its_delays_over`,
  mock tier, in the `test (windows-2025)` job 157195324601 of a landing
  run, at `a0e524dbd`.
- **Change under test**: D142 again, which builds nothing the test runs.
- **What failed**: "back after 1.3707591s, as from a count that did not
  start over"; the test allows 1.2 s. The other 1454 tests passed.
- **Cause**: not shown. The two entries of 2026-12-20 infer a slow
  runner and the test's fixed 500 ms wait.
- **Bug**: none known.
- **Follow-up**: `TODO.md`, "The end-to-end test
  `outage::a_recovered_account_starts_its_delays_over` failed three
  times"; landed again with only this entry and that item changed. It is
  the third landing this test has stopped, each of a change it cannot
  reach.
- **Model**: `claude-opus-5-6`, in Claude Code, for this entry.

### 2026-12-22, `picture::tests::a_thumbnail_is_decoded_when_drawn` at 50 iterations, wrong check

- **Check**: `just land`'s CI, the `test-ui` job (ubuntu-26.04) on the
  landing commit `b95f5c520`, job 157225969334, with `ITERATIONS=50`.
- **Change under test**: D143, raster images drawn one pixel to one
  device pixel, merged with master at `cf528a001`.
- **What failed**: "nothing yet" at `picture.rs:288` on seed 1; seed 0
  passed.
- **Cause**: the test's. The thumbnail cache is thread-local, and GPUI
  runs every iteration of a `#[gpui::test]` on the same thread, so the
  second iteration found the first one's thumbnails decoded. The
  branch's CI runs had one iteration each.
- **Bug**: none; the app draws on one thread for its whole life.
- **Follow-up**: the test empties the cache when it starts. Run a new
  `#[gpui::test]` that reads a thread-local or a static with
  `ITERATIONS` above 1 before landing.
- **Model**: the commit's `Co-Authored-By` trailer names it, in Claude
  Code.

### 2026-12-21, clippy on the test of a window's own settings, slip

- **Check**: clippy, the `check` run 50917966796 on a branch of its own
  at `3b86e7e`.
- **Change under test**: settings read in their own profile (D145).
- **What failed**: `assertions_on_result_states` on
  `assert!(switched.is_ok())` in a new view test.
- **Cause**: the crates were type-checked and tested before the push,
  not linted.
- **Bug**: none.
- **Follow-up**: `expect` in the next commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `session_tests::a_login_goes_into_the_windows_profile` on Windows, wrong check

- **Check**: view test; `just land`'s CI, the `test-ui` job
  (windows-2025) on the landing commit `7f8746a2d`, job 157247130514,
  with `ITERATIONS=50`.
- **Change under test**: settings read in their own profile (D145).
- **What failed**: on seed 1, the login into the default profile was
  answered with "network.require_tor is on". Linux passed 50 iterations
  in 156 s.
- **Cause**: the test's. Its homeserver was a closed loopback port,
  whose connection the SDK retries; on Windows that outlasted the test's
  wait of 10 s, which then read the status of the login before.
- **Bug**: none.
- **Follow-up**: the same commit gives the logins an `http:` homeserver,
  which the core refuses before anything connects, clears the status
  before each and fails if a login has not ended.

### 2026-12-21, clippy's semicolon_if_nothing_returned on the settings search proof, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets --locked` in the
  cloud container.
- **Change under test**: the first proof of component 55, settings
  search: the body of `settings_listed` in
  `kyubi-core::settings_search`, not committed yet.
- **What failed**: `clippy::semicolon_if_nothing_returned` (pedantic) on
  a `proof` block that ended an `if`.
- **Cause**: the proof of a step stood after the statement it supports;
  [verus.md](implementation/verus.md#findings-of-2026-12-05) says to put
  it before.
- **Bug**: none.
- **Follow-up**: the lemma is called before the push, in the commit that
  adds this entry; clippy clean.
- **Model**: `claude-opus-5-6`, in Claude Code, as the verus-prover.

### 2026-12-21, four kyubi-ui tests on the settings editor's first full build, slip

- **Check**: `cargo test -p kyubi-ui --lib --locked` in the cloud
  container.
- **Change under test**: the rebuilt settings editor (D150), not
  committed yet.
- **What failed**: two keymap tests, on a `space` binding in the
  editor's rows; the drift test, on two actions no key reaches; and one
  of the change's own tests, which expected a setting's origin to be
  named twice.
- **Cause**: `space` begins the presets' sequences, so no view may bind
  it alone; `SelectSection` and `Set` take arguments and were not in the
  test's list of actions without a key; the fourth test's expectation
  was wrong.
- **Bug**: none.
- **Follow-up**: the binding is gone (`enter` switches a checkbox), the
  two actions are listed with what reaches them, and the notes name an
  origin once.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-21, clippy on the rebuilt settings editor, slip

- **Check**: `cargo clippy --all-targets --locked` over `kyubi-ui` and
  the crates it changed with, in the cloud container.
- **Change under test**: as above.
- **What failed**: `single_match_else`, `redundant_closure` and
  `cloned_ref_to_slice_refs`, once each.
- **Cause**: style slips.
- **Bug**: none.
- **Follow-up**: fixed before the commit; clippy clean.

### 2026-12-21, clippy on the first draft of `room_order`, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets` with warnings
  denied, through `on-ci.yml` on Linux, run 50914519986, job
  157167442257. The job itself passed, since its command went on after
  clippy to rustdoc and verusfmt.
- **Change under test**: the draft of component 70's specification
  (D175), applied to the branch's head as a patch, before it was
  committed.
- **What failed**: `unused_imports` on `TreeRoom` in
  `crates/kyubi-core/src/room_order.rs`.
- **Cause**: only specification functions name the type, and the plain
  build erases them, so the import belongs under `cfg(verus_only)`. The
  Verus run of the same draft (50914460551) accepts it either way.
- **Bug**: none.
- **Follow-up**: the import moved under `cfg(verus_only)` before the
  spec was frozen in `e4d9162df`; clippy passed there (run 50915496367).
- **Model**: `claude-opus-5-6`, as the verus-specifier, in Claude Code.

### 2026-12-21, verusfmt on the revised draft of `room_order`, slip

- **Check**: `verusfmt --check` 0.7.4, through `on-ci.yml` on Linux, run
  50920227745. Clippy, the plain build and rustdoc passed before it in
  the same run.
- **Change under test**: the draft of component 70's specification as
  revised after its audit, applied to the branch's head as a patch.
- **What failed**: the layout of one `seq![..]` in `room_order.rs`,
  which fits on one line.
- **Cause**: verusfmt is not installed on the machine the draft was
  written on.
- **Bug**: none.
- **Follow-up**: laid out as verusfmt has it before the commit; the
  frozen text passed (run 50921284381).
- **Model**: `claude-opus-5-6`, as the verus-specifier, in Claude Code.

### 2026-12-22, `room_list::rl20_the_strip_holds_through_a_replacement_in_two_batches`, wrong check

- **Check**: the unit test of that name in `kyubi-matrix`'s
  `tests/room_list.rs`, run as
  `cargo test -p kyubi-matrix --test it -- room_list` in a cloud
  container.
- **Change under test**: the bodies of `room_list` for the tab of direct
  messages (D176), before their proof.
- **What failed**: `nav_tabs(&[])` gave the Rooms tab and the tab of
  direct messages, and the test expects the Rooms tab alone. The other
  28 tests passed.
- **Cause**: the assertion is older than D176, by which RL-10 has two
  pinned tabs; it held only on the stub. The commit that moved the other
  expectations of the file to two pinned tabs (`3b0d8b72`) missed it.
- **Bug**: none.
- **Follow-up**: the expectation is to be `[Tab::Outside, Tab::Direct]`,
  and the test's comment to say two pinned tabs. Left to the session
  that has the shell's part of D176 in hand, which was told; done in
  `b3cc5a31`.
- **Model**: not known to this entry's author; the bodies are
  `claude-opus-5-6`'s, as the verus-prover, in Claude Code.

### 2026-12-22, clippy and rustdoc on the bodies of `room_order`, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets` and
  `cargo doc -p kyubi-core --no-deps` with warnings denied, in a cloud
  container.
- **Change under test**: component 70's bodies and proofs, before they
  were committed.
- **What failed**: `semicolon_if_nothing_returned` at three `proof`
  blocks that end a branch, in `room_order/sorting.rs` and
  `room_order/walk.rs`; and rustdoc's "redundant explicit link target"
  at two links to `tree_rows` in `room_order.rs`.
- **Cause**: the first is the clash of clippy and verusfmt that
  [verus.md](implementation/verus.md) names. The second came with
  importing `tree_rows` for the body, which made the full paths in the
  frozen comments redundant.
- **Bug**: none.
- **Follow-up**: the two modules carry the `expect` that `room_tree.rs`
  has, and the body calls `room_tree::tree_rows` by its path. Both pass.
- **Model**: `claude-opus-5-6`, as the verus-prover, in Claude Code.

### 2026-12-22, the workspace's tests after the review's fixes, slip

- **Check**: `cargo nextest run --workspace` through `on-ci.yml` on
  Linux, run 50943762714: 1481 of 1484 passed.
- **Change under test**: `67a9ccdc`, the navigator's sort, rows, direct
  messages and create or join dialog.
- **What failed**: `inventory::inventory_rows_name_code_that_exists` in
  `kyubi-e2e`, and two tests of `kyubi-ctl`'s focus part,
  `snapshot_narrows_to_a_subtree_a_depth_and_a_part` and
  `the_focus_part_names_an_open_dialog_and_blocks`.
- **Cause**: egress row 49 put an enum variant in code font, which the
  test reads as a function's path; and the fake app's navigator had the
  new dialog open in every test, so one with no dialog was blocked. The
  machine the change was written on cannot link `kyubi-ctl`.
- **Bug**: none.
- **Follow-up**: this entry's commit words the row in prose and opens
  the fake dialog only for the test of dialogs. Run 50946509321, 1490 of
  1491 passed, failed `the_focus_part_names_an_open_dialog_and_blocks`
  once more: the two dialogs were expected in the wrong order.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the live-app tests after the tab of direct messages, wrong check

- **Check**: `just e2e --tier gui` through `on-ci.yml` on Linux, run
  50943765961: 9 of 11 passed.
- **Change under test**: `67a9ccdc`, whose navigator has a pinned tab of
  direct messages (D176).
- **What failed**:
  `two_accounts_send_read_and_pool_keys_in_their_own_panels` timed out
  waiting for the space's tab, and
  `verification_with_a_peer_user_runs_through_the_panels_named_actions`
  waiting for a direct room on the tab of rooms outside spaces.
- **Cause**: both rest on one pinned tab: the space at place two, and
  the direct room among the rooms outside spaces.
- **Bug**: none.
- **Follow-up**: this entry's commit counts two pinned tabs and looks
  for the direct room on its own.

### 2026-12-22, two tests after the image previews, wrong check

- **Check**: `cargo nextest` over the seven crates the change touches,
  through `on-ci.yml` on Linux, run 50936797286: 1,192 of 1,194 passed.
- **Change under test**: the image previews (D190) merged with the image
  branch (D143).
- **What failed**: `golden_tests::a_timeline_panel_is_pinned`, whose
  snapshot lacked the new field `image`; and
  `sized::tests::a_large_photo_is_shrunk_to_its_side`, which asked for
  one even tone of lines averaged five columns at a time, where a square
  holds two or three dark ones.
- **Cause**: the snapshot had not been written again, and the test's
  numbers were wrong. Neither had been run before the push.
- **Bug**: none.
- **Follow-up**: the snapshot holds the field; the shrink now averages
  whole squares down to less than twice the target, and the test's photo
  is averaged over an even count of lines.

### 2026-12-21, the spaces module's test of where its actions are meant for, on narrower predicates

- **Check**: `cargo test -p kyubi-feature-spaces --test it`,
  `app::only_the_opening_action_is_meant_for_the_navigator`, in a cloud
  checkout.
- **Change under test**: D165, which narrows the `when` of the nine
  actions that answer a question of the space browser to the browser
  while it asks.
- **What failed**: the assertion that every action of the module is
  meant for an idle browser.
- **Cause**: the test stated the old rule. The browser installs its own
  module's handlers whatever their `when` says (`browser_keeps`), so
  only the palette changes.
- **Bug**: none.
- **Follow-up**: the test names the nine and checks that they are meant
  for a browser that asks.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-21, clippy of the log table's sort, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets` through
  `on-ci.yml`, run 50922069935.
- **Change under test**: the proofs of LO-1 to LO-8 and LR-13, on the
  scratch branch `ci/log-order-proof`.
- **What failed**: `semicolon_if_nothing_returned` on a branch of
  `log_order.rs` that ended in a `proof` block.
- **Cause**: the lint reads the erased block as the branch's value;
  `docs/implementation/verus.md` already says so (2026-12-05).
- **Bug**: none.
- **Follow-up**: the `proof` block stands after the branch, in the
  commit that lands the proofs.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, clippy and a view test of the log table, slips

- **Check**: `cargo clippy --workspace --all-targets` and
  `cargo test -p kyubi-ui`, in a cloud session.
- **Change under test**: the log viewer as a table (D155), uncommitted.
- **What failed**: `kyubi-ctl` did not compile, since its rendering of
  the `log` model still named `revealed`; `format_push_string` twice in
  `log_view.rs` and `manual_assert_eq` in `log_order_tests.rs`; and
  `a_record_dropped_between_polls_leaves_the_list` expected a range to
  end at 4101 where 4102 is right.
- **Cause**: a field changed in the protocol crate without a search for
  its readers; the expected number was counted without the poll that ran
  in between.
- **Bug**: none.
- **Follow-up**: all fixed in the commit that adds this entry.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the log table's height test, merging D155 into D161, slip

- **Check**: `the_log_gives_the_dock_its_height_once`, a view test, with
  `cargo test -p kyubi-ui --lib` in a cloud session.
- **Change under test**: the merge of the log table (D155) into the
  menus and docks (D160, D161).
- **What failed**: the bottom dock was 12 lines high where 16 were
  expected.
- **Cause**: both changes had met the dock of four lines. B110's fix
  started it at 12 lines, and D155 raises only a dock of the least size.
- **Bug**: none.
- **Follow-up**: the dock starts at 16 lines, in the design's table too.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the walk's short tests under `cargo test`, flake

- **Check**: `the_navigator_filter_takes_focus_only_from_the_navigator`,
  a view test, with `cargo test -p kyubi-ui --lib` in a cloud session.
- **Change under test**: the same merge.
- **What failed**: it failed in one run of many, and its message was not
  kept. The walk's short tests, started together, then failed in 11 of
  40 runs: the settings directory did not exist.
- **Cause**: `walk_tests.rs` named a run's settings directory after the
  process and a counter each thread kept for itself, so two tests of one
  process removed each other's directory. nextest gives each test a
  process, so CI never met it.
- **Bug**: none; the fault was the tests'.
- **Follow-up**: the process shares one counter; 40 runs of 40 pass.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `every_view_meets_the_accessibility_contract` on Windows after the log dock grew, wrong expectation

- **Check**: the trial job `gui-windows` of the log table's landing, run
  51005179167, which blocks nothing.
- **Change under test**: the log viewer's 16-line dock (D155).
- **What failed**: the press on `appearance.mode` in the settings panel
  matched no element.
- **Cause**: the test opens the log below the settings and then presses
  a setting. The taller dock leaves the settings too little of the
  runner's small window to draw that row, and the list draws only the
  rows in view. Linux's window is larger.
- **Bug**: none.
- **Follow-up**: the test closes the bottom dock before it goes on.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, rustdoc on the module that creates rooms, slip

- **Check**: `cargo doc` in the `clippy` job of the navigator's landing,
  run 51012164022.
- **Change under test**: the navigator's create or join dialog (D177).
- **What failed**: `rustdoc::private-intra-doc-links`, twice: the module
  documentation of `kyubi-matrix`'s `account::new_room` linked to two
  functions that are not public.
- **Cause**: rustdoc was not run before the landing, only clippy, whose
  lints do not include rustdoc's.
- **Bug**: none.
- **Follow-up**: the names are plain code now, and `cargo doc` was run
  over the workspace before the next attempt.

### 2026-12-21, `verusfmt --check` on the row readers' first proof, slip

- **Check**: `verusfmt --check` (lint), in `check` run 50928128624 on
  the pushed branch.
- **Change under test**: `8e7c1d1`, the bodies and the first proof of
  `kyubi-core::readers` (D185).
- **What failed**: the layout of one clause.
- **Cause**: the proof was written in a cloud container, which has no
  `verusfmt`; clippy and Verus passed the same commit.
- **Bug**: none.
- **Follow-up**: `a961c32`, with the tool's own layout.

### 2026-12-22, clippy on a new test of D156, slip

- **Check**: `cargo clippy --all-targets` in the cloud thread's
  container.
- **What failed**: `redundant_closure_for_method_calls` in
  `verification_tests.rs`.
- **Cause**: a closure around `to_string`.
- **Bug**: none.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `ctl::snapshot_as_aria_text_is_ascii_and_names_refs`, slip

- **Check**: the unit test in `kyubi-ctl`, on Linux, `on-ci.yml` run
  50932433991: 1,458 of 1,459 passed.
- **Change under test**: automation protocol 38, a row's `readers`
  (D185).
- **What failed**: the two rows' text now has `[readers=1]`, which the
  expected text left out.
- **Cause**: the fixture was given readers and the expectation was not
  changed with it. The cloud container cannot link `kyubi-ctl`, so the
  test first ran on CI.
- **Bug**: none.
- **Follow-up**: this entry's commit has the text.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-21, two keymap tests still held `secondary-0` free, wrong check

- **Check**: `kyubi-ui`'s
  `keymap::tests::the_kyubi_preset_has_the_chords_of_d119` and
  `the_kyubi_preset_has_the_digit_chords_of_d119`, in a local run of the
  library suite in a cloud checkout on Linux.
- **Change under test**: the interface zoom (D170), which binds
  `secondary-0` to `app::ResetZoom`.
- **What failed**: both asserted that no row binds `secondary-0`.
- **Cause**: D119 kept the key free for exactly this action, and the
  tests held it to that; the change did not look for them first.
- **Bug**: none.
- **Follow-up**: the assertions gave way to
  `every_preset_has_the_zoom_keys_and_nothing_else_takes_them`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, clippy on the zoom's profile test, slip

- **Check**: clippy, the `check` run on a branch of its own at
  `640059e8`.
- **Change under test**: the merge of the zoom (D170) with D145 and
  D150.
- **What failed**: `semicolon_if_nothing_returned` on the last statement
  of a closure in `workspace::zoom_tests`.
- **Cause**: clippy had passed before `rustfmt` broke the closure over
  lines, which made the lint apply; it was not run again after.
- **Bug**: none.
- **Follow-up**: the semicolon, in the next commit.

### 2026-12-22, the format check of the copied text's spec, slip

- **Check**: `just lint` (`verusfmt --check`), lint, in `check.yml` run
  51018680928, job 157512858527.
- **Change under test**: the frozen spec of component 86, copied text
  (`kyubi-core::copied`), on its working branch.
- **What failed**: the layout of one `ensures` clause, and of a comment
  that is the first thing after `ensures` in two lemmas, which verusfmt
  0.7.4 moves to the line's start.
- **Cause**: verusfmt is not installed in the cloud container, so the
  layout was written by hand.
- **Bug**: none.
- **Follow-up**: fixed in the commit that adds this entry. The two
  comments moved into the lemmas' doc comments.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the format check of the copied text's proof, slip

- **Check**: `just lint` (`verusfmt --check`), lint, in `check.yml` runs
  51024793365 and 51026411365.
- **Change under test**: the first two drafts of the proof of component
  86, copied text (`kyubi-core::copied`), on its working branch.
- **What failed**: the layout of five places in the first draft and of
  three signatures in the second.
- **Cause**: verusfmt is not installed in the cloud container, so the
  layout was written by hand, as in the entry above. Verus's own failed
  runs are in the verification ledger.
- **Bug**: none.
- **Follow-up**: fixed in the next draft each time, from the difference
  the check prints; later drafts were formatted by verusfmt in an
  `on-ci.yml` run.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a preview test and two layouts of the image previews

- **Check**: `cargo test -p kyubi-matrix --test it preview` in a cloud
  session; and `just lint` in `check.yml`, runs 51011023056 on
  `878f1dc1` and 51013564774 on `9aab3e03`.
- **Change under test**: a large thumbnail comes first on a click (PI-2
  to PI-6 and PI-9).
- **What failed**: the new test
  `a_thumbnail_that_proves_large_is_not_fetched_again_unasked` got no
  answer to its second ask in 20 s; and verusfmt's layout of
  `preview.rs`, twice.
- **Cause**: an ask made just as the one before was answered was taken
  for that one; and verusfmt is not in the cloud container, so its
  layout was guessed.
- **Bug**: B141.
- **Follow-up**: fixed in the commit that adds this entry, and the
  layout in `ba97ed87` and `e666f51f`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a walk test when two run in one process

- **Check**: `cargo test -p kyubi-ui --lib` in a cloud session, on the
  image previews merged with the zoom branch.
- **Change under test**: none of the walk's.
- **What failed**: `walk_tests::a_press_outside_the_palette_closes_it`
  could not make its settings directory. It passed three times alone.
- **Cause**: the directory is named by the process and the case, so two
  walk tests with one case number share it when `cargo test` runs them
  in one process, and one removes it while the other makes it.
  `nextest`, which CI and `just test` run, gives each test a process.
- **Bug**: none.
- **Follow-up**: none; run these tests through `nextest`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the inventory of sanctioned sites, slip

- **Check**: `inventory::every_lint_exception_is_a_sanctioned_site` and
  `inventory::no_upload_path_lacks_the_attachment_permit`, tests of
  `kyubi-e2e`; CI run 51038299955, job 157579896640, on the landing
  commit `a6cf3951`.
- **Change under test**: the image previews (D190).
- **What failed**: `crates/kyubi-matrix/tests/previews.rs` sent an
  attachment with the SDK's own method under a lint exception that is no
  sanctioned site.
- **Cause**: the test queued its image past the one upload that takes an
  `AttachmentPermit`. The branch's test runs left `kyubi-e2e` out, so
  the landing was the first to look.
- **Bug**: none; the shipped code has the one upload.
- **Follow-up**: the test sends through `attachments::upload` under both
  permits, in the commit that adds this entry.

### 2026-12-22, clippy on the copied text's property test, slip

- **Check**: `check.yml`, clippy, run 51040297284.
- **Change under test**: selecting text in messages (D207), on its
  working branch.
- **What failed**: `string_slice` and `single_range_in_vec_init` in
  `copied_tests.rs`.
- **Cause**: the test was compiled and run in the cloud session, but
  clippy had last run there before it was written.
- **Bug**: none.
- **Follow-up**: fixed in the commit that adds this entry.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, every click handler a hint target, slip

- **Check**: `a11y::tests::every_click_handler_is_a_hint_target`,
  `cargo test -p kyubi-ui --lib` in a cloud session.
- **Change under test**: kyubi's own window buttons (B123).
- **What failed**: the buttons took their clicks through a raw
  `on_click`.
- **Cause**: carried over from gpui-component's title bar, whose buttons
  hint mode never reached.
- **Bug**: none on master.
- **Follow-up**: on Linux they are `Pressable`, in the commit that adds
  this entry; on Windows the system takes the press (`TODO.md`, "Named
  actions for the window's own buttons").
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the format check at a landing, slip

- **Check**: the `fmt` job of this change's first landing, whose commit
  is on no branch.
- **Change under test**: kyubi's own window buttons (B123).
- **What failed**: `mod window_buttons;` stood after
  `mod window_geometry;` in `workspace.rs`.
- **Cause**: the session has no `just fmt`, and ran `rustfmt` on the
  files it had written but not on `workspace.rs`, where it added one
  line.
- **Bug**: none.
- **Follow-up**: `cargo fmt --all --check` before a landing from the
  cloud, in the project's notes on it.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `outage::a_wake_brings_an_offline_account_back_before_its_delay` again, flake

- **Check**: the same end-to-end test, the `e2e` job (mock tier) of CI
  run 51060432757 on `ci/emoji-everywhere` at `bfd3aabd`: 29 of 30
  passed.
- **Change under test**: the emoji fixes (D211): `kyubi-ui`, its bundled
  fonts and documents. Nothing the test runs.
- **What failed**: "no Syncing within 20s: []" at `outage.rs:136`, the
  message of the earlier entries.
- **Cause**: inferred, as there: the order D111 leaves open.
- **Bug**: none new; the open limit of B2's remainder.
- **Follow-up**: none; the same commits went on to their landing.
- **Model**: none; the test's code predates this change.

### 2026-12-22, `outage::a_wake_brings_an_offline_account_back_before_its_delay` once more, flake

- **Check**: the same end-to-end test in a cloud container, once in
  seven runs of the mock tier, and in none of six runs alone after it.
- **Change under test**: the message search (D360) merged with the
  status bar (D420). Nothing the test runs.
- **What failed**: "no Syncing within 20s: []" at `outage.rs:136`.
- **Cause**: inferred, as in the entry before.
- **Bug**: none new; the open limit of B2's remainder.
- **Follow-up**: none.
- **Model**: none; the test's code predates this change.

### 2026-12-22, the palette's table against the select-text box, slip

- **Check**: `an_action_not_offered_is_reached_otherwise`
  (`workspace/palette_tests.rs`), in a cloud session, on the merge of
  the command palette (D165) into the branch of D207.
- **Change under test**: `message_text::Copy` named among the actions
  the palette never offers.
- **What failed**: "message_text::Copy: not bound in Standard".
- **Cause**: its only key was a bare `y`, which the `standard` preset
  leaves out. There the box could be read and closed by key, and copied
  from with `ctrl-c` alone, which leaves it open.
- **Bug**: none in the ledger; it never left the branch.
- **Follow-up**: `enter` copies and closes too, in every preset; the
  view test presses it.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-21, `device_px::model_check::a_thumbnail_fits_its_bound`, wrong check

- **Check**: a new Kani harness, run on demand on CI (`kani.yml`, run
  50876766011) on `4a6dc3ff`, the branch of D143.
- **Change under test**: D143, raster images drawn one pixel to one
  device pixel.
- **What failed**: no verdict; the job reached its 150-minute limit
  while CBMC was solving and was cancelled. The harness landed with D143
  (`c561533f4`) before its result was read.
- **Cause**: the harness compares a quotient of symbolic `f32`s with its
  bounds, which is too hard for the solver. The nightly runs every
  harness in one job, so this one would have used up its time.
- **Bug**: none.
- **Follow-up**: Kani checks `device_px` for panics alone, and unit
  tests over every size and a grid of places state the properties. Read
  a new harness's own run before landing it.
- **Model**: `claude-opus-5-5`, in Claude Code; this entry and the
  repair, `claude-opus-5-6`.

### 2026-12-22, `device_px::model_check::a_span_never_panics`, wrong check

- **Check**: a new Kani harness, run on demand on CI (`kani.yml`, run
  50944066801) on `61b9fc05`.
- **Change under test**: the repair of D143's harnesses (the entry
  above).
- **What failed**: four "NaN on multiplication", "addition" and
  "subtraction" checks in `device_span`.
- **Cause**: the harness fed infinities and NaN. `device_span` answers
  those with no pixels by design, and a unit test covers it, but Kani
  reports every operation that yields a NaN.
- **Bug**: none.
- **Follow-up**: the harness assumes places within a million pixels and
  a scale up to 100.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `timeline_look::a_sender_s_avatar_spans_the_head_and_the_first_body_line` after the zoom, wrong check

- **Check**: `cargo test -p kyubi-ui --lib` in the cloud container, on
  the merge of master at `a806468d`.
- **Change under test**: the sender's avatar over a row's two lines,
  merged with the interface zoom (D170).
- **What failed**: at a text size of 20 the avatar ended 1.5 pixels
  above where the test put the end of the message's line.
- **Cause**: the test's. It subtracted the row's padding as 6 pixels at
  every text size, and D170 made that padding grow with the text.
- **Bug**: none.
- **Follow-up**: the test scales the padding too.

### 2026-12-22, `verusfmt --check` on the frozen spec of joining and leaving a room, slip

- **Check**: `verusfmt --check` (lint), in `check` run 51111061127, job
  157831265724, on `e1f51077`; clippy and Verus passed the same commit.
- **Change under test**: component 95's proof. The line is the frozen
  spec's (`331300ee`), whose own `check` run was cancelled by the push.
- **What failed**: the layout of one call in `spec_leave_allowed`
  (`membership.rs`).
- **Cause**: verusfmt is not in the cloud container, so the spec's
  layout was made by hand.
- **Bug**: none.
- **Follow-up**: laid out as the tool prints it, in the commit that adds
  this entry. No token of the specification changed.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `verusfmt` on `kyubi-core::wrong_account`, slip

- **Check**: format check, the `verusfmt` step of `check.yml`, run
  51114047226.
- **Change under test**: `59123dc8`, the proofs of component 102 (D350,
  D351).
- **What failed**: `verusfmt` wanted a blank line before a comment in
  the body of `allow`. The crate had verified.
- **Cause**: the file was formatted before that comment was written.
- **Bug**: none.
- **Follow-up**: formatted in the next commit of the branch.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `settings::the_search_narrows_and_escape_clears_it`, slip

- **Check**: view test, `cargo test -p kyubi-ui --lib` in the cloud
  container.
- **Change under test**: the read-only setting and the paste check (D350
  and D351), before their commit.
- **What failed**: a search for "typing" selected `composer.read_only`,
  not `privacy.typing.send`.
- **Cause**: the new setting's description named typing notices, and the
  composer's settings are listed first, so the setting that is about
  typing was no longer the first one found.
- **Bug**: none; it never left the working tree.
- **Follow-up**: the description says "nor that you are writing".
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `read_only`'s first run in `kyubi-matrix`, wrong check

- **Check**: integration tests, `cargo test -p kyubi-matrix --test it`
  in the cloud container.
- **Change under test**: the actor's read-only gate (D350), before its
  commit.
- **What failed**: two of the new tests: one found writes where it
  expected none, the other could not open its space.
- **Cause**: the tests'. One counted the upload of the account's own
  keys as a write to a room, and the other's space had neither a create
  event nor a member.
- **Bug**: none.
- **Follow-up**: only requests to a room's address that change something
  are counted, and the space has its state.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, clippy on the read-only gate, slip

- **Check**: clippy, `check.yml` run 51124489812.
- **Change under test**: `26934319`, the gate and its tests (D350).
- **What failed**: `unnested_or_patterns` on the `match` that names
  every command, and `clone_on_ref_ptr` in a test.
- **Cause**: the tests had been run in the container before the push,
  and clippy had not.
- **Bug**: none.
- **Follow-up**: the test clones with `Arc::clone`; the patterns are
  nested, one arm for each kind of command.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the end-to-end test of SAS with a peer device timed out again, unknown

- **Check**: the end-to-end test
  `e2ee::sas_verification_between_a_peer_device_and_kyubi_ends_trusted`,
  in the `e2e` job 157849612959 of a landing's CI run on Linux.
- **Change under test**: GPUI compiled with optimizations (D222) and the
  merge of record additions (D221), which no end-to-end test of the
  Matrix layer reaches.
- **What failed**: the test timed out "waiting for the incoming
  request", as on 2026-12-21; the 37 others passed.
- **Cause**: matrix-sdk drops a verification request whose sending
  device it has not stored yet (Q247). The test's peer asks as soon as
  it has logged in, and at times kyubi's key query for the new device
  returns only after the request. Seen once in 120 local runs, twelve at
  a time: the SDK logged that it ignored the request, and the query
  returned 460 ms later.
- **Bug**: none of kyubi's; a user who asks from a device that has just
  logged in can meet it too, which Q247 now says.
- **Follow-up**: landed again once, unchanged, as AGENTS.md allows. The
  test, and the one of a second device, now ask again when no request
  has arrived after 40 s. Of 560 local runs of the two, four lost the
  first request and all passed.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `land-test` on a fast machine, wrong check

- **Check**: `just land-test` in the `verify` job 157862223571, on
  Linux, of the first landing that several features shared.
- **Change under test**: the shared landings themselves (D220).
- **What failed**: "landing it again has nothing to land" and "a lock
  whose commit is on master is taken at once": the second of two
  landings did nothing.
- **Cause**: the test's. A landing is known by its author, message and
  the second it was asked for, and the machine asked for two with one
  message within a second, so the second counted as landed.
- **Bug**: none; nobody lands two features under one message in the same
  second.
- **Follow-up**: the test gives each landing a second of its own. With
  one second for all, it fails as it did on CI.

### 2026-12-22, `window_layouts::a_registry_set_aside_turns_saved_layouts_off`, slip

- **Check**: `cargo test -p kyubi-matrix --test it` in a cloud session,
  393 of 395 passed; the other failure needs IPv6, which the container
  has not.
- **Change under test**: a registry with no key in the fixture store
  refuses the start (ST-18, B65).
- **What failed**: the test opened its book with the fixture store and
  expected the registry to be set aside.
- **Cause**: the test stood for a keyring that lost its key and used the
  fixture store for convenience; the rule now tells the two apart.
- **Bug**: none.
- **Follow-up**: the test's store says that it is a keyring.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `avatars::a_media_setting_is_read_from_the_room_then_the_account`, real bug

- **Check**: a new test through matrix-sdk's mock server and store,
  written because the shell review of the B61 repair found that no test
  ran the reads themselves.
- **Change under test**: the repair of B61.
- **What failed**: a room event with `"media_previews": false` under an
  account's `"on"` loaded the avatar.
- **Cause**: matrix-sdk drops the event at sync, so the repair never
  sees it.
- **Bug**: B270.
- **Follow-up**: the test uses `null`, which reaches the store;
  `TODO.md`, "A malformed media preview setting never reaches kyubi".
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `on-ci.yml` on `kyubi-core::completion`, wrong check

- **Check**: CI job, on demand: `cargo verus focus` on the module,
  `on-ci.yml` run 51138116075, on `aaaee7de`.
- **Change under test**: the bodies and proofs of component 108.
- **What failed**: Verus reported 71 verified and 0 errors, and the job
  then stopped with exit 101, "warnings are denied by `build.warnings`
  configuration".
- **Cause**: the command left `CARGO_BUILD_WARNINGS=deny`, which
  `on-ci.yml` sets, as in earlier entries here.
- **Bug**: none.
- **Follow-up**: none needed: `check-verus` 51138120958 passed on the
  same commit. Later runs called the `verus` binary.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `chunks_exact_to_as_chunks` in `kyubi-media`'s tests, slip

- **Check**: `cargo clippy --workspace --all-targets -- -D warnings` in
  the cloud container.
- **Change under test**: the independent test of what a re-encoded
  picture is written with (D290).
- **What failed**: `chunks_exact` with a constant size.
- **Cause**: `as_chunks` is newer than the habit.
- **Bug**: none.
- **Follow-up**: the test uses `as_chunks`.
- **Model**: `claude-sonnet-5-6`, in Claude Code.

### 2026-12-22, the tests of what cannot be read of the settings, slip

- **Check**: `kyubi-settings`' `tests/unread.rs`, run in the cloud
  container.
- **Change under test**: the store's stand-ins for what cannot be read
  (D147).
- **What failed**: one of the change's own tests, which expected an
  account's readable `privacy.media.autoload` to hold.
- **Cause**: the test wrote `"always"`, which is not one of the
  setting's values (`never`, `joined`, `all`), so the store rightly put
  the safest value in its place.
- **Bug**: none.
- **Follow-up**: the test writes `"all"`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, clippy and a registry test on the same change, slip

- **Check**: `cargo clippy --all-targets --locked` over the changed
  crates, and `kyubi-settings`' `tests/registry.rs`, in the cloud
  container.
- **Change under test**: as above.
- **What failed**: `single_match_else` twice and
  `semicolon_if_nothing_returned` once; and the new test that every
  safety order has a least value, on `fixture.derive.speed`.
- **Cause**: style slips; the derive tests register groups of their own
  in the same binary, one for each order, and the test did not leave
  them out.
- **Bug**: none.
- **Follow-up**: fixed before the commit; clippy clean.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the palette's first entries after "Open Labs", slip

- **Check**: `the_first_entries_are_the_ones_everyone_needs` in
  `kyubi-ui`, run in the cloud container.
- **Change under test**: only experiments have a switch, and the
  Features view is the Labs view (D651).
- **What failed**: `open l` listed "Open Labs" before "Open the log".
- **Cause**: the entry's new title was the shorter one that begins with
  the same words, and the log is what more people look for.
- **Bug**: none, it was never committed to `master`.
- **Follow-up**: the entry is "See the experiments in Labs".
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the test of lost space tables, slip

- **Check**: `kyubi-settings`' `tests/unread.rs`, run in the cloud
  container.
- **Change under test**: the answers to the `shell-reviewer`'s findings
  on D147.
- **What failed**: the change's new test of a lost space table, twice: a
  room did not take its space's value.
- **Cause**: the test's space facts gave the room no parent event, so it
  was in no space; and it then expected a space nobody pinned to loosen
  a setting, which an untrusted layer may not do.
- **Bug**: none.
- **Follow-up**: the test gives the parent event and checks first that a
  readable space table reaches the room.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the identity reset before its landing, slip

- **Check**: clippy on CI over the branch, `cargo doc` with
  `-D warnings`, and `cargo test --workspace` in the cloud container.
- **Change under test**: the identity reset and the new recovery key
  (D390).
- **What failed**: clippy, on two `match`es of `kyubi-e2e` that had no
  arm for the new events; `cargo doc`, on two links from a public
  module's text to private items; the automation protocol's pinned
  schema; and `the_window_leads_to_an_unverified_device`.
- **Cause**: the crates that match every event were not built before the
  push; the schema's snapshot was not taken with the new protocol
  number; the view test counted on a start panel with the focus, whose
  place an arriving request does not take, and a new window's has none.
- **Bug**: none.
- **Follow-up**: all fixed before landing. In the same run three tests
  that need IPv6, or that waited 20 s for a sync while the machine was
  busy, failed for the container's sake: the last passed when run by
  itself.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, clippy on a frozen spec's stubs, slip

- **Check**: clippy, CI job 157812595306 of `check` run 51105758030.
- **Change under test**: `9a90194`, the first draft of
  `kyubi-core::broadcast`'s specification (D132).
- **What failed**: eleven `unused_self` and one `unnecessary_wraps`, all
  on stubs that answer one fixed value.
- **Cause**: a stub that ignores its receiver, or that only ever answers
  `Some`, is refused by the pedantic lints. Reading a field of `self` in
  the stub's `let _ = (..)` satisfies the first.
- **Bug**: none.
- **Follow-up**: `660fae4`, on which clippy passed.
- **Model**: `claude-opus-5-6`, as the verus-specifier, in Claude Code.

### 2026-12-22, verusfmt on an inline comment in an `ensures`, slip

- **Check**: verusfmt in `just lint`, CI job 157831271373 of `check` run
  51111074200.
- **Change under test**: `737e82d1`, one clause more in the frozen spec
  of `kyubi-core::broadcast`.
- **What failed**: the layout. verusfmt 0.7.4 breaks a call in a `&&&`
  list over several lines when a comment follows it.
- **Cause**: verusfmt is not installed where the change was written, and
  CI had shown the same in the two drafts before.
- **Bug**: none.
- **Follow-up**: the comment stands above the list, in the commit that
  adds this entry.
- **Model**: `claude-opus-5-6`, as the verus-specifier, in Claude Code.

### 2026-12-22, verusfmt on quantifiers after an implication, slip

- **Check**: verusfmt in `just lint`, CI job 157869284800 of `check` run
  51121855458.
- **Change under test**: `2c3a75d3`, the draft of the revised spec of
  `kyubi-core::broadcast` (component 49).
- **What failed**: the layout of four clauses. verusfmt 0.7.4 keeps
  `==> forall|` and `==> exists|` on the line they fit on and then
  breaks the bound variable onto its own, and joins a quantifier's body
  that fits in 100 columns.
- **Cause**: verusfmt is not installed where the change was written, so
  the draft went to CI for its layout.
- **Bug**: none.
- **Follow-up**: the layout CI printed, in the commit that adds this
  entry.
- **Model**: `claude-opus-5-6`, as the verus-specifier, in Claude Code.

### 2026-12-22, `broadcast::a_send_without_an_answer_ends`, flake

- **Check**: that test of `kyubi-matrix`, a mock-server test, run in the
  cloud container; it failed in three of six runs.
- **Change under test**: `a18417d3`, the actor's sends of a broadcast.
- **What failed**: the send answered `Ok(())` where the test wants "no
  answer".
- **Cause**: the test gives a send no time at all, and the mock server
  could still take the message before the send was taken back.
- **Bug**: none. A message the server has is rightly reported as sent.
- **Follow-up**: the mock server now answers after a minute, in the
  commit that adds this entry; eight runs passed.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, clippy and two action tests on the broadcast's picker, slip

- **Check**: `cargo clippy --workspace --all-targets` and `kyubi-ui`'s
  `drift_tests` and `palette_tests`, run in the cloud container.
- **Change under test**: the picker, the question and the run in
  `kyubi-ui`, before their commit.
- **What failed**: eleven lints, such as an `expect` in a function that
  returns a `Result`, and `broadcast::Press` reached by no key and not
  in the palette.
- **Cause**: `Press` is what a click on a row does, and was not named
  among the actions that have another way by keyboard.
- **Bug**: none.
- **Follow-up**: both, in the commit that adds this entry.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, clippy on `add_account`'s two hosts, slip

- **Check**: `clippy::byte_char_slices`, in the clippy job of
  `check.yml` on CI (run 51124019040, job 157876878035) on `a96e5cfa`.
- **Change under test**: the bodies and proofs of
  `kyubi-core::add_account`.
- **What failed**: "can be more succinctly written as a byte str", for
  the two arrays of byte literals that `on_machine` compares a host
  with.
- **Cause**: the prover wrote the bytes as character literals. A byte
  string has no value in a Verus specification
  ([verus.md](implementation/verus.md#findings-of-2026-12-05)), and
  `network` writes such words in hex.
- **Bug**: none.
- **Follow-up**: hex in `dcc30b09`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, an inventory row that named a module, slip

- **Check**: `inventory::inventory_rows_name_code_that_exists`, in
  `kyubi-e2e`, run in a cloud container before the landing.
- **Change under test**: the egress inventory's code paths for logins
  through the browser (D311).
- **What failed**: row 2 named the module `account::login`, and row 5 a
  module path without its parent.
- **Cause**: the rows must name functions, by their whole path.
- **Bug**: none.
- **Follow-up**: the rows name the functions.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, view tests after the login form's rebuild, slip

- **Check**: `kyubi-ui`'s tests of the login form, of the palette's list
  of actions left out, and of the keymap's drift, in a cloud container.
- **Change under test**: the form that asks how an account connects
  (D310).
- **What failed**: one test expected an empty form to be sent, and two
  lists had no place for `add_account::UseConnection`.
- **Cause**: the form now refuses an empty one, and the new action takes
  a name as its argument and is a button's.
- **Bug**: none.
- **Follow-up**: the test fills the form in, and the action has its row
  in both lists.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, rustdoc on the read-only gate, slip

- **Check**: `cargo doc --workspace --no-deps` with warnings denied, in
  the cloud container, before the landing.
- **Change under test**: the branch of D350 and D351.
- **What failed**: two public documentation texts linked to private
  items (`room_setting_keys`, `asks`).
- **Cause**: neither the tests nor clippy look at such links.
- **Bug**: none.
- **Follow-up**: both are plain code now.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a second device's verification request timed out again, unknown

- **Check**: the end-to-end test
  `e2ee::a_second_device_verified_by_the_first_reads_old_messages`, in
  the on-ci run 51135549201 on Linux.
- **Change under test**: the branch of D350 and D351. Its gate sees
  every command of an account, and lets each through at once in this
  test, which serves no room settings.
- **What failed**: "timed out waiting for the request at the first
  device", as on 2026-12-21; the 37 others passed.
- **Cause**: the request overtook kyubi's key query, and matrix-sdk
  drops one whose device it has not stored
  ([Q247](open-questions.md#waiting-on-upstream)), as another change
  found the same day.
- **Bug**: none known.
- **Follow-up**: the whole tier was run four times more on the same
  commit (on-ci run 51139064024) and passed each time. The test asks a
  second time now.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `message_search::hit_put` over its rlimit in copies that do not touch it, environment

- **Check**: Verus, the module alone with the pinned `verus` binary, in
  the cloud container, while the planned mutants of component 103 ran.
- **Change under test**: none to `hit_put` or anything it reads: copies
  of `message_search.rs` with another function changed (mutants 5 and 8
  to 11), and one with five unrelated specification functions added.
- **What failed**: "function body check: resource limit (rlimit)
  exceeded" on `hit_put`; in the copies of mutants 29 and 30 the same on
  `text_spans`. The module as committed passes, and so does the gate.
- **Cause**: the solver's context. `hit_put` took from 4.3 to over 30
  million rlimit units, the default's limit, over 32 copies with
  unrelated functions added.
- **Bug**: none.
- **Follow-up**: `TODO.md`, the item of component 103: the verus-prover
  splits the proof.
- **Model**: `claude-opus-5-6`, as the verus-prover, in Claude Code.

### 2026-12-22, `person::mutual_rooms` after its proof was trimmed, slip

- **Check**: Verus, the gate on `kyubi-core`, `check-verus.yml` run
  51161777362.
- **Change under test**: `dc6af18e`, which took 13 assertions out of the
  proofs of component 111.
- **What failed**: "postcondition not satisfied", the two clauses that
  no mutual room is left out.
- **Cause**: each assertion was judged by a run of the module alone,
  with the `verus` binary, and the file was then tidied by hand without
  another run. The module alone had passed under eight more solver seeds
  as well. `docs/implementation/verus.md` says that such a run is not
  the gate.
- **Bug**: none.
- **Follow-up**: fixed in `ca7a64b3`, which puts one assertion back; the
  gate passes, and so does the module within the crate under nine seeds.
- **Model**: `claude-opus-5-6`, as the verus-prover, in Claude Code.

### 2026-12-22, a view test of the source panel after its scrolling was shared, stale test

- **Check**: the `kyubi-ui` tests in the cloud container.
- **Change under test**: the room info view takes the source panel's
  scrolling actions.
- **What failed**:
  `view_tests::module_ui::a_long_source_scrolls_by_key`, which pins the
  refusal's words where neither view has the focus.
- **Cause**: the change named the room info view in those words.
- **Bug**: none.
- **Follow-up**: the test has the new words.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `notify::facts::a_thread_reply_of_any_type_is_put_to_the_thread_rules`, wrong check

- **Check**: `kyubi-matrix`'s `it` tests in the cloud container.
- **Change under test**: a flagged event's thread is read whatever the
  event's type (B267).
- **What failed**: the change's own new test, which waited for a sticker
  to be reported.
- **Cause**: Matrix's default push rules flag no `m.sticker`, so the SDK
  hands the actor none and there is nothing to report.
- **Bug**: none.
- **Follow-up**: the mock-server test uses an event that does not
  decrypt, which the default rules flag, and a unit test reads the
  thread of each type.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, clippy on the send queue's actor part, slip

- **Check**: `cargo clippy --workspace --all-targets --locked`, in the
  cloud container.
- **Change under test**: the account's actor switches its send queue on
  again (D320).
- **What failed**: the command loop borrowed the new state twice in one
  `select!`; a property test's assertion was no valid format string; a
  constant called a function that is not `const`; and a test sliced a
  string by index.
- **Cause**: slips of the change's author.
- **Bug**: none.
- **Follow-up**: fixed before the commit; clippy clean.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `kyubi-ui`'s and `kyubi-e2e`'s tests on the audits' privacy bugs, wrong checks

- **Check**: `kyubi-ui`'s library tests and `kyubi-e2e`'s `outage`
  tests, in the cloud container.
- **Change under test**: the fixes of B39 and B260 to B269.
- **What failed**: three notifier tests that counted the notification a
  merge posts, on Linux, where it is no longer posted (B269); the
  composer's colours in a thread; one of two new tests of "require Tor";
  and, now and then, the new outage tests, whose first send got an empty
  404.
- **Cause**: the tests'. The notifier's expected what the fix takes
  away; the composer's gave the setting for the room and not for its
  threads, which are read apart now (B261); the "require Tor" tests ran
  side by side over one settings directory; and the mock server's
  endpoint for a room's encryption asks for its own token, which the
  test account did not have.
- **Bug**: none.
- **Follow-up**: each test fixed; the notifier's say what each system
  posts.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `outage::a_wake_brings_an_offline_account_back_before_its_delay`, flake

- **Check**: `kyubi-e2e`'s `outage` tests, four runs side by side in the
  cloud container; one of eight runs failed.
- **Change under test**: as above; the test is older.
- **What failed**: no sync within 20 s of the wake.
- **Cause**: the race the test beside it already allows for: the actor
  publishes `Offline` before its command loop hears of the failure, and
  a wake between the two is replaced by the failure's two-minute delay.
- **Bug**: none new; the loss of such a wake is accepted there.
- **Follow-up**: the test wakes again every 2 s, as the one beside it.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `outage::a_message_left_unsent_waits_for_this_runs_rooms`, a new test

- **Check**: `kyubi-e2e`'s `outage` tests in the cloud container.
- **Change under test**: the answers to the `shell-reviewer`'s findings
  on B39 and B266 (D320, D322).
- **What failed**: the kept message never went out once the room list
  was said to be complete.
- **Cause**: the test's. It put a mock with a priority over another and
  dropped its guard. wiremock finds the mock to end by its place in a
  list that the priority has sorted since (`mock_set.rs`), so it ended
  another one, and the server went on counting a room too many.
- **Bug**: none.
- **Follow-up**: the test mounts one mock after another. Do not give a
  mock that ends with its guard a priority.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `verusfmt --check` and clippy on the drafts of `quiet.rs`, slip

- **Check**: `verusfmt --check` (lint) and clippy, in `check` runs
  51107365748 on `3ab378c5` and 51121473786 on `db7bfbf3`.
- **Change under test**: the spec of quiet and its reasons (component
  101), its first draft and the draft of its revision after the audit.
- **What failed**: the layout of six places in the first and two in the
  second, and in the first clippy's `enum_variant_names` on
  `Quiet::QuietHours`.
- **Cause**: verusfmt is not in the cloud container, so its layout is
  known only from CI. The lint is about a name the design gives.
- **Bug**: none.
- **Follow-up**: laid out as verusfmt asks in `e260ee83` and `c0f3e155`;
  the type expects the lint, with its reason.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, seven view tests at the completion menu's new actions, slip

- **Check**: view tests (drift of the documented keys, a golden
  snapshot, the module guard, the palette), in a cloud container.
- **Change under test**: the completion menu and the emoji picker (D410,
  D411).
- **What failed**: the new actions were not named where every action has
  to be, and two snapshot fields were not in the golden file.
- **Cause**: written after the actions, before those lists.
- **Bug**: none.
- **Follow-up**: the lists name them.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `check` on a branch, clippy in `kyubi-ui`, slip

- **Check**: CI job `check`, run 51152622645.
- **Change under test**: drafts, mentions and the emoji picker (D410 to
  D412).
- **What failed**: fifteen pedantic and restriction lints, nine of them
  in tests: strings cut by index, `expect` in a function that returns a
  `Result`, one function with eight arguments.
- **Cause**: the crate had been checked and tested before the push, and
  not run through clippy.
- **Bug**: none.
- **Follow-up**: the same branch; clippy now runs before each push.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, clippy on `kyubi-e2e` after a new account event, slip

- **Check**: `cargo clippy --workspace --all-targets`, in the cloud
  container.
- **Change under test**: `AccountEvent::Mutes` (D340).
- **What failed**: two matches of `kyubi-e2e`'s tests, which name every
  event, did not name the new one (E0004).
- **Cause**: the earlier runs had checked only the packages changed.
- **Bug**: none.
- **Follow-up**: both name it and do nothing with it.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, view tests of quiet and of a set's toggles, slip

- **Check**: `kyubi-ui`'s view tests, run in the cloud container.
- **Change under test**: the quiet dialog, the answers of "Did this
  notify?" and the settings editor's toggles for a set.
- **What failed**: four of the change's own new tests, on their first
  runs: two on their set-up (no tab room was set, another preset's
  keys), one on the order in which a typed set is written, and one that
  pressed `enter` in the same call as the keys that open the dialog,
  before the actor's answer was drawn.
- **Cause**: the tests' own expectations. A set is written in the order
  typed, which its type then reads as a set.
- **Bug**: none.
- **Follow-up**: the tests were corrected; none was loosened.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, rustdoc on the module of mutes, slip

- **Check**: `cargo doc --workspace --no-deps` with warnings denied, in
  the cloud container, before the landing.
- **Change under test**: `kyubi-matrix::account::quiet` (D340).
- **What failed**: the module's text linked a private function.
- **Cause**: the module is public and the function is not; clippy does
  not look at links.
- **Bug**: none.
- **Follow-up**: the text names it without a link.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the palette's test of keys that run where an action is offered, a limit of the test

- **Check**: `kyubi-ui`'s
  `palette_tests::an_action_is_offered_wherever_a_key_runs_it`, in the
  cloud container.
- **Change under test**: links, spoilers and `details` that act in
  thread and event panels (D382).
- **What failed**: the rows of `timeline::OpenLink` and its two
  neighbours, although each names the contexts of its keys.
- **Cause**: GPUI's `KeyBindingContextPredicate::is_superset` does not
  take an `||` inside a `>` or `&&` apart, so
  `(Timeline || ThreadPanel || EventPanel) && !Input` was not found to
  cover its own three cases.
- **Bug**: none.
- **Follow-up**: the test compares each case of an `||` by itself
  (`covers`).
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the workspace walk with another seed, a stale frame

- **Check**: `kyubi-ui`'s `the_workspace_holds_under_a_random_walk` with
  `SEED=77 WALK_CASES=300`, in the cloud container, and on master by
  `on-ci` run 51145651366.
- **Change under test**: the accessibility contract, which the walk now
  judges too. Master fails the same way without it.
- **What failed**: "stale frame", 45 quads drawn that a full redraw does
  not draw.
- **Cause**: B315, the palette's key hints; with that fixed, the same
  seed found B347, a hover the space rail did not repaint.
- **Bug**: B315 and B347 in [bug-ledger.md](bug-ledger.md).
- **Follow-up**: both fixed; the steps of each are a test of their own.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, clippy on the high-contrast themes, slip

- **Check**: `cargo clippy --all-targets --locked` over `kyubi-ui`, in
  the cloud container.
- **Change under test**: the high-contrast themes (D400).
- **What failed**: `string_slice`, in the test of labelled spoilers.
- **Cause**: a style slip.
- **Bug**: none.
- **Follow-up**: fixed before the landing.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the workspace walk with seed 5, a tooltip

- **Check**: `kyubi-ui`'s `the_workspace_holds_under_a_random_walk` with
  `SEED=5 WALK_CASES=200`, in the cloud container.
- **Change under test**: the fixes of B315 and B347.
- **What failed**: "paint order", the border of a tooltip that reaches
  over two panels; with that corrected, the accessibility contract,
  which asked the tooltip for a name.
- **Cause**: both checks. A tooltip was not marked as an overlay, and
  its words name or describe the element it is of, so it needs no name.
- **Bug**: none.
- **Follow-up**: `Tip` carries the overlay mark, the contract leaves the
  tooltip's own name out, and the steps are a test.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the switcher's first test run, slip

- **Check**: `cargo test -p kyubi-ui --lib`, 674 of 679 passed.
- **Change under test**: the quick switcher (D370).
- **What failed**: `switcher_order_tests::enter_twice_comes_back`
  (proptest: "Too many global rejects"),
  `the_first_entries_are_the_ones_everyone_needs`,
  `the_selection_goes_through_the_whole_list`,
  `the_selected_entry_opens_under_its_own_account` and
  `a_space_a_panel_and_a_view_are_gone_to`.
- **Cause**: the tests. The first threw most of its cases away with
  `prop_assume!`; the next three hold what the change replaces, the
  palette's first entry and the new-tab panel's order; the last expected
  the settings editor under another panel kind.
- **Bug**: none.
- **Follow-up**: the first builds its cases instead of choosing among
  them; the others say the new behaviour.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the workspace walk over the merged switcher, bug

- **Check**: `cargo test -p kyubi-ui --lib`, 703 of 704 passed, on a
  trial merge with what was being landed.
- **Change under test**: the quick switcher (D370).
- **What failed**: `the_workspace_holds_under_a_random_walk`, "stale
  frame".
- **Cause**: the code. The switcher's first frame looked its keys up in
  a frame without its field. The walk's seed is fixed, and before the
  merge it did not open the switcher.
- **Bug**: B313.
- **Follow-up**: the keys are read once more when they are drawn; a test
  that opens the switcher as a walk's step.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the workspace walk on the switcher's landing commit, bug

- **Check**: `cargo test -p kyubi-ui --lib`, 717 of 718 passed, on the
  commit that landed the switcher together with three other features.
- **Change under test**: that batch; the switcher's own branch passed.
- **What failed**: `the_workspace_holds_under_a_random_walk`, "stale
  frame".
- **Cause**: the code. The palette read its rows' keys in a frame that
  still had a panel closed since.
- **Bug**: B315.
- **Follow-up**: the keys are read once more when they are drawn, as the
  switcher's are since B313; a test with the walk's steps.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, compiling the sealed room settings, slip

- **Check**: `cargo clippy --workspace --all-targets --locked`, in the
  cloud container.
- **Change under test**: the sealed room settings (D146).
- **What failed**: `unused_qualifications`, `redundant_closure`,
  `map_unwrap_or` and an unused variable in the change's tests; and the
  `kyubi` binary's new test, which did not compile.
- **Cause**: style slips; the test took `NetworkPolicy` from a module
  that does not export it and used a `Default` that `Facts` does not
  have.
- **Bug**: none.
- **Follow-up**: fixed before the commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the end-to-end tests of room settings and thread receipts, slips

- **Check**: the `e2e` job (real tier) of the shared landing run on
  `afb49035`, which held the sealed room settings (D146).
- **Change under test**: the sealed room settings.
- **What failed**:
  `room_settings::a_rooms_own_flag_value_comes_back_by_room_key` hung
  until the job's limit, and
  `threads::a_thread_is_listed_read_replied_to_and_marked_read` found no
  receipt on the peer's side.
- **Cause**: both tests still relied on the old behaviour. An account
  with a settings route now starts once the store has taken its sealed
  text, and the first test served its requests only after the login. A
  thread's receipt now asks for the room's setting (B98), and the second
  test had no route to answer, so the receipt was private.
- **Bug**: none in the app.
- **Follow-up**: the first test serves before the login; the second
  answers that receipts are public. Its first try answered nothing for
  `composer.confirm_send`, so the test's own reply was refused. The real
  tier had not been run on the branch, only the mock and gui tiers: a
  change to the account's start or its receipts needs it before landing.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `clippy` in a shared landing run, a test that no longer built

- **Check**: `ci`'s clippy and test builds of `kyubi-automation`, on two
  landing runs that several features shared; other threads' local builds
  named it first.
- **Change under test**: the five repaired specifications (AG-1, AG-8).
- **What failed**: `copy_tests::fixture` gave the harness as a text
  where `RevealInputs` now takes split URLs. With that mended,
  `the_logs_copy_is_refused_with_its_reason` expected the status line's
  text in a reply from a real session, which AG-8 withholds since B58.
- **Cause**: D156 landed those tests after the branch had merged master.
  The two merged without a conflict in the text, and nothing compiled
  the merge before the landing.
- **Bug**: none in the code. The stricter rule stands: the reply holds
  the fixed sentence and the window's status line says why, and the test
  checks both.
- **Follow-up**: compile the merge with what is landing before asking to
  land.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a proof of the log viewer's query, broken by unrelated code

- **Check**: the gate, `cargo verus verify -p kyubi-core`, run in the
  cloud container.
- **Change under test**: the proofs of the saved names (AT-33 to AT-39)
  and of received files (component 97).
- **What failed**: `log_filter`'s `lemma_runs_new`, in a module the
  change does not touch, ran out of rlimit.
- **Cause**: `spec_runs`'s clause on neighbouring terms leads from one
  term to the next without end, so whether the solver finished depended
  on what else was in the crate.
- **Bug**: none; the lemma is true.
- **Follow-up**: `spec_runs` is hidden there and its facts are taken one
  term at a time, at a twentieth of the limit
  ([verification-ledger.md](verification-ledger.md), *Effort* of the
  entry on AT-33 to AT-39).
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the media viewer's view tests

- **Check**: `kyubi-ui`'s `view_tests/media.rs`, run in the cloud
  container.
- **Change under test**: saving and the media viewer (D300, D301).
- **What failed**: a message with a link alone was opened, and the
  status line still said that the message before it had nothing to open.
- **Cause**: `open_media` set the status line on a refusal and did not
  clear it when it did something.
- **Bug**: none on master; fixed before the first commit of the code.
- **Follow-up**: it clears the line first.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, clippy and verusfmt on the frozen spec of `space_order`, slip

- **Check**: `check.yml` on Linux, run 51174734684, its jobs `clippy`
  (`cargo clippy --workspace --all-targets --all-features --locked`,
  warnings denied) and `lint` (`verusfmt --check` 0.7.4).
- **Change under test**: the frozen specification of component 113
  (D450), with stub bodies.
- **What failed**: `unused_self` on four stubs of `SpaceOrder`, and the
  layout of `crates/kyubi-core/src/space_order.rs`.
- **Cause**: a stub that returns a constant reads nothing of its
  receiver. verusfmt breaks the last call before a comment inside a
  chain of `&&&`, and it is not installed where the draft was written.
- **Bug**: none.
- **Follow-up**: the stubs read a field, and what the comments said of
  the lemmas' steps is in their doc comments. No contract changed.
- **Model**: `claude-opus-5-6`, as the verus-specifier, in Claude Code.

### 2026-12-22, rustdoc on the proved `space_order`, slip

- **Check**: `check.yml` on Linux, run 51181175732, its job `clippy`,
  the step that builds the documentation with warnings denied.
- **Change under test**: commit `a295274d`, the proved bodies of
  component 113 (D450).
- **What failed**: `rustdoc::redundant_explicit_links` on the link to
  `write_scope` in `change_place`'s documentation.
- **Cause**: the stub did not call `write_scope`, so its doc comment
  spelled the path. The proved body imports the function, and the label
  alone then resolves.
- **Bug**: none.
- **Follow-up**: commit `07a94b9c` takes the path out.
- **Model**: `claude-opus-5-6`, as the verus-prover, in Claude Code.

### 2026-12-22, clippy on the tests of a space's room order, slip

- **Check**: `check.yml` on Linux, run 51189870749, its job `clippy`.
- **Change under test**: commit `56f636f0`, the interface, actor and
  tests of a space's own room order (D450).
- **What failed**: `manual_assert_eq` and `unwrap_in_result`, in the new
  tests alone.
- **Cause**: the tests had been run, and clippy had not.
- **Bug**: none. The review of the same commit found two, B391 and B392.
- **Follow-up**: the next commit writes `assert_eq!` and moves an
  `expect` out of a function that returns a `Result`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the whole `kyubi-ui` tests on the profile view, stale test

- **Check**: `cargo test -p kyubi-ui --lib`, 761 of 766 passed, in the
  cloud container.
- **Change under test**: the profile view (D440).
- **What failed**: `every_click_handler_is_a_hint_target`,
  `a_member_has_a_menu`, `a_long_source_scrolls_by_key`, and two of the
  change's own tests.
- **Cause**: the tests. The first three pin what the change adds to on
  purpose: a click on a sender's name that is no hint target of its own,
  two entries of a member's menu, and the words of a refusal. The other
  two expected a tab where a lone group splits, and drew a sender
  without a user ID.
- **Bug**: none.
- **Follow-up**: the tests say the new behaviour; the list of click
  handlers holds how many a file may have.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a longer workspace walk on the profile view, unknown

- **Check**: `the_workspace_holds_under_a_random_walk` with
  `WALK_CASES=100`: seed 7 passed, seed 11 failed.
- **Change under test**: the profile view (D440).
- **What failed**: "stale frame": the hover of the navigator's first tab
  is drawn where a full redraw draws none, 13 steps after the start,
  with no profile view open.
- **Cause**: taken to be B69, a hover style that stays drawn after the
  pointer leaves; not looked into further.
- **Bug**: B69, open.
- **Follow-up**: B69's item in `TODO.md`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `kyubi-ctl` against the inbox's panel model, slip

- **Check**: the type check of the automation build
  (`e2e/harness/automation-build.sh`), run in the cloud container.
- **Change under test**: the inbox (D430), as first pushed to its
  branch.
- **What failed**: `kyubi-ctl`'s view of a panel does not cover the new
  `PanelModel::Inbox` (E0004).
- **Cause**: only the crates that were changed had been type-checked,
  not those that depend on them.
- **Bug**: none.
- **Follow-up**: this entry's commit prints the inbox's rows.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the egress inventory names a type, slip

- **Check**: `inventory_rows_name_code_that_exists` (`kyubi-e2e`), in
  `check.yml` on the branch.
- **Change under test**: the inbox (D431), row 44 of
  [privacy-and-security.md](privacy-and-security.md).
- **What failed**: the row named `mark_read::MarkReader`, which is no
  function.
- **Cause**: the test was not run in the container before the push.
- **Bug**: none.
- **Follow-up**: the row names `mark_read::run`, as the test reads it.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a proof of the broadcast's arguments, broken by a getter

- **Check**: `check-verus` on the feature's branch.
- **Change under test**: `Question::targets`, which gives the dialog the
  rooms to name.
- **What failed**: `broadcast`'s `lemma_a_message`, about how arguments
  without a flag are read: its postcondition was not proved.
- **Cause**: the proof left two steps to the solver, which found them or
  not depending on what else was in the module.
- **Bug**: none; the lemma is true.
- **Follow-up**: the proof states the word's first two bytes and calls
  the lemma on the four words.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a broadcast to a thread through the actor, slip

- **Check**: `kyubi-matrix`'s
  `a_broadcast_replies_in_a_thread_and_writes_in_its_room`, on its first
  run in the cloud container.
- **Change under test**: the test alone.
- **What failed**: it expected the plain body without its Markdown
  marks.
- **Cause**: a wrong expectation; `body` keeps what was typed (D180).
- **Bug**: none.
- **Follow-up**: the expectation is corrected.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, two `tor` login tests on Windows

- **Check**: `ci`'s `test (windows-2025)` on a shared landing run; Linux
  passed.
- **Change under test**: adding accounts over Tor (D312).
- **What failed**: in `kyubi-e2e`'s `tor_login`, one login ended with
  "Tor is not there", and one account never came to wait for Tor.
- **Cause**: the tests gave the fake helper 4 s to live. A login on the
  busy Windows runner took longer, so the helper died during the login
  in the one, and before the account first synced in the other.
- **Bug**: none in the app: a helper lost during a login ends it, and
  nothing goes out by another route.
- **Follow-up**: `kyubi-fake-tor --exit-once-exists FILE` ends the
  helper at a step the test chooses. A test of an order of events does
  not set it by a time.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a thread's question before a paste after a merge, real bug

- **Check**: the view test
  `wrong_account::a_copied_message_asks_in_a_thread`, in the cloud
  container, before the landing.
- **Change under test**: the branch of D350 and D351, merged with the
  opening and saving of received files (D300, D301).
- **What failed**: `enter` did not answer the question; the draft stayed
  empty.
- **Cause**: D300 binds `enter` in a thread panel to opening the
  selected message's file, in a context that did not know of the
  question.
- **Bug**: none that reached master; the two features had not met
  before.
- **Follow-up**: the thread's rows for opening and saving stand back
  while a paste asks, as the timeline's rows do.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, two receipt tests of the read-only guard beside SA-16

- **Check**: `a_read_only_room_shows_others_neither_receipt_nor_typing`
  and `a_typing_notice_ends_when_the_room_becomes_read_only`, in a local
  trial merge of features that wait to land.
- **Change under test**: the branch of D350 and D351, merged with the
  receipts that name their own account (SA-16).
- **What failed**: both; the actor refused the permits as another
  account's.
- **Cause**: the tests gave the actor a random `acct-id` and the permit
  the panel's. Nothing compared the two before SA-16.
- **Bug**: none; the refusal is right and the tests were wrong.
- **Follow-up**: both tests name one account.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, three view tests of the status bar on Windows, wrong check

- **Check**: `kyubi-ui`'s view tests, `test (windows-2025)` of the
  landing run 51187260747.
- **Change under test**: the status bar (D420).
- **What failed**: `a_hidden_bar_appears_for_a_message`,
  `a_narrow_bar_gives_up_its_keys_first` and
  `the_parts_are_taken_away_one_by_one`.
- **Cause**: hiding windows from screen capture is on by default on
  Windows, and GPUI's test window has no Win32 handle. So every test
  window with settings said in its bar that it could not be hidden,
  which covered the keys and kept a hidden bar drawn.
- **Bug**: none.
- **Follow-up**: a test build passes over the missing handle in
  `Workspace::apply_capture`, in the commit of this entry. The interface
  tests are run on Windows before the next landing.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a thread block in a room's own table, after a merge

- **Check**: `kyubi-settings`'
  `resolve::a_thread_block_decides_for_threads_alone`, run in the cloud
  container.
- **Change under test**: the merge of the settings lookups for threads
  (B261) with the sealed room settings (D146).
- **What failed**: every value came back unresolved.
- **Cause**: since D146 the store resolves nothing in a room until it
  was given the account's sealed settings, and the test, written before,
  gave none.
- **Bug**: none; the account's actor gives them before its first lookup.
- **Follow-up**: the test gives them.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a message left unsent, after the network was cut early

- **Check**: `kyubi-e2e`'s
  `outage::a_message_left_unsent_goes_out_in_the_next_run`, one run in
  the cloud container; six runs after it passed.
- **Change under test**: the merge of the send queue's tries (D320) with
  other features.
- **What failed**: the next run sent the first message again before the
  one left unsent.
- **Cause**: the test cut the network once the server had the message
  and not once the client had the answer, so the queue rightly kept it.
  It goes again under the same transaction ID, which a homeserver takes
  for the same message; the mock server counts requests. Inferred from
  the order in matrix-sdk 0.20.1's send queue, which stores "sent" and
  then reports it; the failing run itself was not traced.
- **Bug**: none in kyubi; the test's.
- **Follow-up**: the outage tests wait for the queue's own report before
  they cut the network.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `gui::the_form_for_a_new_account_logs_in`, bug

- **Check**: end-to-end, the gui tier on Linux, job 158026643199 of the
  shared landing run on a96bcc36.
- **Change under test**: settings and accounts as previews (D205),
  landing beside other features.
- **What failed**: `account_manager::RenameDevice` was refused with
  "select an account first" after the test had been to the settings.
- **Cause**: the selection was kept by panel, and the settings now
  replace the account manager's panel.
- **Bug**: B163.
- **Follow-up**: the fix in this entry's commit. The gui tier runs on no
  push to a branch, so a change to how views open has to run it on
  demand before it asks to land.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a test of a space edit that never ends, wrong check

- **Check**: `kyubi-matrix`'s
  `space_edits::an_account_with_the_level_adds_a_child_under_its_permit`,
  run in the cloud container on the merge that was about to land.
- **Change under test**: threads, spaces, pins and polls (D380 to D382),
  merged with sign-in (D310).
- **What failed**: the test's own checks passed, and then it used a
  whole core without end: 8 of 861 runs.
- **Cause**: `wiremock` 0.6.5 waits for its own locks with
  `futures::executor::block_on` when a `MockServer` is dropped. In an
  async test that happens inside one poll of tokio's. `tokio` 1.54.1
  lets a poll take a fixed number of steps, and a lock past them says
  "not yet" and wakes itself, which `block_on` answers by asking again,
  in the same poll, for ever. The test's last poll used the steps up in
  about one run in a hundred.
- **Bug**: none in kyubi.
- **Follow-up**: `Space::sent`, which that test ends with, begins a new
  poll; 0 of 891 runs hung after that. The other tests over a mock
  server can hang in the same way: `TODO.md`, "Mock servers dropped in a
  fresh poll".
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a test of the unpin that never ends, wrong check

- **Check**: `kyubi-matrix`'s
  `pins::an_unpin_sends_what_the_rule_and_the_sdk_send_in_the_end`, run
  in the cloud container on the merge that was about to land.
- **Change under test**: message search and room info (D360 to D362),
  merged with threads, spaces, pins and polls (D380 to D382), which
  brought the test.
- **What failed**: the test used a whole core without end, in 3 of 24
  runs with eight at a time.
- **Cause**: the one of the space edit's test above, by another way: a
  stack of the hung process shows `wiremock`'s `MockGuard` waiting for
  its lock in `drop`, inside a poll whose budget tokio had used up. This
  test drops one guard for each list it serves, several hundred in all.
- **Bug**: none in kyubi.
- **Follow-up**: both tests that serve a list under a guard run
  `tokio::task::unconstrained`, so their polls have no budget to use up;
  0 of 96 runs of the two hung after that. The rest is in `TODO.md`,
  "Mock servers dropped in a fresh poll".
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, a test of the first unread message that never ends, wrong check

- **Check**: `kyubi-matrix`'s
  `account::unread::tests::the_place_stays_when_the_receipt_moves_on`,
  run in the cloud container on the commit CI was checking.
- **Change under test**: message search and room info (D360 to D362),
  which brought the test.
- **What failed**: the test's own checks passed, and then it used a
  whole core without end: 4 of 52 runs of the library's tests with six
  at a time, and none of 3,152 runs of the test by itself.
- **Cause**: the one of the space edit's test (2026-12-22, above), as a
  stack of the hung process shows: `wiremock`'s `MockServer` waits for a
  lock in `drop`, in a poll that has used tokio's budget up.
- **Bug**: none in kyubi.
- **Follow-up**: the test begins a new poll before it ends; 0 of 403
  loaded runs hung after that. A new test over a mock server is to be
  run with others beside it, since by itself it hides this. The rest is
  in `TODO.md`, "Mock servers dropped in a fresh poll".
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a poll asked for again after an outage, wrong check

- **Check**:
  `kyubi-e2e::it outage::a_failed_poll_is_asked_for_again_after_an_outage`,
  run by another thread on the merge that was about to land.
- **Change under test**: threads, spaces, pins and polls (PL-26 in the
  shell).
- **What failed**: "no return asked for the votes again", in 4 of 7
  runs; 6 of 6 passed on another machine, in 15 to 23 of the 29 seconds
  they had.
- **Cause**: the test cut the network eight times. A wait that ended
  after a cut, but before the account showed `Offline`, asked into the
  dead network, and its request made the waits drawn before it void.
  Only the last returns counted, whose waits could be longer than the
  time left.
- **Bug**: none in the actor.
- **Follow-up**: the room holds twelve polls, each with a wait of its
  own, and the network goes once: 60 of 60 runs passed, and the test
  still fails when a return arms no wait.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a download test that reads the count of work too early

- **Check**:
  `downloads::a_file_is_fetched_to_be_saved_and_named_by_what_it_is` in
  `kyubi-matrix`, run by another session in a loaded cloud container; it
  failed once, and five runs of it alone passed.
- **Change under test**: none that reaches it; it is on master since
  1299661f (D300).
- **What failed**: the account counted one piece of work after the last
  answer, and the test expects none.
- **Cause**: a flaky test. The task answers first and leaves the count
  after, on purpose: otherwise `kyubi-ctl` could take the app for idle
  before the answer has reached it. The test could read the count in
  between.
- **Bug**: none.
- **Follow-up**: it waits for the count, for 5 s at most, as
  `a_fetch_ends_with_its_asker` did.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the registry's guard on settings of a space, wrong check

- **Check**: `registry::every_lost_value_has_one_that_stands_in_for_it`
  in `kyubi-settings`, in the whole test run after a merge of master.
- **Change under test**: `navigator.sort` may be set as narrowly as a
  space (D450).
- **What failed**: the test refused every setting whose max scope is
  `space`, and this is the first.
- **Cause**: the check was wider than its reason (Q425). A room's table
  that lost its pin stands in for the spaces it would have brought with
  the safest value of each setting that has a safety order. An order of
  a list has none, and the core names no value to stand in for it. An
  earlier run of the branch had stopped at the first failing test
  binary, a known failure without IPv6, and never came to this one.
- **Bug**: none.
- **Follow-up**: the test holds for settings with a safety order, and
  Q425 says so. The whole run uses `--no-fail-fast`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `kyubi-ui`'s tests on the Manage view's menus and keys, slip

- **Check**: the whole of `kyubi-ui`'s unit and view tests, run in a
  cloud container: 16 of 785 failed.
- **Change under test**: the Manage view (D471) and acting on members
  (D470), on their branch before they landed.
- **What failed**: ten walks of the palette met rows that did nothing
  where they were offered (removing a sender with no message selected,
  saving with nothing changed); two more found keys without a palette
  entry in the same place and actions the Standard keys did not reach;
  four tests listed the menus' and the member list's entries as they
  were.
- **Cause**: the new actions were bound and listed, but the palette was
  not told when each has something to do.
- **Bug**: none; it never left the branch.
- **Follow-up**: `idle()` names what each of them needs, the missing
  keys are bound, and the palette walks also start in a Manage view.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, a click handler that is no target of the hints, slip

- **Check**: `a11y::tests::every_click_handler_is_a_hint_target`.
- **Change under test**: the Manage view's controls keep a click to
  themselves, so that a field clicked into has the keys (B411).
- **What failed**: the element that does it has a click handler of its
  own, which the test's list did not name.
- **Cause**: the list was not extended; every control in that element is
  a target itself.
- **Bug**: none.
- **Follow-up**: the list names it, with why.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy and the network inventory on the Manage view, slip

- **Check**: `check.yml` on the branch (run 51209632350): clippy, and
  `inventory_rows_name_code_that_exists`.
- **Change under test**: the Manage view and its reads and writes.
- **What failed**: five clippy warnings in `kyubi-ui`, none of them
  about behaviour, and inventory row 56, which named a module where the
  test wants a function.
- **Cause**: neither was run before the push.
- **Bug**: none.
- **Follow-up**: the warnings are settled, and the row names the
  function that reads.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the view tests on Windows, the window's buttons

- **Check**: `kyubi-ui`'s tests in the landing's `test-ui` job on
  Windows (CI run 51183706071).
- **Change under test**: the accessibility contract.
- **What failed**: "a button that nothing can press", for minimize,
  maximize and close, in `a_failed_login_is_told_in_the_form`, the first
  view test the job ran.
- **Cause**: the bug the contract is for. It had run on Linux alone
  before, where the window manager draws those buttons in a test.
- **Bug**: B348 in [bug-ledger.md](bug-ledger.md).
- **Follow-up**: fixed, and the tests were run on Windows before the
  next landing.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, a thread's receipt after a merge without a conflict, real bug

- **Check**: reading the merge, and then
  `a_threads_receipt_follows_the_rooms_setting`, written for WA-2.
- **Change under test**: the branch of D350 and D351, merged with the
  settings lookups of threads (B260, B261).
- **What failed**: "mark thread read" no longer asked whether the room
  is read-only, so it could have sent a public receipt there.
- **Cause**: both sides had changed how `threads.rs` reads
  `privacy.receipts.public`. The merge took the other side's lines whole
  and reported no conflict there.
- **Bug**: none that reached master.
- **Follow-up**: threads ask `receipts::public_in` again, which now
  takes the thread. The gate honours a `[thread]` block too, with a test
  for a reply and a vote.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the checks on following the system's contrast, slips

- **Check**: `check.yml`'s rustdoc (run 51162423075), and clippy on
  `kyubi-platform` for macOS, in the cloud container.
- **Change under test**: `appearance.contrast` at `system` (D401).
- **What failed**: a public item's documentation linked a private one;
  `unnecessary_wraps` on a function that only macOS always answers.
- **Cause**: slips of style.
- **Bug**: none.
- **Follow-up**: both fixed before the landing.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the workspace walk on a merge of waiting features, bug

- **Check**: `kyubi-ui`'s
  `walk_tests::the_workspace_holds_under_a_random_walk` (property), in
  the cloud container.
- **Change under test**: sending pictures by default (D290), merged with
  the features that were landing before it.
- **What failed**: "stale frame", 45 quads only in the frame drawn,
  after a press, a split, the palette and a close.
- **Cause**: an open palette kept the element it was opened from after
  that element's panel had closed. The code was on master already; the
  change's new actions moved the walk's fixed seed to other steps.
- **Bug**: B239.
- **Follow-up**: this entry's commit fixes it.
- **Model**: `claude-opus-5-6`, in Claude Code; the model that wrote the
  code that failed was not looked up.

### 2026-12-22, clippy on the hand-drawn layout tests

- **Check**: `cargo clippy --workspace --all-targets -D warnings`, in
  the cloud container.
- **Change under test**: `tests/layout/refusals.rs` and
  `tests/layout/thread_places.rs` (B271 to B273).
- **What failed**: `unwrap_used`, `manual_assert_eq` and
  `assert_is_empty`, eight places in new test code.
- **Cause**: the tests had been built and run, not linted.
- **Bug**: none.
- **Follow-up**: rewritten as the lints ask.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the tests of a room's settings editor, slips

- **Check**: `cargo clippy --workspace --all-targets --locked` and
  `cargo test -p kyubi-matrix --test it room_settings`, in the cloud
  container; then six of `workspace::room_settings_tests`, merged with
  the accessibility contract of a landing that several features shared.
- **Change under test**: the editor of one room's settings (D146).
- **What failed**: `unwrap_in_result`, `map_unwrap_or`,
  `wrong_self_convention` and `redundant_closure` in the change; a match
  in `kyubi-ctl` without the panel's new fields; and the actor's test,
  which took the space for the room. In the merge: "a selected state and
  no Click", for the editor's one scope tab.
- **Cause**: style slips, and a test that took the first of the listed
  rooms, among which the space is. The tab named a scope that no action
  could choose.
- **Bug**: [B178](bug-ledger.md) for the tab, none for the rest.
- **Follow-up**: fixed before the commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, rustdoc on the module that asks for missed messages, slip

- **Check**:
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`, in the
  cloud container.
- **Change under test**: hearing of every message of a burst (D432).
- **What failed**: "public documentation for `notify` links to private
  item `missed`", in `kyubi-matrix`.
- **Cause**: a link to a private module from a public one's text.
- **Bug**: none.
- **Follow-up**: named in code font, before the commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, CI's clippy on the inbox's view tests, slip

- **Check**: `check.yml` on the feature's branch, `cargo clippy` with
  `build.warnings` set to deny.
- **Change under test**: the inbox (D430, D431).
- **What failed**: `clippy::assert_is_empty`, one place in
  `view_tests/inbox.rs`, and by a look at the container's log two in
  `kyubi-matrix`'s tests of missed messages (D432).
- **Cause**: the same lint ran in the cloud container as a warning,
  which ends with success; only its exit status was read. A merge added
  a third, `unnested_or_patterns`, in a `match`.
- **Bug**: none.
- **Follow-up**: rewritten as the lint asks, and the container's run
  denies warnings too.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `edit_account::require_tor_reaches_an_account_that_restarts`, flake

- **Check**: integration test of `kyubi-matrix`, in the cloud container,
  with the whole suite at three tests at a time.
- **Change under test**: the inbox by messages (D433 to D437), merged
  with the privacy dashboard and a restart of Tor (D590 to D593). The
  test came with D540 and none of the three changes it.
- **What failed**: it was still running after 16 minutes, the last of
  745 tests. The program held 3 GB by then. Two threads of an account's
  runtime were busy, and the test's own thread slept.
- **Cause**: not known. No stack was taken of the hung run, and it did
  not come again: 100 runs by itself, 185 of its module and two of the
  whole suite ended, all beside other work. The mock server answers each
  sync at once and keeps every request, which explains the two threads
  and the memory once a test hangs, but not the hang. A `wiremock`
  server dropped in a poll whose budget is used up, as in the entries
  around this one, would have kept the test's thread busy.
- **Bug**: none found.
- **Follow-up**: none. The next one that sees it takes a stack
  (`gdb -p <pid> -batch -ex 'thread apply all bt'`) before it stops the
  program.
- **Model**: not looked up.

### 2026-12-26, `edit_account::require_tor_reaches_an_account_that_restarts` again, wrong check

- **Check**: integration test of `kyubi-matrix`, in the cloud container,
  with the suites of five crates at three tests at a time.
- **Change under test**: the older photos on the privacy dashboard
  (D584), which touches neither restarts nor Tor.
- **What failed**: it was still running after nine minutes.
- **Cause**: the stacks show the account's runtime busy with its
  connection to the mock server, so it was connected directly. The test
  asks for a restart and then turns the setting on. Where the restart
  has ended between the two, `require_tor_of` finds nothing to hold
  back, and the test waited without end for a stop. Kyubi itself is not
  concerned: the window looks at each new actor when it takes it over.
  With two seconds between the two lines it happens every time.
- **Bug**: none.
- **Follow-up**: the test tries again where the account got connected,
  in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, two tests over a mock server that never end, wrong check

- **Check**: `kyubi-matrix`'s `downloads::a_row_names_its_file`, once in
  a run of the whole suite, and
  `mark_read::a_reply_that_is_newest_keeps_no_count`, in 1 of 31 runs
  with eight at a time, in the cloud container.
- **Change under test**: the inbox (D430 to D432), which brought the
  second test.
- **What failed**: each used a whole core without end.
- **Cause**: the one of 2026-12-22, a `wiremock` server dropped in a
  poll whose budget tokio had used up; the stack of the first shows it
  in `MockServer::verify`.
- **Bug**: none in kyubi.
- **Follow-up**: `tests/mock_server.rs` holds a server that is dropped
  on a thread of its own. Its test uses the budget up first: a plain
  server spins there every time, this one does not. The rest is in
  `TODO.md`, "Mock servers dropped in a fresh poll".
- **Model**: `claude-opus-5-6`, in Claude Code; the model that wrote the
  first test was not looked up.

### 2026-12-22, the view tests of the profile switcher, slips and one bug

- **Check**: `kyubi-ui`'s tests, in the cloud container.
- **Change under test**: the profile switcher (D240, D241) and moving an
  account (D242).
- **What failed**: the keymap test that no default chord needs `AltGr`;
  the palette tests that every entry offered does something; the login
  test that a new account takes its profile's settings; the tests of a
  disconnect without an account manager; and the mouse test of the chip.
- **Cause**: `secondary-shift-[` and `]` need `AltGr` on many layouts;
  the palette offered profile actions in a workspace without a stage; a
  login replaced the manager's settings by defaults when nothing reads
  settings; saving and stopping returned early without a manager; and
  the chip opened what its own press had closed.
- **Bug**: B190; the others were caught before anything used them.
- **Follow-up**: the chords are `secondary-shift-pageup` and `pagedown`;
  the rest is fixed in the change.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, the lint job on the profiles component

- **Check**: `check.yml`'s `lint` (`verusfmt --check`), and rustdoc with
  warnings denied in the cloud container.
- **Change under test**: component 92 and the profile switcher.
- **What failed**: verusfmt 0.7.4 cannot parse a match arm of several
  character ranges (`'a'..='z' | '0'..='9' | '_'`), and the rest of
  `profiles.rs` was not in its format. Rustdoc found four links to items
  that had been renamed.
- **Cause**: verusfmt was not in the container, so the file was
  formatted by hand and the lint job read late; the links were in module
  comments that no compiler reads.
- **Bug**: none.
- **Follow-up**: the arm is a guard with `matches!`; verusfmt's release
  for Linux runs in the container.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the first run of the saved layouts' tests

- **Check**: `kyubi-ui`'s tests, `kyubi-matrix`'s `log_events`, and
  clippy with warnings denied, in the cloud container.
- **Change under test**: saved layouts (D480).
- **What failed**: four of the change's own tests; the list of a tab
  menu's entries and the palette's "Show the" entries; the pinned list
  of log events; `redundant_closure_for_method_calls`,
  `useless_conversion` and `semicolon_if_nothing_returned`.
- **Cause**: the new tests split the centre with a new tab beside the
  room and then opened into the old group; the others name what the
  change adds.
- **Bug**: none in the views; B430 was found by the second check of
  component 116 while it was written.
- **Follow-up**: the tests open a room beside another; the lists hold
  the new entries; the palette's entry says "List the layouts".
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, clippy on `message_edit`'s stubs, slip

- **Check**: `check` on the thread's branch, type check and clippy, on
  Linux, jobs 51104944807 and 51106416618.
- **Change under test**: the draft of the frozen spec of component 93
  (D250), whose bodies are stubs.
- **What failed**: `let_underscore_drop` on a stub that named its unused
  argument, then `needless_pass_by_value` on `begin_edit`.
- **Cause**: a stub takes arguments by value that only its proved body
  uses up.
- **Bug**: none.
- **Follow-up**: `d62389b5` and `11987579`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `kyubi-ui` after deleting joined the pool's actions, slip

- **Check**: `check` on the thread's branch, type check, on Linux, job
  51108115684.
- **Change under test**: component 93's branch, which added a variant to
  the core's actions on a message.
- **What failed**: `workspace/pool_confirm.rs` did not build: a `match`
  lacked the new variant.
- **Cause**: only the core crate had been built before the push.
- **Bug**: none.
- **Follow-up**: the same branch.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `message_edit::a_deletion_asks_first`, slip

- **Check**: view test, in a cloud container, before the first push of
  the window's side.
- **Change under test**: editing and deleting in the window (D250).
- **What failed**: the timeline panel took the deletion question's keys
  but did not draw the question; the thread panel did.
- **Cause**: the timeline's list of questions was not given the new one.
- **Bug**: none; it was never pushed.
- **Follow-up**: `render_confirms` draws it.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `message_edit`'s test of what can't be edited, wrong check

- **Check**: view test, in a cloud container.
- **Change under test**: as above.
- **What failed**: the test expected `e` to refuse a message that is
  still being sent, and it opened.
- **Cause**: the test's. D250 lets a waiting message be edited; only one
  that failed can't be.
- **Bug**: none.
- **Follow-up**: the test uses a failed message.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `an_action_is_offered_wherever_a_key_runs_it`, slip

- **Check**: view test of the palette, in a cloud container.
- **Change under test**: as above.
- **What failed**: `composer::EditLast` and `timeline::CopyText` have
  keys where the palette did not offer them.
- **Cause**: the catalogue's rows named the timeline alone, and `y` had
  just been bound in thread panels.
- **Bug**: none.
- **Follow-up**: both rows name every context their keys have.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, a thread's question before a deletion, after a merge

- **Check**: `kyubi-ui`'s
  `view_tests::message_edit::a_thread_panel_edits_and_deletes`, run in
  the cloud container.
- **Change under test**: the merge of message edits and deletions (D250)
  with received files and the image viewer (D300, D301).
- **What failed**: `enter` in the question "delete this message?" of a
  thread panel deleted nothing.
- **Cause**: the new key that opens a message's image had a key context
  of its own for thread panels, which did not know of the question, so
  the key went to the message behind it.
- **Bug**: none on master; it needs both changes.
- **Follow-up**: the key uses the keymap's one context for a thread's
  rows, `THREAD_ROW`, which excludes the question.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, rustdoc and clippy after a merge, slip

- **Check**: `cargo doc` with warnings denied and clippy over the
  workspace, run in the cloud container.
- **Change under test**: the merge of drafts, mentions and the emoji
  picker (D410 to D412) with the quick switcher (D370) and received
  files (D300, D301).
- **What failed**: a doc link in `kyubi-core::completion` named a target
  its label resolves to; `large_enum_variant` on the panels' snapshot
  model; a wildcard in the palette that stood for one variant.
- **Cause**: the link was written before the module imported the type.
  The other two needed both sides: the timeline's snapshot grew by
  fields of each, and the palette lost its third list on one side.
- **Bug**: none.
- **Follow-up**: the commit that adds this entry; the snapshot's menu
  and picker are boxed.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, forwarding a message with a spoiler to a room not opened yet

- **Check**: `kyubi-ui`'s
  `view_tests::forward::a_spoiler_is_not_shown_by_forwarding_it`, run in
  the cloud container.
- **Change under test**: forwarding messages (D252).
- **What failed**: a message with a spoiler was refused in a room whose
  composer reads Markdown, and would hide it again.
- **Cause**: a room's settings are read when it is first opened, so
  right after opening it the composer was taken for one without
  Markdown.
- **Bug**: none on master; fixed before the first commit of the code.
- **Follow-up**: a text waits until the room's settings are read.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, two tests of sends that failed, beside the retries, wrong check

- **Check**: `kyubi-matrix`'s
  `message_edits::taking_back_what_waits_sends_nothing` and a test that
  a start alone sends nothing, in a cloud container, on a merge.
- **Change under test**: what was not sent (D251), merged with the send
  queue's own retries (D320).
- **What failed**: more requests than the tests allowed.
- **Cause**: they expected what failed on the way to wait for the user,
  and the account now sends it again after a delay and at its first step
  into `Syncing`. The bar over the composer said the same thing.
- **Bug**: none; the two were never on `master` together.
- **Follow-up**: the bar says when Kyubi keeps trying, the tests set the
  delays, and one holds that a send goes by itself.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, forwarding under the accessibility contract, slip

- **Check**: the contract every view test's frames are held to (D400),
  in a cloud container, on a merge: 17 tests of `view_tests/forward.rs`.
- **Change under test**: forwarding a message (D252), whose room list is
  the quick switcher's.
- **What failed**: "the focus on TextInput "Filter rooms" says nothing
  of the selected ListBoxOption".
- **Cause**: `Palette::chosen_name` asked for the switcher's own listing
  where it meant any listing of places.
- **Bug**: none; it was never on `master`.
- **Follow-up**: it asks `Listing::lists_places`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-22, `key_pool_decrypts_for_another_account_of_the_profile`, slip

- **Check**: end-to-end test (T1a), run in a cloud container before the
  landing.
- **Change under test**: deleting messages (D250).
- **What failed**: "an unconfirmed deletion of a pooled row is refused":
  it was, but as a send to confirm (`ConfirmSend`).
- **Cause**: the account asked its send-as check before the key pool's
  question, as replies did until B57 was fixed: a session could count as
  confirmed by a deletion that is then refused.
- **Bug**: none; it was never on `master`.
- **Follow-up**: a deletion asks the key pool first
  (`check_and_change`), and again under the permit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `check` on a branch, one line of the emoji picker twice, slip

- **Check**: CI job `check`, runs 51218736938 and 51219691751.
- **Change under test**: the emoji picker's choice spoken to a screen
  reader (D411).
- **What failed**: clippy's `redundant_closure_for_method_calls`, and
  then rustc's `unused_qualifications` on the line that mended it.
- **Cause**: clippy ran locally without `CARGO_BUILD_WARNINGS=deny`, so
  it ended with 0, and the second time its last lines were read for an
  error and not for a warning.
- **Bug**: none.
- **Follow-up**: the local run denies warnings as CI does.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `message_edits::a_thread_s_row_is_changed`

- **Check**: integration test of `kyubi-matrix`.
- **Change under test**: editing messages (D250), fitted to read-only
  rooms (D350).
- **What failed**: deleting a row that a thread does not hold was
  refused as held back instead of as no such row.
- **Cause**: the test's own settings route answers the settings it names
  and `None` for any other, and the new gate rightly refuses while it
  cannot read `composer.read_only`.
- **Bug**: none.
- **Follow-up**: the route answers that setting too.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the read-only gate's tests hang when their server goes

- **Check**: `kyubi-matrix`'s `it` tests, run by two other threads on a
  merge with this branch; then 60 runs of `read_only::`, four at a time.
- **Change under test**: the branch of D350 and D351.
- **What failed**: a test of `tests/read_only.rs` spun on one core and
  never ended, in 1 of the 60 runs.
- **Cause**: wiremock's `MockServer` waits for a lock in its drop,
  inside one poll, and tokio no longer serves a poll that has used up
  its budget. The unpin test hung the same way.
- **Bug**: none in kyubi.
- **Follow-up**: each of these tests drops its server in a fresh poll
  (`Rooms::end`): 0 of 400 runs hung.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the a11y tier on Windows after a landing, bug

- **Check**: `gui-windows` of `ci.yml` on master at `405f69e8`, run
  51213287486, which no landing waits for.
- **Change under test**: none that reaches it; the same commit had
  passed the same job before it landed (run 51205690004).
- **What failed**: `a11y::every_view_meets_the_accessibility_contract`:
  "which-key: no \"Pending keys\" status with hints after `g`".
- **Cause**: a timer that Windows fired a fraction of a millisecond
  early, and an overlay that then judged by another clock and did not
  look again.
- **Bug**: [B346](bug-ledger.md).
- **Follow-up**: fixed in this entry's commit. The run's log does not
  show the timer, so the cause rests on the code and on a measurement of
  such timers on the same kind of machine.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the endpoint's test of keys left waiting, slip

- **Check**: `kyubi-automation`'s
  `copy_tests::keys_left_waiting_are_dropped`, run by another feature's
  session on a merge of the waiting landings.
- **Change under test**: the fix of [B346](bug-ledger.md).
- **What failed**: the last assert, "left [], right [Ok(Made)]", three
  times of three.
- **Cause**: the test leaves `f8` waiting and expected GPUI's one second
  to end the wait. The list of pending keys, which never opened under
  the test's clock before the fix, opens now and holds the sequence, as
  it always did in the app. Only `kyubi-ui`'s tests had been run before
  the landing was asked for.
- **Bug**: none; the test now ends the wait with a key that is not part
  of the sequence.
- **Follow-up**: the tests of every crate that depends on `kyubi-ui` run
  before the landing is asked for again.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `verusfmt --check` and name resolution on the drafts of the typed Matrix names, slip

- **Check**: `just lint` (`verusfmt --check`), lint, in `check.yml` runs
  51204996399 on `521aab58` and 51205652909 on `e32f657a`; and Verus, in
  `check-verus` run 51204996396 on `521aab58`.
- **Change under test**: the drafts of the spec of MT-9 to MT-16
  (component 112).
- **What failed**: verusfmt's layout of the new functions, twice; and
  `crate::ids::spec_format_matrix_to` did not resolve.
- **Cause**: verusfmt and Verus are not installed in the cloud
  container, so the layout was written by hand; and `ids` does not name
  every specification function of its private `ids::uri`, which
  `cargo check` does not see, since the import is for Verus alone.
- **Bug**: none.
- **Follow-up**: `e32f657a` names the function in `ids.rs`, and
  `c1de0f1f` has verusfmt's layout, taken from the check's own diff.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy and the gate's script on the proof of the typed Matrix names, slips

- **Check**: `cargo clippy -p kyubi-core --all-targets --locked`, in the
  cloud container; and `cargo verus verify` through `on-ci.yml` (run
  51240045699).
- **Change under test**: the bodies and proofs of MT-9 to MT-16
  (component 112).
- **What failed**: `non_shorthand_field_patterns` for a
  `let Address { from, to } = ..` inside `verus!`; and the gate's run
  stopped on warnings, with no error of Verus.
- **Cause**: `verus!` writes the shorthand pattern out, so the lint
  fires on code that has it short. `on-ci.yml` denies warnings, which
  Verus prints for what its macro adds; `just verus` allows them, and
  the script called cargo itself.
- **Bug**: none.
- **Follow-up**: the fields are read by name; and the script sets
  `CARGO_BUILD_WARNINGS=warn`, as verus.md says now.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the interface work's tests on the proved core, wrong check

- **Check**: the unit tests `typed_links::tests::every_form_is_a_link`
  (`kyubi-matrix`) and
  `workspace::rich_rows::tests::a_typed_matrix_name_is_a_link`
  (`kyubi-ui`), run in a container.
- **Change under test**: the timeline's links for typed Matrix names
  (D269), written against the core's stubs and run once they were
  proved.
- **What failed**: each expected `%3A` and `%40` in a `matrix.to` link
  where `format_matrix_to` leaves `:` and `@` as they are.
- **Cause**: the expected links were written from memory of the Matrix
  specification's examples and not from the core's function.
- **Bug**: none.
- **Follow-up**: the expected links corrected in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the interface work merged with high contrast, slip

- **Check**: the unit test `a11y::tests::a_faded_element_asks_the_theme`
  (`kyubi-ui`), run in a container.
- **Change under test**: the words "Loading…" of a list that fills
  slowly (D268), merged with the high-contrast themes (D400), which
  landed first.
- **What failed**: "`workspace/timeline_view.rs` fades an element in
  every theme".
- **Cause**: the words faded in over a third of a second. The rule and
  its test came with D400, after they were written.
- **Bug**: none on master.
- **Follow-up**: they now come at once, whole, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the interface work's view tests on Windows, wrong check

- **Check**: the view test
  `zoom_tests::the_bars_field_keeps_its_room_at_the_largest_zoom`
  (`kyubi-ui`), run on Windows through `on-ci.yml`. It passed on Linux.
- **Change under test**: the window bar's field, which stands between
  the bar's ends where there is no room to centre it (B217).
- **What failed**: the field is 970 px wide and not 630 px.
- **Cause**: on Windows kyubi draws the window's three buttons, which
  need more room than the test's window had at 300 %. The bar did what
  it should there.
- **Bug**: none.
- **Follow-up**: the test's window is as wide as centring takes with the
  buttons, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the two-user verification test, real bugs

- **Check**: `kyubi-e2e`'s T1a test
  `e2ee::sas_verification_between_two_users_verifies_both_identities`,
  in a run of all encryption tests against a local tuwunel.
- **Change under test**: a merge of waiting features, which could not
  reach the test.
- **What failed**: "timed out waiting for the request to be ready" after
  60 seconds, as once in CI on 2026-12-17 (job 154174021608).
- **Cause**: two gaps between the SDK's two syncs, which the test meets
  by chance.
- **Bug**: [B450 and B451](bug-ledger.md).
- **Follow-up**: fixed in this entry's commit
  ([D394](architecture.md#decision-records)); 72 runs, six at a time,
  passed within 13 seconds each.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the build of the fuzz targets, slip

- **Check**: `cargo check --locked --bins` in `fuzz/` with warnings
  denied, run by another feature's session on a merge of the waiting
  landings.
- **Change under test**: mentions in the composer's Markdown (D410).
- **What failed**: `typed_with` is never used, in the target
  `composer_markdown`, which includes the source of `markdown.rs`.
- **Cause**: the function was added for the actor alone. Neither
  `just clippy` nor `check.yml` builds the fuzz targets.
- **Bug**: none.
- **Follow-up**: this entry's commit. The target now reads each draft
  with its `@` and `#` words as mentions too, with and without Markdown;
  183,820 inputs in 150 s found nothing.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the pinned list of log events without three of them, slip

- **Check**: `kyubi-matrix`'s
  `log_events::declared_events_match_the_pinned_list`, run by another
  feature's session on a merge of the waiting landings.
- **Change under test**: moderation (D470 to D473), which declares
  `account.person_moderated`, `account.room_edited` and
  `account.room_admin_read`.
- **What failed**: the three events were not in the snapshot.
- **Cause**: before the landing was asked for, only the test modules
  thought to be concerned had been run in `kyubi-matrix`.
- **Bug**: none; the three events are pinned now.
- **Follow-up**: all tests of the changed crates and of those that
  depend on them ran before the landing was asked for again.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the session file's fuzz target after saved layouts, slip

- **Check**: the `fuzz` workflow on the shared landing `1f897473`, run
  51241565221.
- **Change under test**: saved layouts (D480), with the features that
  rode in the same run.
- **What failed**: the build of `session_file`: `LayoutFile::of` and
  `panels`, four functions of `SavedLayouts` and `Windows::layouts` are
  never used there, and that build denies warnings.
- **Cause**: the target includes the source of
  `workspace/session_file.rs`, and `fuzz/` is a workspace of its own,
  which the checks before the landing did not build.
- **Bug**: none.
- **Follow-up**: the target expects the unused calls, with the reason.
  `cargo check --locked --bins` in `fuzz/` finds this in a minute,
  without the nightly toolchain; it runs before the landing is asked for
  again.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, a reviewed file sent twice gets no second answer, test

- **Check**: `kyubi-matrix`'s
  `a_reviewed_file_goes_to_a_room_and_a_thread_as_their_settings_allow`,
  on its first run.
- **Change under test**: a file sent to several rooms
  ([D232](architecture.md#decision-records)).
- **What failed**: the second of two sends was uploaded, its message was
  never sent, and no answer came in a minute.
- **Cause**: the mock homeserver gave both uploads the same address, so
  matrix-sdk's store most likely refused the second under a key it had
  already (inferred, not traced). A homeserver gives every upload an
  address of its own.
- **Bug**: none in kyubi. A server that did repeat an address would have
  the send end after the wait of D232, reported as not sent.
- **Follow-up**: the test's server gives each upload its own address.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `inventory_rows_name_code_that_exists`, slip

- **Check**: `kyubi-e2e`'s inventory test, before the landing.
- **Change under test**: a file sent to several rooms (D232).
- **What failed**: "row 46: `kyubi_matrix::account::threads` is a
  function".
- **Cause**: the row named a module where it names functions.
- **Bug**: none; the row names `queue_reply`.
- **Follow-up**: none.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `kyubi-matrix` does not compile beside two other features, limit

- **Check**: `cargo clippy` on a trial merge of the landings that wait.
- **Change under test**: a file sent to several rooms (D232), with the
  composer's mentions (D410) and the person panel (D440).
- **What failed**: "queries overflow the depth limit", while the
  compiler laid out `Timeline::send`'s future.
- **Cause**: each `async fn` that awaits another adds to the depth, and
  the account actor's commands go down many. Each feature compiled
  alone.
- **Bug**: none; the two deepest calls of a broadcast are boxed.
- **Follow-up**: a change that adds a level under the actor boxes the
  call. The compiler's own hint, a higher limit, was not needed.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the workspace walk's paint order on two overlays, wrong check

- **Check**: `workspace::walk_tests` with `WALK_CASES=900` and `SEED=77`
  in the cloud container; the paint-order rule (`paint::crossings`).
- **Change under test**: the docks, zoom and strips drawn as the core
  says (B277). The first of the two fails on master before it as well.
- **What failed**: "1 border(s) painted over a fill that overhangs their
  element": the palette's own border over an avatar under it of which
  two pixels showed, and the box of a tooltip over the marks of the rail
  under it.
- **Cause**: the rule passes over a fill that reaches outside the
  overlay, and took each of these, which lay wholly under one, for a
  part of it. An overlay is drawn after all it covers, so what was drawn
  before its first quad is under it.
- **Bug**: none.
- **Follow-up**: this entry's commit judges by that order, with a case
  for each in `paint`'s tests.
- **Model**: `claude-opus-5-6`, in Claude Code; the model that wrote the
  rule was not looked up.

### 2026-12-23, the workspace walk with seed 303, bug

- **Check**: `kyubi-ui`'s `the_workspace_holds_under_a_random_walk` with
  `SEED=303 WALK_CASES=600`, in the cloud container.
- **Change under test**: the docks, zoom and strips drawn as the core
  says (B277), which the walk now judges. Seeds 101 and 202 passed.
- **What failed**: "the focused element is not in the frame drawn".
- **Cause**: B279, older than the change.
- **Bug**: [B279](bug-ledger.md).
- **Follow-up**: fixed in this entry's commit; the steps are a test of
  their own.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the workspace walk with seed 505, bug

- **Check**: `kyubi-ui`'s `the_workspace_holds_under_a_random_walk` with
  `SEED=505 WALK_CASES=400`, in the cloud container.
- **Change under test**: the docks, zoom and strips drawn as the core
  says (B277), merged with the features that landed the same morning.
- **What failed**: "stale frame", the thumb of the settings' scroll bar.
- **Cause**: B470, older than the change.
- **Bug**: [B470](bug-ledger.md).
- **Follow-up**: fixed in this entry's commit; the steps are a test of
  their own.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, new settings tests on Windows, slip

- **Check**: `cargo nextest run` on Windows, by `on-ci` run 51268220827,
  before the landing.
- **Change under test**: `kyubi-settings`' `tests/unread_any_value.rs`.
- **What failed**: the build: "constant `DANGLING` is never used". A
  link to nothing is made on Unix only.
- **Cause**: the constant lacked the `cfg` of its uses.
- **Bug**: none.
- **Follow-up**: fixed before the landing.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `message_edit::an_edit_left_behind_ends`, wrong check

- **Check**: `kyubi-ui`'s view tests, on the merge of drafts by room
  (D412) with saved layouts (D480).
- **Change under test**: a draft belongs to its room, so a layout keeps
  none of its own.
- **What failed**: after another layout was opened over an edit, the
  test expected the same room's composer there to be empty; it held the
  draft that the edit had put aside.
- **Cause**: the test stated the earlier rule, a draft for each panel.
- **Bug**: none.
- **Follow-up**: the test expects the room's draft now.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`, bug

- **Check**: the `gui` tier in CI's `gui-windows`, on a landing (run
  51268412995); `gui-linux`, on a wider screen, passed.
- **Change under test**: the composer's emoji button (D411).
- **What failed**: "the composer is labelled": hint mode had no label
  for the composer of a narrow panel.
- **Cause**: the text field had no width left. Read from the code and
  measured in a view test, not on the runner.
- **Bug**: B359.
- **Follow-up**: a view test draws the composer in narrow windows, so
  that the next button is caught before a landing.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `e2ee::a_device_that_an_old_answer_made_unverified_heals`, upstream

- **Check**: `kyubi-e2e`'s 27 `e2ee` tests in the cloud container, on
  the merge that was to land; one of about 15 runs of the suite failed.
- **Change under test**: the healing of a device (D393) and its tests.
- **What failed**: within 60 s the relay kept no answer to a key query
  that names both of the user's devices.
- **Cause**: most likely B457, found in the next entry's test an hour
  later; not shown for this one, which passed 378 more runs alone. In
  nearly all of those exactly one query names both devices.
- **Bug**: [B457](bug-ledger.md).
- **Follow-up**: the relay sends the query again itself
  (`Relay::keep_again`) until an answer names both.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the end-to-end test of SAS with a peer device times out, upstream

- **Check**: the same tests, repeated after the entry above; then 12
  copies of
  `e2ee::sas_verification_between_a_peer_device_and_kyubi_ends_trusted`
  at a time.
- **Change under test**: none that reaches it; as on 2026-12-21 and
  2026-12-22.
- **What failed**: "timed out waiting for the incoming request", though
  the peer asks twice since the entry of 2026-12-22. Of the 12 copies,
  each met it within five runs.
- **Cause**: kyubi was starting as the peer logged in, and never asked
  for the keys of the new device. The earlier entry's reading, a key
  query that returns late, explains only some of the runs.
- **Bug**: [B457](bug-ledger.md).
- **Follow-up**: before the peer, or the second device, asks again, one
  more device logs in, so that the server announces the change.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the relay test of a cut upload on Windows, test

- **Check**: `kyubi-matrix`'s tests on Windows, through `on-ci.yml`.
- **Change under test**: an account's own tokio runtime (D233).
- **What failed**: `require_tor::requiring_tor_cuts_an_upload_under_way`
  found the whole file read by the relay.
- **Cause**: Windows takes a write of any size whole and goes on sending
  it after the connection is closed (16 MiB at once, measured with a
  socket nobody reads), and over plain HTTP the SDK writes a file in one
  piece. A first guess, that the relay read too fast, was wrong: with a
  paced relay the test failed again.
- **Bug**: none for a real account, whose TLS hands over 64 KiB at a
  time at most.
- **Follow-up**: on Windows the test checks that every connection closes
  and that the file is not said to be sent.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `every_lint_exception_is_a_sanctioned_site`, slip

- **Check**: the `inventory` test, in the `lint` job of `check.yml`.
- **Change under test**: a test's relay, which connects to the mock
  homeserver (D233).
- **What failed**: its `relayed` was no sanctioned site.
- **Cause**: the site was added to the list of constructors and not to
  the list of exceptions.
- **Bug**: none.
- **Follow-up**: both lists and
  [rust.md](implementation/rust.md#sanctioned-sites) name it.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `notify::facts::one_profile_names_an_event_once_for_every_account` and `threads::a_thread_reopened_after_a_synced_reply_names_its_root_again`, flake

- **Check**: integration tests of `kyubi-matrix`, in a cloud container
  beside other test programs.
- **Change under test**: merges of features that wait to land, none of
  which touches either test.
- **What failed**: each never ended once in a run of the whole suite.
  The first also did in 2 of 72 runs by itself beside two other test
  programs, though it began a new poll before its servers were dropped;
  112 later runs under load all ended, so no stack was taken.
- **Cause**: not seen in a hung run. Taken to be the one above of
  `wiremock` 0.6.5 waiting for its locks with `block_on` in a poll that
  has used tokio's budget up: `MatrixMockServer::sync_room` drops a
  scoped mock in the middle of both tests, where a new poll at the end
  does not help.
- **Bug**: none.
- **Follow-up**: both run unconstrained, as the tests of pins do. The
  TODO item on mock servers dropped by themselves holds the rest.
- **Model**: not looked up; the first came with 22209379 or before it.

### 2026-12-23, `e2ee::sign_out_ends_the_device_on_the_server_and_stop_ends_the_actor`, flake

- **Check**: end-to-end test (T1a), run in a cloud container.
- **Change under test**: editing messages (D250), fitted to read-only
  rooms, neither of which touches the end of an actor.
- **What failed**: "the stopped actor takes no command": it took one, in
  1 of 9 runs.
- **Cause**: the actor answered `Stop` and closed its command channel
  after that, so a caller that was quick enough found it open. Nothing
  read the command.
- **Bug**: none a user could meet: the account's model is gone by then.
- **Follow-up**: ending every connection of a stopped account (D233)
  closes the channel before the answer.
- **Model**: not looked up.

### 2026-12-23, `cargo check` of the fuzz target `composer_markdown`

- **Check**: type check of the `fuzz/` workspace, run by hand.
- **Change under test**: hiding spoilers in the message search (B442).
- **What failed**: `markdown.rs` now calls the crate's `html` module,
  and the target includes that file alone, where there is no such
  module. `check.yml` does not build `fuzz/`, so the landing's own fuzz
  run would have been the first to fail.
- **Cause**: the change.
- **Bug**: none.
- **Follow-up**: the target includes the parser too, and reads back the
  HTML it made as the search does.
- **Model**: Claude Opus 5.6.

### 2026-12-23, `account::search::tests::a_result_never_gives_a_spoiler` and `outage::a_stop_ends_an_account_in_the_middle_of_a_request`

- **Check**: tests of `kyubi-matrix` and `kyubi-e2e`, in a cloud
  container, on the features that wait for one landing put together.
- **Change under test**: hiding spoilers in the message search (B442),
  with the slash commands and the encryption work.
- **What failed**: the first expected "[Spoiler]" where the slash
  commands' plain text names a spoiler's reason too, "[Spoiler for
  film]". The second counted one more sync after a stop, 48 for 47.
- **Cause**: of the first, both features change what `plain_text` says
  and neither knew of the other. Of the second, not seen again in 12
  runs by itself; taken to be a request already under way on a loaded
  machine, which the test counts from the moment `Stop` is answered.
- **Bug**: none.
- **Follow-up**: the search's test takes a spoiler without a reason.
  Ending every connection of a stopped account (D233) is to settle the
  second.
- **Model**: Claude Opus 5.6.

### 2026-12-23, `message_edits::drafts_given_before_a_stop_are_written`, bug

- **Check**: `test (windows-2025)`, in the landing run of a change to
  how docks are drawn, which does not reach the test.
- **Change under test**: none; drafts (D412) were on master.
- **What failed**: of two drafts given just before a stop, the first got
  no answer: `[Err(Closed), Ok(true)]`.
- **Cause**: the stop came while the first was being carried out, which
  happens on a slow machine only.
- **Bug**: B490.
- **Follow-up**: a unit test drops the write at each point where it
  waits, so it does not depend on the machine's speed.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the composer's fuzz target after `/spoiler`, slip

- **Check**: `check.yml` on the branch (run 51273976818), before any
  landing.
- **Change under test**: the slash commands (D461), whose `/spoiler`
  added `hidden_with` to `kyubi-matrix`'s `markdown.rs`.
- **What failed**: `fuzz/` compiles that file by itself with warnings
  denied, and nothing there called the new function.
- **Cause**: `fuzz/` is a workspace of its own, which clippy over the
  root workspace does not see, as with the session file above.
- **Bug**: none.
- **Follow-up**: `composer_markdown` runs `hidden_with` too, and asserts
  that what plain clients show tells nothing of the hidden text. The
  same claims held for 20,000 random drafts in a property test run once.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `a_result_never_gives_a_spoiler` beside `/spoiler`, slip

- **Check**: `kyubi-matrix`'s unit tests on a trial merge of the slash
  commands with a feature that also waited to land, before either did.
- **Change under test**: `/spoiler --reason` (D461), which had the plain
  text of every spoiler name its reason.
- **What failed**: search, which masks received messages with the same
  function, gave "[Spoiler for film]" where its test wants "[Spoiler]".
- **Cause**: one function served the message being sent and, on the
  other branch, those received. The two merged without a conflict.
- **Bug**: none, nothing had landed.
- **Follow-up**: `hidden_with` alone writes the reason, into the message
  it makes.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the palette's entries for a room's level, slip

- **Check**: `kyubi-ui`'s `every_entry_does_something_from_*`, before
  any push.
- **Change under test**: `notifications::Levels` and `SetLevel` (D500).
- **What failed**: each new entry said "Refused: the account has
  stopped".
- **Cause**: the test's stand-in for an account dropped the question for
  a room's settings unanswered, which nothing in the palette had asked
  before.
- **Bug**: none.
- **Follow-up**: the stand-in answers both room settings commands.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, verusfmt on the frozen spec of `image_packs`, slip

- **Check**: `check.yml`'s `fmt-check-changed` (`verusfmt --check`
  0.7.4) on the feature's branch, run 51301333730.
- **Change under test**: the frozen spec of component 118 (`0d60ed1`).
- **What failed**: reported to the prover as a failed format check. The
  same check in the cloud container then named three items of
  `image_packs.rs`: two quantifiers that fit on one line, and the
  comparisons of `lemma_ip5_by_example`.
- **Cause**: verusfmt was not in the container when the spec was
  written, so its layout was by hand.
- **Bug**: none.
- **Follow-up**: laid out by verusfmt in this entry's commit. Its
  release unpacks and runs in the container.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `kyubi` does not compile beside another feature, limit

- **Check**: `cargo clippy` in the cloud container, on the merge of the
  passphrase window (D392) with a runtime for each account (D233),
  before the landing.
- **Change under test**: that merge; git had joined both without a
  conflict.
- **What failed**: `main` ends the accounts as kyubi quits, and with the
  passphrase window it no longer holds them.
- **Cause**: one feature moved the opening of the accounts out of
  `main`; the other used what was there.
- **Bug**: none.
- **Follow-up**: the start leaves the accounts for `main` once they are
  shown.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy on the bodies of text files, slip

- **Check**: clippy, `check` run 51326353389, and the same command in
  the cloud container.
- **Change under test**: `ae4b1ee3`, the bodies of
  `kyubi-core::text_file`.
- **What failed**: `manual_is_ascii_check` on `matches!(c, 'A'..='Z')`,
  which had just replaced a comparison that `manual_range_contains`
  refused.
- **Cause**: the commit was made in the same command as the clippy run
  and did not wait for its answer, so its message says clippy passed.
- **Bug**: none.
- **Follow-up**: `52e2a90f` writes it as a `match` on the range.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy on the body of `account_edit::step`, slip

- **Check**: clippy with warnings denied on `kyubi-core`, on demand
  (`on-ci` 51320540978).
- **Change under test**: the first bodies of editing an account (D540 to
  D544), before their proof was finished.
- **What failed**: `needless_pass_by_value`: `step` takes the course by
  value and only read its two fields.
- **Cause**: the body built a new course from the old one's fields. It
  takes the course so that an old stage cannot be used again.
- **Bug**: none.
- **Follow-up**: `step` moves the course, writes the next stage into it
  and gives it back.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, two tests of the marks after their last changes, slip

- **Check**: the whole workspace's tests in the cloud container, before
  the landing.
- **Change under test**: the marks by level (D501) and the round number
  on the space rail.
- **What failed**: `kyubi-ctl`'s
  `snapshot_as_aria_text_is_ascii_and_names_refs`, which looked for the
  room's old number, and `kyubi-ui`'s
  `a_space_s_unread_dot_takes_its_colour`, which looked for the number's
  colour where only its edge is drawn.
- **Cause**: only the tests of the modules concerned had been run after
  each change.
- **Bug**: none.
- **Follow-up**: the first expects the new number; the number's name is
  on the number again.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy's doc_markdown on a format's name, slip

- **Check**: clippy with warnings denied on `kyubi-core`, `on-ci` run
  51329526758, Linux.
- **Change under test**: the third freeze of component 125's
  specification, before its commit.
- **What failed**: `clippy::doc_markdown`, "item in documentation is
  missing backticks", on "QuickTime" in a doc comment.
- **Cause**: the lint takes a name with a capital inside for code.
- **Bug**: none.
- **Follow-up**: backticks, in the commit that adds this entry.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, verusfmt on a match arm of numbers and ranges, slip

- **Check**: `verusfmt --check` in `just lint`, `check` run 51335126082,
  Linux.
- **Change under test**: `5ad47c69`, the bodies of component 125.
- **What failed**: verusfmt 0.7.4 cannot parse an arm that has a range
  beside other patterns (`0x9004 | 0x9010..=0x9012`).
- **Cause**: verusfmt is not in the cloud container, and the limit,
  known since the profiles component, stood in this ledger alone.
- **Bug**: none.
- **Follow-up**: the numbers are written out in `b2d5912e`, and
  [verus.md](implementation/verus.md#findings-of-2026-12-23) names the
  limit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, a vendored crate built with all its features, slip

- **Check**: `check.yml` on the branch (run 51347184230), before any
  landing.
- **Change under test**: the page encryption of matrix-sdk's databases
  (D630), whose `libsqlite3-sys` refused upstream's features that it
  does not have in its build script.
- **What failed**: clippy, which builds the workspace's crates with
  every feature they name. The format check failed as well, on the
  layout of `kyubi-core::database`: `verusfmt` had not been run on it.
- **Cause**: the vendored crate is a member of the workspace, and had
  been built only as a dependency.
- **Bug**: none.
- **Follow-up**: its manifest names only the features it has, so that
  Cargo refuses the others.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, four slips in custom emoji and stickers, slip

- **Check**: `check.yml`'s clippy, run 51322252189, and the workspace's
  tests in the cloud container.
- **Change under test**: the interface of custom emoji and stickers
  (D510 to D512) and the answers to its review.
- **What failed**: a new unit test did not compile, since a name it uses
  was not imported; the same test then read a list that another part of
  it had replaced; the pinned schema of the automation protocol was of
  60, not 61; and the egress inventory named a method, where it can find
  functions of a module only.
- **Cause**: the test was run from a build made before the edit, so it
  passed without the new lines; the snapshot and the inventory are read
  by crates that were not run after the edit.
- **Bug**: none.
- **Follow-up**: all four put right in this entry's commit. A test
  binary is copied only from a build that ended well.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `a_word_lists_only_the_commands_that_have_it`, wrong check

- **Check**: a new view test of `kyubi-ui`, in the cloud container.
- **Change under test**: the palette's search by words (D550).
- **What failed**: for `space` it wanted that word in each title listed,
  and "Leave the room" was listed.
- **Cause**: "space" is among that command's hidden words, as it should
  be.
- **Bug**: none.
- **Follow-up**: the test asks that a command without the word is not
  listed.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, rustdoc of the icons' thickness, slip

- **Check**: `cargo doc` with warnings denied, in the cloud container,
  before the landing.
- **Change under test**: `appearance.icon_stroke` (D600).
- **What failed**: the documentation of the public `Assets` linked to
  `icon_path`, which is private to the crate.
- **Cause**: as in the entry of 2026-12-19 for `KeyPool::change_facts`;
  clippy does not see it.
- **Bug**: none.
- **Follow-up**: the name stands there without a link.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `a_stopped_account_keeps_a_broadcasts_message` under load, wrong check

- **Check**: `kyubi-matrix`'s integration tests, repeated eight times
  beside the full suites before a landing; three of the runs failed.
- **Change under test**: component 91's shell (B186), which added the
  test.
- **What failed**: "the actor runs", while the test waited for the
  answer to its stop.
- **Cause**: the test read the account's events meanwhile, and an actor
  that ends closes them a moment before its stop is answered (D233).
- **Bug**: none.
- **Follow-up**: the test waits for the answer alone, as the other tests
  stop an account.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels` leaves a space, bug

- **Check**: end-to-end, the `gui` tier, on demand on CI (run
  51297210817, Linux), and again in a cloud container.
- **Change under test**: the polish of the space browser, not landed.
- **What failed**: `kyubi-ctl do spaces::Leave` got no answer: the app
  had stopped at "Duplicate a11y node id".
- **Cause**: a new button in the header shared its ID with the question.
- **Bug**: B494.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `text::a_text_comes_back_as_it_was_typed` leaves a line behind, bug

- **Check**: a new property test of `kyubi-settings`, in a cloud
  container.
- **Change under test**: accounts' settings kept as text in a sealed
  file (D620, D621), not landed.
- **What failed**: a text with the comment `/*/*/` did not come back as
  it was once a value had been set and removed again.
- **Cause**: the planner of an edit took `/*/` for a whole comment.
- **Bug**: B620.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, verusfmt and rustdoc of sealed settings, slip

- **Check**: `check.yml` on the branch, on CI.
- **Change under test**: D620.
- **What failed**: verusfmt's layout of two `match` arms, and two links
  in `kyubi-settings` whose target rustdoc already knew.
- **Cause**: neither tool had run in the container.
- **Bug**: none.
- **Follow-up**: this entry's commit; both run there now.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `a_thread_from_a_zoomed_room_halves_it` finds no fix, slip

- **Check**: `kyubi-ui`'s new view test, on its first runs.
- **Change under test**: the fix of B613.
- **What failed**: the thread still got 209 of 495 px.
- **Cause**: the edit that added the fix had matched nothing and said
  nothing, so the code was as before.
- **Bug**: none beyond B613.
- **Follow-up**: the fix is in; edits made by a script assert that they
  found their place.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, clippy and rustdoc of the emoji faces, slip

- **Check**: `check.yml` on the feature's branch, two pushes in a row.
- **Change under test**: emoji in input fields and their edges (D640,
  D641), not landed.
- **What failed**: clippy, on four lints in `emoji/faces_tests.rs`; then
  rustdoc, on a public module's link to a private item.
- **Cause**: `cargo check` had run before the push, and neither of the
  two.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `outage::a_stop_ends_an_account_in_the_middle_of_a_request`, flake

- **Check**: end-to-end test (T0), in the cloud container, in a run of
  the whole binary before a landing; then repeated sixteen at a time.
- **Change under test**: a trial merge of D396 with what was landing. It
  fails without that merge as well: 2 of 128 runs there, 1 of 128 here.
- **What failed**: "no sync after the stop": one sync request more a
  second after the stop than right after it, never more than one.
- **Cause**: a request that left the account before the stop, still on
  its way through the test's relay when the first count was taken.
- **Bug**: none.
- **Follow-up**: the test counts half a second after the stop, in this
  entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy of the feature switches, slip

- **Check**: clippy, `check` on CI (run 51342160453), and the same in
  the cloud container over the whole workspace, to see every finding at
  once.
- **Change under test**: a feature's switch turns all of it off (D650).
- **What failed**: `assertions_on_result_states` in a settings test,
  `unwrap_in_result` in a view test's stand-in for an actor, and
  `too_many_arguments` for `flag_meta`, whose eighth is the flag's
  widest scope.
- **Cause**: the tests had run in the container, and clippy had not.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `file_facts::opened_details_are_scrolled_into_view`, upstream

- **Check**: `kyubi-ui` view test, in the cloud container.
- **Change under test**: scrolling to a file's details (B587), through
  GPUI's `Window::request_autoscroll`.
- **What failed**: "Duplicate a11y node id", from GPUI itself.
- **Cause**: `gpui` 0.3.0's list prepaints its rows a second time in the
  frame of such a request, and the accessibility nodes of the first time
  stay.
- **Bug**: none in kyubi.
- **Follow-up**: kyubi scrolls after the frame instead, in this entry's
  commit; a comment there says why.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy over the whole workspace, slip

- **Check**: `cargo clippy --workspace --all-targets`, in the cloud
  container, and the `check` job for the commit before.
- **Change under test**: the metadata of files (D580).
- **What failed**: two `match`es of `kyubi-e2e` over every
  `AccountEvent` did not name the new event.
- **Cause**: the runs until then named the changed crates and not those
  that use them.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy on the proof of the log table's selection, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets`, after the
  module had verified.
- **Change under test**: the bodies of `log_select.rs` (component 59).
- **What failed**: `ptr_arg` on a private function that took a `&Vec`,
  and `manual_map` on a `match` over an option.
- **Cause**: the prover ran clippy once, at the end.
- **Bug**: none.
- **Follow-up**: both written as clippy asks; the module verified again.
- **Model**: `claude-opus-5-6`, as the verus-prover, in Claude Code.

### 2026-12-23, the accessibility contract on a filtered log, gap in the design

- **Check**: `a_new_listing_keeps_the_selected_records`, a new view test
  of the log viewer, whose frames the accessibility contract judges.
- **Change under test**: records of the log selected one by one (D157).
- **What failed**: "the focus on TabPanel "Log" says nothing of the
  selected ListItem", once the filter had dropped the record the keys
  were on and kept another selected one.
- **Cause**: D157 and the specification said what stays selected under a
  new listing, and not where the keys go. Before, a selection was one
  range that always held that record.
- **Bug**: none, nothing had landed.
- **Follow-up**: LS-11: the keys go on from the first selected record
  left.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `docks_and_accounts_have_menus` expects auto-hide to end, wrong test

- **Check**: `kyubi-ui`'s unit tests, in a cloud container.
- **Change under test**: a dock's button goes by what is drawn (D491).
- **What failed**: the test hid an auto-hide dock from its menu and
  expected it to be stored as hidden.
- **Cause**: the test had the old rule. Auto-hide now lasts.
- **Bug**: none.
- **Follow-up**: the test asks for the new rule, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, clippy on the proof of animated pictures, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets`, after the
  module's bodies had verified.
- **Change under test**: the bodies of `animation.rs` (component 145).
- **What failed**: `manual_unwrap_or` on the `match` over `checked_mul`
  in `cost`.
- **Cause**: a saturating product written out by hand.
- **Bug**: none.
- **Follow-up**: `saturating_mul`; the module verified again.
- **Model**: `claude-opus-5-6`, as the verus-prover, in Claude Code.

### 2026-12-23, `every_entry_does_something_from_…` on the shortcuts file's commands, bug in the change

- **Check**: `kyubi-ui`'s palette tests, which run each entry of the
  palette and expect that something is done or said.
- **Change under test**: the user's keymap file (D531).
- **What failed**: `keymap::OpenFile` and `keymap::Reload` did nothing,
  and said nothing, in a window without a settings folder.
- **Cause**: both returned early there. The new commands' own tests all
  have a folder.
- **Bug**: none, nothing had landed.
- **Follow-up**: both say so in the status line.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `sections_are_reached_by_key_and_by_press` on the settings view's header, bug in the change

- **Check**: `kyubi-ui`'s view tests, after a merge that changed the
  heights of rows.
- **Change under test**: the button that opens a settings file as text
  (D532).
- **What failed**: a row stood 60 px under the scope tabs, not less.
- **Cause**: the button beside the tabs is taller than they are, and
  centring them lifted the tabs off the line they lie on.
- **Bug**: none, nothing had landed.
- **Follow-up**: the tabs stand at the bottom of their row.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the list of what writes a file on the keymap file's schema, slip

- **Check**: `every_place_that_writes_a_file_is_listed`, in the `lint`
  job of `check.yml`.
- **Change under test**: the keymap file's schema (D531), whose writer
  had moved to `kyubi-settings`'s `keymap.rs` to merge with another
  branch.
- **What failed**: that file writes one and is not on the list.
- **Cause**: the crates' own tests ran after the move, not this one.
- **Bug**: none, nothing had landed.
- **Follow-up**: the writer stands in `schema.rs`, which is listed, in
  this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `verification_with_a_peer_user_…` once cancelled by itself, flake

- **Check**: `just e2e --tier gui` through `on-ci.yml` on Linux, run
  51360480793: 10 of 11 passed.
- **Change under test**: saved settings files read again (D533).
- **What failed**: the peer's call ended with "the emoji verification
  was cancelled", after the emoji had matched and kyubi's side was done.
- **Cause**: not found. The change touches no verification, and the same
  test passed five times out of five on the same commit in run
  51364166575. It was cancelled once before, on 2026-12-13.
- **Bug**: none known.
- **Follow-up**: none; a third sighting is worth the logs of both sides.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the fuzz workspace's lockfile kept a dropped crate, slip

- **Check**: `cargo check --locked --bins` in `fuzz/`, run by the author
  of a change built on this one.
- **Change under test**: saved settings files read again (D533), which
  then also dropped `notify-debouncer-full` from the manifests.
- **What failed**: "cannot update the lock file because --locked was
  passed".
- **Cause**: `fuzz/` is a workspace of its own with a lockfile of its
  own, and only the root's was written anew.
- **Bug**: none, nothing had landed.
- **Follow-up**: `fuzz/Cargo.lock` follows, and the fuzz targets build
  without warnings.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `clippy::items_after_test_module` on what opens a text file, bug in the change

- **Check**: lint, CI job `clippy (windows-2025)`; a landing's run,
  51849242563.
- **Change under test**: opening a settings file in the user's editor on
  Windows (D532).
- **What failed**: three functions of `kyubi-platform`'s `windows.rs`
  stood below its test module.
- **Cause**: they were added at the end of a file that only Windows
  compiles. The change was built, tried and tested there, but linted on
  Linux alone.
- **Bug**: none.
- **Follow-up**: they stand above the tests, and Windows' clippy ran on
  the branch before the next landing was asked for.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the frozen spec of previews of rooms not joined, slip

- **Check**: `check-verus` (type check, CI run 51372303792) and `check`
  (`verusfmt --check`, CI run 51372303715).
- **Change under test**: the first freeze of `room_preview.rs`
  (component 143).
- **What failed**: "cannot find value `issued` in this scope" in three
  clauses of the form `a matches Some(x) && p(x) ==> q(x)`; one clause
  laid out otherwise than verusfmt does; and, as warnings, the arguments
  the stubs do not read.
- **Cause**: a name bound by `matches` before `&&` ends with that
  conjunction and does not reach the right side of `==>`. The specifier
  has no Verus and no verusfmt at hand.
- **Bug**: none.
- **Follow-up**: `a matches Some(x) ==> p(x) ==> q(x)`, in this entry's
  commit.
- **Model**: `claude-opus-5-6`, as the verus-specifier, in Claude Code.

### 2026-12-23, the second frozen spec of previews of rooms not joined, slip

- **Check**: the type check of Verus, by `on-ci.yml` on a text not yet
  committed (CI run 51382317305).
- **Change under test**: the second freeze of `room_preview.rs`
  (component 143), after its audit.
- **What failed**: "this field is present in multiple variants, cannot
  use -> syntax", for `step->joined` in one lemma.
- **Cause**: both variants of `Step` have a field `joined`. A `match`
  reads it; `->Acts_joined` would read that of one variant.
- **Bug**: none.
- **Follow-up**: a `match`, in this entry's commit.
- **Model**: `claude-opus-5-6`, as the verus-specifier, in Claude Code.

### 2026-12-23, the fuzz targets after `Outgoing::hides`, slip

- **Check**: `CARGO_BUILD_WARNINGS=deny cargo check --bins` in `fuzz/`.
- **Change under test**: long messages sent as files (D670), for which
  `markdown.rs` says whether a message hides something.
- **What failed**: the target that includes `markdown.rs` never used the
  new method, which warns.
- **Cause**: `fuzz/` is a workspace of its own, which the checks of the
  root workspace leave out.
- **Bug**: none.
- **Follow-up**: the target judges a spoiler by that method.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, two tests of long messages on an unlanded commit, slip

- **Check**: `kyubi-matrix`'s `long_messages` tests, run by the
  `shell-reviewer`.
- **Change under test**: a caption without its heading's marks, and a
  count of lines without the break at the end (D670).
- **What failed**: `a_long_message_asks_and_goes_as_the_user_says` and
  `automatic_asks_only_where_something_would_be_lost`.
- **Cause**: only the unit tests had been run after the change. The
  first test had the old caption. The count was wrong: the core's
  contract is the text as typed, its line breaks and one line more.
- **Bug**: none, nothing had landed.
- **Follow-up**: the count is the contract's again, and the tests ask
  for the new caption.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, clippy on a broadcast's command, slip

- **Check**: `cargo clippy --workspace --all-targets`.
- **Change under test**: long messages sent as files (D670), merged with
  forwarding to several rooms (D235).
- **What failed**: `large_enum_variant` on `BroadcastCommand`. A
  broadcast now carries a whole draft, and the draft had grown by the
  name and caption of its file.
- **Cause**: each of the two changes alone stays under the lint's limit.
- **Bug**: none.
- **Follow-up**: what the user said of the file is boxed in the draft.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the random walk with a message's source open, slip

- **Check**: `the_workspace_holds_under_a_random_walk` in `kyubi-ui`, on
  long messages (D670) merged with the Vim keys (D560).
- **Change under test**: neither touches what a window saves. Their new
  actions move the walk's fixed sequence.
- **What failed**: "save, restore, save gives another file", after `v`
  and `timeline::ViewSource`. It fails on every run of that merge.
- **Cause**: the walk's rule. A message's own panel and its source name
  a row, so a restore leaves them out (D268), and the walk expected them
  back.
- **Bug**: none.
- **Follow-up**: with such a panel open the walk compares what the
  restore gave, saved and restored once more.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `the_page_keys_step_through_spaces_rooms_and_tabs`, a new test, wrong test

- **Check**: `kyubi-ui`'s unit tests, in a cloud container.
- **Change under test**: page keys for tabs, spaces and rooms (D860).
- **What failed**: the first press left the strip where it was, and
  later a group had two tabs where the test expected four.
- **Cause**: the test pressed before its account had any space, and
  opened rooms from a timeline, whose opens land in the other group
  (D17), as if they landed in its own.
- **Bug**: none.
- **Follow-up**: the test fills the navigator first, and opens one more
  room.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, two branch checks of D720, merge and lint

- **Check**: `check.yml` on the branch, twice.
- **Change under test**: post-quantum key exchange first (D720).
- **What failed**: first, a test of the encrypted databases and two of
  the restore did not build: they came with a merge and lacked the new
  field `key_exchange`. Then clippy's `unwrap_in_result`, on a test
  helper that returned a `Result` and used `expect`.
- **Cause**: pushed before the merged tree was built, and before clippy
  had run on a rewritten test.
- **Bug**: none.
- **Follow-up**: the field added; the helper gives the refusal beside
  what it saw.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `stickers_and_custom_emoji_reach_the_rows` times out, once

- **Check**: `kyubi-matrix`'s tests, in a cloud container with four
  cores, beside three other test programs.
- **Change under test**: D720, which this test does not reach: its
  server speaks plain HTTP.
- **What failed**: "the events come: Elapsed(())". Alone it passed five
  times of five, in 1.6 s to 4.6 s.
- **Cause**: the test asks for packs before the account is connected, as
  another thread found the same day.
- **Bug**: none.
- **Follow-up**: the fix lands with that thread's work.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, Verus rlimit on `merged` of `room_order::sorting`, flaky check

- **Check**: the Verus gate on `kyubi-core`, whole, run in a cloud
  container with the pinned Linux release.
- **Change under test**: the bodies and proofs of component 111's PV-18
  to PV-29, which touch nothing of `room_order`.
- **What failed**: "while loop: resource limit (rlimit) exceeded" in
  `merged`, the merge of the navigator's sort by name; every other
  function of the crate verified.
- **Cause**: the same function took 11.8 million rlimit units before
  D442's specification was frozen, and 32.0 million on the frozen
  specification, stubs and all, as with the proof: unrelated types and
  specification functions of another module moved it past the default's
  30 million. Another solver seed did not help. Its loop unfolded the
  merge and the reversed list in one query.
- **Bug**: none.
- **Follow-up**: this entry's commit: a private lemma,
  `lemma_merge_from_behind`, says one step of the loop. `merged` takes
  0.6 million units now, 0.9 million in the crate as it was before D442,
  and its contract and its code, proof hints aside, are unchanged.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy on the proof of the person panel's other accounts, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets`, after the
  module had verified.
- **Change under test**: the bodies of PV-18 to PV-29 in `person.rs`
  (component 111).
- **What failed**: `bool_to_int_with_if`,
  `semicolon_if_nothing_returned` on a `proof` block that ended a
  branch, `len_zero`, an `expect` in `room_order/sorting.rs` that a
  removed `proof` block had fulfilled, and an argument that only the
  proof read (`unused_variables`).
- **Cause**: the prover ran clippy once, at the end.
- **Bug**: none.
- **Follow-up**: written as clippy asks, in this entry's commit; the
  private function without the argument has a contract that does not
  need it. The module verified again.
- **Model**: `claude-opus-5-6`, as the verus-prover, in Claude Code.

### 2026-12-23, the lock's chord takes a character of some keyboards, slip

- **Check**:
  `keymap::tests::no_kyubi_chord_needs_altgr_or_takes_its_characters`,
  in a cloud container.
- **Change under test**: the lock (D636), first on `secondary-alt-l`.
- **What failed**: Windows sends AltGr as ctrl and alt, so the chord
  takes a character of a Polish keyboard.
- **Cause**: as said; the chord was chosen without a look at the rule.
- **Bug**: none.
- **Follow-up**: the lock is `secondary-shift-k`.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `a_refused_start_leaves_the_root_as_it_was`, bug

- **Check**: `kyubi`'s `start_rules_tests`, in a cloud container.
- **Change under test**: the check of the data folders (D633).
- **What failed**: a start that the harness gate refuses had made the
  folders already.
- **Cause**: the folders were made before the gate was asked.
- **Bug**: B636.
- **Follow-up**: they are made after it.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the list of log events and two snapshots, slip

- **Check**: `log_events::declared_events_match_the_pinned_list`,
  `every_event_call_site_is_as_declared` and `kyubi-settings`' schema
  snapshots, in a cloud container.
- **Change under test**: the events and settings of D632 to D636.
- **What failed**: the new events and settings were not on the lists,
  and one event was written with another field name than declared.
- **Cause**: as said.
- **Bug**: none.
- **Follow-up**: the lists were updated and the field was renamed.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, four booleans in one function, wrong check

- **Check**: clippy's `fn_params_excessive_bools` on `kyubi-core`, in a
  cloud container.
- **Change under test**: ST-27 and ST-30.
- **What failed**: the functions take four and more facts of the disk.
- **Cause**: the lint asks for a type where the arguments are
  independent facts that the specification names one by one.
- **Bug**: none.
- **Follow-up**: `#[expect]` with that reason.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, a sleeping test that is no sanctioned site, slip

- **Check**: `every_lint_exception_is_a_sanctioned_site` of
  `kyubi-e2e`'s `inventory`, in a cloud container.
- **Change under test**: the test of the sleep notice on Windows (D636).
- **What failed**: its `thread::sleep` was not on the list.
- **Cause**: the list was not updated with it.
- **Bug**: none.
- **Follow-up**: it is on the list and in rust.md.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `a_folder_that_is_not_there_is_no_reason_to_stop`, bug

- **Check**: `kyubi`'s `folders` tests, on Windows on CI.
- **Change under test**: the check of the data folders (D633).
- **What failed**: a missing folder was an error and not a missing one.
- **Cause**: the errors of Windows calls had lost their kind.
- **Bug**: B886.
- **Follow-up**: `win_err` unwraps the system's number.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `tor/Cargo.lock` out of date, slip

- **Check**: clippy of the `tor/` workspace in `check.yml`.
- **Change under test**: new dependencies of `kyubi-platform`.
- **What failed**: `--locked`, since only the root's lockfile had them.
- **Cause**: the `tor/` workspace uses that crate too and was not run.
- **Bug**: none.
- **Follow-up**: the lockfile was updated.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `lemma_st30_an_old_file_keeps_the_accounts`, wrong check

- **Check**: Verus on `kyubi-core::storage`, in a cloud container.
- **Change under test**: ST-30 with a keyring that gives no answer.
- **What failed**: a clause that holds.
- **Cause**: the solver does not split an `Option<bool>` by itself.
- **Bug**: none.
- **Follow-up**: one assertion in the proof.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `reading_tests`, bug

- **Check**: the independent property test of component 119 (D77), in
  its first run against the proved code.
- **Change under test**: rooms that open at the first unread message
  (D520), before the landing.
- **What failed**: one of its fourteen tests: no line and no button once
  the row of the receipt came after the reader had scrolled.
- **Cause**: the frozen specification held a row that was named and not
  loaded as if it were loaded, against D520's text.
- **Bug**: B527.
- **Follow-up**: the specification says so now, and the proof followed.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, hostile Markdown files, bug

- **Check**: `kyubi-matrix`'s unit test of hostile files for
  `markdown_file`, in a cloud container.
- **Change under test**: text files in the viewer (D570, D571).
- **What failed**: a file of one tag with 52,000 attributes took 44 s
  and not the 2 s the test allows.
- **Cause**: html5ever's time for a tag grows with the square of its
  attributes, and the bound counted tags.
- **Bug**: B570.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the view tests of text files, slip

- **Check**: `kyubi-ui`'s unit tests, in a cloud container: the
  accessibility contract, `hint_mode_opens_a_documents_link`, the
  keymap's and the palette's tests, and the test of a drag.
- **Change under test**: text files in the viewer (D570, D571), finished
  but for these.
- **What failed**: an empty line of a file had a role and no name; hint
  mode over the viewer labelled a link of the message under it; the
  `standard` preset had no chord for two of the new actions; an empty
  stretch inside a tab was given a place; and the drag needed a window
  with gpui-component's `Root`.
- **Cause**: one oversight each. The contract and the preset tests
  judged the new view with no line written for it.
- **Bug**: none, nothing had landed.
- **Follow-up**: this entry's commit; the drag's test is in
  `mouse_tests.rs`.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the inventory test and the pinned log events, slip

- **Check**: `inventory_rows_name_code_that_exists` in the branch's CI
  (run 51353758025) and `declared_events_match_the_pinned_list` in a
  cloud container.
- **Change under test**: text files (D570), merged with custom emoji.
- **What failed**: row 3 of the egress inventory named a module and not
  a function, and the merge had put a new log event a line too low in
  the pinned list.
- **Cause**: both written by hand.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, rustdoc and the fuzz targets' warnings, slip

- **Check**: `check` on the branch (run 51357496254), its rustdoc and
  its build of `fuzz/`.
- **Change under test**: the bounds of a Markdown file (D571, B573).
- **What failed**: a public function's documentation linked to a private
  one, and two fuzz targets include `html.rs` without using its new
  function, where a warning is an error.
- **Cause**: the author ran clippy and not these two.
- **Bug**: none.
- **Follow-up**: `formatted_body` now reads its input in pieces too and
  compares; the other target says that it does not.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, a run of one Verus module stops at vstd's warnings, environment

- **Check**: `cargo verus focus` on `room_order`, through `on-ci.yml`.
- **Change under test**: who a latest message is named after (D452).
- **What failed**: a warning in a dependency, which the workflow turns
  into an error; no proof was at fault.
- **Cause**: the command lacked `CARGO_BUILD_WARNINGS=warn`, which
  `just verus` sets, while `on-ci.yml` sets `deny`.
- **Bug**: none.
- **Follow-up**: run again with it, passed.
- **Model**: `claude-opus-5-6`, as the verus-prover, in Claude Code.

### 2026-12-23, tests of the sender in the navigator's rows, wrong tests

- **Check**: `latest_names` of `kyubi-matrix`, and the view test
  `a_long_sender_leaves_the_message_the_larger_part`.
- **Change under test**: the sender before a room's latest message
  (D452).
- **What failed**: "no request for a name" counted the account's own
  profile, asked at every start; and the view test's bounds for a name's
  width were wrong in the narrowest list, first for a short name, then
  by half a pixel of rounding. A third test expected the name in a
  person's leave event, where matrix-sdk keeps the last one before it.
- **Cause**: the tests, not the code.
- **Bug**: none.
- **Follow-up**: the filter leaves the account's own profile out. The
  look at the narrowest list also changed the design: there the message
  now has the line alone.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the AppImage in new containers, bug

- **Check**: `packaging/linux/try.sh`, end-to-end, in a cloud container
  against a release build, four distributions at once.
- **Change under test**: the first packages (D800).
- **What failed**: on Debian 12 and 13 and openSUSE Leap 16 kyubi ended
  before or after its first window: "there is no reactor running".
- **Cause**: the desktop's contrast was asked for on tokio, over the
  connection GPUI shares.
- **Bug**: B814.
- **Follow-up**: the script now prints what the running kyubi said.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the scan for build paths on Windows, slip

- **Check**: `scripts/build_paths.py` on the finished `kyubi-tor.exe`,
  `app.yml` run 51390541657.
- **Change under test**: the renamed paths of D801.
- **What failed**: the runner's cargo home, 96 times.
- **Cause**: Microsoft's C compiler was given no option for `__FILE__`,
  which the C libraries' asserts keep, as bytes and as UTF-16.
- **Bug**: none, nothing had landed.
- **Follow-up**: `scripts/release_build.py` sets `CL`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy on a new test of `kyubi-net`, slip

- **Check**: clippy (`check.yml` run 51394573865).
- **Change under test**: a test of where kyubi looks for its Tor helper.
- **What failed**: `clippy::assert_is_empty`.
- **Cause**: the lint, new to the author.
- **Bug**: none.
- **Follow-up**: the assertion went, since the type says as much.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `every_click_handler_is_a_hint_target` on a divider's double click, slip

- **Check**: `kyubi-ui`'s unit tests, in a cloud container.
- **Change under test**: a double click on a split's divider evens the
  split.
- **What failed**: the click handler stood outside `Pressable` and was
  not in the test's list of those that may.
- **Cause**: the author did not know the list. The handle is no button:
  its key is `workspace::Equalize`.
- **Bug**: none.
- **Follow-up**: listed with its reason.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `kyubi-ui`'s tests of actions and views, slip

- **Check**: `every_sequence_has_words`,
  `every_kyubi_action_is_documented_buildable_and_reachable`,
  `an_action_not_offered_is_reached_otherwise` and
  `a_new_tab_lists_what_opens_and_opens_a_room_in_its_place`, in a cloud
  container.
- **Change under test**: the privacy dashboard (D590).
- **What failed**: `g g` had no words in the overlay of keys, selecting
  a finding by itself had no reason why no key does it, and the list of
  a new tab lacked the view.
- **Cause**: the view's own tests were run and these were not, before
  the whole run.
- **Bug**: none, nothing had landed.
- **Follow-up**: each place names the view.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `an_account_that_is_away_does_not_ask`, unknown

- **Check**: `kyubi-matrix`'s test of the picture packs, in a run of
  2,656 tests on a container with four cores that built the app at the
  same time.
- **Change under test**: the privacy dashboard, which does not touch the
  packs.
- **What failed**: "the events come", after 60 s, while the test's
  account started, before it asked for any pack.
- **Cause**: not found. It passed ten times in a row by itself with
  nothing changed. In the next whole run
  `a_sticker_goes_out_with_what_it_needs_alone` did the same, and with
  six copies of these tests at once 7 of 35 runs did not end within 20
  s, each waiting for an event that never came.
- **Bug**: none known.
- **Follow-up**: reported, with the way to repeat it, to the work on
  stickers.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the fuzz build of `session_file`, slip

- **Check**: `cargo check` of the fuzz targets with warnings denied, in
  a cloud container.
- **Change under test**: the privacy dashboard (D593), which keeps its
  dismissals in the saved window's file.
- **What failed**: the target builds that file's form by hand and had no
  value for the new field.
- **Cause**: `fuzz/` is a workspace of its own, which no build of the
  root workspace reaches. The third time for this target.
- **Bug**: none, nothing had landed.
- **Follow-up**: the field is there; the check that a written file reads
  back as it was covers it.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the view test of declining with a reason, caught a mistake before landing

- **Check**: `an_invitation_is_declined_with_a_reason`, a new view test
  of `kyubi-ui`.
- **Change under test**: a reason for leaving, joining, inviting and
  declining (D463).
- **What failed**: `escape` did not close the question.
- **Cause**: the invitation's page draws none of a timeline's questions,
  so the new one was open, had the keys and was not on screen.
- **Bug**: none, nothing had landed.
- **Follow-up**: the page draws the question in place of its buttons,
  also once the invitation is gone. Three more new tests failed on what
  they expected: a question that closes by itself, an answer the fake
  account did not have, and a refusal that named a user ID, which the
  accessibility contract forbids in a label.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, a settings test over CI's time limit, slow test

- **Check**: `kyubi-ui`'s
  `view_tests::settings::the_list_of_sections_follows_the_wheel`, in the
  `test-ui` job on Linux, job of the landing run 5cbb6748b.
- **Change under test**: a run of nine features, none of which touches
  the list of sections.
- **What failed**: the job stopped the test at 1,200 s, after 35 of its
  50 repetitions. In the run before, it had taken 705 s.
- **Cause**: the test turns the wheel in steps of 40 px through every
  setting and back, and draws the whole view each time, so it grows with
  the list of settings. The runner was slower this time: in the cloud
  container a repetition takes as long with those features as without.
- **Bug**: none.
- **Follow-up**: it turns in steps of 80 px, which still marks every
  section in its order.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, eight completion tests, a clash of two waiting features

- **Check**: `kyubi-ui`'s tests, on this feature put together with the
  twelve that were likely to share its landing run, before it was filed.
- **Change under test**: a menu of commands with a heading above those
  of each bot (D920), and a menu that may have no entry selected (D517).
- **What failed**: eight tests of commands, short codes and custom emoji
  stopped with "attempt to add with overflow" in `scroll_completion`.
- **Cause**: D517 marks "none selected" with a place that no entry has,
  the largest number there is, and `scroll_completion` added one to it.
  Each feature passes its tests alone, and their texts merge.
- **Bug**: none on `master`.
- **Follow-up**: the function takes the entries up to the selected one
  with `get`, and does nothing where there is none.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the gui tier on the notification levels, wrong test

- **Check**: `gui-linux` on CI (run 51348021359), in a landing.
- **Change under test**: a room notifies of mentions and keywords by
  default (D500).
- **What failed**:
  `two_accounts_send_read_and_pool_keys_in_their_own_panels` and
  `with_the_notifier_the_content_levels_and_do_not_disturb_hold_and_labels_read`,
  each while it waited for a notification of an ordinary message in a
  room.
- **Cause**: both rested on the old default. The gui tier had not been
  run before the landing, which stopped three other features with it.
- **Bug**: none.
- **Follow-up**: both set their room to "All messages" first, by
  `notifications::SetLevel`; the tier ran before the next landing.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `image_packs::a_room_s_packs_are_listed_the_nearest_first`, flake

- **Check**: `kyubi-matrix`'s integration tests in the cloud container,
  beside the whole of `kyubi-ui`'s on four cores.
- **Change under test**: the metadata of files (D580), merged with the
  stickers of `master`, whose test it is.
- **What failed**: "the events come: Elapsed", once; alone it passed six
  times of six.
- **Cause**: not looked into; the machine was fully loaded.
- **Bug**: none known.
- **Follow-up**: none; to be looked at if it fails on CI.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `inventory::inventory_rows_name_code_that_exists`, slip

- **Check**: `kyubi-e2e`'s test of the egress inventory, in the cloud
  container.
- **Change under test**: the metadata of files (D580).
- **What failed**: row 3 named the module `file_facts` and no function.
- **Cause**: the row was written without running the test.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy on the spec of the message a reply answers, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets`, before the spec
  was frozen.
- **Change under test**: `replied.rs` (component 139), its contracts and
  stub bodies.
- **What failed**: an import nothing used, and a method that did not use
  its `self`.
- **Cause**: left over from an earlier shape of the module.
- **Bug**: none.
- **Follow-up**: both removed before the freeze.
- **Model**: Claude Opus 5.5 as the verus-specifier, in Claude Code.

### 2026-12-23, a refused turn for a replied-to message is asked for again at once, bug

- **Check**: `two_accounts_do_not_ask_together` and
  `the_message_a_draft_answers_is_asked_for`, new view tests of
  `kyubi-ui`'s `workspace/quotes.rs`.
- **Change under test**: the turns for replied-to messages (D690).
- **What failed**: an account that dropped the answer to a turn was
  given the next one at once, and so on for as long as frames were
  drawn.
- **Cause**: the account refuses a turn while a press's request is out,
  and the window took the refusal as the end of that request.
- **Bug**: none, nothing had landed. No request went out twice, since
  the core refuses each (RP-3).
- **Follow-up**: the account keeps such a turn until the request that is
  out is answered; `one_request_is_out_at_a_time` in `kyubi-matrix`'s
  `tests/quotes.rs`.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the pinned protocol schema after a build of one crate, slip

- **Check**: `the_protocol_schema_is_pinned_with_its_version`, read in
  the diff before it could fail on GitHub's machines.
- **Change under test**: the same (protocol 74).
- **What failed**: the snapshot differed in 11,000 lines, not 21.
- **Cause**: it was written by a build of `kyubi-automation-proto`
  alone, where `serde_json` sorts the keys. In the workspace `gpui`
  turns on `preserve_order`.
- **Bug**: none.
- **Follow-up**: written again with
  `--features serde_json/preserve_order,schemars/preserve_order`, in
  this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the bell on a reply in the palette's and keymap's tests, bug

- **Check**: all tests of `kyubi-ui`, in a cloud container.
- **Change under test**: the bell and the cross on a reply (D695).
- **What failed**: `every_entry_does_something_from_the_composer`,
  `every_workspace_chord_of_the_kyubi_preset_holds_in_the_composer` and
  the pinned snapshot of a timeline panel.
- **Cause**: the palette offered both actions while no message was
  answered; the bell's first key, `alt-b`, already showed the bottom
  dock; and the snapshot has a new field.
- **Bug**: none that landed; the tests found both first.
- **Follow-up**: the palette asks for a reply, the key is `alt-p`, and
  the snapshot is written again, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, the bell's key beside pinned tabs, bug

- **Check**: all tests of `kyubi-ui`, in a cloud container, on the bell
  joined with pinned tabs, which were about to land.
- **Change under test**: the bell on a reply (D695) beside pinned tabs.
- **What failed**:
  `every_workspace_chord_of_the_kyubi_preset_holds_in_the_composer`.
- **Cause**: both took `alt-p`, one to pin the tab from anywhere and one
  in the composer, where the bell's would have hidden the other.
- **Bug**: none that landed; the test found it first.
- **Follow-up**: the bell's key is `alt-i`, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, the help of a command over a face, wrong check

- **Check**: the random walk of the workspace, in a cloud container, on
  the bell joined with the landing before it.
- **Change under test**: the bell on a reply (D695), whose two actions
  gave the walk other steps.
- **What failed**: `the_workspace_holds_under_a_random_walk`: the border
  of the box with a slash command's usage lay over the picture of a
  message's sender.
- **Cause**: the box over the composer didn't name itself as an overlay
  to the paint-order check. Its place over the messages is meant.
- **Bug**: none.
- **Follow-up**: it carries `overlay_mark`, and the walk's steps are a
  test of their own, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-25, a sum halved by hand in the quote's curve, lint

- **Check**: `cargo clippy --workspace --all-targets`, in a cloud
  container.
- **Change under test**: what a message replies to as a line over its
  head (D693).
- **What failed**: `clippy::manual_midpoint` on the height of the curve.
- **Cause**: the lint asks for `f32::midpoint`.
- **Bug**: none.
- **Follow-up**: it is used, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the third use of `Room::decrypt_event` is not in the inventory, slip

- **Check**: `kyubi-e2e`'s
  `inventory::every_lint_exception_is_a_sanctioned_site`.
- **Change under test**: `read_quoted`, which decrypts a fetched
  replied-to message once its key came (D690).
- **What failed**: the function's lint exception was in `clippy.toml`'s
  reason and in [rust.md](implementation/rust.md#sanctioned-sites), and
  not in the test's own list.
- **Cause**: the list is kept in three places, and two were changed.
- **Bug**: none.
- **Follow-up**: the entry added, as a class of its own.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, documentation of replied-to messages links private items, slip

- **Check**: `cargo doc --workspace --no-deps` with warnings as errors,
  before the landing.
- **Change under test**: the module documentation of `kyubi-matrix`'s
  `account/quotes.rs` (D690).
- **What failed**: links to a private function and a private type.
- **Cause**: clippy does not read them, and rustdoc had not been run.
- **Bug**: none.
- **Follow-up**: plain code font instead of links.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the automation crates do not build with a new field of the snapshot, slip

- **Check**: `on-ci.yml` run 51361931005, `kyubi-ui`'s tests on Windows,
  which also builds the crates that depend on it; then clippy over the
  workspace in a cloud container.
- **Change under test**: commit fc7bedb1, Vim's modes in the composer
  (D560).
- **What failed**: E0027, "pattern does not mention field `vim`", in
  `kyubi-automation`, and then in `kyubi-ctl`.
- **Cause**: the snapshot of a composer got a field, and only `kyubi-ui`
  had been built since.
- **Bug**: none.
- **Follow-up**: the protocol carries the mode (62) and `kyubi-ctl`
  prints it, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy on Vim's modes in the composer, slip

- **Check**: `check.yml` run 51361711128, job clippy.
- **Change under test**: commit fc7bedb1 (D560).
- **What failed**: ten lints in `kyubi-ui`, among them
  `unsafe_derive_deserialize` on an action and `match` where `if let`
  reads better.
- **Cause**: the tests had run after the last changes, and clippy had
  not.
- **Bug**: none.
- **Follow-up**: written as clippy asks, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, rustdoc on a link to a private item, slip

- **Check**: `check.yml` run 51367451492, `cargo doc`.
- **Change under test**: commit ef8e55b3 (D560).
- **What failed**: `private-intra-doc-links` on `Rows::Yields` in the
  documentation of `kyubi-ui`'s `keymap`.
- **Cause**: clippy had run and rustdoc had not.
- **Bug**: none.
- **Follow-up**: written without the link, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `inventory` and rustdoc of the settings lock, slip

- **Check**: `kyubi-e2e`'s
  `inventory::every_lint_exception_is_a_sanctioned_site`, and rustdoc
  with warnings denied, in the cloud container before the landing.
- **Change under test**: the lock of sealed settings that gives up after
  two seconds (D620).
- **What failed**: its `thread::sleep` was not on the list of sanctioned
  sites, and its documentation linked to a private constant.
- **Cause**: neither is part of clippy.
- **Bug**: none.
- **Follow-up**: the site is on the list and in
  [rust.md](implementation/rust.md#sanctioned-sites).
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `image_packs::rooms_that_share_packs_share_the_request` under load, open

- **Check**: `kyubi-matrix`'s integration tests, in a cloud container
  with eight tests at a time on four cores, before a landing.
- **Change under test**: D620, which touches nothing the test uses.
- **What failed**: "the events come: Elapsed", its wait for the actor's
  events ended.
- **Cause**: not found; it takes two to five seconds alone and passed
  five times in a row.
- **Bug**: none known.
- **Follow-up**: none; whoever sees it again should look at its wait.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `no_frame_is_without_an_image` never ends, bug

- **Check**: `kyubi-ui`'s unit tests, in a cloud container.
- **Change under test**: the background tasks (D680), before they
  landed.
- **What failed**: the test draws a frame after each step the executor
  takes, and there was always another step. Two shards of the run stood
  still at full load.
- **Cause**: each frame replaced the timer that waits for the list's
  next change, and a new timer is a step. The app would only have made
  one timer for each frame.
- **Bug**: no number, since nothing had landed.
- **Follow-up**: a frame leaves the wait for the same moment as it is.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `kyubi-ui`'s unit tests on commands that run in the background, bug

- **Check**: `kyubi-ui`'s unit tests, in a cloud container.
- **Change under test**: the background tasks (D681), before they
  landed.
- **What failed**: `rooms_are_changed` and
  `the_end_of_a_run_leaves_the_palette_open`: a question on rooms stayed
  after all of them were done. Three more tests asked for the old rules:
  that a second command is refused, the list of views, and how several
  rooms are joined; and a key sequence had no words.
- **Cause**: the end of a run closed its question by the cancel, which
  now ends the task instead.
- **Bug**: no number, since nothing had landed.
- **Follow-up**: the end closes the question by itself; the tests ask
  for the new rules.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, clippy on the background tasks, slip

- **Check**: clippy with warnings denied, in the container and in
  `check.yml` on the branch.
- **Change under test**: the background tasks (D681).
- **What failed**: eight warnings in `kyubi-matrix`, and in `kyubi-ui`
  an `#[expect]` for a function that had lost the arguments it was
  about.
- **Cause**: `cargo check` alone was run before the push.
- **Bug**: none.
- **Follow-up**: all fixed; clippy passes on the crates changed.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `inventory` and clippy of requests to join, slips

- **Check**: `kyubi-e2e`'s
  `inventory::every_lint_exception_is_a_sanctioned_site`, and clippy
  with warnings denied, in the cloud container.
- **Change under test**: asking to join a room (D740).
- **What failed**: the calls of the SDK's `knock` were not on the test's
  list of sanctioned sites, one enum had a variant much larger than the
  others, and tests compared inside `assert!`.
- **Cause**: rust.md had the site, the test's list did not.
- **Bug**: none.
- **Follow-up**: both sites are on the list, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the end-to-end tests of requests to join under load, two causes

- **Check**: `kyubi-e2e`'s `knocking` tests, four copies at a time
  against one tuwunel 2.1.0, in the cloud container.
- **Change under test**: what became of a request (D741).
- **What failed**: a refusal was told as "ended", a later ban as
  "withdrawn", and a list of requests came without the right to ban.
- **Cause**: the homeserver held the refusal back until the sync request
  ran out after 30 s, and kyubi asked twice within 10 s; a late word of
  a declined invitation was taken for an answer to the next request; and
  the last was the test's own, which did not wait for the new power.
- **Bug**: none landed.
- **Follow-up**: 45 s between the two looks, a leave of the account's
  own from before the request is no answer, and the test waits. All four
  passed 18 times since, three copies at a time.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the first tests of a preview's requests and panel, wrong tests

- **Check**: `kyubi-matrix`'s `room_preview_tests` and `kyubi-ui`'s
  `view_tests::room_preview`, in a cloud container, on their first runs.
- **Change under test**: previews of rooms not joined (D730, D731).
- **What failed**: three of ten and one of eight.
- **Cause**: two tests took the state before the task had finished, one
  expected a failed summary to read as "members only", and one pressed
  `shift-tab` on a dialog's first page, which stays there.
- **Bug**: none.
- **Follow-up**: the tests wait until the preview waits for nothing,
  expect what section 143 says, and go to the page with `tab`.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `an_action_is_offered_wherever_a_key_runs_it` and the preview's key in a dialog

- **Check**: `kyubi-ui`'s unit tests, in a cloud container.
- **Change under test**: `preview::Open` with a key in the dialog that
  creates or joins a room (D730).
- **What failed**: the key works in `NavigatorDialog` and
  `CreateJoinField > Input`, and the palette did not offer the action
  there.
- **Cause**: the palette's row named the other four places only.
- **Bug**: none that landed.
- **Follow-up**: the row names the dialog too, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `a_held_avatar_asks_the_homeserver_for_nothing` and a room not joined, wrong test

- **Check**: `kyubi-matrix`'s integration tests, in a cloud container.
- **Change under test**: the media of a preview (D730), which goes by
  the account's media settings.
- **What failed**: a picture in a room the client does not know loaded
  under `privacy.media.autoload = "all"`.
- **Cause**: the test had the old rule, that nothing loads in such a
  room. An account now reads rooms it is not in, and "all" names them.
- **Bug**: none.
- **Follow-up**: the test asks for "joined", under which nothing loads
  there, and a second one for "all", in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `inventory_rows_name_code_that_exists` and `kyubi-ctl` with previews, slip

- **Check**: `kyubi-e2e`'s `inventory` tests and the build of
  `kyubi-ctl`, in a cloud container.
- **Change under test**: previews of rooms not joined.
- **What failed**: row 57 named methods with their type, which the test
  reads as a module; and `kyubi-ctl`'s view did not name the event
  panel's new field `preview`.
- **Cause**: only `kyubi-ui` and `kyubi-matrix` had been built.
- **Bug**: none.
- **Follow-up**: the row names the functions, and the view shows how the
  preview stands.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `cargo doc` on the search after a start, slip

- **Check**: `just clippy` in the landing run, whose second half builds
  the documentation with warnings as errors.
- **Change under test**: the inbox by messages (D433 to D437).
- **What failed**: "public documentation for `look` links to private
  item", four times, in the module's own introduction.
- **Cause**: the module is public and what it links to is not. The
  change had been linted with `cargo clippy` alone, which says nothing
  of links.
- **Bug**: none.
- **Follow-up**: the four are names in code font now, in this entry's
  commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the accessibility contract on a question in the inbox, slip

- **Check**: a new view test of declining an invitation with a reason in
  the inbox (D437, D463), whose frames the accessibility contract
  judges.
- **Change under test**: the inbox draws the question about the selected
  invitation above its list.
- **What failed**: "the focus on TextInput "Reason" says nothing of the
  selected ListBoxOption".
- **Cause**: the row stayed marked as selected while the question had
  the keys, though they no longer move or act on it.
- **Bug**: none, nothing had landed.
- **Follow-up**: no row is drawn as selected while the question is open,
  in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `what_can_be_gone_to_is_offered_by_name`, slip

- **Check**: `kyubi-ui`'s palette tests, all of the crate's unit tests
  in a cloud container.
- **Change under test**: the palette's two entries for the inbox's tabs
  (D437).
- **What failed**: the entries that start with "Show the" were two more
  than the test lists.
- **Cause**: only the tests of the inbox had been run since the entries
  were added.
- **Bug**: none.
- **Follow-up**: the test lists them, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `inventory_rows_name_code_that_exists` on the inbox, slip

- **Check**: `kyubi-e2e`'s inventory tests, in a cloud container before
  a landing.
- **Change under test**: the look for older unread messages (D434), and
  its place in the table of what leaves the machine.
- **What failed**: "row 1: `kyubi_matrix::account::look::Looks::step`
  resolves to a readable file".
- **Cause**: the row named a method by its type, and the test reads a
  path as modules and one function.
- **Bug**: none.
- **Follow-up**: the row names `look::step`, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy `if_not_else` in the proof of the key badges, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets`, in the cloud
  container, after the proof was accepted.
- **Change under test**: component 154, the key badges (D861).
- **What failed**: an `if !..` with an `else` in `keys/badges.rs`.
- **Cause**: Verus accepts what clippy does not.
- **Bug**: none.
- **Follow-up**: the branches were swapped and the module proved again.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, first run of the key badges' and the wheel's view tests, test wrong

- **Check**: the new view tests in `badge_tests.rs`, `timeline_look.rs`
  and `media.rs`, in the cloud container.
- **Change under test**: key badges and scrolling with a modifier (D861,
  D862).
- **What failed**: five of twelve.
- **Cause**: the tests alone. Two rooms opened one after the other land
  in two groups, neither of which draws a tab (D17, D200); the test
  window is not the active one until it is told to be; the bottom dock
  has no button while it is empty; a list's offset counts rows it has
  not measured yet, so the way scrolled is measured from its end; and
  the zoom is refused without a settings file.
- **Bug**: none.
- **Follow-up**: none.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the pinned schema of the automation protocol, slip

- **Check**: `kyubi-automation-proto`'s schema test, after merging
  master into the branch of the key badges.
- **Change under test**: key badges (D861).
- **What failed**: the description of the hint labels, which now covers
  the badges too, was not in the snapshot.
- **Cause**: the doc comment changed after the snapshots were made.
- **Bug**: none; no field changed, so the protocol's number stays.
- **Follow-up**: the snapshot was made again.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `actor_timelines::a_stopped_account_keeps_a_broadcasts_message`, wrong check

- **Check**: `kyubi-matrix`'s integration tests, in the whole suite run
  in a cloud container before a landing.
- **Change under test**: a stopping account closes its databases (D632).
- **What failed**: the test's last look at the send queue, with "store
  closed".
- **Cause**: the test asked the stopped account's client for the queue.
  The message was still stored. The change had been checked with the
  storage tests only.
- **Bug**: none.
- **Follow-up**: the test opens the databases again and finds the
  message.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `image_packs::a_room_s_packs_are_listed_the_nearest_first` under load, open

- **Check**: the same run.
- **Change under test**: D630 to D637, which touch nothing the test
  uses.
- **What failed**: "the events come: Elapsed", as in the entry on
  `rooms_that_share_packs_share_the_request` above.
- **Cause**: the test asks for packs before the account is connected.
  Without other load its six tests passed three times in a row.
- **Bug**: none known.
- **Follow-up**: the repair of these tests is a landing of its own.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the first trials of the Windows installer, slip

- **Check**: `packaging/windows/try.ps1`, end-to-end, on a Windows
  runner and in a Windows Server container (run 51397315800).
- **Change under test**: the first Windows installer (D800).
- **What failed**: the packing first, since `makensis` works in its
  script's directory and was given relative paths; then the trial, after
  the removal, on `.Name` of an empty list.
- **Cause**: both scripts; the installer itself did what it should.
- **Bug**: none.
- **Follow-up**: `scripts/package.py` resolves its paths, and the trial
  reads the names one by one. Run 51400589609 passed.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the accessibility contract on a list with tick boxes, slip

- **Check**: the new view tests of forwarding to several rooms (D235),
  whose frames the accessibility contract judges; 9 of 10 failed.
- **Change under test**: the list's rows say whether they are ticked.
- **What failed**: "the focus on TextInput "Filter rooms" says nothing
  of the selected ListBoxOption".
- **Cause**: the tick was spoken inside the room's name, so the name was
  no longer the row's label. The picker of a broadcast says it after the
  row's place, with `LiveRegion::stating`.
- **Bug**: none, nothing had landed.
- **Follow-up**: the list uses `stating` too.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the workspace walk in the merge of the privacy dashboard, bug

- **Check**: `the_workspace_holds_under_a_random_walk`, before a
  landing, in the merge with the features checked ahead of it.
- **Change under test**: the merge; neither side's change alone fails
  it.
- **What failed**: "focus rests on panel 1's own handle, and the panel's
  rule gives its keys to another element".
- **Cause**: an older bug. The walk picks its steps from the list of all
  actions, so new actions give the same seed other steps, and these were
  the first to open a dialog under hint mode.
- **Bug**: B599.
- **Follow-up**: fixed, with a test of the four steps.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the `image_packs` tests wait for a space for ever, flake

- **Check**: `kyubi-matrix`'s `image_packs` tests, six copies at once on
  four cores.
- **Change under test**: reactions that mean one emoji (D513), which the
  tests do not touch.
- **What failed**: "the events come: Elapsed", in 14 of 72 runs of the
  six tests; run alone they pass.
- **Cause**: the test's server gave each answer of the room list once.
  Opening a room changes the sync's subscriptions, for which the SDK
  drops the request under way, and the answer with the space went with
  it. A real server answers the same position again. The harness also
  dropped a space listed before the room, and took an empty list of
  spaces for one.
- **Bug**: none.
- **Follow-up**: the server answers by the request's position, the space
  comes once the room is open, and the harness keeps the listed spaces,
  in this entry's commit; 72 of 72 runs passed under the same load.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `media_on_disk.rs` after a merge, slip

- **Check**: clippy of the workspace in a cloud container, on the merge
  with the run ahead (D580).
- **Change under test**: the test that receives known pictures (D637).
- **What failed**: `SentFile` had two new fields.
- **Cause**: both sides merged without a conflict.
- **Bug**: none.
- **Follow-up**: the test names them.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `actor_timelines::a_failed_invitation_keeps_its_reason`, wrong test

- **Check**: `kyubi-matrix`'s integration tests in the cloud container,
  under load: once in a whole run, and once in 60 runs with twelve at a
  time.
- **Change under test**: none; the test came with the reasons for
  invitations (D463).
- **What failed**: "the invitation fails: Ok(())". The invitation had
  gone out without the room's history, in one request where the test
  counts on two.
- **Cause**: the mock server's first sync answer had no
  `m.room.encryption`, which the SDK had asked for, so matrix-sdk 0.20.1
  took the room for unencrypted as soon as it had kept the answer. The
  test passed only while its first invitation was faster. With a wait of
  5 ms before that invitation it failed every time.
- **Bug**: none in Kyubi: a homeserver sends the event.
- **Follow-up**: the first answer holds the event. 0 of 300 runs fail
  with twelve at a time, where 3 of 150 did.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `the_workspace_holds_under_a_random_walk`, bug

- **Check**: the workspace walk, run on the merge of D520's landing with
  the reasons for leaving and joining.
- **Change under test**: D520 and D521, whose new actions changed which
  ones the walk's seed picks.
- **What failed**: "focus rests on panel 1's own handle, and the panel's
  rule gives its keys to another element", after a new tab and
  `reason::Leave`.
- **Cause**: the action moved the keys although no question was open.
- **Bug**: B528.
- **Follow-up**: a walk of its own for these two steps.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, seven tests of a file's details after a merge, slip

- **Check**: `kyubi-ui`'s view tests on the merge of the rooms that open
  at the unread mark (D521) with the details of files (D580), before a
  landing.
- **Change under test**: the merge; both had bound `g m`.
- **What failed**: "metadata-2-3 is not drawn" and six more, since the
  key led to the next mention.
- **Cause**: two features took the same free key on the same day. The
  startup check of the bindings missed it: it compares contexts as they
  are written, and one said `Timeline && !Input` and the other more.
- **Bug**: none, nothing had landed.
- **Follow-up**: the next mention is on `g @`, and
  `no_keys_mean_two_things_on_a_message` compares what holds there.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy on `receipt_goes`, caught a mistake before landing

- **Check**: `cargo clippy -p kyubi-core`, `match_same_arms`.
- **Change under test**: where a read receipt goes (D522, SA-9).
- **What failed**: two warnings, for two pairs of arms with one answer
  each.
- **Cause**: the proved body gave each case an arm of its own. The gate
  that proved it does not run clippy, and its entry in the verification
  ledger says that clippy was not run.
- **Bug**: none, the answers were right.
- **Follow-up**: the arms are merged, in this entry's commit, and the
  module verifies as before.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `stage_tests::a_quit_stops_each_profile_at_its_own_moment` by chance, flake

- **Check**: the 50-seed view tests on Windows (`test-ui`), in a shared
  landing, run 51399882474.
- **Change under test**: six features, none of which touches a quit.
- **What failed**: "the profiles apart": both profiles stopped at 0 ms,
  in one of the 50 rounds.
- **Cause**: the test asked two random delays to differ. Each is a whole
  number of milliseconds up to 10,000 (PF-10), so they are equal once in
  10,001 quits, about once in 200 runs of the job that holds the test.
- **Bug**: none; the design accepts that two profiles draw one moment.
- **Follow-up**: the test gives the quit its draws and asks for the
  exact moments, and asks that the draws of the OS differ as whole
  64-bit numbers, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `a_list_at_a_new_width_keeps_its_scroll_bar`, wrong check

- **Check**: `kyubi-ui`'s unit tests, whose walks judge every frame by
  the paint order (`paint.rs`), in a cloud container.
- **Change under test**: the settings' tabs for each account (D660) and
  their list of sections (D661), which move the settings by a few
  pixels.
- **What failed**: "3 border(s) painted over a fill that overhangs their
  element", for a field of the settings whose bottom border the end of
  the list cut in half.
- **Cause**: GPUI draws the field's fill and its border in strips, each
  clipped on its own. The check took the strip of the border that was
  left for the whole element, so the element's own fill reached out of
  it.
- **Bug**: none.
- **Follow-up**: the check passes over a fill with the bounds of the
  border's own element; `paint.rs` has a test of this shape.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `no_question_goes_to_another_panel` hears of no other layout, slip

- **Check**: `kyubi-ui`'s unit tests, in a cloud container.
- **Change under test**: late answers open nothing where the user has
  gone elsewhere (B801).
- **What failed**: the status line said nothing of the layout that was
  opened while a link was asked about.
- **Cause**: the new rule for what opens a room was also put before the
  questions a link leads to, which wait in their panel and move no
  focus.
- **Bug**: never landed, so it has no number.
- **Follow-up**: questions go by the rule they had, in this entry's
  commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, two new tests of a view that goes back to its dock, wrong test

- **Check**: `a_view_goes_back_however_it_is_closed` and
  `a_views_group_closes_without_it`, new view tests, on their first run.
- **Change under test**: a closed panel goes back to the dock its view
  belongs in (D780).
- **What failed**: after the close, the focus and the groups left were
  those of the centre's other group.
- **Cause**: the tests' setup. Opening the log for the first time makes
  its panel in the centre's other group before it goes to the dock, so
  that group had the focus last, and the log came out there.
- **Bug**: none.
- **Follow-up**: the setup names the group the log is to be moved to.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the dock a view belongs in does not compile with a new view, design

- **Check**: the build of `kyubi-ui`'s tests, on this branch merged with
  the features about to land before it.
- **Change under test**: a closed panel goes back to the dock its view
  belongs in (D780).
- **What failed**: `ViewKind::home` matched every view, and the privacy
  dashboard's was new.
- **Cause**: two branches, a match over every case on one and a new case
  on the other. The merge of the text had no conflict.
- **Bug**: none, nothing had landed.
- **Follow-up**: `home` names only the views that belong in a dock, so
  features that add a view land in any order.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, tests of reads without a receipt hang now and then, wrong check

- **Check**: `kyubi-matrix`'s tests, `account::own_reads::tests` and
  `receipts::without_receipts_nothing_is_sent_and_the_room_is_read`, on
  a busy container.
- **Change under test**: a read that is not told (D522).
- **What failed**: one in about three runs of all of them never ended.
- **Cause**: wiremock waits for its own locks without tokio when a
  server or a scoped mock is dropped (`wiremock-drop` in
  `docs/upstream.toml`), which never ends in a poll that has used up
  tokio's budget. Keeping a receipt and counting again is work without a
  wait, so these polls do.
- **Bug**: none.
- **Follow-up**: the syncs of the one run without a budget, and the
  other uses `mock_server::Server`; twelve runs of the first, four at a
  time, ended.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, a proof of text files fails beside the inbox's, fragile proof

- **Check**: Verus over `kyubi-core`, on this branch merged with the
  features about to land before it.
- **Change under test**: the inbox by messages and tabs (component 110,
  D433 to D437).
- **What failed**: the postcondition of `lemma_card_beside_rows`
  (component 124, TF-18), which the change does not touch and which held
  without it.
- **Cause**: the lemma left two steps to the solver, and it found them
  or not by what else the crate declares.
- **Bug**: none.
- **Follow-up**: the steps are asserts, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy refuses the action that takes out one answer of a poll, slip

- **Check**: `cargo clippy --workspace --all-targets`, in a cloud
  container.
- **Change under test**: `poll_dialog::RemoveAnswer` names an answer
  (B497).
- **What failed**: `clippy::unsafe_derive_deserialize`, on the action's
  derive.
- **Cause**: an action with an argument needs the module's `#![expect]`,
  as every other module with one has.
- **Bug**: none.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the gui tier's `…next_unread_moves` reads a thread's rows too early, wrong test

- **Check**: `just e2e --tier gui`, on a branch, before its landing.
- **Change under test**: one switch for every avatar's colour, and
  suggestions in the invite dialog (D498, D499); neither is in the way
  of the test.
- **What failed**: the thread the unread move went to had no rows yet.
- **Cause**: the test took the first snapshot that named the thread and
  asked for the peer's reply in the same snapshot. The rows come after
  the key.
- **Bug**: none.
- **Follow-up**: the test waits for the rows, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `a_menu_is_used_by_keys` after a merge, wrong test

- **Check**: `kyubi-ui`'s unit tests, on this change merged with the
  notification levels (D500) before either had landed.
- **Change under test**: "Invite someone" in a room's menu.
- **What failed**: the menu's last entry was 14th by the test's count,
  not 13th.
- **Cause**: both changes added one entry and raised the same number in
  the test to the same value, so their texts merged.
- **Bug**: none.
- **Follow-up**: the test takes the last place from the menu's entries.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the workspace walk with a message's source open, wrong check

- **Check**: `kyubi-ui`'s `the_workspace_holds_under_a_random_walk` with
  its default seed, in a cloud container, before this change's landing.
- **Change under test**: a message's buttons, marks and menus (D700 to
  D705), which put other controls under the walk's steps.
- **What failed**: "save, restore, save gives another file", after
  opening a message's source with the keys: the second save lacked it.
- **Cause**: a restore leaves out a panel of one row by design (D268).
  The walk had never saved with one open.
- **Bug**: none.
- **Follow-up**: with such a panel open, the walk asks that the restore
  leave out exactly those panels, and that a second restore change
  nothing, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `kyubi-tor`'s `every_event_is_named_and_pinned`, slip

- **Check**: the tests of the `tor/` workspace in the `test` job of a
  landing.
- **Change under test**: the hardening of `kyubi-tor` (D632).
- **What failed**: its new log event was not in the pinned list.
- **Cause**: only the root workspace's tests had been run before the
  landing, of `tor/` clippy alone.
- **Bug**: none.
- **Follow-up**: the event is in the list.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `a_long_source_scrolls_by_key` expects the old refusal, wrong check

- **Check**: `kyubi-ui`'s unit tests, in a cloud container, after the
  tests of the changed modules had passed.
- **Change under test**: the scroll keys work on an invitation's page
  too (D282), so the refusal elsewhere names it.
- **What failed**: the test compares the whole sentence of the refusal.
- **Cause**: the sentence was changed without a search for its text.
- **Bug**: none.
- **Follow-up**: the test expects the new sentence, in this entry's
  commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `opening_and_closing_ask_nothing_until_told_to_fetch` counts a page too many, real bug

- **Check**: `kyubi-matrix`'s tests, all at once in a cloud container.
- **Change under test**: rooms open without asking (B472), merged with
  the features landed since.
- **What failed**: after a second `FetchTimelines`, which is to ask for
  nothing, the homeserver had one more request for older messages. Alone
  the test passed eight times of eight; with 16 at once it failed 34
  times of 48.
- **Cause**: not the command: the timeline had filled itself again.
- **Bug**: B687, older than the change.
- **Follow-up**: the test counts the lists given again, and allows one
  request for each. It passed 64 times with 16 at once.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2027-01-02, `opening_and_closing_ask_nothing_until_told_to_fetch` still counts a page too many, real bug

- **Check**: the same test without its allowance, 48 times with 16 at
  once in a cloud container, and another build beside it.
- **Change under test**: the repair of B687, by the count of rows that
  are left (EF-12). All of `kyubi-matrix`'s tests had passed with it.
- **What failed**: one more request for older messages, 44 times of 48.
- **Cause**: the account's copy of the list runs behind on a busy
  machine. What it was given again, 22 rows, was the list of before the
  first page, which had long come.
- **Bug**: B687.
- **Follow-up**: where the answer is yes, the account asks the core
  again with the rows of the SDK's list as it is by then. The test
  passes 48 times of 48 under the same load.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `a_sound_plays_in_its_message`, wrong check

- **Check**: view test of `kyubi-ui`, in a cloud thread's own container
  while two other builds ran: once in the run of all, and in each of
  three runs looked at beside clippy and another suite. Alone it passed
  six times in six.
- **Change under test**: rooms that wait for their account's turn
  (D333), which the test doesn't reach.
- **What failed**: the sound that a video paused was "waiting", where
  "paused" was expected.
- **Cause**: a player that stands for 300 ms says that it loads, and the
  player's page read the system's clock for it. The test's sound stands
  after a jump, and on a busy machine the steps that follow take longer.
- **Bug**: none.
- **Follow-up**: the page reads the executor's clock, which a test moves
  by hand.
- **Model**: not known for the test.

### 2026-12-25, `merged` of the room order runs out of its rlimit, wrong check

- **Check**: Verus, the gate of `kyubi-core` with `--no-cheating`, in a
  cloud container.
- **Change under test**: how the rails are arranged (component 162), a
  new module that `room_order` neither calls nor is called by.
- **What failed**: "while loop: resource limit (rlimit) exceeded" for
  the loop of `merged` in `room_order::sorting`, in every run with the
  new module, its frozen spec with stub bodies included, and not in the
  one run without it.
- **Cause**: a proof near its limit. The loop proved a step of the merge
  with four equalities of sequences and the loop's own facts in one
  query, and another module in the crate changes the solver's context.
- **Bug**: none.
- **Follow-up**: none of its own. The repair of the entry of 2026-12-23
  about the same loop, `lemma_merge_from_behind`, came to master first
  and stands. What would find the next one: a run of the gate on a
  frozen spec's commit, which the specifier did for the new module
  alone.
- **Model**: not recorded for `merged`.

### 2026-12-25, `a_verified_persons_change_holds_the_room_back` and others, wrong check

- **Check**: `kyubi-matrix`'s unit tests with matrix-sdk's mock
  homeserver, in a cloud container.
- **Change under test**: the account's part of the warning about changed
  identities (D870 to D873).
- **What failed**: after a peer's "reset" the account saw no new key,
  and the encryption state of a room could not be read.
- **Cause**: `bootstrap_cross_signing` sends the keys a client already
  has once more, so it resets nothing; `reset_cross_signing` does. And
  the mock's `mock_room_state_encryption` answers the default access
  token alone, which the clients of its encryption fixtures do not have.
- **Bug**: none in kyubi. `tests/person.rs` makes its "changed" identity
  with the first call, so what it tests is an identity that lost its
  signature.
- **Follow-up**: the new tests use the second call and
  `expect_any_access_token`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, clippy on the proved body of which browser a link opens in, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets -- -D warnings`,
  in a cloud container, after the module had verified.
- **Change under test**: the bodies of `link_browser.rs` (component
  158).
- **What failed**: `collapsible_if`, twice, on an `if let` inside an
  `if` in `decide_web`.
- **Cause**: clippy asks for a `let` chain there, which Verus refuses.
  [verus.md](implementation/verus.md) says so already, in its findings
  of 2026-12-05 and 2026-12-07.
- **Bug**: none.
- **Follow-up**: one `match` with a guard, in this entry's commit.
- **Model**: Claude Opus 5.6 as the verus-prover, in Claude Code.

### 2026-12-25, Verus on two unchanged lemmas of LB-10, flake

- **Check**: Verus on `kyubi-core::link_browser`, in a cloud container:
  the module's run on the frozen spec, and then a run with another
  solver seed.
- **Change under test**: `d18a077`, the additions to component 158,
  which touch neither lemma.
- **What failed**: `lemma_lb10_one_site_in_every_form`, proved in
  `83d5ffe`, went over the resource limit. With it repaired,
  `lemma_lb10_by_example` did so under seed 4, at half the default
  limit, and passed under the others.
- **Cause**: unstable proofs. Each asked for many cases over
  concatenated byte sequences in one query, so what the solver tried
  first, which edits elsewhere and the seed change, decided whether it
  finished.
- **Bug**: none, the statements hold.
- **Follow-up**: both are split into small lemmas, in this entry's
  commit; the module passes with six seeds at half the limit. A run with
  several seeds before `83d5ffe` would probably have shown both.
- **Model**: Claude Opus 5.6 as the verus-prover, in Claude Code.

### 2026-12-25, the Manage view moves as a save asks, bug

- **Check**:
  `view_tests::moderation::nothing_moves_as_a_name_is_typed_or_a_save_asks`,
  a view test that was there before, in the whole run of `kyubi-ui`'s
  tests in a cloud container.
- **Change under test**: a room's topic is edited as Markdown (D950).
- **What failed**: with the question before a save open, every line
  below the topic stood 19.5 px higher.
- **Cause**: a new note under the topic's field was drawn only with the
  field, which a save takes away.
- **Bug**: none in the ledger, it had not landed.
- **Follow-up**: the note stays while the save asks, in this entry's
  commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, a topic with a custom emoji starts without its formatting, bug

- **Check**:
  `edit_source::tests::a_topic_starts_from_markdown_and_says_what_is_lost`,
  a new unit test, on its first run, after the view tests of the topic's
  field had passed.
- **Change under test**: a room's topic is edited as Markdown (D950).
- **What failed**: the field held `Tea :cup:` where the topic has "Tea"
  in bold.
- **Cause**: the draft of a message that hides nothing falls back to its
  plain body, so the second try, with the emoji as its name, was never
  reached.
- **Bug**: none in the ledger, it had not landed.
- **Follow-up**: the first draft counts only where it gives the topic
  again, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, two search tests hear the topic asked for, wrong check

- **Check**:
  `view_tests::search::a_slash_searches_the_room_and_the_keys_walk_what_is_found`
  and `view_tests::search::the_search_chords_work_from_the_composer`, in
  the same run.
- **Change under test**: a timeline follows its room's details, for the
  topic in its header (D950).
- **What failed**: the tests compare every command the account heard
  since the room was opened, and there was one more.
- **Cause**: the tests, which took the list from before the search.
- **Bug**: none.
- **Follow-up**: they name the command first, in this entry's commit.
  Two tests of the search over all accounts
  (`one_list_for_all_accounts_by_the_keyboard_alone` and
  `..._by_the_mouse_alone`) failed the same way on 2026-12-26 when the
  two features were merged, and name it too.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `a_room_kept_out_meanwhile_receives_nothing` found a crash, a bug in new code

- **Check**: a new view test of `kyubi-ui`, run locally before its
  change was committed.
- **Change under test**: rooms kept out of messages to several rooms
  (D237).
- **What failed**: "attempt to subtract with overflow" in
  `keep_offered`, after another account's setting kept out a ticked room
  while the picker was open.
- **Cause**: the rooms that lose their tick were counted by the rows of
  the picker, and a room has a row in each place it is listed in, so
  more were taken off than there were.
- **Bug**: in code that no commit held, so it has no entry in the bug
  ledger.
- **Follow-up**: they are counted by the ticked targets.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, clippy on a value that is only read, style

- **Check**: `check`'s `clippy` job, on a push of the working branch.
- **Change under test**: rooms kept out of messages to several rooms
  (D237).
- **What failed**: `clippy::needless_pass_by_value` on `read` in
  `kyubi-matrix`'s `account/read_only.rs`.
- **Cause**: the function came to hand its argument on by reference when
  a lookup of two settings was added. Clippy had not run locally: the
  tests had, on the author's word that the push would lint it.
- **Bug**: none.
- **Follow-up**: it takes a slice.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, clippy on the tests of rooms kept out, style

- **Check**: `check`'s `clippy` job, on two pushes of the working
  branch.
- **Change under test**: rooms kept out of messages to several rooms
  (D237), and those a space keeps out (BR-21).
- **What failed**: `clippy::assert_is_empty` on two assertions of
  `kyubi-ui`'s `view_tests/broadcast.rs`, then `clippy::map_unwrap_or`
  in the tests of `kyubi-matrix`'s `account/keep_out.rs`.
- **Cause**: neither was linted before the push.
- **Bug**: none.
- **Follow-up**: written as clippy asks.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, clippy on the proof of the rooms a space keeps out, slip

- **Check**: clippy (`cargo clippy --workspace --all-targets`), the
  `clippy` job of `check`, CI run 51965080304, job 160666852712.
- **Change under test**: `fcf91794a`, the body and proofs of BR-21 in
  `kyubi-core::broadcast_spaces`.
- **What failed**: `semicolon_if_nothing_returned` on a `proof` block
  that is the last statement of an `if` without a value, in
  `kept_out_by_a_space`.
- **Cause**: once the proof is erased, clippy takes the block for the
  value of the `if`. docs/implementation/verus.md has the same of a
  `proof` block at the end of a unit function.
- **Bug**: none.
- **Follow-up**: this commit proves the step over the longer list first
  and then does the `push`, which is the last statement now.
- **Model**: `claude-opus-5-6`, as the verus-prover (Claude Code, cloud
  container).

### 2026-12-25, the header of a room waits for its topic, wrong check

- **Check**:
  `view_tests::timeline_look::every_written_text_of_a_room_is_drawn_with_the_chosen_emoji`,
  a view test that was there before, in the second whole run of
  `kyubi-ui`'s tests in a cloud container.
- **Change under test**: the header shows no topic until the account's
  actor has read it, since the room list's plain text may say what a
  spoiler hides (D950).
- **What failed**: the topic was not among the texts drawn.
- **Cause**: the test set the topic in the room list alone.
- **Bug**: none.
- **Follow-up**: the test hands over the room's details too, in this
  entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `Profiles::active` (PF-7) no longer verifies, wrong check

- **Check**: the Verus gate on `kyubi-core`, in the cloud container of
  the session that builds the renaming and deleting of profiles.
- **Change under test**: the revised spec of PF-17 to PF-24 (component
  92, commit `bbfce2737`), which adds specification functions, types and
  the submodule `profiles::work` to the module. It changes neither the
  body nor the contract of `Profiles::active`.
- **What failed**: the postcondition of `Profiles::active`, proved since
  2026-12-22, beside the stubs' failures that were expected.
- **Cause**: a proof that held by a narrow margin. The answer is the
  table's list reversed, an equality of two sequences item by item that
  the solver had found unaided and did not find once the module around
  it had grown. That the module's size did it is inferred: nothing else
  changed.
- **Bug**: none.
- **Follow-up**: one assertion in the same commit,
  `list@ =~= self.active@.reverse()`. With it the module verifies on a
  harness with three solver seeds, and the whole crate passes the gate.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, clippy on the window bar's edge, slip

- **Check**: clippy with `--all-targets`, in a cloud container, and
  `check.yml` for the same push.
- **Change under test**: controls that reach the window's edge (D812).
- **What failed**: `redundant_closure_for_method_calls`.
- **Cause**: the tests and the running app had been tried before clippy.
- **Bug**: none.
- **Follow-up**: written as clippy asks, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, a test's imports on Windows, slip

- **Check**: `kyubi-ui`'s build for its tests, on-ci run 51846060462 on
  Windows.
- **Change under test**: controls that reach the window's edge (D812).
- **What failed**: `unused_imports`, which CI denies.
- **Cause**: two imports serve a test that is built on Linux only.
- **Bug**: none.
- **Follow-up**: the imports carry the test's `cfg`, in this entry's
  commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `the_palette_offers_what_the_kyubi_preset_leaves_unbound`, wrong check

- **Check**: `kyubi-ui`'s unit tests, in a cloud container, after the
  tests of the changed modules had passed.
- **Change under test**: a chord for the log in the `kyubi` preset
  (D813).
- **What failed**: "workspace::OpenLog has no key in kyubi".
- **Cause**: the test lists actions without a key by hand.
- **Bug**: none.
- **Follow-up**: the list has `workspace::ToggleLog` in its place, in
  this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, the background tasks' tests press keys that moved, wrong check

- **Check**: `kyubi-ui`'s unit tests, after the branch of the background
  tasks (D680) was merged with master.
- **Change under test**: the merge, with Vim's keys as a layer (D560),
  reasons for joining and leaving (D463) and the tasks view.
- **What failed**: four of the view's tests, which open it with
  `space o t`: a key of Vim's layer alone now. And
  `each_room_joined_is_told_why`, whose fake account left out the reason
  of a join in a list.
- **Cause**: both sides of the merge were right by themselves.
- **Bug**: none; but the default preset had no key for the view, which
  has `secondary-shift-b` since.
- **Follow-up**: the tests press that key, and the fake notes the
  reason, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, a reader is not named by the member list, once, flake

- **Check**: `kyubi-matrix`'s
  `readers::a_reader_the_sync_left_out_is_named_by_the_member_list`, on
  a cloud container with four cores, among 66 tests at once.
- **Change under test**: a join in a list is refused by an alias (B690),
  which that test does not reach.
- **What failed**: the wait for the reader's name ran out.
- **Cause**: not found. It passed in the whole run before, in six runs
  of three tests and in one of 29.
- **Bug**: none known.
- **Follow-up**: none; an entry to count by, should it fail again.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, rustdoc of kyubi-matrix on the background tasks, slip

- **Check**: `check.yml`'s clippy job, its rustdoc step, on the pushed
  branch.
- **Change under test**: `account/steer.rs`, which pauses and cancels
  bulk commands (D681).
- **What failed**: the module's public text links to `Turns::put_off`,
  which is private.
- **Cause**: clippy and the tests ran before the push, rustdoc did not.
- **Bug**: none.
- **Follow-up**: the text names it without a link, and `cargo doc` runs
  beside clippy before a push from here on.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-27, a write that is given up in the message index on Windows, wrong check

- **Check**: `kyubi-matrix`'s `message_index::tests::`
  `a_room_is_marked_before_a_write_until_every_one_is_taken_in`, in CI's
  `test (windows-2025)` of a landing run for several features.
- **Change under test**: none that touches it.
- **What failed**: the room was no longer marked as having a write out.
- **Cause**: the test gave a write that never ends up after 50 ms. On a
  busy machine it had not begun by then, since the room is marked on
  disk first, so it was rightly not counted.
- **Bug**: none.
- **Follow-up**: in this entry's commit the test gives it up as soon as
  it has begun, whatever time that takes.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `the_viewer_is_worked_from_the_windows_edges` beside the quick reactions, slip

- **Check**: `kyubi-ui`'s view tests on two features that waited for one
  landing, put together by another thread.
- **Change under test**: the quick reactions (D515), with the clicks at
  the window's edge (D812).
- **What failed**: a click at the bottom edge under *Reply* in the image
  viewer did not press it.
- **Cause**: the quick reactions are drawn at 16 px, the emoji they
  replace at 14, and with the same padding they made the row 3 px
  higher. *Reply*, in its middle, ended above the band at the edge.
- **Bug**: none on master; found before either landed.
- **Follow-up**: they have a height that is no larger than that of
  *Reply*, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, a right short code lists emoji that have nothing to do with it, slip

- **Check**: `kyubi-ui`'s view tests of the completion menu, in a cloud
  container.
- **Change under test**: emoji found with letters left out or a slip
  (D517).
- **What failed**: two tests that type a whole short code and expect one
  entry. `:wave` had "wales", "watermelon" and five more behind the
  waving hand.
- **Cause**: the rule was tried on mistyped codes, where the first
  entries were right, and its lists for right ones were not read to the
  end. Neither the proof nor the audit could object: the specification
  said the same.
- **Bug**: none on master.
- **Follow-up**: where something holds what is typed in one piece, only
  that and near matches are listed (ES-5, D517), in the commit that uses
  the rule.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, the quick reactions do not say whether they identify someone, slip

- **Check**: `kyubi-settings`'
  `registry::free_text_says_whether_it_identifies_someone`, in a cloud
  container, in the full run before the landing.
- **Change under test**: `timeline.quick_reactions` (D515).
- **What failed**: a setting that takes free text and can be set for a
  room must declare `identifies` (D621), and the list did not.
- **Cause**: only the tests of the schemas ran while it was written.
- **Bug**: none of its own, nothing had landed: the check asked for the
  decision before anything could go wrong.
- **Follow-up**: the list is declared as identifying, since a custom
  emoji may be named after a person or a room, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, a new account event is not named in the end-to-end tests, slip

- **Check**: clippy over the workspace, in a cloud container, before the
  landing.
- **Change under test**: `AccountEvent::ReactionUses` (D516).
- **What failed**: two matches over every event in `kyubi-e2e`'s tests
  lack it (E0004). Clippy also found two closures that name a method, an
  unneeded path and an `assert!` on an empty list in new tests.
- **Cause**: only the crates being written were built until then.
- **Bug**: none.
- **Follow-up**: named and rewritten, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, a proof that ends a block and a long type, clippy

- **Check**: `check.yml`'s clippy, on two pushes.
- **Change under test**: the merge sort of a room's members (bug B1030).
- **What failed**: `semicolon_if_nothing_returned`: with the proof block
  after it erased, clippy took `proof` for the last statement of an
  `if`. The next push failed on `type_complexity`, in a field of the
  members view, which the first had not reached.
- **Cause**: a `proof` block as the last thing in a block of an exec
  function, and a tuple in a tuple in an `Option`.
- **Bug**: none.
- **Follow-up**: the proof stands before the statement it is about, and
  the inner tuple has a name, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, the quick check of the knocking branch, format and a link

- **Check**: `check.yml` on the branch after a merge of master, its
  steps `fmt-check-changed` and `cargo doc`.
- **Change under test**: asking to join a room (D740 to D742).
- **What failed**: `verusfmt` wanted other line breaks in
  `kyubi-core/src/knocking.rs`, and the public documentation of
  `account/knocking.rs` linked to a private function.
- **Cause**: `verusfmt` is not in the container the file was written in,
  and `cargo doc` had not been run there.
- **Bug**: none.
- **Follow-up**: `verusfmt`'s difference applied from the job's log; the
  link is plain code now.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `a_late_word_of_an_earlier_leave_is_no_answer` fails after a repair, wrong check

- **Check**: `kyubi-matrix`'s unit tests of the changed modules.
- **Change under test**: a request that a sync has told of counts as
  told of, also where the task hears later that it went out (B759).
- **What failed**: an earlier leave was told as the end of the request.
- **Cause**: the test stood a sync that tells of the request in for the
  SDK's own note of it, which is the case the repair tells apart.
- **Bug**: none.
- **Follow-up**: the test writes the note as the SDK does.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, clippy on the knocking branch, a named lifetime

- **Check**: `cargo clippy` over the workspace with warnings denied.
- **Change under test**: a test helper for the members who ask to join.
- **What failed**: a lifetime that can be left out had a name.
- **Cause**: written so, and clippy ran after the commit.
- **Bug**: none.
- **Follow-up**: left out.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, the format check of whom a message notifies, slip

- **Check**: `just lint` (`verusfmt --check`), lint, in `check.yml` run
  51842043626, job 160274824240, and the same check in `on-ci.yml` run
  51842041168.
- **Change under test**: the body of `calls_unseen` and the lemma beside
  it (component 49, BR-15), on its working branch.
- **What failed**: the layout of three clauses of
  `lemma_br15_whom_a_message_notifies_in_values`, each the last before a
  comment, which verusfmt 0.7.4 breaks over four lines.
- **Cause**: verusfmt is not installed in the cloud container, so the
  layout was written by hand with the frozen spec.
- **Bug**: none.
- **Follow-up**: laid out as the check prints it, in this entry's
  commit. No clause changes.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `check.yml` on the mentions of a broadcast, slip

- **Check**: `check.yml`'s clippy and `just md-check`, on a push before
  the landing.
- **Change under test**: D236's last fixes.
- **What failed**: `wrong_self_convention` on a new
  `DraftText::as_names` that takes `self`, and MD013 on a paragraph of
  D235.
- **Cause**: clippy had run before the method was added, and `rumdl` had
  formatted the other changed files only.
- **Bug**: none, nothing had landed.
- **Follow-up**: the method is `names_only`, and the paragraph is
  wrapped.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `quiet::rule_sets_are_read_as_what_they_mean`, flake

- **Check**: all of `kyubi-matrix`'s `it` tests on a merge of the
  mentions (D236) with the run ahead of them, in the cloud container.
- **Change under test**: none that reaches it.
- **What failed**: the test used a whole core without end, once in the
  whole suite and in none of 8 runs by itself.
- **Cause**: `wiremock` 0.6.5 waiting for a lock in a poll that has used
  tokio's budget up (2026-12-22, above). The stack shows the `MockGuard`
  that matrix-sdk's `ok_and_run_with_response` drops, called from the
  test's own `account`, which runs for each of its 13 rule sets.
- **Bug**: none in kyubi.
- **Follow-up**: the test runs unconstrained, as those of pins do. The
  rest is in `TODO.md`, "Mock servers dropped in a fresh poll".
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, clippy on the bodies of NV-8 to NV-13, slip

- **Check**: `check.yml`'s clippy, run 51842896338, on the push of the
  bodies and proofs.
- **Change under test**: `row_of` and `kept_row` of
  `kyubi_core::navigator`.
- **What failed**: `manual_abs_diff` and `len_zero`.
- **Cause**: the distance of two rows was written out, since `vstd` has
  no specification of `abs_diff`, and a length was compared with 0.
- **Bug**: none.
- **Follow-up**: an `expect` with that reason, and `is_empty`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `the_navigator_goes_to_the_room_that_is_opened` ends in another space, bug

- **Check**: a new view test of the navigator's option to show the open
  room (D453), on its first run.
- **Change under test**: the option itself, before it landed.
- **What failed**: with two rooms side by side, opening and closing the
  settings took the navigator to the other room and back.
- **Cause**: the shell passed the room last looked at while a view
  without a room had the focus, and the panel beside the settings
  counted as that.
- **Bug**: B394.
- **Follow-up**: the shell passes the focused panel's room, and D453
  says so.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `every_sequence_has_words` on `space n a`, slip

- **Check**: `kyubi-ui`'s unit tests in full, after those of the changed
  modules had passed.
- **Change under test**: the key of `navigator::ToggleFollow` (D453).
- **What failed**: the hints of a started sequence had no plain words
  for the key.
- **Cause**: the palette's entry turns on the setting's value, which the
  hints do not have, so such a key needs words of its own in `BY_KEYS`.
- **Bug**: none, nothing had landed.
- **Follow-up**: the words, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, rustdoc on the doc comment of `follow`, slip

- **Check**: `check.yml`'s documentation step, on the push of the
  navigator's part of D453.
- **Change under test**: `kyubi_core::navigator::follow`.
- **What failed**: a link to `spec_follow`, which is no item outside
  Verus.
- **Cause**: a specification function was linked as an exec one is.
- **Bug**: none.
- **Follow-up**: its name in code font.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, `a_list_of_invitations_reads_one_after_another`, slip

- **Check**: `kyubi-ui`'s unit tests in a cloud container.
- **Change under test**: the inbox reads the invitations it lists while
  its tab is on screen (D437, D282).
- **What failed**: the test asked for the list by calling
  `list_invitations` itself, and nothing was read.
- **Cause**: each frame now says whether the list is on screen, which
  took back what the test had asked for.
- **Bug**: none.
- **Follow-up**: the test opens the inbox's tab, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, a tour of the planted texts opens another room on Windows, wrong check

- **Check**: `kyubi-automation`'s
  `no_reply_carries_planted_text_without_its_permit`, in a landing's run
  of the tests on Windows.
- **Change under test**: the `space` keys that belong to the Vim keys
  alone (D564), with five other features. None of them is the cause.
- **What failed**: a module's text and the draft were never seen. The
  same code then failed in 13 of 24 runs on a Windows runner, four at a
  time, and in none of 25 on Linux under load.
- **Cause**: the tour tried once to open its room, before the navigator
  had the account's space. `navigator::ShowNthSpace` was refused, and
  `navigator::OpenNthRoom` then opened the first room outside spaces, an
  invitation, or none. Nothing opened the room again before the texts
  were looked for.
- **Bug**: none.
- **Follow-up**: the tour opens no room without the space, and tries for
  up to ten seconds, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, the inventory test does not know the decoding process, wrong check

- **Check**: `kyubi-e2e`'s `inventory` tests,
  `every_lint_exception_is_a_sanctioned_site` and
  `constructors_appear_only_at_sanctioned_sites`, in a cloud container
  and in CI's `check`.
- **Change under test**: `clippy.toml` refuses the decoders outside the
  decoding process (D850).
- **What failed**: fourteen new exceptions were not on the test's list,
  nor the sockets that the confined process tries to open.
- **Cause**: the list was not extended with the lint.
- **Bug**: none.
- **Follow-up**: the sites are listed, with two reasons of their own, in
  this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, a large photo is refused in a build without optimisation, wrong check

- **Check**: `kyubi-decoder`'s `large_photos_are_shown_in_the_viewer`,
  on its first run.
- **Change under test**: the resize that goes row by row, and the limit
  on the processor time (B861, B862).
- **What failed**: a photo of 20 megapixels was refused after twice 30
  seconds, the new limit.
- **Cause**: the decoders took minutes in a development build. There a
  large photo would also have passed kyubi's own limit of 15 seconds.
- **Bug**: none in what ships.
- **Follow-up**: `Cargo.toml` optimises the picture decoders in
  development builds too.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, a module's fallback row after merging master, flake

- **Check**: all of `kyubi-ui`'s unit tests on the merged tree of the
  number keys, 150 tests to a process, in the cloud container.
- **Change under test**: the number keys and key badges (D860 to D863),
  which the test does not touch.
- **What failed**:
  `a_custom_event_reaches_its_renderer_and_then_the_fallback`, "with the
  flag off the fallback draws the note": 2 draws where 1 was expected.
- **Cause**: two tests count the test module's draws in one static
  counter, so they disturb each other as threads of one process. CI's
  runner, nextest, gives each test a process of its own. Run alone it
  passed three times of three.
- **Bug**: none.
- **Follow-up**: none; run these tests one to a process.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, nobody types in a room the account left, flake

- **Check**: the tests of four crates on a trial merge of the rails with
  the commit on `ci/landing`, in the cloud container, four at a time.
- **Change under test**: the rails (D940, D941), which the test does not
  touch.
- **What failed**: `readers::nobody_types_in_a_room_the_account_left`,
  once: "waited for Bob typing" for 30 seconds and got no typing event.
  Eight runs of eight passed right after.
- **Cause**: not found. The test queues the typing notice as soon as the
  timeline is there; a sync that brings it before the actor listens for
  typing notices would lose it.
- **Bug**: not known. If that is the cause, the app loses a notice in
  the same way, until the next one.
- **Follow-up**: open, for whoever sees it again.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, two features take `space n p`, slip

- **Check**: the tests of `kyubi-ui`, `kyubi-matrix`, `kyubi-settings`
  and `kyubi-e2e` on a trial merge of the rails with the commit on
  `ci/landing`, in the cloud container.
- **Change under test**: the rails (D940, D941).
- **What failed**: `no_keys_mean_two_things_on_a_message` and
  `each_presets_defaults_pass_the_startup_check`: the check of older
  photos (D584), which was landing, binds `space n p` and
  `space n shift-p` too. Git merged the two without a conflict.
- **Cause**: features that wait for a landing do not see each other's
  keys.
- **Bug**: none, neither had landed.
- **Follow-up**: the rails take `space n k` and `space n shift-k`, which
  no waiting feature binds.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, six tests of the settings beside themselves, slip

- **Check**: the whole workspace's tests, started twice by mistake with
  one target directory, in the cloud container.
- **Change under test**: the rails (D940, D941) merged with the commit
  on `ci/landing`.
- **What failed**: six tests of `kyubi-settings`, among them
  `reformat::no_comment_changes_a_value` with "the old directory goes:
  Directory not empty".
- **Cause**: these tests keep their files under fixed names in
  `CARGO_TARGET_TMPDIR`, so two runs with one target directory take each
  other's files away. With one run all six pass.
- **Bug**: none.
- **Follow-up**: none; one test run to a target directory.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, a test of the rails beside a new field, slip

- **Check**: a build of the whole workspace's tests on a trial merge of
  the rails with the commit on `ci/landing`, in the cloud container.
- **Change under test**: the rails (D940, D941).
- **What failed**: E0063 in `crates/kyubi-matrix/tests/rail.rs`: the
  test's store named every field of `SpaceSetting`, and the rooms kept
  out of messages to several rooms (D237), which were landing, add one.
  Git merged the two without a conflict.
- **Cause**: features that wait for a landing do not see each other's
  fields.
- **Bug**: none, neither had landed.
- **Follow-up**: the test names the one field it sets and takes the rest
  from `Default`, which compiles with and without the new field.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the rails miss an event, four lints and an inventory name, slip

- **Check**: `check.yml` (clippy with pedantic lints, and the lint job
  with the egress inventory's tests) and the first run of the whole
  workspace's tests.
- **Change under test**: the rails (D940, D941).
- **What failed**: two test files of `kyubi-e2e` match every
  `AccountEvent` and lacked the two new ones; four clippy hints; and row
  62 of the inventory named a module where a function belongs. The
  repair of the row was not run, and the next run of all tests failed on
  the same test: the row also named a command with its type, which the
  test takes for a function's path.
- **Cause**: until then the branch had only been checked crate by crate,
  without `kyubi-e2e`, and without clippy.
- **Bug**: none.
- **Follow-up**: none; the checks did what they are for.

### 2026-12-26, the panel at a link against the rules for every action, real

- **Check**: `kyubi-ui`'s unit tests of the keymap and the palette, in a
  cloud container.
- **Change under test**: the panel at a link and its actions (D900).
- **What failed**:
  `the_standard_preset_has_no_bare_key_or_space_binding` (the digits of
  the browsers), `every_entry_does_something_*` (a look for browsers
  that found none said nothing, and "ask again" was offered where links
  ask already), and `the_first_entries_are_the_ones_everyone_needs`
  ("open l" found an entry about links before "Open the log").
- **Cause**: rules that hold for every new action, met only halfway.
- **Bug**: none, the change had not left its branch.
- **Follow-up**: `alt` with the digit in the standard preset, a line in
  the status bar for every look, `needs(..)` for `link::AskAgain`, and
  other titles, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-25, a sent picture's preview is not in the log, wrong check

- **Check**: the gui tier's
  `two_accounts_send_read_and_pool_keys_in_their_own_panels`, on the
  first run of its new part, in CI on Linux.
- **Change under test**: decoding received pictures in a process of
  their own (D850).
- **What failed**: "the picture is shown in its room": no
  `account.preview` record within 30 seconds.
- **Cause**: that event is logged as `debug`, which a session doesn't
  keep unless its filter asks for it.
- **Bug**: none.
- **Follow-up**: the test reads what the message's row shows, from the
  snapshot.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-25, clippy: a view calls a function only tests have, wrong code

- **Check**: `cargo clippy --workspace --all-targets`, after all view
  tests had passed.
- **Change under test**: the arrow that points to the first unread
  message (D521).
- **What failed**: `TimelineLists::screen_of` exists under `cfg(test)`
  alone, so the crate built for its tests and not for the application.
- **Cause**: `cargo test --lib` was taken for proof that it compiles.
- **Bug**: none, nothing had landed.
- **Follow-up**: none; clippy over all targets is what finds it, and
  runs before each landing.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, the plain build of `kyubi-core`, slip

- **Check**: `cargo build`, Clippy and `cargo doc` of `kyubi-core`, in a
  cloud container.
- **Change under test**: the amended spec of when an account is
  connected (component 146), before its commit.
- **What failed**: `EdgeModel` was not found in `connect_when`.
- **Cause**: an event's variant holds the type, and the `use` stood
  under `cfg(verus_only)` with the specification functions, so that
  Verus alone saw it. The whole crate's proofs ran first and said
  nothing.
- **Bug**: none, nothing had landed.
- **Follow-up**: the type is imported for both, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, the first run of the tests of a pause and its waits, wrong check

- **Check**: the tests of `kyubi-ui`, `kyubi` and `kyubi-matrix` that
  the change concerns, on GitHub's Linux machines.
- **Change under test**: pausing accounts, start modes and profiles that
  never run together (D594 to D596), before landing.
- **What failed**: 3 of 193. `the_start_modes_reach_the_restore` found
  no start mode. `after_a_sleep_an_account_waits_a_time_of_its_own` and
  `a_wait_that_slept_ends_a_random_time_after_waking` saw no sleep.
- **Cause**: the first read accounts whose settings no key had opened.
  The other two moved GPUI's test clock with `advance_clock`, which runs
  each timer at its own time, so that none is ever late. A sleep is one
  step of the scheduler's clock with the timers run after it.
- **Bug**: none.
- **Follow-up**: the tests open the settings, and sleep with
  `waking::sleep_through`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, Clippy of a merge into the profiles' names, slip

- **Check**: Clippy in `check.yml`, on the branch.
- **Change under test**: a merge of master into the renaming of profiles
  (D243, D244).
- **What failed**: `needless_pass_by_value` in `kyubi-settings`'
  `write.rs`.
- **Cause**: a function was split in two while the merge was settled,
  and only the tests were run on it before the push.
- **Bug**: none.
- **Follow-up**: the argument is a reference.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, Clippy of the pause, slip

- **Check**: Clippy of `kyubi-ui` in `check.yml`, on the branch.
- **Change under test**: the same (D594 to D599).
- **What failed**: ten warnings: eight missing semicolons, a closure
  that only calls a method, and an `Option<Option<_>>`.
- **Cause**: only `cargo check` ran in the cloud container, whose disk
  was full.
- **Bug**: none.
- **Follow-up**: all ten are mended, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, all tests of the interface with the dashboard's key and button, code bug

- **Check**: the tests of `kyubi-ui`, `kyubi`, `kyubi-matrix` and
  `kyubi-settings`, on GitHub's Linux machines.
- **Change under test**: the dashboard's key and its button in the
  window bar (D598, D599), before landing.
- **What failed**: 2 of 3,073. `the_kyubi_preset_has_the_chords_of_d119`
  missed the key in the context that holds in text too, and
  `the_bars_field_covers_nothing_in_a_narrow_window` found the bar's
  field up against the new button in a window 640 px wide. On Windows
  `the_bars_field_keeps_its_room_at_the_largest_zoom` failed instead,
  whose window is made just wide enough for the bar: it is a button
  wider now.
- **Cause**: the key was bound outside text alone, against what D598
  says. The bar measured the whole window, its shadow on Linux included.
- **Bug**: B1021 for the bar. The key had not landed.
- **Follow-up**: both are mended, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, Clippy of the property test of bot commands, slip

- **Check**: clippy of `kyubi-ui`'s tests, in the cloud container.
- **Change under test**: `bot_command_property_tests.rs` (D77), before
  its first commit.
- **What failed**: `clippy::unwrap_in_result` on an `expect` in a helper
  that returned a `Result`.
- **Cause**: written so.
- **Bug**: none.
- **Follow-up**: the helper is arranged another way.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, mutation pass over bot commands, wrong check

- **Check**: the independent mutation pass (D84) over component 160.
- **Change under test**: its third freeze, proved.
- **What failed**: 23 of 129 mutants were accepted that are misreadings.
- **Cause**: the clauses of `fit` name the functions a misreading
  changes, and the lemmas in values name neither an alias, a room nor an
  event; no value has a mention within a quotation.
- **Bug**: none: the code has none of the 23.
- **Follow-up**: the `TODO.md` item "Second statements for the
  misreadings of bot commands that Verus accepted".
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, tests of the buttons of bots, wrong check

- **Check**: the view tests and the tests against a mock homeserver,
  while they were written, in the cloud container.
- **Change under test**: the buttons under a bot's message (D921).
- **What failed**: a test of a press in a thread looked for its row in
  the room's timeline; one gave a parameter's default another key than
  MSC4391's; one sent power levels as a timeline event, which count only
  as state there; one counted rows from 0.
- **Cause**: the tests.
- **Bug**: none.
- **Follow-up**: the four are written another way.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, lists that name every action, slip

- **Check**: `which_key_tests`, `drift_tests` and `palette_tests` of
  `kyubi-ui`, in the cloud container.
- **Change under test**: the same.
- **What failed**: 3 of 1,761: the actions of the form for a button's
  values, and the palette's title for a press, were on no list.
- **Cause**: only the tests of the change itself had been run.
- **Bug**: none.
- **Follow-up**: the lists name them.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, rustdoc of the buttons of bots, slip

- **Check**: `cargo doc --workspace --no-deps` with warnings denied, in
  the cloud container.
- **Change under test**: the same.
- **What failed**: the module text of `kyubi-matrix`'s `buttons.rs`
  linked two items that are not public.
- **Cause**: rustdoc was run only after everything else.
- **Bug**: none.
- **Follow-up**: the two are named without a link.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, mutation pass over bot buttons, wrong check

- **Check**: the independent mutation pass (D84) over component 170.
- **Change under test**: its second freeze, proved.
- **What failed**: 2 of 129 mutants were accepted that are misreadings,
  each once the literal second statement is misread in the same way: a
  button with a picture alone that holds no ID, and a later button with
  a used ID that does not count for the rule of the rows.
- **Cause**: no statement in values had either case.
- **Bug**: none: the code has neither.
- **Follow-up**: `lemma_bb1_drawn_in_values` and
  `lemma_bb3_rows_in_values` have them.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the list of files that write files, slip

- **Check**: `inventory::every_place_that_writes_a_file_is_listed`, in
  the cloud container.
- **Change under test**: renaming and deleting profiles (D243, D244),
  after `master` was merged and before landing.
- **What failed**: `kyubi-settings`' `profiles.rs`, which copies a
  renamed profile's settings folder, was not on the list.
- **Cause**: the list came to `master` while the change was made (D637).
- **Bug**: none. It copies settings files, with their permissions, and
  nothing received.
- **Follow-up**: it is listed, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the inventory and Clippy after the panel at a link, slip

- **Check**: `check.yml` on GitHub: the inventory test of `kyubi-e2e`,
  and Clippy.
- **Change under test**: the choice of a browser for links (D900 to
  D903), before landing.
- **What failed**: `every_place_that_writes_a_file_is_listed` named
  `kyubi-platform`'s `browsers.rs`,
  `inventory_rows_name_code_that_exists` found no file for
  `FoundBrowser::open`, and Clippy a closure that a method's name
  replaces.
- **Cause**: the lock of Tor Browser was opened to be read through
  `OpenOptions`, which the test takes for a write. The inventory's row
  named a method, and the test reads each path as a function of a
  module. The test had not been run with the change.
- **Bug**: none.
- **Follow-up**: `File::open`, and other words in the row, in this
  entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the lock file of the `tor` workspace, slip

- **Check**: Clippy of the `tor` workspace in `check.yml` on GitHub.
- **Change under test**: the choice of a browser for links (D900 to
  D903), before landing.
- **What failed**: `--locked` refused `tor/Cargo.lock`.
- **Cause**: `kyubi-platform` got `windows-registry`, and the other
  workspace that uses the crate has a lock file of its own.
- **Bug**: none.
- **Follow-up**: that one package was added to it, in this entry's
  commit. The first failure of the same run hid it, since the stages
  stop at one.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the random walk with the badge of the log's button, code bug

- **Check**: all view tests of `kyubi-ui`, in a cloud container.
- **Change under test**: the count of unseen warnings and errors on the
  log's button (D814), before landing.
- **What failed**: 1 of 1,784. `the_workspace_holds_under_a_random_walk`
  shrank to one step, a record stored while nobody does anything: the
  frame drawn was not what a full redraw draws.
- **Cause**: each frame read the log's counts anew, while the wake waits
  up to 250 ms. A frame drawn meanwhile for another reason showed the
  badge early, so what the window showed depended on why it was drawn.
- **Bug**: none in the ledger; it had not landed.
- **Follow-up**: the wake takes the counts over, and a frame draws what
  it left, in this entry's commit.

### 2026-12-26, rustdoc of kyubi-matrix on the end of a command, slip

- **Check**: rustdoc with warnings denied, for `kyubi-matrix` and
  `kyubi-ui`, in a cloud container before landing.
- **Change under test**: a quit ends the commands on several people
  first (B1072).
- **What failed**: the module text of `account/steer.rs`, which is
  public, linked `Stop::send_out`, which is not.
- **Cause**: the link was written before the method was made private to
  the crate's module.
- **Bug**: none.
- **Follow-up**: a name without a link, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `kyubi-core` without Verus after its proof, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets`, type check and
  lint, in a cloud container, right after the whole crate had verified.
- **Change under test**: the bodies and the proof of one view beside a
  room (LT-61 to LT-64, D961), before they were committed.
- **What failed**: "cannot find type `NodeId` in this scope" in
  `layout/side.rs`; and, once it was imported, `collapsible_if` twice.
- **Cause**: `NodeId` came in only by a `use super::*` under
  `cfg(verus_only)`, which is enough for Verus and not for rustc. The
  nested `if`s were written so.
- **Bug**: none.
- **Follow-up**: the import and two bodies changed before the commit
  that adds this entry, and the crate verified again.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the tests of the interface with the button for hidden tabs, code bug

- **Check**: the unit tests of `kyubi-ui`, in a cloud container.
- **Change under test**: the button that says how many tabs are out of
  view, and pinned tabs (D962, D963), before landing.
- **What failed**: 1 of 1,780 that should have passed.
  `the_shown_tab_is_in_view` found the shown tab wider than its bar in a
  split 211 px wide.
- **Cause**: the button took 88 px of every bar, and a tab kept its
  width where the bar had less than that left.
- **Bug**: none that landed.
- **Follow-up**: the button is a short one in a row narrower than 320
  px, and no tab is wider than what shows it, in this entry's commit;
  `a_narrow_group_has_a_short_button` tests the first.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, end-to-end test of threads as tabs, code bug

- **Check**: the `gui` tier on GitHub's Linux machine, asked for on the
  branch before landing.
- **Change under test**: one view beside a room (D961).
- **What failed**: 1 of 11.
  `with_the_threads_module_threads_open_as_tabs_and_next_unread_moves`
  found two thread tabs where the second thread takes the first's.
- **Cause**: asking to keep a view beside a room came to end a thread's
  mark too, and what the user does in a panel asked the same way. So a
  reply in a thread made its tab one of its own, also without the
  setting. `kyubi-ui`'s tests opened threads and wrote in none.
- **Bug**: none that landed.
- **Follow-up**: using a panel keeps previews alone, in this entry's
  commit; `a_used_thread_makes_way_for_the_next` failed before.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `the_selection_shows_only_while_the_list_has_the_keys`, wrong check

- **Check**: a view test of `kyubi-ui` (`view_tests/timeline_look.rs`),
  in a cloud container.
- **Change under test**: another tab gets the keys where the one before
  had them (D964).
- **What failed**: "back again": after the navigator, the room's row was
  not drawn as selected.
- **Cause**: the test came back to the room by its tab. From the
  navigator that now gives the keys to the composer, as a click on the
  room does (D200).
- **Bug**: none.
- **Follow-up**: the test goes back with `ToggleDockFocus`, which leaves
  the keys on the messages.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the list of build scripts with the font cleaner, slip

- **Check**: `cargo-deny check`, run in a cloud container before
  landing.
- **Change under test**: the cleaner of a theme's font files (D1005).
- **What failed**: `fontsan` 0.8.0 and `wuff-capi` 0.2.0 have a build
  script, and `deny.toml` did not allow them.
- **Cause**: a dependency was added without running the program, which a
  cloud container does not have by itself.
- **Bug**: none.
- **Follow-up**: both scripts were read and allowed. The first compiles
  the C++ sources it ships, the second names the directory of its
  headers.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the path of a theme's picture on Windows, slip

- **Check**: `theme_picture::a_theme_names_only_its_own_pictures`, on
  Windows through on-ci.yml before the landing.
- **Change under test**: the pictures that a theme brings (D1004).
- **What failed**: the test compared paths as text, and its own had `/`
  where the program's had `\`.
- **Cause**: the test joined several parts of a path as one string.
- **Bug**: none in the program.
- **Follow-up**: the test takes its paths apart and joins them again.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, a fuzz target behind the decoding process's font answer, slip

- **Check**: `cargo check --bins` in `fuzz/`, as `check.yml` runs it
  when a file that a target includes changed.
- **Change under test**: the answer with a cleaned font (D1005).
- **What failed**: `decoder_answer` read the answer's head as a struct,
  which the change made an enum. Its seed `report` still held version 1
  of the messages, so it no longer reached the permit.
- **Cause**: `fuzz/` is a workspace of its own, which no check of the
  root workspace builds.
- **Bug**: none.
- **Follow-up**: the target reads both answers and holds that neither
  stands in for the other, with a seed for a font.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the sanctioned sites with the font cleaner, slip

- **Check**: `inventory::every_lint_exception_is_a_sanctioned_site`, in
  `check.yml` on the pushed branch.
- **Change under test**: the cleaner of a theme's font files (D1005).
- **What failed**: `kyubi_decoder::clean_font` and the tests of
  `kyubi-fonts` call a refused function and were not on the list.
- **Cause**: the sites were added without the list, and the tests run
  before the push did not hold the inventory.
- **Bug**: none.
- **Follow-up**: both are listed, and docs/implementation/rust.md names
  the cleaner. The test now runs beside the small checks.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the list of permitted system calls with the themes' folder, slip

- **Check**: `inventory::every_lint_exception_is_a_sanctioned_site`, run
  in a cloud container before landing.
- **Change under test**: the first step of themes (D880 to D885).
- **What failed**: the command that shows the folder of the user's
  themes calls `App::open_with_system` under an `#[expect]`, which was
  in `rust.md` and not in the test's list.
- **Cause**: the list was not known to the author. The call opens a
  local folder that Kyubi made and no address, so it cannot leave Tor.
- **Bug**: none.
- **Follow-up**: the site is listed, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the accessibility contract and the list of actions with the theme editor, slip

- **Check**: the accessibility contract in the editor's view tests, and
  `every_kyubi_action_is_documented_buildable_and_reachable`.
- **Change under test**: the theme editor (D889).
- **What failed**: while its field had the keys, nothing said which
  value is being typed. The second slider of a colour could not be
  reached by key with the `standard` preset, which takes no bare
  letters, and two actions of the mouse named no keys that do the same.
- **Cause**: slips. The view is new and had not landed.
- **Bug**: none.
- **Follow-up**: the field names its value and a live region says it,
  `shift-down` and `shift-up` go through the sliders, and the two
  actions are listed, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, all tests beside each other in a small container, environment

- **Check**: the tests of `kyubi-matrix` and `kyubi-ui`, both at once,
  in a cloud container of four cores and 16 GB.
- **Change under test**: what the review of D283 found, before landing.
- **What failed**: 1 of the 746 tests against the mock server,
  `what_a_sync_answer_left_out_is_reported_before_the_newest`, which
  heard nothing in the time it waits. The system killed the interface's
  tests for lack of memory.
- **Cause**: the tests of `every_entry_does`, which open a window for
  each entry of the palette, hold more than 12 GB together, and the
  machine stood still for a while. The test passed 15 times of 15 on its
  own, and so did all of the interface's when those ran apart.
- **Bug**: none.
- **Follow-up**: none. GitHub's machines run each crate's tests on their
  own.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the test of the check's plan does not know a new dependency, wrong check

- **Check**: `check-plan-test.py`, in a landing's run of the proofs.
- **Change under test**: the decoding process (D850), with eleven other
  features. None of them is the cause.
- **What failed**: the test expected that a change of `kyubi-platform`
  runs both clippies alone. It now runs `kyubi-media`'s proofs too.
- **Cause**: `kyubi-media` starts its processes through
  `kyubi-platform`. The plan reads that from cargo and was right. The
  scripts' tests were not run before the landing was asked for.
- **Bug**: none.
- **Follow-up**: the test expects it, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, two lists do not know the decoding process, wrong check

- **Check**: `inventory::every_place_that_writes_a_file_is_listed`, on
  the tree that holds both this and the permits for received files
  (D638).
- **Change under test**: decoding received pictures in a process of
  their own (D850).
- **What failed**: `kyubi-platform`'s `confined.rs` holds a call that
  makes a file and was not listed.
- **Cause**: that is the confined process's attempt, which must fail.
  The list and the attempt came from two branches. Clippy found the same
  of `media_on_disk.rs`, which reads a picture back with a call that is
  only allowed where it is listed.
- **Bug**: none.
- **Follow-up**: both are listed with their reason.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `log_events::every_event_call_site_is_as_declared`, slip

- **Check**: `kyubi-matrix`'s test that every event is emitted as it is
  declared, in a cloud container, on this work merged with the change
  that made the test (D770) and was landing beside it.
- **What failed**: the three events of `kyubi-decoder`'s client were "a
  tracing event without a declared name": the test knows the lists of
  `kyubi-matrix` and `kyubi-net` alone.
- **Cause**: two changes met. Neither fails without the other, and their
  texts merge.
- **Bug**: none.
- **Follow-up**: `kyubi-matrix`'s list has the three events too, and a
  test holds them to the crate's own. The end-to-end test of a sent
  picture had counted on `decoder.started` not being in a session's log,
  where that same change now puts it (seen on CI the same day). It looks
  for the two events of a failure alone.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `a_key_that_comes_later_shows_the_text` once found no text, unknown

- **Check**: `kyubi-matrix`'s `it` tests, all in one process of four
  threads, in a cloud container that compiled other code meanwhile.
- **Change under test**: the times of arrival (D709), whose task reads
  the store at each answer of the server; it touches no quote.
- **What failed**: the quote over the reply still said that the message
  cannot be decrypted, after the key had come.
- **Cause**: not found. It passed in the 35 runs after it. The test
  takes 750 ms without an event for the end of the work, which a busy
  machine can exceed.
- **Bug**: none known.
- **Follow-up**: `TODO.md`, "Two account tests that fail on a busy
  machine".
- **Model**: the test's: not looked up.

### 2026-12-25, clippy on the times of arrival and the colours in tooltips, slip

- **Check**: `cargo clippy`, before the change's landing.
- **Change under test**: D706 to D709.
- **What failed**: a nested `if`, a length compared with zero,
  `is_empty` in an `assert!`, `is_err` in an `assert!`, a needless
  conversion.
- **Cause**: lints not kept in mind. The two in `kyubi-core` stood in
  proved code, which was proved again after the change of form.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `a_failed_invitation_keeps_its_reason` finds an invitation sent, unknown

- **Check**: `kyubi-matrix`'s `it` tests, in a cloud container that ran
  other tests meanwhile.
- **Change under test**: the times of arrival (D709), which send
  nothing. With twelve copies at a time the test fails as often without
  the change (4 of 150 runs) as with it (3 of 150).
- **What failed**: "the invitation fails: Ok(())", where the homeserver
  was to refuse it.
- **Cause**: not found. The mock refuses the first, fourth and seventh
  request for an invitation, so one request more or fewer than expected
  moves every refusal after it.
- **Bug**: none known.
- **Follow-up**: `TODO.md`, "Two account tests that fail on a busy
  machine".
- **Model**: the test's: not looked up.

### 2026-12-25, `a_room_from_the_last_run_is_answered_for_as_it_is_now` after a merge, wrong check

- **Check**: `kyubi-matrix`'s tests on the merge of the rooms that open
  at the unread mark (D520) with those that open without asking the
  homeserver (B472), before a landing.
- **Change under test**: the merge, whose text had no conflict there.
- **What failed**: "the answers are about the night too: Elapsed", each
  time.
- **Cause**: the test's room came without its state, so the SDK does not
  know whether it is encrypted. Since B472 such a room waits for the
  fetch command, which this test did not send.
- **Bug**: none. A panel asks where its receipt stands once it has rows,
  so it asks nothing of a room that waits.
- **Follow-up**: the room of the last run has its encryption known, as
  one that came through the room list has.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, a planted text never shown on Windows, cause unknown

- **Check**: `kyubi-automation`'s
  `planted_tests::no_reply_carries_planted_text_without_its_permit`, in
  the job `test (windows-2025)` of a landing that held six features.
- **Change under test**: rooms that open at the first unread message
  (D520), long messages as files (D670), and four others.
- **What failed**: "DRAFT was never seen in clear" and "MODULE was never
  seen in clear", after 75 s where the test takes 17 to 37 s there. The
  module's action and the composer never answered in the room; the texts
  of its messages were seen.
- **Cause**: not found. The next landing held D520 without D670, and the
  test passed on Windows, as it had with D520 the day before. In a Linux
  container it passed 32 of 32 times with both, also with 22 runs at
  once, which took 180 s each: a slow machine alone does not explain it.
- **Bug**: none known.
- **Follow-up**: if it fails again, have the test say what
  `planted_tests::Tell` was answered with, and whether the room had its
  settings.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `mark_read::the_setting_makes_the_receipts_public`, flake

- **Check**: all of `kyubi-matrix`'s `it` tests on a merge of several
  waiting changes, in the cloud container.
- **Change under test**: none that reaches it.
- **What failed**: the test used a whole core without end, once in the
  whole suite and in 2 of 61 runs by itself.
- **Cause**: `wiremock` 0.6.5 waiting for a lock in a poll that has used
  tokio's budget up (2026-12-22, above). The stack shows a `MockGuard`
  being dropped in the test's own poll; the test makes four servers, one
  after the other.
- **Bug**: none in kyubi.
- **Follow-up**: the test runs unconstrained, as those of pins do. The
  rest is in `TODO.md`, "Mock servers dropped in a fresh poll".
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `a_random_media_setting_is_read_as_the_specification_says`, flake

- **Check**: `test (ubuntu-26.04)` of a shared landing, and
  `kyubi-matrix`'s unit tests in the cloud container.
- **Change under test**: none that reaches it.
- **What failed**: the test ran into the limit of 20 minutes. Alone, it
  hung in 2 of 100 runs.
- **Cause**: that of the entry above, by the same signs: the test syncs
  50 clients with one mock server in one poll, and drops a `MockGuard`
  after each. Only the server itself was dropped on another thread.
- **Bug**: none in kyubi.
- **Follow-up**: the test runs unconstrained: 300 runs, none hung.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `polls`, `threads` and `notify` tests that never end, flake

- **Check**: all of `kyubi-matrix`'s `it` tests in one process, on a
  merge of several waiting changes, in the cloud container.
- **Change under test**: none that reaches them.
- **What failed**: `sync_adds_responses_and_redactions_drop_them` used a
  core without end once. With three such processes at once
  `a_threads_receipt_follows_the_rooms_setting` did in 6 of 6 runs, and
  `a_message_that_came_encrypted_counts_as_one_in_every_room` in 2 of
  120 runs with eight at a time.
- **Cause**: that of the two entries above. The mock of one sync, which
  matrix-sdk's `sync_room` drops, waits for a lock with `block_on` in a
  poll that has used tokio's budget up.
- **Bug**: none in kyubi.
- **Follow-up**: a wiremock of kyubi's own for the tests, which waits
  without a budget (D337). The item in `TODO.md` is done.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `just deny` on the patched mock server, slip

- **Check**: `just deny` in CI's `clippy` job of a shared landing, job
  of run 51945309336.
- **Change under test**: `crates/wiremock`, the copy of D337.
- **What failed**: `replaced-in-std` for `once_cell` 1.21.4, which the
  copy's manifest named as upstream's does.
- **Cause**: `deny.toml` holds the crates of the workspace to std's own
  types, and a vendored crate is one of them. The cloud container has no
  `cargo-deny`, so it was not run before the landing was asked for.
- **Bug**: none.
- **Follow-up**: the copy uses `std::sync::LazyLock`.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, documentation tests of the patched mock server, slip

- **Check**: `cargo test --doc --workspace`, the end of `just test`, in
  `test (ubuntu-26.04)` of a shared landing, job 160610968146.
- **Change under test**: `crates/wiremock`, the copy of D337.
- **What failed**: 51 of the 54 examples in upstream's documentation,
  which use `async_std`, a crate the copy's manifest leaves out.
- **Cause**: the manifest says `doctest = false`, which an explicit
  `--doc` ignores. The tests were run by program before the landing was
  asked for, not by the recipe, so its last lines never ran.
- **Bug**: none.
- **Follow-up**: `just test` leaves the copy out of the documentation
  tests.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, `check.yml` on the taskbar's badge, slip

- **Check**: the `lint` and `clippy` jobs of `check.yml` (runs
  51395424304 and 51398832831), and `kyubi-settings`'s tests in a cloud
  container.
- **Change under test**: the taskbar icon's badge and flash (D830 to
  D832) and the proof of component 152.
- **What failed**: `verusfmt`'s layout of `taskbar.rs`; a paragraph of
  `verification.md` that was not wrapped again; three links in
  `taskbar.rs`'s documentation to private items (`cargo doc`, in the
  container); a view test that still read `Workspace::title`, which the
  stage has now; two closures that clippy calls redundant; and
  `registry::documented_scopes_and_merge_kinds`, whose list of the
  settings of application scope lacked the three new ones.
- **Cause**: `verusfmt` is not in the container, and the branch was
  pushed before the local test build had ended.
- **Bug**: none.
- **Follow-up**: fixed in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `no_keys_mean_two_things_on_a_message` after a merge, slip

- **Check**: all tests on the merge of the notice about changed
  identities (D870) with the jumps over the messages (D521), before a
  landing.
- **Change under test**: the merge, whose text had no conflict there.
- **What failed**: `g o` took note of a changed identity and went to the
  message that a reply answers. Two tests of the notice failed with it.
- **Cause**: two features took the same free key on their own branches.
- **Bug**: none on master; the check is there for this.
- **Follow-up**: taking note is `g y` now. Verifying became `g shift-v`
  when `g v` went the same way with who read a message.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, a link knows its message on one branch and its topic on the other, slip

- **Check**: the build of `kyubi-ui`, on this branch merged with the
  commits about to land before it, in a cloud container.
- **Change under test**: a topic's link acts as a message's (D950).
- **What failed**: `act_on_link`, taken out of `open_link` here, named
  `action`, which the way back to a link (D521) had added to the same
  lines on its branch.
- **Cause**: two branches changed one function. The merge of the text
  had no conflict.
- **Bug**: none, nothing had landed.
- **Follow-up**: `act_on_link` takes the message the link is in, if it
  is in one, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the second lockfile in a landing, slip

- **Check**: `clippy (ubuntu-26.04)` of a landing run.
- **Change under test**: the system's accent colour (D1001).
- **What failed**: "cannot update the lock file tor/Cargo.lock because
  --locked was passed".
- **Cause**: `kyubi-platform` took a feature of `objc2-app-kit` for
  macOS, which adds a crate to that one's dependencies. The `tor/`
  workspace uses `kyubi-platform` too and has a lockfile of its own. So
  has `fuzz/`, which lacked the `roxmltree` of `kyubi-settings`; another
  session saw that before a run did.
- **Bug**: none.
- **Follow-up**: fixed in this entry's commit. `cargo metadata --locked`
  beside every `Cargo.lock` takes seconds and shows it before a landing.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the random walk on the theme editor's frame, slip

- **Check**: `walk_tests::the_workspace_holds_under_a_random_walk` in a
  cloud container, on the branch merged with master.
- **Change under test**: the theme editor (D889).
- **What failed**: "border(s) painted over a fill that overhangs their
  element", after a move of the pointer and `theme_editor::PointAt`.
- **Cause**: the check takes a border around a thing for that thing's
  own, which GPUI paints after what the thing holds. The frame lies over
  a thing of the same bounds, also over the whole window, where
  `paint::overlay_mark` does not help. The name on the frame can be
  wider than it, and at the window's right edge it was cut off.
- **Bug**: the name that is cut off, in this entry's own change before
  it landed.
- **Follow-up**: the frame is four bars, the name carries the mark and
  stands in the corner nearer the middle of the window, and the
  pointing's own test asks for the paint order.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the tests of the list of devices, stale test

- **Check**: the tests of `kyubi-matrix`, in a cloud container.
- **Change under test**: a device's blank name is told from none in the
  list (D545), before landing.
- **What failed**: 1 of 759 beside the one that needs IPv6:
  `a_changed_connection_takes_the_place_of_the_old_one` expects a name
  of one space to be listed as none.
- **Cause**: the test held the old rule. The change ran only the tests
  of the window at first.
- **Bug**: none.
- **Follow-up**: the test expects the new rule, in this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, clippy on the proof of a device name's removal, lint

- **Check**: `cargo clippy -p kyubi-core`, in a cloud container.
- **Change under test**: the bodies and proofs of DN-18 to DN-21.
- **What failed**: five warnings: three on the first bodies, and two
  arguments taken by value that are not used up.
- **Cause**: Verus accepts what clippy does not. The arguments are taken
  by value on purpose, so that no answer is given twice.
- **Bug**: none.
- **Follow-up**: three mended, two expected with the reason, before the
  proof was committed (the verification ledger has them too).
- **Model**: `claude-opus-5-5`, in Claude Code.

### 2026-12-26, `an_unused_account_pauses_by_itself` missed the last second, wrong check

- **Check**: `kyubi-ui`'s unit tests with 50 rounds each, in the landing
  of 1a3ded14, on Windows.
- **Change under test**: four features, none of which touches pausing.
- **What failed**: "nobody asks what waits", in the round with seed 28.
- **Cause**: an unused account pauses after its limit and a random time
  of up to a quarter of it on top (CW-6), here at most two minutes. The
  test let those two minutes pass a second at a time and looked before
  each second, so not after the last one. The random time is the
  operating system's and not the seed's, so the seed does not repeat it.
  One round in 120 falls into that second, which stops about every
  second landing: each runs 100 rounds.
- **Bug**: none.
- **Follow-up**: the test looks after the last second too. 1,200 rounds
  pass, where three tries before had failed within 200.

### 2026-12-26, the keys of the links' card are taken on master, slip

- **Check**: `kyubi-ui`'s
  `keymap::tests::each_presets_defaults_pass_the_startup_check` and
  `no_keys_mean_two_things_on_a_message`, in the cloud container, before
  the landing.
- **Change under test**: the tooltips of links (D713), moved onto a
  `master` with D521.
- **What failed**: `g o` was bound to `timeline::ShowLinks` and to
  `timeline::GoToReplied`.
- **Cause**: both were chosen at the same time, in two branches. The
  texts did not conflict.
- **Bug**: none.
- **Follow-up**: `timeline::ShowLinks` has `g k`.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, an icon of a link's tooltip has no colour, bug

- **Check**: `kyubi-ui`'s `a11y::tests::every_icon_has_a_colour`, which
  another waiting feature adds, in the cloud container, on both
  together.
- **Change under test**: the tooltips of links (D713).
- **What failed**: the icon beside the account whose keys decrypted a
  linked message.
- **Cause**: the colour was set on what holds the icon, which GPUI does
  not pass on.
- **Bug**: B1136.
- **Follow-up**: the icon has its colour.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, clippy on the frozen spec of an invite between own accounts, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets --locked` with
  warnings denied, in a cloud container, while the bodies were written.
- **Change under test**: the spec frozen in `a64e0c82` (KV-23 to KV-25).
- **What failed**: `unnameable_types` on `ReachModel`, the public ghost
  type of `ReachQuestion`'s view, which its private module's parent did
  not export.
- **Cause**: the spec was checked with Verus and `cargo check`, and not
  with clippy, before it was frozen.
- **Bug**: none.
- **Follow-up**: `key_verification.rs` exports it with the module's
  other types, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, the inventory of what writes files and sends, slip

- **Check**: `cargo test -p kyubi-e2e --test it inventory`, in a cloud
  container, on the changes of one branch together.
- **Change under test**: the move of the data directory (D792) and the
  question between own accounts (D821).
- **What failed**: `every_place_that_writes_a_file_is_listed`, which did
  not know `data_move.rs`, and `inventory_rows_name_code_that_exists`,
  as row 47 named `links::start_chat`, which the change had taken out.
- **Cause**: each change ran the tests of its own crates and not this
  one.
- **Bug**: none.
- **Follow-up**: `data_move.rs` is listed, and `start_chat` is a
  function again, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `an_answer_the_sync_does_not_tell_is_asked_for` ran out of time, bug in the change

- **Check**: that end-to-end test in `kyubi-e2e`, against the test
  homeserver in a cloud container, 5 of 13 runs of the four tests of
  `knocking::` side by side. Alone it passed.
- **Change under test**: asking to join (D740 to D742), before it
  landed.
- **What failed**: no answer within 90 s.
- **Cause**: the homeserver is asked twice, 45 s apart. A look at all
  requests, once the room list is complete, fell between the two and
  counted the 45 s from there.
- **Bug**: with B759, as one of its kind.
- **Follow-up**: this entry's commit, with a test that needs no clock.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, a test of the system bus waits for ever, wrong check

- **Check**: `kyubi`'s unit tests, in a cloud container, on this change
  merged with those that waited to land beside it.
- **Change under test**: the reports of sleep and the network on Linux
  (D795).
- **What failed**: `without_either_service_nothing_is_reported` did not
  end, in about one of 25 runs.
- **Cause**: the test's made-up bus had no service, and `zbus` starts to
  answer at an end of a socket only once it has one. The first question
  could come before that and was lost, and the test's connection had no
  limit on how long it waits, as the program's has.
- **Bug**: none.
- **Follow-up**: the made-up bus always has a service and the test's
  connection the program's limit. 200 runs passed.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, two tests of `quotes::` on a slow Windows machine, wrong check

- **Check**: `quotes::an_ignored_sender_is_not_shown` and
  `quotes::the_homeserver_is_asked_once_when_the_turn_comes` in
  `kyubi-matrix`, unit, the job `test (windows-2025)` of CI run
  51849835549.
- **Change under test**: a landing run of several features (75d433f6).
  None of them changed the quotes. One opens a room without asking the
  homeserver, which leaves the row more to come after the opening.
- **What failed**: "the row is listed".
- **Cause**: the tests took the actor as done once it said nothing for
  750 ms, and looked at the rows then. On that machine they took 11 and
  17 seconds, and the rows came later. With 2 ms in place of the 750, 9
  of the 17 tests failed on the development machine, these two in the
  same line. They now wait for the rows and for what a quote shows, and
  pass 12 times out of 12 with 2 ms and three runs at once.
- **Bug**: none.
- **Follow-up**: this entry's commit. That run showed another mistake:
  the tests' account applied a batch with a reset to an empty list,
  though changes to the rows before may stand ahead of it.
- **Model**: Claude Opus 5.6, Claude Code.

### 2026-12-25, `texts::loads_end_with_the_account_and_with_their_asker`, wrong check

- **Check**: that test in `kyubi-matrix`, unit, in a full run on a
  developer's machine; 24 runs of it alone passed.
- **Change under test**: none that it reaches.
- **What failed**: that one load is under way.
- **Cause**: the load asks a homeserver that answers at once, so on a
  busy machine it was over before the test looked. The answer is now
  held back for longer than the test may take, and the test looks once
  the homeserver was asked.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6, Claude Code.

### 2026-12-26, Verus rlimit on `lemma_cut_chars` beside the inbox, flaky check

- **Check**: the `verify` job of a landing's run, `kyubi-core`'s
  `attachment::saved`.
- **Change under test**: the inbox by single messages (D433 to D437) and
  long messages as files (D670) together. Neither changes the module.
- **What failed**: "function body check: resource limit (rlimit)
  exceeded" in `lemma_cut_chars`. With that lemma in a solver of its
  own, `lemma_at38_a_cut_keeps_the_extension` failed in the same way. It
  failed each time on the two changes together, in a cloud container
  too.
- **Cause**: both proofs stand near the default limit, and what the
  solver has seen before them changes with the crate's other modules.
- **Bug**: none.
- **Follow-up**: `#[verifier::spinoff_prover]` on both. The limit and
  every contract stay as they were.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `names_and_fields_have_the_required_form` found a type that is none

- **Check**: `kyubi-matrix`'s tests of its declared log events, in a
  cloud container.
- **Change under test**: `/myroomnick` and `/myroomavatar` (D469), which
  log `account.own_member_changed`.
- **What failed**: "accounts has a JSON type": the field was declared as
  `bool`.
- **Cause**: the declaration names JSON types, where it is `boolean`.
- **Bug**: none that landed.
- **Follow-up**: declared as `boolean`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, rustdoc of `upload_own`, slip

- **Check**: `cargo doc` with warnings denied, in a cloud container.
- **Change under test**: `/myroomavatar` (D469).
- **What failed**: the public text of `attachments` linked a function
  that only the crate sees.
- **Cause**: a link where a name was enough.
- **Bug**: none.
- **Follow-up**: it is named without a link.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, view tests of the older commands after D466, wrong checks

- **Check**: `kyubi-ui`'s view tests of the slash commands.
- **Change under test**: `--yes` answers for patterns and spaces too,
  and `/lenny` and its like are off by default.
- **What failed**: nothing by surprise in the program: the tests' fake
  account still asked for a pattern in spite of `--yes`, `/ta` matched
  the new `/myroomavatar`, and `/pr` matched an alias `/profile` that
  `/whois` had for an hour.
- **Cause**: the tests held the rule from before, and prefixes that were
  unique by chance.
- **Bug**: none. The alias went, since a profile is a set of accounts in
  Kyubi.
- **Follow-up**: the tests follow the rule and type longer prefixes.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `outage::a_recovered_account_starts_its_delays_over` on Linux, wrong check

- **Check**: the end-to-end test
  `kyubi-e2e::it outage::a_recovered_account_starts_its_delays_over`,
  mock tier, `test (ubuntu-26.04)` of a shared landing, job
  160595633432: 1 of 4078 failed.
- **Change under test**: twelve features, none of which reaches it.
- **What failed**: "back after 1.725493837s, as from a count that did
  not start over"; the test allowed 1.2 s. The entries of 2026-12-20 and
  2026-12-21 have the same.
- **Cause**: the test's. It took a time for a count. matrix-sdk tries a
  sliding-sync request three times, 0.5 s and 1 s apart, before the
  service reports a failure, so one try that meets the cut costs more
  than the limit though the delay before it was the shortest. Shown in
  the log of a local run: a delay of 89 ms, and the next report 1.5 s
  after the restart. That the CI runs failed this way is inferred from
  their times; they kept no log. The fixed wait for `Running`, which the
  older entries suspect, was not seen to be too short.
- **Bug**: none.
- **Follow-up**: the test reads the count of failures from
  `account.sync_restart_armed` and measures no time.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, fuzz target `attachment`, bug

- **Check**: the fuzzer `attachment`, the nightly `fuzz` run 51889575749
  (job 160427598818) on master at `3d0514c3a`.
- **Change under test**: master; the target, `image` 0.25.10 and
  `image-webp` 0.2.4 had been in it unchanged.
- **What failed**: "out-of-memory (malloc(3841982632))" on a synthetic
  WebP of 1,534 bytes, now the seed `exif-past-the-end.webp`, rebuilt
  from the run's log.
- **Cause**: the file's EXIF chunk claims 3.8 GB, and the decoder takes
  that much memory before it reads the chunk.
- **Bug**: B688.
- **Follow-up**: a WebP whose colour profile or EXIF block runs past the
  file's end is refused before the decoder is asked for them.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, Kani on `a_webp_of_20_bytes_holds_what_it_claims`, slip

- **Check**: the Kani harness of `kyubi-media`'s `parts`, run on demand
  (run 51920788515).
- **Change under test**: B688's repair, before it landed.
- **What failed**: "unwinding assertion loop 0" in `memcmp`.
- **Cause**: an unwind of 4 for a comparison of four bytes, which needs
  5, as the harness of 32 bytes had.
- **Bug**: none.
- **Follow-up**: the unwind is 5.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `jumps::back_and_forward_follow_the_rooms_looked_at`, wrong check

- **Check**: the property test of `kyubi-ui`'s `layout_props`, in a
  cloud container, on the merge of the inbox by single messages with
  what a landing was checking.
- **Change under test**: neither side touches the layout. The random
  steps met it by chance.
- **What failed**: "index out of bounds: the len is 0", in the test's
  own `check_jump`, after `Focus(19)`, `Move(56)`, `CloseOthers`,
  `Look(20)`, `Move(109)`, `Open(20)`, `Open(21)`, `Jump(true)`.
- **Cause**: the last panel of the centre goes to a dock and takes the
  focus with it. The layout puts an empty group in the centre, which
  nobody has looked at, so the test's list of groups by last focus did
  not hold it.
- **Bug**: none. The jump opens its room in that empty group, as D205
  has it.
- **Follow-up**: with no such group the test takes the centre's first.
  Its first repair counted all groups not looked at, and failed the next
  run: a preview that stands in one is not replaced (LT-35).
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `sections_are_reached_by_key_and_by_press`, wrong check

- **Check**: that test and `the_window_bars_button_opens_the_settings`,
  view tests of the settings editor, in a cloud container.
- **Change under test**: the choice of a browser for links merged with
  the theme system. Each passed them alone.
- **What failed**: "`.section.composer` is drawn".
- **Cause**: both changes add sections before "Composer", which left its
  entry below the end of the test's window. The list scrolls there.
- **Bug**: none.
- **Follow-up**: the tests press "Mouse", which stands near the top.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `a_wait_that_slept_ends_a_random_time_after_waking` drew no time, wrong check

- **Check**: `kyubi-ui`'s unit tests with 50 rounds each, in the landing
  of 39045410, on Windows.
- **Change under test**: six features, none of which touches profiles
  that never run together.
- **What failed**: the profile no longer waited right after the computer
  woke, in the round with seed 16.
- **Cause**: the time a profile waits after waking is drawn from 0 to
  5,000 milliseconds, and the test takes it for more than none. The draw
  is the operating system's, so the seed does not repeat it: one round
  in 5,001 fails, which stops about one landing in 50.
- **Bug**: none.
- **Follow-up**: the test gives the draw itself. With a draw of 0 it
  fails as CI did.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, a wait after sleep that draws no time, flaky check

- **Check**: `kyubi-ui`'s
  `stage_tests::apart::a_wait_that_slept_ends_a_random_time_after_waking`
  in a landing's run on Windows (51905110050).
- **Change under test**: six features, none of which touches the wait.
- **What failed**: right after the computer wakes, the profile no longer
  waited.
- **Cause**: the wait is drawn from 0 to 5,000 ms, each as likely as the
  others, and 0 ms is over at once. So one round in 5,001 fails, and a
  landing runs 150. With the draw fixed at 0,
  `pausing_tests::after_a_sleep_an_account_waits_a_time_of_its_own`
  failed too.
- **Bug**: none. A wait of nothing was one draw of many.
- **Follow-up**: a draw of 0 waits 1 ms, so that nothing happens in the
  moment of waking. Both tests pass with the shortest wait.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the inventory and the pinned list on the reasons in the log, slip

- **Check**: clippy and rustdoc over the workspace, `kyubi-matrix`'s
  `log_events::declared_events_match_the_pinned_list` and `kyubi-e2e`'s
  `inventory::constructors_appear_only_at_sanctioned_sites`, in the
  cloud container, before the landing.
- **Change under test**: the reasons a failure is logged with (D771).
- **What failed**: links from public docs to private items, a type too
  long for clippy, three new fields the pinned list did not have, and a
  test that built its client with the SDK's `MockClientBuilder`, whose
  name holds the constructor the inventory looks for.
- **Cause**: only the tests of the changed modules ran while the
  findings of the review were dealt with.
- **Bug**: none.
- **Follow-up**: the test takes its client from the SDK's
  `logged_in_client`; the list and the docs are right. All four pass.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, clippy on a landing run with the harmless warnings, slip

- **Check**: clippy and the test build of `kyubi` (E0061), seen by the
  threads that built on the run 752894a7 (CI run 52010430348) before its
  own jobs had started.
- **Change under test**: "Keep a library's warning that reports nothing
  wrong out of the warnings" (D772), which gives `RingLayer::new` two
  more arguments.
- **What failed**: `the_file_watchers_records_are_not_kept` calls it
  with the two it took before.
- **Cause**: that test came to master with the settings files (435bfbfa)
  after the request was filed. Git merged the two without a conflict,
  and a request that waits is not compiled with what lands before it.
- **Bug**: none.
- **Follow-up**: the test passes all four, in the commit that changes
  the layer.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `readers::a_second_message_leaves_the_readers_of_the_first`, not reproduced

- **Check**: the integration tests of `kyubi-matrix`, all 987 of them
  beside the tests of six other crates, in a cloud container of four
  cores.
- **Change under test**: the merge of the log's details (D771) with the
  landing run `5cbb6748b`.
- **What failed**: the test waited in vain for a reaction to count its
  sender among the readers of the first message.
- **Cause**: not found. It passed alone and with the other eleven of its
  file right after. The change adds fields to log events and doesn't
  touch readers.
- **Bug**: none known.
- **Follow-up**: none; a second failure would be worth a run of the test
  under load.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `log_events` on the details joined with a landing run, slip

- **Check**: `declared_events_match_the_pinned_list` and
  `every_event_call_site_is_as_declared`, before the landing was asked
  for.
- **Change under test**: the log's details (D771) merged with the run
  `5cbb6748b`, which brought `account.arrivals.not_kept`.
- **What failed**: the pinned list held three events twice, and the new
  event's calls had the field `why` where its declaration said
  `written`.
- **Cause**: the conflict in the list was settled by keeping both sides,
  and the calls were changed without the declaration.
- **Bug**: none.
- **Follow-up**: the declaration and the list, in the same landing.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-25, the packages of the first landing, bug

- **Check**: `packages.yml` run 51817210443, on master.
- **Change under test**: the packages (D800), after their landing.
- **What failed**: the fetch of the version tags, without a message.
- **Cause**: `git fetch --depth 1` with a pattern that matches nothing
  fails, and without `--depth` it does not. The line was written after
  the workflow's last trial and not tried again.
- **Bug**: B815.
- **Follow-up**: the fetch waits for a tag to exist; the whole workflow
  was run again on the programs of master before this landed.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy on the check of older pictures, slip

- **Check**: clippy over the workspace with warnings denied, in the
  cloud container.
- **Change under test**: the check the user starts (D584) and the fixes
  its review asked for (B900 to B904).
- **What failed**: two match arms with one body, `assert!` on an empty
  list, text formatted onto a string, and a reply's type written out.
- **Cause**: clippy ran only once the tests had passed.
- **Bug**: none.
- **Follow-up**: all written as clippy asks; it passes.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-25, the inventory names a function the change took away, slip

- **Check**: `kyubi-e2e`'s
  `inventory::inventory_rows_name_code_that_exists`, in the cloud
  container, before the landing.
- **Change under test**: the check of older pictures (D584).
- **What failed**: row 3 of the egress inventory still named
  `file_facts::check`, which had become `file_facts::download`.
- **Cause**: the function was renamed without a look at the inventory.
- **Bug**: none.
- **Follow-up**: the function has its old name back.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-25, two tests press keys that only the Vim presets have, slip

- **Check**: `kyubi-ui`'s unit tests, in the cloud container, before the
  landing.
- **Change under test**: the check of older pictures (D584), moved onto
  a `master` with D560.
- **What failed**: `older_photos_are_checked_on_request` and
  `a_file_found_further_back_is_gone_to`: `space n p` did nothing.
- **Cause**: `space` leads to commands only where Vim's keys are on now.
- **Bug**: none; everybody else has the command palette.
- **Follow-up**: the tests run the actions. The keymap's own tests hold
  that the keys are bound.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, a public item's documentation links to a private one, slip

- **Check**: `cargo doc` with warnings denied, run by hand before asking
  for a landing.
- **Change under test**: the presets of the keymap (D565, D566).
- **What failed**: `kyubi-ui`, twice: the head of `keymap.rs` linked to
  `Rows`, and `keymap::user::install` to `rebind`.
- **Cause**: a link from public documentation to an item the crate keeps
  to itself. Clippy does not look at links.
- **Bug**: none.
- **Follow-up**: both names are in code font without a link.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, a test takes a count for an answer under load, wrong test

- **Check**: `kyubi-matrix`'s tests, run whole in another thread, on a
  merge with its change; the landing had begun.
- **Change under test**: the check of older pictures (D584).
- **What failed**:
  `after_a_stop_the_rooms_setting_decides_for_a_drawn_message`, once,
  and then 7 of 300 times with twelve running at once.
- **Cause**: the counts of the older pictures come over the same channel
  as the answers, and one more may come after the stop. The test's
  helper took whatever came next for the answer.
- **Bug**: none.
- **Follow-up**: the helper passes over the counts.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, a test of the older pictures hangs in the mock server, upstream

- **Check**: `kyubi-matrix`'s tests, run whole in another thread, on a
  merge with its change; it never landed so.
- **Change under test**: the check of older pictures (D584).
- **What failed**: `a_picture_deleted_in_one_room_counts_for_the_other`
  ran for 19 minutes with one core busy.
- **Cause**: wiremock 0.6.5 waits for a lock while a scoped mock is
  dropped, inside one poll. Once tokio's budget for that poll is used
  up, which takes many syncs in one test, the lock is never given.
- **Bug**: none in kyubi.
- **Follow-up**: `tests/file_facts.rs` syncs through one helper, which
  runs unconstrained, as `tests/pins.rs` does.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, a preset may not bind `ctrl-space`

- **Check**: `kyubi-ui`'s `conflict_tests`, which know the chords an
  operating system keeps, and `the_kyubi_preset_has_the_chords_of_d119`.
- **Change under test**: the keys that tick a row (D1010).
- **What failed**: the record gave `ctrl-space` to every preset, as file
  managers do. Windows and macOS switch input methods with it.
- **Cause**: the record was written without looking at the table of
  reserved chords.
- **Bug**: none; it never landed.
- **Follow-up**: the `standard` preset has `secondary-shift-x`, the
  others `x` and `space`. The second test took any binding of `space`
  for one of its sequences and now reads only those.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the reading model knew no way back from a change of the room, wrong check

- **Check**: `kyubi-ui`'s `random_runs_agree_with_the_model` in
  `reading_tests.rs`.
- **Change under test**: changes of the room in the timeline (D1030).
- **What failed**: "back" was offered where the model offered none,
  after a jump up from a screen whose lowest line was a change of the
  room.
- **Cause**: such a line is a place to jump from since that change
  (RR-9), and the test's model still took messages alone.
- **Bug**: none.
- **Follow-up**: the model takes a change too.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, clippy on changes of the room, slip

- **Check**: clippy over the workspace with all targets, before the
  landing.
- **Change under test**: changes of the room in the timeline (D1030).
- **What failed**: nine findings in `kyubi-matrix` and `kyubi-ui`: an
  argument taken by value, text formatted and then appended, a type to
  name, two emptiness checks in tests, and the like.
- **Cause**: clippy ran only once the tests had passed.
- **Bug**: none.
- **Follow-up**: all written as clippy asks; it passes.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, two new view tests of deleted messages, wrong check

- **Check**: `a_message_deleted_on_screen_keeps_its_place` and
  `a_deleted_root_still_leads_to_its_thread` in `kyubi-ui`, on their
  first run.
- **Change under test**: the lines of deleted messages (D1033).
- **What failed**: the first looked for the deleted message among the
  last rows, where a message stood; the second found no button to the
  thread, since the threads module was off in it, and then no thread,
  since its account answers nothing.
- **Cause**: the tests' own set-up.
- **Bug**: none.
- **Follow-up**: both set up what they need; both pass.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, a room's answer in an older view test, wrong check

- **Check**: `a_room_s_answers_count_while_a_panel_shows_it` in
  `kyubi-ui`.
- **Change under test**: the workspace stops when a room's answer holds
  a setting that no watch asks for (B1186).
- **What failed**: the test handed over a switch of its test module,
  which has none, so no watch asks for it.
- **Cause**: the test's answer was one that no actor gives.
- **Bug**: none; the same rule over the deleted messages' setting is
  B1186.
- **Follow-up**: the test hands over no value and passes. All other view
  tests hold to the rule.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, clippy on deleted messages, slip

- **Check**: clippy over the workspace with all targets, before the
  landing.
- **Change under test**: the lines of deleted messages (D1033).
- **What failed**: two findings in `kyubi-ui`: a `match` with one case
  that does something, and a test's argument taken by value.
- **Cause**: clippy ran only once the tests had passed.
- **Bug**: none.
- **Follow-up**: both written as clippy asks.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the packer refuses the landed Windows program, wrong check

- **Check**: `packages.yml`, run 51945860002, the step that makes the
  packages.
- **Change under test**: master at b850fcfc3, after some thirty other
  features had landed.
- **What failed**: `kyubi.exe` needs `wtsapi32.dll` and `wer.dll`, which
  the packer's list lacked, and `shlwapi.dll` from run 51980259559 on.
- **Cause**: D632 and D636 call two more parts of Windows. The check ran
  only after a landing, where nobody waits for it.
- **Bug**: B816.
- **Follow-up**: the check is a script of its own, and each landing runs
  it on Windows.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the palette does not offer the poll button's action, slip

- **Check**: `kyubi-ui`'s
  `palette_tests::an_action_is_offered_wherever_a_key_runs_it`, unit, in
  the first whole run of the crate's tests in a cloud container.
- **Change under test**: the poll dialog and the composer's button for
  it (D1050).
- **What failed**: `composer::TogglePoll` is bound in the dialog's
  fields, and the palette offered it in the composer alone.
- **Cause**: the key was bound in the dialog as well after the palette's
  entry was written.
- **Bug**: none; it never landed.
- **Follow-up**: this entry's commit: the entry holds in the fields too.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, two findings on the poll dialog joined with master, the change

- **Check**: `cargo clippy --workspace --all-targets --all-features`,
  and `nothing_moves_as_a_name_is_typed_or_a_save_asks` in the whole
  suite of `kyubi-ui`, in a cloud container, before landing.
- **Change under test**: what using the poll dialog in the running app
  led to (D1050).
- **What failed**: two lints on the dialog; and the *Manage* view moved
  by a line as a name was typed.
- **Cause**: `Scrolled::turn` had been made to show its child in the
  same frame too, for a test's sake, before the new height is known. The
  tests run until then were chosen by name and missed the *Manage*
  view's.
- **Bug**: none, since it had not landed.
- **Follow-up**: the scroll helper is as it was; the poll's test takes
  steps that need no second frame. The lints are settled.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, a test looks at fields that are not shown yet, wrong check

- **Check**: `kyubi-ui`'s view tests on Windows (CI run 51951392219) and
  in the cloud container, and clippy's `string_slice` there.
- **Change under test**: the tooltips of the log viewer's cells.
- **What failed**: `a_cells_whole_value_is_in_its_tooltip`: no line over
  the fields. Clippy: a test of `details_text` sliced a string.
- **Cause**: the view test selected a record without showing its fields
  (`log::ToggleDetail`); it had not been run since that part was added.
- **Bug**: none.
- **Follow-up**: the test shows the fields first, and the other one uses
  `get`; both fixed in the commit that adds them.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, a lint and two tests not kept in step, clippy and tests, wrong test

- **Check**: `check.yml`'s clippy, and the tests of `kyubi-matrix` and
  `kyubi-ui` on demand.
- **Change under test**: asking for a very large room's members (D972).
- **What failed**: `needless_pass_by_value` for a struct of four
  references; `declared_events_match_the_pinned_list`; and
  `the_members_known_are_listed_while_the_rest_loads`.
- **Cause**: the pinned list was edited by hand, with a space where the
  test writes a comma, and the view test still expected "partly" of an
  empty list, which the view calls "loading" since the review's fixes.
- **Bug**: none.
- **Follow-up**: the struct is `Copy`; the pinned list and the test say
  what is meant.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, public docs link to private constants, rustdoc

- **Check**: `check.yml`'s rustdoc, which runs only on CI and only once
  clippy passes, so the run before did not reach it.
- **Change under test**: asking for a very large room's members (D972).
- **What failed**: `rustdoc::private-intra-doc-links`, for `MANY` and
  `WHOLE` in the head of `account/members.rs`.
- **Cause**: the module's docs are public and the constants are not.
- **Bug**: none.
- **Follow-up**: the names stand without links.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `message_search_rules::a_place_is_wanted_by_every_word_about_it`, bug

- **Check**: property test of the core's rules in `kyubi-matrix`, in a
  cloud container.
- **Change under test**: the filters `account:` and `in:` (D892, MS-16),
  proved, before landing.
- **What failed**: for the query `in:` and a room without a name,
  `place_wanted` said no and the test yes.
- **Cause**: the specification of `place_wanted` took `in:` alone for a
  name that has to begin one of the room's, where D892 and MS-15 say
  that it narrows nothing. The body met the wrong specification, so the
  proof passed, and neither the author nor the audit saw it. While
  somebody typed `in:`, rooms without a name or an address would have
  dropped out of the results.
- **Bug**: none, since it had not landed.
- **Follow-up**: the specification, the body and a literal clause for
  such a word are mended and proved again before the freeze.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, clippy over the search of all accounts, the change

- **Check**: `cargo clippy --workspace --all-targets --all-features`, in
  a cloud container, before landing.
- **Change under test**: the search over all accounts and its filters
  (D892).
- **What failed**: `kyubi-ctl` did not compile: its text view of a
  search panel names every field of the snapshot, and the snapshot has
  three more. In `kyubi-core` ten lints on proved code: ranges, leap
  years and casts written as the specification writes them, and a
  closing `proof` block.
- **Cause**: until then only the crates being worked on were built.
- **Bug**: none, since it had not landed.
- **Follow-up**: the text view shows how far a search looks, how many
  accounts are left out and which accounts found a message. The lints
  are expected with their reasons, as in the core's other modules.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `every_action_is_offered_or_named_here`, the change

- **Check**: `kyubi-ui`'s palette and drift tests
  (`every_kyubi_action_is_documented_buildable_and_reachable` too), in a
  cloud container, before landing.
- **What failed**: `search::SetScope`, which the buttons over the search
  field press, had no key, no palette entry and no reason why (D892).
- **Cause**: only the search's own tests had run since it was added.
- **Bug**: none, since it had not landed.
- **Follow-up**: it is named with the action the keys have instead,
  `search::ToggleScope`.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `clippy::map_unwrap_or`, the change

- **Check**: clippy over the workspace, on the inbox's quiet bans (D439)
  after they were asked to land, in a cloud container.
- **What failed**: `AccountModel::room_name` had a `map` before an
  `unwrap_or_default`, which came with the merge of master.
- **Cause**: the run before that let warnings pass, and only its exit
  status was read. CI denies them.
- **Bug**: none, since it had not landed.
- **Follow-up**: the script that runs clippy there denies warnings too.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the marks at the end of the rows, the change

- **Check**:
  `view_tests::identity::the_marks_at_the_end_of_the_rows_line_up`, on
  the icons for a room's own notification level (D507), before landing.
- **What failed**: the muted room's bell was not found among the marks.
- **Cause**: the icon is a button now and has another name for tests,
  `level` instead of `muted`. Only the tests of quiet, of marks and of
  the navigator had run since.
- **Bug**: none. The icon stands in the bell's column.
- **Follow-up**: the test asks for the new name.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `readers::nobody_types_in_a_room_the_account_left`, flake

- **Check**: all tests of `kyubi-matrix` for a message that is on screen
  already (D508), in a cloud container of four cores.
- **What failed**: a step did not come within 30 seconds.
- **Cause**: taken to be the load, not shown: Verus ran beside the
  tests. Alone the test passed five times in five, in a second each.
- **Bug**: none found; the change touches neither readers nor typing.
- **Follow-up**: none. If it fails again without a load, it has a cause
  of its own.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, two inventory tests over the message index, the change

- **Check**: `inventory::every_place_that_writes_a_file_is_listed` and
  `inventory::received_bytes_are_written_under_a_permit`, on the message
  index (D890) merged with the features landed since, before landing.
- **What failed**: `message_index/table.rs` writes a file and was not
  listed, and `account.rs` no longer opens its stores by the SDK's
  `sqlite_store_with_config_and_cache_path`.
- **Cause**: both tests came to master (D637, D841) after the index was
  begun. The file is `messages.behind`, which holds one word at most.
  The stores are opened one by one, the store of received files with the
  account's key as before.
- **Bug**: none.
- **Follow-up**: the file is listed, and the test asks for the one place
  that opens the store of received files, and that nothing uses the
  SDK's shorter way.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `inventory_rows_name_code_that_exists`

- **Check**: `kyubi-e2e`'s inventory test, run by hand before asking for
  a landing.
- **Change under test**: reporting several messages at once (D1011).
- **What failed**: row 43 of the egress inventory named the new code as
  a module without its crate, which resolves to no file.
- **Cause**: the row was written as prose, and the table is read by a
  test.
- **Bug**: none; it never landed.
- **Follow-up**: the row names the function that sends.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, a reader is missing from `readers::who_has_read_everything_stands_at_the_last_message` again, not explained

- **Check**: `kyubi-matrix`'s integration tests, in a cloud container
  with four processors and the proofs running beside them.
- **Change under test**: selecting several things (D1010, D1011) laid on
  the landing it follows. It touches no read receipt.
- **What failed**: after the first reaction, Dan stood at no message for
  30 s, and Carol at the last one. In 16 more runs of the module, four
  at a time, `a_reader_stands_at_the_last_message_they_read` failed
  once; its message was not kept.
- **Cause**: not found. 25 later runs of the module, five at a time,
  pass.
- **Bug**: none known, but it is the second time within a day: a receipt
  may get lost under load.
- **Follow-up**: open. Whoever sees it next should keep the whole
  output.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, `a_registry_that_cannot_be_written_does_not_connect_anything` counted a late request, flake

- **Check**: `kyubi-matrix`'s integration tests (`pausing`), in a cloud
  container with the proofs running beside them.
- **Change under test**: selecting several things (D1010, D1011) laid on
  the landing it follows. Neither touches pausing.
- **What failed**: "nothing is sent": 11 requests had come where 10 had
  been counted.
- **Cause**: not found. Three runs of the test alone and 32 of the
  module, eight at a time, pass. Likely a request that was on its way
  when the account paused and reached the server after the first count.
- **Bug**: none known.
- **Follow-up**: none yet. If it fails again, the test should name the
  request that came late.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `u` already opens a message's sender

- **Check**: `kyubi-ui`'s `no_keys_mean_two_things_on_a_message`.
- **Change under test**: the keys that tick messages (D1011).
- **What failed**: `u` took the ticks off the messages, as it does in
  the member list, and opened the sender's profile.
- **Cause**: the key was taken over from the member list without a look
  at the keys of a message.
- **Bug**: none; it never landed.
- **Follow-up**: `escape` alone takes the ticks off messages.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `readers::who_has_read_everything_stands_at_the_last_message` and `tor_login::a_kept_account_is_there_while_it_waits_for_tor`, not explained

- **Check**: all integration tests of `kyubi-matrix` and `kyubi-e2e`, in
  a cloud container with four processors.
- **Change under test**: the hour's rest of a key the backup lacks
  (D773), joined with the master of that evening. It touches neither
  read receipts nor Tor, and neither test has a key pool with rows.
- **What failed**: each test once, in the first run after the join. The
  first waited 30 s for a reader at the last message, the second 30 s
  for the state "waiting for Tor".
- **Cause**: not found. Each passed three times alone, and once more
  with the other tests of its file or program.
- **Bug**: none known.
- **Follow-up**: none; an entry to find should either fail again.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, `an_action_is_offered_wherever_a_key_runs_it`, the change

- **Check**: `kyubi-ui`'s palette tests and clippy on `kyubi-core`, over
  the inbox's tab of requests to join (D1080), in a cloud container,
  before landing.
- **What failed**: the palette offered `notifications::LetIn`,
  `TurnDown` and `BanAsker` in the whole inbox by a predicate that does
  not cover the tab's own context, where their keys work. Clippy's
  `len_zero` fired once in `who_answers`.
- **Cause**: the entries copied those of the inbox's first tab.
- **Bug**: none, since it had not landed.
- **Follow-up**: the entries name the tab's context.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-25, `log_events::declared_events_match_the_pinned_list`, wrong check

- **Check**: `kyubi-matrix`'s integration tests, in a cloud container.
- **Change under test**: `account.file_saved` has a second field, `code`
  (D304).
- **What failed**: the pinned list separates an event's fields by a
  comma; the line edited by hand had a space.
- **Cause**: the snapshot was edited without running its test.
- **Bug**: none.
- **Follow-up**: the line is as the test writes it, in this entry's
  commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the random walk and the log's pause of a quarter second, wrong check

- **Check**: `the_workspace_holds_under_a_random_walk`, in a cloud
  container.
- **Change under test**: the bell on replies (D695). Its new action
  moves every number by which the walk picks an action, so the same seed
  took walks nobody had taken.
- **What failed**: "stale frame" after a warning, the action that opens
  the log, and an error: the last frame marked the row above the newest.
  Every run repeats it.
- **Cause**: D814 lets the log's news draw the window at most once in
  250 ms, so that a flood of errors costs little. The walk judged the
  frame inside that pause.
- **Bug**: none.
- **Follow-up**: where the log is on screen and counted something no
  frame shows, the walk lets the pause end before it judges. News that
  is still missing then fails it.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-25, `a_message_moves_nothing_in_the_viewer`, wrong check

- **Check**: `kyubi-ui`'s view test, new with D304, run 20 times in a
  cloud container.
- **Change under test**: messages in the image viewer lie over the image
  (D304).
- **What failed**: the test found no message to look at.
- **Cause**: its window was never made active.
- **Bug**: none.
- **Follow-up**: the test activates its window first, in this entry's
  commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, clippy on the tests of a space's row, code defect

- **Check**: `cargo clippy --workspace --all-targets` with warnings
  denied, in a cloud container and in CI's `check` run 51964553263.
- **Change under test**: a space has one line in the navigator (D454).
- **What failed**: `semicolon_if_nothing_returned`, twice, in
  `view_tests/space_rows.rs`.
- **Cause**: two closures whose last statement is an assignment without
  a semicolon.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-23, clippy and a resource limit on the proof of blocking one device, slip

- **Check**: `cargo clippy` on `kyubi-core` with all targets, and Verus
  on the module `person` alone, in the cloud container.
- **Change under test**: the bodies and proofs of PV-9, PV-16 and PV-30
  to PV-38 in `person.rs` (component 111).
- **What failed**: `semicolon_if_nothing_returned` on a `proof` block
  that ended a branch; and, on one text of the trimming,
  `lemma_pv18_to_pv20_in_values` ran out of its resource limit, a lemma
  the change did not touch.
- **Cause**: a `proof` block as the last statement of a branch; and a
  lemma in values that unfolded a recursive function nine deep, whose
  cost went from 3.4 million units to over 30 million with unrelated
  lines of the module.
- **Bug**: none.
- **Follow-up**: the block stands before the statement it is for; the
  lemma calls `lemma_best_source` instead and takes 1.5 million units.
  Its statement is unchanged.
- **Model**: `claude-opus-5-6`, as the verus-prover, in Claude Code.

### 2026-12-23, clippy and `inventory` on blocking one device, slip

- **Check**: `cargo clippy --workspace --all-targets` and the
  `inventory` tests of `kyubi-e2e`, in the cloud container.
- **Change under test**: D444 as a whole, with the vendored
  `matrix-sdk-crypto`.
- **What failed**: clippy compiled the vendored crate's own tests, whose
  crates and files the copy leaves out (218 errors), and named eight
  smaller things in kyubi's own code; `inventory` found a test's use of
  `Room::decrypt_event` that was no sanctioned site, and an inventory
  row that named a module where it needs a function. After the fifth
  change to the copy clippy named nine futures of `kyubi-matrix` that
  had grown past 16 KiB.
- **Cause**: `members = ["crates/*"]` takes in every vendored copy with
  its test targets. The futures held a second set of the store's changes
  while a save waited for its turn.
- **Bug**: none.
- **Follow-up**: the root workspace excludes the copy; the site is
  listed and the row names `carry_out`; the copy boxes that part of a
  save.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `clippy::missing_fields_in_debug` over the inbox's entries, slip

- **Check**: `cargo clippy -p kyubi-core -- -D warnings`, a lint, in a
  cloud container.
- **Change under test**: D1081 in `kyubi_core::inbox`, which gives
  `Note` the field `stands`. Verus and `cargo check` had passed.
- **What failed**: the `Debug` of `Note` does not name the new field.
- **Cause**: `kyubi_core::fmt` writes these by hand, and was not looked
  at. The types of the new module `deletions` had no `Debug` at all,
  which no check says of a type that nothing prints yet.
- **Bug**: none.
- **Follow-up**: both are written, in the same commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, clippy over `kyubi_core::inbox::standing`, two slips

- **Check**: `cargo clippy -p kyubi-core -- -D warnings`, a lint, in a
  cloud container.
- **Change under test**: the entries of D1081 that are kept apart from
  the messages, in the new module `inbox::standing`. Verus had passed.
- **What failed**: an import that only specifications use, and an
  `#![expect(clippy::semicolon_if_nothing_returned)]` that nothing there
  fulfils.
- **Cause**: the head of the file was taken from `deletions`, which
  needs the expectation. Verus reads the specifications and so sees the
  import used; rustc erases them.
- **Bug**: none.
- **Follow-up**: the import stands under `cfg(verus_only)` and the
  expectation is gone, in the same commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, three new tests of sending encrypted state again, wrong tests

- **Check**: the `it` tests of `kyubi-matrix` and the view tests of
  `kyubi-ui`, in a cloud container.
- **Change under test**: D1093 in Manage, D1094.
- **What failed**:
  `resend_state::after_a_join_the_name_waits_for_the_users_next_message`
  saw nothing sent after the user's message.
  `an_encrypted_name_is_sent_again` expected the line to be locked, and
  `the_encrypted_name_is_sent_again` that the account was asked.
- **Cause**: the mocked `/keys/query` said nothing of the member who had
  joined, so matrix-sdk kept waiting for their devices and the message
  itself never left. `locked` in the snapshot means that the account
  lacks the power, not that a setting is final. `escape` leaves the
  composer, so `enter` after it sent no command.
- **Bug**: none in kyubi.
- **Follow-up**: the mock names the member without a device; the view
  tests say that the line stays on, and go back to the composer.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, clippy and the build on a merge of D444, an import and a path

- **Check**: `cargo clippy --workspace --all-targets` on D444 merged
  with the features that a landing ahead of it held.
- **Change under test**: the keymap test of D444 that finds one key with
  two meanings.
- **What failed**: first E0252: both sides had added an import of
  `BTreeMap`, which merges as text. Then, with the full path in its
  place, `unused_qualifications`, since the other side's import makes
  the path longer than it needs to be.
- **Cause**: two features that need one name in one test file.
- **Bug**: none.
- **Follow-up**: the test keeps its keys in a list and needs no import.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, clippy and `cargo fmt` on animations in the decoding process, slip

- **Check**: clippy, CI job `clippy` of `check.yml` (runs 52001526251
  and 52004133983), and the format check of `fuzz/`, job `lint` of the
  first.
- **Change under test**: D752's branch, pushed for CI's opinion.
- **What failed**: four calls of decoders in `kyubi-media`'s
  `animation.rs` without the `#[expect]` that names a decoding site; two
  `panic!` in helper functions of a test and a `mut` too many; a line of
  a fuzz target that `rustfmt` breaks elsewhere.
- **Cause**: the tests had been built and clippy had not run since the
  move to the decoding process; `cargo fmt --all` at the root doesn't
  reach `fuzz/`.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, four tests of the branch of animated pictures, wrong check

- **Check**: `a_reviewed_animation_plays_until_it_is_given_up` (new) and
  `declared_events_match_the_pinned_list` in `kyubi-matrix`, the pinned
  protocol schema, and `a_timeline_panel_is_pinned` in `kyubi-ui`, run
  whole in a cloud container before the landing; and `cargo doc`.
- **Change under test**: D750 to D752.
- **What failed**: the new test gave the account no network policy and
  no decoder; the three pinned lists had the feature's log event,
  protocol fields and row field still to be added; two links in comments
  named a private item and an ambiguous one.
- **Cause**: only the modules concerned had been run until then.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, four random walks through the window, bug

- **Check**: every test of `kyubi-ui`, in a cloud container; the check
  of the order of painting in `walk_tests`.
- **Change under test**: coloured bars with the corners of what they are
  the edge of (B1325).
- **What failed**: four walks: the composer's outline is painted over
  its bar.
- **Cause**: the bar was put on the outline, so that it had the same
  round corners. GPUI paints an element's outline after its children.
- **Bug**: in the change alone, before it landed.
- **Follow-up**: a bar inside a drawn outline has the corners of the
  outline's inner side.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, the build of `kyubi-ctl` with who lacks keys, slip

- **Check**: `automation-build.sh` in a cloud container.
- **Change under test**: the card that names who lacks keys (D1107).
- **What failed**: the match over a timeline's snapshot in `kyubi-ctl`
  did not name the new field `lacking_keys`; then, in clippy, a snapshot
  that a test of it builds.
- **Cause**: clippy had run on `kyubi-matrix`, `kyubi-ui` and
  `kyubi-e2e`, not on every crate that reads the automation protocol.
- **Bug**: none in kyubi.
- **Follow-up**: the text view shows the card, and what goes along with
  an invitation. A change of the protocol is checked with
  `cargo clippy --workspace`.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, four view tests of shared history on another feature, conflict of two features

- **Check**: every view test of `kyubi-ui`, on the merge with the
  features ahead in the queue.
- **Change under test**: the notices of offered and of lacking messages
  (D1101, D1107), merged with Vim as a preset of its own (D567).
- **What failed**: `an_offer_is_got_or_not`,
  `several_offers_are_told_apart`, `a_room_says_who_lacks_keys` and
  `the_notice_can_be_put_off`: their `space` keys did nothing.
- **Cause**: the tests went from the composer to the messages with
  `escape` twice, which stays in the composer since D567; `k` leads out
  of it.
- **Bug**: none in kyubi.
- **Follow-up**: the tests press `escape k`.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, three tests of `kyubi-ui` with sharing ahead, slip

- **Check**: every unit test of `kyubi-ui`, on the same merge.
- **Change under test**: the choice on an invitation to a space (D1105)
  and the notice of who lacks keys (D1107).
- **What failed**: `a_timeline_panel_is_pinned` had no `lacking_keys`,
  and `an_action_not_offered_is_reached_otherwise` and
  `every_kyubi_action_is_documented_buildable_and_reachable` found no
  key and no palette entry for `share_ahead::Choose`.
- **Cause**: only the new tests had run on the last version.
- **Bug**: none in kyubi. The keys go through the choices with
  `NextChoice` and `PrevChoice`.
- **Follow-up**: the pinned view has the field, and the action stands
  among the absolute selects, with what the keys have instead.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, `every_entry_does_something_without_an_account`, bug

- **Check**: every unit test of `kyubi-ui`, on the same merge.
- **Change under test**: inviting people to a space from the navigator.
- **What failed**: the palette offered the invitation where no room is
  chosen, and it was refused.
- **Cause**: the entry's context became wider than what it needs.
- **Bug**: B1345.
- **Follow-up**: the entry is offered where a room or a space is chosen.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, clippy on the features that land together, clash

- **Check**: clippy of the whole workspace on shared history merged with
  the eleven waiting features that are likely to land beside it.
- **Change under test**: the read-only check of sharing older messages.
- **What failed**: `kyubi-matrix` did not compile, though the texts
  merged.
- **Cause**: the warnings about changed identities (D871) give the
  read-only check's `Asks::Room` a fourth field, which this branch's new
  use of it cannot have on its own.
- **Bug**: none on either branch.
- **Follow-up**: sharing asks through a case of its own, `Asks::Share`.
  It needs nothing from D871's check of a room, which lets invitations
  pass: the share itself refuses a person whose identity changed (HX-1).
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, a test of a blocked device that never ends, upstream

- **Check**: the `it` tests of `kyubi-matrix` in a cloud container, with
  those of `kyubi-ui` beside them.
- **Change under test**: D444 merged with what a landing held.
- **What failed**:
  `device_block::a_blocked_device_reads_nothing_new_under_any_setting`
  had done its work and then used a whole core for fourteen minutes, in
  one of about a dozen runs of the suite.
- **Cause**: the one of 2026-12-22: `wiremock` 0.6.5 waits for its lock
  in `drop`, inside a poll whose budget tokio had used up. The stack
  shows the server's `verify` under the test's own `drop`.
- **Bug**: none in kyubi.
- **Follow-up**: the tests that D444 adds drop their servers through
  `tests/mock_server.rs`, and the one guard at the start of a new poll.
  The other files stay with `TODO.md`, "Mock servers dropped in a fresh
  poll".
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, a stop for an account over Tor that has ended by itself, flake

- **Check**: `edit_account::nothing_starts_in_a_profile_that_is_left` of
  `kyubi-matrix`, once in a full run on a busy machine, not in 40 runs
  alone.
- **Change under test**: none that reaches it.
- **What failed**: "the actor runs: ActorGone", at the stop that ends
  the test.
- **Cause**: the account uses Tor and the test runs no Tor helper, so
  its actor reports that it waits for Tor and ends (AS-11). The test
  asked it to stop and took for granted that it still ran. A pause of 1
  s before the stop brought the same failure.
- **Bug**: none in kyubi. The end is the designed one, and nothing is
  sent around Tor.
- **Follow-up**: the test waits until the account waits for Tor, and
  accepts either order of the stop and the end. No other test stops an
  account over Tor that has no helper.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, the move to the next unread thread before its rows came, flake

- **Check**:
  `gui::with_the_threads_module_threads_open_as_tabs_and_next_unread_moves`
  of `kyubi-e2e`, in the job `gui-linux` of the shared landing run
  52032537765.
- **Change under test**: four features in one run, none of which changes
  threads.
- **What failed**: "the first thread's rows, with the peer's reply": the
  panel showed the right thread and no rows.
- **Cause**: the test read the rows in the snapshot in which the panel
  first named the thread. They come after that, since an account's asks
  for a thread's rows wait for their turn (D332).
- **Bug**: none in kyubi.
- **Follow-up**: the test waits up to 30 s for the rows.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, the random walk with two log records in a row, wrong check

- **Check**: `walk_tests::the_workspace_holds_under_a_random_walk` of
  `kyubi-ui`, a property test, in the cloud container with `SEED=9`.
- **Change under test**: a landing run's features on `master`. The same
  steps fail on `master` alone.
- **What failed**: "stale frame: the frame drawn is not what a full
  redraw draws", after the log was opened and two records came.
- **Cause**: an open log draws a record at once and the next one a
  quarter of a second later (D814), so that a burst costs few frames.
  The walk's clock stood still, and the frame was judged before that.
- **Bug**: none.
- **Follow-up**: this entry's commit: a step with a record lets that
  time pass, and
  `records_in_a_row_are_judged_when_the_log_has_drawn_them` takes the
  same steps.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, two tests of moderation after `--yes` answers for patterns, conflict of two features

- **Check**: `moderation_props::only_what_the_design_names_asks_first`
  and
  `moderation_props::an_agreement_covers_what_was_shown_and_nothing_more`,
  in the cloud container, on this change laid on the features before it.
- **Change under test**: `/delete`, and `--yes` for patterns (D466).
- **What failed**: both expected a question for a pattern in spite of
  `--yes`, which D470 had asked for until D466.
- **Cause**: the tests were written from D470 while D466 was not on
  `master` yet, and git saw no conflict.
- **Bug**: none.
- **Follow-up**: `waits` in the tests says D466's rule; all 42 tests of
  moderation pass.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, clippy on the deletion of old messages, slip

- **Check**: `clippy` over the workspace, by hand, and `check.yml` on
  the branch.
- **Change under test**: D894, whose proofs and tests passed.
- **What failed**: ten findings: casts, a length compared with zero, a
  loop over an index and a cast that may truncate in
  `kyubi-core::history::limits`; an `Option<Option<u32>>` in the task;
  two in tests.
- **Cause**: Verus and the tests ran while it was built, the lint only
  at the end.
- **Bug**: none.
- **Follow-up**: the age has its own type, `Kept`; the module was
  changed and verified again, 40 verified.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, `fetching::what_is_too_old_is_deleted_and_not_fetched`, wrong test

- **Check**: the `fetching` tests of `kyubi-matrix` in a cloud
  container, with a proof beside them. Earlier runs had passed.
- **Change under test**: D895, which does not reach what the test looks
  at.
- **What failed**: a search found all 60 messages, and said that nothing
  before today is known to be there.
- **Cause**: a search reads what is there of a room before it looks for
  the words, so that it never claims too much. The last page came in
  between the two, and the test took the first answer with 60 messages.
- **Bug**: none in kyubi.
- **Follow-up**: the test waits for the end of the fetching and searches
  again, as the other tests of that file do.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, `fetching::only_what_arrives_counts_from_when_it_is_chosen`, bug and wrong test

- **Check**: the same tests, 25 times over with a proof and a build
  beside them; and again after a first repair, twelve at a time.
- **Change under test**: D895, which does not reach it either.
- **What failed**: in about every fourth run a page was asked for that
  was missing before the user chose *only what arrives*. After the test
  waited until the room's setting was read, still in every sixth.
- **Cause**: two. The setting of a new room can be read before the index
  has the room, and that more was wanted then was not noted. And the
  test chose *only what arrives* as soon as the room's messages were
  found, when what the same sync left out was not always on record: that
  counts from when it is noted, as it should.
- **Bug**: B1342.
- **Follow-up**: the test waits until the gap is on record; it passed
  240 times over. The first repair was made without a look at what else
  could be behind it, and hid part of the bug.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, `fetching::no_more_goes_than_the_space_takes`, wrong test

- **Check**: all tests of the fetching, 24 times over, sixteen at a time
  on four cores.
- **Change under test**: the version of D893 to D895 made to land.
- **What failed**: twice the index took more than its space.
- **Cause**: the test gave the deletion four seconds, which a machine
  this busy needs more than.
- **Bug**: none in kyubi.
- **Follow-up**: the test waits until the index fits, with another look
  where the first was off by some percent, and then checks as before
  that later looks have no more go.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, two accounts in one room both fetch it, wrong test

- **Check**:
  `fetching::shared::the_one_that_reaches_further_back_fetches` and
  `the_one_that_ignores_somebody_does_not_fetch_for_both` of
  `kyubi-matrix`, 25 times over with a proof and a build beside them.
- **Change under test**: D895, by which one account fetches for both.
- **What failed**: in about half of the runs each of the two had
  fetched.
- **Cause**: the tests started both at once. An account that is new, and
  has not heard of its rooms yet, says that it is in none, so the other
  one rightly began by itself, and the one that wants more came later.
- **Bug**: none in kyubi: nothing is fetched twice but what the first
  one had until then.
- **Follow-up**: the tests start the second account once the first one
  has the room; 12 runs of all 30 tests pass beside the same load.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, two `inventory` tests on `/delete` and an own picture, slip

- **Check**: `inventory::inventory_rows_name_code_that_exists` and
  `inventory::every_lint_exception_is_a_sanctioned_site` of `kyubi-e2e`,
  in the `check` run of the branch.
- **Change under test**: `/delete` and `/myroomavatar` (D467, D469).
- **What failed**: row 70 of the egress inventory named a function of
  the core without its crate, and the list of sanctioned sites lacked
  `read_type` and `upload_own`.
- **Cause**: the tests of `kyubi-e2e` were not run beside those of the
  changed crates, although the change added two lint exceptions.
- **Bug**: none in kyubi.
- **Follow-up**: both sites are on the list, and
  `no_upload_path_lacks_the_attachment_permit` also holds `upload_own`
  to asking for its permit before it uploads.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, CI's `fmt` job on two landings with D444, slip

- **Check**: CI's `fmt` job (`cargo verus fmt --check`), in the shared
  landing runs `c089c47b7` and `25d0cc1d8`.
- **Change under test**: D444, and the features that waited with it.
- **What failed**: the layout of `crates/kyubi-core/src/person.rs`,
  which stopped both runs.
- **Cause**: `verusfmt` was not installed in the cloud container, and
  `cargo fmt` does not look inside `verus!`, so the check before the
  landing passed.
- **Bug**: none in kyubi.
- **Follow-up**: `verusfmt` 0.7.4 over the feature and its spec, which
  changed white space alone. The entry was left out of that landing,
  which was under way, and is added with a later one.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, a link into a room before the leave was synced, flake

- **Check**: the tests of `kyubi-matrix` on Windows, in the landing run
  ade501040.
- **Change under test**: none that the test reaches.
- **What failed**:
  `quotes::a_linked_message_of_a_room_left_since_is_not_asked_for`: the
  account was still in the room it had left.
- **Cause**: the test took 750 ms without news from the account for the
  end of the sync, and the sync took longer on a busy runner.
- **Bug**: none.
- **Follow-up**: it waits until the room counts as left, in this entry's
  commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `person::a_known_device_is_blocked_at_once`, wrong test

- **Check**: the `it` tests of `kyubi-matrix` in a cloud container, with
  those of `kyubi-ui` beside them.
- **Change under test**: D444 merged with what a landing held. Earlier
  runs of the same test had passed.
- **What failed**: the reading after the fifth act said that the device
  is not blocked, once; then in 3 of 160 runs with forty at a time.
- **Cause**: the test took the first reading after the act's answer. One
  that began before the act can still come after that answer; the
  follower hears of the change and sends a right one behind it.
- **Bug**: none in kyubi.
- **Follow-up**: the test waits for the reading that shows the act, and
  fails if none comes: 400 runs with forty at a time pass.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, clippy on the notice of an update, a closure that names a method

- **Check**: `cargo clippy --workspace --all-targets --all-features`.
- **Change under test**: saying that kyubi was updated while it ran
  (D1130).
- **What failed**: `redundant_closure_for_method_calls` in
  `media_viewer.rs`.
- **Cause**: `|ws, cx| ws.say_updated(cx)` where the method's path does.
- **Bug**: none in kyubi.
- **Follow-up**: the path stands there.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the pinned lists of `kyubi-e2e`, `kyubi-matrix` and the automation protocol, slip

- **Check**: the full tests in a cloud container before a landing:
  `inventory::inventory_rows_name_code_that_exists`,
  `inventory::every_lint_exception_is_a_sanctioned_site`,
  `log_events::declared_events_match_the_pinned_list` and
  `the_protocol_schema_is_pinned_with_its_version`; and the type check
  of `kyubi-automation`.
- **Change under test**: the fetching of old messages (D893).
- **What failed**: row 71 of the egress inventory named a type as if it
  were a function. Two new calls of `Room::decrypt_event` stood outside
  `key_pool.rs`. Four log events were not in the pinned list. The
  snapshot of the search had two fields that `kyubi-automation` did not
  pass on, so `kyubi-ctl` would not have shown them.
- **Cause**: while the feature was built, only the tests of the changed
  modules ran, and only the crates they need were built.
- **Bug**: none in kyubi.
- **Follow-up**: both calls go through `key_pool::read_indexed`, beside
  the other sanctioned ones, and `kyubi-ctl` shows both fields.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, clippy on `source_copy::distance`, slip

- **Check**: `cargo clippy -p kyubi-core --all-targets --locked` with
  `-D warnings`, in a cloud container.
- **Change under test**: the bodies of `distance` and `text_stays`
  (component 188, RC-11 and RC-12), before their commit.
- **What failed**: `unfulfilled_lint_expectations`, on an `#[expect]` of
  `clippy::manual_abs_diff` copied from `theme.rs`.
- **Cause**: the lint asks for `abs_diff` only where the comparison
  stands in the `if` itself, and here a variable holds it.
- **Bug**: none.
- **Follow-up**: the attribute is gone, in the same commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the walk through the settings takes 20 minutes, wrong test

- **Check**: `test-ui (ubuntu-26.04, 1/2)` of the landing run
  `5cbb6748b`, with `ITERATIONS=50`.
- **Change under test**: nine features, none of them at fault.
- **What failed**: `the_list_of_sections_follows_the_wheel` (D661) was
  ended after 1,200 seconds, in its 43rd pass.
- **Cause**: a pass turns the wheel through the whole settings page and
  back, about 1,200 turns, and the page grows with every new setting. In
  the run before, its 50 passes took 1,068 seconds on Windows and 705 on
  Linux; this run's machine was slower, by 1.9 times in the median of
  627 tests.
- **Bug**: none in kyubi.
- **Follow-up**: the test, and `every_setting_is_scrolled_into_view`
  with it (504 seconds), are plain tests that run once: their result
  does not depend on the order of tasks, which is all the passes vary.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, the random walk with the Vim preset in a landing run, bug

- **Check**: `walk_tests::the_workspace_holds_under_a_random_walk` of
  `kyubi-ui`, in the landing run b755ab402 on Windows. On Linux `master`
  fails it with the seed 3.
- **Change under test**: none of the run's. Their actions gave the walk
  other steps than `master` alone.
- **What failed**: "ctrl-w leads no window keys": after an account was
  removed as its panel was pressed, and after a press while the hints'
  labels were up.
- **Cause**: nothing had the focus any more.
- **Bug**: B626, B569.
- **Follow-up**: both repaired. The walk passes with the seeds 1 to 24.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, more seeds of the random walk, and a test that relied on lost focus, bug

- **Check**: `walk_tests::the_workspace_holds_under_a_random_walk` with
  about 400 seeds on Linux and 60 on Windows, and then all tests of
  `kyubi-ui`.
- **Change under test**: the repairs of B626 and B569.
- **What failed**: the walk, with "nothing has the keys", "the focused
  element is not in the frame drawn" and "ctrl-w leads no window keys".
  After the repairs of these,
  `paging::a_focused_row_scrolled_off_screen_is_not_counted`.
- **Cause**: three faults of the focus that CI's one seed did not meet.
  The test on paging focused a handle that no element draws, from which
  the workspace takes the keys now.
- **Bug**: B1350, B1351, B1352.
- **Follow-up**: repaired, each with a test that replays the steps. The
  test on paging judges the frame before the workspace answers. Of the
  last 70 seeds, two fail, on causes that other changes repair: the
  log's pause between two frames (D814), and the gap that a theme leaves
  around the panels.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, a scroll bar that hides by another clock fails the random walk, slip

- **Check**: `walk_tests::the_workspace_holds_under_a_random_walk` with
  the seed 601, on the repairs of the focus merged with the features of
  a landing run.
- **Change under test**: none of them.
- **What failed**: "stale frame", with a scroll bar only in the frame
  drawn, in three of five runs of the same seed.
- **Cause**: gpui-base takes a bar's age from the wall clock, and the
  timer that draws it hidden from the executor's, which stands still in
  a test. On a slow machine a bar grew too old within a walk.
- **Bug**: none, in the app both clocks are one.
- **Follow-up**: the walk keeps the bars shown; twelve of twelve runs of
  the seed pass.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-25, clippy on the names of uploaded files, slip

- **Check**: clippy over the workspace with warnings denied, in the
  cloud container, before the landing.
- **Change under test**: D583, moved onto the newest `master`.
- **What failed**: five `assert!` on an equality and a string built with
  `format!` from an iterator, all in tests.
- **Cause**: clippy had not run over the tests of the change.
- **Bug**: none.
- **Follow-up**: written as clippy asks; it passes.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, `gui-windows` on messages on screen, a test out of date

- **Check**: end-to-end GUI test; CI run 52078847032, `gui-windows`,
  which is on trial and stops no landing.
- **Change under test**: no desktop notification for a message that is
  on screen (D508).
- **What failed**:
  `gui::two_accounts_send_read_and_pool_keys_in_their_own_panels`:
  "timed out waiting for a withheld notification". The last snapshot
  counts none, withheld or posted.
- **Cause**: the test waited for the notification of a reply that both
  of its panels show. On Windows its press through the OS tree makes the
  window active, so the reply counts as seen. Under Xvfb, without a
  window manager, no window is ever active, so Linux passed.
- **Bug**: none in kyubi. The change ran on Linux only before it landed.
- **Follow-up**: the test turns `notifications.when_on_screen` on first,
  through the settings editor. Checked under Xvfb with a window manager
  and the window active, where the old test fails and the new one
  passes.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the names of files and long messages change one type, conflict of two features

- **Check**: `clippy` in the cloud container, on this change merged with
  the features that landed just before it.
- **Change under test**: the names of uploaded files (D583).
- **What failed**: `Reviewed::new`, `Reviewed::permit` and the field
  `keep_name`, which this change replaces, were used by the new
  `long_messages.rs` (D670) and its tests.
- **Cause**: both features were written at the same time, and git saw a
  conflict in one test only.
- **Bug**: none.
- **Follow-up**: a long message's file is sent the `original` way, which
  keeps its name as before; the tests of long messages pass.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the tests of a lying player after its audit, code bug

- **Check**: `kyubi-player`'s `hostile` tests, two of them.
- **Change under test**: the core says when a talk with a player is over
  (VP-3).
- **What failed**: a file whose process was ended for silence answered
  the next question with "called off" instead of "can't be played".
- **Cause**: the core heard of messages alone, not of a process that was
  gone, so the talk still waited.
- **Bug**: none in the repository; the change was minutes old.
- **Follow-up**: `Playing::gone`, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the first run of the player's keys against the keymap's rules, wrong expectation and code bug

- **Check**: all tests of `kyubi-ui` but the palette's longest, 1,910.
- **Change under test**: videos in the media viewer and sounds in their
  message (D851, D854).
- **What failed**: four. `space` played a video in every keymap, where
  it leads Vim's sequences and would have waited for the rest of one;
  two tests that the presets have no `space` key at all; and three
  actions that the `standard` preset did not reach.
- **Cause**: the keys were written without D50 and D119 at hand.
- **Bug**: none landed.
- **Follow-up**: `space` gives way to Vim's keys, which have `p`; the
  two tests allow the one key D854 decides on; `standard` has chords for
  the three.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, the app linked with the player's FFmpeg beside the fonts' zlib, code bug

- **Check**: `cargo nextest` of `kyubi` and six more packages, in a
  cloud container.
- **Change under test**: the player (D851) on the work that was landing.
- **What failed**: linking the program `kyubi`: 20 names of zlib are
  defined twice.
- **Cause**: FFmpeg's zlib and the one in Rust that `fontsan` brings
  export the same names.
- **Bug**: B1129.
- **Follow-up**: FFmpeg's zlib has names of its own.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, all tests of the player on the newest work of others, slip

- **Check**: the whole workspace's tests in a cloud container, on the
  player (D851) merged with everything that was landing before it.
- **What failed**: four of 3874.
  `inventory::every_lint_exception_is_a_sanctioned_site` did not know
  the sleep of the new tests of a lying player.
  `log_events::every_event_call_site_is_as_declared`, which is new with
  D770, knew the event lists of `kyubi-matrix` and `kyubi-net` alone.
  The other two need IPv6, which the container has not.
- **Cause**: the tests of the player's repairs were run crate by crate,
  and `kyubi-e2e` was not among them.
- **Bug**: none.
- **Follow-up**: the inventory has the site, and the test reads the
  lists of `kyubi-decoder` and `kyubi-player` too.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, Windows code of links laid over others' newer code, slip

- **Check**: `cargo clippy` for Windows, on CI by hand (`on-ci.yml`),
  twice, before the landing was asked for.
- **Change under test**: the registration for links (D712), laid over
  the theme system (D1001) and the decoding process (D850).
- **What failed**: `kyubi-platform` did not compile. First a whole older
  copy of `windows.rs` had taken the place of the merged one, so that
  what others had added there was gone; then the names of two imported
  modules stood in one list.
- **Cause**: a script settled the clashing imports, first by a file kept
  from an earlier base. The checks in the cloud container never compile
  that file.
- **Bug**: none, since it was not landed.
- **Follow-up**: the file is merged three ways, and a clash anywhere but
  in the imports stops the script.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `space` for the answer to a link from outside, slip

- **Check**: `kyubi-ui`'s
  `keymap::tests::no_key_waits_for_a_longer_one`,
  `the_kyubi_preset_has_the_chords_of_d119` and
  `the_standard_preset_has_no_bare_key_or_space_binding`, in the cloud
  container.
- **Change under test**: the question about a link from outside (D711).
- **What failed**: `space` pressed the chosen button. It begins the
  chords of the workspace too, and the standard shortcuts bind no key
  that types a character.
- **Cause**: the key was given as buttons elsewhere have it, without a
  look at the keymap's rules.
- **Bug**: none.
- **Follow-up**: `enter` alone presses the chosen button.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, links from outside, two lists and a link in a comment, slip

- **Check**: `kyubi-e2e`'s `every_place_that_writes_a_file_is_listed`
  and `rustdoc` in the `clippy` job, on CI's `check.yml`;
  `kyubi-settings`' `documented_scopes_and_merge_kinds`, in the cloud
  container.
- **Change under test**: the registration for links (D712).
- **What failed**: `kyubi`'s `links/linux.rs` writes two files of the
  desktop's and was not on the list of places that write one. A comment
  there linked `write`, which is a macro too. The two settings were not
  on the list of those that only the application has.
- **Cause**: both checks were left out in the cloud container, where
  only the crates that changed were tested.
- **Bug**: none.
- **Follow-up**: both lists have them; the first says what the files
  hold.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, Clippy over the whole workspace on the received times, slip

- **Check**: `cargo clippy --workspace --all-targets --all-features` in
  a cloud container, before the landing was filed.
- **Change under test**: when each message came in (D709), whose answers
  reach the window as `AccountEvent::Arrived`.
- **What failed**: two end-to-end tests of `kyubi-e2e` match every
  account event without a rest arm, and lacked the new one.
- **Cause**: until then clippy ran on the crates of the change alone.
- **Bug**: none.
- **Follow-up**: fixed in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, Clippy on a lint no longer expected in `focus_frame`, slip

- **Check**: `cargo clippy --workspace --all-targets --all-features` in
  a cloud container.
- **Change under test**: `dim` in a high-contrast theme (D414).
- **What failed**: `unfulfilled_lint_expectations`, a warning here and
  an error on CI. With one flag fewer the function has too few for
  `fn_params_excessive_bools`.
- **Cause**: only the last line of the output had been read, which says
  "Finished" with warnings too.
- **Bug**: none.
- **Follow-up**: the expectation is gone, in this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, CI on the buttons in reach, a test too slow

- **Check**: `test-ui` of a landing (job 160405682327), which repeats
  the interface tests with `ITERATIONS=50`.
- **Change under test**: the buttons of a message on its own row (D700).
- **What failed**:
  `mouse_tests::the_pointer_reaches_a_message_s_buttons` was stopped at
  the limit of 1,200 seconds.
- **Cause**: it moved the pointer 4,320 times, and each move draws the
  window. Here it had run once and not 50 times.
- **Bug**: none.
- **Follow-up**: 84 moves, chosen where the way enters another row: 116
  seconds for 50 runs. The other 26 new interface tests, timed the same
  way, take under 30 seconds each.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, the lock file of the fuzz workspace, slip

- **Check**: `cargo check --locked` in `fuzz/`, run by the author of
  another change during the landing.
- **Change under test**: the choice of a browser for links (D900 to
  D904), in its landing.
- **What failed**: "cannot update the lock file because --locked was
  passed".
- **Cause**: `kyubi-platform` got `windows-registry`, and `fuzz/` has a
  lock file of its own. The same slip was found in `tor/` the day
  before, and only that file was repaired. `check.yml` checks the fuzz
  targets only when a file they include changed, and no job of a landing
  reads this lock file.
- **Bug**: none in the app; the fuzzing run after the landing could not
  start.
- **Follow-up**: that one package was added. The new `just locks-check`
  asks for all four lock files, in `just lint` and in CI's `fmt` job; it
  fails on the file as it was, and builds nothing.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-28, broken link fragment in tor-confinement plan, slip

- **Check**: `just md-check` (`rumdl` MD051), locally before committing.
- **Change under test**: `docs/plans/tor-confinement.md`.
- **What failed**: link fragment `#other-local-os-users` not found in
  `docs/privacy-and-security.md`.
- **Cause**: "Other local OS users" is a bold paragraph under
  `### Adversaries`, not a heading.
- **Bug**: none.
- **Follow-up**: changed the link fragment to `#adversaries`;
  `just md-check` and `just lint` pass.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, clippy, rustdoc and type check on the profile network map shell, slip

- **Check**: `just clippy`, `cargo doc --workspace --no-deps --locked`
  and `cargo nextest` across changed crates; on-demand `on-ci.yml` run
  52423109481 (Linux, job 162163793369).
- **Change under test**: `a2ae653c7` on `ci/network-map`, the initial
  shell implementation of D1070 (`kyubi-settings`, `kyubi-matrix`,
  `kyubi-ui`, `kyubi-automation-proto`, `kyubi-automation`,
  `kyubi-ctl`).
- **What failed**: in `kyubi-matrix/src/account/network_map.rs`, three
  pedantic clippy lints (`map_unwrap_or` twice, `single_match_else`) and
  one private intra-doc link to `MessageIndex::network_activity`. In
  `kyubi-ui`, visibility slips (`pub(crate) mod actions` re-exported as
  `pub use`, `pub(super)` on `render_network_map` /
  `render_network_map_button` inside a nested submodule), stale field
  names (`SpaceEdge::space`/`child_kind` instead of `parent`/`child`,
  `canonical_hull_members(&nm.graph, ...)` taking `&NetworkGraph`,
  `self.window_profile()` instead of `&self.profile`), missing
  `ParentElement` import, `Stateful<Div>` return types for `scrolled`
  and `render_network_hud_stats`, and deprecated `ScrollWheelEvent` /
  `on_scroll_wheel`.
- **Cause**: written without a local build (D93) across a newly added
  module tree.
- **Bug**: none.
- **Follow-up**: fixed all diagnostics (plus `mod_module_files` by
  moving `network_map/mod.rs` to `network_map.rs`, and
  `let_underscore_must_use` and `cast_precision_loss` sites) in the
  follow-up commit on `ci/network-map`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, clippy on `kyubi-ui` network map module, slip

- **Check**: `just clippy` and `cargo nextest` compilation; on-demand
  `on-ci.yml` run 52426589680 (Linux, job 162175527813).
- **Change under test**: `1a55cff08` on `ci/network-map`, after fixing
  the earlier type errors in `kyubi-ui`.
- **What failed**: 18 clippy warnings in `kyubi-ui`
  (`private_interfaces` on 4 `NetworkMapUi` fields referencing
  `pub(super)` types in `sim`, `manual_midpoint` at 6 sites in `sim.rs`,
  `type_complexity` on `prev_pos`, `assigning_clones` twice,
  `unnecessary_lazy_evaluations` twice, `map_unwrap_or` twice, dead
  field `PaintNode::highlighted`), plus E0624 calling `sim.is_active()`
  from `view_tests/network_map.rs`.
- **Cause**: written without a local clippy run (D93); earlier type
  errors in `kyubi-ui` had hidden clippy lints on that crate.
- **Bug**: none.
- **Follow-up**: fixed all 18 warnings and exposed
  `NetworkMapUi::sim_is_active` for tests in the next commit on
  `ci/network-map`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, CI tests and clippy on network map shell (`0663785aa`), slip

- **Check**: `just clippy`, `just test`, and `just test-ui` on
  `on-ci.yml` run 52430176730 and `ci.yml` run 52430134973 (Linux and
  Windows).
- **Change under test**: `0663785aa` on `ci/network-map`.
- **What failed**:
  - 2 pedantic clippy warnings in `view_tests/network_map.rs`
    (`items_after_statements` on `fn find`, `assert_is_empty` on
    `choosing_account.is_empty()`).
  - `kyubi-matrix::it actor_timelines::two_accounts_of_a_profile_number_a_room_alike`
    failed (`Some(1)` vs `None`) because `start_prepared` populated
    `numbers.0` unconditionally instead of only when `options.notify` is
    `Some`.
  - `kyubi-ui a11y::tests::a_faded_element_asks_the_theme` failed on
    `network_map/paint.rs` calling `.opacity(...)` on `surface_raised`
    and `text_muted` without `t.fade(...)` (D400).
  - `kyubi-ui workspace::view_tests::marks::a_dock_s_button_shows_and_hides_it_at_any_width`
    (Linux and Windows) and
    `zoom_tests::the_bars_field_keeps_its_room_at_the_largest_zoom`
    (Windows) failed because placing the Network Map button in the
    window bar unconditionally crowded the bar at narrow widths and 300
    % zoom.
  - `kyubi-ui workspace::view_tests::new_tab::a_new_tab_lists_what_opens_and_opens_a_room_in_its_place`
    expected the pre-Network-Map view list.
  - `kyubi-matrix` integration tests `tests/network_map.rs` and
    `tests/network_map_properties.rs` had not yet been registered in
    `crates/kyubi-matrix/tests/it/main.rs`.
  - Expected schema snapshot diffs in `kyubi-settings` and
    `kyubi-automation-proto` (not yet regenerated with `--workspace`).
- **Cause**: written without local compilation (D93) and missed the
  narrow/zoomed window-bar budget, `options.notify` `None` contract,
  `Tokens::fade` check, and `tests/it/main.rs` registration.
- **Bug**: none (caught by CI before landing).
- **Follow-up**: fixed all six items in the next commit on
  `ci/network-map` and regenerated the `--workspace`-unified schema
  snapshots via `on-ci.yml`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, compile error in newly registered `tests/network_map.rs`, slip

- **Check**: `just clippy`; on-demand `on-ci.yml` run 52438504669
  (Linux, job 162215426424).
- **Change under test**: `c2ac7199c` on `ci/network-map`, registering
  `crates/kyubi-matrix/tests/network_map.rs` in `tests/it/main.rs`.
- **What failed**: 4 compile errors in `tests/network_map.rs` (E0599
  calling `.subscribe()` on `Option` returned by `client.event_cache()`
  and `.event_cache()` on `Room`; E0631 passing `Vec::len` to
  `Option<Vec<_>>::map_or`). Every other crate including `kyubi-ui` (lib
  and tests) passed clippy cleanly.
- **Cause**: `tests/network_map.rs` had not been compiled before being
  added to `tests/it/main.rs` (D93), and `MessageIndex::attend` already
  handles event-cache wiring without calling `client.event_cache()`.
- **Bug**: none.
- **Follow-up**: removed the redundant `event_cache` calls and switched
  `Vec::len` to `|reqs| reqs.len()` in `tests/network_map.rs`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, 2 test lint/macro slips in audit-fix commit (`5930055a1`), slip

- **Check**: `just clippy`; on-demand `on-ci.yml` run 52441767201
  (Linux, job 162226299819).
- **Change under test**: `5930055a1` on `ci/network-map`.
- **What failed**: `prop_assert!` format-string brace error on a block
  closure in `network_map_properties.rs:722`, and
  `clippy::implicit_clone` on `s.text().to_owned()` in
  `view_tests/network_map.rs:451`. Every library crate and
  `tests/network_map.rs` passed clippy cleanly.
- **Cause**: written without a local clippy run (D93).
- **Bug**: none.
- **Follow-up**: bound `is_canon` before `prop_assert!` and switched to
  `s.text().clone()`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, 3 pedantic clippy lints in `kyubi-matrix` network map tests (`7624e0c1f`), slip

- **Check**: `just clippy`; on-demand `on-ci.yml` run 52443403788
  (Linux, job 162231749227).
- **Change under test**: `7624e0c1f` on `ci/network-map`.
- **What failed**: 3 pedantic clippy warnings in `kyubi-matrix` (test
  `it`): `needless_pass_by_value` on `raw_state` in
  `tests/network_map.rs:93`, `doc_markdown` on `observed_span_days` in
  `tests/network_map_properties.rs:317`, and `if_not_else` in
  `tests/network_map_properties.rs:717`. Every other crate (including
  `kyubi-ui` lib and tests) passed clippy cleanly.
- **Cause**: written without a local clippy run (D93); the earlier
  syntax error had hidden clippy lints on `kyubi-matrix::it`.
- **Bug**: none.
- **Follow-up**: took `&serde_json::Value` in `raw_state`, added
  backticks around `observed_span_days`, and flipped `if !has_space`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, `joined_members_count` lower bound in `tests/network_map.rs` (`8ec7de322`), slip

- **Check**: `cargo nextest` on `kyubi-matrix::it`; on-demand
  `on-ci.yml` run 52445013293 (Linux, job 162237070990).
- **Change under test**: `8ec7de322` on `ci/network-map`.
- **What failed**: `just clippy`, `cargo doc -D warnings`, all 27 other
  targeted tests (all 8 `view_tests::network_map`, all 10
  `network_map_properties`,
  `two_accounts_share_profile_ids_and_respect_window_cutoffs`, and every
  regression test) passed; only
  `network_map::collect_makes_zero_http_requests_and_reads_canonical_vs_listed_hierarchy`
  failed `chat_info.members >= 2` because `JoinedRoomBuilder` leaves the
  sync summary's `joined_members_count` unset unless cached joined
  members are taken as a lower bound.
- **Cause**: `collect_at` read `room.joined_members_count()` alone
  without taking `.max(cached_joined)` from `members_no_sync`.
- **Bug**: none (real-world fallback improvement caught by the test).
- **Follow-up**: took `room.joined_members_count().max(cached_joined)`
  in `crates/kyubi-matrix/src/account/network_map.rs` and committed the
  4 `--workspace`-unified schema snapshots from run 52445013293.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, synthetic event IDs with `!` and `:` in `tests/network_map.rs` (`dca6aeae3`), slip

- **Check**: `cargo nextest` on `kyubi-matrix::it`; on-demand
  `on-ci.yml` run 52448120290 (Linux, job 162247285618).
- **Change under test**: `dca6aeae3` on `ci/network-map`.
- **What failed**: `just clippy`, both schema snapshot tests, all 10
  `network_map_properties`, and
  `two_accounts_share_profile_ids_and_respect_window_cutoffs` passed;
  `collect_makes_zero_http_requests_and_reads_canonical_vs_listed_hierarchy`
  failed `core -> chat edge` because the test fixture built synthetic
  `event_id`s by interpolating `RoomId::as_str()` (containing `!` and
  `:`), which ruma rejects when deserializing `m.space.child` and
  `m.room.create` state events.
- **Cause**: test fixture string interpolation produced invalid Matrix
  v4+ event IDs.
- **Bug**: none.
- **Follow-up**: replaced the interpolated room IDs with plain
  alphanumeric event-ID tags (`$create-core`, `$child-core-chat`, etc.)
  in `crates/kyubi-matrix/tests/network_map.rs`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, cargo deny on zbus 5.19.0 and 6.5.0, upstream

- **Check**: `cargo deny` (the `deny` recipe) in the
  `clippy (ubuntu-26.04)` job 162265045646 of landing run 52453459899 on
  `ci/landing`, at `f08ed394b`.
- **Change under test**: D1070's 2D profile network map merged onto
  `origin/master` (`dcf0afc3b`); neither changed `zbus`.
- **What failed**: RUSTSEC-2026-0724 (published 2026-12-26 against
  `zbus <5.19.1` and `<6.9.0`): a peer on D-Bus sending a message with
  an unknown header field or unknown flag cuts the program off from the
  bus. `just clippy` itself passed on both Linux and Windows.
- **Cause**: the advisory database gained RUSTSEC-2026-0724 after
  master's last run; the defect is upstream in `zbus`.
- **Bug**:
  [B1213](bug-ledger.md#b1213-2026-12-29-a-d-bus-message-with-an-unknown-header-field-or-flag-cuts-zbus-off-from-the-bus).
- **Follow-up**: raised the workspace `zbus` requirement to `5.19.1`,
  moved `zbus` `5.19.0 -> 5.19.1` and `6.5.0 -> 6.9.0` (with `zocket`
  pinned to `0.2.1` outside the 7-day cooldown and unrelated re-pointed
  entries restored) in `Cargo.lock`, and updated
  [dependencies.md](dependencies.md).
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, `hulls_and_stepping_match_built_graph` assumed space is `hull[0]`, slip

- **Check**: `cargo nextest` in `test (ubuntu-26.04)` job 162265045607
  of landing run 52453459899 on `ci/landing`, at `f08ed394b`.
- **Change under test**: D1070's 2D profile network map (`ab5f85372`).
- **What failed**: 4,782 of 4,783 tests passed; only the proptest
  `network_map_properties::hulls_and_stepping_match_built_graph` failed
  when a parent space (`id = 15`) had a canonical subspace with a
  smaller ID (`id = 10`). `canonical_hull_members` returns members in
  strictly ascending `(NodeKind, id)` order (NM-11), putting `Space 10`
  before `Space 15`, whereas the test asserted `hull[0] == Space 15`.
- **Cause**: test assertion forgot that a canonical subspace can sort
  before its parent space in `(NodeKind, id)` order.
- **Bug**: none (test assertion bug).
- **Follow-up**: fixed `hulls_and_stepping_match_built_graph` in
  `crates/kyubi-matrix/tests/network_map_properties.rs` to check
  membership, strictly ascending `(NodeKind, id)` order, and canonical
  child edges for all members other than the space itself.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, `build_cand_pr_and_stats` took exec `filter: &Filter` used only in ghost specs, erasure warning

- **Check**: `sh e2e/harness/automation-build.sh dev` in `on-ci.yml` run
  `52493523597` on `ci/network-map`, at `1458285d4`.
- **Change under test**: D1071 proof (`390e4e2e3`) and shell
  (`1458285d4`).
- **What failed**: plain `cargo` build of `kyubi-core` (with
  `build.warnings = deny`) failed with `unused variable: filter` at
  `crates/kyubi-core/src/network_map/people.rs:531` because `filter` was
  referenced only inside `requires`/`ensures`/`invariant`/`proof` blocks
  and erased under plain rustc.
- **Cause**: passed `filter: &Filter` instead of
  `Ghost(filter): Ghost<Filter>`.
- **Bug**: none (unused-parameter erasure warning; Verus verification of
  `kyubi-core` passed unfocused with `11676 verified, 0 errors` in run
  `52493517344`).
- **Follow-up**: changed `build_cand_pr_and_stats` to take
  `Ghost(filter): Ghost<Filter>`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, `SyncPhase` path and `model.acct` borrow in `kyubi-ui`, slip

- **Check**: `sh e2e/harness/automation-build.sh dev` in `on-ci.yml` run
  `52496433368` on `ci/network-map`, at `5fe575087`.
- **Change under test**: D1071 shell-review fixes (`5fe575087`).
- **What failed**: `kyubi-ui` failed to compile with `E0603`
  (`SyncPhase` is publicly exported from `kyubi_core::gate`, not
  re-exported by `kyubi_core::account_state`) and `E0502`
  (`cancel_network_member_sync_for` borrowed `self` mutably while
  `model.acct` was still borrowed in `require_tor.rs`).
- **Cause**: did not check `SyncPhase`'s public module path or bind
  `let acct = model.acct;` before mutably borrowing `self`.
- **Bug**: none (compile errors on unlanded branch).
- **Follow-up**: imported `kyubi_core::gate::SyncPhase` and copied
  `let acct = model.acct;` before calling
  `cancel_network_member_sync_for`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, `clippy::single_match_else` on `Option` `match` in `people.rs`, slip

- **Check**: `cargo clippy --workspace --all-targets` in `on-ci.yml` run
  `52499142893` on `ci/network-map`, at `a7ea51301`.
- **Change under test**: D1071 proof (`390e4e2e3`..`a7ea51301`).
- **What failed**: `kyubi-core` generated 2 `clippy::single_match_else`
  warnings at `crates/kyubi-core/src/network_map/people.rs:979` and
  `1418`
  (`match binary_search_person_score_id(...) { Some(ci) => ..., None => ... }`).
- **Cause**: wrote `match` instead of `if let Some(ci) = ... else` on
  `Option` lookups in `run_stage1_caps` and `run_stage2_caps`.
- **Bug**: none (clippy style lint).
- **Follow-up**: rewrote both lookups as `if let Some(ci) = ... else`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, `clippy::items_after_statements` on `type SyncTurn` in `network_map.rs`, slip

- **Check**: `cargo clippy --workspace --all-targets` in `on-ci.yml` run
  `52504856721` on `ci/network-map`, at `d9f0d7cc1`.
- **Change under test**: D1071 (`d9f0d7cc1`).
- **What failed**: `kyubi-ui` generated 1
  `clippy::items_after_statements` warning for `type SyncTurn` declared
  after statements inside `Workspace::sync_network_members`.
- **Cause**: placed a local type alias mid-function under workspace
  `clippy::pedantic`.
- **Bug**: none (clippy style lint).
- **Follow-up**: moved `type SyncTurn` to module scope in
  `crates/kyubi-ui/src/workspace/network_map.rs`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, `sync_missing_members` error test counted SDK 500 retry as extra request, slip

- **Check**: `cargo nextest run --workspace` in `on-ci.yml` run
  `52510750963` on `ci/network-map`, at `59d5ca502`.
- **Change under test**: D1071 (`59d5ca502`).
- **What failed**:
  `network_map::sync_missing_members_handles_errors_midflight_cancel_and_left_rooms`
  passed its `total == 3`, `failed == 1`, and `synced == 1` assertions,
  then failed `reqs_after - reqs_before == 2` with `left: 3` because
  `matrix-sdk` retried the mocked HTTP 500 on Room A before returning
  the error.
- **Cause**: asserted total raw HTTP request count instead of checking
  per-room request paths.
- **Bug**: none (test assertion slip).
- **Follow-up**: updated the test to assert on the actual request paths
  (Room A and Room B requested; cancelled Room C and `Left` room never
  requested).
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, room-ID sort order and unrefreshed mock snapshot in D1071 tests, slip

- **Check**: `cargo nextest run --workspace --no-fail-fast` in
  `on-ci.yml` run `52514275527` on `ci/network-map`, at `54d649078`.
- **Change under test**: D1071 (`54d649078`).
- **What failed**: 27/29 tests passed; 2 failed on test setup slips:
  `sync_missing_members_handles_errors_midflight_cancel_and_left_rooms`
  named rooms `!room-err-a`, `!room-ok-b`, `!room-cancel-c` where
  `!room-cancel-c` sorts alphabetically before `!room-err-a`, and
  `sync_members_tracks_coverage_uses_turns_for_multi_account_and_cancels`
  mutated account 2's mock snapshot back to `members_synced: false`
  without re-collecting it into `Workspace`.
- **Cause**: test-fixture naming order and missing re-collection call in
  the second phase of the view test.
- **Bug**: none (test setup slips).
- **Follow-up**: renamed test rooms to `!room-1-err`, `!room-2-ok`,
  `!room-3-cancel`, `!room-4-left` and called
  `Workspace::collect_network_map_now` before re-running multi-account
  `SyncMembers`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2026-12-29, `VisualTestContext::refresh_windows` method slip in B1219 test, slip

- **Check**: `just clippy` in `ci.yml` job `162887792772` on
  `ci/landing`, at `05cd27a66`.
- **Change under test**: B1219 `NetworkMapCanvas` re-entrancy fix
  (`05cd27a66`).
- **What failed**: `E0599`: `VisualTestContext` has no
  `refresh_windows()` method in `gpui 0.3.0`; window refresh runs via
  `cx.update(|window, _| window.refresh())`.
- **Cause**: called `TestAppContext::refresh_windows` directly on
  `VisualTestContext`.
- **Bug**: none (test helper slip).
- **Follow-up**: replaced `cx.refresh_windows()` with
  `cx.update(|window, _| window.refresh()); cx.run_until_parked();`.
- **Model**: Gemini 4 Neon in T3 Code.

### 2027-01-02, the first run of the view tests of edges, tabs and buttons

- **Check**: `cargo nextest` on a cloud machine, `shape_tests` and
  `a11y::tests::a_faded_element_asks_the_theme`.
- **Change under test**: D1223, before it landed.
- **What failed**: seven of the eight new view tests, and the lint of
  faded elements.
- **Cause**: in the tests, for all but one. They set the settings and
  did not have the window read them, and then three had a wrong start:
  no open room, a tab that could not move, and a field reached without a
  key, which has no outline on purpose. The lint looks for the letters
  `d.opacity(` and met colours whose names end in `d`; they are called
  otherwise now. One was a fault of the app.
- **Bug**:
  [B1582](bug-ledger.md#b1582-2027-01-02-most-fields-ignore-the-second-outline-that-is-asked-for).
- **Follow-up**: none.
- **Model**: `claude-opus-5-6`.

### 2026-12-30, cargo deny on zbus 5.19.1, 6.9.0 and zvariant 5.15.1, upstream

- **Check**: `cargo deny` (the `deny` recipe) in the
  `clippy (ubuntu-26.04)` job 162906354673 of landing run 52642037902 on
  `ci/landing`, at `6fc452b01`.
- **Change under test**: B1219's `NetworkMapCanvas` re-entrancy fix
  merged onto `origin/master` (`48aaa7b7e`); it changed no manifest.
- **What failed**: RUSTSEC-2026-0740 (published 2026-12-29 against
  `zbus <5.19.2` and `<6.10.0`) and RUSTSEC-2026-0741 (against
  `zvariant` 5.0.0 to 5.15.1). `just clippy` itself passed.
- **Cause**: the advisory database gained both advisories after master's
  last run; the defects are upstream.
- **Bug**:
  [B1220](bug-ledger.md#b1220-2026-12-30-a-d-bus-message-can-use-up-gigabytes-of-memory-or-panic-in-zbus-and-zvariant).
- **Follow-up**: raised the workspace `zbus` requirement to `5.19.2` and
  moved, in `Cargo.lock`, `zbus` `5.19.1 -> 5.19.2` and
  `6.9.0 -> 6.10.0`, `zbus_macros` `5.19.1/6.9.0 -> 5.19.2/6.10.0`,
  `zvariant` `5.15.1 -> 5.15.2`, `zvariant_utils` `4.2.0 -> 4.2.1`,
  `zbus_utils` `6.2.0 -> 6.2.1` and `zruntime` `0.2.5 -> 0.3.0`, then
  updated [dependencies.md](dependencies.md). `just deny` passed on both
  workspaces afterwards.
- **Model**: DeepSeek V4.1 Flash in T3 Code.

### 2026-12-23, `polls::sync_adds_responses_and_redactions_drop_them` hangs once under load, open

- **Check**: `kyubi-matrix`'s integration tests, in a cloud container
  with eight tests at a time on four cores.
- **Change under test**: D622, which touches nothing the test uses.
- **What failed**: the test did not end within 400 seconds. Alone it
  takes 0.3 seconds and passed six times in a row.
- **Cause**: not found. A mock server dropped inside a long poll is
  known to spin (wiremock 0.6.5).
- **Bug**: none known.
- **Follow-up**: none.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `edit_text::tests::a_rooms_text_is_its_own` finds a word that another setting's description holds

- **Check**: the `kyubi` crate's unit tests, on the editing of sealed
  settings merged with the features waiting to land beside it.
- **Change under test**: D623.
- **What failed**: the test asked that a space's text doesn't contain
  "here", the comment it had put into a room's. The text also lists the
  settings that can be set, with their descriptions, and a new one of
  another feature has the word.
- **Cause**: the test looked for a common word in place of the whole
  comment. It passed on the change alone.
- **Bug**: none.
- **Follow-up**: it looks for `/* here */`.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-27, the random walk with the Vim preset beside the editing of settings, bug

- **Check**: `walk_tests::the_workspace_holds_under_a_random_walk` of
  `kyubi-ui`, on this change merged with the Vim preset (D565).
- **Change under test**: D622, which adds three bindings, so that the
  walk's seed picks others than before.
- **What failed**: "ctrl-w leads no window keys", after an account was
  removed as its panel was pressed. The preset alone fails with the seed
  3 in the same way.
- **Cause**: nothing had the focus any more.
- **Bug**: B626.
- **Follow-up**: the walk fails in the frame that leaves the keys with
  nothing, whatever the preset.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-26, `media_on_disk::no_picture_that_arrives_is_on_disk_in_the_clear`, wrong check

- **Check**: `kyubi-matrix`'s test, in a cloud container whose cargo
  target directory lay in the temporary directory.
- **Change under test**: SVG pictures are drawn (D930, D931).
- **What failed**: "holds JPEG, the file", and the file named was the
  test's own program.
- **Cause**: the test reads every file in the temporary directory that
  changed since two seconds before it began. Cargo had just linked the
  program there, and a JPEG's fixed tables are in the encoder that is
  part of it. Run again without a build, it passes.
- **Bug**: none.
- **Follow-up**: none. The builds of CI and of a checkout are not in the
  temporary directory.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, the inventory of sanctioned sites and the drawings, slip

- **Check**: `inventory::every_lint_exception_is_a_sanctioned_site`, a
  test of `kyubi-e2e`; CI's `check` run on a pushed branch.
- **Change under test**: drawings follow the theme (D933).
- **What failed**: three functions of `kyubi-decoder` parse or draw an
  SVG under a lint exception, and the list lacked them: the one that
  fills in the theme's colours, and two of its tests.
- **Cause**: the tests of the changed crates were run, and that of
  `kyubi-e2e`, which reads their sources, was not.
- **Bug**: none; all three run in the decoding process or in a test.
- **Follow-up**: this entry's commit names the three.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-26, a key of two actions after a merge, slip

- **Check**: `keymap::tests::no_key_means_two_things_in_one_panel` and
  `no_keys_mean_two_things_on_a_message`, on the merge of the drawings
  (D932) with the links of a message (D713).
- **Change under test**: both features, each tested by itself.
- **What failed**: `g k` was `timeline::ShowLinks` and
  `timeline::ToggleDrawing`.
- **Cause**: each took a key that was free on its own branch. The rows
  stand apart in `keymap.rs`, so the text merged without a conflict.
- **Bug**: none; found before either was on master with the other.
- **Follow-up**: a drawing's code is on `g z`, which no waiting branch
  uses.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2026-12-30, `app.yml` on a runner without Defender, bug

- **Check**: `app.yml` run 52654532376 on `master`, job
  `build (windows-2025, kyubi)`, at `e420f186a`.
- **Change under test**: none of its own: the same files had been built
  an hour before, at another commit.
- **What failed**: "Exclude build paths from Windows Defender", with
  `Add-MpPreference` error 0x800106ba; then `package (windows)`, which
  lacked that job's program.
- **Cause**: Defender's service did not run on that runner, and the
  script stopped at any error.
- **Bug**:
  [B1400](bug-ledger.md#b1400-2026-12-30-an-app-build-fails-where-windows-defender-does-not-run).
- **Follow-up**: the failure is a warning now.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-30, what a debug build needs of Windows, wrong check

- **Check**: "needs only what every Windows 10 has" in
  `ci-windows.yml`'s job `test` (`scripts/windows_needs.py`), run
  52682458414 on `master` at `ec9ce3a66`, and the one before it.
- **Change under test**: a theme's fonts go through the sanitizer
  (D1005), which is C++.
- **What failed**: `kyubi.exe` and `kyubi-decoder.exe` need
  `msvcp140.dll`. All tests passed.
- **Cause**: a debug build links the runtime libraries as DLLs, and the
  script let it have that of C alone. A release build has both linked
  in, so what is installed needs neither: `release-check.yml` passed at
  the same commit.
- **Bug**: none.
- **Follow-up**: this entry's commit allows it to a debug build.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-30, sixteen features put on each other, slip

- **Check**: `check.yml`'s `lint` and `clippy` on the branch
  `backlog-check/v5uepd`, nine runs between 52680471623 and 52688748417.
- **Change under test**: sixteen features that had waited to land,
  merged by hand into one line, each on the one below it.
- **What failed**: about 60 type errors, 70 futures over clippy's limit
  in tests, a module declared twice, sites the inventory did not name,
  and one link in the documentation to a private item.
- **Cause**: a feature made a struct, a variant or a function's
  arguments grow, and another one, written beside it, used the old form.
  The text merged without a conflict. The futures grew with the actor's
  options, which every start in a test held.
- **Bug**: none; found before any was on master.
- **Follow-up**: each is mended in the feature that lands later.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-30, the same sixteen features, once they compiled, slip

- **Check**: the tests of the whole workspace in runs 52690664554 to
  52693088856, on `ci/backlog`, `ci/landing` and `backlog-check/v5uepd`.
- **Change under test**: as in the entry before.
- **What failed**: about 25 tests in seven groups. Two features had
  bound `secondary-shift-g` in the same place, and its first substitute
  clashed too. The panel of threads drew who reacted twice, so an
  accessibility node had two nodes' identifier. The tests of moving
  pictures ran with motion off, which a newer harness sets. The
  settings' schemas had a key out of order. Two tests asked for a
  question, and for a part of a row, that another feature had changed.
- **Cause**: each feature was right alone. A merge that keeps both sides
  says nothing of two sides that mean the same key, the same element or
  the same global.
- **Bug**: none on master; the tests found them all.
- **Follow-up**: each is mended in the feature that lands later. The way
  to the link question is `secondary-shift-r`.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-30, the accessibility tier on the joined features, defect

- **Check**: `a11y-linux.yml`, run 52697977152, on `ci/backlog`.
- **Change under test**: the sixteen features that waited to land.
- **What failed**: the app ended when the settings opened: "Duplicate
  a11y node id".
- **Cause**: two sections of the settings had one name.
- **Bug**:
  [B1426](bug-ledger.md#b1426-2026-12-30-the-settings-list-labs-twice-and-a-debug-build-ends-there).
- **Follow-up**: fixed in the feature that brought it. `just land` does
  not wait for this check, but gives up when it has failed.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-30, a message was sent before the test took it back, flake

- **Check**:
  `message_edits::the_account_does_not_wait_for_a_locked_queue` in
  `ci.yml`'s `test`, run 52697977019 on `ci/backlog`. It passed on the
  same code in run 52693074075.
- **Change under test**: the sixteen features that waited to land.
- **What failed**: "the message is taken back: SentMeanwhile".
- **Cause**: the mock homeserver held the message for 2 seconds, and a
  busy runner took longer to get to the deletion.
- **Bug**: none.
- **Follow-up**: it holds the message for 6 seconds now.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-30, tests of older messages on a slow machine, defect

- **Check**: `ci-windows.yml`'s `test`, run 52700898885, and the same
  tests on Windows in runs 52704719294, 52711785753, 52713735873 and
  52718687224. They pass on Linux.
- **Change under test**: the sixteen features that waited to land.
- **What failed**: `keys_that_come_late_to_an_open_room_wait`, three
  times, and
  `what_came_with_a_space_invitation_is_taken_when_the_room_opens`,
  once: "nothing is asked".
  `fetching::nothing_is_fetched_before_somebody_chose`: "every room is
  followed". `a_stop_holds_for_the_whole_invitation`: an event did not
  come within 20 seconds, while the tests beside it took 45 instead of
  10.
- **Cause**: the first is a race in the account, not in the test. It was
  taken for one twice: waiting for the sender's identity, and then for
  the accepted invitation, changed nothing. The second test also opened
  the room before it went to it. The third read since when nothing is
  missing from a search that had run before the room was followed.
- **Bug**:
  [B1427](bug-ledger.md#b1427-2026-12-30-an-offer-of-older-messages-that-needs-no-answer-asks-for-a-moment).
- **Follow-up**: B1427 is fixed, and what the second test's old order
  showed is open as B1428. The tests wait for what they look at, and up
  to 60 seconds for an event, as those of the actor do.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-30, a socket is taken for a file that removing left, wrong check

- **Check**: `packages.yml`'s `try-linux` (`packaging/linux/try.sh`), on
  all seven distributions, runs of `master` at `491f00ab8` and
  `0ae2a9846` (52739041447).
- **Change under test**: links from outside kyubi (D711), whose second
  start gives a link to the first over a socket.
- **What failed**: "removing left files": `run/kyubi-*.sock`.
- **Cause**: the script ends kyubi by a signal, which leaves the socket
  in `XDG_RUNTIME_DIR`, and has that folder in the home folder. A
  session has it elsewhere and clears it at its end, and the next start
  replaces what stands there.
- **Bug**: none.
- **Follow-up**: the script leaves that socket out.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-26, verusfmt check on the spec of several rooms at once, slip

- **Check**: `fmt-check-changed` (verusfmt `--check`), lint, check run
  51939362120, lint job 160586126761.
- **Change under test**: `c83f6ba7`, the draft of component 175's
  specification, pushed for CI's feedback from a container without
  verusfmt.
- **What failed**: `several_rooms.rs` not in verusfmt's layout, and no
  other file.
- **Cause**: laid out by hand after its neighbours.
- **Bug**: none.
- **Follow-up**: `2023ddd2`, CI's diff applied; its lint job passed.
- **Model**: `claude-opus-5-6`, Claude Code, as the verus-specifier.

### 2026-12-26, verusfmt check on the revised spec of several rooms at once, slip

- **Check**: `fmt-check-changed` (verusfmt `--check`), lint, check run
  51945584403, lint job 160605695174.
- **Change under test**: `9fba1af4`, the draft of component 175's
  revised specification, pushed for CI's feedback from a container
  without verusfmt.
- **What failed**: `several_rooms.rs` not in verusfmt's layout, and no
  other file.
- **Cause**: laid out by hand after its neighbours.
- **Bug**: none.
- **Follow-up**: CI's diff applied in this entry's commit.
- **Model**: `claude-opus-5-6`, Claude Code, as the verus-specifier.

### 2026-12-26, `every_entry_does_something_from_the_navigator` and one more, bug

- **Check**: view tests, `kyubi-ui`, run in the cloud container; the
  other is `every_entry_does_something_without_an_account`.
- **Change under test**: the page for several rooms (D1020), before it
  landed.
- **What failed**: entries of the palette about ticked rooms were
  offered and then refused.
- **Cause**: they were offered wherever the navigator is, not only where
  there are rooms to act on.
- **Bug**: B1176.
- **Follow-up**: this entry's commit.
- **Model**: `claude-opus-5-6`, Claude Code.

### 2026-12-26, `every_entry_does_something_from_several_rooms`, bug

- **Check**: view test, `kyubi-ui`, new with the change, run in the
  cloud container.
- **Change under test**: the page for several rooms (D1020), before it
  landed.
- **What failed**: it did not end within 100 seconds, and had run no
  entry by then.
- **Cause**: the page asked an ended account again without end.
- **Bug**: B1175.
- **Follow-up**: this entry's commit.
- **Model**: `claude-opus-5-6`, Claude Code.

### 2026-12-26, `every_click_handler_is_a_hint_target`, slip

- **Check**: view test over the sources, `kyubi-ui`, run in the cloud
  container.
- **Change under test**: the page for several rooms (D1020), before it
  landed.
- **What failed**: two click handlers of the new page were not in the
  test's list.
- **Cause**: the list was not extended with the page. Both have a named
  action and a key.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: `claude-opus-5-6`, Claude Code.

### 2026-12-26, `inventory_rows_name_code_that_exists`, slip

- **Check**: lint over the documents, `kyubi-e2e`'s
  `tests/inventory.rs`, run in the cloud container.
- **Change under test**: the page for several rooms (D1020), fitted to
  the themes and the commands before it landed.
- **What failed**: row 56 of the egress inventory named `Page::follow`,
  which is no `crate::module::function`.
- **Cause**: the crate's tests were not among those run with the
  change's first version, since no code of it had changed.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: `claude-opus-5-6`, Claude Code.

### 2026-12-30, four tests on the state held back for a changed identity, wrong check

- **Check**: `ci.yml`, the job `test`, on a trial and on two landings
  (runs 52794026957, 52798126307 and 52801450570), and a run of all
  tests that aren't of the interface (52802923471).
- **Change under test**: encrypted state held back for a changed
  identity (D1097), and the regression tests for B1423 and B1424.
- **What failed**: `every_lint_exception_is_a_sanctioned_site`;
  `a_room_made_read_only_during_the_upload_keeps_the_key_here`, where
  the history was shared and should have been held back; and
  `a_state_that_leaves_encrypted_is_held_back` and
  `who_waits_for_the_state_outlasts_what_holds_it_back`, where a name
  was still held back after the user had gone on without the
  verification.
- **Cause**: the list of sanctioned sites named the function that sent
  state before it was split in two. The set-up of the tests of sharing
  gave the account no way to ask whether a room is read-only, which the
  app always gives it, so the second test asked nobody. The last two
  didn't wait for the task that reads the person again after an answer,
  as the older tests do; until then a send is refused.
- **Bug**: none; the fix of B1423 holds.
- **Follow-up**: the list names the function, the set-up gives what the
  app gives, and the tests wait. They were found one at a time, since
  the job ends at its first failure: new tests are run on a branch
  before a landing.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-30, a ciphertext holds the word the test looks for, flake

- **Check**: `ci.yml`, the job `test` of a landing (run 52811854018),
  `a_name_leaves_encrypted_where_the_rooms_state_is`.
- **Change under test**: encrypted state held back for a changed
  identity (D1097). The test had passed with it an hour before.
- **What failed**: "den", from the name "The den", was in the encrypted
  event.
- **Cause**: chance. A ciphertext in Base64 holds any three letters once
  in some hundred events of this length.
- **Bug**: none.
- **Follow-up**: the test looks for the whole names with their spaces,
  which Base64 never has.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-30, sharing history through a space timed out once, flake

- **Check**: `ci-e2e.yml` on master at `e840a4ca3`,
  `e2ee::a_member_shares_history_with_somebody_who_joined_through_the_space`.
- **Change under test**: none that reaches it: the commit changed a test
  of packages alone.
- **What failed**: an event did not come within a step's time.
- **Cause**: not found; its log is gone with the old GitHub project. It
  passed on the next master that ran it, at `30f717649`, in 7 seconds
  (run 52811719682).
- **Bug**: none known.
- **Follow-up**: to be looked into if it comes back.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-29, Kani lost its runner in the JPEG walk, bound too wide

- **Check**: `kani.yml`, the nightly run of 2026-12-29, in
  `a_jpeg_of_8_bytes_lists_every_byte_but_fill` of `kyubi-media`'s
  `parts`.
- **Change under test**: none that touches the walk. Between the last
  run that passed (2026-12-26, 168 seconds for this harness) and this
  one the crate had got another dependency, and the module other code.
- **What failed**: the runner was shut down after two hours and 20
  minutes, while the solver ran.
- **Cause**: memory, going by how it ended. The walk has loops within a
  loop that fills a list, so its cost was at the edge all along, and
  small changes elsewhere moved it. A tighter bound with Kissat or
  MiniSat passed on one try; on the next, neither had an answer after 45
  minutes, and with CaDiCaL the runner was lost after 42. Checking one
  part instead of all had none after 14 minutes, and files of 6 bytes
  none after 7.
- **Bug**: none.
- **Follow-up**: one step of the walk is a function of its own,
  `jpeg_part`, and is checked from every place in 12 bytes, in 8
  seconds. The harness over 8 bytes is gone.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-30, Kani does not finish on the network map's quadtree, bound too wide

- **Check**: every harness of `kyubi-media` with Kani on CI, a trial run
  (52808775865), after the JPEG walk was mended.
- **Change under test**: none. The harness,
  `coincident_nodes_terminate_quadtree_build`, came with the map
  (D1070).
- **What failed**: no verdict after 44 minutes, when it was stopped. The
  nightly runs would have ended there too.
- **Cause**: inserting a node calls itself twice for each level, and
  Kani unrolls both to the bound of 24. With two levels it still had no
  verdict after 8 minutes.
- **Bug**: none.
- **Follow-up**: a unit test at the app's own depth takes its place
  ([testing-and-automation.md §9](testing-and-automation.md#9-bounded-model-checking-with-kani)).
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-30, six workflows do not exist on the new GitHub project, defect

- **Check**: the list of workflows that GitHub gives, read by hand.
- **Change under test**: the project was made anew that day and got its
  whole history in one push.
- **What failed**: `kani`, `ci-macos`, `ci-ui-stress`, `on-ci`,
  `orca-linux` and `probe-q90` were not on it, and starting one answered
  404. The three that run at night would never have run, and nothing
  would have said so.
- **Cause**: GitHub adds a workflow when a push changes its file on the
  default branch, or when an event starts it. The first push did neither
  for those that wait for a time or for a hand.
- **Bug**: none in kyubi.
- **Follow-up**: this entry's commit changes the six files, and
  `just github-setup` names every workflow that GitHub does not know.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-31, an import of a private name and a command nobody listed, slip

- **Check**: `check.yml` and `on-ci.yml`, runs 52876413536, 52876421676
  and 52877851653.
- **Change under test**: encryption of a room's name that is refused
  while it would be held back (D1144), and what an account hears of
  where the user is (B1428).
- **What failed**: `RoomEncryption` is private in
  `kyubi_core::identity_change`, which only uses it. The match over all
  commands in `read_only.rs` had no arm for the new one.
- **Cause**: the path was written from the file that names it, not from
  the one that defines it; and the search for places to change had
  looked for the enum's own name, which that file imports under another.
- **Bug**: none.
- **Follow-up**: both mended. The match is there so that a new command
  can't pass unseen, and did its work.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-31, a test names a type that only the module has, slip

- **Check**: `check.yml` and `on-ci.yml`, runs 52995783638, 52995786270
  and 52996597415.
- **Change under test**: numbers that follow the room's level (D1145).
- **What failed**: the tests of `labels.rs` name `RoomBadge`, which the
  module imports and its `tests` module does not.
- **Cause**: nothing compiles on the machine where it was written. The
  third run started before the first two had been read.
- **Bug**: none.
- **Follow-up**: mended.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-31, two tests that hold the old numbers, slip

- **Check**: the interface tests on `on-ci.yml`, run 52996960182, and
  `test-ui` of `ci.yml`, run 52996958556.
- **Change under test**: the same.
- **What failed**: `a_tab_says_what_is_unread_in_its_room` wants the dot
  at `all` that D1145 makes a number, and
  `an_automation_session_posts_nothing` counted a notification from
  before the session chose to withhold them.
- **Cause**: the first was not looked for, the second miscounted when
  the change to it was made.
- **Bug**: none.
- **Follow-up**: both mended.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2027-01-01, cargo deny on zbus 5.19.2, 6.10.0 and zgvariant 2.0.0, upstream

- **Check**: `cargo deny` in the `clippy` job 164604770990 of a landing.
- **Change under test**: the colour of unread counts (D1146), which
  changes no manifest.
- **What failed**: RUSTSEC-2026-0751 and RUSTSEC-2026-0752, both of
  2026-12-31.
- **Cause**: the advisory database gained both after master's last run;
  the defects are upstream.
- **Bug**: B1433 in the [bug ledger](bug-ledger.md).
- **Follow-up**: `zbus` to 5.19.3 and 6.12.0 and `zgvariant` to 2.1.0,
  with what they need, by
  `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow` on these three updates
  alone. Entries that the resolver re-pointed for other reasons were put
  back.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2027-01-01, a test that fills one of two lists of rooms, slip

- **Check**: the interface tests on `on-ci.yml`, run 53153558195.
- **Change under test**: counts in the colour of the unread dot (D1146).
- **What failed**: `a_count_without_a_mention_has_the_dot_s_colour`,
  which is new, set a room's counts in the account's list, and the rows
  are drawn from the shown tab's.
- **Cause**: the helper it borrows serves a test that looks only at the
  rail.
- **Bug**: none.
- **Follow-up**: the test fills both. The run before, 53145893408, was
  cancelled after an hour without an end and left no log; the same tests
  took 10 minutes when started again, so nothing is known to be wrong.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2027-01-02, a test of the wheel presses a section that lies below the window's edge, slip

- **Check**: `a_notch_scrolls_the_settings_as_far_as_a_room`, in
  `cargo nextest run -p kyubi-ui` on a merge of two features.
- **Change under test**: D1192's headings in the list of sections,
  merged with the test of D1310, which pressed "Mouse" there.
- **What failed**: no entry of that name was drawn: the section's name
  is `controls.mouse` now, and with the headings above it the entry lies
  below the edge of a test's window.
- **Cause**: each side was right by itself. The first repair changed the
  name alone.
- **Bug**: none.
- **Follow-up**: the test presses a section near the top.
- **Model**: Claude Opus 5.6.

### 2027-01-01, a desktop test holds the old label of a room, slip

- **Check**: `gui-linux` of `ci-e2e.yml` and `gui-windows` of
  `ci-windows.yml`, runs 53005966453, 53005966653, 53161821215 and
  53161821132, on master.
- **Change under test**: numbers that follow the room's level (D1145).
- **What failed**:
  `with_the_notifier_the_content_levels_and_do_not_disturb_hold_and_labels_read`
  makes a room's label from the snapshot by the rule before D1145, and
  waited for "unread" where it reads "4 unread".
- **Cause**: the search for tests that hold the old rule left out
  `kyubi-e2e`, whose runs no landing waits for. The notice after the
  landing came before those runs had ended.
- **Bug**: none.
- **Follow-up**: the test goes by the count too.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2026-12-31, `a_space_invitation_shares_the_history_of_its_rooms` timed out once, open

- **Check**: `e2e` of `ci-e2e.yml`, run 53005966453, on master.
- **Change under test**: the same, which doesn't touch the sharing of
  history.
- **What failed**: "timed out waiting for the second room to be read",
  after 161 seconds, as the last of 59 tests.
- **Cause**: not found. It passed on the next master, run 53161821215.
- **Bug**: none known.
- **Follow-up**: it came back once; see the entry of 2027-01-02.
- **Model**: Claude Opus 5.6 in T3 Code.

### 2027-01-01, three new tests of fetching member lists, slip

- **Check**: `cargo nextest` of `kyubi-ui` and `kyubi-matrix`.
- **Change under test**: fetching member lists as a task (D1270).
- **What failed**: `a_cancel_ends_the_fetch`,
  `what_failed_is_fetched_again_from_tasks` and
  `a_failure_ends_one_room_and_a_cancel_the_run`.
- **Cause**: the first two named no task, which means the row selected
  in Tasks, and Tasks was not open. The third took a 500 for a refusal,
  and matrix-sdk asks again after one.
- **Bug**: none.
- **Follow-up**: they name the task, and the homeserver answers 403.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, a property test of the map forgets the account filter, wrong check

- **Check**: `graph_invariants_hold_for_random_inputs` of `kyubi-matrix`
  in a cloud container.
- **Change under test**: the merge of the map's live view with the
  restructured settings, which changes nothing that the test reads.
- **What failed**: the check that a person who is kept stays on the map
  (D1273). It had passed about ten times with other random inputs.
- **Cause**: the test took everybody for visible whom any account of the
  profile sees. With a filter on one account only the people whom that
  account sees are shown (NM-6), and the map did that right.
- **Bug**: none.
- **Follow-up**: the test heeds the filter, and passed once with 20,000
  inputs in place of 128.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, clippy on two features of the map merged, slip

- **Check**: `cargo clippy` of `kyubi-matrix` in a cloud container.
- **Change under test**: what was fetched (D1271) and the members that
  are kept (D1282), which each gave the map's reading one more argument.
- **What failed**: `too_many_arguments` on `collect_at`, eight of seven.
- **Cause**: each feature had seven by itself.
- **Bug**: none.
- **Follow-up**: an `#[expect]` with its reason, as for other calls that
  take the parts of one job.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, a test goes by the order in which people were numbered, wrong check

- **Check**: the map's tests of `kyubi-matrix` in a cloud container.
- **Change under test**: members that are kept while the map is open
  (D1282).
- **What failed**: `what_is_known_of_members_follows_every_sync`, which
  is new, passed once and failed the next time. It listed names in the
  order of the people's numbers.
- **Cause**: the store names a room's members in no set order, and the
  numbers are given as they come.
- **Bug**: none.
- **Follow-up**: the test sorts the names, and passed 30 times in a row.
- **Model**: Claude Opus 5.6 in a Claude project.

### 2027-01-01, `a_faded_element_asks_the_theme` on the map's drawing, slip

- **Check**: the unit test of that name in `kyubi-ui`, in a cloud
  container, as part of the crate's whole suite.
- **Change under test**: the network map's drawing in passes (D1280,
  D1281).
- **What failed**: "`workspace/network_map/draw.rs` fades an element in
  every theme".
- **Cause**: the test reads the source for `t.fade(`, and the drawing,
  now a struct's methods, says `self.t.fade(`. What it draws was right.
- **Bug**: none.
- **Follow-up**: the drawing names the theme `t` where it fades. The
  map's own tests, which ran after each step, don't read the source.
- **Model**: Claude Opus 5.6 in a Claude project.

### 2027-01-02, clippy on the map's layers, slip

- **Check**: `cargo clippy --workspace --all-targets --all-features` in
  a cloud container.
- **Change under test**: a layer of its own for the rims (B1646).
- **What failed**: `semicolon_if_nothing_returned`, once.
- **Cause**: a closure that now has braces kept a last call without a
  semicolon.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in a Claude project.

### 2027-01-02, the map's pictures show it before its first step, wrong check

- **Check**: `network_map::pictures` in a cloud container, whose files a
  person looks at.
- **Change under test**: the map's looks and outlines after merging
  master.
- **What failed**: every picture had all rooms in one pile.
- **Cause**: the test told GPUI to move less, and the setting, which now
  reaches GPUI, told it otherwise. So the picture was of the frame
  before the first step.
- **Bug**: B1656, which that frame showed.
- **Follow-up**: the test sets the setting.
- **Model**: Claude Opus 5.6 in a Claude project.

### 2027-01-01, `every_lint_exception_is_a_sanctioned_site`, slip

- **Check**: `kyubi-e2e::it inventory::…`, in the whole suite on a cloud
  thread's own machine.
- **Change under test**: the recorder of freezes (D1160).
- **What failed**: two lifts of the ban on `thread::sleep` were not on
  the list: `stall_on_purpose` of `kyubi-automation`, and the wait for a
  signal's answer in `kyubi-platform`.
- **Cause**: the list was not thought of. The first is on it now; the
  second waits with `park_timeout` and needs no exception.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `a_cold_store_answers_once_its_room_list_is_complete`, flake

- **Check**: `kyubi-matrix::it saved_find::…`, in the same run.
- **Change under test**: the same, which doesn't touch `kyubi-matrix`.
- **What failed**: "asked before any answer": the list had been answered
  once.
- **Cause**: the test asks within 500 ms of the start, and a build was
  running beside the suite on four cores.
- **Bug**: none.
- **Follow-up**: none. Two tests of IPv6 failed in the same run because
  the machine has no IPv6.
- **Model**: none of this change's code.

### 2027-01-01, "Show in network map" in the menus and the palette, slip

- **Check**: the view tests of `kyubi-ui`, run whole before the landing
  (`context_menu_tests`, and eight parts of
  `palette_tests::every_entry_does_something`).
- **Change under test**: the ways from a room, a space and a person to
  their node of the network map (D1293).
- **What failed**: three tests list what a menu holds. The palette
  offered the two new entries where they could only refuse: in a dock,
  on a message without a sender, and before the account is connected.
- **Cause**: the tests run while working were chosen by the names
  "network_map", "keymap" and "palette" without the slow ones.
- **Bug**: none, it never landed.
- **Follow-up**: the entries are offered where they find something
  (`map_offers`), by the rule the actions themselves go by.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, `the_bars_field_covers_nothing_in_a_narrow_window`, bug

- **Check**: `kyubi-ui`'s `workspace::zoom_tests`, a view test, in a
  cloud thread's container.
- **Change under test**: the window bar has every dock's button in every
  profile (D1211).
- **What failed**: at 800 pixels the field ends where the privacy button
  has begun.
- **Cause**: what stays free beside the field was a fixed 240 pixels,
  less than the right end takes with all five buttons and the window's
  own. Before the change that needed a panel in every dock, which the
  test did not have.
- **Bug**: B1573.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `a_theme_with_gaps_is_arranged_too`, wrong check

- **Check**: `kyubi-ui`'s `workspace::walk_tests`, in a cloud thread's
  container.
- **Change under test**: the themes stand in a list that opens from one
  line, merged with a test that landed the same night.
- **What failed**: the theme had no gaps.
- **Cause**: the test pressed the place where the theme's button was,
  which is the list's head now.
- **Bug**: none.
- **Follow-up**: the test chooses the theme by its action.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, clippy on the theme file's tests, slip

- **Check**: `cargo clippy` of the workspace with warnings denied, in a
  cloud thread's container.
- **Change under test**: a theme's former names are read, and what is
  saved passes the schema (B1570).
- **What failed**: `ok_expect` and `zero_repeat_side_effects` in
  `kyubi-settings`' tests.
- **Cause**: clippy had run without `CARGO_BUILD_WARNINGS=deny` before,
  where warnings end with success.
- **Bug**: none.
- **Follow-up**: both are written otherwise.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, clippy on a new test of the Tor helper

- **Check**: `cargo clippy` in `tor/`, warnings denied, on a cloud
  thread's machine.
- **Change under test**: the helper tells which circuits an account's
  connections use (D1351).
- **What failed**: `clippy::assert_is_empty` on a test's
  `assert!(circuits.is_empty())`.
- **Cause**: the lint was not known to the author.
- **Bug**: none.
- **Follow-up**: the test compares with an empty list.
- **Model**: Claude Opus 5.6.

### 2027-01-01, the first runs of an account's Tor circuit in the window

- **Check**: `kyubi-ui`'s new view tests, `kyubi-settings`'
  `the_generated_schemas_are_pinned` and clippy, on a cloud thread's
  machine.
- **Change under test**: the Tor circuit on an account's page and
  `privacy.tor_circuit` (D1350).
- **What failed**: the view test of the setting, first because its
  account was not in the settings, then because a value that cannot be
  read, `7`, showed the relays' countries. The schema test, with
  `-p kyubi-settings` alone, on the order of every key. And clippy's
  `map_unwrap_or`.
- **Cause**: the setting was declared without `safe = "variants"`, so
  deriving `SafeOrder` alone had no effect and no safest value stood in.
  Keys keep their order only where `kyubi-ui` is built too.
- **Bug**: none landed.
- **Follow-up**: the setting has its order, and the view test holds the
  value that cannot be read. The snapshots are made with both crates
  named.
- **Model**: Claude Opus 5.6.

### 2027-01-01, `the_settings_editor_follows_the_zoom` holds that a zoom key writes to the profile, wrong check

- **Check**: a view test of `kyubi-ui`, on a cloud thread's machine.
- **Change under test**: the zoom keys change the zoom where it is set
  (D1311).
- **What failed**: no reset button was drawn on the zoom's row.
- **Cause**: the editor opens on the profile's values, and the test
  relied on the keys having written one there. They now write the
  application's.
- **Bug**: none.
- **Follow-up**: this entry's commit gives the profile a zoom of its
  own.
- **Model**: Claude Opus 5.6 in a Claude cloud thread.

### 2027-01-01, `a_notch_goes_as_far_as_in_a_browser` with the wheel's way taken from the window's text size, wrong change

- **Check**: a view test of `kyubi-ui`, on a cloud thread's machine.
- **Change under test**: the wheel scrolls further with everything that
  makes the text larger and not with the zoom alone (D1310).
- **What failed**: 100 pixels at a zoom of 150 %, not 150.
- **Cause**: the change read `Window::rem_size`, which gpui-component's
  `Root` sets in the app. A view test draws without a `Root`.
- **Bug**: none; the change had not been committed.
- **Follow-up**: this entry's commit reads the theme's text size, which
  `Root` takes too.
- **Model**: Claude Opus 5.6 in a Claude cloud thread.

### 2027-01-01, the test of the HTTP/2 pings did not compile, slip

- **Check**: type check of the tests of `kyubi-net`, run in a cloud
  thread.
- **Change under test**: the pings of D1170.
- **What failed**: "no method named `start_paused` found for struct
  `tokio::runtime::Builder`".
- **Cause**: `start_paused` needs tokio's feature `test-util`, which
  `kyubi-net` did not ask for. `kyubi-matrix` has it through matrix-sdk.
- **Bug**: none.
- **Follow-up**: the feature, for the tests alone.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, the tests of the HTTP/2 pings built clients of their own, slip

- **Check**: `clippy` and the inventory test of `check.yml`, run
  53207147761, and the `mock` tier in a cloud thread.
- **Change under test**: the pings of D1170.
- **What failed**: `constructors_appear_only_at_sanctioned_sites` and
  clippy's `disallowed_methods` named `kyubi-net`'s `pings.rs`.
- **Cause**: the tests called `reqwest::Client::builder` there.
- **Bug**: none; no shipped code did.
- **Follow-up**: the tests take their builder from `lib.rs`, the one
  file that may name it. The function is listed as a site of the tests;
  the first repair forgot that, and
  `every_lint_exception_is_a_sanctioned_site` failed.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-31, the nightly macOS run got no machine, environment

- **Check**: `ci-macos.yml`, nightly, run 52897759137.
- **Change under test**: `master` of that night.
- **What failed**: both jobs ended without a step: GitHub had no macOS
  runner for them.
- **Cause**: GitHub's capacity. It says nothing of the code.
- **Bug**: none.
- **Follow-up**: none.
- **Model**: none.

### 2027-01-01, `ci-macos` does not build, slip

- **Check**: `ci-macos.yml`, nightly, run 53085537865, clippy and test.
- **Change under test**: `master` of that night.
- **What failed**: clippy's `default_constructed_unit_structs` for
  `Place::default()` in `kyubi-ui`'s `taskbar.rs`, and two fields of
  `Wants` in `kyubi`'s `links.rs` that are never read. Warnings are
  errors there.
- **Cause**: both are so on macOS alone, where the taskbar's place holds
  nothing and no pass registers link types yet. No other job builds for
  macOS.
- **Bug**: none.
- **Follow-up**: mended in this entry's commit.
- **Model**: not known.

### 2027-01-01, 106 tests on macOS, wrong check and bug

- **Check**: `ci-macos.yml` started by hand, run 53201570077, job
  164749686165, with warnings allowed: 106 of 5,891 tests failed.
- **Change under test**: the two slips above, mended. No macOS run had
  got as far as the tests since the repository was made anew.
- **What failed**: 95 tests of `kyubi-ui`, 10 of `kyubi-platform` and
  one of `kyubi`.
- **Cause**: most tests of `kyubi-ui` press `ctrl-` where the binding is
  `secondary-`, which is Command there, or expect keys and a corner of
  the window that macOS has otherwise. One test of `kyubi-platform` is
  about desktop entries, which macOS has not. The others found five
  bugs.
- **Bug**: B1540, B1541, B1542, B1543, B1544.
- **Follow-up**: this entry's commit. The tests press `secondary-`, and
  [gpui.md](implementation/gpui.md#testing) says so.
- **Model**: several.

### 2027-01-01, the shortcut of app-install has no name, bug

- **Check**: a run of `menu_entry` of `scripts/app-install.py` on
  `on-ci.yml`, Windows, run 53207155157, and a look at the shortcut's
  `System.AppUserModel.ID`.
- **Change under test**: the entry in the menu of the taskbar's icon
  (D1341).
- **What failed**: the ID was empty. The run itself passed.
- **Cause**: PowerShell takes a script on its standard input line by
  line, and the call after the C# text was never made.
- **Bug**: B1702.
- **Follow-up**: the script is given whole. Run 53210211604 reads
  `Kyubi` from the shortcut and from `Get-StartApps`.
- **Model**: Claude Opus 5.6.

### 2027-01-01, opening an inbox entry whose message has no line, bug

- **Check**: the view test
  `opening_it_without_its_line_selects_the_message_after`, in a cloud
  container.
- **Change under test**: tests alone, for what the inbox's entries of
  deleted messages (D1081) open at.
- **What failed**: with `timeline.show_deleted_messages` at `none`
  nothing was selected, and the status bar said "That message could not
  be shown".
- **Cause**: the way to a message ends without one where the selection
  may not rest on its row. An earlier draft of the test passed: it
  opened the entry while the line was still drawn, and the change of the
  setting moved the selection.
- **Bug**: B1510.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, the build of `kyubi-ui`'s tests on Windows, slip

- **Check**: `on-ci.yml` on Windows, run 53216703206.
- **Change under test**: formatted copies and pastes (D1330 to D1332).
- **What failed**: `unnecessary qualification` in `clipboard.rs`, in a
  function that only Windows and macOS compile.
- **Cause**: a new `use` of the module made the longer path needless.
  Linux doesn't compile the line.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, clippy on `kyubi-ui`, slip

- **Check**: `cargo clippy -p kyubi-ui --all-targets`, in a cloud
  container.
- **Change under test**: the same.
- **What failed**: `cfg_not_test` in `clipboard.rs`, and
  `match_same_arms` and `map_unwrap_or` in `edit_source/pasted.rs`.
- **Cause**: clippy had not been run on the change before.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, the clipboard read back on X11 and Wayland, wrong check

- **Check**: `secret_clipboard::readback_tests` on `on-ci.yml` on Linux,
  run 53216700521.
- **Change under test**: the same. It adds two tests to the one there
  was.
- **What failed**: all three under Xvfb and two of three under sway:
  another test's copy was read, or a copy was refused.
- **Cause**: nextest runs them side by side, and the system has one
  clipboard. In a cloud container the last read of
  `kyubi_reads_its_own_html` failed too, as Xvfb starts over when its
  last client leaves.
- **Bug**: none.
- **Follow-up**: this entry's commit: a test group lets one run at a
  time, and CI starts Xvfb with `-noreset`.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `no_other_gesture_pastes_unasked`, wrong check

- **Check**: view test of `kyubi-ui`, after merging `origin/master`.
- **Change under test**: the composer's menu entry "Paste as plain text"
  (D1331), written while the test was written on another branch.
- **What failed**: the test wants no entry that pastes.
- **Cause**: there is one now. It goes through the same question.
- **Bug**: none.
- **Follow-up**: the test presses the entry and wants the question.
- **Model**: Claude Opus 5.6.

### 2027-01-02, the documentation of `kyubi-ui`, slip

- **Check**: `cargo doc` in `just clippy`, in `ci-macos.yml`, run
  53229069893.
- **Change under test**: formatted copies (D1332).
- **What failed**: the public documentation of `secret_clipboard` links
  to its private `html`.
- **Cause**: clippy had been run by itself, without the documentation.
- **Bug**: none.
- **Follow-up**: no link; the documentation builds.
- **Model**: Claude Opus 5.6.

### 2027-01-02, the build of `kyubi-ui` on macOS, slip

- **Check**: `test` and `clippy` of `ci-macos.yml`, run 53216705738.
- **Change under test**: the same.
- **What failed**: the needless path of the Windows entry above, a
  function that nothing but tests used there, and clippy's
  `unnecessary_wraps` and `no_effect_underscore_binding` in
  `secret_clipboard.rs`. Two warnings in `taskbar.rs` are older than the
  change.
- **Cause**: code that Linux compiles in another form.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, a formatted copy read back on Windows, wrong check

- **Check**: `secret_clipboard::readback_tests::readback_windows` on
  `on-ci.yml`, run 53220242345.
- **Change under test**: the same.
- **What failed**: the HTML that PowerShell read had each byte of the
  "ö" as a letter of its own. Header, offsets and text were right.
- **Cause**: Windows PowerShell's .NET Framework decodes the format,
  which is UTF-8 by its definition, in the system's encoding.
- **Bug**: none.
- **Follow-up**: this entry's commit: the test undoes that.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `readers::the_readers_stand_on_the_last_line`, slip

- **Check**: the new view test, on its first run in a cloud container.
- **Change under test**: the readers on a message's last line (D1400).
- **What failed**: "the reactions": nothing was drawn under the name the
  test looked for.
- **Cause**: the test took a reaction's accessibility ID for its debug
  selector, and a reaction had no selector.
- **Bug**: none in Kyubi.
- **Follow-up**: this entry's commit gives a reaction one.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, clippy on the readers' branch after a merge, slip

- **Check**: clippy of the workspace, in a cloud container.
- **Change under test**: D1400 with the newest `origin/master` merged
  in, which went without a conflict in the code.
- **What failed**: a new view test named the field `others` of a
  reaction, which master had renamed to `people`.
- **Cause**: two features, one field; text that merges need not compile.
- **Bug**: none in Kyubi.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, a test of the homeserver's small copy disagrees with the core, real

- **Check**: `limits_rules::a_small_copy_of_the_server_stays_small` of
  `kyubi-matrix`, a new property test, on a cloud machine.
- **Change under test**: the limits of received media as settings
  (D1202).
- **What failed**: with `auto_mb` over 8 the core accepted more than 8
  MB for the homeserver's small copy of a picture, which D1202 rules
  out.
- **Cause**: the specification left that half sentence out. The fetcher
  refuses such a body, so nobody would have met it. The test was first
  made to fit the core, until the verus-auditor named the same gap.
- **Bug**: none that showed; the finding is in the verification ledger.
- **Follow-up**: the core holds the 8 MB itself, and the test says what
  D1202 says.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, two tests of whole crates on a cloud thread's machine, environment

- **Check**: all tests of `kyubi-settings` and of `kyubi-matrix`, one
  crate at a time, as "Cloud threads" in
  [testing-and-automation.md](testing-and-automation.md#cloud-threads)
  asks for before a landing.
- **Change under test**: the reasons in two log events (B1500).
- **What failed**: `schema::the_generated_schemas_are_pinned`, 1 of 287,
  and `restore::each_account_keeps_to_ipv4_by_its_own_setting`, 1 of
  1,777.
- **Cause**: neither is about the change. Built alone, `kyubi-settings`
  sorts the keys of its schemas, as in the entry "the pinned protocol
  schema after a build of one crate". And the machine has no IPv6, whose
  loopback address the second test opens.
- **Bug**: none.
- **Follow-up**: the first passes with
  `--features serde_json/preserve_order,schemars/preserve_order`. The
  second is left to CI.
- **Model**: Claude Opus 5.6, in a cloud thread.

### 2027-01-01, `readers::a_form_that_is_not_taken_back_is_shown_again` expects nobody's name, wrong check

- **Check**: an integration test of `kyubi-matrix`, run with the whole
  crate's on a cloud thread's machine before the landing.
- **Change under test**: a reaction's people hold the account itself too
  (D1230).
- **What failed**: it waited 30 seconds for the account's own reaction
  with an empty list of people, where the list now has the account's
  name.
- **Cause**: two of the file's three tests of that list were changed
  with the code and this one was overlooked.
- **Bug**: none.
- **Follow-up**: it expects the name, in this entry's commit.
- **Model**: Claude Opus 5.6 in a Claude cloud thread.

### 2027-01-01, a thread's latest reply taken by value, slip

- **Check**: `cargo clippy` of the workspace, run by another agent on
  the commit of a landing that held this change.
- **Change under test**: a thread's latest reply as a quote's line
  (D1250).
- **What failed**: `clippy::needless_pass_by_value` on the argument of
  `Quotes::latest_reply`.
- **Cause**: the author had run clippy by hand before the landing and
  read its exit code, which is 0 with warnings unless
  `CARGO_BUILD_WARNINGS` is `deny`, as `just` and CI set it.
- **Bug**: none.
- **Follow-up**: the type is `Copy`, as it only borrows.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, a core method that returns its own type, slip

- **Check**: clippy of `kyubi-core` in `just check`.
- **Change under test**: one run at a time, component 211 (D1274).
- **What failed**: `return_self_not_must_use`, on `Reruns::closed`.
- **Cause**: the module was proved on its own and the tests of
  `kyubi-ui` ran, but clippy had not.
- **Bug**: none.
- **Follow-up**: the attribute.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `a_faded_element_asks_the_theme` on lines between people, slip

- **Check**: the same unit test, in a cloud container, as part of the
  crate's whole suite.
- **Change under test**: direct chats as lines between people (D1291).
- **What failed**: "`workspace/network_map/draw.rs` fades an element in
  every theme".
- **Cause**: the test also takes a colour whose name ends in `d` for an
  element, and the line's is `text_muted`. Lines have their own
  strengths in high contrast, so what it draws was right.
- **Bug**: none.
- **Follow-up**: the colour has a name of its own where the line is
  drawn.
- **Model**: Claude Opus 5.6 in a Claude project.

### 2027-01-02, three tests on the map's looks and arrow keys, slip

- **Check**: `a_faded_element_asks_the_theme` (unit),
  `an_action_not_offered_is_reached_otherwise` (palette) and
  `graph_edges_dual_modes_and_account_filtering` (view) in `kyubi-ui`,
  in a cloud container, among 204 tests chosen for the change.
- **Change under test**: looks of nodes, replies and mentions as lines,
  arrow keys on the network map (D1294 to D1296).
- **What failed**: a colour named `ground` was taken for an element
  again; `StepNext` and `StepPrev` lost their Standard keys to the
  arrows and were on no list of actions without one; the last expected
  arrows of spaces counted while arrows are switched off.
- **Cause**: as in the entry above; the keys moved and the list did not;
  the snapshot now counts only what is drawn.
- **Bug**: none.
- **Follow-up**: another name for the colour, the two actions on the
  list, and the test's numbers, all in the commit of the change.
- **Model**: Claude Opus 5.6 in a Claude project.

### 2026-12-27, the random walk picks a theme with gaps, wrong check

- **Check**: `walk_tests::the_workspace_holds_under_a_random_walk` of
  `kyubi-ui`, run with other seeds than CI's.
- **Change under test**: none; it was tried on `master`.
- **What failed**: "arrangement: the centre has 296 to 1400, and its
  groups Some((304.0, 1392.0))", after a press in the theme editor.
- **Cause**: the press chose Floating Cards, whose panels lie 8 pixels
  apart and from the window's edges. The rule wanted the groups to reach
  the edges of the centre.
- **Bug**: none.
- **Follow-up**: the rule leaves the theme's gap at both ends.
  `walk_tests::a_theme_with_gaps_is_arranged_too` replays the steps, and
  failed with the same numbers before.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, `is_ok` in an `assert!` of a new test, slip

- **Check**: the `clippy` job of `check.yml`, run 53208747770.
- **Change under test**: a video always needs a confirmation (AT-30 and
  AT-31), with its tests in `kyubi-media`.
- **What failed**: `clippy::assertions_on_result_states`, on the last
  line of `a_video_is_never_permitted_without_a_confirmation`. The same
  test passed in run 53208750386.
- **Cause**: the lint is on for tests too, and nothing compiles before
  CI.
- **Bug**: none.
- **Follow-up**: the test compares the answer with `Ok(())`.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, `stored_avatars_keep_to_the_order_and_the_limit`, wrong check

- **Check**: integration test of `kyubi-matrix`, run in a cloud thread.
- **Change under test**: stored avatars keep to the order and the limit
  of D1155 (B1461). The test is new with it.
- **What failed**: the homeserver was asked for 236 avatars that the
  store was to have.
- **Cause**: the test's client kept its media in the SDK's store in
  memory, which did not have them all any more.
- **Bug**: none.
- **Follow-up**: the test uses the stores on disk that kyubi gives an
  account.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, clippy on the avatars' queue, slip

- **Check**: `cargo clippy` of the workspace with warnings denied, in a
  cloud thread.
- **Change under test**: the proved queue of avatars and the window's
  side of it (D1155).
- **What failed**: six warnings in `kyubi-core::avatar_queue`
  (`should_implement_trait`, `single_match_else`,
  `semicolon_if_nothing_returned`, `collapsible_if`, twice `ptr_arg`)
  and one in `kyubi-ui` (`wrong_self_convention`).
- **Cause**: the module had been through Verus and `verusfmt` only.
- **Bug**: none.
- **Follow-up**: mended, two of them expected with a reason; the module
  was proved again.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2026-12-23, clippy on the proof of the recently run commands, slip

- **Check**: `cargo clippy -p kyubi-core`, in a cloud container, after
  the module had verified.
- **Change under test**: the bodies of `recent.rs` (component 100).
- **What failed**: `semicolon_if_nothing_returned`, on a `proof` block
  that stood last in an `if` of an exec function.
- **Cause**: the prover ran clippy once, when the proof was done.
- **Bug**: none.
- **Follow-up**: the lemma is called before the push and not after it;
  the module verified again.
- **Model**: `claude-opus-5-6`, as the verus-prover, in Claude Code.

### 2027-01-02, the pinned settings schemas with a delay of the key list, slip

- **Check**: `kyubi-settings::it`
  `schema::the_generated_schemas_are_pinned`, on a cloud thread's own
  machine.
- **Change under test**: `controls.keyboard.which_key_delay` (B686), put
  into the new settings structure (D1190).
- **What failed**: the three pinned schemas had the setting in another
  place of the list.
- **Cause**: they had been merged by hand.
- **Bug**: none.
- **Follow-up**: the program wrote them (`INSTA_UPDATE=always`); the
  test passes.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2027-01-02, `keys_left_waiting_are_dropped` in a landing, wrong check

- **Check**: `kyubi-automation`'s
  `copy_tests::keys_left_waiting_are_dropped`, in the landing of several
  features; another thread saw it on its own machine first.
- **Change under test**: a list of pending keys with nothing in it is
  not shown (B686).
- **What failed**: "f8 waits". The test's longer binding, `f8 f7`, had
  an action nothing handles, so its list was empty and only an empty
  overlay had held the sequence. Without it GPUI runs the shorter
  binding after its second, as it should.
- **Cause**: the test counted on the empty overlay. It was not run
  before the landing was asked for: `kyubi-automation` depends on
  `kyubi-ui`, and only the crates the change touches had been tested.
- **Bug**: none.
- **Follow-up**: the test's longer action has a handler. Every crate of
  the workspace was tested before the next request.
- **Model**: `claude-opus-5-6`, in Claude Code.

### 2027-01-02, clippy on the permit for the same file, slip

- **Check**: `cargo clippy` of the workspace with warnings denied, in a
  cloud thread.
- **Change under test**: forwarding an encrypted file as it is (D1372).
- **What failed**: one warning in `kyubi-core::same_file`
  (`wrong_self_convention`): a function called `is_for` took the permit
  by value.
- **Cause**: the module had been through Verus and `verusfmt` only.
- **Bug**: none.
- **Follow-up**: it is called `permits` now.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, three tests of `file_facts` with what a message says of its file, wrong check

- **Check**: integration tests of `kyubi-matrix`, run in a cloud thread:
  `a_picture_deleted_where_it_is_drawn_is_not_downloaded`,
  `after_a_stop_the_rooms_setting_decides_for_a_drawn_message` and
  `only_another_check_tries_a_failed_picture_again`.
- **Change under test**: forwarding an encrypted file as it is (D1372),
  which keeps what the message says of its file with the file.
- **What failed**: a picture of a posted message counted as another than
  the one drawn.
- **Cause**: the tests name the drawn picture by a file they make
  themselves, which said nothing of its type and size, unlike the
  message. A file's key stands for both now, so the two differed. In
  Kyubi both come from the message.
- **Bug**: none.
- **Follow-up**: the tests' file says what the message says.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, the inventory's row of a file forwarded as it is, slip

- **Check**: `kyubi-e2e`'s `inventory_rows_name_code_that_exists`, run
  in a cloud thread.
- **Change under test**: forwarding an encrypted file as it is (D1372).
- **What failed**: a row of the egress inventory named a module where it
  has to name functions.
- **Cause**: as said.
- **Bug**: none.
- **Follow-up**: the row names the function alone.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, the revised clean-up spec without Verus, slip

- **Check**: clippy on `kyubi-core` (`cargo clippy --all-targets`), on
  the cloud machine.
- **Change under test**: the second frozen spec of component 209, before
  its commit.
- **What failed**: `RangeModel` was not found in `cleanup.rs`.
- **Cause**: it was imported for Verus alone (`verus_only`), but a
  `ghost struct` and the types of its fields stay in a build without
  Verus. Verus itself had taken the file.
- **Bug**: none.
- **Follow-up**: the import is unconditional, in the same commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, clippy over every target of the workspace, slip

- **Check**: clippy with warnings denied, on a cloud thread's own
  machine before the landing.
- **Change under test**: the recorder of freezes (D1160).
- **What failed**: six remarks of style, five of them in tests: an
  `assert!` of emptiness, a closure that is a method, `map` before
  `unwrap_or_default`, `any` for `contains`.
- **Cause**: clippy had run on the crates' libraries and programs alone,
  not on their tests.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `what_can_be_gone_to_is_offered_by_name`, slip

- **Check**: a view test of `kyubi-ui`, in the whole suite on a cloud
  thread's own machine.
- **Change under test**: the list of reports (D1160).
- **What failed**: the test lists every entry that starts with "Show
  the", and the list's own entry was new.
- **Cause**: only the palette's tests of actions had run on the change.
- **Bug**: none.
- **Follow-up**: this entry's commit adds the entry to the test.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, clippy on the picture of a Tor circuit, merge

- **Check**: `cargo clippy` of the workspace with warnings denied, in a
  cloud thread, after a merge of `origin/master`.
- **Change under test**: the picture of an account's Tor circuit
  (D1350).
- **What failed**: `clippy::disallowed_methods` on `.border_1()` for the
  dot of a relay.
- **Cause**: master had taken that method away (D1133) while the picture
  was made.
- **Bug**: none.
- **Follow-up**: the dot's line is a `MARK`.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `a_space_invitation_shares_the_history_of_its_rooms` timed out again, bug

- **Check**: `e2e` of `ci-e2e.yml`, run 53214086035, on master, as in
  run 53005966453. Seven other runs since 2026-12-31 passed, the newest
  master's (53221689634) among them.
- **Change under test**: none that touches the sharing of history.
- **What failed**: "timed out waiting for the second room to be read",
  after 162 seconds.
- **Cause**: not proved, since CI keeps no log of the accounts. More
  than 200 repeats in a cloud thread passed, with delays of the network
  and inside the task, under load and beside the rest of the tier. What
  gives exactly this failure is one broken connection while the file
  with the second room's keys is fetched, which was not tried again.
- **Bug**: B1498.
- **Follow-up**: the file is fetched again, and the test passes with
  that connection cut. A step of `e2ee.rs` that times out now says how
  many rows the open rooms show, how many are locked, and where their
  offers stand. If it comes back, that tells a failed fetch from a
  message that never came to the timeline.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `a_space_invitation_shares_the_history_of_its_rooms` waits for a message that was sent, wrong check

- **Check**: the same test in a cloud thread, through a proxy that holds
  each piece back for up to half a second: 10 of 16 rounds.
- **Change under test**: none.
- **What failed**: "timed out waiting for the message to be sent".
- **Cause**: the helper waited for `SendState::Sent`. Where a sync
  brings the message before the send is answered, its row goes from
  `Sending` to `Remote` and never is `Sent`.
- **Bug**: none.
- **Follow-up**: the four places that wait for a sent message in
  `e2ee.rs` and `e2ee_mock.rs` take either. 12 of 12 rounds passed.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, clippy on a helper of the sync tests, slip

- **Check**: `just check` in a cloud thread.
- **Change under test**: direct chats drawn as their person (D1380).
- **What failed**: `map_unwrap_or` in
  `crates/kyubi-matrix/tests/latest_names.rs`.
- **Cause**: the helper was written after clippy had last run.
- **Bug**: none.
- **Follow-up**: mended as clippy says.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-01, the first rule for a room's number was one short in a random world, slip

- **Check**: `every_number_agrees_with_the_inbox`, a new property test
  of `kyubi-ui`, in a cloud thread.
- **Change under test**: one rule for a room's number (D1240).
- **What failed**: world 4. A room set to mentions had a mention that
  was counted and not heard, and a message with a keyword that was heard
  and is in no count of mentions. The number was 1 in place of 2, and 2
  in place of 3 with one in a thread.
- **Cause**: the core took the larger of what is counted and of all that
  was heard, as if both held the same messages. Verus had proved that.
- **Bug**: none, since it never landed.
- **Follow-up**: mentions are compared with mentions, and what no count
  holds comes on top (HN-2). The values of `lemma_hn2` have such a room.
- **Model**: Claude Opus 5.6.

### 2027-01-01, six tests held the old numbers, slip

- **Check**: the tests of `kyubi-ui`, in a cloud thread: five failed
  among those of the inbox, the marks, quiet hours and the taskbar, and
  one in the run of all.
- **Change under test**: the same.
- **What failed**: `a_mute_ends_by_itself`, three tests of the taskbar's
  icon and `what_waited_before_the_start_is_looked_for`. Each had
  messages arrive that no count held, and expected the count alone; one
  took a room for read whose count fell to 0 without a receipt. The
  sixth, `the_default_layout_is_pinned`, pins the snapshot, in which the
  account rail has two new fields.
- **Cause**: the change itself.
- **Bug**: none.
- **Follow-up**: the tests expect the messages that arrived too, and
  give the receipt that the homeserver would send.
- **Model**: Claude Opus 5.6.

### 2027-01-02, 22 notification tests had a store without the new setting, slip

- **Check**: `kyubi-matrix`'s `notify::facts`, in a cloud thread's own
  run.
- **Change under test**: `notifications.messages.follow_other_apps`
  (D1444).
- **What failed**: every test in which something was to notify. The
  tests' store answers from a table and panics for a key that it lacks.
- **Cause**: the account asks for one more setting, and the table did
  not have it. Two other stores of this kind answer every key.
- **Bug**: none.
- **Follow-up**: this entry's commit adds the key with its default.
- **Model**: Claude Opus 5.6.

### 2027-01-02, a job that Tasks did not run, caught

- **Check**: `only_tasks_steers_a_job` in the inventory test, run by
  another task on a shared landing's commit that held this branch.
- **Change under test**: looking further back in the rooms the inbox
  names (D1244), after the merge with `Workspace::run_job` (D1362).
- **What failed**: `look_rooms.rs` made its own two halves to steer the
  job and began the task itself.
- **Cause**: both were right on their own branch. After the merge only
  the tests that name the inbox were run here, not the inventory.
- **Bug**: none that reached a build.
- **Follow-up**: this entry's commit runs the look through `run_job`.
- **Model**: Claude Opus 5.6.

### 2027-01-02, clippy on a helper of the level dialog's test, slip

- **Check**: clippy over the workspace with all targets, run by another
  task on a shared landing's commit that held this branch.
- **Change under test**: what a choice of the level dialog says it means
  (D1444).
- **What failed**: `option_option` on a helper of the tests, which told
  a choice that isn't offered from one that says nothing.
- **Cause**: the landing was filed after `cargo check` and the tests,
  with clippy last run before this change.
- **Bug**: none.
- **Follow-up**: this entry's commit gives the helper one `Option`; no
  test needed the difference.
- **Model**: Claude Opus 5.6.

### 2027-01-02, the palette offered what was then refused, caught

- **Check**: `every_entry_does_something_from_the_navigator::part_2`, in
  a cloud thread's own run.
- **Change under test**: `notifications::SetLevel` with `other_app`
  (D1444).
- **What failed**: the palette listed "Notify in this room: as another
  app set it" for every room, and in one where no other app set anything
  it only led to a refusal.
- **Cause**: the window doesn't know of a room whether another app set a
  level for it; it asks the account when the dialog opens.
- **Bug**: none that reached a build.
- **Follow-up**: this entry's commit leaves the entry to the dialog,
  which offers it only where there is something to follow.
- **Model**: Claude Opus 5.6.

### 2027-01-02, clippy refuses a list taken by value, slip

- **Check**: `just clippy`, in a cloud thread's own run before the
  landing.
- **Change under test**: the entry that goes on to another account
  (IB-46).
- **What failed**: `needless_pass_by_value` on `handed_on`, which took
  the list whole and only read it.
- **Cause**: written like its neighbours, which change the list they are
  given.
- **Bug**: none.
- **Follow-up**: this entry's commit borrows the list; the module was
  verified again.
- **Model**: Claude Opus 5.6.

### 2027-01-02, five tests held what the inbox was before, slip

- **Check**: view and integration tests of `kyubi-ui` and
  `kyubi-matrix`, in the thread's own runs.
- **Change under test**: steps 2 to 5 of the plan for the inbox (D1244,
  D1247 to D1249).
- **What failed**: `marking_messages_read_leaves_them` and
  `everybody_who_asks_is_listed_once` counted and stepped over the tabs
  of before; `what_can_be_gone_to_is_offered_by_name` looked for the
  first tab's old title; `a_look_ends_once_the_user_reads_the_room`
  expected no failed request, and there was one.
  `a_mention_is_listed_under_the_account_it_mentions` expected a message
  that one account has read to be gone, though the other has not read it
  (B1604).
- **Cause**: all but the fourth were not changed with the behaviour. The
  fourth was right: a look that had nothing left to ask for was told as
  failed to whoever waited for it.
- **Bug**: none; none of it reached `master`.
- **Follow-up**: this entry's commit mends the tests and the answer.
- **Model**: Claude Opus 5.6.

### 2027-01-01, `a_cold_store_answers_once_its_room_list_is_complete`, wrong check

- **Check**: integration test of `kyubi-matrix`, in a cloud thread's own
  container while two other builds ran, twice in a row.
- **Change under test**: the servers that links name (D1320), which the
  test doesn't reach.
- **What failed**: "asked before any answer", 1 where 0 was expected.
- **Cause**: the test's server counts a request when it arrives, and
  holds the answer back for half a second. On a busy machine the first
  request arrives before the test asks its question.
- **Bug**: none.
- **Follow-up**: this entry's commit lets one request have arrived.
- **Model**: not known for the test.

### 2027-01-01, `each_account_keeps_to_ipv4_by_its_own_setting`, environment

- **Check**: integration test of `kyubi-matrix`, in the same run.
- **Change under test**: the same, which the test doesn't reach.
- **What failed**: "the loopback address is there", address family not
  supported.
- **Cause**: the cloud container has no IPv6.
- **Bug**: none.
- **Follow-up**: none; CI runs the test.
- **Model**: not known for the test.

### 2027-01-01, an import nobody uses, and a field that gave way to nothing, slip

- **Check**: clippy in `ci-macos.yml`, run 53212904135, job
  164785687997; and
  `zoom_tests::the_bars_field_covers_nothing_in_a_narrow_window`, in the
  thread's own test run.
- **Change under test**: the repair of the 106 tests above, and of
  B1544.
- **What failed**: `vim.rs` imported `MAC` and did not use it. And the
  window bar's field was 10 px wide in a window of 320 px, where the
  test wants 60.
- **Cause**: clippy had not been run again after the last edits, and
  only the test of the docks' buttons after the first repair of the bar.
- **Bug**: none; neither reached `master`.
- **Follow-up**: both mended.
- **Model**: Claude Opus 5.6.

### 2027-01-02, the map's reading of members after the move to matrix-sdk 0.21, slip

- **Check**: the type check of `kyubi-matrix`, in a cloud container,
  after a merge of `origin/master`.
- **Change under test**: members kept while the map is open (D1282),
  written for matrix-sdk 0.20.1, on a master that has 0.21.
- **What failed**: "expected tuple struct or tuple variant, found struct
  variant `RoomMembersUpdate::Partial`".
- **Cause**: 0.21 also says whether the power levels changed. The merge
  had no conflict, since nobody else touches that line.
- **Bug**: none.
- **Follow-up**: the variant's users are read by name. The map keeps
  nobody's power level, so the new flag changes nothing in it.
- **Model**: Claude Opus 5.6 in a Claude project.

### 2027-01-02, the map's tests after the merge with matrix-sdk 0.21, slip

- **Check**: the build of `kyubi-matrix`'s tests, and
  `every_kyubi_action_is_documented_buildable_and_reachable` in
  `kyubi-ui`, in a cloud container, among 282 chosen tests.
- **Change under test**: arrow keys and the search of the network map
  (D1296, D1297) on a master with matrix-sdk 0.21.
- **What failed**: `add_range` is gone from the builder of a sliding
  sync list, and the keyboard's way to `SelectNode` named two actions
  that have no key in the Standard preset any more.
- **Cause**: 0.21 has one range, set with `range`; the arrows took the
  keys of `StepNext` and `StepPrev`.
- **Bug**: none.
- **Follow-up**: both in the commit of this entry; the list names
  `StepTowards` and `FindNode` now.
- **Model**: Claude Opus 5.6 in a Claude project.

### 2027-01-02, clippy on the map's filters, looks and arrow keys, slip

- **Check**: clippy with warnings denied on the seven changed crates, in
  a cloud container.
- **Change under test**: D1290 to D1297.
- **What failed**: `kyubi-ctl` didn't compile, for five switches of the
  snapshot were given as texts; and pedantic remarks: casts that `From`
  does, an emptiness check by `assert!`, a long type, a hand-written
  `is_multiple_of`, and `ImageBuffer::save` in the pictures test, which
  is disallowed as it writes a picture to disk in the clear (D637).
- **Cause**: the tests chosen while writing left out `kyubi-ctl`, and
  clippy ran last.
- **Bug**: none.
- **Follow-up**: all repaired in the commit of this entry. The pictures
  test, which draws made-up rooms and runs only when asked for, writes
  its file with `std::fs`.
- **Model**: Claude Opus 5.6 in a Claude project.

### 2027-01-02, clippy on the list of kept people, slip

- **Check**: `cargo clippy` of the crates that hold the map, in a cloud
  thread.
- **Change under test**: everybody chosen in the network map is kept
  (D1298).
- **What failed**: `needless_range_loop` in
  `kyubi-core::network_map::people_sort`.
- **Cause**: a `for` over the places of a list, whose proof needs the
  place. Clippy reads the verified code as plain Rust.
- **Bug**: none.
- **Follow-up**: a `while` loop, as in the rest of the module, proved
  again.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, clippy on Windows in a landing, the network map's tests, slip

- **Check**: `clippy-windows` of a landing's CI run.
- **Change under test**: the filters, looks and outlines of the network
  map (D1290 to D1298).
- **What failed**: `scale.rs` used a function of `pictures.rs`, which is
  built on Linux alone, and the tests' root imported a type that only
  `pictures.rs` uses.
- **Cause**: a module behind `#[cfg(target_os = "linux")]`, and every
  check before the landing ran on Linux.
- **Bug**: none.
- **Follow-up**: what both files need is in `scale.rs`, and what one
  needs in itself. Checked with the module left out on Linux, and with
  clippy on a Windows runner, before the next landing.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, a closure for a method, and an `expect` beside an `Option`, slip

- **Check**: clippy in `just check`, in a cloud thread.
- **Change under test**: the tooltip of a room's latest message (D1404).
- **What failed**: `redundant_closure_for_method_calls` in
  `navigator_view.rs`, and `unwrap_in_result` in the helper of the new
  view test.
- **Cause**: the first clippy run over the change, after its tests.
- **Bug**: none; neither reached `master`.
- **Follow-up**: both mended.
- **Model**: Claude Opus 5.6.

### 2027-01-02, clippy on the tests of a file forwarded as it is, slip

- **Check**: `cargo clippy` of the workspace with warnings denied, in a
  cloud thread.
- **Change under test**: forwarding an encrypted file as it is (D1372).
- **What failed**: a lock held over an await point in a test of
  `kyubi-matrix` (`await_holding_lock`; it was dropped by hand before)
  and an `expect` in a fake of `kyubi-ui`'s that returns a `Result`.
- **Cause**: the run before had stopped at `kyubi-core`'s warning.
- **Bug**: none.
- **Follow-up**: both mended.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, the documentation build of a file forwarded as it is, slip

- **Check**: `cargo doc` of the workspace with warnings denied, in a
  cloud thread.
- **Change under test**: forwarding an encrypted file as it is (D1372).
- **What failed**: the module's comment in `kyubi-matrix` linked to a
  private function (`private_intra_doc_links`).
- **Cause**: as said.
- **Bug**: none.
- **Follow-up**: it is named without a link.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, an `if` inside an `if` in `vpn_exits`, slip

- **Check**: clippy on `kyubi-core` (`collapsible_if`), in the thread's
  own run.
- **Change under test**: the proved bodies of component 234.
- **What failed**: two nested conditions in `apart` that clippy wants as
  one.
- **Cause**: the body was written for Verus, and clippy ran only after
  the proof.
- **Bug**: none.
- **Follow-up**: one condition, proved again.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `the_settings_choose_the_country`, wrong test

- **Check**: a new test of `kyubi-matrix`, in the thread's own run.
- **Change under test**: the exits that forms and accounts hold (D1390).
- **What failed**: the second draw found no exit in the only country
  allowed.
- **Cause**: the test had not given back what its first form held, and
  an exit that a form holds is rightly offered to nobody else.
- **Bug**: none.
- **Follow-up**: the test releases the first exit.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `the_settings_say_when_an_exit_changes`, bug

- **Check**: a new test of `kyubi-ui`, in the thread's own run.
- **Change under test**: what an account's settings say of its VPN exit
  (D1390).
- **What failed**: with a country list that is none, the rules still
  allowed every country.
- **Cause**: the code asked only whether a safest value stands in for
  the one that was lost, which a list of countries does not have.
- **Bug**: B1767.
- **Follow-up**: it also asks `ContextStack::is_lost`.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `an_account_gets_another_exit`, wrong test

- **Check**: a new test of `kyubi-ui`, in the thread's own run.
- **Change under test**: "New exit" on an account's page (D1390).
- **What failed**: "timed out": the registry never had the new exit.
- **Cause**: the test's stand-in for an account's actor kept the command
  to stop and never answered it, and the exit is written once the actor
  has ended.
- **Bug**: none.
- **Follow-up**: the test drops what was sent, as an actor that ends
  does.
- **Model**: Claude Opus 5.6.

### 2027-01-02, the strict clippy run before landing the VPN exits, slip

- **Check**: clippy on the whole workspace with every feature, in the
  thread's own run.
- **Change under test**: the VPN exits (D1390, D1391).
- **What failed**: E0560 in `kyubi-leak-probe`, a field that its struct
  does not have; E0027 in `kyubi-ctl`, a pattern that missed two new
  fields; and five style lints (`map_unwrap_or`, `err_expect`,
  `manual_assert_eq`).
- **Cause**: until then only the crates being worked on had been
  compiled, and a field was added to a struct that looked alike.
- **Bug**: none, since nothing of it had landed.
- **Follow-up**: all mended.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `inventory_rows_name_code_that_exists`, slip

- **Check**: a test of `kyubi-e2e`, run by another thread on its own
  branch with the VPN exits merged in.
- **Change under test**: row 92 of the egress inventory (D1391).
- **What failed**: two of the row's code paths named a method by its
  type, and the test follows modules only, so it found no file.
- **Cause**: the row was written by hand, and the run before landing
  left out `kyubi-e2e`, whose inventory test reads the documents.
- **Bug**: none.
- **Follow-up**: both paths go by the module. The request to land was
  taken back until this was in.
- **Model**: Claude Opus 5.6.

### 2027-01-02, the pinned settings schemas after a merge, slip

- **Check**: the schema tests of `kyubi-settings`, run together with
  `kyubi-ui`.
- **Change under test**: the merge of master into the VPN exits.
- **What failed**: the four snapshots had been made again by a run of
  `kyubi-settings` alone, which orders the keys otherwise than the whole
  workspace's run.
- **Cause**: `serde_json` keeps the order of keys only where another
  crate asks for that feature, so what the test writes depends on the
  crates built beside it.
- **Bug**: none.
- **Follow-up**: made again beside `kyubi-ui`; against master they now
  only add lines.
- **Model**: Claude Opus 5.6.

### 2027-01-02, the bar's field at the largest zoom on Windows, test defect

- **Check**:
  `zoom_tests::the_bars_field_keeps_its_room_at_the_largest_zoom` on
  Windows, `on-ci.yml`, run 53235970290.
- **Change under test**: the looks of D1223 to D1225, which do not reach
  it.
- **What failed**: the field was 810 px wide, where 630 was expected.
- **Cause**: since every dock has its button (D1211) the right end of
  the bar takes more room. Beside the window's own buttons on Windows
  the field could no longer be centred in the test's window. No test of
  the workspace was built on Windows when that landed.
- **Bug**: none.
- **Follow-up**: the window is as wide as it takes, and the field may be
  wider than its least.
- **Model**: Claude Opus 5.6.

### 2027-01-02, a part taken in the editor changes once it is saved, caught

- **Check**: `library_tests::a_take_looks_the_same_once_it_is_saved`, in
  the thread's own test run.
- **Change under test**: a theme's `[from]` table and its saving
  (D1210).
- **What failed**: the shape taken from Floating Cards, which sets no
  line width, lost the width that the chosen theme sets as soon as it
  was saved. And a part taken from a theme that extends the chosen one
  was drawn otherwise in a new theme.
- **Cause**: `Library::taking` took Kyubi's own theme, which stands
  behind every other, for a part of the theme taken from, so that it
  seemed to set every value. The second is as it has to be: the editor
  draws the chosen theme with the take in its own file, which a new
  theme leaves alone.
- **Bug**: none on `master`.
- **Follow-up**: only themes that the one taken from names count, and
  the test leaves out the two pairs that have to differ.
- **Model**: Claude Opus 5.6.

### 2027-01-02, new tests of a message's row that looked at the wrong thing, slip

- **Check**: `a_messages_buttons_have_one_place`,
  `a_messages_box_is_in_its_middle` and
  `a_time_beside_a_message_keeps_its_place_in_a_wide_font`, each on its
  first runs in the thread's own container.
- **Change under test**: one place for a message's buttons and tick box
  (B1770, B1771, D1401), and the margin measured in the font (B1772).
- **What failed**: one took the time's box, which is as high as the
  message, for one line; one named a list that is not there; and one
  made three messages of three senders, where it wanted one run.
- **Cause**: the tests were written without reading what the selectors
  and the helper `sent_by` give.
- **Bug**: none in the app.
- **Follow-up**: all three corrected before they were committed.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `a_quote_stands_over_the_head_with_a_curve_from_the_avatar`, slip

- **Check**: view test of `kyubi-ui`, in the thread's own container.
- **Change under test**: a message's buttons in the middle of its first
  line (B1770, B1771).
- **What failed**: on a reply, buttons that name their keys reached 2.5
  px into the quote over the head.
- **Cause**: they are 11 px higher than the head's line, and a reply
  leaves 3 px over it. The change was first tested with messages that
  answer nothing.
- **Bug**: none; it had not landed.
- **Follow-up**: on a reply they start where the quote ends.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `the_lucide_icons_have_one_stroke`, slip

- **Check**: unit test of `kyubi-ui`, on a cloud thread's own machine.
- **Change under test**: one mark for a shield and a key (D1430), from
  two new icon files.
- **What failed**: the new icons kept their thickness whatever
  `appearance.icons.stroke` said.
- **Cause**: only files in `icons/lucide/` were given the thickness that
  was asked for, by their path.
- **Bug**: none; it had not landed.
- **Follow-up**: every icon whose lines are as thick as Lucide's gets
  it, wherever its file lies.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `a_messages_buttons_have_one_place`, wrong check

- **Check**: view test of `kyubi-ui`, in a run of the whole suite on a
  cloud thread's own machine.
- **Change under test**: equal sides of a message (D1430).
- **What failed**: after a click the message had no buttons.
- **Cause**: the test clicked 60 px from the message's edge, where the
  sender's avatar now is, which opens the person.
- **Bug**: none.
- **Follow-up**: it clicks beside the text.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `a_frozen_window_leaves_a_report_that_says_where_it_was`, wrong check

- **Check**: a desktop test of `kyubi-e2e`, run for the first time, on a
  cloud thread's own machine before the landing.
- **Change under test**: the recorder of freezes (D1160).
- **What failed**: "Not a directory": the report was there, and the test
  looked for the program that prints it below `kyubi-ctl` itself.
- **Cause**: the path was written from memory. The live trials had used
  a script of their own.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `no_reply_carries_planted_text_without_its_permit`, wrong check

- **Check**: the walk over planted text in `kyubi-automation`, in CI job
  `test` of landing run 53252784750, which held three features.
- **Change under test**: two settings without effect left the editor
  (B1553).
- **What failed**: "SETTING was never seen in clear".
- **Cause**: the test planted its setting's text in
  `accounts.names.device`, one of the two. What the editor doesn't list,
  no reply shows. The local runs before the landing had left out
  `kyubi-automation`.
- **Bug**: none.
- **Follow-up**: the text stands in `messages.reactions.quick` now. All
  tests of `kyubi-automation` pass with it. After a change to what the
  editor lists, they belong to the local run.
- **Model**: Claude Opus 5.6.

### 2027-01-02, two tests looked for a theme where the list had it, test defect

- **Check**: `walk_tests::a_theme_with_gaps_is_arranged_too` and
  `theme_editor_tests::a_theme_is_chosen_from_a_list`, in the thread's
  own test runs.
- **Change under test**: four more bundled themes (D1224).
- **What failed**: the first chose a theme without gaps, and the second
  found no Nord to press.
- **Cause**: the first, taken from a walk, pressed at a place of the
  window, and the list had moved on under it. In the second the longer
  list had pushed Nord out of what is drawn of it.
- **Bug**: none.
- **Follow-up**: the first chooses its theme by an action, as another
  change had it do meanwhile, and the second presses one near the list's
  start.
- **Model**: Claude Opus 5.6.

### 2027-01-02, clippy's findings in tests that were only built, real defect

- **Check**: `just clippy` of `on-ci.yml` on Windows, run 53235967627,
  on the thread's own branch.
- **Change under test**: a menu in a window of its own (D1225), and the
  pictures of every theme.
- **What failed**: eight `assert!`s on whether something is empty, and a
  picture that is saved to disk.
- **Cause**: the new tests had been built and run, and clippy had run
  only on what the app holds.
- **Bug**: none.
- **Follow-up**: lengths are compared, and the picture is put into bytes
  in memory first.
- **Model**: Claude Opus 5.6.

### 2027-01-02, packages tried with a newer commit's trials, wrong check

- **Check**: `try-linux` and `try-windows` of `packages.yml`,
  end-to-end, run 53227970913, jobs 164837521541 and 164837521528, on
  master.
- **Change under test**: the packages of 699e62d4e, the landing before
  the entry in the icon's menu (D1341).
- **What failed**: "the icon's menu cannot choose a profile" on all
  seven Linux systems, and "the menu of the icon does not lead to the
  list of profiles" on Windows.
- **Cause**: the packages came from 699e62d4e, and the trials from the
  newest master, d2e71901a, which had landed while the programs were
  built. Its trials look for the entry, which those packages do not have
  yet. A run that follows another workflow checks out the newest commit
  where no other is named.
- **Bug**: none in kyubi.
- **Follow-up**: both jobs check out the commit that the packages were
  made of, as the job that makes them does.
- **Model**: Claude Opus 5.6.

### 2027-01-02, tests that compiled on Linux alone, test defect

- **Check**: every Windows job that compiles tests in `ci-windows.yml`,
  run 53229419047, which runs after a landing.
- **Change under test**: the move to matrix-sdk 0.21 and what landed
  with it.
- **What failed**: `row.get(0)` in `kyubi-matrix`'s
  `tests/databases.rs`, "type annotations needed" (E0283).
- **Cause**: the row's type was left to be found from a `Vec<u8>` that
  it is collected into. On Windows `encode_unicode` is among the
  dependencies, which gives that vector two more types to be collected
  from.
- **Bug**: none; no code of the app.
- **Follow-up**: the type is named.
- **Model**: not known for the test.

### 2027-01-02, what a change names, test defects

- **Check**: unit tests of `kyubi-matrix` and `kyubi-ui`, as they were
  first run.
- **Change under test**: names in the lines of a room's changes (D1406
  to D1409).
- **What failed**: links to a person expected with `%40` and `%3A`,
  where the link has `@` and `:`; the servers of a link that was taken
  away, expected from after and not from before; "and 1 other", where
  the core names the last one; and the flag of encrypted state told in a
  room's history alone, which a homeserver tells as its state as well.
- **Cause**: the tests, each written from memory of another component's
  rule.
- **Bug**: none.
- **Follow-up**: the expectations are those of the components that
  decide.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `build (ubuntu-26.04, kyubi)` of `app.yml`, bug

- **Check**: CI job 164903537374 of run 53246564757, the app build of
  `master` at ec8008ebb.
- **Change under test**: none of its own; the script had passed in the
  builds before.
- **What failed**: the step that runs `.github/scripts/appimage-libs.sh`
  ended with exit code 141, 0.1 s after its start.
- **Cause**: `awk` left the pipe at its first match while `ldconfig` was
  still writing, and `pipefail` made that an error.
- **Bug**: [B1554](bug-ledger.md).
- **Follow-up**: `awk` reads to the end. Of the other scripts CI runs
  with `pipefail`, `orca-linux.sh` had the pattern too, and was changed.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `an_open_parenthesis_takes_no_selector_along`, bug

- **Check**: property test of component 232, `kyubi-media`, in a cloud
  thread's own container.
- **Change under test**: the cleaning of an SVG (D1375), before it
  landed.
- **What failed**: a made-up class name was in the cleaned file.
- **Cause**: `simplecss` reads a function up to the next `)`, over the
  end of its rule.
- **Bug**: [B1741](bug-ledger.md).
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `tf1_to_tf4_a_name_claims_before_a_type`, wrong check

- **Check**: unit test of `kyubi-ui`, run by the author of the property
  test above.
- **Change under test**: the same.
- **What failed**: `text_claim("md", "IMAGE/SVG+XML")` was a text, where
  the test has nothing.
- **Cause**: the test holds a list of its own, which had not got the
  type that TF-3 got.
- **Bug**: none.
- **Follow-up**: the list has it. The crate's other tests had not been
  run since.
- **Model**: Claude Opus 5.6.

### 2027-01-02, four tests and two builds of the SVG files, wrong check and slip

- **Check**: unit tests of `kyubi-media` and the build of `kyubi-ui`'s
  tests, in the same container.
- **Change under test**: the same.
- **What failed**: two of the change's own tests in `kyubi-media`, and
  the tests of `kyubi-ui`, which lacked two fields and a type.
- **Cause**: the tests, not the code: two expected what the design
  doesn't say, and others had not got the new fields.
- **Bug**: none.
- **Follow-up**: mended.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `an_svg_at_original_quality_has_a_small_picture_beside_it`, wrong check

- **Check**: integration test of `kyubi-matrix`, in a cloud thread's own
  container.
- **Change under test**: an SVG sent at original quality with a small
  picture beside it (D1375).
- **What failed**: no event was sent within a minute.
- **Cause**: the test's homeserver gave both uploads the same address,
  which no homeserver does, and matrix-sdk's send queue went no further.
  With an address for each the event goes out.
- **Bug**: none.
- **Follow-up**: the test's server gives each upload its own.
- **Model**: Claude Opus 5.6.

### 2027-01-02, clippy on the media limits, slip

- **Check**: `cargo clippy` of the workspace, in a cloud thread.
- **Change under test**: the size limits, the waiting processes and the
  packed SVG files of D1200 to D1202.
- **What failed**: eleven warnings: six `cast_lossless` in
  `kyubi-core::media_limits`, `unreachable_pub` in
  `kyubi-core::egress::preview`, and in tests `std::thread::sleep`
  twice, `assertions_on_result_states` and `manual_assert_eq`.
- **Cause**: an earlier run of the same lint ended well, and only its
  exit code was looked at. Without `CARGO_BUILD_WARNINGS=deny`, which CI
  sets, a warning does not change that.
- **Bug**: none.
- **Follow-up**: mended; the two modules were proved again, and the lint
  runs with warnings denied.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, two new view tests and a lint for D1205 to D1207, wrong check

- **Check**: `a_file_that_is_not_read_goes_only_after_it_is_confirmed`,
  `a_picture_is_as_large_as_the_setting_says`, and clippy on the
  workspace.
- **Change under test**: files that Kyubi can't read, and the size of
  pictures in messages.
- **What failed**: the first test wanted the dialog to hold back a send
  that is not confirmed. The second wanted a picture 480 pixels wide,
  and got 400. Clippy named `manual_assert_eq` in a test of
  `kyubi-media`.
- **Cause**: the account actor refuses such a send, not the dialog. And
  no picture is drawn larger than its event says it is, which was 400.
- **Bug**: none.
- **Follow-up**: both tests say what is meant, and the lint is mended.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `every_lint_exception_is_a_sanctioned_site` in a shared landing, slip

- **Check**: the test of that name in `kyubi-e2e`, on `ci/landing`.
- **Change under test**: the settings of D1200 to D1204, in one run with
  eight other features.
- **What failed**: two new uses of `std::thread::sleep` in a test of
  `kyubi-decoder` carried a lint exception and stood on no list.
- **Cause**: before the landing the tests of the changed crates had run.
  `kyubi-e2e` is none of them, and its `inventory` reads every source
  file.
- **Bug**: none.
- **Follow-up**: one function of the test waits, and it is listed. The
  tests of `kyubi-e2e` that need no server run before a request.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `fmt` of a landing of six features, slip

- **Check**: CI's `fmt` job on `ci/landing`.
- **Change under test**: the settings of D1200 to D1204, in one run with
  five other features.
- **What failed**: a call in `kyubi-matrix::account::previews` was not
  broken over lines as `rustfmt` wants it.
- **Cause**: the third argument that matrix-sdk 0.21 wants was added
  while the branch was fitted onto `master`, and the formatter did not
  run again after it.
- **Bug**: none.
- **Follow-up**: formatted. `just fmt-check` runs as the last step
  before a request.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, tests that state what a thread leaves out, feature branch

- **Check**: the tests of `kyubi-ui`, `kyubi-feature-threads` and
  `kyubi-feature-pins`.
- **Change under test**: a thread's messages take the actions of a
  room's (D1436).
- **What failed**: `the_message_keys_rest_while_something_waits` (a
  count of keys), `an_action_is_offered_wherever_a_key_runs_it`,
  `the_mouse_reacts_in_a_thread` (one button alone),
  `the_module_claims_its_actions_and_a_hidden_state_type` (pinning in a
  timeline alone),
  `every_action_and_binding_is_in_the_threads_namespace` (the key for
  writing in a thread is the core's now), and
  `the_notes_reach_the_status_line_and_the_snapshot_holds_no_identifier`.
- **Cause**: five stated what the change does away with. The second was
  right: the palette left out an entry in a composer where its key runs.
  The last was right too: with nothing selected, the message had other
  words than every other action's.
- **Bug**: none that landed.
- **Follow-up**: the five say what D1436 decided; the palette's entry
  and the words are mended.
- **Model**: Claude Opus 5.6.

### 2027-01-02, an answer to a deleted message of a thread, feature branch

- **Check**: a new test in `kyubi-matrix`'s `tests/file_replies.rs`.
- **Change under test**: an answer stays in its panel's thread (B1842).
- **What failed**: the answer was refused with `NoSuchRow`, where the
  test wanted it sent with the thread's root.
- **Cause**: the test. A deleted message leaves the thread's timeline,
  so only an answer on its way at that moment can name it.
- **Bug**: none.
- **Follow-up**: the test states the refusal, and a unit test of
  `keep_in_thread` the root.
- **Model**: Claude Opus 5.6.

### 2027-01-02, clippy over the workspace after two new events, slip

- **Check**: `cargo clippy --workspace --all-targets --all-features`,
  before a landing.
- **Change under test**: uploads and watched work among the tasks
  (D1365, D1366), with two new kinds of `AccountEvent`.
- **What failed**: two end to end tests of `kyubi-e2e` match the events
  of an account without a catch-all and did not name the new ones, and a
  helper of a new view test always answered `Some`.
- **Cause**: only the changed crates had been compiled.
- **Bug**: none.
- **Follow-up**: both are named, and the helper answers the status.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `the_leave_question_keeps_the_space_chosen`, slip

- **Check**: the unit test of that name in `kyubi-ui`, in the run of the
  whole crate.
- **Change under test**: a space that is left with its rooms is one
  task, whose last step is the space itself.
- **What failed**: the test wanted the list of what is left without the
  space, which the account used to add.
- **Cause**: the test says how it was before. Only the view tests of the
  feature had run.
- **Bug**: none.
- **Follow-up**: the test wants the space last.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, clippy and the inventory for the SVG attachments, slip

- **Check**: `cargo clippy` of the workspace with warnings denied, and
  `every_lint_exception_is_a_sanctioned_site` of `kyubi-e2e`, both on
  the thread's own machine before a landing.
- **Change under test**: SVG files the user sends (D1375, D1376), and
  the merge of `master` into it.
- **What failed**: four lints in `kyubi-ui`'s tests, two match arms with
  one body and three asserted results, and a test of `kyubi-decoder`
  that draws in its own process and wasn't on the list.
- **Cause**: while the tests were written only the crates' library code
  had been linted, and the list stands in another crate.
- **Bug**: none.
- **Follow-up**: mended, and the site is listed.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `the_workspace_holds_under_a_random_walk`, wrong check

- **Check**: the random walk of `kyubi-ui`, in a cloud thread's run of
  the whole crate.
- **Change under test**: the tooltip of a room's latest message (D1404),
  which adds an action and a key and so gives the walk other steps.
- **What failed**: "4 border(s) painted over a fill that overhangs their
  element", two steps long: the network map, then
  `network_map::PrevNumber`, which opens its controls.
- **Cause**: GPUI draws a fill with round corners in strips. The check
  took each strip for a fill of its own. The outline of the chosen one
  of a row of choices lies inside the row's round track, but begins left
  of the track's middle strip. `master` has held it since the map's
  controls have number fields (D1293); no walk had gone there.
- **Bug**: none; what is drawn is right.
- **Follow-up**: the check judges a border by all the strips of a fill
  together. `an_outline_inside_a_fill_drawn_in_strips_is_no_crossing`
  and `the_controls_of_the_network_map_are_painted_in_order` hold it.
  The walk passed with its own seed and with the seeds 2 to 9.
- **Model**: Claude Opus 5.6.

### 2027-01-02, type check of the space browser's new fields, slip

- **Check**: `cargo check --workspace --all-targets`, on a cloud
  thread's machine.
- **Change under test**: the rooms of a space at once (D1440).
- **What failed**: six values of `BrowserUi` and `Expansion` in
  `kyubi-ui`'s tests lacked the new field `waiting`, and a `match` in
  `kyubi-matrix`'s the new update.
- **Cause**: the crates' tests were not searched when the types grew.
- **Bug**: none.
- **Follow-up**: added.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `a_frozen_window_leaves_a_report_that_says_where_it_was`, wrong check again

- **Check**: the same desktop test, on the merge with the new structure
  of the settings.
- **Change under test**: the recorder of freezes (D1160).
- **What failed**: what `kyubi reports` printed was empty, twice after
  three passes.
- **Cause**: the test took the first file it saw. kyubi renames a report
  once the user was told of it, and adds the functions' names a while
  after the file is there, so the one look came too early. The test
  looks again now, for up to 20 seconds.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `clippy-windows` on a test of the stack reader, slip

- **Check**: `clippy-windows` of `ci.yml`, a landing's run, job
  164896235889, and the run after it.
- **Change under test**: the recorder of freezes (D1160).
- **What failed**: `multiple_unsafe_ops_per_block` in
  `crates/kyubi-platform/tests/stack.rs`: `GetCurrentProcess` inside the
  call of `SymGetSearchPathW`. It stopped two runs of several features.
- **Cause**: the test is compiled on Windows alone. Its tests had passed
  there before the landing was asked for, clippy had run on Linux only.
- **Bug**: none.
- **Follow-up**: this entry's commit splits the block; clippy over the
  workspace runs on Windows before the landing is asked for again.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, clippy and rustdoc of the space list, slip

- **Check**: `cargo clippy` and `cargo doc` over the workspace with
  warnings denied, on a cloud thread's machine before the landing.
- **Change under test**: the rooms of a space at once (D1440).
- **What failed**: two arguments passed by value and not used up, a
  `Debug` that left out a new field without saying so, and a public
  comment that linked a private item.
- **Cause**: only the type check and the tests had run while the code
  was written.
- **Bug**: none.
- **Follow-up**: repaired; a permit is still taken by value, with the
  reason beside it.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, a report's functions on macOS, slip

- **Check**: `a_panic_leaves_a_report` of `kyubi`, in `ci-macos.yml`
  started by hand, run 53261625935: the first time the recorder's tests
  ran on macOS, after it had landed.
- **Change under test**: the recorder of freezes (D1160).
- **What failed**: the report was whole, but named the function
  `this_fails` where the test looked for its module as well.
- **Cause**: a build for macOS with line tables alone names the
  functions of kyubi's own crates without their modules. The source file
  and line are beside each, so the report still says which one it was.
- **Bug**: none.
- **Follow-up**: this entry's commit has the tests look for the function
  without its module, also in `kyubi-platform`'s tests of the stack
  reader, which that run did not reach, and D1160 says it.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, the calls of a waiting thread on macOS, bug

- **Check**: `a_waiting_thread_says_what_it_waits_in` of
  `kyubi-platform`, on macOS, run 53277474083 of `ci-macos.yml`, which
  ran that crate alone for it. A run before had passed without these
  tests: they need the crate's feature `stack`, which only the workspace
  turns on.
- **Change under test**: the recorder of freezes (D1160).
- **What failed**: the calls began with the signal's handler.
- **Cause**: the unwinder there does not name the place that the signal
  interrupted, by which the handler was told from the thread.
- **Bug**: B1475.
- **Follow-up**: this entry's commit; its run 53278421263 passed.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `the_workspace_holds_under_a_random_walk`, older bug

- **Check**: the random walk of `kyubi-ui`, in a cloud thread's run of
  all tests.
- **Change under test**: the names in the lines of a room's changes
  (D1406 to D1409), joined with the features that waited before it.
- **What failed**: "ctrl-w leads no window keys", two steps long: a
  press that opens the quick switcher, then `navigator::FindRoom`.
- **Cause**: the action left the switcher open and put the keys behind
  it. The joined features add actions, which give the walk other steps.
- **Bug**: B1791.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6.

### 2027-01-02, a view test on the buttons of an address, found a bug

- **Check**: `addresses_work_by_mouse`, new with D1265, on a cloud
  machine.
- **Change under test**: a room's addresses in the Manage view (D1265).
- **What failed**: after a click on "Take away" beside an address its
  value was the old one.
- **Cause**: the button ran `manage::TakeOff`, which is about the
  selected line, and the click selects its line only afterwards. So it
  took another address away. It names its line now.
- **Bug**: in code of the same hour, mended before its first commit.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `only_tasks_steers_a_job` on a landing of four features, slip

- **Check**: `kyubi-e2e`'s `inventory` test in CI's run on `ci/landing`,
  and in another feature's own run before it.
- **Change under test**: `--joined` of `/kick` and `/ban` (D1263).
- **What failed**: `people_commands.rs` calls `stopper()` itself, which
  since D1364 only `job.rs` of Tasks may.
- **Cause**: D1364 came to `master` while the request waited, and a
  clean merge of the text said nothing of a rule over all source files.
- **Bug**: none.
- **Follow-up**: the reading of who joined takes its two ends from
  `unlisted()` and is on the test's list: it is what a question waits
  for, and ends with its command. A request that waits long is merged
  with `master` and the inventory test run again before it is filed
  anew.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, two tests of a video that arrives slowly, bug

- **Check**: `a_file_plays_while_it_loads` and `an_altered_file_stops`
  of `kyubi-player` (through the real program), on a cloud machine, in
  the run of the whole crate before landing.
- **Change under test**: sound half a second ahead of the pictures
  instead of a quarter (B1683).
- **What failed**: "the first half: still at 0": with half of the file
  there, no picture came.
- **Cause**: the process gave the first picture only once it had half a
  second of sound, which that half of the file doesn't hold.
- **Bug**: B1872.
- **Follow-up**: the commit of this entry.
- **Model**: `claude-opus-5-6`, Claude Code, a cloud thread.

### 2027-01-02, the documentation in `clippy` on links to private items, slip

- **Check**: `cargo doc` with warnings refused, in the job `clippy` of
  `ci.yml`. Another agent ran it over a landing's run that held the
  change and said so before CI did.
- **Change under test**: what Tasks lists (D1365 to D1367).
- **What failed**: two public modules, `uploads` and `waits`, linked to
  private items in their documentation.
- **Cause**: clippy, lint and the tests had run before the landing was
  asked for, the documentation had not.
- **Bug**: none.
- **Follow-up**: the names stand without a link. The documentation is
  built before the landing is asked for again.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `a_copy_keeps_its_formatting_unless_asked_for_plain` on macOS, wrong test

- **Check**: `test` of `ci-macos.yml`, run 53279290160, started by hand
  on a branch.
- **Change under test**: another one; the test came with formatted
  copies (D1330).
- **What failed**: nothing was copied. The run stopped there, with 2,672
  tests to go.
- **Cause**: the test pressed `ctrl-c`, and the binding is
  `secondary-c`, which is Command on macOS. The tests of formatted
  pastes, spelling, fetching and uploads had the same fault, unseen
  behind this one.
- **Bug**: none.
- **Follow-up**: they press `secondary-`, and a run on macOS goes on
  after a failure.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, a nextest profile that `tor/` lacks, slip

- **Check**: none failed yet: read from `ci-windows.yml` and tried with
  the same command.
- **Change under test**: the profile `every-failure`, by which the
  Windows runs go on after a failure.
- **What failed**: nextest refuses the profile in `tor/`, whose
  configuration is its own. So `just test-non-ui` would have failed once
  the tests of the root workspace had passed.
- **Cause**: nextest reads the configuration of the workspace it runs
  in.
- **Bug**: none in the program.
- **Follow-up**: `tor/.config/nextest.toml` has the profile.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, the test of the HTTP/2 pings fails on macOS, wrong test

- **Check**: `test` of `ci-macos.yml`, nightly run 53244744252, on
  master; also run 53242060511, on a branch.
- **Change under test**: matrix-sdk 0.21 (D1170).
- **What failed**:
  `an_idle_connection_is_pinged_and_closed_once_it_is_dead`, with pings
  at 10, 46.864 and 83.728 seconds in one run and a single one at 45.056
  in the other.
- **Cause**: the paused clock of the test ran ahead of the socket. The
  steps are multiples of 4.096 seconds, where tokio's timers have a
  boundary, and not times at which anything was sent.
- **Bug**: B1523.
- **Follow-up**: the test runs by the real clock.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `clippy-windows` on a large future in a test, other change

- **Check**: `clippy-windows` of `ci.yml`, a landing's run of four
  features, job 164977275267.
- **Change under test**: `Command::pace` (D1369), which the code it
  names does not use.
- **What failed**: `large_futures` on `Tea::fetching` in
  `history_share_tests.rs`, 16,464 bytes on Windows with 16,384 allowed.
- **Cause**: the future holds the making of a whole account, and was
  close to the limit before. By reading, another feature of the run,
  which changes what an account holds, took it over; not measured.
- **Bug**: none.
- **Follow-up**: the test keeps that part apart (`Box::pin`), so that
  the next field of an account does not bring it back.
- **Model**: Claude Opus 5.6.

### 2027-01-02, `only_what_arrives_counts_from_when_it_is_chosen` on Windows, wrong check

- **Check**: `kyubi-matrix`'s test in `ci-windows.yml` on `master`, run
  53259059919, job 164933770942.
- **Change under test**: none that it needs to fail. The run was the
  first on Windows to get as far as the tests since 4e8d24de4, and the
  test has had the fault since D893.
- **What failed**: one page was asked for that was missing before the
  user chose *only what arrives*.
- **Cause**: the test took the room to be followed once its first
  messages were found, and waited 200 ms more for the first sync's gap
  to be on record. Messages can be found before that. Where the first
  gap came later still, the test took it for the second sync's, chose
  *only what arrives*, and the second gap was then noted after the
  choice, from when it rightly counts. With the first sync told to the
  index 0.8 s late and the second 0.25 s, the old test fails on Linux
  with the same page each time.
- **Bug**: none. What a sync leaves out counts from when it is noted, a
  fraction of a second after it came.
- **Follow-up**: the test waits for each of the two gaps by its moment
  and for no fixed time. It passed with nine pairs of delays up to 2.5
  s. The repair of 2026-12-27 of this test had left the fixed wait in.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, the pinned list of log events, right check, own change

- **Check**: `declared_events_match_the_pinned_list` of `kyubi-matrix`,
  in the full run before the landing, in the cloud container.
- **Change under test**: the second check on encryption trust (D1414 to
  D1417).
- **What failed**: four new events were declared and not in the list.
- **Cause**: while the change was written only its own tests were run.
- **Bug**: none.
- **Follow-up**: the list has them, with names and types as declared: a
  kind, a reason and a number, and no value of an account.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `a_room_joined_again_is_no_longer_refused` on Windows, bug

- **Check**: all tests of the fetching on Windows, `on-ci.yml`, run
  53270959159.
- **Change under test**: the repair of the entry before, which doesn't
  reach it.
- **What failed**: of a room that was left and joined again, 5 messages
  were found instead of 20.
- **Cause**: the account left and came back before the task looked at
  its rooms again. The test gave it half a second for that.
- **Bug**: B1445.
- **Follow-up**: this entry's commit. The test leaves and joins without
  a wait now, and a second one does both during a request, which failed
  four times of four before the repair.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `a_room_of_thread_replies_loads_until_it_shows_a_message` on Windows, bug

- **Check**: `kyubi-matrix`'s test in `ci-windows.yml` on `master`, run
  53268597863, job 164963708590.
- **Change under test**: none that it needs to fail. The test has had
  the fault since B709.
- **What failed**: 6 pages were asked for, where 4 hold the newest
  message outside the thread and the test allows 5.
- **Cause**: two tasks loaded on side by side, and the first page was
  asked for twice. With random waits of up to half a second between the
  pages, 1 run of 60 asked for 6 on Linux.
- **Bug**: B1446.
- **Follow-up**: this entry's commit. The test counts a page asked for
  twice once, and fails where a page is asked for before the one before
  it had its quarter of a second, which no slow machine can cause.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `cargo doc` with warnings denied, own change

- **Check**: `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` over
  `kyubi-core`, `kyubi-matrix` and `kyubi-ui`, in the cloud container.
- **Change under test**: the second check on encryption trust (D1414 to
  D1417).
- **What failed**: four links in doc comments: two to private functions,
  one to a name not in scope, one with a target it didn't need.
- **Cause**: neither clippy nor the tests look at them.
- **Bug**: none.
- **Follow-up**: all four are written as plain code or without the
  target.
- **Model**: Claude Opus 5.6 in Claude Code.

### 2027-01-02, `release-check.yml` on master, environment

- **Check**: CI job `release-check (macos-26)`, run 53280755476, the
  first that `master-checks.yml` started.
- **Change under test**: `master` at `48cf1672f`.
- **What failed**: GitHub had no macOS runner for the job, so the run
  ended as a failure, though Linux and Windows passed.
- **Cause**: the job for macOS joins each run that is started by hand,
  and a start by `master-checks.yml` looks the same. Without a good run
  the check would have been due again every four hours.
- **Bug**: none.
- **Follow-up**: this entry's commit leaves macOS out of those runs.
- **Model**: Claude Opus 5.6.

### 2027-01-02, clippy and the documentation on the key backup, slip

- **Check**: `just check` and `cargo doc`, before the landing was asked
  for.
- **Change under test**: rooms left out of the key backup (D1421).
- **What failed**: two lints in `backup_rooms_tests.rs`, a borrow that
  isn't needed and a `use` after statements, and one in
  `verification_tests.rs`, a clone by another name; the same file didn't
  compile with the field that master had added to its account; and the
  documentation of `backup_rooms` linked a private function.
- **Cause**: while the code was repaired, only its tests and `just lint`
  had run.
- **Bug**: none.
- **Follow-up**: this entry's commit.
- **Model**: Claude Opus 5.6.
