# Testing

Where tests live, how they run, and the tools for each kind. A project's
existing test layout wins. Versions are from the crates.io API on
2026-11-28; code sketches are unchecked. Tool documentation: nextest
<https://nexte.st/docs/>, insta <https://github.com/mitsuhiko/insta>,
proptest <https://github.com/proptest-rs/proptest>, cargo-fuzz
<https://github.com/rust-fuzz/cargo-fuzz> and the Rust Fuzz Book
<https://rust-fuzz.github.io/book/>, Miri
<https://github.com/rust-lang/miri>, cargo-llvm-cov
<https://github.com/taiki-e/cargo-llvm-cov>.

## Contents

- [Where tests live](#where-tests-live)
- [Running tests](#running-tests)
- [Unit and table tests](#unit-and-table-tests)
- [Fixtures with rstest](#fixtures-with-rstest)
- [Property tests with proptest](#property-tests-with-proptest)
- [Snapshot tests with insta](#snapshot-tests-with-insta)
- [Fakes over mocks](#fakes-over-mocks)
- [Mock HTTP servers](#mock-http-servers)
- [Fuzzing](#fuzzing)
- [Miri, sanitizers, coverage, benchmarks](#miri-sanitizers-coverage-benchmarks)
- [Privacy tests](#privacy-tests)
- [Fixtures and identifiers](#fixtures-and-identifiers)
- [Keeping tests honest](#keeping-tests-honest)

## Where tests live

| Code | Tests live in | Harness |
|---|---|---|
| A Verus-verified crate | A consuming shell crate, so `vstd` stays its only dependency, dev-dependencies included | `#[test]`, proptest |
| Parsers and config readers | In-crate units; `tests/it/` for file round trips | `#[test]`, proptest, insta, fuzz |
| Network and sync crates | In-crate; `tests/it/` for mock-server flows | `#[tokio::test]` |
| GPUI views | In-crate | `#[gpui::test]` with a fake behind the project's handle trait (the gpui skill) |

- Unit tests go in `#[cfg(test)] mod tests { use super::*; ... }` at the
  bottom of the file. They may test that module's private functions.
- Integration tests are **one binary per crate**: `tests/it/main.rs`
  with submodules. Each file directly under `tests/` links its own
  executable, which is slow, especially on MSVC.
- `#[cfg(test)]` items are invisible to other crates. Share helpers
  through a `publish = false` test-support crate used only as a
  dev-dependency, or behind a `testing` feature gating
  `#[cfg(any(test, feature = "testing"))] pub mod test_utils;`, which is
  matrix-sdk's own pattern.

## Running tests

For each workspace:

```sh
cargo nextest run --workspace --locked          # cargo-nextest 0.9.152
cargo test --doc --workspace --locked           # nextest does not run doctests
```

- nextest's docs: "run doctests in a separate step with
  `cargo test --doc`". Without the second command, doc examples rot.
- Keep `cargo test` sufficient, and let nothing depend on nextest's
  behaviour. nextest runs each test in its own process, so
  process-global state (a tracing subscriber, a `LazyLock` cache) is
  fresh per test under nextest and shared under `cargo test`. A test
  that passes under one and fails under the other depends on that state:
  fix the test.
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
  discards any other uncommitted work in that file, including another
  agent's.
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
trips, edit sequences on a tree, a resolver against a naive reference,
lossless edits of a config format, differential tests of a parser
against a reference library, applying diff batches.

```rust
// Unchecked sketch.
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

- Assert properties without mirroring the implementation:
  `parse(format(x)) == x`, "the set is conserved", "no input panics".
  For parsers and encoders, generate structured expected values and
  format them rather than generating raw strings and reimplementing the
  parser in the test.
- A property test of a verified function checks the *spec*: write the
  reference model from the design's prose, not from the Verus spec, and
  name the property it exercises. Avoid reference models that merely
  restate a flat predicate line for line; prefer a simpler independent
  formulation or behavioural invariants.
- Add every counterexample a property test finds as a fixed `#[test]`
  regression case: `proptest-regressions/` files store RNG seeds that
  silently stop reproducing the original bug once the strategy changes.
  Commit `proptest-regressions/` only if the project uses seed
  persistence; otherwise gitignore them.
- `quickcheck` 1.1.0 and `bolero` 0.13.7 exist; bolero only if fuzz and
  property targets should share one harness.

## Snapshot tests with insta

insta 1.49.0 with cargo-insta 1.49.0, for output too large to write by
hand: generated JSON Schemas, keymap schemas, rendered diagnostics, a
sanitizer's output on HTML samples.

- Features are opt-in: `json`, `yaml`, `redactions`. Use redactions for
  values that change per run (random IDs, keyed-hash tags, ports,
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

- Put a boundary behind a trait the project owns and write a
  hand-written fake. A fake for a service handle holds scripted streams,
  results and status values, and records every command the caller sent;
  assert on the recorded commands.
- mockall 0.15.0 only for a wide trait where the call expectations are
  themselves the assertion.
- Build library objects through the library's own builders or parsers
  (matrix-sdk-test's `EventFactory` and `SyncResponseBuilder`,
  `serde_json` into the library's types), never by filling structs by
  hand. A hand-built object encodes the assumption under test and passes
  where the real parser disagrees.

## Mock HTTP servers

wiremock 0.6.5 is the general choice; it binds plain-HTTP loopback, so
it cannot stand in for a SOCKS proxy or Tor.

**matrix-sdk** has its own. Checked at the `matrix-sdk-0.20.0` tag:
`matrix_sdk::test_utils` is compiled under
`cfg(any(test, feature = "testing"))`, and
`test_utils::mocks::MatrixMockServer` wraps a wiremock `MockServer` with
more than 100 `mock_*` endpoint builders. The `testing` feature turns on
`wiremock` 0.6.5 and `matrix-sdk-test`. **Neither is on docs.rs**, which
builds without `testing`: read the source at the tag.

```toml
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
    let client = build_client_for_test(&server.uri()).await; // the project's own constructor
    // ... assert the session reaches "synced", not "unsupported"
}
```

- Keep `testing` in `[dev-dependencies]`. In `[dependencies]` it
  compiles wiremock and the helpers into the shipped binary.
- `server.client_builder()` builds with `Client::builder()` and no
  `.http_client(..)`, so a test through it exercises matrix-sdk, not the
  project's network path. Tests of the project's own client constructor
  point it at `server.uri()` with a direct (unproxied) client.
- `matrix-sdk-test` provides `async_test`, `event_factory`,
  `SyncResponseBuilder`, `JoinedRoomBuilder`, `InvitedRoomBuilder`,
  `LeftRoomBuilder`, `test_json` and `ruma_response_from_json`.
- Give each server capability its own mock server (one advertising the
  spec version, one only a stable flag, one only an unstable flag, one
  nothing), so every discovery branch is tested.
- wiremock had no release from 2025-08 to 2026-11-28 but has no
  advisory, and matrix-sdk depends on it. Take its version from
  matrix-sdk.

## Fuzzing

cargo-fuzz 0.13.2 with libfuzzer-sys 0.4.13. Good targets: protocol
state machines fed byte by byte, config readers on arbitrary bytes, HTML
sanitizers, keymap or query parsers.

- cargo-fuzz needs **nightly**. Use a pinned, dated nightly in CI
  (`cargo +nightly-YYYY-MM-DD fuzz run <target>`); `+toolchain` beats
  `rust-toolchain.toml`.
- cargo-fuzz's README says it works "only on Unix-like operating systems
  (not Windows)", while the Rust Fuzz Book has a Windows chapter using
  MSVC's AddressSanitizer
  (<https://rust-fuzz.github.io/book/cargo-fuzz/windows.html>). The
  sources conflict, so fuzz on Linux CI.
- `fuzz/` is its own workspace. Give it the same lints, keep it out of
  the main members, and allow libfuzzer-sys's `NCSA` licence for that
  crate alone in `deny.toml`.
- Seed corpora from recorded fixtures. Every crash becomes a fixed
  regression test in the ordinary suite.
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
  the unstable book does not list windows-msvc for AddressSanitizer.
- **Coverage:** cargo-llvm-cov 0.9.2 needs the `llvm-tools-preview`
  component and works on `x86_64-pc-windows-msvc` (not by default on
  `aarch64-pc-windows-msvc`). `cargo llvm-cov nextest` works; branch and
  doctest coverage need nightly.
- **Benchmarks:** criterion 0.8.2 (now the `criterion-rs` organisation;
  `std::hint::black_box`, not `criterion::black_box`). gungraun 0.20.1
  (renamed from iai-callgrind) counts instructions under Valgrind, Linux
  only. divan 0.1.21 has had no release since 2025-04.
- **Mutation testing:** cargo-mutants 27.1.0, optional, for parser
  tests.

## Privacy tests

For a project that must keep identifiers and content out of logs and off
the wire:

- **Sentinel body.** Push a message or document whose body is a unique
  sentinel through every path at `trace` level, capture all log output,
  and assert the sentinel appears nowhere.
- **Redactor corpus.** Realistic log lines with seeded identifiers and
  tokens; nothing seeded survives.
- **Network canary.** Clippy rejects a deliberate
  `reqwest::Client::new()` outside the sanctioned module
  ([lints.md](lints.md#where-an-entry-is-allowed)).
- **No proxy leak.** A direct client built while `HTTP_PROXY` points at
  a listener the test controls never contacts it. Set the variable for a
  child process through `Command::env`, never `std::env::set_var`.
- **No fingerprint drift.** Where a client must look like a library's
  other users, a test compares the configured user agent with the
  literal in the locked library source (for matrix-sdk 0.20.0,
  `http_client/native.rs`), so it fails when a bump changes the default;
  golden values for request headers and the TLS ClientHello catch other
  drift. A mock-server test asserts that no request header or body
  contains the project's own name, if it must not.

## Fixtures and identifiers

- Identifiers are synthetic, on reserved domains: `@alice:example.org`,
  `!room:example.org`. Nothing from a real account, ever: not in a
  fixture, a snapshot, a test name or a recorded exchange.
- Recorded traffic is recorded against a local listener with generated
  credentials.

## Keeping tests honest

- **Never weaken a test to make it pass.** Changing an assertion or an
  expected value, deleting a test, or adding `#[ignore]` in the same
  change as the implementation is a separate finding that needs a stated
  reason in the commit body ([code-review.md](code-review.md)).
- A test that walks files or a registry asserts it found something. A
  walk that matches nothing passes while covering nothing.
- A test that enumerates a set (every setting, action or plugin) reads
  it from the registry, so new entries are covered.
- Mutation-check wiring: point a call site at a constant and watch a
  test fail.
- Every test gets its own temporary directory, and every simulated user
  its own store directory. Parallel-only flakes usually mean shared disk
  state.
- **Deterministic order.** std's `RandomState` gives `HashMap` and
  `HashSet` a different iteration order per process. Anything
  serialized, snapshotted, displayed in order or written to disk
  iterates a `BTreeMap`, `IndexMap` or sorted `Vec`, never a `HashMap`
  or `HashSet`. Crates that generate schemas and registries enable
  `#![warn(clippy::iter_over_hash_type)]` (restriction) at their roots
  ([lints.md](lints.md#per-crate-differences-go-in-source)).
- Clock-driven tests use paused time, never sleeps
  ([async.md](async.md#testing-async-code)).
