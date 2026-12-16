# KT: keyboard tools (15), the idle settle rule (33), kyubi-ctl's decisions (35)

Checkout 62a688f1. Nothing was built, run or changed there. Findings
rest on reading the specifications, the design, the shell callers and
the locked source of gpui-pre 0.3.14.

## Covered

- `keys.rs`: `which_key`, `rank`
- `keys/hints.rs`: `hint_labels`, `hint_narrow`
- `keys/conflicts.rs`: `finding_severity`, `conflict_findings`
- `keys/chords.rs`: `reserved_chord`, `first_reserved`
- `settle.rs`: `Settle::start`, `Settle::observe`
- `ctl.rs`: `root_source`, `discovery_choice`, `scan_choice`,
  `text_present`, `text_gone`, `focus_matches`, `account_in_state`,
  `revision_reached`, `text_contains`, `action_available`,
  `open_dialogs`, `find_panel`, `login_known`, `login_made`

Not covered: none. `settle.rs` has no finding.

Order note: Q145, Q155, Q175, Q263 and Q273 were read as they were
reached, and `TODO.md` was searched after the findings were settled but
before this file was written. No finding was added or dropped because of
that search.

## Findings

### KT-1. WRONG (shell): `fixture reset` deletes whatever directory `KYUBI_DATA_ROOT` names

- **Function:** `root_source`, `crates/kyubi-core/src/ctl.rs:516`
  (`RootGiven` at 344), CT-1; callers `crates/kyubi-ctl/src/main.rs:670`
  and `crates/kyubi-ctl/src/fixture.rs:114`.
- **Design:** testing-and-automation.md, "Test-account control":
  "`kyubi-ctl fixture reset` stops this instance's kyubi, deletes its
  isolated data root (never another instance's) and starts it again".
  implementation/kyubi-ctl.md: "Never point `--data-root` at a real
  profile", and "`fixture reset` refuses `--data-root` altogether". The
  tool's own refusal says "reset deletes only roots launch created".
- **Input:** `KYUBI_DATA_ROOT=D:\profile` in the environment, no root
  flag, `kyubi-ctl fixture reset`. The guard tests only
  `cli.data_root.is_none()`, which holds. `root_source` gives
  `Ok(Environment)`, as CT-1 states. `reset` reads `launched.json` (and
  carries on when it is missing), then calls `remove_dir_all` on
  `D:\profile`. The design wants a refusal, as for `--data-root`.
- **Where the contract is at fault:** `RootGiven` has a field for
  `launch` and none for reset, so CT-1 cannot state the refusal. The
  destructive rule is an `if` in the shell that covers one of the two
  ways to name a root that `launch` did not make.
- **Body:** none; the values settle it.
- **Confidence:** high.
- **Known:** no. `TODO.md`'s entries on `fixture reset` (near 10340 and
  10413) and Q83 describe what was built and do not mention this.

### KT-2. WEAK: a short binding added after a longer one makes the longer unreachable, and nothing is reported

- **Function:** `conflict_findings`,
  `crates/kyubi-core/src/keys/conflicts.rs:1169`; `spec_ambiguous_at` at
  282 (KT-15), with KT-14 and KT-18.
- **Design:** ui-and-keyboard.md, "Conflict detection": ambiguity is "A
  sequence that is both complete and a prefix in some stack (arms the 1
  s timeout)". Its first keymap rule: "No default binding is a strict
  prefix of another in overlapping contexts", and "The conflict checker
  reports user bindings that create such prefixes." The bracket in the
  table describes the other order, where the flag is set; the rule has
  no such limit.
- **Why:** KT-15 requires the matcher's `pending` flag. In gpui-pre
  0.3.14, `Keymap::resolve_bindings_for_input` skips a longer binding
  bound earlier than the winning short one, so the flag is false there.
  `possible_next_bindings_for_input` does not skip it, so `longer` is
  filled. The flag is true only when the longer binding comes later.
