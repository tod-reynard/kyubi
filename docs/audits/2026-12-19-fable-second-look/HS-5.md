# Audit HS-5: Device-name generator (verification.md §5), Fable's second look

Auditor: verus-auditor, Fable 5.2. Tree `602e9dd87`. Nothing was
compiled, run or changed.

## Scope and state

- Spec files: `crates/kyubi-core/src/device_name.rs` (DN-1 to DN-8) and
  `crates/kyubi-core/src/device_name/typed.rs` (DN-9 to DN-13). Last
  changed by `8e8d45418` (2026-12-12), so the text is the one batch K
  audited at `62a688f1`.
- No Fable audit of this component is in the ledger since 2026-12-16, so
  the whole component was audited, hardest on DN-9 to DN-13.
- Callers read: `crates/kyubi-matrix/src/account/device.rs`,
  `crates/kyubi-matrix/src/account/actor.rs:2212`,
  `crates/kyubi-ui/src/workspace/account_manager.rs`.
- Outside facts checked at their sources on 2026-12-19: the Matrix
  spec's sentence (matrix-spec tag `v1.19`, `device_management.md`: "The
  display names of devices are publicly visible. Clients should consider
  advising the user of this."); Synapse `develop`,
  `synapse/handlers/device.py`: `MAX_DEVICE_DISPLAY_NAME_LEN = 100`,
  Python `len` (code points), `Codes.TOO_LARGE`, no trimming before the
  store; `White_Space` as vstd 2026-11-22 lists it for
  `char::is_whitespace` (25 code points, equal to `spec_space`); ruma's
  `ServerName` carries the port (`ruma-common` 0.21.0, `host()` and
  `port()`).

## Result in short

Nothing WRONG. I agree with batch K that every exec contract determines
its answer: for `typed_permit` the six clauses leave one result for
every input (worked through by cases; an always-refusing body, a body
that sends a blank or unconfirmed flagged name, a wrong position and a
trimmed permit each break a clause). `generate`'s contract pins the
exact string. The findings are about what the rule gives back, what it
is not given, and which sends ask it. Two are leak paths not recorded
before (1 and 3).

## Findings

### 1. DOUBT, leak. The warning names the first entry only, and the confirmation then covers every entry

- **Clause:** `check_typed`, `device_name.rs:2502-2506`
  (`Verdict::Flagged(k)`, the first entry); `typed_permit`,
  `device_name/typed.rs:156-167` (`Flagged(k)` is the first; a permit
  when "this very name was confirmed"). Caller:
  `kyubi-matrix/src/account/device.rs:48-53` (order localpart, server
  name, host name, OS user name) and
  `kyubi-ui/src/workspace/account_manager.rs:489` ("This name holds your
  {}. Send it anyway (ctrl-enter), or change it.").
- **Input:** account `@sam:hs.example`, host `sams-thinkpad`. The user
  types `sams-thinkpad`. Or the independent test's own case,
  `kyubi-matrix/tests/typed_name.rs:148`: `alice on den-host` with the
  list `alice`, `hs.test`, `den-host`, `osuser`.
- **Spec gives:** `Flagged(0)`. The dialog says the name holds "your
  user name on this account". The user, who knows the localpart is
  public to everyone who can read the device name, confirms.
  `typed_permit(name, avoid, Some(name))` is `Ok`. The computer's name
  is published and the user was never told the name holds it.
- **Design wants:** "A typed name passes through a checker that flags it
  if it contains a string the user would not want to publish"
  (verification.md §5, Purpose); "a flagged name only when the user
  confirmed that very name" (privacy-and-security.md, Device display
  name); "A flagged name shows an `Alert` (`.rename.flagged`) that says
  what it holds" (ui-and-keyboard.md, Device names in the account
  manager). The answer has no place for the second entry, so the alert
  cannot say all the name holds.
- **Why it matters more than it looks:** the list's order puts the two
  strings that are public anyway (localpart, server name) before the two
  that are private (host name, OS user name), and a localpart is often
  part of a host or OS user name. The public entry masks the private
  one.
- **Recorded?** No. "First" is DN-6's own wording of 2026-12-04 and was
  never put to the owner. Q261 (4) asks only about a name "flagged by
  another entry at the second ask"; this is the same hole with one ask
  and an unchanged list, so it is worse than Q261 (4) records.
- **Class:** DOUBT, since the design's sentences are met to the letter
  (the name was flagged, that name was confirmed); it leans WEAK on the
  ui-and-keyboard.md sentence.
- **Confidence:** high on the answers (the test pins them); medium on
  the class.

### 2. WEAK. The permit attests neither warning, and "Not proved" leaves out the first

- **Clause:** `typed_permit`'s signature and `ensures`,
  `device_name/typed.rs:141-169`: the inputs are the name, the avoid
  list and a plain `Option<&str>`. verification.md §5, "Not proved"
  (lines 6502-6513).
