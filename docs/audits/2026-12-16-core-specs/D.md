# Batch D report: components 7, 19 and 20

Checkout 62a688f1. Read only: no build, test, Verus or `just` run was
made, so every claim below rests on reading.

## Coverage

Every public exec function of the batch was covered.

| File | Public functions |
|---|---|
| `tor/kyubi-socks/src/creds.rs` | `CredentialMap::new`, `insert`, `remove` (crate-private `knows`, `permit`, `find`, `ct_same`, `refusal`, `find_slot`, `remove_at`, `set_pin` read too) |
| `tor/kyubi-socks/src/handshake.rs` | `Handshake::new`, `need`, `phase`, `feed`, `connect_reply`, `Authorized::slot`, `host`, `port`; the SX lemma statements |
| `tor/kyubi-socks/src/host.rs`, `fmt.rs`, `lib.rs`, `trusted.rs` | no public exec function of their own; read |
| `crates/kyubi-core/src/dirs.rs` | `choose_root`, `automation_may_start`, `may_reveal`, `RevealPermit::reveals` |
| `crates/kyubi-core/src/action_answer.rs` | `StatusMark::new`, `before_do`, `do_answer`, `after_edits` |
| `crates/kyubi-core/src/storage.rs` | `acl_acceptable`, `choose_secret_store`, `next_account_label`, `next_order`, `state_key_action`, `session_place`, `mode_refusals`, `mode_acceptable` |
| `crates/kyubi-core/src/storage/removal.rs` | `RemovalTicket::acct`, `step`, `Removals::idle`, `running`, `begin`, `done` |

Not covered: no function. `docs/architecture.md` was read in the parts
that bear on the batch, not in full. The large callers (`workspace.rs`,
`actor.rs`, `manager.rs`) were read around the calls.

A slip against the brief: one `grep` made while checking callers also
covered `TODO.md`, before the findings were complete. It printed
matching lines only. D-2 was reached after it, from the SDK source. The
deliberate search for the "Known" lines also came before this file was
written, though after the findings were formed. No finding was taken
from `TODO.md`.

No contract in the batch was found to require something the design rules
out. The WRONG and WEAK findings are all in the shell: a right contract
whose answer is dropped, or that is given a wrong fact. The wrong body
is "none" in every entry: reasoning on values or the shell's code
settles each.

## Findings

### D-1. WRONG, shell: the "portable data root" indicator is never shown

- Function: `choose_root`, `crates/kyubi-core/src/dirs.rs:315` (DR-4);
  caller `choose_dirs`, `crates/kyubi/src/main.rs:226-236`.
- Design: "While an override is in effect they show a visible "portable
  data root" indicator." (`docs/architecture.md`, D26, release builds;
  also `docs/privacy-and-security.md` and
  `docs/testing-and-automation.md`).
- Input: a release build started with `--data-root X`. The core answers
  `portable_indicator: true`. `choose_dirs` returns only
  `choice.source`, and `directories()` reads only the source. The only
  other use of the field in the crates is `kyubi-core/src/fmt.rs`, and
  no UI text contains "portable". The design wants the user to see it.
- Confidence: high.
- Wrong body: none.
- Known: no. Q83 records the design's answer and does not say that the
  indicator is missing.

### D-2. WEAK, shell: recovery counts as set up although key backup is switched off

- Function: `Removals::begin`,
  `crates/kyubi-core/src/storage/removal.rs:394` (ST-16,
  `spec_key_loss_at_stake` at :53); fact from `read_key_loss`,
  `crates/kyubi-matrix/src/account/actor.rs:2542`.
- Design: "If `client.encryption().recovery().is_last_device()` is true
  and recovery is not set up, the dialog says that encrypted history
  becomes unreadable everywhere, and offers to set up recovery first."
  (`docs/accounts-and-crypto.md`, Removing an account, step 1).
- Input: "Remove account" on the last device, with secret storage and
  cross-signing complete and key backup marked as disabled for the
  account. matrix-sdk 0.20.0 then reports `RecoveryState::Enabled`:
  `all_known_secrets_available`
  (`src/encryption/recovery/mod.rs:577-597`) accepts "backups have been
  marked as disabled" in place of an enabled backup. The shell passes
  `recovery_set_up: Some(true)`, and `begin` gives a ticket with no
  warning. No copy of the room keys is left anywhere. The design wants
  the warning.
