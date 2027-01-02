# A formal model of the post-quantum upgrade

Models of the exchange in
[the protocol](../../plans/post-quantum-sessions-protocol.md), for
ProVerif 2.05. It was made on 2027-01-02, before any code. A result here
is a *proof in the symbolic model*. It is not *verified* as Kyubi uses
the word, which is kept for Verus.

Run it with the path of the program, which is no part of Kyubi's tools.
It is at [proverif.inria.fr](https://proverif.inria.fr/) and builds with
OCaml alone (`./build -nointeract`). No check in CI runs it. Run it
after every change to the protocol.

```sh
python docs/models/post-quantum-sessions/run.py <path of proverif>
```

## What the scenarios show

All results are as named, 2027-01-02. "Agree" means: on who the two are,
on everything they exchanged and on the key, and once for each run.

| Scenario | Result |
|---|---|
| 01 The exchange can run to its end | It can |
| 02 Nothing is broken, the attacker owns the network and other devices | Secret, and both agree |
| 03 Everything is recorded, and the curve breaks later | Secret |
| 04 Everything is recorded, and ML-KEM breaks later | Secret |
| 05 ML-KEM is worth nothing from the start | Secret, and both agree |
| 06 The curve is worth nothing from the start | **An attack**, as the plan says |
| 07 Both break later | **An attack**, as expected |
| 08 As 07, between devices that share a secret | Secret |
| 09 As 06, between devices that share a secret and insist on it | Secret, and both agree |
| 10 As 09, but they go on without it if the other has none | **An attack** |
| 11 Somebody holds the old session and the curve, and only listens | Secret: the repeat heals the session |

## What had to change because of it

- **The shared secret only helps a device that insists on it** (10). The
  first idea was that covering "I have it" in the transcript is enough.
  It isn't: the attacker in the middle makes two exchanges, and says in
  each that the other device has none.
- Names, the encapsulation key with the ciphertext, and the ratchet key
  have to be in the transcript. Without each of them the two can end an
  exchange while they disagree about it. `run.py` takes each out and
  checks that the model notices. The offer's number, the versions and
  what each says it has stay in by caution. The number is one that the
  attacker may choose. No scenario needs them.

## Two devices and a homeserver

`two_devices.py` is a model of another kind: the rules of
[component 240](../../verification.md#240-the-post-quantum-upgrade-of-a-session)
for two honest devices, and a homeserver that delays, reorders, drops
and damages what they send. It walks through every state they can reach
with two to four offers. It needs Python alone.

```sh
python docs/models/post-quantum-sessions/two_devices.py
```

All eight scenarios are as wanted, 2027-01-02. In none can the two get
stuck on different sessions. A question to the user comes only where a
device lost its session or several messages in a row were damaged, and
never while two devices upgrade or repeat the upgrade, whatever the
order of their messages.

The first version of the rules failed it. An answerer that gave its
session up after a while, or for an offer that came late, left the other
device on a session that nobody could read. In a repeat neither noticed.
So offers got rising numbers, and the answerer keeps the session of the
newest one until it is used.

## What the model leaves out

- The numbers and lengths: ML-KEM, HKDF, HMAC and the encryption are
  perfect boxes. Whether the real ones are is assumed.
- Olm's own counters. The model's old session lets messages be replayed,
  reordered and sent back, which is worse than the real one.
- What ML-KEM does for binding. The model lets whoever encapsulates
  choose the secret, which is worse too.
- In scenarios 03 and 06 to 11 the curve is a table of results without
  its algebra, since ProVerif doesn't finish with the equation. 01, 02,
  04 and 05 have the equation.
- The pin, losing state, repeating and the cutting into pieces. All but
  the last are in `two_devices.py` and for the verified core.
- Ed25519 keys and cross-signing. A device that somebody else signed
  into the account is, for the model, an honest name.
- Timing, sizes and what a homeserver can guess from them.
- A store stolen while an offer waits for its answer. Whoever has that
  store has the ML-KEM key of that attempt, so that attempt protects
  nothing against them, and the next one does.
