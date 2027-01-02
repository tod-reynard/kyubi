# Research: fully verified cryptography and post-quantum messages (2027-01-02)

> Research record made on 2027-01-02. It is kept as frozen evidence and
> is not maintained: where it and the design docs disagree, the design
> docs decide. It proposes; it decides nothing.
>
> Written by a Claude model. Its maker, Anthropic, published the lattice
> papers discussed [below](#what-is-known-about-the-curve-and-lattices),
> so weigh that part against the independent statement cited there.

The owner asked three things: what it would take to say that all of
Kyubi's cryptography is formally verified, what it would take to have
post-quantum encrypted messages in some form, and whether to aim for
less than "100 %". Whether crates *other* than the cryptographic ones
are worth proving has
[its own record](2027-01-02-proofs-for-other-crates.md).

Labels: **[R]** read on 2027-01-02 in a primary source, in the locked
source or in this repository; **[S]** read only as an abstract, a search
result or a stored copy of a page; **[M]** measured here; **[I]**
inferred; **[E]** estimated, with the basis given. *Verified* means
proved by Verus, as the glossary has it. Anything else is "proved with"
its tool.

## Answer

**Don't aim for "100 % verified". Nobody can say it truthfully today,
and for Kyubi it would spend most of the effort where the faults have
not been.** No set of proved parts exists for what Kyubi needs on
Windows. Seven of its parts (Olm and Megolm, the SDK's handling of
devices and trust, Argon2id, BLAKE3, the TLS library, certificate
checks, Tor) have no proved implementation fit for production on any
system [R, S]. Even a complete set would leave timing, the compiler, the
processor and the correctness of the specifications to trust.

**Aim for this instead, in this order:**

1. **Say today what is and isn't proved.** One paragraph in the README
   and in verification.md ([wording](#what-kyubi-could-say)).
2. **Check every trust decision in the verified core**, before keys are
   handed out and before a message is shown as coming from a person. The
   ten advisories against matrix-sdk-crypto are about decisions, secrets
   in logs and a panic. None is about a cipher that computed a wrong
   answer [R].
3. **Build with the curve code that is proved.** One compiler flag. It
   costs 7 % on checking signatures and nothing elsewhere [M].
4. **Test the SDK's encryption against a hostile homeserver**: random
   orders of key answers, verification messages and secrets, after which
   nothing may count as trusted that the user didn't confirm. Comparing
   vodozemac with a second implementation would add little: its own
   tests in 0.12.0 compare it with libolm in eight source files, for
   messages both ways, Megolm, emoji verification, the backup's
   encryption and stored state [R].
5. **Close the [key backup](#the-key-backup-undoes-it)** for rooms whose
   owner wants it. One curve key protects every stored room key today.
   This helps whatever Matrix decides later, and post-quantum sessions
   are worth little without it.
6. **Then add post-quantum protection between Kyubi devices, as an
   experiment that is off by default**, mixed with what is there and
   never instead of it, and built to be dropped when Matrix has its own.
7. **Later, and only if 1 to 5 are done:** replace the symmetric
   ciphers, hashes and key derivation with proved Rust. This has become
   cheap enough to be realistic.
8. **Not at all:** porting a curve proof to Verus, or proving TLS or Tor
   ourselves.

Steps 1 to 4 are days of agent work and a few hours of the owner's. The
full goal is many months of agent work and weeks of the owner's reading,
and it ends with a claim an expert would still reject.

## What "100 %" can mean

A proof says that *this* code meets *this* statement, under assumptions.
Six different things are commonly called "verified cryptography":

| Level | What is shown | Best that exists | What it lets one say | What an expert would object |
|---|---|---|---|---|
| 1. Right answers | The source computes what the standard says | curve25519-dalek's `serial` code (Lean), HACL\* (F\*), SymCrypt's Rust (Lean) | "The curve arithmetic is proved correct with Lean" | The standard was typed in by hand. libcrux's ML-KEM specification had wrong lines [S] |
| 2. No leak by timing | Time and memory access don't depend on secrets | Assembly in s2n-bignum and mlkem-native (HOL Light) | "These routines are proved not to branch on secrets" | Only in a model of the processor, and only for those routines |
| 3. The compiled program | The machine code does what the source says | Assembly proofs; Google DeepMind's proof of Signal's library, 246,000 AArch64 instructions | "The program as built is proved" | True of that build alone. Nothing of the kind exists for x86-64 Windows |
| 4. The protocol | No attacker of a stated kind breaks Olm or Megolm | Albrecht, Dowling and Jones (by hand, 2023); ProVerif models (2024) | "The protocol has been analysed" | The first finds that Matrix needs authenticated group membership, which it lacks [S] |
| 5. The code follows the protocol | Sessions, devices, trust and key sharing are handled as designed | Nothing for Matrix. Signal: parts, with hax and F\* | "Kyubi sends keys only to devices its verified rules allow" | The rest of the SDK can still act around the rule |
| 6. What is below | Processor, random numbers, operating system, the prover itself | Nobody | Nothing | Always remains |

Two examples show why one level doesn't give the next:

- curve25519-dalek had a timing leak (RUSTSEC-2024-0344) because LLVM
  turned a mask into a branch. The answers stayed right. A proof of
  level 1 would have passed it [R].
- mlkem-native proves its assembly to level 2. Its C code is only proved
  not to misuse memory. Its own
  [SOUNDNESS.md](https://github.com/pq-code-package/mlkem-native/blob/main/SOUNDNESS.md)
  says "Formal verification is never absolute" and lists the gaps
  between specification, model and prover [R]. That page is the best
  pattern for how Kyubi should write about its own proofs.

## What Kyubi uses, and what is proved of it

Versions are those locked on 2027-01-02 [R]. "On Windows" means x86-64
Windows, the system that matters most here.

| Part | Used for | Code | Proved today | On Windows | Best proved replacement |
|---|---|---|---|---|---|
| X25519 | Olm sessions, emoji verification, key backup | curve25519-dalek 5.1.0, x25519-dalek 3.0.0 | The curve arithmetic, with Lean. Not the thin wrapper | **Yes, already in use**: [see below](#the-curve-most-of-the-proved-code-already-runs) | none needed |
| Ed25519 | Devices, cross-signing, Megolm senders | the same, ed25519-dalek 3.0.0 | The curve arithmetic for signing. Checking uses unproved AVX2 code by default. Not `Scalar::from_hash`, the wrapper or SHA-512 | Yes for signing. For checking, with the flag | libcrux-ed25519 (F\*, version 0.0.12) |
| AES-256-CBC, AES-256-CTR | Olm, Megolm; attachments, secret storage | aes 0.9.4, cbc 0.2.1, ctr 0.10.1 | AES-128 in an older version's portable form, with ACL2. Nothing for AES-256 or the AES instructions | No | none in Rust: libcrux offers only GCM and CCM |
| SHA-256, SHA-512, HMAC, HKDF, PBKDF2 | Everywhere | sha2 0.10.9 and 0.11.3, hmac, hkdf, pbkdf2 0.13.0 | No | No | libcrux (F\*), sha2-fv 0.1.0 (Lean, 70 downloads), verissl (Lean, three weeks old) |
| Olm and Megolm | Messages | vodozemac 0.12.0, 14,831 lines with tests | No. Audited in 2022 | No | none |
| Sessions, devices, trust, key sharing | Who gets a key and whom to believe | matrix-sdk-crypto 0.21.0, 74,145 lines with tests | No | No | none; a [check from outside](#from-outside) |
| XChaCha20-Poly1305 | Databases' values, Kyubi's sealed files | chacha20poly1305 0.11.0 | No | No | libcrux-chacha20poly1305 0.0.12 (F\*) |
| ChaCha20-Poly1305 in C | Database pages | SQLite3 Multiple Ciphers | No | No | none that fits |
| BLAKE3 | Keys and names of sealed files | blake3 1.8.9 | No | No | none found |
| Argon2id | The passphrase | argon2 0.6.0 | No | No | none found |
| TLS 1.3 and 1.2 | The homeserver | rustls 0.23.49, 49,676 lines | No | No | Bert13 (hax, F\*), whose README says "Do not use in production" |
| TLS's ciphers | The same | aws-lc-rs 1.19.0 | Parts, with SAW, HOL Light and Coq | **Mostly not**: [see below](#tls-the-proved-parts-are-not-in-the-windows-build) | graviola 0.4.6 for the curves and ML-KEM |
| Certificates | The same | The system's own check on Windows and macOS, rustls-webpki 0.103.17 on Linux and in `tor/` | No | No, it is Microsoft's | Verdict (Verus), no commits since 2025-11 |
| Tor | Accounts on Tor | arti 0.49.0; tor-proto alone is 51,593 lines | No. The ntor handshake is proved on paper only, with EasyCrypt | No | none |
| Random numbers | All keys | getrandom, the operating system | No | No | none possible |

Kyubi has no WireGuard of its own. VPN exits are SOCKS servers reached
through the provider's own program [R].

### The curve: most of the proved code already runs

curve25519-dalek 5.1.0 carries
[463 theorems](https://github.com/dalek-cryptography/curve25519-dalek/tree/curve25519-5.1.0/curve25519-dalek/lean)
about its `serial` code. A check refuses any theorem that uses more than
Lean's three axioms and a short list about `subtle`, `zeroize` and
`alloc`, so none is unfinished [R]. They hold of the Rust source, so
they hold on Windows as much as on Linux, given the compiler.

On x86-64 the library picks AVX2 code at run time, which has no proofs.
But it does so for few operations [R]:

| Operation | Code by default | With `curve25519_dalek_backend="serial"` |
|---|---|---|
| Key agreement (X25519) | serial, proved | the same, 35.0 µs |
| New key | serial, proved | the same, 12.5 to 12.9 µs |
| Signing | serial, proved | the same, 14.3 to 14.7 µs |
| Checking a signature | AVX2, not proved | proved, 33.2 µs instead of 31.1 µs |

Measured on a 2.3 GHz Xeon with Rust 1.100.0, the best of seven rounds
of 2,000 [M]. So the
[record of 2026-12-18](2026-12-18-verified-rust-crates.md), which says
that the proofs are "not of the code kyubi runs by default", is right
only for checking signatures.

The flag is worth it beyond the proof. The AVX-512 code of the same
library gave wrong results until 5.1.0 (RUSTSEC-2026-0620) [R]. To set
it, `scripts/release_build.py` and `.github/workflows/ci-macos.yml` need
it in the flags they already pass, and a test should ask the library
which code it runs.

What remains unproved around it: `legacy_compatibility`, `group`,
`digest`, `rand_core` and `serde`, some of which Kyubi's build turns on;
a few functions rewritten before translation; timing; the two wrapper
crates; and SHA-512.

There is also a Verus proof
([VeriLib certificate 5132](https://verilib.org/cert/5132), 2026-04-15).
It is of Signal's fork of *4.1.3*. All its functions pass, but some are
marked `external_body`, with conditions written by hand and believed,
and known mathematics is assumed [R]. Moving it to 5.1.0 would repeat
what the Lean proof already gives, so that Kyubi could use its own word
for it. That isn't worth a fork.

### TLS: the proved parts are not in the Windows build

AWS-LC is often called verified. What Kyubi gets depends on the system
[R, in aws-lc-sys 0.47.0]:

| | Linux, macOS | Windows |
|---|---|---|
| X25519 | s2n-bignum assembly, proved with HOL Light | C with field arithmetic from fiat-crypto (Coq). The steps around it aren't proved |
| P-256 | s2n-bignum for some operations | Assembly from OpenSSL, not proved |
| ML-KEM-768 | mlkem-native with proved assembly | mlkem-native's C: proved with CBMC not to misuse memory, **not** proved to give right answers |
| AES-GCM, SHA-2 | SAW proofs of some sizes, on named Intel processors, for a build with Clang 10 | The same routines in another assembler's form, outside those proofs |

The list of files for Windows (`builder/cc_builder/win_x86_64.rs`) names
no s2n-bignum file and no ML-KEM assembly. The one for Linux names 72
and 20.

This matters less than it looks. TLS protects what an observer on the
network sees and the access token. Messages are encrypted underneath it.

### What the verification of others has missed

- [ePrint 2026/192](https://eprint.iacr.org/2026/192) lists 13
  vulnerabilities in libcrux and hpke-rs, both advertised as verified: 9
  in code that wasn't covered and 4 in specifications or proofs [S: the
  abstract; the paper could not be fetched]. libcrux's maintainers
  answer that none was in verified code. Both can be true, and that is
  the point: readers took the label to cover everything. The three
  faults in ML-KEM's specification and proofs (a rounding constant, a
  missing inverse NTT, a false bound) are corrected in the repository
  now [R]. The code had been right all along, so the proofs cannot have
  tied it to that specification [I].
- libcrux's own table says that of 21 functions in ML-KEM's core
  (`ind_cpa`) none is proved correct, and that its programs are "*not*
  verified to be side-channel resistant" [R]. All its crates are below
  0.1. Replacing RustCrypto with libcrux now would exchange
  well-examined code for younger code with 21 advisories in 2026.
- [arXiv 2612.26424](https://arxiv.org/abs/2612.26424) is the strongest
  result so far: Signal's unmodified library, proved down to machine
  code by AI, with 4 million lines of Lean, 30,000 lines that people
  must review and about 20 person-weeks of theirs. It covers a test
  program on AArch64 Linux. It leaves out groups, several devices,
  timing and builds for phones [R].

## What it would take

Work is estimated in hours of agent sessions and hours of the owner's
reading. Basis [E]: components of this repository took 2 to 5 hours of
agent time each ([ledger](../verification-ledger.md)); SymCrypt's proofs
needed 14 lines of Lean for each line of Rust; verissl, AI-built, proved
more than ten primitives in three weeks, without AES and without TLS;
and a careful reader gets through about 150 lines of specification an
hour. Expect a factor of three either way, more for the last three rows.

| Goal | How | Agents | Owner | Result |
|---|---|---|---|---|
| A. Curve | The flag, and a test that it holds | 2 h | minutes | Level 1 for X25519 and Ed25519's arithmetic, on all systems |
| B. Trust decisions | Kyubi's own rules in the core, asked before keys go out and before a sender is shown | 20 to 60 h | 4 to 8 h | Level 5 for the decisions that went wrong before |
| C. Symmetric parts | Proved Rust for SHA-2, HMAC, HKDF, PBKDF2, AES-256, XChaCha20-Poly1305, BLAKE3 and Argon2id, behind RustCrypto's traits | 100 to 300 h | 15 to 30 h | Level 1 for all primitives of messages and files. Slower where the AES and SHA instructions are given up |
| D. Olm and Megolm | Specify both, prove vodozemac against it with Aeneas and Lean | 150 to 400 h, and again with each release | 20 to 40 h | Level 1 and part of 5. A fork, unless upstream takes it |
| E. Timing and compiler | Test the built program for branches on secrets. A proof on Windows needs a model of x86-64 and of the system first | tests: 20 to 40 h; proof: not estimable | tests: 1 h | Level 2, tested |
| F. TLS with certificates | Finish Bert13 and Verdict, or prove 60,000 lines of rustls and webpki | over 1,000 h | weeks | Level 1 to 5 for connections. Kyubi would also look unlike other clients on the wire (D23) |
| G. Tor | Specify and prove arti's channel, circuit and relay encryption | over 1,000 h | weeks | The same for Tor. No starting point exists |

"100 %" is A to G and still not level 6. Each release of matrix-sdk
(every two to three months), rustls and arti (monthly) would have to be
proved again or held back. Holding back security repairs to keep a label
would make Kyubi less safe.

### How best to do each

- **Replace** a part where a proved one exists that is at least as well
  used. Today that is only the curve, which Kyubi already has.
- **Keep the proof beside the code** (Aeneas and Lean) for C and D. The
  Rust stays ordinary, and a proof that lags behind doesn't stop a
  security update. Verus would need the code inside `verus!` and so a
  fork. hax with F\* works the same way, but the best results of 2026
  are in Lean.
- **Prove for upstream, not for Kyubi.** dalek took its proofs in.
  Offering vodozemac proofs is the only form of D that doesn't grow
  costlier each month.
- **Check from outside** where the code is too large. This is the best
  value, so it comes next.

### From outside

Matrix-sdk-crypto holds 74,000 lines. The question that matters is
small: given these signed keys and what the user confirmed, may this
device have this key, and may this message be shown as from this person?
That is plain data, and the core can answer it with a proof. The SDK
proposes and the core refuses. It doesn't make the SDK right. It makes a
class of its faults harmless, and it survives SDK updates. Its limits:
the signatures are checked by unproved code; the core sees only what the
glue gives it; and keys that leave by a path nobody routed through the
check are not caught.

## What is known about the curve and lattices

It is now often said that P-256 is broken.
**That rests on one unnamed source.** Bruce Schneier
[wrote](https://www.schneier.com/blog/archives/2026/12/nsa-urging-transition-to-post-quantum-cryptography.html)
in December 2026 that a reliable source had told him so, without
details, and that "broken" means something weaker to a cryptographer
than to others. He reads the official advice as implying the same. No
attack has been published. What else exists [R unless marked]:

- **2026-12-30:** NSA, CISA, NIST and two White House offices asked
  everyone to speed up leaving prime-field curves other than P-384 and
  P-521, and named P-256 and Ed25519
  ([statement](https://www.nist.gov/news-events/news/2026/12/usg-follow-joint-statement-post-quantum-cryptography)).
  X25519 falls under the wording but isn't named. No attack and no
  number of lost bits is given, and curves are not in the group called
  most vulnerable.
- **NIST** calls curves below 384 bits deprecated now and disallowed
  after 2027-12-31, and allows curves mixed with ML-KEM
  ([page](https://csrc.nist.gov/News/2026/accelerating-cryptographic-algorithm-transition)).
  AES-256, ChaCha20 and SHA-2 are not affected.
- **2026-12-05:** Anthropic and OpenAI said that each had found
  weaknesses in the underlying mathematics, and named no algorithm [S].
- **Lattices:** Anthropic's papers of 2026-11-30 give a quantum
  algorithm that is faster in theory. The
  [CIRG's statement](https://cirg.org/statements/1/) puts it at more
  than 2^1000 operations against the smallest ML-KEM, and advises the
  highest parameters, mixtures of different mathematics, and the ability
  to change.

What follows for Kyubi:

- **Mix, never replace.** A mixture is safe while either part holds.
  Nobody can say today which will.
- **Signatures are named too.** If Ed25519 can be forged, a homeserver
  can add devices, and post-quantum key agreement doesn't help. Against
  somebody who only *records* now, it does.
- **Curve proofs have a short life.** A proof shows that the arithmetic
  is right, not that the problem is hard. Accept the ones that are free
  and pay for no more.

## Post-quantum messages

### What Matrix has

Nothing that can be used. The
[proposal](https://github.com/matrix-org/matrix-spec/issues/2492) of
2026-12-04 is to use Signal's PQXDH, with new keys published beside the
old and signed by the device. It has no MSC, no parameter set, and
nothing about the ratchet. vodozemac's
[draft](https://github.com/matrix-org/vodozemac/pull/120) dates from
January 2024 [S, stored copies of late November and December].

Until December it was fair to expect years. On 2026-12-24 Element's
cryptography team wrote that it "has shifted focus to working on PQXDH
as a priority"
([matrix.org](https://matrix.org/blog/2026/12/24/metadata-private-matrix/))
[R]. A release of the library within 2027 is likely [I]. Use in most
rooms takes longer, since
**a room's key is only as safe as the weakest device it is sent to**.

### The key backup undoes it

A homeserver that stores an account's key backup holds all the room keys
in it, encrypted with X25519 to *one* public key that the same server
holds (`m.megolm_backup.v1.curve25519-aes-sha2`) [R, in
matrix-sdk-crypto's `backups/keys/backup.rs`]. Whoever breaks the curve
once opens all of it. No recording of traffic is needed. This is true of
every client that uses the backup, and Matrix lists it in
[matrix-spec#2491](https://github.com/matrix-org/matrix-spec/issues/2491).

So post-quantum sessions help only for keys that don't go into that
backup. The ways out: leave protected rooms' keys out of it and say what
that costs when all devices are lost; or keep them in a backup encrypted
with a symmetric key from secret storage, which already uses only
AES-256 and HMAC-SHA-256. The second is the better one and needs an MSC
for others to read it.

### The forms it could take

| Form | Protects | Costs and risks | Verdict |
|---|---|---|---|
| 1. Wait for Matrix | Everybody, in time | No work. Messages until then can be recorded | The basis whatever else is done |
| 2. Build #2492 now, in the fork | Nobody until others have it | Guesses an unwritten MSC and publishes unusual keys that mark the account as Kyubi's (D23) | No. Once there is an MSC, be early |
| 3. Upgrade a session from inside: two Kyubi devices find each other in an Olm session, exchange ML-KEM keys there, and start a new Olm session from both secrets | Later reading of recorded traffic between those devices. A whole room only if all its devices are Kyubi's | The server sees larger messages and a new session. Needs no fork of vodozemac, since 0.12.0 takes a session's first keys from outside (`low-level-api`), but a change to the vendored matrix-sdk-crypto, which holds the sessions [I] | **Best form for an experiment** |
| 4. A second layer inside Megolm, with its own secret for each room (as one other client has) | Content, even if Megolm or its backup fails | A second key system: joins, leaves, new devices, lost history. Others see that something is there. That client publishes its keys in the profile | Too much to maintain |
| 5. A shared secret, no new mathematics: own devices derive one from secret storage, two people exchange one while they scan a QR code | The same as 3, without trusting lattices | Only people who met. A leaked secret undoes it | Mix it into 3 where there is one |
| 6. Signal's PQXDH with its post-quantum ratchet, or MLS | The most, including recovery after a break-in | Replaces Olm. Signal's `spqr` is AGPL-3.0 and would be Kyubi's to keep up | No |

In form 3 an attacker who can forge Ed25519 *during* the exchange can
stand in the middle. ML-DSA-65 keys signed by the cross-signing identity
and pinned on first use would narrow that. It is a second step.

The cryptography is the smaller half of form 3. The plan for it
(`docs/plans/post-quantum-sessions.md`, written the same day and read
after this record's view was formed) found in the SDK's source that a
homeserver can deliver one broken message and make the SDK start a new
classical session beside the upgraded one, without breaking anything. So
the rule that keys leave only through the upgraded session has to be
part of it from the first day.

Form 3 keeps the curve, Olm's ratchet and everything proved about them.
Later ratchet steps of the same session use X25519 alone. Somebody who
breaks the curve still needs the chain of root keys, which starts from
the mixed secret, so recordings stay closed. But after a device's memory
is stolen, the session recovers only with the curve's strength. Repeat
the exchange from time to time, for example each week.

Sizes: ML-KEM-768 needs 1,184 bytes for a key and 1,088 for the answer,
ML-KEM-1024 1,568 for each [R]. That is once per pair of devices and
exchange. Take ML-KEM-1024: the advice after November is the highest
parameters, and the cost doesn't matter at this rate.

### With or without verified cryptography

**A mixture doesn't need a proved ML-KEM.** If both secrets and all
public values go through HKDF, a wrong ML-KEM can't make a session
weaker than it is today. It can lose messages, misuse memory or leak its
own secret [I].

| ML-KEM from | Proved | For Kyubi |
|---|---|---|
| aws-lc-rs 1.19.0 | On Windows: memory use only | **Take this.** Already locked and already trusted for TLS. 768 and 1024 |
| libcrux-ml-kem 0.0.13 | Partly, with F\* | What Signal uses. Pre-release |
| graviola 0.4.6 | The arithmetic of 768, also for Windows [I] | "very new, exercise due caution" |
| RustCrypto ml-kem 0.3.8 | No, and "never been independently audited" | No |
| SymCrypt | The whole KEM, with Lean | Not a Rust crate yet. The one to watch |

What should be verified is Kyubi's own part: the steps of the exchange.
Who may start it, when the old session may be dropped, that a failed
exchange never silently counts as protected, and that the interface says
"protected" only when every device of the room is. That is a state
machine over plain data and belongs in the core. The mixing itself
should have a ProVerif model, and the whole a look by a cryptographer
from outside before it is ever on by default. Estimate [E]: 30 to 80
agent hours, 6 to 10 of the owner's.

## What Kyubi could say

True today:

> Kyubi's own decisions are verified with Verus. Its cryptography is
> not: it comes from the Matrix SDK, vodozemac, RustCrypto, rustls and
> AWS-LC, which are widely used and partly audited. The curve arithmetic
> behind key agreement and signing is proved correct by its authors with
> Lean, in source form. For messages, nothing is proved about timing or
> about the compiled program.

After steps 2 and 3, in addition:

> Checking signatures uses the proved curve arithmetic too. Before Kyubi
> sends a room key to a device or shows a message as coming from a
> person, a verified rule checks that decision apart from the Matrix
> SDK. The signatures it relies on are checked by unproved code.

With the experiment on:

> This chat's keys are also protected by ML-KEM, so that somebody who
> records it now should not be able to read it with a quantum computer
> later. This has not been reviewed by outside experts.

Never: "100 % verified", "formally verified encryption", "quantum-proof"
or "unbreakable".

## The case against this recommendation

- **Faults nobody finds stay uncounted.** That no cipher has failed in
  these advisories may mean that nobody looked as hard. The AVX-512
  fault sat in dalek from 1.1.0 to 5.0.0. *Answer:* that is the argument
  for step 3, which is cheap, and for 7. vodozemac is compared with
  libolm by its own tests, on fixed examples. It isn't an argument for
  proving TLS.
- **Proofs get cheaper by the month.** verissl proved in three weeks
  what took research groups years. Waiting may be right, but so may
  starting. *Answer:* the prover's time is no longer what costs; reading
  specifications and keeping forks is. That hasn't become cheaper. Look
  again in six months.
- **The experiment may be thrown away** if Matrix is quick. *Answer:*
  yes. It comes sixth for that reason. If a draft MSC with test vectors
  appears before it starts, skip it and build that.
- **An unreviewed protocol can harm.** *Answer:* it can if it replaces
  something. Mixed in, off by default and never hiding a failure, the
  worst likely result is lost messages.
- **A weaker claim sells worse.** *Answer:* Kyubi's audience includes
  people who check. ePrint 2026/192 shows what they do with an
  exaggerated one.

I would change the order if an attack on the curve were published (5 and
6 before 2), or if a proved TLS or a maintained proof of vodozemac
appeared.

## Earlier statements, corrected

| Said before | Found |
|---|---|
| dalek's Lean proofs allow unfinished parts and cover a subset | True of an older, separate repository. In 5.1.0 none is unfinished; they cover the `serial` code except some features |
| Kyubi runs unproved curve code by default | Only for checking signatures |
| A Verus proof of the curve exists that Kyubi could use | It is of Signal's fork of 4.1.3, and believes some functions |
| aws-lc gives Kyubi proved TLS ciphers | Mostly not on Windows |
| P-256 is broken | One unnamed source says so. Nothing is published. Official advice is to leave it quickly |
| Signal's app is proved down to machine code | A test program on AArch64 Linux, without groups or timing |
| Post-quantum Matrix is years away | It has been its developers' priority since 2026-12-24 |

## Not settled

- vodozemac's issue 477, a request for comments on post-quantum
  protection around Olm, could not be fetched in repeated attempts.
  Whoever designs form 3 must read it first.
- No search finds everything. "None found" for Argon2id and BLAKE3 rests
  on two searches.
- graviola was not built on Windows. Nothing was measured on Windows.
- Signal's post-quantum ratchet was read about, not read.

## Compared with the plan for post-quantum sessions

The plan and this record were written apart. They agree on form 3, on
ML-KEM-1024 from aws-lc-rs, on a formal model before code, on the backup
first and on not publishing keys. What this record adds to it:

- **Mix in a secret that needs no lattice** where one exists (form 5).
  An account's own devices share secret storage, which is symmetric. A
  key derived from it and mixed into their sessions would hold even if
  ML-KEM fell together with the curve. It costs one more input to the
  key derivation. Its limit: secret storage reaches a new device by the
  recovery key, or by other devices over classical Olm, and only the
  first is safe.
- **The choice of ML-KEM isn't a question of proofs** as long as it is
  mixed. Timing matters more, and no candidate proves that for a whole
  ML-KEM on Windows.
- **Own devices gain most**, since there the user controls every
  recipient. For rooms with others, the honest expectation is that the
  word "protected" will seldom appear.

## Other sources

- AWS-LC's proofs and their limits:
  [aws-lc-verification](https://github.com/awslabs/aws-lc-verification)
  [R].
- SymCrypt: [arXiv 2609.15648](https://arxiv.org/abs/2609.15648) [R].
- Compilers that break constant time:
  [arXiv 2507.06112](https://arxiv.org/abs/2507.06112) [S].
- AES-128 in ACL2: [arXiv 2612.05755](https://arxiv.org/abs/2612.05755)
  [S].
- Matrix's protocol:
  [ePrint 2023/1300](https://eprint.iacr.org/2023/1300) and
  [arXiv 2408.12743](https://arxiv.org/abs/2408.12743) [S].
- Signal's ratchet: [blog](https://signal.org/blog/spqr/) [S],
  [repository](https://github.com/signalapp/SparsePostQuantumRatchet):
  proved free of panics, and its field arithmetic correct, with hax and
  F\* in every CI run [R].
- Bert13: [ePrint 2025/980](https://eprint.iacr.org/2025/980) [S].
- ntor: [ePrint 2026/884](https://eprint.iacr.org/2026/884) [S]. Tor's
  own post-quantum plans: its proposal 355, a survey [S].
- Advisories: [RustSec](https://rustsec.org/advisories/) [R]. None
  applies to a locked version on 2027-01-02, by `cargo deny` in both
  workspaces [M].
