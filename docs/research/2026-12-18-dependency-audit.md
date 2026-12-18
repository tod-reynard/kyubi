# Research: the locked crates sorted by the proposed acceptance rule (2026-12-18)

> Research record made on 2026-12-18 by a research agent, for the TODO
> item "Audit the dependencies against a written acceptance rule". It is
> kept as frozen evidence and is not maintained: where it and the design
> docs disagree, the design docs decide. The rule it applies is proposed
> in [dependencies.md](../dependencies.md#acceptance-rule) and waits on
> the owner ([Q363](../open-questions.md#for-the-user)). The companion
> record
> [2026-12-18-verified-rust-crates.md](2026-12-18-verified-rust-crates.md)
> surveys formally verified Rust crates.

Labels: **[V]** read today in a primary source (the crates.io API or
sparse index, the RustSec database, the locked source in the cargo
registry, cargo-deny or cargo-vet output, an audit report) or computed
here from those; **[S]** from a search result not otherwise checked;
**[I]** inferred.

## Summary

- **Both lockfiles, every crate.** The root `Cargo.lock` holds 1,191
  registry packages, of which 1,066 are built for some target and 125
  are locked but never built (optional dependencies no feature turns on,
  for any target); `tor/Cargo.lock` holds 528, of which 478 are built.
  Locked at commit `5f6740972` (`origin/master`, 2026-12-18) [V].

- **By class** (the rule's first match; the "not built" column is
  outside the rule) [V]:

  | Workspace | Act | Accept | Accept, audit pending | Watch | Review | Not built |
  |---|---:|---:|---:|---:|---:|---:|
  | root | 13 | 79 | 363 | 465 | 146 | 125 |
  | `tor/` | 8 | 42 | 195 | 173 | 60 | 50 |
  | root, direct only (79) | 1 | 1 | 29 | 41 | 7 | 0 |
  | `tor/`, direct only (13) | 1 | 1 | 10 | 0 | 1 | 0 |

- **No vulnerability is open in the root graph.** In `tor/` the two
  known ones stay ignored with reasons in `deny.toml` (RUSTSEC-2023-0071
  in `rsa`, RUSTSEC-2026-0459 in `libsqlite3-sys` 0.38.2) [V].

- **Four locked versions are yanked in both lockfiles**: `serde`,
  `serde_core` and `serde_derive` 1.0.229 (1.0.230 published 2026-12-08)
  and `pin-project-lite` 0.2.18. cargo-deny reports them as warnings
  only [V].

- **Ten transitive crates carry RustSec `unmaintained` advisories that
  `just deny` does not report**, because cargo-deny's default
  `unmaintained = "workspace"` fails only on direct dependencies
  ([cargo-deny advisories configuration](https://embarkstudios.github.io/cargo-deny/checks/advisories/cfg.html),
  read 2026-12-18). With `unmaintained = "all"`: in the root graph
  `chrono` (also through kyubi's direct `nom-exif`), `instant`, `paste`,
  `rustls-pemfile`, `rustybuzz`, `ttf-parser`, `zbus_names`, `zvariant`,
  `zvariant_derive`; in `tor/` `paste` and `humantime` (arti).
  `rustybuzz` and `ttf-parser` shape and parse fonts under GPUI.
  `unsound = "all"` adds nothing [V].

- **matrix-sdk is "accept, audit pending", not "accept".** It is large
  by the project path (team-owned; its locked crates hold far more than
  20,000 lines) and active, but no published third-party audit of
  matrix-sdk or matrix-sdk-crypto was found. Matrix announced one for
  matrix-sdk-crypto in 2022 as the next step after vodozemac's
  ([matrix.org, 2022-05-16](https://matrix.org/blog/2022/05/16/independent-public-audit-of-vodozemac-a-native-rust-reference-implementation-of-matrix-end-to-end-encryption/))
  [V]; searches for a published report on 2026-12-18 found none [S].
  vodozemac is in "accept" through Least Authority's audit, final report
  2022-03-30, of a 2022 revision, not of the locked 0.11.2 [V]. The rule
  as proposed accepts matrix-sdk either way; whether an audit of the
  vodozemac layer should count for the whole stack is part of Q363.

- **The same holds for the TLS stack.** rustls's Cure53 audit (2020) is
  older than the rule's five years, and no imported cargo-vet audit
  covers the locked rustls 0.23.46, aws-lc-rs 1.19.0 or aws-lc-sys
  0.47.0, so all three are "accept, audit pending" [V].

- **cargo-vet covers little of either graph.** With all nine audit sets
  of cargo-vet's registry imported, 169 root and 94 `tor/` packages pass
  `safe-to-deploy` in full (8 and 2 in part); 1,014 and 432 would need
  exemptions [V].

- **Unsafe and C are everywhere, as expected.** 658 root and 285 `tor/`
  packages have at least one unsafe site; 185 and 60 have a `links` key,
  an `extern` block or C sources; 210 and 54 are platform bindings. The
  C that is built: aws-lc-sys (1,818 C and assembly files) in both,
  SQLite through `libsqlite3-sys` in both, zstd-sys (matrix-sdk and
  arti), FreeType through `freetype-sys` (GPUI on Linux), BLAKE3's own C
  and assembly in kyubi's direct `blake3`, liblzma in `tor/`, and `ring`
  in the root graph for some targets [V].

- **The Review class among direct dependencies is short and mostly
  benign.** `blurhash` (stale since 2024-07-23, declared but not yet
  called), `eyeball` (stale, matrix-sdk's observable type), `secrecy`
  (stale, 286 lines), `tower-layer` and `tower-service` (stale interface
  crates of reqwest), `raw-window-handle` (stale but cargo-vet audited,
  GPUI's interface) and `xa11y` (small, dev-only automation) [V].

- **The Watch class holds the sensitive single-owner crates**: the media
  parsers kyubi feeds files it is about to send (`img-parts`,
  `kamadak-exif`, `nom-exif`, `lofty`, `lopdf`, `moxcms`), the keyring
  crates that hold the store keys (`keyring-core` and its three store
  crates, D14), the settings parsers (`jsonc-parser`, `yaml-edit`,
  `serde-saphyr`) and `widestring`, a 13,843-line crate with 205 unsafe
  sites that kyubi calls once [V]. The replacement candidates and audits
  that follow from this are listed in [TODO.md](../../TODO.md), smallest
  and riskiest first.

## Scope, method and limits

- **Graph.** `cargo metadata --locked --offline --format-version 1` for
  each workspace (resolves, builds nothing) gave the packages, their
  `links` keys, targets, licences and the resolved edges. A package's
  *direct* kinds come from the workspace members' edges; a transitive
  package's parents are the direct dependencies from which it is
  reachable. Parents are grouped into families (the GPUI stack, the
  matrix-sdk family with ruma and vodozemac, arti with the `tor-*`
  crates, xa11y); a crate reachable from two or more families is
  "shared". *Built* means
  `cargo tree --workspace --target all -e all --all-features` reaches it
  [V].
- **crates.io.** For each of the 1,161 distinct names: the batch API
  (`/api/v1/crates?ids[]=…`) for downloads, 90-day downloads, repository
  and newest stable version; the sparse index (`index.crates.io`) for
  every version's `pubtime` and yank flag; `/owners` and
  `/reverse_dependencies?per_page=1` one request a second. All read
  2026-12-18 between 21:25 and 22:30 UTC [V]. "Reverse deps" counts
  crates.io crates whose any version depends on the crate.
- **Source.** The locked source under the cargo registry. *Unsafe sites*
  counts `unsafe` followed by `{`, `fn`, `impl`, `trait` or `extern` in
  `.rs` files outside `tests/`, `benches/`, `examples/` and `fuzz/`;
  *lines* counts non-blank lines of those files. *C/asm files* counts
  `.c`, `.cc`, `.cpp`, `.cxx`, `.h`, `.hpp`, `.s`, `.asm`, `.m` and
  `.mm` files outside the same directories; some are test inputs or
  headers that are never compiled. A regex count is a size signal, not a
  review [V for the counts, I for what they mean].
- **Advisories.** cargo-deny 0.22.2 with kyubi's `deny.toml`, against a
  fresh clone of the RustSec advisory database at commit `d1dd20e`
  (2026-12-18 11:52 +01:00). The local cached database was 11 days old
  (commit `c3bc49d`, 2026-12-07) and gave the same result for the
  default settings. A second run set `unmaintained = "all"` and
  `unsound = "all"` in a copy of `deny.toml`. "Past" advisories are
  every non-withdrawn advisory filed against the crate name, matching
  the locked version or not [V].
- **cargo-vet.** cargo-vet 0.10.3 in a scratch copy of the tree (the
  repository has no `supply-chain/` store): `init`, the nine imports of
  cargo-vet's registry (`registry.toml` on cargo-vet's `main`, read
  2026-12-18), `regenerate imports`, `regenerate exemptions`,
  `check --output-format json`. Nothing was written to the repository
  [V].
- **Third-party audits** counted by the rule, each read in the report or
  the auditor's page: vodozemac by Least Authority (final report
  2022-03-30); rustls with ring and webpki by Cure53 (May–June 2020);
  RustCrypto's AES-GCM and ChaCha20-Poly1305 by NCC Group (report
  2020-02-12); subtle and curve25519-dalek, with a lighter look at
  x25519-dalek and ed25519-dalek, by Quarkslab (report 2019-08-06). Only
  vodozemac's is within five years. Cure53's 2025 audit for the Tor
  Project covered onionmasq, the Arti tunnel interface, not
  `arti-client` [V]. No audit of matrix-sdk or matrix-sdk-crypto was
  found [S].
- **Not done.** No crate was read for its behaviour; the classes come
  from the signals alone. `kyubi-e2e`'s and the fuzz workspace's graphs
  are part of the root and `fuzz/` lockfiles respectively; the `fuzz/`
  workspace (libfuzzer-sys) was not sorted. A crate's GitHub activity
  was not read, so a crate whose last release is old but whose
  repository is active counts as quiet or stale.
- **One threshold was adjusted while applying the rule.** With size
  measured by downloads and reverse dependencies alone, matrix-sdk (474k
  downloads in 90 days, 68 reverse dependencies), matrix-sdk-ui and
  arti-client came out *small* or *medium*, which contradicts the
  owner's example. The rule in dependencies.md therefore adds a project
  path: an organisation-run project (a team owner, or three or more
  human owners) whose locked crates from one repository hold at least
  20,000 lines of Rust is large.

## Notes on the classes

- **Act.** Yanked versions are fixed by `cargo update` within the
  declared requirements. The unmaintained transitive crates are dealt
  with through their parents: GPUI's text stack (`rustybuzz`,
  `ttf-parser`; the advisories name `harfrust` and `skrifa`), GPUI's and
  gpui-component's `instant` and `rustls-pemfile`, zbus 5's `zvariant`
  and `zbus_names` (merged into zbus 6), `chrono` (GPUI, matrix-sdk and
  kyubi's `nom-exif`), `paste` (GPUI, `image`, `lofty`, arti) and
  `humantime` (arti) [V].
- **Accept** holds the crates the imports already vouch for, such as
  `quote`, `futures`, `png` 0.17 and `objc2-foundation`, and vodozemac
  through its audit.
- **Accept, audit pending** is where the large ecosystems land:
  matrix-sdk and ruma, arti, tokio, hyper, h2, rustls, aws-lc-rs,
  RustCrypto, the dalek crates, serde_json, url. These are accepted; the
  rule asks only that the ones on a sensitive path are covered by an
  import or kyubi's own audit before a public release.
- **Watch** is mostly large single-owner crates (dtolnay's `syn`,
  `anyhow`, `thiserror`; `jiff`; `reqwest`; `libc`; the `gpui-pre`
  family, already checked per bump) and medium crates.
- **Review**, transitive: mostly small, stale helper crates in the GPUI
  stack (45 in the root graph) and arti (48 in `tor/`), many of them
  proc macros or binding crates. None is a kyubi dependency kyubi chose.

## Tables

The class column applies the rule in
[dependencies.md](../dependencies.md#acceptance-rule). "Owners" is the
number of human owners, "+team" when a GitHub team also owns the crate.
"Audited" is `yes` when cargo-vet passes the locked version at
`safe-to-deploy` from the imports, `partial` when it passes a weaker
criterion, and names a third-party audit where one exists. "(binding)"
marks a platform binding, "(proc-macro)" a procedural macro.

### Counts by class

| Workspace | Packages | act | accept | accept, audit pending | watch | review | not built | with unsafe | with FFI or C | bindings | cargo-vet covered |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| root | 1191 | 13 | 79 | 363 | 465 | 146 | 125 | 658 | 185 | 210 | 169 |
| tor | 528 | 8 | 42 | 195 | 173 | 60 | 50 | 285 | 60 | 54 | 94 |

Direct dependencies only:

| Workspace | Direct | act | accept | accept, audit pending | watch | review | not built |
|---|---:|---:|---:|---:|---:|---:|---:|
| root | 79 | 1 | 1 | 29 | 41 | 7 | 0 |
| tor | 13 | 1 | 1 | 10 | 0 | 1 | 0 |

### Direct dependencies: root

| Crate | Locked | Kind | Used by | Newest stable; last release | 90-day downloads | Reverse deps | Owners | Audited (cargo-vet; report) | Unsafe sites | FFI or C | RustSec | Class |
|---|---|---|---|---|---:|---:|---|---|---:|---|---|---|
| `accesskit` | 0.24.1 | normal | `kyubi-ui` | 0.25.2; last release 2026-10-25 | 19.7M | 533 | 2 | no | 0 | - | - | accept, audit pending |
| `anyhow` | 1.0.105 | normal | `gpui_tokio`, `kyubi`, `kyubi-automation`, `kyubi-e2e`, `kyubi-ui` | 1.0.105; last release 2026-11-23 | 369.7M | 57k | 1 | no | 102 | - | 1 past | watch |
| `apple-native-keyring-store` | 1.0.3 | normal | `kyubi-matrix` | 1.0.3; last release 2026-11-22 | 5.1M | 130 | 1 | no | 0 | - | - | watch |
| `argon2` | 0.6.0 | normal | `kyubi-matrix` | 0.6.0; last release 2026-08-27 | 42.0M | 2k | 1+team | no | 13 | - | - | accept, audit pending |
| `blake3` | 1.8.7 | normal | `kyubi`, `kyubi-matrix` | 1.8.9; last release 2026-12-01 | 81.8M | 5k | 1 | no | 231 | 26 C/asm files, 5 extern | - | watch |
| `blurhash` | 0.2.3 | normal | `kyubi-media` | 0.2.3; last release 2024-07-23 | 549k | 15 | 2+team | no | 0 | - | 1 past | review |
| `chacha20poly1305` | 0.11.0 | normal | `kyubi-matrix` | 0.11.0; last release 2026-06-28 | 60.8M | 2k | 1+team | no; NCC Group 2020 | 0 | - | - | accept, audit pending |
| `clap` | 4.6.10 | normal | `kyubi-ctl`, `kyubi-e2e` | 4.6.10; last release 2026-11-24 | 343.9M | 54k | 1+team | no | 0 | - | - | accept, audit pending |
| `directories` | 6.0.0 | normal | `kyubi`, `kyubi-ctl` | 6.0.0; last release 2025-01-12 | 20.8M | 3k | 1 | no | 0 | - | - | watch |
| `eyeball` | 0.8.8 | normal | `kyubi-matrix` | 0.8.8; last release 2024-06-22 | 689k | 10 | 2 | no | 1 | - | - | review |
| `eyeball-im` | 0.9.1 | dev, normal | `kyubi-e2e`, `kyubi-matrix`, `kyubi-ui` | 0.9.1; last release 2026-09-14 | 705k | 8 | 2 | no | 10 | - | - | watch |
| `futures-util` | 0.3.34 | normal | `kyubi-matrix` | 0.3.34; last release 2026-08-11 | 395.0M | 14k | 1 | no | 136 | - | 2 past | watch |
| `getrandom` | 0.4.3 | normal | `kyubi`, `kyubi-automation`, `kyubi-e2e`, `kyubi-e2e-peer`, `kyubi-matrix`, `kyubi-net` | 0.4.4; last release 2026-12-07 | 1054.1M | 8k | 1+team | partial | 109 | 12 extern | - | accept, audit pending |
| `gpui-base` | 0.11.0 | normal | `kyubi-ui` | 1.0.0; last release 2026-12-14 | 1.2M | 19 | 1 | no | 14 | - | - | watch |
| `gpui-component` | 0.11.0 | normal | `kyubi-ui` | 1.0.0; last release 2026-12-14 | 1.2M | 40 | 1 | no | 71 | - | - | watch |
| `gpui-pre` | 0.3.14 | dev, normal | `gpui_tokio`, `kyubi`, `kyubi-automation`, `kyubi-feature-api`, `kyubi-feature-pins`, `kyubi-feature-polls`, `kyubi-feature-reporting`, `kyubi-feature-spaces`, `kyubi-feature-threads`, `kyubi-ui` | 0.3.16; last release 2026-12-07 | 1.3M | 136 | 1 | no | 35 | 1 extern | - | watch |
| `gpui-pre-platform` | 0.3.14 | normal | `kyubi` | 0.3.16; last release 2026-12-07 | 1.5M | 45 | 1 | no | 0 | - | - | watch |
| `gpui-pre-util` | 0.3.14 | normal | `gpui_tokio` | 0.3.16; last release 2026-12-07 | 1.7M | 31 | 1 | no | 3 | - | - | watch |
| `html5ever` | 0.39.0 | normal | `kyubi-ui` | 0.40.1; last release 2026-09-14 | 82.1M | 512 | 5+team | no | 4 | - | - | accept, audit pending |
| `image` | 0.25.10 | normal | `kyubi-automation`, `kyubi-media` | 0.25.10; last release 2026-03-10 | 109.7M | 9k | 3+team | no | 8 | - | 2 past | accept, audit pending |
| `img-parts` | 0.4.2 | normal | `kyubi-media` | 0.4.2; last release 2026-11-03 | 1.2M | 39 | 1 | no | 0 | - | - | watch |
| `insta` | 1.49.0 | dev | `kyubi-automation-proto`, `kyubi-matrix`, `kyubi-settings`, `kyubi-ui` | 1.49.0; last release 2026-10-03 | 50.7M | 6k | 2 | no | 1 | - | - | accept, audit pending |
| `interprocess` | 2.4.10 | normal | `kyubi-automation`, `kyubi-ctl` | 2.4.11; last release 2026-11-30 | 5.8M | 332 | 1 | no | 336 | 1 extern | - | watch |
| `inventory` | 0.3.25 | normal | `kyubi-feature-api`, `kyubi-settings` | 0.3.27; last release 2026-12-17 | 59.6M | 2k | 1 | no | 16 | 1 extern | 2 past | watch |
| `jiff` | 1.0.2 | normal | `kyubi-ui` | 1.1.1; last release 2026-12-09 | 183.3M | 4k | 1 | no | 79 | 2 extern | - | watch |
| `jsonc-parser` | 0.34.0 | normal | `kyubi-settings` | 0.34.2; last release 2026-12-04 | 4.5M | 254 | 1 | no | 0 | - | - | watch |
| `jsonschema` | 0.63.2 | normal | `kyubi-settings` | 0.66.1; last release 2026-12-14 | 61.4M | 2k | 1 | no | 2 | - | - | watch |
| `kamadak-exif` | 0.6.2 | normal | `kyubi-media` | 0.6.2; last release 2026-11-05 | 7.6M | 223 | 1 | no | 1 | - | 1 past | watch |
| `keyring-core` | 1.1.0 | normal | `kyubi-matrix` | 1.1.0; last release 2026-11-20 | 10.0M | 229 | 1 | no | 0 | - | - | watch |
| `libc` | 0.2.191 | normal | `kyubi-platform` | 0.2.191; last release 2026-10-16 | 610.5M | 22k | 1 | no | 795 | 199 extern | - | watch (binding) |
| `lofty` | 0.25.5 | normal | `kyubi-media` | 0.26.0; last release 2026-12-05 | 1.1M | 169 | 1 | no | 21 | - | - | watch |
| `lopdf` | 0.47.0 | normal | `kyubi-media` | 0.48.0; last release 2026-12-04 | 20.8M | 518 | 1 | no | 0 | - | 1 past | watch |
| `matrix-sdk` | 0.20.0 | dev, normal | `kyubi-e2e`, `kyubi-e2e-peer`, `kyubi-matrix`, `kyubi-ui` | 0.21.0; last release 2026-12-17 | 474k | 68 | 1+team | no | 1 | - | 1 past | accept, audit pending |
| `matrix-sdk-base` | 0.20.0 | normal | `kyubi-matrix` | 0.21.0; last release 2026-12-17 | 509k | 13 | 2+team | no | 4 | - | 2 past | accept, audit pending |
| `matrix-sdk-test` | 0.20.0 | dev | `kyubi-matrix`, `kyubi-ui` | 0.21.0; last release 2026-12-17 | 101k | 17 | 1+team | no | 0 | - | - | accept, audit pending |
| `matrix-sdk-ui` | 0.20.0 | dev, normal | `kyubi-matrix`, `kyubi-ui` | 0.21.0; last release 2026-12-17 | 56k | 3 | 2+team | no | 0 | - | 1 past | accept, audit pending |
| `miette` | 7.6.0 | normal | `kyubi` | 7.6.0; last release 2025-04-27 | 34.4M | 2k | 1 | no | 66 | - | - | watch |
| `moxcms` | 0.8.1 | normal | `kyubi-media` | 0.9.3; last release 2026-12-11 | 95.0M | 104 | 1 | no | 344 | - | - | watch |
| `nom-exif` | 3.8.0 | normal | `kyubi-media` | 3.8.0; last release 2026-09-07 | 167k | 15 | 1 | no | 1 | - | - | watch |
| `notify` | 9.0.0 | normal | `kyubi-settings` | 9.0.0; last release 2026-11-21 | 75.5M | 4k | 3+team | no | 106 | - | - | accept, audit pending |
| `notify-debouncer-full` | 0.8.0 | normal | `kyubi-settings` | 0.8.0; last release 2026-11-21 | 8.7M | 280 | 1+team | no | 0 | - | - | accept, audit pending |
| `objc2-app-kit` | 0.3.2 | normal | `kyubi-ui` | 0.3.2; last release 2025-10-04 | 56.9M | 890 | 2 | no | 3856 | 1540 extern | - | watch (binding) |
| `objc2-foundation` | 0.3.2 | normal | `kyubi-ui` | 0.3.2; last release 2025-10-04 | 76.0M | 2k | 2 | yes | 3109 | 992 extern | - | watch (binding) |
| `proc-macro2` | 1.0.107 | normal | `kyubi-settings-macros` | 1.0.107; last release 2026-07-19 | 603.2M | 18k | 1 | no | 6 | - | - | watch |
| `proptest` | 1.12.0 | dev | `kyubi-feature-polls`, `kyubi-settings`, `kyubi-ui` | 1.12.0; last release 2026-10-10 | 104.1M | 16k | 2+team | no | 5 | - | - | accept, audit pending |
| `quote` | 1.0.47 | normal | `kyubi-settings-macros` | 1.0.47; last release 2026-07-19 | 610.8M | 20k | 1 | yes | 0 | - | - | accept |
| `raw-window-handle` | 0.6.2 | normal | `kyubi-ui` | 0.6.2; last release 2024-05-17 | 61.9M | 1k | 3 | yes | 21 | - | - | review |
| `reqwest` | 0.13.5 | normal | `kyubi-net` | 0.13.5; last release 2026-09-08 | 332.4M | 35k | 1 | no | 5 | 3 extern | - | watch |
| `ruma` | 0.18.0 | normal | `kyubi-feature-api`, `kyubi-feature-polls`, `kyubi-matrix` | 0.18.0; last release 2026-11-16 | 678k | 32 | 2+team | no | 0 | - | - | accept, audit pending |
| `schemars` | 1.2.3 | normal | `kyubi-automation`, `kyubi-automation-proto`, `kyubi-feature-api`, `kyubi-feature-polls`, `kyubi-feature-threads`, `kyubi-settings`, `kyubi-ui` | 1.2.3; last release 2026-10-12 | 318.5M | 8k | 1 | no | 0 | - | - | watch |
| `secrecy` | 0.10.3 | dev, normal | `kyubi-e2e`, `kyubi-matrix`, `kyubi-net` | 0.10.3; last release 2024-10-09 | 74.2M | 2k | 1 | no | 0 | - | - | review |
| `serde` | 1.0.229 | normal | `kyubi-automation-proto`, `kyubi-e2e`, `kyubi-e2e-peer`, `kyubi-feature-api`, `kyubi-feature-polls`, `kyubi-feature-threads`, `kyubi-matrix`, `kyubi-net`, `kyubi-settings`, `kyubi-ui` | 1.0.230; last release 2026-12-08 | 547.4M | 155k | 1+team | no | 2 | - | yanked | act |
| `serde-saphyr` | 2.2.0 | normal | `kyubi-settings` | 3.1.0; last release 2026-12-13 | 26.0M | 881 | 1 | no | 0 | - | - | watch |
| `serde_json` | 1.0.157 | dev, normal | `kyubi`, `kyubi-automation`, `kyubi-automation-proto`, `kyubi-ctl`, `kyubi-e2e`, `kyubi-e2e-peer`, `kyubi-feature-api`, `kyubi-feature-pins`, `kyubi-feature-polls`, `kyubi-feature-reporting`, `kyubi-feature-spaces`, `kyubi-feature-threads`, `kyubi-matrix`, `kyubi-net`, `kyubi-settings`, `kyubi-ui` | 1.0.157; last release 2026-12-07 | 552.0M | 138k | 1+team | no | 14 | - | 3 past | accept, audit pending |
| `serde_path_to_error` | 0.1.20 | normal | `kyubi-settings` | 0.1.20; last release 2025-09-15 | 170.2M | 939 | 1 | no | 0 | - | - | watch |
| `sha2` | 0.11.1 | dev | `kyubi-e2e` | 0.11.3; last release 2026-11-30 | 512.7M | 31k | 2+team | no | 39 | - | 1 past | accept, audit pending |
| `syn` | 3.0.10 | normal | `kyubi-settings-macros` | 3.0.10; last release 2026-11-09 | 1156.9M | 21k | 1 | no | 44 | 5 extern | - | watch |
| `thiserror` | 2.0.21 | normal | `kyubi-e2e-peer`, `kyubi-feature-api`, `kyubi-matrix`, `kyubi-media`, `kyubi-net`, `kyubi-settings`, `kyubi-ui` | 2.0.21; last release 2026-09-23 | 679.5M | 88k | 1 | no | 0 | - | - | watch |
| `tokio` | 1.54.1 | dev, normal | `gpui_tokio`, `kyubi`, `kyubi-automation`, `kyubi-ctl`, `kyubi-e2e`, `kyubi-e2e-peer`, `kyubi-matrix`, `kyubi-net`, `kyubi-ui` | 1.54.2; last release 2026-12-11 | 389.2M | 91k | 2+team | no | 1061 | 2 extern | 7 past | accept, audit pending |
| `toml_edit` | 0.25.21+spec-1.1.0 | normal | `kyubi-e2e-peer`, `kyubi-settings` | 0.25.22+spec-1.1.0; last release 2026-12-17 | 362.5M | 3k | 2+team | no | 0 | - | - | accept, audit pending |
| `tower-layer` | 0.3.3 | normal | `kyubi-net` | 0.3.3; last release 2024-08-13 | 270.0M | 476 | 1+team | no | 0 | - | - | review |
| `tower-service` | 0.3.3 | normal | `kyubi-net` | 0.3.3; last release 2024-08-13 | 281.6M | 1k | 2+team | no | 0 | - | - | review |
| `tracing` | 0.1.44 | dev, normal | `kyubi`, `kyubi-e2e`, `kyubi-matrix`, `kyubi-media`, `kyubi-net`, `kyubi-settings`, `kyubi-ui` | 0.1.45; last release 2026-12-14 | 356.1M | 53k | 2+team | no | 7 | - | 1 past | accept, audit pending |
| `tracing-subscriber` | 0.3.23 | dev, normal | `kyubi`, `kyubi-e2e` | 0.3.24; last release 2026-12-14 | 245.0M | 23k | 2+team | no | 27 | - | 1 past | accept, audit pending |
| `uuid` | 1.29.3 | normal | `kyubi-matrix` | 1.29.3; last release 2026-11-17 | 329.9M | 26k | 1 | no | 25 | 2 extern | - | watch |
| `vstd` | 0.0.0-2026-11-22-0344 | normal | `kyubi-core`, `kyubi-matrix`, `kyubi-media`, `kyubi-settings` | 0.0.0-2026-12-13-1030; last release 2026-12-13 | 3.7M | 117 | 4 | no | 43 | - | - | accept, audit pending |
| `wayland-client` | 0.31.15 | normal | `kyubi-ui` | 0.31.15; last release 2026-07-22 | 43.3M | 499 | 1+team | no | 1 | - | - | accept, audit pending (binding) |
| `wayland-protocols` | 0.32.13 | normal | `kyubi-ui` | 0.32.13; last release 2026-06-19 | 44.0M | 335 | 1+team | no | 0 | - | - | accept, audit pending (binding) |
| `wayland-protocols-wlr` | 0.3.12 | normal | `kyubi-ui` | 0.3.12; last release 2026-03-31 | 39.5M | 213 | 1+team | no | 0 | - | - | accept, audit pending (binding) |
| `webpki-root-certs` | 1.0.12 | normal | `kyubi-net` | 1.0.12; last release 2026-11-10 | 90.4M | 176 | 3+team | no | 0 | - | 1 past | accept, audit pending |
| `widestring` | 1.2.1 | normal | `kyubi-automation` | 1.2.1; last release 2025-10-09 | 35.9M | 343 | 1 | no | 205 | - | - | watch |
| `windows` | 0.62.2 | normal | `kyubi-platform`, `kyubi-ui` | 0.101.0; last release 2026-11-30 | 142.6M | 3k | 1 | no | 326383 | - | 1 past | watch (binding) |
| `windows-native-keyring-store` | 1.1.0 | normal | `kyubi-matrix` | 1.1.0; last release 2026-05-24 | 5.2M | 119 | 1 | no | 21 | - | - | watch (binding) |
| `x11rb` | 0.13.2 | normal | `kyubi-ui` | 0.14.0; last release 2026-07-16 | 48.4M | 406 | 1 | no | 66 | 1 extern | - | watch (binding) |
| `xa11y` | 0.16.2 | normal | `kyubi-ctl` | 0.16.4; last release 2026-12-15 | 22k | 3 | 1 | no | 0 | - | - | review |
| `yaml-edit` | 0.3.6 | normal | `kyubi-settings` | 0.3.6; last release 2026-10-31 | 457k | 40 | 1 | no | 1 | - | - | watch |
| `zbus-secret-service-keyring-store` | 1.0.1 | normal | `kyubi-matrix` | 1.0.1; last release 2026-08-15 | 5.9M | 62 | 1 | no | 0 | - | - | watch |
| `zeroize` | 1.9.2 | normal | `kyubi-matrix`, `kyubi-net` | 1.9.2; last release 2026-11-17 | 346.7M | 7k | 1+team | no | 19 | - | - | accept, audit pending |
| `zip` | 9.9.0 | normal | `kyubi-media` | 9.10.0; last release 2026-12-18 | 132.6M | 5k | 2 | no | 103 | - | 9 past | accept, audit pending |

### Direct dependencies: tor

| Crate | Locked | Kind | Used by | Newest stable; last release | 90-day downloads | Reverse deps | Owners | Audited (cargo-vet; report) | Unsafe sites | FFI or C | RustSec | Class |
|---|---|---|---|---|---:|---:|---|---|---:|---|---|---|
| `arti-client` | 0.48.0 | normal | `kyubi-tor` | 0.49.0; last release 2026-12-01 | 410k | 53 | 4 | no | 3 | - | - | accept, audit pending |
| `futures` | 0.3.34 | normal | `kyubi-tor` | 0.3.34; last release 2026-08-11 | 261.8M | 29k | 1 | yes | 0 | - | - | accept |
| `proptest` | 1.12.0 | dev | `kyubi-tor` | 1.12.0; last release 2026-10-10 | 104.1M | 16k | 2+team | no | 5 | - | - | accept, audit pending |
| `rustls` | 0.23.46 | normal | `kyubi-tor` | 0.23.49; last release 2026-12-18 | 357.5M | 8k | 2+team | no; Cure53 2020 | 0 | - | 7 past | accept, audit pending |
| `secrecy` | 0.10.3 | normal | `kyubi-tor` | 0.10.3; last release 2024-10-09 | 74.2M | 2k | 1 | no | 0 | - | - | review |
| `serde` | 1.0.229 | normal | `kyubi-tor` | 1.0.230; last release 2026-12-08 | 547.4M | 155k | 1+team | no | 2 | - | yanked | act |
| `serde_json` | 1.0.157 | normal | `kyubi-tor` | 1.0.157; last release 2026-12-07 | 552.0M | 138k | 1+team | no | 14 | - | 3 past | accept, audit pending |
| `tokio` | 1.54.1 | dev, normal | `kyubi-tor` | 1.54.2; last release 2026-12-11 | 389.2M | 91k | 2+team | no | 1061 | 2 extern | 7 past | accept, audit pending |
| `tor-rtcompat` | 0.48.0 | normal | `kyubi-tor` | 0.49.0; last release 2026-12-01 | 430k | 74 | 4 | no | 5 | 1 C/asm files | - | accept, audit pending |
| `tracing` | 0.1.44 | normal | `kyubi-tor` | 0.1.45; last release 2026-12-14 | 356.1M | 53k | 2+team | no | 7 | - | 1 past | accept, audit pending |
| `tracing-subscriber` | 0.3.23 | normal | `kyubi-tor` | 0.3.24; last release 2026-12-14 | 245.0M | 23k | 2+team | no | 27 | - | 1 past | accept, audit pending |
| `vstd` | 0.0.0-2026-11-22-0344 | normal | `kyubi-socks`, `kyubi-tor` | 0.0.0-2026-12-13-1030; last release 2026-12-13 | 3.7M | 117 | 4 | no | 43 | - | - | accept, audit pending |
| `zeroize` | 1.9.2 | normal | `kyubi-tor` | 1.9.2; last release 2026-11-17 | 346.7M | 7k | 1+team | no | 19 | - | - | accept, audit pending |

### Act: advisories and yanked versions

| Workspace | Crate | Locked | Finding | Brought in by | Class |
|---|---|---|---|---|---|
| root | `chrono` | 0.4.45 | RUSTSEC-2026-0543 (unmaintained) | several: GPUI stack (gpui-pre, gpui-component, gpui-base), matrix-sdk family (matrix-sdk*, ruma), nom-exif | act |
| root | `instant` | 0.1.13 | RUSTSEC-2024-0384 (unmaintained) | GPUI stack (gpui-pre, gpui-component, gpui-base) | act |
| root | `paste` | 1.0.15 | RUSTSEC-2024-0436 (unmaintained) | several: GPUI stack (gpui-pre, gpui-component, gpui-base), image, lofty | act |
| root | `pin-project-lite` | 0.2.18 | yanked | several: GPUI stack (gpui-pre, gpui-component, gpui-base), accesskit, argon2, blake3 | act |
| root | `rustls-pemfile` | 2.2.0 | RUSTSEC-2025-0134 (unmaintained) | GPUI stack (gpui-pre, gpui-component, gpui-base) | act |
| root | `rustybuzz` | 0.20.1 | RUSTSEC-2026-0206 (unmaintained) | GPUI stack (gpui-pre, gpui-component, gpui-base) | act |
| root | `serde` | 1.0.229 | yanked | direct | act |
| root | `serde_core` | 1.0.229 | yanked | several: GPUI stack (gpui-pre, gpui-component, gpui-base), accesskit, apple-native-keyring-store, blake3 | act |
| root | `serde_derive` | 1.0.229 | yanked | several: GPUI stack (gpui-pre, gpui-component, gpui-base), accesskit, apple-native-keyring-store, blake3 | act |
| root | `ttf-parser` | 0.25.1 | RUSTSEC-2026-0192 (unmaintained) | GPUI stack (gpui-pre, gpui-component, gpui-base) | act |
| root | `zbus_names` | 4.3.5 | RUSTSEC-2026-0371 (unmaintained) | several: GPUI stack (gpui-pre, gpui-component, gpui-base), xa11y, zbus-secret-service-keyring-store | act |
| root | `zvariant` | 5.15.1 | RUSTSEC-2026-0370 (unmaintained) | several: GPUI stack (gpui-pre, gpui-component, gpui-base), xa11y, zbus-secret-service-keyring-store | act |
| root | `zvariant_derive` | 5.15.1 | RUSTSEC-2026-0372 (unmaintained) | several: GPUI stack (gpui-pre, gpui-component, gpui-base), xa11y, zbus-secret-service-keyring-store | act |
| tor | `humantime` | 2.4.0 | RUSTSEC-2026-0542 (unmaintained) | arti (arti-client, tor-*) | act |
| tor | `libsqlite3-sys` | 0.38.2 | RUSTSEC-2026-0459 (vulnerability, ignored in deny.toml) | arti (arti-client, tor-*) | act |
| tor | `paste` | 1.0.15 | RUSTSEC-2024-0436 (unmaintained) | arti (arti-client, tor-*) | act |
| tor | `pin-project-lite` | 0.2.18 | yanked | several: arti (arti-client, tor-*), futures, proptest, rustls | act |
| tor | `rsa` | 0.9.10 | RUSTSEC-2023-0071 (vulnerability, ignored in deny.toml) | arti (arti-client, tor-*) | act |
| tor | `serde` | 1.0.229 | yanked | direct | act |
| tor | `serde_core` | 1.0.229 | yanked | several: arti (arti-client, tor-*), proptest, serde, serde_json | act |
| tor | `serde_derive` | 1.0.229 | yanked | several: arti (arti-client, tor-*), proptest, serde, serde_json | act |

### C, C++ and assembly in the build

Crates that are built for some target and either set a `links` key or
ship C, C++ or assembly sources. `extern` blocks alone (every binding
crate) are counted in the tables, not listed here.

| Workspace | Crate | Locked | `links` | C/asm files (lines) | Brought in by | Class |
|---|---|---|---|---|---|---|
| root | `aws-lc-sys` | 0.47.0 | `aws_lc_0_47_0` | 1818 (1,585,898) | several parents | accept, audit pending |
| root | `libsqlite3-sys` | 0.39.1 | `sqlite3` | 6 (287,016) | matrix-sdk family (matrix-sdk*, ruma) | accept, audit pending |
| root | `freetype-sys` | 0.20.1 | `freetype` | 491 (243,753) | GPUI stack (gpui-pre, gpui-component, gpui-base) | review |
| root | `ring` | 0.17.14 | `ring_core_0_17_14_` | 135 (187,516) | several parents | watch |
| root | `zstd-sys` | 2.1.3+zstd.1.5.7 | `zstd` | 101 (80,814) | matrix-sdk family (matrix-sdk*, ruma) | watch |
| root | `blake3` | 1.8.7 | - | 26 (33,757) | direct | watch |
| root | `minicov` | 0.3.8 | - | 14 (2,579) | matrix-sdk family (matrix-sdk*, ruma) | watch |
| root | `qoi` | 0.4.1 | - | 4 (1,478) | several parents | review |
| root | `ttf-parser` | 0.25.1 | - | 12 (1,225) | GPUI stack (gpui-pre, gpui-component, gpui-base) | act |
| root | `xa11y-macos` | 0.16.2 | - | 1 (1,196) | xa11y | review |
| root | `generator` | 0.8.12 | - | 12 (973) | matrix-sdk family (matrix-sdk*, ruma) | watch |
| root | `vswhom-sys` | 0.1.3 | - | 1 (549) | GPUI stack (gpui-pre, gpui-component, gpui-base) | watch |
| root | `mac-notification-sys` | 0.6.15 | - | 2 (364) | GPUI stack (gpui-pre, gpui-component, gpui-base) | accept, audit pending |
| root | `ndk-sys` | 0.6.0+11769913 | - | 1 (91) | GPUI stack (gpui-pre, gpui-component, gpui-base) | review |
| root | `iana-time-zone-haiku` | 0.1.2 | - | 1 (67) | several parents | review |
| root | `wayland-backend` | 0.3.17 | - | 2 (36) | several parents | accept, audit pending |
| root | `walkdir` | 2.5.1 | - | 1 (25) | several parents | watch |
| root | `objc-sys` | 0.3.5 | `objc_0_3` | 3 (24) | GPUI stack (gpui-pre, gpui-component, gpui-base) | review |
| root | `wit-bindgen` | 0.57.1 | - | 2 (22) | several parents | accept |
| root | `cc` | 1.11.3 | - | 2 (20) | several parents | watch |
| root | `wayland-protocols-plasma` | 0.3.12 | - | 1 (9) | GPUI stack (gpui-pre, gpui-component, gpui-base) | accept, audit pending |
| root | `aws-lc-rs` | 1.19.0 | `aws_lc_rs_1_19_0_sys` | 0 (0) | several parents | accept, audit pending |
| root | `gpui-kit-assets` | 0.11.0 | `gpui-kit-default-icons` | 0 (0) | GPUI stack (gpui-pre, gpui-component, gpui-base) | watch |
| root | `prettyplease` | 0.3.0 | `prettyplease03` | 0 (0) | matrix-sdk family (matrix-sdk*, ruma) | watch |
| root | `rayon-core` | 1.13.0 | `rayon-core` | 0 (0) | several parents | watch |
| root | `verus_prettyplease` | 0.0.0-2026-11-01-0251 | `prettyplease-verus02` | 0 (0) | vstd | accept, audit pending |
| root | `wasm-bindgen-shared` | 0.2.130 | `wasm_bindgen` | 0 (0) | several parents | accept, audit pending |
| root | `yeslogic-fontconfig-sys` | 6.0.1 | `fontconfig` | 0 (0) | GPUI stack (gpui-pre, gpui-component, gpui-base) | accept, audit pending |
| tor | `aws-lc-sys` | 0.47.0 | `aws_lc_0_47_0` | 1818 (1,585,898) | several parents | accept, audit pending |
| tor | `sqlite-wasm-rs` | 0.5.5 | `wsqlite3` | 64 (671,489) | arti (arti-client, tor-*) | watch |
| tor | `libsqlite3-sys` | 0.38.2 | `sqlite3` | 9 (571,584) | arti (arti-client, tor-*) | act |
| tor | `zstd-sys` | 2.1.3+zstd.1.5.7 | `zstd` | 101 (80,814) | arti (arti-client, tor-*) | watch |
| tor | `liblzma-sys` | 0.4.9 | `lzma` | 226 (55,561) | arti (arti-client, tor-*) | watch |
| tor | `tor-rtcompat` | 0.48.0 | - | 1 (159) | direct | accept, audit pending |
| tor | `sysinfo` | 0.38.4 | - | 1 (97) | arti (arti-client, tor-*) | watch |
| tor | `walkdir` | 2.5.1 | - | 1 (25) | arti (arti-client, tor-*) | watch |
| tor | `wit-bindgen` | 0.57.1 | - | 2 (22) | arti (arti-client, tor-*) | accept |
| tor | `cc` | 1.11.3 | - | 2 (20) | several parents | watch |
| tor | `aws-lc-rs` | 1.19.0 | `aws_lc_rs_1_19_0_sys` | 0 (0) | several parents | accept, audit pending |
| tor | `verus_prettyplease` | 0.0.0-2026-11-01-0251 | `prettyplease-verus02` | 0 (0) | vstd | accept, audit pending |
| tor | `wasm-bindgen-shared` | 0.2.130 | `wasm_bindgen` | 0 (0) | several parents | accept, audit pending |

### Transitive crates: root

| Parent | Crates | act | accept | accept, audit pending | watch | review | not built |
|---|---:|---:|---:|---:|---:|---:|---:|
| GPUI stack (gpui-pre, gpui-component, gpui-base) | 350 | 4 | 15 | 95 | 135 | 45 | 56 |
| matrix-sdk family (matrix-sdk*, ruma) | 170 | 0 | 3 | 54 | 56 | 27 | 30 |
| `jsonschema` | 17 | 0 | 2 | 1 | 11 | 3 | 0 |
| `xa11y` | 15 | 0 | 0 | 3 | 5 | 7 | 0 |
| `lopdf` | 7 | 0 | 0 | 3 | 3 | 1 | 0 |
| `vstd` | 7 | 0 | 2 | 5 | 0 | 0 | 0 |
| `argon2` | 3 | 0 | 0 | 3 | 0 | 0 | 0 |
| `nom-exif` | 3 | 0 | 0 | 1 | 1 | 0 | 1 |
| `yaml-edit` | 3 | 0 | 0 | 0 | 1 | 2 | 0 |
| `zip` | 3 | 0 | 0 | 1 | 2 | 0 | 0 |
| `insta` | 2 | 0 | 0 | 1 | 0 | 1 | 0 |
| `interprocess` | 2 | 0 | 0 | 0 | 1 | 1 | 0 |
| `lofty` | 2 | 0 | 0 | 0 | 2 | 0 | 0 |
| `miette` | 2 | 0 | 1 | 0 | 1 | 0 | 0 |
| `notify-debouncer-full` | 2 | 0 | 0 | 0 | 2 | 0 | 0 |
| `kamadak-exif` | 1 | 0 | 0 | 0 | 1 | 0 | 0 |
| `serde-saphyr` | 1 | 0 | 0 | 0 | 1 | 0 | 0 |
| `zbus-secret-service-keyring-store` | 1 | 0 | 0 | 1 | 0 | 0 | 0 |
| shared by two or more parents | 521 | 8 | 55 | 166 | 202 | 52 | 38 |

#### root: GPUI stack (gpui-pre, gpui-component, gpui-base)

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `instant` | 0.1.13 | 2024-05-17 | 46.8M | 1 | yes | 3 | 1 extern | RUSTSEC-2024-0384 (unmaintained); 1 past | act |
| `rustls-pemfile` | 2.2.0 | 2024-09-30 | 99.5M | 2+team | no | 0 | - | RUSTSEC-2025-0134 (unmaintained); 1 past | act |
| `rustybuzz` | 0.20.1 | 2024-11-12 | 18.3M | 4 | no | 14 | - | RUSTSEC-2026-0206 (unmaintained); 1 past | act |
| `ttf-parser` | 0.25.1 | 2024-11-29 | 59.6M | 4 | no | 0 | 12 C/asm files | RUSTSEC-2026-0192 (unmaintained); 1 past | act |
| `arrayref` | 0.3.9 | 2024-09-14 | 88.6M | 1 | yes | 12 | - | 1 past | review |
| `ash` | 0.38.0+1.3.281 | 2024-04-01 | 28.4M | 2 | yes | 8795 | 1 extern | 1 past | review (binding) |
| `async-net` | 2.0.0 | 2023-10-29 | 13.3M | 1+team | no | 0 | - | - | review |
| `console_error_panic_hook` | 0.1.7 | 2021-10-11 | 23.6M | 2 | no | 0 | - | - | review |
| `core-graphics-types` | 0.2.0 | 2024-08-11 | 45.0M | 1+team | yes | 9 | 1 extern | - | review (binding) |
| `float-cmp` | 0.9.0 | 2024-09-20 | 63.2M | 1 | no | 0 | - | - | review |
| `float-ord` | 0.3.2 | 2021-07-27 | 9.9M | 1 | no | 2 | - | - | review |
| `foreign-types` | 0.5.0 | 2019-10-13 | 139.6M | 1 | yes | 15 | - | - | review |
| `foreign-types-shared` | 0.3.1 | 2022-03-21 | 139.6M | 1 | yes | 5 | - | - | review |
| `freetype-sys` | 0.20.1 | 2024-10-20 | 5.9M | 1+team | no | 13 | links `freetype`, 491 C/asm files, 2 extern | - | review (binding) |
| `futf` | 0.1.5 | 2022-02-04 | 19.9M | 5+team | no | 4 | - | - | review |
| `gl_generator` | 0.14.0 | 2019-10-03 | 23.5M | 6+team | no | 8 | - | - | review (binding) |
| `globwalk` | 0.8.1 | 2024-01-06 | 19.4M | 1 | no | 0 | - | - | review |
| `heck` | 0.4.1 | 2024-03-12 | 468.8M | 2 | yes | 0 | - | - | review |
| `is-docker` | 0.2.0 | 2023-01-22 | 25.0M | 1 | yes | 0 | - | - | review |
| `is-wsl` | 0.4.0 | 2023-01-27 | 25.0M | 1 | yes | 0 | - | - | review |
| `khronos-egl` | 6.0.0 | 2023-10-05 | 24.8M | 1 | no | 94 | 1 extern | - | review (binding) |
| `khronos_api` | 3.1.0 | 2019-04-01 | 23.5M | 6+team | no | 0 | - | - | review (binding) |
| `lsp-types` | 0.97.0 | 2024-06-04 | 15.8M | 3 | no | 0 | - | - | review |
| `mac` | 0.1.1 | 2017-02-17 | 19.9M | 1 | no | 2 | - | - | review |
| `mime_guess` | 2.0.5 | 2024-06-29 | 121.2M | 1 | no | 0 | - | - | review |
| `ndk-sys` | 0.6.0+11769913 | 2024-04-26 | 36.2M | 2+team | no | 2921 | 1 C/asm files, 6403 extern | - | review (binding) |
| `objc-sys` | 0.3.5 | 2024-05-21 | 17.7M | 2 | no | 16 | links `objc_0_3`, 3 C/asm files, 5 extern | - | review (binding) |
| `pathfinder_geometry` | 0.5.1 | 2020-04-17 | 6.9M | 1+team | no | 0 | - | - | review |
| `pico-args` | 0.5.0 | 2022-06-04 | 38.8M | 1 | no | 0 | - | - | review |
| `postage` | 0.5.0 | 2022-04-14 | 3.9M | 1 | no | 11 | - | - | review |
| `presser` | 0.3.1 | 2022-10-16 | 21.5M | 1 | yes | 26 | - | - | review |
| `renderdoc-sys` | 1.1.0 | 2024-03-02 | 27.4M | 1 | no | 59 | - | - | review |
| `seahash` | 4.1.0 | 2021-01-16 | 40.0M | 3 | yes | 5 | - | - | review |
| `smol` | 2.0.2 | 2024-09-07 | 9.9M | 1+team | no | 0 | - | - | review |
| `static_assertions` | 1.1.0 | 2019-11-03 | 192.9M | 1 | yes | 1 | - | - | review |
| `str_indices` | 0.4.4 | 2024-10-31 | 7.6M | 3 | no | 53 | - | - | review |
| `strict-num` | 0.1.1 | 2023-12-23 | 43.4M | 1 | no | 8 | - | - | review |
| `sys-locale` | 0.3.2 | 2024-11-01 | 21.7M | 1 | no | 7 | 3 extern | - | review |
| `system-configuration-sys` | 0.6.0 | 2024-01-31 | 61.8M | 1+team | no | 16 | 10 extern | - | review (binding) |
| `unicode-bidi-mirroring` | 0.4.0 | 2024-09-26 | 18.8M | 1 | no | 0 | - | - | review |
| `unicode-ccc` | 0.4.0 | 2024-09-26 | 18.2M | 1 | no | 0 | - | - | review |
| `unicode-linebreak` | 0.1.5 | 2023-07-25 | 44.0M | 1 | yes | 0 | - | - | review |
| `unicode-vo` | 0.1.0 | 2019-06-11 | 18.8M | 1 | no | 0 | - | - | review |
| `utf-8` | 0.7.6 | 2021-04-16 | 84.0M | 1+team | yes | 3 | - | - | review |
| `vswhom` | 0.1.0 | 2019-01-17 | 18.8M | 1 | no | 3 | - | - | review (binding) |
| `waker-fn` | 1.2.0 | 2024-05-13 | 21.2M | 1+team | yes | 0 | - | - | review |
| `wasm_thread` | 0.3.3 | 2024-10-29 | 1.5M | 1 | no | 14 | - | - | review |
| `wio` | 0.2.2 | 2019-03-28 | 3.9M | 1 | no | 63 | - | - | review |
| `xmlwriter` | 0.1.0 | 2019-08-12 | 21.6M | 1 | no | 0 | - | - | review |
| `ashpd` | 0.13.13 | 2026-11-21 | 10.7M | 1 | no | 21 | - | - | watch |
| `atomic` | 0.5.3 | 2025-06-20 | 44.7M | 1 | no | 46 | - | - | watch |
| `atspi` | 0.29.0 | 2026-05-06 | 13.7M | 1 | no | 0 | - | - | watch |
| `atspi-common` | 0.13.0 | 2026-05-06 | 13.7M | 1 | no | 0 | - | - | watch |
| `atspi-proxies` | 0.13.0 | 2026-05-06 | 13.7M | 1 | no | 0 | - | - | watch |
| `backtrace` | 0.3.77 | 2026-10-27 | 96.7M | 1 | no | 193 | 11 extern | - | watch |
| `base62` | 2.2.6 | 2026-09-09 | 4.9M | 1 | no | 34 | - | - | watch |
| `block-padding` | 0.3.3 | 2025-11-26 | 95.6M | 1+team | no | 1 | - | - | watch |
| `codespan-reporting` | 0.13.1 | 2025-10-22 | 52.1M | 3 | yes | 0 | - | - | watch |
| `core-foundation` | 0.9.4 | 2025-05-26 | 196.2M | 4+team | yes | 207 | 1 extern | - | watch (binding) |
| `core-graphics` | 0.24.0 | 2025-05-27 | 46.0M | 4+team | yes | 230 | 14 extern | - | watch (binding) |
| `core_maths` | 0.1.1 | 2025-02-01 | 44.9M | 2 | yes | 0 | - | - | watch |
| `cosmic-text` | 0.19.0 | 2026-04-22 | 7.7M | 1 | no | 1 | - | - | watch |
| `data-url` | 0.3.2 | 2025-08-21 | 37.3M | 1+team | no | 0 | - | - | watch |
| `dirs` | 5.0.1 | 2026-09-05 | 138.1M | 1 | no | 0 | - | - | watch |
| `dirs` | 6.0.0 | 2026-09-05 | 138.1M | 1 | partial | 0 | - | - | watch |
| `dirs-sys` | 0.4.1 | 2025-01-11 | 137.8M | 1 | no | 4 | - | - | watch |
| `document-features` | 0.2.12 | 2025-10-24 | 97.0M | 1 | yes | 0 | - | - | watch (proc-macro) |
| `dwrote` | 0.11.5 | 2025-10-04 | 3.8M | 3+team | yes | 129 | - | - | watch (binding) |
| `embed-resource` | 3.0.12 | 2026-10-06 | 31.0M | 1 | no | 0 | - | - | watch |
| `enum-iterator` | 2.3.0 | 2025-09-08 | 20.4M | 1 | no | 0 | - | - | watch |
| `enum-iterator-derive` | 1.5.0 | 2025-09-08 | 19.5M | 1 | no | 0 | - | - | watch (proc-macro) |
| `filedescriptor` | 0.8.3 | 2025-02-11 | 43.7M | 1 | no | 67 | - | - | watch |
| `fluent-uri` | 0.1.4 | 2025-11-04 | 70.9M | 1 | no | 142 | - | - | watch |
| `flume` | 0.12.0 | 2025-12-08 | 105.1M | 1+team | no | 0 | - | - | watch |
| `fontconfig-parser` | 0.5.8 | 2026-12-05 | 17.5M | 1 | no | 0 | - | - | watch (binding) |
| `foreign-types-macros` | 0.2.4 | 2026-07-22 | 45.9M | 1 | no | 10 | - | - | watch (proc-macro) |
| `glob` | 0.3.4 | 2026-07-21 | 214.3M | 1 | no | 0 | - | - | watch |
| `globset` | 0.4.22 | 2026-11-22 | 98.2M | 1 | no | 0 | - | - | watch |
| `glow` | 0.17.0 | 2026-07-09 | 30.8M | 1 | no | 2666 | - | - | watch |
| `glutin_wgl_sys` | 0.6.1 | 2025-01-12 | 17.6M | 1+team | no | 0 | 1 extern | - | watch (binding) |
| `gpu-allocator` | 0.28.0 | 2025-09-26 | 22.4M | 2 | yes | 43 | - | - | watch |
| `gpui-component-macros` | 0.11.0 | 2026-12-14 | 1.4M | 1 | no | 0 | - | - | watch (proc-macro) |
| `gpui-kit-assets` | 0.11.0 | 2026-12-14 | 1.3M | 1 | no | 0 | links `gpui-kit-default-icons` | - | watch |
| `gpui-pre-apple` | 0.3.14 | 2026-12-07 | 855k | 1 | no | 89 | 1 extern | - | watch |
| `gpui-pre-collections` | 0.3.14 | 2026-11-30 | 1.6M | 1 | no | 0 | - | - | watch |
| `gpui-pre-derive-refineable` | 0.3.14 | 2026-12-07 | 1.7M | 1 | no | 0 | - | - | watch (proc-macro) |
| `gpui-pre-http-client` | 0.3.14 | 2026-12-07 | 1.7M | 1 | no | 1 | - | - | watch |
| `gpui-pre-ios` | 0.3.14 | 2026-12-07 | 503k | 1 | no | 56 | 1 extern | - | watch |
| `gpui-pre-linux` | 0.3.14 | 2026-12-07 | 1.0M | 1 | no | 24 | - | - | watch |
| `gpui-pre-macos` | 0.3.14 | 2026-12-07 | 814k | 1 | no | 323 | 4 extern | - | watch |
| `gpui-pre-macros` | 0.3.14 | 2026-12-07 | 1.6M | 1 | no | 0 | - | - | watch (proc-macro) |
| `gpui-pre-refineable` | 0.3.14 | 2026-12-07 | 1.7M | 1 | no | 0 | - | - | watch |
| `gpui-pre-reqwest` | 0.12.15 | 2026-09-03 | 739k | 1 | no | 11 | 3 extern | - | watch |
| `gpui-pre-scheduler` | 0.3.14 | 2026-12-07 | 1.6M | 1 | no | 11 | - | - | watch |
| `gpui-pre-shared-string` | 0.3.14 | 2026-12-07 | 1.7M | 1 | no | 0 | - | - | watch |
| `gpui-pre-sum-tree` | 0.3.14 | 2026-12-07 | 1.7M | 1 | no | 0 | - | - | watch |
| `gpui-pre-web` | 0.3.14 | 2026-12-07 | 799k | 1 | no | 3 | 1 extern | - | watch |
| `gpui-pre-wgpu` | 0.3.14 | 2026-12-07 | 1.1M | 1 | no | 6 | - | - | watch |
| `gpui-pre-windows` | 0.3.14 | 2026-12-07 | 793k | 1 | no | 453 | - | - | watch |
| `gpui-pre-ztracing` | 0.3.14 | 2026-11-30 | 1.6M | 1 | no | 0 | 1 extern | - | watch |
| `gpui-pre-ztracing-macro` | 0.3.14 | 2026-11-30 | 1.6M | 1 | no | 0 | - | - | watch (proc-macro) |
| `granit-parser` | 1.3.0 | 2026-12-18 | 25.7M | 1 | no | 0 | - | - | watch |
| `hash32` | 0.3.1 | 2025-05-27 | 73.5M | 2+team | no | 10 | - | - | watch |
| `hashbrown` | 0.16.1 | 2026-11-22 | 1144.9M | 1 | partial | 337 | - | 1 past | watch |
| `ignore` | 0.4.34 | 2026-11-22 | 68.4M | 1 | no | 0 | - | - | watch |
| `imagesize` | 0.13.0 | 2026-07-09 | 32.9M | 1 | no | 0 | - | - | watch |
| `imagesize` | 0.14.0 | 2026-07-09 | 32.9M | 1 | no | 0 | - | - | watch |
| `linebender_resource_handle` | 0.1.1 | 2025-09-16 | 24.8M | 2 | no | 0 | - | - | watch |
| `litrs` | 1.0.1 | 2026-11-24 | 100.8M | 1 | no | 0 | - | - | watch |
| `lyon_geom` | 1.0.20 | 2026-10-20 | 8.1M | 1 | no | 0 | - | - | watch |
| `lyon_path` | 1.0.19 | 2026-03-08 | 7.8M | 1 | no | 7 | - | - | watch |
| `mach2` | 0.6.0 | 2026-12-07 | 31.8M | 1 | no | 66 | 20 extern | - | watch (binding) |
| `markdown` | 1.0.0 | 2025-04-23 | 11.0M | 1 | no | 0 | - | - | watch |
| `markup5ever_rcdom` | 0.3.0 | 2026-11-05 | 18.8M | 1 | no | 0 | - | - | watch |
| `normpath` | 1.5.2 | 2026-09-19 | 18.4M | 1 | no | 24 | 12 extern | - | watch |
| `notify-rust` | 4.19.0 | 2026-11-08 | 10.4M | 1 | no | 0 | - | - | watch |
| `num-bigint-dig` | 0.9.1 | 2025-11-12 | 80.5M | 1 | no | 2 | - | - | watch |
| `objc2-app-kit` | 0.2.2 | 2025-10-04 | 56.9M | 2 | no | 12988 | 1420 extern | - | watch (binding) |
| `objc2-foundation` | 0.2.2 | 2025-10-04 | 76.0M | 2 | no | 7872 | 947 extern | - | watch (binding) |
| `objc2-security` | 0.3.2 | 2025-10-04 | 7.4M | 2 | no | 2021 | 2124 extern | - | watch (binding) |
| `objc2-ui-kit` | 0.3.2 | 2025-10-04 | 40.1M | 2 | no | 4468 | 753 extern | - | watch (binding) |
| `objc2-user-notifications` | 0.3.2 | 2025-10-04 | 34.9M | 2 | no | 161 | 8 extern | - | watch (binding) |
| `open` | 5.4.5 | 2026-10-22 | 31.7M | 1 | no | 14 | 3 extern | - | watch |
| `pin-project` | 1.2.0 | 2026-11-19 | 181.7M | 1 | no | 9 | - | - | watch |
| `pin-project-internal` | 1.2.0 | 2026-11-19 | 181.7M | 1 | no | 10 | - | - | watch (proc-macro) |
| `pollster` | 0.4.0 | 2026-11-18 | 32.5M | 1 | no | 0 | - | - | watch |
| `polycool` | 0.4.0 | 2025-10-23 | 29.9M | 4 | no | 0 | - | - | watch |
| `raw-window-metal` | 1.1.0 | 2025-01-26 | 12.3M | 4+team | yes | 31 | - | - | watch |
| `ropey` | 2.0.0-beta.1 | 2025-08-02 | 7.1M | 3 | no | 33 | - | - | watch |
| `rust-embed` | 8.14.0 | 2026-11-11 | 25.7M | 1 | no | 0 | - | 1 past | watch |
| `rust-embed-impl` | 8.14.0 | 2026-11-11 | 25.7M | 1 | no | 0 | - | - | watch (proc-macro) |
| `rust-embed-utils` | 8.14.0 | 2026-11-11 | 25.7M | 1 | no | 0 | - | - | watch |
| `rust-i18n` | 4.2.4 | 2026-09-29 | 3.1M | 1 | no | 4 | - | - | watch |
| `rustc-demangle` | 0.1.28 | 2026-07-08 | 133.5M | 1 | no | 0 | - | - | watch |
| `self_cell` | 1.3.0 | 2026-07-16 | 47.5M | 1 | no | 34 | - | 1 past | watch |
| `serde-saphyr` | 1.3.0 | 2026-12-13 | 26.0M | 1 | no | 0 | - | - | watch |
| `simplecss` | 0.2.2 | 2025-01-06 | 25.2M | 3 | no | 0 | - | - | watch |
| `slotmap` | 1.1.1 | 2025-12-06 | 55.8M | 1 | no | 104 | - | - | watch |
| `smol_str` | 0.3.7 | 2026-10-20 | 66.4M | 1 | no | 37 | - | - | watch |
| `svg_fmt` | 0.4.5 | 2025-04-17 | 9.9M | 1 | no | 0 | - | - | watch |
| `tauri-winrt-notification` | 0.8.1 | 2026-07-17 | 6.7M | 1 | no | 0 | - | - | watch |
| `tokio-socks` | 0.5.3 | 2026-05-29 | 5.7M | 1 | no | 0 | - | - | watch |
| `toml_write` | 0.1.2 | 2025-06-06 | 94.6M | 1+team | no | 0 | - | - | watch |
| `triomphe` | 0.1.17 | 2026-10-10 | 30.5M | 1 | no | 136 | - | - | watch |
| `unicase` | 2.10.0 | 2026-10-05 | 173.9M | 1 | no | 0 | - | - | watch |
| `unicode-id` | 0.3.7 | 2026-09-19 | 11.8M | 1 | no | 0 | - | - | watch |
| `vswhom-sys` | 0.1.3 | 2025-02-20 | 18.8M | 1 | no | 0 | 1 C/asm files, 1 extern | - | watch (binding) |
| `wasm-streams` | 0.4.2 | 2026-11-08 | 96.0M | 1 | no | 0 | 3 extern | - | watch |
| `windows` | 0.58.0 | 2026-11-30 | 142.6M | 1 | no | 237584 | - | 1 past | watch (binding) |
| `windows-core` | 0.58.0 | 2026-11-30 | 210.0M | 1 | no | 187 | 2 extern | - | watch (binding) |
| `windows-implement` | 0.58.0 | 2026-11-30 | 175.0M | 1 | no | 14 | - | - | watch (binding, proc-macro) |
| `windows-interface` | 0.58.0 | 2026-11-30 | 173.1M | 1 | no | 16 | - | - | watch (binding, proc-macro) |
| `windows-registry` | 0.4.0 | 2026-11-30 | 61.9M | 1 | no | 33 | - | - | watch (binding) |
| `windows-registry` | 0.6.1 | 2026-11-30 | 61.9M | 1 | no | 38 | - | - | watch (binding) |
| `windows-result` | 0.2.0 | 2026-11-30 | 207.5M | 1 | no | 27 | - | - | watch (binding) |
| `windows-result` | 0.3.4 | 2026-11-30 | 207.5M | 1 | no | 27 | - | - | watch (binding) |
| `windows-strings` | 0.1.0 | 2026-11-30 | 194.8M | 1 | no | 49 | 2 extern | - | watch (binding) |
| `windows-strings` | 0.3.1 | 2026-11-30 | 194.8M | 1 | no | 71 | 2 extern | - | watch (binding) |
| `windows-sys` | 0.48.0 | 2026-11-30 | 619.6M | 1 | no | 2559 | - | - | watch (binding) |
| `windows-targets` | 0.48.5 | 2025-10-06 | 334.4M | 1 | no | 0 | 1 extern | - | watch (binding) |
| `windows-version` | 0.1.7 | 2026-11-30 | 19.6M | 1 | no | 5 | - | - | watch (binding) |
| `windows_aarch64_gnullvm` | 0.48.5 | 2025-10-06 | 315.8M | 1 | no | 0 | - | - | watch (binding) |
| `windows_aarch64_msvc` | 0.48.5 | 2025-10-06 | 322.7M | 1 | no | 0 | - | - | watch (binding) |
| `windows_i686_gnu` | 0.48.5 | 2025-10-06 | 320.4M | 1 | no | 0 | - | - | watch (binding) |
| `windows_i686_msvc` | 0.48.5 | 2025-10-06 | 320.6M | 1 | no | 0 | - | - | watch (binding) |
| `windows_x86_64_gnu` | 0.48.5 | 2025-10-06 | 325.1M | 1 | no | 0 | - | - | watch (binding) |
| `windows_x86_64_gnullvm` | 0.48.5 | 2025-10-06 | 315.8M | 1 | no | 0 | - | - | watch (binding) |
| `windows_x86_64_msvc` | 0.48.5 | 2025-10-06 | 338.8M | 1 | no | 0 | - | - | watch (binding) |
| `winnow` | 0.7.15 | 2026-11-05 | 476.7M | 1 | no | 46 | - | - | watch |
| `winreg` | 0.56.0 | 2026-03-14 | 65.5M | 1 | no | 38 | - | - | watch (binding) |
| `xim-ctext` | 0.3.0 | 2026-12-02 | 1.7M | 1 | no | 0 | - | - | watch (binding) |
| `xim-parser` | 0.2.2 | 2026-10-29 | 1.7M | 1 | no | 0 | - | - | watch (binding) |
| `xkbcommon` | 0.8.0 | 2025-08-09 | 7.2M | 1 | no | 95 | 3 extern | - | watch (binding) |
| `yazi` | 0.2.2 | 2026-11-01 | 12.1M | 1 | no | 0 | - | - | watch |
| `zbus` | 6.5.0 | 2026-12-17 | 57.6M | 1 | no | 79 | 1 extern | - | watch |
| `zbus-lockstep` | 0.5.2 | 2026-11-16 | 13.2M | 1 | no | 0 | - | - | watch |
| `zbus-lockstep-macros` | 0.5.2 | 2026-11-16 | 13.2M | 1 | no | 0 | - | - | watch (proc-macro) |
| `zbus_macros` | 6.5.0 | 2026-12-17 | 57.6M | 1 | no | 0 | - | - | watch (proc-macro) |
| `zbus_utils` | 6.1.0 | 2026-11-30 | 3.9M | 1 | no | 0 | - | - | watch |
| `zbus_xml` | 5.2.1 | 2026-11-30 | 13.5M | 1 | no | 0 | - | - | watch |
| `zeno` | 0.3.3 | 2025-05-08 | 12.2M | 2 | no | 1 | - | - | watch |
| `zruntime` | 0.2.4 | 2026-12-11 | 3.9M | 1 | no | 43 | - | - | watch |
| `zune-core` | 0.4.12 | 2026-12-15 | 97.6M | 1 | no | 0 | - | - | watch |
| `zune-jpeg` | 0.4.21 | 2026-12-16 | 96.5M | 1 | no | 42 | - | - | watch |
| `accesskit_atspi_common` | 0.19.1 | 2026-12-06 | 10.5M | 2 | no | 0 | - | - | accept, audit pending (binding) |
| `accesskit_consumer` | 0.38.0 | 2026-12-06 | 19.4M | 2 | no | 0 | - | - | accept, audit pending (binding) |
| `accesskit_macos` | 0.26.3 | 2026-12-06 | 9.0M | 2 | no | 77 | - | - | accept, audit pending (binding) |
| `accesskit_unix` | 0.22.1 | 2026-12-06 | 11.1M | 2 | no | 0 | - | - | accept, audit pending (binding) |
| `accesskit_windows` | 0.34.0 | 2026-12-06 | 9.8M | 2 | no | 33 | - | - | accept, audit pending (binding) |
| `addr2line` | 0.27.1 | 2026-08-01 | 117.5M | 2 | no | 8 | - | - | accept, audit pending |
| `aes` | 0.8.4 | 2026-11-02 | 171.5M | 1+team | no; NCC Group 2020 | 110 | - | - | accept, audit pending |
| `async-fs` | 2.2.0 | 2026-12-05 | 22.2M | 0+team | no | 0 | - | - | accept, audit pending |
| `calloop` | 0.14.5 | 2026-10-01 | 37.6M | 1+team | no | 26 | - | - | accept, audit pending (binding) |
| `calloop-wayland-source` | 0.4.1 | 2026-12-08 | 33.2M | 4 | no | 0 | - | - | accept, audit pending (binding) |
| `cbc` | 0.1.2 | 2026-05-20 | 83.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `cbindgen` | 0.28.0 | 2026-06-09 | 23.2M | 2 | no | 0 | 1 extern | - | accept, audit pending |
| `crossbeam-queue` | 0.3.14 | 2026-09-05 | 146.6M | 2+team | no | 29 | - | 1 past | accept, audit pending |
| `fixedbitset` | 0.5.9 | 2026-11-08 | 189.5M | 3+team | no | 77 | - | - | accept, audit pending |
| `font-types` | 0.11.3 | 2026-10-15 | 45.4M | 7 | no | 3 | - | - | accept, audit pending |
| `fontdb` | 0.23.0 | 2026-07-29 | 26.3M | 2 | no | 3 | - | - | accept, audit pending |
| `futures-concurrency` | 7.7.1 | 2026-01-18 | 10.3M | 3 | no | 100 | - | - | accept, audit pending |
| `gif` | 0.13.3 | 2026-04-09 | 79.0M | 2+team | no | 0 | 1 extern | - | accept, audit pending |
| `gimli` | 0.34.0 | 2026-12-11 | 138.0M | 2 | no | 23 | - | - | accept, audit pending |
| `harfrust` | 0.5.2 | 2026-11-27 | 25.7M | 4 | no | 0 | - | - | accept, audit pending |
| `heapless` | 0.9.4 | 2026-11-18 | 75.6M | 3+team | no | 361 | 1 extern | 10 past | accept, audit pending |
| `hkdf` | 0.12.4 | 2026-03-30 | 160.8M | 1+team | no | 0 | - | - | accept, audit pending |
| `html5ever` | 0.27.0 | 2026-09-14 | 82.1M | 5+team | no | 0 | - | - | accept, audit pending |
| `icu_locale_fallback` | 2.4.0 | 2026-10-22 | 29.7M | 1+team | no | 1 | - | - | accept, audit pending |
| `icu_locale_fallback_data` | 2.4.0 | 2026-10-22 | 29.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `icu_segmenter` | 2.4.0 | 2026-10-22 | 29.9M | 1+team | no | 2 | - | - | accept, audit pending |
| `icu_segmenter_data` | 2.4.0 | 2026-10-22 | 29.5M | 1+team | no | 0 | - | - | accept, audit pending |
| `itertools` | 0.11.0 | 2026-12-13 | 575.1M | 3 | no | 5 | - | - | accept, audit pending |
| `itertools` | 0.13.0 | 2026-12-13 | 575.1M | 3 | no | 5 | - | - | accept, audit pending |
| `jni-sys` | 0.3.1 | 2026-03-22 | 133.3M | 2 | no | 235 | 1 extern | - | accept, audit pending (binding) |
| `kurbo` | 0.11.3 | 2026-12-17 | 44.8M | 9 | no | 0 | - | - | accept, audit pending |
| `kurbo` | 0.13.1 | 2026-12-17 | 44.8M | 9 | no | 0 | - | - | accept, audit pending |
| `mac-notification-sys` | 0.6.15 | 2026-12-07 | 5.9M | 2 | no | 20 | 2 C/asm files, 1 extern | - | accept, audit pending (binding) |
| `markup5ever` | 0.12.1 | 2026-09-11 | 82.7M | 1+team | no | 1 | - | - | accept, audit pending |
| `md-5` | 0.10.6 | 2026-03-27 | 198.4M | 1+team | no | 2 | - | - | accept, audit pending |
| `naga` | 30.0.2 | 2026-12-05 | 31.2M | 2+team | no | 0 | - | - | accept, audit pending (binding) |
| `naga-types` | 30.0.2 | 2026-12-05 | 14.7M | 1+team | no | 0 | - | - | accept, audit pending |
| `notify` | 8.2.2 | 2026-11-21 | 75.5M | 3+team | no | 40 | - | - | accept, audit pending |
| `objc2` | 0.5.3 | 2026-10-05 | 87.0M | 2 | no | 942 | 3 extern | - | accept, audit pending (binding) |
| `object` | 0.40.0 | 2026-12-08 | 187.5M | 2 | no | 20 | - | - | accept, audit pending |
| `oo7` | 0.6.0 | 2026-11-21 | 3.4M | 2 | no | 3 | - | - | accept, audit pending |
| `pathfinder_simd` | 0.5.6 | 2026-11-23 | 7.0M | 1+team | no | 1176 | 1 extern | - | accept, audit pending |
| `pbkdf2` | 0.12.2 | 2026-04-21 | 93.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `phf` | 0.11.3 | 2026-06-21 | 311.6M | 3 | no | 0 | - | - | accept, audit pending |
| `phf_codegen` | 0.11.3 | 2026-06-21 | 141.8M | 3 | no | 0 | - | - | accept, audit pending |
| `phf_generator` | 0.11.3 | 2026-06-21 | 217.3M | 3 | no | 0 | - | - | accept, audit pending |
| `phf_shared` | 0.11.3 | 2026-06-21 | 321.7M | 3 | no | 0 | - | - | accept, audit pending |
| `range-alloc` | 0.1.5 | 2026-02-27 | 14.4M | 3 | no | 0 | - | - | accept, audit pending |
| `read-fonts` | 0.37.0 | 2026-11-10 | 53.2M | 7 | no | 0 | - | - | accept, audit pending |
| `redox_users` | 0.4.6 | 2026-09-16 | 75.6M | 2 | no | 0 | - | - | accept, audit pending (binding) |
| `resvg` | 0.45.1 | 2026-12-07 | 26.3M | 5 | no | 0 | - | - | accept, audit pending |
| `resvg` | 0.46.0 | 2026-12-07 | 26.3M | 5 | no | 0 | - | - | accept, audit pending |
| `roxmltree` | 0.20.0 | 2026-12-11 | 62.9M | 2 | no | 0 | - | - | accept, audit pending |
| `roxmltree` | 0.21.2 | 2026-12-11 | 62.9M | 2 | no | 0 | - | - | accept, audit pending |
| `rust-i18n-macro` | 4.2.4 | 2026-09-29 | 3.1M | 2+team | no | 0 | - | - | accept, audit pending (proc-macro) |
| `rust-i18n-support` | 4.2.4 | 2026-09-29 | 3.1M | 2+team | no | 0 | - | 1 past | accept, audit pending |
| `serde_spanned` | 0.6.9 | 2026-11-06 | 323.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `shellexpand` | 3.1.2 | 2026-02-23 | 21.0M | 2 | no | 0 | - | - | accept, audit pending |
| `skrifa` | 0.40.0 | 2026-11-10 | 50.7M | 7 | no | 0 | - | - | accept, audit pending |
| `spin` | 0.10.1 | 2026-08-17 | 261.6M | 2 | no | 122 | - | 2 past | accept, audit pending |
| `spin` | 0.9.9 | 2026-08-17 | 261.6M | 2 | no | 122 | - | 2 past | accept, audit pending |
| `spirv` | 0.4.0+sdk-1.4.341.0 | 2026-03-13 | 28.1M | 7 | no | 414 | - | - | accept, audit pending |
| `string_cache` | 0.8.9 | 2026-08-21 | 89.8M | 8+team | no | 19 | - | - | accept, audit pending |
| `string_cache_codegen` | 0.5.4 | 2026-09-14 | 74.4M | 1+team | no | 0 | - | - | accept, audit pending |
| `svgtypes` | 0.15.3 | 2026-11-04 | 27.9M | 5 | no | 0 | - | - | accept, audit pending |
| `svgtypes` | 0.16.2 | 2026-11-04 | 27.9M | 5 | no | 0 | - | - | accept, audit pending |
| `swash` | 0.2.10 | 2026-12-14 | 12.2M | 3 | no | 54 | - | - | accept, audit pending |
| `system-configuration` | 0.6.1 | 2026-08-11 | 64.5M | 1+team | no | 46 | - | - | accept, audit pending (binding) |
| `taffy` | 0.15.1 | 2026-12-16 | 13.4M | 3 | no | 8 | - | - | accept, audit pending |
| `tendril` | 0.4.3 | 2026-07-06 | 71.6M | 1+team | no | 121 | - | - | accept, audit pending |
| `tiny-skia` | 0.11.4 | 2026-02-02 | 45.9M | 3 | no | 147 | - | - | accept, audit pending |
| `tiny-skia-path` | 0.11.4 | 2026-02-02 | 48.0M | 3 | no | 3 | - | - | accept, audit pending |
| `toml` | 0.8.23 | 2026-11-25 | 398.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `toml_datetime` | 0.6.11 | 2026-11-06 | 440.8M | 1+team | no | 0 | - | - | accept, audit pending |
| `toml_edit` | 0.22.27 | 2026-12-17 | 362.5M | 2+team | no | 18 | - | - | accept, audit pending |
| `unicode-script` | 0.5.9 | 2026-11-02 | 34.7M | 2+team | no | 0 | - | - | accept, audit pending |
| `usvg` | 0.45.1 | 2026-12-07 | 27.6M | 5 | no | 0 | - | - | accept, audit pending |
| `usvg` | 0.46.0 | 2026-12-07 | 27.6M | 5 | no | 0 | - | - | accept, audit pending |
| `wayland-cursor` | 0.31.14 | 2026-03-31 | 23.8M | 1+team | no | 0 | - | - | accept, audit pending (binding) |
| `wayland-protocols-plasma` | 0.3.12 | 2026-03-31 | 21.5M | 1+team | no | 0 | 1 C/asm files | - | accept, audit pending (binding) |
| `wgpu` | 30.0.2 | 2026-12-05 | 28.8M | 2+team | no | 141 | 97 extern | - | accept, audit pending |
| `wgpu-core` | 30.0.2 | 2026-12-05 | 29.2M | 2+team | no | 558 | - | - | accept, audit pending |
| `wgpu-core-deps-apple` | 30.0.2 | 2026-12-05 | 12.4M | 2+team | no | 0 | - | - | accept, audit pending |
| `wgpu-core-deps-emscripten` | 30.0.2 | 2026-12-05 | 9.8M | 2+team | no | 0 | - | - | accept, audit pending |
| `wgpu-core-deps-wasm` | 30.0.2 | 2026-12-05 | 6.4M | 2+team | no | 0 | - | - | accept, audit pending |
| `wgpu-core-deps-windows-linux-android` | 30.0.2 | 2026-11-12 | 21.6M | 2+team | no | 0 | - | - | accept, audit pending |
| `wgpu-hal` | 30.0.2 | 2026-12-05 | 28.1M | 2+team | no | 2554 | 3 extern | - | accept, audit pending (binding) |
| `wgpu-naga-bridge` | 30.0.2 | 2026-12-05 | 19.5M | 2+team | no | 0 | - | - | accept, audit pending |
| `wgpu-types` | 30.0.2 | 2026-12-05 | 30.1M | 2+team | no | 30 | - | - | accept, audit pending |
| `which` | 8.0.6 | 2026-12-04 | 101.0M | 2 | no | 2 | 2 extern | - | accept, audit pending |
| `xml-rs` | 0.8.29 | 2026-08-06 | 40.0M | 3 | no | 0 | - | - | accept, audit pending |
| `xml5ever` | 0.18.1 | 2026-09-11 | 20.0M | 3+team | no | 0 | - | - | accept, audit pending |
| `yeslogic-fontconfig-sys` | 6.0.1 | 2026-11-26 | 9.5M | 1+team | no | 1 | links `fontconfig` | - | accept, audit pending (binding) |
| `zed-font-kit` | 0.14.1-zed | 2026-12-09 | 2.1M | 3+team | no | 60 | 1 extern | - | accept, audit pending |
| `zed-xim` | 0.4.0-zed | 2026-12-09 | 1.7M | 3+team | no | 9 | - | - | accept, audit pending |
| `bit-set` | 0.10.0 | 2026-07-10 | 233.8M | 2+team | yes | 2 | - | - | accept |
| `bit-vec` | 0.9.1 | 2026-11-10 | 276.6M | 2+team | yes | 6 | - | - | accept |
| `bitflags` | 1.3.2 | 2026-09-10 | 737.8M | 1 | yes | 19 | - | - | accept |
| `cipher` | 0.4.4 | 2026-05-19 | 198.1M | 1+team | yes | 2 | - | - | accept |
| `core-text` | 21.0.0 | 2026-05-08 | 4.7M | 4+team | yes | 107 | 10 extern | - | accept (binding) |
| `etagere` | 0.2.15 | 2026-11-30 | 6.4M | 1 | yes | 10 | - | - | accept |
| `euclid` | 0.22.14 | 2026-03-18 | 62.0M | 5+team | yes | 44 | - | - | accept |
| `font-types` | 0.12.7 | 2026-10-15 | 45.4M | 7 | yes | 4 | - | - | accept |
| `hmac` | 0.12.1 | 2026-03-29 | 309.6M | 1+team | yes | 0 | - | - | accept |
| `inout` | 0.1.4 | 2026-11-07 | 189.6M | 1+team | yes | 22 | - | - | accept |
| `png` | 0.17.16 | 2026-02-14 | 155.1M | 2+team | yes | 0 | - | - | accept |
| `pollster` | 0.2.5 | 2026-11-18 | 32.5M | 1 | yes | 1 | - | - | accept |
| `read-fonts` | 0.41.0 | 2026-11-10 | 53.2M | 7 | yes | 0 | - | - | accept |
| `skrifa` | 0.44.0 | 2026-11-10 | 50.7M | 7 | yes | 0 | - | - | accept |
| `windows-link` | 0.1.3 | 2026-11-30 | 257.0M | 1 | yes | 0 | 1 extern | - | accept (binding) |
| `alloca` | 0.4.0 | 2023-08-03 | 32.2M | 1 | no | 7 | 1 C/asm files, 1 extern | - | not built |
| `anes` | 0.1.6 | 2025-07-01 | 86.8M | 2 | yes | 0 | - | - | not built |
| `block` | 0.1.6 | 2016-05-08 | 11.6M | 1 | no | 31 | - | - | not built |
| `block2` | 0.5.1 | 2025-10-04 | 78.3M | 2 | no | 81 | 5 extern | - | not built (binding) |
| `c-enum` | 0.2.3 | 2024-02-07 | 4.8M | 1 | no | 0 | - | - | not built |
| `ciborium` | 0.2.2 | 2024-01-24 | 105.4M | 1+team | no | 0 | - | - | not built |
| `ciborium-io` | 0.2.2 | 2024-01-24 | 105.5M | 1+team | yes | 0 | - | - | not built |
| `ciborium-ll` | 0.2.2 | 2024-01-24 | 105.5M | 1+team | yes | 0 | - | - | not built |
| `cocoa` | 0.25.0 | 2026-09-07 | 8.4M | 2+team | no | 1403 | - | - | not built (binding) |
| `cocoa-foundation` | 0.1.2 | 2025-05-23 | 7.2M | 1+team | no | 401 | 2 extern | - | not built (binding) |
| `core-graphics` | 0.23.2 | 2025-05-27 | 46.0M | 4+team | no | 224 | 14 extern | - | not built (binding) |
| `core-graphics-helmer-fork` | 0.24.0 | 2024-05-23 | 2.0M | 1 | no | 229 | 14 extern | - | not built (binding) |
| `core-graphics-types` | 0.1.3 | 2024-08-11 | 45.0M | 1+team | yes | 9 | 1 extern | - | not built (binding) |
| `criterion` | 0.8.2 | 2026-02-04 | 97.5M | 3+team | no | 7 | - | - | not built |
| `criterion-plot` | 0.8.2 | 2026-02-04 | 101.0M | 4+team | no | 0 | - | - | not built |
| `dispatch` | 0.2.0 | 2020-01-19 | 15.8M | 1 | no | 52 | - | - | not built |
| `gpui-pre-bench-metrics` | 0.3.14 | 2026-12-07 | 605k | 1 | no | 15 | 1 extern | - | not built |
| `malloc_buf` | 0.0.6 | 2017-02-20 | 12.2M | 1 | yes | 6 | - | - | not built |
| `ntapi` | 0.4.3 | 2026-02-10 | 35.1M | 1 | no | 29 | 163 extern | - | not built (binding) |
| `objc` | 0.2.7 | 2019-10-18 | 12.0M | 1 | no | 133 | - | - | not built (binding) |
| `objc-foundation` | 0.1.1 | 2016-06-19 | 3.9M | 1 | no | 70 | - | - | not built (binding) |
| `objc2-core-data` | 0.2.2 | 2025-10-04 | 41.6M | 2 | no | 1163 | 92 extern | - | not built (binding) |
| `objc2-core-image` | 0.2.2 | 2025-10-04 | 41.9M | 2 | no | 683 | 243 extern | - | not built (binding) |
| `objc2-metal` | 0.2.2 | 2025-10-04 | 31.7M | 2 | no | 1978 | 38 extern | - | not built (binding) |
| `objc2-quartz-core` | 0.2.2 | 2025-10-04 | 52.8M | 2 | no | 728 | 120 extern | - | not built (binding) |
| `objc_exception` | 0.1.2 | 2019-11-24 | 4.0M | 1 | no | 4 | 1 C/asm files | - | not built |
| `objc_id` | 0.1.1 | 2018-07-22 | 4.2M | 1 | no | 17 | - | - | not built |
| `page_size` | 0.6.0 | 2023-08-03 | 41.6M | 1 | no | 6 | - | - | not built |
| `perf-event-data` | 0.1.8 | 2025-01-21 | 4.8M | 1 | no | 26 | - | - | not built |
| `perf-event-open-sys2` | 5.0.6 | 2024-11-20 | 4.8M | 1 | no | 855 | 1 C/asm files | - | not built |
| `perf-event2` | 0.7.4 | 2024-05-30 | 1.4M | 1 | no | 54 | - | - | not built |
| `plotters` | 0.3.7 | 2024-09-08 | 80.4M | 2 | no | 1 | - | - | not built |
| `plotters-backend` | 0.3.7 | 2024-09-08 | 79.9M | 2 | no | 0 | - | - | not built |
| `plotters-svg` | 0.3.7 | 2024-09-08 | 79.6M | 2 | no | 0 | - | - | not built |
| `screencapturekit` | 0.2.8 | 2026-12-10 | 2.6M | 1 | no | 0 | - | - | not built |
| `screencapturekit-sys` | 0.2.8 | 2024-04-29 | 1.9M | 1 | no | 66 | 5 extern | - | not built |
| `sysinfo` | 0.31.4 | 2026-11-30 | 73.7M | 1 | no | 341 | 1 C/asm files, 6 extern | - | not built |
| `tao-core-video-sys` | 0.2.0 | 2022-01-10 | 1.9M | 1 | no | 1 | 18 extern | - | not built |
| `termcolor` | 1.4.1 | 2024-01-10 | 119.6M | 1 | no | 0 | - | - | not built |
| `tinytemplate` | 1.2.1 | 2021-03-04 | 91.6M | 1+team | no | 0 | - | - | not built |
| `windows` | 0.57.0 | 2026-11-30 | 142.6M | 1 | no | 236310 | - | 1 past | not built (binding) |
| `windows` | 0.61.3 | 2026-11-30 | 142.6M | 1 | no | 326480 | - | 1 past | not built (binding) |
| `windows-capture` | 1.5.0 | 2026-08-08 | 2.6M | 1 | no | 86 | - | - | not built (binding) |
| `windows-collections` | 0.2.0 | 2026-11-30 | 85.9M | 1 | no | 147 | - | - | not built (binding) |
| `windows-core` | 0.57.0 | 2026-11-30 | 210.0M | 1 | no | 431 | 2 extern | - | not built (binding) |
| `windows-core` | 0.61.2 | 2026-11-30 | 210.0M | 1 | no | 220 | - | - | not built (binding) |
| `windows-future` | 0.2.1 | 2026-11-30 | 86.1M | 1 | no | 199 | - | - | not built (binding) |
| `windows-implement` | 0.57.0 | 2026-11-30 | 175.0M | 1 | no | 14 | - | - | not built (binding, proc-macro) |
| `windows-interface` | 0.57.0 | 2026-11-30 | 173.1M | 1 | no | 16 | - | - | not built (binding, proc-macro) |
| `windows-numerics` | 0.2.0 | 2026-11-30 | 85.8M | 1 | no | 3 | - | - | not built (binding) |
| `windows-result` | 0.1.2 | 2026-11-30 | 207.5M | 1 | no | 27 | - | - | not built (binding) |
| `windows-strings` | 0.4.2 | 2026-11-30 | 194.8M | 1 | no | 71 | 2 extern | - | not built (binding) |
| `windows-threading` | 0.1.0 | 2026-11-30 | 84.9M | 1 | no | 18 | - | - | not built (binding) |
| `x11` | 2.21.0 | 2023-01-18 | 23.4M | 3 | no | 186 | 1 extern | - | not built (binding) |
| `xcb` | 1.7.1 | 2026-08-09 | 5.0M | 1 | no | 203 | 1 extern | 3 past | not built (binding) |
| `zed-scap` | 0.0.8-zed | 2026-12-09 | 2.1M | 3+team | no | 38 | 1 extern | - | not built |

#### root: matrix-sdk family (matrix-sdk*, ruma)

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `assert-json-diff` | 2.0.2 | 2022-06-29 | 62.8M | 1 | no | 0 | - | - | review |
| `assert_matches` | 1.5.0 | 2021-02-05 | 19.0M | 1 | no | 0 | - | - | review |
| `assign` | 1.1.1 | 2020-12-30 | 779k | 2 | no | 0 | - | - | review |
| `async-stream` | 0.3.6 | 2024-10-01 | 109.8M | 1+team | no | 2 | - | - | review |
| `async-stream-impl` | 0.3.6 | 2024-10-01 | 109.8M | 1+team | no | 3 | - | - | review (proc-macro) |
| `bs58` | 0.5.1 | 2024-03-19 | 105.1M | 1 | no | 1 | - | - | review |
| `census` | 0.4.2 | 2024-01-26 | 7.2M | 1 | no | 0 | - | - | review |
| `curve25519-dalek-derive` | 0.1.1 | 2023-10-31 | 109.2M | 1 | no | 5 | - | - | review (proc-macro) |
| `date_header` | 1.0.5 | 2023-08-14 | 737k | 1 | no | 0 | - | - | review |
| `fallible-iterator` | 0.3.0 | 2023-05-22 | 147.9M | 2 | yes | 0 | - | - | review |
| `fallible-streaming-iterator` | 0.1.9 | 2018-05-02 | 90.9M | 1 | yes | 0 | - | - | review |
| `fastdivide` | 0.4.2 | 2024-11-01 | 7.2M | 1 | no | 0 | - | - | review |
| `fuzzy-matcher` | 0.3.7 | 2020-10-04 | 10.5M | 1 | no | 0 | - | - | review |
| `growable-bloom-filter` | 2.1.1 | 2024-10-06 | 1.6M | 1 | no | 0 | - | - | review |
| `htmlescape` | 0.3.1 | 2017-04-02 | 8.0M | 1 | no | 0 | - | - | review |
| `ident_case` | 1.0.1 | 2019-03-18 | 200.6M | 1 | yes | 0 | - | - | review |
| `js_int` | 0.2.2 | 2022-03-23 | 824k | 1+team | no | 0 | - | - | review |
| `language-tags` | 0.3.2 | 2021-05-24 | 16.4M | 1 | no | 3 | - | - | review |
| `levenshtein_automata` | 0.2.1 | 2021-05-18 | 7.6M | 1 | no | 0 | - | - | review |
| `maplit` | 1.0.2 | 2019-08-24 | 32.6M | 1+team | no | 0 | - | - | review |
| `matrix-sdk-search` | 0.20.0 | 2026-12-17 | 10k | 1 | no | 0 | - | - | review |
| `measure_time` | 0.9.0 | 2024-12-09 | 7.3M | 1 | no | 0 | - | - | review |
| `serde-tuple-vec-map` | 1.0.1 | 2022-04-04 | 1.6M | 1 | yes | 0 | - | - | review |
| `strass` | 0.2.2 | 2026-09-22 | 90k | 1 | no | 0 | - | - | review |
| `tantivy-fst` | 0.5.0 | 2023-11-21 | 7.1M | 2 | no | 0 | - | - | review |
| `utf8-ranges` | 1.0.5 | 2022-04-04 | 11.9M | 1 | no | 0 | - | - | review |
| `vcpkg` | 0.2.15 | 2021-06-19 | 213.6M | 4+team | yes | 0 | - | - | review |
| `anymap3` | 1.1.0 | 2026-06-14 | 4.3M | 1 | no | 22 | - | - | watch |
| `as_variant` | 1.3.0 | 2025-03-26 | 792k | 1 | no | 0 | - | - | watch |
| `async-rx` | 0.2.1 | 2026-05-02 | 223k | 2 | no | 0 | - | - | watch |
| `async_cell` | 0.2.3 | 2025-07-10 | 3.9M | 1 | no | 0 | - | - | watch |
| `backon` | 1.6.0 | 2026-12-16 | 57.9M | 1 | no | 6 | - | - | watch |
| `const_panic` | 0.2.17 | 2026-08-17 | 10.3M | 1 | no | 8 | - | - | watch |
| `darling` | 0.24.1 | 2026-08-20 | 330.9M | 1 | no | 0 | - | - | watch |
| `darling_core` | 0.24.1 | 2026-08-20 | 331.0M | 1 | no | 0 | - | - | watch |
| `darling_macro` | 0.24.1 | 2026-08-20 | 330.8M | 1 | no | 0 | - | - | watch (proc-macro) |
| `deadpool-sync` | 0.2.0 | 2026-02-17 | 939k | 2+team | no | 0 | - | - | watch |
| `decancer` | 4.0.0 | 2026-09-16 | 725k | 1 | no | 0 | - | - | watch |
| `downcast-rs` | 2.0.2 | 2025-09-01 | 84.2M | 1 | no | 0 | - | - | watch |
| `emojis` | 0.9.1 | 2026-10-17 | 3.6M | 1 | no | 0 | - | - | watch |
| `erased-serde` | 0.4.11 | 2026-12-15 | 89.9M | 1 | no | 108 | - | - | watch |
| `eyeball-im-util` | 0.11.0 | 2026-08-12 | 213k | 2 | no | 0 | - | - | watch |
| `fiat-crypto` | 0.3.0 | 2025-06-04 | 67.6M | 1 | yes | 0 | - | - | watch |
| `frostem` | 1.20260821.8 | 2026-12-18 | 2.2M | 1 | no | 0 | - | - | watch |
| `fs4` | 0.13.1 | 2026-12-02 | 25.2M | 1 | no | 13 | - | - | watch |
| `generator` | 0.8.12 | 2026-12-18 | 27.2M | 1 | no | 126 | 12 C/asm files, 9 extern | 2 past | watch |
| `hpke` | 0.14.1 | 2026-12-13 | 19.6M | 1 | no | 0 | - | - | watch |
| `js_option` | 0.2.0 | 2025-09-14 | 1.3M | 1+team | no | 0 | - | - | watch |
| `konst` | 0.4.3 | 2026-04-16 | 34.0M | 1 | no | 67 | - | - | watch |
| `lru` | 0.18.5 | 2026-11-23 | 166.0M | 1 | no | 94 | - | 3 past | watch |
| `lz4_flex` | 0.14.2 | 2026-11-15 | 62.2M | 1 | no | 75 | - | 1 past | watch |
| `matchit` | 0.8.4 | 2026-04-08 | 213.4M | 1 | no | 6 | - | - | watch |
| `matrix-pickle` | 0.2.3 | 2026-07-06 | 1.0M | 1 | no | 0 | - | - | watch |
| `matrix-pickle-derive` | 0.2.3 | 2026-07-06 | 1.0M | 1 | no | 0 | - | - | watch (proc-macro) |
| `mime2ext` | 0.1.54 | 2025-03-18 | 738k | 1+team | no | 0 | - | - | watch |
| `minicov` | 0.3.8 | 2026-08-14 | 10.1M | 1 | no | 13 | 14 C/asm files, 1 extern | - | watch |
| `murmurhash32` | 0.4.0 | 2026-04-09 | 7.2M | 1 | no | 0 | - | - | watch |
| `oauth2` | 5.0.0 | 2025-01-21 | 22.9M | 1 | no | 0 | - | - | watch |
| `oauth2-reqwest` | 0.1.0-alpha.3 | 2026-02-22 | 959k | 1 | no | 0 | - | - | watch |
| `oneshot` | 0.1.13 | 2026-02-23 | 13.7M | 1 | no | 84 | - | 1 past | watch |
| `ownedbytes` | 0.9.0 | 2025-04-09 | 6.6M | 2 | no | 1 | - | - | watch |
| `prettyplease` | 0.3.0 | 2026-07-18 | 198.9M | 1 | no | 0 | links `prettyplease03` | - | watch |
| `qrcode` | 0.14.1 | 2026-11-19 | 11.9M | 1 | no | 0 | - | - | watch |
| `serde_html_form` | 0.4.1 | 2026-11-27 | 12.4M | 1 | no | 3 | - | - | watch |
| `sketches-ddsketch` | 0.4.2 | 2026-10-25 | 36.5M | 1 | no | 0 | - | - | watch |
| `typeid` | 1.0.3 | 2025-03-04 | 83.2M | 1 | no | 8 | - | - | watch |
| `typetag` | 0.2.23 | 2026-07-18 | 18.8M | 1 | no | 0 | - | - | watch |
| `typetag-impl` | 0.2.23 | 2026-07-18 | 18.8M | 1 | no | 0 | - | - | watch (proc-macro) |
| `typewit` | 1.15.2 | 2026-04-14 | 9.8M | 1 | no | 45 | - | - | watch |
| `ulid` | 3.0.0 | 2026-07-16 | 25.5M | 1 | no | 2 | - | - | watch |
| `unwrap-infallible` | 1.0.0 | 2025-12-06 | 1.9M | 1 | no | 0 | - | - | watch |
| `wildmatch` | 2.7.0 | 2026-10-20 | 7.2M | 1 | no | 0 | - | - | watch |
| `windows-core` | 0.100.0 | 2026-11-30 | 210.0M | 1 | no | 293 | - | - | watch (binding) |
| `windows-implement` | 0.100.0 | 2026-11-30 | 175.0M | 1 | no | 16 | - | - | watch (binding, proc-macro) |
| `windows-interface` | 0.100.0 | 2026-11-30 | 173.1M | 1 | no | 24 | - | - | watch (binding, proc-macro) |
| `windows-link` | 0.100.0 | 2026-11-30 | 257.0M | 1 | no | 6 | - | - | watch (binding) |
| `windows-result` | 0.100.0 | 2026-11-30 | 207.5M | 1 | no | 26 | - | - | watch (binding) |
| `windows-strings` | 0.100.0 | 2026-11-30 | 194.8M | 1 | no | 76 | 2 extern | - | watch (binding) |
| `windows-sys` | 0.59.0 | 2026-11-30 | 619.6M | 1 | no | 3603 | - | - | watch (binding) |
| `wiremock` | 0.6.5 | 2025-08-24 | 46.1M | 1 | no | 0 | - | - | watch |
| `zstd` | 0.14.4 | 2026-11-24 | 165.3M | 1 | no | 3 | - | 3 past | watch |
| `zstd-safe` | 8.3.0 | 2026-11-24 | 168.8M | 1 | no | 184 | - | 12 past | watch |
| `zstd-sys` | 2.1.3+zstd.1.5.7 | 2026-11-24 | 145.9M | 1 | no | 18 | links `zstd`, 101 C/asm files, 476 extern | 1 past | watch |
| `axum` | 0.8.9 | 2026-04-14 | 212.3M | 2+team | no | 0 | - | - | accept, audit pending |
| `axum-core` | 0.5.6 | 2025-12-27 | 210.7M | 2+team | no | 0 | - | 1 past | accept, audit pending |
| `base16ct` | 1.0.0 | 2026-01-03 | 129.5M | 2+team | no | 4 | - | - | accept, audit pending |
| `bitpacking` | 0.9.3 | 2026-01-08 | 8.8M | 2 | no | 135 | - | - | accept, audit pending |
| `bon` | 3.10.3 | 2026-12-17 | 35.6M | 2 | no | 0 | - | - | accept, audit pending |
| `bon-macros` | 3.10.3 | 2026-12-17 | 35.6M | 2 | no | 6 | - | - | accept, audit pending (proc-macro) |
| `bytesize` | 2.7.0 | 2026-12-12 | 29.1M | 2 | no | 0 | - | - | accept, audit pending |
| `crossbeam-channel` | 0.5.17 | 2026-09-05 | 197.9M | 3+team | no | 66 | - | 3 past | accept, audit pending |
| `ctr` | 0.10.1 | 2026-05-20 | 115.4M | 1+team | no | 0 | - | - | accept, audit pending |
| `curve25519-dalek` | 5.1.0 | 2026-11-29 | 142.0M | 1+team | no; Quarkslab 2019 | 35 | - | 2 past | accept, audit pending |
| `datasketches` | 0.5.0 | 2026-12-04 | 6.9M | 2 | no | 0 | - | - | accept, audit pending |
| `deadpool` | 0.12.3 | 2026-08-26 | 66.2M | 2+team | no | 0 | - | - | accept, audit pending |
| `deadpool` | 0.13.1 | 2026-08-26 | 66.2M | 2+team | no | 0 | - | - | accept, audit pending |
| `deadpool-runtime` | 0.1.4 | 2026-02-03 | 63.5M | 2+team | no | 0 | - | - | accept, audit pending |
| `deadpool-runtime` | 0.3.1 | 2026-02-03 | 63.5M | 2+team | no | 0 | - | - | accept, audit pending |
| `ed25519` | 3.0.0 | 2026-05-03 | 115.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `ed25519-dalek` | 3.0.0 | 2026-07-06 | 114.3M | 1+team | no; Quarkslab 2019 | 0 | - | 1 past | accept, audit pending |
| `gloo-timers` | 0.3.0 | 2026-11-15 | 33.1M | 2 | no | 0 | 1 extern | - | accept, audit pending (binding) |
| `gloo-timers` | 0.4.1 | 2026-11-15 | 33.1M | 2 | no | 1 | 1 extern | - | accept, audit pending (binding) |
| `hashlink` | 0.12.2 | 2026-12-09 | 194.5M | 2 | no | 104 | - | - | accept, audit pending |
| `itertools` | 0.15.0 | 2026-12-13 | 575.1M | 3 | partial | 10 | - | - | accept, audit pending |
| `libsqlite3-sys` | 0.39.1 | 2026-12-10 | 151.4M | 2 | no | 4171 | links `sqlite3`, 6 C/asm files, 994 extern | 2 past | accept, audit pending |
| `loom` | 0.7.3 | 2026-11-08 | 25.5M | 1+team | no | 49 | - | - | accept, audit pending |
| `matrix-sdk-common` | 0.20.0 | 2026-12-17 | 547k | 2+team | no | 27 | 1 extern | - | accept, audit pending |
| `matrix-sdk-crypto` | 0.20.0 | 2026-12-17 | 510k | 2+team | no | 2 | - | 6 past | accept, audit pending |
| `matrix-sdk-qrcode` | 0.20.0 | 2026-12-17 | 49k | 3+team | no | 0 | - | - | accept, audit pending |
| `matrix-sdk-sqlite` | 0.20.0 | 2026-12-17 | 401k | 2+team | no | 0 | - | 1 past | accept, audit pending |
| `matrix-sdk-store-encryption` | 0.20.0 | 2026-12-17 | 524k | 3+team | no | 0 | - | - | accept, audit pending |
| `matrix-sdk-test-macros` | 0.20.0 | 2026-12-17 | 101k | 1+team | no | 0 | - | - | accept, audit pending (proc-macro) |
| `pbkdf2` | 0.13.0 | 2026-04-21 | 93.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `prost` | 0.14.6 | 2026-11-12 | 214.1M | 1+team | no | 12 | - | 1 past | accept, audit pending |
| `prost-derive` | 0.14.6 | 2026-11-12 | 209.8M | 1+team | no | 0 | - | - | accept, audit pending (proc-macro) |
| `ruma-client-api` | 0.26.0 | 2026-11-16 | 659k | 2+team | no | 0 | - | - | accept, audit pending |
| `ruma-common` | 0.21.0 | 2026-11-16 | 710k | 1+team | no | 12 | - | - | accept, audit pending |
| `ruma-events` | 0.36.0 | 2026-11-16 | 665k | 2+team | no | 0 | - | - | accept, audit pending |
| `ruma-html` | 0.10.0 | 2026-11-16 | 590k | 1+team | no | 0 | - | - | accept, audit pending |
| `ruma-identifiers-validation` | 0.14.1 | 2026-11-16 | 694k | 1+team | no | 0 | - | 2 past | accept, audit pending |
| `ruma-macros` | 0.20.3 | 2026-11-16 | 705k | 1+team | no | 7 | - | - | accept, audit pending (proc-macro) |
| `rusqlite` | 0.41.1 | 2026-12-10 | 87.2M | 2 | no | 487 | - | 2 past | accept, audit pending |
| `serdect` | 0.4.3 | 2026-05-04 | 53.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `signature` | 3.0.0 | 2026-05-02 | 208.4M | 2+team | no | 0 | - | - | accept, audit pending |
| `tantivy` | 0.27.0 | 2026-10-17 | 6.7M | 2 | no | 18 | - | - | accept, audit pending |
| `tantivy-bitpacker` | 0.27.0 | 2026-10-16 | 6.7M | 2 | no | 30 | - | - | accept, audit pending |
| `tantivy-columnar` | 0.27.0 | 2026-10-17 | 6.6M | 2 | no | 6 | - | - | accept, audit pending |
| `tantivy-common` | 0.27.0 | 2026-10-16 | 6.7M | 2 | no | 5 | - | - | accept, audit pending |
| `tantivy-query-grammar` | 0.27.0 | 2026-10-16 | 6.7M | 2 | no | 0 | - | - | accept, audit pending |
| `tantivy-sstable` | 0.27.0 | 2026-10-16 | 6.6M | 2 | no | 0 | - | - | accept, audit pending |
| `tantivy-stacker` | 0.27.0 | 2026-10-17 | 6.6M | 2 | no | 10 | - | - | accept, audit pending |
| `tantivy-tokenizer-api` | 0.7.0 | 2026-03-31 | 6.7M | 2 | no | 0 | - | - | accept, audit pending |
| `tokio-stream` | 0.1.19 | 2026-07-22 | 198.2M | 2+team | no | 4 | - | - | accept, audit pending |
| `wasm-bindgen-test` | 0.3.80 | 2026-10-30 | 13.4M | 3+team | no | 14 | 8 extern | - | accept, audit pending (binding) |
| `wasm-bindgen-test-macro` | 0.3.80 | 2026-10-30 | 13.4M | 3+team | no | 0 | - | - | accept, audit pending (binding, proc-macro) |
| `wasm-bindgen-test-shared` | 0.2.130 | 2026-10-30 | 13.1M | 2+team | no | 0 | - | - | accept, audit pending (binding) |
| `x25519-dalek` | 3.0.0 | 2026-07-06 | 50.5M | 1+team | no; Quarkslab 2019 | 0 | - | - | accept, audit pending |
| `rmp` | 0.8.15 | 2025-12-23 | 41.4M | 2+team | yes | 1 | - | - | accept |
| `rmp-serde` | 1.3.1 | 2025-12-23 | 37.7M | 2 | yes | 0 | - | 1 past | accept |
| `vodozemac` | 0.11.2 | 2026-12-02 | 1.0M | 2 | no; Least Authority 2022 | 0 | - | 5 past | accept |
| `accessory` | 2.1.1 | 2026-08-11 | 1.3M | 1 | no | 12 | - | - | not built (proc-macro) |
| `delegate-display` | 3.0.1 | 2026-08-11 | 1.3M | 1 | no | 0 | - | - | not built (proc-macro) |
| `der` | 0.8.3 | 2026-10-25 | 222.5M | 1+team | no | 4 | - | - | not built |
| `derivative` | 2.2.0 | 2021-01-23 | 33.9M | 1 | no | 0 | - | 1 past | not built (proc-macro) |
| `derive_more` | 1.0.0 | 2025-12-22 | 195.6M | 1 | no | 0 | - | - | not built |
| `derive_more-impl` | 1.0.0 | 2025-12-22 | 162.5M | 1 | no | 0 | - | - | not built (proc-macro) |
| `fancy_constructor` | 2.1.1 | 2026-08-10 | 1.3M | 1 | no | 0 | - | - | not built (proc-macro) |
| `gloo-utils` | 0.3.1 | 2026-11-15 | 10.8M | 2 | no | 0 | - | - | not built (binding) |
| `http-auth` | 0.1.10 | 2024-08-31 | 7.5M | 1 | no | 0 | - | - | not built |
| `impartial-ord` | 2.0.0 | 2026-08-10 | 1.2M | 1 | no | 0 | - | - | not built (proc-macro) |
| `macroific` | 2.0.0 | 2026-09-10 | 1.9M | 1 | no | 0 | - | - | not built |
| `macroific` | 3.1.0 | 2026-09-10 | 1.9M | 1 | no | 0 | - | - | not built |
| `macroific_attr_parse` | 2.0.0 | 2026-09-10 | 1.9M | 1 | no | 0 | - | - | not built |
| `macroific_attr_parse` | 3.1.0 | 2026-09-10 | 1.9M | 1 | no | 0 | - | - | not built |
| `macroific_core` | 2.0.0 | 2026-09-10 | 1.9M | 1 | no | 0 | - | - | not built |
| `macroific_core` | 3.1.0 | 2026-09-10 | 1.9M | 1 | no | 0 | - | - | not built |
| `macroific_macro` | 2.0.0 | 2026-09-10 | 1.9M | 1 | no | 0 | - | - | not built (proc-macro) |
| `macroific_macro` | 3.1.0 | 2026-09-10 | 1.9M | 1 | no | 0 | - | - | not built (proc-macro) |
| `matrix-sdk-indexeddb` | 0.20.0 | 2026-12-17 | 478k | 3+team | no | 0 | - | - | not built |
| `matrix_indexed_db_futures` | 0.7.0 | 2025-12-03 | 559k | 2 | no | 4 | 5 extern | - | not built |
| `matrix_indexed_db_futures_macros_internal` | 1.0.0 | 2025-12-03 | 558k | 2 | no | 0 | - | - | not built (proc-macro) |
| `pkcs8` | 0.11.0 | 2026-04-27 | 177.5M | 2+team | no | 0 | - | - | not built |
| `ruma-federation-api` | 0.17.0 | 2026-11-16 | 378k | 1+team | no | 0 | - | - | not built |
| `ruma-signatures` | 0.23.0 | 2026-11-16 | 342k | 2+team | no | 0 | - | - | not built |
| `sealed` | 0.6.0 | 2026-07-22 | 7.2M | 1 | no | 0 | - | - | not built (proc-macro) |
| `sealed` | 0.7.0 | 2026-07-22 | 7.2M | 1 | no | 0 | - | - | not built (proc-macro) |
| `serde-wasm-bindgen` | 0.6.5 | 2024-02-27 | 21.9M | 1 | no | 3 | 2 extern | - | not built |
| `spki` | 0.8.1 | 2026-10-05 | 197.1M | 1+team | no | 0 | - | - | not built |
| `syn` | 1.0.109 | 2026-11-09 | 1156.9M | 1 | no | 27 | 3 extern | - | not built |
| `wasm_evt_listener` | 0.1.0 | 2024-10-26 | 886k | 1 | no | 0 | - | - | not built |

#### root: `jsonschema`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `num-cmp` | 0.1.0 | 2017-03-02 | 54.2M | 1 | no | 0 | - | - | review |
| `uuid-simd` | 0.8.0 | 2022-12-28 | 50.3M | 1 | no | 43 | - | - | review |
| `vsimd` | 0.8.0 | 2022-12-28 | 106.0M | 1 | no | 489 | - | - | review |
| `borrow-or-share` | 0.2.4 | 2025-11-02 | 59.2M | 1 | no | 0 | - | - | watch |
| `bytecount` | 0.6.9 | 2025-06-03 | 76.8M | 1 | no | 43 | - | - | watch |
| `email_address` | 0.2.10 | 2026-12-18 | 64.9M | 1 | no | 0 | - | - | watch |
| `fluent-uri` | 0.4.1 | 2025-11-04 | 70.9M | 1 | no | 0 | - | - | watch |
| `fraction` | 0.17.0 | 2026-12-14 | 58.3M | 1 | no | 5 | - | - | watch |
| `jsonschema-regex` | 0.63.2 | 2026-12-14 | 28.7M | 1 | no | 0 | - | - | watch |
| `jsonschema-value` | 0.63.2 | 2026-12-14 | 24.7M | 1 | no | 157 | - | - | watch |
| `micromap` | 0.3.0 | 2026-03-11 | 38.9M | 1 | no | 63 | - | - | watch |
| `outref` | 0.5.2 | 2025-01-15 | 108.5M | 1 | no | 19 | - | - | watch |
| `referencing` | 0.63.2 | 2026-12-14 | 54.1M | 1 | no | 0 | - | - | watch |
| `unicode-general-category` | 1.1.0 | 2025-09-16 | 61.4M | 1+team | no | 0 | - | - | watch |
| `fancy-regex` | 0.20.2 | 2026-12-03 | 143.9M | 3+team | no | 0 | - | - | accept, audit pending |
| `bit-set` | 0.8.0 | 2026-07-10 | 233.8M | 2+team | yes | 2 | - | - | accept |
| `bit-vec` | 0.8.0 | 2026-11-10 | 276.6M | 2+team | yes | 6 | - | - | accept |

#### root: `xa11y`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `funty` | 2.0.0 | 2023-01-29 | 82.1M | 1+team | no | 0 | - | - | review |
| `tap` | 1.0.1 | 2021-02-13 | 85.9M | 2 | yes | 0 | - | - | review |
| `wyz` | 0.5.1 | 2022-11-16 | 82.5M | 1 | no | 17 | - | - | review |
| `xa11y-core` | 0.16.2 | 2026-12-15 | 23k | 1 | no | 3 | 2 extern | - | review |
| `xa11y-linux` | 0.16.2 | 2026-12-15 | 18k | 1 | no | 0 | - | - | review |
| `xa11y-macos` | 0.16.2 | 2026-12-15 | 13k | 1 | no | 216 | 1 C/asm files, 8 extern | - | review |
| `xa11y-windows` | 0.16.2 | 2026-12-15 | 13k | 1 | no | 613 | - | - | review |
| `evdev` | 0.13.2 | 2025-09-15 | 1.3M | 2 | no | 69 | - | - | watch |
| `radium` | 0.7.0 | 2025-07-09 | 83.4M | 2+team | no | 0 | - | - | watch |
| `x11rb` | 0.14.0 | 2026-07-16 | 48.4M | 1 | no | 66 | 1 extern | - | watch (binding) |
| `x11rb-protocol` | 0.14.0 | 2026-07-16 | 48.3M | 1 | no | 0 | - | - | watch (binding) |
| `xkbcommon` | 0.9.0 | 2025-08-09 | 7.2M | 1 | no | 96 | 3 extern | - | watch (binding) |
| `bitvec` | 1.1.1 | 2026-06-18 | 85.6M | 1+team | no | 444 | - | 1 past | accept, audit pending |
| `nix` | 0.29.0 | 2026-11-17 | 316.9M | 1+team | no | 810 | 1 extern | 1 past | accept, audit pending (binding) |
| `nix` | 0.31.4 | 2026-11-17 | 316.9M | 1+team | no | 891 | 1 extern | 1 past | accept, audit pending (binding) |

#### root: `lopdf`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `stringprep` | 0.1.5 | 2024-05-25 | 109.2M | 1 | no | 0 | - | - | review |
| `alloc-no-stdlib` | 2.0.4 | 2026-06-14 | 119.9M | 1 | no | 8 | - | - | watch |
| `alloc-stdlib` | 0.2.4 | 2026-06-14 | 120.4M | 1 | no | 2 | - | - | watch |
| `brotli-decompressor` | 5.0.3 | 2026-12-04 | 131.4M | 1 | no | 64 | - | - | watch |
| `ecb` | 0.2.1 | 2026-08-21 | 19.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `md-5` | 0.11.0 | 2026-03-27 | 198.4M | 1+team | no | 1 | - | - | accept, audit pending |
| `weezl` | 0.2.1 | 2026-05-15 | 93.4M | 1+team | no | 0 | - | - | accept, audit pending |

#### root: `vstd`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `verus_builtin` | 0.0.0-2026-11-22-0344 | 2026-12-13 | 3.7M | 2 | no | 54 | - | - | accept, audit pending |
| `verus_builtin_macros` | 0.0.0-2026-11-22-0344 | 2026-12-13 | 4.0M | 2 | no | 4 | - | - | accept, audit pending (proc-macro) |
| `verus_prettyplease` | 0.0.0-2026-11-01-0251 | 2026-12-06 | 4.0M | 2 | no | 0 | links `prettyplease-verus02` | - | accept, audit pending |
| `verus_state_machines_macros` | 0.0.0-2026-11-22-0344 | 2026-12-06 | 3.8M | 2 | no | 0 | - | - | accept, audit pending (proc-macro) |
| `verus_syn` | 0.0.0-2026-11-01-0251 | 2026-12-06 | 4.0M | 2 | no | 39 | 3 extern | - | accept, audit pending |
| `convert_case` | 0.4.0 | 2026-08-27 | 210.9M | 1 | yes | 0 | - | - | accept |
| `synstructure` | 0.13.2 | 2026-07-30 | 398.2M | 1 | yes | 5 | - | - | accept |

#### root: `argon2`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `blake2` | 0.11.0 | 2026-08-26 | 76.8M | 1+team | no | 1 | - | 1 past | accept, audit pending |
| `password-hash` | 0.6.1 | 2026-04-08 | 60.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `phc` | 0.6.1 | 2026-03-09 | 16.2M | 1+team | no | 0 | - | - | accept, audit pending |

#### root: `nom-exif`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `iso6709parse` | 0.1.2 | 2025-08-03 | 165k | 1 | no | 0 | - | - | watch |
| `geo-types` | 0.7.20 | 2026-11-26 | 8.7M | 2+team | no | 3 | - | - | accept, audit pending |
| `approx` | 0.5.1 | 2026-12-01 | 75.2M | 3 | no | 0 | - | - | not built |

#### root: `yaml-edit`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `countme` | 3.0.1 | 2022-03-08 | 12.4M | 1 | no | 1 | 1 extern | - | review |
| `text-size` | 1.1.1 | 2023-06-30 | 10.0M | 1 | no | 0 | - | - | review |
| `rowan` | 0.16.1 | 2026-10-21 | 9.5M | 1 | no | 55 | - | - | watch |

#### root: `zip`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `constant_time_eq` | 0.6.1 | 2026-11-25 | 133.5M | 1 | no | 52 | - | - | watch |
| `typed-path` | 0.13.0 | 2026-10-20 | 78.0M | 1 | no | 36 | - | - | watch |
| `nix` | 0.32.0 | 2026-11-17 | 316.9M | 1+team | no | 895 | 1 extern | 1 past | accept, audit pending (binding) |

#### root: `insta`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `encode_unicode` | 1.0.0 | 2022-08-07 | 63.5M | 1 | no | 31 | - | - | review |
| `console` | 0.16.6 | 2026-12-07 | 119.5M | 2 | no | 49 | - | - | accept, audit pending |

#### root: `interprocess`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `recvmsg` | 1.0.0 | 2024-01-12 | 3.0M | 1 | no | 70 | - | - | review |
| `doctest-file` | 1.1.1 | 2026-03-16 | 5.4M | 1 | no | 0 | - | - | watch (proc-macro) |

#### root: `lofty`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `lofty_attr` | 0.13.0 | 2026-12-05 | 1.1M | 1 | no | 0 | - | - | watch (proc-macro) |
| `ogg_pager` | 0.8.0 | 2026-10-25 | 1.1M | 1 | no | 0 | - | - | watch |

#### root: `miette`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `miette-derive` | 7.6.0 | 2025-04-27 | 33.9M | 1 | no | 0 | - | - | watch (proc-macro) |
| `unicode-width` | 0.1.14 | 2026-10-28 | 290.7M | 5 | yes | 0 | - | - | accept |

#### root: `notify-debouncer-full`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `file-id` | 0.2.3 | 2025-08-03 | 9.9M | 1+team | no | 5 | - | - | watch |
| `windows-sys` | 0.60.2 | 2026-11-30 | 619.6M | 1 | no | 12530 | - | - | watch (binding) |

#### root: `kamadak-exif`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `mutate_once` | 0.1.2 | 2025-08-16 | 7.5M | 1 | no | 3 | - | - | watch |

#### root: `serde-saphyr`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `granit-parser` | 2.2.0 | 2026-12-18 | 25.7M | 1 | no | 0 | - | - | watch |

#### root: `zbus-secret-service-keyring-store`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `secret-service` | 5.2.0 | 2026-11-22 | 15.8M | 3 | no | 0 | - | - | accept, audit pending |

#### root: Shared by two or more parents

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `chrono` | 0.4.45 | 2026-12-10 | 301.5M | 1+team | no | 11 | - | RUSTSEC-2026-0543 (unmaintained); 2 past | act |
| `paste` | 1.0.15 | 2024-05-07 | 159.9M | 1 | no | 0 | - | RUSTSEC-2024-0436 (unmaintained); 1 past | act (proc-macro) |
| `pin-project-lite` | 0.2.18 | 2026-12-02 | 422.4M | 1 | no | 9 | - | yanked | act |
| `serde_core` | 1.0.229 | 2026-12-08 | 505.2M | 1+team | no | 2 | - | yanked | act |
| `serde_derive` | 1.0.229 | 2026-12-08 | 533.4M | 1+team | no | 0 | - | yanked | act (proc-macro) |
| `zbus_names` | 4.3.5 | 2026-10-16 | 53.5M | 1 | no | 0 | - | RUSTSEC-2026-0371 (unmaintained); 1 past | act |
| `zvariant` | 5.15.1 | 2026-10-16 | 54.0M | 1 | no | 14 | - | RUSTSEC-2026-0370 (unmaintained); 1 past | act |
| `zvariant_derive` | 5.15.1 | 2026-10-16 | 54.0M | 1 | no | 0 | - | RUSTSEC-2026-0372 (unmaintained); 1 past | act (proc-macro) |
| `arraydeque` | 0.5.1 | 2023-02-05 | 61.6M | 1 | yes | 72 | - | - | review |
| `as-raw-xcb-connection` | 1.0.1 | 2023-12-17 | 21.6M | 1 | no | 9 | - | - | review |
| `atomic-waker` | 1.1.2 | 2023-09-25 | 285.8M | 1+team | yes | 4 | - | - | review |
| `byteorder-lite` | 0.1.0 | 2024-04-07 | 98.0M | 1+team | no | 0 | - | - | review |
| `cast` | 0.3.0 | 2021-09-04 | 99.9M | 1 | no | 0 | - | - | review |
| `concurrent-queue` | 2.5.0 | 2024-04-26 | 123.2M | 1+team | no | 17 | - | - | review |
| `core-foundation-sys` | 0.8.7 | 2024-08-11 | 166.0M | 1+team | yes | 13 | 40 extern | - | review (binding) |
| `core_detect` | 1.0.0 | 2021-05-09 | 90.0M | 1 | yes | 7 | - | - | review |
| `dunce` | 1.0.5 | 2024-08-04 | 183.0M | 1 | yes | 0 | - | - | review |
| `enumn` | 0.1.14 | 2024-07-30 | 13.1M | 1 | no | 0 | - | - | review (proc-macro) |
| `fdeflate` | 0.3.7 | 2024-12-06 | 121.1M | 1+team | yes | 0 | - | - | review |
| `fnv` | 1.0.7 | 2020-05-14 | 296.6M | 1+team | yes | 0 | - | - | review |
| `fs_extra` | 1.3.0 | 2023-02-03 | 153.5M | 1 | no | 0 | - | - | review |
| `heck` | 0.5.0 | 2024-03-12 | 468.8M | 2 | yes | 0 | - | - | review |
| `hex` | 0.4.3 | 2021-03-03 | 271.4M | 1 | yes | 0 | - | - | review |
| `iana-time-zone-haiku` | 0.1.2 | 2023-05-12 | 125.1M | 2 | yes | 1 | 1 C/asm files, 1 extern | - | review |
| `matchers` | 0.2.0 | 2024-07-01 | 202.4M | 1 | yes | 1 | - | - | review |
| `memoffset` | 0.9.1 | 2024-03-26 | 183.5M | 2 | no | 6 | - | 2 past | review |
| `minimal-lexical` | 0.2.1 | 2021-10-04 | 196.6M | 1 | no | 42 | - | - | review |
| `new_debug_unreachable` | 1.0.6 | 2024-03-15 | 100.3M | 1+team | no | 1 | - | - | review |
| `nohash-hasher` | 0.2.0 | 2020-02-17 | 58.7M | 1+team | yes | 0 | - | - | review |
| `num-traits` | 0.2.19 | 2024-05-03 | 403.5M | 1 | yes | 1 | - | - | review |
| `option-ext` | 0.2.0 | 2023-01-11 | 107.4M | 1 | yes | 0 | - | - | review |
| `ordered-stream` | 0.2.0 | 2023-02-11 | 49.6M | 2 | no | 0 | - | - | review |
| `parking` | 2.2.1 | 2024-09-07 | 167.2M | 1+team | yes | 0 | - | - | review |
| `precomputed-hash` | 0.1.1 | 2017-09-29 | 83.9M | 1 | yes | 0 | - | - | review |
| `qoi` | 0.4.1 | 2022-10-16 | 26.3M | 1 | no | 0 | 4 C/asm files | - | review |
| `quick-error` | 1.2.3 | 2021-05-07 | 168.4M | 1 | no | 0 | - | - | review |
| `quick-error` | 2.0.1 | 2021-05-07 | 168.4M | 1 | no | 0 | - | - | review |
| `rustc_version` | 0.4.1 | 2024-08-28 | 297.6M | 2 | yes | 0 | - | - | review |
| `same-file` | 1.0.6 | 2020-01-11 | 259.7M | 1 | no | 3 | - | - | review |
| `scoped-tls` | 1.0.1 | 2022-10-31 | 61.9M | 1 | no | 2 | - | - | review |
| `scopeguard` | 1.2.0 | 2023-07-17 | 349.1M | 2 | no | 4 | - | - | review |
| `serde_urlencoded` | 0.7.1 | 2022-01-17 | 241.1M | 1 | no | 0 | - | - | review |
| `sha1_smol` | 1.0.1 | 2024-07-21 | 96.1M | 1 | yes | 2 | - | - | review |
| `sharded-slab` | 0.1.7 | 2023-10-04 | 227.8M | 1 | yes | 61 | - | - | review |
| `simdutf8` | 0.1.5 | 2024-09-22 | 168.2M | 1 | yes | 136 | - | - | review |
| `strsim` | 0.11.1 | 2024-04-02 | 344.2M | 2 | yes | 0 | - | - | review |
| `subtle` | 2.6.1 | 2024-06-24 | 316.0M | 1+team | yes; Quarkslab 2019 | 2 | - | - | review |
| `tiny-keccak` | 2.0.2 | 2020-04-01 | 82.2M | 1 | no | 3 | - | - | review |
| `tracing-log` | 0.2.0 | 2023-10-25 | 210.0M | 1+team | yes | 1 | - | - | review |
| `try-lock` | 0.2.5 | 2023-12-07 | 267.1M | 1 | yes | 8 | - | - | review |
| `unarray` | 0.1.4 | 2022-11-30 | 100.6M | 1 | yes | 14 | - | - | review |
| `unicode-bidi` | 0.3.18 | 2024-12-16 | 145.4M | 5+team | yes | 1 | - | - | review |
| `untrusted` | 0.9.0 | 2021-07-13 | 356.6M | 1 | yes | 0 | - | 1 past | review |
| `utf8parse` | 0.2.2 | 2024-06-08 | 249.5M | 2+team | yes | 1 | - | - | review |
| `version_check` | 0.9.5 | 2024-07-25 | 389.8M | 1 | no | 0 | - | - | review |
| `web-time` | 1.1.0 | 2024-03-01 | 160.2M | 1 | yes | 0 | 1 extern | - | review |
| `winapi` | 0.3.9 | 2020-06-26 | 148.3M | 1 | no | 104 | 788 extern | - | review (binding) |
| `winapi-i686-pc-windows-gnu` | 0.4.0 | 2018-01-18 | 127.3M | 1 | no | 0 | - | - | review (binding) |
| `winapi-x86_64-pc-windows-gnu` | 0.4.0 | 2018-01-18 | 128.1M | 1 | no | 0 | - | - | review (binding) |
| `xkeysym` | 0.2.1 | 2024-06-07 | 27.2M | 1+team | no | 0 | - | - | review |
| `adler2` | 2.0.1 | 2025-06-09 | 285.9M | 1 | yes | 0 | - | - | watch |
| `ahash` | 0.8.12 | 2026-12-10 | 243.7M | 1 | no | 8 | - | - | watch |
| `aho-corasick` | 1.1.5 | 2026-08-03 | 434.4M | 1 | no | 227 | - | - | watch |
| `android_system_properties` | 0.1.6 | 2026-12-02 | 133.4M | 1 | no | 16 | - | - | watch (binding) |
| `annotate-snippets` | 0.12.18 | 2026-11-11 | 45.4M | 1 | no | 0 | - | - | watch |
| `archery` | 1.2.3 | 2026-08-09 | 22.0M | 1 | no | 132 | - | - | watch |
| `async-broadcast` | 0.7.2 | 2024-12-23 | 66.8M | 0+team | no | 0 | - | - | watch |
| `async-channel` | 2.5.0 | 2025-07-06 | 107.3M | 0+team | no | 0 | - | - | watch |
| `async-recursion` | 1.2.0 | 2026-10-03 | 60.2M | 1 | no | 0 | - | - | watch (proc-macro) |
| `async-trait` | 0.1.92 | 2026-08-08 | 270.2M | 1 | no | 0 | - | - | watch (proc-macro) |
| `bit_field` | 0.10.4 | 2026-11-10 | 35.4M | 1 | no | 0 | - | - | watch |
| `bitflags` | 2.13.2 | 2026-09-10 | 737.8M | 1 | no | 2 | - | - | watch |
| `block-padding` | 0.4.2 | 2025-11-26 | 95.6M | 1+team | no | 0 | - | - | watch |
| `block2` | 0.6.2 | 2025-10-04 | 78.3M | 2 | yes | 94 | 5 extern | - | watch (binding) |
| `bstr` | 1.14.0 | 2026-11-18 | 159.8M | 1 | no | 41 | - | - | watch |
| `bytemuck_derive` | 1.12.1 | 2026-09-11 | 83.9M | 1 | no | 9 | - | - | watch (proc-macro) |
| `cc` | 1.11.3 | 2026-12-18 | 498.7M | 1 | no | 35 | 2 C/asm files, 1 extern | - | watch |
| `cfg-if` | 1.0.5 | 2026-09-16 | 579.6M | 1 | no | 0 | - | - | watch |
| `cmake` | 0.1.58 | 2026-03-26 | 169.3M | 1 | no | 1 | 1 extern | - | watch |
| `combine` | 4.6.9 | 2026-12-08 | 129.9M | 1 | no | 15 | - | - | watch |
| `const-random` | 0.1.18 | 2026-11-23 | 70.0M | 1 | no | 0 | - | - | watch |
| `const-random-macro` | 0.1.16 | 2026-11-23 | 69.6M | 1 | no | 0 | - | - | watch (proc-macro) |
| `constant_time_eq` | 0.4.2 | 2026-11-25 | 133.5M | 1 | no | 54 | - | - | watch |
| `convert_case` | 0.10.0 | 2026-08-27 | 210.9M | 1 | no | 0 | - | - | watch |
| `convert_case` | 0.11.0 | 2026-08-27 | 210.9M | 1 | no | 0 | - | - | watch |
| `core-foundation` | 0.10.1 | 2025-05-26 | 196.2M | 4+team | no | 204 | 1 extern | - | watch (binding) |
| `crc32fast` | 1.5.5 | 2026-11-24 | 324.8M | 1 | no | 23 | - | - | watch |
| `crunchy` | 0.2.4 | 2025-06-25 | 153.1M | 1 | yes | 0 | - | - | watch |
| `ctor` | 1.0.14 | 2026-12-16 | 90.5M | 1 | no | 28 | - | - | watch |
| `data-encoding` | 2.11.1 | 2026-08-03 | 203.4M | 1 | no | 6 | - | - | watch |
| `deranged` | 0.5.9 | 2026-10-13 | 282.6M | 1 | no | 71 | - | - | watch |
| `derive_more` | 2.1.1 | 2025-12-22 | 195.6M | 1 | no | 0 | - | - | watch |
| `derive_more-impl` | 2.1.1 | 2025-12-22 | 162.5M | 1 | no | 1 | - | - | watch (proc-macro) |
| `dirs-sys` | 0.5.0 | 2025-01-11 | 137.8M | 1 | partial | 4 | - | - | watch |
| `downcast-rs` | 1.2.1 | 2025-09-01 | 84.2M | 1 | no | 0 | - | - | watch |
| `dyn-clone` | 1.0.20 | 2025-07-27 | 183.0M | 1 | no | 5 | - | - | watch |
| `encoding_rs_io` | 0.1.8 | 2026-08-04 | 44.2M | 1 | no | 0 | - | - | watch |
| `endi` | 1.1.1 | 2025-11-26 | 48.3M | 1 | no | 0 | - | - | watch |
| `enumflags2` | 0.7.12 | 2025-06-09 | 62.0M | 1 | no | 16 | - | 1 past | watch |
| `enumflags2_derive` | 0.7.12 | 2025-06-09 | 61.9M | 1 | no | 1 | - | - | watch (proc-macro) |
| `equivalent` | 1.0.3 | 2026-10-13 | 431.0M | 1 | no | 0 | - | - | watch |
| `event-listener-strategy` | 0.5.4 | 2025-03-27 | 123.3M | 1+team | no | 1 | - | - | watch |
| `exr` | 1.74.3 | 2026-11-08 | 30.6M | 1 | no | 0 | - | - | watch |
| `fax` | 0.2.7 | 2026-07-13 | 58.8M | 1 | no | 0 | - | - | watch |
| `find-msvc-tools` | 0.1.15 | 2026-12-11 | 426.2M | 1 | no | 55 | 2 extern | - | watch |
| `flate2` | 1.1.11 | 2026-11-06 | 306.3M | 1 | no | 36 | - | - | watch |
| `foldhash` | 0.2.0 | 2025-08-23 | 459.0M | 1 | yes | 10 | - | - | watch |
| `futures-task` | 0.3.34 | 2026-08-11 | 393.1M | 1 | no | 64 | - | 2 past | watch |
| `gethostname` | 1.1.0 | 2025-10-14 | 66.4M | 1 | no | 2 | - | - | watch |
| `half` | 2.7.1 | 2025-10-14 | 197.2M | 1 | no | 84 | - | - | watch |
| `hashbrown` | 0.14.5 | 2026-11-22 | 1144.9M | 1 | no | 310 | - | 1 past | watch |
| `hashbrown` | 0.17.2 | 2026-11-22 | 1144.9M | 1 | no | 469 | - | 1 past | watch |
| `http-body-util` | 0.1.5 | 2026-08-12 | 283.9M | 1 | no | 1 | - | - | watch |
| `httparse` | 1.10.1 | 2025-03-03 | 315.2M | 1 | no | 78 | - | - | watch |
| `hyper-util` | 0.1.21 | 2026-12-09 | 286.0M | 1 | no | 17 | - | - | watch |
| `idna` | 1.1.0 | 2025-08-21 | 347.7M | 1+team | yes | 17 | - | 1 past | watch |
| `image-webp` | 0.2.4 | 2026-12-02 | 67.2M | 1 | no | 0 | - | - | watch |
| `inotify` | 0.11.5 | 2026-08-14 | 75.5M | 1 | no | 21 | - | - | watch (binding) |
| `inotify-sys` | 0.1.8 | 2026-07-07 | 72.1M | 1 | no | 0 | - | - | watch (binding) |
| `ipnet` | 2.12.2 | 2026-11-29 | 272.4M | 1 | no | 0 | - | - | watch |
| `is_terminal_polyfill` | 1.70.2 | 2025-10-21 | 246.6M | 1 | no | 0 | - | - | watch |
| `itoa` | 1.0.19 | 2026-11-09 | 548.9M | 1 | no | 16 | - | - | watch |
| `jiff-core` | 1.0.1 | 2026-12-09 | 136.7M | 1 | no | 2 | - | - | watch |
| `jiff-static` | 1.0.2 | 2026-12-09 | 115.5M | 1 | no | 1 | - | - | watch (proc-macro) |
| `jiff-tzdb` | 1.0.0 | 2026-11-15 | 67.7M | 1 | no | 0 | - | - | watch |
| `jiff-tzdb-platform` | 1.0.0 | 2026-11-15 | 58.1M | 1 | no | 0 | - | - | watch |
| `jni-macros` | 0.22.4 | 2026-12-15 | 72.3M | 1 | no | 36 | - | - | watch (binding, proc-macro) |
| `jni-sys-macros` | 0.4.1 | 2026-01-09 | 84.7M | 1 | no | 0 | - | - | watch (binding, proc-macro) |
| `jobserver` | 0.1.35 | 2026-12-16 | 257.7M | 1 | no | 34 | 1 extern | - | watch |
| `kqueue` | 1.2.1 | 2026-08-04 | 37.5M | 1 | no | 14 | - | - | watch (binding) |
| `kqueue-sys` | 1.1.2 | 2026-05-14 | 37.5M | 1 | no | 11 | 1 extern | - | watch (binding) |
| `lazy_static` | 1.5.1 | 2026-10-01 | 339.4M | 1 | no | 2 | - | - | watch |
| `lebe` | 0.5.3 | 2025-09-06 | 29.5M | 1 | no | 21 | - | - | watch |
| `libloading` | 0.8.9 | 2026-11-13 | 204.8M | 1 | no | 62 | 1 extern | - | watch (binding) |
| `libm` | 0.2.16 | 2026-01-24 | 227.7M | 1 | no | 56 | - | - | watch |
| `link-section` | 0.19.4 | 2026-12-16 | 20.8M | 1 | no | 91 | 6 extern | - | watch |
| `linktime-proc-macro` | 0.2.3 | 2026-08-09 | 16.2M | 1 | no | 0 | - | - | watch (proc-macro) |
| `linux-raw-sys` | 0.12.1 | 2025-12-23 | 439.2M | 1 | no | 6930 | 2 extern | - | watch (binding) |
| `log` | 0.4.35 | 2026-10-30 | 499.5M | 1 | no | 6 | - | - | watch |
| `memchr` | 2.8.3 | 2026-12-06 | 581.7M | 1 | no | 333 | - | - | watch |
| `mime` | 0.3.18 | 2026-11-05 | 261.7M | 1 | no | 0 | - | - | watch |
| `multiversion` | 0.8.1 | 2026-10-22 | 16.0M | 1 | no | 3 | - | - | watch |
| `multiversion-macros` | 0.8.1 | 2026-10-22 | 16.0M | 1 | no | 4 | - | - | watch (proc-macro) |
| `nom` | 7.1.3 | 2025-01-26 | 302.7M | 1 | yes | 6 | - | - | watch |
| `nom` | 8.0.0 | 2025-01-26 | 302.7M | 1 | no | 4 | - | - | watch |
| `nu-ansi-term` | 0.50.3 | 2025-10-10 | 221.9M | 2+team | yes | 1 | - | - | watch |
| `num` | 0.4.3 | 2025-01-25 | 116.1M | 1 | no | 0 | - | - | watch |
| `num-bigint` | 0.4.8 | 2026-07-05 | 292.6M | 1 | no | 8 | - | - | watch |
| `num-complex` | 0.4.6 | 2025-01-25 | 167.5M | 1 | yes | 2 | 1 extern | - | watch |
| `num-integer` | 0.1.47 | 2026-08-12 | 287.5M | 1 | no | 0 | - | - | watch |
| `num-iter` | 0.1.46 | 2026-07-07 | 156.6M | 1 | no | 0 | - | - | watch |
| `num-rational` | 0.4.2 | 2025-01-25 | 150.5M | 1 | yes | 0 | - | - | watch |
| `num_cpus` | 1.17.0 | 2025-05-30 | 138.4M | 1 | no | 18 | 2 extern | - | watch |
| `objc2-cloud-kit` | 0.3.2 | 2025-10-04 | 37.7M | 2 | no | 1175 | 26 extern | - | watch (binding) |
| `objc2-core-data` | 0.3.2 | 2025-10-04 | 41.6M | 2 | no | 1025 | 93 extern | - | watch (binding) |
| `objc2-core-foundation` | 0.3.2 | 2025-10-04 | 82.1M | 2 | yes | 3104 | 1896 extern | - | watch (binding) |
| `objc2-core-graphics` | 0.3.2 | 2025-10-04 | 49.0M | 2 | yes | 1786 | 1285 extern | - | watch (binding) |
| `objc2-core-image` | 0.3.2 | 2025-10-04 | 41.9M | 2 | no | 2412 | 270 extern | - | watch (binding) |
| `objc2-core-services` | 0.3.2 | 2025-10-04 | 7.5M | 2 | no | 1157 | 1044 extern | - | watch (binding) |
| `objc2-core-text` | 0.3.2 | 2025-10-04 | 28.7M | 2 | no | 1043 | 490 extern | - | watch (binding) |
| `objc2-core-video` | 0.3.2 | 2025-10-04 | 9.6M | 2 | no | 244 | 337 extern | - | watch (binding) |
| `objc2-encode` | 4.1.0 | 2025-01-22 | 69.6M | 2 | yes | 2 | - | - | watch (binding) |
| `objc2-metal` | 0.3.2 | 2025-10-04 | 31.7M | 2 | yes | 1409 | 46 extern | - | watch (binding) |
| `objc2-quartz-core` | 0.3.2 | 2025-10-04 | 52.8M | 2 | yes | 235 | 145 extern | - | watch (binding) |
| `objc2-uniform-type-identifiers` | 0.3.2 | 2025-10-04 | 13.5M | 2 | no | 19 | 143 extern | - | watch (binding) |
| `once_cell_polyfill` | 1.70.2 | 2025-10-21 | 111.8M | 1 | no | 0 | - | - | watch |
| `oorandom` | 11.1.5 | 2025-03-07 | 97.3M | 1 | no | 0 | - | - | watch |
| `percent-encoding` | 2.3.2 | 2025-08-21 | 368.7M | 1+team | yes | 4 | - | - | watch |
| `portable-atomic` | 1.15.0 | 2026-08-09 | 242.8M | 1 | no | 625 | 10 extern | - | watch |
| `powerfmt` | 0.2.1 | 2026-10-05 | 275.3M | 1 | no | 5 | - | - | watch |
| `ppv-lite86` | 0.2.21 | 2025-03-09 | 311.6M | 1 | no | 168 | - | - | watch |
| `proc-macro-crate` | 3.5.0 | 2026-03-04 | 224.8M | 1 | no | 0 | - | - | watch |
| `profiling` | 1.0.18 | 2026-05-04 | 47.8M | 1 | no | 0 | - | - | watch |
| `profiling-procmacros` | 1.0.18 | 2026-05-04 | 28.9M | 1 | no | 0 | - | - | watch (proc-macro) |
| `pxfm` | 0.1.30 | 2026-12-14 | 94.5M | 1 | no | 224 | - | - | watch |
| `r-efi` | 5.3.0 | 2026-11-13 | 296.3M | 1 | no | 8 | - | - | watch (binding) |
| `r-efi` | 6.0.0 | 2026-11-13 | 296.3M | 1 | no | 328 | - | - | watch (binding) |
| `rangemap` | 1.8.0 | 2026-11-24 | 29.1M | 1 | no | 0 | - | - | watch |
| `rayon-core` | 1.13.0 | 2025-08-12 | 205.4M | 2 | yes | 86 | links `rayon-core` | - | watch |
| `readlock` | 0.1.11 | 2026-02-06 | 703k | 1 | no | 5 | - | - | watch |
| `readlock-tokio` | 0.1.6 | 2026-02-06 | 638k | 1 | no | 3 | - | - | watch |
| `ref-cast` | 1.0.27 | 2026-08-19 | 188.1M | 1 | no | 4 | - | - | watch |
| `ref-cast-impl` | 1.0.27 | 2026-08-19 | 188.1M | 1 | no | 3 | - | - | watch (proc-macro) |
| `regex` | 1.13.2 | 2026-11-18 | 413.0M | 1 | no | 2 | - | 1 past | watch |
| `regex-automata` | 0.4.19 | 2026-11-18 | 454.8M | 1 | no | 57 | - | - | watch |
| `regex-syntax` | 0.8.12 | 2026-11-18 | 469.0M | 1 | no | 0 | - | - | watch |
| `ring` | 0.17.14 | 2025-03-11 | 300.6M | 1 | no; Cure53 2020 | 230 | links `ring_core_0_17_14_`, 135 C/asm files, 5 extern | 2 past | watch |
| `rustc-hash` | 2.1.3 | 2026-12-15 | 394.5M | 1 | no | 0 | - | - | watch |
| `rustix` | 1.1.6 | 2026-10-27 | 468.7M | 1 | no | 1611 | 13 extern | 1 past | watch (binding) |
| `rustversion` | 1.0.23 | 2026-07-07 | 365.4M | 1 | no | 0 | - | - | watch (proc-macro) |
| `rusty-fork` | 0.3.1 | 2025-10-04 | 71.6M | 1 | no | 0 | - | - | watch |
| `ryu` | 1.0.23 | 2026-02-08 | 363.0M | 1 | no | 29 | - | - | watch |
| `safe_arch` | 0.7.4 | 2026-08-14 | 43.1M | 1 | no | 859 | - | - | watch |
| `schemars_derive` | 1.2.3 | 2026-10-12 | 142.3M | 1 | no | 0 | - | - | watch (proc-macro) |
| `serde_bytes` | 0.11.19 | 2025-09-15 | 63.8M | 1 | no | 5 | - | - | watch |
| `serde_derive_internals` | 0.30.0 | 2026-07-25 | 140.5M | 1 | no | 0 | - | - | watch |
| `serde_repr` | 0.1.21 | 2026-07-18 | 121.9M | 1 | no | 0 | - | - | watch (proc-macro) |
| `simd-adler32` | 0.3.10 | 2026-07-14 | 273.6M | 1 | no | 36 | - | - | watch |
| `simd_cesu8` | 1.2.0 | 2026-12-07 | 73.6M | 1 | no | 31 | - | - | watch |
| `siphasher` | 1.0.4 | 2026-12-10 | 263.0M | 1 | no | 12 | - | - | watch |
| `socket2` | 0.6.5 | 2026-12-11 | 467.6M | 1 | no | 235 | - | 1 past | watch (binding) |
| `stable_deref_trait` | 1.2.1 | 2025-10-09 | 344.4M | 3 | no | 25 | - | - | watch |
| `strum` | 0.28.0 | 2026-02-22 | 242.1M | 1 | no | 0 | - | - | watch |
| `strum_macros` | 0.28.0 | 2026-02-22 | 244.2M | 1 | no | 0 | - | - | watch (proc-macro) |
| `syn` | 2.0.119 | 2026-11-09 | 1156.9M | 1 | no | 39 | 3 extern | - | watch |
| `synstructure` | 0.14.0 | 2026-07-30 | 398.2M | 1 | no | 5 | - | - | watch |
| `tempfile` | 3.27.0 | 2026-03-11 | 323.2M | 1 | no | 3 | - | - | watch |
| `thiserror-impl` | 2.0.21 | 2026-09-23 | 679.4M | 1 | no | 0 | - | - | watch (proc-macro) |
| `thread_local` | 1.1.10 | 2026-07-10 | 257.5M | 1 | no | 27 | - | 1 past | watch |
| `time` | 0.3.55 | 2026-08-01 | 310.5M | 1 | no | 272 | 2 extern | 2 past | watch |
| `typenum` | 1.20.1 | 2026-05-29 | 404.1M | 1 | no | 0 | - | - | watch |
| `uds_windows` | 1.2.1 | 2026-03-14 | 28.2M | 1 | no | 59 | - | - | watch |
| `unicode-ident` | 1.0.27 | 2026-10-12 | 595.7M | 1 | no | 2 | - | - | watch |
| `unicode-properties` | 0.1.5 | 2026-10-31 | 124.4M | 1 | no | 0 | - | - | watch |
| `wait-timeout` | 0.2.1 | 2025-02-03 | 94.0M | 1 | no | 6 | 1 extern | - | watch |
| `walkdir` | 2.5.1 | 2026-12-12 | 264.9M | 1 | no | 0 | 1 C/asm files | - | watch |
| `wasi` | 0.11.1+wasi-snapshot-preview1 | 2025-09-15 | 231.7M | 2 | no | 62 | 1 extern | - | watch (binding) |
| `wasm-streams` | 0.5.0 | 2026-11-08 | 96.0M | 1 | no | 0 | 3 extern | - | watch |
| `wide` | 0.7.33 | 2026-12-13 | 44.1M | 1 | no | 312 | - | - | watch |
| `winapi-util` | 0.1.11 | 2025-09-07 | 165.1M | 1 | no | 22 | - | - | watch (binding) |
| `windows-collections` | 0.3.2 | 2026-11-30 | 85.9M | 1 | no | 147 | - | - | watch (binding) |
| `windows-core` | 0.62.2 | 2026-11-30 | 210.0M | 1 | no | 224 | - | - | watch (binding) |
| `windows-future` | 0.3.2 | 2026-11-30 | 86.1M | 1 | no | 196 | - | - | watch (binding) |
| `windows-implement` | 0.60.2 | 2026-11-30 | 175.0M | 1 | no | 13 | - | - | watch (binding, proc-macro) |
| `windows-interface` | 0.59.3 | 2026-11-30 | 173.1M | 1 | no | 16 | - | - | watch (binding, proc-macro) |
| `windows-numerics` | 0.3.1 | 2026-11-30 | 85.8M | 1 | no | 3 | - | - | watch (binding) |
| `windows-result` | 0.4.1 | 2026-11-30 | 207.5M | 1 | no | 27 | - | - | watch (binding) |
| `windows-strings` | 0.5.1 | 2026-11-30 | 194.8M | 1 | no | 73 | 2 extern | - | watch (binding) |
| `windows-sys` | 0.52.0 | 2026-11-30 | 619.6M | 1 | no | 3411 | - | - | watch (binding) |
| `windows-sys` | 0.61.2 | 2026-11-30 | 619.6M | 1 | no | 12530 | - | - | watch (binding) |
| `windows-targets` | 0.52.6 | 2025-10-06 | 334.4M | 1 | no | 0 | 1 extern | - | watch (binding) |
| `windows-targets` | 0.53.5 | 2025-10-06 | 334.4M | 1 | no | 0 | - | - | watch (binding) |
| `windows-threading` | 0.2.1 | 2026-11-30 | 84.9M | 1 | no | 19 | - | - | watch (binding) |
| `windows_aarch64_gnullvm` | 0.52.6 | 2025-10-06 | 315.8M | 1 | no | 0 | - | - | watch (binding) |
| `windows_aarch64_gnullvm` | 0.53.1 | 2025-10-06 | 315.8M | 1 | no | 0 | - | - | watch (binding) |
| `windows_aarch64_msvc` | 0.52.6 | 2025-10-06 | 322.7M | 1 | no | 0 | - | - | watch (binding) |
| `windows_aarch64_msvc` | 0.53.1 | 2025-10-06 | 322.7M | 1 | no | 0 | - | - | watch (binding) |
| `windows_i686_gnu` | 0.52.6 | 2025-10-06 | 320.4M | 1 | no | 0 | - | - | watch (binding) |
| `windows_i686_gnu` | 0.53.1 | 2025-10-06 | 320.4M | 1 | no | 0 | - | - | watch (binding) |
| `windows_i686_gnullvm` | 0.52.6 | 2025-10-06 | 223.7M | 1 | no | 0 | - | - | watch (binding) |
| `windows_i686_gnullvm` | 0.53.1 | 2025-10-06 | 223.7M | 1 | no | 0 | - | - | watch (binding) |
| `windows_i686_msvc` | 0.52.6 | 2025-10-06 | 320.6M | 1 | no | 0 | - | - | watch (binding) |
| `windows_i686_msvc` | 0.53.1 | 2025-10-06 | 320.6M | 1 | no | 0 | - | - | watch (binding) |
| `windows_x86_64_gnu` | 0.52.6 | 2025-10-06 | 325.1M | 1 | no | 0 | - | - | watch (binding) |
| `windows_x86_64_gnu` | 0.53.1 | 2025-10-06 | 325.1M | 1 | no | 0 | - | - | watch (binding) |
| `windows_x86_64_gnullvm` | 0.52.6 | 2025-10-06 | 315.8M | 1 | no | 0 | - | - | watch (binding) |
| `windows_x86_64_gnullvm` | 0.53.1 | 2025-10-06 | 315.8M | 1 | no | 0 | - | - | watch (binding) |
| `windows_x86_64_msvc` | 0.52.6 | 2025-10-06 | 338.8M | 1 | no | 0 | - | - | watch (binding) |
| `windows_x86_64_msvc` | 0.53.1 | 2025-10-06 | 338.8M | 1 | no | 0 | - | - | watch (binding) |
| `winnow` | 1.0.5 | 2026-11-05 | 476.7M | 1 | no | 44 | - | - | watch |
| `x11rb-protocol` | 0.13.2 | 2026-07-16 | 48.3M | 1 | no | 0 | - | - | watch (binding) |
| `xcursor` | 0.3.11 | 2026-12-03 | 23.2M | 1 | no | 0 | - | - | watch |
| `xxhash-rust` | 0.8.21 | 2026-11-15 | 72.6M | 1 | no | 37 | - | - | watch |
| `zbus` | 5.19.0 | 2026-12-17 | 57.6M | 1 | no | 54 | 1 extern | - | watch |
| `zbus_macros` | 5.19.0 | 2026-12-17 | 57.6M | 1 | no | 0 | - | - | watch (proc-macro) |
| `zcheapstr` | 1.4.0 | 2026-11-20 | 29.3M | 1 | no | 6 | - | - | watch |
| `zerocopy-derive` | 0.8.64 | 2026-11-25 | 290.4M | 1 | no | 808 | - | - | watch (proc-macro) |
| `zmij` | 1.0.23 | 2026-07-13 | 460.0M | 1 | no | 70 | - | - | watch |
| `zune-core` | 0.5.3 | 2026-12-15 | 97.6M | 1 | no | 0 | - | - | watch |
| `zune-inflate` | 0.2.54 | 2026-12-15 | 29.7M | 1 | no | 0 | - | - | watch |
| `zune-jpeg` | 0.5.15 | 2026-12-16 | 96.5M | 1 | no | 79 | - | - | watch |
| `zvariant_utils` | 4.2.0 | 2026-08-18 | 54.7M | 1 | no | 0 | - | - | watch |
| `aead` | 0.6.1 | 2026-06-17 | 132.2M | 1+team | no | 0 | - | - | accept, audit pending |
| `aes` | 0.9.4 | 2026-11-02 | 171.5M | 1+team | no; NCC Group 2020 | 60 | - | - | accept, audit pending |
| `anstream` | 1.0.0 | 2026-12-02 | 270.5M | 1+team | no | 3 | - | 1 past | accept, audit pending |
| `anstyle` | 1.0.14 | 2026-12-02 | 302.3M | 1+team | no | 1 | - | - | accept, audit pending |
| `anstyle-parse` | 1.0.0 | 2026-12-02 | 268.9M | 1+team | no | 3 | - | - | accept, audit pending |
| `anstyle-query` | 1.1.5 | 2026-12-02 | 260.6M | 1+team | no | 1 | - | - | accept, audit pending |
| `anstyle-wincon` | 3.0.11 | 2026-12-02 | 125.4M | 1+team | no | 2 | - | - | accept, audit pending |
| `arc-swap` | 1.9.5 | 2026-11-09 | 151.7M | 1+team | no | 66 | - | 1 past | accept, audit pending |
| `arrayvec` | 0.7.8 | 2026-11-28 | 235.9M | 1+team | no | 56 | - | - | accept, audit pending |
| `async-compression` | 0.4.52 | 2026-11-24 | 97.1M | 4 | no | 3 | - | - | accept, audit pending |
| `async-executor` | 1.14.1 | 2026-11-02 | 60.2M | 0+team | no | 22 | - | - | accept, audit pending |
| `async-io` | 2.6.0 | 2026-12-18 | 72.9M | 0+team | no | 60 | - | - | accept, audit pending |
| `async-lock` | 3.5.0 | 2026-11-02 | 111.6M | 1+team | no | 112 | - | - | accept, audit pending |
| `async-process` | 2.5.0 | 2026-12-05 | 55.5M | 1+team | no | 1 | - | - | accept, audit pending |
| `async-signal` | 0.2.14 | 2026-12-05 | 53.2M | 1+team | no | 4 | - | - | accept, audit pending |
| `autocfg` | 1.5.1 | 2026-12-14 | 470.6M | 2 | no | 0 | - | - | accept, audit pending |
| `aws-lc-rs` | 1.19.0 | 2026-12-12 | 157.5M | 3+team | no | 381 | links `aws_lc_rs_1_19_0_sys` | - | accept, audit pending |
| `aws-lc-sys` | 0.47.0 | 2026-12-12 | 159.2M | 3+team | no | 11285 | links `aws_lc_0_47_0`, 1818 C/asm files, 36053 extern | 5 past | accept, audit pending |
| `base64ct` | 1.8.3 | 2026-01-12 | 187.6M | 1+team | no | 4 | - | - | accept, audit pending |
| `bit-vec` | 0.10.2 | 2026-11-10 | 276.6M | 2+team | no | 6 | - | - | accept, audit pending |
| `block-buffer` | 0.12.1 | 2026-12-18 | 551.0M | 1+team | no | 21 | - | - | accept, audit pending |
| `blocking` | 1.7.0 | 2026-08-23 | 63.9M | 1+team | no | 0 | - | - | accept, audit pending |
| `bytemuck` | 1.25.2 | 2026-07-19 | 187.3M | 1+team | no | 335 | - | - | accept, audit pending |
| `bytes` | 1.12.2 | 2026-11-17 | 421.7M | 2+team | no | 153 | - | 1 past | accept, audit pending |
| `cbc` | 0.2.1 | 2026-05-20 | 83.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `cipher` | 0.5.2 | 2026-05-19 | 198.1M | 1+team | no | 0 | - | - | accept, audit pending |
| `clap_builder` | 4.6.10 | 2026-11-24 | 305.9M | 1+team | no | 5 | - | - | accept, audit pending |
| `clap_derive` | 4.6.9 | 2026-11-20 | 274.6M | 1+team | no | 0 | - | - | accept, audit pending (proc-macro) |
| `clap_lex` | 1.1.2 | 2026-11-16 | 310.3M | 1+team | no | 6 | - | - | accept, audit pending |
| `cmov` | 0.5.4 | 2026-05-28 | 143.7M | 1+team | no | 25 | - | 1 past | accept, audit pending |
| `colorchoice` | 1.0.5 | 2026-12-02 | 263.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `compression-codecs` | 0.4.48 | 2026-11-24 | 82.4M | 3 | no | 43 | - | - | accept, audit pending |
| `compression-core` | 0.4.34 | 2026-10-17 | 81.5M | 3 | no | 16 | - | - | accept, audit pending |
| `const-oid` | 0.10.3 | 2026-11-10 | 336.1M | 1+team | no | 1 | - | - | accept, audit pending |
| `cpubits` | 0.1.1 | 2026-04-28 | 69.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `cpufeatures` | 0.2.17 | 2026-12-09 | 611.5M | 1+team | no | 9 | - | - | accept, audit pending |
| `crossbeam-deque` | 0.8.8 | 2026-09-05 | 242.9M | 3+team | no | 42 | - | 1 past | accept, audit pending |
| `crossbeam-epoch` | 0.9.21 | 2026-09-05 | 266.0M | 3+team | no | 183 | - | 1 past | accept, audit pending |
| `crossbeam-utils` | 0.8.23 | 2026-09-05 | 355.2M | 3+team | no | 80 | - | 1 past | accept, audit pending |
| `crypto-common` | 0.1.7 | 2026-05-19 | 544.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `crypto-common` | 0.2.2 | 2026-05-19 | 544.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `ctutils` | 0.4.8 | 2026-12-06 | 148.0M | 1+team | no | 0 | - | 1 past | accept, audit pending |
| `digest` | 0.10.7 | 2026-05-03 | 558.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `digest` | 0.11.3 | 2026-05-03 | 558.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `dispatch2` | 0.3.1 | 2026-02-26 | 65.7M | 3 | no | 234 | 120 extern | - | accept, audit pending (binding) |
| `displaydoc` | 0.2.7 | 2026-07-28 | 350.8M | 2 | no | 0 | - | - | accept, audit pending (proc-macro) |
| `dlib` | 0.5.3 | 2026-02-26 | 32.7M | 1+team | no | 14 | 2 extern | - | accept, audit pending |
| `either` | 1.19.0 | 2026-10-06 | 390.0M | 3 | no | 2 | - | - | accept, audit pending |
| `event-listener` | 5.4.2 | 2026-07-27 | 195.2M | 1+team | no | 28 | - | 1 past | accept, audit pending |
| `fastrand` | 2.5.0 | 2026-07-19 | 378.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `form_urlencoded` | 1.2.3 | 2026-11-20 | 341.7M | 1+team | no | 2 | - | - | accept, audit pending |
| `generic-array` | 0.14.7 | 2026-08-13 | 363.7M | 2 | no | 78 | - | 1 past | accept, audit pending |
| `getrandom` | 0.2.17 | 2026-12-07 | 1054.1M | 1+team | no | 56 | 9 extern | - | accept, audit pending |
| `getrandom` | 0.3.4 | 2026-12-07 | 1054.1M | 1+team | no | 92 | 11 extern | - | accept, audit pending |
| `gif` | 0.14.2 | 2026-04-09 | 79.0M | 2+team | no | 0 | 1 extern | - | accept, audit pending |
| `h2` | 0.4.20 | 2026-11-24 | 278.7M | 3 | no | 1 | - | 4 past | accept, audit pending |
| `hermit-abi` | 0.5.3 | 2026-08-31 | 131.4M | 2 | no | 4 | 1 extern | - | accept, audit pending (binding) |
| `hkdf` | 0.13.0 | 2026-03-30 | 160.8M | 1+team | no | 0 | - | - | accept, audit pending |
| `hmac` | 0.13.0 | 2026-03-29 | 309.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `http` | 1.5.0 | 2026-12-01 | 420.0M | 2 | no | 64 | - | 2 past | accept, audit pending |
| `http-body` | 1.1.0 | 2026-07-13 | 365.3M | 2+team | no | 2 | - | - | accept, audit pending |
| `hybrid-array` | 0.4.15 | 2026-12-09 | 219.6M | 1+team | no | 37 | - | - | accept, audit pending |
| `hyper` | 1.12.0 | 2026-12-07 | 362.2M | 1+team | no | 63 | - | 7 past | accept, audit pending |
| `hyper-rustls` | 0.27.10 | 2026-12-15 | 283.3M | 2+team | no | 0 | - | - | accept, audit pending |
| `iana-time-zone` | 0.1.65 | 2026-01-28 | 264.9M | 2 | no | 212 | 2 extern | 1 past | accept, audit pending |
| `icu_collections` | 2.4.0 | 2026-10-22 | 356.3M | 2+team | no | 15 | - | - | accept, audit pending |
| `icu_locale_core` | 2.4.0 | 2026-10-22 | 330.6M | 1+team | no | 6 | - | - | accept, audit pending |
| `icu_normalizer` | 2.4.0 | 2026-10-22 | 348.9M | 1+team | no | 35 | - | - | accept, audit pending |
| `icu_normalizer_data` | 2.4.0 | 2026-10-22 | 348.8M | 1+team | no | 0 | - | - | accept, audit pending |
| `icu_properties` | 2.4.0 | 2026-10-22 | 351.8M | 2+team | no | 0 | - | - | accept, audit pending |
| `icu_properties_data` | 2.4.0 | 2026-10-22 | 352.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `icu_provider` | 2.4.0 | 2026-10-22 | 357.3M | 1+team | no | 19 | - | - | accept, audit pending |
| `idna_adapter` | 1.2.2 | 2026-04-27 | 327.5M | 3 | no | 0 | - | - | accept, audit pending |
| `imbl` | 7.0.2 | 2026-12-15 | 15.3M | 2 | no | 24 | - | - | accept, audit pending |
| `imbl-sized-chunks` | 0.2.0 | 2026-09-09 | 15.4M | 2 | no | 160 | - | 1 past | accept, audit pending |
| `indexmap` | 2.14.2 | 2026-12-12 | 607.1M | 2 | no | 12 | - | - | accept, audit pending |
| `inout` | 0.2.6 | 2026-11-07 | 189.6M | 1+team | no | 30 | - | - | accept, audit pending |
| `itertools` | 0.14.0 | 2026-12-13 | 575.1M | 3 | no | 10 | - | - | accept, audit pending |
| `jni` | 0.22.4 | 2026-12-15 | 111.4M | 4 | no | 391 | 1 extern | - | accept, audit pending (binding) |
| `jni-sys` | 0.4.1 | 2026-03-22 | 133.3M | 2 | no | 246 | 1 extern | - | accept, audit pending (binding) |
| `js-sys` | 0.3.107 | 2026-10-30 | 210.7M | 3+team | no | 28 | 157 extern | - | accept, audit pending (binding) |
| `libredox` | 0.1.25 | 2026-11-25 | 90.4M | 2 | no | 58 | 2 extern | - | accept, audit pending (binding) |
| `litemap` | 0.8.3 | 2026-08-13 | 351.7M | 1+team | no | 0 | - | - | accept, audit pending |
| `lock_api` | 0.4.14 | 2026-10-21 | 358.3M | 2 | no | 299 | - | 1 past | accept, audit pending |
| `markup5ever` | 0.39.0 | 2026-09-11 | 82.7M | 1+team | no | 1 | - | - | accept, audit pending |
| `memmap2` | 0.9.12 | 2026-10-21 | 152.4M | 4 | no | 96 | 1 extern | 1 past | accept, audit pending |
| `miniz_oxide` | 0.9.1 | 2026-03-13 | 398.3M | 2 | no | 0 | - | - | accept, audit pending |
| `mio` | 1.2.5 | 2026-12-11 | 403.4M | 1+team | no | 158 | - | 2 past | accept, audit pending (binding) |
| `notify-types` | 2.3.1 | 2026-11-15 | 65.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `once_cell` | 1.21.4 | 2026-03-12 | 491.2M | 2 | no | 50 | - | 1 past | accept, audit pending |
| `openssl-probe` | 0.2.2 | 2026-10-26 | 255.3M | 2+team | no | 5 | - | - | accept, audit pending |
| `ordered-float` | 5.5.1 | 2026-10-25 | 171.4M | 2+team | no | 36 | - | 1 past | accept, audit pending |
| `parking_lot` | 0.12.5 | 2026-10-21 | 360.2M | 2 | no | 87 | - | - | accept, audit pending |
| `parking_lot_core` | 0.9.12 | 2026-10-21 | 366.1M | 2 | no | 140 | - | - | accept, audit pending |
| `phf` | 0.13.1 | 2026-06-21 | 311.6M | 3 | partial | 0 | - | - | accept, audit pending |
| `phf_codegen` | 0.13.1 | 2026-06-21 | 141.8M | 3 | no | 0 | - | - | accept, audit pending |
| `phf_generator` | 0.13.1 | 2026-06-21 | 217.3M | 3 | partial | 0 | - | - | accept, audit pending |
| `phf_macros` | 0.13.1 | 2026-06-21 | 160.6M | 3 | no | 0 | - | - | accept, audit pending (proc-macro) |
| `phf_shared` | 0.13.1 | 2026-06-21 | 321.7M | 3 | partial | 0 | - | - | accept, audit pending |
| `piper` | 0.2.5 | 2026-02-28 | 61.9M | 1+team | no | 6 | - | - | accept, audit pending |
| `png` | 0.18.1 | 2026-02-14 | 155.1M | 2+team | no | 0 | - | - | accept, audit pending |
| `polling` | 3.11.0 | 2026-12-03 | 84.2M | 1+team | no | 110 | - | - | accept, audit pending |
| `poly1305` | 0.9.1 | 2026-07-08 | 70.7M | 1+team | no; NCC Group 2020 | 50 | - | - | accept, audit pending |
| `potential_utf` | 0.1.6 | 2026-08-13 | 325.2M | 2+team | no | 11 | - | - | accept, audit pending |
| `proptest-macro` | 0.6.0 | 2026-10-10 | 2.9M | 1+team | no | 0 | - | - | accept, audit pending (proc-macro) |
| `quick-xml` | 0.41.0 | 2026-08-22 | 229.5M | 3 | no | 8 | - | 2 past | accept, audit pending |
| `rand` | 0.10.4 | 2026-12-09 | 811.7M | 1+team | no | 18 | - | 1 past | accept, audit pending |
| `rand` | 0.8.8 | 2026-12-09 | 811.7M | 1+team | no | 14 | - | 1 past | accept, audit pending |
| `rand` | 0.9.5 | 2026-12-09 | 811.7M | 1+team | no | 21 | - | 1 past | accept, audit pending |
| `rand_xoshiro` | 0.7.0 | 2026-11-18 | 60.4M | 1+team | no | 0 | - | - | accept, audit pending |
| `rayon` | 1.12.0 | 2026-04-14 | 209.6M | 2 | no | 67 | - | - | accept, audit pending |
| `redox_syscall` | 0.5.18 | 2026-11-21 | 232.0M | 2 | no | 178 | - | - | accept, audit pending (binding) |
| `redox_users` | 0.5.3 | 2026-09-16 | 75.6M | 2 | no | 0 | - | - | accept, audit pending (binding) |
| `rgb` | 0.8.53 | 2026-02-25 | 53.5M | 2+team | no | 77 | - | 1 past | accept, audit pending |
| `rustls` | 0.23.46 | 2026-12-18 | 357.5M | 2+team | no; Cure53 2020 | 0 | - | 7 past | accept, audit pending |
| `rustls-native-certs` | 0.8.5 | 2026-10-13 | 240.9M | 2+team | no | 0 | - | - | accept, audit pending |
| `rustls-pki-types` | 1.16.0 | 2026-11-10 | 307.1M | 1+team | no | 2 | - | - | accept, audit pending |
| `rustls-platform-verifier` | 0.7.1 | 2026-09-24 | 151.1M | 2+team | no | 30 | - | - | accept, audit pending |
| `rustls-platform-verifier-android` | 0.2.0 | 2026-09-24 | 70.4M | 2+team | no | 0 | - | - | accept, audit pending |
| `rustls-webpki` | 0.103.17 | 2026-11-29 | 348.4M | 2+team | no | 0 | - | 6 past | accept, audit pending |
| `schannel` | 0.1.30 | 2026-12-08 | 118.4M | 2 | no | 94 | - | - | accept, audit pending |
| `security-framework` | 3.7.0 | 2026-02-20 | 143.4M | 2 | no | 405 | 2 extern | 1 past | accept, audit pending (binding) |
| `security-framework-sys` | 2.17.0 | 2026-02-20 | 121.4M | 2 | no | 4 | 25 extern | - | accept, audit pending (binding) |
| `serde_spanned` | 1.1.3 | 2026-11-06 | 323.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `signal-hook-registry` | 1.4.8 | 2026-12-05 | 299.0M | 1+team | no | 36 | - | - | accept, audit pending |
| `slab` | 0.4.12 | 2026-01-31 | 379.7M | 1+team | no | 9 | - | 1 past | accept, audit pending |
| `smallvec` | 1.16.6 | 2026-12-11 | 488.6M | 3+team | no | 82 | - | 5 past | accept, audit pending |
| `string_cache` | 0.9.0 | 2026-08-21 | 89.8M | 8+team | no | 19 | - | - | accept, audit pending |
| `string_cache_codegen` | 0.6.1 | 2026-09-14 | 74.4M | 1+team | no | 0 | - | - | accept, audit pending |
| `tendril` | 0.5.1 | 2026-07-06 | 71.6M | 1+team | no | 126 | - | - | accept, audit pending |
| `tiff` | 0.11.3 | 2026-02-10 | 67.3M | 2+team | no | 3 | - | - | accept, audit pending |
| `tinystr` | 0.8.5 | 2026-10-22 | 359.3M | 3+team | no | 22 | - | - | accept, audit pending |
| `tokio-macros` | 2.7.2 | 2026-07-29 | 325.6M | 1+team | no | 0 | - | - | accept, audit pending (proc-macro) |
| `tokio-rustls` | 0.26.6 | 2026-09-28 | 304.3M | 2+team | no | 0 | - | 1 past | accept, audit pending |
| `tokio-util` | 0.7.20 | 2026-10-09 | 306.7M | 2+team | no | 29 | - | - | accept, audit pending |
| `toml` | 1.2.2+spec-1.1.0 | 2026-11-25 | 398.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `toml_datetime` | 1.1.3+spec-1.1.0 | 2026-11-06 | 440.8M | 1+team | no | 0 | - | - | accept, audit pending |
| `toml_parser` | 1.1.7+spec-1.1.0 | 2026-11-25 | 260.8M | 1+team | no | 51 | - | - | accept, audit pending |
| `toml_writer` | 1.2.0+spec-1.1.0 | 2026-11-04 | 185.5M | 1+team | no | 0 | - | - | accept, audit pending |
| `tower` | 0.5.3 | 2026-01-12 | 310.0M | 2+team | no | 0 | - | - | accept, audit pending |
| `tower-http` | 0.6.11 | 2026-08-31 | 286.6M | 1+team | no | 1 | 1 extern | 1 past | accept, audit pending |
| `tracing-attributes` | 0.1.31 | 2026-12-11 | 309.5M | 1+team | no | 0 | - | - | accept, audit pending (proc-macro) |
| `unicode-width` | 0.2.3 | 2026-10-28 | 290.7M | 5 | no | 0 | - | - | accept, audit pending |
| `universal-hash` | 0.6.1 | 2026-02-27 | 130.6M | 2+team | no | 0 | - | - | accept, audit pending |
| `url` | 2.5.9 | 2026-11-20 | 344.3M | 3+team | no | 1 | - | 1 past | accept, audit pending |
| `wasm-bindgen` | 0.2.130 | 2026-10-30 | 226.9M | 3+team | no | 137 | 21 extern | - | accept, audit pending (binding) |
| `wasm-bindgen-futures` | 0.4.80 | 2026-10-30 | 146.2M | 2+team | no | 0 | - | - | accept, audit pending (binding) |
| `wasm-bindgen-macro` | 0.2.130 | 2026-10-30 | 226.4M | 3+team | no | 0 | - | - | accept, audit pending (binding, proc-macro) |
| `wasm-bindgen-macro-support` | 0.2.130 | 2026-10-30 | 226.8M | 3+team | no | 51 | 9 extern | - | accept, audit pending (binding) |
| `wasm-bindgen-shared` | 0.2.130 | 2026-10-30 | 226.5M | 3+team | no | 0 | links `wasm_bindgen` | - | accept, audit pending (binding) |
| `wayland-backend` | 0.3.17 | 2026-08-14 | 41.2M | 1+team | no | 212 | 2 C/asm files, 2 extern | - | accept, audit pending (binding) |
| `wayland-scanner` | 0.31.11 | 2026-07-22 | 43.2M | 1+team | no | 2 | - | - | accept, audit pending (binding, proc-macro) |
| `wayland-sys` | 0.31.11 | 2026-03-31 | 47.6M | 1+team | no | 37 | - | - | accept, audit pending (binding) |
| `web-sys` | 0.3.107 | 2026-10-30 | 161.2M | 3+team | no | 17 | 1476 extern | - | accept, audit pending (binding) |
| `web_atoms` | 0.2.6 | 2026-09-11 | 59.1M | 1+team | no | 0 | - | - | accept, audit pending |
| `weezl` | 0.1.12 | 2026-05-15 | 93.4M | 1+team | no | 0 | - | - | accept, audit pending |
| `writeable` | 0.6.4 | 2026-08-13 | 351.0M | 1+team | no | 3 | - | - | accept, audit pending |
| `yoke` | 0.8.4 | 2026-10-22 | 356.8M | 1+team | no | 120 | - | - | accept, audit pending |
| `yoke-derive` | 0.8.4 | 2026-09-30 | 356.8M | 1+team | no | 11 | - | - | accept, audit pending (proc-macro) |
| `zerocopy` | 0.8.64 | 2026-11-25 | 416.8M | 2 | no | 550 | - | 1 past | accept, audit pending |
| `zerofrom` | 0.1.8 | 2026-05-12 | 338.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `zerofrom-derive` | 0.1.8 | 2026-09-15 | 344.4M | 1+team | no | 0 | - | - | accept, audit pending (proc-macro) |
| `zeroize_derive` | 1.5.0 | 2026-06-12 | 156.8M | 1+team | no | 0 | - | 1 past | accept, audit pending (proc-macro) |
| `zerotrie` | 0.2.5 | 2026-08-13 | 326.1M | 1+team | no | 7 | - | - | accept, audit pending |
| `zerovec` | 0.11.9 | 2026-10-22 | 357.6M | 1+team | no | 241 | - | 1 past | accept, audit pending |
| `zerovec-derive` | 0.11.7 | 2026-10-22 | 356.1M | 1+team | no | 10 | - | 1 past | accept, audit pending (proc-macro) |
| `allocator-api2` | 0.2.21 | 2026-11-26 | 240.6M | 1 | yes | 257 | 1 extern | - | accept |
| `async-task` | 4.7.1 | 2026-12-03 | 68.2M | 1+team | yes | 52 | - | - | accept |
| `base64` | 0.22.1 | 2026-08-04 | 709.9M | 2 | yes | 0 | - | 1 past | accept |
| `base64` | 0.23.1 | 2026-08-04 | 709.9M | 2 | yes | 20 | - | 1 past | accept |
| `bit-set` | 0.11.1 | 2026-07-10 | 233.8M | 2+team | yes | 2 | - | - | accept |
| `block-buffer` | 0.10.4 | 2026-12-18 | 551.0M | 1+team | yes | 4 | - | - | accept |
| `bumpalo` | 3.20.4 | 2026-11-13 | 263.0M | 2 | yes | 205 | - | 2 past | accept |
| `byteorder` | 1.5.0 | 2026-12-01 | 266.4M | 1 | yes | 40 | - | - | accept |
| `cfg_aliases` | 0.2.2 | 2026-07-16 | 314.1M | 1+team | yes | 0 | - | - | accept |
| `chacha20` | 0.10.2 | 2026-08-27 | 294.6M | 1+team | yes; NCC Group 2020 | 66 | - | 1 past | accept |
| `color_quant` | 1.1.0 | 2026-05-09 | 69.1M | 2+team | yes | 0 | - | - | accept |
| `cpufeatures` | 0.3.1 | 2026-12-09 | 611.5M | 1+team | yes | 11 | - | - | accept |
| `encoding_rs` | 0.8.44 | 2026-10-30 | 202.3M | 1 | yes | 181 | - | - | accept |
| `errno` | 0.3.15 | 2026-11-12 | 389.9M | 2 | yes | 12 | 2 extern | - | accept (binding) |
| `futures` | 0.3.34 | 2026-08-11 | 261.8M | 1 | yes | 0 | - | - | accept |
| `futures-channel` | 0.3.34 | 2026-08-11 | 355.6M | 1 | yes | 22 | - | - | accept |
| `futures-core` | 0.3.34 | 2026-08-11 | 398.6M | 1 | yes | 5 | - | - | accept |
| `futures-executor` | 0.3.34 | 2026-08-11 | 279.4M | 1 | yes | 9 | - | - | accept |
| `futures-io` | 0.3.34 | 2026-08-11 | 329.4M | 1 | yes | 0 | - | - | accept |
| `futures-lite` | 2.6.1 | 2026-12-02 | 99.4M | 1+team | yes | 1 | - | - | accept |
| `futures-macro` | 0.3.34 | 2026-08-11 | 310.7M | 1 | yes | 2 | - | - | accept (proc-macro) |
| `futures-sink` | 0.3.34 | 2026-08-11 | 352.7M | 1 | yes | 2 | - | - | accept |
| `httpdate` | 1.0.3 | 2026-12-14 | 246.7M | 1 | yes | 0 | - | - | accept |
| `miniz_oxide` | 0.8.9 | 2026-03-13 | 398.3M | 2 | yes | 0 | - | - | accept |
| `multiversion_no_op` | 1.0.0 | 2026-07-30 | 75.6M | 1 | yes | 0 | - | - | accept (proc-macro) |
| `num-conv` | 0.2.2 | 2026-05-18 | 281.8M | 1 | yes | 0 | - | - | accept |
| `objc2` | 0.6.5 | 2026-10-05 | 87.0M | 2 | yes | 987 | 10 extern | - | accept (binding) |
| `pkg-config` | 0.3.34 | 2026-08-14 | 339.6M | 1 | yes | 0 | - | - | accept |
| `portable-atomic-util` | 0.2.8 | 2026-09-04 | 98.0M | 1 | yes | 144 | - | - | accept |
| `rand_chacha` | 0.3.1 | 2026-02-02 | 499.0M | 1+team | yes | 1 | - | - | accept |
| `rand_chacha` | 0.9.0 | 2026-02-02 | 499.0M | 1+team | yes | 0 | - | - | accept |
| `rand_core` | 0.10.1 | 2026-09-02 | 816.9M | 1+team | yes | 0 | - | 2 past | accept |
| `rand_core` | 0.6.4 | 2026-09-02 | 816.9M | 1+team | yes | 2 | - | 2 past | accept |
| `rand_core` | 0.9.5 | 2026-09-02 | 816.9M | 1+team | yes | 0 | - | 2 past | accept |
| `rand_xorshift` | 0.5.0 | 2026-02-02 | 116.7M | 1+team | yes | 0 | - | - | accept |
| `rustc-hash` | 1.1.0 | 2026-12-15 | 394.5M | 1 | yes | 0 | - | - | accept |
| `semver` | 1.0.28 | 2026-04-04 | 369.0M | 1 | yes | 47 | - | - | accept |
| `sha2` | 0.10.9 | 2026-11-30 | 512.7M | 2+team | yes | 29 | - | 1 past | accept |
| `shlex` | 2.0.1 | 2026-05-17 | 476.6M | 2 | yes | 6 | - | 1 past | accept |
| `similar` | 2.7.0 | 2026-12-12 | 92.0M | 1 | yes | 0 | - | - | accept |
| `sync_wrapper` | 1.0.2 | 2026-12-05 | 290.8M | 1+team | yes | 4 | - | - | accept |
| `target-features` | 0.1.6 | 2026-09-05 | 5.9M | 1 | yes | 0 | - | - | accept |
| `thiserror` | 1.0.69 | 2026-09-23 | 679.5M | 1 | yes | 0 | - | - | accept |
| `thiserror-impl` | 1.0.69 | 2026-09-23 | 679.4M | 1 | yes | 0 | - | - | accept (proc-macro) |
| `time-core` | 0.1.9 | 2026-06-12 | 286.2M | 1 | yes | 0 | - | - | accept |
| `tinyvec` | 1.13.3 | 2026-09-13 | 318.6M | 1+team | yes | 0 | - | - | accept |
| `tracing-core` | 0.1.36 | 2026-12-11 | 355.8M | 1+team | yes | 28 | - | - | accept |
| `unicode-normalization` | 0.1.26 | 2026-10-16 | 200.6M | 5 | yes | 5 | - | - | accept |
| `unicode-segmentation` | 1.13.3 | 2026-12-08 | 232.3M | 5 | yes | 0 | - | - | accept |
| `utf8_iter` | 1.1.0 | 2026-10-29 | 320.9M | 1 | yes | 16 | - | - | accept |
| `utf_types` | 1.0.0 | 2026-10-29 | 68.6M | 1 | yes | 31 | - | - | accept |
| `want` | 0.3.2 | 2026-10-05 | 275.3M | 1 | yes | 0 | - | - | accept |
| `wasip2` | 1.0.4+wasi-0.2.12 | 2026-12-03 | 146.1M | 2 | yes | 742 | 200 extern | - | accept |
| `windows-link` | 0.2.1 | 2026-11-30 | 257.0M | 1 | yes | 0 | - | - | accept (binding) |
| `wit-bindgen` | 0.57.1 | 2026-12-11 | 180.7M | 1 | yes | 253 | 2 C/asm files, 15 extern | - | accept (binding) |
| `aligned` | 0.4.3 | 2025-12-15 | 25.9M | 2+team | no | 12 | - | - | not built |
| `aligned-vec` | 0.6.4 | 2025-03-15 | 42.7M | 1 | no | 56 | - | - | not built |
| `arbitrary` | 1.5.0 | 2026-10-06 | 66.3M | 1+team | yes | 5 | - | - | not built |
| `arg_enum_proc_macro` | 0.3.4 | 2023-09-12 | 26.0M | 1 | no | 0 | - | - | not built (proc-macro) |
| `as-slice` | 0.2.1 | 2021-03-25 | 28.5M | 2 | yes | 0 | - | - | not built |
| `av-scenechange` | 0.14.1 | 2026-10-26 | 24.4M | 2+team | no | 48 | 27 C/asm files, 10 extern | - | not built |
| `av1-grain` | 0.2.5 | 2026-06-22 | 26.4M | 2 | no | 16 | - | - | not built |
| `avif-serialize` | 0.8.9 | 2026-05-07 | 26.2M | 1 | no | 0 | - | - | not built |
| `bitstream-io` | 4.10.0 | 2026-04-14 | 29.3M | 1 | no | 0 | - | - | not built |
| `borsh` | 1.8.1 | 2026-12-07 | 99.5M | 1 | no | 6 | - | 1 past | not built |
| `borsh-derive` | 1.8.1 | 2026-12-07 | 74.0M | 1 | no | 0 | - | - | not built (proc-macro) |
| `built` | 0.8.1 | 2026-11-20 | 30.8M | 1 | no | 0 | - | - | not built |
| `equator` | 0.4.2 | 2025-10-20 | 46.5M | 1 | no | 46 | - | - | not built |
| `equator-macro` | 0.4.2 | 2025-10-20 | 46.5M | 1 | no | 3 | - | - | not built (proc-macro) |
| `imgref` | 1.12.3 | 2026-08-26 | 27.5M | 2 | no | 12 | - | - | not built |
| `interpolate_name` | 0.2.4 | 2023-09-12 | 12.8M | 1 | no | 0 | - | - | not built (proc-macro) |
| `libfuzzer-sys` | 0.4.13 | 2026-06-04 | 27.9M | 5 | no | 9 | 51 C/asm files, 1 extern | - | not built |
| `loop9` | 0.1.5 | 2024-01-15 | 25.6M | 1+team | no | 1 | - | - | not built |
| `lru-slab` | 0.1.3 | 2026-09-13 | 191.8M | 1 | yes | 2 | - | - | not built |
| `maybe-rayon` | 0.1.1 | 2023-02-03 | 26.8M | 1 | yes | 0 | - | - | not built |
| `no_std_io2` | 0.9.4 | 2026-05-05 | 28.7M | 1 | no | 11 | - | - | not built |
| `noop_proc_macro` | 0.3.0 | 2020-06-19 | 26.1M | 1 | no | 0 | - | - | not built (proc-macro) |
| `num-derive` | 0.4.2 | 2026-07-21 | 85.2M | 1 | yes | 0 | - | - | not built (proc-macro) |
| `objc2-io-surface` | 0.3.2 | 2025-10-04 | 48.1M | 2 | yes | 149 | 152 extern | - | not built (binding) |
| `pastey` | 0.1.1 | 2026-05-20 | 105.1M | 1 | no | 0 | - | - | not built (proc-macro) |
| `quinn` | 0.11.12 | 2026-09-14 | 198.0M | 2 | no | 5 | - | 1 past | not built |
| `quinn-proto` | 0.11.19 | 2026-09-30 | 200.7M | 2 | no | 5 | - | 12 past | not built |
| `quinn-udp` | 0.5.16 | 2026-09-30 | 200.9M | 3 | yes | 69 | 1 extern | 1 past | not built |
| `rand_pcg` | 0.10.3 | 2026-11-18 | 166.9M | 1+team | no | 0 | - | - | not built |
| `rav1e` | 0.8.1 | 2025-06-16 | 26.2M | 1 | no | 319 | 94 C/asm files | - | not built |
| `ravif` | 0.13.0 | 2026-01-19 | 26.1M | 1 | no | 0 | - | - | not built |
| `simd_helpers` | 0.1.0 | 2026-11-24 | 26.1M | 1 | no | 0 | - | - | not built (proc-macro) |
| `time-macros` | 0.2.32 | 2026-07-20 | 277.7M | 1 | no | 7 | - | - | not built (proc-macro) |
| `unicode-xid` | 0.2.6 | 2024-09-19 | 168.7M | 6 | yes | 0 | - | - | not built |
| `v_frame` | 0.3.9 | 2026-06-20 | 26.3M | 2 | no | 8 | - | - | not built |
| `valuable` | 0.1.1 | 2025-01-17 | 110.2M | 2+team | yes | 0 | - | - | not built |
| `y4m` | 0.8.0 | 2023-04-21 | 24.4M | 3+team | no | 3 | - | - | not built |
| `zlib-rs` | 0.6.8 | 2026-12-15 | 207.4M | 2 | no | 455 | 4 extern | 1 past | not built |

### Transitive crates: tor

| Parent | Crates | act | accept | accept, audit pending | watch | review | not built |
|---|---:|---:|---:|---:|---:|---:|---:|
| arti (arti-client, tor-*) | 395 | 4 | 21 | 151 | 127 | 48 | 44 |
| `proptest` | 11 | 0 | 2 | 1 | 2 | 3 | 3 |
| `vstd` | 6 | 0 | 1 | 5 | 0 | 0 | 0 |
| `tracing-subscriber` | 4 | 0 | 0 | 0 | 2 | 2 | 0 |
| shared by two or more parents | 99 | 3 | 17 | 28 | 42 | 6 | 3 |

#### tor: arti (arti-client, tor-*)

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `humantime` | 2.4.0 | 2026-07-02 | 90.0M | 2 | yes | 0 | - | RUSTSEC-2026-0542 (unmaintained); 1 past | act |
| `libsqlite3-sys` | 0.38.2 | 2026-12-10 | 151.4M | 2 | no | 3581 | links `sqlite3`, 9 C/asm files, 960 extern | RUSTSEC-2026-0459 (vulnerability, ignored in deny.toml); 2 past | act |
| `paste` | 1.0.15 | 2024-05-07 | 159.9M | 1 | no | 0 | - | RUSTSEC-2024-0436 (unmaintained); 1 past | act (proc-macro) |
| `rsa` | 0.9.10 | 2026-11-08 | 91.1M | 1+team | no | 0 | - | RUSTSEC-2023-0071 (vulnerability, ignored in deny.toml); 1 past | act |
| `ascii` | 1.1.0 | 2022-09-18 | 34.7M | 4 | yes | 93 | - | 1 past | review |
| `asynchronous-codec` | 0.7.0 | 2023-10-11 | 8.5M | 2 | no | 0 | - | - | review |
| `blanket` | 0.3.0 | 2024-03-04 | 773k | 1 | no | 0 | - | - | review (proc-macro) |
| `by_address` | 1.2.1 | 2024-03-27 | 38.5M | 1 | no | 2 | - | - | review |
| `cookie-factory` | 0.3.3 | 2024-03-21 | 15.5M | 2 | no | 0 | - | - | review |
| `curve25519-dalek-derive` | 0.1.1 | 2023-10-31 | 109.2M | 1 | no | 5 | - | - | review (proc-macro) |
| `derive_builder_core_fork_arti` | 0.11.2 | 2022-05-06 | 564k | 2 | no | 0 | - | - | review |
| `derive_builder_fork_arti` | 0.11.2 | 2022-05-06 | 565k | 2 | no | 0 | - | - | review |
| `derive_builder_macro_fork_arti` | 0.11.2 | 2022-05-06 | 564k | 2 | no | 0 | - | - | review (proc-macro) |
| `enum_dispatch` | 0.3.13 | 2024-03-28 | 29.6M | 1 | no | 0 | - | - | review (proc-macro) |
| `extend` | 1.2.0 | 2023-03-18 | 1.8M | 1 | yes | 0 | - | - | review (proc-macro) |
| `fallible-iterator` | 0.3.0 | 2023-05-22 | 147.9M | 2 | yes | 0 | - | - | review |
| `fallible-streaming-iterator` | 0.1.9 | 2018-05-02 | 90.9M | 1 | yes | 0 | - | - | review |
| `figment` | 0.10.19 | 2024-05-17 | 15.3M | 1 | no | 0 | - | - | review |
| `fluid-let` | 1.0.0 | 2021-10-12 | 539k | 1 | no | 10 | - | - | review |
| `funty` | 2.0.0 | 2023-01-29 | 82.1M | 1+team | no | 0 | - | - | review |
| `futures-rustls` | 0.26.0 | 2024-03-22 | 6.8M | 2 | no | 0 | - | - | review |
| `glob-match` | 0.2.1 | 2023-02-07 | 3.7M | 1 | no | 1 | - | - | review |
| `heck` | 0.5.0 | 2024-03-12 | 468.8M | 2 | yes | 0 | - | - | review |
| `hex` | 0.4.3 | 2021-03-03 | 271.4M | 1 | yes | 0 | - | - | review |
| `hostname-validator` | 1.1.1 | 2022-03-26 | 4.9M | 2 | no | 0 | - | - | review |
| `humantime-serde` | 1.1.1 | 2022-03-11 | 19.0M | 1 | no | 0 | - | - | review |
| `ident_case` | 1.0.1 | 2019-03-18 | 200.6M | 1 | yes | 0 | - | - | review |
| `iprange` | 0.6.7 | 2022-01-17 | 1.5M | 1 | no | 2 | - | - | review |
| `minimal-lexical` | 0.2.1 | 2021-10-04 | 196.6M | 1 | no | 42 | - | - | review |
| `nonany` | 0.3.0 | 2024-10-09 | 453k | 1 | no | 2 | - | - | review |
| `option-ext` | 0.2.0 | 2023-01-11 | 107.4M | 1 | yes | 0 | - | - | review |
| `parking` | 2.2.1 | 2024-09-07 | 167.2M | 1+team | yes | 0 | - | - | review |
| `postage` | 0.5.0 | 2022-04-14 | 3.9M | 1 | no | 11 | - | - | review |
| `rustc_version` | 0.4.1 | 2024-08-28 | 297.6M | 2 | yes | 0 | - | - | review |
| `same-file` | 1.0.6 | 2020-01-11 | 259.7M | 1 | no | 3 | - | - | review |
| `scopeguard` | 1.2.0 | 2023-07-17 | 349.1M | 2 | no | 4 | - | - | review |
| `serde-value` | 0.7.0 | 2020-07-17 | 53.9M | 1 | yes | 0 | - | - | review |
| `static_assertions` | 1.1.0 | 2019-11-03 | 192.9M | 1 | yes | 1 | - | - | review |
| `strsim` | 0.10.0 | 2024-04-02 | 344.2M | 2 | yes | 0 | - | - | review |
| `strsim` | 0.11.1 | 2024-04-02 | 344.2M | 2 | yes | 0 | - | - | review |
| `tap` | 1.0.1 | 2021-02-13 | 85.9M | 2 | yes | 0 | - | - | review |
| `uncased` | 0.9.10 | 2024-01-22 | 23.9M | 1 | no | 5 | - | - | review |
| `unicode-xid` | 0.2.6 | 2024-09-19 | 168.7M | 6 | yes | 0 | - | - | review |
| `vcpkg` | 0.2.15 | 2021-06-19 | 213.6M | 4+team | yes | 0 | - | - | review |
| `version_check` | 0.9.5 | 2024-07-25 | 389.8M | 1 | no | 0 | - | - | review |
| `visibility` | 0.1.1 | 2024-08-13 | 8.2M | 1 | yes | 0 | - | - | review (proc-macro) |
| `void` | 1.0.2 | 2016-04-18 | 18.1M | 1 | yes | 0 | - | - | review |
| `web-time` | 1.1.0 | 2024-03-01 | 160.2M | 1 | yes | 0 | 1 extern | - | review |
| `winapi` | 0.3.9 | 2020-06-26 | 148.3M | 1 | no | 104 | 788 extern | - | review (binding) |
| `winapi-i686-pc-windows-gnu` | 0.4.0 | 2018-01-18 | 127.3M | 1 | no | 0 | - | - | review (binding) |
| `winapi-x86_64-pc-windows-gnu` | 0.4.0 | 2018-01-18 | 128.1M | 1 | no | 0 | - | - | review (binding) |
| `wyz` | 0.5.1 | 2022-11-16 | 82.5M | 1 | no | 17 | - | - | review |
| `adler2` | 2.0.1 | 2025-06-09 | 285.9M | 1 | yes | 0 | - | - | watch |
| `amplify` | 4.9.0 | 2026-12-18 | 596k | 1 | no | 9 | - | - | watch |
| `amplify_derive` | 4.0.1 | 2026-12-15 | 595k | 1 | no | 0 | - | - | watch (proc-macro) |
| `amplify_num` | 0.5.4 | 2026-11-18 | 598k | 1 | no | 0 | - | - | watch |
| `amplify_syn` | 2.0.1 | 2026-12-15 | 585k | 1 | no | 0 | - | - | watch |
| `asn1-rs` | 0.7.2 | 2026-05-18 | 92.2M | 1 | no | 0 | - | - | watch |
| `asn1-rs-derive` | 0.6.0 | 2025-04-14 | 91.5M | 1 | no | 0 | - | - | watch (proc-macro) |
| `asn1-rs-impl` | 0.2.0 | 2025-04-14 | 79.5M | 1 | no | 0 | - | - | watch (proc-macro) |
| `async-trait` | 0.1.92 | 2026-08-08 | 270.2M | 1 | no | 0 | - | - | watch (proc-macro) |
| `async_executors` | 0.7.0 | 2026-12-17 | 511k | 1 | no | 0 | - | - | watch |
| `atomic` | 0.5.3 | 2025-06-20 | 44.7M | 1 | no | 46 | - | - | watch |
| `atomic` | 0.6.1 | 2025-06-20 | 44.7M | 1 | no | 46 | - | - | watch |
| `bstr` | 1.14.0 | 2026-11-18 | 159.8M | 1 | no | 41 | - | - | watch |
| `coarsetime` | 0.1.38 | 2026-12-10 | 3.3M | 1 | no | 7 | 4 extern | - | watch |
| `convert_case` | 0.10.0 | 2026-08-27 | 210.9M | 1 | no | 0 | - | - | watch |
| `crc32fast` | 1.5.5 | 2026-11-24 | 324.8M | 1 | no | 23 | - | - | watch |
| `darling` | 0.14.4 | 2026-08-20 | 330.9M | 1 | no | 0 | - | - | watch |
| `darling` | 0.21.3 | 2026-08-20 | 330.9M | 1 | no | 0 | - | - | watch |
| `darling` | 0.24.1 | 2026-08-20 | 330.9M | 1 | no | 0 | - | - | watch |
| `darling_core` | 0.14.4 | 2026-08-20 | 331.0M | 1 | no | 0 | - | - | watch |
| `darling_core` | 0.21.3 | 2026-08-20 | 331.0M | 1 | no | 0 | - | - | watch |
| `darling_core` | 0.24.1 | 2026-08-20 | 331.0M | 1 | no | 0 | - | - | watch |
| `darling_macro` | 0.14.4 | 2026-08-20 | 330.8M | 1 | no | 0 | - | - | watch (proc-macro) |
| `darling_macro` | 0.21.3 | 2026-08-20 | 330.8M | 1 | no | 0 | - | - | watch (proc-macro) |
| `darling_macro` | 0.24.1 | 2026-08-20 | 330.8M | 1 | no | 0 | - | - | watch (proc-macro) |
| `data-encoding` | 2.11.1 | 2026-08-03 | 203.4M | 1 | no | 6 | - | - | watch |
| `der-parser` | 10.0.0 | 2025-01-21 | 91.0M | 1 | no | 0 | - | - | watch |
| `deranged` | 0.5.9 | 2026-10-13 | 282.6M | 1 | no | 71 | - | - | watch |
| `derive-deftly` | 1.14.0 | 2026-12-16 | 663k | 3 | no | 0 | - | - | watch |
| `derive-deftly-macros` | 1.14.0 | 2026-12-16 | 663k | 1 | no | 0 | - | - | watch (proc-macro) |
| `derive_more` | 2.1.1 | 2025-12-22 | 195.6M | 1 | no | 0 | - | - | watch |
| `derive_more-impl` | 2.1.1 | 2025-12-22 | 162.5M | 1 | no | 1 | - | - | watch (proc-macro) |
| `directories` | 6.0.0 | 2025-01-12 | 20.8M | 1 | no | 0 | - | - | watch |
| `dirs` | 6.0.0 | 2026-09-05 | 138.1M | 1 | no | 0 | - | - | watch |
| `dirs-sys` | 0.5.0 | 2025-01-11 | 137.8M | 1 | no | 4 | - | - | watch |
| `downcast-rs` | 2.0.2 | 2025-09-01 | 84.2M | 1 | no | 0 | - | - | watch |
| `dyn-clone` | 1.0.20 | 2025-07-27 | 183.0M | 1 | no | 5 | - | - | watch |
| `educe` | 0.4.23 | 2026-11-08 | 42.0M | 1 | no | 2 | - | - | watch (proc-macro) |
| `enum-ordinalize` | 3.1.15 | 2026-07-29 | 44.4M | 1 | no | 14 | - | - | watch (proc-macro) |
| `fiat-crypto` | 0.3.0 | 2025-06-04 | 67.6M | 1 | yes | 0 | - | - | watch |
| `filetime` | 0.2.30 | 2026-11-16 | 146.9M | 1 | no | 9 | - | - | watch |
| `flate2` | 1.1.11 | 2026-11-06 | 306.3M | 1 | no | 36 | - | - | watch |
| `foldhash` | 0.1.5 | 2025-08-23 | 459.0M | 1 | yes | 3 | - | - | watch |
| `getset` | 0.1.7 | 2026-12-14 | 19.4M | 1 | no | 0 | - | - | watch (proc-macro) |
| `hashbrown` | 0.15.5 | 2026-11-22 | 1144.9M | 1 | no | 308 | - | 1 past | watch |
| `hashbrown` | 0.16.1 | 2026-11-22 | 1144.9M | 1 | partial | 337 | - | 1 past | watch |
| `httparse` | 1.10.1 | 2025-03-03 | 315.2M | 1 | no | 78 | - | - | watch |
| `idna` | 1.1.0 | 2025-08-21 | 347.7M | 1+team | yes | 17 | - | 1 past | watch |
| `imara-diff` | 0.2.0 | 2025-06-14 | 6.6M | 1 | no | 10 | - | - | watch |
| `inotify` | 0.11.5 | 2026-08-14 | 75.5M | 1 | no | 21 | - | - | watch (binding) |
| `inotify-sys` | 0.1.8 | 2026-07-07 | 72.1M | 1 | no | 0 | - | - | watch (binding) |
| `inventory` | 0.3.25 | 2026-12-17 | 59.6M | 1 | no | 16 | 1 extern | 2 past | watch |
| `ipnet` | 2.12.2 | 2026-11-29 | 272.4M | 1 | no | 0 | - | - | watch |
| `kqueue` | 1.2.1 | 2026-08-04 | 37.5M | 1 | no | 14 | - | - | watch (binding) |
| `kqueue-sys` | 1.1.2 | 2026-05-14 | 37.5M | 1 | no | 11 | 1 extern | - | watch (binding) |
| `liblzma` | 0.4.9 | 2026-10-19 | 11.1M | 1 | no | 45 | - | - | watch |
| `liblzma-sys` | 0.4.9 | 2026-12-12 | 11.2M | 1 | no | 181 | links `lzma`, 226 C/asm files, 115 extern | - | watch |
| `nom` | 7.1.3 | 2025-01-26 | 302.7M | 1 | yes | 6 | - | - | watch |
| `ntapi` | 0.4.3 | 2026-02-10 | 35.1M | 1 | no | 29 | 163 extern | - | watch (binding) |
| `num-bigint` | 0.4.8 | 2026-07-05 | 292.6M | 1 | no | 8 | - | - | watch |
| `num-bigint-dig` | 0.8.6 | 2025-11-12 | 80.5M | 1 | no | 2 | - | - | watch |
| `num-integer` | 0.1.47 | 2026-08-12 | 287.5M | 1 | no | 0 | - | - | watch |
| `num-iter` | 0.1.46 | 2026-07-07 | 156.6M | 1 | no | 0 | - | - | watch |
| `num_enum` | 0.7.6 | 2026-03-15 | 86.6M | 1 | no | 2 | - | - | watch |
| `num_enum_derive` | 0.7.6 | 2026-03-15 | 86.6M | 1 | no | 6 | - | - | watch (proc-macro) |
| `objc2-core-foundation` | 0.3.2 | 2025-10-04 | 82.1M | 2 | yes | 3104 | 1896 extern | - | watch (binding) |
| `objc2-io-kit` | 0.3.2 | 2025-10-04 | 22.3M | 2 | no | 5356 | 522 extern | - | watch (binding) |
| `os_str_bytes` | 6.6.1 | 2026-07-16 | 22.1M | 1 | no | 22 | - | 1 past | watch |
| `pem-rfc7468` | 0.7.0 | 2025-11-08 | 159.9M | 1+team | yes | 1 | - | - | watch |
| `percent-encoding` | 2.3.2 | 2025-08-21 | 368.7M | 1+team | yes | 4 | - | - | watch |
| `pin-project` | 1.2.0 | 2026-11-19 | 181.7M | 1 | no | 9 | - | - | watch |
| `pin-project-internal` | 1.2.0 | 2026-11-19 | 181.7M | 1 | no | 10 | - | - | watch (proc-macro) |
| `powerfmt` | 0.2.1 | 2026-10-05 | 275.3M | 1 | no | 5 | - | - | watch |
| `ppv-lite86` | 0.2.21 | 2025-03-09 | 311.6M | 1 | no | 168 | - | - | watch |
| `pwd-grp` | 1.0.2 | 2025-11-05 | 588k | 2 | no | 25 | - | - | watch |
| `r-efi` | 5.3.0 | 2026-11-13 | 296.3M | 1 | no | 8 | - | - | watch (binding) |
| `radium` | 0.7.0 | 2025-07-09 | 83.4M | 2+team | no | 0 | - | - | watch |
| `rangemap` | 1.8.0 | 2026-11-24 | 29.1M | 1 | no | 0 | - | - | watch |
| `rdrand` | 0.9.0 | 2026-05-15 | 5.8M | 1 | no | 32 | 2 extern | - | watch |
| `regex` | 1.13.2 | 2026-11-18 | 413.0M | 1 | no | 2 | - | 1 past | watch |
| `regex-automata` | 0.4.19 | 2026-11-18 | 454.8M | 1 | no | 57 | - | - | watch |
| `reseeding_rng` | 0.10.7 | 2026-06-25 | 463k | 1 | no | 0 | - | - | watch |
| `rsqlite-vfs` | 0.1.1 | 2026-09-20 | 18.2M | 1 | no | 79 | 3 extern | - | watch |
| `rusticata-macros` | 4.1.0 | 2025-03-17 | 78.3M | 1 | no | 0 | - | - | watch |
| `sanitize-filename` | 0.6.0 | 2026-10-11 | 3.8M | 1 | no | 0 | - | - | watch |
| `serde_ignored` | 0.1.14 | 2025-09-14 | 30.2M | 1 | no | 0 | - | - | watch |
| `serde_with` | 3.25.0 | 2026-11-19 | 137.2M | 1 | no | 4 | - | - | watch |
| `serde_with_macros` | 3.25.0 | 2026-11-19 | 133.8M | 1 | no | 0 | - | - | watch (proc-macro) |
| `simd-adler32` | 0.3.10 | 2026-07-14 | 273.6M | 1 | no | 36 | - | - | watch |
| `siphasher` | 1.0.4 | 2026-12-10 | 263.0M | 1 | no | 12 | - | - | watch |
| `slotmap` | 1.1.1 | 2025-12-06 | 55.8M | 1 | no | 104 | - | - | watch |
| `sqlite-wasm-rs` | 0.5.5 | 2026-12-17 | 18.3M | 1 | no | 479 | links `wsqlite3`, 64 C/asm files, 665 extern | - | watch |
| `ssh-cipher-fork-arti` | 0.2.0 | 2026-03-16 | 390k | 4 | no | 0 | - | - | watch |
| `ssh-encoding-fork-arti` | 0.2.0 | 2026-03-16 | 390k | 4 | no | 0 | - | - | watch |
| `ssh-key-fork-arti` | 0.6.7 | 2026-03-16 | 388k | 4 | no | 0 | - | - | watch |
| `stable_deref_trait` | 1.2.1 | 2025-10-09 | 344.4M | 3 | no | 25 | - | - | watch |
| `strobe-rs` | 0.13.0 | 2026-03-30 | 370k | 1 | no | 0 | - | - | watch |
| `strum` | 0.28.0 | 2026-02-22 | 242.1M | 1 | no | 0 | - | - | watch |
| `strum_macros` | 0.28.0 | 2026-02-22 | 244.2M | 1 | no | 0 | - | - | watch (proc-macro) |
| `syn` | 1.0.109 | 2026-11-09 | 1156.9M | 1 | no | 27 | 3 extern | - | watch |
| `synstructure` | 0.14.0 | 2026-07-30 | 398.2M | 1 | no | 5 | - | - | watch |
| `sysinfo` | 0.38.4 | 2026-11-30 | 73.7M | 1 | no | 581 | 1 C/asm files, 8 extern | - | watch |
| `thiserror` | 2.0.21 | 2026-09-23 | 679.5M | 1 | no | 0 | - | - | watch |
| `thiserror-impl` | 2.0.21 | 2026-09-23 | 679.4M | 1 | no | 0 | - | - | watch (proc-macro) |
| `time` | 0.3.55 | 2026-08-01 | 310.5M | 1 | no | 272 | 2 extern | 2 past | watch |
| `time-macros` | 0.2.32 | 2026-07-20 | 277.7M | 1 | no | 7 | - | - | watch (proc-macro) |
| `toml_write` | 0.1.2 | 2025-06-06 | 94.6M | 1+team | no | 0 | - | - | watch |
| `typed-index-collections` | 3.5.0 | 2026-12-03 | 2.9M | 1 | no | 42 | - | - | watch |
| `typenum` | 1.20.1 | 2026-05-29 | 404.1M | 1 | no | 0 | - | - | watch |
| `walkdir` | 2.5.1 | 2026-12-12 | 264.9M | 1 | no | 0 | 1 C/asm files | - | watch |
| `winapi-util` | 0.1.11 | 2025-09-07 | 165.1M | 1 | no | 22 | - | - | watch (binding) |
| `windows` | 0.62.2 | 2026-11-30 | 142.6M | 1 | no | 326383 | - | 1 past | watch (binding) |
| `windows-collections` | 0.3.2 | 2026-11-30 | 85.9M | 1 | no | 147 | - | - | watch (binding) |
| `windows-core` | 0.62.2 | 2026-11-30 | 210.0M | 1 | no | 224 | - | - | watch (binding) |
| `windows-future` | 0.3.2 | 2026-11-30 | 86.1M | 1 | no | 196 | - | - | watch (binding) |
| `windows-implement` | 0.60.2 | 2026-11-30 | 175.0M | 1 | no | 13 | - | - | watch (binding, proc-macro) |
| `windows-interface` | 0.59.3 | 2026-11-30 | 173.1M | 1 | no | 16 | - | - | watch (binding, proc-macro) |
| `windows-numerics` | 0.3.1 | 2026-11-30 | 85.8M | 1 | no | 3 | - | - | watch (binding) |
| `windows-result` | 0.4.1 | 2026-11-30 | 207.5M | 1 | no | 27 | - | - | watch (binding) |
| `windows-strings` | 0.5.1 | 2026-11-30 | 194.8M | 1 | no | 73 | 2 extern | - | watch (binding) |
| `windows-sys` | 0.59.0 | 2026-11-30 | 619.6M | 1 | no | 3603 | - | - | watch (binding) |
| `windows-threading` | 0.2.1 | 2026-11-30 | 84.9M | 1 | no | 19 | - | - | watch (binding) |
| `winnow` | 0.7.15 | 2026-11-05 | 476.7M | 1 | no | 46 | - | - | watch |
| `zerocopy-derive` | 0.8.64 | 2026-11-25 | 290.4M | 1 | no | 808 | - | - | watch (proc-macro) |
| `zstd` | 0.14.4 | 2026-11-24 | 165.3M | 1 | no | 3 | - | 3 past | watch |
| `zstd-safe` | 8.3.0 | 2026-11-24 | 168.8M | 1 | no | 184 | - | 12 past | watch |
| `zstd-sys` | 2.1.3+zstd.1.5.7 | 2026-11-24 | 145.9M | 1 | no | 18 | links `zstd`, 101 C/asm files, 476 extern | 1 past | watch |
| `aes` | 0.9.4 | 2026-11-02 | 171.5M | 1+team | no; NCC Group 2020 | 60 | - | - | accept, audit pending |
| `arrayvec` | 0.7.8 | 2026-11-28 | 235.9M | 1+team | no | 56 | - | - | accept, audit pending |
| `async-compression` | 0.4.52 | 2026-11-24 | 97.1M | 4 | no | 3 | - | - | accept, audit pending |
| `base16ct` | 0.2.0 | 2026-01-03 | 129.5M | 2+team | no | 4 | - | - | accept, audit pending |
| `base64ct` | 1.8.3 | 2026-01-12 | 187.6M | 1+team | no | 4 | - | - | accept, audit pending |
| `bitvec` | 1.1.1 | 2026-06-18 | 85.6M | 1+team | no | 444 | - | 1 past | accept, audit pending |
| `block-buffer` | 0.12.1 | 2026-12-18 | 551.0M | 1+team | no | 21 | - | - | accept, audit pending |
| `bytemuck` | 1.25.2 | 2026-07-19 | 187.3M | 1+team | no | 335 | - | - | accept, audit pending |
| `caret` | 0.11.1 | 2026-12-01 | 430k | 4 | no | 0 | - | - | accept, audit pending |
| `cipher` | 0.5.2 | 2026-05-19 | 198.1M | 1+team | no | 0 | - | - | accept, audit pending |
| `cmov` | 0.5.4 | 2026-05-28 | 143.7M | 1+team | no | 25 | - | 1 past | accept, audit pending |
| `compression-codecs` | 0.4.48 | 2026-11-24 | 82.4M | 3 | no | 43 | - | - | accept, audit pending |
| `compression-core` | 0.4.34 | 2026-10-17 | 81.5M | 3 | no | 16 | - | - | accept, audit pending |
| `const-oid` | 0.10.3 | 2026-11-10 | 336.1M | 1+team | no | 1 | - | - | accept, audit pending |
| `const-oid` | 0.9.6 | 2026-11-10 | 336.1M | 1+team | no | 0 | - | - | accept, audit pending |
| `cpubits` | 0.1.1 | 2026-04-28 | 69.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `cpufeatures` | 0.2.17 | 2026-12-09 | 611.5M | 1+team | no | 9 | - | - | accept, audit pending |
| `crossbeam-queue` | 0.3.14 | 2026-09-05 | 146.6M | 2+team | no | 29 | - | 1 past | accept, audit pending |
| `crossbeam-utils` | 0.8.23 | 2026-09-05 | 355.2M | 3+team | no | 80 | - | 1 past | accept, audit pending |
| `crypto-common` | 0.1.7 | 2026-05-19 | 544.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `crypto-common` | 0.2.2 | 2026-05-19 | 544.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `ctr` | 0.10.1 | 2026-05-20 | 115.4M | 1+team | no | 0 | - | - | accept, audit pending |
| `ctutils` | 0.4.8 | 2026-12-06 | 148.0M | 1+team | no | 0 | - | 1 past | accept, audit pending |
| `curve25519-dalek` | 5.1.0 | 2026-11-29 | 142.0M | 1+team | no; Quarkslab 2019 | 35 | - | 2 past | accept, audit pending |
| `digest` | 0.10.7 | 2026-05-03 | 558.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `digest` | 0.11.3 | 2026-05-03 | 558.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `displaydoc` | 0.2.7 | 2026-07-28 | 350.8M | 2 | no | 0 | - | - | accept, audit pending (proc-macro) |
| `ed25519` | 3.0.0 | 2026-05-03 | 115.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `ed25519-dalek` | 3.0.0 | 2026-07-06 | 114.3M | 1+team | no; Quarkslab 2019 | 0 | - | 1 past | accept, audit pending |
| `either` | 1.19.0 | 2026-10-06 | 390.0M | 3 | no | 2 | - | - | accept, audit pending |
| `enumset` | 1.1.15 | 2026-10-23 | 19.4M | 2 | no | 17 | 1 extern | - | accept, audit pending |
| `enumset_derive` | 0.15.1 | 2026-10-23 | 19.2M | 2 | no | 9 | - | - | accept, audit pending (proc-macro) |
| `event-listener` | 5.4.2 | 2026-07-27 | 195.2M | 1+team | no | 28 | - | 1 past | accept, audit pending |
| `form_urlencoded` | 1.2.3 | 2026-11-20 | 341.7M | 1+team | no | 2 | - | - | accept, audit pending |
| `fs-mistrust` | 0.16.1 | 2026-12-01 | 494k | 4 | no | 0 | - | - | accept, audit pending |
| `fslock-guard` | 0.9.1 | 2026-12-01 | 340k | 4 | no | 5 | - | - | accept, audit pending |
| `generic-array` | 0.14.7 | 2026-08-13 | 363.7M | 2 | no | 78 | - | 1 past | accept, audit pending |
| `getrandom` | 0.3.4 | 2026-12-07 | 1054.1M | 1+team | no | 92 | 11 extern | - | accept, audit pending |
| `hashlink` | 0.12.2 | 2026-12-09 | 194.5M | 2 | no | 104 | - | - | accept, audit pending |
| `hkdf` | 0.13.0 | 2026-03-30 | 160.8M | 1+team | no | 0 | - | - | accept, audit pending |
| `hmac` | 0.13.0 | 2026-03-29 | 309.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `http` | 1.5.0 | 2026-12-01 | 420.0M | 2 | no | 64 | - | 2 past | accept, audit pending |
| `hybrid-array` | 0.4.15 | 2026-12-09 | 219.6M | 1+team | no | 37 | - | - | accept, audit pending |
| `icu_collections` | 2.4.0 | 2026-10-22 | 356.3M | 2+team | no | 15 | - | - | accept, audit pending |
| `icu_locale_core` | 2.4.0 | 2026-10-22 | 330.6M | 1+team | no | 6 | - | - | accept, audit pending |
| `icu_normalizer` | 2.4.0 | 2026-10-22 | 348.9M | 1+team | no | 35 | - | - | accept, audit pending |
| `icu_normalizer_data` | 2.4.0 | 2026-10-22 | 348.8M | 1+team | no | 0 | - | - | accept, audit pending |
| `icu_properties` | 2.4.0 | 2026-10-22 | 351.8M | 2+team | no | 0 | - | - | accept, audit pending |
| `icu_properties_data` | 2.4.0 | 2026-10-22 | 352.3M | 1+team | no | 0 | - | - | accept, audit pending |
| `icu_provider` | 2.4.0 | 2026-10-22 | 357.3M | 1+team | no | 19 | - | - | accept, audit pending |
| `idna_adapter` | 1.2.2 | 2026-04-27 | 327.5M | 3 | no | 0 | - | - | accept, audit pending |
| `inout` | 0.2.6 | 2026-11-07 | 189.6M | 1+team | no | 30 | - | - | accept, audit pending |
| `itertools` | 0.15.0 | 2026-12-13 | 575.1M | 3 | no | 10 | - | - | accept, audit pending |
| `keccak` | 0.2.2 | 2026-12-16 | 73.0M | 1+team | no | 10 | - | 1 past | accept, audit pending |
| `libredox` | 0.1.25 | 2026-11-25 | 90.4M | 2 | no | 58 | 2 extern | - | accept, audit pending (binding) |
| `litemap` | 0.8.3 | 2026-08-13 | 351.7M | 1+team | no | 0 | - | - | accept, audit pending |
| `lock_api` | 0.4.14 | 2026-10-21 | 358.3M | 2 | no | 299 | - | 1 past | accept, audit pending |
| `memmap2` | 0.9.12 | 2026-10-21 | 152.4M | 4 | no | 96 | 1 extern | 1 past | accept, audit pending |
| `miniz_oxide` | 0.9.1 | 2026-03-13 | 398.3M | 2 | no | 0 | - | - | accept, audit pending |
| `notify` | 8.2.2 | 2026-11-21 | 75.5M | 3+team | no | 40 | - | - | accept, audit pending |
| `notify-types` | 2.3.1 | 2026-11-15 | 65.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `oneshot-fused-workaround` | 0.8.1 | 2026-12-01 | 399k | 4 | no | 0 | - | - | accept, audit pending |
| `ordered-float` | 2.10.1 | 2026-10-25 | 171.4M | 2+team | no | 12 | - | 1 past | accept, audit pending |
| `parking_lot` | 0.12.5 | 2026-10-21 | 360.2M | 2 | no | 87 | - | - | accept, audit pending |
| `parking_lot_core` | 0.9.12 | 2026-10-21 | 366.1M | 2 | no | 140 | - | - | accept, audit pending |
| `phf` | 0.14.0 | 2026-06-21 | 311.6M | 3 | no | 0 | - | - | accept, audit pending |
| `phf_generator` | 0.14.0 | 2026-06-21 | 217.3M | 3 | no | 0 | - | - | accept, audit pending |
| `phf_macros` | 0.14.0 | 2026-06-21 | 160.6M | 3 | no | 0 | - | - | accept, audit pending (proc-macro) |
| `phf_shared` | 0.14.0 | 2026-06-21 | 321.7M | 3 | no | 1 | - | - | accept, audit pending |
| `pkcs1` | 0.7.5 | 2026-11-02 | 90.0M | 2+team | no | 0 | - | - | accept, audit pending |
| `pkcs8` | 0.10.2 | 2026-04-27 | 177.5M | 2+team | no | 0 | - | - | accept, audit pending |
| `polyval` | 0.7.3 | 2026-07-17 | 109.4M | 1+team | no; NCC Group 2020 | 24 | - | - | accept, audit pending |
| `potential_utf` | 0.1.6 | 2026-08-13 | 325.2M | 2+team | no | 11 | - | - | accept, audit pending |
| `rand` | 0.8.8 | 2026-12-09 | 811.7M | 1+team | no | 14 | - | 1 past | accept, audit pending |
| `rand_chacha` | 0.10.0 | 2026-02-02 | 499.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `rand_jitter` | 0.6.1 | 2026-05-16 | 8.0M | 1+team | no | 3 | - | - | accept, audit pending |
| `redox_syscall` | 0.5.18 | 2026-11-21 | 232.0M | 2 | no | 178 | - | - | accept, audit pending (binding) |
| `redox_users` | 0.5.3 | 2026-09-16 | 75.6M | 2 | no | 0 | - | - | accept, audit pending (binding) |
| `retry-error` | 0.14.1 | 2026-12-01 | 434k | 4 | no | 0 | - | - | accept, audit pending |
| `rusqlite` | 0.40.2 | 2026-12-10 | 87.2M | 2 | no | 377 | - | 2 past | accept, audit pending |
| `safelog` | 0.10.1 | 2026-12-01 | 463k | 4 | no | 0 | - | - | accept, audit pending |
| `saturating-time` | 0.6.0 | 2026-11-04 | 331k | 4 | no | 0 | - | - | accept, audit pending |
| `sec1` | 0.7.3 | 2026-03-31 | 120.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `serde_spanned` | 0.6.9 | 2026-11-06 | 323.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `serde_spanned` | 1.1.3 | 2026-11-06 | 323.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `sha1` | 0.11.0 | 2026-07-10 | 298.7M | 2+team | no | 7 | - | - | accept, audit pending |
| `sha2` | 0.11.1 | 2026-11-30 | 512.7M | 2+team | no | 39 | - | 1 past | accept, audit pending |
| `sha3` | 0.12.0 | 2026-05-15 | 76.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `shake` | 0.1.0 | 2026-05-15 | 13.2M | 1+team | no | 0 | - | - | accept, audit pending |
| `shellexpand` | 3.1.2 | 2026-02-23 | 21.0M | 2 | no | 0 | - | - | accept, audit pending |
| `signature` | 3.0.0 | 2026-05-02 | 208.4M | 2+team | no | 0 | - | - | accept, audit pending |
| `slotmap-careful` | 0.9.1 | 2026-12-01 | 395k | 4 | no | 0 | - | - | accept, audit pending |
| `spki` | 0.7.3 | 2026-10-05 | 197.1M | 1+team | no | 0 | - | - | accept, audit pending |
| `sponge-cursor` | 0.1.0 | 2026-05-08 | 19.8M | 1+team | no | 5 | - | - | accept, audit pending |
| `tinystr` | 0.8.5 | 2026-10-22 | 359.3M | 3+team | no | 22 | - | - | accept, audit pending |
| `tokio-util` | 0.7.20 | 2026-10-09 | 306.7M | 2+team | no | 29 | - | - | accept, audit pending |
| `toml` | 0.8.23 | 2026-11-25 | 398.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `toml` | 1.2.2+spec-1.1.0 | 2026-11-25 | 398.0M | 1+team | no | 0 | - | - | accept, audit pending |
| `toml_datetime` | 0.6.11 | 2026-11-06 | 440.8M | 1+team | no | 0 | - | - | accept, audit pending |
| `toml_edit` | 0.22.27 | 2026-12-17 | 362.5M | 2+team | no | 18 | - | - | accept, audit pending |
| `toml_writer` | 1.2.0+spec-1.1.0 | 2026-11-04 | 185.5M | 1+team | no | 0 | - | - | accept, audit pending |
| `tor-async-utils` | 0.48.0 | 2026-12-01 | 415k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-basic-utils` | 0.48.0 | 2026-12-01 | 424k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-bytes` | 0.48.0 | 2026-12-01 | 432k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-cell` | 0.48.0 | 2026-12-01 | 428k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-cert` | 0.48.0 | 2026-12-01 | 430k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-chanmgr` | 0.48.0 | 2026-12-01 | 414k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-checkable` | 0.48.0 | 2026-12-01 | 428k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-circmgr` | 0.48.0 | 2026-12-01 | 413k | 4 | no | 0 | - | 2 past | accept, audit pending |
| `tor-config` | 0.48.0 | 2026-12-01 | 428k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-config-path` | 0.48.0 | 2026-12-01 | 395k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-consdiff` | 0.48.0 | 2026-12-01 | 417k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-dirclient` | 0.48.0 | 2026-12-01 | 414k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-dircommon` | 0.48.0 | 2026-12-01 | 375k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-dirmgr` | 0.48.0 | 2026-12-01 | 397k | 4 | no | 3 | - | - | accept, audit pending |
| `tor-error` | 0.48.0 | 2026-12-01 | 430k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-general-addr` | 0.48.0 | 2026-12-01 | 400k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-guardmgr` | 0.48.0 | 2026-12-01 | 413k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-hsclient` | 0.48.0 | 2026-12-01 | 341k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-hscrypto` | 0.48.0 | 2026-12-01 | 412k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-key-forge` | 0.48.0 | 2026-12-01 | 394k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-keymgr` | 0.48.0 | 2026-12-01 | 409k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-linkspec` | 0.48.0 | 2026-12-01 | 428k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-llcrypto` | 0.48.0 | 2026-12-01 | 432k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-log-ratelim` | 0.48.0 | 2026-12-01 | 411k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-memquota` | 0.48.0 | 2026-12-01 | 398k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-memquota-cost` | 0.48.0 | 2026-12-01 | 325k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-netdir` | 0.48.0 | 2026-12-01 | 417k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-netdoc` | 0.48.0 | 2026-12-01 | 418k | 4 | no | 3 | - | - | accept, audit pending |
| `tor-persist` | 0.48.0 | 2026-12-01 | 417k | 4 | no | 7 | - | - | accept, audit pending |
| `tor-proto` | 0.48.0 | 2026-12-01 | 419k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-protover` | 0.48.0 | 2026-12-01 | 427k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-ptmgr` | 0.48.0 | 2026-12-01 | 117k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-relay-selection` | 0.48.0 | 2026-12-01 | 409k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-socksproto` | 0.48.0 | 2026-12-01 | 412k | 4 | no | 0 | - | - | accept, audit pending |
| `tor-units` | 0.48.0 | 2026-12-01 | 430k | 4 | no | 0 | - | - | accept, audit pending |
| `universal-hash` | 0.6.1 | 2026-02-27 | 130.6M | 2+team | no | 0 | - | - | accept, audit pending |
| `url` | 2.5.9 | 2026-11-20 | 344.3M | 3+team | no | 1 | - | 1 past | accept, audit pending |
| `wasix` | 0.13.2 | 2026-06-09 | 1.2M | 1+team | no | 258 | 2 extern | - | accept, audit pending |
| `weak-table` | 0.4.0 | 2026-08-04 | 3.0M | 2 | no | 1 | - | - | accept, audit pending |
| `web-time-compat` | 0.3.1 | 2026-11-04 | 339k | 4 | no | 0 | - | - | accept, audit pending |
| `writeable` | 0.6.4 | 2026-08-13 | 351.0M | 1+team | no | 3 | - | - | accept, audit pending |
| `x25519-dalek` | 3.0.0 | 2026-07-06 | 50.5M | 1+team | no; Quarkslab 2019 | 0 | - | - | accept, audit pending |
| `yoke` | 0.8.4 | 2026-10-22 | 356.8M | 1+team | no | 120 | - | - | accept, audit pending |
| `yoke-derive` | 0.8.4 | 2026-09-30 | 356.8M | 1+team | no | 11 | - | - | accept, audit pending (proc-macro) |
| `zerocopy` | 0.8.64 | 2026-11-25 | 416.8M | 2 | no | 550 | - | 1 past | accept, audit pending |
| `zerofrom` | 0.1.8 | 2026-05-12 | 338.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `zerofrom-derive` | 0.1.8 | 2026-09-15 | 344.4M | 1+team | no | 0 | - | - | accept, audit pending (proc-macro) |
| `zerotrie` | 0.2.5 | 2026-08-13 | 326.1M | 1+team | no | 7 | - | - | accept, audit pending |
| `zerovec` | 0.11.9 | 2026-10-22 | 357.6M | 1+team | no | 241 | - | 1 past | accept, audit pending |
| `zerovec-derive` | 0.11.7 | 2026-10-22 | 356.1M | 1+team | no | 10 | - | 1 past | accept, audit pending (proc-macro) |
| `block-buffer` | 0.10.4 | 2026-12-18 | 551.0M | 1+team | yes | 4 | - | - | accept |
| `byteorder` | 1.5.0 | 2026-12-01 | 266.4M | 1 | yes | 40 | - | - | accept |
| `cipher` | 0.4.4 | 2026-05-19 | 198.1M | 1+team | yes | 2 | - | - | accept |
| `der` | 0.7.10 | 2026-10-25 | 222.5M | 1+team | yes | 0 | - | - | accept |
| `httpdate` | 1.0.3 | 2026-12-14 | 246.7M | 1 | yes | 0 | - | - | accept |
| `inout` | 0.1.4 | 2026-11-07 | 189.6M | 1+team | yes | 22 | - | - | accept |
| `num-conv` | 0.2.2 | 2026-05-18 | 281.8M | 1 | yes | 0 | - | - | accept |
| `rand_chacha` | 0.3.1 | 2026-02-02 | 499.0M | 1+team | yes | 1 | - | - | accept |
| `rand_core` | 0.6.4 | 2026-09-02 | 816.9M | 1+team | yes | 2 | - | 2 past | accept |
| `semver` | 1.0.28 | 2026-04-04 | 369.0M | 1 | yes | 47 | - | - | accept |
| `sha2` | 0.10.9 | 2026-11-30 | 512.7M | 2+team | yes | 29 | - | 1 past | accept |
| `signature` | 2.2.0 | 2026-05-02 | 208.4M | 2+team | yes | 0 | - | - | accept |
| `sync_wrapper` | 1.0.2 | 2026-12-05 | 290.8M | 1+team | yes | 4 | - | - | accept |
| `thiserror` | 1.0.69 | 2026-09-23 | 679.5M | 1 | yes | 0 | - | - | accept |
| `thiserror-impl` | 1.0.69 | 2026-09-23 | 679.4M | 1 | yes | 0 | - | - | accept (proc-macro) |
| `time-core` | 0.1.9 | 2026-06-12 | 286.2M | 1 | yes | 0 | - | - | accept |
| `unicode-segmentation` | 1.13.3 | 2026-12-08 | 232.3M | 5 | yes | 0 | - | - | accept |
| `utf8_iter` | 1.1.0 | 2026-10-29 | 320.9M | 1 | yes | 16 | - | - | accept |
| `utf_types` | 1.0.0 | 2026-10-29 | 68.6M | 1 | yes | 31 | - | - | accept |
| `wasip2` | 1.0.4+wasi-0.2.12 | 2026-12-03 | 146.1M | 2 | yes | 742 | 200 extern | - | accept |
| `wit-bindgen` | 0.57.1 | 2026-12-11 | 180.7M | 1 | yes | 253 | 2 C/asm files, 15 extern | - | accept (binding) |
| `aho-corasick` | 1.1.5 | 2026-08-03 | 434.4M | 1 | no | 227 | - | - | not built |
| `android_system_properties` | 0.1.6 | 2026-12-02 | 133.4M | 1 | no | 16 | - | - | not built (binding) |
| `base64` | 0.23.1 | 2026-08-04 | 709.9M | 2 | yes | 20 | - | 1 past | not built |
| `bincode` | 2.0.1 | 2025-12-16 | 98.2M | 1 | no | 19 | 1 extern | 1 past | not built |
| `bs58` | 0.5.1 | 2024-03-19 | 105.1M | 1 | no | 1 | - | - | not built |
| `chrono` | 0.4.45 | 2026-12-10 | 301.5M | 1+team | no | 11 | - | 2 past | not built |
| `core-foundation-sys` | 0.8.7 | 2024-08-11 | 166.0M | 1+team | yes | 13 | 40 extern | - | not built (binding) |
| `crypto-bigint` | 0.5.5 | 2026-12-07 | 127.0M | 1+team | no | 4 | - | 1 past | not built |
| `der` | 0.8.3 | 2026-10-25 | 222.5M | 1+team | no | 4 | - | - | not built |
| `ecdsa` | 0.16.9 | 2026-12-09 | 115.9M | 1+team | no | 0 | - | - | not built |
| `elliptic-curve` | 0.13.8 | 2026-10-25 | 119.6M | 1+team | no | 0 | - | - | not built |
| `ff` | 0.13.1 | 2026-05-30 | 121.5M | 2 | no | 0 | - | - | not built |
| `group` | 0.13.0 | 2026-06-01 | 120.8M | 2 | no | 0 | - | - | not built |
| `hashbrown` | 0.12.3 | 2026-11-22 | 1144.9M | 1 | yes | 228 | - | 1 past | not built |
| `hmac` | 0.12.1 | 2026-03-29 | 309.6M | 1+team | yes | 0 | - | - | not built |
| `iana-time-zone` | 0.1.65 | 2026-01-28 | 264.9M | 2 | no | 212 | 2 extern | 1 past | not built |
| `iana-time-zone-haiku` | 0.1.2 | 2023-05-12 | 125.1M | 2 | yes | 1 | 1 C/asm files, 1 extern | - | not built |
| `indexmap` | 1.9.3 | 2026-12-12 | 607.1M | 2 | no | 9 | - | - | not built |
| `jiff` | 0.2.46 | 2026-12-09 | 183.3M | 1 | no | 79 | 2 extern | - | not built |
| `jiff` | 1.0.2 | 2026-12-09 | 183.3M | 1 | no | 79 | 2 extern | - | not built |
| `jiff-core` | 0.1.8 | 2026-12-09 | 136.7M | 1 | no | 2 | - | - | not built |
| `jiff-core` | 1.0.1 | 2026-12-09 | 136.7M | 1 | no | 2 | - | - | not built |
| `jiff-static` | 0.2.46 | 2026-12-09 | 115.5M | 1 | no | 1 | - | - | not built (proc-macro) |
| `jiff-static` | 1.0.2 | 2026-12-09 | 115.5M | 1 | no | 1 | - | - | not built (proc-macro) |
| `jiff-tzdb` | 0.1.10 | 2026-11-15 | 67.7M | 1 | no | 0 | - | - | not built |
| `jiff-tzdb` | 1.0.0 | 2026-11-15 | 67.7M | 1 | no | 0 | - | - | not built |
| `jiff-tzdb-platform` | 0.1.3 | 2026-11-15 | 58.1M | 1 | no | 0 | - | - | not built |
| `jiff-tzdb-platform` | 1.0.0 | 2026-11-15 | 58.1M | 1 | no | 0 | - | - | not built |
| `p256` | 0.13.2 | 2026-07-03 | 102.7M | 1+team | no | 0 | - | - | not built |
| `p384` | 0.13.1 | 2026-07-06 | 58.5M | 1+team | no | 0 | - | - | not built |
| `p521` | 0.13.3 | 2026-12-10 | 22.4M | 1+team | no | 0 | - | 1 past | not built |
| `pkcs8` | 0.11.0 | 2026-04-27 | 177.5M | 2+team | no | 0 | - | - | not built |
| `portable-atomic` | 1.15.0 | 2026-08-09 | 242.8M | 1 | no | 625 | 10 extern | - | not built |
| `portable-atomic-util` | 0.2.8 | 2026-09-04 | 98.0M | 1 | yes | 144 | - | - | not built |
| `primeorder` | 0.13.6 | 2026-07-03 | 98.8M | 1+team | no | 0 | - | - | not built |
| `ref-cast` | 1.0.27 | 2026-08-19 | 188.1M | 1 | no | 4 | - | - | not built |
| `ref-cast-impl` | 1.0.27 | 2026-08-19 | 188.1M | 1 | no | 3 | - | - | not built (proc-macro) |
| `rfc6979` | 0.4.0 | 2026-06-30 | 114.2M | 1+team | no | 0 | - | - | not built |
| `schemars` | 0.9.0 | 2026-10-12 | 318.5M | 1 | yes | 0 | - | - | not built |
| `schemars` | 1.2.3 | 2026-10-12 | 318.5M | 1 | no | 0 | - | - | not built |
| `spki` | 0.8.1 | 2026-10-05 | 197.1M | 1+team | no | 0 | - | - | not built |
| `tinyvec` | 1.13.3 | 2026-09-13 | 318.6M | 1+team | yes | 0 | - | - | not built |
| `unty` | 0.0.4 | 2025-12-17 | 21.6M | 1 | no | 5 | - | - | not built |
| `zlib-rs` | 0.6.8 | 2026-12-15 | 207.4M | 2 | no | 455 | 4 extern | 1 past | not built |

#### tor: `proptest`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `core_detect` | 1.0.0 | 2021-05-09 | 90.0M | 1 | yes | 7 | - | - | review |
| `quick-error` | 1.2.3 | 2021-05-07 | 168.4M | 1 | yes | 0 | - | - | review |
| `unarray` | 0.1.4 | 2022-11-30 | 100.6M | 1 | yes | 14 | - | - | review |
| `rusty-fork` | 0.3.1 | 2025-10-04 | 71.6M | 1 | no | 0 | - | - | watch |
| `wait-timeout` | 0.2.1 | 2025-02-03 | 94.0M | 1 | yes | 6 | 1 extern | - | watch |
| `bit-vec` | 0.10.2 | 2026-11-10 | 276.6M | 2+team | no | 6 | - | - | accept, audit pending |
| `bit-set` | 0.11.1 | 2026-07-10 | 233.8M | 2+team | yes | 2 | - | - | accept |
| `rand_xorshift` | 0.5.0 | 2026-02-02 | 116.7M | 1+team | yes | 0 | - | - | accept |
| `borsh` | 1.8.1 | 2026-12-07 | 99.5M | 1 | no | 6 | - | 1 past | not built |
| `borsh-derive` | 1.8.1 | 2026-12-07 | 74.0M | 1 | no | 0 | - | - | not built (proc-macro) |
| `cfg_aliases` | 0.2.2 | 2026-07-16 | 314.1M | 1+team | yes | 0 | - | - | not built |

#### tor: `vstd`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `verus_builtin` | 0.0.0-2026-11-22-0344 | 2026-12-13 | 3.7M | 2 | no | 54 | - | - | accept, audit pending |
| `verus_builtin_macros` | 0.0.0-2026-11-22-0344 | 2026-12-13 | 4.0M | 2 | no | 4 | - | - | accept, audit pending (proc-macro) |
| `verus_prettyplease` | 0.0.0-2026-11-01-0251 | 2026-12-06 | 4.0M | 2 | no | 0 | links `prettyplease-verus02` | - | accept, audit pending |
| `verus_state_machines_macros` | 0.0.0-2026-11-22-0344 | 2026-12-06 | 3.8M | 2 | no | 0 | - | - | accept, audit pending (proc-macro) |
| `verus_syn` | 0.0.0-2026-11-01-0251 | 2026-12-06 | 4.0M | 2 | no | 39 | 3 extern | - | accept, audit pending |
| `convert_case` | 0.4.0 | 2026-08-27 | 210.9M | 1 | yes | 0 | - | - | accept |

#### tor: `tracing-subscriber`

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `sharded-slab` | 0.1.7 | 2023-10-04 | 227.8M | 1 | yes | 61 | - | - | review |
| `tracing-log` | 0.2.0 | 2023-10-25 | 210.0M | 1+team | yes | 1 | - | - | review |
| `nu-ansi-term` | 0.50.3 | 2025-10-10 | 221.9M | 2+team | yes | 1 | - | - | watch |
| `thread_local` | 1.1.10 | 2026-07-10 | 257.5M | 1 | no | 27 | - | 1 past | watch |

#### tor: Shared by two or more parents

| Crate | Locked | Newest release | 90-day downloads | Owners | Audited | Unsafe | FFI or C | RustSec | Class |
|---|---|---|---:|---|---|---:|---|---|---|
| `pin-project-lite` | 0.2.18 | 2026-12-02 | 422.4M | 1 | no | 9 | - | yanked | act |
| `serde_core` | 1.0.229 | 2026-12-08 | 505.2M | 1+team | no | 2 | - | yanked | act |
| `serde_derive` | 1.0.229 | 2026-12-08 | 533.4M | 1+team | no | 0 | - | yanked | act (proc-macro) |
| `dunce` | 1.0.5 | 2024-08-04 | 183.0M | 1 | yes | 0 | - | - | review |
| `fnv` | 1.0.7 | 2020-05-14 | 296.6M | 1+team | yes | 0 | - | - | review |
| `fs_extra` | 1.3.0 | 2023-02-03 | 153.5M | 1 | no | 0 | - | - | review |
| `num-traits` | 0.2.19 | 2024-05-03 | 403.5M | 1 | yes | 1 | - | - | review |
| `subtle` | 2.6.1 | 2024-06-24 | 316.0M | 1+team | yes; Quarkslab 2019 | 2 | - | - | review |
| `untrusted` | 0.9.0 | 2021-07-13 | 356.6M | 1 | yes | 0 | - | 1 past | review |
| `bitflags` | 2.13.2 | 2026-09-10 | 737.8M | 1 | no | 2 | - | - | watch |
| `cc` | 1.11.3 | 2026-12-18 | 498.7M | 1 | no | 35 | 2 C/asm files, 1 extern | - | watch |
| `cfg-if` | 1.0.5 | 2026-09-16 | 579.6M | 1 | no | 0 | - | - | watch |
| `cmake` | 0.1.58 | 2026-03-26 | 169.3M | 1 | no | 1 | 1 extern | - | watch |
| `equivalent` | 1.0.3 | 2026-10-13 | 431.0M | 1 | no | 0 | - | - | watch |
| `find-msvc-tools` | 0.1.15 | 2026-12-11 | 426.2M | 1 | no | 55 | 2 extern | - | watch |
| `foldhash` | 0.2.0 | 2025-08-23 | 459.0M | 1 | yes | 10 | - | - | watch |
| `futures-task` | 0.3.34 | 2026-08-11 | 393.1M | 1 | no | 64 | - | 2 past | watch |
| `futures-util` | 0.3.34 | 2026-08-11 | 395.0M | 1 | no | 136 | - | 2 past | watch |
| `hashbrown` | 0.17.2 | 2026-11-22 | 1144.9M | 1 | no | 469 | - | 1 past | watch |
| `itoa` | 1.0.19 | 2026-11-09 | 548.9M | 1 | no | 16 | - | - | watch |
| `jobserver` | 0.1.35 | 2026-12-16 | 257.7M | 1 | no | 34 | 1 extern | - | watch |
| `lazy_static` | 1.5.1 | 2026-10-01 | 339.4M | 1 | no | 2 | - | - | watch |
| `libc` | 0.2.191 | 2026-10-16 | 610.5M | 1 | no | 795 | 199 extern | - | watch (binding) |
| `libm` | 0.2.16 | 2026-01-24 | 227.7M | 1 | no | 56 | - | - | watch |
| `linux-raw-sys` | 0.12.1 | 2025-12-23 | 439.2M | 1 | no | 6930 | 2 extern | - | watch (binding) |
| `log` | 0.4.35 | 2026-10-30 | 499.5M | 1 | no | 6 | - | - | watch |
| `memchr` | 2.8.3 | 2026-12-06 | 581.7M | 1 | no | 333 | - | - | watch |
| `proc-macro-crate` | 3.5.0 | 2026-03-04 | 224.8M | 1 | no | 0 | - | - | watch |
| `proc-macro2` | 1.0.107 | 2026-07-19 | 603.2M | 1 | no | 6 | - | - | watch |
| `r-efi` | 6.0.0 | 2026-11-13 | 296.3M | 1 | no | 328 | - | - | watch (binding) |
| `regex-syntax` | 0.8.12 | 2026-11-18 | 469.0M | 1 | no | 0 | - | - | watch |
| `rustix` | 1.1.6 | 2026-10-27 | 468.7M | 1 | no | 1611 | 13 extern | 1 past | watch (binding) |
| `rustversion` | 1.0.23 | 2026-07-07 | 365.4M | 1 | no | 0 | - | - | watch (proc-macro) |
| `socket2` | 0.6.5 | 2026-12-11 | 467.6M | 1 | no | 235 | - | 1 past | watch (binding) |
| `syn` | 2.0.119 | 2026-11-09 | 1156.9M | 1 | no | 39 | 3 extern | - | watch |
| `syn` | 3.0.10 | 2026-11-09 | 1156.9M | 1 | no | 44 | 5 extern | - | watch |
| `tempfile` | 3.27.0 | 2026-03-11 | 323.2M | 1 | no | 3 | - | - | watch |
| `unicode-ident` | 1.0.27 | 2026-10-12 | 595.7M | 1 | no | 2 | - | - | watch |
| `wasi` | 0.11.1+wasi-snapshot-preview1 | 2025-09-15 | 231.7M | 2 | no | 62 | 1 extern | - | watch (binding) |
| `windows-sys` | 0.61.2 | 2026-11-30 | 619.6M | 1 | no | 12530 | - | - | watch (binding) |
| `windows-targets` | 0.52.6 | 2025-10-06 | 334.4M | 1 | no | 0 | 1 extern | - | watch (binding) |
| `windows_aarch64_gnullvm` | 0.52.6 | 2025-10-06 | 315.8M | 1 | no | 0 | - | - | watch (binding) |
| `windows_aarch64_msvc` | 0.52.6 | 2025-10-06 | 322.7M | 1 | no | 0 | - | - | watch (binding) |
| `windows_i686_gnu` | 0.52.6 | 2025-10-06 | 320.4M | 1 | no | 0 | - | - | watch (binding) |
| `windows_i686_gnullvm` | 0.52.6 | 2025-10-06 | 223.7M | 1 | no | 0 | - | - | watch (binding) |
| `windows_i686_msvc` | 0.52.6 | 2025-10-06 | 320.6M | 1 | no | 0 | - | - | watch (binding) |
| `windows_x86_64_gnu` | 0.52.6 | 2025-10-06 | 325.1M | 1 | no | 0 | - | - | watch (binding) |
| `windows_x86_64_gnullvm` | 0.52.6 | 2025-10-06 | 315.8M | 1 | no | 0 | - | - | watch (binding) |
| `windows_x86_64_msvc` | 0.52.6 | 2025-10-06 | 338.8M | 1 | no | 0 | - | - | watch (binding) |
| `winnow` | 1.0.5 | 2026-11-05 | 476.7M | 1 | no | 44 | - | - | watch |
| `zmij` | 1.0.23 | 2026-07-13 | 460.0M | 1 | no | 70 | - | - | watch |
| `autocfg` | 1.5.1 | 2026-12-14 | 470.6M | 2 | no | 0 | - | - | accept, audit pending |
| `aws-lc-rs` | 1.19.0 | 2026-12-12 | 157.5M | 3+team | no | 381 | links `aws_lc_rs_1_19_0_sys` | - | accept, audit pending |
| `aws-lc-sys` | 0.47.0 | 2026-12-12 | 159.2M | 3+team | no | 11285 | links `aws_lc_0_47_0`, 1818 C/asm files, 36053 extern | 5 past | accept, audit pending |
| `bytes` | 1.12.2 | 2026-11-17 | 421.7M | 2+team | no | 153 | - | 1 past | accept, audit pending |
| `fastrand` | 2.5.0 | 2026-07-19 | 378.6M | 1+team | no | 0 | - | - | accept, audit pending |
| `getrandom` | 0.2.17 | 2026-12-07 | 1054.1M | 1+team | no | 56 | 9 extern | - | accept, audit pending |
| `getrandom` | 0.4.3 | 2026-12-07 | 1054.1M | 1+team | partial | 109 | 12 extern | - | accept, audit pending |
| `indexmap` | 2.14.2 | 2026-12-12 | 607.1M | 2 | no | 12 | - | - | accept, audit pending |
| `js-sys` | 0.3.107 | 2026-10-30 | 210.7M | 3+team | no | 28 | 157 extern | - | accept, audit pending (binding) |
| `mio` | 1.2.5 | 2026-12-11 | 403.4M | 1+team | no | 158 | - | 2 past | accept, audit pending (binding) |
| `once_cell` | 1.21.4 | 2026-03-12 | 491.2M | 2 | no | 50 | - | 1 past | accept, audit pending |
| `rand` | 0.10.4 | 2026-12-09 | 811.7M | 1+team | no | 18 | - | 1 past | accept, audit pending |
| `rustls-pki-types` | 1.16.0 | 2026-11-10 | 307.1M | 1+team | no | 2 | - | - | accept, audit pending |
| `rustls-webpki` | 0.103.17 | 2026-11-29 | 348.4M | 2+team | no | 0 | - | 6 past | accept, audit pending |
| `signal-hook-registry` | 1.4.8 | 2026-12-05 | 299.0M | 1+team | no | 36 | - | - | accept, audit pending |
| `slab` | 0.4.12 | 2026-01-31 | 379.7M | 1+team | no | 9 | - | 1 past | accept, audit pending |
| `smallvec` | 1.16.6 | 2026-12-11 | 488.6M | 3+team | no | 82 | - | 5 past | accept, audit pending |
| `spin` | 0.9.9 | 2026-08-17 | 261.6M | 2 | no | 122 | - | 2 past | accept, audit pending |
| `tokio-macros` | 2.7.2 | 2026-07-29 | 325.6M | 1+team | no | 0 | - | - | accept, audit pending (proc-macro) |
| `toml_datetime` | 1.1.3+spec-1.1.0 | 2026-11-06 | 440.8M | 1+team | no | 0 | - | - | accept, audit pending |
| `toml_edit` | 0.25.20+spec-1.1.0 | 2026-12-17 | 362.5M | 2+team | no | 0 | - | - | accept, audit pending |
| `toml_parser` | 1.1.6+spec-1.1.0 | 2026-11-25 | 260.8M | 1+team | no | 51 | - | - | accept, audit pending |
| `tracing-attributes` | 0.1.31 | 2026-12-11 | 309.5M | 1+team | no | 0 | - | - | accept, audit pending (proc-macro) |
| `wasm-bindgen` | 0.2.130 | 2026-10-30 | 226.9M | 3+team | no | 137 | 21 extern | - | accept, audit pending (binding) |
| `wasm-bindgen-macro` | 0.2.130 | 2026-10-30 | 226.4M | 3+team | no | 0 | - | - | accept, audit pending (binding, proc-macro) |
| `wasm-bindgen-macro-support` | 0.2.130 | 2026-10-30 | 226.8M | 3+team | no | 51 | 9 extern | - | accept, audit pending (binding) |
| `wasm-bindgen-shared` | 0.2.130 | 2026-10-30 | 226.5M | 3+team | no | 0 | links `wasm_bindgen` | - | accept, audit pending (binding) |
| `zeroize_derive` | 1.5.0 | 2026-06-12 | 156.8M | 1+team | no | 0 | - | 1 past | accept, audit pending (proc-macro) |
| `bumpalo` | 3.20.4 | 2026-11-13 | 263.0M | 2 | yes | 205 | - | 2 past | accept |
| `chacha20` | 0.10.2 | 2026-08-27 | 294.6M | 1+team | yes; NCC Group 2020 | 66 | - | 1 past | accept |
| `cpufeatures` | 0.3.1 | 2026-12-09 | 611.5M | 1+team | yes | 11 | - | - | accept |
| `errno` | 0.3.15 | 2026-11-12 | 389.9M | 2 | yes | 12 | 2 extern | - | accept (binding) |
| `futures-channel` | 0.3.34 | 2026-08-11 | 355.6M | 1 | yes | 22 | - | - | accept |
| `futures-core` | 0.3.34 | 2026-08-11 | 398.6M | 1 | yes | 5 | - | - | accept |
| `futures-executor` | 0.3.34 | 2026-08-11 | 279.4M | 1 | yes | 9 | - | - | accept |
| `futures-io` | 0.3.34 | 2026-08-11 | 329.4M | 1 | yes | 0 | - | - | accept |
| `futures-macro` | 0.3.34 | 2026-08-11 | 310.7M | 1 | yes | 2 | - | - | accept (proc-macro) |
| `futures-sink` | 0.3.34 | 2026-08-11 | 352.7M | 1 | yes | 2 | - | - | accept |
| `pkg-config` | 0.3.34 | 2026-08-14 | 339.6M | 1 | yes | 0 | - | - | accept |
| `quote` | 1.0.47 | 2026-07-19 | 610.8M | 1 | yes | 0 | - | - | accept |
| `rand_core` | 0.10.1 | 2026-09-02 | 816.9M | 1+team | yes | 0 | - | 2 past | accept |
| `shlex` | 2.0.1 | 2026-05-17 | 476.6M | 2 | yes | 6 | - | 1 past | accept |
| `synstructure` | 0.13.2 | 2026-07-30 | 398.2M | 1 | yes | 5 | - | - | accept |
| `tracing-core` | 0.1.36 | 2026-12-11 | 355.8M | 1+team | yes | 28 | - | - | accept |
| `windows-link` | 0.2.1 | 2026-11-30 | 257.0M | 1 | yes | 0 | - | - | accept (binding) |
| `ring` | 0.17.14 | 2025-03-11 | 300.6M | 1 | no; Cure53 2020 | 230 | links `ring_core_0_17_14_`, 135 C/asm files, 5 extern | 2 past | not built |
| `valuable` | 0.1.1 | 2025-01-17 | 110.2M | 2+team | yes | 0 | - | - | not built |
| `windows-sys` | 0.52.0 | 2026-11-30 | 619.6M | 1 | no | 3411 | - | - | not built (binding) |

## Sources

All read 2026-12-18.

1. crates.io API, `https://crates.io/api/v1/crates?ids[]=…`,
   `/api/v1/crates/<name>/owners` and
   `/api/v1/crates/<name>/reverse_dependencies?per_page=1`, for each
   locked name.
2. crates.io sparse index, `https://index.crates.io/<prefix>/<name>`,
   for every version's `pubtime` and `yanked`.
3. RustSec advisory database, `https://github.com/rustsec/advisory-db`,
   commit `d1dd20eee77ca1ca60ed63d7bc9c0d1db691e284`.
4. cargo-deny advisories configuration,
   <https://embarkstudios.github.io/cargo-deny/checks/advisories/cfg.html>
   (`unmaintained` and `unsound` default to `workspace`).
5. cargo-vet registry,
   <https://raw.githubusercontent.com/mozilla/cargo-vet/main/registry.toml>,
   and the nine `audits.toml` files it names.
6. Least Authority, vodozemac security audit report, final 2022-03-30,
   <https://leastauthority.com/static/publications/LeastAuthority-Matrix_vodozemac_Final_Audit_Report.pdf>;
   matrix.org announcement, 2022-05-16 (link in the summary).
7. Cure53, "Security Review & Audit Report rustls 05.-06.2020",
   <https://cure53.de/pentest-report_rustls.pdf>.
8. NCC Group, RustCrypto AES-GCM and ChaCha20+Poly1305 implementation
   review, 2020-02-26,
   <https://www.nccgroup.com/research/public-report-rustcrypto-aesgcm-and-chacha20pluspoly1305-implementation-review/>.
9. Quarkslab, security evaluation of dalek-cryptography libraries,
   version 1.2, 2019-08-06,
   <https://blog.quarkslab.com/resources/2019-08-26-audit-dalek-libraries/19-06-594-REP.pdf>.
10. Cure53, "Pentest-Report Tor Android VPN & Arti Interface 06.2025",
    <https://www.torproject.org/static/findoc/code_audits/Cure53_audit_jul_2025.pdf>.
11. Local: `Cargo.lock`, `tor/Cargo.lock`, `deny.toml`, the workspace
    manifests, and the locked sources in the cargo registry, at
    `5f6740972`.
