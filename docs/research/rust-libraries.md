# Research: Rust libraries (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Library recommendations for kyubi (as of 2026-11-28)

### Method and evidence

- **Versions, dates, licences, MSRV:** crates.io API
  `/api/v1/crates/<name>` for about 150 crates, fetched today. MSRV is
  the `rust_version` of the max stable version, and "-" means the crate
  declares none. All of these numbers are **verified**.
- **Advisories:** a shallow clone of rustsec/advisory-db at commit
  3eebb90 (2026-11-28). I read every advisory cited below in full.
  **Verified.**
- **Dependency trees:** crates.io `/dependencies` for matrix-sdk 0.20.0,
  matrix-sdk-base, matrix-sdk-crypto, matrix-sdk-ui, matrix-sdk-common
  and matrix-sdk-sqlite (all 0.20.0), ruma-common 0.21.0, gpui-pre
  0.3.14 and gpui-component 0.11.0. **Verified.**
- **Changelogs read:** rand, getrandom, jiff, parking_lot, hashbrown,
  winnow, toml, base64, tokio, reqwest, chacha20poly1305, argon2 and
  aead. Release pages read: thiserror 2.0.0 and syn 3.0.0. READMEs read:
  ring BUILDING.md, the aws-lc-rs Windows requirements page, inventory,
  linkme, flate2 and dirs. The Rust RELEASES.md was read for std APIs.
- **Not verified:** the GitHub REST API was rate-limited and the
  postcard and etcetera changelogs returned 404. bon and
  tracing-appender had no usable changelog. For those crates the data is
  crates.io only.
- **Maintenance judgments** that rest only on release dates (miette,
  color-eyre, secrecy, derive_builder, typed-builder, kanal) are
  **inferred**.

### Three rules that override habit

1. **"Avoid" means no direct dependency.** GPUI already pulls in several
   crates that the rest of this report says to avoid:
   - gpui-pre 0.3.14 pulls chrono ^0.4, rand ^0.9, getrandom ^0.3.4,
     parking_lot ^0.12.1, inventory ^0.3.19, anyhow, async-channel 2.5,
     log, strum 0.28 and syn 2 (through gpui-pre-macros).
   - gpui-component 0.11 pulls instant ^0.1, paste ^1, once_cell, jiff
     ^1.0, smol and log.

   Kyubi cannot remove these from the tree. The cargo-deny/cargo-audit
   config therefore needs explicit, commented ignores for
   RUSTSEC-2026-0543 (chrono), RUSTSEC-2024-0384 (instant) and
   RUSTSEC-2024-0436 (paste), plus `multiple-versions` exceptions for
   rand, getrandom, parking_lot and syn. Kyubi's own crates must not add
   these as direct dependencies. (Verified from the crates.io dependency
   lists.)

2. **Tie-breaker: use the major version matrix-sdk 0.20 already
   resolves.** matrix-sdk 0.20 uses:

   | Crate | Version |
   |---|---|
   | thiserror | ^2.0.21 |
   | tokio | ^1.54.1 |
   | tokio-util | ^0.7.20 |
   | reqwest | ^0.13.5 |
   | url | ^2.5.9 |
   | rand | ^0.10.4 |
   | sha2 | ^0.11.1 |
   | zeroize | ^1.9.2 |
   | base64 | ^0.23.1 (matrix-sdk-sqlite, ruma) |
   | itertools | ^0.15.0 |
   | indexmap | ^2.14.2 |
   | tempfile | ^3.27.0 |
   | backon | ^1.6.0 |
   | time | ^0.3.55 (matrix-sdk-crypto) |
   | jiff | ^1.0.2 (matrix-sdk-ui) |
   | unicode-segmentation | ^1.13.3 |
   | rmp-serde | ^1.3.1 |
   | bitflags | ^2.13.2 |
   | pin-project-lite | ^0.2.18 |

   Match these and the dependency tree stays deduplicated. (Verified.)

3. **Floors set by advisories.** Put these minimums in
   `[workspace.dependencies]`, or rely on `cargo update` plus
   cargo-audit:

   | Crate | Minimum | Advisories |
   |---|---|---|
   | anyhow | >=1.0.103 | RUSTSEC-2026-0190, unsound `downcast_mut` after `.context()` |
   | tokio | >=1.54.1 | RUSTSEC-2026-0384, use-after-free in `Interval` on 1.54.0 |
   | url | >=2.5.9 | RUSTSEC-2026-0592, stack overflow in `Url::origin` |
   | rustls | >=0.23.46 | RUSTSEC-2026-0285 and 0346–0349, including a downgrade to classical key exchange and secrets leaking through `Debug` |
   | rustls-webpki | >=0.103.16 | RUSTSEC-2026-0382 |
   | bytes | >=1.11.1 | RUSTSEC-2026-0007 |
   | zstd | >=0.14.3 or ^0.13.4 | RUSTSEC-2026-0391/0392/0393 |
   | memmap2 | >=0.9.11 | RUSTSEC-2026-0186 |
   | time | >=0.3.47 | RUSTSEC-2026-0009 |
   | tracing-subscriber | >=0.3.20 | RUSTSEC-2025-0055, ANSI injection |
   | rand | >=0.10.1 | RUSTSEC-2026-0097 |

   tokio also deprecated the safe `AsyncFd::new` constructors
   (RUSTSEC-2026-0386, Unix only), in favour of
   `unsafe AsyncFd::register`. (Verified.)

