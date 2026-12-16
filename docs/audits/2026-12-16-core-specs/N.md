# Core audit, batch N: component 13, network decisions

Checkout: commit 62a688f1. Reading only: nothing was built, run or
changed. Every contract in scope is an equality with a spec function
plus restated clauses, so no body other than the intended one meets it;
the findings are about what the spec functions say and what the shell
feeds them.

## Coverage

Every public function of the files in scope was read with its spec
functions, down to the private helpers.

- `egress.rs`: `route`, `EgressPermit::facts`
- `egress/redirect.rs`: `redirect_hop`
- `egress/slots.rs`: `isolated_slot`
- `egress/ice.rs`: `ice_keeps`, `ice_kept`
- `egress/media.rs`: `preview_requested`, `media_loads`,
  `own_media_server`
- `egress/link.rs`: `link_action`
- `egress/open.rs`: `link_opens`, `link_action_for`
- `network.rs`: `policy_check`, `classify_environment`, `env_in_force`
- `network/restart.rs`:
  `SupervisorState::{started, phase, gates_open, port, kept_exits, restarts}`,
  `restart_step`, `lease_admission`, `helper_needed`

Not covered: none. Judged only as used, because another batch owns them:
`effective_autoload` and the SR-19 types (settings),
`MatrixUri::parse_link` (identifiers), `gate_open_delay` (timing).

Without a caller in the shell today (tests only, or none):
`isolated_slot`, `ice_keeps`, `ice_kept`, `preview_requested`,
`media_loads`, `own_media_server`, `env_in_force`, `helper_needed`. For
these the caller check was against the rule the documents give the
future caller.

## Findings

### N-1. WRONG: a plain-HTTP homeserver `http://name.onion.` is accepted, and C tor sends it to an exit

- Function: `policy_check`, `crates/kyubi-core/src/network.rs:777`,
  through `onion_host` (`network.rs:116`), which strips trailing dots.
  The same helper decides `redirect_hop`
  (`crates/kyubi-core/src/egress/redirect.rs:220`), EG-16 and EG-25.
- Design: "`http://` is accepted only when the host ends in `.onion`.
  Every other homeserver must use `https://`."
  (`docs/privacy-and-security.md`, Onion homeservers). The reason is in
  the same document (Restart): "For an `http://….onion` homeserver they
  could, because Tor normally provides that encryption."
- Input: policy `tor-external`, `socks5h://127.0.0.1:9050`, homeserver
  `http://<56 letters>.onion.`, no harness list.
  - The spec gives `homeserver_accepted` and `may_start`.
  - hyper-util's SOCKS connector passes on the URL's host as it stands,
    and `account.rs` strips nothing, so the dot reaches the SOCKS
    server.
  - C tor 0.4.9.15 (read from its source): `string_is_valid_dest` admits
    one trailing dot (`src/lib/net/address.c`,
    `string_is_valid_nonrfc_hostname`), and `parse_extended_hostname`
    (`src/core/or/connection_edge.c`) compares what follows the *last*
    dot with `onion`. That is the empty string here, so the name is a
    `NORMAL_HOSTNAME` and goes to an exit relay.
  - The exit learns the onion name. If it answers the connection itself,
    it receives the plain-HTTP password login.
  - Redirects: `https://hs.example` to `http://name.onion.` is followed
    (EG-16), and so is `http://name.onion` to `http://name.onion.`
    (EG-25 calls them one host). Both send a request in clear to an exit
    under `tor-external`.
  - Under `tor` it fails closed: arti-client 0.48.0's `Host::from_str`
    refuses a name with an empty last label (`hostname-validator`).
  - The design wants the plain-HTTP exception only where Tor encrypts.
    NP-2 (an onion host needs a Tor policy) is right to ignore the dot;
    the `http` exception is not. The two rules need different tests.
- `docs/verification.md` calls the choice "safe only if the name that
  reaches Tor is classified as an onion address". Under `tor-external`
  it is not.
