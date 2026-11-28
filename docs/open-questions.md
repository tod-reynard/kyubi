# Open questions

Every question the design leaves open, in one place. A design document
that depends on an answer links here by ID instead of restating the
question. When a question is answered, record the answer and its date
here, update the documents that depended on it, and turn the answer into
a decision record in [architecture.md](architecture.md#decision-records)
if code will depend on it.

Each entry says who can answer it: **user** (a choice only the project's
owner makes), **test** (a prototype or measurement settles it), or
**upstream** (it depends on another project's release or answer).

## For the user

- **Q1. What "sharing session keys" means.** The design reads it as
  letting one local account decrypt with Megolm room keys that another
  local account holds, for rooms both are in
  ([accounts-and-crypto.md](accounts-and-crypto.md#sharing-room-keys-between-own-accounts)).
  Another reading is one shared crypto identity or device across
  accounts. Matrix does not allow that, because a device belongs to
  exactly one user. A third is sharing the local secret store and
  keyring unlock. Confirm the reading.
- **Q2. Kyubi's licence.** Undecided. MIT/Apache-2.0 keeps the door open
  to vendoring permissive code and to downstream reuse. GPL-3.0-or-later
  would allow learning from, and eventually reusing, Zed's GPL crates
  and the GPL GPUI Matrix clients. Until it is chosen, D3 applies.
- **Q3. Installing the toolchains on the development machine.** Rust
  1.100.0 (rustup installs it on first use once `rust-toolchain.toml`
  exists), the Verus release zip, and, on Windows, the MSVC C++ build
  tools. Without the build tools no MSVC-target crate links. Installing
  them needs the user's go-ahead.
- **Q5. Profiles per window or per account.** A window has one active
  profile in the current design. Should an account be able to name its
  own default profile when several accounts share a window?

## Settled by a test or prototype

- **Q4. GPUI source for a public release.** Keep the `gpui-pre` snapshot
  (D2) with its commit checked against Zed, or switch to a pinned Zed
  git revision and own the components? Decide before the first public
  build.
- **Q7. Servers without simplified sliding sync.** Which servers kyubi
  users run lack MSC4186? Check continuwuity, tuwunel, Dendrite and
  Conduit. Is a `/v3/sync` fallback worth its cost? Until then, D13.
- **Q8. Lossless YAML editing.** Does `yaml-edit` 0.3.x round-trip
  comments under set and remove on nested mappings, flow style and
  anchors? A property test decides whether YAML is editable from the UI
  or read-only there (D9).
- **Q9. Imported keys and server-side backup.** Do sessions copied into
  account B get uploaded to B's key backup (`backed_up = false` on
  import)? If so, B's homeserver learns session IDs that A's homeserver
  also holds, which may link the accounts. Can backup of imported
  sessions be suppressed?
- **Q10. Imported keys under strict trust.** With
  `TrustRequirement::CrossSignedOrLegacy`, do file-imported sessions
  still decrypt after sender-data recalculation? An integration test
  settles it.
- **Q11. Screen readers and the virtualized timeline.** How do NVDA,
  Orca and VoiceOver handle GPUI AccessKit lists whose off-screen rows
  are not in the tree? Test with each.
- **Q12. Device names under OAuth.** Does `rename_device` after an OAuth
  login stick on MAS-backed homeservers, or does MAS keep the name it
  derived from the browser?
- **Q13. Erased `vstd` on stable.** Does `kyubi-core` build with plain
  `cargo build` on the pinned toolchain, with ghost code erased, and do
  `#[derive(Debug)]` and similar derives inside `verus!` behave as
  documented?
- **Q14. Onion homeservers.** Do matrix-sdk discovery and login work end
  to end against an `http://….onion` homeserver through the SOCKS
  bridge?

## Waiting on upstream

- **Q6. arti in process.** arti main widened its `rusqlite` range on
  2026-11-26. Once that is released, kyubi *could* embed arti in the GUI
  process. D5 keeps the helper anyway, because of arti's `exit(1)` on an
  obsolete consensus (arti issue #1932). Revisit when that issue is
  closed.
- **Q15. An in-memory room-key export and import API.** matrix-sdk
  exposes only file-based `export_room_keys` and `import_room_keys` on
  `Client`. The `OlmMachine` is `pub(crate)`. An upstream API for
  store-to-store export, or a public "share history now" for MSC4268,
  would remove the temporary file from key sharing.
