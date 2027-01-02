# Research: where proofs of other people's crates would pay, beyond cryptography (2027-01-02)

> Research record made on 2027-01-02. It is kept as frozen evidence and
> is not maintained: where it and the design docs disagree, the design
> docs decide. It proposes; it decides nothing. Its companion is
> [the record on cryptography](2027-01-02-verified-and-post-quantum-crypto.md),
> which explains the labels: **[R]** read, **[M]** measured here,
> **[I]** inferred, **[E]** estimated.

## Answer

**Nowhere is it worth adding proofs inside a crate that Kyubi doesn't
own.** In each case something cheaper removes more of the risk. Proofs
pay in Kyubi's own code *around* three of them:

1. **matrix-sdk-crypto**: a verified rule that checks who gets a key and
   whom a message is from. By far the best place.
2. **matrix-sdk's view of a room** (joined, left, encrypted, who is in
   it): a verified rule for the few facts that Kyubi acts on.
3. **Text and links from strangers**: already done this way. The parser
   is ordinary, and the verified sanitizer decides what is shown.

For the rest, in order of value: more fuzzing of what runs *outside* the
locked-down process, schedules and random walks against the SDK, and
quick updates.

## How often each has failed

All 1,171 crate names in both lockfiles were looked up in the OSV data
of 2027-01-02 [M]. 120 have ever had an advisory.
**None applies to a locked version**, by `cargo deny` in both
workspaces. Kyubi's [bug ledger](../bug-ledger.md) has 1,025 entries, of
which about 40 place the fault in a dependency or in Kyubi's use of one.

| Crate | Advisories | What they were | Entries in Kyubi's ledger |
|---|---|---|---|
| matrix-sdk-crypto | 10, five of them since September 2026 | Trust given wrongly, a sender not checked, keys in a log, a panic | B91, B333, B336, B387, B729 |
| matrix-sdk, -base, -ui | 4 | History given to a stranger, a message sent unencrypted, SQL injection, tokens in a log | about 25: sending, sync, membership, threads |
| zstd-safe (only in `tor/`) | 12, all 2026-10 | Memory misuse through rarely used calls | none |
| quinn-proto | 12 | Denial of service | none. In the lockfile but **not compiled** |
| rustls | 7 | Messages accepted at the wrong step, a downgrade | none |
| rustls-webpki | 6 | Name limits, revocation, distrusted issuers | none |
| zip, heapless, smallvec | 9, 10, 6 | Paths, memory misuse | none |
| tokio, hyper, h2 | 7, 7, 4 | Denial of service, races | none |
| zbus, zvariant | 3, 1 | Denial of service by local programs | none |
| image and its decoders | few | Memory claims, panics | B688: a small WebP asks for 4 GB |
| toml_edit | none | | B17: a malformed file stops Kyubi |
| SQLite | 1 in the crate's list | Reading stale memory from crafted files | none in SQLite itself |
| gpui | none | | B69, B1671: layout and scrolling |

Two limits. Advisories count what was looked for: 2026 has many more
than any year before, because AI reviews code now [I]. And the ledger
counts what Kyubi's checks can see.

The pattern is still clear.
**What has hurt Kyubi is state and trust in the Matrix SDK**, not memory
errors in libraries.

## Ranked

Ranked by what a fault costs, times how often faults came, times how
much a proof would help over the alternative.

| | Target | A fault costs | How often | Suits a prover | Best measure |
|---|---|---|---|---|---|
| 1 | matrix-sdk-crypto: trust and key sharing | Messages read or forged | Often | The rule: very well. The crate: no (async, stores, 74,000 lines) | **Verified check from outside** |
| 2 | matrix-sdk: room and sync state | Lost messages, a wrong room shown, sync that stops | Most often | The facts Kyubi acts on: yes. The engine: no | Random walks and schedules against the fake homeserver; a verified rule for single facts |
| 3 | HTML, links and identifiers from strangers | A misleading link, a crash | Seldom | Kyubi's half is verified already | Fuzz the parsers; keep deciding in the core |
| 4 | rustls-webpki, rustls | The access token and metadata. Not messages | Sometimes | Partly. Verdict shows it can be done for certificates | Update at once |
| 5 | Parsers outside the locked-down process: serde_json, TOML and YAML, file tags | A crash that returns at each start | Seldom | Badly (generic code, tables) | Fuzz, and refuse or skip what fails |
| 6 | Picture, sound and video decoders | Code running in a process that holds nothing | Often, in C | Not at all | The sandbox that exists |
| 7 | SQLite and its encryption | All stored data | Very seldom | No (C, 270,000 lines) | Its own tests; sealed pages |
| 8 | Crates with `unsafe` code: smallvec, zstd-safe, tokio, bytes | Anything | Sometimes, mostly in calls nobody here makes | Small ones, with Kani or VeriFast | Update; upstream's Miri runs |
| 9 | The SOCKS path | An account's traffic on the wrong route | Never seen | Kyubi's server half is verified | The leak harness that exists |
| 10 | ruma: event authorisation and room state | Would be high | Not applicable | Well | **Nothing to prove**: see below |

