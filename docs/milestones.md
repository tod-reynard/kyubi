# Milestones

The order in which kyubi is built, from an empty workspace to the first
usable release. Each milestone is a coherent slice that leaves the
project working. Each one lists what it delivers, the TODO items it
closes, the open questions it settles or needs answered first, and where
it stands, with dates and evidence. The milestone still under way keeps
an exit condition written so it can be handed to Claude Code's `/goal`
as it stands.

[TODO.md](../TODO.md) remains the list of work. This document only
orders it and groups it. When a milestone finishes, its TODO items move
to *Done* there, with their evidence. Where a milestone below says what
is left, it names the open TODO items rather than repeating them.

Status (M0 to M5 checked 2026-12-18 and M6 checked 2026-12-23, against
the code, TODO.md's Done list,
[verification-ledger.md](verification-ledger.md) and `git log`): M0 to
M5 are done, and M6 is under way. The order was proposed on 2026-11-29
and kept; M0 to M5 took five days, 2026-11-29 to 2026-12-03. Each
milestone left work behind as open TODO items, and each section below
names them.

## Contents

- [Where each milestone stands](#where-each-milestone-stands)
- [How to run a milestone](#how-to-run-a-milestone)
- [M0. Workspace](#m0-workspace)
- [M1. Shell and layout](#m1-shell-and-layout)
- [M2. One account end to end](#m2-one-account-end-to-end)
- [M3. Several accounts and settings](#m3-several-accounts-and-settings)
- [M4. Network privacy](#m4-network-privacy)
- [M5. Encryption complete](#m5-encryption-complete)
- [M6. First usable release](#m6-first-usable-release)
- [M7. Proofs, tests and the rest of the features](#m7-proofs-tests-and-the-rest-of-the-features)
- [After M7](#after-m7)

## Where each milestone stands

| Milestone | State on 2026-12-23 | Dates | Main evidence |
|---|---|---|---|
| M0. Workspace | done | 2026-11-29 | `e127062cc`; TODO.md Done, "Create the Cargo workspace from the crate map" and "Add the Verus toolchain to the workspace" |
| M1. Shell and layout | done | 2026-11-29 to 2026-11-30 | `f9081ed53`, `f8e3d6f4b`, `ab8cf10a2`; ledger entry "2026-11-30, Workspace and layout tree (rects and transfer), verified" |
| M2. One account end to end | done | 2026-11-30 | `b71efc378`, `430fb1e29`, `cc849fb27`; TODO.md Done, "An account actor against a local homeserver" |
| M3. Several accounts and settings | done | 2026-12-01 | `51490ce2d`, `6184def5a`, `a9f6377d7`; ledger entry "2026-12-01, Settings resolver, verified" |
| M4. Network privacy | done | 2026-11-30 to 2026-12-02 | `4e3d606c1`, `463eac1a4`, `0404d73b3`; TODO.md Done, "The network-leak harness for D16 and D20, in-process tier" |
| M5. Encryption complete | done | 2026-12-02 to 2026-12-03 | `d42f4bb9c`, `be7586ee6`, `6d2e910d3`; TODO.md Done, "The local key pool between accounts of one profile" |
| M6. First usable release | under way | since 2026-12-03 | [M6's state](#m6-first-usable-release) |
| M7. Proofs, tests and the rest of the features | not started | | [M7](#m7-proofs-tests-and-the-rest-of-the-features) |

The commit hashes on this page are older than the last rewrite of the
history (2026-12-22) and no longer name a commit; the dates and the
items under Done are the evidence. The exit conditions of M0 to M5 each
asked that `just ci` exit 0; the Done items record the checks that ran,
and the first run of CI on GitHub was on 2026-12-02 (TODO.md Done,
"Continuous integration with the jobs and operating systems in
testing-and-automation.md").

## How to run a milestone

**Order.** M0 to M2 run in one sequential session each. They fix the
interfaces everything else uses, and parallel agents writing them would
diverge. From M3 on, independent pieces can run as parallel agents in
separate git worktrees, once the milestone's interfaces have landed.
Workflows suit reviews of security-sensitive changes, not the writing of
intertwined code.

**Models.** The main session runs on Opus 5.5. Verus work is split (the
owner's choice, 2026-12-06, with the models of 2026-12-16,
[D89](architecture.md#decision-records)). The `verus-specifier` subagent
([.agents/agents/verus-specifier.md](../.agents/agents/verus-specifier.md),
synced to `.claude/agents/` and `.codex/agents/`), on Opus 5.5 at
`high`, writes each component's properties, spec functions and exec
signatures and commits them frozen, and reviews any spec a prover says
is wrong. The `verus-auditor`
([.agents/agents/verus-auditor.md](../.agents/agents/verus-auditor.md)),
on Fable 5.2 at `high`, audits the frozen spec against the design before
its proof. The `verus-prover` subagent
([.agents/agents/verus-prover.md](../.agents/agents/verus-prover.md)),
on Opus 5.5 at `high`, proves against the frozen spec and may not change
it. Before 2026-12-06 one Fable `verus-prover` did both; until
2026-12-16 Fable wrote the specs. Every verification attempt records the
models and efforts of its roles in
[verification-ledger.md](verification-ledger.md), so the ledger shows
which model did what (R8).

**Goals.** Run a milestone in auto mode with its `/goal`. Setting a goal
starts a turn at once, with the goal text as the only instruction, so
each goal is a complete brief: what to implement and where it is
specified, what to read first, the rules that bind, how to commit, when
to stop, and the exit condition. After every turn a small model checks
the condition against the session's output; it runs nothing itself, so
every clause names a command whose result the session prints. A goal may
be up to 4,000 characters. Every goal shares one frame, and only the
milestone, its exit condition and its turn limit differ:

```text
/goal Implement milestone <Mn> of kyubi as docs/milestones.md#<anchor>
specifies. First read AGENTS.md, that milestone's section, every
document and TODO.md item it links, and the skill and
docs/implementation/ companion for each technology you touch. Check that
every question it lists under "Needs answered first" is answered; if one
is not, report it and stop. Follow AGENTS.md's rules ... Hand Verus
proof work to the verus-prover subagent. Never weaken a spec or add to a
trusted.rs without approval; write a ledger entry for every verification
attempt. Commit each coherent change once `just lint` passes and land
the feature with `just land` (AGENTS.md, Committing). The goal is met when: <exit condition>. Before claiming it, print the milestone's
commits and any trusted.rs diff. Stop instead if a decision only the
user can make blocks progress, after reporting it, or after <N> turns.
```

Only M6's goal is written out below, because M0 to M5 are done. The
goals they ran under are in this file's history
(`git log -- docs/milestones.md`); they committed once `just ci` exited
0, before [D93](architecture.md#decision-records) moved every build to
CI on 2026-12-17. If you change the frame, change it in every milestone
still to run.

**Blocking questions.** A milestone lists the user-owned questions it
needs answered first. Answer them before starting it, or the agent stops
at the first one. Questions a test settles are listed as settled by the
milestone. Settling one means recording the answer in
[open-questions.md](open-questions.md).

## M0. Workspace

**Delivers.**

- The Cargo workspace from the [crate map](architecture.md#crate-map),
  with every crate as an empty library, and `tor/` as the second
  workspace (D5).
- `rust-toolchain.toml` pinning 1.100.0 (D1), plus `rustfmt.toml`, the
  workspace lints, `clippy.toml` and `deny.toml`, with kyubi's values
  from [implementation/rust.md](implementation/rust.md).
- `kyubi-core` with `verify = true`, the exact `vstd` pin and an empty
  `trusted.rs`. `just verify` runs `cargo verus verify` with
  `--no-cheating`.
- The vendored `gpui_tokio`, with its notice.
- `just` recipes for fmt, lint, test, deny and verify, added to
  `just ci`.
- CI on Windows, Linux and macOS.

**Closes** the TODO items under *Workspace*.

**Settles** Q13 (completing the partial answer), Q50, Q51, Q52, Q53,
Q54, Q55, Q56 and Q57.

**Needs answered first:**

- Q29 (NASM for `aws-lc-sys` on Windows). The first build needs it.
- Q111 (which licence identifiers `deny.toml` admits).

**State: done, 2026-11-29.** Commit `e127062cc` created both workspaces,
the lints, `deny.toml` and the Verus gate. TODO.md Done, "Create the
Cargo workspace from the crate map" and "Add the Verus toolchain to the
workspace", give the evidence: `just check` exited 0 on Windows, running
the format check, clippy, rustdoc, cargo-deny and nextest on both
workspaces, and `just verify` verified both crates (no component yet)
and `just erasure` built them with plain cargo. Q13 and Q51 to Q57 were
answered on 2026-11-29. Left from M0:

- Q50's second half, which build makes release binaries, is still open
  ([open-questions.md](open-questions.md#settled-by-a-test-or-prototype)).
  Every release build since 2026-12-03 has been plain
  `cargo build --release` (`release-check.yml`, and `app.yml` since
  2026-12-17), as Q50 proposes, but no answer is recorded.
- CI came later than M0: its first run on GitHub was on 2026-12-02, and
  macOS has run nightly rather than on each change since that day
  (`a723763f0`).

## M1. Shell and layout

**Delivers.**

- **The verified workspace layout in `kyubi-core::layout`** (D8, D17):
  regions, layout trees, links and focus, with the properties in
  [verification.md](verification.md). This is the first entry in the
  [verification ledger](verification-ledger.md).
- **A GPUI window** that reconciles the layout into panels: docks and
  centre, the command palette, the which-key overlay, the default
  keymap, and appearance following the system
  ([ui-and-keyboard.md](ui-and-keyboard.md)).
- **A minimal `kyubi-ctl`** (D25, D26): `launch`, `actions`, `do`,
  `keys`, `snapshot` and `screenshot`, against a dev build on an
  isolated data root.

**Closes:**

- the first item under *Verified core*;
- the GPUI shell spike;
- the first part of the `kyubi-ctl` item.

**Settles:**

- Q43, Q45, Q58 and Q60, for keyboard and appearance;
- Q86 and Q87, for screenshots and the accessibility tree;
- Q39, Q42, Q59 and Q75.

**Needs answered first:**

- Q17 (the default keymap preset);
- Q24 (whether the centre may be empty);
- Q26 (formatting for core types);
- Q32 (the proposed verification conventions).

**State: done, 2026-11-30.** The blocking answers were recorded on
2026-11-29 (`3099a3e05`, D28 to D31). The layout was verified in five
attempts on 2026-11-29 and 2026-11-30 (`f9081ed53`, `3bfaec54c`,
`6375ea76a`, `f7ae1b70a`, `ab8cf10a2`), the last ledger entry headed
"2026-11-30, Workspace and layout tree (rects and transfer), verified":
LT-0 to LT-42, `just verify` reporting 985 verified and 0 errors, no
trusted assumption. The shell came in `f8e3d6f4b` and `55d010f44`, and
the open actions went through the core in `80ea810f8`. TODO.md Done,
"The workspace layout (regions, layout trees and links, D17)" and "A
GPUI shell", record the live `kyubi-ctl` run: a split, a move into the
left dock and a tab merge in the snapshot, and screenshots of the window
on Windows 11. The first part of `kyubi-ctl` is in the Done item "The
automation endpoint and `kyubi-ctl`", closed whole on 2026-12-12. Of the
questions M1 was to settle, Q39 and Q42 were answered from source; Q58,
Q75 and Q86 are partly answered; Q43, Q45, Q59 and Q60 were not settled
by M1, and their entries say what will settle them; Q87 was answered in
M6, on 2026-12-03. Left from M1: [TODO.md](../TODO.md), "The in-process
contract layer over gpui-base's `test_support`" (Q75).

## M2. One account end to end

**Delivers.**

- **The local homeserver harness:** tuwunel in a dedicated WSL2
  distribution on Windows, and natively in Linux CI (Q81), with fixture
  accounts and rooms.
- **The account actor**, built through kyubi's own constructors:
  password login, simplified sliding sync, the room list, and a timeline
  you can read and send in.
- **Storage:** store encryption with the account key in the keyring
  (D14).
- **The D23 wire checks:** the User-Agent equals the SDK constant, no
  device name is sent, and the header set matches.
- **Logs:** `kyubi logs` and structured logs (D22).
- **`kyubi-ctl`** gains `peer`, `wait` and `logs`.

**Closes:**

- the account actor spike;
- the end-to-end harness item;
- the log outline item.

**Settles:**

- Q7 (sliding-sync support on tuwunel and continuwuity);
- Q37 (sessions in Windows Credential Manager);
- Q41, Q71, Q72, Q73 and Q74 (Q71 and Q72 answered 2026-12-07);
- Q91 and Q99.

**Needs answered first:**

- Q22 (identifiers at rest in plain text);
- Q25 (what the log redactor redacts);
- Q27 (where the tracing filter comes from);
- Q28 (Windows platform calls).

**State: done, 2026-11-30.** The blocking answers were recorded that day
(`41c721ccd`, D32 to D35). The harness came in `b71efc378`, the state at
rest in `ef1159843`, the one `reqwest::Client` constructor in
`c5a46414f`, the account actor in `430fb1e29`, the D23 wire test in
`cc849fb27`, the actor's T1a tier in `8af458e16`, and the accounts in
the app and `kyubi-ctl`, with the redacting log layer, in `9b22c4f98`.
The ledger has the log redactor, the storage decisions and the log
filter source verified on 2026-11-30. TODO.md Done, "An account actor
against a local homeserver" and "`kyubi logs`, the log outline", give
the evidence: the T1a tests
`kyubi_actor_logs_in_sends_and_a_peer_reads_it` and
`a_peer_message_reaches_kyubis_timeline_rows` against tuwunel v2.1.0,
and a live `kyubi-ctl` run whose window showed the room list, the
timeline and the messages. Of the questions, Q41, Q74 and Q99 were
answered on 2026-11-30, Q71 and Q72 on 2026-12-07 (D73), and Q73 was
settled for avatars on 2026-12-16; Q7, Q37 and Q91 are partly answered.
Left from M2, all in [TODO.md](../TODO.md): "The end-to-end harness"
(continuwuity, the T2 tier), "The account actor against Synapse and
continuwuity (Q7)", "The account actor's next steps" and "Kyubi's state
at rest wired into the app".

## M3. Several accounts and settings

**Delivers.**

- **Several accounts live in one window**
  ([accounts-and-crypto.md](accounts-and-crypto.md)): the navigator
  ([D38](architecture.md#decision-records)) with its account rail, space
  tabs and room tree, panels bound to contexts, and account markers. The
  owner replaced the merged room list this line first promised on
  2026-12-01, and accounts belong to profiles
  ([D37](architecture.md#decision-records)).
- **The verified settings resolver**, its properties and its ledger
  entry.
- **Settings files** in JSONC and TOML, with lossless editing and
  validation. YAML is editable too, keeping meaning and comments but not
  always style ([D40](architecture.md#decision-records), 2026-12-01),
  with its own round-trip property test.
- **The settings editor.**

**Closes:**

- the settings resolver part of *Verified core*;
- the lossless edit adapters spike.

**Settles:**

- Q8 (lossless YAML editing);
- Q33 (memory per account);
- Q46 (relative `$schema` paths).

**Needs answered first:**

- Q5 (profiles per window or per account);
- Q16 (a room joined by two accounts in the room list);
- Q18 (namespace for kyubi's own identifiers);
- Q23 (account-wide settings across profiles);
- Q31 (space order for the primary-parent rule).

**State: done, 2026-12-01.** The blocking answers were recorded that day
(`2a390f926`). The setting registry and schemas came in `05214e660`, the
JSONC and TOML readers and lossless editors in `3b70282ab`, YAML under
D40 in `102dcc08e` and `0cd0cd172`, the verified resolver in `51490ce2d`
(ledger "2026-12-01, Settings resolver, verified", SR-0 to SR-22), two
accounts side by side through a minimal navigator, with the GUI tier, in
`6184def5a`, the account markers in `24361918a` and `e7c15ea8a`, and the
settings editor in `a9f6377d7`. TODO.md Done holds "Lossless edit
adapters for JSONC, TOML and YAML", "YAML edits from the UI under D40",
"The settings editor's first form", "`kyubi config check` in the
binary", "A `--set <key>=<value>` launch flag" and "The `auto` account
marker colour as a core decision". The two accounts sending and reading
in their own panels are the T1b test
`two_accounts_send_read_and_pool_keys_in_their_own_panels`, in the full
`just e2e` of 2026-12-02. Q8 and Q46 were answered on 2026-12-01, and
Q33 is partly answered. The navigator's lists from the core, its space
tabs and its room tree came later, in M6 (TODO.md Done, "The navigator's
lists from the core", 2026-12-04 and 2026-12-05; ledger "2026-12-16,
Room tree and user colours, verified"). Left from M3, all in
[TODO.md](../TODO.md): "The settings editor beyond its first form", "The
settings store over the core's layer model", "`kyubi config`: the parts
left after the first subcommands", "Settings registry and schemas: the
parts left after the first registry" and "Profiles hold accounts".

## M4. Network privacy

**Delivers.**

- **The `kyubi-tor` helper** with per-account SOCKS credentials (D5,
  D6), and an account logging in through it.
- **The verified egress decision** (D16), with its ledger entry.
- **The network-leak harness.**
- **Fingerprint golden tests** for headers and the TLS ClientHello
  (D23).
- **The egress inventory checked against code:** every client is built
  through its sanctioned site.

**Closes:**

- the Tor helper spike;
- the network-leak harness item;
- the egress part of *Verified core*.

**Settles:**

- Q14 (onion homeservers), Q35 (arti guard sharing) and Q36 (OAuth
  through Tor Browser);
- Q76 (revocation checks outside the proxy);
- Q79 (rustls extension order) and Q90 (auditpol and firewall changes on
  CI runners; answered 2026-12-02 by a runner probe).

**Needs answered first:**

- Q30 (pluggable transports);
- Q103 (hiding from screen capture by default);
- Q104 (IPv4-only binding behind IPv4-only VPNs).

**State: done, 2026-12-02.** The egress route and account policy were
verified first, on 2026-11-30 (`f762e34d1`). The blocking answers were
recorded on 2026-12-01 (`52f3bf7e1`, D41 to D44). On 2026-12-01 came
`kyubi-socks` (`6ddc05867`), the IPv4 family, link actions and helper
restart rule (`5f6d14d9f`), the screen-capture exclusion and IPv4-only
clients (`1607f48ce`), the leak harness (`4e3d606c1`), the ClientHello
and header golden files (`463eac1a4`) and the inventory check against
the code (`fa710f2d4`); on 2026-12-02 the redirect-hop rule
(`0a2094adb`), the `kyubi-tor` helper with its supervisor and e2e tier
(`0404d73b3`) and the supervisor's remaining decisions (`0e32129a5`).
The ledger has the network decisions verified from 2026-11-30 to
2026-12-02 and `kyubi-socks` on 2026-12-01. TODO.md Done, "The
network-leak harness for D16 and D20, in-process tier", "The `kyubi-tor`
helper with per-account SOCKS credentials" and "IPv4-only `direct`
clients", give the evidence: `verdict=FAIL` for the injected leak and 5
of 5 clean runs `PASS` (2026-12-01), `RAN tier=tor tests=2` in
`just e2e` and `RAN tier=tor-live tests=1` for an onion homeserver
(2026-12-02). Q35 and Q36 were answered from source on 2026-12-01, Q79
on 2026-12-01 and Q90 on 2026-12-02; Q14 and Q76 are partly answered.
Left from M4, all in [TODO.md](../TODO.md): "The `kyubi-tor` helper and
its supervisor, what is left after M4", "The network-leak harness beyond
its in-process tier", "IPv4-only `direct` clients, what is left", "The
screen-capture exclusion beyond its first form" and "Network decisions
not yet made".

## M5. Encryption complete

**Delivers.**

- **Cross-signing**, verification flows, key backup and recovery, and
  the MSC4153 defaults
  ([accounts-and-crypto.md](accounts-and-crypto.md)).
- **Room-key sharing between own accounts** (D46): MSC4268 on invite,
  with the retry and invite-without-history actions when its share
  fails, plus the local key pool under the verified key-pool policy,
  with its ledger entry.
- **The end-to-end encryption scenarios** running against the harness.

**Closes:**

- the key-sharing spike, which now means MSC4268 on invite and the local
  key pool (D46);
- the key-pool part of *Verified core*.

**Settles:**

- Q10 (pooled results under strict trust; Q9 no longer arises under
  D46);
- Q12 (device names under OAuth);
- Q34 (re-decryption across the pool when an account receives keys);
- Q122 (the one-time backup download on a large backup).

**Needs answered first:**

- Q21 (the shape of a key-share opt-in; answered 2026-12-02, D46);
- Q70 (what a failed history share does to an invite; answered
  2026-12-02);
- Q121 (the key request a pooled decryption can still queue; answered
  2026-12-02: accepted).

**State: done, 2026-12-03.** On 2026-12-02 the owner recorded D46
(`a56ef4aba`), and accounts gained cross-signing, recovery, SAS and
MSC4268 invites (`d42f4bb9c`), verification of another user in a DM
(`f0f73ec83`), the verified pending invites and verification actions
(`20993a843`), the verified key-pool policy (`be7586ee6`) and the local
key pool with its badge and confirmation (`6d2e910d3`). The
coordinator's decisions moved into the core the same day (`d8ffb286d`,
`7aa8ac51c`) and its bookkeeping on 2026-12-03 (`9f13ca55b`,
`4f2df3e5e`), each with its ledger entry. TODO.md Done holds "Encryption
at the account actor, milestone M5 without the key pool", "Verification
with another user in a DM", "The local key pool between accounts of one
profile", "Verification steps and invites through the core", "The key
pool's remaining shell choices, into the core" and "The key-pool
coordinator's row bookkeeping into the core". The exit condition's
scenarios are T1a tests in `crates/kyubi-e2e/tests/e2ee.rs`: two users
verify each other, a second device recovers from the backup, MSC4268
shares history on invite, and the key pool decrypts for another account
of the profile; the T1b test
`two_accounts_send_read_and_pool_keys_in_their_own_panels` asserts the
shared-key badge. The full `just e2e` of 2026-12-02 printed
`RAN tier=real tests=14` and `RAN tier=gui tests=1`. Q10 and Q34 were
answered on 2026-12-02; Q12 is not settled, because kyubi has no OAuth
login to measure (its entry, 2026-12-07); Q122 is still open. Left from
M5, all in [TODO.md](../TODO.md): "Encryption in the UI", "Tests for the
key pool's rejected-token and own-decryption paths", "Cross-verifying
own accounts, off by default", "Verification with a user who shares no
DM room" (Q124), "MSC4268 history to an invitee that has not fetched the
inviter's identity" (Q123), and the E2EE scenarios beyond the T1a ones,
in "The end-to-end harness".

## M6. First usable release

**Delivers.** A release that a person can install and use daily, without
losing data, having their accounts linked, or needing the mouse or the
keyboard for lack of the other. The owner chose these contents on
2026-12-23 ([D820](architecture.md#decision-records)); until then M6
also asked for every *Verified core* item to be closed, which moved to
[M7](#m7-proofs-tests-and-the-rest-of-the-features).

- **The "first release" features:** the threads and spaces modules and
  the other rows marked first release in
  [features-and-mscs.md](features-and-mscs.md#roadmap). Built.
- **No known bug of kyubi's own that loses data, leaks something or acts
  as the wrong account**, and no weak specification in those three
  areas.
- **Daily use by the mouse alone and by the keyboard alone** (D200).
- **A package for Windows and one for Linux**
  ([D826](architecture.md#decision-records)).

**Closes**, most important first (titles in [TODO.md](../TODO.md)):

1. "kyubi's single-instance lock on `<data>`";
2. "Ask before one of the user's accounts reaches another";
3. "Storage and removal, the shell's part", for D-3 (Windows' `<data>`
   in the roaming profile), and "The Unix startup check of file modes"
   (done);
4. "Attachment review, what the audit found and is left", for AT-3
   (audio files);
5. "Network decisions not yet made", for onion addresses that end in a
   dot, and "The name typed at login stays in clear in the log";
6. "Removing an account", for what a failed login leaves behind;
7. "Late answers that move the focus" and "The navigator's selection
   follows its room";
8. "Say that a deletion is being repeated";
9. "The platform's wake hooks beyond Windows", for Linux;
10. "The restore tests' stop hang came back after the re-ask fix";
11. "What the mouse cannot do yet";
12. "Packages for Windows and Linux", with "Build paths in a release
    binary", "Audit the keyring crates before a public release" and the
    Linux icon of "Ship the chosen marks with the app".

Three known faults wait on other projects and do not hold M6: the
verification request lost before its key arrives
([Q247](open-questions.md#waiting-on-upstream)), "A malformed media
preview setting never reaches kyubi" and "Orca's flat review reaches
nothing in kyubi's window".

**Settled:** Q44, Q47, Q48, Q88, Q89, Q108 and Q109, and Q11 and Q49 in
part. **Answered first**, on 2026-12-03: Q19, Q20, Q68, Q102, Q106 and
Q112.

**State: under way since 2026-12-03, not done on 2026-12-23.** The six
blocking questions were answered on 2026-12-03. The owner changed the
scope three times. On 2026-12-06 the room list's thread-count badge
(TH-6, TH-7) and the MSC4238 pinned read marker left the first release,
and the polls create dialog and its key bindings stayed in it. On
2026-12-12 the verified islands left M6. On 2026-12-23 D820 set the
contents above. On 2026-12-23 every open item under *Workspace*,
*Accessibility*, *Verified core*, *Testing and automation* and
*Feature modules* in [TODO.md](../TODO.md) was checked against the code,
the tests and CI's runs. Each deliverable stands as follows.

- **The first-release features: built.** Threads, spaces, polls, pins
  and reporting work and are tested end to end. What is left of each is
  small: "Threads: the rest of the module", "Spaces: the rest of the
  module", "Pinned events: the rest of the module", "The polls module,
  what is left" and "The rest of the module UI".
- **Panels finished: built.** Docks, links, previews, splits, dragging,
  resizing by mouse and saved layouts are in the UI (D160, D480; TODO.md
  Done, "Named layouts"). Left: the focus jumps "Late answers that move
  the focus" lists, "Moving a group to a centre that shows only the
  start panel", and what a saved layout still restores less of.
- **Accessibility: the pass is done.** Its checks run in CI on every
  landing, and the login, recovery-key and passphrase fields are masked.
  Left: Orca's flat review (Q131), moving a split divider through UI
  Automation, which waits on AccessKit (Q314), and small readings of the
  owner's.
- **The rest of the verified components: every planned one is
  verified.** [verification.md's summary](verification.md#summary) lists
  86 components, about twice as many as on 2026-12-18, since each new
  feature adds one, and `kyubi-core`'s trusted module is still empty.
  The findings of the audits of
  [2026-12-16](audits/2026-12-16-core-specs.md) and
  [2026-12-19](audits/2026-12-19-fable-second-look.md) that a live bug
  or a wrong statement stood behind are repaired, but for B270, which
  waits on matrix-sdk. Left, under *Verified core*: one mutation pass
  over 20 components, about thirty independent tests, decisions the
  shell still makes itself, and rules the core has that nothing calls
  yet, such as the check of file modes on Unix.
- **The release-artifact check: done.** It passes in CI
  (`release-check.yml`). Left: "Build paths in a release binary".

Of what M6 was to close until 2026-12-23, the test layers item and the
`kyubi-ctl` item are done; "kyubi's single-instance lock on `<data>`" is
open, so two running copies would sync the same accounts and overwrite
each other's files. Of the questions, Q11 and Q49 are partly answered
and the others are answered.

Against the exit condition on 2026-12-23: the first-release rows are
built and tested, the accessibility, verification and release-artifact
checks pass, and what `master` holds has passed CI. The items above are
open and there is no package, so the condition is not met.

**Exit condition.** Every roadmap row marked first release is built and
tested; no known bug of kyubi's own loses data, leaks something or acts
as the wrong account; a weak specification in those three areas is
repaired; everything a user needs daily works with the mouse alone and
with the keyboard alone; a package installs and starts on a clean
Windows and a clean Linux machine; and the last commit on `master` has
passed CI, with the accessibility, verification and release-artifact
checks.

**Goal.** Paste this into a Claude Code session in auto mode. It is the
whole brief, because the goal text is also the first instruction:

```text
/goal Implement milestone M6 of kyubi as
docs/milestones.md#m6-first-usable-release specifies. First read
AGENTS.md, that milestone's section, every document and TODO.md item it
links, and the skill and docs/implementation/ companion for each
technology you touch. Take the items under "Closes" in their order.
Follow AGENTS.md's rules throughout: logic in
kyubi-core (D15), nothing leaves the machine without the egress review
(D16), nothing on the wire names kyubi (D23). Hand Verus proof work to
the verus-prover subagent. Never weaken a spec, never add to a
trusted.rs without the user's approval, and write a
docs/verification-ledger.md entry for every verification attempt. Record
each question the milestone settles in docs/open-questions.md with its
date. Commit each coherent change once `just lint` passes, naming only
your paths, land it on master with `just land`, and move finished TODO.md items to Done with their evidence.
The goal is met when the section's exit condition holds: every item
under "Closes" is under Done in TODO.md for the part named there; the
bug ledger has no open entry of kyubi's own that loses data, leaks
something or acts as the wrong account; both packages were installed
and started on clean machines; and the ci.yml, a11y, verify and
release-check runs on master's last commit pass. Before claiming it,
print `git log --oneline` for the milestone's commits and
`git diff --stat` of any trusted.rs since the milestone began. Stop
instead if a decision only the user can make blocks progress, after
reporting it, or after 150 turns.
```

## M7. Proofs, tests and the rest of the features

**Delivers.** What M6 no longer asks for
([D820](architecture.md#decision-records)): the open items of
*Workspace*, *Accessibility*, *Verified core*, *Testing and automation*
and *Feature modules* in [TODO.md](../TODO.md) that M6 does not name.

- **Proof work:** "The independent mutation pass over the components
  proved since 2026-12-17", the independent tests (D77), and the
  decisions the shell still makes itself (D15).
- **Testing:** the benchmarks, the fuzz targets, the random fault runs,
  and the tests that fail now and then in CI.
- **The rest of built features:** what threads, spaces, pins, polls,
  search, saved layouts and custom emoji leave out.
- **Dependencies:** the small crates to replace and the ones to certify.
- **macOS:** the wake hooks, the icon and a package.

**State: not started as a milestone.** Its items may be worked on before
M6 ends. Its exit condition is not written yet.

## After M7

No milestone after M7 is defined. The work planned for after the first
release is in [TODO.md](../TODO.md), under
*Planned features and exploratory plans*, with a plan for each in
[plans/](plans/README.md), and in "Verified islands in the shell crates"
under *Verified core*. The owner's notes of 2026-12-18 added items there
that are not yet placed in a milestone: images in the timeline and the
media design, a log viewer, a profile switcher, the window's
user-visible words and context menus. All but the context menus have a
proposed plan in [plans/](plans/README.md) since that day (`c824c5f4c`).
