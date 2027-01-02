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
  checks that the model notices. The attempt number, the versions and
  what each says it has stay in by caution. No scenario needs them.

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
- The pin, losing state, repeating and the cutting into pieces. The pin
  and its rules are for the verified core.
- Ed25519 keys and cross-signing. A device that somebody else signed
  into the account is, for the model, an honest name.
- Timing, sizes and what a homeserver can guess from them.
- A store stolen while an offer waits for its answer. Whoever has that
  store has the ML-KEM key of that attempt, so that attempt protects
  nothing against them, and the next one does.