- Confidence: high on the code; medium on how often an account is in
  this state.
- Wrong body: none.
- Known: no. `TODO.md:2176` records the read as built, and
  `TODO.md:2209` is the neighbouring "Sign out everywhere" case.

### D-3. WRONG, shell: `<data>` is put in the roaming profile on Windows

- Function: `choose_root`, `crates/kyubi-core/src/dirs.rs:315`
  (`PlatformDefaults`); caller `directories`,
  `crates/kyubi/src/main.rs:209`.
- Design: "On Windows, `<data>` is `ProjectDirs::data_local_dir`, not
  `data_dir`, because `data_dir` is under the roaming AppData folder"
  (`docs/privacy-and-security.md`).
- Input: Windows with no override. `directories()` uses
  `project.data_dir()`, which `directories` 6.0.0 (`src/win.rs:77`) puts
  under roaming AppData. On a machine with roaming profiles the stores
  and the registry are copied off it. The design wants
  `data_local_dir()`. `kyubi-ctl` uses the local directory for its own
  instances.
- For the fix: existing installations have their data in the roaming
  directory, so changing the call alone would start them empty.
- Confidence: high.
- Wrong body: none.
- Known: no.

### D-4. WEAK, shell: a harness file that does not parse counts as no harness file

- Functions: `choose_secret_store`,
  `crates/kyubi-core/src/storage.rs:341` (ST-3, ST-5), and
  `automation_may_start`, `dirs.rs`; callers `read_harness`
  (`crates/kyubi/src/main.rs:460`), `open_accounts` (:484), `start_gate`
  (:829).
- Design: "tests and agent sessions must never touch real accounts, keys
  or settings" (`docs/architecture.md`, D26, Reason).
- Input: a development build under a data root whose `harness.json` is
  cut short, or has no `homeservers` array. `read_harness` answers
  `None`, so the core is told there is no harness file and rightly
  answers `OsKeyring`. The test root then reads or creates its state key
  in the user's own keyring, with an empty allowlist. The design wants a
  broken harness file to be an error.
- The file is also read twice, once in `open_accounts` and once in
  `start_gate`. ST-5's link between the gate and the fixture store
  assumes one fact; a file that changes between the reads gives two.
- Confidence: high on the code, low on likelihood.
- Wrong body: none.
- Known: no. Q311 (`TODO.md:2063`) is the neighbouring gap of a valid
  file with an empty allowlist. verification.md §20 lists reading the
  harness file truthfully as not proved.

### D-5. WEAK, shell: a set-aside registry is told on stderr only, and the notice can be lost

- Function: `state_key_action`, `crates/kyubi-core/src/storage.rs:478`
  (ST-8); callers `AccountBook::open`,
  `crates/kyubi-matrix/src/storage/book.rs:88`, and `open_accounts`,
  `crates/kyubi/src/main.rs:511`.
- Contract: "untouched and the user is told" (`storage.rs:476`); "so a
  fresh key never silently drops an existing registry"
  (`docs/verification.md` §20, ST-8).
- Inputs:
  1. Key gone, registry there. The notice goes to stderr, which a user
     who starts a desktop application from its icon does not see; they
     see an empty account list. The code says so: "until the account
     manager can show it".
  2. The same, and `StateKey::create` fails or the process ends after
     the rename. The next start finds neither key nor registry, the core
     answers `CreateFresh`, `set_aside` is `None`, and nobody is ever
     told.
  3. `file.exists()` is false when the metadata cannot be read. The core
     is then told there is no registry and answers `CreateFresh`, and a
     later save can replace the file.
- Confidence: high for 1 and 2; low on the likelihood of 3.
- Wrong body: none.
- Known: no.

### D-6. DOUBT: the choice of secret store does not know where the installation's keys already are

- Functions: `choose_secret_store`,
  `crates/kyubi-core/src/storage.rs:341` (ST-4), with
  `state_key_action`, :478 (ST-8).
