# Research: Matrix post-quantum transition pace (2026-12-04)

> Research record made on 2026-12-04 (~15:30 UTC). It is kept as frozen
> evidence and is not maintained: where it and the design docs disagree,
> the design docs decide.

## Question

Following the December 2, 2026 NSA advisory urging immediate transition
to post-quantum cryptography
([NSA press release 4662430](https://www.nsa.gov/Press-Room/Press-Releases-Statements/Press-Release-View/Article/4662430/nsa-advises-immediate-transition-to-post-quantum-cryptography-to-protect-nation/))
and Cloudflare's December 2026 acceleration
(`https://x.com/eastdakota/status/2128329678633287903`), are there signs
that Matrix is speeding up its move to post-quantum cryptography?

## Summary answer

On the **specification** side, movement started on 2026-12-04, directly
prompted by the December 2 NSA advisory: a new master tracking issue
(`matrix-spec#2491`) replaced `#975`, and the first concrete PQ proposal
(`MSC4597`, hybrid server signing keys) was opened hours later. On the
**E2EE implementation, funding and timeline** side, nothing has visibly
accelerated yet: harvest-now-decrypt-later confidentiality in Olm/Megolm
and key backup remains stalled.

## Scope and method

Checked on **2026-12-04 (~15:30 UTC)** against public GitHub
repositories (`matrix-org/matrix-spec`,
`matrix-org/matrix-spec-proposals`, `matrix-org/vodozemac`,
`matrix-org/matrix-rust-sdk`, `element-hq/synapse`), the IETF
Datatracker, the [Matrix.org blog](https://matrix.org/blog/), the
[Element blog](https://element.io/blog) and their public Mastodon
accounts.

In keeping with the repository glossary, **checked** means a primary
source or report was read; **verified** keeps its glossary meaning
(proved by Verus). Kyubi-specific implications are labelled
**inferred**.

**Retrieval limits:**

- Discussions inside Matrix rooms (`#e2ee:matrix.org`,
  `#matrix-spec:matrix.org`) and private negotiations with Element's
  public-sector customers (such as DINUM/Tchap or BWI/BwMessenger) — the
  likeliest source of new funding to unstick `vodozemac#120` — are not
  publicly indexed.
- X blocked direct fetching of Matthew Prince's post, so the text of
  status `2128329678633287903` was checked via December 3, 2026
  reporting and Hacker News archives quoting it.

## What moved on 2026-12-04

- **New PQ master tracker and explicit NSA response
  ([matrix-org/matrix-spec#2491](https://github.com/matrix-org/matrix-spec/issues/2491),
  checked):** Opened at 11:43 UTC on 2026-12-04 by Richard van der Hoff
  (`richvdh`, Spec Core Team / Element Crypto lead) as
  *"Post-quantum cryptography in Matrix"*, closing the old locked `#975`
  in its favor.
  - Inventories every asymmetric primitive Matrix uses: Olm 3DH
    (`X25519`), server-side key backup (`X25519`), QR code login
    (`X25519`), federation TLS, all `Ed25519` signing paths (server
    keys, PDUs, federation requests, notaries, 3PID invites, device and
    cross-signing, Megolm auth), SAS verification, and the Olm root key
    ratchet.
  - Commenting directly on the NSA advisory, `richvdh` wrote that while
    *"we do not see a need for panic, ... certainly this is a reminder,
    if any were needed, of the urgency of moving Matrix to
    quantum-resistant protocols."*
  - Core developers (`tulir`, `turt2live`) joined within hours; `tulir`
    floated reviving symmetric key backup to get off `X25519` backups
    without waiting for asymmetric PQ backup schemes.
- **First concrete PQ spec proposal
  ([MSC4597](https://github.com/matrix-org/matrix-spec-proposals/pull/4597),
  checked):** Opened at 14:27 UTC on 2026-12-04 by Kegan Dougal
  (`kegsay`) as *Post-Quantum Hybrid Server Signing Keys*, and triaged
  immediately by `turt2live`.
  - Specifies adding pure `mldsa65` (ML-DSA-65) alongside `ed25519` as a
    non-composite hybrid signature scheme for server key discovery,
    notary responses, `X-Matrix` federation request headers, and PDU
    signatures in a new room version (`org.matrix.msc4597.12` while
    unstable).
  - Cites the November 30, 2026 CIRG assessment of Anthropic's lattice
    papers and the December 1, 2026 NCSC statement, and explicitly notes
    that PQ server keys add no real protection until federation TLS
    certificates are also PQ.
- **Recent transport-layer groundwork (pre-advisory, checked):** Synapse
  1.165.0
  ([element-hq/synapse#20374](https://github.com/element-hq/synapse/pull/20374),
  merged 2026-11-03) stopped pinning Synapse's built-in TLS listeners to
  `P-256`, letting OpenSSL negotiate hybrid `X25519MLKEM768` where
  supported. That covers client-server and federation transport when
  Synapse terminates TLS directly, but does not protect E2EE against a
  compromised homeserver or harvested room ciphertext.

## What has not moved yet

- **E2EE confidentiality (harvest-now-decrypt-later) remains stalled
  (checked):** `MSC4597` covers server signing (authentication), not
  Olm/Megolm encryption. There is still no MSC for Olm PQXDH or PQ key
  backup. The draft PQXDH pull request in `vodozemac`
  ([matrix-org/vodozemac#120](https://github.com/matrix-org/vodozemac/pull/120),
  opened January 2024) has no new commits or comments since 2026-06-04,
  when maintainer `poljar` stated it remained *"on hold"* and
  *"basically waiting on funding"* (including budget for an independent
  audit). No PQ pull requests or commits appeared in `vodozemac`,
  `matrix-rust-sdk` or `synapse` between December 2 and December 4
  (~15:30 UTC).
- **No official statement, deadline or funding announcement (checked):**
  Unlike Cloudflare (which moved its full-PQ deadline up from 2029 to
  2027) or Mozilla (which published an acceleration plan on 2026-12-03),
  neither the [Matrix.org blog](https://matrix.org/blog/), the
  [Element blog](https://element.io/blog) nor their Mastodon
  accounts published a schedule or engineering reprioritization as
  of 2026-12-04 afternoon UTC. In `#975`, Element and Foundation
  members previously stated that PQ E2EE sat behind
  customer-funded work because promised funding had not
  materialized.
- **MLS is not a near-term escape hatch (checked):** Matrix's MLS
  proposals
  ([MSC4244](https://github.com/matrix-org/matrix-spec-proposals/pull/4244),
  [MSC4256](https://github.com/matrix-org/matrix-spec-proposals/pull/4256))
  remain unmerged drafts, and the IETF's post-quantum MLS cipher suites
  ([draft-ietf-mls-pq-ciphersuites-08](https://datatracker.ietf.org/doc/html/draft-ietf-mls-pq-ciphersuites))
  remain an Internet-Draft.

## Relevance to kyubi (inferred)

- **Updates [privacy-mscs.md](privacy-mscs.md):** That 2026-11-28 record
  cited `#975`, which is now closed in favor of `#2491`. `MSC4597` is
  server/federation-only and creates no client wire work beyond future
  room-version compatibility.
- **No change to kyubi's E2EE stack today:** Kyubi's E2EE primitives
  live in `vodozemac` (`0.11.2`) through `matrix-sdk-crypto` (`0.20.0`),
  so kyubi cannot ship PQ E2EE independently without breaking
  interoperability and D23 ("nothing on the wire names kyubi"). The
  signal to watch is activity on `vodozemac#120`, a new symmetric or PQ
  key-backup MSC from `#2491`, and `matrix-sdk` adopting them.
- **Transport TLS remains governed by D23 and Q105:**
  [Q105](../open-questions.md#for-the-user) decided that kyubi keeps
  exactly `matrix-sdk`'s default rustls feature set (without
  `prefer-post-quantum` in the root workspace) to avoid creating a
  unique ClientHello fingerprint
  ([D23](../architecture.md#decision-records)). If `matrix-sdk` enables
  hybrid PQ TLS (`X25519MLKEM768` / `prefer-post-quantum`) by default in
  a future release, kyubi will inherit it automatically on that SDK bump
  without diverging from the SDK population.
