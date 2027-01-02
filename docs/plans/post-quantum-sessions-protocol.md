# The post-quantum upgrade of a session, version 1

The exact exchange of [the plan](post-quantum-sessions.md#the-upgrade),
for an experiment ([D1420](../architecture.md#decision-records)).
Written 2027-01-02. Nothing is built. The
[formal model](../models/post-quantum-sessions/README.md) covers
sections 2 and 3, a model of two devices beside it the order of messages
in section 4, and
[components 240 and 241](../verification.md#240-the-post-quantum-upgrade-of-a-session)
have the rules that a device follows.

It may change until the first release that has it. After that, a change
is a new version.

## 1. Values

| Name | Bytes | What it is |
|---|---|---|
| `number` | 8 | the number of the offer: the offerer's clock in milliseconds, or one more than its last number for this device if that is higher |
| `ek`, `dk` | 1,568 and the secret half | a fresh ML-KEM-1024 key pair of the offerer |
| `ct`, `ss` | 1,568 and 32 | what encapsulation to `ek` gives the answerer |
| `no`, `na` | 32 each | random, from the offerer and the answerer |
| `r` | 32 | a fresh X25519 public key of the answerer, the first ratchet key |
| `shared` | 32 | the secret of own devices if `so` and `sa` are both 1, or 32 zeros |
| `so`, `sa` | 1 each | 1 if the offerer, or the answerer, has `shared` |
| `line` | 4 | how many upgrades in a row the old session comes from, 0 for a classical one |

All numbers are big-endian. All randomness comes from the operating
system's generator.

**`shared`** exists only between devices of one account. It is
`HKDF-SHA-256(ikm = seed, salt = none, info = "olm-pq-upgrade v1 own devices" ‖ user ID, 32 bytes)`,
where `seed` is the seed of the account's self-signing key. A device has
it only if the seed came to it by the recovery key or the passphrase, or
if it made the seed itself. A seed that another device sent over Olm
doesn't count, unless the session it came through was an upgraded one.

## 2. Messages

Each is an encrypted to-device message. A JSON object with unpadded
base64 for bytes.

1. **Hello**: `versions`, a list. Once for each device and run of the
   program at most. A device that has no upgraded session with the other
   and knows a version of it answers with an offer. Any other is silent,
   and so is one whose user said to do without the upgrade for that
   device.
2. **Offer**: `version`, `number`, `ek`, `no`, `so`, `line`.
3. **Answer**: `number`, `ct`, `na`, `r`, `sa`, `tag`.
4. **Empty**: nothing but padding. It shows that a session works. The
   first one of the offerer in the new session is the **finish**, and
   any other message there serves as well.
5. **Keys kept**: `backs_up`, true or false. It goes through the
   upgraded session with the finish, and again when it changes, and says
   whether this device puts the room keys it gets into a key backup on a
   server. Until it came, the other counts as doing so.
6. **Can't read**: `ratchet_key`, the ratchet key of an encrypted
   message that no session could read.

Offer and answer are cut into pieces that make the encrypted message as
long as one that holds an `m.room_key` for the room's algorithm, and the
last is filled up. A piece names the offer's number, its place and how
many there are, 8 at most. A receiver keeps the pieces of the highest
number for each device, for 7 days.

The event type is not chosen yet. It has to be before the first one is
sent, and may not hold Kyubi's name
([D23](../architecture.md#decision-records)).

## 3. Keys

The transcript is these fields in this order, each with its length in
four bytes before it:

```text
"olm-pq-upgrade", version,
offerer's user ID, device ID, Curve25519 key, Ed25519 key,
answerer's user ID, device ID, Curve25519 key, Ed25519 key,
line, number, ek, no, so, ct, na, r, sa
```

```text
T   = SHA-256(transcript)
out = HKDF-SHA-256(ikm  = ss ‖ no ‖ na ‖ shared,
                   salt = none,
                   info = "olm-pq-upgrade v1 keys" ‖ T,
                   96 bytes)
root, chain, confirm = the three 32-byte parts of out
tag = HMAC-SHA-256(confirm, T)
```

Keys and names of the other device are those that its signed device keys
have, never ones from a message.

The answerer makes the session with
`from_root_key_material(root, chain, secret half of r)`, the offerer
with `from_root_key_material_inbound(root, chain, r)`. The identity,
base and one-time key that vodozemac wants for the session's ID are the
offerer's Curve25519 key and two values that are HKDF outputs of `T`
under labels of their own. They never leave the device as long as the
offerer speaks first.

## 4. What each side does

**The offerer** makes `dk`, writes the offer to the encrypted store and
then sends. It has one offer at a time for a device, and a new one
replaces the old. With an answer to that offer it computes the keys and
compares the tag in constant time. If it is right, it installs the
session and deletes `dk`, `no` and the offer in one write, and sends the
finish at once. From then on the device is *pinned*. If the tag is
wrong, it deletes the offer.

**The answerer** makes the session, writes it with the whole answer to
the store and then sends. The same offer again gets the same bytes
again. The answer goes through the session that the offer came through.
An offer with a lower number than the last one answered gets nothing:
the offerer has given it up. One with a higher number gets a new answer,
whose session replaces that of the last. It can, because an offerer that
had installed the earlier one sends its next offer in it. So the
answerer keeps one such session and never deletes it for its age. It
doesn't send in it before something was decrypted in it. That is the
finish, and with it the device is pinned.

**Insisting on `shared`.** A device that has it and talks to another
device of its account stops if the other says it has none. Going on
without needs the user's word, device by device, and the interface then
says that this pair is protected against recordings only. Otherwise
somebody who can break the curve says it in the other's name
([scenario 10](../models/post-quantum-sessions/README.md#what-the-scenarios-show)).

**Both offer at once.** The offer of the device whose Curve25519 key is
smaller, byte by byte, counts. The other side deletes its own and
answers. A device that waits for a finish may offer all the same.

**Trying again.** After an hour, a day and a week, with new values. A
week after the fourth offer it gives up, and offers again after a new
hello or when the user asks. To a device that never said hello or
offered it never offers.

**Repeating.** From 7 days or 100 Olm messages after the last upgrade,
together with the next message that goes out anyway. The old session is
then the upgraded one, and `line` is one more. The earlier session is
kept for reading until something was decrypted in the new one, and then
for 7 days.

**Which session counts.** For a pinned device, an offer or an answer
counts only if it came through the upgraded session in use. What comes
through another has no effect, since it can be an old message that a
homeserver held back.

**When the two don't use the same session.** Each of these replies goes
out at most once an hour for each device.

- A device that reads something in another session than the upgraded one
  in use sends an empty message in the one in use. So a lost finish is
  made up for.
- A device that gets a message no session of it can read, and has
  neither an upgraded session nor one that waits for a finish, says
  "can't read". To a device that never said hello or offered it says so
  three times at most.
- If it has one, it sends an empty message through the session it uses.
  After the third such message in a row, with nothing read in between,
  the next one counts as a loss: it says "can't read" if it is not
  pinned, and asks its own user if it is.
- A message that repeats one already read is none of these.

**Starting over.** A pinned device that is told "can't read" believes it
only if the ratchet key is that of the last message it sent in the
session in use, and nothing was read in that session since. It then
holds back keys for the device until the user says yes, or the setting
does. After the yes it offers through a classical session, and only what
comes through such a one counts. If anything arrives in the session in
use meanwhile, nothing is lost, the question goes away, and so does a
session made for an offer that came through a classical one. Where both
devices are pinned, to different sessions, both users are asked.

**Going on without.** The user can say that a device gets keys as before
any upgrade. That lasts until the user asks for another try: this device
neither offers nor answers meanwhile, and keeps the earlier session for
reading. The other device stays pinned, and its next repeat is what
joins the two again.

## 5. What a failure may do

It may delay messages. It may never send a key through another session
than the pinned one, and never be shown as protected. A wrong tag costs
one of the four offers.