- Wrong body: none. The proved body shows it.
- Confidence: high for the core and C tor's source; no live run.
- Known: Q310, and `TODO.md`, "Network decisions not yet made"
  (`http://name.onion.`), which reads the sources the same way and
  covers the redirect hops. Open, for the owner.

### N-2. WRONG (shell): `network.require_tor` never reaches `policy_check` or `route`

- Function: caller `decide` in `crates/kyubi-matrix/src/account.rs:374`,
  with `REQUIRE_TOR_DEFAULT = false` (`account.rs:61`), used for
  `policy_check` (line 394) and for `EgressSettings` (line 405).
- Design: "When it is `true`, an account whose policy is `direct` or
  `proxy` does not start, and onboarding offers only `tor` and
  `tor-external`." and "A policy value pins the result, so no settings
  file can turn it off" (`docs/privacy-and-security.md`, Network
  policies).
- Input: a `direct` account and `network.require_tor = true`, set by the
  user or derived on Tails or Whonix.
  - The core is asked with `false`. NP-4 and EG-7 do not refuse, and the
    account starts and contacts its homeserver directly.
  - The design wants the account not to start.
- The settings system exists: `crates/kyubi/src/main.rs` resolves
  `network.direct.ipv4_only` and `network.tor.detect_environment` and
  hands both to the manager, and `link_opener.rs:276` reads the resolved
  `network.require_tor` for links. So with the setting on, a link is
  "copy only" while the account's own traffic goes out directly. No
  other code enforces the setting (searched for `require_tor` in
  `crates/`).
- `DEFAULT_POLICY_DEFAULT` is constant in the same way. Its only use is
  `preselection`, which no shell code reads.
- Wrong body: none (shell).
- Confidence: high.
- Known: no. No item says that the setting does not reach the account's
  start; only the comment at the constants does.

### N-3. WRONG (shell): `link_opens` opens whatever joined room claims the alias

- Function: `link_opens`, `crates/kyubi-core/src/egress/open.rs:145`
  (LA-8), fed by `held` in `crates/kyubi-matrix/src/account/links.rs`,
  the `UriKind::RoomAlias` arm (lines 366 to 372).
- Rule: LA-8 opens the first joined room that "carries" the link's
  alias, without a question. The shell takes "carries" from the room's
  own `m.room.canonical_alias` state, `alias` and `alt_aliases`.
- Outside fact: "room aliases can and do drift to other room IDs over
  time. Clients SHOULD NOT treat the aliases as accurate. They SHOULD be
  checked before they are used or shared with another user." (Matrix
  client-server API v1.19, Room aliases). The check when the event is
  sent is a SHOULD for the sender's own server only.
- Input: the account has joined the attacker's room, whose
  `canonical_alias` event lists `#support:example.org`. That alias
  belongs to another room, which the account has not joined. The user
  opens `https://matrix.to/#/%23support:example.org`.
  - `held` is the attacker's room, joined; the answer is `Room`, with no
    question and no hint that the alias was never resolved.
  - Expected: the room the alias names, so `AskJoin`, or at least a
    check of the alias before it decides.
  - The harmless form: an alias moved to an upgraded room while both
    rooms are joined, and the old one comes first.
- `docs/verification.md` lists "that an alias found among the client's
  rooms still names that room" as not proved, and the shell does not
  check it. The reading "the first joined room wins where several are
  held" also hides a conflict the core could see: two rooms with one
  alias.
- Wrong body: none. The fact is wrong, not the body.
- Confidence: high on the behaviour; medium on the class, since kyubi's
  design says only that the link is "opened in the app".
- Known: no. `TODO.md` lists the LA-8 readings as a whole for the owner
  to confirm, without the alias check.

### N-4. WRONG: an isolated slot is reused for a host that the redirect rule and the helper's pin call another host

- Function: `isolated_slot`,
  `crates/kyubi-core/src/egress/slots.rs:130`, through
  `spec_slot_serves` (line 48), which compares with `same_host`.
