# Plan: plugin / extension system (exploratory)

Status: **proposed / exploratory ("maybe")** (researched 2026-12-08).
**Recommendation: do not build runtime plugins before the first stable
release.** Exhaust compiled-in feature modules
([D10](../architecture.md#decision-records)) and declarative
customization first; if runtime plugins are later adopted, build them on
the **WebAssembly Component Model + WIT** with strict capability-based
permissions decided in `kyubi-core`, isolated inside a network-denied
helper process for untrusted code. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## The honest security and privacy answer

The central question is: *can a privacy-first, Tor-capable, E2EE Matrix
client load third-party runtime plugins without compromising security
and privacy?*

**Short answer: yes for transport, key-store and OS isolation; no for
absolute confidentiality once a plugin can read decrypted room content
*and* trigger any outbound side effect.**

- **What sandboxing *can* enforce strictly:** a plugin inside a
  memory-safe sandbox with zero ambient OS capabilities cannot inspect
  `kyubi`'s memory, steal Megolm keys or OAuth tokens, open direct
  TCP/UDP sockets around Tor
  ([D6, D20](../architecture.md#decision-records)), read `accounts.enc`,
  touch the user's filesystem, or crash the main window.
- **What sandboxing *cannot* eliminate:** the classic *confined deputy*
  problem (the same bound analysed in
  [research/ai-integration.md](../research/ai-integration.md) for local
  AI agents). If a plugin receives decrypted message bodies **and**
  holds *any* write/egress capability — HTTP access, sending Matrix
  events, copying to the clipboard, or influencing request timing — a
  malicious plugin can leak secrets through that channel.
- **Pure-transform plugins *are* strongly confinable:** a plugin that
  receives one event or draft and returns a declarative UI card, a
  colour tag, a custom sort score, or a transformed draft — with
  **zero** network, **zero** filesystem, **zero** Matrix send capability
  and **zero** cross-profile/cross-account state — cannot exfiltrate
  what it reads (assuming bounded host-controlled rendering and no
  external image URLs).

Also separate **Matrix automation** from **GUI plugins**: anything that
only reacts to Matrix messages (bridges, reminder bots, archival, AI
assistants) already works via a standalone Matrix bot account or an
external proxy such as `corsac`, with zero extension surface inside the
GUI.

## What should stay declarative (Stage 0 — do before any plugin engine)

Most features users reach for plugins to achieve need no executable
code:

- Visual look & widget geometry ->
  [runtime-theming.md](runtime-theming.md) (TOML/JSONC/YAML).
- Shortcuts & multi-stroke leaders -> user keymap files
  ([ui-and-keyboard.md](../ui-and-keyboard.md#user-keymap-files)).
- Workspace arrangements -> named saved layouts & perspectives
  ([navigator-and-splits.md](navigator-and-splits.md)).
- New Matrix MSCs -> compiled-in `kyubi-feature-*` crates behind
  `FeatureModule` ([D10](../architecture.md#decision-records)).
- Custom slash-command text templates / macros -> simple declarative
  template table in settings.
- Custom room filters / notification keyword rules -> declarative
  predicate config evaluated by `kyubi-core`.
- Custom event display for unknown JSON types -> optional declarative
  field-mapping template (fallback renderer enhancement).

Only after those exist should the cost of a runtime plugin ABI, host
runtime, permission UI and security maintenance be paid.

## Architecture comparison

Crate versions, dates, MSRVs and licences checked via the crates.io API
on **2026-12-08**:

| Approach | Candidate crates (2026-12-08) | Plugin languages | Memory & crash isolation | Network / Tor isolation (D6, D16) | Maint. / binary cost | Verdict |
|---|---|---|---|---|---|---|
| **1. Native dynamic libraries** (`.dll` / `.so` / `.dylib`) | `abi_stable` `0.11.3` (2023-10-12, stale, `MIT/Apache-2.0`), `stabby` `72.1.16` (2026-07-20, `EPL-2.0 OR Apache-2.0`) | Rust (or C ABI) | **None** — shares full address space, reads all Megolm keys & tokens; panic/UB kills window | **None** — can call OS `socket()` directly, bypassing `kyubi-net` & Tor | High ABI fragility; per-OS/arch binaries | **Reject** (breaks threat model) |
| **2. WebAssembly Component Model + WIT (JIT)** | `wasmtime` `51.0.1` (2026-12-04, MSRV `1.97`, `Apache-2.0 WITH LLVM-exception`*; `52.0.0-rc.1` in RC), `wit-bindgen` `0.64.0` (2026-12-02), `extism` `1.42.0` (`BSD-3-Clause`) | Any compiling to `wasm32-wasip2`: Rust, Go/TinyGo, C, Zig, TS, Python, **even Luau!** | **Strong** — linear memory, bounds-checked; `StoreLimits` caps RAM; **fuel / epoch interruption** stops infinite loops | **Strong** — empty `WasiCtxBuilder` exposes zero syscalls; network only via explicit host WIT import -> `kyubi-net` | Large dep (Cranelift JIT); compile time; occasional JIT CVEs | **Best for rich / cross-language plugins** (Zed & Zellij precedent) |
| **3. WebAssembly interpreter (no JIT)** | `wasmi` `2.0.5` (2026-12-02, MSRV `1.86`, 8.5M recent dl, `MIT/Apache-2.0`) | Same WASM bytecode (check Component Model maturity before adopting) | **Very strong** — pure Rust, zero JIT / `RWX` pages, deterministic fuel | **Strong** — zero ambient syscalls | Small, fast compile, slower CPU-heavy compute | **Strong candidate for small pure-transform plugins** |
| **4. Embedded scripting** | `mlua` `0.12.3` (2026-11-22, MSRV `1.88`, `MIT`, **Luau** sandbox), `rhai` `1.27.0` (2026-10-21, MSRV `1.66`, `MIT OR Apache-2.0`), `rune` `0.14.2` (2026-05-22), `steel-core` `0.8.3` (2026-08-20) | Single language per engine | **Good** in Luau (`sandbox`, read-only globals, stripped `io`/`os`/`debug`, memory limit, interrupt hook) and Rhai (pure Rust, op/depth/size limits). *Avoid raw Lua 5.4/LuaJIT defaults.* | **Good** — only functions host explicitly registers | Low (Rhai is pure Rust; Luau compiles C++) | **Best for tiny single-file user scripts** (zero compiler install) |
| **5. Out-of-process RPC / IPC** (JSON-RPC over stdio / local socket) | Existing `interprocess` 2.4.10 / stdin-stdout line JSON (like D25 `kyubi-ctl` & D5 `kyubi-tor`) | Any language | **Strong** OS process crash & address-space isolation | **Weak unless OS-sandboxed!** An ordinary child process inherits user's network & home directory; requires Linux seccomp/Landlock/netns, Windows AppContainer, macOS Seatbelt | Zero VM in `kyubi`; heavy per-platform OS sandbox maintenance | **Best as the outer process boundary** around WASM or heavy helpers (AI, `ffmpeg`) |

**Licence note:** `Apache-2.0 WITH LLVM-exception` is GPL-3.0-compatible
(FSF) but is **not** currently listed in `deny.toml`; adding `wasmtime`
would need a D27 / `deny.toml` update and a `docs/dependencies.md`
entry.

**Prior-art notes (checked 2026-12-08):**

- **Zed** uses `wasmtime` + Wasm Component Model + typed `.wit`
  interfaces (<https://zed.dev/blog/zed-decoded-extensions>); extensions
  cannot pass GPUI element closures directly.
- **Helix** has explored Steel (Scheme) in PR #8675 (still an open draft
  as of 2026-12-04; capability-based security model unfinished).
- `mlua` itself supports compiling **Luau** to `wasm32-wasip2`
  (<https://github.com/mlua-rs/mlua/blob/main/docs/wasm32.md>), meaning
  if Kyubi adopts a WASM host, single-file user scripts could later be
  served by **one** optional bundled Luau-in-WASM runner without adding
  a second host permission boundary!

## Recommended target design (if adopted)

### Execution boundary: WASM inside a dedicated helper process

Combining
**WASM (typed WIT capabilities, deterministic memory & fuel limits)**
with a **dedicated child process `kyubi-plugin-host`** in a separate
workspace (following [D5](../architecture.md#decision-records)'s
`kyubi-tor` split):

1. Keeps `wasmtime`/Cranelift out of `kyubi`'s main Cargo dependency
   graph and compile path (and lets release builds omit plugins cleanly
   via a Cargo feature).
2. Prevents any VM bug, OOM or JIT vulnerability from crashing the GUI
   or reading the main process's address space (which holds store keys
   and decrypted timeline buffers).
3. Applies OS-level network denial to `kyubi-plugin-host` (empty network
   namespace / Windows AppContainer without `internetClient` / macOS
   Seatbelt) as **defence in depth** on top of WASM's empty WASI
   context.
4. Speaks framed messages over **stdin/stdout** (or anonymous pipe), so
   no loopback TCP port ever opens.
5. Enforces strict per-call limits: `StoreLimits` RAM cap (e.g. 16 MiB
   default), epoch/fuel CPU budget (e.g. 50 ms per UI render call, auto-
   disabling a hung plugin with a status-line diagnostic).

### Extension points (strictly declarative UI — no raw GPUI handles)

Plugins cannot access GPUI entities, `Window`, or `matrix_sdk::Client`.
Each hook is a pure typed call returning bounded data:

- **Commands & slash commands**: register `<plugin-id>::<name>` actions
  (palette entries + composer `/commands`), dispatched only on user
  action. Cannot override core or module bindings unless the user binds
  them in `keymap.*`.
- **Custom event renderers**: given one unclaimed event's sanitized JSON
  and metadata, return a bounded **declarative `WidgetNode` tree**
  (`Row`, `Column`, `Text`, `MutedText`, `Badge`, `Code`,
  `Button(action_id)`, `ProgressBar`, `Divider` — maximum depth & node
  count enforced by `kyubi-core`). `kyubi-ui` renders it using the
  active theme's `WidgetKit`! A plugin **cannot** draw outside its row
  bounds, spoof encryption shields, hide key-pool badges, paint fake
  confirmation dialogs, or load remote `https://` / `mxc://` images
  directly.
- **Draft pre-processors / composer assistants**: transform a user's
  draft *inside the composer* on explicit command (user reviews and
  sends manually).
- **Read-only panel views**: return a declarative `WidgetNode` list for
  a D17 panel (e.g. custom room stats, task list, local bookmark
  viewer).
- **Room filter / notification hint hooks**: inspect sanitized metadata
  to return a tag or sort key.

### Verified capability & taint gate (`kyubi-core::plugin`)

Under [D15](../architecture.md#decision-records), every plugin ships a
`plugin.toml` manifest (ID, version, WIT API version, pinned SHA-256 of
its `.wasm` component, declared permissions). Default permission set is
**empty (deny all)**. `kyubi-core::plugin` evaluates every host call
before executing it:

| Capability | Scope | Risk / rule |
|---|---|---|
| `ui.command` | Profile | Low; cannot hijack existing core action names (`RG-1`..`RG-11` pattern) |
| `ui.render_event(type)` | Account / room | Pure; only runs on explicit event types, cannot preempt core or active `FeatureModule` renderers |
| `ui.panel` | Profile | Low; declarative `WidgetNode` AST only |
| `storage.local(quota_kb)` | `(plugin, profile)` or `(plugin, account)` | Sealed under state key, capped (e.g. 4 MiB), wiped on uninstall |
| `read.room_metadata` | Explicit account + room/space allowlist | No message bodies; interned `RoomKey`s, no raw MXIDs unless explicitly granted |
| `read.room_messages` | Explicit account + room/space allowlist | **High sensitivity** (sees decrypted E2EE text) |
| `write.draft` | Focused panel only | Safe — populates composer, **user must press Send** |
| `write.send_event(type)` | Explicit account + room allowlist | **Always forces user confirmation** by default (like D46/agent writes); warns on non-standard event types (D23) |
| `net.http(host_allowlist)` | Explicit HTTPS hosts only | **Denied by default**; routed strictly through `kyubi-net` under the account's `EgressPermit` & isolated Tor circuit (D6, D16, D20) |

**Never exposed to any plugin:** `matrix_sdk::Client`, Megolm / Olm
crypto stores, OS keyring, OAuth/access tokens, `kyubi-tor` SOCKS
credentials, raw filesystem outside sealed KV, unredacted log ring
buffer, automation protocol, or other profiles' accounts (D37).

**Key Verus proof obligations in `kyubi-core::plugin`:**

1. **Default-deny:** any call whose capability is missing or revoked is
   refused without side effects.
2. **Profile & account isolation (D11, D37):** a plugin instance handles
   **one profile** (and, when granted `read.room_messages`, spawns
   **one separate sandbox instance per account** with separate KV
   storage so a malicious plugin cannot correlate Account A and Account
   B!).
3. **Egress taint / toxic-combination check:** `kyubi-core` flags or
   blocks any grant that combines `read.room_messages` with `net.http`
   (or `write.send_event` to a *different* room/account!), requiring a
   high-severity explicit acknowledgement that E2EE confidentiality no
   longer holds for those rooms — and disallowing silent policy
   escalation on plugin update!
4. **Update pinning:** if a plugin's `.wasm` SHA-256 changes on disk, it
   stays **disabled** until the user approves the new hash and any newly
   requested capabilities.
5. **No built-in marketplace / auto-updater** without a separate D16
   third-party egress review (manual local install of `.wasm` +
   `plugin.toml` first).
6. **Safe mode:** `kyubi --no-plugins` skips spawning
   `kyubi-plugin-host` completely.

## Phased implementation plan (post-M6, gated on user interest)

1. **Stage 0 — Declarative features first (no plugin runtime).** Build
   runtime themes, keymap customisation, named layouts, slash-command
   text templates and declarative room-filter/notification rules.
   Re-evaluate whether runtime plugins are still needed!
2. **Stage 1 — Core capability model & minimal WIT contract.** Define
   `kyubi-core::plugin` specs/proofs and a minimal `.wit` world covering
   only **pure, zero-egress transforms** (`ui.command`,
   `ui.render_event`, `write.draft`). Compare `wasmi` 2.0.x (pure Rust,
   no JIT) vs `wasmtime` 51.x Component Model in a spike.
3. **Stage 2 — Isolated `kyubi-plugin-host` helper.** Put runtime in a
   separate helper binary/workspace (D5 pattern) with OS network denial,
   memory/fuel caps, per-account sandboxes, `--no-plugins` safe mode,
   and GUI permission/hash approval dialog.
4. **Stage 3 — Optional script runner & gated network.** If users want
   zero-compiler single-file scripts, ship an optional Luau or Rhai
   component inside the same sandbox; decide whether `net.http` is ever
   permitted alongside `read.room_messages`.

## Candidate open questions

1. Which concrete extensions motivate a plugin system beyond themes,
   keymaps, layouts, slash templates and compiled-in `kyubi-feature-*`
   crates? (Listing 3–5 concrete plugins settles whether pure transforms
   suffice!)
2. Should `net.http` be **permanently prohibited** for plugins granted
   `read.room_messages`, or allowed with an explicit E2EE-breakage
   warning?
3. Should Kyubi prefer zero-JIT `wasmi` (smaller, pure Rust, smaller
   attack surface) or full `wasmtime` (Component Model / WIT maturity,
   fast JIT, needs `Apache-2.0 WITH LLVM-exception` added to
   `deny.toml`)?
4. Is per-account sandbox instantiation (strong D11 anti-linkage, higher
   RAM per plugin) acceptable as the default whenever a plugin reads
   room content?

## Sources

Checked **2026-12-08**:

- Zed extension architecture (Rust, WIT, Wasm Component Model):
  <https://zed.dev/blog/zed-decoded-extensions>
- Wasmtime fuel & execution interruption docs:
  <https://docs.rs/wasmtime/latest/wasmtime/struct.Config.html>,
  <https://docs.wasmtime.dev/examples-interrupting-wasm.html>
- `mlua` WebAssembly / WASI Component Model (Luau on `wasm32-wasip2`):
  <https://github.com/mlua-rs/mlua/blob/main/docs/wasm32.md>
- Helix Steel plugin PR #8675 (open draft, updated 2026-12-04):
  <https://github.com/helix-editor/helix/pull/8675>
- Crates.io API (2026-12-08): `wasmtime` 51.0.1 (stable) /
  `52.0.0-rc.1`, `wit-bindgen` 0.64.0, `wasmi` 2.0.5, `extism` 1.42.0,
  `mlua` 0.12.3, `rhai` 1.27.0, `rune` 0.14.2, `steel-core` 0.8.3,
  `abi_stable` 0.11.3, `stabby` 72.1.16.
- Local research & architecture: [architecture.md](../architecture.md)
  (D5, D6, D10, D11, D15, D16, D20, D23, D27, D37),
  [features-and-mscs.md](../features-and-mscs.md),
  [research/ai-integration.md](../research/ai-integration.md).
