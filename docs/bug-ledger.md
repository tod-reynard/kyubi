# Bug ledger

The record of every defect found in kyubi, however it was found, and of
the check that would have found it first (D105 in
[architecture.md](architecture.md#decision-records)). Read with
[check-ledger.md](check-ledger.md), which records the checks that
failed, and [verification-ledger.md](verification-ledger.md), which
records the exec bugs a failed proof exposed. Over time it says which
kinds of check pay for themselves.

Add the entry in the commit that fixes the bug, or in the commit that
records it as a `TODO.md` item. Entries are never deleted; a bug found
again after a fix is a new entry that links the earlier one.

## How to write an entry

Add a `###` section under *Entries*, newest last, titled
`B<n>. YYYY-MM-DD, <what goes wrong>`, numbering on from the last entry.
Then these fields, writing "none" rather than leaving one out:

- **Found by**: a check (link its check-ledger entry), a failed proof
  (its verification-ledger entry), an audit, the `shell-reviewer`, the
  owner using the app, an agent reading code, or upstream.
- **Where**: the crate and module, and whether the code is verified
  (`kyubi-core` or an island), unverified shell, or a dependency.
- **What goes wrong**: the behaviour and what triggers it, with no
  identifier from a real account.
- **Since**: the commit that brought it in, if known.
- **Would have caught it first**: a check that someone who had never
  heard of this bug would have written, and that would have found it
  before whoever did. Name both halves: what the check generates (random
  action sequences, fuzzed input, injected faults, thread interleavings,
  an idle run, every OS) and what it judges by without knowing the
  answer in advance (an invariant, a round trip, two outputs that must
  agree, a rate budget, a proof's property, no panic). Link its family
  in [the table below](#checks-the-entries-call-for), adding a family
  when none fits. A test that replays this bug's own trigger is not an
  answer; it goes under *Regression test*. If no general check would
  have come before the finder, say so. Say whether the check exists now.
  This is the field the ledger is for.
- **Regression test**: the test added so this bug cannot come back, or
  "none" and why.
- **Fixed by**: the commit, or the open `TODO.md` item.

## Checks the entries call for

Each family is a check that finds bugs nobody has described yet. A
family that keeps collecting entries is where checking effort should go
next; one that never does is a candidate to stop paying for. Rows were
written on 2026-12-19, when the owner pointed out that the first
entries' answers named each bug's regression test rather than a general
check.

| Family | Generates | Judges by | Entries | Exists |
|---|---|---|---|---|
| W. Workspace walk | random sequences of actions, keys and pointer moves over a fixture workspace, with background events (records, list reorders, an account removed) between any two steps, a draw and a key dispatch among them, and any fallible dependency or OS call failing at any call | the frame drawn equals the frame a forced full redraw draws; what is drawn agrees with each panel's `Snapshot`; every state kept per panel names a live panel; the focused element is drawn and takes keys; a key or press acts on the entry last drawn selected; what the UI claims (snapshot, settings, status line) is what is running; state tied to a selection refers to what is selected; save then restore gives the same workspace | B3, B5, B8, B9, B10, B12, B13, B14, B15 | no: planned as layer 5's workspace machine in [testing-and-automation.md](testing-and-automation.md#5-property-and-model-based-tests) and never built; `TODO.md`, "A random walk of the workspace" |
| N. Faulty network | random faults on each account's connection at the harness relay (cuts, stalls, resets, redirects, bodies cut short, 5xx) for random spans | once the faults stop, every account syncs again within its bound; the state shown names the fault's class | B2, B4 | in part: `Relay::cut` on a fixed schedule since B2's fix; `TODO.md`, "Random faults and peer orders in end-to-end runs" |
| P. Randomised peers | end-to-end scenarios whose peer actions (key rotations, new devices, messages, requests) come in a random order, the seed logged | everything a peer sends kyubi is shown | B1 | no; `TODO.md`, "Random faults and peer orders in end-to-end runs" |
| C. Interleavings | every schedule of the threads that share a structure, through loom or shuttle | the result of the same operations run one after another | B7 | no; `TODO.md`, "Interleavings of the shell's shared structures" |
| R. Library sequences | random sequences of calls through the real library | an invariant kyubi relies on (a record inside an account span carries its account) | B6 | no |
| S. Idle soak | an hour of an idle app with fixture accounts on each OS | rate budgets on log events (wakes, restarts, requests a minute) | B11 | no; `TODO.md`, "An idle soak with rate budgets" |
| F. Fuzzers | fuzzed input to parsers and boundaries | no panic; round trips | B17 | yes, nightly (`fuzz.yml`) |
| O. Every OS | the same tests on each OS | two outputs that describe one thing agree (the accessibility tree's key and the automation endpoint's) | B16 | nightly only on macOS |

## Entries

### B1. 2026-12-12, an in-room verification request is never shown

- **Found by**: a flaky end-to-end test (check ledger, 2026-12-12,
  `a_peer_user_asks_kyubi_to_verify_in_the_room_they_share`) and the
  SDK's source.
- **Where**: matrix-sdk (upstream), as kyubi uses it.
- **What goes wrong**: a request that arrives with a new room key, or
  from a device new to kyubi, never reaches the verification machine,
  and kyubi gives no sign of it (Q247; matrix-org/matrix-rust-sdk#7490).
- **Since**: upstream behaviour.
- **Would have caught it first**: randomised peer scenarios
  ([P](#checks-the-entries-call-for)): end-to-end runs whose peers
  rotate keys, add devices, send messages and ask to verify in a random
  order, judged by "everything a peer sends kyubi is shown". The flaky
  test was such a run by accident. It does not exist.
- **Regression test**: none; the fix is upstream's and still open.
- **Fixed by**: open; the `TODO.md` item "A verification request kyubi
  cannot decrypt when its sync brings ...".

### B2. 2026-12-18, an account never syncs again after a lost network or a sleep

- **Found by**: the owner using the app; cause read in the source on
  2026-12-18.
- **Where**: `kyubi-matrix::account::actor`, unverified shell.
- **What goes wrong**: any sync error, such as a dropped connection,
  ends matrix-sdk-ui's `SyncService` loop, which the caller must start
  again; kyubi starts it once, so the account stays in `Error` until
  kyubi restarts.
- **Since**: the first sync service (M2).
- **Would have caught it first**: a faulty-network run
  ([N](#checks-the-entries-call-for)): random cuts, stalls and resets of
  each account's connection for random spans, judged by "once the faults
  stop, every account syncs again within its bound". It exists in part
  since the fix: the relay cuts on a fixed schedule, with no random
  faults.
- **Regression test**: `kyubi-e2e`'s `tests/outage.rs`.
- **Fixed by**: the landing of the branch
  `t3/fix-sync-restart-after-error`, 2026-12-18
  ([D107](architecture.md#decision-records)): the actor starts its sync
  service again after a growing delay of its own, verified in
  `kyubi-core::sync_restart`, and a lost network shows as `Offline`. The
  platform's hooks followed on 2026-12-19
  ([D111](architecture.md#decision-records)): a resume from sleep and a
  network change wake every account on Windows, which syncs again within
  0–5 s instead of waiting out its delay, unless a failure reported
  after the wake replaces that delay. Left: the hooks on Linux and
  macOS, a long poll the network took with it, and that order
  (`TODO.md`, "The platform's wake hooks beyond Windows").

### B3. 2026-12-18, a timeline row's hover background lags

- **Found by**: the owner using the app; cause read in the source on
  2026-12-18 and confirmed the same day by the view test below, which
  fails without the element's ID (`on-ci.yml` run 50395134439).
- **Where**: `kyubi-ui::workspace::timeline_view`, unverified shell.
- **What goes wrong**: the hover style sits on an element without an id,
  so GPUI keeps no hover state for it and does not repaint on a mouse
  move; the background changes only at the next repaint something else
  causes.
- **Since**: not traced.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) judged by its stale-frame check:
  after every input of a random walk, pointer moves across the window
  among them, the frame drawn must equal the frame a forced full redraw
  draws. It needs no knowledge of which elements have a hover style, and
  it would also catch any state change that forgets to notify its view.
  gpui-pre 0.3.14's test windows give both frames (`Window::refresh`,
  `Window::painted_quads`, read in the locked source 2026-12-19). It
  does not exist.
- **Regression test**:
  `timeline_look::a_row_s_hover_is_drawn_as_the_pointer_reaches_it`.
- **Fixed by**: the commit that gives `row_frame`'s inner frame an ID
  (2026-12-18, landing "Polish the timeline, composer and tabs"); the
  live check stays open in the `TODO.md` item on the timeline's hover
  lag.

### B4. 2026-12-19, a refused redirect shows as a lost network

- **Found by**: the shell-reviewer's review of the sync-restart change
  (D90), by reading the code against reqwest 0.13.5 and `kyubi-net`'s
  redirect policy; not reproduced.
- **Where**: `kyubi-matrix::account::actor::state`, `transport_failed`,
  unverified shell.
- **What goes wrong**: every `HttpError::Reqwest` counted as a failed
  transport, so a sync whose redirect the egress policy refused, or
  whose response body failed to read, showed the account `Offline`
  although the server had answered. The restarts were the same; only the
  state and its gate phase were wrong.
- **Since**: the sync-restart change on the branch
  `t3/fix-sync-restart-after-error`, before it landed.
- **Would have caught it first**: the faulty-network run
  ([N](#checks-the-entries-call-for)), with redirects and bodies cut
  short among its faults, judged by "the state shown names the fault's
  class": an answer from the server never shows as `Offline`. It does
  not exist.
- **Regression test**: none; a reqwest error cannot be built by hand,
  and the outage tests cover only a cut connection and an answer.
- **Fixed by**: the same branch, before landing: only a reqwest error of
  kind `Request` (connecting among them) or a timeout counts as a lost
  network.

### B5. 2026-12-18, the log list blanks when its oldest record is dropped between polls

- **Found by**: the `shell-reviewer` (D90), reading the code and
  `gpui-pre` 0.3.14's `uniform_list`.
- **Where**: `kyubi-ui::workspace::log_view`, unverified shell, not
  landed.
- **What goes wrong**: with the ring full, a record stored after a poll
  drops the oldest kept one; a frame drawn before the next poll measures
  a missing row at height zero, so the list blanks or jumps.
- **Since**: `79543f2df`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with records stored between a poll
  and a draw, judged by "what is drawn agrees with the panel's
  `Snapshot`". It does not exist.
- **Regression test**: `a_record_dropped_between_polls_leaves_the_list`.
- **Fixed by**: the commit that adds this entry: the list drops such
  records at each draw, and a missing record draws as a placeholder row.

### B6. 2026-12-18, records lose their account after the log filter is loosened

- **Found by**: the `shell-reviewer` (D90), reading `tracing-subscriber`
  0.3.23's per-layer filtering.
- **Where**: `kyubi::main` and `kyubi::logs`, unverified shell, not
  landed.
- **What goes wrong**: a per-layer filter fixes a span's enablement when
  it opens; an account span opened under a stricter filter kept no
  `acct`, so after the log view loosened the filter its records had no
  account for the rest of the run.
- **Since**: `79543f2df`, which made the filter reloadable.
- **Would have caught it first**: random sequences of filter reloads
  through the real `tracing-subscriber`
  ([R](#checks-the-entries-call-for)), judged by "every record written
  inside an account span carries its account". It does not exist.
- **Regression test**: `a_reloaded_filter_keeps_the_account_span`.
- **Fixed by**: the commit that adds this entry: `AccountSpans` always
  enables the account span.

### B7. 2026-12-18, a log record stored during a scan could be kept twice

- **Found by**: the `verus-auditor`'s audit of the log viewer's query
  (D89), reading the shell.
- **Where**: `kyubi-ui::workspace::log_view`, unverified shell, not
  landed.
- **What goes wrong**: the scan read the ring's counter and its records
  under two locks; a record stored between them was kept and read again
  on the next pass.
- **Since**: `79543f2df`.
- **Would have caught it first**: every interleaving of the ring's
  writers and the scan, through loom or shuttle
  ([C](#checks-the-entries-call-for)), judged against the same
  operations run one after another. It does not exist; loom 0.7.3 is in
  the lockfile only as a dependency's dependency.
- **Regression test**: none.
- **Fixed by**: the commit that adds this entry: the scan takes the
  counter from the records it read.

### B8. 2026-12-18, a failed reload left the session log filter set

- **Found by**: the `shell-reviewer` (D90).
- **Where**: `kyubi-ui::workspace::log_view`, unverified shell, not
  landed.
- **What goes wrong**: when the reload failed after the session value
  was written, the setting and the snapshot claimed a filter that was
  not running.
- **Since**: `79543f2df`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with every fallible dependency
  able to fail at any call, the reloader among them, judged by "what the
  UI claims (snapshot, settings, status line) is what is running". It
  does not exist.
- **Regression test**:
  `a_policy_keeps_its_filter_and_a_failed_reload_writes_nothing`.
- **Fixed by**: the commit that adds this entry.

### B9. 2026-12-18, a failed secret copy on Windows could leave its text unmarked

- **Found by**: the `shell-reviewer` (D90), reading code the log viewer
  relies on.
- **Where**: `kyubi-ui::secret_clipboard`, Windows, unverified shell.
- **What goes wrong**: if placing a mark failed after the text was
  placed, the clipboard closed with the text and without its marks,
  while the status line said nothing was copied.
- **Since**: the Windows secret copy (M6, 2026-12-07).
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with each OS call of the secret
  clipboard able to fail, judged by "the status line agrees with what
  the clipboard holds". Injected failures make an unlikely path as cheap
  to reach as a likely one. It does not exist.
- **Regression test**: none.
- **Fixed by**: the commit that adds this entry: the clipboard is
  emptied before it closes on that path.

### B10. 2026-12-18, the log detail's cursor and the scroll position outlived their record

- **Found by**: the `shell-reviewer` (D90).
- **Where**: `kyubi-ui::workspace::log_view`, unverified shell, not
  landed.
- **What goes wrong**: while following, a new record moved the selection
  but kept the detail's cursor, so `r` could reveal a different field
  than the one shown; and every poll scrolled back to the selection,
  undoing a wheel scroll.
- **Since**: `79543f2df`.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with records arriving between any
  two steps, judged by "state tied to a selection refers to what is
  selected". It does not exist.
- **Regression test**: none.
- **Fixed by**: the commit that adds this entry: the cursor resets and
  the list scrolls only when the selection changes.

### B11. 2026-12-19, a Linux network hook wakes accounts without any change of connectivity

- **Found by**: the shell-reviewer's review of the platform's wake hooks
  (D90), by reading the code against what the kernel sends on the
  netlink groups it joined; not reproduced, and never landed.
- **Where**: `kyubi-platform`'s `wake/linux.rs` on the branch
  `t3/wake-sync-on-resume-network` (commit 56ec82c22), unverified shell.
- **What goes wrong**: every message of a `NETLINK_ROUTE` socket on the
  link and address groups became a wake. The kernel sends on those
  groups when a router advertisement or a DHCP renewal refreshes an
  address's lifetimes and when containers or VPNs add links, so a
  failing account retried every few seconds instead of at D107's 30–60
  s, and every failing account was brought back into one 5 s window at
  each message (D11).
- **Since**: the same branch; never on `master`.
- **Would have caught it first**: an idle soak
  ([S](#checks-the-entries-call-for)): an hour of an idle app with
  fixture accounts on each OS, IPv6 on, judged by rate budgets on log
  events, `accounts.woken` among them. It would catch any busy loop, not
  only this one. It does not exist.
- **Regression test**: none; the hook was removed.
- **Fixed by**: removing the Linux hook before landing (D111); Linux
  reports nothing until a source that reports connectivity, or a core
  rule bounding a wake's effect, is chosen (`TODO.md`, "The platform's
  wake hooks beyond Windows").

### B12. 2026-12-19, a new-tab panel can open another entry than the one chosen

- **Found by**: the `shell-reviewer`, reviewing the new-tab panel before
  it landed (D90).
- **Where**: `kyubi-ui::workspace::new_tab`, unverified shell.
- **What goes wrong**: the selection and a press named a row of the
  list, and the list was ranked again when enter or the press came.
  Rooms follow the SDK's order, which a new message changes, and GPUI
  draws a dirty window again before it dispatches a key, so enter could
  open the room that moved into the selected row, unseen; a press, whose
  handler kept the row of the last frame, could too, and after an
  account's removal could open another account's room, whose read
  receipt would then go out from that account.
- **Since**: `d2db74ee0`, unlanded.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with list reorders and an
  account's removal between any two steps, a draw and a key among them,
  judged by "a key or press acts on the entry last drawn selected". It
  does not exist.
- **Regression test**: `the_selected_entry_opens_under_its_own_account`.
- **Fixed by**: the commit "Choose a new-tab entry by what it is, and
  give a filter brought back the keys": the selection and each press
  name the entry; an entry no longer listed is refused.

### B13. 2026-12-19, a loaded layout can give the keys to a filter no longer drawn

- **Found by**: the `shell-reviewer` (D90).
- **Where**: `kyubi-ui::workspace::layouts` (`forget_panels`) and
  `new_tab`, unverified shell.
- **What goes wrong**: loading a layout renumbers the panels, but the
  new-tab filters kept by panel number stayed, so a room given the
  number of an old new-tab panel had its keys sent to that panel's
  filter, which no frame draws; a new-tab panel given an old number
  inherited the old filter's text.
- **Since**: `d2db74ee0`, unlanded.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with layout loads among its
  actions, judged by "every state kept per panel names a live panel" and
  "the focused element is drawn and takes keys". It does not exist.
- **Regression test**: none.
- **Fixed by**: the same commit as B12.

### B14. 2026-12-19, a new-tab panel brought back does not get the keys

- **Found by**: the `shell-reviewer` (D90).
- **Where**: `kyubi-ui::workspace` (`sync_focus`) and `new_tab`,
  unverified shell.
- **What goes wrong**: `workspace::ReopenClosed`, a jump or undo that
  brings a new-tab panel back gave focus before its filter existed, so
  the panel's handle took the keys and typing went nowhere.
- **Since**: `d2db74ee0`, unlanded.
- **Would have caught it first**: the workspace walk
  ([W](#checks-the-entries-call-for)) with reopens, jumps and undos
  among its actions, judged by "the focused element is drawn and takes
  keys". It does not exist.
- **Regression test**: `a_reopened_new_tab_gives_its_filter_the_keys`.
- **Fixed by**: the same commit as B12: `sync_focus` makes missing
  filters before it gives focus.

### B15. 2026-12-19, a restored new-tab panel shares its context with every other

- **Found by**: reading master's restored-window shell (D110) while
  merging it into the new-tab branch.
- **Where**: `kyubi-ui::workspace::session` (`load_plan`), unverified
  shell.
- **What goes wrong**: a saved new-tab panel came back through
  `ViewKind::facts()`, with the view kind's fixed context, where
  `workspace::NewTab` gives each new-tab panel a context of its own; two
  restored new tabs shared one context, and none was in the set the
  shell knows new-tab panels by.
- **Since**: the merge of `fb79c1978` into the new-tab branch, unlanded.
- **Would have caught it first**: the workspace walk's round trip
  ([W](#checks-the-entries-call-for)): after any sequence, saving and
  restoring gives the same workspace, each panel's context included. It
  does not exist.
- **Regression test**: `a_restored_new_tab_is_a_new_tab_of_its_own`.
- **Fixed by**: the merge commit: `load_plan` gives a new-tab panel
  `new_tab_facts()`.

### B16. 2026-12-19, on macOS a key hint is spelled with GPUI's symbols

- **Found by**: the nightly macOS CI (check ledger, 2026-12-19,
  `the_start_panel_names_the_presets_own_keys` on macOS).
- **Where**: `kyubi-ui::a11y::shortcut`, unverified shell.
- **What goes wrong**: on macOS every binding the UI names (the start
  panel's keys, the status line's hints, a button's key and every
  `aria_keyshortcuts`) came out as GPUI's key caps rather than as the
  key map writes it: `ctrl-h` as `^H`, `secondary-t` as `⌘T`, `up` as
  `↑`. The start panel showed `^H J K L`, and the accessibility tree
  disagreed with the automation endpoint's action list, which said
  `ctrl-h`. On Windows and Linux a `cmd` (`win`, `super`) binding came
  out as `⊞W` or `❖W` the same way.
- **Since**: `52037da69`, which gave bound elements their shortcut.
- **Would have caught it first**: every OS before landing
  ([O](#checks-the-entries-call-for)), judged by "two outputs that
  describe one binding agree": the accessibility tree's key and the
  automation endpoint's action list. The nightly macOS run, which found
  it, is this check run late; a landing runs Linux and Windows only.
- **Regression test**:
  `a11y::tests::keys_are_written_as_the_key_map_writes_them`.
- **Fixed by**: the commit of this entry: `shortcut` spells each
  keystroke with `KeybindingKeystroke::unparse`.

### B17. 2026-12-16, a malformed TOML settings file stops kyubi instead of being refused

- **Found by**: the fuzzer `settings_toml` (check ledger, 2026-12-16 and
  2026-12-19, both `upstream`).
- **Where**: toml_edit 0.25.21 (a dependency), `parser/document.rs`,
  called by `kyubi-settings::toml::parse`, unverified shell.
- **What goes wrong**: an inline table whose dotted key runs past
  toml_edit's recursion limit (80) with no value, followed by a table
  header, panics the parser ("setting a key should set a prefix" or
  "suffix") instead of returning an error. The smallest case is
  `x = { a.a…a, b }` with 81 parts, then `[c]`. A settings file is read
  at launch, so the file would stop kyubi before a window opened.
- **Since**: toml_edit 0.25.21 as pinned; when upstream brought it in
  was not looked for.
- **Would have caught it first**: the fuzzer that found it
  ([F](#checks-the-entries-call-for)), which existed. Nothing general
  would have come earlier; a fuzz run on each change of a parser
  dependency would have found it at the bump rather than at the next
  nightly.
- **Regression test**: the 81- and 80-part seeds and both crash inputs
  of `settings_toml`, and `kyubi-settings`' tests that refuse them.
- **Fixed by**: upstream in toml_edit 0.25.22+spec-1.1.0, released
  2026-12-17: the owner reported it as
  [toml-rs/toml#1273](https://github.com/toml-rs/toml/issues/1273) on
  2026-12-16, and
  [toml-rs/toml#1274](https://github.com/toml-rs/toml/pull/1274) fixed
  it (merged as `b8ed94d1b0ef`), whose own test now expects an error for
  the 81-part input; pinned in `66d7be1bd`. Since D113 a parser panic in
  any settings format is a syntax error over the file.
