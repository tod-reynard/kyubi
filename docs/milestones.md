# Milestones

The order in which kyubi is built, from an empty workspace to the first
usable release. Each milestone is a coherent slice that leaves the
project working. Each one lists what it delivers, the TODO items it
closes, the open questions it settles or needs answered first, and an
exit condition written so it can be handed to Claude Code's `/goal` as
it stands.

[TODO.md](../TODO.md) remains the list of work. This document only
orders it and groups it. When a milestone finishes, its TODO items move
to *Done* there, with their evidence.

Status: **proposed**, 2026-11-29. M0 is done (2026-11-29): the empty
workspace and its checks exist, and the questions it settles are
answered, except the release-build half of Q50. M1 is next.

## Contents

- [How to run a milestone](#how-to-run-a-milestone)
- [M0. Workspace](#m0-workspace)
- [M1. Shell and layout](#m1-shell-and-layout)
- [M2. One account end to end](#m2-one-account-end-to-end)
- [M3. Several accounts and settings](#m3-several-accounts-and-settings)
- [M4. Network privacy](#m4-network-privacy)
- [M5. Encryption complete](#m5-encryption-complete)
- [M6. First usable release](#m6-first-usable-release)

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
([.claude/agents/verus-specifier.md](../.claude/agents/verus-specifier.md)),
on Opus 5.5 at `high`, writes each component's properties, spec
functions and exec signatures and commits them frozen, and reviews any
spec a prover says is wrong. The `verus-auditor`
([.claude/agents/verus-auditor.md](../.claude/agents/verus-auditor.md)),
on Fable 5.2 at `high`, audits the frozen spec against the design before
its proof. The `verus-prover` subagent
([.claude/agents/verus-prover.md](../.claude/agents/verus-prover.md)),
on Opus 5.5 at `high`, proves against the frozen spec and may not change
it. Before 2026-12-06 one Fable `verus-prover` did both; until
2026-12-16 Fable wrote the specs. Every verification attempt records the
models and efforts of its roles in
[verification-ledger.md](verification-ledger.md), so the ledger shows
which model did what (R8).

**Goals.** Run each milestone in auto mode with its `/goal` below.
Setting a goal starts a turn at once, with the goal text as the only
instruction, so each goal is a complete brief: what to implement and
where it is specified, what to read first, the rules that bind, how to
commit, when to stop, and the exit condition. After every turn a small
model checks the condition against the session's output; it runs nothing
itself, so every clause names a command whose result the session prints.
A goal may be up to 4,000 characters. Every goal here shares one frame,
and only the milestone, its exit condition and its turn limit differ:

```text
/goal Implement milestone <Mn> of kyubi as docs/milestones.md#<anchor>
specifies. First read AGENTS.md, that milestone's section, every
document and TODO.md item it links, and the skill and
docs/implementation/ companion for each technology you touch. Check that
every question it lists under "Needs answered first" is answered; if one
is not, report it and stop. Follow AGENTS.md's rules ... Hand Verus
proof work to the verus-prover subagent. Never weaken a spec or add to a
trusted.rs without approval; write a ledger entry for every verification
attempt. Commit each coherent change once `just fast` passes and land
the feature with `just land` (AGENTS.md, Committing). The goal is met when: <exit condition>. Before claiming it, print the milestone's
commits and any trusted.rs diff. Stop instead if a decision only the
user can make blocks progress, after reporting it, or after <N> turns.
```

The goals below are written out in full, ready to paste. If you change
the frame, change it in every milestone.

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
  `just check`.
- CI on Windows, Linux and macOS.

**Closes** the TODO items under *Workspace*.

**Settles** Q13 (completing the partial answer), Q50, Q51, Q52, Q53,
Q54, Q55, Q56 and Q57.

**Needs answered first:**

- Q29 (NASM for `aws-lc-sys` on Windows). The first build needs it.
- Q111 (which licence identifiers `deny.toml` admits).

**Goal.** Paste this into a Claude Code session in auto mode. It is the
whole brief, because the goal text is also the first instruction:

```text
/goal Implement milestone M0 of kyubi as docs/milestones.md#m0-workspace
specifies. First read AGENTS.md, that milestone's section, every
document and TODO.md item it links, and the skill and
docs/implementation/ companion for each technology you touch. Check that
every question the section lists under "Needs answered first" is
answered in docs/open-questions.md; if one is not, report it and stop.
Follow AGENTS.md's rules throughout: logic in kyubi-core (D15), nothing
leaves the machine without the egress review (D16), nothing on the wire
names kyubi (D23). Hand Verus proof work to the verus-prover subagent.
Never weaken a spec, never add to a trusted.rs without the user's
approval, and write a docs/verification-ledger.md entry for every
verification attempt. Record each question the milestone settles in
docs/open-questions.md with its date. Commit each coherent change once
`just check` exits 0, naming only your paths, and move finished TODO.md
items to Done with their evidence. The goal is met when: `just check`
exits 0 on Windows and its output shows rustfmt, clippy, cargo-deny and
`cargo verus verify --no-cheating` running for both workspaces; plain
`cargo build` of kyubi-core exits 0; and open-questions.md records what
the builds showed for Q13 and Q50 to Q57. Before claiming it, print
`git log --oneline` for the milestone's commits and `git diff --stat` of
any trusted.rs since the milestone began. Stop instead if a decision
only the user can make blocks progress, after reporting it, or after 40
turns.
```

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

**Goal.** Paste this into a Claude Code session in auto mode. It is the
whole brief, because the goal text is also the first instruction:

```text
/goal Implement milestone M1 of kyubi as
docs/milestones.md#m1-shell-and-layout specifies. First read AGENTS.md,
that milestone's section, every document and TODO.md item it links, and
the skill and docs/implementation/ companion for each technology you
touch. Check that every question the section lists under "Needs answered
first" is answered in docs/open-questions.md; if one is not, report it
and stop. Follow AGENTS.md's rules throughout: logic in kyubi-core
(D15), nothing leaves the machine without the egress review (D16),
nothing on the wire names kyubi (D23). Hand Verus proof work to the
verus-prover subagent. Never weaken a spec, never add to a trusted.rs
without the user's approval, and write a docs/verification-ledger.md
entry for every verification attempt. Record each question the milestone
settles in docs/open-questions.md with its date. Commit each coherent
change once `just check` exits 0, naming only your paths, and move
finished TODO.md items to Done with their evidence. The goal is met
when: `just verify` exits 0 with every layout operation proved; the
layout's ledger entry is written; `kyubi-ctl launch`, then
`kyubi-ctl do` for a split, a move into the left dock and a tab merge,
then `kyubi-ctl snapshot` prints the expected regions and focus;
`kyubi-ctl screenshot` writes a PNG that you have opened and described;
and `just check` exits 0. Before claiming it, print `git log --oneline`
for the milestone's commits and `git diff --stat` of any trusted.rs
since the milestone began. Stop instead if a decision only the user can
make blocks progress, after reporting it, or after 80 turns.
```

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

**Goal.** Paste this into a Claude Code session in auto mode. It is the
whole brief, because the goal text is also the first instruction:

```text
/goal Implement milestone M2 of kyubi as
docs/milestones.md#m2-one-account-end-to-end specifies. First read
AGENTS.md, that milestone's section, every document and TODO.md item it
links, and the skill and docs/implementation/ companion for each
technology you touch. Check that every question the section lists under
"Needs answered first" is answered in docs/open-questions.md; if one is
not, report it and stop. Follow AGENTS.md's rules throughout: logic in
kyubi-core (D15), nothing leaves the machine without the egress review
(D16), nothing on the wire names kyubi (D23). Hand Verus proof work to
the verus-prover subagent. Never weaken a spec, never add to a
trusted.rs without the user's approval, and write a
docs/verification-ledger.md entry for every verification attempt. Record
each question the milestone settles in docs/open-questions.md with its
date. Commit each coherent change once `just check` exits 0, naming only
your paths, and move finished TODO.md items to Done with their evidence.
The goal is met when: `just e2e` exits 0 and its output shows a fixture
account logging in to the local tuwunel, sending a message and reading
it back from a scripted peer; the D23 header test passes; `kyubi-ctl`
does the same against a live dev build, ending with `kyubi-ctl snapshot`
showing the message; and `just check` exits 0. Before claiming it, print
`git log --oneline` for the milestone's commits and `git diff --stat` of
any trusted.rs since the milestone began. Stop instead if a decision
only the user can make blocks progress, after reporting it, or after 80
turns.
```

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

**Goal.** Paste this into a Claude Code session in auto mode. It is the
whole brief, because the goal text is also the first instruction:

```text
/goal Implement milestone M3 of kyubi as
docs/milestones.md#m3-several-accounts-and-settings specifies. First
read AGENTS.md, that milestone's section, every document and TODO.md
item it links, and the skill and docs/implementation/ companion for each
technology you touch. Check that every question the section lists under
"Needs answered first" is answered in docs/open-questions.md; if one is
not, report it and stop. Follow AGENTS.md's rules throughout: logic in
kyubi-core (D15), nothing leaves the machine without the egress review
(D16), nothing on the wire names kyubi (D23). Hand Verus proof work to
the verus-prover subagent. Never weaken a spec, never add to a
trusted.rs without the user's approval, and write a
docs/verification-ledger.md entry for every verification attempt. Record
each question the milestone settles in docs/open-questions.md with its
date. Commit each coherent change once `just check` exits 0, naming only
your paths, and move finished TODO.md items to Done with their evidence.
The goal is met when: `just verify` exits 0 with the settings resolver's
properties proved and its ledger entry written; `just test` exits 0
including the JSONC and TOML round-trip property tests (and YAML's, if
Q8 allows UI editing of YAML); `just e2e` shows two fixture accounts
live at once, each sending and reading in its own panel; and
`just check` exits 0. Before claiming it, print `git log --oneline` for
the milestone's commits and `git diff --stat` of any trusted.rs since
the milestone began. Stop instead if a decision only the user can make
blocks progress, after reporting it, or after 100 turns.
```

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

**Goal.** Paste this into a Claude Code session in auto mode. It is the
whole brief, because the goal text is also the first instruction:

```text
/goal Implement milestone M4 of kyubi as
docs/milestones.md#m4-network-privacy specifies. First read AGENTS.md,
that milestone's section, every document and TODO.md item it links, and
the skill and docs/implementation/ companion for each technology you
touch. Check that every question the section lists under "Needs answered
first" is answered in docs/open-questions.md; if one is not, report it
and stop. Follow AGENTS.md's rules throughout: logic in kyubi-core
(D15), nothing leaves the machine without the egress review (D16),
nothing on the wire names kyubi (D23). Hand Verus proof work to the
verus-prover subagent. Never weaken a spec, never add to a trusted.rs
without the user's approval, and write a docs/verification-ledger.md
entry for every verification attempt. Record each question the milestone
settles in docs/open-questions.md with its date. Commit each coherent
change once `just check` exits 0, naming only your paths, and move
finished TODO.md items to Done with their evidence. The goal is met
when: `just leak-test` exits 0 and its output shows it failing on a
deliberately injected direct request and passing without it; `just e2e`
shows an account logging in through the kyubi-tor helper; the egress
decision's properties verify with their ledger entry written; the
fingerprint golden tests pass; and `just check` exits 0. Before claiming
it, print `git log --oneline` for the milestone's commits and
`git diff --stat` of any trusted.rs since the milestone began. Stop
instead if a decision only the user can make blocks progress, after
reporting it, or after 100 turns.
```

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

**Goal.** Paste this into a Claude Code session in auto mode. It is the
whole brief, because the goal text is also the first instruction:

```text
/goal Implement milestone M5 of kyubi as
docs/milestones.md#m5-encryption-complete specifies. First read
AGENTS.md, that milestone's section, every document and TODO.md item it
links, and the skill and docs/implementation/ companion for each
technology you touch. Check that every question the section lists under
"Needs answered first" is answered in docs/open-questions.md; if one is
not, report it and stop. Follow AGENTS.md's rules throughout: logic in
kyubi-core (D15), nothing leaves the machine without the egress review
(D16), nothing on the wire names kyubi (D23). Hand Verus proof work to
the verus-prover subagent. Never weaken a spec, never add to a
trusted.rs without the user's approval, and write a
docs/verification-ledger.md entry for every verification attempt. Record
each question the milestone settles in docs/open-questions.md with its
date. Commit each coherent change once `just check` exits 0, naming only
your paths, and move finished TODO.md items to Done with their evidence.
The goal is met when: `just e2e` exits 0 and its output shows the E2EE
scenarios passing: two accounts verify each other, a backup restores on
a new device, MSC4268 shares history on invite, and the local key pool
lets the second account decrypt and shows the shared-key badge; the
key-pool policy verifies with its ledger entry written; and
`just check` exits 0. Before claiming it, print `git log --oneline` for
the milestone's commits and `git diff --stat` of any trusted.rs since
the milestone began. Stop instead if a decision only the user can make
blocks progress, after reporting it, or after 120 turns.
```

## M6. First usable release

**Delivers.**

- **The "first release" features:** the threads and spaces modules and
  the other rows marked first release in
  [features-and-mscs.md](features-and-mscs.md#roadmap).
- **Panels finished:** docks, links and previews complete in the UI.
- **Accessibility:** the accessibility pass and its out-of-process
  checks.
- **The rest of the verified components** in
  [verification.md](verification.md#order-of-work)'s order. The verified
  islands were planned here too; the owner moved them out of M6 on
  2026-12-12 ([TODO.md](../TODO.md), "Verified islands in the shell
  crates").
- **The release-artifact check**, proving the automation endpoint is
  absent from release builds.

**Closes:**

- the remaining *Verified core* items;
- the test layers item;
- the rest of the `kyubi-ctl` item.

**Settles:**

- Q11 (screen readers and the virtualized timeline);
- Q44, Q47, Q48, Q49, Q108 and Q109;
- Q88 and Q89.

**Needs answered first:**

- Q19 (calls on proxy accounts);
- Q20 (accepted-but-unreleased MSCs in stable releases);
- Q68 (never publishing the timezone);
- Q102 (the chord-only keymap preset);
- Q106 (HEIC and AVIF attachments);
- Q112 (the EXIF parser).

**Goal.** Paste this into a Claude Code session in auto mode. It is the
whole brief, because the goal text is also the first instruction:

```text
/goal Implement milestone M6 of kyubi as
docs/milestones.md#m6-first-usable-release specifies. First read
AGENTS.md, that milestone's section, every document and TODO.md item it
links, and the skill and docs/implementation/ companion for each
technology you touch. Check that every question the section lists under
"Needs answered first" is answered in docs/open-questions.md; if one is
not, report it and stop. Follow AGENTS.md's rules throughout: logic in
kyubi-core (D15), nothing leaves the machine without the egress review
(D16), nothing on the wire names kyubi (D23). Hand Verus proof work to
the verus-prover subagent. Never weaken a spec, never add to a
trusted.rs without the user's approval, and write a
docs/verification-ledger.md entry for every verification attempt. Record
each question the milestone settles in docs/open-questions.md with its
date. Commit each coherent change once `just fast` passes, naming only
your paths, land it on master with `just land`, and move finished TODO.md items to Done with their evidence.
The goal is met when: every roadmap row in features-and-mscs.md marked
first release is implemented and its tests pass under `just test` and
`just e2e`; the accessibility checks pass; `just verify` exits 0 with a
ledger entry for every verified component; the release-artifact check
passes on a release build; and the ci.yml run on master's last commit passes. Before claiming it,
print `git log --oneline` for the milestone's commits and
`git diff --stat` of any trusted.rs since the milestone began. Stop
instead if a decision only the user can make blocks progress, after
reporting it, or after 150 turns.
```
