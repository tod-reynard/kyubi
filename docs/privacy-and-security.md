# Privacy and security

This document designs requirement **R5**: "Privacy and security first:
no PII in device display names, built-in optional Tor routing, and the
rest" ([architecture.md](architecture.md#requirements)). It states what
kyubi protects, from whom, and how. It covers network routing (including
the `kyubi-tor` helper), the Matrix features that leak information and
kyubi's defaults for them, every path by which data leaves the machine
(D16), fingerprinting, personal data carried inside sent content,
isolation between local accounts, and protection of data at rest.

Status: **built in part**, checked 2026-12-18. The verified network
decisions, the one `reqwest::Client` constructor, the `kyubi-tor`
helper, the leak harness, the wire-identity golden tests and the egress
inventory's check against the code exist since milestone M4 (2026-12-02,
[milestones.md](milestones.md#m4-network-privacy)); the
[egress inventory](#rows-with-a-code-path) says which of its rows have
code, and what is left is in [TODO.md](../TODO.md). Each design element
is marked **decided** (backed by a decision record in
[architecture.md](architecture.md#decision-records)), **proposed** (the
recommendation, open to revision before code depends on it), or **open**
(a question in [open-questions.md](open-questions.md)). Facts come from
the research records [research/tor-privacy.md](research/tor-privacy.md),
[research/matrix-sdk.md](research/matrix-sdk.md) and
[research/gpui.md](research/gpui.md) unless another source is linked.
The egress inventory, the review, fingerprinting and content metadata
rest on three further records of 2026-11-28:
[research/privacy-third-party-egress.md](research/privacy-third-party-egress.md),
[research/privacy-fingerprinting.md](research/privacy-fingerprinting.md)
and
[research/privacy-content-metadata.md](research/privacy-content-metadata.md).
Where they label a fact as a search snippet or an inference, this
document keeps the label. "Checked" below means a source, document or
specification was read. "Verified" keeps its glossary meaning: proved by
Verus.

Setting keys in this document are **provisional**. They use the
`privacy.`, `network.` and `notifications.` prefixes (a feature module's
keys start with `<id>.`, and an experiment's switch is `labs.<id>`) and
must match
[configuration.md](configuration.md#initial-registry-outline)'s registry
outline. They become final when the registry is written as code. Scope
names, merge kinds, safety orders and untrusted layers are the
glossary's.

Decisions in this document follow
[D15](architecture.md#decision-records): anything computed over plain
data (which network policies an account may have, whether a URL is
accepted, when the Tor helper is restarted, what a notification says) is
a `kyubi-core` function. The shell crates named beside each rule
(`kyubi-net`, `kyubi-matrix`, `kyubi-ui`, `kyubi-tor`) do the I/O,
convert inputs and carry out the answer.

## Contents

- [Threat model](#threat-model)
  - [Assets](#assets)
  - [Adversaries](#adversaries)
  - [Out of scope](#out-of-scope)
- [Tor](#tor)
  - [Network policies](#network-policies)
  - [The one HTTP client constructor](#the-one-http-client-constructor)
  - [Fail-closed rules](#fail-closed-rules)
  - [The kyubi-tor helper](#the-kyubi-tor-helper)
  - [The SOCKS5 subset](#the-socks5-subset)
  - [Isolation between accounts over Tor](#isolation-between-accounts-over-tor)
  - [DNS](#dns)
  - [Onion homeservers](#onion-homeservers)
  - [Bridges and pluggable transports](#bridges-and-pluggable-transports)
  - [Login without leaving Tor](#login-without-leaving-tor)
  - [Calls](#calls)
  - [Tails and Whonix](#tails-and-whonix)
- [Matrix leak controls](#matrix-leak-controls)
- [Egress inventory](#egress-inventory)
  - [The egress decision](#the-egress-decision)
  - [The inventory](#the-inventory)
  - [Rows with a code path](#rows-with-a-code-path)
  - [Real-address leaks behind a VPN or Tor](#real-address-leaks-behind-a-vpn-or-tor)
- [Third-party egress review](#third-party-egress-review)
- [Fingerprinting](#fingerprinting)
  - [HTTP headers](#http-headers)
  - [HTTP/2 and TLS](#http2-and-tls)
  - [OAuth client metadata](#oauth-client-metadata)
  - [User-Agent and device display names](#user-agent-and-device-display-names)
  - [Behaviour](#behaviour)
  - [Content as a fingerprint](#content-as-a-fingerprint)
  - [Linkage between local accounts](#linkage-between-local-accounts)
- [Metadata in content](#metadata-in-content)
  - [What the SDK does not do](#what-the-sdk-does-not-do)
  - [Images](#images)
  - [Video, audio, documents and archives](#video-audio-documents-and-archives)
  - [File names, bodies and generated text](#file-names-bodies-and-generated-text)
  - [Timezone in content](#timezone-in-content)
  - [Pasted images](#pasted-images)
  - [The pre-send review panel](#the-pre-send-review-panel)
  - [Core and shell](#core-and-shell)
- [Received media](#received-media)
- [Links from outside Kyubi](#links-from-outside-kyubi)
- [Per-account isolation](#per-account-isolation)
- [At rest](#at-rest)
  - [Store encryption and the keyring](#store-encryption-and-the-keyring)
  - [Passphrase fallback](#passphrase-fallback)
  - [Locking](#locking)
  - [kyubi's own caches](#kyubis-own-caches)
  - [The SDK's databases](#the-sdks-databases)
  - [What value-level encryption leaves visible](#what-value-level-encryption-leaves-visible)
  - [File permissions](#file-permissions)
  - [Secrets in memory](#secrets-in-memory)
  - [Crash dumps](#crash-dumps)
  - [Logs and the verified redactor](#logs-and-the-verified-redactor)
  - [Screen capture](#screen-capture)
  - [Clipboard](#clipboard)
- [Defaults](#defaults)
- [Pitfalls checklist](#pitfalls-checklist)

## Threat model

### Assets

| Asset | Where it lives |
|---|---|
| Message content and attachments | Homeservers (ciphertext in encrypted rooms, plaintext otherwise); matrix-sdk stores and kyubi caches on disk; memory; the screen; the clipboard; OS notifications |
| Cryptographic secrets: Olm and Megolm sessions, cross-signing keys, the recovery key, backup keys | matrix-sdk crypto store; memory; anything the user copies. [accounts-and-crypto.md](accounts-and-crypto.md) designs their use |
| Credentials: access and refresh tokens, the OAuth client registration, login passwords, store keys | OS keyring; memory; HTTP headers in flight |
| Network location: the user's IP address, and the fact that they use Matrix or kyubi | Every connection kyubi makes |
| Linkage between local accounts: the fact that two accounts belong to one person | Timing, shared circuits, shared caches, shared keys, to-device traffic between them |
| Metadata: rooms joined, contacts, reading, typing and presence activity, timezone, device names | Homeservers; federation; local stores and config files |
| Personal data inside sent content: image location and camera data, file names, the UI language, the local time | Attachments and generated message text, which every member of the room and, in unencrypted rooms, every server in it receives ([Metadata in content](#metadata-in-content)) |
| A recognisable client: what distinguishes kyubi, or one kyubi install, from other clients | Headers, the TLS ClientHello, OAuth client metadata, device names, request patterns ([Fingerprinting](#fingerprinting)) |
| Local configuration and logs | `<config>`, `<data>`, `<cache>` ([architecture.md](architecture.md#on-disk-layout)) |

R4 puts several accounts in one process. That makes the linkage row a
first-class asset: an account a user keeps apart from their main one
must stay apart even though both run in the same window.

### Adversaries

Each row says what the adversary can observe or do, what kyubi defends,
and what it does not. The "does not defend" column is part of the
design. The UI and the user documentation repeat it.

**The user's own homeserver operator.** It sees every request the
account makes: IP address (unless Tor is used), User-Agent, device list
and device names, room memberships, every event's metadata, the
plaintext of unencrypted rooms, account data (which is not end-to-end
encrypted; see [configuration.md](configuration.md)), receipts, typing
and presence. It can also serve false data, such as forged device lists.

- Defends: IP address, through the `tor` and `tor-external` network
  policies. Nothing kyubi sends names kyubi by default (D23): the
  User-Agent is matrix-sdk's own default, `matrix-rust-sdk`, and no
  device display name is sent unless the user types one. Presence,
  typing and public receipts are off by default. Settings sync is off by
  default ([configuration.md](configuration.md)). Device trust and key
  backup are covered in
  [accounts-and-crypto.md](accounts-and-crypto.md).
- Does not defend: metadata the protocol requires (who is in which room,
  when events are sent, their sizes). The client is still recognisable:
  the User-Agent says matrix-rust-sdk, on OAuth servers the registered
  `client_uri` names kyubi's project host, and kyubi's privacy defaults
  and request patterns can single it out among SDK clients
  ([Fingerprinting](#fingerprinting)). An operator who serves two of the
  user's accounts can link them through timing; keeping them in separate
  profiles (D134) reduces this but cannot remove it.

**Other homeservers and federation.** Remote servers in shared rooms see
the user's ID, profile, membership, the metadata of every event, device
IDs and keys (which end-to-end encryption needs), public receipts,
typing and presence. Synapse sends device display names over federation
only when `allow_device_name_lookup_over_federation` is set, which
defaults to `false`, while local users who can query the user's keys see
them (checked in Synapse `develop` source on 2026-11-28, not a release
tag;
[research/privacy-fingerprinting.md](research/privacy-fingerprinting.md#device-display-names)).

- Defends: kyubi never contacts a remote homeserver directly. Media is
  fetched through the user's homeserver over authenticated media, so the
  remote server sees that homeserver, not the user's address. Public
  receipts, typing and presence are off by default.
- Does not defend: anything visible in room state or event metadata.
  Several local accounts that act in the same room at the same moment
  can be linked by colluding servers (accounts in separate profiles are
  kept apart in time, D134). The timing of fetches through the
  homeserver: a sender on a server they control can post a unique
  `mxc://` URI and learn when the user's homeserver first fetched it,
  which with `privacy.media.autoload = joined` is when the user first
  rendered it. On a single-user homeserver that is the user's read time
  (inferred; row 3). Joins, room previews and profile lookups that the
  homeserver makes on the user's behalf tell remote servers the
  homeserver and the time (row 29).

**Room and space admins, who control room state.** They set the room
name, topic and avatar, power levels, join rules, history visibility,
server ACLs, space children and widget state. They can post content
designed to make the client fetch something. They can attach any room to
a space they run.

- Defends:
  - Images and avatars are only `mxc://` content fetched through the
    account's own homeserver. kyubi never fetches an `http(s)` URL found
    in an event or in state.
  - Media in invites and room previews is not loaded until the user
    joins (`privacy.media.autoload`). A stranger's invite therefore
    cannot learn, from a media fetch, that someone on the user's
    homeserver opened it.
  - Widgets and integration managers are never loaded.
  - Changes to history visibility and join rules are always shown in the
    timeline, never hidden by the event filter. History visibility
    decides whether matrix-sdk's MSC4268 sharing sends keys on invite:
    it skips the share when visibility is `joined` or `invited`
    ([research/matrix-sdk.md](research/matrix-sdk.md#9-crypto-verified-source)).
    The key pool between the user's own accounts copies no key and does
    not filter on the `shared_history` flag: it decrypts only events the
    requesting account's homeserver has already served it (D46,
    [accounts-and-crypto.md](accounts-and-crypto.md#history-visibility-and-shared_history)).
  - A space admin can add the user's room to their space. A space layer
    the user has not pinned is therefore an **untrusted layer**, and so
    is every condition block computed from room state. For a setting
    with a **safety order**, an untrusted layer's value is combined by
    meet, so it can make the result safer and never less safe. Only a
    room's own table, or a space the user pinned the room to, can loosen
    such a setting ([configuration.md](configuration.md#layer-trust)).
- Does not defend: admins seeing who is a member, seeing public receipts
  the user opted into, redacting or kicking, or changing history
  visibility for future messages.

**Network observers and Tor exits.** On a `direct` connection, an
observer on the path sees the homeserver's address and TLS SNI, and the
timing and volume of traffic. TLS protects the content. Over Tor, an
observer near the user sees that Tor is in use (bridges can hide this)
but not the destination. An exit relay sees the destination host name
and the TLS stream, but not its content. Onion homeservers have no exit.

- Defends: content, through TLS (minimum TLS 1.2, as matrix-sdk's own
  builder sets it). With Tor, the user's address is hidden from the
  homeserver and the homeserver is hidden from the local network. Each
  account has its own circuits (D6).
- Does not defend: a global passive adversary correlating both ends;
  traffic analysis of message sizes and timing; the fact that the TLS
  ClientHello is that of a rustls client, which distinguishes kyubi from
  a browser but not from other Rust reqwest clients
  ([HTTP/2 and TLS](#http2-and-tls)).

**Third parties kyubi or the OS contacts.** A GIF provider, a map tile
server, a call's media server, a CA's revocation responder, a web page
opened from a link. Each sees the address the request came from, and
some see what the user was doing (a search query, a location, the time a
message was read).

- Defends: kyubi contacts no third party by default. Each path is listed
  in the [egress inventory](#egress-inventory), and the route of every
  connection kyubi makes is decided by `kyubi-core` under the account's
  network policy (D16; [where it is asked](#the-egress-decision)). Under
  `tor`, `tor-external` and `proxy`, kyubi also stops the OS from
  fetching certificate revocation data on its behalf; under `direct` the
  OS still may (row 8,
  [Q76](open-questions.md#settled-by-a-test-or-prototype)).
- Does not defend: a path the user turns on reveals what its inventory
  row says it reveals. Traffic the OS makes on its own (connectivity
  checks, time sync, updates, cloud input features) is outside kyubi.

**Other local OS users.** They share the machine but not the account.

- Defends: data directories readable only by the owner (see
  [File permissions](#file-permissions)). Store keys sit in the user's
  own keyring. The `kyubi-tor` SOCKS port accepts only per-account
  random credentials, so other users cannot borrow kyubi's circuits.
  Secrets never appear in a process's command line or environment, which
  other users can often read. On Linux both processes mark themselves
  non-dumpable (D990).
- Does not defend: other users can see that kyubi and `kyubi-tor` are
  running and that a loopback port is open. A narrow race exists if the
  helper dies and another user binds its port before kyubi notices; see
  [Restart](#restart).

**A thief with the disk**, the machine powered off or the disk removed.

- Defends: every matrix-sdk store is encrypted with a random key held in
  the OS keyring (D14). kyubi's own caches are encrypted with keys
  derived from it. Tokens are only in the keyring. Where no keyring
  exists, a passphrase stretched with Argon2id protects the keys.
- Does not defend: what value-level encryption leaves visible (see
  [below](#what-value-level-encryption-leaves-visible)); plain-text
  config files, whose room tables are keyed by room ID; OS notification
  history; files the user saved out of kyubi; swap and hibernation
  files. The state kyubi writes, `accounts.enc` and
  `session/windows.enc`, is sealed (D32). The keyring is only as strong
  as the login password that protects it. kyubi recommends full-disk
  encryption and does not enforce it.

**Malware running as the user. Out of scope.** Code running with the
user's privileges can read the unlocked keyring, attach to the process
on most systems, read memory, log keystrokes and capture the screen.
kyubi does not claim to resist it. The non-dumpable flag on Linux and
the capture exclusion on Windows make some of these attacks slightly
harder. They are not defences.

### Out of scope

- Malware or an attacker running as the user, as above.
- A thief holding a running, unlocked session. That is equivalent to
  malware.
- Compromise of kyubi's own build or dependencies. Supply-chain controls
  are in [dependencies.md](dependencies.md), D2 and
  [Q4](open-questions.md#settled-by-a-test-or-prototype).
- Cameras and people looking at the screen.
- Protocol metadata that Matrix requires servers to see.

## Tor

### Network policies

Every local account has exactly one **network policy** (glossary). It is
stored in the account registry `accounts.enc`
([architecture.md](architecture.md#on-disk-layout)), not in a settings
scope. No profile, space or room file can change it. Changing it
rebuilds the account's `matrix_sdk::Client`. Tor is opt-in per account
and fails closed (D6, **decided**).

| Policy | Route | DNS | Label in the UI |
|---|---|---|---|
| `tor` | `socks5h://<user>:<pass>@127.0.0.1:<port>` to the embedded `kyubi-tor` helper | at the Tor exit | "Tor" |
| `tor-external` | `socks5h://<user>:<pass>@<host>:<port>` to the user's Tor (system tor, Tor Browser, Tails, Whonix) | at the Tor exit | "Tor (external)" |
| `proxy` | the proxy URL the user entered: `http`, `https` or `socks5h` | at the proxy | "Proxy, not anonymous" |
| `direct` | no proxy; reqwest built with `.no_proxy()` | local resolver | "Direct" |

Registry fields per account (provisional names): `network.policy`,
`network.tor.external_socks` (for `tor-external`) and
`network.proxy.url` (for `proxy`).

**No implicit proxy settings (decided,
[D20](architecture.md#decision-records)).** kyubi never takes a proxy,
resolver or route from the OS or the environment without being told to.
By default reqwest adds a matcher that reads `HTTP_PROXY`, `HTTPS_PROXY`
and `ALL_PROXY` (and, with its `system-proxy` feature, the OS settings)
unless the builder sets an explicit proxy or calls `no_proxy()`.
matrix-sdk's own `HttpSettings::make_client` never calls `no_proxy()`
(checked in
[reqwest 0.13.5 source](https://docs.rs/crate/reqwest/0.13.5/source/src/async_impl/client.rs),
lines 417 and 1423-1440;
[research/tor-privacy.md](research/tor-privacy.md#28-other-ways-to-route-through-tor)).
So:

- `tor`, `tor-external` and `proxy` clients get exactly one explicit
  `Proxy::all(..)`, built from the URL the user entered or the helper's
  port. An explicit proxy replaces reqwest's environment matcher.
- Every other client, which today means every `direct` client, calls
  `.no_proxy()`. A variable set by some other program must not silently
  route a "Direct" account through a proxy the UI does not show.
- reqwest's `system-proxy` feature stays off, and cargo-deny bans it
  ([dependencies.md](dependencies.md)). These three rules are D20's. A
  later "use the OS proxy" option would read the OS setting in kyubi's
  own code, show the result to the user, and pass it to reqwest as an
  explicit `Proxy::all`. It is not in the first release.

**Proxy URLs are restricted (proposed).** `tor-external` accepts only
`socks5h`. `proxy` accepts `http`, `https` and `socks5h`. `socks5` and
`socks4` are refused because they resolve names locally ([DNS](#dns)).
An endpoint off the machine whose hop is not encrypted gets a warning
([DNS](#dns)). A `tor-external` URL must also name its port
([NP-8](verification.md#account-policy-and-accepted-urls), verified
2026-12-01): kyubi connects to that endpoint itself, and `socks5h` has
no default port that says where the user's Tor listens.

**Global switch (proposed).** `network.tor.required` (profile scope,
D145, `tighten-only`, safety order `true` ⊑ `false`, default `false`).
When it is `true` for an account, which its profile or the application
may set, an account whose policy is `direct` or `proxy` does not start,
and onboarding offers only `tor` and `tor-external`. When Tails or
Whonix is detected, `network.tor.required = true` becomes one of the
`policy` scope's
[derived policy values](configuration.md#derived-policy-values), which
`kyubi-core` computes in memory and no file holds. A policy value pins
the result, so no settings file can turn it off, and the settings UI
shows it as managed. A settings file that cannot be read when kyubi
starts counts as holding `true`, since it may have
([D147](architecture.md#decision-records)): the accounts under it stay
offline unless they use Tor, until the file is repaired.

*Built, 2026-12-16; turning it on acts at once since 2026-12-22.* The
executable resolves the setting, derived value included, for each
account in its own context and for each profile a login may go into
(since 2026-12-21, D145), refuses to start when one does not resolve,
and gives them to the account manager, whose every client is built under
the core's answer. A profile the manager was not told of counts as
requiring Tor
([NP-4](verification.md#account-policy-and-accepted-urls)). A restored
`direct` or `proxy` account then sends nothing and stops, and adding an
account is refused; the status line says why in both cases. When the
setting comes to resolve to `true` while kyubi runs, every account of
the profile that the core's answer rules out is stopped at once, in the
middle of a request if need be, a login under way ends, and the status
line says so ([D322](architecture.md#decision-records), bug B266).
Whatever matrix-sdk was sending for the account by itself, such as a
large file, ends with it, since 2026-12-23
([D233](architecture.md#decision-records), bug B184). Turning it off
takes effect when the profile is activated again, or kyubi restarted,
which is what the settings editor says. Since 2026-12-22 the form for a
new account offers `tor` and `tor-external`
([D310](architecture.md#decision-records)), and with the setting on it
offers nothing else. On Tails and Whonix, where the derived value turns
the setting on, it offers `tor-external` alone. Neither system has been
tested.

**Onboarding.** Onboarding asks for the policy of each new account. The
preselected answer is `network.connections.default_policy` (profile
scope, default `direct`; built 2026-12-22). When Tails or Whonix is
detected, onboarding preselects `tor-external` instead. An account whose
homeserver is a `.onion` address can only choose `tor` or
`tor-external`.

The policy comes first and the server name second (**proposed**).
matrix-sdk 0.20 sends the `.well-known` lookup through the HTTP client
it was given (`homeserver_config.rs` L194-213, checked in
[research/privacy-third-party-egress.md](research/privacy-third-party-egress.md#findings-that-change-the-design),
finding 6), so the `kyubi-net` client for the chosen policy must exist
before `ClientBuilder::build()`. Discovery runs when the user submits
the server name, never per keystroke, because each partial domain would
contact a different host. Requests made before the account exists use a
throwaway slot under `tor` and `tor-external`, so a failed attempt is
not linked to the account that is later created. "Before the account
exists" covers discovery and the whole login: OAuth client registration,
authorization-server metadata, the token exchange, QR-login rendezvous
and password `/login`. The `m.identity_server`, `m.tile_server` and
`m.integrations` keys that discovery returns are never acted on
automatically.

Once the login succeeds, `kyubi-matrix` rebuilds the account's `Client`
with a `kyubi-net` client on the account's own slot, restoring the
session it just obtained, and the throwaway slot is removed with
`remove_client` (**proposed**). The throwaway slot and the isolated
slots ([The egress decision](#the-egress-decision)) are registered with
`add_client` like an account's slot, each with its own random
credentials. Each is registered with its kind
([Messages](#the-kyubi-tor-helper)). An isolated slot's kind is
`per_destination`, so the helper pins it to one destination host. The
throwaway slot's kind is `throwaway`, and it is not pinned: one
onboarding attempt legitimately reaches the server name's domain, the
host it delegates to and the OAuth issuer.

*Built, 2026-12-01 (M4), for `tor`.* `kyubi_net::tor::Supervisor::lease`
registers an account's two slots, each with a random 64-bit slot ID and
random credentials, and its connect gate. `kyubi_matrix::account`'s
`build_client` takes a `tor` account's slots, the helper's port and the
gate from that lease, waiting until the gate is open, and
`login_password` removes the throwaway slot once the onboarding client
is dropped. The app's account manager still adds `direct` accounts only:
its form (built 2026-12-17) says so before anything is sent, and has no
policy step yet (TODO.md, "The form for a new account").

**In the core.** Which policies an account may have, and whether it may
start, is one `kyubi-core` function. Its inputs are plain data: the
homeserver URL's scheme and host, the registry entry, the resolved
`network.tor.required` and the detected environment. The same function
accepts or refuses a proxy URL by scheme and an `http://` homeserver by
its `.onion` host; the shell splits each URL into scheme and host with a
URL library before the call. `kyubi-net` and the onboarding view carry
out its answer and never re-check the rules themselves.

### The one HTTP client constructor

Only `kyubi-net` builds a `reqwest::Client` (architecture boundary 3,
**decided**). Its entry point is `make_http_client(EgressPermit)`. The
recipe for each policy:

```rust
// Common to every policy.
let b = reqwest::Client::builder()
    .user_agent(SDK_DEFAULT_USER_AGENT)        // D23: "matrix-rust-sdk", matrix-sdk 0.20.0's own default; a test checks it
    .tls_backend_preconfigured(tls)            // since 2026-12-23 (D720): rustls's whole configuration, see below
    .referer(false)                            // reqwest's default is true
    .redirect(redirect::Policy::custom(hop))   // every hop asks kyubi-core (proposed)
    .connect_timeout(..).read_timeout(..);     // see "Timeouts" in the pitfalls
// tor: exactly one proxy, nothing else. tor-external uses the user's host:port.
let b = b.proxy(reqwest::Proxy::all(format!("socks5h://{u}:{p}@127.0.0.1:{port}"))?);
// `tls` is TLS 1.2 and 1.3 with the key exchange order of `network.connections.key_exchange`. For tor,
// tor-external and proxy (proposed, Q76) it verifies against locally loaded roots, so the
// OS never fetches revocation data outside the proxy.
// proxy:  b.proxy(Proxy::all(user_url)?), with the URL the user entered.
// direct: b.no_proxy()
```

**Certificate verification (proposed,
[Q76](open-questions.md#settled-by-a-test-or-prototype)).** With its
`rustls` feature, reqwest 0.13.5 verifies certificates with
`rustls_platform_verifier::Verifier` unless the builder calls
`tls_certs_only(..)`; that call selects rustls's own WebPKI verifier
over the roots it is given (checked in
[reqwest 0.13.5 source](https://docs.rs/crate/reqwest/0.13.5/source/src/async_impl/client.rs),
the verifier selection in `build()` and `tls_certs_only` at L1902, on
2026-11-28). On Windows, rustls-platform-verifier 0.7.1 asks CryptoAPI
for end-certificate revocation checking with a 10 s URL retrieval
timeout, and its macOS code says it does not limit online revocation
fetching (checked in
[research/privacy-third-party-egress.md](research/privacy-third-party-egress.md#findings-that-change-the-design),
finding 1). The OS then fetches CRL, OCSP or AIA URLs through its own
network stack, outside the SOCKS proxy (inferred, strongly). For a Tor
account the CA's server would see the real address, and an OCSP request
also names the certificate, and so the homeserver. Clients for `tor`,
`tor-external` and `proxy` therefore call `tls_certs_only` with roots
loaded locally, either bundled or read once from the OS store; the root
source and its crate are chosen with Q76. Bundled roots are the
recommendation for these policies: Windows downloads many roots on
demand through its automatic root update, so a one-time read of the
local store can lack the root a homeserver needs (inferred, not
checked). The WebPKI verifier makes no network requests. Whether
`direct` accounts should do the same, losing OS revocation and
enterprise roots, is part of Q76.

*Built, 2026-12-01 (M4).* `kyubi_net::make_http_client(permit, inputs)`
carries out `Route::Tor(Account)` and `Route::Tor(Throwaway)` with
exactly one `Proxy::all(socks5h://user:pass@host:port)`: the SOCKS
endpoint and each slot's random 128-bit credentials come in
`ClientInputs::tor`, which says where the server is and never which
route to take, and a Tor permit without them builds nothing.
`kyubi_matrix::account::build_client` takes the endpoint from the
helper's port for `tor` and from `network.tor.external_socks` for
`tor-external`. The verifier follows the core's answer for
`Destination::OperatingSystem(OsFetch::Revocation)` under the same
policy: with that permit, which the core gives under `direct` only, the
client keeps the platform verifier; without it, it calls
`tls_certs_only` with the Mozilla roots that `webpki-root-certs`
bundles. `Route::Tor(PerDestination)` and `Route::UserProxy` are still
refused (`ClientError::RouteNotWired`). Tested in
`crates/kyubi-net/tests/route.rs`. Since 2026-12-23 `kyubi-net`'s
`tls.rs` makes the same choice between the two verifiers itself, because
reqwest ignores `tls_certs_only` and its other TLS options once it is
handed a configuration ([D720](architecture.md#decision-records)).

Cookies stay off: the `cookies` feature is not enabled. The client is
passed to matrix-sdk with `ClientBuilder::http_client(..)`. That call
makes the SDK ignore its own `proxy`, `user_agent` and certificate
settings, so all of them live on the reqwest builder
([research/matrix-sdk.md](research/matrix-sdk.md#7-custom-http-client-and-tor)).
Every non-test HTTP request matrix-sdk 0.20 makes goes through that
client: discovery, sync, media, OAuth and QR-login rendezvous. The
research record checked this in source, and it holds for 0.21.0 (read
2027-01-01).

**User-Agent (decided, D23).** Because of that bypass, kyubi sets the
User-Agent itself. reqwest sends none by default, so without it kyubi's
requests would differ from those of every client matrix-sdk builds
itself, which send `matrix-rust-sdk` (`http_client/native.rs` L242 in
matrix-sdk 0.20.0). `SDK_DEFAULT_USER_AGENT` is a `kyubi-net` constant
with that value. A test compares it with the literal in the pinned SDK
source and fails when an SDK bump changes the default.

**Redirects (proposed).** reqwest follows redirects inside the client,
where neither matrix-sdk nor `kyubi-net` sees the hop. Its default
policy is `Policy::limited(10)`, and `https_only` defaults to `false`,
so an `https` URL that redirects to `http` is followed (checked in
reqwest 0.13.5 `src/redirect.rs`, `Default for Policy` and the
`https_only` check in `TowerRedirectPolicy::redirect`, and
`src/async_impl/client.rs`, on 2026-11-29). Over Tor to a clear-web
host, such a hop would send the request path to the exit in plain text.
Every client therefore gets `redirect::Policy::custom` with a closure
that converts the hop (status, next URL, previous URLs) into plain data
and asks `kyubi-core::egress`. The core's rule:

- refuse a hop from `https` to `http`, unless the next host ends in
  `.onion` (onion homeservers use `http://`, so `https_only(true)` is
  not an option);
- refuse a hop from or to an onion host written with trailing dots
  ([D822](architecture.md#decision-records); proved as
  [EG-28](verification.md#redirect-hops) on 2026-12-23, not yet tested
  in the shell);
- refuse a hop to a host the client's route does not cover: on an
  isolated slot, any other host, because that slot's credentials and
  circuit belong to one destination;
- refuse after 10 hops, because a custom policy replaces reqwest's own
  limit.

The closure is synchronous, which fits a core call. reqwest already
strips `Authorization` and `Cookie` on cross-host hops
([research/tor-privacy.md](research/tor-privacy.md#3-fail-closed-network-policy)).

*In the core, 2026-12-01.* The rule is
`kyubi_core::egress::redirect_hop`, verified as
[EG-16 to EG-20](verification.md#redirect-hops). The closure keeps the
client's `EgressPermit` and passes the last of `attempt.previous()`,
`attempt.url()` and `attempt.previous().len()`; the status is not read.
The core does the comparing: schemes and hosts ASCII case-insensitively,
a host without its trailing dots, so the closure passes each as the URL
library gives it. "Isolated" is the permit's route,
`Tor(PerDestination)`. The limit follows reqwest's own count: a hop is
refused when the chain has requested more than 10 URLs, so the eleventh
hop is the first refused. A URL that does not split into a scheme and a
host is refused by the core too. *Built and tested, 2026-12-02:*
`make_http_client` sets this policy on every client
(`kyubi_net::redirect`), and a refused hop fails the request with
`kyubi_net::HopRefused`, whose text names the broken rule and no host.
reqwest 0.13.5 wraps it in its redirect error, which carries the URL of
the hop's origin, as its own limit's error does. The test
`a_client_stops_an_endless_redirect_at_the_cores_limit`
(`crates/kyubi-net/tests/client.rs`) shows the eleventh hop of a
loopback redirect loop refused by EG-18, not by reqwest's limit.

**Enforcement (proposed details of a decided rule).** A workspace
`clippy.toml` lists `disallowed-methods` entries, each with `path` and
`reason` fields
([Clippy lint configuration](https://doc.rust-lang.org/stable/clippy/lint_configuration.html#disallowed-methods)):

| Disallowed path | Why |
|---|---|
| `reqwest::Client::new`, `reqwest::Client::builder`, `reqwest::ClientBuilder::new`, `reqwest::get` | Builds a client outside `kyubi-net` |
| `reqwest::blocking::Client::new`, `reqwest::blocking::Client::builder`, `reqwest::blocking::get` | Same, blocking API |
| `reqwest::Proxy::custom`, `reqwest::Proxy::no_proxy`, `reqwest::NoProxy::from_env`, and the type `reqwest::Proxy` (M4) | A dynamic proxy goes direct when its closure answers `None`, a `NoProxy` list routes hosts around the proxy, and only `kyubi-net` configures a proxy ([fail-closed rules](#fail-closed-rules)) |
| `reqwest::ClientBuilder::unix_socket`, `reqwest::ClientBuilder::windows_named_pipe` | reqwest clears every proxy when either is set (checked in `src/connect.rs` of 0.13.5) |
| `matrix_sdk::Client::new`, `matrix_sdk::Client::builder` | Without `.http_client(..)`, matrix-sdk builds its own reqwest client inside the dependency, where the reqwest entries cannot see it |
| `matrix_sdk::ClientBuilder::proxy`, `matrix_sdk::ClientBuilder::user_agent` | Ignored when `http_client` is set; their presence would mislead a reader |
| `std::net::TcpStream::connect`, `tokio::net::TcpStream::connect`, `tokio::net::lookup_host`, `std::net::ToSocketAddrs::to_socket_addrs` | Raw sockets and local name resolution |

For the client-constructor entries in this table, exactly two functions
in shipping crates carry
`#[expect(clippy::disallowed_methods, reason = "...")]`:
`kyubi_net::make_http_client`, and
`kyubi_matrix::account::build_client`. Other sanctioned sites are
designed where they are used: the dev-only scripted-peer constructor in
`kyubi-e2e-peer`, which calls `matrix_sdk::Client::builder`, and the
automation endpoint's socket bind (D19's rule, kept by D25), both in
[testing-and-automation.md](testing-and-automation.md); and
`kyubi-matrix/src/account/key_export.rs` for the room-key import method,
which only the user's own file import into one account calls (D1422; the
export method is called nowhere), and `kyubi-matrix/src/key_pool.rs`
(proposed) for `Room::decrypt_event`, by a candidate under a
`KeyPoolPermit` and by the requesting account in its own client under an
`OwnReadPermit` ([D114](architecture.md#decision-records)), separate
entries
([accounts-and-crypto.md](accounts-and-crypto.md#the-local-key-pool)).
[implementation/rust.md, Sanctioned sites](implementation/rust.md#sanctioned-sites)
lists the sanctioned sites of every entry group. The second of the two
client constructors takes the `kyubi-net` client by a newtype that only
`kyubi-net` can construct, and it always calls `.http_client(..)`. CI
runs clippy with warnings denied. The lint cannot see code inside
dependencies, so a dependency audit backs it up: `cargo tree -i` for
`reqwest`, `hyper-util`, `ureq`, `isahc` and `surf` in the main
workspace, and a cargo-deny ban list for HTTP client crates other than
reqwest ([dependencies.md](dependencies.md)).

**GPUI cannot fetch (decided).** GPUI's `App` HTTP client stays
`NullHttpClient`. `img()` given a URL string fetches it through that
client, so with the null client the fetch fails. kyubi never calls
`Application::with_http_client` or `App::set_http_client`
([research/gpui.md](research/gpui.md#6-text-input-ime-rich-text-images-v)).
Both are added to `disallowed-methods`. Images reach GPUI only as
`ImageSource::Image(Arc<Image>)` or
`ImageSource::Render(Arc<RenderImage>)`, built from bytes the account's
client fetched.

### Fail-closed rules

These rules make D6 concrete. All are **decided** by D6 except where
marked.

1. A `tor` or `tor-external` account's client has exactly one proxy,
   `Proxy::all(socks5h://...)`. Nothing else is added: no system
   matcher, no `NoProxy` list, no Unix socket or named pipe.
2. **Every request URL must be intercepted by that proxy.** In reqwest
   0.13.5, a destination that no proxy intercepts falls through to a
   direct connection (`connect_with_maybe_proxy(dst, false)` in
   `src/connect.rs`). `Proxy::all` matches `http` and `https`
   ([reqwest docs](https://docs.rs/reqwest/0.13.5/reqwest/struct.Proxy.html)).
   kyubi makes no request with another scheme.
3. If the helper or the external Tor is unreachable, requests fail.
   Nothing retries outside the proxy. The UI shows "waiting for Tor" for
   each affected account.
4. An account whose homeserver is a `.onion` address can never have a
   policy other than `tor` or `tor-external`.
5. No component other than `kyubi-net` opens a socket or resolves a
   name. The clippy rules above enforce this for kyubi's code. D19 made
   one exception, which D25 (accepted) keeps: the automation endpoint's
   listening local socket, in development builds with the `automation`
   feature only (inventory row 30). `kyubi-net` itself listens on one
   socket, `LoopbackListener` on `127.0.0.1`, while a login waits for
   the browser's answer ([D311](architecture.md#decision-records), row
   5). A calls module would need a second exception for libwebrtc's own
   sockets, which no record grants yet ([Calls](#calls)).
6. **Test (proposed):** `kyubi-net`'s test
   `tor_policy_never_connects_directly` starts a fake SOCKS5 server and
   a plain TCP listener standing in for a direct destination. It sends
   requests to URLs of every shape kyubi uses: `https` and `http`, a DNS
   name, an IPv4 literal, an IPv6 literal, a `.onion` name, a
   non-default port, a redirect to another host, and an `https` URL that
   redirects to `http`. It asserts that the plain listener receives no
   connection, the SOCKS server receives every one, and the downgrading
   hop is refused. It then stops the SOCKS server and asserts that
   requests fail and the plain listener still sees nothing.
7. **Connect gate (proposed).** As a second barrier, each Tor client
   gets a `connector_layer` that refuses every connection while the
   supervisor's state for that account is not "up". reqwest 0.13.5
   applies user layers around the inner `ConnectorService`, which holds
   the proxy loop (checked in `src/connect.rs`,
   `ConnectorBuilder::build`). The gate therefore stops direct and
   proxied connections alike. The layer is async control flow, one of
   D15's exception classes, and holds no logic beyond reading the gate
   state that `kyubi-core` computed (see [Restart](#restart)). It is
   untested, and the restart design depends on it. If a test shows the
   gate cannot be built this way, the fallback is to drop every Tor
   account's `Client` and reqwest client as soon as the helper's stdout
   reaches EOF, and rebuild them once the new helper reports `ready`.
   *Built and tested, 2026-12-01 (M4):* `kyubi_net::ConnectGate`, a
   `connector_layer` over tower's `Layer` and `Service` traits that
   refuses at once while closed. The unit test
   `a_closed_gate_opens_no_connection` in `crates/kyubi-net/src/gate.rs`
   shows a `tor` client with a closed gate reaching nothing, not even
   its SOCKS server, and reaching the server once the gate opens.

A dynamic proxy, `Proxy::custom` with a closure that reads the helper's
current port, was considered and is **not** used. In reqwest 0.13.5, a
closure result of `None` or `Some(Err(_))`, or a URI without scheme or
host, makes `Custom::call` return `None`, and the request goes direct
(checked in `src/proxy.rs`). One bug in that closure would break D6.

### The kyubi-tor helper

`kyubi-tor` is a separate binary in the `tor/` workspace (D5,
**decided**). It holds one `arti_client::TorClient`, the SOCKS5 bridge,
and a reporter that writes to stdout. The protocol below is
**proposed**.

```mermaid
sequenceDiagram
    participant S as kyubi-net supervisor
    participant H as kyubi-tor
    participant A as arti TorClient
        S->>H: spawn with state dir, cache dir, port hint
    H-->>S: listening, port P
    S->>H: configure bridges and transports
    H->>A: create_unbootstrapped, OnDemand, then bootstrap
    S->>H: add_client slot X with user U, pass W
    H->>A: isolated_client for slot X
    H-->>S: bootstrap 43 percent, not ready
    H-->>S: bootstrap 100 percent, ready
    Note over S: gate opens for the accounts in slot X
    S->>H: dormant soft
    S-xH: stdin closed when kyubi exits
    Note over H: exits on EOF
```

**Spawn.** The supervisor in `kyubi-net` starts the helper only when at
least one account has policy `tor`, and stops it when the last one goes
away. Whether the helper is needed is `kyubi-core`'s answer:
`helper_needed`, over the network policy of every account (RS-9 in
[verification.md](verification.md#tor-helper-restart)). A `tor-external`
account uses the user's own Tor and does not need it. The binary is
located next to the `kyubi` executable, and its path is not
configurable. Its arguments carry only paths and a port hint:
`--state-dir <data>/tor/state`, `--cache-dir <cache>/tor`,
`--port-hint <last port or 0>`. The helper passes the two directories to
`TorClientConfigBuilder::from_directories`, overriding arti's own
defaults. stdin and stdout are pipes carrying newline-delimited JSON.
stderr carries the helper's log lines, which kyubi passes through its
[redactor](#logs-and-the-verified-redactor). No secret ever appears in
an argument or an environment variable.

**Port and credentials.** The helper binds `127.0.0.1:<port-hint>` and
falls back to `127.0.0.1:0` if that fails. It never binds another
address. It reports the port in its `listening` event. For each account
the GUI generates a random **slot** ID and random 128-bit username and
password (32 hex characters each, within SOCKS5's 255-byte limits). It
sends them in `add_client` over stdin. The helper never learns an
`acct-id`, an MXID or a homeserver name except the host names that SOCKS
`CONNECT` requests carry. Credentials live in memory only. They are kept
for the life of the `kyubi` process and re-registered with each new
helper instance.

**Bootstrap status.** The helper forwards
`TorClient::bootstrap_events()` as `bootstrap` events. Each carries
`BootstrapStatus::as_frac()`, `ready_for_traffic()`, `blocked()` (an
`Option<Blockage>`) and its `Display` text.
`BootstrapBehavior::OnDemand` makes early requests wait instead of
failing. The UI shows a status-bar segment and a palette entry, for
example "Tor: 43%, fetching microdescriptors", with "waiting for Tor" on
each affected account. A `blocked` reason links to the bridge settings
([ui-and-keyboard.md](ui-and-keyboard.md)).

**Messages (proposed, protocol version 1).**

| Direction | Message | Meaning |
|---|---|---|
| GUI to helper | `configure {bridges, transports}` | Sent before the first `add_client`. Applied with `TorClient::reconfigure` if sent again |
| GUI to helper | `add_client {slot, user, pass, kind}` | Creates one `isolated_client()` and maps the credentials to it. `slot` is a random 64-bit ID. `kind` is `account`, `throwaway` or `per_destination`, one to one with `kyubi_socks::creds::SlotKind`. Only `per_destination` changes what the helper does: it pins the slot to the host named by its first `CONNECT` and refuses a `CONNECT` to any other host ([The SOCKS5 subset](#the-socks5-subset)). The other two are treated alike, and the kind travels so the helper never has to infer it (amended 2026-12-01; the first draft carried only a `per_destination` flag) |
| GUI to helper | `remove_client {slot}` | Drops the mapping. Open streams of that slot are closed |
| GUI to helper | `dormant {mode: "soft" or "normal"}` | Calls `TorClient::set_dormant` |
| GUI to helper | `circuits {ask, slot}` | Which circuits the slot's open streams use ([D1351](architecture.md#decision-records)). `ask` is a number of the supervisor's that comes back with the answer |
| GUI to helper | `shutdown`, or EOF on stdin | Exit cleanly. EOF covers a crashed GUI, so no helper is left orphaned |
| helper to GUI | `listening {port, protocol}` | Ready to accept SOCKS connections |
| helper to GUI | `bootstrap {frac, ready, blocked, text}` | Bootstrap progress |
| helper to GUI | `circuits {ask, circuits}` | The answer: a list with the circuit of the newest stream first, each once. A circuit is the list of its hops in order: `{"kind": "relay", "addresses": [..]}`, `{"kind": "bridge"}` without an address, or `{"kind": "onion"}` for everything the onion service chose. An unknown slot has none |
| helper to GUI | `error {kind, text}` | A recoverable error, for example a pluggable transport that will not start. `kind` is one of `protocol`, `configure`, `create`, `bootstrap`, `add_client` and `remove_client`; `text` names no host, credential or slot |

The pin of a `per_destination` slot is a second barrier behind the
redirect rule that refuses a hop to another host on an isolated slot
([Redirects](#the-one-http-client-constructor)). If a bug in `kyubi-net`
sent a second host's request on an isolated slot's client, the helper
would still keep it off that slot's circuit. Under `tor-external` the
kind has no carrier, because the user's Tor speaks plain SOCKS5, so the
redirect rule is the only barrier there (**proposed**).

<a id="restart"></a>**Restart.** The helper can die: a panic, or arti's
own `exit(1)` when the consensus marks its version obsolete (arti issue
[#1932](https://gitlab.torproject.org/tpo/core/arti/-/issues/1932),
still open when the research record was made). The supervisor notices
when stdout reaches EOF or the child exits.

1. It closes every Tor account's connect gate at once and marks those
   accounts "waiting for Tor".
2. It restarts the helper with `--port-hint` set to the old port, with
   backoff of 1 s doubling to 60 s. A helper that cannot be started at
   all, because the binary does not start or its pipes cannot be had, is
   treated as one that exited without a code: the same backoff, and one
   of the five exits of step 6 (added 2026-12-02).
3. It re-sends `configure` and every `add_client`. An account that takes
   its slots between two helper events has them sent at once when a
   helper instance has reported its port, and with this re-send
   otherwise, so the instance whose `ready` event opens the gates has
   been sent every account's slots (added 2026-12-02).
4. If the helper got the old port back, the accounts' reqwest clients
   keep working. On the first `ready` bootstrap event, each account's
   gate opens after its own random delay, drawn independently per
   account like the startup delay. Opening every gate on the one event
   would bring every Tor account back in the same instant, which is the
   cross-account timing D11 exists to prevent. The delay has the startup
   delay's bounds: a whole number of seconds from none to the resolved
   `privacy.timing.startup_delay_max_secs` (default 30). `kyubi-core`
   computes it, `gate_open_delay`, from a seed the supervisor draws
   afresh for each account and each opening (TM-10 in
   [verification.md](verification.md#11-timing-schedule); **proposed**,
   2026-12-02: this section named no bounds before). So the one setting
   governs both delays, and setting it to 0 turns both off.
5. If the port changed, `kyubi-matrix` rebuilds each Tor account's
   `Client` with a new `kyubi-net` client. It restores the session from
   the keyring and reopens the same store. Open panels resubscribe. D5
   leaves this step unstated; this is the proposal. The rebuilt accounts
   start after independent random delays, as in step 4.
6. After five exits within ten minutes, the supervisor stops retrying.
   It shows the exit status and a "Restart Tor" action. Repeated exit
   code 1 soon after bootstrap is reported as "this kyubi's Tor
   component may be out of date". "Soon after bootstrap" is the constant
   `HELPER_OUTDATED_WINDOW_SECS = 120` (**proposed**): the message is
   shown when every exit in the run that made the supervisor give up had
   code 1 and came either before that helper instance's first `ready`
   bootstrap event or at most 120 s after it. The reason is that arti
   learns its version is obsolete from a consensus, and the first
   consensus arrives during bootstrap (inferred from arti issue #1932,
   not checked in arti's source); 120 s also covers a consensus that
   completes just after `ready`. A crash hours into a session is not
   reported as an outdated component. Neither is a helper that could not
   be started: a failed spawn has no exit code, so a run of five that
   holds one is never reported as out of date (RS-7).

The decisions in these steps are `kyubi-core`'s, not the supervisor's
(D15): the next backoff delay, when to give up, whether to rebuild the
clients (old port against new port), and the per-account gate state
after each helper event. Since 2026-12-02 the core also decides what a
failed spawn counts as (RS-7), whether an account's slots are sent at
once and its gate scheduled at once (`lease_admission`, RS-8), whether
the helper is needed at all (`helper_needed`, RS-9), and each gate's
delay (`gate_open_delay`, TM-10). The supervisor in `kyubi-net` turns
helper events and timestamps into plain data, calls the core, and
spawns, waits and reconnects as told.

Rebinding the old port leaves a race. Another local user who binds the
port between the helper's death and the supervisor noticing it would
receive the SOCKS credentials and the host names of connections opened
in that window. Over TLS they still cannot read content. For an
`http://….onion` homeserver they could, because Tor normally provides
that encryption. The gate closes on EOF, which keeps the window to the
time a pipe close takes to arrive. The new helper's bind fails if
someone holds the port, which forces a new port and a client rebuild.

**Dormant mode.** When no `tor` account is active (all paused, or none
open), the supervisor sends `dormant soft`. arti then suspends
background tasks, and a request wakes it again (`DormantMode::Normal`
and `Soft` in
[arti-client 0.48 docs](https://docs.rs/arti-client/0.48.0/arti_client/enum.DormantMode.html);
the enum is `#[non_exhaustive]`). It sends `dormant normal` when an
account resumes. Setting: `network.tor.dormant_when_idle` (default
`true`).

**arti build.** `default-features = false` plus `tokio`, `rustls`,
`compression`, `onion-service-client`, `vanguards`, `static-sqlite`,
`bridge-client` and `pt-client`
([research/tor-privacy.md](research/tor-privacy.md#27-storage-windows-size)).
Versions are in [dependencies.md](dependencies.md). Expect monthly arti
releases with security fixes; an obsolete arti stops working (see
above). [Q6](open-questions.md#waiting-on-upstream) tracks embedding
arti in process. D5 keeps the helper regardless.

*Built, 2026-12-01 (M4).* The helper is `tor/kyubi-tor`; the supervisor
is `kyubi_net::tor`. What the code does where this section left a
choice, or departs from it:

- **The client is made at the first `configure`**, with
  `create_unbootstrapped_async` and `BootstrapBehavior::OnDemand`, and
  the helper then starts `TorClient::bootstrap` itself. The supervisor
  opens no gate before `ready`, so with bootstrap left to the first
  request nothing would ever start it. A later `configure` goes to
  `TorClient::reconfigure`. Bridges and transports reach arti through
  the configuration builder's serde form, so arti parses the bridge
  lines; the two directories are then set as
  `TorClientConfigBuilder::from_directories` sets them.
- **`bootstrap` events are sent when they change**: arti repeats
  unchanged statuses, so the helper drops a status whose percentage,
  readiness and blockage equal the last one's.
- **The bridge** (`tor/kyubi-tor/src/bridge.rs`) drives
  `kyubi_socks::handshake::Handshake::feed` as the `kyubi-socks` ledger
  entry requires: it reads exactly `need()` bytes, each within 10 s;
  writes and flushes each step's bytes before reading on or closing;
  passes the one `CredentialMap` to every `feed`, locked for that call
  only; and gives the `Authorized` token by value to the opener. The
  opener turns a `Host` into text, never a resolved address: a name
  stays a name, an IP literal becomes its text. It takes one of the
  slot's 256 places and connects on the slot's isolated client with
  `connect_to_onion_services(Explicit(true))`. The success reply is
  written only after the stream is open. Removing a slot closes its open
  streams.
- **Which arti errors are "host unreachable"** (`X'04'`) is a choice
  over a library type, so it lives in `kyubi-tor` (`tor::outcome`),
  outside the verified crate: `RemoteHostNotFound`,
  `RemoteHostResolutionFailed`, `RemoteConnectionRefused`,
  `RemoteNetworkFailed`, `RemoteNetworkTimeout`, `OnionServiceNotFound`,
  `OnionServiceNotRunning` and `OnionServiceConnectionFailed`, the
  `tor-error` 0.48.0 kinds that say the destination could not be
  reached. Every other kind is general failure (`X'01'`).
- **stderr** carries the helper's own events at `info`, with fixed names
  and no values beyond counts and kinds, and arti's at `warn`. No
  environment variable changes the levels. The supervisor passes each
  line on as the debug event `net.tor_helper_log`.
- **The supervisor** spawns the helper with an empty environment
  (`SystemRoot` alone is passed on, which Windows needs), so no proxy
  variable or other setting of kyubi's environment reaches arti (D20),
  and on Windows without a console window. It feeds the core as
  `restart_step` requires: an instance's lines before its exit, one
  `Exited` for an instance that ended by itself, none for one it
  stopped, and nothing from an instance that is no longer current. A
  binary that cannot be started is fed as `SpawnFailed` (RS-7). The core
  also says whether a new lease's `add_client` goes out at once and
  whether its gate is scheduled to open (`lease_admission`, RS-8), and
  how long each gate waits: `gate_open_delay` (TM-10) over a fresh
  random seed per account and opening, bounded by the value the
  supervisor's owner passes, so a restart reopens the Tor accounts one
  by one (D11). Without a seed the gate stays closed until the next
  opening, with the event `net.tor_gate_kept_closed`
  (*built and tested, 2026-12-02*:
  `crates/kyubi-e2e/tests/supervisor.rs` covers a binary that cannot
  start).
- *Built, 2026-12-22 ([D312](architecture.md#decision-records)):* the
  app starts the supervisor with the first account or login that needs
  it, as `helper_needed` (RS-9) answers, stops it a minute after the
  last, and gives it `privacy.timing.startup_delay_max_secs` as the
  bound of the gates' delays.
- **Not built:** `dormant` is never sent; and nothing rebuilds a running
  account's client when the helper's port changes (step 5 of
  [Restart](#restart)). Such a client stays shut: the supervisor opens
  an account's gate on the helper's port, and each client's gate admits
  connections only while the account's gate is open on the port the
  client was built for, so a client built for the old port never reaches
  whatever holds it now. TODO.md carries each. Nothing yet packages
  `kyubi-tor` beside the `kyubi` executable, where the supervisor looks
  for it, so `HelperCommand::beside_executable` is untested.
- **Tests:** the bridge against in-memory pipes and a fake opener, the
  configuration, the error mapping and the protocol lines
  (`cargo nextest run -p kyubi-tor`); the protocol examples both sides
  read (`tor/kyubi-tor/tests/protocol-v1.jsonl`); `kyubi-socks`'s
  property tests (`tor/kyubi-tor/tests/socks_properties.rs`); the leak
  harness's `tor` run through the supervisor with the fake helper; and
  the end-to-end `tor` tier, where an account logs in through the real
  helper on a private Tor network
  ([testing-and-automation.md](testing-and-automation.md#a-private-tor-network)).

**Which network the helper joins.** A shipping helper joins the public
Tor network with arti's built-in authorities and fallbacks: it has no
argument or file that names another. The end-to-end harness builds it
with the `test-network` feature, which adds `--test-network <file>` and
refuses to start without it, and starts it through `kyubi-net`'s
`helper-override` feature (D45). Neither feature is in a shipping build.

### The SOCKS5 subset

`kyubi-socks` (in `tor/`, Verus) parses a fixed subset of SOCKS5
([RFC 1928](https://www.rfc-editor.org/rfc/rfc1928)) with
username/password authentication
([RFC 1929](https://www.rfc-editor.org/rfc/rfc1929)) and maps
credentials to slots. `kyubi-tor` does the I/O around it. **Proposed.**

| Step | Accepted | Otherwise |
|---|---|---|
| Greeting | `VER = 5`, a method list containing `X'02'` (username/password) | Reply method `X'FF'` and close |
| Subnegotiation | `VER = 1`, `ULEN` 1-255, `UNAME`, `PLEN` 1-255, `PASSWD` | |
| Credential check | The pair matches a registered slot. Comparison is constant time against every registered pair | `STATUS` non-zero and close, as RFC 1929 requires |
| Request | `VER = 5`, `CMD = X'01'` (CONNECT), `RSV = 0`; `ATYP` `X'03'` (domain name), `X'01'` (IPv4) or `X'04'` (IPv6) | Reply `X'07'` (command not supported) for BIND and UDP ASSOCIATE, `X'08'` (address type not supported) otherwise |
| Destination pin | Only for a slot registered with kind `per_destination`: the first accepted request's host (the domain name, or the IP literal) becomes the slot's pinned host, and every later request must name the same host | Reply `X'02'` (connection not allowed by ruleset) and close |
| Connect | `connect_with_prefs((host, port), &prefs)` on the slot's isolated client, then `tokio::io::copy_bidirectional`, flushing arti's buffered writes | Reply `X'04'` (host unreachable) or `X'01'` (general failure) |

Each phase has a read deadline of 10 s and a connection cap per slot
(proposed: 256). Unauthenticated connections are closed without detail.

Properties to prove, stated fully in [verification.md](verification.md):
the parser never reads past a declared length or the input buffer; a
connection is produced only for a pair present in the credential map;
and the only commands that can produce one are CONNECT with the three
address types above. The destination pin adds a fourth property, SX-9 in
verification.md since 2026-12-01: a per-destination slot never produces
a connection to a host other than its pinned one. `tor-socksproto` is
not used: it is arti's least stable layer, and the subset is small
enough to prove.

### Isolation between accounts over Tor

- Each account's slot maps to its own `TorClient::isolated_client()`.
  Its handles "share internal state and configuration", and their
  streams never share circuits
  ([arti-client 0.48 docs](https://docs.rs/arti-client/0.48.0/arti_client/struct.TorClient.html)).
  Each account therefore uses different circuits and exits (D6,
  **decided**).
- One `TorClient` means one guard set for every account. The guard
  already sees the user's address, so separate guards would add
  exposure, not unlinkability. That isolated handles share the guard set
  was checked in arti-client and tor-circmgr 0.48.0 on 2026-12-01: every
  handle holds the one client's `CircMgr`, built with its one
  `GuardMgr`, and guard selection takes no isolation input
  ([Q35](open-questions.md#settled-by-a-test-or-prototype), answered).
  They share the channel manager too, so two accounts' circuits through
  the same guard may share one TLS connection to it (inferred).
- `tor-external` gives each account its own random SOCKS credentials
  too. C tor isolates streams by SOCKS authentication by default
  (`IsolateSOCKSAuth`, "On by default", checked in the
  [tor manual](https://gitlab.torproject.org/tpo/core/tor/-/raw/main/doc/man/tor.1.txt)).
  arti's own SOCKS proxy isolates by SOCKS authentication as well
  ([research/tor-privacy.md](research/tor-privacy.md#22-how-the-socks-bridge-works)).
  The same manual says the flag can be turned off per `SocksPort` with
  `NoIsolateSOCKSAuth`. kyubi cannot see the external tor's
  configuration, so under `tor-external` D6's "no two accounts share a
  circuit" holds only if that port keeps the default. The settings view
  says so. D6 states the rule without that condition.
- One-off destinations, such as client-side URL preview fetches if they
  are ever enabled, use an **isolated slot** per (account, destination
  host), never an account's slot. That each third-party destination gets
  its own isolation is decided by D16; the slot mechanism is
  **proposed**. Each isolated slot is its own reqwest client with its
  own random SOCKS credentials, registered with the helper by
  `add_client` with kind `per_destination` under `tor` and passed to the
  user's Tor under `tor-external`. Separate credentials give separate
  circuits under both policies, and a separate client shares no
  connection pool or TLS session ticket with the account or with another
  destination. A redirect to another host is refused on such a client
  ([Redirects](#the-one-http-client-constructor)), because following it
  would carry the second host's request on the first host's circuit.
  `isolate_every_stream()` is not used: its docs warn about cost and say
  it adds no privacy.
- Circuits do not stop timing correlation. Accounts that must not be
  linked belong in separate profiles (D134): only an activated profile's
  accounts connect. Within a profile, an account starts after an
  independent random delay only where `privacy.timing.within_profile` is
  on (up to `privacy.timing.startup_delay_max_secs`, default 30), each
  computed in `kyubi-core` from a random seed the shell supplies.
  Receipts and typing go only from the focused panel's account. No
  action fans out to several accounts at once unless the user asks, and
  then with jitter. These rules apply under every network policy,
  because colluding homeservers can correlate without Tor.
- The same holds for every event that would bring all accounts back at
  once, not only for startup and user actions (**proposed**): a helper
  restart ([Restart](#restart)), resume from sleep, and a change of
  network. After each, `kyubi-core` computes a fresh, independent delay
  per account from a new seed, and each account reconnects after its
  own. For a helper restart that delay is `gate_open_delay`, within the
  startup delay's bounds ([Restart](#restart), step 4); the other two
  have no function yet. D11's text names only startup and user actions.
  `SyncService`'s offline mode is not used under this rule
  ([Q72](open-questions.md#settled-by-a-test-or-prototype), answered
  2026-12-07). Verus can check how each delay is computed from its seed
  and bound; that the seeds are independent is the shell's job and is
  tested, not verified.
- **Key-pool timing (D46, D11).** The local key pool sends nothing of
  its own. With `security.encryption.backup_download` at its default
  `once`, a pooled decryption never fetches from the decrypting
  account's backup at the moment the user reads as another account
  ([accounts-and-crypto.md](accounts-and-crypto.md#backups-and-their-download)).
  D12's bulk-share delay (`BULK_SHARE_DELAY_MIN_SECS`,
  `BULK_SHARE_DELAY_MAX_SECS`) and the batching window that TM-8 bounded
  are withdrawn with the copy. The one request a pooled decryption can
  still queue was accepted on 2026-12-02
  ([Q121](open-questions.md#for-the-user)). The requesting account's own
  read ([D114](architecture.md#decision-records), proposed;
  [Q379](open-questions.md#for-the-user), open) can queue that account's
  first `m.room_key_request` for a row's session. One change that lets
  several accounts be read (the pool turned on, a profile mate
  registered) starts their reads one account at a time, on the core's
  `fan_out_schedule` with gaps of one to five seconds
  ([Q378](open-questions.md#for-the-user)), counted from one start.
  Reads that keys or a lag start for one account go at once. A request
  queued this way leaves at the account's next sync request, which the
  account's own sync loop times, not the pool (inferred from matrix-sdk
  0.20.0 `sliding_sync/mod.rs` L612–650 and L712–722, read on
  2026-12-19).

### DNS

- Tor policies use `socks5h`. reqwest maps that scheme to proxy-side
  resolution, so no host name is resolved locally
  ([research/tor-privacy.md](research/tor-privacy.md#1-three-findings-that-block-the-design),
  finding 1.3). The helper resolves through Tor: `connect_with_prefs`
  takes host names so that resolution happens on the Tor side.
- For `tor`, the proxy URL's own host is the IP literal `127.0.0.1`,
  never `localhost`, so not even the proxy address goes through the
  system resolver. For `tor-external` and `proxy` the host is
  user-supplied. kyubi accepts an IP literal there without a warning. A
  host name is resolved by the system resolver, and the settings view
  says so (**proposed**).
- A `tor-external` endpoint, or a `proxy` endpoint with an `http` or
  `socks5h` URL, that is not a loopback address gets a warning
  (**proposed**). An `https` proxy URL encrypts the hop and gets none.
  The hop to it is not encrypted by Tor: SOCKS5 `CONNECT` carries the
  homeserver's host name, RFC 1929 sends the SOCKS user name and
  password in clear, and an `http` proxy sees the `CONNECT` line and a
  Basic `Proxy-Authorization` header. Anyone on the local network then
  learns which homeserver each account uses (inferred from the
  protocols). An endpoint filled in by Tails or Whonix detection is
  exempt.
- `socks5://` without the `h` resolves locally and is refused
  everywhere.
- The `ToSocketAddrs`, `lookup_host` and `hickory` paths are disallowed
  outside `kyubi-net`. reqwest's `hickory-dns` feature stays off.

### Onion homeservers

- The helper enables `onion-service-client` and `vanguards` (lite mode
  is arti's default). `allow_onion_addrs` defaults to `true`, and kyubi
  also sets
  `StreamPrefs::connect_to_onion_services(BoolOrAuto::Explicit(true))`
  on every slot.
- `http://` is accepted only when the host ends in `.onion`. Every other
  homeserver must use `https://`.
- An onion host written with trailing dots, `name.onion.`, is refused
  under every policy, because C tor would hand it to an exit relay as an
  ordinary name ([D822](architecture.md#decision-records); proved as
  [NP-10](verification.md#account-policy-and-accepted-urls) on
  2026-12-23, tested in `kyubi-matrix`'s `tests/policy.rs`).
- Such an account can only use `tor` or `tor-external`, and nothing
  falls back to the clear web (fail-closed rule 4).
- The versions check and password login work end to end against an
  `http://….onion` homeserver through the `kyubi-tor` helper, under the
  production rule (tested on a private Tor network and, once, on the
  public Tor network, both on 2026-12-02). `.well-known` discovery over
  an onion server name is not exercised yet: **partly answered,
  [Q14](open-questions.md#settled-by-a-test-or-prototype)**.
- Federation between an onion homeserver and others is the server's
  concern.

### Bridges and pluggable transports

- Bridge lines are set in `network.tor.bridges` (application scope, a
  list of strings, default empty). They are applied through arti's
  `BridgesConfig`, which needs the `bridge-client` feature. The settings
  UI states that bridge lines are stored in a plain-text settings file.
- Pluggable transports need `pt-client`. arti does not ship transport
  binaries such as lyrebird (obfs4) or snowflake, and kyubi bundles none
  either ([D41](architecture.md#decision-records), from
  [Q30](open-questions.md#for-the-user)). The user supplies paths in
  `network.tor.transports` (application scope, a map from transport name
  to executable path, default empty).
- A `blocked()` bootstrap status links to these settings.

### Login without leaving Tor

matrix-sdk sends all of its own OAuth and QR-login traffic through the
`kyubi-net` client it was given: during login, the onboarding attempt's
throwaway slot ([Network policies](#network-policies)). The leak is the
**system browser**: for OAuth (MSC3861) and legacy SSO, the
authorization page opens outside Tor, from the user's real address and
with the browser's User-Agent. MAS derives a device name from that
User-Agent, such as "Element on Safari for macOS"
([research/matrix-sdk.md](research/matrix-sdk.md#6-device-display-names-privacy)).

*Built, 2026-12-22 ([D311](architecture.md#decision-records)):* logins
by single sign-on and OAuth, with points 1, 2, 4 and 6 below; the QR
code of point 1, QR login (3) and the clearing of a device's name (5)
are not built ([TODO.md](../TODO.md)). The other policies differ from
Tor's in one thing: the form also has a button that opens the page in
the system's browser, after a warning under `proxy` that the browser
does not use the proxy (AA-7). The link can be copied and the final
address pasted back under every policy.

For accounts with a Tor policy (**proposed**):

1. kyubi never opens the system browser by itself. It shows the
   authorization URL with "Copy", a QR code, and the instruction to open
   it in Tor Browser. When another local account has already logged in
   through a browser, the view also advises "New Identity" in Tor
   Browser first, so the two logins share no cookies or circuit
   ([Linkage between local accounts](#linkage-between-local-accounts)).
2. A loopback redirect does not reach kyubi from Tor Browser. Tor
   Browser sends `localhost` and `127.0.0.1` through its Tor proxy, and
   tor refuses to connect to an internal address
   ([Q36](open-questions.md#settled-by-a-test-or-prototype), answered
   from source on 2026-12-01, not tested). kyubi therefore accepts the
   final redirect URL pasted back into the login view and passes it to
   `OAuth::finish_login`, which takes a URL or a query string. For a Tor
   account this is the only route, so the login view asks for it from
   the start rather than as a fallback.
3. **QR login** is offered first when the homeserver supports it:
   `oauth().login_with_qr_code(..)`. The user scans with a device that
   is already logged in. The rendezvous traffic goes through the
   onboarding attempt's throwaway slot, like the rest of the login
   ([Network policies](#network-policies)). MSC4108 is still open and
   MSC4388 was accepted on 2026-11-18
   ([research/matrix-sdk.md](research/matrix-sdk.md#5-authentication-verified-source)).
4. Password login (legacy) stays available. It never leaves the client.
5. After any OAuth login, kyubi clears the device name the authorization
   server derived from the browser, where the server allows it
   (**decided**, D23). kyubi sets no name of its own in its place.
   Whether any server allows clearing is
   **open, [Q12](open-questions.md#settled-by-a-test-or-prototype)**:
   Synapse cannot reset a name to none, and `""` is stored and
   distinctive
   ([User-Agent and device display names](#user-agent-and-device-display-names)).
   Where clearing is impossible, the derived name stays unless the user
   types one. The registered `ClientMetadata` carries no `client_name`
   ([OAuth client metadata](#oauth-client-metadata)).
6. **`ClientMetadata` never sets `logo_uri` (decided, D23).** MAS's
   consent page renders `logo_uri` as an `<img src>` in the user's
   browser, and MAS requires it to be on the `client_uri` host. A logo
   would make every OAuth login fetch an image from kyubi's project
   host, from the browser, outside Tor: that host would see the user's
   real address, the time and the browser's User-Agent (checked in MAS
   `main` on 2026-11-28,
   [research/privacy-fingerprinting.md](research/privacy-fingerprinting.md#ip-leak-oauth-logo_uri-is-fetched-by-the-system-browser-outside-tor)).
   `policy_uri` and `tos_uri` are links the user may click, not fetches.
   They are sent only if a server requires one (D23), and then point to
   a real document on the `client_uri` host. The rest of the metadata is
   in [OAuth client metadata](#oauth-client-metadata).

### Calls

No calls module exists in the first release. This section states what
one must do if it is ever written, and it is the calls module's
third-party egress review in advance
([Third-party egress review](#third-party-egress-review)). Facts come
from
[research/privacy-third-party-egress.md](research/privacy-third-party-egress.md#5-calls)
unless marked.

**Why calls leak the real address.** WebRTC gathers ICE candidates and
sends them to the other side: to the peer in a legacy 1:1 call (in
`m.call.invite` and `m.call.candidates` events, which in an unencrypted
room every server in the room also receives), or to the SFU in a
MatrixRTC call. There are three kinds:

- *host* candidates: the machine's LAN addresses and its global IPv6
  addresses;
- *server-reflexive* candidates: the public address a STUN server saw;
- *relay* candidates: the TURN server's address.

RFC 8828 ([text](https://www.rfc-editor.org/rfc/rfc8828.txt)) states the
consequences: a split-tunnel VPN reveals "the ISP public address over
which the VPN is running", NAT reveals private addresses, and behind a
proxy "STUN checks will bypass the proxy and reveal the public IP". An
IPv4-only tunnel also leaves IPv6 host and server-reflexive candidates
exposed (inferred). Tor carries only TCP streams and a limited set of
DNS requests, and UDP over Tor (proposal 339) is accepted but not
implemented
([proposal 339](https://spec.torproject.org/proposals/339-udp-over-tor.html)).

**Requirements on any calls module.** Requirement 1's rule is decided:
D6 forbids any request outside the SOCKS path, and D16 forbids UDP under
the Tor policies. Its two mechanisms and requirements 2 to 7 are
**proposed**.

1. **Never on Tor accounts.** For `tor` and `tor-external` the module is
   inactive. Two mechanisms enforce this:
   - The gate's *server* check includes the account's network policy, so
     a module whose `Gate::transport` is `MediaOutsideHttp` or `Webview`
     is inactive on these accounts
     ([features-and-mscs.md](features-and-mscs.md)).
   - A [derived policy value](configuration.md#derived-policy-values)
     pins `privacy.third_parties.calls = false` for every context of
     such an account. No settings file can turn calls on there, and the
     settings UI shows the toggle as managed by kyubi ("this account
     uses Tor") instead of offering a switch that does nothing.

   The egress decision also refuses UDP for these policies, whatever the
   gate says ([The egress decision](#the-egress-decision)).

2. **Relay-only ICE, fixed.** The ICE transport policy is relay, so only
   relay candidates are signalled: no host candidates, no
   server-reflexive candidates, and so no LAN or IPv6 address reaches
   the peer or SFU. There is no setting for `NoHost` or `All`. The
   module does not ship until a test shows relay-only works
   ([Q77](open-questions.md#settled-by-a-test-or-prototype)).

3. **TURN over TLS or TCP only.** kyubi supplies the ICE server list
   itself, keeping only `turns:` URIs and `turn:` URIs with
   `transport=tcp` from `/voip/turnServer` or the SFU. That no UDP relay
   allocation is then made is inferred, not tested. Which URIs survive
   is a `kyubi-core::egress` function over the parsed URI list (D15);
   the shell parses the URIs and hands the result to libwebrtc. The
   function is `ice_kept` ([EG-22](verification.md#ice-servers),
   specified 2026-12-07). It reads `turns` over UDP, which is DTLS, as
   ruled out by this requirement's heading and drops it too.

4. **No IPv6 or link-local gathering, and no adapter enumeration.**
   libwebrtc's port allocator enumerates every interface unless
   `PORTALLOCATOR_DISABLE_ADAPTER_ENUMERATION` is set, so under split
   tunnelling the TURN operator might still see the ISP address
   ([Q77](open-questions.md#settled-by-a-test-or-prototype)).

5. **Transports through `kyubi-net`.** LiveKit's signalling WebSocket
   and its HTTP requests (including the region fetch) go through
   injected transports built on the account's `kyubi-net` client. The
   OS, OS version and device model that LiveKit's signalling adds are
   removed ([Q80](open-questions.md#waiting-on-upstream)).

6. **The UI names the media server** (the SFU's homeserver, which may
   belong to another user's server) before the user joins.

7. **No webview.** Element Call is a web application, so embedding it
   needs a webview, which has its own network stack, DNS, WebRTC,
   cookies and fingerprint (inferred in the research record). kyubi
   embeds no webview, so Element Call is never loaded.

**What today's crates allow.** `libwebrtc` 0.4.2, as LiveKit's Rust SDK
uses it, exposes four ICE settings: `ice_servers`,
`continual_gathering_policy`, `ice_transport_type` (`Relay`, `NoHost` or
`All`) and `enable_sctp_snap`. `livekit` 0.12.1 keeps a caller-set
`Relay`, and caller-supplied `ice_servers` replace the server's list. So
requirements 2 and 3 are possible with these crates. Requirement 4 needs
a patched `webrtc-sys`, because the native settings for IPv6, link-local
networks, the TCP candidate policy and adapter enumeration are not
reachable from Rust. Requirement 5 needs `livekit` built with
`default-features = false`, because its default `native` feature brings
its own reqwest 0.12 client and a WebSocket that honours only
`HTTP(S)_PROXY`. Its transport hooks are process-wide, so one injected
transport must pick the account from the call. The OS fields need a
patch or a fork (Q80). Whether forced relay works against LiveKit's
built-in TURN is Q77.

**Sockets `kyubi-net` cannot supply (proposed; needs a decision
record).** LiveKit's signalling and HTTP can be injected, but its media
cannot. libwebrtc opens the TURN and media sockets itself, and resolves
TURN host names through its socket factory's resolver, which is system
DNS. libwebrtc at m150 has no proxy sockets, and webrtc-sys exposes no
`PacketSocketFactory` or resolver to replace
([research/privacy-third-party-egress.md](research/privacy-third-party-egress.md#findings-that-change-the-design),
finding 3, and §5). Three rules therefore stand against any calls module
as written:

- fail-closed rule 5, that only `kyubi-net` opens sockets or resolves
  names;
- review item 2, under which a dependency with its own transport that
  cannot be given one built on `kyubi-net` blocks the feature;
- D16's requirement that the feature's requests go through `kyubi-net`
  under the account's network policy.

On `direct`, the route libwebrtc takes is the one the policy names (no
proxy), so the leak is the local DNS lookup of the TURN host and the
loss of the capability check per socket. The proposal is a narrow
exception: libwebrtc's sockets on `direct` accounts only, listed as rows
15 and 17, with the egress decision's permit required to create the peer
connection rather than each socket. On `proxy`, media cannot follow the
proxy at all, so offering calls there would contradict D16's requirement
outright; the owner decided on 2026-12-03 that `proxy` accounts never
get calls ([D48](architecture.md#decision-records), Q19). The `direct`
exception needs a record that amends D16 and fail-closed rule 5, as D19
did for the automation socket (an exception D25 keeps). Until one
exists, review item 2 blocks the calls module.

**Calls are out of scope until that record is accepted (proposed).** No
calls module is designed further, and `privacy.third_parties.calls` has
no value that turns calls on, until
[architecture.md](architecture.md#decision-records) holds an accepted
record for the libwebrtc exception. The record this document proposes
would say:

- libwebrtc may open its own TURN and media sockets, and resolve TURN
  host names through system DNS, only for an account whose network
  policy is `direct`;
- the egress decision's permit is required to create each peer
  connection, and it names the TURN servers that connection may use;
- ICE is relay-only, as in the table below, and the module does not ship
  before [Q77](open-questions.md#settled-by-a-test-or-prototype)'s test;
- `tor`, `tor-external` and `proxy` accounts never get calls (D6, D16,
  [D48](architecture.md#decision-records));
- IPv6 on `direct` accounts follows the OS's routing
  ([Real-address leaks behind a VPN or Tor](#real-address-leaks-behind-a-vpn-or-tor)),
  so the module binds to IPv4 when the opt-in IPv4-only setting is on
  ([D43](architecture.md#decision-records), from
  [Q104](open-questions.md#for-the-user)).

**By network policy.**

| Policy | Calls |
|---|---|
| `tor`, `tor-external` | Never (requirement 1) |
| `proxy` | Never: WebRTC does not go through the proxy, so the TURN or SFU operator would see the real address ([D48](architecture.md#decision-records), Q19) |
| `direct` | Off by default. Always relay-only; the module does not ship before Q77's test shows relay-only works, and needs the libwebrtc socket exception above |

### Tails and Whonix

Both systems route everything through a system Tor and block direct
connections. Running the embedded helper there would be Tor over Tor.
**Proposed** detection at startup, controlled by
`network.tor.detect_environment` (default `true`):

| System | Marker | SOCKS endpoint | Evidence |
|---|---|---|---|
| Whonix-Workstation | `/usr/share/anon-ws-base-files/workstation` (also `/usr/share/whonix/marker`) | `127.0.0.1:9050` | Marker files from the [Whonix application guide](https://www.whonix.org/wiki/Dev/Project_friendly_applications_best_practices). The guide offers SOCKS as a Unix socket in `TOR_SOCKS_IPC_PATH`, which reqwest cannot use as a SOCKS proxy. That `127.0.0.1:9050` works there is inferred from the same page's example |
| Tails | `/etc/amnesia/version` | `127.0.0.1:9050` | Third-party code and forum answers only; not checked against Tails documentation |
| Any system | `TOR_SOCKS_HOST`, `TOR_SOCKS_PORT` environment variables | as given | A Tor Browser convention, inferred and not checked |

The environment variables in the last row are not proxy settings in the
sense of [Network policies](#network-policies). Detection only pre-fills
the visible endpoint field of a new `tor-external` account at
onboarding. It never changes the route of an existing account.

The shell checks the marker files and variables, which is I/O, and hands
`kyubi-core` the result as an enum. Whether that result counts is the
core's as well: `policy_check` takes the resolved
`network.tor.detect_environment` beside it and reads a plain system
while the setting is off
([NP-9](verification.md#account-policy-and-accepted-urls), specified
2026-12-07), as the derived policy value below already does. When Tails
or Whonix is detected:

- `network.tor.required = true` is added to the `policy` scope as a
  [derived policy value](configuration.md#derived-policy-values)
  ([Network policies](#network-policies)).
- New accounts default to `tor-external` with the detected endpoint.
- The `tor` policy is refused, because it would mean Tor over Tor.
- Per-account random SOCKS credentials still isolate accounts (Whonix
  asks applications to set a SOCKS user name for this reason).
- No Secret Service may exist, so the
  [passphrase fallback](#passphrase-fallback) applies.

## Matrix leak controls

Each control names its setting key, or says "fixed" with the reason
there is no setting. The [Defaults](#defaults) table collects them.

**Device display name (D23, decided).** The spec says "The display names
of devices are publicly visible. Clients should consider advising the
user of this"
([spec v1.19, device management](https://spec.matrix.org/v1.19/client-server-api/#device-management)).

- Password and SSO logins send no `initial_device_display_name`.
  matrix-sdk sends none unless it is set, so the device has no name, as
  with other SDK clients that set none.
- Dehydrated devices get no name of kyubi's own: kyubi passes `None` to
  `create`, and the SDK falls back to its constant "Dehydrated device",
  the name every matrix-sdk client's dehydrated device gets
  ([accounts-and-crypto.md](accounts-and-crypto.md#dehydrated-devices)).
- After an OAuth login, kyubi clears the name the authorization server
  derived from the browser where the server allows it, and otherwise
  leaves it; whether any server allows it is
  [Q12](open-questions.md#settled-by-a-test-or-prototype). kyubi never
  sends `""` by itself, which Synapse stores and returns to key queries.
  The user may ask for it, to take an old name away: the dialog says
  first that a blank name can be told from none
  ([D545](architecture.md#decision-records)).
- The setting is `accounts.names.device` (account scope, default none).
  With no value, kyubi sends no name.
- The rename view offers two ways to set one. The first is a name from
  the **verified generator** in `kyubi-core`, proposed as
  `<word>-<word>` from two fixed lists of 256 lowercase ASCII words,
  with no `kyubi-` prefix: a prefix would put kyubi's name on the wire.
  The second is a typed name. Both are shown with the spec's warning
  that device names are public, and kyubi sets a name only after the
  user has seen it.
- Words from kyubi's published lists remain recognisable to anyone who
  has the lists, so a generated name still hints at kyubi. The view says
  so (**proposed**); the generator is for users who prefer that hint to
  the browser-derived name or to no name.
- The generator's only input is random indices. The Verus proof is to
  show that every output belongs to the finite set the lists define,
  uses only `[a-z-]` and fits in 64 bytes, so no PII can flow into it.
- Typed names pass through a checker in `kyubi-core`, also to be proved.
  It flags the name if it contains any string from a caller-supplied
  list: the MXID localpart, the server name, the OS host name and the OS
  user name, compared case-insensitively over ASCII. The caller collects
  that list locally and never sends it anywhere.
- Whether a typed name is sent at all is the core's decision too
  ([verification.md §5](verification.md#5-device-name-generator), DN-9
  to DN-17), asked since 2026-12-26: never an empty name as a typed one,
  a flagged name only when the user confirmed that very name after the
  dialog showed it flagged, and nothing before the user went on past the
  warning. Nor is a name of white space alone sent, or one of more than
  64 bytes ([Q261](open-questions.md#for-the-user)).
- Taking a name away is a separate act with its own question (D545,
  DN-18 to DN-21).
- The specifications are in [verification.md](verification.md).
- Q69 chose this over naming kyubi; the comparison is in
  [User-Agent and device display names](#user-agent-and-device-display-names).

**User-Agent and headers (D23, decided).**
`User-Agent: matrix-rust-sdk`, exactly the value matrix-sdk 0.21.0 sends
when it builds its own HTTP client, set on the reqwest builder because
`http_client()` bypasses the SDK's default
([The one HTTP client constructor](#the-one-http-client-constructor)).
It is fixed, with no setting, because a configurable User-Agent becomes
a fingerprint: a user who changed it would stand out from the population
D23 hides kyubi in. No `Accept-Language` header is sent: reqwest 0.13.5
adds none by default (checked). `Referer` is disabled. The full header
set is in [HTTP headers](#http-headers).

**URL previews.** The spec advises clients to "consider avoiding this
endpoint for URLs posted in encrypted rooms".

- `privacy.url_previews.server` (room scope, default `false`) controls
  homeserver-generated previews through
  `/_matrix/client/v1/media/preview_url`. In encrypted rooms they are
  never requested, whatever the setting says (fixed). The decision to
  request one is a `kyubi-core` function of the resolved setting and the
  room's encryption state: `kyubi_core::egress::preview_requested`
  ([EG-23](verification.md#previews-and-media), specified 2026-12-07),
  which also requests none while the room's encryption is not known or
  the setting could not be read. A link in an event that came encrypted
  gets none in any room, which the function does not take yet
  ([Q385](open-questions.md#for-the-user)). Nothing calls it yet.
- `privacy.url_previews.client_fetch` (account scope, default `false`)
  is the client fetching pages itself. It is not in the first release.
  If it is added, it goes over the account's network policy, with a
  fresh isolation token per destination under Tor. It fetches only when
  the sender asks for a preview in the composer, and the result is
  bundled into the sent event (MSC4095), so recipients never fetch.
  Nothing is fetched on receive: a fetch on receive would tell whoever
  posted a unique URL when, and from which address, the user read it
  ([research/privacy-third-party-egress.md](research/privacy-third-party-egress.md#2-url-previews)).
- `privacy.url_previews.render_bundled` (room scope, default `true`)
  renders previews the sender bundled into the event (MSC4095, if its
  feature module exists; see
  [features-and-mscs.md](features-and-mscs.md)). Rendering contacts no
  third party. Their images are `mxc://` media and follow
  `privacy.media.autoload`.

**Media and avatars (fixed route).**

- Media is fetched only through authenticated media endpoints (spec
  v1.11; frozen in v1.12), through the account's own
  `matrix_sdk::Client`, and never with `?access_token=`. The homeserver
  fetches remote media, so remote servers see the homeserver.
- Authenticated media may answer with a 307 or 308 redirect to a CDN.
  reqwest strips `Authorization` and `Cookie` on cross-host redirects,
  and `Proxy::all` covers the CDN host as well
  ([research/tor-privacy.md](research/tor-privacy.md#3-fail-closed-network-policy)).
- Bytes are decrypted where needed and handed to GPUI as
  `ImageSource::Image` or `Render`, never as a URL
  ([research/gpui.md](research/gpui.md#6-text-input-ime-rich-text-images-v)).
- Matrix `formatted_body` HTML is converted by kyubi's sanitizer into
  its own span model. An HTML parser library produces the node tree, and
  `kyubi-core` decides what survives it
  ([ui-and-keyboard.md](ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model)).
  A remote `<img src="https://…">` is dropped, and `mxc://` images
  follow the autoload setting. The HTML is never passed to
  gpui-component's HTML or Markdown renderer, which could call `img()`
  with a URL.
- `privacy.media.autoload` (room scope, values `never`, `joined`, `all`,
  default `joined`). With `joined`, media and avatars in invites, room
  previews and the room directory wait until the user joins or clicks.
  Whether one item loads is a `kyubi-core` function of the resolved
  value, the account's membership and the user's click:
  `kyubi_core::egress::media_loads`
  ([EG-24](verification.md#previews-and-media), specified 2026-12-07).
  It also reads the homeserver's `m.media_preview_config`, so that an
  invite's avatar is held back under `all` when that says so, and a
  click always loads the item. Every avatar asks it since 2026-12-16
  ([Avatars](ui-and-keyboard.md#avatars)). In joined rooms, loading on
  render tells the server that hosts a remote item roughly when it was
  first read (see [Adversaries](#adversaries)).
  `privacy.media.autoload_other_servers` (room scope, default `true`)
  turned off holds back what other servers than the account's own host
  until it is clicked ([D78](architecture.md#decision-records)).
- `privacy.media.share_downloads` (profile scope, default `false`, since
  2027-01-02, [D1205](architecture.md#decision-records)) lets an account
  use an encrypted file that another account of its profile has
  downloaded already. It adds no request and takes one away, and that is
  what it can give away: the homeserver sees that the account never
  fetched a file it was sent. Off, each account fetches all it shows, as
  if it were alone.
- Images in messages load as previews since 2026-12-22 (egress review
  under D16: [D190](architecture.md#decision-records); inventory row 3).
  Each asks `media_loads` for the file it would fetch, which for an
  encrypted image may be the sender's thumbnail, on another server than
  the image. For an unencrypted image the homeserver is asked for its
  800 by 600 thumbnail, whatever the window's size, so the request says
  nothing of the display. An encrypted image or thumbnail is fetched
  whole; a sender who declares a false size, or none, can make kyubi
  download a large one where autoload allows it, since the SDK reads the
  body before kyubi can measure it
  ([Q355](open-questions.md#for-the-user)). A click satisfies the media
  settings, and never lifts the limit of 64 MiB, or of what the user set
  instead, 256 MiB at most ([D1202](architecture.md#decision-records)).
- When a room's timeline is first opened, kyubi asks the homeserver once
  for the room's members (`/members`, the SDK's `fetch_members`, since
  2026-12-16), so that a sender shows under their name and not their
  Matrix ID. The homeserver already knows who they are, and that this
  account reads the room.
- Opening the composer's menu of people (`@`, or `tab` on a word) asks
  the homeserver for the room's members where the account's store does
  not hold them all (`Room::members`, since 2026-12-22,
  [D410](architecture.md#decision-records)), as the members view does.
  It tells the homeserver at most that this account is about to look
  somebody up in the room; what is typed is matched locally and never
  sent.

**Mentions.** Since 2026-12-22 a message names the people it mentions by
user ID, in `m.mentions` and in a `matrix.to` link in `formatted_body`
([D410](architecture.md#decision-records)); in an encrypted room both
are encrypted with it. Every text and every attachment carries
`m.mentions`, empty where it mentions nobody, as the specification asks
([user and room mentions](https://spec.matrix.org/v1.19/client-server-api/#user-and-room-mentions)).
The account itself is never listed. The link goes to nobody: kyubi
writes it and opens no address for it. Since 2026-12-23 a message to
several rooms does the same in each of them
([D236](architecture.md#decision-records)), so a room can learn the user
ID of somebody who is not in it, or the address of another room. The
person who sends it put that mention in.

A reply also mentions the person it answers, unless its bell is off; a
sticker that is a reply does so since 2026-12-26
([D695](architecture.md#decision-records)).

**Read receipts.** Private receipts (`m.read.private`, spec v1.4:
servers "MUST NOT send" them to others) are the default.
`privacy.activity.read_receipts` (room scope, default `private`) says
otherwise: `public` lets the people in the room see how far the account
read, and `none` sends nothing, so that the homeserver does not learn it
either ([D522](architecture.md#decision-records)). With `none` the
account's encrypted store on this computer keeps how far each room and
thread was read; other clients of the account, and a phone's
notifications, go on showing the messages as unread. The setting is read
for the room, and for the thread where the receipt is a thread's, so a
room or a `[thread]` block set to private holds for both (bugs B260,
B261). Receipts are sent only from the focused panel's account (D11), or
from a room's own account when the user marks the room read in the
inbox, where marking all lets the accounts take turns, or in the
navigator, whose selected rooms are of one account
([D431, D1022](architecture.md#decision-records)). Other people's public
receipts arrive with the sync and are drawn as their avatars
([D185](architecture.md#decision-records)), fetched like every avatar
under `privacy.media.autoload`: so an open room also fetches the avatars
of people who read and never write.

**Typing.** `privacy.activity.typing_notices` (room scope, default
`false`). When it is on, typing notices still go only from the focused
panel's account (D11). Showing who else is typing sends nothing
([D186](architecture.md#decision-records)).

**Presence.** matrix-sdk's sync presence defaults to online. kyubi calls
`Client::set_presence(PresenceState::Offline, None, false)` before the
first sync (signature checked on
[docs.rs](https://docs.rs/matrix-sdk/0.20.0/matrix_sdk/struct.Client.html)).
`privacy.presence.publish` (account scope, default `false`) opts in.

**Timezone.** The `m.tz` profile field (spec v1.16) is never published
unless the user sets `privacy.profile.publish_timezone` (account scope,
`replace`, default `false`). The merge kind is `replace`, as
[configuration.md](configuration.md#initial-registry-outline) registers
it, like `privacy.presence.publish`, so one account can opt in under an
application-wide `false`. The setting still has a safety order (`false`
is the safe end), so an untrusted layer could only tighten it, and with
max scope `account` no space or condition block reaches it. kyubi never
reads the OS timezone to fill it. The owner decided on 2026-12-03 to
keep it an opt-in setting rather than a fixed "never"
([Q68](open-questions.md#for-the-user)). Other ways content reveals the
timezone are in
[Timezone in content](#timezone-in-content).

**Identity servers.** `privacy.identity_server.url` (account scope,
default none). The `m.identity_server` entry in `.well-known` is
ignored. No 3PID lookup and no contact upload happen by default. Binding
a 3PID is an explicit action with the server's terms shown first.

**Pushers (fixed).** A desktop client receives notifications through
sync, so kyubi registers no pusher and has no pusher setting in the
first release. If UnifiedPush is added later: `format: event_id_only`, a
`device_display_name` that does not name kyubi (D23), no `lang`, no
`profile_tag`.

**Analytics and crash reporting (fixed).** There are none, so there is
no setting to turn them on. Crash reports stay local
([Crash dumps](#crash-dumps)).

**Integration managers and widgets (fixed).** Never loaded. There is no
widget or integration-manager module in the first release, so no setting
exists. A future module that reaches a third party has a setting that
turns it on
([configuration.md](configuration.md#initial-registry-outline),
[D651](architecture.md#decision-records)):
`privacy.third_parties.widgets` and
`privacy.third_parties.integration_manager`, each default `false`,
`tighten-only` and tagged `third-party`, and the module's own keys under
its prefix, such as `integration_manager.url` (default none). Both
modules would reach third parties, so both pass the
[third-party egress review](#third-party-egress-review) first. Widget
state in a room renders as a notice that names the widget type and loads
nothing. An integration manager receives an OpenID token and so learns
the MXID, and a widget or Element Call runs in a webview with its own
network stack, DNS, WebRTC, cookies and fingerprint
([research/privacy-third-party-egress.md](research/privacy-third-party-egress.md#6-integration-managers-widgets-webviews),
inferred there). kyubi embeds no webview.

**Links and permalinks (proposed).** This is the confirmation policy
that [ui-and-keyboard.md](ui-and-keyboard.md) refers to for opening
links.

- `matrix:` URIs and `https://matrix.to/#/…` links are parsed locally by
  `kyubi-core`'s Matrix URI parser and opened in the app. matrix.to "is
  not meant to be interpreted as an available web service"
  ([spec v1.19 appendices](https://spec.matrix.org/v1.19/appendices/)),
  so kyubi never fetches it. Permalinks kyubi generates are text.
- **The servers in a link** that Kyubi writes say nothing of the user
  ([D1320](architecture.md#decision-records), since 2027-01-01): they
  are those of the room's addresses, then of its most powerful member
  and those with the most members, without the user's own. Where there
  is no other, Kyubi asks first (`privacy.links.own_server`). The
  servers in a room's entry in a space are chosen alike, and may be the
  sender's own, whose name the entry carries. Before 2027-01-01 a copied
  link nearly always named the user's own homeservers (B1680).
- A web link opens in a browser of the user's choice, under every
  connection ([D900](architecture.md#decision-records); built
  2026-12-26). Kyubi asks in a panel that shows the full URL, unless the
  user said not to ask. A browser runs outside the account's network
  policy: the site gets the real address, the browser's fingerprint and
  the time of the click. The panel says so for a `tor`, `tor-external`
  or `proxy` account, while `network.tor.required` is on and where the
  connection is not known, and marks Tor Browser alone in an account
  over Tor. Whether the link opens is the user's to say.
- **What opens unasked** is what `general.links.open_with` names, and
  only where `general.links.leave_unasked` (`never`, `proxy`, `tor`)
  covers what the link would leave behind, or in Tor Browser
  ([D902](architecture.md#decision-records)). A link whose text names
  another site, or whose address has a user name or password in it,
  always asks. "Don't ask again" gives that consent for a room or an
  account, never for a profile where the panel warned, and not while the
  connection is not known (D904).
- **The browsers** are found from what the system and the user's folders
  have registered, without starting any and without a request
  ([D901](architecture.md#decision-records)). Kyubi starts the chosen
  one with the address as one argument, never through a shell. Logs and
  snapshots have neither the address nor, but as the value of
  `general.links.browsers` in the settings editor, a browser's path. The
  settings file names the browsers in the user's list, a program added
  by hand with its path; the one used last is kept with the window's
  layout, which is sealed.
- For the page of a browser login
  ([Login without leaving Tor](#login-without-leaving-tor)) and of an
  identity reset, a `tor` or `tor-external` account gets "Copy link"
  only.
- A link to something in Kyubi, `kyubi://settings/<key>`
  ([D710](architecture.md#decision-records)), only shows the reader's
  own setting. It holds no value, account, room or action, contacts
  nothing and asks no account, so it needs no confirmation, and a click
  on one tells nobody. One that this version does not know does nothing.
  Its tooltip names the setting by its title in the reader's Kyubi and
  not by the sender's words. A key pressed out of habit, or the second
  click of a double click, does not change the setting it opened: the
  first key only says that a link did, and acts when pressed again a
  second later (component 141, KL-9 to KL-12). What is left is
  persuasion: a message can lead somebody to a setting and ask them to
  change it. Who posts such a link tells the room that they use Kyubi.
- While the pointer rests on a link to a message or a person, or the
  card of a message's links is open, Kyubi shows what the link names
  ([D713](architecture.md#decision-records)). What the account holds is
  read without a request. For the rest the account's homeserver is asked
  only where `privacy.tooltips.look_up` allows it: by default for a link
  in a message that is not encrypted, whose text the homeserver has. For
  one in an encrypted message the request would tell it what it links
  to. A link in a text that only another account could decrypt asks
  nothing. No other host is asked; a picture from another server is
  fetched by the homeserver, under the settings for media of the room it
  is known from. The name shown is the one the account's rooms know, and
  never the words of the link. A link to a person shows their user ID
  too; the sender of a linked message has a name alone, as over a reply.
  Where the homeserver may not be asked, no key is asked of the backup
  either for a message that only a link names.
- A click on a link to a person, a mention among them, opens their
  profile view ([D714](architecture.md#decision-records)), which asks
  the account's homeserver for their profile (row 53) and never starts a
  chat. When the person's server is another, it learns that somebody of
  the asking server looked, and when. Who sends a link to a user of a
  server they run can so learn that it was followed, though not by whom,
  except that a homeserver of one person gives that person away. The
  profile's other accounts ask nothing about somebody the panel's
  account knew of no shared room with when the view opened, so that such
  a click does not show that server which of its own users the reader
  is. The tooltip has the user ID before the click.
- `magnet:` links, which the spec allows in `a href`, are copied, never
  opened, because a torrent client's DHT exposes the address (inferred).
- `file:` URLs and UNC paths (`\\host\share`) are never linkified. On
  Windows, opening one can make the OS contact an attacker's host over
  SMB and offer NTLM credentials (inferred). For the same reason a file
  that a setting or a theme names is read only from a drive of this
  computer ([D1007](architecture.md#decision-records)).
- Which action a click gets (open in the app, open in a browser, ask,
  copy only, refuse) is a `kyubi-core` function of the parsed link, the
  browsers, the settings and the account's network policy (D15). The
  shell parses the URL and starts the browser.

**OS notifications.** Notification content leaves kyubi's control. On
Windows the toast payloads are kept in a per-user database,
`wpndatabase.db` (search snippet only). WinRT's
`ToastNotification.ExpiresOnReboot` and `ToastNotificationHistory`'s
`Clear()` and `Remove()` exist (checked in
[research/privacy-third-party-egress.md](research/privacy-third-party-egress.md#12-os-side-channels)).
kyubi clears its toast history on exit and when notifications are turned
off (decided, [D62](architecture.md#decision-records)). Marking toasts
to expire on reboot is an open gap: kyubi posts through GPUI's
`SystemNotification`, whose Windows code does not set `ExpiresOnReboot`
(checked in `gpui-pre-windows` 0.3.14, 2026-12-05; upstream wait
`gpui-notification-reboot`). Nor does it tell of a toast that was
dismissed or has expired, so its record here stays (upstream wait
`gpui-notification-dismissed`). *Built (2026-12-05):* each window's
notifier posts what `kyubi_core::notify::decide_notification` returns
([TODO.md](../TODO.md), desktop notifications), and kyubi clears its
toast history with `ToastNotificationHistory::ClearWithId` on exit and
after a settings write leaves `notifications.messages.enabled` off. A
notification's tag names the window and the event by interned numbers.
To post at all, GPUI needs the process's identity: on Windows it sets
the process's AppUserModelID to `Kyubi` and writes
`HKCU\Software\Classes\AppUserModelId\Kyubi` with the display name, a
local entry that names kyubi
(`system_notifications.rs::register_app_user_model_id` in
`gpui-pre-windows` 0.3.14). An automation session sets no identity,
posts nothing and clears nothing
([D64](architecture.md#decision-records), proposed): its notifications
are decided and counted in the snapshot only.

**The taskbar's icon.** The badge hands the desktop one number, and the
flash one wish for attention
([D830 to D832](architecture.md#decision-records), built 2026-12-23). On
Windows and macOS they go to the taskbar and the Dock by system calls.
On Linux they are a signal on the session bus
(`com.canonical.Unity.LauncherEntry`), which every program of the user
can hear: it names `kyubi.desktop`, the number and whether the icon asks
for attention. From the number and its changes such a program learns how
many messages wait and when one arrives, but not for which account,
profile or room; it could read as much from the notifications on the
same bus. It is a local socket and nothing is fetched.
`notifications.taskbar.badge` and `notifications.taskbar.flash` at `off`
end it: the bus is not joined before there is something to show. Turning
the badge off later sends a last signal without a number. An automation
session sends nothing.

The notification path against the
[third-party egress review](#third-party-egress-review) (2026-12-05, row
25). No socket is opened by kyubi and nothing is fetched, so items 1 to
3, 6, 7, 9 to 12, 14 and 17 have nothing to check; item 2's "no other
socket" holds for kyubi's code, while on Linux GPUI's `notify-rust`
talks to the notification daemon over the D-Bus session bus, a local
socket. Item 4: the operating system, and whatever it forwards
notifications to (a phone through KDE Connect or Phone Link, inferred),
learns what the notification shows: by default "New message" and the
account's user ID (since 2026-12-17,
[D96](architecture.md#decision-records); its label before, and still the
labels where several accounts share the notification), more only where
the settings allow it: the sender at `sender`, the message text at
`full`, and the room's name with `notifications.details.show_room` on.
At `full` that includes the decrypted text of encrypted messages, unless
`notifications.details.show_encrypted_text` is off
([D503](architecture.md#decision-records), reviewed again 2026-12-23):
text that the homeserver cannot read is then in the hands of the
operating system and of whatever it forwards notifications to. The text
counts as encrypted where the message came encrypted, whatever the
room's state says (NT-11). Item 5: row 25. Item 8: nothing is handed to
the OS to fetch; there is no image path. Item 13: the text is the core's
answer; no local time or file name is added. Item 15: Windows' toast
database (cleared as above), the registry entry above, a notification
daemon's own history on Linux (GNOME keeps one; inferred) and
Notification Center's database on macOS (inferred). Item 16: the
settings editor names the operating system as the receiver in the
descriptions of `notifications.details.content`,
`notifications.details.show_encrypted_text` and
`notifications.details.show_room`, and says that it can keep
notifications and pass them on. Turning one of them off does not take
back what was shown before; turning notifications off does, on Windows
(item 15).

- `notifications.details.content` (room scope, values `generic`,
  `sender`, `full`, default `generic`). `generic` shows "New message"
  and the account's user ID, with no sender and no body;
  `notifications.details.show_account` off leaves the user ID out.
  Whether a notification is shown, and its text, are computed in
  `kyubi-core` (D15); the shell hands the result to the OS.
- `notifications.details.show_encrypted_text` (room scope, default
  `true`). Whether `full` shows the text of encrypted messages; off,
  their notifications name the sender and say "New message". It reveals
  nothing under the defaults, since only `full` shows any text.
- `notifications.details.show_room` (room scope, default `false`).
  Whether the title names the room, by its `m.room.name` alone, at every
  level.
- `notifications.details.images` (room scope, default `false`). Showing
  an avatar would mean writing a decrypted image file for the OS to
  read. It does nothing yet, since GPUI's notifications take no image
  (upstream wait `gpui-notification-image`).
- The OS is never handed a URL to fetch.

**Settings sync.** Off by default. Application-scope settings are never
synced. Its account-data type sits in kyubi's own namespace
([Q18](open-questions.md#for-the-user)), so turning it on tells the
homeserver the client's name; D23 keeps it off by default for that
reason, and the dialog that turns it on says so. See
[configuration.md](configuration.md).

**Kyubi's own protocol identifiers (D23, decided).** By default kyubi
sends no kyubi-specific event type, account-data type or unstable
identifier. A feature that needs one is off by default, and turning it
on says in the UI that the homeserver will learn the client's name.

## Egress inventory

D16 (**decided**) requires that every way kyubi sends data off the
machine is listed here, and that whether a request may leave, and by
which route, is a `kyubi-core` decision. This section is that list. The
rows' routes and defaults are **proposed** unless a row names the
decision record behind it. Facts come from
[research/privacy-third-party-egress.md](research/privacy-third-party-egress.md)
unless another source is linked.

### The egress decision

Every connection that goes through a `kyubi-net` client is covered by
one `kyubi-core` function in `kyubi-core::egress`, whose answer is an
`EgressPermit` that `kyubi-net` requires to build or use a client (D16,
**decided**). The shell converts the request into plain data, calls the
function and carries out its answer. It never routes on its own
judgement.

**Where it is asked (proposed).** matrix-sdk calls reqwest directly, so
`kyubi-net` never sees matrix-sdk's individual requests. The decision is
therefore asked at three points:

- **When a client is built.** `make_http_client` asks for the route of
  the account's homeserver traffic (account slot, throwaway slot, proxy
  or direct) and builds the client with that route and nothing else. For
  matrix-sdk traffic the guarantee is the route: every request the
  client makes, to whatever host, takes it. Hosts that discovery or
  OAuth metadata name (a delegated homeserver, an issuer) get no
  separate class decision.
- **On every redirect hop,** through the client's
  [redirect policy](#the-one-http-client-constructor), which sees the
  next URL.
- **On every request kyubi's own code makes** for a feature (previews,
  GIFs, map tiles, policy servers), through `kyubi-net`'s request
  functions, which ask before building or picking an isolated slot.

A `connector_layer` cannot be a fourth point. reqwest 0.13.5 passes
layers the destination as `connect::sealed::Unnameable`, whose `Uri`
field is private to the module and has no accessor (checked in
`src/connect.rs` on 2026-11-29), so a layer can gate connections, as
fail-closed rule 7 does, but cannot see where they go.

The function's other decisions over plain data (D15): which ICE server
URIs a calls module keeps ([Calls](#calls)), and which isolated slot a
destination maps to. The shell generates the slot's random credentials,
because randomness is I/O. Both are specified since 2026-12-07, as
`ice_kept` and `isolated_slot`
([EG-21 and EG-22](verification.md#isolated-slots)); the second comes
with the rule for when `kyubi-net` asks, adds a slot to its list and
removes one.

The function governs only connections through `kyubi-net`. Traffic made
by the `kyubi-tor` helper, the user's Tor, libwebrtc, the browser, other
programs or the OS is in the inventory with its own rule (rows 5 to 9,
15, 17, 24 to 28 and 30), but it is not put to this function. The
helper's connections to the Tor network follow D5 and D6. The OS's are
either prevented by not delegating to it or out of scope.

- **Inputs** (D16): the account's network policy, the destination class,
  the transport (TCP or UDP), the settings in force for the context, and
  the stage: onboarding before an account exists (discovery and login),
  or a running account. One more input is proposed: whether the request
  follows an explicit user action.

- **Destination classes** (D16): the account's homeserver; another
  homeserver reached through it; a third party; the operating system.

- **Answer**: refuse, or an `EgressPermit` (D16) for one route. The
  routes are proposed:
  - *account slot*: the account's own SOCKS credentials, under `tor` and
    `tor-external`;
  - *isolated slot*: a reqwest client and random SOCKS credentials of
    its own for one (account, destination host), under `tor` and
    `tor-external`, discarded with `remove_client` when the feature's
    view that needed it closes
    ([Isolation between accounts over Tor](#isolation-between-accounts-over-tor));
  - *throwaway slot*: credentials used for one onboarding attempt
    (discovery and login) and then discarded;
  - *proxy*: the user's proxy, for `proxy` accounts;
  - *direct*: no proxy, for `direct` accounts.

  The `EgressPermit` is a capability token in D15's sense: the shell
  cannot forge one. `kyubi-net` needs one to build a client with that
  route, and one per request or hop at the other two points, so no
  client, feature request or redirect can connect without asking. For
  matrix-sdk traffic the token gates building the client, not each
  connection the client then opens.

Properties Verus proves:

1. An account whose policy is `tor` or `tor-external` is never routed
   directly (D16, **decided**).
2. UDP is never allowed for those policies (D16, **decided**).
3. No third-party destination is reached unless its setting is on for
   that context (D16, **decided**).
4. Under `tor` and `tor-external`, a third-party destination always gets
   an isolated slot, never the account slot. D16 requires the isolation;
   proving it of the function is **proposed**.
5. A third-party destination is refused unless the request follows an
   explicit user action (**proposed**; see
   [the review](#third-party-egress-review), item 9).
6. No request is answered before the account has a network policy: the
   policy is a required input, not an optional one, so onboarding cannot
   ask before the user has chosen, and an onboarding-stage request gets
   only the throwaway slot, proxy or direct route (**proposed**).
7. A redirect hop from `https` to `http` is refused unless the next host
   ends in `.onion`, and an isolated slot never follows a hop to another
   host (**proposed** as a rule; **verified** of the core's function
   `kyubi_core::egress::redirect_hop` on 2026-12-01, as
   [EG-16 to EG-20](verification.md#redirect-hops), with the limit of
   ten hops). The proof is of the decision alone; every client built by
   `make_http_client` asks it on each hop (tested, 2026-12-02).

The properties beyond D16's three are proposals for
[verification.md](verification.md).

### The inventory

Routes use the terms above. "Outside kyubi" means the traffic is made by
another program or by the OS, so no network policy applies to it.
Status: **D-n** is decided by that record, **P** is proposed, a Q-number
is open.

| # | Path | Destination class | Transport | What it reveals, and to whom | `tor` | `tor-external` | `proxy` | `direct` | Default | Status |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | Client-Server API after login: sync, sending, keys, profile, account data, token refresh and account-management requests to the OAuth issuer, RTC transport discovery, and the server facts read again on each account's own timer (`/capabilities` only for a key a module's gate names, none in this release; [Q235](open-questions.md#for-the-user)). Since 2026-12-23 also a sliding sync request of kyubi's own for image packs under their older names, at most one in ten minutes for a room (D511). Since 2026-12-25 also one for the commands that bots describe in a room, with a second for those bots' member events where the store lacks them, at most once in ten minutes for a room (D920). Since 2026-12-26 also one for the encrypted state of the rooms that say they have it, at most once a minute for a room (D1090): the homeserver sees that this client reads such state, and which of the rooms. Since 2027-01-02 also `GET /room_keys/version` once for each key backup that comes into use, 5 to 65 seconds later and then never again for it, since the signed answer is kept sealed in the account's store; where the answer doesn't fit, it is asked once more half a minute later and again after each start; and never where the user's recovery key opened the backup's key here (D1414). The homeserver sees a request that matrix-sdk makes too, at a time when it makes none | the account's homeserver (the OAuth issuer may be another host it names) | TCP | To the homeserver: everything in [Adversaries](#adversaries). With `direct`, the real address. With `proxy`, the proxy operator sees the homeserver's host and `User-Agent: matrix-rust-sdk` (D23) in each `CONNECT` ([Fingerprinting](#fingerprinting)) | account slot | account slot | proxy | direct | on | D6 |
| 2 | Before an account exists: server discovery (`.well-known/matrix/client`, then `/versions`) and the login itself (OAuth client registration, authorization-server metadata, token exchange, QR-login rendezvous, password `/login`). After a password login the onboarding client also gives the account a cross-signing identity if it has none, before the account's client starts (since 2026-12-02): device and one-time keys, a key query for the user, the cross-signing keys with the server's password challenge answered, and their signatures. The first key backup version is created by the account's client (row 1, since 2026-12-17) ([Cross-signing bootstrap](accounts-and-crypto.md#cross-signing-bootstrap)). A login that gave another user than the one typed is logged out again, before any of that is sent (since 2026-12-17, D96), and so is one that was stopped or could not be kept, in one `/logout` (since 2026-12-22, D310) | the account's homeserver (the server name's domain, the host it delegates to, and the OAuth issuer and rendezvous server it names) | TCP | To the domain owner: an address and a time, and that someone is considering this server; then the login, whose client metadata and device name are rows 40 and 41 | throwaway slot | throwaway slot | proxy | direct | on submit, after the policy is chosen ([Onboarding](#network-policies)) | P |
| 3 | Authenticated media and avatars, including CDN redirects | the account's homeserver (and a CDN it redirects to) | TCP | Media ID and time, to the homeserver or CDN. The homeserver fetches remote media, so the remote server sees only the homeserver's address, but it learns when the homeserver first fetched each item: with autoload on, roughly when someone there first read it (inferred). Since 2026-12-22 also the previews of images in messages (D190): an unencrypted image's thumbnail, or an encrypted image's file or encrypted thumbnail, when its row is first drawn; and the whole file of a message, when the user saves it or opens it in the media viewer (D300, D301). Since 2026-12-26 also a video or sound, when the user plays it (D851): the whole file from its first byte on, by the same request, and never a part of it, so that the homeserver isn't told where the user jumps. The picture that came with a video is fetched before that, when its message is first drawn, as an image's preview is and under the same settings; so is the thumbnail that a sender put beside it. Since 2026-12-23 also a text file of at most 256 KiB, for the first lines on its card, under the same setting as an image's preview and after the same random delay (D570). Since 2026-12-23 also the thumbnails of stickers, custom emoji and custom reactions, when the row is first drawn, since 2026-12-30 also those of the custom emoji in the message a reply answers, when the line over the reply is first drawn and unless a spoiler covers them (D696), and of the pictures of image packs, when a picker or the `:` menu first draws them (D510 to D512). They are not encrypted, so the homeserver can tell which one a message in an encrypted room showed. Since 2026-12-26 also the picture on a bot's button when the button is first drawn (D923, only with `labs.bots` on), by the same settings: a small copy of one that is not encrypted, or the whole file of one that is, up to the size limits of encrypted images. Since 2026-12-26 also the whole file of an animated image, sticker or custom emoji, when it is to play: once the pointer or the selection has rested on it, as soon as it is on screen where `messages.media.animated_images` is `always`, or when the user presses play (D751). That tells the homeserver that the picture was looked at then, where a thumbnail says only that its row was drawn. Since 2026-12-23, only where the user sets `privacy.media.check_own` to `fetch`, also each picture of up to 8 MiB that the account itself sent, once, after a random wait of half a minute to five minutes, to look for metadata in it (D581): the homeserver has the file, but sees the whole of it fetched where a small copy was drawn, a habit that can help it recognise kyubi. The same downloads, one every two to ten seconds, follow when the user starts a check of the account's older pictures (`media::CheckOlderPhotos`, D584), also under `downloaded` and where media waits for a click, but not in a room that says `never` | account slot | account slot | proxy | direct | `privacy.media.autoload = joined`, `privacy.media.check_own = downloaded` | D6 |
| 4 | Server-side URL previews, `/preview_url` | the account's homeserver, which then fetches the site | TCP | The URL, to the homeserver. The site sees the homeserver's address and the timing | account slot | account slot | proxy | direct | off; never in encrypted rooms | P |
| 5 | OAuth and SSO authorization page | the operating system: the browser contacts the homeserver's authorization server | TCP, outside kyubi | The real address, the browser's User-Agent and fingerprint. MAS derives a device name from that User-Agent (row 41). With a `logo_uri`, kyubi's project host would see them too, so none is set (D23; [Login without leaving Tor](#login-without-leaving-tor)). The browser's way back is a listener on `127.0.0.1`, which any local program can reach while the form waits, and whose port nobody else can take until the login ends (D311) | never opened: copy, paste back (a QR code is not built) | as `tor` | opened in the browser after a warning that it bypasses the proxy; copy, paste back | opened in the browser; copy, paste back | when the user presses the form's button for the page; and at an identity reset whose server wants an approval ([D390](architecture.md#decision-records)): the panel shows the page's address and a press opens or copies it by the link rules | D311 (built 2026-12-22) |
| 6 | Tor bootstrap, directory, guards, bridges, pluggable transports | a third party: the Tor network | TCP; a pluggable transport may use other protocols | The real address, to the guard or bridge, by design. That Tor is in use, unless a bridge hides it. A pluggable transport reveals what its own design does, which differs per transport: snowflake, for example, also reaches a broker through a domain front, STUN servers over UDP and volunteer WebRTC proxies, and transport binaries resolve names through the system resolver (inferred; see each transport's documentation, [Q30](open-questions.md#for-the-user)) | the `kyubi-tor` helper | the user's Tor, outside kyubi | n/a | n/a | while a `tor` account runs | D5 |
| 7 | Resolving the proxy's host name | the operating system: the system resolver | DNS, outside the proxy | The proxy's host name, to the local resolver | n/a: the host is `127.0.0.1` | warning; an IP literal avoids it | warning; an IP literal avoids it | n/a | as entered | P |
| 8 | Certificate revocation and AIA fetches by the platform verifier | the operating system, contacting a CA | the OS's own stack | The real address, to the CA; with OCSP, the certificate and so the homeserver | prevented: local roots alone | prevented | prevented | allowed; prevented while `network.connections.ipv4_only` is on (EG-29) | fixed | P, [Q76](open-questions.md#settled-by-a-test-or-prototype) |
| 9 | A link of a message opened in a browser | a browser of the user's choice, or the system's program for `mailto:` and `ftp:`, contacts a third party | outside kyubi | The real address (Tor Browser: that of a Tor exit), the browser's fingerprint, the URL and the time of the click, to the site | after a panel showing the full URL and warning that only Tor Browser stays on Tor, or unasked in Tor Browser or with `general.links.leave_unasked = tor` | the same | after a panel showing the full URL and warning that the browser bypasses the proxy, or unasked with `general.links.leave_unasked` at `proxy` or `tor` | after a panel showing the full URL, or unasked where `general.links.open_with` names a browser | per click | D900, D902 |
| 10 | Permalinks: `matrix.to` and `matrix:` | none | none | Nothing: parsed locally, never fetched; a permalink `shift-y` copies is written from the store (since 2026-12-13); where the client knows no server of the room but the user's own, the member list is read from the account's homeserver first (row 1, since 2027-01-01, D1320) ([Links and permalinks](#matrix-leak-controls)) | none | none | none | none | fixed | P |
| 11 | Client-side URL previews or oEmbed | a third party | TCP | The address or exit, the full URL, the User-Agent and the time, to the site; oEmbed adds a second provider | isolated slot | isolated slot | proxy | direct | absent; if added, off and fetched only from the composer | P |
| 12 | GIF search | a third party | TCP | The query, the address or exit, view and send timing, the shared app key. Giphy also asks clients for a stable per-user `customer_id` (search snippet only) | isolated slot | isolated slot | proxy | direct | absent; a picked GIF would be re-uploaded as `mxc://`, so recipients never contact the provider | P |
| 13 | Map style and tiles, only from the homeserver's `m.tile_server` | a third party | TCP | The location shown (a high-zoom tile pins it to tens of metres, inferred) and the address or exit | isolated slot | isolated slot | proxy | direct | off; on click only; never a built-in key | P |
| 14 | Policy server discovery, `/.well-known/matrix/policy_server` (MSC4284) | a third party: the policy server's domain. It is usually run by another homeserver, but kyubi contacts it directly, not through the account's homeserver, so it is not D16's "another homeserver reached through it" | TCP | The address or exit, and interest in a room | isolated slot | isolated slot | proxy | direct | module absent ([features-and-mscs.md](features-and-mscs.md)) | P |
| 15 | Legacy 1:1 VoIP: TURN and peer media | a third party: the TURN operator and the peer | UDP or TCP, from libwebrtc's own sockets; the TURN host name through the system resolver | The real address, and LAN and IPv6 addresses through ICE candidates, to the peer and, in unencrypted rooms, every server in the room. Relay-only leaves only the TURN operator. The TURN host name, to the local resolver | refused | refused | refused ([D48](architecture.md#decision-records)) | relay-only; needs the libwebrtc socket exception ([Calls](#calls)) | module absent | P |
| 16 | MatrixRTC signalling and region fetch (LiveKit) | a third party: the SFU operator, possibly another user's homeserver | TCP (WSS, HTTPS) | The address, the JWT identity, and the OS, OS version and device model unless patched out ([Q80](open-questions.md#waiting-on-upstream)) | refused | refused | refused (D48) | injected `kyubi-net` transport | module absent | P |
| 17 | MatrixRTC media through the SFU and TURN | a third party: the SFU or TURN operator | UDP, or TCP to TURN, from libwebrtc's own sockets; the TURN host name through the system resolver | The real address; host candidates unless relay-only. The TURN host name, to the local resolver | refused | refused | refused (D48) | relay-only, always; the module waits for [Q77](open-questions.md#settled-by-a-test-or-prototype)'s test and the libwebrtc socket exception | module absent | P |
| 18 | Element Call in a webview | a third party | anything a browser does | Everything a browser reveals, including its own WebRTC candidates | never | never | never | never | no webview exists | P |
| 19 | Identity server: 3PID lookup and binding | a third party | TCP | Hashed 3PIDs, the MXID, the address or exit | isolated slot | isolated slot | proxy | direct | none configured; the `.well-known` advertisement is ignored | P |
| 20 | Push gateway | the homeserver contacts it, not kyubi | n/a | Event IDs, to the gateway | n/a | n/a | n/a | n/a | no pusher registered | P |
| 21 | Integration managers and widgets | a third party | anything a webview does | The MXID through an OpenID token, and everything a webview reveals | never | never | never | never | never loaded | P |
| 22 | Update checks | none | none | Nothing: kyubi has none. An update is a newer package that the user fetches (D826), or the OS's package manager's, outside kyubi | none | none | none | none | fixed | P |
| 23 | Crash reports and analytics | none from kyubi; the OS's crash reporter may upload | none from kyubi; the OS's reporter is outside kyubi | kyubi's own reports stay local ([Crash dumps](#crash-dumps)). The OS's reporter may send a report, with redacted panic text, to its vendor: Windows Error Reporting is excluded for the current user ([Q38](open-questions.md#settled-by-a-test-or-prototype) for administrator dumps); macOS crash sharing and Linux reporters such as apport or ABRT upload when the user's OS settings allow (inferred) | none; OS reporter outside kyubi | same | same | same | fixed | P |
| 24 | IME and on-screen keyboard cloud suggestions | the operating system, possibly its vendor's servers | outside kyubi | Possibly the text typed in the composer | outside kyubi | outside kyubi | outside kyubi | outside kyubi | unknown | [Q78](open-questions.md#settled-by-a-test-or-prototype) |
| 25 | OS side channels: notification history (desktop notifications through GPUI's `SystemNotification`, D62: Windows' toast database, a Linux notification daemon over the D-Bus session bus, macOS' Notification Center), notifications forwarded to a phone (KDE Connect, GSConnect and similar; inferred), Recall snapshots, recent-documents lists, search indexing and thumbnails of saved files, Mark-of-the-Web data, clipboard history and cloud clipboard (Windows) or Universal Clipboard (macOS; inferred) | the operating system (local; cloud features may sync it) | local, or the OS vendor's sync | Message content, file names, media URLs. Copied message text is eligible for clipboard history and cloud sync unless marked, and `privacy.clipboard.mark_messages` defaults to `false` ([Clipboard](#clipboard)) | same for every policy | same | same | same | `generic` notifications, and on Linux a body with no markup, so no sender's link or image (D321, NT-26); saved files get a Mark-of-the-Web without `HostUrl`; keeping them out of the recent documents (`FOS_DONTADDTORECENT`) is not built, since GPUI's dialog has no switch for it (D300) ([Saved files](#saved-files)); secrets always marked on the clipboard; Recall below | P |
| 26 | OS network traffic: connectivity checks, time sync, OS updates, and launch-time reputation checks (macOS Gatekeeper's Developer ID and notarization lookups, Windows SmartScreen) | the operating system | outside kyubi | The real address, and that the machine is online. Launch-time checks can tell the OS vendor, from the real address, that kyubi and `kyubi-tor` are run, even when every account uses Tor (inferred) | not prevented | not prevented | not prevented | not prevented | n/a | out of scope |
| 27 | A saved file processed by the OS or opened by another program: Explorer parsing a file's contents or icon, antivirus cloud lookups and sample submission (Microsoft Defender; inferred), a document that fetches remote content when opened (inferred) | the operating system, or another program contacting a third party | outside kyubi | The real address and the file, to whoever the file or the scanner contacts. On Windows, files such as `.library-ms` or `.url` with a UNC path can make Explorer authenticate to an attacker's SMB host over NTLM without being opened (CVE-2025-24054, patched; search snippets only) | outside kyubi; names sanitized, and opening warns that the program runs outside Tor | same | same | outside kyubi; names sanitized | names sanitized on save ([Saved files](#saved-files)) | P |
| 28 | Data directories copied off the machine (inferred): Windows roaming profiles, backups (File History, Time Machine), folders synced to a cloud | the operating system or another program | outside kyubi | Whatever the copied files show at rest ([What value-level encryption leaves visible](#what-value-level-encryption-leaves-visible)): the application's and the profiles' settings, and the sizes of the sealed `accounts.enc` and `session/windows.enc` (D32), arti state, encrypted stores. With `directories` 6.0.0, `ProjectDirs::data_dir` and `config_dir` are under the roaming AppData folder on Windows | same for every policy | same | same | same | `<data>` on Windows uses `data_local_dir`, which does not roam; `<config>` roams ([Saved files](#saved-files)). Keyring entries use `Local` persistence, so Credential Manager does not roam them ([Store encryption and the keyring](#store-encryption-and-the-keyring)) | P |
| 29 | Requests the homeserver makes to other servers on the user's behalf: joining over `via` servers a link chose or `/join --via` names (since 2026-12-23), joining a room again that the account was removed from, over servers of the members its client knows (D438, since 2026-12-26), looking up the alias of a link that a joined room claims (since 2026-12-22, bug B263), room previews and `/hierarchy` of remote rooms, remote room directories, remote profile and key queries | another homeserver reached through the account's homeserver | TCP, server to server | The account's homeserver and the time, to the remote server; a link's author can choose `via` servers to learn when it was followed | account slot | account slot | proxy | direct | joins, alias lookups, previews and directory browsing only on the user's action; key and profile queries as the protocol needs them | P |
| 30 | The automation endpoint (development builds only): actions, view models, the semantic snapshot, the redacted log, screenshots ([D25](architecture.md#decision-records), which keeps D19's rules) | a local process: `kyubi-ctl`, run by an agent or a script, which prints what it reads as JSON and writes screenshots to files. From the agent's shell it may reach the agent's model provider, a third party outside kyubi | a listening local socket opened by `kyubi-automation`, not `kyubi-net`: a named pipe admitting only the current user on Windows, a Unix socket in a `0700` directory elsewhere, `127.0.0.1` only where neither is possible. It is the one exception to fail-closed rule 5, limited to builds with the `automation` feature | What the endpoint returns, redacted by default: identifiers become automation aliases and text is redacted. Unredacted text and screenshots only when every account in the session is on the local test homeserver. Log values follow D22: names and types, values only by name, and those values are synthetic because the endpoint runs only on harness accounts ([Logs](#logs-and-the-verified-redactor)) | same for every policy | same | same | same | compiled out of release builds (the crate fails to compile without `debug_assertions`); off unless a development build is started with `--automation` (D25) on an isolated data root set through the data-root override (D26) that carries a harness file and holds no account outside its allowlist, as `kyubi-ctl launch` sets up; every connection presents the token from the owner-only discovery file | D19's rules, kept by D25; D26 |
| 31 | Route 1 (MSC4268 history sharing on invite), step 3: the inviter downloads its backed-up keys for the room (`download_room_keys_for_room`) unless it already has ([accounts-and-crypto.md](accounts-and-crypto.md#route-1-msc4268-history-sharing-on-invite)) | the inviting account's homeserver | TCP | To A's homeserver: that A fetches every backed-up key for the room just before an invite. Part of row 1, listed because it starts a share | account slot | account slot | proxy | direct | on, on every invite kyubi sends to any user, when A has a cross-signing identity and the room's current history visibility is neither `joined` nor `invited`: the SDK default, kept by D12 (below) | D12 (proposed) |
| 32 | Route 1, step 5: upload of the encrypted key bundle to the inviter's media repository (`upload_encrypted_file`) | the inviting account's homeserver | TCP | To A's homeserver: an encrypted file of the bundle's size, uploaded just before an invite. The stored file is a record that outlives the share | account slot | account slot | proxy | direct | as row 31, when the bundle is not empty | D12 (proposed) |
| 33 | Route 1, step 6: key query for the invitee's devices (`/keys/query`) | the inviting account's homeserver, which queries the invitee's homeserver over federation when that is another server (inferred) | TCP | To both homeservers: that A wants the invitee's device keys at the moment of the invite. When the invitee is another local account and the invite request then fails, rows 33 to 35 are the only link, and only the two homeservers see it | account slot | account slot | proxy | direct | as row 32 | D12 (proposed) |
| 34 | Route 1, step 6: one-time-key claim for the invitee's devices (`/keys/claim`) | as row 33 (federation inferred) | TCP | To both homeservers: that A opens Olm sessions with the invitee's devices | account slot | account slot | proxy | direct | as row 32 | D12 (proposed) |
| 35 | Route 1, step 6: the Olm-encrypted to-device message carrying the bundle's file pointer to the invitee's devices (`/sendToDevice`), sent before the invite request | the inviting account's homeserver, which delivers it to the invitee's homeserver over federation (inferred) | TCP | To both homeservers: a to-device message from A to the invitee's devices, its size and time. The content is encrypted | account slot | account slot | proxy | direct | as row 32 | D12 (proposed) |
| 36 | Route 1, accepting side: after joining, the invitee queries the inviter's keys (`/keys/query`) and downloads the bundle through authenticated media (`maybe_accept_key_bundle`) | the invitee's homeserver, which over federation reaches the inviter's homeserver for the query, and for the media fetch whichever media server the bundle's `mxc://` names, which the inviter chose (inferred) | TCP | To B's homeserver, and through federation to A's: that B accepted a bundle from A, and which upload B fetched. A fetch that fails, or is given up on after 60 s, is made again when a later bundle comes and at each start within a day of the join, so the server of the bundle can learn roughly when B's client starts (inferred). The media settings do not govern it, and its size has no bound of kyubi's ([Q342](open-questions.md#for-the-user)) | the invitee's account slot | the invitee's account slot | proxy | direct | on, when a bundle from the inviter arrived and the acceptance conditions in [accounts-and-crypto.md](accounts-and-crypto.md#route-1-msc4268-history-sharing-on-invite) hold | D12 (proposed) |
| 37 | Cross-verification of two local accounts: key query for the other account (`request_user_identity`, `/keys/query`), once in each direction ([accounts-and-crypto.md](accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)) | the verifying account's homeserver, which queries the other account's homeserver over federation when they differ (inferred) | TCP | To the verifying account's homeserver: that it wants the other account's identity now. The second direction tells the other homeserver the same about the first | account slot | account slot | proxy | direct | off: `security.encryption.cross_verify` is empty by default, a pair with a Tor account needs a second confirmation, and the second direction runs after an independent random delay (D11) | P |
| 38 | Cross-verification: upload of the user-signing signature over the other account's master key (`UserIdentity::verify`, `/keys/signatures/upload`), once in each direction | the verifying account's homeserver | TCP | To that homeserver, which stores it: a lasting record that one account vouches for the other. Other users cannot see user-signing signatures ([spec v1.19, cross-signing](https://spec.matrix.org/v1.19/client-server-api/#cross-signing)) | account slot | account slot | proxy | direct | off, as row 37 | P |
| 39 | *Withdrawn (2026-12-02).* It was the server-side backup upload of sessions D12's key share copied into another account. D46 replaced the copy with the local key pool, which writes no key into another account's store, so nothing pooled reaches a backup. Sessions an MSC4268 bundle delivers are the invitee's own keys and are backed up as row 1 | n/a | n/a | n/a | n/a | n/a | n/a | n/a | n/a | D46 |
| 40 | OAuth dynamic client registration: the client metadata kyubi registers. Part of row 2, listed because it is the one request that describes the client by default | the authorization server the homeserver names | TCP | To the authorization server's operator, and on its consent page and in its admin views: `application_type`, the loopback redirect URI and the required `client_uri`, which names kyubi: `https://tod-reynard.github.io/kyubi/`. No `client_name`, never a `logo_uri`, and `policy_uri` or `tos_uri` only if the server requires one. Byte-identical metadata makes MAS reuse one `client_id` for every kyubi install, which hides each user among kyubi users but labels the session as kyubi's. This is the residual fingerprint D23 accepts ([OAuth client metadata](#oauth-client-metadata)) | throwaway slot | throwaway slot | proxy | direct | at each OAuth login, which kyubi starts only where the server offers no single sign-on and the user agreed after a warning (AA-11) | D23, D311 |
| 41 | Device display name: `initial_device_display_name` at password or SSO `/login`, the name of a dehydrated device, and renames through `PUT /devices/{deviceId}`. Part of rows 1 and 2, listed because other users can read it | the account's homeserver, which returns the name to every local user who queries the account's keys, and over federation only if it opts in | TCP | By default no name kyubi chose: none at login, and the SDK's constant "Dehydrated device" for a dehydrated device. After an OAuth login, the name the authorization server derived (MAS: from the browser and OS) unless the server lets kyubi clear it ([Q12](open-questions.md#settled-by-a-test-or-prototype)). A name the user generates or types reaches the same audience ([Device display name](#matrix-leak-controls)) | throwaway slot at login, account slot after | throwaway slot at login, account slot after | proxy | direct | none; a name only when the user sets one after the spec's warning, and an empty one only when the user takes a name away after a question ([D545](architecture.md#decision-records)), which also reads the device (`GET /devices/{deviceId}`, three times at most) | D23, [Q12](open-questions.md#settled-by-a-test-or-prototype) |
| 42 | Interactive verification with the account's own other devices, on the user's command (since 2026-12-17): a key query for the account's own user, the request and the SAS messages as to-device messages to each device its identity has signed, then the signature uploaded and the account's secrets asked of those devices. Interactive verification with another user ([accounts-and-crypto.md](accounts-and-crypto.md#verification)): a key query for that user (`request_user_identity`, `/keys/query`); the direct room the account already shares with them, never one created for the verification: with none, the request is refused before anything else is sent (since 2026-12-13, until the wait of [D47](architecture.md#decision-records) is decided, [Q313](open-questions.md#for-the-user)), and a direct room with the user is created only by row 47's paths, a link's question or the members view's (`room::StartDm`, since 2026-12-13); an invite into that room again when the other user has left it (the SDK's `request_verification`, `/invite`); the request and the SAS messages as encrypted events in that room, with the room keys to the other user's devices as to-device messages; the upload of the user-signing signature over their master key when the SAS succeeds (`/keys/signatures/upload`); and, since 2026-12-23, one short sync request after each step of the flow, and one for a room's events from a verification message on when a room key opens one that was there before it, in any room and without the user ([D395](architecture.md#decision-records); up to nine within ten minutes for a request the SDK does not take), which tells the server that the first of those events belongs to a verification ([D394](architecture.md#decision-records)). Part of row 1, listed because it creates a lasting record between two users | the account's homeserver, which reaches the other user's homeserver over federation when that is another server (inferred) | TCP | To both homeservers: that the two users verified each other, and when. The direct room and its events outlive the verification on both servers; the signature stays on the account's homeserver, and other users cannot see it ([spec v1.19, cross-signing](https://spec.matrix.org/v1.19/client-server-api/#cross-signing)). The event contents are encrypted | account slot | account slot | proxy | direct | only on the user's request in a context, or the user's acceptance of the other user's request | P |
| 43 | Reports ([features-and-mscs.md](features-and-mscs.md#reporting)): of a room (`POST /rooms/{roomId}/report`, MSC4151), a user (`POST /users/{userId}/report`, MSC4260) or an event (`POST /rooms/{roomId}/report/{eventId}`), each with the reason the user typed, on the stable path or the unstable one the MSC names. Part of row 1, listed because the reason is the user's own text and the report is read by people | the account's homeserver alone, never the reported room's or user's server | TCP | To the homeserver and its administrators: the reporting account, the reported room, user or event, the reason as typed, and the time. They can read a reported event's content only in an unencrypted room. The reported user and the room's members are not told. Since 2026-12-26 several messages can be reported at once (D1011): one request each, with the same reason, one after the other | account slot | account slot | proxy | direct | only when the user sends the report dialog | P |
| 44 | Automatic read receipts and typing notices ([ui-and-keyboard.md](ui-and-keyboard.md#focus-rules)): `POST /rooms/{roomId}/receipt/{type}/{eventId}` (also for what another account of the profile has read, always private and after a random wait, where `notifications.messages.read_together` is `private`, which it is not by default, [D1249](architecture.md#decision-records); `m.read.private` by default, `m.read` where `privacy.activity.read_receipts` is `public`, and no request at all where it is `none` or cannot be read (D522); unthreaded, `main` or a thread root, D61), the `m.marked_unread` room account data the SDK clears when it marks a room read, and `PUT /rooms/{roomId}/typing/{userId}` while `privacy.activity.typing_notices` is on. Part of row 1, listed because each tells when the user read or typed, and only the focused panel's account may send them (D11). A room marked read by the user, in the inbox (D431), or with others selected in the navigator (D1022) or from its own messages (D521), sends one receipt, and one for each of its threads with a message in the inbox or a reply newer than the rest of the room, from its own account | the account's homeserver; a public receipt and a typing notice go on to the room's other servers over federation | TCP | To the homeserver: how far and when the account read each room or thread, and when it typed. A public receipt and a typing notice also to the room's members and their servers | account slot | account slot | proxy | direct | private receipts from the focused panel at its tail in an active window; no typing notices | P |
| 45 | Space edits ([features-and-mscs.md](features-and-mscs.md#spaces)): an `m.space.child` state event in the space, and only where the user ticked the add dialog's option an `m.space.parent` in the child (D81; until 2026-12-22 the SDK's `add_child_to_space` wrote it unasked). Part of row 1, listed because it links two rooms in the open, under the core's `SpaceAddPermit` (RL-22) or, for a removal, `SpaceEditPermit` (RL-15) | the account's homeserver, and the rooms' other servers over federation | TCP | To both rooms' members and servers: that the account linked or unlinked the child and the space, and the child's `via` servers, which name no server of the user's other accounts unless the room's address does (since 2027-01-01, D1320; for that the account's homeserver may be asked for the member list) | account slot | account slot | proxy | direct | only on the user's action | P |
| 46 | Attachment uploads ([Metadata in content](#metadata-in-content)): the bytes `kyubi-media`'s processing step produced, or the file as the user gave it when the step left it as it is, to the account's media repository (`POST /_matrix/media/v3/upload`, encrypted on the device first in an encrypted room), then the `m.room.message` media event with its `body`, `filename` and MIME type, through the room's send queue (matrix-sdk 0.20.1 `RoomSendQueue::send_attachment`). Part of row 1, listed because it sends new content and metadata | the account's homeserver, which federates the event and serves the media to the room's members' servers on request | TCP | To the homeserver, in every room: the upload's size, its time, and that this account sent it. In an unencrypted room also the bytes, the MIME type and the event's `body` and `filename` (the neutral name, or the original name when the user kept it), which the room's members and their servers read. In an encrypted room the event's content and the file are encrypted, but the size and timing are not. The stored file outlives a redaction of the event. A long message sent as a file (since 2026-12-23, D670) is such an upload too: `message.md` or `message.txt`, with the text's beginning and the people it mentions as the caption. The upload request carries no file name (the plain upload's `filename` query parameter is not set by matrix-sdk 0.20.0's `upload_plain_media_and_thumbnail`). Before its first upload the client asks the homeserver for its media configuration (`GET /_matrix/client/v1/media/config`, or the legacy `/_matrix/media/v3/config`, for `m.upload.size`; matrix-sdk 0.20.0 `Client::load_or_fetch_max_upload_size`), once per client. Before the send the SDK keeps a copy of the bytes in its media cache and send-queue store, under the account's store key | account slot | account slot | proxy | direct | only on the user's `Send` in the review panel, or for each room the user chose after *Send to several rooms…* there (D232); for a text, on the user's answer to the question about a long message, on `/paste`, or on sending one where `writing.long_messages.send_as_file` is `automatic` | P |
| 47 | A direct chat started from the profile view (`person::Message`, D440), or from the members view ([ui-and-keyboard.md](ui-and-keyboard.md#views), `room::StartDm`, since 2026-12-13), or from an address in the navigator's dialog (D177, since 2026-12-21), or from `/msg` (D461, since 2026-12-23): when the account has no joined direct room with the person that is shown or named, or with the member the members view opens, and the user confirms the question, or presses the dialog's "Start a chat", the SDK's `create_dm` (`createRoom` with `is_direct`, encrypted, inviting the user, and the `m.direct` account data). Part of row 1, listed because it creates a lasting record between two users | the account's homeserver, which sends the invite to the user's homeserver over federation when that is another server (inferred) | TCP | To both homeservers: that the account opened a direct room with the user, and when; the user sees the invite. The room outlives the chat on both servers | account slot | account slot | proxy | direct | only when the user confirms the profile view's, the members view's or `/msg`'s question, or presses the navigator dialog's "Start a chat" | P |
| 48 | *Removed 2026-12-26* ([D852](architecture.md#decision-records)): the user's ffmpeg, which no build ever ran | – | – | – | – | – | – | – | – | D852 |
| 49 | A room or a space created from the navigator's dialog ([D177](architecture.md#decision-records), since 2026-12-21): matrix-sdk 0.20.1's `Client::create_room` (`POST /_matrix/client/v3/createRoom`) with the name the user typed, the `private_chat` preset, visibility `private`, `m.room.encryption` in the initial state unless the user turned it off, and for a space its type and power level 100 to send messages. Where the user chose to encrypt the room's name and topic ([D1093](architecture.md#decision-records)) the request has no name; it follows as an encrypted state event through `state_writes`, with the room keys that go to the account's own devices. No invitation, address, topic or room version. Not retried by itself. Part of row 1, listed because it sends new content and creates a lasting record | the account's homeserver; other servers only once someone there is invited | TCP | To the homeserver: that the account created a room or a space, when, and its name, unless the user had it encrypted. Whoever joins later, and their servers, read the name and who created it | account slot | account slot | proxy | direct | only when the user presses the dialog's button | P |
| 50 | Accepting an invitation ([D280](architecture.md#decision-records), listed since 2026-12-22): matrix-sdk 0.20.1's `Client::join_room_by_id` (`POST /_matrix/client/v3/rooms/{roomId}/join`), without a reason, repeated for at most two minutes while the homeserver answers with a fault of its own. Joining over `via` servers is row 29's. So is a `/join` of several rooms, before which the address of each room it names by one is looked up (since 2026-12-25, B690). Part of row 1, listed because it makes the account a member. After it the client may fetch the history bundle its inviter shared (row 3's media path) and, for a direct chat, write `m.direct` | the account's homeserver, which joins through the servers in the room when it is not in it yet | TCP | To the homeserver, and to every server and member of the room: the account's user ID, display name and avatar URL, and when it joined | account slot | account slot | proxy | direct | only when the user accepts the invitation | P |
| 51 | Declining an invitation, leaving a room and withdrawing a request to join ([D280, D281](architecture.md#decision-records), since 2026-12-22): for a room whose create event the client holds and that names no predecessor, where the user gives no reason, matrix-sdk 0.21.0's `Room::leave` (`POST /_matrix/client/v3/rooms/{roomId}/leave`, and for a declined invitation also `/forget` and perhaps `m.direct`); for any other room, for each of several rooms that `/leave` names (since 2026-12-23, D681) or that are selected in the navigator (since 2026-12-26, D1020), and with a reason (D463, since 2026-12-23), that one `/leave` request alone, with the reason as it was typed. The reason `/join --reason` gives goes with row 29's join in the same way, and every server and member of the room can read it. A request is repeated for at most two minutes while the homeserver answers with a fault of its own. Before a leave question the client asks for the room's member list (`GET /members`) unless it holds it. Part of row 1, listed because it cannot be taken back | the account's homeserver, which tells the room's other servers | TCP | To the homeserver, and to the room's servers and members: that the account left or declined, when, and the reason typed, also in an encrypted room. The inviter sees that an invitation was declined | account slot | account slot | proxy | direct | only when the user presses Decline, Withdraw, or Leave in the question | P |
| 52 | Acts on people in a room ([D470](architecture.md#decision-records), since 2026-12-22): an invitation, a removal, a ban, its lifting, and a power level (`POST /_matrix/client/v3/rooms/{roomId}/invite`, `/kick`, `/ban`, `/unban`, and `PUT /state/m.room.power_levels`), each after `GET /state` of the person's membership and, for a power level, of the room's power levels, so that the core judges what holds now, and once more after an invitation with the room's history that failed, to know whether it arrived (since 2026-12-25); the other acts are judged by the power levels the client holds, and the homeserver has the last word. An invitation into an encrypted room whose history its members may read first shares the keys of the earlier messages, as row 1's invitations do, unless the user chose to invite without; where such an invitation has a reason, a second `/invite` with the reason follows it (D463, since 2026-12-23), and so it does after the invite dialog's. One request after another, waiting as long as a 429 asks. Part of row 1, listed because others see it and some of it cannot be taken back | the account's homeserver, which tells the room's other servers | TCP | To the homeserver, the room's servers and its members: who did what to whom, when, and the reason typed | account slot | account slot | proxy | direct | only when the user acts on somebody, and after the question where the core asks one | P |
| 53 | The profile of a person whose profile view the user opens ([D440, D441](architecture.md#decision-records), since 2026-12-22; from a link to them too, D714, since 2026-12-26): matrix-sdk 0.20.1's `Account::fetch_user_profile_of` (`GET /_matrix/client/v3/profile/{userId}`). The SDK repeats it a few times on a fault, within one minute. The answer is not written to disk. The picture and the banner it names go through row 3 under `privacy.media.autoload` | the account's homeserver, which asks the person's own server when that is another | TCP | To the homeserver: whom the user looks at, and when. To the person's server: that somebody of the asking server looked, by the request's time and origin | account slot | account slot | proxy | direct | only when the user opens the view or presses Refresh; never when a saved window comes back | P |
| 54 | The rooms the account and that person are both in (D441, since 2026-12-22): `GET /_matrix/client/v1/mutual_rooms`, or the path MSC2666 had before Matrix 1.19, at most 20 pages of it within one minute, only where the homeserver offers it, and never for the account's own user. Since 2026-12-23 ([D442](architecture.md#decision-records)) every other account of the window's profile asks its own homeserver the same, each at a turn of its own, 1 to 5 seconds after another (D332), and only while it is syncing; since 2026-12-26 ([D714](architecture.md#decision-records)) not about somebody whom the view's own account had not met when it opened, until the user presses *Refresh*. Since 2027-01-01 ([D1204](architecture.md#decision-records)) the other accounts ask only when the user presses *Refresh*, unless `privacy.people.other_accounts` is `always`, which gives the rules before, or `never`. The pictures of the rooms the view lists are fetched (row 3) only through the view's own account | the account's homeserver, which answers from what it holds | TCP | To each homeserver: whom its account looks at, and when | account slot | account slot | proxy | direct | with row 53, for the other accounts too: never for a view that came back, for an account that joined the window later, or once the view is closed | P |
| 55 | The devices of that person (D441, since 2026-12-22): matrix-sdk 0.20.1's `Encryption::request_user_identity` (`POST /_matrix/client/v3/keys/query`), only for a person whose device list the account does not keep up to date by itself. Since 2026-12-23 (D442) also the same request, sent as it is and past the crypto store, through one other account of the window's profile that is on the person's homeserver, for the names of devices the view's account has none for; of its answer only the names are read. Since 2026-12-23 ([D444](architecture.md#decision-records)) also the first request, whatever the account keeps up to date, through any account of the profile that the user has block a device it does not know, once for each such act and at a turn of the account's own (D332) | the account's homeserver, which asks the person's own server when that is another; for the names, the person's homeserver alone, which is that account's too | TCP | To the homeserver and the person's server: that the account wants the person's device keys, as before a message to them | account slot | account slot | proxy | direct | the devices only when the user presses Ask for the devices; the names when they refresh the view, in the account's turn, and only where a device has no name, and with `privacy.people.other_accounts` at `always` (D1204) also when they open it or press Ask for the devices, and at `never` not at all; for a block, when the user answers that the account is to block the device | P |
| 56 | The settings of a room or a space ([D471, D472](architecture.md#decision-records), since 2026-12-22): its name, topic, encryption (since 2026-12-26 also of the name, the topic and other state, [D1093](architecture.md#decision-records)), join rule, history visibility, power levels and server access list (`PUT /_matrix/client/v3/rooms/{roomId}/state/{eventType}`), each written on top of what `GET /state` just gave, and its place in the public list (`PUT /directory/list/room/{roomId}`). While a Manage view is open, the reads of these, and the room's member list (`GET /members`) where the client does not hold it, for the servers of its members. Before a server access list is written the member list is asked for again, in each room of a space it goes to. The page for several rooms (since 2026-12-30, D1020) does the same for the rooms selected in it, without a server access list: for each room in turn it asks for its place in the public list, and for its encryption where the client does not know it, and before each edit it reads the room's power levels and the settings the user agreed to change there. For a new picture (since 2027-01-02, [D1264](architecture.md#decision-records)), once the room is found to take it, `GET /_matrix/client/v1/media/config` and `POST /_matrix/media/v3/upload` of the file the user chose, unencrypted, cleaned as an attachment is by default and at most 1024 pixels a side, without a name. For its addresses (since 2027-01-02, [D1265](architecture.md#decision-records)), `GET /_matrix/client/v3/rooms/{roomId}/aliases` with the other reads and before each try to change them, `GET /_matrix/client/v3/directory/room/{roomAlias}` for an address that is new to the room, `PUT` of the same path for one it is to get, the room's event `m.room.canonical_alias`, and `DELETE` of the path for one the user agreed to free. For its version (since 2027-01-02, [D1266](architecture.md#decision-records)), `GET /_matrix/client/v3/capabilities` with the other reads, where the client has not asked lately; before the question about an upgrade the room's member list, and that of the room that replaced it, if one did; and after the user's yes the same once more with `GET /state`, then `POST /_matrix/client/v3/rooms/{roomId}/upgrade`, once. If its answer is lost, the old room's mark is read again up to five times in two minutes. Before the invitations the old room's member list is asked for once more. The change of its spaces' lists that can follow is an edit of a space, and the invitations are row 52's. Where a room's name and topic are encrypted, its state is sent again ([D1094](architecture.md#decision-records), since 2026-12-26), encrypted and unchanged: after `GET /state` and the power levels, one state event for each value that the account can read and may change, with the member list asked for again and the room keys for the members' devices that lack them. Part of row 1, listed because others see it and some of it cannot be taken back | the account's homeserver, which tells the room's other servers | TCP | To the homeserver: that the account looks at a room's settings. To the room's servers and members: what was changed, by whom and when. An uploaded picture stays on the server after another takes its place. An address of another server that is typed here is looked up by the account's homeserver, which asks the server in it | account slot | account slot | proxy | direct | the reads when the user opens a Manage view and when the room's settings change while it is open; an edit only when the user saves, agrees to the list of changes of several rooms, or runs `/topic` or `/roomname` (D461, since 2026-12-23), which need no Manage view. State is sent again when the user turns its encryption on, chooses "Send again" or `/resendstate`, or has just invited somebody; where the room's history starts with the join, with the user's next own message there after it, for which the invited person's membership is read. A room is upgraded only after a question that says what it means. Never by itself on a join or on coming online | P |
| 90 | The order of a space on the space rail ([D940](architecture.md#decision-records), since 2026-12-25): `PUT /_matrix/client/v3/user/{userId}/rooms/{roomId}/account_data/org.matrix.msc3230.space_order`, one for each top-level space on the rail whose order differs from the shared one, one at a time for a space. The event type is Element's and is unstable. Part of row 1, listed because it says something of the user | the account's homeserver | TCP | To the homeserver, which keeps it unencrypted, and to the account's other clients: in which order the user has the spaces, and when they changed it. It can guess which top-level spaces were taken off the rail where all the others get an order at once; pinned subspaces are never sent | account slot | account slot | proxy | direct | off (`interface.navigator.share_space_order`); with it on, only when the user moves a space, with at most three more tries. A setting that cannot be read is off | D940 |
| 57 | The account's own devices ([D543](architecture.md#decision-records), since 2026-12-23): matrix-sdk 0.20.1's `Client::devices` (`GET /_matrix/client/v3/devices`), and for an account logged in by OAuth, when the user asks for the server's account page, the metadata of its authorization server (row 1's), which name the page. The answer holds the address and the time each device was last seen with; it stays in memory, and the window shows an address only on request | the account's homeserver | TCP | To the homeserver: that the user looks at the devices, and when | account slot | account slot | proxy | direct | only by the button that lists them, or Refresh | P |
| 58 | Signing other devices out and deactivating the account ([D543, D544](architecture.md#decision-records), since 2026-12-23): `POST /_matrix/client/v3/delete_devices` with the device IDs, and `POST /_matrix/client/v3/account/deactivate` with the user's choice whether the server hides the account's messages from people who join later, naming no identity server. Each goes out once, and once more with the account's password for each time the user gives it to the server's challenge. Part of row 1, listed because neither can be taken back. An OAuth account sends neither: its server's page is opened as row 5's is | the account's homeserver, which tells the other servers of the account's rooms | TCP | To the homeserver: which devices are ended, and the password. To the servers of the account's rooms: that the devices, or the account, are gone | account slot | account slot | proxy | direct | after a question; deactivation after a typed word | P |
| 59 | What an account's homeserver has of it, for the privacy dashboard ([D591](architecture.md#decision-records), since 2026-12-23): its devices (`GET /_matrix/client/v3/devices`), its own profile (`GET /profile/{userId}`) and the addresses bound to it (`GET /account/3pid`) | the account's homeserver | TCP | To the homeserver: that the account looks at its own devices, profile and bound addresses, as any client's session list does | account slot | account slot | proxy | direct | only when the user presses Check; Check all lets the accounts take turns, with D431's gaps | P |
| 60 | Taking the published time zone off the account's profile (D590, since 2026-12-23): `GET /profile/{userId}`, then `DELETE /profile/{userId}/{keyName}` for `m.tz` and for the name it had before the spec, whichever is there | the account's homeserver | TCP | To the homeserver and to whoever reads the profile: that the time zone is gone | account slot | account slot | proxy | direct | only when the user presses Remove the time zone | P |
| 61 | Which rooms the account is in, to notice a removal while kyubi was closed ([D438](architecture.md#decision-records), since 2026-12-26): `GET /_matrix/client/v3/joined_rooms`, and for each room that the client has as joined and the answer does not name, the account's own membership event (`GET /_matrix/client/v3/rooms/{roomId}/state/m.room.member/{userId}?format=event`), at most 50 one after another | the account's homeserver | TCP | To the homeserver: that a client checked its rooms after connecting, as any client may, and which rooms it still had as joined | account slot | account slot | proxy | direct | once a connection's first sync is through; again after a minute only where there was no answer, or more than 50 rooms were missing | P |
| 62 | What the homeserver says of a room the user may ask to join ([D740](architecture.md#decision-records), since 2026-12-23): its summary (`GET /_matrix/client/v1/room_summary/{roomIdOrAlias}`, with the `via` servers of the link or the space), and for an alias the room it names (`GET /directory/room/{roomAlias}`), each once and for at most 30 s | the account's homeserver, which asks the servers named where it does not know the room | TCP | To the homeserver: that the account looks at this room. To the servers it asks: that somebody of the asking server does | account slot | account slot | proxy | direct | only when the user presses Ask to join, runs `/knock`, or tried to join a room that refused them; and by itself for each room the account has asked to join and heard nothing of (D741): once after a start, 10 s after asking, 45 s after the homeserver first says the request is over, and once an hour | P |
| 63 | A request to join a room ([D740](architecture.md#decision-records), since 2026-12-23): matrix-sdk 0.20.1's `Client::knock` (`POST /_matrix/client/v3/knock/{roomId}`, with `via` servers), and with it the reason the user typed. One request, for at most two minutes; within that matrix-sdk sends it again after a 429 or a server error | the account's homeserver, which asks through a server in the room | TCP | To the homeserver, and to every server and member of the room: the account's user ID, display name and avatar URL, the reason, unencrypted, and when it asked. It stays in the room's history when the request is withdrawn | account slot | account slot | proxy | direct | only when the user agrees to the question that names all this, or gives `/knock` its `--yes` | P |
| 66 | The preview of a room the account is not in ([D730, D731](architecture.md#decision-records), since 2026-12-23): the room's summary (`GET /_matrix/client/v1/room_summary/{roomIdOrAlias}`, or the path MSC3266 had before Matrix 1.15 where the homeserver offers no later one), with the servers the link, the space or the inviter names; and only where that summary says that anyone may read the history, its messages (`GET /_matrix/client/v3/rooms/{roomId}/messages`), 20 at a time and at most five requests for one act of the user's, each under the core's `PreviewPermit` and sent once, without the SDK's retries. Nothing of the answers is written to disk. No receipt, typing notice, membership or presence goes with it. The people's pictures and the messages' media go through row 3 under the media settings that hold in that room, as from strangers in a public one, and those that load are kept as row 3's are, encrypted in the account's media store | the account's homeserver, which asks servers in the room for what it does not hold | TCP | To the homeserver: which room the user looks at, and when, before any membership says so. To a server in the room that is asked: that somebody of the asking server looked, by the request's time and origin. To nobody in the room | account slot | account slot | proxy | direct | only when the user asks for the preview (a link, a space's list, an invitation or, since 2027-01-02, a room or a space that a [change](ui-and-keyboard.md#changes-of-the-room) names, D1408), for older messages or for the newest again | P |
| 64 | Who asks to join a room the account may answer for ([D742](architecture.md#decision-records), since 2026-12-23): `GET /_matrix/client/v3/rooms/{roomId}/members?membership=knock`, for at most 60 s. The pictures it names go through row 3 under `privacy.media.autoload` | the account's homeserver, which answers from what it holds | TCP | To the homeserver: that this client reads the list; it says nothing about what the user looks at | account slot | account slot | proxy | direct | by itself: once after a start for each joined room whose join rule takes requests and where the account may let in, turn down or ban, and after a change there, at most once in ten seconds a room; and when a setting makes such a room no longer read-only; a failed read is tried again after 30 s, then after twice as long each time, up to 15 minutes | P |
| 68 | A room's history, read back for the messages a `/delete` names ([D467](architecture.md#decision-records), since 2026-12-26), or for those of people who were just removed or banned, where the user chose so in that question ([D1261](architecture.md#decision-records), since 2027-01-02): `GET /_matrix/client/v3/rooms/{roomId}/messages`, newest first, one page after another until the command's span or number is reached, 200 events in a row lie before the span, or the user stops it; where the command names people by whole user IDs only, a filter names those, so that the homeserver sends nobody else's events. Encrypted events come back encrypted and are read here. `/kick` and `/ban` with `--joined` read the room's member events in the same way, and a filter names their type ([D1262](architecture.md#decision-records), since 2027-01-02), after `GET /_matrix/client/versions` where the account has no fresh answer to that | the account's homeserver | TCP | To the homeserver: that the account reads the room's history back, how far, when and, by the filter, whose events, or that it is about who came in; a pattern stays here | account slot | account slot | proxy | direct | only when the user runs `/delete`, agrees to delete the messages of whom they remove or ban, or runs `/kick` or `/ban` with `--joined` | P |
| 69 | Deleting several messages ([D468](architecture.md#decision-records), since 2026-12-26): for each message the user selected in a timeline ([D1011](architecture.md#decision-records)) `GET /_matrix/client/v1/rooms/{roomId}/relations/{eventId}/m.replace`, a page after another, once it is deleted, for the edits that keep its text (what `/delete` found has its edits already, row 68); and `PUT /_matrix/client/v3/rooms/{roomId}/redact/{eventId}/{txnId}` for each message and each of its edits, after the room's power levels were read, one after another, waiting as long as a 429 asks. Part of row 1, listed because others see it and it cannot be taken back | the account's homeserver, which tells the room's other servers | TCP | To the homeserver, the room's servers and its members: who deleted which events, when, and the reason typed. To the homeserver alone: that the account looks for edits of what it deleted | account slot | account slot | proxy | direct | only after the question, which is that about the removal or the ban where D1261 deletes, or with `--yes` | P |
| 70 | The account's own name and picture in one room ([D469](architecture.md#decision-records), since 2026-12-26): `GET`, then `PUT /_matrix/client/v3/rooms/{roomId}/state/m.room.member/{userId}` of the account's own event; before a picture `GET /_matrix/client/v1/media/config` and `POST /_matrix/media/v3/upload` of the file the user chose, unencrypted, cleaned as an attachment is by default and at most 1024 pixels a side, without a name; for `--clear` `GET /_matrix/client/v3/profile/{userId}` of the account itself | the account's homeserver, which tells the room's other servers and gives the picture to whoever asks for it | TCP | To the homeserver, the room's servers and its members: the name or the picture, and when it was changed. An uploaded picture stays on the server after `--clear` | account slot | account slot | proxy | direct | only when the user runs `/myroomnick` or `/myroomavatar` | P |
| 71 | Old messages fetched for the search ([D893](architecture.md#decision-records), since 2026-12-26): `GET /_matrix/client/v3/rooms/{roomId}/messages`, backwards, up to 100 events each and without a filter, one request at a time for each account and 3 to 5 seconds or more apart, room after room; and `GET /_matrix/client/v3/rooms/{roomId}/context/{eventId}` with `limit=0`, where the token to go on from is missing or refused | the account's homeserver | TCP | To the homeserver: that this device reads the history of its rooms, how far, how fast and in which order, and so that the program keeps an archive. Where two accounts of one profile are on it, also that one of them leaves out rooms whose history the other reads, which can link the two ([D895](architecture.md#decision-records)). Nothing of a search | account slot | account slot | proxy | direct | `messages.search.history`: nothing before the user chose (`ask`); with `arriving` only what a sync left out since that was chosen | P |
| 87 | Giving a room's older messages to somebody already in it ([D1100](architecture.md#decision-records), since 2026-12-26), in [this order](accounts-and-crypto.md#sharing-history-with-somebody-already-in-the-room): the person's devices and identity (`POST /keys/query`), before the question and again before the keys go; their membership (`GET /rooms/{roomId}/state/m.room.member/{userId}`), where the account's own list doesn't have them as joined; the room's keys out of the account's own backup, where not all were read before; the encrypted file of keys (`upload_encrypted_file`); and its address and key to each device that may have it, encrypted (`POST /keys/claim`, `PUT /sendToDevice`) | the account's homeserver, which asks the person's homeserver and hands it the message over federation (inferred) | TCP | To both homeservers: that this account sent this person's devices something at that time. To the account's own also: an encrypted file of the bundle's size, uploaded just before, which stays there and can't be taken back, and that all backed-up keys of the room were read. Together these show it that keys were given, not which | account slot | account slot | proxy | direct | only when the user asks for it by a command or the person's menu, and all of it after the devices only once they said yes; never by itself | P |
| 92 | A list of VPN exits ([D1391](architecture.md#decision-records), since 2027-01-02): one `GET` of `https://api.mullvad.net/network/v1-beta1/socks-proxies` or `https://api.ivpn.net/v5/servers/stats`, read for at most 4 MiB and 30 s, not repeated; an answer that leads to another address is not followed | a third party: the VPN provider whose list it is | TCP, to the SOCKS5 proxy of that provider inside its own VPN (`10.64.0.1:1080` or `10.1.0.1:1080`), which resolves the host's name | To the provider's web server: one of its own exits as the address, and that somebody there reads the public list, with a User-Agent that names no program (`Mozilla/5.0`) and no cookie or token. The TLS handshake is that of every other request of kyubi's (inferred: a server that compares them could tell that it is no browser). To the VPN server the computer is connected to: that this customer asked. Should another network answer at that private address while the VPN is off, it learns the provider's host name and that somebody here wants its list | refused under `network.tor.required` | refused under `network.tor.required` | through the VPN's own proxy, whatever proxy an account has | never direct | only when the user presses the button that names the host; `network.vpn_exits.fetch_lists = "never"` refuses the press too | P |
| 88 | Getting the older messages somebody offers ([D1101](architecture.md#decision-records), since 2026-12-26): the person's devices and identity (`POST /keys/query`), then the file (`GET /_matrix/client/v1/media/download/{serverName}/{mediaId}`), read for at most 32 MiB and 300 s. A file that is fetched without a question and breaks off, or that the homeserver answers with 5xx, is asked for again every five seconds, up to five times, with the person's devices each time and only while it would still be taken so; whoever's server makes it fail sees those repeats. For an offer in an open room, its members, once, where the account has not read them, and the devices of the member who offers, once, where it knows none (`POST /keys/query`), as the SDK does by itself after a later sync. After this device accepted an invitation to a space, the devices and identity of who invited it, once (`POST /keys/query`), since what they share for the space's rooms is taken without a question ([D1107](architecture.md#decision-records)) | the account's homeserver, which over federation asks the person's homeserver, and for the file whichever server its `mxc://` names, which the person chose (inferred) | TCP | To the homeservers: that this account fetched this file, which tells the person's server that the offer was accepted, and when | account slot | account slot | proxy | direct | the devices and the file when the user accepts the offer. Without a question only what comes from the person whose invitation to a space this device accepted, for a room of that space that it joined less than a day ago by itself, and only once the user opens that room, or within an hour of the joining while it is open ([D1107](architecture.md#decision-records)); any other offer fetches nothing by itself. The members, and the devices of who offers, while a room with an offer is open. The devices of who invited the account to a space, as soon as the user accepts that | P |
| 89 | Sharing the history of a space's rooms ahead with an invitation to the space, and what came later ([D1104 to D1107](architecture.md#decision-records), since 2026-12-27), as [described here](accounts-and-crypto.md#sharing-ahead-with-a-space-invitation): before the invitation is confirmed, the identities of the people (`POST /keys/query`) and the rooms the space lists, as far as the account doesn't hold them; after it, for each ticked room, what row 87 sends, with one file for all who were invited at once. Later, for a room and a person of such an invitation, whether they are in the space and in its rooms (`GET /rooms/{roomId}/state/m.room.member/{userId}`), asked at a start of the account and after a sync that left something out, where the account doesn't know them to be in it, and for a space also whenever a sync tells of them; for more than eight such people of one room its list of members instead (`GET /rooms/{roomId}/members`); and the room's keys out of the account's own backup once somebody joined it. What had no answer is asked again after five minutes, and a message that did not arrive goes again after five minutes and then ever later, without a second upload | the account's homeserver, which asks the person's homeserver and hands it the messages over federation (inferred) | TCP | What row 87 tells, for each ticked room, up to 200; and that the people invited together fetch the same file, whom it saw invited together before. Sent when somebody joins, also that the account is online at that moment, to the person as well | account slot | account slot | proxy | direct | the rooms ticked on an invitation the user confirms, each once for a person; with "as soon as they join" or "with my next message there" chosen on it, once more for what came later; otherwise only when the user presses Share in the room's notice | P |

**Row 43's review (2026-12-03).** Reporting sends new content, the
reason, but only to the account's own homeserver, so D16 asks for its
inventory row and item 13 of the review, not the third-party items:
every request goes through the account's client, on its route; the
reason is the user's words, sent as typed and never logged, in an error
or in a snapshot; nothing leaves before the user sends the dialog, which
says who will read it; and no report goes to the reported room's or
user's server. Pinning (`m.room.pinned_events`) is a state event of row
1: it tells the room's members which events the account pinned, like any
state change it makes. An event panel (D68) asks the account's own
homeserver for an event and its context
(`GET /rooms/{roomId}/context/{eventId}`, part of row 1, through
matrix-sdk-ui's `TimelineFocus::Event`) only when the user jumps to an
event the timeline has not loaded, from a pinned entry or an "in thread"
link; it tells that homeserver which event the user looked at, as
scrolling back does, and sends no receipt. Scrolling toward the start of
its context asks the same homeserver for older events
(`GET /rooms/{roomId}/messages`, row 1), as a timeline panel does.
Opening the source panel of an encrypted row asks the account's own
homeserver for that one event as it was sent
(`GET /rooms/{roomId}/event/{eventId}`, row 1,
`kyubi_matrix::account::actor`'s `fetch_sent_event`, D136), to show the
`m.room.encrypted` event beside the decrypted one: it tells that
homeserver which event the user inspected and when, and sends no
receipt. Nothing else asks, and an ask that failed is made again only
when the panel is opened again; the request is retried briefly
(`RequestConfig::short_retry`). A reply on screen whose replied-to
message neither the timeline nor the device holds asks the account's own
homeserver for that one message (the same request, row 1,
`kyubi_matrix::account::quotes`, D690), once, in its account's turn of
the queue for older messages (D332): it tells that homeserver that a
reply to the message was on screen at about that time, which loading
pages of messages does not say ([Q980](open-questions.md#for-the-user)),
and sends no receipt. The members view asks the account's own homeserver
for a room's members (`GET /rooms/{roomId}/members`, part of row 1,
through `Room::members`, or for a room with more than 10,000 members by
`kyubi_matrix::account::members` itself, without those who left, D972)
when the store does not hold them all, as with lazy-loaded members, only
when the user opens the view; when they refresh it, or have acted on
members of a room whose list is open (D470), it asks whatever the store
holds. A Manage view (row 56) asks in the same way when it opens, and
again before a server access list is saved. The composer's menu of
people asks as the member list does when it opens (D410), and a slash
command that names people by a pattern asks for the members of each room
it acts in, whatever the store holds (D461). While the view is open, a
member or power-levels event the account's sync brings for the room
makes the list be read again from the store alone
(`Room::members_no_sync`), which sends nothing. Opening a member's
direct room reads the account's `m.direct` data the client holds and
sends nothing; it creates no room. Reporting a member from it is row
43's user report.

Row 46 also covers, since 2026-12-22, what the event declares about an
attachment: its size and, of a picture, its width and height, measured
from the bytes uploaded ([D290](architecture.md#decision-records)).

Row 46 also covers, since 2027-01-02, the small picture that goes with
an SVG sent at original quality
([D1375](architecture.md#decision-records)): a second upload right
before the SVG's, encrypted with a key of its own in an encrypted room,
and named in the event's `info` with its size, width and height. To the
homeserver two uploads of such sizes say that a picture with a thumbnail
was sent. An SVG declares the size it gives itself. Row 3's fetch of an
image's preview covers the file of an `m.file` that claims to be an SVG
([D1376](architecture.md#decision-records)).

Row 46 also covers, since 2026-12-23, a file sent to several rooms
([D232](architecture.md#decision-records)). Each room has its own upload
through its own account's client and under its own permit, with a key of
its own where the room is encrypted. The bytes are the same in every
one, so whoever reads two of them in unencrypted rooms can tell they are
the same file, and a homeserver that takes two encrypted ones sees the
same size at about the same time. Where that links two accounts, the
question says so before anything is sent
([D230](architecture.md#decision-records)).

Row 3 also covers, since 2026-12-22, the whole file of a message the
user forwards to another room, which the account that shows it fetches
through `kyubi_matrix::account::downloads::fetch` as it does one the
user saves ([D252](architecture.md#decision-records)).

Row 46 also covers, since 2027-01-02, a message that forwards an
encrypted file as it is, where
`privacy.attachments.forward_without_copying` is on for both rooms
([D1372](architecture.md#decision-records)). It uploads nothing: the
event, encrypted as any in that room, names the address and the key of
the file the account received. The room's members learn from the address
which server the file was first uploaded to, and those who are in both
rooms that it is the same file. The homeserver reads none of that in the
event, but sees the members of both rooms fetch one address. Without the
setting, which is off by default, each forward is an upload of its own.

**Rows 31 to 38 can link two local accounts.** Every request in them
goes to the sending account's own homeserver, so under D16 each needs
only its inventory row and not the third-party review; no third party is
contacted. The rows exist so that the linkage is written down where the
egress decision's routes are, and each request takes the account's route
like row 1. Route 1 stays on by default: matrix-sdk 0.20.0's
`ClientBuilder` sets `enable_share_history_on_invite: true` (builder
`mod.rs` L181, checked on 2026-11-29), and D12 keeps that default. The
order of the requests in rows 31 to 35 is that of `share_room_history`
in the same release (`shared_room_history.rs` L71 to L127, checked on
2026-11-29), and row 36 follows `maybe_accept_key_bundle` in the same
file (L218 to L270, checked on 2026-11-29). Rows 31 to 36 run on every
invite; they link two local accounts only when the invitee is one. An
invite always publishes the link between the two user IDs in room state,
and the invite dialog says so when the invitee is another local account.
Cross-verification stays off until the user opts in for the pair. Row 39
is withdrawn (D46). The local key pool adds no row: it decrypts inside
the other account's client and sends nothing of its own. Two own-device
key requests it can make come earlier are part of row 1:

- the decrypting account's, which that account's client sends for the
  session anyway ([Q121](open-questions.md#for-the-user), accepted
  2026-12-02);
- the requesting account's, when its own read of a row
  ([D114](architecture.md#decision-records), proposed;
  [Q379](open-questions.md#for-the-user), open) fails for want of the
  key and that account's client had stored no request for the session.
  The SDK stores one only when one was made, which needs a verified own
  device at that moment, so this is the account's first request for the
  session when its decryption at sync could not make one
  (matrix-sdk-crypto 0.20.0 `machine/mod.rs` L2513–2527,
  `gossiping/machine.rs` L797–818). The request goes to the account's
  own homeserver and names the room and the session in clear.

Both can be queued in one instant for one session: the asker asks a
candidate straight after the requester's own read, and a candidate that
holds the session only from a later message index queues its own request
when it fails. The two requests name the same session and leave at the
next sync request of each account, which each account's sync loop times
(inferred, as in the key-pool timing note under
[Isolation between accounts over Tor](#isolation-between-accounts-over-tor)).
A homeserver that holds both accounts links the two requests by the
session ID however far apart they leave; an observer of the traffic
alone sees each account's sync requests, whose times the sync loops set.
A stagger between the read and the ask would hold up the pooled answer
without making the two harder to link for either, so none is added.
Whether the own read and its request are accepted at all is Q379. The
backup downloads of `security.encryption.backup_download` (the whole
backup once after recovery and, with `once-and-per-message`, fetches of
single keys for the undecryptable rows of the account's own, none for an
hour once the backup had no key for their session; under either value
also the one fetch the user asks for by hand, D773) are part of row 1.

Recall (row 25) honours the capture-exclusion flag. Microsoft's
*Manage Recall* page says that with `WDA_EXCLUDEFROMCAPTURE` "the window
content won't show up in Recall or any other screenshot application"
(checked in the research record). With the default on Windows,
`privacy.screen_capture.exclude = true` (D42), kyubi's window stays out
of Recall snapshots ([Screen capture](#screen-capture)); a user who
turns it off is in them.

<a id="saved-files"></a>**Saved files and data directories (proposed;
saving is built since 2026-12-22,
[D300](architecture.md#decision-records)).** The sender chooses an
inbound file's name and extension, so the save dialog never takes them
as given:

- The save dialog pre-fills the name
  `kyubi_core::attachment::saved_name` answers for the type sniffed from
  the file's bytes and the offered name (D15,
  [AT-33 to AT-41](verification.md#17-attachment-decisions)). An
  extension the type is known by stays, and any other name gets the
  type's own after it. A type kyubi does not know keeps only an
  extension from a list of data that opening does not run, and gets
  `.bin` otherwise. So no name ends in one that a system runs or
  interprets (`.exe`, `.lnk`, `.url`, `.desktop`), nor one a browser
  runs the scripts of (`.html`, `.svg`). A name that begins with a full
  stop always gets one more extension, since a program reads such a file
  by its name when it starts. No name begins with a space or holds a
  percent sign, since Windows' dialog drops the one and reads the other
  as an environment variable ([D302](architecture.md#decision-records)).
  The user may type another name. Which extensions the lists hold is
  [Q335](open-questions.md#for-the-user).
- On Windows, saved files get a `Zone.Identifier` stream with `ZoneId=3`
  and no `HostUrl`, and on macOS the quarantine attribute with no
  address, so SmartScreen, Office Protected View and Gatekeeper still
  treat them as downloaded, while the media URL is not written to disk
  (inferred; that the marks are written is tested on each system). Linux
  has no such mark. A disk that cannot hold it still gets the file, and
  nothing is said ([D304](architecture.md#decision-records)). The status
  line warns of a file that a disk with room for the mark holds without
  it.
- The file is written beside the chosen place and takes its name last. A
  save that fails leaves no part of it and an earlier file as it was.
- What was fetched to be saved is not added to the media cache. kyubi
  keeps no saved path but the last folder, in memory, and logs none. The
  system's own dialog and its recent documents do (row 25).
- If kyubi offers to open a saved file with its default program, a Tor
  account's confirmation says that the program runs outside Tor and may
  fetch remote content.
- On Windows, `<data>` is `ProjectDirs::data_local_dir`, not `data_dir`,
  because `data_dir` is under the roaming AppData folder (checked in the
  `directories` 6.0.0 source on 2026-11-29). Until 2026-12-23 it was
  `data_dir` all the same (B621); a start moves what is there out of it
  ([D792](architecture.md#decision-records)). `<config>` stays in
  `config_dir`, which roams; settings files key rooms by room ID, which
  D32 keeps plain ([Q22](open-questions.md#for-the-user)). Backups and
  cloud-synced folders are the user's choice and outside kyubi.
- `--data-root <dir>` puts `<config>`, `<data>` and `<cache>` inside one
  directory the user names ([D26](architecture.md#decision-records),
  accepted). Release builds accept only the flag, never
  `KYUBI_DATA_ROOT`, so no environment variable can redirect them or
  plant a configuration, and they show a visible "portable data root"
  indicator while the override is in effect. Development builds also
  read `KYUBI_DATA_ROOT`. The fixture credential store in place of the
  OS keyring and the harness's `http://` homeservers apply only in
  development builds, under an override that carries a harness file.
  Which directories are used is a `kyubi-core` decision over the
  platform defaults, the flag, the environment value where allowed, and
  the build kind (D15, D26).

### Rows with a code path

The rows that kyubi's own code carries out today, and the functions that
do it (**built**, M4, 2026-12-01). `crates/kyubi-e2e/tests/inventory.rs`
checks that each function named here exists, that the two shipping
client constructors are named, and that every exception to the
disallowed-path lints is a sanctioned site
([implementation/rust.md](implementation/rust.md#sanctioned-sites)).
Rows not listed have no code yet. Rows 31 to 38 and 41 to 43 travel
inside row 1's client, so their requests are matrix-sdk's own calls on
it.

| Row | Code path |
|---|---|
| 1 | `kyubi_matrix::account::build_client` and the private `kyubi_matrix::account::build_client_telling` it shares with `login_password`, `kyubi_net::make_http_client`, `kyubi_matrix::account::actor::start`; and `kyubi_matrix::account::removal::sign_out` (since 2026-12-07: the actor's `SignOut` command calls the SDK's logout on the account's own client, which is the matrix-auth `/logout` or, for an OAuth session, token revocation at the account's OAuth issuer, row 1's account-management destination); and `kyubi_matrix::account::image_packs::request` (since 2026-12-23: the image packs under their older names, at most once in ten minutes for a room, D511); and `kyubi_matrix::account::bots::request` (since 2026-12-25: the commands bots describe in a room and the member events of those bots, at most once in ten minutes for a room, D920); and `kyubi_matrix::account::encrypted_state::request` (since 2026-12-26: the encrypted state of rooms that have it, at most once a minute for a room, D1090); and `kyubi_matrix::account::missed::ask` (since 2026-12-23: a room's older messages where a sync answer was cut short, one room at a time, without the user opening it, so the homeserver sees that the client was running and asked, D432); and `kyubi_matrix::account::identity_reset::ask_own_user` and `ask_and_sign` (since 2026-12-23: a `/keys/query` for the account's own user 5 seconds after it came online, and up to two for a device that reads as unverified and could sign itself, with the signature's upload if the server lacks it, D393, D396) |
| 2 | `kyubi_matrix::account::adding::start` (every login of the app, since 2026-12-22) and `kyubi_matrix::account::login_password` (the tests' and probes'), through `kyubi_matrix::account::login::onboard`, `kyubi_matrix::account::login::password`, `kyubi_matrix::account::login::publish` and `kyubi_matrix::account::login::browser_page`; `kyubi_matrix::account::build_client` |
| 1 | `kyubi_matrix::account::look::step` (since 2026-12-23: once after an account's first sync, older messages of its rooms that may hold an unread one, one request at a time, at most 50 rooms and 3 requests each, and more in one room when the user asks, D434), and `kyubi_matrix::account::links::reach` (since 2026-12-23: older messages of a room or a thread the user opened at a message, at most 10 pages, D435), and `kyubi_matrix::account::network_members::fetch` (since 2026-12-29: `GET /rooms/{roomId}/members` for joined rooms whose member list the account does not hold whole, when the user asks for them on the network map, one room after another with a pause between, each through one account and the accounts in turn after `fan_out_schedule`'s gaps; a task that goes on when the map is closed, D1071, D1270) |
| 3 | `kyubi_matrix::account::build_client` (media travels on the account's client); since 2026-12-22 also `kyubi_matrix::account::downloads::fetch` (a file the user saves, D300) and `kyubi_matrix::account::downloads::view` (the image the media viewer shows, D301); since 2026-12-23 also `kyubi_matrix::account::file_facts::check` (the account's own pictures, D581) and `kyubi_matrix::account::texts::fetched` (a text file for its card and for the viewer, D570); since 2026-12-26 also `kyubi_matrix::account::streams::asked` (a video or sound the user plays, D851). Stickers, custom emoji and the pictures of packs take the way of image previews (D510). An animation that is to play takes `kyubi_matrix::account::previews::play` (D751) |
| 5 | `kyubi_ui::workspace::link_opener::open_in_browser`, from the login form's button and its action `OpenPage`, where `login_page` allows it (AA-7); `kyubi_net::loopback::bind` (`LoopbackListener`, the listener the browser comes back to) |
| 29 | `kyubi_matrix::account::spaces::page` (`/hierarchy`, which the homeserver fetches over federation for a remote space) and `kyubi_matrix::account::spaces::join` (a join over a space child's `via` servers) and `kyubi_matrix::account::spaces::preview` (the room summary of a child the account has not joined, over its `via` servers), and `kyubi_matrix::account::links::join` (since 2026-12-07: a join over the `via` servers a Matrix link names, or of the room an alias resolves to, only after the user confirms the link's question, or presses "Join" for an address in the navigator's dialog, D177, or runs `/join`, whose `--via` names the servers and whose `--reason` goes with the join), and `kyubi_matrix::account::membership::rejoin` (since 2026-12-26: only when the user presses "Join again" or uses its key), and `kyubi_matrix::account::links::named` (since 2026-12-22: `GET /directory/room/{alias}` for a link the user follows, only where a joined room claims its alias; 10 s, no retry), on the account's own client |
| 6 | `kyubi_net::tor::start` (the supervisor, which spawns `tor/kyubi-tor`; arti makes the connections) |
| 8 | `kyubi_matrix::account::admit` (the core's revocation answer), `kyubi_net::make_http_client` (platform verifier or bundled roots) |
| 9 | `kyubi_ui::workspace::link_opener::hand_over` (since 2026-12-26, D900: the one call that starts a browser, the `open` of `kyubi-platform`'s `FoundBrowser`, or GPUI's `open_url` with a message's link, made only where the core's `may_open` allows it for what the user was told and the panel's policy as it stands then) |
| 10 | `kyubi_matrix::account::links::permalink` (since 2026-12-13: writes a row's `matrix.to` permalink through the core's `of_event` and `format_matrix_to`, from the store; since 2027-01-01 `kyubi_matrix::account::link_servers::of_room` may read the room's member list for it from the account's homeserver (D1320); the UI puts the text on the clipboard only) |
| 30 | `kyubi_automation::listen` |
| 40 | `kyubi_matrix::account::login::browser_page` (the one call that registers a client with an authorization server, with `registration`'s metadata) |
| 41 | `kyubi_matrix::account::login::send`, for a password and for single sign-on (no `initial_device_display_name`), and `kyubi_matrix::account::device::rename` (a name the user generated or typed, for this device or another of the account's, after the warning and with the core's `NamePermit`) and `kyubi_matrix::account::device::remove_name` (with its `RemovalPermit`), on the account's own client |
| 42 | `kyubi_matrix::account::actor::request_verification` and `request_own_verification`, and `kyubi_matrix::account::actor::serve` for the verification commands on a request another user sent; `kyubi_matrix::account::crypto::watch_flow` and `kyubi_matrix::account::late::watch`, with `kyubi_matrix::account::actor::sync::send_replies` and `kyubi_matrix::account::actor::sync::read_again` (the short syncs) |
| 43 | `kyubi_matrix::account::reporting::send_in` and `kyubi_matrix::account::message_acts::report`, on the account's own client |
| 44 | `kyubi_matrix::account::receipts::command` (the `Receipts` of each account, the only automatic caller of the SDK's receipt and typing calls), on the account's own client, under `ReceiptPermit`; `kyubi_matrix::account::mark_read::run`, for the rooms the user marks read (D431, D1022) |
| 45 | `kyubi_matrix::account::space_edits::edit`, on the account's own client, under `SpaceAddPermit` or `SpaceEditPermit`, each asked for again there before anything is sent |
| 46 | `kyubi_matrix::account::attachments::upload` (the only call of the SDK's upload and attachment methods, under the core's `AttachmentPermit`, with the send-as permit and the processed item; called by the actor for one room, and since 2026-12-23 through `kyubi_matrix::account::broadcast::queue_file` and for a thread through `kyubi_matrix::account::threads::queue_reply`; a long text goes the same way as a file made in memory, `kyubi_matrix::account::long_messages::text_file`, D670), after `kyubi_matrix::account::attachments::prepare` (the processing step, which sends nothing), on the account's own client |
| 47 | `kyubi_matrix::account::links::start_dm` (the one call of the SDK's `create_dm`, on the account's own client), from `kyubi_matrix::account::links::start_chat` for a link, the navigator's dialog or `/msg` and from `kyubi_matrix::account::members::command` for the members view's question (its start-chat command), each only when the core's `link_opens` answers `Chat`, which it does only for a confirmed question or the dialog's button |
| 1 | also `kyubi_matrix::account::search::load_older` (since 2026-12-22: loading older messages for a search pages back through one room, the `/messages` request scrolling back makes; the query is in no request, D360); `kyubi_matrix::account::quotes::fetch` (since 2026-12-23: the one message a reply on screen answers, where neither the timeline nor the device holds it, once, D690; since 2026-12-25 also the message that a link names while its tooltip or its entry in the card of links is on screen, where EG-30 allows it, D713); `kyubi_matrix::key_pool::fetch_key` (since 2026-12-22: one key from the account's own backup, for a message it cannot decrypt, which tells the homeserver when the message was shown; only under `once-and-per-message`, D391, and not for an hour after the backup had none, or, since 2026-12-26 and under either value, when the user asks for that message, D773) |
| 49 | `kyubi_matrix::account::new_room::create` (the one call of the SDK's `create_room` in the app; `create_dm` is row 47's), from the actor's command to create a room, which only the navigator's dialog sends, on the account's own client |
| 29 | also `kyubi_matrix::account::links::join_listed` (since 2026-12-23: the join of row 29 for each of several rooms the user agreed to, by one join request with no retry of its own; an invited account takes the SDK's join), on the account's own client |
| 50 | `kyubi_matrix::account::membership::join` (the one call of the SDK's `join_room_by_id`), from `kyubi_matrix::account::membership::accept` for the actor's command to change a membership, and from its command to join a room, which nothing in the window sends, on the account's own client |
| 51 | `kyubi_matrix::account::membership::leave` (the one function that leaves a room, under the core's `LeavePermit`), from the actor's command to change a membership, and from `leave_in_turn` for one of several rooms, those of a space's leave question among them, on the account's own client |
| 52 | `kyubi_matrix::account::moderation::run_batch` (the one function that invites, removes, bans, unbans or gives a level to somebody in a list, under the core's `ActPermit` or `LevelsPermit`), from the actor's command to act, which the members view, a message's menu, the slash commands and the question before them send, on the account's own client. The invite dialog's reason goes out through `kyubi_matrix::room::invite_without_history`, from the actor's command to invite |
| 53 | `kyubi_matrix::account::person::profile`, from the actor's people followed for profile views, when the core's `person_asks` answers that the profile is asked for, on the account's own client |
| 54 | `kyubi_matrix::account::person::mutual`, from the same place and by the same answer, on the account's own client; and for a view of another account of the profile, when the core's `look_asks` answers so at the account's turn |
| 55 | `kyubi_matrix::account::person::devices`, from the same place and by the same answer, on the account's own client; and `kyubi_matrix::account::person::names`, when `look_asks` answers that the names are asked for; and `kyubi_matrix::account::person::request_devices` from `kyubi_matrix::account::device_blocks::carry_out`, when the core's `block_step` answers `AskDevices` at the account's turn |
| 56 | `kyubi_matrix::account::room_admin::run_edits` (the one function that writes a room's settings, under the core's `EditPermit`, `LevelsPermit` or `AclPermit`), and `kyubi_matrix::account::room_admin::read`, which reads a followed room, from the actor's commands of the Manage view, and the edit alone from `/topic` and `/roomname`; for several rooms `kyubi_matrix::account::several_rooms::run_several` and `kyubi_matrix::account::several_rooms::follow`, which send and read through the same functions of `room_admin`, on the account's own client; `kyubi_matrix::account::room_addresses::read` and `kyubi_matrix::account::room_addresses::change`, which they call for the addresses, after the core's `EditPermit` check and its `kyubi_core::addresses::step`; `kyubi_matrix::account::attachments::upload_own` under the core's `AttachmentPermit`, for a new picture; `kyubi_matrix::account::room_upgrade::look`, which reads for the question, and `kyubi_matrix::account::room_upgrade::run` under the core's `UpgradePermit`, for an upgrade; `kyubi_matrix::account::resend_state::resend`, which sends the encrypted state again |
| 90 | `kyubi_matrix::account::actor::rail::send` (the one function that writes a space's order), under the core's `ShareOrderPermit`, for the command `ArrangeSpace`, on the account's own client |
| 57 | `kyubi_matrix::account::devices::command`, from the actor's commands about devices, on the account's own client; the server's account page opens in the browser through row 5's `open_in_browser`, from the account manager |
| 58 | `kyubi_matrix::account::deed::send` (the one function that ends a device other than this one, or the account), when the core's `step` answers with a request to send, on the account's own client with the SDK's retries off |
| 3 | also `kyubi_matrix::account::buttons::pictures` (since 2026-12-26: names the pictures on bots' buttons, D923, for the fetch of an image's preview when the button is first drawn: an unencrypted one's thumbnail, which tells the homeserver which picture a message in an encrypted room showed, or an encrypted one's whole file under an encrypted image's limits) |
| 46 | also `kyubi_matrix::account::same_file::send` (since 2027-01-02: the one function that names a received file again, under the core's `SameFilePermit` and the send-as permit, D1372; called by the actor, for one room and for each of several), on the account's own client; it uploads nothing |
| 59 | `kyubi_matrix::account::exposure::run` for a check (`Check`), on the account's own client. `Read` reads the crypto store and sends nothing |
| 60 | `kyubi_matrix::account::exposure::run` for `ClearTimeZone`, from the same place |
| 61 | `kyubi_matrix::account::put_out::question` (after a connection's first sync) and `kyubi_matrix::account::put_out::ask` (for each room), on the account's own client |
| 62 | `kyubi_matrix::account::knocking::summary` and `kyubi_matrix::account::knocking::room_id`, from the actor's command to look at a room or to ask to join it, and `kyubi_matrix::account::knocking::now_in`, from the task that follows requests, on the account's own client |
| 63 | `kyubi_matrix::account::knocking::send` (the one call of the SDK's `knock`, under the core's `KnockPermit`), from the actor's command to ask to join, on the account's own client |
| 66 | `kyubi_matrix::account::room_preview::send` (the one function that sends a preview's requests, each for a `PreviewPermit` of the core's), from the actor's commands of a preview (`PreviewCommand`), on the account's own client. A join from a preview is row 29's: `kyubi_matrix::account::room_preview::join` |
| 64 | `kyubi_matrix::account::requests::read`, from the task that follows requests to join while the account runs, on the account's own client |
| 68 | `kyubi_matrix::account::deleting::run_search`, from the actor's command to find messages, which `/delete` and a removal or a ban that deletes messages send, and `kyubi_matrix::account::newcomers::run`, from its command to find who came into rooms, which `/kick` and `/ban` send, on the account's own client |
| 69 | `kyubi_matrix::account::deleting::run_batch` (the one function that deletes messages of a list, each as the core's `delete_step` answers right before it), from the actor's command to delete messages, which the question before it sends, on the account's own client |
| 70 | `kyubi_matrix::account::own_member::change_own` (the one function that writes the account's own member event, as the core's `kyubi_core::own_member::step` and `carries` answer), and `kyubi_matrix::account::attachments::upload_own` under the core's `AttachmentPermit`, from the actor's command to change it, which `/myroomnick` and `/myroomavatar` send, on the account's own client |
| 71 | `kyubi_matrix::account::history::ask`, from the one task of the account's actor that fetches (`Fetcher`), on the account's own client |
| 87 | `kyubi_matrix::account::history_share::shared` and, for the file and the message, `kyubi_matrix::account::history_share::upload` and `kyubi_matrix::account::history_share::send_key` (under the core's `SharePermit`), from the actor's command to share a room's history, on the account's own client |
| 92 | `kyubi_matrix::account::exits::fetch`, from `kyubi_matrix::account::exits::fetch_exits` alone, with a client of its own that `kyubi_net::make_http_client` builds under the core's permit and `kyubi_core::vpn_exits::fetch_route`, and `kyubi_net::downloads::read_public` |
| 88 | `kyubi_matrix::account::history_share::offers::ask_for_devices` and `kyubi_matrix::account::history_share::offers::download`, from the task that keeps an account's offers, once the user accepts one or `kyubi_matrix::account::history_share::offers::take_unasked` takes one that the core's `taken_unasked` lets through; `kyubi_matrix::account::history_share::offers::own_joined` for who invited the account to a space; and `kyubi_matrix::account::history_share::offers::read_members` and `kyubi_matrix::account::history_share::offers::read_devices` for an open room; the file through `kyubi_net::downloads::read`, which is the account's own HTTP client |
| 89 | `kyubi_matrix::account::history_share::upload` and `kyubi_matrix::account::history_share::send_key` (under the core's `AheadPermit`), from the task that keeps an account's notes of what it shared ahead, `kyubi_matrix::account::history_share::ahead`; there `kyubi_matrix::account::history_share::ahead::member_event` and `kyubi_matrix::account::history_share::ahead::fetch_members` ask who is in a space or room; all on the account's own client |
| 25 | `kyubi_matrix::account::notify::watch` (the facts of a flagged event, read from local state), `kyubi_ui::notify::init` (the process's identity, activation, and the history cleared on exit) and `kyubi_ui::notify::clear_history` (the Windows toast history); the notifier posts through GPUI's `show_system_notification` |
| 27 | `kyubi_platform::received::write_received` (since 2026-12-22: writes a saved file and its mark from the internet, D300; kyubi opens no saved file) |

**Row 6 against the
[third-party egress review](#third-party-egress-review)** (M4,
2026-12-02; the row predates the review's use, so it is recorded here,
not in a pull request). The Tor network is the third party.

- *Items 1, 9 and 10.* The helper runs only while an account with policy
  `tor` exists, which the user chose for that account (D6), and it
  contacts the network at its first `configure`, never because of
  anything received. It is not started before an account's policy
  exists.
- *Items 2 and 11.* The one path outside `kyubi-net`, by D5: arti's own
  sockets inside the helper process, plus the helper's SOCKS listener on
  `127.0.0.1`. The helper starts with an empty environment and takes its
  network from arti's built-in authorities alone (D20, D45). Pluggable
  transports, when configured, are the user's binaries and resolve names
  themselves (row 6; D41).
- *Items 3 and 14.* Each account has its own isolated client, but all
  share one guard set and one channel manager
  ([Q35](open-questions.md#settled-by-a-test-or-prototype)); the guard
  sees the user's address in any case. The per-account gate delays of
  D11 are not built (TODO.md).
- *Items 4 and 7.* The guard or bridge learns the user's address and
  that Tor is in use, by design. The helper sends no DNS query of its
  own: destinations go to the exit as names (`socks5h`, kept as text by
  the bridge). Whether arti ever uses UDP was not checked in its source
  (inferred: Tor's link protocol is TCP).
- *Item 12.* Relays see arti's own link handshake, as from any arti
  client; nothing names kyubi.
- *Item 17.* The leak harness's `tor` run, through the supervisor with
  the fake helper, and the end-to-end `tor` tier.

**Row 92 against the
[third-party egress review](#third-party-egress-review)** (2027-01-02).
The VPN provider is the third party.

- *Items 1 and 9.* Nothing is fetched until the user presses the button
  for one list, or its key, and nothing repeats the request. The setting
  `network.vpn_exits.fetch_lists` is `tighten-only`, and with `never` or
  a value that cannot be read the press is refused as well.
- *Items 2, 6 and 11.* The client is `kyubi-net`'s, built under the
  core's permit for a third party by way of a proxy. The core names the
  proxy too (`fetch_route`, VX-2), so the shell cannot send the request
  another way. It follows no redirect, so the host the button names is
  the only one asked. No new dependency and no other socket.
- *Items 3, 7 and 10.* The request belongs to no account, and no
  account's route or slot is used. It is refused in a profile that
  requires Tor. The host's name goes to the proxy as a name, so nothing
  is resolved here, and the proxy's address is a number. There is no UDP
  and no attempt over IPv6 or around the VPN.
- *Items 4 and 12.* As the row says. The list is the same for everybody,
  so the answer tells nothing about who asked.
- *Item 5.* Row 92.
- *Item 8.* Nothing is handed to the operating system.
- *Item 13.* The request has no content.
- *Item 14.* One list serves the accounts of every profile, and which
  exit an account gets is never sent anywhere but to the proxy itself.
  The client is made for the one request and dropped after it.
- *Item 15.* The list is kept in `exits.enc`, sealed under the state
  key. Nothing else is written.
- *Item 16.* The button carries the host's name.
- *Item 17.* `exits_tests.rs` in `kyubi-matrix` has a stand-in for the
  VPN's proxy: the request reaches it with the host as a name, and where
  nothing listens there, nothing is sent. Neither provider was tried
  from inside its VPN
  ([Q1580](open-questions.md#settled-by-a-test-or-prototype)).

**Row 47 against the
[third-party egress review](#third-party-egress-review)** (M6 R11-B,
2026-12-07). The direct room goes to the account's own homeserver, which
invites the user, so under D16 the path needs its inventory row and item
13; the other items are answered because it sends new metadata.

- *Items 2, 3 and 10.* The request is the SDK's own on the account's
  client (row 1's), so it takes the account slot under `tor` and
  `tor-external` and fails closed with it. It needs a running account,
  so no request leaves before the account's network policy exists.
- *Items 4 and 13.* The homeservers learn that the account opened a
  direct room with the user, and when; the room is encrypted (matrix-sdk
  0.20.0 `create_dm`'s initial state), so no content reaches them, and
  the user sees the invite.
- *Item 9.* Only `link::Confirm` on the question a Matrix link asks
  starts it: the core's `link_opens` answers `Chat` only for a confirmed
  link (LA-9), never on receive, render or hover.
- *Item 29, the alias lookup.* It is asked when the user follows a link
  to an alias that a joined room claims as its own, never on receive,
  render or hover. The account's homeserver learns which alias was
  followed; for an alias of another server it asks that server, which
  learns the time and the asking homeserver, and no account. Without the
  lookup any room could claim the alias and open in its place (bug
  B263). A failed lookup opens nothing.
- *Items 12 and 14.* The request is the SDK's own, with its own
  User-Agent (D23), and nothing in it names kyubi. A link that names
  another of the user's accounts asks before a chat links the two on
  their homeservers ([D821](architecture.md#decision-records)), and so
  does every other way to a new chat or an invite.
- *Item 16.* The question names the panel's account before the chat
  starts.
- *Item 17.* `just leak-test` was not run for this change; the request
  takes the account's client, which the leak tier exercises.

**What row 56 sends of a topic** (since 2026-12-25,
[D950](architecture.md#decision-records)). The topic goes out as plain
text and as the HTML that its Markdown gives, both to the same
homeserver in the same request. A spoiler is `[Spoiler]` in the plain
text, and a topic that hides text and is too long for HTML is not sent.

**Row 46 against the
[third-party egress review](#third-party-egress-review)** (M6 R5-A,
2026-12-07). Attachments go to the account's own homeserver only, so
under D16 the path needs its inventory row and item 13; the other items
are answered because the path sends new content.

- *Items 2, 3 and 10.* Every request goes through the account's own
  client (row 1's), so under `tor` and `tor-external` it takes the
  account slot and fails closed with it. Nothing is sent before the
  account's network policy exists: the actor prepares nothing until the
  UI has given it the policy (`RefreshServerFacts`).
- *Items 4 and 13.* What is sent is the processing step's output: a
  re-encoded or stripped image, a stripped audio file, or a file left as
  it is only when its parse found nothing or the user confirmed each
  kind of thing found
  ([verification.md §17](verification.md#17-attachment-decisions),
  AT-6). The name, `body` and `filename` are the core's (AT-1 to AT-4,
  AT-7): the neutral name unless the user keeps the original one. A
  still image is re-encoded unless the user asks for original quality
  (since 2026-12-22, [D290](architecture.md#decision-records)): its size
  and format are the core's (AT-20 to AT-23, AT-32), the colour of a
  pixel nobody can see is cleared (WR-1 to WR-4), and what was written
  is parsed like a stranger's file. The event declares the size, and for
  an image the width and height, of the bytes uploaded, which the file
  itself tells. A file whose parse failed is never sent
  ([Q141](open-questions.md#for-the-user), read fail closed until the
  owner answers).
- *Item 9.* Only the user's `Send` in the review panel uploads; opening
  a file runs the step locally and sends nothing.
- *Items 12 and 14.* The request is the SDK's own, with its own
  User-Agent (D23). The eight orientation blocks mark an image as sent
  from kyubi, as the design accepts. A prepared item belongs to one
  account's actor and is never offered to another.
- *Item 15.* The platform's file dialog may record the file in the
  operating system's recent-files list (inferred, not checked). The SDK
  keeps the bytes in the account's media cache and send-queue store.
  `debug!` in the send queue logs the file name (see
  [What the SDK does not do](#what-the-sdk-does-not-do)).
- *Item 16.* The review panel names the sending account before `Send`.
- *Item 17.* `just leak-test` was not run for this change; the upload
  takes the account's client, which the leak tier already exercises with
  a media upload (`kyubi-leak-probe`).

### Real-address leaks behind a VPN or Tor

A user who relies on a VPN or Tor to hide their address can lose it
through paths that do not use kyubi's HTTP client. Each vector, and what
kyubi does about it (**proposed** unless marked):

| Vector | What kyubi does |
|---|---|
| WebRTC ICE candidates: host candidates carry LAN and global IPv6 addresses, server-reflexive candidates the public address a STUN server saw | No calls on Tor accounts (decided by D6 and D16; mechanisms proposed). Any calls module uses relay-only ICE over TURN-TLS or TCP ([Calls](#calls)). libwebrtc, as LiveKit ships it, does no mDNS obfuscation of host candidates (`GetMdnsResponder()` returns null) |
| UDP of any kind under a Tor policy | Refused by the egress decision (D16). `kyubi-socks` rejects `UDP ASSOCIATE`. A test fails if any UDP socket opens under a Tor policy |
| DNS sent to the local resolver | kyubi's own names resolve at the proxy (`socks5h`, [DNS](#dns)). The OS's own lookups are outside kyubi |
| IPv6 outside an IPv4-only VPN | Under `tor`, `tor-external` and `proxy`, kyubi connects only to the configured endpoint. A `direct` account follows the OS's routing, so its connections can leave over IPv6 from the real address, unless the opt-in IPv4-only setting is on: then the egress permit restricts `direct` clients to IPv4 ([D43](architecture.md#decision-records), from [Q104](open-questions.md#for-the-user)). Built (M4, 2026-12-01): an `Ipv4` permit (EG-15) makes `make_http_client` bind to `0.0.0.0`, and hyper-util then keeps only IPv4 destinations; `crates/kyubi-net/tests/family.rs` shows such a client refuses `[::1]` and reaches `localhost` over IPv4 only, while an unbound client reaches `[::1]`. The setting is read once at startup. The operating system's revocation fetches are not kyubi's sockets, so EG-29 (proved and tested 2026-12-23) refuses them while the setting is on; a link opened in the browser follows the OS's routing |
| Split tunnelling and per-application VPN exclusions | Not preventable from inside kyubi. The documentation says that `direct` means whatever route the OS picks |
| Fetches delegated to the OS: certificate revocation, the browser, `ShellExecute` of a link, notification images, webviews | Never delegated without a decision: local roots for Tor and proxy accounts (Q76), a warning before a link of a Tor or proxy account opens in a browser (D900), no notification images, no webview |
| OS connectivity checks, time sync, updates | Not preventable; out of scope |
| The VPN dropping with no kill switch | `tor`, `tor-external` and `proxy` fail closed (D6 for Tor). `direct` cannot tell that a VPN existed |

## Third-party egress review

A feature that contacts any host other than the account's own
homeserver, or sends new content or metadata off the machine, passes
this review before it is merged (D16). The author answers every item in
the pull request, and the answers become the feature's inventory row.
Items 1 to 5 are D16's requirements (**decided**). The rest extend them
(**proposed**), from
[research/privacy-third-party-egress.md](research/privacy-third-party-egress.md#third-party-egress-review-checklist).

Item 1 (off by default) binds third-party paths: a feature that contacts
a host other than the account's own homeserver. A path to the account's
own homeserver needs only its inventory row (D16), so it may be on by
default, and new content or metadata it sends is still reviewed against
[Metadata in content](#metadata-in-content) (item 13). MSC4268 history
sharing on invite (rows 31 to 36) is one: it stays on, as the SDK
default that D12 keeps, although it sends key material on an invite.

1. **Off by default.** The feature's flag defaults to off. Its merge
   kind is `tighten-only`, so an
   [untrusted layer](architecture.md#glossary) such as an unpinned space
   cannot turn it on.
2. **Through `kyubi-net`, under the account's network policy.** No other
   socket, resolver or HTTP client. A dependency that brings its own
   transport is built without it and given one built on `kyubi-net` (as
   LiveKit's signalling must be; see [Calls](#calls)), or the feature is
   blocked. A transport that cannot be replaced, such as libwebrtc's
   media sockets, needs a decision record that grants the exception; the
   review cannot grant it.
3. **Isolation over Tor.** Under `tor` and `tor-external`, the feature's
   requests use an isolated slot: each destination host gets its own
   credentials, circuit and reqwest client, never the account's.
4. **What the third party learns.** The author states it: the address or
   exit, identifiers, content, timing, and the real address behind a VPN
   or Tor (item 7).
5. **An inventory row.** The feature adds its row to
   [the inventory](#the-inventory), with every column filled.
6. **A `kyubi-core` egress decision.** The feature declares its
   transport (`Gate::transport`,
   [features-and-mscs.md](features-and-mscs.md)) and its destination
   class, and its requests go through
   [the egress decision](#the-egress-decision). A new rule the feature
   needs is added there with its property proved, not written in the
   feature's crate (D15).
7. **Real-address analysis.** For each network policy, the author
   checks:
   - WebRTC ICE: host, server-reflexive and IPv6 candidates, and that
     relay-only is enforced;
   - UDP: never under a Tor policy;
   - DNS: no local resolution on a Tor or proxy path;
   - IPv6 outside an IPv4-only VPN, and split tunnels;
   - anything the OS does on the feature's behalf (revocation checks,
     opening the browser, connectivity checks).
8. **No delegation to the OS.** Nothing is handed to the OS or another
   program to fetch: no revocation fetching on Tor or proxy paths, no
   browser opens outside the link policy, no `ShellExecute` of fetched
   URLs, no notification images, no webviews.
9. **Trigger.** A third-party request happens only on an explicit user
   action. None on receive, render, hover or prefetch, because a sender
   could trigger those.
10. **Ordering.** No request leaves before the account's network policy
    exists, including requests made during onboarding.
11. **Dependency socket audit.** `cargo tree` and a source search for a
    second reqwest version, tungstenite, `TcpStream`, `UdpSocket`,
    readers of `HTTP_PROXY`, and DNS resolvers.
12. **Fingerprint.** User-Agent per D23, and nothing that names kyubi;
    no `Referer`, cookies, `Accept-Language` or OS fields; no identifier
    stable across sessions or installs, and no shared API key unless the
    UI discloses it ([Fingerprinting](#fingerprinting)).
13. **Content and metadata.** Anything the feature sends follows
    [Metadata in content](#metadata-in-content): no EXIF, no local file
    names, no UI-language text, no local times.
14. **Linkage.** No cache, connection or identifier shared across local
    accounts. D11's timing rules apply.
15. **Local artefacts.** Notifications, recent-file lists, thumbnails,
    indexes and Mark-of-the-Web data the feature causes.
16. **Disclosure.** The UI names the destination before the first
    request.
17. **Tests.** `tor_policy_never_connects_directly`
    ([Fail-closed rules](#fail-closed-rules)) is extended to the
    feature, and a test fails if any UDP socket opens under a Tor
    policy.

D16 says that over Tor "each third-party destination gets its own
isolation token" (**decided**). The
[Tor isolation rules](#isolation-between-accounts-over-tor) carry it out
with one isolated slot per (account, destination host), and the helper's
`per_destination` pin keeps each slot to its host. What per-destination
isolation gives up is that one host can link an account's requests to it
while the slot lives, through the shared circuit, connection pool and
TLS session tickets. Separating those would take a fresh client and
circuit per request, and arti's docs warn that isolating every stream
costs and adds no privacy. No feature that needs an isolated slot is in
the first release.

## Fingerprinting

A fingerprint is anything that lets an observer tell kyubi from other
clients, or one kyubi install or account from another. Each signal
reaches different observers, so each gets its own decision. Facts come
from
[research/privacy-fingerprinting.md](research/privacy-fingerprinting.md)
unless another source is linked. That record read upstream source on
2026-11-28 and used Thumbprint's controlled captures.

The rule is D23 (**decided**, superseding D7): nothing on the wire names
kyubi. kyubi presents itself as a plain matrix-rust-sdk client wherever
the protocol allows, because a name few people run singles out its
users. Where blending in conflicts with a privacy default, the privacy
default wins ([Behaviour](#behaviour)).

| Signal | Who sees it |
|---|---|
| HTTP headers, HTTP/2 settings | The homeserver, and a CDN it redirects to. Not a Tor exit or a network observer, because TLS hides them |
| `User-Agent` and destination host in the proxy tunnel | Under `proxy` with an `http` or `https` proxy URL, the proxy operator: reqwest 0.13.5 adds the client's User-Agent to every `CONNECT` request (checked in `src/connect.rs`, the tunnel setup in `ConnectorService::connect_via_proxy`, on 2026-11-29). With an `http` proxy URL, also every network observer between the machine and the proxy, who sees the `CONNECT` line, the User-Agent and a Basic `Proxy-Authorization` header in clear ([DNS](#dns)) |
| Content shape: neutral file names (`image.jpg`), the fixed `Voice message` body, the 2048 px cap, the JPEG encoder's quantization tables, thumbnail sizes, the HTML the composer generates | Every member of the room, and every server in an unencrypted room ([Content as a fingerprint](#content-as-a-fingerprint)) |
| TLS ClientHello | The homeserver, a network observer on `direct` and `proxy`, and the Tor exit for clear-web homeservers. Onion homeservers have no exit |
| OAuth client metadata | The authorization server's operator and admin views |
| User-Agent | Homeserver and MAS operators, where it is an indexed column (Synapse's `last_seen_user_agent`, MAS's session `user_agent`) |
| Device display name | Every local user on the same Synapse who can query the user's keys; remote users only if the server opts in |
| Request patterns | The homeserver |

### HTTP headers

What kyubi's requests carry (checked in source). D23 (**decided**)
requires the headers matrix-sdk's own client sends on ordinary requests.
kyubi's `Referer` and redirect choices affect only redirects; they are
privacy-wins deviations and **proposed**:

- reqwest 0.13.5's `ClientBuilder::new()` inserts exactly one default
  header, `Accept: */*`. It sets no User-Agent, `Accept-Language` or
  `Cookie` of its own. kyubi sets `User-Agent: matrix-rust-sdk`, the
  value matrix-sdk sets when it builds the client itself (D23), and
  disables `Referer`.
- matrix-sdk 0.20 adds `Authorization: Bearer …`, `Content-Type` on
  requests with a body, and `Content-Length` on streamed uploads.
  Nothing else.
- `Accept-Encoding` depends on which decompression features reqwest is
  compiled with. matrix-sdk 0.20 enables `gzip`, so the header is
  `gzip`. If any crate in the graph turns on reqwest's `brotli`,
  `deflate` or `zstd` feature, Cargo's feature unification silently
  changes it to `gzip,br`, `gzip,deflate,br` or `zstd,gzip,deflate,br`
  (tower-http 0.6.11's table). kyubi keeps it at `gzip`, the value
  matrix-sdk's default feature set produces (D23). A
  `cargo tree -e features -i reqwest` assertion in CI fails if the
  feature set changes.
- Header order is the same for every matrix-sdk-on-reqwest client
  (inferred).

### HTTP/2 and TLS

**HTTP/2.** reqwest offers ALPN `h2, http/1.1`, and hyper 1.11's
defaults produce the Akamai HTTP/2 fingerprint
`2:0;4:2097152;5:16384;6:16384|5177345|0|m,s,a,p`, measured for reqwest
0.11 to 0.13 alike. Every Rust hyper client shares it, and it is unlike
any browser. kyubi sets no `http2_*` builder option but the three for
pings, and never calls `http1_title_case_headers` (**decided**, D23):
changing them would move kyubi out of the hyper population into one of
its own.

**HTTP/2 pings** ([D1170](architecture.md#decision-records),
**decided**, 2027-01-01). Since 0.21.0 matrix-sdk's own client pings a
connection on which nothing was read for 10 s, in use or not, so kyubi
does on every route. Without an answer the SDK drops the connection
after 5 s, and kyubi after 30 s or, over Tor, 60 s, since a slow upload
would be cut otherwise. Only a homeserver that leaves a ping unanswered
on purpose can see that difference. The pings are not part of the
fingerprint above, which is made of a connection's first frames. They
tell the homeserver nothing but that the connection is still open, and a
connection nobody uses is closed after 90 s to 180 s with or without
them.

**TLS.** kyubi locks rustls 0.23.49 (since 2026-12-23; matrix-sdk
0.20.1's own lockfile has 0.23.46), with the aws-lc-rs provider. Its
ClientHello offers 10 cipher suites and 11 extensions, no GREASE and no
certificate compression, and randomizes the extension order. Its JA4
fingerprint, which sorts extensions, is
`t13d1011h2_61a7ad8aa9b6_0d308c48d2a3`: computed from source, and
matching Thumbprint's capture of reqwest 0.13.5. Public reports show the
same value for plain reqwest clients and for OpenAI's Codex CLI (search
snippets only).

D23 (**decided**) keeps the TLS behaviour as matrix-sdk's default
feature set produces it: the same provider, and no cipher-suite changes
of kyubi's own. The key exchange is the exception, by
[D720](architecture.md#decision-records) (**decided**, 2026-12-23):

| `network.connections.key_exchange` | Groups, in order | Key shares | Same as |
|---|---|---|---|
| **`post-quantum`** | X25519MLKEM768, P-384, X25519, P-256 | the first two | rustls 0.23.49's default |
| `classical` | P-384, X25519, P-256 | P-384 | nothing known: rustls 0.23.49's default without the hybrid |

- By default a server without the hybrid gets a classical group, so none
  is out of reach for it. `classical` does not list the hybrid at all,
  or a server that prefers it would ask for the long key share.
- The server chooses. After a finished handshake rustls remembers what a
  server took and sends only that key share next time, while the client
  lives, so a later ClientHello can have one share where the first had
  two. The list of groups stays the same, and a server that has gained
  the hybrid since can still ask for it.
- The default's ClientHello is about 1,300 bytes longer. Some old
  network devices are known to drop one that does not fit in a single
  packet. The connection then fails as if the server were out of reach.
  kyubi does not try again with less, because whoever can break the
  first connection could then force the weaker one; the setting's text
  says what to do.
- It protects the connection, not the messages in it: Matrix's
  end-to-end encryption has no post-quantum key exchange yet.
- `kyubi_net::make_http_client` sets it, for every route and from the
  first request of a login. reqwest has no option for it, so `kyubi-net`
  builds the whole rustls configuration (`src/tls.rs`), as reqwest
  0.13.5 would.

What else kyubi is able and unable to change:

- **Cannot:** look like a browser. The ClientHello is a library
  client's, and only a different TLS stack could change that. kyubi does
  not try. To an observer it is "some Rust reqwest client with recent
  rustls" (inferred).
- **Cannot:** keep the JA4 fixed across rustls releases. It changes as
  rustls adds signature schemes; the ML-DSA ones are recent.
- **Can, and does (decided, D23):** stay in the largest population by
  using the aws-lc-rs provider, which matrix-sdk's default
  `rustls-aws-lc-rs` feature selects. `ring` has its own fingerprint, no
  post-quantum key exchange, and no Matrix clients in its population.
- **Can, and does (decided, D720):** differ from matrix-rust-sdk apps
  whose rustls is older than 0.23.49, by the order of the groups and the
  key shares. JA4 leaves both out and stays the same; whoever compares
  them can tell. That is the price of D720, and it falls as those apps
  update: matrix-sdk's `main` branch locks 0.23.48 (read 2026-12-23),
  which already lists the groups in this order.
- **Rests on the rustls version, not on its features.** Up to 0.23.47
  the feature `prefer-post-quantum` decided the order; since 0.23.48 it
  decides nothing. A rustls update can change the default again, and the
  golden test then fails. `classical` is the default without the groups
  that rustls calls post-quantum, and moves with it.
- **Certificate verification does not change the ClientHello.** The
  platform verifier reports the provider's signature schemes on every
  OS, so the OS does not leak through `signature_algorithms`. That the
  WebPKI verifier, which `kyubi-net` selects for Tor and proxy accounts,
  reports the same list was inferred and is now tested: the
  `tor-external` client, on the bundled roots, sends the same
  ClientHello as the `direct` client (2026-12-01, below).
- **The extension order is drawn per connection** (tested, 2026-12-01,
  [Q79](open-questions.md#settled-by-a-test-or-prototype)): rustls
  0.23.46 draws a new seed for every handshake, so the order does not
  link an account's reconnections across Tor circuits.

**Test (decided by D23; details proposed).** A `kyubi-net` test captures
the ClientHello and the request headers against a local server, under
each network policy, and compares them with golden values: the JA4 above
and the order of groups and key shares (D720), the Akamai fingerprint
above, the header names `authorization`, `content-type`, `accept`,
`user-agent` and `accept-encoding`, `user-agent: matrix-rust-sdk` and
`accept-encoding: gzip`. A second test compares `SDK_DEFAULT_USER_AGENT`
with the literal in the pinned matrix-sdk source.
`cargo tree -e features -i rustls` and `-i reqwest` assertions fail on
unexpected features.

*Built, 2026-12-01 (M4).* `crates/kyubi-e2e/tests/tls.rs` reads the
first TLS record on a loopback listener and compares JA4 and the parsed
lists with `tests/golden/client-hello.txt`, for a `direct` client
connecting to `localhost` and a `tor-external` client reaching
`tls.test` through the fake SOCKS recorder, both built by
`kyubi_matrix::account::build_client`. Both gave JA4
`t13d1011h2_61a7ad8aa9b6_0d308c48d2a3`, the research value: TLS 1.3 and
1.2; ten cipher suites ending with the renegotiation SCSV `00ff`; eleven
extensions; groups X25519, secp256r1, secp384r1, X25519MLKEM768; a key
share for X25519 only, so `prefer-post-quantum` is off; ALPN `h2`,
`http/1.1`; thirteen signature schemes. (Since 2026-12-23 the goldens of
`direct`, `proxy`, `tor-external` and `classical` have the groups and
shares of the table above, D720; the JA4 is the same.) JA4 is computed
in the test with `sha2`. The headers of a media upload are in
`crates/kyubi-e2e/tests/golden/login-headers.txt` beside the GET and the
login (testing-and-automation.md, layer 12). The Akamai HTTP/2
fingerprint and the `cargo tree` feature assertions are not built.

### OAuth client metadata

Dynamic registration necessarily describes the client to the
authorization server. D23 (**decided**) limits it to the minimum the
server accepts: never a `logo_uri`
([Login without leaving Tor](#login-without-leaving-tor)), and a
`policy_uri` or `tos_uri` only if a server requires one. Spec v1.19
makes `client_name` optional and `client_uri` required, so the proposed
body is (**proposed**): `application_type: native`, no `client_name`,
one fixed `client_uri` on a host the project controls, the loopback
redirect `http://127.0.0.1/callback` with no port, and no localized
variants, byte-identical from every install and every account. Without
`client_name`, MAS's consent page shows the `client_id` and the
simplified `client_uri` instead of a name (checked in MAS `main`).
Whether every server accepts a registration without `client_name` is
untested. *Built, 2026-12-22:* this body, with the grant types
`authorization_code` and `refresh_token` and no client authentication
(`login::registration`), read off the wire by a test.

The `client_uri` is the residual fingerprint: on OAuth servers it names
kyubi to the authorization server's operator, and nothing kyubi can omit
removes it. It has its row in the egress inventory (row 40).

It is a strong one. Few people run kyubi, so on most servers this
address alone picks out one person among all the users. It stays in the
server's list of clients and sessions for as long as the session lives,
and it marks two accounts of one person as the two that run kyubi. Tor
and proxies do not hide it, because the client says it itself. The
operator, whoever they show their records to, and whoever breaks into
the server can read it; other users of the server cannot, as far as the
specification goes. OAuth is therefore only a fallback, and kyubi asks
before it registers ([D311](architecture.md#decision-records), AA-11).

MAS reuses an existing `client_id` when a public client registers a
byte-identical body (checked in MAS `main`). Identical metadata
therefore gives all kyubi users one `client_id` per MAS server, which
hides each user among the others. Any per-install variation, such as a
random redirect path or a localized field, would give each install its
own `client_id` and so link the accounts of one install. The
`client_uri` is `https://tod-reynard.github.io/kyubi/`, a page on GitHub
Pages (`site/index.html`), as the owner chose on 2026-12-22 (D311).
Kyubi never fetches it. A person who follows it from the consent page is
seen by GitHub. The loopback redirect does not work from Tor Browser
([Q36](open-questions.md#settled-by-a-test-or-prototype)), so its
address is pasted back.

### User-Agent and device display names

D7 set both to `kyubi`. The fingerprinting research argued for blending
in instead, the user chose that on 2026-11-29
([Q69](open-questions.md#for-the-user)), and D23 (**decided**)
superseded D7. The table keeps both columns so the reasons stay visible.

| | Honest-minimal: `kyubi` (D7, superseded) | Blend in: matrix-rust-sdk defaults (D23, chosen) |
|---|---|---|
| User-Agent | `kyubi`. It names the client to homeserver and MAS operators, where it is a searchable column, and lets admins support kyubi users | `matrix-rust-sdk`, the SDK's default when it builds its own client. Robrix, probably Fractal, and bots share it. Element X, the largest matrix-rust-sdk population, sends its own User-Agent, and no count of bare-SDK sessions exists, so the gain is small and unmeasured |
| Device display name at password or SSO login | `kyubi`. Any local user on the same Synapse who queries keys can see that two accounts both run kyubi | None. Synapse stores NULL and shows nothing. NULL is reachable only at login: no later rename restores it, and `""` is stored and returned to key queries, which makes it distinctive |
| Device name after OAuth | Renamed to `kyubi` at once, removing the browser and OS MAS derived | Cleared where the server allows it ([Q12](open-questions.md#settled-by-a-test-or-prototype)). MAS always assigns a name, and Synapse cannot reset one to NULL, so where clearing fails the browser-derived name stays unless the user sets one |
| Generated names | `kyubi-<word>-<word>` labels the device as kyubi's | `<word>-<word>`, only when the user asks for one; words from kyubi's published lists stay recognisable |

What D23 accepts with this choice:

- **Admins lose a label.** On password-login servers an operator cannot
  tell kyubi from Robrix, Fractal or a bot unless the user says so,
  which makes supporting kyubi users harder.
- **The gain is partial.** On OAuth servers (matrix.org among them since
  2025-04-07, search snippet only) the required `client_uri` and the
  shared `client_id` still label the session as kyubi to the operator
  ([OAuth client metadata](#oauth-client-metadata)). kyubi's request
  patterns and privacy defaults can identify it too
  ([Behaviour](#behaviour)).
- **The OAuth device name may leak the browser.** Where the server does
  not let kyubi clear it, the name MAS derived from the browser and OS
  stays visible to local users who query keys, because D23 sets no name
  of kyubi's own in its place. Whether kyubi should offer a generated
  name at that point, or say more than the spec's warning, is not
  decided.

Some facts hold either way. The User-Agent and the absent device name
are identical across a user's accounts, so neither adds linkage between
them. The User-Agent is not configurable, because a user who changed it
would stand out from the population it hides in. The device name is
configurable only to a name the user generates or types, after the
spec's warning that device names are public.

### Behaviour

- **Sync shape.** matrix-sdk-ui 0.20's `RoomListService` uses the
  connection ID `room-list`, a list named `all_rooms` starting at range
  0-19, a timeline limit of 1 and a fixed set of required state. Other
  matrix-rust-sdk clients send the same shapes, which change between SDK
  releases, so the shape reveals roughly which SDK version is in use
  whatever the User-Agent says. kyubi does not alter them.
- **Privacy defaults.** Private receipts only, no typing notices,
  offline presence, no pusher and per-account startup jitter make kyubi
  stand out to an operator as a combination, among matrix-rust-sdk
  clients that mostly keep the SDK's defaults (inferred). D23
  (**decided**) records the trade-off: where blending in conflicts with
  a privacy default, privacy wins. These defaults stay because they
  protect real metadata (who read what and when, when the user is
  active), while blending in protects only the client's name. They also
  mean that blending in through the User-Agent and device name is
  partial at best.
- **Receipts and typing** go only from the focused panel's account
  (D11).
- **Startup.** The accounts of one profile start, and no other's (D134).
  They start together, unless `privacy.timing.within_profile` gives an
  account its own random delay, computed in `kyubi-core` from a seed the
  shell supplies (`privacy.timing.startup_delay_max_secs`).
  `SyncService`'s offline mode, which brings every account back within
  about a second, is not used
  ([Q72](open-questions.md#settled-by-a-test-or-prototype)).
- **Daily rhythm**, when the user is active, is out of scope. D11's
  jitter does not hide it.

### Content as a fingerprint

What kyubi sends has a shape, and the shape reaches every member of the
room and, in an unencrypted room, every server in it. Neutral file
names, the fixed `Voice message` body, the 2048 px cap, the encoder's
quantization tables, thumbnail sizes and the HTML the composer generates
together mark a sender as a kyubi user, including a pseudonymous account
used only over Tor (inferred). This is the trade-off of
[Metadata in content](#metadata-in-content): the per-device traces it
removes are worth more than the client marker it adds, because the
marker names a program while the traces name a person, a place or a
time. Where another widely used client already produces a value, kyubi
prefers that value to one of its own (**proposed**); Element Web's voice
messages, for example, already use a fixed English body. Which values
match other clients has not been checked.

### Linkage between local accounts

What could tie two of the user's accounts together, and what keeps them
apart:

- **Network address.** Two `direct` accounts share the machine's
  address, so their homeservers can link them. Only separate Tor
  circuits (D6) or separate proxies prevent that.
- **Client fingerprint.** Identical headers, TLS and User-Agent across
  accounts show nothing beyond "both run a matrix-rust-sdk client", or
  "both are kyubi users" to an operator who recognises kyubi by other
  means. Per-account variation would be worse, because it would create
  identifiers.
- **Per-install identifiers.** None are sent. OAuth metadata is
  byte-identical, the device-name generator draws fresh random words,
  and there is no install ID.
- **Connections.** Each account has its own reqwest client, connection
  pool and TLS session cache
  ([Per-account isolation](#per-account-isolation)), so no session
  ticket is shared.
- **Timing.** D134: accounts in separate profiles connect only when each
  profile is activated, and nothing reaches two profiles at once. Within
  one profile the accounts start together unless their delays are on.
- **The browser login hop.** Two accounts logged in through the same
  browser share its cookies with an authorization server they both use,
  and on `direct` they share its fingerprint and address. In Tor
  Browser, one first-party domain keeps its circuit and cookies until
  "New Identity" (inferred). The Tor login view therefore advises "New
  Identity" between two accounts' logins
  ([Login without leaving Tor](#login-without-leaving-tor)).
- **Content.** A file sent from both accounts carries the same bytes.
  Neutral file names and stripped metadata
  ([Metadata in content](#metadata-in-content)) remove the per-device
  traces, not the content.

## Metadata in content

Data also leaves inside what kyubi *sends*: EXIF location in a photo, a
local file name, fallback text in the UI's language, a time that shows
the timezone. D16's review covers it. Every member of the room receives
it, and in an unencrypted room every server in the room does too. Facts
come from
[research/privacy-content-metadata.md](research/privacy-content-metadata.md)
unless another source is linked. Every rule in this section is
**proposed**.

The rules cover every upload path, not only message attachments. Profile
avatars, room and space avatars, image-pack images and stickers are
public or room-wide, so a phone photo used as an avatar would otherwise
publish its EXIF location. Each takes the same processing step and needs
the same send permit ([Core and shell](#core-and-shell)).

**What a custom emoji and a sticker give away** (built 2026-12-23,
[D512](architecture.md#decision-records)). Both are sent as the address
of a picture that is already on a server; kyubi uploads nothing. The
address tells everyone who knows the pack where the picture is from, so
one from a private room, used in another, can show there that the
account is in that room. Two accounts that use the pictures of one small
pack look related in the same way. The picker names the pack, and that
is the only warning. A custom emoji goes out with its address, its name
and a height of 32; a sticker with its address, its description and the
size and type its pack states. A file name or anything else in the
pack's `info` stays behind, since the pack's author wrote it for the
pack. A message sent to several rooms, and a forwarded one, take
`:name:` alone.

**A custom emoji among the quick reactions** (2026-12-25,
[D515](architecture.md#decision-records)) has its picture fetched as row
3 says, when a message's menu or the media viewer first draws it. Where
the user's list names one, the room's packs are asked for when the room
is opened, by the request below.

The request for packs under their older names (D511) goes to the
account's homeserver, on the account's own client, and names the room,
its spaces and the rooms the account enabled a pack of. The homeserver
knows all of these. What it can learn is that a picker was opened, or a
custom reaction drawn, in that room, and that the client asks for
`im.ponies.room_emotes` in a request with no messages. No other client
is known to send that very request, so it can tell a kyubi user from
another client's, as [Fingerprinting](#fingerprinting) describes for
requests in general.

The request for the commands of a room's bots (D920) is made only where
`labs.bots` is on, which it is not by default. It goes to the same place
in the same way and names the room alone, and a second one names the
bots among its members that the account's store does not know. The
homeserver learns that the user began a command in that room, and that
the client reads `org.matrix.msc4391.command_description` and
`m.bot.command_description`. The lists are room state, which homeservers
can read, and are never encrypted. A command that the user sends is
encrypted in an encrypted room. In an unencrypted one the homeservers in
the room read it, its values included, also where it is sent without a
message (`org.matrix.msc4391.command_invocation`). The values name
people, rooms and events only as the user gave them; a room also gets
the servers it can be joined through, as a link to it does.

Buttons under a message (D921) cause no request when they are drawn, but
for a picture on one, which is fetched from the account's homeserver as
a custom emoji's is, by the same settings (D923, inventory row 3). A bot
may put a picture of its own on each message, so the homeserver that
keeps it can tell when another homeserver first asked for it, but is not
told for whose account. A press sends the command that the button holds,
with the button's and the message's IDs
(`com.beeper.msc4604.button_press`), to the room or thread of the
message, encrypted where the room is. It tells the bot and everybody in
the room that the user pressed that button. The tooltip names the
command and the bot before, and a form shows the values that the bot
filled in. A link of a button is asked about like any other link. A row
that another account's keys opened has no buttons (D46).

**What a long message sent as a file gives away** (built 2026-12-23,
[D670](architecture.md#decision-records)). In a room without encryption
the text is on the server as a media file as well as in the event's
caption, and deleting the message need not delete the file. The name
says nothing of the user, unless `/paste --as` gives it an unusual
extension. A text that hides something gets no caption of its own
making, but the file shows what the message would have hidden, so the
question says so. A caption typed with `--caption` goes out as typed.

Location sharing has its own leak: the precision of the `geo:` URI, and
for live location the cadence of the beacon updates. Whether kyubi
rounds the coordinates by default, and to what, needs a Q-number; the
research record raised it
([research/privacy-content-metadata.md](research/privacy-content-metadata.md#open-questions)).

### What the SDK does not do

matrix-sdk 0.20 does no media processing: no metadata stripping,
resizing, re-encoding, blurhash or waveform generation. Its attachment
types are plain data, and the caller supplies the thumbnail and
blurhash. The SDK issue asking for EXIF stripping is open (search
snippet only). Every protection here is kyubi's.

- In matrix-sdk-ui, `AttachmentSource::File(PathBuf)` takes the name
  from the path. kyubi builds no `AttachmentSource` (since 2026-12-23;
  only `AttachmentSource::Data` before): it gives the room's send queue
  the bytes of the processing step and the permit's name. A path-based
  source would skip both the file-name policy and the stripping.
  Clippy's `disallowed-methods` cannot ban constructing an enum variant,
  so `kyubi-e2e`'s inventory test refuses the type's name anywhere.
- The send queue logs the file name with `debug!`, so an original name
  the user chose to keep reaches the SDK's debug log. kyubi's redactor
  does not cover file names. Neutral names make this harmless.

### Images

What leaks: EXIF GPS, camera make and model, body and lens serial
numbers, owner name, unique image ID, software, and the timezone offset
(`OffsetTime*`); the embedded IFD1 thumbnail, which may show the image
before a crop; XMP, IPTC and ICC profiles; PNG text chunks, `eXIf`,
`tIME` and `pHYs`; WebP `EXIF`, `XMP` and `ICCP` chunks; HEIC and AVIF
Exif and XMP items; data appended after a JPEG's end marker (MPF images,
Android motion-photo video); and the pixel dimensions, which suggest the
sensor.

**Default: re-encode.** With `privacy.attachments.strip` on, as it is by
default, each image goes through this pipeline:

1. Sniff the type from the bytes, never from the extension.
2. Decode with the `image` crate, with `Limits` set.
3. Apply the orientation. `image` does not apply it on its own: read
   `ImageDecoder::orientation()` and call
   `DynamicImage::apply_orientation`.
4. Convert an embedded ICC profile to sRGB with `moxcms`, and drop the
   profile.
5. Downscale, in premultiplied alpha, to a long edge of
   `writing.images.max_dimension` (2048 px), unless the user picks
   original quality.
6. Clear the colour of each pixel of alpha 0, which nobody can see
   ([D290](architecture.md#decision-records)). Encode JPEG at
   `writing.images.jpeg_quality` (85) when no pixel is transparent, or
   lossless WebP when one is ([D85](architecture.md#decision-records);
   PNG before D85). `DynamicImage` carries no metadata, and `image`'s
   encoders write ICC or EXIF only when told to, so the output has none.
   `image`'s WebP encoder is lossless only, so an opaque lossy WebP
   becomes JPEG.
7. Re-parse the output with a parser independent of the writer
   (`kamadak-exif`, [D51](architecture.md#decision-records), Q112), and
   build an inventory of what remains.
8. Issue the send permit only if that inventory is empty
   ([Core and shell](#core-and-shell)).

Thumbnails and blurhashes are always computed from the processed,
oriented sRGB pixels, never from the embedded EXIF thumbnail.

**Original quality** (`privacy.attachments.original_quality`) keeps the
encoded image and removes metadata by allow-list, never by deny-list,
using `img-parts` (JPEG, PNG and WebP only):

- JPEG: keep the coding segments and APP14 "Adobe"; drop APP0 to APP13,
  APP15 and comments; truncate after the first end-of-image marker,
  because `img-parts` keeps everything after it.
- PNG: keep the image, palette, transparency, colour and animation
  chunks; drop text chunks, `eXIf`, `tIME`, `iCCP` and `pHYs`.
- WebP: keep the image, alpha and animation chunks; drop `EXIF`, `XMP`
  and `ICCP`, and rewrite the `VP8X` flags in kyubi's own code.
- Orientation: a segment edit cannot rotate, so kyubi inserts a
  synthetic EXIF block holding only `Orientation`, one of eight constant
  byte strings.

`little_exif` is not used: its docs say unsupported types panic.

**Animated images.** For GIF, a small block filter of kyubi's own keeps
the loop extension and drops comment and other application extensions,
because re-encoding through `image` would re-quantize the palette. APNG
and animated WebP use the allow-lists above, because `image` cannot
encode them.

**HEIC and AVIF.** `image` has no HEIC decoder, and AVIF decoding needs
a C library, so FFmpeg's libraries decode them in a confined process
([D856](architecture.md#decision-records)), which can reach neither a
file nor the network. The pixels then go through steps 4 to 8 like those
of any other image: nothing the file said reaches the output, nor do the
other pictures in it, such as a map of depths, and the re-parse still
runs. A file that moves or can't be decoded is not converted. The review
panel then lists what was found in it and offers to send it as it is.

**SVG** ([D1375](architecture.md#decision-records), built 2027-01-02).
An SVG is a text, and holds more about its author than a photo does:
Inkscape writes the path the file was last exported to, with the user's
name in it, Illustrator its version and the document's history, and both
name layers as the user did. It can also name files and addresses, which
a browser fetches.

- By default the confined process draws it
  ([D930](architecture.md#decision-records)), and the pixels are sent as
  a lossless WebP on white. Nothing else of the file is.
- At original quality the SVG is sent after it has been written anew
  from what the core's lists keep: the elements, attributes and style
  properties that resvg draws (component 232, SG-1 to SG-8). Metadata,
  titles, comments, scripts, `foreignObject`, animation, style sheets,
  classes, event handlers and what editors keep for themselves go; an
  `id` stays only where something kept refers to it; an address stays
  only where it points into the file; an embedded picture is cleaned as
  a file of its own. The result is read again by the same rules, and
  what they would not keep is a finding.
- What is not drawn can stay then: a hidden layer, what lies outside the
  edge or under another shape. So can the names of fonts. The review
  says that the SVG itself is sent.
- A small WebP of it goes along as its thumbnail, encrypted where the
  room is.
- A damaged one, or one that asks for too much, can't be searched, so it
  is not sent. Where no process can draw one just now, it is not sent as
  a file instead.

The fixed quantization tables of kyubi's encoder mark images as sent
from kyubi, as Signal's and Element's re-encoders do (inferred). That is
accepted.

### Video, audio, documents and archives

- **Video.** QuickTime and MP4 files carry GPS coordinates, make, model,
  software, creation dates and encoder strings, and often a track that a
  phone or an action camera fills with the place second by second. They
  are cleaned in place by the core's keep lists
  ([D855](architecture.md#decision-records), AT-60 to AT-67): only the
  pictures, the sound and what a player needs for them stay, and
  everything else is written over with zeros, the samples of such a
  track among it. The pictures and the sound are not changed. Subtitles,
  chapters, a second view, a second sound and pictures that were cut
  away but are still in the file stay and are listed in the panel. What
  an encoder writes between the pictures is not read, so every video
  asks for a confirmation, and under
  `privacy.attachments.unstrippable = refuse` none is sent
  ([D80](architecture.md#decision-records)). Of a WebM video kyubi reads
  nothing, having no parser for it. It is sent as it is, only where that
  setting is `ask`, and only once the user has confirmed a line that
  says that kyubi can't tell what is hidden in it and removes nothing
  (D80, Q186; built 2027-01-02, and refused until then). The same holds
  for every file of a type that is not in the table below.
- **Audio** is cleaned by the core's keep lists
  ([D796](architecture.md#decision-records), AT-47 to AT-53): only the
  parts a player needs stay. Tags, covers, a recorder's own chunks, the
  times in an M4A file, the names of the software in its tracks and in
  an Ogg file, and every part no list names go. kyubi's walk removes
  them and `lofty` reads the result as well. What neither can read, a
  track of chapter titles among them, is listed in the panel, and so is
  sound that was cut away in an editor and is still in the file. The
  sound itself is not changed: many MP3 and AAC encoders write their
  name into it, and an M4A file with a cover keeps its length. kyubi
  records voice messages itself, with no tags, a fixed vendor string,
  the name `voice-message.ogg` and the body `Voice message`.
- **Documents and archives** are detected and warned about, never
  rewritten. A PDF's Info dictionary and XMP name authors and tools and
  carry dates with UTC offsets, and incremental updates keep earlier
  revisions (inferred). Office files name creators and editors. ZIP
  entries carry MS-DOS local times beside UTC extended timestamps, which
  together give the timezone, and the Info-ZIP `0x7875` field carries
  the UID and GID. `lopdf` and `zip` read them for the panel.

### File names, bodies and generated text

Original file names leak local times (`IMG_20261128_143012.jpg`), the UI
language ("Bildschirmfoto"), usage counters (`DSC_0412`) and the app a
file came from.

- **Neutral names.** By default the outbound name comes from the
  processed type alone: `image.jpg`, `image.png`, `video.mp4`,
  `audio.ogg`, `voice-message.ogg`, or `file.<ext>`, with the extension
  from a fixed allow-list keyed by the sniffed MIME type and `file.bin`
  as the fallback. The review dialog and
  `privacy.attachments.filename_mode` offer other names. The stem says
  what the item is sent as: `image`, `video`, `audio`, `voice-message`
  or `file`. The allow-list (`kyubi_core::attachment::MimeKey`, AT-1 of
  [verification.md](verification.md#17-attachment-decisions); written
  with the code on 2026-12-04 and waiting for the owner's review):

  | Sniffed type | Extension |
  |---|---|
  | `image/jpeg` | `jpg` |
  | `image/png` | `png` |
  | `image/gif` | `gif` |
  | `image/webp` | `webp` |
  | `image/heic` | `heic` |
  | `image/avif` | `avif` |
  | `video/mp4` | `mp4` |
  | `video/webm` | `webm` |
  | `video/quicktime` | `mov` |
  | `audio/ogg` | `ogg` |
  | `audio/mpeg` | `mp3` |
  | `audio/mp4` | `m4a` |
  | `audio/flac` | `flac` |
  | `audio/wav` | `wav` |
  | `application/pdf` | `pdf` |
  | `application/zip` | `zip` |
  | `text/plain` | `txt` |

  Every other type has no entry and is sent as `file.bin`. A kept name
  that is empty counts as not kept.

- **Names that differ** ([D583](architecture.md#decision-records),
  2026-12-23). Neutral names all collide when a receiver saves several
  files from a room. `privacy.attachments.filename_mode`, and the choice
  in the review dialog, say how a file is named:

  - `neutral` (default): as above.
  - `random`: sixteen hexadecimal digits from the operating system's
    randomness and the extension of the list above, `bin` for a type
    that is not on it. Each upload gets its own.
  - `hash`: the first sixteen hexadecimal digits of the SHA-256 of the
    bytes that are sent, after stripping, orientation and re-encoding,
    never of the original file, which would let anyone who holds the
    original check for a match. Whoever holds the original and writes it
    again as kyubi does, with the same settings, can still check. A file
    that is sent unchanged has the hash of the original, and the review
    dialog says so (Q871).
  - `original`: the file's own name.

  A hash is the same wherever the same file is sent. Whoever sees the
  name twice can tell that it is one file, in two rooms or from two
  accounts, also from the names alone, in a list of saved files or a
  screenshot. A random name says nothing of the kind. Under D23 either
  differs from the `image.png` other clients send, which is why
  `neutral` is the default.

- **`body` and `filename`.** The spec requires `body` in media events,
  so an empty body is not an option. With a caption, `body` is the
  caption and `filename` the name the file is sent under. Without one,
  `body` is that name.

- **Generated text in a fixed language.** Every string kyubi generates
  for others to read (voice-message and location fallbacks, poll
  fallbacks, `location attachment`) is a fixed English constant from one
  table in `kyubi-core`, whatever the UI language. Element Web's voice
  messages and matrix-js-sdk's location fallback do the same. The table
  (`kyubi_core::attachment::generated_text`, AT-5 of
  [verification.md](verification.md#17-attachment-decisions); since
  2026-12-04):

  | Kind | Text |
  |---|---|
  | `VoiceMessage` | `Voice message` |
  | `Location` | `Location` |
  | `LocationAttachment` | `location attachment` |
  | `PollFallback { question, answers }` | the question, then for each answer a line break, its number from 1, `.`, a space and the answer: `Tea?`, `1. Yes`, `2. No` on three lines |
  | `PollEnd` | `The poll has ended.` |

  The poll fallback is what matrix-sdk-ffi's `PollData::fallback_text`
  builds and what the clients on those bindings send as
  `org.matrix.msc1767.text`
  ([`bindings/matrix-sdk-ffi/src/timeline/mod.rs`](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/bindings/matrix-sdk-ffi/src/timeline/mod.rs)
  at the tag `matrix-sdk-0.20.0`, read 2026-12-04), and the shape of
  MSC3381's own examples for both the stable and the unstable start
  ([proposals/3381-polls.md](https://github.com/matrix-org/matrix-spec-proposals/blob/main/proposals/3381-polls.md),
  read 2026-12-04). Kyubi sends it in both shapes, so its polls read
  like theirs ([D23](architecture.md#decision-records)). The bindings
  take a poll end's text from the application, so the SDK's source does
  not show what those clients send there; `The poll has ended.` is
  kyubi's own constant ([Q140](open-questions.md#for-the-user)).
  `Location` and `location attachment` have no caller yet.

### Timezone in content

- `m.tz` in the profile is off by default and published only through the
  opt-in setting ([Q68](open-questions.md#for-the-user), answered
  2026-12-03).
- EXIF `OffsetTime*` is removed by the image pipeline, and an MP4 or
  QuickTime video's dates by its cleaning.
- Local times in file names are removed by neutral names.
- ZIP and PDF dates are listed in the panel.
- Generated text never contains a locale-formatted date. Where a time is
  unavoidable it is UTC ISO 8601.
- A future "send later" feature built on delayed events (MSC4140, merged
  as an MSC with its spec PR pending, search snippet only) takes
  relative delays with jitter, because a message that leaves at 09:00
  local time shows the timezone.

### Pasted images

GPUI's clipboard entries are strings, images (format, bytes, ID) and
external paths (checked in the
[gpui-pre 0.3.14 docs](https://docs.rs/gpui-pre/0.3.14/gpui/enum.ClipboardEntry.html)
by the research record). Pasted image bytes may be the source app's
original file with all its metadata, so they take the full pipeline.
Pasted paths are read as bytes and follow the file-name policy. Neither
becomes `AttachmentSource::File`.

*Built 2026-12-22* (`kyubi-ui`'s `workspace/pasted.rs`): a picture or a
file pasted into the composer, and a file dropped on the timeline, open
the review panel. A pasted picture has no name to keep. A Windows
screenshot arrives as a bitmap and is made a PNG before the pipeline
sees it. GPUI 0.3.0 gives no copied file on Linux (upstream wait
`gpui-clipboard-types`), only the text beside it (its X11 and Wayland
clipboards, read 2026-12-22).

### The pre-send review panel

Opening an attachment runs the processing step and shows a panel before
anything is uploaded (`privacy.attachments.review`, default `always`).
For each attachment it shows:

- the sending account, and whether the room is encrypted (if it is not,
  the homeserver and federation see the media);
- the outbound file name, `body`, MIME type, dimensions, size and
  duration;
- the generated thumbnail and blurhash;
- what was removed, and what remains that kyubi cannot remove.

Every element is reachable from the keyboard. Confirming sends. One key
toggles original quality and others choose how the file is named (D583).
An item that is not clean needs its own explicit confirmation, or is
refused when `privacy.attachments.unstrippable` is `refuse`.

*Built 2026-12-07 (M6 R5-A), rebuilt 2026-12-22:* `kyubi-ui`'s review
dialog (`workspace/attachment_review.rs`; its keys are in
[ui-and-keyboard.md](ui-and-keyboard.md#composer)) shows a small picture
made of the bytes that would be uploaded, the sending account, the name
from the core's `outbound_name`, the MIME type, dimensions and size, and
each kind of thing the parse of what would be uploaded found, in words.
Since 2026-12-26 it also names the sender of the message the file
answers. The event's `body` is the caption, or the name when there is
none, so neither is listed again. `alt-c` confirms every finding at
once, and does nothing while none is shown. An animation plays as it
will once sent, and a picture over the preview's bounds is not shown; a
line says so. While a send is under way, or waits for the answer to the
send-as question, nothing in the dialog can be changed, so what goes is
what it shows. Not shown yet ([TODO.md](../TODO.md)): whether the room
is encrypted, a duration, the thumbnail and blurhash (not generated),
and what was removed beside what remains. Since 2026-12-12
`privacy.attachments.strip`, `.original_quality`, `.filename_mode` and
`.review` are registered and read for the room with `.unstrippable` when
an item is prepared: the step runs under the room's `strip`, and the
dialog's original quality and way of naming start from the room's values
and replace them for one send. `privacy.attachments.review` is not
applied yet: the dialog opens for every file.

*Since 2027-01-02* the dialog also opens on a file that is forwarded as
it is ([D1372](architecture.md#decision-records)). Nothing of it was
fetched, so there is no picture and no list of things found, and a line
says that it was neither downloaded nor checked for metadata. Its type,
size and sides are those its sender declared. *Make a new copy* fetches
it and runs the processing step, as for every other file.

### Core and shell

Under D15 the decisions are `kyubi-core` functions over a plain-data
inventory, and the shell does the parsing and the byte work. The
[crate map](architecture.md#crate-map) gives attachment processing to
`kyubi-media`: decoding, orientation, metadata stripping, re-encoding,
thumbnails and blurhash. The format and image crates in the right-hand
column below are its dependencies
([dependencies.md](dependencies.md#kyubi-media-attachments)). The crate
map gives `kyubi-media` no matrix-sdk dependency, so building
matrix-sdk's attachment types and calling the profile API fall to
`kyubi-matrix` (inferred from the crate map), and the review panel is
`kyubi-ui`'s.

| Decision in `kyubi-core` | Shell work and its crates |
|---|---|
| What to do with an attachment (strip, re-encode, ask, refuse), from the inventory of segments and tags and the resolved settings | Parsing formats into that inventory: `img-parts`, `kamadak-exif` or `nom-exif`, `lofty`, `lopdf`, `zip` |
| Which segments and chunks to keep: the allow-list | Splicing bytes, truncating after the end marker, rewriting `VP8X` |
| The neutral name. Proof: every output is in the finite set of stems times extensions, uses only `[a-z0-9.-]`, and takes no input from the original name (the device-name proof pattern) | Sniffing the MIME type |
| `body` and `filename`, from the caption and the way the file is named (D583) | Drawing the random bytes, hashing what is sent; giving the send queue the bytes, the name and an `AttachmentConfig` |
| Generated fallback text. Proof: the output is a table constant joined with user-supplied fields only | Rendering the review panel (`kyubi-ui`) |
| The orientation transform, and the eight synthetic EXIF byte strings | Decoding, resizing, colour conversion and encoding (`image`, `moxcms`); blurhash (`blurhash`) |
| The **send permit**: a capability token issued only when the independently re-parsed inventory is clean, or the user explicitly confirmed an item that is not | Running ffmpeg; reading the clipboard |

The proofs belong in [verification.md](verification.md). Every row's
decision has its functions in `kyubi_core::attachment`
([verification.md §17](verification.md#17-attachment-decisions)): the
names, `body` and `filename`, the generated text and the send permit
since 2026-12-04 (AT-1 to AT-8), and the rest since 2026-12-07,
specified and proved that day (AT-9 to AT-17): `attachment_action` for
what to do with an attachment; `jpeg_verdict`, `png_verdict`,
`webp_verdict`, `gif_verdict`, `kept_places` and `webp_flags` for the
allow-lists; and `orientation_transform`, `orientation_exif`,
`orientation_block` and `orientation_of_block` for the orientation.
Where this section left a choice open the specification made a reading,
listed in verification.md for the owner: a fifth action for an item that
needs nothing done, what a video with nothing found and
`privacy.attachments.strip = false` mean
([Q161](open-questions.md#for-the-user)), which JPEG markers count as
coding segments, and that an upright image gets no orientation block.
Since 2026-12-07 `kyubi-media` calls them: its processing step sniffs an
item, parses it into the inventory, asks `attachment_action` and strips
by the keep lists. Since 2026-12-22 it re-encodes as well
([D290](architecture.md#decision-records)): it asks for the scaled size
and the output format (AT-20 to AT-23, AT-32) and for the samples to
clear and the kept name (component 96). Since 2026-12-26 HEIC and AVIF
go the same way ([D856](architecture.md#decision-records)). Since
2026-12-07 the account actor runs the processing step on an attached
file (`kyubi_matrix::account::attachments::prepare`) and the one upload
path takes the permit by value
(`kyubi_matrix::account::attachments::upload`, inventory row 46).

## Received media

**Decided** ([D841](architecture.md#decision-records), the owner's rules
of 2026-12-23). They hold for every picture, video, sound, sticker and
avatar that arrives, for its preview and for a thumbnail a server made,
in encrypted rooms and in others.

1. **All of it is hostile, whoever sent it.** The user wants to play a
   video from somebody they do not trust. A valid hash only says that
   the file is the one its sender sent, and a sender can put anything in
   it. So no setting, and no trust in a person or a server, loosens the
   rules below.
2. **It is decoded only in the locked-down process**: a process of its
   own that reaches no network, opens no file, starts no program and
   holds no key or token. It gets bytes and gives back pixels and sound,
   and kyubi checks the sizes it names before it uses them. It is
   sandboxed on Windows, Linux and macOS. Every file gets a new process,
   which ends with its answer, because a process that is broken into
   sees whatever else it decodes
   ([D850](architecture.md#decision-records)). That of an animation goes
   on answering for frames of that one file until it is closed
   ([D752](architecture.md#decision-records)). Decoding runs on the CPU,
   which keeps the graphics driver out of the sandbox. Where that
   process cannot be started or locked down, the file is shown as a file
   and not decoded.
3. **No decrypted or decoded byte reaches the disk unencrypted**, unless
   the user saves the file or opens it in another program. This covers
   temporary files, caches, a decoder's own scratch files, logs and
   crash reports. Giving a picture to the operating system so that it
   can show it, in a notification for example, counts as writing it,
   since kyubi cannot tell where the system keeps it. A copy to the
   clipboard is the user's own act.
4. **The hash comes first, except while streaming.** An encrypted file
   carries one SHA-256 of its whole ciphertext, and AES-CTR notices no
   change, so whoever serves the file can alter it without the key. The
   [Matrix specification](https://github.com/matrix-org/matrix-spec/blob/main/content/client-server-api/modules/end_to_end_encryption.md)
   says "Clients MUST verify the hash before using the file contents"
   (read 2026-12-23). Kyubi departs from that for one case, which the
   owner accepted: a video or sound may play while it downloads. The
   hash is checked once the whole file is here, the parts that seeking
   skipped included. A mismatch stops playback, says so and is final:
   nothing of that file is kept, saved, opened or forwarded. The same
   goes for a file whose hash has not been checked yet, with one
   exception the user can turn on: a message may name an encrypted file
   again without its bytes, address, key and hash
   ([D1372](architecture.md#decision-records)). Not one that is known to
   be altered.

What the process cannot promise: a fault in the operating system's own
isolation, and memory that the system writes to its page file. The
second is a matter for
[on-device data security](plans/on-device-data-security.md).

**Today** (read in the source on 2026-12-25):

- Rule 3 holds for pictures, avatars and files as far as was read and
  tested. They are kept in matrix-sdk's media store, which opens with
  the account's store key, and a plain file is written by "Save as"
  alone. Each asks the core for a `FilePermit` first (D638, since
  2026-12-25; [component 97](verification.md#97-received-files), RF-12
  to RF-17, proved). Two tests look for what goes round it:
  `media_on_disk.rs` in `kyubi-matrix` receives known pictures and
  searches the disk for them, and `inventory.rs` in `kyubi-e2e` lists
  every place that writes a file and finds a second caller of the
  functions that write received bytes, a second reader of the media
  store, and a store made without the account's key.
- Rule 4 holds for whole files: a file that does not have its hash is
  not shown, kept, saved or sent on. A video or sound plays while it is
  fetched, and one whose hash turns out wrong stops at once, picture and
  sound (D851; [component 168](verification.md#168-the-playing-process),
  VP-11 and VP-12, proved). `media_on_disk.rs` also plays files,
  encrypted and not, whole and broken off, and searches the disk.
- Rule 2 holds for pictures: avatars, previews, the viewer, stickers and
  thumbnails, as JPEG, PNG, GIF or WebP, since 2026-12-26 for the frames
  of animated ones, which are never written anywhere, and for the SVG
  pictures of messages and the code blocks tagged `svg`
  ([D930 to D933](architecture.md#decision-records), since 2026-12-26),
  which are drawn without their scripts and without anything they link
  to. Where `kyubi-decoder` is missing or cannot be confined, no
  received picture is shown. `clippy.toml` refuses the decoders
  everywhere else. The confinement was tested on Linux and Windows; the
  test for macOS has not run.
- One reader is outside it: what a received file gives away
  ([D580](architecture.md#decision-records)) is read from its metadata
  in the main process, and only the kinds of what was found are shown
  for other people's files ([TODO.md](../TODO.md)).
- The font files that a theme brings are no received media, but as
  hostile (D1005, D1006). They are used only after the user said yes to
  those very files, the locked-down process cleans them, and Kyubi looks
  at the result again before the system reads it. The system's own font
  reader then runs in Kyubi's process: that is what the question is
  about.
- Rule 2 holds for videos and sounds too: `kyubi-player`, one process
  for each file (D851). The picture that a sender sends along with a
  video is decoded like any other picture. The confinement was tested on
  Linux and Windows; the test for macOS has not run.

**How the rules are held.** What can be decided over plain data goes in
the core and is proved (D15); the rest is tested on every system.

| Rule | Proved in the core | Tested |
|---|---|---|
| 2 | a decode is allowed only under a permit, which is spent on one file, and the permit is given only while the process is up and reports that it is locked down | on Windows, Linux and macOS, the process itself tries to open a file, to connect and to start a program, and fails at each; the decoders are fuzzed, and so is what kyubi reads of the process's answers; `clippy.toml` refuses the decoders elsewhere |
| 3 | bytes of received media go to a place on disk only under a permit, given for an encrypted store or for a file the user chose | a picture with known bytes, encrypted and as pixels, is received, shown and closed, and a file is played, and then no file under the data, cache and temporary directories holds them; `clippy.toml` lists the functions that write files, so each place that calls one is named with its reason |
| 4 | the state of a stream: it reads "checked" only after every byte was hashed and the hash matched, a mismatch is never left, and saving, keeping, opening and forwarding its bytes need "checked"; a message that only names the file again (D1372) needs that the last fetch was no mismatch | a file altered in one byte plays, then stops with the warning, and leaves nothing behind |

## Links from outside Kyubi

[D711 and D712](architecture.md#decision-records), built 2026-12-26. Any
web page, mail or program can have the system hand Kyubi a link, with
any text in it, as often as it likes. What it can reach:

| What somebody could try | What holds it |
|---|---|
| A link that ends its quotes and brings a flag along | A start with `--open-link` takes that flag, one link and nothing else. Any other command line is refused, and the refusal does not repeat it (KL-13) |
| A text that a later parser reads in another way, or that looks like another link on screen | Visible ASCII of at most 4,096 bytes that the core's parser accepts (KL-14), and the question shows all of it |
| Having an account tell its homeserver that it looked at a room or a person | Nothing is asked of any account before the answer, and then only of the account the user chose (KL-17) |
| Bringing the question up under somebody's typing or clicking | No button is chosen, an answer counts only after a second in which nothing was pressed (KL-16), and an active window keeps its keys |
| Joining a room or writing to somebody | Asked again, as for a link in a message (LA-10) |
| Changing a setting | A link names a setting and never a value, and shows it (KL-1) |
| Sending something else through the way in | It takes one link of the length above, or the one word that asks for the list of profiles and connects nothing (D1340, CP-1), for two seconds, from the same user, and nothing else. It is a socket in a folder that only the user can enter, or a pipe that only the user may open and that refuses other computers |
| Catching the link on its way to the Kyubi that runs | The second start checks that the other end belongs to the same user before it writes |
| Learning which program opens these links | Both settings are off by default. On, every program of the user can read the entry, and some browsers let a page find out whether a computer opens a scheme. The settings say so |

What stays: a program that runs as the user can bring the question up
again and again, and other programs can read a link from the arguments
of the process that hands it over, for the moment that lives. The Kyubi
that such a process starts gets the link through its standard input, so
the link is not in the arguments of the one that stays. The link is
written to no file and no log line.

What Kyubi writes for the system names the path of its program and the
two schemes, and no account: under `HKEY_CURRENT_USER\Software` on
Windows, and in `kyubi-links.desktop` and `mimeapps.list` of the user's
own folders on Linux. An entry that starts another program is left
alone.

## Per-account isolation

R4 runs several accounts at once. Each account has its own instance of
everything below, and nothing on this list is shared between accounts
(**decided** by D4 and D6 where noted, otherwise **proposed**):

| Layer | Per account |
|---|---|
| HTTP | Its own `reqwest::Client` (D4), with its own connection pool and TLS session cache. Cookies are off, because reqwest's `cookies` feature is not enabled ([The one HTTP client constructor](#the-one-http-client-constructor)) |
| Tor | Its own SOCKS credentials and `isolated_client()` (D6) |
| Stores | Its own matrix-sdk store directory and cache path, opened with `sqlite_store_with_config_and_cache_path` (D4) |
| Keys | Its own random store key, and its session in the keyring under its `acct-id` (D14) |
| Media | Its own cache under `<data>/accounts/<acct-id>/media/`, and its own GPUI `ImageCache` entity. Cache keys are (account, mxc). No image is shared across accounts, even when two accounts see the same `mxc://` URI |
| Logs | A per-account tracing span keyed by `acct-id`, whose fields appear in every JSON Lines record inside it (D22). Log files, if enabled, are separate per account and encrypted at rest (D74) |
| Timing | Separate profiles connect separately (D134); within one, an independent random start delay where it is turned on; receipts and typing only from the focused account; no fan-out (D11, proposed) |
| Keys between accounts | Never copied, locally or over Matrix. Within one profile, an account that cannot decrypt an event has another signed-in account decrypt it in that account's own client, and shows the result with a shared-key badge (D46, `security.key_pool.enabled`, on by default; [accounts-and-crypto.md](accounts-and-crypto.md#the-local-key-pool)). Each account's store and backup hold only its own keys. Accounts in different profiles never pool. Replying to, quoting or reacting to a pooled message asks first, because it can link the accounts |
| Sending | The composer header always shows which account sends ([architecture.md](architecture.md#data-flow)), so a message is not sent from the wrong identity |

## At rest

### Store encryption and the keyring

D14 (**decided**): every matrix-sdk store is opened with a random
32-byte key.

- The store config is built, by default with
  `SqliteStoreConfig::with_low_memory_config(path)` (the
  `advanced.storage.store_profile` setting can choose
  `SqliteStoreConfig::new`,
  [accounts-and-crypto.md](accounts-and-crypto.md#store-configuration-with-many-accounts)),
  and then given `.key(Some(&key))`, which runs no key derivation. The
  store is opened through `sqlite_store_with_config_and_cache_path`.
  Both constructors and `key` are in matrix-sdk-sqlite 0.20.0's
  `src/lib.rs` (L126, L147, L210, checked 2026-11-29). `passphrase()` is
  not used, because it runs an expensive derivation on every open.
  `ClientBuilder::sqlite_store(path, Option<&str>)` is not used either,
  because it goes through `passphrase()`.
- matrix-sdk-sqlite encrypts values with XChaCha20-Poly1305 and hashes
  keys with keyed blake3, per table. This covers the state, crypto,
  event-cache and media stores
  ([research/tor-privacy.md](research/tor-privacy.md#6-local-protection-at-rest)).
- Keys live in the OS keyring through `keyring-core` 1.1.0 and one store
  crate per platform. Versions were checked on crates.io on 2026-11-28;
  see [dependencies.md](dependencies.md) for pins.

| Platform | Store crate | Note |
|---|---|---|
| Windows | `windows-native-keyring-store` 1.1.0 (Credential Manager) | Create entries with `persistence` set to `Local`. The crate's default is Enterprise, which roams the credential to the user's other machines ([crate docs](https://docs.rs/windows-native-keyring-store/1.1.0/windows_native_keyring_store/)). A credential blob may not exceed 2,560 bytes ([CREDENTIALW](https://learn.microsoft.com/en-us/windows/win32/api/wincred/ns-wincred-credentialw)) |
| macOS | `apple-native-keyring-store` 1.0.3 (Keychain) | |
| Linux and BSD | `zbus-secret-service-keyring-store` 1.0.1 (Secret Service), a copy that takes its connection (D990) | `linux-keyutils-keyring-store` does not persist across reboot and is not used for keys |

**Entry names (decided by D23; format proposed).** Service `kyubi`. User
`acct-<uuid>/store-key` and `acct-<uuid>/session`. Credential managers
show these names, so no MXID, homeserver or label appears in them.

**Session.** matrix-sdk does not persist access or refresh tokens
itself. kyubi serializes the `MatrixSession`, or the `OAuthSession`
(serializable since 0.20), into the `session` entry. When it does not
fit the keyring, as an OAuth session may not under Windows' 2,560-byte
limit, only the key stays in the keyring and the session is written
encrypted under it to `<data>/accounts/<acct-id>/session.enc`
([architecture.md](architecture.md#on-disk-layout)). Whether it fits is
[Q37](open-questions.md#settled-by-a-test-or-prototype): a password
login's session does (141 bytes against tuwunel, 2026-11-30); an OAuth
session is unmeasured.

*Built, 2026-11-30 (M2), in `kyubi_matrix::storage`:*

- **Entries.** The `SecretStore` trait holds the entries above, named by
  `SecretName`.
- **Stores.** Its implementations are `OsKeyring`, which writes with
  `set_secret` and, on Windows, `Local` persistence, read back in a
  test, and `FileStore`, the fixture credential store, in development
  builds only.
- **Keys.** `StoreKey` and `StateKey` are 32 random bytes from the OS
  generator (`chacha20poly1305`'s `try_generate`), zeroed on drop.
- **The session.** `session::persist` tries the keyring and, when the
  store refuses the value as too large, writes `session.enc` sealed
  under the account's store key and deletes the keyring copy. On the way
  back it deletes the file. `session::load` reads the keyring first,
  then the file. Under the passphrase every session goes to the file
  (ST-9).
- **Which store a run uses** is the core's answer
  (`choose_secret_store`, ST-19), which `kyubi` asks at its start.

**What the keyring protects.** It protects against other local users and
against theft of a powered-off disk, to the extent the login password
protects it. It does not protect against malware running as the user,
because an unlocked Secret Service collection or Credential Manager can
be read by that user's processes (inferred).

### Passphrase fallback

When no keyring store can be opened (no Secret Service on a headless or
minimal Linux), kyubi asks for one passphrase for the installation (D14
and [D392](architecture.md#decision-records), **decided**). On Tails a
Secret Service may open and forget its keys at shutdown, which this does
not cover ([Q690](open-questions.md#for-the-user)).

- Argon2id, from the `argon2` crate (0.6.0 on crates.io on 2026-11-28),
  derives a key-encryption key from the passphrase and a random 16-byte
  salt, with 64 MiB, 3 passes and 4 lanes, the second choice of
  [RFC 9106](https://www.rfc-editor.org/rfc/rfc9106#section-4). They are
  stored with the wrapped keys so they can be raised later, and numbers
  read back outside the core's bounds are refused before any memory is
  taken (ST-21).
- The state key and each account's 32-byte store key are sealed together
  with XChaCha20-Poly1305 under that key in `<data>/keys.enc`. Sessions
  are not in it: they stay in `session.enc`, sealed under the account's
  store key (ST-9).
- Once there is a `keys.enc`, it is used, also when a keyring opens
  later (ST-19).
- Where no keyring opens, there is no `keys.enc` and the installation
  has accounts, kyubi stops, says so and changes nothing: those accounts
  are sealed under the keyring's key, which no new passphrase opens
  (ST-20).
- A `keys.enc` always holds the state key. One that opens without it,
  beside a registry, is damaged: kyubi stops and moves nothing (ST-18).
- A new passphrase has at least 8 characters and is typed twice (ST-22).
  A lost one cannot be recovered; the window says so.
- *Built, 2026-12-23,* as `kyubi_matrix::storage::PassphraseStore`
  (`key_file.rs`) and
  [the passphrase window](ui-and-keyboard.md#the-passphrase-window).
  Every file kyubi seals is written with mode 0600 on Unix: whoever can
  read `keys.enc` can guess at its passphrase, at the cost of one
  Argon2id run a guess.
- The derived key passes to matrix-sdk through `.key()`. The SDK's own
  PBKDF2 passphrase path is not used.
- **It can be chosen beside a working keyring, changed and given up**
  ([D634](architecture.md#decision-records), *built 2026-12-23*):
  "Protect Kyubi with a passphrase", "Change the passphrase" and "Keep
  the keys in the system's keyring" in the palette, with buttons for
  each in the "Security" section of the settings. The keys stay the
  same, so nothing is encrypted again. A passphrase can be joined by key
  files. After the third wrong try in a row the next ones wait, up to 30
  seconds. `kyubi_matrix`'s `storage::key_move` moves the keys, and its
  tests cut every move short at each step and start again from there.
- `security.lock.key_storage` (application scope, values `keyring`,
  `passphrase`, default `keyring`) says what an installation without
  accounts begins with, and moves no keys (ST-24).

### Locking

With a passphrase set, kyubi can be locked
([D636](architecture.md#decision-records), *built 2026-12-23*): by hand
(`app::Lock`), after `security.lock.auto_lock_minutes` without a key,
click or pointer movement, with the system's screen
(`security.lock.lock_on_screen_lock`) and before the machine sleeps
(`security.lock.lock_on_sleep`, on by default). A lock ends the process,
and with it every key and message it had in memory; a new one asks for
the passphrase. While it is locked no message arrives.

What it does not cover: a program of the same user that waits for the
passphrase to be typed, and memory the system wrote to its swap or
hibernation file before the lock.

### kyubi's own caches

Media goes through matrix-sdk's media store, whose values and pages are
both encrypted (D630). Kyubi keeps no other copy of a received picture,
preview or avatar, and none in the clear but the file a user saves
([D637](architecture.md#decision-records)): `kyubi-matrix`'s
`media_on_disk` test and `kyubi-e2e`'s `inventory` test hold it to that.
kyubi's own files would cover what the SDK does not store: decoded and
resized images, and attachments kept for offline use (**proposed**, none
is built). The message search reads the message index, one of the
account's encrypted databases (below).

- Encryption is XChaCha20-Poly1305 through `chacha20poly1305` (0.11.0 on
  crates.io on 2026-11-28), with a random 24-byte nonce per file.
- Each purpose gets its own subkey, derived from the account's store key
  with a KDF and a purpose label such as `kyubi media cache v1`.
- File names are random UUIDs. A name derived from the `mxc://` URI
  would let a thief confirm that a known file is present. The map from
  mxc to file lives in an encrypted index.
- `<cache>/accounts/<acct-id>/` holds only data that can be rebuilt, and
  it is encrypted the same way.
- Files the user saves out of kyubi ("Save as") are plaintext by intent,
  in a location the user picks.

### Kyubi's state files

[D32](architecture.md#decision-records) (**decided**, 2026-11-30, from
[Q22](open-questions.md#for-the-user)): the files kyubi alone writes
that name accounts, homeservers, rooms or contexts are sealed.

- `<data>/accounts.enc` (the account registry) and
  `<data>/session/windows.enc` (the per-window layouts) each hold one
  JSON document sealed with XChaCha20-Poly1305 (`chacha20poly1305`)
  under the installation's state key, with a fresh random 24-byte nonce
  on every write. Files are replaced by writing a temporary file and
  renaming it. `<data>/accounts/<acct-id>/rooms.enc`, the account's own
  settings for rooms and spaces
  ([D146](architecture.md#decision-records)), is sealed the same way
  under the account's store key.
- `<data>/accounts/<acct-id>/settings.enc`, the account's own settings
  ([D620](architecture.md#decision-records)), is sealed under the state
  key, because they are read before the account starts. Its associated
  data names the `acct-id`, so that one account's file does not open in
  another's place.
- The state key is a random 32-byte key in the keyring under service
  `kyubi`, user `app/state-key`, created on first start; under the
  passphrase fallback it is wrapped in `keys.enc` like the account keys.
- A registry that does not open under the key stops startup and is left
  as it is ([Q389](open-questions.md#for-the-user)); a session layout
  that does not is handled as a rejected file
  ([ui-and-keyboard.md](ui-and-keyboard.md#persistence)).
- Files the user edits stay plain text with owner-only permissions: the
  application's and the profiles' settings, keymaps and themes. Named
  layouts were to be such files; since
  [D480](architecture.md#decision-records) they are sealed in their
  profile's entry of `windows.enc`, and none was ever written under
  `<config>`.

*Built, 2026-11-30 (M2), in `kyubi_matrix::storage::sealed`; the format
is proposed:*

- **Layout.** A sealed file is `KYS1` (the format's version), the
  24-byte nonce, then the ciphertext with its tag.
- **Associated data.** It is the file's purpose label
  (`kyubi accounts.enc v1`, `kyubi session/windows.enc v1`,
  `kyubi session.enc v1`, `kyubi thread memory v1`, `kyubi drafts v1`,
  `kyubi arrivals v1` and a hash of the room, `kyubi space list v1` and
  a hash of the space, `kyubi rooms.enc v1`), so a sealed file put in
  another one's place does not open.
- **Writing.** The file is written to a temporary name beside the
  target, flushed with `sync_all`, then renamed over it.
- **The thread memory** (2026-12-03, the threads module): which threads
  an account took part in or was mentioned in, keyed by room and root
  event ID, is one sealed value under the account's store key, kept as a
  custom value in the account's SDK state store, which stores custom
  values unencrypted (matrix-sdk-sqlite 0.20.0 `set_custom_value`). A
  value that does not open is read as an empty memory, and the next
  write replaces it.
- **The rooms an account was put out of** (2026-12-26,
  [D438, D439](architecture.md#decision-records),
  `kyubi_matrix::account::put_out`): the room and event IDs, who did it
  with the name they had, the reason, when, and whether it was seen, for
  at most 100 rooms the account was in and 100 it was never in, are two
  sealed values in the account's store, as its drafts are (labels
  `kyubi put out v1` and `kyubi other bans v1`). A value that does not
  open is read as an empty list. They go with the store when the account
  is removed.
- **The account's own messages that somebody else deleted** (2026-12-26,
  [D1081](architecture.md#decision-records),
  `kyubi_matrix::account::own_deleted`): the room, the IDs of the
  message, of its deletion and of the first deletion told with it, who
  deleted it with the name they had, the reason, when, and whether the
  user saw it, for at most the 100 latest, is one more such value (label
  `kyubi own deleted v1`). What the message said is not in it. Nothing
  is asked of the homeserver for the list, and nothing tells it that the
  user saw an entry. A value that does not open is read as an empty
  list. It goes with the store when the account is removed.
- **What the homeserver last said of a space's rooms** (2027-01-02,
  [D1440](architecture.md#decision-records),
  `kyubi_matrix::account::space_list`): the ID, name, topic, number of
  members, join rule, kind and `via` servers of at most 500 rooms is one
  such value for each space that was browsed, named by a keyed hash of
  the space's ID, which its label holds too. It is read when the browser
  of that space opens, by the same account alone, and asks the
  homeserver nothing. A value that does not open is read as none. It is
  deleted when the account leaves the space, or at the next start if it
  was left elsewhere meanwhile, and goes with the store when the account
  is removed.
- **The rooms whose member list was fetched whole** (2027-01-01,
  [D1271](architecture.md#decision-records),
  `kyubi_matrix::account::network_members`): their room IDs, and nothing
  else, are one more such value (label `kyubi member lists v1`). The
  store holds the lists themselves. It is written when a list came and
  when the map finds a room added or left. A value that does not open is
  read as an empty list. It goes with the store when the account is
  removed.
- **How often each reaction was sent** (2026-12-25,
  [D516](architecture.md#decision-records),
  `kyubi_matrix::account::reaction_uses`): at most 64 emoji or addresses
  of custom ones, each with a count up to 63, is one sealed value of the
  same kind, with the purpose label `kyubi reaction uses v1`. It has no
  time, room or person, and is written after a reaction was sent from
  this computer. It is deleted when `messages.reactions.most_used` is 0
  for the account, and goes with the store. A value that does not open
  is read as no counts.
- **The drafts** (2026-12-22, [D412](architecture.md#decision-records),
  `kyubi_matrix::account::drafts`): the unsent text of each room's and
  thread's composer, with the user and room IDs it mentions and the
  event ID it answers, is one sealed value of the same kind beside the
  thread memory. It is written half a second after typing rests, and at
  once when a draft is emptied or the window closes. Anyone who can open
  the account's store reads messages in it already; what is new is that
  text the user never sent is kept, until it is sent or deleted, or
  until the next start once the account has left the room. A value that
  does not open is read as no drafts, and the next write replaces it. It
  goes with the store when the account is removed.
- **When messages came in** (2026-12-25,
  [D709](architecture.md#decision-records),
  `kyubi_matrix::account::arrivals`): for each joined room, the newest
  1,000 events by a hash of their IDs, with the time each came in, by
  this device's clock, or none. It is one sealed value for each room
  beside the drafts, under a name that is a hash as well, and no value
  opens in another room's place. Both hashes are keyed by the account's
  store key, so nobody without it can tell which room or event one
  stands for; how many rooms there are can be counted, as in the store
  itself. What is new to someone who can open the store is when this
  computer was on and connected, which the store did not say. It is in
  no log, snapshot, setting or export and nothing sends it. A room's
  goes when the account leaves the room, or at the next start where it
  was left meanwhile, and all go with the store. A value that does not
  open is read as none, and the next answer of the server replaces it.
- **The registry.** `Registry::load` reports a file that does not open
  or parse as `Unreadable`, never as empty, so the caller can keep it
  aside.
- **The owed verifications** (2026-12-25,
  [D873](architecture.md#decision-records),
  `kyubi_matrix::account::identities`): the user IDs of the people the
  user asked to verify again after their identity changed, until they
  are verified, are one sealed value like a room's drafts. A value that
  does not open is *not* read as none: the account then holds back what
  is encrypted, and says that it could not read them. The way out is to
  sign the account in anew. **Reviewed for what leaves the machine:**
  nothing new does. The notice is worked out from the account's own
  store, dismissing it or going on without is told to nobody, and the
  member list it needs is the one the SDK asks for before it encrypts.
  Only the user's own press sends a verification request, to the person
  alone.
- **The window layouts** (2026-12-18, D110, in
  `kyubi_matrix::storage::windows`; per profile since 2026-12-20, D118).
  `session/windows.enc` holds one entry for each profile, with the
  profile's name and its window's layout: each panel's view name, the
  `acct-id` of its account, and for a room or thread panel the room ID
  and the thread root's event ID, with marks, links, focus and focus
  history as paths into the tree; whether each timeline's member list is
  shown; and for each account of the window, by `acct-id`, the room IDs
  of the spaces folded in its navigator and, for the account the
  navigator browses, the room ID of the space it browses. Since
  2026-12-26 (D982) an entry also holds the numbers of the networks that
  the user marked as home on the privacy dashboard, sixteen at most:
  they name an internet provider, never an address. Since 2027-01-02
  (D1385) it also holds the words that the user added to their
  dictionary, which may be names of people and places. A window writes
  over its own profile's entry alone and writes the others back as it
  read them, so an account removed while another profile's window is not
  open stays named in that profile's entry until a window of that
  profile saves. The room and event IDs come from the panel's or the
  navigator's own account's actor, and at a restore each account is
  asked only about its own panels' rooms and its own navigator's spaces
  (D11). A file that does not open, does not parse or does not load as
  written is renamed to `windows.enc.rejected-N` before the next save,
  still sealed; the three newest are kept. When an account's removal
  finishes, every rejected copy is deleted, since a copy may name the
  account's rooms; the live file loses the account's panels with the
  next save, and while saving is off for the run it keeps them until a
  later run saves. A panel restored as a placeholder keeps its entry,
  IDs and fields this build does not read included, in the file until it
  is closed. Reads, writes and renames run off the UI thread through one
  writer, and their log lines carry outcomes and counts only. Nothing of
  the file leaves the machine. Since 2026-12-20 (D121) each profile's
  entry also holds its window's state (windowed, maximized or full
  screen), its restored position and size in logical pixels, and the
  uuid the operating system reports for the display it was on. These
  stay in the sealed file: no log line, span or error carries a
  coordinate, a size or a display's name or uuid; the one line about
  them, `layout.window_placed`, carries the state's name and whether the
  window had to be moved onto a display. Since 2026-12-23 (D480) it also
  holds the layouts the profile keeps under a name, in the same form and
  with the same IDs. A window lists its own profile's alone. An account
  that leaves the profile is taken out of them at once, not only of the
  live layout; of one that names it and cannot be loaded, the name alone
  stays. `layout.opened` and `layout.kept` carry counts, never a
  layout's name, which is the user's text and is in no accessibility ID
  either. The layout the last one opened replaced is kept in memory
  alone, with its unsent drafts, and an account that leaves closes its
  panels there too. For a profile view (D440) an entry holds the room ID
  and the person's user ID. Since 2026-12-25 (D682) an entry also holds
  the commands on several people or rooms that had not ended: the
  account's `acct-id`, what is done, the reason, and for each step the
  room ID or the address that was typed, the user ID, the name on screen
  and what came of it. A command goes from the file once it has ended,
  is cleared or is asked about again, and with its account. Nothing of
  it is in a log line.
- **The room settings** (2026-12-22, D146, in
  `kyubi_matrix::storage::rooms`). `rooms.enc` holds the room and space
  IDs of the rooms the account has settings of its own for, and those
  settings. The text is padded with spaces to a multiple of 4 KiB before
  it is sealed. A file that does not open stays in place, and the
  account's rooms take the safest values (D147) until the user discards
  it; it is then `rooms.enc.rejected-N`, still sealed, and the three
  newest are kept until the account is removed. Two log lines,
  `account.rooms_read` and `account.rooms_written`, carry the outcome
  only.
- **Tests** check that a second save writes a fresh nonce, and that
  neither the homeserver, the label nor the `acct-` prefix appears in
  `accounts.enc`.

### The SDK's databases

Since 2026-12-23 every page of an account's four databases, of their
logs and of their journals is encrypted
([D630](architecture.md#decision-records)), beside matrix-sdk's own
encryption of the values in them. Their schema, row counts, timestamps
and value sizes, which that one leaves readable, are no longer visible.

- **The message index is a fifth** (2026-12-25,
  [D890, D891](architecture.md#decision-records)): `messages.sqlite3` in
  the account's cache directory, a second copy of the text of the
  messages this computer has held, their senders' user IDs and their
  rooms' IDs. It has matrix-sdk's encryption of values nowhere, so the
  encryption of its pages is all that protects it. It holds messages
  after the event cache let go of them, those of people ignored since
  among them, and what an edited message said before, as the event cache
  does. It keeps no text of a message once this computer has learned
  that it was deleted, nor of that message's edits, and it is deleted
  with the account. Since 2026-12-26 it also holds old messages fetched
  for the search, as far back as `messages.search.history` says, up to
  `messages.search.max_disk` ([D893](architecture.md#decision-records));
  what is older than `messages.search.delete_after`, or has no space, is
  deleted and overwritten ([D894](architecture.md#decision-records));
  encrypted ones without a key as they came, until the key arrives; and
  which stretches of each room are missing. A room that is `off` has
  none of that, nor has one that the account left, where the account is.
  A file beside it, `messages.behind`, says at most that the index has
  to catch up or be made anew.
- **A search reads the index of another account too** (2026-12-27,
  [D895](architecture.md#decision-records)), of the same profile and
  only while that account runs: in a room that both are in, that is not
  encrypted and whose history every member can always read, for what is
  older than the searching account's own index. Nothing is copied from
  one index to the other. In memory the accounts of a profile keep, for
  each other, which rooms they are in, what their settings want of them,
  and whom they ignore; none of it is logged or written to disk.
- **The key** is derived from the account's store key. It is handed to
  SQLite for each connection as it opens, by `kyubi-sqlite`, and is in
  no file.
- **No database opens without it.** Under `<data>/accounts` and
  `<cache>/accounts`, a connection for which no key was given is
  refused, and so writes nothing.
- **A database of an earlier kyubi is moved** when its account first
  starts: into an encrypted copy, which replaces it only once it was
  read back, compared and flushed to the disk
  ([verification.md, Encrypted databases](verification.md#130-encrypted-databases)).
  The first start takes longer by about 3 s for 270 MB (measured
  2026-12-23, a debug build on Linux with SQLite optimised). On Linux
  and macOS the original's space is overwritten afterwards, but not that
  of its log, a few megabytes at most; on Windows both are only given
  back. An SSD or a file system that writes elsewhere may keep old
  blocks in both cases, which only the encryption of the whole disk
  covers.
- **A database that cannot be moved** is used as it is until the next
  start, which tries again. The log's `account.database_moved` says so
  and why.
- **An account whose database is gone** beside a copy of it does not
  start, and leaves the files alone
  ([Q920](open-questions.md#for-the-user)).
- **The cost:** a small write transaction takes 0.12 ms instead of 0.08
  ms and a read by key 8 µs instead of 5 µs (the same machine).

### What value-level encryption leaves visible

A thief with the disk can still see:

- of a database that could not be moved yet, the SQLite schema, table
  names, row counts and value sizes, and which hashed keys repeat within
  a table;
- file sizes and modification times, including WAL activity, so roughly
  when each account was last used;
- the number of accounts, from the `acct-…` directories;
- the sizes of cached files, which can confirm that a known image was
  viewed;
- the size of `accounts.enc` and `session/windows.enc`, which are sealed
  under the installation's state key (D32), and so roughly how many
  accounts and windows there are;
- the size of `rooms.enc` and `settings.enc` in steps of 4 KiB, and so
  whether an account has many settings of its own;
- plain-text settings files of the application and the profiles, with
  the profiles' names. An account's, which could say who the user is, is
  sealed since 2026-12-23 ([D620](architecture.md#decision-records));
  blocks of a deleted file can stay on the disk until they are used
  again, and in backups;
- settings open
  [as text](configuration.md#editing-sealed-settings-as-text) while they
  are edited, without whose they are, and what the editor keeps of them;
- OS-level artefacts outside kyubi: notification history, swap and
  hibernation files, and the file manager's thumbnails of files saved
  out of kyubi.

Config files never contain tokens or keys.

*Searched, 2026-12-23*: two accounts of a local test server were signed
in, sent and received messages, and had settings, drafts and saved
window layouts. Every file of the data root, and every file name, was
then searched for the user names, the server's name and address, the
room IDs and the text of messages, as plain text, UTF-16, hexadecimal
and base64. Before the stores were encrypted whole (D630), matrix-sdk's
encryption store named the user in the keys of its `kv` table. With that
and with D620 nothing was found, while kyubi ran and after it quit, also
after an upgrade of a root with an old plain settings file that named
the user in a comment. The search does not see freed blocks of the disk,
and it was made on Linux alone.

### File permissions

*Built 2026-12-23* ([D633](architecture.md#decision-records)): at every
start, before anything in them is opened, kyubi looks at `<config>`,
`<data>` and `<cache>` (`kyubi`'s `folders.rs`), and the core decides
(`folder_step`, ST-23). A folder others can reach is made the user's
alone; one that belongs to somebody else, or that others can still write
to, stops the start with the reason; one on a drive that keeps no rights
is used. The event `folder.checked` says what was found.

- On Unix the folders have mode `0700` and files `0600`.
  `kyubi_core::storage::mode_acceptable` refuses a mode with any
  permission bit of the group or of everyone else
  ([ST-11 and ST-12](verification.md#20-storage-decisions)).
- On Windows, arti's `fs-mistrust` accepts all permissions and owners
  ([research/tor-privacy.md](research/tor-privacy.md#27-storage-windows-size)),
  so it checks nothing. kyubi sets an ACL on its directories that grants
  access only to the current user, SYSTEM and Administrators, and checks
  it at startup. The ACL is protected, so it inherits no entries from
  the parent directory, and files created inside inherit only these
  entries; the automation discovery file of a development build relies
  on that
  ([testing-and-automation.md](testing-and-automation.md#transport-discovery-and-the-token)).
  These Win32 calls go through the `windows` crate and live in
  `kyubi-platform` ([D35](architecture.md#decision-records), from
  [Q28](open-questions.md#for-the-user)).
  *Built, 2026-11-30, for the automation directory:*
  - `kyubi_platform::set_owner_only` sets the protected DACL
    `D:P(A;OICI;FA;;;<user SID>)(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)`.
  - `kyubi_platform::read_acl` reads a DACL back as plain facts: whether
    it is protected, and each entry's type, flags, mask and trustee.
  - A test checks that a file created inside the directory carries only
    the three inherited entries.
  - `kyubi-automation` and `kyubi-ctl launch` apply the ACL to the
    isolated root's `automation` directory.
  - Whether a set of facts is acceptable is a `kyubi-core` predicate,
    `acl_acceptable`
    ([verification.md §20](verification.md#20-storage-decisions), ST-1
    and ST-2).

### Secrets in memory

`zeroize` (1.9.2, a matrix-sdk dependency already) and `secrecy`
(0.10.3, whose last release was 2024-10-09) wrap store keys, SOCKS
credentials, recovery keys and passwords in kyubi's own code
(**proposed**). This is hygiene. It does not make secrets disappear:

- reqwest `HeaderValue`s holding the bearer token are not zeroized;
- serde and JSON buffers make copies;
- matrix-sdk keeps its own copies of tokens and keys;
- GPUI text-input buffers holding a typed password or recovery key are
  ordinary strings. The login and recovery views clear their models
  after use, but freed memory is not wiped;
- memory can be written to swap or a hibernation file.

#### Keys in memory

**Decided** ([D639](architecture.md#decision-records)),
*built 2026-12-25* as `kyubi_platform::secret_mem::SecretKey`. The keys
kyubi keeps for as long as it runs lie in pages the system is asked not
to write to its page file:

- each account's store key, and the page key of its databases;
- the state key, and the key of the log files made from it;
- what a passphrase was stretched to, and what its key files come to;
- the key of the tags in the log.

| System | Not paged out | Not in a dump | Not in a child process |
|---|---|---|---|
| Linux | `mlock` | `MADV_DONTDUMP` | `MADV_WIPEONFORK` |
| macOS and other Unix | `mlock` | no core dump at all (D632) | gone when the child starts its program |
| Windows | `VirtualLock` | [crash dumps](#crash-dumps) | a child gets no memory |

Where the system refuses, which an old Linux or a container may, the key
is kept all the same and the log says `keys.not_locked`, once at the
start. A key is wiped when it is dropped, and its place is used again.

It holds kyubi's own copies and no others: matrix-sdk, SQLite and the
ciphers at work have theirs in ordinary memory, a key passes through
such memory on its way from the keyring, and hibernation writes
everything down. Only full disk encryption helps against that.

### Crash dumps

**Decided** ([D632](architecture.md#decision-records)),
*built 2026-12-23* as `kyubi_platform::harden_process`, which `kyubi`
and `kyubi-tor` call first thing in a release build. The event
`process.hardened` says what the system granted.

- **Linux.** Neither program leaves a core dump. Both also call
  `prctl(PR_SET_DUMPABLE, 0)`: they cannot be attached to, and other
  programs of the user cannot read their `/proc/<pid>` files
  ([PR_SET_DUMPABLE(2const)](https://man7.org/linux/man-pages/man2/PR_SET_DUMPABLE.2const.html)).
  The desktop portal refuses its file dialogs and the system's dark mode
  to such a program, so a second `kyubi` process, which holds no secret,
  opens the connection to the message bus
  ([D990](architecture.md#decision-records)).
- **Windows.** `WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP)` and
  `WerAddExcludedApplication(<exe>, FALSE)` for the program that calls
  it. The second excludes it from Windows Error Reporting for the
  current user, in a list kept under HKCU that outlives kyubi
  ([WerAddExcludedApplication](https://learn.microsoft.com/en-us/windows/win32/api/werapi/nf-werapi-weraddexcludedapplication)).
  Whether it also suppresses `LocalDumps` that an administrator
  configured is [Q38](open-questions.md#settled-by-a-test-or-prototype).
  The process's access list keeps the user's other programs from reading
  its memory; an administrator's can.
- **macOS.** No core dump, and no debugger may attach. The system crash
  reporter writes a backtrace report, not a memory image (inferred).
  Such a report can contain panic messages, so kyubi's panic messages
  are fixed texts ([rust.md](implementation/rust.md#errors-and-panics)).
- What none of this stops: a program that runs as the user and waits for
  the keys to be typed, replaces kyubi's files, or attached before kyubi
  asked.

### Reports of freezes and crashes

**Decided** ([D1160](architecture.md#decision-records)). When the window
answers nothing for five seconds, and when kyubi's code panics, kyubi
writes a report under `<cache>/reports/`. It is encrypted as a log file
is (D635), named by the time alone, and one of at most ten.

| A report holds | It never holds |
|---|---|
| the time and how long the window was silent | a value of a log record |
| the functions the thread was in, with the source files' names and lines, and the program files' names and offsets | a path, which may hold the user's name |
| time, level, name and module of the last 100 log records | which account a record belongs to |
| a panic's message, if it is a fixed text in the source | a message made from values, which may quote anything |
| kyubi's version, the system and the processor's kind | the machine's name, or contents of memory |

- Nothing sends a report. The user reads, copies and deletes them in the
  log view; `kyubi reports` prints them.
- On Windows the stack of the window's thread is copied for the moment
  it takes to walk it. That copy may hold message text and keys. It is
  wiped before the function that made it returns, and so are the
  registers.
- On Windows only the program's own file is asked for functions' names,
  and its symbols are looked for beside it alone, whatever
  `_NT_SYMBOL_PATH` says: no server is asked.
- The recorder's copy of the key goes when kyubi ends, before the
  process does.
- `advanced.logs.reports` turns reports off. Those already written stay
  until they are deleted.

### Logs and the verified redactor

Logs follow [D22](architecture.md#decision-records) (**proposed**):
structured records, redacted before they are stored, that an agent can
read by outline without seeing their values.

- **Records.** Every log record is a `tracing` event recorded inside
  per-account spans keyed by `acct-id`. kyubi installs one layer of its
  own that serializes each event as one line of JSON (JSON Lines) with
  these members: the time (UTC), the level, the target (the module
  path), the event name, the fields of the spans the event is in, and
  the event's own fields. Every string value, in span fields and event
  fields alike, passes through `kyubi-core`'s redactor (below) before
  the record is stored or serialized, and the redacted form is what
  `kyubi logs`, `kyubi-ctl logs`, a snapshot and a log file take.
  Numbers and booleans pass unchanged. The layer serializes the records
  itself rather than through tracing-subscriber's `json` feature, which
  [dependencies.md](dependencies.md) does not enable, because redaction
  has to happen before serialization.
- **The values in the clear, for the log view alone**
  ([D155](architecture.md#decision-records)). Where redaction changes a
  value, the ring keeps the value as it was given beside the redacted
  one, in memory that is wiped when the record leaves the ring. The log
  view draws it, sorts by it and copies it when asked; nothing else
  reads it, and no unredacted record is written to disk. A value in
  which the redactor finds a credential (an `Authorization` header's
  value or an `access_token=`; LR-13 of
  [verification.md](verification.md#6-log-redactor)) keeps no such form.
  A clear value is cut at the redactor's length limit. The wiping covers
  the ring's own copy: the rows on screen, a copy being made and the
  redactor's input are ordinary memory that is freed and not wiped. So
  whoever can read the process's memory while kyubi runs finds in it the
  identifiers of up to 4,096 recent records, as they find the rooms and
  messages the window shows.
- **A person's public key.** matrix-sdk's record of a remembered
  identity has the person's public key in a field `master_key`. It is
  dropped like the fields named next (since 2026-12-25).
- **Dropped fields.** Before anything is redacted or stored, the layer
  drops every field named `device_id`, `curve25519_key`, `ed25519_key`,
  `scopes` (since 2026-12-22: matrix-sdk's record of an OAuth login has
  the new device's ID in it) or `identifier` (since 2026-12-23: its
  record of a password login has the name the user typed), from events
  and spans alike, whatever their target
  ([D78, D823](architecture.md#decision-records), Q115). matrix-sdk's
  `warn` events and its `OlmMachine` span carry the account's device ID
  and identity keys under these names, which the redactor has no
  category for. kyubi's own events never use the names, so matching by
  name alone loses nothing. *Built 2026-12-12* in `kyubi`'s `logs.rs`,
  with a test that pins the names and feeds the layer the SDK's shapes
  (a debug-formatted event field and an empty span field recorded
  later).
- **Devices in a library's record**
  ([D775](architecture.md#decision-records), **proposed**). The redactor
  has no category for a device ID, and matrix-sdk names other people's
  devices under many field names, such as `missing_devices_by_user`, and
  in a few texts. The layer replaces them with `<device::tag>`, a keyed
  hash like the redactor's own, before anything is stored, and keeps no
  clear form. A field counts by its name: one that holds `device`,
  `curve25519`, `ed25519` or `session_id`, or ends with `_key` or
  `_keys`, but for `state_key`; and so do the three that hold whole
  sessions, `session`, `sessions` and `errors_by_olm_session`. Until
  2026-12-26 these stood in the log and its files in the clear (B787),
  and the last three until 2027-01-02 (B1826). The errors of one module
  that name a device are replaced but for their kind. *Not covered*: a
  device ID that a library puts under another name or into a text the
  layer doesn't know, such as the address of a failed request about one
  device.
- **What a library says again**
  ([D774](architecture.md#decision-records), **proposed**) is held back
  and counted. The layer keeps a hash of each such record and one copy
  of it, redacted and in the clear as the ring does, for at most 512 of
  them.
- **Harmless warnings of libraries.** A few records that a library logs
  as `warn` or `error` report nothing wrong. The layer keeps them as
  `debug`, by a list in `kyubi`'s `logs/harmless.rs` that names each
  ([D772, D1433](architecture.md#decision-records), **proposed**). For
  two of them it compares the people whom the record names with the
  user's own accounts, and for two the time at which a message was sent
  with the clock, in memory.
- **Stable event names.** Each event's name is a written-out string
  constant given with the macros' `name:` argument (present in tracing
  0.1.44's `event!`, checked on docs.rs on 2026-11-29), never a format
  string. Names such as `net.client_built` or `tor.helper_exited` are
  illustrative; the real list is written with the code. A test pins the
  full list of names with the field names each carries, so a rename or a
  removal shows up in review. Field names are compile-time constants in
  tracing's metadata. Neither event names nor field names carry data,
  which is what makes them safe to show. The pinned list covers kyubi's
  own events, including the one that wraps the helper's stderr lines.
  Events from matrix-sdk and other dependencies pass through the same
  layer and the same redactor, but their names are whatever the
  dependency gives them.
- **What kyubi's own events say**
  ([D771](architecture.md#decision-records), *built 2026-12-26*). Only
  numbers, booleans and words written out in kyubi's source. A failure
  is told by its kind, its HTTP status and a Matrix error code from a
  fixed list, never by the error's text. A room is told by a number:
  each account counts its rooms from 1 as it meets them, afresh at each
  start. So the log does not show that two accounts share a room, and an
  equal number means nothing.
- **Where records go.** By default only into an in-memory ring buffer of
  a fixed number of records, shown in the log view (a table of the
  records in the clear; D155). In-memory logs receive the same memory
  hardening as the rest of kyubi
  ([D74](architecture.md#decision-records)): process dump and attach
  hardening, locked memory for the redactor's per-run tag key, zeroized
  pre-redaction scratch buffers, and zeroization on ring eviction and
  lock. In a development build, `kyubi-ctl logs` reads the same buffer
  through the automation endpoint (D25, inventory row 30) without
  requiring log encryption, except in tests specifically exercising log
  encryption (D74). `advanced.logs.to_file` (application scope, default
  `false`) also writes the records as **encrypted** JSON Lines files
  under `<cache>/logs/`, one file for each run, named by the time it
  started ([D635](architecture.md#decision-records),
  *built 2026-12-23*), so no file name contains an identifier (D23) and
  no activity timestamps, event names or dependency text sit in clear on
  disk (D74). Nothing reaches the disk while it is `false`.
- **The `kyubi logs` outline.** `kyubi logs <file>` reads an encrypted
  log file, opening it with the keys as kyubi does: from the keyring, or
  with the passphrase, asked for on the terminal or read from the file
  descriptor `--passphrase-fd` names (D74, D635); without a file it
  lists those there are. It prints for each record its time, level,
  target and event name, and the names and JSON types of its span fields
  and fields. It never prints a value. An agent uses the outline to find
  what happened, when and in which account's span, without reading
  content. How the command reaches the ring buffer of a running release
  build is not designed: a listening socket there would need its own
  exception to fail-closed rule 5, which D19 granted, and D25 keeps,
  only for the `automation` feature. Until that is settled, `kyubi logs`
  on a release build reads encrypted files only, and in a development
  build `kyubi-ctl logs` reaches the buffer through the automation
  endpoint.
- **Values by name, with permission.** `kyubi logs --show FIELD` prints
  the values of the named field only. An agent uses it only with the
  user's permission for the task. `kyubi-ctl logs --show` follows the
  same rule, except that the endpoint runs only on harness accounts
  ([testing-and-automation.md](testing-and-automation.md#gating-dev-builds-only)),
  so its values are synthetic and need no permission. The values either
  shows are the stored, redacted ones: an identifier appears as its tag,
  never in clear.
- **No switch turns the redactor off.** D22 passes every value through
  the redactor, so the earlier `privacy.logs.redact` setting is dropped
  (**proposed**). The level filter comes from the `advanced.logs.filter`
  setting, the `--log-filter` launch flag and, in development builds
  only, `RUST_LOG` ([D34](architecture.md#decision-records)); a filter
  can remove records, never the redaction of the ones it keeps.
- **The helper's log.** The `kyubi-tor` helper writes its log lines to
  stderr. kyubi wraps each line as a record of its own event, with the
  text as a redacted string field. arti already uses `safelog`.

**The redactor (proposed; to be proved with Verus).** `kyubi-core`
depends on `vstd` only, so it has no keyed hash and no randomness. The
redactor is therefore split in two:

1. `kyubi-core::redact::find` is a pure function from a string to the
   list of identifier spans in it, each with its kind.
2. `kyubi-core::redact::apply` takes the string, the spans and one tag
   per span. It replaces each span with `<kind::tag>` (D36). A tag is a
   validated type holding 4 to 16 characters of `[0-9a-f]`, so no tag
   can itself form an identifier.

The logging layer computes each tag outside `kyubi-core`, as a keyed
hash of the span's text under a key generated at startup. That is one of
D15's exception classes, work delegated to a library: the hash needs a
cryptographic crate and a key from the OS's random source. Finding spans
and replacing them stay in the core. The categories, the placeholder and
the no-residue property are decided by
[D33](architecture.md#decision-records), from
[Q25](open-questions.md#for-the-user). The spans cover:

- user IDs (`@localpart:server`, including historical localparts outside
  the current grammar);
- room IDs with or without a server part (newer room versions omit the
  domain; [spec appendices](https://spec.matrix.org/v1.19/appendices/));
- room aliases (`#alias:server`) and event IDs (`$…`);
- `mxc://server/id` URIs;
- each of these in percent-encoded form (`%40`, `%21`, `%23`, `%24`), as
  they appear in request paths;
- the values of `Authorization` headers and `access_token=` parameters;
- known server names: each account's homeserver host and the server part
  of each account's own user ID, passed in by the logging layer and
  matched only at hostname boundaries. A name without a `.` (and not a
  bracketed IPv6 literal) is not used, so no known name can match inside
  a placeholder (D33). Other server names are not redacted.

A name is redacted only once it is known, and a request's own records
hold its URL, so the account layer names each host before the first
request to it (*built 2026-12-15*): a login names the server part of a
user ID typed whole, the host it contacts first and the homeserver
`.well-known` answers with, then the server part of the user ID the
server gives; a restore names every account's homeserver host, and the
server part of its user ID where its session is read, before any of them
builds a client. The SDK writes its debug record of the discovered
homeserver before kyubi has the answer, so the logging layer takes that
host from the record's `homeserver_url` field. Until that date a login
named its hosts only after it had succeeded, so the records of its
requests, and of a login that failed, held the homeserver's host in
clear, and a user ID's server name with a port was never known. That was
true of every account and not only of the test harness's, whose host
`127.0.0.1` is a name like another.

A user ID then appears as, for example, `<user::3f9a>`. Lines stay
correlatable within one run and not across runs. The properties to
prove: no substring of `apply`'s output is accepted by `kyubi-core`'s
own identifier parsers, and text outside the spans is unchanged.
[verification.md](verification.md) states them.

**Limits.**

- The proof is relative to kyubi's grammar. An identifier split across
  fields, base64-encoded, or embedded in a format the grammar does not
  cover can survive.
- The redactor does not protect message bodies, because they must never
  reach a log in the first place. That rule is a code-review rule,
  backed by a test that sends a sentinel message body through every
  timeline path at `trace` level and asserts that it appears in no log
  line. It is not a proof.
- File, directory and keyring names never contain identifiers (D23), so
  paths in logs need no redaction.

### Screen capture

`privacy.screen_capture.exclude` (profile scope; default `true` on
Windows and `false` elsewhere, where the built-in "private" profile sets
it to `true`; [D42](architecture.md#decision-records)). The setting is
best effort, and the UI says so. On Windows it also keeps kyubi's window
out of Recall snapshots, which honour `WDA_EXCLUDEFROMCAPTURE`, and it
hides the window from screen sharing, which the setting's description
must say
([research/privacy-third-party-egress.md](research/privacy-third-party-egress.md#12-os-side-channels)).
The research record recommends `true` on Windows
([research/privacy-third-party-egress.md](research/privacy-third-party-egress.md#12-os-side-channels)),
and D42 makes it the default there
([Q103](open-questions.md#for-the-user), 2026-12-01). The cost is that
kyubi's window is blank in every screen share and screenshot, including
ones the user makes on purpose, so the first time that may happen kyubi
shows a notice saying why and how to turn it off.

| Platform | Mechanism | Limit |
|---|---|---|
| Windows | `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` on each window | Supported from Windows 10 version 2004. On earlier versions the call behaves as `WDA_MONITOR`, so the window shows without content in captures. It works only while DWM composes the desktop, and Microsoft states it is not a security feature ([docs](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity)) |
| macOS | `NSWindow.sharingType = .none` | Apple calls it a legacy constant, and ScreenCaptureKit on macOS 15 and later ignores it (search snippet only). kyubi sets it and labels it "no effect on current macOS" |
| Linux (Wayland, X11) | None | The UI says the setting has no effect |

The window handle comes from GPUI's `raw_window_handle::HasWindowHandle`
for `Window`. That impl was read on Zed `main`, not in the pinned
`gpui-pre` 0.3.14 snapshot
([Q39](open-questions.md#settled-by-a-test-or-prototype)). The Win32
binding crate is `windows` ([D35](architecture.md#decision-records));
the call stays in `kyubi-ui`, which holds the window.

*Built on Windows, 2026-12-01 (M4).* `privacy.screen_capture.exclude` is
registered with `max_scope = "profile"` and the default `cfg!(windows)`.
Its safe value is `true` (2026-12-22), which stands in for one that
cannot be read ([D147](architecture.md#decision-records)). The workspace
resolves it for the window's profile (`Context::Window`, `default` until
windows choose a profile) when the window opens and after every settings
write, and `kyubi_ui::capture::apply` sets `WDA_EXCLUDEFROMCAPTURE` or
`WDA_NONE`. A failed read keeps the window hidden and says so in the
status line. What a failed read and a missing settings store give is a
core decision, `kyubi_core::capture::capture_exclusion`
([SC-1 to SC-4](verification.md#23-screen-capture-exclusion), verified
2026-12-01). Which notice the status line shows after the call is one
too, `capture_notices` (SC-5 to SC-8, verified 2026-12-23): a failed
read or call says so and holds the first notice back, and a value that
only stands in for one that could not be read is a failed read. The
first window hidden in a process shows the notice in the status line:
"This window is hidden from screenshots, screen sharing and Windows
Recall. To show it, set privacy.screen_capture.exclude to false." It is
a notice, not a refusal: it shows while no refusal does, until the next
successful edit, and the automation endpoint does not report it as a
refused action (the first version did, and `kyubi-ctl fixture login`
failed on it in T1b). A notice that still stands when its profile leaves
the window goes to the next hidden one (B471). Whether it was shown is
kept for the process only, because the window state file of D32 does not
exist yet, so the notice returns on every start (TODO.md). Evidence, on
Windows 11: `GetWindowDisplayAffinity` on the running window returned
`0x11`, and `kyubi-ctl screenshot` of the same window still wrote the
full 1200 by 780 frame, notice included, because automation screenshots
render GPUI's scene offscreen (D25). macOS (`NSWindow.sharingType`) is
not built.

### Clipboard

**Proposed.** Copying a recovery key, a security key or an exported-key
passphrase always marks the clipboard item as sensitive.
`privacy.clipboard.mark_messages` (room scope, default `false`) applies
the same marking to message text copied from that context. Marking is
the safer value, so its safety order is `true` ⊑ `false`: an untrusted
layer can turn marking on but never off. Images pasted *into* kyubi are
covered in [Pasted images](#pasted-images).
`privacy.clipboard.secret_clear_secs` (profile scope, default `45`)
clears a secret after that many seconds, but only if kyubi's item is
still the current clipboard content. A user's later copy is never wiped.

| Platform | Marking | Limit |
|---|---|---|
| Windows | Also place the registered formats `ExcludeClipboardContentFromMonitorProcessing` (any data), `CanIncludeInClipboardHistory` (DWORD 0) and `CanUploadToCloudClipboard` (DWORD 0) ([clipboard formats](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats)) | Keeps the item out of clipboard history and cloud sync. Any running process can still read the clipboard |
| macOS | The `org.nspasteboard.ConcealedType` and `org.nspasteboard.TransientType` markers ([nspasteboard.org](http://nspasteboard.org/)) | A convention that clipboard managers may honour or ignore |
| Linux | The MIME type `x-kde-passwordManagerHint` with value `secret` ([KDE D12539](https://phabricator.kde.org/D12539)) | A 2026 KDE bug report says current Klipper does not honour it (search snippet only). Other managers vary |

GPUI's `ClipboardItem` holds string, image and path entries with
metadata. As read on Zed `main`, it has no way to add an arbitrary
format. Secret copies therefore go through platform code in `kyubi-ui`
that bypasses GPUI's clipboard, unless the pinned snapshot turns out to
support custom formats
([Q40](open-questions.md#settled-by-a-test-or-prototype)).

*Built, 2026-12-07 (M6), on Windows.* GPUI's clipboard cannot carry the
marking (Q40, answered from source). `kyubi_ui::secret_clipboard` copies
a secret with Win32 calls of its own: the text as `CF_UNICODETEXT` and
the three registered formats of the table, each a DWORD 0. It keeps the
clipboard's sequence number after the copy, never the text, and the view
that copied asks it `privacy.clipboard.secret_clear_secs` later (45
seconds by default) to empty the clipboard, which it does only while
that number is still the clipboard's, read with the clipboard held open.
A copy another program makes in the moment between kyubi's close and its
read of the number would be taken for kyubi's (inferred, not tested). On
macOS and Linux the copy was refused with an error and nothing reached
the clipboard, until the marking there was built (below): a secret is
never copied unmarked. The one secret copied so far is the recovery key,
from the verification panel's one-time display
([accounts-and-crypto.md](accounts-and-crypto.md#recovery-and-key-backup)).

*Built, 2026-12-13 (M6), on macOS and Linux.* GPUI 0.3.14 cannot carry
the marking there either: gpui-pre-macos writes the string type and its
own two types, and gpui-pre-linux offers a fixed list of text types on
X11 and Wayland (source read 2026-12-13). `kyubi_ui::secret_clipboard`
therefore copies with platform code of its own:

- **macOS.** On the general pasteboard, `clearContents`, then the two
  markers of the table with empty data (nspasteboard.org's example),
  then the text as `public.utf8-plain-text`. Markers first, so a manager
  polling the change count never sees the text without them (inferred
  from AppKit's documentation, not tested). The copy's number is the
  change count after it; the clear empties the pasteboard only while the
  count is unchanged. Unlike the Windows clipboard the pasteboard cannot
  be held between that check and the clear, so a copy made in that
  moment would be wiped (inferred, not tested).
- **Linux, on the display GPUI is connected to** (GPUI's
  `compositor_name` and `graphical_environment`; headless, the copy is
  refused). The text is offered with the type
  `x-kde-passwordManagerHint` and the value `secret`, served by a thread
  on a connection of kyubi's own until another copy takes the selection
  or the clear gives it up; the thread then zeroes its copy of the text.
  On X11 an unmapped window owns `CLIPBOARD` from a server timestamp,
  and the clear gives it up at that same timestamp, which the server
  ignores once a later owner holds the selection. On Wayland the core
  protocol needs an input serial from a focused surface of the same
  connection, which GPUI keeps to itself, so the copy uses
  `ext-data-control-v1`, else `wlr-data-control-unstable-v1`; a
  compositor with neither (GNOME's Mutter, from its protocol list, not
  tested) refuses the copy. The clear destroys the source if it still
  holds the selection, after a `sync` with the serving thread; it never
  sets the selection to null, which would wipe a later copy. That
  destroying the selection's source empties the selection is what
  wlroots and KWin do, not what the protocol states.

The display connection is the one GPUI already uses (a local socket, or
whatever `DISPLAY` names), so nothing new leaves the machine. Nothing is
logged. The read-back test (`secret_clipboard::readback_tests`) reads a
copy from another program, and passed in CI on 2026-12-13: on Linux
under Xvfb with `xclip` and under a headless sway with `wl-clipboard`
(ci run 49159951445; the `ext` protocol, so the `wlr` fallback has not
run), and on macOS with `osascript` and `pbpaste` (ci-macos run
49159952528).

*Built, 2026-12-18 (D108), changed 2026-12-21 (D155).* The log viewer
copies records as JSON Lines, unredacted or redacted
([ui-and-keyboard.md](ui-and-keyboard.md#logviewer)). The unredacted
copy goes through `kyubi_ui::secret_clipboard`, marked whatever
`privacy.clipboard.mark_messages` says, and is refused where marking is
impossible (headless Linux, a Wayland compositor with neither
data-control protocol), the status line saying so and that the records
can be copied redacted; the status line calls such a copy "unredacted,
marked sensitive". It is not cleared after `secret_clear_secs`: the user
copied it to paste it elsewhere. The redacted copy, made to be handed
on, is a plain copy; it still holds `acct-id`s, numbers and whatever
free text the redactor has no category for. On Windows a marked copy
that fails after its text was placed empties the clipboard before
closing it, so a failed copy never leaves the text unmarked.

*Registered, 2026-12-12 (M6).* Both settings are in `kyubi-settings`
(`groups.rs`, group `privacy.clipboard`).
`privacy.clipboard.secret_clear_secs` is a `u32`, whose range is its
only bound so far ([Q268](open-questions.md#for-the-user)), as for
`privacy.timing.startup_delay_max_secs`; the verification panel reads it
at each copy of the recovery key, for its timer and its notice, and
takes the default of 45 when the settings cannot be read.
`privacy.clipboard.mark_messages` is registered with its scope and
safety order and read by nothing yet: a message's source is still copied
unmarked, and the setting's description says so (TODO.md).

*Whose copy it is, built 2026-12-22 (D351, proposed).* Every plain copy
names the account it is made as, and copies made in a text field of a
timeline or thread panel count as the panel's account's. Kyubi keeps
that name, the profile and a keyed hash of the text in memory until the
next copy, never the text, so that pasting it as another account can ask
first
([accounts-and-crypto.md](accounts-and-crypto.md#never-sending-from-the-wrong-account)).
Nothing of it is written beside the text on the clipboard, where every
other program could read it.

*Formatted text, built 2027-01-01 (D1330 to D1332).* A copy of a
message's text has the same text as HTML beside it, where something in
it is formatted. What the HTML may say:

- of a selection, nothing the plain text does not say, but for the
  address of a link that has a label. An address is left out where a
  masked spoiler hides any part of the link. Of a whole message, the
  text the window shows: the plain text beside it is the one its sender
  wrote for programs without formatting, which may differ;
- not who copied it, from which account or room, or with which program
  (D23). A person is their name. A link in the message to a room or a
  message keeps its address as any other link does, and that holds the
  room's ID. A code block names its language, as its sender wrote it. On
  Windows the format's `SourceURL` field is left out.

A paste reads HTML that another program, and so any web page, put there.
It is treated as a received message's:

- it goes through the same parser and the same verified sanitizer
  (component 16), and what comes out is Markdown text in the composer.
  Nothing is loaded: a picture becomes its description, and scripts,
  styles and buttons are dropped. So is what an element's own style or
  its `hidden` attribute hides (`display`, `visibility`, `opacity`, a
  font size of 0). Text hidden in another way, such as in the colour of
  its background, is pasted and stands in the draft;
- more than 512 KiB or 40,000 nodes, or what the sanitizer would
  shorten, is given up, and the plain text is pasted. So is work that
  has taken a quarter of a second, which is looked at while the HTML is
  parsed and between its blocks. Another program that does not hand its
  text over within 200 ms is not waited for;
- the address of a link is in the draft, where the user reads it before
  they send it;
- the question before a paste as another account goes by the plain text
  and comes first, whichever of the two is pasted.

On a Wayland compositor without data-control (GNOME's Mutter) the HTML
of kyubi's last copy stays in kyubi's memory, with a hash of the plain
text it belongs to, until the next copy. Other programs get the plain
text there, and their formatting is not read. On X11 and Wayland kyubi
serves a formatted copy itself, so it is gone once kyubi quits, unless a
clipboard manager has taken it.

*A redacted source, built 2026-12-26
([D1120](architecture.md#decision-records)).* The source panel copies a
message's source with stand-ins for names, IDs, servers, files and
words. It is a plain copy, made to be handed on, and it is not
anonymous: its shape is the message's, so somebody who was in the room
may recognise it, and with the real text it holds whatever people wrote
that Kyubi can't tell for a name. The panel draws the whole copy and
says so before it is made. It names another account of the user's as
theirs only when asked to, since that links the two
([Linkage between local accounts](#linkage-between-local-accounts)), and
never one of another profile.

*Vim's registers, designed 2026-12-23
([D562](architecture.md#decision-records)).* In the `vim` keymap preset
the composers of one account share registers, which hold message text.
They are in memory alone, go when the account does, are seen by no other
account, and never reach a log, a snapshot or a key context. A yank goes
to the clipboard as a plain copy of that account, under the rules of
this section, unless it names another register. What is deleted, changed
or replaced by a put stays out of the clipboard unless `"+` or `"*` is
named, since a clipboard history would keep every deleted word. A put
from the clipboard is a paste, with the question of D351.

*Plain copies, built 2026-12-15 (M6).* A message's source, a permalink
and a link are no secrets and are copied unmarked through
`kyubi_ui::clipboard`. GPUI's `write_to_clipboard` returns nothing, so
the status line used to say "copied" whatever happened. It now says so
only when the copy is known to be made, and otherwise "not copied". A
refused copy is not tried again. What each platform can tell (gpui-pre
0.3.14's sources, read 2026-12-15):

| Platform | How the copy is made | What kyubi knows of it |
|---|---|---|
| Windows | The Win32 calls of `kyubi_ui::secret_clipboard`, without the three marking formats | Each call answers. The copy is refused while a window of another program holds the clipboard open |
| macOS | That module's `NSPasteboard` calls, without the two markers | `setData:forType:` answers |
| Linux, X11 | GPUI's copy, then a read of the clipboard | GPUI asks the X server who owns the selection before it answers the read, so the copy is made when the same text comes back. Missed: GPUI's serving thread gone while its window still owns the selection |
| Linux, Wayland | GPUI's copy | Nothing. `wl_data_device.set_selection` has no answer, and GPUI returns in silence when no window of kyubi has the focus or no key or button press has reached it. The status line says the text was sent to the clipboard, which does not say whether it took it |

The macOS and Linux rows rest on reading the sources; no copy there has
been made to fail.

*Copies automation asks for, built 2026-12-22
([D156](architecture.md#decision-records)).* While input of the
automation endpoint runs in a session that is not a fixture one, every
copy is refused, plain or secret, and a text field's copy and cut with
them (`kyubi_ui::clipboard::withhold`). A secret copied before is still
cleared on time.

## Defaults

All keys are provisional and must match
[configuration.md](configuration.md#initial-registry-outline)'s registry
outline. "Registry" means a per-account field in `accounts.enc`, not a
setting. Status: **D-n** is decided by that record, **P** is proposed.
"Fixed" rows have no setting, for the stated reason.

| Key | Default | Max scope | Merge | Status |
|---|---|---|---|---|
| `network.policy` (registry) | Chosen at onboarding from `network.connections.default_policy` | n/a | n/a | D6 |
| `network.connections.default_policy` | `direct`; onboarding preselects `tor-external` when Tails or Whonix is detected | profile | replace | P |
| `network.tor.required` | `false`; a [derived policy value](configuration.md#derived-policy-values) pins `true` on Tails or Whonix | application | tighten-only\* | P |
| `network.proxy.url` (registry) | none; entered by the user. kyubi never reads OS or environment proxy settings | n/a | n/a | D20 |
| Fixed: implicit proxies | `direct` clients call `.no_proxy()`; reqwest's `system-proxy` feature is banned. A hidden route would contradict the account's label | n/a | n/a | D20 |
| `network.tor.external_socks` (registry) | none; filled from detection | n/a | n/a | P |
| `network.tor.bridges` | `[]` | application | replace | P |
| `network.tor.transports` | `{}` | application | replace | P |
| `network.tor.detect_environment` | `true` | application | replace | P |
| `network.tor.dormant_when_idle` | `true` | application | replace | P |
| Fixed: SOCKS scheme | `socks5h` only. Local DNS on a Tor path is never correct | n/a | n/a | D6 |
| Fixed: per-account Tor isolation | One `isolated_client` per account. Sharing would break D6 | n/a | n/a | D6 |
| Fixed: third-party destinations over Tor | An isolated slot per destination host (its own credentials and reqwest client, and the helper's `per_destination` pin under `tor`), never the account's slot ([The egress decision](#the-egress-decision)) | n/a | n/a | D16 (details P) |
| Fixed: redirects | Every hop asks `kyubi-core`: no `https` to `http` except to `.onion` hosts, no other host on an isolated slot, at most 10 hops | n/a | n/a | P |
| Fixed: UDP under `tor` and `tor-external` | Refused by the egress decision | n/a | n/a | D16 |
| Fixed: certificate verification for `tor`, `tor-external`, `proxy` | Local roots alone (`Verifier::BundledRoots`), so the OS fetches no revocation data outside the proxy | n/a | n/a | P, [Q76](open-questions.md#settled-by-a-test-or-prototype) |
| Fixed: onboarding order | Network policy first; discovery on submit; discovery and login through a throwaway slot under Tor | n/a | n/a | P |
| Fixed: User-Agent | `matrix-rust-sdk`, exactly matrix-sdk 0.21.0's own default, set on the reqwest builder because `http_client()` bypasses it; a test compares it with the pinned SDK source. A configurable value would let a user stand out | n/a | n/a | D23 |
| `accounts.names.device` | none: no name at password or SSO login, none of kyubi's own for dehydrated devices, and a name an OAuth server derived cleared where the server allows ([Q12](open-questions.md#settled-by-a-test-or-prototype)). A generated or typed name only after the spec's warning | account | replace | D23 |
| Fixed: HTTP and TLS fingerprint | What matrix-sdk's default feature set produces: `accept-encoding: gzip` only; `http2_*` options at their defaults but for the pings of matrix-sdk 0.21 ([HTTP/2 and TLS](#http2-and-tls), D1170); aws-lc-rs provider; no cipher changes. The key exchange is the setting below. Checked by a golden test | n/a | n/a | D23 |
| `network.connections.key_exchange` | `post-quantum`: X25519MLKEM768 first, then P-384, as rustls 0.23.49 does by itself. `classical`, without the hybrid, for a network that cannot take the longer first message ([HTTP/2 and TLS](#http2-and-tls)) | account | replace | D720 |
| Fixed: OAuth client metadata | The minimum the server accepts: no `client_name`, never `logo_uri`, `tos_uri` and `policy_uri` only if a server requires one. Byte-identical across installs (P) | n/a | n/a | D23 (field list P) |
| Fixed: kyubi's own protocol identifiers | None by default: no kyubi-specific event type, account-data type or unstable identifier. A feature that needs one, such as settings sync ([Q18](open-questions.md#for-the-user)), is off and says so when turned on | n/a | n/a | D23 |
| `privacy.timing.startup_delay_max_secs` | `30` | application | replace | D11 (P) |
| `privacy.timing.within_profile` | `false` | account | replace | D134 (D) |
| `privacy.timing.apart` | empty | application | replace | D596 (P) |
| `privacy.timing.apart_min_minutes` | `5` | application | replace | D596 (P) |
| `privacy.timing.apart_max_minutes` | `30` | application | replace | D596 (P) |
| `accounts.connection.start_mode` | `auto` | account | replace | D595 (P) |
| `accounts.connection.idle_pause_minutes` | `0` | account | replace | D595 (P) |
| `privacy.url_previews.server` | `false`; never requested in encrypted rooms whatever the value | room | replace\* | P |
| `privacy.url_previews.client_fetch` | `false`; not in the first release | account | tighten-only\* | P |
| `privacy.url_previews.render_bundled` | `true`; images follow `privacy.media.autoload` | room | replace | P |
| Fixed: media route | Authenticated media through the account's client, bytes to GPUI. Any other route breaks the proxy guarantee | n/a | n/a | D6 |
| `privacy.media.autoload` | `joined` | room | replace\* | P |
| `privacy.media.check_own` | `downloaded`, which asks the homeserver for nothing; `fetch` downloads the account's own pictures to look at them ([D581](architecture.md#decision-records)) | room | replace | D581 |
| `privacy.media.mark_exposed` | `false` ([D582](architecture.md#decision-records)) | room | replace | P |
| `privacy.media.share_downloads` | `false`: each account downloads for itself ([D1205](architecture.md#decision-records)) | profile | replace | D1205 |
| `privacy.media.autoload_other_servers` | `true` | room | replace\* | D78 |
| `privacy.activity.read_receipts` | `private` (`none` sends no receipt, [D522](architecture.md#decision-records)) | room | replace\* | P |
| `privacy.activity.typing_notices` | `false` | room | replace\* | P |
| `privacy.tooltips.look_up` | `unencrypted`: what a link names is asked of the homeserver only for a link in a message that is not encrypted ([D713](architecture.md#decision-records)) | room | replace | P |
| `privacy.presence.publish` | `false` (offline before first sync) | account | replace\* | P |
| `privacy.profile.publish_timezone` | `false`; an opt-in, not a fixed "never" ([Q68](open-questions.md#for-the-user)) | account | replace\* | P |
| `privacy.identity_server.url` | none; `.well-known` advertisement ignored | account | replace | P |
| Fixed: pushers | None registered. A desktop client needs none | n/a | n/a | P |
| Fixed: analytics | None. No code exists to configure | n/a | n/a | P |
| Fixed: widgets, integration managers | Not loaded. No module exists in the first release; a future one adds `privacy.third_parties.widgets` or `privacy.third_parties.integration_manager`, default `false` | n/a | n/a | P |
| Fixed: MSC4268 history sharing on invite | On: the SDK default, kept by D12 and D46. A failed share waits for the user: retry, or invite without history (Q70). Sent to the inviter's own homeserver, so it needs only its inventory rows (31 to 36) | n/a | n/a | D12 (P) |
| Fixed: Tor helper outdated report | Shown when every exit of a give-up run had code 1 within `HELPER_OUTDATED_WINDOW_SECS = 120` of that instance's first `ready`, or before it ([Restart](#restart)) | n/a | n/a | P |
| Fixed: webviews | None. Element Call and widgets would bring their own network stack | n/a | n/a | P |
| `privacy.third_parties.calls` | Off until a calls module exists; a [derived policy value](configuration.md#derived-policy-values) pins `false` for `tor`, `tor-external` and `proxy` accounts ([D48](architecture.md#decision-records)) | room | tighten-only\* | D6, D16, D48 (the pin P) |
| Fixed: call ICE | Relay-only, with no `NoHost` or `All` value; TURN over TLS or TCP, no host or IPv6 candidates. The module does not ship before Q77's test ([Calls](#calls); Q77, Q80) | n/a | n/a | P |
| Fixed: links | `matrix:` and matrix.to parsed locally, never fetched; `magnet:` only copied; local paths refused; an address that passes for another site's always asks | n/a | n/a | P, D900 |
| `general.links.open_with` | `ask`: a panel at the link asks which browser opens it | room | replace | D900 |
| `general.links.leave_unasked` | `never`: a link that would leave Tor or the account's proxy asks | room | replace | D902 |
| `privacy.links.own_server` | `ask`: a copied link names the user's own homeserver only where the room's address is on it, or where no other server is there and the user agrees | room | replace | D1320 |
| `general.links.browsers` | empty: each browser found is offered | profile | replace | D900 |
| Fixed: client-side third-party fetches (previews, GIFs, map tiles) | None in the first release. If added: off by default, only on an explicit user action, isolated slot per destination under Tor | n/a | n/a | P |
| `notifications.details.content` | `generic` | room | replace\* | P |
| `notifications.details.show_encrypted_text` | `true`, which has an effect only where `notifications.details.content` is `full` | room | replace\* | D78, D503 |
| `notifications.details.show_room` | `false` | room | replace\* | D78, D503 |
| `notifications.details.images` | `false` | room | replace\* | P |
| `security.lock.key_storage` | `keyring`, with automatic passphrase fallback; read only while there are no accounts | application | replace | D14, D634 |
| `security.lock.auto_lock_minutes` | `0`, never | application | replace | D636 |
| `security.lock.lock_on_screen_lock` | `false` | application | replace | D636 |
| `security.lock.lock_on_sleep` | `true` | application | replace | D636 |
| `advanced.logs.to_file` | `false`; when `true`, encrypted redacted JSON Lines files under `<cache>/logs/` | application | replace | D22 (P), D74, D635 |
| `advanced.logs.reports` | `true`; when `false`, no reports of freezes and panics under `<cache>/reports/` | application | replace | D1160 |
| Fixed: log redaction | Always on. Every string value passes the verified redactor before a record is stored; the value in the clear is kept beside it in memory for the log view alone (D155), and the former `privacy.logs.redact` switch is dropped; `kyubi logs` shows names and types, and values only by name with permission | n/a | n/a | D22 (P) |
| `privacy.screen_capture.exclude` | `true` on Windows, `false` elsewhere; `true` in the built-in "private" profile | profile | replace | D42 |
| `privacy.clipboard.mark_messages` | `false`; secrets are always marked | room | replace\* | P |
| `privacy.clipboard.secret_clear_secs` | `45` | profile | replace | P |
| `privacy.attachments.strip` | `true`: images re-encoded with orientation applied and colour converted to sRGB | room | replace\* | P |
| `privacy.attachments.original_quality` | `false`; `true` uses the segment allow-list, never the raw bytes | room | replace\* | P |
| `writing.images.max_dimension` | `2048` (long edge, pixels; 1 to 16384) | room | replace | D85 |
| `writing.images.jpeg_quality` | `85` (1 to 100) | room | replace | D85 |
| `privacy.attachments.filename_mode` | `neutral`; values `neutral`, `random`, `hash`, `original`, from the safest | room | replace\* | D583 |
| `privacy.attachments.unstrippable` | `ask`; values `ask`, `refuse` | room | tighten-only\* | P |
| `privacy.attachments.review` | `always`; values `always`, `when-unclean` | room | replace | P |
| `privacy.attachments.forward_without_copying` | `false`: a forwarded file is fetched, looked through and uploaded anew | room, both rooms | replace\* | D1372 |
| Fixed: attachment source | the processed bytes only, through a wrapper API; never `AttachmentSource::File(path)`. A file forwarded as it is (D1372) has no source: its message names what is on the server | n/a | n/a | P |
| Fixed: thumbnails and blurhash | Computed from the processed pixels only | n/a | n/a | P |
| Fixed: generated fallback text | English constants from one `kyubi-core` table; UTC ISO 8601 when a time is needed | n/a | n/a | P |

\* Security-ordered: the setting has a safety order, safest value first.
For `privacy.media.autoload` it is `never` ⊑ `joined` ⊑ `all`; for
`notifications.details.content`, `generic` ⊑ `sender` ⊑ `full`; for
`privacy.attachments.unstrippable`, `refuse` ⊑ `ask`; for
`network.tor.required`, `privacy.clipboard.mark_messages` and
`privacy.attachments.strip`, `true` ⊑ `false`; for the other booleans,
`false` is the safe end. An untrusted layer, meaning a space layer the
user has not pinned or a condition block computed from room state, can
only move such a setting toward its safe end. The room-scope `replace`
toggles still take a per-room opt-in from the room's own table, which is
trusted, while a hostile space admin who attaches the room to their
space cannot loosen them
([configuration.md](configuration.md#layer-trust)).

Two related defaults belong to other documents and their keys are
registered there. The local key pool between the user's own accounts is
on by default within a profile and sends nothing (D46,
`security.key_pool.enabled`,
[accounts-and-crypto.md](accounts-and-crypto.md#the-local-key-pool)).
Settings sync is off by default ([configuration.md](configuration.md)),
and D23 keeps it off because its namespaced account data tells the
homeserver the client's name.

## Pitfalls checklist

For implementers. Each item is a mistake that looks harmless and breaks
a guarantee above.

- [ ] Every `reqwest::Client` comes from `kyubi_net::make_http_client`,
      and every `matrix_sdk::Client` from
      `kyubi_matrix::account::build_client`, which always calls
      `.http_client(..)`. `matrix_sdk::Client::new` silently builds its
      own unproxied client.
- [ ] `http_client(..)` makes matrix-sdk ignore its `user_agent`,
      `proxy` and certificate settings. Set them on the reqwest builder.
- [ ] The User-Agent is `SDK_DEFAULT_USER_AGENT`, matrix-sdk's own
      `matrix-rust-sdk`, and nothing else: never `kyubi`, a version, an
      OS or a suffix (D23). Leaving it unset sends none, which also
      differs from the SDK's clients. When bumping matrix-sdk, let the
      test against the pinned SDK source decide, not memory.
- [ ] Timeouts: `HttpSettings::apply_timeouts` runs only for clients the
      SDK builds itself. Set connect and read timeouts on the reqwest
      builder, long enough for circuit building. `RequestConfig`
      timeouts still apply per request to kyubi's client (tested
      2026-11-30;
      [Q41](open-questions.md#settled-by-a-test-or-prototype)), so
      `make_http_client` sets no client-wide timeout; the Tor values are
      still to be chosen.
- [ ] A Tor client has exactly one `Proxy::all(socks5h://…)`. No
      `Proxy::custom`: in reqwest 0.13.5 its `None` and error paths
      connect directly.
- [ ] Never `socks5://`. Never `localhost` as the proxy host.
- [ ] `direct` clients call `.no_proxy()`. Without it, `HTTP_PROXY` or
      `ALL_PROXY` from the environment routes traffic. Never enable
      reqwest's `system-proxy` feature; kyubi reads no proxy setting it
      was not given ([D20](architecture.md#decision-records)).
- [ ] Never set `unix_socket` or `windows_named_pipe` on a reqwest
      builder. Both clear every proxy.
- [ ] Set `.referer(false)`. reqwest sends `Referer` on redirects by
      default.
- [ ] Never pass a URL string to GPUI's `img()`. It fetches only while
      `NullHttpClient` is in place, and kyubi relies on that. Never call
      `set_http_client` or `with_http_client`.
- [ ] Never hand Matrix HTML to gpui-component's HTML or Markdown
      renderer. It can emit `img()` calls with remote URLs. Whether
      gpui-component 0.11 itself installs an HTTP client or fetches
      anything is unchecked
      ([Q42](open-questions.md#settled-by-a-test-or-prototype)).
- [ ] Never share a GPUI image cache or media cache entry across
      accounts.
- [ ] Secrets travel to `kyubi-tor` only over stdin, never in arguments
      or environment variables.
- [ ] The helper binds `127.0.0.1` only.
- [ ] arti can `exit(1)` on an obsolete consensus. Ship arti updates
      promptly; matrix-sdk stores must survive the GUI being killed at
      any moment (WAL).
- [ ] Pluggable-transport binaries are not shipped by arti or by kyubi.
- [ ] `fs-mistrust` checks nothing on Windows. Set and check ACLs
      yourself.
- [ ] Windows Credential Manager: create entries with `Local`
      persistence (the crate default roams), and keep each secret at or
      under 2,560 bytes.
- [ ] Keyring entry names, file names and log names use `acct-id`s only.
- [ ] The OAuth and SSO browser hop goes outside Tor. Never open the
      system browser for a Tor account.
- [ ] Never send a device display name kyubi chose (D23): no
      `initial_device_display_name` at password or SSO login, `None` to
      `dehydrated_devices().create`, and no name of kyubi's own after
      OAuth. Clear an OAuth-derived name only where the server allows it
      (Q12), and never by sending `""`, which Synapse stores and shows.
      A name goes out only after the user generated or typed it and saw
      the spec's warning.
- [ ] Never put `kyubi` in anything that leaves the machine: headers,
      device names, OAuth metadata, event types, account-data types or
      unstable identifiers (D23). A feature that needs a kyubi
      namespace, such as settings sync, is off by default and says so
      when turned on. Local file, keyring and log names may say `kyubi`.
- [ ] Call `set_presence(Offline, …)` before the first sync, not after.
- [ ] Never request `/preview_url` in an encrypted room.
- [ ] Reach the accounts of one profile only (D134), and do not fan an
      action out to several accounts at once (D11), after a Tor helper
      restart, on resume from sleep and on a network change.
- [ ] Every client sets `redirect::Policy::custom` that asks
      `kyubi-core`. reqwest's default follows 10 hops and an `https` to
      `http` downgrade; a custom policy replaces the hop limit, so the
      core function enforces it. `https_only(true)` is not the fix: it
      breaks `http://….onion` homeservers.
- [ ] A `connector_layer` cannot see the destination in reqwest 0.13.5.
      Do not design an egress check that depends on it.
- [ ] "Save as" never takes the sender's file name and extension as
      given: allow-listed extension, shell-interpreted types renamed,
      Mark-of-the-Web without `HostUrl`.
- [ ] Never log a message body, at any level.
- [ ] Give every log event a written-out `name:` constant and add it to
      the pinned list (D22). Never put data in an event or field name,
      and never add a way to write a record before the redactor runs.
      Only the log view reads a value's clear form (D155).
- [ ] Do not turn on reqwest's `cookies` or `hickory-dns` features in
      the main workspace.
- [ ] Calls must not activate for Tor accounts. WebRTC does not use the
      proxy. Any calls module uses relay-only ICE over TURN-TLS or TCP,
      with no host or IPv6 candidates, and LiveKit's own transport and
      OS fields are replaced ([Calls](#calls)). libwebrtc's media
      sockets and TURN lookups stay outside `kyubi-net`, so no calls
      module merges before a record grants that exception.
- [ ] Every new path off the machine adds its row to the
      [egress inventory](#the-inventory) before merge (D16). A path that
      contacts a host other than the account's own homeserver also
      passes the
      [third-party egress review](#third-party-egress-review). A request
      that skips the egress decision is a bug.
- [ ] Tor and proxy clients verify against local roots alone. The
      platform verifier lets the OS fetch revocation data outside the
      proxy (Q76).
- [ ] Never set `logo_uri` in `ClientMetadata`. The browser would fetch
      it from the project host, outside Tor. Send no `client_name`, and
      `policy_uri` or `tos_uri` only if a server requires one (D23).
      Keep the metadata byte-identical across installs.
- [ ] Do not build the account's `matrix_sdk::Client` before its network
      policy exists. `.well-known` discovery goes through the client it
      was given.
- [ ] Never open a message's link outside Tor for a Tor account without
      a warning the user saw or the consent of
      `general.links.leave_unasked` (D900, D902), never fetch matrix.to,
      and never linkify `file:` or UNC paths.
- [ ] Do not enable reqwest's `brotli`, `deflate` or `zstd` features or
      change `http2_*` options. Either changes kyubi's fingerprint.
      Never change cipher suites or the provider (D23). The order of the
      key exchange groups is `network.connections.key_exchange`'s alone
      (D720), set in `kyubi-net`'s `tls.rs`; never add a retry with
      another order.
- [ ] Never send an attachment through `AttachmentSource::File` or as
      the original bytes. Every attachment passes the processing step
      and the send permit; "send as file" is not a way around it.
- [ ] `image` does not apply EXIF orientation. Apply it before
      stripping, or the image is sent rotated.
- [ ] Truncate a JPEG after its first end-of-image marker on the
      original-quality path. `img-parts` keeps what follows it, such as
      motion-photo video.
- [ ] Compute thumbnails and blurhashes from the processed pixels, never
      from the embedded EXIF thumbnail.
- [ ] Generated message text is a fixed English constant with UTC times,
      never the UI language or local time.
- [ ] Run no media program of the user's system. FFmpeg's command line
      is a network client; Kyubi's own libraries work in a confined
      process (D852).
- [ ] Do not decide in a shell crate. A rule over plain data (policy
      allowed, URL accepted, restart delay, notification text) is a
      `kyubi-core` function (D15); the shell converts and carries out.
