# Plan: on-device data security

Status: **accepted** as a whole by the owner on 2026-12-23 (researched
2026-12-10), and **built in part** the same day. Where a decision record
and this plan differ, the record decides:

| Part | Built as | Differs from the plan |
|---|---|---|
| 1. Keyrings | not built | |
| 2. Passphrase, moves, key files | [D392, D634](../architecture.md#decision-records) | the keys move at a start, not in a running kyubi; no FIDO2 slot |
| 3. Lock | D636 | a lock ends the process and starts it anew; no lock without a passphrase |
| 4. Process hardening | D632, D639, D990 | on Linux a second process opens the connection to the message bus |
| 5. Databases | D630, D631 | no setting turns it off; databases are copied with `VACUUM INTO` |
| 6. Log files | D635 | one file a run, not one an account |

What is left is in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## Summary

Kyubi already encrypts every `matrix-sdk-sqlite` store with a random
32-byte key in the OS keyring
([D14](../architecture.md#decision-records)), seals `accounts.enc`,
`session.enc` and thread memory with XChaCha20-Poly1305 (`KYS1`,
[D32](../architecture.md#decision-records)), and keeps identifiers out
of filenames and keyring entry names
([D23](../architecture.md#decision-records)). Six material gaps remain
between that baseline and strong on-device protection:

1. **OS keyrings provide weak or zero same-user isolation as currently
   wired.** On Windows (`windows-native-keyring-store` 1.1.0) and
   unsandboxed Linux (`zbus-secret-service-keyring-store` 1.0.1), any
   process running as the same OS user can read Kyubi's keys silently
   once logged in. On macOS, Kyubi enables
   `apple-native-keyring-store`'s legacy `keychain` backend instead of
   the code-signing-isolated Data Protection Keychain (`protected`).
   - *Recommendation:* Upgrade macOS signed `.app` builds to Data
     Protection Keychain (`WhenUnlockedThisDeviceOnly`, optional Touch
     ID `RequireUserPresence`) with legacy fallback for unsigned/dev
     builds; move Linux to `oo7` (`0.7.3`, MIT) so Flatpak/Snap builds
     isolate keys through `org.freedesktop.portal.Secret` while staying
     honest that unsandboxed Linux Secret Service has no per-app ACL;
     keep Windows Credential Manager (`persistence = Local`) as baseline
     and add optional CNG TPM (`MS_PLATFORM_CRYPTO_PROVIDER`) or Windows
     Hello key wrapping for user-presence gating, while being explicit
     that Windows offers no non-AppContainer per-app isolation.
2. **Passphrase mode is designed (D14, ST-3/ST-4) but unbuilt.** Today
   `crates/kyubi/src/main.rs:476-481` aborts if no keyring opens, and
   users who distrust the OS keyring cannot choose a passphrase.
   - *Recommendation:* Make passphrase mode a first-class onboarding
     choice (`privacy.at_rest.key_storage = "passphrase"`) as well as an
     automatic fallback, backed by an authenticated `<data>/keys.enc`
     envelope (`KYK1`, RFC 9106 Argon2id wrapping the existing random
     32-byte `StateKey` and per-account `StoreKey`s). Because keys are
     wrapped rather than derived directly from the passphrase, rotating
     the passphrase or migrating between keyring and passphrase mode
     never re-encrypts any SQLite store. Add optional VeraCrypt-style
     keyfiles and leave room in the envelope for a future FIDO2
     `hmac-secret` slot.
3. **No auto-lock exists.** An unlocked Kyubi window leaves every
   account's decrypted messages, `OlmMachine` and `StoreCipher` live in
   RAM indefinitely.
   - *Recommendation:* Add an opt-in lock and auto-lock system proved in
     a new `kyubi-core::lock` module (`LK-1`..`LK-8`), triggered
     manually (`app::Lock`), by inactivity, by OS screen lock, or by OS
     sleep/hibernate (using a `systemd-logind` delay inhibitor on Linux,
     `WM_WTSSESSION_CHANGE`/`WM_POWERBROADCAST` on Windows, and
     `com.apple.screenIsLocked`/`NSWorkspaceWillSleepNotification` on
     macOS). Distinguish honestly between **cryptographic lock**
     (passphrase or user-presence hardware unlock: stops all actors,
     calls `Client::pause().await` to flush/truncate WAL, drops every
     client, key and UI cache) and **screen lock** (plain OS keyring:
     hides UI only, does not remove keys from the unlocked OS keyring).
4. **In-memory hardening is designed
   ([privacy-and-security.md](../privacy-and-security.md#secrets-in-memory))
   but unwired.** Neither `kyubi` nor `kyubi-tor` currently disables
   core dumps, blocks same-user process inspection, or locks key pages
   against swap.
   - *Recommendation:* Wire release-build process hardening in
     `kyubi-platform` (D35): `RLIMIT_CORE = 0` and `PR_SET_DUMPABLE = 0`
     on Linux; `RLIMIT_CORE = 0`, Hardened Runtime and release
     `PT_DENY_ATTACH` on macOS;
     `WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP)`,
     `WerAddExcludedApplication`, safe `SetProcessMitigationPolicy`
     flags (explicitly excluding `ProcessDynamicCodePolicy` / ACG, which
     breaks GPU drivers), and a restricted process DACL with an explicit
     `OWNER RIGHTS` (`S-1-3-4`) ACE on Windows (pending a UI Automation
     / screen-reader compatibility spike). Add a small
     `kyubi-platform::secret_mem` locked-page buffer (`mlock`,
     `MADV_DONTDUMP` and `MADV_WIPEONFORK` on Linux, `VirtualLock` on
     Windows, plus opt-in Linux `memfd_secret(2)` gated by sleep-unlock
     handling because active `memfd_secret` descriptors block
     hibernation). Skip replacing the global allocator with `mimalloc`
     `MI_SECURE=ON` by default.
5. **Value-level SQLite encryption leaks concrete metadata in locked
   `matrix-sdk-sqlite` 0.20.0.** Direct inspection of
   `matrix-sdk-sqlite` 0.20.0's SQL schemas shows plaintext millisecond
   event timestamps (`events.timestamp`), media access timestamps
   (`media.last_access`), thread subscription statuses and bump stamps,
   send-queue enqueue times, unencrypted `set_custom_value` rows,
   repeated keyed-BLAKE3 join hashes across rooms and contacts, and no
   `PRAGMA secure_delete = ON`.
   - *Recommendation:* Adopt full page-level SQLite encryption using
     **SQLite3MultipleCiphers** (`sqlite3mc-src` 207.1.0,
     ChaCha20-Poly1305, zero OpenSSL dependency, GPLv3-compatible
     permissive licences) combined with `SQLITE_TEMP_STORE=3`,
     `PRAGMA secure_delete = ON`, and defense-in-depth alongside
     `StoreCipher`. Prefer upstreaming a small `on_connect` / `page_key`
     hook to `matrix-sdk-sqlite` (and a `bundled-sqlite3mc` feature to
     `libsqlite3-sys`), with a fail-closed `sqlite3_auto_extension` +
     `sqlite3_key_v2` prototype spike first to validate performance, WAL
     concurrency and migration before taking any `[patch.crates-io]`
     commitment. Reject forking `matrix-sdk-sqlite` (12,195 LOC),
     hand-rolling a custom encrypting Rust VFS, bundling OpenSSL on
     Windows for SQLCipher, or adopting a Whisker-style archive-on-lock
     vault as Kyubi's default backend.
6. **Opt-in log files were previously planned as plain-text JSON Lines,
   and in-memory log buffers lack key/scratch hardening.**
   ([D74](../architecture.md#decision-records), **decided** 2026-12-10.)
   Even after verified D22/D33 redaction, plain-text `<cache>/logs/`
   files would still expose millisecond activity timelines (`time_ms`),
   per-`acct-id` usage cadence, event names, numeric/boolean fields, and
   non-identifier dependency text. Meanwhile, `crates/kyubi/src/logs.rs`
   keeps `Redactor.key` in an unzeroized `[u8; 32]` and allocates
   unzeroized pre-redaction scratch strings.
   - *Recommendation:* Keep `privacy.logs.to_file = false` by default.
     When enabled, write framed 256-bit `XChaCha20-Poly1305` streams
     (`KYL1`, keyed from `StateKey` via domain-separated BLAKE3, zero
     new crates, post-quantum symmetric) under `<cache>/logs/`. Gate
     `kyubi logs <file>` on whatever authentication the active key
     storage requires (passphrase, Windows Hello/TPM, macOS Touch ID, or
     OS keyring) while keeping D22 outline-first output. Leave dev-only
     `kyubi-ctl logs` unencrypted over the local automation socket
     unless a test specifically exercises log encryption. Harden
     in-memory logs with process hardening (Section 4.1), `SecretBuf`
     for `Redactor.key`, zeroized pre-redaction scratch and evicted
     `LogRing` records, and full ring wipe plus tag-key rotation on
     lock.

## Threat model and honest limits

Every recommendation below maps to a concrete adversary from
[privacy-and-security.md](../privacy-and-security.md#adversaries):

| Adversary | What this plan improves | What still cannot be guaranteed |
|---|---|---|
| **Offline disk thief** (powered-off disk, stolen backup, cloud sync of `<data>`) | Passphrase mode removes reliance on the OS login password; full SQLite encryption eliminates plaintext event/media timestamps, table row counts, value lengths and BLAKE3 room/contact grouping; encrypted opt-in log files (`KYL1`, D74) hide `<cache>/logs/` activity timelines, event names and dependency text; `PRAGMA secure_delete = ON` clears deleted SQLite pages | Account count (`acct-*` directories), coarse DB and log file sizes and modification times; plaintext `<config>` files (D32); SSD wear-levelling blocks and OS swap/hibernation files (use full-disk encryption) |
| **Other local OS users** | Wires startup `0700` + owner check (Q159) on Unix and protected DACL checks (ST-1) on Windows across `<config>`, `<data>`, `<cache>`; adds `PR_SET_DUMPABLE` and process DACL hardening | Administrator / `root` accounts can always take ownership or read kernel memory |
| **Casual walk-away / unlocked desktop** | Auto-lock (idle, screen lock, sleep) and manual `app::Lock` clear UI, drop keys, wipe `LogRing` and rotate the redactor tag key, and stop actors | In plain OS keyring mode without biometric/passphrase re-auth, locking is UI-only; someone with a shell as your user can still read the keyring |
| **Unsandboxed third-party app running as the same OS user** | Passphrase mode keeps keys off the OS keyring while locked; macOS Data Protection Keychain isolates keys by code-signed access group; Flatpak + `oo7` isolates via Secret Portal; Linux `PR_SET_DUMPABLE` and Windows `OWNER RIGHTS` process DACL block casual `ptrace`/`ReadProcessMemory`; `SetProcessMitigationPolicy` blocks global DLL hooks | **Malware with arbitrary code execution as your user remains out of scope once unlocked.** Same-user malware can replace an unsigned binary on disk, attach before startup hardening, log keystrokes, or steal decrypted messages from `matrix-sdk` / GPUI heap memory while unlocked |

## Current baseline in Kyubi

Checked in repository sources on **2026-12-10**:

- **Storage and sealing (`crates/kyubi-matrix/src/storage/`):**
  `OsKeyring` (`keyring-core` 1.1.0 + `windows-native-keyring-store`
  1.1.0, `apple-native-keyring-store` 1.0.3 with `keychain` only,
  `zbus-secret-service-keyring-store` 1.0.1) holds random 32-byte
  `StoreKey` (`acct-<uuid>/store-key`), `StateKey` (`app/state-key`) and
  `Session` (`acct-<uuid>/session`, falling back to `session.enc` when
  `StoreError::TooLarge`). `sealed.rs` seals `accounts.enc`,
  `session.enc` and thread memory (`KYS1` + 24-byte random `XNonce` +
  `XChaCha20-Poly1305` with purpose AAD). `Purpose::WindowLayouts` is
  defined (`sealed.rs:31`) but not wired.
- **Core storage decisions (`crates/kyubi-core/src/storage.rs`):**
  Verus-verified predicates already cover `acl_acceptable` (ST-1, ST-2),
  `choose_secret_store` over `KeyStorage::{Keyring, Passphrase}`
  (ST-3..ST-5), `state_key_action` (ST-8), `session_place` (ST-9), and
  `mode_acceptable` / `mode_refusals` (ST-11, ST-12).
- **Startup wiring (`crates/kyubi/src/main.rs:460-482`):** Always passes
  hardcoded `KeyStorage::Keyring` to `choose_secret_store`, returns an
  error when `SecretStore::Passphrase` is chosen, and does not yet apply
  `kyubi_platform::set_owner_only` or startup permission checks to
  `<config>`, `<data>` and `<cache>`. `argon2` 0.6.0 is in `Cargo.toml`
  as an unused stub (`crates/kyubi-matrix/src/lib.rs:40`).
- **Actor teardown
  (`crates/kyubi-matrix/src/account/actor.rs:1977-2023`):**
  `Command::Stop` already performs an ordered shutdown (stops room
  views, `sync.stop().await`, session task, event handlers, background
  tasks, leaves `KeyPool`, drops `actor`), but relies on
  `deadpool_sync::SyncWrapper::drop` on a background thread rather than
  calling `matrix_sdk::Client::pause().await` (checked in locked
  `matrix-sdk` 0.20.0 `src/client/mod.rs:4348-4358`) to synchronously
  checkpoint and close SQLite connections before dropping.
- **Platform crate (`crates/kyubi-platform/`):** Holds Windows
  owner-only DACLs and detached child spawning (D35), with no process
  hardening, memory locking, or OS sleep/lock listeners yet.
- **Logging (`crates/kyubi/src/logs.rs`,
  `crates/kyubi-ui/src/logs.rs`):** `RingLayer` runs every string
  through `kyubi-core::redact` and pushes records to an in-memory
  `LogRing` (4,096 records). File writing for `privacy.logs.to_file` is
  not wired yet (`to_json` is `#[cfg(test)]`), `kyubi logs <file>`
  currently parses plain JSON Lines, `Redactor.key` is an unzeroized
  `[u8; 32]`, and `Collect::record_debug` / `Redactor::redact` allocate
  unzeroized pre-redaction scratch strings.

---

## 1. Securing OS keyring usage per platform

Each OS offers a different ceiling for keyring security. Kyubi should
take the strongest mechanism each OS actually provides, and never claim
per-app isolation on platforms where the OS does not enforce it.

| Platform | Current backend | Recommended upgrade | Real isolation gained | Hard platform limit |
|---|---|---|---|---|
| **macOS** | `apple-native-keyring-store` 1.0.3 (`keychain` — legacy Login Keychain) | Dual mode: **`protected` (Data Protection Keychain)** in signed `.app` bundles with `WhenUnlockedThisDeviceOnly` + optional Touch ID (`RequireUserPresence`); fallback to `keychain` in unsigned/CLI/dev builds | **Real per-app isolation** via code-signed `keychain-access-groups` entitlements; other apps and `security` CLI cannot see or read items | Requires Apple Developer signing + embedded provisioning profile (`amfid` rejects restricted entitlements on unsigned/ad-hoc builds; Apple TN3137) |
| **Linux / BSD** | `zbus-secret-service-keyring-store` 1.0.1 (host D-Bus Secret Service) | **`oo7` 0.7.3** (MIT, MSRV 1.95) for auto-detected Portal Secret (`org.freedesktop.portal.Secret`) inside Flatpak/Snap + host `org.freedesktop.secrets` outside; optional dedicated locked collection (`kyubi`) | **Real per-app isolation inside Flatpak/Snap** (per-app secret file keyed by portal, off host D-Bus) | Unsandboxed apps sharing the user session D-Bus can read any unlocked Secret Service collection; no per-app ACL exists in `org.freedesktop.secrets` |
| **Windows** | `windows-native-keyring-store` 1.1.0 (Credential Manager, `persistence = Local`) | Keep Credential Manager (`Local`) as baseline; add optional **CNG TPM (`MS_PLATFORM_CRYPTO_PROVIDER`)** or **Windows Hello (`KeyCredentialManager`)** key wrapping with user-presence prompt | Stops *silent* background reads by other apps and binds keys to local TPM hardware + PIN/biometric dictionary-attack protection | **No per-app isolation outside AppContainer/MSIX.** Tested on Windows 11 build 26200 (May 2026): even `KeyCredentialManager` is user-scoped for classic Win32 / WinUI 3 apps |

### 1.1 macOS: Data Protection Keychain with signed-bundle detection

Checked in Apple Technical Note TN3137
(*On Mac keychain APIs and implementations*) and locked
`apple-native-keyring-store` 1.0.3 (`src/protected.rs`) on
**2026-12-10**:

- `apple-native-keyring-store` 1.0.3 already ships the `protected`
  feature targeting `kSecUseDataProtectionKeychain` with local-only
  storage (`cloud-sync` defaults to `false`) and built-in `AccessPolicy`
  variants:
  - `WhenUnlockedThisDeviceOnly` (default recommendation: never syncs to
    iCloud Keychain, unreadable while the Mac is locked).
  - `RequireUserPresence` (opt-in Touch ID / Apple Watch / device
    passcode prompt via `SecAccessControl` on unlock).
- **Why dual-mode is required:** TN3137 states that Data Protection
  Keychain access groups come from code-signing entitlements
  (`keychain-access-groups`) authorized by an embedded provisioning
  profile inside an `.app` bundle. Unbundled `cargo run` binaries,
  Homebrew source builds and ad-hoc signed builds fail with
  `errSecMissingEntitlement` (`-34018`).
- **Concrete design:**
  1. Enable both `keychain` and `protected` features on
     `apple-native-keyring-store` on macOS.
  2. At keyring init, probe whether the running bundle carries an
     embedded provisioning profile and can open
     `protected::Store::new()` (recorded as a plain fact
     `MacKeychainKind::{DataProtection, Legacy}` passed to
     `kyubi-core::storage`).
  3. Release macOS `.app` bundles signed with Developer ID embed a
     Developer ID provisioning profile granting Kyubi's single access
     group (`<TeamID>.<bundle-id>`) and never set
     `kSecAttrSynchronizable`.
  4. On first launch of a newly signed release bundle over an older
     legacy Login Keychain installation, migrate `app/state-key` and
     `acct-*/store-key` from Login Keychain into Data Protection
     Keychain, verify read-back, then delete the legacy copies.
  5. **Alternative for unsigned Touch ID quick unlock (optional
     later):** A hardware-sealed
     `CryptoKit.SecureEnclave.P256.KeyAgreement.PrivateKey.dataRepresentation`
     blob (as used by `anomalyco/deadbolt`) binds a wrapping key to the
     Mac's Secure Enclave and `.biometryCurrentSet` *without* a
     provisioning profile, but requires shipping a tiny compiled Swift
     helper and does not isolate against same-user processes other than
     forcing a Touch ID prompt. Keep Data Protection Keychain as the
     primary release path.

### 1.2 Linux and BSDs: `oo7` portal isolation and collection hygiene

Inspected on crates.io and `linux-credentials.github.io/oo7`
(2026-12-10):

- `oo7` 0.7.3 (released 2026-11-21, `MIT`, MSRV 1.95, async `zbus`
  stack—compatible with Kyubi's Rust 1.100.0 and Tokio runtime)
  implements both `org.freedesktop.secrets` and the sandboxed
  `org.freedesktop.portal.Secret` + libsecret-compatible encrypted file
  backend.
- Inside a Flatpak (or Snap with secret portal), `oo7::Keyring::new()`
  automatically fetches a per-app key over the Secret portal and keeps
  Kyubi's secrets inside an app-private encrypted file. Other host or
  sandboxed apps never see Kyubi's items on the host Secret Service bus.
- Outside a sandbox (plain native package / tarball on Linux or BSD):
  - Any process connected to the user's session D-Bus can read any
    unlocked collection in GNOME Keyring, KWallet or `oo7-daemon`.
  - **Optional hardening:** Support configuring a dedicated Secret
    Service collection (`privacy.at_rest.linux_keyring_collection`,
    default `default` / `login`, optional `kyubi`) that stays locked
    until Kyubi unlocks it via the Secret Service prompt and can be
    re-locked on Kyubi lock (`keyring.lock().await`). Because a
    dedicated collection still relies on the user typing a collection
    password and remains readable to D-Bus peers while unlocked,
    **Kyubi's own Passphrase mode (Section 2) is strictly stronger** for
    unsandboxed Linux users who want protection from other local apps.
  - Shipping an official **Flatpak** (with restricted filesystem
    permissions—only Kyubi's own data/config/cache dirs, no home
    wildcard, no host D-Bus `org.freedesktop.secrets` talk permission)
    is the cleanest way on Linux to combine OS-managed auto-unlock with
    real per-app secret isolation.
  - On Linux, `oo7` replaces `zbus-secret-service-keyring-store` (or
    coexists during migration because both read/write standard
    `org.freedesktop.secrets` attributes `service` and `username`;
    verify exact attribute parity in a T1a test before switching). Note
    BSD support: confirm `oo7` compiles on FreeBSD/OpenBSD before
    dropping `zbus-secret-service-keyring-store` on BSD targets.

### 1.3 Windows: Credential Manager baseline plus optional TPM / Windows Hello wrapping

Based on Microsoft Learn CNG/DPAPI documentation and Microsoft Q&A
Windows 11 build 26200 testing (May 2026, checked 2026-12-10):

- **Why Credential Manager and `KeyCredentialManager` do not isolate
  unsandboxed Win32 apps:** Classic Win32 and WinUI 3 apps run without
  an AppContainer sandbox. Both Credential Manager (`CredWrite` /
  `CredRead`, backed by user DPAPI) and WinRT `KeyCredentialManager`
  scope secrets to the interactive Windows user account, not to the
  calling executable. A May 2026 test on Windows 11 build 26200 showed
  separate packaged WinUI 3 apps with different publishers opening and
  deleting each other's `KeyCredentialManager` keys by name; Microsoft
  confirmed per-app isolation only holds inside UWP/AppContainer
  sandboxes.
- **Never use `UserConsentVerifier` alone as a security gate.**
  `UserConsentVerifier.RequestVerificationAsync` returns a boolean UI
  result without releasing any cryptographic key; an attacker with local
  access or code execution can bypass the check without touching the
  data.
- **Concrete Windows upgrades:**
  1. **Keep Credential Manager (`persistence = Local`) as the default
     keyring mode** (already built and tested in `kyubi-matrix`), with
     `session.enc` overflow for sessions above 2,560 bytes (Q37).
  2. **Add an opt-in TPM / hardware-backed wrapping mode
     (`privacy.at_rest.windows_tpm_wrap`, proposed)** using Windows CNG
     `MS_PLATFORM_CRYPTO_PROVIDER` (`NCryptOpenStorageProvider` ->
     `NCryptCreatePersistedKey` for a non-exportable RSA-2048 OAEP key
     in the TPM, optionally paired with `NCRYPT_PREFER_VBS_FLAG` where
     VBS is enabled and `NCRYPT_UI_POLICY_PROPERTY` with
     `NCRYPT_UI_FORCE_HIGH_PROTECTION_FLAG` or Windows Hello PIN):
     - A random 32-byte master key is wrapped with `NCryptEncrypt`
       (OAEP-SHA256) and stored in `<data>/keys.tpm.enc`; unwrapping at
       launch calls `NCryptDecrypt` inside the TPM.
     - Benefits: the wrapping private key never leaves the TPM
       (defeating offline DPAPI master-key extraction even if the user's
       Windows password is weak), TPM dictionary-attack lockout protects
       PIN retries even across reboots, and high-protection UI policy
       prevents *silent* background reads by other processes while the
       user is logged in.
     - Honest caveat: if the user creates the key without a PIN/UI
       prompt, another same-user Win32 process can still call
       `NCryptOpenKey` and `NCryptDecrypt`; and if the TPM is cleared or
       motherboard replaced, the local cache must be re-synced from the
       homeserver (Matrix E2EE recovery key restores chat history).
  3. **True per-app isolation on Windows:** Either **Passphrase mode**
     (Section 2, works immediately on every Windows install) or a future
     **MSIX / AppContainer** packaged distribution (where Windows
     enforces per-package isolation for Credential Manager,
     `KeyCredentialManager`, and local app storage; requires verifying
     how GPUI, `kyubi-tor` child spawning and arbitrary user `<config>`
     paths behave inside AppContainer).

---

## 2. Passphrase mode: first-class option and automatic fallback

*Built since, 2026-12-23 ([D392](../architecture.md#decision-records)):*
the automatic fallback, with `keys.enc` as in 2.2 but for its payload,
which is not JSON: the state key's 32 bytes, then for each account the
16 bytes of its `acct-id` and the 32 of its store key. So no copy of a
key passes through a text encoder. The core's rules are ST-19 to ST-22
of
[verification.md §20](../verification.md#20-storage-decisions),
whose numbers this plan uses for other things. Not built: choosing the
passphrase where a keyring works, 2.4's cooldown, change, migration and
reset, key files, and everything after section 2.

[D14](../architecture.md#decision-records) already decided that Kyubi
supports a passphrase-backed key store (`privacy.at_rest.key_storage`:
`keyring` | `passphrase`), and `kyubi-core::storage` already proves
`choose_secret_store` (ST-3, ST-4). This section turns that outline into
an implementable specification that treats passphrase mode as an
explicit, ergonomic choice—not only an emergency fallback.

### 2.1 Why users should be able to choose it explicitly

- **Defeats silent same-user keyring reads while locked:** Keys never
  enter Windows Credential Manager or Linux Secret Service.
- **Decouples Kyubi from OS login password strength:** A user with a
  short desktop PIN or autologin still gets a high-entropy Argon2id
  passphrase protecting all Matrix accounts and stores.
- **Portable across headless, minimal, and Tails/Whonix environments:**
  Works identically with no D-Bus Secret Service daemon installed.

### 2.2 Master envelope format: `<data>/keys.enc` (`KYK1`)

Rather than feeding the user's passphrase into `matrix-sdk-sqlite`
(which would run PBKDF2 four times per account on every open and force
re-encrypting every database to change the passphrase), Kyubi keeps its
existing random 32-byte `StateKey` and per-account `StoreKey`s and wraps
them inside one authenticated file, `<data>/keys.enc`:

```text
Offset  Size      Field
0       4         Magic: b"KYK1"
4       1         Format version: 1
5       1         Flags bitfield:
                    bit 0: keyfiles_mixed (informational? NO — keep 0 so
                           the header never leaks whether keyfiles are used;
                           reserve flags for algorithm/slot schema only)
6       2         Reserved (0x0000)
8       4         Argon2id m_cost in KiB (u32 LE)
12      4         Argon2id t_cost iterations (u32 LE)
16      4         Argon2id p_cost lanes (u32 LE)
20      16        Random Argon2id salt
36      24        Random XChaCha20-Poly1305 XNonce
60      N + 16    XChaCha20-Poly1305 ciphertext + Poly1305 tag
                  AAD = bytes[0..60] (the entire 60-byte header)
```

Key properties of `KYK1`:

1. **Header authenticated as AAD:** Authenticating bytes `0..60` stops
   an attacker with write access to `<data>` from downgrading `m_cost`
   or `t_cost` or swapping headers across installations.

2. **Clamped KDF bounds verified in `kyubi-core::storage`:** Before
   allocating Argon2id memory, the shell passes
   `(m_cost, t_cost, p_cost)` to a verified core predicate
   `kdf_params_acceptable` (`ST-18`):
   - Accepted range: `m_cost` in `16_384..=1_048_576` KiB (16 MiB to 1
     GiB), `t_cost` in `1..=16`, `p_cost` in `1..=16`.
   - Rejects a tampered file that tries to either weaken derivation
     below 16 MiB or trigger an OOM DoS by requesting gigabytes.

3. **Explicit RFC 9106 defaults:** `argon2` 0.6.0's built-in
   `Params::DEFAULT` is only 19 MiB / `t=2` / `p=1` (checked in locked
   `argon2-0.6.0/src/params.rs:48-68`). Kyubi uses
   **RFC 9106 second-recommended parameters** by default:
   `m_cost = 65_536` KiB (64 MiB), `t_cost = 3`, `p_cost = 4` (or
   `p_cost = 1` on single-core/low-RAM hosts), targeting ~250–400 ms on
   desktop CPUs with an optional `strong` preset (`m_cost = 262_144`
   KiB = 256 MiB, `t_cost = 4`, `p_cost = 4`).

4. **Encrypted JSON payload inside `keys.enc`:**

   ```json
   {
     "version": 1,
     "state_key": "<base64 32 bytes>",
     "store_keys": {
       "acct-<uuid>": "<base64 32 bytes>"
     }
   }
   ```

   - **No sessions inside `keys.enc`:** Extend
     `kyubi-core::storage::session_place` (ST-9) so that under
     `SecretStore::Passphrase`, sessions always live in
     `<data>/accounts/<acct-id>/session.enc` (already sealed with
     `XChaCha20-Poly1305` under the account's `StoreKey`). That means
     OAuth/Matrix token refreshes (`TokensRefreshed`) never need to
     re-encrypt `keys.enc` or touch the KEK, and `keys.enc` is only
     rewritten when an account is added, removed, or the passphrase is
     changed.
   - **No plaintext identifiers:** The payload contains only `acct-id`s
     and random 32-byte keys (no MXIDs, homeservers or labels); the
     entire document is encrypted and written atomically via
     `sealed::write_atomically`.

5. **Optional keyfile(s) (VeraCrypt/Whisker pattern, opt-in):**
   - Users may optionally pair their passphrase with one or more
     keyfiles (e.g., on a removable USB drive).
   - Following Whisker's clean construction (`vault.rs:632-664`), hash
     the first 1 MiB of each non-empty keyfile with domain-separated
     BLAKE3 (`b"kyubi keyfile v1\0"`), sort the 32-byte digests (so file
     selection order does not matter, while all selected files are
     required), hash the sorted digests with `b"kyubi keyfiles v1\0"`,
     and mix into Argon2id's secret input via HKDF/BLAKE3 (or Argon2id
     `secret` key parameter).
   - Do **not** record in `keys.enc`'s plaintext header whether keyfiles
     were used; `keys.enc` looks identical either way.

6. **Future multi-slot / hardware extension (design-compatible):**
   - If a future phase adds a FIDO2 `hmac-secret` hardware key
     (`ctap-hid-fido2` 3.6.1, MIT, MSRV 1.89) or an emergency recovery
     key for `keys.enc`, bump format version to `2` where an inner
     random 32-byte `VaultKey` encrypts the payload and each unlock
     factor (passphrase Argon2id slot, FIDO2 `hmac-secret` slot, Windows
     TPM slot) holds an independent 32-byte XChaCha20-Poly1305 wrapped
     copy of `VaultKey`. Keeping `KYK1` versioned makes that migration
     lossless.

### 2.3 In-memory `PassphraseStore` and `SecretStore` trait

`PassphraseStore` implements `kyubi_matrix::storage::SecretStore`:

- Constructed **only** after `keys.enc` is decrypted (or created on
  first run) with the KEK held in a locked `SecretBuf<[u8; 32]>`
  (Section 4.2) and the passphrase itself zeroized immediately after
  Argon2id finishes.
- `get(StateKey)` / `get(StoreKey(acct))` returns clones wrapped in
  `Zeroizing<Vec<u8>>` from the in-memory key map.
- `set(StateKey | StoreKey(acct))` and `delete(...)` update the
  in-memory map and atomically rewrite `<data>/keys.enc` under the same
  KEK with a fresh 24-byte nonce (and fresh salt on passphrase rotation)
  while holding a single write mutex (matching `AccountBook`'s
  serialization).
- `set(Session(_))` returns `StoreError::TooLarge` (or
  `session::persist` checks
  `kyubi_core::storage::session_place(store_kind, too_large)` directly),
  routing sessions straight to `session.enc`.
- On **lock** (Section 3), `PassphraseStore` is dropped: the KEK and
  every 32-byte key in the map are zeroized and unlocked/unmapped.

### 2.4 Onboarding, startup, CLI, migration and recovery

- **First-run onboarding (explicit choice):** Before creating the first
  account (or `accounts.enc`), onboarding offers a clear two-choice
  card:
  1. **OS Keyring (default)** — unlocks automatically with your OS
     login; explains platform caveat plainly ("other apps running as
     your user on Windows/Linux can read the unlocked keyring").
  2. **Kyubi Passphrase** — requires entering a passphrase when Kyubi
     starts (and after auto-lock); never writes keys to the OS keyring;
     optional keyfile picker.
  - If the OS keyring cannot open on startup, onboarding pre-selects
    **Kyubi Passphrase** and displays the `keyring_unavailable` notice
    (ST-4).
- **Startup gate:** When `privacy.at_rest.key_storage = "passphrase"`
  (or `keys.enc` exists and keyring is unavailable), `kyubi` opens the
  window directly onto the **Unlock** screen (`ViewKind::LockScreen`,
  Section 3) *before* opening `AccountBook`, `accounts.enc`, any
  `AccountActor`, or `kyubi-tor`.
  - Wrong passphrase: Argon2id already enforces ~300 ms per attempt; add
    a verified retry cooldown in `kyubi-core::lock` after 5 consecutive
    failures (e.g., 2s -> 5s -> 15s) and report a generic error
    ("Passphrase did not unlock Kyubi's key store") without leaking
    account existence.
  - **CLI subcommands:**
    - `kyubi config ...` needs neither `keys.enc` nor the OS keyring
      (`<config>` stays plain text per D32), so it works without
      prompting.
    - `kyubi logs <file>`
      **authenticates through the active key storage** per D74—prompting
      for the passphrase (and optional keyfiles) in passphrase mode,
      triggering Windows Hello/TPM or macOS Touch ID when enabled, or
      reading the OS keyring—to obtain `StateKey` and decrypt `KYL1` log
      files before printing the D22 outline (Section 6.2).
- **Passphrase rotation (`security::ChangePassphrase`):** Re-prompts for
  current passphrase, verifies against `keys.enc`, derives a new KEK
  with a fresh 16-byte salt and fresh 24-byte nonce, re-writes
  `keys.enc` atomically, verifies open under the new KEK, and swaps the
  in-memory KEK. Zero database re-encryption needed.
- **Mode migration (`security::MigrateKeyStorage`, verified state
  machine `ST-19`..`ST-21` in `kyubi-core::storage`):**
  - *Keyring -> Passphrase:*
    1. Read `StateKey` and every registry account's `StoreKey` from
       `OsKeyring`.
    2. Ensure every account's session is persisted to `session.enc`
       (under its `StoreKey`) and verified readable before removing any
       keyring entry.
    3. Prompt for new passphrase (and optional keyfiles); seal and
       atomically write `<data>/keys.enc`; verify open.
    4. Write `privacy.at_rest.key_storage = "passphrase"` to application
       settings.
    5. Delete `app/state-key`, `acct-*/store-key` and `acct-*/session`
       from `OsKeyring`. (If crash occurs before step 5, next start sees
       `passphrase` setting + valid `keys.enc` and cleans up leftover
       keyring entries after user confirmation.)
  - *Passphrase -> Keyring:*
    1. Open `OsKeyring` and verify write/read-back with a probe entry.
    2. Write `StateKey` and all `StoreKey`s to `OsKeyring`, verify
       read-back of every entry.
    3. Write `privacy.at_rest.key_storage = "keyring"` to application
       settings.
    4. Overwrite `<data>/keys.enc` with zeros, `sync_all`, and remove
       it.
- **Forgotten passphrase recovery:** Never silently overwrite `keys.enc`
  or `accounts.enc`. Provide an explicit **"Reset local data..."** flow
  requiring typed confirmation that moves `keys.enc` and `accounts.enc`
  aside (or wipes `<data>` and `<cache>`) and notes that Matrix accounts
  remain on their homeservers and E2EE history can be restored with each
  account's Matrix recovery key after signing back in.

---

## 3. Optional auto-lock

### 3.1 Should Kyubi have optional auto-lock?

**Yes.** Auto-lock solves two distinct problems:

1. **Physical walk-away and sleep/hibernation exposure:** Stopping
   accounts and dropping keys from RAM before suspend/hibernate or after
   idle time shrinks the window during which decrypted chats,
   `StoreCipher`s, `OlmMachine`s and access tokens sit in memory or on
   screen.
2. **Pairing with Passphrase mode (and Linux `memfd_secret`):** Without
   lock/auto-lock, a user who chooses Passphrase mode has to quit Kyubi
   completely to evict keys from RAM. With auto-lock on sleep, Kyubi
   also releases any `memfd_secret` file descriptors before hibernation
   (Section 4.2).

**Default posture:**

- Under `passphrase` mode: enabled by default at **15 minutes** idle
  (`privacy.at_rest.auto_lock_minutes = 15`), plus
  `lock_on_screen_lock = true` and `lock_on_sleep = true`.
- Under `keyring` mode: **off by default** (`auto_lock_minutes = 0`),
  opt-in. Why: automatically locking a chat client in keyring mode would
  surprise users by silencing notifications, and—more
  importantly—**locking under plain OS keyring mode is only a screen lock**
  unless paired with a separate unlock gate.

### 3.2 Two honest lock levels (never conflated in UI)

`kyubi-core::lock` classifies the active lock strength from
`(SecretStore, OS user-presence gate)`:

1. **Cryptographic lock** (active in `Passphrase` mode, macOS Data
   Protection Keychain with `RequireUserPresence`, or Windows TPM
   high-protection mode):
   - Stopping and dropping every key truly removes decryption capability
     from the running process. Re-unlocking requires the passphrase (or
     OS biometric/TPM hardware release).
2. **Screen lock only** (active in plain `OsKeyring` mode if the user
   turns auto-lock on without a passphrase or hardware user-presence
   gate):
   - Blanks every window behind the lock screen and requires OS
     authentication (Touch ID / Windows Hello `UserConsentVerifier` /
     polkit) or an app lock passphrase to reveal the UI.
   - Settings explicitly state: *"Screen lock hides Kyubi when you step
     away, but your OS keyring stays unlocked for your user session.
     Switch to Kyubi Passphrase for cryptographic locking."*

### 3.3 Exact lock teardown sequence

When `kyubi-core::lock` transitions `Unlocked -> Locking` (for a
cryptographic lock):

1. **UI immediately swaps every open window to `LockScreen`** (before
   async teardown finishes, so screen contents vanish on the very next
   frame). No window title, snapshot (`D25`), or AccessKit node exposes
   any account label, room name, unread count or draft text.
2. **Dismiss desktop notifications** belonging to Kyubi (where the OS
   notification API supports withdrawal) so previews do not linger in
   notification centers while locked.
3. **Clear UI caches:** drop all `TimelineRow` buffers, room lists,
   search results, member lists, decoded GPUI images, avatar bytes, and
   `KeyPool` cached decrypted rows.
4. **Stop every running `AccountActor` cleanly:**
   - Send `Command::Stop` to every actor in parallel.
   - Inside `actor.rs` shutdown (extending lines 1991–2020), after
     `actor.sync.stop().await`, call **`actor.client.pause().await`**
     (`matrix-sdk` 0.20.0 `src/client/mod.rs:4348`), which disables the
     send queue, waits for in-flight SQLite writes, checkpoints and
     truncates WAL (`PRAGMA wal_checkpoint(TRUNCATE)`), and drains the
     connection pool before `drop(actor)` runs.
   - Drop `AccountActor`, `Client` (and its `StoreCipher` and
     `OlmMachine`), `StoreKey`, `StoredSession`, and `KeyPool` members.
5. **Flush and close encrypted logs, wipe in-memory logs, and drop all
   keys:**
   - If `privacy.logs.to_file` is active, flush any pending records into
     a `Final` `KYL1` frame, close the file handles, and zeroize every
     active log `FileKey` and `LogRootKey` (Section 6.1).
   - Clear and zeroize `LogRing` and drop `Redactor`'s locked BLAKE3 tag
     key (rotating to a fresh key on unlock; Section 6.4).
   - Drop `AccountBook`, `StateKey`, `PassphraseStore` (KEK + all
     `StoreKey`s), and the in-process SQLite page-key table (Section 5),
     zeroizing every `SecretBuf` and closing any `memfd_secret` fd.
6. **Put `kyubi-tor` into `dormant` or stop it** (zero active circuits
   while locked; avoids background network traffic revealing presence
   while locked).
7. **Clear composer drafts:** Default **discard** unsent drafts on
   cryptographic lock (or, if the user enables draft retention, seal
   them under `StateKey` into `<data>/session/drafts.enc` before step 5
   zeroizes `StateKey` — candidate question below).
8. Transition `Locking -> Locked`, emitting a pinned D22 log event
   (`app.locked`, with
   `reason: "manual" | "idle" | "screen_lock" | "sleep"` and
   `strength: "cryptographic" | "screen_only"` — zero identifiers).

**Unlock sequence (`Locked -> Unlocking -> Unlocked`):**

1. User enters passphrase (plus optional keyfiles) or completes OS
   biometric/TPM prompt on `LockScreen`.
2. Re-open `PassphraseStore` / `SecretStore` and `AccountBook`; verify
   `accounts.enc` opens.
3. Restore accounts via the existing `Manager::restore_listing` path
   with D11 per-account startup jitter (never fanning out
   simultaneously).
4. Reconcile workspace panels from the in-memory layout structure (or
   sealed `session/windows.enc`, wired 2026-12-19 by D110) and emit
   `app.unlocked`.

### 3.4 Triggers and OS integration

All OS triggers live in `kyubi-platform` (D35) and emit plain
`LockTrigger::{Manual, Idle, ScreenLocked, SystemSleep}` events to the
shell, which consults `kyubi-core::lock`:

- **Manual:** Named GPUI action `app::Lock` (default binding proposed:
  `ctrl-alt-l` / `cmd-ctrl-l`, plus command palette and `kyubi-ctl do`,
  D25).
- **Inactivity timer:** Record monotonic `Instant` on every GPUI
  keyboard, pointer, and scroll event across any Kyubi window; check
  every 15 seconds against `privacy.at_rest.auto_lock_minutes`. (Do
  *not* poll OS-wide input hooks by default—measuring Kyubi's own input
  requires zero special macOS Input Monitoring permissions and avoids
  privacy-sensitive global input APIs.)
- **OS screen lock and sleep/hibernate (checked 2026-12-10):**
  - **Windows:** Register a hidden message window or hook the GPUI
    `HWND` for `WTSRegisterSessionNotification` (`WM_WTSSESSION_CHANGE`
    with `WTS_SESSION_LOCK`) and `WM_POWERBROADCAST` (`PBT_APMSUSPEND`).
  - **macOS:** Observe `NSDistributedNotificationCenter` for
    `com.apple.screenIsLocked` and
    `NSWorkspace.shared.notificationCenter` for
    `NSWorkspaceWillSleepNotification`.
  - **Linux:** Subscribe on the system D-Bus to `org.freedesktop.login1`
    via `zbus` (already in the dependency tree through
    `zbus-secret-service-keyring-store` / `oo7`):
    1. Hold a **`delay` sleep inhibitor**
       (`Manager.Inhibit("sleep", "kyubi", "Lock accounts before sleep", "delay")`)
       while unlocked whenever `lock_on_sleep` is on (or `memfd_secret`
       is active).
    2. On `PrepareForSleep(true)`, execute the lock teardown sequence
       synchronously (bounded by `InhibitDelayMaxUSec`, default 5 s on
       systemd), **close any `memfd_secret` fds**, and then close the
       inhibitor fd so suspend/hibernate proceeds cleanly without racy
       teardown or blocked hibernation.
    3. On `PrepareForSleep(false)`, re-acquire the delay inhibitor once
       unlocked again.
    4. Also watch the session's `Lock` signal and `LockedHint` property
       for `lock_on_screen_lock` (documenting that standalone X11
       lockers such as bare `i3lock` that do not call `logind` will not
       fire it; the idle timer covers those setups).

### 3.5 Verified core module: `kyubi-core::lock` (`LK-1`..`LK-8`)

Pure Verus-verified state machine in `kyubi-core/src/lock.rs` (D15):

- `LockState::{Unlocked, Locking, Locked, Unlocking}`
- `LockStrength::{Cryptographic, ScreenOnly}`
- `UnlockedPermit` (unforgeable capability token returned only when
  `state is Unlocked`; required by `Manager` / UI dispatchers for
  account actions, just as `EgressPermit` and `KeyPoolPermit` gate
  network and decryption paths)
- Verified properties:
  - `LK-1`: `permit()` returns `Some` iff `state is Unlocked`.
  - `LK-2`: `Manual` lock always transitions `Unlocked -> Locking`,
    regardless of idle timeout or `keyring` mode.
  - `LK-3`: `Idle` triggers lock iff `timeout_minutes > 0` and
    `elapsed_secs >= timeout_minutes * 60` (overflow-free arithmetic).
  - `LK-4`: `ScreenLocked` / `SystemSleep` triggers lock iff the
    corresponding setting is enabled (or `memfd_secret_active` forces
    lock on `SystemSleep`).
  - `LK-5`: `Unlock` succeeds iff the shell passes a verified
    `CredentialCheck::Accepted` result and cooldown has elapsed; wrong
    attempts increment the failure counter and never enter `Unlocked`.
  - `LK-6`: Lock strength is `Cryptographic` iff
    `store is Passphrase || hardware_user_presence`.
  - `LK-7`: Transition `Locking -> Locked` only completes once all
    active account IDs have reported teardown done.
  - `LK-8`: All transitions are total and panic-free.

---

## 4. Securing data in memory per platform

Because Rust uses deterministic RAII instead of a tracing garbage
collector, Kyubi can zeroize its own keys reliably. Still, a desktop
Matrix client holds megabytes of plaintext inside third-party crates
(`matrix-sdk` room caches, `vodozemac`, `StoreCipher`, `reqwest`
`HeaderValue`s, `serde_json`, `rusqlite` page caches, GPUI text and GPU
texture buffers) that do not use locked memory. Honest memory hardening
therefore works in **three tiers**, ordered by actual return.

### 4.1 Tier 1: Process-level hardening (highest yield, wire first)

Implemented inside `kyubi-platform::harden_process()` (D35) and called
at the top of `main()` in **both `kyubi` and `kyubi-tor`** in
**release builds** (skipped in debug builds or when `--automation` is
active so debuggers and `kyubi-ctl` continue to work):

| Platform | Mechanisms | What it defends against | Caveats & compatibility checks |
|---|---|---|---|
| **Linux / Android** | `setrlimit(RLIMIT_CORE, 0)` + `prctl(PR_SET_DUMPABLE, 0)` (+ `PR_SET_NO_NEW_PRIVS` on `kyubi-tor`) | Stops core dumps on crash and blocks non-root same-user `ptrace` / `/proc/<pid>/mem` reads | Already planned in [privacy-and-security.md:3053](../privacy-and-security.md#crash-dumps). Verify `kyubi` spawning `kyubi-tor` and OS URL openers (`xdg-open`) is unaffected (`PR_SET_DUMPABLE` resets on `execve` for normal binaries; keep `PR_SET_NO_NEW_PRIVS` off `kyubi` if child helpers ever rely on setuid wrappers) |
| **macOS** | `setrlimit(RLIMIT_CORE, 0)` + **Hardened Runtime** (without `get-task-allow` or `disable-library-validation`) + optional `ptrace(PT_DENY_ATTACH, 0, 0, 0)` in release | Stops core dumps; Hardened Runtime blocks `DYLD_INSERT_LIBRARIES` and `task_for_pid` from other non-root processes at the kernel level | Hardened Runtime is already mandatory for Apple notarization and is cleaner than `PT_DENY_ATTACH` (which exits immediately if launched under a debugger); keep `PT_DENY_ATTACH` release-only |
| **Windows** | `SetErrorMode`, `WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP)` and `WerAddExcludedApplication` (both `kyubi.exe` and `kyubi-tor.exe`); protected process DACL with explicit `OWNER RIGHTS` (`S-1-3-4`) ACE allowing only `PROCESS_QUERY_LIMITED_INFORMATION \| PROCESS_TERMINATE \| SYNCHRONIZE` (plus `SYSTEM` and `Administrators`); safe `SetProcessMitigationPolicy` flags (`ProcessStrictHandleCheckPolicy`, `ProcessExtensionPointDisablePolicy`, `ProcessImageLoadPolicy` blocking remote and low-IL images) | Keeps heap secrets out of WER dumps (Q38); blocks non-elevated same-user `OpenProcess(PROCESS_VM_READ)` and the `WRITE_DAC` bypass; blocks global `AppInit_DLLs` / WinEvent hook DLL injection and remote DLL loads | See Windows DACL, ACG and accessibility notes below |

- **Critical Windows DACL subtlety** (verified from `niluxv/secmem-proc`
  issue #13 / PR #15, Nov 2026, and Microsoft `OwnerRights` docs):
  without an explicit `OWNER RIGHTS` (`S-1-3-4`) ACE, the process owner
  implicitly retains `WRITE_DAC`, letting any same-user process reset
  the DACL to `NULL` and call `ReadProcessMemory`. Including `S-1-3-4`
  revokes implicit `WRITE_DAC`.
- **Do not enable `ProcessDynamicCodePolicy` (ACG) or
  `ProcessSignaturePolicy` (`MicrosoftSignedOnly`):** ACG crashes NVIDIA
  and Intel GPU drivers and Windows Media Foundation components that JIT
  shaders, and `MicrosoftSignedOnly` breaks legitimate third-party GPU
  and IME DLLs.
- **Spike required before default-on:** verify the restricted Windows
  process DACL on Windows 11 with GPUI/Direct3D11, AccessKit UI
  Automation, NVDA, Narrator and IMEs.
- **Implementation note:** Implement the small Win32 / Unix syscalls
  directly in `kyubi-platform` using the workspace's existing `windows`
  and `libc` crates (D35), rather than adding `secmem-proc` as an
  external dependency. That keeps all `unsafe` blocks audited inside
  `kyubi-platform` and avoids anti-debugger heuristics (like
  `KUSER_SHARED_DATA` probes) that cause false positives with benign
  tools.

### 4.2 Tier 2: Locked secret buffers (`kyubi-platform::secret_mem`)

Kyubi's own long-lived secrets (`StateKey`, `StoreKey`s, `Passphrase`
KEK, `Redactor`'s 32-byte BLAKE3 tag key, `LogRootKey` and active `KYL1`
`FileKey`s, SOCKS credentials, temporary recovery keys) total only a few
hundred bytes to a few kilobytes—small enough to fit comfortably inside
unprivileged per-process memory-lock limits (Linux default
`RLIMIT_MEMLOCK` is typically 64 KiB to 8 MiB).

Provide a small `SecretBuf<const N: usize>` (and dynamic `SecretBytes`)
inside `kyubi-platform::secret_mem` (or evaluate `secure-alloc` 0.7.0,
MIT, 2026-11-17—building our own ~250-line module in `kyubi-platform`
matches D35 and avoids an extra unsafe crate):

1. **Page-isolated allocation with guard pages:** Allocate one data page
   bracketed by two `PROT_NONE` / `PAGE_NOACCESS` guard pages via `mmap`
   (Unix) or `VirtualAlloc` (Windows). Keep secrets at rest protected
   `PROT_READ` / `PAGE_READONLY` (or `PROT_NONE` when unused, toggled
   briefly for read) if desired, though `PROT_READ` after init is
   simpler and thread-safe for concurrent `Arc<StoreKey>` reads.
2. **Swap and dump exclusion:**
   - **Linux:** `mlock(ptr, page)`, `madvise(ptr, page, MADV_DONTDUMP)`
     and `madvise(ptr, page, MADV_WIPEONFORK)` (Linux 4.14+; ensures
     forked children such as `kyubi-tor` or `xdg-open` never inherit key
     bytes even momentarily before `execve`). If `mlock` returns
     `ENOMEM` due to a tiny `RLIMIT_MEMLOCK`, log a single D22 warning
     (`storage.mlock_unavailable`) and continue with `MADV_DONTDUMP`,
     `MADV_WIPEONFORK` and `zeroize` rather than refusing to start.
   - **FreeBSD / DragonFly / OpenBSD:** `mlock` + `madvise(MADV_NOCORE)`
     (FreeBSD/DragonFly) / `minherit(MAP_INHERIT_ZERO)`
     (OpenBSD/FreeBSD).
   - **macOS:** `mlock` (note macOS already encrypts swap by default).
   - **Windows:** `VirtualLock` (prevents paging to `pagefile.sys` while
     running; does *not* prevent hibernation `hiberfil.sys`). Optionally
     wrap rarely accessed keys like `StateKey` and the `PassphraseStore`
     KEK with `CryptProtectMemory(..., CRYPTPROTECTMEMORY_SAME_PROCESS)`
     between uses (useful for `StateKey`, which is touched only on
     registry/layout saves; skip for `StoreKey` once handed to
     `matrix-sdk-sqlite`, since `StoreCipher` holds an unwrapped key in
     normal heap memory anyway).
3. **Zeroize on drop:** Always `zeroize` with volatile writes + compiler
   fence before `munlock` / `VirtualUnlock` and `munmap` /
   `VirtualFree`.
4. **Opt-in Linux `memfd_secret(2)` (`privacy.at_rest.secret_memory`):**
   - Checked in `memfd_secret(2)` man page (enabled by default since
     Linux 6.5, unprivileged up to `RLIMIT_MEMLOCK`): removes backing
     pages from the kernel direct map (defending against kernel
     direct-map read gadgets and DMA) and auto-locks against swap.
   - **Critical caveat:** The kernel **forbids system hibernation (S4)**
     while any `memfd_secret` file descriptor is open.
   - **Policy:** Default `privacy.at_rest.secret_memory = "mlock"`.
     Allow `"memfd-secret"` on Linux **only** when either
     `lock_on_sleep = true` (so the `systemd-logind` delay lock closes
     the `memfd_secret` fds on `PrepareForSleep(true)` before
     hibernation runs) or the user explicitly acknowledges that
     hibernation will be blocked while Kyubi is unlocked. Remember also
     never to pass a `memfd_secret` pointer directly to a Linux syscall
     (kernel `get_user_pages` rejects it); copy into a transient
     `Zeroizing` stack buffer only if a syscall ever needed it (none of
     Kyubi's pure-Rust AEAD/KDF calls do).
5. **Input and logging scratch buffer hygiene:** Wrap GPUI
   passphrase/recovery-key submission strings in `Zeroizing<String>`,
   clear the text-input entity immediately on submit/cancel/lock, wipe
   temporary serialization buffers (`serde_json::to_vec` inside
   `registry.rs` and `session.rs` already use `Zeroizing`—keep that
   invariant across all new callers), wrap pre-redaction logging buffers
   (`Collect::record_debug` and `Redactor::redact` in
   `crates/kyubi/src/logs.rs`) in `Zeroizing`, and zeroize `LogRing`
   records on eviction and lock (Section 6.4).

### 4.3 Tier 3: Global allocator hardening (evaluated, not default)

Checked in `microsoft/mimalloc` security docs (`v3.7.2` / `mimalloc`
0.1.52 on crates.io, `MIT`) on **2026-12-10**:

- `MI_SECURE=BASIC` (<5% overhead) adds guard pages around allocator
  metadata and large blocks (>512 KiB) and encodes free lists, but does
  **not** zero freed memory.
- `MI_SECURE=ON` zeroes only the **first 1 KiB** of each freed block
  (not larger message/image buffers) at up to 25%–3x allocation
  overhead.
- C allocations inside `rusqlite` and SQLite also bypass Rust's
  `#[global_allocator]` unless `mimalloc`'s C `override` feature is
  enabled globally across the binary, which carries real compatibility
  risk with GPUI, `wgpu`/GPU drivers, and Windows CRT hooks.
- **Verdict:** Do **not** adopt `mimalloc` `MI_SECURE=ON` as a default.
  Combining `Client::pause()` and full drop on lock (Section 3),
  `SecretBuf` for keys (Section 4.2), and `SQLITE3MC_SECURE_MEMORY=1`
  inside SQLite (Section 5) targets actual secret lifetime with far less
  risk and overhead. If a zero-on-free Rust allocator wrapper is
  revisited later, benchmark it under
  [performance-and-responsiveness.md](performance-and-responsiveness.md)
  first.

---

## 5. Full database encryption: whether and how

### 5.1 Whether: audit of what `matrix-sdk-sqlite` 0.20.0 leaks today

Direct inspection of every SQL migration and store implementation in
locked `matrix-sdk-sqlite` 0.20.0 on **2026-12-10** shows that
value-level encryption (`matrix-sdk-store-encryption::StoreCipher`)
leaves significantly more than "just table names" readable in plaintext
on disk:

| Store file | Plaintext metadata columns & structural leaks verified in `matrix-sdk-sqlite` 0.20.0 | Forensic impact |
|---|---|---|
| `matrix-sdk-event-cache.sqlite3` | `events.timestamp` (`INTEGER`, millisecond `origin_server_ts`, migration `019`), `events.state_key IS NULL` vs non-NULL (migration `020`), `linked_chunks` graph (`type` `'E'`/`'G'`, chunk order), repeated keyed-BLAKE3 `room_id`, `session_id` and `event_type` hashes, plus exact encrypted `content` byte lengths | Reconstructs an **exact millisecond-resolution activity timeline per room**, message-length histograms, state-vs-message split, and Megolm session rollover cadence |
| `matrix-sdk-media.sqlite3` | `media.last_access` (`INTEGER`, migration `001`), `ignore_policy` (`BOOLEAN`), exact encrypted `data` blob sizes | Reveals **exact timestamps when media items were viewed** and correlates known image/video byte sizes |
| `matrix-sdk-state.sqlite3` | `thread_subscriptions.status` (`TEXT`) & `bump_stamp` (`INTEGER`, migrations `011`–`012`), `send_queue_events.priority` & `created_at` (migrations `009`–`010`), `unavailable_global_profiles.created_at` (migration `015`), **unencrypted `kv_blob` values written by `set_custom_value`** (`state_store.rs:2126-2132`), and row counts / hashed-key groupings across `room_info`, `member`, `profile`, `receipt` | Leaks room count, member count per room, active thread subscription statuses, queued send times, and exposes any future custom value if an SDK/app caller forgets manual sealing |
| `matrix-sdk-crypto.sqlite3` | `inbound_group_session.backed_up` (`INTEGER`), `sender_data_type` (`INTEGER`), repeated hashed `room_id` / `sender_key` / `user_id` across `session`, `inbound_group_session`, `device`, `identity`, `tracked_user`; plaintext `lease_locks.holder` & `expiration` | Leaks exact count of tracked contacts, devices per contact, Olm sessions per peer device, and Megolm sessions per room/sender |
| All four stores | `RuntimeConfig::connection_pragmas()` (`lib.rs:380-395`) does **not** set `PRAGMA secure_delete = ON` or `PRAGMA temp_store = MEMORY` | Deleted rows/blobs linger in SQLite freelist pages until overwritten; temp B-trees/subjournals can spill to disk |

**Verdict: Yes, full page-level SQLite encryption is worth pursuing for
Kyubi (R5)**—especially paired with Passphrase mode—because `matrix-sdk`
keeps adding plaintext index columns (such as `events.timestamp` in
0.20.0) for query speed, and full page encryption closes the entire
class of schema, timestamp, row-count, value-length, BLAKE3-grouping and
forgotten-`set_custom_value` leaks in one layer. The condition is that
it must **not** force Kyubi to fork `matrix-sdk-sqlite` (12,195 LOC
across 8 files) or drag OpenSSL into Windows builds.

### 5.2 Comparison of technical approaches

| Option | How it works | Pros | Cons & blockers | Verdict |
|---|---|---|---|---|
| **A. SQLite3MultipleCiphers (`sqlite3mc-src` 207.1.0, ChaCha20-Poly1305)** | Drop-in C amalgamation replacing `sqlite3.c`; encrypts main DB, WAL frames and rollback journals with 256-bit ChaCha20-Poly1305, raw 32-byte keys (`sqlite3_key_v2`), `SQLITE_TEMP_STORE=3`, `SQLITE3MC_SECURE_MEMORY=1` | **Zero OpenSSL** (compiles cleanly via `cc` on Windows MSVC, macOS, Linux); GPLv3-compatible licence (`MIT AND CC0-1.0 AND Unlicense AND (CC0-1.0 OR Apache-2.0)`); PQ-safe 256-bit ChaCha20-Poly1305 matches Kyubi's AEAD stack; skips PBKDF2 with raw keys; no `matrix-sdk-sqlite` rewrite | `libsqlite3-sys` 0.39.1/0.40.0 lacks a `bundled-sqlite3mc` feature today (needs upstream PR or tiny `[patch.crates-io]` D-record); `matrix-sdk-sqlite` lacks a connection key hook today (needs small upstream `on_connect` PR or interim `sqlite3_auto_extension`) | **Recommended** |
| **B. `libsqlite3-sys` `bundled-sqlcipher` (`sqlcipher-src`)** | Official `rusqlite`/`libsqlite3-sys` feature (`SQLITE_HAS_CODEC`) using AES-256-CBC + HMAC-SHA512 | Feature already exists in `libsqlite3-sys` 0.39.1 | Checked in locked `libsqlite3-sys-0.39.1/build.rs:214-262`: **Windows build requires OpenSSL** (`bundled-sqlcipher-vendored-openssl` pulls `openssl-sys` + `openssl-src` 4.1.0 — Apache-2.0/MIT, so license-compatible unlike OpenSSL 1.x, but adds a second C crypto stack with Perl/NASM Windows build cost); `sqlcipher-src` carries `WTFPL` and `blessing` licences (needs `deny.toml` exceptions); still has the exact same `matrix-sdk-sqlite` connection-keying gap as Option A | **Reject** (strictly worse build/licence profile than Option A for Kyubi) |
| **C. Custom Rust encrypting SQLite VFS (`sqlite-vfs` 0.2.0)** | Register a custom `sqlite3_vfs` wrapping OS file I/O in Rust | Zero C amalgamation changes | `sqlite-vfs` 0.2.0 unmaintained since 2022; SQLite's VFS API gives no page number, no page-reserve coordination for AEAD nonces/tags, and WAL frame checksums/temp-file handling are notoriously error-prone (documented in SQLite3MC's own VFS architecture notes). Hand-rolling a database cipher VFS is unacceptable crypto/storage risk | **Reject** |
| **D. Reimplementing the 4 `matrix-sdk` store traits** | Custom `StoreConfig` replacing `matrix-sdk-sqlite` | Full control over storage | `matrix-sdk-sqlite` 0.20.0 is **12,195 LOC** tracking every `matrix-sdk` schema change every 2–3 months | **Reject** |
| **E. Whisker-style packed vault archive + tmpfs while unlocked** | Pack SQLite DBs into one padded `.vault` blob on lock; unpack to tmpfs on Linux while running | Hides even account count, DB sizes and mtimes when locked | Poor fit for Kyubi's multi-account, large-room scale ([performance-and-responsiveness.md](performance-and-responsiveness.md)): rewrites tens/hundreds of MB periodically; power loss between snapshots can lose Olm/Megolm keys; Windows has no unprivileged tmpfs so DBs sit on disk while unlocked anyway | **Reject** as default (only reconsider if a future hidden-profile mode is requested) |

### 5.3 Concrete architecture for Option A (`SQLite3MultipleCiphers`)

#### Key derivation (domain-separated subkeys)

Keep the single 32-byte random `StoreKey` per account in the keyring or
`keys.enc` (no schema change to key storage). Derive separate 32-byte
subkeys via HKDF-SHA256 (`hkdf` 0.13.0, MIT OR Apache-2.0, MSRV 1.85; or
BLAKE3 `derive_key`, already in the dependency tree):

- **Page-encryption key:**
  `blake3::derive_key("kyubi sqlite page v1", store_key.as_bytes())`
  (passed as a raw 32-byte key to SQLite3MC via `raw:hex:` /
  `sqlite3_key_v2`, bypassing SQLite3MC's PBKDF2 completely so opens
  stay instantaneous).
- **SDK value-encryption key:** Keep passing `store_key.as_bytes()` to
  `SqliteStoreConfig::key(Some(..))` for defense-in-depth (and backwards
  compatibility with existing stores). Benchmark the double-encryption
  overhead on desktop during the spike; if measurable overhead is
  negligible (expected: ChaCha20-Poly1305 runs at >1 GB/s per core),
  keep both layers active permanently so a future SDK bump can never
  expose plaintext values even if page keying were somehow skipped.

#### Linking `sqlite3mc` cleanly without touching `tor/`

Because `tor/` is a separate Cargo workspace (D5), replacing SQLite in
the root workspace leaves `arti`'s SQLite untouched. Two paths:

1. **Upstream path (preferred long-term):** Propose a
   `bundled-sqlite3mc` feature in `rusqlite`/`libsqlite3-sys` backed by
   `sqlite3mc-src` (MIT/CC0/Unlicense/Apache-2.0) and a small
   `SqliteStoreConfig::on_connect` hook in `matrix-sdk-sqlite`
   (`connection.rs:Manager::create`, ~30 LOC) that runs immediately
   after `rusqlite::Connection::open(path)` and before
   `connection_pragmas()`.
2. **Bridge / spike path (zero `matrix-sdk-sqlite` fork):**
   - Add a minimal, audited `[patch.crates-io]` for `libsqlite3-sys`
     (backed by an accepted D-record per `AGENTS.md`) compiling
     `sqlite3mc-src`'s amalgamation with: `-DSQLITE_TEMP_STORE=3` (force
     all temp DBs and subjournals to RAM), `-DSQLITE3MC_SECURE_MEMORY=1`
     (zeroize SQLite3MC internal buffers on free),
     `-DCODEC_TYPE_DEFAULT=CODEC_TYPE_CHACHA20`, and
     `-DSQLITE_DEFAULT_SECURE_DELETE=1` (zero deleted B-tree content and
     freelist pages automatically!).
   - Register one global `sqlite3_auto_extension` callback at startup
     (verified against SQLite's `sqlite3_auto_extension` contract and
     used in production by `teispace/teisync#217`):
     1. Inside `xEntryPoint(db, pzErrMsg, _)`, call
        `sqlite3_db_filename(db, "main")`.
     2. Canonicalize and classify the path via a verified
        `kyubi-core::storage::classify_sqlite_path` predicate:
        - Inside `<data>/accounts/<acct-id>/sdk/` or
          `<cache>/accounts/<acct-id>/` -> look up `<acct-id>`'s
          page-encryption subkey in a locked in-process
          `PageKeyRegistry`
          (`RwLock<HashMap<AcctId, SecretBuf<[u8; 32]>>>`, cleared on
          lock).
        - **Fail closed:** if the path belongs to an account directory
          and no key is registered, return `SQLITE_AUTH` so SQLite
          refuses to open or create an unencrypted database!
        - If a key is found, call `sqlite3_key_v2(db, "main", raw_key)`
          (with ChaCha20-Poly1305 raw key) before returning `SQLITE_OK`.
        - Non-account paths (e.g., `:memory:` test DBs) pass through
          untouched unless strict mode is active.

#### Safe migration of existing databases

For installations upgraded from value-only SQLite databases:

1. Before `build_client` opens an account's
   `<data>/accounts/<acct-id>/sdk/` store, inspect the first 16 bytes of
   `matrix-sdk-state.sqlite3` and `matrix-sdk-crypto.sqlite3`.
2. If the header equals `b"SQLite format 3\0"` (plaintext SQLite
   header):
   - Open the file unencrypted via SQLite3MC, run a checkpoint, export
     into a sibling `.enc.tmp` database keyed with the account's
     page-encryption subkey (`ATTACH DATABASE ... KEY 'raw:hex:...'` +
     `SELECT sqlite3mc_export('encrypted')` or `VACUUM INTO` /
     `PRAGMA rekey`), verify `PRAGMA integrity_check` returns `ok`,
     atomically replace the original file, and zero-shred the old file
     and any stale `-wal`/`-shm`.
3. For disposable caches under `<cache>/accounts/<acct-id>/`
   (`matrix-sdk-event-cache.sqlite3`, `matrix-sdk-media.sqlite3`), if a
   plaintext SQLite header is detected, simply zero-shred and remove
   them so `matrix-sdk` recreates them encrypted on open.

#### What full page encryption still leaves visible

Even with SQLite3MC ChaCha20-Poly1305 + `SQLITE_TEMP_STORE=3` +
`SQLITE_DEFAULT_SECURE_DELETE=1`, an offline disk copy still reveals:

- The number of `acct-<uuid>` directories.
- Approximate database file sizes (state, crypto, event-cache, media)
  and file modification timestamps.
- The `-shm` WAL index while a database is open (page/frame index
  numbers only, no content; removed cleanly by `Client::pause()` on lock
  or clean exit).

#### Immediate quick win (independent of SQLite3MC)

Even before full page encryption ships, upstream a tiny PR to
`matrix-sdk-sqlite` adding `SqliteStoreConfig::secure_delete(bool)` and
`temp_store_memory(bool)`
(`PRAGMA secure_delete = ON; PRAGMA temp_store = MEMORY;`) so deleted
rows and temporary query sorts stop leaving plaintext residue on disk.

---

## 6. Encrypted opt-in log files and hardened in-memory logs (D74)

[D74](../architecture.md#decision-records) (**decided** 2026-12-10)
requires that when `privacy.logs.to_file` is enabled, on-disk log files
are encrypted at rest, `kyubi logs` authenticates through whatever gate
the active key storage requires, `kyubi-ctl` stays unencrypted unless
testing log encryption itself, and in-memory logs share Kyubi's memory
hardening. The concrete file format, CLI flow and memory hygiene below
are **proposed**.

### 6.1 On-disk log format: `KYL1` framed AEAD stream

`privacy.logs.to_file` stays `false` by default (nothing reaches disk).
When enabled, Kyubi writes redacted JSON Lines inside framed
`XChaCha20-Poly1305` streams under `<cache>/logs/` (`app.log.enc` and
`<acct-id>.log.enc`, keeping D23 identifier-free file names). Framing
lets logs flush incrementally and survive a mid-run crash without losing
earlier records:

```text
File header (40 bytes):
Offset  Size  Field
0       4     Magic: b"KYL1"
4       1     Format version: 1
5       1     Mode: 1 = symmetric StateKey-derived FileKey
                    (2 reserved for optional future hybrid PQ sealed header)
6       2     Reserved: 0x0000
8       16    Random stream_id (unique per file; stops cross-file splicing)
24      16    Random file_salt (unique per file; derives distinct FileKey)

Key derivation (Mode 1, pure 256-bit symmetric — post-quantum safe, zero new crates):
  LogRootKey = blake3::derive_key("kyubi log root v1", state_key)
  FileKey    = blake3::keyed_hash(&LogRootKey, header[0..40])

Repeated frames until EOF (each flushed atomically):
Offset  Size       Field
0       1          frame_kind: 0x01 = Data, 0x02 = Final (clean close/lock/rotation)
1       4          frame_len: u32 LE (ciphertext + 16-byte tag; 16..=1_048_576)
5       8          frame_seq: u64 LE (strictly 0, 1, 2, ...; stops drop/reorder)
13      24         Random 24-byte XChaCha20-Poly1305 XNonce
37      frame_len  XChaCha20-Poly1305 ciphertext + Poly1305 tag
                   AAD = header[0..40] || frame_kind || frame_seq || frame_len
                   Plaintext = one or more UTF-8 redacted JSON Lines records
```

Key properties of `KYL1`:

1. **Zero new crypto dependencies and full PQ symmetry:** Uses only
   already-locked `chacha20poly1305`, `blake3` and `getrandom`, keeping
   256-bit symmetric keys across the entire at-rest stack (unlike a bare
   X25519 public-key log header, which would weaken the post-quantum
   posture).
2. **Crash resilience without silent tampering:** Every flushed frame
   authenticates independently. If Kyubi crashes mid-write, frames
   `0..k-1` decrypt cleanly and `kyubi logs` reports an incomplete
   trailing frame at EOF (or missing `Final` marker) on stderr rather
   than losing earlier diagnostics. Any interior authentication failure,
   skipped or reordered `frame_seq`, `frame_len` outside bounds,
   cross-file spliced frame, or data after a `Final` frame fails closed.
3. **Fail-closed before unlock and while locked:** Under passphrase or
   biometric-gated key storage, `StateKey` is absent before unlock and
   after cryptographic lock. During those windows Kyubi **never** writes
   plain-text fallback logs: pre-unlock records buffer in `LogRing` and
   flush into the encrypted `KYL1` file once unlocked; on lock, active
   log files write a `Final` frame, close, and zeroize their `FileKey`s.
   (If pre-unlock disk crash logging is ever required later, `mode = 2`
   can add a hybrid PQ `ML-KEM-768 + X25519` sealed ephemeral `FileKey`
   header whose private key lives with `StateKey`.)
4. **One key hierarchy across removed accounts:** Deriving `FileKey`
   from `StateKey` (rather than per-account `StoreKey`) lets
   `kyubi logs <file>` open any rotated or post-account-removal log file
   with a single authentication prompt while still isolating every file
   with its own `stream_id` and `FileKey`.
5. **Panic hook crash reports:** Keep the local panic hook
   ([privacy-and-security.md](../privacy-and-security.md#crash-dumps))
   scoped to redacted panic message and symbolized backtrace exported
   from the log view rather than writing unencrypted diagnostic dumps on
   exit.

### 6.2 Authenticated `kyubi logs` CLI

`kyubi logs <file> [--show FIELD...]` loads `<config>` (and checks for
`<data>/keys.enc`) and opens the **same `SecretStore` path** as `kyubi`
to retrieve `StateKey`:

- **Passphrase mode (`keys.enc`):** Prompts on the controlling TTY with
  echo disabled (plus optional `--keyfile <path>` and
  `--passphrase-fd <n>` for scripted use; never a `--passphrase <value>`
  argument that appears in process listings). Runs Argon2id, opens
  `keys.enc`, derives `LogRootKey`, and immediately zeroizes the
  passphrase, KEK and `StateKey`.
- **Windows TPM / Windows Hello (`windows_tpm_wrap` with high-protection
  UI):** Calls `NCryptDecrypt` on `<data>/keys.tpm.enc`, triggering the
  Windows Hello fingerprint/PIN or TPM prompt automatically.
- **macOS Data Protection Keychain (`RequireUserPresence`):** Calls
  `protected::Store::get(StateKey)`, triggering Touch ID, Apple Watch or
  device passcode via `SecAccessControl`.
- **Linux `oo7` / dedicated Secret Service collection:** Unlocks the
  collection through the Secret Service prompt if locked, or reads the
  app-private secret inside Flatpak.
- **Plain OS keyring:** Reads `StateKey` from the active keyring backend
  (no extra prompt beyond the logged-in OS session).

Once decrypted, `kyubi logs` still enforces D22's outline-first rule:
only timestamps, levels, targets, event names and field names/JSON types
print by default; `--show FIELD` prints stored redacted values only when
explicitly requested with the user's permission.

### 6.3 `kyubi-ctl` testing boundary

`kyubi-ctl` is strictly a development-only testing internal (compiled
out of release builds via `compile_error!`, gated on `--automation` and
an isolated harness root with synthetic fixture accounts per D25/D26):

- `kyubi-ctl logs` continues reading the in-memory `LogRing` over the
  local owner-only automation socket (authenticated by the discovery
  token) without encrypting or re-authenticating every log call.
- Dedicated unit and e2e tests for log encryption (`KYL1` round-trip,
  crash-truncated tail, interior tamper/reorder rejection, pre-unlock
  buffering, lock-time close, and `kyubi logs` authentication prompts)
  exercise the real encrypted path using synthetic fixture keys and
  passphrases, never real user key storage.

### 6.4 Hardening in-memory logs (`LogRing` and `Redactor`)

In-memory logs receive the same three-tier hardening posture as the rest
of Kyubi (Section 4):

1. **Tier 1 (process hardening):** `kyubi-platform::harden_process()`
   automatically covers `LogRing`, `Redactor` and `kyubi-tor` stderr
   wrappers against core dumps, WER heap dumps and casual same-user
   `ptrace` / `ReadProcessMemory`.
2. **Locked `Redactor` tag key:** Today `Redactor.key`
   (`crates/kyubi/src/logs.rs:38`) is an ordinary `[u8; 32]` that is
   never zeroized. If an attacker obtains both `Redactor.key` and any
   `<kind::tag>` output, they can dictionary-test guessed MXIDs or room
   IDs offline. Move `Redactor.key` into `Arc<SecretBuf<[u8; 32]>>`
   (page-locked, `MADV_DONTDUMP`, `MADV_WIPEONFORK`, zeroized on drop)
   and rotate it on every cryptographic lock/unlock cycle.
3. **Zeroized pre-redaction scratch buffers:** In
   `crates/kyubi/src/logs.rs`, `Collect::record_debug` (`:109`) formats
   unredacted debug output into a plain `String`, and `Redactor::redact`
   (`:74`) copies the unredacted input into a plain `Vec<u8>`. Wrap both
   in `Zeroizing<String>` / `Zeroizing<Vec<u8>>` so unredacted tracing
   values are wiped as soon as `apply` finishes.
4. **Zeroize-on-evict and clear-on-lock for `LogRing`:** Implement
   zeroization on `Record` string fields (when records roll off the
   4,096-entry cap or drop) and clear-and-zeroize the entire `LogRing`
   during cryptographic lock (Section 3.3).
5. **Honest `RLIMIT_MEMLOCK` boundary:** Reserve `mlock`/`memfd_secret`
   for fixed small keys (`Redactor.key`, `LogRootKey`, `FileKey`s)
   rather than locking 4,096 variable-length heap records (which can
   exceed Linux's default 64 KiB unprivileged `RLIMIT_MEMLOCK`).

### 6.5 Verified core checks (`kyubi-core::storage` / `kyubi-core::logs`)

Keep `KYL1` framing decisions in `kyubi-core` (D15):

- `ST-22`: Validate `KYL1` header (`magic`, `version`, `mode`) and per-
  frame invariants (`TAG_LEN <= frame_len <= MAX_LOG_FRAME_LEN`,
  strictly monotonic `frame_seq == expected_seq`, `Final` terminates the
  stream and rejects subsequent frames, EOF mid-frame classifies as
  `TruncatedTail` rather than valid data).
- `ST-23`: Fail-closed log-file write gate: writing to `<cache>/logs/`
  is permitted iff `to_file && log_key_present` (never falls back to
  plain text before unlock or while locked).

---

## 7. Provisional settings, actions, logs and verification plan

### 7.1 Provisional settings (application scope)

| Key | Values | Merge | Default | Notes |
|---|---|---|---|---|
| `privacy.at_rest.key_storage` | `keyring`, `passphrase` | `replace` | `keyring` | Existing key ([configuration.md](../configuration.md)); `keyring` falls back to `passphrase` if no keyring opens |
| `privacy.at_rest.passphrase_kdf` | `standard` (64 MiB/t=3), `strong` (256 MiB/t=4) | `tighten-only` | `standard` | Applies on creation and passphrase change |
| `privacy.at_rest.auto_lock_minutes` | integer `0..=1440` | `tighten-only` (smaller non-zero safer; `0` = off is least safe) | `0` (`keyring`), `15` (`passphrase`) | Auto-lock inactivity threshold |
| `privacy.at_rest.lock_on_screen_lock` | `bool` | `tighten-only` (`true` safer) | `false` (`keyring`), `true` (`passphrase`) | Lock on OS session lock |
| `privacy.at_rest.lock_on_sleep` | `bool` | `tighten-only` (`true` safer) | `false` (`keyring`), `true` (`passphrase`) | Lock on OS suspend/hibernate |
| `privacy.at_rest.require_os_biometrics` | `bool` | `tighten-only` (`true` safer) | `false` | macOS Data Protection Keychain `RequireUserPresence` / Windows TPM UI policy |
| `privacy.at_rest.secret_memory` | `mlock`, `memfd-secret` | `replace` | `mlock` | Linux only for `memfd-secret`; forces `lock_on_sleep` check |
| `privacy.at_rest.full_db_encryption` | `bool` | `tighten-only` (`true` safer) | `true` (once Phase 4 lands) | Controls SQLite3MC page-level encryption |

### 7.2 Named GPUI actions and accessibility (D25)

Every user-facing operation ships as a named action with key binding,
command-palette entry, `kyubi-ctl do` support, AccessKit role/label, and
zero-identifier `Snapshot`:

- `app::Lock` — lock immediately (`LockTrigger::Manual`).
- `app::Unlock` — submit unlock credential from `LockScreen` (never logs
  or snapshots the passphrase; `kyubi-ctl do` accepts synthetic harness
  credentials only in dev builds under D26).
- `security::ChangePassphrase` — rotate `keys.enc` passphrase.
- `security::MigrateKeyStorage` — guided `keyring <-> passphrase`
  migration dialog.
- `security::ResetLocalData` — destructive recovery when passphrase is
  forgotten (typed confirmation required).

### 7.3 Pinned D22 log events (names and field types only, zero secrets)

- `storage.passphrase_opened` (`kdf_m_kib: u64`, `kdf_t: u64`,
  `keyfiles: bool`)
- `storage.passphrase_failed` (`failures: u64`, `cooldown_secs: u64`)
- `storage.key_storage_migrated` (`from: str`, `to: str`,
  `accounts: u64`)
- `storage.mlock_unavailable` (`errno: i64`)
- `storage.process_hardened` (`core_disabled: bool`,
  `dumpable_off: bool`, `dacl_hardened: bool`, `mitigations_ok: bool`)
- `storage.db_page_migrated` (`store: str`, `ok: bool`)
- `logs.file_opened` (`stream_mode: u64`)
- `logs.file_closed` (`frames: u64`)
- `app.locked` (`reason: str`, `strength: str`)
- `app.unlocked` (`accounts: u64`)

### 7.4 Phased implementation order

| Phase | Deliverables | Dependencies & spikes |
|---|---|---|
| **Phase 0 (Wire existing M2/M6 gaps)** | Wire startup `0700` + owner check (Q159) and Windows DACL check (ST-1) on `<config>`, `<data>`, `<cache>`; wire `kyubi-platform::harden_process` (`RLIMIT_CORE`, `PR_SET_DUMPABLE`, WER flags + `WerAddExcludedApplication`); wire `Client::pause().await` in `actor.rs` shutdown; wire `session/windows.enc`; wrap `Collect::record_debug` / `Redactor::redact` scratch buffers and `LogRing` eviction in `Zeroizing` | Low risk; mostly closes existing items in `TODO.md` |
| **Phase 1 (First-class Passphrase mode & encrypted opt-in logs)** | `KYK1` `keys.enc` reader/writer + `PassphraseStore` + `kyubi-core::storage` `ST-18`..`ST-23` proofs; onboarding choice; `LockScreen` startup unlock gate; `ChangePassphrase` & `MigrateKeyStorage`; optional keyfiles; `KYL1` encrypted `privacy.logs.to_file` sink and authenticated `kyubi logs <file>` CLI (D74) | Uses already-pinned `argon2` 0.6.0, `blake3` and `chacha20poly1305` 0.11.0 |
| **Phase 2 (Auto-lock)** | `kyubi-core::lock` (`LK-1`..`LK-8`); `app::Lock` action; inactivity timer; Windows/macOS/Linux (`systemd-logind` delay lock) sleep & screen-lock monitors; full actor/cache/UI/`LogRing` teardown, `KYL1` `Final` flush and `Redactor` key rotation on lock | Depends on Phase 1 for cryptographic unlock |
| **Phase 3 (Keyring upgrades & memory hardening)** | macOS Data Protection Keychain (`protected` + signed `.app` migration); Linux `oo7` 0.7.3 + Flatpak manifest; Windows `OWNER RIGHTS` process DACL + safe `SetProcessMitigationPolicy` + optional CNG TPM wrap (including `kyubi logs` OS auth prompts); `kyubi-platform::secret_mem` (`SecretBuf` for keys and `Redactor.key`, `mlock`, `MADV_DONTDUMP`, `MADV_WIPEONFORK`, opt-in `memfd_secret`) | Spikes: (a) Windows process DACL with `S-1-3-4` vs GPUI/Direct3D11 + NVDA/Narrator UI Automation; (b) `oo7` attribute parity with existing `zbus-secret-service-keyring-store` entries and BSD build check; (c) Windows CNG TPM `NCrypt` + `NCRYPT_UI_FORCE_HIGH_PROTECTION_FLAG` UX |
| **Phase 4 (Full SQLite database encryption)** | Spike `sqlite3mc-src` 207.1.0 + `sqlite3_auto_extension` + `sqlite3_key_v2` (ChaCha20-Poly1305, `SQLITE_TEMP_STORE=3`, `SQLITE_DEFAULT_SECURE_DELETE=1`) against `kyubi-matrix` T1a/e2e tests; benchmark double-encryption vs page-only; upstream `on_connect` to `matrix-sdk-sqlite` and `bundled-sqlite3mc` to `libsqlite3-sys`; ship automatic migration for existing stores | Spike before D-record for `[patch.crates-io]` on `libsqlite3-sys` (if upstreaming has not landed yet); confirm `deny.toml` licences and Windows MSVC + Linux CI compilation |

## Candidate questions to settle before promoting

These are not yet assigned `Q`-numbers in
[open-questions.md](../open-questions.md):

1. **Drafts on cryptographic lock:** Should unsent composer drafts be
   discarded on lock (simplest, zero leftover plaintext) or sealed into
   `<data>/session/drafts.enc` under `StateKey` right before `StateKey`
   is zeroed?
2. **Optional keyfiles and FIDO2 `hmac-secret`:** Should Phase 1 ship
   optional VeraCrypt-style keyfiles alongside the passphrase right
   away, or defer keyfiles and FIDO2 `hmac-secret` to a `KYK2`
   multi-slot follow-up?
3. **Auto-lock default in passphrase mode:** Is 15 minutes idle +
   lock-on-sleep + lock-on-screen-lock the right default when the user
   explicitly chooses passphrase mode, or should idle timeout stay off
   until opted in?
4. **Windows DACL + `SYSTEM`/`Administrators`:** Whisker excludes even
   `SYSTEM` and `Administrators` from its Windows data-directory DACL
   (`D:P(A;OICI;FA;;;<user SID>)`, stopping Windows Search indexing,
   though Administrators can still take ownership), whereas Kyubi's
   `ST-1` currently allows `CurrentUser`, `System` and `Administrators`.
   Should Kyubi tighten `ST-1` on `<data>`/`<cache>` to exclude `SYSTEM`
   (or keep `ST-1` as-is so backups/antivirus do not break)?
5. **`[patch.crates-io]` tolerance for Phase 4:** If upstream
   `libsqlite3-sys` / `matrix-sdk-sqlite` take months to accept
   `bundled-sqlite3mc` and `on_connect`, is a narrow, audited
   `[patch.crates-io]` on `libsqlite3-sys` (plus
   `sqlite3_auto_extension`) acceptable under a new D-record, or should
   Phase 4 wait on upstream?
6. **Defense-in-depth vs single SQLite cipher:** Once SQLite3MC page
   encryption is active, should Kyubi keep `matrix-sdk-sqlite`'s
   `StoreCipher` enabled alongside it (recommended if overhead stays
   small) or disable `StoreCipher` to save ~10–15% DB size?
7. **Pre-unlock log records (`KYL1` mode 1 vs future mode 2):** Is
   keeping pre-unlock startup events in `LogRing` until unlocked (pure
   symmetric `KYL1` mode 1, zero new crypto crates, full PQ symmetry)
   sufficient, or do we eventually want a `KYL1` mode 2 hybrid PQ
   (`ML-KEM-768 + X25519`) sealed-box header so crashes occurring before
   unlock can also write encrypted frames to disk?

## Sources checked (2026-12-10)

- **Locked workspace sources:** `matrix-sdk` 0.20.0
  (`src/client/mod.rs:4348-4380`), `matrix-sdk-sqlite` 0.20.0
  (`Cargo.toml`, `src/lib.rs`, `src/connection.rs`,
  `src/state_store.rs:2126-2132`, `src/event_cache_store.rs:881-937`,
  all SQL migrations under `migrations/`), `matrix-sdk-store-encryption`
  0.20.0 (`src/lib.rs`), `rusqlite` 0.41.1 (`Cargo.toml`),
  `libsqlite3-sys` 0.39.1 (`Cargo.toml`, `build.rs:100-355`), `argon2`
  0.6.0 (`src/params.rs:48-68`), `apple-native-keyring-store` 1.0.3
  (`src/keychain.rs`, `src/protected.rs`),
  `windows-native-keyring-store` 1.1.0 (`src/cred.rs`),
  `zbus-secret-service-keyring-store` 1.0.1 (`src/cred.rs`).
- **Apple documentation:** TN3137
  (*On Mac keychain APIs and implementations*,
  `developer.apple.com/documentation/technotes/tn3137-on-mac-keychains`),
  `kSecUseDataProtectionKeychain`,
  *Restricting keychain item accessibility*.
- **Microsoft documentation & testing:** *How Windows uses the TPM*
  (Platform Crypto Provider), *CNG Key Storage Providers*,
  `NCryptCreatePersistedKey` (`NCRYPT_REQUIRE_VBS_FLAG`),
  `NCRYPT_UI_POLICY` (`NCRYPT_UI_FORCE_HIGH_PROTECTION_FLAG`),
  *Process Security and Access Rights*, `SetSecurityInfo`, `OwnerRights`
  (`S-1-3-4`), `SetProcessMitigationPolicy`, Microsoft Q&A WinUI 3
  `KeyCredentialManager` Windows 11 build 26200 test (2026-05-12–14),
  Clément Notin (*When Windows Hello fails at securely authenticating
  users and protecting credentials*).
- **Linux & memory hardening:** `memfd_secret(2)` & `mlock(2)` man
  pages, `org.freedesktop.login1` & systemd *Inhibitor Locks*, `oo7`
  0.7.3 docs (`linux-credentials.github.io/oo7/oo7/`),
  `niluxv/secmem-proc` issue #13 & PR #15 (2026-10-27 to 2026-11-07),
  `microsoft/mimalloc` security documentation (`MI_SECURE`),
  `secure-alloc` 0.7.0 docs.
- **SQLite encryption:** `SQLite3MultipleCiphers` architecture, VFS,
  patches, PRAGMA and C API docs
  (`utelle.github.io/SQLite3MultipleCiphers`), SQLite
  `sqlite3_auto_extension` C API docs, `teispace/teisync` issue #217,
  `crates.io` API metadata checked 2026-12-10 (`oo7` 0.7.3,
  `sqlite3mc-src` 207.1.0+sqlite3mc-2.7.1-sqlite-3.54.1, `sqlcipher-src`
  421.0.0, `openssl-src` 400.1.0+4.1.0, `libsqlite3-sys` 0.40.0,
  `rusqlite` 0.43.0, `secmem-proc` 0.3.9, `secure-alloc` 0.7.0,
  `mimalloc` 0.1.52, `ashpd` 0.14.3, `ctap-hid-fido2` 3.6.1, `hkdf`
  0.13.0).
