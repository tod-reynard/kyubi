# Post-quantum sessions between Kyubi devices

How two Kyubi devices could add a post-quantum secret to the encrypted
session they already have, while Matrix has no such protocol. Written
2027-01-02. Accepted by the owner the same day, to be built in
[steps](#steps-each-with-a-place-to-stop)
([D1420](../architecture.md#decision-records)). Nothing is built yet.
The exact exchange is
[its own document](post-quantum-sessions-protocol.md), and where the two
differ that one is right.

Code was read in vodozemac 0.12.0 and in the vendored matrix-sdk-crypto
0.21.0. The upgrade itself was tried in a throwaway program with
vodozemac 0.12.0 and aws-lc-rs 1.19.0. Claims marked *inferred* were
neither read nor tested. [What was checked](#what-was-checked) lists
what could not be reached.

## The short version

- It works without a fork of vodozemac and without publishing anything.
  Two devices exchange an ML-KEM key and its ciphertext as ordinary
  encrypted messages, mix the result with fresh secrets, and go on in a
  new Olm session that starts from the mixed key.
- It protects messages sent after the upgrade from somebody who records
  them now and breaks Curve25519 later. It does not stop somebody who
  can break the curve while the upgrade happens.
- The matrix-sdk work is harder than the cryptography. As the SDK is
  today, a homeserver can make it fall back to a fresh classical session
  without breaking anything, so the upgrade is worth nothing until the
  vendored crate refuses that.
- The server-side key backup is a larger hole than the sessions. One
  Curve25519 key protects the keys of every message in it. Matrix's own
  plan for key agreement does not close it.
- Matrix.org said on 2026-12-24 that the crypto team at Element now has
  PQXDH "as a priority". This design has to be cheap to throw away, and
  it is: it publishes nothing and changes no format that others read.
- Recommended order: a formal model first, since it is cheap and can
  stop the rest. Then the backup, which is worth closing whatever
  upstream does. Then the owner's own devices. Then look at upstream
  again before offering it to other people.

## What it protects against

| Somebody who… | Protected? |
|---|---|
| records traffic now and breaks Curve25519 later, by a quantum computer or by mathematics | Yes, for messages whose room keys were made after the upgrade, if every device that got the key was upgraded and no [other way to the key](#rooms-and-every-other-way-to-a-room-key) is open |
| records an upgrade and breaks ML-KEM later, but not the curve | Yes. The new session is at least as strong as the old one |
| can break the curve during the first upgrade | No, unless the two share a [secret of their own](#the-upgrade), as own devices can. Otherwise they can sit between the two and upgrade with each |
| can break Ed25519 | No. They can sign a device of their own into the account, and it upgrades honestly |
| gains the power to break the curve after the upgrade | They can't read or enter the upgraded session. They can pretend to be a device that lost its state, which is why [that case asks](#when-a-device-loses-its-state) |
| copies a device's store once | Until the next repeat of the upgrade. In between, only the classical ratchet heals, which helps against a thief who can't break the curve |
| sits on a device | No, as today |
| wants proof that somebody wrote a message | Nothing new. The upgrade signs nothing, so it is as deniable as Olm |

Who can record: a homeserver always, its own and every other one in the
room. Kyubi's connection to its homeserver prefers a post-quantum key
exchange already (D720), so somebody on that line gets less.

Messages from before the upgrade stay as they were. So do those after it
whose room key was made before it, so the upgrade ends the room's
outgoing Megolm session and the next message starts a new one.

Megolm itself is a chain of hashes with AES and HMAC. It needs no change
for secrecy, since only the delivery of its keys uses the curve. Its
messages are signed with Ed25519, and forging them needs a break at the
time of sending.

Signal's PQXDH has the same limit: it is
[not safe against an active quantum attacker](https://signal.org/docs/specifications/pqxdh/),
since its authentication is still classical. Apple says the same of
[PQ3](https://security.apple.com/blog/imessage-pq3/).

## The upgrade

Two devices that have a working Olm session send each other four
messages. The first three go through the old session, the fourth is the
first of the new one.

| | From | Holds | Size of the Olm message (bytes) |
|---|---|---|---|
| Hello | either | the versions it can speak | about 900, as any small message |
| Offer | the other | the offer's number, a fresh ML-KEM encapsulation key, 32 random bytes | 3,008 |
| Answer | the first | the offer's number, the ciphertext, 32 random bytes, a fresh X25519 ratchet key, a confirmation tag | 3,104 |
| Finish | the offerer | anything, in the new session | as any message |

Sizes are for ML-KEM-1024, modelled on the SDK's JSON with made-up
identifiers, before base64. ML-KEM-768 gives 2,496 and 2,464. An
`m.room_key` is 1,408.

A device that does not know the hello ignores it (*inferred* for other
clients, Q1612), and it never gets anything larger. So a device running
Element costs one small message for each run of Kyubi, and three more at
most if a message of it can't be read.

**Keys.** With `T` the hash of the transcript:

```text
root, chain, confirm =
    HKDF-SHA-256(ikm  = mlkem_secret ‖ random_offer ‖ random_answer,
                 info = label ‖ T)
```

`T` covers the version, both user and device IDs, both devices'
Curve25519 and Ed25519 keys, the offer's number, whether the old session
was itself an upgraded one, the encapsulation key, the ciphertext, both
random values and the new ratchet key. Each field has its length in
front. Covering the encapsulation key and the ciphertext matters: an
early analysis of PQXDH found an
[attack by encapsulating again](https://www.usenix.org/conference/usenixsecurity24/presentation/bhargavan)
where the key was not bound.

The random values travelled inside the old session, so an attacker has
to open that session *and* break ML-KEM. The old session's own keys are
never taken out, which saves two calls into vodozemac's low-level
interface.

**One more secret between own devices.** Devices of one account that
were set up with the recovery key share secrets that came to them by
symmetric encryption alone. A key derived from one of them goes into the
HKDF as a fourth input, with its own label. It would hold even if the
curve and ML-KEM both fell, and it shuts out somebody who can break the
curve during the upgrade. The candidate is the seed of the self-signing
key, which the SDK can hand out already: breaking Ed25519 gives the
number that signs, not the seed it was hashed from. Two limits. A device
that was given the seed by another device over classical Olm gains
nothing, since a recording of that opens later. And an attacker in the
middle can claim that the other device lacks it, so a device that has it
doesn't go on without it until the user has said so. The
[formal model](../models/post-quantum-sessions/README.md) shows both:
with devices that insist on the secret it finds no attack by somebody
who can break the curve, and with devices that go on without it, it
finds one. The idea is from the
[wider research](#compared-with-the-wider-research).

**The new session.** vodozemac 0.12.0 has `from_root_key_material` and
`from_root_key_material_inbound` behind its feature `low-level-api`. The
answerer uses the first and the offerer the second. Later steps of the
ratchet mix X25519 results into the root key, and a root an attacker
doesn't know stays unknown even if they know every one of those results.

**Confirmation both ways.** The answer's tag is an HMAC of `T` under
`confirm`, so the offerer knows that the answerer has the key. The
finish is the first message that decrypts in the new session, so the
answerer then knows the same of the offerer. The offerer must be the
first to speak in the new session. Tried both ways: if the offerer
speaks first, every message of the new session has the ordinary form. If
the answerer does, its messages are pre-key messages, which name a
one-time key in the clear that the homeserver never handed out, and that
would give the upgrade away.

**Races and losses.**

- If both offer at once, the offer of the device with the smaller
  Curve25519 key counts, and the other is dropped on both sides.
- Offers have rising numbers. The answerer stores its new session before
  it sends the answer. The same offer gets the same answer again, never
  a second key, an older one gets nothing, and only a newer one replaces
  the session. So the answerer can't lose a session that the other uses.
- The offerer installs the session and deletes the ML-KEM secret in one
  write to the store. An answer to any other offer is ignored.
- Without an answer the offerer tries again after an hour, a day and a
  week, each time with a new key, and then stops until it hears from the
  device. Nothing waits for it meanwhile unless the room
  [requires it](#prefer-or-require).
- Until the finish arrives the answerer sends through the old session
  and counts the pair as not upgraded.

**Repeating it.** The same four messages minus the hello, inside the
upgraded session, every 7 days or 100 Olm messages, whichever is first
and only while the two are talking. That is what heals a session after a
stolen store against somebody who can break the curve. PQ3 repeats
[about every 50 messages and at least every 7 days](https://security.apple.com/blog/imessage-pq3/).

**ML-KEM-1024, fixed.** NIST's default is ML-KEM-768, and TLS uses it.
The larger one costs about 500 to 650 bytes a message here, sent once a
week. Recent work on module lattices gets costlier with their rank, 3
against 4
([pqprobe](https://pqprobe.com/blog/anthropic-lattice-result-deployed-parameters),
not a primary source), and nobody has to speak the same size as a
server. It is no setting, because a choice between two would have to be
negotiated, and that is one more thing to downgrade. A new size is a new
version.

## Downgrades

### What the SDK does today

Read in the vendored crate, not tried out:

- `get_most_recent_session` (`src/identities/device.rs`) sends with the
  session that was created last.
- An Olm message that can't be decrypted marks its sender's device as
  wedged (`src/session_manager/sessions.rs`). If the newest session is
  over an hour old, the SDK claims a one-time key, starts a new
  classical session and prefers it from then on.
- The sender of a to-device message is whoever the homeserver says it
  is.

So a homeserver can hand over one broken message in somebody's name, and
an hour-old upgraded session is replaced by a classical one. No key is
broken, and nobody is told.

### The rule against it

Once a pair is confirmed, the vendored crate **pins** it. Room keys,
secrets, forwarded keys and history bundles for that device leave only
through an upgraded session, whichever newer sessions exist. A classical
session may still be made and read, but for the exchange it carries only
a request to start over. A room key that arrives through one is kept,
since the other device may not have had the finish yet, and its messages
are not called protected. A broken message in the name of a pinned
device is answered with a small one in the upgraded session, at most
once an hour. Only a device that has no such session, or that can't read
several in a row, asks to start over
([all the cases](post-quantum-sessions-protocol.md#4-what-each-side-does)).

Dropped messages can't cause a fallback. They can only stop or delay an
upgrade, and then the interface says that the device is not upgraded. A
homeserver that drops every offer keeps two devices classical for as
long as it likes. It can't tell which messages are offers from their
type, only guess from their sizes, and "require" turns the guess into
messages that wait instead of messages it can record.

### When a device loses its state

A device whose whole store is gone signs in as a new device. So a known
device that has lost only its upgraded session is rare: its data folder
was restored from an older copy, or its store was damaged. Its request
to start over comes through a classical session. It names a message it
couldn't read, so a homeserver can't make one out of an old message, but
somebody who can break the curve by then could send the same.

Keys for that device therefore wait, other devices get theirs as usual,
and a notice over the message field says that the device of that person
asks to start the post-quantum protection again, with "Start again" and
"Not now". A homeserver can bring this question about by damaging every
message of a device for hours, so the notice says that too. The device's
page has "Send as before" for somebody who has to go on without the
protection. It lasts until they ask for another try. Nothing else unpins
a device. A setting allows it to happen by itself with only a note
afterwards. Asking is the default, by the owner's rule that the private
choice is.

### Several and new devices

Every pair of devices upgrades for itself: two people with three devices
each have nine pairs across and three within each account. A new device
starts with the hello. A
[dehydrated device](https://github.com/matrix-org/matrix-spec-proposals/pull/3814)
can't answer, since it is asleep by design, so a key sent to one is
always exposed. Kyubi's own is off by default.

## What an observer can tell

Nothing is published. No profile field, no device key, no new one-time
key, and the event types are inside the encryption. The homeserver sees
what it sees of any encrypted to-device message: sender, receiver, time,
size and count.

One message of about 4 kB each way, once a week, is still a pattern.
Ordinary messages between devices are about 1.2 to 1.9 kB in base64.
**Padding** would cut offer and answer into pieces the size of an
`m.room_key` and send them at random moments with other traffic:

| | Messages for each upgrade | Base64 for each upgrade |
|---|---|---|
| As they are | 3 to 4 | about 10 kB |
| In pieces of an `m.room_key`'s size | 10 to 14 | about 19 to 26 kB |

That defeats a filter that looks for the size. It does not hide from a
homeserver that compares how many of these messages go out with how
often the room is written in, since a pair that exchanges ten with no
new message in any shared room stands out. Recommended: pieces from the
start, sent only within minutes after a real room key went to that
device. Leaving it for later would leave the first weeks of every pair
on record.

To **the other person's device** the hello says that this account uses a
client that speaks this. Today only Kyubi would.
[D23](../architecture.md#decision-records) lets a feature do that if it
is off by default and the interface says so, which is how the
[settings](#settings-and-words) are made.

## Rooms, and every other way to a room key

A message is as safe as the worst-protected copy of its room key. These
are the copies:

| Way | Protected by | With this plan |
|---|---|---|
| A recipient's device without the upgrade | Olm, X25519 | Exposed. Said so, or the message waits |
| **Server-side key backup**, this account's | one X25519 key for everything | Exposed. See below |
| Key backup of any other recipient, or of another client of this account | the same | Exposed, and Kyubi can't see it unless the other Kyubi says so |
| Keys forwarded between own devices | Olm | Through the pin |
| Secrets sent to a new own device, the backup's key among them | Olm | Through the pin, but whatever was ever sent classically stays exposed |
| History bundles for somebody invited (MSC4268) | the file by AES, its key by Olm | Through the pin |
| Dehydrated devices | Olm | Exposed |
| Kyubi's own [key pool](../architecture.md#decision-records) (D46) | never leaves the computer | Nothing to do |
| Key export to a file | a passphrase and AES | Nothing to do |
| Secret storage on the server | a symmetric key | Nothing to do |

### The key backup

`m.megolm_backup.v1.curve25519-aes-sha2` is the only kind the SDK has.
Its public key is on the server and every room key is encrypted to it.
Breaking that one key opens everything the account ever backed up. The
backup is on in Kyubi, and most other clients offer it too. A homeserver
needs no recording to hold it.

What an account can choose, for rooms with the post-quantum switch on:

| Choice | Gain | Cost |
|---|---|---|
| Keep those rooms' keys out of the backup | closes the largest hole for this device | a new device can't read them unless another own device hands the keys over; needs one more change in the vendored crate |
| No server backup at all | the same, for every room | the same for every room; exists today |
| An encrypted export on this computer | keeps history safe to restore, with symmetric encryption only | the user has to keep the file |
| Keep the backup | nothing changes for recovery | those messages are not protected, and the interface says so |

By the owner's rule the first is the default where the switch is on, and
the dialog that turns it on says what that costs and offers the export.
It helps only if no other client of the same account uploads the keys
itself, which Element does when its backup is on.

Matrix has an old proposal for a symmetric backup
([MSC3270](https://github.com/matrix-org/matrix-spec-proposals/pull/3270),
last changed 2024-03-08), which would close this for everybody. An
account has one current backup, so Kyubi can't change its kind without
taking it from the account's other clients. This is worth raising
upstream whatever happens to the rest of this plan.

### Prefer or require

Per room, with "prefer" as what a room gets when the switch is on:

- **Prefer.** Messages go out as today, over the upgraded session where
  there is one. The room's info says which devices are missing.
- **Require.** A message waits until every device that would get its key
  is upgraded. The composer names the people whose devices are missing,
  with a choice to send this one anyway. No notice of a withheld key
  goes out, since that would tell the homeserver.

"Require" makes sense for own devices, and for a direct chat in which
both people use only Kyubi. In a larger room it means that nobody can
write as soon as one member opens Element, so Kyubi offers it only where
every present device is upgraded already.

## Where it goes in the code

Everything about the order of messages, keys and pins is decided in
`kyubi-core`. `kyubi-matrix` sends and receives through the SDK's raw
to-device calls, which `history_share.rs` uses already, and computes
ML-KEM and HKDF behind one small module.

Kyubi's copy of matrix-sdk-crypto (D444) has five changes in six files
today. This adds about seven:

| Change | File | Lines changed there by 0.20.0 / 0.21.0 |
|---|---|---|
| vodozemac's `low-level-api` | `Cargo.toml` | 71 / 35 |
| A mark on a session, kept with it | `olm/session.rs` | 50 / 0 |
| Installing a session made from a key | `olm/account.rs` or `machine/mod.rs` | 319, 643 / 46, 161 |
| Which session sends, and refusing without one | `identities/device.rs` | 204 / 0 |
| A broken message doesn't replace a pinned session | `session_manager/sessions.rs` | 75 / 0 |
| "Require", and a new room key after an upgrade | `session_manager/group_sessions/` | 412 / 0 |
| Keys left out of the backup | `backups/mod.rs` | not counted |

matrix-sdk releases every two to three months. Each of these has to be
read again at each release, by hand, because a wrong merge here fails
silently: the message goes out, only classically. So each change gets a
test that fails if it is lost, among them one that plays the homeserver
of [the downgrade above](#what-the-sdk-does-today). Everything that
sends over Olm passes `DeviceData::encrypt`, which makes that one place
the guard for all of it.

`from_root_key_material` is called low-level for a reason and could
change or go. vodozemac is pinned by the SDK, so Kyubi would notice at
an update and not before.

## Which ML-KEM

| | aws-lc-rs 1.19.0 (locked; 1.20.0 is out) | libcrux-ml-kem 0.0.13 | RustCrypto ml-kem 0.3.8 |
|---|---|---|---|
| In Kyubi already | yes, for TLS | no | no |
| Proved | C code free of memory and type errors (CBMC). Assembly for x86-64 and AArch64 correct and free of secret-dependent timing (HOL Light). [No proof that the C code computes FIPS 203](https://github.com/pq-code-package/mlkem-native/blob/main/SOUNDNESS.md) | most of the arithmetic for AVX2 and portable code, in F\*. Its own table lists the generic encryption layer at 0 of 21 functions and the matrix code at 0 of 5 correct | nothing |
| On Windows | the portable C, *not* the proved assembly (read in `mlkem_native_backend.h`) | portable or AVX2 Rust | portable Rust |
| Constant time | proved for the assembly alone | not proved | not proved |
| Outside review | not looked into | the paper below | "never been independently audited" |

[ePrint 2026/192](https://eprint.iacr.org/2026/192) reports 13 findings
in libcrux and hpke-rs, nine in code outside the proofs and four in
specifications or proofs. Of the ML-KEM ones, a wrong decompression
constant and a missing inverse NTT stood in the specification while the
Rust code was right, and one proof about serialization was false
([the authors' follow-up](https://symbolic.software/blog/2026-02-12-ce-labs-response/)).
The fault in the AArch64 fallback of SHA-3 was fixed in libcrux-ml-kem
0.0.4, and the three faults in specification and proof are fixed on its
main branch (read 2027-01-02 by the wider research). The other findings
were not checked. No release on this list may be called a *verified*
ML-KEM without saying which part.

**Proposed: aws-lc-rs.** It adds no crate, it is the one most widely
used, and its keys can be written down and read back, which an offer
that outlives a restart needs. All calls go through one module, so
another crate can take its place. The choice doesn't hang on the proofs:
since the old session's secret is mixed in, a wrong ML-KEM can lose
messages or leak its own secret, but it can't make a session weaker than
today's.

Key generation, encapsulation and decapsulation together took 128 µs for
ML-KEM-1024 in an unoptimised build. Time is no argument here.

## What gets proved, and what doesn't

**In Verus**
([components 240 and 241](../verification.md#240-the-post-quantum-upgrade-of-a-session),
verified 2027-01-02 but for the encoding):

- The steps of an upgrade: no input in any order, repeated or missing,
  leads to two different keys for one offer, to an installed session
  without a checked tag, or to a deleted session that the other may use.
  Deleting the ML-KEM secret and installing the session are one action.
- The route: for a pinned pair, a permit to send a room key or a secret
  exists only for an upgraded session. Without the permit the shell has
  nothing to call the send with. This is "no silent fallback".
- Starting over needs the user's yes, or the setting.
- Key separation as far as it is plain data: the transcript's encoding
  is injective, so two different exchanges never give the same bytes,
  and the labels of different uses differ. This and how pieces are put
  together are specified with step 2, where the bytes are made.
- The claim: the interface gets the word "protected" for a message only
  if this device sent it, every device that got the key got it through
  an upgraded session, none is a dehydrated one, the key is in no backup
  Kyubi knows of, and every one of those devices had said before that it
  backs nothing up. Of a received message only its sender knows who else
  got the key, so Kyubi says that it came protected and no more.

**Assumed:** ML-KEM, HKDF, X25519, vodozemac, the SDK, and that the
vendored changes call the core where they should. The last is covered by
tests and the shell review.

**A symbolic model is worth making, and before the code.** Verus shows
that the code follows the protocol. It doesn't show that the protocol is
any good. PQXDH's re-encapsulation attack was found by a formal
analysis, and both PQ3 and Signal's SPQR had one. ProVerif fits the
first questions: secrecy of the new root when the curve falls later,
when ML-KEM falls later, agreement on the transcript, and what somebody
gets who steals a store between two repeats. Tamarin handles endless
repeats better, if that turns out to matter. Both model ML-KEM as
perfect, so this is no proof of security in the cryptographer's sense.

## The alternatives

| | Why not now | What it does better |
|---|---|---|
| **PQXDH with published keys** ([vodozemac#120](https://github.com/matrix-org/vodozemac/pull/120), [matrix-spec#2492](https://github.com/matrix-org/matrix-spec/issues/2492)) | No MSC. The pull request is of January 2024, uses the Kyber from before the standard, has no fallback keys and no finished message format, and is on hold. Published keys would mark Kyubi's users, and the format would have to be thrown away when Matrix has one | Covers the very first message. Will work with every client once it is the standard. This is what Kyubi should use in the end |
| **SPQR** ([Signal](https://signal.org/blog/spqr/)) | Changes every message of the ratchet, so it means a fork of vodozemac. Small pieces beside each message suit chats with many Olm messages, and in Matrix most messages are Megolm | Heals all the time, not weekly. Its pieces are the model for the padding here |
| **The proposal in [vodozemac#477](https://github.com/matrix-org/vodozemac/issues/477)** | By its title it adds protection around Olm without changing the ratchet, as this does. Its text could not be read for this plan. Read it before step 0 | Unknown |
| **Whisker's layer** ([description](https://github.com/anti-ghostsec/whisker/blob/main/docs/PQ_PROTOCOL.md)) | Publishes a profile field that names the client. Uses long-lived ML-KEM keys, so a stolen key opens earlier traffic. "Hasn't had an outside review yet" | Encrypts the message again inside Megolm, so the key backup exposes nothing. Signs with ML-DSA-65. Works with Whisker's users |
| **Direct chats only, with a key of their own** | A second layer around each message, for which search, notifications, edits and history would each need work. The sessions here cover direct chats anyway | Would leave room keys out of the question, as Whisker's does |
| **Wait** | The other side's traffic is being recorded meanwhile, if anybody does | Costs nothing, and can't be wrong |

Nothing here has to be replaced at the other end when Matrix has its own
protocol. Kyubi stops saying hello, the SDK makes new sessions the
official way, and the pin accepts those as equal. Until that version is
trusted by the pin, upgraded sessions go on working in every vodozemac,
since they are ordinary Olm sessions. Repeating the upgrade may stay
useful after that: PQXDH alone heals nothing after the first message.

## Settings and words

- `labs.post_quantum`, off by default. Turned on, the account's own
  devices upgrade among themselves. The text says that it is an
  experiment without outside review, and what it leaves out.
- For other people it is turned on per chat. The question says that
  their device will learn that this account uses Kyubi, or a client like
  it. An offer from somebody else is shown as a question too, unless the
  chat has it on, because an answer tells them the same.
- Prefer or require, the key backup of those rooms, and starting over by
  itself are settings with the defaults given above.

D720 says that nothing may suggest that messages have post-quantum
protection. That stays true until a room meets the core's claim, and
then the words are about single messages: "The key to this message was
sent with post-quantum protection to all 4 devices." When it doesn't
hold, the text names the reason: a device, the backup, or when the key
was made. No shield changes its colour for it, and a room gets no badge
that could be read as "safe".

## Before it is ever on by default

Somebody outside has to read the protocol and the vendored changes.
Candidates, none of them asked, and no price known:

- **Least Authority**, who reviewed vodozemac in 2022.
- **Symbolic Software**, who wrote ePrint 2026/192 and make Verifpal.
- **The authors of the published analyses** of Matrix and of PQXDH. They
  may look at a model for nothing, if the question interests them.
- **Element's crypto team**, who know the traps best and are working on
  the same problem. Writing to them in public names Kyubi, so that is
  the owner's step.

Funds such as NLnet and OSTIF pay for such reviews for free software
(*from memory*, as is the year of Least Authority's review).

## Steps, each with a place to stop

0. **Model and specification.** The protocol in ProVerif and this text
   made exact, and the rules of c240 and c241 specified and proved (all
   done 2027-01-02). Read vodozemac#477 (left). *Stop if* the model
   finds something that needs published keys, or upstream has an MSC by
   then that Kyubi could follow.
1. **The backup, and the truth about today.** Room info says what
   protects a room's keys now. A setting leaves chosen rooms out of the
   backup, with the encrypted export beside it. *Useful even if* nothing
   after this is built. (Built 2027-01-02, D1421 and D1422.)
2. **Own devices.** The upgrade, with the secret that own devices share,
   the pin and the tests for downgrades, between two Kyubis of one
   account. Learn what it does to sync, storage and the next SDK update.
   *Stop if* keeping the vendored crate up to date takes more than it
   gives.
3. **Look at upstream again,** then **direct chats** with somebody who
   has Kyubi too, by consent on both sides. *Skip it if* Matrix's own
   version is months away by then.
4. **Rooms**: what is missing, prefer and require.
5. **Comparing a code.** Both people compare a short code made from `T`,
   in person. That shuts out somebody who can break the curve today, for
   that pair of devices, and needs no new signatures. Only if the public
   picture of Curve25519 gets worse.

On by default is not among the steps. It needs the outside review.

## The case against building it

A home-made protocol with no outside review sits under the one thing
that must not fail. Few people will have Kyubi on every device of a
chat, and one Element turns the claim off. Element's team may finish
first. What speaks for it: a mistake in the mixing can't make a session
weaker than today's as long as the old secret goes in, step 1 stands by
itself, and recorded traffic can't be protected afterwards. A mistake in
the pin is likelier, and its worst case is messages that don't arrive.
That is why the steps start with one's own devices.

## Compared with the wider research

A second record of the same day,
`docs/research/2027-01-02-verified-and-post-quantum-crypto.md`, compares
all forms of post-quantum messages and all of Kyubi's cryptography. Its
view was formed before this plan was read. It comes to the same form, to
ML-KEM-1024 from aws-lc-rs, to a model before code and to the backup
first. Two differences:

- It puts the sessions sixth in its order for all of Kyubi's
  cryptography, after the checks of trust decisions in the core, the
  proved curve code, a second implementation in the tests, and the
  backup.
- It expects a vodozemac with PQXDH within 2027, which is an inference.
  If a draft MSC with test vectors appears before step 2, build that
  instead.

## The roadmap's entry

Suggested words, for the owner to take or leave. Three things in the
present entry are out of date or can be said more exactly:

- NIST did more than advise. On 2026-12-30 it
  [deprecated curves below 384 bits at once](https://csrc.nist.gov/News/2026/accelerating-cryptographic-algorithm-transition),
  P-256 and Ed25519 by name, and disallows them
  [after 2027](https://csrc.nist.gov/projects/crypto-transitions/timelines).
- The
  [US agencies' statement of the same day](https://www.nist.gov/news-events/news/2026/12/usg-follow-joint-statement-post-quantum-cryptography)
  speaks of all prime-field curves but P-384 and P-521. By its wording
  that takes in Curve25519, which it does not name. No agency says that
  P-256 is broken, and no attack or loss of strength has been published.
  That it was broken comes from
  [Bruce Schneier](https://www.schneier.com/blog/archives/2026/12/nsa-urging-transition-to-post-quantum-cryptography.html),
  who has it from a source they call reliable and don't name, and who
  adds that cryptographers mean less by "broken" than others do.
  [Anthropic and OpenAI](https://www.anthropic.com/news/joint-statement-cryptography)
  say they found weaknesses in the mathematics of some cryptography in
  use, and name none.
- Matrix's work is no longer only waiting for money:
  [it was made a priority on 2026-12-24](https://matrix.org/blog/2026/12/24/metadata-private-matrix/).
  There is no date and no specification.

> **Post-quantum encryption of messages.** Kyubi already prefers
> post-quantum key exchange with the homeserver. Messages between people
> are still encrypted with Curve25519 keys, and so is the key backup on
> the server. In December 2026 US agencies urged a faster move away from
> such curves, and NIST deprecated all those below 384 bits. AI labs
> report unpublished weaknesses in cryptography that is in use. Nobody
> has shown an attack on Curve25519, but traffic recorded today can be
> read if one comes. Matrix is working on its own post-quantum key
> agreement (PQXDH), without a date. Until then Kyubi plans to protect
> the key backup first, and then to add post-quantum keys inside the
> encrypted sessions between Kyubi devices: an experiment, off by
> default, that publishes nothing about who uses it.

## What was checked

*Read at the source, 2027-01-01 and 02:* the two NIST pages and the
joint statement (on NIST's site, since NSA's copy refused), Anthropic's
statement, Matrix.org's post, Signal's and Apple's descriptions,
Whisker's protocol, the text of vodozemac#120 and its changes, MSC3270,
the soundness page of mlkem-native, libcrux's status table, the locked
sources of vodozemac, matrix-sdk-crypto and aws-lc-rs.

*Tried:* the upgrade with both sizes of ML-KEM, who may speak first,
that neither session opens the other's messages, a second upgrade inside
the first, and the sizes.

*Not read:* vodozemac#477 (GitHub's pages were not reachable, seven
tries), the full text of ePrint 2026/192 (only its summary and the
authors' follow-up), and the comments on matrix-spec#2491 and #2492
after 8 December.

*Not tried:* the fallback that a homeserver can cause, which is read
from the code, and what Element does with an unknown event inside Olm.
