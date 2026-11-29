# Testing

The test boundary is fixed by the architecture (**decided**): GPUI's
deterministic test dispatcher does not run tokio tasks, so views talk to
accounts only through the `AccountHandle` trait and view tests use a
fake, while `kyubi-matrix` is tested under `#[tokio::test]` against a
mock homeserver
([architecture.md](../../../../docs/architecture.md#runtimes-and-threads)).
Tool choices are **proposed**. Versions are from the crates.io API on
2026-11-28; code sketches are unchecked. The research record is
[rust-tooling-testing.md](../../../../docs/research/rust-tooling-testing.md)
(section 2).

## Contents

- [Where tests live](#where-tests-live)
- [Running tests](#running-tests)
- [Unit and table tests](#unit-and-table-tests)
- [Fixtures with rstest](#fixtures-with-rstest)
- [Property tests with proptest](#property-tests-with-proptest)
- [Snapshot tests with insta](#snapshot-tests-with-insta)
- [Fakes over mocks](#fakes-over-mocks)
- [Mock homeserver tests](#mock-homeserver-tests)
- [Fuzzing](#fuzzing)
- [Miri, sanitizers, coverage, benchmarks](#miri-sanitizers-coverage-benchmarks)
- [Privacy tests](#privacy-tests)
- [Fixtures and identifiers](#fixtures-and-identifiers)
- [Keeping tests honest](#keeping-tests-honest)

## Where tests live

| Code | Tests live in | Harness |
|---|---|---|
| `kyubi-core` (verified) | The consuming shell crate, never `kyubi-core` itself, so `vstd` stays its only dependency, dev-dependencies included ([verification.md](../../../../docs/verification.md#property-tests-in-the-shell)) | `#[test]`, proptest |
| `kyubi-socks` (verified) | `kyubi-tor` | `#[test]`, proptest, a fuzz target on `feed` |
| `kyubi-settings` | In-crate units; `tests/it/` for file round trips | `#[test]`, proptest, insta, fuzz |
| `kyubi-net`, `kyubi-matrix` | In-crate; `tests/it/` for mock-homeserver flows | `#[tokio::test]` |
| `kyubi-ui`, feature-module views | In-crate | `#[gpui::test]` with a fake `AccountHandle` (the gpui skill) |

- Unit tests go in `#[cfg(test)] mod tests { use super::*; ... }` at the
  bottom of the file. They may test that module's private functions.
- Integration tests are **one binary per crate**: `tests/it/main.rs`
  with submodules. Each file directly under `tests/` links its own
  executable, which is slow on MSVC.
- `#[cfg(test)]` items are invisible to other crates. Share helpers
  through a `publish = false` test-support crate used only as a
  dev-dependency, or behind a `testing` feature gating
  `#[cfg(any(test, feature = "testing"))] pub mod test_utils;`, which is
  matrix-sdk's own pattern.

## Running tests

For each workspace (root and `tor/`):

```sh
cargo nextest run --workspace --locked          # cargo-nextest 0.9.152
cargo test --doc --workspace --locked           # nextest does not run doctests
```

- nextest's docs: "run doctests in a separate step with
  `cargo test --doc`". Without the second command, doc examples rot.
- `cargo test` stays sufficient, and nothing may depend on nextest's
  behaviour (docs/dependencies.md). nextest runs each test in its own
  process, so process-global state (a tracing subscriber, a `LazyLock`
  cache) is fresh per test under nextest and shared under `cargo test`.
  A test that passes under one and fails under the other depends on that
  state: fix the test.
- `.config/nextest.toml`:

```toml
nextest-version = { required = "0.9.152" }

[profile.default]
slow-timeout = { period = "60s", terminate-after = 3 }

[profile.ci]
fail-fast = false

[profile.ci.junit]
path = "junit.xml"
```

No `retries`: a flaky test is a bug, not something to retry into green.
Profile names may not start with `default-`.

## Unit and table tests

- Name each test for the behaviour:
  `close_last_panel_in_split_promotes_sibling`.
- A bug fix starts with a failing regression test. Watch it fail first.
- To show a test catches its regression, remove the fix with a scripted
  edit and restore it the same way. Never `git checkout -- <file>`: it
  discards other agents' uncommitted work in that file (AGENTS.md).
- `assert_matches!` from std (1.96), after `use std::assert_matches;`.
  Not the `assert_matches` crate.
- `unwrap`, `expect`, `panic!` and `println!` are allowed in tests
  (`clippy.toml`); `dbg!` is not.

## Fixtures with rstest

rstest 0.29.0 (MSRV 1.85; frequent breaking 0.x releases, so pin the
minor) for fixtures and parameter tables:

```rust
// Unchecked sketch.
#[rstest]
#[case::empty("", Err(ScopeParseError::Empty))]
#[case::room("room", Ok(Scope::Room))]
fn parses_scope_names(#[case] input: &str, #[case] expected: Result<Scope, ScopeParseError>) {
    assert_eq!(input.parse::<Scope>(), expected);
}
```

A `const` slice of `(name, input, expected)` and one loop that reports
the failing row by name is fine too, and needs no dependency.

## Property tests with proptest

proptest 1.12.0 (proptest-derive 0.9.0, proptest-state-machine 0.9.0).
Use it where the input space is too wide for examples: parsers, round
trips, the layout tree's edit sequences, the settings resolver against a
naive reference, the lossless edit of each config format, differential
parser tests against ruma, `VectorDiff` application.

```rust
// Unchecked sketch, in kyubi-ui.
proptest! {
    #[test]
    fn edits_conserve_panels(ops in vec(layout_op(), 0..64)) {
        let mut tree = Layout::single(PanelId::first());
        let mut expected = BTreeSet::from([PanelId::first()]);
        for op in ops {
            if tree.apply(op.clone()).is_ok() {
                apply_to_reference(&mut expected, &op);
            }
        }
        prop_assert_eq!(tree.panel_set(), expected);
    }
}
```

- Assert properties: `parse(format(x)) == x`, "the panel set is
  conserved", "no input panics".
- A property test of a verified function checks the *spec*: write the
  reference model from the design document's prose, not from the Verus
  spec, and name the property IDs it exercises (verification.md).
- Commit the `proptest-regressions/` files, and add each found case as a
  fixed `#[test]` as well, because a seed file depends on the strategy
  staying the same.
- `quickcheck` 1.1.0 and `bolero` 0.13.7 exist; bolero only if fuzz and
  property targets should share one harness.

## Snapshot tests with insta

insta 1.49.0 with cargo-insta 1.49.0, for output too large to write by
hand: generated JSON Schemas per scope, the keymap schema, rendered
diagnostics, the sanitizer's output on `formatted_body` samples.

- Features are opt-in: `json`, `yaml`, `redactions`. Use redactions for
  values that change per run (`acct-id`s, keyed-hash tags, ports,
  timestamps), not string post-processing.
- Snapshots live under `snapshots/` beside the test, are committed, and
  are LF ([windows.md](windows.md)).
- CI: `cargo insta test --check --unreferenced=reject`
  (`--test-runner nextest` is supported). `INSTA_UPDATE` defaults to
  `no` on CI.
- **Never run `cargo insta accept`, or set `INSTA_UPDATE=always`, to
  make a test pass.** Review with `cargo insta review` or
  `cargo insta pending-snapshots`, and justify each changed snapshot in
  the commit body. A snapshot diff is the test result.

## Fakes over mocks

- Put a boundary behind a trait kyubi owns and write a hand-written
  fake. `FakeAccount: AccountHandle` is the model: scripted room-list
  and timeline batches, send results and status values, and a record of
  every command the view sent. Assert on the recorded commands (with two
  fake accounts, only the focused panel's account gets typing and
  receipts, D11).
- mockall 0.15.0 only for a wide trait where the call expectations are
  themselves the assertion.
- Build library objects through the library's own builders or parsers
  (`EventFactory`, `SyncResponseBuilder`, `serde_json` into ruma types),
  never by filling structs by hand. A hand-built object encodes the
  assumption under test and passes where the real parser disagrees.

## Mock homeserver tests

Use matrix-sdk's own mock server. Checked at the `matrix-sdk-0.20.0`
tag: `matrix_sdk::test_utils` is compiled under
`cfg(any(test, feature = "testing"))`, and
`test_utils::mocks::MatrixMockServer` wraps a wiremock `MockServer` with
more than 100 `mock_*` endpoint builders. The `testing` feature turns on
`wiremock` 0.6.5 and `matrix-sdk-test`. **Neither is on docs.rs**, which
builds without `testing`: read the source at the tag.

```toml
# kyubi-matrix/Cargo.toml
[dev-dependencies]
matrix-sdk = { workspace = true, features = ["testing"] }
matrix-sdk-test = { workspace = true }   # =0.20.0, the same release as matrix-sdk; MSRV 1.96
tokio = { workspace = true, features = ["macros", "rt-multi-thread", "test-util"] }
```

```rust
// Unchecked sketch.
#[tokio::test]
async fn discovers_simplified_sliding_sync() {
    let server = MatrixMockServer::new().await;
    server.mock_versions().with_simplified_sliding_sync().ok().mount().await;
    let client = build_client_for_test(&server.uri()).await; // kyubi's own constructor
    // ... assert the account reaches "synced", not "unsupported" (D13)
}
```

- Keep `testing` in `[dev-dependencies]`. In `[dependencies]` it
  compiles wiremock and the helpers into the shipped binary.
- `server.client_builder()` builds with `Client::builder()` and no
  `.http_client(..)`, so a test through it exercises matrix-sdk, not
  kyubi's network path. Tests of `kyubi_matrix::account::build_client`
  build through kyubi's constructor pointed at `server.uri()`, with a
  `direct` client from `kyubi-net`.
- `matrix-sdk-test` provides `async_test`, `event_factory`,
  `SyncResponseBuilder`, `JoinedRoomBuilder`, `InvitedRoomBuilder`,
  `LeftRoomBuilder`, `test_json` and `ruma_response_from_json`.
- The mock server binds plain-HTTP loopback; it cannot stand in for the
  SOCKS bridge. Tor paths are tested against `kyubi-tor`'s fixtures.
- Each capability tier gets its own server: one advertising the spec
  version, one only the stable flag, one only the unstable flag, one
  nothing
  ([features-and-mscs.md](../../../../docs/features-and-mscs.md)).
- wiremock has had no release since 2025-08 but has no advisory, and
  matrix-sdk depends on it. Take its version from matrix-sdk.

## Fuzzing

cargo-fuzz 0.13.2 with libfuzzer-sys 0.4.13. Targets: `kyubi-socks`'s
`feed`, the settings readers on arbitrary bytes, the `formatted_body`
sanitizer, the keymap parser.

- cargo-fuzz needs **nightly**. Use a pinned, dated nightly in CI
  (`cargo +nightly-YYYY-MM-DD fuzz run <target>`); `+toolchain` beats
  `rust-toolchain.toml`. Installing it waits on the user (Q3).
- cargo-fuzz's README says it works "only on Unix-like operating systems
  (not Windows)", while the Rust Fuzz Book has a Windows chapter using
  MSVC's AddressSanitizer. The sources conflict, so fuzz on Linux CI.
- `fuzz/` is its own workspace. Give it the same lints, keep it out of
  the main members, and allow libfuzzer-sys's `NCSA` licence for that
  crate alone in `deny.toml`.
- Seed corpora from recorded fixtures (the SOCKS handshakes). Every
  crash becomes a fixed regression test in the ordinary suite.
- afl.rs 0.19.0 runs on Linux and macOS only.

## Miri, sanitizers, coverage, benchmarks

Versions and dates here are from the crates.io API; the platform and
support claims (Miri on Windows, `-Zmiri-many-seeds`, the sanitizer
list, cargo-llvm-cov's targets and nightly-only modes, the gungraun
rename) are *inferred*, not read in each tool's README. Check them there
before relying on one.

- **Miri** is nightly-only (`rustup +nightly component add miri`), has
  no networking or FFI, and supports Windows "less well": on a Windows
  host use `--target x86_64-unknown-linux-gnu`. Run it in Linux CI only
  for crates that contain `unsafe`; `cargo miri nextest run` works, and
  `-Zmiri-many-seeds` explores more executions.
- **Sanitizers** are still `-Zsanitizer` on nightly with `-Zbuild-std`;
  the unstable book does not list windows-msvc for AddressSanitizer. Low
  priority.
- **Coverage:** cargo-llvm-cov 0.9.2 needs the `llvm-tools-preview`
  component and works on `x86_64-pc-windows-msvc` (not by default on
  `aarch64-pc-windows-msvc`). `cargo llvm-cov nextest` works; branch and
  doctest coverage need nightly. Optional.
- **Benchmarks:** criterion 0.8.2 (now the `criterion-rs` organisation;
  `std::hint::black_box`, not `criterion::black_box`). gungraun 0.20.1
  (renamed from iai-callgrind) counts instructions under Valgrind, Linux
  only. divan 0.1.21 has had no release since 2025-04.
- **Mutation testing:** cargo-mutants 27.1.0, optional, for the parser
  tests.

## Privacy tests

These guard the identifier rule in AGENTS.md and D23, and are part of
the suite:

- **Sentinel body.** Send a message whose body is a unique sentinel
  through every timeline path at `trace` level, capture all log output,
  and assert the sentinel appears nowhere
  ([privacy-and-security.md](../../../../docs/privacy-and-security.md#logs-and-the-verified-redactor)).
- **Redactor corpus.** Realistic log lines with seeded identifiers and
  tokens; nothing seeded survives.
- **Network canary.** Clippy rejects a deliberate
  `reqwest::Client::new()` outside `kyubi-net`
  ([lints.md](lints.md#clippytoml)).
- **No proxy leak.** A `direct` client built while `HTTP_PROXY` points
  at a listener the test controls never contacts it. Set the variable
  for a child process through `Command::env`, never `std::env::set_var`.
- **Nothing names kyubi** (D23). A test compares `kyubi-net`'s
  `SDK_DEFAULT_USER_AGENT` (`matrix-rust-sdk`) with the literal in the
  pinned matrix-sdk source (`http_client/native.rs` L242 at 0.20.0), so
  it fails when an SDK bump changes the default. Golden values for the
  request headers and the ClientHello catch any other drift from
  matrix-sdk's defaults
  ([privacy-and-security.md](../../../../docs/privacy-and-security.md#the-one-http-client-constructor)).
  A mock-homeserver test asserts that no request header or body contains
  `kyubi` and that a default password login sends no
  `initial_device_display_name`
  ([the matrix-sdk skill's transport tests](../../matrix-sdk/references/transport-and-tor.md#testing-transport)).

## Fixtures and identifiers

- Identifiers are synthetic, on reserved domains: `@alice:example.org`,
  `!room:example.org`. Nothing from a real account, ever: not in a
  fixture, a snapshot, a test name or a recorded exchange (AGENTS.md).
- Recorded traffic is recorded against a local listener with generated
  credentials.

## Keeping tests honest

- **Never weaken a test to make it pass.** Changing an assertion or an
  expected value, deleting a test, or adding `#[ignore]` in the same
  change as the implementation is a separate finding that needs a stated
  reason in the commit body ([code-review.md](code-review.md)).
- A test that walks files or a registry asserts it found something. A
  walk that matches nothing passes while covering nothing.
- A test that enumerates a set (every setting, action or feature module)
  reads it from the registry, so new entries are covered.
- Mutation-check wiring: point a call site at a constant and watch a
  test fail.
- Every test gets its own temporary directory, and every account its own
  store directory. Parallel-only flakes usually mean shared disk state.
- **Deterministic order.** std's `RandomState` gives `HashMap` and
  `HashSet` a different iteration order per process. Anything
  serialized, snapshotted, displayed in order or written to disk
  iterates a `BTreeMap`, `IndexMap` or sorted `Vec`, never a `HashMap`
  or `HashSet`. `kyubi-settings` and `kyubi-feature-api`, which generate
  schemas and registries, enable `#![warn(clippy::iter_over_hash_type)]`
  (restriction) at their roots
  ([lints.md](lints.md#per-crate-differences-go-in-source)).
- Clock-driven tests use paused time, never sleeps
  ([async.md](async.md#testing-async-code)).
