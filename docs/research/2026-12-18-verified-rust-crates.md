# Research: formally verified Rust crates and projects kyubi could depend on or learn from (2026-12-18)

> Research record made on 2026-12-18 by a research agent, for the TODO
> item "Audit the dependencies against a written acceptance rule". It is
> kept as frozen evidence and is not maintained: where it and the design
> docs disagree, the design docs decide. It proposes nothing on its own.
> Its subject is verified *code*, not verifiers: the verifiers
> themselves (Verus, Kani, Creusot, hax, Aeneas, Prusti, Flux, VeriFast)
> were compared in [rust-verifiers.md](rust-verifiers.md) (2026-12-09)
> and are not evaluated again here. The companion record
> [2026-12-18-dependency-audit.md](2026-12-18-dependency-audit.md) sorts
> kyubi's locked crates by the proposed acceptance rule
> ([dependencies.md](../dependencies.md#acceptance-rule)). The agent
> that coordinated both records checked four of the claims below again
> in the locked source and the crates.io API on the same day: the
> curve25519-dalek 5.1.0 changelog line and README paragraph, the
> `vest_lib` 0.2.4 vstd pin, and the `libcrux-chacha20poly1305` version
> and downloads.

Labels: **[V]** read today (2026-12-18) in a primary source, the
crates.io or GitHub API, or the locked source in the cargo registry;
**[S]** from a search snippet or README excerpt returned by search, not
otherwise checked; **[I]** inferred. "Verified" below means what each
project's own tool proves; per kyubi's glossary only Verus proofs are
*verified* for kyubi's own code, so other tools' results are described
as "proved with <tool>".

## Summary

1. **curve25519-dalek, already locked at 5.1.0 in both workspaces, now
   carries proofs, but not of the code kyubi runs by default.** The
   5.1.0 changelog (2026-11-29) lists "Add Lean verification of the
   `serial` backend" (PR #927, Aeneas → Lean, merged 2026-11-24), and
   its README cites a Verus proof of 280 functions of Signal's fork
   *4.1.3*, serial u64 backend only (VeriLib certificate 5132,
   2026-04-15). On x86_64 the crate builds the `simd` backend by default
   and falls back to `serial` at run time; the proofs cover only
   `serial`. [V] (locked README, CHANGELOG, build.rs; PR page)
2. **fiat-crypto 0.3.0 is in both lockfiles but is never compiled**: it
   is a dependency of curve25519-dalek only under
   `cfg(curve25519_dalek_backend = "fiat")`, which kyubi does not set.
   [V] (locked Cargo.toml of curve25519-dalek 5.1.0)
3. **aws-lc-rs (rustls's provider in both workspaces) has proofs
   underneath, with platform gaps.** AWS-LC proves SHA-384/512,
   HMAC-SHA-384, AES-KW(P)-256 and AES-GCM-256 with SAW on named x86-64
   CPUs, and imports s2n-bignum assembly proved in HOL Light (X25519,
   Ed25519, P-256/384/521, RSA Montgomery multiply) plus mlkem-native
   (CBMC memory safety, HOL Light for assembly). In the locked
   `aws-lc-sys` 0.47.0, AWS-LC's CMake builds s2n-bignum only
   `... AND UNIX`, so a Windows x86-64 kyubi build does not run the HOL
   Light-proved assembly (it uses AWS-LC's fiat-crypto C field
   arithmetic instead). [V] (locked source) / [S] (AWS-LC README tables)
4. **libcrux is the verified-crypto family most likely to matter later**,
   and the only one that fits a *direct* kyubi dependency today:
   kyubi-matrix uses `chacha20poly1305` 0.11.0 directly, and
   `libcrux-chacha20poly1305` 0.0.12 (2026-12-09, Apache-2.0, 4.0M
   downloads) is HACL*-derived Rust (F* proofs of memory safety,
   functional correctness, secret independence on the F* side). All
   libcrux crates are pre-release (< 0.1) and the README asks production
   users to contact the maintainers. The repository moved from
   `cryspen/libcrux` to `celabshq/libcrux` (GitHub redirect) and hax to
   `pereq-dev/hax`. [V] (crates.io, GitHub API) / [S] (README)
5. **Vest (Verus-verified binary parser/serialiser combinators) is the
   closest Verus project to kyubi-socks**: `vest_lib` 0.2.4 (2026-11-25,
   MIT) pins `vstd = 0.0.0-2026-11-22-0344`, the exact vstd kyubi pins,
   and proves memory/arithmetic safety, panic freedom, termination and
   parser/serialiser round-trip properties (USENIX Security 2025). It
   cannot be a dependency of kyubi-socks or kyubi-core without a
   D-record, because both manifests say "vstd and nothing else"; it is a
   technique source and a possible future dependency. [V]
6. **Several new Verus-verified crates on crates.io cover formats kyubi
   parses** (JSON, URL, PNG, JPEG, GIF, WebP, zstd, regex, UTF-8), but
   none meets a maturity bar: the `verilith-*` family (all 0.1.0,
   published 2026-11-27, 8–450 downloads, one-star repository whose
   commits are by an AI agent account, README still saying "not on
   crates.io yet"). Treat them as technique sources (per-crate trust
   ledgers, work meters, specs written from the standard) and revisit
   later. [V]
7. **vstd has 117 reverse-dependency versions on crates.io** (as of
   2026-12-18), almost all from 2026; most are small single-author
   crates. Depending on vstd does not by itself mean the crate is
   verified. Exceptions with real use: `regorus` (Microsoft, 12.8M
   downloads), `smoothutf8` (4.1M downloads via `buffa` protobuf;
   Verus + RefinedRust proof of UTF-8 validation, optional `verus`
   feature). [V]
8. **Verified Rust cryptography in production is now real**: Microsoft
   SymCrypt's Rust SHA-3 and ML-KEM are proved in Lean via Aeneas
   (merged to SymCrypt main 2026-06-04; Microsoft Research blog
   2026-07-13), and AWS uses Verus for its IAM authorization engine
   (Amazon Science, 2026-12-10). Neither ships as a Rust crate kyubi
   could use (`symcrypt`/`rustls-symcrypt` wrap the C library). [S]/[V]
9. **Matrix and Tor protocols have mechanised analyses but no verified
   implementations.** Olm/Megolm: Verifpal/ProVerif models ("The Matrix
   Reloaded", arXiv 2408.12743, 2024) and a pen-and-paper computational
   proof (IEEE S&P 2024). vodozemac's only located assessment is the
   Least Authority audit of 2022-03-30, which is an audit, not a proof.
   Tor's ntor handshake has an EasyCrypt proof (ePrint 2026/884; LNCS,
   2026-12-03); nothing found proves arti's code. [S]
10. **Kani-checked crates already in kyubi's tree**: `zerocopy` 0.8.64
    runs ~95 Kani harnesses in CI and is starting Lean proofs; the Rust
    std verification challenge has resolved 10 of its first 29
    challenges (transmute, raw-pointer arithmetic, LinkedList, NonNull,
    Duration, numeric primitives, NonZero, primitive conversions, SIMD
    intrinsic models, RawVec), with many open challenge PRs dated
    2026-12-14; `str` UTF-8 validation is not a resolved challenge. [S]
11. **No verified crate was found** for SQLite-equivalent storage usable
    by a desktop client (Verus persistent-memory stores need PM hardware
    semantics), tiling layout, Unicode segmentation or normalisation,
    HTTP/2 (only `verilith-h2`, 0.1.0), or the image decoders kyubi
    uses. [I] from the searches listed

## Scope, method and retrieval limits

- Date of all reads: 2026-12-18. Crate facts from
  `https://crates.io/api/v1/crates/<name>` (newest version, date of
  newest version, licence, downloads) and `.../reverse_dependencies` for
  `vstd`; repository activity from the unauthenticated GitHub API
  (`pushed_at`). Locked facts from `Cargo.lock`, `tor/Cargo.lock` and
  the cargo registry sources of curve25519-dalek 5.1.0 and aws-lc-sys
  0.47.0.
- Discovery with Exa (search and page reads) and Brave (exact
  identifiers). Machine Library was not used; papers are cited by DOI,
  arXiv or ePrint landing pages read through search, not full text.
- Nothing was built, installed or run. No proof was re-checked: every
  "proves" below is the project's claim.
- Not reached or not checked: the `cryspen/hacl-rs` repository (404);
  `aws/aws-lc-verification` (404; the project is
  `awslabs/aws-lc-verification`, read through search excerpts); `cborrs`
  is not on crates.io; the libcrux per-crate verification notes were not
  read individually; the verilith per-crate READMEs and TRUST-LEDGER
  were not read; the verify-rust-std challenge table was read from a
  README excerpt, not the live tracking issues.
- Licence mismatches noted where crates.io and the repository disagree
  (`wind-socks`: crates.io MPL-2.0, repository AGPL-3.0; `verilith-*`:
  crates.io MIT OR Apache-2.0, repository Apache-2.0).

## 1. Verified cryptography

| Project / crate | What is verified, tool | Status (version, date) | Licence | Relevance to kyubi |
|---|---|---|---|---|
| libcrux (`libcrux` re-exporter) | Mix: HACL*-extracted Rust (proved in F*) and Rust proved via hax → F* (panic freedom, functional correctness, secret independence where badged) [S] | 0.0.9, 2026-12-17; repo `celabshq/libcrux` pushed 2026-12-17 [V] | Apache-2.0 [V] | Upstream recommends sub-crates, not this one [S]. No direct use. |
| `libcrux-ml-kem` | hax/F*: per-module status table; generic `ind_cpa` 0/21 panic-free, portable arithmetic/NTT/serialize complete, Neon 0/… [S] (status file) | 0.0.13, 2026-12-09; 6.3M downloads [V] | Apache-2.0 [V] | Not needed: kyubi has no direct ML-KEM use; rustls PQ hybrid comes from aws-lc-rs. Used by libsignal's SPQR [S]. |
| `libcrux-ml-dsa` | hax/F* (partial) [S] | 0.0.13, 2026-12-09 [V] | Apache-2.0 | No fit. |
| `libcrux-sha3` | HACL*-derived / hax [S] | 0.0.13, 2026-12-09; 7.0M downloads [V] | Apache-2.0 | tor/ uses RustCrypto `sha3` 0.12.0 via arti; not swappable without forking arti [I]. |
| `libcrux-sha2` | HACL*-derived Rust [S] | 0.0.11, 2026-12-09 [V] | Apache-2.0 | kyubi uses `sha2` 0.11.1 directly only in `kyubi-e2e` (tests); low value [V]/[I]. |
| `libcrux-chacha20poly1305` | HACL*-derived Rust; F* proofs of memory safety, functional correctness, secret independence; top-level Rust API may not be proved [S] | 0.0.12, 2026-12-09; 4.0M downloads [V] | Apache-2.0 | **Candidate**: kyubi-matrix depends on `chacha20poly1305` 0.11.0 directly [V]. Pre-release status is the blocker. |
| `libcrux-poly1305` | HACL*-derived [S] | 0.0.9, 2026-12-09 [V] | Apache-2.0 | Comes with the above. |
| `libcrux-curve25519` | HACL* Curve25519 (portable C lineage, ADX/BMI2 via Vale in HACL*) [S] | 0.0.11, 2026-12-09 [V] | Apache-2.0 | x25519 is inside vodozemac/arti; not swappable [I]. |
| `libcrux-ed25519` | HACL*-derived [S] | 0.0.12, 2026-12-09 [V] | Apache-2.0 | Same: transitive only. |
| `libcrux-hkdf`, `libcrux-hmac` | HACL*-derived [S] | 0.0.11 each, 2026-12-09 [V] | Apache-2.0 | `hkdf`/`hmac` are transitive (matrix-sdk-crypto, arti) [V lockfile]. |
| `libcrux-aesgcm` | HACL* lineage [S] | 0.0.8, 2026-05-13; repo field still `cryspen/libcrux` [V] | Apache-2.0 | Not locked; no fit. |
| `libcrux-hacl-rs` | "Formally verified Rust code extracted from HACL*", helper library [V description] | 0.0.8, 2026-12-09; 4.9M downloads [V] | Apache-2.0 | Pulled in by the above. |
| `libcrux-kem` | X25519MLKEM768, X-Wing [S] | 0.0.12, 2026-12-09 [V] | Apache-2.0 | No fit. |
| `rustls-libcrux-provider` (celabshq/rustls-libcrux) | rustls provider over libcrux: TLS 1.2/1.3, ChaCha20-Poly1305 only, X25519 and X25519MLKEM768 [S] | **Not on crates.io** [V] | — | Not usable as a crates.io dependency; ChaCha-only suite would narrow homeserver compatibility [I]. |
| `hacl` (hacl-packages) | Rust bindings to HACL* C [S] | 0.0.2 stable, 0.0.3-pre.1, last 2023-07-13 [V] | Apache-2.0 | Unmaintained; no fit. |
| `hacl-star` (quininer) | Old bindings to HACL* C | 0.1.0, 2019-05-25 [V] | MIT | Abandoned; no fit. |
| HACL* (`hacl-star/hacl-star`) | F*/Low*: memory safety, functional correctness, secret independence; extracted to C (and to Rust for libcrux) [S] | pushed 2026-12-13 [V] | Apache-2.0 [V] | Source of libcrux's proofs. |
| `fiat-crypto` | Coq-generated field arithmetic (correct by construction) [S] | 0.3.0, 2025-06-04; repo pushed 2026-12-18 [V] | MIT OR Apache-2.0 OR BSD-1-Clause [V] | **Already locked** (0.3.0) via curve25519-dalek but only built with `--cfg curve25519_dalek_backend="fiat"` [V]. Note: BSD-1-Clause is not on kyubi's allow-list; the OR lets MIT/Apache be chosen [I]. |
| curve25519-dalek: Lean proofs (BAIF, `curve25519-dalek-lean-verify`) | Aeneas → Lean functional correctness of the serial u64 backend; merged upstream (PR #927, +201,809 lines, 2026-11-24) [V] | In 5.1.0 changelog (2026-11-29) [V]; lean repo pushed 2026-12-17 [V] | BSD-3-Clause (upstream) / Apache-2.0 (proof repo) [V] | **Locked 5.1.0**. Proofs do not cover `simd`/`avx512` backends that x86_64 builds by default [V build.rs, README]. Option: force `serial` via cfg (performance cost) — owner decision [I]. |
| dalek-lite (BAIF, Verus) | Verus: 1,094 functions (280 original + 814 helpers) of Signal fork 4.1.3, serial u64; field, scalar, Edwards/Montgomery/Ristretto [S] | VeriLib cert 5132, 2026-04-15 [S] | BSD-3-Clause (fork) [I] | Version gap (4.1.3 vs kyubi's 5.1.0). Technique: largest public Verus crypto proof. |
| `ed25519-dalek` 3.0.0, `x25519-dalek` 3.0.0 | No proofs found; curve25519-dalek issue #108 asks to import the proofs and verify the x25519 wrapper [S] | locked 3.0.0 [V] | BSD-3-Clause | Watch. |
| AWS-LC / `aws-lc-rs` | SAW+Cryptol (x86-64 C/asm), NSym (AArch64): SHA-384/512, HMAC-SHA-384, AES-KW(P)-256, AES-GCM-256 on named CPUs with caveats; Coq for some specs [S] | aws-lc-rs 1.20.0, 2026-12-12 (kyubi locks 1.19.0 / aws-lc-sys 0.47.0) [V] | ISC AND (Apache-2.0 OR ISC) [V] | **Kyubi's provider.** Proofs are on C/asm, not on the Rust wrapper [S]. |
| s2n-bignum | HOL Light proofs of x86-64/AArch64 assembly: X25519, Ed25519, P-256/384/521, RSA, ML-KEM/ML-DSA NTT kernels [S] | repo pushed 2026-12-16 [V] | (repo API: NOASSERTION) [V] | In aws-lc-sys 0.47.0 source, but CMake builds it only on UNIX x86-64/AArch64 [V]; not in a Windows x86-64 kyubi build [I from the gate]. |
| mlkem-native / mldsa-native | CBMC memory/type safety of C; HOL Light for assembly [S] | vendored in aws-lc-sys 0.47.0 (`ml_kem/mlkem`, `ml_dsa/mldsa`) [V] | Apache-2.0/ISC/MIT [S] | Backs rustls's X25519MLKEM768 through aws-lc-rs (`rustls-post-quantum` 0.2.4 depends on aws-lc-rs, not libcrux) [V]. |
| graviola / `rustls-graviola` | Pure-Rust crate embedding s2n-bignum HOL-Light-proved assembly (P-256/384/521, X25519, ML-KEM-768 arithmetic, Keccak-f, bignum); surrounding Rust unproved [S] | 0.4.6, 2026-12-04; 1.06M downloads; repo pushed 2026-12-07 [V] | Apache-2.0 OR ISC OR MIT-0 [V] | **Candidate rustls provider with no C toolchain**, x86-64 needs AES/AVX2/ADX/BMI2; README: "very new, exercise due caution" [S]. Would remove aws-lc-sys (C) from both workspaces if adopted [I]. |
| SymCrypt Rust (SymCRust) | Aeneas → Lean: safety, panic freedom, functional correctness of Rust SHA-3/SHAKE (1,656 Rust LOC) and ML-KEM (2,125 LOC); intrinsics axiomatised [S] | merged to SymCrypt main 2026-06-04; 103.13.0 changelog; MSR blog 2026-07-13 [S]; repo pushed 2026-12-09 [V] | MIT [V] | Not on crates.io as Rust. `symcrypt` 0.6.0 / `rustls-symcrypt` 0.3.0 (2026-12-11/13) wrap the C library [V]. No fit. |
| libsignal SPQR (`SparsePostQuantumRatchet`) | Uses libcrux ML-KEM; protocol modelled/proved with hax-based tooling [S] | repo pushed 2026-12-18 [V] | AGPL-3.0 [V] | No fit (Signal protocol). Technique: hax + ProVerif on Rust protocol code. |
| Bert13 (CCS 2025) | hax: F* functional correctness + ProVerif/SSProve security of a post-quantum TLS 1.3 in Rust [S] | paper 2025-11-22 [S] | — | Technique only. |
| OwlC (`secure-foundations/owl`) | Owl protocol proofs compiled to Verus-verified Rust (WireGuard, HPKE; 14 toy protocols) [S] | USENIX Security 2025; README tested with Verus 0.2026.09.06 / Rust 1.98.0 [S] | (not checked) | Technique: generated Verus code; relevant if kyubi ever verifies a protocol layer. |
| EverCrypt / HACL* via EverParse COSE | F* | — | Apache-2.0 | No fit. |

## 2. Verus-verified libraries and projects

| Project / crate | What is verified, tool | Status (version, date) | Licence | Relevance to kyubi |
|---|---|---|---|---|
| `vstd` | Verus's standard library: specs and lemmas, `assume_specification`s for std, verified ghost/permission APIs [I] | newest 0.0.0-2026-12-13-1030 (2026-12-13); kyubi pins 0.0.0-2026-11-22-0344 [V] | MIT [V] | Already kyubi-core's and kyubi-socks's only dependency. |
| `verus_builtin`, `verus_builtin_macros` | Verus support crates | 0.0.0-2026-12-13-1030 [V] | MIT | Already transitive. |
| `vest_lib` / `vest` (secure-foundations) | Verus: parser/serialiser combinators; memory/arithmetic safety, panic freedom, termination, round-trip and security properties; DSL and ASN.1 front ends *not* verified [V] | 0.2.4, 2026-11-25; repo pushed 2026-12-11; 119 stars [V]. Pins `vstd =0.0.0-2026-11-22-0344` [V] | MIT [V] | **Closest fit for kyubi-socks** (same vstd pin). Blocked by kyubi-socks's "vstd and nothing else" rule; needs a D-record [V manifest]. Technique source for any verified binary parser (media sniffing, SOCKS). |
| Verdict (`verdict`) | Verus: end-to-end X.509 chain validation with Chrome/Firefox/OpenSSL policy models; verified X.509/ASN.1 parsers (`verdict-parser`); crypto from AWS-LC or libcrux [V] | crates.io 0.1.0, 2025-06-29, 508 downloads; repo pushed 2025-11-19 [V] | Apache-2.0 [V] | Could in principle replace webpki path validation; dormant for a year and not integrated with rustls. No fit now. |
| verified-memory-allocator (mimalloc port) | Verus concurrent allocator [S] | repo pushed 2026-12-15 [V] | NOASSERTION in API [V] | No fit (kyubi uses the system allocator) [I]. |
| verified-ironkv | Verus port of IronFleet's sharded KV store [V description] | pushed 2026-12-01 [V] | MIT [V] | No fit. Technique: refinement to a protocol spec. |
| PoWER / verified-storage (Microsoft) | Verus: crash consistency and corruption detection of persistent-memory logs and a KV store (OSDI 2025) [S] | pushed 2026-12-11 [V] | MIT [V] | No fit for SQLite replacement: targets persistent memory [I]. Technique: crash-consistency specs. |
| Anvil (`anvil-verifier/anvil`) | Verus: liveness of Kubernetes controllers (OSDI 2024 best paper) [S] | pushed 2026-12-18 [V] | NOASSERTION [V] | No fit. `verus_temporal_logic` 0.1.1 (2026-12-04) is its TLA embedding [V]; technique for liveness of shell retry loops. |
| VeriSMo (Microsoft) | Verus: security module for AMD SEV-SNP confidential VMs (OSDI 2024 best paper) [S] | pushed 2026-12-09 [V] | MIT [V] | No fit. |
| Atmosphere | Verus: verified microkernel (SOSP 2025) [S] | — | — | No fit. |
| Asterinas `vostd` (+ CortenMM) | Verus: OSTD page tables and memory management (CortenMM, SOSP 2025 best paper) [S] | vostd pushed 2026-12-18 [V] | MPL-2.0 [V] | No fit. |
| Verus page-table / NR library / TLSF (`rlsf`) ports | Verus [S] (Verus projects page) | `rlsf` 0.2.3 itself is unverified upstream [V] | — | No fit. |
| AWS IAM authorization engine | Verus proofs of engine decisions, request-context builder, abstract interpreter (Amazon Science 2026-12-10) [S] | closed source [S] | — | Technique evidence: Verus at production scale, < 2 proof lines per exec line [S]. |
| `regorus` (Microsoft Rego interpreter) | Depends on vstd (scope of proofs not checked) [V dep] | 0.10.2 stable, newest 0.15.0 2026-11-09 per rdeps; 12.8M downloads [V] | MIT AND Apache-2.0 AND BSD-3-Clause [V] | No fit. |
| `smoothutf8` | Verus functional correctness of UTF-8 validation against Unicode §3.9 Table 3-7 (84 verified); RefinedRust (Rocq) proof of the 4 unsafe load bodies; trusted base 5 `external_body` items [V] | 0.2.3, 2026-06-29; 4.1M downloads, 5 reverse deps (`buffa`, …); 0-star repo, single maintainer [V] | Apache-2.0 [V] | kyubi does not validate UTF-8 by hand. Technique: compile-time pinning of a lookup table to its spec fn; second tool for unsafe leaves. |
| `verilith-*` (25+ crates: json, url, http, h2, h3, hpack, png, jpeg, gif, webp, tiff, zlib, zstd, brotli, lz4, regex, text, x509, tls, sha2, aes, dns, …) | Verus: conformance to specs written from RFCs/WHATWG, no panics/overflow, termination, round-trips, some work bounds; trusted base listed per crate (TRUST-LEDGER) [V README] | all 0.1.0, published 2026-11-27; 8–450 downloads; repo 1 star, created 2026-11-21, commits by an AI agent account [V] | crates.io MIT OR Apache-2.0; repo Apache-2.0 [V] | Coverage matches kyubi's serde_json, url, image decoders, zstd, regex — **but fails any maturity threshold** (age < 1 month, one maintainer, no reviews). Watch; technique source (trust ledger in CI; work meter). Pins vstd 2026-11-22 like kyubi [V `verilith-json`]. |
| `wind-socks` (rust-proxy/wind) | Verus `ensures` on SOCKS5 UDP datagram parse/serialise and a source-address classifier [V, crate source] | 0.5.0, 2026-12-18; 765 downloads; repo 4 stars [V]. Pins vstd 2026-11-22 [V] | crates.io MPL-2.0 vs repo AGPL-3.0 [V] | Only other Verus SOCKS code found. No fit (pulls the `wind-*` proxy stack); compare specs with kyubi-socks. |
| `t4-verified`, `bbtree` | Verus specs for a storage model / B-tree [V description] | 0.1.9 (2026-09-01); 0.2.2 (2026-11-16) [V] | Apache-2.0; MIT OR Apache-2.0 | No fit. |
| `semi-persistent-containers-verus`, `verified-graphs` | Verus data structures / graph theory [V description] | 0.3.0 (2026-08-28); 0.1.1 (2026-01-28) [V] | Apache-2.0; MIT | No fit. |
| `bones-verified`, `unbill-*-verified`, `httpd-rs-verified`, `opentide-*` (EUPL-1.2), others | vstd dependents of unchecked scope [V list] | 2026 releases, mostly < 1,000 downloads [V] | various (EUPL-1.2 is not on kyubi's allow-list) [V]/[I] | No fit. |

## 3. Verified parsers and serialisers beyond Verus

| Project / crate | What is verified, tool | Status (version, date) | Licence | Relevance to kyubi |
|---|---|---|---|---|
| EverParse (LowParse, 3D, QuackyDucky) | F*/Low*/Pulse: memory-safe, functionally correct zero-copy parsers; output is C [S] | repo pushed 2026-12-17 [V] | Apache-2.0 [V] | No fit (C output). |
| EverCBOR `cborrs` | F*/Pulse → Rust via KaRaMeL: deterministic CBOR (no floats), functional correctness, no panics, no heap allocation; hand-written Rust glue [S] | not on crates.io [V]; in the EverParse repo [S] | Apache-2.0 | No fit (kyubi does not use CBOR) [I]. |
| EverCDDL (`--rust`) | Generates verified Rust parsers from CDDL [S] | experimental [S] | Apache-2.0 | No fit. |
| Vest-CBOR, `vest_asn1` | Verus (see §2) | in vest repo [V] | MIT | No fit now. |
| verify-rust-std challenges | Kani, VeriFast, Flux, ESBMC, KMIR on `core`/`alloc` UB freedom; resolved: 1, 3, 5, 6, 9, 11, 12, 14, 15, 19 (and 31 marked "Accepted Solution"); open include `str` iter (22), `String` (10), slices (17, 18), Vec (23, 24), float-to-decimal (28) [S] | repo pushed 2026-12-17; many challenge PRs 2026-12-14 [V]/[S] | NOASSERTION in API (Rust's MIT/Apache) [V] | Background assurance for std kyubi trusts; `str::from_utf8` validation itself is assumed, not a challenge [S]. |
| `verilith-json`, `verilith-url` | Verus; RFC 8259 / WHATWG URL [V] | 0.1.0, 2026-11-27 [V] | MIT OR Apache-2.0 | See §2: too young. |
| serde_json, url/idna, httparse, h2 | No proofs found [I] | locked 1.0.157 / 2.5.9 / 1.10.1 [V] | — | Gaps. |

## 4. Crates checked by other tools (Kani, Creusot, Prusti, Aeneas, hax, Flux, RefinedRust)

| Project / crate | What is verified, tool | Status (version, date) | Licence | Relevance to kyubi |
|---|---|---|---|---|
| `zerocopy` | Kani: ~95 bounded harnesses in CI (layout, byteorder, byte slices); Lean ("Anneal") proofs of unmodified `src/` starting [S] | locked 0.8.64 [V]; Kani 0.68.0 pin (PR #3729) [S] | BSD-2-Clause OR Apache-2.0 OR MIT [I] | **Already locked** in both workspaces. Kani harnesses are checks, not an audit: under the proposed acceptance rule its class comes from cargo-vet and its other signals [I]. |
| `s2n-quic` | Kani via Bolero harnesses (30+), run in CI [S] | 1.93.0, 2026-12-11 [V] | Apache-2.0 [V] | Not a dependency. Technique: same harness as fuzz test and Kani proof. |
| Firecracker, hifitime, Cedar | Kani harnesses in CI (Kani paper, arXiv 2607.01504) [S] | — | — | Not dependencies. |
| curve25519-dalek (Aeneas/Lean) | see §1 | 5.1.0 [V] | BSD-3-Clause | Locked. |
| SymCrypt Rust (Aeneas/Lean) | see §1 | — | MIT | No fit. |
| libcrux, Bert13, SPQR (hax) | see §1 | — | Apache-2.0 / AGPL-3.0 | See §1. |
| `creusot-std` (was `creusot-contracts`) | Creusot specifications of std types used by Creusot proofs [S] | 0.16.0, 2026-12-02; `creusot-contracts` 0.8.0 last 2025-12-09 [V] | LGPL-2.1-or-later [V] | No fit (kyubi uses Verus). |
| CreuSAT | Creusot: verified CDCL SAT solver [V description] | repo pushed 2026-08-20 [V] | MIT [V] | No fit. |
| TickTock / Tock + Flux | Flux: process isolation for ARMv7-M and three RISC-V platforms (SOSP 2025); upstream Tock merged Flux specs for `ring_buffer.rs` (2026-02-05: 22 of 1,057 functions checked) [S] | — | Apache-2.0/MIT (Tock) [I] | No fit. Technique only. |
| RefinedRust | Rocq/Iris foundational proofs incl. unsafe: Rustonomicon Vec, ACE security-monitor page allocator (OOPSLA 2026) [S]; used by `smoothutf8` for 4 load functions [V] | — | — | Technique: second tool for unsafe leaves. |
| Prusti | No notable verified published crates found [I] | `prusti-contracts` 0.3.7, 2026-11-23 [V] | MPL-2.0 | No fit. |
| `kani-verifier`, `hax-lib` | tools (see rust-verifiers record) | 0.68.0 (2026-09-16); 0.5.1 (2026-12-16) [V] | MIT OR Apache-2.0; Apache-2.0 | — |

## 5. Matrix, SOCKS, Tor, layout, Unicode, storage

| Area | Verified work found | Status | Licence | Relevance to kyubi |
|---|---|---|---|---|
| Olm/Megolm (protocol) | "The Matrix Reloaded": Verifpal models of Olm, Megolm and composition (one HTML revision says ProVerif); forward secrecy, PCS, signed vs unsigned pre-keys [S] | arXiv 2408.12743, 2024-08-22 [S] | — | Protocol-level only; kyubi does not implement Olm. |
| Matrix core (protocol) | Albrecht, Dowling, Jones: computational proof (pen and paper) of Olm/Megolm/cross-signing in a new DOGM model [S] | IEEE S&P 2024 [S] | — | Background. |
| Matrix (protocol) | Li, Wang: ProVerif models; claims MITM/impersonation/cloning findings [S] | SSRN 2025-11-07; Array 2026-11-11 [S] | — | Unreviewed claims; read before citing. |
| vodozemac (implementation) | **Audit, not proof**: Least Authority, final report 2022-03-30 (issues on OTK removal, Megolm initial ratchet, 64-bit MAC truncation) [S] | vodozemac 0.12.0, 2026-12-02 (kyubi locks 0.11.2) [V] | Apache-2.0 [V] | No verified Olm/Megolm implementation exists [I]. |
| SOCKS5 | kyubi-socks (own, Verus); `wind-socks` UDP frames (Verus) [V]; Vest examples (none SOCKS) [I] | — | — | kyubi-socks is ahead of what is published. |
| Tor ntor handshake | EasyCrypt computational proof with forward secrecy (Dupressoir, Gjøsteen, Low, Mylog) [S]; earlier Tamarin/CryptoVerif models cited there [S] | ePrint 2026/884 (2026-05-05); LNCS 2026-12-03 [S] | — | Protocol only; nothing proves arti's Rust [I]. |
| Tor onion encryption | Proposal 261 relay crypto analysed (pen and paper, Eurocrypt 2018) [S] | — | — | Background. |
| Tiling/layout | none found [I] | — | — | kyubi-core's own Verus layout proofs are ahead. |
| Unicode segmentation/normalisation | none found; `verilith-text` (UTF-8, base64/hex) [V description] | — | — | Gap. |
| SQLite-equivalent storage | PoWER/verified-storage (persistent memory), `t4-verified` (storage model) [V] | — | MIT / Apache-2.0 | No fit for libsqlite3-sys. |

## Candidates for kyubi

**Could replace a current dependency (subject to the acceptance rule):**

- `chacha20poly1305` 0.11.0 (direct, kyubi-matrix) →
  `libcrux-chacha20poly1305` 0.0.12: HACL*-proved algorithm, Apache-2.0,
  4.0M downloads, active (2026-12-09). Blocker: pre-release (< 0.1),
  maintainers ask production users to contact them. [V]/[S]
- `aws-lc-rs` (C via aws-lc-sys) as the rustls provider →
  `rustls-graviola` 0.4.6: pure Rust plus s2n-bignum proved assembly, no
  C toolchain, active (2026-12-04), Apache-2.0 OR ISC OR MIT-0.
  Trade-offs: "very new", x86-64 CPU feature floor, only part proved,
  loses AWS-LC's SAW-proved AES-GCM/SHA. Would remove a C dependency
  from both workspaces only if arti and matrix-sdk do not also pull
  aws-lc-rs. [S]/[I]
- curve25519-dalek backend choice: build with
  `--cfg curve25519_dalek_backend="serial"` to run only the Lean-proved
  backend (or `"fiat"` for fiat-crypto field arithmetic). Costs speed;
  affects every crate using curve25519-dalek. A question for the owner,
  not a replacement. [I]

**Could serve kyubi-core or kyubi-socks:**

- `vest_lib` 0.2.4 (same vstd pin as kyubi): combinators for
  kyubi-socks's byte-level parsing, or a future verified media sniffer.
  Requires a D-record amending "vstd and nothing else". [V]
- None of the verilith or other vstd-dependent crates meets maturity
  thresholds today. [V]

**Technique only:**

- smoothutf8: compile-time check pinning a 256-entry table to its
  `spec fn`; RefinedRust for the unsafe leaves Verus trusts. [V]
- verilith: generated TRUST-LEDGER per crate, enforced in CI; work meter
  ticked by every loop. [V]
- Vest/Verdict: verified parser combinators and policy-as-spec. [V]
- s2n-quic: one Bolero harness as fuzz test and Kani proof. [S]
- SymCrypt/AWS IAM: agent-written proofs checked by a kernel or SMT,
  with human review limited to specs and trust assumptions. [S]
- OwlC: protocol proofs compiled to Verus code. [S]
- Anvil `verus_temporal_logic`: liveness specs for retry loops. [V]

**No fit:** verified allocators, kernels, page tables, KV stores,
persistent-memory storage, CreuSAT, EverParse C/CBOR, SymCrypt Rust (not
published as a crate), `hacl`/`hacl-star` (unmaintained),
`rustls-libcrux-provider` (not on crates.io), Verdict (dormant), Matrix
and Tor protocol models (no implementation proofs).

## Sources

All read 2026-12-18.

1. crates.io API, `https://crates.io/api/v1/crates/<name>` for: libcrux,
   libcrux-ml-kem, libcrux-ml-dsa, libcrux-sha3, libcrux-sha2,
   libcrux-chacha20poly1305, libcrux-poly1305, libcrux-curve25519,
   libcrux-ed25519, libcrux-hkdf, libcrux-hmac, libcrux-aesgcm,
   libcrux-hacl-rs, libcrux-hacl, libcrux-kem, hacl, hacl-star,
   fiat-crypto, rustls-post-quantum (and its 0.2.4 dependencies),
   graviola, rustls-graviola, symcrypt, rustls-symcrypt, vstd,
   verus_builtin, verus_builtin_macros, vest, vest_lib (0.2.4
   dependencies), verdict, s2n-quic, aws-lc-rs, creusot-contracts,
   creusot-std, kani-verifier, hax-lib, prusti-contracts,
   curve25519-dalek, vodozemac, smoothutf8 (deps, reverse deps),
   verilith-core, verilith-url, verilith-json (deps), wind-socks (deps),
   regorus, duvet-coverage, bbtree, t4-verified, verified-graphs,
   semi-persistent-containers-verus, verus_temporal_logic,
   httpd-rs-verified, rlsf. Not found: hacl-rs, flux-rs, everparse,
   cborrs, rustls-libcrux-provider, libcrux-provider.
2. `https://crates.io/api/v1/crates/vstd/reverse_dependencies` (pages
   1–2; total 117)
3. GitHub API `https://api.github.com/repos/<owner>/<repo>` for the 30
   repositories named in the tables
4. <https://github.com/cryspen/libcrux/blob/main/Readme.md> (now
   celabshq/libcrux)
5. <https://github.com/cryspen/libcrux/blob/main/libcrux-ml-kem/proofs/verification_status.md>
6. <https://github.com/cryspen/libcrux/blob/main/Architecture.md>
7. <https://github.com/cryspen/rustls-libcrux/blob/main/Readme.md>
8. <https://pereq.eu/blog/ml-kem-verification/> (2024-01-30) and
   <https://pereq.eu/blog/signal-spqr-verification/> (2025-10-02)
9. <https://github.com/dalek-cryptography/curve25519-dalek/pull/927>
10. Locked source: curve25519-dalek 5.1.0 `CHANGELOG.md`, `README.md`,
    `Cargo.toml`, `build.rs` (cargo registry)
11. <https://verilib.org/cert/5132> and
    <https://github.com/Beneficial-AI-Foundation/dalek-lite/blob/main/README.md>
12. <https://www.beneficialaifoundation.org/blog/curve-dalek>
    (2026-04-20)
13. <https://github.com/Beneficial-AI-Foundation/curve25519-dalek-lean-verify/blob/master/status.csv>
14. <https://github.com/awslabs/aws-lc-verification> (README excerpt)
    and PR #183 (2026-02-20)
15. <https://github.com/aws/aws-lc> (README, formal verification
    section)
16. Locked source: aws-lc-sys 0.47.0
    `aws-lc/crypto/fipsmodule/CMakeLists.txt` lines 211–226,
    `third_party/fiat`, `crypto/fipsmodule/ml_kem/mlkem`,
    `builder/cc_builder/`
17. <https://aws.amazon.com/blogs/security/make-post-quantum-cryptography-updates-routine-with-aws-lc/>
    (2026-11-26)
18. <https://www.amazon.science/blog/formal-verification-makes-rsa-faster-and-faster-to-deploy>
    (2024-08-08)
19. <https://github.com/ctz/graviola/> (README)
20. <https://www.microsoft.com/en-us/research/blog/verifying-rust-cryptography-in-symcrypt-from-standards-to-code/>
    (2026-07-13)
21. <https://github.com/microsoft/SymCrypt/blob/feature/verifiedcrypto/README-VERIFIEDCRYPTO.md>
    and commit 58c23270 (2026-06-04)
22. <https://www.microsoft.com/en-us/research/publication/scaling-verification-of-cryptographic-software-with-aeneas-rust-and-lean/>
    (2026-09)
23. <https://github.com/secure-foundations/vest> (README)
24. <https://github.com/secure-foundations/verdict> (README)
25. <https://verus-lang.github.io/verus/publications-and-projects/>
26. <https://www.amazon.science/blog/formally-verifying-authorization-decisions-with-verus>
    (2026-12-10)
27. <https://www.amazon.science/blog/developing-provably-correct-rust-code-with-verus>
    (2026-08-31)
28. <https://github.com/verilith/verilith> (README)
29. <https://github.com/iainmcgin/smooth-utf8> (README)
30. <https://github.com/rust-proxy/wind> and `wind-socks-0.5.0.crate`
    source (`src/udp/source.rs`, `src/wire/udp_frame.rs`)
31. <https://github.com/project-everest/everparse> (README),
    README-cbor.md,
    <https://project-everest.github.io/everparse/evercbor-rust/cborrs/>
32. <https://github.com/model-checking/verify-rust-std> (README
    challenge table), challenges page, issues labelled Challenge, Kani
    workflow runs
33. <https://model-checking.github.io/kani-verifier-blog/2023/05/30/how-s2n-quic-uses-kani-to-inspire-confidence.html>
    and <https://aws.github.io/s2n-quic/dev-guide/kani.html>
34. <https://arxiv.org/html/2607.01504v1> (Kani paper)
35. <https://github.com/google/zerocopy/pull/4032>, /pull/3729,
    /issues/4191
36. <https://doi.org/10.1145/3731569.3764856> (TickTock, SOSP 2025) and
    <https://github.com/tock/tock/pull/4623>
37. <https://dl.acm.org/doi/full/10.1145/3656422> (RefinedRust, PLDI
    2024) and <https://doi.org/10.1145/3839484> (OOPSLA 2026)
38. <https://dl.acm.org/doi/10.1145/3719027.3765213> (Bert13, CCS 2025)
39. <https://eprint.iacr.org/2025/1092> and
    <https://github.com/secure-foundations/owl> (OwlC)
40. <https://doi.org/10.1109/sp54263.2024.00075> (Matrix DOGM, S&P 2024)
41. <https://arxiv.org/abs/2408.12743> (The Matrix Reloaded)
42. <https://papers.ssrn.com/sol3/papers.cfm?abstract_id=5718610> and
    <https://doi.org/10.1016/j.array.2026.101444>
43. <https://leastauthority.com/static/publications/LeastAuthority-Matrix_vodozemac_Final_Audit_Report.pdf>
    (2022-03-30)
44. <https://eprint.iacr.org/2026/884> and
    <https://doi.org/10.1007/978-3-032-45169-9_20> (ntor in EasyCrypt)
45. <https://eprint.iacr.org/2018/162> (Untagging Tor)
46. Local: `Cargo.lock`, `tor/Cargo.lock`, `Cargo.toml`,
    `tor/Cargo.toml`, `crates/*/Cargo.toml`,
    `crates/kyubi-core/Cargo.toml`, `tor/kyubi-socks/Cargo.toml`
