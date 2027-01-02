# Plan: per-account VPN SOCKS5 proxy pools

Status: **built** on 2027-01-02 as
[D1390 and D1391](../architecture.md#decision-records), which decide
where they differ from this plan (researched 2026-12-09). What follows
is the plan as it was: the "VPN exits" sheet is its pool, the core's
rules are VX-1 to VX-10
([component 234](../verification.md#234-vpn-exits)) instead of `PP-1` to
`PP-4`, and the proxy route it asks for first has been built since.
Neither provider was tried from inside its VPN
([Q1580](../open-questions.md#settled-by-a-test-or-prototype)).

## Summary

- **Tor isolation is already decided and built.** Every `tor` account
  uses its own `TorClient::isolated_client()` handle
  (`tor/kyubi-tor/src/main.rs:360`, shared guard set per
  [Q35](../open-questions.md#settled-by-a-test-or-prototype), separate
  circuits and exits), and `tor-external` assigns distinct random SOCKS5
  credentials per account (`IsolateSOCKSAuth`, default on in C tor and
  arti). Both always use `socks5h://`
  (`crates/kyubi-net/src/socks.rs:184`).
- **Mullvad Browser's "random mode" works outside Mullvad Browser.** It
  is an in-tunnel feature of Mullvad's WireGuard mesh: while connected
  to any Mullvad WireGuard server, every other Mullvad WireGuard server
  exposes a SOCKS5 proxy on port `1080` at a unique private address
  (`10.124.x.x:1080`, plus `fd00:aaaa::...`). Any SOCKS5-capable client
  can use them, and Mullvad's published docs and Terms of Service permit
  personal third-party app use over the subscriber's active Mullvad
  connection.
- **IVPN offers the closest equivalent** (internal `10.1.x.x:1080`
  SOCKS5 proxy on every server, reachable across WireGuard, OpenVPN and
  IPSec, with official docs showing per-container exit selection).
  **Proton VPN** refuses to offer SOCKS5 proxies. **Obscura VPN**
  documents no SOCKS5 proxy (reachability of Mullvad's `10.124.x.x`
  proxies over Obscura's Mullvad exit hop is unchecked).
  **Nym / NymVPN** provides a local 5-hop mixnet SOCKS5 proxy, but one
  exit gateway per client instance (separate accounts need separate
  `nym-socks5-client` instances, with high mixnet latency).
  **Safing Portmaster SPN** (owned by IVPN since December 2024) routes
  per connection at the OS firewall layer on Windows and Linux without
  an app-selectable SOCKS5 pool.
- **Recommendation:** once `Route::UserProxy` is wired in `kyubi-net`
  (currently `ClientError::RouteNotWired("user proxy")` at
  `crates/kyubi-net/src/lib.rs:236`), add a
  **provider-agnostic `proxy-pool` option** that gives each opted-in
  account a **sticky, distinct random internal SOCKS5 IP literal**
  (`socks5h://<ip>:1080`), starting with Mullvad and IVPN list importers
  plus generic manual lists. Do **not** rotate per request.

## Threat model check: VPN proxy pools vs Tor

Per-account VPN SOCKS5 exits solve a narrower problem than Tor
([D6](../architecture.md#decision-records)):

- **What they hide:** distinct exit IPs stop two homeservers (or one
  homeserver's IP column, or an anti-abuse CDN) from linking your
  accounts by source IP address, while avoiding Tor exit blocks and high
  latency. Because internal proxy IPs (`10.124.x.x`, `10.1.x.x`) are
  only routable inside the VPN tunnel, pointing `Proxy::all` at a
  numeric internal IP **fails closed** automatically if the VPN drops.
- **What they do *not* hide:**
  1. **The VPN provider sees every account** behind your single tunnel
     and account number (unless split-trust like Obscura or layered over
     Tor).
  2. **Entry-hop decryption caveat (documented by both Mullvad and
     IVPN):** unlike nested WireGuard multihop (double encryption to the
     exit server), SOCKS5-over-VPN terminates your WireGuard tunnel at
     the entry server and re-encrypts the SOCKS5 stream across the
     provider's internal WireGuard mesh to the exit server. For Matrix
     HTTPS requests, TLS still protects payloads end-to-end, while root
     access on the entry server sees destination hostnames (SNI and
     SOCKS5 `CONNECT` target) and sizes. (Both Mullvad and IVPN allow
     combining WireGuard multihop with SOCKS5 for a triple hop.)
  3. **Timing correlation remains:** two accounts on the same homeserver
     still connect, sleep and wake together
     ([privacy-dashboard.md](privacy-dashboard.md#mitigations-for-same-homeserver-accounts)).
- **Existing policy boundary:** keep `proxy-pool` inside Kyubi's
  non-anonymous `proxy` policy (`NetworkPolicy::Proxy`, `EG-6`), where
  UDP/calls are already disallowed
  ([D48](../architecture.md#decision-records)), OS revocation fetches
  are denied, and `network.tor.required = true` rejects it.

## Existing Tor isolation in Kyubi (confirmed)

Checked in code and
[docs/privacy-and-security.md](../privacy-and-security.md#isolation-between-accounts-over-tor)
on **2026-12-09**:

- **`tor` (embedded `arti` via `tor/kyubi-tor`):**
  `tor/kyubi-tor/src/main.rs:360` registers each account slot with
  `client.isolated_client()`. Isolated handles share one guard set and
  channel manager (D6, Q35) and never share circuits or exit nodes
  across accounts.
- **`tor-external` (user-run Tor / arti):** `kyubi-net` generates unique
  random SOCKS5 username/password credentials per account slot and dials
  `socks5h://user:pass@host:port` (`crates/kyubi-net/src/socks.rs:184`).
  Both C tor (`IsolateSOCKSAuth`, default on) and arti isolate streams
  by SOCKS authentication, provided the user has not enabled
  `NoIsolateSOCKSAuth` on that `SocksPort`.
- **Third-party fetches (`per_destination` slot, D16):** one-off hosts
  use their own isolated slot rather than any account's slot
  (`kyubi-net` notes `Tor(PerDestination)` is not wired yet at
  `src/lib.rs:183`).

So Kyubi already has per-account distinct circuits under Tor; nothing
new is needed there.

## How Mullvad Browser "Random mode" works

Inspected directly in `mullvad/browser-extension` (commit `82d5805c`)
and Mullvad's SOCKS5 guide (updated 2026-07-30) on **2026-12-09**:

1. **Relay list fetch (`src/composables/useSocksProxies.ts`):** fetches
   `https://api.mullvad.net/network/v1-beta1/socks-proxies`, filters for
   `online === true`, and caches the array locally (`flatProxiesList`).
   Checked live record shape on **2026-12-09**:
   `{ online, hostname, ipv4_address, ipv6_address, location: { city, code, country, latitude, longitude }, port: 1080, weight: 100 }`.
   In that live response, `ipv4_address` already spans beyond
   `10.124.1.x` into `10.124.2.x` (e.g. `10.124.2.66`), even though
   Mullvad's help page still says `10.124.0.x to 10.124.1.x`, and
   `ipv6_address` uses ULAs under `fd00:aaaa::/32` (e.g.
   `fd00:aaaa::574`).
2. **Per-domain assignment
   (`src/helpers/socksProxy/getRandomSessionProxy.ts`):** on first
   request to a domain during a browser session, picks a random entry
   (`Math.floor(Math.random() * socksList.length)` — without duplicate
   avoidance across domains), caches it in memory for the session,
   returns
   `{ host: randomProxy.ipv4_address || socksIp, port, proxyDNS: true, type: "socks" }`
   (`socksIp` = `10.64.0.1`), and returns `{ cancel: true }` on error
   (fail-closed).
3. **WireGuard-only internal mesh:** every Mullvad WireGuard server
   listens on **two** unauthenticated SOCKS5 endpoints on port `1080`:
   - `10.64.0.1:1080` — the currently connected WireGuard server only
     (not reachable from other servers).
   - `10.124.x.x:1080` (and `<host>-wg-socks5-<NNN>.relays.mullvad.net`)
     — reachable across Mullvad's internal WireGuard mesh from *any*
     connected Mullvad WireGuard server. Each SOCKS5 proxy has one
     static public IPv4 exit and one static public IPv6 exit (distinct
     from the pool of WireGuard-only exits on the same machine).
4. **Other Mullvad relay sources compared:**
   - `https://api.mullvad.net/www/relays/all/` (and `/wireguard/`):
     includes `socks_name` and `socks_port`, **not** the `10.124.x.x` IP
     literal.
   - Local Mullvad daemon cache (`relays.json`, e.g.
     `/var/cache/mullvad-vpn/relays.json` on Linux,
     `/Library/Caches/mullvad-vpn/relays.json` on macOS,
     `%ProgramData%\Mullvad VPN\cache\relays.json` on Windows): lists
     WireGuard relays and `ipv4_gateway: "10.64.0.1"`, **without**
     `socks_name` or `10.124.x.x`. Deriving hostnames from local
     `relays.json` requires resolving `*-wg-socks5-*.relays.mullvad.net`
     inside the tunnel via `10.64.0.1` DNS (and public/local DNS
     rebinding guards like Pi-hole block private `10.124.x.x` A
     records).
5. **Works outside Mullvad Browser? Yes.** Mullvad's own documentation
   covers configuring Firefox, any "other SOCKS5 compatible software",
   and terminal `curl --socks5-hostname`. Community tools such as
   `mullpod` use the same `10.124.x.x:1080` mesh.
6. **Mullvad Terms of Service (checked 2026-12-09, page updated
   2026-01-20; summary only, not legal advice):**
   `https://mullvad.net/en/help/terms-service` requires a paid account
   number with the Mullvad app or another WireGuard client (up to 5
   devices) and prohibits *"utilizing this service to provide a service
   similar to that provided by Mullvad or other services where VPN
   constitutes a significant part of the service"*. It contains **no**
   clause restricting SOCKS5 proxies to Mullvad Browser or prohibiting a
   desktop chat client from choosing different `10.124.x.x:1080` exits
   over the subscriber's own connection. Kyubi must not resell, bundle
   or share Mullvad accounts, and must avoid rapid scraping/churn.

## Comparison of privacy VPN providers (checked 2026-12-09)

| Provider | Internal SOCKS5 / multi-exit mechanism | Distinct exit per Kyubi account on one tunnel? | Internal IP literal fail-closed? | Relay list source for Kyubi | Key caveats & latency | Terms of Service status (2026-12-09; not legal advice) |
|---|---|---|---|---|---|---|
| **Mullvad VPN** | Every WireGuard server runs SOCKS5 on `10.64.0.1:1080` (local) and `10.124.x.x:1080` + `fd00:aaaa::...` (mesh, no auth) | **Yes** (500+ relays across ~50 countries; WireGuard required) | **Yes** (`10.124.x.x:1080` unreachable when VPN drops) | `api.mullvad.net/network/v1-beta1/socks-proxies` returns `ipv4_address` literals directly (D16 opt-in fetch, ideally through `10.64.0.1:1080`); local `relays.json` lacks `10.124` IPs | Entry server sees SOCKS5 target/SNI (not nested WireGuard unless combined with WG multihop); static 1 IPv4 + 1 IPv6 per SOCKS5 proxy; low latency | Permitted for personal client use over own tunnel; no reselling / VPN-like service ([ToS](https://mullvad.net/en/help/terms-service), updated 2026-01-20) |
| **IVPN** | Every server runs SOCKS5 on `10.1.0.1:1080` (local) and `10.1.x.x:1080` (`socks5.<host>.gw.ivpn.net`, no auth) over WireGuard, OpenVPN or IPSec | **Yes** (official KB demonstrates per-container exits in Firefox Multi-Account Containers) | **Yes** (`10.1.x.x:1080` documented as application kill switch) | `api.ivpn.net/v5/servers.json` checked live: `wireguard[*].hosts[*]` carries `dns_name` (`ar1.gw.ivpn.net`), **not** `10.1.x.x` directly; status page lists IPs or resolve `socks5.<dns_name>` inside the tunnel | Same entry-hop SOCKS5 caveat; AntiTracker and Custom DNS do **not** apply to SOCKS5 (uses standard encrypted DNS on the exit); compatible with port-based Multi-Hop for triple hop; IPv4 proxy supports IPv4+IPv6 destinations | Standard acceptable-use rules (no abuse, scanning, spam, interference, sharing or reselling); multi-container SOCKS5 is officially documented ([ToS](https://www.ivpn.net/tos/), updated 2021-01-21) |
| **Proton VPN** | **None.** Official page states: *"Proton VPN doesn't, and we never will"* offer SOCKS5 | **No** natively (only via separate external WireGuard configs / user-run `wireproxy` per account, consuming simultaneous device slots) | Only if user runs external `wireproxy` loopback ports | None | Page cites SOCKS5's lack of standalone encryption (does not address in-tunnel SOCKS5) | N/A for SOCKS5; separate `wireproxy` uses standard user-downloaded WireGuard configs ([support page](https://protonvpn.com/support/socks5)) |
| **Obscura VPN** | Two-party QUIC-obfuscated relay (Obscura) + independent Mullvad WireGuard exit hop; **no documented SOCKS5 proxy** | **No** documented native support (*inferred / unchecked*: whether Mullvad's `10.124.x.x:1080` responds inside an Obscura tunnel is undocumented and requires a live test) | Unchecked | None | Comparison page's "Shadowsocks and SOCKS5" entry is in PIA's column, not Obscura's. Splits single-company trust better than plain Mullvad/IVPN, at $8/mo across 48 countries (page updated 2026-11-30) | Separate service from Mullvad; do not build Obscura-specific `10.124` support unless confirmed supported and allowed |
| **Nym / NymVPN** | 1) `nym-vpnd` lazy local mixnet SOCKS5 (`nym-vpnc socks5 enable`, internal `127.0.0.1:1081`, one `network_requester_address`). 2) Standalone `nym-socks5-client` / Rust `nym-sdk` (5-hop Sphinx mixnet) | **Only with multiple standalone `nym-socks5-client` instances** (one local port + Exit Gateway per account). `nym-vpnd` exposes a single exit gateway per enable; separate `nym-socks5-proxy` crate is only for Geo-Exclusion split tunnelling (`accept_no_auth`) | Local listener fails closed when `nym-vpnd` SOCKS5 stops (fixed in `v2026.15.1`, `#6850`/`#6854`) | Manual loopback `socks5h://127.0.0.1:<port>` per account (no remote relay fetch needed) | 5-hop mixnet gives strong traffic-analysis resistance, including against timing, but adds substantial latency and overhead for long-lived Matrix sliding sync | Standard lawful-use rules; no scraping of Nym services, no bot bulk free accounts ([Terms](https://nym.com/vpn-terms)) |
| **Safing Portmaster SPN** | System-wide OS firewall with per-connection onion multi-hop (acquired by IVPN, Dec 2024; Windows & Linux only, no macOS; €8/mo or €80/yr Pro, or bundled in IVPN Pro Suite) | **OS-managed, not Kyubi-controlled.** FAQ states every connection gets an independent path/exit, picking exits near the destination; unchecked whether two TCP sockets from one process to the *same* homeserver IP reliably land on distinct exits | Handled by Portmaster's built-in kill switch, not by Kyubi (`direct` policy inside Kyubi) | None (no SOCKS5 proxy pool) | No macOS yet. Because Kyubi runs under `direct` from its own viewpoint, Kyubi cannot enforce fail-closed or confirm separate exits per account on its own | Personal use within normal parameters; explicitly forbids incorporating SPN into unauthorized third-party software ([Terms](https://safing.io/terms/) Art. 9 & 13) |

## Proposed design for Kyubi

Do **not** hardcode VPN-vendor SDKs or embed WireGuard tunnels inside
Kyubi. Build a small, provider-agnostic **proxy pool** on top of
`NetworkPolicy::Proxy` (`Route::UserProxy`):

### 1. Proxy specification and fail-closed rule

- Every pool entry carries an explicit **numeric socket address**
  (`IpAddr` + `u16`, e.g. `10.124.0.93:1080` or `10.1.75.77:1080`), an
  optional display tag (`country_code`, `city`, `relay_label`), and an
  optional provider tag (`mullvad`, `ivpn`, `custom`).
- Kyubi always dials `socks5h://<ip>:<port>` (never `socks5://`), so
  homeserver DNS resolves at the remote SOCKS5 exit, and never resolves
  a proxy's *own* hostname over the ambient OS resolver while connecting
  an account ([D20](../architecture.md#decision-records)). That avoids
  DNS leaks when the VPN is disconnected and sidesteps local DNS
  rebinding filters blocking `10.0.0.0/8` A records.
- If the assigned proxy is unreachable (VPN disconnected, or that single
  relay went offline for maintenance), the account **fails closed** with
  a clear diagnostic
  (`"Proxy exit unreachable — check VPN connection or pick another relay"`).
  Never fall back to `direct` or `10.64.0.1` automatically without user
  consent.

### 2. Assignment strategy: sticky and disjoint, never per-request

- **Sticky per account:** assign one proxy to each `proxy-pool` account
  and keep it across sync requests. Rotating per request breaks HTTP/2
  connection pooling, trips homeserver and CDN anti-abuse / rate limits,
  and increases the chance of landing on an exit already used by another
  local account.
- **Disjoint across local accounts (verified in `kyubi-core`):** unlike
  Mullvad Browser's plain `Math.random()` picker, `kyubi-core::egress`
  draws without replacement so no two local accounts receive the same
  proxy IP (nor the same country, when
  `prefer_distinct_countries = true` and enough countries exist). If the
  pool has fewer enabled entries than accounts, refuse assignment (or
  show an explicit collision warning rather than silently sharing an
  exit).
- **Rotation modes (`network.proxy_pool.rotate`):**
  - `manual` (default): stays pinned until the user runs
    `network::RerollProxyExit` (rebuilds the account's `reqwest::Client`
    and logs a reconnect warning).
  - `on_restart`: picks a fresh disjoint exit on each application
    launch.
  - Optional country allow/deny filter (e.g. avoid jurisdictions or
    prefer low-latency regions).
- **One-off relay failure recovery:** if an assigned relay stops
  responding while the tunnel gateway (`10.64.0.1:1080` for Mullvad,
  `10.1.0.1:1080` for IVPN) *is* still reachable, offer an explicit
  **"Re-roll offline relay"** button rather than silently switching IPs
  behind the user's back (optional `auto_reroll_if_gateway_up = false`
  default).

### 3. Loading and refreshing proxy lists (zero surprise egress)

Three sources, all feeding one simple local JSON/TOML pool file stored
in Kyubi's config/cache (no personal data inside):

1. **Manual / imported file (zero egress):** plain list of
   `socks5h://<ip>:<port>` lines (plus optional country/city labels).
   Works immediately for Mullvad, IVPN, multiple local
   `nym-socks5-client` ports, or user-managed `wireproxy` instances.
2. **Mullvad adapter (explicit button, D16 row required):** fetches
   `https://api.mullvad.net/network/v1-beta1/socks-proxies`
   **through `socks5h://10.64.0.1:1080`** when the user clicks
   **"Refresh Mullvad proxy list"**. Routing the fetch through
   `10.64.0.1:1080` guarantees the refresh itself runs inside the active
   Mullvad tunnel, fails closed if Mullvad is off, and yields
   `10.124.x.x:1080` literals directly without any extra DNS lookup.
   Filter `online == true` and validate every `ipv4_address` falls in
   `10.124.0.0/16` (or `fd00:aaaa::/32` if IPv6 proxy dialing is
   enabled) before saving, so a corrupted or hostile file cannot
   redirect traffic to a public host.
3. **IVPN adapter (explicit button, D16 row required):** either imports
   the status-page JSON (confirm exact endpoint carrying `10.1.x.x`
   before implementation) or fetches
   `https://api.ivpn.net/v5/servers.json` through
   `socks5h://10.1.0.1:1080` and resolves `socks5.<dns_name>` through
   IVPN's internal tunnel resolver once during the manual refresh,
   validating every result falls in `10.1.0.0/16` before writing numeric
   IPs to the local cache.

### 4. Core / Verus boundary (`kyubi-core::egress` or `proxy_pool`)

Following [D15](../architecture.md#decision-records):

- Keep existing `NetworkPolicy::Proxy` and `Route::UserProxy`, extending
  metadata to carry an opaque `PoolEntryIdx` (or validated RFC 1918 /
  ULA subnet proof check for vendor pools).
- Prove:
  - `PP-1` (disjoint assignment): when `pool.len() >= accounts.len()`,
    no two accounts in the assignment map share the same `PoolEntryIdx`.
  - `PP-2` (subset / filter adherence): every assigned entry is marked
    `online`, matches the account's country allow/deny filter, and falls
    inside the declared CIDR (e.g. `10.124.0.0/16` for Mullvad,
    `10.1.0.0/16` for IVPN, `127.0.0.0/8` or `::1` for local
    `nym-socks5-client` / `wireproxy` pools).
  - `PP-3` (fail-closed): an empty eligible pool or unreachable entry
    returns `Denied`, never `Route::Direct` and never a gateway fallback
    unless the user explicitly selected the gateway.
  - `PP-4` (non-anonymous boundary preserved): `proxy-pool` accounts
    still obey `EG-6` (no UDP/calls per D48, blocked when
    `network.tor.required = true`).

### 5. UI, actions and dashboard link

- Settings panel under each account's Network section: choose `tor`,
  `tor-external`, `proxy` (single static URL), `proxy-pool` (named pool,
  filter and rotation mode), or `direct`. Display the current exit's
  label (`nl-ams-wg-001`, masked IP until revealed) and the honest
  threat-model banner ("Separates exit IPs from homeservers; your VPN
  provider still sees every account through one tunnel").
- Named actions ([D25](../architecture.md#decision-records)):
  `network::RefreshProxyPool`, `network::ImportProxyPool`,
  `network::RerollProxyExit`, `network::SelectProxyExit`.
- Integrates directly with the
  [Privacy dashboard](privacy-dashboard.md#3-per-account-network-route-ip-and-country),
  which highlights shared exits and shows proxy fail-closed errors.

## Phased delivery

1. **Phase 1 — Wire `Route::UserProxy` (prerequisite):** implement
   single static `socks5h://<ip>:<port>` support in `kyubi-net`
   (replacing `ClientError::RouteNotWired("user proxy")`), add leak
   tests confirming no OS DNS queries and fail-closed on refused port.
   That immediately unlocks manual Mullvad `10.124.x.x:1080`, IVPN
   `10.1.x.x:1080`, `nym-socks5-client` loopback ports, and `wireproxy`.
2. **Phase 2 — Verified generic `proxy-pool` + manual file import:**
   `kyubi-core` disjoint selector (`PP-1`..`PP-4`), sticky persistence,
   `manual` / `on_restart` modes, country filters, and
   `network::RerollProxyExit`.
3. **Phase 3 — Mullvad and IVPN in-tunnel refresh adapters:** pass D16
   third-party egress review for both list endpoints, fetch strictly via
   `10.64.0.1:1080` (Mullvad) and `10.1.0.1:1080` (IVPN), enforce
   internal CIDR validation (`10.124.0.0/16` / `10.1.0.0/16`), and test
   against saved mock fixtures.

## Candidate open questions

Not yet assigned `Q`-numbers in
[open-questions.md](../open-questions.md):

1. Should `proxy-pool` also support IPv6 ULA proxy addresses
   (`fd00:aaaa::...` on Mullvad), or stick to IPv4 literals
   (`10.124.x.x`, `10.1.x.x`), which still reach IPv6 destinations via
   the exit proxy?
2. Which exact IVPN endpoint returns pre-resolved `10.1.x.x` SOCKS5 IPs
   for the server status page (avoiding even in-tunnel DNS resolution
   during pool refresh)?
3. Does Obscura VPN block or permit `10.124.x.x:1080` traffic across its
   Mullvad exit hop (needs a live test with an active subscription)?
4. Should `network.proxy_pool.rotate` default to `manual` (stable IP per
   account, friendliest to homeserver security logs and anti-abuse) or
   `on_restart`?
5. Should a dead single relay automatically offer a one-click re-roll
   prompt only, or also support an opt-in automatic re-roll when the
   local gateway (`10.64.0.1` / `10.1.0.1`) still answers?

## Sources checked (2026-12-09)

- Repository: `tor/kyubi-tor/src/main.rs:360`,
  `crates/kyubi-net/src/lib.rs:182-245`,
  `crates/kyubi-net/src/socks.rs:181-190`,
  `crates/kyubi-core/src/egress.rs`,
  [docs/privacy-and-security.md](../privacy-and-security.md#isolation-between-accounts-over-tor).
- Mullvad SOCKS5 guide (updated 2026-07-30):
  <https://mullvad.net/en/help/socks5-proxy>
- Mullvad entry/exit WireGuard + SOCKS5 guide (updated 2023-08-23):
  <https://mullvad.net/en/help/different-entryexit-node-using-wireguard-and-socks5-proxy>
- Mullvad Browser Extension (`82d5805c`):
  <https://github.com/mullvad/browser-extension/blob/82d5805c/src/helpers/socksProxy/getRandomSessionProxy.ts>
  and
  <https://github.com/mullvad/browser-extension/blob/82d5805c/src/composables/useSocksProxies.ts>
- Mullvad SOCKS5 proxy API (inspected live 2026-12-09):
  <https://api.mullvad.net/network/v1-beta1/socks-proxies>
- Mullvad relays API (inspected 2026-12-09):
  <https://api.mullvad.net/www/relays/all/>
- Mullvad Terms of Service (updated 2026-01-20):
  <https://mullvad.net/en/help/terms-service>
- IVPN SOCKS5 Proxy Service KB:
  <https://www.ivpn.net/knowledgebase/general/socks5-proxy-service/>
- IVPN servers API (inspected live 2026-12-09):
  <https://api.ivpn.net/v5/servers.json>
- IVPN Terms of Service (updated 2021-01-21):
  <https://www.ivpn.net/tos/>
- Proton VPN SOCKS5 position:
  <https://protonvpn.com/support/socks5>
- Obscura vs. Other VPNs (updated 2026-11-30):
  <https://obscura.com/knowledge/obscura-vs-other-vpns/>
- Mullvad–Obscura partnership announcement (2025-02-11):
  <https://mullvad.net/en/blog/mullvad-partnered-with-obscura-vpn>
- Nym standalone SOCKS5 client docs (updated 2026-11-30):
  <https://nym.com/docs/developers/clients/socks5>
- NymVPN CLI docs & releases (`v2026.15.1`, `#6850`/`#6854`):
  <https://nym.com/docs/developers/nymvpncli>,
  <https://github.com/nymtech/nym-vpn-client/releases>,
  <https://github.com/nymtech/nym-vpn-client/blob/ab3a1327/nym-vpn-core/crates/nym-vpnd/src/service/socks5/mod.rs>,
  <https://github.com/nymtech/nym-vpn-client/blob/01aedec4/nym-vpn-core/crates/nym-socks5-proxy/README.md>
- NymVPN Terms of Use: <https://nym.com/vpn-terms>
- Safing Portmaster SPN, pricing & terms; IVPN acquisition (2024-12-03):
  <https://safing.io/spn/>, <https://safing.io/pricing/>,
  <https://safing.io/terms/>,
  <https://www.ivpn.net/blog/ivpn-acquires-safing-portmaster-spn-network/>,
  <https://www.ivpn.net/en/services/>