- Design: the helper "pins the slot to the host named by its first
  `CONNECT` and refuses a `CONNECT` to any other host", and one-off
  destinations "use an **isolated slot** per (account, destination
  host)" (`docs/privacy-and-security.md`). The owner's answer to Q119
  (D78) refuses "a hop from `host` to `host.` on an isolated slot under
  `tor-external`". So the two spellings are two hosts.
- Input: policy `tor`, one account, one open view. The first request is
  to `example.org.`, the second to `example.org`.
  - First: `Open`. The helper pins the slot to the bytes `example.org.`
    (SX-9, `tor/kyubi-socks/src/creds.rs:96`, an exact comparison), and
    the connection then fails, since arti refuses the name.
  - Second: `Reuse` of that slot. The helper answers `Elsewhere`, and
    every request to `example.org` fails until the view closes, because
    an entry leaves the list only then. One link with a dot, which
    another user can send, shuts the host off. The design wants `Open`.
  - Under `tor-external` nothing pins: the two hosts share a circuit,
    which the answer to Q119 refuses for a redirect.
- Wrong body: none. The proved body shows it.
- Confidence: high on the values. No shell caller yet, so no user meets
  it today.
- Known: Q264 (3) and `TODO.md`'s list of readings ask whether the slot
  should count the dot. Neither says that the helper's pin then refuses
  the second host for as long as the slot lives.

### N-5. WRONG (shell): gates do not close when the helper's stdout reaches EOF, nor on an exit that leaves stdout open

- Function: `read_stdout`, `crates/kyubi-net/src/tor.rs:769`, which
  feeds `HelperEvent::Exited` to `restart_step`
  (`crates/kyubi-core/src/network/restart.rs:933`).
- Design: "The supervisor notices when stdout reaches EOF or the child
  exits. 1. It closes every Tor account's connect gate at once" and "The
  gate closes on EOF, which keeps the window to the time a pipe close
  takes to arrive." (`docs/privacy-and-security.md`, Restart). The
  core's event says the same: "The helper exited, or its stdout reached
  EOF."
- The shell reads lines to EOF and only then waits for the child. It
  sends `Exited` when both have happened, so the design's "or" is an
  "and":
  - EOF first, with a helper that does not exit: no event until the
    process ends. The gates stay open and nothing kills the helper,
    since the kill channel fires only from `stop`.
  - Exit first, with the write end of stdout held by another process: no
    EOF, so no event. The gates stay open on a port anyone may now bind,
    which is the race the paragraph is about. A pluggable transport
    might hold an inherited handle on Windows; that part is inferred,
    and tor-ptmgr 0.48.0 gives transports their own pipes and asks them
    to exit when stdin closes.
- `Exited` cannot tell "EOF, no exit yet" from "exited without a code",
  so a shell that fed EOF at once would lose the exit code that RS-3's
  `maybe_outdated` reads. The event type may need the two apart.
- Wrong body: none (shell).
- Confidence: high that the order is as described; low to medium on how
  often it matters. In an ordinary crash both happen together.
- Known: no.

### N-6. WRONG (shell): a hop refused by EG-25 alone fails with a text that names no rule

- Function: `HopRefused`, `crates/kyubi-net/src/redirect.rs`, its
  `From<HopAnswer>` and its `Display`, fed by `redirect_hop`.
- Design: "a refused hop fails the request with `kyubi_net::HopRefused`,
  whose text names the broken rule and no host."
  (`docs/privacy-and-security.md`, Redirects).
- Input: `http://name.onion/` redirecting to `http://example.org/` on an
  account's slot. The core answers `off_onion` and no other flag. The
  shell refuses the hop, which is right, but drops the flag, so the
  error has every field false and reads "redirect refused:".
- Wrong body: none (shell).
- Confidence: high.
- Known: `TODO.md`, "Redirect hops and media": "`kyubi-net`'s
  `HopRefused` naming the fifth rule".

