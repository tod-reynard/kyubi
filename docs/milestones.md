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

Status: **proposed**, 2026-11-29. Nothing has been built yet.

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

**Models.** The main session runs on Opus 5.5. Verus proof work goes to
the `verus-prover` subagent
([.claude/agents/verus-prover.md](../.claude/agents/verus-prover.md)),
which runs Fable 5.2 at `xhigh` effort. Every verification attempt
records its model and effort in
[verification-ledger.md](verification-ledger.md), so the ledger shows
which model did what (R8).

**Goals.** Run each milestone in auto mode with `/goal` and the
milestone's exit condition. The condition is checked by a small model
that reads the session's output and runs nothing itself, so every clause
names a command whose result the session prints. Every condition ends
with a turn limit, and the template below adds two clauses against the
cheapest way to make verification pass.

The template, filled in per milestone below:

```text
/goal <milestone exit condition>; and the session has printed
`git diff --stat` for the milestone's commits showing no change to any
verified crate's trusted.rs that the user has not approved; and every
changed spec fn, requires and ensures is shown in a diff and the ledger
entry for it is written; or stop after <N> turns
```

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

**Exit condition.**

```text
/goal `just check` exits 0 on Windows and prints that it ran rustfmt,
clippy, cargo-deny and cargo verus verify --no-cheating for both
workspaces; and `cargo build` of kyubi-core with plain cargo exits 0;
and the open-questions.md entries for Q13 and Q50-Q57 record what the
build showed; or stop after 40 turns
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

**Exit condition.**

```text
/goal `just verify` exits 0 with every layout operation proved and no
trusted.rs change; and docs/verification-ledger.md has the layout's
entry with model and effort; and `kyubi-ctl launch`, then `kyubi-ctl do`
for a split, a move into the left dock and a tab merge, then
`kyubi-ctl snapshot` prints the expected regions and focus; and
`kyubi-ctl screenshot` writes a PNG the session has opened; and
`just check` exits 0; or stop after 80 turns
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
- Q41, Q71, Q72, Q73 and Q74;
- Q91 and Q99.

**Needs answered first:**

- Q22 (identifiers at rest in plain text);
- Q25 (what the log redactor redacts);
- Q27 (where the tracing filter comes from);
- Q28 (Windows platform calls).

**Exit condition.**

```text
/goal `just e2e` exits 0 and its output shows a test that logs a
fixture account in to the local tuwunel, sends a message and reads it
back from a scripted peer; and the D23 header test passes; and
`kyubi-ctl` does the same live, ending with `kyubi-ctl snapshot`
showing the message; and `just check` exits 0; or stop after 80 turns
```

## M3. Several accounts and settings

**Delivers.**

- **Several accounts live in one window**
  ([accounts-and-crypto.md](accounts-and-crypto.md)): the merged room
  list with the account filter, panels bound to contexts, and account
  markers.
- **The verified settings resolver**, its properties and its ledger
  entry.
- **Settings files** in JSONC and TOML, with lossless editing and
  validation. YAML follows the outcome of Q8.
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

**Exit condition.**

```text
/goal `just verify` exits 0 with the settings resolver's properties
proved and its ledger entry written; and `just test` exits 0 including
the round-trip property tests for JSONC and TOML (and YAML if Q8 says
so); and `just e2e` shows two fixture accounts live at once, each
sending and reading in its own panel; and `just check` exits 0; or stop
after 100 turns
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
  CI runners).

**Needs answered first:**

- Q30 (pluggable transports);
- Q103 (hiding from screen capture by default);
- Q104 (IPv4-only binding behind IPv4-only VPNs).

**Exit condition.**

```text
/goal `just leak-test` exits 0 and its output shows it failing on a
deliberately injected direct request and passing without it; and
`just e2e` shows an account logging in over the kyubi-tor helper; and
the egress decision's properties verify with their ledger entry
written; and the fingerprint golden tests pass; and `just check` exits
0; or stop after 100 turns
```

## M5. Encryption complete

**Delivers.**

- **Cross-signing**, verification flows, key backup and recovery, and
  the MSC4153 defaults
  ([accounts-and-crypto.md](accounts-and-crypto.md)).
- **Room-key sharing between own accounts** (D12): MSC4268 on invite,
  plus the local export and import under the verified key-share policy,
  each with its ledger entry.
- **The end-to-end encryption scenarios** running against the harness.

**Closes:**

- the key-sharing spike;
- the key-share part of *Verified core*.

**Settles:**

- Q9 and Q10 (imported keys and backup, imported keys under strict
  trust);
- Q12 (device names under OAuth);
- Q34 (re-decryption after a key import).

**Needs answered first:**

- Q21 (the shape of a key-share opt-in);
- Q70 (what a failed history share does to an invite).

**Exit condition.**

```text
/goal `just e2e` exits 0 and its output shows the E2EE scenarios
passing: two accounts verify each other, a backup restores on a new
device, MSC4268 shares history on invite, and a local key share lets
the second account decrypt with the shared-key badge; and the
key-share policy verifies with its ledger entry written; and
`just check` exits 0; or stop after 120 turns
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
  [verification.md](verification.md#order-of-work)'s order, plus the
  verified islands the ledger suggests.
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

**Exit condition.**

```text
/goal every features-and-mscs.md roadmap row marked first release is
implemented and its tests pass under `just test` and `just e2e`; and
the accessibility checks pass; and `just verify` exits 0 with a ledger
entry for every verified component; and the release-artifact check
passes on a release build; and `just check` exits 0; or stop after 150
turns
```