- **Input:** (a) `typed_permit("quiet-otter", avoid, None)` asked while
  the dialog is still at its warning, or with no dialog. (b)
  `typed_permit(name, avoid, Some(name))` by any caller, for any flagged
  name.
- **Spec gives:** `Ok(permit)` in both. The permit is a capability, but
  what unlocks a flagged name is a string anyone can write, and nothing
  says the public-names warning was passed.
- **Design wants:** "Both are shown with the spec's warning that device
  names are public, and kyubi sets a name only after the user has seen
  it" (privacy-and-security.md, Device display name); "A name goes out
  only after the user generated or typed it and saw the spec's warning"
  (same file, the checklist). §5's Purpose repeats it ("either is set
  only after the spec's warning"), no DN property states it, and "Not
  proved" does not list it. The second half, (b), is listed honestly
  ("that the confirmation passed is the text the dialog showed its
  warning for").
- **Where the decisions are today:** `account_manager.rs:343` and `:354`
  (`Stage::Warning | Stage::Sending` returns) and `:363-364` (the
  confirmation), all shell decisions over plain data (D15). "When the
  shell asks" moves only the text comparison into the core; the fact
  that a warning was shown for this text stays shell state.
- **Class and confidence:** WEAK (an input the design conditions the
  send on is missing; the "Not proved" list is incomplete). High on the
  facts, medium on the class: the owner may hold that the dialog's stage
  is the view's business.

### 3. DOUBT, leak. "When the shell asks" covers the rename only; the design has a second send of a typed name

- **Clause:** verification.md §5, "When the shell asks" (lines
  6444-6448): "`rename_step` asks `typed_permit` once for every rename
  command" and "`Client::rename_device` is called only with a permit".
- **Design:** "It calls `.initial_device_display_name(name)` only when
  the user typed a name, or picked one from the verified generator,
  after the spec's warning" (accounts-and-crypto.md, Login method); "The
  setting is `privacy.device_name` (account scope, default none). With
  no value, kyubi sends no name" (privacy-and-security.md); egress row
  41 names `initial_device_display_name`, the dehydrated device's name
  and the rename.
- **Input:** `privacy.device_name = "sams-thinkpad"` in a settings file
  (hand-written, copied from another machine, or kept by the dialog once
  that is built), then a password login for `@sam:hs.example`.
- **Spec gives:** nothing: no property says this send asks
  `typed_permit`. If it does not, an empty, blank, over-long or flagged
  stored name goes out at login. If it does, the design does not say
  what the avoid list is before an SSO login (no MXID yet), what counts
  as the confirmation of a stored flagged name, or whether a stored name
  the user never saw a warning for is sent. Whether a set value also
  names dehydrated devices is not said either ("gives dehydrated devices
  no name" is written for "no value" only).
- **Recorded?** In part: TODO.md ("The device rename: what is left")
  says the name is not kept as `privacy.device_name` and "an onboarding
  login cannot take a name". That the spec's ask rule must cover that
  send, and the three open inputs, is not recorded.
- **Confidence:** high that §5 names only the rename; the path is not
  built, so no name leaks by it today.

### 4. DOUBT, across accounts. The avoid list holds one account's strings

- **Clause:** `check_typed`'s `avoid` (`device_name.rs:2502`) as the
  design fills it; `kyubi-matrix/src/account/device.rs:203-208`.
- **Input:** own accounts `@sam:a.example` and `@fox99:b.example` in one
  profile. In the dialog for the first, the user types `fox99-laptop`.
  Second input: `privacy.device_name` set once at application scope
  (configuration.md, Max scope: an `account` setting "may be set at
  application, profile or account scope"), so every account's device
  gets the same typed name.
- **Spec gives:** `Clear`, a permit, no warning. The first publishes one
  account's localpart on the other's device; the second gives two
  accounts on one server the same uncommon device name.
- **Design:** the list is "the MXID localpart, the server name, the OS
  host name and the OS user name" (privacy-and-security.md), one MXID.
  "Linkage between local accounts" names for device names only that "the
  device-name generator draws fresh random words". It is silent on typed
  names and on other own accounts' identifiers.
- **Recorded?** No. §5's "Not proved" has "that the `avoid` list holds
  the right strings", which does not put the question to the owner.
- **Confidence:** high on the answers; the design is silent, so this is
  the owner's.

### 5. WEAK, low. What flags a name is stated once in Verus

- **Clause:** `spec_fold`, `spec_occurs_at`, `spec_contains_folded`,
  `spec_flags`, `device_name.rs:1360-1389`.
  `lemma_dn6_what_flags_a_name` and `lemma_dn6_what_occurs`
  (`:3472-3499`) unfold the same bodies and hold no case in values. In
  `typed.rs`, every positive case of `lemma_dn13_cases` uses the empty
  avoid list (`:338-347`), and both DN-12 lemmas quantify over
  `spec_flags`.
- **What passes:** a `spec_fold` that folds one byte too many or too
  few, or an occurrence that folds the name's side only, with the body
  changed to match, verifies. DN-12's second statements sit on top of
  the same relation, so §5's sentence "Each rule is stated a second
  time" (line 6424) holds for DN-12 only above `spec_flags`.
- **By hand:** the relation is right: `A`..`Z` (0x41 to 0x5a) fold to
  `a`..`z`, 0x40 and 0x5b do not, both sides are folded, no byte of a
  multi-byte character is in the range, and a whole encoded entry can
  only stand at a character boundary.
- **Mitigation that exists:** tests, not proofs:
  `kyubi-matrix/tests/device_name.rs:82-114` and
  `typed_name.rs:142-148`. D77 does not require older components to be
  brought up ("Existing components are not rewritten for this rule").
- **Confidence:** high.

### 6. NOTE. A server name with a port has the hole Q340 (f) records for the host name

- **Clause:** `kyubi-matrix/src/account/device.rs:206`,
  `user.server_name().to_string()`, fed to `check_typed`.
- **Input:** `@sam:hs.example:8448`; the user types `box at hs.example`.
- **Gives:** `Clear`: the entry is `hs.example:8448`, which does not
  occur in the name. The same for an IPv6 literal with brackets.
- **Design:** "the server name", which by the Matrix grammar includes
  the port; the purpose points to the host part. Q340 (f) asks this for
  the computer's name only, so it is wider than recorded.
- **Confidence:** high.

### 7. NOTE, shell. A late answer lands on whatever dialog the panel holds then

- **Clause:** `account_manager.rs:369-372` (`Cancel` removes the dialog
  in any stage, `Sending` too), `:294` (a new dialog for the panel) and
  `:424-449` (`renamed` finds the dialog by panel alone).
- **Input:** in one account manager, submit `sams-thinkpad` for account
  A while A's actor is busy; `escape`; select B; `r`, `enter`, type the
  same name. A's answer `Flagged(Localpart)` arrives.
- **Gives:** B's dialog becomes `Flagged(Localpart, name)` with A's
  class, and `ctrl-enter` sends the name on B with `confirmed`, past B's
  own check. A late `Ok` closes B's dialog with "Device renamed". The
  name must be retyped exactly before the answer comes, so the window is
  small.
- **Design:** "a flagged name only when the user confirmed that very
  name". With `typed_permit` the same path stays open, because the
  confirmation is a name and names no account (K's dropped line on
  `NamePermit`).
- **Confidence:** medium-high from reading; not run.

## Considered and dropped

- A name of U+200B or U+FEFF alone is sent; the 64-byte bound; nothing
  trimmed; no control character refused: Q261 (1), (2), (3), (5) and
  K-10. Not worse than recorded.
- A confirmation outlives a changed avoid list: Q261 (4). Finding 1 is
  the wider case.
- The host name with its domain: K-5, Q340 (f).
- A host or user name that cannot be read is an empty entry and flags
  nothing: recorded as fail-open in TODO.md. The core cannot tell
  "unread" from "empty", and the user is not told the check was partial;
  the design is silent.
- `NamePermit` names no account: K dropped it; the design is silent.
  Finding 7 is a shell path to it.
- A typed name that holds `kyubi`: not flagged. The checklist's "Never
  put `kyubi` in anything that leaves the machine: headers, device
  names" reads as what kyubi itself writes; whether a typed name is
  warned about is not stated. For the owner.
- Clearing an OAuth-derived name (D23, Q12) cannot go through
  `typed_permit`, which refuses the empty name "confirmed or not", so
  "`rename_device` is called only with a permit" will need an exception
  or a second token when the clear is built. The design does not say how
  a name is cleared.
- A homeserver whose base URL is on another domain than the server name
  (delegation): that host is not on the list. The design names "the
  server name".
- ASCII-only folding and other normalization forms: the design says
  ASCII, and "Not proved" lists them.
- A generated name that an avoid entry occurs in is flagged: a listed
  reading; the safe end.
- The order `Empty`, `TooLong`, `Blank`, `Flagged`, and 65 spaces being
  `TooLong`: listed readings; no leak either way.
- `rename_step` does not ask `typed_permit`, so a blank or over-long
  name is sent today: recorded in TODO.md, waits on Q261.
- A rename submitted and then escaped is still sent: the submit was the
  user's act.
- `generate`: the contract is `name@ == spec_generate(i, j)`; a `u16`
  reduced modulo 256 has no bias; the shell's indices are the low 32
  bits of a v4 UUID, which hold no version or variant bit. No finding.
  That no two words are equal and that no word names kyubi rest on the
  test and the owner's review, as §5 says.
- `White_Space`: 25 code points; `spec_space`, vstd's `is_white_space`
  and the test's table agree. Synapse's limit and the spec's sentence
  are as §5 cites them.
- `Debug` of `NamePermit`, `NameRefusal` and `Verdict` prints a length
  or a position, never text (`kyubi-core/src/fmt.rs:3344-3372`).