### Error handling — policy

- **Library crates** (`kyubi-core`, `-matrix`, `-net`, `-settings` and
  the feature crates) use `thiserror` 2.0.21 (2026-09-23, MIT OR
  Apache-2.0, MSRV 1.77) with typed enums.
  - `kyubi-core` stays serde-free and tokio-free. Use
    `thiserror = { version = "2", default-features = false }` there, or
    hand-written `core::error::Error` impls.
- **Binary and tests:** `anyhow` 1.0.105 (2026-11-23, MSRV 1.68) only in
  the `kyubi` bin and in `#[cfg(test)]`, examples and xtask code.
- **Exception at the GPUI boundary:** GPUI's own APIs return
  `anyhow::Result`, for example task and window/entity results.
  `kyubi-ui` and the views may accept `anyhow::Error` from GPUI and
  propagate it to GPUI. They must not convert domain errors into anyhow
  before the boundary.
- **Settings diagnostics:** do not add miette.
  - miette 7.6.0 was last released 2025-04-27 (Apache-2.0); maintenance
    is inferred to be slow.
  - serde-saphyr already has precise snippet-rendered errors and only an
    optional miette integration.
  - Render settings diagnostics in the UI from your own span type.
- **Reject:**
  - `snafu` 0.9.2 is fine but a second style.
  - `eyre`/`color-eyre`: color-eyre 0.6.5 was last released 2025-05-30,
    and eyre had RUSTSEC-2024-0021 (fixed).
  - `failure` is unmaintained and unsound (RUSTSEC-2020-0036,
    -2019-0036). `error-chain` and `quick-error` are habits from the
    2010s.
- **thiserror 2 changes from 1.x** (verified from the 2.0.0 release):
  - `{r#type}` in format strings is rejected; write `{type}`.
  - Mixing `{0}` with extra positional arguments is rejected.
  - Bounds are no longer inferred for fields shadowed by named args.
  - Every crate that uses `derive(Error)` needs a direct `thiserror`
    dependency.
  - New: `#[error(fmt = path)]`, per-variant `transparent` inside an
    enum-level message, `default-features = false` for no_std, and
    `r#source` to opt out of source detection.

### Domain table

Version, release date, licence and MSRV come from crates.io. They are
verified unless marked otherwise.

