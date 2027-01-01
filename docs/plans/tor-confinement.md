# Confining `kyubi-tor`

A plan for OS-level confinement of the embedded Tor helper
(`tor/kyubi-tor`, `arti-client 0.49.0`), written on **2026-12-28**.
Everything in this document is **proposed**: no code depends on it yet,
no accepted `D`-record is amended, and its candidate questions wait for
promotion to [open-questions.md](../open-questions.md).

It builds on [D5](../architecture.md#decision-records) (separate `tor/`
workspace), [D6](../architecture.md#decision-records) (fail-closed
per-account Tor), [D15](../architecture.md#decision-records) (pure
decisions verified in `kyubi-core`),
[D20](../architecture.md#decision-records) (no implicit proxy or env),
[D35](../architecture.md#decision-records) (`kyubi-platform` holds OS
calls), [D632](../architecture.md#decision-records) (process hardening),
and [D850](../architecture.md#decision-records) (the confinement and
self-test pattern established for `kyubi-decoder`).

## What `kyubi-tor` has today, and what is missing

Checked in `tor/kyubi-tor/src/main.rs`, `crates/kyubi-net/src/tor.rs`,
and `crates/kyubi-platform/src/harden.rs` on **2026-12-28**:

- **Process separation (D5).** `kyubi-tor` is its own binary in a
  separate workspace. It holds no Matrix tokens, store keys, Olm/Megolm
  keys, or MXIDs — only Arti state, circuit isolation slots, and random
  per-slot SOCKS5 credentials.
- **Process hardening in release builds (D632).** Before reading
  arguments or starting Tokio, `main()` calls
  `kyubi_platform::harden_process(Program::Helper)`: disabling core
  dumps (`RLIMIT_CORE = 0` on Unix, WER exclusion on Windows), blocking
  same-user memory inspection (`PR_SET_DUMPABLE = 0` on Linux,
  restricted process DACL on Windows), and blocking remote/low-integrity
  DLL loads on Windows.
- **Clean startup environment (D20).** `kyubi-net` spawns it with
  `env_clear()` (passing only `SystemRoot` on Windows for Winsock) and
  under `kyubi_platform::starting()` so it does not inherit
  `kyubi-decoder` pipes (B863).

What is missing is
**OS confinement of what `kyubi-tor` itself can reach**. Today it runs
with the user's normal filesystem, IPC, keyring, and process-creation
privileges. Because `kyubi-tor` necessarily holds full outbound network
access, a compromise inside Arti, `aws-lc-rs`, SQLite, or a pluggable
transport could read and exfiltrate `$HOME`, `~/.ssh`, Kyubi's
`<config>`, encrypted `<data>/accounts/`, or unlocked OS keyring
secrets.

## Why `kyubi-decoder`'s sandbox cannot be reused as-is

`kyubi-decoder` (D850) is a **deny-everything** sandbox: two pipes, no
files, no network, no child processes. `kyubi-tor` needs a
**selective-allow** sandbox, which changes the mechanics on every OS:

| Resource | `kyubi-decoder` (D850) | `kyubi-tor` (`arti-client 0.49.0`) |
|---|---|---|
| Filesystem | None | Read/write `--state-dir` and `--cache-dir` (SQLite DB + WAL/SHM + lock/state files); SQLite temp files; `fs-mistrust` parent `stat` checks |
| Network | None | Outbound TCP to arbitrary Tor guards/relays/bridges; local SOCKS5 channel to `kyubi`; DNS/UDP when hostname bridges or PTs are used |
| Child processes | None | None by default; user-configured pluggable transport binaries (`obfs4proxy`, `snowflake`, etc.) when `transports` is non-empty |
| TLS / Crypto | None | `rustls` + `aws-lc-rs` (userspace crypto; does not need OS Keychain or Windows SChannel, though external PTs like `webtunnel`/`snowflake` do) |
| Lifecycle | One process per file | Long-lived helper, reconfigured live over stdin (`configure`) |

### What confinement can and cannot promise

- **Protects:** user files outside `--state-dir` and `--cache-dir`,
  Kyubi's `<config>` and `<data>/accounts/`, OS keyrings (Secret
  Service, Credential Manager, macOS Keychain), other user processes and
  `kyubi`'s memory, display/clipboard access, launching arbitrary
  programs (when no PTs are configured), and creating dynamic executable
  memory.
- **Does not protect:** traffic passing through `kyubi-tor` (homeserver
  hostnames in SOCKS `CONNECT` and TLS-encrypted streams), outbound
  network exfiltration of data `kyubi-tor` is permitted to read (its own
  guard/state files), or OS kernel / sandbox-escape vulnerabilities.

## Runtime footprint of `kyubi-tor`

Checked against `tor/kyubi-tor/src/main.rs`, `tor/kyubi-tor/src/tor.rs`,
and upstream Arti (`arti-client`, `fs-mistrust`, `tor-ptmgr`) sources
and docs on **2026-12-28**:

1. **Storage directories (`--state-dir`, `--cache-dir`).** Arti stores
   persistent guard/client state in `--state-dir` and its directory
   cache SQLite database (`static-sqlite`) in `--cache-dir`. Setting
   `SQLITE_TMPDIR` (or `TMPDIR`) inside `--cache-dir` (or verifying
   Arti's SQLite temp storage stays in-dir) avoids needing write access
   to `/tmp`.
2. **`fs-mistrust` permission checks.** On Unix, `fs-mistrust` walks
   every path component up to `/` (`lstat`/`stat`) to verify no ancestor
   is writable by untrusted users, and under default
   `trust_group = ":selfnamed"` looks up UID/GID via passwd/group
   databases (cached in a process-wide `LazyLock` in
   `fs-mistrust/src/user.rs`, checked 2026-12-28). On Windows,
   `fs-mistrust` accepts all permissions and does no ACL walk.
3. **Private test network (`--test-network`).** Present only under the
   dev-only `test-network` Cargo feature (`tor/kyubi-tor/src/main.rs`),
   read *before* the helper binds or starts Arti. Reading it before
   entering confinement avoids granting extra filesystem rules.
4. **Configuration lifecycle.** Today `kyubi-tor` starts, binds
   `127.0.0.1:<port>`, sends `listening`, and receives
   `Incoming::Configure { bridges, transports }` later on stdin (and can
   be reconfigured live). Because Windows LPAC and `NO_CHILDREN` must be
   configured at process creation — and Linux/macOS sandboxes cannot be
   loosened once entered — **adding or changing pluggable transport
   binaries requires respawning `kyubi-tor`** through `kyubi-net`'s
   existing supervisor. Bridge lines alone still reconfigure live over
   stdin and never appear in command-line arguments or environment
   variables.

## Platform designs

All OS-level confinement code lives in `crates/kyubi-platform/` (already
a path dependency of `tor/kyubi-tor`, with no Matrix crates, preserving
D5 and D35) and adds **zero new third-party dependencies** (D842, D850).

### Linux: Landlock + targeted `seccomp` + `rlimit`

Checked against the
[Linux kernel Landlock documentation](https://docs.kernel.org/userspace-api/landlock.html)
on **2026-12-28**.

**Landlock** is implemented directly via the three raw syscalls
(`landlock_create_ruleset`, `landlock_add_rule`,
`landlock_restrict_self`) in `kyubi-platform`, probing the running
kernel's ABI version at startup (`LANDLOCK_CREATE_RULESET_VERSION`) and
enabling every supported layer:

| Landlock ABI | Min kernel | Rule applied to `kyubi-tor` |
|---|---|---|
| v1 | 5.13 | Allow read/write/create/remove/read-dir on `--state-dir` and `--cache-dir`; read-only on `/dev/urandom`, `/dev/null` (and minimal resolver / PT paths only when needed) |
| v2 | 5.19 | `LANDLOCK_ACCESS_FS_REFER` on `--state-dir` and `--cache-dir` (atomic renames) |
| v3 | 6.2 | `LANDLOCK_ACCESS_FS_TRUNCATE` on `--state-dir` and `--cache-dir` (SQLite/state overwrites) |
| v4 | 6.7 | Bind `127.0.0.1:<port>` *before* confining; handle `LANDLOCK_ACCESS_NET_BIND_TCP` with **zero** allowed bind rules when no PTs are configured (leaving `CONNECT_TCP` unhandled since Tor relays use arbitrary ports) |
| v5 | 6.10 | Handle `LANDLOCK_ACCESS_FS_IOCTL_DEV` with zero grants (blocks device ioctls) |
| v6 | 6.12 | `LANDLOCK_SCOPE_ABSTRACT_UNIX_SOCKET` and `LANDLOCK_SCOPE_SIGNAL` (blocks host abstract sockets such as X11/D-Bus and blocks signaling `kyubi` or other user processes) |
| v9+ | Newer | Handle `LANDLOCK_ACCESS_FS_RESOLVE_UNIX` with zero grants (blocks connecting to host pathname Unix sockets created outside the domain) |

Two kernel details make Landlock fit Arti unusually well:

- **`fs-mistrust` works without opening `$HOME`.** The kernel
  documentation explicitly notes that Landlock does not restrict
  `stat(2)`, `lstat(2)`, `access(2)`, `flock(2)`, `chmod(2)`, or
  `fcntl(2)`. `fs-mistrust` can still walk parent directories up to `/`
  without any read/list grant outside `--state-dir` and `--cache-dir`.
  If `fs-mistrust`'s `:selfnamed` lookup reads `/etc/passwd` or
  `/etc/group`, `kyubi-tor` can warm up `fs-mistrust` once before
  calling `landlock_restrict_self` (or set `trust_group` appropriately)
  so `/etc` stays closed (verified by the Linux spike).
- **Enforce before starting Tokio.** Per Landlock Erratum 2 in the
  kernel docs, applying `landlock_restrict_self` while single-threaded
  (before `tokio::runtime::Builder::build()`) ensures all worker threads
  inherit the same Landlock domain cleanly and avoids intra-process
  signal-scoping issues.

**Targeted `seccomp` BPF denylist** runs right after Landlock (still
single-threaded, with `PR_SET_NO_NEW_PRIVS` already set). Unlike
`kyubi-decoder`, maintaining a strict syscall allowlist across Tokio,
Arti, SQLite, and libc versions is brittle; instead, a targeted denylist
returns `EPERM` for escape-critical and host-interaction syscalls:

- Process inspection & memory: `ptrace`, `process_vm_readv`,
  `process_vm_writev`, `userfaultfd`
- Kernel attack surface & namespaces: `io_uring_setup`, `bpf`,
  `unshare`, `setns`, `mount`, `umount2`, `pivot_root`, `kexec_load`,
  `kexec_file_load`, `perf_event_open`, `open_by_handle_at`
- Kernel keyrings: `add_key`, `request_key`, `keyctl`
- Dynamic code (`W^X`): deny `PROT_EXEC` on `mmap` and `mprotect`
  (`aws-lc-rs` uses static assembly, no JIT — verify in spike)
- Process execution: deny `execve` and `execveat` when `transports` is
  empty

Close extra file descriptors (`close_range`), keep `RLIMIT_CORE = 0`,
and keep `PR_SET_DUMPABLE = 0`. No user namespaces or `bwrap` are used,
so this works unprivileged inside AppImages, Flatpak, and Ubuntu 24.04+
(where unprivileged user namespaces are restricted by AppArmor).

### Windows: LPAC + Named-Pipe SOCKS transport + Job Object + Mitigations

Checked against
[Microsoft Learn (Implementing an AppContainer, 2025-09-03)](https://learn.microsoft.com/en-us/windows/win32/secauthz/implementing-an-appcontainer),
[Microsoft Learn (IPC / Loopback, 2026-12-15)](https://learn.microsoft.com/en-us/windows/apps/develop/communication/interprocess-communication),
[James Forshaw / Project Zero (2021-08-19)](https://projectzero.google/2021/08/understanding-network-access-windows-app.html),
and Chromium's `sandbox/policy/win/sandbox_win.cc` and commit `3129fd20`
(2026-05-13) on **2026-12-28**.

#### Why LPAC instead of a Restricted Token

`kyubi-decoder`'s `WinNullSid` restricted token denies Winsock
(`\Device\Afd`) and every file on disk. Keeping Winsock working under a
non-AppContainer Restricted Token requires dropping `WinNullSid` and
relying on `Low` integrity (which blocks writes up, not reads up) plus
fragile custom restricting SIDs, without AppContainer's isolated object
namespace or RPC/ALPC rejection. Chromium moved its Windows Network
Service to **Less Privileged AppContainer (LPAC)** for the same reason.

#### LPAC token, ACLs, Job Object, and mitigations (no admin required)

1. **Identity & LPAC policy.** Derive a stable per-install AppContainer
   SID (`DeriveAppContainerSidFromAppContainerName` — or
   `CreateAppContainerProfile` if Winsock requires a profile entry, to
   be checked in the Windows spike) and enable LPAC via
   `PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY`
   (`PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT`), which drops
   `ALL APPLICATION PACKAGES`.
2. **Capabilities.** Grant `internetClient` and
   `privateNetworkClientServer`, plus a custom LPAC capability SID (or
   the Package SID) granted read/write/modify ACEs on `--state-dir` and
   `--cache-dir` alone (owned by the user, so `SetNamedSecurityInfoW`
   needs no administrator rights). Because Arti uses `rustls` +
   `aws-lc-rs`, it should not need `enterpriseAuthentication`,
   `lpacIdentityServices`, or `lpacCom`; the Windows spike checks
   whether Winsock needs `registryRead` or `lpacCryptoServices`.
3. **Job Object & mitigations.** Attach a Job Object with
   `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, UI/clipboard/desktop
   restrictions, and `JOB_OBJECT_LIMIT_ACTIVE_PROCESS = 1` when no PTs
   are configured. Enable process creation mitigations (`DEP`, `ASLR`,
   `HEAP_TERMINATE`, `STRICT_HANDLE_CHECKS`,
   `WIN32K_SYSTEM_CALL_DISABLE`, `PROHIBIT_DYNAMIC_CODE`,
   `IMAGE_LOAD_NO_REMOTE`, `IMAGE_LOAD_NO_LOW_LABEL`, and
   `CHILD_PROCESS_RESTRICTED` when no PTs are configured).

#### Solving Windows' `AppContainerLoopback` block without admin

Windows Filtering Platform's `AppContainerLoopback` filter in
`FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4` drops loopback TCP between an
AppContainer/LPAC process and an unsandboxed desktop process (`kyubi`),
even with `privateNetworkClientServer`.
`CheckNetIsolation LoopbackExempt` requires Administrator privileges and
Microsoft explicitly documents it as a diagnostic tool, not a deployment
mechanism.

**Recommended design — Named Pipe transport behind an in-process
`kyubi-net` loopback listener:**

```mermaid
flowchart LR
    R["reqwest Client (Proxy::all socks5h://127.0.0.1:P)"] --> L["kyubi-net loopback listener (unsandboxed)"]
    L -->|"Windows Named Pipe (DACL: user + LPAC SID)"| T["kyubi-tor (LPAC sandbox)"]
    T -->|"Outbound TCP (internetClient)"| Tor["Tor guards / bridges"]
```

- `kyubi-net` (unsandboxed) binds `127.0.0.1:<port>` itself and hands
  that port to `reqwest::Proxy::all("socks5h://...")`, leaving
  `kyubi-net`'s one HTTP client constructor and D20 untouched.
- For each accepted connection, `kyubi-net` opens a client handle to a
  per-launch randomized Windows Named Pipe (DACL permitting only
  `kyubi`'s user SID and `kyubi-tor`'s LPAC SID) and splices bytes to
  `kyubi-tor`'s existing SOCKS5 `bridge::serve`.
- Zero loopback traffic crosses the AppContainer boundary, no admin
  exemption is needed, and the narrow multi-user loopback port-hijack
  race noted in
  [privacy-and-security.md](../privacy-and-security.md#adversaries) is
  eliminated on Windows.
- *(Alternative to test in the spike)*: passing a parent-created
  `127.0.0.1` listening `SOCKET` handle into LPAC via handle inheritance
  / `WSADuplicateSocket` and checking whether `accept()` keeps
  `IsNonAppContainerLoopback`. Even if that works, the Named Pipe bridge
  is cleaner because it removes local TCP exposure entirely.

#### Known Windows LPAC limits

- **Unprofiled network adapters (VPNs, WSL, Hyper-V, VMware NAT).**
  Chromium's May 2026 commit `3129fd20` documents that Windows'
  `"UWP Default Outbound Block Rule"` drops outbound LPAC connections to
  *non-publicly-routable* addresses (loopback, RFC1918, link-local) when
  Network Location Awareness (NLA) leaves an adapter unprofiled. Public
  Tor guards/relays are publicly routable and unaffected on normal
  adapters, but two cases are affected:
  1. **Local LAN/VPN bridges on RFC1918 addresses** over unprofiled
     adapters.
  2. **The `test-network` E2E harness**, whose private Tor network
     listens on `127.0.0.1` (handled either by running test nodes inside
     the same AppContainer SID or by a dev-only `--no-confine` flag
     gated behind `#[cfg(feature = "test-network")]`, never present in
     release builds).
- **Pluggable transports.** WFP sets `IsAppContainerLoopback` when both
  endpoints share the same AppContainer Package SID (James Forshaw,
  2021-08-19; *inferred* for child PTs — must be verified in the Windows
  spike). If a PT binary is spawned inside the same LPAC, Arti ↔ PT
  loopback should work once `CHILD_PROCESS_RESTRICTED` is relaxed and
  the PT binary receives a read+execute ACE for the LPAC SID.

### macOS: Parameterized Seatbelt (`sandbox_init_with_parameters`)

Checked against Chromium's `sandbox/mac/seatbelt_sandbox_design.md`
(updated 2025-01-30) and `network.sb` on **2026-12-28**.
**Untested on macOS hardware** (same status as `kyubi-decoder`'s macOS
path).

Before starting the Tokio runtime, `kyubi-tor` calls
`sandbox_init_with_parameters` with validated parameters (`STATE_DIR`,
`CACHE_DIR`, and optionally PT binary paths) so paths are never
interpolated into SBPL syntax:

- `(version 1)(deny default)`
- `(allow file-read* file-write* (subpath (param "STATE_DIR")) (subpath (param "CACHE_DIR")))`
- `(allow file-read-metadata)` so `fs-mistrust` can `lstat` parent
  directories up to `/` without reading files or listing directories.
- Minimal read-only rules for `/dev/urandom`, `/dev/null`, and any
  runtime system files required after dyld startup (verify on macOS).
- Bind `127.0.0.1:<port>` *before* `sandbox_init_with_parameters` so
  `network-bind` can be omitted when no PTs are configured, allowing
  `(allow network-inbound (local ip "localhost:*"))` and
  `(allow network-outbound (remote tcp))` (plus `remote udp` and
  `/private/var/run/mDNSResponder` only if PTs or hostname bridges need
  DNS).
- `(allow sysctl-read)` (narrowed to needed keys once measured) and
  `(allow signal (target self))`.
- Zero Keychain, zero `com.apple.SecurityServer`, zero `$HOME` reads,
  and zero `process-fork`/`process-exec` when no PTs are configured.

## Runtime self-probe and `kyubi-core` policy (D15)

Following D850's rule that confinement is *proved at runtime*, not
assumed:

1. **Self-probe (`tor_reach`).** Right after entering confinement — and
   before `kyubi-net` opens any account's `ConnectGate` or sends
   `add_client` — `kyubi-tor` tests what it can still reach:
   - `reads_outside`: tries opening a harmless canary file outside
     `--state-dir`/`--cache-dir` (created by `kyubi-net` in a sibling
     temp path, containing no secret).
   - `writes_outside`: tries creating a file in `temp_dir()`.
   - `parent`: tries opening/signaling its parent PID
     (`kyubi_platform::reaches(parent)`).
   - `new_code`: tries mapping executable writable memory (`RWX`).
   - `programs`: tries spawning itself with `--started-by-reach` (probed
     only when `transports` is empty).
   - `level`: `Full`, `UnsupportedKernel` (Linux kernel without Landlock
     ABI >= 1), or `Failed`.
2. **Protocol extension.** `kyubi-tor` reports this struct in
   `Outgoing::Listening` (bumping `PROTOCOL` to 2, or as a required
   field on the initial handshake before `configure`/`add_client`).
3. **Verified decisions in `kyubi-core` (D15).** A new pure module
   (beside `kyubi_core::decoding` and `kyubi_core::restart`), audited
   and proved in Verus before shell wiring:
   - `tor_confinement_verdict(report, has_transports, policy)` returns
     `Ok(TorConfinementPermit)` or `Err(TorConfinementRefused)`:
     - Never issues a full permit if `reads_outside`, `writes_outside`,
       `parent`, or `new_code` is true, or if `programs` is true when
       `!has_transports`.
     - Under strict policy, refuses any non-`Full` report (fail-closed;
       `ConnectGate` never opens).
     - Under warn-on-unsupported policy (if adopted for pre-5.13 Linux
       kernels), allows only `UnsupportedKernel` with a warning flag,
       and still refuses any partial/leaking sandbox where a confinement
       primitive *was* expected to hold.
   - `configure_requires_restart(old_transports, new_transports)` — pure
     check telling `kyubi-net`'s supervisor to respawn `kyubi-tor`
     whenever the configured PT binary set changes, while allowing
     bridge-line edits without PT changes to reconfigure live.

## Pluggable transports

Three options for when a user configures bridges with pluggable
transports (`obfs4proxy`, `snowflake`, `webtunnel`):

1. **Transport-capable confined mode (recommended first step).** When
   `transports` is empty (the default), `kyubi-tor` runs with child
   processes and new TCP binds forbidden. When `transports` is
   non-empty, `kyubi-net` respawns `kyubi-tor` with child execution
   permitted *only* for the configured PT binary path(s), plus loopback
   bind and read-only system libs/CA roots (still blocking `$HOME`,
   `<config>`, `<data>/accounts/`, keyrings, and parent access). The Tor
   status/settings UI states that pluggable transports widen the
   helper's sandbox.
2. **Separate unmanaged PT processes (possible Phase 2).** `kyubi-net`
   spawns and confines each PT binary in its own process and hands Arti
   only its local SOCKS endpoint (`unmanaged` transport). Stronger
   isolation between Arti and third-party Go/C PT binaries, at higher
   engineering cost.
3. **Confine only without PTs.** Simplest, but leaves users who rely on
   bridges (often the highest-risk users) completely unconfined. Not
   recommended.

## Spikes and verification plan

Before promoting this plan or writing production code, run two small CI
spikes via `on-ci.yml`:

1. **Linux spike:** Boot `arti-client 0.49.0` against both a local test
   network and public Tor under Landlock (ABI v1–v6) + targeted
   `seccomp` with only `--state-dir`, `--cache-dir`, `/dev/urandom`, and
   `/dev/null`. Confirm:
   - whether `fs-mistrust` needs `/etc/passwd` + `/etc/group` or whether
     pre-warming / `trust_group` avoids `/etc` entirely;
   - whether Arti's `static-sqlite` writes anything to `/tmp` when
     `SQLITE_TMPDIR`/`TMPDIR` points inside `--cache-dir`;
   - whether `aws-lc-rs` / Tokio hit any denied syscall or `PROT_EXEC`.
2. **Windows spike:** Boot `arti-client 0.49.0` inside LPAC with
   `internetClient` + `privateNetworkClientServer` + ACEs on
   `--state-dir` and `--cache-dir`. Confirm:
   - minimum LPAC capability set needed by Winsock (`registryRead` /
     `lpacCryptoServices` required or not, and `DeriveAppContainerSid`
     vs `CreateAppContainerProfile`);
   - Named-Pipe SOCKS transport throughput/latency vs inherited
     `TcpListener`;
   - whether a child PT binary spawned inside the same LPAC can talk to
     Arti over `IsAppContainerLoopback`.
3. **macOS spike:** Validate the minimal SBPL profile on a macOS runner
   once macOS CI testing is wired.

Tests shipped with the implementation:

- Per-OS confinement integration tests (parallel to
  `crates/kyubi-decoder/tests/it/confinement.rs`): a confined probe
  proves it can read/write inside `--state-dir`/`--cache-dir` and open
  outbound sockets, while failing to read a canary outside them, write
  to `temp_dir()`, signal/open its parent, map `RWX`, or spawn a child
  (in no-PT mode).
- End-to-end test proving `kyubi-net` refuses to open `ConnectGate` when
  a hostile helper reports a leaked probe.

## Order of work

1. **Phase 0 — CI spikes.** Run the Linux and Windows spikes above and
   record exact findings and kernel/OS measurements.
2. **Phase 1 — Core policy & protocol.** Specify, audit, and prove
   `kyubi_core`'s confinement verdict and PT-restart rules; extend
   `kyubi-tor`'s `listening` handshake.
3. **Phase 2 — Linux confinement.** Implement raw-syscall Landlock (ABI
   v1–v6+) + targeted `seccomp` + `tor_reach` in `kyubi-platform` and
   `tor/kyubi-tor`, with Linux CI tests.
4. **Phase 3 — Windows confinement.** Add the Named-Pipe SOCKS bridge in
   `kyubi-net` / `kyubi-tor` and LPAC + Job Object + mitigations in
   `kyubi-platform`, with Windows CI tests.
5. **Phase 4 — macOS Seatbelt.** Implement
   `sandbox_init_with_parameters` and validate on macOS.
6. **Phase 5 — Pluggable transports.** Wire transport-capable confined
   mode (and evaluate separate unmanaged PT processes if needed).

## Candidate questions

To be assigned `Q`-numbers in [open-questions.md](../open-questions.md)
and settled by `D`-records before implementation:

1. **Linux kernels without Landlock (< 5.13 or compiled out):** Should
   `kyubi-tor` fail closed (refusing to start Tor accounts) or start
   with `seccomp` + hardening only and display a visible warning (with
   an opt-in strict setting to fail closed)? *Recommendation:* warn and
   continue only for `UnsupportedKernel` (strict opt-in available),
   while always failing closed if a supported confinement primitive
   leaks in its self-probe.
2. **Windows transport & sandbox:** Use LPAC + a Windows Named Pipe
   behind `kyubi-net`'s local loopback listener (recommended: full read
   and write isolation, no admin, closes local-user port race), or keep
   direct loopback under a weaker non-AppContainer Restricted Token?
3. **Pluggable transports:** Use transport-capable confined mode
   (recommended first step: allow executing only the configured PT
   binary paths inside `kyubi-tor`'s sandbox), or run PTs as separate
   processes managed by `kyubi-net`?
4. **Windows LAN/VPN bridges on unprofiled adapters:** Accept the
   documented Windows LPAC block on non-publicly-routable outbound
   addresses over unprofiled VPN/virtual adapters (recommended for v1),
   or add a parent-side socket broker for RFC1918 bridge addresses?
