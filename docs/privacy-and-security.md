# Privacy and security

This document designs requirement **R5**: "Privacy and security first:
no PII in device display names, built-in optional Tor routing, and the
rest" ([architecture.md](architecture.md#requirements)). It states what
kyubi protects, from whom, and how. It covers network routing (including
the `kyubi-tor` helper), the Matrix features that leak information and
kyubi's defaults for them, isolation between local accounts, and
protection of data at rest.

Status: **design only**. Each design element is marked **decided**
(backed by a decision record in
[architecture.md](architecture.md#decision-records)), **proposed** (the
recommendation, open to revision before code depends on it), or **open**
(a question in [open-questions.md](open-questions.md)). Facts come from
the research records [research/tor-privacy.md](research/tor-privacy.md),
[research/matrix-sdk.md](research/matrix-sdk.md) and
[research/gpui.md](research/gpui.md) unless another source is linked.
"Checked" below means a source, document or specification was read.
"Verified" keeps its glossary meaning: proved by Verus.

Setting keys in this document are **provisional**. They use the
`privacy.`, `network.` and `notifications.` prefixes and become final
when [configuration.md](configuration.md)'s setting registry exists.
Scope names and merge kinds are the glossary's.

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
- [Per-account isolation](#per-account-isolation)
- [At rest](#at-rest)
  - [Store encryption and the keyring](#store-encryption-and-the-keyring)
  - [Passphrase fallback](#passphrase-fallback)
  - [kyubi's own caches](#kyubis-own-caches)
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
  policies. kyubi sends a minimal device name and User-Agent (D7).
  Presence, typing and public receipts are off by default. Settings sync
  is off by default ([configuration.md](configuration.md)). Device trust
  and key backup are covered in
  [accounts-and-crypto.md](accounts-and-crypto.md).
- Does not defend: metadata the protocol requires (who is in which room,
  when events are sent, their sizes). The User-Agent `kyubi` identifies
  the client program. An operator who serves two of the user's accounts
  can link them through timing; D11 reduces this but cannot remove it.

**Other homeservers and federation.** Remote servers in shared rooms see
the user's ID, profile, membership, the metadata of every event, device
IDs and keys (which end-to-end encryption needs), public receipts,
typing and presence. Synapse has not exposed device display names over
federation since 1.59, but local users on the same server can still see
them (search snippet only, in
[research/tor-privacy.md](research/tor-privacy.md#4-matrix-specific-leaks-and-defaults)).

- Defends: kyubi never contacts a remote homeserver directly. Media is
  fetched through the user's homeserver over authenticated media, so the
  remote server sees that homeserver, not the user's address. Public
  receipts, typing and presence are off by default.
- Does not defend: anything visible in room state or event metadata.
  Several local accounts that act in the same room at the same moment
  can be linked by colluding servers (D11 reduces this).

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
    Key sharing between the user's own accounts honours the
    `shared_history` flag (D12,
    [accounts-and-crypto.md](accounts-and-crypto.md#sharing-room-keys-between-own-accounts)).
  - A space admin can add the user's room to their space. Space-scoped
    settings therefore must not be able to loosen a privacy setting
    ([configuration.md](configuration.md#scopes); see the open question
    on space-scope tightening in
    [open-questions.md](open-questions.md)).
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
  a browser.

**Other local OS users.** They share the machine but not the account.

- Defends: data directories readable only by the owner (see
  [File permissions](#file-permissions)). Store keys sit in the user's
  own keyring. The `kyubi-tor` SOCKS port accepts only per-account
  random credentials, so other users cannot borrow kyubi's circuits.
  Secrets never appear in a process's command line or environment, which
  other users can often read. On Linux both processes mark themselves
  non-dumpable.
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
  config files; `accounts.json`, which names homeservers; OS
  notification history; files the user saved out of kyubi; swap and
  hibernation files. The keyring is only as strong as the login password
  that protects it. kyubi recommends full-disk encryption and does not
  enforce it.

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
  are in [dependencies.md](dependencies.md), D2 and Q4.
- Cameras and people looking at the screen.
- Protocol metadata that Matrix requires servers to see.

## Tor

### Network policies

Every local account has exactly one **network policy** (glossary). It is
stored in the account registry `accounts.json`
([architecture.md](architecture.md#on-disk-layout)), not in a settings
scope. No profile, space or room file can change it. Changing it
rebuilds the account's `matrix_sdk::Client`. Tor is opt-in per account
and fails closed (D6, **decided**).

| Policy | Route | DNS | Label in the UI |
|---|---|---|---|
| `tor` | `socks5h://<user>:<pass>@127.0.0.1:<port>` to the embedded `kyubi-tor` helper | at the Tor exit | "Tor" |
| `tor-external` | `socks5h://<user>:<pass>@<host>:<port>` to the user's Tor (system tor, Tor Browser, Tails, Whonix) | at the Tor exit | "Tor (external)" |
| `proxy` | the user's proxy URL: `http`, `https` or `socks5h` | at the proxy | "Proxy, not anonymous" |
| `direct` | no proxy; reqwest built with `.no_proxy()` | local resolver | "Direct" |

Registry fields per account (provisional names): `network.policy`,
`network.tor.external_socks` (for `tor-external`), `network.proxy.url`
and `network.proxy.system` (for `proxy`).

**The `no_proxy` decision (proposed).** By default reqwest adds a system
proxy matcher that reads `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and,
with its `system-proxy` feature, the OS settings, unless the builder
sets an explicit proxy or calls `no_proxy()`. matrix-sdk's own
`HttpSettings::make_client` never calls `no_proxy()` (checked in
[reqwest 0.13.5 source](https://docs.rs/crate/reqwest/0.13.5/source/src/async_impl/client.rs),
lines 417 and 1423-1440;
[research/tor-privacy.md](research/tor-privacy.md#28-other-ways-to-route-through-tor)).
kyubi builds every `direct` client with `.no_proxy()`. A variable set by
some other program must not silently route a "Direct" account through a
proxy the UI does not show. A user who wants the system proxy picks
`proxy` with `network.proxy.system = true`, and the UI then labels the
account "System proxy, not anonymous".

**Proxy URLs are restricted (proposed).** `tor-external` accepts only
`socks5h`. `proxy` accepts `http`, `https` and `socks5h`. `socks5` and
`socks4` are refused because they resolve names locally ([DNS](#dns)).

**Global switch (proposed).** `network.require_tor` (application scope,
`tighten-only`, default `false`). When it is `true`, an account whose
policy is `direct` or `proxy` does not start, and onboarding offers only
`tor` and `tor-external`. It is forced to `true` when Tails or Whonix is
detected.

**Onboarding.** Onboarding asks for the policy of each new account. The
preselected answer is `network.default_policy` (application scope,
default `direct`, or `tor-external` when Tails or Whonix is detected).
An account whose homeserver is a `.onion` address can only choose `tor`
or `tor-external`.

### The one HTTP client constructor

Only `kyubi-net` builds a `reqwest::Client` (architecture boundary 3,
**decided**). Its entry point is
`make_http_client(account, NetworkPolicy)`. The recipe for each policy:

```rust
// Common to every policy.
let b = reqwest::Client::builder()
    .user_agent("kyubi")                       // D7: no version, no OS
    .min_tls_version(reqwest::tls::Version::TLS_1_2)
    .referer(false)                            // reqwest's default is true
    .connect_timeout(..).read_timeout(..);     // see "Timeouts" in the pitfalls
// tor: exactly one proxy, nothing else. tor-external uses the user's host:port.
let b = b.proxy(reqwest::Proxy::all(format!("socks5h://{u}:{p}@127.0.0.1:{port}"))?);
// proxy:  b.proxy(Proxy::all(user_url)?), or for the system proxy, no call at all.
// direct: b.no_proxy()
```

Cookies stay off: the `cookies` feature is not enabled. The client is
passed to matrix-sdk with `ClientBuilder::http_client(..)`. That call
makes the SDK ignore its own `proxy`, `user_agent` and certificate
settings, so all of them live on the reqwest builder
([research/matrix-sdk.md](research/matrix-sdk.md#7-custom-http-client-and-tor)).
Every non-test HTTP request matrix-sdk 0.20 makes goes through that
client: discovery, sync, media, OAuth and QR-login rendezvous. The
research record checked this in source.

**Enforcement (proposed details of a decided rule).** A workspace
`clippy.toml` lists `disallowed-methods` entries, each with `path` and
`reason` fields
([Clippy lint configuration](https://doc.rust-lang.org/stable/clippy/lint_configuration.html#disallowed-methods)):

| Disallowed path | Why |
|---|---|
| `reqwest::Client::new`, `reqwest::Client::builder`, `reqwest::ClientBuilder::new`, `reqwest::get` | Builds a client outside `kyubi-net` |
| `reqwest::blocking::Client::new`, `reqwest::blocking::Client::builder`, `reqwest::blocking::get` | Same, blocking API |
| `reqwest::ClientBuilder::unix_socket`, `reqwest::ClientBuilder::windows_named_pipe` | reqwest clears every proxy when either is set (checked in `src/connect.rs` of 0.13.5) |
| `matrix_sdk::Client::new`, `matrix_sdk::Client::builder` | Without `.http_client(..)`, matrix-sdk builds its own reqwest client inside the dependency, where the reqwest entries cannot see it |
| `matrix_sdk::ClientBuilder::proxy`, `matrix_sdk::ClientBuilder::user_agent` | Ignored when `http_client` is set; their presence would mislead a reader |
| `std::net::TcpStream::connect`, `tokio::net::TcpStream::connect`, `tokio::net::lookup_host`, `std::net::ToSocketAddrs::to_socket_addrs` | Raw sockets and local name resolution |

Exactly two functions carry
`#[expect(clippy::disallowed_methods, reason = "...")]`:
`kyubi_net::make_http_client`, and
`kyubi_matrix::account::build_client`. The second takes the `kyubi-net`
client by a newtype that only `kyubi-net` can construct, and it always
calls `.http_client(..)`. CI runs clippy with warnings denied. The lint
cannot see code inside dependencies, so a dependency audit backs it up:
`cargo tree -i` for `reqwest`, `hyper-util`, `ureq`, `isahc` and `surf`
in the main workspace, and a cargo-deny ban list for HTTP client crates
other than reqwest ([dependencies.md](dependencies.md)).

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
   name. The clippy rules above enforce this for kyubi's code.
6. **Test (proposed):** `kyubi-net`'s test
   `tor_policy_never_connects_directly` starts a fake SOCKS5 server and
   a plain TCP listener standing in for a direct destination. It sends
   requests to URLs of every shape kyubi uses: `https` and `http`, a DNS
   name, an IPv4 literal, an IPv6 literal, a `.onion` name, a
   non-default port, a redirect to another host. It asserts that the
   plain listener receives no connection and the SOCKS server receives
   every one. It then stops the SOCKS server and asserts that requests
   fail and the plain listener still sees nothing.
7. **Connect gate (proposed).** As a second barrier, each Tor client
   gets a `connector_layer` that refuses every connection while the
   supervisor's state for that account is not "up". reqwest 0.13.5
   applies user layers around the inner `ConnectorService`, which holds
   the proxy loop (checked in `src/connect.rs`,
   `ConnectorBuilder::build`). The gate therefore stops direct and
   proxied connections alike. It is untested, and the
   [restart](#restart) design depends on it. If a test shows the gate
   cannot be built this way, the fallback is to drop every Tor account's
   `Client` and reqwest client as soon as the helper's stdout reaches
   EOF, and rebuild them once the new helper reports `ready`.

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
    H->>A: create_unbootstrapped, OnDemand
    H-->>S: listening, port P
    S->>H: configure bridges and transports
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
away. The binary is located next to the `kyubi` executable, and its path
is not configurable. Its arguments carry only paths and a port hint:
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
| GUI to helper | `add_client {slot, user, pass}` | Creates one `isolated_client()` and maps the credentials to it |
| GUI to helper | `remove_client {slot}` | Drops the mapping. Open streams of that slot are closed |
| GUI to helper | `dormant {mode: "soft" or "normal"}` | Calls `TorClient::set_dormant` |
| GUI to helper | `shutdown`, or EOF on stdin | Exit cleanly. EOF covers a crashed GUI, so no helper is left orphaned |
| helper to GUI | `listening {port, protocol}` | Ready to accept SOCKS connections |
| helper to GUI | `bootstrap {frac, ready, blocked, text}` | Bootstrap progress |
| helper to GUI | `error {kind, text}` | A recoverable error, for example a pluggable transport that will not start |

<a id="restart"></a>**Restart.** The helper can die: a panic, or arti's
own `exit(1)` when the consensus marks its version obsolete (arti issue
[#1932](https://gitlab.torproject.org/tpo/core/arti/-/issues/1932),
still open when the research record was made). The supervisor notices
when stdout reaches EOF or the child exits.

1. It closes every Tor account's connect gate at once and marks those
   accounts "waiting for Tor".
2. It restarts the helper with `--port-hint` set to the old port, with
   backoff of 1 s doubling to 60 s.
3. It re-sends `configure` and every `add_client`.
4. If the helper got the old port back, the accounts' reqwest clients
   keep working, and the gates open on the first `ready` bootstrap
   event.
5. If the port changed, `kyubi-matrix` rebuilds each Tor account's
   `Client` with a new `kyubi-net` client. It restores the session from
   the keyring and reopens the same store. Open panels resubscribe. D5
   leaves this step unstated; this is the proposal.
6. After five exits within ten minutes, the supervisor stops retrying.
   It shows the exit status and a "Restart Tor" action. Repeated exit
   code 1 soon after bootstrap is reported as "this kyubi's Tor
   component may be out of date".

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
above). Q6 tracks embedding arti in process. D5 keeps the helper
regardless.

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
| Connect | `connect_with_prefs((host, port), &prefs)` on the slot's isolated client, then `tokio::io::copy_bidirectional`, flushing arti's buffered writes | Reply `X'04'` (host unreachable) or `X'01'` (general failure) |

Each phase has a read deadline of 10 s and a connection cap per slot
(proposed: 256). Unauthenticated connections are closed without detail.

Properties to prove, stated fully in [verification.md](verification.md):
the parser never reads past a declared length or the input buffer; a
connection is produced only for a pair present in the credential map;
and the only commands that can produce one are CONNECT with the three
address types above. `tor-socksproto` is not used: it is arti's least
stable layer, and the subset is small enough to prove.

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
  is inferred and not yet checked in `tor-guardmgr` (see
  open-questions.md).
- `tor-external` gives each account its own random SOCKS credentials
  too. C tor isolates streams by SOCKS authentication by default
  (`IsolateSOCKSAuth`, "On by default", checked in the
  [tor manual](https://gitlab.torproject.org/tpo/core/tor/-/raw/main/doc/man/tor.1.txt)).
  arti's own SOCKS proxy isolates by SOCKS authentication as well
  ([research/tor-privacy.md](research/tor-privacy.md#22-how-the-socks-bridge-works)).
- One-off destinations, such as client-side URL preview fetches if they
  are ever enabled, get a fresh `IsolationToken` for each destination.
  They use a slot flagged for per-destination isolation, never an
  account's slot. `isolate_every_stream()` is not used: its docs warn
  about cost and say it adds no privacy.
- Circuits do not stop timing correlation. D11 (proposed) makes accounts
  start syncing after independent random delays
  (`privacy.timing.startup_delay_max_secs`, default 30). Receipts and
  typing go only from the focused panel's account. No action fans out to
  several accounts at once unless the user asks, and then with jitter.
  These rules apply under every network policy, because colluding
  homeservers can correlate without Tor.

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
- Such an account can only use `tor` or `tor-external`, and nothing
  falls back to the clear web (fail-closed rule 4).
- Whether matrix-sdk discovery, the versions check and login work end to
  end against an `http://….onion` homeserver is untested: **open, Q14**.
- Federation between an onion homeserver and others is the server's
  concern.

### Bridges and pluggable transports

- Bridge lines are set in `network.tor.bridges` (application scope, a
  list of strings, default empty). They are applied through arti's
  `BridgesConfig`, which needs the `bridge-client` feature. The settings
  UI states that bridge lines are stored in a plain-text settings file.
- Pluggable transports need `pt-client`. arti does not ship transport
  binaries such as lyrebird (obfs4) or snowflake. The first release does
  not bundle them either (**proposed**). The user supplies paths in
  `network.tor.transports` (application scope, a map from transport name
  to executable path, default empty). Which binaries could be bundled,
  under which licences, is open (see open-questions.md).
- A `blocked()` bootstrap status links to these settings.

### Login without leaving Tor

matrix-sdk sends all of its own OAuth and QR-login traffic through the
account's client. The leak is the **system browser**: for OAuth
(MSC3861) and legacy SSO, the authorization page opens outside Tor, from
the user's real address and with the browser's User-Agent. MAS derives a
device name from that User-Agent, such as "Element on Safari for macOS"
([research/matrix-sdk.md](research/matrix-sdk.md#6-device-display-names-privacy)).

For accounts with a Tor policy (**proposed**):

1. kyubi never opens the system browser by itself. It shows the
   authorization URL with "Copy", a QR code, and the instruction to open
   it in Tor Browser.
2. A loopback redirect may not reach kyubi from Tor Browser (untested;
   see open-questions.md). kyubi therefore also accepts the final
   redirect URL pasted back into the login view and passes it to
   `OAuth::finish_login`, which takes a URL or a query string.
3. **QR login** is offered first when the homeserver supports it:
   `oauth().login_with_qr_code(..)`. The user scans with a device that
   is already logged in. The rendezvous traffic goes through the
   account's Tor client. MSC4108 is still open and MSC4388 was accepted
   on 2026-11-18
   ([research/matrix-sdk.md](research/matrix-sdk.md#5-authentication-verified-source)).
4. Password login (legacy) stays available. It never leaves the client.
5. After any OAuth login, kyubi renames the device at once (D7). Whether
   the rename persists on MAS-backed servers is **open, Q12**.
   `client_name` in the registered `ClientMetadata` is `kyubi`.

### Calls

MatrixRTC and LiveKit calls use WebRTC media over UDP and TURN, which
cannot go over Tor (inferred in
[research/tor-privacy.md](research/tor-privacy.md#3-fail-closed-network-policy)).
For accounts with a Tor policy the calls feature module never activates
(**proposed**). The rule uses the existing gates: the account's network
policy contributes an in-memory value `features.calls.enabled = false`
at `policy` scope for that account's contexts, so the module's *flag*
gate fails. For the `proxy` policy, calls are off by default, and
enabling them shows a warning: WebRTC does not go through an HTTP proxy,
so peers or the media server see the user's address. The feature itself
is in [features-and-mscs.md](features-and-mscs.md).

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

When Tails or Whonix is detected:

- `network.require_tor` is forced to `true`.
- New accounts default to `tor-external` with the detected endpoint.
- The `tor` policy is refused, because it would mean Tor over Tor.
- Per-account random SOCKS credentials still isolate accounts (Whonix
  asks applications to set a SOCKS user name for this reason).
- No Secret Service may exist, so the
  [passphrase fallback](#passphrase-fallback) applies.

## Matrix leak controls

Each control names its setting key, or says "fixed" with the reason
there is no setting. The [Defaults](#defaults) table collects them.

**Device display name (D7, decided).** The spec says "The display names
of devices are publicly visible. Clients should consider advising the
user of this"
([spec v1.19, device management](https://spec.matrix.org/v1.19/client-server-api/#device-management)).

- Password login sends `initial_device_display_name("kyubi")`.
  matrix-sdk sends none unless it is set. Dehydrated devices get `kyubi`
  instead of the SDK's default "Dehydrated device".
- After an OAuth login, kyubi calls `rename_device` at once (Q12).
- The setting is `privacy.device_name` (account scope, default `kyubi`).
- The rename view offers three choices. The first is `kyubi`. The second
  is a name from the **verified generator** in `kyubi-core`, proposed as
  `kyubi-<word>-<word>` from two fixed lists of 256 lowercase ASCII
  words. The third is a typed name, shown with the spec's warning.
- The generator's only input is random indices. The Verus proof is to
  show that every output belongs to the finite set the lists define,
  uses only `[a-z-]` and fits in 64 bytes, so no PII can flow into it.
- Typed names pass through a checker in `kyubi-core`, also to be proved.
  It flags the name if it contains any string from a caller-supplied
  list: the MXID localpart, the server name, the OS host name and the OS
  user name, compared case-insensitively over ASCII. The caller collects
  that list locally and never sends it anywhere.
- The specifications are in [verification.md](verification.md).

**User-Agent and headers (D7, decided).** `User-Agent: kyubi`, with no
version and no OS. It is fixed, with no setting, because a configurable
User-Agent becomes a fingerprint, and over Tor every kyubi user then
sends the same one. No `Accept-Language` header is sent; that reqwest
adds none by default is inferred. `Referer` is disabled.

**URL previews.** The spec advises clients to "consider avoiding this
endpoint for URLs posted in encrypted rooms".

- `privacy.url_previews.server` (room scope, default `false`) controls
  homeserver-generated previews through
  `/_matrix/client/v1/media/preview_url`. In encrypted rooms they are
  never requested, whatever the setting says (fixed).
- `privacy.url_previews.client_fetch` (account scope, default `false`)
  is the client fetching pages itself. It is not in the first release.
  If it is added, it goes over the account's network policy, with a
  fresh isolation token per destination under Tor.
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
  its own span model. A remote `<img src="https://…">` is dropped, and
  `mxc://` images follow the autoload setting. It is never passed to
  gpui-component's HTML or Markdown renderer, which could call `img()`
  with a URL.
- `privacy.media.autoload` (room scope, values `never`, `joined`, `all`,
  default `joined`). With `joined`, media and avatars in invites, room
  previews and the room directory wait until the user joins or clicks.

**Read receipts.** Private receipts (`m.read.private`, spec v1.4:
servers "MUST NOT send" them to others) are the default.
`privacy.receipts.public` (room scope, default `false`) opts in to
public receipts. Receipts are sent only from the focused panel's account
(D11).

**Typing.** `privacy.typing.send` (room scope, default `false`). When it
is on, typing notices still go only from the focused panel's account
(D11).

**Presence.** matrix-sdk's sync presence defaults to online. kyubi calls
`Client::set_presence(PresenceState::Offline, None, false)` before the
first sync (signature checked on
[docs.rs](https://docs.rs/matrix-sdk/0.20.0/matrix_sdk/struct.Client.html)).
`privacy.presence.publish` (account scope, default `false`) opts in.

**Timezone.** The `m.tz` profile field (spec v1.16) is never published
unless the user sets `privacy.profile.publish_timezone` (account scope,
default `false`). kyubi never reads the OS timezone to fill it.

**Identity servers.** `privacy.identity_server.url` (account scope,
default none). The `m.identity_server` entry in `.well-known` is
ignored. No 3PID lookup and no contact upload happen by default. Binding
a 3PID is an explicit action with the server's terms shown first.

**Pushers (fixed).** A desktop client receives notifications through
sync, so kyubi registers no pusher and has no pusher setting in the
first release. If UnifiedPush is added later: `format: event_id_only`, a
generic `device_display_name`, no `lang`, no `profile_tag`.

**Analytics and crash reporting (fixed).** There are none, so there is
no setting to turn them on. Crash reports stay local
([Crash dumps](#crash-dumps)).

**Integration managers and widgets (fixed).** Never loaded. There is no
widget or integration-manager module in the first release, so no setting
exists. A future module would add `privacy.widgets.enabled` and
`privacy.integration_manager.url`, default off. Widget state in a room
renders as a notice that names the widget type and loads nothing.

**OS notifications.** Notification content leaves kyubi's control. On
Windows the toast history is kept in a per-user database (inferred).

- `notifications.content` (room scope, values `generic`, `sender`,
  `full`, default `generic`). `generic` shows "New message" and the
  local account label, with no sender and no body.
- `notifications.images` (room scope, default `false`). Showing an
  avatar would mean writing a decrypted image file for the OS to read.
- The OS is never handed a URL to fetch.

**Settings sync.** Off by default. Application-scope settings are never
synced. See
[configuration.md](configuration.md).

## Per-account isolation

R4 runs several accounts at once. Each account has its own instance of
everything below, and nothing on this list is shared between accounts
(**decided** by D4 and D6 where noted, otherwise **proposed**):

| Layer | Per account |
|---|---|
| HTTP | Its own `reqwest::Client`, with its own connection pool and TLS session cache. Cookies are off (D4) |
| Tor | Its own SOCKS credentials and `isolated_client()` (D6) |
| Stores | Its own matrix-sdk store directory and cache path, opened with `sqlite_store_with_config_and_cache_path` (D4) |
| Keys | Its own random store key, and its session in the keyring under its `acct-id` (D14) |
| Media | Its own cache under `<data>/accounts/<acct-id>/media/`, and its own GPUI `ImageCache` entity. Cache keys are (account, mxc). No image is shared across accounts, even when two accounts see the same `mxc://` URI |
| Logs | A tracing span field carrying the `acct-id`. Log files, if enabled, are separate per account |
| Timing | An independent random start delay; receipts and typing only from the focused account; no fan-out (D11, proposed) |
| Keys between accounts | Off by default and in-process only (D12; [accounts-and-crypto.md](accounts-and-crypto.md#sharing-room-keys-between-own-accounts)). Q9 covers whether imported keys reach the other account's server-side backup and link the accounts |
| Sending | The composer header always shows which account sends ([architecture.md](architecture.md#data-flow)), so a message is not sent from the wrong identity |

## At rest

### Store encryption and the keyring

D14 (**decided**): every matrix-sdk store is opened with a random
32-byte key.

- The store is opened with
  `SqliteStoreConfig::new(path).key(Some(&key))`, which runs no key
  derivation, through `sqlite_store_with_config_and_cache_path`.
  `passphrase()` is not used, because it runs an expensive derivation on
  every open. `ClientBuilder::sqlite_store(path, Option<&str>)` is not
  used either, because it goes through `passphrase()`.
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
| Linux and BSD | `zbus-secret-service-keyring-store` 1.0.1 (Secret Service) | `linux-keyutils-keyring-store` does not persist across reboot and is not used for keys |

**Entry names (decided by D7; format proposed).** Service `kyubi`. User
`acct-<uuid>/store-key` and `acct-<uuid>/session`. Credential managers
show these names, so no MXID, homeserver or label appears in them.

**Session.** matrix-sdk does not persist access or refresh tokens
itself. kyubi serializes the `MatrixSession`, or the `OAuthSession`
(serializable since 0.20), into the `session` entry. The spine puts the
session in the keyring. A serialized OAuth session may exceed Windows'
2,560-byte limit. Whether it does, and whether the store crate handles a
larger secret, is open (see open-questions.md). If it does not fit, the
proposed fallback keeps only the key in the keyring and writes the
session encrypted under it to `<data>/accounts/<acct-id>/session.enc`.

**What the keyring protects.** It protects against other local users and
against theft of a powered-off disk, to the extent the login password
protects it. It does not protect against malware running as the user,
because an unlocked Secret Service collection or Credential Manager can
be read by that user's processes (inferred).

### Passphrase fallback

When no keyring store can be opened (no Secret Service on a headless or
minimal Linux, Tails without persistence), kyubi asks for one passphrase
for the installation (D14, **decided**; details **proposed**).

- Argon2id, from the `argon2` crate (0.6.0 on crates.io on 2026-11-28),
  derives a key-encryption key from the passphrase and a random 16-byte
  salt. Its parameters are chosen against
  [RFC 9106](https://www.rfc-editor.org/rfc/rfc9106) at implementation
  time. They are stored with the wrapped keys so they can be raised
  later.
- Each account's 32-byte store key is wrapped with XChaCha20-Poly1305
  under that key and stored in `<data>/keys.enc`. That location is not
  yet in the on-disk layout. Sessions are wrapped the same way.
- The derived key passes to matrix-sdk through `.key()`. The SDK's own
  PBKDF2 passphrase path is not used.
- `privacy.at_rest.key_storage` (application scope, values `keyring`,
  `passphrase`, default `keyring`) lets a user choose the passphrase
  even when a keyring exists. The keyring default falls back to a
  passphrase automatically, after telling the user.

### kyubi's own caches

Media goes through matrix-sdk's media store, which is already encrypted.
kyubi's own files cover what the SDK does not store: decoded and resized
images, the search index, and attachments kept for offline use
(**proposed**).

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

### What value-level encryption leaves visible

Neither matrix-sdk-sqlite nor kyubi's caches use page-level encryption
such as SQLCipher. A thief with the disk can still see:

- the SQLite schema, table names, row counts and value sizes, and which
  hashed keys repeat within a table;
- file sizes and modification times, including WAL activity, so roughly
  when each account was last used;
- the number of accounts, from the `acct-…` directories;
- the sizes of cached files, which can confirm that a known image was
  viewed;
- `accounts.json`, which names each account's homeserver, display label
  and network policy in plain text;
- plain-text settings files. Room and space tables in an account's
  settings are keyed by room ID
  ([architecture.md](architecture.md#on-disk-layout)), which shows which
  rooms the user customised. Whether the registry and those tables
  should be encrypted or keyed opaquely is open (see open-questions.md);
- OS-level artefacts outside kyubi: notification history, swap and
  hibernation files, and the file manager's thumbnails of files saved
  out of kyubi.

Config files never contain tokens or keys.

### File permissions

- On Unix, `<config>`, `<data>` and `<cache>` are created with mode
  `0700` and files with `0600`. At startup kyubi refuses to open a store
  whose directory is group- or world-accessible, and says why
  (**proposed**).
- On Windows, arti's `fs-mistrust` accepts all permissions and owners
  ([research/tor-privacy.md](research/tor-privacy.md#27-storage-windows-size)),
  so it checks nothing. kyubi sets an ACL on its directories that grants
  access only to the current user, SYSTEM and Administrators, and checks
  it at startup (**proposed**).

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

kyubi does not lock memory pages in the first release.

### Crash dumps

**Proposed.**

- **Linux.** Both `kyubi` and `kyubi-tor` call
  `prctl(PR_SET_DUMPABLE, 0)` at startup. A non-dumpable process
  produces no core dump, cannot be attached with `PTRACE_ATTACH`, and
  has its `/proc/<pid>` files owned differently
  ([PR_SET_DUMPABLE(2const)](https://man7.org/linux/man-pages/man2/PR_SET_DUMPABLE.2const.html)).
- **Windows.** At startup, kyubi calls
  `WerAddExcludedApplication(<exe>, FALSE)` for both executables. That
  excludes them from Windows Error Reporting for the current user, a
  list kept under HKCU
  ([WerAddExcludedApplication](https://learn.microsoft.com/en-us/windows/win32/api/werapi/nf-werapi-weraddexcludedapplication)).
  Whether it also suppresses `LocalDumps` that an administrator
  configured is open (see open-questions.md).
- **macOS.** The system crash reporter writes a backtrace report, not a
  memory image (inferred). Such a report can contain panic messages, so
  kyubi's panic messages are redacted (below).
- **kyubi's panic hook** writes a local crash report: the redacted panic
  message and a symbolized backtrace, with no memory contents. The
  report is never uploaded. The user can export it from the log view.

### Logs and the verified redactor

- Logging goes through `tracing`. kyubi installs one formatting layer,
  and every message and field passes through `kyubi-core`'s log redactor
  before it is shown or written. The helper's stderr goes through the
  same redactor. arti already uses `safelog`.
- By default logs live only in an in-memory ring buffer shown in the log
  view. `privacy.logs.to_file` (application scope, default `false`)
  writes them to `<cache>/logs/`, one file per `acct-id` plus one for
  the application. `<cache>/logs/` is not yet in the on-disk layout.
- `privacy.logs.redact` (application scope, default `true`) can be
  turned off for a debugging session. While it is off, the UI shows a
  persistent banner.

**The redactor (proposed; to be proved with Verus).** `kyubi-core`
depends on `vstd` only, so it has no keyed hash and no randomness. The
redactor is therefore split in two:

1. `kyubi-core::redact::find` is a pure function from a string to the
   list of identifier spans in it, each with its kind.
2. `kyubi-core::redact::apply` takes the string, the spans and one tag
   per span. It replaces each span with `<kind:tag>`. A tag is a
   validated type holding 4 to 16 characters of `[0-9a-f]`, so no tag
   can itself form an identifier.

The logging layer computes each tag outside `kyubi-core`, as a keyed
hash of the span's text under a key generated at startup. The spans it
finds cover:

- user IDs (`@localpart:server`, including historical localparts outside
  the current grammar);
- room IDs with or without a server part (newer room versions omit the
  domain; [spec appendices](https://spec.matrix.org/v1.19/appendices/));
- room aliases (`#alias:server`) and event IDs (`$…`);
- `mxc://server/id` URIs;
- each of these in percent-encoded form (`%40`, `%21`, `%23`, `%24`), as
  they appear in request paths;
- the values of `Authorization` headers and `access_token=` parameters.

A user ID then appears as, for example, `<user:3f9a>`. Lines stay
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
- File, directory and keyring names never contain identifiers (D7), so
  paths in logs need no redaction.

### Screen capture

`privacy.screen_capture.exclude` (profile scope, default `false`; a
built-in "private" profile sets it to `true`; **proposed**). The setting
is best effort, and the UI says so.

| Platform | Mechanism | Limit |
|---|---|---|
| Windows | `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` on each window | Supported from Windows 10 version 2004. On earlier versions the call behaves as `WDA_MONITOR`, so the window shows without content in captures. It works only while DWM composes the desktop, and Microsoft states it is not a security feature ([docs](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity)) |
| macOS | `NSWindow.sharingType = .none` | Apple calls it a legacy constant, and ScreenCaptureKit on macOS 15 and later ignores it (search snippet only). kyubi sets it and labels it "no effect on current macOS" |
| Linux (Wayland, X11) | None | The UI says the setting has no effect |

The window handle comes from GPUI's `raw_window_handle::HasWindowHandle`
for `Window`. That impl was read on Zed `main`, not in the pinned
`gpui-pre` 0.3.14 snapshot (see open-questions.md).

### Clipboard

**Proposed.** Copying a recovery key, a security key or an exported-key
passphrase always marks the clipboard item as sensitive.
`privacy.clipboard.mark_messages` (room scope, default `false`) applies
the same marking to message text copied from that context.
`privacy.clipboard.secret_clear_secs` (application scope, default `45`)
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
support custom formats (see open-questions.md).

## Defaults

All keys are provisional until [configuration.md](configuration.md)'s
registry exists. "Registry" means a per-account field in
`accounts.json`, not a setting. Status: **D-n** is decided by that
record, **P** is proposed. "Fixed" rows have no setting, for the stated
reason.

| Key | Default | Max scope | Merge | Status |
|---|---|---|---|---|
| `network.policy` (registry) | Chosen at onboarding from `network.default_policy` | n/a | n/a | D6 |
| `network.default_policy` | `direct`; `tor-external` when Tails or Whonix is detected | application | replace | P |
| `network.require_tor` | `false`; forced `true` on Tails or Whonix | application | tighten-only | P |
| `network.proxy.url` (registry) | none | n/a | n/a | P |
| `network.proxy.system` (registry) | `false`: `direct` uses `.no_proxy()` | n/a | n/a | P |
| `network.tor.external_socks` (registry) | none; filled from detection | n/a | n/a | P |
| `network.tor.bridges` | `[]` | application | replace | P |
| `network.tor.transports` | `{}` | application | replace | P |
| `network.tor.detect_environment` | `true` | application | replace | P |
| `network.tor.dormant_when_idle` | `true` | application | replace | P |
| Fixed: SOCKS scheme | `socks5h` only. Local DNS on a Tor path is never correct | n/a | n/a | D6 |
| Fixed: per-account Tor isolation | One `isolated_client` per account. Sharing would break D6 | n/a | n/a | D6 |
| Fixed: User-Agent | `kyubi`. A configurable value is itself a fingerprint | n/a | n/a | D7 |
| `privacy.device_name` | `kyubi` | account | replace | D7 |
| `privacy.timing.startup_delay_max_secs` | `30` | application | replace | D11 (P) |
| `privacy.url_previews.server` | `false`; never requested in encrypted rooms whatever the value | room | replace\* | P |
| `privacy.url_previews.client_fetch` | `false`; not in the first release | account | tighten-only | P |
| `privacy.url_previews.render_bundled` | `true`; images follow `privacy.media.autoload` | room | replace | P |
| Fixed: media route | Authenticated media through the account's client, bytes to GPUI. Any other route breaks the proxy guarantee | n/a | n/a | D6 |
| `privacy.media.autoload` | `joined` | room | replace\* | P |
| `privacy.receipts.public` | `false` (private receipts) | room | replace\* | P |
| `privacy.typing.send` | `false` | room | replace\* | P |
| `privacy.presence.publish` | `false` (offline before first sync) | account | replace | P |
| `privacy.profile.publish_timezone` | `false` | account | replace | P |
| `privacy.identity_server.url` | none; `.well-known` advertisement ignored | account | replace | P |
| Fixed: pushers | None registered. A desktop client needs none | n/a | n/a | P |
| Fixed: analytics | None. No code exists to configure | n/a | n/a | P |
| Fixed: widgets, integration managers | Not loaded. No module exists in the first release | n/a | n/a | P |
| `notifications.content` | `generic` | room | replace\* | P |
| `notifications.images` | `false` | room | replace\* | P |
| `privacy.at_rest.key_storage` | `keyring`, with automatic passphrase fallback | application | replace | D14 (details P) |
| `privacy.logs.to_file` | `false` | application | replace | P |
| `privacy.logs.redact` | `true` | application | replace | P |
| `privacy.screen_capture.exclude` | `false`; `true` in the built-in "private" profile | profile | replace | P |
| `privacy.clipboard.mark_messages` | `false`; secrets are always marked | room | replace\* | P |
| `privacy.clipboard.secret_clear_secs` | `45` | application | replace | P |

\* These toggles need a per-room opt-in, which `tighten-only` would
forbid. A space admin can attach any room to their space, so a value set
at `space` scope must still be unable to loosen them. Whether
configuration can restrict space-scope values of a `replace` setting to
tightening is open (see open-questions.md).

Two related defaults belong to other documents and their keys are
registered there. Key sharing between the user's own accounts is off by
default (D12,
[accounts-and-crypto.md](accounts-and-crypto.md#sharing-room-keys-between-own-accounts)).
Settings sync is off by default ([configuration.md](configuration.md)).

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
- [ ] Timeouts: `HttpSettings::apply_timeouts` runs only for clients the
      SDK builds itself. Set connect and read timeouts on the reqwest
      builder, long enough for circuit building. Whether `RequestConfig`
      timeouts still apply per request is untested (see
      open-questions.md).
- [ ] A Tor client has exactly one `Proxy::all(socks5h://…)`. No
      `Proxy::custom`: in reqwest 0.13.5 its `None` and error paths
      connect directly.
- [ ] Never `socks5://`. Never `localhost` as the proxy host.
- [ ] `direct` clients call `.no_proxy()`. Without it, `HTTP_PROXY` or
      `ALL_PROXY` from the environment routes traffic.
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
      anything is unchecked (see open-questions.md).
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
- [ ] Rename the device immediately after OAuth login (D7, Q12).
- [ ] Call `set_presence(Offline, …)` before the first sync, not after.
- [ ] Never request `/preview_url` in an encrypted room.
- [ ] Do not fan an action out to several accounts at once, including at
      startup (D11).
- [ ] Never log a message body, at any level.
- [ ] Do not turn on reqwest's `cookies` or `hickory-dns` features in
      the main workspace.
- [ ] Calls must not activate for Tor accounts. WebRTC does not use the
      proxy.
