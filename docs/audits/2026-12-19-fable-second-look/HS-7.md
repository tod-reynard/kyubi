# Fable's second look: component 7, kyubi-socks

Worktree a worktree, branch `t3/verified-core-spec-audit-fixes`, tip
`602e9dd87`. Read only: nothing was compiled, run or changed, so every
claim rests on reading.

## Result

No WRONG finding. The frozen spec says what verification.md §7 and
privacy-and-security.md say, on every input I evaluated, and I found no
path in it that lets a stream out without a registered pair, onto
another slot, or past a pin. One WEAK finding (the accepted side of the
subset is stated once) and four NOTEs. None is a leak.

## What was there before

- The spec has not changed since it was proved: `tor/kyubi-socks/` has
  one commit after the M0 skeleton, `6ddc05867` (2026-12-01). The bridge
  (`tor/kyubi-tor/src/bridge.rs`) is as `0404d73b3` (2026-12-02) left
  it.
- The 2026-12-16 audit (Opus 5.5, batch
  `docs/audits/2026-12-16-core-specs/D.md`) has one finding for this
  component, D-12 (the table's reply codes), which is in `TODO.md`
  ("Storage and removal, the shell's part"). No Q-number concerns this
  component. I do not repeat D-12, and it is not worse than recorded.
- The ledger holds no Fable audit of this component since 2026-12-16.
  Its only entry for the component is the proof of 2026-12-01, where one
  Fable session wrote and proved the spec. So this covers the whole
  component.

## Coverage

- Design: verification.md §7; architecture.md D5, D6 and the crate map;
  privacy-and-security.md "The kyubi-tor helper", "The SOCKS5 subset",
  "Isolation between accounts over Tor", "The egress decision", the
  threat model's "Other local OS users", "Secrets in memory";
  research/tor-privacy.md §2.2.
- Spec: all of `tor/kyubi-socks/src/` (`host.rs`, `creds.rs`,
  `handshake.rs`, `fmt.rs`, `lib.rs`, the empty `trusted.rs`): every
  spec function, the three type invariants, every public `ensures` and
  every public lemma statement. `spec_feed` was traced on a domain, an
  IPv4 and an IPv6 request, each rejection, a pinned slot, and a pair
  removed between the status and the request.
- Callers: `tor/kyubi-tor/src/bridge.rs`, `tor.rs`, `main.rs`,
  `protocol.rs`; `add_line`, `held_lines` in
  `crates/kyubi-net/src/tor.rs`.
- Outside facts: the message layouts, lengths (257, 513, 262), method
  values, command and address type values, reply codes `X'00'` to
  `X'08'`, and the close after a failure, against RFC 1928 and RFC 1929
  as fetched from rfc-editor.org on 2026-12-19. They agree.
- The ledger entry of 2026-12-01 was read after the findings were
  formed.

## Findings

### HS7-1. WEAK: the accepted side of the subset is stated once

- Clause: `spec_feed`, `tor/kyubi-socks/src/handshake.rs:314` (closed);
  `lemma_sx6_greeting_and_authentication_rejections`, `:1764`;
  `lemma_sx6_request_rejections`, `:1736`; `feed`'s `ensures`, `:1234`.
- Design: "The subset accepted: SOCKS version 5, method `X'02'`
  username/password only, command `CONNECT` only, address types IPv4,
  domain name and IPv6" (verification.md §7), and the "Accepted" column
  of the SOCKS5 table (privacy-and-security.md).
- What is stated twice: `Methods` (reply `05 02` exactly when `X'02'` is
  offered), `Password` (status `00` exactly when registered), the
  request header (a complete case split) and the end of a request
  (`Connect` exactly when registered and not pinned elsewhere).
- What is stated once, by `spec_feed`'s own text: that an acceptable
  greeting header, subnegotiation header, `PLEN` octet and domain length
  octet go on (the lemma at `:1764` gives only "bad implies close"), and
  anything at all about the `Username` and `Domain` arms (`:345`,
  `:392`). No lemma says that the bytes of a whole handshake of the
  subset, for a registered pair, end in `Connect`.
- Input: `05 01 02`, `01 20`, then a 32-byte username. A `spec_feed`
  whose `Username` arm closes with `01 01` when the first byte is `'0'`,
  with a `feed` body to match, meets every `ensures` of `feed` and every
  public lemma: the close keeps `spec_inv`, consumes exactly the slice,
  ends the handshake, and no lemma mentions that arm. The same holds for
  a greeting arm that also closes when `NMETHODS > 1`, or a
  `DomainLength` arm that closes above 63.
- Effect: such a spec fails closed. A Tor account could not connect;
  nothing leaves. The real `spec_feed` accepts correctly. The only
  second statement of acceptance is a test: the four recorded reqwest
  handshakes in `tor/kyubi-tor/tests/socks_properties.rs:135` (tested,
  not verified).
- Confidence: high that the lemmas leave it open; it rests on reading
  the statements, no wrong body was run.
- Known: no.

### HS7-2. NOTE, shell: the opener refuses a name the core granted and pinned

- Clause: `target_host`, `tor/kyubi-tor/src/tor.rs:195`; the core's
  claim at `tor/kyubi-socks/src/host.rs:8`, "The shell turns a [`Host`]
  into the address it hands to the slot's client; that conversion
  decides nothing", repeated in the ledger entry ("conversion that
  decide nothing, so they fall under no class").
- Design: "If a shell function could decide over plain data after input
  conversion, put it in `kyubi-core`" (AGENTS.md, D15); "a comment at
  the code names its class by ID" (verification.md, Exception classes).
- Input: an authenticated request for the domain bytes `FF FE`. `feed`
  returns `Connect`, and on a per-destination slot pins the slot to
  those bytes. `target_host` then answers `ConnectOutcome::Failed`: a
  refusal decided over plain bytes, in the shell, with no class named.
  The slot stays pinned to a host nothing can reach until it is removed.
- Effect: fails closed, and only the holder of the credentials can do
  it. The design is silent on whether a name that cannot be a host name
  is the core's to refuse.
- Confidence: high on the code; low that it matters.
- Known: no. The audit of 2026-12-16 dropped the neighbouring case (the
  pin is set even when the stream then fails).

### HS7-3. NOTE: verification.md's "Not proved" list is shorter than what the proof leaves open

- Clause: verification.md §7, "Not proved" (lines 7078-7082).
- Missing from it, and named in the ledger entry's "Left unverified":
  that one map is passed to every `feed` and the feeds are serialized
  (SX-9 across connections rests on it); that the token is used once and
  for its own slot, host and port; the `Host` to text conversion and
  arti's own reading of that text (name, IP literal or onion), where
  SX-7 stops; the read deadline and the per-slot cap; wiping.
- Missing from both: the table from slot ID to isolated client,
  `tor::Slots` (`tor/kyubi-tor/src/tor.rs:116`), kept beside the
  credential map by hand in `State::add_client` and the `RemoveClient`
  arm (`tor/kyubi-tor/src/main.rs:322`, `:341`). SX-3 ends at a slot ID;
  "that account's isolated arti client" (verification.md §7, Purpose) is
  this table. I found no fault in it: both edits run on the one task
  that reads stdin, and `insert` refuses a slot ID before `Slots::add`
  can replace a client.
- Confidence: high.
- Known: partly (the ledger entry).

### HS7-4. NOTE: status words that no longer hold

- `tor/kyubi-socks/src/creds.rs:8`, `handshake.rs:9`, and the doc
  comments at `handshake.rs:1230`, `:1332`, `:1926` to `:2006`,
  `creds.rs:594`, `:666` call SX-9 to SX-11 "proposed" and "not yet in
  verification.md". verification.md §7 has listed them as proved since
  2026-12-01.
- privacy-and-security.md, "The SOCKS5 subset": "The destination pin
  adds a fourth property, proposed here and not yet in verification.md",
  and the section is marked **Proposed** although the helper is built on
  it. AGENTS.md: "*Proposed* = recommendation not yet depended on."
- Confidence: high. A wording matter; the comments are inside the frozen
  files.
- Known: no.

### HS7-5. NOTE: `Debug` writes a slot's ID and a token's port

- Clause: `tor/kyubi-socks/src/fmt.rs:58` (`Slot`), `:116`
  (`Authorized`), `:127` (`Step::Connect`).
- Design: the helper's `error` text "names no host, credential or slot"
  (privacy-and-security.md, Messages); `main.rs:13`, "stderr carries log
  lines that name no host, credential or slot".
- `{:?}` of a `Slot`, an `Authorized` or a `Step::Connect` prints the
  slot's ID, and for the token the port and a domain's length. No line
  of `kyubi-tor` formats one today (`main.rs` logs `?served` and `?kind`
  only), so nothing is broken; one `?grant` in a log line would be.
- Confidence: high on the code; low that it matters.
- Known: no.

## Considered and dropped

- Cross-account grant: `feed` pins `authorized@.slot` to the map's value
  for the pair read, and the pair to the bytes of the authentication
  message (`spec_auth_bytes`,
  `lemma_sx3_auth_bytes_carry_the_credentials`). No wrong body passes.
- A pair removed and registered again to another slot between the status
  and the request connects on the new slot: the peer proved it knows the
  pair now registered. Not a leak.
- A token names its slot by ID alone, so one that outlived `remove` and
  an `insert` of the same ID would open on the new registration's
  client. The supervisor draws a fresh random ID per slot
  (`crates/kyubi-net/src/tor.rs:252`); verification.md lists the
  randomness of credentials as not proved, not that of slot IDs. Design
  silent on reuse.
- A stream opened just after `remove_client`: the bridge sees the close
  signal after the open and drops the stream without relaying.
- Between `map.insert` and `Slots::add` a connection gets `Connect` and
  the opener answers `Failed`: fails closed.
- Unknown username against wrong password: one lookup of the pair, one
  reply `01 01`. No oracle in the spec. Timing is listed as not proved.
- The pin compares bytes, without the port, and is lost with a helper
  restart: the first two are SX-9's text; after a restart every circuit
  is new, so the pin's purpose holds. Design silent on the restart
  (dropped in 2026-12-16 too).
- The redirect rule folds case and trailing dots and the pin does not:
  recorded in the ledger (redirect hops, 2026-12-01); the pin is the
  stricter one.
- Per-destination slots have no sender: `kyubi-net` sends `account` and
  `throwaway` only, and its route for an isolated slot is not wired. The
  design says no first-release feature needs one.
- A wrong version in the greeting is answered `05 FF`, where
  "Unauthenticated connections are closed without detail" could be read
  as no reply: the table's Greeting row asks for `X'FF'`.
- "Each phase has a read deadline of 10 s": the bridge gives each of up
  to ten reads its own 10 s. Design silent on what a phase is.
- No cap on connections that have not authenticated: design silent;
  local denial of service is outside the threat model's defended list.
- Port 0, loopback and private addresses, and an IP literal sent as a
  domain name are granted: design silent; arti judges the address.
- IPv4 and IPv6 literals are accepted although they can mean a client
  resolved locally: the table accepts all three address types.
- `tor::outcome` chooses which arti errors are "host unreachable" in the
  shell: privacy-and-security.md records that placement.
- The per-slot cap is a count against 256 in a tokio semaphore, filed
  under EX-4 in `bridge.rs`: design silent on whether the core should
  hold it.
- `Opener::open` may return `Err(ConnectOutcome::Connected)`, which the
  bridge would answer with a success reply: no opener does.
- The reason `new` and `insert` give when several conditions fail, and
  credentials dropped without wiping: dropped in 2026-12-16; nothing to
  add.
- D-12: recorded; not worse.

Files with no finding: `host.rs` (beyond the sentence quoted in HS7-2),
`creds.rs` and `handshake.rs` (beyond HS7-1 and the comments of HS7-4),
`lib.rs`, `trusted.rs`, `bridge.rs`, `protocol.rs`.
