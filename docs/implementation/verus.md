# Verus in kyubi

This is the kyubi-specific companion to the generic `verus` skill in
[.agents/skills/verus/](../../.agents/skills/verus/SKILL.md). An agent
loads the skill for Verus itself (syntax, `vstd`, debugging,
cargo-verus, CI mechanics) and reads this file for kyubi's choices:
which crates are verified, the pins, where code goes, the commands, the
limits, the record-keeping and what a kyubi review adds. Where the
skill's defaults and this file differ, this file and the design
documents it links win, as the skill's first move says.

The design itself is [verification.md](../verification.md), and the
binding rules are in
[AGENTS.md](../../AGENTS.md#rules-that-bind-from-the-first-line-of-code).
This file restates neither at length. It links them and states only what
an implementer needs. Where this file and verification.md disagree,
verification.md decides, and this file is fixed in the same commit.

Status (2026-12-12): `kyubi-core` and `kyubi-socks` hold the verified
components listed in
[verification.md's summary](../verification.md#summary), each recorded
in [the ledger](../verification-ledger.md); both trusted modules are
still empty. An audit of what the proofs catch and miss is
[audits/2026-12-06-verus.md](../audits/2026-12-06-verus.md). Status
words follow [AGENTS.md](../../AGENTS.md#changing-the-design):
**decided** is backed by an accepted D-record, **proposed** is a
recommendation not yet depended on, **open** has a Q-number.

## Contents

- [What kyubi verifies](#what-kyubi-verifies)
- [Pins](#pins)
- [Crate configuration](#crate-configuration)
- [Module shape and naming](#module-shape-and-naming)
- [Public API, tokens and the Rust subset](#public-api-tokens-and-the-rust-subset)
- [Commands](#commands)
- [Limits and attributes](#limits-and-attributes)
- [The skill's proof conventions (D31)](#the-skills-proof-conventions-d31)
- [Specifications that catch a wrong rule](#specifications-that-catch-a-wrong-rule)
- [Placement, failure and sans-IO steps](#placement-failure-and-sans-io-steps)
- [The ledger](#the-ledger)
- [Kyubi gotchas](#kyubi-gotchas)
- [Worked example: a change to `split`](#worked-example-a-change-to-split)
- [Review checklist](#review-checklist)
- [Open questions](#open-questions)

## What kyubi verifies

Two crates are verified as a whole (**decided**,
[crate map](../architecture.md#crate-map),
[verification.md, The two verified crates](../verification.md#the-two-verified-crates)):

| Crate | Workspace | Holds | Depends on |
|---|---|---|---|
| `kyubi-core` | root workspace, under `crates/` | components 1 to 6 and 8 to 18 of [verification.md](../verification.md#summary), and every decision listed under [Decisions without a section yet](../verification.md#decisions-without-a-section-yet) once it has a section | `vstd` only |
| `kyubi-socks` | `tor/`, a separate workspace ([D5](../architecture.md#decision-records)) | component 7: the SOCKS5 subset parser and the credential-to-slot map | `vstd` only |

Both are pure: synchronous, deterministic, no I/O, no async, no GPUI,
matrix-sdk, ruma, tokio or serde. Randomness arrives as a seed argument
and time is never read.

`kyubi-core`'s modules are the ones in the
[summary table](../verification.md#summary): `layout`, `settings`,
`key_pool`, `ids`, `device_name`, `redact`, `gate`, `send`, `notify`,
`timing`, `appearance`, `egress`, `network`, `room_list`, `keys`,
`rich_text`, `attachment`, `account_state`, `invite`,
`key_verification`, `poll`, `thread_rules`, `space`, `registry`,
`timeline`, `renderer`, `composer`, `settle`, `announce`, `ctl`,
`timeline_list`, `members`, `theme`, `identity`, `palette`,
`custom_event`, `dirs`, `action_answer`, `room_tree`, `sync_restart`,
`log_filter`, `id_escape`, `emoji`, `log_order`, `log_select`,
`settings_search`, `room_order`, `readers`, `broadcast`, `readers`,
`copied`, `identity_reset`, `status_bar`, `message_search`, `person`,
`quiet`, `membership`, `switcher`, `space_order`, `moderation`,
`profiles`, `saved_layouts`, `wrong_account`, `message_heads`,
`message_text`, `message_times`, `message_arrivals`, `command`,
`reading`, `switch`, `levels`, `kept_read`, `database`, `room_sidebar`,
`lock`, `log_file`, `image_packs`, `command_search`, `account_edit`,
`reactions`, `link_browser`, `topic`, `knocking`, `taskbar`,
`log_badge`, `history_share`, `history_ahead`, `history`, `tab_keys`,
`encrypted_state`, `app_link`, `outside_link`, `choose_profile`,
`link_registration`, `link_command`, `link_list`, `ticks`,
`settings_outline`, `rich_paste`, `formatted_copy`, `media_limits`, plus
`trusted`. The names for components 8 to 18 are **proposed**. A new
decision gets its own module, or a fold into an existing one as
verification.md proposes, never a helper in the shell crate that needed
it. Kept sends (component 99) are `send_queue`'s. Message edits and
forwarding (component 93) are `message_edit`'s, completion (component
108) is `completion`'s, and a broadcast's message in its room's send
queue (component 91) is `broadcast_queue`'s. Which rooms a space keeps
out of a broadcast (BR-21 of component 49) is `broadcast_spaces`'s. What
a file gives away (component 125) is `exposure`'s. Sealed settings
(component 129) are `sealed_settings`'s. Key badges (component 154) are
in `keys`, in its `badges` module. The message a reply answers
(component 139) is `replied`'s. Vim keys (component 123) are `vim`'s.
How a sum is spelled (component 164) is `sums`'s. Long messages
(component 135) are `long_message`'s. Deleting many messages (component
176) is `sweep`'s. The account's own name and picture in one room
(component 182) are `own_member`'s. The profile network map (component
183) is `network_map`'s, the numbers of its controls (component 215) are
`map_controls`'s, what of it is shown (component 216) is `map_view`'s,
and its member lists (component 212) are `member_lists`'s. The redacted
source (component 188) is `source_copy`'s. One run at a time (component
211) is `reruns`'s. The message index (component 157) is
`message_index`'s. Beyond the two crates,
[D18](../architecture.md#decision-records) has agents also try
*verified islands*: synchronous kernels inside shell crates that touch
library types. The principle is **decided**; the mechanics and the four
candidates (in `kyubi-matrix`, `kyubi-tor`, `kyubi-settings` and
`kyubi-media`) are **proposed** in
[verification.md, Verified islands](../verification.md#verified-islands).
A crate that gains an island sets `verify = true`, pins `vstd` exactly
as `kyubi-core` does, keeps everything but the island outside
`verus!{}`, and is marked in the
[crate map](../architecture.md#crate-map) in the same commit. No island
ever adds a dependency to `kyubi-core` or `kyubi-socks`. The four
candidate crates are set up this way since 2026-12-07, each with an
empty trusted module. An island crate also lists the verified crate it
depends on (`kyubi-core`, or `kyubi-socks` in `tor/`) under
`trusted_crates`, so its run does not verify that crate again. It sets
`fmt-as-rust = true` as well, so that `cargo verus fmt` formats it with
rustfmt like the shell crate it is; the island's own files are listed in
the justfile's `islands` variable, and `just fmt` gives those to
`verusfmt --verus-only`.

Animated pictures (component 145) are `animation`'s.

The decoding process (component 153) is `kyubi-core`'s `decoding`.
Previews of rooms not joined (component 143) are `room_preview`'s: their
properties are `RV-`, and `PreviewPermit` (one request of a preview) is
one more of the capability tokens below. Text files (component 124) are
`text_file`'s. Smooth scrolling (component 179) is `glide`'s. How far
the wheel scrolls (component 219) is `wheel`'s, and where a zoom is
saved (component 220) is `appearance`'s.

Changed identities (component 155) are `identity_change`'s. The block of
a person (component 218) is `person_block`'s.

How the rails are arranged (component 162) is `rail_order`'s.

VPN exits (component 234) are `vpn_exits`'s.

The settings of several rooms (component 175) are `several_rooms`'s.
Cleaning up after a wave of spam (component 209) is `cleanup`'s,
changing a room's addresses (component 210) is `addresses`'s, and
upgrading a room (component 244) is `room_upgrade`'s.

Verification reaches as far as Verus can express and is never narrowed
to save effort
([Reach of verification](../verification.md#reach-of-verification-d18)).

An account's line (component 229) is `task_line`'s. What a change names
(component 236) is `event_lines`'s. The post-quantum upgrade of a
session (component 240) is `pq_session`'s, and what is said of it
(component 241) `pq_claim`'s. Which room keys go to the key backup
(component 251) is `key_backup`'s. The rooms a space lists (component
248) are `space_list`'s.

Quick reactions (component 165) are `quick_reactions`'s. Emoji that are
found (component 193) are `emoji_search`'s. Device trust (component 217)
is `device_trust`'s.

Received drawings (component 161) are `decoding`'s modules `drawing` and
`code_block`. SVG files the user sends (component 232) are
`attachment`'s module `svg`.

Property tests of the verified crates do not live in them, so the crates
keep `vstd` as their only dependency (**proposed**,
[Property tests in the shell](../verification.md#property-tests-in-the-shell)).
`kyubi-core`'s tests live in the shell crates that consume each
component (the table there names them), and `kyubi-socks`'s tests live
in `kyubi-tor`. An island crate holds its own tests, including those of
its trusted library specifications.

Bots' commands (component 160) are `bot_command`'s, and the buttons
under their messages (component 170) are `bot_button`'s. Changes of the
room (component 177) are `changes`'s.

## Pins

[verification.md, Pins](../verification.md#pins) is authoritative
(**decided** by [D1](../architecture.md#decision-records)); read it
before starting, since a Verus update changes it first. As checked there
on 2026-11-28: Verus `release/0.2026.11.22.1ce6a59` (commit
`1ce6a59bd727`), Rust `1.100.0` with rustfmt and clippy,
`vstd = "=0.0.0-2026-11-22-0344"` in both workspaces, Z3 4.16.0 from the
release zip, verusfmt 0.7.4. These match the release the skill's
snippets are quoted from, so its examples apply as written.

- One `rust-toolchain.toml` at the repository root governs both
  workspaces; `tor/` has none of its own (**proposed**,
  [Pins](../verification.md#pins)).
- cvc5 and Singular are not used, and kyubi's proofs must not need them
  ([Pins](../verification.md#pins)). So no `by (integer_ring)` proofs,
  which need Singular.
- The release zips and their SHA-256 digests are in
  [Release archives](../verification.md#release-archives). The crates.io
  `cargo-verus 0.0.0` placeholder is never installed.
- An update follows [Updating Verus](../verification.md#updating-verus):
  its own pull request, one commit moving the toolchain, both `vstd`
  pins, both lockfiles, the CI release name and digests, and the pin
  table. A Rust bump also checks that cargo still honours the layout
  opt-out `just verify-heavy` sets on Windows, or that the Verus release
  reads the argument file
  ([The rustc argument file on Windows](#the-rustc-argument-file-on-windows-2026-12-13)).
- The development machine already has these tools
  ([AGENTS.md, The toolchain](../../AGENTS.md#the-toolchain)). Do not
  install other versions over them.

## Crate configuration

From
[verification.md, Crate configuration](../verification.md#crate-configuration):

- `[package.metadata.verus] verify = true` in `kyubi-core` and
  `kyubi-socks` (**decided**) and in any island crate (**proposed**).
- `trusted_crates = ["vstd"]` in each verified crate's metadata (in both
  manifests since M0). It saves the re-verification of `vstd`: the gate
  on `kyubi-core` took 59 s with it, against 3 to 6 minutes without
  ([Q51](../open-questions.md#settled-by-a-test-or-prototype),
  2026-11-29).
- kyubi uses only the metadata keys `verify` and `trusted_crates`. Any
  other key is copied from `metadata.rs`, not from `CARGO-VERUS.md`
  ([Metadata key names](../verification.md#metadata-key-names)).
- Both workspace roots (the repository root and `tor/`) carry the
  `unexpected_cfgs` declaration for `cfg(verus_only)`. Member crates use
  Cargo's documented form, a top-level `[lints]` table with
  `workspace = true`, not the guide's `[lints.rust] workspace = true`
  ([Cargo.toml](../verification.md#cargotoml)). Verified crates inherit
  the whole workspace lint table, which reaches and passes on code
  inside `verus!{}`
  ([Q56](../open-questions.md#settled-by-a-test-or-prototype)), and they
  use edition 2024
  ([Q55](../open-questions.md#settled-by-a-test-or-prototype)), both
  tested 2026-11-29.
- `cfg(verus_only)` appears only on `use` items and
  `cfg_attr(verus_only, verifier::...)` attributes, and a CI grep
  rejects any other occurrence (**proposed**,
  [The `verus_only` cfg](../verification.md#the-verus_only-cfg)).
- The trusted module is `src/trusted.rs`, declared at the crate root
  with `#[verus::trusted] mod trusted;` *inside* `verus! { }`. Outside
  the macro a plain `cargo build` fails with "cannot find module or
  crate `verus`", because only Verus registers that tool namespace;
  inside it the macro handles the attribute in both builds, and the
  module is trusted: an `assume(false)` in it passes the `--no-cheating`
  gate, while the same in a plain module fails with "`assume`/`admit`
  not allowed with `--no-cheating`" (tested 2026-11-29) (**proposed**,
  [One trusted module per verified crate](../verification.md#one-trusted-module-per-verified-crate)).
  Its expected content in `kyubi-core` and `kyubi-socks` is nothing. If
  a real need appears there, such as a `std` method `vstd` does not
  specify, the item goes in with a comment naming the upstream API, why
  it is needed and the test that exercises it. Library specifications
  are added only in an island's crate, and only those the island needs,
  each sourced, exercised by a test and listed one line per item in
  [What kyubi trusts](../verification.md#what-kyubi-trusts) and in the
  island's ledger entry. Every change to `src/trusted.rs`, in any crate,
  needs the user's review, and the commit says so
  ([D15](../architecture.md#decision-records)).
  `external_type_specification` is not rejected by `--no-cheating` at
  the pinned commit, so kyubi's rule and the `trust-audit` grep keep it
  there too ([Verified islands](../verification.md#verified-islands)).
  `vstd`'s own assumptions are trusted as a whole.

## Module shape and naming

- **Property IDs.** Every component has numbered properties with a
  prefix: `LT-` (layout), `SR-` (settings), `KS-` (key pool; KS-0 to
  KS-16 were D12's key share, superseded by D46), `ID-` (identifiers),
  `DN-` (device names), `LR-` (log redactor), `SX-` (kyubi-socks), `GT-`
  (gates), `SA-` (sending account), `NT-` (notifications), `TM-`
  (timing), `AP-` (appearance), `SC-` (screen capture), `EG-`, `LA-`,
  `NP-` and `RS-` (network decisions), `RL-` (room list), `KT-`
  (keyboard tools), `HS-` (sanitizer), `AT-` (attachments), `AS-`
  (account state), `IV-` (pending invites), `KV-` (verification
  actions), `PL-` (poll tally), `TH-` (thread rules), `SH-` (space
  hierarchy paging), `RG-` (registry duplicates), `EF-` (timeline
  filter), `RN-` (renderer choice and fallback row), `SL-` (the
  composer's draft), `IS-` (the idle settle rule), `AN-`
  (announcements), `CT-` (kyubi-ctl's decisions), `TL-` (the timeline's
  list), `BC-` (theme contrast), `MB-` (member order and filter), `CE-`
  (custom-event edits and reaction rows), `PN-` (pinned events), `RT-`
  (room tree), `UC-` (user colours), `PX-` (palette expansion), `SB-`
  (the navigator's sidebar), `DP-` (drops), `SY-` (sync restarts; `SR-`
  is the settings resolver's), `LV-` (the log viewer's query), `LO-`
  (the log table's order), `IE-` (identifier escapes), `EP-` (emoji
  presentation), `SE-` (settings search), `RD-` (row readers), `DK-`
  (docks and the centre's edits), `ZM-` (interface zoom), `PI-` (image
  previews, in `egress`), `PC-` (the pieces of a copied stretch), `IR-`
  (the identity reset), `BR-` (sending to several rooms), `AA-` (adding
  an account), `BA-` (the status bar), `MS-` (message search), `PV-`
  (the person panel), `QT-` (quiet and its reasons), `JL-` (joining and
  leaving a room), `QS-` (the quick switcher's order), `SO-` (a space's
  own room order), `MO-` (moderation), `IB-` (the inbox, in `inbox`),
  `PF-` (profiles), `RF-` (received files), `WR-` (what a re-encoded
  picture is written with, in `attachment`), `CM-` (completion, the
  emoji grid and stored drafts), `SV-` (names of saved layouts), `WA-`
  (wrong-account guards), `MH-` (message heads), `MT-` (message text),
  `TI-` (message times), `CL-` (the command language), `RR-` (reading a
  room), `SW-` (feature switches), `NL-` (notification levels), `DB-`
  (encrypted databases), `RB-` (the room's sidebar), `LK-` (the lock),
  `LE-` (log files), `IP-` (image packs), `PA-` (the palette's order),
  `AE-` (editing an account), `RX-` (reactions of one meaning; `RG-` is
  the registry's), `TP-` (a room's topic), `KN-` (asking to join, in
  `knocking`), `TB-` (the taskbar's icon), `TK-` (the keys when another
  tab is shown), `GL-` (smooth scrolling). The ranges are in the
  [summary table](../verification.md#summary). `LM-` is long messages.
  `AM-` is animated pictures.
- **Naming.** A `spec fn`'s doc comment states the requirement in prose
  and names its property ID. A lemma that carries a property has the ID
  in its name and doc comment, as in `lemma_lt3_split_adds_one_panel`; a
  helper lemma is private and named for what it states. Property tests
  cite the same IDs
  ([Verified components](../verification.md#verified-components)).
- **`CG-`** is the prefix of changes of the room (component 177).
- **`RP-`** is the prefix of the message a reply answers (component
  139).
- **`OL-`** is the prefix of a message on one line (component 184); the
  room list has `RL-` (component 14).
- **`SQ-`** is the prefix of kept sends (component 99).
- **Background tasks** (component 138) are the module `tasks`, and their
  properties are `BT-`. They decide whether another ban goes out after a
  cancel, so they are on the list of
  [high-stakes components](#specifications-that-catch-a-wrong-rule):
  BT-1, BT-4, BT-5, BT-7, BT-8, BT-17 and BT-18, what is sent after a
  pause, a cancel or a restart, what is asked about again, and what is
  written to the session file.
- **`TV-`** is the prefix of the theme lookup (component 156, module
  `theme_lookup`).
- **`TX-`** is the prefix of the parts a theme takes from others
  (component 199, module `theme_parts`).
- **The move of the data folder** (component 149) is the module
  `data_move`, and its properties are `DM-`. A wrong answer deletes
  every account's encryption keys, so it is on the list of
  [high-stakes components](#specifications-that-catch-a-wrong-rule):
  DM-1 to DM-7 and DM-9.
- **`TW-`** is the prefix of see-through surfaces (component 171, module
  `see_through`).
- **`HC-`** is the prefix of strengthened colour schemes (component 172,
  module `strong_scheme`).
- **`FT-`** is the prefix of the fonts a theme brings (component 173,
  module `theme_fonts`).
- **`MX-`** is the prefix of what a file gives away (component 125).
- **`BO-`** is the prefix of bot commands (component 160).
- **`BB-`** is the prefix of bot buttons (component 170).
- **`AF-`** is the prefix of what an address says (component 167).
- **`TC-`** is the prefix of ticks (component 174).
- **`HX-`** is the prefix of sharing history with somebody already in
  the room (component 186).
- **`HA-`** is the prefix of sharing the history of a space's rooms
  ahead with an invitation (component 189).
- **`HN-`** is the prefix of a room's number (component 205, in
  `inbox`'s `number` module).
- **`MR-`** is the prefix of the settings of several rooms (component
  175; `SR-` is the settings resolver's).
- **The privacy audit** (component 126) is the module `privacy_audit`,
  its properties are `PD-`, and what restoring a default changes (PD-10)
  is among those that need two statements each.
- **When an account is connected** (component 146) is the module
  `connect_when` with `connect_when::apart`, and its properties are
  `CW-`. It decides what connects, so it is on the list of
  [high-stakes components](#specifications-that-catch-a-wrong-rule):
  CW-1, CW-3 to CW-5, CW-9 to CW-15, CW-17 and CW-18.
- **`TR-`** is the prefix of the picture of an account's Tor circuit
  (component 227, the module `tor_circuit`).
- **`BQ-`** is the prefix of a broadcast's message in the send queue
  (component 91).
- **`HY-`** is the prefix of recently run commands (component 100, the
  module `recent`).
- **`KW-`** is the prefix of the operating system in a key binding's
  `when`, in `keys` (component 120).
- **`SD-`** is the prefix of sealed settings (component 129).
- **`PO-`** is the prefix of the poll form (component 181, in `poll`'s
  `form` module).
- **`VX-`** is the prefix of VPN exits (component 234, module
  `vpn_exits`).
- **`KB-`** is the prefix of key badges (component 154).
- **`PB-`** is the prefix of the block of a person (component 218).
- **`PQ-`** is the prefix of post-quantum sessions, in `pq_session` and
  `pq_claim` (components 240 and 241).
- **`BK-`** is the prefix of which room keys go to the key backup
  (component 251).
- **`LU-`** is the prefix of the badge of the log's button (component
  151).
- **`ST-`** is the prefix of encrypted room state (component 185).
- **`VI-`** is the prefix of Vim keys (component 123).
- **`KL-`** is the prefix of app links, in `app_link`, `outside_link`,
  `link_registration`, `link_command` and `link_list` (component 141).
- **`CP-`** is the prefix of the wish to choose a profile (component
  225).
- **`QR-`** is the prefix of quick reactions (component 165).
- **`ES-`** is the prefix of emoji that are found (component 193).
- **`ME-`** is the prefix of message edits, deletions, failed sends and
  forwarding (component 93).
- **`MI-`** is the prefix of the message index (component 157).
- **`DC-`** is the prefix of the decoding process (component 153).
- **`DS-`** is the prefix of received drawings (component 161), and
  **`SG-`** of SVG files the user sends (component 232).
- **`HF-`** is the prefix of fetching old messages (component 187),
  **`HL-`** of letting go of them (component 191), and **`KR-`** of
  which account keeps a shared room (component 192).
- **`BL-`** is the prefix of the limits of received media (component
  197).
- **`TF-`** is the prefix of text files (component 124).
- **`AV-`** is the prefix of which avatars load and are kept (component
  180, module `avatar_queue`).
- **`RA-`** is the prefix of how the rails are arranged (component 162).
- **`VS-`** is the prefix of the servers that a link names (component
  221, module `link_servers`).
- **`SU-`** is the prefix of how a sum is spelled (component 164).
- **`SP-`** is the prefix of spell checking (component 233).
- **`DV-`** is the prefix of device trust (component 217).
- **`DL-`** is the prefix of deleting many messages (component 176).
- **`WD-`** is the prefix of how far the wheel scrolls (component 219),
  and **`ZW-`** of where a zoom is saved (component 220, in
  `appearance`).
- **`OM-`** is the prefix of the account's own name and picture in one
  room (component 182).
- **`NM-`** is the prefix of the profile network map (component 183,
  module `network_map`), **`MC-`** of the numbers of its controls
  (component 215), and **`MV-`** of what of it is shown (component 216).
- **`RC-`** is the prefix of the redacted source (component 188).
- **`CU-`** is the prefix of cleaning up after a wave of spam (component
  209).
- **`AD-`** is the prefix of changing a room's addresses (component
  210).
- **`UP-`** is the prefix of upgrading a room (component 244).
- **`CH-`** is the prefix of the rooms a space lists (component 248,
  module `space_list`).
- **`TQ-`** is the prefix of an account's line (component 229, module
  `task_line`).
- **`EL-`** is the prefix of what a change names (component 236, module
  `event_lines`).
- **`RU-`** is the prefix of one run at a time (component 211, module
  `reruns`).
- **`ML-`** is the prefix of the network map's member lists (component
  212, module `member_lists`).
- **`OU-`** is the prefix of the settings outline (component 195, module
  `settings_outline`).
- **`OI-`** is the prefix of the own master key (component 238, module
  `own_master`), and **`GV-`** of what hangs from it (component 239,
  module `trust_chain`).
- **`PM-`** is the prefix of what a paste puts in (component 223), and
  **`FC-`** of the shape of a formatted copy (component 224).
- **A new property** goes into its component's section of
  verification.md in the same change as the code that proves it. A
  decision without a section gets one, with numbered properties, before
  its code lands
  ([Decisions without a section yet](../verification.md#decisions-without-a-section-yet)).
- **Module order and `closed` specs** follow the skill's
  [crate-design.md](../../.agents/skills/verus/references/crate-design.md#module-shape-spec-next-to-exec)
  (rules 15 and 16, D31). verification.md's sketches write
  `open spec fn`; they are unchecked sketches and do not decide the
  default.
- **The layout tree** is a flat arena with generational IDs, not a `Box`
  tree ([D8](../architecture.md#decision-records)). Its type invariant
  cannot be broken temporarily, so multi-step edits work on an inner
  field with private pre- and postconditions and re-establish the outer
  invariant on return
  ([Precondition-free public APIs](../verification.md#precondition-free-public-apis)).
- **`exec_spec_verified!` and `exec_spec_unverified!`** are not used
  (**proposed** here; no design document has evaluated them). Adopting
  either is a design change to verification.md first.
- **No tracked or ghost-resource state.** None of the component designs
  in verification.md uses it; their capability tokens are exec structs
  with private fields. This is an observation of the current designs,
  not a recorded rule. A design that needs tracked state is a change to
  its component's section.

## Public API, tokens and the Rust subset

The rules in
[How the shell uses the core](../verification.md#how-the-shell-uses-the-core)
(**proposed**) apply to both crates and to islands. In short:

- Public exec functions have no `requires`; private ones may.
  `scripts/verus-api-check.py`, in `just verify`, enforces it (D75).
- Structured state (`Layout`, `LayerStack`, `KeyPoolPermit`,
  `CredentialMap`) has crate-private fields and a
  `#[verifier::type_invariant]`.
- Outside data enters through a checked constructor that returns
  `Result` and is proved to return `Ok` exactly when the input is well
  formed (LT-12, SR-0, SX-4).
- Errors are enumerated `Result` reasons that the shell maps to UI text.
  The core never panics on any input, and every component lists totality
  as a property.

**Capability tokens** are `KeyPoolPermit` (a pooled decryption),
`SendPermit` (message), `ReceiptPermit` (receipt or typing notice; the
account's actor turns it into the `OwnReceipt` its calls take),
`TypingStop` (the end of a typing notice), `RequestPermit` (a step of a
verification request), `GateOpening` (the opening of a Tor account's
connect gate), `EgressPermit` (a route off the machine),
`AttachmentPermit` (an upload), `FilePermit` (one use of a received
file's bytes), `Plan` (a message to several rooms, in `broadcast`),
`HierarchyPermit` (a page of a space's hierarchy), `SpaceEditPermit` (an
edit of a space's children), `SharePermit` (giving one person the keys
of one room's older messages), `AheadPermit` (the same along with an
invitation to a space, or after it without another question),
`ShareOrderPermit` (one space's order, written into its account data),
`LeavePermit` (leaving one room, one way), `KnockPermit` (asking to join
one room, with one reason or none), `ActPermit` (one act on one person
in one room), `DeletePermit` (the deletion of the message at one place
of a list), `EditPermit` (one edit of a room's settings), `LevelsPermit`
(one edit of its power levels), `AclPermit` (one server access list for
one room), `Clear` (the next request to one of several rooms, in which
all that is left to do still is as it was shown), `EditWrite` and
`LevelsWrite` (such a request with moderation's permit for it),
`OwnWrite` (such a change of one of Kyubi's own settings),
`RevealPermit` (something the automation endpoint shows in clear),
`ReplacePermit` (the rename of an encrypted copy over its database),
`DecodePermit` (one file for one decoding process), `Request` (that
file, as the process is asked for it), `Again` (the second request for a
file) and `Authorized` (a SOCKS connection). Each has private fields, no
public constructor other than its verified decision function and no
`Clone`, and the shell's effect function takes it by value. The core
cannot make the shell ask for a token, so a shell integration test
checks each effect path
([Property tests in the shell](../verification.md#property-tests-in-the-shell),
[testing-and-automation.md](../testing-and-automation.md)).

`ReachPermit` (an invite or a direct chat to one user) is such a token
too.

`WorkTicket` is one more: one step of the renaming or deletion of a
profile, or the move of an account, which `Work::done` takes back.
`RemovalPermit` is one more: it takes the name of an account's device
away, and its `RemovalRequest`s are the two renames that do it.
**The Rust subset** is
[Rust subset inside `verus!{}`](../verification.md#rust-subset-inside-verus)
(**proposed**). The kyubi-specific points:

- No `unsafe` code, so the guide's `unsafe fn` wrapper pattern is not
  available and every public function falls under the API scan (D75): no
  `requires` on a public exec function, no `impl Trait` return, no
  public trait inside `verus!`.
- No public traits with specs (rule 17, D31); behaviour that varies goes
  in an enum the core matches on.
- Geometry and weights are integers, never floats; floating-point pixel
  geometry stays in the shell under EX-1. Avoid `dyn` in public
  signatures.
- Maps are `Vec`-backed or keyed by `String` or integer types.
  `HashMap<String, V>` with the default hasher needs no trusted
  assumption; a custom key type would need one in `src/trusted.rs`,
  which is expected to stay empty, so use the key types `vstd` covers or
  a `Vec`-backed map.
- Derives inside `verus!{}` work: `Debug`, `Clone`, `Copy`, `PartialEq`,
  `Eq` and `Default` build, behave as Rust's and verify
  ([Q13](../open-questions.md#settled-by-a-test-or-prototype), answered
  2026-11-29). `Clone`, `Copy`, `PartialEq`, `Eq` and `Default` may be
  derived where a type needs them, though never `Clone` on a capability
  token. `Debug` and `Display` are written by hand in the `fmt` module
  outside `verus!` ([D30](../architecture.md#decision-records)), and
  serde is out because the core depends on `vstd` alone.

## Commands

Cargo options go before `--`, Verus options after.

**On CI.** Agents run none of these on the developer's machine unless
its user asks ([D93](../architecture.md#decision-records)). Push the
branch, then start the command with `on-ci.yml` and `-f setup=verus`
([Anything else on CI](../testing-and-automation.md#anything-else-on-ci)).
Several commands in one run, or several runs at once on branches with
different attempts, save waiting: each run first spends about a minute
on its setup. A push of a working branch runs the gate below on the
crates changed, and the notes further down on local runs hold for a
person who builds locally.

**Iterate** on one function, without `--no-cheating` (the skill's gotcha
5):

```sh
cargo verus focus -p kyubi-core -- --verify-only-module layout --verify-function split --expand-errors
cargo verus focus --manifest-path tor/Cargo.toml -p kyubi-socks -- --verify-only-module <module> --verify-function <function> --expand-errors
```

**Gate** before calling work done, unfocused, with `--no-cheating`
([No-cheating mode](../verification.md#no-cheating-mode)), then the API
scan ([API-safety check](../verification.md#api-safety-check), D75);
`just verify` runs all of it:

```sh
cargo verus verify -p kyubi-core --fwd-verus-args-to roots -- --no-cheating
cargo verus verify --manifest-path tor/Cargo.toml -p kyubi-socks --fwd-verus-args-to roots -- --no-cheating
uv run --no-project python scripts/verus-api-check.py
```

The island crates take the same gate form, `-p kyubi-settings` and
`-p kyubi-media` (in `just verify`, and in `just check` when the island
or `kyubi-core` changed, D83), and `-p kyubi-matrix` and, with
`--manifest-path tor/Cargo.toml`, `-p kyubi-tor` (in
`just verify-heavy`, which only CI runs: those two check matrix-sdk's
and arti's graphs under the Verus driver; on Windows through cargo's
layout opt-out, passing there since 2026-12-13:
[The rustc argument file on Windows](#the-rustc-argument-file-on-windows-2026-12-13)).
To check an island's spec without its crate's graph, build a scratch
crate outside the repository that depends on the libraries the island
names and on `kyubi-core` or `kyubi-socks` by path, with the island's
file and its trusted module copied in: the settings, media, timeline and
Tor islands each ran that way in under three minutes cold (2026-12-07).

CI's `verus-verify` job runs the workspace form instead, quoted from the
unchecked sketch in [verification.md, CI](../verification.md#ci):

```sh
cargo verus verify --workspace --fwd-verus-args-to roots --check-toolchain -- --no-cheating
cargo verus verify --manifest-path tor/Cargo.toml --workspace --fwd-verus-args-to roots --check-toolchain -- --no-cheating
```

The `--workspace` form works through the whole root graph (GPUI and
matrix-sdk included) but took 23 minutes cold, so CI narrows to the `-p`
gate form above through `just verify`
([Q50](../open-questions.md#settled-by-a-test-or-prototype),
2026-11-29). `--fwd-verus-args-to roots` is there because
`--no-cheating` rejects the `--is-vstd` that `vstd` receives: without it
the run fails with "`--is-vstd` is not allowed with `--no-cheating`"
(confirmed by a run,
[Q51](../open-questions.md#settled-by-a-test-or-prototype),
2026-11-29). `just verify` runs the `-p` gate form for both crates, with
`--check-toolchain` and `CARGO_BUILD_WARNINGS=warn`, because under Verus
`missing_docs` fires on the methods `verus!` adds to `pub` enums
([Q56](../open-questions.md#settled-by-a-test-or-prototype)).

**Erasure.** Plain `cargo build` and `cargo test` of both workspaces on
1.100.0, with no Verus on `PATH` (the `erasure` job; `just erasure`
builds both verified crates). Derives inside `verus!{}` (`Debug`,
`Clone`, `Copy`, `PartialEq`, `Eq`, `Default`) build, behave as Rust's
and verify under `--no-cheating`
([Q13](../open-questions.md#settled-by-a-test-or-prototype), answered
2026-11-29). Which build produces release binaries is
[Q50](../open-questions.md#settled-by-a-test-or-prototype).

**Format.** `cargo verus fmt` in each workspace, with verusfmt 0.7.4 on
`PATH`; CI runs `cargo verus fmt --check` in both.

**Windows.** The development machine is Windows, where Git for Windows'
`link` can shadow MSVC's `link.exe`. Run cargo from PowerShell, or put
the MSVC tools ahead of Git's `/usr/bin` on `PATH`
([verification.md, CI](../verification.md#ci)).

The gate, erasure and format commands are `just verify`, `just erasure`
and `just fmt-check`, all three part of `just ci`. `just lint` runs the
format check over the changed files only, and `just check` runs the gate
and erasure only for the crates a change can affect (D83). The full
pre-commit gate is in
[testing-and-automation.md](../testing-and-automation.md#what-an-agent-runs-before-committing).

### Iterating on one module, and string findings (2026-12-04)

Found while components 5, 16, 17 and 18 were proved, at the pinned
release; each is recorded in its ledger entry.

- **A module can be verified outside the crate.** The release's `verus`
  binary takes one file and its bundled `vstd`:
  `verus <file>.rs --crate-type=lib` (with `-V check-api-safety` until
  D75), 6 to 20 s a run, with no cargo lock to wait for and without
  compiling other agents' unfinished modules. A module that imports from
  the crate needs a stub for each import in the copy. The gate is still
  the run in the crate.
- **`cfg(verus_only)` is not set there**, so a `use` of a specification
  function under it is missing in such a run. Writing the path where it
  is used (`vstd::utf8::encode_utf8(..)`) works in both.
- **The plain build refuses what Verus accepts**: an unguarded `use` of
  a specification function, and a variable read only by an invariant.
  Rustdoc refuses an intra-doc link to a specification function or a
  lemma from the documentation of an exec item; write the name in code
  font without the link.
- **`str::chars` panics the API-safety check** (`vir/src/safe_api.rs`,
  line 212), as `String == String` does. Read `as_bytes()`. (Until D75:
  see the findings of 2026-12-12.)
- **`String::as_bytes` has no specification**; `as_str().as_bytes()`
  has. `str::len` is specified over the UTF-8 bytes and `str::is_empty`
  over the characters.
- **A `str` cannot be sliced** without a call that carries a `requires`
  or an unspecified result. Return a byte count proved to be a character
  boundary (`vstd::utf8::is_char_boundary`) and let the shell slice.
- **A string literal's characters** come from `reveal_strlit("...")`,
  one call a literal. A specification table of many literals is cheap to
  reveal and expensive to unfold: mark it `#[verifier::opaque]`, split
  it into parts of about 16 behind an opaque dispatcher, and `reveal`
  only where a proof reads it. Two lists of 256 words took 150 s as two
  `if` chains and 4 s in parts.
- **Clippy's pedantic lints on exec code**: `u64::from(x)` for a
  widening cast and `matches!` for a match that answers `true` or
  `false` both verify; a narrowing cast takes
  `#[expect(clippy::cast_possible_truncation, reason = "..")]`.

### Findings of 2026-12-05

Found while Matrix links (component 4) were proved, at the pinned
release; each is in that ledger entry.

- **`via` is a keyword.** A variable named `via` is a syntax error at
  the start of a `decreases` or `ensures` clause. Name it otherwise; a
  field or a method may keep the name.
- **Bytes do not become a `String` in the core.** vstd specifies no safe
  `from_utf8` and no `char::from_u32`, and `from_utf8_unchecked` is
  `unsafe`. `u8 as char` verifies and covers ASCII: push the bytes one
  at a time, and `vstd::utf8::is_ascii_chars_encode_utf8` gives the
  bytes of the result (`ids::percent::ascii_string`). Decoded bytes that
  may be any UTF-8 stay a `Vec<u8>` under a type invariant
  ([Q144](../open-questions.md#for-the-user)).
- **UTF-8 validity can be checked in verified code.**
  `ids::percent::utf8_ok` is proved equal to `vstd::utf8::valid_utf8`
  with vstd's `partial_valid_utf8` as the loop invariant. Use it; do not
  write a second one.
- **A byte-string literal (`b"via="`) has no value in a specification.**
  An array of byte literals has. Clippy's `byte_char_slices` then asks
  for the byte string, so the module expects that lint with the reason.
- **`use_type_invariant` on a value bound out of a `Result` or an
  `Option`** inside a `proof` block is refused. Read the invariant where
  the value is made and pass the fact up in `ensures`.
- **`==>` binds tighter than `<==>`.** Write `a ==> (b <==> c)` when
  that is meant; a `bit_vector` assertion gives no hint that it proved
  another formula.
- **The standalone `verus` binary takes `--cfg verus_only`**, which
  makes the `cfg(verus_only)` imports visible in such a run. A root file
  that holds `pub mod ids;` inside `verus!` verifies a module together
  with its submodules outside cargo.
- **`--time-expanded --output-json`** prints the rlimit units each
  function took. A function near 30 million passes one run and fails the
  next; split it before it is committed.
- **A measure must not go below zero.** For an `int` measure the check
  is `0 <= new < old`, in a specification function and in a loop alike:
  `decreases i` fails for a call with `i - 1` at `i == 0`, and
  `decreases count - reach` fails when the last step passes `count`.
  Write `i + 1`, or the difference or 0.
- **`x as int < y` does not parse** in a clause: the `<` is read as the
  start of generic arguments. Put the cast in parentheses.
- **A `proof` block that ends a branch, and a `match` whose second arm
  only returns**, are refused by clippy's pedantic lints
  (`semicolon_if_nothing_returned`, `single_match_else`). Write an
  `if let`, and put the proof of a step ahead of the statement it
  supports, about the value that statement will make (`timing::select`,
  `keys::hints::reading_order`).
- **The standalone run is not the gate.** A lemma passed three runs of
  the `verus` binary on a copy and failed in the crate, where the
  solver's context differs. Name the terms a nonlinear step is about
  instead of leaving two products to be recognised as equal.

Found by run F6 of the same day (account state, the kept tab, the
actor's decisions, the `matrix.to` writer); each is in its ledger entry.

- **`as_str().as_bytes()` in one expression is refused by clippy**
  (`redundant_as_str`), and `String::as_bytes` alone has no
  specification. Bind the `&str` in one statement and call `as_bytes` on
  it in the next (`ids::UserId::as_bytes`).
- **`Option::unwrap_or` is specified and passes the API-safety check.**
  Clippy's `manual_unwrap_or` asks for it in place of a `match` with two
  arms (`room_list::required_level`).
- **An `if let` over a tuple of two options verifies**, where
  `single_match_else` refuses the `match` (`send::ReceiptWatch::step`).
- **`--verify-function` takes a method with its type's name** when
  another function's name holds the method's: `SendSession::check`, not
  `check`.
- **A fact about another module's type comes from an accessor.** Each
  typed identifier's `as_bytes` states in its `ensures` that the bytes
  are what its grammar accepts, so `ids::uri` needs no
  `use_type_invariant` on a type of `ids`, which was not tried.
- **A session's flag is core state with a private field**, changed only
  by the step that reads it (`send::SendSession`, `send::ReceiptWatch`):
  the shell holds the value and cannot set it.

Found by run F7 of the same day (the decisions the M6 shell tasks had
written in shell crates); each is in its ledger entry.

- **verusfmt lays out a `matches!` badly after `&&` or in a `let`**: its
  arguments land at the statement's indent. Give the test a private
  function with an `ensures` (`announce::rows::adds_at_end`,
  `notify::report::follows_a_sync`).
- **A generic enum verifies and passes the API-safety check**, with a
  generic specification function and a generic private exec function
  over it (`notify::report::Read<T>`). No derive on a generic type was
  tried.
- **Text is put together with `String::new`, `push_str` and `push`**,
  whose specifications give the view as a concatenation. A ghost
  sequence of the parts joined so far, with the two facts about `push`
  (`drop_last` and `last`) asserted before each append, carries a join
  through a loop (`notify::report::posted_text`).
- **A harness of the new blocks is faster than a copy of the crate.**
  The release's `verus` binary took 6 to 10 s on a root file that holds
  the new code with stubs or copies of what it imports, against 76 to
  108 s on a copy of the whole crate with `--verify-only-module`. The
  copy is still needed for a module that leans on another module's
  lemmas (`egress::open` on `egress::link`).
- **Clippy 1.100's pedantic `assert_is_empty`** refuses
  `assert!(v.is_empty())` in a test. Compare with a typed empty array
  (`let none: [usize; 0] = [];`): `assert_eq!(v, [])` does not infer a
  type.
- **Verus refuses a `let` chain** (`if a && let Some(x) = y`): "Verus
  does not currently support `let` expressions in conditions". Clippy's
  `collapsible_if` asks for one where an `if let` is the whole body of
  an `if`. Bind the option first, with `Option::as_ref` under the
  condition and `None` otherwise, and match it with one `if let`
  (`notify::report::posted_text`).

### Findings of 2026-12-06

Found by run F8 (the owner's decisions of that day and the decisions the
M6 shell work had left in shell crates); each is in its ledger entry.

- **Clippy's `manual_map` asks for a closure.** An `if let` chain whose
  last `else if let` gives `Some` and whose `else` gives `None` is
  refused, and the form clippy wants (`Option::map` with a closure) is
  one exec code does not take. Match on the pair of options
  (`space::collapse_target`).
- **A generic struct verifies and passes the API-safety check**, with
  public fields, a generic specification function, a generic exec
  function and a generic lemma over it (`send::Held<T>`,
  `send::hold_send`).
- **Division by a literal needs no lemma.**
  `(now - set_at) / 60_000 < minutes` proved a property stated as
  `now < set_at + minutes * 60_000` over mathematical integers without a
  hint, and without wider arithmetic in the exec code
  (`notify::dnd_holds`).
- **A result that follows a failure in the same run is not to be
  trusted.** With `false` planted in several functions of one module, an
  untouched lemma that came after two failing functions was reported as
  failing; verified alone with `--verify-function`, in the same file, it
  passed. Check a surprising failure alone before changing the proof.
- **`false` planted in a helper and in its caller tests only the
  helper.** The caller then proves anything. Plant one function a run,
  or plant the callers again alone.
- **`verusfmt` on a file outside the repository** fails with "rustfmt
  failed" unless it is run from the repository's directory, where rustup
  picks the pinned toolchain.

### Findings of 2026-12-07

Found by the first run of the verus-specifier
([D71](../architecture.md#decision-records)): the frozen specs of NT-16,
SA-15, SH-14, SH-15 and `kyubi-core::ctl`; each is in its ledger entry.

- **Slices of byte slices and structs with borrowed fields pass the
  API-safety check.** `&[&[u8]]` and `&[AccountSeen<'_>]`, whose fields
  are `&'a [u8]`, are arguments of public functions, and a specification
  function takes `Seq<&[u8]>` and `Seq<AccountSeen<'_>>` (`ctl`). Text
  compared as its UTF-8 bytes needs none of `str`'s methods.
- **A `pub` item in a private submodule needs its re-export.** Clippy's
  `unreachable_pub` refuses a `pub const` of `notify::report` that
  `notify` does not `pub use`. Verus accepts it, so only the lint stage
  shows it.
- **A helper of a private submodule is shared by a `pub(crate) use`.**
  `settings::seqs::bytes_eq` is proved once; `settings` re-exports it to
  the crate and `ctl` calls it, where earlier modules each wrote a
  comparison of their own.
- **A frozen spec's loop takes a `decreases` and no invariant.** Verus
  then reports the body's obligations (postconditions, index bounds,
  overflow) and nothing about the specification, and counts the loop
  apart from its function: thirteen functions gave 17 errors.
  `Vec::is_empty` is specified, which clippy asks for in place of a
  comparison of `len()` with zero, and clippy takes a `match` on
  `len()`.
- **A prefix and a role compared with byte literals verify without a
  hint**: `has_acct_prefix` against `seq![b'a', ..].is_prefix_of(..)`,
  and `dialog_role` with two arrays through `as_slice` and `bytes_eq`.
- **A new module is drafted fastest outside the crate.** A root file
  with `pub mod ctl;` and a copy of the one function it imports ran in
  about 10 s with the API-safety check, against three and a half minutes
  for the gate while another agent was building.
- **A run can be answered from another worktree's build** in a
  `target/check` that several worktrees share (gotcha 10 below). Since
  2026-12-07 each worktree's `just check` builds into its own.

Found by the verus-prover's run on those frozen specs, the same day:

- **A slice's length bound reaches a loop through `slice.len()` in its
  invariant.** vstd marks `<[T]>::len` `allow_in_spec`, and its axiom
  `axiom_spec_len` bounds the length by `usize::MAX` only where
  `spec_slice_len` appears. An invariant over `text@.len()` left
  `at + i` in `ctl::occurs_at` open to overflow; the same invariant
  written with `text.len()` closed it.
- **A pass over a list proves through a helper over its first `n`
  items.** `spec_discovery_choice`, `spec_live` and `spec_open_dialogs`
  each got a private lemma stating the public lemma's clauses for the
  first `n` items, by induction over `n`; the public lemma calls it on
  the whole list, and the exec function's loop keeps its result equal to
  the specification function at the loop's place and calls the lemma
  after the loop.
- **`seq!` literals need their lengths asserted** before Verus sees that
  the empty sequence is neither of them; against a literal of another
  length it saw it unaided.
- **A trim pass in one run is cheap.** Commenting out every hint
  assertion at once and restoring those whose functions failed took
  three focused runs for 30 assertions, of which 11 went.

Found by the second run of the verus-specifier, the same day: the frozen
specs of CT-12, RL-20 and `kyubi-core::timeline_list`; each is in its
ledger entry.

- **`matches` with `&&` needs parentheses after `==>`.**
  `a ==> b matches Some(x) && p(x)` is refused ("matches with && is
  currently not allowed on the right-hand-side of most binary
  operators"); write `a ==> (b matches Some(x) && p(x))`.
- **`if e matches Some(x) { .. }` does not bind `x` in the block.** In a
  proof, write `if let Some(x) = e { .. }`; `matches` binds only within
  its own expression.
- **A match-arm guard may call an exec function and index a slice.**
  `Some(at) if view_allows(view, panels[at]) => ..` takes its bound from
  the `ensures` of the call that gave `at`, passes the API-safety check
  and satisfies clippy's `manual_filter` (`ctl::find_panel`,
  `timeline_list::rests_at`).
- **State with `&mut self` steps and a `ghost struct` view verifies as
  written.** `timeline_list::PageWatch`, three booleans behind `View`,
  with `final(self)@ == spec_step(old(self)@, ..)` on each step, needed
  no hint, and neither did the lemmas over its three specification
  functions.
- **A `forall` over a specification function's arguments in an exec
  `ensures`** verifies when its trigger is that function
  (`room_list::strip_after` over every tab and list of spaces).
- **A model of a library call belongs in specification functions and a
  test.** `timeline_list` states what eyeball-im's `apply` leaves
  (`spec_applied`) and what a `ListState` call leaves (`spec_called`) as
  closed specification functions, proves them equal for the call it
  answers, and a shell test runs the real `apply` against the same call:
  no trusted assumption is involved.
- **Verus counts each failing loop apart again**: fourteen functions of
  `timeline_list` gave 20 errors in a harness run.

Found by the verus-prover's run on those three frozen specs, the same
day:

- **A loop that walks the way its specification recurs needs no lemma.**
  For `spec_rest_from`, `spec_rest_before`, `spec_left_from` and
  `spec_left_before` the invariant "the specification function at the
  loop's place equals it where the loop began" proves the exec function
  by one unfolding a step. A specification that recurs over a prefix
  while the loop walks forward (`spec_place_of`, `spec_key_place`,
  `ctl::spec_panel_numbered`) takes the invariant "no item before the
  loop's place matches" and the pass's helper lemma at each return.
- **The slice's length bound can come from a `len()` call elsewhere in
  the function.** `move_selection`'s `at + 1` verified without a hint,
  most likely because the function calls `rows.len()` in another arm and
  vstd's `axiom_spec_len` is triggered by that term (inferred, not
  isolated by a run); `selection_after`, which never calls
  `before.len()`, needed `assert(before@.len() == before.len())` for
  `was + 1`. The frozen-spec gate reported the overflow in
  `move_selection` with the same call in place, beside that function's
  failing postconditions, so it was most likely a report that follows a
  failure in the same function (the finding of 2026-12-06), not an open
  obligation.
- **A proof function that returns a value gives an `exists` its
  witness.** `timeline_list`'s TL-10 clause (`exists` an old row with
  the key) was proved through private lemmas that return the old row's
  place, by the same recursion as the specification function, which puts
  the witness's term in the proof. A lemma that states only the `exists`
  was not tried.

Found by the third run of the verus-specifier the same day (M6 R2-B: the
frozen specs of ST-11 and ST-12, ID-15, NP-9, EG-21 to EG-24 and AT-9 to
AT-19); each is in its ledger entry.

- **Lint the frozen spec and its tests before they reach the tree.**
  `just check` takes ten to twenty minutes on a busy machine, and three
  of this run's rounds were lost to clippy. A copy of `kyubi-core` in a
  crate of its own outside the repository, with the workspace's lint
  tables and `clippy.toml` copied into its manifest, lints in seconds;
  so does a second crate that depends on that copy and holds the new
  test files, under the same tables. The lints that fired: on the core,
  `too_many_arguments` at an eighth argument (`policy_check` expects it
  with its reason), `needless_pass_by_value` for an enum that is not
  `Copy` (`egress::preview_requested` takes `&Read<bool>`),
  `if_same_then_else` for two branches that keep (one condition with
  `||`), `cast_lossless` (`u16::from`), and `byte_char_slices` and
  `manual_range_contains`, which a module expects with their reasons as
  `ids` does; on the tests, `identity_op`, `match_like_matches_macro`,
  `trivially_copy_pass_by_ref`, an `assert!` on `is_empty`, and
  `case_sensitive_file_extension_comparisons` for `ends_with(".onion")`.
- **One module of the whole crate verifies outside cargo.** The
  release's `verus` binary on a copy of `lib.rs`, with
  `--verify-module <path>` for each module wanted, type-checks the crate
  and verifies those modules alone, about two minutes on a busy machine
  against four for a focused run in the crate. `--verify-only-module`
  with `--verify-function` checks one lemma.
- **`matches` with `&&` is refused on the right of `==>`**: "matches
  with && is currently not allowed on the right-hand-side of most binary
  operators". Put the conjunction in a `&&&` block in parentheses
  (`egress::isolated_slot`).
- **Two masks of one number need a hint.** Octal literals are accepted
  in specifications and exec code, but a clause that relates
  `mode & 0o077` to `mode & 0o070` and `mode & 0o007` is not proved
  without `by (bit_vector)` (`storage::mode_acceptable`).
- **A text set equal to a chain of `+` inside an implication is not
  promoted to extensional equality.** State it, and expect the proof to
  assert each case with `=~=`
  (`ids::uri::lemma_id15_format_writes_what_ruma_writes`).
- **A changed encoder can keep its proof.** ID-15 replaced the encoder
  of `format` by the one `format_matrix_to` already used; renaming the
  round trip's private helpers to the other encoder's lemmas verified on
  the first run, because both proofs had been written over the same
  private lemmas about pieces and stops.
- **A submodule uses its parent's private exec functions** and names its
  closed specification functions (`attachment::saved` calls `extension`
  and `neutral_name`). Whether a child module sees the body of a
  parent's closed specification function was not needed and not tried.
- **An answer that names shell-held state names it by an ID.**
  `isolated_slot` first answered a place in the list the shell passed. A
  place is stale once the list changes, and then names another entry; an
  ID is stale as "no such entry", which fails closed. A decision over a
  list the shell keeps is frozen with the rule for when the shell asks,
  adds and removes, written beside the function and walked through a
  failed and a late input (verification.md §13, "When the shell asks").

Found by the verus-prover's run on those frozen specs (M6 R3-B), the
same day; each is in its ledger entry.

- **A closed specification function of another module is uninterpreted
  in a proof.** `egress::ice` could not prove
  `!same_folded(turn(), turns())`, and Verus said "function is
  uninterpreted": `same_folded` is closed in `network`. A public lemma
  that states the body is the way in
  (`network::lemma_np1_comparison_is_ascii_case_insensitive` gives
  `same_folded` and `fold`). `ends_folded` had none, so `network` gained
  a crate-private one, `lemma_ends_folded`, which `attachment::saved`
  calls. A child module does see its parent's closed specification
  functions: `attachment::saved` unfolds `spec_neutral` and
  `spec_extension` of `attachment`.
- **A pass that pushes places needs only its invariant.** For
  `kept_places` and `ice_kept`, the invariant
  `kept@.map_values(|i: usize| i as int) == spec(at)` proved each push
  and the early return with no assertion; the extensional assertions
  first written after each `push` were trimmed. The helper lemma over
  the first `count` items needed the proof to name `before.contains(i)`
  in the step that pushes: the induction hypothesis is triggered on
  `contains`, and fired for the `i` at hand only once every case but the
  pushed place reached a branch that tests `before.contains(i)` (and
  takes the witness there). The first version tested it in an `else if`
  after `now.contains(i)` and failed; the assertion of the term added
  next was trimmed once the test stood on its own.
- **One `bit_vector` assertion can cover a branch.**
  `assert(P) by (bit_vector) requires kept == flags & 0x12;` over a
  `let` of the masked byte proved all six clauses of AT-13's lemma for
  one value of the flag; a constant mask of an octal literal
  (`0o700u32 & 0o070u32`) takes one too.
- **A trailing `proof` block was a sign of a hint not needed.** Clippy
  refused three of them (`semicolon_if_nothing_returned`, as the finding
  of 2026-12-05 says), and the trim pass found all three unneeded.
- **A scripted trim pass takes few runs.** Each candidate hint is an
  exact text the script removes from a scratch copy of the crate; with
  every candidate removed, one run of the release's `verus` binary over
  the eight modules (about 90 s) names the functions that fail, and
  rounds that remove one candidate from each of those functions at a
  time settle the rest. A last run with every removal together checks
  that hints unneeded one by one are unneeded together. Here 76
  candidates (assertions, lemma calls, and what their removal left
  behind) took 16 runs, and 45 went.

Found by the fourth run of the verus-specifier, the same day: the frozen
specs of SL-6 to SL-11, components 37 and 38, PL-20 to PL-25 and KT-12
to KT-18; each is in its ledger entry.

- **A script that runs the stages of `just check` apiece must export
  `CARGO_BUILD_WARNINGS=deny`.** The justfile sets it for every recipe;
  without it clippy prints its warnings and exits 0. Three frozen-spec
  commits went in with lints unseen that way and needed a fix-up commit.
  Count the `warning` lines of a clippy log, not its exit code alone.
- **Clippy's `missing_errors_doc` is on for `kyubi-core`**: a public
  function that returns a `Result` takes an `# Errors` section that
  names its property.
- **Clippy's `collapsible_if` asks for a `let` chain**, which Verus
  refuses (the finding of 2026-12-05, not tried again), also where an
  `if` holds only an `if let`, and where an `if let` holds only an `if`.
  Give the test a private function that answers `bool` or `Option` and
  use one `if` (`keys::conflicts::owned_by`, `unhandled_at`).
- **A `let ... else` verifies and passes the API-safety check.** It was
  not put before clippy: gotcha 14 says `question_mark` then asks for
  `?`, so the draft's one became a `match` on a pair of options before
  any lint run. An early `return Some(..)` inside an `if let`, with
  `None` after it, passes clippy (`keys::conflicts::in_text_at`); the
  `match` with a `Some` arm and a `None` arm that it replaced was not
  tried, on the finding of 2026-12-06 that `manual_map` refuses it.
- **A closed specification function of another module cannot be
  unfolded.** A lemma here that needs a fact about it takes a lemma of
  that module: `theme` reads `rich_text`'s luminance through two lemmas
  added there, and the lemma of PL-21 needs `timing`'s lemmas of TM-1
  and TM-9, though the exec function gets the same facts from
  `delay_in`'s `ensures`. Values are the other case: for a
  `compute_only` lemma here over a function of that module, the function
  is made `pub open(crate)`, as `bot_command`'s `spec_kept` is for
  `bot_button`.
- **A ghost enum with `nat` fields** serves as the event of a run for a
  lemma over every run of a state machine's steps
  (`poll::BackfillEvent`, `spec_backfill_run`); it exists in the plain
  build, so its module re-exports it and `fmt.rs` gives it a `Debug`.
- **The answer of a pass as the findings of its sites.** Where a
  function lists what holds at each of many places, a specification
  function from a place to an optional finding, and the list as those
  findings in the places' order, lets each property be a lemma about one
  place, with a single lemma that ties the list to the places
  (`keys::conflicts::spec_finding_at`, KT-18).

Found by the verus-prover's run on those frozen specs (M6 R4-B), the
same day; each is in its ledger entry.

- **A lemma over a `Seq` that turns a place into a `usize` needs a bound
  on the `Seq`'s length.** Verus reads `i as usize` for an `int` as
  `clip(usize, i)` (an expanded error shows it), which past `usize::MAX`
  is some other place, so `shown.contains(i as usize)` says nothing of
  member `i`. Three frozen lemmas (MB-1, MB-2, KT-17) could not be
  proved as written for that reason. The verus-specifier amended them
  the same day (below), with the length bounded by `usize::MAX` in their
  `requires`, and they verified. The exec functions are not affected: a
  slice's length is a `usize`.
- **An `assert forall` discharges a postcondition only over the same
  terms.** In `composer::lemma_behind_from` an `assert forall` written
  over a `let` name for `spec_behind(..)` passed, and the postcondition,
  the same formula over the expression, still failed: the postcondition
  is proved through a term that never becomes ground. Written over the
  expression itself it verified.
- **A lemma can fail with every one of its conclusions proved.**
  `--expand-errors` marked each of six clauses of a first
  `composer::lemma_before` as proved while the lemma failed ("Verus
  failed to prove an assertion even though all of its sub-assertions
  succeeded"); split into a lemma for membership and one for order, both
  verified. A lemma that drew five conclusions about one concatenation
  exceeded the rlimit; one lemma for the layout of its parts, with three
  private specification functions that name them, and one lemma for each
  conclusion verified, the largest at about 1.1 million rlimit units
  before the trim pass. `--time-expanded --output-json` gives each
  function's units under
  `"times-ms".smt."smt-run-module-times"[]."function-breakdown"[]`.
- **vstd's lemmas about `contains` after `push` and `+` are not
  broadcast by default**: `group_seq_properties` is not part of
  `group_vstd_default` at the pinned release.
  `broadcast use vstd::seq_lib::lemma_seq_contains_after_push;` at the
  start of a lemma's body brings one in for that lemma alone, and the
  plain build takes it.
- **Two lists of the same items, each strictly ordered, are one list**,
  and the order need not be total. MB-5 and BC-4 were proved by one
  induction: the first item of each list comes before every later item
  of its list, so by asymmetry the two first items are one, and the rest
  are lists of the same items. Give the membership equivalence a trigger
  on each side
  (`#![trigger one.contains(x)] #![trigger other.contains(x)]`), or the
  witnesses of one side are never found.
- **A unit function may not end in a `proof` block**: clippy's
  `semicolon_if_nothing_returned` refuses it, as it refuses one that
  ends a branch (the finding of 2026-12-05). Call the lemma before the
  last loop and carry its conclusion in the loop's invariant
  (`theme::check_surface`, `keys::conflicts::probe_findings`).
- **An `if` a trim empties may be the hint.** The trim pass took the
  assertions out of three `if`s and found each removal unneeded; taking
  out the then-empty `if`s as well failed the three proofs (a case split
  on the condition of a push in `lemma_before_from` and
  `lemma_behind_from`, and on an empty list in BC-3's lemma). Keep such
  a branch with its assertion, which says why it is there. Run a trim
  against a baseline with no error: here, with three frozen lemmas
  failing in the tree, it ran on a copy with their amendment applied, so
  that a failure in a round was that round's own. Both lemmas that
  clippy had moved out of a trailing `proof` block were among those the
  trim removed, as the finding above about trailing blocks would
  suggest.
- **A loop that returns what it read before the loop** needs the tie in
  its invariant: `override_at` returns from inside its loop, and its
  postcondition, about `probe`, failed until the invariant said
  `matched@ == probe.matched@`.

Found by the verus-specifier's review of that escalation, the same day;
each is in the ledger entries of the member order and of the keymap
conflict findings.

- **Kyubi's wording for a lemma that casts a place or a length of a
  `Seq` to `usize`:** the list's length in the `requires`,
  `members.len() <= usize::MAX`, as the lemmas of LT-37, TL-2, MB-1,
  MB-2 and KT-17 have it. A slice's view meets it
  (`s@.len() == s.len()`), so the lemma says no less of anything an exec
  function can be given. A bound on the place alone (`i <= usize::MAX`)
  holds of more lists, but only of ones no slice gives, and a count of
  places (MB-2) needs the length anyway. Putting the bound inside the
  specification function the exec function ensures would change a
  postcondition that is right as it stands.
- **The frozen spec's own run names such a cast.** Under a failing lemma
  Verus prints "recommendation not met: value may be out of range of the
  target type" for `i as usize`. A run of the release's `verus` binary
  on the frozen-spec commit's sources printed it for the lemmas of MB-1,
  MB-2, KT-13 to KT-15 and KT-17, before any proof was tried. The note
  goes when the lemma verifies, as those of KT-13 to KT-15 did, so read
  the notes of the frozen-spec run as well as its errors. A cast that
  stands on both sides of a clause (KT-13 to KT-16's
  `Some(probe as usize)`, against a specification function that makes
  the same cast) is harmless; one that stands on one side (MB-1, KT-17)
  or beside a count (MB-2) is not.
- **A counterexample can be proved before a spec is amended.** In a copy
  of the frozen sources outside the repository, a lemma that states the
  witness verified for each of the three clauses: for MB-2,
  `Seq::new((usize::MAX + 2) as nat, |i: int| m)` and the places
  `Seq::new((usize::MAX + 1) as nat, |k: int| k as usize)` meet
  `spec_shown` under the empty filter and differ in length. That tells a
  false clause from one that is only hard to prove, which is what the
  review of an escalation has to decide. Verus leaves the cast's value
  past the range open: `((usize::MAX + 1) as usize) == 0` does not
  verify, so a witness must hold whatever the cast gives.

Found by the fifth run of the verus-specifier the same day (M6 R4-C: the
frozen specs of AS-9 to AS-15, ST-13 to ST-17, KV-9 to KV-12, LT-44 to
LT-46 and MK-2 and MK-3); each is in its ledger entry.

- **`just check` stops at the core's gate on a frozen spec**, so the
  `kyubi-socks` gate and `just erasure` never run in it. Run both after
  it with `CARGO_TARGET_DIR` set to what `scripts/check-target.sh`
  prints, the first with `just verify`'s own command line. In the same
  directory `cargo clippy -p kyubi-core --all-targets --locked`, with
  `CARGO_BUILD_WARNINGS=deny`, lints the core alone in seconds, before a
  full run finds the same lint minutes later.
- **A `ghost enum` stays a type in the plain build.** Its `use` is not
  under `cfg(verus_only)`; the `use` of a specification function is
  (`account_state::edges` with the parent's `StepModel`).
- **A second machine beside a proved one.** New events that contradict a
  proved "no step ..." lemma get a ghost model of their own that holds
  the old one as a variant (`EdgeModel::Step(StepModel)`), with one
  lemma that the old steps are unchanged in it. The old model, its step
  function and its lemmas stay as they are, and the property's wording
  in verification.md is narrowed to what its lemma always quantified
  over.
- **A copy of a function's inline `ensures` as an open specification
  function is proved from the function unaided**, quantifiers included
  (`layout::profile::transfer_contract` from `transfer`, both removed on
  2026-12-12 with D79; `open_contract` is one that is left). It gives
  lemmas over a contract something to name without changing the proved
  function, and Verus tells when the copy drifts.
- **A hard property goes into lemmas over contracts, in a file of its
  own.** The edits promise only what holds at their call; what holds
  over runs is stated in lemmas that require the contract, and nothing
  else imports the file, so a lemma that does not close holds up no
  other proof.
- **State with an `Option` of a private struct verifies as written**: a
  `View` to an `Option` of a ghost struct, a type invariant over it and
  `&mut self` steps that assign the field (`storage::Removals`). A
  concatenation of `seq!` literals is unfolded for one index without a
  hint, and not for a quantifier over two.
- **A token that is taken back** makes "reported once" a matter of types
  (`RemovalTicket` into `Removals::done`, `CrossQueryPermit` into
  `cross_sign_permit`). Clippy's `needless_pass_by_value` is expected
  there with that reason.
- **`final(self)@` does not take a comma.** Broken over lines the way
  verusfmt breaks other calls, with a comma after `self`, it is a syntax
  error; put the clause in a `&&&` block.
- **More of clippy on exec code.** `let ... else` verifies and is what
  `manual_let_else` asks for where the function returns neither an
  `Option` nor a `Result`; an `if let ... else` satisfies
  `single_match_else`; `Option::unwrap_or(false)` satisfies
  `manual_unwrap_or_default`; `manual_map` fires on a `match` and on an
  `if let` with an `else` alike, and an `if let` that assigns a variable
  set to `None` before it passes; `cast_possible_truncation` fires on
  `usize % 8` cast to a byte and not on `u32 % 8`.
- **More of clippy on the tests.** `panic!` is refused in a helper
  outside a `#[test]` function, and the scratch crate does not show it;
  `assert!(r.is_ok())` is refused (`assertions_on_result_states`), and
  so is `matches!(r, Ok(_))` in its place; compare `r.err()` with
  `None`. A deliberate discard of a `Result` is a named binding, since
  `let _ =`, `drop` and `.ok()` are each refused.
- **`AcctId::new` is not a `const fn`**, as nothing declared in `verus!`
  is, so a test builds its accounts at run time.
- **A script that inserts text after an anchor is run twice safely only
  if it first looks for its own text.** One of this run's edit scripts
  stopped at a later anchor and was run again; every passage whose
  anchor was still there went in a second time, into a commit. The check
  is one line (`if new in text: return`), and a count of each inserted
  heading after the run shows what it missed.

Found by the verus-prover's run on the marker position (M6 R5-C), the
same day; it is in that ledger entry.

- **A count over a list without duplicates is a set's size.** "A
  permutation of 0 to n gives each number its place" needs no
  permutation: the list's `to_set` has the list's length
  (`unique_seq_to_set`), the orders below a bound are a subset of
  `Set::<u32>::range(0, bound)` and the rest of `range(bound, n)`,
  `vstd::set_lib::lemma_len_subset` bounds each and
  `lemma_set_disjoint_lens` adds them, so each bound is met. The u32
  range needs a second case for a list longer than `u32::MAX`, which a
  specification allows. The link from a recursive count to the set's
  size is one induction that states the set of the list with one more
  item (`markers::lemma_position_counts_the_smaller`).

Found by the verus-prover's run of M6 R5-C on the other parts (the
account state's edges, the removal, cross-verification and profiles in
the layout); each is in its ledger entry.

- **Draft on a copy while the gate runs.** `just check` wants a still
  tree for its ten minutes. A copy of `kyubi-core`'s `src` in a scratch
  directory, verified with the release's `verus` binary and
  `--verify-module`, let the next part's proofs be drafted and trimmed
  meanwhile; the finished file was copied back, formatted and gated.
- **Lemmas over a copied contract need little.** The six lemmas of LT-45
  and LT-46, stated over `open_contract`, `transfer_contract` and
  `close_account_contract`, verified on their first run with a witness
  `choose` for the list that names the account and one private lemma for
  each history list. That every panel after the edit is an old one with
  its facts, or the new one, was unfolded from `open_post`, `placed`,
  `closed_set_post`, `arrived` and `close_account_post` without a hint;
  five lemmas written to state it came out of the trim empty.
- **A list built by `take` needs its bound in hand.** `jumps_push` keeps
  `jumps.take(at)`, which says nothing past the list's end, so a lemma
  about its entries requires `at <= jumps.len()`; for `account_closed`
  that is a lemma that `keep` over a prefix keeps no more than over the
  whole.
- **A sequence written out as literals answers `contains` unaided.**
  `lemma_st14_the_order` needed no witness for the steps a plan holds
  and no assertion of the steps it lacks once `lemma_st14_the_plan` gave
  the four plans; its two quantifiers over pairs of places needed a
  lemma that gives the rank at any place as a function of the place.

Found by the verus-specifier's run of M6 R6-C the same day (the frozen
spec of component 39, `custom_event`); each is in its ledger entry.

- **`a matches Some(p) && b matches Some(q) ==> c` demands that `a` is
  `Some`.** The `&&` after a `matches` takes everything to its right,
  the implication included, so Verus reads the clause as
  `a is Some && (b is Some ==> c)`. A lemma of the draft had it in its
  `ensures` and was false whenever `a` was `None`. Write
  `a matches Some(p) ==> (b matches Some(q) ==> c)`. `matches` followed
  directly by `==>` reads as meant.
- **`--expand-errors` prints a clause as Verus read it.** On a lemma
  that fails it lists each conjunct with the binding structure spelled
  out (`!(old(one) is Some && true) ==> false` gave the finding above
  away), so a run of it over each lemma of a frozen spec checks the
  parse of every clause before a prover meets it. It is a heavier run
  than the gate's: on one lemma with an empty body and many quantifiers
  it spent the rlimit after about 50 s, where the gate reports two
  failed postconditions (`custom_event`'s lemma of CE-11).
- **Probe the lemmas before freezing.** A copy of the module outside the
  repository, with proof bodies written for the lemmas that need no long
  induction, took fourteen runs of the release's `verus` binary in nine
  minutes, seven of the module and seven of one lemma, and proved the
  lemmas of ten of the twelve properties that have one, with one clause
  assumed and one of a property's two lemmas left out; it found the
  clause above, which a type-check, the well-formedness checks and the
  shell tests had all passed, since none of them reads a lemma. The
  probe is thrown away: the proofs are the prover's, and the ledger says
  which statements were proved once.
- **Two mirrored "holds the same items" hypotheses loop.**
  `forall|i| exists|k| again[k] == held[i]` beside its mirror makes each
  instantiation a new term that triggers the other, and Verus spent its
  rlimit on a lemma with an empty body. Maps as lemma parameters say the
  same without a loop: `there: Seq<int>` with
  `again[there[i]] == held[i]`, triggered on `there[i]`, and `back` the
  other way.
- **A struct that holds a borrowing struct passes the API-safety check**:
  `EditSeen<'a>` with a `Stamp<'a>` field whose `id` is `&'a [u8]`, with
  `Clone` and `Copy` derived on both, as an item of a slice argument.
  Specification functions take `Stamp<'_>` by value.
- **A list of structs that each hold a `Vec` is built whole.** The
  frozen `reaction_row` makes each `ReactionGroup` complete and pushes
  it; pushing to the `Vec` of a group already in the row was not tried,
  since writing to an element of a `Vec` is among the calls gotcha 9
  lists.
- **Mutations of the core, run against the shell tests in the scratch
  crate, are a cheap check of the tests.** Six one-line changes of the
  module's bodies (a tie the other way, a dropped condition, the ID
  order reversed, the key left out of the count) took about half a
  minute each, and each failed two to four tests. A change no test fails
  would show a spec the tests cannot tell from a wrong implementation.
- **More of clippy on the tests**: `manual_is_multiple_of` refuses
  `n % 7 == 0` (write `n.is_multiple_of(7)`), and `type_complexity` a
  function that returns a `Vec` of tuples holding a `Vec` of tuples
  (name the parts with `type`).

Found by the verus-prover's run on component 39 (M6 R7-B), the same day;
each is in its ledger entry.

- **A `broadcast use` at the start of an exec function does not reach
  its loops.** `placed` and `group_of` failed on `contains` after `push`
  with `lemma_seq_contains_after_push` brought in there. At the start of
  a `proof` block at the end of the loop's body it reached the loop; a
  module-level one did too, but it reaches every function. Most likely
  because a loop's body is verified apart (the skill's gotcha 9);
  inferred, not isolated by a run.
- **A lemma over a `spec_fn` order serves several element types.**
  `custom_event::lemma_one_list<A>(before: spec_fn(A, A) -> bool, ..)`
  (two lists strictly ordered by a relation in which nothing comes
  before what comes before it, holding the same items, are one list)
  proved CE-11 and CE-9's second lemma over places, with
  `|p: usize, q: usize| spec_reaction_before(reactions, p as int, q as int)`,
  and CE-12 over `(u64, u64, Seq<u8>)` tuples. The caller proves the
  asymmetry with
  `assert forall|p, q| #[trigger] before(p, q) implies !before(q, p)`;
  the closure's applications unfolded without a hint.
- **Two lists that may hold an item twice are compared through what
  their items are, not through their places.** CE-12's rows of two lists
  of the same reactions were matched by each reaction's sender,
  timestamp and ID (`spec_values`), since the places differ between the
  lists.
- **A `map_values`'s length is not read off an equality of two mapped
  sequences.** Assert each side's `len()` against its source list first
  (`lemma_ce12_group`).
- **A lemma that returns a value can be called as a statement** where
  its `ensures` alone is wanted (`lemma_group_found(..);` in CE-11's
  lemma).
- **A trim pass takes more than one round.** The first, over every
  assertion and lemma call (298), removed 180 in 40 runs; four more,
  over what it had emptied (`if` blocks, `else` arms, chains of empty
  branches, bindings no line read any more), removed 53 of 63 in 15
  runs, and two lemmas came out with empty bodies (`lemma_group_holds`,
  `lemma_mine_once`). A binding no line reads can be the hint:
  `let to = there[x];` names the term that triggers the map's
  quantifier, and its lemma failed without it, so such a binding gets a
  comment that says what it brings in. No pass tried the `broadcast use`
  lines or the invariants: the function-level ones in `placed` and
  `group_of`, which the first finding above says do not reach the loops,
  are still there, untested.
- **The heaviest lemma's rlimit moved threefold with edits elsewhere.**
  `lemma_ce9_a_later_reaction_moves_nothing` took 7.8 million rlimit
  units in one timed run of the module and 2.5 million in the next, its
  body the same in both and 21 lines of the module changed elsewhere. It
  is the module's lemma to watch for the flakiness the finding of
  2026-12-05 about functions near 30 million describes.

### Findings of 2026-12-12

Found by the verus-prover's run on KV-13 to KV-16, AT-20 to AT-23 and
DN-9 to DN-13 (M6 task 3A), at the pinned release and without
`-V check-api-safety` (D75); each is in its ledger entry.

- **A `for` loop over `str::chars` verifies.** `device_name::typed`'s
  `blank` walks `for c in it: name.chars()` with the invariant
  `it.seq() == name@`. In the body the current character is
  `it.seq()[it.index()]`: the index has not yet moved past it.
- **`str::len` does not meet `encode_utf8`.** Its result is the length
  of `spec_bytes()`, which the proof could not tie to
  `vstd::utf8::encode_utf8(name@).len()`; `name.as_bytes()`'s view is
  that encoding. Clippy's `needless_as_bytes` then refuses
  `name.as_bytes().len()`: bind `let bytes = name.as_bytes();` first.
- **A quotient of literals takes `compute_only`.** The solver did not
  reduce `(2 * 3000 * 2048 + 4000) / (2 * 4000)` to 1536 inside a
  specification function's value; `assert(.. == 1536) by (compute_only)`
  did, one assertion a quotient (`attachment::encode`,
  `lemma_at21_cases`).
- **A product's grouping can need a hint.** A bound on
  `2 * (short * bound)` proved with `nonlinear_arith` did not reach
  `2 * short * bound` until an assertion said the two are equal.
- **A loop's invariant restates what the match bound.** Inside
  `match own_users { Some(list) => while .. }` the loop is verified
  apart, so the postcondition over `own_users` failed until the
  invariant said `own_users == Some(list)` (`key_verification::own`,
  `party`; the skill's gotcha on loop isolation).

### Findings of 2026-12-17

Found by the verus-prover's run on RT-1 to RT-12 and UC-1 to UC-6, at
the pinned release; the ledger entry is "Room tree and user colours,
verified".

- **`compute_only` over a `let` of the proof never ends.** The
  interpreter does not put in the value of a `let` in the same proof
  body; it keeps the sequence as a symbol and unfolds a recursive
  function over it for ever. The whole module's run hangs, even when
  `--verify-function` names another function. Give it literals, or a
  specification function without arguments that returns them: the trees
  of `lemma_rt_cases_folds` then compute within seconds.
- **`BTreeSet` and `BTreeMap` verify, with a well-formedness to carry.**
  `vstd::std_specs::btree::btree_set_wf` and `btree_map_wf` go into each
  contract and loop invariant that holds one. They need no hasher, so
  they suit the core, where a `HashSet`'s `RandomState` would read
  random numbers from the OS.
- **`while let Some(x) = stack.pop()` verifies**, with `invariant`,
  `ensures` and `decreases`. The invariant is checked before the `pop`,
  so a ghost variable keeps what the stack was before it.
- **A heavy lemma passes alone and fails in the module.** Four went from
  4 to 30 million units with edits elsewhere. What helped was to move
  the facts a step needs into a lemma of their own and to `hide` each
  definition that the induction only passes on.
- **A clone does not show that a recursive lemma ends.** To try a lemma
  without one of its hints, a renamed copy calls the original, so its
  own termination is never checked. Verify the trimmed module as it is
  afterwards. Give each copy `#[verifier::spinoff_prover]`, or all of
  them wait for one solver.

### Findings of 2026-12-19

Found by the verus-provers of the one-time audit's fixes (the key pool,
the settings resolver, the timeline filter, the announcer and the
keymap's conflict findings), at the pinned release; each is in its
ledger entry.

- **A `seq!` of one element and one of two are different terms.**
  `seq![a]` expands to `Seq::empty().push(a)`; with two or more elements
  it expands to an array literal's view (vstd `seq.rs`, `seq_internal`).
  A fact asserted over a `seq!` value may then not match the same value
  read through a struct field: assert it over the field
  (`lemma_ks45_cases` of the key pool). A `drop_last` of a longer
  literal needs `=~=` to meet a shorter literal; the settings resolver's
  proofs take `s.take(k)` instead. A sum `seq![..] + f(..)` works in a
  spec context.
- **Clippy keeps exec loops `while` after D75.** D75 lets new code index
  a `Vec`, but the workspace's clippy, with warnings denied, refuses
  `for i in it: 0..v.len()` when `i` only indexes `v`, or indexes it and
  is pushed (`needless_range_loop`), and a `for` that returns its first
  match (`manual_find`). Clippy's suggestion, `v.iter().take(n)`, would
  need vstd's prophetic `Take` specification. So the provers write such
  loops as `while` loops, or pass the index to a helper that reads it
  (`timeline::registers_at`).

### Findings of 2026-12-26, changes of the room

- **Two closures with one text are two functions.** A closure in a
  specification that captures a variable is not equal, to the solver, to
  the same closure written again in a lemma, so a fact about
  `s.filter(|x| f(x, a))` proved there does not reach the code's. Give
  the predicate a name and an argument, or state the lemma over the
  sequence the closure made.
- **`if let ... && ...` is refused** in verified code at the pinned
  release. Nest the two.

### Findings of 2026-12-22

Found by the verus-prover's run on PC-1 to PC-9, at the pinned release;
the ledger entry is "Copied text, verified".

- **Clauses that name witnesses for each other feed the solver without
  end.** "Every piece ends at an end of a mask" and "every mask's start
  has a piece" each hand the other a new term. `copied_pieces`, whose
  proof is five lemma calls, ran out of its rlimit while `spec_copied`,
  which says the same once more, was unfolded beside them: 264 million
  units under a raised limit. With `hide(spec_copied);` as the first
  statement of the exec function it took 0.2 million. `hide` works there
  as in a proof, and the lemmas carry whatever the hidden function would
  have given. The same line took `lemma_pc_other_masks_in_values`, 20
  lemma calls of which ten end in that function, from 25 million units
  to 4.
- **Find such a cause by leaving clauses out.** One `on-ci.yml` run gave
  a scratch copy of the module eight variants (a clause and its lemma
  call left out, the function hidden or not), each on one function with
  `--rlimit 200` and `--output-json --time-expanded`, and printed the
  units of each, in about four minutes with the setup.
- **A scripted trim must judge a hint by its own function.** The units
  of untouched lemmas moved several times over between two runs of the
  module. Two trims that kept a hint because the module's total or
  another lemma had grown kept some 15 that a third, which asked only
  the hint's own function, took out.

Found by the verus-prover's run on the identity reset, at the pinned
release; both are in its ledger entry.

- **A recursive run over prefixes loops under a quantifier over its
  inputs.** With
  `forall|i| waits(run(start, inputs.take(i)), #[trigger] inputs[i])` in
  hand, unfolding `run` of a prefix names `inputs[i - 1]`, the prefix's
  last input, which triggers the quantifier for `i - 1`, which names the
  run before it, and so on until the rlimit is spent. Give the unfolding
  one lemma (`lemma_run_one_more`) and the quantifier another that hides
  the run (`lemma_waited_one_more`), and `hide` it where the two meet
  (`lemma_goes_on_to_the_end`).
- **One history lemma carries many properties of a run.** A lemma that
  returns, for the stage before input `j`, the places of the inputs that
  led there (`lemma_history`: the begin, the taken keys, the signing,
  the deletion) gives every `exists` over runs of IR-1, IR-4, IR-5 and
  IR-6 its witness, by one induction whose step is one `spec_step`. The
  lemmas that follow from it are a call or two each.

Found by the verus-prover's run on AA-1 to AA-10, at the pinned release;
the ledger entry is "Adding an account, verified".

- **The Linux release runs in a cloud container.** Its zip, checked
  against [the digest](../verification.md#release-archives) and unpacked
  under `/tmp`, verified one module of `kyubi-core` without cargo:
  `verus <copy>/lib.rs --crate-type=lib --edition 2024 --cfg verus_only --verify-only-module add_account`.
  It took about 95 s on the whole crate and 60 s on a crate root that
  declares only the 13 modules this one reaches; nearly all of it is
  reading the crate, and 9 s the solver. So several runs side by side
  cost little more than one, and a trim pass can test one hint of each
  function in every run. The gate stays CI's.
- **A dotted quad's bytes are read through one lemma.** The clauses of
  `ids::ipv4_split` are about subranges. `lemma_quad_bytes` turns them
  into facts about the host's own bytes once, and every other proof
  about a host starts from those.

Found by the verus-prover's run on MT-1 to MT-8, the same day; the
ledger entry is "Message text, all but one clause proved".

- **A clause whose outer trigger stands only below an inner quantifier
  does not follow from itself.**
  `forall|k| #![trigger s[k]] 0 <= k < s.len() ==> exists|e| p(s[k], e)`
  fails as a postcondition of a lemma that has the same clause as its
  only `requires`. In the goal `s[k]` occurs only inside the `exists`,
  so nothing outside a quantifier names it, and no fact triggered on
  `s[k]` fires (the cause is inferred, the failure was run). Within a
  body, `assert forall .. by` proves it, since the block can name
  `s[k]`; an `ensures` has no such place. In a spec, give the `exists` a
  name, `==> q(#[trigger] s[k])`, or put a condition on `s[k]` before
  the `==>`: both verified. A stub that answers an empty list meets the
  clause and does not show the fault.
- **`compute_only` evaluates recursive specification functions over
  texts.** 59 values of `spec_addresses` and `spec_start`, on texts of
  up to 51 characters, passed at the first run. It does not turn a
  `char` into its code, so the text is written out as `u32` literals,
  and `reveal_strlit` with `=~=` says that the string has those codes.

### Findings of 2026-12-23, what a file gives away

Found by the verus-prover's run on MX-1 to MX-11, at the pinned release;
the ledger entry is "What a file gives away, verified".

- **A field of a type with an invariant takes no `push` in place.**
  Verus refuses `self.queued.push(id)` ("this function should be marked
  `no_unwind`"), and with it every method of the field that takes
  `&mut self` and may unwind, also where the invariant would hold after
  it. Swap the list out with `core::mem::swap` against an empty one,
  change the local and assign it back. The invariant is checked at the
  swap and at each assignment, so clear or set the other fields in an
  order that keeps it (`exposure::Checks`).
- **verusfmt 0.7.4 cannot parse a range beside another pattern.** A
  match arm `0x9003 | 0x9010..=0x9012` stops it ("Expected one of:
  COMMENT, pipe_str, if_str"); the numbers written out, a range alone in
  its arm, and ranges inside `matches!` pass. Clippy's
  `manual_range_patterns` does not ask for the range where the numbers
  of an arm have gaps.
- **A run of many calls needs one lemma about `take`.** For a state
  machine folded over a `Seq` of calls, a lemma that relates
  `calls.take(n + 1)` to `calls.take(n)` and `calls[n]`, called once for
  each place, proves the values after sixteen calls with no state
  written out between them (`exposure::lemma_mx10_a_queue_in_values`,
  3.7 million rlimit units).

### Findings of 2026-12-26, the poll form

Found by the verus-prover's run on PO-1 to PO-10, at the pinned release;
the ledger entry is "The poll form, verified".

- **`by (compute)` needs its values inside the `assert`.** A `let`
  before the `assert` is a symbol to it. A recursive specification
  function over a list that is only a symbol unfolds without end:
  `rust_verify` itself, not `z3`, ran for ten minutes with no message
  and took 4.5 GB. Put the `let` into the block that is asserted,
  `assert({ let form = ..; .. }) by (compute)`, and the same statement
  takes a moment.
- **A type whose invariant refuses an empty list** does not let its list
  be swapped out against an empty one
  ([above](#findings-of-2026-12-23-what-a-file-gives-away)). Swap the
  whole value against a new one, change the fields that were moved out,
  and assign the finished value to `*self`
  (`poll::form::PollForm::write`).

### Findings of 2026-12-23

Found by the verus-prover's run on MT-9 to MT-16, at the pinned release;
the ledger entry is "Message text, typed Matrix names, verified".

- **Hide the rule in a lemma of many values.** Each value is proved in
  an `assert .. by { .. }` of its own by `compute_only`, but the lemma's
  `ensures` names the rule once for each value, and the solver unfolds
  them all beside each other. Twenty values took 22 million units and
  nineteen took 17. With `hide(spec_names_alone);` as the first
  statement they took 1.3 and 1.7: congruence is all the solver needs
  there, and `compute_only` evaluates a hidden function all the same. So
  no such lemma has to be split into helpers that say its values again.
- **What a scan keeps from an earlier place needs its bound beside it.**
  The end of a name, looked up once and kept in a struct for later
  places, met the specification function and still failed
  `to <= text.len()`: the `ensures` of the function that found it gives
  the bound only where it is called. Put it into the invariant of what
  is kept (`message_text`'s `spec_ahead`).
- **A focused run through `on-ci.yml` needs
  `CARGO_BUILD_WARNINGS=warn`** to exit with 0: the workflow denies
  warnings, and Verus prints some on every run (`just verus` sets it). A
  proof's result is printed either way.

Found by the verus-prover's run on CL-1 to CL-22, at the pinned release;
the ledger entry is "The command language, verified".

- **`on-ci.yml` checks one module in under two minutes.** The run writes
  a crate root that declares only the modules this one reaches into the
  checkout, and calls `verus` on it as for AA-1 to AA-10 above. Verus
  took 23 s for the 354 proofs of `command` and its child modules, the
  rest is the setup.
- **A trim and a small crate root both hide a lemma near its limit.** A
  hint can go and the lemma still verify at nine tenths of its rlimit,
  and the same lemma takes more units, or fewer, from the whole crate's
  root. `lemma_dashes_end` passed at 27 of 30 million units from the
  small root and ran out in the gate. After a trim, read the units
  (`--output-json --time-expanded`) from `lib.rs` too, and split what
  stands above a third of the limit.
- **A text cut at the caret: compare steps, not texts.** CL-14 compares
  reading a draft with reading the draft cut at the caret. A private
  specification function, `spec_same_step`, says that both readers take
  the same step at a word; it is proved once for each kind of word, and
  one induction over the words is left (`command/cut.rs`,
  `command/caret.rs`).
- **To show a frozen lemma false, prove `false` from it.** A lemma that
  `ensures false`, builds the counterexample's table, asserts the
  premises and calls the frozen one verifies by itself, whether or not
  the frozen one does. It is the evidence to send to the specifier, and
  is not committed.

### Findings of 2026-12-23, conditions on the operating system

Found by the verus-specifier's run on component 120 and on D530's
amendment of component 2, at the pinned release; both are in their
ledger entries.

- **`when` is a keyword too.** A variable named `when` before
  `decreases` or in it is a syntax error, "expected an expression"
  (`decreases x when y via z` is Verus's grammar). A module, an enum's
  variant and an enum may keep the name in other cases of letters; the
  parameter is `cond` in `keys::when`.
- **A recursive specification function may call itself under a
  quantifier**, and over a tree of `Box`es: `spec_holds` recurs inside a
  `forall` over depths and an `exists` over places, with
  `decreases cond` alone, and `Box::new` builds a tree in a
  specification function.
- **A struct pattern without `..` works in a specification function**,
  and makes the compiler ask about a field added later (E0027, in a run
  of Verus and not in a plain build, which erases the function). Use it
  where a flag left out of a list would fail open, as in
  `settings::layer`'s `asks_room`.
- **A stub that takes an owned tree must use it.** Clippy's
  `needless_pass_by_value` refuses one that ignores or only borrows it,
  and `let_underscore_drop` a `let _ =` of it. Return it in one case.

### Findings of 2026-12-23, editing an account

Found by the verus-prover's run on AE-1 to AE-13, at the pinned release;
the ledger entry is "Editing an account, verified".

- **A trigger that stands only inside an `exists` is no term to match.**
  An `ensures` of the form
  `forall|i| .. ==> exists|k| listed[k].number == #[trigger] others[i]`
  failed although the same statement had just been asserted, and
  `--expand-errors` found every part proved. Once the solver has fixed
  `i` to refute it, `others[i]` stands only under the inner quantifier,
  so nothing instantiates the asserted one. Name the `exists` in a
  private specification function of `others[i]`
  (`account_edit::spec_listed`).
- **The same holds of an answer bound by `matches`.**
  `f(x) matches Ok(devices) && exists|i| #[trigger] devices[i] == ..`
  needs the answer named in the proof: `let devices = f(x)->Ok_0;` alone
  was enough (`lemma_ae5_others_keep_the_order`).
- **An attempt can run on CI without a commit.** The command of
  `on-ci.yml` may begin by unpacking a compressed patch of the working
  tree, `echo <base64> | base64 -d | gunzip | git apply`: the branch
  then holds only the finished proof. A patch of 700 lines is 10 kB, and
  GitHub takes 65 kB.

### Findings of 2026-12-25, the theme lookup

Found by the verus-prover's run on TV-1 to TV-10, at the pinned release;
the ledger entry is "Theme lookup, verified".

- **A product with a factor out of a specification function is no linear
  term**, also where that function answers a literal:
  `spec_tenfold(need) * other` held by luck in some runs and seeds and
  failed in others. One lemma that names the factor in a `match` and
  asserts `tenfold * other == 45 * other` in each arm gives the rule
  with literals, and every later proof uses that lemma
  (`theme_lookup::lemma_contrasts_are`).
- **`hide` comes before `reveal`** in a body. After a `reveal` it is
  refused ("this Verus builtin header should go at the beginning of the
  function body").
- **A walk over the steps of a search, in values, takes a bound on each
  side.** No step is unfolded: where the contrast fails for two greys it
  fails for every grey between them, so one lemma passes over up to 256
  steps at once (`theme_lookup::lemma_greys_passed`).

### Findings of 2026-12-23, image packs

Found while image packs (component 118) were proved, at the pinned
release.

- **A lemma over a `Vec::insert` takes the new list item by item.** With
  `after == before.insert(at, i)` in its `requires`, a lemma that a
  sorted list stays sorted cost 5 to 11 million rlimit units by the
  solver's seed. With the length, `after[at] == i` and a `forall` for
  each side in its place, it cost 0.7 to 1.4 million, and the exec
  function proves those facts unaided (`image_packs::lemma_inserted`).
- **A trim checked with one seed can go too far.** A hint counted as
  unneeded when the module verified without it; the worked example then
  met the resource limit with three seeds of four. Run the trimmed text
  with several (`-V spinoff-all --smt-option smt.random_seed=<n>`).
- **A walk over a literal list of six entries is not unfolded by fuel.**
  `reveal_with_fuel` of two such specification functions met the limit.
  The lemma that says what the walk finds, called for each entry, gives
  the values (`image_packs::lemma_ip1_to_ip3_by_example`).

### Findings of 2026-12-25, renaming and deleting a profile

Found while PF-17 to PF-24 (component 92) were proved, at the pinned
release.

- **`==` between two values of a derived enum whose variants have fields
  proved nothing in exec code.** `ticket.step == run.current()` left a
  contract that needs the equality open; a private function that matches
  the pair, with `r == (a == b)`, closed it
  (`profiles::work::same_step`).
- **`let Some(Run { profile, task }) = .. else` is refused by the plain
  build's lints.** `verus!` writes the shorthand out, and
  `non_shorthand_field_patterns` fires. Bind the struct and read its
  fields.
- **`by (compute)` on a recursive function over `Seq` literals ran for
  minutes** and was stopped. A specification function that walks the
  lists by index, unfolded with `reveal_with_fuel`, and a lemma that
  ties it to the recursive one, proved 14 runs in one function
  (`profiles::work::lemma_pf23_renames_in_values`).
- **A state machine with one step function takes one lemma for an
  event.** `lemma_event` says that the state and the answer after event
  `n` are `spec_work` of the state before it. Each statement about whole
  runs is then an induction that returns the place where the run began,
  one for each kind of run (`profiles::work::lemma_deletion_so_far`,
  `lemma_rename_steps`).

### Findings of 2026-12-23, text files

Found by the verus-prover's run on TF-1 to TF-21, at the pinned release;
the ledger entry is "Text files, and opening one, verified".

- **State what holds of neighbours over two places.**
  `forall|k| 0 < k < rows.len() ==> .. rows[k - 1] .. #[trigger] rows[k]`
  names `rows[k - 1]`, which triggers it again, and so on: five lemmas
  over `lemma_rows` ran out of their rlimit. With
  `forall|j, k| #![trigger rows[j], rows[k]] k == j + 1 && .. ==> ..` no
  new term is made, and all five passed with 0.3 to 1.3 million units.
- **Two string literals differ unaided; a `seq!` and a literal do not.**
  `"pdf"@ != "txt"@` needs no hint, so `!spec_text_extension(seq![..])`
  over 78 words follows from one `assert(seq![..] =~= "pdf"@)` after
  `reveal_strlit("pdf")`. That a word does not begin with `"text/"` does
  need its first differing character named.
- **`by (compute)` over a recursive function on a list of characters did
  not end** (`spec_text_rows`, stopped after 200 s). Fuel does:
  `reveal_with_fuel` of the inner functions in the `by` block of one
  assertion a row, with no more fuel than that row needs. Fuel for the
  whole text at once took 19 million units for eight characters.

### Findings of 2026-12-23, merged reactions

Found while reactions of one meaning (component 132) were proved, at the
pinned release.

- **A field of a list's item is borrowed mutably as it stands.**
  `merged[at].keys.push(i)`, `merged[at].own = ..` and a call with
  `&mut merged[at].people, &mut known[at]`, over a `Vec` of structs and
  a `Vec` of `BTreeSet`s, verify without taking the item out, and the
  other items are known to be unchanged (`reactions::merge_reactions`).
- **A clause of a two-variable `forall` that names one variable gets a
  `forall` of its own.** With the triggers `joined[a], joined[b]`,
  `!list.contains(joined[b])` was proved in an `assert forall` and not
  found by the same clause of the `ensures`: `--expand-errors` showed
  the goal split into its parts, and that part has no `joined[a]`, so
  most likely nothing matched the trigger (`reactions::lemma_joined`).
- **A specification that recurs from the end is carried over
  `take(i)`.** Each step needs one hint,
  `s.take(i + 1).drop_last() =~= s.take(i)`, and the end one,
  `s.take(s.len()) =~= s`.

### Findings of 2026-12-25, how a sum is spelled

Found by the verus-prover's run on SU-1 to SU-7, at the pinned release;
the ledger entry is "How a sum is spelled, verified".

- **A function's value at every place of a text is one computed
  assertion.** `(0..12int).all_spec(|at: int| p(at))` of
  `vstd::compute::RangeAll`, by `compute_only`, gives a
  `forall|at: int| 0 <= at < 12 ==> p(at)` through its broadcast lemma,
  once the proof names the closure's value at `at`
  (`sums::lemma_su4_values`). The text is a hidden specification
  function without arguments, not a literal.
- **`hide` is taken only at the start of a body.** Behind a `let` or an
  `assert` Verus stops with "this Verus builtin header should go at the
  beginning of the function body", which it calls a likely bug of its
  own.

### Findings of 2026-12-26, links from outside

Found by the verus-prover's run on KL-13 to KL-25, at the pinned
release; the ledger entry is "App links (links from outside, and
registering for them), partly verified".

- **A trigger over a `let` that a `match` or an `if` gives is dropped.**
  In
  `let line = match system { .. }; match words(line) { Some(words) => if exists|k| .. bad(#[trigger] words[k]) ..`,
  the `let` is put in its place, so the pattern holds an if-then-else.
  Z3 warns that `'if' cannot be used in patterns` and drops the pattern;
  the warning stands in the run's output without a file or a function,
  and is no error. That such an `exists` is false can be proved; that it
  is true cannot, with every term named. A specification function of its
  own for the part under the `match` cures it. Whoever writes a
  specification should prove once that such an `exists` can hold. In
  `kyubi-core::link_command` that function is `spec_reads_line`. A
  trigger that holds a list written out (`seq![..]`) is refused with an
  error; there too a specification function for the list cures it.
- **`compute_only` works out equality of characters, not their order.**
  `'a' == 'b'`, `seq![..]` with `+`, `take`, `skip`, `update`, `insert`
  and `remove`, a `match` and recursive functions are worked out.
  `'a' < 'b'`, `c as u32`, a view of a string literal, a closure and
  `contains` are not. So `kyubi-core::link_list` has each text once as
  its characters (`listed_line`), proved equal by `reveal_strlit`, and
  the rule once more without the others (`computed_put_in`), proved
  equal to the specification for every input.
- **`hide` steadies a proof that comes and goes.** A lemma that took 3
  million units went past the limit when an unrelated function changed
  in the file, several times in `link_list`. Hiding the functions that
  the lemma only passes on kept the module below 10 million units a
  function with six random seeds (`--smt-option smt.random_seed=<n>`),
  which is a quick test of it.

### The rustc argument file on Windows (2026-12-13)

CI's first `just verify-heavy` on Windows (run 47910437402, job
146946122807, 2026-12-07) stopped in `kyubi-matrix` with "Option
'edition' given more than once" (TODO.md, "verify-heavy on Windows").
Read on 2026-12-13 in the pinned sources, Verus at
[`1ce6a59`](https://github.com/verus-lang/verus/tree/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify/src),
cargo at
[`3acc79c0`](https://github.com/rust-lang/cargo/tree/3acc79c0c841844675bc53a605922dbfc441e750)
(the submodule of Rust's `1.100.0` tag), and rustc at `1.100.0`, and
reproduced on this machine:

- **Cargo 1.100 passes one `-L dependency=` per dependency.** Its new
  build-dir layout is always on since 1.100
  (`src/workspace/features.rs`: "build.build-dir-new-layout is now
  always enabled"). Each unit's output sits in
  `target/<profile>/build/<crate>/<hash>/out`, with no
  `target/<profile>/deps`, and `lib_search_paths` in
  `src/compiler/mod.rs` adds a `-L dependency=` for each library reached
  through the unit's dependencies (`dep_paths_for_args`). The command
  cargo gave the driver for `kyubi-matrix` in that run was 39,171
  characters, 33,057 of them in 403 such flags, past Windows' 32,767.
- **Cargo then hands rustc an argument file.** When spawning fails with
  `ERROR_FILENAME_EXCED_RANGE` (`E2BIG` on Unix), cargo runs the command
  again as `<RUSTC_WRAPPER> <rustc> @<file>`, the file holding the
  arguments one per line (`crates/cargo-util/src/process_builder.rs`,
  `build_command_with_argfile`).
- **The Verus driver looks at the arguments before rustc reads the
  file.** `run` in `rust_verify/src/driver.rs` (line 263) appends
  `--edition 2021` when no argument starts with `--edition`. The crate's
  own `--edition=2024` is inside the file, which rustc expands
  afterwards (`run_compiler` calls `args::arg_expand_all` in
  `rustc_driver_impl`), so rustc sees two and stops. Upstream's `main`
  had the same check on 2026-12-13 (line 280). Three other tests read
  the raw arguments, the `-vV` query in `rust_verify/src/main.rs` and,
  in `rust_verify/src/cargo_verus.rs`, cargo's `--crate-name ___` probe
  and the `proc_macro2` cfgs; only a long command line goes into a file,
  and those three are short. The other arguments the driver looks for
  (`--VIA-CARGO` and its own options) come from cargo-verus's
  environment variables and follow the file, so it sees them.
- **Reproduced on a short command line.** Cargo's test switch
  `__CARGO_TEST_FORCE_ARGFILE=1` sends every rustc command through a
  file: `cargo verus verify -p kyubi-core` with it stopped at `vstd`
  (edition 2021, a command of about 2,000 characters) with the same
  error, after 37 s.
- **Cargo's opt-out shortens the command line.**
  `__CARGO_TEMPORARY_BUILD_DIR_NEW_LAYOUT_OPT_OUT=1` restores the old
  layout: `target/<profile>/deps` and a single `-L dependency=` for it.
  With it `kyubi-core`'s gate (`--no-cheating`, into a fresh target
  directory) passed, 3987 verified and 0 errors in 8 min 1 s, and the
  driver's command held one `-L dependency=`. `kyubi-settings`, which
  imports `kyubi-core`'s `.vir`, passed the same way (0 verified and 0
  errors, as its gate reads on the new layout, in 3 min 42 s): the
  driver found the `.vir` beside its `.rmeta` in `deps/`. By the same
  arithmetic `kyubi-matrix`'s would be about 6,200 characters (inferred;
  not run). The variable is private and temporary (cargo's source calls
  it a "Temporary opt out that is not part of the public interface"), so
  it is known to hold for cargo 1.100 only, and a toolchain bump must
  check it again.
- **`just verify-heavy` uses the opt-out on Windows.** There it exports
  the variable and builds `kyubi-matrix` into `target/verify-heavy` and
  `kyubi-tor` into `tor/target/verify-heavy`, so the old layout never
  shares a target directory with the new one, and CI's Windows verify
  job runs it. Elsewhere the recipe is unchanged. CI's Windows verify
  job first ran it on 2026-12-13 (run 49147685512, job 151187089699, on
  `72d707c0`, a `ci/t15c-ci` push): `kyubi-matrix` and `kyubi-tor` each
  read 0 verified and 0 errors, and the step passed in 7 min 13 s with
  no argument-file error. The recipe does not trace its Windows branch;
  the step checking `kyubi-core` and every other dependency again, as in
  a new target directory, shows it ran.

Not filed upstream: posting is the owner's decision. The report, ready
to file at `verus-lang/verus`:

```text
Title: Driver adds a second --edition when cargo passes rustc arguments in an @argfile

When a rustc command line is too long for the OS (32,767 characters on
Windows), cargo retries it as `<RUSTC_WRAPPER> <rustc> @<argfile>`. The
driver's `run` (source/rust_verify/src/driver.rs, line 263 at release
0.2026.11.22.1ce6a59, line 280 on main) checks
`rustc_args.iter().any(|a| a.starts_with("--edition"))` on the
unexpanded arguments, finds none, and appends `--edition 2021`. rustc
then expands the argfile, which holds the crate's own `--edition=...`,
and stops with:

    error: Option 'edition' given more than once

Since cargo 1.100 such command lines are common: the stabilized
build-dir layout passes one `-L dependency=...` per transitive
dependency. Our crate with a few hundred dependencies (matrix-sdk) got a
39,171-character command line, 403 `-L dependency=` flags among it.

Reproduce, with any command line length, through cargo's test switch:

    __CARGO_TEST_FORCE_ARGFILE=1 cargo verus verify

With release 0.2026.11.22.1ce6a59 on x86_64-pc-windows-msvc (Rust
1.100.0) this fails building vstd with the error above. Not tried on
Linux, where cargo honours the same switch.

Possible fix: expand @file arguments before inspecting them (rustc's
`rustc_driver_impl::args::arg_expand_all` is public, and `run_compiler`
applies it anyway), or add the default edition only after expansion.
The `-vV` check in source/rust_verify/src/main.rs, and the
`--crate-name ___` probe and the `proc_macro2` check in
source/rust_verify/src/cargo_verus.rs, read the raw arguments the same
way.

Workaround: `__CARGO_TEMPORARY_BUILD_DIR_NEW_LAYOUT_OPT_OUT=1`, cargo
1.100's private opt-out of the new layout, shortens the command line
to one `-L dependency=`.
```

### Findings of 2026-12-25, the rails

Found while how the rails are arranged (component 162) was proved, at
the pinned release.

- **A new module can break another module's proof.** The frozen spec of
  `rail_order` made a loop of `room_order::sorting` run out of its
  rlimit, though neither uses the other. A focused run of the new module
  does not show it; the gate over the whole crate does. A step of its
  own as a lemma cured it (`lemma_merge_step`).
- **Hints trimmed in a run outside the crate can be missing in it.** Of
  160 hints that `verus` on the module's own files did not need, the
  gate needed two again. Trim there, since a run takes 10 s, and then
  run the gate.
- **A module with submodules runs outside cargo through symlinks**: a
  root file with `pub mod rail_order;` beside links to `rail_order.rs`
  and to the directory `rail_order`, and a stub for each import.
- **`<[T]>::to_vec` has no specification.** `settings::bytes_copy`
  copies a byte string, and the crate may use it.

### Findings of 2026-12-25, quick reactions

Found by the verus-prover's run on QR-1 to QR-10, at the pinned release;
the ledger entry is "Quick reactions, verified".

- **A guard on a `match` over an indexed place panics Verus.**
  `match list[i] { Some(key) if key > 3 => .. }` stops it with
  "assertion failed: stms0.len() == 0" (`vir/src/ast_to_sst.rs`, line
  3928), and so does `matches!(list[i], Some(key) if ..)`, whatever the
  guard is. In a crate's focused run only "could not compile" shows. A
  `match` on a local that holds the item verifies.
- **A clause whose own triggers stand only inside a nested `exists` is
  not found from an equal `forall`.** `spec_left` and `spec_counts` say
  "for all `a < b` there are `x < y` with `all[x] == r[a]` and
  `all[y] == r[b]`". In the negated goal `r[a]` and `r[b]` occur only
  under the inner quantifier, so no ground term matches the triggers of
  an `assert forall` in the same words, and it fails although proved.
  What worked: a specification function from a place in `r` to its place
  in `all`, one fact for each place, one fact that the function keeps
  the order, and two ground terms of `all` to begin with, those of the
  first and the last place of `r` (`lemma_filter_is_left`,
  `lemma_places_are_counts`).
- **A trim can leave a proof that holds by luck.** After a trim that
  kept only what a function's own run needed, the module verified three
  times, and a lemma ran out of its budget as soon as an unrelated
  function changed. Runs with `--smt-option smt.random_seed=<n>` and a
  look at the rlimit units before and after a removal are cheap; put a
  hint back whose removal multiplies the cost.

### Findings of 2027-01-02, VPN exits

Found by the verus-prover's run on VX-1 to VX-10, at the pinned release;
the ledger entry is "VPN exits, verified".

- **`u8::from` of a `bool` has no specification**, unlike `u32::from` of
  a `u8`: `u8::from(had) * 2 + u8::from(near)` was refused as a possible
  overflow. A `match` on the pair of booleans verifies and passes clippy
  (`vpn_exits::Question::cost`).

### Findings of 2027-01-01, formatted copy and paste

Found by the verus-prover's run on FC-5 to FC-9, at the pinned release;
the ledger entry is "Formatted copy and paste, verified".

- **Some recursive functions over `Seq` literals do compute.** Each of
  the seven copies of `lemma_fc_copies_in_values`, lists of up to three
  paths of up to two numbers, is one `assert(..) by (compute)`, and the
  lemma takes 0.4 s. Two others, above, did not end. Try it once, with a
  limit on the time, before any fuel.
- **Hide what an induction only carries.** `lemma_opens` adds one step
  through a lemma for one step, and names three specification functions
  that it need not look into. With those hidden it took 0.4 million
  units instead of 7.2 million. The case of nothing to add then needs
  its equality of the two lists asserted.

## Limits and attributes

From [Proof maintenance](../verification.md#proof-maintenance)
(**proposed** rules):

| Item | kyubi's rule | Source |
|---|---|---|
| `--rlimit` | Never raised globally or in CI | rule 3 |
| `#[verifier::rlimit(n)]` | At most 30 on one function, with a comment saying why; above that, restructure | rules 3 and 4 |
| `#[verifier::spinoff_prover]` | For a flaky or slow function, after triggers, asserts and lemma splits | rules 4 and 5 |
| `#[verifier::type_invariant]` | On all structured state and every capability token | [How the shell uses the core](../verification.md#how-the-shell-uses-the-core) |
| `assume`, `admit`, `external_body`, `external_type_specification`, `assume_specification`, `axiom fn` | `src/trusted.rs` only; never to escape a proof | [D15](../architecture.md#decision-records), [One trusted module](../verification.md#one-trusted-module-per-verified-crate) |
| `#[verifier::external]` | Never to move deciding logic out of `verus!{}`; the `trust-audit` grep flags it | [D15](../architecture.md#decision-records), [No-cheating mode](../verification.md#no-cheating-mode) |
| Verification time | All of `kyubi-core` under a minute on a CI runner; a pull request adding more than 10 seconds explains why. `--time` output is kept as the `verus-times` artifact | rule 8, [CI](../verification.md#ci) |

The skill's
[syntax.md attribute table](../../.agents/skills/verus/references/syntax.md#attributes-worth-knowing)
uses 30 as a fallback ceiling; in kyubi 30 is the ceiling
verification.md proposes. Of the items in the skill's
[debugging-proofs.md, What not to do](../../.agents/skills/verus/references/debugging-proofs.md#what-not-to-do):
the rlimit ceiling and not weakening a spec come from
[Proof maintenance](../verification.md#proof-maintenance) (proposed); no
`assume` or `external_body` outside the trusted module and not moving
the hard part out of the proof come from
[D15](../architecture.md#decision-records) (decided); avoiding
`loop_isolation(false)` is rule 12 (D31); looking `vstd` names up is
rule 7 of Proof maintenance.

## The skill's proof conventions (D31)

The owner adopted the skill's recommendations as kyubi rules on
2026-11-29 ([Q32](../open-questions.md#for-the-user),
[D31](../architecture.md#decision-records)). They are rules 12 to 17 of
[Proof maintenance](../verification.md#proof-maintenance):

- leave `loop_isolation` at its default (`true`) and restate in the
  invariant what the body needs;
- never add `#[verifier::exec_allows_no_decreases_clause]`;
- never add `#[verifier::deprecated_postcondition_mut_ref_style(true)]`;
- module order: spec model, exec types with `View` and type invariant,
  exec functions, property lemmas;
- public spec functions `closed` unless other modules must unfold them;
- no public traits with specs in the verified crates.

A departure is a defect. The termination items protect the totality
property every component lists: an `exec_allows_no_decreases_clause`
loop would drop the termination check that property rests on.

## Specifications that catch a wrong rule

**Decided** by [D77](../architecture.md#decision-records). The skill's
gotchas 21 to 24 and its
[spec-quality.md](../../.agents/skills/verus/references/spec-quality.md)
say why: the
[2026-12-06 audit](../audits/2026-12-06-verus.md#1-what-verus-catches-seeded-bugs)
found that Verus accepted 12 of 30 misreadings applied to an exec body
and its spec function together, each a rule written in one spec function
that every other statement named. What that means in kyubi:

- **Roles** ([D71](../architecture.md#decision-records)). The
  `verus-specifier` writes each property's second statement and its
  planned mutants, with exec bodies as stubs; the `verus-prover` writes
  the code and proofs and does not run the mutants; an independent
  mutation pass does ([D84](../architecture.md#decision-records)). A
  misreading Verus accepts goes back to the specifier. Neither writes
  the property test that checks the spec; that is shell work, from the
  design documents.
- **The audit** ([D89](../architecture.md#decision-records)). Before the
  proof starts, the `verus-auditor` checks the frozen spec against the
  design. The specifier answers each finding, and the ledger's
  *Spec review* records the auditor's model, the findings and the
  answers.
- **Second statements.** Every property ID has one: an extra `ensures`
  clause in literal terms, a lemma in values, the design's worked
  examples as `assert`s, or a relational property. The property section
  in verification.md names the clause or lemma. A property lemma with an
  empty body that only unfolds its spec function does not count.
- **Second checks.** The component's row in
  [Property tests in the shell](../verification.md#property-tests-in-the-shell)
  names the test that checks the spec. A component whose test is missing
  or partial has a `TODO.md` item. For a decision over a few enums and
  booleans (appearance, screen capture, log filter source, account
  markers, the egress route), that test is exhaustive and builds its
  input list through a `match` with no wildcard.
- **Callers.** A public core function lands in the same change as its
  first shell call, or the specifier's report names the planned caller.
  Inputs from matrix-sdk, GPUI or the OS carry a stated assumption about
  how the pinned library delivers them, beside the property.
- **High-stakes components.** For these the specifier quotes the
  top-level `ensures` clauses in its report and the owner reads them;
  *Spec review* in the ledger records whether the owner has. The list: 2
  (settings resolver), 3 (key-pool policy), 5 (device names: DN-9 to
  DN-16, the typed name), 6 (log redactor), 7 (kyubi-socks), 9
  (sending-account checks), 10 (notification decision), 13 (network
  decisions), 17 (attachment decisions), 19 (data root and automation
  gate), 20 (storage decisions), 23 (screen-capture exclusion), 24
  (pending invites), 25 (verification actions: KV-13 to KV-16, no flow
  between own accounts), 49 (sending to several rooms), 82 (image
  previews), 86 (copied text: a masked spoiler is never copied as text),
  111 (person panel: PV-1 to PV-4, what is asked of the homeserver about
  a person, PV-18 to PV-22, which other accounts are looked through and
  what each asks, PV-39, when those are asked at all, PV-8 to PV-12 and
  PV-16, which devices are said to read, and PV-30 to PV-36 and PV-38,
  which device is blocked, by which accounts, and what each asks for
  it), 92 (profiles: PF-1, what launch connects, and PF-15, capture
  during a switch), 106 (identity reset), 98 (adding an account: AA-1 to
  AA-3, what an add undoes and leaves on the server, AA-7 to AA-9, the
  login page and a proxy's address, and AA-11, when OAuth may be used),
  95 (joining and leaving a room), 115 (moderation) and 96 (what a
  re-encoded picture is written with) and 102 (wrong-account guards) and
  114 (the command language: CL-8, what is refused before a command
  acts, CL-18, whom a pattern names, and CL-22, whom a word names), 121
  (editing an account: AE-1 to AE-3, with which policy an account starts
  again, AE-4 to AE-6, which devices are signed out, and AE-8 to AE-12,
  when a request that cannot be undone is sent and what is said of its
  end), 158 (which browser a link opens in: LB-4, LB-5 and LB-8, what
  opens outside Tor, and LB-14, what is agreed to), 130 (encrypted
  databases: DB-1 to DB-6), 144 (asking to join: KN-2 to KN-4, when a
  request is sent and with which reason, and KN-6, who is told of one)
  and 136 (the lock: LK-1) and 137 (log files: LE-1 to LE-6). A new
  component that decides what leaves the machine, what is shown in
  clear, or what is kept secret joins the list.

Component 224 (the shape of a formatted copy) is there with FC-11, when
a link is copied with its address.

Component 92 (profiles) is there with three more statements: PF-18 and
PF-23, a rename's steps and end, and PF-19 to PF-21, when a profile may
be deleted and when its settings, "require Tor" among them, go.

Component 25 (verification actions) is there with KV-23 to KV-25 as
well, an invite between two of the user's own accounts.

Component 125 (what a file gives away) is on it too: MX-1, which values
are shown, MX-2 and MX-3, which files are looked at and downloaded for
it, and MX-9, which kind a tag is.

MX-12 and MX-14 of component 125 are on it as well: what a check that
the user starts may download, whether a download for a look alone may
start, and what is kept of one that has ended. Component 5 (device
names) is on it with DN-17 too, and with DN-18 to DN-21, taking a name
away. Component 129 (sealed settings) is on it too: SD-1 to SD-3, when
an account's settings count as unread.

Component 160 (bot commands) is on it too: BO-10, which command a name
runs, BO-3 to BO-5, which values it is sent with and what the hint says
of them, BO-7 and BO-15, what a word is read as, BO-12, what the menu
writes, and BO-13, which names can be typed at all. Component 170 (bot
buttons) is on it too: BB-4 to BB-6, when a press sends something, BB-8,
which addresses a button opens, and BB-9 and BB-10, what a form sends;
and BB-12, when what it sent stands in the way of the next no more.
Component 143 (previews of rooms not joined) is on it too: RV-1 to RV-5,
what a preview asks the homeserver. Component 145 (animated pictures) is
on it with AM-10, when a file is fetched. Component 139 (the message a
reply answers) is on it too: RP-1 to RP-4, when the homeserver is asked
for it, and RP-9, what a quote may show. Component 124 (text files) is
on it too: TF-5 to TF-9, what is fetched without a click, and TF-12,
which characters cannot hide. So is component 123 (Vim keys): VI-17,
what reaches the clipboard. Component 135 (long messages) is on it too:
LM-1 to LM-6, in which form the user's text goes, and that a file which
would show what a spoiler hides is never sent unasked; and of LM-12 that
such a text gives no caption. Component 186 (sharing history) is on it
too: HX-1 to HX-6, when keys leave the machine, to which devices and
which of them, HX-7, HX-10, HX-11, HX-14 and HX-15, when an offered
bundle is fetched and imported, HX-16 and HX-17, how much and what of
it, and HX-18, what a row read with a shared key says. Component 189
(sharing ahead) is on it too: HA-3 to HA-5 and HA-14, when keys leave
the machine without another question and to whom, HA-7 to HA-9 and
HA-12, when that ends, HA-1, which rooms an invitation offers, and
HA-16, which bundle is taken unasked. Component 176 (deleting many
messages) is on it too: DL-3, that the whole history is read only where
it was asked for, DL-4 to DL-6, which messages are deleted, DL-7 and
DL-8, when one is, and DL-10, which edits go with them and in which
order. Component 182 (the account's own name and picture in one room) is
on it too: OM-1, that a change never joins a room, and OM-5, which
fields of the member event are sent again.

Component 161 (received drawings) is on it too: DS-1 to DS-3, what may
be asked of such a process for an SVG picture, which answer is believed,
and for how long it is let work, and DS-6, which file is drawn.

Component 232 (SVG files the user sends) is on it too: SG-1 to SG-5,
what an SVG that leaves the machine as one still says, and of component
17 AT-68, as what one is saved.

Component 153 (the decoding process) is on it too: DC-1, which process
may be given a file, DC-3 and DC-11, what may be asked of it, and DC-4,
DC-5, DC-12 and DC-13, which of its answers are believed.

Component 197 (the limits of received media) is on it too: BL-1, BL-3
and BL-4, how much may be downloaded that nobody asked for, whatever a
file of settings says. Component 221 (which servers a link names) is on
it too: VS-3 and VS-5, when one of the user's own is named, and VS-6,
when the user is asked. Component 173 (fonts a theme brings) is on it
too: FT-2, that no such file is cleaned, drawn in or handed to the
system without a yes.

Component 234 (VPN exits) is on it too: VX-1, which addresses an account
may be sent to, VX-3 and VX-4, which exit is never given to it, VX-7,
when its address changes without a press, VX-8, when and how a list is
fetched, and VX-10, which list is refused.

Component 225 (the wish to choose a profile) is on it too: CP-3, that a
start with the wish connects nothing.

Component 236 (what a change names) is on it too: EL-8, when a press
asks a server about a room. Components 240 and 241 (post-quantum
sessions) are on it too: PQ-1 to PQ-3, PQ-5 and PQ-7 to PQ-9, through
which session a key may go and when a session is believed, and PQ-10 and
PQ-12, when a message is called protected. Component 251 (the key
backup) is on it with BK-1, BK-6 and BK-8: which key leaves, that no
change is missed, and when the recovery key is enough. Component 141
(app links) is on it too: KL-13 to KL-17, which answer opens a link that
a stranger chose. Component 183 (the profile network map) is on it too:
NM-1, that only accounts of the active profile contribute nodes, edges
or `seen_by` entries, and NM-10, that opening a room visible to two or
more active accounts under `All accounts` asks instead of picking one
silently. Component 155 (changed identities) is on it too: CK-4 and
CK-5, when nothing encrypted goes out into a room, CK-6, what takes a
verification back, and CK-10, until when one that is owed keeps the room
held. Component 218 (the block of a person) is on it too: PB-1 to PB-3,
who can be blocked and unblocked, and PB-4 and PB-5, what a block
settles and when nobody is blocked. Component 175 (several rooms at
once) is on it too: MR-4, MR-5, MR-8 to MR-11 and MR-13 to MR-15, which
rooms and settings a request may be made for, whom a join rule lets in,
and that a room's power levels go once and last. Component 184 (a
message on one line) is on it too: OL-2, what is covered on the line
over a reply, OL-3, what is left out of it, and OL-7, when the plain
body may stand there instead. Component 209 (cleaning up after a wave of
spam) is on it too: CU-1 to CU-3, whose messages are deleted after a
removal or a ban, CU-4 to CU-7, CU-11 and CU-12, who is taken for a
newcomer. Components 238 and 239 (the second check on encryption trust)
are on it with every property but OI-7, and component 25 with KV-26.
Component 210 (changing a room's addresses) is on it too: AD-5, which
address is given up for good, and AD-6, when the user is asked first.

Component 244 (upgrading a room) is on it too: UP-1, which versions a
room can get, UP-4, who can be given power that nobody can take away,
UP-5 to UP-8, when the request goes out that cannot be undone, and
UP-10, that no space loses a room on the way.

### Checking a spec by mutating it

The independent mutation pass
([D84](../architecture.md#decision-records)) runs every few
specification batches and before a milestone's exit, over the components
specified or changed since the last pass. Its agent is neither the
component's specifier nor its prover and reads only the design documents
and the frozen specification, never the proofs. It writes its own
misreadings of the design and slips of the bodies, adds the specifier's
planned ones, and runs each on a copy of the tree, never on a shared
working tree or worktree:

1. Make a copy outside the repository:
   `git archive HEAD | tar -x -C <dir>`. Its `target` is its own, so its
   first run builds `vstd`.
2. Apply one mutant. A slip changes an exec body only. A misreading
   applies one wrong idea to the exec body and to the spec function it
   names, and leaves every lemma statement and every other `ensures`
   alone.
3. Run the gate in the copy
   (`cargo verus verify -p kyubi-core --fwd-verus-args-to roots -- --no-cheating`).
   A focused run is not enough for a misreading: the clause that catches
   it is often a lemma in another module.
4. Record in the ledger's *Mutants* field which mutants Verus rejected,
   with the clause that failed. A slip should fail inside the changed
   function; a misreading should fail somewhere. A survivor goes to the
   specifier.

Several mutants may share one run, but attribute each error by the
function it falls in, and confirm every apparent survivor by a run of
its own. The audit's mutants in
[audits/2026-12-06-verus/mutants/](../audits/2026-12-06-verus/mutants/)
are worked examples. Its `runner.py` is a dated record and passes the
`-V check-api-safety` flag that
[D75](../architecture.md#decision-records) dropped, so do not run it as
it stands.

## Placement, failure and sans-IO steps

- **Placement.** Before writing a function in a shell crate, apply
  [the placement test](../verification.md#the-placement-test)
  ([D15](../architecture.md#decision-records)). Code that decides stays
  out of `kyubi-core` only under one of
  [EX-1 to EX-5](../verification.md#exception-classes) (decided), and a
  comment at the code names its class by ID (proposed). A commit that
  adds shell code under a class updates the table in the same commit
  (proposed,
  [Where verification stops](../verification.md#where-verification-stops)).
- **A core proof that will not finish** stays in `kyubi-core` with its
  full `ensures`, failing, is recorded in [TODO.md](../../TODO.md) and
  in a ledger entry, and the user is asked
  ([Order of work](../verification.md#order-of-work)).
- **An island that will not verify** stays as ordinary tested code, its
  attempt goes into the ledger with what stopped it, and the code is
  listed under its exception class. If no class fits, adding one is the
  user's decision
  ([Verified islands](../verification.md#verified-islands)).
- **Where verification stops, Kani may start.** Shell code left under an
  exception class, or an island that did not verify, gets a Kani harness
  when it meets the criteria in
  [testing-and-automation.md §9](../testing-and-automation.md#9-bounded-model-checking-with-kani)
  ([D109](../architecture.md#decision-records)). A harness is
  "model-checked up to a bound", never "verified", and never a reason to
  leave a decision outside the core.
- **Sans-IO steps.** The logic between two awaits is a synchronous step
  function. kyubi's existing examples are `Handshake::feed` (component
  7), `restart_step` (component 13) and `after_unknown_token` (component
  18). Sans-IO shells are decided by D18. In review, a decision written
  inside an `async fn` is a defect and moves into a step function
  (proposed, [Sans-IO shells](../verification.md#sans-io-shells)).

## The ledger

Every attempt at a component or an island, verified or not, adds an
entry to [verification-ledger.md](../verification-ledger.md) in the same
commit (**decided**, [D18](../architecture.md#decision-records)). The
ledger owns the format
([How to write an entry](../verification-ledger.md#how-to-write-an-entry)):
a `###` heading `YYYY-MM-DD, <component>, <outcome>`, with outcome
`verified`, `partly verified`, `not verified` or `abandoned`, then every
field it lists, "none" where empty. **Kind** is core (`kyubi-core` or
`kyubi-socks`) or island (and its crate).

- Count size with Verus's `line_count` tool (**proposed**,
  [The ledger](../verification.md#the-ledger)); whether the release zip
  ships it has not been checked.
- Effort: verification time is the `verus-times` output of the gate run.
- **Human help** lists every skeleton, invariant or lemma a person wrote
  or corrected. The layout tree (component 1) comes first in the
  [order of work](../verification.md#order-of-work), and its inductive
  invariant, link repair (LT-18) and generation renaming (LT-36) are
  expected to need human-written skeletons
  ([1. Workspace and layout tree](../verification.md#1-workspace-and-layout-tree)).
  Ask for or propose a skeleton before filling in those proofs.
- The figures are results, not gates. A high ratio, a long time or many
  skeletons does not stop the work or narrow D15.
- *Exec bugs a failed proof exposed*, *Second statements*, *Mutants* and
  *Second check* (since 2026-12-12,
  [D77](../architecture.md#decision-records)) record what the proofs
  caught and what checks each spec. The specifier fills in the planned
  part and the prover the results
  ([Specifications that catch a wrong rule](#specifications-that-catch-a-wrong-rule)).

## Kyubi gotchas

These defeat a reasonable assumption about kyubi specifically. The
skill's own gotchas cover Verus in general.

1. **`kyubi-socks` is in another workspace.** Every `cargo verus`
   command for it needs `--manifest-path tor/Cargo.toml` before `--`;
   run from the root without it and `-p kyubi-socks` is not found
   ([D5](../architecture.md#decision-records)).
2. **`--no-cheating` needs `--fwd-verus-args-to roots`.** Without it the
   flag is forwarded to `vstd`, which is passed `--is-vstd`, and the run
   fails (confirmed 2026-11-29)
   ([No-cheating mode](../verification.md#no-cheating-mode),
   [Q51](../open-questions.md#settled-by-a-test-or-prototype)).
3. **No `integer_ring`.** Singular is not part of kyubi's toolchain, so
   nonlinear facts use `nonlinear_arith` or `vstd::arithmetic` lemmas
   ([Pins](../verification.md#pins)).
4. **No `unsafe fn` wrapper.** kyubi has no `unsafe` code, so a
   precondition cannot be pushed onto the caller that way; validate
   inside and return `Result`
   ([Rust subset](../verification.md#rust-subset-inside-verus)).
5. **The key-pool token is `KeyPoolPermit`.** Older text said
   `KeySharePermit`, and before that `ShareGrant`, for D12's copy, which
   D46 superseded; no design document uses either name now.
6. **On Windows, check which `link` resolves** before blaming the build:
   Git's coreutils `link` shadows MSVC's on the development machine
   ([CI](../verification.md#ci)).
7. **A failing core proof is also a TODO.** It is recorded in
   [TODO.md](../../TODO.md) as well as in the ledger, and the user is
   asked ([Order of work](../verification.md#order-of-work)).
8. **The trusted module of the core is expected to stay empty.** A proof
   that seems to need an assumption there is first restructured; a real
   `std` gap goes in only with the user's review.
9. **The gate no longer passes `-V check-api-safety`** (D75,
   2026-12-12). Until then that flag rejected calls to `vstd` functions
   that carry a `requires` in code a public function reaches (found by
   the M1 provers, 2026-11-29): `vec[i]`, `Vec::set`, `Vec::insert`,
   `Option::unwrap`, the `?` operator and `vec!` failed with "safe API
   violation: `requires` clause is nontrivial", and `String == String`
   in exec code panicked Verus (`vir/src/safe_api.rs`, line 212). That
   is why the code reads through `as_slice()[i]`, writes with `push`,
   `clear` and `core::mem::swap`, loops with `while`, builds a
   one-element `Vec` with `push` (`layout::util::one`) and compares
   strings by their bytes (`kyubi-core::dirs`). Without the flag Verus
   proves each callee's precondition at the call, so new code may use
   them; no gate run in kyubi had tried them as of 2026-12-12. Code
   already written that way stays until a change touches it.
10. **A second run can print no result.** `cargo verus verify` on
    unchanged sources can be a cargo cache hit that prints no
    `verification results` line. Touch a source file before reading a
    result. A focused run is a cache hit too when only the Verus
    arguments change. In a `target/check` that several worktrees share
    the hit can come from another worktree's build (seen 2026-12-07,
    with a second agent building there): a gate run exited 0 without a
    result line while a lemma of the tree failed, and `just check`'s
    clippy stage reported `kyubi-core` fresh and missed a lint. Since
    2026-12-07 `just check` builds into the worktree's own
    `target/check`
    ([testing-and-automation.md](../testing-and-automation.md#one-target-directory-per-worktree)),
    so this needs a worktree on an older base, or a `KYUBI_CHECK_TARGET`
    that another worktree also names. The cache hit within one worktree
    remains: still touch a source before reading a result.
11. **A match arm with both an or-pattern and a guard is refused by
    Verus** at the pinned release; split it into one arm per pattern.
12. **Windows Defender can quarantine `verus.exe`.** On 2026-11-30 it
    flagged the pinned release's `verus.exe` as
    `Trojan:Win32/Bearfoos.A!ml`, a machine-learning heuristic, and
    removed it, so every run failed with `os error 225`. The release zip
    matched its pinned SHA-256 and the binary matched the zip. The owner
    restored it. If `cargo verus` fails with that error, report it to
    the owner; never add an exclusion or reinstall without their
    go-ahead, and check the restored file against the release before
    using it.
13. **`HierarchyPermit` has two decision functions.** `hierarchy_permit`
    issues it for a space browser's own space and `descendant_permit`
    for a subspace the browser shows in place (SH-5). Both issue it only
    to the panel's own account, so the token still means "this panel's
    account may load this page", and the paging call needs no change.
14. **Clippy asks for forms the verified crates cannot take.** The
    workspace's lints run on code inside `verus!{}` with warnings
    denied, and three of them point at Rust that Verus or the API-safety
    check refuses (met 2026-12-04, pinned release). `manual_let_else`
    wants `let ... else` for a `match` that returns early, and of a
    `let ... else` `question_mark` wants `?`, which fails the API-safety
    check (gotcha 9). `manual_filter` wants `Option::filter` with a
    closure, which exec code does not take. Write one `match` with a
    guard and no early return, or move a loop into a private helper so
    that the public function is a single `match`
    (`space::descendant_permit` with `chain_leads`,
    `thread_rules::next_unread`). `new_without_default` fires on a
    `new()` with no arguments: name the constructor for what it makes
    (`SettingsMemo::unasked`). And rustdoc refuses a public item whose
    doc comment links to a private function.
15. **Two closures alike in text are not always one sequence.** A
    `Seq::new(n, |k: int| ..)` in a proof whose body holds
    `!= (k == at)` did not count as the same one written in a
    specification function, even under `=~=` (met 2026-12-23, pinned
    release). Give the sequence its own private specification function
    with the same parameters and compare with that (`log_select`).

## Worked example: a change to `split`

A change to `kyubi-core::layout::split`, which carries LT-3
("`split(group, axis, side)` succeeds only if `group` is a live tab
group, and then adds exactly one panel in `group`'s region"):

1. Read
   [1. Workspace and layout tree](../verification.md#1-workspace-and-layout-tree):
   LT-3's full statement, the well-formedness invariant, and its
   **Not proved** paragraph. Read `src/trusted.rs`, which should be
   empty.
2. Write the `ensures` against the spec model so it states LT-3, not
   only that the result is well formed. The lemma is
   `lemma_lt3_split_adds_one_panel`.
3. Iterate with
   `cargo verus focus -p kyubi-core -- --verify-only-module layout --verify-function split --expand-errors`.
4. Gate with
   `cargo verus verify -p kyubi-core --fwd-verus-args-to roots -- --no-cheating`
   and the API scan (`just verify`), then plain `cargo build` and
   `cargo test`, then `cargo verus fmt`.
5. The layout tree's property tests in `kyubi-ui` (random edit sequences
   against an independent model) name LT-3 among the IDs they exercise
   ([Property tests in the shell](../verification.md#property-tests-in-the-shell)).
6. The same commit adds a ledger entry titled like
   `YYYY-MM-DD, Workspace and layout tree, partly verified`, with LT-3
   under the properties proved and anything still failing under those
   not proved.

## Review checklist

Run the skill's
[Reviewing a Verus diff](../../.agents/skills/verus/SKILL.md#reviewing-a-verus-diff),
then check the kyubi items:

- each changed `spec fn` still says what its verification.md property
  says, by property ID;
- each new or changed public `ensures` meets
  [What counts as verified](../verification.md#what-counts-as-verified);
- if `src/trusted.rs` changed, the commit records the user's review, and
  each island specification is sourced, tested against the library and
  listed in [What kyubi trusts](../verification.md#what-kyubi-trusts);
- the commit adds its ledger entry, failed attempts included;
- each new or changed property ID has its second statement, named in
  verification.md, and the ledger records the planned mutants (run by
  the independent pass, D84);
- the component's property-test row names a test that exists, or a
  `TODO.md` item for it;
- for a high-stakes component, *Spec review* says whether the owner has
  read the top-level statements
  ([Specifications that catch a wrong rule](#specifications-that-catch-a-wrong-rule));
- a change to `kyubi-core::egress` (component 13) still proves D16's
  safety properties: EG-1 (Tor is never direct), EG-2 (no UDP over Tor)
  and EG-3 (third parties only when their setting is on)
  ([The egress route](../verification.md#the-egress-route));
- a new egress path also has its row in the
  [egress inventory](../privacy-and-security.md#egress-inventory), and a
  path to a third party has passed the
  [third-party egress review](../privacy-and-security.md#third-party-egress-review),
  which no proof replaces ([D16](../architecture.md#decision-records));
- `kyubi-net` still gives each client exactly one explicit route,
  `Proxy::all` or `no_proxy()`
  ([D20](../architecture.md#decision-records)), and remains the only
  crate that builds a `reqwest::Client`;
- the diff adds no deciding code to a shell crate, outside `verus!{}` or
  under `#[verifier::external]` that the placement test puts in
  `kyubi-core`, and no decision inside an `async fn`;
- shell code under an exception class names its class by ID.

Report each finding as the property ID, the clause, what changed, and
the consequence for the shell. For a misplaced function, name it and the
`kyubi-core` module it belongs in.

## Open questions

The questions an implementer meets here, all in
[open-questions.md](../open-questions.md):

- [Q50](../open-questions.md#settled-by-a-test-or-prototype): which
  build produces release binaries, and island crates that depend on
  matrix-sdk, arti or GPUI. Verifying through the whole graph works and
  is slow (answered 2026-11-29).

Answered by M0 on 2026-11-29, and kept here for the record: Q13 (erasure
and derives), Q51 (`--no-cheating` with `vstd`), Q55 (edition 2024) and
Q56 (lints inside `verus!`).
