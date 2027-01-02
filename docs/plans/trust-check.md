# A second check on encryption trust

**Written on 2027-01-02. Steps 1 to 3 of [the order](#the-order) were
approved the same day (Q1604), and step 1 is built: it compares and
logs, and holds nothing back but a yes to other emoji than those that
were shown.** The specification is now
[sections 238 and 239](../verification.md#238-the-own-master-key) of
verification.md, which win over the draft. Kyubi relies on
matrix-sdk-crypto for who is trusted and who gets a key. This plan has
`kyubi-core` decide both a second time, from the keys and signatures
themselves, and also whose message it is. Where the two answers differ,
nothing is trusted or sent. The records are
[D1414 to D1417](../architecture.md#decision-records), the questions
Q1605 and Q1606, and a draft of the specification lies beside this file
([trust-check-draft.rs](trust-check-draft.rs)).

Read on 2027-01-02: the vendored matrix-sdk-crypto 0.21.0 in
[crates/matrix-sdk-crypto](../../crates/matrix-sdk-crypto/README.md),
matrix-sdk 0.21.0, vodozemac 0.12.0, the differences from 0.20.0 to
0.20.1, and Kyubi's own calls. What was run and what is only inferred is
[at the end](#what-was-checked).

## Why

On 2026-12-17 matrix-sdk-crypto 0.20.1 fixed four flaws. In each, a
homeserver or the other side of a verification got a key of its own
trusted. No signature was forged: the library held the right keys and
drew the wrong conclusion. That is a decision over plain data, which is
what the core is for (D15).

Kyubi's specifications don't reach it today. They take the SDK's word as
input: `verified` in [§25](../verification.md#25-verification-actions),
[§111](../verification.md#111-person-panel),
[§155](../verification.md#155-changed-identities) and
[§217](../verification.md#217-device-trust) is the SDK's own flag.

## Two answers, and where the second comes from

Asking the SDK whether something is verified proves nothing about the
SDK. The second answer needs facts of its own:

- **A record of the account's own master key.** Everything else hangs
  from that key by signatures, so it is the one thing that no signature
  can settle. Kyubi writes it into the account's encrypted store, beside
  the record of owed verifications (D873), and only on evidence: the
  private key on this device gives exactly this public key, the user
  compared emoji with an own device, or this device scanned the code of
  a device that trusts the key already. A private key that another
  device sent is none ([D1417](../architecture.md#decision-records)).
- **Signatures Kyubi checks itself**, from the same bytes it then reads
  the keys from, with `aws-lc-rs`, which the root workspace has for TLS.
  vodozemac uses `ed25519-dalek`, so an error in one library's check
  doesn't pass the other.
- **Kyubi's own record of whom the user verified**, in place of the
  SDK's mark for it.

The core gets the list of signatures that held and looks for the chain:
own master key, self-signing key, device; or own master key,
user-signing key, the person's master key, their self-signing key,
device.

**What is still taken on trust.** That Ed25519 signatures can't be
forged and `aws-lc-rs` checks them rightly; the draft says so as a
condition on its lemmas and adds no axiom to the core. That the shell
passes on the bytes it checked. That the keys the SDK encrypts to are
the ones it hands over. And for a comparison of emoji, until the second
hook below exists, that the SDK compared the codes of the right keys,
since the shared secret stays inside it. The keys themselves come from
the homeserver through the SDK's store either way: the second check
judges for itself but doesn't fetch for itself. And a key that leaves by
a path nobody led through the check isn't caught; the table below is
what was found by reading. Whatever Kyubi says of this check in public
has to say these limits too.

## Every place the SDK decides or acts

"Outside" means Kyubi's own code, without a change to the copy. It
reaches far because Kyubi opens the key store itself (`open_stores` in
`kyubi-matrix`): a store of Kyubi's own around `SqliteCryptoStore` sees
every write and answers every read, and the SDK reads the own identity
from the store for each decision.

| Place | What happens there | Reached from outside | Needs |
|---|---|---|---|
| Recovery (`import_cross_signing_keys`) | Marks the own identity verified | Yes: read back as verified only if it is the key on record | |
| Key query (`check_private_identity`) | The same, if the private key is held | Yes, same read | |
| Identity made or reset | The same | Yes, same read | |
| Secrets sent by another own device (`receive_secret`) | Takes private keys and the backup's key from a device held as verified | At its root: with the own identity right, only a device it signed counts. A mark set by hand on an own device (`LocalTrust::Verified`) is read back as unset unless the chain holds | |
| Emoji (`IdentitiesBeingVerified::mark_as_done`) | Marks the own identity or a device verified, signs the other person's key or the own device | The own identity and the device on the next read, and that the user's yes goes to the emoji they saw. Not which keys the codes covered, and not the signature, which is sent at once | Hook 2 for both |
| QR codes | The same | What a scanned code proves, since Kyubi would read it. Kyubi neither shows nor scans codes today | Before codes are built |
| Signing in by QR code (`import_secrets_bundle`) | Makes the identity from the private keys it is given | Yes, same read. Not used by Kyubi | |
| Room keys for new messages (`share_strategy.rs`) | Picks the devices | No | Hook 1 |
| Room history for a new member (`share_room_key_bundle_data`) | The same | Kyubi's own offers yes (D1103), the SDK's on an invitation no | Hook 1 |
| Answering a request for a room key (`should_share_key`) | Gives an own verified device the whole key, others what they had before | No | Hook 1 |
| Answering a request for a secret (`handle_secret_request`) | Gives an own verified device the private cross-signing keys | No | Hook 1 |
| Uploads to the key backup | Encrypts every room key to the backup's key | Yes: the store hands out the keys to upload (`inbound_group_sessions_for_backup`), and hands out none for a backup key it can't vouch for | |
| Keys from the backup, a file or another device | Taken, and marked as not vouched for | The source as for secrets above. What such a key is worth is for the shield to say, not for this check | |
| The sender of a message (`SenderData`, `receive_from`) | Decides the shield and whether a message is shown | Yes for the shield: the store has the device keys each room key came with, and the core looks for the chain from the sender the message names to them. Not for whether a message is decrypted at all | |
| The marks Kyubi draws (§111, §217) | `verified` and `signed` from the SDK | Yes, they'd take the core's answer | |

The backup is the place that is easiest to forget. It is the largest way
out for room keys, no device is involved, and a device wrongly held as
verified could name the backup's key.

### The hooks

Two, both as methods of the SDK's `CryptoStore` trait with a default
that changes nothing, so that the copy's other stores and tests stay as
they are. The line counts are estimates.

1. **Before anything is encrypted to a device** (about 30 lines). Every
   message encrypted to a single device passes `DeviceData::encrypt`:
   room keys, forwarded keys, secrets, history, and the empty `m.dummy`.
   It asks the store first, with the message's type and the device's
   keys. A refused device is treated as an unverified one is today: the
   others get the key, and it is told `m.unverified`. None of the five
   files this touches or leans on for sending changed from 0.20.0 to
   0.21.0, except `store/traits.rs` by 4 lines.
2. **Before a finished verification counts** (about 40 lines).
   `mark_as_done` hands out which keys the codes covered, beside the
   keys it is about to mark or sign. This is the only way to see that
   they are the same. It is the dearer one: `verification/mod.rs`
   changed by 113 lines in 0.20.1 and by 61 in 0.21.0.

Refused: hiding devices or sessions from the SDK in the store. It would
take them for deleted or for not yet contacted, and ask the homeserver
for new sessions again and again *[inferred from the callers]*.

### Would it be better to move a decision into the copy?

For one place, yes. Which keys a comparison covered is known only inside
`mark_as_done`. A proved function of the core that the copy calls there
and obeys is simpler than handing the facts out, comparing and refusing,
and hook 2 is that.

For the choice of devices, no. `share_strategy.rs` would have to be
rewritten around the core, hundreds of lines to carry through each
release, and one decision would replace two. A slip in our rule would
then be the only answer, where today it only holds something back.

For recovery there is nothing to gain: the whole evidence is outside.

## The four flaws

Read in the differences from 0.20.0 to 0.20.1. The draft models how each
old version decided, as read, and has a lemma that it trusts something
the rules refuse.

| Flaw | What the old version did | The second check |
|---|---|---|
| [GHSA-f7mj-mq4w-h54w](https://github.com/matrix-org/matrix-rust-sdk/security/advisories/GHSA-f7mj-mq4w-h54w), recovery | Took the homeserver's identity as verified though secret storage held no private key for it | **Catches it**, from outside. No private key, no evidence |
| [GHSA-45gv-27rj-p9hg](https://rustsec.org/advisories/RUSTSEC-2026-0700.html), a second start | Another comparison took the place of the one on the screen, and the user's yes went to it | **Keys and signatures alone don't catch it**: the second comparison's are all in order. Kyubi has to bind the yes to the emoji that were shown, at its own button, from outside |
| [GHSA-847h-2gmw-xp5h](https://github.com/matrix-org/matrix-rust-sdk/security/advisories/GHSA-847h-2gmw-xp5h), QR codes | Two own devices that had been told the same false identity confirmed it to each other | **Would catch it**, from outside, for a code this device scans. For one it shows, it can only refuse to show a code that says "I trust this key" without a record. Whether the other device scans carefully is that device's matter. Kyubi has no codes, so it wasn't exposed |
| [GHSA-88h7-52fr-r3r8](https://rustsec.org/advisories/RUSTSEC-2026-0699.html), a second key | The code was checked for one key of the identity, and another key of it was used from then on | **Catches it**, from outside: an identity with more than one master key counts as having none. The general fault, a code checked for another key than the one used, needs hook 2 |

So three by the evidence and one only by the button.

Three older advisories were about who sent something. Judged from their
texts and not from the old sources:
[RUSTSEC-2025-0041](https://rustsec.org/advisories/RUSTSEC-2025-0041.html)
(the homeserver puts another name on a message) is caught by the check
of the sender.
[RUSTSEC-2026-0159](https://rustsec.org/advisories/RUSTSEC-2026-0159.html)
(a message to a device passes for another person's) is caught where it
brings a room key, and not for other kinds.
[RUSTSEC-2022-0085](https://rustsec.org/advisories/RUSTSEC-2022-0085.html)
(room keys taken from anybody) is caught only as far as the SDK still
says that a key was forwarded.

The rules were written by somebody who had read the fixes. That they
tell these four apart shows they aren't empty; it says little about a
fifth. The better test is listed under
[fuzzing](#fuzzing-and-libolm).

## When the two answers differ

**What is held back** is the one thing asked about: this device gets no
key, this identity doesn't count, this backup gets no upload.

**The cost of a wrong refusal is high in one case.** Under the default
`send_to` (`cross-signed-devices`) the SDK sends nothing encrypted while
the own identity isn't verified. A wrong "no" about the own master key
therefore stops every encrypted message of the account. A wrong "no"
about one device costs that device its key.

**What the user sees.** For the own identity the account's alert (D872),
with words of its own: Kyubi can't confirm that this identity is yours,
and until then sends nothing encrypted. The way on is to verify this
device or enter the recovery key. For a person the notice over the
message field (D870). For one device its mark and a line in the person
panel. For a message its shield, which says that nothing ties the
message to its sender. The message stays readable.

**How it ends.** With evidence: a verification, the recovery key. Before
anything is said, Kyubi reads the keys once more from the store, since a
device and its owner's identity can come from two key queries. There is
no "trust it anyway" on the notice. If the fault is Kyubi's own, the
setting `security.encryption.second_check` has `report`, which writes
the disagreement to the log and lets the SDK's answer stand. The default
is `enforce`.

**Telling a fault from an attack.** The refusal has a reason, and the
reasons differ:

| What is found | Points to |
|---|---|
| The two libraries disagree about the same signature or derive different public keys from one private key | A fault, never an attack |
| The SDK says verified and Kyubi has no evidence at all | An account from before the record, or a flaw like the first |
| Evidence for another key than the one named | An attack, or an identity the user reset elsewhere. The recovery key tells them apart |
| More than one key in an identity | An attack or a broken client. Nothing sound makes one |
| The chain to a device is missing, and the SDK says it is there | A fault in one of the two |

The log names the reason and no identifier (D22).

## What it costs

**Time.** One check of an Ed25519 signature over 500 bytes took about 45
µs with `aws-lc-rs` 1.19.0 and about 50 µs with `ed25519-dalek` 3.0.0
(one core at 2.6 GHz, 5,000 checks, 2027-01-02). A room with 200 people
and 1,000 devices has at most 1,400 signatures to check, about 63 ms
before the first message, off the UI thread. Each result is kept under a
hash of the signed bytes and the key, so later messages look it up. The
chain search over such a list wasn't measured.

**Wrong refusals**, each from reading and none observed:

- An account marked as verified on a device that doesn't hold the
  private master key. Kyubi has no evidence for it, and a mark from
  before the record can't be told from a wrong one. Recovery brings the
  key, and another device normally sends it after a comparison of emoji,
  so this should be rare *[inferred]*. What happens to such an account
  is Q1605.
- An own device that was compared but never signed by the identity. It
  no longer gets secrets or old keys on request.
- A backup whose key came from another device, signed by a device and
  not by the master key. The SDK signs with both when it has both. The
  draft asks for the master key's signature. Accepting one from a device
  the chain holds for would be the milder rule.

**Upkeep.** Two more places to carry through each release of the copy,
or one without hook 2.

## How it fits with what there is

- **[§25, verification actions](../verification.md#25-verification-actions)**
  says which step a flow may take. It gains one fact: the emoji the user
  saw are those of the comparison being confirmed.
- **[§106, identity reset](../verification.md#106-identity-reset)**
  makes a new identity here, which is evidence. The record is replaced
  in the same step, or the next read would refuse the new key.
- **[§111, person panel](../verification.md#111-person-panel)** models
  which devices read, as the patched copy decides. Its rule stays and is
  the SDK's half. The draft differs from it in one thing: a mark set by
  hand counts for nothing, as D1300 has it for the shield.
- **[§155, changed identities](../verification.md#155-changed-identities)**
  keeps its rules and takes "once verified" from Kyubi's record.
- **[§217, device trust](../verification.md#217-device-trust)** takes
  `signed` and `verified` from the core, so that a mark can't be greener
  than what is sent.
- **D444** gave the copy five changes. Hook 1 sits behind them: it also
  refuses a blocked device. They stay, since they keep the block itself.
- **The second `OlmMachine`** that takes in shared history (D1103) gets
  the same store.

## The order

1. **Report only, without touching the copy.** The store around the
   SDK's, the record of the own master key, the button bound to its
   emoji, the core's rules proved, and every disagreement to the log.
   This shows how often Kyubi would be wrong before it can hold anything
   back. The button can hold at once.
2. **Enforce it for the own identity, the backup and the shield on
   messages**, and start no verification with a person whose identity
   has more than one master key. Still without a change to the copy.
3. **Hook 1**, and enforce it for devices.
4. **Hook 2**, if the owner wants it (Q1606), and in any case before
   Kyubi shows or scans QR codes.

Each step is useful alone. After step 2 all four flaws are covered as
the table says.

## Fuzzing and libolm

Kyubi fuzzes none of the encryption: its targets leave out everything
that needs matrix-sdk.

**Worth doing: a hostile homeserver as a property test.** Random
sequences of what a homeserver and another device can send (key answers,
verification messages in any order and twice, secrets, backups) go to a
real `OlmMachine` with a store in memory. After each, nothing may count
as verified that the draft's rules refuse. This is the test that could
have found the four flaws, and the next one. Random bytes would not
have: each was made of well-formed messages. It needs the rules of step
1 and no patch, and belongs in `kyubi-matrix`'s tests. It should also
change the order in which the SDK's own tasks run:
[B387](../bug-ledger.md#entries) and [B729](../bug-ledger.md#entries)
came from that order, and no proof about single decisions finds such a
fault.

*Built on 2027-01-02* as `account/trust/hostile_tests.rs`, with Hana's
two devices, Yuki's one, and an identity and a device that the
homeserver made for each of them. It judges by who made which key. Of
the list above it leaves out secrets, backups and the order of the SDK's
tasks (`TODO.md`, "Encryption under random input").

**Worth doing, small: a fuzz target for vodozemac's readers** of keys
and messages. It depends on vodozemac alone, so it fits the fuzz
workspace. Upstream has AFL harnesses; whether anybody runs them
regularly wasn't found. They didn't find
[GHSA-pqp6-f7wc-6498](https://github.com/matrix-org/vodozemac/security/advisories/GHSA-pqp6-f7wc-6498)
before 0.11.2 (2026-11-05), a panic on a key of 31 or 33 bytes, which a
target for that function should find quickly.

**Not worth doing: comparing vodozemac with libolm.** vodozemac's own
tests already do, in eight of its source files: messages both ways,
Megolm, the bytes and codes of a comparison, the backup's encryption and
stored state. libolm has been
[deprecated since August 2024](https://matrix.org/blog/2024/08/libolm-deprecation/),
and its Rust bindings are marked unmaintained
([RUSTSEC-2024-0368](https://rustsec.org/advisories/RUSTSEC-2024-0368.html)),
so Kyubi would need an exception for them. And none of the four flaws is
in the layer libolm has.

## What was checked

- **Run:** the draft, with Verus `0.2026.11.22.1ce6a59`: its 33 items
  are accepted. Twelve changes to its rules, among them each of the four
  old behaviours, are all rejected. That is a check of the draft and not
  a verification of Kyubi, which has no such code.
- **Measured:** the two signature libraries, as above.
- **Read:** the places in the table, the four fixes, where Kyubi calls
  the SDK, and that it uses no QR code, no key export and no
  `UserIdentity::verify` outside a reset.
- **Inferred, to be tried in step 1:** that giving the SDK another
  answer on reading the own identity has no side effect beyond those of
  an unverified one; that the flag can be changed through the store's
  serialized form without a patch; that no path encrypts to a device
  past `DeviceData::encrypt` (the other callers of `Session::encrypt`
  are tests).
- **Not looked into here:** what is proved of the signature check
  itself. The research record of 2027-01-02 on verified cryptography
  finds that the library the SDK uses checks signatures with unproved
  code by default, and that AWS-LC's proofs mostly don't apply on
  Windows. Two libraries that have to agree make an error less likely.
  They are no proof.