- Design: the keyring default falls back to a "passphrase automatically,
  after telling the user" (`docs/privacy-and-security.md:3023`). It is
  silent on an installation whose keys are in a keyring that fails to
  open for one start.
- Input: release build, platform defaults, setting `keyring`, an
  existing installation, `keyring_opens == false` once. ST-4 gives
  `Passphrase`. That store has no state key while the registry exists,
  so ST-8 gives `SetAsideRegistry` and the user starts with no accounts.
  At the next start the keyring opens and has the old key, but the
  registry in place is sealed under the new one: `UseExisting`, and the
  registry does not open. The contracts permit both steps.
- For the owner: should an installation that has a registry and no
  passphrase file stop with an error, instead of falling back?
- Not live today: the shell ends startup when the core answers
  `Passphrase` ("not built yet").
- Confidence: high on the trace.
- Wrong body: none.
- Known: partly. `TODO.md:7885` plans moving between keyring and
  passphrase. This case is not named there.

### D-7. DOUBT: "Forget locally" deletes the last keys with no warning

- Function: `Removals::begin`,
  `crates/kyubi-core/src/storage/removal.rs:394` (ST-16); caller
  `crates/kyubi-ui/src/workspace/removal.rs`.
- Design, two ways: "'Forget locally' does steps 3–8 without step 2",
  which leaves out the check in step 1; and "Before any action that
  would lose keys (remove, sign out everywhere, reset identity), kyubi
  checks `recovery().is_last_device()`" (both
  `docs/accounts-and-crypto.md`).
- Input: `ForgetLocally`, `last_device: Some(true)`,
  `recovery_set_up: Some(false)`, not confirmed. The spec gives a
  ticket. The shell reads no facts, and the dialog says only that the
  device stays on the server. The keys are lost as surely as with
  "Remove account".
- The author's stated reason, that the check "needs the server", does
  not cover a warning that says the facts are unknown.
- Confidence: medium-high.
- Wrong body: none.
- Known: yes as a reading: verification.md §20 and `TODO.md:139-140`
  (under Q193, whose own text does not name it).

### D-8. DOUBT: room keys not yet uploaded, and what counts as another device

- Function: `Removals::begin`,
  `crates/kyubi-core/src/storage/removal.rs:394` (ST-16); facts from
  `read_key_loss`, `actor.rs:2542`.
- Design: quoted under D-2. It is silent on both inputs.
- Inputs:
  1. Last device, recovery `Enabled`, and some room keys not yet in the
     backup. `begin` gives a ticket and the sign-out follows at once, so
     those keys are lost unwarned. The SDK has
     `backups().wait_for_steady_state()` for this; no crate calls it.
  2. The account's only other device is a dehydrated one.
     `is_last_device()` counts devices, so it answers `Some(false)`, and
     there is no warning although nobody can read history there.
- For the owner: should the removal wait for the backup, or warn while
  it is behind?
- Confidence: medium.
- Wrong body: none.
- Known: no.

### D-9. DOUBT: a refused or failed action that also edited the workspace answers `dispatched`

- Function: `after_edits`, `crates/kyubi-core/src/action_answer.rs:211`
  (AG-11).
- Design: "`Refused` or `Failed` with the status line's text when this
  action itself was refused or did not succeed"
  (`docs/testing-and-automation.md`, the `do` row).
- Input: `after_edits(Refused, 7, 8)` is `Dispatched`. The design's
  sentence makes no exception for an edit.
- No current action was found that meets it: edits, layout changes and
  focus moves clear the status line.
- Confidence: high on the mismatch; low effect today.
- Wrong body: none.
- Known: yes, Q331 (a) and `TODO.md` near line 795.

### D-10. DOUBT: a removal leaves the account's own log file

- Function: `spec_plan`, `crates/kyubi-core/src/storage/removal.rs:30`
  (ST-13), and so `begin` and `done`.
- Design: "'Remove account' signs this device out and deletes everything
  kyubi holds for the account" (`docs/accounts-and-crypto.md`), and log
  files lie "under `<cache>/logs/`, one file per `acct-id`"
  (`docs/privacy-and-security.md`). Step 5 of the removal names only
  `<cache>/accounts/<acct-id>/`.