| Domain | Default for kyubi | Situational | Avoid (why) |
|---|---|---|---|
| Serialization | `serde` 1.0.229 (2026-07-18, MSRV 1.56); `serde_json` 1.0.154 (2026-10-11, 1.71); `serde_with` 3.25.0 (2026-11-19, **MSRV 1.88**) for adapters | `rmp-serde` 1.3.1 is already used by matrix-sdk for binary caches. `postcard` 1.2.0 (2026-11-21, MSRV 1.88; 2.0.0-rc.1 is out, so stay on 1.x until 2.0 is stable) for a compact, stable binary format. `ciborium` 0.2.2 (2024-01) for CBOR | **`bincode`**: RUSTSEC-2025-0141, unmaintained after a doxxing incident. **bincode 3.0.0 is a stub whose lib.rs is only `compile_error!("https://xkcd.com/2347/")`**; the team calls 1.3.3 complete. Alternatives the advisory names: wincode 0.6.3, postcard, bitcode 0.6.9, rkyv 0.8.18. `serde_cbor`: unmaintained (RUSTSEC-2021-0127) |
| Config formats | `toml_edit` 0.25.21 and `toml` **1.2.3** (2026-11-25, MSRV 1.85; toml reached 1.0 on 2026-02-11; versions carry `+spec-1.1.0`). YAML: `serde-saphyr` 2.2.0 (2026-11-18, MSRV 1.89; 3.0.0-rc.1 exists, so stay on 2.x), as the architecture already says | `jsonc-parser` per the architecture | `serde_yaml`: 0.9.34+deprecated (2024-03). `serde_yml`: unsound and unmaintained (RUSTSEC-2025-0068); its `libyml` dependency has RUSTSEC-2025-0067. `unsafe-libyaml`: unmaintained (RUSTSEC-2024-0449). `yaml-rust`: RUSTSEC-2024-0320. Do not reach for `serde_yaml_ng`/`serde_norway` either |
| CLI | `clap` 4.6.10 (2026-11-24, MSRV 1.85), derive API | `lexopt` 0.3.2 if the bin only takes a handful of flags | `structopt` (RUSTSEC-2022-0104, merged into clap 3+); `pico-args` 0.5.0 (last release 2022); `argh` (BSD-3, no declared MSRV, niche) |
| Logging | `tracing` 0.1.44 (2025-12-18, MSRV 1.65); `tracing-subscriber` 0.3.23 (2026-03-13) with `env-filter`; `tracing-appender` 0.2.5 (2026-04-17) with `rolling` and `non_blocking` for file logs (crates.io only) | Library crates emit `tracing` events. Only the bin installs a subscriber | `log`/`env_logger` in kyubi code. GPUI logs through `log`; tracing-subscriber's default `tracing-log` feature installs `LogTracer` in `init()`/`try_init()`, so those events arrive without extra code (verified from util.rs). `ansi_term` is unmaintained (RUSTSEC-2021-0139); use `owo-colors` 4.4.1 or `anstyle` if terminal colour is needed |
| Async runtime | `tokio` 1.54.1 (2026-10-21, MSRV 1.85; the MSRV went from 1.71 to 1.85 in 1.54); one multi-thread runtime as D2 says. `tokio-util` 0.7.20 for `sync::CancellationToken` and `task::TaskTracker` | `futures-util` 0.3.34 (2026-08-11) for `StreamExt`, `select`, `join_all` and `FuturesUnordered`. Depend on `futures-util` rather than the `futures` facade. `tokio-stream` 0.1.19 is already in the tree | `async-std`: discontinued (RUSTSEC-2025-0052). A second runtime (`smol`) in kyubi code; GPUI's own executor is the only other one |
| Channels | `tokio::sync::{mpsc, oneshot, watch, broadcast}` for actor ↔ UI traffic. tokio's sync primitives need no runtime (inferred from tokio docs, not re-read) | `async-channel` 2.5.0 (2025-07-06, MSRV 1.60) when an MPMC async channel is needed on the GPUI side, because GPUI already depends on it. `std::sync::mpsc` for plain threads; it absorbed crossbeam-channel in Rust 1.67 (verified in RELEASES.md) | `flume` 0.12.0 (no declared MSRV, adds nothing here). `kanal` 0.1.1 (2025-03, no declared MSRV). `crossbeam-channel` is fine but redundant, and had RUSTSEC-2025-0024 (double free, fixed) |
| Locks in async code | `std::sync::Mutex`/`RwLock` when the guard is never held across `.await`. `tokio::sync::Mutex` only when it must be held across `.await` (tokio's documented guidance, inferred) | `parking_lot` 0.13.0 (2026-10-21, **MSRV 1.95**, edition 2024). 0.13 removed eventual fairness and `hardware-lock-elision` and replaced recursive read with `RecursiveRwLock` (verified). Use it only for measured contention | Reaching for parking_lot by reflex. std locks have been futex-based since 1.62 and `RwLockWriteGuard::downgrade` has been stable since 1.92. GPUI pulls parking_lot 0.12, so a direct 0.13 duplicates it |
| Pin projection | `pin-project-lite` 0.2.18 (2026-11-19, MSRV 1.37), already in the tree | `pin-project` 1.2.0 (now on syn 3) only for features lite lacks | Hand-written `unsafe` projections |
| HTTP | `reqwest` 0.13.5 (2026-09-08, MSRV 1.85), built only in `kyubi-net` with `default-features = false` and the features `rustls`, `http2`, `socks`, `stream`, `gzip`, plus `json`/`query`/`form` as needed. `url` 2.5.9 | `hyper` 1.13.0 and `hyper-util` 0.1.21 only for a custom connector. `http` 1.5.0 for types | reqwest 0.12 habits. In 0.13 (verified): **rustls became the default TLS backend**, **aws-lc-rs became the default provider**, `rustls-tls` was **renamed** to `rustls`, the webpki/native-roots features were removed in favour of rustls-platform-verifier, **`query` and `form` are opt-in features**, `trust-dns` is gone (use `hickory-dns`), and `use_rustls_tls()` gave way to `tls_backend_rustls()`. matrix-sdk 0.20's default feature `rustls-aws-lc-rs` maps to `reqwest/rustls` |
| TLS and provider | `rustls` 0.23.46 (2026-10-14; 0.24 exists only as `-dev`) with **aws-lc-rs** 1.19.0 (2026-10-28, ISC AND (Apache-2.0 OR ISC)), matching the reqwest and matrix-sdk defaults; `rustls-platform-verifier` 0.7.1. On Windows x86_64-msvc aws-lc-rs needs MSVC Build Tools plus NASM, **or** no NASM with `AWS_LC_SYS_PREBUILT_NASM=1` or the `prebuilt-nasm` feature. aarch64-windows needs clang-cl. CMake, Go and Ninja are needed only for FIPS (verified on the aws-lc-rs docs page). aws-lc-sys had five CVEs in March 2026 (RUSTSEC-2026-0044 to 0048); keep it updated | `ring` 0.17.14 (2025-03-11, Apache-2.0 AND ISC) through `rustls-no-provider` if the NASM requirement hurts. The crates.io ring package ships precompiled asm objects for Windows x86/x64, so it needs only VS Build Tools ("Desktop development with C++"); ARM64 needs the ARM64 tools plus clang (verified, BUILDING.md). ring is under security-only maintenance by the rustls team; the unmaintained advisory RUSTSEC-2025-0007 was withdrawn | `native-tls`/OpenSSL. `rustls-pemfile`: unmaintained (RUSTSEC-2025-0134); use `rustls_pki_types::pem::PemObject` |
| Time | **`jiff` 1.0.3** (2026-11-24, Unlicense OR MIT, MSRV 1.85). Jiff 1.0 shipped 2026-11-15 with a commitment to 1.x. Breaking renames: **`Zoned` → `ZonedDateTime`** and `Timestamp::to_zoned` → `to_zoned_datetime`; `Timestamp - Timestamp` returns `SignedDuration`; Timestamp→SystemTime is fallible (verified). Use `jiff::fmt::friendly` / `Span::to_friendly` for human durations | `time` 0.3.55 is already in the tree through matrix-sdk-crypto and ruma; only interop code may touch it | **`chrono`: unmaintained (RUSTSEC-2026-0543, 2026-09-14; the maintainer soft-deprecated it in issue #1768 and recommends jiff; chrono-tz gets no more tzdb updates).** `humantime`: unmaintained (RUSTSEC-2026-0542). The advisory says humantime wraps chrono, but humantime 2.4.0 lists chrono only as a dev-dependency (verified), so that part of the advisory is wrong |
| Random | `rand` **0.10.4** (2026-11-15, MSRV 1.85), the version matrix-sdk uses | `getrandom` **0.4.3** (2026-06-17) directly only for raw OS bytes. `rand::rngs::SysRng` for key material | rand 0.8 habits. **0.9 renamed** `thread_rng()` → `rng()`, `gen` → `random`, `gen_range` → `random_range`, `gen_bool` → `random_bool`. **0.10 renamed** the user trait `Rng` → **`RngExt`** (import it for `.random()`), rand_core `RngCore` → `Rng` and `TryRngCore` → `TryRng`, `OsRng` → **`SysRng`**, `choose_multiple` → `sample`; it removed `from_os_rng` (use `rand::make_rng()`), `ReseedingRng`, the `small_rng` feature and `Clone` for `StdRng`, and swapped `rand_chacha` for `chacha20` (all verified). The `log` feature is deprecated (RUSTSEC-2026-0097) |
| UUID | `uuid` 1.29.3 (2026-11-17, **MSRV 1.89**) with `v4`, `v7` and `serde` (feature names verified) | v7 for sortable cache keys; v4 for `acct-` IDs, which must stay unlinkable | `ulid` in kyubi code (matrix-sdk-crypto uses it internally) |
| Regex | `regex` 1.13.2 (2026-11-18, MSRV 1.65) | `regex-automata` only for advanced APIs | `fancy-regex` unless backreferences are truly needed |
| Text and Unicode | `unicode-segmentation` 1.13.3 (graphemes; already used by matrix-sdk-ui and GPUI). `unicode-width` 0.2.3 | ICU4X `icu_segmenter` / `icu_normalizer` 2.4.0 (2026-10-22, **Unicode-3.0 licence**, MSRV 1.88); GPUI already uses icu_segmenter. Add `Unicode-3.0` to the cargo-deny licence allowlist | `unic-*`: unmaintained (RUSTSEC-2025-0074/0098). `unicode-normalization` stays transitive |
| Parsing | `winnow` **1.0.5** (2026-11-05, MIT; 1.0 arrived 2026-03-17 and split into `parser`/`ascii`/`binary` features; tuple impls capped at 10, so nest tuples) | `logos` 0.16.1 for a lexer (composer commands). `chumsky` 0.14.2 for recovery-heavy grammars | `nom` 8.0.0 (2025-01, no release since; inferred slower). `pest` for small grammars (build-time cost) |
| Collections | `indexmap` 2.14.2, std `BTreeMap`/`HashMap`, `smallvec` 1.16.6, `arrayvec` 0.7.9 | `hashbrown` 0.17.2 only for `HashTable`/raw entry; its default hasher is foldhash 0.2 (Zlib licence) | `tinyvec` unless there is no unsafe budget. `heapless` outside no_std |
| Hashing | std `RandomState` (DoS-resistant) for anything keyed by remote data (event IDs, user IDs) | `foldhash` 0.2.0 or `rustc-hash` 2.1.3 for hot, trusted, internal maps | `fxhash`: unmaintained (RUSTSEC-2025-0057; use rustc-hash). `ahash`: still released (0.8.15, 2026-11-28) but superseded as hashbrown's default by foldhash since hashbrown 0.15 (verified changelog) |
| Concurrent data | `arc-swap` 1.9.5 for read-mostly snapshots (settings resolution). `rayon` 1.12.0 for CPU-parallel batch work off the UI thread | `dashmap` 6.2.1 or `papaya` 0.2.5 only after profiling shows `Mutex<HashMap>` contention; papaya suits read-heavy async code (inferred) | `crossbeam` facade (pull only the subcrate needed); `lazy_static`; `once_cell` |
| Once-only init | std `LazyLock`/`OnceLock`/`LazyCell` (`LazyLock::get` and `force_mut` since 1.94, `From<T> for LazyLock` since 1.96) | — | `once_cell` 1.21.4 and `lazy_static` 1.5.1: superseded (GPUI pulls once_cell transitively) |
| Bytes | `bytes` 1.12.2 | — | — |
| Paths and files | `camino` 1.2.6 for UTF-8 settings and config paths. `fs-err` 3.3.2 for error messages that name the path. `tempfile` 3.27.0 for atomic writes (`NamedTempFile::persist`). `directories` 6.0.0 (`ProjectDirs`, per the architecture) | `dirs` 7.0.0 (2026-09-05) for user folders such as Downloads. It shares `dirs-sys` 0.5 with directories 6. `etcetera` 0.11.0 (MSRV 1.87) is an XDG-on-macOS alternative; not needed | `dirs-next`/`directories-next`. The 2020 unmaintained advisories on dirs/directories were **withdrawn** (verified). `std::fs::File::lock` (stable since 1.89) replaces `fs2`/`fd-lock` for lock files |
| Encoding | `base64` **0.23.1** (2026-08-04, MSRV 1.71), via the Engine API: `use base64::prelude::*; BASE64_STANDARD.encode(..)`, or `engine::general_purpose::URL_SAFE_NO_PAD` with `Engine as _`. 0.23 added SIMD engines behind a default-on `simd-unsafe` feature (verified). `hex` 0.4.3 (2021, stable; already in matrix-sdk) | `const-hex` 1.20.0 for speed | `base64::encode()`/`decode()` free functions (removed in 0.21) |
| Compression | `flate2` 1.1.11 (miniz_oxide by default; `zlib-rs` backend optional) | `zstd` 0.14.5 (C library, BSD-3; take the advisory floor) and `lz4_flex` 0.14.2 (pure Rust) for caches | `xz2` 0.1.7 (2022; use `liblzma` 0.4.9) |
| Images | `image` 0.25.10 (2026-03-10, MSRV 1.88), with only the codecs needed. GPUI already depends on it | — | Enabling `image` default features for every codec |
| Secrets | `zeroize` 1.9.2 (`Zeroizing<T>`, `ZeroizeOnDrop`). `secrecy` 0.10.3 (`SecretBox<T>`, `SecretString`, `ExposeSecret`; the old `Secret<T>` is gone) | — | Printing keys with `Debug`. secrecy has had no release since 2024-10 (inferred stable, not abandoned) |
| Crypto primitives | Matrix crypto stays in vodozemac and matrix-sdk. For kyubi caches: `chacha20poly1305` 0.11.0 (2026-06-28) on `aead` 0.6. `argon2` 0.6.0 (2026-08-27) for passphrase stretching (D14). `hkdf` 0.13 and `sha2` 0.11 match matrix-sdk-crypto. `blake3` 1.8.8 for non-secret content hashing | — | Code written against the old API (verified). In `aead` 0.6, `AeadInPlace` became **`AeadInOut`**, `generic-array` became **`hybrid-array`**, the nonce-generation helpers were removed in favour of the `Generate` trait, and the `stream` module moved to `aead-stream`. `chacha20poly1305` 0.11 dropped its `std` and `stream` features. `argon2` 0.6 renamed the `simple` feature to `password-hash`, dropped `std` and moved to `core::error::Error` |
| Proc macros | **`syn` 3.0.10** (3.0.0 released 2026-07-18), `quote` 1.0.47, `proc-macro2` 1.0.107, `darling` 0.24.1 (MSRV 1.88, on syn 3) for `kyubi-settings-macros`. Errors: `syn::Error::to_compile_error`/`into_compile_error` | `manyhow` if multi-error ergonomics matter | **syn 2-only habits.** Under syn 3: `Type::BareFn` → `Type::FnPtr`, `Arm::guard` → `Pat::Guard`, `Signature::unsafety` → `Safety`, the `*Modifiers` structs are new and non-exhaustive, and `Punctuated::pop` returns `Option<T>` (use `pop_pair` for the old behaviour) (verified). serde_derive, thiserror-impl, clap_derive, tokio-macros, bon-macros, async-trait, pin-project, educe, ruma-macros and schemars_derive are on syn 3. gpui-pre-macros, tracing-attributes, strum_macros and derive_more-impl are still on syn 2, so both majors will be in the tree. `proc-macro-error` (RUSTSEC-2024-0370) and **`proc-macro-error2` (unmaintained, RUSTSEC-2026-0173)** are both out. `paste` (RUSTSEC-2024-0436) → `pastey` 0.2.3 |
| Static registration | `inventory` 0.3.25 (GPUI already uses it; supports Windows, macOS and Linux) for the `Setting` and feature registries | `linkme` 0.3.38 (distributed slices; zero-cost; Linux, macOS and Windows) | `ctor` for registration. Both inventory and linkme had 2023–24 unsound advisories, all fixed |
| Builders | `bon` 3.10.3 (2026-10-23, MSRV 1.88; typestate builders for structs and functions) | Plain constructors and `Default` with struct-update syntax first | `derive_builder` 0.20.2 (last release 2024-10; inferred stagnant; runtime `Result` on build). `typed-builder` 0.23.2 (2025-11) works but bon has more momentum |
| Derive helpers | `strum` 0.28.0 (`EnumIter`, `EnumString`, `IntoStaticStr`; syn 2). `derive_more` 2.1.1 for `From`/`Display`/`Deref` when thiserror isn't the right tool | `educe` 0.8.2 or `derive-where` for bounds-free `Debug`/`Clone`/`PartialEq` | `derivative`: unmaintained (RUSTSEC-2024-0388) |
| Flags and numbers | `bitflags` 2.13.2 (2.x macro: `struct X: u32 { const A = 1; }`, with derives written by hand). `num-traits` 0.2.19 (2024-05, stable) only where generic numerics are needed | — | bitflags 1.x syntax |
| Misc | `backon` 1.6.0 (matrix-sdk uses it) for retries. `itertools` 0.15.0. std `assert_matches!` (stable since 1.96) and `cfg_select!` (since 1.95) | `static_assertions` 1.1.0 (2019) → prefer `const _: () = assert!(..)` | `backoff`: unmaintained (RUSTSEC-2025-0012). `atty` (RUSTSEC-2024-0375) → `std::io::IsTerminal`. `instant` (RUSTSEC-2024-0384) → `web-time`. `dotenv` (RUSTSEC-2021-0141). `term_size` → `terminal_size`. `num_cpus` → `std::thread::available_parallelism`. The `cfg-if` crate → `cfg_select!`. The `assert_matches` crate → std |

### Notes for the skill text

- **MSRV:** several defaults need Rust ≥1.88, and parking_lot 0.13 needs
  1.95. The 1.100 pin covers all of them, but agents who copy "MSRV
  1.70"-era advice into `rust-version` will break the build.
- **Licences to allow in cargo-deny:** MIT, Apache-2.0, ISC (rustls,
  aws-lc), BSD-3-Clause (zstd, brotli), Zlib (foldhash), Unicode-3.0
  (ICU4X), Unlicense (jiff, dual with MIT), CC0-1.0 (blake3, dual). All
  are GPL-3.0-or-later compatible (inferred).
- **std additions in 1.93–1.100 that replace small crates** (verified in
  RELEASES.md):
  - `std::fmt::from_fn` (1.93) and `LazyLock::get`/`force_mut` (1.94).
  - `cfg_select!` and `Vec::push_mut` (1.95), `assert_matches!` (1.96)
    and `Option::map_or_default`/`bool::ok_or` (1.98).
  - `String::from_utf8_lossy_owned` and `fs::set_times` (1.99).
  - 1.100.0 stabilized the **`Allocator` API** (`Vec::new_in`,
    `Box::new_in`), `core::mem::DropGuard` (use it instead of the
    `scopeguard` crate), `Box::take`, `Arc::map`/`Rc::map`/`Box::map`,
    `str::trim_prefix`/`trim_suffix` and `Vec::from_fn`.

### Unresolved

- I did not verify the postcard 2.0 and serde-saphyr 3.0 rc changes, or
  bon and tracing-appender changelog details.
- miette, color-eyre, secrecy, derive_builder and typed-builder
  maintenance status is inferred from release dates.
- The tokio::sync vs std::sync guidance and the claim that tokio sync
  primitives need no runtime come from tokio's documentation as I
  remember it; I did not re-read it this session.

## Key facts

- chrono is flagged unmaintained by RustSec (RUSTSEC-2026-0543,
  2026-09-14, all versions); the advisory recommends jiff or time. The
  maintainer soft-deprecated chrono and chrono-tz in issue #1768
  (2026-01-22), and chrono-tz will get no further tzdb updates.
  (read-source-or-docs)
  <rustsec/advisory-db crates/chrono/RUSTSEC-2026-0543.md; <https://github.com/chronotope/chrono/issues/1768>>
- jiff 1.0.0 was released 2026-11-15 (current 1.0.3, 2026-11-24, MSRV
  1.85). 1.0 renamed Zoned to ZonedDateTime and Timestamp::to_zoned to
  to_zoned_datetime; Timestamp subtraction returns SignedDuration.
  (read-source-or-docs)
  <https://raw.githubusercontent.com/BurntSushi/jiff/master/CHANGELOG.md>;
  crates.io API>
- rand 0.10.0 (2026-02-08) renamed the user trait Rng to RngExt,
  rand_core RngCore to Rng, OsRng to SysRng and choose_multiple to
  sample. It removed from_os_rng (use rand::make_rng), ReseedingRng and
  the small_rng feature. The 0.9 renames thread_rng to rng and gen to
  random still apply. Current version is 0.10.4 and matrix-sdk 0.20 uses
  ^0.10.4. (read-source-or-docs)
  <https://raw.githubusercontent.com/rust-random/rand/master/CHANGELOG.md>;
  docs.rs/rand/0.10.4>
- getrandom is at 0.4.3 (2026-06-17, MSRV 1.85); 0.4.0 was released
  2026-02-02 and added SysRng. (read-source-or-docs) (source: getrandom
  CHANGELOG.md; crates.io API)
- bincode is unmaintained (RUSTSEC-2025-0141, 2025-12-16). bincode
  3.0.0's lib.rs is only compile_error!("<https://xkcd.com/2347/>"). The
  advisory names wincode, postcard, bitcode and rkyv as alternatives.
  (read-source-or-docs) (source: advisory-db crates/bincode;
  <https://docs.rs/crate/bincode/3.0.0/source/src/lib.rs>)
- syn 3.0.0 was released 2026-07-18 (current 3.0.10). serde_derive,
  thiserror-impl, clap_derive, tokio-macros, darling 0.24 and
  ruma-macros use syn 3. gpui-pre-macros, tracing-attributes,
  strum_macros and derive_more-impl are still on syn 2.
  (read-source-or-docs)
  <https://github.com/dtolnay/syn/releases/tag/3.0.0>; crates.io
  dependencies API>
- reqwest 0.13 made rustls the default TLS backend with aws-lc-rs as the
  default provider, renamed the rustls-tls feature to rustls, uses
  rustls-platform-verifier, and made query/form opt-in features. Current
  version is 0.13.5 (2026-09-08). (read-source-or-docs)
  <https://raw.githubusercontent.com/seanmonstar/reqwest/master/CHANGELOG.md>;
  crates.io features for 0.13.5>
- aws-lc-rs on x86_64-pc-windows-msvc needs a C/C++ compiler and NASM.
  NASM can be avoided with AWS_LC_SYS_PREBUILT_NASM=1 or the
  prebuilt-nasm feature. CMake, Go and Ninja are needed only for FIPS;
  aarch64 needs clang-cl. (read-source-or-docs)
  <https://aws.github.io/aws-lc-rs/requirements/windows.html>
- ring 0.17 from crates.io needs only VS 2022 Build Tools (Desktop
  development with C++) on Windows x86/x64, because precompiled asm
  objects ship in the crate; ARM64 also needs clang. Its unmaintained
  advisory RUSTSEC-2025-0007 was withdrawn, and the rustls team provides
  security-only maintenance. (read-source-or-docs)
  <https://raw.githubusercontent.com/briansmith/ring/main/BUILDING.md>;
  advisory-db crates/ring>
- Advisory floors: anyhow>=1.0.103 (RUSTSEC-2026-0190), tokio>=1.54.1
  (RUSTSEC-2026-0384), url>=2.5.9 (RUSTSEC-2026-0592), rustls>=0.23.46
  (RUSTSEC-2026-0346..0349), bytes>=1.11.1, zstd>=0.14.3 or ^0.13.4,
  memmap2>=0.9.11, time>=0.3.47, tracing-subscriber>=0.3.20,
  rand>=0.10.1. (read-source-or-docs) (source: rustsec/advisory-db at
  commit 3eebb90 (2026-11-28))
- gpui-pre 0.3.14 depends on chrono ^0.4, rand ^0.9, getrandom ^0.3.4,
  parking_lot ^0.12.1, inventory, anyhow and async-channel.
  gpui-component 0.11 depends on instant, paste, once_cell and jiff
  ^1.0. (read-source-or-docs) (source: crates.io
  /api/v1/crates/gpui-pre/0.3.14/dependencies and
  gpui-component/0.11.0/dependencies)
- matrix-sdk 0.20.0 depends on thiserror ^2.0.21, reqwest ^0.13.5
  (rustls), tokio ^1.54.1, rand ^0.10.4, backon, url ^2.5.9 and sha2
  ^0.11; matrix-sdk-ui uses jiff ^1.0.2; matrix-sdk-sqlite uses base64
  ^0.23.1. (read-source-or-docs) (source: crates.io dependencies API for
  matrix-sdk crates 0.20.0)
- parking_lot 0.13.0 (2026-10-21) requires MSRV 1.95, removed eventual
  fairness and the hardware-lock-elision feature, and replaced recursive
  read methods with RecursiveRwLock. (read-source-or-docs) (source:
  parking_lot CHANGELOG.md)
- toml reached 1.0 on 2026-02-11 (current 1.2.3+spec-1.1.0). winnow
  reached 1.0 on 2026-03-17 (current 1.0.5) and split into
  parser/ascii/binary features. (read-source-or-docs) (source: toml and
  winnow CHANGELOG.md)
- aead 0.6 replaced AeadInPlace with AeadInOut and generic-array with
  hybrid-array, removed the nonce-generation APIs (use the Generate
  trait), and moved stream to the aead-stream crate. chacha20poly1305
  0.11.0 (2026-06-28) dropped its std and stream features. argon2 0.6.0
  (2026-08-27) renamed the simple feature to password-hash.
  (read-source-or-docs) (source: RustCrypto traits/aead,
  AEADs/chacha20poly1305 and password-hashes/argon2 CHANGELOGs)
- proc-macro-error2 is now unmaintained (RUSTSEC-2026-0173, 2026-06-07),
  as is proc-macro-error (RUSTSEC-2024-0370). The advisories name
  manyhow and proc-macro2-diagnostics as alternatives.
  (read-source-or-docs) (source: advisory-db crates/proc-macro-error2)
- humantime is marked unmaintained (RUSTSEC-2026-0542). The advisory
  claims it wraps chrono, but humantime 2.4.0 lists chrono only as a
  dev-dependency. (read-source-or-docs) (source: advisory-db; crates.io
  /api/v1/crates/humantime/2.4.0/dependencies)
- tracing-subscriber's default tracing-log feature makes
  init()/try_init() install LogTracer, so log records (for example from
  GPUI) become tracing events. (read-source-or-docs) (source:
  tokio-rs/tracing v0.1.x tracing-subscriber/src/util.rs; crates.io
  features)
- Rust 1.100.0 (2026-11-12) stabilized the Allocator API,
  core::mem::DropGuard, Box/Rc/Arc::map, str::trim_prefix/trim_suffix
  and Vec::from_fn. assert_matches! was stabilized in 1.96 and
  cfg_select! in 1.95. (read-source-or-docs)
  <https://raw.githubusercontent.com/rust-lang/rust/main/RELEASES.md>
- base64 0.23 (current 0.23.1) added SIMD engines behind the default-on
  simd-unsafe feature. The prelude exports Engine and BASE64_STANDARD,
  BASE64_URL_SAFE_NO_PAD, and the other preset engines.
  (read-source-or-docs) (source: rust-base64 RELEASE-NOTES.md and
  src/prelude.rs)
- miette 7.6.0 (2025-04-27) and color-eyre 0.6.5 (2025-05-30) have had
  no release for more than 18 months. (inferred) (source: crates.io API
  (dates verified); the maintenance judgment is inferred)
- Holding std::sync::Mutex in async code is fine when the guard never
  crosses .await; tokio::sync::Mutex is only for guards held across
  .await. (inferred) (source: tokio documentation (not re-read this
  session))

## Stale beliefs

- **Belief:** The task brief and habit say rand 0.9 is current, with
  thread_rng->rng and gen->random as the latest API changes.
  **Correction:** rand is at 0.10.4 (matrix-sdk 0.20 uses it). Since
  0.10 the trait providing .random()/.random_range() is RngExt (import
  rand::RngExt). rand::Rng is now the core infallible RNG trait
  (formerly RngCore). OsRng is SysRng, choose_multiple is sample, and
  from_os_rng is replaced by rand::make_rng(). (source: rand CHANGELOG
  0.10.0; docs.rs/rand/0.10.4)
- **Belief:** getrandom 0.3 is current. **Correction:** getrandom is at
  0.4.3 (0.4.0 released 2026-02-02). GPUI still pulls 0.3, so both
  appear in the tree; kyubi code should use 0.4 or, preferably, rand's
  SysRng. (source: getrandom CHANGELOG; crates.io)
- **Belief:** syn 2 is the current proc-macro parser. **Correction:**
  syn 3.0.0 was released 2026-07-18 (current 3.0.10) and darling 0.24
  targets it. Write new macros against syn 3: Type::FnPtr instead of
  BareFn, Pat::Guard instead of Arm::guard, a Safety enum, and
  *Modifiers structs. (source:
  github.com/dtolnay/syn/releases/tag/3.0.0; crates.io)
- **Belief:** jiff's zoned type is jiff::Zoned and jiff is pre-1.0.
  **Correction:** jiff 1.0.0 shipped 2026-11-15; Zoned was renamed
  ZonedDateTime and to_zoned to to_zoned_datetime. (source: jiff
  CHANGELOG 1.0.0)
- **Belief:** chrono is the default Rust date/time crate.
  **Correction:** chrono is unmaintained per RUSTSEC-2026-0543 and its
  maintainer recommends jiff. Use jiff and treat chrono only as a
  transitive dependency of GPUI. (source: advisory-db;
  chronotope/chrono#1768)
- **Belief:** bincode 2 (or 3) is the go-to binary serde format.
  **Correction:** bincode is unmaintained (RUSTSEC-2025-0141); 3.0.0 is
  a compile_error! stub. Use postcard 1.x, or rmp-serde, which
  matrix-sdk already uses. (source: advisory-db; docs.rs bincode 3.0.0
  source)
- **Belief:** reqwest uses native-tls by default, enable rustls via the
  'rustls-tls' feature, and .query()/.form() are always available.
  **Correction:** In reqwest 0.13, rustls with aws-lc-rs and
  rustls-platform-verifier is the default. The feature is named 'rustls'
  ('rustls-no-provider' to pick another provider), and query/form are
  opt-in crate features. (source: reqwest CHANGELOG v0.13.0)
- **Belief:** ring is the default rustls crypto provider and was
  declared unmaintained. **Correction:** aws-lc-rs is the default
  provider for rustls 0.23, reqwest 0.13 and matrix-sdk 0.20. The ring
  unmaintained advisory was withdrawn, and the rustls team provides
  security-only maintenance. On Windows, aws-lc-rs needs NASM unless
  prebuilt-nasm is used. (source: advisory-db RUSTSEC-2025-0007
  (withdrawn); aws-lc-rs Windows requirements page)
- **Belief:** toml is pre-1.0 (0.8/0.9) and winnow is 0.6/0.7.
  **Correction:** toml is 1.2.3 (1.0 on 2026-02-11) and winnow is 1.0.5
  (1.0 on 2026-03-17, with new parser/ascii/binary features). (source:
  toml and winnow CHANGELOGs)
- **Belief:** proc-macro-error2 is the maintained fork to use for macro
  diagnostics. **Correction:** proc-macro-error2 is unmaintained
  (RUSTSEC-2026-0173). Use syn::Error::into_compile_error, or manyhow.
  (source: advisory-db crates/proc-macro-error2)
- **Belief:** RustCrypto AEAD code uses AeadInPlace, GenericArray and
  Aead::generate_nonce(&mut OsRng). **Correction:** aead 0.6 uses
  AeadInOut and hybrid-array, and the nonce-generation APIs were removed
  in favour of the Generate trait. chacha20poly1305 is 0.11 and argon2
  0.6 (the simple feature is renamed password-hash). (source: RustCrypto
  aead/chacha20poly1305/argon2 CHANGELOGs)
- **Belief:** Use parking_lot instead of std Mutex for performance;
  once_cell/lazy_static for statics; atty for TTY detection; paste for
  ident concatenation; backoff for retries. **Correction:** Use std
  Mutex/RwLock (parking_lot 0.13 needs MSRV 1.95 and GPUI pulls 0.12),
  std LazyLock/OnceLock, std::io::IsTerminal, pastey (paste is
  RUSTSEC-2024-0436) and backon (backoff is RUSTSEC-2025-0012). (source:
  parking_lot CHANGELOG; advisory-db)
- **Belief:** serde_yml (or serde_yaml) is the YAML serde crate.
  **Correction:** serde_yaml is deprecated and serde_yml is unsound and
  unmaintained (RUSTSEC-2025-0068). Use serde-saphyr 2.x. (source:
  advisory-db; crates.io serde_yaml 0.9.34+deprecated)
- **Belief:** humantime is the way to parse or format human durations.
  **Correction:** humantime is flagged unmaintained (RUSTSEC-2026-0542).
  Use jiff's friendly duration format (Span/SignedDuration and
  jiff::fmt::friendly). (source: advisory-db)
- **Belief:** Any tokio 1.x or anyhow 1.x is fine. **Correction:**
  Floors from recent advisories: tokio 1.54.0 has a use-after-free in
  Interval (use >=1.54.1); anyhow <1.0.103 has an unsound downcast_mut;
  url <2.5.9, rustls <0.23.46 and bytes <1.11.1 are also affected.
  (source: advisory-db RUSTSEC-2026-0384, -0190, -0592, -0346..0349,
  -0007)
- **Belief:** Pull in the assert_matches, cfg-if or scopeguard crates.
  **Correction:** std provides assert_matches! (1.96), cfg_select!
  (1.95) and core::mem::DropGuard (1.100). The Allocator API is also
  stable as of 1.100. (source: rust-lang/rust RELEASES.md)
