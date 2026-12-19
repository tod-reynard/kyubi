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
- **Would have caught it first**: the check that would have found it
  before anyone else, existing or not: a property or proof (which), a
  property test, a view or end-to-end test, a fuzzer, a lint or type.
  Say whether that check exists now. This is the field the ledger is
  for.
- **Fixed by**: the commit, or the open `TODO.md` item.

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
- **Would have caught it first**: an end-to-end test that sends the
  request as the first event after a key rotation. It does not exist;
  the flaky test found it by chance.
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
- **Would have caught it first**: an end-to-end test that drops an
  account's network and restores it; since the fix, `kyubi-e2e`'s
  `tests/outage.rs`.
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
- **Would have caught it first**: a view test that moves the pointer
  onto a row and checks that the view is notified, as
  `timeline_look::a_row_s_hover_is_drawn_as_the_pointer_reaches_it` now
  does; a source check that every element with a hover style has an id
  would catch the class.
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
- **Would have caught it first**: a test of the conversion with a
  refused redirect. None exists; a reqwest error cannot be built by
  hand, and the outage tests cover only a cut connection and an answer.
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
- **Would have caught it first**: a view test that fills the ring and
  draws without a poll. It exists now
  (`a_record_dropped_between_polls_leaves_the_list`).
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
- **Would have caught it first**: a test through the real reload handle.
  It exists now (`a_reloaded_filter_keeps_the_account_span`).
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
- **Would have caught it first**: a property test of the scan against a
  ring filled concurrently. It does not exist.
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
- **Would have caught it first**: a view test with a failing reloader.
  It exists now
  (`a_policy_keeps_its_filter_and_a_failed_reload_writes_nothing`).
- **Fixed by**: the commit that adds this entry.

### B9. 2026-12-18, a failed secret copy on Windows could leave its text unmarked

- **Found by**: the `shell-reviewer` (D90), reading code the log viewer
  relies on.
- **Where**: `kyubi-ui::secret_clipboard`, Windows, unverified shell.
- **What goes wrong**: if placing a mark failed after the text was
  placed, the clipboard closed with the text and without its marks,
  while the status line said nothing was copied.
- **Since**: the Windows secret copy (M6, 2026-12-07).
- **Would have caught it first**: a test with a mark format that fails
  to register. It does not exist; the failure is very unlikely.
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
- **Would have caught it first**: a view test that reveals under the
  cursor while records arrive. It does not exist.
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
- **Would have caught it first**: a test that feeds the watcher an
  address-lifetime refresh and expects no wake, or a log check of
  `accounts.woken` on an idle Linux machine with IPv6; neither exists.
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
- **Would have caught it first**: a view test that changes the list
  between the selection and enter. It exists now,
  `the_selected_entry_opens_under_its_own_account`.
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
- **Would have caught it first**: a view test that loads a layout after
  a new tab. It does not exist; the fix drops the filters with the other
  state kept by panel number.
- **Fixed by**: the same commit as B12.

### B14. 2026-12-19, a new-tab panel brought back does not get the keys

- **Found by**: the `shell-reviewer` (D90).
- **Where**: `kyubi-ui::workspace` (`sync_focus`) and `new_tab`,
  unverified shell.
- **What goes wrong**: `workspace::ReopenClosed`, a jump or undo that
  brings a new-tab panel back gave focus before its filter existed, so
  the panel's handle took the keys and typing went nowhere.
- **Since**: `d2db74ee0`, unlanded.
- **Would have caught it first**: a view test that reopens a closed
  new-tab panel. It exists now,
  `a_reopened_new_tab_gives_its_filter_the_keys`.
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
- **Would have caught it first**: a session test that restores two
  new-tab panels. It exists now,
  `a_restored_new_tab_is_a_new_tab_of_its_own`.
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
- **Would have caught it first**: a unit test of the spelling for every
  OS, which needs no macOS machine. It exists now,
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
- **Would have caught it first**: the fuzzer that found it, which
  existed; nothing earlier would have.
- **Fixed by**: upstream in toml_edit 0.25.22+spec-1.1.0, released
  2026-12-17: the owner reported it as
  [toml-rs/toml#1273](https://github.com/toml-rs/toml/issues/1273) on
  2026-12-16, and
  [toml-rs/toml#1274](https://github.com/toml-rs/toml/pull/1274) fixed
  it (merged as `b8ed94d1b0ef`), whose own test now expects an error for
  the 81-part input; pinned in `66d7be1bd`. Since D113 a parser panic in
  any settings format is a syntax error over the file.