- Input: `privacy.logs.to_file` on, then "Remove account". The plan ends
  with the account's log file still there.
- Not live today: log files are not built.
- Confidence: medium.
- Wrong body: none.
- Known: no. `TODO.md:7898` and :9660 say only that log files are
  unbuilt.

### D-11. WEAK, shell: `session_place` has no caller

- Function: `session_place`, `crates/kyubi-core/src/storage.rs:499`
  (ST-9); the decision is made in `persist`,
  `crates/kyubi-matrix/src/storage/session.rs:115-146`.
- Design: "If a shell function could decide over plain data after input
  conversion, put it in `kyubi-core`"; "The shell converts, calls the
  core and executes the result." (`AGENTS.md`, for D15).
- Input: a session the keyring refuses as too large. `persist` matches
  `StoreError::TooLarge` itself. Its behaviour agrees with ST-9 today,
  but ST-9 says nothing about the code that runs.
- Seen in the same code, outside the contract: the sealed file is
  written before the keyring copy is deleted, and loading reads the
  keyring first. A crash between the two leaves the older session in
  use.
- Confidence: high; low severity.
- Wrong body: none.
- Known: no.

### D-12. DOUBT: the reply code for a bad request version, reserved byte or command

- Function: `Handshake::feed` through `spec_feed`,
  `tor/kyubi-socks/src/handshake.rs:1233`, Request phase.
- Design: "Reply `X'07'` (command not supported) for BIND and UDP
  ASSOCIATE, `X'08'` (address type not supported) otherwise"
  (`docs/privacy-and-security.md`, the SOCKS5 table, Request row).
- Input: `[4, 1, 0, 1]` gives `X'01'` where the table's "otherwise"
  gives `X'08'`. Command 9 gives `X'07'` where the table gives `X'08'`.
- The spec's codes fit RFC 1928 better, so the table probably wants
  rewording. Every case closes the connection either way.
- Confidence: high on the mismatch; low that it matters.
- Wrong body: none.
- Known: no.

## Files with no finding

`creds.rs`, `host.rs`, `fmt.rs`, `lib.rs`, `trusted.rs` (all
kyubi-socks).

## Considered and dropped

- The reason `new` and `insert` give when several conditions fail: the
  contract promises only that the named one fails; the design gives no
  order.
- The pin compares domain names as bytes, with no case folding or
  trailing dot (SX-9): a difference is refused, so it fails closed.
- The pin is set at the grant even when the stream then fails, and pins
  are lost when the helper restarts: design silent; the next request
  pins again.
- `feed` after the end, where `need()` is 0: closes with nothing
  written; the bridge returns before that.
- A pair removed between status and request gets `X'01'`; a slot removed
  while its stream opens is checked by the bridge; a connection between
  the map entry and the slot entry of a new client fails.
- Credentials are dropped without wiping: design silent for this crate;
  wiping is only proposed, and the crate has `vstd` alone.
- An empty `--data-root` or `KYUBI_DATA_ROOT` counts as given, and the
  directories become relative: design silent.
- A session with no accounts may start automation, and removed accounts
  are not counted: NP-1's allowlist covers any added later.
- `KeyStorage::Keyring` is a constant in the shell: it is the setting's
  default, and passphrase mode is unbuilt (`TODO.md:7885`).
- `acl_acceptable` and `mode_acceptable` have no shell caller: the
  startup check is recorded as unbuilt (`TODO.md:2316`).
- An empty protected DACL is accepted: it grants nobody access. Who owns
  the directory is not a fact the functions take: Q159 asks this for
  Unix; for Windows the design is silent.
- `next_account_label` gives the least free number, and `next_order`
  after a removal: both fit the design's words.
- An empty harness allowlist: Q311.
- "Remove account" run again after its sign-out succeeded: Q210.
- A dropped removal ticket keeps the run busy until a restart: written
  down in verification.md §20.
- Secrets are deleted before directories: Q193.
- Orphaned account directories are to be deleted at the next start
  (designed, unbuilt). After a registry is set aside (D-5), every
  account directory is an orphan. Design silent; to settle before that
  cleanup is built.
- `do` draws a frame between reading the revision and passing the mark:
  no edit was found to happen while drawing.