### 1. Trust decisions in matrix-sdk-crypto

Four critical advisories of 2026-12-17 (RUSTSEC-2026-0699 to -0702) let
a homeserver become trusted. The same kind was found in 2024
(`is_verified` didn't look at the state of verification) and 2025 (the
sender could be forged) [R]. A proof inside the crate would mean
translating its stores and its async code, and doing it again every two
or three months.

The decision itself is small. The core gets the keys, who signed them
and what the user confirmed, and says whether a device may have a key.
This is what makes a fault of the SDK harmless without finding it. Its
price is a second opinion that can be wrong in the other direction: a
message isn't sent though it could be. That must be shown, not hidden.

The design is the work of another plan. What this record adds: include
the *sender* of received messages, not only the sharing of keys. Three
of the ten advisories were on that side.

### 2. State in matrix-sdk

B753 (sync stops for good after a declined invitation), B1410 (a ban
that the SDK can't read shows as a joined room), B729 (two locks taken
in opposite order) and B387 (an old answer overwrites a new block) have
one cause: answers that come in an unexpected order or form. Their
ledger entries name the checks that would have found them: a random walk
over memberships, and every schedule of the tasks that share a store.
Neither is a proof. Verus doesn't support `async`, and the fault is in
the order of awaits.

Building those two checks is the best use of time after target 1.

### 3 and 5. Parsers that run beside the keys

Received *media* is decoded in a process that holds no key. Received
*text* isn't: serde_json, html5ever, ruma's types, url and comrak run in
the main process. They are written mostly in safe Rust, so the usual
worst case is a panic or a full memory [I]. But a message that crashes
Kyubi crashes it again at the next start.

Fuzz targets exist for formatted text, links, settings and attachments.
Two gaps are worth filling [R, from the list in `fuzz/fuzz_targets`]: a
whole sync answer as the SDK reads it, and single events with odd
fields, which B1410 asks for. Estimate: 4 to 8 agent hours [E].

### 4. Certificates

On Windows and macOS the *system* checks certificates.
rustls-platform-verifier uses rustls-webpki only on Linux [R], and
`tor/` uses it for Tor's own connections. So a proof of webpki would do
nothing on the system that matters most. Verdict, a validator verified
with Verus, has had no commits since November 2025 and would replace the
system's own rules (revocation, company certificates), which people
expect to apply.

### 6. Decoders

Each received file is decoded in a process of its own without network,
files or keys ([rules](../privacy-and-security.md)). A proof of FFmpeg
or dav1d isn't possible, and one of a PNG decoder would protect a
process in which there is nothing to take. The value lies in the
boundary: the sizes and counts that come back. Checking those is Kyubi's
code, and the place for Kani and the core.

### 7. SQLite

It has the best tests of any C library and no proof. An attacker must
already write to the disk to use a crafted database, and Kyubi's pages
carry a tag that fails on a changed page. What is unproved and matters
is the page encryption in C, which belongs to the other record.

### 8. `unsafe` code

Faults here are real but sit in corners. All 12 of zstd-safe's concern
unusual calls, and smallvec's newest only a beta of 2.0. Proving crates
that change monthly doesn't pay. What does: fewer of them. quinn-proto,
with 12 advisories, is in the lockfile without being compiled, so it
costs attention and no safety.

### 9. SOCKS

`kyubi-socks`, the server half in the Tor helper, is verified. The
client half is a small part of a library under reqwest, whose worst
fault would be to go around the proxy. The leak harness watches for
exactly that, and it tests the whole program. A proof of the client
would not.

### 10. ruma and room state

Checking who may do what in a room, and settling conflicts, is a
server's job. `ruma-state-res` isn't in Kyubi's lockfile [M]. Kyubi
believes its homeserver about who is in a room. That is a limit of
Matrix, found by the
[analysis of its protocol](https://eprint.iacr.org/2023/1300), and not a
fault of ruma. A proof of ruma wouldn't help. Target 1 would: a member
added by the server has no device that the user trusts.

## When to look again

- matrix-sdk-crypto gets a synchronous core without I/O. Then a proof
  inside it, offered to upstream, becomes realistic.
- The Rust project's own effort to prove the standard library covers
  crates that Kyubi uses.
- A received message crashes Kyubi through a parser. Then text belongs
  in the locked-down process as well.