- **Input:** bindings `[g g` (defaults)`, g` (user)`]`, one context.
  Probe for `g`: `matched = [1]`, `pending = false`, `longer = [0]`.
  Probe for `g g`: `matched = [0]`, handled. The specification gives no
  finding: no Ambiguous (the flag), no Override (nothing is matched
  after the user's binding), no Unhandled. GPUI runs `g` at once, so
  `g g` can never be typed. The design wants an Ambiguous finding. This
  is the usual order for a user binding: `ctrl-w` bound alone silently
  ends every `ctrl-w …` command.
- **The gate too:** two shipped defaults in the order `g g`, then `g`,
  give no error, so a test that "fails on an error" passes. A scan of
  today's `keymap.rs` found no default that is a strict prefix of
  another in its preset, so no shipped binding is hit now.
- The design's account of the flag has the same mistake, so the design
  text needs the correction as well as KT-15.
- **Body:** none; the proved body already gives this answer.
- **Confidence:** high.
- **Known:** no. The open item "The keymap's conflict findings"
  (`TODO.md`:2916) describes the same flag as if it were enough.

### KT-3. DOUBT: with tab groups among the targets, the rows of hint mode collapse

- **Function:** `hint_labels`,
  `crates/kyubi-core/src/keys/hints.rs:932`; `reads_before` at 112
  (KT-19). Shell: `crates/kyubi-ui/src/workspace.rs:2000` gives each
  group its whole bounds, and `:2953` each row.
- **Design:** architecture.md, D79: "targets whose vertical extents
  overlap form a row, rows go top to bottom, and targets left to right
  within a row". ui-and-keyboard.md, "Hint mode", lists tab groups
  together with rows, links, reactions and buttons as targets.
- **Input:** (top..bottom, left) group 0..600, 0; message A 0..40, 10;
  A's link 10..20, 300; message B 40..80, 10; B's link 50..60, 200. The
  group overlaps everything, so all five form one row, read left to
  right: group, A, B, B's link, A's link. Without the group the rows are
  {A, A's link} and {B, B's link}, the order a reader expects.
- KT-19 follows D79's words. The doubt is whether D79 was meant to let a
  container join everything inside it, since then "rows go top to
  bottom" decides nothing within a group. With only groups and rows as
  targets, as built, the order is still sensible.
- **Body:** none.
- **Confidence:** high on the facts, medium that the owner would object.
- **Known:** partly, Q263. It asks about "a tall target beside two short
  ones", not about every group containing its own targets.

### KT-4. WEAK: `rank` takes no run history

- **Function:** `rank`, `crates/kyubi-core/src/keys.rs:986`, KT-9 and
  KT-10.
- **Design:** ui-and-keyboard.md, "Command palette": "Fuzzy match on
  title and action name, with recently run actions first. The score and
  the order are a `kyubi-core` function (D15)", which `kyubi-ui` gives
  the query, the candidates and "the run history". The table of core
  decisions lists the run history among its inputs.
- **Input:** query `open`, entries 0 and 1 with equal scores, 1 run a
  moment ago. The specification requires 0 before 1. The design wants 1
  first. The function has no parameter that could say so.
- The design notes that the run history is not built, so this is a part
  left out and not a wrong answer about what is passed.
- **Body:** none; the signature settles it.
- **Confidence:** high.
- **Known:** no. Neither file mentions the run history.

### KT-5. WRONG: a profile's keymap over the user's file is called a clash within one layer

- **Function:** `conflict_findings`, `conflicts.rs:1169`; `spec_owner`
  58, `spec_clashes` 68, and `Layer::User` (doc near 539: "The user's
  keymap file, a profile's included"), KT-13.
- **Design:** ui-and-keyboard.md: "A profile may carry
  `profiles/<name>/keymap.*`, layered after the user file (proposed)".
  The findings table defines a clash as "Two bindings for the same keys
  in the same stack from the same layer".
- **Input:** user file binds `x` to action 1, the profile binds `x` to
  action 2, same context. Both must be passed as `Layer::User`, so the
  specification requires a Clash warning. By the design the profile is a
  later layer, so this is an override, which the user intended.
- **Body:** none.
- **Confidence:** medium. The profile layer is only proposed, and
  configuration.md (near 1808) calls the keymap application-wide, so the
  design disagrees with itself.
- **Known:** no. Q175 is nearest, but covers defaults against modules
  and the user's file, not profiles.

### KT-6. WRONG (shell): `fixture reset` without names relaunches another fixture than the one it deleted

- **Function:** `scan_choice`, `ctl.rs:628`, whose root reaches
  `crates/kyubi-ctl/src/fixture.rs:114` through `main.rs:670`.
- **Design:** testing-and-automation.md: `fixture reset` "stops this
  instance's kyubi, deletes its isolated data root … and starts it
  again".
- **Input:** one live instance, launched with
  `--fixture default --instance agent1`; a bare
  `kyubi-ctl fixture reset`. The scan rightly picks that root. `reset`
  deletes it, then launches in the same directory with
  `fixture_name(cli)` and `instance_name(cli)`, which are `empty` and
  `default` when no flag is given. The profile and window mode are read
  back from `launched.json`; the fixture is not, although
  `session::launched_fixture` reads it and `scenario(cli, root)` already
  serves `fixture login`.
- The specification of `scan_choice` is right; the fault is after it.
- **Body:** none.
- **Confidence:** high.
- **Known:** no.

### KT-7. DOUBT: `blocking` is false while a dialog of the window waits

- **Function:** `open_dialogs`, `ctl.rs:939`; `spec_open_dialog` at 203,
  CT-10.
- **Design:** testing-and-automation.md, the `snapshot` row: "`focus`:
  like `nvim_get_mode` with its blocking flag, it tells the agent when a
  dialog or prompt is waiting, with `native_dialog: true` for a native
  one". A later paragraph of the same document counts only a dialog
  under a panel; that is the specifier's reading written back, not the
  design's reason.
- **Input:** one node, role `dialog`, not under a panel. The
  specification requires `blocking: false` and no dialog named. Today
  that is the command palette (`crates/kyubi-ui/src/palette.rs:416`,
  `Role::Dialog`, outside every panel), which takes every key while
  open; later it is any in-app stand-in for a native dialog. An agent
  that reads `focus` before sending keys is told nothing waits.
- The shell's snapshot does not say the palette is open in any other
  part either, and `native_dialog` is not built.
- **Body:** none.
- **Confidence:** medium.
- **Known:** no. The entry on CT-10 (`TODO.md`:10462 to 10511) records
  the build and not this question.

### KT-8. DOUBT: `wait gone` and `wait text` compare whole strings, so `gone` can hold while the text is shown

- **Function:** `text_present`, `ctl.rs:677`, and `text_gone`,
  `ctl.rs:700`; `spec_text_present` at 119, CT-4.
- **Design:** testing-and-automation.md lists `text <text>` and
  `gone <text>` and does not say how they match. `find` and
  `wait layout` in the same document match by containment, ignoring
  case. It also plans "Text truncation at about 100 characters with an
  explicit marker" for the snapshot.
- **Input:** a timeline that shows "hello world". `wait gone "hello"`
  holds at once; a reader would expect it to wait. With the planned
  truncation, a message over 100 characters never equals its own string
  in the snapshot, so `wait gone` with its full text holds while it is
  on screen. `gone` then fails open: a script goes on as if a redaction
  had taken effect.
- Every string of the snapshot counts, so `wait text timeline` matches a
  view's name with no such text on screen.
- **Body:** none.
- **Confidence:** high on the behaviour, medium that the owner wants
  containment.
- **Known:** no. verification.md §35 states the reading; no question
  asks it.

### KT-9. DOUBT: the reserved chords leave out chords their own sources list

- **Function:** `reserved_chord`, `chords.rs:212`; tables at 44, 75 and
  109, `lemma_kt20_macos_in_values` at 489, `lemma_kt21…` at 552, KT-20
  and KT-21.
- **Design:** ui-and-keyboard.md's findings table: "A chord the OS
  reserves". The tables cite the vendors' shortcut pages, read again
  2026-12-16.
- **Input:** each of these answers `false`:
  - macOS: `ctrl-cmd-space` (Character Viewer), ``cmd-` `` and
    ``shift-cmd-` `` (next and previous window), `ctrl-f2` to `ctrl-f8`
    (move focus), `shift-cmd-6` and `shift-cmd-space`. The macOS lemma
    states outright that `shift-cmd-6` is not reserved.
  - Linux (GNOME): `alt-print`, `shift-ctrl-alt-r`.
  - Windows: `alt-printscreen`. KT-21's clause that an `Other` key
    without the platform key is never reserved rules both Print chords
    out, so no new row could add them.
  - `ctrl-alt-shift-tab` is also missing, though the reverse forms of
    `alt-tab` and `alt-escape` are in.
- A user who binds one gets no warning and a chord that does nothing.
  Some are configurable or can be taken by an application, so which
  belong is the owner's choice.
- **Body:** none.
- **Confidence:** high on the facts, low on which rows are wanted.
- **Known:** Q273 asks the owner about the table. It does not name these
  chords.

### KT-10. WRONG (shell): which-key reads a constant delay and can show an empty overlay

- **Function:** `which_key`, `keys.rs:679`, KT-1 and KT-2; caller
  `crates/kyubi-ui/src/which_key.rs`.
- **Design:** ui-and-keyboard.md, "Which-key", gives the delay as
  `keyboard.which_key_delay`, a setting, and shows the overlay with the
  possible next keys.
- **Input (a):** the user sets `keyboard.which_key_delay` to 1000. The
  shell passes `DELAY_MS = 300` (line 22) as `delay_ms` and sets its
  timer from it. The setting is not registered, so the overlay comes at
  300 ms. Confidence high.
- **Input (b):** a user sequence whose first stroke GPUI matches by the
  character it made (`key_char`) and not by its key. The shell compares
  the pending strokes, written out as text, with each binding's own
  strokes; none extends it, so every candidate is filtered out and KT-2
  gives a shown overlay with no entries while the sequence still waits.
  The default sequences start with `ctrl-w`, `g` and `space`, so only
  user bindings are affected. Confidence low; not run.
- The specification is right for what it is given.
- **Body:** none.
- **Confidence:** high for (a), low for (b). Minor.
- **Known:** no. Q43 touches `key_char` for another reason.

## Considered and dropped

Silent means the design does not say.

**which_key**

- Label of an overridden binding: GPUI returns the candidates in
  precedence order without disabled ones, so KT-3's first binding is the
  one that runs.
- An overlay with no entries when every candidate is unavailable:
  silent. For the owner.
- "+N bindings" counts shadowed duplicates: silent, cosmetic.

### rank

- Query `general`: "general chat" at a lower index comes before the
  exact "general", since their scores tie. Silent. For the owner.
- Palette entries are folded as "name title", so a title never gets the
  first-position bonus: documented.

### hints

- Upper-case or untypeable letters in the alphabet, a letter with `ctrl`
  read as the letter, and `backspace` with nothing typed: silent, except
  that the last is a recorded reading.
- Label length, distinctness and freedom from prefixes are pinned; no
  wrong answer found.

### conflicts

- Two bindings at the same depth, and a module against the defaults:
  Q175.
- An Override reported where the user's action is not handled: silent;
  the Unhandled finding comes with it.
- A clash between modules whose flags are never on together: silent.
- The ambiguity's owner taken from a user match that loses: changes only
  the severity.
- `printable_first` leaves out `alt`, though macOS option keys and AltGr
  type characters: silent.
- `finding_severity` equals the design's table in every cell.

### chords

- One table for every Linux desktop: Q273.
- Ctrl+Shift as a layout switch: no chord, since it has no key.

### settle

- An observation is stamped when the reply arrives, so a late reply can
  shorten the true quiet time: bounded by one request; silent.
- A busy spell wholly between two polls that moves no revision cannot be
  seen by any rule over polls.
- Milliseconds are cut down, under 1 ms.

### ctl

- CT-2 takes the newest by wall clock, wrong after the clock is set
  back, and ties go by order: silent.
- CT-3 uses the one `Answered` root beside a `Silent` one. `hello` is
  answered on the tokio thread, so a hung window still answers: silent.
- A protocol mismatch counts as `Answered` in the scan; the next call
  reports it.
- CT-5 and CT-12: parsing the ref stays in the tool, Q155 answered.
- CT-12 with two panels of one number: the workspace gives each its own.
- CT-13: an account that is signed out or in error is waited for until
  the timeout: silent.
- CT-14 goes by place in the list: the app keeps the order and the
  removed accounts.
- `root_source`'s two refusals and its order (flags, names, variable,
  scan) match the design; only reset is missing (KT-1).
- `revision_reached`, `text_contains`, `action_available` and
  `account_in_state`: no doubt.
