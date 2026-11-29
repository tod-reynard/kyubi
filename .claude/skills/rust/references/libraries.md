# Libraries: one default per domain

Versions, dates, licences and MSRVs below are from the crates.io API
(`https://crates.io/api/v1/crates/<name>`) on 2026-11-28; advisories are
from a RustSec advisory-db checkout of the same day
(<https://rustsec.org/advisories/>). They are a starting point, never a
pin: before adding a crate, re-query the API and follow
[dependencies.md](dependencies.md). A project's own dependency record
and lockfile win where they differ. Judgements of maintenance that rest
only on release dates are marked *inferred*.

## Contents

- [Three rules that override habit](#three-rules-that-override-habit)
- [Advisory floors](#advisory-floors)
- [Defaults by domain](#defaults-by-domain)
- [Crates to avoid](#crates-to-avoid)
- [MSRV and licences](#msrv-and-licences)

## Three rules that override habit

1. **"Avoid" means no direct dependency.** A large framework can pull in
   crates this file says to avoid, and the project cannot remove them.
   Example (2026-11): gpui-pre 0.3.14 brings chrono, rand 0.9, getrandom
   0.3, parking_lot 0.12, anyhow, log, async-channel and syn 2;
   gpui-component 0.11 brings instant, paste and once_cell. The
   project's own crates do not add them. If cargo-deny's advisory scope
   reports their advisories, `deny.toml` ignores each with a reason and
   an expiry ([dependencies.md](dependencies.md#denytoml)); duplicate
   versions get skip entries.
2. **Match the major versions the largest dependency resolves.** It
   keeps the graph deduplicated. Example: matrix-sdk 0.20 uses thiserror
   ^2.0.21, tokio ^1.54.1, tokio-util ^0.7.20, reqwest ^0.13.5, url
   ^2.5.9, rand ^0.10.4, sha2 ^0.11.1, zeroize ^1.9.2, base64 ^0.23.1
   (through matrix-sdk-sqlite and ruma), itertools ^0.15.0, indexmap
   ^2.14.2, tempfile ^3.27.0, backon ^1.6.0, time ^0.3.55
   (matrix-sdk-crypto), jiff ^1.0.2 (matrix-sdk-ui),
   unicode-segmentation ^1.13.3, rmp-serde ^1.3.1, bitflags ^2.13.2,
   pin-project-lite ^0.2.18
   (<https://crates.io/api/v1/crates/matrix-sdk/0.20.0/dependencies>).
3. **std first.** Before any small utility crate, check
   [modern-rust.md](modern-rust.md#crates-std-replaced): `LazyLock`,
   `cfg_select!`, `assert_matches!`, `DropGuard`, `IsTerminal`,
   `File::lock` and `available_parallelism` each replaced one.
   cargo-deny's `[bans.std-replacements]` (since 0.20.0) is the machine
   check ([dependencies.md](dependencies.md#denytoml)).

## Advisory floors

Write these minimums in `[workspace.dependencies]`, and let
`cargo deny check advisories` enforce them on the lockfile:

| Crate | Minimum | Advisory |
|---|---|---|
| anyhow | 1.0.103 | RUSTSEC-2026-0190, unsound `downcast_mut` after `.context()` |
| tokio | 1.54.1 | RUSTSEC-2026-0384, use-after-free in `Interval`; 1.54.0 was yanked |
| url | 2.5.9 | RUSTSEC-2026-0592, stack overflow in `Url::origin` |
| rustls | 0.23.46 | RUSTSEC-2026-0285 and 0346 to 0349, including a downgrade to classical key exchange |
| rustls-webpki | 0.103.16 | RUSTSEC-2026-0382 |
| bytes | 1.11.1 | RUSTSEC-2026-0007 |
| zstd | 0.14.3, or ^0.13.4 | RUSTSEC-2026-0391 to 0393 |
| memmap2 | 0.9.11 | RUSTSEC-2026-0186 |
| time | 0.3.47 | RUSTSEC-2026-0009 |
| tracing-subscriber | 0.3.20 | RUSTSEC-2025-0055, ANSI injection; 0.3.21 was yanked |
| rand | 0.10.1 | RUSTSEC-2026-0097 (with the deprecated `log` feature) |
| aws-lc-sys | keep current | five advisories in March 2026 (RUSTSEC-2026-0044 to 0048) |

tokio also deprecated the safe `AsyncFd::new` constructors
(RUSTSEC-2026-0386, Unix only) in favour of `unsafe AsyncFd::register`.

## Defaults by domain

| Domain | Default | Situational | Notes |
|---|---|---|---|
| Errors, libraries | `thiserror` 2.0.21 (2026-09-23, MSRV 1.77) | hand-written `core::error::Error` impls | A pure or verified core stays dependency-free; the shell maps each core value into its own error type ([errors-and-api.md](errors-and-api.md#errors-from-a-pure-or-verified-core)) |
| Errors, binaries | `anyhow` 1.0.105 (2026-11-23) | | Only in binaries' startup code, tests and examples, and where a framework API returns `anyhow::Result` |
| Diagnostics rendering | `miette` 7.6.0, in a CLI that reports config or source diagnostics | | Never as an error type in library signatures |
| Serialization | `serde` 1.0.229, `serde_json` 1.0.154; `serde_with` 3.25.0 (MSRV 1.88) for adapters | `rmp-serde` 1.3.1 for binary caches; `postcard` 1.2.0 for a compact stable format (2.0 is only a release candidate) | A Verus core has no serde |
| Config formats | `toml_edit` 0.25.21 for lossless edits; `toml` 1.2.3 for reading; YAML `serde-saphyr` 2.2.0; `jsonc-parser` for JSONC | | serde-saphyr 3.0.0-rc.1 stops coercing quoted scalars into numbers and booleans: stay on 2.x until a project decides otherwise |
| CLI | `clap` 4.6.10, derive API | `lexopt` 0.3.2 for a handful of flags | |
| Logging | `tracing` 0.1.44; `tracing-subscriber` 0.3.23 in the binary only | `tracing-appender` 0.2.5 for file logs | [logging.md](logging.md) |
| Async | `tokio` 1.54.1 (MSRV 1.85 since 1.54); `tokio-util` 0.7.20 (`CancellationToken`, `TaskTracker`) | `futures-util` 0.3.34 for `StreamExt`, `join_all`, `FuturesUnordered`; depend on it, not the `futures` facade. `tokio-stream` 0.1.19 | One runtime ([async.md](async.md)) |
| Channels | `tokio::sync::{mpsc, oneshot, watch, broadcast}` | `async-channel` 2.5.0 for MPMC on a non-tokio executor (GPUI already has it); `std::sync::mpsc` for plain threads | tokio's sync primitives are runtime-agnostic except `*_timeout` methods (tokio 1.54.1 `sync/mod.rs`) |
| Locks | `std::sync::Mutex`, `RwLock` when the guard never crosses `.await` | `tokio::sync::Mutex` only when it must; `parking_lot` 0.13.0 (MSRV 1.95) only for measured contention | If the graph already pulls parking_lot 0.12 (GPUI does), a direct 0.13 duplicates it |
| Pin projection | `pin-project-lite` 0.2.18 | `pin-project` 1.2.0 for what lite lacks | `std::pin::pin!` for stack pinning |
| HTTP | `reqwest` 0.13.5, `default-features = false`, built in one module if the project has a network boundary | `hyper` 1.13.0, `hyper-util` 0.1.21 only for a custom connector; `http` 1.5.0 for types | Typical features: `rustls`, `socks`, `http2`, `gzip`, `stream`. Never `system-proxy`, `native-tls` (a second TLS stack) or `cookies` by accident. In 0.13.5 `default-tls` is just `rustls`, and arrives only through default features |
| TLS | `rustls` 0.23.46 with aws-lc-rs 1.19.0 | ring 0.17.14 through `rustls-no-provider` if the Windows build hurts | One provider per graph. A provider different from a library's default changes the TLS ClientHello, which matters to a project that must look like that library's other users |
| Time | `jiff` 1.0.3 (2026-11-24, MSRV 1.85) | `time` 0.3.55 only in interop with a dependency that uses it (matrix-sdk-crypto, ruma) | jiff 1.0 shipped 2026-11-15. Use `jiff::fmt::friendly` for human durations |
| Random | `rand` 0.10.4; `rand::rngs::SysRng` for key material | `getrandom` 0.4.3 only for raw OS bytes | API renames in [dependencies.md](dependencies.md#api-churn) |
| UUID | `uuid` 1.29.3 (MSRV 1.89), features `v4` (for IDs that must be unlinkable) and `v7` (sortable cache keys) | | |
| Regex | `regex` 1.13.2 | `regex-automata` for advanced APIs | `fancy-regex` only for backreferences |
| Text | `unicode-segmentation` 1.13.3, `unicode-width` 0.2.3 | ICU4X `icu_segmenter`/`icu_normalizer` 2.4.0 (Unicode-3.0 licence; GPUI already uses icu_segmenter) | |
| HTML parsing | `ruma-html` 0.10 (`ruma_html::Html::parse`) in a Matrix project, already in the graph through matrix-sdk-ui 0.20's ruma `html` feature (html5ever 0.39) | `html5ever` directly elsewhere | `Html::parse` is infallible and logs parse errors with `tracing::debug!` (docs.rs), which a `warn` filter for `ruma*` hides. Whether `Html::sanitize` is the right policy is the project's decision |
| Markdown | `pulldown-cmark` 0.13 (matrix-sdk's `markdown` feature uses it through ruma-events) | comrak, markdown-rs | |
| Parsing | `winnow` 1.0.5 (1.0 on 2026-03-17) | `logos` 0.16.1 for lexers; `chumsky` 0.14.2 for error recovery | |
| Collections | std `BTreeMap`/`HashMap`, `indexmap` 2.14.2, `smallvec` 1.16.6, `arrayvec` 0.7.9 | `hashbrown` 0.17.2 only for `HashTable` | |
| Hashing | std `RandomState` for anything keyed by remote data | `foldhash` 0.2.0 or `rustc-hash` 2.1.3 for hot, trusted, internal maps | |
| Shared state | `arc-swap` 1.9.5 for read-mostly snapshots; `rayon` 1.12.0 for CPU batches off the UI thread | `dashmap` 6.2.1 or `papaya` 0.2.5 only after profiling | |
| Bytes | `bytes` 1.12.2 | | |
| Paths, files | `camino` 1.2.6 for UTF-8 paths; `fs-err` 3.3.2 for errors that name the path; `tempfile` 3.27.0 for atomic writes (`NamedTempFile::persist`); `directories` 6.0.0 (`ProjectDirs`) | `dirs` 7.0.0 for user folders such as Downloads | An error message that names a path also names whatever is in the path; keep sensitive identifiers out of file names |
| Encoding | `base64` 0.23.1, Engine API (`use base64::prelude::*; BASE64_STANDARD.encode(..)`); `hex` 0.4.3 | `const-hex` 1.20.0 | |
| Compression | `flate2` 1.1.11 | `zstd` 0.14.5 (C), `lz4_flex` 0.14.2 | |
| Images | `image` 0.25.10 (GPUI depends on it), codecs listed explicitly | | Never all default codecs |
| Secrets | `zeroize` 1.9.2; `secrecy` 0.10.3 (`SecretBox`, `SecretString`, `ExposeSecret`) | | secrecy's last release was 2024-10; stable, not abandoned (*inferred*) |
| OS keyring | `keyring-core` 1.1.0 with store crates `windows-native-keyring-store` 1.1.0 (`Local` persistence), `apple-native-keyring-store` 1.0.3, `zbus-secret-service-keyring-store` 1.0.1 (`rt-tokio-crypto-rust`) | `keyring_core::mock` in tests | Call `keyring_core::set_default_store` once at startup. keyring-core's docs warn that stores "may not handle access to a single credential from different threads reliably", so route each credential through one owner and `spawn_blocking`. keyring-core logs through `log`, which reaches tracing through `LogTracer` |
| Crypto for local caches | `chacha20poly1305` 0.11.0 on `aead` 0.6; `argon2` 0.6.0; `hkdf` 0.13, `sha2` 0.11 | `blake3` 1.8.8 for non-secret content hashes | Protocol crypto stays in the protocol's library (for Matrix, matrix-sdk and vodozemac) |
| Proc macros | `syn` 3.0.10, `quote` 1.0.47, `proc-macro2` 1.0.107; `darling` 0.24.1 (on syn 3) | `manyhow` for multi-error ergonomics | Diagnostics through `syn::Error::into_compile_error`. syn 2 stays in many graphs through gpui-pre-macros, tracing-attributes and strum_macros |
| Static registration | `inventory` 0.3.25 (GPUI already uses it) | `linkme` 0.3.38 | See [security.md](security.md#the-unsafe-policy) on `forbid(unsafe_code)` |
| Builders | plain constructors and `Default` with struct update first; `bon` 3.10.3 (MSRV 1.88) for many optional parameters | | Compile-time checked |
| Derive helpers | `strum` 0.28.0 (`EnumIter`, `EnumString`, `IntoStaticStr`) | `derive_more` 2.1.1; `educe` 0.8.2 or `derive-where` 1.7.0 for bound-free derives | |
| Flags | `bitflags` 2.13.2 | | 2.x macro syntax |
| Retries | `backon` 1.6.0 (matrix-sdk uses it) | | Never wrap a library that owns its retries (matrix-sdk's send queue) in a second retry loop |
| Misc | `itertools` 0.15.0 only when std lacks the adapter | `compact_str` 0.10.0 or `smol_str` 0.3.7 if profiling shows small-string pressure | |

## Crates to avoid

| Crate | Why | Instead |
|---|---|---|
| `chrono` | Unmaintained (RUSTSEC-2026-0543); its maintainer soft-deprecated it (<https://github.com/chronotope/chrono/issues/1768>) and chrono-tz gets no more tzdb updates | jiff |
| `humantime` | Unmaintained (RUSTSEC-2026-0542) | `jiff::fmt::friendly` |
| `bincode` | Unmaintained (RUSTSEC-2025-0141); **3.0.0 is `compile_error!` only**, so `cargo add bincode` breaks the build | postcard 1.x, rmp-serde |
| `serde_yaml`, `serde_yml`, `unsafe-libyaml`, `yaml-rust` | Deprecated, unsound or unmaintained (RUSTSEC-2025-0068, -2024-0449, -2024-0320) | serde-saphyr 2.x |
| `serde_cbor` | RUSTSEC-2021-0127 | ciborium 0.2.2 |
| `async-std` | Discontinued (RUSTSEC-2025-0052) | tokio |
| `smol` beside tokio | A second runtime | tokio, or the UI framework's executor |
| `lazy_static`, `once_cell` | In std | `LazyLock`, `OnceLock` |
| `scopeguard`, `assert_matches`, `cfg-if`, `static_assertions`, `memoffset`, `num_cpus`, `atty`, `is-terminal`, `home` | In std | [modern-rust.md](modern-rust.md#crates-std-replaced) |
| `instant` | RUSTSEC-2024-0384 | `std::time`, `web-time` |
| `paste` | RUSTSEC-2024-0436 | `pastey` 0.2.3 |
| `proc-macro-error`, `proc-macro-error2` | Both unmaintained (RUSTSEC-2024-0370, RUSTSEC-2026-0173) | `syn::Error`, `manyhow` |
| `pin-utils` | Archived 2026-10-01 (RUSTSEC-2026-0441) | `std::pin::pin!`, pin-project-lite |
| `backoff` | RUSTSEC-2025-0012 | backon |
| `derivative` | RUSTSEC-2024-0388 | educe, derive-where |
| `fxhash` | RUSTSEC-2025-0057 | rustc-hash |
| `smartstring`, `im` | Unmaintained (RUSTSEC-2026-0249 smartstring, RUSTSEC-2026-0248 im, both 2026-05-03); smartstring published a final 2.0.0 on 2026-11-01 and its repository is archived again | compact_str, imbl |
| `ansi_term` | RUSTSEC-2021-0139 | `anstyle`, `owo-colors` (4.4.2 on 2026-11-28; re-query) |
| `keyring` | 4.x is a sample and compatibility wrapper around keyring-core | keyring-core plus store crates |
| `rustls-pemfile` | RUSTSEC-2025-0134 | `rustls_pki_types::pem::PemObject` |
| `failure`, `error-chain`, `quick-error` | Unmaintained or a pre-2018 style | thiserror |
| `eyre`, `color-eyre` | A second error style; color-eyre has had no release since mid-2025 (*inferred* slow) | thiserror, anyhow |
| `derive_builder` | Checked at runtime; last release 2024-10 | bon |
| `native-tls`, `openssl` beside rustls | A second TLS stack | rustls |
| `ureq`, `isahc`, `surf`, `arti-ureq` beside reqwest | A second HTTP client; ban them in `deny.toml` if the project has one HTTP path | reqwest through the project's constructor |
| `cargo-watch` (tool) | Repository archived, last release 2024-10 | bacon (AGPL-3.0, a separately installed tool; [tooling.md](tooling.md#the-local-pipeline)) |

## MSRV and licences

- Several defaults need Rust 1.88 or later (serde_with, postcard, bon,
  darling, ICU4X), uuid needs 1.89 and parking_lot 0.13 needs 1.95.
  Never copy an older `rust-version` from advice written for another
  project; write the project's own.
- Licences the defaults need, for a `deny.toml` allow-list: `MIT`,
  `Apache-2.0`, `ISC` (rustls-webpki, aws-lc-rs and aws-lc-sys; rustls
  itself is `Apache-2.0 OR ISC OR MIT`), `BSD-3-Clause` (aws-lc-sys,
  zstd-sys), `BSD-2-Clause` (zstd-sys 2.2.0 is
  `BSD-3-Clause AND BSD-2-Clause`, if zstd is adopted), `MPL-2.0`
  (eyeball), `CC0-1.0` (notify 9.0.0; blake3 is dual-licensed and does
  not need it), `Zlib` (foldhash), `Unicode-3.0` (ICU4X), `Unlicense`
  (jiff, dual with MIT). Each addition names its crate in a comment.
  Copyleft licences (`GPL-3.0-or-later`, AGPL-3.0, LGPL) belong on the
  list only if the project's own licence admits them; GPL-2.0-only is
  incompatible with GPL-3.0 and Apache-2.0 code.