### N-7. DOUBT: `helper_needed` starts the helper for a `tor` account that Tails or Whonix refuses

- Function: `helper_needed`,
  `crates/kyubi-core/src/network/restart.rs:1086` (RS-9).
- Design, against itself: the supervisor "starts the helper only when at
  least one account has policy `tor`", and "Both systems route
  everything through a system Tor and block direct connections. Running
  the embedded helper there would be Tor over Tor."
  (`docs/privacy-and-security.md`, Spawn, and Tails and Whonix).
- Input: a profile with one `tor` account, opened on Tails with
  detection on. `policy_check` refuses the account (`tor_over_tor`), and
  `helper_needed([Tor])` is `true`: the helper would start and bootstrap
  Tor over Tor for an account that may not start. The second sentence
  wants `false`. The environment is not an input.
- The same question holds for a `tor` account that is signed out or
  disabled: "the network policy of every account" does not say.
- Wrong body: none.
- Confidence: high on the answer; medium that the owner wants another.
  Nothing calls it yet.
- Known: Q120 asks in part, which accounts count for `helper_needed`
  (paused and disabled ones). It does not name Tails or Whonix.

### N-8. DOUBT: the link action never reads the host, which the design names as an input

- Function: `link_action`, `crates/kyubi-core/src/egress/link.rs:213`.
  `LinkFacts` has `scheme`, `matrix` and `unc_path` only.
- Design: "Which action a click gets (open in the app, confirm, copy
  only, refuse) is a `kyubi-core` function of the parsed scheme and host
  and the account's network policy (D15)."
  (`docs/privacy-and-security.md`, Links and permalinks;
  `docs/ui-and-keyboard.md` repeats it). Neither document then says what
  the host decides.
- Two inputs where the host would matter, both `Confirm` under `direct`:
  - `https://matrix.to/#/!room:example.org/not-an-event`. The Matrix
    parser refuses it, so it counts as an ordinary `https` link and the
    browser fetches matrix.to. The design says "kyubi never fetches it".
  - `http://name.onion/`. The system browser asks the local resolver for
    the onion name, then fails. Copying would be the useful answer.
- The confirmation shows the full URL first, so nothing leaves without a
  click.
- Wrong body: none.
- Confidence: high that the input is missing; low on what the owner
  wants.
- Known: no.

### N-9. DOUBT: a proxy endpoint in clear off the machine passes with no word from the core

- Function: `policy_check`, `crates/kyubi-core/src/network.rs:777`
  (NP-3).
- Design: "A `tor-external` endpoint, or a `proxy` endpoint with an
  `http` or `socks5h` URL, that is not a loopback address gets a warning
  (**proposed**)", with an exemption for an endpoint that Tails or
  Whonix detection filled in; of a host name, "the settings view says
  so" (`docs/privacy-and-security.md`, DNS).
- Input: `tor-external` with `socks5h://192.168.1.5:9050`. The answer
  has nothing that tells it from `socks5h://127.0.0.1:9050`. Whether an
  endpoint is loopback, clear and not exempt is a decision over plain
  data, which D15 puts in the core. Neither the core nor the shell takes
  it (searched for "loopback" in `kyubi-core`, `kyubi-net`,
  `kyubi-matrix`, `kyubi-ui` and `kyubi-settings`).
- Wrong body: none.
- Confidence: high that it is missing. The rule is only proposed, so
  this is a doubt and not a weakness.
- Known: no.

### N-10. DOUBT: a held isolated slot outlives a change of the account's network policy

- Function: `isolated_slot`,
  `crates/kyubi-core/src/egress/slots.rs:130`. `HeldSlot` holds an ID,
  an account and a host.
- Design: "Each isolated slot is its own reqwest client with its own
  random SOCKS credentials, registered with the helper by `add_client`
  with kind `per_destination` under `tor` and passed to the user's Tor
  under `tor-external`" (`docs/privacy-and-security.md`, Isolation
  between accounts over Tor). So a slot belongs to one endpoint.
