# The post-quantum upgrade of a session, version 1

The exact exchange of [the plan](post-quantum-sessions.md#the-upgrade),
for an experiment ([D1420](../architecture.md#decision-records)).
Written 2027-01-02. Nothing is built. The
[formal model](../models/post-quantum-sessions/README.md) covers
sections 2 to 4.

It may change until the first release that has it. After that, a change
is a new version.

## 1. Values

| Name | Bytes | What it is |
|---|---|---|
| `attempt` | 16 | random, made by the offerer |
| `ek`, `dk` | 1,568 and the secret half | a fresh ML-KEM-1024 key pair of the offerer |
| `ct`, `ss` | 1,568 and 32 | what encapsulation to `ek` gives the answerer |
| `no`, `na` | 32 each | random, from the offerer and the answerer |
| `r` | 32 | a fresh X25519 public key of the answerer, the first ratchet key |
| `shared` | 32 | the secret of own devices, or 32 zeros |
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

Each is an encrypted to-device message in the old session, but for the
last. A JSON object with unpadded base64 for bytes.

1. **Hello**, either way: `versions`, a list. A device answers a hello
   with an offer if it knows a version of it, and is silent otherwise.
   One hello for each device and run of the program at most.
2. **Offer**: `version`, `attempt`, `ek`, `no`, `so`, `line`.
3. **Answer**: `attempt`, `ct`, `na`, `r`, `sa`, `tag`.
4. **Finish**: any first message of the offerer in the new session.

Offer and answer are cut into pieces that make the encrypted message as
long as one that holds an `m.room_key` for the room's algorithm, and the
last is filled up. A piece names the attempt, its place and how many
there are, 8 at most. A receiver keeps the pieces of one attempt for
each device, for 7 days.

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
line, attempt, ek, no, so, ct, na, r, sa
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

**The offerer** makes `dk`, writes the attempt to the encrypted store
and then sends. With an answer to that attempt it computes the keys and
compares the tag in constant time. If it is right, it installs the
session, pins the device and deletes `dk`, `no` and the attempt in one
write, and then sends the finish at once. If it is wrong, it deletes the
attempt and counts a failure.

**The answerer** makes the session, writes it with the whole answer to
the store and then sends. The same offer again gets the same bytes
again. It doesn't send in the new session before something was decrypted
in it. That is the finish, and with it the device is pinned.

**Insisting on `shared`.** A device that has it and talks to another
device of its account stops if the other says it has none. Going on
without needs the user's word, device by device, and the interface then
says that this pair is protected against recordings only. Otherwise
somebody who can break the curve says it in the other's name
([scenario 10](../models/post-quantum-sessions/README.md#what-the-scenarios-show)).

**Both offer at once.** The offer of the device whose Curve25519 key is
smaller, byte by byte, counts. The other side deletes its own.

**Trying again.** After an hour, a day and a week, with new values. Then
not before a new hello.

**Repeating.** From 7 days or 100 Olm messages after the last upgrade,
together with the next message that goes out anyway. The old session is
then the upgraded one, and `line` is one more. The earlier session is
kept for reading for 7 days and then deleted.

**Starting over.** A device that can't read the upgraded session says so
in a classical one. The other holds back keys for it until the user says
yes, or the setting does.

## 5. What a failure may do

It may delay messages. It may never send a key through another session
than the pinned one, and never be shown as protected. Five failures of
one device in a row end the attempts until the user asks again.