- Input: a view holds a slot for `example.org` opened under `tor`; the
  account is changed to `tor-external`, and the view asks again with the
  new permit. The answer is `Reuse` of the slot whose client points at
  the helper. An entry leaves the list "when its registration failed and
  when the view that needed the slot closes (`remove_client`), and only
  then" (`docs/verification.md`, When the shell asks), so the rule for
  the list does not save it. The request goes over the wrong Tor, or
  fails once the helper has stopped.
- The permit's policy is at hand in the function, and no `ensures` says
  that a reused slot was opened under it.
- Wrong body: none.
- Confidence: medium to low. It depends on whether a policy change
  closes every view of the account. No caller yet.
- Known: no.

## Considered and dropped

Contract right, or the doubt is settled:

- Doc comments that D48 left behind, with no effect on an answer:
  `Denial::proxy_udp` (`egress.rs:327`) still says "and the destination
  is not a third party", and `PermitFacts::bypasses_proxy`
  (`egress.rs:365`) still says "set exactly for a `proxy` account's UDP
  request and". `route`'s `ensures` are right on both.
- `route` needs no user action for `OperatingSystem(Browser)`: the
  design asks one for third parties, and the link question covers the
  browser.
- EG-18 and reqwest: `Policy::limited` in reqwest 0.13.5 refuses when
  `previous.len() > max`, and `previous` holds the first URL. The core
  and its caller count the same way.
- A hop to a scheme other than `http` and `https` is followed by the
  core; reqwest refuses it after the policy (`src/redirect.rs`, line
  320).
- EG-22: `turns` without a transport is TLS over TCP and `turn` without
  one is UDP, as the code says. An empty answer leaves a call without a
  relay, which is the safe side.
- Onboarding: discovery's host is judged before the client's first
  request to it, and the throwaway slot goes before the account's client
  is built.
- `decide` asks for the revocation permit apart from the homeserver one,
  and a denial leads to the bundled roots.
- The supervisor: one monotonic clock, lines of an old instance filtered
  by number, lines before the exit, no `Exited` for an instance it
  stopped, commands in order.
- The helper sends `listening` before any `bootstrap` line, since the
  client is made only at `configure`, so `Ready` is not lost.
- `maybe_outdated` and exit code 1: `kyubi-tor` also exits with 1 when
  it cannot bind a loopback port or build its runtime. Five of those in
  ten minutes would be called "out of date". Too rare to report.
- `RebuildClients` is carried out as nothing: the design document says
  so under "Not built", and the client's gate stays shut.
- `facts()` in `link_opener.rs`: `//host` has no scheme and is refused;
  `\\host` is a UNC path.
- LA-11: the shell passes `Unknown` where the setting cannot be read,
  and asks again with the policy as it stands on confirmation.
- Link facts that contradict each other (`matrix` with `unc_path`): the
  shell derives both from one text, and no accepted Matrix link starts
  with two backslashes.

The design is silent; for the owner:

- Bootstrap falls back to not ready after `ready`: the gates stay open
  and requests wait in arti.
- "Restart Tor" while a backoff runs does nothing (`UserRestart` outside
  `GaveUp`).
- The backoff starts over at `ready`, not after a stable period.
- A `listening` line of another protocol version is logged and fed all
  the same.
- A permit names neither its account nor its host, so nothing in the
  core stops a permit of one account from being spent on another's
  client. The shell builds both in one function.
- With `network.tor.detect_environment` off on Tails, `tor` may start as
  Tor over Tor (written down as a reading for the owner).
- An onion host to another onion host over `http` is refused (Q264).
- Media: an item of no room waits for a click under `joined` (Q160, open
  in part); a failed read of the other-servers setting holds media back,
  and server names compare byte for byte (Q264).
- Several direct rooms with one user: the first joined one in the SDK's
  order opens.
- A chat with another local account is not told apart (Q239).
